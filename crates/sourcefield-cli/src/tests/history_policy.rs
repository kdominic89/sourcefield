//! Preserve history policy through production publication and ownership cleanup.

use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// Isolate the history transaction and clean up without obscuring failed assertions.
struct Fixture(PathBuf);

impl Fixture {
    /// Create a distinct physical root accepted by the workspace transaction.
    fn new() -> Self {
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "sourcefield-history-policy-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));

        fs::create_dir_all(&root).unwrap();

        Self(root)
    }

    /// Stage through the production helper so ownership removal is part of the assertion.
    fn publish(&self, state: &ProfileState, limit: usize, append: bool) -> Result<()> {
        let mut transaction = Transaction::begin(&self.0)?;

        stage_history(
            &mut transaction,
            &self.0,
            Path::new("docs"),
            (state, &document_bytes(state, false).unwrap()),
            limited(limit),
            append,
            false,
        )?;
        transaction.commit()?;

        Ok(())
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // A cleanup error must not replace the history invariant failure.
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Retention without a daily policy.
fn limited(limit: usize) -> HistoryRetention {
    HistoryRetention {
        limit,
        daily_days: None,
    }
}

/// Synthetic live state exercises history policy without opening an HTTP transport.
fn live_state(hash: &str, day: u8) -> ProfileState {
    let config = toml::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../config/profile.toml"
    )))
    .unwrap();
    let mut state = build_state(&config, &Snapshot::default(), "1970-01-01T00:00:00Z").unwrap();

    state.mode = SnapshotMode::Live;
    state.semantic_hash = hash.into();
    state.generated_at = format!("2026-09-{day:02}T12:00:00Z");

    state
}

#[test]
fn disabled_history_keeps_the_index_bytes_order_and_all_owned_archives() {
    // Arrange
    let fixture = Fixture::new();
    let oldest = live_state("1111111111111111", 1);
    let newest = live_state("2222222222222222", 2);

    fixture.publish(&oldest, 24, true).unwrap();
    fixture.publish(&newest, 24, true).unwrap();
    let history = fixture.0.join("docs/history");
    let index_before = fs::read(history.join("index.json")).unwrap();
    let oldest_before = fs::read(history.join("1111111111111111.json")).unwrap();
    let newest_before = fs::read(history.join("2222222222222222.json")).unwrap();

    // Act
    let result = fixture.publish(&newest, 1, false);

    // Assert
    assert!(result.is_ok(), "disabled history staging must succeed");
    assert!(
        fs::read(history.join("index.json")).unwrap() == index_before,
        "disabled history must preserve index bytes"
    );
    assert!(
        fs::read(history.join("1111111111111111.json")).unwrap() == oldest_before,
        "old archive bytes must be preserved"
    );
    assert!(
        fs::read(history.join("2222222222222222.json")).unwrap() == newest_before,
        "new archive bytes must be preserved"
    );
}

#[tokio::test]
async fn live_no_history_generation_does_not_apply_retention_or_append_an_archive() {
    // Arrange
    let fixture = Fixture::new();
    let oldest = live_state("1111111111111111", 1);
    let newest = live_state("2222222222222222", 2);

    fixture.publish(&oldest, 24, true).unwrap();
    fixture.publish(&newest, 24, true).unwrap();
    let history = fixture.0.join("docs/history");
    let index_before = fs::read(history.join("index.json")).unwrap();
    let mut config: sourcefield_core::Config = toml::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../config/profile.toml"
    )))
    .unwrap();

    config.collection.history_limit = 1;
    let config_path = fixture.0.join("profile.toml");
    let snapshot_path = fixture.0.join("offline-snapshot.json");
    let snapshot = Snapshot {
        mode: SnapshotMode::Live,
        fetched_at: "2026-10-01T00:00:00Z".into(),
        ..Snapshot::default()
    };

    fs::write(&config_path, toml::to_string(&config).unwrap()).unwrap();
    fs::write(&snapshot_path, serde_json::to_vec(&snapshot).unwrap()).unwrap();
    let options = GenerateOptions {
        root: &fixture.0,
        config_path: &config_path,
        fallback_snapshot_path: &snapshot_path,
        assets_dir: &fixture.0.join("assets"),
        docs_dir: &fixture.0.join("docs"),
        readme_paths: &[],
        offline: false,
        locked: false,
        runtime: None,
        adopt_existing: false,
        strict_live: false,
        private_counts: false,
        no_history: true,
    };

    // Act
    let result = generate_with_collection(
        options,
        CollectionAccess::default(),
        async |_, _, _, _, _| Ok(snapshot),
    )
    .await;

    // Assert
    assert!(
        result.is_ok(),
        "live generation with disabled history must succeed"
    );
    assert!(
        fs::read(history.join("index.json")).unwrap() == index_before,
        "disabled live history must preserve the original index"
    );
    assert_eq!(fs::read_dir(&history).unwrap().count(), 3);
    assert!(history.join("1111111111111111.json").exists());
    assert!(history.join("2222222222222222.json").exists());
}

#[test]
fn allowed_live_history_applies_reduced_retention_to_an_already_known_hash() {
    // Arrange
    let fixture = Fixture::new();
    let oldest = live_state("1111111111111111", 1);
    let newest = live_state("2222222222222222", 2);

    fixture.publish(&oldest, 24, true).unwrap();
    fixture.publish(&newest, 24, true).unwrap();
    let history = fixture.0.join("docs/history");
    let newest_before = fs::read(history.join("2222222222222222.json")).unwrap();

    // Act
    let result = fixture.publish(&newest, 1, true);

    // Assert
    assert!(result.is_ok(), "allowed live retention must succeed");
    let index = load_history(&history).unwrap();

    assert_eq!(index.states.len(), 1);
    assert_eq!(index.states[0].hash, newest.semantic_hash);
    assert!(!history.join("1111111111111111.json").exists());
    assert!(
        fs::read(history.join("2222222222222222.json")).unwrap() == newest_before,
        "new archive bytes must be preserved"
    );
}

/// Retain a replayable consumer with two owned archives before simulating index loss.
async fn archived_consumer() -> Fixture {
    let fixture = Fixture::new();
    let oldest = live_state("1111111111111111", 1);
    let newest = live_state("2222222222222222", 2);

    fixture.publish(&oldest, 24, true).unwrap();
    fixture.publish(&newest, 24, true).unwrap();
    preview(&fixture.0, false, &[]).await.unwrap();

    fixture
}

/// Exercise the real generator after losing only its index, including ownership cleanup.
async fn assert_missing_index_preserves_archives(locked: bool, no_history: bool) {
    // Arrange
    let fixture = archived_consumer().await;
    let history = fixture.0.join("docs/history");
    let index = history.join("index.json");
    let before = actual_owned_digests(&fixture.0);

    fs::remove_file(&index).unwrap();

    // Act
    let result = preview_with_policy(&fixture.0, locked, no_history, &[]).await;

    // Assert
    let error = result.unwrap_err().to_string();

    assert!(error.contains("restore the history index"), "{error}");
    assert!(!index.exists());
    assert_eq!(fs::read_dir(&history).unwrap().count(), 2);

    for (path, expected) in before {
        if path != "docs/history/index.json" {
            assert_eq!(
                file_sha256(fixture.0.join(&path)).unwrap(),
                expected,
                "{path}"
            );
        }
    }
}

#[tokio::test]
async fn offline_generation_preserves_owned_archives_when_the_index_is_missing() {
    assert_missing_index_preserves_archives(false, false).await;
}

#[tokio::test]
async fn locked_replay_preserves_owned_archives_when_the_index_is_missing() {
    assert_missing_index_preserves_archives(true, false).await;
}

#[tokio::test]
async fn disabled_history_preserves_owned_archives_when_the_index_is_missing() {
    assert_missing_index_preserves_archives(false, true).await;
}

#[tokio::test]
async fn live_retention_rejects_an_index_omitting_an_owned_archive_even_during_adoption() {
    // Arrange
    let fixture = archived_consumer().await;
    let index_path = fixture.0.join("docs/history/index.json");
    let mut index: HistoryIndex = read_json(&index_path).unwrap();

    index.states.pop().unwrap();
    fs::write(&index_path, serde_json::to_vec(&index).unwrap()).unwrap();
    let before = actual_owned_digests(&fixture.0);
    let mut transaction = Transaction::begin(&fixture.0).unwrap();
    let state = live_state("3333333333333333", 3);

    // Act
    let result = stage_history(
        &mut transaction,
        &fixture.0,
        Path::new("docs"),
        (&state, &document_bytes(&state, false).unwrap()),
        limited(1),
        true,
        true,
    );

    // Assert
    let error = result.unwrap_err().to_string();

    assert!(error.contains("restore the history index"), "{error}");
    assert_eq!(actual_owned_digests(&fixture.0), before);
}

#[test]
fn changing_the_docs_path_cannot_silently_discard_previous_archives() {
    // Arrange
    let fixture = Fixture::new();
    let state = live_state("1111111111111111", 1);

    fixture.publish(&state, 24, true).unwrap();
    let before = actual_owned_digests(&fixture.0);
    let mut transaction = Transaction::begin(&fixture.0).unwrap();

    // Act
    let result = stage_history(
        &mut transaction,
        &fixture.0,
        Path::new("site"),
        (&state, &document_bytes(&state, false).unwrap()),
        limited(24),
        false,
        false,
    );

    // Assert
    let error = result.unwrap_err().to_string();

    assert!(
        error.contains("docs/history/1111111111111111.json"),
        "{error}"
    );
    assert_eq!(actual_owned_digests(&fixture.0), before);
}

#[test]
fn live_retention_compares_instants_across_rfc3339_offsets() {
    // Arrange
    let fixture = Fixture::new();
    let mut latest = live_state("2222222222222222", 1);

    latest.generated_at = "2026-09-01T22:00:00.001-03:00".into();
    fixture.publish(&latest, 1, true).unwrap();
    let mut earlier = live_state("1111111111111111", 2);

    earlier.generated_at = "2026-09-02T03:00:00+02:00".into();

    // Act
    let result = fixture.publish(&earlier, 1, true);

    // Assert
    result.unwrap();
    let index = load_history(&fixture.0.join("docs/history")).unwrap();

    assert_eq!(index.states.len(), 1);
    assert_eq!(index.states[0].hash, latest.semantic_hash);
    assert_eq!(index.states[0].generated_at, latest.generated_at);
}

#[test]
fn live_retention_rejects_an_invalid_archive_timestamp_before_deleting_anything() {
    // Arrange
    let fixture = Fixture::new();
    let mut invalid = live_state("1111111111111111", 1);

    invalid.generated_at = "2026-02-29T12:00:00Z".into();
    let mut valid = invalid.clone();

    valid.generated_at = "2026-02-28T12:00:00Z".into();
    fixture.publish(&valid, 1, true).unwrap();
    let history = fixture.0.join("docs/history");
    let index_path = history.join("index.json");
    let mut index: HistoryIndex = read_json(&index_path).unwrap();

    index.states[0]
        .generated_at
        .clone_from(&invalid.generated_at);
    let archive_path = history.join(&index.states[0].file);

    fs::write(&index_path, serde_json::to_vec(&index).unwrap()).unwrap();
    fs::write(&archive_path, serde_json::to_vec(&invalid).unwrap()).unwrap();
    let before = actual_owned_digests(&fixture.0);
    let latest = live_state("2222222222222222", 2);

    // Act
    let result = fixture.publish(&latest, 1, true);

    // Assert
    assert_eq!(result.unwrap_err().to_string(), "invalid archive timestamp");
    assert_eq!(actual_owned_digests(&fixture.0), before);
}

#[test]
fn live_retention_reuses_lowercase_archive_identity() {
    let fixture = Fixture::new();
    let original = live_state("abcdef0123456789", 1);
    let current = live_state("ABCDEF0123456789", 2);
    fixture.publish(&original, 24, true).unwrap();
    let before = actual_owned_digests(&fixture.0);

    let result = fixture.publish(&current, 24, true);

    assert!(
        result.is_ok(),
        "case-only hash change must reuse the archive"
    );
    assert_eq!(actual_owned_digests(&fixture.0), before);
}

/// Publish one live day under the daily policy.
fn publish_daily(
    fixture: &Fixture,
    state: &ProfileState,
    limit: usize,
    append: bool,
) -> Option<sourcefield_core::HistoryLimitReached> {
    let mut transaction = Transaction::begin(&fixture.0).unwrap();
    let reached = stage_history(
        &mut transaction,
        &fixture.0,
        Path::new("docs"),
        (state, &document_bytes(state, false).unwrap()),
        HistoryRetention {
            limit,
            daily_days: Some(3),
        },
        append,
        false,
    )
    .unwrap();
    transaction.commit().unwrap();

    reached
}

/// A live state on a day relative to 1 September 2026.
fn numbered_state(offset: i64) -> ProfileState {
    let mut state = live_state(&format!("{:016X}", offset + 1), 1);
    let moment = OffsetDateTime::parse(&state.generated_at, &Rfc3339).unwrap();

    state.generated_at = (moment + time::Duration::days(offset))
        .format(&Rfc3339)
        .unwrap();

    state
}

fn archived_days(history: &Path) -> Vec<String> {
    let mut days = load_history(history)
        .unwrap()
        .states
        .iter()
        .map(|entry| entry.generated_at[..10].to_string())
        .collect::<Vec<_>>();

    days.sort();

    days
}

fn recorded(history: &Path) -> sourcefield_core::Timeline {
    let index = load_history(history).unwrap();

    history::load_timeline(history, &index).unwrap().unwrap()
}

#[test]
fn the_daily_policy_starts_from_archives_and_survives_every_other_run() {
    // Arrange
    let fixture = Fixture::new();
    let history = fixture.0.join("docs/history");

    fixture.publish(&numbered_state(0), 24, true).unwrap();
    fixture.publish(&numbered_state(1), 24, true).unwrap();
    assert!(!history.join("timeline.json").exists());

    // Act
    for offset in 2..12 {
        publish_daily(&fixture, &numbered_state(offset), 24, true);
    }

    // Assert
    assert_eq!(recorded(&history).dates.len(), 12);
    assert_eq!(
        archived_days(&history),
        [
            "2026-09-01",
            "2026-09-07",
            "2026-09-10",
            "2026-09-11",
            "2026-09-12"
        ]
    );
    let before = actual_owned_digests(&fixture.0);

    // Previews, disabled history and a removed setting keep the record.
    publish_daily(&fixture, &numbered_state(20), 24, false);
    fixture.publish(&numbered_state(20), 24, false).unwrap();
    assert_eq!(actual_owned_digests(&fixture.0), before);
    fixture.publish(&numbered_state(20), 24, true).unwrap();
    assert_eq!(recorded(&history).dates.len(), 12);
}

#[test]
fn the_limit_turns_weeks_into_months_and_then_reports_without_removing() {
    let fixture = Fixture::new();
    let history = fixture.0.join("docs/history");

    for offset in 0..40 {
        publish_daily(&fixture, &numbered_state(offset), 24, true);
    }

    // Two of nine states have to go: the oldest weeks after the first state.
    assert_eq!(publish_daily(&fixture, &numbered_state(40), 7, true), None);
    let before = archived_days(&history);
    assert_eq!(
        before,
        [
            "2026-09-01",
            "2026-09-21",
            "2026-09-28",
            "2026-10-05",
            "2026-10-09",
            "2026-10-10",
            "2026-10-11"
        ]
    );
    let archives = actual_owned_digests(&fixture.0);

    // Three daily states and two monthly ones do not fit into four.
    let reached = publish_daily(&fixture, &numbered_state(41), 4, true).unwrap();

    assert_eq!(reached.required, 5);
    let message = history::limit_message(reached, 4);
    assert!(
        message.contains("history_limit is too small: 5"),
        "{message}"
    );
    assert_eq!(archived_days(&history), before);
    assert_eq!(recorded(&history).dates.len(), 42);
    let after = actual_owned_digests(&fixture.0);
    let changed = archives
        .iter()
        .filter(|(path, digest)| after.get(*path) != Some(*digest))
        .filter(|(path, _)| *path != ".sourcefield-owned.json")
        .map(|(path, _)| path.as_str())
        .collect::<Vec<_>>();
    assert_eq!(changed, ["docs/history/timeline.json"]);

    assert_eq!(publish_daily(&fixture, &numbered_state(42), 24, true), None);
    assert!(archived_days(&history).contains(&"2026-10-13".to_string()));
}

#[test]
fn a_timeline_outside_the_index_stops_the_run() {
    let fixture = Fixture::new();
    let index_path = fixture.0.join("docs/history/index.json");

    publish_daily(&fixture, &numbered_state(0), 24, true);
    let mut index: HistoryIndex = read_json(&index_path).unwrap();
    index.timeline = None;
    fs::write(&index_path, serde_json::to_vec(&index).unwrap()).unwrap();

    let error = fixture
        .publish(&numbered_state(1), 24, true)
        .unwrap_err()
        .to_string();

    assert!(error.contains("timeline.json is unlisted"), "{error}");
}

#[test]
fn a_withdrawn_timeline_starts_again_from_the_retained_archives() {
    let fixture = Fixture::new();
    let history = fixture.0.join("docs/history");

    for offset in 0..6 {
        publish_daily(&fixture, &numbered_state(offset), 24, true);
    }

    // The documented withdrawal: one archive left, then the record and its index field removed.
    fixture.publish(&numbered_state(6), 1, true).unwrap();
    let mut index: HistoryIndex = read_json(&history.join("index.json")).unwrap();
    index.timeline = None;
    fs::remove_file(history.join("timeline.json")).unwrap();
    fs::write(
        history.join("index.json"),
        serde_json::to_vec(&index).unwrap(),
    )
    .unwrap();
    let mut transaction = Transaction::begin(&fixture.0).unwrap();
    let state = numbered_state(7);
    stage_history(
        &mut transaction,
        &fixture.0,
        Path::new("docs"),
        (&state, &document_bytes(&state, false).unwrap()),
        limited(1),
        true,
        true,
    )
    .unwrap();
    transaction.commit().unwrap();
    assert!(!history.join("timeline.json").exists());

    publish_daily(&fixture, &numbered_state(8), 24, true);

    assert_eq!(recorded(&history).dates, ["2026-09-08", "2026-09-09"]);
}

/// Fill the writer to its maximum without paying for a second durable transaction.
#[test]
fn the_writer_reaches_the_configurable_maximum() {
    let fixture = Fixture::new();
    let history = fixture.0.join("docs/history");
    let maximum = sourcefield_core::MAX_HISTORY_ENTRIES;

    write_history(&history, maximum);
    let files = fs::read_dir(&history)
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_str().unwrap();

            (format!("docs/history/{name}"), file_sha256(&path).unwrap())
        })
        .collect::<BTreeMap<_, _>>();
    let manifest = serde_json::json!({"schema_version": 1, "files": files});
    fs::write(
        fixture.0.join(".sourcefield-owned.json"),
        manifest.to_string(),
    )
    .unwrap();

    fixture
        .publish(&live_state("FFFFFFFFFFFFFFFF", 30), maximum, true)
        .unwrap();

    assert_eq!(load_history(&history).unwrap().states.len(), maximum);
    assert!(history.join("ffffffffffffffff.json").exists());
    assert!(!history.join("0000000000000000.json").exists());
}

/// Run Git without the developer's identity, hooks or signing settings.
fn git(root: &Path, arguments: &[&str]) {
    let status = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args([
            "-c",
            "user.name=Example",
            "-c",
            "user.email=example@example.invalid",
        ])
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(arguments)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .status()
        .unwrap();

    assert!(status.success());
}

/// Rewrite a current state to the unversioned format with an unprefixed project.
fn legacy_document(state: &ProfileState, id: &str) -> serde_json::Value {
    let mut document = serde_json::to_value(state).unwrap();
    let object = document.as_object_mut().unwrap();

    object.remove("schema_version");
    object.remove("organizations");
    object.insert("schema".into(), 2.into());

    let text = document.to_string().replace(id, "project:legacy");
    let mut document: serde_json::Value = serde_json::from_str(&text).unwrap();
    for node in document["nodes"].as_array_mut().unwrap() {
        node.as_object_mut().unwrap().remove("icon");
    }

    document
}

/// A consumer whose Git history holds a sample, two legacy days and the published state.
fn committed_consumer() -> (Fixture, PathBuf, String) {
    let fixture = Fixture::new();
    let config = fixture.0.join("profile.toml");
    let path = fixture.0.join("docs/profile-state.json");
    let mut current = numbered_state(10);
    let project = current
        .nodes
        .iter()
        .find(|node| node.kind == sourcefield_core::NodeKind::Project)
        .unwrap()
        .id
        .clone();
    let scoped = "project:example-labs/legacy".to_string();
    let text = serde_json::to_string(&current)
        .unwrap()
        .replace(&format!("\"{project}\""), &format!("\"{scoped}\""));

    current = serde_json::from_str(&text).unwrap();
    fs::write(
        &config,
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../config/profile.toml"
        ))
        .replace(
            "history_limit = 24",
            "history_limit = 24\nhistory_daily_days = 20",
        ),
    )
    .unwrap();
    git(&fixture.0, &["init", "--quiet"]);
    fs::create_dir_all(path.parent().unwrap()).unwrap();

    for (offset, mode) in [
        (0, SnapshotMode::Preview),
        (1, SnapshotMode::Live),
        (2, SnapshotMode::Live),
    ] {
        let mut state = current.clone();
        let moment = numbered_state(offset);

        state.generated_at = moment.generated_at;
        state.semantic_hash = moment.semantic_hash;
        state.mode = mode;
        fs::write(&path, legacy_document(&state, &scoped).to_string()).unwrap();
        git(&fixture.0, &["add", "docs/profile-state.json"]);
        git(&fixture.0, &["commit", "--quiet", "-m", "state"]);
    }

    fs::remove_file(&path).unwrap();
    let mut transaction = Transaction::begin(&fixture.0).unwrap();
    let bytes = document_bytes(&current, false).unwrap();
    transaction
        .stage_checked("docs/profile-state.json", &bytes, None)
        .unwrap();
    stage_history(
        &mut transaction,
        &fixture.0,
        Path::new("docs"),
        (&current, &bytes),
        limited(24),
        true,
        false,
    )
    .unwrap();
    transaction.commit().unwrap();

    (fixture, config, scoped)
}

fn import(fixture: &Fixture, config: &Path) -> Result<()> {
    history::import(&history::ImportOptions {
        root: &fixture.0,
        config,
        docs: Path::new("docs"),
    })
}

#[test]
fn git_import_adds_live_days_with_present_names_and_changes_nothing_twice() {
    let (fixture, config, scoped) = committed_consumer();
    let history = fixture.0.join("docs/history");
    let published = fs::read(fixture.0.join("docs/profile-state.json")).unwrap();

    import(&fixture, &config).unwrap();

    assert_eq!(
        archived_days(&history),
        ["2026-09-02", "2026-09-03", "2026-09-11"]
    );
    let timeline = recorded(&history);
    assert_eq!(timeline.dates, ["2026-09-02", "2026-09-03", "2026-09-11"]);
    assert_eq!(timeline.inventory_days().len(), 1, "a rename is no change");
    let oldest: ProfileState = read_json(&history.join("0000000000000002.json")).unwrap();
    assert!(oldest.nodes.iter().any(|node| node.id == scoped));
    assert_eq!(
        fs::read(fixture.0.join("docs/profile-state.json")).unwrap(),
        published
    );

    let before = actual_owned_digests(&fixture.0);
    import(&fixture, &config).unwrap();
    assert_eq!(actual_owned_digests(&fixture.0), before);

    // Ignored build output is absent in a fresh clone and must stay owned.
    let ownership = fixture.0.join(".sourcefield-owned.json");
    let mut manifest: serde_json::Value = read_json(&ownership).unwrap();
    manifest["files"]["docs/pkg/ignored.wasm"] = "0".repeat(64).into();
    fs::write(&ownership, manifest.to_string()).unwrap();
    import(&fixture, &config).unwrap();
    let after: serde_json::Value = read_json(&ownership).unwrap();
    assert_eq!(after["files"], manifest["files"]);
    assert!(!fixture.0.join("docs/pkg").exists());
}

#[test]
fn git_import_requires_the_daily_policy_and_enough_room() {
    let (fixture, config, _) = committed_consumer();
    let text = fs::read_to_string(&config).unwrap();
    let before = actual_owned_digests(&fixture.0);

    fs::write(&config, text.replace("history_daily_days = 20", "")).unwrap();
    let missing = import(&fixture, &config).unwrap_err().to_string();
    let tight = text.replace("history_limit = 24", "history_limit = 2");
    fs::write(&config, tight.replace("days = 20", "days = 1")).unwrap();
    let small = import(&fixture, &config);

    assert!(missing.contains("history_daily_days"), "{missing}");
    // One daily state plus one per month still fits. Both September states share a month.
    assert!(small.is_ok());
    assert_ne!(actual_owned_digests(&fixture.0), before);
}
