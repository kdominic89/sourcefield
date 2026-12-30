# Configuration and content lifecycle

`config/profile.toml` is consumer-owned TOML. Use `schema_version = 2` for a profile or
organization manifest that declares distributions. Version 1 remains readable for files
without distributions. The Rust `Config` and `OrganizationManifest` types document every
supported field. Unknown fields, unsupported versions,
duplicate identities, invalid references and stale explicit layout overrides are errors.
`examples/organization.toml` is synthetic canonical organization content.
Projects can select a built-in or consumer-owned `icon` independently of their existing `visual`.
See [the icon catalog](icons.md) for authoring, organization namespacing and validation limits.

A local organization import resolves its path relative to the profile configuration directory:

```toml
[[imports]]
id = "example-labs"
source = { kind = "local", path = "organization.toml" }
```

A remote import identifies one explicit public repository and authored ref:

```toml
[[imports]]
id = "example-labs"
source = { kind = "remote", repository = "example-labs/.github", ref = "main", path = "config/organization.toml" }
```

A refresh resolves the ref to one commit and fetches the manifest at that commit. The contents API's
file SHA is a blob identity, not the source commit. Captured provenance preserves repository, path,
requested ref, resolved commit and digest. Local inputs remain explicitly local; they cannot claim
remote provenance. Import order defines organization presentation order.

Stable graph identities qualify projects as `project:example-labs/database`. Manual geometry uses
these complete identities:

```toml
[layout.overrides]
"project:example-labs/database" = [420.0, 500.0]
```

Existing recorded assignments remain stable when projects are added. New projects receive free
positions in deterministic order. Additional areas and package-group rows expand the canvas.
Capacity errors require correcting content/layout; they do not authorize invisible clipping.

Add a project once in the canonical manifest. Rename its label while retaining its stable ID.
Removing a project also requires removing obsolete authored layout overrides. Generated assignments
for removed content are retired. README project/package sections, SVG and browser views derive from
the same resolved facts. Surrounding authored README prose stays outside managed markers.
The managed Projects table retains each approved label, summary and `display_stack`; public projects
link to their repositories and private abstractions remain unlinked. Rows follow authored domain
order and project order within each domain, including canonical manifest order. Graph normalization
and deterministic slot allocation do not reorder this presentation.

Maintainer attribution is optional. When supplied in a profile, domain, canonical manifest or state,
it requires a valid public account/link and a nonempty role after trimming whitespace. The generator
preserves the approved role text rather than inventing a missing description.

Package versions are observed data. Approved owner/family discovery can include newly published
packages automatically. Repository discovery does not automatically approve a new prominent project,
its description or access to private implementation details.

## Add a distribution section

For a first preview, use a copy of the [sample profile](../config/profile.toml). Change its
first line to `schema_version = 2`, then append this section. The sample already has a
`personal` domain. Replace the illustrative names with public packages you intend to list.

```toml
[[distributions]]
id = "toolkit-js"
domain = "personal"
family = "toolkit"
label = "JavaScript toolkit"
provider = "npm"
source = "public"
layout = "grouped"
enabled = true
members = [
  { name = "@example-kit/core", group = "Libraries", selectors = ["latest", "next"] },
  { name = "@example-kit/cli", group = "Tools" },
  { name = "@example-kit/inspect", group = "Tools", planned = true }
]
```

The first package has two independent tag lookups. The CLI uses the default `latest`
tag. The last member reserves a place without making a request. Without eligible
observations, an offline preview can show the names and plans but cannot establish a
publication. See [provider examples](providers.md) for all 18 identifiers and the
live qualification command.

### Choose the owner and identity

- Give each section a unique `id`, a stable `family` key, a nonempty `label` and one
  `provider`. Inline sections must name an existing `domain`. Set `project` only to an
  existing public project ID in that domain. A shared family name alone does not establish
  a repository relationship.
- In an organization manifest, omit `domain` or use the manifest's own ID. Keep `id`,
  `family` and `project` local. Composition qualifies all three and sets the resolved
  configuration version to 2. Package names and selectors keep their provider spelling.
  See [one project with two sections](families.md#one-project-with-two-sections).
- The only supported `source` is `"public"`, also the default. Choose a provider and
  native `name` instead of supplying a registry URL. A canonical name may occur once per
  provider across the composed distributions. Put multiple selectors on one member.
- NuGet, crates.io, GitHub Releases and Marketplace compare canonical IDs in lowercase.
  PyPI also collapses runs of `.`, `-` and `_` to a single dash. Use the native spelling
  for other providers. For npm, an allowed name or scope cannot overlap a different
  inventory's claim or an explicit member in another section.
- A member accepts optional `label`, `summary`, `group`, `selectors`, `target`, `planned` and
  `report`. The label is display text. The summary is one line that explains the package in
  its details, at most 214 bytes long. A group controls presentation. A single target
  constrains the member's lookups. Provider-specific syntax and identity rules apply.
  Configure an explicit tag or digest for each image, including a literal `latest` tag.
- Every section needs members or an authorized npm `manifest`. Marketplace and
  WinGet require a `report` for every non-planned member, even while disabled.
  Other providers and planned members cannot carry reports. See
  [publication evidence](evidence.md) before enabling discovery or a report producer.
- `enabled` defaults to true. A disabled section still needs valid configuration.
  It contributes no requests or displayed rows. Changing the binding, including its
  layout or labels, changes the policy fingerprint and can make old observations ineligible.

### Limits and updates

Configuration accepts up to 512 sections, 32 distinct selectors per member and 4,096
selector slots across sections. Omitted selectors consume one slot. Discovery counts toward
the same collection budget. Each npm inventory can list up to 512 members.
Names are ASCII and at most 214 bytes. Targets are limited to 128 bytes.
Selectors allow up to 128 bytes, except Homebrew selectors, which allow 256 bytes.
Selectors and targets cannot contain empty, `.` or `..` path components.
Provider grammars can be narrower. Unknown fields and duplicate identities are errors.

The [offline walkthrough](../README.md) shows how to generate and validate a disposable
preview. For real data, run an authorized live refresh and inspect each source status.
Each row carries the counters its provider reports, such as npm downloads in the last week or
NuGet downloads in total. A counter always keeps its period. Values with different periods or
from different providers are never added.
Keep the matched generator, configuration, captured inputs and output together. A capture
with observations needs snapshot schema 2. A state with distribution sections needs
state schema 4. Older readers cannot be assumed to accept these fields. Restore a complete
compatible generation for rollback.

## Technology roles and purposes

A project lists technologies in `implemented_with`, `integrates` and `targets`. Add a connection
to explain what a technology does there, to give it a second role or to limit it to one package.

```toml
[[projects.connections]]
technology = "rust"
role = "implemented-with"
purpose = "Query engine"

[[projects.connections]]
technology = "postgresql"
role = "targets"
purpose = "Supported server"
package = "Example.Database.PostgreSQL"
```

Place these tables below their `[[projects]]` entry. An organization manifest uses the same form
with its local technology IDs. Every technology must be declared.

| Role | Meaning | Shown as |
| --- | --- | --- |
| `implemented-with` | Used to write or build the project | Built with |
| `integrates` | A tool, service or library the project works with | Integrates |
| `targets` | A platform, database, format or language the project supports | Supports |

- A connection without a package adds its purpose to the plain reference of the same role. If
  there is none, it adds a relationship that the interactive page can show. The README drawing
  keeps its existing routes.
- A `package` must match the NuGet group with the project's own ID, by name or discovery prefix.
  Its relationship appears once the package is part of the inventory. Snapshots without the
  package leave it out, so history never claims support early.
- A purpose is one line of at most 80 bytes. It may be omitted. Each combination of technology,
  role and package may occur once per project. The details of a project, package or group list
  every relationship with its role, with or without a purpose.

Name up to four leading projects in display order. The value is a complete graph ID, including the
organization for an import. The page lists them first. This choice belongs to the profile, so an
organization manifest cannot make it.

```toml
[presentation]
featured = ["project:example-labs/database", "project:editor-theme"]
```

Profiles that omit these fields keep their output and history identity. Generators before 0.3.0
reject them. Upgrade every importer before adding a connection to a shared manifest.

## Sections of the interactive page

The page shows a section as soon as the published data has content for it. An empty section is
hidden together with its link in the navigation. There is no switch for single sections.

| Section | Needs |
| --- | --- |
| Projects | At least one project |
| Packages | A NuGet group or a distribution section |
| Activity | Contributions of a personal profile, or a [daily history](#profile-history) with changes |
| Setup | Stack, hardware, platforms, interests or learning of a personal profile |

- Leading projects come first. Up to three of them get large cards once the profile has at least
  ten projects. Every card opens the details of its project, and the address in the browser then
  leads back to the same entry.
- Packages shows the install command of the selected library and version. Open VSX and the MCP
  Registry have no common command, so the page says where the steps are listed.
- A distribution section without a `project` is a library of its own. It appears in the field and
  under Packages, but gets no project card.
- NuGet is the only source with lifetime downloads for the curve. Other counters keep their period
  in the package details and are never added up.

A machine in the hardware list may name a symbol. Use `chip`, `laptop` or `server`. The page draws
a chip without it, and the README artwork does not use it.

```toml
[[presentation.hardware]]
label = "Example Host"
detail = "For self-hosting"
icon = "server"
```

## Input consistency

A profile must produce at least one node. List each GitHub organization once, ignoring case.
Each technology affinity and each technology within a publication must also be unique in its
list. In the legacy NuGet `[[publications]]` model, package IDs are global. An explicit
package ID must not fall under a different group's
discovery prefix, even for a different owner. A package group without a matching project links to its owning domain.
Package version labels use registry observations, independently of descriptive text.

## Orbital layout

A domain selects a complete [layered icon](icons.md#complete-orbital-artwork) with
`icon = "beacon"`. In an organization manifest this is a top-level field. The importer
qualifies the key and retains control of placement. A project can use a full motif or an
inset. Domains need the full motif to replace their default rings.

For the sample profile, add the following tables and select the beacon on the personal domain.
The controls are absolute canvas coordinates in the same units as anchors. Merge these keys
into existing tables if present.

```toml
[layout.radii]
"domain:personal" = 72.0

[presentation.curves]
"project:agent-tools" = [[400, 390], [370, 360]]
"domain:sample-labs" = [[650, 522], [740, 498], [850, 500], [1000, 519]]
```

- A custom hub radius must be in `1..=200` and the disk must fit the canvas. Allow space
  below the orbit for its name and caption. Satellite count is part of the drawing and
  independent of changing repository counts. In combined orbital profiles the group headings
  sit in the header divider above their hubs. When horizontal space runs out, the hub captions
  identify the groups on their own.
- A project key connects its visible domain to that project. Use the complete scoped key
  after import. A domain key connects the preceding visible hub in left-to-right order.
- Two control points define a cubic. A bridge can also specify a second handle, a smooth
  join and the final handle after its first handle. Sourcefield reflects the second handle
  at the join and checks the reflected point against the canvas.
- The first and last handles set radial directions. Endpoints land on the two disk boundaries.
  Reject intersecting disks, handles inside their endpoint disks, paths that enter those
  disks and references to hidden or missing targets. Other connections use automatic routing.

See [NuGet families](families.md) for compact and detailed layouts, icons, release detection
and presentation of planned entries. The default `legacy` layout retains fixed coordinates.
For a visible public family, set `release_policy = true` inside `[publications.family_info]`
to collect [release lines](families.md#release-lines). Omission keeps the single-version view.
The shared organization manifest owns this setting. The importer chooses the layout.

## Repository captions

Each ownership domain can opt into a compact caption below its name. The profile owns the setting
for its inline domains; a canonical organization manifest owns the setting shared by every importer.
The values are plain text, not an HTML, Markdown or interpolation template.

For an inline personal account domain, add the field to its existing `[[domains]]` entry:

```toml
repository_caption = { source = "owner-repositories", public_label = "public", private_label = "private", suffix = "repos", unavailable = "repos unavailable" }
```

For an organization, add the setting once at the top level of its canonical `organization.toml`,
before its child tables:

```toml
repository_caption = { source = "selected-projects", public_label = "public", private_label = "private", suffix = "repos", unavailable = "repos unavailable" }
```

Both personal and organization profiles use that imported organization setting. A consumer must not
copy the organization domain or maintain a second caption definition. Inline organizations support
the same field; extraction moves it into the canonical manifest and preserves other domains' settings.

| Source | Counted inventory |
| --- | --- |
| `selected-projects` | Authored projects in this exact domain with `show_in_readme = true`, grouped by `public` or `private-abstract` visibility. |
| `owner-repositories` | Available GitHub observations for the domain's configured owner, independent of the selected project circles. |

`selected-projects` keeps both counts known, including zero, and excludes discovery satellites.
For example, three public project circles and one approved private abstraction produce
`3 public / 1 private repos` in both profile variants. Hidden projects do not affect that count;
private abstractions remain unlinked. This count describes approved profile content, not access to
private organization repositories.

For personal owner totals, configure `collection.github_user` to match the account-domain owner.
The public count comes from that account observation. Its private count includes only owned private
repositories visible to the supplied token and already authorized by the existing explicit opt-in.
Credentials alone do not authorize publication. Personal private aggregates never describe an
organization or an unrelated account domain.

An organization's `owner-repositories` source uses its own available public account observation,
matched by owner; it does not substitute the aggregate across all organizations. Its private owner
count remains unavailable. Other account domains without matching configured observations remain
unavailable too. Missing values are omitted rather than replaced with zero: `12 public repos`
means that only the public count is known, while a known zero remains `0`. If both counts are
unavailable, the configured `unavailable` text is used.

Omitted caption properties use `source = "selected-projects"`, `public_label = "public"`,
`private_label = "private"`, `suffix = "repos"` and `unavailable = "repos unavailable"`.
Public/private labels must be nonempty, trimmed single-line text of at most 24 characters each.
The suffix has the same limit and may be empty to omit the trailing noun. Unavailable text must be
nonempty and at most 64 characters. Controls, line breaks, invalid XML text and unknown fields or
sources are rejected. Valid special text characters are escaped once when rendered.

An omitted `repository_caption` field preserves legacy captions, state serialization, semantic hashes
and SVG output. A supplied setting is authored semantic input, so adding or editing it changes the
state identity even when its resulting text is unchanged. Core resolves it once into optional
`Node.repository_caption`; this materialized single-line field is limited to 128 characters and is
valid only on domain nodes. Native SVG text and its accessible label consume that same string, so
the displayed and spoken counts agree. Hubs link to GitHub and do not open the project detail panel.
The stored `Node.summary` remains unchanged and supplies the legacy accessible-label fallback when no
caption is present. Visible legacy captions still count shown projects. Project descriptions, inventory,
geometry, discovery behavior and private authorization retain their existing roles.

Repository captions were introduced in `v0.1.2`; `v0.1.1` rejects these authored fields. Consumers
on older generators must upgrade to a supporting release's matched CLI/runtime and pinned workflow.
Upgrade every importer before publishing the new field in a shared canonical manifest: an old consumer tracking
`main` would otherwise reject the updated content. Supporting generators still accept manifests that
omit the field. After that initial adoption, label changes or switching the supported source are
configuration-only edits: rerun normal generation without a new generator release or pin change.
A live refresh fetches remote canonical content at the import's authored ref; an offline preview uses
its existing capture. An intentionally fixed commit stays fixed until its ref is updated. Authored
profile edits invalidate the previous generation record. Canonical edits become new captured inputs
only through normal generation; locked replay retains its captured version.

States and history archives containing `Node.repository_caption` cannot be read by `v0.1.1`, whose
state parser rejects unknown fields. Roll back by restoring a complete compatible profile revision,
including authored configuration, captured imports, current output, history and matched generator
pins. The older generator reads existing history before publishing and cannot convert newer archives
in place, even with `--no-history`. If a remote canonical import tracks `main`, pin it to a compatible
manifest revision before the next live refresh. Changing only the generator pin is insufficient.

## Shared technologies across ownership domains

Organization manifests retain every declared technology, including technologies connected only by an
organization affinity and references inside approved project components. A canonical technology's
`affinities` may contain its manifest's organization ID or be empty. References to another consumer's
domain are rejected; consumer-specific ownership relationships belong in the profile configuration.
A local technology may declare an affinity to an inline domain or an explicitly selected import ID.
Authored validation defers the selected imported domain until composition, which requires its actual
canonical manifest. Unselected domains are rejected. Local project and publication ownership still
requires an inline domain; this affinity rule does not authorize adding facts to canonical imports.

A consumer can explicitly bind an imported technology to an existing local technology:

```toml
[shared_technologies]
"example-labs/rust" = "rust"
```

The key is the canonical `organization-id/local-technology-id`; the value is an existing consumer
technology ID. Both definitions must agree on `label` and `category`. Composition keeps one local
technology node, preserves its consumer affinities and presentation flag, restores any declared
canonical organization affinity, and retains either definition's `cross_domain` capability. Project,
component and package-group references all resolve to that shared node. Identical names alone never
merge technologies automatically.

Bindings with missing consumer targets, absent selected canonical sources or conflicting definitions
are errors. Updating or removing canonical technology IDs therefore requires updating their bindings.
The extraction command emits bindings for retained shared or consumer-referenced technologies and
preserves approved project coordinates, radii and weights in consumer-owned layout configuration.

### Profile history

`collection.history_limit` is the maximum number of full snapshots and must be in `1..=1024`.
Retention, the archive writer and every reader share that bound. By default the newest snapshots
stay and rollover removes the oldest one. Generators before 0.3.0 reject more than 256 entries.

Set `history_daily_days` to keep a longer history with fewer files:

```toml
[collection]
history_limit = 1024
history_daily_days = 90
```

The history then has three parts:

| Part | Content | Kept |
|---|---|---|
| Daily numbers | counters of every package, by provider and period | without limit |
| Changes | added and removed projects and packages, new versions | without limit |
| Full snapshots | the complete profile | daily for `history_daily_days`, before that one per week |

Snapshots from days on which a project or package appeared or disappeared always stay. When
`history_limit` is reached, the oldest weeks are reduced to one snapshot per month, and only as
many as necessary. If that is not enough, the generator prints a warning and removes nothing. The
profile, daily numbers and changes keep updating, but new full snapshots wait until the settings
leave enough room. `history_daily_days` must be at least 1 and below `history_limit`.

Daily numbers and changes are stored in `history/timeline.json`, which `history/index.json` names.
The first live run with the setting reads the days that the retained snapshots still cover. Days
are UTC days and the last state of a day counts. An identical refresh keeps its earlier date, so
a day without any change has no entry. If a source reports the same totals for several days and
then jumps, `since` records the period that the increase covers.

A version change on the channel `latest` can appear again on its release line. Count packages
instead of entries. `baseline` marks a version that was seen for the first time without proof of
a new release, for example when release lines are enabled.

Removing the setting keeps the recorded file but adds no further days. See
[Import earlier history](operations.md#import-earlier-history) for states from Git.

Authored links in legacy NuGet publications use `https://www.nuget.org/packages/{id}`
with an optional trailing slash.
The path ID must match the package ID case-insensitively. Credentials, extra path segments, query
strings, fragments and alternative hosts are rejected rather than copied into managed Markdown.
