# Configuration and content lifecycle

`config/profile.toml` describes one profile, and an organization describes its projects once in its
own file for every profile that shows them. Both files use `schema_version = 3`. Run
[`sourcefield config upgrade`](operations.md#convert-earlier-configuration-files) once for a file
with version 1 or 2, because generation reads only the current format.

You write each fact once. Names, links, owners and technology labels follow from the other entries
or from a built-in catalog, and every one of them can be set instead. This command lists each
effective value and whether it is set, derived or a default:

```sh
sourcefield config show --config config/profile.toml
```

Unknown fields, duplicate identities and references to missing entries are errors. Most errors name
the line in the file.

## Start a profile

This file is a complete profile with one project:

```toml
schema_version = 3

[profile]
variant = "personal"
username = "sample-user"
organization = "example-labs"
headline = "Developer tools."
pages_url = "https://sample-user.github.io/sample-user/"
source_url = "https://github.com/sample-user/sample-user"

[readme]
height = 1400

[owner]
id = "personal"
summary = "Personal projects."

[[projects]]
id = "editor-theme"
summary = "A color theme"
repository = "editor-theme"
built = [{ with = ["typescript"] }]

[[layout.hubs]]
id = "personal"
at = [450, 600]
```

An organization profile uses `variant = "organization"`, sets `username` and `organization` to the
account of the organization, and usually [imports](#import-an-organization) its file instead of
naming an owner.

| `[profile]` | Meaning | Without it |
| --- | --- | --- |
| `variant` | `personal` or `organization` | required |
| `username`, `organization` | GitHub accounts | required |
| `headline` | Short description | required |
| `pages_url`, `source_url` | HTTPS addresses of the page and its repository | required |
| `display_name` | Public name | `username` |
| `tagline` | Longer description | `headline` |
| `maintainer` | `{ username, role, url }` with a nonempty role | none |

| `[readme]` | Meaning | Without it |
| --- | --- | --- |
| `height` | Height of the image, at least 640 | required |
| `width` | Width of the image, at least 1200 | `1800` |
| `motion_seconds` | Duration of one turn of the rings | `32` |
| `detail_level` | `abstract` or `detailed` | `abstract` |
| `show_activity_orbit`, `show_technology_labels` | Draw the activity and the technology names | `true` |
| `show_state_hash`, `show_interests_in_readme` | Draw the state hash and the interests | `false` |

| `[collection]` | Meaning | Without it |
| --- | --- | --- |
| `github_user` | Account whose public data is collected | `username` of a personal profile |
| `github_organizations` | Organizations whose public data is collected | `organization` of an organization profile |
| `nuget_owner` | NuGet owner of the profile's own packages | none |
| `discover_public_repositories`, `collect_contributions` | Collect repositories and contributions | `true` |
| `visualize_discovered_repositories`, `include_forks`, `include_archived` | Draw and count more repositories | `false` |
| `collect_private_repository_count` | Publish the number of private repositories | `false` |
| `repository_limit` | Most repositories to read, up to 1000 | `100` |

List each GitHub organization once, ignoring case.

### Owners

`[owner]` is the account or organization to which the profile's own projects belong. A profile with
several of them uses `[[owners]]`, and each project then names one with `owner`.

| Field | Meaning | Without it |
| --- | --- | --- |
| `id`, `summary` | Stable identifier and description | required |
| `account` | GitHub account | `username` |
| `label` | Public name | `account` |
| `kind` | `account` or `organization` | `account` for the profile's own account |
| `icon` | [Icon](icons.md) of the hub | rings |
| `maintainer` | As in `[profile]` | none |
| `repository_caption` | [Caption below the name](#repository-captions) | number of projects |
| `readme_technologies` | Technologies that the README image connects to this owner | none |

Every `[owner]` needs a place for the README image under
[`[[layout.hubs]]`](#places-in-the-readme-image).

### Personal details

`[presentation]` accepts the lists `main_stack`, `supporting_stack` and `platforms`, the texts
`platform_note` and `learning_note`, and machines under `hardware`. Interests and learning links
are lists of their own:

```toml
[[interests]]
id = "functional-programming"
label = "Functional programming"
summary = "Languages I want to explore."
show_in_readme = true

[[learning]]
id = "example-learning"
label = "Example Learning"
url = "https://learn.example.org/"
interest = "functional-programming"
```

## Import an organization

A profile names the repository that holds the organization file:

```toml
[[imports]]
repository = "example-labs/.github"
```

This reads `config/organization.toml` from the branch `main`. Set `path` and `ref` for another file
or revision. Set `id` if the identifier of the organization differs from the account. A file beside
the profile is imported with its path:

```toml
[[imports]]
id = "example-labs"
path = "organization.toml"
```

The file starts with the organization and continues with its projects.
[The example](../examples/organization.toml) is complete.

| `[organization]` | Meaning | Without it |
| --- | --- | --- |
| `id`, `summary` | Stable identifier and description | required |
| `account` | GitHub account | `id` |
| `label` | Public name | `id` |
| `nuget_owner` | NuGet owner of its packages | `account` |
| `icon`, `maintainer`, `repository_caption`, `readme_technologies` | As for [owners](#owners) | as there |

A refresh resolves the ref to one commit and fetches the file at that commit. One more request
lists the files of the same commit to find icons. Only icons that are new or changed since the last
generation are downloaded. The others come from the capture. An `icons` directory belongs beside
the file, so `config/organization.toml` uses `config/icons/`. Captured provenance keeps repository,
path, requested ref, resolved commit and digest, and a digest for every icon.

Imported projects are named `organization/project`, for example `example-labs/database`. Rename a
project through its texts and keep its `id`, because addresses and the history depend on it.

## Projects

An organization file and a profile describe projects in the same way:

```toml
[[projects]]
id = "agent-tools"
summary = "Hooks, skills and rules"
main = 1
built = [
  { for = "Core", with = ["rust"] },
  { for = "Scripts", with = ["shell", "python"] },
]
integrates = [{ for = "Code search", with = ["ripgrep"] }]
supports = [{ with = ["linux", "macos"], readme = true }]
```

| Field | Meaning | Without it |
| --- | --- | --- |
| `id`, `summary` | Stable identifier and description | required |
| `owner` | One of several [owners](#owners) of the profile | the only owner |
| `name` | Short name | `id` |
| `prefix` | Text before the short name, such as `Example.` | none |
| `full_name` | Complete name | `prefix` and `name` |
| `repository` | Repository name, or `account/name` for another account | no link |
| `visibility` | `public` or `private-abstract` | `public` with a repository |
| `status` | Short status | `active` |
| `style` | Color and symbol, see below | `core` |
| `icon` | [Icon](icons.md), or the file with the name of the `id` | symbol of the style |
| `stack` | Technologies as text for the README | none |
| `tags` | Search words | none |
| `show_in_readme` | Show the project in the README image | `true` |
| `packages` | [NuGet packages](families.md) of the project | none |

A profile can also set `at`, `size` and `weight` for the
[README image](#places-in-the-readme-image).

Colors follow the style. `spatial`, `dotfiles` and `provider` are blue, `trace`, `theme` and `lab`
purple, `migrations` and `packages` amber and all others mint. `database`, `provider`, `migrations`,
`packages`, `hierarchy`, `finance`, `trace`, `theme` and `lab` also have a symbol of their own.

A project without a repository stays unlinked. Collection never adds a project, its description or
private details on its own. New packages of a configured family can appear automatically.

A project can consist of parts that the details explain:

```toml
[[projects]]
id = "toolbox"
summary = "A set of local services"
built = [{ with = ["rust"] }]

[[projects.components]]
id = "graph"
label = "Graph"
kind = "mcp"
scope = "project"
summary = "Code context."
integrates = ["sqlite"]
supports = ["csharp"]
details = ["Reads the repository locally."]
```

## Technology roles and purposes

A project lists its technologies under the role that they have there. Entries of a list group the
technologies that share a purpose.

| List | Meaning | Shown as |
| --- | --- | --- |
| `built` | Used to write or build the project | Built with |
| `integrates` | A tool, service or library the project works with | Integrates |
| `supports` | A platform, database, format or language the project supports | Supports |

- `with` names one or more technologies. `for` explains what they do there, in one line of at most
  80 bytes. It may be omitted.
- The README image connects a project to everything under `built`. `main = 2` keeps the first two,
  and `main = ["rust"]` keeps the named ones. An entry of the other lists is drawn there with
  `readme = true`.
- `package` limits an entry to one NuGet package of the project. The relationship appears once the
  package is published, so history never claims support early.
- Each combination of technology, role and package may occur once per project.

```toml
[[projects]]
id = "database"
name = "Database"
summary = "Database tools"
repository = "database"
built = [{ for = "Query engine", with = ["rust"] }]
supports = [
  { for = "Supported server", with = ["postgresql"], package = "Example.Database.PostgreSQL" },
]

[projects.packages]
full_name = "Example.Database"
summary = "Database packages."
nuget_owner = "example-labs"
discover = ["Example.Database"]
```

### Labels, groups and links

Write a technology with its identifier from the
[catalog](../crates/sourcefield-core/src/authoring/catalog.toml), which knows more than 1,700 names
with their group and official site. Everything else, and every deviation, belongs in
`[technologies]`:

```toml
[technologies]
example-driver = { label = "Example Driver", category = "integration" }
rust = { url = "https://doc.rust-lang.org/stable/" }
```

| Field | Meaning | Without it |
| --- | --- | --- |
| `label`, `category` | Name and group | from the catalog, otherwise required |
| `url` | HTTPS address in the details | official site from the catalog |
| `owners` | Owners to which the technology belongs | all whose projects use it |
| `shared` | Whether several owners share it | `true` for more than one owner |

The same name means the same technology in a profile and in all of its imports. It appears once, and
all projects lead to it. If texts differ, the profile wins, then the first import.

## Further repositories

A public repository that is not a project can still appear in the zoomed out field, in Systems,
under Projects and in the search. The README image and the number of projects leave it out.

```toml
[[repositories]]
id = "example-action"
summary = "A GitHub Action for the example tools."
image = "ghcr.io/sample-user/example-action"
used_by = ["editor-theme"]
```

- `id` is the name of the repository in the account of its owner. With several owners, name one with
  `owner`.
- `icon` names an [icon](icons.md). Without it, the file with the name of the `id` is used if it
  exists, otherwise a crystal.
- `image` is a container image on `ghcr.io` without a tag. The page shows its highest stable version.
- `used_by` lists projects that use the repository. A profile writes imported ones as
  `example-labs/database`.

## Order

The projects of an organization have one order, written in the organization file. Every profile shows
them in that order in all views and in the README image. A profile orders its own projects and
places each organization as a whole:

```toml
[order]
projects = ["editor-theme", "example-labs"]
release_lines = ["example-labs", "editor-theme"]
technologies = ["rust", "typescript"]
```

- Without `projects`, the order of the file applies, own projects first. Entries that the list does
  not name follow at the end.
- A profile can name a single imported project, such as `"example-labs/database"`. Only this project
  then leaves the order of its organization.
- `release_lines` lets the release lines differ from `projects`. It accepts projects, package groups
  and distribution sections.
- `technologies` names those that lead their group. The others follow alphabetically.

Name up to four leading projects separately. The page lists them first. The value is the complete
identifier of the field, which starts with `project:`. An organization file cannot make this choice.

```toml
[presentation]
featured = ["project:example-labs/database", "project:editor-theme"]
```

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
  eight projects. Five remaining cards share one row on a wide screen. Every card opens the details
  of its project, and the address in the browser then leads back to the same entry.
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

## Add a distribution section

For a first preview, use a copy of the [sample profile](../config/profile.toml) and append this
section. The sample already has the owner `personal`. Replace the illustrative names with public
packages you intend to list.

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
  `provider`. `domain` is the ID of an owner and can be omitted if the profile has only one. Set
  `project` only to an existing public project of that owner. A shared family name alone does not establish
  a repository relationship.
- In an organization file, omit `domain` or use the ID of the organization. Keep `id`,
  `family` and `project` local. Composition qualifies all three. Package names and selectors keep
  their provider spelling.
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
Keep the matched generator, configuration, captured inputs and output together, and restore
them together for a [rollback](operations.md#upgrade-to-version-040).

Package links follow from the package ID. Different groups cannot claim the same package, and a
package ID must not fall under the discovery prefix of another group, even for a different owner.

## Places in the README image

Each owner has a hub with places around it. Projects take the places in the configured order, so a
new project or another order needs no new coordinates.

```toml
[[layout.hubs]]
id = "personal"
at = [450, 600]
project_size = 50
slots = [
  { at = [200, 400] },
  { at = [200, 800], curve = [[290, 720], [250, 750]] },
]

[[layout.hubs]]
id = "example-labs"
at = [1300, 600]
curve = [[650, 522], [740, 498], [850, 500], [1000, 519]]

[layout.projects]
"example-labs/database" = { at = [1300, 950], size = 55 }
```

| Field | Meaning |
| --- | --- |
| `at` | Center of the hub, required for an own owner. An import without it gets a free place |
| `size` | Radius of the hub, from 1 to 200. It needs [complete artwork](icons.md#complete-orbital-artwork) |
| `project_size` | Radius of all its projects |
| `curve` | Curved connection to the previous hub from left to right |
| `slots` | Places for its projects, each with `at` and optionally `curve` |

- Projects beyond the last place get a free one and keep it in later runs. Projects with
  `show_in_readme = false` take no place.
- `[layout.projects]` adjusts single projects with `at`, `size`, `weight` and `curve`, including
  imported ones. Own projects can set `at`, `size` and `weight` at their entry instead. `weight` is
  a number from 0 to 1. The most specific setting wins.
- Coordinates are those of the canvas. A disk must fit the canvas with room below for its name and
  caption. Additional rows expand the canvas. If no place is left, generation stops instead of
  hiding a project.
- An owner can use a complete [layered icon](icons.md#complete-orbital-artwork) instead of its
  rings.

`presentation.publication_layout` selects how the image shows NuGet packages. Use `compact`, which
is the default, `detailed` or `legacy`. See [the layouts](families.md#choose-a-layout). Only
`legacy` uses own positions, with `[layout.groups]` for groups and `[layout.packages]` for single
packages.

### Orbital layout

A `curve` with two points defines a cubic between two disks. Four points add a smooth join. The
first point leaves the start, the second arrives at the join, the third is the join, and the last
arrives at the target. Sourcefield reflects the second point at the join and checks the reflected
point against the canvas.

The first and last points set the directions in which the line leaves and enters the disks.
Intersecting disks, points inside the connected disks and lines through them are errors.
Connections without a `curve` are routed automatically.

## Repository captions

Each owner can have a caption with its number of repositories below its name. Usually the name of
the counted inventory is enough:

```toml
[owner]
id = "personal"
summary = "Personal projects."
repository_caption = "owner-repositories"
```

An organization sets the field once under `[organization]` in its own file, and every profile that
imports it shows the same caption. A table changes the words, which are plain text:

```toml
[organization]
id = "example-labs"
summary = "Open source database tools."
repository_caption = { source = "selected-projects", public_label = "public", private_label = "private", suffix = "repos", unavailable = "repos unavailable" }
```

| Source | Counted inventory |
| --- | --- |
| `selected-projects` | Projects of this owner with `show_in_readme = true`, grouped by `public` or `private-abstract` visibility. |
| `owner-repositories` | Available GitHub observations for the account of the owner, independent of the configured projects. |

`selected-projects` keeps both counts known, including zero, and excludes discovery satellites.
For example, three public project circles and one approved private abstraction produce
`3 public / 1 private repos` in both profile variants. Hidden projects do not affect that count;
private abstractions remain unlinked. This count describes approved profile content, not access to
private organization repositories.

For personal owner totals, configure `collection.github_user` to match the account of the owner.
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

Without `repository_caption`, the image counts the shown projects. The image and its text for screen
readers use the same caption, which is limited to 128 characters. Changing only the setting also
changes the state hash, even if the resulting text stays the same.

## Profile history

Every live run records the published profile in `docs/history/history.jsonl`. The first line holds
the complete state. Each later line holds only what changed, so a quiet day adds a few kilobytes.
Every recorded state can be restored from the file. There is nothing to configure, and no state is
removed. Version 0.3.0 wrote one file per state. The first run converts these files and removes them
only after the new file has restored each of them without a difference.

| Field of a line | Content |
|---|---|
| `version` | format version, in the first line only |
| `at` | time of the state, or the date of a day whose state was not kept |
| `set` | added entries and changed fields, where `null` removes a field |
| `gone` | removed entries |
| `order` | order of a list, if new entries at its end do not explain it |
| `day` | package counters that changed, added and removed projects and packages, new versions |

Entries are named after their list and ID, for example `nodes/project:example`. Days are UTC days
and the last state of a day counts. An unchanged state of the same day is not repeated. If a source
reports the same totals for several days and then jumps, `since` records the day on which the
increase began.

A version change on the channel `latest` can appear again on its release line. Count packages
instead of entries. `baseline` marks a version that was seen for the first time without proof of
a new release, for example when release lines are enabled.

The file can grow to 64 MiB. See [Import earlier history](operations.md#import-earlier-history) for
states from Git.
