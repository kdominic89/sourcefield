//! Attribute values of icon files. Whatever no reader takes is an error.

use std::borrow::Cow;

use super::*;

/// The attributes of one element that are still unread.
pub(super) struct Attributes<'a> {
    values: Vec<(&'a str, Cow<'a, str>)>,
}

impl<'a> Attributes<'a> {
    /// Collect the attributes of one tag. Values never need character references.
    pub(super) fn read(tag: &'a BytesStart<'_>) -> Result<Self, ValidationError> {
        let mut values = Vec::new();

        for attribute in tag.attributes() {
            let attribute = attribute.map_err(|_| invalid("attribute is malformed or repeated"))?;

            if attribute.value.contains('&') {
                return Err(invalid("attribute may not contain character references"));
            }

            values.push((attribute.key.0, attribute.value));
        }

        Ok(Self { values })
    }

    /// Remove one value from the unread attributes.
    pub(super) fn take(&mut self, name: &str) -> Option<Cow<'a, str>> {
        let index = self.values.iter().position(|(key, _)| *key == name)?;

        Some(self.values.swap_remove(index).1)
    }

    /// Reject styles, scripts, links, transforms and every other attribute that nobody read.
    pub(super) fn finish(self) -> Result<(), ValidationError> {
        match self.values.first() {
            Some((name, _)) => Err(invalid(&format!(
                "attribute {} is not allowed here",
                shown(name)
            ))),
            None => Ok(()),
        }
    }

    /// Read a number, or use the value that SVG defines for a missing attribute.
    pub(super) fn number(&mut self, name: &str, missing: f32) -> Result<f32, ValidationError> {
        self.take(name)
            .map_or(Ok(missing), |value| number(name, &value))
    }

    /// Read a number without a useful default.
    pub(super) fn required(&mut self, name: &str) -> Result<f32, ValidationError> {
        let value = self
            .take(name)
            .ok_or_else(|| invalid(&format!("element requires the attribute {name}")))?;

        number(name, &value)
    }

    /// Read both coordinates of a point.
    pub(super) fn point(&mut self, x: &str, y: &str) -> Result<[f32; 2], ValidationError> {
        Ok([self.number(x, 0.0)?, self.number(y, 0.0)?])
    }

    /// Read a list of numbers separated by spaces or commas.
    pub(super) fn numbers(&mut self, name: &str) -> Result<Option<Vec<f32>>, ValidationError> {
        self.take(name)
            .map(|value| {
                value
                    .split([' ', ',', '\t', '\r', '\n'])
                    .filter(|part| !part.is_empty())
                    .map(|part| number(name, part))
                    .collect()
            })
            .transpose()
    }

    /// Read a switch that is off when it is missing.
    pub(super) fn flag(&mut self, name: &str) -> Result<bool, ValidationError> {
        match self.take(name).as_deref() {
            None | Some("false") => Ok(false),
            Some("true") => Ok(true),
            _ => Err(invalid(&format!("attribute {name} must be true or false"))),
        }
    }

    /// Read a plain color with its optional counterpart for the light theme.
    pub(super) fn color(&mut self, name: &str) -> Result<Option<IconColor>, ValidationError> {
        let light = self.take(&format!("data-light-{name}"));

        match (self.take(name), light) {
            (Some(dark), light) => Ok(Some(color(name, &dark, light.as_deref())?)),
            (None, None) => Ok(None),
            (None, Some(_)) => Err(invalid(&format!(
                "attribute data-light-{name} requires {name}"
            ))),
        }
    }

    /// Read one color of a gradient.
    pub(super) fn stop(&mut self) -> Result<IconStop, ValidationError> {
        Ok(IconStop {
            offset: self.required("offset")?,
            color: self
                .color("stop-color")?
                .ok_or_else(|| invalid("stop requires the attribute stop-color"))?,
            opacity: self.number("stop-opacity", 1.0)?,
        })
    }

    /// Apply the styles of this element on top of the inherited ones.
    pub(super) fn style(
        &mut self,
        inherited: Style,
        gradients: &[String],
    ) -> Result<Style, ValidationError> {
        Ok(Style {
            fill: self.paint("fill", gradients)?.or(inherited.fill),
            stroke: self.paint("stroke", gradients)?.unwrap_or(inherited.stroke),
            stroke_width: self.number("stroke-width", inherited.stroke_width)?,
            fill_opacity: self.number("fill-opacity", inherited.fill_opacity)?,
            stroke_opacity: self.number("stroke-opacity", inherited.stroke_opacity)?,
            line_cap: match self.take("stroke-linecap").as_deref() {
                None => inherited.line_cap,
                Some("butt") => IconLineCap::Butt,
                Some("round") => IconLineCap::Round,
                Some("square") => IconLineCap::Square,
                _ => return Err(invalid("stroke-linecap must be butt, round or square")),
            },
            line_join: match self.take("stroke-linejoin").as_deref() {
                None => inherited.line_join,
                Some("miter") => IconLineJoin::Miter,
                Some("round") => IconLineJoin::Round,
                Some("bevel") => IconLineJoin::Bevel,
                _ => return Err(invalid("stroke-linejoin must be miter, round or bevel")),
            },
        })
    }

    /// Read a fill or stroke. A theme color keeps its plain color only for other viewers.
    fn paint(
        &mut self,
        name: &str,
        gradients: &[String],
    ) -> Result<Option<IconPaint>, ValidationError> {
        let theme = self.take(&format!("data-theme-{name}"));
        let light = self.take(&format!("data-light-{name}"));
        let Some(value) = self.take(name) else {
            return match (theme, light) {
                (None, None) => Ok(None),
                _ => Err(invalid(&format!("theme colors require {name}"))),
            };
        };

        if let Some(theme) = theme {
            color(name, &value, light.as_deref())?;

            return match &*theme {
                "surface" => Ok(Some(IconPaint::Surface)),
                "recess" => Ok(Some(IconPaint::Recess)),
                "mint" => Ok(Some(IconPaint::Mint)),
                "purple" => Ok(Some(IconPaint::Purple)),
                "amber" => Ok(Some(IconPaint::Amber)),
                "blue" => Ok(Some(IconPaint::Blue)),
                _ => Err(invalid(&format!(
                    "attribute data-theme-{name} must be surface, recess, mint, purple, amber or blue"
                ))),
            };
        }

        let paint = match &*value {
            "none" => IconPaint::None,
            "currentColor" => IconPaint::Accent,
            value => match value
                .strip_prefix("url(#")
                .and_then(|id| id.strip_suffix(')'))
            {
                Some(id) => IconPaint::Gradient {
                    gradient: gradients
                        .iter()
                        .position(|known| known == id)
                        .and_then(|index| u8::try_from(index).ok())
                        .ok_or_else(|| invalid("gradient must be defined in this file"))?,
                },
                None => {
                    return Ok(Some(IconPaint::Theme(color(
                        name,
                        value,
                        light.as_deref(),
                    )?)));
                }
            },
        };

        if light.is_some() {
            return Err(invalid(&format!(
                "attribute data-light-{name} requires a plain color"
            )));
        }

        Ok(Some(paint))
    }

    /// Read the movement of a group: its kind, the seconds, an optional delay and `reverse`.
    pub(super) fn layer_motion(&mut self) -> Result<Option<LayerMotion>, ValidationError> {
        let Some(value) = self.take("data-motion") else {
            return Ok(None);
        };
        let mut words = value.split_ascii_whitespace().peekable();
        let kind = match words.next() {
            Some("orbit") => LayerEffect::Orbit,
            Some("signal") => LayerEffect::Signal,
            Some("pulse") => LayerEffect::Pulse,
            Some("spark") => LayerEffect::Spark,
            Some("drift") => LayerEffect::Drift,
            Some("weight") => LayerEffect::Weight,
            _ => {
                return Err(invalid(
                    "data-motion must start with orbit, signal, pulse, spark, drift or weight",
                ));
            }
        };
        let seconds = number(
            "data-motion",
            words
                .next()
                .ok_or_else(|| invalid("data-motion requires its seconds"))?,
        )?;
        let delay = words
            .next_if(|word| *word != "reverse")
            .map_or(Ok(0.0), |word| number("data-motion", word))?;
        let reverse = words.next_if_eq(&"reverse").is_some();

        if words.next().is_some() {
            return Err(invalid("data-motion has unexpected words"));
        }

        Ok(Some(LayerMotion {
            kind,
            seconds,
            delay,
            reverse,
        }))
    }

    /// Read the phase of a blinking shape.
    pub(super) fn signal(&mut self) -> Result<Option<IconMotion>, ValidationError> {
        match self.take("data-signal").as_deref() {
            None => Ok(None),
            Some("0") => Ok(Some(IconMotion::Signal { phase: 0 })),
            Some("1") => Ok(Some(IconMotion::Signal { phase: 1 })),
            Some("2") => Ok(Some(IconMotion::Signal { phase: 2 })),
            _ => Err(invalid("data-signal must be 0, 1 or 2")),
        }
    }
}

/// Show a name in an error only when it is a short plain word.
pub(super) fn shown(name: &str) -> &str {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-_:.".contains(&byte);

    if name.len() <= 64 && name.bytes().all(plain) {
        name
    } else {
        "with an unusual name"
    }
}

/// Parse a plain SVG number. Rust would also accept words such as infinity.
fn number(name: &str, value: &str) -> Result<f32, ValidationError> {
    if value
        .bytes()
        .all(|byte| byte.is_ascii_digit() || b"+-.eE".contains(&byte))
        && let Ok(number) = value.parse::<f32>()
        && number.is_finite()
    {
        return Ok(number);
    }

    Err(invalid(&format!(
        "attribute {name} requires plain numbers without units"
    )))
}

/// Without a counterpart, both themes use the same color.
fn color(name: &str, dark: &str, light: Option<&str>) -> Result<IconColor, ValidationError> {
    IconHex::parse(dark)
        .zip(IconHex::parse(light.unwrap_or(dark)))
        .map(|(dark, light)| IconColor { dark, light })
        .ok_or_else(|| {
            invalid(&format!(
                "attribute {name} requires a six-digit #RRGGBB color"
            ))
        })
}
