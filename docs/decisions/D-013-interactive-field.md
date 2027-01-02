---
id: D-013
status: accepted
date: 2026-12-30
decision-makers: ["Dominic Kalkbrenner"]
consulted: []
informed: []
scope: "How does the interactive page lay out and draw a profile?"
supersedes: []
superseded-by: []
amends: []
amended-by: []
madr-version: "4.0.0"
doka-profile-version: "1.0"
---

# D-013 -- Lay out and draw the interactive field in JavaScript

## Context and Problem Statement

The page moved a graph with a Rust simulation compiled to WebAssembly and showed the README artwork
beside it. The new page arranges the same projects in three formations. Their positions follow
rules instead of simulated forces. How does the interactive page lay out and draw a profile?

## Decision Drivers

- Readable names and stable positions in every window size
- Three formations for one owner, several owners and organizations
- The strict content security policy and no runtime dependency
- Full use by keyboard and screen reader, and without WebGL2
- A build that contributors can repeat without special tools

## Considered Options

- Compute the layout in JavaScript and draw with WebGL2 or a 2D canvas
- Keep the WebAssembly simulation and add the formations beside it
- Use a graphics library

## Decision Outcome

Chosen option: "Compute the layout in JavaScript and draw with WebGL2 or a 2D canvas", because a
direct layout takes little time and needs the measured width of names, which only the page knows.
Model and layout have no access to the page and can be tested alone. Entries are buttons above the
canvas, so focus, names and links do not depend on the renderer. The new page replaces the previous
one without a setting. A second page would double every check and no profile needs it.

### Consequences

- Good, because the runtime has no compiled part and no optimizer to update.
- Good, because layout errors can be reproduced without a browser.
- Bad, because browser code draws icons again that the renderer already draws in Rust.
- Bad, because WebGL2 shaders need checks in a real browser.

### Confirmation

Place every entry in each formation at sizes from 320 to 1440 pixels and require finite positions
inside the stage. In a browser, exercise both renderers, reduced motion, a lost graphics context,
keyboard, touch and history for all fixture compositions. Require zero policy violations and no
drawing while the field rests. Compare the built-in icons of the page with the Rust definitions.

## Pros and Cons of the Options

### Compute the layout in JavaScript and draw with WebGL2 or a 2D canvas

- Good, because layout, labels and input share one coordinate system.
- Bad, because large profiles rely on limits for the number of drawn packages.

### Keep the WebAssembly simulation and add the formations beside it

- Good, because the existing build and its checks remain.
- Bad, because the page would load a simulation whose result it does not show.

### Use a graphics library

- Good, because it hides differences between graphics drivers.
- Bad, because the runtime would gain its first third-party dependency.

## More Information

The generated README artwork does not change. It remains the source of the order of projects around
an organization.

### Re-evaluation Triggers

Revisit when a profile exceeds the limits for drawn packages, when the layout becomes noticeable
during a change of formation or when browsers remove WebGL2.

### Decision History

- 2026-12-30: Decision recorded with status accepted.

### Implementation References

- [Model](../../runtime/model.js)
- [Layout](../../runtime/scene-layout.js)
- [Layout of the zoomed out field](../../runtime/scene-depth.js)
- [Camera](../../runtime/scene-camera.js)
- [Renderers](../../runtime/scene-renderer.js)
- [Shaders](../../runtime/scene-shaders.js)
- [Shapes](../../runtime/scene-shapes.js)
- [Layout tests](../../tests/scene.test.mjs)
- [Browser checks](../../tests/integration/scene.mjs)

The linked artifacts support review. Full confirmation remains pending.
