//! Streaming SVG emission for shared, validated icon definitions.

use std::fmt::{self, Write as _};

use sourcefield_core::{
    IconColor, IconDefinition, IconElement, IconGeometry, IconGradient, IconLineCap, IconLineJoin,
    IconMotion, IconPaint, IconPathCommand, LayerEffect, Node, ProfileState, resolve_icon,
};

use super::{Palette, Theme, node_color, xml};

mod motion;

pub(super) use motion::{has_signals, layer_motion_styles, motion_styles};

#[cfg(test)]
mod tests;

/// Resolve an explicit identity accent in preference to the project's historical visual role.
pub(super) fn accent<'a>(node: &Node, icon: &'a IconDefinition, palette: Palette) -> &'a str {
    icon.accent.as_ref().map_or_else(
        || node_color(node, palette),
        |color| themed(color, palette.theme),
    )
}

/// Resolve both shape and gradient colors with the same explicit theme.
/// Resolve the same validated theme pair for icon paints and publication labels.
pub(super) fn themed(color: &IconColor, theme: Theme) -> &str {
    match theme {
        Theme::Dark => color.dark.as_str(),
        Theme::Light => color.light.as_str(),
    }
}

/// Render both complete decorations and insets using their node's unique identity.
pub(super) fn render(
    output: &mut String,
    node: &Node,
    definition: &IconDefinition,
    radius: f32,
    palette: Palette,
    motion: bool,
) {
    let key = node.icon.as_deref().unwrap_or_default();

    render_instance(
        output,
        node,
        &node.id,
        (key, definition),
        radius,
        palette,
        motion,
    );
}

/// Qualify every resource by occurrence because one icon can also decorate several package rows.
pub(super) fn render_instance(
    output: &mut String,
    node: &Node,
    instance_id: &str,
    (key, definition): (&str, &IconDefinition),
    radius: f32,
    palette: Palette,
    motion: bool,
) {
    let context = PaintContext {
        id: ClipId(instance_id),
        accent: accent(node, definition, palette),
        palette,
        motion,
    };

    let id = context.id;
    let scale = radius / definition.radius;
    let (clip, scale, marker) = if definition.is_full() {
        // Keep hollow artwork tappable without making a translucent halo intercept nearby links.
        let _ = write!(
            output,
            "<circle r=\"{radius}\" fill=\"transparent\" pointer-events=\"all\"/>"
        );

        // Halos and orbit markers deliberately extend past the connector's visible radius.
        (
            radius * 2.0,
            scale,
            " data-full-icon=\"true\" pointer-events=\"none\"",
        )
    } else {
        (radius, scale.min(1.0), "")
    };

    let _ = write!(
        output,
        "<defs><clipPath id=\"{id}\"><circle r=\"{clip}\"/></clipPath>"
    );

    for (index, gradient) in definition.gradients.iter().enumerate() {
        emit_gradient(output, gradient, id, index, palette.theme);
    }

    let _ = write!(
        output,
        "</defs><g clip-path=\"url(#{id})\"><g data-icon=\"{}\"{marker} \
         transform=\"scale({scale})\">",
        xml(key)
    );

    for (index, layer) in definition.layers.iter().enumerate() {
        let _ = write!(
            output,
            "<g data-icon-layer=\"{index}\" opacity=\"{}\"",
            layer.opacity
        );

        let timing = layer.motion.filter(|_| motion);
        if let Some(timing) = timing {
            motion::attributes(output, timing);
        }

        output.push('>');
        let weight = timing.is_some_and(|timing| timing.kind == LayerEffect::Weight);
        context.elements(output, &layer.elements, weight);
        output.push_str("</g>");
    }

    context.elements(output, &definition.elements, false);
    output.push_str("</g></g>");
}

/// Use one normalized color table for the dark, light and motionless SVGs.
fn emit_gradient(
    output: &mut String,
    gradient: &IconGradient,
    id: ClipId<'_>,
    index: usize,
    theme: Theme,
) {
    let tag = match gradient {
        IconGradient::Linear {
            start: [x1, y1],
            end: [x2, y2],
            ..
        } => {
            let _ = write!(
                output,
                "<linearGradient x1=\"{x1}\" y1=\"{y1}\" x2=\"{x2}\" y2=\"{y2}\""
            );

            "linearGradient"
        }
        IconGradient::Radial { .. } => {
            output.push_str("<radialGradient");
            "radialGradient"
        }
    };

    let _ = write!(output, " id=\"{id}-paint-{index}\">");
    for stop in gradient.stops() {
        let _ = write!(
            output,
            "<stop offset=\"{}\" stop-color=\"{}\" stop-opacity=\"{}\"/>",
            stop.offset,
            themed(&stop.color, theme),
            stop.opacity
        );
    }

    let _ = write!(output, "</{tag}>");
}

/// Encode every byte rather than interpolate authored IDs into a resource URL.
#[derive(Clone, Copy)]
struct ClipId<'a>(&'a str);

impl fmt::Display for ClipId<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("icon-clip-")?;

        for byte in self.0.bytes() {
            write!(formatter, "{byte:02x}")?;
        }

        Ok(())
    }
}

/// Stream geometry directly into the final buffer without allocating intermediate path strings.
fn geometry(output: &mut String, shape: &IconGeometry) {
    match shape {
        IconGeometry::Path { commands } => {
            output.push_str("<path d=\"");

            for command in commands {
                path_command(output, command);
            }

            output.push('"');
        }
        IconGeometry::Circle { center, radius } => {
            let [x, y] = center;
            let _ = write!(output, "<circle cx=\"{x}\" cy=\"{y}\" r=\"{radius}\"");
        }
        IconGeometry::Ellipse { center, radii } => {
            let [x, y] = center;
            let [rx, ry] = radii;
            let _ = write!(
                output,
                "<ellipse cx=\"{x}\" cy=\"{y}\" rx=\"{rx}\" ry=\"{ry}\""
            );
        }
        IconGeometry::Rect {
            origin,
            size,
            corner_radius,
        } => {
            let [x, y] = origin;
            let [width, height] = size;
            let _ = write!(
                output,
                "<rect x=\"{x}\" y=\"{y}\" width=\"{width}\" height=\"{height}\" \
                 rx=\"{corner_radius}\""
            );
        }
    }
}

/// Keep path syntax renderer-owned; typed coordinates are the only authored substitutions.
fn path_command(output: &mut String, command: &IconPathCommand) {
    match command {
        IconPathCommand::Move { to: [x, y] } => {
            let _ = write!(output, "M{x} {y}");
        }
        IconPathCommand::Line { to: [x, y] } => {
            let _ = write!(output, "L{x} {y}");
        }
        IconPathCommand::Horizontal { x } => {
            let _ = write!(output, "H{x}");
        }
        IconPathCommand::Vertical { y } => {
            let _ = write!(output, "V{y}");
        }
        IconPathCommand::Quadratic {
            control: [cx, cy],
            to: [x, y],
        } => {
            let _ = write!(output, "Q{cx} {cy} {x} {y}");
        }
        IconPathCommand::Cubic {
            control1: [cx1, cy1],
            control2: [cx2, cy2],
            to: [x, y],
        } => {
            let _ = write!(output, "C{cx1} {cy1} {cx2} {cy2} {x} {y}");
        }
        IconPathCommand::Arc {
            radii: [rx, ry],
            rotation,
            large_arc,
            sweep,
            to: [x, y],
        } => {
            let _ = write!(
                output,
                "A{rx} {ry} {rotation} {} {} {x} {y}",
                u8::from(*large_arc),
                u8::from(*sweep)
            );
        }
        IconPathCommand::Close {} => output.push('Z'),
    }
}

/// Shared state borrowed for a single icon occurrence, including all of its layers.
struct PaintContext<'a> {
    id: ClipId<'a>,
    palette: Palette,
    accent: &'a str,
    motion: bool,
}

impl PaintContext<'_> {
    /// Stream every element directly into the SVG buffer.
    fn elements(&self, output: &mut String, elements: &[IconElement], weight: bool) {
        for element in elements {
            geometry(output, &element.geometry);
            output.push_str(" fill=\"");
            self.paint(output, &element.fill);
            output.push_str("\" stroke=\"");
            self.paint(output, &element.stroke);
            output.push('"');
            style(output, element, weight);

            if self.motion
                && let Some(IconMotion::Signal { phase }) = element.motion
            {
                let _ = write!(output, " class=\"icon-signal icon-signal-phase-{phase}\"");
            }

            output.push_str("/>");
        }
    }

    /// Keep resource references local. Only validated hex tokens and theme literals reach CSS.
    fn paint(&self, output: &mut String, paint: &IconPaint) {
        let color = match paint {
            IconPaint::None => "none",
            IconPaint::Accent => self.accent,
            IconPaint::Surface => self.palette.surface,
            IconPaint::Recess => self.palette.recess,
            IconPaint::Mint => self.palette.mint,
            IconPaint::Purple => self.palette.purple,
            IconPaint::Amber => self.palette.amber,
            IconPaint::Blue => self.palette.blue,
            IconPaint::Theme(color) => themed(color, self.palette.theme),
            IconPaint::Gradient { gradient } => {
                let _ = write!(output, "url(#{}-paint-{gradient})", self.id);
                return;
            }
        };

        output.push_str(color);
    }
}

/// Emit only non-default optional properties to preserve the legacy SVG byte contract.
fn style(output: &mut String, element: &IconElement, weight: bool) {
    let width = element.stroke_width;
    let opacity = element.opacity;
    let cap = match element.line_cap {
        IconLineCap::Butt => "butt",
        IconLineCap::Round => "round",
        IconLineCap::Square => "square",
    };
    let join = match element.line_join {
        IconLineJoin::Miter => "miter",
        IconLineJoin::Round => "round",
        IconLineJoin::Bevel => "bevel",
    };

    // The animated group owns the stroke width, so its children must inherit that property.
    if !weight {
        let _ = write!(output, " stroke-width=\"{width}\"");
    }

    let _ = write!(
        output,
        " opacity=\"{opacity}\" stroke-linecap=\"{cap}\" stroke-linejoin=\"{join}\""
    );

    if let Some((first, rest)) = element.dash.split_first() {
        let _ = write!(output, " stroke-dasharray=\"{first}");
        for length in rest {
            let _ = write!(output, " {length}");
        }

        output.push('"');
    }

    if element.glow {
        output.push_str(" filter=\"url(#glow)\"");
    }

    if element.fill_opacity != 1.0 {
        let _ = write!(output, " fill-opacity=\"{}\"", element.fill_opacity);
    }

    if element.stroke_opacity != 1.0 {
        let _ = write!(output, " stroke-opacity=\"{}\"", element.stroke_opacity);
    }
}
