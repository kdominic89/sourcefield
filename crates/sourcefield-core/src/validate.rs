use std::collections::BTreeSet;

use thiserror::Error;

use crate::{Config, NodeKind, ProfileState, Visibility};

/// A configuration or generated state violates the public graph contract.
#[derive(Debug, Error)]
pub enum ValidationError {
    /// Only the currently supported configuration schema can be interpreted.
    #[error("configuration version must be 1 or 2")]
    UnsupportedVersion,
    /// Identifiers must be unique within their graph namespace.
    #[error("duplicate identifier: {0}")]
    DuplicateId(String),
    /// A graph object references a domain that is not configured.
    #[error("unknown domain '{domain}' referenced by {owner}")]
    UnknownDomain {
        /// Missing domain identifier.
        domain: String,
        /// Object containing the invalid reference.
        owner: String,
    },
    /// A graph object references a technology that is not configured.
    #[error("unknown technology '{technology}' referenced by {owner}")]
    UnknownTechnology {
        /// Missing technology identifier.
        technology: String,
        /// Object containing the invalid reference.
        owner: String,
    },
    /// An edge references an absent endpoint.
    #[error("edge references missing node: {0}")]
    MissingNode(String),
    /// The design canvas is below the supported minimum.
    #[error("canvas must be at least 1200 x 640")]
    CanvasTooSmall,
    /// A field contains an unsafe, empty, or otherwise unsupported value.
    #[error("invalid value: {0}")]
    InvalidValue(String),
    /// Curated private project metadata cannot contain a repository URL.
    #[error("private project must not contain a repository URL: {0}")]
    PrivateUrl(String),
}

/// Check graph references, finite geometry, safe links, and the curated private-content boundary.
///
/// Project identities and endpoint counts are content, not schema invariants. This permits
/// legitimate additions and renames without changing validation code.
pub fn validate_config(config: &Config) -> Result<(), ValidationError> {
    validate_configuration(config, ValidationPhase::Resolved)
}

/// Admit selected imported technology affinities and icon namespaces before composition.
pub(crate) fn validate_authored_config(config: &Config) -> Result<(), ValidationError> {
    validate_configuration(config, ValidationPhase::Authored)
}

/// Check both inputs to the project radius before measuring or placing a project.
pub(crate) fn validate_project_size(project: &crate::ProjectConfig) -> Result<(), ValidationError> {
    if project
        .radius
        .is_some_and(|radius| !radius.is_finite() || !(1.0..=200.0).contains(&radius))
    {
        return Err(ValidationError::InvalidValue(format!(
            "project:{} radius must be finite and in 1..=200",
            project.id
        )));
    }

    if !project.weight.is_finite() || !(0.0..=1.0).contains(&project.weight) {
        return Err(ValidationError::InvalidValue(format!(
            "project:{} weight must be finite and in 0..=1",
            project.id
        )));
    }

    Ok(())
}

/// Authored inputs may name selected imports that are unavailable until composition.
#[derive(Clone, Copy)]
enum ValidationPhase {
    Authored,
    Resolved,
}

/// Share admission checks while deferring only references to explicitly selected canonical input.
fn validate_configuration(
    config: &Config,
    references: ValidationPhase,
) -> Result<(), ValidationError> {
    crate::validate_icon_catalog(&config.icons)?;

    let selected = config
        .projects
        .iter()
        .filter_map(|project| project.icon.as_deref());
    let hubs = config
        .domains
        .iter()
        .filter_map(|domain| domain.icon.as_deref());
    let families = config
        .publications
        .iter()
        .filter_map(|item| item.family_info.as_deref())
        .flat_map(crate::PublicationFamily::icon_references);
    let repositories = config
        .repositories
        .iter()
        .filter_map(|entry| entry.icon.as_deref());
    let icons = selected.chain(hubs).chain(families).chain(repositories);

    for icon in icons.clone() {
        if matches!(references, ValidationPhase::Authored)
            && crate::resolve_icon(&config.icons, icon).is_none()
            && let Some((namespace, _)) = icon.split_once('/')
            && config.imports.iter().any(|import| import.id == namespace)
        {
            crate::icons::validate_icon_id(icon)?;
        } else {
            crate::validate_icon_reference(&config.icons, icon)?;
        }
    }

    // Compact cards draw the matching project a second time. Count that expansion
    // even if the current projection only emits the detailed package list.
    let cards = config.projects.iter().filter_map(|project| {
        let icon = project.icon.as_deref()?;
        (!config.presentation.publication_layout.is_legacy()
            && config
                .publications
                .iter()
                .any(|group| group.id == project.id))
        .then_some(icon)
    });

    crate::validate_icon_usage(
        &config.icons,
        icons
            .chain(cards)
            .filter(|icon| crate::resolve_icon(&config.icons, icon).is_some()),
    )?;
    crate::xml_text::validate(config)?;

    let nodes = config
        .domains
        .len()
        .saturating_add(config.technologies.len())
        .saturating_add(
            config
                .projects
                .iter()
                .map(|project| 1 + project.components.len())
                .sum::<usize>(),
        )
        .saturating_add(
            config
                .publications
                .iter()
                .map(|group| {
                    let plans = group
                        .family_info
                        .as_ref()
                        .map_or(0, |info| info.planned.len());

                    1 + group.packages.len() + plans
                })
                .sum::<usize>(),
        )
        .saturating_add(config.interests.len())
        .saturating_add(config.repositories.len());

    let relationships = config
        .projects
        .iter()
        .map(|project| {
            project.implemented_with.len()
                + project.integrates.len()
                + project.targets.len()
                + project.connections.len()
                + project
                    .components
                    .iter()
                    .map(|component| 1 + component.integrates.len() + component.targets.len())
                    .sum::<usize>()
        })
        .sum::<usize>()
        + config
            .technologies
            .iter()
            .map(|technology| technology.affinities.len())
            .sum::<usize>()
        + config
            .repositories
            .iter()
            .map(|entry| entry.used_by.len())
            .sum::<usize>();

    if nodes > crate::MAX_GRAPH_NODES || relationships > crate::MAX_GRAPH_EDGES {
        return Err(ValidationError::InvalidValue(
            "configuration exceeds runtime graph capacity".into(),
        ));
    }

    if !matches!(config.version, 1 | 2) || (config.version == 1 && !config.distributions.is_empty())
    {
        return Err(ValidationError::UnsupportedVersion);
    }

    crate::validate_distributions(config)?;

    if config.profile.variant == crate::ProfileVariant::Organization
        && (config
            .domains
            .iter()
            .any(|domain| domain.kind != "organization")
            || config
                .domains
                .iter()
                .filter(|domain| domain.kind == "organization")
                .count()
                > 1)
    {
        return Err(ValidationError::InvalidValue(
            "organization profile contains unrelated ownership domains".into(),
        ));
    }

    if config.profile.variant == crate::ProfileVariant::Organization {
        let owner = &config.profile.organization;

        if !config.profile.username.eq_ignore_ascii_case(owner)
            || config
                .collection
                .github_organizations
                .iter()
                .any(|selected| !selected.eq_ignore_ascii_case(owner))
            || config
                .domains
                .iter()
                .any(|domain| !domain.owner.eq_ignore_ascii_case(owner))
        {
            return Err(ValidationError::InvalidValue(
                "organization identity and selected owners differ".into(),
            ));
        }

        if !config.domains.is_empty() && config.collection.github_organizations.len() != 1 {
            return Err(ValidationError::InvalidValue(
                "organization profile requires exactly its selected owner".into(),
            ));
        }
    }

    if config.render.width < 1200
        || config.render.height < 640
        || config.render.width > 100000
        || config.render.height > 100000
    {
        return Err(ValidationError::CanvasTooSmall);
    }

    if config.render.motion_seconds == 0
        || !matches!(config.render.detail_level.as_str(), "abstract" | "detailed")
        || config.collection.repository_limit == 0
        || config.collection.repository_limit > 1000
    {
        return Err(ValidationError::InvalidValue(
            "render or collection settings".into(),
        ));
    }

    crate::HistoryRetention::from_config(&config.collection)?;

    if let Some(maintainer) = &config.profile.maintainer {
        validate_maintainer(maintainer)?;
    }

    let mut import_ids = BTreeSet::new();

    for import in &config.imports {
        insert(&mut import_ids, &import.id)?;
    }

    safe_url(&config.profile.pages_url)?;
    safe_url(&config.profile.source_url)?;
    validate_github_handle(&config.profile.username)?;
    validate_github_handle(&config.profile.organization)?;
    if config.profile.variant == crate::ProfileVariant::Personal
        || !config.collection.github_user.is_empty()
    {
        validate_github_handle(&config.collection.github_user)?;
    }

    if let Some(owner) = &config.collection.nuget_owner {
        validate_github_handle(owner)?;
    }

    let mut organizations = BTreeSet::new();

    for organization in &config.collection.github_organizations {
        validate_github_handle(organization)?;

        if config.collection.github_organizations.len() > 1
            && !organizations.insert(organization.to_ascii_lowercase())
        {
            return Err(ValidationError::InvalidValue(format!(
                "duplicate GitHub organization '{organization}'"
            )));
        }
    }

    let mut ids = BTreeSet::new();
    let domains = config
        .domains
        .iter()
        .map(|domain| domain.id.as_str())
        .collect::<BTreeSet<_>>();

    let technologies = config
        .technologies
        .iter()
        .map(|item| item.id.as_str())
        .collect::<BTreeSet<_>>();

    for (canonical_id, target) in &config.shared_technologies {
        if canonical_id
            .split_once('/')
            .is_none_or(|(scope, id)| scope.is_empty() || id.is_empty() || id.contains('/'))
        {
            return Err(ValidationError::InvalidValue(format!(
                "invalid shared technology binding: {canonical_id}"
            )));
        }

        technology_reference(&technologies, target, canonical_id)?;
    }

    for domain in &config.domains {
        insert(&mut ids, &format!("domain:{}", domain.id))?;
        validate_github_handle(&domain.owner)?;

        if let Some(caption) = &domain.repository_caption {
            crate::repository_captions::validate_config(caption)?;
        }

        if let Some(maintainer) = &domain.maintainer {
            validate_maintainer(maintainer)?;
        }

        anchor(domain.anchor, config, "domain", &domain.id)?;
        let radius = config.domain_radius(domain);

        if let Some(icon) = &domain.icon {
            if crate::resolve_icon(&config.icons, icon).is_some() {
                crate::orbital::validate_hub(&config.icons, icon)?;
            }

            crate::orbital::validate_disk(
                domain.anchor,
                radius,
                config.render.width,
                config.render.height,
            )?;
        } else if radius != crate::DOMAIN_RADIUS {
            return Err(ValidationError::InvalidValue(
                "custom radius requires a layered hub".into(),
            ));
        }
    }

    for technology in &config.technologies {
        insert(&mut ids, &format!("technology:{}", technology.id))?;
        unique_affinities(technology)?;
        technology.url.as_deref().map_or(Ok(()), safe_url)?;

        for affinity in &technology.affinities {
            // Consumer capabilities may cross into selected canonical domains before the manifests
            // are loaded. Project and publication ownership still requires an inline domain.
            if matches!(references, ValidationPhase::Authored) && import_ids.contains(affinity) {
                continue;
            }

            domain_reference(&domains, affinity, &technology.id)?;
        }
    }

    for project in &config.projects {
        insert(&mut ids, &format!("project:{}", project.id))?;
        domain_reference(&domains, &project.domain, &project.id)?;
        anchor(project.anchor, config, "project", &project.id)?;
        validate_project_size(project)?;

        if let Some(repository) = &project.repository {
            if project.visibility == Visibility::PrivateAbstract {
                return Err(ValidationError::PrivateUrl(project.id.clone()));
            }

            repository_name(repository)?;

            if config.profile.variant == crate::ProfileVariant::Organization
                && !repository.split_once('/').is_some_and(|(owner, _)| {
                    owner.eq_ignore_ascii_case(&config.profile.organization)
                })
            {
                return Err(ValidationError::InvalidValue(
                    "organization project repository has unrelated owner".into(),
                ));
            }
        }

        for (references, relation) in [
            (&project.implemented_with, "implemented_with"),
            (&project.integrates, "integrates"),
            (&project.targets, "targets"),
        ] {
            technology_references(&technologies, references, &project.id, relation)?;
        }

        for item in &project.connections {
            technology_reference(&technologies, &item.technology, &project.id)?;
        }

        crate::connections::validate_connections(config, project)?;

        for component in &project.components {
            insert(
                &mut ids,
                &format!("component:{}:{}", project.id, component.id),
            )?;
            for (references, relation) in [
                (&component.integrates, "integrates"),
                (&component.targets, "targets"),
            ] {
                technology_references(&technologies, references, &component.id, relation)?;
            }
        }
    }

    let mut packages = BTreeSet::new();
    let mut discovery_roots = Vec::<&str>::new();
    let mut policies = BTreeSet::new();

    for publication in &config.publications {
        if publication.registry != "nuget" {
            return Err(ValidationError::InvalidValue(
                "unsupported package registry".into(),
            ));
        }

        if let Some(owner) = &publication.owner {
            validate_github_handle(owner)?;
        }

        insert(&mut ids, &format!("publication:{}", publication.id))?;
        domain_reference(&domains, &publication.domain, &publication.id)?;
        anchor(publication.anchor, config, "publication", &publication.id)?;
        technology_references(
            &technologies,
            &publication.technologies,
            &publication.id,
            "publication",
        )?;

        for prefix in &publication.discovery_prefixes {
            if !crate::valid_package_id(prefix)
                || discovery_roots.iter().any(|known| {
                    crate::registry::package_id_has_root(known, prefix)
                        || crate::registry::package_id_has_root(prefix, known)
                })
            {
                return Err(ValidationError::InvalidValue(
                    "ambiguous or invalid package discovery root".into(),
                ));
            }

            // WHY: Package node IDs are global. A registry response must never move an
            // authored package into a second group, regardless of declaration order.
            for other in config
                .publications
                .iter()
                .filter(|group| group.id != publication.id)
            {
                if let Some(package) = other
                    .packages
                    .iter()
                    .find(|package| crate::registry::package_id_has_root(&package.id, prefix))
                {
                    return Err(ValidationError::InvalidValue(format!(
                        "discovery root '{prefix}' in {} also selects package '{}' in {}",
                        publication.id, package.id, other.id
                    )));
                }
            }

            discovery_roots.push(prefix);
        }

        for id in publication.label_overrides.keys() {
            if !crate::valid_package_id(id) {
                return Err(ValidationError::InvalidValue(
                    "NuGet package label override ID".into(),
                ));
            }
        }

        for package in &publication.packages {
            insert(&mut packages, &package.id.to_ascii_lowercase())?;
            package_link(&package.id, &package.url)?;
            if let Some(value) = package.anchor {
                anchor(value, config, "package", &package.id)?;
            }
        }

        if let Some(family) = &publication.family_info {
            if family.release_policy {
                let repository = crate::release_repository(config, publication).ok_or_else(|| {
                    ValidationError::InvalidValue(format!(
                        "{} requires a visible public project and NuGet owner for release lines",
                        publication.id
                    ))
                })?;

                if !policies.insert(repository.to_ascii_lowercase()) {
                    return Err(ValidationError::InvalidValue(
                        "only one release policy per repository is supported".into(),
                    ));
                }
            }

            for plan in &family.planned {
                insert(&mut packages, &plan.id.to_ascii_lowercase())?;
                if crate::publication_owner(config, publication).is_none()
                    || !crate::package_matches(publication, &plan.id)
                {
                    return Err(ValidationError::InvalidValue(
                        "planned packages require a NuGet owner and matching discovery root".into(),
                    ));
                }
            }

            family.validate(publication.packages.iter().map(|item| item.id.as_str()))?;
        }
    }

    let interests = config
        .interests
        .iter()
        .map(|interest| interest.id.as_str())
        .collect::<BTreeSet<_>>();

    for interest in &config.interests {
        insert(&mut ids, &format!("interest:{}", interest.id))?;
    }

    for learning in &config.learning {
        insert(&mut ids, &format!("learning:{}", learning.id))?;
        safe_url(&learning.url)?;
        if !interests.contains(learning.interest.as_str()) {
            return Err(ValidationError::InvalidValue(
                "learning interest reference".into(),
            ));
        }
    }

    for (id, curve) in &config.presentation.curves {
        curve.validate(id, config.render.width, config.render.height)?;

        if matches!(references, ValidationPhase::Resolved) && !ids.contains(id) {
            return Err(ValidationError::InvalidValue(format!(
                "unknown curve target: {id}"
            )));
        }
    }

    let resolved = matches!(references, ValidationPhase::Resolved);
    crate::repositories::validate(config, resolved)?;
    crate::connections::validate_featured(&config.presentation.featured, |id| {
        !resolved || ids.contains(id)
    })?;
    crate::connections::validate_order(&config.presentation.order, |id| {
        !resolved || ids.contains(id)
    })?;

    crate::surface_labels::validate_surface_labels(config)?;

    Ok(())
}

/// Validate state before it reaches renderers or browser consumers.
///
/// HTTPS alone is deliberately required for links; arbitrary schemes could execute code when
/// a state node is rendered as an anchor. Text still requires output-context escaping.
pub fn validate_state(state: &ProfileState) -> Result<(), ValidationError> {
    crate::validate_icon_catalog(&state.icons)?;

    for node in &state.nodes {
        if let Some(caption) = &node.repository_caption {
            if node.kind != NodeKind::Domain {
                return Err(ValidationError::InvalidValue(
                    "repository captions are supported only on domain nodes".into(),
                ));
            }

            crate::repository_captions::validate_materialized(caption)?;
        }

        if node.kind != NodeKind::Repository && node.image.is_some() {
            return Err(ValidationError::InvalidValue(
                "container images are supported only on repository nodes".into(),
            ));
        }

        if let Some(image) = &node.image
            && (crate::image_path(&image.name).is_none()
                || image
                    .version
                    .as_deref()
                    .is_some_and(|version| crate::image_version(version).is_none()))
        {
            return Err(ValidationError::InvalidValue(format!(
                "invalid container image of {}",
                node.id
            )));
        }

        if let Some(key) = &node.icon {
            match node.kind {
                NodeKind::Domain => {
                    crate::orbital::validate_hub(&state.icons, key)?;
                    crate::orbital::validate_disk(
                        [node.x, node.y],
                        node.radius,
                        state.canvas.width,
                        state.canvas.height,
                    )?;
                }
                NodeKind::Project | NodeKind::Repository => {}
                _ => {
                    return Err(ValidationError::InvalidValue(
                        "icon references are supported only on projects, repositories and hubs"
                            .into(),
                    ));
                }
            }
        }
    }

    crate::validate_icon_usage(
        &state.icons,
        state
            .nodes
            .iter()
            .filter_map(|node| node.icon.as_deref())
            .chain(
                state
                    .nodes
                    .iter()
                    .filter_map(|node| node.family_info.as_deref())
                    .flat_map(crate::PublicationFamily::icon_references),
            )
            .chain(state.nodes.iter().filter_map(|node| {
                let icon = node.icon.as_deref()?;
                let project = node.id.strip_prefix("project:")?;

                (!state.presentation.publication_layout.is_legacy()
                    && state
                        .nodes
                        .iter()
                        .any(|group| group.id.strip_prefix("publication:") == Some(project)))
                .then_some(icon)
            })),
    )?;
    crate::xml_text::validate(state)?;

    if state.nodes.is_empty() {
        return Err(ValidationError::InvalidValue(
            "state must contain nodes".into(),
        ));
    }

    if state.nodes.len() > crate::MAX_GRAPH_NODES || state.edges.len() > crate::MAX_GRAPH_EDGES {
        return Err(ValidationError::InvalidValue(
            "state exceeds 512 nodes or 8192 edges".into(),
        ));
    }

    if !matches!(state.schema, 3 | 4) || (state.schema == 3) != state.sections.is_empty() {
        return Err(ValidationError::UnsupportedVersion);
    }

    crate::validate_sections(state)?;

    if let Some(maintainer) = &state.profile.maintainer {
        validate_maintainer(maintainer)?;
    }

    for organization in &state.organizations {
        if let Some(maintainer) = &organization.maintainer {
            validate_maintainer(maintainer)?;
        }
    }

    if state.canvas.width < 1200
        || state.canvas.height < 640
        || state.canvas.width > 100000
        || state.canvas.height > 100000
        || state.canvas.motion_seconds == 0
    {
        return Err(ValidationError::CanvasTooSmall);
    }

    safe_url(&state.profile.pages_url)?;
    safe_url(&state.profile.source_url)?;
    let mut node_ids = BTreeSet::new();
    for node in &state.nodes {
        insert(&mut node_ids, &node.id)?;
        if !node.x.is_finite()
            || !node.y.is_finite()
            || !node.radius.is_finite()
            || !node.weight.is_finite()
            || node.radius <= 0.0
            || node.x < 0.0
            || node.y < 0.0
            || node.x > state.canvas.width as f32
            || node.y > state.canvas.height as f32
        {
            return Err(ValidationError::InvalidValue("node geometry".into()));
        }

        if let Some(url) = &node.url {
            if node.visibility == Some(Visibility::PrivateAbstract)
                && matches!(node.kind, NodeKind::Project | NodeKind::Component)
            {
                return Err(ValidationError::PrivateUrl(node.id.clone()));
            }

            safe_url(url)?;
        }
    }

    crate::orbital::validate_routes(state)?;

    for edge in &state.edges {
        if !node_ids.contains(&edge.from) {
            return Err(ValidationError::MissingNode(edge.from.clone()));
        }

        if !node_ids.contains(&edge.to) {
            return Err(ValidationError::MissingNode(edge.to.clone()));
        }

        if !edge.weight.is_finite() || !(0.0..=1.0).contains(&edge.weight) {
            return Err(ValidationError::InvalidValue("edge weight".into()));
        }
    }

    crate::connections::validate_state_connections(state)?;
    crate::families::validate_families(state)?;

    for package in &state.packages {
        if let Some(url) = &package.url {
            package_link(&package.id, url)?;
        }
    }

    for learning in &state.learning {
        safe_url(&learning.url)?;
    }

    Ok(())
}

/// Validate supplied attribution consistently at configuration, manifest and state boundaries.
pub(crate) fn validate_maintainer(
    maintainer: &crate::MaintainerConfig,
) -> Result<(), ValidationError> {
    validate_github_handle(&maintainer.username)?;

    if maintainer.role.trim().is_empty() {
        return Err(ValidationError::InvalidValue("maintainer role".into()));
    }

    safe_url(&maintainer.url)
}

/// Restrict authored outbound links to unambiguous absolute HTTPS URLs without credentials.
pub(crate) fn safe_url(value: &str) -> Result<(), ValidationError> {
    let valid = value.strip_prefix("https://").is_some_and(|rest| {
        let host = rest.split('/').next().unwrap_or_default();
        !host.is_empty()
            && host.contains('.')
            && host
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b".-".contains(&byte))
            && !value.chars().any(|character| {
                character.is_control()
                    || character.is_whitespace()
                    || matches!(character, '\\' | '<' | '>' | '"' | '\'')
            })
    });

    if !valid {
        return Err(ValidationError::InvalidValue("HTTPS link".into()));
    }

    Ok(())
}

/// Check that a public GitHub handle can safely form a URL path segment.
///
/// The validator name distinguishes its status result from functions that return account data.
fn validate_github_handle(value: &str) -> Result<(), ValidationError> {
    if value.is_empty()
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        return Err(ValidationError::InvalidValue("GitHub account".into()));
    }

    Ok(())
}

/// Validate the owner/repository shorthand before constructing its public URL.
pub fn repository_name(value: &str) -> Result<(), ValidationError> {
    let Some((owner, name)) = value.split_once('/') else {
        return Err(ValidationError::InvalidValue("repository name".into()));
    };

    validate_github_handle(owner)?;
    if name.is_empty()
        || matches!(name, "." | "..")
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
    {
        return Err(ValidationError::InvalidValue("repository name".into()));
    }

    Ok(())
}

/// Reject invalid authored coordinates rather than silently altering the intended composition.
fn anchor(value: [f32; 2], config: &Config, kind: &str, id: &str) -> Result<(), ValidationError> {
    if !value[0].is_finite()
        || !value[1].is_finite()
        || value[0] < 0.0
        || value[1] < 0.0
        || value[0] > config.render.width as f32
        || value[1] > config.render.height as f32
    {
        return Err(ValidationError::InvalidValue(format!(
            "anchor for {kind}:{id} must be finite and within the {} x {} canvas",
            config.render.width, config.render.height
        )));
    }

    Ok(())
}

/// Return the first repeated case-sensitive graph reference, if present.
fn duplicate_reference(references: &[String]) -> Option<&str> {
    // WHY: Single-domain and cross-domain pairs require at most one comparison.
    // Avoid allocating a separate tree for every such technology and relation.
    match references {
        [] | [_] => None,
        [first, second] => (first == second).then_some(second),
        _ => {
            let mut seen = BTreeSet::new();

            references
                .iter()
                .map(String::as_str)
                .find(|id| !seen.insert(*id))
        }
    }
}

/// Check before composition, which otherwise merges repeated imported affinities.
pub(crate) fn unique_affinities(
    technology: &crate::TechnologyConfig,
) -> Result<(), ValidationError> {
    if let Some(affinity) = duplicate_reference(&technology.affinities) {
        return Err(ValidationError::InvalidValue(format!(
            "duplicate affinity '{affinity}' referenced by {}",
            technology.id
        )));
    }

    Ok(())
}

fn domain_reference(
    domains: &BTreeSet<&str>,
    domain: &str,
    owner: &str,
) -> Result<(), ValidationError> {
    if !domains.contains(domain) {
        return Err(ValidationError::UnknownDomain {
            domain: domain.into(),
            owner: owner.into(),
        });
    }

    Ok(())
}

/// Shared endpoints across relation kinds are valid; repeats within one kind are not.
fn technology_references(
    technologies: &BTreeSet<&str>,
    references: &[String],
    owner: &str,
    relation: &str,
) -> Result<(), ValidationError> {
    for technology in references {
        technology_reference(technologies, technology, owner)?;
    }

    if let Some(technology) = duplicate_reference(references) {
        return Err(ValidationError::InvalidValue(format!(
            "duplicate {relation} technology '{technology}' referenced by {owner}"
        )));
    }

    Ok(())
}

fn technology_reference(
    technologies: &BTreeSet<&str>,
    technology: &str,
    owner: &str,
) -> Result<(), ValidationError> {
    if !technologies.contains(technology) {
        return Err(ValidationError::UnknownTechnology {
            technology: technology.into(),
            owner: owner.into(),
        });
    }

    Ok(())
}

fn insert(ids: &mut BTreeSet<String>, id: &str) -> Result<(), ValidationError> {
    if id.is_empty() || id.ends_with(':') || id.chars().any(char::is_control) {
        return Err(ValidationError::InvalidValue("identifier".into()));
    }

    if !ids.insert(id.to_string()) {
        return Err(ValidationError::DuplicateId(id.to_string()));
    }

    Ok(())
}

/// Bind authored NuGet links to the unversioned canonical page of the declared package.
/// Registry API, query, fragment, and alternate-host URLs are not publication destinations.
pub fn package_link(id: &str, url: &str) -> Result<(), ValidationError> {
    if !crate::valid_package_id(id) {
        return Err(ValidationError::InvalidValue(
            "NuGet package identifier".into(),
        ));
    }

    let prefix = "https://www.nuget.org/packages/";
    let canonical = url.strip_suffix('/').unwrap_or(url);
    if !canonical
        .get(..prefix.len())
        .is_some_and(|host| host.eq_ignore_ascii_case(prefix))
        || !canonical
            .get(prefix.len()..)
            .is_some_and(|package| package.eq_ignore_ascii_case(id))
    {
        return Err(ValidationError::InvalidValue(
            "canonical NuGet package URL".into(),
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{ValidationError, validate_github_handle};

    #[test]
    fn github_handle_validation_accepts_existing_ascii_forms() {
        // Arrange
        let handles = ["sample-user", "sample-labs", "ExampleLabs", "123", "a-b"];

        // Act
        let results = handles.map(validate_github_handle);

        // Assert
        assert!(results.iter().all(Result::is_ok));
    }

    #[test]
    fn github_handle_validation_preserves_rejection_diagnostics() {
        // Arrange
        let handles = [
            "",
            "sample/user",
            "sample_user",
            "sample.user",
            "sample user",
            "sample\\user",
            "sample\nuser",
            "sample\u{e9}",
        ];

        // Act
        let results = handles.map(validate_github_handle);

        // Assert
        assert!(results.into_iter().all(|result| matches!(
            result,
            Err(ValidationError::InvalidValue(message)) if message == "GitHub account"
        )));
    }
}
