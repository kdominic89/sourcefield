# Verification contract

`bash scripts/verify.sh` checks shell/Python/JavaScript syntax, Python negative and positive tests,
Node browser tests, rustfmt, all-target compilation, WASM compilation, native/doc tests, Clippy with
warnings denied and public/private API documentation. Build WASM first with
`bash scripts/build-wasm.sh` when verifying a release runtime. The binding adapter is part of the
root workspace, so these same Rust gates cover it. macOS and Windows CI also run the real browser
build and portable provisioning tests. Tests must use synthetic content inside temporary
consumer roots.

Run `ruff check .` from the repository root for a local Python lint check. The source archive
includes `ruff.toml` so checkout and archive use the same Python target and import order.
Test support must precede imports of the uninstalled command modules.

Python syntax checks include nested packages under `scripts/` and `tests/`. The portable distribution
suite is selected with `test_distribution*.py` so splitting a test module cannot omit its cases from
macOS/Windows CI. Those jobs also run the shared artifact, strict transport and source-archive/entrypoint
checks. The four actual Bash dispatch-guard tests and POSIX syntax fixtures are explicitly skipped
on Windows; portable version/preflight and workflow-wiring tests still run there. This avoids resolving
Windows' WSL launcher through a bare Bash name when the tests require POSIX shell execution.
Shared artifact and presentation functions use normal imports from `scripts/sourcefield_tools`;
the workflow-facing browser gate does not load test modules.
Unknown commands fail in transport doubles, while archives, digests and filesystem checks remain real.
Wrapper transport tests establish argument selection and input copying; mocked native commands do not
prove native output preservation. CLI lifecycle tests exercise the real generation transaction across
Live collection, offline Preview and failed refresh, including exact retained-capture bytes and dates,
sealed effective private observations, first strict refresh without a capture, and atomic rejection.

The native all-targets tests also compare the three checked-in README previews against a fresh
render of the fixed synthetic inputs. The explicit refresh command is documented in
[MAINTAINING.md](../MAINTAINING.md). A stale or missing preview fails verification.
The shared byte-reader tests separately enforce content/size limits and the retained allocation
budget documented in [sourcefield-io](../crates/sourcefield-io/README.md). That budget is measured
against the pinned toolchain; it is not a claim about exact standard-library allocation behavior.

Release gates additionally build and smoke-test the executable on each supported native platform.
They require all native assets and the complete browser bundle from one commit. Local packaging
and mocked trust-command tests do not substitute for hosted attestation verification.

For browser changes, exercise the generated personal and organization sites at their intended Pages
base paths. Verify light/dark themes, reduced motion, keyboard navigation, mobile sizing, history
selection and JavaScript fallback, then repeat with the actual WASM bundle. Inspect node/label/curve
geometry at normal README width. Test an empty site destination and a runtime upgrade.

The SVG boundary rejects inline styles and event attribute names before `DOMParser`, including
qualified names, mixed case and whitespace variants. Quoted metadata and text mentioning those
names stay inert and accepted. Chromium may evaluate script/style policy during XML parsing, so
cleanup after parsing cannot replace this boundary. Browser probes retain strict assertions for
zero execution, external requests and unexpected CSP violations; malformed-XML diagnostics retain
only their explicitly identified browser-generated style exception.

For performance work, record toolchain, OS/CPU, input sizes, warmup, sample count and measurement
method. Compare identical input captures, include growth/capacity boundaries and assess peak memory
as well as elapsed time. Avoid asserting a universal speedup from one machine. Release ZIP hashing
and extraction are bounded; adversarial archive tests exercise the configured expansion limit.

Failure probes cover bad checksums, unexpected source/workflow identity, unsafe archive paths,
missing native/browser assets, inconsistent pins and verification failures before installation.
Workspace tests cover competing writers and interrupted promotion. Import tests cover failed
required sources and provenance isolation. Migration tests cover original-file preservation and
unsupported formats. A release is complete only when these gates and consumer parity checks pass.

The shared validation workflow copies `tools/browser/package.json` and its lockfile into the
runner's temporary directory, runs `npm ci --include=dev`, and installs the pinned Playwright
Chromium build and Linux system prerequisites.
No browser tool becomes a product dependency. `scripts/release_browser_fixtures.py` generates
seven synthetic consumers. Personal and organization profiles each run in legacy, compact and
detailed layouts. The seventh profile imports multiple organizations. Each adaptive fixture
includes a layered hub, a curved connection, badges and a family with both published and planned
packages. After fonts load, Chromium measures summary lines in both adaptive layouts. In compact
mode the same versioned label precedes a layered icon in the personal fixture and an inset icon in
the organization fixture. The check measures the next hit circle or inset artwork, falling back
to the text boundary for a badge without an icon.
The fixture gate requires evidence of these measurements so a wrapped row cannot skip the check.
Both adaptive layouts exercise separate active majors and one multi-target line. The browser
compares release labels and version links with the captured packages. Every framework label
must have positive width, fit its right column edge and clear its version. Compact release
cards also require visible titles and counts within their assigned columns with space
between them. Missing measurements fail the fixture gate.
Detailed rows also cover plans without a NuGet target. The Python artifact checks bind
each version to the configured repository and owner before checking the rendered links.
Release jobs depend on this gate. Fixture generation is offline. Initial provisioning of Rust,
WASM and browser test tools requires network access.

On Ubuntu 24.04, AppArmor restricts user namespaces for downloaded Chromium builds. The workflow
resolves the pinned browser with Playwright's public `chromium.executablePath()` API and installs a
root-owned AppArmor profile granting `userns` to that exact executable. The policy renderer rejects
nonliteral, relative, noncanonical, missing or nonexecutable paths. The browser runner receives
that same full Chromium path explicitly; it does not select the default headless shell. Only the
used browser is downloaded with `--no-shell`.

`chromiumSandbox: true` remains enabled. Loading this one profile does not disable AppArmor or
change global kernel settings. A rejected path or policy load fails before browser verification.
The runner-installed Chrome helper is unsuitable: the runner image applies `chmod -R 777 /opt`,
removing the helper's setuid bit and making it writable. Local Linux sandbox tests and AppArmor
parser checks complement, but cannot replace, a hosted run with Ubuntu's namespace restrictions.

Canonical manifest fixtures explicitly use UTF-8 and LF. Git's committed blob is compared with the
actual manifest bytes even when the test forces `core.autocrlf=true`. This keeps the Windows fixture
portable without weakening the production provenance check.

The caller template keeps Pages deployment in a separate job after publication. Re-running failed
deployment jobs reuses the existing Pages artifact without collecting new data. Each deployment
rechecks the default branch tip against the published commit. Keep the run's artifacts until
deployment succeeds.

## Orbital profile verification

Exercise both consumer variants with one canonical manifest, first in compact mode and then
in detailed mode. Run the browser gate against each generated site. Compare the static and
animated geometry, radial connection tips, provider links, planned labels and mobile navigation.
With reduced motion enabled, select a compact family and open a secondary package. In detailed
mode, check that filtering dims a package only once. Switch themes in history and verify that
the restored field opens current details. Repeat generation with `--offline --locked` and
compare all managed outputs. Keep preview snapshots separate from registry evidence.

For renderer measurements use the same release build settings, input state and iteration
count for both revisions. The `triplet` mode of the `render_measure` example measures all
three SVG projections. It reports requested heap bytes, not process RSS.

## Browser build-tool boundary

The build driver selects an explicit native target for `sourcefield-wasm-build` and an explicit
`wasm32-unknown-unknown` target for the browser crate, with locked release builds for both.
It derives their paths from Cargo artifact records rather than assuming a target directory.
The adapter emits web ES modules, TypeScript declarations and the existing default module URL.
Binaryen consumes the existing `-O` preset and six enabled feature flags from `tools/binaryen.json`.
Optimization remains required; a failed compilation, binding stage or optimization must not publish
a new successful runtime manifest from stale files.

The optimizer manifest records the numeric tool version and exact release tag separately.
A packaging revision such as `version_134.a` is part of the archive name, extraction root and
cache identity. The build holds a kernel lock on `build/.wasm-build.lock`. The file persists
between runs. Its presence does not indicate a busy build. Never unlink it during a build.

Provisioning authenticates the official Binaryen archive before reading its tar members. Only the
pinned regular executable and required macOS `libbinaryen.dylib` are written to the ignored build
cache, and their size and digests are rechecked before use. Immediately before execution, the driver
copies and authenticates those files into a private per-build tree. Tests cover mismatched archives,
unsafe members, substituted paths, modified caches and replacement during compilation, including
required libraries. They also cover failed build stages and inherited Cargo target defaults. An
installed PATH tool cannot replace this verified optimizer.

After fetching Cargo dependencies and completing a browser build, run
`bash scripts/build-wasm.sh --offline` to verify that cached inputs suffice for a disconnected
rebuild. Test this separately from initial network provisioning. Source packaging must include the
adapter, build driver, manifest and shared provisioning module while excluding their compiled outputs.
Native/Python source fingerprints include these producer inputs and newly added adapter Rust sources.

Content pins establish agreement with the reviewed official artifacts; they do not prove that
publishers, the compiler or native optimizer contain no unknown vulnerabilities. A Cargo advisory
scan covers known Rust advisories in the selected lockfile, not Binaryen's C++ implementation.

## Artifact and preview commands

The Pages validator checks both theme SVGs against the generated assets and checks runtime files
against the bundle manifest. With `--require-wasm`, both the binding module and its compiled WASM
payload are required. The source packer rejects archive or checksum destinations that alias a
source file, including paths through a parent directory.

After generation, run native validation followed by the supplemental Python artifact validator.
With default paths, use `sourcefield validate --root CONSUMER` and then
`python3 scripts/validate_artifact.py --root CONSUMER --require-wasm`.
For custom paths, select each command's independent inputs explicitly:

```sh
sourcefield validate --root CONSUMER \
  --config config/custom-profile.toml \
  --assets output/assets \
  --state output/assets/profile-state.json

python3 scripts/validate_artifact.py --root CONSUMER \
  --config config/custom-profile.toml \
  --assets output/assets \
  --docs output/site \
  --readme profile/README.md \
  --require-wasm
```

`--assets` does not change the native validator's default `--state`; pass both for a relocated state.
Only the Python command accepts `--docs` and `--readme`. Use the same configuration and output paths
chosen during generation. Keep README image links relative to that README's location.

The supplemental standard-library validator uses `resolved-config.json` from the selected assets
directory for merged imported package authority. It checks SVG safety in presentation contexts, accessible text, paired state,
README links and local resources; it does not authenticate remote imports or replace native validation.
The browser fixture gate runs both validators and geometry checks on actual generated artifacts.

Add `--workflow-root CONSUMER` to check consumer workflow source controls against the current
`docs/consumer-workflow.yml.template` contract. The update workflow must reference the reusable
Sourcefield generator exactly once at a full commit SHA; present remote action references must also
be immutable. An additional `validate.yml` is checked when present. Older `configure-pages` entries
remain permitted. The current template explicitly forwards optional
`PROFILE_TOKEN`; its presence alone does not enable private aggregation. This option checks
source conventions, not hosted execution, release authentication or lock equality; use `check_pin.py`
for the latter. Existing older consumer-local validator copies are not upgraded by this tooling change.

For local image review with an already installed Chrome/Chromium:

```sh
python3 scripts/capture_previews.py --site CONSUMER/docs --output /absolute/new-preview-directory
```

This captures the README SVG and interactive site without installing a browser. Screenshots are
manual review evidence, not an automated assertion of visual correctness. Browser behavior remains
covered by `scripts/verify-browser.mjs` and the shared fixture gate.

`python3 scripts/verify_publication.py --binary target/debug/sourcefield` exercises two generations
and publications separated by genuine fresh clones. Git operations are confined to temporary fixture
repositories with a local bare remote. The fixture commits the synthetic observation bytes at
`assets/source-snapshot.json` with its matching ownership digest, modeling a generated consumer
that already retains observations at the production-selected input path.
Each checkout, candidate and publication must preserve those bytes exactly. Runtime WASM/glue
remains ignored while ownership is retained; the second checkout regenerates those missing files.
This executable publication check is separate from `scripts/verify.sh`; run it explicitly after
building the matching native/WASM pair to cover the workflow's fresh-checkout path locally.

Pull requests run native Rust tests on Linux, macOS and Windows, plus portable Python distribution
checks. Linux additionally runs the complete WASM/browser gate. Hosted results are required before
claiming cross-platform execution; a local macOS run does not establish Windows success.

Dependabot covers Cargo, GitHub Actions, the Rust toolchain and the browser npm manifest/lockfile.
The separate read-only tool-freshness workflow checks the Binaryen manifest against the official
release metadata. The root lockfile also covers the exact binding adapter dependency.
Existing `cargo clippy`, compiler/rustdoc gates,
Python AST parsing and Node syntax/tests remain required. No additional linter or audit executable
is silently introduced: dependency-advisory scanning is not claimed by these checks. A dedicated
advisory tool requires a separately reviewed tool/version and update policy.

The primary `release_browser_fixtures.py` gate always runs
`cargo test --locked -p sourcefield-cli generated_live_history_round_trips_producer_metadata` with
`SOURCEFIELD_TEST_HISTORY_OUTPUT` set to a fresh fixture directory. It forwards that path to each
browser run and requires the `real Rust producer history archive selected` result in every report.
Missing producer output or missing browser evidence fails the gate; it cannot silently skip this check.
For an individual browser investigation, export the same variable when generating the Rust fixture
and when invoking `scripts/verify-browser.mjs`.

## Icon catalog coverage

The shared browser fixture gate selects both built-ins and a consumer-owned icon in all seven
fixtures, including namespaced organization imports. `--require-icons` makes missing
fixture coverage fail instead of silently skipping it. Browser checks cover approved geometry,
clipping, both themes, static output, fixed phases, pause/resume and reduced motion. Visibility-event
probes exercise timing restoration; they do not claim to measure operating-system background
throttling. Native tests cover strict parsing, numeric and expansion budgets, semantic identity,
shared definitions, import collisions, extraction and captured replay.

To measure rendering after building a representative state, use:

```sh
cargo run --release --locked -p sourcefield-render --example render_measure -- STATE.json 100 icons
```

This compares legacy, built-in and shared-custom triplets with the same allocator instrumentation
and output hashing. Preparation allocations must agree, output hashes must remain stable and
retained bytes after output disposal must be zero. Compare timing only within matching harness
modes and inputs; these measurements do not establish a universal speedup or process RSS.

## Publication providers

Build the matching runtime and CLI first. Use an empty output path outside the checkout.
The example assumes the normal Cargo target directory. Substitute the configured binary
path when using a shared build cache.

```sh
cargo build --locked -p sourcefield-cli
python3 -B tests/integration/provider_artifacts.py --binary target/debug/sourcefield \
  --runtime runtime --output "$RUNNER_TEMP/provider-fixture"
node scripts/verify-browser.mjs --site "$RUNNER_TEMP/provider-fixture/docs" \
  --output "$RUNNER_TEMP/provider-evidence" \
  --playwright-module "$SOURCEFIELD_PLAYWRIGHT_MODULE" --browser "$SOURCEFIELD_CHROMIUM"
```

The offline probe checks all 18 providers individually, in a combined profile and through
organization composition and extraction. It validates links independently and replays
the recorded inputs. The browser test measures actual text bounds and checks links,
navigation, reduced motion and history. These synthetic checks do not prove live availability.

Use `cargo run --locked -p sourcefield-collector --example public_channels` separately to
probe public reference subjects on the 16 direct providers. Record the selected facts,
source, time and independent expectations. Run the separate [proof checks](evidence.md)
for npm and the two producer-mediated catalogs. A release requires authorized positive and
negative listing reports, including stale rehosting and an absent version. A fixture or
unavailable issuer cannot satisfy that gate.

Run `cargo run --locked -p sourcefield-collector --example public_regressions` for two
strict passes over five large npm histories and eighteen PyPI projects without a
Python target (41 results per pass). The probe then repeats both passes for PyPI
with a fresh snapshot and Python 3.12 (36 results per pass). Compare both latest
and the exact pins against the registries. The openpyxl and semver histories
exercise invalid interpreter requirements. The awswrangler case checks that a
legacy wheel with comma-separated tags leaves latest and 3.19.0 available.
The pyzmq, scapy and fabric cases exercise local builds and old platform archives.
The pydantic-core case exercises both latest and an exact version. Its public
index can change size. Offline tests force one, two and three ranges and check
revision changes, transport cancellation, byte limits and cache restrictions.
These public probes require network access and do not publish anything.

For Go, compare tagged selections with `go list -m -json <module>@latest`.
Check untagged modules by pinning the reported pseudo-version. Confirm that
strict collection rejects withdrawn pins even when a prior capture is fresh.
The collector tests cover interrupted responses, malformed HTTP, partial
range retries, scoped npm denial and missing LuaRocks revisions. The mixed
browser fixture includes a root Go module and a long Homebrew cask pin.

Use `cargo run --release --locked -p sourcefield-core --example benchmark` for the
unchanged profile, growth and capacity baselines. Compare medians on the same host and
toolchain. The request limits cover collector HTTP and response buffering. External proof
processes also use CPU, heap and trust services. Measure them separately during qualification.
Do not interpret the buffer ceiling as the resident memory of the entire process tree.
