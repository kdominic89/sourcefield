//! Conversion of the earlier configuration format, versions 1 and 2, into the current one.
//!
//! Every conversion is read back and compared with the original before anyone can use it.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

use super::write::{ProfileContent, Spelling, write_organization, write_profile};
use super::{AuthoredFiles, IconFiles};
use crate::{
    Config, ConfigError, LayoutAssignments, OrganizationImport, OrganizationManifest,
    TechnologyConfig, ValidationError, compose_organizations,
};

mod compare;
mod order;
#[cfg(test)]
mod tests;

/// An organization that a profile imports, in either format.
pub struct ImportedFile<'a> {
    /// Content of its TOML file.
    pub text: &'a str,
    /// Its icon files, which only the current format has.
    pub icons: &'a dyn IconFiles,
}

/// A profile in the current format.
#[derive(Debug, Clone)]
pub struct WrittenProfile {
    /// The profile and its icons.
    pub profile: AuthoredFiles,
    /// Written imports in the order of the profile, or nothing for those that stay as they are.
    pub organizations: Vec<Option<AuthoredFiles>>,
    /// Intended differences that the owner should know about.
    pub notes: Vec<String>,
}

/// Imported content, and whether its file is written again.
#[derive(Debug, Clone)]
pub struct ImportedContent {
    /// Content of the organization.
    pub manifest: OrganizationManifest,
    /// Whether the result contains a new file for it.
    pub rewrite: bool,
}

/// Tell whether a file uses the earlier format, without judging the rest of its content.
pub fn is_earlier_format(text: &str) -> Result<bool, ConfigError> {
    super::is_current(text).map(|current| !current)
}

/// Tell whether a file describes an organization and not a profile.
pub fn is_organization_file(text: &str) -> Result<bool, ConfigError> {
    #[derive(Deserialize)]
    struct Probe {
        profile: Option<serde::de::IgnoredAny>,
    }

    Ok(toml::from_str::<Probe>(text)?.profile.is_none())
}

/// List the imports of an earlier profile, whose files the conversion needs.
pub fn earlier_imports(text: &str) -> Result<Vec<OrganizationImport>, ConfigError> {
    read_profile(text).map(|config| config.imports)
}

/// Convert a profile together with the organizations that it imports.
///
/// `imports` follows the order of [`earlier_imports`]. `previous` holds the saved places of
/// projects without an authored position, so those stay where they are.
pub fn upgrade_profile(
    text: &str,
    imports: &[ImportedFile<'_>],
    previous: &LayoutAssignments,
) -> Result<WrittenProfile, ConfigError> {
    let base = read_profile(text)?;
    let mut organizations = Vec::with_capacity(imports.len());

    for import in imports {
        let rewrite = is_earlier_format(import.text)?;

        organizations.push(ImportedContent {
            manifest: if rewrite {
                crate::parse_organization(import.text)?
            } else {
                super::parse_organization_files(import.text, import.icons)?.manifest
            },
            rewrite,
        });
    }

    let ascii = text.is_ascii() && imports.iter().all(|import| import.text.is_ascii());

    write_proven(
        base,
        organizations,
        previous,
        Sequence::Earlier,
        Spelling { ascii },
    )
}

/// Convert an organization on its own. Its projects keep the order of the file.
pub fn upgrade_organization(text: &str) -> Result<(AuthoredFiles, Vec<String>), ConfigError> {
    let mut manifest = crate::parse_organization(text)?;
    let spelling = Spelling {
        ascii: text.is_ascii(),
    };
    order::keep_release_lines(&mut manifest);

    let files = write_organization(&manifest, spelling)?;
    let written = super::parse_organization_files(&files.text, &files)?.manifest;
    let notes = compare::organizations(&manifest, &written)?;

    Ok((files, notes))
}

/// Where the display order of the result comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sequence {
    /// The page used to arrange organizations around their ring.
    Earlier,
    /// The configuration is already in display order.
    Present,
}

/// Write a profile and its imports, which are already in display order.
///
/// Fails if reading the result would not yield the same content at the same places.
pub fn write_configuration(
    base: Config,
    imports: Vec<ImportedContent>,
    previous: &LayoutAssignments,
) -> Result<WrittenProfile, ConfigError> {
    let spelling = Spelling { ascii: false };

    write_proven(base, imports, previous, Sequence::Present, spelling)
}

/// Write a profile and its imports, and prove that reading them changes nothing.
fn write_proven(
    mut base: Config,
    mut imports: Vec<ImportedContent>,
    previous: &LayoutAssignments,
    sequence: Sequence,
    spelling: Spelling,
) -> Result<WrittenProfile, ConfigError> {
    let mut notes = join_technologies(&mut base, &mut imports);
    let manifests: Vec<_> = imports.iter().map(|item| item.manifest.clone()).collect();
    let (mut composed, _) = compose_organizations(&base, &manifests, previous)?;

    if sequence == Sequence::Earlier {
        let authored: Vec<_> = composed
            .projects
            .iter()
            .map(|item| item.id.clone())
            .collect();
        order::arrange_like_earlier_page(&mut composed);

        // The page sorted own projects by name, and the README table followed the file.
        if !authored.is_sorted() || !composed.projects.iter().map(|item| &item.id).eq(&authored) {
            notes.push(
                "the page and the README now list projects in the same order, which [order] sets"
                    .into(),
            );
        }
    }

    for import in &mut imports {
        if import.rewrite {
            order::follow(&mut import.manifest, &composed);
            order::keep_release_lines(&mut import.manifest);
        }
    }

    if sequence == Sequence::Earlier {
        // An organization that already has an order keeps it in every profile.
        order::follow_organizations(&mut composed, &imports);
    }

    let mut organizations = Vec::with_capacity(imports.len());
    let mut manifests = Vec::with_capacity(imports.len());

    for import in imports.iter() {
        if !import.rewrite {
            organizations.push(None);
            manifests.push(import.manifest.clone());
            continue;
        }

        let files = write_organization(&import.manifest, spelling)?;

        manifests.push(super::parse_organization_files(&files.text, &files)?.manifest);
        organizations.push(Some(files));
    }

    let mut content = ProfileContent {
        base: &base,
        composed: &composed,
        organizations: &manifests,
        release_lines: &[],
    };
    let mut profile = write_profile(&content, spelling)?;
    let mut read = read_back(&profile, &manifests)?;
    let expected = order::releases(&composed, &imports);

    // Release lines follow the projects unless the profile says otherwise.
    if order::releases(&read, &imports) != expected {
        content.release_lines = &expected;
        profile = write_profile(&content, spelling)?;
        read = read_back(&profile, &manifests)?;
    }

    notes.extend(compare::profiles(&composed, &read)?);

    Ok(WrittenProfile {
        profile,
        organizations,
        notes,
    })
}

fn read_back(
    files: &AuthoredFiles,
    organizations: &[OrganizationManifest],
) -> Result<Config, ConfigError> {
    let mut organizations = organizations.to_vec();
    let (config, _) = super::parse_profile(&files.text, files)?.resolve(&mut organizations)?;
    let (config, _) = compose_organizations(&config, &organizations, &LayoutAssignments::new())?;

    Ok(config)
}

/// Read a profile of the earlier format.
fn read_profile(text: &str) -> Result<Config, ConfigError> {
    let config: Config = match without_retired_settings(text)? {
        Some(table) => table.try_into()?,
        None => toml::from_str(text)?,
    };

    if !matches!(config.version, 1 | 2) {
        return Err(ValidationError::UnsupportedVersion.into());
    }

    crate::validate::validate_authored_config(&config)?;

    Ok(config)
}

/// Drop settings that no longer have an effect, if the file has any.
fn without_retired_settings(text: &str) -> Result<Option<toml::Table>, ConfigError> {
    let mut table: toml::Table = toml::from_str(text)?;
    let Some(collection) = table
        .get_mut("collection")
        .and_then(toml::Value::as_table_mut)
    else {
        return Ok(None);
    };
    let retired = ["history_limit", "history_daily_days"].map(|key| collection.remove(key));

    Ok(retired.iter().any(Option::is_some).then_some(table))
}

/// The current format has one definition per technology name, so equal names become one entry.
fn join_technologies(base: &mut Config, imports: &mut [ImportedContent]) -> Vec<String> {
    let mut counts = BTreeMap::<String, usize>::new();
    let mut joined = BTreeSet::new();

    for technology in imports.iter().flat_map(|item| &item.manifest.technologies) {
        *counts.entry(technology.id.clone()).or_default() += 1;
    }

    for import in imports.iter() {
        let organization = &import.manifest;

        for technology in &organization.technologies {
            let scoped = format!("{}/{}", organization.id, technology.id);
            let own = base
                .technologies
                .iter()
                .any(|item| item.id == technology.id);

            if base.shared_technologies.contains_key(&scoped)
                || (!own && counts[&technology.id] == 1)
            {
                continue;
            }

            if !own {
                base.technologies.push(TechnologyConfig {
                    affinities: Vec::new(),
                    cross_domain: false,
                    ..technology.clone()
                });
            }

            base.shared_technologies
                .insert(scoped, technology.id.clone());
            joined.insert(technology.id.clone());
        }
    }

    for own in base
        .technologies
        .iter_mut()
        .filter(|item| joined.contains(&item.id))
    {
        let mut owners: BTreeSet<_> = own.affinities.iter().cloned().collect();

        for organization in imports.iter_mut().map(|item| &mut item.manifest) {
            for technology in organization
                .technologies
                .iter_mut()
                .filter(|item| item.id == own.id)
            {
                // The definition of the profile wins, so the others must not contradict it.
                technology.label.clone_from(&own.label);
                technology.category.clone_from(&own.category);
                own.show_in_readme |= technology.show_in_readme;
                owners.extend(technology.affinities.iter().cloned());
            }
        }

        own.cross_domain |= owners.len() > 1;
    }

    joined
        .into_iter()
        .map(|id| format!("technology {id} appears once now, because several owners use it"))
        .collect()
}
