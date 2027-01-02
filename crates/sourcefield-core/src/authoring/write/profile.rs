//! Writer for the profile of a person or an organization.

use std::collections::{BTreeMap, BTreeSet};

use super::entries::{Appearance, Surroundings};
use super::organization::local;
use super::technologies::{Entry, imported, of_project};
use super::{AuthoredFiles, Document, Inline, Spelling, curve, icon_files, number, point};
use crate::{
    Config, ConfigError, DomainConfig, OrganizationImport, OrganizationManifest,
    OrganizationProject, OrganizationPublication, OrganizationSource, ProfileConfig,
    ProfileVariant, ProjectConfig, PublicationConfig, PublicationLayout,
};

/// Weight of imported projects without a setting of their own.
const IMPORTED_WEIGHT: f32 = 0.5;

/// A profile with everything that decides how its file looks.
pub(crate) struct ProfileContent<'a> {
    /// Content of the profile itself.
    pub(crate) base: &'a Config,
    /// The same profile with its imports, in display order and with every position.
    pub(crate) composed: &'a Config,
    /// Imported content in display order.
    pub(crate) organizations: &'a [OrganizationManifest],
    /// Release lines by name when they do not follow the projects.
    pub(crate) release_lines: &'a [String],
}

/// Write a profile so that reading it again yields the same content at the same places.
pub(crate) fn write_profile(
    content: &ProfileContent<'_>,
    spelling: Spelling,
) -> Result<AuthoredFiles, ConfigError> {
    let base = content.base;
    let mut derived = BTreeSet::new();
    let mut document = Document::new(spelling);

    document.personal(base);
    document.identity(&base.profile);
    document.collection(base);
    document.readme(base);

    for import in &base.imports {
        document.import(import, &base.profile);
    }

    let readme: Vec<_> = base
        .technologies
        .iter()
        .filter(|technology| technology.show_in_readme)
        .map(|technology| technology.id.clone())
        .collect();

    for (position, domain) in base.domains.iter().enumerate() {
        // The list applies to the whole profile, so the first owner carries it.
        let technologies = if position == 0 {
            readme.as_slice()
        } else {
            &[]
        };

        document.owner(domain, base, technologies);
    }

    document.presentation(base);

    let single = base.domains.len() == 1;
    let around = |id: &str| {
        let domain = base.domains.iter().find(|domain| domain.id == id);

        Surroundings {
            owner: domain.filter(|_| !single).map(|domain| domain.id.as_str()),
            account: domain.map_or("", |domain| domain.owner.as_str()),
            nuget: base.collection.nuget_owner.as_deref(),
            icons: &base.icons,
        }
    };
    let own = |id: &str| base.projects.iter().any(|project| project.id == id);
    let projects: Vec<_> = content
        .composed
        .projects
        .iter()
        .filter(|project| own(&project.id))
        .collect();
    let groups: Vec<_> = base.publications.iter().map(shared_publication).collect();
    let common = common_sizes(content.composed);

    for project in &projects {
        let appearance = Appearance {
            size: project
                .radius
                .filter(|_| !common.contains_key(&project.domain)),
            weight: (project.weight != super::super::profile::OWN_WEIGHT).then_some(project.weight),
        };
        // Composition does not touch the content of own projects.
        let packages = groups.iter().find(|group| group.id == project.id);

        document.project(
            &shared_project(project),
            packages,
            &around(&project.domain),
            &appearance,
            &mut derived,
        );
    }

    for (group, authored) in groups.iter().zip(&base.publications) {
        if !own(&group.id) {
            document.package_group(group, &around(&authored.domain), &mut derived);
        }
    }

    for entry in &base.repositories {
        document.repository(entry, around(&entry.domain).owner);
    }

    for distribution in &base.distributions {
        let owner = match base.domains.as_slice() {
            [domain] => domain.id.as_str(),
            _ => "",
        };

        document.distribution(distribution, owner);
    }

    document.technologies(&technologies(content, &readme));
    document.order(
        &project_order(content),
        content.release_lines,
        &leading(content),
    );
    document.layout(content, &common);

    Ok(AuthoredFiles {
        icons: icon_files(&base.icons, &derived)?,
        text: document.text,
    })
}

impl Document {
    /// Plain lists have to precede every table.
    fn personal(&mut self, config: &Config) {
        let interests: Vec<_> = config
            .interests
            .iter()
            .map(|item| {
                let mut entry = Inline::new(self.spelling);
                entry.set("id", &item.id);
                entry.set("label", &item.label);
                entry.set("summary", &item.summary);

                if item.show_in_readme {
                    entry.set("show_in_readme", &true);
                }

                entry.finish()
            })
            .collect();
        let learning: Vec<_> = config
            .learning
            .iter()
            .map(|item| Inline::of(self.spelling, item, &["id", "label", "url", "interest"]))
            .collect();

        self.list("interests", &interests);
        self.list("learning", &learning);
    }

    fn identity(&mut self, profile: &ProfileConfig) {
        self.header("[profile]");
        self.set("variant", &profile.variant);
        self.set("username", &profile.username);
        self.differs("display_name", &profile.display_name, &profile.username);
        self.set("organization", &profile.organization);
        self.set("headline", &profile.headline);
        self.differs("tagline", &profile.tagline, &profile.headline);
        self.set("pages_url", &profile.pages_url);
        self.set("source_url", &profile.source_url);
        self.maintainer(profile.maintainer.as_ref());
    }

    fn collection(&mut self, config: &Config) {
        let collection = &config.collection;
        let (user, organizations) = match config.profile.variant {
            ProfileVariant::Personal => (config.profile.username.clone(), Vec::new()),
            ProfileVariant::Organization => {
                (String::new(), vec![config.profile.organization.clone()])
            }
        };
        let start = self.text.len();

        self.header("[collection]");
        let empty = self.text.len();

        self.optional("nuget_owner", collection.nuget_owner.as_ref());
        self.differs("github_user", &collection.github_user, &user);
        self.differs(
            "github_organizations",
            &collection.github_organizations,
            &organizations,
        );

        for (name, value, assumed) in [
            (
                "discover_public_repositories",
                collection.discover_public_repositories,
                true,
            ),
            (
                "visualize_discovered_repositories",
                collection.visualize_discovered_repositories,
                false,
            ),
            ("include_forks", collection.include_forks, false),
            ("include_archived", collection.include_archived, false),
            (
                "collect_contributions",
                collection.collect_contributions,
                true,
            ),
            (
                "collect_private_repository_count",
                collection.collect_private_repository_count,
                false,
            ),
        ] {
            self.differs(name, &value, &assumed);
        }

        self.differs("repository_limit", &collection.repository_limit, &100);

        if self.text.len() == empty {
            self.text.truncate(start);
        }
    }

    fn readme(&mut self, config: &Config) {
        let render = &config.render;

        self.header("[readme]");
        self.differs("width", &render.width, &1800);
        self.set("height", &render.height);
        self.differs("motion_seconds", &render.motion_seconds, &32);
        self.differs("detail_level", render.detail_level.as_str(), "abstract");

        for (name, value, assumed) in [
            ("show_activity_orbit", render.show_activity_orbit, true),
            ("show_state_hash", render.show_state_hash, false),
            (
                "show_interests_in_readme",
                render.show_interests_in_readme,
                false,
            ),
            (
                "show_technology_labels",
                render.show_technology_labels,
                true,
            ),
        ] {
            self.differs(name, &value, &assumed);
        }
    }

    fn import(&mut self, import: &OrganizationImport, profile: &ProfileConfig) {
        self.header("[[imports]]");

        match &import.source {
            OrganizationSource::Local { path } => {
                self.differs("id", &import.id, &profile.organization);
                self.set("path", path);
            }
            OrganizationSource::Remote {
                repository,
                reference,
                path,
            } => {
                let owner = repository.split('/').next().unwrap_or_default();

                self.differs("id", import.id.as_str(), owner);
                self.set("repository", repository);
                self.differs("ref", reference.as_str(), "main");
                self.differs("path", path.as_str(), "config/organization.toml");
            }
        }
    }

    fn owner(&mut self, domain: &DomainConfig, config: &Config, technologies: &[String]) {
        let profile = &config.profile;
        let personal = profile.variant == ProfileVariant::Personal
            && domain.owner.eq_ignore_ascii_case(&profile.username);

        self.header(if config.domains.len() == 1 {
            "[owner]"
        } else {
            "[[owners]]"
        });
        self.set("id", &domain.id);
        self.differs("label", &domain.label, &domain.owner);
        self.differs("account", &domain.owner, &profile.username);
        self.differs(
            "kind",
            domain.kind.as_str(),
            if personal { "account" } else { "organization" },
        );
        self.set("summary", &domain.summary);
        self.optional("icon", domain.icon.as_ref());
        self.caption(domain.repository_caption.as_ref());
        self.maintainer(domain.maintainer.as_ref());
        self.filled("readme_technologies", technologies);
    }

    fn presentation(&mut self, config: &Config) {
        let presentation = &config.presentation;
        let start = self.text.len();

        self.header("[presentation]");
        let empty = self.text.len();

        self.differs(
            "publication_layout",
            &presentation.publication_layout,
            &PublicationLayout::Compact,
        );
        self.filled("featured", &presentation.featured);
        self.filled("main_stack", &presentation.main_stack);
        self.filled("supporting_stack", &presentation.supporting_stack);
        self.filled("platforms", &presentation.platforms);
        self.differs("platform_note", presentation.platform_note.as_str(), "");
        self.differs("learning_note", presentation.learning_note.as_str(), "");

        let hardware: Vec<_> = presentation
            .hardware
            .iter()
            .map(|item| Inline::of(self.spelling, item, &["label", "detail", "icon"]))
            .collect();
        self.list("hardware", &hardware);

        if self.text.len() == empty {
            self.text.truncate(start);
        }
    }

    /// Write one hub for every owner. Its places follow the display order of the projects.
    fn layout(&mut self, content: &ProfileContent<'_>, common: &BTreeMap<String, f32>) {
        let (base, composed) = (content.base, content.composed);
        let curves = &base.presentation.curves;
        let mut adjusted = Vec::new();

        for domain in &composed.domains {
            let key = format!("domain:{}", domain.id);
            let mut slots = Vec::new();

            for project in composed
                .projects
                .iter()
                .filter(|project| project.domain == domain.id)
            {
                let route = curves.get(&format!("project:{}", project.id)).map(curve);
                let imported = !base.projects.iter().any(|own| own.id == project.id);
                let mut entry = Inline::new(self.spelling);

                // Places belong to the README image, so a project outside it needs its own entry.
                if project.show_in_readme {
                    let mut slot = Inline::new(self.spelling);
                    slot.raw("at", point(project.anchor));

                    if let Some(route) = route {
                        slot.raw("curve", route);
                    }

                    slots.push(slot.finish());
                } else {
                    entry.raw("at", point(project.anchor));

                    if let Some(route) = route {
                        entry.raw("curve", route);
                    }
                }

                // Own projects carry size and weight themselves.
                if imported {
                    if let Some(size) = project
                        .radius
                        .filter(|_| !common.contains_key(&project.domain))
                    {
                        entry.raw("size", number(size));
                    }

                    if project.weight != IMPORTED_WEIGHT {
                        entry.raw("weight", number(project.weight));
                    }
                }

                if !entry.is_empty() {
                    adjusted.push((project.id.clone(), entry.finish()));
                }
            }

            self.header("[[layout.hubs]]");
            self.set("id", &domain.id);
            self.raw("at", &point(domain.anchor));

            if let Some(size) = composed.layout.radii.get(&key) {
                self.raw("size", &number(*size));
            }

            if let Some(size) = common.get(&domain.id) {
                self.raw("project_size", &number(*size));
            }

            if let Some(route) = curves.get(&key) {
                self.raw("curve", &curve(route));
            }

            self.list("slots", &slots);
        }

        self.places("[layout.projects]", adjusted);

        let legacy = base.presentation.publication_layout.is_legacy();
        let mut groups = overrides(base, "publication:");
        let mut packages = overrides(base, "package:");

        if legacy {
            for group in &base.publications {
                groups.entry(group.id.clone()).or_insert(group.anchor);

                for package in &group.packages {
                    if let Some(at) = package.anchor {
                        packages.entry(package.id.clone()).or_insert(at);
                    }
                }
            }
        }

        let spelled = |places: BTreeMap<String, [f32; 2]>| {
            places.into_iter().map(|(id, at)| (id, point(at))).collect()
        };

        self.places("[layout.groups]", spelled(groups));
        self.places("[layout.packages]", spelled(packages));
    }

    fn places(&mut self, header: &str, entries: Vec<(String, String)>) {
        if entries.is_empty() {
            return;
        }

        self.header(header);

        for (id, value) in entries {
            let key = self.spelling.key(&id);

            self.raw(&key, &value);
        }
    }
}

fn overrides(config: &Config, kind: &str) -> BTreeMap<String, [f32; 2]> {
    config
        .layout
        .overrides
        .iter()
        .filter_map(|(id, at)| Some((id.strip_prefix(kind)?.to_owned(), *at)))
        .collect()
}

/// Sizes that all projects of an owner share.
fn common_sizes(composed: &Config) -> BTreeMap<String, f32> {
    composed
        .domains
        .iter()
        .filter_map(|domain| {
            let mut sizes = composed
                .projects
                .iter()
                .filter(|project| project.domain == domain.id)
                .map(|project| project.radius);
            let first = sizes.next()??;

            sizes
                .all(|size| size == Some(first))
                .then(|| (domain.id.clone(), first))
        })
        .collect()
}

/// Name an organization as a whole when its projects follow each other in its own order.
fn project_order(content: &ProfileContent<'_>) -> Vec<String> {
    let all: Vec<_> = content
        .composed
        .projects
        .iter()
        .map(|project| project.id.clone())
        .collect();
    let mut result = all.clone();

    for organization in content.organizations {
        let block: Vec<_> = organization
            .projects
            .iter()
            .map(|project| format!("{}/{}", organization.id, project.id))
            .collect();
        let Some(start) = result.iter().position(|id| block.first() == Some(id)) else {
            continue;
        };

        if result[start..].starts_with(&block) {
            result.splice(start..start + block.len(), [organization.id.clone()]);
        }
    }

    // A single organization already decides everything itself.
    if let [only] = result.as_slice()
        && !all.contains(only)
    {
        return Vec::new();
    }

    result
}

/// Technologies that lead their group, unless the organizations already say the same.
fn leading(content: &ProfileContent<'_>) -> Vec<String> {
    let base = content.base;
    let written = &base.presentation.order.technologies;
    let inherited = content.organizations.iter().flat_map(|organization| {
        organization.order.technologies.iter().map(|id| {
            let scoped = format!("{}/{}", organization.id, local(id));
            let id = base.shared_technologies.get(&scoped).unwrap_or(&scoped);

            format!("technology:{id}")
        })
    });

    if inherited.eq(written.iter().cloned()) {
        return Vec::new();
    }

    written
        .iter()
        .map(|id| {
            let id = local(id);

            // The file names a technology of an organization without its owner.
            id.rsplit_once('/').map_or(id, |(_, name)| name).to_owned()
        })
        .collect()
}

fn technologies<'a>(content: &ProfileContent<'a>, readme: &[String]) -> Vec<Entry<'a>> {
    let (base, composed) = (content.base, content.composed);
    let mut owners = BTreeMap::<String, Vec<String>>::new();
    let mut mentioned: BTreeSet<String> = readme.iter().cloned().collect();

    for project in &base.projects {
        for id in of_project(&shared_project(project)) {
            let owners = owners.entry(id.clone()).or_default();

            if !owners.contains(&project.domain) {
                owners.push(project.domain.clone());
            }

            mentioned.insert(id.clone());
        }
    }

    mentioned.extend(
        base.publications
            .iter()
            .flat_map(|group| group.technologies.iter().cloned()),
    );

    let mut counts = BTreeMap::<&str, usize>::new();

    for organization in content.organizations {
        for item in &organization.technologies {
            *counts.entry(&item.id).or_default() += 1;

            if item.affinities.contains(&organization.id) {
                owners
                    .entry(item.id.clone())
                    .or_default()
                    .push(organization.id.clone());
            }
        }
    }

    composed
        .technologies
        .iter()
        .filter(|item| base.technologies.iter().any(|own| own.id == item.id))
        .map(|technology| {
            let owners = owners.remove(&technology.id).unwrap_or_default();

            Entry {
                imported: imported(content.organizations, &technology.id),
                // Without an entry, the number of owners decides whether it counts as shared.
                shared: technology.affinities.len() > 1,
                owners,
                mentioned: mentioned.contains(&technology.id)
                    || counts.get(technology.id.as_str()).copied() > Some(1),
                technology,
            }
        })
        .collect()
}

/// View an own project like one of an organization, since both look the same in the file.
fn shared_project(project: &ProjectConfig) -> OrganizationProject {
    let project = project.clone();

    OrganizationProject {
        icon: project.icon,
        id: project.id,
        label: project.label,
        surface_label: project.surface_label,
        label_prefix: project.label_prefix,
        visibility: project.visibility,
        status: project.status,
        visual: project.visual,
        summary: project.summary,
        repository: project.repository,
        display_stack: project.display_stack,
        implemented_with: project.implemented_with,
        integrates: project.integrates,
        targets: project.targets,
        connections: project.connections,
        tags: project.tags,
        show_in_readme: project.show_in_readme,
        components: project.components,
    }
}

fn shared_publication(group: &PublicationConfig) -> OrganizationPublication {
    let group = group.clone();

    OrganizationPublication {
        family_info: group.family_info,
        label_overrides: group.label_overrides,
        id: group.id,
        label: group.label,
        surface_label: group.surface_label,
        registry: group.registry,
        owner: group.owner.unwrap_or_default(),
        summary: group.summary,
        discovery_prefixes: group.discovery_prefixes,
        label_prefix: group.label_prefix,
        core_label: group.core_label,
        technologies: group.technologies,
        show_in_readme: group.show_in_readme,
        packages: group
            .packages
            .into_iter()
            .map(|package| crate::OrganizationPackage {
                id: package.id,
                family: package.family,
                url: package.url,
                summary: package.summary,
            })
            .collect(),
    }
}
