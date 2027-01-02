//! Measure visible publication families after discovery and before hashing the public state.

use crate::{
    Config, FamilyBadge, OrbitalLabel, ProfileVariant, PublicationConfig, PublicationLayout,
    Snapshot, ValidationError, project_radius, wrapped_lines,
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

/// Maximum text width to the right of a compact family's artwork.
pub const COMPACT_TEXT_WIDTH: f32 = 418.0;

/// Allow for wider fallback fonts when the SVG is viewed outside the build host.
pub const PUBLICATION_FONT_FACTOR: f32 = 1.15;
const BADGE_GAP: f32 = 8.0;

/// Estimate proportional SVG text advances in design pixels without requiring a host font.
pub fn publication_text_width(value: &str, size: f32) -> f32 {
    // Layout and SVG must agree before the host resolves its font stack. Classify glyphs
    // in hundredths of an em so narrow letters and punctuation do not trigger stretching.
    let advance: usize = value
        .chars()
        .map(|glyph| match glyph {
            'i' | 'l' | '!' | '.' | ',' | ':' | ' ' | '|' => 26,
            'f' | 'r' | 't' | 'I' | 'j' | '(' | ')' | '/' | '-' => 35,
            // Version numbers often use tabular figures, wider than lowercase letters.
            '0'..='9' => 65,
            'W' | '@' => 95,
            'M' | 'm' | 'w' => 83,
            _ if glyph.is_ascii_uppercase() => 66,
            _ if glyph.is_ascii() => 53,
            _ => 100,
        })
        .sum();

    advance as f32 * size / 100.0
}

impl FamilyBadge {
    /// Return the text inset and font size shared by row layout and SVG rendering.
    pub fn text_metrics(&self) -> (f32, f32) {
        if self.icon.is_some() {
            // A 27.2-unit hit circle fits in 28 units, leaving room for four providers.
            (28.0, 15.5)
        } else {
            (0.0, 17.0)
        }
    }
}

/// Return badge offsets and reserved text widths in SVG link order.
pub fn badge_positions(badges: &[FamilyBadge]) -> impl Iterator<Item = (f32, f32, f32)> + '_ {
    let mut x = 0.0;
    let mut y = 0.0;

    badges.iter().map(move |badge| {
        let (inset, size) = badge.text_metrics();
        let advance = publication_text_width(&badge.label, size);

        // Count the fallback allowance even for the final badge. Retain fractional
        // advances so rounding each name cannot force a fitting row to wrap.
        let text_width = (advance * PUBLICATION_FONT_FACTOR).min(COMPACT_TEXT_WIDTH - inset);

        if x + inset + text_width > COMPACT_TEXT_WIDTH {
            x = 0.0;
            y += BADGE_ROW_HEIGHT;
        }

        let position = (x, y, text_width);
        // Space already reserved for a wider font also separates adjacent labels.
        x += inset + text_width.max(advance + BADGE_GAP);

        position
    })
}

/// Distance between active major baselines in a compact card.
pub const COMPACT_RELEASE_STEP: f32 = 31.0;
/// Per-line space below a detailed member's summary.
pub const DETAILED_RELEASE_STEP: f32 = 26.0;

/// One active line replaces the old caption. Multiple lines need an extra baseline gap.
pub fn compact_release_extra(lines: usize) -> f32 {
    if lines < 2 {
        return 0.0;
    }

    (lines - 1) as f32 * COMPACT_RELEASE_STEP + 3.0
}

/// Resolve the public repository before taking mutable references to the graph coordinates.
struct Slot {
    index: usize,
    lines: usize,
}

impl Slot {
    fn new(index: usize, config: &Config, snapshot: &Snapshot) -> Self {
        let group = &config.publications[index];
        let lines = crate::release_repository(config, group)
            .map_or(0, |repo| snapshot.repository_lines(repo).len());

        Self { index, lines }
    }
}

/// Reflow the dynamic variants only. Legacy coordinates and dimensions are a replay contract.
pub(crate) fn layout_publications(
    config: &mut Config,
    snapshot: &Snapshot,
) -> Result<(), ValidationError> {
    let layout = config.presentation.publication_layout;

    if layout.is_legacy() {
        return Ok(());
    }

    let scale = config.render.width as f32 / 1800.0;
    let top = field_bottom(config, scale);
    let visible = config
        .publications
        .iter()
        .enumerate()
        .filter(|(_, group)| group.show_in_readme)
        .map(|(index, _)| Slot::new(index, config, snapshot))
        .collect::<Vec<_>>();

    let separator = if visible.is_empty() {
        top
    } else if layout == PublicationLayout::Compact {
        compact(&mut config.publications, &visible, top, scale)
    } else {
        detailed(&mut config.publications, &visible, top, scale)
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

    // Hidden projects still have interactive coordinates validated against the resized canvas.
    let projects = config.projects.iter().map(|project| {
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

    // Cubic segments stay inside the convex hull of their controls. Include the implicit
    // smooth handle once so the resized viewport also satisfies curve validation.
    let controls = config
        .presentation
        .curves
        .values()
        .flat_map(|curve| {
            curve
                .points()
                .iter()
                .copied()
                .chain(curve.reflected_handle())
        })
        .map(|point| point[1] / scale);

    let margin = match config.profile.variant {
        ProfileVariant::Personal => 37.0,
        ProfileVariant::Organization => 55.0,
    };

    (hubs
        .chain(projects)
        .chain(controls)
        .fold(260.0_f32, f32::max)
        + margin)
        .ceil()
}

/// Keep authored family order, expanding a whole row for wrapped badges and summaries.
fn compact(groups: &mut [PublicationConfig], visible: &[Slot], top: f32, scale: f32) -> f32 {
    let mut y = top + COMPACT_ICON_OFFSET;

    for row in visible.chunks(3) {
        // Keep every center in the same row aligned, including shorter neighbors. This also
        // preserves the declaration order of the README when it sorts families by position.
        let release_height =
            compact_release_extra(row.iter().map(|slot| slot.lines).max().unwrap_or_default());

        let mut extra = 0.0_f32;

        for (index, slot) in row.iter().enumerate() {
            let group = &mut groups[slot.index];
            let x = 114.0 + index as f32 * 570.0;
            group.anchor = [x * scale, (y + release_height / 2.0) * scale];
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

        y += 172.0 + extra + release_height;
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
fn detailed(groups: &mut [PublicationConfig], visible: &[Slot], top: f32, scale: f32) -> f32 {
    // Integer tenths of a design pixel keep the original column balance for unversioned
    // families while accounting for the additional lines under each package.
    let load_for = |slot: &Slot| {
        let step = (PACKAGE_DETAIL_STEP * 10.0) as usize;
        let releases = slot.lines * (DETAILED_RELEASE_STEP * 10.0) as usize;

        step + member_count(&groups[slot.index]) * (step + releases)
    };

    let mut order = visible.iter().collect::<Vec<_>>();
    order.sort_unstable_by_key(|slot| std::cmp::Reverse((load_for(slot), slot.index)));
    let mut columns: [(Vec<&Slot>, usize); 3] = Default::default();

    for slot in order {
        let column = (0..3)
            .rev()
            .min_by_key(|&index| columns[index].1)
            .unwrap_or_default();

        columns[column].0.push(slot);
        columns[column].1 += load_for(slot);
    }

    for (column, _) in &mut columns {
        column.sort_unstable_by_key(|slot| (!groups[slot.index].packages.is_empty(), slot.index));
    }

    columns
        .sort_unstable_by_key(|(column, _)| column.first().map_or(usize::MAX, |slot| slot.index));
    let max_load = columns
        .iter()
        .map(|(_, load)| *load)
        .max()
        .unwrap_or_default();

    let mut bottom = top;

    for (column, (indices, load)) in columns.iter().enumerate() {
        let x = 101.0 + column as f32 * 571.0;

        // Short columns can spend their spare height on breathing room between rows.
        let step = if *load as u64 * 100 <= max_load as u64 * 85 {
            102.0
        } else {
            PACKAGE_DETAIL_STEP
        };

        let mut head = top + FAMILY_HEADING_OFFSET;

        for slot in indices {
            let extra = slot.lines as f32 * DETAILED_RELEASE_STEP;
            let group = &mut groups[slot.index];
            group.anchor = [x * scale, head * scale];
            let mut y = head + FIRST_PACKAGE_OFFSET;
            bottom = bottom.max(head);

            for package in &mut group.packages {
                package.anchor = Some([x * scale, y * scale]);
                y += package_summary_extra(&package.summary) + extra;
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
                    y += package_summary_extra(&plan.summary) + extra;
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
            toml::from_str(include_str!("../fixtures/earlier/profile.toml")).unwrap();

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

        for ((x, _, width), badge) in positions.iter().zip(&badges) {
            let (inset, size) = badge.text_metrics();
            let minimum = publication_text_width(&badge.label, size) * PUBLICATION_FONT_FACTOR;

            assert!(*width >= minimum);
            assert!(x + width + inset <= COMPACT_TEXT_WIDTH);
        }
    }

    #[test]
    fn versioned_badge_reserves_space_before_the_next_icon() {
        // Arrange
        let badges = ["MySQL 8.0.36 (2024-01-16)", "PostgreSQL"].map(|label| FamilyBadge {
            label: label.into(),
            icon: Some("provider".into()),
            package: None,
        });

        // Act
        let positions = badge_positions(&badges).collect::<Vec<_>>();

        // Assert
        assert_eq!(positions[1].1, 0.0);
        // The wider fallback used 214 design units in Chromium.
        assert!(positions[1].0 > badges[0].text_metrics().0 + 214.0);
    }

    #[test]
    fn fallback_allowance_wraps_before_two_long_badges_can_collide() {
        // Arrange
        let badges = ["MySQL 8.0.36 (2024-01-16)", "Extended adapter"].map(|label| FamilyBadge {
            label: label.into(),
            icon: Some("provider".into()),
            package: None,
        });

        // Act
        let positions = badge_positions(&badges).collect::<Vec<_>>();

        // Assert
        assert_eq!(positions[1].0, 0.0);
        assert_eq!(positions[1].1, BADGE_ROW_HEIGHT);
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
        layout_publications(&mut config, &Snapshot::default()).unwrap();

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
        layout_publications(&mut config, &Snapshot::default()).unwrap();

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
        layout_publications(&mut config, &Snapshot::default()).unwrap();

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
        let result = layout_publications(&mut config, &Snapshot::default());

        // Assert
        assert!(matches!(result, Err(ValidationError::InvalidValue(reason))
            if reason.contains("100000-pixel")));
    }

    fn tall_field(layout: PublicationLayout) -> Config {
        let mut config = fixture(layout);
        config.render.height = 5000;

        config
    }

    fn assert_hidden_anchor(layout: PublicationLayout) {
        // Arrange
        let mut config = tall_field(layout);
        config.projects[0].show_in_readme = false;
        config.projects[0].anchor[1] = 3500.0;

        // Act
        let state = crate::build_state(&config, &crate::Snapshot::default(), "test").unwrap();

        // Assert
        let hidden = state
            .nodes
            .iter()
            .find(|node| node.id == "project:agent-tools")
            .unwrap();

        assert_eq!(hidden.y, 3500.0);
        assert!(hidden.y + hidden.radius < state.canvas.height as f32);
        assert!(state.canvas.height < 5000);
    }

    #[test]
    fn compact_preserves_hidden_project_geometry() {
        assert_hidden_anchor(PublicationLayout::Compact);
    }

    #[test]
    fn detailed_preserves_hidden_project_geometry() {
        assert_hidden_anchor(PublicationLayout::Detailed);
    }

    fn assert_curve_bounds(layout: PublicationLayout) {
        // Arrange
        let mut config = tall_field(layout);
        config.presentation.curves.insert(
            "project:agent-tools".into(),
            crate::ConnectionControls::Cubic([[200.0, 3300.0], [300.0, 900.0]]),
        );

        // Act
        let state = crate::build_state(&config, &crate::Snapshot::default(), "test").unwrap();

        // Assert
        let family = state
            .nodes
            .iter()
            .find(|node| node.kind == crate::NodeKind::Publication)
            .unwrap();

        assert!(family.y > 3300.0);
        assert!(state.canvas.height < 5000);
    }

    #[test]
    fn compact_clears_the_lowest_control_point() {
        assert_curve_bounds(PublicationLayout::Compact);
    }

    #[test]
    fn detailed_clears_the_lowest_control_point() {
        assert_curve_bounds(PublicationLayout::Detailed);
    }

    #[test]
    fn smooth_bridge_reserves_the_reflected_control_position() {
        // Arrange
        let mut config = tall_field(PublicationLayout::Detailed);
        config.presentation.curves.insert(
            "domain:sample-labs".into(),
            crate::ConnectionControls::Smooth([
                [500.0, 900.0],
                [600.0, 300.0],
                [900.0, 2000.0],
                [970.0, 1100.0],
            ]),
        );

        // Act
        let state = crate::build_state(&config, &crate::Snapshot::default(), "test").unwrap();

        // Assert
        assert!(state.canvas.height >= 3700);
    }

    #[test]
    fn invalid_anchor_diagnostic_identifies_the_exact_node() {
        // Arrange
        let mut config = fixture(PublicationLayout::Compact);
        config.projects[0].anchor[1] = f32::NAN;

        // Act
        let error = crate::validate_config(&config).unwrap_err();

        // Assert
        assert!(error.to_string().contains("project:agent-tools"));
    }

    /// Capture the active majors independently of each package's observed version.
    fn release_fixture(layout: PublicationLayout, rows: u32) -> (Config, Snapshot) {
        let mut config = fixture(layout);
        config.publications.truncate(1);
        config.publications[0].family_info = Some(Box::new(PublicationFamily {
            release_policy: true,
            ..Default::default()
        }));

        let mut snapshot = Snapshot::default();
        let lines = (1..=rows)
            .rev()
            .map(|major| crate::ReleaseLine {
                major,
                frameworks: vec![10],
                versions: Default::default(),
            })
            .collect();

        snapshot
            .release_lines
            .insert("sample-labs/Sample.EntityFrameworkCore.MySql".into(), lines);

        (config, snapshot)
    }

    #[test]
    fn two_release_lines_center_the_compact_artwork_and_expand_the_row() {
        // Arrange
        let (mut config, snapshot) = release_fixture(PublicationLayout::Compact, 2);
        let mut original = config.clone();
        layout_publications(&mut original, &Snapshot::default()).unwrap();

        // Act
        layout_publications(&mut config, &snapshot).unwrap();

        // Assert
        let group = &config.publications[0];
        assert_eq!(config.render.height, original.render.height + 34);
        assert_eq!(group.anchor[1], original.publications[0].anchor[1] + 17.0);
        assert!(
            group
                .packages
                .iter()
                .all(|member| member.anchor == Some(group.anchor))
        );
    }

    #[test]
    fn four_detailed_lines_leave_room_above_each_following_package() {
        // Arrange
        let (mut config, snapshot) = release_fixture(PublicationLayout::Detailed, 4);

        // Act
        layout_publications(&mut config, &snapshot).unwrap();

        // Assert
        let members = &config.publications[0].packages;
        let y = |index: usize| members[index].anchor.unwrap()[1];
        assert!(y(1) - y(0) >= PACKAGE_DETAIL_STEP + 4.0 * 24.0);
        assert!(config.render.height as f32 > y(2) + 4.0 * 24.0 + 343.0);
    }
}
