//! Exercise public policy collection and verified NuGet inventories over loopback HTTP.

mod cache;

use super::*;

const REPOSITORY: &str = "example-labs/Demo";
const SOURCE: &str = "github:release-policy:example-labs/Demo";

/// A published package outside the discovery prefix proves both query paths contribute.
fn opted_in() -> Config {
    let mut config = config();
    config.publications = full_config().publications;
    let group = &mut config.publications[0];
    group.owner = Some("Example-Labs".into());
    group.show_in_readme = true;
    group.family_info = Some(Box::new(sourcefield_core::PublicationFamily {
        release_policy: true,
        ..Default::default()
    }));

    let project = serde_json::from_value(json!({
        "id":group.id, "domain":group.domain, "label":"Demo", "surface_label":"Demo",
        "visibility":"public", "status":"active", "visual":"database", "anchor":[500,500],
        "summary":"Example", "show_in_readme":true, "repository":REPOSITORY
    }))
    .unwrap();

    config.projects.push(project);

    config
}

fn policy() -> String {
    json!({
        "schemaVersion":1, "repository":REPOSITORY,
        "lines":[
            {"state":"active", "packageMajor":11, "sourceRef":"refs/heads/main"},
            {"state":"active", "packageMajor":10, "sourceRef":"refs/heads/maintenance/10.x"}
        ]
    })
    .to_string()
}

fn props(targets: &str) -> String {
    format!(
        "<Project><PropertyGroup><TargetFrameworks>{targets}</TargetFrameworks>\
        </PropertyGroup></Project>"
    )
}

fn searches() -> Vec<(u16, String)> {
    let index = json!({
        "resources":[{"@type":"SearchQueryService/3.5.0","@id":"FIXTURE_ENDPOINT/query"}]
    });

    let exact = json!({"data":[{
        "id":"EXAMPLE.CACHING", "owners":"eXample-Labs", "version":"11.0.2+build",
        "totalDownloads":42, "versions":[
            {"version":"10.9.9"}, {"version":"10.10.0.4"}, {"version":"10.11.0-rc.2"},
            {"version":"12.0.0"}, {"version":"invalid"}
        ]
    }]});

    let owner = json!({"totalHits":2,"data":[
        {
            "id":"Example.Migrations.Provider", "owners":["EXAMPLE-LABS"],
            "version":"11.0.0-rc.1", "totalDownloads":5,
            "versions":[{"version":"10.2.0"},{"version":"10.3.0"}]
        },
        {
            "id":"Example.Migrations.Other", "owners":["someone-else"],
            "version":"10.8.0", "totalDownloads":5
        }
    ]});

    vec![
        (200, index.to_string()),
        (200, exact.to_string()),
        (200, owner.to_string()),
    ]
}

fn responses() -> Vec<(u16, String)> {
    let mut responses = vec![
        (200, account()),
        (200, policy()),
        (200, props("net10.0;net11.0")),
        (200, props("net10.0")),
    ];

    responses.extend(searches());

    responses
}

fn local_collector(endpoint: String) -> Collector {
    fixture_collector(endpoint, None)
}

/// Always supply an aggregate token to prove it cannot authorize repository access.
fn fixture_collector(endpoint: String, token: Option<String>) -> Collector {
    let mut collector = Collector::new(token)
        .unwrap()
        .with_private_token(Some("private-fixture".into()));

    collector.github_api = endpoint.clone();
    collector.nuget_api = endpoint;

    collector
}

fn public_metadata() -> String {
    json!({"id":77, "full_name":"Example-Labs/demo", "private":false, "visibility":"public"})
        .to_string()
}

#[tokio::test]
async fn authenticated_contents_are_bracketed_by_public_identity_checks() {
    // Arrange
    let mut replies = responses();
    replies.insert(1, (200, public_metadata()));
    replies.insert(5, (200, public_metadata()));
    let (endpoint, requests, worker) = fixture(replies);
    let collector = fixture_collector(endpoint, Some("public-fixture".into()));

    // Act
    let snapshot = collector.collect(&opted_in(), false).await.unwrap();

    // Assert
    worker.join().unwrap();
    let requests = requests.lock().unwrap();

    assert_eq!(snapshot.mode, SnapshotMode::Live);
    assert_eq!(snapshot.repository_lines(REPOSITORY).len(), 2);
    assert_eq!(requests.len(), 9);
    assert!(requests[1].starts_with("GET /repos/example-labs/Demo HTTP/"));
    assert!(requests[5].starts_with("GET /repos/example-labs/Demo HTTP/"));
    assert!(requests[2..5].iter().all(|request| {
        request.starts_with("GET /repos/example-labs/Demo/contents/")
            && request.contains("application/vnd.github.raw+json")
    }));
    assert!(requests[1..6].iter().all(|request| {
        request
            .lines()
            .any(|line| line.eq_ignore_ascii_case("authorization: Bearer public-fixture"))
    }));
    assert!(
        requests
            .iter()
            .all(|request| !request.contains("private-fixture"))
    );
    assert!(
        requests[6..]
            .iter()
            .all(|request| !request.to_ascii_lowercase().contains("authorization:"))
    );
}

async fn assert_metadata_denied(status: u16, body: String) {
    // Arrange
    let mut replies = vec![(200, account()), (status, body)];
    replies.extend(searches());
    let (endpoint, requests, worker) = fixture(replies);
    let collector = fixture_collector(endpoint, Some("public-fixture".into()));

    // Act
    let snapshot = collector.collect(&opted_in(), false).await.unwrap();

    // Assert
    worker.join().unwrap();
    let requests = requests.lock().unwrap();

    assert!(requests[1].starts_with("GET /repos/example-labs/Demo HTTP/"));
    assert!(
        requests
            .iter()
            .all(|request| !request.contains("/contents/"))
    );
    assert_eq!(snapshot.mode, SnapshotMode::Partial);
    assert_eq!(snapshot.packages.len(), 2);
    assert!(snapshot.release_lines.is_empty());
    assert_eq!(snapshot.warnings, [format!("Source unavailable: {SOURCE}")]);
}

#[tokio::test]
async fn authenticated_reads_reject_a_different_owner_with_the_same_repository_name() {
    let body = public_metadata().replace("Example-Labs", "Other-Labs");

    assert_metadata_denied(200, body).await;
}

#[tokio::test]
async fn authenticated_reads_reject_a_private_flag_despite_public_visibility() {
    let body = json!({"id":77, "full_name":REPOSITORY, "private":true, "visibility":"public"});

    assert_metadata_denied(200, body.to_string()).await;
}

#[tokio::test]
async fn authenticated_reads_reject_internal_visibility_despite_a_false_private_flag() {
    let body = json!({"id":77, "full_name":REPOSITORY, "private":false, "visibility":"internal"});

    assert_metadata_denied(200, body.to_string()).await;
}

#[tokio::test]
async fn authenticated_reads_require_the_private_flag() {
    let body = json!({"id":77, "full_name":REPOSITORY, "visibility":"public"});

    assert_metadata_denied(200, body.to_string()).await;
}

#[tokio::test]
async fn authenticated_reads_require_the_visibility_field() {
    let body = json!({"id":77, "full_name":REPOSITORY, "private":false});

    assert_metadata_denied(200, body.to_string()).await;
}

#[tokio::test]
async fn authenticated_reads_reject_an_oversized_metadata_document() {
    let padding = " ".repeat(release_policy::MAX_DOCUMENT_BYTES);

    assert_metadata_denied(200, format!("{}{padding}", public_metadata())).await;
}

#[tokio::test]
async fn authenticated_reads_never_fall_back_to_anonymous_after_denial() {
    assert_metadata_denied(403, "sensitive diagnostic".into()).await;
}

#[tokio::test]
async fn authenticated_reads_reject_partial_http_responses_even_with_valid_json() {
    assert_metadata_denied(206, public_metadata()).await;
}

#[tokio::test]
async fn authenticated_reads_require_a_repository_id() {
    let body = json!({"full_name":REPOSITORY, "private":false, "visibility":"public"});

    assert_metadata_denied(200, body.to_string()).await;
}

#[tokio::test]
async fn authenticated_reads_reject_a_zero_repository_id() {
    let metadata = public_metadata().replace("77", "0");

    assert_metadata_denied(200, metadata).await;
}

#[tokio::test]
async fn authenticated_reads_require_the_full_repository_name() {
    let body = json!({"id":77, "private":false, "visibility":"public"});

    assert_metadata_denied(200, body.to_string()).await;
}

#[tokio::test]
async fn authenticated_reads_discard_lines_when_visibility_changes_before_admission() {
    let metadata = public_metadata().replace("public", "private");

    assert_recheck_denied(metadata).await;
}

#[tokio::test]
async fn authenticated_reads_discard_lines_if_the_repository_name_was_reused() {
    let metadata = public_metadata().replace("77", "78");

    assert_recheck_denied(metadata).await;
}

async fn assert_recheck_denied(metadata: String) {
    // Arrange
    let mut replies = responses();
    replies.insert(1, (200, public_metadata()));
    replies.insert(5, (200, metadata));
    let (endpoint, _, worker) = fixture(replies);
    let collector = fixture_collector(endpoint, Some("public-fixture".into()));

    // Act
    let snapshot = collector.collect(&opted_in(), false).await.unwrap();

    // Assert
    worker.join().unwrap();
    assert_eq!(snapshot.mode, SnapshotMode::Partial);
    assert!(snapshot.release_lines.is_empty());
    assert_eq!(snapshot.packages.len(), 2);
    assert_eq!(snapshot.warnings, [format!("Source unavailable: {SOURCE}")]);
}

#[tokio::test]
async fn authenticated_contents_do_not_follow_redirects() {
    // Arrange
    let mut replies = vec![
        (200, account()),
        (200, public_metadata()),
        (302, String::new()),
    ];
    replies.extend(searches());
    let (endpoint, requests, worker) = fixture_with_headers(replies, "Location: /moved\r\n");
    let collector = fixture_collector(endpoint, Some("public-fixture".into()));

    // Act
    let snapshot = collector.collect(&opted_in(), false).await.unwrap();

    // Assert
    worker.join().unwrap();
    let requests = requests.lock().unwrap();

    assert!(requests[2].starts_with("GET /repos/example-labs/Demo/contents/"));
    assert!(
        requests
            .iter()
            .all(|request| !request.contains("GET /moved"))
    );
    assert_eq!(snapshot.mode, SnapshotMode::Partial);
    assert_eq!(snapshot.packages.len(), 2);
    assert!(snapshot.release_lines.is_empty());
}

#[tokio::test]
async fn prerelease_only_line_uses_verified_heads_and_numeric_history() {
    // Arrange
    let mut replies = responses();
    replies[5].1 = json!({"data":[{
        "id":"Example.Caching", "owners":"Example-Labs", "version":"11.0.0-rc.1",
        "totalDownloads":42, "versions":[
            {"version":"10.0.0-RC.10+ci.3"}, {"version":"10.0.0-rc.2"},
            {"version":"10.0.1-rc.01"}, {"version":"10.1.0-bad/label"}
        ]
    }]})
    .to_string();

    let (endpoint, _, worker) = fixture(replies);
    let collector = local_collector(endpoint);

    // Act
    let snapshot = collector.collect(&opted_in(), false).await.unwrap();

    // Assert
    worker.join().unwrap();
    let lines = snapshot.repository_lines(REPOSITORY);
    assert_eq!(snapshot.mode, SnapshotMode::Live);
    assert_eq!(lines[0].version("Example.Caching"), Some("11.0.0-rc.1"));
    assert_eq!(lines[1].version("Example.Caching"), Some("10.0.0-rc.10"));
}

#[tokio::test]
async fn a_single_active_major_does_not_infer_lines_from_targets_or_nuget_history() {
    // Arrange
    let mut replies = responses();
    let mut single: serde_json::Value = serde_json::from_str(&policy()).unwrap();
    single["lines"].as_array_mut().unwrap().truncate(1);
    replies[1].1 = single.to_string();
    replies.remove(3);
    let (endpoint, _, worker) = fixture(replies);
    let collector = local_collector(endpoint);

    // Act
    let snapshot = collector.collect(&opted_in(), false).await.unwrap();

    // Assert
    worker.join().unwrap();
    let lines = snapshot.repository_lines(REPOSITORY);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].major, 11);
    assert_eq!(lines[0].frameworks, [10, 11]);
    assert_eq!(lines[0].version("Example.Caching"), Some("11.0.2"));
}

#[tokio::test]
async fn active_lines_prefer_verified_stable_versions_per_member() {
    // Arrange
    let (endpoint, _, worker) = fixture(responses());
    let collector = local_collector(endpoint);

    // Act
    let snapshot = collector.collect(&opted_in(), false).await.unwrap();

    // Assert
    worker.join().unwrap();
    let lines = snapshot.repository_lines(REPOSITORY);

    assert_eq!(snapshot.mode, SnapshotMode::Live);
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].major, 11);
    assert_eq!(lines[0].frameworks, [10, 11]);
    assert_eq!(lines[0].versions.len(), 2);
    assert_eq!(
        lines[0].version("Example.Migrations.Provider"),
        Some("11.0.0-rc.1")
    );
    assert_eq!(lines[0].version("Example.Caching"), Some("11.0.2"));
    assert_eq!(lines[1].major, 10);
    assert_eq!(lines[1].frameworks, [10]);
    assert_eq!(lines[1].versions.len(), 2);
    assert_eq!(lines[1].versions["example.caching"], "10.10.0.4");
    assert_eq!(lines[1].versions["example.migrations.provider"], "10.3.0");
}

#[tokio::test]
async fn public_contents_use_fixed_paths_encoded_branches_and_no_credentials() {
    // Arrange
    let (endpoint, requests, worker) = fixture(responses());
    let collector = local_collector(endpoint);

    // Act
    let result = collector.collect(&opted_in(), false).await;

    // Assert
    worker.join().unwrap();
    let requests = requests.lock().unwrap();

    assert!(result.is_ok());
    assert_eq!(requests.len(), 7);
    assert!(
        requests[1]
            .starts_with("GET /repos/example-labs/Demo/contents/.github/release-policy.json HTTP/")
    );
    assert!(requests[2].contains("/contents/Directory.Build.props?ref=main HTTP/"));
    assert!(requests[3].contains("/contents/Directory.Build.props?ref=maintenance%2F10.x HTTP/"));
    assert!(
        requests[1..4]
            .iter()
            .all(|request| request.contains("application/vnd.github.raw+json"))
    );
    assert!(
        requests[1..]
            .iter()
            .all(|request| !request.to_ascii_lowercase().contains("authorization:"))
    );
    assert!(
        requests[5..]
            .iter()
            .all(|request| request.contains("semVerLevel=2.0.0"))
    );
}

#[tokio::test]
async fn one_unavailable_branch_invalidates_the_policy_without_losing_packages() {
    // Arrange
    let mut responses = responses();
    responses[3] = (404, "sensitive response text".into());
    let (endpoint, _, worker) = fixture(responses);
    let collector = local_collector(endpoint);

    // Act
    let snapshot = collector.collect(&opted_in(), false).await.unwrap();

    // Assert
    worker.join().unwrap();
    assert_eq!(snapshot.mode, SnapshotMode::Partial);
    assert_eq!(snapshot.packages.len(), 2);
    assert!(snapshot.release_lines.is_empty());
    assert_eq!(snapshot.warnings, [format!("Source unavailable: {SOURCE}")]);
    assert!(
        snapshot
            .sources
            .iter()
            .any(|source| { source.source == SOURCE && source.status == DataStatus::Missing })
    );
}

#[tokio::test]
async fn unverified_exact_owner_cannot_supply_a_stable_version() {
    // Arrange
    let mut responses = responses();
    responses[5].1 = responses[5].1.replace("eXample-Labs", "other-owner");
    let (endpoint, _, worker) = fixture(responses);
    let collector = local_collector(endpoint);

    // Act
    let snapshot = collector.collect(&opted_in(), false).await.unwrap();

    // Assert
    worker.join().unwrap();
    let lines = snapshot.repository_lines(REPOSITORY);

    assert_eq!(snapshot.mode, SnapshotMode::Partial);
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].version("Example.Caching"), None);
    assert_eq!(lines[1].version("Example.Caching"), None);
    assert_eq!(lines[1].versions.len(), 1);
    assert_eq!(
        lines[1].version("Example.Migrations.Provider"),
        Some("10.3.0")
    );
}

#[tokio::test]
async fn incomplete_pagination_discards_discovered_versions_but_keeps_exact_matches() {
    // Arrange
    let mut responses = responses();
    responses[6].1 = responses[6].1.replace("\"totalHits\":2", "\"totalHits\":3");
    responses.push((404, String::new()));
    let (endpoint, _, worker) = fixture(responses);
    let collector = local_collector(endpoint);

    // Act
    let snapshot = collector.collect(&opted_in(), false).await.unwrap();

    // Assert
    worker.join().unwrap();
    let lines = snapshot.repository_lines(REPOSITORY);

    assert_eq!(snapshot.mode, SnapshotMode::Partial);
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[1].versions.len(), 1);
    assert_eq!(lines[1].version("Example.Caching"), Some("10.10.0.4"));
}

#[tokio::test]
async fn verified_exact_versions_are_independent_of_missing_download_metrics() {
    // Arrange
    let mut replies = responses();
    replies[5].1 = json!({"data":[{
        "id":"Example.Caching", "owners":"Example-Labs", "version":"11.2.0"
    }]})
    .to_string();
    let (endpoint, _, worker) = fixture(replies);
    let collector = local_collector(endpoint);

    // Act
    let snapshot = collector.collect(&opted_in(), false).await.unwrap();

    // Assert
    worker.join().unwrap();
    let lines = snapshot.repository_lines(REPOSITORY);

    assert_eq!(snapshot.mode, SnapshotMode::Partial);
    assert_eq!(lines[0].version("Example.Caching"), Some("11.2.0"));
}

#[tokio::test]
async fn overlapping_queries_prefer_stable_releases_in_either_order() {
    // Arrange
    let mut config = opted_in();
    config.publications[0]
        .discovery_prefixes
        .push("Example.Caching".into());

    let mut replies = responses();
    replies[5].1 = json!({"data":[{
        "id":"Example.Caching", "owners":"Example-Labs", "version":"11.0.0-rc.1",
        "totalDownloads":42, "versions":[{"version":"10.0.0"}]
    }]})
    .to_string();
    replies[6].1 = json!({"totalHits":1, "data":[{
        "id":"Example.Caching", "owners":"Example-Labs", "version":"11.0.0",
        "totalDownloads":42, "versions":[{"version":"10.1.0-rc.1"}]
    }]})
    .to_string();

    let (endpoint, _, worker) = fixture(replies);
    let collector = local_collector(endpoint);

    // Act
    let snapshot = collector.collect(&config, false).await.unwrap();

    // Assert
    worker.join().unwrap();
    let lines = snapshot.repository_lines(REPOSITORY);
    assert_eq!(lines[0].version("Example.Caching"), Some("11.0.0"));
    assert_eq!(lines[1].version("Example.Caching"), Some("10.0.0"));
}

#[tokio::test]
async fn older_discovery_result_does_not_replace_a_newer_exact_stable_version() {
    // Arrange
    let mut config = opted_in();
    config.publications[0]
        .discovery_prefixes
        .push("Example.Caching".into());
    let mut replies = responses();
    replies[6].1 = json!({"totalHits":1, "data":[{
        "id":"Example.Caching", "owners":"Example-Labs", "version":"11.0.1",
        "totalDownloads":42, "versions":[{"version":"10.12.0"}]
    }]})
    .to_string();
    let (endpoint, _, worker) = fixture(replies);
    let collector = local_collector(endpoint);

    // Act
    let snapshot = collector.collect(&config, false).await.unwrap();

    // Assert
    worker.join().unwrap();
    let lines = snapshot.repository_lines(REPOSITORY);

    assert_eq!(snapshot.packages.len(), 1);
    assert_eq!(lines[0].version("Example.Caching"), Some("11.0.2"));
    assert_eq!(lines[1].version("Example.Caching"), Some("10.12.0"));
}

#[tokio::test]
async fn a_planned_only_family_can_report_targets_without_claiming_a_release() {
    // Arrange
    let mut config = opted_in();
    let group = &mut config.publications[0];
    group.packages.clear();
    group
        .family_info
        .as_mut()
        .unwrap()
        .planned
        .push(sourcefield_core::PlannedPackage {
            id: "Example.Migrations".into(),
            label: "Core".into(),
            summary: "Planned package".into(),
        });

    let mut replies = responses();
    replies.remove(5);
    replies[5].1 = json!({"totalHits":0, "data":[]}).to_string();
    let (endpoint, _, worker) = fixture(replies);
    let collector = local_collector(endpoint);

    // Act
    let snapshot = collector.collect(&config, false).await.unwrap();

    // Assert
    worker.join().unwrap();
    let lines = snapshot.repository_lines(REPOSITORY);

    assert_eq!(snapshot.mode, SnapshotMode::Live);
    assert!(snapshot.packages.is_empty());
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].frameworks, [10, 11]);
    assert!(lines.iter().all(|line| line.versions.is_empty()));
}

#[tokio::test]
async fn duplicate_repository_requests_reuse_the_complete_policy() {
    // Arrange
    let mut config = opted_in();
    config.publications.push(config.publications[0].clone());
    let (endpoint, requests, worker) = fixture(responses());
    let collector = local_collector(endpoint);

    // Act
    let snapshot = collector.collect(&config, false).await.unwrap();

    // Assert
    worker.join().unwrap();
    assert_eq!(snapshot.mode, SnapshotMode::Live);
    assert_eq!(snapshot.release_lines.len(), 1);
    assert_eq!(requests.lock().unwrap().len(), 7);
}

async fn assert_policy_skipped(config: Config) {
    // Arrange
    let mut replies = vec![(200, account())];
    replies.extend(searches());
    let (endpoint, requests, worker) = fixture(replies);
    let collector = fixture_collector(endpoint, Some("public-fixture".into()));

    // Act
    let snapshot = collector.collect(&config, false).await.unwrap();

    // Assert
    worker.join().unwrap();
    assert_eq!(snapshot.mode, SnapshotMode::Live);
    assert!(snapshot.release_lines.is_empty());
    assert!(
        requests
            .lock()
            .unwrap()
            .iter()
            .all(|request| !request.contains("/repos/"))
    );
}

#[tokio::test]
async fn disabled_release_policy_skips_contents_requests() {
    let mut config = opted_in();
    config.publications[0]
        .family_info
        .as_mut()
        .unwrap()
        .release_policy = false;

    assert_policy_skipped(config).await;
}

#[tokio::test]
async fn private_project_cannot_trigger_contents_requests() {
    let mut config = opted_in();
    config.projects[0].visibility = sourcefield_core::Visibility::PrivateAbstract;

    assert_policy_skipped(config).await;
}

#[tokio::test]
async fn malformed_repository_cannot_change_the_github_contents_route() {
    let mut config = opted_in();
    config.projects[0].repository = Some("example-labs/Demo?ref=other".into());

    assert_policy_skipped(config).await;
}

#[tokio::test]
async fn disabled_release_policy_does_not_decode_the_registry_version_history() {
    // Arrange
    let mut config = opted_in();
    config.publications[0].family_info = None;
    let mut replies = vec![(200, account())];
    replies.extend(searches());
    replies[2].1 = json!({"data":[{
        "id":"Example.Caching", "owners":"Example-Labs", "version":"11.2.0",
        "totalDownloads":30, "versions":"unrelated metadata"
    }]})
    .to_string();
    let (endpoint, _, worker) = fixture(replies);
    let collector = local_collector(endpoint);

    // Act
    let snapshot = collector.collect(&config, false).await.unwrap();

    // Assert
    worker.join().unwrap();
    assert_eq!(snapshot.mode, SnapshotMode::Live);
    assert_eq!(snapshot.packages.len(), 2);
    assert!(snapshot.release_lines.is_empty());
}

#[tokio::test]
async fn an_oversized_policy_stops_before_the_first_branch_request() {
    // Arrange
    let body = format!(
        "{}{}",
        policy(),
        " ".repeat(release_policy::MAX_DOCUMENT_BYTES)
    );
    let mut replies = vec![(200, account()), (200, body)];
    replies.extend(searches());
    let (endpoint, requests, worker) = fixture(replies);
    let collector = local_collector(endpoint);

    // Act
    let snapshot = collector.collect(&opted_in(), false).await.unwrap();

    // Assert
    worker.join().unwrap();
    assert_eq!(snapshot.mode, SnapshotMode::Partial);
    assert_eq!(snapshot.packages.len(), 2);
    assert_eq!(snapshot.warnings, [format!("Source unavailable: {SOURCE}")]);
    assert!(
        requests
            .lock()
            .unwrap()
            .iter()
            .all(|request| !request.contains("Directory.Build.props"))
    );
}
