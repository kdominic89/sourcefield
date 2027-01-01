//! Assignment of projects to the places of their owner.

use std::collections::{BTreeMap, BTreeSet};

use super::files::{HubEntry, LayoutEntry, OrderEntry, PlaceEntry, Point, SlotEntry};
use super::origins::{Origin, Recorder};
use super::source::Source;
use crate::{Config, ConfigError, ConnectionControls, OrganizationManifest, ProfileVariant};

/// Display order and places, which are written independently of each other.
#[derive(Debug, Clone, Default)]
pub(super) struct Layout {
    order: Vec<Named<()>>,
    hubs: Vec<Named<HubEntry>>,
    projects: Vec<Named<PlaceEntry>>,
    groups: BTreeMap<String, Point>,
    packages: BTreeMap<String, Point>,
}

/// An identifier from the file with its position for later errors.
#[derive(Debug, Clone)]
struct Named<T> {
    id: String,
    line: usize,
    value: T,
}

/// A project of the profile or of an import, with its settings from the project entry.
struct Member {
    id: String,
    owner: String,
    /// Position among the projects of the profile itself.
    own: Option<usize>,
    at: Option<Point>,
}

impl Layout {
    pub(super) fn read(order: OrderEntry, entry: LayoutEntry, source: &Source<'_>) -> Self {
        Self {
            order: order
                .projects
                .into_iter()
                .map(|name| Named {
                    line: source.line(name.span()),
                    id: name.into_inner(),
                    value: (),
                })
                .collect(),
            hubs: entry
                .hubs
                .into_iter()
                .map(|hub| Named {
                    line: source.line(hub.span()),
                    id: hub.get_ref().id.clone(),
                    value: hub.into_inner(),
                })
                .collect(),
            projects: entry
                .projects
                .into_iter()
                .map(|(name, value)| Named {
                    line: source.line(name.span()),
                    id: name.into_inner(),
                    value,
                })
                .collect(),
            groups: entry.groups,
            packages: entry.packages,
        }
    }

    /// Give every project the place that follows from the order, its owner and its own settings.
    ///
    /// `fixed` holds the positions written at projects of the profile itself.
    pub(super) fn apply(
        &self,
        config: &mut Config,
        fixed: &BTreeMap<String, Point>,
        organizations: &[OrganizationManifest],
        record: &mut Recorder,
    ) -> Result<(), ConfigError> {
        let members = self.members(config, fixed, organizations)?;

        self.hubs(config, organizations)?;

        let mut taken = BTreeMap::<&str, usize>::new();

        for member in &members {
            let hub = self
                .hubs
                .iter()
                .find(|hub| hub.id == member.owner)
                .map(|hub| &hub.value);
            let adjusted = self
                .projects
                .iter()
                .find(|item| names(config.profile.variant, &item.id, &member.id))
                .map(|item| &item.value);
            let fixed = adjusted.and_then(|item| item.at).or(member.at);
            let slot = match (fixed, hub) {
                (None, Some(hub)) => {
                    let position = taken.entry(&member.owner).or_default();
                    *position += 1;
                    hub.slots.get(*position - 1)
                }
                _ => None,
            };

            place(config, member, fixed, slot, hub, adjusted, record)?;
        }

        for (id, at) in &self.groups {
            config
                .layout
                .overrides
                .insert(format!("publication:{id}"), *at);
        }

        for (id, at) in &self.packages {
            config.layout.overrides.insert(format!("package:{id}"), *at);
        }

        Ok(())
    }

    /// Named projects lead. The others follow in the order of their files, own projects first.
    fn members(
        &self,
        config: &Config,
        fixed: &BTreeMap<String, Point>,
        organizations: &[OrganizationManifest],
    ) -> Result<Vec<Member>, ConfigError> {
        let own = config.projects.iter().enumerate().map(|(index, project)| {
            let id = project.id.clone();

            Member {
                at: fixed.get(&id).copied(),
                owner: project.domain.clone(),
                own: Some(index),
                id,
            }
        });
        let imported = organizations.iter().flat_map(|organization| {
            organization.projects.iter().map(|project| Member {
                id: format!("{}/{}", organization.id, project.id),
                owner: organization.id.clone(),
                own: None,
                at: None,
            })
        });
        let mut members: Vec<_> = own.chain(imported).collect();
        let variant = config.profile.variant;

        for name in &self.projects {
            if !members
                .iter()
                .any(|member| names(variant, &name.id, &member.id))
            {
                return Err(unknown("project", name));
            }
        }

        for (place, name) in self.order.iter().enumerate() {
            let found = members
                .iter()
                .position(|member| names(variant, &name.id, &member.id))
                .ok_or_else(|| unknown("project", name))?;

            if found < place {
                return Err(ConfigError::Authored {
                    line: name.line,
                    message: format!("project \"{}\" appears twice in the order", name.id),
                });
            }

            members[place..=found].rotate_right(1);
        }

        Ok(members)
    }

    /// Place the owners themselves.
    fn hubs(
        &self,
        config: &mut Config,
        organizations: &[OrganizationManifest],
    ) -> Result<(), ConfigError> {
        let mut seen = BTreeSet::new();

        for hub in &self.hubs {
            let domain = config.domains.iter_mut().find(|item| item.id == hub.id);
            let imported = organizations.iter().any(|item| item.id == hub.id);
            let key = format!("domain:{}", hub.id);

            if domain.is_none() && !imported {
                return Err(unknown("owner", hub));
            }

            if !seen.insert(hub.id.as_str()) {
                return Err(ConfigError::Authored {
                    line: hub.line,
                    message: format!("owner \"{}\" has two layouts", hub.id),
                });
            }

            match (domain, hub.value.at) {
                (Some(domain), Some(at)) => domain.anchor = at,
                (None, Some(at)) => {
                    config.layout.overrides.insert(key.clone(), at);
                }
                (Some(_), None) => {
                    return Err(ConfigError::Authored {
                        line: hub.line,
                        message: format!("owner \"{}\" needs a position `at`", hub.id),
                    });
                }
                (None, None) => {}
            }

            if let Some(size) = hub.value.size {
                config.layout.radii.insert(key.clone(), size);
            }

            if let Some(curve) = &hub.value.curve {
                config.presentation.curves.insert(key, *curve);
            }
        }

        if let Some(domain) = config
            .domains
            .iter()
            .find(|domain| !seen.contains(domain.id.as_str()))
        {
            return Err(crate::ValidationError::InvalidValue(format!(
                "owner \"{}\" needs an entry under [[layout.hubs]]",
                domain.id
            ))
            .into());
        }

        Ok(())
    }
}

/// An organization profile has a single owner, so its projects need no prefix.
fn names(variant: ProfileVariant, written: &str, id: &str) -> bool {
    written == id
        || (variant == ProfileVariant::Organization
            && id.split_once('/').is_some_and(|(_, id)| id == written))
}

/// The most specific setting wins: this project, then its place, then its owner.
fn place(
    config: &mut Config,
    member: &Member,
    fixed: Option<Point>,
    slot: Option<&SlotEntry>,
    hub: Option<&HubEntry>,
    adjusted: Option<&PlaceEntry>,
    record: &mut Recorder,
) -> Result<(), ConfigError> {
    let key = format!("project:{}", member.id);
    let path = format!("layout.{}", member.id);
    let at = record.optional(&format!("{path}.at"), fixed, || slot.map(|slot| slot.at));
    let own_size = member.own.and_then(|index| config.projects[index].radius);
    let size = record.optional(
        &format!("{path}.size"),
        adjusted.and_then(|item| item.size).or(own_size),
        || hub.and_then(|hub| hub.project_size),
    );
    let weight = adjusted.and_then(|item| item.weight);
    let curve: Option<ConnectionControls> = adjusted
        .and_then(|item| item.curve)
        .or_else(|| slot.and_then(|slot| slot.curve));

    if let Some(weight) = weight {
        record.note(&format!("{path}.weight"), &weight, Origin::Set);
    }

    if let Some(curve) = curve {
        config.presentation.curves.insert(key.clone(), curve);
    }

    if let Some(index) = member.own {
        let project = &mut config.projects[index];

        project.anchor = at.ok_or_else(|| {
            crate::ValidationError::InvalidValue(format!(
                "project \"{}\" has no free place; add one to [[layout.hubs]] or write `at`",
                member.id
            ))
        })?;
        project.radius = size;
        project.weight = weight.unwrap_or(project.weight);

        return Ok(());
    }

    if let Some(at) = at {
        config.layout.overrides.insert(key.clone(), at);
    }

    if let Some(size) = size {
        config.layout.radii.insert(key.clone(), size);
    }

    if let Some(weight) = weight {
        config.layout.weights.insert(key, weight);
    }

    Ok(())
}

fn unknown<T>(kind: &str, name: &Named<T>) -> ConfigError {
    ConfigError::Authored {
        line: name.line,
        message: format!("unknown {kind} \"{}\"", name.id),
    }
}
