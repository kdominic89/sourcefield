# Public distribution providers

A distribution connects one family to one public provider. Start with the
[configuration example](configuration.md#add-a-distribution-section) and choose a
provider below. The table links go to the provider's documentation or implementation.
Each example gives a literal member name, an optional target and a selector. Specify
selectors as a TOML array even when you want just one.

## Packages

| `provider` and primary source | Example `name` | Selection and evidence |
| --- | --- | --- |
| [`nuget`](https://learn.microsoft.com/en-us/nuget/api/search-query-service-resource) | `Newtonsoft.Json` | Match the package ID case-insensitively. `latest` follows the search result's listed version. Pin `13.0.3` for the normalized release. A major selector such as `13` prefers stable versions within that major, then prereleases. Framework evidence belongs to [NuGet release lines](families.md#release-lines). |
| [`npm`](https://docs.npmjs.com/cli/v11/commands/npm-dist-tag/) | `@npmcli/package-json` | Use a lowercase bare or scoped name. Each selector is a dist-tag. `latest` and `next` may lead to the same version, an older version or an RC. A dangling tag fails. Preserve deprecation independently of reachability. |
| [`crates-io`](https://doc.rust-lang.org/cargo/reference/registry-index.html) | `serde` | Pin `1.0.228` or select the highest eligible stable version. Check the sparse index against the crate release and its checksum. Exclude yanked records. The path uses the lowercase name. |
| [`pypi`](https://packaging.python.org/en/latest/specifications/simple-repository-api/) | `requests` | Pin `2.32.3` with `target = "3.11"` for Python compatibility. Case and runs of dots, dashes and underscores normalize to lowercase with single dashes. Group files by version. A compatible non-yanked file can keep a release eligible. Final and post releases qualify for `latest`. |
| [`go-modules`](https://go.dev/ref/mod#goproxy-protocol) | `golang.org/x/text` | Pin `v0.23.0` or a valid pseudo-version. Keep path case and major suffixes such as `/v2`. Check the module directive and returned version. Exclude retractions. `latest` prefers stable tags and can use a prerelease if no stable tag qualifies. |
| [`packagist`](https://packagist.org/apidoc#getting-package-data) | `psr/log` | Use lowercase vendor and package. Pin `3.0.2` or select a stable tag. Expand Composer P2 deltas before ranking. Exclude development branches and surface abandonment separately. Links open the package page. |
| [`hex`](https://github.com/hexpm/specifications/blob/main/endpoints.md) | `jason` | Pin `1.4.4` or use the highest eligible stable release. Check the public repository, release and checksum. Retired versions are excluded. |
| [`opam`](https://opam.ocaml.org/doc/Manual.html#Versionordering) | `fmt` | Pin `0.9.0` or use opam version ordering. Discovery and package metadata use the same repository revision. A source checksum describes the referenced archive. Local installation compatibility remains unknown. |
| [`luarocks`](https://luarocks.org/docs) | `leafo/base58` | Use the publisher's JSON manifest. Set `target = "5.4"` for a Lua version from 5.1 through 5.4. Pin `1.1.0-1` to select upstream version `1.1.0` and rock revision `1`. Architecture entries remain separate. The link opens the module page. |
| [`maven-central`](https://maven.apache.org/repositories/metadata.html) | `org.apache.commons:commons-lang3` | Both group and artifact are required. `latest` uses the listed release in artifact metadata, which can differ from its latest field. Pin `3.17.0` and use `target = "jar:sources"` for a classifier or `"jar"` for the ordinary JAR. A sidecar establishes variant availability. |

For crates.io, PyPI, Go modules, Packagist and Hex, use `selectors = ["prerelease"]`
to request a prerelease independently. Eligibility and ordering follow the selected
provider. The collector does not install a package or run a dependency solver.

### Follow a tag and pin another release

These two sections can coexist in a schema 2 profile with the `personal` domain.
The npm lookup follows a moving tag. The Maven lookup checks an exact version
and classifier.

```toml
[[distributions]]
id = "node-package-tools"
domain = "personal"
family = "package-tools"
label = "Node package tools"
provider = "npm"
members = [{ name = "@npmcli/package-json", selectors = ["latest"] }]

[[distributions]]
id = "java-utilities"
domain = "personal"
family = "java-utilities"
label = "Java utility sources"
provider = "maven-central"

[[distributions.members]]
name = "org.apache.commons:commons-lang3"
selectors = ["3.17.0"]
target = "jar:sources"
```

With explicit npm members, a matching public version establishes a listing. A
registry attestation reference alone does not establish a project's authorship.
For discovery, bind a public project and an allowed inventory in
`[distributions.manifest]`. Follow the [evidence guide](evidence.md) for proof
requirements before admitting newly discovered packages.

## Releases, images and catalogs

| `provider` and primary source | Example `name` | Selection and evidence |
| --- | --- | --- |
| [`github-releases`](https://docs.github.com/en/rest/releases/releases) | `cli/cli` | Use `latest` for GitHub's published full release or an exact tag such as `v2.70.0`. An exact tag can select a published prerelease. The repository ID and visibility must remain consistent. Drafts and bare tags do not qualify. A target can require an exact uploaded asset filename. The row opens the release. |
| [`ghcr`](https://docs.github.com/en/packages/working-with-a-github-packages-registry/working-with-the-container-registry) | `github/github-mcp-server` | Supply a tag such as `2.4.2` or a SHA-256 digest. Verify the manifest and the public owner's account type to build the GitHub package link. |
| [`docker-hub`](https://docs.docker.com/reference/api/registry/latest/) | `library/busybox` | Include the namespace even for official images. Pin `1.36.1` or a digest. The public repository link and availability belong to Docker Hub, independently of GHCR. |
| [`vscode-marketplace`](https://github.com/microsoft/vscode-vsce/blob/main/src/main.ts) | `redhat.java` | A verified report supplies the extension ID, ordered versions and targets. `latest` selects a non-prerelease. Use `prerelease` or an exact version to select another listing. The row links to Marketplace. |
| [`open-vsx`](https://github.com/eclipse-openvsx/openvsx/blob/main/server/src/main/java/org/eclipse/openvsx/RegistryAPI.java) | `redhat.java` | Check namespace, extension and version at Open VSX. Pin `1.49.0` with `target = "linux-x64"` or follow the store's `latest`, which can be a prerelease. A target miss stays local to that lookup. |
| [`homebrew`](https://formulae.brew.sh/docs/api/) | `formula/wget` or `cask/firefox` | Use `latest` for the current listing or match its version exactly. Formula revision is separate from the stable version. Keep the whole cask version, including commas. Disabled records are withdrawn. A cask whose version is the moving marker `latest` cannot establish a specific build. |
| [`winget`](https://learn.microsoft.com/en-us/windows/package-manager/winget/show) | `Microsoft.PowerToys` | Use an exact package ID and `latest` or an exact version from an authorized report. The collector checks installer metadata at a resolved public catalog commit. The resulting link opens that revision. Repository metadata alone cannot prove catalog presence. |
| [`mcp-registry`](https://github.com/modelcontextprotocol/registry/blob/main/docs/reference/api/openapi.yaml) | `io.github.github/github-mcp-server` | Use the official `latest` entry or an exact version such as `2.4.2`. The registry can mark the latest version deprecated. Deleted entries lose their link. Package references remain metadata. No server is invoked or tested for health. |

### Verify a platform

```toml
[[distributions]]
id = "busybox-images"
domain = "personal"
family = "busybox"
label = "BusyBox images"
provider = "docker-hub"
members = [{ name = "library/busybox", selectors = ["1.36.1"], target = "linux/amd64" }]
```

Use a lowercase repository path without a registry host. Both image providers require
an explicit selector. `"latest"` is a literal image tag. A digest takes the form
`sha256:` followed by 64 lowercase hexadecimal digits. A tag can move between
refreshes. A captured resolution retains its original digest.

The collector checks the [OCI manifest](https://github.com/opencontainers/distribution-spec/blob/main/spec.md)
against the received bytes. An optional target matches an exact platform descriptor,
including any variant such as `linux/arm64/v8`. The matching child manifest must also
agree with its declared digest, size and media type. A standalone image manifest
without a platform descriptor cannot satisfy a target-specific lookup. The collector
does not fetch layers. An [anonymous pull challenge](https://docs.docker.com/reference/api/registry/auth/)
must name the expected token service, repository and pull-only scope.

### Prepare a report-backed listing

Marketplace and WinGet require an authorized producer, a current signed report
and a matching refresh ID. The following **disabled** example shows where the
report binding belongs. Replace all illustrative producer fields together and follow
[publication evidence](evidence.md) before enabling it. WinGet uses the same
report binding shape with its own provider, member and report path.
For WinGet, omit the extension platform. If a specific installer architecture is
required, set `target` to `x86`, `x64`, `arm`, `arm64` or `neutral`.

```toml
[[distributions]]
id = "editor-tools"
domain = "personal"
family = "editor-tools"
label = "Editor tools"
provider = "vscode-marketplace"
enabled = false

[[distributions.members]]
name = "redhat.java"
selectors = ["latest"]
target = "linux-x64"

[distributions.members.report]
repository = "example-labs/public-evidence"
repository_id = 123456
reference = "main"
path = "reports/redhat.java.json"
workflow = ".github/workflows/check-listing.yml"
```

## How lookups stay independent

- npm resolves the requested dist-tag and fetches metadata for that exact version.
  Unrelated release history cannot exhaust the response budget. Both boolean and
  text deprecation fields are supported. After a missing tag document or release,
  a bounded package lookup can confirm withdrawal from `time.unpublished.time`.
  A 404 alone cannot establish withdrawal. If anonymous dist-tags for a scoped
  package return 401, check the public package document once. Only a public
  404 confirms absence or a matching unpublish record confirms withdrawal.
  Conflicting evidence or an inconclusive lookup cannot enable fallback.
- Go checks the highest compatible tag for a real go.mod before considering
  legacy `+incompatible` releases. The proxy can synthesize a module directive
  for a tag without a file. Read retractions from the eligible head, then
  repeat selection without withdrawn tags. A renamed head can retract an old
  pin, but only the selected module must match the requested path and version.
  Compare retraction bounds by version precedence. For example, a retraction
  of `v0.0.7+incompatible` also excludes `v0.0.7`. Exact selectors still
  have to match the path major. Skip unreadable directives individually.
  Reversed intervals match nothing. As in Go, an invalid version token
  sorts below every valid version. For example, `[bad, v1.1.0]` still
  withdraws releases through `v1.1.0`. A malformed module identity or
  unterminated block still fails the lookup.

  Root modules such as `gotest.tools`, paths such as `git.sr.ht/~sbinet/gg`
  and historical gopkg.in v1 pseudo-pins are valid. Without tags, specify
  a pseudo-version explicitly. Sourcefield reads `@latest` and uses that
  revision's `go.mod` to check retractions. The selected revision still
  needs its own matching module path and exact `.info` version. A checked
  pin is eligible for normal outage recovery without a CLI warning.

  Only an auxiliary 404, including a missing `@latest`, permits an
  otherwise valid exact pin to appear live without a complete check.
  Its own module file must not retract it. The CLI warns even in strict
  mode and records `go:retractions-unchecked:v1` in `facts.evidence`.
  The release may have been withdrawn without the proxy reporting it.
  Such a result cannot seed fallback or override a known withdrawal.
  A known withdrawal stays in effect through outages, missing files
  and failed checks until a complete check clears the same exact pin.
  Otherwise a missing selected file means missing. Access errors,
  invalid metadata and temporary outages never enable this exception.
  HTTP 410 withdraws an exact pin only when it applies to the pin's own
  files. For an auxiliary go.mod it makes the check invalid.
  Earlier captures remain replayable. Before fallback, pseudo-pins need
  a successful poll under this policy (`go:pseudo-retractions:v1`).
  Existing checked tag captures retain their eligibility.
- LuaRocks ignores historical keys without a usable revision. A selected
  release still needs valid architecture data.
- Homebrew accepts names such as `formula/libsigc++` and `cask/temurin@17`.
  Only Homebrew permits versions and exact pins up to 256 bytes. Preserve
  the full version in the snapshot even when display space is limited.
- Disconnects before or during a response share the request's retry budget.
  Discard incomplete bytes. Invalid HTTP syntax, conflicting range validators
  and malformed content cannot authorize fallback.
- PyPI matches the full normalized project name and release in each filename
  against the public versions in the Simple index. Files for other projects,
  local builds such as `15.3.0+fix` and unassignable legacy archives cannot
  supply artifacts or change the winner. An empty version list admits no files.
  Older indexes without a version list require an unambiguous filename and
  matching project. A mismatched index name, an invalid SHA-256 digest on an
  admitted file or conflicting metadata for that file still fails validation.
  An exact pin with no eligible file cannot float to another release. For post
  releases, `3.1.26-1` and `3.1.26.post1` can identify the same release. The
  index supplies the spelling for the link.
  Unsupported filenames, including wheels with comma-separated interpreter
  tags, cannot contribute files to a release. With a Python target, Sourcefield
  checks interpreter tags and each file's `Requires-Python` field independently.
  Empty clauses leave other constraints intact, so `>=3.13,` excludes 3.12.
  An invalid clause such as `>=3.6.*` makes the whole field unusable. Treat it
  as absent to avoid silently selecting an older release. A non-null field of
  the wrong JSON type still fails validation.
  One Simple index supplies all selectors for a project and Python target.
  Sourcefield requests up to 8 MiB per response with identity encoding. Larger
  indexes require contiguous byte ranges with the same strong ETag, total length
  and JSON media type. A server ignoring the first range must return the entire
  index within 8 MiB. A changed or incomplete representation fails validation.
  The active pool allows up to 24 MiB for one index, with 8 MiB reserved for
  retained responses across the run. A partial index never enters that cache.
- The MCP directory keeps its own server version, status and link when a referenced
  package advances first or falls behind. Only matching target versions can supply
  comparable evidence. Conflicting SHA-256 values for the same target invalidate
  the directory observation. A SHA-512 value cannot contradict a SHA-256 value.
- The public GitHub token is scoped to approved reads on `api.github.com`.
  Authenticated repository reads check public visibility and identity. The
  private count token is separate and never authorizes provider lookups.

## Read a refresh result

- `live` means the provider lookup succeeded for this selector. A publisher
  verification flag is a separate assertion. Deprecation can coexist with a live link.
- `fallback` means a temporary failure reused eligible evidence for the same binding,
  member and selector. The default window is strictly less than 36 hours from the
  last successful check. A shorter source deadline wins. Strict refresh rejects
  cached results. Offline previews containing cached rows retain the capture
  time so preview and locked replay validate the same age. Preview data
  remains ineligible for recovery. HTTP `max-age` alone cannot shorten the
  normalized evidence window. Discovered selectors inherit restrictions
  from both the inventory and the channel. The
  [recovery policy](decisions/D-009-failure-isolation.md) distinguishes
  GitHub's authenticated responses and the NuGet service index from the
  public facts derived from them.
- `missing`, `unavailable`, `withdrawn` and `invalid` carry no current link.
  Check the selected version and target for a miss, service availability for an
  outage, and the identity and evidence for a mismatch. A confirmed withdrawal
  cannot use an old link as fallback.
- `planned` is an authored placeholder. Disabled sections disappear entirely.
  See [family counts and layouts](families.md#counts-and-channels) for how rows
  affect a section.

## Run a public check

From a source checkout, run one or more direct providers by their exact keys.
The command makes public network requests and prints normalized observations.

```sh
cargo run --locked -p sourcefield-collector --example public_channels -- ghcr docker-hub
```

Omit everything after `public_channels` to run the 16 built-in direct examples.
The probe compares state and section README output after a JSON snapshot round trip.
It does not publish artifacts or exercise browser rendering. For approved, self-contained
profile bindings use `-- --profile PATH` after the example name. This command uses
the specified profile's distributions directly. It does not compose organization
imports. Marketplace and WinGet require separately supplied reports. A successful
direct-provider run leaves those two live checks outstanding.
