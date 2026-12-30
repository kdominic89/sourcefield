---
id: D-011
status: accepted
date: 2026-12-30
decision-makers: ["Dominic Kalkbrenner"]
consulted: []
informed: []
scope: "Where does a profile explain what a technology does for a project or package?"
supersedes: []
superseded-by: []
amends: []
amended-by: []
madr-version: "4.0.0"
doka-profile-version: "1.0"
---

# D-011 -- Author technology purposes as graph connections

## Context and Problem Statement

A project can list technologies by role, but not say why it uses them. Package support for a
database appears only in badges and prose, so an interactive page would have to guess it. Where
does a profile explain what a technology does for a project or package?

## Decision Drivers

- One authored fact for every presentation surface
- Unchanged output for profiles that do not use the feature
- No claim about a package before it is published

## Considered Options

- Add optional connections that become graph edges
- Derive relationships from badges and package descriptions
- Replace the plain reference lists with objects

## Decision Outcome

Chosen option: "Add optional connections that become graph edges", because an authored role and
purpose can be checked by every reader and existing lists remain valid. A connection annotates the
plain reference of the same role or adds an edge that the README drawing ignores. A package scope
resolves against the published inventory after discovery. The profile owner names leading projects
separately because placement belongs to the consumer.

### Consequences

- Good, because history snapshots show a package relationship only when they contain the package.
- Good, because a technology can have several roles in the same project.
- Bad, because a purpose for an existing reference repeats the technology ID and role.
- Bad, because older generators reject a shared manifest that contains connections.

### Confirmation

Generate a profile with an annotated reference, a second role and a package scope. Compare the
edges with the configuration in the core and in the Python reader, then open the project in a
browser. Remove the package and require its edge to disappear. Repeat a role, use an unknown
technology and use a foreign package, and require each to fail. Generate the sample profiles
without connections and compare their bytes with the previous generator.

## Pros and Cons of the Options

### Add optional connections that become graph edges

- Good, because state, history and validation reuse the existing edge model.
- Bad, because references and connections can both describe the same relationship.

### Derive relationships from badges and package descriptions

- Good, because authors write nothing new.
- Bad, because wording changes would silently change public claims.

### Replace the plain reference lists with objects

- Good, because each relationship has exactly one form.
- Bad, because every existing profile and shared manifest would need a migration.

## More Information

A package scope currently covers NuGet groups with the ID of their project. Distribution sections
name their project and carry their own summaries.

### Re-evaluation Triggers

Revisit when a package outside NuGet needs its own technology relationship or when most plain
references also have a connection.

### Decision History

- 2026-12-30: Decision recorded with status accepted.

### Implementation References

- [Connection model and checks](../../crates/sourcefield-core/src/connections.rs)
- [Connection tests](../../crates/sourcefield-core/src/connections/tests.rs)
- [Independent reader](../../scripts/validate_artifact.py)
- [Browser check](../../tests/integration/interactions.mjs)
- [Configuration guide](../configuration.md#technology-roles-and-purposes)

The linked artifacts support review. Full confirmation remains pending.

### Sources

- No external sources; repository evidence only.
