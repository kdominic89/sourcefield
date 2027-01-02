//! Authored files for tests that start from complete configuration values.

use std::{fs, path::Path};

use sourcefield_core::{
    AuthoredFiles, Config, IconDirectory, ImportedContent, LayoutAssignments, OrganizationManifest,
    OrganizationSource, load_profile, parse_organization_files, upgrade_organization,
    write_configuration,
};

/// Write a profile whose imports have the given content, in the order of the profile.
pub fn write_profile(path: &Path, config: &Config, organizations: &[OrganizationManifest]) {
    let imports = organizations
        .iter()
        .map(|manifest| ImportedContent {
            manifest: manifest.clone(),
            rewrite: false,
        })
        .collect();
    let written = write_configuration(config.clone(), imports, &LayoutAssignments::new()).unwrap();

    write(path, &written.profile);
}

/// Spell an organization like its maintainers would.
pub fn organization_files(manifest: &OrganizationManifest) -> AuthoredFiles {
    upgrade_organization(&toml::to_string(manifest).unwrap())
        .unwrap()
        .0
}

pub fn write(path: &Path, files: &AuthoredFiles) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, &files.text).unwrap();

    for (name, text) in &files.icons {
        let path = path.with_file_name(format!("icons/{name}.svg"));

        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

/// Read a profile with its local imports.
pub fn read_profile(path: &Path) -> (Config, Vec<OrganizationManifest>) {
    let profile = load_profile(path).unwrap();
    let mut organizations: Vec<_> = profile
        .settings()
        .imports
        .iter()
        .filter_map(|import| match &import.source {
            OrganizationSource::Local { path: file } => Some(path.with_file_name(file)),
            OrganizationSource::Remote { .. } => None,
        })
        .map(|path| {
            let text = fs::read_to_string(&path).unwrap();

            parse_organization_files(&text, &IconDirectory::beside(&path))
                .unwrap()
                .manifest
        })
        .collect();
    let (config, _) = profile.resolve(&mut organizations).unwrap();

    (config, organizations)
}
