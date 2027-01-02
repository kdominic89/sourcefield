//! Read the separate archive files that earlier versions published, once, to convert them.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use sourcefield_core::{ProfileState, Timeline, validate_state};
use sourcefield_workspace::HistoryIndex;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::read_json;

const INDEX_FILE: &str = "index.json";
const TIMELINE_FILE: &str = "timeline.json";
/// Largest index that earlier versions could write.
const MAX_ENTRIES: usize = 1_024;

/// Identify a semantic hash in the index or in an archive name.
fn is_hash(value: &str) -> bool {
    value.len() == 16 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Whether a file name belongs to the recorded data and not to other documents.
pub(crate) fn is_part(name: &str) -> bool {
    name == TIMELINE_FILE || name.strip_suffix(".json").is_some_and(is_hash)
}

fn index(directory: &Path) -> Result<Option<HistoryIndex>> {
    let path = directory.join(INDEX_FILE);

    ensure!(!path.is_symlink(), "history index must not be a symlink");

    if !path.try_exists()? {
        return Ok(None);
    }

    let index: HistoryIndex = read_json(&path)?;

    ensure!(
        matches!(index.schema_version, 3 | 4) && index.states.len() <= MAX_ENTRIES,
        "unsupported history schema or excessive history entries"
    );

    Ok(Some(index))
}

/// Names of all recorded files that the index refers to.
pub(crate) fn files(directory: &Path) -> Result<BTreeSet<String>> {
    Ok(index(directory)?
        .into_iter()
        .flat_map(|index| {
            let states = index.states.into_iter().map(|entry| entry.file);

            index.timeline.into_iter().chain(states)
        })
        .collect())
}

/// Read all archived states, oldest first, and the daily numbers.
///
/// Without recorded numbers, the archives supply those of their own days.
pub(crate) fn load(directory: &Path) -> Result<(Vec<ProfileState>, Timeline)> {
    let Some(index) = index(directory)? else {
        return Ok((Vec::new(), Timeline::new()));
    };
    let mut names = BTreeSet::new();
    let mut states = Vec::new();

    for entry in &index.states {
        ensure!(
            matches!(
                (index.schema_version, entry.state_schema),
                (3, None) | (4, Some(3 | 4))
            ),
            "history entry schema mismatch"
        );
        ensure!(
            is_hash(&entry.hash)
                && entry.file == format!("{}.json", entry.hash.to_ascii_lowercase()),
            "invalid history hash or filename"
        );

        // File names are canonical even when two hashes differ only in letter case.
        if !names.insert(&entry.file) {
            bail!("history contains duplicate hashes");
        }

        let state: ProfileState = read_json(&directory.join(&entry.file))?;

        validate_state(&state).context("validate archived semantic state")?;
        ensure!(
            entry.matches(&state),
            "history metadata does not match archived state"
        );

        let moment = OffsetDateTime::parse(&entry.generated_at, &Rfc3339)
            .context("invalid archive timestamp")?;

        states.push((moment, state));
    }

    states.sort_by_key(|(moment, _)| *moment);

    let states = states
        .into_iter()
        .map(|(_, state)| state)
        .collect::<Vec<_>>();
    let timeline = match &index.timeline {
        Some(file) => {
            ensure!(file == TIMELINE_FILE, "unsupported history timeline name");

            let timeline: Timeline =
                read_json(&directory.join(file)).context("read history timeline")?;

            timeline.validate()?;

            timeline
        }
        None => Timeline::new().record(&states)?,
    };

    Ok((states, timeline))
}
