//! Typed public configuration, deterministic graph construction, and validation for SOURCEFIELD.
#![deny(missing_docs)]
#![forbid(unsafe_code)]

mod authoring;
mod config;
mod connections;
mod distributions;
pub mod package_policies;
mod section_layout;
pub use distributions::*;
pub use section_layout::*;
mod constants;
mod icons;
mod presentation_layout;
mod xml_text;
pub use constants::*;
pub use icons::*;
pub use presentation_layout::*;
mod families;
mod graph;
mod orbital;
mod publication_layout;
pub use families::*;
pub use orbital::*;
pub use publication_layout::*;
mod model;
mod organizations;
mod privacy;
mod registry;
mod release_lines;
pub use release_lines::{
    RELEASE_POLICY_SOURCE, ReleaseLine, ReleaseLines, ReleaseVersion, normalized_version,
    release_repository, restore_release_policies, stable_version,
};
mod repositories;
mod repository_captions;
mod retention;
mod surface_labels;
mod timeline;
mod validate;

pub use authoring::*;
pub use config::{ConfigError, load_config};
pub use connections::{ConnectionConfig, ConnectionRole};
pub use graph::{GraphError, PreparedProfile, build_prepared_state, build_state, prepare_profile};
pub use model::*;
pub use organizations::*;
pub use privacy::scope_snapshot;
pub use registry::{
    PackageIndex, expanded_config, fallback_eligible, package_label, package_matches,
    publication_owner, publication_repository, render_package_readme_prepared,
    render_project_readme, restore_account_cache, restore_package_cache, usable_observation,
    valid_package_id,
};
pub use repositories::{
    ContainerImage, IMAGE_SOURCE, ImageVersions, RepositoryConfig, image_path, image_version,
};
pub use repository_captions::{RepositoryCaptionConfig, RepositoryCaptionSource};
pub use retention::{HistoryLimitReached, HistoryRetention, thin_history};
pub use timeline::{Timeline, TimelineChange, TimelineChangeKind, TimelineSeries, utc_date};
pub use validate::{
    ValidationError, package_link as validate_package_link,
    repository_name as validate_repository_name, validate_config, validate_state,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_mode_defaults_to_preview() {
        assert_eq!(Snapshot::default().mode, SnapshotMode::Preview);
    }

    #[test]
    fn private_abstract_serialization_is_stable() {
        let value = serde_json::to_string(&Visibility::PrivateAbstract).unwrap();
        assert_eq!(value, r#""private-abstract""#);
    }
}

#[cfg(test)]
mod contract_tests;

#[cfg(test)]
mod organization_tests;

#[cfg(test)]
mod review_tests;

#[cfg(test)]
mod followup_tests;
