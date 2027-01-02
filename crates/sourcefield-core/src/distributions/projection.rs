//! Resolve authorized identities exactly once before generating any presentation.

use super::{
    Distribution, Observation, Provider, PublicationRow, PublicationSection, SectionMode,
    distribution_authority, validation::invalid,
};
use crate::{Config, Snapshot, ValidationError, registry::markdown_text};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

impl Provider {
    /// Count releases by repository and immutable tag, all other subjects by member.
    pub fn published_count(self, rows: &[PublicationRow]) -> usize {
        rows.iter()
            .filter(|r| r.url.is_some())
            .map(|r| {
                let version = (self == Self::GitHubReleases).then_some(&r.version);

                (&r.name, version)
            })
            .collect::<BTreeSet<_>>()
            .len()
    }
}

fn allowed(d: &Distribution, name: &str) -> bool {
    d.manifest.as_ref().is_some_and(|s| {
        s.allowed.iter().any(|entry| {
            entry == name
                || entry.strip_suffix("/*").is_some_and(|scope| {
                    name.split_once('/')
                        .is_some_and(|(owner, _)| owner == scope)
                })
        })
    })
}

/// Never carry an observation into a changed namespace or policy.
pub(crate) fn scope_observations(config: &Config, snapshot: &mut Snapshot) {
    if snapshot.observations.is_empty() {
        return;
    }

    let bindings = config
        .distributions
        .iter()
        .filter(|d| d.enabled)
        .map(|d| (d.id.as_str(), (d, distribution_authority(d))))
        .collect::<BTreeMap<_, _>>();

    snapshot.observations.retain(|o| {
        bindings
            .get(o.distribution.as_str())
            .is_some_and(|(d, key)| {
                key == &o.authority
                    && (allowed(d, &o.name)
                        || d.members.iter().any(|m| {
                            m.name == o.name && !m.planned && m.channels().any(|s| s == o.selector)
                        }))
            })
    });
}

fn field<'a>(item: &'a Observation, prefix: &str) -> Option<&'a str> {
    item.facts
        .evidence
        .iter()
        .find_map(|s| s.strip_prefix(prefix))
}

/// Counters come from public sources, but their unit and period become visible text.
pub(super) fn metrics_ok(metrics: &[super::PublicationMetric]) -> bool {
    metrics.len() <= 32
        && metrics.iter().all(|m| {
            [&m.kind, &m.period]
                .into_iter()
                .all(|s| !s.is_empty() && bounded(s))
        })
}

fn bounded(text: &str) -> bool {
    text.len() <= 512 && text.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
}

fn admitted(item: &Observation, d: &Distribution, fetched_at: &str) -> bool {
    let facts = &item.facts;
    let public = matches!(item.status.as_str(), "live" | "fallback");
    if !super::evidence::chronology(item, fetched_at)
        || !d.provider.release_token(&item.selector)
        || d.provider.canonical(&item.name).is_none()
        || facts.evidence.len() > 256
        || facts.artifacts.len() > 256
        || !metrics_ok(&facts.metrics)
        || !facts
            .evidence
            .iter()
            .chain(&facts.artifacts)
            .chain(&facts.digest)
            .chain(&facts.revision)
            .all(|s| bounded(s))
    {
        return false;
    }

    let report = matches!(d.provider, Provider::WinGet | Provider::VsCodeMarketplace);
    if !public {
        return !item.verified
            && item.version.is_empty()
            && matches!(
                item.status.as_str(),
                "invalid" | "missing" | "unavailable" | "withdrawn"
            )
            && (facts == &super::ReleaseFacts::default()
                || (report && item.status == "missing" && super::evidence::report(item, d)));
    }

    if !d.provider.release_token(&item.version) {
        return false;
    }

    let explicit = d
        .members
        .iter()
        .any(|m| !m.planned && m.name == item.name && m.channels().any(|s| s == item.selector));
    if !explicit || item.verified {
        return allowed(d, &item.name) && super::evidence::npm(item, d);
    }

    !report || super::evidence::report(item, d)
}

fn row(
    d: &Distribution,
    name: &str,
    selector: &str,
    planned: bool,
    item: Option<&Observation>,
) -> Result<PublicationRow, ValidationError> {
    let member = d.members.iter().find(|m| m.name == name);
    let status = item.map_or(if planned { "planned" } else { "missing" }, |i| {
        i.status.as_str()
    });
    let release = item.filter(|_| matches!(status, "live" | "fallback"));
    let url = release
        .map(|i| {
            d.provider
                .link(name, &i.version, &i.facts)
                .ok_or_else(|| invalid("destination"))
        })
        .transpose()?;
    let group = member
        .map(|m| m.group.as_str())
        .filter(|s| !s.is_empty())
        .or_else(|| item.and_then(|i| field(i, "group-label:").or_else(|| field(i, "group:"))))
        .unwrap_or_default();

    Ok(PublicationRow {
        name: name.into(),
        label: member
            .map(|m| m.label.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(name)
            .into(),
        group: group.into(),
        selector: selector.into(),
        version: release.map(|i| i.version.clone()).unwrap_or_default(),
        url,
        status: status.into(),
        deprecated: release.is_some_and(|i| i.facts.deprecated),
        verified: release.is_some_and(|i| i.verified),
        summary: member.map(|m| m.summary.clone()).unwrap_or_default(),
        metrics: release.map(|i| i.facts.metrics.clone()).unwrap_or_default(),
    })
}

fn resolve_layout(d: &Distribution, rows: &mut [PublicationRow]) -> SectionMode {
    let mut groups = BTreeMap::new();
    for row in rows.iter() {
        let rank = groups.len();
        groups.entry(row.group.clone()).or_insert(rank);
    }

    let layout = match d.layout {
        SectionMode::Auto if !rows.iter().all(PublicationRow::fits_compact) => {
            SectionMode::Detailed
        }
        SectionMode::Auto if groups.len() > 1 => SectionMode::Grouped,
        SectionMode::Auto => SectionMode::Compact,
        layout => layout,
    };

    if layout == SectionMode::Grouped {
        // WHY: Stable sort retains authored member and channel order within each group.
        rows.sort_by_key(|r| groups[&r.group]);
    }

    layout
}

pub(crate) fn project_sections(
    config: &Config,
    snapshot: &Snapshot,
) -> Result<Vec<PublicationSection>, ValidationError> {
    if config.distributions.is_empty() {
        return Ok(Vec::new());
    }

    let mut result = Vec::new();
    if snapshot.observations.len() > 4096 {
        return Err(invalid("observation capacity"));
    }

    if !super::evidence::references(config, snapshot) {
        return Err(invalid("conflicting registry reference"));
    }

    let mut scoped = BTreeMap::<_, Vec<_>>::new();
    for o in &snapshot.observations {
        scoped.entry(&o.distribution).or_default().push(o);
    }

    for d in config.distributions.iter().filter(|d| d.enabled) {
        let observed = scoped.remove(&d.id).unwrap_or_default();
        let mut index = BTreeMap::new();
        for &o in &observed {
            if !admitted(o, d, &snapshot.fetched_at)
                || index
                    .insert((o.name.as_str(), o.selector.as_str()), o)
                    .is_some()
            {
                return Err(invalid("duplicate or invalid observation"));
            }
        }

        let mut rows = Vec::with_capacity(observed.len().max(d.members.len()));
        for m in &d.members {
            if m.planned && observed.iter().any(|o| o.name == m.name && o.verified) {
                continue;
            }

            for selector in m.channels() {
                let item = index.remove(&(m.name.as_str(), selector));
                rows.push(row(d, &m.name, selector, m.planned, item)?);
            }
        }

        // WHY: The collector retains approved manifest order. Unverified candidates never
        // gain a public row through an unavailable or partial manifest.
        for item in observed {
            if item.verified && index.contains_key(&(item.name.as_str(), item.selector.as_str())) {
                rows.push(row(d, &item.name, &item.selector, false, Some(item))?);
            }
        }

        if rows.is_empty() {
            continue;
        }

        let count = d.provider.published_count(&rows);
        let layout = resolve_layout(d, &mut rows);

        result.push(PublicationSection {
            id: d.id.clone(),
            domain: d.domain.clone(),
            label: d.label.clone(),
            provider: d.provider,
            layout,
            rows,
            count,
            project: d.project.clone(),
        });
    }

    let order = &config.presentation.order;
    result.sort_by_key(|section| order.section_rank(&section.id, section.project.as_deref()));

    Ok(result)
}

/// Extend the existing bounded Markdown region with exactly the resolved section order.
pub fn render_sections_readme(config: &Config, sections: &[PublicationSection]) -> String {
    let mut output = crate::render_package_readme_prepared(config);
    if sections.is_empty() && config.distributions.is_empty() {
        return output;
    }

    const END: &str = "<!-- sourcefield:packages:end -->";
    output.truncate(output.len() - END.len());
    if !config.publications.iter().any(|p| p.show_in_readme) {
        output.truncate("<!-- sourcefield:packages:start -->\n".len());
    }

    for section in sections {
        let _ = writeln!(output, "\n### {}\n", markdown_text(&section.label));
        for group in section.blocks() {
            if section.layout == SectionMode::Grouped && !group[0].group.is_empty() {
                let _ = writeln!(output, "#### {}\n", markdown_text(&group[0].group));
            }

            for row in group {
                let name = markdown_text(&row.name);
                match &row.url {
                    Some(url) => {
                        let _ = write!(output, "- [{name}]({url}) {}", markdown_text(&row.version));
                    }
                    None => {
                        let _ = write!(output, "- {name} ({})", row.status);
                    }
                }

                if row.selector != "latest" {
                    let _ = write!(output, " [{}]", markdown_text(&row.selector));
                }

                if row.status == "fallback" {
                    output.push_str(" (cached)");
                }

                if row.deprecated {
                    output.push_str(" (deprecated)");
                }

                output.push('\n');
            }
        }
    }

    output.push_str(END);

    output
}
