//! Rotate failures across one mixed profile, including providers that share an origin.

use super::*;
use sourcefield_core::PublicationMetric;

fn mixed_profile() -> (Vec<Distribution>, Snapshot) {
    let vectors: Vec<serde_json::Value> = serde_json::from_str(include_str!(
        "../../../../../tests/support/provider-links.json"
    ))
    .unwrap();
    let mut groups = Vec::new();
    let mut previous = Snapshot {
        schema_version: 2,
        mode: SnapshotMode::Live,
        ..Snapshot::default()
    };
    let observed = OffsetDateTime::now_utc() - time::Duration::hours(1);

    for provider in Provider::ALL {
        let vector = vectors
            .iter()
            .find(|v| v["provider"] == provider.as_str() && v["url"].is_string())
            .unwrap();
        let mut group = binding();
        group.id = provider.as_str().into();
        group.provider = provider;
        let member = &mut group.members[0];
        member.name = vector["name"].as_str().unwrap().into();
        let version = vector["version"].as_str().unwrap();
        let selector = if provider == Provider::Npm {
            "latest"
        } else {
            version
        };
        member.selectors = vec![selector.into()];
        let mut facts = ReleaseFacts::default();

        match provider {
            Provider::GoModules => facts.evidence.push(packages::GO_POLICY.into()),
            Provider::NuGet => facts.metrics.push(PublicationMetric {
                kind: "downloads".into(),
                period: "lifetime".into(),
                value: 42,
            }),
            Provider::Hex
            | Provider::CratesIo
            | Provider::GitHubContainerRegistry
            | Provider::DockerHub => {
                facts.digest = Some(format!("sha256:{}", "a".repeat(64)));
                if provider == Provider::GitHubContainerRegistry {
                    facts.evidence.push("ghcr:orgs".into());
                }
            }
            Provider::VsCodeMarketplace | Provider::WinGet => {
                member.report = Some(
                    serde_json::from_value(json!({
                        "repository":format!("example/{}", provider.as_str()),
                        "repository_id":42,
                        "path":"report.json",
                        "reference":"main",
                        "workflow":".github/workflows/report.yml"
                    }))
                    .unwrap(),
                );
                facts.revision = Some("a".repeat(40));
                facts.evidence.push("github-attestation:v1".into());
            }
            _ => {}
        }

        assert_eq!(
            provider.link(&member.name, version, &facts).as_deref(),
            vector["url"].as_str()
        );
        previous.observations.push(Observation {
            distribution: group.id.clone(),
            name: member.name.clone(),
            selector: selector.into(),
            version: version.into(),
            status: "live".into(),
            observed_at: observed.format(&Rfc3339).unwrap(),
            revalidated_at: None,
            fallback_until: None,
            authority: distribution_authority(&group),
            facts,
            verified: false,
        });
        previous.sources.push(SourceStatus {
            source: format!("distribution:{}", group.id),
            status: DataStatus::Live,
        });
        groups.push(group);
    }

    (groups, previous)
}

/// Without a refresh identifier the producer adapter fails closed before dispatch.
/// Exercise its public repository transport without changing process-wide state.
async fn fail_lookup(ctx: &Transport, job: &Job, selector: &str) -> Failure {
    if let Some(report) = &job.member.report
        && std::env::var("SOURCEFIELD_REFRESH_ID").is_err()
    {
        let root = format!("https://api.github.com/repos/{}", report.repository);
        ctx.json(&root).await.unwrap_err()
    } else {
        fetch(
            ctx,
            job.provider,
            &job.member,
            selector,
            &mut Default::default(),
        )
        .await
        .unwrap_err()
    }
}

fn timeout_run(provider: Provider, count: usize) -> Transport {
    let mut headers = HeaderMap::new();
    headers.insert("retry-after", "120".parse().unwrap());
    Transport::fixture(provider, vec![(408, headers, vec![]); count])
}

#[tokio::test]
async fn only_the_matching_timed_out_member_can_recover() {
    // Arrange
    let (groups, previous) = mixed_profile();
    let now = OffsetDateTime::now_utc();

    for failed in Provider::ALL {
        let transport = timeout_run(failed, 2);
        let unauthorized = Transport::fixture(failed, vec![(401, HeaderMap::new(), vec![])]);
        let run = transport.test_run();
        let mut mixed = Vec::new();

        // Act
        for (binding, prior) in groups.iter().zip(&previous.observations) {
            let roster = Roster::resolve(&run, binding, &previous).await;
            let job = roster.job(run.clone(), &roster.members[0]);
            let selector = &prior.selector;
            if binding.provider != failed {
                let mut healthy = Selection::new(&prior.version);
                healthy.facts = prior.facts.clone();
                mixed.push(job.resolve(selector, Ok(healthy), false, now, None));
                continue;
            }

            let denied = transport
                .json("https://denied.invalid/entry")
                .await
                .unwrap_err();
            assert!(transport.requests().is_empty());
            let ctx = Transport::new(run.clone(), failed, job.authority.clone());
            let timeout = fail_lookup(&ctx, &job, selector).await;
            let unauthenticated = fail_lookup(&unauthorized, &job, selector).await;
            let mut changed = binding.clone();
            changed.domain = "other".into();
            let other = Roster::resolve(&run, &changed, &previous).await;
            let rebound = other.job(run.clone(), &other.members[0]);
            let rotated = Transport::new(run.clone(), failed, rebound.authority.clone());
            let again = fail_lookup(&rotated, &rebound, selector).await;
            let recover = job.resolve(selector, Err(timeout), false, now, None);
            mixed.push(recover.clone());

            // Assert
            assert_eq!(denied, Failure::Invalid, "{failed:?}");
            assert_eq!(timeout, Failure::Unavailable, "{failed:?}");
            assert_eq!(again, Failure::Unavailable, "{failed:?}");
            assert_eq!(unauthenticated, Failure::Invalid, "{failed:?}");
            assert_ne!(rebound.authority, job.authority);
            assert!(rebound.prior.is_empty());
            let mut expected = prior.clone();
            expected.status = "fallback".into();
            assert_eq!(recover, expected, "{failed:?}");
            for (target, error, strict, status) in [
                (&job, denied, false, "invalid"),
                (&job, denied, true, "invalid"),
                (&job, unauthenticated, false, "invalid"),
                (&job, unauthenticated, true, "invalid"),
                (&rebound, again, false, "unavailable"),
                (&rebound, again, true, "unavailable"),
                (&job, timeout, true, "unavailable"),
            ] {
                let row = target.resolve(selector, Err(error), strict, now, None);
                assert_eq!(row.status, status, "{failed:?}");
                assert!(row.version.is_empty());
                assert_eq!(row.facts, ReleaseFacts::default());
            }
        }

        assert_eq!(transport.requests().len(), 2, "{failed:?}");
        assert_eq!(unauthorized.requests().len(), 1, "{failed:?}");
        assert_eq!(coverage(&mixed, false), DataStatus::Partial);
        assert_eq!(mixed.len(), Provider::ALL.len());
        for (row, prior) in mixed.iter().zip(&previous.observations) {
            if row.distribution != failed.as_str() {
                let mut expected = prior.clone();
                expected.observed_at = now.format(&Rfc3339).unwrap();
                assert_eq!(row, &expected, "{failed:?}");
            }
        }
    }
}

fn denial_run() -> Transport {
    Transport::fixture(
        Provider::Npm,
        vec![(403, HeaderMap::new(), vec![]); Provider::ALL.len()],
    )
}

#[tokio::test]
async fn strict_mixed_scheduling_preserves_every_previous_byte() {
    // Arrange
    let (groups, previous) = mixed_profile();
    let mut candidate = previous.clone();
    let before = serde_json::to_vec(&candidate).unwrap();
    let expected_requests = groups
        .iter()
        .filter(|group| {
            group.members[0].report.is_none() || std::env::var("SOURCEFIELD_REFRESH_ID").is_ok()
        })
        .count();

    for first in 0..groups.len() {
        let run = timeout_run(groups[first].provider, groups.len());
        let ordered = groups[first..].iter().chain(&groups[..first]);

        // Act
        let result =
            collect_enabled(ordered, &mut candidate, &previous, true, run.test_run()).await;

        // Assert
        assert!(matches!(result, Err(CollectorError::Response(_))));
        assert_eq!(serde_json::to_vec(&candidate).unwrap(), before);
        assert_eq!(run.requests().len(), expected_requests);
    }
}

#[tokio::test]
async fn disabling_one_provider_removes_only_its_requests_and_cached_rows() {
    // Arrange
    let (groups, previous) = mixed_profile();
    let mut requests = BTreeMap::new();
    for group in &groups {
        let ctx = denial_run();
        let run = ctx.test_run();
        let roster = Roster::resolve(&run, group, &previous).await;
        schedule(run, &[roster], false).await.unwrap();
        requests.insert(group.provider, ctx.requests());
    }

    for disabled in Provider::ALL {
        let ctx = denial_run();
        let mut candidate = previous.clone();
        let mut mixed = groups.clone();
        mixed
            .iter_mut()
            .find(|g| g.provider == disabled)
            .unwrap()
            .enabled = false;
        let mut expected = requests
            .iter()
            .filter(|(provider, _)| **provider != disabled)
            .flat_map(|(_, urls)| urls.iter().cloned())
            .collect::<Vec<_>>();
        expected.sort();

        // Act
        collect_enabled(
            mixed.iter().filter(|g| g.enabled),
            &mut candidate,
            &previous,
            false,
            ctx.test_run(),
        )
        .await
        .unwrap();

        // Assert
        let mut sent = ctx.requests();
        sent.sort();
        assert_eq!(sent, expected, "{disabled:?}");
        assert_eq!(candidate.sources.len(), groups.len() - 1);
        assert!(candidate.sources.iter().all(|s| s.source
            != format!("distribution:{}", disabled.as_str())
            && s.status == DataStatus::Missing));
        assert_eq!(candidate.observations.len(), groups.len() - 1);
        assert!(
            candidate
                .observations
                .iter()
                .all(|row| row.distribution != disabled.as_str()
                    && row.status == "invalid"
                    && row.version.is_empty())
        );
    }
}

#[tokio::test]
async fn fully_disabled_profile_removes_all_cached_sources_before_acquisition() {
    // Arrange
    let (groups, previous) = mixed_profile();
    let profile = concat!(env!("CARGO_MANIFEST_DIR"), "/../../config/profile.toml");
    let mut config = sourcefield_core::load_config(profile).unwrap();
    config.distributions = groups;
    for group in &mut config.distributions {
        group.enabled = false;
    }
    let mut candidate = previous.clone();

    // Act
    collect_distributions(&config, &mut candidate, &previous, true, None)
        .await
        .unwrap();

    // Assert
    assert!(candidate.observations.is_empty());
    assert!(candidate.sources.is_empty());
}
