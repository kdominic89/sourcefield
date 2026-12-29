//! Exercise the full registry pass after failure of a single repository policy.

use super::*;
use sourcefield_core::{ReleaseLine, restore_package_cache};

fn previous_observation() -> Snapshot {
    let line = |major| ReleaseLine {
        major,
        frameworks: vec![major],
        versions: BTreeMap::from([("example.caching".into(), format!("{major}.0.0"))]),
    };

    let mut previous = Snapshot {
        fetched_at: (OffsetDateTime::now_utc() - Duration::hours(1))
            .format(&Rfc3339)
            .unwrap(),
        mode: SnapshotMode::Live,
        ..Snapshot::default()
    };

    record(&mut previous, SOURCE, true);
    previous
        .release_lines
        .insert(REPOSITORY.into(), vec![line(11), line(10)]);

    previous
}

async fn refresh(previous: &Snapshot) -> Snapshot {
    let mut replies = vec![(200, account()), (429, String::new())];
    replies.extend(searches());
    let (endpoint, _, worker) = fixture(replies);
    let config = opted_in();
    let mut current = local_collector(endpoint)
        .collect_with_policy_cache(&config, false, Some(previous))
        .await
        .unwrap();

    worker.join().unwrap();
    restore_package_cache(&mut current, previous, &config);

    current
}

#[tokio::test]
async fn cached_majors_use_live_versions_from_exact_and_owner_queries() {
    // Arrange
    let previous = previous_observation();

    // Act
    let current = refresh(&previous).await;

    // Assert
    let lines = current.repository_lines(REPOSITORY);
    assert_eq!(current.mode, SnapshotMode::Partial);
    assert!(
        current
            .sources
            .iter()
            .any(|entry| entry.source == SOURCE && entry.status == DataStatus::Fallback)
    );
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].version("Example.Caching"), Some("11.0.2"));
    assert_eq!(lines[1].version("Example.Caching"), Some("10.10.0.4"));
    assert_eq!(
        lines[1].version("Example.Migrations.Provider"),
        Some("10.3.0")
    );
    assert_eq!(
        lines[0].version("Example.Migrations.Provider"),
        Some("11.0.0-rc.1")
    );
    assert_eq!(lines[1].version("Example.Migrations.Other"), None);
}

#[tokio::test]
async fn preview_majors_cannot_authorize_live_version_selection() {
    // Arrange
    let mut previous = previous_observation();
    previous.mode = SnapshotMode::Preview;

    // Act
    let current = refresh(&previous).await;

    // Assert
    assert!(current.release_lines.is_empty());
    assert!(
        current
            .sources
            .iter()
            .any(|entry| entry.source == SOURCE && entry.status == DataStatus::Missing)
    );
}

#[tokio::test]
async fn authoritative_policy_denial_does_not_restore_cached_targets() {
    // Arrange
    let previous = previous_observation();
    let mut replies = vec![(200, account()), (403, "denied".into())];
    replies.extend(searches());
    let (endpoint, _, worker) = fixture(replies);
    let config = opted_in();

    // Act
    let current = local_collector(endpoint)
        .collect_with_policy_cache(&config, false, Some(&previous))
        .await
        .unwrap();

    // Assert
    worker.join().unwrap();
    assert!(current.release_lines.is_empty());
    assert_eq!(current.packages.len(), 2);
    assert!(
        !current
            .sources
            .iter()
            .any(|entry| entry.status == DataStatus::Fallback)
    );
}

#[tokio::test]
async fn exact_owner_contradiction_wins_over_transient_inventory_failure() {
    // Arrange
    let mut previous = previous_observation();
    previous.packages.push(PackageSnapshot {
        id: "Example.Caching".into(),
        owner: Some("example-labs".into()),
        version: Some("1.0.0".into()),
        total_downloads: Some(23),
        ..Default::default()
    });
    let mut replies = responses();
    replies[5].1 = replies[5].1.replace("eXample-Labs", "different");
    replies[6] = (429, String::new());
    let (endpoint, _, worker) = fixture(replies);
    let config = opted_in();
    let mut current = local_collector(endpoint)
        .collect(&config, false)
        .await
        .unwrap();

    // Act
    restore_package_cache(&mut current, &previous, &config);

    // Assert
    worker.join().unwrap();
    assert!(
        current
            .packages
            .iter()
            .all(|package| package.version.is_none())
    );
    assert!(
        !current
            .sources
            .iter()
            .any(|entry| entry.status == DataStatus::Fallback)
    );
}

#[tokio::test]
async fn permissive_mixed_refresh_survives_github_outage_without_a_baseline() {
    // Arrange
    let (endpoint, _, worker) = fixture(vec![(429, String::new()), (429, String::new())]);
    let mut config = config();
    config.collection.discover_public_repositories = true;
    config.distributions.push(
        serde_json::from_value(json!({
            "id":"kit-main","domain":"lab","family":"kit","label":"Kit","provider":"npm",
            "members":[{"name":"@kit/core"}]
        }))
        .unwrap(),
    );

    // Act
    let result = local_collector(endpoint)
        .collect_with_policy_cache(&config, false, Some(&Snapshot::default()))
        .await;

    // Assert
    worker.join().unwrap();
    let current = result.unwrap();
    assert_eq!(current.mode, SnapshotMode::Partial);
    assert!(current.user.login.is_empty());
    assert!(
        current
            .sources
            .iter()
            .any(|source| source.source == "github:user")
    );
    assert!(
        current
            .sources
            .iter()
            .any(|source| source.source == "github:repositories:owner")
    );
}

#[tokio::test]
async fn contradictory_owner_response_cannot_restore_an_exact_package() {
    // Arrange
    let mut previous = previous_observation();
    previous.packages.push(PackageSnapshot {
        id: "Example.Caching".into(),
        owner: Some("example-labs".into()),
        version: Some("1.0.0".into()),
        total_downloads: Some(23),
        ..Default::default()
    });
    let mut replies = responses();
    replies[5] = (429, String::new());
    replies[6] = (403, String::new());
    let (endpoint, _, worker) = fixture(replies);
    let config = opted_in();
    let mut current = local_collector(endpoint)
        .collect(&config, false)
        .await
        .unwrap();

    // Act
    restore_package_cache(&mut current, &previous, &config);

    // Assert
    worker.join().unwrap();
    assert!(current.packages.is_empty());
    assert!(
        !current
            .sources
            .iter()
            .any(|entry| entry.status == DataStatus::Fallback)
    );
}

#[tokio::test]
async fn denied_github_identity_allows_remaining_mixed_acquisition() {
    // Arrange
    let (endpoint, _, worker) = fixture(vec![(403, String::new())]);
    let mut config = config();
    config.distributions.push(
        serde_json::from_value(json!({
            "id":"kit-main","domain":"lab","family":"kit","label":"Kit","provider":"npm",
            "members":[{"name":"@kit/core"}]
        }))
        .unwrap(),
    );

    // Act
    let current = local_collector(endpoint)
        .collect_with_policy_cache(&config, false, Some(&Snapshot::default()))
        .await
        .unwrap();

    // Assert
    worker.join().unwrap();
    assert_eq!(current.mode, SnapshotMode::Partial);
    assert!(current.user.login.is_empty());
    assert_eq!(current.sources[0].status, DataStatus::Partial);
}

#[tokio::test]
async fn tiny_owner_pages_cannot_bypass_the_page_budget() {
    // Arrange
    let pages = (0..64)
        .map(|index| {
            let response = json!({"totalHits":65,"data":[{
                "id":format!("Unrelated.{index}"),"owners":[],"version":"1.0.0"
            }]});
            (200, response.to_string())
        })
        .collect();
    let (endpoint, requests, worker) = fixture(pages);
    let config = opted_in();
    let collector = local_collector(endpoint.clone());

    // Act
    let result = collector
        .discover_packages(
            &config,
            "example-labs",
            Some(&endpoint),
            &mut BTreeMap::new(),
        )
        .await;

    // Assert
    worker.join().unwrap();
    assert_eq!(requests.lock().unwrap().len(), 64);
    assert!(
        matches!(result, Err(CollectorError::Response(reason)) if reason == "NuGet page limit exceeded")
    );
}
