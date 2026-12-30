//! Mixed-profile SVG coverage with synthetic members and independent geometry expectations.

use sourcefield_core::{
    ProfileState, ProfileVariant, Provider, PublicationRow, PublicationSection, SectionMode,
    section_height,
};

use crate::{PreparedPresentation, Theme, render_svg};

fn member(name: &str) -> PublicationRow {
    PublicationRow {
        name: name.into(),
        label: "Kit & tools".into(),
        group: "Base".into(),
        selector: "latest".into(),
        version: "1.4.0".into(),
        url: Some(format!("https://www.npmjs.com/package/{name}/v/1.4.0")),
        status: "live".into(),
        deprecated: false,
        verified: true,
        summary: String::new(),
        metrics: Vec::new(),
    }
}

fn section(layout: SectionMode, rows: Vec<PublicationRow>, count: usize) -> PublicationSection {
    PublicationSection {
        id: "kit".into(),
        domain: "example".into(),
        label: "Example Kit".into(),
        provider: Provider::Npm,
        layout,
        rows,
        count,
        project: None,
    }
}

fn profile(sections: Vec<PublicationSection>) -> ProfileState {
    let (_, mut state) = crate::tests::fixture();
    state.canvas.height += section_height(&sections, state.canvas.width);
    state.sections = sections;

    state
}

fn distribution(svg: &str) -> &str {
    svg.split_once(r#"data-module="distribution""#)
        .unwrap()
        .1
        .split_once(r#"<g transform="translate(0 "#)
        .unwrap()
        .0
}

#[test]
fn empty_section_preserves_the_original_profile_bytes() {
    // Arrange
    let (_, original) = crate::tests::fixture();
    let empty = profile(vec![section(SectionMode::Grouped, vec![], 0)]);

    // Act
    let svg = render_svg(&empty, Theme::Light, true);

    // Assert
    assert_eq!(svg, render_svg(&original, Theme::Light, true));
    assert!(!svg.contains("data-section-id"));
}

#[test]
fn compact_preserves_distinct_channel_links_alongside_nuget_in_all_flavors() {
    // Arrange
    let latest = member("@example/core");
    let mut next = latest.clone();
    next.selector = "next".into();
    next.version = "2.0.0-rc.1".into();
    next.url = Some("https://www.npmjs.com/package/@example/core/v/2.0.0-rc.1".into());
    next.status = "fallback".into();
    next.deprecated = true;
    let state = profile(vec![section(SectionMode::Compact, vec![latest, next], 1)]);
    let prepared = PreparedPresentation::new(&state);

    // Act
    let variants = [
        prepared.render(Theme::Dark, false),
        prepared.render(Theme::Dark, true),
        prepared.render(Theme::Light, true),
    ];

    // Assert
    assert!(!variants[0].contains("@keyframes"));

    for svg in &variants {
        assert!(svg.contains("NUGET / 3 PACKAGES"));
        assert!(svg.contains(r#"role="group" aria-labelledby="title description""#));
        let panel = distribution(svg);
        assert!(panel.contains(">NPM / 1 PACKAGE<"));
        assert_eq!(panel.matches("<a ").count(), 2);

        let mut anchors = panel
            .split("<a ")
            .skip(1)
            .map(|a| a.split("</a>").next().unwrap());
        let latest = anchors.next().unwrap();
        let next = anchors.next().unwrap();

        assert!(latest.contains(r#"href="https://www.npmjs.com/package/@example/core/v/1.4.0""#));
        assert!(latest.contains(">latest / 1.4.0<"));
        assert!(latest.contains(r#"<rect x="64" y="1524" width="548" height="74""#));
        assert!(
            next.contains(r#"href="https://www.npmjs.com/package/@example/core/v/2.0.0-rc.1""#)
        );
        assert!(next.contains(">next / 2.0.0-rc.1<"));
        assert!(next.contains(r#"<rect x="626" y="1524" width="548" height="74""#));
        assert!(next.contains(concat!(
            r#"aria-label="npm / Kit &amp; tools / @example/core / next / 2.0.0-rc.1 / "#,
            r#"fallback / verified / deprecated""#
        )));
        assert!(!next.contains("1.4.0"));
    }
}

#[test]
fn grouped_counts_partition_identities_without_adding_projects_or_duplicate_selectors() {
    // Arrange
    let groups = [("Base", 4), ("Extensions", 4), ("Adapters", 11), ("MCP", 1)];
    let mut rows = vec![];

    for (group, count) in groups {
        for index in 0..count {
            let mut row = member(&format!("{}-{index}", group.to_lowercase()));
            row.group = group.into();
            rows.push(row);
        }
    }

    let mut second = rows[0].clone();
    second.selector = "current".into();
    rows.insert(1, second);
    let state = profile(vec![section(SectionMode::Grouped, rows, 20)]);

    // Act
    let svg = render_svg(&state, Theme::Light, false);

    // Assert
    assert_eq!(svg.matches(r#"data-node-kind="project""#).count(), 3);
    assert_eq!(svg.matches("data-member=").count(), 21);
    assert_eq!(svg.matches("data-group=").count(), 4);
    assert_eq!(state.canvas.height, 1795 + 96 + 4 * 44 + 9 * 82);
    assert!(svg.contains(">NPM / 20 PACKAGES<"));

    for (group, count) in groups {
        assert!(svg.contains(&format!(">{group} / {count}<")));
    }
}

#[test]
fn ineligible_members_never_emit_a_destination_even_from_manually_modified_state() {
    // Arrange
    let mut rows = vec![];
    for status in ["planned", "unavailable", "invalid", "withdrawn", "missing"] {
        let mut row = member(status);
        row.status = status.into();
        row.version.clear();
        row.verified = false;
        rows.push(row);
    }

    let mut state = profile(vec![section(SectionMode::Detailed, rows, 0)]);
    state.profile.variant = ProfileVariant::Organization;
    state
        .nodes
        .retain(|node| node.kind != sourcefield_core::NodeKind::Publication);

    // Act
    let svg = render_svg(&state, Theme::Dark, false);

    // Assert
    let panel = distribution(&svg);
    assert!(!svg.contains("NUGET /"));
    assert!(panel.contains(">NPM / 0 PACKAGES / 1 PLANNED<"));
    assert_eq!(panel.matches(r#"tabindex="0""#).count(), 5);
    assert!(panel.contains(r#"<rect x="64" y="1802" width="1672" height="74""#));
    assert!(!panel.contains("<a "));
}

#[test]
fn long_identity_and_selector_wrap_in_one_target_without_losing_text() {
    // Arrange
    let mut long = member(&"a".repeat(214));
    long.selector = "x".repeat(60);
    let compact = section(SectionMode::Compact, vec![long.clone(), member("short")], 2);
    let mut detailed = section(SectionMode::Detailed, vec![long], 1);
    detailed.id = "long".into();
    let state = profile(vec![compact, detailed]);

    // Act
    let svg = render_svg(&state, Theme::Dark, false);

    // Assert
    let panel = distribution(&svg);
    assert_eq!(state.canvas.height, 1795 + 2 * 178 + 7 * 21);
    assert_eq!(panel.matches(r#"width="548" height="179""#).count(), 2);
    assert!(panel.contains(r#"width="1672" height="116""#));
    assert_eq!(panel.matches("<tspan ").count(), 12);
    assert_eq!(panel.matches("<a ").count(), 3);
    assert_eq!(panel.matches(">aaaaaa</tspan>").count(), 1);
    assert_eq!(panel.matches(">xxxxxxxx / 1.4.0</tspan>").count(), 1);
}

#[test]
fn typed_counts_do_not_describe_nonpackage_sources_as_packages() {
    // Arrange
    let cases = [
        (
            Provider::GoModules,
            "example.org/demo",
            "GO MODULES / 1 MODULE",
        ),
        (
            Provider::GitHubReleases,
            "example/demo",
            "GITHUB RELEASES / 1 RELEASE",
        ),
        (
            Provider::DockerHub,
            "example/demo",
            "DOCKER HUB / 1 IMAGE REPOSITORY",
        ),
        (Provider::OpenVsx, "example.demo", "OPEN VSX / 1 LISTING"),
        (
            Provider::Homebrew,
            "formula/demo",
            "HOMEBREW / 1 INSTALL RECORD",
        ),
        (
            Provider::McpRegistry,
            "org.example/demo",
            "MCP REGISTRY / 1 DIRECTORY ENTRY",
        ),
    ];
    let sections = cases
        .iter()
        .map(|(provider, name, _)| {
            let mut row = member(name);
            row.url = provider.destination(name, &row.version);
            let mut section = section(SectionMode::Compact, vec![row], 1);
            section.id = provider.as_str().into();
            section.provider = *provider;

            section
        })
        .collect();
    let state = profile(sections);

    // Act
    let svg = render_svg(&state, Theme::Light, false);

    // Assert
    for (_, _, expected) in cases {
        assert!(svg.contains(&format!(">{expected}<")));
    }
}

#[test]
fn auto_layout_resolves_once_in_core_between_explicit_layouts() {
    // Arrange
    use sourcefield_core::{PublicationLayout, Snapshot, build_state};

    let (mut config, _) = crate::tests::fixture();
    config.version = 2;
    config.presentation.publication_layout = PublicationLayout::Compact;
    config.distributions = [
        ("dense", "compact", vec![("dense".to_string(), "")]),
        ("edge", "auto", vec![("a".repeat(52), "")]),
        ("wide", "auto", vec![("b".repeat(53), "")]),
        (
            "groups",
            "auto",
            vec![("one".into(), "Core"), ("two".into(), "More")],
        ),
        ("full", "detailed", vec![("full".into(), "")]),
    ]
    .into_iter()
    .map(|(id, layout, rows)| {
        let members = rows
            .into_iter()
            .map(|(name, group)| serde_json::json!({"name": name, "group": group}))
            .collect::<Vec<_>>();

        serde_json::from_value(serde_json::json!({
            "id": id, "domain": "example", "label": id, "provider": "npm",
            "family": id, "layout": layout, "members": members
        }))
        .unwrap()
    })
    .collect();
    let snapshot = Snapshot {
        schema_version: 2,
        ..Snapshot::default()
    };

    // Act
    let state = build_state(&config, &snapshot, "fixture").unwrap();
    let svg = render_svg(&state, Theme::Dark, false);

    // Assert
    let layouts = svg
        .split(r#"data-module="distribution""#)
        .skip(1)
        .map(|part| {
            part.split_once("data-layout=\"")
                .unwrap()
                .1
                .split('"')
                .next()
                .unwrap()
        })
        .collect::<Vec<_>>();

    assert_eq!(
        layouts,
        ["compact", "compact", "detailed", "grouped", "detailed"]
    );
    assert!(svg.contains(r#"data-module="publications" data-layout="compact""#));
    assert_eq!(svg.matches("data-member=").count(), 6);
}

#[test]
fn fractional_canvas_scale_rounds_after_combining_sections() {
    // Arrange
    let mut sections = [
        section(SectionMode::Compact, vec![member("first")], 1),
        section(SectionMode::Detailed, vec![member("second")], 1),
    ];
    sections[1].id = "extra".into();

    // Act
    let height = section_height(&sections, 1215);

    // Assert
    assert_eq!(height, 241);
}

#[test]
fn label_markup_and_unsafe_links_cannot_escape_their_card() {
    // Arrange
    let mut row = member("@example/core");
    row.label = r#"Tools"><script>alert(1)</script>"#.into();
    row.group = r#"Data & "CI""#.into();
    row.url = Some("javascript:alert(1)".into());
    let state = profile(vec![section(SectionMode::Grouped, vec![row], 1)]);

    // Act
    let svg = render_svg(&state, Theme::Light, false);

    // Assert
    let panel = distribution(&svg);
    assert!(!panel.contains("<script"));
    assert!(!panel.contains("<a "));
    assert!(!panel.contains("javascript:"));
    assert!(panel.contains(r#"tabindex="0""#));
    assert!(panel.contains("Tools&quot;&gt;&lt;script&gt;"));
    assert!(panel.contains(r#"data-group="Data &amp; &quot;CI&quot;""#));
}

#[test]
fn github_release_subtotals_count_different_tags_but_not_selector_aliases() {
    // Arrange
    let mut latest = member("example/demo");
    latest.url = Some("https://github.com/example/demo/releases/tag/1.4.0".into());
    let mut alias = latest.clone();
    alias.selector = "1.4.0".into();
    let mut older = latest.clone();
    older.selector = "1.3.0".into();
    older.version = "1.3.0".into();
    older.url = Some("https://github.com/example/demo/releases/tag/1.3.0".into());
    let mut releases = section(SectionMode::Grouped, vec![latest, alias, older], 2);
    releases.provider = Provider::GitHubReleases;
    let state = profile(vec![releases]);

    // Act
    let svg = render_svg(&state, Theme::Light, false);

    // Assert
    let panel = distribution(&svg);
    assert!(panel.contains(">GITHUB RELEASES / 2 RELEASES<"));
    assert!(panel.contains(">Base / 2<"));
    assert_eq!(panel.matches("data-member=").count(), 3);
}
