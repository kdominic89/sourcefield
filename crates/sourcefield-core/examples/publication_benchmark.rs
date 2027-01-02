//! Offline Core benchmark for all supported sources with deterministic selector fan-out.
//!
//! Run `cargo run --release -p sourcefield-core --example publication_benchmark -- 100`.
//! Timings include allocator instrumentation. Heap counters exclude fixture storage.

use std::{error::Error, hint::black_box, sync::atomic::Ordering, time::Instant};

use sourcefield_core::{
    Config, Distribution, DistributionMember, ManifestSource, Observation, Provider,
    PublicationLayout, ReleaseFacts, SectionMode, Snapshot, build_state, distribution_authority,
    load_config, render_project_readme, render_sections_readme, validate_state,
};

mod support;

use support::{ALLOCATIONS, LIVE_BYTES, PEAK_BYTES};

const NOW: &str = "2026-09-03T00:00:00Z";

fn main() -> Result<(), Box<dyn Error>> {
    let iterations = std::env::args()
        .nth(1)
        .map_or(Ok(100usize), |value| value.parse())?;

    if iterations == 0 {
        return Err("iteration count must be positive".into());
    }

    for members in [4, 20, 128] {
        measure(members, iterations)?;
    }

    Ok(())
}

/// Keep names valid in each provider's native namespace.
fn name(provider: Provider, index: usize) -> String {
    use Provider::*;

    let id = format!("sample{index:03}");

    match provider {
        NuGet | CratesIo | PyPi | Hex | Opam => id,
        Npm => format!("@sample/{id}"),
        GoModules | McpRegistry => format!("example.org/{id}"),
        MavenCentral => format!("org.example:{id}"),
        Packagist | LuaRocks | GitHubReleases | GitHubContainerRegistry | DockerHub => {
            format!("sample/{id}")
        }
        VsCodeMarketplace | OpenVsx | WinGet => format!("sample.{id}"),
        Homebrew => format!("formula/{id}"),
    }
}

/// Alternate groups and give the npm binding two channels for each identity.
fn member(provider: Provider, index: usize) -> DistributionMember {
    let planned = index % 4 == 3;
    let selectors = match provider {
        Provider::Npm => vec!["latest".into(), "next".into()],
        Provider::GitHubContainerRegistry | Provider::DockerHub => vec!["stable".into()],
        _ => vec!["latest".into()],
    };
    let report = matches!(provider, Provider::WinGet | Provider::VsCodeMarketplace) && !planned;

    DistributionMember {
        name: name(provider, index),
        group: if index.is_multiple_of(2) {
            "Core"
        } else {
            "Tools"
        }
        .into(),
        selectors,
        planned,
        report: report.then(|| ManifestSource {
            repository: "sample/reports".into(),
            repository_id: 1,
            reference: "main".into(),
            path: format!("reports/{index}.json"),
            workflow: ".github/workflows/report.yml".into(),
            allowed: Vec::new(),
        }),
        ..Default::default()
    }
}

/// Synthetic selected evidence is constructed before the clock starts. No adapter is invoked.
fn release(provider: Provider, selector: &str) -> (&'static str, ReleaseFacts) {
    let mut facts = ReleaseFacts::default();
    let version = match provider {
        Provider::GoModules | Provider::GitHubReleases => "v1.0.0",
        Provider::LuaRocks => "1.0.0-1",
        Provider::Npm if selector == "next" => "2.0.0-rc.1",
        Provider::GitHubContainerRegistry | Provider::DockerHub => {
            facts.digest = Some(format!("sha256:{}", "a".repeat(64)));

            if provider == Provider::GitHubContainerRegistry {
                facts.evidence.push("ghcr:orgs".into());
            }

            "stable"
        }
        Provider::WinGet | Provider::VsCodeMarketplace => {
            let revision = "a".repeat(40);
            facts.digest = Some("b".repeat(64));
            facts.evidence = vec![
                "github-attestation:v1".into(),
                format!("producer:{revision}"),
                format!("report:{revision}"),
                "repository:1".into(),
            ];
            facts.revision = Some(revision);

            if provider == Provider::WinGet {
                facts.evidence.push("winget:installer-manifest".into());
                facts.artifacts.push(format!("x64:{}", "c".repeat(64)));
            }

            "1.0.0"
        }
        Provider::McpRegistry => {
            facts.evidence.push("status:active".into());

            "1.0.0"
        }
        _ => "1.0.0",
    };

    (version, facts)
}

/// All bindings refer to the same curated public project.
fn fixture(members: usize) -> Result<(Config, Snapshot), Box<dyn Error>> {
    let mut config: Config = load_config(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../config/profile.toml"
    ))?;
    config.version = 2;
    config.presentation.publication_layout = PublicationLayout::Compact;
    config.publications.clear();
    let mut snapshot = Snapshot {
        schema_version: 2,
        fetched_at: NOW.into(),
        ..Default::default()
    };

    for provider in Provider::ALL {
        let binding = Distribution {
            id: provider.as_str().into(),
            domain: "sample-labs".into(),
            project: Some("mysql".into()),
            family: "sample".into(),
            label: provider.label().into(),
            provider,
            source: "public".into(),
            layout: SectionMode::Auto,
            members: (0..members).map(|i| member(provider, i)).collect(),
            transitions: Vec::new(),
            manifest: None,
            enabled: true,
        };
        let authority = distribution_authority(&binding);

        for (index, item) in binding.members.iter().enumerate() {
            if item.planned {
                continue;
            }

            let missing = index % 4 == 2;

            for selector in item.channels() {
                let (version, facts) = if missing {
                    ("", ReleaseFacts::default())
                } else {
                    release(provider, selector)
                };

                snapshot.observations.push(Observation {
                    distribution: binding.id.clone(),
                    name: item.name.clone(),
                    selector: selector.into(),
                    version: version.into(),
                    status: if missing { "missing" } else { "live" }.into(),
                    observed_at: NOW.into(),
                    revalidated_at: None,
                    fallback_until: None,
                    authority: authority.clone(),
                    facts,
                    verified: false,
                });
            }
        }

        config.distributions.push(binding);
    }

    Ok((config, snapshot))
}

/// Check selector isolation, identity counts and order independence before timing each case.
fn measure(members: usize, iterations: usize) -> Result<(), Box<dyn Error>> {
    let (config, mut snapshot) = fixture(members)?;
    let reference = build_state(&config, &snapshot, NOW)?;
    validate_state(&reference)?;
    let expected = render_sections_readme(&config, &reference.sections);
    let rows = members * (Provider::ALL.len() + 1);

    assert_eq!(reference.sections.len(), 18);

    for section in &reference.sections {
        assert_eq!(section.count, members / 2);
    }

    let count = |status| {
        reference
            .sections
            .iter()
            .flat_map(|s| &s.rows)
            .filter(|row| row.status == status)
            .count()
    };

    assert_eq!(count("live"), rows / 2);
    assert_eq!(count("missing"), rows / 4);
    assert_eq!(count("planned"), rows / 4);

    snapshot.observations.reverse();
    let reversed = build_state(&config, &snapshot, NOW)?;
    assert_eq!(reference.sections, reversed.sections);
    assert_eq!(reference.semantic_hash, reversed.semantic_hash);
    assert_eq!(
        expected,
        render_sections_readme(&config, &reversed.sections)
    );
    drop(reversed);

    let hash = reference.semantic_hash.clone();
    drop(reference);
    let baseline = LIVE_BYTES.load(Ordering::Relaxed);
    PEAK_BYTES.store(baseline, Ordering::Relaxed);
    ALLOCATIONS.store(0, Ordering::Relaxed);
    let started = Instant::now();

    for _ in 0..iterations {
        let state = build_state(black_box(&config), black_box(&snapshot), NOW)?;
        let projects = render_project_readme(&config);
        let packages = render_sections_readme(&config, &state.sections);

        assert_eq!(state.semantic_hash, hash);
        assert_eq!(packages, expected);
        black_box((state, projects, packages));
    }

    let elapsed = started.elapsed().as_secs_f64();
    let retained = LIVE_BYTES.load(Ordering::Relaxed) - baseline;
    let peak = PEAK_BYTES.load(Ordering::Relaxed) - baseline;
    let allocations = ALLOCATIONS.load(Ordering::Relaxed);
    assert_eq!(retained, 0, "generation retained heap allocations");

    println!(
        "providers=18 members_per_provider={members} rows={rows} iterations={iterations} \
         us_per_iteration={:.3} rows_per_second={:.0} peak_extra_heap_bytes={peak} \
         retained_heap_bytes={retained} allocations_per_iteration={:.1} semantic_hash={hash}",
        elapsed * 1_000_000.0 / iterations as f64,
        rows as f64 * iterations as f64 / elapsed,
        allocations as f64 / iterations as f64,
    );

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthetic_profiles_pass_real_catalog_and_directory_checks() {
        // Arrange
        let (config, snapshot) = fixture(4).unwrap();

        // Act
        let state = build_state(&config, &snapshot, NOW).unwrap();

        // Assert
        assert_eq!(state.sections.len(), 18);
        assert!(state.sections.iter().all(|section| section.count == 2));
        assert_eq!(state.sections.iter().flat_map(|s| &s.rows).count(), 76);
    }
}
