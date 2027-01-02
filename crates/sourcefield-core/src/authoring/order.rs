//! Display order of a profile and of the organizations that it imports.
//!
//! An organization decides the order of its own content, so it is the same in every profile that
//! names the organization as a whole or not at all. Content that a profile names itself is an
//! exception and takes the place that the profile gives it.

use std::collections::BTreeMap;

use toml::Spanned;

use super::files::OrderEntry;
use super::source::Source;
use crate::{Config, ConfigError, DisplayOrder, OrganizationManifest, ProfileVariant};

/// Names from `[order]` with their lines for later errors.
#[derive(Debug, Clone, Default)]
pub(super) struct Order {
    projects: Vec<Name>,
    release_lines: Vec<Name>,
    technologies: Vec<Name>,
}

#[derive(Debug, Clone)]
struct Name {
    id: String,
    line: usize,
}

/// A graph ID that an entry of the order can mean, with the name to write for it.
struct Known {
    name: String,
    id: String,
}

impl Order {
    pub(super) fn read(entry: OrderEntry, source: &Source<'_>) -> Self {
        let named = |names: Vec<Spanned<String>>| {
            names
                .into_iter()
                .map(|name| Name {
                    line: source.line(name.span()),
                    id: name.into_inner(),
                })
                .collect()
        };

        Self {
            projects: named(entry.projects),
            release_lines: named(entry.release_lines),
            technologies: named(entry.technologies),
        }
    }

    /// Sort the projects of an organization and keep the other lists for its consumers.
    pub(super) fn arrange(&self, manifest: &mut OrganizationManifest) -> Result<(), ConfigError> {
        let projects = known("project", manifest.projects.iter().map(|item| &item.id));
        let technologies = known(
            "technology",
            manifest.technologies.iter().map(|item| &item.id),
        );
        let mut lines = known("project", manifest.projects.iter().map(|item| &item.id));
        lines.extend(known(
            "publication",
            manifest.publications.iter().map(|item| &item.id),
        ));
        lines.extend(known(
            "section",
            manifest.distributions.iter().map(|item| &item.id),
        ));

        let sorted = DisplayOrder {
            projects: resolve("project", &self.projects, &projects)?,
            ..Default::default()
        };

        manifest
            .projects
            .sort_by_key(|project| sorted.project_rank(&project.id));
        manifest.order = DisplayOrder {
            projects: Vec::new(),
            release_lines: resolve("release line", &self.release_lines, &lines)?,
            technologies: resolve("technology", &self.technologies, &technologies)?,
        };

        Ok(())
    }

    /// Combine the order of the profile with the orders of its organizations.
    pub(super) fn resolve(
        &self,
        config: &Config,
        organizations: &[OrganizationManifest],
    ) -> Result<DisplayOrder, ConfigError> {
        let owners = owners(config, organizations);
        let blocks = || owners.iter().map(|(id, _)| id);
        let mut projects = known("project", config.projects.iter().map(|item| &item.id));
        let mut lines = known("project", config.projects.iter().map(|item| &item.id));

        projects.extend(known("owner", blocks()));
        lines.extend(known(
            "publication",
            config.publications.iter().map(|item| &item.id),
        ));
        lines.extend(known(
            "section",
            config.distributions.iter().map(|item| &item.id),
        ));
        lines.extend(known("owner", blocks()));

        // An organization profile has a single owner, so its content needs no prefix.
        let bare = config.profile.variant == ProfileVariant::Organization;

        for organization in organizations {
            let scope = &organization.id;
            let own = || organization.projects.iter().map(|item| &item.id);

            projects.extend(imported("project", scope, own(), bare));
            lines.extend(imported("project", scope, own(), bare));
            lines.extend(imported(
                "publication",
                scope,
                organization.publications.iter().map(|item| &item.id),
                bare,
            ));
            lines.extend(imported(
                "section",
                scope,
                organization.distributions.iter().map(|item| &item.id),
                bare,
            ));
        }

        let members: BTreeMap<_, _> = owners
            .iter()
            .map(|(id, projects)| (format!("owner:{id}"), projects.clone()))
            .collect();
        let written = resolve("project", &self.projects, &projects)?;
        let all = owners.iter().flat_map(|(_, projects)| projects.clone());
        let projects = expand(&written, &members, all);

        Ok(DisplayOrder {
            release_lines: self.release_lines(&lines, &members, &projects, organizations)?,
            technologies: self.technologies(config, organizations)?,
            projects,
        })
    }

    /// Empty unless the profile or an organization lets the release lines differ.
    fn release_lines(
        &self,
        known: &[Known],
        members: &BTreeMap<String, Vec<String>>,
        projects: &[String],
        organizations: &[OrganizationManifest],
    ) -> Result<Vec<String>, ConfigError> {
        let written = resolve("release line", &self.release_lines, known)?;
        let mut members = members.clone();
        let mut reordered = Vec::new();
        let mut followers = Vec::new();

        for block in members.values_mut() {
            block.sort_by_key(|id| projects.iter().position(|project| project == id));
        }

        for organization in organizations
            .iter()
            .filter(|organization| !organization.order.release_lines.is_empty())
        {
            let scope = &organization.id;
            let Some(block) = members.get_mut(&format!("owner:{scope}")) else {
                continue;
            };
            let mut lines: Vec<_> = organization
                .order
                .release_lines
                .iter()
                .filter_map(|id| id.split_once(':'))
                .map(|(kind, id)| format!("{kind}:{scope}/{id}"))
                .collect();

            lines.extend(block.iter().cloned());
            reordered.push(lines.clone());
            *block = lines;
        }

        if written.is_empty() && reordered.is_empty() {
            return Ok(Vec::new());
        }

        // Content with an order of its own starts where its first project is in the common order.
        for project in projects {
            match reordered.iter().find(|block| block.contains(project)) {
                Some(block) => followers.extend(block.iter().cloned()),
                None => followers.push(project.clone()),
            }
        }

        Ok(expand(&written, &members, followers.into_iter()))
    }

    /// Technologies of the profile lead, then those that its organizations name.
    fn technologies(
        &self,
        config: &Config,
        organizations: &[OrganizationManifest],
    ) -> Result<Vec<String>, ConfigError> {
        let mut available = known(
            "technology",
            config.technologies.iter().map(|item| &item.id),
        );

        for organization in organizations {
            available.extend(organization.technologies.iter().map(|item| Known {
                name: item.id.clone(),
                id: format!("technology:{}/{}", organization.id, item.id),
            }));
        }

        let written = resolve("technology", &self.technologies, &available)?;
        let inherited = organizations.iter().flat_map(|organization| {
            organization.order.technologies.iter().map(|id| {
                let local = id.strip_prefix("technology:").unwrap_or(id);
                let scoped = format!("{}/{local}", organization.id);
                let id = config.shared_technologies.get(&scoped).unwrap_or(&scoped);

                format!("technology:{id}")
            })
        });

        Ok(expand(&written, &BTreeMap::new(), inherited))
    }
}

/// Owners with the graph IDs of their projects, own ones first and in the order of their files.
fn owners(config: &Config, organizations: &[OrganizationManifest]) -> Vec<(String, Vec<String>)> {
    let own = config.domains.iter().map(|domain| {
        let projects = config
            .projects
            .iter()
            .filter(|project| project.domain == domain.id)
            .map(|project| format!("project:{}", project.id))
            .collect();

        (domain.id.clone(), projects)
    });
    let imported = organizations.iter().map(|organization| {
        let projects = organization
            .projects
            .iter()
            .map(|project| format!("project:{}/{}", organization.id, project.id))
            .collect();

        (organization.id.clone(), projects)
    });

    own.chain(imported).collect()
}

fn known<'a>(kind: &str, ids: impl Iterator<Item = &'a String>) -> Vec<Known> {
    ids.map(|id| Known {
        name: id.clone(),
        id: format!("{kind}:{id}"),
    })
    .collect()
}

/// Content of an organization, which a profile names together with its owner.
fn imported<'a>(
    kind: &str,
    scope: &str,
    ids: impl Iterator<Item = &'a String>,
    bare: bool,
) -> Vec<Known> {
    ids.flat_map(|id| {
        let scoped = format!("{scope}/{id}");
        let graph = format!("{kind}:{scoped}");

        [Some(scoped), bare.then(|| id.clone())]
            .into_iter()
            .flatten()
            .map(move |name| Known {
                name,
                id: graph.clone(),
            })
    })
    .collect()
}

/// Replace owners by their content and append the rest. An entry named on its own keeps its place.
fn expand(
    written: &[String],
    members: &BTreeMap<String, Vec<String>>,
    rest: impl Iterator<Item = String>,
) -> Vec<String> {
    let mut result = Vec::new();

    for id in written {
        match members.get(id) {
            Some(block) => {
                for id in block {
                    if !written.contains(id) && !result.contains(id) {
                        result.push(id.clone());
                    }
                }
            }
            None => result.push(id.clone()),
        }
    }

    for id in rest {
        if !result.contains(&id) {
            result.push(id);
        }
    }

    result
}

/// Turn written names into graph IDs. The first known entry with that name counts.
fn resolve(kind: &str, written: &[Name], known: &[Known]) -> Result<Vec<String>, ConfigError> {
    let mut result = Vec::with_capacity(written.len());

    for name in written {
        let error = |message| ConfigError::Authored {
            line: name.line,
            message,
        };
        let id = known
            .iter()
            .find(|known| known.name == name.id)
            .map(|known| known.id.clone())
            .ok_or_else(|| error(format!("unknown {kind} \"{}\"", name.id)))?;

        if result.contains(&id) {
            return Err(error(format!(
                "{kind} \"{}\" appears twice in the order",
                name.id
            )));
        }

        result.push(id);
    }

    Ok(result)
}
