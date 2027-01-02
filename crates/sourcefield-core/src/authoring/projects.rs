//! Projects and package groups, shared by profiles and organizations.

use std::collections::BTreeMap;

use toml::Spanned;

use super::files::{
    ComponentEntry, KnownPackageEntry, MainEntry, PackageGroupEntry, ProjectEntry, RepositoryEntry,
    UseEntry,
};
use super::origins::Origin;
use super::source::Source;
use crate::{
    ComponentConfig, ConfigError, ConnectionConfig, ConnectionRole, FamilyBadge, IconColor,
    IconHex, OrganizationPackage, OrganizationProject, OrganizationPublication, PlannedPackage,
    PublicationFamily, RepositoryConfig, Visibility,
};

/// Owner of the entries that are being read.
pub(super) struct Owner<'a> {
    pub(super) id: &'a str,
    pub(super) account: &'a str,
    pub(super) nuget: Option<&'a str>,
}

/// What a package group takes from its project.
struct Group<'a> {
    id: String,
    path: String,
    name: String,
    full_name: String,
    technologies: Vec<String>,
    icon: Option<String>,
    public: bool,
    nuget: Option<&'a str>,
}

/// Package settings that are the same with and without a project.
struct Packages {
    nuget_owner: Option<String>,
    discover: Vec<String>,
    prefix: String,
    core_name: Option<String>,
    summary: String,
    release_lines: Option<bool>,
    accent: Option<[IconHex; 2]>,
    badges: Option<Vec<FamilyBadge>>,
    known: Vec<Spanned<KnownPackageEntry>>,
    show_in_readme: Option<bool>,
}

impl Source<'_> {
    /// Read one project and the packages that it publishes.
    pub(super) fn project(
        &mut self,
        entry: Spanned<ProjectEntry>,
        owner: &Owner<'_>,
    ) -> Result<(OrganizationProject, Option<OrganizationPublication>), ConfigError> {
        let span = entry.span();
        let entry = entry.into_inner();
        let path = format!("projects.{}", entry.id);
        let at = |field: &str| format!("{path}.{field}");

        let name = self
            .record
            .pick(&at("name"), entry.name, Origin::Derived, || {
                entry.id.clone()
            });
        let label = self
            .record
            .pick(&at("full_name"), entry.full_name, Origin::Derived, || {
                format!("{}{name}", entry.prefix.as_deref().unwrap_or_default())
            });
        self.record
            .note(&at("summary"), &entry.summary, Origin::Set);

        let repository = entry.repository.map(|repository| {
            if repository.contains('/') {
                repository
            } else {
                format!("{}/{repository}", owner.account)
            }
        });
        if let Some(repository) = &repository {
            self.record.note(&at("repository"), repository, Origin::Set);
        }

        let visibility =
            self.record
                .pick(
                    &at("visibility"),
                    entry.visibility,
                    Origin::Derived,
                    || match repository {
                        Some(_) => Visibility::Public,
                        None => Visibility::PrivateAbstract,
                    },
                );
        let status = self
            .record
            .pick(&at("status"), entry.status, Origin::Default, || {
                "active".into()
            });
        let visual = self
            .record
            .pick(&at("style"), entry.style, Origin::Default, || "core".into());
        let show_in_readme = self.record.pick(
            &at("show_in_readme"),
            entry.show_in_readme,
            Origin::Default,
            || true,
        );

        let icon = self.own_icon(entry.icon.as_ref(), &entry.id, span, &at("icon"))?;

        let (implemented_with, origin) = self.main(&entry.built, entry.main)?;
        self.record.note(&at("main"), &implemented_with, origin);

        let mut project = OrganizationProject {
            icon,
            id: entry.id,
            label,
            surface_label: name,
            label_prefix: entry.prefix,
            visibility,
            status,
            visual,
            summary: entry.summary,
            repository,
            display_stack: entry.stack,
            implemented_with,
            integrates: Vec::new(),
            targets: Vec::new(),
            connections: Vec::new(),
            tags: entry.tags,
            show_in_readme,
            components: Vec::new(),
        };

        for (key, role, uses) in [
            ("built", ConnectionRole::ImplementedWith, entry.built),
            ("integrates", ConnectionRole::Integrates, entry.integrates),
            ("supports", ConnectionRole::Targets, entry.supports),
        ] {
            for item in uses {
                self.connect(&mut project, role, item, owner.id, &format!("{path}.{key}"))?;
            }
        }

        for component in entry.components {
            let component = self.component(component, owner.id);
            project.components.push(component);
        }

        let Some(packages) = entry.packages else {
            return Ok((project, None));
        };
        let packages = packages.into_inner();
        let path = format!("{path}.packages");
        let at = |field: &str| format!("{path}.{field}");
        let full_name = self.record.pick(
            &at("full_name"),
            packages.full_name,
            Origin::Derived,
            || project.label.clone(),
        );
        let name = self
            .record
            .pick(&at("name"), packages.name, Origin::Derived, || {
                project.surface_label.clone()
            });
        let technologies = packages.technologies.map(|names| {
            names
                .iter()
                .map(|name| self.technology(name, None))
                .collect()
        });
        let technologies =
            self.record
                .pick(&at("technologies"), technologies, Origin::Derived, || {
                    project.implemented_with.clone()
                });
        let group = Group {
            id: project.id.clone(),
            path,
            name,
            full_name,
            technologies,
            icon: project.icon.clone(),
            public: project.show_in_readme && project.repository.is_some(),
            nuget: owner.nuget,
        };
        let publication = self.publication(
            group,
            Packages {
                nuget_owner: packages.nuget_owner,
                discover: packages.discover,
                prefix: packages.prefix,
                core_name: packages.core_name,
                summary: packages.summary,
                release_lines: packages.release_lines,
                accent: packages.accent,
                badges: packages.badges,
                known: packages.known,
                show_in_readme: packages.show_in_readme,
            },
        )?;

        Ok((project, Some(publication)))
    }

    /// Use the named icon, or the file that carries the same name as the entry.
    fn own_icon(
        &mut self,
        name: Option<&Spanned<String>>,
        id: &str,
        span: std::ops::Range<usize>,
        path: &str,
    ) -> Result<Option<String>, ConfigError> {
        let (icon, origin) = match name {
            Some(name) => (self.icon(name)?, Origin::Set),
            // Identifiers allow characters that icon names do not, and those have no file.
            None if crate::validate_local_icon_id(id).is_ok()
                && self.optional_icon(id, span)? =>
            {
                (id.to_owned(), Origin::Derived)
            }
            None => return Ok(None),
        };

        self.record.note(path, &icon, origin);

        Ok(Some(icon))
    }

    /// Read a repository that is not a project. Its name and its link follow from the identifier.
    pub(super) fn repository(
        &mut self,
        entry: Spanned<RepositoryEntry>,
        owner: &Owner<'_>,
    ) -> Result<RepositoryConfig, ConfigError> {
        let span = entry.span();
        let entry = entry.into_inner();
        let path = format!("repositories.{}", entry.id);
        let repository = format!("{}/{}", owner.account, entry.id);

        self.record
            .note(&format!("{path}.summary"), &entry.summary, Origin::Set);
        self.record
            .note(&format!("{path}.repository"), &repository, Origin::Derived);

        let icon = self.own_icon(
            entry.icon.as_ref(),
            &entry.id,
            span,
            &format!("{path}.icon"),
        )?;

        if let Some(image) = &entry.image {
            let name = image.get_ref();

            if crate::image_path(name).is_none() {
                return Err(self.error(
                    image.span(),
                    format!("image \"{name}\" has to look like ghcr.io/owner/name"),
                ));
            }

            self.record
                .note(&format!("{path}.image"), name, Origin::Set);
        }

        if !entry.used_by.is_empty() {
            self.record
                .note(&format!("{path}.used_by"), &entry.used_by, Origin::Set);
        }

        Ok(RepositoryConfig {
            id: entry.id,
            domain: String::new(),
            repository,
            summary: entry.summary,
            icon,
            image: entry.image.map(Spanned::into_inner),
            used_by: entry.used_by,
        })
    }

    /// Read a package group that belongs to no project.
    pub(super) fn package_group(
        &mut self,
        entry: PackageGroupEntry,
        owner: &Owner<'_>,
    ) -> Result<OrganizationPublication, ConfigError> {
        let path = format!("packages.{}", entry.id);
        self.record
            .note(&format!("{path}.name"), &entry.name, Origin::Set);
        let full_name = self.record.pick(
            &format!("{path}.full_name"),
            entry.full_name,
            Origin::Derived,
            || entry.name.clone(),
        );
        let technologies = entry
            .technologies
            .iter()
            .map(|name| self.technology(name, None))
            .collect();

        self.publication(
            Group {
                id: entry.id,
                path,
                name: entry.name,
                full_name,
                technologies,
                icon: None,
                public: false,
                nuget: owner.nuget,
            },
            Packages {
                nuget_owner: entry.nuget_owner,
                discover: entry.discover,
                prefix: entry.prefix,
                core_name: entry.core_name,
                summary: entry.summary,
                release_lines: None,
                accent: entry.accent,
                badges: entry.badges,
                known: entry.known,
                show_in_readme: entry.show_in_readme,
            },
        )
    }

    /// Main technologies are the ones that the README image connects to the project.
    fn main(
        &mut self,
        built: &[UseEntry],
        main: Option<Spanned<MainEntry>>,
    ) -> Result<(Vec<String>, Origin), ConfigError> {
        let mut all = Vec::new();

        for name in built.iter().flat_map(|item| &item.with) {
            if !all.contains(name.get_ref()) {
                all.push(name.get_ref().clone());
            }
        }

        let Some(main) = main else {
            return Ok((all, Origin::Derived));
        };
        let span = main.span();
        let names = match main.into_inner() {
            MainEntry::First(count) => {
                if count > all.len() {
                    return Err(self.error(
                        span,
                        format!("main = {count}, but built names only {}", all.len()),
                    ));
                }

                all.truncate(count);
                all
            }
            MainEntry::Named(names) => {
                if let Some(name) = names.iter().find(|name| !all.contains(name)) {
                    return Err(self.error(
                        span,
                        format!("main technology \"{name}\" is missing under built"),
                    ));
                }

                names
            }
        };

        Ok((names, Origin::Set))
    }

    /// Turn technologies with a common purpose into relationships.
    fn connect(
        &mut self,
        project: &mut OrganizationProject,
        role: ConnectionRole,
        item: UseEntry,
        owner: &str,
        path: &str,
    ) -> Result<(), ConfigError> {
        for name in &item.with {
            let technology = self.technology(name, Some(owner));
            let plain = match role {
                ConnectionRole::ImplementedWith if item.readme => {
                    return Err(self.error(
                        name.span(),
                        "readme applies to integrates and supports; use main for built",
                    ));
                }
                ConnectionRole::ImplementedWith => &mut project.implemented_with,
                ConnectionRole::Integrates => &mut project.integrates,
                ConnectionRole::Targets => &mut project.targets,
            };

            if item.readme && !plain.contains(&technology) {
                plain.push(technology.clone());
            }

            self.record
                .note(&format!("{path}.{technology}"), &item.purpose, Origin::Set);

            // A plain reference already states the relationship when there is nothing to add.
            if item.purpose.is_empty() && item.package.is_none() && plain.contains(&technology) {
                continue;
            }

            project.connections.push(ConnectionConfig {
                technology,
                role,
                purpose: item.purpose.clone(),
                package: item.package.clone(),
            });
        }

        Ok(())
    }

    fn component(&mut self, entry: ComponentEntry, owner: &str) -> ComponentConfig {
        let mut names = |list: &[Spanned<String>]| {
            list.iter()
                .map(|name| self.technology(name, Some(owner)))
                .collect()
        };

        ComponentConfig {
            integrates: names(&entry.integrates),
            targets: names(&entry.supports),
            id: entry.id,
            label: entry.label,
            kind: entry.kind,
            scope: entry.scope,
            summary: entry.summary,
            details: entry.details,
        }
    }

    fn publication(
        &mut self,
        group: Group<'_>,
        entry: Packages,
    ) -> Result<OrganizationPublication, ConfigError> {
        let at = |field: &str| format!("{}.{field}", group.path);
        let owner = self
            .record
            .optional(&at("nuget_owner"), entry.nuget_owner, || {
                group.nuget.map(str::to_owned)
            });
        let release_policy = self.record.pick(
            &at("release_lines"),
            entry.release_lines,
            Origin::Derived,
            || group.public && owner.is_some(),
        );
        let show_in_readme = self.record.pick(
            &at("show_in_readme"),
            entry.show_in_readme,
            Origin::Default,
            || true,
        );
        let mut family = PublicationFamily {
            release_policy,
            accent: entry.accent.map(|[dark, light]| IconColor { dark, light }),
            ..Default::default()
        };
        let mut packages = Vec::new();
        let mut label_overrides = BTreeMap::new();
        let mut badges = Vec::new();

        for (position, known) in entry.known.into_iter().enumerate() {
            let span = known.span();
            let mut known = known.into_inner();

            if let Some(icon) = self.package_icon(&group, position, &known)? {
                self.record.note(
                    &format!("{}.{}.icon", group.path, known.id),
                    &icon,
                    if known.icon.is_some() {
                        Origin::Set
                    } else {
                        Origin::Derived
                    },
                );
                family.package_icons.insert(known.id.clone(), icon);
            }

            if let Some(badge) = self.provider_badge(&known)? {
                badges.push(badge);
            }

            if known.planned {
                let label = known.name.take().ok_or_else(|| {
                    self.error(span, format!("planned package {} needs a name", known.id))
                })?;

                family.planned.push(PlannedPackage {
                    id: known.id,
                    label,
                    summary: known.summary,
                });
                continue;
            }

            if let Some(name) = known.name {
                label_overrides.insert(known.id.clone(), name);
            }

            packages.push(OrganizationPackage {
                url: format!("https://www.nuget.org/packages/{}/", known.id),
                family: known.family.unwrap_or_else(|| group.id.clone()),
                summary: known.summary,
                id: known.id,
            });
        }

        family.badges = self
            .record
            .pick(&at("badges"), entry.badges, Origin::Derived, || badges);

        for badge in &family.badges {
            if let Some(icon) = &badge.icon
                && !icon.starts_with("builtin:")
                && !self.optional_icon(icon, 0..0)?
            {
                return Err(crate::ValidationError::InvalidValue(format!(
                    "{}: icon file \"icons/{icon}.svg\" is missing",
                    at("badges")
                ))
                .into());
            }
        }

        Ok(OrganizationPublication {
            family_info: (family != PublicationFamily::default()).then(|| Box::new(family)),
            label_overrides,
            id: group.id,
            label: group.full_name,
            surface_label: group.name,
            registry: "nuget".into(),
            // An empty owner is replaced by the reader of the surrounding file.
            owner: owner.unwrap_or_default(),
            summary: entry.summary,
            discovery_prefixes: entry.discover,
            label_prefix: entry.prefix,
            core_label: entry.core_name,
            technologies: group.technologies,
            show_in_readme,
            packages,
        })
    }

    /// A package has its own file, or its icon follows from the project and a badge.
    fn package_icon(
        &mut self,
        group: &Group<'_>,
        position: usize,
        known: &KnownPackageEntry,
    ) -> Result<Option<String>, ConfigError> {
        if let Some(name) = &known.icon {
            if known.badge.is_some() {
                return Err(self.error(name.span(), "a package has either an icon or a badge"));
            }

            return self.icon(name).map(Some);
        }

        let badge = match &known.badge {
            Some(name) => Some((name.span(), self.badge(name)?)),
            None => None,
        };
        let project = group
            .icon
            .as_deref()
            .and_then(|name| crate::resolve_icon(&self.icons, name))
            .filter(|icon| icon.is_full())
            .cloned();

        let Some(project) = project else {
            return match badge {
                Some((span, _)) => Err(self.error(
                    span,
                    "a badge needs a project icon whose shapes are in groups",
                )),
                None => Ok(None),
            };
        };

        let icon =
            crate::compose_package_icon(&project, position, badge.as_ref().map(|(_, icon)| icon))
                .map_err(|source| ConfigError::Icon {
                file: format!("package {}", known.id),
                source,
            })?;
        let name = self.free_icon_name(&known.id);

        self.icons.insert(name.clone(), icon);
        self.derived_icons.insert(name.clone());

        Ok(Some(name))
    }

    /// Derive a catalog key from a package identifier, which may be longer than a key.
    fn free_icon_name(&self, package: &str) -> String {
        let name: String = package
            .chars()
            .map(|c| match c {
                'A'..='Z' => c.to_ascii_lowercase(),
                'a'..='z' | '0'..='9' => c,
                _ => '-',
            })
            .collect();
        // The end names the package, while long identifiers share their beginning.
        let name = &name[name.len().saturating_sub(48)..];
        let base = format!("package-{name}");

        if !self.icons.contains_key(&base) {
            return base;
        }

        (2..)
            .map(|number| format!("{base}-{number}"))
            .find(|name| !self.icons.contains_key(name))
            .unwrap_or(base)
    }

    /// A badge with an icon named `provider-<badge>` also appears in the compact row.
    fn provider_badge(
        &mut self,
        known: &KnownPackageEntry,
    ) -> Result<Option<FamilyBadge>, ConfigError> {
        let Some(badge) = &known.badge else {
            return Ok(None);
        };
        let icon = format!("provider-{}", badge.get_ref());

        if !self.optional_icon(&icon, badge.span())? {
            return Ok(None);
        }

        let label = super::catalog::catalog_technology(badge.get_ref())
            .map_or(badge.get_ref().as_str(), |entry| entry.label);

        Ok(Some(FamilyBadge {
            label: label.to_owned(),
            package: Some(known.id.clone()),
            icon: Some(icon),
        }))
    }
}
