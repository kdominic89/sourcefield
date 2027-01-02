//! Authored roles from configuration to the public graph, including organization imports.

use crate::*;

const DATE: &str = "2026-10-01T00:00:00Z";

/// One project with a package group, one plain reference and two spare technologies.
fn fixture() -> OrganizationManifest {
    let mut manifest: OrganizationManifest =
        toml::from_str(include_str!("../../fixtures/earlier/organization.toml")).unwrap();

    for id in ["postgresql", "sqlite"] {
        let mut technology = manifest.technologies[0].clone();
        technology.id = id.into();
        technology.label = id.into();
        manifest.technologies.push(technology);
    }

    manifest
}

fn connection(technology: &str, role: ConnectionRole, purpose: &str) -> ConnectionConfig {
    ConnectionConfig {
        technology: technology.into(),
        role,
        purpose: purpose.into(),
        package: None,
    }
}

fn compose(manifest: &OrganizationManifest) -> Result<Config, ValidationError> {
    let base = toml::from_str(include_str!("../../fixtures/earlier/profile.toml")).unwrap();

    compose_organizations(
        &base,
        std::slice::from_ref(manifest),
        &LayoutAssignments::new(),
    )
    .map(|(config, _)| config)
}

fn state(config: &Config) -> ProfileState {
    let snapshot =
        serde_json::from_str(include_str!("../../../../config/offline-snapshot.json")).unwrap();

    build_state(config, &snapshot, DATE).unwrap()
}

fn edges<'a>(state: &'a ProfileState, technology: &str) -> Vec<&'a Edge> {
    let from = format!("technology:example-labs/{technology}");

    state
        .edges
        .iter()
        .filter(|edge| {
            edge.from == from
                && matches!(
                    edge.kind,
                    EdgeKind::ImplementedWith | EdgeKind::Integrates | EdgeKind::Targets
                )
        })
        .collect()
}

#[test]
fn purpose_annotates_the_plain_reference_without_a_second_edge() {
    // Arrange
    let mut manifest = fixture();
    let before = state(&compose(&manifest).unwrap());
    manifest.projects[0].connections = vec![connection(
        "rust",
        ConnectionRole::ImplementedWith,
        "Query engine",
    )];

    // Act
    let after = state(&compose(&manifest).unwrap());

    // Assert
    let edge = edges(&after, "rust")
        .into_iter()
        .find(|edge| edge.to == "project:example-labs/database")
        .unwrap();

    assert_eq!(edge.purpose.as_deref(), Some("Query engine"));
    assert!(edge.show_in_readme);
    assert_eq!(before.edges.len(), after.edges.len());
    assert!(validate_state(&after).is_ok());
}

#[test]
fn one_technology_can_have_two_roles_and_a_package_scope() {
    // Arrange
    let mut manifest = fixture();
    let mut scoped = connection("postgresql", ConnectionRole::Targets, "Supported server");
    scoped.package = Some("example.database.ADAPTER".into());
    manifest.projects[0].connections = vec![
        connection("postgresql", ConnectionRole::Integrates, "Test server"),
        scoped,
    ];

    // Act
    let state = state(&compose(&manifest).unwrap());

    // Assert
    let actual = edges(&state, "postgresql")
        .into_iter()
        .map(|edge| (edge.to.as_str(), edge.kind, edge.show_in_readme))
        .collect::<Vec<_>>();

    assert_eq!(
        actual,
        [
            ("project:example-labs/database", EdgeKind::Integrates, false),
            ("package:Example.Database.Adapter", EdgeKind::Targets, false),
        ]
    );
}

#[test]
fn unpublished_package_scope_adds_no_edge() {
    // Arrange
    let mut manifest = fixture();
    let mut scoped = connection("sqlite", ConnectionRole::Targets, "Embedded database");
    scoped.package = Some("Example.Database.Sqlite".into());
    manifest.projects[0].connections = vec![scoped];

    // Act
    let state = state(&compose(&manifest).unwrap());

    // Assert
    assert!(edges(&state, "sqlite").is_empty());
}

#[test]
fn declaration_order_does_not_change_the_state() {
    // Arrange
    let mut manifest = fixture();
    manifest.projects[0].connections = vec![
        connection("sqlite", ConnectionRole::Targets, "Embedded database"),
        connection("postgresql", ConnectionRole::Targets, "Database server"),
    ];
    let expected = state(&compose(&manifest).unwrap());
    manifest.projects[0].connections.reverse();

    // Act
    let actual = state(&compose(&manifest).unwrap());

    // Assert
    assert_eq!(expected.semantic_hash, actual.semantic_hash);
    assert_eq!(
        serde_json::to_value(&expected.edges).unwrap(),
        serde_json::to_value(&actual.edges).unwrap()
    );
}

#[test]
fn shared_technology_binding_moves_the_connection() {
    // Arrange
    let mut manifest = fixture();
    manifest.projects[0].connections = vec![connection(
        "rust",
        ConnectionRole::ImplementedWith,
        "Query engine",
    )];
    let mut base: Config =
        toml::from_str(include_str!("../../fixtures/earlier/profile.toml")).unwrap();
    base.shared_technologies
        .insert("example-labs/rust".into(), "rust".into());

    // Act
    let (config, _) = compose_organizations(&base, &[manifest], &LayoutAssignments::new()).unwrap();

    // Assert
    let project = config
        .projects
        .iter()
        .find(|project| project.id == "example-labs/database")
        .unwrap();

    assert_eq!(project.connections[0].technology, "rust");
}

#[test]
fn invalid_connections_are_rejected() {
    let role = ConnectionRole::Targets;
    let mut foreign = connection("sqlite", role, "");
    foreign.package = Some("Other.Package".into());

    for (connections, expected) in [
        (vec![connection("unknown", role, "")], "unknown"),
        (vec![connection("sqlite", role, "Two\nlines")], "purpose"),
        (vec![connection("sqlite", role, " padded")], "purpose"),
        (vec![connection("sqlite", role, &"x".repeat(81))], "purpose"),
        (
            vec![
                connection("sqlite", role, "A"),
                connection("sqlite", role, "B"),
            ],
            "duplicate",
        ),
        (vec![foreign], "package"),
    ] {
        // Arrange
        let mut manifest = fixture();
        manifest.projects[0].connections = connections;

        // Act
        let result = compose(&manifest).and_then(|config| validate_config(&config));

        // Assert
        assert!(
            result.unwrap_err().to_string().contains(expected),
            "{expected}"
        );
    }
}

#[test]
fn featured_projects_keep_their_order_and_must_exist() {
    // Arrange
    let mut config = compose(&fixture()).unwrap();
    let ids = ["project:example-labs/database", "project:editor-theme"].map(String::from);
    config.presentation.featured = ids.to_vec();

    // Act
    let state = state(&config);

    // Assert
    assert_eq!(state.presentation.featured, ids);
    assert!(validate_state(&state).is_ok());

    for invalid in [
        vec!["project:absent".to_string()],
        vec!["domain:personal".to_string()],
        vec![ids[0].clone(), ids[0].clone()],
        (0..5).map(|index| format!("project:{index}")).collect(),
    ] {
        config.presentation.featured = invalid;
        assert!(validate_config(&config).is_err());
    }
}

#[test]
fn detached_state_rejects_a_purpose_outside_technology_relationships() {
    // Arrange
    let mut state = state(&compose(&fixture()).unwrap());
    let edge = state
        .edges
        .iter_mut()
        .find(|edge| edge.kind == EdgeKind::Contains)
        .unwrap();
    edge.purpose = Some("Owner".into());

    // Act
    let result = validate_state(&state);

    // Assert
    assert!(result.unwrap_err().to_string().contains("purpose"));
}
