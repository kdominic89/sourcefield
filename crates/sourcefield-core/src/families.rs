//! Package families preserve planned metadata outside the published graph inventory.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{EdgeKind, NodeKind, ProfileState, ValidationError, valid_package_id};

#[cfg(test)]
mod tests;

/// Optional family presentation and plans owned by one canonical publication.
///
/// A planned package is deliberately not a package node. Its ID is reserved until the
/// registry supplies an owner-verified version or the author explicitly publishes it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicationFamily {
    /// Read active package majors and target frameworks from the paired public repository.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub release_policy: bool,
    /// Optional family-specific text accent when it differs from the project orbit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<crate::IconColor>,
    /// Ordered provider or feature badges shown in the compact layout.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub badges: Vec<FamilyBadge>,
    /// Exact published or planned package ID to catalog key for detailed package rows.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub package_icons: BTreeMap<String, String>,
    /// Authored entries without a registry URL, observed version or download count.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub planned: Vec<PlannedPackage>,
}

/// A compact label with optional artwork and a link derived from a published member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FamilyBadge {
    /// Short provider or capability name in display order.
    pub label: String,
    /// Exact family member ID. Planned targets remain plain text until publication.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    /// Optional catalog key for the visual preceding the label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// A future package reserved under an approved owner and discovery root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlannedPackage {
    /// Canonical NuGet ID, including original letter case.
    pub id: String,
    /// Short member label retained when verified discovery promotes this package.
    pub label: String,
    /// Approved public description retained after promotion.
    pub summary: String,
}

impl PublicationFamily {
    /// Enumerate every usage for catalog admission, resource accounting and extraction.
    pub fn icon_references(&self) -> impl Iterator<Item = &str> + Clone {
        self.package_icons
            .values()
            .map(String::as_str)
            .chain(self.badges.iter().filter_map(|badge| badge.icon.as_deref()))
    }

    /// Visit each key for lossless qualification and localization at the import boundary.
    pub fn icon_references_mut(&mut self) -> impl Iterator<Item = &mut String> {
        self.package_icons.values_mut().chain(
            self.badges
                .iter_mut()
                .filter_map(|badge| badge.icon.as_mut()),
        )
    }

    /// Share member and text validation between configuration and detached state inputs.
    pub(crate) fn validate<'a>(
        &'a self,
        published: impl Iterator<Item = &'a str>,
    ) -> Result<(), ValidationError> {
        let members = published
            .chain(self.planned.iter().map(|plan| plan.id.as_str()))
            .collect::<BTreeSet<_>>();

        if self.badges.len() > 8 {
            return Err(invalid("a publication supports at most eight badges"));
        }

        for plan in &self.planned {
            if !valid_package_id(&plan.id) {
                return Err(invalid("invalid planned package identifier"));
            }

            single_line(&plan.label, 100)?;
            single_line(&plan.summary, 256)?;
        }

        for badge in &self.badges {
            single_line(&badge.label, 64)?;
        }

        // WHY: Matching exact authored spelling keeps badge and icon references stable
        // even when registry observations use another case for the same NuGet identity.
        let targets = self
            .badges
            .iter()
            .filter_map(|badge| badge.package.as_ref())
            .chain(self.package_icons.keys());

        for target in targets {
            if !members.contains(target.as_str()) {
                return Err(invalid("package reference outside its family"));
            }
        }

        Ok(())
    }
}

/// Validate detached historical state independently of the authored configuration.
pub(crate) fn validate_families(state: &ProfileState) -> Result<(), ValidationError> {
    crate::release_lines::validate_lines(&state.release_lines)?;

    if state.release_lines.is_empty() && !state.nodes.iter().any(|node| node.family_info.is_some())
    {
        return Ok(());
    }

    let plans = state
        .nodes
        .iter()
        .filter_map(|node| node.family_info.as_deref())
        .map(|family| family.planned.len())
        .sum::<usize>();

    if state.nodes.len().saturating_add(plans) > crate::MAX_GRAPH_NODES {
        return Err(invalid("planned packages exceed runtime graph capacity"));
    }

    let mut identities = BTreeSet::new();
    let mut published = BTreeMap::new();

    for node in &state.nodes {
        if node.kind == NodeKind::Package {
            if !identities.insert(node.label.to_ascii_lowercase()) {
                return Err(ValidationError::DuplicateId(node.label.clone()));
            }

            published.insert(node.id.as_str(), node.label.as_str());
        }
    }

    let extra = crate::section_packages(&state.sections);
    if extra > 0 && state.stats.package_downloads.is_some() {
        return Err(invalid("incomparable package totals"));
    }

    if state.stats.package_count as usize != published.len() + extra {
        return Err(invalid(
            "published package count differs from package nodes",
        ));
    }

    let mut members = BTreeMap::<_, Vec<_>>::new();

    for edge in &state.edges {
        if edge.kind == EdgeKind::Publishes
            && let Some(&label) = published.get(edge.to.as_str())
        {
            members.entry(edge.from.as_str()).or_default().push(label);
        }
    }

    let mut repositories = BTreeSet::new();

    for node in &state.nodes {
        let Some(family) = &node.family_info else {
            continue;
        };

        if node.kind != NodeKind::Publication {
            return Err(invalid("family metadata requires publication nodes"));
        }

        for plan in &family.planned {
            if !identities.insert(plan.id.to_ascii_lowercase()) {
                return Err(ValidationError::DuplicateId(plan.id.clone()));
            }

            if state
                .packages
                .iter()
                .any(|entry| entry.id.eq_ignore_ascii_case(&plan.id))
            {
                return Err(invalid(
                    "planned package has an unexpected registry observation",
                ));
            }
        }

        let ids = members.remove(node.id.as_str()).unwrap_or_default();
        family.validate(ids.iter().copied())?;

        if family.release_policy {
            crate::release_lines::validate_members(state, node, ids, &mut repositories)?;
        }
    }

    if repositories.len() != state.release_lines.len() {
        return Err(invalid("unexpected repository in release lines"));
    }

    Ok(())
}

fn single_line(text: &str, limit: usize) -> Result<(), ValidationError> {
    if text.is_empty()
        || text.trim() != text
        || text.chars().any(char::is_control)
        || text.chars().count() > limit
    {
        return Err(ValidationError::InvalidValue(format!(
            "family text must be nonempty trimmed single-line text of at most {limit} characters"
        )));
    }

    Ok(())
}

fn invalid(message: &str) -> ValidationError {
    ValidationError::InvalidValue(message.into())
}
