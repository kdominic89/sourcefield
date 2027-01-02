//! Every example of the documentation is read like a file of a consumer.

use super::*;
use crate::read_svg_icon;

const DOCUMENTS: [(&str, &str); 5] = [
    (
        "configuration",
        include_str!("../../../../../docs/configuration.md"),
    ),
    ("families", include_str!("../../../../../docs/families.md")),
    ("icons", include_str!("../../../../../docs/icons.md")),
    (
        "providers",
        include_str!("../../../../../docs/providers.md"),
    ),
    ("evidence", include_str!("../../../../../docs/evidence.md")),
];

/// Content to which the examples refer without repeating it.
const SURROUNDINGS: &str = r#"schema_version = 3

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

[[projects]]
id = "editor-theme"
summary = "A color theme"
repository = "editor-theme"
built = [{ with = ["typescript", "rust"] }]

[[projects]]
id = "ink"
summary = "A public project"
repository = "ink"

[[layout.hubs]]
id = "personal"
at = [450, 600]
"#;

const EXAMPLE_ORGANIZATION: &str = include_str!("../../../../../examples/organization.toml");

/// Text of every code block in one language.
fn blocks<'a>(text: &'a str, language: &str) -> Vec<&'a str> {
    text.split(&format!("```{language}\n"))
        .skip(1)
        .map(|rest| rest.split_once("```").unwrap().0)
        .collect()
}

/// Identifiers of a list in which every entry has one.
fn identifiers(list: &[toml::Value]) -> Option<Vec<&str>> {
    list.iter()
        .map(|item| item.get("id").and_then(toml::Value::as_str))
        .collect()
}

/// Add an example to a file. Entries with a known identifier are extended, other values replaced.
fn merge(base: &mut toml::Table, example: toml::Table) {
    for (key, value) in example {
        match (base.get_mut(&key), value) {
            (Some(toml::Value::Table(base)), toml::Value::Table(value)) => merge(base, value),
            (Some(toml::Value::Array(base)), toml::Value::Array(list))
                if identifiers(base).is_some() && identifiers(&list).is_some() =>
            {
                for item in list {
                    let same = base.iter_mut().find(|known| known["id"] == item["id"]);

                    match (same, item) {
                        (Some(toml::Value::Table(known)), toml::Value::Table(item)) => {
                            merge(known, item);
                        }
                        (_, item) => base.push(item),
                    }
                }
            }
            (_, value) => {
                base.insert(key, value);
            }
        }
    }
}

fn extended(base: &str, example: &toml::Table) -> String {
    let mut file: toml::Table = toml::from_str(base).unwrap();
    merge(&mut file, example.clone());

    toml::to_string(&file).unwrap()
}

fn example_icons() -> Files {
    let complete = blocks(DOCUMENTS[2].1, "svg")[1].to_owned();
    let badge = complete
        .split_once("<defs>")
        .map(|(start, _)| format!("{start}<g><circle r=\"9\" fill=\"#79cfff\"/></g></svg>"))
        .unwrap();

    Files(BTreeMap::from([
        ("orbit", complete),
        ("badges/cache", badge),
    ]))
}

fn composes(profile: &str, organization: &str) -> Result<(), ConfigError> {
    let files = example_icons();
    let mut organizations = [parse_organization_files(organization, &files)?.manifest];
    let (config, _) = parse_profile(profile, &files)?.resolve(&mut organizations)?;
    compose_organizations(&config, &organizations, &LayoutAssignments::new())?;

    Ok(())
}

#[test]
fn every_configuration_example_is_valid() {
    let mut count = 0;

    for (name, text) in DOCUMENTS {
        for block in blocks(text, "toml") {
            // Arrange
            let example: toml::Table = toml::from_str(block).unwrap();

            // Act
            let profile = if example.contains_key("schema_version") {
                parse_profile(block, &NoIconFiles)
                    .and_then(|profile| profile.resolve(&mut []))
                    .map(|_| ())
            } else {
                composes(&extended(SURROUNDINGS, &example), EXAMPLE_ORGANIZATION)
            };
            let organization = composes(SURROUNDINGS, &extended(EXAMPLE_ORGANIZATION, &example));

            // Assert
            if let (Err(profile), Err(organization)) = (profile, organization) {
                panic!("{name}:\n{block}\nprofile: {profile}\norganization: {organization}");
            }

            count += 1;
        }
    }

    assert!(count > 25, "only {count} examples were found");
}

#[test]
fn every_icon_example_is_valid() {
    let icons = blocks(DOCUMENTS[2].1, "svg");
    assert_eq!(icons.len(), 2);

    for icon in icons {
        read_svg_icon(icon).unwrap();
    }
}
