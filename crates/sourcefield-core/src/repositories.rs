//! Public repositories that the page names without giving them a place as a project.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::registry::CacheWindow;
use crate::{
    Config, DataStatus, Edge, EdgeKind, Node, NodeKind, Snapshot, SnapshotMode, ValidationError,
    stable_version,
};

/// Prefix of the source key for the tags of one container image.
pub const IMAGE_SOURCE: &str = "image:";
/// Newest version per container image, keyed by the complete image name.
pub type ImageVersions = BTreeMap<String, String>;

const IMAGE_REGISTRY: &str = "ghcr.io/";
const IMAGE_NAME_BYTES: usize = 255;
const NODE_RADIUS: f32 = 12.0;

/// A public repository that is neither a project nor part of the README image.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepositoryConfig {
    /// Stable identifier, local to the file that describes the repository.
    pub id: String,
    /// Owning domain. An organization file leaves it empty because it describes only one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub domain: String,
    /// Public owner/repository name.
    pub repository: String,
    /// Approved public summary.
    pub summary: String,
    /// Optional key in the icon catalog. The page draws a neutral crystal without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Optional container image on GHCR, without a version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// Identifiers of the projects that use this repository.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub used_by: Vec<String>,
}

impl RepositoryConfig {
    /// Repository name without its owner, which the page shows as the title.
    pub fn label(&self) -> &str {
        self.repository
            .split_once('/')
            .map_or(self.repository.as_str(), |(_, name)| name)
    }

    /// Qualify every local reference when a profile imports the organization.
    pub(crate) fn scoped(&self, organization: &str) -> Self {
        let scoped = |id: &String| format!("{organization}/{id}");

        Self {
            id: scoped(&self.id),
            domain: organization.to_owned(),
            repository: self.repository.clone(),
            summary: self.summary.clone(),
            icon: self.icon.as_ref().map(|icon| {
                if icon.starts_with("builtin:") {
                    icon.clone()
                } else {
                    scoped(icon)
                }
            }),
            image: self.image.clone(),
            used_by: self.used_by.iter().map(scoped).collect(),
        }
    }
}

/// A container image with the newest version that its registry lists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContainerImage {
    /// Complete image name without a tag.
    pub name: String,
    /// Newest stable tag, absent when the registry has none or was not available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// Return the registry path of a supported image name, which carries neither tag nor digest.
pub fn image_path(image: &str) -> Option<&str> {
    let path = image.strip_prefix(IMAGE_REGISTRY)?;
    let valid = |part: &str| {
        let alphanumeric = |byte: &u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();

        part.as_bytes().first().is_some_and(alphanumeric)
            && part.as_bytes().last().is_some_and(alphanumeric)
            && part
                .bytes()
                .all(|byte| alphanumeric(&byte) || b"._-".contains(&byte))
    };

    (image.len() <= IMAGE_NAME_BYTES && path.contains('/') && path.split('/').all(valid))
        .then_some(path)
}

/// Rank a tag by its version. Only complete stable versions such as `1.4.0` or `v1.4.0` count,
/// so moving tags and the separate tags of one architecture never win.
pub fn image_version(tag: &str) -> Option<[u32; 4]> {
    let version = tag.strip_prefix('v').unwrap_or(tag);

    (version.split('.').count() == 3 && !version.contains('+'))
        .then(|| stable_version(version))
        .flatten()
}

/// Check every entry. Without the imports, references into them cannot be resolved yet.
pub(crate) fn validate(config: &Config, resolved: bool) -> Result<(), ValidationError> {
    let projects = config
        .projects
        .iter()
        .map(|project| project.id.as_str())
        .collect::<BTreeSet<_>>();
    let imported = |id: &str| {
        !resolved
            && id.split_once('/').is_some_and(|(organization, _)| {
                config
                    .imports
                    .iter()
                    .any(|import| import.id == organization)
            })
    };
    let occupied = config
        .projects
        .iter()
        .filter_map(|project| project.repository.as_deref())
        .map(str::to_ascii_lowercase)
        .collect();

    validate_entries(&config.repositories, occupied, |id| {
        projects.contains(id) || imported(id)
    })?;

    for entry in &config.repositories {
        let owner = config
            .domains
            .iter()
            .find(|domain| domain.id == entry.domain)
            .ok_or_else(|| ValidationError::UnknownDomain {
                owner: entry.id.clone(),
                domain: entry.domain.clone(),
            })?;

        if !entry
            .repository
            .split_once('/')
            .is_some_and(|(account, _)| account.eq_ignore_ascii_case(&owner.owner))
        {
            return Err(invalid(entry, "belongs to another account"));
        }
    }

    Ok(())
}

/// Checks that a profile and an organization file have in common.
pub(crate) fn validate_entries(
    entries: &[RepositoryConfig],
    mut occupied: BTreeSet<String>,
    project: impl Fn(&str) -> bool,
) -> Result<(), ValidationError> {
    let mut ids = BTreeSet::new();

    for entry in entries {
        if !ids.insert(entry.id.as_str()) {
            return Err(ValidationError::DuplicateId(node_id(&entry.id)));
        }

        crate::validate_repository_name(&entry.repository)?;

        // The last part of a qualified identifier still has to name the repository.
        if entry.id.rsplit('/').next() != Some(entry.label()) {
            return Err(invalid(
                entry,
                "needs the name of its GitHub repository as ID",
            ));
        }

        if entry.summary.trim().is_empty() {
            return Err(invalid(entry, "needs a summary"));
        }

        if !occupied.insert(entry.repository.to_ascii_lowercase()) {
            return Err(invalid(entry, "is already part of the profile"));
        }

        if entry
            .image
            .as_deref()
            .is_some_and(|image| image_path(image).is_none())
        {
            return Err(invalid(
                entry,
                "needs an image such as ghcr.io/owner/name, without a version",
            ));
        }

        let mut users = BTreeSet::new();

        for id in &entry.used_by {
            if !project(id) {
                return Err(invalid(entry, &format!("names the unknown project {id}")));
            }

            if !users.insert(id) {
                return Err(invalid(entry, &format!("names the project {id} twice")));
            }
        }
    }

    Ok(())
}

fn invalid(entry: &RepositoryConfig, problem: &str) -> ValidationError {
    ValidationError::InvalidValue(format!("repository {} {problem}", entry.id))
}

fn node_id(id: &str) -> String {
    format!("repository:{id}")
}

/// Add the repositories in display order, together with the projects that use them.
pub(crate) fn connect(
    config: &Config,
    snapshot: &Snapshot,
    nodes: &mut Vec<Node>,
    edges: &mut Vec<Edge>,
) {
    for entry in &config.repositories {
        let id = node_id(&entry.id);
        // The page arranges these nodes itself. The shared geometry only has to be valid.
        let [x, y] = config
            .domains
            .iter()
            .find(|domain| domain.id == entry.domain)
            .map_or([NODE_RADIUS; 2], |domain| domain.anchor);

        nodes.push(Node {
            image: entry.image.as_ref().map(|name| ContainerImage {
                name: name.clone(),
                version: snapshot.image_versions.get(name).cloned(),
            }),
            family_info: None,
            repository_caption: None,
            icon: entry.icon.clone(),
            display_stack: Vec::new(),
            label_prefix: None,
            id: id.clone(),
            label: entry.label().to_owned(),
            surface_label: entry.label().to_owned(),
            kind: NodeKind::Repository,
            domain: Some(entry.domain.clone()),
            x,
            y,
            radius: NODE_RADIUS,
            weight: 0.15,
            summary: entry.summary.clone(),
            details: Vec::new(),
            tags: Vec::new(),
            url: Some(format!("https://github.com/{}", entry.repository)),
            visibility: Some(crate::Visibility::Public),
            show_in_readme: false,
            visual: None,
            scope: None,
            family: None,
        });
        edges.extend(entry.used_by.iter().map(|project| Edge {
            from: format!("project:{project}"),
            to: id.clone(),
            kind: EdgeKind::Uses,
            weight: 0.12,
            show_in_readme: false,
            purpose: None,
        }));
    }
}

/// Whether a source key belongs to an image that the profile still names.
pub(crate) fn selects_image(config: &Config, image: &str) -> bool {
    config
        .repositories
        .iter()
        .any(|entry| entry.image.as_deref() == Some(image))
}

/// Reuse a recent version when the registry was not available. Every other result stays as it is.
pub(crate) fn restore_image_versions(
    config: &Config,
    snapshot: &mut Snapshot,
    cache: &Snapshot,
    window: &CacheWindow<'_>,
) {
    for image in config
        .repositories
        .iter()
        .filter_map(|entry| entry.image.as_ref())
    {
        let key = format!("{IMAGE_SOURCE}{image}");
        let reliable = cache.sources.iter().any(|source| {
            source.source == key && matches!(source.status, DataStatus::Live | DataStatus::Fallback)
        });
        let Some((version, date)) = cache
            .image_versions
            .get(image)
            .filter(|_| reliable)
            .zip(window.source_date(&key))
        else {
            continue;
        };
        let Some(source) = snapshot
            .sources
            .iter_mut()
            .find(|source| source.source == key && source.status == DataStatus::Missing)
        else {
            continue;
        };

        source.status = DataStatus::Fallback;
        snapshot.mode = SnapshotMode::Partial;
        snapshot
            .image_versions
            .insert(image.clone(), version.clone());
        snapshot.legacy_observed_at.insert(key, date.to_owned());
    }
}

#[cfg(test)]
mod tests;
