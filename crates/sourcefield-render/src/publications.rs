//! Two projections of the same visible family inventory and observed versions.

use std::{collections::BTreeMap, fmt::Write as _};

use sourcefield_core::{
    COMPACT_ICON_OFFSET, EdgeKind, FAMILY_HEADING_OFFSET, IconDefinition, Node, NodeKind,
    PUBLICATION_FONT_FACTOR, PlannedPackage, ProfileState, PublicationLayout,
    publication_text_width, resolve_icon,
};

use super::{Palette, PreparedPresentation, icons, open_link, path, xml};

mod compact;
mod detailed;

#[cfg(test)]
mod tests;

/// One family borrows its graph identities. Plans never masquerade as package nodes.
pub(super) struct Family<'a> {
    group: &'a Node,
    project: Option<&'a Node>,
    members: Vec<&'a Node>,
}

impl Family<'_> {
    /// Keep planned metadata out of the list of linked graph members.
    fn plans(&self) -> &[PlannedPackage] {
        self.group
            .family_info
            .as_deref()
            .map_or(&[], |info| &info.planned)
    }
}

/// Index visible members in one edge traversal rather than scanning all edges per group.
pub(super) fn inventory<'a>(
    state: &'a ProfileState,
    nodes: &BTreeMap<&str, &'a Node>,
) -> Vec<Family<'a>> {
    if state.presentation.publication_layout.is_legacy() {
        return Vec::new();
    }

    let mut groups = Vec::new();
    let mut by_id = BTreeMap::new();

    for group in state
        .nodes
        .iter()
        .filter(|node| node.kind == NodeKind::Publication && node.show_in_readme)
    {
        let project = group
            .id
            .strip_prefix("publication:")
            .and_then(|id| nodes.get(format!("project:{id}").as_str()).copied())
            .filter(|node| node.show_in_readme && node.domain == group.domain);

        by_id.insert(group.id.as_str(), groups.len());
        groups.push(Family {
            group,
            project,
            members: Vec::with_capacity(group.details.len()),
        });
    }

    for edge in &state.edges {
        if edge.kind == EdgeKind::Publishes
            && edge.show_in_readme
            && let Some(&index) = by_id.get(edge.from.as_str())
            && let Some(&node) = nodes.get(edge.to.as_str())
            && node.kind == NodeKind::Package
            && node.show_in_readme
        {
            groups[index].members.push(node);
        }
    }

    groups.sort_by(|a, b| {
        a.group
            .y
            .total_cmp(&b.group.y)
            .then(a.group.x.total_cmp(&b.group.x))
    });

    groups
}

/// Flow text and motifs in design coordinates under the existing canvas scale.
pub(super) fn render(
    output: &mut String,
    prepared: &PreparedPresentation<'_>,
    palette: Palette,
    motion: bool,
) {
    let groups = prepared.families.as_slice();
    let Some(first) = groups.first() else {
        return;
    };

    let (layout, offset) = match prepared.state.presentation.publication_layout {
        PublicationLayout::Compact => ("compact", COMPACT_ICON_OFFSET),
        PublicationLayout::Detailed => ("detailed", FAMILY_HEADING_OFFSET),
        PublicationLayout::Legacy => return,
    };

    let top = first.group.y / prepared.policy.scale - offset;
    let view = View {
        prepared,
        palette,
        motion,
    };

    let _ = write!(
        output,
        r#"<g data-module="publications" data-layout="{layout}">"#
    );

    view.heading(output, groups, top);

    for family in groups {
        let group = family.group;
        let _ = write!(
            output,
            "<g data-node-id=\"{}\" data-node-kind=\"publication\" data-domain=\"{}\" \
             role=\"group\" aria-label=\"{}\">",
            xml(&group.id),
            xml(group.domain.as_deref().unwrap_or_default()),
            xml(&group.label)
        );

        if prepared.state.presentation.publication_layout == PublicationLayout::Compact {
            view.compact(output, family, top);
        } else {
            view.detailed(output, family);
        }

        output.push_str("</g>");
    }

    output.push_str("</g>");
}

/// Borrow shared indexes across the header, family cards and package rows.
struct View<'a> {
    prepared: &'a PreparedPresentation<'a>,
    palette: Palette,
    motion: bool,
}

impl<'a> View<'a> {
    /// Count only visible entries, reporting planned members separately.
    fn heading(&self, output: &mut String, groups: &[Family<'a>], top: f32) {
        let count = groups
            .iter()
            .map(|family| family.members.len())
            .sum::<usize>();

        let planned = groups
            .iter()
            .map(|family| family.plans().len())
            .sum::<usize>();

        let suffix = if count == 1 { "" } else { "S" };
        let title = format!("NUGET / {count} PUBLISHED PACKAGE{suffix}");

        path(
            output,
            &format!("M64 {top}H1736"),
            self.palette.grid,
            ".55",
            "",
        );
        Label::mono(16.0, self.palette.quiet).draw(output, 64.0, top + 44.0, &title, 800.0);

        let mut pending = groups.iter().filter(|family| !family.plans().is_empty());
        let Some(family) = pending.next() else {
            return;
        };

        // Multiple planned families share one total. Attributing it to the first would
        // incorrectly advertise all future packages under one project.
        let (caption, accent) = if pending.next().is_some() {
            (format!("{planned} PLANNED"), self.palette.quiet)
        } else {
            let short = family
                .group
                .surface_label
                .rsplit('.')
                .next()
                .unwrap_or_default();

            (
                format!("{} / {planned} PLANNED", short.to_uppercase()),
                self.accent(family),
            )
        };

        Label::mono(16.0, accent)
            .end()
            .draw(output, 1736.0, top + 44.0, &caption, 800.0);
    }

    /// A publication may emphasize a different part of a multicolor project identity.
    fn accent(&self, family: &Family<'a>) -> &'a str {
        if let Some(color) = family
            .group
            .family_info
            .as_deref()
            .and_then(|info| info.accent.as_ref())
        {
            return icons::themed(color, self.palette.theme);
        }

        family
            .project
            .and_then(|project| Some((project, self.icon(project.icon.as_deref()?)?)))
            .map_or(self.palette.blue, |(node, icon)| {
                icons::accent(node, icon, self.palette)
            })
    }

    fn icon(&self, key: &str) -> Option<&'a IconDefinition> {
        resolve_icon(&self.prepared.state.icons, key)
    }

    /// Only typed package observations may supply a version.
    fn version(&self, package: &Node) -> Option<&'a str> {
        self.prepared
            .packages
            .get(&package.label)?
            .version
            .as_deref()
            .filter(|version| !version.trim().is_empty())
    }

    /// The instance name identifies this occurrence, even when every badge uses one motif.
    fn motif(&self, output: &mut String, node: &Node, id: &str, key: &str, radius: f32) {
        let Some(icon) = self.icon(key) else {
            return;
        };

        icons::render_instance(
            output,
            node,
            id,
            (key, icon),
            radius,
            self.palette,
            self.motion,
        );
    }
}

/// Text roles select the fitting policy and expose layout bounds to browser checks.
enum LabelKind {
    Title,
    Mono,
    Summary,
    Badge { right: f32 },
}

/// A constrained label avoids spilling long package identifiers into the neighboring column.
struct Label<'a> {
    size: f32,
    color: &'a str,
    weight: u16,
    kind: LabelKind,
    end: bool,
}

impl<'a> Label<'a> {
    fn new(size: f32, color: &'a str, weight: u16) -> Self {
        Self {
            size,
            color,
            weight,
            kind: LabelKind::Title,
            end: false,
        }
    }

    fn mono(size: f32, color: &'a str) -> Self {
        Self {
            kind: LabelKind::Mono,
            ..Self::new(size, color, 500)
        }
    }

    fn summary(size: f32, color: &'a str) -> Self {
        Self {
            kind: LabelKind::Summary,
            ..Self::new(size, color, 400)
        }
    }

    fn badge(size: f32, color: &'a str, right: f32) -> Self {
        Self {
            kind: LabelKind::Badge { right },
            ..Self::new(size, color, 500)
        }
    }

    fn end(self) -> Self {
        Self { end: true, ..self }
    }

    /// Reserve a bounded width for long names without changing the accessible text.
    fn draw(&self, output: &mut String, x: f32, y: f32, value: &str, width: f32) {
        let anchor = if self.end { "end" } else { "start" };
        let _ = write!(
            output,
            "<text x=\"{x}\" y=\"{y}\" text-anchor=\"{anchor}\" font-size=\"{}\" \
             font-weight=\"{}\" fill=\"{}\"",
            self.size, self.weight, self.color
        );

        let advance = match self.kind {
            LabelKind::Mono => {
                output.push_str(" class=\"mono\"");
                value.chars().count() as f32 * self.size * 0.63
            }
            LabelKind::Summary => {
                let _ = write!(output, " data-summary-width=\"{width}\"");
                publication_text_width(value, self.size)
            }
            LabelKind::Badge { right } => {
                let _ = write!(output, " data-badge-end=\"{right}\"");
                publication_text_width(value, self.size)
            }
            LabelKind::Title => publication_text_width(value, self.size),
        };

        // A fallback allowance is a layout budget. Using it as textLength would
        // stretch a shorter line to fill the spare space.
        let required = match self.kind {
            LabelKind::Summary | LabelKind::Badge { .. } => advance * PUBLICATION_FONT_FACTOR,
            _ => advance,
        };

        if required > width {
            let length = advance.min(width);
            let _ = write!(
                output,
                " textLength=\"{length}\" lengthAdjust=\"spacingAndGlyphs\""
            );
        }

        let _ = write!(output, ">{}</text>", xml(value));
    }
}

fn link(output: &mut String, url: Option<&str>, title: &str) -> bool {
    let linked = open_link(output, url);

    if linked {
        let _ = write!(output, "<title>{}</title>", xml(title));
    }

    linked
}

fn end_link(output: &mut String, linked: bool) {
    if linked {
        output.push_str("</a>");
    }
}
