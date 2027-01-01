//! Widely known technologies, so that a profile only names them.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::Deserialize;

/// Label, group and official site of one technology identifier.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct CatalogTechnology {
    /// Public display label.
    pub(super) label: &'static str,
    /// Technology layer used for grouping and filtering.
    pub(super) category: &'static str,
    /// Official site, or a recognized reference for a technology without one.
    pub(super) url: &'static str,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    label: &'static str,
    url: &'static str,
}

/// Entries by identifier, grouped by category as in the file.
type Groups = BTreeMap<&'static str, BTreeMap<&'static str, Entry>>;

static CATALOG: LazyLock<BTreeMap<&'static str, CatalogTechnology>> = LazyLock::new(|| {
    groups()
        .into_iter()
        .flat_map(|(category, entries)| {
            entries.into_iter().map(move |(id, Entry { label, url })| {
                (
                    id,
                    CatalogTechnology {
                        label,
                        category,
                        url,
                    },
                )
            })
        })
        .collect()
});

/// Find a technology by its exact identifier.
pub(super) fn catalog_technology(id: &str) -> Option<&'static CatalogTechnology> {
    CATALOG.get(id)
}

fn groups() -> Groups {
    // The file is part of the program and a test reads all of it, so it cannot fail at runtime.
    toml::from_str(include_str!("catalog.toml")).expect("the technology catalog must be valid")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_is_unique_and_usable() {
        // Arrange
        let groups = groups();
        let count: usize = groups.values().map(BTreeMap::len).sum();

        // Assert
        assert_eq!(CATALOG.len(), count, "an identifier has two categories");

        for (id, entry) in CATALOG.iter() {
            assert!(
                id.bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'),
                "{id}"
            );
            assert!(
                (1..=40).contains(&entry.label.len())
                    && entry.label.is_ascii()
                    && entry.label.trim() == entry.label,
                "{id}: {}",
                entry.label
            );
            assert!(
                crate::validate::safe_url(entry.url).is_ok(),
                "{id}: {}",
                entry.url
            );
        }
    }

    #[test]
    fn entries_lead_to_their_official_site() {
        let url = |id| catalog_technology(id).map(|entry| entry.url);

        assert_eq!(url("cpp"), Some("https://en.cppreference.com/w/cpp"));
        assert_eq!(url("rust"), Some("https://www.rust-lang.org/"));
        assert_eq!(url("delta"), Some("https://dandavison.github.io/delta/"));
    }

    #[test]
    fn linters_and_formatters_are_known() {
        let category = |id| catalog_technology(id).map(|entry| entry.category);

        assert_eq!(category("zizmor"), Some("linter"));
        assert_eq!(category("shellcheck"), Some("linter"));
        assert_eq!(category("oxlint"), Some("linter"));
        assert_eq!(category("oxfmt"), Some("formatter"));
        assert_eq!(category("opentofu"), Some("devops"));
        assert_eq!(category("unknown"), None);
    }
}
