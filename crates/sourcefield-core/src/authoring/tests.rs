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
projects = ["example-labs", "editor-theme"]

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

[order]
projects = ["database"]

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
    let project = &manifest.projects[0];
    assert_eq!(manifest.owner, "example-labs");
    assert_eq!(project.label, "Example.Database");
    assert_eq!(project.surface_label, "Database");
    assert_eq!(project.visibility, Visibility::Public);
    assert_eq!(project.repository.as_deref(), Some("example-labs/database"));
    assert_eq!(project.implemented_with, ["rust", "example-driver"]);
    assert_eq!(project.icon.as_deref(), Some("database"));
    assert_eq!(manifest.projects[1].visibility, Visibility::PrivateAbstract);
    assert_eq!(manifest.projects[1].icon, None);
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
    let swapped = PROFILE.replace(r#"["example-labs", "editor-theme"]"#, r#"["agent-tools"]"#);
    let organization = ORGANIZATION.replace(r#"["database"]"#, r#"["adapter"]"#);
    let (swapped, _) = resolved(&swapped, &organization).unwrap();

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
    let find = |id: &str| config.projects.iter().find(|item| item.id == id).unwrap();
    let tools = find("agent-tools");
    assert_eq!(tools.implemented_with, ["rust"]);
    assert_eq!(tools.connections.len(), 3);
    assert_eq!(tools.connections[1].purpose, "Scripts");
    assert_eq!(tools.connections[2].role, ConnectionRole::Integrates);
    assert!(tools.integrates.is_empty());

    let theme = find("editor-theme");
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
    assert_eq!(origin("collection.repository_limit"), Origin::Default);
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

/// Generate with the places of an earlier run.
fn composed(
    profile: &str,
    text: &str,
    previous: &LayoutAssignments,
) -> Result<(Config, LayoutAssignments), ConfigError> {
    let mut organizations = [organization(text)?];
    let (config, _) = parse_profile(profile, &NoIconFiles)?.resolve(&mut organizations)?;

    Ok(compose_organizations(&config, &organizations, previous)?)
}

fn anchor(config: &Config, id: &str) -> [f32; 2] {
    let project = config.projects.iter().find(|project| project.id == id);

    project.unwrap().anchor
}

#[test]
fn projects_beyond_the_places_get_a_free_one_and_keep_it() {
    // Arrange
    let profile = PROFILE
        .replace(", { at = [200, 800] }]", "]")
        .replace(", { at = [1300, 950] }]", "]");
    let added = "[[projects]]\nid = \"added\"\nsummary = \"Another project\"\n\n";
    let grown = profile.replace("[order]", &format!("{added}[order]"));
    let more = ORGANIZATION.replace("[technologies]", &format!("{added}[technologies]"));

    // Act
    let (first, layout) = composed(&profile, ORGANIZATION, &LayoutAssignments::new()).unwrap();
    let (second, repeated) = composed(&grown, &more, &layout).unwrap();

    // Assert
    assert_eq!(anchor(&first, "editor-theme"), [200.0, 400.0]);
    for id in ["agent-tools", "example-labs/adapter"] {
        assert_eq!(anchor(&first, id), anchor(&second, id), "{id}");
        assert_eq!(layout[&format!("project:{id}")], anchor(&first, id));
    }

    // Each stays with its own hub, outside the ring of the other projects.
    let distance = |id: &str, hub: [f32; 2]| {
        let [x, y] = anchor(&first, id);

        (x - hub[0]).hypot(y - hub[1])
    };
    let (own, imported) = ([450.0, 600.0], [1300.0, 600.0]);
    assert!(distance("agent-tools", own) < distance("agent-tools", imported));
    assert!(distance("example-labs/adapter", imported) < distance("example-labs/adapter", own));
    assert!(
        distance("example-labs/adapter", imported) >= distance("example-labs/database", imported)
    );

    let places: std::collections::BTreeSet<_> = second
        .projects
        .iter()
        .map(|project| project.anchor.map(f32::to_bits))
        .collect();
    assert_eq!(places.len(), 6);
    assert_eq!(composed(&grown, &more, &repeated).unwrap().1, repeated);
}

#[test]
fn projects_outside_the_readme_leave_their_place_to_others() {
    // Arrange
    let profile = PROFILE.replace(
        "summary = \"A color theme\"",
        "summary = \"A color theme\"\nshow_in_readme = false",
    );
    let organization = ORGANIZATION.replace(
        "summary = \"A database\"",
        "summary = \"A database\"\nshow_in_readme = false",
    );
    let limited = profile.replace(", { at = [200, 800] }]", "]");
    let waiting = "[[projects]]\nid = \"waiting\"\nsummary = \"Another project\"\n\n";
    let limited = limited.replace("[order]", &format!("{waiting}[order]"));

    // Act
    let (config, _) = composed(&profile, &organization, &LayoutAssignments::new()).unwrap();
    let (limited, _) = composed(&limited, &organization, &LayoutAssignments::new()).unwrap();

    // Assert
    assert_eq!(anchor(&config, "agent-tools"), [200.0, 400.0]);
    assert_eq!(anchor(&config, "example-labs/adapter"), [1300.0, 300.0]);
    let curves = &config.presentation.curves;
    assert!(curves.contains_key("project:example-labs/adapter"));
    assert!(!curves.contains_key("project:example-labs/database"));

    // The nearest free place goes to the visible project, although the hidden one is listed first.
    let hub = [450.0, 600.0];
    let distance = |id: &str| {
        let [x, y] = anchor(&limited, id);

        (x - hub[0]).hypot(y - hub[1])
    };
    assert!(distance("waiting") <= distance("editor-theme"));
}

#[test]
fn an_automatic_place_gives_way_to_a_written_one() {
    // Arrange
    let profile = PROFILE
        .replace(", { at = [200, 800] }]", "]")
        .replace(", { at = [1300, 950] }]", "]");
    let (first, layout) = composed(&profile, ORGANIZATION, &LayoutAssignments::new()).unwrap();
    let [own, imported] =
        ["agent-tools", "example-labs/adapter"].map(|id| (id, anchor(&first, id)));
    let taken = profile
        .replace(
            "summary = \"A color theme\"",
            &format!("summary = \"A color theme\"\nat = {:?}", own.1),
        )
        .replace("at = [1300, 300]", &format!("at = {:?}", imported.1));
    // Without a slot of its own, the named project would move up.
    let taken = taken.replace("slots = [{ at = [200, 400] }]", "");

    // Act
    let (second, _) = composed(&taken, ORGANIZATION, &layout).unwrap();

    // Assert
    assert_eq!(anchor(&second, "editor-theme"), own.1);
    assert_eq!(anchor(&second, "example-labs/database"), imported.1);
    assert_ne!(anchor(&second, own.0), own.1);
    assert_ne!(anchor(&second, imported.0), imported.1);
}

#[test]
fn the_order_lists_every_project_and_single_views_can_differ() {
    // Arrange
    let profile = PROFILE.replace(
        "[order]",
        "[order]\nrelease_lines = [\"editor-theme\", \"example-labs\"]\n\
         technologies = [\"vs-code\", \"mysql\", \"rust\"]",
    );
    let unordered = ORGANIZATION.replace("projects = [\"database\"]", "");

    // Act
    let (config, _) = resolved(&profile, ORGANIZATION).unwrap();
    let without = PROFILE.replace(r#"projects = ["example-labs", "editor-theme"]"#, "");
    let (without, _) = resolved(&without, &unordered).unwrap();

    // Assert
    let order = &config.presentation.order;
    assert_eq!(
        order.projects,
        [
            "project:example-labs/database",
            "project:example-labs/adapter",
            "project:editor-theme",
            "project:agent-tools",
        ]
    );
    assert_eq!(
        order.release_lines,
        [
            "project:editor-theme",
            "project:example-labs/database",
            "project:example-labs/adapter",
            "project:agent-tools",
        ]
    );
    assert_eq!(
        order.technologies,
        [
            "technology:vs-code",
            "technology:example-labs/mysql",
            "technology:rust",
        ]
    );
    assert_eq!(
        without.presentation.order.projects,
        [
            "project:agent-tools",
            "project:editor-theme",
            "project:example-labs/adapter",
            "project:example-labs/database",
        ]
    );
    assert!(without.presentation.order.release_lines.is_empty());
}

/// Two different profiles show the same content of an organization without naming any of it.
#[test]
fn every_profile_shares_the_order_of_an_organization() {
    // Arrange
    let own_profile = r#"schema_version = 3
[profile]
variant = "organization"
username = "example-labs"
organization = "example-labs"
headline = "Database tools."
pages_url = "https://example-labs.github.io/.github/"
source_url = "https://github.com/example-labs/.github"
[readme]
height = 1400
[[imports]]
path = "organization.toml"
"#;
    let order = |profile: &str, organization: &str| {
        let (config, _) = resolved(profile, organization).unwrap();
        let order = config.presentation.order;
        // A technology that only the organization uses keeps its scope in the graph.
        let names = |ids: Vec<String>| -> Vec<_> {
            ids.iter()
                .filter_map(|id| id.rsplit([':', '/']).next().map(str::to_owned))
                .collect()
        };
        let shared = |ids: Vec<String>| -> Vec<_> {
            ids.into_iter()
                .filter_map(|id| Some(id.split_once("example-labs/")?.1.to_owned()))
                .collect()
        };

        (
            shared(order.projects),
            shared(order.release_lines),
            names(order.technologies),
        )
    };
    let changed = ORGANIZATION.replace(
        r#"projects = ["database"]"#,
        "projects = [\"adapter\"]\nrelease_lines = [\"database\"]\n\
         technologies = [\"mysql\", \"rust\"]",
    );

    // Act
    let before = [PROFILE, own_profile].map(|profile| order(profile, ORGANIZATION));
    let after = [PROFILE, own_profile].map(|profile| order(profile, &changed));

    // Assert
    assert_eq!(before[0], before[1]);
    assert_eq!(before[0].0, ["database", "adapter"]);
    assert_eq!(after[0], after[1]);
    assert_eq!(after[0].0, ["adapter", "database"]);
    assert_eq!(after[0].1, ["database", "adapter"]);
    assert_eq!(after[0].2, ["mysql", "rust"]);
}

#[test]
fn a_profile_can_make_an_exception_for_a_single_project() {
    // Arrange
    let order = |names: &str| {
        let profile = PROFILE.replace(r#"["example-labs", "editor-theme"]"#, names);
        let (config, _) = resolved(&profile, ORGANIZATION).unwrap();
        let adapter = config
            .projects
            .iter()
            .find(|project| project.id == "example-labs/adapter")
            .unwrap();

        (config.presentation.order.projects, adapter.anchor)
    };

    // Act
    let (rule, second) = order(r#"["example-labs", "editor-theme"]"#);
    let (exception, first) = order(r#"["example-labs/adapter", "editor-theme", "example-labs"]"#);

    // Assert
    assert_eq!(
        rule,
        [
            "project:example-labs/database",
            "project:example-labs/adapter",
            "project:editor-theme",
            "project:agent-tools",
        ]
    );
    assert_eq!(
        exception,
        [
            "project:example-labs/adapter",
            "project:editor-theme",
            "project:example-labs/database",
            "project:agent-tools",
        ]
    );
    assert_eq!((second, first), ([1300.0, 950.0], [1300.0, 300.0]));
}

#[test]
fn own_release_lines_keep_the_order_of_the_profile() {
    // Arrange
    let organization = ORGANIZATION.replace(
        r#"projects = ["database"]"#,
        "projects = [\"database\"]\nrelease_lines = [\"adapter\"]",
    );

    // Act
    let (config, _) = resolved(PROFILE, &organization).unwrap();

    // Assert
    assert_eq!(
        config.presentation.order.release_lines,
        [
            "project:example-labs/adapter",
            "project:example-labs/database",
            "project:editor-theme",
            "project:agent-tools",
        ]
    );
}

#[test]
fn mistakes_in_the_order_of_an_organization_name_the_line() {
    for (entry, expected) in [
        ("projects = [\"absent\"]", "unknown project"),
        ("release_lines = [\"absent\"]", "unknown release line"),
        ("technologies = [\"cobol\"]", "unknown technology"),
        (
            "projects = [\"adapter\", \"adapter\"]",
            "appears twice in the order",
        ),
    ] {
        let text = ORGANIZATION.replace("projects = [\"database\"]", entry);
        let line = text.lines().position(|line| line == entry).unwrap() + 1;

        let error = message(organization(&text));

        assert!(error.contains(expected), "{error}");
        assert!(error.contains(&format!("line {line}")), "{error}");
    }
}

#[test]
fn mistakes_in_the_order_name_the_line() {
    for (entry, expected) in [
        ("release_lines = [\"absent\"]", "unknown release line"),
        ("technologies = [\"cobol\"]", "unknown technology"),
        (
            "technologies = [\"rust\", \"rust\"]",
            "appears twice in the order",
        ),
    ] {
        let profile = PROFILE.replace("[order]", &format!("[order]\n{entry}"));
        let line = profile.lines().position(|line| line == entry).unwrap() + 1;

        let error = message(resolved(&profile, ORGANIZATION));

        assert!(error.contains(expected), "{error}");
        assert!(error.contains(&format!("line {line}")), "{error}");
    }
}

#[test]
fn a_pure_reorder_is_published() {
    // Arrange
    let profile = PROFILE.replace(
        "slots = [{ at = [200, 400] }, { at = [200, 800] }]",
        "[layout.projects.\"example-labs/database\"]\nat = [1300, 300]\n\
         [layout.projects.\"example-labs/adapter\"]\nat = [1300, 950]\n\
         [layout.projects.agent-tools]\nat = [200, 800]\n\
         [layout.projects.editor-theme]\nat = [200, 400]",
    );
    let state = |order: &str| {
        let profile = profile.replace(r#"["example-labs", "editor-theme"]"#, order);
        let (config, _) = resolved(&profile, ORGANIZATION).unwrap();

        crate::build_state(&config, &crate::Snapshot::default(), "2026-01-01T00:00:00Z").unwrap()
    };

    // Act
    let first = state(r#"["example-labs", "editor-theme"]"#);
    let same = state(r#"["example-labs", "editor-theme"]"#);
    let second = state(r#"["editor-theme", "example-labs"]"#);

    // Assert
    let nodes = |state: &crate::ProfileState| serde_json::to_value(&state.nodes).unwrap();
    assert_eq!(nodes(&first), nodes(&second));
    assert_eq!(first.semantic_hash, same.semantic_hash);
    assert_ne!(first.semantic_hash, second.semantic_hash);
    assert_eq!(
        second.presentation.order.projects[0],
        "project:editor-theme"
    );
    crate::validate_state(&second).unwrap();
}

#[test]
fn package_cards_in_the_readme_follow_the_order() {
    // Arrange
    let packages = "[projects.packages]\nsummary = \"Adapter packages\"\n\
                    known = [{ id = \"Example.Adapter\", name = \"Adapter\" }]\n\n\
                    [[projects]]\nid = \"database\"";
    let organization = ORGANIZATION.replace("[[projects]]\nid = \"database\"", packages);
    let cards = |order: &str| {
        let organization = organization.replace(r#"projects = ["database"]"#, order);
        let (config, _) = resolved(PROFILE, &organization).unwrap();
        let prepared = crate::prepare_profile(&config, &crate::Snapshot::default()).unwrap();
        let config = prepared.config();
        let mut groups: Vec<_> = config.publications.iter().collect();
        groups.sort_by(|left, right| left.anchor[0].total_cmp(&right.anchor[0]));
        let ids: Vec<_> = groups.iter().map(|group| group.id.clone()).collect();
        let text = crate::render_package_readme_prepared(config);
        let position = |name: &str| text.find(&format!("[{name}]")).unwrap();

        (
            ids,
            position("Example.Database") < position("Example.Adapter"),
        )
    };

    // Act
    let named = cards(r#"projects = ["database"]"#);
    let file = cards("");
    let single = cards("release_lines = [\"database\"]");

    // Assert
    let database_first = ["example-labs/database", "example-labs/adapter"].map(String::from);
    let adapter_first = ["example-labs/adapter", "example-labs/database"].map(String::from);
    assert_eq!(named, (database_first.to_vec(), true));
    assert_eq!(file, (adapter_first.to_vec(), false));
    assert_eq!(single, (database_first.to_vec(), true));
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

const ORGANIZATION_REPOSITORY: &str = r#"
[[repositories]]
id = "release-checks"
summary = "Checks releases"
image = "ghcr.io/example-labs/release-checks"
used_by = ["adapter"]
"#;

const PROFILE_REPOSITORIES: &str = r#"
[[repositories]]
id = "link-check"
summary = "Checks links"
icon = "provider-mysql"
image = "ghcr.io/sample-user/link-check"
used_by = ["agent-tools", "example-labs/adapter"]

[[repositories]]
id = "dotfiles.old"
summary = "Earlier settings"
"#;

#[test]
fn repositories_need_only_their_name_and_a_summary() {
    // Arrange
    let text = format!("{PROFILE}{PROFILE_REPOSITORIES}");
    let mut organizations =
        [organization(&format!("{ORGANIZATION}{ORGANIZATION_REPOSITORY}")).unwrap()];

    // Act
    let profile = parse_profile(&text, &icons()).unwrap();
    let (config, values) = profile.resolve(&mut organizations).unwrap();
    let (config, _) =
        compose_organizations(&config, &organizations, &LayoutAssignments::new()).unwrap();

    // Assert
    let [link, old, imported] = config.repositories.as_slice() else {
        panic!("three repositories expected");
    };
    assert_eq!(link.repository, "sample-user/link-check");
    assert_eq!(link.domain, "personal");
    assert_eq!(link.icon.as_deref(), Some("provider-mysql"));
    assert_eq!(link.used_by, ["agent-tools", "example-labs/adapter"]);
    assert_eq!(old.label(), "dotfiles.old");
    assert_eq!((&old.icon, &old.image), (&None, &None));
    assert_eq!(imported.id, "example-labs/release-checks");
    assert_eq!(imported.repository, "example-labs/release-checks");
    assert_eq!(imported.domain, "example-labs");
    assert_eq!(imported.used_by, ["example-labs/adapter"]);
    assert!(values.iter().any(|value| {
        value.path == "repositories.link-check.repository" && value.origin == Origin::Derived
    }));
}

#[test]
fn mistakes_in_repositories_are_explained() {
    let cases = [
        (
            "image = \"ghcr.io/sample-user/link-check\"",
            "image = \"ghcr.io/sample-user/link-check:1.0.0\"",
            "has to look like ghcr.io/owner/name",
        ),
        ("\"agent-tools\",", "\"agent-tolls\",", "agent-tolls"),
        (
            "\"example-labs/adapter\"",
            "\"example-labs/missing\"",
            "example-labs/missing",
        ),
        ("\"example-labs/adapter\"", "\"agent-tools\"", "twice"),
        ("\"link-check\"\n", "\"editor-theme\"\n", "already part"),
        (
            "\"dotfiles.old\"",
            "\"link-check\"",
            "repository:link-check",
        ),
        (
            "icon = \"provider-mysql\"",
            "icon = \"none\"",
            "icons/none.svg",
        ),
    ];

    for (from, to, expected) in cases {
        // Arrange
        let text = PROFILE_REPOSITORIES.replacen(from, to, 1);
        assert_ne!(text, PROFILE_REPOSITORIES);
        let mut organizations = [organization(ORGANIZATION).unwrap()];

        // Act
        let result = parse_profile(&format!("{PROFILE}{text}"), &icons())
            .and_then(|profile| profile.resolve(&mut organizations))
            .and_then(|(config, _)| {
                Ok(compose_organizations(
                    &config,
                    &organizations,
                    &LayoutAssignments::new(),
                )?)
            });

        // Assert
        let text = message(result);
        assert!(text.contains(expected), "{text}");
    }
}

#[test]
fn the_earlier_format_may_still_name_the_removed_history_settings() {
    let earlier = include_str!("../../../../config/profile.toml");
    let current = "schema_version = 3\n[profile]\nname = \"Example\"\n[collection]\n";
    let settings = "history_limit = 24\nhistory_daily_days = 90\n";
    let with_settings = earlier.replacen("[collection]\n", &format!("[collection]\n{settings}"), 1);

    let expected = parse_profile(earlier, &NoIconFiles).unwrap();
    let parsed = parse_profile(&with_settings, &NoIconFiles).unwrap();
    let rejected = parse_profile(&format!("{current}{settings}"), &NoIconFiles)
        .err()
        .unwrap()
        .to_string();

    assert_ne!(with_settings, earlier);
    assert_eq!(
        serde_json::to_value(parsed.settings()).unwrap(),
        serde_json::to_value(expected.settings()).unwrap()
    );
    assert!(rejected.contains("history_daily_days"), "{rejected}");
}
