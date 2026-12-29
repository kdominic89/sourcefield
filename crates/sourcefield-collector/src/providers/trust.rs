//! Public registry observations, independently verified inventory and catalog reports.

use super::{Failure, Selection, Transport};
use sourcefield_core::{DistributionMember, ManifestSource, Provider};

mod inventory;
mod npm;
mod proof;
mod reports;

pub(super) use inventory::{Inventory, discover, fetch_discovered};

pub(super) async fn fetch(
    ctx: &Transport,
    provider: Provider,
    member: &DistributionMember,
    selector: &str,
) -> Result<Selection, Failure> {
    match provider {
        Provider::Npm => npm::observe(ctx, &member.name, selector).await,
        Provider::VsCodeMarketplace | Provider::WinGet => {
            reports::fetch(ctx, provider, member, selector).await
        }
        _ => Err(Failure::Invalid),
    }
}

fn commit(text: &str) -> bool {
    text.len() == 40
        && text
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

fn key(text: &str) -> bool {
    !matches!(text, "" | "." | "..")
        && text.len() <= 128
        && text
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.+".contains(&c))
}

fn safe_path(text: &str) -> bool {
    text.split('/').count() <= 10 && text.split('/').all(key)
}

struct Document {
    revision: String,
    digest: String,
    bytes: super::transport::Body,
}

/// Resolve public authority first. A contents response alone can dereference a symlink.
async fn document(ctx: &Transport, source: &ManifestSource) -> Result<Document, Failure> {
    use reqwest::header::{ACCEPT, HeaderMap, HeaderValue};
    use sha2::{Digest, Sha256};

    if source.repository.split('/').count() != 2
        || !safe_path(&source.repository)
        || !safe_path(&source.path)
        || !safe_path(&source.reference)
        || !safe_path(&source.workflow)
        || !source.workflow.starts_with(".github/workflows/")
        || source.repository_id == 0
    {
        return Err(Failure::Invalid);
    }

    let root = format!("https://api.github.com/repos/{}", source.repository);
    let repo = ctx.json(&root).await?;
    if repo["id"] != source.repository_id
        || repo["full_name"] != source.repository
        || repo["private"] != false
        || repo["visibility"] != "public"
    {
        return Err(Failure::Invalid);
    }

    let reference = source.reference.replace('/', "%2F");
    let resolved = ctx.json(&format!("{root}/commits/{reference}")).await?;
    let revision = resolved["sha"]
        .as_str()
        .filter(|v| commit(v))
        .ok_or(Failure::Invalid)?;
    if commit(&source.reference) && source.reference != revision {
        return Err(Failure::Invalid);
    }

    let mut sha = resolved["commit"]["tree"]["sha"]
        .as_str()
        .ok_or(Failure::Invalid)?
        .to_owned();
    let mut parts = source.path.split('/').peekable();
    while let Some(part) = parts.next() {
        if !commit(&sha) {
            return Err(Failure::Invalid);
        }

        let tree = ctx.json(&format!("{root}/git/trees/{sha}")).await?;
        if tree["sha"] != sha || tree["truncated"] != false {
            return Err(Failure::Invalid);
        }

        let entries = tree["tree"].as_array().ok_or(Failure::Invalid)?;
        let mut matches = entries.iter().filter(|item| item["path"] == part);
        let entry = matches.next().ok_or(Failure::Missing)?;
        let mode = if parts.peek().is_none() {
            "100644"
        } else {
            "040000"
        };
        if matches.next().is_some() || entry["mode"] != mode {
            return Err(Failure::Invalid);
        }
        sha = entry["sha"].as_str().ok_or(Failure::Invalid)?.to_owned();
    }
    if !commit(&sha) {
        return Err(Failure::Invalid);
    }

    let mut headers = HeaderMap::new();
    headers.insert(
        ACCEPT,
        HeaderValue::from_static("application/vnd.github.raw+json"),
    );
    let bytes = ctx
        .get_with(&format!("{root}/git/blobs/{sha}"), headers)
        .await?;
    if bytes.len() > 1024 * 1024 {
        return Err(Failure::Invalid);
    }

    Ok(Document {
        revision: revision.to_owned(),
        digest: hex::encode(Sha256::digest(&*bytes)),
        bytes,
    })
}

#[cfg(test)]
mod tests;
