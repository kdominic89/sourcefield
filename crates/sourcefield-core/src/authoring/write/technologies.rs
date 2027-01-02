//! The `[technologies]` table, in which only deviations appear.

use std::collections::BTreeSet;

use super::super::catalog::catalog_technology;
use super::{Document, Inline};
use crate::{OrganizationManifest, OrganizationProject, TechnologyConfig};

/// A technology with the facts that the reader would derive for it.
pub(super) struct Entry<'a> {
    pub(super) technology: &'a TechnologyConfig,
    /// The first import that describes the technology.
    pub(super) imported: Option<&'a TechnologyConfig>,
    pub(super) owners: Vec<String>,
    pub(super) shared: bool,
    /// Something in the file names the technology, so it exists without an entry.
    pub(super) mentioned: bool,
}

impl Document {
    pub(super) fn technologies(&mut self, entries: &[Entry<'_>]) {
        let mut lines = Vec::new();

        for entry in entries {
            let technology = entry.technology;
            let catalog = catalog_technology(&technology.id);
            let label = match entry.imported {
                Some(item) => Some(item.label.as_str()),
                None => catalog.map(|item| item.label),
            };
            let category = match entry.imported {
                Some(item) => Some(item.category.as_str()),
                None => catalog.map(|item| item.category),
            };
            let url = entry
                .imported
                .and_then(|item| item.url.as_deref())
                .or_else(|| catalog.map(|item| item.url));
            let mut fields = Inline::new(self.spelling);

            if label != Some(&technology.label) {
                fields.set("label", &technology.label);
            }

            if category != Some(&technology.category) {
                fields.set("category", &technology.category);
            }

            if let Some(own) = technology.url.as_deref().filter(|own| url != Some(*own)) {
                fields.set("url", own);
            }

            if !same_members(&entry.owners, &technology.affinities) {
                fields.set("owners", &technology.affinities);
            }

            if entry.shared != technology.cross_domain {
                fields.set("shared", &technology.cross_domain);
            }

            if !fields.is_empty() || !entry.mentioned {
                lines.push(format!(
                    "{} = {}",
                    self.spelling.key(&technology.id),
                    fields.finish()
                ));
            }
        }

        if lines.is_empty() {
            return;
        }

        self.header("[technologies]");

        for line in &lines {
            self.line(line);
        }
    }
}

fn same_members(left: &[String], right: &[String]) -> bool {
    left.iter().collect::<BTreeSet<_>>() == right.iter().collect::<BTreeSet<_>>()
}

/// Every technology that a project names.
pub(super) fn of_project(project: &OrganizationProject) -> impl Iterator<Item = &String> {
    project
        .implemented_with
        .iter()
        .chain(&project.integrates)
        .chain(&project.targets)
        .chain(project.connections.iter().map(|item| &item.technology))
        .chain(
            project
                .components
                .iter()
                .flat_map(|component| component.integrates.iter().chain(&component.targets)),
        )
}

/// Find the definition that the reader prefers over the catalog.
pub(super) fn imported<'a>(
    organizations: &'a [OrganizationManifest],
    id: &str,
) -> Option<&'a TechnologyConfig> {
    organizations
        .iter()
        .flat_map(|item| &item.technologies)
        .find(|item| item.id == id)
}
