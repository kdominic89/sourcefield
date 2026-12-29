# Sourcefield

Sourcefield renders animated GitHub profile diagrams, interactive browser views and managed
README project/package sections from one Rust implementation. Personal and organization profiles
share the generator while keeping their authored content, collection permissions and output separate.

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/preview/sourcefield.static.svg">
  <source media="(prefers-color-scheme: light)" srcset="docs/preview/sourcefield.light.svg">
  <img src="docs/preview/sourcefield.dark.svg" alt="Synthetic Sourcefield profile showing personal projects, an organization and its NuGet packages">
</picture>

The preview uses fictional accounts and projects from the included example configuration.
The generated browser view adds navigation, filters and history; the README image is an SVG.

## Try it locally

Use Bash on macOS/Linux or Git Bash on Windows, with Git, Rustup and Python 3.11+ available.
Install the native build tools too: Xcode Command Line Tools on macOS, a C compiler/linker on Linux,
or MSVC C++ Build Tools and the Windows SDK on Windows.
Run the following from the root of a Sourcefield checkout. Rustup selects the repository's pinned
Rust toolchain; Cargo uses `Cargo.lock`. The initial tool and dependency downloads require network
access. Profile generation below is offline and needs no GitHub token.

The browser build compiles its binding adapter from the same locked Cargo workspace and provisions
only the pinned official Binaryen optimizer for the current host. Archive and executable/library
checksums come from `tools/binaryen.json`. Before execution, the optimizer and its required library
are copied into a private build directory while their contents are authenticated. No global WASM
packager installation is required. After the first successful build and Cargo dependency fetch,
`bash scripts/build-wasm.sh --offline` reuses these inputs without downloading them.

Build the browser runtime and generate a complete synthetic profile in a new temporary directory:

```sh
bash scripts/build-wasm.sh
sourcefield_root="$PWD"
preview_root="$(mktemp -d)"
mkdir -p "$preview_root/config"
cp config/profile.toml config/offline-snapshot.json "$preview_root/config/"
cp examples/consumer-readme.md "$preview_root/README.md"

cargo run --locked -p sourcefield-cli -- generate \
  --root "$preview_root" \
  --config config/profile.toml \
  --fallback-snapshot config/offline-snapshot.json \
  --runtime "$sourcefield_root/runtime" \
  --readme README.md \
  --offline

cargo run --locked -p sourcefield-cli -- validate --root "$preview_root"
python3 scripts/validate_artifact.py --root "$preview_root" --require-wasm
printf 'Preview directory: %s\n' "$preview_root"
```

Serve the result in the same shell, then open <http://127.0.0.1:8080>:

```sh
bash scripts/serve.sh "$preview_root/docs"
```

Press Ctrl+C to stop the server. The generated `assets/` directory contains the dark, light and
reduced-motion SVGs; `docs/` contains the interactive site. The temporary directory remains available
for inspection. Edit its `config/profile.toml` and rerun generation to experiment with the content.

For a real consumer, use its checkout as `--root` and its approved configuration. Add
`--readme README.md` to update existing managed sections; organization consumers may use
`--readme profile/README.md`. Use the marker pairs in [the example README](examples/consumer-readme.md).
A normal online refresh uses `--strict-live`; replay of an existing capture uses `--offline --locked`.
The first synthetic preview uses `--offline` alone because it has no earlier capture to replay.
See [configuration](docs/configuration.md) for projects, packages and organization imports.
Use the [icon catalog](docs/icons.md) to draw hubs, project orbits and package motifs in TOML.
Each consumer can choose [curved connections](docs/configuration.md#orbital-layout) and a
[compact family overview or detailed NuGet list](docs/families.md). Both layouts share the same
organization manifest. Planned packages stay separate from published counts and links.
Enable [release lines](docs/families.md#release-lines) to show each maintained package major
alongside its .NET targets. Each package uses its latest stable version on that line or the
latest prerelease when the line has no stable version yet.

## Distribution channels

One project can publish a library, release assets, container images and installable tools.
Use [distribution sections](docs/providers.md) to choose among 18 providers and select
versions, channels and targets independently. Each section can have its own layout.
The same selections drive the README links, SVG, browser and archived views.

Existing schema 1 profiles need no edits. For new sections, follow the
[configuration guide](docs/configuration.md) and [family examples](docs/families.md).
Automatic npm admission and signed catalog checks have additional
[evidence requirements](docs/evidence.md). See the [upgrade procedure](docs/operations.md)
before changing the generator or either end of a shared organization import.

## Ownership

| Sourcefield | Consumer repositories |
| --- | --- |
| Model, collection, layout, rendering and browser source | Approved profile facts, presentation and custom icons |
| Versioned configuration and migration tools | Canonical organization manifests |
| Native CLI and complete browser release bundle | Captured observations, imports and history |
| Generation, validation and release workflows | Generator lock, schedule and publication permissions |

Each organization owns one canonical content manifest. A personal profile explicitly imports its
selected organizations; additional organizations use the same schema and renderer. Private project
summaries enter through explicitly approved consumer content, not repository inspection.

## Distribution

Release assets cover macOS ARM64/Intel, Linux ARM64/x64 (GNU) and Windows x64 (MSVC), plus one matching
browser/WASM bundle. Consumers pin `sourcefield.lock.json` and the corresponding reusable-workflow
commit. The bootstrap verifies release integrity and build provenance before extraction or execution.
See [distribution](docs/distribution.md) for installation and the reviewed pin-update procedure.

The source repository is public. A checkout does not establish that a verified release is available.
Consumer workflow examples remain inert templates until an actual verified release and its commit
are selected.

## Verification and maintenance

Run `bash scripts/verify.sh` for Rust checks, positive/negative tests, browser module tests and
API documentation. Browser execution and performance measurements are documented in
[verification](docs/verification.md). Read [CONTRIBUTING.md](CONTRIBUTING.md),
[ARCHITECTURE.md](ARCHITECTURE.md) and [MAINTAINING.md](MAINTAINING.md) before changing public contracts.
[Repository settings](docs/repository-settings.md) describes enforced checks, release approval and tool updates.

## Contributing and reporting

Use [bug reports and feature requests](https://github.com/kdominic89/sourcefield/issues) for public
feedback. Follow the [contribution guide](CONTRIBUTING.md) and [Code of Conduct](CODE_OF_CONDUCT.md).
Report vulnerabilities through [GitHub private vulnerability reporting](https://github.com/kdominic89/sourcefield/security/advisories/new).
See [SECURITY.md](SECURITY.md) for scope and reporting guidance. Do not post vulnerability details in public issues.
See [CHANGELOG.md](CHANGELOG.md) for versioned changes and pending work.

Sourcefield is licensed under the [Mozilla Public License 2.0](LICENSE). Versions before 0.3.0
remain available under MIT.

Your configuration, data and generated artwork stay yours. Generated pages also contain
Sourcefield's browser files, which keep this license.
