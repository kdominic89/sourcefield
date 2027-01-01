//! Daily timeline and the one-time import of earlier states from Git.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use sourcefield_core::{
    HistoryLimitReached, HistoryRetention, ProfileState, ProfileVariant, Timeline, thin_history,
    utc_date, validate_state,
};
use sourcefield_workspace::{
    HistoryEntry, HistoryIndex, Transaction,
    migration::{ProfileKind, convert_state},
};
use time::{Date, OffsetDateTime, format_description::well_known::Rfc3339};

use crate::{document_bytes, load_history, load_profile, read_json, stage_generated};

/// Fixed name next to the index. The index refers to it, so readers never probe for it.
pub(crate) const TIMELINE_FILE: &str = "timeline.json";
/// Matches the largest state accepted from the working tree.
const MAX_STATE_BYTES: usize = 16 * 1024 * 1024;

/// Load the recorded days if the index refers to them.
pub(crate) fn load_timeline(directory: &Path, index: &HistoryIndex) -> Result<Option<Timeline>> {
    let Some(file) = &index.timeline else {
        return Ok(None);
    };

    ensure!(file == TIMELINE_FILE, "unsupported history timeline name");

    let timeline: Timeline = read_json(&directory.join(file)).context("read history timeline")?;

    timeline.validate()?;

    Ok(Some(timeline))
}

/// Start the record from the retained archives, oldest first.
pub(crate) fn seed(directory: &Path, index: &HistoryIndex) -> Result<Timeline> {
    let mut archived = index
        .states
        .iter()
        .map(|entry| {
            Ok((
                OffsetDateTime::parse(&entry.generated_at, &Rfc3339)?,
                read_json::<ProfileState>(&directory.join(&entry.file))?,
            ))
        })
        .collect::<Result<Vec<_>>>()?;

    archived.sort_by_key(|(moment, _)| *moment);

    Ok(Timeline::new().record(archived.iter().map(|(_, state)| state))?)
}

/// Keep the entries chosen by the daily policy, newest first.
///
/// The outer error reports invalid data. The inner one leaves the decision to the caller.
pub(crate) fn thin(
    states: &[HistoryEntry],
    timeline: &Timeline,
    daily_days: u32,
    limit: usize,
) -> Result<Result<Vec<HistoryEntry>, HistoryLimitReached>> {
    let moments = states
        .iter()
        .map(|entry| OffsetDateTime::parse(&entry.generated_at, &Rfc3339))
        .collect::<Result<Vec<_>, _>>()?;

    Ok(
        thin_history(&moments, &timeline.inventory_days(), daily_days, limit).map(|kept| {
            kept.into_iter()
                .rev()
                .map(|position| states[position].clone())
                .collect()
        }),
    )
}

/// Describe the remaining choice without discarding a snapshot.
pub(crate) fn limit_message(reached: HistoryLimitReached, limit: usize) -> String {
    format!(
        "history_limit is too small: {} full snapshots are required and {limit} are allowed. \
         Nothing was removed and no new full snapshot was archived. Daily numbers and changes \
         are still recorded. Raise collection.history_limit (maximum {}) or lower \
         collection.history_daily_days",
        reached.required,
        sourcefield_core::MAX_HISTORY_ENTRIES
    )
}

/// Paths and policy for a Git import.
pub(crate) struct ImportOptions<'a> {
    pub(crate) root: &'a Path,
    pub(crate) config: &'a Path,
    pub(crate) docs: &'a Path,
}

/// Read earlier published states from the consumer's Git history and add their missing days.
pub(crate) fn import(options: &ImportOptions<'_>) -> Result<()> {
    let profile = load_profile(options.config).context("load profile configuration")?;
    let config = profile.settings();
    let retention = HistoryRetention::from_config(&config.collection)?;
    let daily_days = retention
        .daily_days
        .context("set collection.history_daily_days before importing history")?;
    let variant = match config.profile.variant {
        ProfileVariant::Personal => ProfileKind::Personal,
        ProfileVariant::Organization => ProfileKind::Organization,
    };
    let mut transaction = Transaction::begin(options.root)?;
    let history = options.docs.join("history");
    let directory = options.root.join(&history);
    let mut index = load_history(&directory)?;

    crate::verify_history_coverage(&transaction, options.root, &history, &index)?;

    let state_path = options.docs.join("profile-state.json");
    let current: ProfileState = read_json(&options.root.join(&state_path))
        .context("generate the profile before importing history")?;

    validate_state(&current).context("validate current state")?;

    let timeline = match load_timeline(&directory, &index)? {
        Some(timeline) => timeline,
        None => seed(&directory, &index)?,
    };
    let mut archived: BTreeMap<Date, OffsetDateTime> = BTreeMap::new();

    for entry in &index.states {
        let moment = OffsetDateTime::parse(&entry.generated_at, &Rfc3339)?;
        let date = utc_date(&entry.generated_at).context("archive date is out of range")?;

        archived
            .entry(date)
            .and_modify(|last| *last = moment.max(*last))
            .or_insert(moment);
    }

    // The last state of a day counts. A recorded day without an archive is already complete.
    let missing = committed_states(options.root, &state_path, variant, &current)?
        .into_iter()
        .filter(|(date, (moment, _))| match archived.get(date) {
            Some(last) => moment > last,
            None => !timeline.contains(*date),
        })
        .map(|(date, (_, state))| (date, state))
        .collect::<BTreeMap<_, _>>();
    let timeline = timeline.record(missing.values())?;
    let mut archives = BTreeMap::new();

    for state in missing.values() {
        let file = format!("{}.json", state.semantic_hash.to_ascii_lowercase());

        if index.states.iter().any(|entry| entry.file == file) {
            continue;
        }

        ensure!(
            !directory.join(&file).try_exists()?,
            "unindexed archive exists; preserve it for explicit recovery"
        );
        index.states.push(HistoryEntry {
            state_schema: None,
            hash: state.semantic_hash.clone(),
            generated_at: state.generated_at.clone(),
            file: file.clone(),
            node_count: state.nodes.len(),
            edge_count: state.edges.len(),
        });
        archives.insert(file, state);
    }

    // Imported states can be newer than the index format when a publication section is present.
    if index.schema_version == 4 || archives.values().any(|state| state.schema == 4) {
        index.schema_version = 4;

        for entry in &mut index.states {
            let schema = archives.get(&entry.file).map_or(3, |state| state.schema);
            entry.state_schema.get_or_insert(schema);
        }
    }

    index.states =
        thin(&index.states, &timeline, daily_days, retention.limit)?.map_err(|reached| {
            anyhow::anyhow!(
                "history_limit is too small for this import: {} full snapshots are required and \
                 {} are allowed. Nothing was changed",
                reached.required,
                retention.limit
            )
        })?;
    index.timeline = Some(TIMELINE_FILE.into());
    transaction.restage_except(|path| path.starts_with(&history))?;

    for entry in &index.states {
        let bytes = match archives.get(&entry.file) {
            Some(state) => document_bytes(state, !state.icons.is_empty())?,
            None => crate::read_bounded(&directory.join(&entry.file))?,
        };

        stage_generated(
            &mut transaction,
            options.root,
            &history.join(&entry.file),
            &bytes,
            false,
        )?;
    }

    stage_timeline(&mut transaction, options.root, &history, &timeline, false)?;
    stage_generated(
        &mut transaction,
        options.root,
        &history.join("index.json"),
        &serde_json::to_vec_pretty(&index)?,
        false,
    )?;
    load_history(&transaction.candidate_dir().join(&history))?;

    transaction.commit()?;
    println!(
        "Imported {} days; the history now covers {} days since {} with {} full snapshots.",
        missing.len(),
        timeline.dates.len(),
        timeline.dates.first().map_or("today", String::as_str),
        index.states.len()
    );

    Ok(())
}

/// Write the compact document: it is read by programs and grows by one value per series a day.
pub(crate) fn stage_timeline(
    transaction: &mut Transaction,
    root: &Path,
    history: &Path,
    timeline: &Timeline,
    adopt: bool,
) -> Result<()> {
    stage_generated(
        transaction,
        root,
        &history.join(TIMELINE_FILE),
        &serde_json::to_vec(timeline)?,
        adopt,
    )
}

/// Run a read-only Git command in the consumer repository.
fn git(root: &Path, arguments: &[&str]) -> Result<Vec<u8>> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(arguments)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(std::process::Stdio::null())
        .output()
        .context("run git")?;

    ensure!(
        output.status.success(),
        "cannot read the consumer's Git history"
    );
    ensure!(
        output.stdout.len() <= MAX_STATE_BYTES,
        "Git output exceeds the size limit"
    );

    Ok(output.stdout)
}

/// Return the last live state of every committed UTC day in the current format.
fn committed_states(
    root: &Path,
    path: &Path,
    variant: ProfileKind,
    current: &ProfileState,
) -> Result<BTreeMap<Date, (OffsetDateTime, ProfileState)>> {
    ensure!(
        git(root, &["rev-parse", "--is-shallow-repository"])?.starts_with(b"false"),
        "the repository is a shallow clone; run git fetch --unshallow first"
    );

    let name = path
        .iter()
        .map(|part| part.to_str().context("state path must be UTF-8"))
        .collect::<Result<Vec<_>>>()?
        .join("/");
    let log = git(
        root,
        &["log", "--format=%H", "--diff-filter=AM", "--", &name],
    )?;
    let mut days: BTreeMap<Date, (OffsetDateTime, Value)> = BTreeMap::new();

    for commit in std::str::from_utf8(&log)?.lines() {
        let bytes = git(root, &["show", &format!("{commit}:./{name}")])?;
        let document: Value =
            serde_json::from_slice(&bytes).with_context(|| format!("parse {name} at {commit}"))?;

        // Samples and offline previews carry no observation, whatever their date says.
        if document["mode"] != "live" {
            continue;
        }

        let timestamp = document["generated_at"].as_str().unwrap_or_default();
        let moment = OffsetDateTime::parse(timestamp, &Rfc3339)
            .with_context(|| format!("invalid timestamp in {name} at {commit}"))?;
        let date = utc_date(timestamp).context("state date is out of range")?;

        if days.get(&date).is_none_or(|(last, _)| *last < moment) {
            days.insert(date, (moment, document));
        }
    }

    let mut names = Names::default();
    let mut states = BTreeMap::new();

    names.learn(&serde_json::to_value(current)?);

    // Newer states know the present names, so each one prepares the state before it.
    for (date, (moment, mut document)) in days.into_iter().rev() {
        convert_document(&mut document, variant, &names)
            .with_context(|| format!("convert the state of {date}"))?;
        names.learn(&document);

        let state: ProfileState = serde_json::from_value(document)
            .with_context(|| format!("read the state of {date}"))?;

        validate_state(&state).with_context(|| format!("validate the state of {date}"))?;
        states.insert(date, (moment, state));
    }

    Ok(states)
}

/// Bring an unversioned state to schema 3 with present identities and icons.
fn convert_document(document: &mut Value, variant: ProfileKind, names: &Names) -> Result<()> {
    if document.get("schema_version").is_some() {
        return Ok(());
    }

    convert_state(document, variant)?;
    names.apply(document)
}

/// Present node identities and built-in icons collected from newer states.
#[derive(Default)]
struct Names {
    ids: BTreeSet<String>,
    icons: BTreeMap<String, String>,
}

impl Names {
    fn learn(&mut self, document: &Value) {
        for node in document["nodes"].as_array().into_iter().flatten() {
            let Some(id) = node["id"].as_str() else {
                continue;
            };

            self.ids.insert(id.into());

            // An authored icon needs its catalog, which older states do not contain.
            if let Some(icon) = node["icon"].as_str()
                && icon.starts_with("builtin:")
            {
                self.icons.insert(id.into(), icon.into());
            }
        }
    }

    /// Projects of an organization gained its name as a prefix. Resolve only unique matches.
    fn renamed(&self, id: &str) -> Result<String> {
        let Some((kind @ ("project" | "publication"), key)) = id.split_once(':') else {
            return Ok(id.into());
        };

        if self.ids.contains(id) || key.contains('/') {
            return Ok(id.into());
        }

        let prefix = format!("{kind}:");
        let suffix = format!("/{key}");
        let mut matches = self
            .ids
            .iter()
            .filter(|known| known.starts_with(&prefix) && known.ends_with(&suffix));

        match (matches.next(), matches.next()) {
            (None, _) => Ok(id.into()),
            (Some(known), None) => Ok(known.clone()),
            _ => bail!("{id} matches several present projects"),
        }
    }

    fn apply(&self, document: &mut Value) -> Result<()> {
        for node in document["nodes"].as_array_mut().into_iter().flatten() {
            let id = self.renamed(node["id"].as_str().context("node without an id")?)?;

            if let Some(icon) = self.icons.get(&id).filter(|_| node["icon"].is_null()) {
                node["icon"] = Value::from(icon.as_str());
            }

            node["id"] = Value::from(id);
        }

        for edge in document["edges"].as_array_mut().into_iter().flatten() {
            for end in ["from", "to"] {
                let id = edge[end].as_str().context("edge without both ends")?;
                edge[end] = Value::from(self.renamed(id)?);
            }
        }

        Ok(())
    }
}

/// Root-relative documents directory, checked like the generator's own output.
pub(crate) fn docs_path(root: &Path, docs: &Path) -> Result<PathBuf> {
    crate::relative_output(root, &root.join(docs))
}
