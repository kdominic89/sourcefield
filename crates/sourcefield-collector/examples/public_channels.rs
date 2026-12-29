//! Explicit live qualification, separate from deterministic tests. No output files are written.
//!
//! Run `cargo run -p sourcefield-collector --example public_channels -- ghcr docker-hub`.
//! Without arguments this reads the public examples for the 16 direct providers.
//! Use `--profile PATH` for authorized bindings including signed Marketplace or WinGet reports.

use std::{env, error::Error};

use sourcefield_collector::collect_distributions;
use sourcefield_core::{
    Config, Distribution, DistributionMember, Provider, SectionMode, Snapshot, build_state,
    load_config, render_sections_readme, validate_config, validate_state,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Opt in to a fixed public inventory. Never mix sample identifiers with a supplied profile.
fn examples(requested: &[String]) -> Result<Config> {
    use Provider::*;

    let cases = [
        (NuGet, "Newtonsoft.Json", "13.0.3", None),
        (Npm, "@npmcli/package-json", "latest", None),
        (CratesIo, "serde", "1.0.228", None),
        (PyPi, "requests", "2.32.3", Some("3.11")),
        (GoModules, "golang.org/x/text", "v0.23.0", None),
        (Packagist, "psr/log", "3.0.2", None),
        (Hex, "jason", "1.4.4", None),
        (Opam, "fmt", "0.9.0", None),
        (LuaRocks, "leafo/base58", "1.1.0-1", Some("5.4")),
        (
            MavenCentral,
            "org.apache.commons:commons-lang3",
            "3.17.0",
            Some("jar:sources"),
        ),
        (GitHubReleases, "cli/cli", "v2.70.0", None),
        (
            GitHubContainerRegistry,
            "github/github-mcp-server",
            "2.4.2",
            Some("linux/amd64"),
        ),
        (DockerHub, "library/busybox", "1.36.1", Some("linux/amd64")),
        (OpenVsx, "redhat.java", "1.49.0", Some("linux-x64")),
        (Homebrew, "formula/wget", "latest", None),
        (
            McpRegistry,
            "io.github.github/github-mcp-server",
            "2.4.2",
            None,
        ),
    ];

    if requested
        .iter()
        .any(|name| !cases.iter().any(|(p, ..)| name == p.as_str()))
    {
        return Err("unknown example or report-only provider".into());
    }

    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../config/profile.toml");
    let mut config = load_config(path)?;
    config.version = 2;
    config.distributions.clear();

    for (provider, name, selector, target) in cases {
        let id = provider.as_str();
        if !requested.is_empty() && !requested.iter().any(|key| key == id) {
            continue;
        }

        config.distributions.push(Distribution {
            id: id.into(),
            provider,
            label: provider.label().into(),
            family: id.into(),
            domain: "personal".into(),
            project: None,
            source: "public".into(),
            layout: SectionMode::Auto,
            members: vec![DistributionMember {
                name: name.into(),
                selectors: vec![selector.into()],
                target: target.map(str::to_owned),
                ..Default::default()
            }],
            enabled: true,
            transitions: vec![],
            manifest: None,
        });
    }

    Ok(config)
}

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let config = match args.as_slice() {
        [flag, path] if flag == "--profile" => load_config(path)?,
        _ => examples(&args)?,
    };
    validate_config(&config)?;

    let now = OffsetDateTime::now_utc().format(&Rfc3339)?;
    let mut snapshot = Snapshot {
        schema_version: 2,
        fetched_at: now.clone(),
        ..Snapshot::default()
    };

    collect_distributions(&config, &mut snapshot, &Snapshot::default(), false, None).await?;

    for observation in &snapshot.observations {
        println!("{}", serde_json::to_string(observation)?);
    }

    let state = build_state(&config, &snapshot, &now)?;
    validate_state(&state)?;

    let locked = serde_json::from_slice(&serde_json::to_vec(&snapshot)?)?;
    let replay = build_state(&config, &locked, &now)?;
    validate_state(&replay)?;

    if serde_json::to_vec(&state)? != serde_json::to_vec(&replay)?
        || render_sections_readme(&config, &state.sections)
            != render_sections_readme(&config, &replay.sections)
    {
        return Err("state or README drift after snapshot round trip".into());
    }

    eprintln!("State and section README replay agree.");
    if snapshot.observations.is_empty() || snapshot.observations.iter().any(|o| o.status != "live")
    {
        return Err("incomplete public evidence".into());
    }

    Ok(())
}
