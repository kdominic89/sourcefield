//! Every visible package gets a row. Planned rows have no graph ID or registry URL.

use std::fmt::Write as _;

use sourcefield_core::{
    DETAILED_PACKAGE_RADIUS, DETAILED_RELEASE_STEP, FIRST_PACKAGE_OFFSET, Node,
    PACKAGE_DETAIL_STEP, PACKAGE_SUMMARY_COLUMNS, package_summary_extra, wrapped_lines,
};

use super::{Family, Label, View, end_link, link, path, releases::Reading, xml};

/// Borrow content directly from graph nodes or future package declarations.
struct Row<'a> {
    name: &'a str,
    label: &'a str,
    description: &'a str,
    node: Option<&'a Node>,
    center: [f32; 2],
}

impl<'a> View<'a> {
    /// Place real members at their graph centers, then append unlinked planned rows.
    pub(super) fn detailed(&self, output: &mut String, family: &Family<'a>) {
        let group = family.group;
        let scale = self.prepared.policy.scale;
        let x = group.x / scale;
        let y = group.y / scale;
        let planned_only = family.members.is_empty() && !family.plans().is_empty();
        let accent = self.accent(family);
        let linked = link(output, group.url.as_deref(), &group.label);
        let width = if planned_only { 338.0 } else { 500.0 };

        Label::new(22.0, accent, 600).draw(output, x - 35.0, y, &group.label, width);
        end_link(output, linked);

        if planned_only {
            Label::mono(14.0, self.palette.muted).end().draw(
                output,
                x + 461.0,
                y - 1.0,
                "NOT YET ON NUGET",
                148.0,
            );
        }

        let mut previous = None;
        let mut next = y + FIRST_PACKAGE_OFFSET;
        let step = PACKAGE_DETAIL_STEP + family.lines.len() as f32 * DETAILED_RELEASE_STEP;

        for (index, member) in family.members.iter().enumerate() {
            let row = Row {
                name: &member.label,
                label: &member.surface_label,
                description: &member.summary,
                node: Some(member),
                center: [member.x / scale, member.y / scale],
            };

            self.row(output, family, index, &row, previous);
            previous = Some(row.center[1]);
            next = row.center[1] + step + package_summary_extra(row.description);
        }

        for (index, plan) in family.plans().iter().enumerate() {
            let row = Row {
                name: &plan.id,
                label: &plan.label,
                description: &plan.summary,
                node: None,
                center: [x, next],
            };

            self.row(output, family, family.members.len() + index, &row, previous);
            previous = Some(next);
            next += step + package_summary_extra(row.description);
        }
    }

    /// Alternate fallback rings while retaining authored motion for custom artwork.
    fn row(
        &self,
        output: &mut String,
        family: &Family<'a>,
        index: usize,
        row: &Row<'_>,
        previous: Option<f32>,
    ) {
        let [x, y] = row.center;
        let accent = self.accent(family);

        if let Some(last) = previous {
            let line = format!(
                "M{x} {}V{}",
                last + DETAILED_PACKAGE_RADIUS,
                y - DETAILED_PACKAGE_RADIUS
            );

            path(output, &line, accent, ".4", "package-connector");
        }

        let _ = write!(
            output,
            "<g class=\"package\" data-package-row=\"{index}\" role=\"group\" "
        );

        let releases = Reading::project(
            family.lines,
            row.node.as_slice(),
            row.node,
            row.node.is_none(),
        );

        let details = Reading::describe(&releases, String::new());

        if let Some(node) = row.node {
            let _ = write!(
                output,
                "data-node-id=\"{}\" data-node-kind=\"package\" data-domain=\"{}\" \
                 tabindex=\"0\" aria-label=\"{} on NuGet{}\">",
                xml(&node.id),
                xml(node.domain.as_deref().unwrap_or_default()),
                xml(row.name),
                xml(&details)
            );
        } else {
            let _ = write!(
                output,
                "data-planned=\"true\" data-package-id=\"{}\" aria-label=\"{} (planned){}\">\
                 <title>{} (planned)</title>",
                xml(row.name),
                xml(row.name),
                xml(&details),
                xml(row.name)
            );
        }

        let linked = row
            .node
            .is_some_and(|node| link(output, node.url.as_deref(), row.name));

        let _ = write!(
            output,
            "<g transform=\"translate({x} {y})\" aria-hidden=\"true\">"
        );

        let key = family
            .group
            .family_info
            .as_deref()
            .and_then(|info| info.package_icons.get(row.name));

        if let Some(key) = key {
            let id = format!("member:{}", row.name);
            self.motif(
                output,
                row.node.unwrap_or(family.group),
                &id,
                key,
                DETAILED_PACKAGE_RADIUS,
            );
        } else {
            let direction = if index.is_multiple_of(2) {
                "rotate"
            } else {
                "rotate reverse"
            };

            let _ = write!(
                output,
                "<g class=\"{direction}\"><circle r=\"{DETAILED_PACKAGE_RADIUS}\" \
                 stroke=\"{accent}\" fill=\"none\" stroke-dasharray=\"2 6\"/></g>"
            );

            path(output, "M0 -12L10 -6V6L0 12L-10 6V-6Z", accent, ".9", "");
        }

        output.push_str("</g>");
        let status = match row.node {
            _ if !releases.is_empty() => None,
            Some(node) => self.version(node),
            None if !family.members.is_empty() => Some("PLANNED"),
            None => None,
        };

        let mut width = 410.0;

        if let Some(value) = status {
            let reserved = (value.chars().count() as f32 * 10.1).min(185.0);
            Label::mono(16.0, accent)
                .end()
                .draw(output, x + 461.0, y - 5.0, value, reserved);
            width -= reserved + 12.0;
        }

        Label::mono(18.0, self.palette.text).draw(output, x + 52.0, y - 5.0, row.label, width);

        for (line, summary) in wrapped_lines(row.description, PACKAGE_SUMMARY_COLUMNS).enumerate() {
            Label::summary(16.5, self.palette.muted).draw(
                output,
                x + 52.0,
                y + 21.0 + line as f32 * 20.0,
                summary,
                416.0,
            );
        }

        end_link(output, linked);

        if !releases.is_empty() {
            let first = y + 21.0 + package_summary_extra(row.description) + DETAILED_RELEASE_STEP;

            output.push_str("<g data-section=\"release-lines\">");
            self.release_rows(output, family, row.name, &releases, [x + 52.0, first]);
            output.push_str("</g>");
        }

        output.push_str("</g>");
    }
}
