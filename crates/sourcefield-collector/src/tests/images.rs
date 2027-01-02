//! Exercise the container registry over loopback HTTP.

use super::*;

const IMAGE: &str = "ghcr.io/owner/link-check";
const SOURCE: &str = "image:ghcr.io/owner/link-check";

fn tags(tags: &[String]) -> (u16, String) {
    (
        200,
        json!({"name":"owner/link-check", "tags":tags}).to_string(),
    )
}

fn token() -> (u16, String) {
    (200, json!({"token":"anonymous"}).to_string())
}

async fn collect(responses: Vec<(u16, String)>) -> (Snapshot, Vec<String>) {
    let (endpoint, requests, worker) = fixture(responses);
    let mut collector = Collector::new(Some("public-token".into())).unwrap();
    collector.image_registry = endpoint;
    let mut config = config();
    config.repositories = serde_json::from_value(json!([
        {"id":"link-check", "repository":"owner/link-check", "summary":"Links", "image":IMAGE},
        {"id":"notes", "repository":"owner/notes", "summary":"Notes"}
    ]))
    .unwrap();
    let mut snapshot = Snapshot {
        mode: SnapshotMode::Live,
        ..Default::default()
    };

    collector
        .collect_image_versions(&config, &mut snapshot)
        .await;

    worker.join().unwrap();
    let requests = requests.lock().unwrap().clone();

    (snapshot, requests)
}

#[tokio::test]
async fn the_highest_complete_version_wins_without_credentials() {
    // Arrange
    let list = ["0.10.0", "0.9.0", "latest", "0.11.0-arm64", "1"].map(String::from);

    // Act
    let (snapshot, requests) = collect(vec![token(), tags(&list)]).await;

    // Assert
    assert_eq!(snapshot.image_versions[IMAGE], "0.10.0");
    assert_eq!(snapshot.sources[0].source, SOURCE);
    assert_eq!(snapshot.sources[0].status, DataStatus::Live);
    assert!(
        requests[0].starts_with(
            "GET /token?service=ghcr.io&scope=repository%3Aowner%2Flink-check%3Apull "
        )
    );
    assert!(requests[1].starts_with("GET /v2/owner/link-check/tags/list?n=1000 "));
    assert!(
        requests
            .iter()
            .all(|request| !request.contains("public-token"))
    );
}

#[tokio::test]
async fn later_pages_can_hold_the_newest_version() {
    // Arrange
    let first = (0..1000)
        .map(|index| format!("0.1.{index}"))
        .collect::<Vec<_>>();

    // Act
    let (snapshot, requests) = collect(vec![token(), tags(&first), tags(&["0.2.0".into()])]).await;

    // Assert
    assert_eq!(snapshot.image_versions[IMAGE], "0.2.0");
    assert!(requests[2].contains("?n=1000&last=0.1.999 "));
}

#[tokio::test]
async fn an_image_without_a_version_is_not_a_failure() {
    // Act
    let (snapshot, _) = collect(vec![token(), tags(&["latest".into()])]).await;

    // Assert
    assert!(snapshot.image_versions.is_empty());
    assert_eq!(snapshot.mode, SnapshotMode::Live);
}

#[tokio::test]
async fn denied_and_foreign_answers_are_not_trusted() {
    let foreign = json!({"name":"owner/other", "tags":["9.0.0"]}).to_string();

    for responses in [vec![(403, "{}".into())], vec![token(), (200, foreign)]] {
        // Act
        let (snapshot, _) = collect(responses).await;

        // Assert
        assert!(snapshot.image_versions.is_empty());
        assert_eq!(snapshot.sources[0].status, DataStatus::Partial);
        assert_eq!(snapshot.mode, SnapshotMode::Partial);
    }
}
