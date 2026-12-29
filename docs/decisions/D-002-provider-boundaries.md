---
id: D-002
status: accepted
date: 2026-12-29
decision-makers: ["Dominic Kalkbrenner"]
consulted: []
informed: []
scope: "Where should provider-specific work run?"
supersedes: []
superseded-by: []
amends: []
amended-by: []
madr-version: "4.0.0"
doka-profile-version: "1.0"
---

# D-002 -- Separate provider policies from network adapters

## Context and Problem Statement

Identity validation and version selection must behave the same in live collection and offline
replay. Existing registry logic also participates in graph and README construction. Where should
provider-specific work run?

## Decision Drivers

- One policy implementation per supported provider
- No network dependency in offline rendering or the numeric browser simulation

## Considered Options

- Use typed dispatch at layer boundaries
- Use an independent pipeline per registry

## Decision Outcome

Chosen option: "Use typed dispatch at layer boundaries", because provider-specific parsing and
selection can share one deterministic projection. Put pure policy in Core, acquisition in
Collector and process coordination in the CLI. Select concrete implementations once per boundary
with static dispatch through a closed enum and a factory per layer. Share protocol handling
where compatible. Keep source identity, authorization and cache state isolated. Dispatch
all 18 providers for 0.3.0. Renderers and browser readers consume one resolved model.

### Consequences

- Good, because the renderer receives one admitted model for all providers.
- Bad, because adding a provider requires a coordinated update to both dispatch boundaries.

### Confirmation

Run the same identity fixture through live doubles and offline inputs. Require identical
admitted members across all 18 providers. Disable each in turn and assert zero work for it.
Supply an unknown provider and expect a contextual error before transport construction.

## Pros and Cons of the Options

### Use typed dispatch at layer boundaries

- Good, because pure functions can be exercised with the same fixtures without constructing a
  client.
- Bad, because provider capability changes can require a shared type revision.

### Use an independent pipeline per registry

- Good, because each registry can evolve with few shared interfaces.
- Bad, because duplicated merging, fallback and serialization rules drift across providers.

## More Information

The provider enum defines the supported set. Use the same membership and source checks
for explicit personal and imported bindings. Sourcefield must not infer ownership of a
project from a provider response. Confirm each acquisition path separately, including
disabled bindings and the two catalogs that depend on external reports.

### Re-evaluation Triggers

Revisit when a provider requires behavior that cannot be represented without provider switches
in presentation code.

### Decision History

- 2026-12-29: Decision recorded with status proposed.
- 2026-12-29: Status changed from proposed to accepted.
- 2026-12-29: All 18 providers are required for 0.3.0.
- 2026-12-29: Linked the provider inventory, acquisition boundary and shared projection.

### Implementation References

- [Provider inventory and bindings](../../crates/sourcefield-core/src/distributions.rs)
- [Collector dispatch](../../crates/sourcefield-collector/src/providers.rs)
- [Shared section projection](../../crates/sourcefield-core/src/distributions/projection.rs)
- [ARCHITECTURE.md](../../ARCHITECTURE.md)
- [crates/sourcefield-collector/src/lib.rs](../../crates/sourcefield-collector/src/lib.rs)
- [crates/sourcefield-core/src/registry.rs](../../crates/sourcefield-core/src/registry.rs)

The linked artifacts support review. Full confirmation remains pending.

### Sources

- No external sources; repository evidence only.
