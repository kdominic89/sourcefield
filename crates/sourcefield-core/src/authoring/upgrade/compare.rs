//! Proof that a conversion changed nothing but the way the content is written.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::{Config, ConfigError, IconCatalog, OrganizationManifest, ValidationError};

/// Compare two composed profiles. Returns the differences that are intended.
pub(super) fn profiles(before: &Config, after: &Config) -> Result<Vec<String>, ConfigError> {
    let places = before.presentation.publication_layout.is_legacy();
    let mut left = facts(before, &before.icons, places);
    let mut right = facts(after, &after.icons, places);

    for facts in [&mut left, &mut right] {
        let sizes = facts.get_mut("layout").and_then(|layout| {
            let mut radii = layout.get_mut("radii")?.take();
            // Everything else in the layout is already part of the projects and owners.
            radii
                .as_object_mut()?
                .retain(|id, _| id.starts_with("domain:"));

            Some(radii)
        });

        facts.insert("layout".into(), sizes.unwrap_or_default());

        if let Some(presentation) = facts.get_mut("presentation").and_then(Value::as_object_mut) {
            presentation.remove("order");
        }

        // The bound technologies themselves are compared.
        facts.remove("shared_technologies");
    }

    compare(left, right)
}

/// Compare the content of two organization files.
pub(super) fn organizations(
    before: &OrganizationManifest,
    after: &OrganizationManifest,
) -> Result<Vec<String>, ConfigError> {
    compare(
        facts(before, &before.icons, false),
        facts(after, &after.icons, false),
    )
}

fn compare(
    left: Map<String, Value>,
    mut right: Map<String, Value>,
) -> Result<Vec<String>, ConfigError> {
    let notes = intended(&left, &mut right);

    match difference(&Value::Object(left), &Value::Object(right), "") {
        None => Ok(notes),
        Some(path) => Err(ValidationError::InvalidValue(format!(
            "the current format cannot express {path} exactly; \
             adjust it in the earlier file and convert it again"
        ))
        .into()),
    }
}

/// Bring content into a form in which order and spelling no longer matter.
fn facts<T: serde::Serialize>(
    content: &T,
    icons: &IconCatalog,
    places: bool,
) -> Map<String, Value> {
    // Configuration data has string keys and finite numbers, so encoding cannot fail.
    let mut value = serde_json::to_value(content).unwrap_or_default();
    let Some(facts) = value.as_object_mut() else {
        return Map::new();
    };

    facts.remove("schema_version");
    facts.remove("icons");
    artwork(facts, "icon", icons);

    let nuget = facts
        .get("collection")
        .and_then(|collection| collection.get("nuget_owner"))
        .cloned()
        .unwrap_or_default();

    for project in entries(facts, "projects") {
        artwork(project, "icon", icons);
        relationships(project);
    }

    for group in entries(facts, "publications") {
        publication(group, icons, &nuget, places);
    }

    for name in ["repositories", "domains"] {
        for entry in entries(facts, name) {
            artwork(entry, "icon", icons);
        }
    }

    for technology in entries(facts, "technologies") {
        sort(technology, "affinities");
    }

    for name in [
        "projects",
        "publications",
        "technologies",
        "repositories",
        "domains",
    ] {
        by_id(facts, name);
    }

    for name in ["projects", "publications"] {
        let nested = if name == "projects" {
            "components"
        } else {
            "packages"
        };

        if let Some(items) = facts.get_mut(name).and_then(Value::as_object_mut) {
            for item in items.values_mut().filter_map(Value::as_object_mut) {
                by_id(item, nested);
            }
        }
    }

    std::mem::take(facts)
}

fn entries<'a>(
    facts: &'a mut Map<String, Value>,
    name: &str,
) -> impl Iterator<Item = &'a mut Map<String, Value>> {
    facts
        .get_mut(name)
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object_mut)
}

/// Identify list entries by name, which also makes the path of a difference readable.
fn by_id(facts: &mut Map<String, Value>, name: &str) {
    let Some(items) = facts.get_mut(name) else {
        return;
    };
    let named = items
        .as_array()
        .into_iter()
        .flatten()
        .map(|item| {
            (
                item["id"].as_str().unwrap_or_default().to_owned(),
                item.clone(),
            )
        })
        .collect();

    *items = Value::Object(named);
}

/// Replace the name of an icon by its artwork, because names are free to change.
fn artwork(entry: &mut Map<String, Value>, field: &str, icons: &IconCatalog) {
    if let Some(name) = entry.get_mut(field)
        && let Some(icon) = name
            .as_str()
            .and_then(|name| crate::resolve_icon(icons, name))
    {
        *name = serde_json::to_value(icon).unwrap_or_default();
    }
}

fn sort(entry: &mut Map<String, Value>, field: &str) {
    if let Some(items) = entry.get_mut(field).and_then(Value::as_array_mut) {
        items.sort_by_key(Value::to_string);
    }
}

fn relationships(project: &mut Map<String, Value>) {
    let plain: BTreeMap<_, _> = [
        ("implemented-with", "implemented_with"),
        ("integrates", "integrates"),
        ("targets", "targets"),
    ]
    .into_iter()
    .map(|(role, field)| (role, project.get(field).cloned().unwrap_or_default()))
    .collect();
    let connections = project
        .entry("connections")
        .or_insert_with(|| Value::Array(Vec::new()));

    if let Some(items) = connections.as_array_mut() {
        // A plain reference says the same as a relationship without purpose and package.
        items.retain(|item| {
            let repeated = item["role"]
                .as_str()
                .and_then(|role| plain[role].as_array())
                .is_some_and(|names| names.contains(&item["technology"]));

            item.get("purpose").is_some() || item.get("package").is_some() || !repeated
        });
    }

    for field in ["connections", "integrates", "targets"] {
        sort(project, field);
    }
}

fn publication(group: &mut Map<String, Value>, icons: &IconCatalog, nuget: &Value, places: bool) {
    let owner = group.entry("owner").or_insert(Value::Null);

    if owner.is_null() {
        owner.clone_from(nuget);
    }

    if !places {
        // Every other layout arranges packages on its own.
        group.remove("anchor");

        for package in entries(group, "packages") {
            package.remove("anchor");
        }
    }

    let family = group
        .entry("family_info")
        .or_insert_with(|| Value::Object(Map::new()));

    if let Some(family) = family.as_object_mut() {
        if let Some(names) = family
            .get_mut("package_icons")
            .and_then(Value::as_object_mut)
        {
            let packages: Vec<_> = names.keys().cloned().collect();

            for package in packages {
                artwork(names, &package, icons);
            }
        }

        for badge in entries(family, "badges") {
            artwork(badge, "icon", icons);
        }
    }
}

/// Accept what the current format adds on purpose, and describe it.
fn intended(before: &Map<String, Value>, after: &mut Map<String, Value>) -> Vec<String> {
    let mut notes = Vec::new();
    let mut links = 0;

    if let Some(items) = after.get_mut("technologies").and_then(Value::as_object_mut) {
        for (id, item) in items {
            let Some(known) = before.get("technologies").and_then(|items| items.get(id)) else {
                continue;
            };

            if known.get("url").is_none()
                && item
                    .as_object_mut()
                    .and_then(|item| item.remove("url"))
                    .is_some()
            {
                links += 1;
            }
        }
    }

    if links > 0 {
        notes.push(format!(
            "{links} technologies now link to their official site"
        ));
    }

    if let Some(groups) = after.get_mut("publications").and_then(Value::as_object_mut) {
        for (id, group) in groups {
            let icons = before
                .get("publications")
                .and_then(|groups| groups.get(id))
                .and_then(|group| group["family_info"].get("package_icons"));
            let Some(family) = group["family_info"].as_object_mut() else {
                continue;
            };
            let Some(packages) = family
                .get_mut("package_icons")
                .and_then(Value::as_object_mut)
            else {
                continue;
            };
            let count = packages.len();

            packages.retain(|package, _| icons.is_some_and(|icons| icons.get(package).is_some()));

            if packages.len() < count {
                notes.push(format!(
                    "{} packages of {id} now show an icon that follows from their project",
                    count - packages.len()
                ));
            }

            if packages.is_empty() && icons.is_none() {
                family.remove("package_icons");
            }
        }
    }

    notes
}

/// Name the first place where two values differ.
fn difference(left: &Value, right: &Value, path: &str) -> Option<String> {
    match (left, right) {
        (Value::Object(left), Value::Object(right)) => {
            let names: std::collections::BTreeSet<_> = left.keys().chain(right.keys()).collect();

            names.into_iter().find_map(|name| {
                let path = if path.is_empty() {
                    name.clone()
                } else {
                    format!("{path}.{name}")
                };

                difference(
                    left.get(name).unwrap_or(&Value::Null),
                    right.get(name).unwrap_or(&Value::Null),
                    &path,
                )
            })
        }
        _ => (left != right).then(|| path.to_owned()),
    }
}
