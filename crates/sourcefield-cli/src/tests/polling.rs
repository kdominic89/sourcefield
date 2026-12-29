//! A new poll may renew local eligibility without changing published bytes.

use super::{Snapshot, TemporaryDirectory, fs, live_observation, preserve_observation_time};
use crate::polling::{PollCache, unchanged};
use sourcefield_workspace::file_sha256;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

/// Keep the saved public bytes even when polling updates selector clocks.
#[test]
fn unchanged_distribution_poll_preserves_all_capture_dates() {
    // Arrange
    let directory = TemporaryDirectory::new();
    let path = directory.0.join("snapshot.json");
    let original = live_distribution();
    fs::write(&path, serde_json::to_vec(&original).unwrap()).unwrap();
    let mut refreshed = original.clone();
    refreshed.fetched_at = "2026-10-02T00:00:00Z".into();
    refreshed.observations[0].observed_at = refreshed.fetched_at.clone();

    // Act
    let retained = preserve_observation_time(&refreshed, &path).unwrap();

    // Assert
    assert_eq!(retained.fetched_at, original.fetched_at);
    assert_eq!(retained.observations, original.observations);
}

fn live_distribution() -> Snapshot {
    let mut snapshot = live_observation();
    snapshot.schema_version = 2;
    snapshot.fetched_at = "2026-10-01T00:00:00Z".into();
    snapshot.observations = vec![sourcefield_core::Observation {
        distribution: "tools".into(),
        name: "kit".into(),
        selector: "latest".into(),
        version: "1.0.0".into(),
        status: "live".into(),
        observed_at: snapshot.fetched_at.clone(),
        revalidated_at: None,
        fallback_until: None,
        authority: "a".repeat(64),
        facts: Default::default(),
        verified: false,
    }];

    snapshot
}

const NEXT: &str = "2026-10-02T00:00:00Z";

fn at(value: &str) -> OffsetDateTime {
    OffsetDateTime::parse(value, &Rfc3339).unwrap()
}

fn successful_poll(root: &std::path::Path, snapshot: &Snapshot) -> PollCache {
    let source = root.join("source.json");
    fs::write(&source, serde_json::to_vec(snapshot).unwrap()).unwrap();
    let mut newer = snapshot.clone();
    newer.fetched_at = NEXT.into();

    for row in &mut newer.observations {
        row.observed_at = NEXT.into();
    }

    let cache = PollCache(root.join("receipt"));
    cache.record(&file_sha256(&source).unwrap(), &newer);

    cache
}

#[test]
fn legacy_outage_uses_yesterdays_success_without_rewriting_the_published_date() {
    // Arrange
    let root = TemporaryDirectory::new();
    let source = root.0.join("source.json");
    let mut prior = live_observation();
    let cache = successful_poll(&root.0, &prior);
    let now = at("2026-10-03T00:00:00Z");

    // Act
    cache.restore(&source, &mut prior, now);

    // Assert
    assert!(sourcefield_core::fallback_eligible(&prior, now));
    assert_eq!(prior.fetched_at, NEXT);
    let saved: Snapshot = crate::read_json(&source).unwrap();
    assert_eq!(saved.fetched_at, "2026-10-01T00:00:00Z");
}

#[test]
fn selector_clocks_are_independent_of_public_capture_dates() {
    // Arrange
    let root = TemporaryDirectory::new();
    let mut prior = live_distribution();
    let cache = successful_poll(&root.0, &prior);
    let now = at("2026-10-03T11:59:59Z");

    // Act
    cache.restore(&root.0.join("source.json"), &mut prior, now);

    // Assert
    let row = &prior.observations[0];
    assert_eq!(row.revalidated_at.as_deref(), Some(NEXT));
    assert_eq!(row.observed_at, "2026-10-01T00:00:00Z");
    let bytes = fs::read_to_string(&cache.0).unwrap();
    assert!(!bytes.contains("kit") && !bytes.contains("latest"));
}

#[test]
fn expired_or_future_poll_cannot_renew_eligibility() {
    // Arrange
    let root = TemporaryDirectory::new();
    let prior = live_distribution();
    let cache = successful_poll(&root.0, &prior);
    let dates = ["2026-10-03T12:00:00Z", "2026-10-01T23:59:59Z"];

    // Act
    let restored = dates.map(|date| {
        let mut copy = prior.clone();
        cache.restore(&root.0.join("source.json"), &mut copy, at(date));

        copy
    });

    // Assert
    assert!(
        restored
            .iter()
            .all(|copy| copy.fetched_at == prior.fetched_at
                && copy.observations == prior.observations)
    );
}

#[test]
fn receipt_is_bound_to_the_exact_capture_bytes() {
    // Arrange
    let root = TemporaryDirectory::new();
    let mut prior = live_distribution();
    let cache = successful_poll(&root.0, &prior);
    let source = root.0.join("source.json");
    prior.observations[0].version = "1.1.0".into();
    fs::write(&source, serde_json::to_vec(&prior).unwrap()).unwrap();

    // Act
    cache.restore(&source, &mut prior, at(NEXT));

    // Assert
    assert_eq!(prior.fetched_at, "2026-10-01T00:00:00Z");
    assert!(prior.observations[0].revalidated_at.is_none());
}

#[test]
fn issuer_and_restricted_evidence_cannot_be_renewed_by_a_local_poll() {
    // Arrange
    let root = TemporaryDirectory::new();
    let mut prior = live_distribution();
    let mut signed = prior.observations[0].clone();
    signed.facts.evidence.push("github-attestation:v1".into());
    prior.observations[0].fallback_until = Some(prior.fetched_at.clone());
    prior.observations.push(signed);
    let cache = successful_poll(&root.0, &prior);

    // Act
    cache.restore(&root.0.join("source.json"), &mut prior, at(NEXT));

    // Assert
    assert!(
        prior
            .observations
            .iter()
            .all(|row| row.revalidated_at.is_none())
    );
}

#[test]
fn changed_evidence_or_restrictions_always_create_a_new_capture() {
    // Arrange
    let prior = live_distribution();
    let mut cases = vec![prior.clone(); 6];
    cases[0].observations[0].facts.deprecated = true;
    cases[1].observations[0].fallback_until = Some(NEXT.into());
    cases[2].observations[0].status = "unavailable".into();
    cases[3].observations[0].authority = "b".repeat(64);
    cases[4].observations[0].verified = true;
    cases[5].observations[0].version = "1.1.0".into();

    // Act
    let retained = cases.iter().any(|current| unchanged(current, &prior));

    // Assert
    assert!(!retained);
}

#[test]
fn repeated_immediate_prohibitions_are_equivalent() {
    // Arrange
    let mut prior = live_distribution();
    prior.observations[0].fallback_until = Some(prior.fetched_at.clone());
    let mut next = prior.clone();
    next.observations[0].observed_at = NEXT.into();
    next.observations[0].fallback_until = Some(NEXT.into());

    // Act
    let retained = unchanged(&next, &prior);

    // Assert
    assert!(retained);
}
