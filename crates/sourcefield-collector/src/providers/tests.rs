//! Exercise the real dispatch, scheduling and candidate boundary without network access.

mod go_recovery;
mod matrix;
mod references;

use super::*;
use reqwest::header::HeaderMap;
use serde_json::json;

fn binding() -> Distribution {
    serde_json::from_value(json!({
        "id":"kit-main",
        "domain":"lab",
        "family":"kit",
        "label":"Tooling",
        "provider":"npm",
        "members":[{"name":"@kit/core","selectors":["latest","next"]}]
    }))
    .unwrap()
}

fn package() -> Transport {
    let responses = [
        json!({"latest":"1.0.0","next":"2.0.0-rc.2"}),
        json!({"name":"@kit/core","version":"1.0.0"}),
        json!({"name":"@kit/core","version":"2.0.0-rc.2"}),
    ];

    Transport::fixture(
        Provider::Npm,
        responses
            .into_iter()
            .map(|body| (200, HeaderMap::new(), body.to_string().into_bytes()))
            .collect(),
    )
}

#[tokio::test]
async fn ordered_unique_selectors_share_one_tag_snapshot() {
    // Arrange
    let mut group = binding();
    group.members[0].selectors.push("latest".into());
    let transport = package();
    let mut candidate = Snapshot::default();

    // Act
    collect_enabled(
        [&group].into_iter(),
        &mut candidate,
        &Snapshot::default(),
        true,
        transport.test_run(),
    )
    .await
    .unwrap();

    // Assert
    assert_eq!(
        transport.requests(),
        [
            "https://registry.npmjs.org/-/package/@kit%2fcore/dist-tags",
            "https://registry.npmjs.org/@kit%2fcore/1.0.0",
            "https://registry.npmjs.org/@kit%2fcore/2.0.0-rc.2"
        ]
    );
    assert_eq!(candidate.mode, SnapshotMode::Live);
    assert_eq!(candidate.schema_version, 2);
    assert_eq!(candidate.observations.len(), 2);
    assert_eq!(candidate.observations[0].version, "1.0.0");
    assert_eq!(candidate.observations[1].version, "2.0.0-rc.2");
    assert_eq!(candidate.sources[0].source, "distribution:kit-main");
}

#[tokio::test]
async fn strict_failure_preserves_the_original_candidate() {
    // Arrange
    let mut group = binding();
    group.members[0].selectors.push("absent".into());
    let transport = package();
    let mut candidate = Snapshot::default();
    let before = serde_json::to_vec(&candidate).unwrap();

    // Act
    let result = collect_enabled(
        [&group].into_iter(),
        &mut candidate,
        &Snapshot::default(),
        true,
        transport.test_run(),
    )
    .await;

    // Assert
    assert!(result.is_err());
    assert_eq!(serde_json::to_vec(&candidate).unwrap(), before);
    assert_eq!(transport.requests().len(), 3);
}

#[tokio::test]
async fn unverified_plans_never_fetch_or_create_a_live_source() {
    // Arrange
    let mut group = binding();
    group.members[0].planned = true;
    let transport = Transport::fixture(Provider::Npm, vec![]);
    let mut candidate = Snapshot::default();

    // Act
    collect_enabled(
        [&group].into_iter(),
        &mut candidate,
        &Snapshot::default(),
        false,
        transport.test_run(),
    )
    .await
    .unwrap();

    // Assert
    assert!(transport.requests().is_empty());
    assert!(candidate.observations.is_empty());
    assert!(candidate.sources.is_empty());
}

#[tokio::test]
async fn temporary_outage_is_scoped_to_eligible_selector_and_authority() {
    // Arrange
    let group = binding();
    let mut previous = Snapshot::default();
    let first = package();
    collect_enabled(
        [&group].into_iter(),
        &mut previous,
        &Snapshot::default(),
        true,
        first.test_run(),
    )
    .await
    .unwrap();
    previous.observations[1].authority = "other".into();
    let outage = Transport::fixture(Provider::Npm, vec![(429, HeaderMap::new(), vec![])]);
    let mut candidate = Snapshot::default();

    // Act
    collect_enabled(
        [&group].into_iter(),
        &mut candidate,
        &previous,
        false,
        outage.test_run(),
    )
    .await
    .unwrap();

    // Assert
    assert_eq!(outage.requests().len(), 1);
    assert_eq!(candidate.mode, SnapshotMode::Partial);
    assert_eq!(candidate.sources[0].status, DataStatus::Partial);
    assert_eq!(candidate.observations[0].status, "fallback");
    assert_eq!(
        candidate.observations[0].observed_at,
        previous.observations[0].observed_at
    );
    assert_eq!(candidate.observations[1].status, "unavailable");
    assert!(candidate.observations[1].version.is_empty());
}

#[tokio::test]
async fn policy_denial_never_recovers_a_recent_result() {
    // Arrange
    let group = binding();
    let mut previous = Snapshot::default();
    let first = package();
    collect_enabled(
        [&group].into_iter(),
        &mut previous,
        &Snapshot::default(),
        true,
        first.test_run(),
    )
    .await
    .unwrap();
    let denied = Transport::fixture(
        Provider::Npm,
        vec![(403, HeaderMap::new(), b"private".to_vec())],
    );
    let mut candidate = Snapshot::default();

    // Act
    collect_enabled(
        [&group].into_iter(),
        &mut candidate,
        &previous,
        false,
        denied.test_run(),
    )
    .await
    .unwrap();

    // Assert
    assert_eq!(denied.requests().len(), 1);
    assert!(
        candidate
            .observations
            .iter()
            .all(|item| item.status == "invalid" && item.version.is_empty())
    );
    assert!(
        !serde_json::to_string(&candidate.observations)
            .unwrap()
            .contains("private")
    );
}

#[test]
fn fallback_expiry_is_exclusive_and_never_rounded() {
    // Arrange
    let date = "2026-03-01T10:00:00Z";
    let at = OffsetDateTime::parse(date, &Rfc3339).unwrap();
    let end = at + time::Duration::hours(36);
    let nano = time::Duration::nanoseconds(1);

    // Act
    let checks = [
        fresh(date, None, None, end - nano),
        fresh(date, None, None, end),
        fresh(date, None, None, end + nano),
        fresh(date, None, None, at - nano),
        fresh(date, None, Some("2026-03-01T11:00:00Z"), end - nano),
        fresh(date, Some("2026-03-01T11:00:00Z"), None, end),
        fresh(date, Some("2026-03-01T09:00:00Z"), None, at),
        fresh("", None, None, at),
    ];

    // Assert
    assert_eq!(
        checks,
        [true, false, false, false, false, true, false, false]
    );
}

#[tokio::test]
async fn nuget_resolves_major_rows_from_one_case_insensitive_search() {
    // Arrange
    let mut group = binding();
    group.provider = Provider::NuGet;
    group.members[0].name = "Kit.Tools".into();
    group.members[0].selectors = vec!["11".into(), "10".into()];
    let service = br#"{"resources":[{"@type":"SearchQueryService",
        "@id":"https://azuresearch-usnc.nuget.org/query"}]}"#;
    let search = br#"{"totalHits":1,"data":[{"id":"kit.tools","version":"11.0.0-rc.10",
        "totalDownloads":0,"versions":[{"version":"11.0.0-rc.10"},{"version":"10.0.0"}]}]}"#;
    let transport = Transport::fixture(
        Provider::NuGet,
        vec![
            (200, HeaderMap::new(), service.to_vec()),
            (200, HeaderMap::new(), search.to_vec()),
        ],
    );
    let mut snapshot = Snapshot::default();

    // Act
    collect_enabled(
        [&group].into_iter(),
        &mut snapshot,
        &Snapshot::default(),
        true,
        transport.test_run(),
    )
    .await
    .unwrap();

    // Assert
    assert_eq!(transport.requests().len(), 2);
    assert_eq!(snapshot.observations[0].name, "Kit.Tools");
    assert_eq!(snapshot.observations[0].version, "11.0.0-rc.10");
    assert_eq!(snapshot.observations[1].version, "10.0.0");
    assert_eq!(snapshot.observations[1].facts.metrics[0].value, 0);
}

#[tokio::test]
async fn preview_cannot_seed_permissive_distribution_fallback() {
    // Arrange
    let group = binding();
    let mut previous = Snapshot::default();
    let first = package();
    collect_enabled(
        [&group].into_iter(),
        &mut previous,
        &Snapshot::default(),
        true,
        first.test_run(),
    )
    .await
    .unwrap();
    previous.mode = SnapshotMode::Preview;
    let outage = Transport::fixture(Provider::Npm, vec![(429, HeaderMap::new(), vec![])]);
    let mut candidate = Snapshot::default();

    // Act
    collect_enabled(
        [&group].into_iter(),
        &mut candidate,
        &previous,
        false,
        outage.test_run(),
    )
    .await
    .unwrap();

    // Assert
    assert_eq!(candidate.sources[0].status, DataStatus::Missing);
    assert!(
        candidate
            .observations
            .iter()
            .all(|row| row.version.is_empty())
    );
}

#[tokio::test]
async fn signed_negative_catalog_evidence_remains_unlinked() {
    // Arrange
    let mut group = binding();
    group.provider = Provider::WinGet;
    group.members[0].name = "Example.Kit".into();
    let transport = Transport::fixture(Provider::WinGet, vec![]);
    let run = transport.test_run();
    let roster = Roster::resolve(&run, &group, &Snapshot::default()).await;
    let job = roster.job(run, &group.members[0]);
    let now = OffsetDateTime::now_utc();
    let mut negative = Selection::new("");
    negative.observed_at = Some((now - time::Duration::hours(1)).format(&Rfc3339).unwrap());
    negative.facts.evidence = vec![
        "winget:manifest-only".into(),
        "listing:absent".into(),
        "github-attestation:v1".into(),
    ];

    // Act
    let response = job.resolve("1.2.3", Ok(negative), false, now, None);

    // Assert
    assert_eq!(response.status, "missing");
    assert!(response.version.is_empty());
    assert!(!response.verified);
    assert_eq!(response.facts.evidence[0], "winget:manifest-only");
}

#[tokio::test]
async fn healthy_registry_stays_live_during_a_github_outage() {
    // Arrange
    let group = binding();
    let transport = package();
    let mut snapshot = Snapshot {
        mode: SnapshotMode::Partial,
        sources: vec![SourceStatus {
            source: "github:user".into(),
            status: DataStatus::Missing,
        }],
        ..Snapshot::default()
    };

    // Act
    collect_enabled(
        [&group].into_iter(),
        &mut snapshot,
        &Snapshot::default(),
        false,
        transport.test_run(),
    )
    .await
    .unwrap();

    // Assert
    assert_eq!(snapshot.mode, SnapshotMode::Partial);
    assert_eq!(snapshot.sources[0].status, DataStatus::Missing);
    assert_eq!(snapshot.sources[1].status, DataStatus::Live);
    assert_eq!(snapshot.observations.len(), 2);
    assert!(snapshot.observations.iter().all(|row| row.status == "live"));
}

#[tokio::test]
async fn distribution_rows_do_not_consume_project_node_reservations() {
    // Arrange
    let mut group = binding();
    group.members = (0..513)
        .map(|n| DistributionMember {
            name: format!("kit-{n}"),
            ..Default::default()
        })
        .collect();
    let transport = Transport::fixture(
        Provider::Npm,
        vec![(404, HeaderMap::new(), vec![]); 513 * 2],
    );
    let mut snapshot = Snapshot::default();

    // Act
    let result = collect_enabled(
        [&group].into_iter(),
        &mut snapshot,
        &Snapshot::default(),
        false,
        transport.test_run(),
    )
    .await;

    // Assert
    assert!(result.is_ok());
    assert_eq!(snapshot.observations.len(), 513);
    assert_eq!(snapshot.observations[512].name, "kit-512");
    assert_eq!(transport.requests().len(), 513 * 2);
}

#[tokio::test]
async fn python_selectors_share_one_uncacheable_revision_across_a_split_json_token() {
    // Arrange
    let mut group = binding();
    group.provider = Provider::PyPi;
    group.members[0].name = "kit".into();
    group.members[0].selectors = vec!["latest".into(), "1.0".into()];
    let file = |version: &str| json!({"filename":format!("kit-{version}.tar.gz"), "hashes":{"sha256":"d".repeat(64)}});
    let document = json!({
        "name":"kit", "versions":["1.0","2.0"], "files":[file("1.0"),file("2.0")]
    })
    .to_string();

    let split = crate::MAX_RESPONSE_BYTES;
    let mut body = vec![b' '; split - 5];
    body.extend_from_slice(document.as_bytes());
    let total = body.len();
    let tail = body.split_off(split);
    let response = |start, end, bytes| {
        let mut fields = HeaderMap::new();
        let range = format!("bytes {start}-{end}/{total}");
        fields.insert("content-type", transport::SIMPLE.parse().unwrap());
        fields.insert("content-range", range.parse().unwrap());
        fields.insert("etag", "\"same\"".parse().unwrap());
        fields.insert("cache-control", "no-store".parse().unwrap());

        (206, fields, bytes)
    };

    let transport = Transport::fixture(
        Provider::PyPi,
        vec![
            response(0, split - 1, body),
            response(split, total - 1, tail),
        ],
    );
    let mut candidate = Snapshot::default();

    // Act
    let result = collect_enabled(
        [&group].into_iter(),
        &mut candidate,
        &Snapshot::default(),
        true,
        transport.test_run(),
    )
    .await;

    // Assert
    assert!(result.is_ok());
    assert_eq!(transport.requests().len(), 2);
    assert_eq!(candidate.observations.len(), 2);
    assert_eq!(candidate.observations[0].version, "2.0");
    assert_eq!(candidate.observations[1].version, "1.0");
    assert!(
        candidate
            .observations
            .iter()
            .all(|row| row.fallback_until.is_some())
    );
}
