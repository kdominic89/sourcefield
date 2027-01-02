//! Reader for the configuration format that people write.
//!
//! Every value appears once in the files. The rest follows from it, from the technology catalog or
//! from defaults, and ends up in the same [`Config`] and [`crate::OrganizationManifest`] as before.

use std::fs;
use std::path::Path;

use serde::Deserialize;

use crate::{Config, ConfigError, ValidationError};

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

pub use organization::AuthoredOrganization;
pub use origins::{EffectiveValue, Origin};
pub use profile::AuthoredProfile;
pub use source::{IconDirectory, IconFiles, NoIconFiles};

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

    let config: Config = toml::from_str(text)?;
    crate::validate::validate_authored_config(&config)?;

    Ok(config.into())
}

/// Read organization content from text, with separate access to its icon files.
pub fn parse_organization_files(
    text: &str,
    files: &dyn IconFiles,
) -> Result<AuthoredOrganization, ConfigError> {
    if is_current(text)? {
        return organization::read(text, files);
    }

    Ok(AuthoredOrganization {
        manifest: crate::parse_organization(text)?,
        values: Vec::new(),
    })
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
