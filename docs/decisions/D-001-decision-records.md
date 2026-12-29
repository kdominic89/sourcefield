---
id: D-001
status: accepted
date: 2026-12-29
decision-makers: ["Dominic Kalkbrenner"]
consulted: []
informed: []
scope: "How should architecture decisions remain independently reviewable?"
supersedes: []
superseded-by: []
amends: []
amended-by: []
madr-version: "4.0.0"
doka-profile-version: "1.0"
---

# D-001 -- Maintain architecture decisions beside the code

## Context and Problem Statement

The architecture overview describes the current system. Provider and migration choices also need
rationale, rejected alternatives and evidence that can outlive a release. How should
architecture decisions remain independently reviewable?

## Decision Drivers

- Traceable ownership and changes in status
- Self-contained public evidence without private planning references

## Considered Options

- Maintain one profiled record per question
- Keep rationale in a single architecture guide

## Decision Outcome

Chosen option: "Maintain one profiled record per question", because the project needs durable
histories for independently evolving decisions. Use MADR 4.0.0 with the Doka MADR Enterprise
Profile 1.0. Keep contiguous IDs and a README entry guide without a manual index. Store
`MADR-PROFILE.md` and `adr-template.md` alongside the records in `docs/decisions/`.
Preserve the architecture overview as a description of the system. The project profile
extends the upstream template with mandatory ownership, confirmation, history, sources
and reciprocal relationships.

### Consequences

- Good, because reviewers can tell acceptance from implementation for every decision.
- Bad, because maintainers must update reciprocal links and dated histories when decisions
  change.

### Confirmation

Review the corpus from a clean checkout. Each link must resolve, every adopted choice must have
a dated history, and only verified work may carry an implementation claim. Check a replacement
in both directions. Reject a record with an invented approval. In a disposable copy,
remove a required field, mismatch the option title and introduce a dangling relationship
in separate trials. The profile review must identify each defect.

## Pros and Cons of the Options

### Maintain one profiled record per question

- Good, because one question can be superseded without rewriting unrelated history.
- Bad, because each change needs locally valid sources and a new confirmation review.

### Keep rationale in a single architecture guide

- Good, because one guide is quick to navigate and easy to publish.
- Bad, because a guide alone loses status transitions and the reasoning behind earlier
  alternatives.

## More Information

The entry guide, profile and full template are available alongside the records.
The profile governs local extensions and the review of later changes.

### Re-evaluation Triggers

Revisit when the project adopts another profile version or a migration cannot preserve a
decision history.

### Decision History

- 2026-12-29: Decision recorded with status proposed.
- 2026-12-29: Status changed from proposed to accepted.
- 2026-12-29: Added the repository guide, profile and template alongside the records.

### Implementation References

- [Decision guide](README.md)
- [Doka MADR Enterprise Profile 1.0](MADR-PROFILE.md)
- [Complete Sourcefield template](adr-template.md)
- [ARCHITECTURE.md](../../ARCHITECTURE.md)
- [CONTRIBUTING.md](../../CONTRIBUTING.md)

The linked artifacts support review. Full confirmation remains pending.

### Sources

- [MADR 4.0.0 full template](https://github.com/adr/madr/blob/4.0.0/template/adr-template.md) (primary source; retrieved 2026-12-29)
