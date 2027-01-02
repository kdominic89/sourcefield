//! One configuration file with its icon files, positions and recorded values.

use std::collections::BTreeSet;
use std::ops::Range;
use std::path::{Path, PathBuf};

use super::origins::Recorder;
use crate::{ConfigError, IconCatalog, IconDefinition};

/// Access to the icon files that belong to one configuration file.
///
/// A name is relative to the icon directory and has no extension, for example `badges/mysql`.
pub trait IconFiles {
    /// Return the text of an icon file, or `None` if there is no such file.
    fn read(&self, name: &str) -> std::io::Result<Option<String>>;
}

/// Icon files in a directory next to the configuration.
#[derive(Debug, Clone)]
pub struct IconDirectory(PathBuf);

impl IconDirectory {
    /// Use the `icons` directory beside a configuration file.
    pub fn beside(config: &Path) -> Self {
        Self(config.with_file_name("icons"))
    }
}

impl IconFiles for IconDirectory {
    fn read(&self, name: &str) -> std::io::Result<Option<String>> {
        let file = match std::fs::File::open(self.0.join(format!("{name}.svg"))) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let mut text = String::new();
        // One byte above the limit is enough for the reader to report the excess.
        let limit = crate::MAX_SVG_ICON_BYTES as u64 + 1;

        std::io::Read::read_to_string(&mut std::io::Read::take(file, limit), &mut text)?;

        Ok(Some(text))
    }
}

/// Stands in where a configuration has no icon files.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoIconFiles;

impl IconFiles for NoIconFiles {
    fn read(&self, _: &str) -> std::io::Result<Option<String>> {
        Ok(None)
    }
}

/// A technology named in the configuration, with its position for later errors.
#[derive(Debug, Clone)]
pub(super) struct TechnologyUse {
    pub(super) id: String,
    pub(super) line: usize,
    /// Owner of the project that uses it. Mentions elsewhere do not establish ownership.
    pub(super) owner: Option<String>,
}

/// Collects everything that the entries of one file contribute.
pub(super) struct Source<'a> {
    text: &'a str,
    files: &'a dyn IconFiles,
    pub(super) icons: IconCatalog,
    /// Catalog keys without a file of their own.
    pub(super) derived_icons: BTreeSet<String>,
    pub(super) record: Recorder,
    pub(super) uses: Vec<TechnologyUse>,
    /// Organizations whose icons the file may name as `organization/icon`.
    pub(super) imports: BTreeSet<String>,
}

impl<'a> Source<'a> {
    pub(super) fn new(text: &'a str, files: &'a dyn IconFiles) -> Self {
        Self {
            text,
            files,
            icons: IconCatalog::new(),
            derived_icons: BTreeSet::new(),
            record: Recorder::default(),
            uses: Vec::new(),
            imports: BTreeSet::new(),
        }
    }

    /// Line of a position, counted from one.
    pub(super) fn line(&self, span: Range<usize>) -> usize {
        let before = self.text.as_bytes().get(..span.start).unwrap_or_default();

        before.iter().filter(|byte| **byte == b'\n').count() + 1
    }

    /// Describe a mistake at its position in the file.
    pub(super) fn error(&self, span: Range<usize>, message: impl Into<String>) -> ConfigError {
        ConfigError::Authored {
            line: self.line(span),
            message: message.into(),
        }
    }

    /// Note a technology and return its identifier.
    pub(super) fn technology(
        &mut self,
        name: &toml::Spanned<String>,
        owner: Option<&str>,
    ) -> String {
        let id = name.get_ref().clone();

        self.uses.push(TechnologyUse {
            id: id.clone(),
            line: self.line(name.span()),
            owner: owner.map(str::to_owned),
        });

        id
    }

    /// Load an icon that the configuration names, which therefore has to exist.
    pub(super) fn icon(&mut self, name: &toml::Spanned<String>) -> Result<String, ConfigError> {
        let id = name.get_ref();
        let borrowed = id
            .split_once('/')
            .is_some_and(|(scope, _)| self.imports.contains(scope));

        // An icon of an import is checked as soon as the import is loaded.
        if borrowed {
            return Ok(id.clone());
        }

        if id.starts_with("builtin:") {
            if crate::resolve_icon(&self.icons, id).is_none() {
                return Err(self.error(name.span(), format!("unknown icon \"{id}\"")));
            }
        } else if !self.optional_icon(id, name.span())? {
            return Err(self.error(
                name.span(),
                format!("icon file \"icons/{id}.svg\" is missing"),
            ));
        }

        Ok(id.clone())
    }

    /// Load an icon into the catalog if its file exists.
    pub(super) fn optional_icon(
        &mut self,
        id: &str,
        span: Range<usize>,
    ) -> Result<bool, ConfigError> {
        if self.derived_icons.contains(id) {
            return Err(self.error(
                span,
                format!("icon name \"{id}\" already belongs to a derived package icon"),
            ));
        }

        if self.icons.contains_key(id) {
            return Ok(true);
        }

        let Some(icon) = self.read_icon(id, id, span)? else {
            return Ok(false);
        };

        self.icons.insert(id.to_owned(), icon);

        Ok(true)
    }

    /// Read the small sign that tells the packages of one project apart.
    pub(super) fn badge(
        &mut self,
        name: &toml::Spanned<String>,
    ) -> Result<IconDefinition, ConfigError> {
        let id = name.get_ref();

        self.read_icon(id, &format!("badges/{id}"), name.span())?
            .ok_or_else(|| {
                self.error(
                    name.span(),
                    format!("icon file \"icons/badges/{id}.svg\" is missing"),
                )
            })
    }

    fn read_icon(
        &self,
        id: &str,
        path: &str,
        span: Range<usize>,
    ) -> Result<Option<IconDefinition>, ConfigError> {
        // The name becomes part of a file path, so its characters are checked first.
        crate::validate_local_icon_id(id)
            .map_err(|_| self.error(span, format!("invalid icon name \"{id}\"")))?;

        let file = format!("icons/{path}.svg");
        let text = self.files.read(path).map_err(|source| ConfigError::Read {
            path: file.clone(),
            source,
        })?;

        text.map(|text| crate::read_svg_icon(&text))
            .transpose()
            .map_err(|source| ConfigError::Icon { file, source })
    }
}
