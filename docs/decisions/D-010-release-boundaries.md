---
id: D-010
status: accepted
date: 2026-12-29
decision-makers: ["Dominic Kalkbrenner"]
consulted: []
informed: []
scope: "How should the correction and new provider model reach existing consumers?"
supersedes: []
superseded-by: []
amends: []
amended-by: []
madr-version: "4.0.0"
doka-profile-version: "1.0"
---

# D-010 -- Separate the prerelease fix from provider support

## Context and Problem Statement

The corrected release-line selection can ship independently of a larger schema and presentation
change. Consumers have separate generator, runtime and manifest pins. How should the correction
and new provider model reach existing consumers?

## Decision Drivers

- Keep the correction available with a narrow rollback scope
- Avoid requiring two consumer upgrades

## Considered Options

- Release the correction separately and support direct upgrades
- Combine the correction and feature in one release

## Decision Outcome

Chosen option: "Release the correction separately and support direct upgrades", because a
separate 0.2.1 correction limits the immediate change while 0.3.0 can qualify the multi-provider
contracts. Consumers may upgrade directly to the compatible feature release. Publish shared data
only once every affected reader understands it.

### Consequences

- Good, because operators can choose the correction or wait for the feature without mandatory
  duplicate rollout.
- Bad, because two upgrade paths require explicit qualification.

### Confirmation

Use isolated consumer copies. Compare direct and staged upgrades, refresh missing release
observations and restore previous matched sets. Reject a mismatched runtime or stale producer. A
declared release version alone is insufficient evidence of publication.

## Pros and Cons of the Options

### Release the correction separately and support direct upgrades

- Good, because independent release boundaries isolate regressions and keep rollback targets
  precise.
- Bad, because the project must retain evidence for each compatible producer and runtime pair.

### Combine the correction and feature in one release

- Good, because one release reduces the number of versions to qualify.
- Bad, because the correction is delayed and rollback also removes the fix.

## More Information

Target versions describe sequencing. Release, hosted checks and consumer rollout require
separate evidence. For rollback, restore the matching manifest, profile, pins, runtime,
captures, state, history and layout together. Compare the restored bytes against the original
set. A successful local generation alone cannot confirm a hosted rollout.

### Re-evaluation Triggers

Revisit if a released compatibility promise cannot be met through direct upgrade or requires an
intermediate data conversion.

### Decision History

- 2026-12-29: Decision recorded with status accepted.
- 2026-12-29: Clarified the rollback comparison and linked producer and recovery checks.

### Implementation References

- [Producer identity checks](../../crates/sourcefield-cli/tests/build_fingerprint.rs)
- [Replay and recovery checks](../../crates/sourcefield-cli/tests/replay_recovery.rs)
- [CHANGELOG.md](../../CHANGELOG.md)
- [docs/distribution.md](../../docs/distribution.md)
- [.github/workflows/release.yml](../../.github/workflows/release.yml)

The linked artifacts support review. Full confirmation remains pending.

### Sources

- No external sources; repository evidence only.
