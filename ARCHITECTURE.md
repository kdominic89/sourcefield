# Architecture

## Data flow

Authored TOML and explicit organization imports are validated into one shared configuration.
A refresh resolves each remote import once to a commit, collects approved account and publication observations
and records their provenance. A replay reads captured inputs without refreshing them. Stable layout
assignments and configured places feed the graph, SVG, README and browser projections.

The CLI prepares every output inside one candidate transaction. Runtime files, current state,
observations, imported facts, history and explicitly selected README changes are validated before
promotion. The workspace layer tracks generated ownership and recovery state. It does not commit,
push or deploy. Consumer automation publishes an already validated candidate.

## Crate boundaries

- `sourcefield-io`: bounded byte/JSON I/O and digest primitives shared by native consumers;
  each caller retains its own path, size and provenance policy. It is outside the browser runtime.
- `sourcefield-core`: typed schema, strict validation, privacy filtering, graph and stable placement.
  Its `registry` module owns managed README project/package projections. Its icon module owns
  the bounded primitive catalog shared by configuration, organization imports and state admission.
  The orbital module validates authored curve handles and derives radial endpoints. Family
  discovery happens before publication layout so new releases and retained plans share one
  measured canvas. The renderer reuses a borrowed family index across all three SVG variants.
  The authoring module reads the files that people write, fills in everything that follows from them
  and records where each value comes from. The resolved configuration has no such gaps, so no other
  module knows the file format. `catalog.toml` lists the known technologies.
- `sourcefield-collector`: scoped public collection and bounded discovery.
  Its release policy reader admits literal branch targets without evaluating build logic.
  Authenticated reads check public visibility and repository identity on both sides of
  each policy collection. A permissive refresh can recover dated targets before NuGet
  pagination, keeping registry observations independent of GitHub availability.
  The collector keeps one candidate per active major and package while scanning NuGet history.
  Core ranks stable versions ahead of prereleases within each major, including when exact and
  owner queries overlap. It scopes observations to the public repository, validates the detached
  state and hashes the scoped evidence before rendering. Frameworks remain independent of
  package majors. The capture stores neither upstream files nor a full version history.
- `sourcefield-render`: static/animated SVG projections.
- `sourcefield-cli`: orchestration, import/replay policy and explicit filesystem destinations.
- `sourcefield-workspace`: generated ownership, candidate promotion and interruption recovery.
- `sourcefield-workspace::migration`: isolated one-time conversion of legacy consumer data.

Browser source is authored in `runtime/` as plain modules:

- `app.js` starts the page and connects the state, the field, the sections and the details.
- `state.js` and `history.js` validate published data and earlier states before anything is shown.
- `playback.js` moves through earlier states. `replay.js` finds the days with an event and describes them.
- `projects.js`, `packages.js`, `activity.js` and `setup.js` each draw one section below the field.
- `details.js` describes one entry, `search.js` finds entries and commands.
- `providers.js` names the registries and builds their install commands.
- `dom.js` creates elements without markup strings. `theme.js` sets the theme before the first paint.
- `model.js` derives owners, packages and technology relationships without access to the page.
- `scene-layout.js` places these entries for each formation, and `scene-depth.js` the zoomed out levels.
  Both use the camera in `scene-camera.js` and work without the page.
- `scene.js` moves the entries, handles input and keeps the accessible buttons above the canvas.
- `scene-renderer.js` draws with WebGL2, or with the 2D canvas where WebGL2 is unavailable.
  `scene-shaders.js` holds its GLSL sources and `scene-shapes.js` its particles and solids.
- `icons.js` draws typed icon definitions; `builtin-icons.js` is generated from Core's artwork.

Technical manuals live in `docs/`; they are not a deployable profile site. Runtime files reach
consumers through the selected release or a deliberate local source build, never through sibling-path assumptions.

## Python tooling boundaries

The existing files in `scripts/` remain executable entrypoints for local and workflow callers.
Reusable tooling lives in the standard-library-only `scripts/sourcefield_tools` package:

- `artifacts` owns bounded file hashing and reproducible ZIP-entry metadata.
- `release` owns the supported target inventory, typed release identities and shared asset/provenance checks.
- `consumer` owns portable consumer-relative path admission.
- `presentation` owns geometry, ornament and package checks used by tests and the browser fixture gate.
- `workflow_policy` checks the current reusable consumer workflow's source conventions separately from
  generated artifact validation. Exact release-lock equality remains the responsibility of `check_pin.py`.

Command-specific installation, packaging and publication remain with their entrypoints. Production code
never imports test modules. Tests use one documented path bootstrap in `tests/support` and normal module
imports, so shared code has the same module identity as its command callers. Test suites are grouped by
bootstrap, release assembly, publication, consumers and policy; transport doubles reject unknown commands.
Source archives include the internal package and test support recursively, and verification parses nested
Python source. Moving a module does not change CLI paths, wire schemas or artifact trust requirements.

## Browser build and producer identity

`scripts/runtime_manifest.py` records the digest of each authored browser file. Nothing is compiled.

The native build script and the manifest writer share the producer input inventory and the path/byte
hashing contract. The CLI embeds the same browser files and accepts only a matching manifest.
The separate generator fingerprint also covers the full generator Rust source. Rebuild the native
CLI after changing a browser file; documentation prose is outside these source inventories.

## Identity and trust boundaries

Organization IDs are stable namespaces; display labels and account handles are facts. Project IDs
are qualified by organization. Authored selection controls visible projects. Registry discovery is
limited to approved owners and exact roots/dot-separated descendants. An organization profile must
exclude personal observations even when its input cache was previously used by a personal profile.

Remote manifests are data, never scripts. Imported paths and schemas are checked before use.
Icons contain typed absolute geometry, semantic colors and a fixed motion vocabulary. Catalogs are
shared per configuration/state; nodes hold references. Organization-local keys and references are
qualified together. The renderer borrows definitions and emits primitive markup with renderer-owned
clipping identifiers; consumer input cannot introduce XML, CSS, scripts or external resources.
Network collection failures cannot authorize silent source removal. Live generation and historical
replay have distinct provenance. Tokens are process inputs and never persisted with observations.

## Version boundaries

CLI release versions, configuration schema versions and generated state schema versions serve
different contracts. People write configuration schema 3, and only `config upgrade` reads 1 and 2.
Recorded resolved configurations and snapshots use schemas 1 and 2. State and history
readers support 3 and 4, and one history can contain both. Lines of the history file have a format
version of their own. Earlier formats require the migration tool. Unknown schemas fail before promotion.
The release lock binds CLI, browser runtime, workflow source and artifact digests to one source commit.

## Technology connections

Technology relationships are graph edges with one of three roles. An entry can add a purpose or
point at a NuGet package.
The core resolves package scopes after discovery and drops those without a published package. SVG
routes ignore added edges. The browser shows all three roles in the details. The Python reader
compares every authored role and purpose with the edges.

## Distribution boundaries

The [decision records](docs/decisions/README.md) describe the boundaries. The native core owns
provider keys, selector admission, member lineage, authority fingerprints and the resolved section
order. It does not own HTTP clients. The collector dispatches by provider and reduces the results
in configured order. It retains selected facts and dated statuses, never raw registry responses.
The CLI checks replay inputs under the workspace lock before preparing projections.

The shared section model contains exact links, availability, channel and grouping. It also carries
the public project, a short member summary and provider counters with their periods. SVG and Markdown
consume the link and grouping fields. The browser details also show the project, summary and
counters. The browser and Python reader independently check destinations, counts and
schema boundaries. New channels never add graph nodes or infer repository visibility. Only linked
package or module identities contribute to the combined package count. An image or an extension has
its own unit. Missing observations cannot turn into zero downloads.

## Performance and memory

Native code owns collection and deterministic projections; the browser sizes its
graphics buffers from the current model and stops drawing while nothing moves. Streams and incremental hashing avoid reading entire release archives into memory.
ZIP extraction checks member count and total expanded size before writes. Collection/layout resource
ceilings fail with diagnostics rather than allowing unbounded work or silently truncating content.

Preserve stable assignments when content grows. Avoid recomputing layout from animation state and
avoid cloning complete observation trees per frame. Performance changes require measurements on
representative and boundary-size fixtures, including allocation-sensitive browser paths.
