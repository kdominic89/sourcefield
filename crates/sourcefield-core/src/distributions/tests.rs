//! Round-trip checks across configuration, captured evidence and the public projection.

use super::*;
use crate::{Config, Snapshot, build_state, validate_config, validate_state};

const DATE: &str = "2026-10-01T00:00:00Z";

fn fixture() -> (Config, Snapshot) {
    let source = include_str!("../../fixtures/earlier/profile.toml").replacen(
        "schema_version = 1",
        "schema_version = 2",
        1,
    );
    let config: Config = toml::from_str(&format!(
        r#"{source}

[[distributions]]
id = "test-js"
domain = "personal"
family = "ui"
label = "UI"
provider = "npm"
members = [{{ name = "@sample/button", selectors = ["latest", "next"] }}]
"#
    ))
    .unwrap();

    let mut snapshot: Snapshot =
        serde_json::from_str(include_str!("../../../../config/offline-snapshot.json")).unwrap();
    snapshot.schema_version = 2;
    snapshot.fetched_at = DATE.into();
    snapshot.observations = vec![
        observation(&config.distributions[0], "latest"),
        observation(&config.distributions[0], "next"),
    ];

    (config, snapshot)
}

fn observation(binding: &Distribution, selector: &str) -> Observation {
    Observation {
        distribution: binding.id.clone(),
        name: binding.members[0].name.clone(),
        selector: selector.into(),
        version: "1.0.0".into(),
        status: "live".into(),
        observed_at: DATE.into(),
        revalidated_at: None,
        fallback_until: None,
        authority: distribution_authority(binding),
        facts: ReleaseFacts::default(),
        verified: false,
    }
}

#[test]
fn same_member_across_channels_counts_once() {
    // Arrange
    let (config, snapshot) = fixture();
    let legacy = config
        .publications
        .iter()
        .map(|p| p.packages.len())
        .sum::<usize>();

    // Act
    let state = build_state(&config, &snapshot, DATE).unwrap();

    // Assert
    assert_eq!(state.schema, 4);
    assert_eq!(state.stats.package_count as usize, legacy + 1);
    assert_eq!(state.sections[0].rows.len(), 2);
    assert_eq!(state.stats.package_downloads, None);
    assert!(validate_state(&state).is_ok());
}

#[test]
fn order_and_clock_do_not_change_release_identity() {
    // Arrange
    let (config, mut snapshot) = fixture();
    let baseline = build_state(&config, &snapshot, DATE).unwrap();
    snapshot.observations.reverse();
    snapshot.observations[0].observed_at = "2026-09-30T00:00:00Z".into();

    // Act
    let next = build_state(&config, &snapshot, DATE).unwrap();

    // Assert
    assert_eq!(baseline.semantic_hash, next.semantic_hash);
    assert_eq!(baseline.sections, next.sections);
}

#[test]
fn changed_content_behind_a_tag_changes_history_identity() {
    // Arrange
    let (config, mut snapshot) = fixture();
    let baseline = build_state(&config, &snapshot, DATE).unwrap();
    snapshot.observations[0].facts.digest = Some("sha256:0123".into());

    // Act
    let next = build_state(&config, &snapshot, DATE).unwrap();

    // Assert
    assert_ne!(baseline.semantic_hash, next.semantic_hash);
}

#[test]
fn changed_policy_never_inherits_a_live_release() {
    // Arrange
    let (mut config, snapshot) = fixture();
    config.distributions[0].members[0].selectors = vec!["next".into()];

    // Act
    let state = build_state(&config, &snapshot, DATE).unwrap();

    // Assert
    assert_eq!(state.sections[0].count, 0);
    assert_eq!(state.sections[0].rows[0].status, "missing");
}

#[test]
fn aliases_collide_only_within_the_same_provider() {
    // Arrange
    let (mut config, _) = fixture();
    let d = &mut config.distributions[0];
    d.provider = Provider::PyPi;
    d.members = ["Example.Tools", "example_tools"]
        .map(|s| DistributionMember {
            name: s.into(),
            ..Default::default()
        })
        .to_vec();

    // Act
    let result = validate_config(&config);

    // Assert
    assert!(result.unwrap_err().to_string().contains("duplicate"));
}

#[test]
fn verified_flag_alone_never_proves_ownership() {
    // Arrange
    let (config, mut snapshot) = fixture();
    snapshot.observations[0].verified = true;

    // Act
    let result = build_state(&config, &snapshot, DATE);

    // Assert
    assert!(result.unwrap_err().to_string().contains("observation"));
}

#[test]
fn closed_chain_reaches_the_only_active_identity() {
    // Arrange
    let (mut config, _) = fixture();
    config.distributions[0].transitions = serde_json::from_str(
        r#"[
        {"kind":"rename","from":["a"],"to":["b"]},
        {"kind":"split","from":["b"],"to":["c","d"]},
        {"kind":"merge","from":["c","d"],"to":["@sample/button"]}
    ]"#,
    )
    .unwrap();

    // Act
    let result = validate_config(&config);

    // Assert
    assert!(result.is_ok());
}

#[test]
fn disconnected_cycles_and_unknown_successors_fail() {
    // Arrange
    let (mut config, _) = fixture();
    let candidates = [
        r#"[{"kind":"rename","from":["a"],"to":["a"]}]"#,
        r#"[{"kind":"rename","from":["a"],"to":["b"]},{"kind":"rename","from":["b"],"to":["a"]}]"#,
        r#"[{"kind":"rename","from":["a"],"to":["b"]}]"#,
    ];

    // Act
    let errors = candidates.map(|s| {
        config.distributions[0].transitions = serde_json::from_str(s).unwrap();

        validate_config(&config).unwrap_err().to_string()
    });

    // Assert
    assert!(errors.iter().all(|s| s.contains("successor")));
}

#[test]
fn fallback_expires_at_exactly_thirty_six_hours() {
    // Arrange
    let (_, mut snapshot) = fixture();
    let item = &mut snapshot.observations[0];
    item.status = "fallback".into();
    let times = [
        "2026-10-02T11:59:59Z",
        "2026-10-02T12:00:00Z",
        "2026-10-02T12:00:01Z",
    ];

    // Act
    let eligibility = times.map(|at| evidence::chronology(item, at));

    // Assert
    assert_eq!(eligibility, [true, false, false]);
}

#[test]
fn registry_references_cannot_override_the_bound_version_or_create_cycles() {
    // Arrange
    let (mut config, mut snapshot) = fixture();
    let mut registry = config.distributions[0].clone();
    registry.provider = Provider::McpRegistry;
    registry.id = "directory".into();
    registry.members[0].name = "io.example/tool".into();
    registry.members[0].selectors.clear();
    let mut entry = observation(&registry, "latest");
    entry.facts.evidence = vec!["status:active".into(), String::new()];
    config.distributions.push(registry);
    snapshot.observations.push(entry);
    let references = [
        "npm|@sample/button|1.0.0|",
        "npm|@sample/button|2.0.0|",
        "npm|absent|2.0.0|",
        "mcp-registry|io.example/tool|1.0.0|",
    ];

    // Act
    let outcomes = references.map(|reference| {
        snapshot.observations[2].facts.evidence[1] = format!("ref|{reference}");

        evidence::references(&config, &snapshot)
    });

    // Assert
    assert_eq!(outcomes, [true, true, true, false]);
}

#[test]
fn documentation_binds_the_two_sections_to_one_organization_project() {
    // Arrange
    let example = include_str!("../../../../docs/families.md")
        .split_once("```toml\n")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0;
    let base = include_str!("../../fixtures/earlier/organization.toml").replacen(
        "schema_version = 1",
        "schema_version = 2",
        1,
    );

    // Act
    let manifest = crate::parse_organization(&format!("{base}\n{example}")).unwrap();

    // Assert
    assert_eq!(manifest.distributions.len(), 2);
    assert!(
        manifest
            .distributions
            .iter()
            .all(|d| d.project.as_deref() == Some("database"))
    );
}

fn registry_fixture(
    provider: Provider,
    name: &str,
    version: &str,
    digest: &str,
    reference: &str,
) -> (Config, Snapshot) {
    let (mut config, mut snapshot) = fixture();
    let target = &mut config.distributions[0];
    target.members[0].name = name.into();
    target.members[0].selectors = vec!["latest".into()];
    target.provider = provider;

    let mut entry = observation(target, "latest");
    entry.version = version.into();
    entry.facts.digest = Some(digest.into());

    let mut directory = target.clone();
    directory.provider = Provider::McpRegistry;
    directory.id = "directory".into();
    directory.members[0].name = "org.example/kit".into();

    let mut server = observation(&directory, "latest");
    server.facts.evidence = vec!["status:active".into(), format!("ref|{reference}")];
    config.distributions.push(directory);
    snapshot.observations = vec![entry, server];

    (config, snapshot)
}

#[test]
fn registry_skew_keeps_live_and_fallback_lifecycles_independent() {
    // Arrange
    let (config, snapshot) = registry_fixture(
        Provider::PyPi,
        "example-kit",
        "2.0.0",
        &format!("sha256:{}", "a".repeat(64)),
        &format!("pypi|example-kit|1.0.0|sha256:{}", "b".repeat(64)),
    );

    let cases = [0, 1].map(|fallback| {
        let mut capture = snapshot.clone();
        let server = &mut capture.observations[1];
        server.facts.deprecated = true;
        server.facts.evidence[0] = "status:deprecated".into();

        let prior = &mut capture.observations[fallback];
        prior.status = "fallback".into();
        prior.observed_at = "2026-09-30T00:00:00Z".into();

        capture
    });

    // Act
    let states = cases.map(|capture| build_state(&config, &capture, DATE).unwrap());

    // Assert
    for (state, statuses) in states
        .iter()
        .zip([["fallback", "live"], ["live", "fallback"]])
    {
        let package = &state.sections[0].rows[0];
        let server = &state.sections[1].rows[0];
        assert_eq!([package.status.as_str(), server.status.as_str()], statuses);
        assert!(server.deprecated);
        assert!(!package.deprecated);
        assert_eq!(package.version, "2.0.0");
        assert_eq!(server.version, "1.0.0");
        assert_eq!(state.sections.len(), 2);
    }
}

#[test]
fn registry_reference_does_not_compare_distinct_digest_algorithms() {
    // Arrange
    let (config, snapshot) = registry_fixture(
        Provider::Npm,
        "@sample/button",
        "1.0.0",
        &format!("sha512-{}==", "A".repeat(86)),
        &format!("npm|@sample/button|1.0.0|sha256:{}", "a".repeat(64)),
    );

    // Act
    let state = build_state(&config, &snapshot, DATE).unwrap();

    // Assert
    assert_eq!(state.sections.len(), 2);
    assert!(!state.sections[1].rows[0].verified);
}

#[test]
fn registry_reference_does_not_infer_the_version_behind_an_image_tag() {
    // Arrange
    let (config, snapshot) = registry_fixture(
        Provider::DockerHub,
        "example/kit",
        "latest",
        &format!("sha256:{}", "a".repeat(64)),
        "docker-hub|example/kit|1.2.3|",
    );

    // Act
    let state = build_state(&config, &snapshot, DATE).unwrap();

    // Assert
    assert_eq!(state.sections[0].rows[0].version, "latest");
    assert_eq!(state.sections[1].rows[0].version, "1.0.0");
}

#[test]
fn registry_replay_rejects_a_conflicting_digest_for_the_same_image_tag() {
    // Arrange
    let (config, snapshot) = registry_fixture(
        Provider::DockerHub,
        "example/kit",
        "latest",
        &format!("sha256:{}", "a".repeat(64)),
        &format!("docker-hub|example/kit|latest|sha256:{}", "b".repeat(64)),
    );

    // Act
    let result = build_state(&config, &snapshot, DATE);

    // Assert
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("conflicting registry reference")
    );
}

#[test]
fn section_capacity_is_independent_of_the_member_count() {
    // Arrange
    let (base, _) = fixture();
    let cases = [511, 512, 513].map(|count| {
        let mut config = base.clone();
        let prototype = &base.distributions[0];

        config.distributions = (0..count)
            .map(|index| {
                let mut binding = prototype.clone();
                binding.id = format!("ui-{index}");
                binding.members[0].name = format!("@sample/button-{index}");

                binding
            })
            .collect();

        config
    });

    // Act
    let [below, limit, above] = cases.each_ref().map(validate_config);

    // Assert
    assert!(below.is_ok());
    assert!(limit.is_ok());
    assert!(above.unwrap_err().to_string().contains("section capacity"));
}

/// Keep root-only Go hosts distinct from names that require an MCP server path.
#[test]
fn provider_identity_allows_go_module_roots_only_on_valid_hosts() {
    // Arrange
    let names = [
        "gotest.tools",
        "gotest.tools/Lib",
        "gotest",
        "Gotest.tools",
        "go..tools",
        "-go.tools",
        "go_test.tools",
        "gotest.tools/",
        "gotest.tools/../demo",
    ];

    // Act
    let results = names.map(|name| Provider::GoModules.canonical(name));

    // Assert
    assert_eq!(
        results,
        [
            Some("gotest.tools".into()),
            Some("gotest.tools/Lib".into()),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        ]
    );
}

#[test]
fn go_links_preserve_tildes_outside_windows_short_names() {
    // Arrange
    let names = [
        "git.sr.ht/~sbinet/gg",
        "example.org/~123abc/Lib~",
        "example.org/a~12~x/release.go~1",
    ];

    // Act
    let links = names.map(|name| Provider::GoModules.destination(name, "v2.0.0+incompatible"));

    // Assert
    assert_eq!(
        links,
        names.map(|name| Some(format!("https://pkg.go.dev/{name}@v2.0.0%2Bincompatible")))
    );
}

#[test]
fn go_links_reject_short_names_and_invalid_tilde_placement() {
    // Arrange
    let names = [
        "git.sr.ht/~1/gg",
        "git.sr.ht/~abc~123.ext/gg",
        "git.sr.ht/~user./gg",
        "git.sr.ht/.~user/gg",
        "git.sr.ht/%7Esbinet/gg",
        "git~test.sr.ht/user/gg",
    ];

    // Act
    let links = names.map(|name| Provider::GoModules.destination(name, "v1.0.0"));

    // Assert
    assert!(links.iter().all(Option::is_none));
}

#[test]
fn provider_identity_keeps_the_mcp_path_mandatory() {
    // Arrange
    let name = "gotest.tools";

    // Act
    let result = Provider::McpRegistry.canonical(name);

    // Assert
    assert_eq!(result, None);
}

#[test]
fn provider_identity_preserves_homebrew_tokens_in_exact_links() {
    // Arrange
    let names = [
        "formula/python@3.12",
        "formula/libsigc++",
        "formula/libsigc++@2",
        "cask/temurin@17",
    ];

    // Act
    let links = names.map(|name| Provider::Homebrew.destination(name, "1.0,2"));

    // Assert
    assert_eq!(
        links,
        names.map(|name| Some(format!("https://formulae.brew.sh/{name}")))
    );
}

#[test]
fn provider_identity_rejects_malformed_homebrew_tokens() {
    // Arrange
    let names = [
        "FORMULA/demo",
        "formula/../demo",
        "formula/demo%2fother",
        "formula/demo@",
        "formula/demo@@beta",
        "cask/@beta",
        "cask/..",
        "cask/demo@beta/other",
        "cask/demo?query",
        "repo/demo+",
    ];

    // Act
    let results = names.map(|name| Provider::Homebrew.canonical(name));

    // Assert
    assert!(results.iter().all(Option::is_none));
}

/// A full compound pin can be much longer than a release tag in other registries.
fn homebrew_pin(version: &str) -> (Config, Snapshot) {
    let (mut config, mut snapshot) = fixture();
    let binding = &mut config.distributions[0];
    binding.provider = Provider::Homebrew;
    binding.members[0].name = "cask/example".into();
    binding.members[0].selectors = vec![version.into()];

    let mut entry = observation(binding, version);
    entry.version = version.into();
    snapshot.observations = vec![entry];

    (config, snapshot)
}

#[test]
fn homebrew_pin_survives_projection_and_detached_validation_at_the_bound() {
    // Arrange
    let version = format!("1,{}", "a".repeat(254));
    let (config, snapshot) = homebrew_pin(&version);

    // Act
    let state = build_state(&config, &snapshot, DATE).unwrap();

    // Assert
    let row = &state.sections[0].rows[0];
    assert_eq!(row.selector, version);
    assert_eq!(row.version, version);
    assert_eq!(
        row.url.as_deref(),
        Some("https://formulae.brew.sh/cask/example")
    );
    assert!(validate_state(&state).is_ok());
}

#[test]
fn homebrew_pin_rejects_oversized_authored_versions() {
    // Arrange
    let (config, _) = homebrew_pin(&"a".repeat(257));

    // Act
    let result = validate_config(&config);

    // Assert
    assert!(result.unwrap_err().to_string().contains("selector"));
}

#[test]
fn homebrew_pin_rejects_oversized_observed_versions() {
    // Arrange
    let (config, mut snapshot) = homebrew_pin("latest");
    snapshot.observations[0].version = "a".repeat(257);

    // Act
    let result = build_state(&config, &snapshot, DATE);

    // Assert
    assert!(result.is_err());
}

#[test]
fn homebrew_pin_keeps_the_original_limit_for_other_providers() {
    // Arrange
    let version = "a".repeat(129);

    // Act
    let destination = Provider::GitHubReleases.destination("sample/repo", &version);

    // Assert
    assert_eq!(destination, None);
}

#[test]
fn summary_project_and_counters_reach_the_section() {
    // Arrange
    let (mut config, mut snapshot) = fixture();
    let project = config
        .projects
        .iter()
        .find(|item| item.visibility == crate::Visibility::Public)
        .unwrap()
        .clone();
    let metric = PublicationMetric {
        kind: "downloads".into(),
        period: "last-week".into(),
        value: 12,
    };
    config.distributions[0].domain = project.domain;
    config.distributions[0].project = Some(project.id.clone());
    config.distributions[0].members[0].summary = "Accessible button".into();

    for item in &mut snapshot.observations {
        item.authority = distribution_authority(&config.distributions[0]);
    }
    snapshot.observations[0].facts.metrics = vec![metric.clone()];

    // Act
    let mut state = build_state(&config, &snapshot, DATE).unwrap();

    // Assert
    assert_eq!(
        state.sections[0].project.as_deref(),
        Some(project.id.as_str())
    );
    assert!(
        state.sections[0]
            .rows
            .iter()
            .all(|row| row.summary == "Accessible button")
    );
    assert_eq!(state.sections[0].rows[0].metrics, [metric]);
    assert!(state.sections[0].rows[1].metrics.is_empty());
    assert!(validate_state(&state).is_ok());

    state.sections[0].rows[1].summary = "Other".into();
    assert!(validate_state(&state).is_err());

    state.sections[0].rows[1].summary = "Accessible button".into();
    state.sections[0].project = Some("absent".into());
    assert!(validate_state(&state).is_err());
}

#[test]
fn sections_follow_the_display_order() {
    // Arrange
    let (mut config, mut snapshot) = fixture();
    let mut second = config.distributions[0].clone();
    second.id = "second".into();
    for member in &mut second.members {
        member.name = format!("{}-second", member.name);
    }
    config.distributions.push(second);
    snapshot.observations.clear();
    let ids = |config: &crate::Config| {
        let state = build_state(config, &snapshot, DATE).unwrap();

        state
            .sections
            .iter()
            .map(|section| section.id.clone())
            .collect::<Vec<_>>()
    };
    let first = config.distributions[0].id.clone();

    // Act
    let declared = ids(&config);
    config.presentation.order.release_lines = vec!["section:second".into()];
    let ordered = ids(&config);

    // Assert
    assert_eq!(declared, [first.clone(), "second".into()]);
    assert_eq!(ordered, ["second".into(), first]);
}

#[test]
fn unused_section_fields_are_absent_from_the_state() {
    // Arrange
    let (config, snapshot) = fixture();

    // Act
    let state = build_state(&config, &snapshot, DATE).unwrap();
    let section = serde_json::to_value(&state.sections[0]).unwrap();

    // Assert
    assert!(section.get("project").is_none());
    assert_eq!(section["rows"][0].as_object().unwrap().len(), 9);
}
