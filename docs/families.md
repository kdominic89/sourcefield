# Publication families and distribution sections

Use `[[distributions]]` for provider-specific sections in schema 2. Use the existing
`[[publications]]` tables for NuGet families with discovery prefixes, family artwork
and framework release lines. Both models can appear in the same profile. An explicit
legacy NuGet package ID is already reserved. Repeating it in a distribution fails
validation, even with different capitalization.

## One project with two sections

Change the root version in [the example organization](../examples/organization.toml)
to `schema_version = 2` and append these tables. The example already declares the public
`database` project. The following registry names are illustrative.

```toml
[[distributions]]
id = "database-crates"
project = "database"
family = "database"
label = "Rust libraries"
provider = "crates-io"
layout = "compact"
members = [
  { name = "example-database", selectors = ["latest", "prerelease"] },
  { name = "example-database-driver", planned = true }
]

[[distributions]]
id = "database-releases"
project = "database"
family = "database"
label = "Published releases"
provider = "github-releases"
layout = "detailed"
members = [{ name = "example-labs/database", selectors = ["latest", "v1.0.0"] }]
```

Composition produces `example-labs/database-crates` and `example-labs/database-releases`.
Both refer to the same curated project, `example-labs/database`. No second project is
created for the release or its assets. A registry name, a digest or a link from an
MCP server cannot authorize another member. Author each additional distribution
explicitly or use [verified npm discovery](evidence.md).

### Counts and channels

A row represents one member and selector. A published crate with both stable and
prerelease rows contributes one crate. The planned driver contributes zero. If both
GitHub selectors resolve to `v1.0.0`, the section counts one release. Two distinct
published tags count twice. Release assets never increase the count.

An image counts once per registry and repository across tags. A GHCR and Docker Hub
image with identical bytes still have independent observations. A Marketplace extension
and Open VSX listing also belong to separate stores. The formula and cask for one tool
have different identities. Section counts cover linked rows, including eligible cached
rows. The existing graph package count covers its NuGet package nodes. Keep downloads,
image pulls, installations and asset counts separate.

### Section layout

Choose `layout` on each distribution. The profile's `presentation.publication_layout`
continues to control the legacy NuGet view described below.

| Value | Behavior |
| --- | --- |
| `compact` | Place member identity above its release caption. |
| `detailed` | Give long names and version captions separate columns. |
| `grouped` | Bring rows with the same `group` together in order of first appearance. Preserve order within each group. |
| `auto` | Use detailed rows if a compact row needs wrapping. Otherwise use grouped for multiple groups and compact for a single group. This is the default. |

Use [the configuration example](configuration.md#add-a-distribution-section) to try a
grouped section. The README lists the actual member name and marks cached, deprecated
or unavailable observations. A selector such as `next` can move independently of
`latest`. The [provider guide](providers.md) explains the meaning of each selector.

### Renaming a member

Keep the section ID stable and edit its label for a presentation change. For an actual
identity change, replace the current member name and record the predecessor in the
same distribution. Add this table immediately after the Rust section above if the old
name was `example-storage` and the current name is `example-database`.

```toml
[[distributions.transitions]]
kind = "rename"
from = ["example-storage"]
to = ["example-database"]
```

Use `split` for one predecessor and multiple successors, or `merge` for multiple
predecessors and one successor. Every chain must end at current members. A predecessor
cannot remain active, and ambiguous or cyclic histories fail validation. A transition
records editorial continuity. Each new name needs its own publication evidence.

## Legacy NuGet families

In this model a publication is a family. Keep the project's ID and the publication's ID identical within the same
domain to reuse its visible repository link and artwork. The project still owns its implementation
stack. The publication owns the package names, labels, provider badges and future plans. Organization
imports scope the icon references along with the project icons. Both profiles can consume the same
manifest while choosing different layouts.

## Authoring

This example belongs in the canonical organization manifest. It uses an existing built-in icon to
avoid requiring an external file. Use a local icon key to select your own artwork.

```toml
[[publications]]
id = "database"
label = "Example.Database"
surface_label = "Database"
registry = "nuget"
owner = "example-labs"
summary = "Database tools and adapters"
discovery_prefixes = ["Example.Database"]
show_in_readme = true

[publications.family_info]
accent = { dark = "#79cfff", light = "#17628e" }
badges = [
  { label = "Core", package = "Example.Database" },
  { label = "SQLite", package = "Example.Database.Sqlite", icon = "builtin:database-safe" }
]
package_icons = { "Example.Database.Sqlite" = "builtin:database-safe" }

[[publications.family_info.planned]]
id = "Example.Database.Sqlite"
label = "SQLite"
summary = "SQLite adapter"

[[publications.packages]]
id = "Example.Database"
family = "core"
url = "https://www.nuget.org/packages/Example.Database/"
summary = "Database abstractions"
```

The optional `accent` sets the family's text color for each theme independently of the project
motif. All three collections in `family_info` are optional. Leaving out the entire object preserves the
existing serialized representation. Inline publications use the same object and also declare a
domain and an anchor. A family may contain only plans, only published members or a mix.

- A badge has a required label and optional `icon` and `package` keys. Up to eight badges are allowed.
  A badge without a package is a plain capability label. A badge targeting a planned package remains
  unlinked until that package is published.
- Keys in `package_icons` and badge targets must match the exact spelling of an authored member ID
  within the same family. These keys refer to the IDs of packages, not their short display labels.
- A planned member accepts only `id`, `label` and `summary`. Its ID must fall under a configured
  discovery root and have a selected NuGet owner. Package IDs are unique across all families,
  ignoring ASCII case. Plans reserve capacity within the same 512-node budget as published packages.
- Badge labels, planned labels and planned summaries are trimmed, nonempty single lines of at most
  64, 100 and 256 characters respectively. Icon keys follow the [icon catalog](icons.md) rules.

## Discovery, replay and README

Plans carry no URL, version or download count. They do not create package nodes or increase the
published package count. The managed README lists each visible family's public package links and
then its remaining plans as plain text with a `(planned)` suffix. Compact and detailed views preserve
authored package order within a family. Explicit legacy coordinates keep their existing ordering.

To promote a plan, Sourcefield requires a dated, non-preview observation with a matching NuGet owner,
an unambiguous case-insensitive ID and a nonblank version. A missing or preview package source cannot
confirm a release. Unconfirmed metadata for planned IDs is discarded before preparing public state.
The remaining plans are stored on their publication node and participate in semantic identity.

A verified observation adds a package with its canonical NuGet URL. The authored spelling, label,
summary, icons and badge references survive. An explicit `label_overrides` entry takes precedence
over the planned label. Other plans remain pending. A generation never edits the
manifest. A subsequent run evaluates the recorded observations again, so a replay uses the same
evidence. To keep a released package visible even without registry evidence, move the entry into
`packages` with its public URL and family and retain any custom label in `label_overrides`.

## Release lines

Set `release_policy = true` in the family's existing `[publications.family_info]` table.
The publication needs a NuGet owner, directly or through collection defaults. Its project
must share its ID and domain, have public visibility and name a GitHub repository. Show
both in the README. Only one enabled family may claim a repository. Other families keep
their existing behavior and make no policy requests.

Sourcefield reads two public files through GitHub's Contents API. With a public metadata
credential (`GH_TOKEN` or `GITHUB_TOKEN`), it verifies the repository name, public visibility
and numeric ID before and after the reads. A changed identity or missing check invalidates
the entire policy. These checks bracket separate API reads and cannot provide an atomic
snapshot. Without a credential the collector reads public files anonymously. It never uses
`PROFILE_TOKEN` for policy or build files.

For each family, a successful refresh requests one policy and one build file per active
branch. Authenticated reads add two repository checks and use the authenticated quota.
The reusable workflow already supplies the caller's `GITHUB_TOKEN`.

The default branch supplies `.github/release-policy.json`. This minimal policy describes two
maintained package majors. Additional policy fields are ignored.

```json
{
  "schemaVersion": 1,
  "repository": "example-labs/Example.Database",
  "lines": [
    { "state": "active", "packageMajor": 11, "sourceRef": "refs/heads/main" },
    { "state": "active", "packageMajor": 10, "sourceRef": "refs/heads/maintenance/10.x" }
  ]
}
```

Each active branch supplies its root `Directory.Build.props`. The two lines above can declare
`<TargetFramework>net11.0</TargetFramework>` and `<TargetFramework>net10.0</TargetFramework>`
respectively. An independently versioned library can instead declare only package major 1 on
`main` and use the following file to show one version for both targets.

```xml
<Project>
  <PropertyGroup>
    <TargetFrameworks>net10.0;net11.0</TargetFrameworks>
  </PropertyGroup>
</Project>
```

Each document is limited to 64 KiB. Use one to four active lines with distinct branches
and distinct package majors from 0 to 999. Branch names use plain ASCII path components
(up to 128 bytes total) under `refs/heads/`. Tags and revision expressions are unsupported.
Only `state = "active"` participates. Retiring a line removes it on the next successful refresh.

The build file reader accepts a literal `<Project>` containing flat `PropertyGroup` elements
with scalar properties. It accepts comments between elements, a UTF-8 BOM, labels and
conditions on unrelated properties. Use exactly one unconditional `TargetFramework` or
`TargetFrameworks` assignment with one to four distinct `netN.0` targets (N from 1 to 999).
The plural form uses semicolons. Imports, XML declarations, entity references, conditional
targets and computed values are outside this format. Sourcefield reports the declared targets
and never runs MSBuild or reads project overrides.

Sourcefield selects a version for each verified package on each active package major.
The highest listed stable version wins, even over a prerelease with a higher minor or patch.
If the major has no stable version, the latest listed prerelease wins. For example, a line
with only `10.0.0-rc.2` and `10.0.0-rc.10` links to `10.0.0-rc.10`. Once `10.0.0` ships,
it takes priority over both candidates and any `10.1.0-preview` on that line.

Only active package majors in the release policy create rows. One active major 11 targeting
both .NET 10 and 11 produces one row. The .NET 10 target alone never adds a `10.x` row.
A package published on multiple lines still counts once. README links stay unversioned.

- Compact cards move the package count next to the heading. Each line shows its selected
  version and targets. Only complete agreement links the version to the primary member.
  A line reads `11.x mixed` when versions differ, `11.x partial` when some members lack
  evidence and `11.x missing` when all do. These labels have no version link.
- Detailed rows show each member's own versions. Each observed version opens its NuGet
  version page. Planned entries show the targets with a planned label and no registry link.
- Legacy SVGs keep their fixed layout. Package details in the interactive view use the
  same line observations. With no policy evidence, the ordinary single-version view applies.

Captures and states store `release_lines` by exact public repository name. Each entry has
`major`, ascending `frameworks` and an optional `versions` map keyed by lowercase package ID.
Majors are ordered newest first. An absent map means no listed version was observed on that
line. Versions retain nonzero revisions, omit build metadata and use lowercase prerelease labels
so case variants agree across packages. The scoped evidence participates in the semantic hash
and locked replay. See
[rollout and recovery](operations.md#rolling-out-layered-icons-and-package-families).

## Choose a layout

Set the layout in the consumer's existing `[presentation]` table. Both profiles can use one
organization manifest even when their views differ.

```toml
[presentation]
publication_layout = "compact"
```

Omit the field or use `"legacy"` to keep the original positioned package list. The two adaptive
layouts measure the project field, place visible families in three columns and resize the canvas
before positioning the footer. They replace publication and package coordinates for this view.
Project and hub coordinates remain consumer-owned. Both layouts reserve space for hidden project
anchors and for curve controls, including the reflected handle of a smooth bridge. Those coordinates
must still fit the interactive graph. Hidden publication families occupy no visible slot.

- **Compact** (`"compact"`) preserves declaration order across the row. The heading and project
  artwork open the matching repository. The count opens the published package matching the family
  label, falling back to the first published member. By default, it shows a version only when every published
  member reports the same value. Different known versions yield `Mixed versions`. Missing observations
  leave the counts alone. A family with plans only gets a planned count and no registry link.
  In Systems, select the family to open a list of its published packages. Each package opens
  its own details. The accessible list also keeps individual package entries.
  Provider badges wrap before the edge of the column. The next row clears the tallest card.
  The layout reserves 15% above the estimated text width for font differences. Badge spacing
  uses that reserve, so short provider names keep their natural width. When a badge or summary
  could cross a column boundary, the SVG bounds its width without dropping any text.
- **Detailed** (`"detailed"`) assigns the largest families first to the shortest columns. Within a
  column, empty or planned-only families lead and declaration order breaks ties. Each published row
  links to its NuGet package and can show its own observed version. Future rows follow the published
  entries. They carry a planned label in mixed families and a shared status in planned-only families.
  The tallest column determines the footer position.

The section heading counts only visible published members. It shows planned members separately
and names the planning family when there is exactly one. A mixed family still counts as a single
family. The managed README continues to list each member individually in both views.
