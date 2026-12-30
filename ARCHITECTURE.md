# Architecture

## Data flow

Authored TOML and explicit organization imports are validated into one shared configuration.
A refresh resolves each remote import once to a commit, collects approved account and publication observations
and records their provenance. A replay reads captured inputs without refreshing them. Stable layout
assignments and authored overrides feed the graph, SVG, README and browser projections.

The CLI prepares every output inside one candidate transaction. Runtime files, current state,
observations, imported facts, history and explicitly selected README changes are validated before
promotion. The workspace layer tracks generated ownership and recovery state. It does not commit,
push or deploy. Consumer automation publishes an already validated candidate.

## Crate boundaries

- `sourcefield-io`: bounded byte/JSON I/O and digest primitives shared by native consumers;
  each caller retains its own path, size and provenance policy. It is outside the WASM graph.
- `sourcefield-core`: typed schema, strict validation, privacy filtering, graph and stable placement.
  Its `registry` module owns managed README project/package projections. Its icon module owns
  the bounded primitive catalog shared by configuration, organization imports and state admission.
  The orbital module validates authored curve handles and derives radial endpoints. Family
  discovery happens before publication layout so new releases and retained plans share one
  measured canvas. The renderer reuses a borrowed family index across all three SVG variants.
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
- `sourcefield-wasm`: browser simulation over numeric position/link buffers supplied by JavaScript.
  It does not depend on `sourcefield-core`; the browser validates state before adapting it to
  the numeric WASM interface. Native schema types are not compiled into the simulation.
- `sourcefield-workspace`: generated ownership, candidate promotion and interruption recovery.
- `sourcefield-workspace::migration`: isolated one-time conversion of legacy consumer data.
- `sourcefield-wasm-build`: native build adapter in `tools/sourcefield-wasm`, sharing the root
  workspace lock. It uses the exact matching `wasm-bindgen-cli-support` library to emit web bindings;
  it is build tooling, outside the consumer runtime and the browser simulation dependency graph.

Browser source is authored in `runtime/`. Generated `runtime/pkg/` is a build artifact. Technical
manuals live in `docs/`; they are not a deployable profile site. Runtime files reach consumers through
the selected release or a deliberate local source build, never through sibling-path assumptions.

## Python tooling boundaries

The existing files in `scripts/` remain executable entrypoints for local and workflow callers.
Reusable tooling lives in the standard-library-only `scripts/sourcefield_tools` package:

- `artifacts` owns bounded file hashing and reproducible ZIP-entry metadata.
- `binaryen` owns typed optimizer pins, bounded authenticated downloads/extraction, cache validation
  and private execution snapshots. The build driver and explicit freshness command share this owner.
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

`scripts/build-wasm.sh` delegates to `scripts/build_wasm.py`. The driver builds the browser crate
and native binding adapter in locked release mode with explicit, independent targets. Cargo artifact
records supply paths even when a caller selects another target directory. The adapter emits the web
module and declarations; Binaryen optimizes the WASM with the pinned feature/optimization policy.

`tools/binaryen.json` binds each supported host archive and its required executable/library files.
Provisioning checks the archive before parsing it and authenticates reusable cache content. Immediately
before execution, the driver copies and authenticates the optimizer and required macOS library into
a private build tree. A changed cache cannot supply unchecked execution bytes during compilation.
Failed stages or changed producer inputs prevent a fresh success manifest.

The native build script and Python runtime-manifest writer share the producer input inventory and
path/byte hashing contract. It includes compiler/build policy, the root lock, adapter manifest and
authored Rust modules, provisioning code and the optimizer pin. New helper Rust sources are discovered,
including a future build.rs. The separate generator fingerprint also covers the full generator Rust
source. Rebuild the matched native/browser pair after a producer change; documentation prose is
outside these source inventories.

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
different contracts. Configuration and snapshot readers support schemas 1 and 2. State and history
readers support 3 and 4. A mixed history index names the schema of each immutable archive. Earlier
formats require the migration tool. Unknown schemas fail before promotion.
The release lock binds CLI, browser runtime, workflow source and artifact digests to one source commit.

## Technology connections

Technology relationships are graph edges with one of three roles. Plain references and authored
connections produce the same edges, and a connection can add a purpose or point at a NuGet package.
The core resolves package scopes after discovery and drops those without a published package. SVG
routes ignore added edges. The browser shows all three roles in the inspector. The Python reader
compares every authored role and purpose with the edges.

## Distribution boundaries

The [decision records](docs/decisions/README.md) describe the boundaries. The native core owns
provider keys, selector admission, member lineage, authority fingerprints and the resolved section
order. It does not own HTTP clients. The collector dispatches by provider and reduces the results
in configured order. It retains selected facts and dated statuses, never raw registry responses.
The CLI checks replay inputs under the workspace lock before preparing projections.

The shared section model contains exact links, availability, channel and grouping. It also carries
the public project, a short member summary and provider counters with their periods. SVG and Markdown
consume the link and grouping fields. The browser inspector also shows the project, summary and
counters. The browser and Python reader independently check destinations, counts and
schema boundaries. New channels never add graph nodes or infer repository visibility. Only linked
package or module identities contribute to the combined package count. An image or an extension has
its own unit. Missing observations cannot turn into zero downloads.

## Performance and memory

Native code owns collection and deterministic projections; browser simulation retains its bounded
working buffers. Streams and incremental hashing avoid reading entire release archives into memory.
ZIP extraction checks member count and total expanded size before writes. Collection/layout resource
ceilings fail with diagnostics rather than allowing unbounded work or silently truncating content.

Preserve stable assignments when content grows. Avoid recomputing layout from animation state and
avoid cloning complete observation trees per frame. Performance changes require measurements on
representative and boundary-size fixtures, including allocation-sensitive browser paths.
