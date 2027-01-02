use std::path::Path;

use thiserror::Error;

use crate::Config;

/// Failure to read or parse a profile configuration.
#[derive(Debug, Error)]
pub enum ConfigError {
    /// The requested file could not be read.
    #[error("failed to read {path}: {source}")]
    Read {
        /// Path requested by the caller.
        path: String,
        /// Underlying filesystem error.
        source: std::io::Error,
    },
    /// The parsed configuration violates its semantic contract.
    #[error(transparent)]
    Validation(#[from] crate::ValidationError),
    /// An entry of the configuration contradicts the rest of the file.
    #[error("line {line}: {message}")]
    Authored {
        /// Line of the entry, counted from one.
        line: usize,
        /// Mistake in plain words.
        message: String,
    },
    /// An icon file cannot be used.
    #[error("{file}: {source}")]
    Icon {
        /// Icon file relative to the configuration.
        file: String,
        /// Reason, with the line in the icon file if there is one.
        source: crate::ValidationError,
    },
    /// The file is not a valid typed TOML configuration.
    #[error("failed to parse TOML configuration: {0}")]
    Parse(#[from] toml::de::Error),
}

/// Read a complete configuration, including the icon files beside it.
///
/// Parsing rejects invalid public text and references. A file in the current format with imports
/// is complete only together with them, so it needs [`crate::load_profile`] instead.
pub fn load_config(path: impl AsRef<Path>) -> Result<Config, ConfigError> {
    let (mut config, _) = crate::load_profile(path)?.resolve(&mut [])?;

    crate::organizations::place_remaining(&mut config, &Default::default())?;

    Ok(config)
}
