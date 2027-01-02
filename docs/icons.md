# Project, hub and package icons

An icon is an SVG file in the `icons` directory beside the profile or the organization file. Every
browser and drawing program can show it. Copy [the example](../examples/icons/orbit.svg), name it
like the `id` of a project, and the project uses it. The smallest useful file is:

```svg
<svg xmlns="http://www.w3.org/2000/svg" viewBox="-35 -35 70 70" data-radius="28">
  <circle r="12" fill="#0d1425" data-theme-fill="surface" stroke="currentColor" stroke-width="1.5"/>
</svg>
```

Another name is selected with `icon`. Projects, [further repositories](configuration.md#further-repositories),
owners, organizations and packages accept it. Several of them can use the same file.

```toml
[[projects]]
id = "database"
summary = "Database tools"
built = [{ with = ["rust"] }]
icon = "builtin:database-safe"
```

Two icons are built in. `builtin:sourcefield` is a network of five nodes and `builtin:database-safe`
an open safe with a database. Without an icon, a project shows the symbol of its
[`style`](configuration.md#projects).

- Names consist of lowercase letters, digits and hyphens, start with a letter and have at most 64
  characters.
- A profile can use an icon of an imported organization as `example-labs/orbit`.
- A missing file, an unknown name or an unsupported part of a file is an error. The message names
  the file and the line.

An import brings the icons of its organization along.
[Extracting an organization](operations.md#organization-extraction) copies the icons that it uses.

## Two kinds of icons

**An inset** has its shapes directly below `<svg>`. It is drawn inside the rings of the project and
scaled down when the space is smaller than its radius. `data-radius` is above 0 and at most 64, and
all coordinates stay inside that distance from the center.

**Complete artwork** has all its shapes in `<g>` groups and replaces the rings as well. Each group
can move on its own.

### Complete orbital artwork

`data-radius` is the size of the outer ring, from 1 to 200. The artwork scales with the project or
hub, and connections end at this ring. Coordinates can reach twice that distance, so lights and
halos can cross the ring. This example places a resting light on a turning ring:

```svg
<svg xmlns="http://www.w3.org/2000/svg" viewBox="-110 -110 220 220" data-radius="98" color="#79cfff" data-light-color="#17628e" fill="none">
  <defs>
    <linearGradient id="ring" x2="1" y2="1">
      <stop offset="0" stop-color="#ffbc7a" data-light-stop-color="#92500b"/>
      <stop offset="1" stop-color="#79cfff" data-light-stop-color="#17628e"/>
    </linearGradient>
  </defs>
  <g data-motion="orbit 58 reverse">
    <circle r="98" stroke="url(#ring)" stroke-width="1.2" stroke-dasharray="2 10"/>
  </g>
  <g data-motion="signal 3.6 -0.65">
    <circle cy="-98" r="4" fill="#fffaaa" data-light-fill="#aaccee"/>
  </g>
</svg>
```

The center of light `i` of `n` on a ring with radius `r` is
`r * sin(2 * pi * i / n), -r * cos(2 * pi * i / n)`. The first one is at the top.

`data-motion` contains a kind, the seconds of one cycle from 1 to 300, an optional start between
-300 and 0 seconds, and `reverse` for an orbit in the other direction.

| Kind | Effect |
| --- | --- |
| `orbit` | One clockwise turn around the center |
| `signal` | Opacity from 0.18 to 1, brightest at 45% |
| `pulse` | Opacity from 0.25 to 0.85, brightest at 50% |
| `spark` | Opacity from 0.36 to 1, brightest at 45% |
| `drift` | Dashes move along the line |
| `weight` | Line width from 1.3 to 2.6, widest at 45% |

While a group changes its opacity, its own `opacity` has no effect. Use the opacity of the shapes
instead. Labels never move.

## Package icons

A project with complete artwork passes its icon on to its packages. Their rings turn together, and
neighboring packages turn in opposite directions. A `badge` draws a small sign into the middle:

```toml
[[projects]]
id = "orbit"
name = "Orbit"
summary = "Database provider"
repository = "orbit"
built = [{ with = ["csharp"] }]

[projects.packages]
full_name = "Example.Orbit"
summary = "Provider packages"
nuget_owner = "example-labs"
release_lines = false
known = [
  { id = "Example.Orbit" },
  { id = "Example.Orbit.Cache", badge = "cache" },
]
```

This needs `icons/orbit.svg` with groups and `icons/badges/cache.svg`. A badge has the same
`data-radius` and coordinates as the icon of its project, exactly one group without motion, and no
gradients. A package with an `icon` uses that file unchanged.

## Supported SVG

The file is checked when it is read. It can contain only what is listed here, so text, scripts,
styles, transformations, images and external links are errors.

| Element | Attributes |
| --- | --- |
| `svg` | `xmlns`, a square `viewBox` around `0 0`, `data-radius`, `color` |
| `defs`, `linearGradient`, `radialGradient` | `id`, and for a line `x1`, `y1`, `x2`, `y2` from 0 to 1 |
| `stop` | `offset`, `stop-color`, `stop-opacity` |
| `g` | `data-motion`, `opacity` |
| `circle` | `cx`, `cy`, `r` |
| `ellipse` | `cx`, `cy`, `rx`, `ry` |
| `rect` | `x`, `y`, `width`, `height`, `rx` up to half of the shorter side |
| `path` | `d` with the absolute commands `M L H V Q C A Z` |

Shapes also accept these attributes. All except the last four can be written at `svg` or `g` for
every shape inside. Missing attributes mean what SVG says.

| Attribute | Values | Without it |
| --- | --- | --- |
| `fill` | Color, `none`, `currentColor` or `url(#id)` | error, because SVG would paint it black |
| `stroke` | As `fill` | `none` |
| `stroke-width` | Above 0, up to 8 | `1` |
| `fill-opacity`, `stroke-opacity` | From 0 to 1 | `1` |
| `stroke-linecap` | `butt`, `round`, `square` | `butt` |
| `stroke-linejoin` | `miter`, `round`, `bevel` | `miter` |
| `opacity` | From 0 to 1 | `1` |
| `stroke-dasharray` | Up to four pairs of line and gap | solid |
| `data-glow` | `true` | `false` |
| `data-signal` | `0`, `1` or `2` for blinking in three staggered phases of 5.4 seconds | still |

A moving group or a `data-signal` rests in the reduced-motion image and while the page is paused.

### Colors for dark and light

- `currentColor` is the accent. `color` at `svg` sets it, otherwise it follows the style of the
  project.
- A color has six digits, such as `#79cfff`, and applies to the dark theme. `data-light-fill`,
  `data-light-stroke`, `data-light-color` and `data-light-stop-color` set the one for the light
  theme. Without them both themes use the same color.
- `data-theme-fill` and `data-theme-stroke` use a color of the theme: `surface`, `recess`, `mint`,
  `purple`, `amber` or `blue`. The plain color beside it is only for other programs.
- A file can define up to eight gradients, each with 2 to 16 stops. Each gradient must be used.

### Limits

A file has at most 256 KiB. An inset has up to 64 shapes, complete artwork up to 64 groups with 128
shapes together, and a path up to 256 commands. A profile can have 128 icons including derived
package icons, with 2,048 shapes and 16,384 path commands together. Groups, gradients and stops
count as shapes here. Repeated use is limited to 8,192 drawn shapes and 32,768 path commands.

The state stores every icon once. Adding or changing an icon therefore changes the state hash.

## Preview

```sh
cargo run --locked -p sourcefield-cli --example icon_catalog -- --output /absolute/new-icon-preview
```

This writes dark, light and still images of the built-in icons and the example file, together with
their configuration and state. It changes no profile and collects no data.
