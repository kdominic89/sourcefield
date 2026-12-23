# NuGet package families

A publication is a family. Keep the project's ID and the publication's ID identical within the same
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
  label, falling back to the first published member. It shows a version only when every published
  member reports the same value. Different known versions yield `Mixed versions`. Missing observations
  leave the counts alone. A family with plans only gets a planned count and no registry link.
  In Systems, select the family to open a list of its published packages. Each package opens
  its own details. The accessible list also keeps individual package entries.
  Provider badges wrap before the edge of the column. The next row clears the tallest card.
  Layout and SVG rendering share a proportional width estimate for badges and summaries. The
  browser uses its own font metrics unless the estimate exceeds the available width. In that case,
  the SVG limits the line to the available space without dropping the label text.
- **Detailed** (`"detailed"`) assigns the largest families first to the shortest columns. Within a
  column, empty or planned-only families lead and declaration order breaks ties. Each published row
  links to its NuGet package and can show its own observed version. Future rows follow the published
  entries. They carry a planned label in mixed families and a shared status in planned-only families.
  The tallest column determines the footer position.

The section heading counts only visible published members. It shows planned members separately
and names the planning family when there is exactly one. A mixed family still counts as a single
family. The managed README continues to list each member individually in both views.
