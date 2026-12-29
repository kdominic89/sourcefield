---
id: D-004
status: accepted
date: 2026-12-29
decision-makers: ["Dominic Kalkbrenner"]
consulted: []
informed: []
scope: "Which evidence permits automatic admission of a public package?"
supersedes: []
superseded-by: []
amends: []
amended-by: []
madr-version: "4.0.0"
doka-profile-version: "1.0"
---

# D-004 -- Verify automatically discovered publications

## Context and Problem Statement

Manually maintained lists lag growing repositories. A manifest can declare a package that is
absent, belongs to another publisher or differs from the artifact that was built. Which evidence
permits automatic admission of a public package?

## Decision Drivers

- Bounded project-controlled discovery
- Verifiable linkage of package version, build and authorized publication

## Considered Options

- Combine a release manifest with independent evidence
- Maintain an exact manual package list only

## Decision Outcome

Chosen option: "Combine a release manifest with independent evidence", because the project can
propose members while the consumer retains the authority boundary. Separate declared, observed
and verified evidence. Require verified package and version binding for automatic admission. Use
an established verifier for build and publication evidence. Preserve explicit enrollment for
curated observations.

### Consequences

- Good, because an approved project can expand without a generator or profile edit.
- Bad, because a release can remain unverified while proof or registry data is incomplete.

### Confirmation

Use a pinned synthetic inventory with one approved addition. Require exactly one resulting
member. Substitute a foreign workflow, changed digest, missing evidence and a matching display
name from another owner in separate cases. None may produce verified attribution.

## Pros and Cons of the Options

### Combine a release manifest with independent evidence

- Good, because independent checks distinguish public availability from the claimed build
  origin.
- Bad, because the implementation must reconcile manifests, artifact digests and evidence at
  different revisions.

### Maintain an exact manual package list only

- Good, because manual review provides predictable editorial control without manifest fetching.
- Bad, because each new package requires another edit and the list cannot establish verified
  build origin.

## More Information

The inventory reader, verifier adapter and rejection fixtures are available for review.
Bind the expected repository ID, workflow and allowed members outside the fetched inventory.
For an automatic addition, check both build provenance and publication authorization against
the same package, version and digest. An observed listing alone cannot authorize an addition.
End-to-end qualification requires independently verified positive and negative examples.

### Re-evaluation Triggers

Revisit if the provider changes its attestation format or the selected verifier cannot bind an
artifact to its approved workflow.

### Decision History

- 2026-12-29: Decision recorded with status accepted.
- 2026-12-29: Linked the inventory and verifier boundaries and clarified their independent checks.

### Implementation References

- [Inventory admission](../../crates/sourcefield-collector/src/providers/trust/inventory.rs)
- [Evidence verification](../../crates/sourcefield-collector/src/providers/trust/proof.rs)
- [Admission and rejection fixtures](../../crates/sourcefield-collector/src/providers/trust/tests.rs)
- [crates/sourcefield-core/src/privacy.rs](../../crates/sourcefield-core/src/privacy.rs)
- [crates/sourcefield-cli/src/imports.rs](../../crates/sourcefield-cli/src/imports.rs)
- [docs/families.md](../../docs/families.md)

The linked artifacts support review. Full confirmation remains pending.

### Sources

- [npm build and publish attestations](https://docs.npmjs.com/generating-provenance-statements/) (primary source; retrieved 2026-12-29)
- [Viewing and verifying provenance](https://docs.npmjs.com/viewing-package-provenance/) (primary source; retrieved 2026-12-29)
