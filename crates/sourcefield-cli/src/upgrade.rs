//! Convert configuration files of the earlier format in place.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use sourcefield_core::{
    AuthoredFiles, IconDirectory, IconFiles, ImportedFile, LayoutAssignments, OrganizationImport,
    OrganizationSource, earlier_imports, is_earlier_format, is_organization_file,
    upgrade_organization, upgrade_profile,
};
use sourcefield_workspace::Transaction;

use crate::{
    imports::{self, ImportCapture},
    optional_json, relative_output,
};

/// An import with its text and the place of its file, if that file is part of this repository.
struct Source {
    text: String,
    icons: Box<dyn IconFiles>,
    file: Option<PathBuf>,
}

/// Convert a profile with its local imports, or a single organization file.
///
/// Remote imports come from the last capture, because this command never uses the network.
pub(crate) fn upgrade(root: &Path, config: &Path, assets: &Path) -> Result<()> {
    let text = read(config)?;

    if !is_earlier_format(&text).context("read configuration")? {
        println!("{} already uses the current format", config.display());
        return Ok(());
    }

    let mut candidate = Candidate::new(root);

    if is_organization_file(&text)? {
        let (files, notes) = upgrade_organization(&text).context("convert organization")?;

        candidate.add(config, &text, files)?;
        candidate.publish()?;
        report(&notes, &[]);

        return Ok(());
    }

    let declared = earlier_imports(&text).context("load profile configuration")?;
    let captured = optional_json::<ImportCapture>(&assets.join("import-capture.json"))?;
    let previous = optional_json::<LayoutAssignments>(&assets.join("layout.json"))?;
    let sources = declared
        .iter()
        .map(|import| source(root, config, import, captured.as_ref()))
        .collect::<Result<Vec<_>>>()?;
    let files: Vec<_> = sources
        .iter()
        .map(|source| ImportedFile {
            text: &source.text,
            icons: source.icons.as_ref(),
        })
        .collect();
    let result = upgrade_profile(&text, &files, &previous.unwrap_or_default())
        .context("convert configuration")?;
    let mut waiting = Vec::new();

    candidate.add(config, &text, result.profile)?;

    for ((import, source), files) in declared.iter().zip(&sources).zip(result.organizations) {
        match (&source.file, files) {
            (Some(path), Some(files)) => candidate.add(path, &source.text, files)?,
            (None, Some(_)) => waiting.push(import.id.as_str()),
            _ => {}
        }
    }

    candidate.publish()?;
    report(&result.notes, &waiting);

    Ok(())
}

fn source(
    root: &Path,
    config: &Path,
    import: &OrganizationImport,
    captured: Option<&ImportCapture>,
) -> Result<Source> {
    match &import.source {
        OrganizationSource::Local { path } => {
            let path = config.with_file_name(path);

            relative_output(root, &path)
                .with_context(|| format!("import {} is outside this repository", import.id))?;

            Ok(Source {
                text: read(&path)?,
                icons: Box::new(IconDirectory::beside(&path)),
                file: Some(path),
            })
        }
        OrganizationSource::Remote { .. } => {
            let saved = imports::replay(import, captured)
                .with_context(|| format!("load the last capture of import {}", import.id))?;

            Ok(Source {
                text: saved.text.clone(),
                icons: Box::new(saved),
                file: None,
            })
        }
    }
}

fn read(path: &Path) -> Result<String> {
    fs::read_to_string(path).with_context(|| format!("read {}", path.display()))
}

/// Say what is different on purpose and what is left to do.
fn report(notes: &[String], waiting: &[&str]) {
    for note in notes {
        println!("note: {note}");
    }

    for id in waiting {
        println!(
            "next: convert the repository of {id} as well; its file still uses the earlier format"
        );
    }

    println!(
        "next: run `sourcefield generate`, because saved output belongs to the earlier format"
    );
}

/// Converted files that replace their originals together or not at all.
struct Candidate<'a> {
    root: &'a Path,
    /// New content with the digest of the file that it replaces.
    files: BTreeMap<PathBuf, (String, Option<String>)>,
}

impl<'a> Candidate<'a> {
    fn new(root: &'a Path) -> Self {
        Self {
            root,
            files: BTreeMap::new(),
        }
    }

    fn add(&mut self, config: &Path, original: &str, files: AuthoredFiles) -> Result<()> {
        let digest = sourcefield_io::sha256_bytes(original.as_bytes());
        let path = relative_output(self.root, config)?;

        self.files.insert(path, (files.text, Some(digest)));

        for (name, text) in files.icons {
            let path = config.with_file_name(format!("icons/{name}.svg"));
            let relative = relative_output(self.root, &path)?;

            match fs::read_to_string(&path) {
                Ok(existing) => ensure!(
                    existing == text,
                    "{} already exists with other content",
                    relative.display()
                ),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(error).with_context(|| format!("read {}", relative.display()));
                }
            }

            // A profile and an organization in one directory share their icons.
            match self.files.get(&relative) {
                Some((other, _)) if *other != text => bail!(
                    "the profile and an organization both use the icon name {name} for different \
                     artwork; rename one of them in the earlier file"
                ),
                Some(_) => {}
                None if path.exists() => {}
                None => {
                    self.files.insert(relative, (text, None));
                }
            }
        }

        Ok(())
    }

    fn publish(self) -> Result<()> {
        let mut transaction = Transaction::begin(self.root)?;

        // Generated output stays as it is until the next generation replaces it.
        transaction.restage_except(|path| self.files.contains_key(path))?;

        for (path, (text, digest)) in &self.files {
            transaction.stage_authored(path, text.as_bytes(), digest.as_deref())?;
        }

        transaction.validate()?;
        transaction.commit()?;

        for path in self.files.keys() {
            println!("wrote {}", path.display());
        }

        Ok(())
    }
}
