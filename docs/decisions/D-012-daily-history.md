---
id: D-012
status: accepted
date: 2026-12-30
decision-makers: ["Dominic Kalkbrenner"]
consulted: []
informed: []
scope: "How does a profile keep a long history without storing a full snapshot for every day?"
supersedes: []
superseded-by: []
amends: []
amended-by: []
madr-version: "4.0.0"
doka-profile-version: "1.0"
---

# D-012 -- Separate daily history from full snapshots

## Context and Problem Statement

A published history consists of full snapshots. One per day reaches the previous maximum of 256
within a year, and the oldest day is then lost. How does a profile keep a long history without
storing a full snapshot for every day?

## Decision Drivers

- Numbers and changes stay exact for every recorded day
- Replay starts with the first published state
- Unchanged output for profiles that do not use the feature
- No silent loss when a limit is reached

## Considered Options

- Record numbers and changes separately and thin full snapshots
- Raise the snapshot limit only
- Store differences between snapshots

## Decision Outcome

Chosen option: "Record numbers and changes separately and thin full snapshots", because both small
parts can grow without a limit while full snapshots only serve replay. Recent days stay daily and
older ones weekly. Days with an added or removed project or package always stay. At the limit, the
oldest weeks become months. If that is not enough, the generator reports it and removes nothing.

The maximum rises to 1,024 snapshots. On a development machine, adding a day to 1,024 snapshots
of 376 KB took 33 to 46 seconds and the independent reader about 10 seconds. The files use
367 MB of the 1 GB that GitHub Pages allows. The browser loads the index, the daily record and
the selected snapshot. A record of 5,000 days with 22 packages has 702 KB before compression.

### Consequences

- Good, because sixteen months need about 150 snapshots instead of 480.
- Good, because a stalled source appears as a period and not as a single peak.
- Bad, because a replayed day can show the graph of the nearest retained day.
- Bad, because generators before 0.3.0 reject the new index field and more than 256 entries.

### Confirmation

Simulate daily states to the end of 2027. Require every number and version change, the first day
and each day with an inventory change. Lower the limit and require the oldest weeks to become
months first, then a warning without any removal. Apply the policy after every day and once at the
end and compare the results. Load the producer's files in a browser. Generate without the setting
and compare all history bytes with the previous generator.

## Pros and Cons of the Options

### Record numbers and changes separately and thin full snapshots

- Good, because each part has a retention rule that fits its size.
- Bad, because three readers replay the same record.

### Raise the snapshot limit only

- Good, because no new file is necessary.
- Bad, because every page would load all snapshots to draw one curve.

### Store differences between snapshots

- Good, because every day could be rebuilt in full.
- Bad, because one damaged difference would affect all later days.

## More Information

The record contains the first label of a project. A later rename of the label is no change.

### Re-evaluation Triggers

Revisit when a profile reaches the snapshot limit, when a site approaches its hosting limit or when
the daily record becomes noticeable in page loading.

### Decision History

- 2026-12-30: Decision recorded with status accepted.

### Implementation References

- [Daily record](../../crates/sourcefield-core/src/timeline.rs)
- [Snapshot retention](../../crates/sourcefield-core/src/retention.rs)
- [Git import](../../crates/sourcefield-cli/src/history.rs)
- [Independent reader](../../scripts/sourcefield_tools/timeline.py)
- [Configuration guide](../configuration.md#profile-history)

The linked artifacts support review. Full confirmation remains pending.

### Sources

- [GitHub Pages limits](https://docs.github.com/en/pages/getting-started-with-github-pages/github-pages-limits) (primary source; retrieved 2026-12-30)
