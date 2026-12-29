//! Deterministic work counters, cancellation and hostile response probes.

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
    let result = ctx.decode(Reply::Http(response), false).await;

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
