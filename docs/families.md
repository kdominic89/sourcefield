# Publication families and distribution sections

Use `[projects.packages]` for the [NuGet packages](#nuget-families) of a project, with discovery,
artwork and release lines. Use `[[distributions]]` for packages, images and releases from the
[18 providers](providers.md). Both can appear in the same file. A NuGet package that a family names
cannot appear in a distribution as well, even with different capitalization.

## One project with two sections

Append these tables to [the example organization](../examples/organization.toml). The example
already declares the public `database` project. The following registry names are illustrative.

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
controls only the [NuGet families](#choose-a-layout).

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
same distribution. This section knows that `example-database` was called `example-storage` before.

```toml
[[distributions]]
id = "database-crates"
project = "database"
family = "database"
label = "Rust libraries"
provider = "crates-io"
members = [{ name = "example-database" }]

[[distributions.transitions]]
kind = "rename"
from = ["example-storage"]
to = ["example-database"]
```

Use `split` for one predecessor and multiple successors, or `merge` for multiple
predecessors and one successor. Every chain must end at current members. A predecessor
cannot remain active, and ambiguous or cyclic histories fail validation. A transition
records editorial continuity. Each new name needs its own publication evidence.

## NuGet families

A family is a group of NuGet packages, usually those of one project. It takes its name, icon,
technologies and NuGet owner from the project. The packages are written once, in the organization
file or in the profile, and both profile variants can choose different layouts for them.

```toml
[[projects]]
id = "database"
name = "Database"
prefix = "Example."
summary = "Database tools"
repository = "database"
built = [{ with = ["csharp", "dotnet"] }]

[projects.packages]
summary = "Database tools and adapters"
discover = ["Example.Database"]
prefix = "Example.Database."
core_name = "Core"
accent = ["#79cfff", "#17628e"]
badges = [
  { label = "Core", package = "Example.Database" },
  { label = "SQLite", package = "Example.Database.Sqlite", icon = "builtin:database-safe" },
]
known = [
  { id = "Example.Database", summary = "Database abstractions" },
  { id = "Example.Database.Sqlite", name = "SQLite", summary = "SQLite adapter", icon = "builtin:database-safe", planned = true },
]
```

| `[projects.packages]` | Meaning | Without it |
| --- | --- | --- |
| `summary` | Description of the family | required |
| `name`, `full_name` | Short and complete name | those of the project |
| `nuget_owner` | NuGet owner of the packages | owner of the organization or profile |
| `discover` | Package IDs whose family is collected, together with everything below them | only `known` |
| `known` | Packages with texts, icons or plans of their own | none |
| `prefix` | Text that package names leave out | none |
| `core_name` | Short name of the package without a suffix | its ID |
| `technologies` | Technologies of the family | those that the README image shows for the project |
| `release_lines` | Show [release lines](#release-lines) | `true` for a public project shown in the README |
| `accent` | Text color for dark and light | color of the project |
| `badges` | Up to eight labels on the card | from the packages |
| `show_in_readme` | Show the family in the README | `true` |

A package under `known` needs only its `id`. Its link to NuGet follows from it.

| `known` | Meaning | Without it |
| --- | --- | --- |
| `name`, `summary` | Short name and description | from the ID, none |
| `icon` | [Icon](icons.md) of this package | from the project |
| `badge` | File in `icons/badges/` that is drawn into the icon of the project | none |
| `family` | Group of packages with the same purpose | ID of the project |
| `planned` | Reserve the place of a package before its publication | `false` |

A package has either an `icon` or a `badge`. See [package icons](icons.md#package-icons).

- A badge under `badges` needs a label. `package` links it, and `icon` draws a symbol before it. A
  badge without a package is a plain label. A badge of a planned package stays without a link until
  the package is published.
- `package` must match the spelling of an ID under `known`. It is not the short name.
- A planned package needs a `name`. Its ID must fall under `discover`, and the family needs a NuGet
  owner. Package IDs are unique across all families, ignoring case.
- Badge labels, planned names and planned summaries are single lines of at most 64, 100 and 256
  characters.

Packages without a project use `[[packages]]` with their own `id` and `name`. They accept the same
fields except `release_lines`. A profile with several owners names one with `owner`.

```toml
[[packages]]
id = "templates"
name = "Templates"
summary = "Project templates"
nuget_owner = "example-labs"
known = [{ id = "Example.Templates" }]
```

## Discovery, replay and README

Plans carry no link, version or download count, and they do not increase the number of published
packages. The README lists the published packages of each family and then its plans as plain text
with a `(planned)` suffix. Packages keep the order of the file.

Sourcefield confirms a plan only through a dated observation with a matching NuGet owner, an
unambiguous ID and a version. A missing or preview package source cannot confirm a release. The
package then gets its link and keeps its name, summary and icon. Other plans remain.

A generation never edits the configuration. A later run evaluates the recorded observations again,
so a replay uses the same evidence. Remove `planned = true` to keep a released package visible even
without evidence from the registry.

## Release lines

The packages of a public project with a repository show release lines on their own, if the project
is part of the README and has a NuGet owner. Set `release_lines = false` under
`[projects.packages]` for a project without the policy file described here. Only one family can
use the policy of a repository.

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
- The `legacy` layout stays unchanged. Package details in the interactive view use the
  same line observations. With no policy evidence, the ordinary single-version view applies.

Captures and states store `release_lines` by exact public repository name. Each entry has
`major`, ascending `frameworks` and an optional `versions` map keyed by lowercase package ID.
Majors are ordered newest first. An absent map means no listed version was observed on that
line. Versions retain nonzero revisions, omit build metadata and use lowercase prerelease labels
so case variants agree across packages. The scoped evidence participates in the semantic hash
and locked replay. See
[shared organizations](operations.md#shared-organizations).

## Choose a layout

Each profile sets the layout, even if several profiles import the same organization.

```toml
[presentation]
publication_layout = "compact"
```

`compact` is the default. It and `detailed` place the visible families in three columns below the
projects and extend the canvas as needed. `legacy` keeps a plain list with positions of its own,
see [places](configuration.md#places-in-the-readme-image). Hidden families take no place.

- **Compact** (`"compact"`) keeps the configured order across the row. The heading and project
  artwork open the matching repository. The count opens the published package matching the family
  label, falling back to the first published member. By default, it shows a version only when every published
  member reports the same value. Different known versions yield `Mixed versions`. Missing observations
  leave the counts alone. A family with plans only gets a planned count and no registry link.
  On the interactive page, Systems shows each published package beside its project. The release
  lines list the same packages with their versions and links.
  Provider badges wrap before the edge of the column. The next row clears the tallest card.
  The layout reserves 15% above the estimated text width for font differences. Badge spacing
  uses that reserve, so short provider names keep their natural width. When a badge or summary
  could cross a column boundary, the SVG bounds its width without dropping any text.
- **Detailed** (`"detailed"`) assigns the largest families first to the shortest columns. Within a
  column, empty or planned-only families lead and the configured order breaks ties. Each published row
  links to its NuGet package and can show its own observed version. Future rows follow the published
  entries. They carry a planned label in mixed families and a shared status in planned-only families.
  The tallest column determines the footer position.

The section heading counts only visible published members. It shows planned members separately
and names the planning family when there is exactly one. A mixed family still counts as a single
family. The managed README continues to list each member individually in both views.
