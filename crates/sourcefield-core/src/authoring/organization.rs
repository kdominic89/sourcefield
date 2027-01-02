//! Reader for the content that an organization shares with every profile.

use std::collections::BTreeSet;

use super::files::OrganizationFile;
use super::order::Order;
use super::origins::{EffectiveValue, Origin};
use super::projects::Owner;
use super::source::{IconFiles, Source};
use super::technologies;
use crate::{ConfigError, OrganizationManifest};

/// Organization content together with the reason for every value.
#[derive(Debug, Clone)]
pub struct AuthoredOrganization {
    /// Resolved content, including the icons from files.
    pub manifest: OrganizationManifest,
    /// Effective values in file order. Empty for the earlier format.
    pub values: Vec<EffectiveValue>,
}

pub(super) fn read(text: &str, files: &dyn IconFiles) -> Result<AuthoredOrganization, ConfigError> {
    let file: OrganizationFile = toml::from_str(text)?;
    let mut source = Source::new(text, files);
    let organization = file.organization.into_inner();
    let id = organization.id;
    let account = source.record.pick(
        "organization.account",
        organization.account,
        Origin::Derived,
        || id.clone(),
    );
    let label = source.record.pick(
        "organization.label",
        organization.label,
        Origin::Derived,
        || id.clone(),
    );
    let nuget_owner = source.record.pick(
        "organization.nuget_owner",
        organization.nuget_owner,
        Origin::Derived,
        || account.clone(),
    );
    let icon = match &organization.icon {
        Some(name) => Some(source.icon(name)?),
        None => None,
    };
    let owner = Owner {
        id: &id,
        account: &account,
        nuget: Some(&nuget_owner),
    };
    let mut projects = Vec::with_capacity(file.projects.len());
    let mut publications = Vec::new();

    for entry in file.projects {
        let (project, publication) = source.project(entry, &owner)?;
        projects.push(project);
        publications.extend(publication);
    }

    for entry in file.packages {
        if let Some(name) = &entry.get_ref().owner {
            return Err(source.error(name.span(), "an organization owns all of its packages"));
        }

        publications.push(source.package_group(entry.into_inner(), &owner)?);
    }

    let mut repositories = Vec::with_capacity(file.repositories.len());

    for entry in file.repositories {
        if let Some(name) = &entry.get_ref().owner {
            return Err(source.error(name.span(), "an organization owns all of its repositories"));
        }

        repositories.push(source.repository(entry, &owner)?);
    }

    let readme: BTreeSet<_> = organization
        .readme_technologies
        .iter()
        .map(|name| source.technology(name, None))
        .collect();
    let settings = technologies::Settings::read(file.technologies, &mut source);
    let technologies = settings.for_organization(&id, &readme, &mut source)?;
    let order = Order::read(file.order, &source);
    let mut manifest = OrganizationManifest {
        order: Default::default(),
        schema_version: if file.distributions.is_empty() { 1 } else { 2 },
        distributions: file.distributions,
        icon,
        repository_caption: organization
            .repository_caption
            .map(|caption| caption.into_config()),
        icons: source.icons,
        maintainer: organization.maintainer,
        id,
        owner: account,
        label,
        summary: organization.summary,
        technologies,
        projects,
        publications,
        repositories,
    };

    order.arrange(&mut manifest)?;
    crate::organizations::validate_manifest(&manifest)?;

    Ok(AuthoredOrganization {
        manifest,
        values: source.record.values,
    })
}
