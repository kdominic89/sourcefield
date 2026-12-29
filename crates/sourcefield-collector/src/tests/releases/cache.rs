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
        fetched_at: "2026-10-01T10:00:00Z".into(),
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
    let mut replies = vec![(200, account()), (404, String::new())];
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
