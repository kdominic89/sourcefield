//! Collect, validate, and publish reproducible profile artifacts.
#![forbid(unsafe_code)]

mod diagnostics;
mod extract;
mod history;
mod imports;
mod modes;
mod observations;
mod polling;
mod runtime;
mod settings;

use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use clap::{Parser, Subcommand};
use diagnostics::require_live;
use modes::ExecutionMode;
use serde::{Deserialize, Serialize};
use sha2::Digest;
use sourcefield_collector::Collector;
use sourcefield_core::{
    HistoryLimitReached, HistoryRetention, ProfileState, Snapshot, SnapshotMode,
    build_prepared_state, build_state, expanded_config, load_profile, prepare_profile,
    render_project_readme, render_sections_readme, restore_package_cache, validate_config,
    validate_state,
};
use sourcefield_render::{PreparedPresentation, Theme, render_svg};
use sourcefield_workspace::{
    HistoryEntry, HistoryIndex, Transaction, file_sha256, validate_readme_sections,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

#[derive(Debug, Parser)]
#[command(name = "sourcefield")]
#[command(about = "Generate a deterministic GitHub profile topology")]
#[command(version)]
struct Cli {
    /// Consumer root; all managed output paths must stay beneath it.
    #[arg(long, global = true, default_value = ".")]
    root: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Collect configured public signals, analyze the topology and render all assets.
    Generate {
        #[arg(long, default_value = "config/profile.toml")]
        config: PathBuf,
        #[arg(long, default_value = "config/offline-snapshot.json")]
        fallback_snapshot: PathBuf,
        #[arg(long, default_value = "assets")]
        assets: PathBuf,
        #[arg(long, default_value = "docs")]
        docs: PathBuf,
        /// Explicit README destination; omitted for isolated generation.
        #[arg(long)]
        readme: Vec<PathBuf>,
        #[arg(long)]
        offline: bool,
        #[arg(long)]
        strict_live: bool,
        #[arg(long)]
        private_counts: bool,
        #[arg(long)]
        no_history: bool,
        /// Replay captured configuration and observations without remote access.
        #[arg(long)]
        locked: bool,
        /// Verified runtime bundle that matches this generator.
        #[arg(long)]
        runtime: Option<PathBuf>,
        /// Explicitly adopt existing generated files during the one-time transition.
        #[arg(long)]
        adopt_existing: bool,
    },
    /// Separate canonical organization facts while retaining approved layout overrides.
    ExtractOrganization {
        #[arg(long)]
        config: PathBuf,
        /// Root-relative captured inputs and layout directory, retained beneath the export.
        #[arg(long, default_value = "assets")]
        assets: PathBuf,
        #[arg(long)]
        organization: String,
        #[arg(long)]
        destination: PathBuf,
    },
    /// Convert legacy consumer inputs into a separate directory without changing originals.
    Migrate {
        #[arg(long)]
        source: PathBuf,
        #[arg(long)]
        destination: PathBuf,
        #[arg(long, value_parser = ["personal", "organization"])]
        variant: String,
    },
    /// Add earlier published states from the repository's Git history to the profile history.
    ImportHistory {
        #[arg(long, default_value = "config/profile.toml")]
        config: PathBuf,
        #[arg(long, default_value = "docs")]
        docs: PathBuf,
    },
    /// Restore an interrupted candidate from its journal after explicit lock release.
    Recover {
        /// Exact abandoned lock token; use only after confirming its writer has stopped.
        #[arg(long)]
        abandoned_lock_token: Option<String>,
    },
    /// Inspect the configuration.
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
    /// Validate configuration, semantic state and generated SVG assets.
    Validate {
        #[arg(long, default_value = "config/profile.toml")]
        config: PathBuf,
        #[arg(long, default_value = "assets/profile-state.json")]
        state: PathBuf,
        #[arg(long, default_value = "assets")]
        assets: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
enum ConfigCommand {
    /// List every effective value and whether it is set, derived or a default.
    Show {
        #[arg(long, default_value = "config/profile.toml")]
        config: PathBuf,
        /// Directory with the captured imports of the last generation.
        #[arg(long, default_value = "assets")]
        assets: PathBuf,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let root = sourcefield_workspace::checked_workspace_root(&cli.root)
        .context("resolve consumer root")?;

    match cli.command {
        Command::Generate {
            config,
            fallback_snapshot,
            assets,
            docs,
            offline,
            strict_live,
            private_counts,
            no_history,
            readme,
            locked,
            runtime,
            adopt_existing,
        } => {
            let config = root.join(config);
            let fallback_snapshot = root.join(fallback_snapshot);
            let assets = root.join(assets);
            let docs = root.join(docs);
            let readme = readme
                .iter()
                .map(|path| root.join(path))
                .collect::<Vec<_>>();

            generate(GenerateOptions {
                root: &root,
                locked,
                runtime: runtime.as_deref(),
                adopt_existing,
                config_path: &config,
                fallback_snapshot_path: &fallback_snapshot,
                assets_dir: &assets,
                docs_dir: &docs,
                readme_paths: &readme,
                offline,
                strict_live,
                private_counts,
                no_history,
            })
            .await
        }

        Command::ExtractOrganization {
            config,
            assets,
            organization,
            destination,
        } => {
            extract::export_from_path(
                &root,
                &root.join(config),
                &root.join(assets),
                &organization,
                &root.join(destination),
            )
            .await
        }

        Command::Migrate {
            source,
            destination,
            variant,
        } => migrate(&source, &destination, &variant),

        Command::ImportHistory { config, docs } => history::import(&history::ImportOptions {
            root: &root,
            config: &root.join(config),
            docs: &history::docs_path(&root, &docs)?,
        }),

        Command::Recover {
            abandoned_lock_token,
        } => {
            if let Some(token) = abandoned_lock_token {
                sourcefield_workspace::release_abandoned_lock(&root, &token)?;
            }

            sourcefield_workspace::recover(&root)
        }

        Command::Config {
            command: ConfigCommand::Show { config, assets },
        } => settings::show(&root.join(config), &root.join(assets)).await,

        Command::Validate {
            config,
            state,
            assets,
        } => validate(&root.join(config), &root.join(state), &root.join(assets)).await,
    }
}

/// Explicit generation policy replaces positional Boolean arguments.
struct GenerateOptions<'a> {
    root: &'a Path,
    locked: bool,
    runtime: Option<&'a Path>,
    adopt_existing: bool,
    config_path: &'a Path,
    fallback_snapshot_path: &'a Path,
    assets_dir: &'a Path,
    docs_dir: &'a Path,
    readme_paths: &'a [PathBuf],
    offline: bool,
    strict_live: bool,
    private_counts: bool,
    no_history: bool,
}

/// Build, validate and promote one complete consumer candidate under an exclusive lock.
async fn generate(options: GenerateOptions<'_>) -> Result<()> {
    generate_with_collection(options, CollectionAccess::from_environment(), collect_live).await
}

/// Explicit collection access separates environment lookup from orchestration and test fixtures.
#[derive(Default)]
struct CollectionAccess {
    /// Local polling metadata is independent of the consumer artifact tree.
    poll_directory: Option<PathBuf>,
    /// Inject a fixed refresh boundary for deterministic outage tests.
    refresh_at: Option<OffsetDateTime>,
    /// Credential used only at fixed public GitHub origins.
    public_token: Option<String>,
    /// Credential required for newly authorized private aggregate observations.
    profile_token: Option<String>,
    /// Explicit process-level request, equivalent to the CLI/configuration opt-in.
    private_from_environment: bool,
}

impl CollectionAccess {
    /// Read credentials once; never serialize or log this resource bundle.
    fn from_environment() -> Self {
        Self {
            poll_directory: polling::PollCache::directory(),
            refresh_at: None,
            public_token: first_non_empty_env(&["GH_TOKEN", "GITHUB_TOKEN"]),
            profile_token: first_non_empty_env(&["PROFILE_TOKEN"]),
            private_from_environment: env_flag("SOURCEFIELD_PRIVATE_COUNTS"),
        }
    }
}

/// Construct the live transport only when the validated execution mode invokes its factory.
async fn collect_live(
    config: &sourcefield_core::Config,
    include_private: bool,
    token: Option<String>,
    profile_token: Option<String>,
    policy_cache: Option<&Snapshot>,
) -> Result<Snapshot> {
    let collector = Collector::new(token)
        .context("create public signal collector")?
        .with_private_token(profile_token);

    collector
        .collect_with_policy_cache(config, include_private, policy_cache)
        .await
        .context("collect configured sources")
}

/// Keep one orchestration path while allowing deterministic transport-boundary tests.
async fn generate_with_collection<F>(
    options: GenerateOptions<'_>,
    access: CollectionAccess,
    collect: F,
) -> Result<()>
where
    F: for<'a> AsyncFnOnce(
        &'a sourcefield_core::Config,
        bool,
        Option<String>,
        Option<String>,
        Option<&'a Snapshot>,
    ) -> Result<Snapshot>,
{
    let GenerateOptions {
        root,
        locked,
        runtime,
        adopt_existing,
        config_path,
        fallback_snapshot_path,
        assets_dir,
        docs_dir,
        readme_paths,
        offline,
        strict_live,
        private_counts,
        no_history,
    } = options;

    let mode = ExecutionMode::from_flags(offline, locked, strict_live)?;

    let assets_relative = relative_output(root, assets_dir)?;
    let docs_relative = relative_output(root, docs_dir)?;
    let mut transaction = Transaction::begin(root)?;

    // Recovery can restore replay inputs; verify and consume them under this same writer lock.
    let replay_snapshot = if mode.is_replay() {
        Some(verify_replay_inputs(config_path, assets_dir)?)
    } else {
        None
    };

    let authored = load_profile(config_path).context("load profile configuration")?;
    let previous =
        optional_json::<sourcefield_core::LayoutAssignments>(&assets_dir.join("layout.json"))?
            .unwrap_or_default();

    let captured =
        optional_json::<imports::ImportCapture>(&assets_dir.join("import-capture.json"))?;

    let token = access.public_token;
    let resolved = imports::resolve(
        &authored,
        imports::ResolveOptions {
            root: config_path
                .parent()
                .context("configuration directory missing")?,
            previous: &previous,
            captured: captured.as_ref(),
            mode,
            token: token.as_deref(),
        },
    )
    .await?;

    let config = if mode.is_replay() {
        let recorded: sourcefield_core::Config =
            read_json(&assets_dir.join("resolved-config.json"))?;

        if serde_json::to_value(&recorded)? != serde_json::to_value(&resolved.config)? {
            bail!("locked replay inputs resolve differently from the recorded configuration");
        }

        recorded
    } else {
        resolved.config
    };

    validate_config(&config).context("validate profile configuration")?;
    let source_path = assets_dir.join("source-snapshot.json");
    let mut published_capture = read_observation_capture(&source_path, mode.is_offline())
        .context("read last published observation capture")?;

    let poll_cache = access
        .poll_directory
        .filter(|_| !mode.is_offline())
        .map(|dir| polling::PollCache::for_source(dir, &source_path));

    if mode.permits_fallback()
        && let (Some(cache), Some(previous)) = (&poll_cache, &mut published_capture)
    {
        cache.restore(
            &source_path,
            &mut previous.snapshot,
            access.refresh_at.unwrap_or_else(OffsetDateTime::now_utc),
        );
    }

    let captured = if let Some(name) = replay_snapshot {
        std::borrow::Cow::Owned(
            read_json::<Snapshot>(&assets_dir.join(name))
                .context("load recorded effective observation snapshot")?,
        )
    } else if let Some(capture) = published_capture
        .as_ref()
        .filter(|_| !mode.is_offline() || fallback_snapshot_path == source_path)
    {
        std::borrow::Cow::Borrowed(&capture.snapshot)
    } else {
        let fallback = read_observation_capture(fallback_snapshot_path, false)
            .context("load captured observation snapshot")?
            .map(|capture| capture.snapshot);

        match fallback {
            Some(snapshot) => std::borrow::Cow::Owned(snapshot),
            None if !mode.is_offline() => std::borrow::Cow::Owned(Snapshot::default()),
            None => bail!(
                "load captured observation snapshot: selected offline capture is missing: {}",
                fallback_snapshot_path.display()
            ),
        }
    };

    let private_counts_requested = private_counts
        || access.private_from_environment
        || config.collection.collect_private_repository_count;

    let profile_token = access.profile_token;
    let include_private_counts = private_counts_requested && profile_token.is_some();
    let private_count_requested_without_token = private_counts_requested && profile_token.is_none();

    // WHY: Bound the complete collection, but keep distribution failures outside
    // legacy fallback so they cannot discard independent live observations.
    let mut snapshot = sourcefield_collector::within_acquisition_budget(async {
        // Only online substitutions expire. Replay always uses its recorded inputs and
        // individual providers evaluate their own timestamps independently.
        let unavailable = Snapshot::default();
        let fallback = if mode.permits_fallback()
            && !sourcefield_core::fallback_eligible(
                &captured,
                access.refresh_at.unwrap_or_else(OffsetDateTime::now_utc),
            ) {
            &unavailable
        } else {
            captured.as_ref()
        };

        let mut current = observations::acquire(mode, fallback, || async {
            let mut snapshot = collect(
                &config,
                include_private_counts,
                token.clone(),
                profile_token.clone(),
                mode.permits_fallback().then_some(captured.as_ref()),
            )
            .await?;

            if mode.permits_fallback() {
                restore_package_cache(&mut snapshot, &captured, &config);
            }

            Ok(snapshot)
        })
        .await?;

        if !mode.is_offline() {
            sourcefield_collector::collect_distributions(
                &config,
                &mut current,
                &captured,
                mode.is_strict(),
                token.as_deref(),
            )
            .await?;
        }

        Ok::<_, anyhow::Error>(current)
    })
    .await??;

    // Release the online input before preparing the independent publication candidate.
    drop(captured);

    if !mode.is_offline() {
        drop(published_capture.take());
    }

    // Replay consumes an already published, approved snapshot. Credentials only authorize
    // new collection; requiring them again would make offline reproduction nondeterministic.
    if !mode.is_replay() {
        apply_private_count_policy(
            &mut snapshot,
            private_counts_requested,
            profile_token.is_some(),
        );
    }

    if private_count_requested_without_token && !mode.is_replay() {
        observations::add_warning(&mut snapshot, observations::PRIVATE_COUNT_WARNING);
    }

    require_live(&config, &snapshot, mode.is_strict())?;

    // Keep diagnostics separate from the captured warnings that reject a
    // strict refresh. Never print a registry response or an authored name.
    if snapshot
        .observations
        .iter()
        .any(|row| sourcefield_collector::go_retractions_unchecked(&row.facts))
    {
        eprintln!("Warning: Go retractions unknown for one or more pins. See captured evidence.");
    }

    let generation_time = if mode.is_replay() {
        read_json::<ProfileState>(&assets_dir.join("profile-state.json"))?.generated_at
    } else if mode.is_offline() {
        "1970-01-01T00:00:00Z".to_string()
    } else {
        OffsetDateTime::now_utc().format(&Rfc3339)?
    };

    // Deeply nested vector commands spend more space on indentation than content.
    // Preserve the original readable encoding for every existing inset-only profile.
    let layered = config.icons.values().any(|icon| icon.is_full());
    let resolved_config_bytes = document_bytes(&config, layered)?;

    // Graph normalization sorts facts for stable hashes. README order belongs to the
    // authored composition.
    let project_readme = render_project_readme(&config);
    let prepared = prepare_profile(&config, &snapshot)?;

    // WHY: Scoping can downgrade an apparently live observation after an account switch.
    // Keep the earlier check so filtering cannot erase a diagnostic from a failed source.
    if prepared.snapshot().mode != snapshot.mode {
        require_live(&config, prepared.snapshot(), mode.is_strict())?;
    }

    let config = prepared.config();
    let snapshot = if mode.is_replay() {
        std::borrow::Cow::Borrowed(prepared.snapshot())
    } else {
        preserve_observation_time(
            prepared.snapshot(),
            &assets_dir.join("source-snapshot.json"),
        )?
    };

    let mut state =
        build_prepared_state(&prepared, generation_time).context("build semantic profile state")?;

    validate_state(&state).context("validate semantic profile state")?;

    preserve_generation_time(&mut state, &assets_dir.join("profile-state.json"))?;

    // Serialize once for both public copies and the optional new history entry.
    let state_bytes = document_bytes(&state, layered)?;

    // Validate the originals once here. The final check reads the independently staged bytes.
    let limit_reached = stage_history(
        &mut transaction,
        root,
        &docs_relative,
        (&state, &state_bytes),
        HistoryRetention::from_config(&config.collection)?,
        !no_history && !mode.is_offline() && state.mode == SnapshotMode::Live,
        adopt_existing,
    )?;

    // The profile must keep updating, so this is neither an error nor a state warning.
    if let Some(reached) = limit_reached {
        eprintln!(
            "Warning: {}",
            history::limit_message(reached, config.collection.history_limit)
        );
    }

    let package_readme = render_sections_readme(config, &state.sections);
    let prepared_readmes = readme_paths
        .iter()
        .map(|path| {
            let bytes = fs::read(path).context("read managed README")?;
            let expected = hex::encode(sha2::Sha256::digest(&bytes));
            let text = std::str::from_utf8(&bytes).context("README must be UTF-8")?;
            let updated = update_readme(text, &project_readme, &package_readme)?;

            Ok((relative_output(root, path)?, updated, expected))
        })
        .collect::<Result<Vec<_>>>()?;

    for directory in [&assets_relative, &docs_relative] {
        stage_generated(
            &mut transaction,
            root,
            &directory.join("profile-state.json"),
            &state_bytes,
            adopt_existing,
        )?;
    }

    drop(state_bytes);
    let render_snapshot_bytes = serde_json::to_vec_pretty(&snapshot)?;
    let source_snapshot_bytes = if mode.is_offline() {
        published_capture
            .as_ref()
            .map(|capture| capture.bytes.as_slice())
            .unwrap_or(&render_snapshot_bytes)
    } else {
        &render_snapshot_bytes
    };

    // A preview is an applied rendering input, not a replacement for the durable live capture.
    // Both roles must be staged because ownership cleanup removes every unstaged generated file.
    stage_generated(
        &mut transaction,
        root,
        &assets_relative.join("source-snapshot.json"),
        source_snapshot_bytes,
        adopt_existing,
    )?;
    stage_generated(
        &mut transaction,
        root,
        &assets_relative.join("render-snapshot.json"),
        &render_snapshot_bytes,
        adopt_existing,
    )?;
    stage_generated(
        &mut transaction,
        root,
        &assets_relative.join("resolved-config.json"),
        &resolved_config_bytes,
        adopt_existing,
    )?;
    stage_generated(
        &mut transaction,
        root,
        &assets_relative.join("import-capture.json"),
        &serde_json::to_vec_pretty(&resolved.capture)?,
        adopt_existing,
    )?;
    stage_generated(
        &mut transaction,
        root,
        &assets_relative.join("layout.json"),
        &serde_json::to_vec_pretty(&resolved.layout)?,
        adopt_existing,
    )?;

    let presentation = PreparedPresentation::new(&state);

    for (name, theme, motion) in [
        ("sourcefield.dark.svg", Theme::Dark, true),
        ("sourcefield.light.svg", Theme::Light, true),
        ("sourcefield.static.svg", Theme::Dark, false),
    ] {
        let svg = presentation.render(theme, motion);

        if svg.len() > 900_000 {
            bail!("generated SVG exceeds the 900 KB README asset budget");
        }

        stage_generated(
            &mut transaction,
            root,
            &assets_relative.join(name),
            svg.as_bytes(),
            adopt_existing,
        )?;
        stage_generated(
            &mut transaction,
            root,
            &docs_relative.join(name),
            svg.as_bytes(),
            adopt_existing,
        )?;
    }

    runtime::stage(
        &mut transaction,
        root,
        &docs_relative,
        runtime,
        adopt_existing,
        &state.profile,
    )?;
    stage_generated(
        &mut transaction,
        root,
        &docs_relative.join("build-meta.json"),
        &serde_json::to_vec_pretty(&BuildMeta::from_state(&state))?,
        adopt_existing,
    )?;

    for (path, content, expected) in prepared_readmes {
        transaction.stage_authored(path, content.as_bytes(), Some(&expected))?;
    }

    let candidate = transaction.candidate_dir().to_path_buf();
    let inputs = REPLAY_FILES
        .iter()
        .map(|name| {
            Ok((
                (*name).to_string(),
                file_sha256(candidate.join(&assets_relative).join(name))?,
            ))
        })
        .collect::<Result<BTreeMap<_, _>>>()?;

    let record = GenerationRecord {
        schema_version: if config.version == 2 || snapshot.schema_version == 2 {
            3
        } else {
            2
        },
        generator_version: env!("CARGO_PKG_VERSION").into(),
        source_revision: env!("SOURCEFIELD_SOURCE_COMMIT").into(),
        generator_fingerprint: env!("SOURCEFIELD_GENERATOR_FINGERPRINT").into(),
        authored_config_sha256: file_sha256(config_path)?,
        inputs,
    };

    stage_generated(
        &mut transaction,
        root,
        &assets_relative.join("generation-record.json"),
        &serde_json::to_vec_pretty(&record)?,
        adopt_existing,
    )?;
    validate(
        config_path,
        &candidate.join(&assets_relative).join("profile-state.json"),
        &candidate.join(&assets_relative),
    )
    .await?;
    load_history(&candidate.join(&docs_relative).join("history"))?;

    // Commit checks all staged and original digests immediately before preparing backups.
    let report = transaction.commit()?;

    // Only a committed, unchanged live poll may refresh local fallback eligibility.
    if matches!(snapshot, std::borrow::Cow::Owned(_))
        && let Some(cache) = poll_cache
    {
        cache.record(&record.inputs["source-snapshot.json"], prepared.snapshot());
    }

    println!(
        "Published {} files; removed {} previously owned files.",
        report.written, report.removed
    );
    println!("SOURCEFIELD {}", state.semantic_hash);
    println!("  mode:     {:?}", state.mode);
    println!("  nodes:    {}", state.nodes.len());
    println!("  edges:    {}", state.edges.len());
    println!("  packages: {}", state.stats.package_count);

    Ok(())
}

/// Reconstruct captured composition, semantic state and SVG bytes from current authored inputs.
/// Validation is offline and never treats an unrelated resolved configuration as authored truth.
async fn validate(config_path: &Path, state_path: &Path, assets_dir: &Path) -> Result<()> {
    let authored = load_profile(config_path).context("load profile configuration")?;
    let resolved_path = assets_dir.join("resolved-config.json");
    let mut snapshot_file = "source-snapshot.json";
    let config = if resolved_path.exists() {
        snapshot_file = verify_replay_inputs(config_path, assets_dir)
            .context("validate generation provenance")?;
        let previous = read_json(&assets_dir.join("layout.json"))?;
        let capture = read_json(&assets_dir.join("import-capture.json"))?;
        let resolved = imports::resolve(
            &authored,
            imports::ResolveOptions {
                root: config_path
                    .parent()
                    .context("configuration directory missing")?,
                previous: &previous,
                captured: Some(&capture),
                mode: ExecutionMode::LockedReplay,
                token: None,
            },
        )
        .await?;

        let recorded: sourcefield_core::Config = read_json(&resolved_path)?;

        if serde_json::to_value(&recorded)? != serde_json::to_value(&resolved.config)? {
            bail!("captured inputs resolve differently from the recorded configuration");
        }

        recorded
    } else {
        // Pre-capture direct-authored assets remain readable. Deleting one capture must not
        // downgrade validation.
        if !authored.settings().imports.is_empty()
            || [
                "generation-record.json",
                "import-capture.json",
                "layout.json",
                "render-snapshot.json",
            ]
            .iter()
            .any(|name| assets_dir.join(name).exists())
        {
            bail!("captured generation requires resolved configuration and its generation record");
        }

        authored.resolve(&mut [])?.0
    };

    validate_config(&config).context("validate profile configuration")?;
    let state = read_json::<ProfileState>(state_path).context("load semantic state")?;
    validate_state(&state).context("validate semantic state")?;
    if snapshot_file != "source-snapshot.json" {
        // The retained source is independently admitted even when the effective snapshot differs.
        read_observation_capture(&assets_dir.join("source-snapshot.json"), false)
            .context("load durable observation capture")?
            .context("durable observation capture is missing: source-snapshot.json")?;
    }

    let snapshot: Snapshot = read_json(&assets_dir.join(snapshot_file))
        .context("load recorded effective source inputs")?;

    let reconstructed = build_state(&config, &snapshot, state.generated_at.clone())?;
    if serde_json::to_value(&reconstructed)? != serde_json::to_value(&state)? {
        bail!("semantic state does not match configuration and recorded source inputs");
    }

    for name in [
        "sourcefield.dark.svg",
        "sourcefield.light.svg",
        "sourcefield.static.svg",
    ] {
        let path = assets_dir.join(name);
        let svg = fs::read_to_string(&path)
            .with_context(|| format!("read generated SVG {}", path.display()))?;

        let theme = if name == "sourcefield.light.svg" {
            Theme::Light
        } else {
            Theme::Dark
        };

        let motion = name != "sourcefield.static.svg";
        validate_svg(&svg, &state, theme, motion)?;
        if svg.len() > 900_000 {
            bail!("{} exceeds the 900 KB README asset budget", path.display());
        }
    }

    let expanded = expanded_config(&config, &snapshot);
    let configured_packages = expanded
        .publications
        .iter()
        .flat_map(|publication| publication.packages.iter())
        .map(|package| package.id.as_str())
        .collect::<BTreeSet<_>>();

    if configured_packages.len() + sourcefield_core::section_packages(&state.sections)
        != state.stats.package_count as usize
    {
        bail!("package count in state does not match configuration");
    }

    println!(
        "Validated {} nodes, {} edges and all generated SVG assets.",
        state.nodes.len(),
        state.edges.len()
    );

    Ok(())
}

/// Validate generated provenance, not arbitrary SVG via an incomplete payload denylist.
fn validate_svg(svg: &str, state: &ProfileState, theme: Theme, motion: bool) -> Result<()> {
    if svg != render_svg(state, theme, motion) {
        bail!("SVG differs from the canonical renderer for the validated state");
    }

    Ok(())
}

/// Clear even dated fallback counts unless both explicit intent and credentials are present.
fn apply_private_count_policy(snapshot: &mut Snapshot, requested: bool, token_present: bool) {
    if !requested || !token_present {
        snapshot.private_repository_count = None;
    }
}

/// Keep the original successful observation when a refresh changes only its timestamp.
///
/// This retains truthful capture provenance instead of claiming the old artifact was collected
/// again today. A changed value, source status, warning or mode always creates a new observation.
fn preserve_observation_time<'a>(
    snapshot: &'a Snapshot,
    path: &Path,
) -> Result<std::borrow::Cow<'a, Snapshot>> {
    if snapshot.mode != SnapshotMode::Live || !path.exists() {
        return Ok(std::borrow::Cow::Borrowed(snapshot));
    }

    let previous: Snapshot = read_json(path)?;
    if previous.mode != SnapshotMode::Live {
        return Ok(std::borrow::Cow::Borrowed(snapshot));
    }

    if polling::unchanged(snapshot, &previous) {
        return Ok(std::borrow::Cow::Owned(previous));
    }

    Ok(std::borrow::Cow::Borrowed(snapshot))
}

/// Preserve content timestamps when semantic inputs and observable provenance are unchanged.
fn preserve_generation_time(state: &mut ProfileState, path: &Path) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }

    let previous_json: serde_json::Value = read_json(path)?;
    match previous_json
        .get("schema_version")
        .and_then(serde_json::Value::as_u64)
    {
        Some(3 | 4) => {}
        _ => bail!("existing state has an unsupported or missing schema"),
    }

    let previous: ProfileState = serde_json::from_value(previous_json)
        .context("parse current-schema state before preserving its generation timestamp")?;

    validate_state(&previous).context("validate existing current-schema state")?;
    let mut candidate = state.clone();
    candidate.generated_at.clone_from(&previous.generated_at);
    if serde_json::to_value(&candidate)? == serde_json::to_value(&previous)? {
        state.generated_at = previous.generated_at;
    }

    Ok(())
}

/// Reject traversal, links, duplicate entries and inconsistent immutable archive metadata.
fn load_history(directory: &Path) -> Result<HistoryIndex> {
    if directory.is_symlink() {
        bail!("history directory must not be a symlink");
    }

    let path = directory.join("index.json");
    if path.is_symlink() {
        bail!("history index must not be a symlink");
    }

    if !path.try_exists()? {
        return Ok(HistoryIndex::default());
    }

    let index: HistoryIndex = read_json(&path)?;
    if !matches!(index.schema_version, 3 | 4)
        || index.states.len() > sourcefield_core::MAX_HISTORY_ENTRIES
    {
        bail!("unsupported history schema or excessive history entries");
    }

    let mut files = BTreeSet::new();

    for entry in &index.states {
        ensure!(
            matches!(
                (index.schema_version, entry.state_schema),
                (3, None) | (4, Some(3 | 4))
            ),
            "history entry schema mismatch"
        );
        validate_history_name(&entry.hash, &entry.file)?;

        // File names are canonical even when two hashes differ only in letter case.
        if !files.insert(&entry.file) {
            bail!("history contains duplicate hashes");
        }

        let archive = directory.join(&entry.file);
        if archive.is_symlink() {
            bail!("history archive must not be a symlink");
        }

        let state: ProfileState = read_json(&archive)?;
        validate_state(&state).context("validate archived semantic state")?;

        if !entry.matches(&state) {
            bail!("history metadata does not match archived state");
        }

        OffsetDateTime::parse(&entry.generated_at, &Rfc3339)
            .context("invalid archive timestamp")?;
    }

    history::load_timeline(directory, &index)?;

    Ok(index)
}

/// Identify a semantic hash in either the index or a previously owned archive name.
fn is_history_hash(value: &str) -> bool {
    value.len() == 16 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Require the immutable archive filename to match its semantic hash.
fn validate_history_name(hash: &str, file: &str) -> Result<()> {
    if !is_history_hash(hash) || file != format!("{}.json", hash.to_ascii_lowercase()) {
        bail!("invalid history hash or filename");
    }

    Ok(())
}

/// Resolve explicitly ordered credential sources without exposing their contents.
fn first_non_empty_env(names: &[&str]) -> Option<String> {
    names
        .iter()
        .find_map(|name| env::var(name).ok().filter(|value| !value.trim().is_empty()))
}

/// Read the supported affirmative spellings for an opt-in environment flag.
fn env_flag(name: &str) -> bool {
    env::var(name).is_ok_and(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

/// Deserialize only bounded, regular JSON input.
fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T> {
    if path.is_symlink() {
        bail!("JSON input must not be a symbolic link");
    }

    let file = fs::File::open(path).with_context(|| format!("read {}", path.display()))?;
    if !file.metadata()?.is_file() {
        bail!("JSON input must be a regular file");
    }

    sourcefield_io::read_json_bounded(file, 16 * 1024 * 1024)
        .with_context(|| format!("parse JSON file {}", path.display()))
}

/// Browser-visible build identity kept separate from captured observation time.
#[derive(Debug, Serialize)]
struct BuildMeta<'a> {
    generator_version: &'static str,
    source_revision: &'static str,
    generator_fingerprint: &'static str,
    generator: &'static str,
    semantic_hash: &'a str,
    generated_at: &'a str,
    mode: SnapshotMode,
    node_count: usize,
    edge_count: usize,
}

impl<'a> BuildMeta<'a> {
    /// Borrow already prepared state without cloning its strings.
    fn from_state(state: &'a ProfileState) -> Self {
        Self {
            generator_version: env!("CARGO_PKG_VERSION"),
            source_revision: env!("SOURCEFIELD_SOURCE_COMMIT"),
            generator_fingerprint: env!("SOURCEFIELD_GENERATOR_FINGERPRINT"),
            generator: "sourcefield-rust",
            semantic_hash: &state.semantic_hash,
            generated_at: &state.generated_at,
            mode: state.mode,
            node_count: state.nodes.len(),
            edge_count: state.edges.len(),
        }
    }
}

#[cfg(test)]
mod tests;

/// Require an explicit output beneath the consumer root, with no traversal or symlinks.
fn relative_output(root: &Path, path: &Path) -> Result<PathBuf> {
    let relative = path
        .strip_prefix(root)
        .context("output must remain inside the consumer root")?;

    if relative.as_os_str().is_empty()
        || relative
            .components()
            .any(|part| !matches!(part, std::path::Component::Normal(_)))
    {
        bail!("output requires a normalized relative path");
    }

    let mut prefix = root.to_path_buf();

    for part in relative.components() {
        prefix.push(part);

        if prefix.is_symlink() {
            bail!("output path must not contain a symbolic link");
        }
    }

    Ok(relative.to_path_buf())
}

/// Adopt old generated files only when explicitly requested, checking their original bytes.
fn stage_generated(
    transaction: &mut Transaction,
    root: &Path,
    path: &Path,
    bytes: &[u8],
    adopt: bool,
) -> Result<()> {
    if adopt && root.join(path).exists() {
        let digest = file_sha256(root.join(path))?;

        transaction.stage_checked(path, bytes, Some(&digest))?;
    } else {
        transaction.stage(path, bytes)?;
    }

    Ok(())
}

/// Resolve one complete marker pair in the original UTF-8 text.
fn readme_section(readme: &str, kind: &str) -> Result<std::ops::Range<usize>> {
    let start_marker = format!("<!-- sourcefield:{kind}:start -->");
    let end_marker = format!("<!-- sourcefield:{kind}:end -->");
    let mut starts = readme.match_indices(&start_marker);
    let mut ends = readme.match_indices(&end_marker);

    let (Some((start, _)), Some((end, _)), None, None) =
        (starts.next(), ends.next(), starts.next(), ends.next())
    else {
        bail!("README requires exactly one {kind} marker pair");
    };

    if end < start {
        bail!("README {kind} markers are reversed");
    }

    Ok(start..end + end_marker.len())
}

/// Replace both managed regions in a single pass, retaining every byte of authored prose.
fn update_readme(readme: &str, projects: &str, packages: &str) -> Result<String> {
    let project_range = readme_section(readme, "projects")?;
    let package_range = readme_section(readme, "packages")?;

    // Replacing a containing region first could silently erase the other marker pair.
    validate_readme_sections(project_range.clone(), package_range.clone())?;

    let mut sections = [(project_range, projects), (package_range, packages)];
    sections.sort_unstable_by_key(|(range, _)| range.start);
    let [(first, first_text), (second, second_text)] = sections;

    Ok(format!(
        "{}{first_text}{}{second_text}{}",
        &readme[..first.start],
        &readme[first.end..second.start],
        &readme[second.end..]
    ))
}

/// Missing optional captures are different from malformed existing captures.
fn optional_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<Option<T>> {
    match fs::symlink_metadata(path) {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(error)
                .with_context(|| format!("inspect optional JSON input {}", path.display()));
        }
    }

    Ok(Some(read_json(path)?))
}

/// Preserve exact admitted observation bytes alongside their parsed facts for offline restaging.
struct ObservationCapture {
    /// Original durable input, including legal whitespace and field ordering.
    bytes: Vec<u8>,
    /// Facts used for collection fallback and deliberate preview preparation.
    snapshot: Snapshot,
}

/// Missing capture allows first refresh; malformed, nonregular and inaccessible inputs stay errors.
fn read_observation_capture(path: &Path, retain_bytes: bool) -> Result<Option<ObservationCapture>> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(error)
                .with_context(|| format!("inspect observation capture {}", path.display()));
        }
    };

    if !metadata.is_file() {
        bail!(
            "observation capture must be a regular file without symlinks: {}",
            path.display()
        );
    }

    let (bytes, snapshot): (Vec<u8>, Snapshot) = if retain_bytes {
        let bytes = read_bounded(path)?;
        let snapshot = serde_json::from_slice(&bytes)
            .with_context(|| format!("parse observation capture {}", path.display()))?;

        (bytes, snapshot)
    } else {
        // Refresh replaces this capture, so streaming avoids retaining a redundant raw allocation.
        let snapshot = read_json(path)
            .with_context(|| format!("parse observation capture {}", path.display()))?;

        (Vec::new(), snapshot)
    };

    // A valid effective seed cannot establish compatibility for a different retained capture.
    if !matches!(snapshot.schema_version, 1 | 2)
        || (snapshot.schema_version == 1 && !snapshot.observations.is_empty())
    {
        bail!(
            "unsupported observation capture schema: {}",
            snapshot.schema_version
        );
    }

    Ok(Some(ObservationCapture { bytes, snapshot }))
}

/// Reject gaps in the original inventory before a live retention policy can remove anything.
fn verify_history_coverage(
    transaction: &Transaction,
    root: &Path,
    directory: &Path,
    index: &HistoryIndex,
) -> Result<()> {
    let indexed: BTreeSet<_> = index
        .states
        .iter()
        .map(|entry| entry.file.as_str())
        .collect();

    // Ownership cleanup also removes files under a previous --docs location. Checking only
    // the current directory would misclassify that path change as an empty first run.
    for path in transaction.owned_files() {
        let Some(parent) = path.parent().filter(|dir| dir.ends_with("history")) else {
            continue;
        };

        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };

        let archive = name.strip_suffix(".json").is_some_and(is_history_hash);

        let unlisted = if name == history::TIMELINE_FILE {
            // Deleting the file and its index field together is a deliberate withdrawal.
            index.timeline.is_none()
                && (root.join(path).try_exists()?
                    || !root.join(directory).join("index.json").try_exists()?)
        } else {
            archive && !indexed.contains(name)
        };
        let retained = archive || name == history::TIMELINE_FILE;

        if unlisted || retained && parent != directory {
            bail!(
                "owned archive {} is unlisted; restore the history index and original --docs path",
                path.display()
            );
        }
    }

    Ok(())
}

/// Keep vector-heavy public JSON compact without changing its semantic contents.
fn document_bytes(value: &impl Serialize, compact: bool) -> serde_json::Result<Vec<u8>> {
    if compact {
        serde_json::to_vec(value)
    } else {
        serde_json::to_vec_pretty(value)
    }
}

/// Stage the entire retained history set so ownership cleanup cannot discard live archives.
///
/// Returns the shortfall when the daily policy could not archive the new state.
fn stage_history(
    transaction: &mut Transaction,
    root: &Path,
    docs: &Path,
    (state, state_bytes): (&ProfileState, &[u8]),
    retention: HistoryRetention,
    append: bool,
    adopt: bool,
) -> Result<Option<HistoryLimitReached>> {
    let history = docs.join("history");
    let directory = root.join(&history);
    let mut index = load_history(&directory)?;

    verify_history_coverage(transaction, root, &history, &index)?;

    let mut timeline = history::load_timeline(&directory, &index)?;

    // WHY: Migrate the index on append, preserving every historical archive byte.
    if append && state.schema == 4 && index.schema_version == 3 {
        index.schema_version = 4;
        for entry in &mut index.states {
            entry.state_schema = Some(3);
        }
    }

    if append && retention.daily_days.is_some() {
        let recorded = match timeline {
            Some(timeline) => timeline,
            None => history::seed(&directory, &index)?,
        };

        timeline = Some(recorded.record([state])?);
        index.timeline = Some(history::TIMELINE_FILE.into());
    }

    let retained = index.states.clone();
    let mut limit_reached = None;
    let mut new_archive = None;

    if append
        && !index
            .states
            .iter()
            .any(|entry| entry.hash.eq_ignore_ascii_case(&state.semantic_hash))
    {
        let file = format!("{}.json", state.semantic_hash.to_ascii_lowercase());

        validate_history_name(&state.semantic_hash, &file)?;

        if directory.join(&file).try_exists()? {
            bail!("unindexed archive exists; preserve it for explicit recovery");
        }

        index.states.push(HistoryEntry {
            state_schema: (index.schema_version == 4).then_some(state.schema),
            hash: state.semantic_hash.clone(),
            generated_at: state.generated_at.clone(),
            file: file.clone(),
            node_count: state.nodes.len(),
            edge_count: state.edges.len(),
        });
        new_archive = Some(file);
    }

    if append {
        index.states.sort_by(|left, right| {
            OffsetDateTime::parse(&right.generated_at, &Rfc3339)
                .ok()
                .cmp(&OffsetDateTime::parse(&left.generated_at, &Rfc3339).ok())
                .then_with(|| left.hash.cmp(&right.hash))
        });

        if let (Some(days), Some(timeline)) = (retention.daily_days, &timeline) {
            match history::thin(&index.states, timeline, days, retention.limit)? {
                Ok(states) => index.states = states,
                Err(reached) => {
                    limit_reached = Some(reached);
                    index.states = retained;
                    new_archive = None;
                }
            }
        } else {
            index.states.truncate(retention.limit.max(1));
        }
    }

    if let Some(timeline) = &timeline {
        history::stage_timeline(transaction, root, &history, timeline, adopt)?;
    }

    // Ownership cleanup treats unstaged files as deletions, so disabled history must
    // restage every retained byte.
    let index_bytes = if !append && directory.join("index.json").try_exists()? {
        read_bounded(&directory.join("index.json"))?
    } else {
        serde_json::to_vec_pretty(&index)?
    };

    for entry in &index.states {
        let bytes = if new_archive.as_deref() == Some(&entry.file) {
            std::borrow::Cow::Borrowed(state_bytes)
        } else {
            std::borrow::Cow::Owned(read_bounded(&directory.join(&entry.file))?)
        };

        stage_generated(transaction, root, &history.join(&entry.file), &bytes, adopt)?;
    }

    stage_generated(
        transaction,
        root,
        &history.join("index.json"),
        &index_bytes,
        adopt,
    )?;

    Ok(limit_reached)
}

/// Bound serialized inputs before parsing to keep malformed files from exhausting memory.
fn read_bounded(path: &Path) -> Result<Vec<u8>> {
    let file = fs::File::open(path).with_context(|| format!("read {}", path.display()))?;
    if !file.metadata()?.is_file() {
        bail!("input must be a regular file: {}", path.display());
    }

    sourcefield_io::read_file_bounded(file, 16 * 1024 * 1024)
        .with_context(|| format!("read bounded input {}", path.display()))
}

/// Run the explicit migration into a new tree; original inputs remain the recovery source.
fn migrate(source: &Path, destination: &Path, variant: &str) -> Result<()> {
    use sourcefield_workspace::migration::{ProfileKind, migrate_files};

    let kind = match variant {
        "personal" => ProfileKind::Personal,
        "organization" => ProfileKind::Organization,
        _ => bail!("unsupported migration variant"),
    };

    let paths = ["config", "assets", "docs", "README.md", "profile/README.md"]
        .into_iter()
        .filter(|path| source.join(path).exists())
        .map(PathBuf::from)
        .collect::<Vec<_>>();

    let report = migrate_files(source, destination, &paths, kind)?;

    println!("{}", serde_json::to_string_pretty(&report)?);

    Ok(())
}

/// Captured roles required for replay; names never come from untrusted record paths.
const REPLAY_FILES: &[&str] = &[
    "resolved-config.json",
    "source-snapshot.json",
    "render-snapshot.json",
    "import-capture.json",
    "layout.json",
    "profile-state.json",
];

/// Provenance binds the generator and all authored/resolved observations of one generation.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct GenerationRecord {
    /// Version of this replay envelope.
    schema_version: u32,
    /// Exact native CLI semantic version.
    generator_version: String,
    /// Release commit or explicit unreleased development provenance.
    source_revision: String,
    /// Exact compiled source identity, including unreleased local changes.
    generator_fingerprint: String,
    /// Authored configuration bytes before import composition.
    authored_config_sha256: String,
    /// SHA-256 digests for the fixed replay input set.
    inputs: BTreeMap<String, String>,
}

/// Reject configuration drift and tampered snapshots after recovery under the held transaction lock.
/// The caller must retain that lock until the verified inputs have been consumed and published.
fn verify_replay_inputs(config: &Path, assets: &Path) -> Result<&'static str> {
    let record: GenerationRecord = read_json(&assets.join("generation-record.json"))?;

    // Older releases use a different envelope; identify their build before admitting its schema.
    if record.generator_version != env!("CARGO_PKG_VERSION")
        || record.source_revision != env!("SOURCEFIELD_SOURCE_COMMIT")
        || record.generator_fingerprint != env!("SOURCEFIELD_GENERATOR_FINGERPRINT")
    {
        bail!(
            "generation provenance generator identity mismatch: use the recorded generator build"
        );
    }

    if !matches!(record.schema_version, 2 | 3) {
        bail!(
            "unsupported generation record schema: {}",
            record.schema_version
        );
    }

    if record.authored_config_sha256 != file_sha256(config)? {
        bail!(
            "generation provenance authored inputs changed: configuration bytes differ from the recorded generation"
        );
    }

    if record.inputs.len() != REPLAY_FILES.len() {
        bail!(
            "generation provenance input inventory mismatch for schema {}",
            record.schema_version
        );
    }

    for name in REPLAY_FILES {
        let digest = file_sha256(assets.join(name))
            .with_context(|| format!("read required generation input {name}"))?;

        if record.inputs.get(*name) != Some(&digest) {
            bail!("generation provenance input digest mismatch: {name}");
        }
    }

    #[derive(Deserialize)]
    struct Schema {
        schema_version: u32,
    }

    let resolved: Schema = read_json(&assets.join("resolved-config.json"))?;
    let effective: Schema = read_json(&assets.join("render-snapshot.json"))?;
    ensure!(
        (record.schema_version == 3)
            == (resolved.schema_version == 2 || effective.schema_version == 2),
        "generation record schema does not match bound inputs"
    );

    Ok("render-snapshot.json")
}
