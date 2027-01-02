//! Conservative text envelopes matching the SVG's title positions and font sizes.

use crate::{Config, ValidationError};

#[derive(Clone, Copy)]
struct LabelBox<'a> {
    id: &'a str,
    project: bool,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

#[derive(Clone, Copy)]
struct Circle<'a> {
    id: &'a str,
    project: bool,
    x: f32,
    y: f32,
    radius: f32,
}

/// A label and its optional prefix travel together with the disk during slot search.
/// Candidate checks use the same envelopes and intersection tests as final admission.
#[derive(Clone, Copy)]
pub(crate) struct Footprint<'a> {
    disk: Circle<'a>,
    title: LabelBox<'a>,
    prefix: Option<LabelBox<'a>>,
}

impl<'a> Footprint<'a> {
    /// Measure a domain using its consumer-owned radius.
    pub(crate) fn hub(config: &Config, domain: &'a crate::DomainConfig) -> Self {
        let scale = config.render.width as f32 / 1800.0;
        let radius = config.domain_radius(domain);
        let style = domain
            .icon
            .as_ref()
            .map(|_| crate::OrbitalLabel::hub(domain.kind == "organization"));
        let baseline = if let Some(style) = style {
            radius + style.gap * scale
        } else if radius == crate::DOMAIN_RADIUS {
            91.0 * scale
        } else {
            radius + 30.0 * scale
        };

        let title = label_box(
            &domain.id,
            false,
            &domain.label,
            domain.anchor,
            baseline,
            style.map_or(21, |label| label.size) as f32 * scale,
            style.is_some(),
        );

        Self {
            disk: Circle {
                id: &domain.id,
                project: false,
                x: domain.anchor[0],
                y: domain.anchor[1],
                radius,
            },
            title,
            prefix: None,
        }
    }

    /// Measure once per project, including its resolved accent artwork and title style.
    pub(crate) fn project(config: &Config, project: &'a crate::ProjectConfig) -> Self {
        let scale = config.render.width as f32 / 1800.0;
        let radius = crate::project_radius(project);
        let (title, prefix, style) = crate::orbital::project_title(config, project);
        let mut baseline = radius + style.map_or(25.0, |label| label.gap) * scale;

        let prefix = prefix.map(|prefix| {
            let label = label_box(
                &project.id,
                true,
                prefix,
                project.anchor,
                baseline - if style.is_some() { 5.0 * scale } else { 0.0 },
                if style.is_some() { 13.0 } else { 12.0 } * scale,
                style.is_some(),
            );

            baseline += 26.0 * scale;

            label
        });

        let title = label_box(
            &project.id,
            true,
            title,
            project.anchor,
            baseline,
            style.map_or(23, |label| label.size) as f32 * scale,
            style.is_some(),
        );

        Self {
            disk: Circle {
                id: &project.id,
                project: true,
                x: project.anchor[0],
                y: project.anchor[1],
                radius,
            },
            title,
            prefix,
        }
    }

    /// Translate a measured envelope without remeasuring text for every grid candidate.
    pub(crate) fn at(mut self, [x, y]: [f32; 2]) -> Self {
        let dx = x - self.disk.x;
        let dy = y - self.disk.y;

        for label in std::iter::once(&mut self.title).chain(&mut self.prefix) {
            label.left += dx;
            label.right += dx;
            label.top += dy;
            label.bottom += dy;
        }

        self.disk.x = x;
        self.disk.y = y;

        self
    }

    /// Lowest occupied coordinate, including titles under large circles.
    pub(crate) fn bottom(&self) -> f32 {
        self.title.bottom.max(self.disk.y + self.disk.radius)
    }

    /// Width is fixed during placement. The canvas height grows after the last row.
    pub(crate) fn fits_width(&self, width: f32) -> bool {
        self.disk.x >= self.disk.radius
            && self.disk.x + self.disk.radius <= width
            && self
                .labels()
                .all(|label| label.left >= 0.0 && label.right <= width)
    }

    /// Check an automatic project against one reserved node and the distance that it demands.
    pub(crate) fn clears(&self, other: &Self, gap: f32) -> bool {
        let dx = self.disk.x - other.disk.x;
        let dy = self.disk.y - other.disk.y;

        dx.hypot(dy) >= self.disk.radius + other.disk.radius + gap
            && self.labels().all(|label| {
                !label.intersects(&other.disk) && other.labels().all(|other| !label.overlaps(other))
            })
            && other.labels().all(|label| !label.intersects(&self.disk))
    }

    /// The whole area of an entry with the text below its title.
    pub(crate) fn room(&self, width: f32, stack: &[String]) -> Room {
        let scale = width / 1800.0;
        let [half, text] = if self.disk.project {
            // Summaries wrap at a fixed width, but the stack stays on one monospaced line.
            let stack = stack.join(" / ").chars().count() as f32 * 8.4 / 2.0;

            [stack.max(130.0) * scale, 82.0 * scale]
        } else {
            [0.0, 46.0 * scale]
        };
        let half = half.max(self.disk.radius) + 8.0 * scale;

        Room {
            left: self.title.left.min(self.disk.x - half),
            right: self.title.right.max(self.disk.x + half),
            top: self.disk.y - self.disk.radius - 16.0 * scale,
            bottom: self.bottom() + text,
        }
    }

    fn labels(&self) -> impl Iterator<Item = &LabelBox<'a>> {
        std::iter::once(&self.title).chain(&self.prefix)
    }
}

/// Area that an automatically placed project leaves to others.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Room {
    left: f32,
    right: f32,
    pub(crate) top: f32,
    pub(crate) bottom: f32,
}

impl Room {
    pub(crate) fn at(self, [x, y]: [f32; 2]) -> Self {
        Self {
            left: self.left + x,
            right: self.right + x,
            top: self.top + y,
            bottom: self.bottom + y,
        }
    }

    pub(crate) fn fits_width(&self, width: f32) -> bool {
        self.left >= 0.0 && self.right <= width
    }

    pub(crate) fn clears(&self, other: &Self) -> bool {
        self.right <= other.left
            || self.left >= other.right
            || self.bottom <= other.top
            || self.top >= other.bottom
    }
}

impl LabelBox<'_> {
    fn overlaps(&self, other: &Self) -> bool {
        self.top < other.bottom
            && self.bottom > other.top
            && self.left < other.right
            && self.right > other.left
    }

    fn intersects(&self, circle: &Circle<'_>) -> bool {
        let x = circle.x.clamp(self.left, self.right);
        let y = circle.y.clamp(self.top, self.bottom);

        (circle.x - x).hypot(circle.y - y) < circle.radius
    }
}

/// Reject text envelopes that clip the canvas or overlap other primary labels and circles.
pub(crate) fn validate_surface_labels(config: &Config) -> Result<(), ValidationError> {
    let mut labels = Vec::with_capacity(config.projects.len() * 2 + config.domains.len());
    let mut circles = Vec::with_capacity(config.projects.len() + config.domains.len());
    let hubs = config
        .domains
        .iter()
        .map(|domain| Footprint::hub(config, domain));
    let projects = config
        .projects
        .iter()
        .filter(|project| !config.layout.unplaced.contains(&project.id))
        .map(|project| Footprint::project(config, project));

    for footprint in hubs.chain(projects) {
        labels.extend(footprint.prefix);
        labels.push(footprint.title);
        circles.push(footprint.disk);
    }

    labels.sort_by(|left, right| left.top.total_cmp(&right.top));
    circles.sort_by(|left, right| (left.y - left.radius).total_cmp(&(right.y - right.radius)));
    let maximum_diameter = circles
        .iter()
        .map(|circle| circle.radius * 2.0)
        .fold(0.0_f32, f32::max);

    for (index, label) in labels.iter().enumerate() {
        if label.left < 0.0
            || label.top < 0.0
            || label.right > config.render.width as f32
            || label.bottom > config.render.height as f32
        {
            return Err(ValidationError::InvalidValue(format!(
                "surface label cannot fit canvas: {}; shorten its surface label or change its layout",
                label.id
            )));
        }

        for other in labels[index + 1..]
            .iter()
            .take_while(|other| other.top < label.bottom)
        {
            if (label.id != other.id || label.project != other.project) && label.overlaps(other) {
                return Err(ValidationError::InvalidValue(format!(
                    "surface label collision: {} and {}; adjust their layout or compact labels",
                    label.id, other.id
                )));
            }
        }

        // Sorting by vertical envelopes bounds the candidate window. A full pairwise
        // scan here would make every preparation quadratic even for sparse tall layouts.
        let start = circles
            .partition_point(|circle| circle.y - circle.radius < label.top - maximum_diameter);

        for circle in circles[start..]
            .iter()
            .take_while(|circle| circle.y - circle.radius <= label.bottom)
        {
            if label.id == circle.id && label.project == circle.project {
                continue;
            }

            if label.intersects(circle) {
                return Err(ValidationError::InvalidValue(format!(
                    "surface label overlaps circle: {} and {}; adjust their layout",
                    label.id, circle.id
                )));
            }
        }
    }

    Ok(())
}

/// Keep legacy one-em envelopes. Full motifs put larger labels closer to nearby orbits.
/// Reserve a full em for wide or unknown glyphs and narrower bounds for Latin text.
/// Browser checks still measure actual text on both themes and viewport sizes.
fn label_box<'a>(
    id: &'a str,
    project: bool,
    text: &str,
    anchor: [f32; 2],
    baseline: f32,
    size: f32,
    orbital: bool,
) -> LabelBox<'a> {
    let units = if orbital {
        text.chars()
            .map(|ch| match ch {
                'M' | 'W' | 'm' | 'w' => 1.0,
                'a'..='z' | '0'..='9' | '.' | '-' | ' ' => 0.75,
                _ => 1.0,
            })
            .sum::<f32>()
    } else {
        text.chars().count() as f32
    };
    let half_width = units * size / 2.0;
    let baseline = anchor[1] + baseline;

    LabelBox {
        id,
        project,
        left: anchor[0] - half_width,
        top: baseline - size,
        right: anchor[0] + half_width,
        bottom: baseline + size * 0.25,
    }
}
