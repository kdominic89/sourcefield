//! Typed NuGet selections reuse the legacy search shape and release comparator.

use reqwest::Url;
use sourcefield_core::{DistributionMember, Provider, PublicationMetric, ReleaseVersion};

use super::{Failure, Selection, Transport};
use crate::{NUGET_INDEX, NugetSearchResponse};

pub(crate) fn search_resource(index: &serde_json::Value) -> Option<&str> {
    index["resources"]
        .as_array()
        .and_then(|resources| {
            resources.iter().find(|resource| {
                resource["@type"].as_str().is_some_and(|kind| {
                    kind == "SearchQueryService" || kind.starts_with("SearchQueryService/")
                })
            })
        })
        .and_then(|resource| resource["@id"].as_str())
}

/// The [service index](https://api.nuget.org/v3/index.json) advertises two search origins.
pub(crate) fn approved_search(url: &Url) -> bool {
    matches!(
        url.as_str(),
        "https://azuresearch-usnc.nuget.org/query" | "https://azuresearch-ussc.nuget.org/query"
    )
}

/// Resolve the service document once for all selectors in a run.
pub(super) async fn fetch(
    ctx: &Transport,
    _: Provider,
    member: &DistributionMember,
    selector: &str,
) -> Result<Selection, Failure> {
    let index = ctx.json(NUGET_INDEX).await?;
    let endpoint = search_resource(&index).ok_or(Failure::Invalid)?;
    let mut url = Url::parse(endpoint).map_err(|_| Failure::Invalid)?;

    if !approved_search(&url) {
        return Err(Failure::Invalid);
    }

    url.query_pairs_mut()
        .append_pair("q", &format!("packageid:{}", member.name))
        .append_pair("prerelease", "true")
        .append_pair("semVerLevel", "2.0.0")
        .append_pair("take", "1");

    let bytes = ctx.get(url.as_str()).await?;

    select(&bytes, &member.name, selector)
}

fn select(bytes: &[u8], name: &str, selector: &str) -> Result<Selection, Failure> {
    let result: NugetSearchResponse =
        serde_json::from_slice(bytes).map_err(|_| Failure::Invalid)?;

    if result.total_hits == Some(0) && result.data.is_empty() {
        return Err(Failure::Missing);
    }

    let [package] = result.data.as_slice() else {
        return Err(Failure::Invalid);
    };

    if result.total_hits != Some(1) || !package.id.eq_ignore_ascii_case(name) {
        return Err(Failure::Invalid);
    }

    let head = ReleaseVersion::parse(&package.version).ok_or(Failure::Invalid)?;
    let major = selector.parse::<u32>().ok();
    let exact = ReleaseVersion::parse(selector).map(ReleaseVersion::normalized);
    let mut winner = None;
    let mut listed = false;

    // WHY: The search head may be a newer RC while the active major has a stable release.
    // Rank within a selected major only. An ordinary latest binding retains the search head.
    for entry in &package.versions {
        let version = ReleaseVersion::parse(&entry.version).ok_or(Failure::Invalid)?;
        listed |= entry.version == package.version;

        let eligible = match major {
            Some(major) => version.major() == major,
            None => exact
                .as_ref()
                .is_some_and(|expected| version.normalized() == *expected),
        };

        if eligible && winner.is_none_or(|current| version.preferred_to(current)) {
            winner = Some(version);
        }
    }

    if !listed {
        return Err(Failure::Invalid);
    }

    let version = if selector == "latest" {
        head
    } else {
        winner.ok_or(Failure::Missing)?
    };

    let mut selected = Selection::new(version.normalized());

    if let Some(value) = package.total_downloads {
        selected.facts.metrics.push(PublicationMetric {
            kind: "downloads".into(),
            period: "lifetime".into(),
            value,
        });
    }

    Ok(selected)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_and_rc_major_rows_use_one_listed_history_without_downloads() {
        // Arrange
        let body = br#"{"totalHits":1,"data":[{"id":"Kit","version":"11.0.0-rc.10",
            "versions":[{"version":"11.0.0-rc.2"},{"version":"10.8.0-rc.4"},
            {"version":"10.3.0"},{"version":"11.0.0-rc.10"}]}]}"#;

        // Act
        let stable = select(body, "kit", "10").unwrap();
        let rc = select(body, "KIT", "11").unwrap();
        let absent = select(body, "kit", "10.5.0");
        let wrong = select(body, "other", "latest");

        // Assert
        assert_eq!(stable.version, "10.3.0");
        assert!(stable.facts.metrics.is_empty());
        assert_eq!(rc.version, "11.0.0-rc.10");
        assert!(matches!(absent, Err(Failure::Missing)));
        assert!(matches!(wrong, Err(Failure::Invalid)));
    }
}
