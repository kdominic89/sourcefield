use super::*;
use crate::{Config, PackageSnapshot, ReleaseLine, Snapshot, SnapshotMode, build_state};

const CONFIG: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../config/profile.toml"
));

/// A state with two synthetic NuGet packages and no other package or project.
fn state(day: &str, first: Option<(&str, u64)>, second: Option<(&str, u64)>) -> ProfileState {
    let config: Config = toml::from_str(CONFIG).unwrap();
    let mut state = build_state(&config, &Snapshot::default(), "1970-01-01T00:00:00Z").unwrap();
    let mut template = state
        .nodes
        .iter()
        .find(|node| node.kind == NodeKind::Project)
        .unwrap()
        .clone();

    state.mode = SnapshotMode::Live;
    state.generated_at = format!("{day}T12:00:00Z");
    state.nodes.clear();
    state.packages.clear();
    state.release_lines.clear();
    template.id = "project:example".into();
    template.label = "Example".into();
    state.nodes.push(template.clone());

    for (id, package) in [("Example.One", first), ("Example.Two", second)] {
        let Some((version, downloads)) = package else {
            continue;
        };

        template.kind = NodeKind::Package;
        template.id = format!("package:{id}");
        template.label = id.into();
        state.nodes.push(template.clone());
        state.packages.push(PackageSnapshot {
            owner: None,
            id: id.into(),
            version: Some(version.into()),
            total_downloads: Some(downloads),
            updated_at: None,
            url: None,
        });
    }

    state
}

fn with_lines(mut state: ProfileState, versions: &[(u32, &str)]) -> ProfileState {
    let lines = versions
        .iter()
        .map(|(major, version)| ReleaseLine {
            major: *major,
            frameworks: vec![*major],
            versions: BTreeMap::from([("example.one".into(), (*version).into())]),
        })
        .collect();

    state.release_lines.insert("example/example".into(), lines);

    state
}

fn summary(timeline: &Timeline, day: &str) -> Vec<String> {
    timeline
        .changes
        .iter()
        .filter(|change| change.date == day)
        .map(|change| {
            format!(
                "{:?} {} {} {}>{}",
                change.kind,
                change.id,
                change.channel.as_deref().unwrap_or("-"),
                change.from.as_deref().unwrap_or("-"),
                change.to.as_deref().unwrap_or("-")
            )
        })
        .collect()
}

#[test]
fn every_day_keeps_its_numbers_and_only_real_changes() {
    let states = [
        state("2026-09-05", Some(("1.0.0", 10)), None),
        state("2026-09-06", Some(("1.0.0", 12)), Some(("0.1.0", 0))),
        state("2026-09-07", Some(("1.1.0", 15)), None),
    ];

    let timeline = Timeline::new().record(&states).unwrap();

    timeline.validate().unwrap();
    assert_eq!(timeline.dates, ["2026-09-05", "2026-09-06", "2026-09-07"]);
    assert_eq!(timeline.series[0].values, [Some(10), Some(12), Some(15)]);
    assert_eq!(timeline.series[1].values, [None, Some(0), None]);
    assert_eq!(
        summary(&timeline, "2026-09-06"),
        [
            "PackageAdded Example.Two - ->-",
            "Baseline Example.Two latest ->0.1.0"
        ]
    );
    assert_eq!(
        summary(&timeline, "2026-09-07"),
        [
            "PackageRemoved Example.Two - ->-",
            "Version Example.One latest 1.0.0>1.1.0"
        ]
    );
    assert_eq!(timeline.inventory_days().len(), 3);
    assert!(timeline.since.is_empty());
}

#[test]
fn a_stalled_source_is_stored_as_a_period() {
    let days = [
        ("05", 10),
        ("06", 11),
        ("07", 11),
        ("08", 11),
        ("09", 41),
        ("12", 50),
    ];
    let states =
        days.map(|(day, count)| state(&format!("2026-09-{day}"), Some(("1.0.0", count)), None));

    let timeline = Timeline::new().record(&states).unwrap();

    // Days without a record belong to the period as well.
    assert_eq!(
        timeline.since[&Provider::NuGet],
        BTreeMap::from([
            ("2026-09-09".to_string(), "2026-09-06".to_string()),
            ("2026-09-12".to_string(), "2026-09-09".to_string()),
        ])
    );
}

#[test]
fn first_release_lines_are_no_releases_but_a_later_major_is() {
    let base = |day: &str| state(day, Some(("11.0.0", 1)), None);
    let states = [
        base("2026-09-05"),
        with_lines(base("2026-09-06"), &[(11, "11.0.0"), (10, "10.9.0")]),
        with_lines(
            base("2026-09-07"),
            &[(12, "12.0.0"), (11, "11.0.0"), (10, "10.9.0")],
        ),
        // A missing source answers nothing about its lines.
        base("2026-09-08"),
        with_lines(base("2026-09-09"), &[(12, "12.0.0"), (11, "11.0.0")]),
    ];

    let timeline = Timeline::new().record(&states).unwrap();

    timeline.validate().unwrap();
    assert_eq!(
        summary(&timeline, "2026-09-06"),
        [
            "Baseline Example.One 10 ->10.9.0",
            "Baseline Example.One 11 ->11.0.0"
        ]
    );
    assert_eq!(
        summary(&timeline, "2026-09-07"),
        ["Version Example.One 12 ->12.0.0"]
    );
    assert!(summary(&timeline, "2026-09-08").is_empty());
    assert_eq!(
        summary(&timeline, "2026-09-09"),
        ["Version Example.One 10 10.9.0>-"]
    );
}

#[test]
fn a_failed_source_removes_neither_version_nor_package() {
    let mut failed = state("2026-09-06", Some(("1.0.0", 10)), None);

    failed.packages.clear();
    let timeline = Timeline::new()
        .record(&[state("2026-09-05", Some(("1.0.0", 10)), None), failed])
        .unwrap();

    assert!(summary(&timeline, "2026-09-06").is_empty());
    assert_eq!(timeline.series[0].values, [Some(10), None]);
}

#[test]
fn recording_is_repeatable_and_independent_of_the_order() {
    let states = [
        with_lines(
            state("2026-09-05", Some(("1.0.0", 10)), None),
            &[(1, "1.0.0")],
        ),
        state("2026-09-06", Some(("1.0.0", 10)), Some(("0.1.0", 0))),
        with_lines(
            state("2026-09-09", Some(("1.1.0", 15)), None),
            &[(1, "1.1.0")],
        ),
    ];
    let expected = Timeline::new().record(&states).unwrap();

    let mut backwards = Timeline::new();
    for state in states.iter().rev() {
        backwards = backwards.record([state]).unwrap();
    }

    assert_eq!(backwards, expected);
    assert_eq!(expected.record([&states[2]]).unwrap(), expected);
    let json = serde_json::to_string(&expected).unwrap();
    assert_eq!(serde_json::from_str::<Timeline>(&json).unwrap(), expected);
}

#[test]
fn the_last_state_of_a_day_replaces_the_earlier_one() {
    let morning = state("2026-09-05", Some(("1.0.0", 10)), None);
    let evening = state("2026-09-05", Some(("1.1.0", 14)), Some(("0.1.0", 0)));

    let timeline = Timeline::new().record([&morning, &evening]).unwrap();

    assert_eq!(timeline, Timeline::new().record([&evening]).unwrap());
}

#[derive(Deserialize)]
struct Case {
    name: String,
    valid: bool,
    timeline: serde_json::Value,
}

#[test]
fn every_reader_agrees_on_the_shared_cases() {
    let cases: Vec<Case> = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/timelines.json"
    )))
    .unwrap();

    for case in cases {
        let accepted = serde_json::from_value::<Timeline>(case.timeline)
            .is_ok_and(|timeline| timeline.validate().is_ok());

        assert_eq!(accepted, case.valid, "{}", case.name);
    }
}

/// Follow every day to the end of 2027 and thin after each one, as the generator does.
#[test]
fn a_simulated_history_keeps_all_numbers_changes_and_inventory_days() {
    let first = parse_date("2026-09-05").unwrap();
    let last = parse_date("2027-12-31").unwrap();
    let added = parse_date("2027-03-03").unwrap();
    let removed = parse_date("2027-05-20").unwrap();
    let mut timeline = Timeline::new();
    let mut kept: Vec<OffsetDateTime> = Vec::new();
    let total = (last - first).whole_days();

    for offset in 0..=total {
        let date = first + time::Duration::days(offset);
        let version = format!("1.{}.0", offset / 30);
        let extra = (added..removed).contains(&date).then_some(("0.1.0", 5));
        let state = state(&date.to_string(), Some((&version, offset as u64)), extra);

        timeline = timeline.record([&state]).unwrap();
        kept.push(OffsetDateTime::parse(&state.generated_at, &Rfc3339).unwrap());
        kept = crate::thin_history(&kept, &timeline.inventory_days(), 90, 1_024)
            .unwrap()
            .into_iter()
            .map(|index| kept[index])
            .collect();
    }

    timeline.validate().unwrap();
    assert_eq!(timeline.dates.len() as i64, total + 1);
    assert!(timeline.series[0].values.iter().all(Option::is_some));
    let releases = timeline
        .changes
        .iter()
        .filter(|change| change.kind == TimelineChangeKind::Version);
    assert_eq!(releases.count() as i64, total / 30);
    let days = kept.iter().map(|moment| moment.date()).collect::<Vec<_>>();
    assert_eq!(days[0], first);
    assert!(days.contains(&added) && days.contains(&removed));
    assert_eq!(days.len(), 149);
}
