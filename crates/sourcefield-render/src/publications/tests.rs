//! Family layouts use approved observations and keep placeholders out of the link graph.

use super::*;
use crate::{Theme, render_svg};
use sourcefield_core::{Config, Snapshot, build_state};

fn fixture() -> Config {
    serde_json::from_value(serde_json::json!({
        "schema_version": 1,
        "profile": {"variant": "personal", "username": "example-user", "display_name": "User",
            "organization": "example-org", "headline": "Tools", "tagline": "Public profile",
            "pages_url": "https://example.com/", "source_url": "https://github.com/user/repo"},
        "collection": {"github_user": "example-user"},
        "presentation": {"publication_layout": "compact"},
        "render": {"width": 1800, "height": 1795},
        "domains": [{"id": "org", "label": "Org", "owner": "example-org",
            "kind": "organization", "anchor": [1260, 519], "summary": "Public projects"}],
        "publications": [{
            "id": "example", "label": "Example.Lib", "surface_label": "Library",
            "owner": "example-org", "discovery_prefixes": ["Example.Lib"],
            "domain": "org", "registry": "nuget", "anchor": [76, 1017],
            "summary": "Data & tools", "show_in_readme": true,
            "family_info": {
                "badges": [{"label": "SQL", "package": "Example.Lib.Sql"}],
                "planned": [{"id": "Example.Lib.Sql", "label": "Sql", "summary": "SQL provider"}]
            },
            "packages": [{
                "id": "Example.Lib", "family": "core", "summary": "Core package",
                "url": "https://www.nuget.org/packages/Example.Lib/"
            }]
        }]
    }))
    .unwrap()
}

fn render_view(config: &Config) -> String {
    let state = build_state(config, &Snapshot::default(), "fixture").unwrap();

    render_svg(&state, Theme::Dark, false)
}

#[test]
fn compact_preserves_plans_without_claiming_unobserved_versions() {
    // Arrange
    let config = fixture();

    // Act
    let svg = render_view(&config);

    // Assert
    assert!(svg.contains("NUGET / 1 PUBLISHED PACKAGE<"));
    assert!(svg.contains("LIBRARY / 1 PLANNED"));
    assert!(svg.contains("Data &amp; tools"));
    assert!(!svg.contains("/packages/Example.Lib.Sql"));
}

#[test]
fn detailed_distinguishes_plans_and_links() {
    // Arrange
    let mut config = fixture();
    config.presentation.publication_layout = PublicationLayout::Detailed;

    // Act
    let svg = render_view(&config);

    // Assert
    assert_eq!(svg.matches("data-package-row=").count(), 2);
    assert_eq!(svg.matches("class=\"package-connector\"").count(), 1);
    assert!(svg.contains("href=\"https://www.nuget.org/packages/Example.Lib/\""));
    assert!(svg.contains("data-planned=\"true\""));
    assert!(!svg.contains("/packages/Example.Lib.Sql"));
}

fn with_packages(first: Option<&str>, second: Option<&str>) -> String {
    use sourcefield_core::PackageSnapshot;

    let mut config = fixture();
    let group = &mut config.publications[0];
    let mut adapter = group.packages[0].clone();
    adapter.id = "Example.Lib.Adapter".into();
    adapter.url = "https://www.nuget.org/packages/Example.Lib.Adapter/".into();
    group.packages.push(adapter);
    let snapshot = Snapshot {
        packages: group
            .packages
            .iter()
            .zip([first, second])
            .map(|(package, version)| PackageSnapshot {
                id: package.id.clone(),
                version: version.map(str::to_string),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };

    let state = build_state(&config, &snapshot, "fixture").unwrap();

    render_svg(&state, Theme::Light, true)
}

#[test]
fn one_version_requires_every_published_member_to_agree() {
    // Arrange
    let common = Some("1.0.0-rc.2");

    // Act
    let svg = with_packages(common, common);

    // Assert
    assert!(svg.contains(">1.0.0-rc.2 / 2 packages / 1 planned<"));
    assert!(svg.contains("href=\"https://www.nuget.org/packages/Example.Lib/\""));
}

#[test]
fn mismatched_versions_never_show_a_family_wide_version() {
    // Arrange
    let versions = [Some("1.2.0"), Some("1.2.1")];

    // Act
    let svg = with_packages(versions[0], versions[1]);

    // Assert
    assert!(svg.contains(">Mixed versions / 2 packages / 1 planned<"));
    assert!(!svg.contains(">1.2.0"));
}

#[test]
fn partial_observation_displays_counts_only() {
    // Arrange
    let known = Some("3.4.5");

    // Act
    let svg = with_packages(known, None);

    // Assert
    assert!(svg.contains(">2 packages / 1 planned<"));
    assert!(!svg.contains("3.4.5"));
}

#[test]
fn visible_published_badge_links_to_its_member() {
    // Arrange
    let mut config = fixture();
    let family = config.publications[0].family_info.as_mut().unwrap();
    family.badges[0].package = Some("Example.Lib".into());

    // Act
    let svg = render_view(&config);

    // Assert
    assert_eq!(
        svg.matches("href=\"https://www.nuget.org/packages/Example.Lib/\"")
            .count(),
        2
    );
    assert!(svg.contains(">SQL</text></a>"));
}

#[test]
fn hidden_families_emit_neither_links_nor_headings() {
    // Arrange
    let mut config = fixture();
    config.publications[0].show_in_readme = false;

    // Act
    let svg = render_view(&config);

    // Assert
    assert!(!svg.contains("data-module=\"publications\""));
    assert!(!svg.contains("Example.Lib"));
}

#[test]
fn a_planned_only_family_has_no_nuget_links_or_published_members() {
    // Arrange
    let mut config = fixture();
    config.presentation.publication_layout = PublicationLayout::Detailed;
    config.publications[0].packages.clear();

    // Act
    let svg = render_view(&config);

    // Assert
    assert!(svg.contains("NUGET / 0 PUBLISHED PACKAGES"));
    assert!(svg.contains("NOT YET ON NUGET"));
    assert!(!svg.contains("nuget.org"));
    assert!(!svg.contains("data-node-kind=\"package\""));
}

#[test]
fn badges_keep_unique_clip_ids_for_a_reused_icon() {
    // Arrange
    let mut config = fixture();
    let info = config.publications[0].family_info.as_mut().unwrap();
    info.badges[0].icon = Some("builtin:database-safe".into());
    info.badges.push(info.badges[0].clone());

    // Act
    let svg = render_view(&config);

    // Assert
    let clips = svg
        .split("id=\"icon-clip-")
        .skip(1)
        .map(|tail| tail.split('"').next().unwrap())
        .collect::<Vec<_>>();

    assert_eq!(clips.len(), 2);
    assert_ne!(clips[0], clips[1]);
}

#[test]
fn minimum_canvas_width_preserves_detailed_package_centerline() {
    // Arrange
    let mut config = fixture();
    config.domains[0].anchor = [640.0, 400.0];
    config.render.width = 1200;
    config.presentation.publication_layout = PublicationLayout::Detailed;

    // Act
    let state = build_state(&config, &Snapshot::default(), "fixture").unwrap();

    // Assert
    let node = |kind| state.nodes.iter().find(|node| node.kind == kind).unwrap();
    assert_eq!(node(NodeKind::Publication).x, node(NodeKind::Package).x);
    assert_eq!(node(NodeKind::Package).radius, 20.0);
}

fn assert_reusable(layout: PublicationLayout) {
    // Arrange
    let mut config = fixture();
    config.presentation.publication_layout = layout;
    let state = build_state(&config, &Snapshot::default(), "fixture").unwrap();
    let flavors = [
        (Theme::Dark, true),
        (Theme::Light, true),
        (Theme::Dark, false),
    ];
    let expected = flavors.map(|(theme, motion)| render_svg(&state, theme, motion));
    let prepared = PreparedPresentation::new(&state);

    // Act
    let actual = flavors.map(|(theme, motion)| prepared.render(theme, motion));

    // Assert
    assert_eq!(actual, expected);
    assert_eq!(prepared.families.len(), 1);
    assert_eq!(prepared.families[0].members.len(), 1);
    assert_eq!(prepared.families[0].plans().len(), 1);
}

#[test]
fn prepared_compact_families_match_independent_renders() {
    assert_reusable(PublicationLayout::Compact);
}

#[test]
fn prepared_detailed_families_match_independent_renders() {
    assert_reusable(PublicationLayout::Detailed);
}

#[test]
fn legacy_does_not_build_a_second_family_index() {
    // Arrange
    let mut config = fixture();
    config.presentation.publication_layout = PublicationLayout::Legacy;
    config.publications[0].family_info = None;
    let state = build_state(&config, &Snapshot::default(), "fixture").unwrap();

    // Act
    let prepared = PreparedPresentation::new(&state);

    // Assert
    assert!(prepared.families.is_empty());
}

#[test]
fn compact_badges_and_readable_summaries_keep_their_natural_width() {
    // Arrange
    let mut config = fixture();
    let group = &mut config.publications[0];
    group.summary = "EF Core provider, spatial types and caching".into();
    let info = group.family_info.as_mut().unwrap();

    info.badges = ["MySQL", "PostgreSQL", "SQLite", "SQL Server"]
        .map(|label| sourcefield_core::FamilyBadge {
            label: label.to_string(),
            icon: Some("builtin:database-safe".into()),
            package: None,
        })
        .to_vec();

    // Act
    let svg = render_view(&config);

    // Assert
    assert!(svg.contains(">MySQL</text>"));
    assert!(svg.contains(">EF Core provider, spatial types and caching</text>"));
    assert!(!svg.contains("textLength="));
}

#[test]
fn very_wide_badges_still_fit_the_card() {
    // Arrange
    let mut config = fixture();
    let info = config.publications[0].family_info.as_mut().unwrap();
    info.badges[0].label = "W".repeat(36);

    // Act
    let svg = render_view(&config);

    // Assert
    assert!(svg.contains("textLength=\"418\""));
}

#[test]
fn narrow_glyphs_are_not_stretched_to_the_summary_width() {
    // Arrange
    let mut config = fixture();
    config.publications[0].summary = "i".repeat(45);
    config.publications[0].family_info = None;

    // Act
    let svg = render_view(&config);

    // Assert
    assert!(!svg.contains("textLength="));
}

#[test]
fn nearly_full_summary_bounds_fallback_fonts_without_filling_the_column() {
    // Arrange
    let mut config = fixture();
    config.publications[0].summary = "a".repeat(42);

    // Act
    let svg = render_view(&config);

    // Assert
    let line = svg
        .split_once(&format!(">{}</text>", "a".repeat(42)))
        .unwrap()
        .0;
    let text = line.rsplit_once("<text ").unwrap().1;

    assert!(text.contains("textLength="));
    assert!(!text.contains("textLength=\"418\""));
}
