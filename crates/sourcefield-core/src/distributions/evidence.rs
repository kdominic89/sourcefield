//! Recheck retained attribution without contacting an issuer during historical replay.

use std::collections::{BTreeMap, BTreeSet};

use time::{Duration, OffsetDateTime, format_description::well_known::Rfc3339};

use super::{Distribution, Observation, Provider, identity::version_token};

fn hexadecimal(text: &str, width: usize) -> bool {
    text.len() == width
        && text
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

/// A second matching field makes a proof ambiguous even if the first value looks correct.
fn single<'a>(item: &'a Observation, prefix: &str) -> Option<&'a str> {
    let mut values = item
        .facts
        .evidence
        .iter()
        .filter_map(|s| s.strip_prefix(prefix));
    let value = values.next()?;

    values.next().is_none().then_some(value)
}

/// Require the exact tag set. A duplicate or contradictory field cannot authorize reuse.
fn tags(item: &Observation, prefix: &str, expected: Option<&str>) -> bool {
    item.facts
        .evidence
        .iter()
        .filter_map(|s| s.strip_prefix(prefix))
        .eq(expected)
}

fn revision(item: &Observation, key: &str) -> bool {
    single(item, key).is_some_and(|s| hexadecimal(s, 40))
}

/// The captured refresh, never today's wall clock, is the reference for historical fallback.
pub(super) fn chronology(item: &Observation, fetched_at: &str) -> bool {
    let parse = |s: &str| OffsetDateTime::parse(s, &Rfc3339).ok();
    let Some(mut time) = parse(&item.observed_at) else {
        return false;
    };

    if let Some(checked) = item.revalidated_at.as_deref() {
        let Some(checked) = parse(checked).filter(|at| *at >= time) else {
            return false;
        };

        time = checked;
    }

    let until = item.fallback_until.as_deref().map(parse);
    if until == Some(None) {
        return false;
    }

    item.status != "fallback"
        || parse(fetched_at).is_some_and(|at| {
            at >= time
                && at - time < Duration::hours(36)
                && until.flatten().is_none_or(|limit| at < limit)
        })
}

/// Both checks refer to the same SHA-512 artifact and authorized public workflow.
pub(super) fn npm(item: &Observation, d: &Distribution) -> bool {
    let Some(source) = &d.manifest else {
        return false;
    };

    item.verified
        && d.provider == Provider::Npm
        && tags(item, "npm-sigstore:", Some("v1"))
        && single(item, "repository:").is_some_and(|s| s == source.repository_id.to_string())
        && single(item, "manifest:").is_some_and(|s| hexadecimal(s, 64))
        && single(item, "proof:").is_some_and(version_token)
        && revision(item, "source:")
        && revision(item, "build:")
        && tags(
            item,
            "carried:",
            (single(item, "build:") != single(item, "source:")).then_some("v1"),
        )
        && item
            .facts
            .revision
            .as_deref()
            .is_some_and(|s| hexadecimal(s, 40))
        && item
            .facts
            .digest
            .as_deref()
            .and_then(|d| d.strip_prefix("sha512-"))
            .and_then(|d| d.strip_suffix("=="))
            .is_some_and(|s| {
                s.len() == 86
                    && s.ends_with(['A', 'Q', 'g', 'w'])
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'+'))
            })
}

/// Catalog attestation confirms the check only, never authorship of the package.
pub(super) fn report(item: &Observation, d: &Distribution) -> bool {
    let Some(source) = d
        .members
        .iter()
        .find(|m| m.name == item.name)
        .and_then(|m| m.report.as_ref())
    else {
        return false;
    };

    let facts = &item.facts;
    let missing = item.status == "missing";
    if item.verified
        || facts.deprecated
        || !facts.metrics.is_empty()
        || !tags(item, "listing:", missing.then_some("absent"))
        || !tags(item, "github-attestation:", Some("v1"))
        || !revision(item, "producer:")
        || !revision(item, "report:")
        || !facts.digest.as_deref().is_some_and(|v| hexadecimal(v, 64))
        || single(item, "repository:").is_none_or(|s| s != source.repository_id.to_string())
    {
        return false;
    }

    if d.provider == Provider::VsCodeMarketplace {
        return tags(item, "winget:", None)
            && (!missing || facts.artifacts.is_empty())
            && facts.revision.as_deref() == single(item, "report:");
    }

    if missing && tags(item, "winget:", None) {
        return facts.revision.is_none() && facts.artifacts.is_empty();
    }

    let installer = if missing {
        "manifest-only"
    } else {
        "installer-manifest"
    };

    tags(item, "winget:", Some(installer))
        && (!missing || !matches!(item.selector.as_str(), "latest" | "prerelease"))
        && facts
            .revision
            .as_deref()
            .is_some_and(|s| hexadecimal(s, 40))
        && !facts.artifacts.is_empty()
        && facts.artifacts.iter().all(|v| {
            v.split_once(':').is_some_and(|(cpu, hash)| {
                matches!(cpu, "x86" | "x64" | "arm" | "arm64" | "neutral") && hexadecimal(hash, 64)
            })
        })
}

/// A single target may be visible through multiple channels with the same version.
type Targets<'a> = BTreeMap<Provider, BTreeMap<String, Vec<&'a Observation>>>;

/// Find invalid MCP entries by index after every independently selected target is known.
/// Collection can isolate each failed entry before publication. Replay must reject
/// any such entry in an existing capture without repairing the evidence.
pub fn conflicting_registry_entries<'a>(
    bindings: impl Iterator<Item = &'a Distribution> + Clone,
    observations: &[Observation],
) -> Vec<usize> {
    if !bindings
        .clone()
        .any(|d| d.provider == Provider::McpRegistry && d.enabled)
    {
        return Vec::new();
    }

    let providers = bindings
        .filter(|binding| binding.enabled)
        .map(|binding| (binding.id.as_str(), binding.provider))
        .collect::<BTreeMap<_, _>>();

    let mut targets = Targets::new();
    let mut servers = Vec::new();
    for (index, item) in observations.iter().enumerate() {
        if !matches!(item.status.as_str(), "live" | "fallback") {
            continue;
        }

        let Some(&kind) = providers.get(item.distribution.as_str()) else {
            continue;
        };

        if kind == Provider::McpRegistry {
            servers.push(index);
        } else if let Some(name) = kind.canonical(&item.name) {
            targets
                .entry(kind)
                .or_default()
                .entry(name)
                .or_default()
                .push(item);
        }
    }

    servers.retain(|&index| !consistent(&observations[index], &targets));

    servers
}

/// Directory entries can reference packages and images, never another directory entry.
fn consistent(item: &Observation, targets: &Targets<'_>) -> bool {
    use Provider::*;

    if single(item, "status:")
        != Some(if item.facts.deprecated {
            "deprecated"
        } else {
            "active"
        })
    {
        return false;
    }

    let mut seen = BTreeSet::new();
    for entry in item
        .facts
        .evidence
        .iter()
        .filter_map(|s| s.strip_prefix("ref|"))
    {
        let mut fields = entry.split('|');
        let (Some(kind), Some(name), Some(version), Some(digest), None) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        ) else {
            return false;
        };

        let Some(provider) = [
            Npm,
            PyPi,
            CratesIo,
            NuGet,
            GitHubContainerRegistry,
            DockerHub,
        ]
        .into_iter()
        .find(|p| p.as_str() == kind) else {
            return false;
        };

        if provider.canonical(name).as_deref() != Some(name)
            || !version_token(version)
            || !seen.insert((kind, name))
            || !(digest.is_empty()
                || digest
                    .strip_prefix("sha256:")
                    .is_some_and(|s| hexadecimal(s, 64)))
        {
            return false;
        }

        let Some(candidates) = targets.get(&provider).and_then(|index| index.get(name)) else {
            continue;
        };

        // Image observations identify the selected tag or digest, not a resolved version.
        // Another tag on that repository says nothing about the referenced image.
        let mut matching = candidates
            .iter()
            .filter(|target| target.version == version)
            .peekable();

        if matching.peek().is_none() {
            if matches!(provider, GitHubContainerRegistry | DockerHub) {
                continue;
            }

            return false;
        }

        // fileSha256 cannot attest to or contradict an npm SHA-512 integrity value.
        // Only a SHA-256 for the same target supplies comparable evidence.
        if !digest.is_empty()
            && matching
                .filter_map(|target| target.facts.digest.as_deref())
                .any(|hash| hash.starts_with("sha256:") && hash != digest)
        {
            return false;
        }
    }

    true
}

pub(super) fn references(config: &crate::Config, snapshot: &crate::Snapshot) -> bool {
    conflicting_registry_entries(config.distributions.iter(), &snapshot.observations).is_empty()
}
