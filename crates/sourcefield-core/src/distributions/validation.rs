//! Admission before acquisition, followed by independent validation of detached state.

use std::collections::{BTreeMap, BTreeSet};

use super::{
    Distribution, DistributionMember, ManifestSource, Provider, ReleaseFacts, SectionMode,
    TransitionKind, identity::version_token,
};
use crate::{Config, ProfileState, ValidationError, Visibility};

type Result<T> = std::result::Result<T, ValidationError>;

pub(super) fn invalid(reason: &str) -> ValidationError {
    ValidationError::InvalidValue(format!("distribution {reason}"))
}

fn identifier(value: &str) -> bool {
    value.len() <= 128
        && value.split('/').count() <= 2
        && value
            .split('/')
            .all(|s| crate::organizations::validate_local_id(s).is_ok())
}

pub(super) fn label(value: &str) -> bool {
    value.len() <= 214 && value.trim() == value && !value.chars().any(char::is_control)
}

fn source_ok(s: &ManifestSource) -> bool {
    let path = |v: &str| {
        v.len() <= 256
            && v.split('/').all(|p| {
                !matches!(p, "" | "." | "..")
                    && p.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            })
    };

    Provider::GitHubReleases.canonical(&s.repository).is_some()
        && s.repository_id != 0
        && path(&s.reference)
        && path(&s.path)
        && s.workflow.starts_with(".github/workflows/")
        && path(&s.workflow)
        && (s.workflow.ends_with(".yml") || s.workflow.ends_with(".yaml"))
}

pub(super) fn selector_ok(provider: Provider, member: &DistributionMember, selector: &str) -> bool {
    use Provider::*;
    let target = member.target.as_deref();
    if !provider.release_token(selector) || target.is_some_and(|v| !version_token(v)) {
        return false;
    }

    match provider {
        CratesIo | PyPi | GoModules | Packagist | Hex | Opam | LuaRocks | MavenCentral => {
            crate::package_policies::valid_selector(provider, &member.name, selector, target)
        }
        GitHubContainerRegistry | DockerHub => {
            !member.selectors.is_empty()
                && selector.strip_prefix("sha256:").map_or_else(
                    || {
                        selector
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                            && !selector.starts_with(['.', '-'])
                    },
                    |hash| hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
                )
        }
        Npm => {
            target.is_none()
                && selector
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        }
        NuGet => {
            target.is_none()
                && (selector == "latest" || crate::ReleaseVersion::parse(selector).is_some())
        }
        GitHubReleases | OpenVsx | VsCodeMarketplace => true,
        WinGet => target.is_none_or(|v| matches!(v, "x86" | "x64" | "arm" | "arm64" | "neutral")),
        McpRegistry | Homebrew => target.is_none(),
    }
}

fn transition_keys(d: &Distribution, names: &[String]) -> Result<Vec<String>> {
    let mut keys = BTreeSet::new();
    for name in names {
        let key = d
            .provider
            .canonical(name)
            .ok_or_else(|| invalid("history key"))?;
        if !keys.insert(key) {
            return Err(invalid("duplicate history key"));
        }
    }

    Ok(keys.into_iter().collect())
}

fn lineage(d: &Distribution, active: &BTreeSet<String>) -> Result<()> {
    let mut edges = BTreeMap::new();
    let mut incoming = BTreeSet::new();
    for change in &d.transitions {
        let from = transition_keys(d, &change.from)?;
        let to = transition_keys(d, &change.to)?;
        let shape = match change.kind {
            TransitionKind::Rename => from.len() == 1 && to.len() == 1,
            TransitionKind::Split => from.len() == 1 && to.len() > 1,
            TransitionKind::Merge => from.len() > 1 && to.len() == 1,
        };

        if !shape || !to.iter().all(|n| incoming.insert(n.clone())) {
            return Err(invalid("ambiguous transition"));
        }

        for key in from {
            if active.contains(&key) || edges.insert(key, to.clone()).is_some() {
                return Err(invalid("active or duplicate predecessor"));
            }
        }
    }

    // WHY: Walking backwards from admitted terminals also rejects disconnected cycles.
    let mut confirmed = active.clone();
    while !edges.is_empty() {
        let before = edges.len();
        edges.retain(|name, next| {
            if next.iter().all(|v| confirmed.contains(v)) {
                confirmed.insert(name.clone());

                return false;
            }

            true
        });
        if edges.len() == before {
            return Err(invalid("cyclic or unknown successor"));
        }
    }

    Ok(())
}

pub(crate) fn validate_distributions(config: &Config) -> Result<()> {
    if config.distributions.is_empty() {
        return Ok(());
    }

    let mut ids = BTreeSet::new();
    let mut owners = BTreeSet::new();

    for legacy in &config.publications {
        for package in &legacy.packages {
            owners.insert((Provider::NuGet, package.id.to_ascii_lowercase()));
        }
    }

    let mut claims = BTreeMap::new();
    let mut slots = 0;
    if config.distributions.len() > 512 {
        return Err(invalid("section capacity"));
    }

    for d in &config.distributions {
        if !identifier(&d.id)
            || !identifier(&d.family)
            || !ids.insert(&d.id)
            || !label(&d.label)
            || d.label.is_empty()
            || d.source != "public"
            || !config.domains.iter().any(|domain| domain.id == d.domain)
            || d.members.is_empty() && d.manifest.is_none()
            || d.transitions.len() > 512
            || d.transitions
                .iter()
                .map(|t| t.from.len() + t.to.len())
                .sum::<usize>()
                > 8192
        {
            return Err(invalid("identity, source or domain"));
        }

        if let Some(id) = &d.project
            && !config
                .projects
                .iter()
                .any(|p| p.domain == d.domain && &p.id == id && p.visibility == Visibility::Public)
        {
            return Err(invalid("unknown or private project binding"));
        }

        if let Some(s) = &d.manifest {
            if d.provider != Provider::Npm
                || !source_ok(s)
                || d.project.is_none()
                || s.allowed.is_empty()
                || s.allowed.len() > 512
            {
                return Err(invalid("manifest authority"));
            }

            for rule in &s.allowed {
                let probe = rule
                    .strip_suffix("/*")
                    .map(|prefix| format!("{prefix}/sample"));
                if Provider::Npm
                    .canonical(probe.as_deref().unwrap_or(rule))
                    .is_none()
                {
                    return Err(invalid("manifest scope"));
                }

                let prefix = rule.strip_suffix('*');
                if claims.keys().any(|other: &&str| {
                    **other == *rule
                        || other.strip_suffix('*').is_some_and(|p| rule.starts_with(p))
                        || prefix.is_some_and(|p| other.starts_with(p))
                }) {
                    return Err(invalid("overlapping manifest claims"));
                }

                claims.insert(rule.as_str(), &d.id);
            }
        }

        let mut active = BTreeSet::new();
        for m in &d.members {
            let key = d
                .provider
                .canonical(&m.name)
                .ok_or_else(|| invalid("member name"))?;
            let report = matches!(d.provider, Provider::VsCodeMarketplace | Provider::WinGet);
            if !active.insert(key.clone())
                || !owners.insert((d.provider, key))
                || !label(&m.label)
                || !label(&m.group)
                || !label(&m.summary)
                || m.selectors.len() > 32
                || !m.planned && report != m.report.is_some()
                || m.report.as_ref().is_some_and(|r| !source_ok(r))
                || m.planned && m.report.is_some()
            {
                return Err(invalid("duplicate or invalid member"));
            }

            let mut selected = BTreeSet::new();
            for selector in m.channels() {
                if !selected.insert(selector) || !selector_ok(d.provider, m, selector) {
                    return Err(invalid("selector or target"));
                }

                slots += 1;
            }
        }

        if !d.transitions.is_empty() {
            lineage(d, &active)?;
        }
    }

    for d in config
        .distributions
        .iter()
        .filter(|d| d.provider == Provider::Npm)
    {
        for member in &d.members {
            if claims.iter().any(|(rule, owner)| {
                *owner != &d.id
                    && (*rule == member.name
                        || rule
                            .strip_suffix('*')
                            .is_some_and(|p| member.name.starts_with(p)))
            }) {
                return Err(invalid("cross-distribution membership claim"));
            }
        }
    }

    if slots > 4096 {
        return Err(invalid("selector capacity"));
    }

    Ok(())
}

/// Reconstruct derived destinations even for a detached state with no input snapshot.
fn destination_matches(provider: Provider, name: &str, version: &str, url: &str) -> bool {
    let mut facts = ReleaseFacts::default();
    match provider {
        Provider::WinGet => facts.revision = url.split('/').nth(6).map(str::to_owned),
        Provider::GitHubContainerRegistry => {
            let kind = if url.starts_with("https://github.com/orgs/") {
                "orgs"
            } else {
                "users"
            };
            facts.evidence.push(format!("ghcr:{kind}"));
        }
        _ => {}
    }

    provider.link(name, version, &facts).as_deref() == Some(url)
}

pub(crate) fn validate_sections(state: &ProfileState) -> Result<()> {
    if state.sections.is_empty() {
        return Ok(());
    }

    if state.sections.len() > 512
        || state
            .canvas
            .height
            .saturating_sub(crate::section_height(&state.sections, state.canvas.width))
            < 640
    {
        return Err(invalid("canvas height"));
    }

    let mut ids = BTreeSet::new();
    let mut total = 0;
    let mut owners = BTreeSet::new();
    for node in state
        .nodes
        .iter()
        .filter(|node| node.kind == crate::NodeKind::Package)
    {
        owners.insert((Provider::NuGet, node.label.to_ascii_lowercase()));
    }

    for section in &state.sections {
        if !ids.insert(&section.id)
            || !identifier(&section.id)
            || section.rows.is_empty()
            || section.layout == SectionMode::Auto
            || !label(&section.label)
            || section.label.is_empty()
            || !state
                .nodes
                .iter()
                .any(|node| node.id == format!("domain:{}", section.domain))
            || section.project.as_ref().is_some_and(|project| {
                !state.nodes.iter().any(|node| {
                    node.kind == crate::NodeKind::Project
                        && node.id.strip_prefix("project:") == Some(project)
                        && node.domain.as_ref() == Some(&section.domain)
                        && node.visibility == Some(Visibility::Public)
                })
            })
        {
            return Err(invalid("state section"));
        }

        let mut rows = BTreeSet::new();

        let mut grouping = BTreeMap::new();
        let mut blocks = BTreeSet::new();

        if !section.blocks().all(|block| blocks.insert(&block[0].group)) {
            return Err(invalid("noncontiguous subgroup"));
        }

        for row in &section.rows {
            let name = section
                .provider
                .canonical(&row.name)
                .ok_or_else(|| invalid("state member"))?;
            if !grouping.contains_key(&name) && !owners.insert((section.provider, name.clone())) {
                return Err(invalid("cross-section duplicate"));
            }

            let binding = (&row.name, &row.group, &row.summary);
            if grouping
                .insert(name.clone(), binding)
                .is_some_and(|prior| prior != binding)
            {
                return Err(invalid("conflicting member spelling, group or summary"));
            }

            let linked = matches!(row.status.as_str(), "live" | "fallback");
            if !rows.insert((name.clone(), &row.selector))
                || !section.provider.release_token(&row.selector)
                || !label(&row.label)
                || row.label.is_empty()
                || !label(&row.group)
                || !label(&row.summary)
                || !super::projection::metrics_ok(&row.metrics)
                || linked != row.url.is_some()
                || row.verified && section.provider != Provider::Npm
                || row.url.as_ref().is_some_and(|url| {
                    !destination_matches(section.provider, &row.name, &row.version, url)
                })
                || !linked
                    && (!matches!(
                        row.status.as_str(),
                        "missing" | "planned" | "invalid" | "withdrawn" | "unavailable"
                    ) || !row.version.is_empty()
                        || row.verified
                        || row.deprecated
                        || !row.metrics.is_empty())
            {
                return Err(invalid("state selection or link"));
            }

            total += 1;
        }

        if section.provider.published_count(&section.rows) != section.count || total > 4096 {
            return Err(invalid("count or capacity"));
        }
    }

    Ok(())
}
