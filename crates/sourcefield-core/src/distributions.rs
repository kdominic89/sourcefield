//! Typed source bindings and the presentation contract shared by all profile surfaces.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

mod evidence;
mod identity;
mod projection;
#[cfg(test)]
mod tests;
mod validation;

pub use evidence::conflicting_registry_entries;
pub use projection::render_sections_readme;
pub(crate) use projection::{project_sections, scope_observations};
pub(crate) use validation::{validate_distributions, validate_sections};

// WHY: The wire spelling is a durable identifier. A change to a display label must
// never change a cache key or invalidate a saved selector.
macro_rules! providers {
    ($($kind:ident => ($wire:literal, $label:literal)),+ $(,)?) => {
        /// Closed set of supported public distribution sources.
        #[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
        pub enum Provider {
            $(
                #[doc = $label]
                #[serde(rename = $wire)]
                $kind,
            )+
        }

        impl Provider {
            /// Complete set in documentation order, independent of a profile's section order.
            pub const ALL: [Self; 18] = [$(Self::$kind),+];

            /// Stable source kind used in TOML and capture identities.
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$kind => $wire),+ }
            }

            /// Public name of this registry, store or catalog.
            pub const fn label(self) -> &'static str {
                match self { $(Self::$kind => $label),+ }
            }
        }
    };
}

providers! {
    NuGet => ("nuget", "NuGet"),
    Npm => ("npm", "npm"),
    CratesIo => ("crates-io", "crates.io"),
    PyPi => ("pypi", "PyPI"),
    GoModules => ("go-modules", "Go modules"),
    Packagist => ("packagist", "Packagist"),
    Hex => ("hex", "Hex"),
    Opam => ("opam", "opam"),
    LuaRocks => ("luarocks", "LuaRocks"),
    MavenCentral => ("maven-central", "Maven Central"),
    GitHubReleases => ("github-releases", "GitHub Releases"),
    GitHubContainerRegistry => ("ghcr", "GitHub Container Registry"),
    DockerHub => ("docker-hub", "Docker Hub"),
    VsCodeMarketplace => ("vscode-marketplace", "VS Code Marketplace"),
    OpenVsx => ("open-vsx", "Open VSX"),
    Homebrew => ("homebrew", "Homebrew"),
    WinGet => ("winget", "WinGet"),
    McpRegistry => ("mcp-registry", "MCP Registry"),
}

/// A section's requested policy or the concrete mode selected by the projection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SectionMode {
    /// Dense summary cards.
    Compact,
    /// Full-width rows.
    Detailed,
    /// Cards arranged under named subgroup headings.
    Grouped,
    /// Resolve once from group membership and label widths before rendering.
    #[default]
    Auto,
}

fn public_source() -> String {
    "public".into()
}

fn enabled() -> bool {
    true
}

/// Immutable public repository identity plus permitted retrieval and publication policy.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManifestSource {
    /// Canonical GitHub owner and repository.
    pub repository: String,
    /// Stable GitHub numeric identity independent of renames.
    pub repository_id: u64,
    /// Branch, tag or exact commit to resolve once per refresh.
    pub reference: String,
    /// Repository-relative path to the public inventory.
    pub path: String,
    /// Expected attesting workflow relative to the repository root.
    pub workflow: String,
    /// Permitted identifiers or npm scope wildcards.
    #[serde(default)]
    pub allowed: Vec<String>,
}

/// Explicit provider membership. A plan alone has no current release claim.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DistributionMember {
    /// Registry-native identity including its required namespace.
    pub name: String,
    /// Optional display label, never used for identity or trust.
    #[serde(default)]
    pub label: String,
    /// Optional short public description.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub summary: String,
    /// Independent ordered selectors such as npm dist-tags.
    #[serde(default)]
    pub selectors: Vec<String>,
    /// Authored subgroup label.
    #[serde(default)]
    pub group: String,
    /// Platform, artifact classifier or language target when the provider supports one.
    #[serde(default)]
    pub target: Option<String>,
    /// Retain the identity without collecting an unpublished member.
    #[serde(default)]
    pub planned: bool,
    /// Verified external catalog report for producer-mediated lookups.
    #[serde(default)]
    pub report: Option<ManifestSource>,
}

impl DistributionMember {
    /// Expand the implicit selector without allocating a list on each lookup.
    pub fn channels(&self) -> impl Iterator<Item = &str> {
        self.selectors
            .iter()
            .map(String::as_str)
            .chain(self.selectors.is_empty().then_some("latest"))
    }
}

/// A family binding in the namespace of an owning domain.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Distribution {
    /// Stable binding identifier. Imported IDs include their organization namespace.
    pub id: String,
    /// Owning domain. Organization manifests can omit their own namespace.
    #[serde(default)]
    pub domain: String,
    /// Optional curated project key.
    #[serde(default)]
    pub project: Option<String>,
    /// Family key shared across explicitly associated distributions.
    pub family: String,
    /// Heading for all presentation variants.
    pub label: String,
    /// Typed transport and policy selection.
    pub provider: Provider,
    /// Approved source instance, never an arbitrary URL.
    #[serde(default = "public_source")]
    pub source: String,
    /// Requested section layout.
    #[serde(default)]
    pub layout: SectionMode,
    /// Explicit identities in authored order.
    #[serde(default)]
    pub members: Vec<DistributionMember>,
    /// Explicit lineage within this source. Predecessors remain historical identities.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transitions: Vec<MemberTransition>,
    /// Optional bounded discovery inventory.
    #[serde(default)]
    pub manifest: Option<ManifestSource>,
    /// Disabled sources contribute neither output nor requests.
    #[serde(default = "enabled")]
    pub enabled: bool,
}

/// Editorial history never transfers publisher authority or cached releases.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberTransition {
    /// Cardinality and intent of this change.
    pub kind: TransitionKind,
    /// Explicitly approved historical identities.
    pub from: Vec<String>,
    /// Current identities or intermediates leading to current members.
    pub to: Vec<String>,
}

/// Supported lineage relationships within a distribution.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TransitionKind {
    /// One predecessor and one independently verified successor.
    Rename,
    /// One predecessor with multiple successors.
    Split,
    /// Multiple predecessors and one successor.
    Merge,
}

/// A counter whose provider and subject come from its enclosing observation.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PublicationMetric {
    /// Provider unit, e.g. downloads or pulls.
    pub kind: String,
    /// Explicit lifetime or delimited reporting interval.
    pub period: String,
    /// Measured value, including a real zero.
    pub value: u64,
}

/// Admitted public facts for one resolved selector.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct ReleaseFacts {
    /// Verified content identity where the source exposes one.
    pub digest: Option<String>,
    /// Provider reported a deprecated or abandoned release.
    pub deprecated: bool,
    /// Public artifact identities, never additional members.
    pub artifacts: Vec<String>,
    /// Immutable upstream revision or provider-specific release revision.
    pub revision: Option<String>,
    /// Bounded attribution facts retained for deterministic replay.
    pub evidence: Vec<String>,
    /// Distinct source metrics with their own units and periods.
    pub metrics: Vec<PublicationMetric>,
}

/// Observation for exactly one configured binding, member and selector.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    /// Stable binding key in the composed profile.
    pub distribution: String,
    /// Source member name.
    pub name: String,
    /// Requested channel, version or release series.
    pub selector: String,
    /// Exact selected release, empty without evidence.
    pub version: String,
    /// Per-observation availability independent of overall run health.
    pub status: String,
    /// Successful source observation time, preserved on fallback.
    pub observed_at: String,
    /// Time of the last successful online revalidation of the matching representation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revalidated_at: Option<String>,
    /// Optional tighter provider expiry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_until: Option<String>,
    /// Exact policy fingerprint at acquisition.
    pub authority: String,
    /// Admitted evidence independent of presentation.
    pub facts: ReleaseFacts,
    /// Successful independent attribution check.
    pub verified: bool,
}

/// Cache separation includes the complete policy, even for an unchanged member name.
pub fn distribution_authority(distribution: &Distribution) -> String {
    // WHY: A conservative miss on a presentation edit is preferable to silently
    // accepting evidence after a new selector or trust field has been introduced.
    let bytes = serde_json::to_vec(distribution).expect("a typed distribution is JSON encodable");

    hex::encode(Sha256::digest(bytes))
}

/// One selected release or explicitly unlinked state in the presentation.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PublicationRow {
    /// Source-native display spelling.
    pub name: String,
    /// Visible member label.
    pub label: String,
    /// Authored subgroup.
    pub group: String,
    /// Channel or series, independent of release identity.
    pub selector: String,
    /// Resolved release spelling.
    pub version: String,
    /// Derived destination only for supported current claims.
    pub url: Option<String>,
    /// Availability or planned state.
    pub status: String,
    /// Whether the release was deprecated.
    pub deprecated: bool,
    /// Independent attribution status.
    pub verified: bool,
    /// Short public description, repeated for every selector of the member.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub summary: String,
    /// Source counters with their own unit and period. Never add different periods.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub metrics: Vec<PublicationMetric>,
}

/// Frozen display inventory shared by README, SVG and browser history.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PublicationSection {
    /// Composed distribution key.
    pub id: String,
    /// Governing domain, used for navigation and filtering.
    pub domain: String,
    /// Authored heading.
    pub label: String,
    /// Source of the individual rows.
    pub provider: Provider,
    /// Concrete rendering decision.
    pub layout: SectionMode,
    /// Display order, including all channels of the same identity.
    pub rows: Vec<PublicationRow>,
    /// Distinct published identities in this section.
    pub count: usize,
    /// Public project of this section, without the graph prefix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
}

/// Count linked package and module identities outside the legacy graph.
/// Validation forbids crossing two section boundaries with the same provider key.
pub fn section_packages(sections: &[PublicationSection]) -> usize {
    use Provider::*;

    sections
        .iter()
        .filter(|s| {
            matches!(
                s.provider,
                NuGet
                    | Npm
                    | CratesIo
                    | PyPi
                    | GoModules
                    | Packagist
                    | Hex
                    | Opam
                    | LuaRocks
                    | MavenCentral
            )
        })
        .map(|s| s.count)
        .sum()
}
