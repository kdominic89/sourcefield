---
id: D-006
status: accepted
date: 2026-12-29
decision-makers: ["Dominic Kalkbrenner"]
consulted: []
informed: []
scope: "How should collection bound work and memory as providers grow?"
supersedes: []
superseded-by: []
amends: []
amended-by: []
madr-version: "4.0.0"
doka-profile-version: "1.0"
---

# D-006 -- Share acquisition budgets across providers

## Context and Problem Statement

An individual body limit does not bound aggregate memory while many responses are buffered or
decoded. Network ordering can also affect the selected result. How should collection bound work
and memory as providers grow?

## Decision Drivers

- Predictable work and memory under simultaneous failures
- Comparable results independent of host timing

## Considered Options

- Use shared budgets and bounded parallelism
- Process every request sequentially

## Decision Outcome

Chosen option: "Use shared budgets and bounded parallelism", because shared scheduling allows
independent sources to progress while enforcing one resource envelope. Start with eight active
requests, four per host, 8 MiB per body and 32 MiB of concurrent response buffers. Allow at most
two retries per transient read. Parse selectively and reuse prepared results.

### Consequences

- Good, because backpressure bounds the number of active bodies while retaining overlap across
  sources.
- Bad, because a global scheduler needs cancellation-safe accounting and deterministic
  reduction.

### Confirmation

Use instrumented readers with exact and oversized bodies and a deterministic barrier. Assert the
global, host and byte limits, no extra requests per historical version or render variant and
zero retained reservations after cancellation. Compare baseline runtime and peak heap
diagnostically against the separate five percent targets.

## Pros and Cons of the Options

### Use shared budgets and bounded parallelism

- Good, because limits can be tested using counters and controllable readers.
- Bad, because permits can cause starvation if partial reservations block each other.

### Process every request sequentially

- Good, because only one body is active and resource lifetimes are easier to inspect.
- Bad, because one slow request delays every independent provider.

## More Information

Inspect the transport tests for permit lifetimes, oversized bodies and cancellation.
Measure retained heap separately from the concurrent response buffers. Compare runtime
and peak heap on the same fixtures, machine and build settings. Timing differences call
for investigation and do not determine the result of a deterministic test.

### Re-evaluation Triggers

Revisit when a representative history exceeds response limits or repeated diagnostics show
excess overhead or starvation.

### Decision History

- 2026-12-29: Decision recorded with status accepted.
- 2026-12-29: Linked deterministic limit checks and distinguished them from benchmark comparisons.

### Implementation References

- [Shared transport limits](../../crates/sourcefield-collector/src/providers/transport.rs)
- [Deterministic resource checks](../../crates/sourcefield-collector/src/providers/transport/tests.rs)
- [crates/sourcefield-collector/src/lib.rs](../../crates/sourcefield-collector/src/lib.rs)
- [crates/sourcefield-core/examples/benchmark.rs](../../crates/sourcefield-core/examples/benchmark.rs)
- [docs/verification.md](../../docs/verification.md)

The linked artifacts support review. Full confirmation remains pending.

### Sources

- No external sources; repository evidence only.
