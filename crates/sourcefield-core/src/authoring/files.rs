//! Shape of the configuration files. Meaning and defaults live with the reader.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde::de::{IntoDeserializer, value::MapAccessDeserializer};
use toml::Spanned;

use crate::{
    ConnectionControls, Distribution, FamilyBadge, HardwareConfig, IconHex, InterestConfig,
    LearningConfig, MaintainerConfig, ProfileVariant, PublicationLayout, RepositoryCaptionConfig,
    RepositoryCaptionSource, Visibility,
};

pub(super) type Point = [f32; 2];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ProfileFile {
    #[serde(rename = "schema_version")]
    pub(super) _version: u32,
    pub(super) profile: ProfileEntry,
    #[serde(default)]
    pub(super) collection: CollectionEntry,
    pub(super) readme: ReadmeEntry,
    #[serde(default)]
    pub(super) imports: Vec<Spanned<ImportEntry>>,
    pub(super) owner: Option<Spanned<OwnerEntry>>,
    #[serde(default)]
    pub(super) owners: Vec<Spanned<OwnerEntry>>,
    #[serde(default)]
    pub(super) presentation: PresentationEntry,
    #[serde(default)]
    pub(super) interests: Vec<InterestConfig>,
    #[serde(default)]
    pub(super) learning: Vec<LearningConfig>,
    #[serde(default)]
    pub(super) projects: Vec<Spanned<ProjectEntry>>,
    #[serde(default)]
    pub(super) packages: Vec<Spanned<PackageGroupEntry>>,
    #[serde(default)]
    pub(super) repositories: Vec<Spanned<RepositoryEntry>>,
    #[serde(default)]
    pub(super) distributions: Vec<Distribution>,
    #[serde(default)]
    pub(super) technologies: BTreeMap<Spanned<String>, TechnologyEntry>,
    #[serde(default)]
    pub(super) order: OrderEntry,
    #[serde(default)]
    pub(super) layout: LayoutEntry,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OrganizationFile {
    #[serde(rename = "schema_version")]
    pub(super) _version: u32,
    pub(super) organization: Spanned<OrganizationEntry>,
    #[serde(default)]
    pub(super) projects: Vec<Spanned<ProjectEntry>>,
    #[serde(default)]
    pub(super) packages: Vec<Spanned<PackageGroupEntry>>,
    #[serde(default)]
    pub(super) repositories: Vec<Spanned<RepositoryEntry>>,
    #[serde(default)]
    pub(super) distributions: Vec<Distribution>,
    #[serde(default)]
    pub(super) technologies: BTreeMap<Spanned<String>, TechnologyEntry>,
    #[serde(default)]
    pub(super) order: OrderEntry,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ProfileEntry {
    pub(super) variant: ProfileVariant,
    pub(super) username: String,
    pub(super) display_name: Option<String>,
    pub(super) organization: String,
    pub(super) headline: String,
    pub(super) tagline: Option<String>,
    pub(super) pages_url: String,
    pub(super) source_url: String,
    pub(super) maintainer: Option<MaintainerConfig>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CollectionEntry {
    pub(super) nuget_owner: Option<String>,
    pub(super) github_user: Option<String>,
    pub(super) github_organizations: Option<Vec<String>>,
    pub(super) discover_public_repositories: Option<bool>,
    pub(super) visualize_discovered_repositories: Option<bool>,
    pub(super) include_forks: Option<bool>,
    pub(super) include_archived: Option<bool>,
    pub(super) collect_contributions: Option<bool>,
    pub(super) collect_private_repository_count: Option<bool>,
    pub(super) repository_limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ReadmeEntry {
    pub(super) width: Option<u32>,
    pub(super) height: u32,
    pub(super) motion_seconds: Option<u32>,
    pub(super) detail_level: Option<String>,
    pub(super) show_activity_orbit: Option<bool>,
    pub(super) show_state_hash: Option<bool>,
    pub(super) show_interests_in_readme: Option<bool>,
    pub(super) show_technology_labels: Option<bool>,
}

/// Either a file beside the profile or a public repository.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ImportEntry {
    pub(super) id: Option<String>,
    pub(super) path: Option<String>,
    pub(super) repository: Option<String>,
    #[serde(rename = "ref")]
    pub(super) reference: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OwnerEntry {
    pub(super) id: String,
    pub(super) label: Option<String>,
    pub(super) account: Option<String>,
    pub(super) kind: Option<String>,
    pub(super) summary: String,
    pub(super) icon: Option<Spanned<String>>,
    pub(super) repository_caption: Option<CaptionEntry>,
    pub(super) maintainer: Option<MaintainerConfig>,
    #[serde(default)]
    pub(super) readme_technologies: Vec<Spanned<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OrganizationEntry {
    pub(super) id: String,
    pub(super) label: Option<String>,
    pub(super) account: Option<String>,
    pub(super) nuget_owner: Option<String>,
    pub(super) summary: String,
    pub(super) icon: Option<Spanned<String>>,
    pub(super) repository_caption: Option<CaptionEntry>,
    pub(super) maintainer: Option<MaintainerConfig>,
    #[serde(default)]
    pub(super) readme_technologies: Vec<Spanned<String>>,
}

/// The counted inventory alone, or every text of the caption.
#[derive(Debug)]
pub(super) enum CaptionEntry {
    Source(RepositoryCaptionSource),
    Full(RepositoryCaptionConfig),
}

impl<'de> Deserialize<'de> for CaptionEntry {
    /// Choose by the kind of value, so a mistake is explained for the variant that was meant.
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;

        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = CaptionEntry;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("the counted inventory or a table with every text")
            }

            fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Self::Value, E> {
                RepositoryCaptionSource::deserialize(value.into_deserializer())
                    .map(CaptionEntry::Source)
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                map: A,
            ) -> Result<Self::Value, A::Error> {
                RepositoryCaptionConfig::deserialize(MapAccessDeserializer::new(map))
                    .map(CaptionEntry::Full)
            }
        }

        deserializer.deserialize_any(Visitor)
    }
}

impl CaptionEntry {
    pub(super) fn into_config(self) -> RepositoryCaptionConfig {
        match self {
            Self::Source(source) => RepositoryCaptionConfig {
                source,
                ..Default::default()
            },
            Self::Full(config) => config,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PresentationEntry {
    pub(super) publication_layout: Option<PublicationLayout>,
    #[serde(default)]
    pub(super) featured: Vec<String>,
    #[serde(default)]
    pub(super) main_stack: Vec<String>,
    #[serde(default)]
    pub(super) supporting_stack: Vec<String>,
    #[serde(default)]
    pub(super) platforms: Vec<String>,
    #[serde(default)]
    pub(super) platform_note: String,
    #[serde(default)]
    pub(super) learning_note: String,
    #[serde(default)]
    pub(super) hardware: Vec<HardwareConfig>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ProjectEntry {
    pub(super) id: String,
    pub(super) owner: Option<Spanned<String>>,
    pub(super) name: Option<String>,
    pub(super) prefix: Option<String>,
    pub(super) full_name: Option<String>,
    pub(super) summary: String,
    pub(super) repository: Option<String>,
    pub(super) visibility: Option<Visibility>,
    pub(super) status: Option<String>,
    pub(super) style: Option<String>,
    pub(super) icon: Option<Spanned<String>>,
    #[serde(default)]
    pub(super) stack: Vec<String>,
    pub(super) main: Option<Spanned<MainEntry>>,
    #[serde(default)]
    pub(super) built: Vec<UseEntry>,
    #[serde(default)]
    pub(super) integrates: Vec<UseEntry>,
    #[serde(default)]
    pub(super) supports: Vec<UseEntry>,
    #[serde(default)]
    pub(super) components: Vec<ComponentEntry>,
    #[serde(default)]
    pub(super) tags: Vec<String>,
    pub(super) show_in_readme: Option<bool>,
    pub(super) size: Option<f32>,
    pub(super) weight: Option<f32>,
    pub(super) at: Option<Point>,
    pub(super) packages: Option<Spanned<PackagesEntry>>,
}

/// The first technologies under `built`, or some of them by name.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub(super) enum MainEntry {
    First(usize),
    Named(Vec<String>),
}

/// Technologies that share one purpose.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct UseEntry {
    #[serde(rename = "for", default)]
    pub(super) purpose: String,
    pub(super) with: Vec<Spanned<String>>,
    pub(super) package: Option<String>,
    /// Draw the relationship in the README image as well.
    #[serde(default)]
    pub(super) readme: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ComponentEntry {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) kind: String,
    pub(super) scope: String,
    pub(super) summary: String,
    #[serde(default)]
    pub(super) integrates: Vec<Spanned<String>>,
    #[serde(default)]
    pub(super) supports: Vec<Spanned<String>>,
    #[serde(default)]
    pub(super) details: Vec<String>,
}

/// Packages of the project that contains this table.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PackagesEntry {
    pub(super) name: Option<String>,
    pub(super) full_name: Option<String>,
    pub(super) summary: String,
    pub(super) nuget_owner: Option<String>,
    #[serde(default)]
    pub(super) discover: Vec<String>,
    #[serde(default)]
    pub(super) prefix: String,
    pub(super) core_name: Option<String>,
    pub(super) technologies: Option<Vec<Spanned<String>>>,
    pub(super) release_lines: Option<bool>,
    pub(super) accent: Option<[IconHex; 2]>,
    pub(super) badges: Option<Vec<FamilyBadge>>,
    #[serde(default)]
    pub(super) known: Vec<Spanned<KnownPackageEntry>>,
    pub(super) show_in_readme: Option<bool>,
}

/// A public repository that the page names without drawing it as a project.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RepositoryEntry {
    pub(super) id: String,
    pub(super) owner: Option<Spanned<String>>,
    pub(super) summary: String,
    pub(super) icon: Option<Spanned<String>>,
    pub(super) image: Option<Spanned<String>>,
    #[serde(default)]
    pub(super) used_by: Vec<String>,
}

/// Packages without a project of their own.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PackageGroupEntry {
    pub(super) id: String,
    pub(super) owner: Option<Spanned<String>>,
    pub(super) name: String,
    pub(super) full_name: Option<String>,
    pub(super) summary: String,
    pub(super) nuget_owner: Option<String>,
    #[serde(default)]
    pub(super) discover: Vec<String>,
    #[serde(default)]
    pub(super) prefix: String,
    pub(super) core_name: Option<String>,
    #[serde(default)]
    pub(super) technologies: Vec<Spanned<String>>,
    pub(super) accent: Option<[IconHex; 2]>,
    pub(super) badges: Option<Vec<FamilyBadge>>,
    #[serde(default)]
    pub(super) known: Vec<Spanned<KnownPackageEntry>>,
    pub(super) show_in_readme: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct KnownPackageEntry {
    pub(super) id: String,
    pub(super) name: Option<String>,
    #[serde(default)]
    pub(super) summary: String,
    pub(super) family: Option<String>,
    pub(super) badge: Option<Spanned<String>>,
    pub(super) icon: Option<Spanned<String>>,
    #[serde(default)]
    pub(super) planned: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TechnologyEntry {
    pub(super) label: Option<String>,
    pub(super) category: Option<String>,
    pub(super) url: Option<String>,
    pub(super) owners: Option<Vec<String>>,
    pub(super) shared: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OrderEntry {
    /// Applies to every view and to the README image. A profile names an organization as a whole.
    #[serde(default)]
    pub(super) projects: Vec<Spanned<String>>,
    /// Deviating order of the release lines: projects, package groups or distributions.
    #[serde(default)]
    pub(super) release_lines: Vec<Spanned<String>>,
    /// Technologies that lead their group, which is alphabetical otherwise.
    #[serde(default)]
    pub(super) technologies: Vec<Spanned<String>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LayoutEntry {
    #[serde(default)]
    pub(super) hubs: Vec<Spanned<HubEntry>>,
    /// Adjustments of single projects, including imported ones.
    #[serde(default)]
    pub(super) projects: BTreeMap<Spanned<String>, PlaceEntry>,
    /// Positions of package groups in the original package list.
    #[serde(default)]
    pub(super) groups: BTreeMap<String, Point>,
    /// Positions of single packages in the original package list.
    #[serde(default)]
    pub(super) packages: BTreeMap<String, Point>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct HubEntry {
    pub(super) id: String,
    pub(super) at: Option<Point>,
    pub(super) size: Option<f32>,
    pub(super) project_size: Option<f32>,
    pub(super) curve: Option<ConnectionControls>,
    #[serde(default)]
    pub(super) slots: Vec<SlotEntry>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SlotEntry {
    pub(super) at: Point,
    pub(super) curve: Option<ConnectionControls>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PlaceEntry {
    pub(super) at: Option<Point>,
    pub(super) size: Option<f32>,
    pub(super) weight: Option<f32>,
    pub(super) curve: Option<ConnectionControls>,
}
