# Project, hub and package icons

Select a built-in motif on a project without changing its palette or ring behavior:

```toml
visual = "migrations"
icon = "builtin:database-safe"
```

`builtin:sourcefield` draws the five-node network with three staggered signals.
`builtin:database-safe` draws the open safe and three-tier database cylinder. These use the same
typed primitives as consumer-authored icons. The `visual` field still selects the existing colors
and provides the legacy glyph when `icon` is absent. An explicit unknown icon is an error.

## Add your own motif

Copy [the complete catalog example](../examples/icons.toml) into the top level of your profile or
canonical organization manifest, then add `icon = "orbit"` to a project. No generator rebuild or
new Rust branch is needed. Definitions are inline authored data; there is no extra file loader.
TOML tables remain open until the next table heading, so keep catalog tables separate from project
fields. A minimal catalog is:

```toml
[icons.rings]
radius = 28.0

[[icons.rings.elements]]
geometry = { shape = "circle", center = [0.0, 0.0], radius = 12.0 }
fill = "surface"
stroke = "accent"
stroke_width = 1.5
```

Reference `rings` from any number of projects in that configuration. State stores the definition
once and each node stores its key. Rendering borrows it and writes primitives directly.
The authored element order is the SVG paint order; later elements cover earlier elements.

Local icon IDs start with an ASCII lowercase letter and contain only lowercase letters, digits and
hyphens, up to 64 characters. Organization namespaces keep the existing organization-ID rule:
nonempty ASCII letters, digits, hyphens and underscores, with no leading-letter restriction. They
are case-sensitive and are not restricted by the local icon's 64-character limit. For example,
`Example_Labs/rings` and `2-labs/rings` are valid qualified keys; `Example_Labs/Rings` is not.

An organization declares local icon IDs. Importing `sample-labs` qualifies `rings` and its hub, project
and family references as `sample-labs/rings`. Another organization can declare its own `rings`. A consumer
project may also reference `sample-labs/rings` when that organization is explicitly imported; its
definition is resolved and checked during composition. Collisions and references to absent
definitions are rejected. Built-in references remain unchanged; consumer data cannot replace a built-in.

[Organization extraction](operations.md#organization-extraction) changes only the selected
organization's source. Other organizations remain imports, so their canonical updates keep flowing
into the consumer. Extracting an already imported organization preserves its complete canonical
manifest and existing qualified icon references. For an inline organization, extraction copies the
required definitions into its new manifest and retains definitions still used by personal projects.
If an inline project borrows a motif from another namespace, its exported manifest gets a copy under
a deterministic local alias. That copied motif is independent of the foreign manifest; the remaining
consumer's foreign import and its live references remain intact. Remote inputs require matching
captures, and `--assets` selects their directory. A configuration that both declares and imports the
same organization is rejected.

## Complete orbital artwork

Use `layers` for the whole decoration, including its rings. Keep `elements` at the top level
for a traditional inset. Choose exactly one of these two forms. A full icon scales uniformly
to its node's radius and fits a smaller badge or a larger hub using the same coordinates.
The connector ends at that radius. A transparent hit disk keeps the gaps between strokes
clickable while the outer halo remains decorative.

This example places a stationary light at twelve o'clock on a rotating ring. Each layer
owns its own animation and paints over the previous layer.

```toml
[icons.beacon]
radius = 98
accent = { dark = "#79cfff", light = "#17628e" }

[[icons.beacon.gradients]]
kind = "linear"
start = [0, 0]
end = [1, 1]
stops = [
  { offset = 0, color = { dark = "#ffbc7a", light = "#92500b" } },
  { offset = 1, color = { dark = "#79cfff", light = "#17628e" } },
]

[[icons.beacon.layers]]
motion = { kind = "orbit", seconds = 58, reverse = true }

[[icons.beacon.layers.elements]]
geometry = { shape = "circle", center = [0, 0], radius = 98 }
stroke = { gradient = 0 }
dash = [2, 10]

[[icons.beacon.layers]]
motion = { kind = "signal", seconds = 3.6, delay = -0.65 }

[[icons.beacon.layers.elements]]
geometry = { shape = "circle", center = [0, -98], radius = 4 }
fill = { dark = "#fffaaa", light = "#aaccee" }
```

Set `icon = "beacon"` on the domain, organization or project that uses the artwork.
For evenly spaced stationary markers, author each center as
`[r * sin(2 * pi * i / n), -r * cos(2 * pi * i / n)]` using numeric values in TOML.
The top marker is exactly `[0, -r]` and the opposite one is `[0, r]` for even counts.
A fixed ring of 14 markers stays symmetric as the live repository caption changes.

Every layer requires nonempty `elements`. Its optional `opacity` defaults to 1.
For motion, set `seconds` in [1, 300] and optionally `delay` in [-300, 0] seconds.
Only `orbit` accepts `reverse = true`. The start of each cycle is offset by the delay.

| Layer motion kind | Effect |
| --- | --- |
| `orbit` | One clockwise turn around the icon origin by default |
| `signal` | Opacity 0.18 to 1, peaking at 45% |
| `pulse` | Opacity 0.25 to 0.85, peaking at 50% |
| `spark` | Opacity 0.36 to 1, peaking at 45% |
| `drift` | Move the stroke dash offset by -96.8 units |
| `weight` | Vary the layer's stroke width from 1.3 to 2.6 units, peaking at 45% |

An active opacity animation controls layer opacity for its duration. Set individual element
opacity for a persistent multiplier. The `weight` preset controls stroke width while animated.
Static output preserves the element widths. Motionless layers omit `motion`.

## Geometry and paint

Coordinates are absolute, centered on `[0, 0]`, with positive Y pointing down. Full icons have an
authored `radius` in [1, 200]. Full icons allow coordinates out to twice this radius so
orbit markers and halos can cross the ring. A circular clip at that distance bounds the
painted area. Inset icons have a radius in (0, 64] and keep coordinates inside that
square. The renderer clips inset artwork to the circular node interior. It scales down
when the interior is smaller than the authored radius and never enlarges the artwork.
The built-in network uses radius 31 and the safe uses radius 35, preserving their approved
proportions at project radii 47 and 51.

Each element has a required `geometry` table and these optional style fields:

| Field | Values | Default |
| --- | --- | --- |
| `fill`, `stroke` | `none`, `accent`, `surface`, `recess`, `mint`, `purple`, `amber`, `blue` | `none`, `accent` |
| `stroke_width` | Finite number in `(0, 8]` | `1.2` |
| `opacity` | Finite number in `[0, 1]` | `1.0` |
| `fill_opacity`, `stroke_opacity` | Independent finite opacity in [0, 1] | 1 |
| `dash` | Up to four stroke-gap pairs, each length from 0.1 through twice the coordinate bound | Solid |
| `glow` | Enable the built-in glow filter | `false` |
| `line_cap` | `butt`, `round`, `square` | `round` |
| `line_join` | `miter`, `round`, `bevel` | `round` |
| `motion` | `{ kind = "signal", phase = 0 }`, phase `0`, `1` or `2` | None |

The optional icon-level `accent` overrides the visual role's accent using a theme pair.
Both paints also accept a pair such as `{ dark = "#ffbc7a", light = "#92500b" }` or a local
zero-based reference such as `{ gradient = 0 }`. Hex tokens require six RGB digits.
A `none` stroke needs no width override.

An icon can reference up to eight gradients. Each requires 2 to 16 stops with nondecreasing
`offset` in [0, 1], a `color` pair and optional `opacity` in [0, 1]. Each gradient must
be used. A linear gradient takes distinct `start` and `end` pairs with components in [0, 1].
A centered radial gradient uses `kind = "radial"` and omits the axis. The renderer creates
separate resource IDs per occurrence and accepts no authored URLs.

| `geometry.shape` | Fields |
| --- | --- |
| `circle` | `center = [x, y]`, positive `radius` |
| `ellipse` | `center = [x, y]`, positive `radii = [rx, ry]` |
| `rect` | `origin = [x, y]`, positive `size = [width, height]`, optional nonnegative `corner_radius` |
| `path` | Nonempty `commands` array, starting with `move` |

Rounded rectangle corners may not exceed half either dimension. Path commands use a `command`
tag and explicit numeric fields:

| Command | Fields |
| --- | --- |
| `move`, `line` | `to = [x, y]` |
| `horizontal` | `x` |
| `vertical` | `y` |
| `quadratic` | `control = [x, y]`, `to = [x, y]` |
| `cubic` | `control1 = [x, y]`, `control2 = [x, y]`, `to = [x, y]` |
| `arc` | Positive `radii = [rx, ry]` up to twice the coordinate bound, `rotation` in `[-360, 360]`, boolean `large_arc`, boolean `sweep`, `to = [x, y]` |
| `close` | None |

There are no implicit or relative commands. Each contour must contain a drawing command; a new
`move` starts another contour and is required after `close`. SVG/XML strings,
free-form attributes, external assets, event handlers, CSS and recursive groups are not part of
this format. Strict deserialization rejects unknown fields. Validation rejects nonfinite TOML
numbers, invalid dimensions, unsupported motion, unresolved references and excessive catalogs.

A catalog permits 128 custom definitions. An inset has up to 64 elements. A full icon
has up to 64 layers with 128 elements total. Each path permits 256 commands. Each layer,
gradient and color stop counts as another element against the combined limits of 2,048
elements and 16,384 commands across the custom catalog. Imported catalogs share these aggregate
budgets. Repeated references, including built-ins, may expand to at most 8,192 elements and
32,768 path commands across selected references. This separate usage budget bounds the SVG output
even when many nodes reuse one complex definition. The two fixed built-ins cannot increase with
consumer input.

## Motion and compatibility

An individual element signal lasts 5.4 seconds. Its opacity rises from 0.35 to 1 at 45% and
returns to 0.35. Phases start at 0, -1.8 and -3.6 seconds. Layer orbits rotate only the
artwork. Labels stay fixed.
An animated signal uses the preset opacity range; its element opacity applies when motion is
disabled. Static SVGs omit animation rules. Reduced motion disables the effects; the browser's pause and
resume controls apply to icon signals alongside the existing rings.

Config schema 1 and state schema 3 gain optional fields. Existing inputs without a catalog or
selector retain their semantic identity and SVG output. A consumer must upgrade its pinned
generator before using populated new fields; older strict readers cannot interpret them.
The complete catalog, including definitions that no project currently references, participates in
the semantic hash and is retained in `profile-state.json`. Adding, removing or editing an unused
definition therefore creates a new semantic state. This keeps identity and replay tied to the full
validated configuration. Rendering selects motifs through active references. Storing a definition
in state leaves it unselected by default. Catalog limits and validation also include unused entries.

Replay still requires the recorded generator fingerprint and captured inputs; it never silently
substitutes another icon definition.

To render the complete example using the current generator:

```sh
cargo run --locked -p sourcefield-cli --example icon_catalog -- --output /absolute/new-icon-preview
```

The example writes dark, light and static SVGs plus validated configuration/state. It does not
modify a consumer repository or collect network data. Its tests keep the authored TOML example
executable as the contract evolves.
