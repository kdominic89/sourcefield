---
id: D-005
status: accepted
date: 2026-12-29
decision-makers: ["Dominic Kalkbrenner"]
consulted: []
informed: []
scope: "How should new evidence coexist with immutable snapshots and history?"
supersedes: []
superseded-by: []
amends: []
amended-by: ["D-014"]
madr-version: "4.0.0"
doka-profile-version: "1.0"
---

# D-005 -- Migrate at read boundaries and preserve replay inputs

## Context and Problem Statement

The current replay envelope binds the producer and a fixed set of six files. Adding unbound
provider evidence would allow output changes outside the recorded inputs. How should new
evidence coexist with immutable snapshots and history?

## Decision Drivers

- Deterministic offline reconstruction
- Read compatibility without rewriting prior archives

## Considered Options

- Version the existing six evidence roles
- Add an independent manifest file to the replay envelope

## Decision Outcome

Chosen option: "Version the existing six evidence roles", because normalized public manifest
observations fit the existing source and effective snapshot roles. Convert supported schemas at
admission to one internal model. Change only schemas with new semantics. Keep resolved
configuration, source observations, effective render inputs, import capture, layout and
profile state as the six fixed roles. Bind the admitted public manifest facts to their
repository, immutable revision and digest in the source snapshot. Freeze the effective
selection in the render snapshot. Preserve archive bytes. Check the original producer
for exact replay, reject unknown combinations before promotion and perform no online lookup.

### Consequences

- Good, because old archives remain byte-identical and no seventh path is trusted.
- Bad, because the reader must distinguish legacy evidence from provider-qualified evidence.

### Confirmation

Compare 0.2.0 to 0.3.0 directly and via 0.2.1 using dated fixtures. Switch back to a legacy
history entry. Verify identical offline output with its original producer. Alter the manifest
revision or add an unbound input and require rejection before any file is replaced.

## Pros and Cons of the Options

### Version the existing six evidence roles

- Good, because the established transaction already owns all six inputs.
- Bad, because normalizing evidence in snapshots requires careful size and duplication control.

### Add an independent manifest file to the replay envelope

- Good, because a separate artifact can be audited and retained independently.
- Bad, because another file adds digest, ownership, recovery and migration obligations.

## More Information

The replay recovery tests exercise byte preservation and rejection of altered inputs.
Cross-version confirmation also requires matching archived producers, their runtime bundles
and the original captures. Record the direct and staged comparisons separately.

### Re-evaluation Triggers

Revisit if normalized evidence no longer fits the snapshot limits or a mandatory contract
requires retaining original manifest bytes.

### Decision History

- 2026-12-29: Decision recorded with status proposed.
- 2026-12-29: Status changed from proposed to accepted.
- 2026-12-29: Distinguished replay recovery tests from cross-version qualification.
- 2027-01-02: Amended by [D-014](D-014-history-file.md), which restores states instead of archive bytes.

### Implementation References

- [Capture lifecycle checks](../../crates/sourcefield-cli/tests/capture_lifecycle.rs)
- [Provider-qualified observations](../../crates/sourcefield-core/src/distributions.rs)
- [crates/sourcefield-cli/src/main.rs](../../crates/sourcefield-cli/src/main.rs)
- [crates/sourcefield-cli/tests/replay_recovery.rs](../../crates/sourcefield-cli/tests/replay_recovery.rs)
- [docs/operations.md](../../docs/operations.md)

The linked artifacts support review. Full confirmation remains pending.

### Sources

- No external sources; repository evidence only.
