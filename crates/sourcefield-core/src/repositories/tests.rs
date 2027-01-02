use serde_json::json;

use super::*;
use crate::{ProfileState, SourceStatus, build_state, restore_package_cache, scope_snapshot};

const IMAGE: &str = "ghcr.io/sample-user/link-check";
const SOURCE: &str = "image:ghcr.io/sample-user/link-check";

fn config() -> Config {
    serde_json::from_value(json!({
        "schema_version":1,
        "profile":{"variant":"personal", "username":"sample-user", "organization":"example-labs",
            "display_name":"Sample", "headline":"Tools", "tagline":"Tools",
            "pages_url":"https://example.invalid",
            "source_url":"https://github.com/sample-user/sample-user"},
        "collection":{"github_user":"sample-user", "visualize_discovered_repositories":true},
        "render":{"width":1200,"height":1200},
        "domains":[{"id":"personal","label":"sample-user","owner":"sample-user","kind":"account",
            "anchor":[600,600],"summary":"Personal"}],
        "projects":[{"id":"agent-tools","domain":"personal","label":"Agent tools",
            "surface_label":"Agent tools","visibility":"private-abstract","status":"active",
            "visual":"core","anchor":[300,300],"summary":"Tools","show_in_readme":true}]
    }))
    .unwrap()
}

fn with_repository() -> Config {
    let mut config = config();
    config.repositories.push(RepositoryConfig {
        id: "link-check".into(),
        domain: "personal".into(),
        repository: "sample-user/link-check".into(),
        summary: "Checks links".into(),
        icon: None,
        image: Some(IMAGE.into()),
        used_by: vec!["agent-tools".into()],
    });

    config
}

fn captured(at: &str, status: DataStatus, version: Option<&str>) -> Snapshot {
    Snapshot {
        mode: if status == DataStatus::Live {
            SnapshotMode::Live
        } else {
            SnapshotMode::Partial
        },
        fetched_at: at.into(),
        sources: vec![SourceStatus {
            source: SOURCE.into(),
            status,
        }],
        image_versions: version
            .map(|version| (IMAGE.to_owned(), version.to_owned()))
            .into_iter()
            .collect(),
        ..Default::default()
    }
}

fn state(config: &Config, snapshot: &Snapshot) -> ProfileState {
    build_state(config, snapshot, "2027-01-02T00:00:00Z").unwrap()
}

#[test]
fn a_repository_is_neither_a_project_nor_part_of_the_readme() {
    // Arrange
    let mut snapshot = captured("2027-01-02T00:00:00Z", DataStatus::Live, Some("1.4.0"));
    snapshot.repositories.push(crate::RepositorySnapshot {
        owner: "sample-user".into(),
        name: "Link-Check".into(),
        full_name: "sample-user/Link-Check".into(),
        url: "https://github.com/sample-user/Link-Check".into(),
        ..Default::default()
    });

    // Act
    let state = state(&with_repository(), &snapshot);

    // Assert
    let found = state
        .nodes
        .iter()
        .filter(|node| node.id.starts_with("repository:"))
        .collect::<Vec<_>>();
    assert_eq!(found.len(), 1, "discovery must not repeat the entry");
    assert_eq!(found[0].kind, NodeKind::Repository);
    assert!(!found[0].show_in_readme);
    assert_eq!(
        found[0].image.as_ref().unwrap().version.as_deref(),
        Some("1.4.0")
    );
    assert!(state.edges.iter().any(|edge| {
        edge.kind == EdgeKind::Uses
            && edge.from == "project:agent-tools"
            && edge.to == "repository:link-check"
    }));
}

#[test]
fn other_profiles_keep_their_captures_and_hashes() {
    // Arrange
    let config = config();
    let snapshot = Snapshot::default();

    // Act
    let state = state(&config, &snapshot);

    // Assert
    assert!(
        !serde_json::to_string(&config)
            .unwrap()
            .contains("\"repositories\":")
    );
    assert!(
        !serde_json::to_string(&snapshot)
            .unwrap()
            .contains("image_versions")
    );
    assert!(!serde_json::to_string(&state).unwrap().contains("\"image\""));
    // Recorded before repositories existed.
    assert_eq!(state.semantic_hash, "D22C3D07D8406DAF");
}

#[test]
fn a_new_image_version_changes_the_page() {
    // Arrange
    let at = "2027-01-02T00:00:00Z";
    let config = with_repository();

    // Act
    let before = state(&config, &captured(at, DataStatus::Live, Some("1.4.0")));
    let after = state(&config, &captured(at, DataStatus::Live, Some("1.5.0")));

    // Assert
    assert_ne!(before.semantic_hash, after.semantic_hash);
}

#[test]
fn an_outage_keeps_the_last_version_for_a_limited_time() {
    let cases = [
        ("2027-01-02T06:00:00Z", DataStatus::Missing, Some("1.4.0")),
        // A definite answer, such as denied access, is not replaced.
        ("2027-01-02T06:00:00Z", DataStatus::Partial, None),
        ("2027-01-04T06:00:00Z", DataStatus::Missing, None),
    ];

    for (at, status, expected) in cases {
        // Arrange
        let cache = captured("2027-01-02T00:00:00Z", DataStatus::Live, Some("1.4.0"));
        let mut snapshot = captured(at, status, None);

        // Act
        restore_package_cache(&mut snapshot, &cache, &with_repository());

        // Assert
        let version = snapshot.image_versions.get(IMAGE).map(String::as_str);
        assert_eq!(version, expected);
        assert_eq!(
            snapshot.legacy_observed_at.get(SOURCE).map(String::as_str),
            expected.map(|_| "2027-01-02T00:00:00Z")
        );
    }
}

#[test]
fn removed_entries_leave_no_observation_behind() {
    // Arrange
    let snapshot = captured("2027-01-02T00:00:00Z", DataStatus::Live, Some("1.4.0"));

    // Act
    let kept = scope_snapshot(&with_repository(), &snapshot);
    let removed = scope_snapshot(&config(), &snapshot);

    // Assert
    assert_eq!(kept.image_versions.len(), 1);
    assert!(kept.sources.iter().any(|source| source.source == SOURCE));
    assert!(removed.image_versions.is_empty());
    assert!(removed.sources.iter().all(|source| source.source != SOURCE));
}

#[test]
fn only_complete_stable_versions_have_a_rank() {
    assert_eq!(image_version("1.10.0"), Some([1, 10, 0, 0]));
    assert_eq!(image_version("v2.0.1"), Some([2, 0, 1, 0]));

    for tag in [
        "latest",
        "1",
        "1.2",
        "1.2.3-arm64",
        "1.2.3-rc.1",
        "1.2.3.4",
        "vv1.2.3",
    ] {
        assert_eq!(image_version(tag), None, "{tag}");
    }
}

#[test]
fn image_names_carry_no_version_and_no_other_registry() {
    assert_eq!(image_path(IMAGE), Some("sample-user/link-check"));

    for name in [
        "sample-user/link-check",
        "ghcr.io/link-check",
        "ghcr.io/Sample/link-check",
        "ghcr.io/sample-user/link-check:1.0.0",
        "ghcr.io/sample-user/link-check@sha256:00",
        "ghcr.io/sample-user/../link-check",
        "ghcr.io//link-check",
        "https://ghcr.io/sample-user/link-check",
    ] {
        assert_eq!(image_path(name), None, "{name}");
    }
}

#[test]
fn a_repository_belongs_to_the_account_of_its_owner() {
    // Arrange
    let mut config = with_repository();
    config.repositories[0].repository = "someone-else/link-check".into();

    // Act
    let result = crate::validate_config(&config);

    // Assert
    assert!(result.unwrap_err().to_string().contains("another account"));
}
