//! Shared geometry for authored artwork, validation and profile rendering.

use serde::{Deserialize, Serialize};

use crate::{Config, DOMAIN_RADIUS, IconCatalog, ProfileVariant, ValidationError, resolve_icon};

/// Absolute canvas handles. Endpoints are always derived from the two circle boundaries.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ConnectionControls {
    /// A single cubic, specified by its two control points.
    Cubic([[f32; 2]; 2]),
    /// A domain bridge with two handles, a smooth join and the last handle.
    Smooth([[f32; 2]; 4]),
}

impl ConnectionControls {
    /// Return all explicit coordinates, excluding the reflected handle of a smooth join.
    pub fn points(&self) -> &[[f32; 2]] {
        match self {
            Self::Cubic(points) => points,
            Self::Smooth(points) => points,
        }
    }

    /// SVG reflects the second control at the join. The implied handle can leave the
    /// viewport even when all four explicitly authored coordinates fit.
    pub(crate) fn reflected_handle(&self) -> Option<[f32; 2]> {
        let Self::Smooth([_, b, join, _]) = self else {
            return None;
        };

        Some([2.0 * join[0] - b[0], 2.0 * join[1] - b[1]])
    }

    /// Reject malformed routes before their numeric coordinates reach SVG attributes.
    pub(crate) fn validate(
        &self,
        id: &str,
        width: u32,
        height: u32,
    ) -> Result<(), ValidationError> {
        let inside = |[x, y]: [f32; 2]| {
            (0.0..=width as f32).contains(&x) && (0.0..=height as f32).contains(&y)
        };

        if !(id.starts_with("project:") || id.starts_with("domain:"))
            || !self.points().iter().copied().all(inside)
        {
            return Err(ValidationError::InvalidValue(format!(
                "curve target or bounds: {id}"
            )));
        }

        if let Some(reflected) = self.reflected_handle()
            && (!id.starts_with("domain:") || !inside(reflected))
        {
            return Err(ValidationError::InvalidValue(format!(
                "smooth bridge: {id}"
            )));
        }

        Ok(())
    }
}

impl Config {
    /// Resolve a consumer-owned hub size in the same canvas units as project radii.
    pub fn domain_radius(&self, domain: &crate::DomainConfig) -> f32 {
        if self.layout.radii.is_empty() {
            return DOMAIN_RADIUS;
        }

        self.layout
            .radii
            .get(&format!("domain:{}", domain.id))
            .copied()
            .unwrap_or(DOMAIN_RADIUS)
    }
}

/// Hubs own the whole decoration. An inset glyph has no ring or satellite geometry.
pub(crate) fn validate_hub(catalog: &IconCatalog, icon: &str) -> Result<(), ValidationError> {
    crate::validate_icon_reference(catalog, icon)?;

    if !resolve_icon(catalog, icon).is_some_and(|definition| definition.is_full()) {
        return Err(ValidationError::InvalidValue(
            "inset icons are supported only on project nodes, use a layered icon for a hub".into(),
        ));
    }

    Ok(())
}

/// Typography shared by the collision envelopes and the SVG projection.
#[derive(Clone, Copy, Debug)]
pub struct OrbitalLabel {
    /// Distance from the outer orbit to the baseline of the project or hub name.
    pub gap: f32,
    /// Name size in design pixels.
    pub size: u32,
    /// Size of the first text row after the name.
    pub detail_size: f32,
    /// Offset to the first row after the name.
    pub detail_gap: f32,
    /// Size of the technology row.
    pub stack_size: f32,
}

impl OrbitalLabel {
    /// Personal and organization hubs retain independent emphasis in a combined profile.
    pub fn hub(organization: bool) -> Self {
        if organization {
            Self::new(31.0, 25, 13.5, 25.0, 0.0)
        } else {
            Self::new(46.0, 30, 16.0, 27.0, 0.0)
        }
    }

    /// Share the same artwork across the standalone and combined compositions.
    pub fn project(variant: ProfileVariant, organization: bool) -> Self {
        match (variant, organization) {
            (ProfileVariant::Organization, _) => Self::new(28.0, 26, 16.0, 23.0, 13.5),
            (ProfileVariant::Personal, true) => Self::new(28.0, 23, 14.5, 23.0, 12.5),
            (ProfileVariant::Personal, false) => Self::new(31.0, 25, 15.5, 25.0, 13.4),
        }
    }

    /// Construct a layout in unscaled design coordinates.
    fn new(gap: f32, size: u32, detail_size: f32, detail_gap: f32, stack_size: f32) -> Self {
        Self {
            gap,
            size,
            detail_size,
            detail_gap,
            stack_size,
        }
    }
}

/// Return the title and namespace used for a complete project motif.
pub(crate) fn project_title<'a>(
    config: &Config,
    project: &'a crate::ProjectConfig,
) -> (&'a str, Option<&'a str>, Option<OrbitalLabel>) {
    if !project
        .icon
        .as_deref()
        .and_then(|id| resolve_icon(&config.icons, id))
        .is_some_and(|icon| icon.is_full())
    {
        return (
            &project.surface_label,
            project.label_prefix.as_deref(),
            None,
        );
    }

    let organization = config
        .domains
        .iter()
        .any(|domain| domain.id == project.domain && domain.kind == "organization");
    let variant = config.profile.variant;
    let style = OrbitalLabel::project(variant, organization);

    // Combined profiles leave the namespace to the domain heading. A standalone brand
    // without a separate namespace can use the full name on its own line.
    match (variant, project.label_prefix.as_deref()) {
        (ProfileVariant::Personal, _) => (&project.surface_label, None, Some(style)),
        (ProfileVariant::Organization, None) => (&project.label, None, Some(style)),
        (ProfileVariant::Organization, prefix) => (&project.surface_label, prefix, Some(style)),
    }
}

type Point = [f64; 2];

/// Resolve absolute handles against actual rendered radii, never a fixed hub diameter.
impl ConnectionControls {
    /// Return the two radial tips if all controls keep the path outside both disks.
    pub fn endpoints(&self, source: &crate::Node, target: &crate::Node) -> Option<[[f64; 2]; 2]> {
        let start = [f64::from(source.x), f64::from(source.y)];
        let end = [f64::from(target.x), f64::from(target.y)];
        let left = f64::from(source.radius);
        let right = f64::from(target.radius);
        let [dx, dy] = difference(start, end);

        if dx.hypot(dy) <= left + right {
            return None;
        }

        let handles = self.points();
        let a = handles[0].map(f64::from);
        let b = handles[1].map(f64::from);
        let first = tip(start, a, left)?;
        let last = tip(end, handles.last()?.map(f64::from), right)?;
        let clear = |points| outside(points, start, left, 8) && outside(points, end, right, 8);
        let valid = match self {
            Self::Cubic(_) => clear([first, a, b, last]),
            Self::Smooth([_, _, join, c]) => {
                let j = join.map(f64::from);
                let reflected = [2.0 * j[0] - b[0], 2.0 * j[1] - b[1]];

                clear([first, a, b, j]) && clear([j, reflected, c.map(f64::from), last])
            }
        };

        valid.then_some([first, last])
    }
}

/// A control inside its disk cannot yield an outward tangent.
fn tip(center: Point, handle: Point, radius: f64) -> Option<Point> {
    let [x, y] = difference(handle, center);
    let distance = x.hypot(y);

    (distance > radius).then(|| {
        [
            center[0] + x * radius / distance,
            center[1] + y * radius / distance,
        ]
    })
}

fn difference(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}

fn midpoint(a: Point, b: Point) -> Point {
    [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
}

/// A cubic lies in its control hull. Subdivide only when a tangent through the nearer
/// endpoint cannot separate that hull from the disk. Bound work for malformed routes.
fn outside(points: [Point; 4], center: Point, radius: f64, depth: u8) -> bool {
    let [a, b, c, d] = points;
    let dist = |p| {
        let [x, y] = difference(p, center);

        x.hypot(y)
    };
    let nearer = if dist(a) <= dist(d) { a } else { d };
    let normal = difference(nearer, center);
    let threshold = (radius - 1e-8) * dist(nearer);

    if dist(nearer) < radius - 1e-8 {
        return false;
    }

    if points.into_iter().all(|p| {
        let delta = difference(p, center);

        normal[0] * delta[0] + normal[1] * delta[1] >= threshold
    }) {
        return true;
    }

    if depth == 0 {
        return false;
    }

    let ab = midpoint(a, b);
    let bc = midpoint(b, c);
    let cd = midpoint(c, d);
    let left = midpoint(ab, bc);
    let right = midpoint(bc, cd);
    let middle = midpoint(left, right);

    outside([a, ab, left, middle], center, radius, depth - 1)
        && outside([middle, right, cd, d], center, radius, depth - 1)
}

/// Resolve the same left-to-right bridge order as the renderer, including imported hubs.
pub(crate) fn validate_routes(state: &crate::ProfileState) -> Result<(), ValidationError> {
    if state.presentation.curves.is_empty() {
        return Ok(());
    }

    let visible = || state.nodes.iter().filter(|node| node.show_in_readme);
    let mut hubs = visible()
        .filter(|node| node.kind == crate::NodeKind::Domain)
        .collect::<Vec<_>>();

    hubs.sort_by(|a, b| a.x.total_cmp(&b.x));

    for (id, curve) in &state.presentation.curves {
        curve.validate(id, state.canvas.width, state.canvas.height)?;
        let error = || ValidationError::InvalidValue(format!("invalid ownership curve: {id}"));
        let target = visible().find(|node| node.id == *id).ok_or_else(error)?;
        let source = match target.kind {
            crate::NodeKind::Project => {
                hubs.iter().copied().find(|hub| hub.domain == target.domain)
            }
            crate::NodeKind::Domain => hubs
                .windows(2)
                .find(|pair| pair[1].id == *id)
                .map(|pair| pair[0]),
            _ => None,
        }
        .ok_or_else(error)?;

        curve.endpoints(source, target).ok_or_else(error)?;
    }

    Ok(())
}

/// Apply the same geometry contract to authored domains and deserialized history.
pub(crate) fn validate_disk(
    [x, y]: [f32; 2],
    radius: f32,
    width: u32,
    height: u32,
) -> Result<(), ValidationError> {
    if !(1.0..=200.0).contains(&radius)
        || !(radius..=width as f32 - radius).contains(&x)
        || !(radius..=height as f32 - radius).contains(&y)
    {
        return Err(ValidationError::InvalidValue(
            "hub outside canvas or radius outside 1..=200".into(),
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests;
