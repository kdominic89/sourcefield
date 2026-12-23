//! Test complete motifs through the same SVG entry point as standalone project artwork.

use serde_json::json;
use sourcefield_core::{NodeKind, PublicationLayout};

use super::*;
use crate::{render_svg, tests::fixture};

fn layered() -> IconDefinition {
    serde_json::from_value(json!({
        "radius": 32, "accent": {"dark": "#f0bee1", "light": "#161a42"},
        "gradients": [{"kind":"radial", "stops":[
            {"offset":0, "color":{"dark":"#ddffaa","light":"#11adda"}},
            {"offset":1, "color":{"dark":"#123456","light":"#445566"}, "opacity":0}
        ]}],
        "layers": [
            {
                "motion": {"kind":"orbit", "seconds":48, "reverse":true},
                "elements": [{
                    "geometry": {"shape":"circle", "radius":32, "center":[0,0]},
                    "stroke":{"gradient":0}, "dash":[2,10], "glow":true,
                    "stroke_opacity":0.5
                }]
            },
            {
                "motion": {"kind":"signal", "seconds":3.6, "delay":-0.65},
                "elements": [{
                    "geometry":{"shape":"circle", "center":[0,-32], "radius":4},
                    "fill":"accent", "fill_opacity":0.8
                }]
            }
        ]
    }))
    .unwrap()
}

/// Reuse the same artwork at two different radii so duplicate local resources would be visible.
fn profile() -> ProfileState {
    let (_, mut state) = fixture();
    state.icons.insert("beacon".into(), layered());

    for (node, radius) in state
        .nodes
        .iter_mut()
        .filter(|node| node.kind == NodeKind::Project)
        .zip([16.0, 64.0])
    {
        node.icon = Some("beacon".into());
        node.radius = radius;
    }

    state
}

#[test]
fn full_artwork_has_distinct_gradient_and_clip_ids_at_both_scales() {
    // Arrange
    let state = profile();

    // Act
    let svg = render_svg(&state, Theme::Dark, false);

    // Assert
    assert_eq!(svg.matches("data-full-icon=\"true\"").count(), 2);
    assert!(svg.contains("pointer-events=\"none\" transform=\"scale(0.5)\""));
    assert!(svg.contains("pointer-events=\"none\" transform=\"scale(2)\""));
    assert!(svg.contains("r=\"16\" fill=\"transparent\" pointer-events=\"all\""));
    assert!(svg.contains("stroke-dasharray=\"2 10\" filter=\"url(#glow)\""));
    assert!(svg.contains("fill-opacity=\"0.8\""));
    assert!(svg.contains("stroke-opacity=\"0.5\""));
    assert!(svg.contains("stop-color=\"#ddffaa\""));
    assert!(svg.contains("fill=\"#f0bee1\" stroke=\"#f0bee1\""));

    for suffix in ["30", "31"] {
        let id = format!("icon-clip-70726f6a6563743a746f6f6c2d{suffix}-paint-0");

        assert_eq!(svg.matches(&format!("id=\"{id}\"")).count(), 1);
        assert_eq!(svg.matches(&format!("stroke=\"url(#{id})\"")).count(), 1);
    }
}

#[test]
fn static_artwork_preserves_light_paint_and_omits_motion() {
    // Arrange
    let state = profile();

    // Act
    let svg = render_svg(&state, Theme::Light, false);

    // Assert
    assert!(svg.contains("stop-color=\"#11adda\""));
    assert!(svg.contains("fill=\"#161a42\" stroke=\"#161a42\""));
    assert!(!svg.contains("#f0bee1"));
    assert!(!svg.contains("icon-orbit"));
    assert!(!svg.contains("data-icon-seconds"));
    assert!(!svg.contains("data-icon-delay"));
}

#[test]
fn layered_timing_uses_shared_rules_and_independent_signal_phase() {
    // Arrange
    let state = profile();

    // Act
    let svg = render_svg(&state, Theme::Dark, true);

    // Assert
    assert_eq!(svg.matches("class=\"icon-orbit reverse\"").count(), 2);
    assert_eq!(
        svg.matches("data-icon-seconds=\"48\" data-icon-delay=\"0\"")
            .count(),
        2
    );
    assert_eq!(
        svg.matches("data-icon-seconds=\"3.6\" data-icon-delay=\"-0.65\"")
            .count(),
        2
    );
    assert_eq!(svg.matches("animation-duration:48s").count(), 1);
    assert_eq!(
        svg.matches(r#"[data-icon-delay="-0.65"]{animation-delay:-0.65s}"#)
            .count(),
        1
    );
    assert!(svg.contains("prefers-reduced-motion:reduce){[data-icon-seconds]"));
    assert!(!svg.contains(" style="));
}

#[test]
fn family_metadata_activates_only_the_selected_projection() {
    // Arrange
    let (_, mut state) = fixture();
    state.icons.insert("beacon".into(), layered());
    state.presentation.publication_layout = PublicationLayout::Compact;
    let group = state
        .nodes
        .iter_mut()
        .find(|node| node.kind == NodeKind::Publication)
        .unwrap();

    group.family_info = Some(
        serde_json::from_value(json!({
            "badges": [{"label":"Core","icon":"beacon"}],
            "package_icons": {"Example.Family0":"builtin:sourcefield"}
        }))
        .unwrap(),
    );

    // Act
    let mut css = String::new();
    layer_motion_styles(&mut css, &state);
    let inactive = has_signals(&state);

    // Assert
    assert!(css.contains("animation-duration:48s"));
    assert!(!inactive);
}

#[test]
fn all_layer_presets_retain_timing_and_static_weights() {
    // Arrange
    let mut state = profile();
    let icon = state.icons.get_mut("beacon").unwrap();
    let sample = icon.layers[1].clone();
    let effects = [
        LayerEffect::Weight,
        LayerEffect::Pulse,
        LayerEffect::Spark,
        LayerEffect::Drift,
    ];

    for kind in effects {
        let mut layer = sample.clone();
        layer.motion.as_mut().unwrap().kind = kind;
        layer.elements[0].stroke_width = 1.3;
        icon.layers.push(layer);
    }

    // Act
    let animated = render_svg(&state, Theme::Dark, true);
    let still = render_svg(&state, Theme::Dark, false);

    // Assert
    for name in ["weight", "pulse", "spark", "drift"] {
        let class =
            format!("class=\"icon-{name}\" data-icon-seconds=\"3.6\" data-icon-delay=\"-0.65\"");

        assert_eq!(animated.matches(&class).count(), 2);
        assert!(animated.contains(&format!("@keyframes icon-{name}")));
        assert!(!still.contains(&class));
    }

    assert!(animated.contains(r#"stroke-width="1.3" class="icon-weight""#));
    assert!(still.contains(r#"stroke-width="1.3" opacity="1""#));
}
