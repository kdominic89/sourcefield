---
id: D-007
status: accepted
date: 2026-12-30
decision-makers: ["Dominic Kalkbrenner"]
consulted: []
informed: []
scope: "Who decides the effective layout used by each presentation surface?"
supersedes: []
superseded-by: []
amends: []
amended-by: []
madr-version: "4.0.0"
doka-profile-version: "1.0"
---

# D-007 -- Resolve publication sections once

## Context and Problem Statement

A profile can combine a compact family with a grouped distribution. A single global mode cannot
express both, and resolving them again in the browser can change navigation and geometry. Who
decides the effective layout used by each presentation surface?

## Decision Drivers

- Consistent static and interactive layouts
- Independent section configuration with stable keyboard access

## Considered Options

- Share a resolved section projection
- Resolve each layout independently at render time

## Decision Outcome

Chosen option: "Share a resolved section projection", because one admitted projection can
preserve section order, membership, destinations and geometry across themes. Resolve compact,
detailed, grouped and automatic choices before presentation. Keep legacy positions stable and
leave browser focus management to the browser.

### Consequences

- Good, because the same member and target remain associated across SVG, history and inspector
  views.
- Bad, because the state schema must carry enough information to restore prior layouts.

### Confirmation

Render a mixed profile at README and mobile widths. Compare link text and destinations, switch
history, use the keyboard and disable JavaScript. Check grouping and empty sections. Swap two
anchor targets and require the independent check to fail.

## Pros and Cons of the Options

### Share a resolved section projection

- Good, because one selection and layout pass feeds multiple render variants.
- Bad, because a shared layout change requires parity checks on every output surface.

### Resolve each layout independently at render time

- Good, because each surface can optimize its own geometry for local font and viewport
  constraints.
- Bad, because the same observation can move or gain a different target across surfaces.

## More Information

Review the resolved layout and the rendered sections together. Confirm automatic choices
at their boundaries and compare static and interactive layouts at narrow widths.
A selected URL must stay paired with the same caption and keyboard target across history.

### Re-evaluation Triggers

Revisit when a new presentation requires geometry that cannot be derived from the shared model
or preview measurements show inaccessible content.

### Decision History

- 2026-12-29: Decision recorded with status accepted.
- 2026-12-29: Linked the section layout, rendering and browser checks.
- 2026-12-30: Extended the unreleased section with its project, member summaries and provider
  counters. Unused fields are omitted, and counters keep their own period.

### Implementation References

- [Section layout policy](../../crates/sourcefield-core/src/section_layout.rs)
- [Section rendering tests](../../crates/sourcefield-render/src/publications/section_tests.rs)
- [Browser geometry and keyboard checks](../../tests/integration/sections.mjs)
- [crates/sourcefield-core/src/publication_layout.rs](../../crates/sourcefield-core/src/publication_layout.rs)
- [runtime/app.js](../../runtime/app.js)
- [tests/integration/publications.mjs](../../tests/integration/publications.mjs)

The linked artifacts support review. Full confirmation remains pending.

### Sources

- No external sources; repository evidence only.
