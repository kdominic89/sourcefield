//! Writer for the content that an organization shares with every profile.

use std::collections::BTreeSet;

use super::entries::{Appearance, Surroundings};
use super::technologies::{Entry, of_project};
use super::{AuthoredFiles, Document, Spelling, icon_files};
use crate::{ConfigError, OrganizationManifest};

/// Write an organization whose projects and packages are already in display order.
pub(crate) fn write_organization(
    manifest: &OrganizationManifest,
    spelling: Spelling,
) -> Result<AuthoredFiles, ConfigError> {
    let account = &manifest.owner;
    let mut owners = manifest.publications.iter().map(|group| &group.owner);
    let nuget = match owners.next() {
        Some(first) if owners.all(|owner| owner == first) => first,
        _ => account,
    };
    let readme: Vec<_> = manifest
        .technologies
        .iter()
        .filter(|technology| technology.show_in_readme)
        .map(|technology| technology.id.clone())
        .collect();
    let around = Surroundings {
        owner: None,
        account,
        nuget: Some(nuget),
        icons: &manifest.icons,
    };
    let mut derived = BTreeSet::new();
    let mut document = Document::new(spelling);

    document.header("[organization]");
    document.set("id", &manifest.id);
    document.differs("label", &manifest.label, &manifest.id);
    document.differs("account", account, &manifest.id);
    document.differs("nuget_owner", nuget, account);
    document.set("summary", &manifest.summary);
    document.optional("icon", manifest.icon.as_ref());
    document.caption(manifest.repository_caption.as_ref());
    document.maintainer(manifest.maintainer.as_ref());
    document.filled("readme_technologies", &readme);

    for project in &manifest.projects {
        let packages = manifest
            .publications
            .iter()
            .find(|group| group.id == project.id);

        document.project(
            project,
            packages,
            &around,
            &Appearance::default(),
            &mut derived,
        );
    }

    for group in &manifest.publications {
        if !manifest
            .projects
            .iter()
            .any(|project| project.id == group.id)
        {
            document.package_group(group, &around, &mut derived);
        }
    }

    for entry in &manifest.repositories {
        document.repository(entry, None);
    }

    for distribution in &manifest.distributions {
        document.distribution(distribution, &manifest.id);
    }

    let mentioned: BTreeSet<_> = manifest
        .projects
        .iter()
        .flat_map(of_project)
        .chain(
            manifest
                .publications
                .iter()
                .flat_map(|group| &group.technologies),
        )
        .chain(&readme)
        .collect();
    let entries: Vec<_> = manifest
        .technologies
        .iter()
        .map(|technology| Entry {
            technology,
            imported: None,
            owners: vec![manifest.id.clone()],
            shared: false,
            mentioned: mentioned.contains(&technology.id),
        })
        .collect();

    document.technologies(&entries);

    let projects: Vec<_> = manifest
        .projects
        .iter()
        .map(|project| project.id.clone())
        .collect();
    let release_lines: Vec<_> = manifest
        .order
        .release_lines
        .iter()
        .map(|id| local(id).to_owned())
        .collect();
    let technologies: Vec<_> = manifest
        .order
        .technologies
        .iter()
        .map(|id| local(id).to_owned())
        .collect();

    document.order(&projects, &release_lines, &technologies);

    Ok(AuthoredFiles {
        icons: icon_files(&manifest.icons, &derived)?,
        text: document.text,
    })
}

/// Drop the kind from a graph ID, because names in the file do not carry it.
pub(crate) fn local(id: &str) -> &str {
    id.split_once(':').map_or(id, |(_, id)| id)
}

impl Document {
    pub(super) fn order(
        &mut self,
        projects: &[String],
        release_lines: &[String],
        technologies: &[String],
    ) {
        if projects.is_empty() && release_lines.is_empty() && technologies.is_empty() {
            return;
        }

        self.header("[order]");
        self.filled("projects", projects);
        self.filled("release_lines", release_lines);
        self.filled("technologies", technologies);
    }
}
