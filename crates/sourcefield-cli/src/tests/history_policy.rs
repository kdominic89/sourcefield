//! Keep the recorded history complete through publication, conversion and ownership cleanup.

use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

use sourcefield_core::{History, Timeline};
use sourcefield_workspace::{HistoryEntry, HistoryIndex};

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

    /// A consumer that an earlier version published, with owned archives of these states.
    fn archived(states: &[ProfileState], timeline: Option<&Timeline>) -> Self {
        let fixture = Self::new();
        let history = fixture.0.join("docs/history");

        write_archives(&history, states, timeline);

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
    }

    /// Publish through the production helper so ownership removal is part of the assertion.
    fn publish(&self, state: Option<&ProfileState>) -> Result<()> {
        self.publish_to("docs", state)
    }

    fn publish_to(&self, docs: &str, state: Option<&ProfileState>) -> Result<()> {
        let mut transaction = Transaction::begin(&self.0)?;

        history::stage(&mut transaction, &self.0, Path::new(docs), state, false)?;
        transaction.commit()?;

        Ok(())
    }

    fn directory(&self) -> PathBuf {
        self.0.join("docs/history")
    }

    fn file(&self) -> PathBuf {
        self.directory().join("history.jsonl")
    }

    fn text(&self) -> String {
        fs::read_to_string(self.file()).unwrap()
    }

    /// Read the published file back.
    fn recorded(&self) -> (History, Vec<ProfileState>) {
        let mut states = Vec::new();
        let history = history::load(&self.directory(), |state| states.push(state)).unwrap();

        (history, states)
    }

    fn days(&self) -> Vec<String> {
        self.recorded()
            .1
            .iter()
            .map(|state| state.generated_at[..10].to_string())
            .collect()
    }

    /// Require a refused publication that leaves every file as it was.
    fn refuses(&self, state: Option<&ProfileState>, reason: &str) {
        let before = every_file(&self.0);
        let error = format!("{:#}", self.publish(state).unwrap_err());

        assert!(error.contains(reason), "{error}");
        assert!(every_file(&self.0) == before, "every file must remain");
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // A cleanup error must not replace the history invariant failure.
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn every_file(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut directories = vec![root.to_path_buf()];

    while let Some(directory) = directories.pop() {
        for entry in fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();

            if path.is_dir() {
                directories.push(path);
            } else {
                let bytes = fs::read(&path).unwrap();
                files.insert(path, bytes);
            }
        }
    }

    files
}

/// Write the separate files of earlier versions, newest state first.
fn write_archives(directory: &Path, states: &[ProfileState], timeline: Option<&Timeline>) {
    let mut index = HistoryIndex {
        timeline: timeline.map(|_| "timeline.json".into()),
        ..HistoryIndex::default()
    };

    fs::create_dir_all(directory).unwrap();

    for state in states.iter().rev() {
        let file = format!("{}.json", state.semantic_hash.to_ascii_lowercase());

        fs::write(directory.join(&file), serde_json::to_vec(state).unwrap()).unwrap();
        index.states.push(HistoryEntry {
            state_schema: None,
            hash: state.semantic_hash.clone(),
            generated_at: state.generated_at.clone(),
            file,
            node_count: state.nodes.len(),
            edge_count: state.edges.len(),
        });
    }

    if let Some(timeline) = timeline {
        fs::write(
            directory.join("timeline.json"),
            serde_json::to_vec(timeline).unwrap(),
        )
        .unwrap();
    }

    write_index(directory, &index);
}

fn read_index(directory: &Path) -> HistoryIndex {
    read_json(&directory.join("index.json")).unwrap()
}

fn write_index(directory: &Path, index: &HistoryIndex) {
    fs::write(
        directory.join("index.json"),
        serde_json::to_vec(index).unwrap(),
    )
    .unwrap();
}

/// A synthetic live state on a day relative to 1 September 2026.
fn numbered_state(offset: i64) -> ProfileState {
    let config = sourcefield_core::load_config(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../config/profile.toml"
    ))
    .unwrap();
    let mut state = build_state(&config, &Snapshot::default(), "1970-01-01T00:00:00Z").unwrap();
    let first = OffsetDateTime::parse("2026-09-01T12:00:00Z", &Rfc3339).unwrap();

    state.mode = SnapshotMode::Live;
    state.semantic_hash = format!("{:016X}", offset + 1);
    state.generated_at = (first + time::Duration::days(offset))
        .format(&Rfc3339)
        .unwrap();

    state
}

fn values(states: &[ProfileState]) -> Vec<serde_json::Value> {
    states
        .iter()
        .map(|state| serde_json::to_value(state).unwrap())
        .collect()
}

#[test]
fn archives_become_one_file_with_every_state_and_number() {
    let states = [0, 2, 3].map(numbered_state);
    // The second day has numbers, but its archive was removed by the earlier retention.
    let timeline = Timeline::new()
        .record(&[0, 1, 2, 3].map(numbered_state))
        .unwrap();
    let fixture = Fixture::archived(&states, Some(&timeline));

    fixture.publish(None).unwrap();

    let (history, restored) = fixture.recorded();
    assert_eq!(values(&restored), values(&states));
    assert_eq!(history.timeline(), &timeline);
    assert_eq!(fs::read_dir(fixture.directory()).unwrap().count(), 1);

    let before = every_file(&fixture.0);
    fixture.publish(None).unwrap();
    assert!(
        every_file(&fixture.0) == before,
        "a second run changes nothing"
    );
}

#[test]
fn archives_without_numbers_supply_those_of_their_days() {
    let fixture = Fixture::archived(&[0, 2].map(numbered_state), None);

    fixture.publish(Some(&numbered_state(3))).unwrap();

    let (history, _) = fixture.recorded();
    assert_eq!(
        history.timeline().dates,
        ["2026-09-01", "2026-09-03", "2026-09-04"]
    );
    assert_eq!(history.len(), 3);
}

#[test]
fn both_state_schemas_share_one_file() {
    let fixture = Fixture::archived(&[numbered_state(0)], None);
    let mut config = fixture_config();
    config.version = 2;
    config.distributions.push(
        toml::from_str(
            r#"
        id = "toolkit"
        domain = "personal"
        provider = "npm"
        family = "ui"
        label = "Public modules"
        members = [{ name = "toolkit", planned = true }]
    "#,
        )
        .unwrap(),
    );
    let current = build_state(&config, &Snapshot::default(), "2026-09-06T12:00:00Z").unwrap();

    fixture.publish(Some(&current)).unwrap();

    let schemas = fixture
        .recorded()
        .1
        .iter()
        .map(|state| state.schema)
        .collect::<Vec<_>>();
    assert_eq!(schemas, [3, 4]);
}

#[test]
fn a_live_state_adds_one_line_and_changes_no_other() {
    let fixture = Fixture::new();

    fixture.publish(Some(&numbered_state(0))).unwrap();
    let first = fixture.text();
    fixture.publish(Some(&numbered_state(1))).unwrap();
    let second = fixture.text();

    assert!(second.starts_with(&first));
    assert_eq!(second.lines().count(), 2);
    assert!(second.len() < first.len() * 2);

    // A repeated run of the same day records the numbers only.
    let mut again = numbered_state(1);
    again.generated_at = "2026-09-02T18:00:00Z".into();
    fixture.publish(Some(&again)).unwrap();
    assert_eq!(fixture.text(), second);

    fixture.publish(None).unwrap();
    assert_eq!(fixture.text(), second);
}

#[tokio::test]
async fn live_generation_without_history_adds_nothing() {
    // Arrange
    let fixture = Fixture::new();

    fixture.publish(Some(&numbered_state(0))).unwrap();
    let before = fixture.text();
    let config_path = fixture.0.join("profile.toml");
    let snapshot_path = fixture.0.join("offline-snapshot.json");
    let snapshot = Snapshot {
        mode: SnapshotMode::Live,
        fetched_at: "2026-10-01T00:00:00Z".into(),
        ..Snapshot::default()
    };

    fs::write(
        &config_path,
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../config/profile.toml"
        )),
    )
    .unwrap();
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
    generate_with_collection(
        options,
        CollectionAccess::default(),
        async |_, _, _, _, _| Ok(snapshot),
    )
    .await
    .unwrap();

    // Assert
    assert_eq!(fixture.text(), before);
}

#[test]
fn a_damaged_file_stops_the_run_and_stays_as_it_is() {
    let fixture = Fixture::new();

    fixture.publish(Some(&numbered_state(0))).unwrap();
    fixture.publish(Some(&numbered_state(1))).unwrap();
    let text = fixture.text();

    for damaged in [
        text[..text.len() - 20].to_string(),
        text.replacen("\"version\":1", "\"version\":2", 1),
        text.lines()
            .skip(1)
            .map(|line| format!("{line}\n"))
            .collect(),
        format!("{text}{{broken\n"),
    ] {
        fs::write(fixture.file(), damaged).unwrap();
        fixture.refuses(Some(&numbered_state(2)), "restore the last published file");
        fixture.refuses(None, "restore the last published file");
    }
}

#[test]
fn a_recorded_state_must_be_valid() {
    let fixture = Fixture::new();
    let mut state = numbered_state(0);

    state.nodes[0].radius = -1.0;

    assert!(fixture.publish(Some(&state)).is_err());
    assert!(!fixture.directory().exists());
}

#[test]
fn a_missing_file_is_not_taken_for_a_first_run() {
    let fixture = Fixture::new();

    fixture.publish(Some(&numbered_state(0))).unwrap();
    fs::remove_file(fixture.file()).unwrap();

    fixture.refuses(Some(&numbered_state(1)), "history.jsonl is missing");
    fixture.refuses(None, "history.jsonl is missing");
}

#[test]
fn a_run_that_stops_after_the_conversion_keeps_the_archives() {
    let fixture = Fixture::archived(&[numbered_state(0), numbered_state(1)], None);
    let before = every_file(&fixture.0);

    {
        let mut transaction = Transaction::begin(&fixture.0).unwrap();
        history::stage(
            &mut transaction,
            &fixture.0,
            Path::new("docs"),
            Some(&numbered_state(2)),
            false,
        )
        .unwrap();
    }

    assert!(every_file(&fixture.0) == before, "every file must remain");
}

#[test]
fn archives_beside_a_converted_file_are_not_removed() {
    let fixture = Fixture::archived(&[numbered_state(0)], None);

    fs::write(fixture.file(), "").unwrap();

    fixture.refuses(Some(&numbered_state(1)), "not part of the current one");
}

#[test]
fn an_emptied_file_starts_a_new_history() {
    let fixture = Fixture::new();

    fixture.publish(Some(&numbered_state(0))).unwrap();
    fs::write(fixture.file(), "").unwrap();
    fixture.refuses(Some(&numbered_state(1)), "modified");

    let mut transaction = Transaction::begin(&fixture.0).unwrap();
    history::stage(
        &mut transaction,
        &fixture.0,
        Path::new("docs"),
        Some(&numbered_state(1)),
        true,
    )
    .unwrap();
    transaction.commit().unwrap();

    assert_eq!(fixture.days(), ["2026-09-02"]);
}

#[test]
fn another_docs_path_cannot_leave_the_history_behind() {
    let current = Fixture::new();
    current.publish(Some(&numbered_state(0))).unwrap();
    let archived = Fixture::archived(&[numbered_state(0)], None);

    for (fixture, name) in [
        (current, "history.jsonl"),
        (archived, "0000000000000001.json"),
    ] {
        let before = every_file(&fixture.0);
        let error = fixture.publish_to("site", None).unwrap_err().to_string();

        assert!(error.contains(&format!("docs/history/{name}")), "{error}");
        assert!(every_file(&fixture.0) == before, "every file must remain");
    }
}

type Damage = fn(&Path);

#[test]
fn incomplete_archives_are_not_converted() {
    let states = [0, 1].map(numbered_state);
    let timeline = Timeline::new().record(&states).unwrap();
    let cases: [(&str, Damage); 9] = [
        ("is missing", |history| {
            fs::remove_file(history.join("index.json")).unwrap();
        }),
        ("is missing", |history| {
            let mut index = read_index(history);
            index.states.pop();
            write_index(history, &index);
        }),
        ("timeline.json is missing", |history| {
            let mut index = read_index(history);
            index.timeline = None;
            write_index(history, &index);
        }),
        ("parse JSON file", |history| {
            fs::write(history.join("index.json"), "{broken").unwrap();
        }),
        ("parse JSON file", |history| {
            fs::write(history.join("0000000000000001.json"), "{broken").unwrap();
        }),
        ("does not match archived state", |history| {
            let mut index = read_index(history);
            index.states[0].node_count += 1;
            write_index(history, &index);
        }),
        ("entry schema mismatch", |history| {
            let mut index = read_index(history);
            index.states[0].state_schema = Some(4);
            write_index(history, &index);
        }),
        ("duplicate hashes", |history| {
            let mut index = read_index(history);
            index.states.push(index.states[0].clone());
            write_index(history, &index);
        }),
        ("invalid history hash or filename", |history| {
            let mut index = read_index(history);
            index.states.push(HistoryEntry {
                file: "../0123456789abcdef.json".into(),
                ..index.states[0].clone()
            });
            write_index(history, &index);
        }),
    ];

    for (reason, damage) in cases {
        let fixture = Fixture::archived(&states, Some(&timeline));

        damage(&fixture.directory());
        fixture.refuses(Some(&numbered_state(2)), reason);
    }
}

#[test]
fn archives_are_ordered_by_instant_across_time_zones() {
    let mut later = numbered_state(0);
    let mut earlier = numbered_state(1);

    later.generated_at = "2026-09-01T22:00:00.001-03:00".into();
    earlier.generated_at = "2026-09-02T03:00:00+02:00".into();
    let fixture = Fixture::archived(&[later.clone(), earlier.clone()], None);

    fixture.publish(None).unwrap();

    assert_eq!(values(&fixture.recorded().1), values(&[earlier, later]));
}

#[test]
fn the_largest_earlier_history_is_converted() {
    let directory = Fixture::new();
    let state = numbered_state(0);
    let states = (0..1_025)
        .map(|second| ProfileState {
            semantic_hash: format!("{second:016X}"),
            generated_at: (OffsetDateTime::parse(&state.generated_at, &Rfc3339).unwrap()
                + time::Duration::seconds(second))
            .format(&Rfc3339)
            .unwrap(),
            ..state.clone()
        })
        .collect::<Vec<_>>();
    let full = directory.0.join("full");
    let excess = directory.0.join("excess");

    write_archives(&full, &states[1..], None);
    write_archives(&excess, &states, None);

    assert_eq!(history::load(&full, |_| ()).unwrap().len(), 1_024);
    assert!(history::load(&excess, |_| ()).is_err());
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
    document["presentation"]
        .as_object_mut()
        .unwrap()
        .remove("order");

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
    for id in &mut current.presentation.order.projects {
        if *id == "project:legacy" {
            id.clone_from(&scoped);
        }
    }
    fs::write(
        &config,
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../config/profile.toml"
        )),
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
    history::stage(
        &mut transaction,
        &fixture.0,
        Path::new("docs"),
        Some(&current),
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
    let published = fs::read(fixture.0.join("docs/profile-state.json")).unwrap();

    import(&fixture, &config).unwrap();

    let days = ["2026-09-02", "2026-09-03", "2026-09-11"];
    let (history, states) = fixture.recorded();
    assert_eq!(fixture.days(), days);
    assert_eq!(history.timeline().dates, days);
    let later = history
        .timeline()
        .changes
        .iter()
        .filter(|change| change.date != days[0]);
    assert_eq!(later.count(), 0, "a rename is no change");
    let oldest = &states[0];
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
