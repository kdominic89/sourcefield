use super::*;
use crate::{NoIconFiles, Snapshot, build_state, load_profile, parse_organization, parse_profile};

const PROFILE: &str = include_str!("../../../fixtures/earlier/profile.toml");
const ORGANIZATION_PROFILE: &str =
    include_str!("../../../fixtures/earlier/organization-profile.toml");
const MULTIPLE: &str = include_str!("../../../fixtures/earlier/multi-organization.toml");
const FIRST: &str = include_str!("../../../fixtures/earlier/organization.toml");
const SECOND: &str = include_str!("../../../fixtures/earlier/second-organization.toml");

fn upgrade(text: &str, imports: &[&str]) -> Result<WrittenProfile, ConfigError> {
    let files: Vec<_> = imports
        .iter()
        .map(|text| ImportedFile {
            text,
            icons: &NoIconFiles,
        })
        .collect();

    upgrade_profile(text, &files, &LayoutAssignments::new())
}

fn failure(text: &str, imports: &[&str]) -> String {
    upgrade(text, imports).unwrap_err().to_string()
}

/// Change the earlier sample and make sure that the change took place.
fn edited(text: &str, from: &str, to: &str) -> String {
    assert!(text.contains(from), "{from}");

    text.replacen(from, to, 1)
}

/// Everything that the page receives, except order, links and the hash over both.
fn facts(config: &Config) -> serde_json::Value {
    let mut state = build_state(config, &Snapshot::default(), "1970-01-01T00:00:00Z").unwrap();
    state.presentation.order = Default::default();
    state.semantic_hash.clear();
    for node in &mut state.nodes {
        if node.id.starts_with("technology:") {
            node.url = None;
        }
    }

    serde_json::to_value(state).unwrap()
}

fn read(written: &WrittenProfile) -> Config {
    let manifests: Vec<_> = written
        .organizations
        .iter()
        .flatten()
        .map(|files| {
            crate::parse_organization_files(&files.text, files)
                .unwrap()
                .manifest
        })
        .collect();

    read_back(&written.profile, &manifests).unwrap()
}

#[test]
fn a_converted_profile_yields_the_same_state() {
    let multiple = [FIRST, SECOND];
    let cases: [(&str, &[&str]); 3] = [
        (PROFILE, &[]),
        (ORGANIZATION_PROFILE, &[]),
        (MULTIPLE, &multiple),
    ];

    for (text, imports) in cases {
        // Arrange
        let mut base = read_profile(text).unwrap();
        let mut contents: Vec<_> = imports
            .iter()
            .map(|text| ImportedContent {
                manifest: parse_organization(text).unwrap(),
                rewrite: true,
            })
            .collect();
        join_technologies(&mut base, &mut contents);
        let manifests: Vec<_> = contents.into_iter().map(|item| item.manifest).collect();
        let (expected, _) =
            compose_organizations(&base, &manifests, &LayoutAssignments::new()).unwrap();

        // Act
        let written = upgrade(text, imports).unwrap();

        // Assert
        assert!(!is_earlier_format(&written.profile.text).unwrap());
        assert_eq!(written.organizations.len(), imports.len());
        assert_eq!(facts(&read(&written)), facts(&expected));
        assert!(written.profile.text.is_ascii());
        assert!(written.profile.text.len() < text.len());
    }
}

#[test]
fn checked_in_samples_are_in_the_current_format() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../");

    for file in [
        "config/profile.toml",
        "config/organization-profile.toml",
        "examples/multi-organization.toml",
    ] {
        load_profile(format!("{root}{file}")).unwrap();
    }
}

#[test]
fn an_organization_keeps_its_places_around_the_ring() {
    // Arrange
    let projects = [
        ("north", [900, 200]),
        ("west", [500, 600]),
        ("east", [1300, 600]),
    ];
    let mut text = FIRST.to_owned();
    let start = text.find("[[projects]]").unwrap();
    text.truncate(start);
    for (id, _) in projects {
        text += &format!(
            "[[projects]]\nid = \"{id}\"\nlabel = \"{id}\"\nsurface_label = \"{id}\"\n\
             visibility = \"public\"\nstatus = \"active\"\nvisual = \"core\"\n\
             summary = \"A tool\"\nrepository = \"example-labs/{id}\"\n\
             show_in_readme = true\nimplemented_with = [\"rust\"]\n\n"
        );
    }
    let mut profile = MULTIPLE.to_owned();
    profile.truncate(profile.find("[[imports]]").unwrap());
    profile += "[[imports]]\nid = \"example-labs\"\n[imports.source]\nkind = \"local\"\n\
                path = \"organization.toml\"\n\n[layout.overrides]\n\
                \"domain:example-labs\" = [900.0, 600.0]\n";
    for (id, at) in projects {
        profile += &format!("\"project:example-labs/{id}\" = {at:?}\n");
    }

    // Act
    let written = upgrade(&profile, &[&text]).unwrap();

    // Assert
    let organization = written.organizations[0].as_ref().unwrap();
    let config = read(&written);
    let places: Vec<_> = config
        .projects
        .iter()
        .map(|project| (project.id.as_str(), project.anchor))
        .collect();
    assert!(
        organization
            .text
            .contains("projects = [\"east\", \"west\", \"north\"]"),
        "{}",
        organization.text
    );
    assert_eq!(
        places,
        [
            ("example-labs/east", [1300.0, 600.0]),
            ("example-labs/west", [500.0, 600.0]),
            ("example-labs/north", [900.0, 200.0]),
        ]
    );
}

#[test]
fn an_organization_converts_without_a_profile() {
    // Act
    let (files, _) = upgrade_organization(FIRST).unwrap();
    let again = upgrade_organization(&files.text);

    // Assert
    let manifest = crate::parse_organization_files(&files.text, &files)
        .unwrap()
        .manifest;
    assert_eq!(manifest.projects[0].id, "database");
    assert_eq!(manifest.publications[0].packages.len(), 2);
    assert!(again.is_err());
}

#[test]
fn equal_technology_names_become_one_entry() {
    // Arrange
    let first = edited(
        FIRST,
        "category = \"language\"",
        "category = \"language\"\nshow_in_readme = true",
    );

    // Act
    let written = upgrade(MULTIPLE, &[&first, SECOND]).unwrap();

    // Assert
    let config = read(&written);
    let rust: Vec<_> = config
        .technologies
        .iter()
        .filter(|item| item.id.ends_with("rust"))
        .collect();
    assert_eq!(rust.len(), 1);
    assert!(rust[0].show_in_readme);
    assert!(
        written
            .notes
            .iter()
            .any(|note| note.contains("technology rust appears once")),
        "{:?}",
        written.notes
    );
}

#[test]
fn content_that_the_current_format_cannot_express_stops_the_conversion() {
    let cases = [
        (
            edited(FIRST, "registry = \"nuget\"", "registry = \"other\""),
            "registry",
        ),
        (
            edited(
                FIRST,
                "https://www.nuget.org/packages/Example.Database/",
                "https://packages.example.org/Example.Database/",
            ),
            "url",
        ),
    ];

    for (organization, expected) in cases {
        // Act
        let message = failure(MULTIPLE, &[&organization, SECOND]);
        let alone = upgrade_organization(&organization).unwrap_err().to_string();

        // Assert
        assert!(message.to_lowercase().contains(expected), "{message}");
        assert!(alone.to_lowercase().contains(expected), "{alone}");
    }
}

#[test]
fn a_label_for_an_unlisted_package_stops_the_conversion() {
    // Arrange
    let text = edited(
        ORGANIZATION_PROFILE,
        "[publications.label_overrides]\n",
        "[publications.label_overrides]\n\"Sample.Unlisted\" = \"Unlisted\"\n",
    );

    // Act
    let message = failure(&text, &[]);

    // Assert
    assert!(message.contains("label_overrides"), "{message}");
}

#[test]
fn a_binding_to_another_name_stops_the_conversion() {
    // Arrange
    let text = format!(
        "{MULTIPLE}\n[shared_technologies]\n\"example-labs/rust\" = \"rust-language\"\n\n\
         [[technologies]]\nid = \"rust-language\"\nlabel = \"Rust\"\ncategory = \"language\"\n"
    );

    // Act
    let message = failure(&text, &[FIRST, SECOND]);

    // Assert
    assert!(
        message.contains("example-labs/database.implemented_with"),
        "{message}"
    );
}

#[test]
fn removed_history_settings_do_not_stop_the_conversion() {
    // Arrange
    let text = edited(
        PROFILE,
        "[collection]\n",
        "[collection]\nhistory_limit = 24\nhistory_daily_days = 90\n",
    );

    // Act
    let written = upgrade(&text, &[]).unwrap();

    // Assert
    assert_eq!(
        written.profile.text,
        upgrade(PROFILE, &[]).unwrap().profile.text
    );
    assert!(parse_profile(&text, &NoIconFiles).is_err());
}

#[test]
fn a_current_import_keeps_its_own_order_and_file() {
    // Arrange
    let (first, _) = upgrade_organization(FIRST).unwrap();

    // Act
    let written = upgrade(MULTIPLE, &[&first.text, SECOND]).unwrap();

    // Assert
    assert!(written.organizations[0].is_none());
    assert!(written.organizations[1].is_some());
}
