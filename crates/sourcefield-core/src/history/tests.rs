use serde_json::json;

use super::*;
use crate::{Config, Snapshot, SnapshotMode, build_state};

/// Lines, restored states and numbers that the browser and the artifact validator check too.
const SHARED: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/history.json"
));

fn read(text: &str) -> Result<(History, Vec<ProfileState>), ValidationError> {
    let mut states = Vec::new();
    let history = History::read(text, |state| {
        states.push(state);

        Ok::<_, ValidationError>(())
    })?;

    Ok((history, states))
}

fn values(states: &[ProfileState]) -> Vec<Value> {
    states
        .iter()
        .map(|state| {
            // Text keeps the short form of numbers that the published files have.
            serde_json::from_str(&serde_json::to_string(state).unwrap()).unwrap()
        })
        .collect()
}

/// A state with only the given projects and edges, in this order.
fn state(at: &str, hash: &str, projects: &[(&str, Option<&str>)], edges: &[&str]) -> ProfileState {
    let config: Config = toml::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/earlier/profile.toml"
    )))
    .unwrap();
    let source = build_state(&config, &Snapshot::default(), at).unwrap();
    let mut document = serde_json::to_value(&source).unwrap();
    let fields = document.as_object_mut().unwrap();
    let node = source
        .nodes
        .iter()
        .find(|node| node.kind == crate::NodeKind::Project)
        .unwrap();

    for list in [
        "organizations",
        "interests",
        "learning",
        "sources",
        "activity",
        "packages",
        "warnings",
    ] {
        fields.insert(list.into(), json!([]));
    }

    fields.remove("icons");
    fields.remove("release_lines");
    fields.insert("semantic_hash".into(), hash.into());
    fields.insert(
        "nodes".into(),
        projects
            .iter()
            .map(|(id, url)| {
                let mut node = serde_json::to_value(node).unwrap();

                node["id"] = format!("project:{id}").into();
                node["label"] = (*id).into();
                node["url"] = (*url).into();
                node["details"] = json!([]);

                node
            })
            .collect(),
    );
    fields.insert(
        "edges".into(),
        edges
            .iter()
            .map(|to| {
                json!({"from": "project:one", "to": format!("project:{to}"), "kind": "contains",
                    "weight": 0.35, "show_in_readme": false})
            })
            .collect(),
    );

    let mut state: ProfileState = serde_json::from_value(document).unwrap();
    state.mode = SnapshotMode::Live;

    state
}

/// Every kind of change: added, changed, reordered, removed and repeated entries.
fn states() -> Vec<ProfileState> {
    let link = Some("https://github.com/example/one");

    vec![
        state(
            "2026-09-02T08:00:00.1234567Z",
            "0000000000000001",
            &[("one", link), ("two", None)],
            &["two", "two"],
        ),
        state(
            "2026-09-02T20:00:00Z",
            "0000000000000002",
            &[("one", None), ("two", None), ("nine", None), ("four", None)],
            &["two", "two", "nine"],
        ),
        state(
            "2026-09-04T01:00:00+02:00",
            "0000000000000003",
            &[("four", link), ("one", None), ("nine", None)],
            &["nine"],
        ),
        state(
            "2026-09-05T08:00:00Z",
            "0000000000000003",
            &[("four", link), ("one", None), ("nine", None)],
            &["nine"],
        ),
    ]
}

/// Numbers with a day before the first state, one between two states and a lost counter.
fn numbers() -> Timeline {
    let series = |id: &str, values: [Option<u64>; 5]| {
        json!({"provider": "nuget", "id": id, "kind": "downloads", "period": "lifetime",
            "values": values})
    };
    let package = |date: &str, kind: &str, id: &str| json!({"date": date, "kind": kind, "provider": "nuget", "id": id});

    serde_json::from_value(json!({
        "schema_version": 1,
        "dates": ["2026-09-01", "2026-09-02", "2026-09-03", "2026-09-04", "2026-09-05"],
        "since": {"nuget": {"2026-09-04": "2026-09-02"}},
        "series": [
            series("Example.One", [Some(5), Some(7), Some(7), Some(9), None]),
            series("Example.Two", [None, Some(0), None, Some(1), Some(1)]),
        ],
        "changes": [
            package("2026-09-01", "package-added", "Example.One"),
            package("2026-09-02", "package-added", "Example.Two"),
            package("2026-09-05", "package-removed", "Example.One"),
        ],
    }))
    .unwrap()
}

#[test]
fn every_state_and_number_returns_from_the_shared_file() {
    let shared: Value = serde_json::from_str(SHARED).unwrap();
    let text = shared["text"].as_str().unwrap();

    let written = History::from_states(&states(), numbers()).unwrap();
    let (history, restored) = read(text).unwrap();

    assert_eq!(written.to_text().unwrap(), text);
    assert_eq!(history.to_text().unwrap(), text);
    assert_eq!(values(&restored), values(&states()));
    assert_eq!(values(&restored), *shared["states"].as_array().unwrap());
    assert_eq!(history.timeline(), &numbers());
    assert_eq!(serde_json::to_value(numbers()).unwrap(), shared["timeline"]);
    assert_eq!(history.latest_hash(), Some("0000000000000003"));
}

#[test]
fn faulty_files_are_rejected() {
    let shared: Value = serde_json::from_str(SHARED).unwrap();

    for case in shared["rejected"].as_array().unwrap() {
        let result = read(case["text"].as_str().unwrap());

        assert!(result.is_err(), "{}", case["name"]);
    }

    let repeated =
        shared["text"]
            .as_str()
            .unwrap()
            .replacen(r#""set":{"#, r#""set":{"mode":"live","#, 1);
    assert!(read(&repeated).is_err(), "repeated entry");
}

#[test]
fn a_new_day_changes_no_earlier_line() {
    let all = states();
    let mut history = History::default();

    history.record(&all[0]).unwrap();
    history.record(&all[1]).unwrap();
    let before = history.to_text().unwrap();
    history.record(&all[2]).unwrap();
    let after = history.to_text().unwrap();

    assert!(after.starts_with(&before));
    assert_eq!(after.lines().count(), 3);
}

#[test]
fn an_unchanged_state_is_recorded_once_per_day() {
    let all = states();
    let mut history = History::default();

    history.record(&all[2]).unwrap();
    let text = history.to_text().unwrap();
    let mut later = all[2].clone();
    later.generated_at = "2026-09-03T23:30:00Z".into();
    history.record(&later).unwrap();
    assert_eq!(history.to_text().unwrap(), text);

    history.record(&all[3]).unwrap();
    assert_eq!(history.len(), 2);
}

#[test]
fn an_earlier_state_cannot_follow_a_later_one() {
    let all = states();
    let mut history = History::default();

    history.record(&all[1]).unwrap();

    assert!(history.record(&all[0]).is_err());
}

#[test]
fn an_empty_file_has_no_state() {
    let (history, restored) = read("").unwrap();

    assert!(history.is_empty() && restored.is_empty());
    assert!(history.latest().unwrap().is_none());
    assert_eq!(history.to_text().unwrap(), "");
}
