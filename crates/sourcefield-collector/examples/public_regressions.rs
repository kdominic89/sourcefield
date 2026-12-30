//! Run manually with `cargo run -p sourcefield-collector --example public_regressions`.
//! Exercise large npm histories and legacy PyPI files without credentials or publication.

use std::error::Error;

use sourcefield_collector::collect_distributions;
use sourcefield_core::{
    Config, Distribution, DistributionMember, Provider, Snapshot, SnapshotMode, build_state,
    load_config, validate_config, validate_state,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const NPM: [&str; 5] = ["react", "typescript", "next", "vite", "@types/node"];

// Historical pins remain independent controls even when a new release moves latest.
const PYPI: [(&str, &str); 18] = [
    ("aiohttp", "3.7.4.post0"),
    ("awswrangler", "3.19.0"),
    ("openpyxl", "3.1.5"),
    ("semver", "3.0.2"),
    ("celery", "3.1.26-1"),
    ("cffi", "1.17.1"),
    ("fabric", "3.2.2"),
    ("pyzmq", "26.2.0"),
    ("scapy", "2.6.1"),
    ("numpy", "1.26.4"),
    ("setuptools", "68.2.2"),
    ("pydantic-core", "2.41.5"),
    ("pillow", "10.4.0"),
    ("urllib3", "2.2.3"),
    ("pytz", "2024.2"),
    ("docutils", "0.21.2"),
    ("paramiko", "3.5.0"),
    ("requests", "2.32.3"),
];

/// Bind the regression samples to the example profile without collecting its account.
fn distribution(provider: Provider, members: Vec<DistributionMember>) -> Distribution {
    Distribution {
        id: provider.as_str().into(),
        provider,
        label: provider.label().into(),
        family: provider.as_str().into(),
        domain: "personal".into(),
        project: None,
        source: "public".into(),
        layout: Default::default(),
        members,
        enabled: true,
        transitions: vec![],
        manifest: None,
    }
}

/// Derive the public detail URL independently of the production destination builder.
fn expected_url(provider: Provider, name: &str, version: &str) -> String {
    let path = version.replace('+', "%2B").replace('!', "%21");

    match provider {
        Provider::Npm => format!("https://www.npmjs.com/package/{name}/v/{path}"),
        Provider::PyPi => format!("https://pypi.org/project/{name}/{path}/"),
        _ => unreachable!("only npm and PyPI are configured"),
    }
}

/// Require a live selection even on the second acquisition with prior observations.
async fn check(config: &Config, previous: &Snapshot) -> Result<Snapshot> {
    let now = OffsetDateTime::now_utc().format(&Rfc3339)?;
    let mut snapshot = Snapshot {
        schema_version: 2,
        fetched_at: now.clone(),
        ..Snapshot::default()
    };

    collect_distributions(config, &mut snapshot, previous, true, None).await?;

    let state = build_state(config, &snapshot, &now)?;
    validate_state(&state)?;

    assert_eq!(snapshot.mode, SnapshotMode::Live);
    assert_eq!(state.sections.len(), config.distributions.len());

    println!("Strict refresh {now}");

    for (binding, section) in config.distributions.iter().zip(&state.sections) {
        assert_eq!(section.provider, binding.provider);
        assert_eq!(section.count, binding.members.len());

        let mut rows = section.rows.iter();

        for member in &binding.members {
            for selector in &member.selectors {
                let row = rows.next().ok_or("missing release row")?;

                assert_eq!(row.name, member.name);
                assert_eq!(row.selector, *selector);
                assert_eq!(row.status, "live");
                assert!(!row.version.is_empty());

                if selector != "latest" {
                    assert_eq!(row.version, *selector);
                }

                let url = expected_url(binding.provider, &member.name, &row.version);
                assert_eq!(row.url.as_ref(), Some(&url));
                println!("{} {selector} {}", member.name, row.version);
            }
        }

        assert!(rows.next().is_none());
    }

    Ok(snapshot)
}

/// Verify a cold refresh and a repeat against the same selection policy.
async fn check_twice(config: &Config) -> Result<()> {
    validate_config(config)?;

    let first = check(config, &Snapshot::default()).await?;

    check(config, &first).await?;

    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let mut config = load_config(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../config/profile.toml"
    ))?;

    config.version = 2;

    let npm = NPM
        .into_iter()
        .map(|name| DistributionMember {
            name: name.into(),
            selectors: vec!["latest".into()],
            ..Default::default()
        })
        .collect();

    let pypi = |target: Option<&str>| {
        PYPI.into_iter()
            .map(|(name, pin)| DistributionMember {
                name: name.into(),
                selectors: vec!["latest".into(), pin.into()],
                target: target.map(str::to_owned),
                ..Default::default()
            })
            .collect()
    };

    config.distributions = vec![
        distribution(Provider::Npm, npm),
        distribution(Provider::PyPi, pypi(None)),
    ];

    check_twice(&config).await?;

    // A target activates Requires-Python and wheel filtering. Start fresh so
    // untargeted observations cannot conceal a failure in this second pass.
    config.distributions = vec![distribution(Provider::PyPi, pypi(Some("3.12")))];

    println!("Python target 3.12");
    check_twice(&config).await
}
