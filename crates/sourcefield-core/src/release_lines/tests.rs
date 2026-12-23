use super::*;
use crate::{
    DataStatus, PublicationFamily, SourceStatus, build_state, prepare_profile,
    restore_package_cache, scope_snapshot, validate_config, validate_state,
};

const REPO: &str = "sample-labs/Sample.EntityFrameworkCore.MySql";
const ID: &str = "sample.entityframeworkcore.mysql";

fn config() -> Config {
    let mut config: Config =
        toml::from_str(include_str!("../../../../config/profile.toml")).unwrap();
    config.publications[0].family_info = Some(Box::new(PublicationFamily {
        release_policy: true,
        ..Default::default()
    }));

    config
}

/// Supply a release train whose package major deliberately differs from its target versions.
fn observed() -> Snapshot {
    let mut snapshot: Snapshot =
        serde_json::from_str(include_str!("../../../../config/offline-snapshot.json")).unwrap();
    snapshot.fetched_at = "2026-10-01T10:00:00Z".into();
    snapshot.mode = SnapshotMode::Live;
    snapshot.sources = vec![status(DataStatus::Live)];
    snapshot.release_lines.insert(
        REPO.into(),
        vec![ReleaseLine {
            major: 1,
            frameworks: vec![10, 11],
            versions: BTreeMap::from([(ID.into(), "1.2.0".into())]),
        }],
    );

    snapshot
}

fn status(status: DataStatus) -> SourceStatus {
    SourceStatus {
        source: format!("{RELEASE_POLICY_SOURCE}{REPO}"),
        status,
    }
}

fn line(snapshot: &mut Snapshot) -> &mut ReleaseLine {
    &mut snapshot.release_lines.get_mut(REPO).unwrap()[0]
}

#[test]
fn numeric_order_includes_nonzero_revision_and_ignores_build_labels() {
    // Arrange
    let versions = ["2.9.9", "2.10.1.3", "02.010.01.4+build-5", "3.0.0-rc.2"];

    // Act
    let latest = versions
        .into_iter()
        .filter_map(stable_version)
        .max()
        .map(normalized_version);

    // Assert
    assert_eq!(latest.as_deref(), Some("2.10.1.4"));
}

#[test]
fn shortened_numeric_inputs_have_canonical_three_part_labels() {
    // Arrange
    let inputs = ["1", "1.0", "1.0.0.0", "1.00+ci.2"];

    // Act
    let normalized = inputs.map(|input| normalized_version(stable_version(input).unwrap()));

    // Assert
    assert_eq!(normalized, ["1.0.0"; 4]);
}

#[test]
fn malformed_or_unstable_inputs_never_produce_a_release_url() {
    // Arrange
    let inputs = [
        "",
        "1.",
        "1..3",
        "1.2.3.4.5",
        "x",
        "1+",
        "1+a..b",
        "1+x+2",
        "1.0.0-rc.1+build",
        " 1.0.0",
        "2147483648",
        "1/2",
        "-1",
        "1.2.3?token",
    ];

    // Act
    let result = inputs.map(stable_version);

    // Assert
    assert!(result.iter().all(Option::is_none));
}

#[test]
fn independent_major_reaches_package_details_without_duplicating_graph_members() {
    // Arrange
    let config = config();
    let snapshot = observed();

    // Act
    let state = build_state(&config, &snapshot, "fixture").unwrap();

    // Assert
    let node = state
        .nodes
        .iter()
        .find(|n| n.kind == NodeKind::Package && n.label.eq_ignore_ascii_case(ID))
        .unwrap();
    assert!(node.details.iter().any(|d| d == "1.2.0 for .NET 10 / 11"));
    assert_eq!(state.stats.package_count, 9);
    assert_eq!(state.release_lines, snapshot.release_lines);
}

#[test]
fn disabled_family_discards_unrelated_evidence_before_hashing() {
    // Arrange
    let mut config = config();
    config.publications[0].family_info = None;
    let snapshot = observed();
    let mut original = snapshot.clone();
    original.sources.clear();
    original.release_lines.clear();
    let expected = build_state(&config, &original, "fixture").unwrap();

    // Act
    let actual = build_state(&config, &snapshot, "fixture").unwrap();

    // Assert
    assert_eq!(actual.semantic_hash, expected.semantic_hash);
    assert!(
        !serde_json::to_value(actual)
            .unwrap()
            .as_object()
            .unwrap()
            .contains_key("release_lines")
    );
}

#[test]
fn target_changes_participate_in_the_hash() {
    // Arrange
    let config = config();
    let mut snapshot = observed();
    let original = build_state(&config, &snapshot, "fixture").unwrap();
    line(&mut snapshot).frameworks.push(12);

    // Act
    let updated = build_state(&config, &snapshot, "fixture").unwrap();

    // Assert
    assert_ne!(original.semantic_hash, updated.semantic_hash);
}

#[test]
fn unknown_repository_and_status_are_scoped_out() {
    // Arrange
    let config = config();
    let mut snapshot = observed();
    snapshot.release_lines.insert("other/hidden".into(), vec![]);
    snapshot.sources.push(SourceStatus {
        source: format!("{RELEASE_POLICY_SOURCE}other/hidden"),
        status: DataStatus::Live,
    });

    // Act
    let scoped = scope_snapshot(&config, &snapshot);

    // Assert
    assert_eq!(scoped.release_lines.len(), 1);
    assert_eq!(scoped.sources.len(), 1);
}

#[test]
fn owner_change_removes_version_before_publication() {
    // Arrange
    let config = config();
    let mut snapshot = observed();
    snapshot
        .packages
        .iter_mut()
        .find(|p| p.id.eq_ignore_ascii_case(ID))
        .unwrap()
        .owner = Some("unrelated".into());

    // Act
    let scoped = scope_snapshot(&config, &snapshot);

    // Assert
    assert!(scoped.release_lines[REPO][0].versions.is_empty());
}

#[test]
fn release_source_requires_visible_matching_project() {
    // Arrange
    let mut config = config();
    config
        .projects
        .iter_mut()
        .find(|p| p.id == "mysql")
        .unwrap()
        .show_in_readme = false;

    // Act
    let error = validate_config(&config).unwrap_err();

    // Assert
    assert!(error.to_string().contains("visible public project"));
}

#[test]
fn release_source_requires_registry_ownership() {
    // Arrange
    let mut config = config();
    config.publications[0].owner = None;
    config.collection.nuget_owner = None;

    // Act
    let error = validate_config(&config).unwrap_err();

    // Assert
    assert!(error.to_string().contains("NuGet owner"));
}

#[test]
fn detached_lines_cannot_name_another_familys_package() {
    // Arrange
    let mut state = build_state(&config(), &observed(), "fixture").unwrap();
    state.release_lines.get_mut(REPO).unwrap()[0]
        .versions
        .insert("other.id".into(), "1.0.0".into());

    // Act
    let result = validate_state(&state);

    // Assert
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("outside the published family")
    );
}

#[test]
fn unselected_detached_repository_is_rejected() {
    // Arrange
    let mut state = build_state(&config(), &observed(), "fixture").unwrap();
    state
        .release_lines
        .insert("other/repo".into(), state.release_lines[REPO].clone());

    // Act
    let result = validate_state(&state);

    // Assert
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("unexpected repository")
    );
}

/// Mutate one invariant at a time so a different invalid field cannot hide a regression.
macro_rules! rejects_capture {
    ($name:ident, $change:expr) => {
        #[test]
        fn $name() {
            // Arrange
            let config = config();
            let mut snapshot = observed();
            let change: fn(&mut ReleaseLine) = $change;
            change(line(&mut snapshot));

            // Act
            let result = prepare_profile(&config, &snapshot);

            // Assert
            assert!(matches!(result,Err(crate::GraphError::Validation(
                ValidationError::InvalidValue(ref message)
            )) if message.contains("release lines")));
        }
    };
}

rejects_capture!(duplicate_framework, |line| line.frameworks.push(11));
rejects_capture!(descending_frameworks, |line| line.frameworks.reverse());
rejects_capture!(empty_frameworks, |line| line.frameworks.clear());
rejects_capture!(framework_limit, |line| line.frameworks =
    vec![1, 2, 3, 4, 5]);
rejects_capture!(zero_framework, |line| line.frameworks = vec![0]);
rejects_capture!(large_framework, |line| line.frameworks = vec![1000]);
rejects_capture!(large_package_major, |line| line.major = 1000);
rejects_capture!(wrong_package_major, |line| line.major = 10);
rejects_capture!(noncanonical_version, |line| {
    line.versions.insert(ID.into(), "1.02.0".into());
});
rejects_capture!(prerelease_as_stable, |line| {
    line.versions.insert(ID.into(), "1.2.0-rc.1".into());
});
rejects_capture!(noncanonical_id, |line| {
    line.versions
        .insert(ID.to_ascii_uppercase(), "1.2.0".into());
});

#[test]
fn duplicate_majors_are_rejected_before_layout() {
    // Arrange
    let mut snapshot = observed();
    let entries = snapshot.release_lines.get_mut(REPO).unwrap();
    entries.push(entries[0].clone());

    // Act
    let result = validate_lines(&snapshot.release_lines);

    // Assert
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("descending majors")
    );
}

#[test]
fn dated_cache_identifies_policy_fallback() {
    // Arrange
    let cache = observed();
    let mut snapshot = cache.clone();
    snapshot.sources = vec![status(DataStatus::Missing)];
    snapshot.release_lines.clear();

    // Act
    restore_package_cache(&mut snapshot, &cache, &config());

    // Assert
    assert_eq!(snapshot.mode, SnapshotMode::Partial);
    assert_eq!(snapshot.sources[0].status, DataStatus::Fallback);
    assert_eq!(snapshot.release_lines, cache.release_lines);
}

#[test]
fn contradictory_cached_provenance_never_confirms_support() {
    // Arrange
    let mut cache = observed();
    cache.sources.push(status(DataStatus::Missing));
    let mut snapshot = Snapshot {
        sources: vec![status(DataStatus::Missing)],
        ..Default::default()
    };

    // Act
    restore_package_cache(&mut snapshot, &cache, &config());

    // Assert
    assert!(snapshot.release_lines.is_empty());
    assert_eq!(snapshot.sources[0].status, DataStatus::Missing);
}

fn failed_registry() -> Snapshot {
    let mut snapshot = observed();
    snapshot.sources.push(SourceStatus {
        source: format!("nuget:{ID}"),
        status: DataStatus::Missing,
    });
    snapshot.packages.clear();
    line(&mut snapshot).versions.clear();

    snapshot
}

#[test]
fn registry_fallback_restores_versions_on_unchanged_active_lines() {
    // Arrange
    let mut snapshot = failed_registry();
    let cache = observed();

    // Act
    restore_package_cache(&mut snapshot, &cache, &config());

    // Assert
    assert_eq!(snapshot.mode, SnapshotMode::Partial);
    assert_eq!(snapshot.release_lines, cache.release_lines);
}

#[test]
fn changed_frameworks_never_inherit_old_release_versions() {
    // Arrange
    let mut snapshot = failed_registry();
    line(&mut snapshot).frameworks.push(12);
    let cache = observed();

    // Act
    restore_package_cache(&mut snapshot, &cache, &config());

    // Assert
    assert!(snapshot.repository_lines(REPO)[0].versions.is_empty());
}

#[test]
fn retired_major_is_not_restored_after_successful_policy_refresh() {
    // Arrange
    let mut snapshot = failed_registry();
    line(&mut snapshot).major = 2;
    let cache = observed();

    // Act
    restore_package_cache(&mut snapshot, &cache, &config());

    // Assert
    let lines = snapshot.repository_lines(REPO);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].major, 2);
    assert!(lines[0].versions.is_empty());
}

#[test]
fn detached_publication_cannot_move_a_policy_to_another_project() {
    // Arrange
    let mut state = build_state(&config(), &observed(), "fixture").unwrap();
    let node = state
        .nodes
        .iter_mut()
        .find(|node| node.id == "publication:mysql")
        .unwrap();
    node.url = Some("https://github.com/sample-labs/Other".into());
    let lines = state.release_lines.remove(REPO).unwrap();
    state
        .release_lines
        .insert("sample-labs/Other".into(), lines);

    // Act
    let result = validate_state(&state);

    // Assert
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("missing paired public project")
    );
}

fn missing_policy_with_head(version: &str) -> Snapshot {
    let mut snapshot = observed();
    snapshot.sources = vec![status(DataStatus::Missing)];
    snapshot.release_lines.clear();
    snapshot.packages[0].version = Some(version.into());

    snapshot
}

#[test]
fn fresh_stable_head_supersedes_a_cached_version_of_the_same_major() {
    // Arrange
    let mut snapshot = missing_policy_with_head("1.10.0+build");
    let cache = observed();

    // Act
    restore_package_cache(&mut snapshot, &cache, &config());

    // Assert
    assert_eq!(snapshot.sources[0].status, DataStatus::Fallback);
    assert_eq!(line(&mut snapshot).version(ID), Some("1.10.0"));
}

#[test]
fn prerelease_head_cannot_replace_cached_stable_evidence() {
    // Arrange
    let mut snapshot = missing_policy_with_head("1.10.0-rc.2");
    let cache = observed();

    // Act
    restore_package_cache(&mut snapshot, &cache, &config());

    // Assert
    assert_eq!(snapshot.release_lines, cache.release_lines);
}

#[test]
fn unverified_owner_cannot_supply_a_new_version_for_cached_lines() {
    // Arrange
    let mut snapshot = missing_policy_with_head("1.10.0");
    snapshot.packages[0].owner = Some("different-owner".into());
    let cache = observed();

    // Act
    restore_package_cache(&mut snapshot, &cache, &config());

    // Assert
    assert!(line(&mut snapshot).versions.is_empty());
}

#[test]
fn malformed_policy_cannot_seed_registry_selection() {
    // Arrange
    let mut snapshot = missing_policy_with_head("1.10.0");
    let mut cache = observed();
    line(&mut cache).frameworks.clear();

    // Act
    restore_package_cache(&mut snapshot, &cache, &config());

    // Assert
    assert_eq!(snapshot.sources[0].status, DataStatus::Missing);
    assert!(snapshot.release_lines.is_empty());
}

#[test]
fn fresh_stable_head_fills_a_previously_empty_line() {
    // Arrange
    let mut snapshot = missing_policy_with_head("1.2.3");
    let mut cache = observed();
    line(&mut cache).versions.clear();

    // Act
    restore_package_cache(&mut snapshot, &cache, &config());

    // Assert
    assert_eq!(line(&mut snapshot).version(ID), Some("1.2.3"));
}

#[test]
fn concurrent_policy_and_registry_failures_recover_authorized_versions() {
    // Arrange
    let mut snapshot = failed_registry();
    snapshot.sources[0] = status(DataStatus::Missing);
    snapshot.release_lines.clear();
    let cache = observed();

    // Act
    restore_package_cache(&mut snapshot, &cache, &config());

    // Assert
    assert_eq!(snapshot.mode, SnapshotMode::Partial);
    assert_eq!(snapshot.release_lines, cache.release_lines);
    assert!(
        snapshot
            .sources
            .iter()
            .all(|s| s.status == DataStatus::Fallback)
    );
}

#[test]
fn seeded_targets_do_not_revive_a_delisted_stable_version() {
    // Arrange
    let cache = observed();
    let mut snapshot = missing_policy_with_head("1.10.0-rc.2");
    let packages = std::mem::take(&mut snapshot.packages);
    let config = config();
    restore_release_policies(&config, &mut snapshot, &cache);
    snapshot.packages = packages;

    // Act
    restore_package_cache(&mut snapshot, &cache, &config);

    // Assert
    assert_eq!(snapshot.sources[0].status, DataStatus::Fallback);
    assert!(line(&mut snapshot).versions.is_empty());
}
