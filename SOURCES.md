# Primary implementation sources

The initial references were checked on 2026-10-04; later sections record their own verification dates.
These references establish external API behavior, not evidence that a hosted release or deployment
has already run.

- Reusable workflows and immutable commit references: https://docs.github.com/en/actions/how-tos/reuse-automations/reuse-workflows
- Caller/callee permissions: https://docs.github.com/en/actions/reference/workflows-and-actions/reusing-workflow-configurations
- Reusable job identity: https://docs.github.com/en/actions/reference/workflows-and-actions/contexts#example-usage-of-job-context-workflow-identity
- Immutable releases: https://docs.github.com/en/code-security/concepts/supply-chain-security/immutable-releases
- Release integrity verification: https://docs.github.com/en/code-security/how-tos/secure-your-supply-chain/secure-your-dependencies/verify-release-integrity
- Build provenance: https://docs.github.com/en/actions/concepts/security/artifact-attestations
- Attestation verification constraints: https://cli.github.com/manual/gh_attestation_verify
- Immutable-release settings and required administration-read permission: https://docs.github.com/en/rest/repos/repos#check-if-immutable-releases-are-enabled-for-a-repository
- Native runner labels and architectures: https://docs.github.com/en/actions/reference/runners/github-hosted-runners
- Concurrency: https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/control-workflow-concurrency
- Commit-pinned repository contents: https://docs.github.com/en/rest/repos/contents#get-repository-content
- Reference resolution: https://docs.github.com/en/rest/commits/commits#get-a-commit
- Strict Serde models: https://serde.rs/container-attrs.html
- TOML: https://toml.io/en/
- Semantic versioning: https://semver.org/

Workflow action revisions are full commit pins. Update them through a reviewed dependency change and
verify vendor release provenance; major-version labels in comments are explanatory only. The Rust
version is pinned in `rust-toolchain.toml` and crates in the root Cargo workspace.
The current Playwright pin and dependency closure live in `tools/browser/package.json` and
`tools/browser/package-lock.json`; dated registry observations below are historical evidence.

- Playwright CI/browser provisioning: https://playwright.dev/docs/ci
- Existing browser test tool: [authoritative manifest](tools/browser/package.json) and
  [official registry metadata](https://registry.npmjs.org/playwright); current dated versions are below.

- Dependabot ecosystems, weekly schedules and grouped Actions updates: https://docs.github.com/en/code-security/reference/supply-chain-security/dependabot-options-reference

## Dependency freshness snapshot

Before choosing or refreshing pins, inspect the latest non-yanked stable crate releases, the stable
Rust distribution manifest, and the official tool/Action releases. Record the retrieval date and
resolved Action commit; a successful build alone does not establish dependency freshness. Recheck
these sources before proposing publication. Future releases can make this dated snapshot obsolete.

Verified on 2026-10-31:

| Direct crate | Exact pin | Primary release metadata |
| --- | --- | --- |
| anyhow | 1.0.104 | https://crates.io/api/v1/crates/anyhow |
| chrono | 0.4.45 | https://crates.io/api/v1/crates/chrono |
| clap | 4.6.7 | https://crates.io/api/v1/crates/clap |
| hex | 0.4.3 | https://crates.io/api/v1/crates/hex |
| reqwest | 0.13.5 | https://crates.io/api/v1/crates/reqwest |
| serde | 1.0.229 | https://crates.io/api/v1/crates/serde |
| serde_json | 1.0.154 | https://crates.io/api/v1/crates/serde_json |
| sha2 | 0.11.1 | https://crates.io/api/v1/crates/sha2 |
| thiserror | 2.0.21 | https://crates.io/api/v1/crates/thiserror |
| tokio | 1.54.1 | https://crates.io/api/v1/crates/tokio |
| toml | 1.1.8+spec-1.1.0 | https://crates.io/api/v1/crates/toml |

Cargo's TOML requirement uses `=1.1.8` because build metadata is ignored in version requirements;
the lockfile retains the complete published version. Reqwest 0.13 moves query encoding behind the
`query` feature and selects Rustls with `rustls`; only `json`, `query` and `rustls` are enabled here.
The Rustls backend now uses reqwest's default AWS-LC provider and platform certificate verifier.
Its transitive libraries are resolved in `Cargo.lock`; no separate direct TLS dependency is added.

- Reqwest 0.13 changes: https://github.com/seanmonstar/reqwest/releases/tag/v0.13.0
- Rust 1.99.1 stable distribution: https://static.rust-lang.org/dist/channel-rust-stable.toml
- actions/checkout v7.0.1: https://github.com/actions/checkout/releases/tag/v7.0.1
- actions/upload-artifact v7.0.2: https://github.com/actions/upload-artifact/releases/tag/v7.0.2
- actions/download-artifact v8.0.2: https://github.com/actions/download-artifact/releases/tag/v8.0.2
- actions/attest v4.2.2: https://github.com/actions/attest/releases/tag/v4.2.2
- Direct attestation action recommendation: https://github.com/actions/attest-build-provenance/blob/v4.2.2/README.md
- actions/upload-pages-artifact v5.0.0: https://github.com/actions/upload-pages-artifact/releases/tag/v5.0.0
- actions/deploy-pages v5.0.1: https://github.com/actions/deploy-pages/releases/tag/v5.0.1
- Ubuntu runner-installed browsers: https://github.com/actions/runner-images/blob/main/images/ubuntu/Ubuntu2404-Readme.md
- Python explicit text-file newlines: https://docs.python.org/3/library/pathlib.html#pathlib.Path.write_text
- Git text normalization: https://git-scm.com/docs/gitattributes

- Rustls platform certificate-store behavior: https://github.com/rustls/rustls-platform-verifier/blob/main/README.md
- AWS-LC native build requirements: https://aws.github.io/aws-lc-rs/requirements/index.html

The 2026-10-17 check included the browser tool and all six existing Action pins, including the
consumer-template Pages Actions. At that check, Playwright 1.64.1 was the current stable patch,
newer than the 1.64.0 Dependabot proposal. Its npm lock binds the exact playwright/playwright-core
tarball integrities; Node >=20 remains supported. All Action release commits above matched at that check.
sha2 0.11.1 requires Rust 1.88, below the workspace's existing 1.99 minimum. The selected toolchain
is the stable 1.99.1 patch; no minimum-version or feature expansion is needed.

- Playwright 1.64.1 package metadata: https://registry.npmjs.org/playwright/1.64.1
- Playwright core integrity metadata: https://registry.npmjs.org/playwright-core/1.64.1
- Playwright patch notes: https://github.com/microsoft/playwright/releases/tag/v1.64.1
- Chromium revision and version: https://github.com/microsoft/playwright/blob/v1.64.1/packages/playwright-core/browsers.json
- Rust patch announcement: https://blog.rust-lang.org/2026/10/15/Rust-1.99.1/
- Minor/patch Dependabot groups: https://docs.github.com/en/code-security/reference/supply-chain-security/dependabot-options-reference#update-types-groups
- Published 0.1.2 identity and date: https://api.github.com/repos/kdominic89/sourcefield/releases/tags/v0.1.2

The dependency PR's actual Chromium 156 regression reached script policy evaluation during XML
parsing, before detached-tree event cleanup. The runtime now rejects event attributes at the same
quote-aware pre-parse boundary as inline styles. Unit and real-browser probes require no XML parse
for rejected event names, no executed handler, no external request and no unexpected CSP violation.
Observed browser behavior and locally executed verification remain separate from vendor API claims.

The separate local RustSec audit also identified RUSTSEC-2026-0346 through RUSTSEC-2026-0349
in the locked transitive Rustls 0.23.45, despite no open repository Dependabot alerts. Its targeted
lockfile update selects patched 0.23.46 under the unchanged Reqwest dependency and TLS features.
The advisory conditions differ; a vulnerable lockfile version alone is not proof that every
exploit path is enabled in this application. No custom client session store, explicit ECH mode,
or Rustls Brotli feature is introduced by the fix.

- Rustls registry and checksum: https://crates.io/api/v1/crates/rustls/0.23.46
- Client session debug redaction: https://rustsec.org/advisories/RUSTSEC-2026-0346.html
- ECH rejection ordering: https://rustsec.org/advisories/RUSTSEC-2026-0347.html
- Optional Brotli certificate memory bound: https://rustsec.org/advisories/RUSTSEC-2026-0348.html
- Authenticated key-share prediction: https://rustsec.org/advisories/RUSTSEC-2026-0349.html

## Dependency and certificate refresh (October 31, 2026)

The complete primary-source check covers all direct crate pins, the Cargo and browser lockfile
closures, the stable Rust distribution, and all six Action release commits
including `docs/consumer-workflow.yml.template`. Rust 1.99.1, Playwright/core 1.64.1 and those Action commits
remain current. Node and Python are runner-provided tools with minimum requirements, not exact
repository release pins. Supported runner OS choices are separate from Action-version freshness.

Tokio 1.54.1 requires Rust 1.85 and includes the timer regression fix for the withdrawn 1.54.0
release.
At the October 31 check, the workspace was preparing 0.1.3 and the latest published release was 0.1.2.

- Tokio release and MSRV: https://github.com/tokio-rs/tokio/releases/tag/tokio-1.54.0
- Tokio timer correction: https://github.com/tokio-rs/tokio/releases/tag/tokio-1.54.1

The local audit identifies RUSTSEC-2026-0382 in rustls-webpki 0.103.15 and RUSTSEC-2026-0383 in
webpki-root-certs 1.0.9. The compatible lock refresh selects corrected stable 0.103.16 and 1.0.11.
Both concern certificate paths through distrusted emSign intermediates. Keep the existing Reqwest
features, crypto provider and platform verifier; an affected lock entry alone does not establish
that every shipped target uses the bundled roots or the same certificate-path implementation.
The native platform verifier delegates to Apple/Windows trust APIs and uses WebPKI with native
roots on Linux/other supported Unix targets.

- WebPKI certificate-path fix: https://rustsec.org/advisories/RUSTSEC-2026-0382.html
- Root-bundle correction: https://rustsec.org/advisories/RUSTSEC-2026-0383.html
- WebPKI implementation fix: https://github.com/rustls/webpki/pull/546
- Root removal: https://github.com/rustls/webpki-roots/pull/133
- Platform selection: https://github.com/rustls/rustls-platform-verifier/tree/v/0.7.1/src/verification
- Disclosure and offline certificate-chain fixtures: https://emudhra.we-have-a-problem.com/

Refresh versions admitted by the existing dependency graph; do not force older platform or
compatibility packages to unrelated major lines. A registry/solver comparison proves availability,
not successful compilation or security behavior. Audits, focused certificate checks, required
workspace/browser checks and real consumer acceptance provide separate verification evidence.

## Ubuntu browser sandbox

- Actual failing runner image permission setup (20260927.320.1): https://github.com/actions/runner-images/blob/ubuntu24/20260927.320/images/ubuntu/scripts/build/configure-system.sh
- Playwright public bundled executable path: https://playwright.dev/docs/api/class-browsertype#browser-type-executable-path
- Full Chromium headless selection and `--no-shell`: https://playwright.dev/docs/browsers#chromium-new-headless-mode
- Chromium namespace allowlisting: https://chromium.googlesource.com/chromium/src/+/main/docs/security/apparmor-userns-restrictions.md
- Legacy SUID sandbox limitations: https://chromium.googlesource.com/chromium/src/+/main/docs/linux/suid_sandbox_development.md

The image's final permission setup applies `chmod -R 777 /opt`, so its preinstalled Chrome helper
does not retain trustworthy setuid permissions. The workflow uses the documented `userns` profile
for one exact bundled executable instead. The browser path is resolved once and reused for the
policy and explicit browser launch, retaining the pinned Playwright/Chromium pairing.

## Review corrections: API contracts checked on 2026-10-06

- Vec capacity is at least the requested amount; the allocator may provide more:
  https://doc.rust-lang.org/std/vec/struct.Vec.html#method.with_capacity
- Reading to EOF does not promise a fixed final capacity:
  https://doc.rust-lang.org/std/io/trait.Read.html#method.read_to_end
- Job execution timeout and environment dispatch:
  https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax#jobsjob_idtimeout-minutes
  https://docs.github.com/en/actions/concepts/workflows-and-actions/deployment-environments
- crates.io excludes yanked versions when calculating the highest stable release:
  https://github.com/rust-lang/crates.io/blob/0ea9b2cc5237d037b7e690d26015bc458cf14d28/crates/crates_io_database/src/models/krate.rs#L193
  https://doc.rust-lang.org/cargo/commands/cargo-yank.html

The official npm metadata for both packages in the current browser lockfile was checked against
their exact resolved URLs and integrity values. Both matched; no package version changed.

## Icon catalog contracts checked on 2026-10-06

- Strict fields and tagged variants: https://serde.rs/container-attrs.html and https://serde.rs/enum-representations.html
- SVG path semantics: https://www.w3.org/TR/SVG2/paths.html#PathDataBNF
- SVG geometry: https://www.w3.org/TR/SVG2/shapes.html
- Event attributes execute code: https://www.w3.org/TR/SVG2/interact.html#EventAttributes
- SVG resource references: https://www.w3.org/TR/SVG2/linking.html
- TOML accepts nonfinite floats: https://toml.io/en/v1.1.0#float
- Explicit finite-number checks: https://doc.rust-lang.org/std/primitive.f32.html#method.is_finite
- Respecting reduced motion: https://www.w3.org/WAI/WCAG22/Techniques/css/C39.html
- Document visibility events and their bubbling behavior: https://html.spec.whatwg.org/multipage/interaction.html#page-visibility

The catalog uses typed absolute commands and semantic paint enums instead of parsing arbitrary SVG.
An element-name allowlist alone would still admit executable attributes or external references.
Geometry admission therefore happens in the shared core, before SVG rendering, and the
existing browser SVG boundary remains in place. No new dependency is required.

## Manual release contracts checked on 2026-10-06

- Dispatch captures the selected ref and commit: https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows#workflow_dispatch
- Original and current initiating actors: https://docs.github.com/en/actions/reference/workflows-and-actions/contexts#github-context
- Reruns preserve the original SHA/ref: https://docs.github.com/en/actions/how-tos/manage-workflow-runs/re-run-workflows-and-jobs
- Draft flag, fixed target commit and workflow-file permission failures: https://docs.github.com/en/rest/releases/releases#create-a-release
- Draft lookup requires push access: https://docs.github.com/en/rest/releases/releases#list-releases
- CLI draft creation and immutable publication: https://cli.github.com/manual/gh_release_create
- Exact matching refs and empty successful responses: https://docs.github.com/en/rest/git/refs#list-matching-references
- Tag-qualified commit resolution (`tags/TAG_NAME`): https://docs.github.com/en/rest/commits/commits#get-a-commit
- Uploaded asset digests can be null: https://docs.github.com/en/rest/releases/assets#get-a-release-asset
- Immutability and non-reusable published tag names: https://docs.github.com/en/code-security/concepts/supply-chain-security/immutable-releases
- Repository immutability setting and administration-read requirement: https://docs.github.com/en/rest/repos/repos#check-if-immutable-releases-are-enabled-for-a-repository

The release target is ignored when its tag already exists, so both preparation and publication
require an absent tag. Preparation has read access and cannot validate every unpublished draft;
the publisher checks matching draft identity, complete asset names, sizes and digests before its
final tag check. `--draft` leaves the new tag pending until publication. A missing remote digest is
rejected rather than accepted as evidence. The publication token receives no administration scope.

## Python tooling structure checked on 2026-10-06

- Importable modules, package ownership and module search: https://docs.python.org/3.11/tutorial/modules.html
- Test discovery and module identities: https://docs.python.org/3.11/library/unittest.html#test-discovery
- Mock targets follow caller lookup: https://docs.python.org/3.11/library/unittest.mock.html#where-to-patch
- Shared dictionary type contracts: https://docs.python.org/3.11/library/typing.html#typing.TypedDict
- Remote action and reusable workflow references: https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax
- Explicit test platform admission: https://docs.python.org/3.11/library/unittest.html#unittest.skipUnless
- Windows process executable search order: https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-createprocessw
- Windows subprocess executable selection: https://docs.python.org/3.12/library/subprocess.html#popen-constructor
- Official Windows 2025 runner shell inventory: https://github.com/actions/runner-images/blob/main/images/windows/Windows2025-Readme.md#shells

Windows can resolve its System32 WSL launcher before a Git Bash executable found through PATH.
Actual Bash dispatch fixtures are therefore scoped to POSIX; portable release CLI and wiring tests
remain enabled on Windows. This source evidence does not prove which executable a specific hosted
run started, nor does a simulated skip probe establish a full Windows test run.

The internal tooling package needs no installation or third-party dependency. Shared type hints
improve caller/IDE support but do not replace validation of release locks or consumer inputs.
Workflow-source checks enforce the current template's conventions; they are not a general YAML parser
or evidence of hosted workflow execution.

## Cross-consumer parity verification (October 7, 2026)

- [Reusable workflow inputs and secrets](https://docs.github.com/en/actions/how-tos/reuse-automations/reuse-workflows#using-inputs-and-secrets-in-a-reusable-workflow)
  establish explicit caller input and secret forwarding; caller environment variables do not propagate.
- [Context availability](https://docs.github.com/en/actions/reference/workflows-and-actions/contexts#context-availability)
  permits caller inputs and repository variables in `jobs.<job_id>.with`.
- [Workflow identity in the job context](https://docs.github.com/en/actions/reference/workflows-and-actions/contexts#example-usage-of-job-context-workflow-identity)
  provides the reusable workflow repository and source commit used for authenticated installation.
- [Optional secrets](https://docs.github.com/en/actions/how-tos/write-workflows/choose-what-workflows-do/use-secrets#using-secrets-in-a-workflow)
  are empty strings when unset. Warning and public-only continuation are the consumer compatibility contract.
- Official GitHub release/tag APIs verified checkout v7.0.1, upload-artifact v7.0.2,
  download-artifact v8.0.2, upload-pages-artifact v5.0.0 and deploy-pages v5.0.1 pins.
- The official Rust stable manifest and both Playwright npm package records were checked against
  the committed toolchain and lockfile. These dated checks do not claim future freshness.

## Release documentation checked on 2026-11-01 (Europe/Berlin)

The official published `v0.1.2` release was stable and immutable at this check. Its target and resolved
tag commit both identified `cd2e2b6779c82a3f64346a47d40da4967fcc0dc5`. This is a dated verification
identity, not a moving download default or a claim that the workspace's 0.1.3 build is published.

Release-lock acquisition verifies the selected release, the downloaded lock asset and its attestation
against an independently reviewed source commit. `check_pin.py` separately validates the lock schema
and literal reusable-workflow mirror. It does not authenticate a downloaded lock. The publisher uses
GitHub's generated release notes; it does not import or rewrite the repository changelog.

- Published release metadata: https://api.github.com/repos/kdominic89/sourcefield/releases/tags/v0.1.2
- Resolved release source: https://api.github.com/repos/kdominic89/sourcefield/commits/v0.1.2
- Release verification: https://cli.github.com/manual/gh_release_verify
- Exact asset download: https://cli.github.com/manual/gh_release_download
- Release-asset verification: https://cli.github.com/manual/gh_release_verify-asset
- Attestation source/signer constraints: https://cli.github.com/manual/gh_attestation_verify
- Generated release notes: https://cli.github.com/manual/gh_release_create

## Dependency and tooling verification (December 23, 2026)

The workspace was at 0.1.4 when these checks ran. That version was never published.
The [0.2.0 changelog](CHANGELOG.md#020) includes the dependency and tooling changes
verified here.

The direct Rust pins below matched the latest stable, non-yanked registry entries at the
time of the check. The registry checksums matched Cargo.lock. The Playwright pair matched
the npm integrity values. The workflow and caller template pins matched the release commits.

- [Rust stable channel](https://static.rust-lang.org/dist/channel-rust-stable.toml) at 1.100.1
- [Chrono maintenance advisory](https://rustsec.org/advisories/RUSTSEC-2026-0543.html)
- [OffsetDateTime parsing and formatting](https://docs.rs/time/0.3.55/time/struct.OffsetDateTime.html)
- [GitHub REST API rate limits](https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api)
- [Default branch commit listing](https://docs.github.com/en/rest/commits/commits#list-commits)
- [Python file locks on Unix](https://docs.python.org/3/library/fcntl.html#fcntl.flock)
- [Python file locks on Windows](https://docs.python.org/3/library/msvcrt.html#msvcrt.locking)

| Dependency | Verified version |
| --- | --- |
| [anyhow](https://crates.io/api/v1/crates/anyhow/1.0.105) | 1.0.105 |
| [clap](https://crates.io/api/v1/crates/clap/4.6.10) | 4.6.10 |
| [hex](https://crates.io/api/v1/crates/hex/0.4.3) | 0.4.3 |
| [reqwest](https://crates.io/api/v1/crates/reqwest/0.13.5) | 0.13.5 |
| [serde](https://crates.io/api/v1/crates/serde/1.0.230) | 1.0.230 |
| [serde_json](https://crates.io/api/v1/crates/serde_json/1.0.157) | 1.0.157 |
| [sha2](https://crates.io/api/v1/crates/sha2/0.11.3) | 0.11.3 |
| [thiserror](https://crates.io/api/v1/crates/thiserror/2.0.21) | 2.0.21 |
| [time](https://crates.io/api/v1/crates/time/0.3.55) | 0.3.55 |
| [tokio](https://crates.io/api/v1/crates/tokio/1.55.0) | 1.55.0 |
| [toml](https://crates.io/api/v1/crates/toml/1.2.3+spec-1.1.0) | 1.2.3+spec-1.1.0 |
| [playwright](https://registry.npmjs.org/playwright/1.66.1) | 1.66.1 |
| [playwright-core](https://registry.npmjs.org/playwright-core/1.66.1) | 1.66.1 |

| Action release | Commit |
| --- | --- |
| [actions/checkout v7.0.1](https://github.com/actions/checkout/releases/tag/v7.0.1) | `3d3c42e5aac5ba805825da76410c181273ba90b1` |
| [actions/attest v4.2.2](https://github.com/actions/attest/releases/tag/v4.2.2) | `1e69f48acb82d1966a394da916b4c1698aa569d6` |
| [actions/upload-artifact v7.0.2](https://github.com/actions/upload-artifact/releases/tag/v7.0.2) | `cf430e030ddbb5b0abf93d22962f4752f3646cd9` |
| [actions/download-artifact v8.0.2](https://github.com/actions/download-artifact/releases/tag/v8.0.2) | `9000827ccba6bdab643e8b6fd33ac0654aef8333` |
| [actions/upload-pages-artifact v5.0.1](https://github.com/actions/upload-pages-artifact/releases/tag/v5.0.1) | `184611a949513b20f61dfa428290541c8711cfdf` |
| [actions/deploy-pages v5.0.1](https://github.com/actions/deploy-pages/releases/tag/v5.0.1) | `368f82528645a54fb793d4d04e342629a3f51346` |

## Dependency and tooling verification (December 31, 2026)

The direct Rust pins below matched the latest stable, non-yanked registry entries, and the
registry checksums matched Cargo.lock. Transitive crates were moved to their latest compatible
releases. The Playwright pair, the npm provenance verifier and every action pin from the
[previous check](#dependency-and-tooling-verification-december-23-2026) were still current.
The minimum Rust version stays at 1.99.

`sigstore` 5.0.3 still brings glob 14, which is affected by
[GHSA-ph72-6qx5-m2gq](https://github.com/advisories/GHSA-ph72-6qx5-m2gq) and
[GHSA-w4g8-mp59-hhc3](https://github.com/advisories/GHSA-w4g8-mp59-hhc3). An npm override
selects glob 15.0.20. Remove it as soon as `cacache` requires glob 15 itself.

- [Rust stable channel](https://static.rust-lang.org/dist/channel-rust-stable.toml) at 1.101.0
- [Reqwest 0.13.6 changes](https://github.com/seanmonstar/reqwest/releases/tag/v0.13.6)
- [Hyper 1.13.0 changes](https://github.com/hyperium/hyper/releases/tag/v1.13.0)
- [Hyper 1.13.1 changes](https://github.com/hyperium/hyper/releases/tag/v1.13.1)
- [Tokio 1.55.1 changes](https://github.com/tokio-rs/tokio/releases/tag/tokio-1.55.1)

| Dependency | Verified version |
| --- | --- |
| [anyhow](https://crates.io/api/v1/crates/anyhow/1.0.105) | 1.0.105 |
| [clap](https://crates.io/api/v1/crates/clap/4.6.10) | 4.6.10 |
| [hex](https://crates.io/api/v1/crates/hex/0.4.3) | 0.4.3 |
| [hyper](https://crates.io/api/v1/crates/hyper/1.13.1) | 1.13.1 |
| [pep440_rs](https://crates.io/api/v1/crates/pep440_rs/0.7.3) | 0.7.3 |
| [quick-xml](https://crates.io/api/v1/crates/quick-xml/0.43.0) | 0.43.0 |
| [reqwest](https://crates.io/api/v1/crates/reqwest/0.13.6) | 0.13.6 |
| [semver](https://crates.io/api/v1/crates/semver/1.0.28) | 1.0.28 |
| [serde](https://crates.io/api/v1/crates/serde/1.0.230) | 1.0.230 |
| [serde_json](https://crates.io/api/v1/crates/serde_json/1.0.158) | 1.0.158 |
| [sha2](https://crates.io/api/v1/crates/sha2/0.11.3) | 0.11.3 |
| [thiserror](https://crates.io/api/v1/crates/thiserror/2.0.27) | 2.0.27 |
| [time](https://crates.io/api/v1/crates/time/0.3.55) | 0.3.55 |
| [tokio](https://crates.io/api/v1/crates/tokio/1.55.1) | 1.55.1 |
| [toml](https://crates.io/api/v1/crates/toml/1.2.3+spec-1.1.0) | 1.2.3+spec-1.1.0 |

## NuGet release lines (2026-12-23)

- [GitHub repository metadata](https://docs.github.com/en/rest/repos/repos#get-a-repository)
  documents the repository ID, full name, private flag and visibility.
- [GitHub REST API quotas](https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api)
  distinguish anonymous requests per IP address from workflow requests per repository.
- [Workflow token permissions](https://docs.github.com/en/actions/concepts/security/github_token)
  describe the scope of the built-in installation token.
- [GitHub repository contents](https://docs.github.com/en/rest/repos/contents#get-repository-content)
  documents the raw media type and selection of the default branch or an explicit ref.
- [NuGet search](https://learn.microsoft.com/en-us/nuget/api/search-query-service-resource)
  describes package owners, listed version entries and prerelease and SemVer 2 options.
- [NuGet package versioning](https://learn.microsoft.com/en-us/nuget/concepts/package-versioning#normalized-version-numbers)
  describes normalization of numeric components, revisions and build metadata.
- The [NuGet manifest reference](https://learn.microsoft.com/en-us/nuget/reference/nuspec#version)
  specifies the 64-character nuget.org version limit.
- NuGet.Client's [version parser](https://github.com/NuGet/NuGet.Client/blob/dev/src/NuGet.Core/NuGet.Versioning/NuGetVersionFactory.cs)
  and [version comparer](https://github.com/NuGet/NuGet.Client/blob/dev/src/NuGet.Core/NuGet.Versioning/VersionComparer.cs)
  define prerelease identifier validation and numeric, case-insensitive ordering. Sourcefield
  applies its stable-first preference separately for each active major before comparing labels.

The opt-in policy file, supported literal build-property subset and display limits are
[Sourcefield conventions](docs/families.md#release-lines).

## Distribution provider contracts

The [provider table](docs/providers.md) links each lookup and selector to its upstream
contract. The [evidence guide](docs/evidence.md) identifies issuer, subject, workflow and
observation requirements. For the 0.3.0 implementation, the reviewed parser dependencies are
[semver](https://crates.io/crates/semver/1.0.28),
[pep440_rs](https://crates.io/crates/pep440_rs/0.7.3) and
[quick-xml](https://crates.io/crates/quick-xml/0.43.0). Cargo.lock records the resolved graph.

The [optional verifier lock](tools/publication-proof/package-lock.json) is part of native
generator identity. Review the [Sigstore JS advisories](https://github.com/sigstore/sigstore-js/security/advisories),
[npm provenance checks](https://docs.npmjs.com/viewing-package-provenance/) and
[GitHub CLI attestation options](https://cli.github.com/manual/gh_attestation_verify)
before updating it. A registry response or package signature alone cannot establish
the authorized repository, workflow and build commit.

## Publication provider checks (2026-12-29)

- [npm dist-tag lookup](https://github.com/npm/cli/blob/latest/lib/commands/dist-tag.js#L181-L190)
  and [version metadata](https://github.com/npm/registry/blob/main/docs/REGISTRY-API.md#getpackageversion)
  support bounded selection without parsing all historical releases.
- [PyPI Simple API](https://packaging.python.org/en/latest/specifications/simple-repository-api/#project-detail)
  and [version ordering](https://packaging.python.org/en/latest/specifications/version-specifiers/#public-version-identifiers)
  distinguish legacy files from comparable versions.
- [Local version identifiers](https://packaging.python.org/en/latest/specifications/version-specifiers/#local-version-identifiers)
  describe downstream builds. The [wheel filename rules](https://packaging.python.org/en/latest/specifications/binary-distribution-format/#file-name-convention)
  distinguish build tags from versions. The [source distribution format](https://packaging.python.org/en/latest/specifications/source-distribution-format/)
  distinguishes current names from legacy archives. Check the complete release
  against the project inventory before admitting artifacts.
- [packaging's specifier parser](https://github.com/pypa/packaging/blob/main/src/packaging/specifiers.py)
  skips empty clauses. [pip's package finder](https://github.com/pypa/pip/blob/main/src/pip/_internal/index/package_finder.py)
  ignores invalid `Requires-Python` specifiers. [Compressed tags](https://packaging.python.org/en/latest/specifications/platform-compatibility-tags/#compressed-tag-sets)
  use dots between alternatives in a wheel filename.
- The [PyPI index API](https://docs.pypi.org/api/index-api/) defines the JSON
  representation. [If-Range](https://www.rfc-editor.org/rfc/rfc9110.html#section-13.1.5)
  and [combining parts](https://www.rfc-editor.org/rfc/rfc9110.html#section-15.3.7.3)
  require a strong validator when assembling an index. Range support is checked
  on each response and is not assumed for all servers.
- Go's [query filter](https://go.dev/src/cmd/go/internal/modload/query.go#L572),
  [retraction lookup](https://go.dev/src/cmd/go/internal/modload/modfile.go#L210)
  and [path major check](https://go.dev/src/cmd/vendor/golang.org/x/mod/module/module.go#L597)
  distinguish legacy tags, renamed modules and historical gopkg.in pseudo-versions.
- The [Go proxy protocol](https://go.dev/ref/mod#goproxy-protocol),
  [latest revision lookup](https://go.dev/src/cmd/go/internal/modfetch/proxy.go#L391),
  [pseudo-version forms](https://go.dev/src/cmd/vendor/golang.org/x/mod/module/pseudo.go#L47)
  and [retraction source](https://go.dev/src/cmd/go/internal/modload/modfile.go#L202)
  govern checks for explicit pins when the module has no tags.
- Go's [dependency parser](https://go.dev/src/cmd/vendor/golang.org/x/mod/modfile/rule.go#L502)
  reads each retraction independently. Its
  [tokenizer](https://go.dev/src/cmd/vendor/golang.org/x/mod/modfile/read.go#L512),
  [interval grammar](https://go.dev/src/cmd/vendor/golang.org/x/mod/modfile/rule.go#L813)
  and [comparison rules](https://go.dev/src/cmd/vendor/golang.org/x/mod/semver/semver.go#L117)
  distinguish malformed syntax from invalid version tokens.
- Go's [version precedence](https://go.dev/src/cmd/vendor/golang.org/x/mod/semver/semver.go)
  and [module path rules](https://go.dev/src/cmd/vendor/golang.org/x/mod/module/module.go#L252)
  govern retraction bounds and path components. The diagnostic for an
  unavailable retraction list on an exact pin is Sourcefield policy.
- [Homebrew catalog metadata](https://formulae.brew.sh/docs/api/) includes
  [compound cask versions](https://formulae.brew.sh/api/cask/bitfocus-buttons.json).
  The 256-byte cap is a local bound.
- [reqwest errors](https://docs.rs/reqwest/0.13.5/reqwest/struct.Error.html)
  and [hyper errors](https://docs.rs/hyper/1.12.0/hyper/struct.Error.html)
  distinguish incomplete transfers from malformed HTTP without matching messages.
- [LuaRocks version comparison](https://github.com/luarocks/luarocks/blob/main/src/luarocks/core/vers.lua)
  defines letter and numeric suffix weights.
- [MCP server schema](https://static.modelcontextprotocol.io/schemas/2025-12-11/server.schema.json)
  identifies the file digest algorithm and referenced package.
- [GitHub REST rate limits](https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api#exceeding-the-rate-limit)
  describe quota exhaustion and secondary throttling signals.
- RFC 9111 distinguishes [stale HTTP responses](https://www.rfc-editor.org/rfc/rfc9111.html#section-4.2.4)
  from [application data](https://www.rfc-editor.org/rfc/rfc9111.html#section-6).
  The 36-hour recovery limit is Sourcefield policy.

- [PEP 440 implicit post releases](https://packaging.python.org/en/latest/specifications/version-specifiers/#implicit-post-releases)
  describe the numeric hyphen suffix. The index spelling determines the project link.
- [npm view](https://github.com/npm/cli/blob/latest/lib/commands/view.js#L140-L147)
  checks withdrawal on the package document.
- [RFC 9111 private responses](https://www.rfc-editor.org/rfc/rfc9111.html#section-5.2.2.7)
  restrict shared storage of HTTP responses. The observed GitHub public repository
  returned `public` anonymously and `private` with authentication.
- The [NuGet service index](https://learn.microsoft.com/en-us/nuget/api/service-index)
  supplies resource URLs. The search endpoint supplies the package data.

## Browser page

Checked on 2026-12-30. The page writes installation commands only in the documented form of each
provider. Open VSX and the MCP Registry have no single command, because it depends on the editor or
client, so the page links to their entry instead.

| Provider | Reference |
| --- | --- |
| NuGet | https://learn.microsoft.com/en-us/dotnet/core/tools/dotnet-package-add |
| npm | https://docs.npmjs.com/cli/v11/commands/npm-install |
| crates.io | https://doc.rust-lang.org/cargo/commands/cargo-add.html |
| PyPI | https://pip.pypa.io/en/stable/user_guide/ |
| Go modules | https://go.dev/ref/mod |
| Packagist | https://getcomposer.org/doc/03-cli.md |
| Hex | https://hex.pm/docs/usage |
| opam | https://opam.ocaml.org/doc/Usage.html |
| LuaRocks | https://github.com/luarocks/luarocks/blob/main/docs/namespaces.md |
| Maven Central | https://maven.apache.org/guides/introduction/introduction-to-dependency-mechanism.html |
| GitHub Releases | https://cli.github.com/manual/gh_release_download |
| GitHub Container Registry | https://docs.github.com/en/packages/working-with-a-github-packages-registry/working-with-the-container-registry |
| Docker Hub | https://docs.docker.com/reference/cli/docker/image/pull/ |
| VS Code Marketplace | https://code.visualstudio.com/docs/configure/command-line |
| Homebrew | https://docs.brew.sh/Manpage |
| WinGet | https://learn.microsoft.com/en-us/windows/package-manager/winget/install |

The theme button uses the shape and timing of the `sun-moon` icon from Orthelia, which is
available under MPL-2.0 like Sourcefield.
