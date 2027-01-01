use super::*;
use crate::{
    ConnectionRole, LayoutAssignments, OrganizationManifest, Visibility, compose_organizations,
};
use std::collections::BTreeMap;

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
repository = "example-labs/.github"

[owner]
id = "personal"
summary = "Personal projects."
readme_technologies = ["rust"]

[[projects]]
id = "agent-tools"
summary = "Hooks and skills"
main = 1
built = [
  { for = "Core", with = ["rust"] },
  { for = "Scripts", with = ["shell"] },
]
integrates = [{ for = "Provider", with = ["example-driver"] }]

[[projects]]
id = "editor-theme"
name = "EditorTheme"
summary = "A color theme"
repository = "editor-theme"
built = [{ with = ["typescript"] }]
supports = [{ with = ["vs-code"], readme = true }]

[order]
projects = ["example-labs/database", "editor-theme"]

[[layout.hubs]]
id = "personal"
at = [450, 600]
project_size = 50
slots = [{ at = [200, 400] }, { at = [200, 800] }]

[[layout.hubs]]
id = "example-labs"
at = [1300, 600]
project_size = 55
slots = [{ at = [1300, 300], curve = [[1250, 480], [1250, 420]] }, { at = [1300, 950] }]
"#;

const ORGANIZATION: &str = r#"schema_version = 3

[organization]
id = "example-labs"
summary = "Database tools."

[[projects]]
id = "adapter"
summary = "An adapter"
built = [{ for = "Library", with = ["rust"] }]

[[projects]]
id = "database"
name = "Database"
prefix = "Example."
summary = "A database"
repository = "database"
built = [{ for = "Library", with = ["rust", "example-driver"] }]
supports = [{ for = "Server", with = ["mysql"], package = "Example.Database.MySql" }]

[projects.packages]
summary = "Database packages"
discover = ["Example.Database"]
known = [
  { id = "Example.Database", name = "Core", summary = "Core package" },
  { id = "Example.Database.MySql", name = "MySql", badge = "mysql" },
  { id = "Example.Database.Next", name = "Next", summary = "Later", planned = true },
]

[technologies]
example-driver = { label = "Example Driver", category = "framework" }
"#;

const PROJECT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-50 -50 100 100" data-radius="40" color="ff0000" fill="none">
<g data-motion="orbit 30 0"><circle r="40" stroke="currentColor"/></g>
<g><circle r="10" stroke="currentColor"/></g>
</svg>"#;

const BADGE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-50 -50 100 100" data-radius="40" fill="none">
<g><circle cx="20" cy="20" r="5" stroke="currentColor"/></g>
</svg>"#;

struct Files(BTreeMap<&'static str, String>);

impl IconFiles for Files {
    fn read(&self, name: &str) -> std::io::Result<Option<String>> {
        Ok(self.0.get(name).cloned())
    }
}

fn icons() -> Files {
    let project = PROJECT_ICON.replace(r#" color="ff0000""#, "");

    Files(BTreeMap::from([
        ("database", project.clone()),
        ("badges/mysql", BADGE.into()),
        ("provider-mysql", project),
    ]))
}

fn organization(text: &str) -> Result<OrganizationManifest, ConfigError> {
    parse_organization_files(text, &icons()).map(|organization| organization.manifest)
}

/// Load both files and compose them like a generation.
fn resolved(profile: &str, text: &str) -> Result<(Config, Vec<EffectiveValue>), ConfigError> {
    let mut organizations = [organization(text)?];
    let (config, values) = parse_profile(profile, &NoIconFiles)?.resolve(&mut organizations)?;
    let (config, _) = compose_organizations(&config, &organizations, &LayoutAssignments::new())?;

    Ok((config, values))
}

fn message<T>(result: Result<T, ConfigError>) -> String {
    match result {
        Ok(_) => panic!("input must be rejected"),
        Err(error) => error.to_string(),
    }
}

#[test]
fn projects_need_only_what_cannot_be_derived() {
    // Act
    let manifest = organization(ORGANIZATION).unwrap();

    // Assert
    let project = &manifest.projects[1];
    assert_eq!(manifest.owner, "example-labs");
    assert_eq!(project.label, "Example.Database");
    assert_eq!(project.surface_label, "Database");
    assert_eq!(project.visibility, Visibility::Public);
    assert_eq!(project.repository.as_deref(), Some("example-labs/database"));
    assert_eq!(project.implemented_with, ["rust", "example-driver"]);
    assert_eq!(project.icon.as_deref(), Some("database"));
    assert_eq!(manifest.projects[0].visibility, Visibility::PrivateAbstract);
    assert_eq!(manifest.projects[0].icon, None);
}

#[test]
fn packages_follow_their_project() {
    // Act
    let manifest = organization(ORGANIZATION).unwrap();

    // Assert
    let group = &manifest.publications[0];
    let family = group.family_info.as_deref().unwrap();
    assert_eq!(group.id, "database");
    assert_eq!(group.label, "Example.Database");
    assert_eq!(group.owner, "example-labs");
    assert_eq!(group.packages.len(), 2);
    assert_eq!(
        group.packages[1].url,
        "https://www.nuget.org/packages/Example.Database.MySql/"
    );
    assert_eq!(group.label_overrides["Example.Database"], "Core");
    assert!(family.release_policy);
    assert_eq!(family.planned[0].label, "Next");
    assert_eq!(family.badges.len(), 1);
    assert_eq!(family.badges[0].label, "MySQL");

    let plain = &manifest.icons[&family.package_icons["Example.Database"]];
    let marked = &manifest.icons[&family.package_icons["Example.Database.MySql"]];
    assert_eq!(plain.layers[1].elements.len(), 1);
    assert_eq!(marked.layers[1].elements.len(), 2);
}

#[test]
fn shared_names_are_one_technology() {
    // Act
    let (config, _) = resolved(PROFILE, ORGANIZATION).unwrap();

    // Assert
    let find = |id: &str| {
        config
            .technologies
            .iter()
            .find(|technology| technology.id == id)
    };
    let rust = find("rust").unwrap();
    assert_eq!(rust.label, "Rust");
    assert_eq!(rust.affinities, ["personal", "example-labs"]);
    assert!(rust.cross_domain && rust.show_in_readme);
    assert!(find("example-labs/rust").is_none());
    assert_eq!(find("example-driver").unwrap().label, "Example Driver");
    assert_eq!(find("shell").unwrap().affinities, ["personal"]);
    assert!(!find("shell").unwrap().cross_domain);
    assert_eq!(find("example-labs/mysql").unwrap().label, "MySQL");
}

#[test]
fn written_technology_settings_win() {
    // Arrange
    let profile = format!(
        "{PROFILE}\n[technologies]\n\
         rust = {{ label = \"Rust 2024\", owners = [\"personal\"], shared = true }}\n"
    );

    // Act
    let (config, _) = resolved(&profile, ORGANIZATION).unwrap();

    // Assert
    let rust = config
        .technologies
        .iter()
        .find(|technology| technology.id == "rust")
        .unwrap();
    assert_eq!(rust.label, "Rust 2024");
    assert_eq!(rust.affinities, ["personal"]);
    assert!(rust.cross_domain);
}

#[test]
fn technologies_lead_to_their_site_unless_another_is_written() {
    // Arrange
    let url = |own: &str, organization: &str, id: &str| {
        let profile = format!("{PROFILE}\n[technologies]\n{own}\n");
        let (config, _) = resolved(&profile, organization).unwrap();
        let state = crate::build_state(&config, &crate::Snapshot::default(), "test").unwrap();
        let id = format!("technology:{id}");

        state
            .nodes
            .into_iter()
            .find(|node| node.id == id)
            .unwrap()
            .url
    };
    let own = r#"rust = { url = "https://example.com/own" }"#;
    let imported = format!("{ORGANIZATION}rust = {{ url = \"https://example.com/labs\" }}\n");

    // Assert
    assert_eq!(
        url("", ORGANIZATION, "rust").unwrap(),
        "https://www.rust-lang.org/"
    );
    assert_eq!(url("", ORGANIZATION, "example-driver"), None);
    assert_eq!(
        url("", &imported, "rust").unwrap(),
        "https://example.com/labs"
    );
    assert_eq!(
        url(own, &imported, "rust").unwrap(),
        "https://example.com/own"
    );
}

#[test]
fn unsafe_technology_links_are_rejected() {
    for url in [
        "http://example.com",
        "javascript:alert(1)",
        "https://user@example.com",
    ] {
        let setting = format!("rust = {{ url = \"{url}\" }}\n");

        let own = resolved(
            &format!("{PROFILE}\n[technologies]\n{setting}"),
            ORGANIZATION,
        );
        let imported = resolved(PROFILE, &format!("{ORGANIZATION}{setting}"));

        assert!(own.is_err() && imported.is_err(), "{url}");
    }
}

#[test]
fn a_name_in_two_organizations_is_one_technology() {
    // Arrange
    let second = ORGANIZATION
        .replace("example-labs", "second-labs")
        .replace("Example.", "Second.")
        .replace(r#"id = "example-driver""#, r#"id = "second-driver""#);
    let profile = PROFILE
        .split("[[projects]]")
        .next()
        .unwrap()
        .replace("readme_technologies = [\"rust\"]\n", "")
        + "[[imports]]\nrepository = \"second-labs/.github\"\n\n\
           [[layout.hubs]]\nid = \"personal\"\nat = [450, 300]\n";
    let mut organizations = [
        organization(ORGANIZATION).unwrap(),
        organization(&second).unwrap(),
    ];

    // Act
    let (config, _) = parse_profile(&profile, &NoIconFiles)
        .unwrap()
        .resolve(&mut organizations)
        .unwrap();

    // Assert
    let mysql: Vec<_> = config
        .technologies
        .iter()
        .filter(|technology| technology.id == "mysql")
        .collect();
    assert_eq!(mysql.len(), 1);
    assert_eq!(mysql[0].affinities, ["example-labs", "second-labs"]);
    assert_eq!(config.shared_technologies["second-labs/mysql"], "mysql");
}

#[test]
fn order_decides_who_gets_which_place() {
    // Act
    let (config, _) = resolved(PROFILE, ORGANIZATION).unwrap();
    let swapped = PROFILE.replace(
        r#"["example-labs/database", "editor-theme"]"#,
        r#"["agent-tools", "example-labs/adapter"]"#,
    );
    let (swapped, _) = resolved(&swapped, ORGANIZATION).unwrap();

    // Assert
    let at = |config: &Config, id: &str| {
        config
            .projects
            .iter()
            .find(|project| project.id == id)
            .unwrap()
            .anchor
    };
    assert_eq!(at(&config, "editor-theme"), [200.0, 400.0]);
    assert_eq!(at(&config, "agent-tools"), [200.0, 800.0]);
    assert_eq!(at(&config, "example-labs/database"), [1300.0, 300.0]);
    assert_eq!(at(&config, "example-labs/adapter"), [1300.0, 950.0]);
    assert!(
        config
            .presentation
            .curves
            .contains_key("project:example-labs/database")
    );

    assert_eq!(at(&swapped, "agent-tools"), [200.0, 400.0]);
    assert_eq!(at(&swapped, "editor-theme"), [200.0, 800.0]);
    assert_eq!(at(&swapped, "example-labs/adapter"), [1300.0, 300.0]);
}

#[test]
fn a_written_position_wins_and_leaves_the_places_to_others() {
    // Arrange
    let profile = PROFILE.replace(
        "summary = \"A color theme\"",
        "summary = \"A color theme\"\nat = [700, 950]\nsize = 60",
    ) + "\n[layout.projects.\"example-labs/database\"]\nat = [1000, 900]\n";

    // Act
    let (config, _) = resolved(&profile, ORGANIZATION).unwrap();

    // Assert
    let find = |id: &str| {
        config
            .projects
            .iter()
            .find(|project| project.id == id)
            .unwrap()
    };
    assert_eq!(find("editor-theme").anchor, [700.0, 950.0]);
    assert_eq!(find("editor-theme").radius, Some(60.0));
    assert_eq!(find("agent-tools").anchor, [200.0, 400.0]);
    assert_eq!(find("agent-tools").radius, Some(50.0));
    assert_eq!(find("example-labs/database").anchor, [1000.0, 900.0]);
    assert_eq!(find("example-labs/adapter").anchor, [1300.0, 300.0]);
}

#[test]
fn relationships_keep_role_purpose_and_readme_route() {
    // Act
    let (config, _) = resolved(PROFILE, ORGANIZATION).unwrap();

    // Assert
    let tools = &config.projects[0];
    assert_eq!(tools.implemented_with, ["rust"]);
    assert_eq!(tools.connections.len(), 3);
    assert_eq!(tools.connections[1].purpose, "Scripts");
    assert_eq!(tools.connections[2].role, ConnectionRole::Integrates);
    assert!(tools.integrates.is_empty());

    let theme = &config.projects[1];
    assert_eq!(theme.targets, ["vs-code"]);
    assert!(theme.connections.is_empty());
}

#[test]
fn every_value_names_its_origin() {
    // Act
    let (_, values) = resolved(PROFILE, ORGANIZATION).unwrap();

    // Assert
    let origin = |path: &str| {
        values
            .iter()
            .find(|value| value.path == path)
            .unwrap_or_else(|| panic!("{path} is missing"))
            .origin
    };
    assert_eq!(origin("projects.editor-theme.name"), Origin::Set);
    assert_eq!(origin("projects.agent-tools.name"), Origin::Derived);
    assert_eq!(origin("projects.agent-tools.status"), Origin::Default);
    assert_eq!(origin("technologies.shell.label"), Origin::Default);
    assert_eq!(origin("technologies.shell.url"), Origin::Default);
    assert_eq!(origin("technologies.rust.label"), Origin::Derived);
    assert_eq!(origin("technologies.example-driver.label"), Origin::Derived);
    assert_eq!(origin("technologies.rust.owners"), Origin::Derived);
    assert_eq!(origin("collection.history_limit"), Origin::Default);
    assert_eq!(origin("layout.agent-tools.at"), Origin::Derived);
}

#[test]
fn mistakes_name_their_line() {
    let organization_cases = [
        (
            r#"with = ["mysql"]"#,
            r#"with = ["mysqll"]"#,
            "unknown technology \"mysqll\"",
        ),
        (
            r#"badge = "mysql""#,
            r#"badge = "oracle""#,
            "icons/badges/oracle.svg\" is missing",
        ),
        (
            r#"badge = "mysql""#,
            r#"icon = "../secret""#,
            "invalid icon name",
        ),
        (r#"name = "Next", "#, "", "needs a name"),
    ];
    let profile_cases = [
        ("main = 1", "main = 3", "main = 3, but built names only 2"),
        (
            "main = 1",
            r#"main = ["go"]"#,
            "\"go\" is missing under built",
        ),
        (
            r#""editor-theme"]"#,
            r#""editor-them"]"#,
            "unknown project \"editor-them\"",
        ),
        (
            r#""editor-theme"]"#,
            r#""editor-theme", "editor-theme"]"#,
            "appears twice",
        ),
        ("at = [450, 600]\n", "", "needs a position"),
        (
            "repository = \"example-labs/.github\"",
            "id = \"example-labs\"",
            "needs a repository or the path",
        ),
    ];

    for (from, to, expected) in organization_cases {
        // Act
        let error = message(organization(&ORGANIZATION.replacen(from, to, 1)));

        // Assert
        assert!(
            error.starts_with("line ") && error.contains(expected),
            "{error}"
        );
    }

    for (from, to, expected) in profile_cases {
        // Act
        let error = message(resolved(&PROFILE.replacen(from, to, 1), ORGANIZATION));

        // Assert
        assert!(
            error.starts_with("line ") && error.contains(expected),
            "{error}"
        );
    }
}

#[test]
fn a_broken_icon_file_is_named() {
    // Arrange
    let mut files = icons();
    files
        .0
        .insert("database", PROJECT_ICON.replace("<g>", "<g onclick=\"x\">"));

    // Act
    let error = message(parse_organization_files(ORGANIZATION, &files));

    // Assert
    assert!(error.starts_with("icons/database.svg: "), "{error}");
}

#[test]
fn a_project_without_a_place_is_reported() {
    // Arrange
    let profile = PROFILE.replace("slots = [{ at = [200, 400] }, { at = [200, 800] }]", "");

    // Act
    let error = message(resolved(&profile, ORGANIZATION));

    // Assert
    assert!(
        error.contains("\"editor-theme\" has no free place"),
        "{error}"
    );
}

#[test]
fn versions_select_the_format() {
    // Act
    let newer = message(parse_profile(
        &PROFILE.replace("schema_version = 3", "schema_version = 4"),
        &NoIconFiles,
    ));
    let earlier = parse_profile(
        include_str!("../../../../config/profile.toml"),
        &NoIconFiles,
    )
    .unwrap();

    // Assert
    assert!(newer.contains("version"), "{newer}");
    assert!(earlier.into_complete().is_some());
    assert!(
        parse_profile(PROFILE, &NoIconFiles)
            .unwrap()
            .into_complete()
            .is_none()
    );
}
