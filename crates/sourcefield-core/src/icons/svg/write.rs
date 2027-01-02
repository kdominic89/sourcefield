//! Icon definitions as files that [`super::read_svg_icon`] reads back unchanged.

use std::fmt::Write;

use super::*;

/// Write one icon as an SVG file.
///
/// Fails if the file format cannot express the definition exactly.
pub fn write_svg_icon(icon: &IconDefinition) -> Result<String, ValidationError> {
    let text = document(icon);

    if read_svg_icon(&text)? != *icon {
        return Err(invalid("artwork cannot be written as an SVG file"));
    }

    Ok(text)
}

fn document(icon: &IconDefinition) -> String {
    // Leave some room around the ring, like the files that people draw.
    let half = (icon.radius * 1.25).ceil();
    let mut root = Tag::new("svg");
    root.set("xmlns", NAMESPACE);
    root.set(
        "viewBox",
        numbers(&[-half, -half, half * 2.0, half * 2.0], " "),
    );
    root.set("data-radius", icon.radius);

    if let Some(accent) = &icon.accent {
        root.color("color", accent);
    }

    let style = common_style();
    root.style(&style, &Style::default());

    let mut text = root.open(0);

    if !icon.gradients.is_empty() {
        text += "  <defs>\n";

        for (index, item) in icon.gradients.iter().enumerate() {
            text += &gradient(index, item);
        }

        text += "  </defs>\n";
    }

    for element in &icon.elements {
        text += &shape(element, &style).close(1);
    }

    for layer in &icon.layers {
        let mut group = Tag::new("g");

        if let Some(motion) = &layer.motion {
            group.set("data-motion", layer_motion(motion));
        }

        group.number("opacity", layer.opacity, 1.0);
        text += &group.open(1);

        for element in &layer.elements {
            text += &shape(element, &style).close(2);
        }

        text += "  </g>\n";
    }

    text + "</svg>\n"
}

/// Most shapes use the defaults of the typed artwork, so the root states them once.
fn common_style() -> Style {
    let typical = IconElement::new(IconGeometry::Path {
        commands: Vec::new(),
    });

    Style {
        fill: Some(typical.fill),
        stroke: typical.stroke,
        stroke_width: typical.stroke_width,
        fill_opacity: typical.fill_opacity,
        stroke_opacity: typical.stroke_opacity,
        line_cap: typical.line_cap,
        line_join: typical.line_join,
    }
}

fn shape(element: &IconElement, inherited: &Style) -> Tag {
    let mut tag = match &element.geometry {
        IconGeometry::Path { commands } => {
            let mut tag = Tag::new("path");
            tag.set("d", path_data(commands));
            tag
        }
        IconGeometry::Circle { center, radius } => {
            let mut tag = Tag::new("circle");
            tag.number("cx", center[0], 0.0);
            tag.number("cy", center[1], 0.0);
            tag.set("r", radius);
            tag
        }
        IconGeometry::Ellipse { center, radii } => {
            let mut tag = Tag::new("ellipse");
            tag.number("cx", center[0], 0.0);
            tag.number("cy", center[1], 0.0);
            tag.set("rx", radii[0]);
            tag.set("ry", radii[1]);
            tag
        }
        IconGeometry::Rect {
            origin,
            size,
            corner_radius,
        } => {
            let mut tag = Tag::new("rect");
            tag.number("x", origin[0], 0.0);
            tag.number("y", origin[1], 0.0);
            tag.set("width", size[0]);
            tag.set("height", size[1]);
            tag.number("rx", *corner_radius, 0.0);
            tag
        }
    };

    tag.style(
        &Style {
            fill: Some(element.fill),
            stroke: element.stroke,
            stroke_width: element.stroke_width,
            fill_opacity: element.fill_opacity,
            stroke_opacity: element.stroke_opacity,
            line_cap: element.line_cap,
            line_join: element.line_join,
        },
        inherited,
    );
    tag.number("opacity", element.opacity, 1.0);

    if !element.dash.is_empty() {
        tag.set("stroke-dasharray", numbers(&element.dash, " "));
    }

    if element.glow {
        tag.set("data-glow", true);
    }

    if let Some(IconMotion::Signal { phase }) = element.motion {
        tag.set("data-signal", phase);
    }

    tag
}

fn gradient(index: usize, gradient: &IconGradient) -> String {
    let (mut tag, stops) = match gradient {
        IconGradient::Linear { start, end, stops } => {
            let mut tag = Tag::new("linearGradient");
            tag.number("x1", start[0], 0.0);
            tag.number("y1", start[1], 0.0);
            tag.number("x2", end[0], 1.0);
            tag.number("y2", end[1], 0.0);
            (tag, stops)
        }
        IconGradient::Radial { stops } => (Tag::new("radialGradient"), stops),
    };
    let name = tag.name;
    tag.set("id", gradient_id(index));

    let mut text = tag.open(2);

    for stop in stops {
        let mut tag = Tag::new("stop");
        tag.set("offset", stop.offset);
        tag.color("stop-color", &stop.color);
        tag.number("stop-opacity", stop.opacity, 1.0);
        text += &tag.close(3);
    }

    text + &format!("    </{name}>\n")
}

fn gradient_id(index: usize) -> String {
    format!("g{index}")
}

fn layer_motion(motion: &LayerMotion) -> String {
    let kind = match motion.kind {
        LayerEffect::Orbit => "orbit",
        LayerEffect::Signal => "signal",
        LayerEffect::Pulse => "pulse",
        LayerEffect::Spark => "spark",
        LayerEffect::Drift => "drift",
        LayerEffect::Weight => "weight",
    };
    let mut text = format!("{kind} {}", motion.seconds);

    if motion.delay != 0.0 {
        text += &format!(" {}", motion.delay);
    }

    if motion.reverse {
        text += " reverse";
    }

    text
}

fn path_data(commands: &[IconPathCommand]) -> String {
    let mut parts = Vec::with_capacity(commands.len());

    for command in commands {
        parts.push(match command {
            IconPathCommand::Move { to } => format!("M{}", numbers(to, " ")),
            IconPathCommand::Line { to } => format!("L{}", numbers(to, " ")),
            IconPathCommand::Horizontal { x } => format!("H{x}"),
            IconPathCommand::Vertical { y } => format!("V{y}"),
            IconPathCommand::Quadratic { control, to } => {
                format!("Q{} {}", numbers(control, " "), numbers(to, " "))
            }
            IconPathCommand::Cubic {
                control1,
                control2,
                to,
            } => format!(
                "C{} {} {}",
                numbers(control1, " "),
                numbers(control2, " "),
                numbers(to, " ")
            ),
            IconPathCommand::Arc {
                radii,
                rotation,
                large_arc,
                sweep,
                to,
            } => format!(
                "A{} {rotation} {} {} {}",
                numbers(radii, " "),
                u8::from(*large_arc),
                u8::from(*sweep),
                numbers(to, " ")
            ),
            IconPathCommand::Close {} => "Z".to_owned(),
        });
    }

    parts.join(" ")
}

fn numbers(values: &[f32], separator: &str) -> String {
    values
        .iter()
        .map(f32::to_string)
        .collect::<Vec<_>>()
        .join(separator)
}

/// One element with its attributes. Values come from typed artwork and never need escaping.
struct Tag {
    name: &'static str,
    attributes: String,
}

impl Tag {
    fn new(name: &'static str) -> Self {
        Self {
            name,
            attributes: String::new(),
        }
    }

    fn set(&mut self, name: &str, value: impl std::fmt::Display) {
        write!(self.attributes, " {name}=\"{value}\"").expect("a string accepts every write");
    }

    /// Leave out a value that the reader assumes anyway.
    fn number(&mut self, name: &str, value: f32, missing: f32) {
        if value != missing {
            self.set(name, value);
        }
    }

    fn color(&mut self, name: &str, color: &IconColor) {
        self.set(name, color.dark.as_str());

        if color.light != color.dark {
            self.set(&format!("data-light-{name}"), color.light.as_str());
        }
    }

    fn paint(&mut self, name: &str, paint: &IconPaint) {
        // Other viewers show the plain color, which equals the dark theme.
        let (theme, plain) = match paint {
            IconPaint::None => return self.set(name, "none"),
            IconPaint::Accent => return self.set(name, "currentColor"),
            IconPaint::Theme(color) => return self.color(name, color),
            IconPaint::Gradient { gradient } => {
                return self.set(name, format!("url(#{})", gradient_id((*gradient).into())));
            }
            IconPaint::Surface => ("surface", "#0d1425"),
            IconPaint::Recess => ("recess", "#090f1c"),
            IconPaint::Mint => ("mint", "#4de7c2"),
            IconPaint::Purple => ("purple", "#a898ff"),
            IconPaint::Amber => ("amber", "#ffbd7a"),
            IconPaint::Blue => ("blue", "#7acfff"),
        };

        self.set(name, plain);
        self.set(&format!("data-theme-{name}"), theme);
    }

    /// State only what differs from the surrounding element.
    fn style(&mut self, style: &Style, inherited: &Style) {
        if let Some(fill) = &style.fill
            && inherited.fill != Some(*fill)
        {
            self.paint("fill", fill);
        }

        if style.stroke != inherited.stroke {
            self.paint("stroke", &style.stroke);
        }

        self.number("stroke-width", style.stroke_width, inherited.stroke_width);
        self.number("fill-opacity", style.fill_opacity, inherited.fill_opacity);
        self.number(
            "stroke-opacity",
            style.stroke_opacity,
            inherited.stroke_opacity,
        );

        if style.line_cap != inherited.line_cap {
            self.set(
                "stroke-linecap",
                match style.line_cap {
                    IconLineCap::Butt => "butt",
                    IconLineCap::Round => "round",
                    IconLineCap::Square => "square",
                },
            );
        }

        if style.line_join != inherited.line_join {
            self.set(
                "stroke-linejoin",
                match style.line_join {
                    IconLineJoin::Miter => "miter",
                    IconLineJoin::Round => "round",
                    IconLineJoin::Bevel => "bevel",
                },
            );
        }
    }

    fn open(self, depth: usize) -> String {
        format!("{}<{}{}>\n", "  ".repeat(depth), self.name, self.attributes)
    }

    fn close(self, depth: usize) -> String {
        format!(
            "{}<{}{}/>\n",
            "  ".repeat(depth),
            self.name,
            self.attributes
        )
    }
}
