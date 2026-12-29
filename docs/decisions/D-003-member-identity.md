---
id: D-003
status: accepted
date: 2026-12-29
decision-makers: ["Dominic Kalkbrenner"]
consulted: []
informed: []
scope: "What uniquely identifies a distribution member over time?"
supersedes: []
superseded-by: []
amends: []
amended-by: []
madr-version: "4.0.0"
doka-profile-version: "1.0"
---

# D-003 -- Qualify package identities by provider and source

## Context and Problem Statement

Names that compare equal under one registry can describe unrelated packages elsewhere. Graph
nodes, cached observations and history currently share legacy NuGet identifiers. What uniquely
identifies a distribution member over time?

## Decision Drivers

- Collision freedom across sources
- Stable layout and history for existing consumers

## Considered Options

- Use typed provider and source qualified keys
- Assign a new global surrogate to every package

## Decision Outcome

Chosen option: "Use typed provider and source qualified keys", because a canonical provider ID
can be derived from approved input without a central allocator. Keep version, channel, owner and
display spelling separate. Preserve unambiguous legacy keys. A successor receives a distinct
identity and independent evidence.

### Consequences

- Good, because one member can expose several channels without multiplying package counts.
- Bad, because all old lookups and import boundaries must be audited for bare names.

### Confirmation

Load the same spelling from NuGet and another registry. Expect two identities and independent
links. Resolve a case alias against the NuGet entry and expect the same key. Reject a second
authored claim on that key. Compare old placements after migration. Reject an ambiguous
legacy key and a cyclic successor mapping.

## Pros and Cons of the Options

### Use typed provider and source qualified keys

- Good, because registry-specific normalization happens once and composite equality is
  deterministic.
- Bad, because structured keys need an unambiguous versioned encoding.

### Assign a new global surrogate to every package

- Good, because a surrogate can remain short across any provider grammar.
- Bad, because a durable mapping is required to reproduce independently generated profiles.

## More Information

A rename, split or merge creates explicit predecessor and successor links. A predecessor
does not transfer its downloads, publication status or verified origin to a successor.
Count distinct members independently of selector rows and preserve prior observations in
history. Confirm the identity rules across imports, migration and replay.

### Re-evaluation Triggers

Revisit if a provider can reassign an identity without detectable authority changes or
canonicalization loses information.

### Decision History

- 2026-12-29: Decision recorded with status accepted.
- 2026-12-29: Clarified successor evidence and linked the membership checks.

### Implementation References

- [Provider-specific identity and links](../../crates/sourcefield-core/src/distributions/identity.rs)
- [Membership and lineage validation](../../crates/sourcefield-core/src/distributions/validation.rs)
- [crates/sourcefield-core/src/graph.rs](../../crates/sourcefield-core/src/graph.rs)
- [crates/sourcefield-core/src/organizations.rs](../../crates/sourcefield-core/src/organizations.rs)
- [scripts/validate_artifact.py](../../scripts/validate_artifact.py)

The linked artifacts support review. Full confirmation remains pending.

### Sources

- No external sources; repository evidence only.
