use super::*;

const ROOT: &str =
    r##"xmlns="http://www.w3.org/2000/svg" viewBox="-20 -20 40 40" data-radius="16""##;

/// Wrap content in a valid root, so each test shows only what it is about.
fn icon(content: &str) -> Result<IconDefinition, ValidationError> {
    read_svg_icon(&format!("<svg {ROOT}>{content}</svg>"))
}

/// Read one shape, mostly to compare its attributes.
fn shape(markup: &str) -> Result<IconElement, ValidationError> {
    icon(markup).map(|mut icon| icon.elements.remove(0))
}

/// Read the commands of one path.
fn commands(data: &str) -> Result<Vec<IconPathCommand>, ValidationError> {
    path::read(data)
}

#[test]
fn groups_become_layers_with_motion_and_inherited_styles() {
    let text = r##"<?xml version="1.0" encoding="UTF-8"?>
<!-- A beacon -->
<svg xmlns="http://www.w3.org/2000/svg" viewBox="-85 -85 170 170" data-radius="68"
    color="#4DE7C2" data-light-color="#087d69" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round">
  <defs>
    <linearGradient id="shine" y2="1"><stop offset="0" stop-color="#ffffff" data-light-stop-color="#000000"/>
      <stop offset="1" stop-color="#112233" stop-opacity=".5"/></linearGradient>
    <radialGradient id="core"><stop offset="0" stop-color="#ffffff"/><stop offset="1" stop-color="#000000"/></radialGradient>
  </defs>
  <g data-motion="orbit 39 -2 reverse" opacity="0.65" fill="none" stroke="currentColor">
    <circle r="68" stroke-dasharray="1, 3.84"/>
    <rect x="-4" y="-5" width="8" height="10" rx="2" fill="url(#core)" stroke="none" stroke-linejoin="bevel"/>
  </g>
  <g>
    <ellipse cx="1" cy="2" rx="3" ry="4" fill="url(#shine)" data-glow="true" data-signal="2"/>
  </g>
</svg>
"##;

    let icon = read_svg_icon(text).unwrap();
    let expected: IconDefinition = serde_json::from_value(serde_json::json!({
        "radius": 68, "accent": {"dark": "#4DE7C2", "light": "#087d69"},
        "gradients": [
            {"kind": "linear", "start": [0, 0], "end": [1, 1], "stops": [
                {"offset": 0, "color": {"dark": "#ffffff", "light": "#000000"}},
                {"offset": 1, "color": {"dark": "#112233", "light": "#112233"}, "opacity": 0.5}]},
            {"kind": "radial", "stops": [
                {"offset": 0, "color": {"dark": "#ffffff", "light": "#ffffff"}},
                {"offset": 1, "color": {"dark": "#000000", "light": "#000000"}}]}],
        "layers": [
            {"motion": {"kind": "orbit", "seconds": 39, "delay": -2, "reverse": true}, "opacity": 0.65, "elements": [
                {"geometry": {"shape": "circle", "center": [0, 0], "radius": 68}, "dash": [1, 3.84]},
                {"geometry": {"shape": "rect", "origin": [-4, -5], "size": [8, 10], "corner_radius": 2},
                    "fill": {"gradient": 1}, "stroke": "none", "line_join": "bevel"}]},
            {"elements": [{"geometry": {"shape": "ellipse", "center": [1, 2], "radii": [3, 4]},
                "fill": {"gradient": 0}, "stroke": "none", "glow": true, "motion": {"kind": "signal", "phase": 2}}]}]
    }))
    .unwrap();

    assert_eq!(icon, expected);
}

#[test]
fn shapes_without_groups_become_inset_artwork() {
    let icon = icon(r#"<circle r="4" fill="none"/><path d="M0 0H3" fill="none"/>"#).unwrap();

    assert_eq!((icon.elements.len(), icon.is_full()), (2, false));
}

#[test]
fn missing_styles_mean_what_svg_defines() {
    let element = shape(r#"<circle r="4" fill="none" stroke="currentColor"/>"#).unwrap();

    assert_eq!(element.stroke_width, 1.0);
    assert_eq!(element.line_cap, IconLineCap::Butt);
    assert_eq!(element.line_join, IconLineJoin::Miter);
    assert_eq!(
        shape(r#"<circle r="4" fill="none"/>"#).unwrap().stroke,
        IconPaint::None
    );
}

#[test]
fn theme_colors_keep_a_visible_color_for_other_viewers() {
    let element = shape(
        r##"<circle r="4" fill="#0a0f1a" data-theme-fill="recess" stroke="#4de7c2" data-theme-stroke="mint"/>"##,
    )
    .unwrap();

    assert_eq!(
        (element.fill, element.stroke),
        (IconPaint::Recess, IconPaint::Mint)
    );
    assert!(shape(r#"<circle r="4" data-theme-fill="mint"/>"#).is_err());
    assert!(shape(r##"<circle r="4" fill="#4de7c2" data-theme-fill="pink"/>"##).is_err());
}

#[test]
fn paths_accept_compact_numbers_and_repeated_coordinates() {
    let compact = commands("M-1-2 3,4L.5.5-1e1,2H3 4V-1Q0 0 1 1C0 0 1 1 2 2A5 5 0 011 2Z").unwrap();
    let line = |to| IconPathCommand::Line { to };

    assert_eq!(
        compact[..4],
        [
            IconPathCommand::Move { to: [-1.0, -2.0] },
            line([3.0, 4.0]),
            line([0.5, 0.5]),
            line([-10.0, 2.0])
        ]
    );
    assert_eq!(
        compact[compact.len() - 2],
        IconPathCommand::Arc {
            radii: [5.0, 5.0],
            rotation: 0.0,
            large_arc: false,
            sweep: true,
            to: [1.0, 2.0]
        }
    );
    assert_eq!(compact.len(), 11);
}

#[test]
fn paths_reject_everything_they_cannot_express() {
    for data in [
        "m0 0l1 1",
        "M0 0S1 1 2 2",
        "M0 0T1 1",
        "0 0",
        "M0",
        "M0 0L1",
        "M0 0L1 x",
        "M0 0A1 1 0 2 0 1 1",
        "M0 0L1 1Z2 2",
        "M0 0L1e99 1",
        "M0 0L\u{e9} 1",
    ] {
        assert!(commands(data).is_err(), "{data}");
    }
}

#[test]
fn unsupported_parts_are_rejected() {
    let cases = [
        r#"<script>alert(1)</script>"#,
        r#"<style>circle{fill:red}</style>"#,
        r#"<image href="https://invalid.test/a.png"/>"#,
        r##"<use href="#a"/>"##,
        r#"<text>Label</text>"#,
        r#"<foreignObject/>"#,
        r#"<a href="https://invalid.test"><circle r="4" fill="none"/></a>"#,
        r#"<circle r="4" fill="none" onload="alert(1)"/>"#,
        r#"<circle r="4" fill="none" style="fill:red"/>"#,
        r#"<circle r="4" fill="none" class="a"/>"#,
        r#"<circle r="4" fill="none" transform="scale(2)"/>"#,
        r#"<circle r="4" fill="url(https://invalid.test/a.svg#b)"/>"#,
        r#"<circle r="4" fill="url(#missing)"/>"#,
        r#"<circle r="4" fill="red"/>"#,
        r##"<circle r="4" fill="#abc"/>"##,
        r#"<circle r="4"/>"#,
        r#"<circle r="4px" fill="none"/>"#,
        r#"<circle r="inf" fill="none"/>"#,
        r#"<circle r="&#52;" fill="none"/>"#,
        r#"<circle r="4" r="5" fill="none"/>"#,
        r#"<circle r="400" fill="none"/>"#,
        r#"<circle r="4" fill="none">text</circle>"#,
        r#"<circle r="4" fill="none"><circle r="4" fill="none"/></circle>"#,
        r#"<g><g><circle r="4" fill="none"/></g></g>"#,
        r#"<g/>"#,
        r#"<g data-motion="spin 4"><circle r="4" fill="none"/></g>"#,
        r#"<g data-motion="orbit"><circle r="4" fill="none"/></g>"#,
        r#"<g data-motion="orbit 4 0 reverse fast"><circle r="4" fill="none"/></g>"#,
        r#"<g><circle r="4" fill="none"/></g><circle r="4" fill="none"/>"#,
        r#"<circle r="4" fill="none"/><g><circle r="4" fill="none"/></g>"#,
        r#"<circle r="4" fill="none"/><defs/>&amp;"#,
        r#"<![CDATA[text]]>"#,
        r#"<?php echo 1 ?>"#,
        "",
    ];

    for content in cases {
        assert!(icon(content).is_err(), "{content}");
    }
}

#[test]
fn documents_need_one_complete_root() {
    let circle = r#"<circle r="4" fill="none"/>"#;
    let cases = [
        String::new(),
        format!("<svg {ROOT}>{circle}"),
        format!("<svg {ROOT}>{circle}</svg><svg {ROOT}>{circle}</svg>"),
        format!("<!DOCTYPE svg [<!ENTITY a \"b\">]><svg {ROOT}>{circle}</svg>"),
        format!("<svg {}>{circle}</svg>", ROOT.replace("2000", "1999")),
        format!(
            "<svg {}>{circle}</svg>",
            ROOT.replace("-20 -20 40 40", "0 0 40 40")
        ),
        format!(
            "<svg {}>{circle}</svg>",
            ROOT.replace("-20 -20 40 40", "-20 -20 40 50")
        ),
        format!(
            "<svg {}>{circle}</svg>",
            ROOT.replace("data-radius=\"16\"", "")
        ),
        format!(
            "<svg {ROOT}>{circle}{}</svg>",
            " ".repeat(MAX_SVG_ICON_BYTES)
        ),
    ];

    for text in cases {
        assert!(
            read_svg_icon(&text).is_err(),
            "{}",
            &text[..text.len().min(120)]
        );
    }
}

#[test]
fn errors_name_the_line_and_the_problem() {
    let error = icon(
        "\n<circle r=\"4\" fill=\"none\"/>\n\n<circle r=\"4\"\n fill=\"none\" onclick=\"secret\"/>",
    )
    .unwrap_err()
    .to_string();

    assert!(error.contains("line 4"), "{error}");
    assert!(
        error.contains("onclick") && !error.contains("secret"),
        "{error}"
    );
}

/// Stack still and moving groups, each with one circle.
fn layered(groups: &[&str]) -> IconDefinition {
    let groups: String = groups
        .iter()
        .enumerate()
        .map(|(index, attributes)| {
            format!(
                r#"<g {attributes}><circle r="{}" fill="none"/></g>"#,
                index + 1
            )
        })
        .collect();

    icon(&groups).unwrap()
}

#[test]
fn package_icons_join_the_rings_and_add_the_badge() {
    let project = layered(&[
        "",
        r#"data-motion="orbit 39""#,
        r#"data-motion="orbit 66 0 reverse""#,
        "",
    ]);
    let badge = layered(&[""]);

    let first = compose_package_icon(&project, 0, None).unwrap();
    let second = compose_package_icon(&project, 1, Some(&badge)).unwrap();

    let ring = first.layers[1].motion.unwrap();
    assert_eq!((ring.seconds, ring.reverse), (46.0, false));
    assert!(second.layers[1].motion.unwrap().reverse);
    let sizes = |icon: &IconDefinition| -> Vec<usize> {
        icon.layers
            .iter()
            .map(|layer| layer.elements.len())
            .collect()
    };
    assert_eq!(sizes(&first), [1, 2, 1]);
    assert_eq!(sizes(&second), [1, 2, 2]);
    assert_eq!(second.layers[2].elements[1], badge.layers[0].elements[0]);
}

#[test]
fn a_badge_never_moves_with_the_project_artwork() {
    let project = layered(&["", r#"data-motion="pulse 4""#]);

    let package = compose_package_icon(&project, 0, Some(&layered(&[""]))).unwrap();

    assert_eq!(package.layers.len(), 3);
    assert_eq!(package.layers[1], project.layers[1]);
    assert_eq!(package.layers[2].motion, None);
}

#[test]
fn badges_that_would_change_are_rejected() {
    let project = layered(&[""]);
    let inset = icon(r#"<circle r="4" fill="none"/>"#).unwrap();
    let mut larger = project.clone();
    larger.radius = 17.0;

    assert!(compose_package_icon(&inset, 0, Some(&project)).is_err());
    for badge in [
        inset,
        larger,
        layered(&["", ""]),
        layered(&[r#"opacity="0.5""#]),
    ] {
        assert!(compose_package_icon(&project, 0, Some(&badge)).is_err());
    }
}

#[test]
fn written_icons_read_back_unchanged() {
    // Arrange
    let stops = serde_json::json!([
        {"offset": 0, "color": {"dark": "#ffffff", "light": "#000000"}},
        {"offset": 1, "color": {"dark": "#112233", "light": "#112233"}, "opacity": 0.5}]);
    let paints = [
        "none", "accent", "surface", "recess", "mint", "purple", "amber", "blue",
    ];
    let mut elements: Vec<_> = paints
        .iter()
        .map(|paint| {
            serde_json::json!({"geometry": {"shape": "circle", "center": [1, -2.5], "radius": 4},
                "fill": paint, "stroke": paint})
        })
        .collect();
    elements.push(serde_json::json!({
        "geometry": {"shape": "path", "commands": [
            {"command": "move", "to": [0, -2.25]}, {"command": "line", "to": [3, 4]},
            {"command": "horizontal", "x": -5}, {"command": "vertical", "y": 6},
            {"command": "quadratic", "control": [1, 2], "to": [3, 4]},
            {"command": "cubic", "control1": [1, 2], "control2": [3, 4], "to": [5, 6]},
            {"command": "arc", "radii": [3, 4], "rotation": 30, "large_arc": true, "sweep": false, "to": [1, 1]},
            {"command": "close"}]},
        "fill": {"gradient": 0}, "stroke": {"gradient": 1}, "stroke_width": 0.5, "opacity": 0.25,
        "dash": [1, 3.84], "glow": true, "fill_opacity": 0.1, "stroke_opacity": 0.2,
        "line_cap": "square", "line_join": "bevel", "motion": {"kind": "signal", "phase": 2}}));
    elements.push(serde_json::json!({
        "geometry": {"shape": "rect", "origin": [-4, 0], "size": [8, 10], "corner_radius": 2},
        "fill": {"dark": "#123456", "light": "#654321"}, "line_cap": "butt", "line_join": "miter"}));
    elements.push(serde_json::json!({
        "geometry": {"shape": "ellipse", "center": [0, 0], "radii": [3, 4]}}));

    let gradients = serde_json::json!([
        {"kind": "linear", "start": [0, 0.5], "end": [0, 1], "stops": stops},
        {"kind": "radial", "stops": stops}]);
    let inset = serde_json::json!({
        "radius": 28, "accent": {"dark": "#4DE7C2", "light": "#087d69"},
        "gradients": gradients, "elements": elements});
    let full = serde_json::json!({
        "radius": 68, "gradients": gradients, "layers": [
            {"motion": {"kind": "orbit", "seconds": 39, "delay": -2, "reverse": true},
                "opacity": 0.65, "elements": elements},
            {"motion": {"kind": "orbit", "seconds": 2.5, "delay": 0, "reverse": true},
                "elements": elements},
            {"elements": elements}]});

    for value in [inset, full] {
        let icon: IconDefinition = serde_json::from_value(value).unwrap();

        // Act
        let text = write_svg_icon(&icon).unwrap();

        // Assert
        assert_eq!(read_svg_icon(&text).unwrap(), icon, "{text}");
        assert!(text.is_ascii());
    }
}

#[test]
fn artwork_outside_the_limits_is_not_written() {
    let mut icon = icon(r#"<circle r="4" fill="none"/>"#).unwrap();
    icon.radius = 0.0;

    assert!(write_svg_icon(&icon).is_err());
}
