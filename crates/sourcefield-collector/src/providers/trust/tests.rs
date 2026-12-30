//! All names, manifests and publisher reports are synthetic.

use super::*;
use reqwest::header::HeaderMap;
use serde_json::{Value, json};
use sourcefield_core::Distribution;

const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

fn response(value: Value) -> (u16, HeaderMap, Vec<u8>) {
    (200, HeaderMap::new(), value.to_string().into_bytes())
}

fn distribution() -> Distribution {
    serde_json::from_value(json!({
        "id":"public", "project":"ink", "provider":"npm",
        "family":"ink", "label":"Ink",
        "manifest":{
            "repository":"example/ink", "repository_id":45, "reference":"main",
            "workflow":".github/workflows/release.yml", "path":"releases/manifest.json",
            "allowed":["@sample/*","sample"]
        }
    }))
    .unwrap()
}

fn entry(name: &str) -> Value {
    json!({
        "name":name, "provider":"npm", "source":"npmjs", "group":"base", "status":"published",
        "channels":[{"selector":"latest","version":"1.0.0","evidence":"release"}]
    })
}

fn manifest() -> Value {
    json!({
        "schema_version":1,
        "project":"ink",
        "repository":"example/ink",
        "release":{"status":"complete","id":"v1.0.0","source_commit":COMMIT},
        "groups":[{"id":"base","label":"Foundation"}],
        "members":[entry("@sample/ink"),entry("sample"),entry("@sample-extra/ink")],
        "successions":[]
    })
}

fn parse(data: Value) -> Result<Inventory, Failure> {
    inventory::parse(
        &distribution(),
        &[],
        data.to_string().as_bytes(),
        COMMIT.into(),
        "a".repeat(64),
    )
}

fn imported_inventory(project: &str) -> Result<Inventory, Failure> {
    let mut binding = distribution();
    binding.domain = "example".into();
    binding.id = "example/public".into();
    binding.project = Some(project.into());

    inventory::parse(
        &binding,
        &[],
        manifest().to_string().as_bytes(),
        COMMIT.into(),
        "a".repeat(64),
    )
}

#[test]
fn imported_inventory_matches_the_publishers_local_project() {
    // Arrange
    let project = "example/ink";

    // Act
    let result = imported_inventory(project);

    // Assert
    assert!(result.is_ok());
}

#[test]
fn imported_inventory_rejects_another_organization_or_project() {
    // Arrange
    let projects = ["foreign/ink", "example/other", "example/foreign/ink"];

    // Act
    let results = projects.map(imported_inventory);

    // Assert
    assert!(
        results
            .into_iter()
            .all(|result| matches!(result, Err(Failure::Invalid)))
    );
}

#[tokio::test]
async fn npm_reads_only_the_requested_release_and_accepts_boolean_deprecation() {
    // Arrange
    let ctx = Transport::fixture(
        Provider::Npm,
        vec![
            response(json!({"latest":"1.0.0","next":"2.0.0-rc.3"})),
            response(json!({
                "name":"demo", "version":"1.0.0", "deprecated":false,
                "dist":{"integrity":"sha512-AA==","attestations":{"url":"https://ignored.invalid"}}
            })),
        ],
    );

    // Act
    let release = npm::observe(&ctx, "demo", "latest").await.unwrap();

    // Assert
    assert_eq!(
        ctx.requests(),
        [
            "https://registry.npmjs.org/-/package/demo/dist-tags",
            "https://registry.npmjs.org/demo/1.0.0"
        ]
    );
    assert!(!release.facts.deprecated && !release.verified);
    assert_eq!(release.facts.digest.as_deref(), Some("sha512-AA=="));
    assert_eq!(release.facts.evidence, ["registry-attestation-listed"]);
}

#[tokio::test]
async fn oversized_selected_metadata_still_obeys_the_response_limit() {
    // Arrange
    let mut large = br#"{"name":"demo","version":"1.0.0"}"#.to_vec();
    large.resize(crate::MAX_RESPONSE_BYTES + 1, b' ');
    let ctx = Transport::fixture(
        Provider::Npm,
        vec![
            response(json!({"latest":"1.0.0"})),
            (200, HeaderMap::new(), large),
        ],
    );

    // Act
    let result = npm::observe(&ctx, "demo", "latest").await;

    // Assert
    assert_eq!(ctx.requests().len(), 2);
    assert_eq!(result.unwrap_err(), Failure::Invalid);
}

#[tokio::test]
async fn scoped_query_preserves_order_and_deprecation() {
    // Arrange
    let ctx = Transport::fixture(
        Provider::Npm,
        vec![
            response(json!({"latest":"1.0.0", "next":"2.0.0-rc.3"})),
            response(json!({"name":"@sample/ink", "version":"1.0.0", "deprecated":"old"})),
            response(json!({"name":"@sample/ink", "version":"2.0.0-rc.3"})),
        ],
    );

    // Act
    let stable = npm::observe(&ctx, "@sample/ink", "latest").await.unwrap();
    let next = npm::observe(&ctx, "@sample/ink", "next").await.unwrap();

    // Assert
    assert_eq!(
        ctx.requests(),
        [
            "https://registry.npmjs.org/-/package/@sample%2fink/dist-tags",
            "https://registry.npmjs.org/@sample%2fink/1.0.0",
            "https://registry.npmjs.org/@sample%2fink/2.0.0-rc.3"
        ]
    );
    assert_eq!(stable.version, "1.0.0");
    assert_eq!(next.version, "2.0.0-rc.3");
    assert!(stable.facts.deprecated && !next.facts.deprecated && !stable.verified);
}

#[tokio::test]
async fn moving_tag_can_converge_without_fallback() {
    // Arrange
    let ctx = Transport::fixture(
        Provider::Npm,
        vec![
            response(json!({"latest":"2.0.0-rc.3", "next":"2.0.0-rc.3"})),
            response(json!({"name":"@sample/ink", "version":"2.0.0-rc.3"})),
        ],
    );

    // Act
    let latest = npm::observe(&ctx, "@sample/ink", "latest").await.unwrap();
    let next = npm::observe(&ctx, "@sample/ink", "next").await.unwrap();
    let absent = npm::observe(&ctx, "@sample/ink", "other").await;

    // Assert
    assert_eq!(ctx.requests().len(), 2);
    assert_eq!(latest.version, next.version);
    assert_eq!(absent.unwrap_err(), Failure::Missing);
}

#[tokio::test]
async fn inconsistent_or_private_version_never_satisfies_a_public_tag() {
    // Arrange
    let fixtures = [
        json!({"name":"other","version":"1.0.0"}),
        json!({"name":"demo","version":"2.0.0"}),
        json!({"name":"demo","version":"1.0.0","private":true}),
        json!({"name":"demo","version":"1.0.0","deprecated":1}),
    ];
    let mut failures = Vec::new();

    // Act
    for release in fixtures {
        let ctx = Transport::fixture(
            Provider::Npm,
            vec![response(json!({"latest":"1.0.0"})), response(release)],
        );

        failures.push(npm::observe(&ctx, "demo", "latest").await.unwrap_err());
    }

    // Assert
    assert_eq!(failures, vec![Failure::Invalid; 4]);
}

#[tokio::test]
async fn ambiguous_or_unsafe_tag_never_dispatches_a_version_request() {
    // Arrange
    let fixtures = [
        br#"{"latest":"1.0.0","latest":"2.0.0"}"#.as_slice(),
        br#"{"latest":"../other"}"#,
        br#"{"latest":"2%2Fother"}"#,
        br#"{"latest":"1.0.0"}{}"#,
    ];
    let mut results = Vec::new();

    // Act
    for bytes in fixtures {
        let ctx = Transport::fixture(Provider::Npm, vec![(200, HeaderMap::new(), bytes.to_vec())]);
        let error = npm::observe(&ctx, "demo", "latest").await.unwrap_err();

        results.push((error, ctx.requests().len()));
    }

    // Assert
    assert_eq!(results, vec![(Failure::Invalid, 1); 4]);
}

#[tokio::test]
async fn dangling_tag_cannot_fallback_to_a_different_version() {
    // Arrange
    let ctx = Transport::fixture(
        Provider::Npm,
        vec![
            response(json!({"latest":"1.0.0", "next":"2.0.0"})),
            (404, HeaderMap::new(), vec![]),
            response(json!({"name":"demo","dist-tags":{"latest":"1.0.0"}})),
        ],
    );

    // Act
    let error = npm::observe(&ctx, "demo", "latest").await.unwrap_err();

    // Assert
    assert_eq!(error, Failure::Invalid);
    assert_eq!(ctx.requests().len(), 3);
}

fn tombstone(name: &str) -> Value {
    json!({
        "_id":name,"name":name,
        "time":{"unpublished":{"time":"2026-05-30T12:59:55.794Z","versions":["1.0.0"]}}
    })
}

/// Observe the public package document after the scoped registry denies the tag route.
async fn denied_scoped_tags(document: (u16, HeaderMap, Vec<u8>)) -> (Failure, Vec<String>) {
    let ctx = Transport::fixture(
        Provider::Npm,
        vec![(401, HeaderMap::new(), vec![]), document],
    );

    let failure = npm::observe(&ctx, "@sample/ink", "latest")
        .await
        .unwrap_err();

    (failure, ctx.requests())
}

#[tokio::test]
async fn scoped_tag_denial_needs_a_missing_public_document_to_report_absence() {
    let missing = (404, HeaderMap::new(), vec![]);

    let (failure, requests) = denied_scoped_tags(missing).await;

    assert_eq!(failure, Failure::Missing);
    assert_eq!(
        requests,
        [
            "https://registry.npmjs.org/-/package/@sample%2fink/dist-tags",
            "https://registry.npmjs.org/@sample%2fink",
        ]
    );
}

#[tokio::test]
async fn scoped_tag_denial_allows_a_matching_dated_withdrawal() {
    let document = response(tombstone("@sample/ink"));

    let (failure, _) = denied_scoped_tags(document).await;

    assert_eq!(failure, Failure::Withdrawn);
}

#[tokio::test]
async fn scoped_tag_denial_cannot_be_overridden_by_a_public_release() {
    let live = response(json!({"name":"@sample/ink","dist-tags":{"latest":"1.0.0"}}));

    let (failure, requests) = denied_scoped_tags(live).await;

    assert_eq!(failure, Failure::Invalid);
    assert_eq!(requests.len(), 2);
}

#[tokio::test]
async fn scoped_tag_denial_rejects_another_packages_tombstone() {
    let other = response(tombstone("@sample/other"));

    let (failure, requests) = denied_scoped_tags(other).await;

    assert_eq!(failure, Failure::Invalid);
    assert_eq!(requests.len(), 2);
}

#[tokio::test]
async fn scoped_tag_denial_cannot_fall_back_on_inconclusive_diagnostics() {
    for status in [401, 403, 429] {
        let diagnostic = (status, HeaderMap::new(), vec![]);

        let (failure, requests) = denied_scoped_tags(diagnostic).await;

        assert_eq!(failure, Failure::Invalid, "HTTP {status}");
        assert_eq!(requests.len(), 2);
    }
}

#[tokio::test]
async fn scoped_forbidden_tags_do_not_trigger_a_public_lookup() {
    let ctx = Transport::fixture(Provider::Npm, vec![(403, HeaderMap::new(), vec![])]);

    let release = npm::observe(&ctx, "@sample/ink", "latest").await;

    assert_eq!(release.unwrap_err(), Failure::Invalid);
    assert_eq!(ctx.requests().len(), 1);
}

#[tokio::test]
async fn unscoped_tag_denial_does_not_trigger_a_public_lookup() {
    let ctx = Transport::fixture(Provider::Npm, vec![(401, HeaderMap::new(), vec![])]);

    let release = npm::observe(&ctx, "ink", "latest").await;

    assert_eq!(release.unwrap_err(), Failure::Invalid);
    assert_eq!(ctx.requests().len(), 1);
}

#[tokio::test]
async fn scoped_version_denial_never_reopens_tag_resolution() {
    let ctx = Transport::fixture(
        Provider::Npm,
        vec![
            response(json!({"latest":"1.0.0"})),
            (401, HeaderMap::new(), vec![]),
        ],
    );

    let release = npm::observe(&ctx, "@sample/ink", "latest").await;

    assert_eq!(release.unwrap_err(), Failure::Invalid);
    assert_eq!(ctx.requests().len(), 2);
}

#[tokio::test]
async fn withdrawn_package_requires_matching_package_metadata_after_missing_tags() {
    // Arrange
    let ctx = Transport::fixture(
        Provider::Npm,
        vec![
            (404, HeaderMap::new(), vec![]),
            response(tombstone("@sample/ink")),
        ],
    );

    // Act
    let result = npm::observe(&ctx, "@sample/ink", "latest").await;

    // Assert
    assert_eq!(result.unwrap_err(), Failure::Withdrawn);
    assert_eq!(
        ctx.requests(),
        [
            "https://registry.npmjs.org/-/package/@sample%2fink/dist-tags",
            "https://registry.npmjs.org/@sample%2fink",
        ]
    );
}

#[tokio::test]
async fn withdrawn_package_can_explain_a_disappearing_release() {
    // Arrange
    let ctx = Transport::fixture(
        Provider::Npm,
        vec![
            response(json!({"latest":"1.0.0"})),
            (404, HeaderMap::new(), vec![]),
            response(tombstone("demo")),
        ],
    );

    // Act
    let result = npm::observe(&ctx, "demo", "latest").await;

    // Assert
    assert_eq!(result.unwrap_err(), Failure::Withdrawn);
    assert_eq!(ctx.requests().len(), 3);
}

#[tokio::test]
async fn missing_package_is_not_confirmed_withdrawn() {
    // Arrange
    let ctx = Transport::fixture(Provider::Npm, vec![(404, HeaderMap::new(), vec![]); 2]);

    // Act
    let result = npm::observe(&ctx, "demo", "latest").await;

    // Assert
    assert_eq!(result.unwrap_err(), Failure::Missing);
    assert_eq!(ctx.requests().len(), 2);
}

#[tokio::test]
async fn failed_withdrawal_check_cannot_recover_the_missing_package() {
    // Arrange
    let ctx = Transport::fixture(
        Provider::Npm,
        vec![
            (404, HeaderMap::new(), vec![]),
            (429, HeaderMap::new(), vec![]),
        ],
    );

    // Act
    let result = npm::observe(&ctx, "demo", "latest").await;

    // Assert
    assert_eq!(result.unwrap_err(), Failure::Missing);
    assert_eq!(ctx.requests().len(), 2);
}

#[tokio::test]
async fn malformed_or_conflicting_tombstones_do_not_confirm_withdrawal() {
    // Arrange
    let mut cases = vec![tombstone("demo"); 6];
    cases[0]["name"] = json!("foreign");
    cases[1]["_id"] = json!("foreign");
    cases[2]["time"]["unpublished"]["time"] = json!("bad date");
    cases[3]["time"]["unpublished"] = json!(false);
    cases[4]["versions"] = json!({"1.0.0":{}});
    cases[5]["dist-tags"] = json!({"latest":"1.0.0"});
    let mut results = Vec::new();

    // Act
    for case in cases {
        let ctx = Transport::fixture(
            Provider::Npm,
            vec![(404, HeaderMap::new(), vec![]), response(case)],
        );

        results.push(npm::observe(&ctx, "demo", "latest").await.unwrap_err());
    }

    // Assert
    assert_eq!(results, vec![Failure::Invalid; 6]);
}

#[test]
fn authorized_scope_and_facade_exclude_similar_outsiders() {
    // Arrange
    let mut updated = manifest();
    updated["members"]
        .as_array_mut()
        .unwrap()
        .push(entry("@sample/new"));

    // Act
    let old = parse(manifest()).unwrap();
    let new = parse(updated).unwrap();

    // Assert
    assert_eq!(old.members.len(), 2);
    assert_eq!(
        new.members
            .iter()
            .map(|m| m.name.as_str())
            .collect::<Vec<_>>(),
        ["@sample/ink", "sample", "@sample/new"]
    );
}

#[test]
fn manifest_requires_unique_keys_and_ordered_distinct_selectors() {
    // Arrange
    let mut cases = vec![manifest(); 6];
    cases[0]["release"]["source_commit"] = json!("short");
    cases[1]["repository"] = json!("another/ink");
    cases[2]["members"][1] = entry("@sample/ink");
    cases[3]["members"][0]["channels"]
        .as_array_mut()
        .unwrap()
        .push(entry("@sample/ink")["channels"][0].clone());
    cases[4]["members"][0]["status"] = json!("withdrawn");
    cases[5]["unexpected"] = json!(0);
    let duplicate = manifest()
        .to_string()
        .replacen('{', "{\"schema_version\":1,", 1);

    // Act
    let rejected = cases
        .into_iter()
        .all(|case| matches!(parse(case), Err(Failure::Invalid)));
    let duplicate = inventory::parse(
        &distribution(),
        &[],
        duplicate.as_bytes(),
        COMMIT.into(),
        "b".repeat(64),
    );

    // Assert
    assert!(rejected && duplicate.is_err());
}

#[tokio::test]
async fn cannot_discover_without_independent_proof() {
    // Arrange
    let ctx = Transport::fixture(
        Provider::Npm,
        vec![
            response(json!({"latest":"1.0.0"})),
            response(json!({"name":"@sample/ink","version":"1.0.0"})),
        ],
    );
    let inventory = parse(manifest()).unwrap();

    // Act
    let result = fetch_discovered(&ctx, &inventory, &inventory.members[0], "latest").await;

    // Assert
    assert_eq!(result.unwrap_err(), Failure::Missing);
}

#[tokio::test]
async fn symlink_in_public_repository_stops_before_blob_read() {
    // Arrange
    let source = distribution().manifest.unwrap();
    let responses = [
        json!({"id":45,"full_name":"example/ink","visibility":"public","private":false}),
        json!({"sha":COMMIT,"commit":{"tree":{"sha":COMMIT}}}),
        json!({"sha":COMMIT,"truncated":false,
            "tree":[{"path":"releases","mode":"120000","sha":COMMIT}]}),
    ];
    let ctx = Transport::fixture(
        Provider::Npm,
        responses
            .iter()
            .map(|data| (200, HeaderMap::new(), data.to_string().into_bytes()))
            .collect(),
    );

    // Act
    let result = document(&ctx, &source).await;

    // Assert
    assert!(matches!(result, Err(Failure::Invalid)));
    assert_eq!(ctx.requests().len(), 3);
}

fn report() -> reports::Report {
    serde_json::from_value(json!({
        "schema_version":1, "provider":"vscode-marketplace",
        "source":"https://marketplace.visualstudio.com",
        "name":"sample.ink", "repository":"example/ink", "repository_id":45,
        "workflow":".github/workflows/release.yml", "source_commit":COMMIT,
        "refresh_id":"abcdefghijklmnop", "observed_at":"2026-04-01T00:00:00Z",
        "versions":[{"version":"1.2.3","target":"linux-x64","prerelease":false}]
    }))
    .unwrap()
}

#[test]
fn report_requires_matching_refresh_original_time_and_publisher() {
    // Arrange
    let approved = DistributionMember {
        name: "sample.ink".into(),
        ..Default::default()
    };
    let foreign = DistributionMember {
        name: "sample2.ink".into(),
        ..Default::default()
    };
    let source = distribution().manifest.unwrap();
    let data = report();
    let check =
        |member, id, date| data.check(Provider::VsCodeMarketplace, member, &source, id, date);
    let id = "abcdefghijklmnop";
    let now = "2026-04-01T00:03:00Z";

    // Act
    let fresh = check(&approved, id, now);
    let stale = check(&approved, id, "2026-04-02T12:00:00Z");
    let replayed = check(&approved, "abcdefghijklmnox", now);
    let other = check(&foreign, id, now);

    // Assert
    assert_eq!(fresh, Ok(()));
    assert_eq!(stale, Err(Failure::Unavailable));
    assert_eq!(replayed, Err(Failure::Unavailable));
    assert_eq!(other, Err(Failure::Invalid));
}

#[test]
fn report_selection_never_substitutes_a_platform_or_version() {
    // Arrange
    let data = report();

    // Act
    let listed = data.select("latest", Some("linux-x64")).unwrap();
    let other = data.select("latest", Some("win32-x64"));
    let absent = data.select("2.0.0", None);

    // Assert
    assert_eq!(listed.version, "1.2.3");
    assert_eq!(listed.observed_at.as_deref(), Some("2026-04-01T00:00:00Z"));
    assert_eq!(other.unwrap_err(), Failure::Missing);
    assert_eq!(absent.unwrap_err(), Failure::Missing);
}

#[test]
fn installer_references_preserve_architectures_and_exact_identity() {
    // Arrange
    let yaml = format!(
        concat!(
            "PackageIdentifier: Sample.Ink\nPackageVersion: 1.0\nInstallers:\n",
            "  - Architecture: x64\n    InstallerSha256: {}\n",
            "  - Architecture: arm64\n    InstallerSha256: {}\nManifestType: installer\n"
        ),
        "1".repeat(64),
        "a".repeat(64)
    );

    // Act
    let installers = reports::parse_installers(yaml.as_bytes(), "Sample.Ink", "1.0").unwrap();
    let foreign = reports::parse_installers(yaml.as_bytes(), "Sample.Ink2", "1.0");

    // Assert
    assert_eq!(installers.len(), 2);
    assert!(installers[0].starts_with("arm64:"));
    assert_eq!(foreign.unwrap_err(), Failure::Invalid);
}

/// A public proof probe deliberately separated from deterministic fixture tests.
#[tokio::test]
#[ignore = "requires an authorized public package, verifier installation and outbound network"]
async fn public_npm_provenance() {
    use crate::providers::transport::Run;
    use std::{env, sync::Arc};
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};

    // Arrange
    let name = env::var("PROBE_PACKAGE").unwrap();
    let version = env::var("PROBE_VERSION").unwrap();
    let expected = env::var("PROBE_COMMIT").unwrap();
    let repository = env::var("PROBE_REPOSITORY").unwrap();
    let mut source = distribution().manifest.unwrap();
    source.repository = repository;
    source.repository_id = env::var("PROBE_REPOSITORY_ID").unwrap().parse().unwrap();
    source.workflow = env::var("PROBE_WORKFLOW").unwrap();
    source.allowed = vec![name.clone()];
    let mut binding = distribution();
    binding.manifest = Some(source.clone());
    let mut data = manifest();
    data["repository"] = json!(source.repository);
    data["release"]["source_commit"] = json!(expected);
    data["members"] = json!([entry(&name)]);
    data["members"][0]["channels"][0]["version"] = json!(version);
    let bytes = data.to_string();
    let load = |d: &Distribution| {
        inventory::parse(d, &[], bytes.as_bytes(), COMMIT.into(), "c".repeat(64)).unwrap()
    };
    let approved = load(&binding);
    source.repository_id += 1;
    binding.manifest = Some(source);
    let wrong = load(&binding);
    let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    let ctx = Transport::new(
        Arc::new(Run::new(now, None).unwrap()),
        Provider::Npm,
        "qualification".into(),
    );

    // Act
    let checked = fetch_discovered(&ctx, &approved, &approved.members[0], "latest")
        .await
        .unwrap();
    let rejected = fetch_discovered(&ctx, &wrong, &wrong.members[0], "latest").await;

    // Assert
    assert!(checked.verified);
    assert!(
        checked
            .facts
            .evidence
            .contains(&"group-label:Foundation".into())
    );
    assert_eq!(checked.version, version);
    assert!(
        checked
            .facts
            .evidence
            .contains(&format!("build:{expected}"))
    );
    assert_eq!(rejected.unwrap_err(), Failure::Invalid);
}

#[test]
fn older_verifier_cannot_admit_a_signed_report() {
    // Arrange
    let versions = [
        "gh version 2.101.0",
        "gh version 2.102.0 (date)",
        "unrecognized",
    ];

    // Act
    let supported = versions.map(proof::supports_attestations);

    // Assert
    assert_eq!(supported, [false, true, false]);
}

#[tokio::test]
async fn catalog_visibility_is_independent_of_installer_presence() {
    // Arrange
    let data: reports::Report = serde_json::from_value(json!({
        "schema_version":1, "provider":"winget", "source":"https://cdn.winget.microsoft.com/cache",
        "name":"Sample.Ink", "repository":"example/ink", "repository_id":45,
        "workflow":".github/workflows/release.yml", "source_commit":COMMIT,
        "refresh_id":"abcdefghijklmnop", "observed_at":"2026-04-01T00:00:00Z",
        "versions":[{"version":"1.0","target":"","prerelease":false}]
    }))
    .unwrap();
    let member = DistributionMember {
        name: "Sample.Ink".into(),
        ..Default::default()
    };
    let yaml = |version| {
        format!(
            concat!(
                "PackageIdentifier: Sample.Ink\nPackageVersion: {}\nInstallers:\n",
                "- Architecture: x64\n  InstallerSha256: {}\nManifestType: installer\n"
            ),
            version,
            "1".repeat(64)
        )
        .into_bytes()
    };
    let responses = vec![
        (
            200,
            HeaderMap::new(),
            json!({"sha":COMMIT}).to_string().into_bytes(),
        ),
        (200, HeaderMap::new(), yaml("2.0")),
        (200, HeaderMap::new(), yaml("1.0")),
    ];
    let ctx = Transport::fixture(Provider::WinGet, responses);

    // Act
    let pending = reports::project(&ctx, &data, &member, "2.0", COMMIT.into(), "a".repeat(64))
        .await
        .unwrap();
    let listed = reports::project(&ctx, &data, &member, "1.0", COMMIT.into(), "a".repeat(64))
        .await
        .unwrap();

    // Assert
    assert!(pending.version.is_empty());
    assert!(pending.facts.evidence.contains(&"listing:absent".into()));
    assert!(
        pending
            .facts
            .evidence
            .contains(&"winget:manifest-only".into())
    );
    assert_eq!(listed.version, "1.0");
    assert_eq!(listed.facts.revision.as_deref(), Some(COMMIT));
    assert_eq!(listed.facts.artifacts.len(), 1);
    assert!(!listed.verified);
}

#[test]
fn discovery_rejects_build_skew_except_for_exact_verified_carries() {
    // Arrange
    let d = distribution();
    let old = "a".repeat(40);
    let observed = serde_json::from_value(json!({
        "distribution": d.id, "name":"@sample/ink", "selector":"latest", "version":"1.0.0",
        "status":"live", "observed_at":"2026-04-01T00:00:00Z", "verified":true,
        "authority": sourcefield_core::distribution_authority(&d),
        "facts":{"digest":"sha512-old", "evidence":[format!("build:{old}")]}
    }))
    .unwrap();
    let current = parse(manifest()).unwrap();
    let retained = inventory::parse(
        &d,
        &[observed],
        manifest().to_string().as_bytes(),
        COMMIT.into(),
        "a".repeat(64),
    )
    .unwrap();

    // Act
    let authorized = current.carried("@sample/ink", "1.0.0", "sha512-old", COMMIT);
    let skew = current.carried("@sample/ink", "1.0.0", "sha512-old", &old);
    let carry = retained.carried("@sample/ink", "1.0.0", "sha512-old", &old);
    let foreign = retained.carried("sample", "1.0.0", "sha512-old", &old);
    let changed = retained.carried("@sample/ink", "1.0.0", "sha512-other", &old);

    // Assert
    assert_eq!(authorized, Ok(false));
    assert_eq!(skew, Err(Failure::Invalid));
    assert_eq!(carry, Ok(true));
    assert_eq!(foreign, Err(Failure::Invalid));
    assert_eq!(changed, Err(Failure::Invalid));
}

#[test]
fn github_verifier_receives_only_scoped_credentials() {
    // Arrange
    let token = std::ffi::OsStr::new("test-only");
    let directory = std::path::Path::new("/isolated");

    // Act
    let command = proof::github(token, directory);
    let vars = command
        .get_envs()
        .collect::<std::collections::BTreeMap<_, _>>();

    // Assert
    assert_eq!(
        vars.get(std::ffi::OsStr::new("GH_TOKEN")),
        Some(&Some(token))
    );
    assert!(vars.keys().all(|key| matches!(
        key.to_str().unwrap(),
        "GH_TOKEN"
            | "GH_CONFIG_DIR"
            | "HOME"
            | "GH_PROMPT_DISABLED"
            | "GH_NO_UPDATE_NOTIFIER"
            | "PATH"
            | "SystemRoot"
    )));
    assert_eq!(command.get_current_dir(), Some(directory));
    assert!(!command.get_args().any(|arg| arg == token));
}

#[tokio::test]
async fn missing_report_is_distinct_from_an_authenticated_negative_listing() {
    // Arrange
    let ctx = Transport::fixture(Provider::VsCodeMarketplace, vec![]);
    let member = DistributionMember {
        name: "sample.ink".into(),
        ..Default::default()
    };
    let data = report();

    // Act
    let absent = reports::project(&ctx, &data, &member, "9.0.0", COMMIT.into(), "b".repeat(64))
        .await
        .unwrap();
    let no_report = reports::fetch(&ctx, Provider::VsCodeMarketplace, &member, "9.0.0").await;

    // Assert
    assert_eq!(no_report.unwrap_err(), Failure::Invalid);
    assert!(ctx.requests().is_empty());
    assert!(absent.version.is_empty() && absent.facts.evidence.contains(&"listing:absent".into()));
    assert_eq!(absent.observed_at.as_deref(), Some("2026-04-01T00:00:00Z"));
}
