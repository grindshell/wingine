# API reference

Scripts reach the engine through one module, which they require: thirteen tables and a few built-in
functions, the objects those hand out, and the `Ui` a game's `gui` lays its interface out with.

```lua
local wg = require("@wingine")

local GOLD = wg.graphics.color("#f2c14e")
```

None of it is a global. The examples on these pages call it `wg`, as above, and leave out the line
that requires it. Pages are named for the module's tables, and functions for their place in it:
`graphics.color` is `wg.graphics.color`.

| Page | What it covers |
|---|---|
| [Built-ins](globals.md) | The game's `update`, `gui`, `draw`, `close_requested` and `reloading`, tasks (`spawn`, `wait`, `wait_until`), `print`, `require`, `approach` and `arguments` |
| [`graphics`](graphics.md) | Drawing, the camera, blend modes, sprite sheets, sprites, animations, particles, fonts and text, frame stats, and 3D views of meshes, models, billboards, text and particles, lit by a sun and by lights at places, which can cast shadows, glowing, and fading into fog under a sky, with picking by boxes |
| [`input`](input.md) | The keyboard, mouse and gamepads, and actions bound to keys and buttons |
| [`audio`](audio.md) | Sound effects, music, songs of the engine's own instruments played live, streams of samples the game works out as it plays, and volume |
| [`tilemap`](tilemap.md) | Tilesets and maps of tiles in layers |
| [`grid`](grid.md) | Characters that walk from tile to tile |
| [`physics`](physics.md) | Scene nodes and tile maps made solid, bodies that fall, roll and stack, and characters that walk among them, in 2D and in 3D views, up steps and slopes, pushing what they bump into; in both, rays, overlaps and sensors that tell where things are |
| [`scene`](scene.md) | Scenes loaded from scene files, and their nodes |
| [`ui`](ui.md) | Menus over a scene's nodes, which the keys and the mouse choose from |
| [`save`](save.md) | Data kept between runs of the game, such as progress |
| [`files`](files.md) | Folders the player picks, and reading and writing the files in them, as an application's documents, and what they were in a git repository |
| [`exact`](exact.md) | Math that gives the same bits on every platform, for games that replay |
| [`rect`](rect.md) | Whether rectangles overlap, and whether one holds a point |
| [`window`](window.md) | Quitting the game, asking before its window closes, covering the screen, scaling a fixed resolution, and what it kept as it reloaded |
| [Interfaces](gui.md) | Interfaces over the game, such as debug tools, laid out with egui in the game's own `gui` function: the `Ui` it's passed, which isn't one of the module's tables |
| [Tests](testing.md) | What only tests have: `test`, `sim` to drive the game and run its frames, `assert_equal` and `assert_near` |
| [`wingine-native`](native.md) | The Rust crate native libraries are written with |
| [`wingine-nav`](nav.md) | A Rust crate of obstacles on a plane, indexed, the shortest ways round them, and the bodies on it, indexed by where they stand, which native libraries and Rust games compile in |

The module and its tables are read-only. Luau's standard library is there too, as globals, in its
sandboxed form:
`math`, `string`, `table`, `coroutine`, `bit32`, `utf8`, `buffer`, `vector`, `debug`, and `os`
with `clock`, `date`, `difftime` and `time`, but nothing that reads or writes files: games keep
data with [`save`](save.md), and reach the player's files only in folders the player picks, with
[`files`](files.md).
[luau.org](https://luau.org/library) documents it.

## Conventions

- **Positions** are canvas pixels, from the top-left corner, with `y` growing downward. After
  `graphics.set_camera`, they're world positions instead, in the same units.
- **Angles** are radians. Positive angles turn clockwise, since `y` grows downward.
- **3D positions** are Luau vectors, `vector.create(x, y, z)`, in coordinates with `y` up, where
  positive angles turn counter-clockwise: see [3D views](graphics.md#3d-views).
- **Times** are seconds.
- **Cells count from 0**: sprites in a sheet, tiles in a map, a map's layers, and the IDs of tiles
  in a tileset. The one exception is an animation's frame numbers, which count from 1, like the
  table of frames it was made from.
- **Sizes and positions come back as two results**, not tables:
  `local width, height = wg.graphics.size()`.
- **Optional arguments** are marked `?`, as Luau types are, and can be left out or `nil`.
- **Wrong arguments are errors**, naming the argument and what was expected, rather than being
  ignored.

Signatures are written as Luau types, as a script calls them:
`wg.graphics.fill_rect(x: number, y: number, ...)`. Objects the engine hands out, such as `Sprite`
and `Tilemap`, are userdata with methods, called with `:`, as `sprite:size()`. The same types, with
short docs, are in the engine's definitions file,
[`src/runtime/wingine.d.luau`](../../src/runtime/wingine.d.luau), which luau-lsp checks scripts
against, in [the editor](../editor.md#checking-scripts-with-luau-lsp) or another, where the module
is the type `Wingine`. Each type there can be named in a script's annotations, as
`local camera: Camera3d`.

## When functions work

The engine lends scripts its services at the times they make sense. A function used at another
time raises an error saying when it works.

- **Drawing** works only in `draw`: `graphics.clear`, `graphics.fill_rect`,
  `graphics.outline_rect`, `graphics.draw_line`, `graphics.fill_circle`,
  `graphics.outline_circle`, `graphics.draw_sprite`, `graphics.draw_sprite_rotated`,
  `graphics.draw_sprite_sliced`, `graphics.draw_text`, `graphics.draw_text_layout`,
  `graphics.draw_tilemap`, `graphics.draw_scene`, `graphics.set_camera`, `graphics.set_blend`,
  `graphics.draw_particles`, `graphics.begin_3d`, `graphics.draw_mesh`, `graphics.draw_model`, `graphics.draw_model_part`,
  `graphics.draw_billboard` and `graphics.draw_text_3d`.
- **The keyboard, mouse, gamepads and sound** work while the game loads (the top level of
  `main.luau` and the modules it requires), in `update` and the tasks it resumes, and in `gui`:
  everything in `input`, everything in `audio` but `audio.load`, `audio.make` and
  `audio.load_song`, and the methods of the [voices](audio.md#voice),
  [performances](audio.md#performance) and [streams](audio.md#stream) it plays. So do
  `graphics.load_sprite_sheet`, `graphics.load_font`, `graphics.load_model`, the functions that
  make meshes
  (`graphics.new_cube`, `new_cuboid`, `new_plane`, `new_sphere` and `new_mesh`), `scene.load`,
  `menu:update` and the rest of `window` but `window.reloaded`, and all
  of them work in `close_requested` and `reloading` too. `graphics.project` and `graphics.ray` work then and in
  `draw`.
- **Interfaces** are laid out only in `gui`, with the `Ui` it's passed.
- **Waiting** works only in tasks: `wait`, `wait_until`, `files.pick_folder`, which waits for
  the player to pick a folder, and `performance:wait_for`, which waits for a song.
- **Everything else** works any time: `graphics.size`, `graphics.color`,
  `graphics.default_font`, `graphics.frame_stats`, `graphics.new_animation`,
  `graphics.new_particles`,
  `graphics.hit_box`, `graphics.unload`, `audio.load`, `audio.make`, `audio.load_song`,
  `tilemap`, `grid`, `physics`, `save`, the rest of `files`, `ui.menu`, `window.reloaded`, and the
  methods of every object, scene nodes, folders,
  physics worlds, menus and songs included, but `menu:update`, voices', performances' and streams'.

## Values

Some arguments are plain Luau values the engine reads in a particular way.

### `Color`

A color, in any of three forms:

- A hex string, `"#rrggbb"` or, with alpha, `"#rrggbbaa"`: `"#f2c14e"`, `"#00000080"`.
- A table of components from 0 to 1, `{ r = ..., g = ..., b = ..., a = ... }`, where `a` is 1 if
  left out: `{ r = 1, g = 0.5, b = 0 }`.
- A number `0xRRGGBBAA`, which always includes alpha: `0xf2c14eff`.

Colors are sRGB, as image editors and color pickers give them. Alpha is opacity: 1 (or `ff`) is
opaque, 0 invisible.

Numbers pass fastest. The engine reads a string or table again each time it's passed, which
costs more than drawing a sprite, so code that draws a lot turns its colors into numbers once,
with [`graphics.color`](graphics.md#graphicscolor):

```lua
local GOLD = wg.graphics.color("#f2c14e") -- 0xf2c14eff
```

A number's alpha byte is always there, so `0xf2c14e` is not gold but `0x00f2c14e`: no red, and
almost transparent.

### `Rect`

A rectangle, as a table `{ x = ..., y = ..., width = ... , height = ... }`, where `x`, `y` is its
top-left corner. [`map:bounds()`](tilemap.md#mapbounds) returns one, for
[`graphics.set_camera`](graphics.md#graphicsset_camera), and [`rect`](rect.md) tests them.

### `Direction`

One of the strings `"up"`, `"down"`, `"left"` and `"right"`, for [grid movement](grid.md).

### `Key`

A key's name, such as `"Space"`, `"W"` or `"Digit1"`, in any case. Keys are physical, named for
where they are on a US QWERTY keyboard. [Key names](input.md#key-names) lists them.

### `MouseButton`

One of `"left"`, `"right"`, `"middle"`, `"back"` and `"forward"`, in any case.

### `GamepadButton`

A gamepad button's name, such as `"South"`, `"Start"` or `"DPadUp"`, or a stick's direction, such
as `"LeftStickLeft"`, in any case. Buttons are named for where they are on the gamepad.
[Button names](input.md#button-names) lists them.

### `Control`

What an action is bound to: a `Key`, a `GamepadButton`, or a mouse button named with `Mouse`
before it, such as `"MouseLeft"`, in any case.
[Mouse buttons as controls](input.md#mouse-buttons-as-controls) lists those.

### `Blend`

How what's drawn mixes with what's under it: one of `"normal"`, `"add"`, `"multiply"` and
`"screen"`. See [blend modes](graphics.md#blend-modes).

### `ParticleSettings`

What an emitter of particles sends out and how they move and look, for
[`graphics.new_particles`](graphics.md#graphicsnew_particles) and particles nodes: a table with any
of `emitting`, `rate`, `limit`, `warmup`, `seed`, `lifetime`, `speed`, `direction`, `spread`,
`gravity`, `drag`, `angle`, `spin`, `scales`, `colors`, `blend` and `attached`. See
[particle settings](graphics.md#particle-settings).

`ParticleSettings3d` is an emitter's in a 3D view: the same, without `direction`, with `gravity`
three numbers, and with `look`, `streak`, `lit`, `glow` and `bounce`. See
[particles in a 3D view](graphics.md#particles-in-a-3d-view).

### `PlaySettings`

How [`audio.play`](audio.md#audioplay) plays a sound: a table with any of `volume`, `speed`,
`pan`, `looping` and `fade_in`. See [`audio.play`](audio.md#audioplay).

### `StreamSettings`

How [`audio.play_stream`](audio.md#audioplay_stream) plays a stream: a table with any of
`channels`, `volume`, `fade_in` and `music`. See
[`audio.play_stream`](audio.md#audioplay_stream).

### `FontSettings`

How [`graphics.load_font`](graphics.md#graphicsload_font) draws a TrueType or OpenType font: a
table of `size`, how many pixels its em is, and optionally `smooth`. See
[`graphics.load_font`](graphics.md#graphicsload_font).

### `Tile`

A kind of tile, for [`tileset:add`](tilemap.md#tilesetadd): a table
`{ sprite = ..., tint = ..., solid = ... }`. See [`tileset:add`](tilemap.md#tilesetadd).

### `View3d`, `Camera3d`, `Lighting`, `Fog` and `Sky`

A 3D view, a table `{ camera = ..., rect = ..., lighting = ..., fog = ..., sky = ... }`, its
camera a table `{ position = ..., target = ..., ... }`, its lighting a table `{ direction = ...,
color = ..., ambient = ..., shadows = ..., lights = ... }`, whose `shadows`, a `SunShadows`, if
its sun casts any, are a table `{ reach = ..., darkness = ... }`, its fog, if it has any, a table `{ color = ...,
near = ..., far = ... }` and its sky, if it has one, a table `{ zenith = ..., horizon = ...,
ground = ..., band = ... }`, for [`graphics.begin_3d`](graphics.md#graphicsbegin_3d),
[`graphics.project`](graphics.md#graphicsproject) and [`graphics.ray`](graphics.md#graphicsray).
See [`graphics.begin_3d`](graphics.md#graphicsbegin_3d).

### `Light` and `LightSettings`

A light at a place in a 3D view, one of a `Lighting`'s `lights`: a table of a `position`, and
any of `color`, `range`, `energy`, `shadows`, `bounds`, and for a spot light, `cone`,
`direction` and `edge`. See [lights](graphics.md#lights).

`LightSettings` is a scene's light node's: a table with any of `color`, `range`, `energy`, `cone`,
`edge`, `shadows` and `bounds`, a light's fields but its `position` and `direction`, which are its
node's, and with its `bounds` in its parent's coordinates. See [`node:light`](scene.md#nodelight)
and [`node:set_light`](scene.md#nodeset_light).

### `Orientation3d`

How something placed in 3D is turned and stretched about its origin: `yaw`, `pitch`, `roll` and
`scale`, or instead `axes`, the three vectors its `x`, `y` and `z` go to, as
[`pose:placed`](graphics.md#posing-a-node) gives them.

### `DrawOptions3d`

How [`graphics.draw_mesh`](graphics.md#graphicsdraw_mesh) and
[`graphics.draw_model`](graphics.md#graphicsdraw_model) place, color and light what they draw:
the `Orientation3d`, and `tint`, `casts_shadow`, `glow` and `blend`.

### `MeshOptions`

How [`graphics.draw_mesh`](graphics.md#graphicsdraw_mesh) places and colors a mesh: the
`DrawOptions3d`, and `sprite` and `emission`.

### `ModelOptions` and `ModelPartOptions`

[`graphics.draw_model`](graphics.md#graphicsdraw_model) uses the `DrawOptions3d`, but neither
`sprite` nor `emission`, since a model's parts have their own, and accepts an optional animation
`pose`.
[`graphics.draw_model_part`](graphics.md#graphicsdraw_model_part) also takes
`color` to replace the part's material base color.

### `Text3dOptions`

How [`graphics.draw_text_3d`](graphics.md#graphicsdraw_text_3d) sets text in a 3D view: a table
with any of `height`, `align`, `color` and `glow`.

### `MeshData`

The triangles of a mesh, for [`graphics.new_mesh`](graphics.md#graphicsnew_mesh): a table
`{ vertices = ..., indices = ... }`.
