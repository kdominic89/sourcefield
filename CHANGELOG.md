# Changelog

Changes are grouped by their intended version. A version heading does not establish that its tag,
assets or deployment exist. [GitHub Releases](https://github.com/kdominic89/sourcefield/releases)
records actual publication and its date. Unassigned future changes belong under Unreleased.

## 0.4.1

Replaces 0.4.0 without changes to the configuration.

### Fixed

- Turn the field around the hub of the selected owner, or around the middle between all of them.
  The hub used to wander while the field turned, most of all in immersive mode.
- Keep names and artwork of the field apart on phones, also after opening an owner.
- Keep the text of project cards outside the artwork on phones and narrow tablets.
- Show the short name of a project on organization pages too. Projects without a `prefix` had their
  complete name there and the short one on personal pages.

## 0.4.0

Run `sourcefield config upgrade` once in every repository with a profile or an organization file.
Start with the organization if another repository holds it. Generation reads only the new format.
See [the upgrade](docs/operations.md#upgrade-to-version-040).

### Added

- Convert configuration files of earlier versions with `sourcefield config upgrade`. It compares the
  result with the original before it writes anything and stops if something would be lost.
- Write profiles and organizations in a shorter format, `schema_version = 3`. Names, owners,
  package links, technology labels and release lines follow from the other entries or from a
  built-in catalog of more than 1,700 technologies and can still be set individually.
- Read icons from SVG files in an `icons` directory beside the configuration. An imported
  organization brings its icons from the same commit as its content. Unchanged icons are not
  downloaded again, and a checksum protects each captured icon.
- Link every technology to its official site in the details. `url` sets a different address.
- Recognize a technology that a profile and its organizations both use as one technology.
- List every effective value and its origin with `sourcefield config show`.
- Show further public repositories with `[[repositories]]`. An entry needs an `id` and a `summary`.
  `icon`, `image` and `used_by` are optional. The version of an image on `ghcr.io` is its highest
  stable tag. These repositories appear in the zoomed out field, Systems, Projects and the
  search, but not in the README image or the number of projects.
- Zoom out of the field in two steps, first to galaxies of projects with their packages and then
  to a universe with all technologies. Capabilities zooms out to nebulae.

### Changed

- Read only `schema_version = 3`. Files with version 1 or 2 stop with the command that converts them.
- Write the files of `sourcefield extract-organization` in the new format with SVG icons.
- Use one order of projects for the page and the README table.
- Store the history in one file, `docs/history/history.jsonl`. It starts with a complete state, and
  each run adds only what changed. The first run converts the earlier files after restoring and
  comparing every state. Remove `history_limit` and `history_daily_days`, because every state stays.
  The semantic hash of a profile changes once.
- Play the history from event to event. New projects and packages fly to their place, new connections
  grow, and a new version is named beside its project. Quiet days pass with the date and the
  downloads. The slider still reaches every day.
- Show the featured projects as large cards from eight projects on, instead of ten. Five remaining
  cards share one row on a wide screen.
- Arrange Systems in the configured order from top to bottom and name the visibility of every
  project.

### Fixed

- Keep the field at its full size when the details of a profile or organization open.

## 0.3.0

### Added

- Configure distribution sections across 18 providers with explicit members, independent
  channels, planned releases, lifecycle relationships and provider-specific links.
- Verify npm discovery against a public inventory and independent build and publication
  attestations. Support signed listing reports for VS Code Marketplace and WinGet.
- Share compact, grouped and detailed selections across SVG, README and browser navigation.
  Preserve existing NuGet release lines and read mixed history without rewriting archives.
- Explain why a project uses a technology with roles and purposes, optionally for a single
  NuGet package. Name leading projects for the interactive page.
- Carry the project, a short package summary and provider counters with their periods in
  distribution sections.
- Record daily package counters and dated changes without a limit through
  `history_daily_days`. Keep recent full snapshots daily and older ones weekly, and never
  drop a day on which a project or package appeared or disappeared.
- Import earlier published states from the repository's Git history with `import-history`.
- Show projects, packages and technologies as an interactive field with three formations, owner and
  role filters, an immersive mode and links from each technology to its projects. Browsers without
  WebGL2 use a 2D canvas.
- Add sections for projects, packages, activity, setup and the README artwork below the field.
  Sections without content stay hidden.
- Build installation instructions for 16 of the 18 providers. Use only observed versions for
  the selected release line, preserve registry identifiers and support pinned container digests.
- Draw downloads and recent changes from the daily history, and replay earlier states with a slider.
- Search entries and commands, switch between dark and light, and show when data was last checked.
  Open pages check for a newer publication and retry incomplete history updates.
- Explore daily contributions by keyboard and read each date and count with a screen reader.
- Give each entry its own address, with versions, commands and relationships in its details.
- Name an optional `icon` for each machine in the hardware list.

### Changed

- License Sourcefield under the Mozilla Public License 2.0. Earlier versions remain under MIT.
- Build with Rust 1.101.0 and refresh the Rust dependencies. The minimum Rust version stays at 1.99.
- Raise the maximum `history_limit` from 256 to 1,024. Earlier versions reject a history
  with more than 256 entries or with a daily record.
- Replace the interactive page. The README artwork moves into a section of its own.
- Require the strict content policy and a page without inline code in `validate_artifact.py`.
- Build the browser runtime from plain modules. `validate_artifact.py` uses `--require-runtime`
  instead of `--require-wasm`, and consumers no longer need `docs/pkg/` in `.gitignore`.
- Bind new capture and replay schemas to the same six input roles. Existing schema 1
  profiles remain valid. Upgrade every reader before sharing a schema 2 manifest.
- Limit permissive fallback to matching evidence younger than 36 hours or a tighter expiry.
  Keep successful providers independent and reject incomplete strict refreshes.
- Preserve published timestamps across identical successful polls. Use local check times
  for eligible recovery and honor source restrictions independently of HTTP freshness.
- Use the public GitHub credential for approved provider API reads and distinguish
  confirmed throttling from access denial.
- Keep MCP server listings visible when package versions diverge. Recognize historical
  PyPI post releases and distinguish confirmed npm withdrawals from missing packages.
- Ignore local builds and legacy files that cannot be matched to a public
  PyPI release. Keep project identity and artifact digest checks strict.
- Ignore malformed PyPI interpreter requirements without dropping valid
  constraints around empty clauses. Skip wheels with unsupported filenames
  so older files cannot block a strict refresh.
- Read large PyPI indexes in bounded ranges and resolve all project selectors
  from the same revision. Reject incomplete or conflicting responses.
- Respect Go module boundaries and retractions, including historical pins
  across module renames. Accept root-only Go modules and legacy gopkg.in pins.
- Accept Go paths with tildes and compare retraction bounds independently
  of module path majors. Flag exact pins with missing retraction metadata
  and exclude them from fallback. Keep confirmed pin withdrawals across
  failed refreshes. Ignore malformed Go retraction directives individually
  so valid neighboring withdrawals still apply.
- Check untagged Go pins against the module file identified by `@latest`.
  Preserve the selected revision and allow checked pins to survive outages.
  Do not treat a removed auxiliary module file as a withdrawal of the pin.
- Keep the capture time for cached rows in offline previews so generation
  and locked replay can verify the original recovery window.
- Retry early disconnects and interrupted reads within the existing limit.
  Keep malformed responses and denied access ineligible for fallback.
- Confirm scoped npm absence through the public package document and ignore
  LuaRocks history without usable revisions. Support versioned Homebrew names,
  plus signs and compound versions up to 256 bytes.
- Count published packages and modules once across channels and omit incomparable totals.

### Removed

- Remove the WebAssembly simulation and its Binaryen and wasm-bindgen build tools.

## 0.2.1

### Fixed

- Show and link the latest listed prerelease when a maintained package major has no stable
  version. A release candidate alone no longer appears as missing. Stable versions retain
  priority within their own major, and framework targets never create extra release lines.
- Accept normalized prerelease versions in captures, replay, history and publication checks.
  Refresh live after upgrading to populate line evidence omitted by 0.2.0.

## 0.2.0

### Added

- Define complete hub and project orbits with typed layers, theme colors, gradients, dashes,
  glow and independent motion. Set custom hub radii and curved connections in each consumer.
- Choose compact NuGet families with provider badges or detailed package columns. Planned
  packages have no NuGet link or version until a verified observation confirms publication.
- Share hub, project, badge and package artwork through organization imports and extraction.
  Existing profiles keep the original layout and inset icons when new fields are absent.
- Opt into release lines per public NuGet family. Show stable versions for each active major
  alongside the branch's .NET targets, including a single version supporting several frameworks.
  Compact cards summarize each line. Detailed rows link individual versions. Captures preserve
  the observations for offline replay without increasing package counts. The workflow uses
  its existing GitHub token and verifies public repository identity around each policy read.
  Permissive refreshes can use cached targets with current NuGet versions. Compact cards
  reserve separate title and count columns, and both layouts bound framework labels.

### Changed

- Allow up to 1 MiB per canonical manifest within the existing 8 MiB aggregate budget.
  Serialize layered configurations and states compactly and reuse state bytes for history.
- Validate layered output and family layouts in the browser and artifact checks. Upgrade the
  generator and runtime together before enabling these fields in any shared manifest.
- Use time 0.3.55 for UTC timestamps, contribution dates and retry deadlines. Existing RFC 3339
  timestamps remain readable. This removes the unmaintained chrono dependency.
- Pin Binaryen 134.a and preserve packaging revisions in the metadata check, download and cache.
  The scheduled check authenticates GitHub API requests with its read-only workflow token.
- Reuse package indexes and available layout slots, validate each history generation once per
  location, and reduce per-frame allocations and pointer hit-testing work in the browser.
- Update serde to 1.0.230, serde_json to 1.0.157, sha2 to 0.11.3,
  Tokio to 1.55.0, the paired Playwright browser tools to 1.66.1 and the Pages upload
  action in the consumer template to v5.0.1.

### Fixed

- Make individual packages selectable from compact families in Systems. Apply namespace dimming
  once to detailed rows and restore current project details after a theme change in history.
- Keep short badge labels at their natural width. Reserve room for hidden projects and curve
  controls, and account for custom radii and labels when placing imported projects.
- Preserve explicit package labels on promotion. Report local manifest error positions without
  exposing manifest contents.
- Check both adaptive layouts with generated browser fixtures. Reject SVG declarations before
  parsing, isolate native WASM build tools from loader overrides and update temporary clone cleanup.
- Identify invalid project sizes, labels that cannot fit and exhausted placement grids separately.
- Reserve space for wider fonts and version digits in provider badges and package summaries.
  Check rendered text against column boundaries, layered hit circles and inset icons in Chromium.
- Update the locked URL parser to 2.5.9, resolving RUSTSEC-2026-0592, and replace the
  withdrawn pin-project-lite 0.2.17 with 0.2.19.
- Open project navigation only when closed during browser keyboard checks. Cover both initial
  disclosure states while retaining inspector activation, Escape dismissal, and focus-return checks.
- Preserve owned archives when the history index is missing or incomplete. Reject overlapping
  README regions and incomplete migration records before writing. Make interrupted rollback retryable.
- Discard personal observations from a different account. Preserve missing package status through
  outages, reject duplicate relationships and ambiguous package ownership, and require a nonempty
  graph. Resolve package links by domain and version labels from structured observations.
- Preserve the last usable view after invalid history loads. Synchronize filters, paused canvases,
  theme requests and mobile selection labels. Keep controls responsive while history loads.
- Protect source files from archive path aliases. Check both SVG themes and the complete runtime.
  Use the same workflow reference parser for validation and upgrades. Preserve preview root checks
  and release build locks automatically on process exit.
- Verify archive limits, sidecars and the exact upload inventory before creating a draft. The
  consumer template checks the published commit again before deploying a Pages artifact.

## 0.1.3

### Changed

- Update the pinned Rust toolchain to 1.99.1, serde_json to 1.0.154, sha2 to 0.11.1,
  Tokio to 1.54.1, TOML to 1.1.8, wasm-bindgen to 0.2.130,
  and the Playwright browser tool to 1.64.1. Refresh compatible locked transitive dependencies.
- Group compatible Cargo minor and patch version updates while keeping major updates separate.
- Align release preparation, authenticated lock acquisition, source-build architecture and consumer
  upgrade instructions with the current implementation.
- Replace wasm-pack with a locked root-workspace binding adapter and the current official Binaryen
  optimizer. Verify pinned archives and executable/library contents, authenticate private execution copies,
  retain optimization and support disconnected rebuilds after provisioning. Keep the read-only
  scheduled freshness check and explicit reviewed updates for all supported host pins.

### Fixed

- Match native executable paths in WASM build process fixtures so Windows CI reaches the intended
  binding and optimization checks without skipping coverage.
- Bind browser and build-tool compilation to explicit WASM and native targets, preserving custom
  Cargo output directories. Publish runtime provenance only after fresh bindings and optimization
  succeed, and include all authored build inputs in native/browser source fingerprints and archives.
- Update locked certificate verification and root bundles to rustls-webpki 0.103.16 and
  webpki-root-certs 1.0.11, resolving RUSTSEC-2026-0382 and RUSTSEC-2026-0383 without
  changing TLS providers, enabled features, or certificate-verification policy.
- Update the transitive Rustls TLS implementation to 0.23.46, resolving four RustSec advisories
  without adding a direct TLS dependency or changing enabled features.
- Reject inline SVG event attributes before XML parsing, avoiding parser-time script policy
  violations in current Chromium while preserving harmless metadata and strict browser checks.

## 0.1.2 - 2026-10-08

### Added

- Configure ownership-domain repository captions with typed count sources and bounded plain-text
  labels. Count selected visible projects or available owner observations while preserving unknowns,
  known zeros and existing private publication authorization. Canonical organization manifests own
  the shared setting, retained through composition and extraction in both profile variants.
  Resolve captions once in Core for SVG text and accessible labels; omitted settings preserve legacy
  state hashes and output. After the first supporting generator upgrade, caption edits require only
  normal generation with the same build and pins.

### Fixed

- Keep the mobile inspector above header/footer chrome so its close button accepts pointer input.

## 0.1.1 - 2026-10-08

### Fixed

- Repair the fresh-checkout publication verification fixture to retain its explicitly selected
  synthetic observation capture and check byte identity across generation and publication.
- Preserve consumer-owned technology affinities to selected imported organizations without allowing
  consumers to claim canonical project or publication ownership. Validate supplied maintainer roles
  consistently across authored configuration, canonical imports and generated state. Existing history
  archives are checked too: a supplied blank role from an older generator now rejects generation;
  omitted optional maintainer attribution remains valid. Supplied attribution requires a nonblank
  role, and invalid archives are never silently rewritten.
- Restore the managed Projects table with approved display stacks, private unlinked labels and
  authored project order while keeping stable geometry allocation independent of that order.
- Validate current authored inputs and captured import/layout provenance against the generation
  record before admitting resolved output. Reject stale, missing or forged replay inputs.
- Preserve every existing history archive and the original index bytes during offline generation,
  locked replay and explicit no-history runs. Apply retention only during allowed live updates.
- Forward explicit private-count selections from caller inputs and repository variables. Missing
  optional credentials warn and continue public collection; credentials alone do not opt in.
- Repaint a cleared hover once while paused or using reduced motion without advancing simulation.
  Restore organization chrome and favicon, profile-specific browser metadata and the compact
  description-free first personal interest row.
- Select the consumer's captured observation snapshot explicitly during reusable offline generation
  and live fallback, rather than substituting the initial empty authoring seed.
- Preserve existing source-capture bytes, dates and statuses during offline Preview and locked replay;
  capture effective privacy-filtered rendering inputs separately in `render-snapshot.json`.
  Generation-record envelope schema 2 binds both inputs and is the only supported replay envelope.
  Older generator records require regeneration after upgrading. Configuration and state schemas
  remain unchanged.
- Permit a first strict Live refresh without a prior capture or seed, while rejecting malformed or
  unsupported snapshot input, failed strict collection and unusable fallback without publishing output.
- Distinguish changed generator builds, authored facts and damaged captures with generation-provenance
  diagnostics shared by validation and replay. Report unsupported observation snapshot schemas with
  their actual version rather than a configuration-version error.
- Omit empty Projects tables and remove the unused public interest-layout wrapper.
- Refresh every workflow artifact Action pin against its current official release commit.

## 0.1.0 - 2026-10-07

### Added

- Built-in Sourcefield network and open database-safe motifs, with a typed consumer-owned icon
  catalog shared through organization manifests, state, replay and native/browser rendering.
  Organization namespaces follow the existing ID rules; motion respects pause, reduced motion
  and document visibility changes.

- Shared Rust generator for personal and organization GitHub profiles, animated SVGs and an
  interactive browser view with a WASM simulation and JavaScript fallback.
- Canonical organization manifests, explicit imports and stable project identities for multiple
  organizations, with managed README project and NuGet package sections.
- GitHub and NuGet metadata collection, bounded package discovery, scoped private aggregates,
  captured observations, offline replay and retained history.
- Transactional output promotion, recovery and migration tools for existing profile consumers.
- Release packaging and verification tooling for five native targets and a matching browser bundle.
- Synthetic examples, local preview instructions, contributor guidance and community templates.

### Correctness and reliability

- Give shared Python artifact, release, consumer-path and presentation checks one internal owner;
  retain existing command paths, wire formats and bounded hashing/extraction behavior.
- Align optional consumer workflow validation with the pinned reusable template and separate it from
  generated artifact admission. Split tooling tests by responsibility, reject unknown fake transport
  commands, and include nested Python packages in verification and source archives. Keep actual Bash
  dispatch checks POSIX-only while retaining portable release checks on Windows; report missing
  required consumer workflow files explicitly.

- Start releases with one owner-authorized manual dispatch on main; create version tags only after
  complete builds, provenance verification and uploaded asset checks, without a second approval.
- Set the first intended release version to 0.1.0 and make matching draft retries resumable while
  verifying already-published releases without modifying them. Reject incorrect dispatches and
  already-used tags before building; require an explicitly entered version matching Cargo.toml.

- Preserve non-selected canonical imports, source provenance and shared technology bindings during
  organization extraction; retain live local references after relocating the exported profile.
- Support `extract-organization --assets` for captured imports and saved layout outside `assets`.

- Strict publication explains approved source failures while withholding untrusted diagnostics.
- Fallback preserves observation provenance; preview data cannot become live package evidence.
- Default package positions share the same geometry across imports and automatic discovery.
- Import provenance, filesystem boundaries and release integrity have positive and negative tests.

- Refresh direct crate, Rust/browser tool and Action pins against dated primary release metadata.
- Keep Chromium sandboxing enabled on Ubuntu with an exact-executable AppArmor namespace policy.
- Write canonical provenance fixtures with explicit LF and test byte identity under Windows autocrlf.

- Keep wasm-pack in one authoritative pin with a bounded weekly registry check and reviewed update command.
- Cover Rust toolchain and locked Playwright npm updates through Dependabot while preserving browser sandboxing.
- Reject recreated SVG styles and inline style attributes before XML parsing, with adversarial browser regressions.
- Document enforced repository controls and the available GitHub private vulnerability reporting route.

- Preserve distinct component integration and target edges and reject duplicate relation entries.
- Verify replay provenance after recovery under the workspace lock and distinguish lock contention
  from filesystem errors.
- Keep collector version identification current and loopback HTTP support confined to tests.
- Verify documentation previews against the renderer and include community files in source archives.
- Diagnose yanked tool pins explicitly while retaining reviewed updates and downgrade protection.
- Check byte-reader correctness and a retained allocation budget without requiring exact Vec capacity.
- Bound release publication runtime and align maintenance documentation with the public repository.

The first immutable release was published from commit `9c69b59c0d85eb26418fb7c7800be2b54ac55a8b`.
