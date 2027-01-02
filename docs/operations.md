# Generation, migration and recovery

## Rolling out layered icons and package families

Upgrade each importer to a matching generator and runtime before publishing a shared manifest
with new fields. Pin the previous manifest revision while staging the upgrade. A canonical
manifest is limited to 1 MiB, with up to 32 selected imports and 8 MiB across their raw inputs,
including icon files. One organization can use up to 256 icon files.
Use a clean checkout so ignored runtime files from a previous installation cannot conflict with
generated ownership. Check local previews in both layouts with `--offline`, then repeat with
`--offline --locked` and compare the resulting assets. Use `--strict-live` to refresh remote
imports and confirm newly released packages.

Enable [release lines](families.md#release-lines) in the shared manifest only after both
consumers can read the field. Refresh each consumer once to populate the new evidence.
A locked replay keeps its previously recorded inputs. Old captures cannot supply the new
policy, so preview the change with a fresh capture or explicit offline fixture.

If a refresh reports `github:release-policy:owner/repository=Missing`, check public visibility,
the exact repository name, access to the default branch's policy and each active branch's
root build properties. Check the [literal format](families.md#release-lines) and GitHub API
quota for the credential in use. The workflow supplies `GITHUB_TOKEN` with read access.
A failed authenticated check never retries anonymously or with `PROFILE_TOKEN`. A strict
refresh stops before publication.

A permissive refresh can use a dated policy to recover active majors and framework targets
before processing NuGet search results. The policy stays marked as fallback. A successful
registry response supplies the latest stable version per package and active major, falling
back to the highest listed prerelease on that major. Cached versions can fill a failed package
observation only when its owner, active major and targets still match. Without a usable
policy the ordinary package view remains available with a missing source status.

After upgrading from 0.2.0, run a live refresh to collect prereleases. Offline generation uses
the captured line evidence. A package head alone cannot reconstruct the registry history.
Version 0.2.0 rejects prerelease entries in line maps, including those in history archives.

Keep the previous consumer revision, pins, captures and history together. Older readers reject
unknown fields in configurations and stored states. A rollback must restore a compatible set
including the shared manifest revision. Never edit generated archives to bypass validation.

A syntax error in a local organization manifest identifies the import and, when available, the
line and column. Remote and replayed inputs keep a generic error. Diagnostics omit manifest text.

For imported projects, check the project ID in the placement error. A radius must be finite and
between 1 and 200 inclusive. If a label cannot fit even in the middle column, shorten its surface
label or prefix. If the grid has no free slot, check the occupied positions and radii instead.

## Upgrade to distribution sections

1. Save a complete consumer revision including its lock, workflow, manifests, configuration,
   assets, history and browser runtime. Pin any moving import to a compatible source for rollback.
2. Upgrade the generator and runtime together. Upgrade readers before a shared manifest starts
   emitting schema 2. Profiles on 0.2.0 can upgrade directly or via 0.2.1 using compatible inputs.
   Refresh online for missing prerelease evidence. Existing schema 1 configuration remains valid.
3. Add [sections](providers.md) with schema 2. A capture with distribution observations uses
   snapshot 2. A projected state with sections uses schema 4. The history keeps
   the schema of every recorded state. Verify the current view,
   navigate both kinds of state and run validation and locked replay before publishing.
4. On rollback restore the complete previous revision and its import bindings. A 0.2.x generator
   cannot replay a schema 2 distribution configuration or open a history with both kinds.

Permissive online recovery requires a matching observation younger than 36 hours at the time
of refresh. HTTP `max-age` governs response freshness. A shorter provider deadline or an
explicit restriction on reuse still applies to normalized observations. See the
[GitHub and NuGet exceptions](decisions/D-009-failure-isolation.md) for restrictions that
apply only to the HTTP representation. A failed retry cannot
renew their age. A GitHub 403 requires a zero remaining quota or a valid retry signal to
qualify as throttling. In mixed profiles, public account recovery preserves the original
source date and never restores a private count from an individual account record. Denial,
withdrawal, conflicting authority and invalid evidence cannot revive an earlier verified link.
A missing source timestamp is insufficient when the retained partial capture contains a
previous fallback. Historical replay validates dates relative to the recorded capture.

## Explicit destinations

`sourcefield generate --root PATH` resolves consumer input/output paths below that root. Select asset
and site paths with `--assets` and `--docs`; repeat `--readme` for each intended managed README.
No wrapper infers README writes. Keep previews in a separate consumer copy when published outputs
must remain unchanged. Existing generated files require explicit one-time adoption during migration;
normal generation does not seize ownership of arbitrary files.

The selected workspace root must exist and be a directory. Relative roots resolve from the current
working directory. Custom symlinks in the root or any ancestor are rejected before transaction creation;
the error identifies the rejected component. On macOS only root-owned `/tmp` -> `/private/tmp` and
`/var` -> `/private/var` system aliases are accepted, with their exact targets checked. This exception
does not permit custom descendants. Select a direct physical directory path rather than a custom alias.

Use `--strict-live` for scheduled refresh. Use `--offline` for a deliberate cached preview and
`--offline --locked` to reproduce captured resolved configuration and observations. An empty offline
machine needs the matching CLI/runtime and captured inputs provisioned first. Missing inputs fail
with a diagnostic; they are not fabricated. The generation transaction validates the complete
candidate before promotion. `sourcefield validate --root PATH` provides an additional artifact check.

Standalone validation checks the current authored configuration against the complete generation record,
including generator identity and every captured input digest. It then recomposes the authored imports
from captured manifests and layout without network access, compares that result with the recorded
resolved configuration, and reconstructs state and SVG bytes. Missing or malformed provenance and
stale authored facts fail closed. Diagnostics distinguish unsupported record schemas, a changed
generator build, changed authored input and damaged captured bytes. After a generator upgrade,
regenerate with the matching CLI/runtime before validating or replaying that generation.

A generation record binds the resolved configuration, retained source snapshot, effective render
snapshot, import capture, layout and current state. Envelope 3 is required when the resolved
configuration or effective snapshot uses schema 2. Otherwise the generator writes envelope 2.
The six input roles do not change. A different generator identity requires regeneration with
the matching CLI and runtime. Direct-authored assets created before capture support remain valid
only when they contain no imports, resolved configuration, generation record or capture/layout metadata.

Offline previews, locked replay and `--no-history` keep `docs/history/history.jsonl` byte for byte. A
live update adds the new state. Before publishing, the generator reads the finished file back, checks
every state and compares the newest one. If a step fails, the previous file stays as it was.

Any run converts the separate files of version 0.3.0. It compares every restored state with its
archive before the archives are removed. Files outside Sourcefield ownership stay.

If the recorded history is missing or damaged, generation stops before publishing any changes.
Restore the file from the last good commit and use the original `--docs` path. Do not remove
ownership entries to force a refresh. Recovery copies each backup into transaction storage before
replacing the destination, so an interrupted copy can be retried without exposing partial backup
bytes.

### Import earlier history

A profile can add the days that its repository published before they were recorded:

1. Clone the repository completely, not as a shallow clone. No generation is necessary. An offline
   preview would replace the published live state.
2. Run `sourcefield import-history --config config/profile.toml --docs docs`.
3. Review and commit the history.

The command reads every committed `profile-state.json` with local Git and never changes Git itself.
It takes the last live state of each missing day and ignores samples and previews. States in the
unversioned format from before 0.1.0 are converted. Their project IDs gain the organization prefix used today, and
an ambiguous match stops the import. Built-in icons are added. An authored icon is left out because
its drawing is not part of the older state. Running the import again adds nothing.

An imported state keeps its original semantic hash as its identity, although converted names
differ from the committed file.

### Remove data from the history

The history is permanent. It contains the names of all projects, including approved private ones.
Removing a project from the configuration records its removal but keeps the earlier states. To
withdraw them, start a new history:

1. Empty `docs/history/history.jsonl`, but keep the file.
2. Run a live generation without the project and with `--adopt-existing`.

This removes all earlier states and daily numbers. Git history still contains the previous file, and a
later import would add earlier states again.

History admission validates maintainer roles as well as current state. A supplied empty or whitespace-only
role in a state produced by an older generator now rejects generation. Inspect historical data before
upgrading; omitted optional maintainer attribution remains valid. Supplied attribution requires a
nonblank role. Sourcefield does not silently rewrite or discard invalid states. Validate all
recorded states with the intended generator before upgrading and preserve the original history
for recovery.

Identical successful live refreshes keep the published capture and selector timestamps. A new
poll alone creates no commit. Changed values, signed producer times, restrictions, source status,
warnings or mode can create a new capture.

After an unchanged live refresh the CLI can save a local receipt with the capture digest and
successful check times. It stores no response bodies or credentials. The file lives under
`sourcefield` in the user cache directory (`LOCALAPPDATA` on Windows, otherwise an absolute
`XDG_CACHE_HOME`, defaulting to `~/Library/Caches` on macOS and `~/.cache` elsewhere).
Only permissive online recovery reads a matching receipt. Signed reports and restricted
selectors keep their own deadlines. A fresh runner without this cache uses the dates in the
capture. Do not commit receipts or share the cache across trust boundaries.

Ignored generated runtime files may be absent after a fresh checkout. Generation recreates missing
owned output while still refusing to overwrite changed owned bytes or arbitrary unowned files.
The tracked ownership inventory remains complete even though binary/glue output is not committed.

Offline generation and locked replay preserve an existing `assets/source-snapshot.json` exactly,
including whitespace, retrieval date, source status and previously approved observations. Their
effective rendering input is captured separately in `assets/render-snapshot.json`; Preview dates
remain empty and current private-count policy applies to that input. Locked replay uses the recorded
effective input rather than reapplying today's credential selection. Initial direct offline authoring
without a retained capture stores only its policy-filtered seed as the first source snapshot.

Live account responses must match the requested login, ignoring case. Strict refresh also checks
for a downgrade after scoping the collected data to the selected account.
When a capture names a different GitHub user, the rendered snapshot drops that account's
statistics, contributions and private aggregate. Refresh online after changing accounts.
Previous captures and Git history can still contain previously approved data.

A first online refresh does not require a seed or an existing observation capture. Absence allows
fresh collection; malformed files, unsupported snapshot schemas and filesystem errors remain fatal.
Without usable dated prior observations, failed collection cannot succeed through fallback.
Strict failure leaves output intact.

Default online generation preserves a partial collection as `Partial`, including explicit failed
sources. If the entire collection fails, permissive generation may use only a usable, dated capture;
an offline preview fixture is not a valid fallback. Missing or unusable captures fail. Scheduled
`--strict-live` generation rejects partial results, fallback results and warnings before publication.

A repeated total failure reuses the same dated fallback and adds its diagnostic only once; it does
not grow the warning list or change owned artifacts when the inputs are otherwise identical. Package
cache restoration uses the same dated, non-preview admission rule. A preview seed or an explicitly
missing/preview package observation cannot become fallback evidence during a partial collection.

Strict rejection names approved incomplete sources and recognized warning causes. For example,
reaching `repository_limit` with a full final page does not prove that repository discovery exhausted
the account, even when the actual count equals the limit. Other diagnostic text and unapproved source
identifiers are withheld to avoid printing private data or upstream payloads. Source statuses must
also be live; a contradictory `Live` snapshot containing a missing source is rejected.

Collection status is scoped to the selected account and publication groups. Repository checks carry
`github:repositories:{owner}` identities; an existing legacy aggregate repository status is retained
conservatively only when repository collection is requested for selected owners. NuGet service-index
status is retained only for selected NuGet groups, and failed authored package checks remain visible
even when no package payload was returned. Scoping never promotes `Partial` to `Live`. If filtering
removes all detailed failure reasons, a fixed `collection:partial` status preserves that uncertainty.
Organization output removes raw warning text and unselected source details to avoid disclosure.

Remote organization imports fail closed independently of observation collection. Online generation
must resolve and load every required remote import successfully, even without `--strict-live`.
A dated GitHub/NuGet observation fallback does not authorize stale imported configuration or silently
remove a failed organization. The error identifies the failed import. `--offline` uses available captured
remote imports, including their icons, without network access; absent required captures fail. `--offline --locked` additionally
checks the recorded authored inputs, capture digests and generator identity before replay. Neither mode
fabricates missing import content or treats a remote failure as permission to replace configuration.

The first online run with a remote import downloads each icon file with one request. Later runs
download only changed icons. Without a token GitHub allows few requests per hour, so set one for
the first run of an organization with many icons.

## HTTPS trust on Linux

Online collection and organization imports use the platform certificate store. Minimal Linux
containers need a system CA bundle, usually provided by their distribution's `ca-certificates`
package. Missing or incorrect trust material can cause HTTPS collection/import failures; install
and maintain the OS trust bundle rather than disabling certificate verification. macOS and Windows
use their platform trust stores. Offline generation does not require a certificate store.

## Convert earlier configuration files

Generation reads only `schema_version = 3`. Convert a file with version 1 or 2 once:

```sh
sourcefield config upgrade --config config/profile.toml
```

The command converts the profile and the local organization files that it imports, and writes their
icons as SVG files into the `icons` directory beside them. An organization file can also be converted
on its own. All files change together or not at all, and a second run changes nothing.

If a profile imports an organization from another repository, convert that repository first. The
command reads the organization from the last capture and never uses the network. `--assets` names the
directory with the capture.

Before writing, the command reads its own result and compares it with the original. Content that the
current format cannot express stops it with the path of the entry. Comments are not carried over.
Notes name the intended differences: a technology that several owners use becomes one entry, and the
page and the README table share one order. Icons that packages derive from their project get new
names but keep their drawing.

Run a live refresh afterwards. Saved output belongs to the earlier format and cannot be replayed.

## One-time migration

Use `sourcefield migrate --source OLD --destination NEW --variant personal` or `organization`.
The destination is a new migration directory containing `output/` and recovery material. The source
remains unchanged. Inventory current state,
source snapshots, history indexes and archives first. Review the report and per-file digests against
semantic facts, timestamps, identities, maintainer information and reference coverage. Already
converted inputs must remain identifiable; unknown formats are errors, not guessed conversions.

Keep the original data and matching runtime, including uncommitted files. Before promoting a migrated
consumer, verify current and historical browser views, generation after migration, retention and a
complete rollback. The current CLI and browser read state schemas 3 and 4. Use the migration tool
for earlier formats. Do not substitute today's metrics for absent historical facts.

For the existing README format, migration wraps the exact legacy Projects table in managed
project markers while preserving its original text. Duplicate headings, partial markers and
intervening prose fail with a diagnostic. Already marked sections remain unchanged. Normal
generation requires one complete pair per section. The two ranges may appear in either order,
but must be disjoint. A nested or crossed pair stops generation before any README is replaced.

## Updating repository captions

Caption wording and count source belong in profile configuration or the owning canonical organization
manifest; see [repository captions](configuration.md#repository-captions) for the typed fields and
count semantics. Configure an imported organization once in its manifest so both profile variants
receive the same definition. A selected-project caption counts approved visible project entries;
an owner caption uses available owner observations and the existing private publication authorization.
Missing observations remain unknown, including every organization's private owner total.

Repository captions are supported starting with `v0.1.2`; `v0.1.1` cannot parse the fields. When
upgrading an older consumer, select a supporting release, adopt its matched CLI/runtime and workflow
pin, and regenerate.
Upgrade every importer before publishing new fields to a shared canonical manifest; an old consumer
tracking `main` rejects them. For the personal and organization pair, first upgrade the personal
consumer while the canonical manifest remains compatible. Then upgrade the organization consumer and
publish its caption setting; the personal consumer adopts it on its next normal refresh.

Subsequent caption edits use the same supported generator: update the owned configuration, then run
the normal refresh or offline preview. They need neither another generator release nor a new
consumer installation or pin.

For a rollback to `v0.1.1`, restore a complete compatible profile revision: authored configuration,
captured imports, generated output, history and matching CLI/runtime and workflow pins. The older
parser rejects `Node.repository_caption` in states and history too. Generation loads existing history
before publishing, even with `--no-history`, so it cannot rewrite a newer history in place. Repinning
only the CLI/runtime or removing only authored caption fields is insufficient. Before a live refresh,
replace any remote import tracking an incompatible `main` manifest with a compatible revision.

Normal generation resolves current local canonical content; a live refresh fetches the configured
remote ref, while an offline preview uses its captured remote content. A pinned canonical commit
requires an explicit ref change before its newer content can be selected. Authored profile edits
invalidate the previous generation record. Regenerate to adopt edited canonical content into a new
record; validation and locked replay consume the captured definition without consulting newer source
manifests. Offline preview cannot authorize new private observations. Preserve the current capture
and history through the existing transaction and generation rules.

## Organization extraction

Use `sourcefield extract-organization --config PATH --organization ID --destination NEWDIR`
to extract one organization into canonical content. Add `--assets PATH` when its existing capture
and layout are outside the default `assets` directory; this path is relative to `--root`, as for
`generate`. The destination must be new. Extraction reads local manifests and existing remote captures
offline, validates the complete composition, and emits `profile.toml` and `organization.toml` with an
`icons` directory while retaining consumer-owned positions, radii and weights.

Only the selected organization becomes the new local `organization.toml` import. Other imports
retain their order, source declarations and shared technology bindings. Retained relative local
paths are rebased to the original live files from the new profile directory; those files are not
copied or frozen. Subsequent canonical changes remain visible to normal generation. Remote
repository/ref declarations and their captured commit, repository identity, digest and manifest bytes
are preserved. Extracting an already imported organization retains its complete canonical manifest,
including local IDs and definitions that no project currently uses. Inline extraction copies its
optional repository-caption source and labels into that manifest; unrelated inline domains retain
their own settings. There is no consumer-side copy of the extracted organization's caption policy.

The export also includes `<assets>/import-capture.json` and `<assets>/layout.json` as owned generated
inputs. Use the same `--assets` value for subsequent generation in `NEWDIR`. These files preserve
offline remote resolution and stable placement, but do not create a locked replay record for the new
profile. Supply a suitable observation snapshot for an offline generation, then retain that
successful generation's record for future `--offline --locked` runs. The authored TOML files remain
outside generated-file ownership.

Invalid manifests, missing or inconsistent remote captures, and invalid asset destinations fail
before creating the export directory. Review the extracted facts and privacy boundary before
adopting them in the owning organization repository.

## Publication and interruption

Generation does not commit, push or deploy. A caller receives a validated candidate; its publication
job checks the source revision, serializes writes and publishes only after validation. Pages must
use that same candidate. Concurrency cancellation is disabled during publication.

If a local transaction is interrupted, preserve its journal and recovery material. Confirm no
writer remains, read the exact `.sourcefield-lock` token, then run
`sourcefield recover --root PATH --abandoned-lock-token TOKEN`. A changed token is rejected.
Without a lock, run `sourcefield recover --root PATH`. Do not
manually mix candidate files with live output. Recovery restores the matching complete file set.

README commits and Pages deployments are separate. A deployment failure after a successful push is
a partial publication. Retry deployment while the published commit is still the default branch
tip. After a newer push, start a fresh update from that revision. Verify the served identity and
keep replay inputs under version control so artifact expiration is survivable.
