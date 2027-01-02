//! Regression contracts for consumer-owned affinities, maintainer attribution and project tables.

use sourcefield_core::{
    Config, ConfigError, EdgeKind, LayoutAssignments, MaintainerConfig, NoIconFiles,
    OrganizationImport, OrganizationManifest, OrganizationSource, ProfileVariant, Snapshot,
    ValidationError, Visibility, build_state, compose_organizations, parse_organization,
    parse_profile, render_project_readme, validate_config, validate_state,
};

/// Load the shared repository's synthetic profile without importing private consumer content.
fn config() -> Config {
    toml::from_str(include_str!("../fixtures/earlier/profile.toml")).unwrap()
}

/// Load one synthetic canonical organization with its approved public maintainer.
fn organization() -> OrganizationManifest {
    toml::from_str(include_str!("../fixtures/earlier/organization.toml")).unwrap()
}

/// Keep only consumer-owned facts and explicitly select a future canonical domain.
fn imported_config() -> Config {
    let mut config = config();
    config.domains.retain(|domain| domain.id == "personal");
    config.projects.clear();
    config.publications.clear();
    config
        .technologies
        .retain(|technology| technology.id == "rust");
    config.technologies[0].affinities = vec!["personal".into(), "example-labs".into()];
    config.technologies[0].cross_domain = true;
    config.collection.github_organizations.clear();
    config.imports.push(OrganizationImport {
        id: "example-labs".into(),
        source: OrganizationSource::Local {
            path: "organization.toml".into(),
        },
    });

    config
}

/// Supply a stable synthetic identity while varying only the role under test.
fn maintainer(role: &str) -> MaintainerConfig {
    MaintainerConfig {
        username: "example-admin".into(),
        role: role.into(),
        url: "https://github.com/example-admin".into(),
    }
}

/// A profile that shares one technology with its import.
const PROFILE: &str = r#"schema_version = 3

[profile]
variant = "personal"
username = "sample-user"
organization = "example-labs"
headline = "Developer tools."
pages_url = "https://sample-user.github.io/sample-user/"
source_url = "https://github.com/sample-user/sample-user"

[readme]
height = 1400

[[imports]]
path = "organization.toml"

[[owners]]
id = "personal"
summary = "Personal projects."
readme_technologies = ["rust"]

[technologies]
rust = { owners = ["personal", "example-labs"] }

[[layout.hubs]]
id = "personal"
at = [450, 600]
"#;

fn load(text: &str) -> Result<(Config, Vec<OrganizationManifest>), ConfigError> {
    let mut organizations = vec![organization()];
    let (config, _) = parse_profile(text, &NoIconFiles)?.resolve(&mut organizations)?;

    Ok((config, organizations))
}

#[test]
fn authored_selected_import_affinity_survives_loading_composition_and_graph() {
    // Act
    let (loaded, organizations) = load(PROFILE).expect("selected imported affinity should load");
    let (composed, _) =
        compose_organizations(&loaded, &organizations, &LayoutAssignments::new()).unwrap();
    let state = build_state(&composed, &Snapshot::default(), "same-time").unwrap();

    // Assert
    assert_eq!(
        loaded.technologies[0].affinities,
        ["personal", "example-labs"]
    );
    assert!(state.edges.iter().any(|edge| {
        edge.from == "domain:example-labs"
            && edge.to == "technology:rust"
            && edge.kind == EdgeKind::SharedCapability
    }));
}

#[test]
fn authored_unselected_domain_affinity_is_rejected() {
    // Arrange
    let text = PROFILE.replace(
        "[\"personal\", \"example-labs\"]",
        "[\"personal\", \"unselected-labs\"]",
    );

    // Act
    let result = load(&text);

    // Assert
    let message = result.unwrap_err().to_string();
    assert!(message.contains("unselected-labs"), "{message}");
}

#[test]
fn resolved_validation_requires_the_actual_imported_domain() {
    // Arrange
    let config = imported_config();

    // Act
    let result = validate_config(&config);

    // Assert
    assert!(
        matches!(result, Err(ValidationError::UnknownDomain { domain, .. })
        if domain == "example-labs")
    );
}

#[test]
fn composition_without_the_selected_manifest_rejects_its_affinity() {
    // Arrange
    let config = imported_config();

    // Act
    let result = compose_organizations(&config, &[], &LayoutAssignments::new());

    // Assert
    assert!(
        matches!(result, Err(ValidationError::UnknownDomain { domain, .. })
        if domain == "example-labs")
    );
}

#[test]
fn authored_content_cannot_claim_an_imported_domain() {
    let entries = [
        "[[projects]]\nid = \"tool\"\nowner = \"example-labs\"\nsummary = \"A tool\"\n",
        "[[packages]]\nid = \"tool\"\nowner = \"example-labs\"\nname = \"Tool\"\nsummary = \"A tool\"\n",
    ];

    for entry in entries {
        // Act
        let result = load(&format!("{PROFILE}\n{entry}"));

        // Assert
        let message = result.unwrap_err().to_string();
        assert!(
            message.contains("unknown owner \"example-labs\""),
            "{message}"
        );
    }
}

#[test]
fn profile_maintainer_requires_a_nonempty_role() {
    // Arrange
    let text = PROFILE.replacen(
        "[readme]",
        "maintainer = { username = \"example-admin\", role = \"\", \
         url = \"https://github.com/example-admin\" }\n\n[readme]",
        1,
    );

    // Act
    let result = load(&text);

    // Assert
    assert!(
        matches!(result, Err(ConfigError::Validation(ValidationError::InvalidValue(value)))
        if value == "maintainer role")
    );
}

#[test]
fn profile_maintainer_rejects_whitespace_only_role() {
    // Arrange
    let mut config = config();
    config.profile.maintainer = Some(maintainer(" \t\r\n "));

    // Act
    let result = validate_config(&config);

    // Assert
    assert!(matches!(result, Err(ValidationError::InvalidValue(value))
        if value == "maintainer role"));
}

#[test]
fn domain_maintainer_requires_a_nonempty_role() {
    // Arrange
    let mut config = config();
    config.domains[0].maintainer = Some(maintainer(""));

    // Act
    let result = validate_config(&config);

    // Assert
    assert!(matches!(result, Err(ValidationError::InvalidValue(value))
        if value == "maintainer role"));
}

#[test]
fn state_profile_maintainer_rejects_whitespace_only_role() {
    // Arrange
    let mut state = build_state(&config(), &Snapshot::default(), "same-time").unwrap();
    state.profile.maintainer = Some(maintainer(" \t "));

    // Act
    let result = validate_state(&state);

    // Assert
    assert!(matches!(result, Err(ValidationError::InvalidValue(value))
        if value == "maintainer role"));
}

#[test]
fn state_organization_maintainer_requires_a_nonempty_role() {
    // Arrange
    let mut state = build_state(&config(), &Snapshot::default(), "same-time").unwrap();
    state.organizations[0].maintainer = Some(maintainer(""));

    // Act
    let result = validate_state(&state);

    // Assert
    assert!(matches!(result, Err(ValidationError::InvalidValue(value))
        if value == "maintainer role"));
}

#[test]
fn canonical_maintainer_requires_a_nonempty_role_during_parse() {
    // Arrange
    let mut manifest = organization();
    manifest.maintainer = Some(maintainer(""));
    let source = toml::to_string(&manifest).unwrap();

    // Act
    let result = parse_organization(&source);

    // Assert
    assert!(
        matches!(result, Err(ConfigError::Validation(ValidationError::InvalidValue(value)))
        if value == "maintainer role")
    );
}

#[test]
fn canonical_maintainer_rejects_whitespace_only_role_during_composition() {
    // Arrange
    let mut config = imported_config();
    config.technologies[0].affinities = vec!["personal".into()];
    let mut manifest = organization();
    manifest.maintainer = Some(maintainer(" \t "));

    // Act
    let result = compose_organizations(&config, &[manifest], &LayoutAssignments::new());

    // Assert
    assert!(matches!(result, Err(ValidationError::InvalidValue(value))
        if value == "maintainer role"));
}

#[test]
fn absent_maintainers_remain_optional() {
    // Arrange
    let mut config = imported_config();
    config.technologies[0].affinities = vec!["personal".into()];
    let mut manifest = organization();
    manifest.maintainer = None;

    // Act
    let (composed, _) =
        compose_organizations(&config, &[manifest], &LayoutAssignments::new()).unwrap();
    let state = build_state(&composed, &Snapshot::default(), "same-time").unwrap();
    let result = validate_state(&state);

    // Assert
    assert!(result.is_ok());
    assert!(state.profile.maintainer.is_none());
    assert!(
        state
            .organizations
            .iter()
            .all(|identity| identity.maintainer.is_none())
    );
}

#[test]
fn valid_maintainer_role_is_preserved_through_composition_and_state() {
    // Arrange
    let mut config = imported_config();
    config.profile.variant = ProfileVariant::Organization;
    config.profile.username = "example-labs".into();
    config.profile.organization = "example-labs".into();
    config.collection.github_user.clear();
    config.domains.clear();
    config.technologies[0].affinities.clear();
    let mut manifest = organization();
    manifest.maintainer = Some(maintainer("Administrator and core maintainer"));

    // Act
    let (composed, _) =
        compose_organizations(&config, &[manifest], &LayoutAssignments::new()).unwrap();
    let state = build_state(&composed, &Snapshot::default(), "same-time").unwrap();
    let result = validate_state(&state);

    // Assert
    assert!(result.is_ok());
    assert_eq!(
        state.organizations[0].maintainer.as_ref().unwrap().role,
        "Administrator and core maintainer"
    );
    assert_eq!(
        state.profile.maintainer.as_ref().unwrap().role,
        "Administrator and core maintainer"
    );
}

#[test]
fn managed_project_table_preserves_public_links_private_labels_and_stacks() {
    // Arrange
    let mut config = config();
    let mut private = config.projects[0].clone();
    private.label = "Private tooling".into();
    private.summary = "Approved abstract description".into();
    private.repository = None;
    private.display_stack = vec!["Rust".into(), "WebAssembly".into()];
    let mut public = private.clone();
    public.label = "Public tooling".into();
    public.repository = Some("sample-user/tooling".into());
    public.visibility = Visibility::Public;
    config.projects = vec![private, public];

    // Act
    let readme = render_project_readme(&config);

    // Assert
    assert_eq!(
        readme,
        concat!(
            "<!-- sourcefield:projects:start -->\n### Projects\n\n",
            "| Project | What it does | Stack |\n| --- | --- | --- |\n",
            "| Private tooling | Approved abstract description | Rust / WebAssembly |\n",
            "| [Public tooling](https://github.com/sample-user/tooling) | ",
            "Approved abstract description | Rust / WebAssembly |\n",
            "<!-- sourcefield:projects:end -->"
        )
    );
}

#[test]
fn managed_project_table_uses_authored_domain_and_project_order() {
    // Arrange
    let mut config = config();
    let mut first = config.projects[0].clone();
    first.label = "Zeta personal".into();
    let mut second = first.clone();
    second.label = "Alpha personal".into();
    let mut third = first.clone();
    third.label = "Zeta organization".into();
    third.domain = "sample-labs".into();
    let mut fourth = third.clone();
    fourth.label = "Alpha organization".into();
    config.projects = vec![third, first, fourth, second];

    // Act
    let readme = render_project_readme(&config);

    // Assert
    let labels = readme
        .lines()
        .filter(|line| line.starts_with("| "))
        .skip(2)
        .map(|line| line.split('|').nth(1).unwrap().trim())
        .collect::<Vec<_>>();
    assert_eq!(
        labels,
        [
            "Zeta personal",
            "Alpha personal",
            "Zeta organization",
            "Alpha organization"
        ]
    );
}

#[test]
fn managed_project_table_excludes_nonvisible_projects() {
    // Arrange
    let mut config = config();
    config.projects[0].label = "Hidden tooling".into();
    config.projects[0].show_in_readme = false;
    config.projects[1].label = "Visible tooling".into();
    config.projects[1].show_in_readme = true;

    // Act
    let readme = render_project_readme(&config);

    // Assert
    assert!(!readme.contains("Hidden tooling"));
    assert!(readme.contains("Visible tooling"));
}

#[test]
fn managed_project_table_without_projects_retains_only_managed_markers() {
    // Arrange
    let mut config = config();
    config.projects.clear();

    // Act
    let readme = render_project_readme(&config);

    // Assert
    assert_eq!(
        readme,
        "<!-- sourcefield:projects:start -->\n<!-- sourcefield:projects:end -->"
    );
}

#[test]
fn managed_project_table_with_only_hidden_projects_retains_only_managed_markers() {
    // Arrange
    let mut config = config();
    for project in &mut config.projects {
        project.show_in_readme = false;
    }

    // Act
    let readme = render_project_readme(&config);

    // Assert
    assert_eq!(
        readme,
        "<!-- sourcefield:projects:start -->\n<!-- sourcefield:projects:end -->"
    );
}

#[test]
fn managed_project_table_does_not_admit_projects_outside_declared_domains() {
    // Arrange
    let mut config = config();
    for project in &mut config.projects {
        project.domain = "unselected-labs".into();
    }

    // Act
    let readme = render_project_readme(&config);

    // Assert
    assert_eq!(
        readme,
        "<!-- sourcefield:projects:start -->\n<!-- sourcefield:projects:end -->"
    );
}

#[test]
fn managed_project_table_escapes_every_authored_cell() {
    // Arrange
    let mut config = config();
    let project = &mut config.projects[0];
    project.label = "Tool | [link]".into();
    project.summary = "<script>\nA | B & C".into();
    project.display_stack = vec!["Rust | C".into(), "<runtime>\nnext".into()];
    config.projects.truncate(1);

    // Act
    let readme = render_project_readme(&config);

    // Assert
    assert!(readme.contains(
        r"| Tool \| \[link\] | &lt;script&gt; A \| B &amp; C | Rust \| C / &lt;runtime&gt; next |"
    ));
    assert!(!readme.contains("<script>"));
    assert_eq!(
        readme.lines().filter(|line| line.starts_with("| ")).count(),
        3
    );
}

#[test]
fn canonical_project_order_is_preserved_without_changing_stable_slot_allocation() {
    // Arrange
    let mut config = imported_config();
    config.technologies[0].affinities = vec!["personal".into()];
    let mut manifest = organization();
    let mut zeta = manifest.projects[0].clone();
    zeta.id = "zeta".into();
    zeta.label = "Zeta".into();
    let mut alpha = zeta.clone();
    alpha.id = "alpha".into();
    alpha.label = "Alpha".into();
    manifest.projects = vec![zeta, alpha];
    manifest.publications.clear();
    let mut reordered = manifest.clone();
    reordered.projects.reverse();

    // Act
    let (composed, assignments) =
        compose_organizations(&config, &[manifest], &LayoutAssignments::new()).unwrap();
    let (_, reordered_assignments) =
        compose_organizations(&config, &[reordered], &LayoutAssignments::new()).unwrap();

    // Assert
    assert_eq!(
        composed
            .projects
            .iter()
            .map(|project| project.label.as_str())
            .collect::<Vec<_>>(),
        ["Zeta", "Alpha"]
    );
    assert_eq!(assignments, reordered_assignments);
}

#[test]
fn managed_project_table_encodes_destination_delimiters_when_validation_is_bypassed() {
    // Arrange
    let mut config = config();
    config.projects[0].repository = Some("sample-user/tool|ing)".into());
    config.projects.truncate(1);

    // Act
    let readme = render_project_readme(&config);

    // Assert
    assert!(readme.contains("](https://github.com/sample-user/tool%7Cing%29)"));
    assert!(!readme.contains("tool|ing)"));
}
