//! Measure visible publication families after discovery and before hashing the public state.

use crate::{
    Config, FamilyBadge, OrbitalLabel, ProfileVariant, PublicationConfig, PublicationLayout,
    ValidationError, project_radius, wrapped_lines,
};

/// Family icon radius in design coordinates, shared by graph clamping and SVG.
pub const COMPACT_FAMILY_RADIUS: f32 = 49.0;
/// Radius used for detailed package centers and the ends of their connectors.
pub const DETAILED_PACKAGE_RADIUS: f32 = 30.0;
/// Vertical distance between package centers in dense columns, in design coordinates.
pub const PACKAGE_DETAIL_STEP: f32 = 81.6;
/// Offset between the family heading and its first detailed package.
pub const FIRST_PACKAGE_OFFSET: f32 = 58.0;
/// Offset from the section separator to the first icon center in compact mode.
pub const COMPACT_ICON_OFFSET: f32 = 148.0;
/// Offset from the section separator to the first heading in detailed mode.
pub const FAMILY_HEADING_OFFSET: f32 = 100.0;
/// Height of one provider badge including its row gap.
const BADGE_ROW_HEIGHT: f32 = 34.0;
/// Description width at the compact font size.
pub const FAMILY_SUMMARY_COLUMNS: usize = 45;
/// Description width at the detailed font size.
pub const PACKAGE_SUMMARY_COLUMNS: usize = 52;

/// Additional design pixels for wrapped lines beyond a package's first summary line.
pub fn package_summary_extra(summary: &str) -> f32 {
    wrapped_lines(summary, PACKAGE_SUMMARY_COLUMNS)
        .count()
        .saturating_sub(1) as f32
        * 20.0
}

/// Return badge offsets and widths in the same order used by the SVG and its links.
pub fn badge_positions(badges: &[FamilyBadge]) -> impl Iterator<Item = (f32, f32, f32)> + '_ {
    let mut x = 0.0;
    let mut y = 0.0;

    badges.iter().map(move |badge| {
        let inset = if badge.icon.is_some() { 30.0 } else { 0.0 };
        let width = (inset + badge.label.chars().count() as f32 * 8.1).min(418.0);

        if x + width > 418.0 {
            x = 0.0;
            y += BADGE_ROW_HEIGHT;
        }

        let position = (x, y, width - inset);
        x += width + 15.0;

        position
    })
}

/// Reflow the dynamic variants only. Legacy coordinates and dimensions are a replay contract.
pub(crate) fn layout_publications(config: &mut Config) -> Result<(), ValidationError> {
    let layout = config.presentation.publication_layout;

    if layout.is_legacy() {
        return Ok(());
    }

    let scale = config.render.width as f32 / 1800.0;
    let top = field_bottom(config, scale);
    let mut visible = config
        .publications
        .iter_mut()
        .filter(|group| group.show_in_readme)
        .collect::<Vec<_>>();

    let separator = if visible.is_empty() {
        top
    } else if layout == PublicationLayout::Compact {
        compact(&mut visible, top, scale)
    } else {
        detailed(&mut visible, top, scale)
    };

    let footer = match config.profile.variant {
        ProfileVariant::Personal => 343.0,
        ProfileVariant::Organization => 65.0,
    };

    let height = ((separator + footer) * scale).ceil().max(640.0);

    if !height.is_finite() || height > 100_000.0 {
        return Err(ValidationError::InvalidValue(
            "publication layout exceeds 100000-pixel safety boundary".into(),
        ));
    }

    config.render.height = height as u32;

    // Hidden families still supply interactive graph nodes. Their old authored coordinates
    // can lie outside the new compact canvas and must not affect its measured height.
    for group in config
        .publications
        .iter_mut()
        .filter(|group| !group.show_in_readme)
    {
        group.anchor[1] = group.anchor[1].min(height);

        for package in &mut group.packages {
            if let Some(anchor) = &mut package.anchor {
                anchor[1] = anchor[1].min(height);
            }
        }
    }

    Ok(())
}

/// Derive the separator from actual label baselines, including multiline descriptions.
fn field_bottom(config: &Config, scale: f32) -> f32 {
    let hubs = config.domains.iter().map(|domain| {
        let radius = config.domain_radius(domain);
        let offset = if domain.icon.is_some() {
            let style = OrbitalLabel::hub(domain.kind == "organization");

            radius / scale + style.gap + style.detail_gap
        } else if radius == crate::DOMAIN_RADIUS {
            114.0
        } else {
            radius / scale + 53.0
        };

        domain.anchor[1] / scale + offset
    });

    let projects = config
        .projects
        .iter()
        .filter(|project| project.show_in_readme)
        .map(|project| {
            let (_, prefix, style) = crate::orbital::project_title(config, project);
            let mut y = (project.anchor[1] + project_radius(project)) / scale;
            y += style.map_or(25.0, |label| label.gap);

            if prefix.is_some() {
                y += 26.0;
            }

            let lines = project.summary.lines().count();

            if lines > 0 {
                let step = if style.is_some() { 21.0 } else { 20.0 };
                y += style.map_or(24.0, |label| label.detail_gap) + (lines - 1) as f32 * step;
            }

            if config.render.show_technology_labels {
                y += style.map_or(23.0, |label| label.detail_gap - 1.0);
            }

            y
        });

    let margin = match config.profile.variant {
        ProfileVariant::Personal => 37.0,
        ProfileVariant::Organization => 55.0,
    };

    (hubs.chain(projects).fold(260.0_f32, f32::max) + margin).ceil()
}

/// Keep authored family order, expanding a whole row for wrapped badges and summaries.
fn compact(visible: &mut [&mut PublicationConfig], top: f32, scale: f32) -> f32 {
    let mut y = top + COMPACT_ICON_OFFSET;

    for row in visible.chunks_mut(3) {
        let mut extra = 0.0_f32;

        for (index, group) in row.iter_mut().enumerate() {
            let x = 114.0 + index as f32 * 570.0;
            group.anchor = [x * scale, y * scale];
            let badges = group
                .family_info
                .as_deref()
                .map_or(&[][..], |info| &info.badges);

            let overflow = badge_positions(badges).last().map_or(0.0, |(_, y, _)| y);
            let lines = wrapped_lines(&group.summary, FAMILY_SUMMARY_COLUMNS).count();

            extra = extra.max(overflow + lines.saturating_sub(1) as f32 * 22.0);

            for package in &mut group.packages {
                // Compact cards have one interactive position shared by all members.
                package.anchor = Some(group.anchor);
            }
        }

        y += 172.0 + extra;
    }

    y - 67.0
}

fn member_count(group: &PublicationConfig) -> usize {
    group.packages.len()
        + group
            .family_info
            .as_deref()
            .map_or(0, |info| info.planned.len())
}

/// Balance tall families first. Fixed tie breaking keeps replay independent of hash-map order.
fn detailed(groups: &mut [&mut PublicationConfig], top: f32, scale: f32) -> f32 {
    let mut order = (0..groups.len()).collect::<Vec<_>>();
    order.sort_unstable_by_key(|&i| std::cmp::Reverse((member_count(groups[i]), i)));
    let mut columns: [Vec<usize>; 3] = Default::default();
    let mut loads = [0; 3];

    for i in order {
        let column = (0..3)
            .rev()
            .min_by_key(|&index| loads[index])
            .unwrap_or_default();

        columns[column].push(i);
        loads[column] += 1 + member_count(groups[i]);
    }

    for column in &mut columns {
        column.sort_unstable_by_key(|&i| (!groups[i].packages.is_empty(), i));
    }

    columns.sort_unstable_by_key(|column| column.first().copied().unwrap_or(usize::MAX));
    let max_load = loads.into_iter().max().unwrap_or_default();
    let mut bottom = top;

    for (column, indices) in columns.iter().enumerate() {
        let x = 101.0 + column as f32 * 571.0;
        let load = indices
            .iter()
            .map(|&i| 1 + member_count(groups[i]))
            .sum::<usize>();

        // Short columns can spend their spare height on breathing room between rows.
        let step = if load * 100 <= max_load * 85 {
            102.0
        } else {
            PACKAGE_DETAIL_STEP
        };

        let mut head = top + FAMILY_HEADING_OFFSET;

        for &i in indices {
            let group = &mut groups[i];
            group.anchor = [x * scale, head * scale];
            let mut y = head + FIRST_PACKAGE_OFFSET;
            bottom = bottom.max(head);

            for package in &mut group.packages {
                package.anchor = Some([x * scale, y * scale]);
                y += package_summary_extra(&package.summary);
                bottom = bottom.max(y);
                y += step;
            }

            // Planned members never become graph nodes merely to store a position.
            if let Some(info) = group
                .family_info
                .as_deref()
                .filter(|info| !info.planned.is_empty())
            {
                if !group.packages.is_empty() {
                    y += PACKAGE_DETAIL_STEP - step;
                }

                for plan in &info.planned {
                    y += package_summary_extra(&plan.summary);
                    bottom = bottom.max(y);
                    y += PACKAGE_DETAIL_STEP;
                }
            }

            head = y + 4.0;
        }
    }

    bottom + 78.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PlannedPackage, PublicationFamily};

    fn fixture(layout: PublicationLayout) -> Config {
        let mut config: Config =
            toml::from_str(include_str!("../../../config/profile.toml")).unwrap();

        config.presentation.publication_layout = layout;

        config
    }

    /// Build the three-column distribution without encoding any production account IDs.
    fn groups(config: &Config, sizes: &[usize]) -> Vec<PublicationConfig> {
        sizes
            .iter()
            .map(|&size| {
                let mut group = config.publications[0].clone();
                let package = group.packages[0].clone();
                group.packages = vec![package; size];

                group
            })
            .collect()
    }

    #[test]
    fn four_provider_badges_share_one_line() {
        // Arrange
        let badges = ["MySQL", "PostgreSQL", "SQLite", "SQL Server"].map(|label| FamilyBadge {
            label: label.to_string(),
            icon: Some("provider".into()),
            package: None,
        });

        // Act
        let positions = badge_positions(&badges).collect::<Vec<_>>();

        // Assert
        assert!(positions.iter().all(|(_, y, _)| *y == 0.0));
        assert!(
            positions
                .iter()
                .all(|(x, _, width)| x + width + 30.0 <= 418.0)
        );
    }

    #[test]
    fn wrapped_badges_push_the_next_compact_row_down() {
        // Arrange
        let mut config = fixture(PublicationLayout::Compact);
        config.publications = groups(&config, &[1, 1, 1, 1]);
        config.publications[1].family_info = Some(Box::new(PublicationFamily {
            badges: vec![
                FamilyBadge {
                    label: "a".repeat(64),
                    icon: None,
                    package: None,
                };
                2
            ],
            ..Default::default()
        }));

        // Act
        layout_publications(&mut config).unwrap();

        // Assert
        let row = |index: usize| config.publications[index].anchor[1];
        assert_eq!(row(0), row(2));
        assert!(row(3) >= row(0) + 172.0 + BADGE_ROW_HEIGHT);
    }

    #[test]
    fn detailed_balances_tall_families_and_uses_the_longest_column_for_height() {
        // Arrange
        let mut config = fixture(PublicationLayout::Detailed);
        config.publications = groups(&config, &[3, 5, 6, 2, 6, 0]);
        config.publications[5].family_info = Some(Box::new(PublicationFamily {
            planned: vec![
                PlannedPackage {
                    id: "Sample.Future".into(),
                    label: "Future".into(),
                    summary: "Planned".into(),
                };
                9
            ],
            ..Default::default()
        }));

        // Act
        layout_publications(&mut config).unwrap();

        // Assert
        let anchor = |index: usize| config.publications[index].anchor;
        assert_eq!(anchor(0)[0], anchor(2)[0]);
        assert_eq!(anchor(1)[0], anchor(4)[0]);
        assert_eq!(anchor(5)[0], anchor(3)[0]);
        assert_eq!(anchor(0)[1], anchor(1)[1]);
        assert_eq!(anchor(1)[1], anchor(5)[1]);
        assert_eq!(anchor(2)[1] - anchor(0)[1], 368.0);
        let last = config.publications[4]
            .packages
            .last()
            .unwrap()
            .anchor
            .unwrap();

        assert!(config.render.height as f32 >= last[1] + 78.0 + 343.0);
    }

    #[test]
    fn a_tall_first_column_does_not_get_clipped_by_shorter_neighbors() {
        // Arrange
        let mut config = fixture(PublicationLayout::Detailed);
        config.publications = groups(&config, &[14, 1, 1]);

        // Act
        layout_publications(&mut config).unwrap();

        // Assert
        let last = config.publications[0]
            .packages
            .last()
            .unwrap()
            .anchor
            .unwrap();

        assert!(config.render.height as f32 >= last[1] + 78.0 + 343.0);
    }

    #[test]
    fn measured_height_above_the_safety_limit_is_rejected() {
        // Arrange
        let mut config = fixture(PublicationLayout::Detailed);
        config.render.width = 100_000;
        config.publications = groups(&config, &[50]);

        // Act
        let result = layout_publications(&mut config);

        // Assert
        assert!(matches!(result, Err(ValidationError::InvalidValue(reason))
            if reason.contains("100000-pixel")));
    }
}
