---
id: D-014
status: accepted
date: 2027-01-02
decision-makers: ["Dominic Kalkbrenner"]
consulted: []
informed: []
scope: "How does a profile keep every published state without a file for each one?"
supersedes: ["D-012"]
superseded-by: []
amends: ["D-005"]
amended-by: []
madr-version: "4.0.0"
doka-profile-version: "1.0"
---

# D-014 -- Record every state as its changes in one file

## Context and Problem Statement

Each run added a full snapshot of 100 to 400 KB, although little changes on most days. Two
settings decided which snapshots stayed, and replay showed a neighboring state for the other days.
How does a profile keep every published state without a file for each one?

## Decision Drivers

- Every published state can be restored in full
- A commit shows what changed on that day
- No limit that a consumer has to choose
- An interrupted or faulty run leaves the history as it was

## Considered Options

- Record changes in one file
- Keep thinned snapshots beside a daily record
- Read the states from Git when they are needed

## Decision Outcome

Chosen option: "Record changes in one file", because it keeps every state in less space than the
thinned snapshots. The first line contains a complete state. Each later line contains changed
entries and the daily numbers. Lines of earlier days stay unchanged when a day is added.

One damaged line would affect all later states, which was the reason against this option in D-012.
The generator therefore reads the finished file back before it publishes, and the transaction
replaces the previous file only after that. Git keeps every published version of the file.

### Consequences

- Good, because 94 states with 11 MB became one file with less than 1 MB.
- Good, because replay can show what happened on a day instead of a neighboring state.
- Good, because two settings and their warnings are gone.
- Bad, because the browser loads the whole file before it offers the history.
- Bad, because generators before 0.4.0 cannot read the file.

### Confirmation

Convert published histories and compare every restored state and number with its original through
the generator, the browser and the independent reader. Damage a file in each way that the shared
fixture lists and require every reader to reject it. Interrupt a run and compare all bytes.

## Pros and Cons of the Options

### Record changes in one file

- Good, because a quiet day adds a few kilobytes.
- Bad, because three readers apply the same changes.

### Keep thinned snapshots beside a daily record

- Good, because each snapshot can be read on its own.
- Bad, because older days lose their state.

### Read the states from Git when they are needed

- Good, because nothing is stored twice.
- Bad, because a published page has no access to Git.

## More Information

The daily numbers keep the rules of D-012 for uncertain sources, first versions and periods. A
state leaves out fields without a value, which every reader treats like `null`.

### Re-evaluation Triggers

Revisit when loading the file becomes noticeable or when a history approaches 64 MiB.

### Decision History

- 2027-01-02: Decision recorded with status accepted.

### Implementation References

- [History file](../../crates/sourcefield-core/src/history.rs)
- [Daily numbers](../../crates/sourcefield-core/src/timeline.rs)
- [Publication and Git import](../../crates/sourcefield-cli/src/history.rs)
- [Conversion of earlier files](../../crates/sourcefield-cli/src/archives.rs)
- [Browser reader](../../runtime/history.js)
- [Replay of events](../../runtime/replay.js)
- [Independent reader](../../scripts/sourcefield_tools/history.py)
- [Shared fixture](../../tests/fixtures/history.json)
- [Configuration guide](../configuration.md#profile-history)

The linked artifacts support review. Full confirmation remains pending.

### Sources

- No external sources; repository evidence only.
