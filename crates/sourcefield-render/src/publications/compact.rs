//! Compact family summaries retain links only for observed or explicitly published members.

use std::fmt::Write as _;

use sourcefield_core::{
    COMPACT_FAMILY_RADIUS, COMPACT_ICON_OFFSET, COMPACT_TEXT_WIDTH, FAMILY_SUMMARY_COLUMNS,
    badge_positions, wrapped_lines,
};

use super::{Family, Label, View, end_link, link, path};

impl<'a> View<'a> {
    /// Keep a family in one card regardless of the number of registered adapters.
    pub(super) fn compact(&self, output: &mut String, family: &Family<'a>, top: f32) {
        let group = family.group;
        let scale = self.prepared.policy.scale;
        let center = group.x / scale;
        let x = center + 72.0;
        let y = group.y / scale + 4.0;
        let accent = self.accent(family);

        if y > top + COMPACT_ICON_OFFSET + 5.0 {
            let rule = format!("M{} {}h520", center - 50.0, y - 90.0);
            path(output, &rule, self.palette.grid, ".39", "");
        }

        let linked = link(output, group.url.as_deref(), &group.label);
        let _ = write!(
            output,
            "<g transform=\"translate({center} {})\" aria-hidden=\"true\">",
            y - 4.0
        );

        if let Some(project) = family.project
            && let Some(key) = project.icon.as_deref()
        {
            self.motif(output, project, &group.id, key, COMPACT_FAMILY_RADIUS);
        } else {
            let _ = write!(
                output,
                "<circle r=\"{COMPACT_FAMILY_RADIUS}\" fill=\"none\" \
                 stroke=\"{accent}\" stroke-dasharray=\"3 8\"/>"
            );
        }

        output.push_str("</g>");
        Label::new(27.0, self.palette.text, 650).draw(
            output,
            x,
            y - 40.0,
            &group.surface_label,
            COMPACT_TEXT_WIDTH,
        );
        end_link(output, linked);

        let primary = family
            .members
            .iter()
            .find(|member| member.label.eq_ignore_ascii_case(&group.label))
            .or_else(|| family.members.first());

        let linked = primary.is_some_and(|node| link(output, node.url.as_deref(), &node.label));

        Label::mono(17.0, accent).draw(
            output,
            x,
            y - 9.0,
            &self.caption(family),
            COMPACT_TEXT_WIDTH,
        );
        end_link(output, linked);

        let mut baseline = y + 21.0;

        for line in wrapped_lines(&group.summary, FAMILY_SUMMARY_COLUMNS) {
            Label::summary(18.0, self.palette.muted).draw(
                output,
                x,
                baseline,
                line,
                COMPACT_TEXT_WIDTH,
            );
            baseline += 22.0;
        }

        self.badges(output, family, x, baseline + 8.0);
    }

    /// Show one common version only when every published member has the same observation.
    fn caption(&self, family: &Family<'_>) -> String {
        let count = family.members.len();
        let plans = family.plans().len();

        if count == 0 {
            return match plans {
                0 => "0 packages".to_string(),
                1 => "1 package planned".to_string(),
                _ => format!("{plans} packages planned"),
            };
        }

        let mut caption = String::new();
        let mut versions = family.members.iter().map(|member| self.version(member));
        let first = versions.next().flatten();
        let mut mixed = false;
        let mut missing = first.is_none();

        for version in versions {
            missing |= version.is_none();
            mixed |= version != first;
        }

        if let Some(version) = first.filter(|_| !missing) {
            caption.push_str(if mixed { "Mixed versions" } else { version });
            caption.push_str(" / ");
        }

        let suffix = if count == 1 { "" } else { "s" };
        let _ = write!(caption, "{count} package{suffix}");

        if plans != 0 {
            let _ = write!(caption, " / {plans} planned");
        }

        caption
    }

    /// Resolve badge links only against the published members of their own family.
    fn badges(&self, output: &mut String, family: &Family<'a>, x: f32, y: f32) {
        let group = family.group;
        let Some(info) = group.family_info.as_deref() else {
            return;
        };

        let positions = badge_positions(&info.badges);

        for (index, (badge, (dx, dy, width))) in info.badges.iter().zip(positions).enumerate() {
            let target = badge
                .package
                .as_ref()
                .and_then(|id| family.members.iter().find(|member| member.label == *id));

            let linked =
                target.is_some_and(|member| link(output, member.url.as_deref(), &member.label));

            let baseline = y + dy;
            let (inset, size) = badge.text_metrics();
            let left = x + dx;

            if let Some(key) = &badge.icon {
                let _ = write!(
                    output,
                    "<g transform=\"translate({} {})\" aria-hidden=\"true\">",
                    left + 11.6,
                    baseline - 5.4
                );

                let id = format!("badge:{index}:{}", group.id);
                self.motif(output, group, &id, key, 13.6);
                output.push_str("</g>");
            }

            let color = if badge.icon.is_some() {
                self.palette.muted
            } else {
                self.accent(family)
            };

            Label::badge(size, color, x + COMPACT_TEXT_WIDTH).draw(
                output,
                left + inset,
                baseline,
                &badge.label,
                width,
            );
            end_link(output, linked);
        }
    }
}
