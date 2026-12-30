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

/// A compatibility probe can fail even though a listed pin remains addressable.
fn missing_head(status: u16) -> Transport {
    Transport::fixture(
        Provider::GoModules,
        vec![
            (200, HeaderMap::new(), b"v1.0.0\nv1.1.0".to_vec()),
            (status, HeaderMap::new(), Vec::new()),
            (
                200,
                HeaderMap::new(),
                format!("module {NAME}\n").into_bytes(),
            ),
            (200, HeaderMap::new(), br#"{"Version":"v1.0.0"}"#.to_vec()),
        ],
    )
}

#[tokio::test]
async fn go_checked_pin_can_publish_with_explicitly_unknown_retraction_status() {
    let (group, _) = previous("v1.0.0", "v1.0.0");
    let mut snapshot = Snapshot::default();
    let ctx = missing_head(404);

    collect_enabled(
        [&group].into_iter(),
        &mut snapshot,
        &Snapshot::default(),
        true,
        ctx.test_run(),
    )
    .await
    .unwrap();

    let row = &snapshot.observations[0];
    assert_eq!(row.status, "live");
    assert_eq!(row.version, "v1.0.0");
    assert_eq!(row.facts.evidence, [crate::GO_RETRACTIONS_UNCHECKED]);
    assert!(!row.verified);
}

/// Only the negative observation carries over when the whole source is missing.
fn withdrawn_pin() -> (Distribution, Snapshot) {
    let (group, mut prior) = previous("v1.0.0", "v1.0.0");
    prior.observations[0].status = "withdrawn".into();
    prior.observations[0].version.clear();
    prior.observations[0].facts = ReleaseFacts::default();
    prior.sources[0].status = DataStatus::Missing;

    (group, prior)
}

/// Round-trip every intermediate capture so the next run sees only persisted evidence.
async fn refresh_sequence(
    group: &Distribution,
    mut prior: Snapshot,
    steps: Vec<Transport>,
) -> Snapshot {
    for step in steps {
        let mut next = Snapshot {
            schema_version: 2,
            ..Default::default()
        };

        collect_enabled(
            [group].into_iter(),
            &mut next,
            &prior,
            false,
            step.test_run(),
        )
        .await
        .unwrap();

        prior = serde_json::from_slice(&serde_json::to_vec(&next).unwrap()).unwrap();
    }

    prior
}

fn unavailable() -> Transport {
    Transport::fixture(Provider::GoModules, vec![outage()])
}

#[tokio::test]
async fn go_withdrawn_pin_keeps_the_original_observation_across_outages() {
    let (group, prior) = withdrawn_pin();
    let original = prior.observations[0].observed_at.clone();
    let steps = vec![unavailable(), unavailable()];

    let snapshot = refresh_sequence(&group, prior, steps).await;

    let row = &snapshot.observations[0];
    assert_eq!(row.status, "withdrawn");
    assert_eq!(row.observed_at, original);
    assert!(row.revalidated_at.is_none());
    assert!(row.version.is_empty());
    assert_eq!(row.facts, ReleaseFacts::default());
    assert_eq!(snapshot.sources[0].status, DataStatus::Missing);
}

#[tokio::test]
async fn go_unchecked_pin_cannot_reverse_a_withdrawal_after_an_outage() {
    let (group, prior) = withdrawn_pin();
    let steps = vec![unavailable(), missing_head(404)];

    let snapshot = refresh_sequence(&group, prior, steps).await;

    assert_eq!(snapshot.observations[0].status, "withdrawn");
    assert!(snapshot.observations[0].version.is_empty());
}

#[tokio::test]
async fn go_inconclusive_checks_cannot_erase_a_prior_withdrawal() {
    let (group, prior) = withdrawn_pin();
    let absent = Transport::fixture(
        Provider::GoModules,
        vec![(404, HeaderMap::new(), Vec::new())],
    );
    let steps = vec![absent, missing_head(403), missing_head(404)];

    let snapshot = refresh_sequence(&group, prior, steps).await;

    assert_eq!(snapshot.observations[0].status, "withdrawn");
}

#[tokio::test]
async fn go_broken_quotation_cannot_clear_a_withdrawal() {
    let (group, prior) = withdrawn_pin();
    let broken = Transport::fixture(
        Provider::GoModules,
        vec![
            (200, HeaderMap::new(), b"v1.0.0".to_vec()),
            (
                200,
                HeaderMap::new(),
                format!("module {NAME}\nretract \"v1.0.0\n").into_bytes(),
            ),
            (200, HeaderMap::new(), br#"{"Version":"v1.0.0"}"#.to_vec()),
        ],
    );

    let snapshot = refresh_sequence(&group, prior, vec![broken, missing_head(404)]).await;

    assert_eq!(snapshot.observations[0].status, "withdrawn");
}

#[tokio::test]
async fn go_complete_recheck_can_restore_a_pin_after_an_outage() {
    let (group, prior) = withdrawn_pin();
    let checked = Transport::fixture(
        Provider::GoModules,
        vec![
            (200, HeaderMap::new(), b"v1.0.0".to_vec()),
            (
                200,
                HeaderMap::new(),
                format!(
                    "module {NAME}
"
                )
                .into_bytes(),
            ),
            (200, HeaderMap::new(), br#"{"Version":"v1.0.0"}"#.to_vec()),
        ],
    );

    let steps = vec![unavailable(), missing_head(404), checked];

    let snapshot = refresh_sequence(&group, prior, steps).await;

    let row = &snapshot.observations[0];
    assert_eq!(row.status, "live");
    assert_eq!(row.version, "v1.0.0");
    assert_eq!(row.facts.evidence, [packages::GO_POLICY]);
}

#[tokio::test]
async fn go_withdrawal_does_not_cross_authorities() {
    let (group, mut prior) = withdrawn_pin();
    prior.observations[0].authority = "other".into();
    let steps = vec![unavailable()];

    let snapshot = refresh_sequence(&group, prior, steps).await;

    assert_eq!(snapshot.observations[0].status, "unavailable");
}

#[tokio::test]
async fn go_latest_does_not_inherit_a_pin_withdrawal() {
    let (mut group, prior) = withdrawn_pin();
    group.members[0].selectors = vec!["latest".into()];
    let steps = vec![unavailable()];

    let snapshot = refresh_sequence(&group, prior, steps).await;

    assert_eq!(snapshot.observations[0].status, "unavailable");
}

#[tokio::test]
async fn go_missing_head_cannot_reinstate_a_previously_withdrawn_pin() {
    let (group, prior) = withdrawn_pin();
    let mut candidate = Snapshot::default();

    collect_enabled(
        [&group].into_iter(),
        &mut candidate,
        &prior,
        false,
        missing_head(404).test_run(),
    )
    .await
    .unwrap();

    assert_eq!(candidate.observations[0].status, "withdrawn");
    assert!(candidate.observations[0].version.is_empty());
}

#[tokio::test]
async fn go_denied_authority_does_not_dispatch_an_unchecked_pin() {
    let (group, prior) = previous("v1.0.0", "v1.0.0");
    let mut candidate = Snapshot::default();
    let ctx = missing_head(403);

    collect_enabled(
        [&group].into_iter(),
        &mut candidate,
        &prior,
        false,
        ctx.test_run(),
    )
    .await
    .unwrap();

    assert_eq!(candidate.observations[0].status, "invalid");
    assert_eq!(ctx.requests().len(), 2);
}

#[tokio::test]
async fn go_pin_without_retraction_evidence_cannot_seed_fallback() {
    let (group, mut prior) = previous("v1.0.0", "v1.0.0");
    prior.observations[0].facts.evidence = vec![crate::GO_RETRACTIONS_UNCHECKED.into()];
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

const PSEUDO: &str = "v0.0.0-20240101010203-0123456789ab";

/// Keep all metadata independent of the selected pin except its own module and info.
fn pseudo_refresh(status: u16, directive: &str) -> Transport {
    let list = (200, HeaderMap::new(), Vec::new());
    let tip = if status == 503 {
        outage()
    } else {
        (
            status,
            HeaderMap::new(),
            br#"{"Version":"v0.0.0-20250101010203-fedcba987654"}"#.to_vec(),
        )
    };

    let mut replies = vec![list, tip];

    if status == 200 {
        replies.push((
            200,
            HeaderMap::new(),
            format!("module {NAME}\n{directive}\n").into_bytes(),
        ));
    }

    replies.push((
        200,
        HeaderMap::new(),
        format!("module {NAME}\n").into_bytes(),
    ));
    replies.push((
        200,
        HeaderMap::new(),
        json!({"Version":PSEUDO}).to_string().into_bytes(),
    ));

    Transport::fixture(Provider::GoModules, replies)
}

#[tokio::test]
async fn go_checked_untagged_pin_survives_an_authority_outage() {
    let (group, _) = previous(PSEUDO, PSEUDO);
    let steps = vec![pseudo_refresh(200, ""), pseudo_refresh(503, "")];

    let snapshot = refresh_sequence(&group, Snapshot::default(), steps).await;

    let row = &snapshot.observations[0];
    assert_eq!(row.status, "fallback");
    assert_eq!(row.version, PSEUDO);
    assert!(!crate::go_retractions_unchecked(&row.facts));
    assert_eq!(snapshot.sources[0].status, DataStatus::Fallback);
}

#[tokio::test]
async fn go_unchecked_untagged_pin_cannot_seed_fallback() {
    let (group, _) = previous(PSEUDO, PSEUDO);
    let steps = vec![pseudo_refresh(404, ""), unavailable()];

    let snapshot = refresh_sequence(&group, Snapshot::default(), steps).await;

    assert_eq!(snapshot.observations[0].status, "unavailable");
}

#[tokio::test]
async fn go_pre_authority_pseudo_capture_cannot_seed_fallback() {
    let (group, prior) = previous(PSEUDO, PSEUDO);

    let snapshot = refresh_sequence(&group, prior, vec![unavailable()]).await;

    assert_eq!(snapshot.observations[0].status, "unavailable");
}

#[tokio::test]
async fn go_untagged_withdrawal_survives_subsequent_outage_and_missing_authority() {
    let (group, _) = previous(PSEUDO, PSEUDO);
    let steps = vec![
        pseudo_refresh(200, ""),
        pseudo_refresh(200, &format!("retract {PSEUDO}")),
        pseudo_refresh(503, ""),
        pseudo_refresh(404, ""),
    ];

    let snapshot = refresh_sequence(&group, Snapshot::default(), steps).await;

    assert_eq!(snapshot.observations[0].status, "withdrawn");
    assert!(snapshot.observations[0].version.is_empty());
}

#[tokio::test]
async fn go_untagged_denial_is_not_a_missing_authority_or_an_outage() {
    let (group, _) = previous(PSEUDO, PSEUDO);
    let steps = vec![pseudo_refresh(200, ""), pseudo_refresh(403, "")];

    let snapshot = refresh_sequence(&group, Snapshot::default(), steps).await;

    assert_eq!(snapshot.observations[0].status, "invalid");
}

#[tokio::test]
async fn go_untagged_authority_outage_keeps_strict_publication_atomic() {
    let (group, _) = previous(PSEUDO, PSEUDO);
    let prior = refresh_sequence(&group, Snapshot::default(), vec![pseudo_refresh(200, "")]).await;
    let mut candidate = prior.clone();
    let before = serde_json::to_vec(&candidate).unwrap();

    let result = collect_enabled(
        [&group].into_iter(),
        &mut candidate,
        &prior,
        true,
        pseudo_refresh(503, "").test_run(),
    )
    .await;

    assert!(result.is_err());
    assert_eq!(serde_json::to_vec(&candidate).unwrap(), before);
}
