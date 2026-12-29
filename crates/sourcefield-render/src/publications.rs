//! Two projections of the same visible family inventory and observed versions.

use std::{collections::BTreeMap, fmt::Write as _};

use sourcefield_core::{
    COMPACT_ICON_OFFSET, EdgeKind, FAMILY_HEADING_OFFSET, IconDefinition, Node, NodeKind,
    PUBLICATION_FONT_FACTOR, PlannedPackage, ProfileState, PublicationLayout, ReleaseLine,
    compact_release_extra, publication_text_width, resolve_icon,
};

use super::{Palette, PreparedPresentation, icons, open_link, path, xml};

mod compact;
mod detailed;
mod releases;
mod sections;

pub(super) use sections::{Section, render_sections, sections};

#[cfg(test)]
mod section_tests;

#[cfg(test)]
mod tests;

/// Distinguish incomplete observations from disagreement across a family's providers.
enum Coverage<'a> {
    Missing,
    Partial,
    Mixed,
    Common(&'a str),
}

impl<'a> Coverage<'a> {
    /// Evaluate a release policy line and an unversioned caption by the same rule.
    fn measure(members: &[&Node], lookup: impl Fn(&Node) -> Option<&'a str>) -> Self {
        let mut observed = members.iter().filter_map(|member| lookup(member));
        let Some(first) = observed.next() else {
            return Self::Missing;
        };

        let mut seen = 1;
        let mut mixed = false;

        for version in observed {
            seen += 1;
            mixed |= version != first;
        }

        if seen < members.len() {
            Self::Partial
        } else if mixed {
            Self::Mixed
        } else {
            Self::Common(first)
        }
    }
}

/// One family borrows its graph identities. Plans never masquerade as package nodes.
pub(super) struct Family<'a> {
    group: &'a Node,
    project: Option<&'a Node>,
    members: Vec<&'a Node>,
    lines: &'a [ReleaseLine],
    compact_shift: f32,
    card: Option<Box<releases::Card<'a>>>,
}

impl Family<'_> {
    /// Prefer the package matching the repository label, then its first published member.
    fn primary(&self) -> Option<&Node> {
        self.members
            .iter()
            .copied()
            .find(|member| member.label.eq_ignore_ascii_case(&self.group.label))
            .or_else(|| self.members.first().copied())
    }

    /// Counts refer to package IDs. The line itself carries the planned status on a
    /// planned-only card, while the fallback caption has to supply it explicitly.
    fn append_count(&self, output: &mut String) {
        let planned = self.plans().len();
        let published = self.members.len();
        let total = if published == 0 { planned } else { published };
        let suffix = if total == 1 { "" } else { "s" };
        let _ = write!(output, "{total} package{suffix}");

        if planned > 0 && published > 0 {
            let _ = write!(output, " / {planned} planned");
        } else if planned > 0 && self.lines.is_empty() {
            output.push_str(" planned");
        }
    }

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
            lines: state.publication_lines(group),
            compact_shift: 0.0,
            card: None,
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

    if state.presentation.publication_layout == PublicationLayout::Compact {
        // Core centers the artwork across the whole row. Undo only the center shift for
        // text baselines so neighboring titles stay aligned across mixed line counts.
        for row in groups.chunks_mut(3) {
            let count = row
                .iter()
                .map(|family| family.lines.len())
                .max()
                .unwrap_or_default();

            for family in row {
                family.compact_shift = compact_release_extra(count) / 2.0;
                family.card = releases::Card::prepare(family);
            }
        }
    }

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

    let top = first.group.y / prepared.policy.scale - offset - first.compact_shift;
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
            xml(family
                .card
                .as_ref()
                .map_or(&group.label, |card| &card.accessible))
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

// Bold release headings can exceed the regular fallback allowance in Verdana.
// Reserve extra width for the 650 weight without stretching labels that already fit.
const RELEASE_TITLE_FONT_FACTOR: f32 = 1.35;

/// Text roles select the fitting policy and expose layout bounds to browser checks.
enum LabelKind {
    Title,
    Mono,
    Summary,
    Badge { right: f32 },
    SectionTitle,
    ReleaseTitle,
    ReleaseCount,
    ReleaseVersion,
    ReleaseFramework,
}

impl LabelKind {
    /// Browser checks compare measured text bounds with the actual design-space budgets.
    fn attributes(&self, output: &mut String, x: f32, width: f32) {
        match self {
            Self::ReleaseTitle => {
                let _ = write!(
                    output,
                    r#" data-part="release-title" data-title-end="{}""#,
                    x + width
                );
            }
            Self::ReleaseCount => {
                let _ = write!(
                    output,
                    r#" data-part="count" data-count-start="{}""#,
                    x - width
                );
            }
            Self::ReleaseVersion => output.push_str(r#" data-part="version""#),
            Self::ReleaseFramework => {
                let _ = write!(
                    output,
                    r#" data-part="framework" data-framework-end="{}""#,
                    x + width
                );
            }
            Self::Summary => {
                let _ = write!(output, r#" data-summary-width="{width}""#);
            }
            Self::Badge { right } => {
                let _ = write!(output, r#" data-badge-end="{right}""#);
            }
            Self::Mono | Self::Title | Self::SectionTitle => {}
        }
    }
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

    /// Share the same monospaced width budget with columns that depend on the label.
    fn mono_width(value: &str, size: f32) -> f32 {
        value.chars().count() as f32 * size * 0.63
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

    fn kind(self, kind: LabelKind) -> Self {
        Self { kind, ..self }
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

        self.kind.attributes(output, x, width);

        let advance = match self.kind {
            LabelKind::Mono | LabelKind::ReleaseCount | LabelKind::ReleaseVersion => {
                output.push_str(" class=\"mono\"");
                Self::mono_width(value, self.size)
            }
            _ => publication_text_width(value, self.size),
        };

        // A fallback allowance is a layout budget. Using it as textLength would
        // stretch a shorter line to fill the spare space.
        let required = match self.kind {
            LabelKind::ReleaseTitle | LabelKind::SectionTitle => {
                advance * RELEASE_TITLE_FONT_FACTOR
            }
            LabelKind::Summary | LabelKind::Badge { .. } | LabelKind::ReleaseFramework => {
                advance * PUBLICATION_FONT_FACTOR
            }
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
