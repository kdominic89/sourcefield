//! Projects, package groups and repositories, shared by profiles and organizations.

use std::collections::BTreeSet;

use super::{Document, Inline, number};
use crate::{
    ConnectionConfig, ConnectionRole, Distribution, IconCatalog, IconDefinition,
    OrganizationProject, OrganizationPublication, RepositoryCaptionConfig, RepositoryConfig,
    Visibility,
};

/// Values of the surrounding file that an entry does not have to repeat.
pub(super) struct Surroundings<'a> {
    /// Owner to name at every entry, or nothing if the file has only one.
    pub(super) owner: Option<&'a str>,
    pub(super) account: &'a str,
    pub(super) nuget: Option<&'a str>,
    pub(super) icons: &'a IconCatalog,
}

/// Size and weight, which only a profile decides.
#[derive(Default)]
pub(super) struct Appearance {
    pub(super) size: Option<f32>,
    pub(super) weight: Option<f32>,
}

/// Technologies with a common purpose.
struct Use<'a> {
    with: Vec<&'a str>,
    purpose: &'a str,
    package: Option<&'a str>,
    readme: bool,
}

impl Document {
    pub(super) fn caption(&mut self, caption: Option<&RepositoryCaptionConfig>) {
        let Some(caption) = caption else {
            return;
        };
        let short = RepositoryCaptionConfig {
            source: caption.source,
            ..Default::default()
        };

        if *caption == short {
            self.set("repository_caption", &caption.source);
        } else {
            let names = [
                "source",
                "public_label",
                "private_label",
                "suffix",
                "unavailable",
            ];
            let entry = Inline::of(self.spelling, caption, &names);

            self.raw("repository_caption", &entry);
        }
    }

    pub(super) fn maintainer(&mut self, maintainer: Option<&crate::MaintainerConfig>) {
        if let Some(maintainer) = maintainer {
            let entry = Inline::of(self.spelling, maintainer, &["username", "role", "url"]);

            self.raw("maintainer", &entry);
        }
    }

    /// Write a project with the packages that it publishes.
    ///
    /// Adds the names of package icons that the reader derives from the project to `derived`.
    pub(super) fn project(
        &mut self,
        project: &OrganizationProject,
        packages: Option<&OrganizationPublication>,
        around: &Surroundings<'_>,
        appearance: &Appearance,
        derived: &mut BTreeSet<String>,
    ) {
        self.header("[[projects]]");
        self.set("id", &project.id);
        self.optional("owner", around.owner.as_ref());
        self.differs("name", &project.surface_label, &project.id);
        self.optional("prefix", project.label_prefix.as_ref());

        let full_name = format!(
            "{}{}",
            project.label_prefix.as_deref().unwrap_or_default(),
            project.surface_label
        );
        self.differs("full_name", &project.label, &full_name);
        self.set("summary", &project.summary);

        if let Some(repository) = &project.repository {
            self.set("repository", local_repository(repository, around.account));
        }

        let visibility = match project.repository {
            Some(_) => Visibility::Public,
            None => Visibility::PrivateAbstract,
        };
        self.differs("visibility", &project.visibility, &visibility);
        self.differs("status", project.status.as_str(), "active");
        self.differs("style", project.visual.as_str(), "core");

        if let Some(icon) = project.icon.as_ref().filter(|icon| **icon != project.id) {
            self.set("icon", icon);
        }

        if let Some(size) = appearance.size {
            self.raw("size", &number(size));
        }

        if let Some(weight) = appearance.weight {
            self.raw("weight", &number(weight));
        }

        self.differs("show_in_readme", &project.show_in_readme, &true);
        self.filled("stack", &project.display_stack);
        self.filled("tags", &project.tags);
        self.relationships(project);
        self.components(project);

        if let Some(packages) = packages {
            self.project_packages(project, packages, around, derived);
        }
    }

    fn relationships(&mut self, project: &OrganizationProject) {
        let built = uses(
            &project.connections,
            ConnectionRole::ImplementedWith,
            &project.implemented_with,
        );
        let mut all = Vec::<&str>::new();

        for name in built.iter().flat_map(|item| &item.with) {
            if !all.contains(name) {
                all.push(name);
            }
        }

        let main: Vec<_> = project
            .implemented_with
            .iter()
            .map(String::as_str)
            .collect();

        if main != all {
            if all.starts_with(&main) {
                self.set("main", &main.len());
            } else {
                self.set("main", &main);
            }
        }

        let integrates = uses(
            &project.connections,
            ConnectionRole::Integrates,
            &project.integrates,
        );
        let supports = uses(
            &project.connections,
            ConnectionRole::Targets,
            &project.targets,
        );

        for (name, items) in [
            ("built", built),
            ("integrates", integrates),
            ("supports", supports),
        ] {
            let items: Vec<_> = items
                .iter()
                .map(|item| {
                    let mut entry = Inline::new(self.spelling);

                    if !item.purpose.is_empty() {
                        entry.set("for", item.purpose);
                    }

                    entry.set("with", &item.with);

                    if let Some(package) = item.package {
                        entry.set("package", package);
                    }

                    if item.readme {
                        entry.set("readme", &true);
                    }

                    entry.finish()
                })
                .collect();

            self.list(name, &items);
        }
    }

    fn components(&mut self, project: &OrganizationProject) {
        let items: Vec<_> = project
            .components
            .iter()
            .map(|component| {
                let mut entry = Inline::new(self.spelling);
                entry.set("id", &component.id);
                entry.set("label", &component.label);
                entry.set("kind", &component.kind);
                entry.set("scope", &component.scope);
                entry.set("summary", &component.summary);
                entry.filled("integrates", &component.integrates);
                entry.filled("supports", &component.targets);
                entry.filled("details", &component.details);

                entry.finish()
            })
            .collect();

        self.list("components", &items);
    }

    fn project_packages(
        &mut self,
        project: &OrganizationProject,
        group: &OrganizationPublication,
        around: &Surroundings<'_>,
        derived: &mut BTreeSet<String>,
    ) {
        self.header("[projects.packages]");
        self.differs("name", &group.surface_label, &project.surface_label);
        self.differs("full_name", &group.label, &project.label);
        self.set("summary", &group.summary);

        if group.technologies != project.implemented_with {
            self.set("technologies", &group.technologies);
        }

        let releases = project.show_in_readme
            && project.repository.is_some()
            && (!group.owner.is_empty() || around.nuget.is_some());
        let policy = group
            .family_info
            .as_ref()
            .is_some_and(|family| family.release_policy);
        self.differs("release_lines", &policy, &releases);

        let icon = project
            .icon
            .as_deref()
            .and_then(|name| crate::resolve_icon(around.icons, name))
            .filter(|icon| icon.is_full());

        self.packages(group, icon, around, derived);
    }

    /// Write packages that belong to no project.
    pub(super) fn package_group(
        &mut self,
        group: &OrganizationPublication,
        around: &Surroundings<'_>,
        derived: &mut BTreeSet<String>,
    ) {
        self.header("[[packages]]");
        self.set("id", &group.id);
        self.optional("owner", around.owner.as_ref());
        self.set("name", &group.surface_label);
        self.differs("full_name", &group.label, &group.surface_label);
        self.set("summary", &group.summary);
        self.filled("technologies", &group.technologies);
        self.packages(group, None, around, derived);
    }

    /// Write the settings that both kinds of package groups share.
    fn packages(
        &mut self,
        group: &OrganizationPublication,
        icon: Option<&IconDefinition>,
        around: &Surroundings<'_>,
        derived: &mut BTreeSet<String>,
    ) {
        let family = group.family_info.as_deref().cloned().unwrap_or_default();

        if !group.owner.is_empty() && around.nuget != Some(group.owner.as_str()) {
            self.set("nuget_owner", &group.owner);
        }

        self.filled("discover", &group.discovery_prefixes);
        self.differs("prefix", group.label_prefix.as_str(), "");
        self.optional("core_name", group.core_label.as_ref());

        if let Some(accent) = &family.accent {
            self.set("accent", &[accent.dark, accent.light]);
        }

        self.differs("show_in_readme", &group.show_in_readme, &true);

        let badges: Vec<_> = family
            .badges
            .iter()
            .map(|badge| Inline::of(self.spelling, badge, &["label", "package", "icon"]))
            .collect();
        self.list("badges", &badges);

        let published = group.packages.iter().map(|package| Known {
            id: &package.id,
            name: group.label_overrides.get(&package.id),
            summary: &package.summary,
            family: (package.family != group.id).then_some(&package.family),
            planned: false,
        });
        let planned = family.planned.iter().map(|plan| Known {
            id: &plan.id,
            name: Some(&plan.label),
            summary: &plan.summary,
            family: None,
            planned: true,
        });
        let known: Vec<_> = published
            .chain(planned)
            .enumerate()
            .map(|(position, known)| {
                let name = family.package_icons.get(known.id).filter(|name| {
                    let same = icon
                        .and_then(|icon| crate::compose_package_icon(icon, position, None).ok())
                        .is_some_and(|icon| crate::resolve_icon(around.icons, name) == Some(&icon));

                    if same {
                        derived.insert((*name).clone());
                    }

                    !same
                });

                self.known(&known, name)
            })
            .collect();

        self.list("known", &known);
    }

    fn known(&self, known: &Known<'_>, icon: Option<&String>) -> String {
        let mut entry = Inline::new(self.spelling);
        entry.set("id", known.id);

        if let Some(name) = known.name {
            entry.set("name", name);
        }

        if !known.summary.is_empty() {
            entry.set("summary", known.summary);
        }

        if let Some(family) = known.family {
            entry.set("family", family);
        }

        if let Some(icon) = icon {
            entry.set("icon", icon);
        }

        if known.planned {
            entry.set("planned", &true);
        }

        entry.finish()
    }

    pub(super) fn repository(&mut self, entry: &RepositoryConfig, owner: Option<&str>) {
        self.header("[[repositories]]");
        self.set("id", &entry.id);
        self.optional("owner", owner.as_ref());
        self.set("summary", &entry.summary);

        if let Some(icon) = entry.icon.as_ref().filter(|icon| **icon != entry.id) {
            self.set("icon", icon);
        }

        self.optional("image", entry.image.as_ref());
        self.filled("used_by", &entry.used_by);
    }

    /// Write a distribution without the values that are the same in almost every one.
    pub(super) fn distribution(&mut self, distribution: &Distribution, owner: &str) {
        let mut entry = serde_json::to_value(distribution).unwrap_or_default();
        prune(&mut entry);

        let Some(fields) = entry.as_object_mut() else {
            return;
        };

        for (name, assumed) in [("source", "public"), ("layout", "auto"), ("domain", owner)] {
            if fields.get(name).and_then(|value| value.as_str()) == Some(assumed) {
                fields.remove(name);
            }
        }

        if distribution.enabled {
            fields.remove("enabled");
        } else {
            fields.insert("enabled".into(), false.into());
        }

        self.header("[[distributions]]");

        for name in [
            "id", "domain", "project", "family", "label", "provider", "source", "layout",
            "enabled", "manifest",
        ] {
            if let Some(value) = fields.get(name) {
                self.set(name, value);
            }
        }

        for name in ["members", "transitions"] {
            let items: Vec<_> = fields
                .get(name)
                .and_then(|value| value.as_array())
                .into_iter()
                .flatten()
                .map(|item| self.spelling.json(item))
                .collect();

            self.list(name, &items);
        }
    }
}

/// A package with the name that the page shows.
struct Known<'a> {
    id: &'a str,
    name: Option<&'a String>,
    summary: &'a str,
    family: Option<&'a String>,
    planned: bool,
}

/// Group relationships by purpose and keep their order.
fn uses<'a>(
    connections: &'a [ConnectionConfig],
    role: ConnectionRole,
    plain: &'a [String],
) -> Vec<Use<'a>> {
    let drawn = role != ConnectionRole::ImplementedWith;
    let connections: Vec<_> = connections
        .iter()
        .filter(|connection| connection.role == role)
        .collect();
    let bare: Vec<_> = plain
        .iter()
        .map(String::as_str)
        .filter(|name| {
            !connections
                .iter()
                .any(|connection| connection.technology == *name)
        })
        .collect();
    let mut result = Vec::<Use<'_>>::new();

    if !bare.is_empty() {
        result.push(Use {
            with: bare,
            purpose: "",
            package: None,
            readme: drawn,
        });
    }

    for connection in connections {
        let next = Use {
            with: vec![&connection.technology],
            purpose: &connection.purpose,
            package: connection.package.as_deref(),
            readme: drawn && plain.contains(&connection.technology),
        };

        match result.last_mut() {
            Some(last)
                if (last.purpose, last.package, last.readme)
                    == (next.purpose, next.package, next.readme) =>
            {
                last.with.extend(next.with);
            }
            _ => result.push(next),
        }
    }

    result
}

/// A repository of the same account needs only its name.
fn local_repository<'a>(repository: &'a str, account: &str) -> &'a str {
    repository
        .strip_prefix(account)
        .and_then(|name| name.strip_prefix('/'))
        .unwrap_or(repository)
}

/// Remove empty and unset values, which the reader assumes.
fn prune(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(fields) => {
            for field in fields.values_mut() {
                prune(field);
            }

            fields.retain(|_, field| match field {
                serde_json::Value::Null | serde_json::Value::Bool(false) => false,
                serde_json::Value::String(text) => !text.is_empty(),
                serde_json::Value::Array(items) => !items.is_empty(),
                _ => true,
            });
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(prune),
        _ => {}
    }
}
