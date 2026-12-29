//! Shared distribution section measurements in the 1800-unit design plane.

use crate::{Provider, PublicationRow, PublicationSection, SectionMode};

/// Space between the section rule and the first row or subgroup.
pub const SECTION_HEADING: f32 = 72.0;
/// Vertical space for one subgroup name and its distinct member count.
pub const SECTION_GROUP: f32 = 44.0;
/// Height of one line of cards including the following gap.
const SECTION_LINE: f32 = 82.0;
/// Baseline spacing for long identities and release selectors.
pub const SECTION_WRAP_STEP: f32 = 21.0;

impl PublicationRow {
    /// Whether this member fits the compact grid without wrapping its identity or selector.
    pub fn fits_compact(&self) -> bool {
        SectionMode::Compact.row_extra(self) == 0.0
    }
}

impl SectionMode {
    /// Monospace character budgets for the member name and release caption.
    pub fn text_columns(&self) -> (usize, usize) {
        if matches!(self, Self::Detailed) {
            (92, 58)
        } else {
            (52, 52)
        }
    }

    /// Compact cards stack the identity above the release. Detailed rows place them side by side.
    fn row_extra(&self, row: &PublicationRow) -> f32 {
        let (names, releases) = self.text_columns();
        let name = row.name.chars().count().div_ceil(names).saturating_sub(1);
        let mut length = row.selector.chars().count() + row.version.chars().count();

        if !row.selector.is_empty() && !row.version.is_empty() {
            length += " / ".len();
        }

        let release = length.div_ceil(releases).saturating_sub(1);
        let extra = if matches!(self, Self::Detailed) {
            name.max(release)
        } else {
            name + release
        };

        extra as f32 * SECTION_WRAP_STEP
    }

    /// Measure one grid line against its tallest member, including space for the next line.
    pub fn line_height(&self, line: &[PublicationRow]) -> f32 {
        SECTION_LINE
            + line
                .iter()
                .map(|row| self.row_extra(row))
                .fold(0.0, f32::max)
    }
}

impl PublicationSection {
    /// Unit of the visible count, excluding planned entries and extra selectors.
    pub fn unit(&self) -> &'static str {
        use Provider::*;

        let (one, many) = match self.provider {
            GoModules => ("MODULE", "MODULES"),
            GitHubReleases => ("RELEASE", "RELEASES"),
            GitHubContainerRegistry | DockerHub => ("IMAGE REPOSITORY", "IMAGE REPOSITORIES"),
            VsCodeMarketplace | OpenVsx => ("LISTING", "LISTINGS"),
            Homebrew | WinGet => ("INSTALL RECORD", "INSTALL RECORDS"),
            McpRegistry => ("DIRECTORY ENTRY", "DIRECTORY ENTRIES"),
            NuGet | Npm | CratesIo | PyPi | Packagist | Hex | Opam | LuaRocks | MavenCentral => {
                ("PACKAGE", "PACKAGES")
            }
        };

        if self.count == 1 { one } else { many }
    }

    /// Cards per line after automatic layout resolution.
    pub fn columns(&self) -> usize {
        match self.layout {
            SectionMode::Detailed => 1,
            SectionMode::Compact | SectionMode::Grouped | SectionMode::Auto => 3,
        }
    }

    /// Borrow contiguous groups in resolved reading order. Other layouts have a single block.
    pub fn blocks(&self) -> impl Iterator<Item = &[PublicationRow]> {
        let grouped = matches!(self.layout, SectionMode::Grouped);

        self.rows
            .chunk_by(move |a, b| !grouped || a.group == b.group)
    }

    /// Include bottom clearance once per section. Empty sections reserve no space.
    pub fn height(&self) -> f32 {
        if self.rows.is_empty() {
            return 0.0;
        }

        let group = if matches!(self.layout, SectionMode::Grouped) {
            SECTION_GROUP
        } else {
            0.0
        };

        self.blocks().fold(SECTION_HEADING + 24.0, |height, block| {
            height
                + group
                + block
                    .chunks(self.columns())
                    .map(|line| self.layout.line_height(line))
                    .sum::<f32>()
        })
    }
}

/// Scale the combined section height once to prevent per-section rounding drift.
pub fn section_height(sections: &[PublicationSection], width: u32) -> u32 {
    let height = sections.iter().map(PublicationSection::height).sum::<f32>();

    (height * (width as f32 / 1800.0)).ceil() as u32
}
