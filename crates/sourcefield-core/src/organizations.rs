//! Canonical organization facts and deterministic consumer-owned placement.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::surface_labels::{Footprint, Room};
use crate::{
    ComponentConfig, Config, DomainConfig, PackageConfig, ProjectConfig, PublicationConfig,
    TechnologyConfig, ValidationError, Visibility, validate_config,
};

// Shared by the automatic grid and the final checks for retained or explicit placements.
const PROJECT_GAP: f32 = 32.0;
const DOMAIN_GAP: f32 = 24.0;

/// Supported authored configuration and organization manifest version.
pub const CONFIG_SCHEMA_VERSION: u32 = 1;
/// Unified generated state format produced after the one-time migration.
pub const STATE_SCHEMA_VERSION: u32 = 3;
/// Persisted placement assignments keyed by fully scoped graph node ID.
pub type LayoutAssignments = BTreeMap<String, [f32; 2]>;

/// Canonical organization content, independent of consumer geometry.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrganizationManifest {
    /// Order that applies in every consumer, as organization-local graph IDs. Only the format that
    /// people write can set it. The projects are already sorted, so their list stays empty.
    #[serde(skip)]
    pub order: crate::DisplayOrder,
    /// Organization-owned source bindings with local project references.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub distributions: Vec<crate::Distribution>,
    /// Optional complete orbital motif, including its own rings and satellites.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Canonical repository count policy and text shared by organization consumers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository_caption: Option<crate::RepositoryCaptionConfig>,
    /// Organization-local icon definitions qualified together with project references.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub icons: crate::IconCatalog,
    /// Public maintainer attribution shared by all consumers of this organization.
    #[serde(default)]
    pub maintainer: Option<crate::MaintainerConfig>,
    /// Explicit content format version.
    pub schema_version: u32,
    /// Stable consumer-independent namespace; changing the display name does not change it.
    pub id: String,
    /// Public GitHub organization account.
    pub owner: String,
    /// Approved organization display name.
    pub label: String,
    /// Approved public organization description.
    pub summary: String,
    /// Organization-local technology definitions.
    #[serde(default)]
    pub technologies: Vec<TechnologyConfig>,
    /// Organization-local project definitions without coordinates.
    #[serde(default)]
    pub projects: Vec<OrganizationProject>,
    /// Organization-local registry groups without coordinates.
    #[serde(default)]
    pub publications: Vec<OrganizationPublication>,
    /// Public repositories without a place of their own, in display order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repositories: Vec<crate::RepositoryConfig>,
}

/// Canonical project facts shared by every consumer profile.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrganizationProject {
    /// Optional built-in or organization-local icon key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Stable organization-local project identifier.
    pub id: String,
    /// Full accessible project label.
    pub label: String,
    /// Compact visual project label.
    pub surface_label: String,
    /// Optional display namespace.
    #[serde(default)]
    pub label_prefix: Option<String>,
    /// Approved public or curated private boundary.
    pub visibility: Visibility,
    /// Approved project lifecycle label.
    pub status: String,
    /// Decorative glyph identifier.
    pub visual: String,
    /// Approved public summary.
    pub summary: String,
    /// Public repository identity; absent for curated private content.
    #[serde(default)]
    pub repository: Option<String>,
    /// Approved display stack in authored order.
    #[serde(default)]
    pub display_stack: Vec<String>,
    /// Organization-local implementation technology identifiers.
    #[serde(default)]
    pub implemented_with: Vec<String>,
    /// Organization-local integration technology identifiers.
    #[serde(default)]
    pub integrates: Vec<String>,
    /// Organization-local target technology identifiers.
    #[serde(default)]
    pub targets: Vec<String>,
    /// Technology roles with a purpose or package scope, in addition to the plain references.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connections: Vec<crate::ConnectionConfig>,
    /// Approved categorization labels.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Include this project in the managed README projection.
    #[serde(default)]
    pub show_in_readme: bool,
    /// Approved high-level component descriptions.
    #[serde(default)]
    pub components: Vec<ComponentConfig>,
}

/// Canonical registry publication facts owned by one organization.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrganizationPublication {
    /// Optional projection metadata and unlinked future packages, only for publications.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family_info: Option<Box<crate::PublicationFamily>>,
    /// Explicit compact labels for package IDs whose names do not share a uniform prefix.
    #[serde(default)]
    pub label_overrides: std::collections::BTreeMap<String, String>,
    /// Stable organization-local group identifier, matching its publishing project.
    pub id: String,
    /// Full accessible package group label.
    pub label: String,
    /// Compact visual heading.
    pub surface_label: String,
    /// Public registry identifier.
    pub registry: String,
    /// Verified owner in that registry.
    pub owner: String,
    /// Approved group summary.
    pub summary: String,
    /// Allowed exact package roots and their dot-separated descendants.
    #[serde(default)]
    pub discovery_prefixes: Vec<String>,
    /// Exact prefix removed from compact package labels.
    #[serde(default)]
    pub label_prefix: String,
    /// Optional display label for the package matching the full group label.
    #[serde(default)]
    pub core_label: Option<String>,
    /// Organization-local technology identifiers.
    #[serde(default)]
    pub technologies: Vec<String>,
    /// Include this package group in the managed README projection.
    #[serde(default)]
    pub show_in_readme: bool,
    /// Explicitly selected package facts.
    #[serde(default)]
    pub packages: Vec<OrganizationPackage>,
}

/// A selected public package without consumer-owned positioning.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrganizationPackage {
    /// Public registry package ID.
    pub id: String,
    /// Approved family label.
    pub family: String,
    /// Public HTTPS package URL.
    pub url: String,
    /// Approved public description.
    #[serde(default)]
    pub summary: String,
}

/// Parse a strict versioned manifest; composed references are checked during composition.
pub fn parse_organization(text: &str) -> Result<OrganizationManifest, crate::ConfigError> {
    let manifest: OrganizationManifest = toml::from_str(text)?;

    validate_manifest(&manifest)?;

    Ok(manifest)
}

/// Check everything that one manifest can decide without its importer.
pub(crate) fn validate_manifest(manifest: &OrganizationManifest) -> Result<(), crate::ConfigError> {
    if !matches!(manifest.schema_version, 1 | 2)
        || (manifest.schema_version == 1 && !manifest.distributions.is_empty())
    {
        return Err(crate::ConfigError::Validation(
            ValidationError::UnsupportedVersion,
        ));
    }

    validate_local_id(&manifest.id).map_err(crate::ConfigError::Validation)?;

    if let Some(maintainer) = &manifest.maintainer {
        crate::validate::validate_maintainer(maintainer)?;
    }

    if let Some(caption) = &manifest.repository_caption {
        crate::repository_captions::validate_config(caption)?;
    }

    let occupied = manifest
        .projects
        .iter()
        .filter_map(|project| project.repository.as_deref())
        .map(str::to_ascii_lowercase)
        .collect();

    crate::repositories::validate_entries(&manifest.repositories, occupied, |id| {
        manifest.projects.iter().any(|project| project.id == id)
    })?;
    validate_manifest_icons(manifest).map_err(crate::ConfigError::Validation)?;

    Ok(())
}

/// Compose selected organization facts and stable geometry without mutating inputs.
///
/// Previous assignments retain existing project positions. New projects take the first free
/// slot in display order, or in stable ID order without one. Authored overrides win; stale overrides fail rather than silently
/// hiding a rename or removal. Removed generated assignments are deliberately discarded.
pub fn compose_organizations(
    base: &Config,
    organizations: &[OrganizationManifest],
    previous: &LayoutAssignments,
) -> Result<(Config, LayoutAssignments), ValidationError> {
    crate::validate_icon_catalog(&base.icons)?;
    let mut config = base.clone();
    let mut assignments = BTreeMap::new();
    let mut unused_bindings = base
        .shared_technologies
        .keys()
        .cloned()
        .collect::<BTreeSet<_>>();

    // Inline project sizes also determine the space available to imported domains.
    for project in &mut config.projects {
        let key = format!("project:{}", project.id);

        if let Some(radius) = config.layout.radii.get(&key) {
            project.radius = Some(*radius);
        }

        if let Some(weight) = config.layout.weights.get(&key) {
            project.weight = *weight;
        }

        crate::validate::validate_project_size(project)?;
    }

    if organizations.is_empty() {
        if !unused_bindings.is_empty() {
            return Err(ValidationError::InvalidValue(
                "shared technology bindings require selected canonical organizations".into(),
            ));
        }

        place_remaining(&mut config, previous)?;
        apply_overrides(&mut config, &mut assignments)?;
        arrange(&mut config);
        validate_config(&config)?;

        return Ok((config, assignments));
    }

    let mut scopes = config
        .domains
        .iter()
        .map(|item| item.id.clone())
        .collect::<BTreeSet<_>>();

    let mut field_bottom = config
        .projects
        .iter()
        .filter(|item| !config.layout.unplaced.contains(&item.id))
        .map(|item| item.anchor[1] + 150.0)
        .chain(config.domains.iter().map(|item| item.anchor[1] + 150.0))
        .fold(280.0_f32, f32::max);

    let mut occupied_bottom = config
        .projects
        .iter()
        .filter(|item| !config.layout.unplaced.contains(&item.id))
        .map(|project| Footprint::project(&config, project).bottom())
        .chain(
            config
                .domains
                .iter()
                .map(|domain| Footprint::hub(&config, domain).bottom()),
        )
        .fold(0.0_f32, f32::max);

    for organization in organizations {
        if !matches!(organization.schema_version, 1 | 2)
            || (organization.schema_version == 1 && !organization.distributions.is_empty())
        {
            return Err(ValidationError::UnsupportedVersion);
        }

        validate_local_id(&organization.id)?;

        for binding in &organization.distributions {
            validate_local_id(&binding.id)?;
            validate_local_id(&binding.family)?;

            if !binding.domain.is_empty() && binding.domain != organization.id {
                return Err(ValidationError::InvalidValue(
                    "foreign distribution domain".into(),
                ));
            }

            let mut selected = binding.clone();
            selected.domain.clone_from(&organization.id);
            selected.id = scoped(&organization.id, &binding.id);
            selected.family = scoped(&organization.id, &binding.family);

            if let Some(project) = &binding.project {
                validate_local_id(project)?;
                selected.project = Some(scoped(&organization.id, project));
            }

            config.version = 2;
            config.distributions.push(selected);
        }

        if let Some(maintainer) = &organization.maintainer {
            crate::validate::validate_maintainer(maintainer)?;
        }

        if let Some(caption) = &organization.repository_caption {
            crate::repository_captions::validate_config(caption)?;
        }

        validate_manifest_icons(organization)?;

        for (key, definition) in &organization.icons {
            let key = scoped(&organization.id, key);

            if config
                .icons
                .insert(key.clone(), definition.clone())
                .is_some()
            {
                return Err(ValidationError::DuplicateId(key));
            }
        }

        crate::validate_icon_catalog(&config.icons)?;

        if !scopes.insert(organization.id.clone()) {
            return Err(ValidationError::DuplicateId(organization.id.clone()));
        }

        let domain_key = format!("domain:{}", organization.id);
        let radius = base
            .layout
            .radii
            .get(&domain_key)
            .copied()
            .unwrap_or(crate::DOMAIN_RADIUS);
        // Keep the original grid for normal hubs. Enlarge the separation only where
        // a larger disk or title in the preceding domain would occupy the next region.
        let start_y = (field_bottom + 120.0).max(occupied_bottom + DOMAIN_GAP + radius);
        let shift = if base.layout.overrides.contains_key(&domain_key) {
            0.0
        } else {
            previous
                .get(&domain_key)
                .map_or(0.0, |anchor| (start_y - anchor[1]).max(0.0))
        };

        let project_prefix = format!("project:{}/", organization.id);
        let previous = previous
            .iter()
            .filter(|(key, _)| key.as_str() == domain_key || key.starts_with(&project_prefix))
            .map(|(key, anchor)| (key.clone(), [anchor[0], anchor[1] + shift]))
            .collect::<LayoutAssignments>();

        // Preserve positions within each organization while moving the whole region down
        // when a preceding organization grows. This avoids cross-organization collisions.

        let domain_anchor = placement(
            &domain_key,
            [config.render.width as f32 / 2.0, start_y],
            base,
            &previous,
        );

        // Empty organizations still own visible domain geometry and must reserve their region.
        field_bottom = field_bottom.max(domain_anchor[1] + 160.0);
        assignments.insert(domain_key.clone(), domain_anchor);
        config.domains.push(DomainConfig {
            icon: organization
                .icon
                .as_ref()
                .map(|key| scoped(&organization.id, key)),
            repository_caption: organization.repository_caption.clone(),
            maintainer: organization.maintainer.clone(),
            id: organization.id.clone(),
            label: organization.label.clone(),
            owner: organization.owner.clone(),
            kind: "organization".into(),
            anchor: domain_anchor,
            summary: organization.summary.clone(),
        });

        if !config
            .collection
            .github_organizations
            .iter()
            .any(|owner| owner.eq_ignore_ascii_case(&organization.owner))
        {
            config
                .collection
                .github_organizations
                .push(organization.owner.clone());
        }

        let mut technology_ids = BTreeSet::new();

        for technology in &organization.technologies {
            validate_local_id(&technology.id)?;
            crate::validate::unique_affinities(technology)?;
            technology
                .url
                .as_deref()
                .map_or(Ok(()), crate::validate::safe_url)?;

            if technology
                .affinities
                .iter()
                .any(|affinity| affinity != &organization.id)
            {
                return Err(ValidationError::UnknownDomain {
                    domain: technology
                        .affinities
                        .iter()
                        .find(|affinity| *affinity != &organization.id)
                        .cloned()
                        .unwrap_or_default(),
                    owner: format!("{}/{}", organization.id, technology.id),
                });
            }

            let canonical_id = scoped(&organization.id, &technology.id);

            if !technology_ids.insert(technology.id.as_str()) {
                return Err(ValidationError::DuplicateId(canonical_id));
            }

            if let Some(target) = base.shared_technologies.get(&canonical_id) {
                let shared = config
                    .technologies
                    .iter_mut()
                    .find(|item| item.id == *target)
                    .ok_or_else(|| ValidationError::UnknownTechnology {
                        technology: target.clone(),
                        owner: canonical_id.clone(),
                    })?;

                if shared.label != technology.label || shared.category != technology.category {
                    return Err(ValidationError::InvalidValue(format!(
                        "shared technology definition conflicts: {canonical_id} -> {target}"
                    )));
                }

                if technology.affinities.contains(&organization.id)
                    && !shared.affinities.contains(&organization.id)
                {
                    shared.affinities.push(organization.id.clone());
                }

                shared.url = shared.url.take().or_else(|| technology.url.clone());
                shared.cross_domain |= technology.cross_domain;
                unused_bindings.remove(&canonical_id);
            } else {
                let mut technology = technology.clone();
                technology.id = canonical_id;
                config.technologies.push(technology);
            }
        }

        for entry in &organization.repositories {
            config.repositories.push(entry.scoped(&organization.id));
        }

        let first = config.projects.len();

        // Slot allocation stays independent of authored order; presentation retains that order.
        for project in &organization.projects {
            validate_local_id(&project.id)?;
            let id = scoped(&organization.id, &project.id);
            let key = format!("project:{id}");
            let anchor = placement(&key, [0.0; 2], base, &previous);
            let map_ids = |ids: &[String]| {
                ids.iter()
                    .map(|id| technology_reference(base, &organization.id, id))
                    .collect()
            };

            let mut connections = project.connections.clone();

            for item in &mut connections {
                item.technology = technology_reference(base, &organization.id, &item.technology);
            }

            let mut components = project.components.clone();

            for component in &mut components {
                component.integrates = map_ids(&component.integrates);
                component.targets = map_ids(&component.targets);
            }

            config.projects.push(ProjectConfig {
                icon: project.icon.as_ref().map(|icon| {
                    if icon.starts_with("builtin:") {
                        icon.clone()
                    } else {
                        scoped(&organization.id, icon)
                    }
                }),
                id,
                label: project.label.clone(),
                surface_label: project.surface_label.clone(),
                domain: organization.id.clone(),
                visibility: project.visibility,
                status: project.status.clone(),
                visual: project.visual.clone(),
                anchor,
                weight: base.layout.weights.get(&key).copied().unwrap_or(0.5),
                radius: base.layout.radii.get(&key).copied(),
                summary: project.summary.clone(),
                repository: project.repository.clone(),
                implemented_with: map_ids(&project.implemented_with),
                integrates: map_ids(&project.integrates),
                targets: map_ids(&project.targets),
                connections,
                tags: project.tags.clone(),
                show_in_readme: project.show_in_readme,
                components,
                display_stack: project.display_stack.clone(),
                label_prefix: project.label_prefix.clone(),
            });
        }

        let domain = config.domains.last().expect("composed domain");
        let mut occupied = Vec::with_capacity(organization.projects.len() + 1);
        let mut pending = Vec::new();
        let mut established = Vec::new();

        occupied.push((Footprint::hub(&config, domain), 0.0));

        for item in &config.domains[..config.domains.len() - 1] {
            occupied.push((Footprint::hub(&config, item), DOMAIN_GAP));
        }

        for project in &config.projects[..first] {
            if !config.layout.unplaced.contains(&project.id) {
                occupied.push((Footprint::project(&config, project), PROJECT_GAP));
            }
        }

        // Reserve established slots first, including projects ordered after new arrivals.
        for project in &config.projects[first..] {
            crate::validate::validate_project_size(project)?;

            let key = format!("project:{}", project.id);
            let shape = Footprint::project(&config, project);
            let rank = config.presentation.order.project_rank(&project.id);

            if base.layout.overrides.contains_key(&key) {
                occupied.push((shape, PROJECT_GAP));
            } else if previous.contains_key(&key) {
                established.push((rank, key, shape));
            } else {
                pending.push((rank, key, shape));
            }
        }

        // An authored place can take the earlier position of an automatically placed project.
        for (rank, key, shape) in established {
            if clear(&shape, &occupied) {
                occupied.push((shape, PROJECT_GAP));
            } else {
                pending.push((rank, key, shape));
            }
        }

        // Around an authored hub, a free place nearby fits better than the grid of a new region.
        let around = base.layout.overrides.contains_key(&domain_key)
            && !config.presentation.order.is_empty();
        let mut deferred = Vec::new();

        if around {
            deferred.extend(
                pending
                    .drain(..)
                    .filter_map(|(_, key, _)| key.strip_prefix("project:").map(str::to_owned)),
            );
        }

        pending.sort_unstable_by(|left, right| (left.0, &left.1).cmp(&(right.0, &right.1)));

        for (_, key, shape) in pending {
            let anchor = free_slot(&key, config.render.width, start_y + 210.0, shape, &occupied)?;

            occupied.push((shape.at(anchor), PROJECT_GAP));
            assignments.insert(key, anchor);
        }

        for (shape, _) in occupied {
            occupied_bottom = occupied_bottom.max(shape.bottom());
        }

        for project in &mut config.projects[first..] {
            let key = format!("project:{}", project.id);

            if deferred.contains(&project.id) {
                project.anchor = domain_anchor;
                continue;
            }

            project.anchor = *assignments.entry(key).or_insert(project.anchor);
            field_bottom = field_bottom.max(project.anchor[1] + 160.0);
        }

        config.layout.unplaced.extend(deferred);
    }

    if config.profile.variant == crate::ProfileVariant::Organization {
        if organizations.len() > 1 {
            return Err(ValidationError::InvalidValue(
                "organization profile must select exactly one organization".into(),
            ));
        }

        if let Some(organization) = organizations.first() {
            config.profile.maintainer = organization.maintainer.clone();
        }
    }

    if let Some(bottom) = place_remaining(&mut config, previous)? {
        field_bottom = field_bottom.max(bottom + 160.0);
    }

    let mut group_y = field_bottom.max(occupied_bottom) + 160.0;
    let mut column = 0;
    let mut row_height = 0.0_f32;

    for organization in organizations {
        for publication in &organization.publications {
            validate_local_id(&publication.id)?;
            let id = scoped(&organization.id, &publication.id);
            let key = format!("publication:{id}");
            let x = config.render.width as f32 * (column as f32 + 0.5) / 3.0;
            let anchor = placement(&key, [x, group_y], base, &BTreeMap::new());
            assignments.insert(key, anchor);
            let packages = publication
                .packages
                .iter()
                .enumerate()
                .map(|(index, package)| PackageConfig {
                    id: package.id.clone(),
                    family: package.family.clone(),
                    summary: package.summary.clone(),
                    url: package.url.clone(),
                    anchor: Some(crate::default_package_anchor(anchor, index)),
                })
                .collect();

            let mut family_info = publication.family_info.clone();

            if let Some(family) = &mut family_info {
                for icon in family.icon_references_mut() {
                    if !icon.starts_with("builtin:") {
                        *icon = scoped(&organization.id, icon);
                    }
                }
            }

            config.publications.push(PublicationConfig {
                family_info,
                label_overrides: publication.label_overrides.clone(),
                id,
                label: publication.label.clone(),
                surface_label: publication.surface_label.clone(),
                domain: organization.id.clone(),
                registry: publication.registry.clone(),
                owner: Some(publication.owner.clone()),
                anchor,
                summary: publication.summary.clone(),
                technologies: publication
                    .technologies
                    .iter()
                    .map(|id| technology_reference(base, &organization.id, id))
                    .collect(),
                show_in_readme: publication.show_in_readme,
                discovery_prefixes: publication.discovery_prefixes.clone(),
                packages,
                label_prefix: publication.label_prefix.clone(),
                core_label: publication.core_label.clone(),
            });
            row_height = row_height
                .max(150.0 + publication.packages.len() as f32 * crate::PACKAGE_ROW_SPACING);
            column += 1;

            if column == 3 {
                group_y += row_height;
                row_height = 0.0;
                column = 0;
            }
        }
    }

    if let Some(source) = unused_bindings.first() {
        return Err(ValidationError::InvalidValue(format!(
            "shared technology binding references absent canonical technology: {source}"
        )));
    }

    apply_overrides(&mut config, &mut assignments)?;
    validate_project_collisions(&config, organizations)?;
    validate_cross_domain_collisions(&config)?;
    arrange(&mut config);
    // The approved separator is 115 pixels below the last package center: 51 to
    // the version baseline plus a 64-pixel gap. Footer blocks differ by variant.
    let package_padding = match config.profile.variant {
        crate::ProfileVariant::Personal => 458.0,
        crate::ProfileVariant::Organization => 180.0,
    };

    let bottom = config
        .projects
        .iter()
        .map(|item| item.anchor[1] + 180.0)
        .chain(config.domains.iter().map(|item| item.anchor[1] + 180.0))
        .chain(
            config
                .publications
                .iter()
                .map(|group| group.anchor[1] + package_padding + 50.0),
        )
        .chain(config.publications.iter().flat_map(|group| {
            group
                .packages
                .iter()
                .filter_map(|package| package.anchor.map(|anchor| anchor[1] + package_padding))
        }))
        .fold((config.render.height as f32).max(occupied_bottom), f32::max);

    if !bottom.is_finite() || bottom > 100_000.0 {
        return Err(ValidationError::InvalidValue(
            "layout exceeds 100000-pixel safety boundary".into(),
        ));
    }

    config.render.height = config.render.height.max(bottom.ceil() as u32);
    validate_config(&config)?;

    Ok((config, assignments))
}

/// Follow the display order, which also decides the sequence of package cards in the README.
fn arrange(config: &mut Config) {
    let order = &config.presentation.order;

    config
        .projects
        .sort_by_key(|project| order.project_rank(&project.id));
    config
        .publications
        .sort_by_key(|group| order.publication_rank(&group.id));
}

/// Give projects beyond the authored places a free one, or the one that they already had.
///
/// Returns the lowest center among them. Everything else must already have its final position.
pub(crate) fn place_remaining(
    config: &mut Config,
    previous: &LayoutAssignments,
) -> Result<Option<f32>, ValidationError> {
    let unplaced = std::mem::take(&mut config.layout.unplaced);
    let width = config.render.width as f32;
    let mut places = BTreeMap::new();
    let mut pending = Vec::new();
    let mut occupied = config
        .domains
        .iter()
        .map(|domain| (Footprint::hub(config, domain), DOMAIN_GAP))
        .collect::<Vec<_>>();
    let mut rooms = occupied
        .iter()
        .map(|(shape, _)| shape.room(width, &[]))
        .collect::<Vec<_>>();

    for project in &config.projects {
        let shape = Footprint::project(config, project);

        if unplaced.contains(&project.id) {
            pending.push((project, shape));
        } else {
            rooms.push(shape.room(width, &project.display_stack));
            occupied.push((shape, PROJECT_GAP));
        }
    }

    // Projects outside the README image must not take the best places from visible ones.
    pending.sort_by_key(|(project, _)| {
        let rank = config.presentation.order.project_rank(&project.id);

        (!project.show_in_readme, rank)
    });
    pending.retain(|(project, shape)| {
        let Some(anchor) = previous.get(&format!("project:{}", project.id)) else {
            return true;
        };
        let shape = shape.at(*anchor);

        if !shape.fits_width(width) || !clear(&shape, &occupied) {
            return true;
        }

        rooms.push(shape.room(width, &project.display_stack));
        occupied.push((shape, PROJECT_GAP));
        places.insert(project.id.clone(), *anchor);

        false
    });

    for (project, shape) in pending {
        let hub = config
            .domains
            .iter()
            .find(|domain| domain.id == project.domain)
            .map(|domain| domain.anchor)
            .ok_or_else(|| ValidationError::UnknownDomain {
                owner: project.id.clone(),
                domain: project.domain.clone(),
            })?;
        // Connections run between a hub and its projects, so that area stays free.
        let inner = config
            .projects
            .iter()
            .filter(|other| other.domain == project.domain && !unplaced.contains(&other.id))
            .map(|other| (other.anchor[0] - hub[0]).hypot(other.anchor[1] - hub[1]))
            .fold(f32::INFINITY, f32::min);
        let inner = if inner.is_finite() { inner } else { 0.0 };
        let room = shape.at([0.0; 2]).room(width, &project.display_stack);
        let anchor =
            nearest_place(hub, inner, width, shape, room, &occupied, &rooms).ok_or_else(|| {
                ValidationError::InvalidValue(format!("no free place for project:{}", project.id))
            })?;

        rooms.push(room.at(anchor));
        occupied.push((shape.at(anchor), PROJECT_GAP));
        places.insert(project.id.clone(), anchor);
    }

    for project in &mut config.projects {
        if let Some(anchor) = places.get(&project.id) {
            project.anchor = *anchor;
        }
    }

    let lowest = places.values().map(|anchor| anchor[1]).reduce(f32::max);

    if let Some(lowest) = lowest {
        config.render.height = config.render.height.max((lowest + 180.0).ceil() as u32);
    }

    Ok(lowest)
}

/// Find the free grid position closest to the hub, but not closer than its other projects.
fn nearest_place(
    hub: [f32; 2],
    inner: f32,
    width: f32,
    shape: Footprint<'_>,
    room: Room,
    occupied: &[(Footprint<'_>, f32)],
    rooms: &[Room],
) -> Option<[f32; 2]> {
    const STEP: f32 = 20.0;

    // The header of the artwork begins above the highest entry.
    let top = rooms.iter().map(|room| room.top).fold(hub[1], f32::min) - room.top;
    // Below everything else there is always space.
    let bottom = rooms.iter().map(|room| room.bottom).fold(hub[1], f32::max) - room.top + STEP;
    let distance = |[x, y]: [f32; 2]| (x - hub[0]).hypot(y - hub[1]);
    let rows = ((bottom - top) / STEP).ceil() as usize + 1;
    let columns = (width / STEP) as usize + 1;

    (0..rows)
        .flat_map(|row| {
            (0..columns).map(move |column| [column as f32 * STEP, (top + row as f32 * STEP).ceil()])
        })
        .filter(|anchor| {
            let room = room.at(*anchor);

            distance(*anchor) >= inner
                && room.fits_width(width)
                && shape.at(*anchor).fits_width(width)
                && rooms.iter().all(|other| room.clears(other))
                && clear(&shape.at(*anchor), occupied)
        })
        .min_by(|left, right| distance(*left).total_cmp(&distance(*right)))
}

/// Whether a shape keeps the distance that each reserved one demands.
fn clear(shape: &Footprint<'_>, occupied: &[(Footprint<'_>, f32)]) -> bool {
    occupied
        .iter()
        .all(|(other, gap)| shape.clears(other, *gap))
}

/// Locate a deterministic nonoverlapping project slot, leaving room for its title.
fn free_slot(
    key: &str,
    width: u32,
    top: f32,
    shape: Footprint<'_>,
    occupied: &[(Footprint<'_>, f32)],
) -> Result<[f32; 2], ValidationError> {
    // Every row shares the same columns. Only the center allows the full canvas width.
    let width = width as f32;
    let columns = [0.5, 1.5, 2.5].map(|column| {
        let x = width * column / 3.0;

        shape.at([x, top]).fits_width(width).then_some(x)
    });

    if columns[1].is_none() {
        return Err(ValidationError::InvalidValue(format!(
            "surface label cannot fit canvas for {key}. Shorten the surface label or prefix."
        )));
    }

    for row in 0..400 {
        for x in columns.into_iter().flatten() {
            let anchor = [x, top + row as f32 * 240.0];
            let candidate = shape.at(anchor);

            if clear(&candidate, occupied) {
                return Ok(anchor);
            }
        }
    }

    Err(ValidationError::InvalidValue(format!(
        "no free slot for {key} in the automatic layout grid"
    )))
}

fn placement(
    key: &str,
    default: [f32; 2],
    base: &Config,
    previous: &LayoutAssignments,
) -> [f32; 2] {
    base.layout
        .overrides
        .get(key)
        .or_else(|| previous.get(key))
        .copied()
        .unwrap_or(default)
}

fn scoped(scope: &str, id: &str) -> String {
    format!("{scope}/{id}")
}

/// Preserve organization scopes and organization-local IDs across their shared consumers.
pub(crate) fn validate_local_id(id: &str) -> Result<(), ValidationError> {
    if id.is_empty()
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
    {
        return Err(ValidationError::InvalidValue(format!(
            "invalid local identifier: {id}"
        )));
    }

    Ok(())
}

/// Resolve overrides only against selected content so stale identifiers cannot hide mistakes.
fn apply_overrides(
    config: &mut Config,
    assignments: &mut LayoutAssignments,
) -> Result<(), ValidationError> {
    let mut radius_ids = config.layout.radii.keys().cloned().collect::<BTreeSet<_>>();
    let mut weight_ids = config
        .layout
        .weights
        .keys()
        .cloned()
        .collect::<BTreeSet<_>>();

    for domain in &config.domains {
        radius_ids.remove(&format!("domain:{}", domain.id));
    }

    // Sizes were resolved before measuring both inline and imported projects.
    for project in &config.projects {
        if radius_ids.is_empty() && weight_ids.is_empty() {
            break;
        }

        let key = format!("project:{}", project.id);
        radius_ids.remove(&key);
        weight_ids.remove(&key);
    }

    if let Some(key) = radius_ids.first() {
        return Err(ValidationError::InvalidValue(format!(
            "domain or project radius override references absent item: {key}"
        )));
    }

    if let Some(key) = weight_ids.first() {
        return Err(ValidationError::InvalidValue(format!(
            "project weight override references absent item: {key}"
        )));
    }

    let mut remaining = config
        .layout
        .overrides
        .keys()
        .cloned()
        .collect::<BTreeSet<_>>();

    for (key, anchor) in config
        .domains
        .iter_mut()
        .map(|item| (format!("domain:{}", item.id), &mut item.anchor))
        .chain(
            config
                .projects
                .iter_mut()
                .map(|item| (format!("project:{}", item.id), &mut item.anchor)),
        )
        .chain(
            config
                .publications
                .iter_mut()
                .map(|item| (format!("publication:{}", item.id), &mut item.anchor)),
        )
    {
        if let Some(value) = config.layout.overrides.get(&key) {
            *anchor = *value;
            remaining.remove(&key);
        }

        assignments.insert(key, *anchor);
    }

    for package in config
        .publications
        .iter_mut()
        .flat_map(|group| &mut group.packages)
    {
        let key = format!("package:{}", package.id);

        if let Some(value) = config.layout.overrides.get(&key) {
            package.anchor = Some(*value);
            remaining.remove(&key);
            assignments.insert(key, *value);
        }
    }

    if let Some(key) = remaining.first() {
        return Err(ValidationError::InvalidValue(format!(
            "layout override references absent item: {key}"
        )));
    }

    Ok(())
}

/// Authored and retained placements are authoritative but must still fit without overlapping.
fn validate_project_collisions(
    config: &Config,
    organizations: &[OrganizationManifest],
) -> Result<(), ValidationError> {
    for organization in organizations {
        let projects = config
            .projects
            .iter()
            .filter(|project| project.domain == organization.id)
            .collect::<Vec<_>>();

        let domain = config
            .domains
            .iter()
            .find(|domain| domain.id == organization.id)
            .expect("composed domain");

        for (index, project) in projects.iter().enumerate() {
            let radius = crate::project_radius(project);

            if project.anchor[0] < radius
                || project.anchor[0] + radius > config.render.width as f32
                || (project.anchor[0] - domain.anchor[0])
                    .hypot(project.anchor[1] - domain.anchor[1])
                    < radius + config.domain_radius(domain)
            {
                return Err(ValidationError::InvalidValue(format!(
                    "project bounds or domain collision: {}",
                    project.id
                )));
            }

            for other in &projects[index + 1..] {
                if (project.anchor[0] - other.anchor[0]).hypot(project.anchor[1] - other.anchor[1])
                    < radius + crate::project_radius(other) + PROJECT_GAP
                {
                    return Err(ValidationError::InvalidValue(format!(
                        "project collision: {} and {}",
                        project.id, other.id
                    )));
                }
            }
        }
    }

    Ok(())
}

/// Cross-domain overrides are checked globally rather than only within each imported region.
fn validate_cross_domain_collisions(config: &Config) -> Result<(), ValidationError> {
    let nodes = config
        .domains
        .iter()
        .map(|domain| {
            (
                domain.id.as_str(),
                domain.id.as_str(),
                domain.anchor,
                config.domain_radius(domain),
            )
        })
        .chain(config.projects.iter().map(|project| {
            (
                project.id.as_str(),
                project.domain.as_str(),
                project.anchor,
                crate::project_radius(project),
            )
        }))
        .collect::<Vec<_>>();

    for (index, (id, domain, center, radius)) in nodes.iter().enumerate() {
        for (other_id, other_domain, other, other_radius) in &nodes[index + 1..] {
            if domain != other_domain
                && (center[0] - other[0]).hypot(center[1] - other[1])
                    < radius + other_radius + DOMAIN_GAP
            {
                return Err(ValidationError::InvalidValue(format!(
                    "cross-domain collision: {id} and {other_id}"
                )));
            }
        }
    }

    Ok(())
}

/// Resolve explicit shared identities before graph references are built, avoiding duplicate nodes.
fn technology_reference(config: &Config, scope: &str, local_id: &str) -> String {
    let canonical_id = scoped(scope, local_id);

    config
        .shared_technologies
        .get(&canonical_id)
        .cloned()
        .unwrap_or(canonical_id)
}

/// A manifest can reference only its own local definitions or the reserved built-in catalog.
fn validate_manifest_icons(manifest: &OrganizationManifest) -> Result<(), ValidationError> {
    for key in manifest.icons.keys() {
        crate::validate_local_icon_id(key)?;
    }

    crate::validate_icon_catalog(&manifest.icons)?;

    if let Some(key) = &manifest.icon {
        crate::validate_local_icon_id(key)?;
        crate::orbital::validate_hub(&manifest.icons, key)?;
    }

    let projects = manifest
        .projects
        .iter()
        .filter_map(|project| project.icon.as_deref());
    let families = manifest
        .publications
        .iter()
        .filter_map(|group| group.family_info.as_deref())
        .flat_map(crate::PublicationFamily::icon_references);

    let repositories = manifest
        .repositories
        .iter()
        .filter_map(|entry| entry.icon.as_deref());

    for icon in projects.chain(families).chain(repositories) {
        if !icon.starts_with("builtin:") {
            crate::validate_local_icon_id(icon)?;
        }

        crate::validate_icon_reference(&manifest.icons, icon)?;
    }

    Ok(())
}
