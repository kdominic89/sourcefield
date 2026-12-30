//! A successful historical capture must never override a confirmed Go withdrawal.

use super::*;

const NAME: &str = "example.org/tool";
const LEGACY: &str = "v2.0.0+incompatible";

/// Build a fresh, otherwise eligible fallback candidate for the selected channel.
fn previous(selector: &str, version: &str) -> (Distribution, Snapshot) {
    let mut group = binding();
    group.provider = Provider::GoModules;
    group.members[0].name = NAME.into();
    group.members[0].selectors = vec![selector.into()];

    let record = Observation {
        distribution: group.id.clone(),
        name: NAME.into(),
        selector: selector.into(),
        status: "live".into(),
        version: version.into(),
        observed_at: (OffsetDateTime::now_utc() - time::Duration::minutes(1))
            .format(&Rfc3339)
            .unwrap(),
        revalidated_at: None,
        fallback_until: None,
        authority: distribution_authority(&group),
        facts: ReleaseFacts {
            evidence: vec![packages::GO_POLICY.into()],
            ..Default::default()
        },
        verified: false,
    };

    let snapshot = Snapshot {
        schema_version: 2,
        mode: SnapshotMode::Live,
        observations: vec![record],
        sources: vec![SourceStatus {
            source: format!("distribution:{}", group.id),
            status: DataStatus::Live,
        }],
        ..Default::default()
    };

    (group, snapshot)
}

/// A long server delay ends the request immediately without an actual timed wait.
fn outage() -> (u16, HeaderMap, Vec<u8>) {
    let mut headers = HeaderMap::new();
    headers.insert("retry-after", "120".parse().unwrap());

    (503, headers, Vec::new())
}

/// The current module file confirms the withdrawal before any detail lookup.
fn retraction() -> Transport {
    Transport::fixture(
        Provider::GoModules,
        vec![
            (
                200,
                HeaderMap::new(),
                format!("v1.0.0\n{LEGACY}\n").into_bytes(),
            ),
            (
                200,
                HeaderMap::new(),
                format!("module {NAME}\nretract {LEGACY}\n").into_bytes(),
            ),
            outage(),
        ],
    )
}

#[tokio::test]
async fn go_retraction_survives_an_outage_fetching_the_replacement() {
    let (group, prior) = previous("latest", LEGACY);
    let ctx = retraction();
    let mut candidate = Snapshot::default();

    collect_enabled(
        [&group].into_iter(),
        &mut candidate,
        &prior,
        false,
        ctx.test_run(),
    )
    .await
    .unwrap();

    assert_eq!(ctx.requests().len(), 3);
    assert_eq!(candidate.observations[0].status, "unavailable");
    assert!(candidate.observations[0].version.is_empty());
}

#[tokio::test]
async fn a_retraction_cannot_disambiguate_duplicate_prior_observations() {
    let (group, mut prior) = previous("latest", LEGACY);
    let mut conflicting = prior.observations[0].clone();
    conflicting.version = "v1.0.0".into();
    prior.observations.push(conflicting);
    let mut candidate = Snapshot::default();

    collect_enabled(
        [&group].into_iter(),
        &mut candidate,
        &prior,
        false,
        retraction().test_run(),
    )
    .await
    .unwrap();

    assert_eq!(candidate.observations[0].status, "unavailable");
    assert!(candidate.observations[0].version.is_empty());
}

#[tokio::test]
async fn go_retraction_does_not_invalidate_an_unaffected_fallback() {
    let (group, prior) = previous("latest", "v1.0.0");
    let ctx = retraction();
    let mut candidate = Snapshot::default();

    collect_enabled(
        [&group].into_iter(),
        &mut candidate,
        &prior,
        false,
        ctx.test_run(),
    )
    .await
    .unwrap();

    assert_eq!(candidate.observations[0].status, "fallback");
    assert_eq!(candidate.observations[0].version, "v1.0.0");
    assert_eq!(
        candidate.observations[0].observed_at,
        prior.observations[0].observed_at
    );
}

#[tokio::test]
async fn go_captures_from_before_the_authority_fix_cannot_seed_fallback() {
    let (group, mut prior) = previous("latest", LEGACY);
    prior.observations[0].facts.evidence.clear();
    let ctx = Transport::fixture(Provider::GoModules, vec![outage()]);
    let mut candidate = Snapshot::default();

    collect_enabled(
        [&group].into_iter(),
        &mut candidate,
        &prior,
        false,
        ctx.test_run(),
    )
    .await
    .unwrap();

    assert_eq!(candidate.observations[0].status, "unavailable");
    assert!(candidate.observations[0].version.is_empty());
}

#[tokio::test]
async fn go_withdrawn_pin_cannot_be_restored_by_cached_evidence() {
    let (group, prior) = previous(LEGACY, LEGACY);
    let ctx = retraction();
    let mut candidate = Snapshot::default();

    collect_enabled(
        [&group].into_iter(),
        &mut candidate,
        &prior,
        false,
        ctx.test_run(),
    )
    .await
    .unwrap();

    assert_eq!(candidate.observations[0].status, "withdrawn");
    assert!(candidate.observations[0].version.is_empty());
    assert_eq!(ctx.requests().len(), 2);
}

#[tokio::test]
async fn go_withdrawn_pin_fails_strict_collection_atomically() {
    let (group, prior) = previous(LEGACY, LEGACY);
    let mut candidate = prior.clone();
    let before = serde_json::to_vec(&candidate).unwrap();

    let result = collect_enabled(
        [&group].into_iter(),
        &mut candidate,
        &prior,
        true,
        retraction().test_run(),
    )
    .await;

    assert!(result.is_err());
    assert_eq!(serde_json::to_vec(&candidate).unwrap(), before);
}
