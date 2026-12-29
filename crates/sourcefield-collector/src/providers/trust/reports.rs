//! Signed catalog observations are evidence of listing, never artifact provenance.

use super::{
    DistributionMember, Failure, ManifestSource, Provider, Selection, Transport, commit, document,
    key, proof,
};
use serde::Deserialize;
use std::collections::BTreeSet;
use time::{Duration, OffsetDateTime, format_description::well_known::Rfc3339};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Report {
    schema_version: u32,
    provider: Provider,
    source: String,
    name: String,
    repository: String,
    repository_id: u64,
    workflow: String,
    source_commit: String,
    refresh_id: String,
    observed_at: String,
    versions: Vec<Listing>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Listing {
    version: String,
    target: String,
    prerelease: bool,
}

impl Report {
    pub(super) fn check(
        &self,
        provider: Provider,
        member: &DistributionMember,
        source: &ManifestSource,
        refresh_id: &str,
        now: &str,
    ) -> Result<(), Failure> {
        let origin = match provider {
            Provider::VsCodeMarketplace => "https://marketplace.visualstudio.com",
            Provider::WinGet => "https://cdn.winget.microsoft.com/cache",
            _ => return Err(Failure::Invalid),
        };

        if self.schema_version != 1
            || self.provider != provider
            || self.source != origin
            || self.name != member.name
            || provider.canonical(&self.name).is_none()
            || self.repository != source.repository
            || self.repository_id != source.repository_id
            || self.workflow != source.workflow
            || !commit(&self.source_commit)
            || !key(refresh_id)
            || refresh_id.len() < 16
            || self.versions.len() > 4096
        {
            return Err(Failure::Invalid);
        }

        let mut identities = BTreeSet::new();
        for row in &self.versions {
            if !key(&row.version)
                || (!row.target.is_empty() && !key(&row.target))
                || (provider == Provider::WinGet && (row.prerelease || !row.target.is_empty()))
                || !identities.insert((&row.version, &row.target))
            {
                return Err(Failure::Invalid);
            }
        }

        let parse =
            |value: &str| OffsetDateTime::parse(value, &Rfc3339).map_err(|_| Failure::Invalid);
        let age = parse(now)? - parse(&self.observed_at)?;
        if age.is_negative() {
            return Err(Failure::Invalid);
        }
        if age >= Duration::hours(36) || self.refresh_id != refresh_id {
            return Err(Failure::Unavailable);
        }

        Ok(())
    }

    pub(super) fn select(
        &self,
        selector: &str,
        target: Option<&str>,
    ) -> Result<Selection, Failure> {
        let chosen = self
            .versions
            .iter()
            .find(|row| {
                target.is_none_or(|t| t == row.target)
                    && match selector {
                        "latest" => !row.prerelease,
                        "prerelease" => row.prerelease,
                        _ => row.version == selector,
                    }
            })
            .ok_or(Failure::Missing)?;

        let mut selection = Selection::new(chosen.version.clone());
        selection.observed_at = Some(self.observed_at.clone());
        selection.facts.artifacts = self
            .versions
            .iter()
            .filter(|item| item.version == chosen.version && !item.target.is_empty())
            .map(|item| item.target.clone())
            .collect();
        if selection.facts.artifacts.len() > 256 {
            return Err(Failure::Invalid);
        }
        selection.facts.artifacts.sort();

        Ok(selection)
    }
}

pub(super) async fn fetch(
    ctx: &Transport,
    provider: Provider,
    member: &DistributionMember,
    selector: &str,
) -> Result<Selection, Failure> {
    let source = member.report.as_ref().ok_or(Failure::Invalid)?;
    let refresh = std::env::var("SOURCEFIELD_REFRESH_ID").map_err(|_| Failure::Invalid)?;
    let file = document(ctx, source).await?;
    let report: Report = serde_json::from_slice(&file.bytes).map_err(|_| Failure::Invalid)?;
    report.check(provider, member, source, &refresh, ctx.refresh_at())?;
    proof::report(source, &report.source_commit, file.bytes).await?;
    ctx.confirm_repository(&source.repository, source.repository_id)
        .await?;

    project(ctx, &report, member, selector, file.revision, file.digest).await
}

pub(super) async fn project(
    ctx: &Transport,
    report: &Report,
    member: &DistributionMember,
    selector: &str,
    revision: String,
    digest: String,
) -> Result<Selection, Failure> {
    let catalog = report.provider == Provider::WinGet;
    let target = if catalog {
        None
    } else {
        member.target.as_deref()
    };
    let mut result = match report.select(selector, target) {
        Ok(mut listed) => {
            if catalog {
                installers(ctx, member, &mut listed).await?;
            }
            listed
        }
        Err(Failure::Missing) => {
            let mut absent = Selection::new("");
            absent.observed_at = Some(report.observed_at.clone());
            absent.facts.evidence.push("listing:absent".into());

            // A manifest observed before catalog propagation is useful diagnostic
            // evidence. It must not produce a current version or override the negative.
            if catalog && key(selector) && !matches!(selector, "latest" | "prerelease") {
                let mut reference = Selection::new(selector);
                if installers(ctx, member, &mut reference).await.is_ok() {
                    absent.facts.artifacts = reference.facts.artifacts;
                    absent.facts.revision = reference.facts.revision;
                    absent.facts.evidence.push("winget:manifest-only".into());
                }
            }
            absent
        }
        Err(other) => return Err(other),
    };
    result.facts.digest = Some(digest);
    result.facts.evidence.extend([
        "github-attestation:v1".into(),
        format!("repository:{}", report.repository_id),
        format!("report:{revision}"),
        format!("producer:{}", report.source_commit),
    ]);

    if !catalog {
        result.facts.revision = Some(revision);
    }

    Ok(result)
}

async fn installers(
    ctx: &Transport,
    member: &DistributionMember,
    result: &mut Selection,
) -> Result<(), Failure> {
    let repo = "microsoft/winget-pkgs";
    let identity = ctx.authenticated_identity(repo).await?;
    let resolved = ctx
        .json(&format!(
            "https://api.github.com/repos/{repo}/commits/master"
        ))
        .await?;
    let revision = resolved["sha"]
        .as_str()
        .filter(|s| commit(s))
        .ok_or(Failure::Invalid)?;
    if let Some(expected) = identity {
        ctx.confirm_repository(repo, expected).await?;
    }

    let name = &member.name;
    let prefix = name[..1].to_ascii_lowercase();
    let path = name.replace('.', "/");
    let base = format!("https://raw.githubusercontent.com/{repo}/{revision}/manifests");
    let stem = format!("{base}/{prefix}/{path}/{}/{name}", result.version);
    let bytes = match ctx.get(&format!("{stem}.installer.yaml")).await {
        Err(Failure::Missing) => ctx.get(&format!("{stem}.yaml")).await?,
        response => response?,
    };
    result.facts.artifacts = parse_installers(&bytes, name, &result.version)?;
    if member.target.as_ref().is_some_and(|target| {
        !result.facts.artifacts.iter().any(|entry| {
            entry
                .split_once(':')
                .is_some_and(|(arch, _)| arch == target)
        })
    }) {
        return Err(Failure::Missing);
    }

    result
        .facts
        .evidence
        .push("winget:installer-manifest".into());
    result.facts.revision = Some(revision.to_owned());

    Ok(())
}

// WHY: Admit a literal block sequence only. Never follow installer URLs or expand YAML references.
pub(super) fn parse_installers(
    bytes: &[u8],
    name: &str,
    version: &str,
) -> Result<Vec<String>, Failure> {
    let text = std::str::from_utf8(bytes).map_err(|_| Failure::Invalid)?;
    let mut id = None;
    let mut release = None;
    let mut kind = None;
    let mut arch = None;
    let mut sha = None;
    let mut rows = BTreeSet::new();
    let mut in_list = false;
    let mut seen_list = false;
    let mut indentation = None;
    let flush = |arch: &mut Option<&str>, sha: &mut Option<&str>, rows: &mut BTreeSet<String>| {
        let cpu = arch.take().ok_or(Failure::Invalid)?;
        let digest = sha.take().ok_or(Failure::Invalid)?;
        if !matches!(cpu, "x86" | "x64" | "arm" | "arm64" | "neutral")
            || digest.len() != 64
            || !digest.bytes().all(|c| c.is_ascii_hexdigit())
        {
            return Err(Failure::Invalid);
        }
        rows.insert(format!("{cpu}:{}", digest.to_ascii_lowercase()));
        if rows.len() > 256 {
            return Err(Failure::Invalid);
        }
        Ok(())
    };

    for line in text
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim_end)
    {
        if line.is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        if line == "Installers:" {
            if seen_list {
                return Err(Failure::Invalid);
            }
            seen_list = true;
            in_list = true;
            continue;
        }

        let content = line.trim_start_matches(' ');
        let spaces = line.len() - content.len();
        let field =
            if in_list && content.starts_with("- ") && indentation.is_none_or(|n| spaces == n) {
                if !matches!(spaces, 0 | 2) {
                    return Err(Failure::Invalid);
                }

                if indentation.replace(spaces).is_some() {
                    flush(&mut arch, &mut sha, &mut rows)?;
                }

                &content[2..]
            } else if spaces == 0 {
                if line == "---" || line == "..." || line.starts_with("Installers:") {
                    return Err(Failure::Invalid);
                }
                in_list = false;
                line
            } else if in_list && indentation.is_some_and(|n| spaces == n + 2) {
                content
            } else {
                continue;
            };
        let Some((key, raw)) = field.split_once(": ") else {
            continue;
        };
        let value = raw
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .or_else(|| raw.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
            .unwrap_or(raw);
        let slot = match (in_list, key) {
            (false, "PackageIdentifier") => &mut id,
            (false, "PackageVersion") => &mut release,
            (false, "ManifestType") => &mut kind,
            (true, "Architecture") => &mut arch,
            (true, "InstallerSha256") => &mut sha,
            _ => continue,
        };
        if slot.replace(value).is_some() {
            return Err(Failure::Invalid);
        }
    }

    if indentation.is_none()
        || id != Some(name)
        || release != Some(version)
        || !matches!(kind, Some("installer" | "singleton"))
    {
        return Err(Failure::Invalid);
    }
    flush(&mut arch, &mut sha, &mut rows)?;

    Ok(rows.into_iter().collect())
}
