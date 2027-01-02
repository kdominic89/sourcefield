//! Reader for the profile of a person or an organization.

use std::collections::{BTreeMap, BTreeSet};

use toml::Spanned;

use super::files::{CollectionEntry, ImportEntry, OwnerEntry, Point, ProfileFile, ReadmeEntry};
use super::layout::Layout;
use super::origins::{EffectiveValue, Origin, Recorder};
use super::projects::Owner;
use super::source::{IconFiles, Source, TechnologyUse};
use super::technologies::Settings;
use crate::{
    CollectionConfig, Config, ConfigError, DomainConfig, OrganizationImport, OrganizationManifest,
    OrganizationProject, OrganizationPublication, OrganizationSource, PresentationConfig,
    ProfileConfig, ProfileVariant, ProjectConfig, PublicationConfig, PublicationLayout,
    RenderConfig,
};

/// Visual weight of projects that the profile describes itself. Imports use a smaller one.
const OWN_WEIGHT: f32 = 0.8;

/// A profile whose imports are not loaded yet.
#[derive(Debug, Clone)]
pub struct AuthoredProfile {
    config: Config,
    deferred: Option<Box<Deferred>>,
    values: Vec<EffectiveValue>,
}

/// Decisions that need the content of every import.
#[derive(Debug, Clone)]
struct Deferred {
    settings: Settings,
    uses: Vec<TechnologyUse>,
    readme: BTreeSet<String>,
    layout: Layout,
    fixed: BTreeMap<String, Point>,
}

impl From<Config> for AuthoredProfile {
    /// Accept a configuration in which every decision is already made.
    fn from(config: Config) -> Self {
        Self {
            config,
            deferred: None,
            values: Vec::new(),
        }
    }
}

impl AuthoredProfile {
    /// Settings that do not depend on imports, such as identity, collection and the imports.
    ///
    /// Places, technologies and references are incomplete until [`Self::resolve`].
    pub fn settings(&self) -> &Config {
        &self.config
    }

    /// Return a configuration that leaves no decision open, which only the earlier format does.
    pub fn into_complete(self) -> Option<Config> {
        self.deferred.is_none().then_some(self.config)
    }

    /// Complete the profile with the loaded imports, in the order of [`Config::imports`].
    ///
    /// Definitions of shared technologies in `organizations` follow the profile afterwards, so
    /// both can be composed. Returned values explain every choice made for the profile.
    pub fn resolve(
        &self,
        organizations: &mut [OrganizationManifest],
    ) -> Result<(Config, Vec<EffectiveValue>), ConfigError> {
        let mut config = self.config.clone();
        let Some(deferred) = &self.deferred else {
            return Ok((config, Vec::new()));
        };
        let mut record = Recorder {
            values: self.values.clone(),
        };
        let (technologies, bindings) = deferred.settings.for_profile(
            &deferred.uses,
            &deferred.readme,
            organizations,
            &mut record,
        )?;

        config.technologies = technologies;
        config.shared_technologies = bindings;
        deferred
            .layout
            .apply(&mut config, &deferred.fixed, organizations, &mut record)?;
        crate::validate::validate_authored_config(&config)?;

        Ok((config, record.values))
    }
}

pub(super) fn read(text: &str, files: &dyn IconFiles) -> Result<AuthoredProfile, ConfigError> {
    let file: ProfileFile = toml::from_str(text)?;
    let mut source = Source::new(text, files);
    let entry = file.profile;
    let variant = entry.variant;
    let display_name = source.record.pick(
        "profile.display_name",
        entry.display_name,
        Origin::Derived,
        || entry.username.clone(),
    );
    let tagline = source
        .record
        .pick("profile.tagline", entry.tagline, Origin::Derived, || {
            entry.headline.clone()
        });
    let profile = ProfileConfig {
        variant,
        maintainer: entry.maintainer,
        username: entry.username,
        display_name,
        organization: entry.organization,
        headline: entry.headline,
        tagline,
        pages_url: entry.pages_url,
        source_url: entry.source_url,
    };
    let collection = collection(file.collection, &profile, &mut source.record);
    let render = render(file.readme, &mut source.record);
    let imports = imports(file.imports, &profile, &mut source)?;
    let mut readme = BTreeSet::new();
    let mut domains = Vec::new();

    if let (Some(_), Some(other)) = (&file.owner, file.owners.first()) {
        return Err(source.error(other.span(), "use either [owner] or [[owners]]"));
    }

    for owner in file.owner.into_iter().chain(file.owners) {
        let owner = owner.into_inner();

        for name in &owner.readme_technologies {
            readme.insert(source.technology(name, None));
        }

        domains.push(domain(owner, &profile, &mut source)?);
    }

    let mut projects = Vec::new();
    let mut publications = Vec::new();
    let mut fixed = BTreeMap::new();

    for entry in file.projects {
        let owner = find_owner(&domains, entry.get_ref().owner.as_ref(), &entry, &source)?;
        let (at, size, weight) = {
            let entry = entry.get_ref();
            (entry.at, entry.size, entry.weight)
        };
        let (project, group) = source.project(entry, &names(owner, &collection))?;
        let weight = source.record.pick(
            &format!("projects.{}.weight", project.id),
            weight,
            Origin::Default,
            || OWN_WEIGHT,
        );

        if let Some(at) = at {
            fixed.insert(project.id.clone(), at);
        }

        publications.extend(group.map(|group| publication(group, &owner.id)));
        projects.push(own_project(project, &owner.id, size, weight));
    }

    for entry in file.packages {
        let owner = find_owner(&domains, entry.get_ref().owner.as_ref(), &entry, &source)?;
        let group = source.package_group(entry.into_inner(), &names(owner, &collection))?;

        publications.push(publication(group, &owner.id));
    }

    let mut repositories = Vec::with_capacity(file.repositories.len());

    for entry in file.repositories {
        let owner = find_owner(&domains, entry.get_ref().owner.as_ref(), &entry, &source)?;
        let mut repository = source.repository(entry, &names(owner, &collection))?;

        repository.domain.clone_from(&owner.id);
        repositories.push(repository);
    }

    let mut distributions = file.distributions;

    if let [owner] = domains.as_slice() {
        for item in distributions
            .iter_mut()
            .filter(|item| item.domain.is_empty())
        {
            item.domain.clone_from(&owner.id);
        }
    }

    let settings = Settings::read(file.technologies, &mut source);
    let layout = Layout::read(file.order, file.layout, &source);
    let presentation = file.presentation;
    let publication_layout = source.record.pick(
        "presentation.publication_layout",
        presentation.publication_layout,
        Origin::Default,
        || PublicationLayout::Compact,
    );

    Ok(AuthoredProfile {
        config: Config {
            // The internal model distinguishes only whether distributions exist.
            version: if distributions.is_empty() { 1 } else { 2 },
            distributions,
            icons: source.icons,
            layout: Default::default(),
            imports,
            shared_technologies: BTreeMap::new(),
            profile,
            presentation: PresentationConfig {
                publication_layout,
                curves: BTreeMap::new(),
                featured: presentation.featured,
                order: Default::default(),
                main_stack: presentation.main_stack,
                supporting_stack: presentation.supporting_stack,
                platforms: presentation.platforms,
                platform_note: presentation.platform_note,
                learning_note: presentation.learning_note,
                hardware: presentation.hardware,
            },
            collection,
            render,
            domains,
            technologies: Vec::new(),
            projects,
            publications,
            repositories,
            interests: file.interests,
            learning: file.learning,
        },
        deferred: Some(Box::new(Deferred {
            settings,
            uses: source.uses,
            readme,
            layout,
            fixed,
        })),
        values: source.record.values,
    })
}

fn collection(
    entry: CollectionEntry,
    profile: &ProfileConfig,
    record: &mut Recorder,
) -> CollectionConfig {
    let personal = profile.variant == ProfileVariant::Personal;
    let mut flag = |name: &str, authored: Option<bool>, default: bool| {
        record.pick(
            &format!("collection.{name}"),
            authored,
            Origin::Default,
            || default,
        )
    };
    let discover = flag(
        "discover_public_repositories",
        entry.discover_public_repositories,
        true,
    );
    let visualize = flag(
        "visualize_discovered_repositories",
        entry.visualize_discovered_repositories,
        false,
    );
    let include_forks = flag("include_forks", entry.include_forks, false);
    let include_archived = flag("include_archived", entry.include_archived, false);
    let collect_contributions = flag("collect_contributions", entry.collect_contributions, true);
    let private_count = flag(
        "collect_private_repository_count",
        entry.collect_private_repository_count,
        false,
    );

    CollectionConfig {
        nuget_owner: record.optional("collection.nuget_owner", entry.nuget_owner, || None),
        github_user: record.pick(
            "collection.github_user",
            entry.github_user,
            Origin::Derived,
            || {
                if personal {
                    profile.username.clone()
                } else {
                    String::new()
                }
            },
        ),
        github_organizations: record.pick(
            "collection.github_organizations",
            entry.github_organizations,
            Origin::Derived,
            || {
                if personal {
                    Vec::new()
                } else {
                    vec![profile.organization.clone()]
                }
            },
        ),
        discover_public_repositories: discover,
        visualize_discovered_repositories: visualize,
        include_forks,
        include_archived,
        collect_contributions,
        collect_private_repository_count: private_count,
        repository_limit: record.pick(
            "collection.repository_limit",
            entry.repository_limit,
            Origin::Default,
            || 100,
        ),
        history_limit: record.pick(
            "collection.history_limit",
            entry.history_limit,
            Origin::Default,
            || 1024,
        ),
        history_daily_days: Some(record.pick(
            "collection.history_daily_days",
            entry.history_daily_days,
            Origin::Default,
            || 90,
        )),
    }
}

fn render(entry: ReadmeEntry, record: &mut Recorder) -> RenderConfig {
    let mut flag = |name: &str, authored: Option<bool>, default: bool| {
        record.pick(&format!("readme.{name}"), authored, Origin::Default, || {
            default
        })
    };
    let show_activity_orbit = flag("show_activity_orbit", entry.show_activity_orbit, true);
    let show_state_hash = flag("show_state_hash", entry.show_state_hash, false);
    let show_interests_in_readme = flag(
        "show_interests_in_readme",
        entry.show_interests_in_readme,
        false,
    );
    let show_technology_labels = flag("show_technology_labels", entry.show_technology_labels, true);

    record.note("readme.height", &entry.height, Origin::Set);

    RenderConfig {
        width: record.pick("readme.width", entry.width, Origin::Default, || 1800),
        height: entry.height,
        motion_seconds: record.pick(
            "readme.motion_seconds",
            entry.motion_seconds,
            Origin::Default,
            || 32,
        ),
        detail_level: record.pick(
            "readme.detail_level",
            entry.detail_level,
            Origin::Default,
            || "abstract".into(),
        ),
        show_activity_orbit,
        show_state_hash,
        show_interests_in_readme,
        show_technology_labels,
    }
}

fn imports(
    entries: Vec<Spanned<ImportEntry>>,
    profile: &ProfileConfig,
    source: &mut Source<'_>,
) -> Result<Vec<OrganizationImport>, ConfigError> {
    entries
        .into_iter()
        .map(|entry| {
            let span = entry.span();
            let entry = entry.into_inner();

            match (entry.repository, entry.path) {
                (None, Some(path)) => {
                    if entry.reference.is_some() {
                        return Err(source.error(span, "ref needs a repository"));
                    }

                    Ok(OrganizationImport {
                        id: entry.id.unwrap_or_else(|| profile.organization.clone()),
                        source: OrganizationSource::Local { path },
                    })
                }
                (Some(repository), path) => {
                    let owner = repository.split('/').next().unwrap_or_default().to_owned();

                    Ok(OrganizationImport {
                        id: entry.id.unwrap_or(owner),
                        source: OrganizationSource::Remote {
                            repository,
                            reference: entry.reference.unwrap_or_else(|| "main".into()),
                            path: path.unwrap_or_else(|| "config/organization.toml".into()),
                        },
                    })
                }
                (None, None) => {
                    Err(source.error(span, "an import needs a repository or the path of a file"))
                }
            }
        })
        .collect()
}

fn domain(
    entry: OwnerEntry,
    profile: &ProfileConfig,
    source: &mut Source<'_>,
) -> Result<DomainConfig, ConfigError> {
    let at = |field: &str| format!("owners.{}.{field}", entry.id);
    let account = source
        .record
        .pick(&at("account"), entry.account, Origin::Derived, || {
            profile.username.clone()
        });
    let label = source
        .record
        .pick(&at("label"), entry.label, Origin::Derived, || {
            account.clone()
        });
    let kind = source
        .record
        .pick(&at("kind"), entry.kind, Origin::Derived, || {
            let personal = profile.variant == ProfileVariant::Personal
                && account.eq_ignore_ascii_case(&profile.username);

            if personal { "account" } else { "organization" }.into()
        });
    let icon = match &entry.icon {
        Some(name) => Some(source.icon(name)?),
        None => None,
    };

    Ok(DomainConfig {
        icon,
        repository_caption: entry
            .repository_caption
            .map(|caption| caption.into_config()),
        maintainer: entry.maintainer,
        id: entry.id,
        label,
        owner: account,
        kind,
        // The layout sets the position once every import is known.
        anchor: [0.0; 2],
        summary: entry.summary,
    })
}

/// A profile with one owner does not have to repeat it at every project.
fn find_owner<'a, T>(
    domains: &'a [DomainConfig],
    name: Option<&Spanned<String>>,
    entry: &Spanned<T>,
    source: &Source<'_>,
) -> Result<&'a DomainConfig, ConfigError> {
    match (name, domains) {
        (Some(name), _) => domains
            .iter()
            .find(|domain| domain.id == *name.get_ref())
            .ok_or_else(|| {
                source.error(name.span(), format!("unknown owner \"{}\"", name.get_ref()))
            }),
        (None, [domain]) => Ok(domain),
        (None, []) => Err(source.error(entry.span(), "the profile needs an [owner]")),
        (None, _) => Err(source.error(entry.span(), "name one of the owners with `owner`")),
    }
}

fn names<'a>(domain: &'a DomainConfig, collection: &'a CollectionConfig) -> Owner<'a> {
    Owner {
        id: &domain.id,
        account: &domain.owner,
        nuget: collection.nuget_owner.as_deref(),
    }
}

fn own_project(
    project: OrganizationProject,
    domain: &str,
    radius: Option<f32>,
    weight: f32,
) -> ProjectConfig {
    ProjectConfig {
        icon: project.icon,
        radius,
        display_stack: project.display_stack,
        label_prefix: project.label_prefix,
        id: project.id,
        label: project.label,
        surface_label: project.surface_label,
        domain: domain.to_owned(),
        visibility: project.visibility,
        status: project.status,
        visual: project.visual,
        // The layout sets the position once every import is known.
        anchor: [0.0; 2],
        weight,
        summary: project.summary,
        repository: project.repository,
        implemented_with: project.implemented_with,
        integrates: project.integrates,
        targets: project.targets,
        connections: project.connections,
        tags: project.tags,
        show_in_readme: project.show_in_readme,
        components: project.components,
    }
}

fn publication(group: OrganizationPublication, domain: &str) -> PublicationConfig {
    PublicationConfig {
        family_info: group.family_info,
        label_overrides: group.label_overrides,
        owner: (!group.owner.is_empty()).then_some(group.owner),
        label_prefix: group.label_prefix,
        core_label: group.core_label,
        discovery_prefixes: group.discovery_prefixes,
        id: group.id,
        label: group.label,
        surface_label: group.surface_label,
        domain: domain.to_owned(),
        registry: group.registry,
        // Compact and detailed layouts arrange groups themselves. `layout.groups` overrides this.
        anchor: [0.0; 2],
        summary: group.summary,
        technologies: group.technologies,
        show_in_readme: group.show_in_readme,
        packages: group
            .packages
            .into_iter()
            .map(|package| crate::PackageConfig {
                anchor: None,
                summary: package.summary,
                id: package.id,
                family: package.family,
                url: package.url,
            })
            .collect(),
    }
}
