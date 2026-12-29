//! Cross-provider admissions must finish before any source status is published.

use super::*;

fn distributions() -> [Distribution; 2] {
    let directory = serde_json::from_value(json!({
        "id":"directory", "domain":"lab", "family":"kit", "label":"Servers",
        "provider":"mcp-registry", "members":[{"name":"org.example/server"}]
    }))
    .unwrap();

    let package = serde_json::from_value(json!({
        "id":"packages", "domain":"lab", "family":"kit", "label":"Tools",
        "provider":"nuget", "members":[{"name":"Kit.Tools"}]
    }))
    .unwrap();

    [directory, package]
}

fn fixtures(referenced: &str) -> Transport {
    with_packages(json!([{"registryType":"nuget","identifier":"kit.tools","version":referenced}]))
}

fn contradictory_hashes() -> Transport {
    let packages = ["a", "b"].map(|digit| {
        json!({
            "registryType":"nuget", "identifier":"kit.tools",
            "version":"1.1.0", "fileSha256":digit.repeat(64)
        })
    });

    with_packages(json!(packages))
}

fn with_packages(packages: serde_json::Value) -> Transport {
    // All three requests get the same synthetic envelope so the fixture is independent
    // of which task reaches the transport first.
    let response = json!({
        "server": {
            "name":"org.example/server", "version":"9.0.0",
            "packages":packages
        },
        "_meta":{"io.modelcontextprotocol.registry/official":{"status":"active","isLatest":true}},
        "resources":[{
            "@type":"SearchQueryService", "@id":"https://azuresearch-usnc.nuget.org/query"
        }],
        "totalHits":1, "data":[{
            "id":"Kit.Tools","version":"1.1.0","totalDownloads":30,
            "versions":[{"version":"1.0.0"},{"version":"1.1.0"}]
        }]
    })
    .to_string()
    .into_bytes();

    Transport::fixture(
        Provider::McpRegistry,
        vec![(200, HeaderMap::new(), response); 3],
    )
}

#[tokio::test]
async fn version_skew_keeps_both_observations_live() {
    // Arrange
    let groups = distributions();
    let transport = fixtures("1.0.0");
    let mut snapshot = Snapshot::default();

    // Act
    collect_enabled(
        groups.iter(),
        &mut snapshot,
        &Snapshot::default(),
        false,
        transport.test_run(),
    )
    .await
    .unwrap();

    // Assert
    let server = &snapshot.observations[0];
    let package = &snapshot.observations[1];
    assert_eq!(snapshot.mode, SnapshotMode::Live);
    assert_eq!(server.status, "live");
    assert_eq!(server.version, "9.0.0");
    assert!(
        server
            .facts
            .evidence
            .iter()
            .any(|e| e == "ref|nuget|kit.tools|1.0.0|")
    );
    assert_eq!(package.status, "live");
    assert_eq!(package.version, "1.1.0");
    assert_eq!(snapshot.sources[0].status, DataStatus::Live);
    assert_eq!(snapshot.sources[1].status, DataStatus::Live);
}

#[tokio::test]
async fn strict_refresh_accepts_an_independently_advanced_package() {
    // Arrange
    let groups = distributions();
    let transport = fixtures("1.0.0");
    let mut snapshot = Snapshot::default();

    // Act
    collect_enabled(
        groups.iter().rev(),
        &mut snapshot,
        &Snapshot::default(),
        true,
        transport.test_run(),
    )
    .await
    .unwrap();

    // Assert
    assert_eq!(snapshot.mode, SnapshotMode::Live);
    assert_eq!(snapshot.observations[0].version, "1.1.0");
    assert_eq!(snapshot.observations[1].version, "9.0.0");
    assert!(
        snapshot
            .sources
            .iter()
            .all(|source| source.status == DataStatus::Live)
    );
}

#[tokio::test]
async fn strict_conflict_preserves_the_candidate() {
    // Arrange
    let groups = distributions();
    let transport = contradictory_hashes();
    let mut snapshot = Snapshot::default();
    let before = serde_json::to_vec(&snapshot).unwrap();

    // Act
    let result = collect_enabled(
        groups.iter(),
        &mut snapshot,
        &Snapshot::default(),
        true,
        transport.test_run(),
    )
    .await;

    // Assert
    assert!(result.is_err());
    assert_eq!(serde_json::to_vec(&snapshot).unwrap(), before);
}

#[tokio::test]
async fn conflicting_hashes_invalidate_only_the_server_in_permissive_mode() {
    // Arrange
    let groups = distributions();
    let transport = contradictory_hashes();
    let mut snapshot = Snapshot::default();

    // Act
    collect_enabled(
        groups.iter(),
        &mut snapshot,
        &Snapshot::default(),
        false,
        transport.test_run(),
    )
    .await
    .unwrap();

    // Assert
    assert_eq!(snapshot.mode, SnapshotMode::Partial);
    assert_eq!(snapshot.observations[0].status, "invalid");
    assert_eq!(snapshot.observations[0].facts, ReleaseFacts::default());
    assert_eq!(snapshot.observations[1].status, "live");
    assert_eq!(snapshot.observations[1].version, "1.1.0");
}

#[tokio::test]
async fn matching_reference_preserves_both_independent_versions() {
    // Arrange
    let groups = distributions();
    let transport = fixtures("1.1.0");
    let mut snapshot = Snapshot::default();

    // Act
    collect_enabled(
        groups.iter(),
        &mut snapshot,
        &Snapshot::default(),
        true,
        transport.test_run(),
    )
    .await
    .unwrap();

    // Assert
    assert_eq!(snapshot.mode, SnapshotMode::Live);
    assert_eq!(snapshot.observations[0].version, "9.0.0");
    assert_eq!(snapshot.observations[1].version, "1.1.0");
    assert_eq!(transport.requests().len(), 3);
}

#[tokio::test]
async fn npm_version_skew_preserves_the_deprecated_server_and_its_own_link() {
    // Arrange
    let mut config = sourcefield_core::load_config(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../config/profile.toml"
    ))
    .unwrap();

    let [mut directory, _] = distributions();
    directory.domain = "personal".into();

    let mut package = binding();
    package.domain = "personal".into();
    package.members[0].selectors.clear();
    package.members[0].name = "@sample/button".into();
    config.version = 2;
    config.distributions = vec![directory, package];

    let bytes = json!({
        "server": {
            "name":"org.example/server", "version":"9.0.0",
            "packages":[{"registryType":"npm","identifier":"@sample/button","version":"1.0.0"}]
        },
        "_meta":{
            "io.modelcontextprotocol.registry/official":{"status":"deprecated","isLatest":true}
        },
        "latest":"1.1.0", "version":"1.1.0", "name":"@sample/button"
    })
    .to_string()
    .into_bytes();

    let transport = Transport::fixture(Provider::Npm, vec![(200, HeaderMap::new(), bytes); 3]);
    let mut snapshot = Snapshot::default();

    // Act
    collect_enabled(
        config.distributions.iter(),
        &mut snapshot,
        &Snapshot::default(),
        false,
        transport.test_run(),
    )
    .await
    .unwrap();

    let state = sourcefield_core::build_state(&config, &snapshot, "2026-10-01T00:00:00Z").unwrap();

    // Assert
    let server = &state.sections[0].rows[0];
    let release = &state.sections[1].rows[0];
    assert_eq!(server.status, "live");
    assert_eq!(server.version, "9.0.0");
    assert!(server.deprecated);
    assert_eq!(
        server.url.as_deref(),
        Some(concat!(
            "https://registry.modelcontextprotocol.io/v0.1/servers/",
            "org.example%2Fserver/versions/9.0.0"
        ))
    );
    assert!(!release.deprecated);
    assert_eq!(release.status, "live");
    assert_eq!(release.version, "1.1.0");
    assert_eq!(
        release.url.as_deref(),
        Some("https://www.npmjs.com/package/@sample/button/v/1.1.0")
    );
}
