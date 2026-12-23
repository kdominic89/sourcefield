//! Project observed release lines into compact family cards and detailed package rows.

use std::{borrow::Cow, fmt::Write as _};

use sourcefield_core::{
    COMPACT_RELEASE_STEP, COMPACT_TEXT_WIDTH, DETAILED_RELEASE_STEP, Node, PUBLICATION_FONT_FACTOR,
    ReleaseLine, normalized_version, stable_version, validate_package_link,
};

use super::{Coverage, Family, Label, LabelKind, View, link};
use crate::open_named_link;

const COUNT_END: f32 = 394.0;
const COUNT_SIZE: f32 = 17.0;
const TITLE_GAP: f32 = 15.0;
const VERSION_INSET: f32 = 23.0;

/// One active major with a package link only when every represented member agrees.
pub(super) struct Reading<'a> {
    version: Cow<'a, str>,
    framework: String,
    url: Option<String>,
    planned: bool,
}

impl<'a> Reading<'a> {
    /// Compare only the published members of this projection. Planned adapters do not
    /// veto an observed version, and an absent member must never imply consensus.
    pub(super) fn project(
        lines: &'a [ReleaseLine],
        members: &[&Node],
        primary: Option<&Node>,
        planned: bool,
    ) -> Vec<Self> {
        lines
            .iter()
            .map(|line| {
                let coverage = Coverage::measure(members, |member| line.version(&member.label));
                let major = line.major;
                let mut url = None;
                let version = match coverage {
                    _ if planned && lines.len() == 1 => Cow::Borrowed("Planned"),
                    _ if planned => Cow::Owned(format!("{major}.x planned")),
                    Coverage::Missing => Cow::Owned(format!("{major}.x missing")),
                    Coverage::Partial => Cow::Owned(format!("{major}.x partial")),
                    Coverage::Mixed => Cow::Owned(format!("{major}.x mixed")),
                    Coverage::Common(value) => {
                        url = primary.and_then(|node| version_url(node, value, major));

                        Cow::Borrowed(value)
                    }
                };

                Self {
                    version,
                    framework: line.framework_label(),
                    url,
                    planned,
                }
            })
            .collect()
    }

    /// Keep spoken observations in the same order as their visible major rows.
    pub(super) fn describe(rows: &[Self], mut label: String) -> String {
        for row in rows {
            let _ = write!(label, ", {} for {}", row.version, row.framework);
        }

        label
    }
}

/// A detached state might bypass config validation. Only canonical NuGet package URLs
/// and normalized stable versions can become version-specific destinations.
fn version_url(node: &Node, version: &str, major: u32) -> Option<String> {
    let parts = stable_version(version)?;
    let url = node.url.as_deref()?;

    if parts[0] != major || normalized_version(parts) != version {
        return None;
    }

    validate_package_link(&node.label, url).ok()?;
    let base = url.trim_end_matches('/');

    Some(format!("{base}/{version}/"))
}

/// Shared across all theme and motion variants of one prepared presentation.
pub(super) struct Card<'a> {
    pub(super) accessible: String,
    count: String,
    rows: Vec<Reading<'a>>,
}

impl<'a> Card<'a> {
    pub(super) fn prepare(family: &Family<'a>) -> Option<Box<Self>> {
        if family.lines.is_empty() {
            return None;
        }

        let mut count = String::new();
        family.append_count(&mut count);

        let rows = Reading::project(
            family.lines,
            &family.members,
            family.primary(),
            family.members.is_empty() && !family.plans().is_empty(),
        );

        let accessible = Reading::describe(&rows, format!("{}, {count}", family.group.label));

        Some(Box::new(Self {
            accessible,
            count,
            rows,
        }))
    }

    fn count_width(&self) -> f32 {
        (Label::mono_width(&self.count, COUNT_SIZE) * PUBLICATION_FONT_FACTOR).min(200.0)
    }

    /// Leave room for the package count even when the heading is unusually long.
    pub(super) fn title_width(&self) -> f32 {
        COUNT_END - self.count_width() - TITLE_GAP
    }
}

impl View<'_> {
    /// Move the count to the heading, freeing the previous caption for active lines.
    pub(super) fn release_card(
        &self,
        output: &mut String,
        family: &Family<'_>,
        card: &Card<'_>,
        x: f32,
        y: f32,
    ) {
        output.push_str("<g data-section=\"release-lines\">");
        let primary = family.primary();
        let linked = primary.is_some_and(|node| link(output, node.url.as_deref(), &node.label));

        if !linked {
            output.push_str("<g>");
        }

        Label::new(COUNT_SIZE, self.palette.muted, 500)
            .kind(LabelKind::ReleaseCount)
            .end()
            .draw(
                output,
                x + COUNT_END,
                y - 1.0,
                &card.count,
                card.count_width(),
            );

        output.push_str(if linked { "</a>" } else { "</g>" });
        self.release_rows(
            output,
            family,
            &family.group.label,
            &card.rows,
            [x, y + 33.0],
        );
        output.push_str("</g>");
    }

    /// Render discrete release links as siblings of the package link to avoid nested anchors.
    pub(super) fn release_rows(
        &self,
        output: &mut String,
        family: &Family<'_>,
        name: &str,
        rows: &[Reading<'_>],
        [x, y]: [f32; 2],
    ) {
        let compact = family.card.is_some();
        let step = if compact {
            COMPACT_RELEASE_STEP
        } else {
            DETAILED_RELEASE_STEP
        };

        let accent = self.accent(family);

        if rows.len() > 1 {
            let _ = write!(
                output,
                "<path d=\"M{} {}v{}\" stroke=\"{accent}\" stroke-width=\"1.6\" \
                 stroke-opacity=\".55\"/>",
                x + 6.0,
                y - 3.0,
                (rows.len() - 1) as f32 * step - 10.0
            );
        }

        for (index, row) in rows.iter().enumerate() {
            let base = y + index as f32 * step;
            let linked = row.url.as_deref().is_some_and(|url| {
                let label = format!("{name} {} for {}", row.version, row.framework);

                open_named_link(output, Some(url), Some(&label))
            });

            if !linked {
                output.push_str("<g>");
            }

            let (fill, dash) = if row.planned {
                ("none", " stroke-dasharray=\"4.4 2.2\"")
            } else {
                (accent, "")
            };

            let _ = write!(
                output,
                "<circle cx=\"{}\" cy=\"{}\" r=\"4.2\" fill=\"{fill}\" stroke=\"{accent}\" \
                 stroke-width=\"1.6\"{dash}/>",
                x + 6.0,
                base - 7.0
            );

            // Keep the approved short-version geometry while sharing the available width
            // between long numeric versions and large target framework sets.
            let size = if compact { 20.0 } else { 16.0 };
            let advance = Label::mono_width(&row.version, size);
            let width = advance.clamp(92.0, 186.0);
            let divider = x + VERSION_INSET + width + 16.0;

            Label::new(size, accent, 600)
                .kind(LabelKind::ReleaseVersion)
                .draw(output, x + VERSION_INSET, base, &row.version, width);

            let _ = write!(
                output,
                "<path d=\"M{divider} {}h24\" stroke=\"{accent}\" stroke-opacity=\".48\" \
                 stroke-width=\"1.6\" stroke-linecap=\"round\"/>",
                base - 7.0
            );

            let framework_size = if compact { 19.0 } else { 16.0 };
            let remaining = COMPACT_TEXT_WIDTH - VERSION_INSET - width - 56.0;

            Label::new(framework_size, self.palette.text, 500)
                .kind(LabelKind::ReleaseFramework)
                .draw(output, divider + 40.0, base, &row.framework, remaining);

            output.push_str(if linked { "</a>" } else { "</g>" });
        }
    }
}
