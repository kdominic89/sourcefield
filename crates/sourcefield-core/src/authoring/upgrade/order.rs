//! Display order that a conversion has to keep.

use std::collections::BTreeMap;
use std::f64::consts::{PI, TAU};

use super::ImportedContent;
use crate::{Config, DisplayOrder, OrganizationManifest};

/// Arrange projects like the page did before the configuration could decide the order.
///
/// Every organization fills its places clockwise around its ring, led by the project with the
/// first package group. Everything else keeps the order of the file.
pub(super) fn arrange_like_earlier_page(config: &mut Config) {
    struct Entry {
        id: String,
        domain: String,
        at: [f32; 2],
    }

    let mut entries: Vec<_> = config
        .projects
        .iter()
        .map(|project| Entry {
            id: format!("project:{}", project.id),
            domain: project.domain.clone(),
            at: project.anchor,
        })
        .collect();
    let mut leading = BTreeMap::new();

    for group in &config.publications {
        // A package group of the same name belongs to the project, any other has its own place.
        let project = config
            .projects
            .iter()
            .find(|project| project.id == group.id);
        let (id, domain) = match project {
            Some(project) => (format!("project:{}", project.id), &project.domain),
            None => (format!("publication:{}", group.id), &group.domain),
        };

        if project.is_none() {
            entries.push(Entry {
                id: id.clone(),
                domain: domain.clone(),
                at: group.anchor,
            });
        }

        leading.entry(domain.clone()).or_insert(id);
    }

    let mut sequence: Vec<_> = entries.iter().map(|entry| entry.id.clone()).collect();

    for domain in config
        .domains
        .iter()
        .filter(|domain| domain.kind == "organization")
    {
        let angle = |at: [f32; 2]| {
            let x = f64::from(at[0]) - f64::from(domain.anchor[0]);
            let y = f64::from(domain.anchor[1]) - f64::from(at[1]);

            (y.atan2(x) - PI / 2.0 + 2.0 * TAU + 0.2) % TAU
        };
        let mut ring: Vec<_> = entries
            .iter()
            .filter(|entry| entry.domain == domain.id)
            .collect();

        ring.sort_by(|left, right| angle(left.at).total_cmp(&angle(right.at)));
        ring.reverse();

        let start = leading
            .get(&domain.id)
            .and_then(|id| ring.iter().position(|entry| entry.id == *id))
            .unwrap_or_default();
        ring.rotate_left(start);

        let ring: Vec<_> = ring.iter().map(|entry| entry.id.clone()).collect();
        refill(&mut sequence, &ring);
    }

    config.projects.sort_by_key(|project| {
        let id = format!("project:{}", project.id);

        sequence.iter().position(|entry| *entry == id)
    });
}

/// Put the members of a group into the positions that the group already has.
fn refill(sequence: &mut [String], group: &[String]) {
    let mut next = group.iter();

    for id in sequence.iter_mut().filter(|id| group.contains(id)) {
        if let Some(member) = next.next() {
            id.clone_from(member);
        }
    }
}

/// Bring an organization into the order that the profile shows.
pub(super) fn follow(manifest: &mut OrganizationManifest, composed: &Config) {
    let scope = manifest.id.clone();

    manifest.projects.sort_by_key(|item| {
        let id = format!("{scope}/{}", item.id);

        composed
            .projects
            .iter()
            .position(|project| project.id == id)
    });
    manifest.publications.sort_by_key(|item| {
        let id = format!("{scope}/{}", item.id);

        composed
            .publications
            .iter()
            .position(|group| group.id == id)
    });
    manifest.order.projects.clear();

    let prefix = format!("{scope}/");
    let lines: Vec<_> = lines(composed)
        .into_iter()
        .filter_map(|id| {
            let (kind, id) = id.split_once(':')?;

            Some(format!("{kind}:{}", id.strip_prefix(&prefix)?))
        })
        .collect();

    set_release_lines(manifest, lines);
}

/// Keep the release lines of an organization in the order of its file.
pub(super) fn keep_release_lines(manifest: &mut OrganizationManifest) {
    let lines = manifest
        .publications
        .iter()
        .map(|item| format!("publication:{}", item.id))
        .chain(
            manifest
                .distributions
                .iter()
                .map(|item| format!("section:{}", item.id)),
        )
        .collect();

    set_release_lines(manifest, lines);
}

/// Name the release lines only when they would not follow the projects.
fn set_release_lines(manifest: &mut OrganizationManifest, lines: Vec<String>) {
    let order = DisplayOrder {
        projects: manifest
            .projects
            .iter()
            .map(|item| format!("project:{}", item.id))
            .collect(),
        ..Default::default()
    };
    let mut derived = lines.clone();

    derived.sort_by_key(|id| match id.split_once(':') {
        Some(("publication", id)) => order.publication_rank(id),
        _ => {
            let id = id.trim_start_matches("section:");
            let project = manifest
                .distributions
                .iter()
                .find(|item| item.id == id)
                .and_then(|item| item.project.as_deref());

            order.section_rank(id, project)
        }
    });

    manifest.order.release_lines = if derived == lines {
        Vec::new()
    } else {
        without_repetitions(lines)
    };
}

/// A project can stand for its packages and for its distributions, but only once.
fn without_repetitions(lines: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();

    lines
        .into_iter()
        .filter(|id| seen.insert(super::super::write::local(id).to_owned()))
        .collect()
}

/// Let organizations with an order of their own decide about their places in the profile.
pub(super) fn follow_organizations(composed: &mut Config, imports: &[ImportedContent]) {
    let mut sequence: Vec<_> = composed
        .projects
        .iter()
        .map(|project| project.id.clone())
        .collect();

    for import in imports {
        let group: Vec<_> = import
            .manifest
            .projects
            .iter()
            .map(|project| format!("{}/{}", import.manifest.id, project.id))
            .collect();

        refill(&mut sequence, &group);
    }

    composed
        .projects
        .sort_by_key(|project| sequence.iter().position(|id| *id == project.id));
}

/// Names of the release lines in display order, without organizations that keep their own order.
pub(super) fn releases(config: &Config, imports: &[ImportedContent]) -> Vec<String> {
    let lines = lines(config)
        .into_iter()
        .filter(|id| {
            let name = super::super::write::local(id);

            !imports.iter().any(|import| {
                !import.rewrite && name.starts_with(&format!("{}/", import.manifest.id))
            })
        })
        .collect();

    without_repetitions(lines)
        .iter()
        .map(|id| super::super::write::local(id).to_owned())
        .collect()
}

/// Package groups and distributions in display order, as graph IDs.
fn lines(config: &Config) -> Vec<String> {
    let order = &config.presentation.order;
    let mut lines: Vec<_> = config
        .publications
        .iter()
        .map(|item| {
            (
                order.publication_rank(&item.id),
                format!("publication:{}", item.id),
            )
        })
        .chain(config.distributions.iter().map(|item| {
            (
                order.section_rank(&item.id, item.project.as_deref()),
                format!("section:{}", item.id),
            )
        }))
        .collect();

    lines.sort_by_key(|(rank, _)| *rank);

    lines.into_iter().map(|(_, id)| id).collect()
}
