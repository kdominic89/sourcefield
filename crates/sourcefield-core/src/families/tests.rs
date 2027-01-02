use super::*;
use crate::{
    Config, DataStatus, PackageSnapshot, Snapshot, SnapshotMode, SourceStatus, build_state,
    expanded_config, prepare_profile, render_package_readme_prepared, validate_config,
    validate_state,
};

const ADAPTER: &str = "Sample.EntityFrameworkCore.MySql.Adapter";

fn mixed_family() -> Config {
    let mut config: Config =
        toml::from_str(include_str!("../../fixtures/earlier/profile.toml")).unwrap();

    config.publications[0].family_info = Some(Box::new(PublicationFamily {
        release_policy: false,
        accent: None,
        badges: vec![FamilyBadge {
            label: "Adapter".into(),
            package: Some(ADAPTER.into()),
            icon: None,
        }],
        package_icons: BTreeMap::from([(ADAPTER.into(), "builtin:database-safe".into())]),
        planned: vec![PlannedPackage {
            id: ADAPTER.into(),
            label: "Adapter".into(),
            summary: "Planned support".into(),
        }],
    }));

    config
}

fn confirmed() -> Snapshot {
    Snapshot {
        mode: SnapshotMode::Live,
        fetched_at: "2026-10-01T10:00:00Z".into(),
        packages: vec![PackageSnapshot {
            id: ADAPTER.to_ascii_lowercase(),
            owner: Some("SAMPLE-LABS".into()),
            version: Some("1.2.3".into()),
            total_downloads: Some(0),
            ..Default::default()
        }],
        ..Default::default()
    }
}

#[test]
fn plans_appear_as_unlinked_text_in_readme() {
    // Arrange
    let config = mixed_family();
    let snapshot = Snapshot::default();
    let prepared = prepare_profile(&config, &snapshot).unwrap();

    // Act
    let readme = render_package_readme_prepared(prepared.config());

    // Assert
    assert!(readme.contains(&format!("- {ADAPTER} (planned)")));
    assert!(!readme.contains(&format!("packages/{ADAPTER}")));
}

#[test]
fn planned_entries_are_metadata_without_package_nodes_or_downloads() {
    // Arrange
    let config = mixed_family();
    let snapshot = Snapshot::default();

    // Act
    let state = build_state(&config, &snapshot, "").unwrap();

    // Assert
    assert_eq!(state.stats.package_count, 9);
    assert!(!state.nodes.iter().any(|node| node.label == ADAPTER));
    assert_eq!(
        state
            .nodes
            .iter()
            .find_map(|node| node.family_info.as_deref()),
        config.publications[0].family_info.as_deref()
    );
    assert!(validate_state(&state).is_ok());
}

#[test]
fn verified_owner_promotes_only_observed_ids_preserving_metadata() {
    // Arrange
    let mut config = mixed_family();
    let family = config.publications[0].family_info.as_mut().unwrap();

    family.planned.push(PlannedPackage {
        id: format!("{ADAPTER}.More"),
        label: "More".into(),
        summary: "Future adapter".into(),
    });

    let snapshot = confirmed();

    // Act
    let prepared = prepare_profile(&config, &snapshot).unwrap();

    // Assert
    let group = &prepared.config().publications[0];
    let actual = group.family_info.as_ref().unwrap();
    let package = group
        .packages
        .iter()
        .find(|item| item.id == ADAPTER)
        .unwrap();

    assert_eq!(actual.planned.len(), 1);
    assert_eq!(actual.planned[0].label, "More");
    assert_eq!(actual.badges[0].package.as_deref(), Some(ADAPTER));
    assert_eq!(actual.package_icons[ADAPTER], "builtin:database-safe");
    assert_eq!(package.summary, "Planned support");
    assert_eq!(crate::package_label(group, ADAPTER), "Adapter");
    assert_eq!(
        package.url,
        format!("https://www.nuget.org/packages/{ADAPTER}/")
    );
}

#[test]
fn preview_metadata_cannot_confirm_planned_packages() {
    // Arrange
    let config = mixed_family();
    let snapshot = Snapshot {
        mode: SnapshotMode::Preview,
        ..confirmed()
    };

    // Act
    let expanded = expanded_config(&config, &snapshot);

    // Assert
    assert_eq!(expanded.publications[0].packages.len(), 3);
    assert_eq!(
        expanded.publications[0].family_info,
        config.publications[0].family_info
    );
}

#[test]
fn missing_source_cannot_confirm_planned_packages() {
    // Arrange
    let config = mixed_family();
    let snapshot = Snapshot {
        sources: vec![SourceStatus {
            source: format!("nuget:{ADAPTER}"),
            status: DataStatus::Missing,
        }],
        ..confirmed()
    };

    // Act
    let expanded = expanded_config(&config, &snapshot);

    // Assert
    assert_eq!(expanded.publications[0].packages.len(), 3);
}

#[test]
fn mismatched_owner_cannot_confirm_planned_packages() {
    // Arrange
    let config = mixed_family();
    let mut snapshot = confirmed();
    snapshot.packages[0].owner = Some("unrelated".into());

    // Act
    let expanded = expanded_config(&config, &snapshot);

    // Assert
    assert_eq!(expanded.publications[0].packages.len(), 3);
}

#[test]
fn planned_package_cannot_duplicate_authored_package_case_insensitively() {
    // Arrange
    let mut config = mixed_family();
    let family = config.publications[0].family_info.as_mut().unwrap();

    family.planned[0].id = "sample.caching.mysql".into();

    // Act
    let result = validate_config(&config);

    // Assert
    assert!(matches!(result, Err(ValidationError::DuplicateId(_))));
}

#[test]
fn provider_link_cannot_cross_family_boundaries() {
    // Arrange
    let mut config = mixed_family();
    let unrelated = config.publications[1].packages[0].id.clone();
    let family = config.publications[0].family_info.as_mut().unwrap();

    family.badges[0].package = Some(unrelated);

    // Act
    let result = validate_config(&config);

    // Assert
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("outside its family")
    );
}

#[test]
fn authored_plan_cannot_contain_a_url() {
    // Arrange
    let planned =
        r#"{ "id":"Sample.More","label":"More","summary":"Future","url":"https://example.org" }"#;

    // Act
    let result = serde_json::from_str::<PlannedPackage>(planned);

    // Assert
    assert!(result.unwrap_err().to_string().contains("unknown field"));
}

#[test]
fn plans_are_rejected_on_nonpublication_nodes() {
    // Arrange
    let config = mixed_family();
    let mut state = build_state(&config, &Snapshot::default(), "").unwrap();

    state.nodes[0].family_info = config.publications[0].family_info.clone();

    // Act
    let result = validate_state(&state);

    // Assert
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("publication nodes")
    );
}

#[test]
fn compact_readme_follows_authored_member_order() {
    // Arrange
    let mut config = mixed_family();
    config.presentation.publication_layout = crate::PublicationLayout::Compact;
    let prepared = prepare_profile(&config, &Snapshot::default()).unwrap();

    // Act
    let readme = render_package_readme_prepared(prepared.config());

    // Assert
    let provider = readme.find("- [Sample.EntityFrameworkCore.MySql]").unwrap();
    let cache = readme.find("- [Sample.Caching.MySql]").unwrap();

    assert!(provider < cache);
}

#[test]
fn hidden_project_does_not_supply_family_repository_link() {
    // Arrange
    let mut config = mixed_family();
    let project = config
        .projects
        .iter_mut()
        .find(|project| project.id == "mysql")
        .unwrap();

    project.show_in_readme = false;

    // Act
    let state = build_state(&config, &Snapshot::default(), "").unwrap();

    // Assert
    let family = state
        .nodes
        .iter()
        .find(|node| node.id == "publication:mysql")
        .unwrap();

    assert!(family.url.is_none());
}

#[test]
fn preview_observations_do_not_enter_persisted_package_state() {
    // Arrange
    let config = mixed_family();
    let snapshot = Snapshot {
        mode: SnapshotMode::Preview,
        ..confirmed()
    };

    // Act
    let prepared = prepare_profile(&config, &snapshot).unwrap();

    // Assert
    assert!(prepared.snapshot().packages.is_empty());
    assert_eq!(prepared.config().publications[0].packages.len(), 3);
}

#[test]
fn duplicate_capture_cannot_resolve_a_planned_member() {
    // Arrange
    let config = mixed_family();
    let mut snapshot = confirmed();

    snapshot.packages.push(snapshot.packages[0].clone());

    // Act
    let prepared = prepare_profile(&config, &snapshot).unwrap();

    // Assert
    assert!(prepared.snapshot().packages.is_empty());
    assert_eq!(prepared.config().publications[0].packages.len(), 3);
}

#[test]
fn plans_without_a_matching_discovery_root_are_rejected() {
    // Arrange
    let mut config = mixed_family();
    config.publications[0].discovery_prefixes.clear();

    // Act
    let result = validate_config(&config);

    // Assert
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("matching discovery root")
    );
}

#[test]
fn plans_without_a_registry_owner_are_rejected() {
    // Arrange
    let mut config = mixed_family();
    config.collection.nuget_owner = None;

    // Act
    let result = validate_config(&config);

    // Assert
    assert!(result.unwrap_err().to_string().contains("NuGet owner"));
}

#[test]
fn historical_family_cross_reference_is_rejected() {
    // Arrange
    let config = mixed_family();
    let mut state = build_state(&config, &Snapshot::default(), "").unwrap();
    let family = state
        .nodes
        .iter_mut()
        .find_map(|node| node.family_info.as_deref_mut())
        .unwrap();

    family.badges[0].package = Some(config.publications[1].packages[0].id.clone());

    // Act
    let result = validate_state(&state);

    // Assert
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("outside its family")
    );
}

#[test]
fn detached_state_cannot_inflate_published_count_with_plans() {
    // Arrange
    let mut state = build_state(&mixed_family(), &Snapshot::default(), "").unwrap();
    state.stats.package_count += 1;

    // Act
    let result = validate_state(&state);

    // Assert
    assert!(result.unwrap_err().to_string().contains("package count"));
}

#[test]
fn pending_id_must_not_appear_in_detached_observations() {
    // Arrange
    let mut state = build_state(&mixed_family(), &Snapshot::default(), "").unwrap();
    state.packages = confirmed().packages;

    // Act
    let result = validate_state(&state);

    // Assert
    assert!(result.unwrap_err().to_string().contains("observation"));
}

#[test]
fn family_documentation_parses_as_an_organization_publication() {
    // Arrange
    let example = include_str!("../../../../docs/families.md")
        .split_once("## Legacy NuGet families")
        .unwrap()
        .1
        .split_once("```toml\n")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0;
    let header = include_str!("../../fixtures/earlier/organization.toml")
        .split_once("[[publications]]")
        .unwrap()
        .0;

    // Act
    let manifest = crate::parse_organization(&format!("{header}{example}")).unwrap();

    // Assert
    let family = manifest.publications[0].family_info.as_ref().unwrap();

    assert_eq!(family.planned[0].id, "Example.Database.Sqlite");
    assert_eq!(family.badges.len(), 2);
    assert_eq!(family.icon_references().count(), 2);
}

#[test]
fn a_planned_only_family_has_no_download_total() {
    // Arrange
    let mut config = mixed_family();
    config.publications.truncate(1);
    config.publications[0].packages.clear();
    config.presentation.publication_layout = crate::PublicationLayout::Compact;

    // Act
    let state = build_state(&config, &Snapshot::default(), "").unwrap();

    // Assert
    assert_eq!(state.stats.package_count, 0);
    assert_eq!(state.stats.package_downloads, None);
    assert!(
        !state
            .nodes
            .iter()
            .any(|node| node.kind == NodeKind::Package)
    );
}

#[test]
fn a_confirmed_release_counts_downloads_even_when_the_count_is_zero() {
    // Arrange
    let mut config = mixed_family();
    config.publications.truncate(1);
    config.publications[0].packages.clear();
    config.presentation.publication_layout = crate::PublicationLayout::Detailed;

    // Act
    let state = build_state(&config, &confirmed(), "").unwrap();

    // Assert
    assert_eq!(state.stats.package_count, 1);
    assert_eq!(state.stats.package_downloads, Some(0));
    assert!(validate_state(&state).is_ok());
}

#[test]
fn badges_do_not_accept_unbounded_input() {
    // Arrange
    let mut config = mixed_family();
    let family = config.publications[0].family_info.as_mut().unwrap();

    family.badges.resize(9, family.badges[0].clone());

    // Act
    let result = validate_config(&config);

    // Assert
    assert!(result.unwrap_err().to_string().contains("eight badges"));
}

#[test]
fn promotion_preserves_an_explicit_package_label_override() {
    // Arrange
    let mut config = mixed_family();
    let snapshot = confirmed();

    config.publications[0]
        .label_overrides
        .insert(ADAPTER.into(), "UserLabel".into());

    // Act
    let prepared = prepare_profile(&config, &snapshot).unwrap();

    // Assert
    let group = &prepared.config().publications[0];

    assert!(group.packages.iter().any(|package| package.id == ADAPTER));
    assert_eq!(crate::package_label(group, ADAPTER), "UserLabel");
}
