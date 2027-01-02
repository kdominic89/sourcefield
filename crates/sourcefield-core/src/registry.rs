//! Owner-scoped publication discovery, cached provenance, and README projection.
use std::cmp::Ordering;
use std::fmt::Write as _;

use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::{
    Config, DataStatus, PackageConfig, PackageSnapshot, PublicationConfig, Snapshot, SnapshotMode,
    SourceStatus,
};

/// Compare NuGet identifiers without allocating lowercase keys on every lookup.
fn compare_ids(left: &str, right: &str) -> Ordering {
    // WHY: Package families share long roots. Compare suffixes first in private indexes.
    // The presentation order still uses the original, case-sensitive package IDs.
    left.as_bytes()
        .iter()
        .rev()
        .map(u8::to_ascii_lowercase)
        .cmp(right.as_bytes().iter().rev().map(u8::to_ascii_lowercase))
}

impl PackageSnapshot {
    /// Cached NuGet data requires both a version and a download count, including zero.
    pub fn is_complete(&self) -> bool {
        self.version.is_some() && self.total_downloads.is_some()
    }
}

/// Borrowed case-insensitive NuGet observations shared by graph and presentation lookups.
pub struct PackageIndex<'a> {
    packages: Vec<&'a PackageSnapshot>,
}

impl<'a> PackageIndex<'a> {
    /// Index references without copying package strings or changing the snapshot's order.
    pub fn new(packages: &'a [PackageSnapshot]) -> Self {
        let mut packages = packages.iter().collect::<Vec<_>>();

        // WHY: Stable sorting preserves the last observation for repeated NuGet IDs.
        packages.sort_by(|left, right| compare_ids(&left.id, &right.id));

        Self { packages }
    }

    /// Resolve the last observation with the requested ID, ignoring ASCII case.
    pub fn get(&self, id: &str) -> Option<&'a PackageSnapshot> {
        let end = self
            .packages
            .partition_point(|entry| !compare_ids(&entry.id, id).is_gt());

        self.packages[..end]
            .last()
            .copied()
            .filter(|entry| entry.id.eq_ignore_ascii_case(id))
    }
}

/// Resolve a group-specific owner, falling back to the authored default owner.
pub fn publication_owner<'a>(
    config: &'a Config,
    publication: &'a PublicationConfig,
) -> Option<&'a str> {
    publication
        .owner
        .as_deref()
        .or(config.collection.nuget_owner.as_deref())
}

/// Match an approved package root without admitting lookalike prefixes.
pub fn package_matches(publication: &PublicationConfig, id: &str) -> bool {
    if !valid_package_id(id) {
        return false;
    }

    publication
        .discovery_prefixes
        .iter()
        .any(|prefix| package_id_has_root(id, prefix))
}

/// Expand only verified owner packages within configured publication families.
/// Authored package positions remain stable; newly published adapters append below them.
pub fn expanded_config(config: &Config, snapshot: &Snapshot) -> Config {
    let mut expanded = config.clone();
    let mut grew = false;
    let positioned = config.presentation.publication_layout.is_legacy();

    for group in &mut expanded.publications {
        let Some(owner) = publication_owner(config, group) else {
            continue;
        };

        // WHY: Compare against the fixed authored list before appending any new packages.
        // This keeps the common unchanged case free of additional IDs and anchor passes.
        let mut additions = snapshot
            .packages
            .iter()
            .filter(|package| {
                package
                    .version
                    .as_deref()
                    .is_some_and(|version| !version.trim().is_empty())
                    && package
                        .owner
                        .as_deref()
                        .is_some_and(|actual| actual.eq_ignore_ascii_case(owner))
                    && package_matches(group, &package.id)
                    && !group
                        .packages
                        .iter()
                        .any(|known| known.id.eq_ignore_ascii_case(&package.id))
            })
            .map(|package| package.id.as_str())
            .collect::<Vec<_>>();

        if additions.is_empty() {
            continue;
        }

        // WHY: Choose the same spelling for duplicate observations regardless of source order.
        additions.sort_unstable_by(|a, b| compare_ids(a, b).then_with(|| a.cmp(b)));
        additions.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        let before = group.packages.len();
        let mut next = positioned.then(|| next_package_anchor(group));

        if let Some(family) = &mut group.family_info
            && !family.planned.is_empty()
        {
            // Reserve every planned ID before normal discovery. Otherwise a preview seed
            // could bypass eligibility merely by matching the group's discovery prefix.
            let dated = usable_observation(snapshot);
            family.planned.retain(|plan| {
                let Ok(index) = additions.binary_search_by(|id| compare_ids(id, &plan.id)) else {
                    return true;
                };

                additions.remove(index);

                if !dated || !confirmed_plan(snapshot, &plan.id) {
                    return true;
                }

                // Promotion supplies a fallback title. An explicit consumer label wins.
                group
                    .label_overrides
                    .entry(plan.id.clone())
                    .or_insert_with(|| plan.label.clone());
                group.packages.push(discovered_package(
                    &group.id,
                    &plan.id,
                    plan.summary.clone(),
                    &mut next,
                ));

                false
            });
        }

        additions.sort_unstable();

        for id in additions {
            let summary = format!("{} package", package_label(group, id));

            group
                .packages
                .push(discovered_package(&group.id, id, summary, &mut next));
        }

        grew |= group.packages.len() > before;
    }

    if grew && positioned {
        shift_publication_rows(config, &mut expanded);
    }

    expanded
}

/// Keep unconfirmed plans out of effective captures and public state, including replay.
/// The caller has already selected approved owners and bounded discovery prefixes.
pub(crate) fn retain_confirmed_plans(config: &Config, snapshot: &mut Snapshot) {
    let plans = config
        .publications
        .iter()
        .filter_map(|group| group.family_info.as_deref())
        .flat_map(|family| &family.planned);

    if snapshot.packages.is_empty() || plans.clone().next().is_none() {
        return;
    }

    let dated = usable_observation(snapshot);
    let unconfirmed = plans
        .filter(|plan| !dated || !confirmed_plan(snapshot, &plan.id))
        .map(|plan| plan.id.as_str())
        .collect::<Vec<_>>();

    snapshot.packages.retain(|package| {
        !unconfirmed
            .iter()
            .any(|id| id.eq_ignore_ascii_case(&package.id))
    });
}

/// Only an unambiguous observation can promote a plan. The caller checks ownership.
fn confirmed_plan(snapshot: &Snapshot, id: &str) -> bool {
    let mut matching = snapshot
        .packages
        .iter()
        .filter(|item| item.id.eq_ignore_ascii_case(id));

    let Some(package) = matching.next() else {
        return false;
    };

    if matching.next().is_some()
        || package
            .version
            .as_deref()
            .is_none_or(|v| v.trim().is_empty())
    {
        return false;
    }

    let source = format!("nuget:{id}");

    !snapshot.sources.iter().any(|entry| {
        entry.source.eq_ignore_ascii_case(&source)
            && matches!(entry.status, DataStatus::Missing | DataStatus::Preview)
    })
}

/// Adaptive views place rows after expansion, whereas legacy captures need fixed anchors.
fn discovered_package(
    family: &str,
    id: &str,
    summary: String,
    next: &mut Option<[f32; 2]>,
) -> PackageConfig {
    let anchor = *next;

    if let Some(point) = next {
        point[1] += crate::PACKAGE_ROW_SPACING;
    }

    PackageConfig {
        id: id.into(),
        family: family.into(),
        summary,
        url: format!("https://www.nuget.org/packages/{id}/"),
        anchor,
    }
}

/// Resolve authored positions once in graph order and return the first free row.
fn next_package_anchor(group: &mut PublicationConfig) -> [f32; 2] {
    // WHY: Discoveries may sort before existing packages. Freeze implicit positions first.
    group
        .packages
        .sort_unstable_by(|left, right| left.id.cmp(&right.id));
    let mut next = crate::default_package_anchor(group.anchor, 0);

    for (index, package) in group.packages.iter_mut().enumerate() {
        let anchor = crate::package_anchor(group.anchor, package, index);
        package.anchor = Some(anchor);

        if index == 0 {
            next[0] = anchor[0];
            next[1] = anchor[1] + crate::PACKAGE_ROW_SPACING;
        } else {
            next[1] = next[1].max(anchor[1] + crate::PACKAGE_ROW_SPACING);
        }
    }

    next
}

/// Shift each publication row by the cumulative growth of preceding rows.
fn shift_publication_rows(config: &Config, expanded: &mut Config) {
    // WHY: Expansion only appends packages, so matching groups by index remains stable.
    // Row membership must use the original coordinates before any shifts are applied.
    let mut indices = (0..config.publications.len()).collect::<Vec<_>>();
    let row = |index: &usize| config.publications[*index].anchor[1];
    indices.sort_unstable_by(|left, right| row(left).total_cmp(&row(right)));
    let mut shift = 0.0_f32;

    for columns in indices.chunk_by(|left, right| row(left) == row(right)) {
        let mut original = 0;
        let mut current = 0;

        for &index in columns {
            let group = &mut expanded.publications[index];
            original = original.max(config.publications[index].packages.len());
            current = current.max(group.packages.len());
            group.anchor[1] += shift;

            for package in &mut group.packages {
                if let Some(anchor) = &mut package.anchor {
                    anchor[1] += shift;
                }
            }
        }

        shift += current.saturating_sub(original) as f32 * crate::PACKAGE_ROW_SPACING;
    }

    expanded.render.height = expanded.render.height.saturating_add(shift as u32);
}

/// Compact a row label while preserving its full ID in links and accessible text.
pub fn package_label(group: &PublicationConfig, id: &str) -> String {
    if let Some(label) = group.label_overrides.get(id) {
        return label.clone();
    }

    if id == group.label
        && let Some(label) = &group.core_label
    {
        return label.clone();
    }

    id.strip_prefix(&group.label_prefix)
        .unwrap_or(id)
        .to_string()
}

/// Whether a capture can serve as a dated observation after live collection fails.
/// Preview seeds and absent or malformed RFC 3339 timestamps are never fallback evidence.
/// Live, partial, and fallback captures retain their original observation date; this predicate
/// does not assert freshness or authorize private data. Per-source eligibility is checked separately.
pub fn usable_observation(snapshot: &Snapshot) -> bool {
    snapshot.mode != SnapshotMode::Preview
        && OffsetDateTime::parse(&snapshot.fetched_at, &Rfc3339).is_ok()
}

/// Check the refresh clock independently of the timestamps of each restored source.
/// A partial refresh cannot renew evidence that originated in an older generation.
pub(crate) struct CacheWindow<'a> {
    cache: &'a Snapshot,
    captured: OffsetDateTime,
    now: OffsetDateTime,
}

impl<'a> CacheWindow<'a> {
    fn at(cache: &'a Snapshot, now: OffsetDateTime) -> Option<Self> {
        let captured = OffsetDateTime::parse(&cache.fetched_at, &Rfc3339).ok()?;

        if !matches!(cache.schema_version, 1 | 2)
            || cache.mode == SnapshotMode::Preview
            || captured > now
            || now - captured >= time::Duration::hours(36)
        {
            return None;
        }

        Some(Self {
            cache,
            captured,
            now,
        })
    }

    pub(crate) fn for_refresh(cache: &'a Snapshot, snapshot: &Snapshot) -> Option<Self> {
        let now = if snapshot.fetched_at.is_empty() {
            OffsetDateTime::now_utc()
        } else {
            OffsetDateTime::parse(&snapshot.fetched_at, &Rfc3339).ok()?
        };

        Self::at(cache, now)
    }

    pub(crate) fn source_date(&self, key: &str) -> Option<&'a str> {
        if let Some(date) = self.cache.legacy_observed_at.get(key) {
            let at = OffsetDateTime::parse(date, &Rfc3339).ok()?;

            return (at <= self.captured && self.now - at < time::Duration::hours(36))
                .then_some(date.as_str());
        }

        // WHY: Older partial captures can contain a fallback without its own date.
        // The enclosing refresh time only dates successful reads in that generation.
        if self.cache.mode == SnapshotMode::Partial
            && self.cache.sources.iter().any(|source| {
                source.source.eq_ignore_ascii_case(key) && source.status == DataStatus::Fallback
            })
        {
            return None;
        }

        Some(&self.cache.fetched_at)
    }
}

/// Check the exclusive 36-hour age limit before substituting an entire legacy capture.
/// Typed distribution evidence is rechecked separately by the online collector.
pub fn fallback_eligible(cache: &Snapshot, now: OffsetDateTime) -> bool {
    let Some(window) = CacheWindow::at(cache, now) else {
        return false;
    };

    cache
        .legacy_observed_at
        .keys()
        .all(|key| window.source_date(key).is_some())
        && cache
            .sources
            .iter()
            .filter(|source| {
                source.status == DataStatus::Fallback
                    && (source.source.starts_with("nuget:")
                        || source.source.starts_with(crate::RELEASE_POLICY_SOURCE)
                        || source.source.starts_with(crate::IMAGE_SOURCE))
            })
            .all(|source| window.source_date(&source.source).is_some())
}

/// Recover only requested public accounts after transient collection failures.
/// Each fallback keeps its original date, even across consecutive partial refreshes.
pub fn restore_account_cache(snapshot: &mut Snapshot, cache: &Snapshot, config: &Config) {
    let Some(window) = CacheWindow::for_refresh(cache, snapshot) else {
        return;
    };

    for source in &mut snapshot.sources {
        if source.status != DataStatus::Missing {
            continue;
        }

        let key = source.source.as_str();
        let organization = key.strip_prefix("github:org:");

        if key != "github:user" && organization.is_none() {
            continue;
        }

        let Some(date) = window.source_date(key) else {
            continue;
        };

        // Conflicting records do not establish that the earlier read succeeded.
        let mut matches = cache
            .sources
            .iter()
            .filter(|s| s.source.eq_ignore_ascii_case(key));

        if !matches!(
            matches.next().map(|s| s.status),
            Some(DataStatus::Live | DataStatus::Fallback)
        ) || matches.next().is_some()
        {
            continue;
        }

        if let Some(login) = organization {
            if !config
                .collection
                .github_organizations
                .iter()
                .any(|org| org.eq_ignore_ascii_case(login))
            {
                continue;
            }

            let Some(account) = cache
                .organizations
                .iter()
                .find(|org| org.login.eq_ignore_ascii_case(login))
            else {
                continue;
            };

            snapshot.organizations.push(account.clone());
        } else if config.profile.variant == crate::ProfileVariant::Personal
            && !cache.user.login.is_empty()
            && config
                .collection
                .github_user
                .eq_ignore_ascii_case(&cache.user.login)
        {
            snapshot.user.clone_from(&cache.user);
        } else {
            continue;
        }

        source.status = DataStatus::Fallback;
        snapshot
            .legacy_observed_at
            .insert(key.to_owned(), date.to_owned());
    }
}

/// Restore complete NuGet observations only when their source failed. Keep cached provenance.
pub fn restore_package_cache(snapshot: &mut Snapshot, cache: &Snapshot, config: &Config) {
    let Some(window) = CacheWindow::for_refresh(cache, snapshot) else {
        return;
    };

    crate::restore_release_policies(config, snapshot, cache);
    crate::repositories::restore_image_versions(config, snapshot, cache, &window);

    for cached in &cache.packages {
        let selected = config.publications.iter().find(|group| {
            let explicit = group
                .packages
                .iter()
                .any(|known| known.id.eq_ignore_ascii_case(&cached.id));

            let owner_matches = cached
                .owner
                .as_deref()
                .zip(publication_owner(config, group))
                .is_some_and(|(actual, expected)| actual.eq_ignore_ascii_case(expected));

            (explicit && (cached.owner.is_none() || owner_matches))
                || (package_matches(group, &cached.id) && owner_matches)
        });

        let owner_key = selected
            .and_then(|group| publication_owner(config, group))
            .map(|owner| format!("nuget:owner:{owner}"));
        let owner_status = owner_key.as_ref().and_then(|key| {
            snapshot
                .sources
                .iter()
                .find(|source| source.source.eq_ignore_ascii_case(key))
                .map(|source| source.status)
        });
        let owner_failed = owner_status == Some(DataStatus::Missing);

        let source_key = format!("nuget:{}", cached.id.to_ascii_lowercase());
        let Some(date) = window.source_date(&source_key) else {
            continue;
        };

        // An authoritative rejection vetoes recovery through the other query.
        if owner_status == Some(DataStatus::Partial)
            || snapshot
                .sources
                .iter()
                .any(|source| source.source == source_key && source.status == DataStatus::Partial)
        {
            continue;
        }

        // A usable capture can still contain an unusable individual package observation.
        if cache.sources.iter().any(|source| {
            source.source.eq_ignore_ascii_case(&source_key)
                && matches!(source.status, DataStatus::Preview | DataStatus::Missing)
        }) {
            continue;
        }

        let failed = snapshot
            .sources
            .iter()
            .any(|source| source.source == source_key && source.status == DataStatus::Missing);

        // WHY: Older captures may label a version-only result as fallback. Test the
        // actual payload before using it as a complete substitute for a failed read.
        if selected.is_none() || !cached.is_complete() || !(failed || owner_failed) {
            continue;
        }

        if snapshot
            .packages
            .iter()
            .any(|package| package.id.eq_ignore_ascii_case(&cached.id) && package.version.is_some())
        {
            continue;
        }

        snapshot
            .packages
            .retain(|package| !package.id.eq_ignore_ascii_case(&cached.id));
        snapshot.packages.push(cached.clone());
        snapshot
            .sources
            .retain(|source| source.source != source_key);
        snapshot
            .legacy_observed_at
            .insert(source_key.clone(), date.to_owned());
        snapshot.sources.push(SourceStatus {
            source: source_key,
            status: DataStatus::Fallback,
        });

        snapshot.mode = SnapshotMode::Partial;
    }

    crate::release_lines::restore_lines(config, snapshot, cache);
}

/// A visible family may link only to its own publicly displayed project.
/// The same rule controls the README and every SVG projection.
pub fn publication_repository<'a>(
    config: &'a Config,
    group: &PublicationConfig,
) -> Option<&'a str> {
    config
        .projects
        .iter()
        .find(|project| {
            project.id == group.id
                && project.domain == group.domain
                && project.show_in_readme
                && project.visibility == crate::Visibility::Public
        })
        .and_then(|project| project.repository.as_deref())
}

/// Render package Markdown from an already expanded, validated inventory.
pub fn render_package_readme_prepared(config: &Config) -> String {
    let mut groups = config
        .publications
        .iter()
        .filter(|group| group.show_in_readme)
        .collect::<Vec<_>>();

    groups.sort_by(|left, right| {
        left.anchor[1]
            .total_cmp(&right.anchor[1])
            .then(left.anchor[0].total_cmp(&right.anchor[0]))
    });
    let mut output = String::from("<!-- sourcefield:packages:start -->\n### NuGet\n");
    for group in groups {
        let repository = publication_repository(config, group).or_else(|| {
            // WHY: NuGet owner names need not be GitHub accounts. The domain owns
            // the GitHub identity even when no matching public project exists.
            config
                .domains
                .iter()
                .find(|domain| domain.id == group.domain)
                .map(|domain| domain.owner.as_str())
        });

        let label = markdown_text(&group.label);

        if let Some(repository) = repository {
            output.push_str(&format!(
                "\n#### [{label}](https://github.com/{repository})\n\n"
            ));
        } else {
            output.push_str(&format!("\n#### {label}\n\n"));
        }

        let mut write_package = |package: &PackageConfig| {
            let _ = writeln!(
                output,
                "- [{}]({})",
                markdown_text(&package.id),
                markdown_destination(&package.url)
            );
        };

        // Compact cards share a single anchor for every member, so sorting by position
        // would silently replace the author's sequence with lexical ID order.
        if config.presentation.publication_layout.is_legacy() {
            let mut packages = group.packages.iter().collect::<Vec<_>>();

            packages.sort_by(|left, right| {
                left.anchor
                    .map(|anchor| anchor[1])
                    .unwrap_or(0.0)
                    .total_cmp(&right.anchor.map(|anchor| anchor[1]).unwrap_or(0.0))
                    .then(left.id.cmp(&right.id))
            });

            packages.into_iter().for_each(write_package);
        } else {
            for package in &group.packages {
                write_package(package);
            }
        }

        if let Some(family) = &group.family_info {
            for plan in &family.planned {
                let _ = writeln!(output, "- {} (planned)", markdown_text(&plan.id));
            }
        }
    }

    output.push_str("<!-- sourcefield:packages:end -->");
    output
}

/// Render the managed project table from validated composed content in authored presentation order.
///
/// Domains and project entries retain authored order. Public repositories are linked; approved
/// private abstractions remain plain text. Display stacks use the same approved labels as the SVG.
/// Empty sections retain their managed markers without a heading or table scaffolding.
pub fn render_project_readme(config: &Config) -> String {
    let mut projects = config
        .domains
        .iter()
        .flat_map(|domain| {
            config
                .projects
                .iter()
                .filter(move |project| project.domain == domain.id && project.show_in_readme)
        })
        .peekable();

    let mut output = String::from("<!-- sourcefield:projects:start -->\n");
    // Peeking gates table scaffolding without collecting or scanning admitted rows twice.
    if projects.peek().is_some() {
        output
            .push_str("### Projects\n\n| Project | What it does | Stack |\n| --- | --- | --- |\n");
    }

    for project in projects {
        output.push_str("| ");

        if let Some(repository) = &project.repository {
            output.push('[');
            output.push_str(&markdown_text(&project.label));
            output.push_str("](https://github.com/");
            output.push_str(&markdown_destination(repository));
            output.push(')');
        } else {
            output.push_str(&markdown_text(&project.label));
        }

        output.push_str(" | ");
        output.push_str(&markdown_text(&project.summary));
        output.push_str(" | ");

        for (index, technology) in project.display_stack.iter().enumerate() {
            if index > 0 {
                output.push_str(" / ");
            }

            output.push_str(&markdown_text(technology));
        }

        output.push_str(" |\n");
    }

    output.push_str("<!-- sourcefield:projects:end -->");

    output
}

/// Escape authored prose so approved text cannot inject HTML or Markdown links.
pub(crate) fn markdown_text(value: &str) -> std::borrow::Cow<'_, str> {
    if !value.bytes().any(|byte| b"&<>\\[]*_`|\n\r".contains(&byte)) {
        return std::borrow::Cow::Borrowed(value);
    }

    // One traversal avoids the previous chain of full-string replacement allocations.
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '\\' | '[' | ']' | '*' | '_' | '`' | '|' => {
                escaped.push('\\');
                escaped.push(character);
            }
            '\n' | '\r' => escaped.push(' '),
            _ => escaped.push(character),
        }
    }

    std::borrow::Cow::Owned(escaped)
}

/// Match case-insensitive NuGet roots at an exact ID or dot-delimited descendant boundary.
pub(crate) fn package_id_has_root(id: &str, root: &str) -> bool {
    id.eq_ignore_ascii_case(root)
        || (id
            .get(..root.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(root))
            && id.as_bytes().get(root.len()) == Some(&b'.'))
}

/// Accept Sourcefield's NuGet ID alphabet and NuGet.org's 100-character upper bound.
/// Identifiers are case-insensitive; Unicode labels belong in display text, not registry IDs.
pub fn valid_package_id(id: &str) -> bool {
    // NuGet's restricted ID grammar is ASCII word segments separated by one dot or dash.
    !id.is_empty()
        && id.len() <= crate::MAX_PACKAGE_ID_BYTES
        && id.split(['.', '-']).all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        })
}

/// Encode Markdown destination delimiters even when callers bypass typed validation.
fn markdown_destination(value: &str) -> std::borrow::Cow<'_, str> {
    if !value
        .bytes()
        .any(|byte| b"()[]<>|\\ \n\r\t".contains(&byte))
    {
        return std::borrow::Cow::Borrowed(value);
    }

    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '(' => escaped.push_str("%28"),
            ')' => escaped.push_str("%29"),
            '[' => escaped.push_str("%5B"),
            ']' => escaped.push_str("%5D"),
            '<' => escaped.push_str("%3C"),
            '>' => escaped.push_str("%3E"),
            '|' => escaped.push_str("%7C"),
            '\\' => escaped.push_str("%5C"),
            ' ' => escaped.push_str("%20"),
            '\n' => escaped.push_str("%0A"),
            '\r' => escaped.push_str("%0D"),
            '\t' => escaped.push_str("%09"),
            _ => escaped.push(character),
        }
    }

    std::borrow::Cow::Owned(escaped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PackageSnapshot, load_config};

    fn config() -> Config {
        let mut config = load_config(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../config/profile.toml"
        ))
        .unwrap();

        config.collection.nuget_owner = Some("sample-labs".into());
        config
            .publications
            .iter_mut()
            .find(|group| group.id == "safe-migrations")
            .unwrap()
            .discovery_prefixes = vec!["Sample.EntityFrameworkCore.SchemaTools".into()];
        config
    }

    fn package(id: &str, owner: &str) -> PackageSnapshot {
        PackageSnapshot {
            id: id.into(),
            owner: Some(owner.into()),
            version: Some("10.0.0-rc.1".into()),
            total_downloads: Some(2),
            ..PackageSnapshot::default()
        }
    }

    #[test]
    fn future_owned_adapter_expands_inventory_links_and_height() {
        let config = config();
        let package = package(
            "Sample.EntityFrameworkCore.SchemaTools.SqlServer",
            "sample-labs",
        );

        let snapshot = Snapshot {
            packages: vec![package],
            ..Snapshot::default()
        };

        let expanded = expanded_config(&config, &snapshot);
        let readme = render_package_readme_prepared(&expanded);

        assert_eq!(expanded.render.height, config.render.height + 90);
        assert!(readme.contains("[Sample.EntityFrameworkCore.SchemaTools.SqlServer](https://www.nuget.org/packages/Sample.EntityFrameworkCore.SchemaTools.SqlServer/)"));
        assert!(!readme.contains("10.0.0-rc.1"));
    }

    #[test]
    fn lookalikes_wrong_owners_and_unpublished_packages_do_not_expand() {
        let config = config();
        let mut unpublished = package(
            "Sample.EntityFrameworkCore.SchemaTools.Unpublished",
            "sample-labs",
        );

        unpublished.version = None;
        let snapshot = Snapshot {
            packages: vec![
                package(
                    "Sample.EntityFrameworkCore.SchemaToolsEvil.SqlServer",
                    "sample-labs",
                ),
                package(
                    "Sample.EntityFrameworkCore.SchemaTools.SqlServer",
                    "attacker",
                ),
                unpublished,
            ],
            ..Snapshot::default()
        };

        let expanded = expanded_config(&config, &snapshot);

        assert_eq!(expanded.render.height, config.render.height);
        assert_eq!(
            expanded
                .publications
                .iter()
                .map(|group| group.packages.len())
                .sum::<usize>(),
            config
                .publications
                .iter()
                .map(|group| group.packages.len())
                .sum::<usize>()
        );
    }

    #[test]
    fn failed_discovery_restores_known_owner_cache_with_fallback_provenance() {
        let config = config();
        let cache = Snapshot {
            mode: SnapshotMode::Live,
            fetched_at: "2026-10-01T00:00:00Z".into(),
            packages: vec![
                package(
                    "Sample.EntityFrameworkCore.SchemaTools.SqlServer",
                    "sample-labs",
                ),
                package("Sample.EntityFrameworkCore.SchemaTools.Evil", "attacker"),
            ],
            ..Snapshot::default()
        };

        let mut snapshot = Snapshot {
            fetched_at: "2026-10-01T01:00:00Z".into(),
            sources: vec![SourceStatus {
                source: "nuget:owner:sample-labs".into(),
                status: DataStatus::Missing,
            }],
            mode: SnapshotMode::Partial,
            ..Snapshot::default()
        };

        restore_package_cache(&mut snapshot, &cache, &config);

        assert_eq!(snapshot.packages.len(), 1);
        assert_eq!(snapshot.mode, SnapshotMode::Partial);
        assert!(
            snapshot
                .sources
                .iter()
                .any(|source| source.status == DataStatus::Fallback)
        );
        assert!(
            snapshot
                .sources
                .iter()
                .any(|source| source.status == DataStatus::Missing)
        );
    }

    #[test]
    fn successful_empty_discovery_does_not_resurrect_cached_package() {
        let config = config();
        let cache = Snapshot {
            mode: SnapshotMode::Live,
            fetched_at: "2026-10-01T00:00:00Z".into(),
            packages: vec![package(
                "Sample.EntityFrameworkCore.SchemaTools.SqlServer",
                "sample-labs",
            )],
            ..Snapshot::default()
        };

        let mut snapshot = Snapshot::default();

        restore_package_cache(&mut snapshot, &cache, &config);

        assert!(snapshot.packages.is_empty());
    }
}
