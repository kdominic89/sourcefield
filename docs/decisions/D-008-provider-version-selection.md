---
id: D-008
status: accepted
date: 2026-12-29
decision-makers: ["Dominic Kalkbrenner"]
consulted: []
informed: []
scope: "Which release can a family advertise as current?"
supersedes: []
superseded-by: []
amends: []
amended-by: []
madr-version: "4.0.0"
doka-profile-version: "1.0"
---

# D-008 -- Select releases according to provider semantics

## Context and Problem Statement

An active package major and a registry channel have different meanings. A single global ranking
can hide release candidates or replace a publisher-selected version. Which release can a family
advertise as current?

## Decision Drivers

- Accurate and independently linkable releases
- Truthful aggregate labels during staggered publication

## Considered Options

- Select by provider and configured selector
- Rank all provider versions by one global ordering

## Decision Outcome

Chosen option: "Select by provider and configured selector", because NuGet needs stable
preference within each active major while npm needs exact tag resolution. Use the best eligible
prerelease when a NuGet major has no stable observation. Default npm to latest and support
additional ordered tags. Keep unavailable, mixed and partial coverage distinct.

### Consequences

- Good, because two channels or majors can coexist without double counting a member.
- Bad, because each provider needs its own eligibility and withdrawal cases.

### Confirmation

Render a stable major 10 and a release candidate on major 11. Resolve latest below next, then
point both to one version. Require correct links and one member. Remove one tag and verify that
no other tag silently replaces it.

## Pros and Cons of the Options

### Select by provider and configured selector

- Good, because the selected version follows the actual publication policy even when latest is
  below the maximum.
- Bad, because storing selector evidence increases the size of replay inputs.

### Rank all provider versions by one global ordering

- Good, because one order is straightforward to implement for homogeneous comparable versions.
- Bad, because a global maximum can contradict a tag or hide an active maintenance line.

## More Information

NuGet and npm fixtures exercise different selection policies. An exact selection cannot
silently float to another release. A withdrawn channel can coexist with an eligible channel
on the same member. Confirm each provider independently, including exclusions, conflicting
metadata and exact links where supported.

### Re-evaluation Triggers

Revisit if registry eligibility rules change or a new provider requires a selector beyond majors
and channels.

### Decision History

- 2026-12-29: Decision recorded with status accepted.
- 2026-12-29: Linked provider-specific selection policies and fixtures.

### Implementation References

- [NuGet acquisition](../../crates/sourcefield-collector/src/providers/nuget.rs)
- [npm tag resolution](../../crates/sourcefield-collector/src/providers/trust/npm.rs)
- [Package selection policies](../../crates/sourcefield-core/src/package_policies.rs)
- [Provider-specific selection fixtures](../../crates/sourcefield-collector/src/providers/packages/tests.rs)
- [crates/sourcefield-core/src/release_lines/version.rs](../../crates/sourcefield-core/src/release_lines/version.rs)
- [crates/sourcefield-render/src/publications/tests.rs](../../crates/sourcefield-render/src/publications/tests.rs)
- [docs/families.md](../../docs/families.md)

The linked artifacts support review. Full confirmation remains pending.

### Sources

- [NuGet search service](https://learn.microsoft.com/en-us/nuget/api/search-query-service-resource) (primary source; retrieved 2026-12-29)
- [npm CLI v11 distribution tags](https://docs.npmjs.com/cli/v11/commands/npm-dist-tag/) (primary source; retrieved 2026-12-29)
