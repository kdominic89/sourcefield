//! Standalone timing for the same finite motion presets supported by the browser runtime.

use std::collections::BTreeSet;

use sourcefield_core::{LayerMotion, PublicationLayout};

use super::*;

/// A shared catalog can include hidden definitions. Only active references affect CSS.
fn selected(state: &ProfileState) -> impl Iterator<Item = &IconDefinition> {
    let layout = state.presentation.publication_layout;

    state
        .nodes
        .iter()
        .filter(|node| node.show_in_readme)
        .flat_map(move |node| {
            let family = node.family_info.as_deref();
            let badges = family
                .filter(|_| layout == PublicationLayout::Compact)
                .into_iter()
                .flat_map(|info| &info.badges)
                .filter_map(|badge| badge.icon.as_deref());
            let members = family
                .filter(|_| layout == PublicationLayout::Detailed)
                .into_iter()
                .flat_map(|info| info.package_icons.values().map(String::as_str));

            node.icon
                .as_deref()
                .into_iter()
                .chain(badges)
                .chain(members)
        })
        .filter_map(|id| resolve_icon(&state.icons, id))
}

/// Detect individual signal dots in selected insets and full layers.
pub(crate) fn has_signals(state: &ProfileState) -> bool {
    selected(state).any(|icon| {
        icon.elements
            .iter()
            .chain(icon.layers.iter().flat_map(|layer| &layer.elements))
            .any(|element| element.motion.is_some())
    })
}

/// Keep authored signal timing identical in standalone SVG and the browser stylesheet.
pub(crate) fn motion_styles(output: &mut String) {
    output.push_str(concat!(
        "<style>.icon-signal{animation:icon-signal 5.4s ease-in-out infinite}",
        ".icon-signal-phase-1{animation-delay:-1.8s}",
        ".icon-signal-phase-2{animation-delay:-3.6s}",
        "@keyframes icon-signal{0%,100%{opacity:.35}45%{opacity:1}}",
        "@media(prefers-reduced-motion:reduce){.icon-signal{animation:none!important}}",
        "</style>"
    ));
}

/// Emit timing selectors once per distinct value, including when a catalog icon is reused.
/// The browser removes these styles and applies the same numbers through the animation API.
pub(crate) fn layer_motion_styles(output: &mut String, state: &ProfileState) {
    let mut durations = BTreeSet::new();
    let mut delays = BTreeSet::new();

    for timing in selected(state)
        .flat_map(|icon| &icon.layers)
        .filter_map(|layer| layer.motion)
    {
        durations.insert(timing.seconds.to_bits());
        delays.insert(timing.delay.to_bits());
    }

    if durations.is_empty() {
        return;
    }

    output.push_str(concat!(
        "<style>",
        ".icon-orbit{animation-name:icon-orbit;transform-origin:0 0}",
        ".icon-orbit.reverse{animation-direction:reverse}",
        ".icon-signal-wave{animation-name:icon-signal-wave}",
        ".icon-pulse{animation-name:icon-pulse}",
        ".icon-spark{animation-name:icon-spark}",
        ".icon-weight{animation-name:icon-weight}",
        ".icon-drift{animation-name:icon-drift}",
        "[data-icon-seconds]{animation-iteration-count:infinite;",
        "animation-timing-function:ease-in-out}",
        ".icon-orbit,.icon-drift{animation-timing-function:linear}",
        "@keyframes icon-orbit{to{transform:rotate(360deg)}}",
        "@keyframes icon-signal-wave{0%,100%{opacity:.18}45%{opacity:1}}",
        "@keyframes icon-pulse{0%,100%{opacity:.25}50%{opacity:.85}}",
        "@keyframes icon-spark{0%,100%{opacity:.36}45%{opacity:1}}",
        "@keyframes icon-weight{0%,100%{stroke-width:1.3}45%{stroke-width:2.6}}",
        "@keyframes icon-drift{to{stroke-dashoffset:-96.8}}",
        "@media(prefers-reduced-motion:reduce){[data-icon-seconds]{animation:none!important}}"
    ));

    for bits in durations {
        let value = f32::from_bits(bits);
        let _ = write!(
            output,
            "[data-icon-seconds=\"{value}\"]{{animation-duration:{value}s}}"
        );
    }

    for bits in delays {
        let value = f32::from_bits(bits);
        let _ = write!(
            output,
            "[data-icon-delay=\"{value}\"]{{animation-delay:{value}s}}"
        );
    }

    output.push_str("</style>");
}

/// Finite enum dispatch keeps arbitrary class names and styles outside the icon contract.
pub(super) fn attributes(output: &mut String, timing: LayerMotion) {
    let class = match timing.kind {
        LayerEffect::Orbit if timing.reverse => "icon-orbit reverse",
        LayerEffect::Orbit => "icon-orbit",
        LayerEffect::Signal => "icon-signal-wave",
        LayerEffect::Pulse => "icon-pulse",
        LayerEffect::Spark => "icon-spark",
        LayerEffect::Drift => "icon-drift",
        LayerEffect::Weight => {
            output.push_str(" stroke-width=\"1.3\"");
            "icon-weight"
        }
    };

    let _ = write!(
        output,
        " class=\"{class}\" data-icon-seconds=\"{}\" data-icon-delay=\"{}\"",
        timing.seconds, timing.delay
    );
}
