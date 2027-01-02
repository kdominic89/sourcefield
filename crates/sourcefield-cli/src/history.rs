//! The published history file, the change from earlier formats and the import of states from Git.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use sourcefield_core::{
    History, MAX_HISTORY_BYTES, ProfileState, ProfileVariant, utc_date, validate_state,
};
use sourcefield_workspace::{
    Transaction,
    migration::{ProfileKind, convert_state},
};
use time::{Date, OffsetDateTime, format_description::well_known::Rfc3339};

use crate::{archives, load_profile, read_json, stage_generated};

/// The only file of the history directory.
pub(crate) const HISTORY_FILE: &str = "history.jsonl";
/// Matches the largest state accepted from the working tree.
const MAX_STATE_BYTES: usize = 16 * 1024 * 1024;

fn bytes(path: &Path) -> Result<Vec<u8>> {
    let file = fs::File::open(path).with_context(|| format!("read {}", path.display()))?;

    ensure!(file.metadata()?.is_file(), "history must be a regular file");

    sourcefield_io::read_file_bounded(file, MAX_HISTORY_BYTES)
        .with_context(|| format!("read {}", path.display()))
}

/// Restore and check every state of a history file.
fn read(bytes: &[u8], mut visit: impl FnMut(ProfileState)) -> Result<History> {
    let text = std::str::from_utf8(bytes).context("history must be UTF-8")?;

    History::read(text, |state| {
        validate_state(&state).context("validate recorded state")?;
        visit(state);

        anyhow::Ok(())
    })
    .context("read history; restore the last published file to continue")
}

/// Read the recorded states, also from the separate files of earlier versions.
pub(crate) fn load(directory: &Path, mut visit: impl FnMut(ProfileState)) -> Result<History> {
    ensure!(
        !directory.is_symlink(),
        "history directory must not be a symlink"
    );

    let path = directory.join(HISTORY_FILE);

    ensure!(!path.is_symlink(), "history must not be a symlink");

    if path.try_exists()? {
        return read(&bytes(&path)?, visit);
    }

    let (states, timeline) = archives::load(directory)?;
    let history = History::from_states(&states, timeline)?;
    let mut restored = Vec::with_capacity(states.len());
    let converted = read(history.to_text()?.as_bytes(), |state| restored.push(state))?;

    // The archives are deleted after this, so every one of them must come back unchanged.
    ensure!(
        converted.timeline() == history.timeline() && restored.len() == states.len(),
        "the converted history is incomplete"
    );

    for (restored, archived) in restored.into_iter().zip(&states) {
        ensure!(
            serde_json::to_vec(&restored)? == serde_json::to_vec(archived)?,
            "the converted history does not restore {}",
            archived.semantic_hash
        );
        visit(restored);
    }

    Ok(history)
}

/// Read the finished file back, so a faulty one is never published.
fn finished(history: &History) -> Result<Vec<u8>> {
    let text = history.to_text()?;
    let restored = read(text.as_bytes(), |_| ())?;

    ensure!(
        restored.timeline() == history.timeline()
            && serde_json::to_vec(&restored.latest()?)? == serde_json::to_vec(&history.latest()?)?,
        "the history does not restore the newest state"
    );
    ensure!(
        text.len() as u64 <= MAX_HISTORY_BYTES,
        "the history exceeds {} MiB",
        MAX_HISTORY_BYTES / 1024 / 1024
    );

    Ok(text.into_bytes())
}

/// Stage the history file, with the given state added when it was observed live.
pub(crate) fn stage(
    transaction: &mut Transaction,
    root: &Path,
    docs: &Path,
    state: Option<&ProfileState>,
    adopt: bool,
) -> Result<()> {
    let relative = docs.join("history");
    let directory = root.join(&relative);

    verify_coverage(transaction, root, &relative)?;

    let mut history = load(&directory, |_| ())?;
    let path = directory.join(HISTORY_FILE);
    let bytes = if let Some(state) = state {
        history.record(state)?;

        let newest = history.latest()?.context("history has no state")?;

        // A repeated state keeps its first record, which can differ in its time only.
        ensure!(
            newest.semantic_hash == state.semantic_hash
                && (newest.generated_at != state.generated_at
                    || serde_json::to_vec(&newest)? == serde_json::to_vec(state)?),
            "the history does not restore the new state"
        );

        finished(&history)?
    } else if path.try_exists()? {
        bytes(&path)?
    } else {
        finished(&history)?
    };

    stage_generated(
        transaction,
        root,
        &relative.join(HISTORY_FILE),
        &bytes,
        adopt,
    )
}

/// Reject a missing history before ownership cleanup can remove what is left of it.
fn verify_coverage(transaction: &Transaction, root: &Path, directory: &Path) -> Result<()> {
    let current = root.join(directory);
    let converted = current.join(HISTORY_FILE).try_exists()?;
    // Archives beside a converted file are no part of it, and cleanup would remove them.
    let archived = if converted {
        BTreeSet::new()
    } else {
        archives::files(&current)?
    };

    // Cleanup also removes files under a previous --docs location. Checking only the current
    // directory would take that change of the path for an empty first run.
    for path in transaction.owned_files() {
        let Some(parent) = path.parent().filter(|parent| parent.ends_with("history")) else {
            continue;
        };
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let covered = match name {
            HISTORY_FILE => converted,
            _ if archives::is_part(name) => archived.contains(name),
            _ => continue,
        };

        ensure!(
            covered && parent == directory,
            "recorded history {} is missing or not part of the current one; restore it and the original --docs path",
            path.display()
        );
    }

    Ok(())
}

/// Paths for a Git import.
pub(crate) struct ImportOptions<'a> {
    pub(crate) root: &'a Path,
    pub(crate) config: &'a Path,
    pub(crate) docs: &'a Path,
}

/// Read earlier published states from the consumer's Git history and add the missing ones.
pub(crate) fn import(options: &ImportOptions<'_>) -> Result<()> {
    let profile = load_profile(options.config).context("load profile configuration")?;
    let variant = match profile.settings().profile.variant {
        ProfileVariant::Personal => ProfileKind::Personal,
        ProfileVariant::Organization => ProfileKind::Organization,
    };
    let mut transaction = Transaction::begin(options.root)?;
    let relative = options.docs.join("history");

    verify_coverage(&transaction, options.root, &relative)?;

    let mut states = Vec::new();
    let history = load(&options.root.join(&relative), |state| states.push(state))?;
    let state_path = options.docs.join("profile-state.json");
    let current: ProfileState = read_json(&options.root.join(&state_path))
        .context("generate the profile before importing history")?;

    validate_state(&current).context("validate current state")?;

    let mut recorded: BTreeMap<Date, OffsetDateTime> = BTreeMap::new();

    // States are in time order, so the last one of a day remains.
    for state in &states {
        let date = utc_date(&state.generated_at).context("state date is out of range")?;
        recorded.insert(date, OffsetDateTime::parse(&state.generated_at, &Rfc3339)?);
    }

    let missing = committed_states(options.root, &state_path, variant, &current)?
        .into_iter()
        .filter(|(date, (moment, _))| recorded.get(date).is_none_or(|last| moment > last))
        .map(|(_, (_, state))| state)
        .collect::<Vec<_>>();
    let timeline = history.timeline().record(&missing)?;
    let count = missing.len();

    states.extend(missing);

    let mut states = states
        .into_iter()
        .map(|state| Ok((OffsetDateTime::parse(&state.generated_at, &Rfc3339)?, state)))
        .collect::<Result<Vec<_>>>()?;

    states.sort_by_key(|(moment, _)| *moment);

    let history = History::from_states(states.iter().map(|(_, state)| state), timeline)?;

    transaction.restage_except(|path| path.starts_with(&relative))?;
    stage_generated(
        &mut transaction,
        options.root,
        &relative.join(HISTORY_FILE),
        &finished(&history)?,
        false,
    )?;
    transaction.commit()?;

    let days = &history.timeline().dates;

    println!(
        "Imported {count} states; the history now covers {} days since {} with {} full states.",
        days.len(),
        days.first().map_or("today", String::as_str),
        history.len()
    );

    Ok(())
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
