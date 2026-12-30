//! Deterministic work counters, cancellation and hostile response probes.

mod disconnects;
mod policy;
mod ranges;

use super::*;
use std::task::{Context, Waker};

const URL: &str = "https://registry.npmjs.org/kit";

fn tagged(tag: &'static str) -> HeaderMap {
    let mut fields = HeaderMap::new();
    fields.insert(ETAG, HeaderValue::from_static(tag));
    fields
}

#[tokio::test]
async fn only_admitted_matching_representations_can_answer_a_304() {
    // Arrange
    let mut first = Transport::fixture(
        Provider::Npm,
        vec![(200, tagged("\"release-1\""), b"{}".to_vec())],
    );
    first.authority = "revalidation-positive".into();
    let mut second =
        Transport::fixture(Provider::Npm, vec![(304, tagged("\"release-1\""), vec![])]);
    second.authority.clone_from(&first.authority);

    // Act
    let before = first.json(URL).await.unwrap();
    first.finish(true);
    let after = second.json(URL).await.unwrap();

    // Assert
    let fixture = second.run.fixture.as_ref().unwrap().lock().unwrap();
    assert_eq!(fixture.validators.len(), 1);
    assert_eq!(fixture.validators[0].as_ref().unwrap(), "\"release-1\"");
    assert_eq!(before, after);
    assert!(second.revalidated());
}

#[tokio::test]
async fn mismatched_304_can_only_trigger_one_unconditional_attempt() {
    // Arrange
    let ctx = Transport::fixture(
        Provider::Npm,
        vec![
            (304, tagged("\"unknown\""), vec![]),
            (304, tagged("\"unknown\""), vec![]),
            (200, HeaderMap::new(), b"{}".to_vec()),
        ],
    );

    // Act
    let result = ctx.json(URL).await;

    // Assert
    assert_eq!(result, Err(Failure::Invalid));
    assert_eq!(ctx.requests().len(), 2);
    assert!(!ctx.revalidated());
}

#[tokio::test]
async fn changed_scope_and_failed_admission_never_send_old_etags() {
    // Arrange
    let mut invalid = Transport::fixture(
        Provider::Npm,
        vec![(200, tagged("\"old\""), b"{}".to_vec())],
    );
    invalid.authority = "invalidated-scope".into();
    let mut other = Transport::fixture(Provider::Npm, vec![(404, HeaderMap::new(), vec![])]);
    other.authority.clone_from(&invalid.authority);

    // Act
    invalid.json(URL).await.unwrap();
    invalid.finish(false);
    let result = other.json(URL).await;

    // Assert
    let state = other.run.fixture.as_ref().unwrap().lock().unwrap();
    assert_eq!(state.validators, vec![None]);
    assert_eq!(result, Err(Failure::Missing));
}

#[tokio::test]
async fn credentials_and_redirect_origins_fail_before_any_followup() {
    // Arrange
    let ctx = Transport::fixture(Provider::Npm, vec![(302, HeaderMap::new(), vec![])]);
    let mut fields = HeaderMap::new();
    fields.insert(AUTHORIZATION, HeaderValue::from_static("Bearer fixture"));

    // Act
    let wrong = ctx.json("https://registry.npmjs.org.invalid/kit").await;
    let secret = ctx.get_with(URL, fields).await;
    let refused = ctx.json(URL).await;

    // Assert
    assert_eq!(wrong, Err(Failure::Invalid));
    assert!(matches!(secret, Err(Failure::Invalid)));
    assert_eq!(refused, Err(Failure::Invalid));
    assert_eq!(ctx.requests(), [URL]);
}

#[tokio::test]
async fn retries_share_the_run_counter_and_never_exceed_three_attempts() {
    // Arrange
    let mut headers = HeaderMap::new();
    headers.insert("retry-after", HeaderValue::from_static("0"));
    let ctx = Transport::fixture(Provider::Npm, vec![(503, headers, vec![]); 4]);

    // Act
    let result = ctx.json(URL).await;

    // Assert
    assert_eq!(result, Err(Failure::Unavailable));
    assert_eq!(ctx.requests().len(), 3);
    assert_eq!(ctx.run.budget.attempts.load(Ordering::Relaxed), 3);
}

#[tokio::test]
async fn exact_attempt_and_manifest_limits_do_not_wrap() {
    // Arrange
    let ctx = Transport::fixture(Provider::Npm, vec![]);
    let budget = &ctx.run.budget;

    // Act
    let attempts = (0..4096).all(|_| budget.charge().is_ok());
    let manifests = (0..32).all(|_| ctx.reserve_manifest(256 * 1024).is_ok());
    let extra = ctx.json(URL).await;

    // Assert
    assert!(attempts && manifests);
    assert_eq!(ctx.reserve_manifest(0), Err(Failure::Invalid));
    assert_eq!(extra, Err(Failure::Invalid));
    assert!(ctx.requests().is_empty());
    assert_eq!(budget.attempts.load(Ordering::Relaxed), MAX_ATTEMPTS + 1);
}

#[tokio::test]
async fn eight_stalled_reads_release_all_host_and_global_slots_on_cancellation() {
    // Arrange
    let ctx = Transport::fixture(Provider::Npm, vec![(0, HeaderMap::new(), vec![]); 12]);
    let mut pending = Vec::new();
    let mut task = Context::from_waker(Waker::noop());

    // Act
    for host in [
        "registry.npmjs.org",
        "api.github.com",
        "raw.githubusercontent.com",
    ] {
        for index in 0..5 {
            let client = &ctx;
            let mut work =
                Box::pin(async move { client.get(&format!("https://{host}/{index}")).await });

            assert!(work.as_mut().poll(&mut task).is_pending());
            pending.push(work);
        }
    }

    let counts = ctx.requests();
    drop(pending);

    // Assert
    assert_eq!(counts.len(), 8);
    assert_eq!(
        counts
            .iter()
            .filter(|url| url.contains("registry.npmjs.org"))
            .count(),
        4
    );
    assert_eq!(
        counts
            .iter()
            .filter(|url| url.contains("api.github.com"))
            .count(),
        4
    );
    assert_eq!(ctx.run.requests.available_permits(), 8);
    assert!(
        ctx.run
            .hosts
            .lock()
            .unwrap()
            .values()
            .all(|gate| gate.available_permits() == 4)
    );
}

#[tokio::test]
async fn bodies_remain_charged_until_the_final_decoder_releases_them() {
    // Arrange
    let mut fields = HeaderMap::new();
    fields.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    let ctx = Transport::fixture(
        Provider::Npm,
        vec![
            (200, fields.clone(), vec![0; MAX_RESPONSE_BYTES]),
            (200, fields, vec![0; MAX_RESPONSE_BYTES + 1]),
        ],
    );

    // Act
    let body = ctx.get(URL).await.unwrap();
    let active = ctx.run.buffers.available_permits();
    let decoders = ctx.run.decodes.available_permits();
    let excess = ctx.get(URL).await;
    drop(body);

    // Assert
    assert_eq!(active, 2 * MAX_RESPONSE_BYTES);
    assert_eq!(decoders, 3);
    assert!(matches!(excess, Err(Failure::Invalid)));
    assert_eq!(ctx.run.buffers.available_permits(), 3 * MAX_RESPONSE_BYTES);
    assert_eq!(ctx.run.decodes.available_permits(), 4);
    assert!(ctx.fallback_until().is_some());
}

#[tokio::test]
async fn representation_mismatch_skips_the_validator_and_recovers_unconditionally() {
    // Arrange
    let mut original = Transport::fixture(
        Provider::Npm,
        vec![(200, tagged("\"original\""), b"{}".to_vec())],
    );
    original.authority = "vary-accept".into();
    let mut later = Transport::fixture(
        Provider::Npm,
        vec![
            (304, tagged("\"original\""), vec![]),
            (200, tagged("\"replacement\""), b"[]".to_vec()),
        ],
    );
    later.authority.clone_from(&original.authority);
    let mut fields = HeaderMap::new();
    fields.insert(ACCEPT, HeaderValue::from_static("application/json"));

    // Act
    original.json(URL).await.unwrap();
    original.finish(true);
    let after = later.get_with(URL, fields).await.unwrap();

    // Assert
    let state = later.run.fixture.as_ref().unwrap().lock().unwrap();
    assert_eq!(state.validators, vec![None, None]);
    assert_eq!(&*after, b"[]");
    assert!(!later.revalidated());
}

#[tokio::test]
async fn legacy_and_provider_work_share_one_exhaustible_run_counter() {
    // Arrange
    let budget = Budget::new();
    budget.attempts.store(MAX_ATTEMPTS - 1, Ordering::Relaxed);

    // Act
    let (legacy, status, calls) = BUDGET
        .scope(budget, async {
            let ctx = Transport::fixture(Provider::Npm, vec![]);
            let legacy = charge_legacy_attempt();
            let status = ctx.json(URL).await;
            (legacy, status, ctx.requests().len())
        })
        .await;

    // Assert
    assert!(legacy.is_ok());
    assert_eq!(status, Err(Failure::Invalid));
    assert_eq!(calls, 0);
}

#[tokio::test]
async fn unsupported_encoding_is_never_an_empty_success() {
    // Arrange
    let mut fields = HeaderMap::new();
    fields.insert(CONTENT_ENCODING, HeaderValue::from_static("gzip"));
    let ctx = Transport::fixture(Provider::Npm, vec![(200, fields, vec![0; 20])]);

    // Act
    let result = ctx.get(URL).await;

    // Assert
    assert!(matches!(result, Err(Failure::Invalid)));
    assert_eq!(ctx.run.buffers.available_permits(), 3 * MAX_RESPONSE_BYTES);
}

#[tokio::test]
async fn chunked_limit_is_checked_without_trusting_a_declared_length() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };

    // Arrange
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let mut socket = crate::tests::accept_fixture(&listener).unwrap();
        let _ = socket.read(&mut [0; 4096]).unwrap();
        socket
            .write_all(
                b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
            )
            .unwrap();

        for _ in 0..128 {
            socket.write_all(b"10000\r\n").unwrap();
            socket.write_all(&[0; 65536]).unwrap();
            socket.write_all(b"\r\n").unwrap();
        }

        socket.write_all(b"1\r\nx\r\n0\r\n\r\n").unwrap();
    });
    let ctx = Transport::fixture(Provider::Npm, vec![]);
    let response = ctx.run.client.get(endpoint).send().await.unwrap();
    let length = response.content_length();

    // Act
    let result = ctx
        .decode(Reply::Http(response), false, EvidenceScope::Standard)
        .await;

    // Assert
    server.join().unwrap();
    assert_eq!(length, None);
    assert!(matches!(result, Err(Failure::Invalid)));
    assert_eq!(ctx.run.buffers.available_permits(), 3 * MAX_RESPONSE_BYTES);
}

#[tokio::test]
async fn global_cap_is_fatal_even_if_a_legacy_adapter_handles_the_error() {
    // Arrange
    let mut dispatched = 0;

    // Act
    let result = within_acquisition_budget(async {
        for _ in 0..=MAX_ATTEMPTS {
            if charge_legacy_attempt().is_ok() {
                dispatched += 1;
            }
        }
    })
    .await;

    // Assert
    assert_eq!(dispatched, MAX_ATTEMPTS);
    assert!(result.is_err());
}

#[tokio::test]
async fn github_throttle_recognizes_secondary_limits_with_remaining_quota() {
    // Arrange
    let mut fields = HeaderMap::new();
    fields.insert("x-ratelimit-remaining", HeaderValue::from_static("54"));
    fields.insert("retry-after", HeaderValue::from_static("120"));
    let ctx = Transport::fixture(Provider::GitHubReleases, vec![(403, fields, vec![])]);

    // Act
    let result = ctx.json("https://api.github.com/repos/example/ink").await;

    // Assert
    assert_eq!(result, Err(Failure::Unavailable));
    assert_eq!(ctx.requests().len(), 1);
}

#[tokio::test]
async fn http_freshness_does_not_expire_normalized_public_evidence() {
    // Arrange
    let mut fields = HeaderMap::new();
    fields.insert(
        CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=60"),
    );
    fields.insert("age", HeaderValue::from_static("120"));
    let ctx = Transport::fixture(Provider::Npm, vec![(200, fields, b"{}".to_vec())]);

    // Act
    let result = ctx.json(URL).await;

    // Assert
    assert!(result.is_ok());
    assert_eq!(ctx.fallback_until(), None);
}

#[test]
fn http_freshness_never_overrides_revalidation_or_storage_restrictions() {
    // Arrange
    let controls = [
        "max-age=300, no-store",
        "max-age=300, private",
        "public, must-revalidate, max-age=300",
        "no-cache",
        "No-Cache=\"header\"",
        "private=\"field\"",
    ];

    // Act
    let limits = controls.map(|value| {
        let mut fields = HeaderMap::new();
        fields.insert(CACHE_CONTROL, HeaderValue::from_static(value));
        EvidenceScope::Standard.expiry(&fields)
    });

    // Assert
    let now = OffsetDateTime::now_utc();
    assert!(
        limits
            .into_iter()
            .all(|bound| bound.is_some_and(|date| date <= now))
    );
}

const GITHUB: &str = "https://api.github.com/repos/example/ink";

fn authenticated(provider: Provider, responses: Vec<(u16, HeaderMap, Vec<u8>)>) -> Transport {
    Transport::fixture_with_token(provider, responses, Some("public-read-fixture"))
}

#[tokio::test]
async fn provider_authentication_is_scoped_to_the_github_api() {
    // Arrange
    let ctx = authenticated(
        Provider::Npm,
        vec![(200, HeaderMap::new(), b"{}".to_vec()); 3],
    );

    // Act
    ctx.json(GITHUB).await.unwrap();
    ctx.json("https://raw.githubusercontent.com/example/ink/main/file")
        .await
        .unwrap();
    ctx.json(URL).await.unwrap();

    // Assert
    let state = ctx.run.fixture.as_ref().unwrap().lock().unwrap();
    assert_eq!(state.authenticated, [true, false, false]);
}

#[tokio::test]
async fn provider_authentication_never_reuses_anonymous_validators() {
    // Arrange
    let mut initial = Transport::fixture(
        Provider::Npm,
        vec![(200, tagged("\"anonymous\""), b"{}".to_vec())],
    );
    initial.authority = "anonymous-validation".into();
    let mut ctx = authenticated(Provider::Npm, vec![(200, HeaderMap::new(), b"{}".to_vec())]);
    ctx.authority.clone_from(&initial.authority);
    initial.json(GITHUB).await.unwrap();
    initial.finish(true);

    // Act
    ctx.json(GITHUB).await.unwrap();

    // Assert
    let state = ctx.run.fixture.as_ref().unwrap().lock().unwrap();
    assert_eq!(state.validators, [None]);
}

#[tokio::test]
async fn provider_authentication_rejects_redirects_without_a_second_request() {
    // Arrange
    let mut fields = HeaderMap::new();
    fields.insert(
        "location",
        HeaderValue::from_static("https://example.invalid/"),
    );
    let ctx = authenticated(Provider::GitHubReleases, vec![(302, fields, vec![])]);

    // Act
    let result = ctx.json(GITHUB).await;

    // Assert
    assert_eq!(result, Err(Failure::Invalid));
    assert_eq!(ctx.requests(), [GITHUB]);
}

#[tokio::test]
async fn provider_authentication_rejects_private_inventories_before_tree_access() {
    // Arrange
    let repository =
        br#"{"id":42,"private":true,"visibility":"private","full_name":"example/ink"}"#;
    let ctx = authenticated(
        Provider::Npm,
        vec![(200, HeaderMap::new(), repository.to_vec())],
    );
    let source = serde_json::from_value(serde_json::json!({
        "id":"public", "project":"ink", "provider":"npm",
        "family":"ink", "label":"Ink",
        "manifest":{
            "repository":"example/ink", "repository_id":42, "reference":"main",
            "workflow":".github/workflows/release.yml", "path":"releases/manifest.json",
            "allowed":["@sample/*","sample"]
        }
    }))
    .unwrap();

    // Act
    let result = crate::providers::trust::discover(&ctx, &source, &[]).await;

    // Assert
    assert!(matches!(result, Err(Failure::Invalid)));
    assert_eq!(ctx.requests(), [GITHUB]);
}

#[tokio::test]
async fn authenticated_catalog_rejects_a_transfer_before_reading_the_public_file() {
    // Arrange
    let repository = |id| {
        serde_json::json!({
            "id": id, "private": false, "visibility": "public", "full_name": "ocaml/opam-repository"
        })
    };
    let records = [
        repository(10),
        serde_json::json!({"sha":"a".repeat(40)}),
        serde_json::json!([{"name":"kit.1.0", "type":"dir", "path":"packages/kit/kit.1.0"}]),
        repository(11),
    ];
    let responses = records
        .into_iter()
        .map(|record| (200, HeaderMap::new(), record.to_string().into_bytes()))
        .collect();
    let ctx = authenticated(Provider::Opam, responses);
    let member = sourcefield_core::DistributionMember {
        name: "kit".into(),
        ..Default::default()
    };

    // Act
    let result = crate::providers::fetch(
        &ctx,
        Provider::Opam,
        &member,
        "latest",
        &mut Default::default(),
    )
    .await;

    // Assert
    assert_eq!(result.unwrap_err(), Failure::Invalid);
    assert_eq!(ctx.requests().len(), 4);
    assert_eq!(ctx.requests()[0], ctx.requests()[3]);
}

#[tokio::test]
async fn provider_authentication_rejects_invalid_headers_only_for_the_github_origin() {
    // Arrange
    let ctx = Transport::fixture_with_token(
        Provider::Npm,
        vec![(200, HeaderMap::new(), b"{}".to_vec())],
        Some("invalid\nheader"),
    );

    // Act
    let refused = ctx.json(GITHUB).await;
    let public = ctx.json(URL).await;

    // Assert
    assert_eq!(refused, Err(Failure::Invalid));
    assert!(public.is_ok());
    assert_eq!(ctx.requests(), [URL]);
}

#[tokio::test]
async fn provider_authentication_never_enters_a_shared_validator() {
    // Arrange
    let mut ctx = authenticated(
        Provider::Npm,
        vec![(200, tagged("\"private\""), b"{}".to_vec())],
    );
    ctx.authority = "authorized-validation".into();
    let mut anonymous =
        Transport::fixture(Provider::Npm, vec![(200, HeaderMap::new(), b"{}".to_vec())]);
    anonymous.authority.clone_from(&ctx.authority);
    ctx.json(GITHUB).await.unwrap();
    ctx.finish(true);

    // Act
    anonymous.json(GITHUB).await.unwrap();

    // Assert
    let state = anonymous.run.fixture.as_ref().unwrap().lock().unwrap();
    assert_eq!(state.authenticated, [false]);
    assert_eq!(state.validators, [None]);
}

#[tokio::test]
async fn http_freshness_requires_a_new_read_when_reuse_is_restricted() {
    // Arrange
    let mut fields = tagged("\"old\"");
    fields.insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    let ctx = Transport::fixture(
        Provider::Npm,
        vec![
            (200, fields, b"1".to_vec()),
            (200, HeaderMap::new(), b"2".to_vec()),
        ],
    );
    ctx.json(URL).await.unwrap();

    // Act
    let latest = ctx.json(URL).await.unwrap();

    // Assert
    assert_eq!(latest, 2);
    assert_eq!(ctx.requests().len(), 2);
    assert!(ctx.fallback_until().is_some());
}

#[tokio::test]
async fn github_throttle_rejects_malformed_secondary_limit_evidence() {
    // Arrange
    let mut fields = HeaderMap::new();
    fields.insert("retry-after", HeaderValue::from_static("invalid"));
    let ctx = Transport::fixture(Provider::GitHubReleases, vec![(403, fields, vec![])]);

    // Act
    let result = ctx.json(GITHUB).await;

    // Assert
    assert_eq!(result, Err(Failure::Invalid));
    assert_eq!(ctx.requests().len(), 1);
}

async fn inventory_outage(control: &'static str) -> crate::providers::Job {
    use crate::providers::{Roster, Selection};
    use serde_json::json;

    let source = serde_json::from_value(json!({
        "id":"public", "project":"ink", "provider":"npm",
        "family":"ink", "label":"Ink",
        "members":[{"name":"sample","selectors":["next"]}],
        "manifest":{
            "repository":"example/ink", "repository_id":42, "reference":"main",
            "workflow":".github/workflows/release.yml", "path":"manifest.json",
            "allowed":["sample"]
        }
    }))
    .unwrap();

    let records = [
        json!({"id":42,"private":false,"visibility":"public","full_name":"example/ink"}),
        json!({"sha":"a".repeat(40),"commit":{"tree":{"sha":"b".repeat(40)}}}),
        json!({"sha":"b".repeat(40),"truncated":false,"tree":[
            {"mode":"100644","path":"manifest.json","sha":"c".repeat(40)}
        ]}),
    ];

    let manifest = json!({
        "schema_version":1,"project":"ink","repository":"example/ink",
        "release":{"id":"r1","status":"complete","source_commit":"a".repeat(40)},
        "groups":[{"id":"kit","label":"Kit"}],"successions":[],
        "members":[{"name":"sample","provider":"npm","source":"npmjs","status":"published",
            "group":"kit","channels":[{"selector":"latest","version":"1.0.0","evidence":"proof"}]
        }]
    });

    let mut headers = HeaderMap::new();
    headers.insert(CACHE_CONTROL, HeaderValue::from_static(control));
    let mut responses = records
        .into_iter()
        .map(|record| (200, HeaderMap::new(), record.to_string().into_bytes()))
        .collect::<Vec<_>>();

    responses.push((200, headers, manifest.to_string().into_bytes()));
    responses.extend((0..2).map(|_| (429, HeaderMap::new(), vec![])));
    let ctx = Transport::fixture(Provider::Npm, responses);
    let roster = Roster::resolve(&ctx.run, &source, &Default::default()).await;
    let mut job = roster.job(ctx.test_run(), &roster.members[0]);
    let revision = job.inventory.as_ref().unwrap().revision.clone();

    for selector in ["next", "latest"] {
        let mut previous = Selection::new("1.0.0");
        previous.verified = selector == "latest";
        previous.facts.revision = previous.verified.then(|| revision.clone());
        job.prior.push(job.resolve(
            selector,
            Ok(previous),
            false,
            OffsetDateTime::now_utc(),
            None,
        ));
    }

    job
}

#[tokio::test]
async fn inventory_reuse_restriction_excludes_only_discovered_channels_during_an_outage() {
    // Arrange
    let job = inventory_outage("no-store").await;

    // Act
    let rows = job.execute(false).await;

    // Assert
    assert_eq!(rows[0].selector, "next");
    assert_eq!(rows[0].status, "fallback");
    assert_eq!(rows[0].fallback_until, None);
    assert_eq!(rows[1].selector, "latest");
    assert_eq!(rows[1].status, "unavailable");
    assert!(rows[1].fallback_until.is_some());
}

#[tokio::test]
async fn inventory_http_freshness_allows_dated_recovery_of_verified_channels() {
    // Arrange
    let job = inventory_outage("public, max-age=0").await;

    // Act
    let rows = job.execute(false).await;

    // Assert
    assert_eq!(rows[1].selector, "latest");
    assert_eq!(rows[1].status, "fallback");
    assert_eq!(rows[1].fallback_until, None);
}

#[tokio::test]
async fn inventory_recovery_tightens_an_existing_deadline() {
    // Arrange
    let mut job = inventory_outage("public").await;
    let now = OffsetDateTime::now_utc();
    let limit = now + time::Duration::minutes(10);
    job.prior[1].fallback_until = Some((now + time::Duration::hours(1)).format(&Rfc3339).unwrap());

    // Act
    let recovered = job.resolve("latest", Err(Failure::Unavailable), false, now, Some(limit));

    // Assert
    assert_eq!(recovered.status, "fallback");
    assert_eq!(
        recovered.fallback_until,
        Some(limit.format(&Rfc3339).unwrap())
    );
}

#[tokio::test]
async fn inventory_recovery_cannot_extend_a_stored_deadline() {
    // Arrange
    let mut job = inventory_outage("public").await;
    let now = OffsetDateTime::now_utc();
    let limit = now + time::Duration::hours(1);
    job.prior[1].fallback_until = Some(
        (now + time::Duration::minutes(10))
            .format(&Rfc3339)
            .unwrap(),
    );

    // Act
    let recovered = job.resolve("latest", Err(Failure::Unavailable), false, now, Some(limit));

    // Assert
    assert_eq!(recovered.status, "fallback");
    assert_eq!(recovered.fallback_until, job.prior[1].fallback_until);
}
