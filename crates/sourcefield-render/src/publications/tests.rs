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

/// Supply a public project with two providers so a common version must be verified twice.
fn policy_config(layout: PublicationLayout) -> Config {
    let mut config = fixture();
    config.presentation.publication_layout = layout;
    config.projects.push(
        serde_json::from_value(serde_json::json!({
            "id": "example", "label": "Example.Lib", "surface_label": "Library",
            "domain": "org", "visibility": "public", "status": "active", "visual": "provider",
            "anchor": [985, 342], "radius": 48, "weight": 0.8, "summary": "A library",
            "show_in_readme": true, "repository": "example-org/Example.Lib"
        }))
        .unwrap(),
    );

    let group = &mut config.publications[0];
    group.owner = Some("example-org".into());
    group.family_info = Some(
        serde_json::from_value(serde_json::json!({
            "release_policy": true
        }))
        .unwrap(),
    );

    let mut adapter = group.packages[0].clone();
    adapter.id = "Example.Lib.Adapter".into();
    adapter.url = "https://www.nuget.org/packages/Example.Lib.Adapter/".into();
    group.packages.push(adapter);

    config
}

/// Observe two active branches. A missing provider stays absent from the capture.
fn policy_snapshot(adapter: Option<&str>) -> Snapshot {
    let mut latest = serde_json::json!({"example.lib": "11.1.0"});

    if let Some(version) = adapter {
        latest["example.lib.adapter"] = version.into();
    }

    serde_json::from_value(serde_json::json!({
        "schema_version": 1,
        "packages": [
            {"id":"Example.Lib", "owner":"example-org", "version":"11.1.0", "total_downloads":10},
            {"id":"Example.Lib.Adapter", "owner":"example-org", "version":"11.1.1",
             "total_downloads":9}
        ],
        "release_lines": {"example-org/Example.Lib": [
            {"major": 11, "frameworks": [10, 11], "versions": latest},
            {"major": 10, "frameworks": [10], "versions": {}}
        ]}
    }))
    .unwrap()
}

fn render_policy(config: &Config, snapshot: &Snapshot) -> String {
    let state = build_state(config, snapshot, "fixture").unwrap();

    render_svg(&state, Theme::Dark, false)
}

/// Both packages ship a stable maintenance line alongside the next major's RC.
fn stable_and_rc_snapshot() -> Snapshot {
    let mut snapshot = policy_snapshot(None);
    let lines = snapshot.release_lines.values_mut().next().unwrap();
    lines[0].frameworks = vec![11];

    for package in &mut snapshot.packages {
        let id = package.id.to_ascii_lowercase();
        package.version = Some("11.0.0-rc.1".into());
        lines[0].versions.insert(id.clone(), "11.0.0-rc.1".into());
        lines[1].versions.insert(id, "10.3.0".into());
    }

    snapshot
}

/// Check each anchor in isolation so swapped links cannot pass on matching text elsewhere.
fn assert_stable_and_rc_links(svg: &str, package: &str) {
    for (version, framework) in [("11.0.0-rc.1", ".NET 11"), ("10.3.0", ".NET 10")] {
        let href = format!("href=\"https://www.nuget.org/packages/{package}/{version}/\"");
        let mut links = svg
            .split("<a ")
            .skip(1)
            .filter_map(|anchor| anchor.split_once("</a>").map(|(link, _)| link))
            .filter(|link| link.contains(&href));

        let link = links.next().unwrap_or_else(|| panic!("missing {href}"));

        assert!(links.next().is_none(), "duplicate {href}");
        assert!(link.contains(&format!(
            "aria-label=\"{package} {version} for {framework}\""
        )));
        assert!(link.contains(&format!(">{version}</text>")));
        assert!(link.contains(&format!(">{framework}</text>")));
    }
}

#[test]
fn compact_links_stable_and_rc_lines_for_the_same_family() {
    // Arrange
    let config = policy_config(PublicationLayout::Compact);
    let snapshot = stable_and_rc_snapshot();

    // Act
    let svg = render_policy(&config, &snapshot);

    // Assert
    assert_stable_and_rc_links(&svg, "Example.Lib");
    assert_eq!(svg.matches("data-part=\"framework\"").count(), 2);
    assert!(svg.contains("Example.Lib, 2 packages, 11.0.0-rc.1 for .NET 11, 10.3.0 for .NET 10"));
}

#[test]
fn detailed_links_stable_and_rc_lines_for_each_package() {
    // Arrange
    let config = policy_config(PublicationLayout::Detailed);
    let snapshot = stable_and_rc_snapshot();

    // Act
    let svg = render_policy(&config, &snapshot);

    // Assert
    assert_stable_and_rc_links(&svg, "Example.Lib");
    assert_stable_and_rc_links(&svg, "Example.Lib.Adapter");
    assert_eq!(svg.matches("data-part=\"framework\"").count(), 4);
}

#[test]
fn compact_prerelease_only_family_links_its_rc_without_an_extra_framework_line() {
    // Arrange
    let config = policy_config(PublicationLayout::Compact);
    let mut snapshot = policy_snapshot(Some("11.0.0-rc.1"));
    let lines = snapshot.release_lines.values_mut().next().unwrap();
    lines.truncate(1);
    lines[0]
        .versions
        .insert("example.lib".into(), "11.0.0-rc.1".into());

    // Act
    let svg = render_policy(&config, &snapshot);

    // Assert
    assert!(svg.contains(">11.0.0-rc.1</text>"));
    assert!(svg.contains("href=\"https://www.nuget.org/packages/Example.Lib/11.0.0-rc.1/\""));
    assert!(svg.contains("11.0.0-rc.1 for .NET 10 / 11"));
    assert_eq!(svg.matches("data-part=\"framework\"").count(), 1);
    assert!(!svg.contains("10.x missing"));
}

#[test]
fn compact_release_lines_link_only_the_verified_common_version() {
    // Arrange
    let config = policy_config(PublicationLayout::Compact);
    let snapshot = policy_snapshot(Some("11.1.0"));

    // Act
    let svg = render_policy(&config, &snapshot);

    // Assert
    assert!(svg.contains("data-section=\"release-lines\""));
    assert!(svg.contains(">2 packages</text>"));
    assert!(svg.contains(">11.1.0</text>"));
    assert!(svg.contains(">10.x missing</text>"));
    assert!(svg.contains("href=\"https://www.nuget.org/packages/Example.Lib/11.1.0/\""));
    assert!(svg.contains(
        "aria-label=\"Example.Lib, 2 packages, 11.1.0 for .NET 10 / 11, 10.x missing for .NET 10\""
    ));
    assert_eq!(svg.matches("data-part=\"framework\"").count(), 2);
    assert!(svg.contains("NUGET / 2 PUBLISHED PACKAGES"));
}

#[test]
fn detailed_release_lines_link_each_rc_without_claiming_family_consensus() {
    // Arrange
    let config = policy_config(PublicationLayout::Detailed);
    let snapshot = policy_snapshot(Some("11.0.0-rc.2"));

    // Act
    let svg = render_policy(&config, &snapshot);

    // Assert
    assert!(svg.contains("/Example.Lib.Adapter/11.0.0-rc.2/"));
    assert!(svg.contains("/Example.Lib/11.1.0/"));
    assert!(!svg.contains("/Example.Lib/11.0.0-rc.2/"));
}

#[test]
fn mixed_compact_line_does_not_link_a_representative_version() {
    // Arrange
    let config = policy_config(PublicationLayout::Compact);
    let snapshot = policy_snapshot(Some("11.1.1"));

    // Act
    let svg = render_policy(&config, &snapshot);

    // Assert
    assert!(svg.contains(">11.x mixed</text>"));
    assert!(!svg.contains("/11.1."));
}

#[test]
fn partial_compact_line_never_implies_all_providers_were_published() {
    // Arrange
    let config = policy_config(PublicationLayout::Compact);
    let snapshot = policy_snapshot(None);

    // Act
    let svg = render_policy(&config, &snapshot);

    // Assert
    assert!(svg.contains(">11.x partial</text>"));
    assert!(!svg.contains("/11.1."));
}

#[test]
fn planned_release_line_shows_its_framework_without_a_registry_link() {
    // Arrange
    let mut config = policy_config(PublicationLayout::Compact);
    let group = &mut config.publications[0];
    group.packages.clear();
    group.family_info.as_mut().unwrap().planned = vec![sourcefield_core::PlannedPackage {
        id: "Example.Lib".into(),
        label: "Library".into(),
        summary: "Planned library".into(),
    }];

    let mut snapshot = policy_snapshot(None);
    snapshot.packages.clear();
    snapshot
        .release_lines
        .values_mut()
        .next()
        .unwrap()
        .remove(0);

    // Act
    let svg = render_policy(&config, &snapshot);

    // Assert
    assert!(svg.contains(">1 package</text>"));
    assert!(svg.contains(">Planned</text>"));
    assert!(svg.contains("stroke-dasharray=\"4.4 2.2\""));
    assert!(svg.contains(">.NET 10</text>"));
    assert!(!svg.contains("https://www.nuget.org/packages/"));
}

#[test]
fn detailed_lines_link_each_package_at_its_own_stable_version() {
    // Arrange
    let config = policy_config(PublicationLayout::Detailed);
    let snapshot = policy_snapshot(Some("11.1.1"));

    // Act
    let svg = render_policy(&config, &snapshot);

    // Assert
    assert_eq!(svg.matches("data-package-row=").count(), 2);
    assert_eq!(svg.matches("data-section=\"release-lines\"").count(), 2);
    assert!(svg.contains("href=\"https://www.nuget.org/packages/Example.Lib/11.1.0/\""));
    assert!(svg.contains("href=\"https://www.nuget.org/packages/Example.Lib.Adapter/11.1.1/\""));
    assert!(!svg.contains("/Example.Lib.Adapter/11.1.0/"));
}

#[test]
fn no_release_data_keeps_the_existing_caption() {
    // Arrange
    let config = policy_config(PublicationLayout::Compact);
    let snapshot = Snapshot::default();

    // Act
    let svg = render_policy(&config, &snapshot);

    // Assert
    assert!(!svg.contains("data-section=\"release-lines\""));
    assert!(svg.contains(">2 packages</text>"));
}

#[test]
fn detached_version_cannot_change_a_package_link_destination() {
    // Arrange
    let config = policy_config(PublicationLayout::Detailed);
    let snapshot = policy_snapshot(Some("11.1.1"));
    let mut state = build_state(&config, &snapshot, "fixture").unwrap();
    let line = &mut state.release_lines.values_mut().next().unwrap()[0];
    line.versions
        .insert("example.lib".into(), "11.1.0/extra".into());

    // Act
    let svg = render_svg(&state, Theme::Dark, false);

    // Assert
    assert!(!svg.contains("/Example.Lib/11.1.0/extra"));
    assert!(svg.contains("/Example.Lib.Adapter/11.1.1/"));
}

#[test]
fn detached_package_link_cannot_advertise_another_packages_release() {
    // Arrange
    let config = policy_config(PublicationLayout::Compact);
    let snapshot = policy_snapshot(Some("11.1.0"));
    let mut state = build_state(&config, &snapshot, "fixture").unwrap();
    let member = state
        .nodes
        .iter_mut()
        .find(|node| node.id == "package:Example.Lib")
        .unwrap();

    member.url = Some("https://www.nuget.org/packages/Other/".into());

    // Act
    let svg = render_svg(&state, Theme::Dark, false);

    // Assert
    assert!(!svg.contains("/Other/11.1.0/"));
}

#[test]
fn narrow_canvas_preserves_the_longest_stable_version_and_target_set() {
    // Arrange
    let mut config = policy_config(PublicationLayout::Compact);
    config.render.width = 1200;
    config.domains[0].anchor = [640.0, 400.0];
    config.publications[0].surface_label = "LongFamily".repeat(4);
    let mut snapshot = policy_snapshot(Some("11.1.0"));
    let line = &mut snapshot.release_lines.values_mut().next().unwrap()[0];
    line.major = 999;
    line.frameworks = vec![111, 222, 333, 999];

    for value in line.versions.values_mut() {
        *value = "999.2147483647.2147483647.2147483647".into();
    }

    // Act
    let svg = render_policy(&config, &snapshot);

    // Assert
    assert!(svg.contains(">999.2147483647.2147483647.2147483647</text>"));
    assert!(svg.contains(">.NET 111 / 222 / 333 / 999</text>"));
    assert!(svg.contains("textLength=\"186\""));
    assert!(svg.contains("textLength=\"153\""));
}

#[test]
fn detailed_plans_name_each_major_without_inventing_a_package_url() {
    // Arrange
    let mut config = policy_config(PublicationLayout::Detailed);
    let info = config.publications[0].family_info.as_mut().unwrap();

    info.planned.push(sourcefield_core::PlannedPackage {
        id: "Example.Lib.Future".into(),
        label: "Future".into(),
        summary: "Planned provider".into(),
    });

    let snapshot = policy_snapshot(Some("11.1.0"));

    // Act
    let svg = render_policy(&config, &snapshot);

    // Assert
    assert!(svg.contains(">11.x planned</text>"));
    assert!(svg.contains(">10.x planned</text>"));
    assert!(!svg.contains("/packages/Example.Lib.Future"));
}

/// Retrieve a label's own attributes, excluding neighboring text and link markup.
fn text_attributes<'a>(svg: &'a str, value: &str) -> &'a str {
    let (before, _) = svg.split_once(&format!(">{value}</text>")).unwrap();

    before.rsplit_once("<text ").unwrap().1
}

/// Parse design-space measurements without depending on the formatter's decimal precision.
fn measurement(attributes: &str, name: &str) -> f32 {
    let (_, value) = attributes.split_once(&format!("{name}=\"")).unwrap();

    value.split_once('"').unwrap().0.parse().unwrap()
}

fn assert_fitted_release_title(title: &str) {
    // Arrange
    let mut config = policy_config(PublicationLayout::Compact);
    config.publications[0].surface_label = title.into();
    let snapshot = policy_snapshot(Some("11.1.0"));

    // Act
    let svg = render_policy(&config, &snapshot);

    // Assert
    let heading = text_attributes(&svg, title);
    let count = text_attributes(&svg, "2 packages");
    let title_end = measurement(heading, "data-title-end");
    let count_start = measurement(count, "data-count-start");
    let fitted_end = measurement(heading, "x") + measurement(heading, "textLength");

    assert!(heading.contains("data-part=\"release-title\""));
    assert!(fitted_end <= title_end);
    assert!((count_start - title_end - 15.0).abs() < 0.001);
    assert!(count_start < measurement(count, "x"));
}

#[test]
fn bold_title_reserves_space_beyond_the_regular_fallback_allowance() {
    assert_fitted_release_title("PostgresMigrations");
}

#[test]
fn qualified_title_cannot_touch_the_release_count() {
    assert_fitted_release_title("Doka.SafeMigrations");
}

#[test]
fn approved_heading_and_count_keep_their_natural_advances() {
    // Arrange
    let mut config = policy_config(PublicationLayout::Compact);
    config.publications[0].surface_label = "SafeMigrations".into();
    let snapshot = policy_snapshot(Some("11.1.0"));

    // Act
    let svg = render_policy(&config, &snapshot);

    // Assert
    assert!(!text_attributes(&svg, "SafeMigrations").contains("textLength="));
    assert!(!text_attributes(&svg, "2 packages").contains("textLength="));
    assert!(!text_attributes(&svg, ".NET 10 / 11").contains("textLength="));
}

#[test]
fn compact_framework_reserves_fallback_space_before_the_column_edge() {
    // Arrange
    let config = policy_config(PublicationLayout::Compact);
    let mut snapshot = policy_snapshot(Some("11.1.0"));
    snapshot.release_lines.values_mut().next().unwrap()[0].frameworks = vec![10, 11, 111, 222];

    // Act
    let svg = render_policy(&config, &snapshot);

    // Assert
    let framework = text_attributes(&svg, ".NET 10 / 11 / 111 / 222");
    assert!(framework.contains("data-framework-end=\"604\""));
    assert!(framework.contains("textLength="));
}

#[test]
fn detailed_framework_exposes_the_package_column_boundary() {
    // Arrange
    let config = policy_config(PublicationLayout::Detailed);
    let snapshot = policy_snapshot(Some("11.1.0"));

    // Act
    let svg = render_policy(&config, &snapshot);

    // Assert
    assert_eq!(svg.matches("data-framework-end=\"571\"").count(), 4);
    assert!(!svg.contains("data-title-end="));
}

#[test]
fn compact_family_without_lines_keeps_the_full_unmarked_title_width() {
    // Arrange
    let mut config = policy_config(PublicationLayout::Compact);
    config.publications[0].surface_label = "Doka.SafeMigrations".into();
    let snapshot = Snapshot::default();

    // Act
    let svg = render_policy(&config, &snapshot);

    // Assert
    let heading = text_attributes(&svg, "Doka.SafeMigrations");
    assert!(!heading.contains("textLength="));
    assert!(!svg.contains("data-title-end="));
    assert!(!svg.contains("data-count-start="));
    assert!(!svg.contains("data-framework-end="));
}
