//! Typed, nonrecursive artwork shared by project, hub and publication decorations.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::{IconElement, full_opacity, is_opaque};

/// Upper bound for the coordinate system of a complete decoration.
pub const MAX_ORBIT_RADIUS: f32 = 200.0;
/// Bound per-instance animation groups independently of the shape count.
pub const MAX_ICON_LAYERS: usize = 64;
/// Maximum total primitives in a layered definition.
pub const MAX_LAYER_ELEMENTS: usize = 128;

/// A fixed-width RGB color that cannot contain markup, CSS or a resource URL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IconHex([u8; 7]);

impl IconHex {
    /// Borrow the original ASCII spelling, including its leading hash.
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0).expect("RGB tokens contain only ASCII")
    }

    /// Accept exactly one hash and six hexadecimal digits.
    pub(super) fn parse(color: &str) -> Option<Self> {
        let bytes: [u8; 7] = color.as_bytes().try_into().ok()?;

        (bytes[0] == b'#' && bytes[1..].iter().all(u8::is_ascii_hexdigit)).then_some(Self(bytes))
    }
}

impl Serialize for IconHex {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// Parse directly from the decoder's buffer. Repeated shape colors should not allocate strings.
struct HexVisitor;

impl serde::de::Visitor<'_> for HexVisitor {
    type Value = IconHex;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a six-digit #RRGGBB color")
    }

    fn visit_str<E: serde::de::Error>(self, color: &str) -> Result<Self::Value, E> {
        IconHex::parse(color).ok_or_else(|| E::custom("expected a six-digit #RRGGBB color"))
    }
}

impl<'de> Deserialize<'de> for IconHex {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_str(HexVisitor)
    }
}

/// A theme pair prevents silently reusing low-contrast dark artwork on a light background.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IconColor {
    /// Paint for the dark SVG.
    pub dark: IconHex,
    /// Paint for the light SVG.
    pub light: IconHex,
}

/// An ordered collection of primitives animated as a single unit around the node origin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IconLayer {
    /// Optional independent animation for the whole layer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motion: Option<LayerMotion>,
    /// Opacity of the complete layer.
    #[serde(default = "full_opacity", skip_serializing_if = "is_opaque")]
    pub opacity: f32,
    /// Nonempty ordered vector primitives.
    pub elements: Vec<IconElement>,
}

/// Independent animation of a group without nested transforms or CSS input.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayerMotion {
    /// Renderer-owned animation preset.
    pub kind: LayerEffect,
    /// Cycle length in seconds, from one to 300.
    pub seconds: f32,
    /// Nonpositive phase offset in seconds, down to -300.
    #[serde(default)]
    pub delay: f32,
    /// Counterclockwise orbit when true. Other presets reject this option.
    #[serde(default)]
    pub reverse: bool,
}

/// Layer animation vocabulary shared with the browser runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LayerEffect {
    /// Full turn around the icon origin.
    Orbit,
    /// Stationary signal varying from 18 to 100 percent opacity.
    Signal,
    /// Quiet pulse varying from 25 to 85 percent opacity.
    Pulse,
    /// Brighter pulse varying from 36 to 100 percent opacity.
    Spark,
    /// Move the dash offset along the original outline.
    Drift,
    /// Pulse the outline width from 1.3 to 2.6 design units.
    Weight,
}

/// Paint resources in normalized object bounding-box coordinates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum IconGradient {
    /// Interpolate between two distinct points.
    Linear {
        /// Horizontal and vertical starting fractions.
        start: [f32; 2],
        /// Horizontal and vertical ending fractions.
        end: [f32; 2],
        /// Ordered color stops.
        stops: Vec<IconStop>,
    },
    /// Centered circular gradient extending to the edges of the object.
    Radial {
        /// Ordered color stops.
        stops: Vec<IconStop>,
    },
}

impl IconGradient {
    /// Borrow paint stops for validation and emission without copying the color table.
    pub fn stops(&self) -> &[IconStop] {
        match self {
            Self::Linear { stops, .. } | Self::Radial { stops } => stops,
        }
    }
}

/// One position in a gradient, shared by both themes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IconStop {
    /// Position on the gradient axis between zero and one.
    pub offset: f32,
    /// Explicit dark and light RGB tokens.
    pub color: IconColor,
    /// Alpha of the paint at this stop.
    #[serde(default = "full_opacity", skip_serializing_if = "is_opaque")]
    pub opacity: f32,
}
