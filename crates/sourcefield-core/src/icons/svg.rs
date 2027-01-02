//! Icons authored as SVG files, limited to the parts that the typed artwork can express.
//!
//! Missing attributes mean what SVG says they mean, so a file looks the same in any browser.

use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};

use super::validation::{invalid, validate_definition, validate_element, with_context};
use super::*;

mod attributes;
mod path;
mod write;

#[cfg(test)]
mod tests;

use attributes::Attributes;
pub use write::write_svg_icon;

/// Largest accepted icon file.
pub const MAX_SVG_ICON_BYTES: usize = 256 * 1024;

const NAMESPACE: &str = "http://www.w3.org/2000/svg";

/// Read one icon file. Errors name the line, and nothing unsupported is dropped silently.
///
/// Shapes directly below the root are inset artwork. Groups are the layers of a complete icon.
pub fn read_svg_icon(text: &str) -> Result<IconDefinition, ValidationError> {
    if text.len() > MAX_SVG_ICON_BYTES {
        return Err(invalid("file exceeds 256 KiB"));
    }

    let mut reader = Reader::from_str(text);
    reader.config_mut().expand_empty_elements = true;
    reader.config_mut().check_comments = true;
    let mut document = Document::default();
    let mut line = 1;
    let mut counted = 0;

    loop {
        let start = usize::try_from(reader.buffer_position())
            .map_err(|_| invalid("file exceeds 256 KiB"))?;
        line += text.as_bytes()[counted..start]
            .iter()
            .filter(|byte| **byte == b'\n')
            .count();
        counted = start;
        let located = |error| with_context(error, &format!("line {line}"));

        match reader
            .read_event()
            .map_err(|_| located(invalid("file is not well-formed XML")))?
        {
            Event::Start(tag) => document.open(&tag).map_err(located)?,
            Event::End(_) => document.close().map_err(located)?,
            Event::Text(text) if text.chars().all(|c| c.is_ascii_whitespace()) => {}
            Event::Comment(_) => {}
            Event::Decl(_) if document.place == Place::Start => {}
            Event::Eof => break,
            _ => {
                return Err(located(invalid(
                    "file may contain only shapes, groups, gradients and comments",
                )));
            }
        }
    }

    if document.place != Place::End {
        return Err(invalid("file has no complete svg element"));
    }

    validate_definition(&document.icon)?;

    Ok(document.icon)
}

/// The open element decides which elements may follow.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Place {
    #[default]
    Start,
    Root,
    Definitions,
    Gradient,
    Stop,
    Group,
    /// A shape and whether it belongs to a group.
    Shape(bool),
    End,
}

/// The icon read so far, with the styles that its shapes inherit.
#[derive(Debug, Default)]
struct Document {
    place: Place,
    icon: IconDefinition,
    gradient_ids: Vec<String>,
    root_style: Style,
    group_style: Style,
}

impl Document {
    /// Read one opening tag completely, including the check for attributes nobody asked for.
    fn open(&mut self, tag: &BytesStart<'_>) -> Result<(), ValidationError> {
        let mut attributes = Attributes::read(tag)?;
        let name = tag.name().0;

        self.place = match (self.place, name) {
            (Place::Start, "svg") => {
                self.open_root(&mut attributes)?;
                Place::Root
            }
            (Place::Root, "defs") => Place::Definitions,
            (Place::Definitions, "linearGradient" | "radialGradient") => {
                self.open_gradient(&mut attributes, name == "linearGradient")?;
                Place::Gradient
            }
            (Place::Gradient, "stop") => {
                let stop = attributes.stop()?;
                let (Some(IconGradient::Linear { stops, .. })
                | Some(IconGradient::Radial { stops })) = self.icon.gradients.last_mut()
                else {
                    return Err(invalid("stop requires a gradient"));
                };
                stops.push(stop);
                Place::Stop
            }
            (Place::Root, "g") => {
                self.open_group(&mut attributes)?;
                Place::Group
            }
            (Place::Root, "path" | "circle" | "ellipse" | "rect") => {
                if self.icon.is_full() {
                    return Err(invalid("shape must be inside a group like the others"));
                }

                let element =
                    self.shape(&mut attributes, name, self.root_style, self.icon.radius)?;
                self.icon.elements.push(element);
                Place::Shape(false)
            }
            (Place::Group, "path" | "circle" | "ellipse" | "rect") => {
                // Complete artwork may draw halos beyond its ring, like the typed format allows.
                let bound = self.icon.radius * 2.0;
                let element = self.shape(&mut attributes, name, self.group_style, bound)?;
                let Some(layer) = self.icon.layers.last_mut() else {
                    return Err(invalid("shape requires a group"));
                };
                layer.elements.push(element);
                Place::Shape(true)
            }
            _ => {
                return Err(invalid(&format!(
                    "element {} is not allowed here",
                    attributes::shown(name)
                )));
            }
        };

        attributes.finish()
    }

    /// Well-formed XML closes elements in order, so the open element is enough to go back.
    fn close(&mut self) -> Result<(), ValidationError> {
        self.place = match self.place {
            Place::Stop => Place::Gradient,
            Place::Gradient => Place::Definitions,
            Place::Shape(true) => Place::Group,
            Place::Shape(false) | Place::Group | Place::Definitions => Place::Root,
            Place::Root => Place::End,
            Place::Start | Place::End => return Err(invalid("closing tag without an element")),
        };

        Ok(())
    }

    /// Read size, accent and the styles shared by the whole icon.
    fn open_root(&mut self, attributes: &mut Attributes<'_>) -> Result<(), ValidationError> {
        if attributes.take("xmlns").as_deref() != Some(NAMESPACE) {
            return Err(invalid("svg requires the SVG namespace"));
        }

        let view = attributes.numbers("viewBox")?.unwrap_or_default();
        let centered = matches!(view[..], [x, y, width, height]
            if width > 0.0 && width == height && x == -width / 2.0 && y == x);
        if !centered {
            return Err(invalid("viewBox must be a square around 0 0"));
        }

        self.icon.radius = attributes.required("data-radius")?;
        self.icon.accent = attributes.color("color")?;
        self.root_style = attributes.style(Style::default(), &self.gradient_ids)?;

        Ok(())
    }

    /// Gradients come first, so every later reference can be resolved at once.
    fn open_gradient(
        &mut self,
        attributes: &mut Attributes<'_>,
        linear: bool,
    ) -> Result<(), ValidationError> {
        if !self.icon.elements.is_empty() || !self.icon.layers.is_empty() {
            return Err(invalid("gradients must precede all shapes"));
        }

        let id = attributes
            .take("id")
            .ok_or_else(|| invalid("gradient requires an id"))?
            .into_owned();

        if self.gradient_ids.contains(&id) {
            return Err(invalid("gradient id is used twice"));
        }

        self.gradient_ids.push(id);
        self.icon.gradients.push(if linear {
            IconGradient::Linear {
                start: [attributes.number("x1", 0.0)?, attributes.number("y1", 0.0)?],
                end: [attributes.number("x2", 1.0)?, attributes.number("y2", 0.0)?],
                stops: Vec::new(),
            }
        } else {
            IconGradient::Radial { stops: Vec::new() }
        });

        Ok(())
    }

    /// Start a layer. Its opacity applies to the group, its other styles to the shapes inside.
    fn open_group(&mut self, attributes: &mut Attributes<'_>) -> Result<(), ValidationError> {
        if !self.icon.elements.is_empty() {
            return Err(invalid("either all shapes or none must be inside groups"));
        }

        self.icon.layers.push(IconLayer {
            motion: attributes.layer_motion()?,
            opacity: attributes.number("opacity", 1.0)?,
            elements: Vec::new(),
        });
        self.group_style = attributes.style(self.root_style, &self.gradient_ids)?;

        Ok(())
    }

    /// Read one shape and check it at once, while its line is still known.
    fn shape(
        &self,
        attributes: &mut Attributes<'_>,
        name: &str,
        inherited: Style,
        bound: f32,
    ) -> Result<IconElement, ValidationError> {
        let geometry = match name {
            "circle" => IconGeometry::Circle {
                center: attributes.point("cx", "cy")?,
                radius: attributes.required("r")?,
            },
            "ellipse" => IconGeometry::Ellipse {
                center: attributes.point("cx", "cy")?,
                radii: [attributes.required("rx")?, attributes.required("ry")?],
            },
            "rect" => IconGeometry::Rect {
                origin: attributes.point("x", "y")?,
                size: [
                    attributes.required("width")?,
                    attributes.required("height")?,
                ],
                corner_radius: attributes.number("rx", 0.0)?,
            },
            _ => IconGeometry::Path {
                commands: path::read(
                    &attributes
                        .take("d")
                        .ok_or_else(|| invalid("path requires the attribute d"))?,
                )?,
            },
        };
        let style = attributes.style(inherited, &self.gradient_ids)?;
        let element = IconElement {
            geometry,
            fill: style.fill.ok_or_else(|| {
                invalid("shape requires a fill, because SVG paints it black without one")
            })?,
            stroke: style.stroke,
            stroke_width: style.stroke_width,
            opacity: attributes.number("opacity", 1.0)?,
            dash: attributes.numbers("stroke-dasharray")?.unwrap_or_default(),
            glow: attributes.flag("data-glow")?,
            fill_opacity: style.fill_opacity,
            stroke_opacity: style.stroke_opacity,
            line_cap: style.line_cap,
            line_join: style.line_join,
            motion: attributes.signal()?,
        };

        validate_element(&element, bound)?;

        Ok(element)
    }
}

/// Styles that SVG hands down from the root and its groups.
#[derive(Debug, Clone, Copy)]
struct Style {
    fill: Option<IconPaint>,
    stroke: IconPaint,
    stroke_width: f32,
    fill_opacity: f32,
    stroke_opacity: f32,
    line_cap: IconLineCap,
    line_join: IconLineJoin,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            fill: None,
            stroke: IconPaint::None,
            stroke_width: 1.0,
            fill_opacity: 1.0,
            stroke_opacity: 1.0,
            line_cap: IconLineCap::Butt,
            line_join: IconLineJoin::Miter,
        }
    }
}
