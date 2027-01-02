# Publication evidence

An explicit npm member can display an observed public version. Automatic npm additions and
plan promotion also require project attribution. Marketplace and WinGet use signed listing
checks. A signed listing confirms public availability without claiming who built an artifact.

## Public npm inventory

An ordinary member only needs a public registry ID and optional ordered dist-tags. The default
is `latest`. A missing tag has no substitute. To authorize automatic admission, add a `manifest`
to an npm distribution with a public project, here `ink`. The identifiers below are
synthetic. Use the actual public repository ID and signing workflow in production.

```toml
[[distributions]]
id = "ink-packages"
project = "ink"
family = "ink"
label = "Ink packages"
provider = "npm"

[distributions.manifest]
repository = "example/ink"
repository_id = 45
reference = "main"
path = "releases/publications.json"
workflow = ".github/workflows/release.yml"
allowed = ["@sample/*", "sample"]
```

The scope admits only its own leaves. The separately listed facade has its own proof.
The collector resolves the ref to one commit and follows regular Git tree entries. Use a
full 40-character commit for a fixed inventory. The file can follow the build commit.

```json
{
  "schema_version": 1,
  "project": "ink",
  "repository": "example/ink",
  "release": {
    "id": "v1.0.0",
    "status": "complete",
    "source_commit": "0123456789abcdef0123456789abcdef01234567"
  },
  "groups": [{"id": "base", "label": "Foundation"}],
  "members": [{
    "provider": "npm",
    "source": "npmjs",
    "name": "@sample/ink",
    "group": "base",
    "status": "published",
    "channels": [{"selector": "latest", "version": "1.0.0", "evidence": "ink-release"}]
  }],
  "successions": []
}
```

Supply every field shown. Use unique IDs, names and selectors. A partial release uses
`status = "partial"` and cannot establish completeness. A published or deprecated member
requires one to four channels. Pending, withdrawn and retired members use empty channels.
A succession has a `kind` of `rename`, `split` or `merge`, and `from` and `to` arrays of
objects containing provider, source and name. Declare the predecessor retired or withdrawn,
or reference its previously verified identity. Each new name needs independent proof.

Limits are 1 MiB per file, 8 MiB over 32 manifests, 64 groups, 512 members and 512
successions per file. Use printable ASCII group labels of 1 to 100 bytes and simple relative paths. An evidence key
is an opaque reference within the named channel. The collector builds the verification
endpoint from the registry name and exact version. It never follows a supplied proof,
tarball or installer URL.

## Preparing the npm verifier

The live discovery worker needs Node.js on PATH and a trusted installation of the release's
[locked verifier](../tools/publication-proof/package-lock.json). Use Node.js 22.22.2 or
later in 22.x, 24.15.0 or later in 24.x, or 26 or newer. In a trusted build step from
the Sourcefield source root, prepare a clean directory outside any project checkout.

```sh
export SOURCEFIELD_NPM_PROOF_ROOT="$(mktemp -d)"
cp tools/publication-proof/package*.json "$SOURCEFIELD_NPM_PROOF_ROOT/"
npm ci --prefix "$SOURCEFIELD_NPM_PROOF_ROOT" --ignore-scripts --no-audit --no-fund
```

Make this directory available read-only to the refresh worker. In CI, propagate the
absolute path into the refresh step. Cache npm downloads by the lock digest. A prewarmed
download cache supports `npm ci --offline`. Verify dependencies periodically with
`npm audit --prefix "$SOURCEFIELD_NPM_PROOF_ROOT" --ignore-scripts`. Never use the
profile's dependency directory. The collector checks the exact lock bytes and the
installed package versions. It relies on the operator to protect the executable and modules.
The verifier runs in a separate process with a private temporary TUF cache and a 30-second
deadline. Allow public npm and Sigstore TUF access for live discovery. Failure to acquire
current trust data blocks promotion. Locked replay uses the recorded decision offline.

The [npm attestation format](https://docs.npmjs.com/generating-provenance-statements/)
distinguishes publication from build evidence. For each new association, the verifier
requires the npm publish v0.1 statement signed by a registry key obtained through TUF
and GitHub Actions SLSA v1 provenance accepted by Sigstore. Both must identify the
exact npm package URL, version and SHA-512 digest. The signer workflow must match the
external binding. A reusable signer may have a different same-repository caller.
Certificate claims bind both workflows, the public repository, numeric repository ID,
ref and source commit. The artifact's actual commit is recorded separately from the
release's declared commit. A newly admitted build must match the declared source commit.
A different build is eligible only when that member, version, digest and build were
previously verified under unchanged authority. The collector rechecks both signatures
and records the `carried:v1` marker.
Other issuers and formats cannot promote a member. Consult the
[Sigstore security advisories](https://github.com/sigstore/sigstore-js/security/advisories)
before replacing the pinned verifier.

For an authorized live smoke test, export `PROBE_PACKAGE`, `PROBE_VERSION` (the expected
latest), `PROBE_COMMIT`, `PROBE_REPOSITORY`, `PROBE_REPOSITORY_ID` and `PROBE_WORKFLOW`.
Run the following command after preparing the verifier. It uses a synthetic inventory,
checks the real public package and rejects the same proof with a different repository ID.

```sh
cargo test -p sourcefield-collector --lib providers::trust::tests::public_npm_provenance -- --ignored --exact
```

## Authorized catalog producers

Before activation, the publisher must approve access and public redistribution. Review
[Marketplace usage restrictions](https://code.visualstudio.com/docs/supporting/faq),
[vsce show](https://github.com/microsoft/vscode-vsce/blob/main/src/show.ts) and
[WinGet show](https://learn.microsoft.com/en-us/windows/package-manager/winget/show).
The [producer template](../scripts/publication-report.yml) is inactive. It requires a
separate authorized public repository. Installing it enables public writes on dispatch.

1. Copy the template into `.github/workflows/publication-report.yml` and the
   [producer](../scripts/publication_report.py) into `scripts/` in that repository.
   Use protected code and a reviewed default branch. Configure a `public-listing`
   environment with deployment protection and restrict workflow dispatch. Provide a
   GitHub-hosted English Windows runner with Python 3.11 or newer and the reviewed
   Microsoft CLI available on PATH. The template assumes preinstalled tools.
2. Set repository variables `REPORT_PROVIDER` to `vscode-marketplace` or `winget`,
   `REPORT_SUBJECT` to the exact authorized identity and `REPORT_AUTHORIZED` to
   `true` after approval. Each template instance publishes one subject at
   `releases/report.json`. Use a separate public path and binding for each subject.
3. Attach a report binding to the corresponding explicit member. This example lists `sample.ink`.
   Use the actual repository identity of the publisher.

```toml
[[distributions]]
id = "ink-extension"
family = "ink"
label = "Editor extension"
provider = "vscode-marketplace"

[[distributions.members]]
name = "sample.ink"

[distributions.members.report]
repository = "example/ink-checks"
repository_id = 46
reference = "main"
path = "releases/report.json"
workflow = ".github/workflows/publication-report.yml"
```

4. Generate a unique alphanumeric run ID of 16 to 128 characters. Dispatch the producer
   with this `refresh_id` and wait for its check, attestation and publication to succeed.
   The collector needs the same ID in `SOURCEFIELD_REFRESH_ID` and an authenticated
   [GitHub CLI](https://cli.github.com/manual/gh_attestation_verify) 2.x starting at
   2.102.0 with public attestation read access through `GH_TOKEN` or `GITHUB_TOKEN`. Keep the producer write token separate.
   With an approved automation identity, an example orchestration is

```sh
set -eu
export SOURCEFIELD_REFRESH_ID="$(python3 -c 'import secrets; print(secrets.token_hex(16))')"
issuer=example/ink-checks
run="$(gh workflow run publication-report.yml --repo "$issuer" -f refresh_id="$SOURCEFIELD_REFRESH_ID")"
run_id="${run##*/}"
test "$run" = "https://github.com/$issuer/actions/runs/$run_id"
gh run watch "$run_id" --repo "$issuer" --exit-status
```

5. Run the dispatch step with a workflow credential that can watch check results.
   Stop on a missing run URL, failure or timeout. Use the same ID when refreshing
   multiple issuers. Switch to a separate read credential before collecting. Run
   `cargo run -p sourcefield-collector --example public_channels -- --profile PATH`
   on the authorized profile and inspect the report digest, revision, upstream
   timestamp, selected version and targets. Use strict live generation for promotion.
   Independently compare against the issuer's upstream listing. Repeat with an absent
   version and a new ID, a stale report rehosted at another path and a failed producer.

The Marketplace producer uses the public JSON listing and validates the publisher,
extension, public visibility and validation flags. An exact target restricts selection. The WinGet producer validates the
[community source](https://learn.microsoft.com/en-us/windows/package-manager/winget/source),
updates its index and parses the exact package's English versions table. A failed CLI,
ambiguous table or unknown format cannot issue fresh evidence. The collector reads the
[matched installer manifest](https://learn.microsoft.com/en-us/windows/package-manager/package/repository)
at an immutable revision. It accepts a literal installer sequence with per-installer
architecture and SHA-256. A manifest seen before the exact catalog version leaves the
selection missing with a `winget:manifest-only` diagnostic. It confers no published count.

A valid report binds the approved repository and workflow, producing commit, one refresh
ID, upstream time, provider, source, subject and listing. The collector checks the
attestation over the exact bytes. It rejects future times and never treats an age of
36 hours or more as live. A new URL cannot renew evidence. Keep only the original
observation time on fallback. A signed negative records `listing:absent` and the upstream timestamp. An omitted or
unreadable report supplies neither. No signed report can establish package build provenance.
Until the publisher has demonstrated both live and negative checks under its approved
policy, leave the corresponding binding disabled.
