//! Authored technology roles with an optional purpose and package scope.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::{Config, Edge, EdgeKind, Node, NodeKind, ProfileState, ProjectConfig, ValidationError};

/// Longest purpose that remains a caption beside a technology name.
const MAX_PURPOSE_BYTES: usize = 80;
/// Most projects that can lead a profile before the emphasis loses its meaning.
const MAX_FEATURED_PROJECTS: usize = 4;

/// How a project relates to a technology.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConnectionRole {
    /// Used to write or build the project.
    ImplementedWith,
    /// A tool, service or library the project works with.
    Integrates,
    /// A platform, database, format or language the project supports.
    Targets,
}

impl ConnectionRole {
    /// The graph relationship of the same meaning.
    pub fn edge_kind(self) -> EdgeKind {
        match self {
            Self::ImplementedWith => EdgeKind::ImplementedWith,
            Self::Integrates => EdgeKind::Integrates,
            Self::Targets => EdgeKind::Targets,
        }
    }
}

/// One role of one technology, annotating a plain reference of the same role if there is one.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectionConfig {
    /// Technology identifier in the same namespace as the project's plain references.
    pub technology: String,
    /// Relationship to the project.
    pub role: ConnectionRole,
    /// Short public explanation of what the technology does here.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub purpose: String,
    /// NuGet package that carries this relationship. It is omitted while the package is absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
}

fn invalid(owner: &str, reason: &str) -> ValidationError {
    ValidationError::InvalidValue(format!("connection of {owner}: {reason}"))
}

/// A purpose is a single trimmed line, never markup or a paragraph.
fn purpose_ok(value: &str) -> bool {
    value.len() <= MAX_PURPOSE_BYTES
        && value.trim() == value
        && !value.chars().any(char::is_control)
}

/// Check roles and package scopes. The caller resolves technology identifiers.
pub(crate) fn validate_connections(
    config: &Config,
    project: &ProjectConfig,
) -> Result<(), ValidationError> {
    let mut seen = BTreeSet::new();
    let group = config
        .publications
        .iter()
        .find(|group| group.id == project.id && group.domain == project.domain);

    for item in &project.connections {
        let package = item.package.as_deref().map(str::to_ascii_lowercase);
        if !purpose_ok(&item.purpose) {
            return Err(invalid(&project.id, "purpose must be one short line"));
        }

        if !seen.insert((&item.technology, item.role, package)) {
            return Err(invalid(&project.id, "duplicate technology role"));
        }

        let Some(package) = &item.package else {
            continue;
        };

        // WHY: A scoped package may be planned or discovered later, so absence is no error.
        // An ID that could never belong to this project is a mistake.
        let known = group.is_some_and(|group| {
            crate::package_matches(group, package)
                || group
                    .packages
                    .iter()
                    .any(|known| known.id.eq_ignore_ascii_case(package))
        });

        if !known {
            return Err(invalid(&project.id, "package belongs to no matching group"));
        }
    }

    Ok(())
}

/// Add purposes to existing references and append the remaining relationships.
///
/// Appended edges stay out of the README drawing, whose routes come from the plain references.
pub(crate) fn connect(project: &ProjectConfig, nodes: &[Node], edges: &mut Vec<Edge>) {
    let project_id = format!("project:{}", project.id);

    for item in &project.connections {
        let target = match &item.package {
            None => Some(&project_id),
            Some(package) => nodes
                .iter()
                .find(|node| {
                    node.kind == NodeKind::Package && node.label.eq_ignore_ascii_case(package)
                })
                .map(|node| &node.id),
        };

        let Some(target) = target else {
            continue;
        };

        let from = format!("technology:{}", item.technology);
        let kind = item.role.edge_kind();
        let purpose = (!item.purpose.is_empty()).then(|| item.purpose.clone());

        if let Some(edge) = edges
            .iter_mut()
            .find(|edge| edge.kind == kind && edge.from == from && &edge.to == target)
        {
            edge.purpose = purpose;

            continue;
        }

        edges.push(Edge {
            from,
            to: target.clone(),
            kind,
            weight: 0.35,
            show_in_readme: false,
            purpose,
        });
    }
}

/// Leading projects are named once by complete graph ID.
pub(crate) fn validate_featured(
    featured: &[String],
    known: impl Fn(&str) -> bool,
) -> Result<(), ValidationError> {
    let mut seen = BTreeSet::new();

    if featured.len() > MAX_FEATURED_PROJECTS
        || !featured
            .iter()
            .all(|id| id.starts_with("project:") && seen.insert(id))
    {
        return Err(ValidationError::InvalidValue(
            "featured projects must be at most four distinct project IDs".into(),
        ));
    }

    match featured.iter().find(|id| !known(id)) {
        Some(id) => Err(ValidationError::InvalidValue(format!(
            "unknown featured project: {id}"
        ))),
        None => Ok(()),
    }
}

/// Every entry of the display order is a distinct graph ID of a suitable kind.
pub(crate) fn validate_order(
    order: &crate::DisplayOrder,
    known: impl Fn(&str) -> bool,
) -> Result<(), ValidationError> {
    for (ids, kinds) in [
        (&order.projects, &["project:"][..]),
        (
            &order.release_lines,
            &["project:", "publication:", "section:"],
        ),
        (&order.technologies, &["technology:"]),
    ] {
        let mut seen = BTreeSet::new();

        for id in ids {
            // A section without any public row is absent from the graph.
            if !kinds.iter().any(|kind| id.starts_with(kind))
                || !seen.insert(id)
                || !(id.starts_with("section:") || known(id))
            {
                return Err(ValidationError::InvalidValue(format!(
                    "invalid entry in the display order: {id}"
                )));
            }
        }
    }

    Ok(())
}

/// Repeat the checks on a detached state, which has no configuration to consult.
pub(crate) fn validate_state_connections(state: &ProfileState) -> Result<(), ValidationError> {
    validate_featured(&state.presentation.featured, |id| {
        state
            .nodes
            .iter()
            .any(|node| node.kind == NodeKind::Project && node.id == id)
    })?;
    validate_order(&state.presentation.order, |id| {
        state.nodes.iter().any(|node| node.id == id)
    })?;

    for edge in &state.edges {
        let Some(purpose) = &edge.purpose else {
            continue;
        };

        if purpose.is_empty()
            || !purpose_ok(purpose)
            || !matches!(
                edge.kind,
                EdgeKind::ImplementedWith | EdgeKind::Integrates | EdgeKind::Targets
            )
        {
            return Err(invalid(&edge.to, "invalid purpose"));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests;
