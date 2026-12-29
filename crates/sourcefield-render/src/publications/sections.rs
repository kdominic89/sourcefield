//! Distribution cards are independent of project circles and NuGet release policies.

use std::{collections::BTreeSet, fmt::Write as _};

use sourcefield_core::{
    Provider, PublicationRow, PublicationSection, SECTION_GROUP, SECTION_HEADING,
    SECTION_WRAP_STEP, SectionMode,
};

use super::{Label, LabelKind, Palette, PreparedPresentation, end_link, path, xml};
use crate::{Footer, open_named_link, safe_link};

/// Shared headings and measured breaks for all three SVG variants.
pub(crate) struct Section<'a> {
    source: &'a PublicationSection,
    caption: String,
    height: f32,
    blocks: Vec<Block<'a>>,
}

struct Block<'a> {
    heading: Option<(&'a str, String)>,
    lines: Vec<(&'a [PublicationRow], f32)>,
}

/// Selectors can repeat a member. Plans and eligible observations have separate counts.
fn with_plans(mut title: String, rows: &[PublicationRow]) -> String {
    let plans = rows
        .iter()
        .filter(|row| row.status == "planned")
        .map(|row| row.name.as_str())
        .collect::<BTreeSet<_>>()
        .len();

    if plans > 0 {
        let _ = write!(title, " / {plans} PLANNED");
    }

    title
}

fn block_heading(provider: Provider, rows: &[PublicationRow]) -> String {
    let name = match rows[0].group.as_str() {
        "" => "Other",
        name => name,
    };
    let published = provider.published_count(rows);

    with_plans(format!("{name} / {published}"), rows)
}

/// Preserve the order and membership established by Core, including planned-only sections.
pub(crate) fn sections(sources: &[PublicationSection]) -> Vec<Section<'_>> {
    sources
        .iter()
        .filter(|source| !source.rows.is_empty())
        .map(|source| {
            let title = format!(
                "{} / {} {}",
                source.provider.label().to_uppercase(),
                source.count,
                source.unit()
            );
            let blocks = source
                .blocks()
                .map(|rows| Block {
                    heading: matches!(source.layout, SectionMode::Grouped)
                        .then(|| (rows[0].group.as_str(), block_heading(source.provider, rows))),
                    lines: rows
                        .chunks(source.columns())
                        .map(|line| (line, source.layout.line_height(line)))
                        .collect(),
                })
                .collect();

            Section {
                source,
                caption: with_plans(title, &source.rows),
                height: source.height(),
                blocks,
            }
        })
        .collect()
}

/// Work back from the measured footer to preserve existing graph and NuGet coordinates.
pub(crate) fn render_sections(
    output: &mut String,
    prepared: &PreparedPresentation<'_>,
    palette: Palette,
) {
    if prepared.sections.is_empty() {
        return;
    }

    let footer = prepared.policy.footer_offset
        + match prepared.policy.footer {
            Footer::Personal(_) => 1337.0,
            Footer::Organization => 1455.0,
        };
    let mut top = footer
        - prepared
            .sections
            .iter()
            .map(|section| section.height)
            .sum::<f32>();

    let _ = write!(
        output,
        "<style>[data-member]:focus rect,[data-member] a:focus rect,\
         [data-member] a:hover rect{{stroke:{};stroke-width:3}}</style>",
        palette.purple
    );

    for section in &prepared.sections {
        section.draw(output, palette, top);
        top += section.height;
    }
}

impl Section<'_> {
    fn draw(&self, output: &mut String, palette: Palette, top: f32) {
        let section = self.source;
        let mode = match section.layout {
            SectionMode::Compact | SectionMode::Auto => "compact",
            SectionMode::Grouped => "grouped",
            SectionMode::Detailed => "detailed",
        };
        let _ = write!(
            output,
            concat!(
                r#"<g data-module="distribution" data-section-id="{}" data-provider="{}" "#,
                r#"data-layout="{}" data-domain="{}" role="group" aria-label="{} / {}">"#
            ),
            xml(&section.id),
            section.provider.as_str(),
            mode,
            xml(&section.domain),
            xml(&section.label),
            xml(&self.caption)
        );

        path(output, &format!("M64 {top}H1736"), palette.grid, ".55", "");
        Label::new(26.0, palette.text, 650)
            .kind(LabelKind::SectionTitle)
            .draw(output, 64.0, top + 46.0, &section.label, 912.0);
        Label::mono(17.0, palette.blue).end().draw(
            output,
            1736.0,
            top + 46.0,
            &self.caption,
            718.0,
        );

        let mut y = top + SECTION_HEADING;
        for block in &self.blocks {
            if let Some((group, heading)) = &block.heading {
                let _ = write!(
                    output,
                    r#"<g data-group="{}" role="group" aria-label="{}">"#,
                    xml(group),
                    xml(heading)
                );
                Label::mono(17.0, palette.purple).draw(output, 64.0, y + 26.0, heading, 1672.0);
                y += SECTION_GROUP;
            }

            for &(rows, height) in &block.lines {
                for (column, row) in rows.iter().enumerate() {
                    let x = 64.0 + column as f32 * 562.0;
                    let card = Card {
                        x,
                        y,
                        height: height - 8.0,
                        palette,
                        section,
                    };
                    card.draw(output, row);
                }

                y += height;
            }

            if block.heading.is_some() {
                output.push_str("</g>");
            }
        }

        output.push_str("</g>");
    }
}

struct Card<'a> {
    x: f32,
    y: f32,
    height: f32,
    palette: Palette,
    section: &'a PublicationSection,
}

impl Card<'_> {
    /// The hit area, visible identity, selector and status all belong to the same anchor.
    fn draw(&self, output: &mut String, row: &PublicationRow) {
        let label = if row.label == row.name {
            ""
        } else {
            &row.label
        };
        let release = caption(&[&row.selector, &row.version]);
        let status = caption(&[
            &row.status,
            if row.verified { "verified" } else { "" },
            if row.deprecated { "deprecated" } else { "" },
        ]);
        let name = caption(&[
            self.section.provider.as_str(),
            label,
            &row.name,
            &release,
            &status,
        ]);
        let url = safe_link(row.url.as_deref())
            .filter(|_| matches!(row.status.as_str(), "live" | "fallback"));
        let focus = if url.is_none() {
            r#" tabindex="0""#
        } else {
            ""
        };
        let _ = write!(
            output,
            concat!(
                r#"<g data-member="{}" data-selector="{}" data-status="{}" "#,
                r#"role="group" aria-label="{}"{}>"#
            ),
            xml(&row.name),
            xml(&row.selector),
            xml(&row.status),
            xml(&name),
            focus
        );

        let linked = open_named_link(output, url, Some(&name));
        let p = self.palette;
        let detailed = matches!(self.section.layout, SectionMode::Detailed);
        let width = if detailed { 1672.0 } else { 548.0 };
        let left = self.x + 16.0;
        let right = self.x + width - 16.0;
        let accent = match row.status.as_str() {
            "live" if !row.deprecated => p.mint,
            "planned" => p.muted,
            _ => p.amber,
        };

        let _ = write!(
            output,
            r#"<rect x="{}" y="{}" width="{width}" height="{}" rx="10" fill="{}" stroke="{}"/>"#,
            self.x, self.y, self.height, p.surface, p.grid
        );

        if !label.is_empty() {
            let budget = if detailed { 964.0 } else { 244.0 };
            Label::new(17.0, p.text, 600)
                .kind(LabelKind::SectionTitle)
                .draw(output, left, self.y + 21.0, label, budget);
        }

        let (names, releases) = self.section.layout.text_columns();
        let name_y = self.y + if detailed { 53.0 } else { 43.0 };
        let bottom = wrapped(output, left, name_y, &row.name, names, p.text);
        let (x, y) = if detailed {
            (right - 586.0, name_y)
        } else {
            (left, bottom + SECTION_WRAP_STEP)
        };

        if !release.is_empty() {
            wrapped(output, x, y, &release, releases, accent);
        }

        Label::mono(14.0, p.muted)
            .end()
            .draw(output, right, self.y + 21.0, &status, 258.0);
        end_link(output, linked);
        output.push_str("</g>");
    }
}

/// Preserve exact textContent across visual breaks, including long digests and scoped IDs.
fn wrapped(
    output: &mut String,
    x: f32,
    mut y: f32,
    mut value: &str,
    columns: usize,
    color: &str,
) -> f32 {
    let _ = write!(
        output,
        r#"<text x="{x}" y="{y}" class="mono" font-size="15" fill="{color}">"#
    );

    if value.chars().count() <= columns {
        let _ = write!(output, "{}</text>", xml(value));

        return y;
    }

    while let Some((index, _)) = value.char_indices().nth(columns) {
        let (line, rest) = value.split_at(index);
        let _ = write!(output, r#"<tspan x="{x}" y="{y}">{}</tspan>"#, xml(line));
        y += SECTION_WRAP_STEP;
        value = rest;
    }

    let _ = write!(
        output,
        r#"<tspan x="{x}" y="{y}">{}</tspan></text>"#,
        xml(value)
    );

    y
}

fn caption(parts: &[&str]) -> String {
    let mut result = String::new();

    for part in parts.iter().filter(|part| !part.is_empty()) {
        if !result.is_empty() {
            result.push_str(" / ");
        }

        result.push_str(part);
    }

    result
}
