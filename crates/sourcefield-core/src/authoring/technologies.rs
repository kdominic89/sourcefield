//! Names, groups, links and owners of technologies, including those shared with imports.

use std::collections::{BTreeMap, BTreeSet};

use toml::Spanned;

use super::catalog::catalog_technology;
use super::files::TechnologyEntry;
use super::origins::{Origin, Recorder};
use super::source::{Source, TechnologyUse};
use crate::{ConfigError, OrganizationManifest, TechnologyConfig};

/// The `[technologies]` table, in which only deviations have to be written.
#[derive(Debug, Clone, Default)]
pub(super) struct Settings(BTreeMap<String, Setting>);

#[derive(Debug, Clone)]
struct Setting {
    line: usize,
    label: Option<String>,
    category: Option<String>,
    url: Option<String>,
    owners: Option<Vec<String>>,
    shared: Option<bool>,
}

/// What a technology is called, where it belongs and where it leads.
#[derive(Debug)]
struct Definition {
    label: String,
    category: String,
    url: Option<String>,
}

/// A technology before its owners are known.
#[derive(Debug, Clone)]
struct Mention {
    id: String,
    line: usize,
    owners: Vec<String>,
}

impl Settings {
    pub(super) fn read(
        entries: BTreeMap<Spanned<String>, TechnologyEntry>,
        source: &mut Source<'_>,
    ) -> Self {
        Self(
            entries
                .into_iter()
                .map(|(name, entry)| {
                    let setting = Setting {
                        line: source.line(name.span()),
                        label: entry.label,
                        category: entry.category,
                        url: entry.url,
                        owners: entry.owners,
                        shared: entry.shared,
                    };

                    (name.into_inner(), setting)
                })
                .collect(),
        )
    }

    /// An organization declares only itself as owner. Importers decide about everything else.
    pub(super) fn for_organization(
        &self,
        organization: &str,
        readme: &BTreeSet<String>,
        source: &mut Source<'_>,
    ) -> Result<Vec<TechnologyConfig>, ConfigError> {
        let uses = std::mem::take(&mut source.uses);
        let mut result = Vec::new();

        for mention in self.mentions(&uses) {
            let definition = self.define(&mention, &[], &mut source.record)?;
            let setting = self.0.get(&mention.id);

            result.push(TechnologyConfig {
                affinities: setting
                    .and_then(|entry| entry.owners.clone())
                    .unwrap_or_else(|| vec![organization.to_owned()]),
                cross_domain: setting.and_then(|entry| entry.shared).unwrap_or_default(),
                show_in_readme: readme.contains(&mention.id),
                id: mention.id,
                label: definition.label,
                category: definition.category,
                url: definition.url,
            });
        }

        Ok(result)
    }

    /// Join technologies of the same name across a profile and its imports.
    ///
    /// The result contains one definition per shared name and the bindings of the imports to it.
    /// Technologies that only one import uses stay in the namespace of that import.
    pub(super) fn for_profile(
        &self,
        uses: &[TechnologyUse],
        readme: &BTreeSet<String>,
        organizations: &mut [OrganizationManifest],
        record: &mut Recorder,
    ) -> Result<(Vec<TechnologyConfig>, BTreeMap<String, String>), ConfigError> {
        let mut mentions = self.mentions(uses);
        let mut known: BTreeSet<_> = mentions.iter().map(|item| item.id.clone()).collect();
        let mut imported = BTreeMap::<&str, usize>::new();

        for technology in organizations.iter().flat_map(|item| &item.technologies) {
            *imported.entry(&technology.id).or_default() += 1;
        }

        for (id, count) in imported {
            if count > 1 && known.insert(id.to_owned()) {
                mentions.push(Mention {
                    id: id.to_owned(),
                    line: 0,
                    owners: Vec::new(),
                });
            }
        }

        let mut result = Vec::new();
        let mut bindings = BTreeMap::new();

        for mention in mentions {
            let definition = self.define(&mention, organizations, record)?;
            let setting = self.0.get(&mention.id);
            let path = format!("technologies.{}", mention.id);
            let mut owners = mention.owners;

            for organization in organizations.iter() {
                if organization
                    .technologies
                    .iter()
                    .any(|item| item.id == mention.id && item.affinities.contains(&organization.id))
                {
                    owners.push(organization.id.clone());
                }
            }

            let owners = record.pick(
                &format!("{path}.owners"),
                setting.and_then(|entry| entry.owners.clone()),
                Origin::Derived,
                || owners,
            );
            let shared = record.pick(
                &format!("{path}.shared"),
                setting.and_then(|entry| entry.shared),
                Origin::Derived,
                || owners.len() > 1,
            );

            // The profile decides, so the imported definition follows it instead of competing.
            for organization in organizations.iter_mut() {
                for item in &mut organization.technologies {
                    if item.id == mention.id {
                        bindings.insert(
                            format!("{}/{}", organization.id, mention.id),
                            mention.id.clone(),
                        );
                        item.label.clone_from(&definition.label);
                        item.category.clone_from(&definition.category);
                        item.url.clone_from(&definition.url);
                        item.cross_domain = false;
                        item.affinities.retain(|owner| owners.contains(owner));
                    }
                }
            }

            result.push(TechnologyConfig {
                affinities: owners,
                cross_domain: shared,
                // Nobody else can decide about a technology that only the imports name.
                show_in_readme: readme.contains(&mention.id)
                    || (mention.line == 0
                        && organizations
                            .iter()
                            .flat_map(|item| &item.technologies)
                            .any(|item| item.id == mention.id && item.show_in_readme)),
                id: mention.id,
                label: definition.label,
                category: definition.category,
                url: definition.url,
            });
        }

        Ok((result, bindings))
    }

    /// List every technology once, in the order of its first use.
    fn mentions(&self, uses: &[TechnologyUse]) -> Vec<Mention> {
        let mut result = Vec::<Mention>::new();
        let mut places = BTreeMap::new();
        let declared = self.0.iter().map(|(id, setting)| TechnologyUse {
            id: id.clone(),
            line: setting.line,
            owner: None,
        });

        for item in uses.iter().cloned().chain(declared) {
            let place = *places.entry(item.id.clone()).or_insert_with(|| {
                result.push(Mention {
                    id: item.id,
                    line: item.line,
                    owners: Vec::new(),
                });
                result.len() - 1
            });
            let owners = &mut result[place].owners;

            if let Some(owner) = item.owner
                && !owners.contains(&owner)
            {
                owners.push(owner);
            }
        }

        result
    }

    /// Own text comes first, then the text of an import, then the catalog.
    fn define(
        &self,
        mention: &Mention,
        organizations: &[OrganizationManifest],
        record: &mut Recorder,
    ) -> Result<Definition, ConfigError> {
        let id = &mention.id;
        let setting = self.0.get(id);
        let imported = organizations
            .iter()
            .flat_map(|item| &item.technologies)
            .find(|item| item.id == *id);
        let catalog = catalog_technology(id);
        let (fallback, origin) = match (imported, catalog) {
            (Some(item), _) => (Some((&*item.label, &*item.category)), Origin::Derived),
            (None, Some(item)) => (Some((item.label, item.category)), Origin::Default),
            (None, None) => (None, Origin::Default),
        };
        let mut text = |field: &str, own: Option<&String>, other: Option<&str>| {
            let (value, origin) = match (own, other) {
                (Some(own), _) => (own.clone(), Origin::Set),
                (None, Some(other)) => (other.to_owned(), origin),
                (None, None) => {
                    return Err(ConfigError::Authored {
                        line: mention.line,
                        message: format!(
                            "unknown technology \"{id}\"; \
                             give it a label and a category under [technologies]"
                        ),
                    });
                }
            };
            record.note(&format!("technologies.{id}.{field}"), &value, origin);

            Ok(value)
        };

        let label = text(
            "label",
            setting.and_then(|entry| entry.label.as_ref()),
            fallback.map(|item| item.0),
        )?;
        let category = text(
            "category",
            setting.and_then(|entry| entry.category.as_ref()),
            fallback.map(|item| item.1),
        )?;
        let url = setting
            .and_then(|entry| entry.url.clone())
            .map(|url| (url, Origin::Set))
            .or_else(|| imported.and_then(|item| Some((item.url.clone()?, Origin::Derived))))
            .or_else(|| catalog.map(|item| (item.url.to_owned(), Origin::Default)));

        if let Some((url, origin)) = &url {
            record.note(&format!("technologies.{id}.url"), url, *origin);
        }

        Ok(Definition {
            label,
            category,
            url: url.map(|(url, _)| url),
        })
    }
}
