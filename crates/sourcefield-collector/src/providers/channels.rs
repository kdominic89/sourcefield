//! Public release, container and catalog metadata. No executable artifacts are fetched.

use reqwest::Url;
use serde_json::Value;
use sourcefield_core::{DistributionMember, Provider};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use super::{Failure, Selection, Transport};

mod mcp;
mod oci;

#[cfg(test)]
mod tests;

/// Resolve one member and selector without crossing into another store.
pub(super) async fn fetch(
    ctx: &Transport,
    provider: Provider,
    member: &DistributionMember,
    selector: &str,
) -> Result<Selection, Failure> {
    let name = provider.canonical(&member.name).ok_or(Failure::Invalid)?;
    let target = member.target.as_deref();
    let version = segment(selector)?;

    match provider {
        Provider::GitHubReleases => github(ctx, &name, selector, target).await,
        Provider::GitHubContainerRegistry | Provider::DockerHub => {
            // WHY: "latest" is a literal image tag and must be requested explicitly.
            if selector == "latest" && !member.selectors.iter().any(|tag| tag == selector) {
                return Err(Failure::Invalid);
            }

            oci::fetch(ctx, provider, &name, selector, target).await
        }
        Provider::OpenVsx => {
            let (publisher, extension) = name.split_once('.').ok_or(Failure::Invalid)?;
            let platform = target
                .map(segment)
                .transpose()?
                .map_or(String::new(), |v| format!("{v}/"));
            let url =
                format!("https://open-vsx.org/api/{publisher}/{extension}/{platform}{version}");
            let record = ctx.json(&url).await?;

            open_vsx(&record, &name, selector, target)
        }
        Provider::Homebrew if target.is_none() => {
            let url = format!("https://formulae.brew.sh/api/{name}.json");

            homebrew(&ctx.json(&url).await?, &name, selector)
        }
        Provider::McpRegistry if target.is_none() => {
            let server = segment(&name)?;
            let endpoint = "https://registry.modelcontextprotocol.io/v0.1/servers";
            let url = format!("{endpoint}/{server}/versions/{version}");

            mcp::entry(&ctx.json(&url).await?, &name, selector)
        }
        _ => Err(Failure::Invalid),
    }
}

/// Encode a whole identifier as a single URL path component, including embedded slashes.
fn segment(raw: &str) -> Result<String, Failure> {
    if matches!(raw, "" | "." | "..") || !raw.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(Failure::Invalid);
    }

    let mut url = Url::parse("https://example.invalid/").map_err(|_| Failure::Invalid)?;
    url.path_segments_mut()
        .map_err(|_| Failure::Invalid)?
        .push(raw);

    Ok(url.path()[1..].to_owned())
}

/// Require an exact selector match unless the official latest endpoint selected the version.
fn select(value: &Value, selector: &str) -> Result<Selection, Failure> {
    let version = value.as_str().ok_or(Failure::Invalid)?;

    if (selector != "latest" && selector != version)
        || version.is_empty()
        || !version.bytes().all(|c| c.is_ascii_graphic())
    {
        return Err(Failure::Invalid);
    }

    Ok(Selection::new(version))
}

/// Fetch published releases only. A Git tag does not establish a release.
async fn github(
    ctx: &Transport,
    name: &str,
    selector: &str,
    target: Option<&str>,
) -> Result<Selection, Failure> {
    let base = format!("https://api.github.com/repos/{name}");
    let repository = ctx.json(&base).await?;
    let id = repository_id(&repository, name)?;
    let endpoint = if selector == "latest" {
        "latest".to_owned()
    } else {
        format!("tags/{}", segment(selector)?)
    };
    let release = ctx.json(&format!("{base}/releases/{endpoint}")).await?;
    let actual = repository["full_name"].as_str().ok_or(Failure::Invalid)?;
    let result = published(&release, actual, id, selector, target)?;

    // WHY: A transfer or replacement during collection invalidates the association.
    if repository_id(&ctx.json_fresh(&base).await?, name)? != id {
        return Err(Failure::Invalid);
    }

    Ok(result)
}

/// Check both public visibility markers and the stable numeric repository identifier.
fn repository_id(record: &Value, name: &str) -> Result<u64, Failure> {
    if record["private"] != false
        || record["visibility"] != "public"
        || !record["full_name"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(name))
    {
        return Err(Failure::Invalid);
    }

    positive_id(record)
}

/// Reject missing, negative and placeholder identifiers.
fn positive_id(record: &Value) -> Result<u64, Failure> {
    record["id"]
        .as_u64()
        .filter(|id| *id != 0)
        .ok_or(Failure::Invalid)
}

/// Retain distinct uploaded assets bound to this repository and exact release tag.
fn published(
    release: &Value,
    name: &str,
    repository: u64,
    selector: &str,
    target: Option<&str>,
) -> Result<Selection, Failure> {
    if release["draft"] == true {
        return Err(Failure::Missing);
    }

    let id = positive_id(release)?;
    let prerelease = release["prerelease"].as_bool().ok_or(Failure::Invalid)?;
    let published = release["published_at"].as_str().ok_or(Failure::Invalid)?;
    let api = format!("https://api.github.com/repos/{name}/releases");

    if release["draft"] != false
        || (selector == "latest" && prerelease)
        || release["url"] != format!("{api}/{id}")
        || OffsetDateTime::parse(published, &Rfc3339).is_err()
    {
        return Err(Failure::Invalid);
    }

    let mut selected = select(&release["tag_name"], selector)?;
    selected.facts.evidence = vec![
        format!("repository:{repository}"),
        format!("release:{id}"),
        format!("prerelease:{prerelease}"),
    ];

    let tag = segment(&selected.version)?;
    let download = format!("https://github.com/{name}/releases/download");
    let mut found = target.is_none();
    for asset in release["assets"].as_array().ok_or(Failure::Invalid)? {
        let Some(file) = asset["name"].as_str() else {
            continue;
        };
        let Ok(asset_id) = positive_id(asset) else {
            continue;
        };
        let Ok(encoded) = segment(file) else { continue };

        if asset["state"] == "uploaded"
            && asset["url"] == format!("{api}/assets/{asset_id}")
            && asset["browser_download_url"] == format!("{download}/{tag}/{encoded}")
        {
            found |= target == Some(file);
            selected.facts.artifacts.push(format!("asset:{asset_id}"));
            if selected.facts.artifacts.len() > 256 {
                return Err(Failure::Invalid);
            }
        }
    }

    if !found {
        return Err(Failure::Missing);
    }

    selected.facts.artifacts.sort_unstable();
    selected.facts.artifacts.dedup();

    Ok(selected)
}

/// Require explicit platform evidence on requests scoped to a target.
fn open_vsx(
    record: &Value,
    name: &str,
    selector: &str,
    target: Option<&str>,
) -> Result<Selection, Failure> {
    let publisher = record["namespace"].as_str().ok_or(Failure::Invalid)?;
    let extension = record["name"].as_str().ok_or(Failure::Invalid)?;

    if !format!("{publisher}.{extension}").eq_ignore_ascii_case(name) {
        return Err(Failure::Invalid);
    }

    let mut selected = select(&record["version"], selector)?;

    // WHY: Open VSX can label its latest platform listing as a prerelease.
    if let Some(value) = record.get("preRelease") {
        let prerelease = value.as_bool().ok_or(Failure::Invalid)?;
        selected
            .facts
            .evidence
            .push(format!("prerelease:{prerelease}"));
    }

    if let Some(target) = target {
        if record["targetPlatform"] != target {
            return Err(Failure::Invalid);
        }

        selected.facts.artifacts.push(target.to_owned());
    }

    Ok(selected)
}

/// A cask's full version is opaque. Formula revisions are separate from the stable version.
fn homebrew(record: &Value, name: &str, selector: &str) -> Result<Selection, Failure> {
    let (kind, token) = name.split_once('/').ok_or(Failure::Invalid)?;
    let version = match kind {
        "formula" if record["name"] == token && record["tap"] == "homebrew/core" => {
            &record["versions"]["stable"]
        }
        "cask" if record["token"] == token && record["tap"] == "homebrew/cask" => {
            &record["version"]
        }
        _ => return Err(Failure::Invalid),
    };

    if record["disabled"].as_bool().ok_or(Failure::Invalid)? {
        return Err(Failure::Withdrawn);
    }

    if version == "latest" {
        return Err(Failure::Missing);
    }

    let mut selected = select(version, selector)?;
    selected.facts.deprecated = record["deprecated"].as_bool().ok_or(Failure::Invalid)?;

    if kind == "formula" {
        let revision = record["revision"].as_u64().ok_or(Failure::Invalid)?;
        selected.facts.revision = Some(revision.to_string());
    }

    Ok(selected)
}
