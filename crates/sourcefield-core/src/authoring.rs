//! Reader for the configuration format that people write.
//!
//! Every value appears once in the files. The rest follows from it, from the technology catalog or
//! from defaults, and ends up in [`crate::Config`] and [`crate::OrganizationManifest`].

use std::fs;
use std::path::Path;

use serde::Deserialize;

use crate::{ConfigError, ValidationError};

mod catalog;
mod files;
mod layout;
mod order;
mod organization;
mod origins;
mod profile;
mod projects;
mod source;
mod technologies;
#[cfg(test)]
mod tests;
mod upgrade;
mod write;

pub use organization::AuthoredOrganization;
pub use origins::{EffectiveValue, Origin};
pub use profile::AuthoredProfile;
pub use source::{IconDirectory, IconFiles, NoIconFiles};
pub use upgrade::{
    ImportedContent, ImportedFile, WrittenProfile, earlier_imports, is_earlier_format,
    is_organization_file, upgrade_organization, upgrade_profile, write_configuration,
};
pub use write::AuthoredFiles;

/// Version number of this format. Versions 1 and 2 belong to the earlier one.
pub const AUTHORING_SCHEMA_VERSION: u32 = 3;

/// Read a profile and the icon files beside it.
pub fn load_profile(path: impl AsRef<Path>) -> Result<AuthoredProfile, ConfigError> {
    let path = path.as_ref();
    let text = fs::read_to_string(path).map_err(|source| ConfigError::Read {
        path: path.display().to_string(),
        source,
    })?;

    parse_profile(&text, &IconDirectory::beside(path))
}

/// Read a profile from text, with separate access to its icon files.
pub fn parse_profile(text: &str, files: &dyn IconFiles) -> Result<AuthoredProfile, ConfigError> {
    if is_current(text)? {
        return profile::read(text, files);
    }

    Err(ConfigError::EarlierFormat)
}

/// Read organization content from text, with separate access to its icon files.
pub fn parse_organization_files(
    text: &str,
    files: &dyn IconFiles,
) -> Result<AuthoredOrganization, ConfigError> {
    if is_current(text)? {
        return organization::read(text, files);
    }

    Err(ConfigError::EarlierFormat)
}

/// Look only at the version, so a file of another format is not judged by the wrong rules.
fn is_current(text: &str) -> Result<bool, ConfigError> {
    #[derive(Deserialize)]
    struct Probe {
        schema_version: Option<u32>,
    }

    match toml::from_str::<Probe>(text)?.schema_version {
        Some(AUTHORING_SCHEMA_VERSION) => Ok(true),
        Some(version) if version > AUTHORING_SCHEMA_VERSION => {
            Err(ValidationError::UnsupportedVersion.into())
        }
        _ => Ok(false),
    }
}
