//! Geometry contracts for local profiles, resolved domains and retained frames.

use super::*;
use crate::{Snapshot, build_state, validate_config, validate_state};

/// Start with two real layout policies and a catalog authored in TOML.
fn profile() -> Config {
    let source = include_str!("../../fixtures/earlier/profile.toml");
    let mut config: Config = toml::from_str(source).unwrap();

    // Give the larger hub caption its own space in the legacy example.
    config
        .projects
        .iter_mut()
        .find(|p| p.id == "state-trace")
        .unwrap()
        .anchor[0] = 720.0;
    config.domains[0].icon = Some("beacon".into());
    config.layout.radii.insert("domain:personal".into(), 98.0);
    config.icons.insert(
        "beacon".into(),
        toml::from_str(
            r#"
        radius = 98
        [[layers]]
        [[layers.elements]]
        geometry = { shape = "circle", center = [0, 0], radius = 98 }
    "#,
        )
        .unwrap(),
    );

    config
}

#[test]
fn smooth_bridge_terminates_at_both_circle_boundaries() {
    let mut config = profile();
    let route = ConnectionControls::Smooth([
        [650.0, 522.0],
        [740.0, 498.0],
        [850.0, 500.0],
        [1000.0, 519.0],
    ]);

    config
        .presentation
        .curves
        .insert("domain:sample-labs".into(), route);

    let state = build_state(&config, &Snapshot::default(), "fixture").unwrap();

    let hub = |id| state.nodes.iter().find(|node| node.id == id).unwrap();
    let left = hub("domain:personal");
    let right = hub("domain:sample-labs");
    let [start, end] = route.endpoints(left, right).unwrap();

    assert_eq!(left.radius, 98.0);
    assert_eq!(start, [549.0, 522.0]);
    assert_eq!(end, [f64::from(right.x - right.radius), 519.0]);
}

#[test]
fn reflected_control_cannot_leave_canvas() {
    let curve = ConnectionControls::Smooth([[10.0, 50.0], [20.0, 90.0], [50.0, 5.0], [80.0, 45.0]]);

    let error = curve.validate("domain:labs", 100, 100).unwrap_err();

    assert!(error.to_string().contains("smooth bridge"));
}

#[test]
fn projects_reject_smooth_domain_bridges() {
    let curve = ConnectionControls::Smooth([[30.0, 30.0]; 4]);

    let result = curve.validate("project:sample", 100, 100);

    assert!(result.is_err());
}

#[test]
fn nonfinite_coordinates_never_reach_svg() {
    let curve = ConnectionControls::Cubic([[f32::NAN, 1.0], [2.0, 3.0]]);

    let result = curve.validate("project:sample", 100, 100);

    assert!(result.is_err());
}

#[test]
fn crossing_back_through_a_disk_is_rejected_even_when_handles_are_outside() {
    let center = [100.0, 100.0];
    let path = [[120.0, 100.0], [135.0, 100.0], [0.0, 100.0], [160.0, 100.0]];

    let clear = outside(path, center, 20.0, 8);

    assert!(!clear);
}

#[test]
fn handles_inside_a_disk_cannot_produce_a_radial_tip() {
    let center = [10.0, 20.0];

    let result = tip(center, [13.0, 21.0], 5.0);

    assert!(result.is_none());
}

#[test]
fn unresolved_targets_are_rejected_after_composition() {
    let mut config = profile();
    config.presentation.curves.insert(
        "project:absent".into(),
        ConnectionControls::Cubic([[10.0, 20.0]; 2]),
    );

    let error = validate_config(&config).unwrap_err();

    assert!(error.to_string().contains("unknown curve target"));
}

#[test]
fn hidden_targets_cannot_leave_orphan_routes_in_history() {
    let mut state = build_state(&profile(), &Snapshot::default(), "fixture").unwrap();
    let target = state
        .nodes
        .iter_mut()
        .find(|node| node.id == "project:agent-tools")
        .unwrap();

    target.show_in_readme = false;
    state.presentation.curves.insert(
        target.id.clone(),
        ConnectionControls::Cubic([[400.0, 390.0], [370.0, 360.0]]),
    );

    let error = validate_state(&state).unwrap_err();

    assert!(error.to_string().contains("invalid ownership curve"));
}

#[test]
fn history_rejects_an_out_of_bounds_hub() {
    let mut state = build_state(&profile(), &Snapshot::default(), "fixture").unwrap();
    let hub = state
        .nodes
        .iter_mut()
        .find(|node| node.id == "domain:personal")
        .unwrap();

    hub.x = hub.radius - 1.0;

    let error = validate_state(&state).unwrap_err();

    assert!(error.to_string().contains("hub outside canvas"));
}

#[test]
fn flat_icons_cannot_replace_the_hub() {
    let mut config = profile();
    config.domains[0].icon = Some("builtin:sourcefield".into());

    let error = validate_config(&config).unwrap_err();

    assert!(error.to_string().contains("layered icon"));
}

#[test]
fn custom_radii_require_explicit_hub_artwork() {
    let mut config = profile();
    config.domains[0].icon = None;

    let error = validate_config(&config).unwrap_err();

    assert!(error.to_string().contains("custom radius"));
}

#[test]
fn projects_have_the_same_title_on_personal_and_organization_pages() {
    // Arrange
    let mut config = profile();
    let mut project = config.projects[0].clone();
    project.icon = Some("beacon".into());
    project.label = "Example.Tables".into();
    project.surface_label = "Tables".into();

    for variant in [ProfileVariant::Personal, ProfileVariant::Organization] {
        for prefix in [None, Some("Example.")] {
            config.profile.variant = variant;
            project.label_prefix = prefix.map(str::to_owned);

            // Act
            let (title, shown, style) = project_title(&config, &project);

            // Assert
            assert_eq!(title, "Tables");
            assert_eq!(
                shown,
                prefix.filter(|_| variant == ProfileVariant::Organization)
            );
            assert!(style.is_some(), "the project needs complete artwork");
        }
    }
}
