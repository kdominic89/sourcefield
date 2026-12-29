//! Range boundaries must never turn mixed revisions into a valid project.

use super::*;
use reqwest::header::{CONTENT_RANGE, CONTENT_TYPE};

const PROJECT: &str = "https://pypi.org/simple/example/";
const JSON: &str = "application/vnd.pypi.simple.v1+json";

fn accept() -> HeaderMap {
    let mut fields = HeaderMap::new();
    fields.insert(ACCEPT, HeaderValue::from_static(JSON));

    fields
}

fn segment(range: &str) -> HeaderMap {
    let mut fields = tagged("\"stable\"");
    fields.insert(CONTENT_RANGE, range.parse().unwrap());
    fields.insert(CONTENT_TYPE, HeaderValue::from_static(JSON));

    fields
}

fn pair() -> Vec<(u16, HeaderMap, Vec<u8>)> {
    let size = MAX_RESPONSE_BYTES;
    let first = segment(&format!("bytes 0-{}/{}", size - 1, size + 2));
    let last = segment(&format!("bytes {size}-{}/{}", size + 1, size + 2));

    vec![(206, first, vec![b' '; size]), (206, last, b"{}".to_vec())]
}

#[tokio::test]
async fn project_larger_than_one_body_preserves_every_byte() {
    // Arrange
    let ctx = Transport::fixture(Provider::PyPi, pair());

    // Act
    let result = ctx.get_with(PROJECT, accept()).await;

    // Assert
    let body = result.unwrap();
    assert_eq!(body.len(), MAX_RESPONSE_BYTES + 2);
    assert_eq!(&body[MAX_RESPONSE_BYTES..], b"{}");
    assert_eq!(ctx.run.budget.attempts.load(Ordering::Relaxed), 2);
    assert_eq!(
        ctx.run.buffers.available_permits(),
        2 * MAX_RESPONSE_BYTES - 2
    );
    assert!(ctx.pending.lock().unwrap().is_empty());
    let fixture = ctx.run.fixture.as_ref().unwrap().lock().unwrap();
    assert_eq!(
        fixture.ranges,
        [
            (Some("bytes=0-8388607".parse().unwrap()), None),
            (
                Some("bytes=8388608-8388609".parse().unwrap()),
                Some("\"stable\"".parse().unwrap()),
            ),
        ]
    );
}

#[tokio::test]
async fn changed_validator_never_joins_two_revisions() {
    // Arrange
    let mut parts = pair();
    parts[1]
        .1
        .insert(ETAG, HeaderValue::from_static("\"other\""));
    let ctx = Transport::fixture(Provider::PyPi, parts);

    // Act
    let result = ctx.get_with(PROJECT, accept()).await;

    // Assert
    assert!(matches!(result, Err(Failure::Invalid)));
    assert_eq!(ctx.requests().len(), 2);
    assert_eq!(ctx.run.buffers.available_permits(), 3 * MAX_RESPONSE_BYTES);
}

#[tokio::test]
async fn a_late_cache_prohibition_blocks_recovery() {
    // Arrange
    let mut parts = pair();
    parts[1]
        .1
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    let ctx = Transport::fixture(Provider::PyPi, parts);

    // Act
    let result = ctx.get_with(PROJECT, accept()).await;

    // Assert
    assert!(result.is_ok());
    assert!(ctx.fallback_until().unwrap() <= OffsetDateTime::now_utc());
}

#[tokio::test]
async fn complete_partial_response_can_be_revalidated() {
    // Arrange
    let fields = segment("bytes 0-1/2");
    let ctx = Transport::fixture(Provider::PyPi, vec![(206, fields, b"{}".to_vec())]);

    // Act
    let result = ctx.get_with(PROJECT, accept()).await;

    // Assert
    assert_eq!(result.unwrap().as_ref(), b"{}");
    assert_eq!(ctx.pending.lock().unwrap().len(), 1);
}

async fn reject_first(fields: HeaderMap) {
    // Arrange
    let ctx = Transport::fixture(Provider::PyPi, vec![(206, fields, b"{}".to_vec())]);

    // Act
    let result = ctx.get_with(PROJECT, accept()).await;

    // Assert
    assert!(matches!(result, Err(Failure::Invalid)));
    assert_eq!(ctx.run.buffers.available_permits(), ACTIVE_BYTES);
    assert!(ctx.pending.lock().unwrap().is_empty());
}

#[tokio::test]
async fn first_range_must_start_at_zero() {
    reject_first(segment("bytes 1-2/3")).await;
}

#[tokio::test]
async fn unknown_total_cannot_reserve_capacity() {
    reject_first(segment("bytes 0-1/*")).await;
}

#[tokio::test]
async fn project_larger_than_active_capacity_never_waits_for_an_impossible_permit() {
    reject_first(segment(&format!("bytes 0-8388607/{}", ACTIVE_BYTES + 1))).await;
}

#[tokio::test]
async fn short_body_cannot_finish_a_range() {
    reject_first(segment("bytes 0-2/3")).await;
}

#[tokio::test]
async fn weak_validators_cannot_identify_bytes() {
    let mut fields = segment("bytes 0-1/2");
    fields.insert(ETAG, HeaderValue::from_static("W/\"weak\""));

    reject_first(fields).await;
}

#[tokio::test]
async fn missing_validator_cannot_identify_bytes() {
    let mut fields = segment("bytes 0-1/2");
    fields.remove(ETAG);

    reject_first(fields).await;
}

#[tokio::test]
async fn duplicate_validators_are_ambiguous() {
    let mut fields = segment("bytes 0-1/2");
    fields.append(ETAG, HeaderValue::from_static("\"next\""));

    reject_first(fields).await;
}

#[tokio::test]
async fn duplicate_ranges_are_ambiguous() {
    let mut fields = segment("bytes 0-1/2");
    fields.append(CONTENT_RANGE, HeaderValue::from_static("bytes 0-1/3"));

    reject_first(fields).await;
}

#[tokio::test]
async fn compressed_offsets_must_not_describe_plaintext() {
    let mut fields = segment("bytes 0-1/2");
    fields.insert(CONTENT_ENCODING, HeaderValue::from_static("gzip"));

    reject_first(fields).await;
}

#[tokio::test]
async fn wrong_representation_cannot_supply_a_partial_index() {
    let mut fields = segment("bytes 0-1/2");
    fields.insert(CONTENT_TYPE, HeaderValue::from_static("text/html"));

    reject_first(fields).await;
}

async fn reject_continuation(status: u16, fields: HeaderMap) {
    // Arrange
    let mut parts = pair();
    parts[1] = (status, fields, b"{}".to_vec());
    let ctx = Transport::fixture(Provider::PyPi, parts);

    // Act
    let result = ctx.get_with(PROJECT, accept()).await;

    // Assert
    assert!(matches!(result, Err(Failure::Invalid)));
    assert_eq!(ctx.requests().len(), 2);
    assert_eq!(ctx.run.buffers.available_permits(), ACTIVE_BYTES);
    assert!(ctx.pending.lock().unwrap().is_empty());
}

#[tokio::test]
async fn ignored_if_range_must_not_replace_the_tail() {
    reject_continuation(200, HeaderMap::new()).await;
}

#[tokio::test]
async fn partial_reads_have_no_revalidation_target() {
    reject_continuation(304, tagged("\"stable\"")).await;
}

#[tokio::test]
async fn loss_of_the_tail_is_not_evidence_of_a_withdrawn_project() {
    reject_continuation(410, HeaderMap::new()).await;
}

#[tokio::test]
async fn same_etag_with_a_changed_total_is_not_an_index() {
    reject_continuation(206, segment("bytes 8388608-8388609/8388611")).await;
}

#[tokio::test]
async fn gap_between_parts_is_invalid() {
    reject_continuation(206, segment("bytes 8388609-8388609/8388610")).await;
}

#[tokio::test]
async fn overlap_between_parts_is_invalid() {
    reject_continuation(206, segment("bytes 8388607-8388609/8388610")).await;
}

#[tokio::test]
async fn retry_only_repeats_the_interrupted_range() {
    // Arrange
    let mut parts = pair();
    parts.insert(1, (503, HeaderMap::new(), vec![]));
    let ctx = Transport::fixture(Provider::PyPi, parts);

    // Act
    let result = ctx.get_with(PROJECT, accept()).await;

    // Assert
    assert_eq!(result.unwrap().len(), MAX_RESPONSE_BYTES + 2);
    let fixture = ctx.run.fixture.as_ref().unwrap().lock().unwrap();
    assert_eq!(fixture.ranges.len(), 3);
    assert_eq!(fixture.ranges[1], fixture.ranges[2]);
    assert_eq!(ctx.run.budget.attempts.load(Ordering::Relaxed), 3);
}

#[tokio::test]
async fn cancellation_of_a_continuation_returns_all_capacity() {
    // Arrange
    let mut parts = pair();
    parts[1] = (0, HeaderMap::new(), vec![]);
    let ctx = Transport::fixture(Provider::PyPi, parts);
    let mut task = Context::from_waker(Waker::noop());
    let mut read = Box::pin(ctx.get_with(PROJECT, accept()));

    // Act
    let result = read.as_mut().poll(&mut task);
    let remaining = ctx.run.buffers.available_permits();
    drop(read);

    // Assert
    assert!(result.is_pending());
    assert_eq!(ctx.requests().len(), 2);
    assert_eq!(remaining, ACTIVE_BYTES - MAX_RESPONSE_BYTES - 2);
    assert_eq!(ctx.run.buffers.available_permits(), ACTIVE_BYTES);
    assert_eq!(ctx.run.requests.available_permits(), ACTIVE);
    assert_eq!(
        ctx.run.host_gate("pypi.org").unwrap().available_permits(),
        HOST_LIMIT
    );
}

#[tokio::test]
async fn full_active_pool_can_complete_without_a_second_reservation() {
    // Arrange
    let parts = (0..3)
        .map(|part| {
            let start = part * MAX_RESPONSE_BYTES;
            let end = start + MAX_RESPONSE_BYTES - 1;
            let range = segment(&format!("bytes {start}-{end}/{ACTIVE_BYTES}"));

            (206, range, vec![b' '; MAX_RESPONSE_BYTES])
        })
        .collect();
    let ctx = Transport::fixture(Provider::PyPi, parts);

    // Act
    let result = ctx.get_with(PROJECT, accept()).await;

    // Assert
    let body = result.unwrap();
    assert_eq!(body.len(), ACTIVE_BYTES);
    assert_eq!(ctx.run.buffers.available_permits(), 0);
    assert_eq!(ctx.requests().len(), 3);
}
