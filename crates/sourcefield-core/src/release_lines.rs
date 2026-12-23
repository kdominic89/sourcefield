//! Release lines are independent of package counts and target framework majors.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::{
    Config, DataStatus, Node, NodeKind, PackageIndex, ProfileState, PublicationConfig, Snapshot,
    SnapshotMode, ValidationError, publication_owner, publication_repository,
};

/// A public owner/repository maps to its active lines, newest package major first.
pub type ReleaseLines = BTreeMap<String, Vec<ReleaseLine>>;

/// Public evidence for one active package major in one repository.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseLine {
    /// Package major from the release policy, independent of the .NET version.
    pub major: u32,
    /// Distinct target framework majors from this line's build properties, ascending.
    pub frameworks: Vec<u32>,
    /// Latest stable version per observed lowercase package ID. Absence means unknown.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub versions: BTreeMap<String, String>,
}

impl ReleaseLine {
    /// Find a published member without relying on the casing used by NuGet.
    pub fn version(&self, package_id: &str) -> Option<&str> {
        // Layout, the inspector and three SVG projections look up the same IDs repeatedly.
        // NuGet IDs are bounded ASCII, so folding the key needs no per-row allocation.
        let mut buffer = [0; crate::MAX_PACKAGE_ID_BYTES];
        let key = buffer.get_mut(..package_id.len())?;
        key.copy_from_slice(package_id.as_bytes());
        key.make_ascii_lowercase();

        self.versions
            .get(std::str::from_utf8(key).ok()?)
            .map(String::as_str)
    }

    /// Format the actual framework set without inferring support from the package version.
    pub fn framework_label(&self) -> String {
        let mut label = String::from(".NET ");

        for (index, major) in self.frameworks.iter().enumerate() {
            if index != 0 {
                label.push_str(" / ");
            }

            let _ = write!(label, "{major}");
        }

        label
    }
}

impl Snapshot {
    /// Borrow the scoped observations for one configured public repository.
    pub fn repository_lines(&self, repository: &str) -> &[ReleaseLine] {
        self.release_lines
            .get(repository)
            .map_or(&[], Vec::as_slice)
    }
}

impl ProfileState {
    /// Look up the active lines for a publication that explicitly selected its policy.
    pub fn publication_lines(&self, group: &Node) -> &[ReleaseLine] {
        if group.kind != NodeKind::Publication
            || !group
                .family_info
                .as_deref()
                .is_some_and(|info| info.release_policy)
        {
            return &[];
        }

        group
            .url
            .as_deref()
            .and_then(|url| url.strip_prefix("https://github.com/"))
            .and_then(|repo| self.release_lines.get(repo))
            .map_or(&[], Vec::as_slice)
    }
}

/// Parse stable NuGet components in numeric comparison order, padding omitted parts with zero.
/// Build metadata does not participate in precedence and is never used in links.
pub fn stable_version(value: &str) -> Option<[u32; 4]> {
    let core = match value.split_once('+') {
        Some((core, metadata)) => {
            if metadata.split('.').any(|part| {
                part.is_empty() || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            }) {
                return None;
            }

            core
        }
        None => value,
    };

    let mut parts = [0; 4];

    for (index, component) in core.split('.').enumerate() {
        if !component.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }

        *parts.get_mut(index)? = component.parse::<i32>().ok()? as u32;
    }

    Some(parts)
}

/// Format a normalized stable NuGet version, preserving nonzero fourth components.
pub fn normalized_version([major, minor, patch, revision]: [u32; 4]) -> String {
    if revision == 0 {
        format!("{major}.{minor}.{patch}")
    } else {
        format!("{major}.{minor}.{patch}.{revision}")
    }
}

/// Source status namespace for public policy and framework collection as one unit.
pub const RELEASE_POLICY_SOURCE: &str = "github:release-policy:";

/// Select only explicitly enabled, owner-scoped publications with a public project.
pub fn release_repository<'a>(config: &'a Config, group: &PublicationConfig) -> Option<&'a str> {
    if !group.show_in_readme
        || !group
            .family_info
            .as_deref()
            .is_some_and(|info| info.release_policy)
    {
        return None;
    }

    publication_owner(config, group)?;

    publication_repository(config, group)
}

/// Keep only selected repositories and observations backed by that family's public owner.
/// Filtering before hashing also prevents a previously authorized import leaking into history.
pub(crate) fn scope_lines(config: &Config, snapshot: &mut Snapshot) {
    if snapshot.release_lines.is_empty() {
        return;
    }

    let selected = config
        .publications
        .iter()
        .filter_map(|group| release_repository(config, group).map(|repository| (repository, group)))
        .collect::<BTreeMap<_, _>>();

    if selected.is_empty() {
        snapshot.release_lines.clear();

        return;
    }

    let packages = PackageIndex::new(&snapshot.packages);

    snapshot.release_lines.retain(|repo, lines| {
        let Some(group) = selected.get(repo.as_str()) else {
            return false;
        };

        for line in lines {
            line.versions.retain(|id, _| {
                let Some(package) = packages.get(id) else {
                    return false;
                };

                eligible_member(config, group, package)
            });
        }

        true
    });
}

/// Keep the same membership and owner rules for cached policy reads and scoped output.
fn eligible_member(
    config: &Config,
    group: &PublicationConfig,
    package: &crate::PackageSnapshot,
) -> bool {
    package
        .version
        .as_deref()
        .is_some_and(|version| !version.trim().is_empty())
        && package
            .owner
            .as_deref()
            .zip(publication_owner(config, group))
            .is_some_and(|(owner, expected)| owner.eq_ignore_ascii_case(expected))
        && (crate::package_matches(group, &package.id)
            || group
                .packages
                .iter()
                .any(|entry| entry.id.eq_ignore_ascii_case(&package.id)))
}

/// Validate observations before layout and again when a detached history state is loaded.
pub(crate) fn validate_lines(lines: &ReleaseLines) -> Result<(), ValidationError> {
    for entries in lines.values() {
        if !(1..=crate::MAX_RELEASE_LINES).contains(&entries.len())
            || !entries.is_sorted_by(|left, right| left.major > right.major)
        {
            return Err(invalid("expected one to four distinct descending majors"));
        }

        for line in entries {
            if line.major > crate::MAX_RELEASE_MAJOR
                || !(1..=crate::MAX_RELEASE_FRAMEWORKS).contains(&line.frameworks.len())
                || !line
                    .frameworks
                    .iter()
                    .all(|n| (1..=crate::MAX_RELEASE_MAJOR).contains(n))
                || !line.frameworks.is_sorted_by(|left, right| left < right)
            {
                return Err(invalid("invalid major or target framework list"));
            }

            for (id, version) in &line.versions {
                if !crate::valid_package_id(id)
                    || id.bytes().any(|byte| byte.is_ascii_uppercase())
                    || !stable_version(version).is_some_and(|parts| {
                        parts[0] == line.major && normalized_version(parts) == *version
                    })
                {
                    return Err(invalid(
                        "expected lowercase package ID and stable version matching the line",
                    ));
                }
            }
        }
    }

    Ok(())
}

/// Reject detached rows attributed to plans, unrelated families or unselected repositories.
pub(crate) fn validate_members<'a>(
    state: &ProfileState,
    group: &'a Node,
    members: Vec<&str>,
    seen: &mut BTreeSet<&'a str>,
) -> Result<(), ValidationError> {
    let repo = group
        .url
        .as_deref()
        .and_then(|url| url.strip_prefix("https://github.com/"))
        .filter(|_| group.show_in_readme)
        .ok_or_else(|| invalid("missing public repository"))?;

    crate::validate_repository_name(repo)?;

    // History loads without its configuration. Bind a stored repository to the same
    // public project the collector would have selected at generation time.
    let id = group.id.strip_prefix("publication:");
    if id.is_none()
        || !state.nodes.iter().any(|project| {
            project.kind == NodeKind::Project
                && project.id.strip_prefix("project:") == id
                && project.domain == group.domain
                && project.visibility == Some(crate::Visibility::Public)
                && project.show_in_readme
                && project.url == group.url
        })
    {
        return Err(invalid("missing paired public project"));
    }

    let Some(lines) = state.release_lines.get(repo) else {
        return Ok(());
    };

    if !seen.insert(repo) {
        return Err(invalid("repository claimed by multiple families"));
    }

    let ids = members
        .into_iter()
        .map(str::to_ascii_lowercase)
        .collect::<BTreeSet<_>>();

    if lines
        .iter()
        .flat_map(|line| line.versions.keys())
        .any(|id| !ids.contains(id))
    {
        return Err(invalid("version outside the published family"));
    }

    Ok(())
}

/// Recover dated majors and targets for missing policies. Call before pagination so
/// live NuGet histories, including delistings, decide which versions are visible.
/// With already collected packages, use their verified heads as the available evidence.
pub fn restore_release_policies(config: &Config, snapshot: &mut Snapshot, cache: &Snapshot) {
    if cache.release_lines.is_empty()
        || !snapshot.sources.iter().any(|entry| {
            entry.status == DataStatus::Missing && entry.source.starts_with(RELEASE_POLICY_SOURCE)
        })
        || cache.schema_version != 1
        || !crate::usable_observation(cache)
        || validate_lines(&cache.release_lines).is_err()
    {
        return;
    }

    // Before registry pagination no package index or cached version strings are needed.
    let old = (!snapshot.packages.is_empty()).then(|| PackageIndex::new(&cache.packages));

    for group in &config.publications {
        let Some(repo) = release_repository(config, group) else {
            continue;
        };

        if snapshot.release_lines.contains_key(repo) {
            continue;
        }

        let key = format!("{RELEASE_POLICY_SOURCE}{repo}");
        let Some(source) = snapshot
            .sources
            .iter_mut()
            .find(|source| source.source == key && source.status == DataStatus::Missing)
        else {
            continue;
        };

        let Some(lines) = cached_lines(cache, repo, &key) else {
            continue;
        };

        let mut targets = lines
            .iter()
            .map(|line| ReleaseLine {
                major: line.major,
                frameworks: line.frameworks.clone(),
                versions: BTreeMap::new(),
            })
            .collect::<Vec<_>>();

        if let Some(old) = &old
            && let Some(owner) = publication_owner(config, group)
        {
            let members = snapshot
                .packages
                .iter()
                .filter(|item| eligible_member(config, group, item));

            reconcile_heads(&mut targets, lines, members, old, owner);
        }

        snapshot.release_lines.insert(repo.to_owned(), targets);
        source.status = DataStatus::Fallback;
        snapshot.mode = SnapshotMode::Partial;
    }
}

/// A missing or contradictory source cannot authorize either targets or versions.
fn cached_lines<'a>(cache: &'a Snapshot, repo: &str, key: &str) -> Option<&'a [ReleaseLine]> {
    let lines = cache.release_lines.get(repo)?;
    let mut provenance = cache
        .sources
        .iter()
        .filter(|old| old.source == key)
        .peekable();

    provenance.peek()?;

    provenance
        .all(|old| matches!(old.status, DataStatus::Live | DataStatus::Fallback))
        .then_some(lines)
}

/// For callers with only package heads, reconcile a newly recovered policy with the
/// verified observations already in hand. A full registry pass supplies its own history.
fn reconcile_heads<'a>(
    active: &mut [ReleaseLine],
    cached: &[ReleaseLine],
    members: impl Iterator<Item = &'a crate::PackageSnapshot>,
    old: &PackageIndex<'_>,
    owner: &str,
) {
    for package in members {
        let fresh = package.version.as_deref().and_then(stable_version);
        let id = package.id.to_ascii_lowercase();

        for (line, previous) in active.iter_mut().zip(cached) {
            if let Some(parts) = fresh.filter(|parts| parts[0] == line.major) {
                line.versions.insert(id.clone(), normalized_version(parts));
            } else if let Some(version) = previous.versions.get(&id)
                && owner_matches(old, &id, owner)
            {
                line.versions.insert(id.clone(), version.clone());
            }
        }
    }
}

/// A transfer can leave a valid policy key attached to an obsolete package owner.
fn owner_matches(index: &PackageIndex<'_>, id: &str, owner: &str) -> bool {
    index
        .get(id)
        .and_then(|item| item.owner.as_deref())
        .is_some_and(|actual| actual.eq_ignore_ascii_case(owner))
}

/// A registry failure only permits restoring versions on a still-active line with
/// unchanged framework targets, including when both sources failed independently.
pub(crate) fn restore_lines(config: &Config, snapshot: &mut Snapshot, cache: &Snapshot) {
    if cache.release_lines.is_empty() || cache.schema_version != 1 {
        return;
    }

    let restored = snapshot
        .sources
        .iter()
        .filter(|status| status.status == DataStatus::Fallback)
        .filter_map(|status| status.source.strip_prefix("nuget:"))
        .collect::<BTreeSet<_>>();

    if restored.is_empty() || validate_lines(&cache.release_lines).is_err() {
        return;
    }

    let cached_packages = PackageIndex::new(&cache.packages);

    for group in &config.publications {
        let Some(repo) = release_repository(config, group) else {
            continue;
        };

        let key = format!("{RELEASE_POLICY_SOURCE}{repo}");
        let Some(lines) = cached_lines(cache, repo, &key) else {
            continue;
        };

        let Some(active) = snapshot.release_lines.get_mut(repo) else {
            continue;
        };

        let Some(owner) = publication_owner(config, group) else {
            continue;
        };

        if snapshot.sources.iter().any(|source| {
            source.source == key && matches!(source.status, DataStatus::Live | DataStatus::Fallback)
        }) {
            restore_versions(active, lines, |id| {
                restored.contains(id) && owner_matches(&cached_packages, id, owner)
            });
        }
    }
}

/// Never replace a current observation, including a newer stable version on the same line.
fn restore_versions(
    active: &mut [ReleaseLine],
    cached: &[ReleaseLine],
    eligible: impl Fn(&str) -> bool,
) {
    for line in active {
        let Some(old) = cached
            .iter()
            .find(|old| old.major == line.major && old.frameworks == line.frameworks)
        else {
            continue;
        };

        for (id, version) in &old.versions {
            if eligible(id) && !line.versions.contains_key(id) {
                line.versions.insert(id.clone(), version.clone());
            }
        }
    }
}

fn invalid(message: &str) -> ValidationError {
    ValidationError::InvalidValue(format!("release lines: {message}"))
}

#[cfg(test)]
mod tests;
