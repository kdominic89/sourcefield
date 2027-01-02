//! Separate reproducible published evidence from the local time of a successful poll.

use super::{OffsetDateTime, Rfc3339, Snapshot, SnapshotMode, file_sha256};
use serde::{Deserialize, Serialize};
use sourcefield_core::Observation;
use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

fn instant(value: &str) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(value, &Rfc3339).ok()
}

fn newer(original: &str, check: &str, now: OffsetDateTime) -> bool {
    matches!((instant(original), instant(check)), (Some(old), Some(new))
        if old < new && new <= now && now - new < time::Duration::hours(36))
}

/// A signed issuer's clock is part of the evidence. Polling its report cannot renew it.
fn signed(item: &Observation) -> bool {
    item.facts
        .evidence
        .iter()
        .any(|e| e == "github-attestation:v1")
}

fn checked(item: &Observation) -> &str {
    item.revalidated_at.as_deref().unwrap_or(&item.observed_at)
}

fn denied(item: &Observation) -> bool {
    matches!(
        (item.fallback_until.as_deref().and_then(instant), instant(checked(item))),
        (Some(limit), Some(at)) if limit <= at
    )
}

/// Two immediate prohibitions mean the same thing even when observed seconds apart.
/// Never discard a newly imposed restriction or a changed absolute deadline.
fn same_release(current: &Observation, prior: &Observation) -> bool {
    if signed(current) || signed(prior) || current.status != "live" {
        return current == prior;
    }

    let Observation {
        distribution,
        name,
        selector,
        version,
        status,
        authority,
        facts,
        verified,
        observed_at: _,
        revalidated_at: _,
        fallback_until,
    } = current;

    distribution == &prior.distribution
        && name == &prior.name
        && selector == &prior.selector
        && version == &prior.version
        && status == &prior.status
        && authority == &prior.authority
        && facts == &prior.facts
        && verified == &prior.verified
        && (fallback_until == &prior.fallback_until || denied(current) && denied(prior))
}

/// Exhaustively compare the typed fields without materializing two complete JSON trees.
pub(super) fn unchanged(current: &Snapshot, prior: &Snapshot) -> bool {
    let Snapshot {
        legacy_observed_at,
        observations,
        schema_version,
        sources,
        mode,
        fetched_at: _,
        user,
        organizations,
        repositories,
        contributions,
        private_repository_count,
        packages,
        release_lines,
        image_versions,
        warnings,
    } = current;

    mode == &SnapshotMode::Live
        && mode == &prior.mode
        && schema_version == &prior.schema_version
        && sources == &prior.sources
        && legacy_observed_at == &prior.legacy_observed_at
        && user == &prior.user
        && organizations == &prior.organizations
        && repositories == &prior.repositories
        && contributions == &prior.contributions
        && private_repository_count == &prior.private_repository_count
        && packages == &prior.packages
        && release_lines == &prior.release_lines
        && image_versions == &prior.image_versions
        && warnings == &prior.warnings
        && observations.len() == prior.observations.len()
        && observations
            .iter()
            .zip(&prior.observations)
            .all(|(a, b)| same_release(a, b))
}

/// A disposable receipt keyed by the exact published bytes. Positions inherit their
/// identity from the capture digest, including order, authority, selectors and proofs.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    capture: String,
    fetched_at: String,
    checks: Vec<Option<String>>,
}

/// One local receipt per workspace and asset path. Nothing here is an input to locked replay.
pub(super) struct PollCache(pub(super) PathBuf);

impl PollCache {
    pub(super) fn directory() -> Option<PathBuf> {
        let base = if cfg!(windows) {
            env::var_os("LOCALAPPDATA").map(PathBuf::from)
        } else {
            env::var_os("XDG_CACHE_HOME")
                .map(PathBuf::from)
                .filter(|dir| dir.is_absolute())
                .or_else(|| {
                    env::home_dir().map(|dir| {
                        dir.join(if cfg!(target_os = "macos") {
                            "Library/Caches"
                        } else {
                            ".cache"
                        })
                    })
                })
        }?;

        base.is_absolute().then(|| base.join("sourcefield"))
    }

    pub(super) fn for_source(directory: PathBuf, path: &Path) -> Self {
        let key = sourcefield_io::sha256_bytes(path.as_os_str().as_encoded_bytes());

        Self(directory.join(key))
    }

    /// Cache absence, corruption or eviction leaves the original capture dates intact.
    pub(super) fn restore(&self, source: &Path, snapshot: &mut Snapshot, now: OffsetDateTime) {
        if snapshot.mode != SnapshotMode::Live {
            return;
        }

        if self.0.parent().is_none_or(|dir| dir.is_symlink()) {
            return;
        }

        let Ok(file) = fs::symlink_metadata(&self.0) else {
            return;
        };

        // At most 4,096 RFC 3339 timestamps plus the digest and JSON structure.
        if !file.is_file() || file.len() > 256 * 1024 {
            return;
        }

        let Ok(receipt) = super::read_json::<Receipt>(&self.0) else {
            return;
        };

        if receipt.checks.len() != snapshot.observations.len()
            || file_sha256(source).ok().as_ref() != Some(&receipt.capture)
        {
            return;
        }

        // Legacy sources share the capture clock. This is the last successful
        // live check in the local workspace, never the time of a failed attempt.
        if newer(&snapshot.fetched_at, &receipt.fetched_at, now) {
            snapshot.fetched_at = receipt.fetched_at;
        }

        for (row, time) in snapshot.observations.iter_mut().zip(receipt.checks) {
            if row.status == "live"
                && row.fallback_until.is_none()
                && !signed(row)
                && let Some(date) = time
                && newer(checked(row), &date, now)
            {
                row.revalidated_at = Some(date);
            }
        }
    }

    /// Cache only clock readings, never a body, a token or a signed producer timestamp.
    pub(super) fn record(&self, digest: &str, snapshot: &Snapshot) {
        if snapshot.mode != SnapshotMode::Live {
            return;
        }

        let checks = snapshot
            .observations
            .iter()
            .map(|row| {
                (row.status == "live" && row.fallback_until.is_none() && !signed(row))
                    .then(|| checked(row).to_owned())
            })
            .collect::<Vec<_>>();

        let receipt = Receipt {
            capture: digest.to_owned(),
            fetched_at: snapshot.fetched_at.clone(),
            checks,
        };

        // Publishing already succeeded. An unwritable local cache can only shorten fallback.
        if self.replace(&receipt).is_err() {
            eprintln!("Local poll times could not be saved. Fallback will use earlier evidence.");
        }
    }

    fn replace(&self, receipt: &Receipt) -> io::Result<()> {
        let directory = self.0.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(directory)?;

        if !fs::symlink_metadata(directory)?.is_dir() {
            return Err(io::ErrorKind::InvalidInput.into());
        }

        let pending = self.0.with_extension(format!("{}.tmp", std::process::id()));
        let mut file = fs::File::create_new(&pending)?;
        let result = serde_json::to_writer(&mut file, receipt).map_err(io::Error::other);
        drop(file);
        let result = result.and_then(|()| fs::rename(&pending, &self.0));

        if result.is_err() {
            let _ = fs::remove_file(pending);
        }

        result
    }
}
