# `graphics`

Drawing, the camera, blend modes, sprites, animations, particles, text, and 3D views.

Everything drawn in a frame is drawn in order, later things on top of earlier ones, onto a canvas
that starts the frame cleared to black. 3D views take their place in that order too. Drawing
functions work in `draw` and inside a [`paint:scene` callback](gui.md#paint).

- [Drawing](#drawing): [`clear`](#graphicsclear), [`fill_rect`](#graphicsfill_rect),
  [`outline_rect`](#graphicsoutline_rect), [`draw_line`](#graphicsdraw_line),
  [`fill_circle`](#graphicsfill_circle), [`outline_circle`](#graphicsoutline_circle),
  [`draw_sprite`](#graphicsdraw_sprite), [`draw_sprite_rotated`](#graphicsdraw_sprite_rotated),
  [`draw_sprite_sliced`](#graphicsdraw_sprite_sliced),
  [`draw_text`](#graphicsdraw_text), [`draw_text_layout`](#graphicsdraw_text_layout),
  [`draw_tilemap`](#graphicsdraw_tilemap), [`draw_scene`](#graphicsdraw_scene)
- [The camera](#the-camera): [`set_camera`](#graphicsset_camera)
- [Blend modes](#blend-modes): [`set_blend`](#graphicsset_blend)
- [The canvas and frames](#the-canvas-and-frames): [`size`](#graphicssize),
  [`color`](#graphicscolor), [`frame_stats`](#graphicsframe_stats),
  [`time_library_calls`](#graphicstime_library_calls)
- [Sprites](#sprites): [`load_sprite_sheet`](#graphicsload_sprite_sheet),
  [`SpriteSheet`](#spritesheet), [`Sprite`](#sprite), [`new_texture`](#graphicsnew_texture),
  [`Texture`](#texture)
- [Animation](#animation): [`new_animation`](#graphicsnew_animation), [`Animation`](#animation-1)
- [Particles](#particles): [settings](#particle-settings),
  [in a 3D view](#particles-in-a-3d-view), [`new_particles`](#graphicsnew_particles),
  [`draw_particles`](#graphicsdraw_particles), [`Particles`](#particles-1),
  [`Particles3d`](#particles3d)
- [Text](#text): [`default_font`](#graphicsdefault_font), [`load_font`](#graphicsload_font),
  [font files](#font-files), [`Font`](#font), [`TextLayout`](#textlayout)
- [3D views](#3d-views): [`begin_3d`](#graphicsbegin_3d) ([lights](#lights),
  [shadows](#shadows), [fog](#fog), [sky](#sky), [glow](#glow), [highlights](#highlights)),
  [`draw_mesh`](#graphicsdraw_mesh)
  ([tiling](#tiling)), [`draw_model`](#graphicsdraw_model), [`draw_model_part`](#graphicsdraw_model_part), [`draw_billboard`](#graphicsdraw_billboard),
  [`draw_text_3d`](#graphicsdraw_text_3d),
  [`project`](#graphicsproject), [`ray`](#graphicsray), [`hit_box`](#graphicshit_box)
- [Meshes](#meshes): [`new_cube`](#graphicsnew_cube), [`new_cuboid`](#graphicsnew_cuboid),
  [`new_plane`](#graphicsnew_plane), [`new_sphere`](#graphicsnew_sphere),
  [`new_mesh`](#graphicsnew_mesh), [`Mesh`](#mesh)
- [Models](#models): [`load_model`](#graphicsload_model), [`Model`](#model)
- [Unloading](#unloading): [`unload`](#graphicsunload)

## Drawing

### `graphics.clear`

```lua
wg.graphics.clear(color: Color)
```

Fills the canvas with `color`, discarding anything drawn so far this frame. Games usually call it
first in `draw`; without it, the canvas is black.

### `graphics.fill_rect`

```lua
wg.graphics.fill_rect(x: number, y: number, width: number, height: number, color: Color)
```

Fills a rectangle with its top-left corner at `x`, `y`. A translucent color blends with what's
under it.

```lua
-- A half-transparent black panel over the bottom of a 320x180 canvas.
wg.graphics.fill_rect(0, 140, 320, 40, "#00000080")
```

Like everything drawn, a shape covers the pixels whose middles are inside it. Pixel `x`, `y` is
the square from `x`, `y` to `x + 1`, `y + 1`, so a rectangle at whole numbers covers whole pixels,
and a 1-pixel line or outline is crisp along the middles of pixels, at `x + 0.5`.

### `graphics.outline_rect`

```lua
wg.graphics.outline_rect(x: number, y: number, width: number, height: number, color: Color, thickness: number?)
```

Draws the outline of the rectangle `fill_rect` would fill, `thickness` wide (by default 1) inside
its edges. Its sides don't overlap, so a translucent outline is as see-through at its corners as
along its sides. An outline thick enough to meet itself fills the rectangle.

```lua
-- A hitbox, outlined over the fighter, with its bounds from a scene node.
local box = hitbox:bounds()
wg.graphics.outline_rect(box.x, box.y, box.width, box.height, "#ff4040c0")
```

### `graphics.draw_line`

```lua
wg.graphics.draw_line(x1: number, y1: number, x2: number, y2: number, color: Color, thickness: number?)
```

Draws a line from `x1`, `y1` to `x2`, `y2`, `thickness` wide (by default 1), centered on the line
between them and ending square at them. A line from a point to itself draws nothing.

A line 1 wide lights a row or column of pixels when it runs along their middles, so to draw a line
across the pixels of row 5, from column 0 to column 10:

```lua
wg.graphics.draw_line(0, 5.5, 11, 5.5, "#ffffff") -- the pixels fill_rect(0, 5, 11, 1) fills
```

### `graphics.fill_circle`

```lua
wg.graphics.fill_circle(x: number, y: number, radius: number, color: Color)
```

Fills a circle of `radius` about `x`, `y`. It's drawn as a polygon with as many sides as its size
on the canvas needs to look round, more for larger circles.

A circle about the corner between four pixels covers whole pixels evenly on all sides, so one of
`radius` 3 about `10`, `10` is 6 pixels across. About the middle of a pixel, such as `10.5`,
`10.5`, it has a pixel in the middle, so its width in pixels is odd.

### `graphics.outline_circle`

```lua
wg.graphics.outline_circle(x: number, y: number, radius: number, color: Color, thickness: number?)
```

Draws the outline of the circle `fill_circle` would fill, `thickness` wide (by default 1) inside
its edge, as evenly as `outline_rect`. An outline thick enough to meet itself fills the circle.

```lua
-- A shield's bubble, shrinking as it wears down.
wg.graphics.outline_circle(fighter.x, fighter.y - 12, 6 + 12 * shield, "#80ccff", 2)
```

### `graphics.draw_sprite`

```lua
wg.graphics.draw_sprite(sprite: Sprite, x: number, y: number, tint: Color?, width: number?, height: number?)
```

Draws `sprite` with its top-left corner at `x`, `y`, stretched to `width` by `height` (by
default, its own size in texels), with its colors multiplied by `tint` (by default, white, which
leaves them as they are).

Tinting a white sprite colors it; tinting with alpha fades it:

```lua
wg.graphics.draw_sprite(coin, 40, 20)
wg.graphics.draw_sprite(coin, 60, 20, "#ff8080") -- reddened
wg.graphics.draw_sprite(coin, 80, 20, { r = 1, g = 1, b = 1, a = 0.5 }) -- half faded
wg.graphics.draw_sprite(coin, 100, 20, nil, 32, 32) -- twice the size of a 16x16 sprite
```

Sprites are sampled nearest-neighbor, so pixel art stays crisp. Drawn smaller than its texels, a
sprite loses some, unless the game has a fixed resolution with a
[`density`](../project-structure.md#density) that keeps them: at 2, a 64x64 sprite drawn 32x32
shows every texel. Painted art, drawn at sizes it wasn't painted at, is loaded
[smooth](#graphicsload_sprite_sheet) instead, and filtered. Consecutive sprites from the same
image are drawn together in one draw call, so drawing everything from one sprite sheet in a row is
cheaper than alternating between sheets.

### `graphics.draw_sprite_rotated`

```lua
wg.graphics.draw_sprite_rotated(sprite: Sprite, x: number, y: number, angle: number, tint: Color?, width: number?, height: number?)
```

Draws `sprite` as [`draw_sprite`](#graphicsdraw_sprite) does, then turned by `angle` radians about
the center of where it's drawn. Positive angles turn clockwise. To draw a sprite turned about its
own center at `cx`, `cy`:

```lua
local width, height = arrow:size()
wg.graphics.draw_sprite_rotated(arrow, cx - width / 2, cy - height / 2, angle)
```

### `graphics.draw_sprite_sliced`

```lua
wg.graphics.draw_sprite_sliced(sprite: Sprite, x: number, y: number, width: number, height: number, slice: number | { number }, tint: Color?)
```

Draws `sprite` sliced to fill `width` by `height` with its top-left corner at `x`, `y`, as a frame
or a panel is drawn at any size. `slice` is how many texels along its edges keep their size, a
number for them all or `{ left, top, right, bottom }`, a texel to a pixel: its corners are drawn as
they are, its edges stretch along their length, and its middle stretches both ways. Where the space
is too small for two edges, they shrink alike to meet. `tint` multiplies its colors, white by
default. [Panels](../scenes.md#stacks-and-panels) in scenes draw their sprites this way.

```lua
-- A frame 5 texels square, its border and corners 2 texels in, around a box of any size.
local wg = require("@wingine")
local frame = wg.graphics.load_sprite_sheet("frame.png", 5, 5):sprite(0, 0)

function draw()
    wg.graphics.draw_sprite_sliced(frame, 8, 8, 120, 40, 2)
end
```

### `graphics.draw_text`

```lua
wg.graphics.draw_text(font: Font, text: string, x: number, y: number, color: Color)
```

Draws `text` with its top-left corner at `x`, `y`, rounded to whole pixels so pixel fonts stay
crisp. `"\n"` starts a new line. Text isn't wrapped; lay it out with
[`font:layout`](#fontlayout) to wrap it.

```lua
local wg = require("@wingine")
local font = wg.graphics.default_font()

function draw()
    wg.graphics.draw_text(font, `Score: {score}`, 4, 4, "#ffffff")
end
```

### `graphics.draw_text_layout`

```lua
wg.graphics.draw_text_layout(layout: TextLayout, x: number, y: number, color: Color, glyphs: number?)
```

Draws text laid out with [`font:layout`](#fontlayout), as `draw_text` draws text. With `glyphs`,
it draws only that many of the layout's glyphs, rounded down, so drawing a growing number reveals
the text a little at a time, as dialogue does in RPGs. Since the text is laid out once, whole, words
don't jump from one line to the next as they appear.

```lua
local wg = require("@wingine")
local layout = font:layout("Welcome to Mossbrook. The elder is expecting you.", 200)
local shown = 0
-- Characters a second.
local SPEED = 30

function update(dt: number)
    shown = math.min(shown + SPEED * dt, layout:glyph_count())
end

function draw()
    wg.graphics.draw_text_layout(layout, 60, 120, "#ffffff", shown)
end
```

### `graphics.draw_tilemap`

```lua
wg.graphics.draw_tilemap(map: Tilemap, layer: number?)
```

Draws `map`, every layer in order, or only `layer`. The map's top-left corner is at the world's
origin, so draw it with a [camera](#graphicsset_camera) set. Only the cells the canvas shows are
drawn, so large maps cost no more than small ones.

Drawing one layer at a time lets a game draw characters between layers, such as above the ground
but under treetops:

```lua
wg.graphics.draw_tilemap(map, 0) -- the ground
draw_characters()
wg.graphics.draw_tilemap(map, 1) -- treetops and roofs
```

### `graphics.draw_scene`

```lua
wg.graphics.draw_scene(node: SceneNode)
```

Draws `node` and every node inside it, each before its children, where they are in their
[scene](scene.md): moved, turned and stretched by every node they're inside. Hidden nodes, and
nodes inside hidden ones, don't draw, and nothing is drawn where it's off the canvas. Pass a
scene's root, from [`scene.load`](scene.md#sceneload), to draw the whole scene.

The scene's coordinates are the ones drawing uses: canvas pixels, or with a
[camera](#graphicsset_camera) set, the world's. Drawing first lays the scene out on the canvas,
so nodes [anchored](../scenes.md#laying-out-screens) to its edges follow them when it changes
size.

```lua
local wg = require("@wingine")
local level = wg.scene.load("level.scene.luau")

function draw()
    wg.graphics.set_camera(player_x, player_y)
    wg.graphics.draw_scene(level:find("world"))
    wg.graphics.set_camera(nil)
    wg.graphics.draw_scene(level:find("hud"))
end
```

## The camera

### `graphics.set_camera`

```lua
wg.graphics.set_camera(x: number, y: number, bounds: Rect?, zoom: number?)
wg.graphics.set_camera(nil)
```

Centers the view on world position `x`, `y` for everything drawn after this call, so positions
are world positions rather than canvas pixels. With `bounds`, such as a map's
[`map:bounds()`](tilemap.md#mapbounds), the view stays inside them, so a camera following the
player stops at the map's edges. Where the view is larger than the bounds, it centers them.

`zoom` scales the view about its center: each world unit takes `zoom` canvas pixels, so at 2 the
world is drawn twice as large, and the view shows half as much of it each way, and at 0.5 half as
large. It's 1 by default, and must be above 0. Everything drawn with the camera is scaled, text
included. Bounds keep the view inside them at whatever zoom it's at, so zooming out until the view
is larger than the bounds centers them.

`graphics.set_camera(nil)` goes back to drawing in canvas pixels, as for a HUD. Every frame starts
with no camera.

```lua
local wg = require("@wingine")

function draw()
    -- The world, centered on the player's middle and kept inside the map.
    wg.graphics.set_camera(player.x + 8, player.y + 8, map:bounds())
    wg.graphics.draw_tilemap(map)
    wg.graphics.draw_sprite(player.sprite, player.x, player.y)

    -- The HUD, in canvas pixels.
    wg.graphics.set_camera(nil)
    wg.graphics.draw_text(font, `HP {player.hp}`, 4, 4, "#ffffff")
end
```

A camera that keeps two players in view zooms out as they move apart:

```lua
-- Zoomed to fit both players with 48 pixels to spare around them, but no further in than 2.
local width, height = wg.graphics.size()
local spread_x = math.abs(a.x - b.x) + 96
local spread_y = math.abs(a.y - b.y) + 96
local zoom = math.min(2, width / spread_x, height / spread_y)
wg.graphics.set_camera((a.x + b.x) / 2, (a.y + b.y) / 2, stage_bounds, zoom)
```

At whole-number zooms, every texel of pixel art covers the same number of canvas pixels, and at
their reciprocals, such as 0.5, every canvas pixel covers the same number of texels. At those
zooms the view moves in whole canvas pixels, so the world moves in step and doesn't shimmer as the
camera moves by fractions of a pixel. Shaking the view is a matter of moving the camera by a few
pixels for a few frames. The camera costs nothing to set, so set it as often as needed.

At other zooms some texels cover one more canvas pixel than others, so pixel art looks uneven while
it's there: a camera easing between zooms looks best ending on a whole number. There the view goes
exactly where it's asked, between pixels too, so the world zooms smoothly rather than jumping a
pixel one way or the other each frame.

## Blend modes

### `graphics.set_blend`

```lua
wg.graphics.set_blend(blend: Blend)
```

Mixes everything drawn after this call with what's under it as `blend` says, until it's set again
or the frame ends. Every frame starts `"normal"`. Blending happens in linear light, as all drawing
does, and a translucent color or sprite blends as much as it's opaque, in every mode.

| Mode | What it does | For |
|---|---|---|
| `"normal"` | Covers what's under it as much as it's opaque. | Most things |
| `"add"` | Adds its color to what's under it, so it only ever brightens, and colors add up toward white where they overlap. | Fire, sparks, glows, lasers |
| `"multiply"` | Multiplies what's under it by its color, so it only ever darkens: white leaves it as it is, and black makes it black. | Shadows, night, tinting a whole scene |
| `"screen"` | Brightens what's under it as much as its color is bright, but never past white, more gently than adding. | Soft light, mist, a lamp's pool of light |

```lua
local wg = require("@wingine")

function draw()
    wg.graphics.draw_scene(level)
    -- Night over the whole scene, then a lamp's light over that.
    wg.graphics.set_blend("multiply")
    wg.graphics.fill_rect(0, 0, 320, 180, "#5868a8")
    wg.graphics.set_blend("screen")
    wg.graphics.draw_sprite(glow, lamp_x - 32, lamp_y - 32, "#ffb060", 64, 64)
    wg.graphics.set_blend("normal")
    wg.graphics.draw_text(font, "Night falls", 4, 4, "#ffffff")
end
```

Drawing in one mode after another starts a new draw call, as switching images does, so drawing
everything in a mode together is cheaper than alternating. A scene's nodes draw in the modes their
[`blend`](../scenes.md#nodes) fields give them, whatever `set_blend` set, and leave it as it was;
[particles](#particles) draw in their own mode too. In 3D views, meshes, models and billboards are
drawn opaque: only [particles](#particles-in-a-3d-view) blend.

## The canvas and frames

### `graphics.size`

```lua
wg.graphics.size(): (number, number)
```

Returns the canvas's width and height in canvas pixels. With a fixed
[`resolution`](../project-structure.md#resolution), that's the resolution. Without one, it's the
window's size in logical pixels, which changes as the player resizes the window, so games without
a fixed resolution lay themselves out from it each frame. While the game loads, it's the size the
first frame will have.

### `graphics.color`

```lua
wg.graphics.color(color: Color, opacity: number?): number
```

Returns `color` as a number `0xRRGGBBAA`. Numbers are the fastest way to pass a color: the engine
reads a hex string or table again every time it's passed, which costs more than drawing a sprite.
Code that draws a lot turns its colors into numbers once:

```lua
local wg = require("@wingine")
local BULLET = wg.graphics.color("#f2c14e")

function draw()
    for _, bullet in bullets do
        wg.graphics.draw_sprite(pellet, bullet.x, bullet.y, BULLET)
    end
end
```

With `opacity`, the color's alpha is multiplied by it: 0.5 makes an opaque color half
see-through, and a translucent one half as opaque as it was. The alpha it makes is kept from 0
to 1. That's how a color made a number once fades, by a different amount each frame:

```lua
local wg = require("@wingine")
local SHIELD = wg.graphics.color("#6ec6ff80")

function draw()
    -- Fades out over the shield's last second.
    local opacity = math.min(shield.seconds_left, 1)
    wg.graphics.fill_circle(player.x, player.y, 12, wg.graphics.color(SHIELD, opacity))
end
```

### `graphics.frame_stats`

```lua
wg.graphics.frame_stats(): FrameStats
```

Returns how long the frame before this one took, and how much it drew, as a table. Times are in
seconds, measured on the CPU:

| Field | What it is |
|---|---|
| `frame` | The whole frame, from its start to the next frame's start: updating, drawing, rendering, and waiting for vsync and the GPU. |
| `update` | The frame's updates: `update`, the tasks and native libraries' update hooks. |
| `draw` | `draw` and native libraries' draw hooks: recording what to draw. |
| `render` | Rendering what was drawn: uploading it to the GPU and submitting draw calls. Not the GPU's own work. |
| `quads` | How many quads the frame drew: sprites, rectangles and glyphs of text. |
| `triangles` | How many triangles of meshes and billboards the frame drew in [3D views](#3d-views), less those [out of sight](#whats-out-of-sight). |
| `draw_calls` | How many draw calls those took: one for each run of quads with the same texture and blend mode, one for each kind of mesh, or billboard, each 3D view drew: the same mesh showing the same texture, and one for each view's sky. |
| `out_of_sight` | How many meshes, parts of models, billboards and glyphs of 3D text the frame's 3D views left out for being [out of sight](#whats-out-of-sight). |
| `lights` | How many [lights at places](#lights) lit the frame's 3D views. |
| `lights_left_out` | How many lights reached what a 3D view saw but didn't light it, there being more than the 32 that light a view at once. |
| `shadow_maps` | How many [shadow maps](#shadows) those lights took, and one for each 3D view whose [sun cast shadows](#the-suns-shadows). Each draws its view's meshes that cast shadows again, from a light or along the sun's, in draw calls `draw_calls` doesn't count. |
| `shadow_meshes` | How many meshes and parts of models were drawn into those shadow maps, each counted once for each map that drew it: a map [leaves out](#shadows) what's wholly outside what it takes in, but for a native library's meshes drawn in sight, all of which a sun's map draws. 0 for a frame that wasn't rendered. |
| `shadows_left_out` | How many lights with `shadows` lit a 3D view without them, there being more than the 24 shadow maps a view has. |
| `libraries` | What each [native library](../native-libraries.md) cost the frame, by the name of its table: its share of `update` and `draw`. |

Before the first frame has finished, everything is 0. To see what a frame really costs, turn
[`vsync`](../project-structure.md#vsync) off, and run a release build. See
[Measuring performance](../running-games.md#measuring-performance).

Each of `libraries` is a table of two, `update` and `draw`: what the library cost the frame's
updates, and what it cost laying out the game's interface and drawing. Each of those has:

| Field | What it is |
|---|---|
| `hooks` | The seconds the library's hooks took: around `update`, or around `draw`. |
| `calls` | How many calls scripts made into the library: its functions and its objects' methods. |
| `call_time` | The seconds those calls took, or `nil` unless calls were timed through the whole frame: see [`time_library_calls`](#graphicstime_library_calls). |

What a library cost while the game loaded is no frame's. The rest of `update` is the game's own
Luau: `stats.update` less each library's `update.hooks` and `update.call_time`.

```lua
-- How a frame's updates divide between a library and the scripts that call it.
local stats = wg.graphics.frame_stats()
local particles = stats.libraries.particles.update
local scripts = stats.update - particles.hooks - (particles.call_time or 0)
```

### `graphics.time_library_calls`

```lua
wg.graphics.time_library_calls(on: boolean)
```

Times the calls scripts make into native libraries, for [`frame_stats`](#graphicsframe_stats)'
`libraries`, from the next frame on, or from this one if no library has been called in it yet,
or stops. Timing a call reads the clock twice, which costs
about a tenth of what the call does, so calls aren't timed until a game asks: a benchmark turns
it on, and a game being played leaves it off. Calls are counted, and hooks timed, either way.

## Sprites

A sprite is a rectangle of an image, to draw. Sprites come from sprite sheets: images divided into
a grid of sprites the same size; and from textures, images of pixels a game works out.

### `graphics.load_sprite_sheet`

```lua
wg.graphics.load_sprite_sheet(path: string, tile_width: number, tile_height: number, settings: SheetSettings?): SpriteSheet
```

Loads the PNG image at `path`, relative to the game's folder, divided into a grid of sprites
`tile_width` by `tile_height` texels, starting at its top-left corner, with no spacing between
them. Partial sprites at the right and bottom edges are left out.

Each image is read once: loading it again, even divided differently, reuses it, so one image can
hold sprites of different sizes:

```lua
local small = wg.graphics.load_sprite_sheet("bullets.png", 8, 8)
local large = wg.graphics.load_sprite_sheet("bullets.png", 16, 16)
```

For an image that's a single sprite, use its whole size: `load_sprite_sheet("title.png", 320,
180):sprite(0, 0)`.

`settings` is a table with one field:

| Field | Type | |
|---|---|---|
| `smooth` | `boolean?` | Whether the image is filtered where it's drawn larger or smaller than its texels, as painted art is, or each pixel takes the texel nearest it, so pixel art stays crisp. By default, false |

A smooth image is for art painted larger than it's drawn, a portrait or a character's pieces,
drawn at any size and turned to any angle:

```lua
-- A portrait painted 1024x1536, drawn a sixth the size.
local portrait = wg.graphics.load_sprite_sheet("portraits/spare.png", 1024, 1536, { smooth = true }):sprite(0, 0)
wg.graphics.draw_sprite(portrait, 40, 40, nil, 160, 240)
```

It keeps copies of itself at half its size, a quarter, and so on down to a texel (its mipmaps),
a third as many texels again, and drawn smaller than its texels it shows a blend of the two
nearest in size, each pixel a blend of the texels around it: so it neither breaks up nor
shimmers as it moves. Colors are averaged in linear light and by their alpha, and a clear
texel beside others shades to their color, not its own, so a sprite's edge doesn't darken.

A smooth image's texels blend with those beside them, so the sprites of a smooth sheet show a
little of their neighbors along their edges, more the smaller they're drawn, unless each has a
clear margin around it: keep a smooth picture to a file of its own. An image loaded both ways
is two textures, each read once.

Works while the game loads and in `update`.

### `SpriteSheet`

#### `sheet:sprite`

```lua
sheet:sprite(column: number, row: number): Sprite
```

Returns the sprite at `column` and `row`, counting from 0 at the top-left. A position outside the
sheet is an error.

#### `sheet:size`

```lua
sheet:size(): (number, number)
```

Returns how many columns and rows of sprites the sheet has.

### `Sprite`

#### `sprite:size`

```lua
sprite:size(): (number, number)
```

Returns the sprite's width and height in texels.

#### `sprite:flipped_x`

```lua
sprite:flipped_x(): Sprite
```

Returns a copy of the sprite mirrored left to right, such as a character facing the other way.

#### `sprite:flipped_y`

```lua
sprite:flipped_y(): Sprite
```

Returns a copy of the sprite mirrored top to bottom.

### `graphics.new_texture`

```lua
wg.graphics.new_texture(width: number, height: number, pixels: buffer?): Texture
```

Returns a texture of `width` by `height` pixels the game worked out: `pixels` is a `buffer` of
sRGB RGBA bytes, four to a pixel, row by row from the top, or `nil` for clear ones. It's sampled
as a loaded image is, each texel sharp. A size that's empty or larger than the GPU takes, or
fewer or more bytes than the pixels, is an error.

A texture is made once and [written](#texturewrite) as often as the game likes, which costs far
less than making one each frame: a minimap or fog of war is a texture of its own, written as what
it shows changes. A minimap, a pixel to a cell, with the game's foes on it each frame:

```lua
local COLUMNS, ROWS = 64, 48
local minimap = wg.graphics.new_texture(COLUMNS, ROWS)
local sprite = minimap:sprite()
-- The ground, worked out once, and what's written each frame: the ground with the foes on it.
local ground = buffer.create(COLUMNS * ROWS * 4)
local pixels = buffer.create(COLUMNS * ROWS * 4)

function draw()
    buffer.copy(pixels, 0, ground)
    for _, foe in game.foes do
        -- Bytes are little-endian, so 0xAABBGGRR writes red, green, blue and alpha in turn.
        buffer.writeu32(pixels, (foe.row * COLUMNS + foe.column) * 4, 0xff3030ff)
    end
    minimap:write(pixels)
    wg.graphics.draw_sprite(sprite, 8, 8, nil, COLUMNS * 2, ROWS * 2)
end
```

Works while the game loads and in `update` and `gui`.

### `Texture`

#### `texture:size`

```lua
texture:size(): (number, number)
```

Returns its width and height in pixels.

#### `texture:sprite`

```lua
texture:sprite(): Sprite
```

Returns a sprite of all of it, which shows what was last written to it.

#### `texture:write`

```lua
texture:write(pixels: buffer)
```

Writes `pixels`, as many bytes as it has pixels, four to each, over all of it, as
[`new_texture`](#graphicsnew_texture) takes them. Each frame shows what was written last before
it: the texture keeps the pixels until the frame is drawn, so writing it several times a frame
costs a copy of the pixels each time and uploads only the last. [`ui:sprite`](gui.md#uisprite)
shows it as written too. Works at any time.

## Animation

An animation is a list of sprites shown one after another at a steady pace, such as a walk cycle.
It doesn't keep time itself: the game keeps how long it has been playing, and asks for the frame
to draw. So one animation can be shared by every character that plays it, each at its own time.

```lua
local wg = require("@wingine")
local walk = wg.graphics.new_animation({ sheet:sprite(0, 2), sheet:sprite(1, 2) }, 0.2)
local walk_time = 0

function update(dt: number)
    if player.walking then
        walk_time += dt
    else
        walk_time = 0
    end
end

function draw()
    wg.graphics.draw_sprite(walk:frame(walk_time), player.x, player.y)
end
```

### `graphics.new_animation`

```lua
wg.graphics.new_animation(frames: { Sprite }, frame_time: number): Animation
```

Returns an animation that shows each sprite in `frames` for `frame_time` seconds, in order, then
starts over. There must be at least one frame, and `frame_time` must be above 0.

### `Animation`

#### `animation:frame`

```lua
animation:frame(time: number): Sprite
```

Returns the sprite showing `time` seconds after the animation started. Before it starts, at a
negative time, that's the first frame.

#### `animation:frame_index`

```lua
animation:frame_index(time: number): number
```

Returns the number of the frame showing at `time`, counting from 1, like the table of frames the
animation was made from.

#### `animation:frame_count`

```lua
animation:frame_count(): number
```

Returns how many frames the animation has.

#### `animation:duration`

```lua
animation:duration(): number
```

Returns the seconds it takes to show every frame once.

#### `animation:once`

```lua
animation:once(): Animation
```

Returns a copy that plays once, then holds its last frame, rather than starting over, such as for
an explosion.

#### `animation:is_finished`

```lua
animation:is_finished(time: number): boolean
```

Returns whether an animation made with `once` has finished showing its last frame by `time`. One
that loops never finishes.

#### `animation:flipped_x`

```lua
animation:flipped_x(): Animation
```

Returns a copy with every frame mirrored left to right.

#### `animation:flipped_y`

```lua
animation:flipped_y(): Animation
```

Returns a copy with every frame mirrored top to bottom.

## Particles

Particles are many small sprites, or squares, that an emitter sends out: they fly, turn, change
color and size as they age, and vanish when their lives end, for fire, smoke, sparks, dust and
fireworks. An emitter keeps no time of its own: the game advances it, so it stops when the game
pauses, and plays the same every run. [Scenes](../scenes.md#particles) hold emitters as particles
nodes; a game makes emitters of its own with `graphics.new_particles`, for effects that come and
go, such as a burst where something breaks.

```lua
local wg = require("@wingine")
local dust = wg.graphics.new_particles({
    rate = 0, lifetime = { 0.3, 0.6 }, speed = { 20, 40 }, gravity = { 0, 60 }, drag = 2,
    scales = { 2, 0 }, colors = { "#d8c8a0", "#d8c8a000" },
})

function update(dt: number)
    if player.landed then
        dust:set_position(player.x, player.y)
        dust:emit(12)
    end
    dust:advance(dt)
end

function draw()
    wg.graphics.draw_scene(level)
    wg.graphics.draw_particles(dust)
end
```

### Particle settings

What an emitter sends out, and how its particles move and look, is the same in Luau and in scene
files. Ranges are `{ least, most }`, each particle getting a value between them at random as it
starts, or one number for every particle. Lists over a particle's life are spread evenly from its
start to its end, changing smoothly from each to the next.

| Setting | What it is | Default |
|---|---|---|
| `emitting` | Whether it sends particles out at its `rate`. Bursts, `emit`, send them out either way. | `true` |
| `rate` | Particles a second, while emitting. | `10` |
| `limit` | The most particles alive at once, from 1 to 100,000: while it has this many, it sends no more out. | `500` |
| `warmup` | Seconds it runs for as it first advances, before the time it's advanced by, so a fire is already burning when a scene starts. | `0` |
| `seed` | Where its randomness starts, a whole number. Without one, an emitter from `new_particles` has a seed by how many the game made before it, and a scene's by its path, so emitters alike look different, and the same every run. | |
| `lifetime` | Seconds a particle lives, a range above 0. | `1` |
| `speed` | How fast a particle starts, in units a second, a range. | `20` |
| `direction` | The way particles fly, in radians clockwise from right, as the emitter is turned: `-math.pi / 2` is up. | `0` |
| `spread` | How many radians wide the ways they fly are, centered on `direction`: 0 sends each the same way. | a full turn, every way |
| `gravity` | How much faster particles fly each second, `{ x, y }`: `{ 0, 98 }` falls. | `{ 0, 0 }` |
| `drag` | How quickly particles slow down: each second, they keep `e^-drag` of their speed, so at 1 about a third. | `0` |
| `angle` | How far a particle is turned as it starts, in radians, clockwise, a range. | `0` |
| `spin` | How fast a particle turns, in radians a second, clockwise, a range. | `0` |
| `scales` | A particle's sizes over its life, each 0 or more: times its sprite's size, or without one, its width in units. | `{ 1 }` |
| `colors` | A particle's colors over its life, multiplying its sprite's. Fading to a clear color fades it out. | `{ "#ffffff" }` |
| `blend` | How particles mix with what's under them: a [blend mode](#blend-modes). | `"normal"` |
| `attached` | Whether particles move with the emitter after they've left it, as a fountain's spray would. By default they stay where they were sent out, so a moving emitter leaves a trail. | `false` |

Particles start their lives as the emitter moves, so those sent out while it moved since it last
advanced are spread along the way it went, and a trail is even however fast it goes. Long steps
are split into steps of at most a sixtieth of a second, so particles move alike at any frame rate.
Starting particles takes its sines from [`exact`](exact.md)'s math, so a game advancing its
emitters by the same steps gets the same particles on every platform.

### Particles in a 3D view

An emitter in a [3D view](#3d-views) flies its particles in three dimensions, among the view's
meshes, which hide those behind them. Its settings are those above, read in 3D, and those below.
Its particles fly along the emitter's `+z`, as a spot light shines, so it has no `direction`, and
`spread` is half the angle of the cone they fly in about it: 0 sends them all along it, and pi
or more every way, as by default. `gravity` is `{ x, y, z }`, and a particle's `scales` are its
width in world units, its height as its sprite's shape makes it. They cast no shadows, and fade
into the view's fog as everything does.

| Setting | What it is | Default |
|---|---|---|
| `look` | What each particle is: `"billboard"`, its sprite or a square, facing the camera, turned by its angle; `"streak"`, the same stretched back along the way it's flying, from where it is, for sparks and rain; or `"mesh"`, its emitter's mesh, turned by its angle about an axis of its own. One with no mesh draws billboards. | `"billboard"` |
| `streak` | A streak's length, for each world unit a second it's flying, added to its width. | `0.02` |
| `lit` | Whether the view's light falls on its particles: billboards and streaks as billboards are, meshes as meshes. Unlit, they show their colors as they are, whatever lights them. | `false` |
| `glow` | How much of their own colors lit particles show whatever lights them, as a [mesh's](#graphicsdraw_mesh). | `"#000000"` |
| `bounce` | How much of its speed a particle keeps as it comes back off the plane it was sent out from, the plane through where the emitter was, square to its `+z`: chips knocked out of a floor land on it and bounce. `false`, as by default, passes through everything. | `false` |

Particles that are blended normally and never less than wholly opaque draw with the view's
meshes. The rest, those that fade or blend another way, draw after them, with the
[meshes drawn blended](#graphicsdraw_mesh): tested against what's nearer and hidden by it, but
hiding nothing, so what's behind shows through them. While any of them blend normally, they
all draw the farthest from the camera first, so a spark that adds light behind a pane of glass
shows through it. Those that add or screen fade to nothing in fog, and those that multiply to
white, so a spark far off adds nothing rather than the fog's color.

```lua
local sparks = wg.graphics.new_particles({
    look = "streak", rate = 0, lifetime = { 0.1, 0.3 }, speed = { 4, 10 }, spread = 1.1,
    gravity = { 0, -6, 0 }, drag = 4, scales = { 0.02, 0 }, colors = { "#fff0c0" }, blend = "add",
})

function update(dt: number)
    if hit then
        -- Out of the surface: an emitter's `+z` along its way out.
        sparks:set_position(hit.point)
        sparks:set_orientation(math.atan2(hit.normal.x, hit.normal.z), -math.asin(hit.normal.y))
        sparks:emit(6)
    end
    sparks:advance(dt)
end

function draw()
    wg.graphics.begin_3d(view)
    -- ... the world's meshes ...
    wg.graphics.draw_particles(sparks)
end
```

### `graphics.new_particles`

```lua
wg.graphics.new_particles(settings: ParticleSettings?, sprite: Sprite?): Particles
wg.graphics.new_particles(settings: ParticleSettings3d, shown: (Sprite | Mesh)?): Particles3d
```

Returns an emitter with `settings`, at the origin, with no particles yet. Each particle shows
`sprite`, centered on where it is, or without one, a white square. Settings that say how its
particles `look`, or give `gravity` three numbers, make one for a 3D view, whose particles show a
sprite, or are a mesh. It works anywhere, and fails on a setting there isn't, or one out of range,
saying which.

### `graphics.draw_particles`

```lua
wg.graphics.draw_particles(particles: Particles | Particles3d)
```

Draws the emitter's particles, oldest first, in its blend mode, then goes back to the mode drawing
was in; in a 3D view, they're drawn as [Particles in a 3D view](#particles-in-a-3d-view) says. With a [camera](#graphicsset_camera) set, particles are in the world, as everything else
drawn is. A 3D emitter's draw in the [3D view](#3d-views) begun last, and a 2D one's can't: drawing
either where the other goes is an error saying so.

### `Particles`

#### `particles:emit`

```lua
particles:emit(count: number)
```

Sends `count` particles out at once from where the emitter is, emitting or not, as many as its
`limit` leaves room for.

#### `particles:advance`

```lua
particles:advance(dt: number)
```

Moves its particles on by `dt` seconds, ending those whose lives are over, and sends new ones out
at its rate while it's emitting. The first time it advances, it first runs its `warmup`.

#### `particles:count`

```lua
particles:count(): number
```

Returns how many particles are alive, so a game knows when an effect is over.

#### `particles:clear`

```lua
particles:clear()
```

Ends every particle's life at once.

#### `particles:is_emitting`

```lua
particles:is_emitting(): boolean
```

Returns whether it sends particles out at its rate.

#### `particles:set_emitting`

```lua
particles:set_emitting(emitting: boolean)
```

Starts or stops sending particles out at its rate. Those it sent live out their lives, so a fire
put out dies down.

#### `particles:position`

```lua
particles:position(): (number, number)
```

Returns where it sends particles out from.

#### `particles:set_position`

```lua
particles:set_position(x: number, y: number)
```

Moves where it sends particles out from. Particles it sends out as it moves are spread along the
way, the next time it advances.

#### `particles:set_rotation`

```lua
particles:set_rotation(angle: number)
```

Turns it, in radians, clockwise, which turns the way its particles fly, how they start turned,
and the rect they start in.

#### `particles:set_spawn_size`

```lua
particles:set_spawn_size(width: number, height: number)
```

Sets the full width and height of the rect new particles start in, each from a random point of
it. The rect is centered on the emitter and turns with it. Each must be finite and nonnegative,
and a zero one makes it a line. By default both are zero and particles start at a point.

```lua
-- Confetti from a cannon's mouth, 10 pixels across, turned toward the middle of the stage.
confetti:set_spawn_size(10, 0)
confetti:set_position(28, FLOOR)
confetti:set_rotation(0.35)
confetti:emit(12)
```

#### `particles:settings`

```lua
particles:settings(): ParticleSettings
```

Returns its settings, every one of them, its colors as hex strings with their alpha.

#### `particles:set_settings`

```lua
particles:set_settings(settings: ParticleSettings)
```

Changes the settings `settings` has, keeping the rest and the particles it has, which look and
move as the new settings say. It fails, changing nothing, as `new_particles` would.

```lua
-- A rocket's exhaust grows with its thrust.
exhaust:set_settings({ rate = 20 + 80 * thrust, speed = { 30, 30 + 60 * thrust } })
```

#### `particles:set_sprite`

```lua
particles:set_sprite(sprite: Sprite?)
```

Changes what its particles show, or with `nil`, white squares.

### `Particles3d`

An emitter for a 3D view, from `new_particles` with settings that say how its particles `look`,
or give `gravity` three numbers.
It has `emit`, `advance`, `count`, `clear`, `is_emitting`, `set_emitting`, `settings`,
`set_settings` and `set_sprite`, as a 2D one's, with [3D settings](#particles-in-a-3d-view), and:

#### `particles3d:position`

```lua
particles3d:position(): vector
```

Returns where it sends particles out from.

#### `particles3d:set_position`

```lua
particles3d:set_position(position: vector)
```

Moves where it sends particles out from. Particles it sends out as it moves are spread along the
way, the next time it advances.

#### `particles3d:set_orientation`

```lua
particles3d:set_orientation(yaw: number, pitch: number?, roll: number?)
```

Turns it, as a node in a view turns: rolled, then pitched, then turned about `y`. Its particles
fly along its `+z`, so a yaw of `atan2(x, z)` and a pitch of `-asin(y)` send them along the way
`x`, `y`, `z`, of length 1.

#### `particles3d:set_spawn_size`

```lua
particles3d:set_spawn_size(size: vector)
```

Sets the full width, height and depth of the box new particles start in, as a 2D emitter's
[`set_spawn_size`](#particlesset_spawn_size) sets its rect. The box is centered on the emitter
and turns with it. Each dimension must be finite and nonnegative. A zero dimension
makes the box flat on that axis. By default all three are zero and particles start at a point.

#### `particles3d:set_mesh`

```lua
particles3d:set_mesh(mesh: Mesh?)
```

Changes the mesh its particles are when they look like one.

## Text

The engine has one font built in: a pixel font of printable ASCII, the ellipsis (`…`) and en and
em dashes (`–`, `—`), with capitals 7 pixels tall and lines 10 pixels apart. Games load fonts of
their own too: bitmap fonts, their glyphs drawn in a PNG, and TrueType and OpenType fonts, whose
glyphs are rasterized the first time text needs them, so a font of thousands of characters costs
only those drawn. Characters a font lacks draw as its `?`. Measured widths run to the edge of the
last letter's ink, so text centers exactly. The [lettering example](../../examples/lettering)
shows each kind.

### `graphics.default_font`

```lua
wg.graphics.default_font(): Font
```

Returns the built-in pixel font.

### `graphics.load_font`

```lua
wg.graphics.load_font(path: string, settings: FontSettings?): Font
```

Loads a font. Without `settings`, `path` is a [font file](#font-files), `*.font.luau`, which
describes a bitmap font or a TrueType or OpenType font at a size, as a scene's text nodes name
them. With `settings`, `path` is a `.ttf` or `.otf` file, drawn as they say:

- `size`, required: how many pixels its em is, as CSS's `font-size` counts them. A pixel font made
  as a TrueType font is drawn at the size it was made for, or a whole number of times it, to fit
  its pixels.
- `smooth`: whether pixels its outlines partly cover are partly opaque, as text usually is, or
  each opaque or clear, whichever is nearer, so a pixel font stays crisp. By default, true.

Each file is read once: loading it again, even at another size, reuses it. Fonts load while the
game loads and updates, not in `draw`.

```lua
local wg = require("@wingine")
local title = wg.graphics.load_font("fonts/title.font.luau")
local body = wg.graphics.load_font("fonts/Hack-Regular.ttf", { size = 13 })

function draw()
    wg.graphics.draw_text(title, "The Stone Shrine", 8, 8, "#f2c14e")
    wg.graphics.draw_text(body, "Ελληνικά, Кириллица", 8, 32, "#ffffff")
end
```

TrueType and OpenType glyphs go where the pen is, rounded to whole pixels, with their baselines on
a whole pixel, and pairs of letters are kerned by the font's `kern` table. Text in them is drawn at
the canvas's pixels, so a game whose fixed resolution is scaled up draws it scaled up too: draw at
the window's resolution for text as sharp as the screen.

### Font files

A font file, `*.font.luau` by convention, is plain data as a scene file is: Luau that returns a
table, with no calls or variables. Its paths are from the font file's own folder. A bitmap font's
glyphs are drawn in a PNG divided into cells, as a sprite sheet is:

```lua
return {
    format = 4,
    image = "title.png",
    cell = { 14, 14 },
    characters = {
        "ABCDEFGHIJKLMNOP",
        "QRSTUVWXYZ",
        "abcdefghijklmnop",
        "qrstuvwxyz",
        "0123456789",
        ".,!?'-:&éöñ",
    },
    space = 5,
}
```

- `image`: the PNG.
- `cell`: each cell's width and height, `{ width, height }`, counting from its top-left corner.
- `characters`: which character each cell draws, a string for each row of cells, or one string
  read cell by cell, on to the next row at the image's right edge. A space skips a cell.
- `spacing`: the texels of space after each glyph, 1 by default.
- `space`: how far a space moves the pen, half a cell by default (rounded up), or a whole cell and
  its `spacing` if `monospace`.
- `line_height`: from the top of one line to the top of the next, a cell's height and 1 by
  default.
- `monospace`: true keeps every glyph a whole cell wide. By default, each is as wide as its ink,
  from the leftmost column of its cell with anything in it to the rightmost, so `i` is narrower
  than `m`.

Each glyph is drawn with the top of its cell at the top of the line, so letters line up as
they're drawn in their cells: draw every baseline on the same row of its cell. Glyphs keep the
image's colors, and text's color tints them, so white glyphs take any color. A cell listed with
nothing in it is an error, as is a character past the image's cells or listed twice.

A TrueType or OpenType font file names the font and how it's drawn, as `graphics.load_font`'s
`settings` do:

```lua
return {
    format = 4,
    file = "Hack-Regular.ttf",
    size = 13,
    smooth = false,
}
```

### `Font`

#### `font:scaled`

```lua
font:scaled(scale: number): Font
```

Returns the font drawn `scale` times as large, such as for a title. Whole numbers keep a pixel
font crisp. A TrueType or OpenType font is rasterized again at the new size, so it stays sharp at
any. `scale` must be above 0.

#### `font:measure`

```lua
font:measure(text: string): (number, number)
```

Returns the width and height of `text`, drawn without wrapping. The width runs to the right edge
of the ink on the longest line; the height is a whole number of lines. To center text:

```lua
local width, height = font:measure("Game over")
local canvas_width, canvas_height = wg.graphics.size()
wg.graphics.draw_text(font, "Game over", (canvas_width - width) / 2, (canvas_height - height) / 2, "#ffffff")
```

#### `font:line_height`

```lua
font:line_height(): number
```

Returns the distance from one line of text to the next.

#### `font:layout`

```lua
font:layout(text: string, max_width: number?): TextLayout
```

Lays `text` out once, to draw with [`graphics.draw_text_layout`](#graphicsdraw_text_layout). With
`max_width`, lines wrap between words to fit it, and a word too long for a line of its own breaks
between letters. `"\n"` always starts a new line.

#### `font:wrap`

```lua
font:wrap(text: string, max_width: number): { string }
```

Returns the lines [`font:layout`](#fontlayout) breaks `text` into to fit `max_width`, as strings,
for a game that draws each line itself: farther apart than the font's own line height, each in a
color of its own, or with something at the end of the first. A line leaves out the spaces it was
broken at, and the `"\n"` that ended it, and keeps everything else, so text that fits comes back
as its lines.

```lua
-- A note in a panel, its lines 3 pixels farther apart than the font spaces them.
local spacing = font:line_height() + 3
for index, line in font:wrap(note, panel.width - 8) do
    wg.graphics.draw_text(font, line, panel.x + 4, panel.y + 4 + (index - 1) * spacing, "#ffffff")
end
```

### `TextLayout`

#### `layout:size`

```lua
layout:size(): (number, number)
```

Returns the width and height the text takes up, measured as [`font:measure`](#fontmeasure)
measures.

#### `layout:glyph_count`

```lua
layout:glyph_count(): number
```

Returns how many glyphs there are to draw. Spaces and line breaks don't count, so revealing one
glyph at a time never pauses on a space.

#### `layout:line_count`

```lua
layout:line_count(): number
```

Returns how many lines the text takes.

## 3D views

A 3D view shows meshes, and sprites standing among them, in a 3D world, on all or part of the
canvas. It takes its place among what's drawn in 2D: what's drawn before it is under it, and what's
drawn after it, such as a HUD, is over it. Within a view, nearer things hide farther ones, whatever
order they're drawn in. A view renders at the canvas's resolution, so with a fixed
[`resolution`](../project-structure.md#resolution) it has the same large pixels as the rest of the
game, or finer ones at a [`density`](../project-structure.md#density) above 1.

3D positions are Luau's vectors, made with `vector.create(x, y, z)`, which add, subtract and
scale with `+`, `-` and `*`. Coordinates are right-handed with `y` up: looking along `-z`, `x` points
right and `z` toward the camera. A world unit is whatever the game makes it; a tile or a crate is
a good size for 1. Angles in 3D are radians, and positive angles turn counter-clockwise about
their axis, seen from its positive end.

```lua
local wg = require("@wingine")
local crate = wg.graphics.new_cube(1)
local ground = wg.graphics.new_plane(6, 6)
local hero = wg.graphics.load_sprite_sheet("tiles.png", 16, 16):sprite(27, 0)
local font = wg.graphics.default_font()

local view = {
    camera = { position = vector.create(0, 4, 6), target = vector.create(0, 0.5, 0) },
}

function draw()
    wg.graphics.clear("#8cc4e8")
    wg.graphics.begin_3d(view)
    wg.graphics.draw_mesh(ground, vector.zero, { tint = "#4f8a3c" })
    wg.graphics.draw_mesh(crate, vector.create(0, 0.5, 0), { yaw = 0.3, tint = "#b07a48" })
    wg.graphics.draw_billboard(hero, vector.create(1.5, 0, 0.5))
    -- Anything else drawn ends the view, and goes over it.
    wg.graphics.draw_text(font, "Crates: 1", 4, 4, "#ffffff")
end
```

### `graphics.begin_3d`

```lua
wg.graphics.begin_3d(view: View3d)
```

Begins a 3D view over what's been drawn so far. The meshes, models, billboards, text and particles
drawn in 3D after it go in it,
until anything else is drawn, which ends it and goes over it. Each view has its own depth: things
in one hide each other by how near they are, but a later view draws over an earlier one.

`view` is a table:

| Field | What it is |
|---|---|
| `camera` | The camera the view looks through: a table, below. |
| `rect` | Where on the canvas the view shows, a [`Rect`](README.md#rect). By default, the whole canvas. With a [camera](#graphicsset_camera) set, it's in world positions, as everything drawn is. |
| `lighting` | How the view is lit: a table, below. By default, the default sun and ambient light. |
| `fog` | What the view shows fades to with distance: a table, below. By default, nothing. |
| `sky` | What the view shows wherever nothing is drawn, which its fog fades into: a table, below. By default, nothing: what was drawn before the view shows behind it. |

The camera's table:

| Field | What it is |
|---|---|
| `position` | Where the camera is, a vector. |
| `target` | The point it looks at, a vector, which shows in the middle of the view. |
| `up` | Which way is up the view, as near as it can be: a vector, `+y` by default. Looking straight down, up the view is `-z`, and looking straight up, `+z`. |
| `fov` | With perspective, where farther things look smaller: the angle the view takes in from its bottom edge to its top, in radians. By default, 0.8, about 46 degrees. |
| `height` | Without perspective, where things look the same size however far away they are, as in isometric games: how many world units the view shows from its bottom edge to its top. A camera has a `fov` or a `height`, not both. |
| `near`, `far` | How near to the camera and how far from it things show, by default 0.1 and 1000 world units. Depth is told apart more finely the closer they are to each other. |

The lighting's table:

| Field | What it is |
|---|---|
| `direction` | The way the sun's light goes, a vector of any length. By default, `vector.create(-0.3, -1, -0.5)`: down from above, a little to the right and in front. |
| `color` | The sun's light, a [`Color`](README.md#color), on surfaces facing it, and less on those turned partly away. By default, `"#cccccc"`. |
| `ambient` | The light on every surface, even those facing away from the sun. By default, `"#808080"`. |
| `shadows` | How the sun casts [shadows](#the-suns-shadows): a table of a `reach` and, optionally, a `darkness`. By default, the sun casts none. |
| `highlights` | How light past white shows: a table of a `most` and, optionally, a `knee`, below. By default, light stops at white. |
| `lights` | Lights at places in the view, such as lamps and torches: a list of tables, below. By default, none. |

White light shows a surface as it is, and all of a view's light together lights it no brighter
than that, unless the view has [highlights](#highlights). For no shading at all, light
everything with ambient light alone: `{ color = "#000000", ambient = "#ffffff" }`.

#### Lights

Each of the `lights` is a table:

| Field | What it is |
|---|---|
| `position` | Where the light is, a vector. Every light has one. |
| `color` | Its light, a [`Color`](README.md#color), on a surface at its place facing it squarely. By default, white. |
| `range` | How far it reaches, in world units, above 0. By default, 5. |
| `energy` | How many times its color it gives, 0 or more: over 1 keeps it bright farther out. By default, 1. |
| `cone` | Half the angle of a spot light's cone, in radians, above 0 and up to pi. Without one, it's a point light, shining every way. |
| `direction` | The way a spot light shines, a vector of any length. A light with a `cone` must have one. |
| `edge` | The part of the cone, from its rim inward, across which a spot light fades, from 0, a hard rim, to 1. By default, 0. Only a light with a `cone` has one. |
| `shadows` | Whether the view's meshes and models in its way shade what's behind them. By default, `false`. |
| `bounds` | The box it lights within, faces and all, if it keeps to one: six numbers, its least corner and then its most, `{ x0, y0, z0, x1, y1, z1 }`, in the world's coordinates, each less than the other every way. By default, none. |

A light's level at a surface is `energy * (1 - distance / range)`: it falls off in a straight
line, to nothing at its range. A spot light's level is nothing outside its cone, and across the
cone's `edge` it fades to nothing at the rim, by the cosine of the angle from the way it shines.
A light that keeps to a box lights nothing outside it, whatever its range: nothing fades at its
faces.
The surface gets the light's `color` times that level, and less of it the more it's turned away
from the light, as of the sun's. So a view lights a surface by its ambient light, the sun's by how
squarely the surface faces it, and each light's the same way, added together.

```lua
-- A dark room: a lamp on the wall, and a spot light over the middle of the floor.
wg.graphics.begin_3d({
    camera = camera,
    lighting = {
        color = "#000000",
        ambient = "#101018",
        lights = {
            { position = vector.create(4, 3.5, -2), color = "#ffd9a0", range = 8 },
            {
                position = vector.create(0, 3, 0),
                direction = vector.create(0, -1, 0),
                cone = 0.5,
                range = 6,
            },
        },
    },
})
```

A surface whose normal is zero faces nothing, so it gets nothing from lights, as from the sun.

A view is lit by 32 lights at once. Lights that reach nothing its camera sees don't count toward
them, nor those whose box is wholly out of what it sees; of the rest, the 32 nearest the camera
light the view. Any more are left out: the engine logs a warning the first time, and
[`graphics.frame_stats`](#graphicsframe_stats) counts them as `lights_left_out`.

A light without `shadows` shines through a wall onto what's behind it, unless it keeps to a box
that the wall is the side of: a box round a room, its faces inside the room's walls, floor and
ceiling, keeps the room's light in it for nothing, where shadows take maps. Faces of the box
are included with a small allowance for floating-point roundoff, so a wall or ceiling exactly
on a face stays lit as the camera moves, including in translated or turned rooms.

```lua
-- A lamp in a room 8 wide and 4 high, whose walls are a metre thick: it lights the room, and
-- nothing through its walls, its floor or its ceiling.
{ position = vector.create(4, 3.5, 4), range = 6, bounds = { 0.25, -0.25, 0.25, 7.75, 4.25, 7.75 } }
```

#### Shadows

With `shadows`, the view's meshes and models shade what's behind them from the light, billboards
too. The shadows have hard
edges: a place is in one or it isn't. Some things cast none: billboards, which face the camera,
not the light; the pixels of a mesh's sprite less than half opaque, which aren't drawn either; a
mesh or model drawn with [`casts_shadow`](#graphicsdraw_mesh) `false`, or with a `blend`; and
anything nearer the light than 0.002 of its range. A light inside a mesh, such as a lamp's bulb,
is shaded by it all round, so draw that one with `casts_shadow = false`. The sun casts no
shadows unless the view's lighting [says so](#the-suns-shadows).

```lua
-- A lamp whose light stops at the crate, but not at its own bulb, which it's inside.
wg.graphics.begin_3d({
    camera = camera,
    lighting = {
        color = "#000000",
        ambient = "#101018",
        lights = { { position = lamp, color = "#ffd9a0", range = 8, shadows = true } },
    },
})
wg.graphics.draw_mesh(ground, vector.zero)
wg.graphics.draw_mesh(crate, vector.create(1, 0.5, 0))
wg.graphics.draw_mesh(bulb, lamp, { casts_shadow = false })
```

A light with shadows draws the view's meshes that cast them again, from where it is, into shadow
maps, each 512 pixels square: one map for a spot light whose `cone` is no more than a sixth of a
turn (60 degrees, about 1.05 radians), and six for any other light, a point light or a wider spot
light. A view has 24 shadow maps, which the lights nearest its camera take first. A light there
are none left for lights the view without shadows: the engine logs a warning the first time, and
[`graphics.frame_stats`](#graphicsframe_stats) counts such lights as `shadows_left_out`, and the
maps taken as `shadow_maps`.

A shadow map draws only the meshes, and the parts of models, that could shade something from its
light: those whose box, placed as it's drawn, reaches into what the map sees, no farther from
the light than its `range`. So a lamp's shadows cost what stands round the lamp, not the whole
view: four lamps in four rooms each draw their own room, not the house. Nothing that shows
changes, since what's left out would have shaded only what the light doesn't reach. A light's
`bounds` don't come into it: a mesh outside them, between them and the light, still shades what's
inside. A sun's map draws every mesh a [native library](native.md#meshoptions) drew `in_sight`
that casts shadows, untested, leaving the GPU to leave out those outside it, which costs less
than testing each. `frame_stats` counts the meshes drawn into the maps as `shadow_meshes`.

#### The sun's shadows

With `shadows` in its lighting, a view's sun casts shadows too: out of doors, the ones a world
has.

| Field | What it is |
|---|---|
| `reach` | How far from the point the camera looks at, its `target`, shadows fall, fading out over the last tenth, in world units, above 0. Every sun's shadows have one. |
| `darkness` | How much of the sun's light a shadow takes, from 0, none of it, to 1, all of it. By default, 1. |

What casts a shadow from a light casts one from the sun, and what casts none there casts none
here. A place in shadow gets `1 - darkness` of the sun's light, and all of the view's ambient
light and its lights', so with ambient light a shadow is never black, and a `darkness` under 1
leaves it some of the sun besides.

```lua
-- A yard in the afternoon: everything within 30 units of what the camera looks at has a shadow.
wg.graphics.begin_3d({
    camera = camera,
    lighting = {
        direction = vector.create(-0.4, -1, -0.6),
        color = "#fff4e0",
        ambient = "#7080a0",
        shadows = { reach = 30 },
    },
})
```

The shadows are in one map of the sun's own, 2048 pixels square, which looks along the sunlight
at everything within `reach` of the camera's `target`. So:

- **Nothing farther than `reach` from the camera's target is shaded.** The shadows fade out over
  the last tenth of the reach, so they end without a line across the ground, but reach past what
  the view shows, or as far as its [fog](#fog), for none to fade in sight.
- **The camera's target is where they're round.** How far it is from the camera changes nothing
  the camera shows, so look at the point the shadows are wanted round. A camera behind a player,
  looking at them, has them round the player. A first-person camera looks at a point about half
  the reach ahead, rather than one just in front of it, so that little of the map is behind it:

  ```lua
  -- Looking where the player faces, with the sun's shadows reaching out ahead of them.
  camera.position = eye
  camera.target = eye + facing * (REACH / 2)
  ```
- **What's up the sunlight from there still casts**, however far up it is: a tower outside the
  reach shades the ground inside it.
- **The shorter the reach, the finer the shadows.** Their edges are hard, and stepped by the
  map's pixels, each `2 * reach / 2042` world units wide: 0.03 for a reach of 30, and 0.1 for a
  reach of 100.
- **Shadows keep still as the camera moves.** The map moves with the camera's target only by
  whole pixels of its own, so a shadow's edge doesn't crawl over the ground as the camera pans.

A sun that gives no light, a black `color`, casts no shadows, and neither do shadows with a
`darkness` of 0. A view whose sun casts shadows draws its meshes that cast them once more, along
the sunlight, which [`graphics.frame_stats`](#graphicsframe_stats) counts as one of its
`shadow_maps`. The map is beside the 24 that lights share, and takes none of them. Like a light's,
it leaves out what couldn't shade anything in it: the meshes wholly beside the box the shadows
fall in, or down the sunlight past it.

#### Fog

The fog's table:

| Field | What it is |
|---|---|
| `color` | What things fade to, a [`Color`](README.md#color). By default, white. |
| `near` | How far from the camera fog begins, in world units, 0 or more. By default, 0. |
| `far` | How far from the camera there's nothing but fog, in world units, more than `near`. Every fog has one. |

In fog, what a view shows fades to the fog's color with its distance from the camera, in a
straight line: none of it nearer than `near`, `(distance - near) / (far - near)` of it between,
and nothing else at `far` and beyond. Meshes, models and billboards fade alike, after they're
lit and shaded. The distance is from where the camera is, so turning the camera fogs nothing
more or less; under an orthographic camera, with a `height`, it's how far ahead of the camera a
place is.

A view without a `sky` draws no background: what's behind its meshes is what was drawn before
it, or what [`graphics.clear`](#graphicsclear) filled the canvas with. So clear to the fog's
color, and the far side of a world fades into what's behind it, and what comes and goes past
`far`, such as parts of a world loaded around the player, can't be seen to.

```lua
-- Dusk: the ground fades into the sky from 24 units off, and is gone at 48.
local wg = require("@wingine")
local SKY = wg.graphics.color("#10141f")

function draw()
    wg.graphics.clear(SKY)
    wg.graphics.begin_3d({ camera = camera, fog = { color = SKY, near = 24, far = 48 } })
    wg.graphics.draw_mesh(ground, vector.zero)
end
```

A light none of whose reach is nearer the camera than the fog's `far` lights nothing that
shows. It isn't one of the view's 32 lights, takes no shadow maps, and isn't counted as left
out.

#### Sky

The sky's table:

| Field | What it is |
|---|---|
| `horizon` | Its color level with the camera, a [`Color`](README.md#color). By default, black. |
| `zenith` | Its color straight up, and from `band` up. By default, the horizon's. |
| `ground` | Its color straight down, and from `band` down. By default, the horizon's. |
| `band` | How far up and down from the horizon, in radians, it becomes the zenith's color and the ground's: above 0. Past a quarter turn is a quarter turn, which it is by default. |

A sky is what a view shows wherever nothing is drawn, all round the camera, as though infinitely
far off: it turns as the camera turns and never comes nearer. Each pixel of it is a color by the
height of the way the camera looks through it: the horizon's level, becoming the zenith's or the
ground's in a straight line in the way's height, to `band` radians up or down and past it,
mixed in linear light. The horizon is level with the camera, not the middle of the view, so
looking up moves it down the view. An orthographic camera looks the same way through every
pixel, so its sky is one color. Colors' alphas are ignored: a sky is opaque.

It's behind everything in its view, and covers what was drawn on the canvas before the view, in
its `rect`; a view with a sky and nothing drawn in it still shows the sky. The view's fog fades
into it: what's far fades into the sky the way it's seen from the camera, so at `far` and past it
a thing is the very sky that would show there without it, above the horizon or below it, and the
fog's `color` goes unused. Particles that blend normally fade into it too.

A sky lights nothing, and nothing lights it: it isn't the sun or the ambient light, and takes
none of the view's lights or shadow maps. It's a draw call of its own, worked out only for the
pixels nothing in the view hides.

```lua
-- Dusk under a great vault: dark overhead, a lit haze at the horizon, and the ground fading
-- into it from 24 units off.
wg.graphics.begin_3d({
    camera = camera,
    fog = { near = 24, far = 48 },
    sky = { zenith = "#05060a", horizon = "#3a2f25", ground = "#0e0b09", band = 0.5 },
})
wg.graphics.draw_mesh(ground, vector.zero)
```

#### Glow

Meshes, models and billboards can glow: show a color whatever lights them, or doesn't, such as a
window lit from inside, a screen, or a candle's flame. A model's parts give off what their
file's materials emit ([`load_model`](#graphicsload_model)); and anything drawn with a `glow`
([`draw_mesh`](#graphicsdraw_mesh), [`draw_model`](#graphicsdraw_model),
[`draw_billboard`](#graphicsdraw_billboard)) shows that much of its own colors, as if lit: white
as full light would show them, grey half as much, black, as by default, none. Either adds to the
light that falls on it, and what's shown stops at white, as light does, so nothing is brighter.
Glow isn't light: it lights nothing round it and casts nothing, it isn't shaded, and none of it
counts toward the view's 32 lights. It fades into fog as anything does.

```lua
-- A sign that reads in the dark, and the lamp over it, which lights what's under it.
wg.graphics.draw_model(sign, vector.create(0, 3, -4), { glow = "#ffffff" })
wg.graphics.draw_mesh(bulb, lamp, { casts_shadow = false, glow = "#ffffff" })
```

#### Highlights

All of a view's light together lights a surface no brighter than white does, so a surface shows
no brighter than its own color. Where the sun already lights a surface nearly that brightly, a
flash, a muzzle's or a blast's, shows little on it. A view's `highlights` let light past white:

| Field | What it is |
|---|---|
| `most` | How many times white the view's light can be on a surface, 1 or more. A surface then shows up to that many times its color. |
| `knee` | How bright a channel of what the view shows can be before it eases toward white, from 0 to below 1, in linear light, as light adds up: 0.8 is a channel of `e7`. By default, 0.8. |

What a pixel shows, lit, glowing and giving off light, is as it would be without highlights up
to `knee`, and past it, nearer white the brighter it is, without reaching it, so what's lit
brighter than white turns pale rather than flat. Each channel eases apart from the others, so a
bright orange turns yellow, then white, as fire does. In exchange, what showed as white shows a
little below it: `#f7f7f7`, with the knee at 0.8. Fog fades what's shown as it does
without highlights. The view's [sky](#sky) still stops at white, and so does what
[blends](#blend-modes) onto what the canvas holds, such as particles that add: each particle eases,
but those over each other add up to white at most.

```lua
-- A sunlit yard, where a blast's light, 3 times white, still shows on the sunlit ground.
wg.graphics.begin_3d({
    camera = camera,
    lighting = {
        direction = vector.create(-0.45, -1, 0.35),
        color = "#e8dcc8",
        ambient = "#6a7078",
        highlights = { most = 3 },
        lights = { { position = blast + vector.create(0, 3, 0), color = "#ffb060", range = 20, energy = 2.5 } },
    },
})
```

#### What's out of sight

A view leaves out the meshes, and the parts of models, that couldn't show in it, so a game can
draw a whole town or a city's streets and pay only for what's in sight. One is left out when the
box its corners take up, placed as it's drawn, is wholly outside what the camera sees: to the left
or right of the view, above or below it, nearer than the camera's `near` or farther than its
`far`. In a view with a [sky](#sky), one wholly past the fog's `far` is left out too, since it would
show as the very sky that shows without it. Without a sky, fog shows over what was drawn before
the view, so what's past it is kept. A model wholly in sight or wholly out of it is tested once,
and one partly in sight, part by part.

Nothing that shows changes: what's left out would have shown nothing. One that casts shadows
still shades what's in sight, from a light or the sun with `shadows`, since a shadow can fall in
sight from outside it: it's drawn into the view's shadow maps, and left out of the view itself.
A [billboard](#graphicsdraw_billboard) wholly out of sight is left out too, tested as the flat
quad it's drawn as, and so is each glyph of [3D text](#graphicsdraw_text_3d), so a game can draw a
city's crowds and pay little for those beside the camera, behind it or past the fog; they cast no
shadows to keep. Particles are drawn whatever. [`frame_stats`](#graphicsframe_stats) counts
what's left out as `out_of_sight`.

### `graphics.draw_mesh`

```lua
wg.graphics.draw_mesh(mesh: Mesh, position: vector, options: MeshOptions?)
```

Draws `mesh` in the 3D view begun last, with its origin at `position`. Drawing one when no view is
open, or after something else has ended it, is an error. `options` is a table that places and
colors it:

| Field | What it is |
|---|---|
| `yaw` | Radians to turn it about `y`, counter-clockwise seen from above. |
| `pitch` | Radians to turn it about `x`, counter-clockwise seen from `+x`. |
| `roll` | Radians to turn it about `z`, counter-clockwise seen from `+z`. |
| `scale` | How much to scale it: a number, along every axis, or a vector, along each. A negative scale mirrors it. |
| `axes` | Instead of `yaw`, `pitch`, `roll` and `scale`, which it can't be given with: the three vectors its `x`, `y` and `z` axes go to, as [`pose:placed`](#posing-a-node) and `model:node` give them, to draw it where a node is, turned as the node is. |
| `sprite` | The sprite it shows. A mesh's corners show points of the sprite from 0 to 1 across it, so each side of a [cube](#graphicsnew_cube) shows the whole sprite, unless it has a `tile`. By default, none: the mesh is white. |
| `tile` | How many world units apart its sprite repeats across each face, whatever the mesh's size and scale: see [tiling](#tiling). A number 0 or more: by default, 0, which shows the sprite as its corners say. |
| `tint` | A color its colors are multiplied by. By default, white. |
| `casts_shadow` | Whether it shades what's behind it from [lights with `shadows`](#shadows). By default, `true`. |
| `glow` | How much of its own colors it shows whatever lights it, a [`Color`](README.md#color): white, as full light would show them, black, as by default, none. See [glow](#glow). |
| `emission` | RGB light added to the mesh's shaded color independently of its sprite, vertex colors, tint and glow. Defaults to black. Opacity still comes from sprite, vertices and tint. |
| `blend` | How it blends with what's behind it, a [blend mode](#blend-modes)'s name, such as `"normal"`. By default, none: it's opaque. See below. |

The mesh is scaled, rolled, pitched and turned, in that order, about its origin, then moved to
`position`. Pixels of the sprite less than half opaque aren't drawn, so what's behind shows through
them, and the rest are drawn opaque, unless the mesh has a `blend`.

```lua
-- A crate turned the way the player last walked, showing planks, and a ball stretched tall.
wg.graphics.draw_mesh(crate, vector.create(2, 0.5, -1), { yaw = facing, sprite = planks })
wg.graphics.draw_mesh(ball, vector.create(0, 1, 0), { scale = vector.create(1, 2, 1), tint = "#e05040" })
```

With a `blend`, a mesh is as see-through as its colors say: its sprite's alpha, times its
corners' colors', times its tint's, with no pixel left out for being under half opaque. It's drawn
after the view's opaque meshes, whatever order it's drawn in: what's in front of it hides it, and
it hides nothing. While any mesh or particle in the view is blended `"normal"`, every blended
one is drawn the farthest from the camera first, by the middle of its box, so they show through
each other as they should; those that `"add"`, `"multiply"` or `"screen"` alone make the same
picture in any order. A blended mesh shows both its
sides, casts no shadow, and is lit, glows and fades into fog as an opaque one does.

```lua
-- A window's pane, a third as see-through as glass that isn't there, and a warning laid on
-- the floor that brightens what's under it.
wg.graphics.draw_mesh(pane, vector.create(0, 1.5, -4), { tint = "#a0c8e055", blend = "normal" })
wg.graphics.draw_mesh(tile, vector.create(3, 0.01, 2), { tint = "#ff404080", blend = "add" })
```

A mesh is ordered whole, by that one distance. Two see-through meshes that cross each other show
one wholly over the other; and a mesh seen through itself, such as a box or a ball, shows its far
side through its near one, in the order its triangles come. So make a pane a flat mesh, such as a
[plane](#graphicsnew_plane) turned to stand, not a thin box. Billboards and text never blend.

#### Tiling

A mesh drawn with a `tile` shows its sprite repeated every `tile` world units across each face,
however big the mesh is and however it's scaled, rather than once across it, so one sprite of
bricks or flagstones suits walls and floors of every size. Each corner of the mesh takes the axis
of the mesh nearest the way it faces, `x`, `y` or `z`, and shows the sprite on the other two,
measured along the mesh's own axes, turned as it is, from the world's origin: so blocks turned
the same way side by side, or one on another, show it running on with no seam where they meet.
Each face of a [box](#graphicsnew_cuboid) shows it upright seen from outside, as it would once
across it, and its top and a [plane](#graphicsnew_plane) with its top toward `-z`.

```lua
-- A wall of any length, its bricks half a world unit high wherever it stands.
wg.graphics.draw_mesh(block, vector.create(x, 1, 0), {
    scale = vector.create(length, 2, 0.5), sprite = bricks, tile = 1,
})
```

It suits meshes of flat faces at right angles: a [sphere](#graphicsnew_sphere) or a mesh of
slopes shows the sprite smeared where its corners face between axes. The sprite repeats whole, so
it should be one of a sheet's cells whose edges meet each other, or a texture of its own. A
[model](#models)'s parts show their textures as modelled, and never tile.

A view's meshes that are the same mesh, showing the same sprite sheet's texture, are drawn together
in one draw call wherever they're drawn among its others, so a view of many copies of a few meshes
takes a draw call for each kind. The kinds showing the same textures, drawn the same way, are drawn
one after another, so nothing is bound between their draw calls, which costs less than binding
each one's textures and corners of its own, as a town or a city of many models of a few textures
would. A mesh out of sight is left out, and takes none: see
[what's out of sight](#whats-out-of-sight).

### `graphics.draw_model`

```lua
wg.graphics.draw_model(model: Model, position: vector, options: ModelOptions?)
```

Draws each part of a [model](#models) in the 3D view begun last, as
[`draw_mesh`](#graphicsdraw_mesh) would, each placed where the model file puts it, and the whole
model placed by `position` and `options` as a mesh is. Its parts show their own sprites as
modelled and give off their file's materials' emission, whatever `options` say, so
`options.sprite`, `options.tile` and `options.emission` are errors. `options.tint` multiplies all
their colors,
`options.casts_shadow` is whether all of them cast shadows, `options.glow` how much of their
own colors all of them show whatever lights them, and `options.blend` how all of them blend, each
part ordered by where it is. Each part is a draw call of its own, unless it's
[out of sight](#whats-out-of-sight). Pass a [pose](#models) as `options.pose` to draw
the whole model in that pose. Omit it for the model's rest position.

```lua
local barrel = wg.graphics.load_model("models/barrel.glb")

-- In draw, in a view: a barrel standing on the tile at column, row, turned a little.
wg.graphics.draw_model(barrel, vector.create(column + 0.5, 0, row + 0.5), { yaw = 0.3 })
```

### `graphics.draw_model_part`

```lua
wg.graphics.draw_model_part(part: ModelPart, position: vector, options: ModelPartOptions?)
```

Draws one part from `model:parts()`. It takes the same position and options as
[`draw_model`](#graphicsdraw_model). Set `options.color` to replace the material's
base color. The mesh keeps its vertex colors and texture, and `options.tint` multiplies
the result. To hide a part, leave it out of the draw loop.

### `graphics.draw_billboard`

```lua
wg.graphics.draw_billboard(sprite: Sprite, position: vector, tint: Color?, width: number?, height: number?, glow: Color?)
```

Draws `sprite` standing upright in the 3D view begun last, with the middle of its bottom edge at
`position`, turned to face the camera across the ground, as characters do in 2.5D games: it stays
upright however far down the camera looks. It's `height` world units tall, 1 by default, and
`width` wide, by default as wide as its shape makes it at that height. A negative `width` mirrors
it, as [`sprite:flipped_x`](#spriteflipped_x) does.

A billboard is lit as the ground is, whichever way it faces, so it matches what it stands on. A
[light at a place](#lights) gives it its whole level wherever the light is from it,
since a billboard has no side to turn away. Meshes shade it from lights with `shadows`, but it
casts no shadow itself. It hides what's behind it as meshes do, its pixels less than half opaque
left out, and its colors are multiplied by `tint`, white by default. It shows `glow` of its own
colors whatever lights it, black, none, by default, as a mesh's [`glow`](#glow)
does. One wholly [out of sight](#whats-out-of-sight) is left out, as a mesh is. Drawing one when
no view is open is an error.

```lua
-- The player, a tile tall, facing the way they last walked.
local sprite = if player.facing == "left" then hero:flipped_x() else hero
wg.graphics.draw_billboard(sprite, player.position)
```

### `graphics.draw_text_3d`

```lua
wg.graphics.draw_text_3d(font: Font, text: string, position: vector, options: Text3dOptions?)
```

Draws `text` in `font` standing upright in the 3D view begun last, as a sign: turned to face the
camera across the ground as a [billboard](#graphicsdraw_billboard) is, with the middle of its
bottom edge at `position`. `"\n"` starts a new line. Each glyph is a billboard showing the font's
own texture, so the text is where it is in the view: it's hidden by what's in front of it, hides
what's behind it, and is smaller farther off. `options` is a table of any of:

| Field | What it is | Default |
|---|---|---|
| `height` | How far apart its lines are, in world units: a line's height. | 1 |
| `align` | Which of its ends, `"left"` or `"right"`, or its middle, `"center"`, is at `position`, which lines its lines up the same way. | `"center"` |
| `color` | What its glyphs' colors are multiplied by, as a billboard's tint. | White |
| `glow` | How much of its own colors it shows whatever lights it, as a billboard's. White shows it as it is, unshaded. | Black: none |

```lua
local wg = require("@wingine")
local font = wg.graphics.load_font("fonts/Hack-Regular.ttf", { size = 32 })

-- In draw, in a view: a sign over the well, lit by nothing but itself.
wg.graphics.draw_text_3d(font, "The old well", vector.create(2, 1.5, -3), {
    height = 0.3,
    color = "#f2c14e",
    glow = "#ffffff",
})
```

It's lit as billboards are, as the ground is, unless it glows. Like a billboard's, a glyph's pixels
less than half opaque aren't drawn, so text in a font drawn `smooth`, as TrueType fonts are by
default, loses the soft edges of its letters: draw it at a size whose pixels are small on screen,
or use a pixel font, which has none to lose. A font's pixels are a texel of its glyphs, so
loading one at a larger size makes sharper text, not larger.

### `graphics.project`

```lua
wg.graphics.project(view: View3d, point: vector): (number?, number?)
```

Returns where `point` shows on the canvas through `view`, in the coordinates its rect is in, or
nothing if it's nearer than the camera's near plane, such as behind the camera, or beyond its far
plane. Points to the sides of the view are outside its rect, but still placed. Labels over things
in a 3D view are drawn where it puts them:

```lua
local x, y = wg.graphics.project(view, player.position + vector.create(0, 1.2, 0))
if x and y then
    local width = font:measure(player.name)
    wg.graphics.draw_text(font, player.name, x - width / 2, y - 10, "#ffffff")
end
```

Works in `draw`, and while the game loads and in `update`, where a view without a rect fills the
whole canvas.

### `graphics.ray`

```lua
wg.graphics.ray(view: View3d, x: number, y: number): (vector, vector)
```

Returns the ray into `view` through `x`, `y` on the canvas: where it starts, on the camera's near
plane, and the way it goes, a vector of length 1. Everything that shows at that point lies along
it. To find the point on the ground, at height 0, under the mouse:

```lua
local mouse_x, mouse_y = wg.input.mouse_position()
if mouse_x and mouse_y then
    local origin, direction = wg.graphics.ray(view, mouse_x, mouse_y)
    if direction.y < 0 then
        pointed_at = origin + direction * (-origin.y / direction.y)
    end
end
```

Works when [`project`](#graphicsproject) does.

### `graphics.hit_box`

```lua
wg.graphics.hit_box(origin: vector, direction: vector, min: vector, max: vector): number?
```

Returns how far along the ray from `origin` going `direction` it enters the box between the
corners `min` and `max`, in lengths of `direction`, so in world units for a ray from
[`ray`](#graphicsray). It's 0 if the ray starts inside the box, and nothing if it misses. The
corners can be given either way round.

Picking what's under the mouse is by boxes: [`mesh:bounds`](#meshbounds) and
[`model:bounds`](#modelbounds) give a box around what's drawn, which moves with it, and the nearest
box the ray enters is what the mouse points at:

```lua
-- The prop under the mouse, the nearest one first, or nil.
local function pointed_prop()
    local x, y = wg.input.mouse_position()
    if x == nil or y == nil then
        return nil
    end
    local origin, direction = wg.graphics.ray(view, x, y)
    local nearest, nearest_distance = nil, math.huge
    for _, prop in props do
        local low, high = prop.model:bounds()
        local distance = wg.graphics.hit_box(origin, direction, low + prop.position, high + prop.position)
        if distance and distance < nearest_distance then
            nearest, nearest_distance = prop, distance
        end
    end
    return nearest
end
```

A box only moves with what's drawn: one turned or scaled needs a box turned or scaled to match, or
one big enough to hold it however it's turned. Works anywhere.

## Meshes

A mesh is triangles, uploaded to the GPU and drawn as many times as a game likes, in
[3D views](#3d-views). Meshes are made while the game loads and in `update`. A script's mesh keeps
the shape it was made in: only a [native library](native.md#context) moves a mesh's corners
(`Context::write_mesh`), for a shape that changes, as a flag's does, and every handle to the mesh
then shows it, scripts' among them.

### `graphics.new_cube`

```lua
wg.graphics.new_cube(size: number): Mesh
```

Returns a cube `size` along each side, centered on its origin. Each side shows the whole sprite it's
drawn with, upright seen from outside, and the top shows it with its top toward `-z`; drawn with a
[`tile`](#tiling), each shows it repeated that way instead, whatever the cube's size.

### `graphics.new_cuboid`

```lua
wg.graphics.new_cuboid(width: number, height: number, depth: number): Mesh
```

Returns a box `width` along `x`, `height` along `y` and `depth` along `z`, centered on its origin,
showing the sprite as a cube does: stretched across each side, or, drawn with a
[`tile`](#tiling), repeated at the same size on every side.

### `graphics.new_plane`

```lua
wg.graphics.new_plane(width: number, depth: number): Mesh
```

Returns a flat rectangle facing up, `width` along `x` and `depth` along `z`, centered on its origin,
showing the sprite once across it with its top toward `-z`, or drawn with a [`tile`](#tiling),
repeated across it, as a floor's flagstones are. It shows only from above.

### `graphics.new_sphere`

```lua
wg.graphics.new_sphere(radius: number, segments: number?, rings: number?): Mesh
```

Returns a sphere of `radius` about its origin, made of `segments` slices around it (16 by default,
from 3 to 512) and `rings` from top to bottom (8 by default, from 2 to 512). Fewer or more are made
the fewest or the most. The sprite wraps once around it, its left and right edges meeting at the
back, toward `-z`.

The sizes and radii of these shapes must be above 0, since a shape of a negative size would be
inside out.

### `graphics.new_mesh`

```lua
wg.graphics.new_mesh(data: MeshData): Mesh
```

Returns a mesh of the triangles `data` describes, a table of `vertices` and `indices`. Each vertex
is a table:

| Field | What it is |
|---|---|
| `position` | Where the corner is, a vector. |
| `normal` | Which way the surface faces there, for lighting: a vector of any length. By default, up. |
| `u`, `v` | Where on the sprite the corner shows, from 0 at its left and top to 1 at its right and bottom. By default, 0. |
| `color` | A color the sprite's colors are multiplied by there, and between corners, by a blend of theirs. By default, white. |

`indices` lists three vertices for each triangle, counting from 1, as Luau's tables do,
counter-clockwise seen from the side the triangle faces. Triangles show only from that side.

```lua
-- A floor of 1x1 tiles, each showing the whole sprite, alternately shaded.
local vertices, indices = {}, {}
for row = 0, 7 do
    for column = 0, 7 do
        local color = if (row + column) % 2 == 0 then "#ffffff" else "#d8d8d8"
        local x, z = column - 4, row - 4
        local first = #vertices
        table.insert(vertices, { position = vector.create(x, 0, z + 1), u = 0, v = 1, color = color })
        table.insert(vertices, { position = vector.create(x + 1, 0, z + 1), u = 1, v = 1, color = color })
        table.insert(vertices, { position = vector.create(x + 1, 0, z), u = 1, v = 0, color = color })
        table.insert(vertices, { position = vector.create(x, 0, z), u = 0, v = 0, color = color })
        for _, corner in { 1, 2, 3, 1, 3, 4 } do
            table.insert(indices, first + corner)
        end
    end
end
local floor = wg.graphics.new_mesh({ vertices = vertices, indices = indices })
```

An index that isn't one of the vertices, or a count of indices that isn't three for each triangle,
is an error.

### `Mesh`

#### `mesh:triangle_count`

```lua
mesh:triangle_count(): number
```

Returns how many triangles the mesh has.

#### `mesh:bounds`

```lua
mesh:bounds(): (vector?, vector?)
```

Returns the least and greatest corners of the box the mesh's vertices take up, around its origin,
or nothing if it has none. Add where it's drawn to place the box there, for
[`hit_box`](#graphicshit_box).

## Models

A model is meshes placed together, each showing a sprite or none, loaded from a model file made in
a 3D modelling program such as Blender. Models are drawn with [`draw_model`](#graphicsdraw_model).

`model:parts()` returns the model's drawable parts in file order. Cache that list when
loading a model. Each part has a node name (`part:node()`), a material name
(`part:material()`), and a material base color (`part:color()`, packed as `0xRRGGBBAA`).
Either name can be nil or shared with other parts. `part:has_binding()` tells whether
a pose can move that part with a node or its skin joints.
For picking, `part:hit_posed(pose, origin, direction)` returns the nearest
intersection with its posed boxes, or nil. Supply the ray in model space.
Use the wearer's pose for a garment, just as when drawing it.

`model:new_pose()` makes a pose at rest of the file's nodes, which every file has, skinned or
not: a part placed by a node moves whole with it, so a turret's barrel or a door of parts is
posed as a figure is. It returns nil only for a model of no file. `model:clips()` lists its
animation clips and `model:clip(name)` looks one up, returning nil if absent. Each clip has a
`name()` and a `duration()` in seconds. Sample a clip at a finite time with
`pose:sample(clip, seconds)`. Time clamps to the clip's ends. To loop, the game wraps its own
clock by the clip's duration if positive. `pose:reset()` restores the rest pose.
`pose:mix(other, amount)` changes the receiving pose towards the other, from 0 (unchanged) to 1.
`pose:copy()` returns a pose apart from it, as it is now.

```lua
-- A walk that takes over from standing as the figure speeds up, and a cheer that takes over
-- from whatever it was doing, over a quarter of a second.
pose:sample(idle, clock % idle:duration())
walking:sample(walk, clock % walk:duration())
pose:mix(walking, speed / TOP_SPEED)
if cheered_at then
    cheering:sample(cheer, clock - cheered_at)
    pose:mix(cheering, math.min((clock - cheered_at) / 0.25, 1))
end
```

To cross-fade from what a pose was doing when a clip started, `copy` it then, and mix from
the copy to the clip's pose as it plays, instead of from the pose sampled each frame.

`pose:mix(other, amount, from)` mixes only the node named `from` and the nodes in it, leaving
the rest as they were: an action of one part over the rest, such as holding something in one
hand while walking. It fails for a name the skeleton lacks.

```lua
-- Walking, with the right arm holding what it carries the whole time.
pose:sample(walk, clock % walk:duration())
holding:sample(hold, 0)
pose:mix(holding, 1, "arm-right")
```

A clip from another model's file poses this one by its nodes' names, as a garment is worn
(below): it turns each node as it turns its own, but moves and stretches each only by how far
it moves and stretches its own from where its file has it at rest, so a walk made for a tall
figure doesn't pull a short one's legs long. Nodes it doesn't name stay as they were.

### Posing a node

A pose can be bent a node at a time after a clip sets it, as to aim a head, twist a waist or
bend a leg to reach the ground. Nodes go by the file's names, the first of each name, in the
model's own space (before the draw's position, scale and turns). `pose:placed(name)` returns
where the node stands in this pose: its origin, then its `x`, `y` and `z` axes, scaled as it
is, or nothing if the skeleton has no node of that name. Given where the model is drawn and
how, `pose:placed(name, position, options)` returns where that puts the node in the world,
taking `position` and the `yaw`, `pitch`, `roll`, `scale` or `axes` of `options` as
[`draw_model`](#graphicsdraw_model) does. `model:node(name, position, options)` is the same of
the model as modelled. `pose:turn(name, axis, angle)` turns the node by `angle` radians about
the direction `axis`, counter-clockwise seen from where `axis` points, about the node's
origin, and `pose:shift(name, offset)` moves it by `offset`. The nodes inside it move with
it. Both fail for a name the skeleton lacks, and for an axis with no direction or a value
that isn't finite. Sampling, mixing or resetting the pose sets those nodes again, so turn and
shift after them, each frame.

```lua
-- The scarecrow above, swaying, with its chest lifted and its left forearm bent up about
-- its own `x` axis.
pose:sample(sway, 0.5)
pose:shift("chest", vector.create(0, 0.1, 0))
local _, across = pose:placed("forearm.L")
pose:turn("forearm.L", across, math.pi / 2)
```

To draw something where a node is, such as a tool in a hand, take where the node is in the
world and draw it there with `axes`:

```lua
local hand, x, y, z = pose:placed("hand.R", feet, { yaw = facing })
if hand then
    g.draw_model(torch, hand, { axes = { x, y, z } })
end
```

A garment in a separate file can use its wearer's pose. The engine matches joints by name. A
joint of the garment's own that the wearer lacks, such as a cape's or a sleeve's cuff, follows
the nearest joint above it that the wearer has, standing from it as the garment's file has
it; one with none above it stays at rest. To check the fit before drawing a garment, look up
each name from `garment:joints()` with `body:has_node(name)`. An unnamed joint, which no other
file could name, isn't among them, and follows its nearest named joint above it as any
unmatched joint does. A skinned mesh bends with the joints its vertices are weighted to. Other
meshes move with their placing node.

```lua
local g = require("@wingine").graphics
local body = g.load_model("models/scarecrow.glb")
local hat = g.load_model("models/scarecrow_hat.glb")
local sway = assert(body:clip("Sway"))
local pose = assert(body:new_pose())
local brim = hat:parts()[1]

-- In a 3D view, draw both files at the same position.
pose:sample(sway, 0.5)
g.draw_model(body, vector.zero, { pose = pose })
g.draw_model_part(brim, vector.zero, { pose = pose, color = "#ff00ff" })
```

Rust also exposes individual nodes at rest (`Model::node`), local node transforms
(`Pose::local` and `set_local`), and posed part boxes for picking
(`ModelPart::posed_boxes`). Its `Pose::node`, `turn` and `shift` are what Luau's `placed`,
`turn` and `shift` call.

### `graphics.load_model`

```lua
wg.graphics.load_model(path: string): Model
```

Loads the model file at `path`, relative to the game's folder: glTF 2.0, as a binary `.glb` or as a
`.gltf` with the files it names beside it. Each file is read once; loading it again returns the
same model. Works while the game loads and in `update`.

It reads the file's default scene: its
nodes, each placing a mesh by its transform, and their meshes' triangles, with their normals (flat
where the file has none), first texture coordinates and first vertex colors. Of each material, it
reads the base color, which multiplies its parts' vertex colors as a tint does, and its texture,
which must be a PNG; pixels of it less than half opaque aren't drawn, unless the material is
opaque. Where texture coordinates leave the texture, it
repeats, mirrors or stretches its edge as the texture's sampler says (repeating, by default), and
a texture's `KHR_texture_transform` moves its coordinates. A double-sided material shows from behind
too, lit as though it faced that way; the rest show only from the side their triangles face, as
meshes do. In Blender, a material is double-sided unless its Backface Culling is on. Parts that
share a mesh in the file share it on the GPU.

Models share textures. A file whose texture is stored the same, byte for byte, as one a model
loaded before stores it, and shown the same way, opaque or not and repeating the same, gets that
model's texture, without reading it again, while any model holds it. So a world exported as many
files with the same few textures, as Blender exports each with its own copy of every image it
shows, holds each texture once, and its parts that show one are drawn one after another (see
[`draw_mesh`](#graphicsdraw_mesh)).

A material's emission is what its parts [glow](#glow) with, whatever lights them: its
emissive color, times its emission texture, if it has one, which must be a PNG on the same
texture coordinates as its base color's, times its `KHR_materials_emissive_strength`. In
Blender, that's the Principled BSDF's Emission Color, its texture, and its Strength. Nothing is
brighter than white, so a strength over 1 makes a dim emission reach white and no further. A
part of a model that glows, such as a window's pane, is a material of its own.

A file's skins and animations are read too: each
skin's joints, the first four joints and weights of each vertex, and each animation's tracks of
translation, rotation and scale, stepped, linear or cubic splines. A skin's vertices may follow
256 of its joints at most; a skin of more, as a rig with bones that move nothing may be, keeps
only those its vertices follow. A skinned mesh is
where its joints have it at rest when drawn without a pose, wherever the file stores it:
Blender stores one apart from its joints when its armature isn't at the file's origin.

What it leaves out: morph targets, cameras,
lights and the rest of materials. A file whose meshes are points or lines, one with a JPEG texture,
one whose emission texture is on other coordinates than its base color's, and one that needs an
extension the engine doesn't read, such as Draco or meshopt compression, are errors, saying what
to export differently. A file with a lamp in it is none: Blender says such a file needs
`KHR_lights_punctual`, and it's read without its lights, as it would be if it only used them.

From Blender, export glTF 2.0 as a `.glb`, with the scene's units in metres, so a metre is a world
unit, and its axes converted, as they are by default, so Blender's up is `+y`. Put each model's
origin where it stands, such as the middle of its base. glTF's axes are the engine's: a model's
front, toward Blender's `-y`, faces `+z`.

An engine built without its `models` feature fails to load any.

### `Model`

#### `model:triangle_count`

```lua
model:triangle_count(): number
```

Returns how many triangles its parts have together.

#### `model:bounds`

```lua
model:bounds(pose: Pose?): (vector?, vector?)
```

Returns the least and greatest corners of the box its parts take up, placed in the model, or
nothing if they have no vertices. A model made to stand on its origin has its box's least `y` at 0.
Pass a pose for a conservative box enclosing its parts in that pose.

## Unloading

The engine keeps every image, font, model and scene file a game loads for as long as the game
runs, so each is read once however often it's loaded. A game that moves on from what it loaded,
as from one level to the next, would hold more and more.

### `graphics.unload`

```lua
wg.graphics.unload()
```

Forgets every image, font, model and scene file the game has loaded:
[sprite sheets](#graphicsload_sprite_sheet), [fonts](#graphicsload_font),
[models](#graphicsload_model), and the scenes, tilesets and images
[`scene.load`](scene.md#sceneload) read. Works at any time.

Nothing a game holds changes. A sprite, a font, a model or a scene's node still held works as it
did, and what it uses stays loaded; the rest is freed, each thing once nothing the game holds uses
it and Luau has collected what did. A file loaded again afterwards is read again, and is a copy
apart from any still held.

```lua
local level

local function enter(name: string)
    -- Let go of the last level's scene, then of what the engine kept for it.
    level = nil
    wg.graphics.unload()
    level = wg.scene.load(`levels/{name}.scene.luau`)
end
```

Unload between levels or screens, not every frame: what's loaded next is read from its files
again. Textures a game made itself ([`new_texture`](#graphicsnew_texture)), meshes and sounds
aren't kept by the engine, and are freed once the game lets go of them.
