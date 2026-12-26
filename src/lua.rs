//! Luau scripting: gameplay scripts in a sandboxed VM, with tasks that run over many frames.
//!
//! [`Scripts`] holds one Luau VM. A game registers Rust functions for scripts to call, loads its
//! script files, and starts script functions as tasks. A task is a coroutine that
//! [`Scripts::update`] resumes once a frame, or for one in a `wait`, once its time has passed, so a
//! script reads as a sequence of steps that can wait for time to pass or for something to happen,
//! without holding up the game:
//!
//! ```lua
//! local wg = require("@wingine")
//!
//! function open_gate()
//!     say("The gate creaks open…")  -- a game function that waits for the player
//!     wg.wait(0.5)
//!     remove_gate()
//! end
//! ```
//!
//! The engine's API is a module, not globals: `require("@wingine")` returns it, a table no file
//! holds, the same one for every script ([`Scripts::api`]). A game adds its own tables and
//! functions to it before loading its first script, when it's frozen; the Luau runtime adds
//! `graphics`, `input` and the rest. Requirers answer `@wingine` before looking at any `.luaurc`,
//! so an alias of the same name there, as a game gives its language server, is never followed.
//! Luau's own `print` and `require` are globals, as are functions a game makes globals with
//! [`Scripts::set_function`].
//!
//! The module holds these built-ins, and `print` is a global:
//!
//! - `wait(seconds)` pauses the task for `seconds` of game time. Without an argument, it waits
//!   for the next frame. A time that isn't a number fails the task, `nan` among them, as a wait
//!   on `nan` would never be over.
//! - `wait_until(condition)` pauses the task until `condition()` returns true, checking once a
//!   frame. Games use it to make their own functions wait, such as dialogue that waits for the
//!   player to close it.
//! - `spawn(f, ...)` starts `f(...)` as a separate task, running it right away until it first
//!   waits. If it fails, it stops like any other task: the caller carries on, and
//!   [`Scripts::update`] returns the error.
//! - `print(...)` logs its arguments at info level, with the target `lua`.
//! - `exact` is a table of math functions that give the same bits on every platform: `sin`,
//!   `cos`, `tan`, `asin`, `acos`, `atan`, `atan2`, `sinh`, `cosh`, `tanh`, `exp`, `log`,
//!   `log10` and `pow`, taking what `math`'s functions of the same names take. Those of `math`
//!   come from the C library Luau is built with, which rounds differently on different platforms,
//!   so a game whose state must play out the same everywhere, such as to replay inputs, uses
//!   these for it. They're written in Rust (the `libm` crate), and each call costs about five
//!   times what `math`'s does, which Luau calls without leaving the VM. The rest of Luau's
//!   arithmetic (`+`, `-`, `*`, `/`, `//`, `math.sqrt`, `math.floor` and the like) is exact under
//!   IEEE 754 on every platform; `x ^ y` uses the C library's `pow`, and `exact.pow` doesn't.
//! - `rect` is a table of functions of rectangles, tables `{ x, y, width, height }` such as
//!   `node:bounds()` returns: `rect.overlaps(a, b)`, whether `a` and `b` overlap, which those that
//!   only touch don't, and `rect.contains(r, x, y)`, whether the point `x`, `y` is in `r`, counting
//!   its top and left edges but not its bottom and right, as [`Rect::overlaps`] and
//!   [`Rect::contains`] do.
//! - `approach(value, target, step)` returns `value` moved toward `target` by `step`, 0 or more,
//!   but no further than `target`, as when easing a speed toward another a frame at a time.
//! - `arguments()` returns the words the command that ran the game gave it, in order, as a new
//!   table each call: those after `--` in `wingine path/to/game -- urban 7`. It's empty unless the
//!   game sets them with [`Scripts::set_arguments`], as the Luau runtime does.
//!
//! `wait`, `wait_until`, `rect` and `approach` are written in Luau, so calling them costs what
//! calling a script's own function does.
//!
//! Engine types convert to and from Lua values:
//!
//! - A [`Direction`] is one of the strings `"up"`, `"down"`, `"left"` or `"right"`.
//! - [`Fullscreen`] is `"borderless"` or `"exclusive"`, or nil (or false) for a window of its own
//!   size, and [`Scaling`] `"whole"`, `"fit"` or `"stretch"`.
//! - A [`Key`] or [`MouseButton`] is its name, such as `"Space"` or `"left"`, in any case.
//! - A [`Color`] is a hex string such as `"#f2c14e"`, with an optional alpha byte
//!   (`"#00000080"`), a table `{ r, g, b, a }` of components from 0 to 1, where `a` defaults to
//!   1, or a number `0xRRGGBBAA`, such as `0xf2c14eff`, which always includes the alpha byte.
//!   Numbers pass fastest: a string or table is read again each time it's passed, which costs
//!   more than drawing a sprite, so code that draws a lot makes its colors numbers once, with
//!   `graphics.color`.
//! - A [`Rect`] is a table `{ x, y, width, height }`.
//! - [`PlaySettings`] are a table with any of `volume`, `speed`, `pan`, `looping` (a boolean) and
//!   `fade_in` (seconds); the rest, or all of them for `nil`, keep their defaults.
//!   [`StreamSettings`] are one with any of `channels` (1 or 2), `volume`, `fade_in` and `music`
//!   (a boolean).
//! - A [`Font`] is userdata with the methods `font:scaled(scale)` (a TrueType or OpenType font
//!   rasterized at the new size, so it stays sharp), `font:measure(text)` (its width and height),
//!   `font:line_height()`, `font:wrap(text, max_width)`, the lines text breaks into to fit a
//!   width, as strings, and `font:layout(text, max_width)`, which lays text out once to draw a
//!   little at a time, wrapping it to `max_width` if given. The
//!   [`TextLayout`] it returns has `layout:size()`, `layout:glyph_count()` and
//!   `layout:line_count()`.
//! - A [`Sound`] is userdata with `sound:duration()`, in seconds.
//! - A [`SpriteSheet`] is userdata with `sheet:sprite(column, row)`, counting from 0 at the
//!   top-left, and `sheet:size()`, its columns and rows. A [`Sprite`] has `sprite:size()`, in
//!   texels, and `sprite:flipped_x()` and `sprite:flipped_y()`, which return mirrored copies.
//! - A [`Texture`] is userdata, made of pixels with `graphics.new_texture(width, height,
//!   pixels)`, with `texture:size()`, `texture:sprite()`, a sprite of all of it, and
//!   `texture:write(pixels)`, which writes a `buffer` of RGBA bytes over all of it, as
//!   [`Context::write_texture`](crate::Context::write_texture) does, at any time.
//! - An [`Animation`] is userdata. It doesn't keep time: scripts keep the seconds it has been
//!   playing and pass them in. Its methods are `animation:frame(time)` (the sprite showing then),
//!   `animation:frame_index(time)` (that frame's number, counting from 1 like the table of frames
//!   it was made from), `animation:frame_count()`, `animation:duration()` (seconds to show every
//!   frame once), `animation:is_finished(time)` (whether one that plays once is over; one that
//!   loops never is), and `animation:once()`, `animation:flipped_x()` and
//!   `animation:flipped_y()`, which return copies that play once and hold the last frame, or
//!   have mirrored frames.
//! - A [`Blend`] is a string: `"normal"`, `"add"`, `"multiply"` or `"screen"`.
//! - [`Particles`] are userdata, an emitter from `graphics.new_particles(settings, sprite)`, whose
//!   settings are a table with the fields of [`ParticleSettings`], read as a scene file's
//!   particles node's are (`crate::scene::particle_settings`), with the same errors. It keeps no
//!   time: `particles:advance(dt)` moves it on. Its methods are `particles:emit(count)`,
//!   `particles:advance(dt)`, `particles:count()`, `particles:clear()`,
//!   `particles:is_emitting()`, `particles:set_emitting(emitting)`, `particles:position()`,
//!   `particles:set_position(x, y)`, `particles:set_rotation(angle)`,
//!   `particles:set_spawn_size(width, height)` (the rect particles start in, about where it is,
//!   turning with it; a point by default), `particles:settings()`
//!   (every setting, colors as hex strings with alpha), `particles:set_settings(settings)` (those
//!   given, keeping the rest) and `particles:set_sprite(sprite)` (or `nil` for squares).
//! - [`Particles3d`] are userdata too, an emitter for a 3D view, from `graphics.new_particles`
//!   with settings that say how its particles `look` or give `gravity` three numbers
//!   (`crate::scene::particle_settings_3d`), and a sprite or a mesh. They have a 2D emitter's
//!   methods but `position()`, a vector, `set_position(vector)`, and
//!   `set_orientation(yaw, pitch, roll)` in place of `set_rotation`, `set_spawn_size(size)`,
//!   a vector, for the box particles start in, and `set_mesh(mesh)`.
//!   `graphics.draw_particles` draws one in the view begun last.
//! - 3D positions and directions are Luau vectors, `vector.create(x, y, z)`. A [`Camera3d`] is a
//!   table `{ position, target, up, fov, height, near, far }`: `position` and `target` are
//!   vectors, and the rest optional, `fov` (radians, for perspective, 0.8 by default) and
//!   `height` (world units, for none) being the projection, one or the other. [`Lighting`] is a
//!   table `{ direction, color, ambient, shadows, highlights }`, any of them left out keeping
//!   its default: `shadows` ([`SunShadows`], none) is a table `{ reach, darkness }`, with which
//!   the view's meshes and models in the sunlight's way shade what's behind them, out to `reach`
//!   world units, which it must have, above 0, from the point the camera looks at, fading over
//!   its last tenth, a shadow taking `darkness` (1, from 0 to 1) of the sun's light; and
//!   `highlights` ([`Highlights`], none, for light that stops at white) is a table
//!   `{ most, knee }`, with which the view's light can be as much as `most` times white, which
//!   it must have, 1 or more, and what it shows eases toward white past `knee` (0.8, from 0 to
//!   below 1). [`Fog`] is
//!   a table `{ color, near, far }`: what a view shows fades to `color` (white) from `near` (0)
//!   world units from its camera to `far`, which it must have, more than `near`. [`Sky`] is a
//!   table `{ zenith, horizon, ground, band }`: what a view shows wherever nothing is drawn,
//!   which its fog fades into instead of its color, `horizon` (black) level with the camera,
//!   becoming `zenith` and `ground` (the horizon's) `band` radians (a quarter turn) up and down. A
//!   [`Light`] is a table of a `position`, a vector, and optionally `color` (white), `range`
//!   (5), `energy` (1), `shadows` (whether the view's meshes and models in its way shade what's
//!   behind them, `false`), `bounds` (six numbers, a box's least corner and then its most, in
//!   the world's coordinates, which it lights only within), and for a spot light, `cone` (half
//!   its angle, in radians), `direction` (a vector) and `edge` (0); a light node's settings are
//!   those but its position and direction, which are its node's, and its `bounds` are in its
//!   parent's coordinates: `node:light()` (its color a number) and `node:set_light(settings)`
//!   (those given, keeping the rest, `bounds = false` taking its box away). A [`Mesh`]
//!   is userdata with `mesh:triangle_count()` and `mesh:bounds()`, the least and greatest
//!   corners of the box its vertices take up, as vectors, or nothing if it has none. A [`Model`]
//!   also exposes its parts and clips in file order. `model:new_pose()` makes an independent
//!   rest pose if the file has a skeleton. Sample a clip in seconds and mix poses before drawing.
//! - A [`Tileset`] is userdata with `tileset:add(tile)`, which adds a kind of tile and returns
//!   its ID, a number. A [`Tile`] is a table `{ sprite, tint, solid }`, where `tint` defaults to
//!   white and `solid` to false.
//! - A [`Tilemap`] is userdata. Cells are a column and a row, counting from 0 at the top-left,
//!   and layers are the numbers `map:add_layer()` returns. A map holds at most 16,777,216 cells
//!   across all its layers (2048 by 2048 with 4 layers). Its methods are `map:add_layer()`,
//!   `map:layer_count()`, `map:size()` (its columns and rows), `map:get(layer, column, row)` (a
//!   tile ID, or `nil` for an empty cell), `map:set(layer, column, row, tile)` (with `nil` to
//!   empty the cell), `map:contains(column, row)`, `map:is_solid(column, row)`, `map:bounds()`
//!   (the world area it covers), `map:tile_to_world(column, row)` and
//!   `map:world_to_tile(x, y)`.
//! - A [`GridMover`] is userdata with `mover:tile()`, `mover:position()` (in tiles, between two
//!   during a step), `mover:facing()`, `mover:face(direction)`, `mover:is_moving()`,
//!   `mover:step_time()`, `mover:set_step_time(seconds)`, `mover:place(column, row)`,
//!   `mover:update(dt)` (where `dt` is 0 or more seconds) and `mover:step(direction, blocked)`.
//!   `blocked` is an optional function that takes the column and row the mover would step onto
//!   and returns whether it's blocked; the mover isn't borrowed while it runs, so it may look at
//!   the mover too. `step` returns whether a step started.
//! - A [`SceneNode`] is userdata for a node of a [`Scene`], which every node of the scene shares;
//!   two of the same node are `==`. Finding nodes: `node:name()`, `node:kind()` (`"node"`,
//!   `"sprite"`, `"rect"`, `"text"`, `"area"`, `"stack"`, `"panel"`, `"particles"`, `"tilemap"`,
//!   `"tile_layer"`, `"view3d"`, `"mesh"`, `"model"`, `"billboard"` or `"light"`), `node:path()`
//!   (the names from the root, joined by `/`), `node:find(path)` (the node `path` leads to from
//!   this one, or `nil`), `node:tagged(tag)` (this node and those inside it with the tag, in draw
//!   order), `node:parent()`, `node:children()`, `node:tags()`, `node:has_tag(tag)` and
//!   `node:props()` (a copy of its props, as a table). Placing them, within their parents:
//!   `node:position()`, `node:set_position(x, y)`, `node:anchor()` (two fractions, or `nil`),
//!   `node:set_anchor(x, y)` (or `nil` to place it from its parent's origin), `node:rotation()`,
//!   `node:set_rotation(angle)`, `node:scale()`, `node:set_scale(x, y)` (`y` is `x` if left
//!   out), `node:world_position()` (its origin in the scene's coordinates, an error for a node
//!   in a 3D view),
//!   `node:is_visible()` and `node:set_visible(visible)`; numbers must be finite. Nodes in 3D
//!   views have no rotation or anchor, but `node:position_3d()` and
//!   `node:set_position_3d(position)` (a vector, of which `position` is `x` and `y`),
//!   `node:orientation()` and `node:set_orientation(yaw, pitch, roll)` (`pitch` and `roll` 0 if
//!   left out), `node:scale_3d()`, `node:set_scale_3d(scale)` (a vector or a number),
//!   `node:world_position_3d()` (in the view's world) and `node:bounds_3d()` (the corners of the
//!   box around what a mesh, model or billboard shows, or nothing). A view has `node:camera()`,
//!   `node:set_camera(camera)`, `node:lighting()` (its colors numbers),
//!   `node:set_lighting(lighting)` (its sun and ambient light: `lights` there is an error, a
//!   scene's being its light nodes), `node:fog()` (its color a number, or nothing for a view
//!   without fog), `node:set_fog(fog)` (or `nil` for none), `node:sky()` (its colors numbers, or
//!   nothing for a view without a sky), `node:set_sky(sky)` (whole, or `nil` for none),
//!   `node:pick(x, y)` (its nodes under a point of the scene,
//!   nearest first), `node:project(point)` (where a point of its world shows in the scene, or
//!   nothing) and `node:ray(x, y)` (where the ray into its world through a point of the scene
//!   starts and the way it goes, of length 1, or nothing outside the view). What they cover: `node:size()` (before stretching with its parent, or a
//!   billboard's; a stack's or a panel's fits what it holds along the axes it has no size of its
//!   own), `node:set_size(width, height)` (sprites, rects, areas, stacks, panels, views,
//!   billboards and particles; a stack or a panel then has a size of its own both ways),
//!   `node:bounds()` (a `Rect` in the scene's coordinates, or `nil` for a plain node or one in a
//!   view) and `node:contains(x, y)`. A scene is laid out on the canvas when it's loaded and each
//!   time it's drawn, and one drawn without a camera is in canvas pixels, so `contains` tests the
//!   mouse against a node. What they show: `node:set_sprite(sprite)`, `node:set_cell(column, row)`
//!   (a cell of the sheet the scene file gave a sprite, billboard, mesh or particles),
//!   `node:set_tint(tint)` (sprites, meshes, models and billboards), `node:casts_shadow()` and
//!   `node:set_casts_shadow(casts)` (meshes and models: whether one shades what's behind it from
//!   lights with `shadows`, as it does unless its file says not), `node:tiling()` and
//!   `node:set_tiling(tile)` (meshes: how many world units apart its sprite repeats, its file's
//!   `tile`, or `nil` for once across each face, which `set_tiling` takes 0 for too; a number
//!   below 0 or not finite is an error), `node:set_color(color)`
//!   (rects, text and filled panels), `node:text()` and `node:set_text(text)` (text), and
//!   `node:blend()` and `node:set_blend(blend)` (sprites, rects, text, tile layers and particles).
//!   Particles: `node:advance_particles(dt)`, `node:particle_count()` and
//!   `node:clear_particles()` act on the node and every particles node inside it, any kind of
//!   node; `node:emit(count)`, `node:is_emitting()`, `node:set_emitting(emitting)`,
//!   `node:particle_settings()` and `node:set_particle_settings(settings)` on a particles node. Posing: `node:pose(clip, time, weight)`
//!   poses the node and those inside it as `clip` has them `time` seconds after it started;
//!   `weight`, from 0 to 1
//!   and 1 if left out, moves numbers only that fraction of the way there, and changes
//!   visibility and cells only from a half, for crossfading from one clip to another. Tracks
//!   whose nodes aren't there are an error, and nothing changes. Tilemaps, through a tilemap
//!   node or one of its layers:
//!   `node:is_solid(column, row)`, `node:tile_to_world(column, row)` and
//!   `node:world_to_tile(x, y)` (in the scene's coordinates), `node:grid_size()` (columns and
//!   rows), `node:tile_size()` and `node:tile_props(name)`; and a layer's cells, `node:tile(column,
//!   row)` (a tile's name, or `nil`) and `node:set_tile(column, row, name)` (with `nil` to empty
//!   the cell). Using one of these on a node of a kind without it is an error. Adding and
//!   removing: `node:add(source, name)` adds a copy of `source`, a node of any scene, as the last
//!   child of `node`, named `name` or as `source` is, and returns it; `node:remove()` takes a
//!   node out of its scene, after which using it is an error apart from `node:is_removed()` and
//!   `tostring`.
//! - A `PhysicsWorld`, with the `physics` feature, is userdata for a [`crate::physics::World`] of
//!   a scene's nodes, from `physics.world(options)`, whose nodes are all of one scene and none in
//!   a 3D view; `options.metre` is how many of the scene's units make a metre (16 by default),
//!   which Rapier tunes itself for and densities are of a square of, and `options.gravity` how
//!   fast dynamic bodies falling speed up, down the scene (9.81 metres a second each second by
//!   default). `world:add(node, options)` makes the node solid where it covers, as
//!   `node:contains` tests, or with `options.edges`, only along its edges, or with
//!   `options.sensor`, a sensor, solid nowhere but telling what's in it; adding it again changes
//!   which. A tile map, or a tile layer, is solid where its solid tiles are, merged into as few
//!   boxes as rows make, and takes no options. `options.body`, `"fixed"` (the default),
//!   `"dynamic"` or `"kinematic"`, gives it a body, shaped by `options.shape`, `"box"` (what it
//!   covers, stretched as it is) or `"circle"` (inside that, as wide as its widest side), of
//!   `options.density`, `friction` and `bounce`; a fixed box is the collider that covers it.
//!   `options.character`, `{ width, height, step, slope, mass }`, any of them left out, makes it a
//!   character, a kinematic box standing on its position. Bodies that move are placed by where
//!   the node is and how it's turned, so the nodes around them may move them but not turn or
//!   stretch them. Colliders follow their nodes as they move, and go when their nodes are removed.
//!   `world:step(dt)` brings colliders up to date with nodes scripts moved, moves the world on,
//!   and moves and turns dynamic bodies' nodes to their bodies. `world:walk(node, dx, dy)` walks a
//!   character, moving its node, and returns how far it moved and whether it's on the ground.
//!   `world:velocity(node)`, `world:set_velocity(node, vx, vy)`, `world:push(node, x, y)` and
//!   `world:is_resting(node)` read and change a body's motion, in pairs of numbers.
//!   `world:remove(node)` makes it solid nowhere. `world:move(node, dx, dy, box)` moves the node
//!   by up to `dx`, `dy` in the scene, as the `Rect` `box` around its position slides, stopping
//!   at what's solid and sliding along it, without its own collider or sensors in the way, and
//!   returns how far it moved; `box` must be wider and taller than 0. Queries, in the scene's
//!   coordinates, never find sensors, bring colliders up to date with their nodes first, and
//!   return nodes in the order they were added: `world:ray(x, y, dx, dy, options)` returns where
//!   the ray first hits a collider as `{ node, distance, x, y, normal_x, normal_y }`, as the 3D
//!   world's does, or `nil`; `world:overlap_circle(x, y, radius, options)` and
//!   `world:overlap_box(box, options)` return the nodes whose colliders they touch; and
//!   `world:inside(sensor)`, the nodes whose colliders are in a sensor. Their `options` are the 3D
//!   world's.
//! - A `PhysicsWorld3d`, with the `physics` feature, is userdata for a
//!   [`crate::physics::World3d`] of the nodes of one 3D view, from `physics.world_3d()`.
//!   `world:add(node, options)` gives the node a body shaped like what it shows, or a new one:
//!   `options.body` is `"fixed"` (the default), `"dynamic"` or `"kinematic"`; `options.shape` is
//!   `"triangles"` (fixed bodies' default, and only theirs), `"hull"` (the rest's), `"box"` or
//!   `"ball"`; `options.density`, `friction` and `bounce` are its material; and
//!   `options.character`, `{ radius, height, step, slope, mass }`, any of them left out, makes it
//!   a character, a kinematic cylinder; `options.sensor` makes it a sensor, an area nothing bumps
//!   into, fixed or kinematic and not triangles (its default shape is `"hull"`), which a kinematic
//!   node moving puts at once. Fixed bodies are placed by their node's whole transform,
//!   with sines from `libm`; bodies that move, by where the node is and how it's turned, so the
//!   nodes around them may move them but not turn or stretch them. `world:remove(node)` takes the
//!   body away, as removing the node does. `world:step(dt)` brings bodies up to date with nodes
//!   scripts moved, moves the world on, and moves dynamic bodies' nodes to their bodies.
//!   `world:walk(node, motion)` walks a character, moving its node, and returns how far it moved,
//!   a vector, and whether it's on the ground; a character's node moved otherwise puts its body
//!   there at once. `world:velocity(node)`,
//!   `world:set_velocity(node, velocity)`, `world:push(node, impulse)` and
//!   `world:is_resting(node)` read and change a body's motion. Queries, which never find sensors,
//!   bring bodies up to date with their nodes first and return nodes in the order they were
//!   added: `world:ray(origin, direction, options)` returns where the ray first hits a body, by
//!   its shape, as `{ node, distance, point, normal }` (`distance` in lengths of `direction`,
//!   `normal` facing back along the ray, zero for a ray starting inside a body), or `nil`;
//!   `world:overlap_ball(center, radius, options)` and `world:overlap_box(min, max, options)`
//!   (along the world's axes, its corners either way round) return the nodes whose bodies they
//!   touch; and `world:inside(sensor)`, the nodes whose bodies are in a sensor, even partly.
//!   Their `options` may have `except`, a node or a list of them whose bodies are in nothing's
//!   way, and a ray's, `distance`, how far it goes.
//! - A [`Clip`] is userdata for a clip of a scene file, from `scene.clips`. Like an animation, it
//!   doesn't keep time: scripts keep how long it has played and pose nodes with it. Its methods
//!   are `clip:duration()`, `clip:is_looping()` and `clip:is_finished(time)` (whether one that
//!   doesn't loop has reached its end; one that loops never does).
//!
//! Scripts are [Luau](https://luau.org), not standard Lua 5.x, and run in Luau's sandbox: the
//! standard library and built-ins are read-only, and the globals a script defines are seen by the
//! scripts loaded after it. Luau compiles scripts to native code on platforms that support it, at
//! its optimization level 2, which inlines small local functions, so tracebacks may leave them
//! out.
//!
//! The engine re-exports [`mlua`], which games use to register functions and convert values.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fmt,
    path::Path,
    rc::Rc,
    str::FromStr,
};

pub use mlua;
use mlua::{
    ErrorContext, FromLua, FromLuaMulti, IntoLua, IntoLuaMulti,
    luau::{NavigateError, Require},
    thread::ThreadStatus,
};

use crate::{
    Error, Fullscreen, Result,
    audio::{PlaySettings, Sound, StreamSettings},
    folders::{Commit, Entry, EntryKind, Folder, Repository},
    graphics::{
        Animation, Blend, Camera3d, Color, Fog, Font, Highlights, Light, Lighting, Mesh, Model,
        ModelClip, ModelPart, Pose, Projection, Scaling, Sky, Sprite, SpriteSheet, SunShadows,
        TextLayout, Texture,
    },
    grid::{Direction, GridMover},
    input::{Control, GamepadButton, Key, MouseButton},
    math::{Affine, Affine3, Bounds3, Rect, normalize3},
    music::{Song, SongSettings},
    particles::{Particles, Particles3d},
    scene::{
        AreaNode, BillboardNode, Clip, Emitter, Kind, LightDef, MeshNode, ModelNode, Node, NodeId,
        PanelFill, PanelLook, PanelNode, ParticlesNode, Placement3, Props, RectNode, Scene,
        SpriteNode, TextNode, TilemapNode, Value, View3dNode, a_node_of, particle_settings,
        particle_settings_3d, particle_settings_3d_value, particle_settings_value, plain,
    },
    tilemap::{Tile, TileId, Tilemap, Tileset},
};

#[cfg(feature = "physics")]
mod physics;
#[cfg(feature = "physics")]
pub use physics::{Following, PhysicsWorld, PhysicsWorld3d};

/// Built-ins written in Luau, given as `...` a function telling the scheduler the seconds of a
/// `wait` that's beginning, and returning the table of them that starts the API. Each frame,
/// `update` resumes waiting tasks with the frame's duration, which `coroutine.yield` returns, but
/// for those in a `wait`, which it resumes only once it's counted their seconds down.
const PRELUDE: &str = r#"
local begin_wait = ...

local api = {}

function api.wait(seconds: number?)
    -- As arithmetic, so a time that isn't a number fails here, as it did when tasks counted it.
    local seconds = (seconds or 0) - 0
    -- `nan` is a number, which the arithmetic lets by, but counted down it's never over.
    if seconds ~= seconds then
        error("wait's seconds must be a number, not nan", 2)
    end
    -- None is only the next frame, as every yield waits.
    if not (seconds <= 0) then
        begin_wait(seconds)
    end
    coroutine.yield()
end

function api.wait_until(condition: () -> boolean)
    while not condition() do
        coroutine.yield()
    end
end

type Rect = { x: number, y: number, width: number, height: number }

-- As `Rect::overlaps` and `Rect::contains`, edge for edge.
local rect = {}

function rect.overlaps(a: Rect, b: Rect): boolean
    return a.x < b.x + b.width and b.x < a.x + a.width and a.y < b.y + b.height and b.y < a.y + a.height
end

function rect.contains(r: Rect, x: number, y: number): boolean
    return r.x <= x and x < r.x + r.width and r.y <= y and y < r.y + r.height
end

api.rect = table.freeze(rect)

function api.approach(value: number, target: number, step: number): number
    if value < target then
        return math.min(value + step, target)
    end
    return math.max(value - step, target)
end

return api
"#;

/// The alias scripts require the engine's API by: `require("@wingine")`.
pub const API_ALIAS: &str = "wingine";

/// What `require("@wingine")` finds: the engine's API, a table no file holds. Requirers ask it
/// before looking at any `.luaurc`, so an alias of the same name there, which a game gives its
/// language server, is never followed.
pub(crate) struct ApiModule {
    api: mlua::Table,
    /// Whether the requirer is at the API, rather than at a path.
    chosen: bool,
}

impl ApiModule {
    /// What the module is kept by once it's required, which no file's path is.
    const CACHE_KEY: &str = "@wingine";

    pub(crate) fn new(api: mlua::Table) -> Self {
        Self { api, chosen: false }
    }

    /// Goes to the API if `alias` is its, in any case, as aliases are.
    pub(crate) fn choose(&mut self, alias: &str) -> std::result::Result<(), NavigateError> {
        self.chosen = alias.eq_ignore_ascii_case(API_ALIAS);
        if self.chosen {
            Ok(())
        } else {
            Err(NavigateError::NotFound)
        }
    }

    /// Leaves the API, for a path. It has nothing in it to go to: `@wingine/graphics` is a
    /// field, not a module.
    pub(crate) fn leave(&mut self) -> bool {
        std::mem::take(&mut self.chosen)
    }

    pub(crate) fn is_chosen(&self) -> bool {
        self.chosen
    }

    pub(crate) fn cache_key() -> String {
        Self::CACHE_KEY.to_owned()
    }

    pub(crate) fn loader(&self, lua: &mlua::Lua) -> mlua::Result<mlua::Function> {
        let api = self.api.clone();
        lua.create_function(move |_, _: mlua::MultiValue| Ok(api.clone()))
    }
}

/// `require` for scripts that have no files to require, as a Rust game's: only
/// `require("@wingine")`. The Luau runtime gives its games a requirer of their own, which finds
/// their files and answers `@wingine` the same way first.
struct ApiRequirer(ApiModule);

impl Require for ApiRequirer {
    fn is_require_allowed(&self, _chunk_name: &str) -> bool {
        true
    }

    fn reset(&mut self, _chunk_name: &str) -> std::result::Result<(), NavigateError> {
        self.0.leave();
        Ok(())
    }

    fn jump_to_alias(&mut self, _path: &str) -> std::result::Result<(), NavigateError> {
        self.0.leave();
        Err(NavigateError::NotFound)
    }

    fn to_alias_override(&mut self, alias: &str) -> std::result::Result<(), NavigateError> {
        self.0.choose(alias)
    }

    fn to_parent(&mut self) -> std::result::Result<(), NavigateError> {
        self.0.leave();
        Err(NavigateError::NotFound)
    }

    fn to_child(&mut self, _name: &str) -> std::result::Result<(), NavigateError> {
        self.0.leave();
        Err(NavigateError::NotFound)
    }

    fn has_module(&self) -> bool {
        self.0.is_chosen()
    }

    fn cache_key(&self) -> String {
        ApiModule::cache_key()
    }

    fn has_config(&self) -> bool {
        false
    }

    fn config(&self) -> std::io::Result<Vec<u8>> {
        Err(std::io::ErrorKind::NotFound.into())
    }

    fn loader(&self, lua: &mlua::Lua) -> mlua::Result<mlua::Function> {
        self.0.loader(lua)
    }
}

/// A Luau VM for a game's scripts, and the tasks running in it.
pub struct Scripts {
    lua: mlua::Lua,
    /// What `require("@wingine")` returns.
    api: mlua::Table,
    tasks: Vec<Task>,
    next_task: u64,
    began_wait: BeganWait,
}

/// The seconds of the `wait` a script began as it yielded, which whatever resumed it takes.
type BeganWait = Rc<Cell<Option<f64>>>;

/// Identifies a task started by [`Scripts::spawn`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TaskId(u64);

struct Task {
    id: TaskId,
    thread: mlua::Thread,
    /// The seconds left of the `wait` it's in, if it's in one.
    waiting: Option<f64>,
}

/// Tasks started by scripts with `spawn`, with the seconds they `wait` if they're in a `wait`,
/// until `Scripts` adds them to its own, and the first error from one that failed before it first
/// waited, until `Scripts::update` returns it.
#[derive(Default)]
struct Spawned {
    threads: Vec<(mlua::Thread, Option<f64>)>,
    error: Option<mlua::Error>,
}

/// Resumes the task `thread` with `args`, and returns the seconds of the `wait` it began as it
/// yielded, if it began one, from `began_wait`.
fn resume_task(
    thread: &mlua::Thread,
    began_wait: &Cell<Option<f64>>,
    args: impl IntoLuaMulti,
) -> mlua::Result<Option<f64>> {
    // One begun outside a task, which failed to yield, isn't this one's.
    began_wait.set(None);
    thread.resume::<()>(args)?;
    Ok(began_wait.take())
}

/// Counts `seconds` of game time off `left`, of a `wait`, as `wait` did in Luau's numbers when
/// tasks counted it: whether it's done.
pub(crate) fn count_down(left: &mut f64, seconds: f32) -> bool {
    *left -= f64::from(seconds);
    *left <= 0.0
}

/// How scripts compile: at optimization level 2, where calls between Luau functions take half as
/// long.
fn compiler() -> mlua::chunk::Compiler {
    mlua::chunk::Compiler::new().set_optimization_level(2)
}

/// The bytecode scripts compiled to, by their source, so a script loaded again isn't compiled
/// again: a run of Luau tests keeps one, as its games load the same scripts for every test. A
/// script that doesn't compile isn't kept, so loading it fails as it always does.
#[derive(Clone, Default)]
pub(crate) struct Bytecode(Rc<RefCell<BySource>>);

/// Bytecode by the source it compiled from.
type BySource = HashMap<Box<[u8]>, Rc<[u8]>>;

impl Bytecode {
    /// What `source` compiles to, kept or compiled now and kept, if it compiles.
    fn of(&self, source: &[u8]) -> Option<Rc<[u8]>> {
        if let Some(bytecode) = self.0.borrow().get(source) {
            return Some(Rc::clone(bytecode));
        }
        let bytecode: Rc<[u8]> = compiler().compile(source).ok()?.into();
        let kept = Rc::clone(&bytecode);
        self.0.borrow_mut().insert(source.into(), kept);
        Some(bytecode)
    }
}

/// Loads the script `source` into `lua` as a function named `name` (`@` and its path, for a file)
/// with `environment`, compiling it as scripts compile, or taking what it compiled to from
/// `bytecode`.
///
/// The source is text: Luau runs bytecode without checking it, so a file of bytecode, which could
/// read and write memory that isn't its own, is refused rather than loaded. The only bytecode
/// loaded is what the engine compiled itself.
pub(crate) fn load_script(
    lua: &mlua::Lua,
    source: &[u8],
    name: String,
    environment: Option<mlua::Table>,
    bytecode: Option<&Bytecode>,
) -> mlua::Result<mlua::Function> {
    let compiled = bytecode.and_then(|bytecode| bytecode.of(source));
    let chunk = match &compiled {
        Some(compiled) => lua.load(&compiled[..]),
        None => lua.load(source).set_mode(mlua::chunk::ChunkMode::Text),
    };
    let chunk = chunk.set_name(name);
    match environment {
        Some(environment) => chunk.set_environment(environment),
        None => chunk,
    }
    .into_function()
}

impl Scripts {
    /// A VM with the built-ins and nothing else loaded: `print`, and the API that
    /// `require("@wingine")` returns.
    pub fn new() -> Result<Self> {
        let lua = mlua::Lua::new();
        lua.set_compiler(compiler());
        lua.set_app_data(Spawned::default());
        let began_wait = BeganWait::default();
        let globals = lua.globals();
        globals.set("print", lua.create_function(print)?)?;
        let began = Rc::clone(&began_wait);
        let begin_wait = lua.create_function(move |_, seconds: f64| {
            began.set(Some(seconds));
            Ok(())
        })?;
        let api: mlua::Table = lua.load(PRELUDE).set_name("=prelude").call(begin_wait)?;
        let began = Rc::clone(&began_wait);
        let spawn = lua.create_function(move |lua, args| spawn(lua, &began, args))?;
        api.set("spawn", spawn)?;
        api.set("exact", exact_math(&lua)?)?;
        api.set("arguments", arguments(&lua, Vec::new())?)?;
        let require = lua.create_require_function(ApiRequirer(ApiModule::new(api.clone())))?;
        globals.set("require", require)?;
        lua.sandbox(true)?;
        Ok(Self {
            lua,
            api,
            tasks: Vec::new(),
            next_task: 0,
            began_wait,
        })
    }

    /// What `require("@wingine")` returns: the built-ins, and what the game adds to them before
    /// its first script loads, when it's frozen.
    pub fn api(&self) -> &mlua::Table {
        &self.api
    }

    /// Makes `arguments()` return `arguments`, the words the command that ran the game gave it,
    /// rather than none. Like the rest of the API, it changes only before the first script loads,
    /// when the API is frozen.
    pub fn set_arguments(&self, arguments: Vec<String>) -> Result<()> {
        self.api
            .set("arguments", self::arguments(&self.lua, arguments)?)?;
        Ok(())
    }

    /// Freezes the API, as a script is about to run, if it isn't already.
    pub(crate) fn freeze_api(&self) {
        if !self.api.is_readonly() {
            self.api.set_readonly(true);
        }
    }

    /// The seconds of the `wait` a script began as it last yielded, if it began one, for whatever
    /// resumes scripts outside the tasks, as Luau tests do. Taking it forgets it.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn take_wait(&self) -> Option<f64> {
        self.began_wait.take()
    }

    /// The underlying VM, for registering tables and userdata or converting values.
    pub fn lua(&self) -> &mlua::Lua {
        &self.lua
    }

    /// Makes `function` callable from scripts as the global `name`. Its arguments and results
    /// convert from and to Lua values, as with [`mlua::Lua::create_function`]. A function that
    /// shares state with the game usually holds an `Rc<RefCell<_>>`.
    pub fn set_function<A, R>(
        &self,
        name: &str,
        function: impl Fn(&mlua::Lua, A) -> mlua::Result<R> + 'static,
    ) -> Result<()>
    where
        A: FromLuaMulti,
        R: IntoLuaMulti,
    {
        let function = self.lua.create_function(function)?;
        self.lua.globals().set(name, function)?;
        Ok(())
    }

    /// Runs the script file at `path`, which usually defines functions for later.
    pub fn load(&self, path: impl AsRef<Path>) -> Result<()> {
        self.load_with_bytecode(path.as_ref(), None)
    }

    /// Runs the script file at `path`, as [`Scripts::load`] does, taking what it compiles to
    /// from `bytecode` if it holds it.
    pub(crate) fn load_with_bytecode(
        &self,
        path: &Path,
        bytecode: Option<&Bytecode>,
    ) -> Result<()> {
        let source = crate::files::read_to_string(path).map_err(|source| Error::ReadFile {
            path: path.to_owned(),
            source,
        })?;
        let name = format!("@{}", path.display());
        self.freeze_api();
        load_script(&self.lua, source.as_bytes(), name, None, bytecode)?.call::<()>(())?;
        Ok(())
    }

    /// Runs Luau `source`, naming it `name` in error messages.
    pub fn load_source(&self, name: &str, source: &str) -> Result<()> {
        self.freeze_api();
        self.lua
            .load(source)
            .set_name(format!("={name}"))
            .set_mode(mlua::chunk::ChunkMode::Text)
            .exec()?;
        Ok(())
    }

    /// Calls the global function `name` and returns its results. It runs to completion, so it
    /// can't wait; start functions that wait with [`Scripts::spawn`].
    pub fn call<R: FromLuaMulti>(&self, name: &str, args: impl IntoLuaMulti) -> Result<R> {
        self.function(name)?.call(args).map_err(|err| {
            // Luau's own message for this doesn't say what to do instead.
            if err.to_string().contains("attempt to yield") {
                err.context(format!(
                    "`{name}` waits, so it has to run as a task: start it with `Scripts::spawn`"
                ))
            } else {
                err
            }
            .into()
        })
    }

    /// Starts the global function `name` as a task, running it right away until it first waits
    /// or finishes. [`Scripts::update`] resumes it from then on.
    pub fn spawn(&mut self, name: &str, args: impl IntoLuaMulti) -> Result<TaskId> {
        let thread = self.lua.create_thread(self.function(name)?)?;
        let result = resume_task(&thread, &self.began_wait, args);
        // Whatever it spawned has run already, so it joins the other tasks even on an error.
        self.adopt_spawned();
        let waiting = result?;
        Ok(self.add_task(thread, waiting))
    }

    /// Resumes every waiting task with `dt` seconds of game time passed.
    ///
    /// A task that raises an error stops, and the other tasks carry on. The first error is
    /// returned once every task has run, including from tasks scripts started with `spawn`
    /// that failed before they first waited.
    pub fn update(&mut self, dt: f32) -> Result<()> {
        // Tasks scripts started since the last update, such as while a script loaded, wait for
        // this frame like the rest.
        self.adopt_spawned();
        self.resume_tasks(dt)
    }

    /// Resumes the tasks `update` would, apart from those scripts started since they were last
    /// adopted, which have just run until they first waited.
    pub(crate) fn resume_tasks(&mut self, dt: f32) -> Result<()> {
        let mut first_error = spawned(&self.lua).error.take();
        let began_wait = &self.began_wait;
        self.tasks.retain_mut(|task| {
            // A task in a `wait` is resumed only once its time has passed.
            if let Some(left) = &mut task.waiting
                && !count_down(left, dt)
            {
                return true;
            }
            match resume_task(&task.thread, began_wait, dt) {
                Ok(waiting) => {
                    task.waiting = waiting;
                    task.thread.status() == ThreadStatus::Resumable
                }
                Err(err) => {
                    first_error.get_or_insert(err);
                    false
                }
            }
        });
        self.adopt_spawned();
        let first_error = first_error.or_else(|| spawned(&self.lua).error.take());
        first_error.map_or(Ok(()), |err| Err(err.into()))
    }

    /// Whether `task` is still waiting to run more: it hasn't finished, failed, or been
    /// cancelled.
    pub fn is_running(&self, task: TaskId) -> bool {
        self.tasks.iter().any(|t| t.id == task)
    }

    /// Stops `task` where it is, if it's running.
    pub fn cancel(&mut self, task: TaskId) {
        self.tasks.retain(|t| t.id != task);
    }

    /// How many tasks are running, including those scripts started with `spawn`.
    pub fn task_count(&self) -> usize {
        self.tasks.len()
    }

    fn function(&self, name: &str) -> Result<mlua::Function> {
        match self.lua.globals().get(name)? {
            mlua::Value::Function(function) => Ok(function),
            value => Err(mlua::Error::runtime(format!(
                "`{name}` is {}, not a function",
                value.type_name()
            ))
            .into()),
        }
    }

    /// Adds `thread` to the tasks, unless it's finished, `waiting` the seconds it waits if it's in
    /// a `wait`.
    fn add_task(&mut self, thread: mlua::Thread, waiting: Option<f64>) -> TaskId {
        let id = TaskId(self.next_task);
        self.next_task += 1;
        if thread.status() == ThreadStatus::Resumable {
            self.tasks.push(Task {
                id,
                thread,
                waiting,
            });
        }
        id
    }

    /// Makes the tasks scripts started with `spawn` the engine's own, to resume from the next
    /// [`Scripts::resume_tasks`] on.
    pub(crate) fn adopt_spawned(&mut self) {
        let threads = std::mem::take(&mut spawned(&self.lua).threads);
        for (thread, waiting) in threads {
            self.add_task(thread, waiting);
        }
    }
}

/// What scripts started with `spawn` in `lua`.
fn spawned(lua: &mlua::Lua) -> mlua::AppDataRefMut<'_, Spawned> {
    lua.app_data_mut::<Spawned>()
        .expect("set when the VM is created")
}

/// The `arguments` built-in, returning `arguments` as a new table each call, so a script that
/// changes what it got changes nothing for another.
fn arguments(lua: &mlua::Lua, arguments: Vec<String>) -> mlua::Result<mlua::Function> {
    lua.create_function(move |lua, ()| {
        lua.create_sequence_from(arguments.iter().map(String::as_str))
    })
}

/// The `exact` built-in: math functions from `libm`, which give the same bits on every platform.
///
/// They can't take the place of `math`'s: Luau calls those by name without looking them up, so a
/// function put in `math` would only be called where scripts look it up, such as through a local.
fn exact_math(lua: &mlua::Lua) -> mlua::Result<mlua::Table> {
    let exact = lua.create_table()?;
    let functions = [
        ("sin", libm::sin as fn(f64) -> f64),
        ("cos", libm::cos),
        ("tan", libm::tan),
        ("asin", libm::asin),
        ("acos", libm::acos),
        ("atan", libm::atan),
        ("sinh", libm::sinh),
        ("cosh", libm::cosh),
        ("tanh", libm::tanh),
        ("exp", libm::exp),
        ("log10", libm::log10),
    ];
    for (name, function) in functions {
        exact.set(name, lua.create_function(move |_, x: f64| Ok(function(x)))?)?;
    }
    exact.set(
        "atan2",
        lua.create_function(|_, (y, x): (f64, f64)| Ok(libm::atan2(y, x)))?,
    )?;
    exact.set(
        "pow",
        lua.create_function(|_, (x, y): (f64, f64)| Ok(libm::pow(x, y)))?,
    )?;
    // As `math.log` does it, with a base.
    exact.set(
        "log",
        lua.create_function(|_, (x, base): (f64, Option<f64>)| {
            Ok(match base {
                None => libm::log(x),
                Some(2.0) => libm::log2(x),
                Some(10.0) => libm::log10(x),
                Some(base) => libm::log(x) / libm::log(base),
            })
        })?,
    )?;
    exact.set_readonly(true);
    Ok(exact)
}

/// The `print` built-in.
fn print(_: &mlua::Lua, values: mlua::Variadic<mlua::Value>) -> mlua::Result<()> {
    let text = values
        .iter()
        .map(mlua::Value::to_string)
        .collect::<mlua::Result<Vec<_>>>()?;
    log::info!(target: "lua", "{}", text.join("\t"));
    Ok(())
}

/// The `spawn` built-in, which learns of `wait`s begun from `began_wait`.
fn spawn(
    lua: &mlua::Lua,
    began_wait: &Cell<Option<f64>>,
    (function, args): (mlua::Function, mlua::MultiValue),
) -> mlua::Result<()> {
    let thread = lua.create_thread(function)?;
    let result = resume_task(&thread, began_wait, args);
    let mut spawned = spawned(lua);
    match result {
        Ok(waiting) if thread.status() == ThreadStatus::Resumable => {
            spawned.threads.push((thread, waiting));
        }
        Ok(_) => {}
        // It stops like a task failing later would, rather than failing its caller.
        Err(err) => {
            spawned.error.get_or_insert(err);
        }
    }
    Ok(())
}

impl Direction {
    fn name(self) -> &'static str {
        match self {
            Self::Up => "up",
            Self::Down => "down",
            Self::Left => "left",
            Self::Right => "right",
        }
    }
}

impl IntoLua for Direction {
    fn into_lua(self, lua: &mlua::Lua) -> mlua::Result<mlua::Value> {
        self.name().into_lua(lua)
    }
}

impl FromLua for Direction {
    fn from_lua(value: mlua::Value, _: &mlua::Lua) -> mlua::Result<Self> {
        let name = match &value {
            mlua::Value::String(name) => name.to_str()?.to_owned(),
            _ => String::new(),
        };
        Direction::ALL
            .into_iter()
            .find(|direction| direction.name() == name)
            .ok_or_else(|| mlua::Error::FromLuaConversionError {
                from: value.type_name(),
                to: "Direction".into(),
                message: Some(r#"expected "up", "down", "left" or "right""#.into()),
            })
    }
}

impl IntoLua for Fullscreen {
    fn into_lua(self, lua: &mlua::Lua) -> mlua::Result<mlua::Value> {
        self.name().into_lua(lua)
    }
}

impl FromLua for Fullscreen {
    fn from_lua(value: mlua::Value, _: &mlua::Lua) -> mlua::Result<Self> {
        let fullscreen = match &value {
            mlua::Value::Nil | mlua::Value::Boolean(false) => Some(Fullscreen::Off),
            mlua::Value::String(name) => match &*name.to_str()? {
                "borderless" => Some(Fullscreen::Borderless),
                "exclusive" => Some(Fullscreen::Exclusive),
                _ => None,
            },
            _ => None,
        };
        fullscreen.ok_or_else(|| mlua::Error::FromLuaConversionError {
            from: value.type_name(),
            to: "Fullscreen".into(),
            message: Some(r#"expected "borderless", "exclusive" or nil"#.into()),
        })
    }
}

impl IntoLua for Scaling {
    fn into_lua(self, lua: &mlua::Lua) -> mlua::Result<mlua::Value> {
        self.name().into_lua(lua)
    }
}

impl FromLua for Scaling {
    fn from_lua(value: mlua::Value, _: &mlua::Lua) -> mlua::Result<Self> {
        let name = match &value {
            mlua::Value::String(name) => name.to_str()?.to_owned(),
            _ => String::new(),
        };
        Scaling::ALL
            .into_iter()
            .find(|scaling| scaling.name() == name)
            .ok_or_else(|| mlua::Error::FromLuaConversionError {
                from: value.type_name(),
                to: "Scaling".into(),
                message: Some(r#"expected "whole", "fit" or "stretch""#.into()),
            })
    }
}

impl IntoLua for Blend {
    fn into_lua(self, lua: &mlua::Lua) -> mlua::Result<mlua::Value> {
        self.name().into_lua(lua)
    }
}

impl FromLua for Blend {
    fn from_lua(value: mlua::Value, _: &mlua::Lua) -> mlua::Result<Self> {
        let blend = match &value {
            mlua::Value::String(name) => Blend::from_name(&name.to_str()?),
            _ => None,
        };
        blend.ok_or_else(|| {
            let message = r#"expected "normal", "add", "multiply" or "screen""#;
            conversion_error(&value, "Blend", message.into())
        })
    }
}

impl FromLua for Key {
    fn from_lua(value: mlua::Value, _: &mlua::Lua) -> mlua::Result<Self> {
        from_name(&value, "Key")
    }
}

impl FromLua for MouseButton {
    fn from_lua(value: mlua::Value, _: &mlua::Lua) -> mlua::Result<Self> {
        from_name(&value, "MouseButton")
    }
}

impl FromLua for GamepadButton {
    fn from_lua(value: mlua::Value, _: &mlua::Lua) -> mlua::Result<Self> {
        from_name(&value, "GamepadButton")
    }
}

impl FromLua for Control {
    fn from_lua(value: mlua::Value, _: &mlua::Lua) -> mlua::Result<Self> {
        from_name(&value, "Control")
    }
}

impl IntoLua for Control {
    fn into_lua(self, lua: &mlua::Lua) -> mlua::Result<mlua::Value> {
        self.name().into_lua(lua)
    }
}

/// `color` as a number `0xRRGGBBAA`, its components rounded to bytes, which converts back faster
/// than a string or a table.
pub(crate) fn packed_color(color: Color) -> u32 {
    u32::from_be_bytes(color.to_rgba8())
}

/// The color a number `0xRRGGBBAA` stands for, if it's one.
pub(crate) fn unpacked_color(number: f64) -> Option<Color> {
    if !(0.0..=f64::from(u32::MAX)).contains(&number) || number.fract() != 0.0 {
        return None;
    }
    let [r, g, b, a] = (number as u32).to_be_bytes();
    Some(Color::rgba8(r, g, b, a))
}

impl FromLua for Color {
    fn from_lua(value: mlua::Value, _: &mlua::Lua) -> mlua::Result<Self> {
        match &value {
            mlua::Value::Integer(number) => {
                unpacked_color(*number as f64).ok_or_else(|| not_a_color(&value))
            }
            mlua::Value::Number(number) => {
                unpacked_color(*number).ok_or_else(|| not_a_color(&value))
            }
            mlua::Value::String(hex) => {
                let hex = hex.to_str()?;
                parse_hex(&hex).ok_or_else(|| {
                    let message =
                        format!(r##"`{hex}` is not a color like "#f2c14e" or "#00000080""##);
                    conversion_error(&value, "Color", message)
                })
            }
            mlua::Value::Table(table) => Ok(Color::rgba(
                table.get("r")?,
                table.get("g")?,
                table.get("b")?,
                table.get::<Option<f32>>("a")?.unwrap_or(1.0),
            )),
            _ => Err(not_a_color(&value)),
        }
    }
}

fn not_a_color(value: &mlua::Value) -> mlua::Error {
    let message = r##"expected a hex string such as "#f2c14e", a table { r, g, b, a }, or a number such as 0xf2c14eff"##;
    conversion_error(value, "Color", message.into())
}

impl FromLua for PlaySettings {
    fn from_lua(value: mlua::Value, _: &mlua::Lua) -> mlua::Result<Self> {
        let defaults = Self::default();
        let settings = match &value {
            mlua::Value::Nil => defaults,
            mlua::Value::Table(table) => Self {
                volume: table
                    .get::<Option<f32>>("volume")?
                    .unwrap_or(defaults.volume),
                speed: table.get::<Option<f32>>("speed")?.unwrap_or(defaults.speed),
                pan: table.get::<Option<f32>>("pan")?.unwrap_or(defaults.pan),
                looping: table
                    .get::<Option<bool>>("looping")?
                    .unwrap_or(defaults.looping),
                fade_in: table
                    .get::<Option<f32>>("fade_in")?
                    .unwrap_or(defaults.fade_in),
            },
            _ => {
                let message = "expected a table { volume, speed, pan, looping, fade_in }".into();
                return Err(conversion_error(&value, "PlaySettings", message));
            }
        };
        match settings.problem() {
            Some(message) => Err(conversion_error(&value, "PlaySettings", message)),
            None => Ok(settings),
        }
    }
}

impl FromLua for StreamSettings {
    fn from_lua(value: mlua::Value, _: &mlua::Lua) -> mlua::Result<Self> {
        let defaults = Self::default();
        match &value {
            mlua::Value::Nil => Ok(defaults),
            mlua::Value::Table(table) => Ok(Self {
                channels: match table.get::<Option<f64>>("channels")? {
                    None => defaults.channels,
                    Some(1.0) => 1,
                    Some(2.0) => 2,
                    Some(channels) => {
                        let message = format!("a stream has 1 channel or 2, not {channels}");
                        return Err(conversion_error(&value, "StreamSettings", message));
                    }
                },
                volume: table
                    .get::<Option<f32>>("volume")?
                    .unwrap_or(defaults.volume),
                fade_in: table
                    .get::<Option<f32>>("fade_in")?
                    .unwrap_or(defaults.fade_in),
                music: table
                    .get::<Option<bool>>("music")?
                    .unwrap_or(defaults.music),
            }),
            _ => {
                let message = "expected a table { channels, volume, fade_in, music }".into();
                Err(conversion_error(&value, "StreamSettings", message))
            }
        }
    }
}

impl mlua::UserData for Font {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("scaled", |_, font, scale: f32| {
            font.try_scaled(scale).map_err(mlua::Error::runtime)
        });
        methods.add_method("measure", |_, font, text: mlua::LuaString| {
            let [width, height] = font.measure(&text.to_str()?);
            Ok((width, height))
        });
        methods.add_method("line_height", |_, font, ()| Ok(font.line_height()));
        methods.add_method(
            "wrap",
            |_, font, (text, max_width): (mlua::LuaString, f32)| {
                Ok(font.wrap(&text.to_str()?, max_width))
            },
        );
        methods.add_method(
            "layout",
            |_, font, (text, max_width): (mlua::LuaString, Option<f32>)| {
                Ok(font.layout(&text.to_str()?, max_width))
            },
        );
    }
}

impl mlua::UserData for TextLayout {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("size", |_, layout, ()| {
            let [width, height] = layout.size();
            Ok((width, height))
        });
        methods.add_method("glyph_count", |_, layout, ()| Ok(layout.glyph_count()));
        methods.add_method("line_count", |_, layout, ()| Ok(layout.line_count()));
    }
}

impl mlua::UserData for Sound {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("duration", |_, sound, ()| Ok(sound.duration()));
    }
}

/// A song, whose methods tell what's in it, at any time.
impl mlua::UserData for Song {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("sections", |_, song, ()| {
            Ok(song.sections().map(str::to_owned).collect::<Vec<_>>())
        });
        methods.add_method("tracks", |_, song, ()| {
            Ok(song.tracks().map(str::to_owned).collect::<Vec<_>>())
        });
        methods.add_method("start", |_, song, ()| Ok(song.start().to_owned()));
        methods.add_method("tempo", |_, song, ()| Ok(song.tempo()));
        methods.add_method("meter", |_, song, ()| {
            let [beats, note] = song.meter();
            Ok((beats, note))
        });
        methods.add_method("bars", |_, song, section: String| {
            Ok(song.section_bars(&section))
        });
        methods.add_method("markers", |_, song, section: String| {
            Ok(song
                .markers(&section)
                .map(|markers| markers.map(str::to_owned).collect::<Vec<_>>()))
        });
    }
}

impl FromLua for SongSettings {
    fn from_lua(value: mlua::Value, _: &mlua::Lua) -> mlua::Result<Self> {
        let defaults = Self::default();
        match &value {
            mlua::Value::Nil => Ok(defaults),
            mlua::Value::Table(table) => Ok(Self {
                volume: table
                    .get::<Option<f32>>("volume")?
                    .unwrap_or(defaults.volume),
                fade_in: table
                    .get::<Option<f32>>("fade_in")?
                    .unwrap_or(defaults.fade_in),
                section: table.get::<Option<String>>("section")?,
                beat: table.get::<Option<f64>>("beat")?.unwrap_or(defaults.beat),
            }),
            _ => {
                let message = "expected a table { volume, fade_in, section, beat }".into();
                Err(conversion_error(&value, "SongSettings", message))
            }
        }
    }
}

/// A folder the player picked, whose methods work at any time. Its path isn't among them: a
/// script names what's in it by paths relative to it.
impl mlua::UserData for Folder {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("name", |_, folder, ()| Ok(folder.name()));
        methods.add_method("list", |_, folder, path: Option<String>| {
            folder
                .list(path.as_deref().unwrap_or_default())
                .map_err(mlua::Error::external)
        });
        methods.add_method("read", |lua, folder, path: String| {
            match folder.read(&path).map_err(mlua::Error::external)? {
                Some(contents) => Ok(mlua::Value::String(lua.create_string(contents)?)),
                None => Ok(mlua::Value::Nil),
            }
        });
        methods.add_method(
            "write",
            |_, folder, (path, contents): (String, mlua::LuaString)| {
                folder
                    .write(&path, &contents.as_bytes())
                    .map_err(mlua::Error::external)
            },
        );
        methods.add_method("rename", |_, folder, (from, to): (String, String)| {
            folder.rename(&from, &to).map_err(mlua::Error::external)
        });
        methods.add_method("remove", |_, folder, path: String| {
            folder.remove(&path).map_err(mlua::Error::external)
        });
        methods.add_method("repository", |_, folder, ()| {
            folder.repository().map_err(mlua::Error::external)
        });
        methods.add_meta_method(
            mlua::MetaMethod::Eq,
            |_, folder, other: mlua::AnyUserData| {
                Ok(other
                    .borrow::<Folder>()
                    .is_ok_and(|other| *other == *folder))
            },
        );
        methods.add_meta_method(mlua::MetaMethod::ToString, |_, folder, ()| {
            Ok(format!("Folder({})", folder.name()))
        });
    }
}

impl mlua::UserData for Repository {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("branch", |_, repository, ()| {
            repository.branch().map_err(mlua::Error::external)
        });
        methods.add_method("branches", |_, repository, ()| {
            repository.branches().map_err(mlua::Error::external)
        });
        methods.add_method(
            "read",
            |lua, repository, (version, path): (String, String)| {
                let read = repository.read(&version, &path);
                match read.map_err(mlua::Error::external)? {
                    Some(contents) => Ok(mlua::Value::String(lua.create_string(contents)?)),
                    None => Ok(mlua::Value::Nil),
                }
            },
        );
        methods.add_method(
            "history",
            |_, repository, (path, limit): (String, usize)| {
                repository
                    .history(&path, limit)
                    .map_err(mlua::Error::external)
            },
        );
        methods.add_meta_method(mlua::MetaMethod::ToString, |_, repository, ()| {
            Ok(format!("Repository({})", repository.folder().name()))
        });
    }
}

impl IntoLua for Commit {
    fn into_lua(self, lua: &mlua::Lua) -> mlua::Result<mlua::Value> {
        let table = lua.create_table()?;
        table.set("id", self.id)?;
        table.set("summary", self.summary)?;
        table.set("author", self.author)?;
        table.set("time", self.time)?;
        Ok(mlua::Value::Table(table))
    }
}

impl IntoLua for Entry {
    fn into_lua(self, lua: &mlua::Lua) -> mlua::Result<mlua::Value> {
        let table = lua.create_table()?;
        table.set("path", self.path)?;
        let kind = match self.kind {
            EntryKind::File => "file",
            EntryKind::Folder => "folder",
        };
        table.set("kind", kind)?;
        table.set("size", self.size)?;
        table.set("modified", self.modified)?;
        Ok(mlua::Value::Table(table))
    }
}

impl IntoLua for Rect {
    fn into_lua(self, lua: &mlua::Lua) -> mlua::Result<mlua::Value> {
        let table = lua.create_table()?;
        table.set("x", self.x)?;
        table.set("y", self.y)?;
        table.set("width", self.w)?;
        table.set("height", self.h)?;
        Ok(mlua::Value::Table(table))
    }
}

impl FromLua for Rect {
    fn from_lua(value: mlua::Value, _: &mlua::Lua) -> mlua::Result<Self> {
        match &value {
            mlua::Value::Table(table) => Ok(Rect::new(
                table.get("x")?,
                table.get("y")?,
                table.get("width")?,
                table.get("height")?,
            )),
            _ => {
                let message = "expected a table { x, y, width, height }".into();
                Err(conversion_error(&value, "Rect", message))
            }
        }
    }
}

impl mlua::UserData for Sprite {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("size", |_, sprite, ()| {
            Ok((sprite.width(), sprite.height()))
        });
        methods.add_method("flipped_x", |_, sprite, ()| Ok(sprite.clone().flipped_x()));
        methods.add_method("flipped_y", |_, sprite, ()| Ok(sprite.clone().flipped_y()));
    }
}

impl mlua::UserData for SpriteSheet {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("sprite", |_, sheet, (column, row): (u32, u32)| {
            sheet.try_sprite(column, row).map_err(mlua::Error::runtime)
        });
        methods.add_method("size", |_, sheet, ()| Ok((sheet.columns(), sheet.rows())));
    }
}

impl mlua::UserData for Texture {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("size", |_, texture, ()| {
            Ok((texture.width(), texture.height()))
        });
        methods.add_method("sprite", |_, texture, ()| Ok(texture.sprite()));
        methods.add_method("write", |_, texture, pixels: mlua::Buffer| {
            texture
                .write(&pixels.to_vec())
                .map_err(mlua::Error::runtime)
        });
    }
}

impl mlua::UserData for Animation {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("frame", |_, animation, time: f32| {
            Ok(animation.frame(time).clone())
        });
        methods.add_method("frame_index", |_, animation, time: f32| {
            Ok(animation.frame_index(time) + 1)
        });
        methods.add_method("frame_count", |_, animation, ()| {
            Ok(animation.frames().len())
        });
        methods.add_method("duration", |_, animation, ()| Ok(animation.duration()));
        methods.add_method("is_finished", |_, animation, time: f32| {
            Ok(animation.is_finished(time))
        });
        methods.add_method("once", |_, animation, ()| Ok(animation.clone().once()));
        methods.add_method("flipped_x", |_, animation, ()| {
            Ok(animation.clone().flipped_x())
        });
        methods.add_method("flipped_y", |_, animation, ()| {
            Ok(animation.clone().flipped_y())
        });
    }
}

impl mlua::UserData for Mesh {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("triangle_count", |_, mesh, ()| Ok(mesh.triangle_count()));
        methods.add_method("bounds", |_, mesh, ()| Ok(corners(mesh.bounds())));
    }
}

impl mlua::UserData for Model {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("triangle_count", |_, model, ()| Ok(model.triangle_count()));
        methods.add_method(
            "bounds",
            |_, model, pose: Option<mlua::UserDataRef<Pose>>| {
                Ok(corners(match pose {
                    Some(pose) => model.posed_bounds(&pose),
                    None => model.bounds(),
                }))
            },
        );
        methods.add_method("parts", |_, model, ()| Ok(model.parts().to_vec()));
        methods.add_method("joints", |_, model, ()| {
            Ok(model
                .joints()
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>())
        });
        methods.add_method("has_node", |_, model, name: String| {
            Ok(model.node(&name).is_some())
        });
        methods.add_method("node", |_, model, (name, position, options): NodeArgs| {
            let placed = model.node(&name.to_str()?);
            let placed = placed.map(|at| placed_by(at, position, options.as_ref()));
            Ok(axes(placed.transpose()?))
        });
        methods.add_method("clips", |_, model, ()| Ok(model.clips().to_vec()));
        methods.add_method("clip", |_, model, name: String| {
            Ok(model.clip(&name).cloned())
        });
        methods.add_method("new_pose", |_, model, ()| {
            Ok(model.skeleton().map(|skeleton| skeleton.rest()))
        });
    }
}

impl mlua::UserData for ModelPart {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("node", |_, part, ()| {
            Ok(part.node.as_deref().map(str::to_owned))
        });
        methods.add_method("material", |_, part, ()| {
            Ok(part.material.as_deref().map(str::to_owned))
        });
        methods.add_method("color", |_, part, ()| Ok(packed_color(part.color)));
        methods.add_method("has_binding", |_, part, ()| Ok(part.binding.is_some()));
        type PosedRay = (mlua::UserDataRef<Pose>, mlua::Vector, mlua::Vector);
        let scratch = RefCell::new(Vec::new());
        methods.add_method(
            "hit_posed",
            move |_, part, (pose, origin, direction): PosedRay| {
                let ray = crate::graphics::Ray {
                    origin: vector3(origin),
                    direction: vector3(direction),
                };
                let mut boxes = scratch.borrow_mut();
                boxes.clear();
                part.posed_boxes(&pose, &mut boxes);
                Ok(boxes
                    .iter()
                    .filter_map(|bounds| ray.hit_box(bounds))
                    .min_by(f32::total_cmp))
            },
        );
    }
}

impl mlua::UserData for ModelClip {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("name", |_, clip, ()| Ok(clip.name().to_owned()));
        methods.add_method("duration", |_, clip, ()| Ok(clip.duration()));
    }
}

impl mlua::UserData for Pose {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method_mut("reset", |_, pose, ()| {
            pose.reset();
            Ok(())
        });
        methods.add_method_mut(
            "sample",
            |_, pose, (clip, time): (mlua::UserDataRef<ModelClip>, f32)| {
                if !time.is_finite() {
                    return Err(mlua::Error::runtime("a clip's sample time must be finite"));
                }
                pose.sample(&clip, time);
                Ok(())
            },
        );
        type MixArgs = (
            mlua::AnyUserData,
            mlua::AnyUserData,
            f32,
            Option<mlua::LuaString>,
        );
        methods.add_function("mix", |_, (this, other, amount, from): MixArgs| {
            if !(0.0..=1.0).contains(&amount) {
                return Err(mlua::Error::runtime(
                    "a pose's mix amount must be from 0 to 1",
                ));
            }
            let mut pose = this.borrow_mut::<Pose>()?;
            let from = match from {
                Some(name) => Some(node_named(&pose, &name.to_str()?)?),
                None => None,
            };
            if this != other {
                let other = other.borrow::<Pose>()?;
                match from {
                    Some(node) => pose.mix_from(&other, amount, node),
                    None => pose.mix(&other, amount),
                }
            }
            Ok(())
        });
        methods.add_method("placed", |_, pose, (name, position, options): NodeArgs| {
            let placed = pose.node(&name.to_str()?);
            let placed = placed.map(|at| placed_by(at, position, options.as_ref()));
            Ok(axes(placed.transpose()?))
        });
        methods.add_method("copy", |_, pose, ()| Ok(pose.clone()));
        methods.add_method_mut(
            "turn",
            |_, pose, (name, axis, angle): (mlua::LuaString, mlua::Vector, f32)| {
                let node = node_named(pose, &name.to_str()?)?;
                let axis = vector3(axis);
                if normalize3(axis).is_none() {
                    return Err(mlua::Error::runtime(
                        "a turn's axis must be finite and have a direction",
                    ));
                }
                if !angle.is_finite() {
                    return Err(mlua::Error::runtime("a turn's angle must be finite"));
                }
                pose.turn(node, axis, angle);
                Ok(())
            },
        );
        methods.add_method_mut(
            "shift",
            |_, pose, (name, offset): (mlua::LuaString, mlua::Vector)| {
                let node = node_named(pose, &name.to_str()?)?;
                let offset = vector3(offset);
                if !offset.iter().all(|v| v.is_finite()) {
                    return Err(mlua::Error::runtime("a shift's offset must be finite"));
                }
                pose.shift(node, offset);
                Ok(())
            },
        );
    }
}

/// The node of `pose`'s skeleton named `name`, the first of the name.
fn node_named(pose: &Pose, name: &str) -> mlua::Result<usize> {
    pose.skeleton().find(name).ok_or_else(|| {
        mlua::Error::runtime(format!("the pose's skeleton has no node named `{name}`"))
    })
}

/// How a table of options turns and stretches what's placed in 3D about its origin: scaled by
/// `scale`, a number or a vector of one for each axis, rolled about `z` by `roll`, pitched
/// about `x` by `pitch` and turned about `y` by `yaw`; or by `axes`, the three vectors its `x`,
/// `y` and `z` go to, as `pose:placed` gives them, which say all of that. Nothing for none.
pub(crate) fn orientation(options: Option<&mlua::Table>) -> mlua::Result<Affine3> {
    let Some(options) = options else {
        return Ok(Affine3::IDENTITY);
    };
    let angle = |name: &str| options.get::<Option<f32>>(name);
    let [yaw, pitch, roll] = [angle("yaw")?, angle("pitch")?, angle("roll")?];
    let scale = match options.get::<mlua::Value>("scale")? {
        mlua::Value::Nil => None,
        mlua::Value::Vector(scale) => Some(vector3(scale)),
        mlua::Value::Number(scale) => Some([scale as f32; 3]),
        mlua::Value::Integer(scale) => Some([scale as f32; 3]),
        _ => {
            let message = "a scale is a number, or a vector to scale each axis";
            return Err(mlua::Error::runtime(message));
        }
    };
    let Some(axes) = options.get::<Option<mlua::Table>>("axes")? else {
        return Ok(Affine3::from_rotation_y(yaw.unwrap_or(0.0))
            * Affine3::from_rotation_x(pitch.unwrap_or(0.0))
            * Affine3::from_rotation_z(roll.unwrap_or(0.0))
            * Affine3::from_scale(scale.unwrap_or([1.0; 3])));
    };
    if yaw.is_some() || pitch.is_some() || roll.is_some() || scale.is_some() {
        return Err(mlua::Error::runtime(
            "axes say how it's turned and stretched: give them, or yaw, pitch, roll and scale, \
             not both",
        ));
    }
    let three = "axes are three vectors, where its x, y and z go";
    if axes.raw_len() != 3 {
        return Err(mlua::Error::runtime(three));
    }
    let axis = |i: usize| -> mlua::Result<[f32; 3]> {
        let axis = axes.get::<mlua::Value>(i)?;
        match axis {
            mlua::Value::Vector(axis) if vector3(axis).iter().all(|v| v.is_finite()) => {
                Ok(vector3(axis))
            }
            _ => Err(mlua::Error::runtime(three)),
        }
    };
    Ok(Affine3 {
        x_axis: axis(1)?,
        y_axis: axis(2)?,
        z_axis: axis(3)?,
        translation: [0.0; 3],
    })
}

/// Where what `options` places at `position` puts what's at `at` in it, as a model drawn there
/// with those options puts a node of it.
fn placed_by(
    at: Affine3,
    position: Option<mlua::Vector>,
    options: Option<&mlua::Table>,
) -> mlua::Result<Affine3> {
    if position.is_none() && options.is_none() {
        return Ok(at);
    }
    let position = position.map_or([0.0; 3], vector3);
    Ok(Affine3::from_translation(position) * orientation(options)? * at)
}

/// A node's origin, then its `x`, `y` and `z` axes, or nothing for none.
type Axes = (
    Option<mlua::Vector>,
    Option<mlua::Vector>,
    Option<mlua::Vector>,
    Option<mlua::Vector>,
);

fn axes(placed: Option<Affine3>) -> Axes {
    match placed {
        Some(Affine3 {
            x_axis,
            y_axis,
            z_axis,
            translation,
        }) => (
            Some(vector(translation)),
            Some(vector(x_axis)),
            Some(vector(y_axis)),
            Some(vector(z_axis)),
        ),
        None => (None, None, None, None),
    }
}

/// A node's name, then where the model it's in is placed, and how, as a draw takes them.
type NodeArgs = (mlua::LuaString, Option<mlua::Vector>, Option<mlua::Table>);

/// A box's least and greatest corners, as vectors, or nothing for none.
fn corners(bounds: Option<Bounds3>) -> (Option<mlua::Vector>, Option<mlua::Vector>) {
    match bounds {
        Some(bounds) => (Some(vector(bounds.min)), Some(vector(bounds.max))),
        None => (None, None),
    }
}

/// The vertical field of view of a camera given none, in radians: about 46 degrees.
pub(crate) const DEFAULT_FOV: f32 = 0.8;

impl FromLua for Camera3d {
    fn from_lua(value: mlua::Value, _: &mlua::Lua) -> mlua::Result<Self> {
        let mlua::Value::Table(table) = &value else {
            let message = "expected a table { position, target, ... }".into();
            return Err(conversion_error(&value, "Camera3d", message));
        };
        let position: mlua::Vector = table.get("position")?;
        let target: mlua::Vector = table.get("target")?;
        let up: Option<mlua::Vector> = table.get("up")?;
        let fov: Option<f32> = table.get("fov")?;
        let height: Option<f32> = table.get("height")?;
        let projection = match (fov, height) {
            (Some(_), Some(_)) => {
                let message = "a camera has a fov, for perspective, or a height, not both";
                return Err(mlua::Error::runtime(message));
            }
            (_, Some(height)) => Projection::Orthographic { height },
            (fov, None) => Projection::Perspective {
                fov_y: fov.unwrap_or(DEFAULT_FOV),
            },
        };
        let mut camera = Camera3d {
            projection,
            ..Camera3d::perspective(vector3(position), vector3(target), DEFAULT_FOV)
        };
        if let Some(up) = up {
            camera.up = vector3(up);
        }
        camera.near = table.get::<Option<f32>>("near")?.unwrap_or(camera.near);
        camera.far = table.get::<Option<f32>>("far")?.unwrap_or(camera.far);
        match camera.problem() {
            Some(problem) => Err(mlua::Error::runtime(problem)),
            None => Ok(camera),
        }
    }
}

impl FromLua for Lighting {
    fn from_lua(value: mlua::Value, _: &mlua::Lua) -> mlua::Result<Self> {
        let mlua::Value::Table(table) = &value else {
            let message =
                "expected a table { direction, color, ambient, shadows, highlights }".into();
            return Err(conversion_error(&value, "Lighting", message));
        };
        let default = Lighting::default();
        Ok(Lighting {
            direction: table
                .get::<Option<mlua::Vector>>("direction")?
                .map_or(default.direction, vector3),
            color: table
                .get::<Option<Color>>("color")?
                .unwrap_or(default.color),
            ambient: table
                .get::<Option<Color>>("ambient")?
                .unwrap_or(default.ambient),
            shadows: table.get("shadows")?,
            highlights: table.get("highlights")?,
        })
    }
}

impl FromLua for Highlights {
    /// A table of a `most`, and a `knee` unless it's [`Highlights::KNEE`].
    fn from_lua(value: mlua::Value, _: &mlua::Lua) -> mlua::Result<Self> {
        let mlua::Value::Table(table) = &value else {
            let message = "expected a table { most, knee }".into();
            return Err(conversion_error(&value, "Highlights", message));
        };
        let Some(most) = table.get::<Option<f32>>("most")? else {
            let message = "a view's highlights have a `most`, how many times white light can be \
                           on a surface";
            return Err(mlua::Error::runtime(message));
        };
        let highlights = Highlights {
            most,
            knee: table
                .get::<Option<f32>>("knee")?
                .unwrap_or(Highlights::KNEE),
        };
        match highlights.problem() {
            Some(problem) => Err(mlua::Error::runtime(problem)),
            None => Ok(highlights),
        }
    }
}

impl FromLua for SunShadows {
    /// A table of a `reach`, and a `darkness` unless it's 1.
    fn from_lua(value: mlua::Value, _: &mlua::Lua) -> mlua::Result<Self> {
        let mlua::Value::Table(table) = &value else {
            let message = "expected a table { reach, darkness }".into();
            return Err(conversion_error(&value, "SunShadows", message));
        };
        let Some(reach) = table.get::<Option<f32>>("reach")? else {
            let message = "a sun's shadows have a `reach`, how far from what the camera looks \
                           at they fall";
            return Err(mlua::Error::runtime(message));
        };
        let shadows = SunShadows {
            reach,
            darkness: table.get::<Option<f32>>("darkness")?.unwrap_or(1.0),
        };
        match shadows.problem() {
            Some(problem) => Err(mlua::Error::runtime(problem)),
            None => Ok(shadows),
        }
    }
}

impl FromLua for Fog {
    /// A table of a `far`, and a `color` and a `near` unless they're white and 0.
    fn from_lua(value: mlua::Value, _: &mlua::Lua) -> mlua::Result<Self> {
        let mlua::Value::Table(table) = &value else {
            let message = "expected a table { color, near, far }".into();
            return Err(conversion_error(&value, "Fog", message));
        };
        let Some(far) = table.get::<Option<f32>>("far")? else {
            let message = "a fog has a `far`, how far off there's nothing but fog";
            return Err(mlua::Error::runtime(message));
        };
        let fog = Fog {
            color: table.get::<Option<Color>>("color")?.unwrap_or(Color::WHITE),
            near: table.get::<Option<f32>>("near")?.unwrap_or(0.0),
            far,
        };
        match fog.problem() {
            Some(problem) => Err(mlua::Error::runtime(problem)),
            None => Ok(fog),
        }
    }
}

impl IntoLua for Fog {
    /// A table `{ color, near, far }`, its color a number `0xRRGGBBAA`.
    fn into_lua(self, lua: &mlua::Lua) -> mlua::Result<mlua::Value> {
        let table = lua.create_table_with_capacity(0, 3)?;
        table.set("color", packed_color(self.color))?;
        table.set("near", self.near)?;
        table.set("far", self.far)?;
        Ok(mlua::Value::Table(table))
    }
}

impl FromLua for Sky {
    /// A table of any of `zenith`, `horizon`, `ground` and `band`: black at the horizon, the
    /// horizon's color up and down, and a band of a quarter turn where they're left out.
    fn from_lua(value: mlua::Value, _: &mlua::Lua) -> mlua::Result<Self> {
        let mlua::Value::Table(table) = &value else {
            let message = "expected a table { zenith, horizon, ground, band }".into();
            return Err(conversion_error(&value, "Sky", message));
        };
        let horizon = table
            .get::<Option<Color>>("horizon")?
            .unwrap_or(Color::BLACK);
        let sky = Sky {
            zenith: table.get::<Option<Color>>("zenith")?.unwrap_or(horizon),
            horizon,
            ground: table.get::<Option<Color>>("ground")?.unwrap_or(horizon),
            band: table.get::<Option<f32>>("band")?.unwrap_or(Sky::WHOLE_BAND),
        };
        match sky.problem() {
            Some(problem) => Err(mlua::Error::runtime(problem)),
            None => Ok(sky),
        }
    }
}

impl IntoLua for Sky {
    /// A table `{ zenith, horizon, ground, band }`, its colors numbers `0xRRGGBBAA`.
    fn into_lua(self, lua: &mlua::Lua) -> mlua::Result<mlua::Value> {
        let table = lua.create_table_with_capacity(0, 4)?;
        table.set("zenith", packed_color(self.zenith))?;
        table.set("horizon", packed_color(self.horizon))?;
        table.set("ground", packed_color(self.ground))?;
        table.set("band", self.band)?;
        Ok(mlua::Value::Table(table))
    }
}

/// Changes the settings of `light` that `table` gives, any of `color`, `range`, `energy`,
/// `cone`, `edge`, `shadows` and `bounds`, `false` taking its box away, failing if it couldn't
/// then light anything.
fn light_settings(table: &mlua::Table, light: &mut LightDef) -> mlua::Result<()> {
    match table.get::<mlua::Value>("bounds")? {
        mlua::Value::Nil => {}
        mlua::Value::Boolean(false) => light.bounds = None,
        mlua::Value::Table(numbers) => {
            let shape = "a light's `bounds` is six finite numbers, a box's least corner and then \
                         its most, { x0, y0, z0, x1, y1, z1 }, or false for none";
            let numbers = numbers
                .sequence_values::<f32>()
                .collect::<mlua::Result<Vec<f32>>>()
                .map_err(|_| mlua::Error::runtime(shape))?;
            match <[f32; 6]>::try_from(numbers) {
                Ok([x0, y0, z0, x1, y1, z1])
                    if [x0, y0, z0, x1, y1, z1].iter().all(|n| n.is_finite()) =>
                {
                    light.bounds = Some(Bounds3 {
                        min: [x0, y0, z0],
                        max: [x1, y1, z1],
                    });
                }
                _ => return Err(mlua::Error::runtime(shape)),
            }
        }
        _ => {
            let message = "a light's `bounds` is six numbers, { x0, y0, z0, x1, y1, z1 }, or false";
            return Err(mlua::Error::runtime(message));
        }
    }
    if let Some(color) = table.get::<Option<Color>>("color")? {
        light.color = color;
    }
    if let Some(range) = table.get::<Option<f32>>("range")? {
        light.range = range;
    }
    if let Some(energy) = table.get::<Option<f32>>("energy")? {
        light.energy = energy;
    }
    if let Some(cone) = table.get::<Option<f32>>("cone")? {
        light.cone = Some(cone);
    }
    if let Some(edge) = table.get::<Option<f32>>("edge")? {
        light.edge = edge;
    }
    if let Some(shadows) = table.get::<Option<bool>>("shadows")? {
        light.shadows = shadows;
    }
    match light.problem() {
        Some(problem) => Err(mlua::Error::runtime(format!("a light: {problem}"))),
        None => Ok(()),
    }
}

impl FromLua for Light {
    /// A light of a view drawn without a scene: a table of a `position`, the settings a light
    /// node has, its `bounds` in the world's coordinates, and for a spot light, a `direction`.
    fn from_lua(value: mlua::Value, _: &mlua::Lua) -> mlua::Result<Self> {
        let mlua::Value::Table(table) = &value else {
            let message = "expected a table { position, color, range, energy, direction, cone, edge, shadows, bounds }";
            return Err(conversion_error(&value, "Light", message.into()));
        };
        let Some(position) = table.get::<Option<mlua::Vector>>("position")? else {
            return Err(mlua::Error::runtime("a light has a `position`, a vector"));
        };
        let mut settings = LightDef::default();
        light_settings(table, &mut settings)?;
        let direction = table.get::<Option<mlua::Vector>>("direction")?;
        if settings.cone.is_some() && direction.is_none() {
            let message = "a light with a `cone` has a `direction`, the way it shines";
            return Err(mlua::Error::runtime(message));
        }
        let direction = direction.map_or([0.0, 0.0, 1.0], vector3);
        let Some(light) = settings.light(vector3(position), direction, Affine3::IDENTITY) else {
            return Err(mlua::Error::runtime(
                "a light's bounds have no room in them",
            ));
        };
        match light.problem() {
            Some(problem) => Err(mlua::Error::runtime(problem)),
            None => Ok(light),
        }
    }
}

impl IntoLua for LightDef {
    /// A table `{ color, range, energy, cone, edge, shadows, bounds }`, its color a number
    /// `0xRRGGBBAA`, and `cone` left out of a point light's, and `bounds`, six numbers, of one
    /// that doesn't keep to a box.
    fn into_lua(self, lua: &mlua::Lua) -> mlua::Result<mlua::Value> {
        let table = lua.create_table_with_capacity(0, 7)?;
        table.set("color", packed_color(self.color))?;
        table.set("range", self.range)?;
        table.set("energy", self.energy)?;
        table.set("cone", self.cone)?;
        table.set("edge", self.edge)?;
        table.set("shadows", self.shadows)?;
        if let Some(Bounds3 { min, max }) = self.bounds {
            let [[x0, y0, z0], [x1, y1, z1]] = [min, max];
            table.set("bounds", [x0, y0, z0, x1, y1, z1])?;
        }
        Ok(mlua::Value::Table(table))
    }
}

/// A Luau vector's components.
pub(crate) fn vector3(vector: mlua::Vector) -> [f32; 3] {
    [vector.x(), vector.y(), vector.z()]
}

/// A Luau vector of `x`, `y` and `z`.
fn vector([x, y, z]: [f32; 3]) -> mlua::Vector {
    mlua::Vector::new(x, y, z)
}

impl IntoLua for Camera3d {
    /// A table `{ position, target, up, fov, near, far }`, with `height` for `fov` if it's
    /// orthographic, as cameras are read.
    fn into_lua(self, lua: &mlua::Lua) -> mlua::Result<mlua::Value> {
        let table = lua.create_table_with_capacity(0, 6)?;
        table.set("position", vector(self.position))?;
        table.set("target", vector(self.target))?;
        table.set("up", vector(self.up))?;
        match self.projection {
            Projection::Perspective { fov_y } => table.set("fov", fov_y)?,
            Projection::Orthographic { height } => table.set("height", height)?,
        }
        table.set("near", self.near)?;
        table.set("far", self.far)?;
        Ok(mlua::Value::Table(table))
    }
}

impl IntoLua for Lighting {
    /// A table `{ direction, color, ambient }`, its colors numbers `0xRRGGBBAA`, with `shadows`,
    /// a table `{ reach, darkness }`, if its sun casts them, and `highlights`, a table
    /// `{ most, knee }`, if its light passes white.
    fn into_lua(self, lua: &mlua::Lua) -> mlua::Result<mlua::Value> {
        let table = lua.create_table_with_capacity(0, 5)?;
        table.set("direction", vector(self.direction))?;
        table.set("color", packed_color(self.color))?;
        table.set("ambient", packed_color(self.ambient))?;
        if let Some(shadows) = self.shadows {
            let sun = lua.create_table_with_capacity(0, 2)?;
            sun.set("reach", shadows.reach)?;
            sun.set("darkness", shadows.darkness)?;
            table.set("shadows", sun)?;
        }
        if let Some(highlights) = self.highlights {
            let past = lua.create_table_with_capacity(0, 2)?;
            past.set("most", highlights.most)?;
            past.set("knee", highlights.knee)?;
            table.set("highlights", past)?;
        }
        Ok(mlua::Value::Table(table))
    }
}

impl FromLua for Tile {
    fn from_lua(value: mlua::Value, _: &mlua::Lua) -> mlua::Result<Self> {
        let mlua::Value::Table(table) = &value else {
            let message = "expected a table { sprite, tint, solid }".into();
            return Err(conversion_error(&value, "Tile", message));
        };
        let sprite: mlua::UserDataRef<Sprite> = table.get("sprite")?;
        Ok(Tile {
            tint: table.get::<Option<Color>>("tint")?.unwrap_or(Color::WHITE),
            solid: table.get::<Option<bool>>("solid")?.unwrap_or(false),
            ..Tile::new(sprite.clone())
        })
    }
}

impl mlua::UserData for Tileset {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method_mut("add", |_, tileset, tile: Tile| Ok(tileset.add(tile).0));
    }
}

/// The most cells a map made by scripts may hold, across all its layers, so a script asking for
/// an enormous map gets an error rather than exhausting memory.
const MAX_TILEMAP_CELLS: u64 = 1 << 24;

/// Fails unless a map `columns` by `rows` with `layers` layers fits in [`MAX_TILEMAP_CELLS`].
pub(crate) fn check_tilemap_size(columns: u32, rows: u32, layers: usize) -> mlua::Result<()> {
    let cells = u64::from(columns) * u64::from(rows) * layers as u64;
    if cells > MAX_TILEMAP_CELLS {
        return Err(mlua::Error::runtime(format!(
            "a {columns}x{rows} map with {layers} layers has {cells} cells, more than the \
             {MAX_TILEMAP_CELLS} a map can hold"
        )));
    }
    Ok(())
}

impl mlua::UserData for Tilemap {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method_mut("add_layer", |_, map, ()| {
            check_tilemap_size(map.columns(), map.rows(), map.layer_count() + 1)?;
            Ok(map.add_layer())
        });
        methods.add_method("layer_count", |_, map, ()| Ok(map.layer_count()));
        methods.add_method("size", |_, map, ()| Ok((map.columns(), map.rows())));
        methods.add_method("get", |_, map, (layer, column, row): (usize, i32, i32)| {
            check_layer(map, layer)?;
            Ok(map.get(layer, [column, row]).map(|id| id.0))
        });
        methods.add_method_mut(
            "set",
            |_, map, (layer, column, row, tile): (usize, i32, i32, Option<u32>)| {
                check_layer(map, layer)?;
                if !map.contains([column, row]) {
                    return Err(mlua::Error::runtime(format!(
                        "tile ({column}, {row}) is outside a {}x{} map",
                        map.columns(),
                        map.rows()
                    )));
                }
                if let Some(id) = tile
                    && id as usize >= map.tileset().len()
                {
                    return Err(mlua::Error::runtime(format!(
                        "the map's tileset has no tile {id}"
                    )));
                }
                map.set(layer, [column, row], tile.map(TileId));
                Ok(())
            },
        );
        methods.add_method("contains", |_, map, (column, row): (i32, i32)| {
            Ok(map.contains([column, row]))
        });
        methods.add_method("is_solid", |_, map, (column, row): (i32, i32)| {
            Ok(map.is_solid([column, row]))
        });
        methods.add_method("bounds", |_, map, ()| Ok(map.bounds()));
        methods.add_method("tile_to_world", |_, map, (column, row): (f32, f32)| {
            let [x, y] = map.tile_to_world([column, row]);
            Ok((x, y))
        });
        methods.add_method("world_to_tile", |_, map, (x, y): (f32, f32)| {
            let [column, row] = map.world_to_tile([x, y]);
            Ok((column, row))
        });
    }
}

/// Fails unless `map` has a layer `layer`.
pub(crate) fn check_layer(map: &Tilemap, layer: usize) -> mlua::Result<()> {
    if layer >= map.layer_count() {
        let layers = map.layer_count();
        return Err(mlua::Error::runtime(format!(
            "there's no layer {layer} in a map of {layers} layers"
        )));
    }
    Ok(())
}

/// A node of a [`Scene`], as scripts hold it: the scene, shared with every other node of it that
/// scripts hold, and which node it is. `scene.load` hands scripts a scene's root, and its methods
/// lead to the rest.
#[derive(Clone)]
pub struct SceneNode {
    scene: Rc<RefCell<Scene>>,
    id: NodeId,
}

impl SceneNode {
    /// The root of `scene`, which becomes shared by every node scripts reach from it.
    pub fn root(scene: Scene) -> Self {
        let id = scene.root();
        Self::new(Rc::new(RefCell::new(scene)), id)
    }

    /// The node `id` of `scene`.
    pub fn new(scene: Rc<RefCell<Scene>>, id: NodeId) -> Self {
        Self { scene, id }
    }

    pub fn scene(&self) -> &Rc<RefCell<Scene>> {
        &self.scene
    }

    pub fn id(&self) -> NodeId {
        self.id
    }

    /// Another node of the same scene.
    fn at(&self, id: NodeId) -> Self {
        Self::new(Rc::clone(&self.scene), id)
    }

    /// Runs `f` with the scene and which node this is. Fails if the node has been removed.
    pub(crate) fn read<R>(&self, f: impl FnOnce(&Scene, NodeId) -> R) -> mlua::Result<R> {
        let scene = self
            .scene
            .try_borrow()
            .map_err(|_| mlua::Error::runtime("the scene is being changed"))?;
        if !scene.contains_node(self.id) {
            return Err(removed());
        }
        Ok(f(&scene, self.id))
    }

    /// Runs `f` with the scene to change, and which node this is. Fails if the node has been
    /// removed.
    pub(crate) fn write<R>(&self, f: impl FnOnce(&mut Scene, NodeId) -> R) -> mlua::Result<R> {
        let mut scene = self
            .scene
            .try_borrow_mut()
            .map_err(|_| mlua::Error::runtime("the scene is in use"))?;
        if !scene.contains_node(self.id) {
            return Err(removed());
        }
        Ok(f(&mut scene, self.id))
    }

    /// Runs `f` with the node's kind, which must be one that has `what`, such as `"tint"`.
    fn read_kind<R>(&self, what: &str, f: impl FnOnce(&Kind) -> Option<R>) -> mlua::Result<R> {
        self.read(|scene, id| {
            let kind = scene.node(id).kind();
            f(kind).ok_or_else(|| wrong_kind(&scene.describe(id), &a_node_of(kind.name()), what))
        })?
    }

    /// Runs `f` with the node's kind to change, which must be one that has `what`, as
    /// [`SceneNode::read_kind`] does.
    fn write_kind<R>(&self, what: &str, f: impl FnOnce(&mut Kind) -> Option<R>) -> mlua::Result<R> {
        self.write(|scene, id| {
            let kind = scene.node_mut(id).kind_mut();
            let name = kind.name();
            match f(kind) {
                Some(value) => Ok(value),
                // Described only once it's wrong: a setter runs this for every write.
                None => Err(wrong_kind(&scene.describe(id), &a_node_of(name), what)),
            }
        })?
    }

    /// Runs `f` with the tilemap this tilemap node holds, or this tile layer node is a layer of,
    /// and the tilemap node's ID.
    fn read_tilemap<R>(
        &self,
        f: impl FnOnce(&Scene, NodeId, &TilemapNode) -> mlua::Result<R>,
    ) -> mlua::Result<R> {
        self.read(|scene, id| match scene.tilemap(id) {
            Some((map_id, map)) => f(scene, map_id, map),
            None => {
                let is = a_node_of(scene.node(id).kind().name());
                Err(wrong_kind(&scene.describe(id), &is, "tilemap"))
            }
        })?
    }

    /// Fails unless this is a particles node.
    fn check_particles(&self) -> mlua::Result<()> {
        self.read_kind("particles", |kind| {
            matches!(kind, Kind::Particles(_)).then_some(())
        })
    }

    /// Fails unless this is a tile layer node.
    fn check_tile_layer(&self) -> mlua::Result<()> {
        self.read_kind("tiles", |kind| {
            matches!(kind, Kind::TileLayer(_)).then_some(())
        })
    }

    /// Runs `f` with the node and where it's placed in 3D. Fails unless it's in a 3D view.
    fn read_3d<R>(&self, f: impl FnOnce(&Node, Placement3) -> R) -> mlua::Result<R> {
        self.read(|scene, id| {
            let node = scene.node(id);
            match node.placement3() {
                Some(placement) => Ok(f(node, placement)),
                None => Err(not_3d(&scene.describe(id))),
            }
        })?
    }

    /// Runs `f` with the node and where it's placed in 3D, to change them. Fails unless it's in
    /// a 3D view.
    fn write_3d(&self, f: impl FnOnce(&mut Node, &mut Placement3)) -> mlua::Result<()> {
        self.write(|scene, id| {
            let node = scene.node_mut(id);
            let Some(mut placement) = node.placement3() else {
                return Err(not_3d(&scene.describe(id)));
            };
            f(node, &mut placement);
            node.set_placement3(placement).map_err(mlua::Error::runtime)
        })?
    }

    /// Fails if the node is placed in 3D, where `what` isn't, saying `instead` what it has.
    fn check_2d(&self, what: &str, instead: &str) -> mlua::Result<()> {
        self.read(|scene, id| match scene.node(id).placement3() {
            Some(_) => Err(mlua::Error::runtime(format!(
                "{} is placed in 3D, in a 3D view, so it has no {what}: {instead}",
                scene.describe(id)
            ))),
            None => Ok(()),
        })?
    }
}

/// What a node placed in 3D has instead of a rotation or an anchor.
const TURNS_3D: &str = "it turns by yaw, pitch and roll";

fn not_3d(described: &str) -> mlua::Error {
    mlua::Error::runtime(format!(
        "{described} isn't in a 3D view, so it isn't placed in 3D"
    ))
}

fn removed() -> mlua::Error {
    mlua::Error::runtime("the node has been removed from its scene")
}

fn wrong_kind(described: &str, is: &str, what: &str) -> mlua::Error {
    mlua::Error::runtime(format!("{described} is {is}, which has no {what}"))
}

/// Fails unless `dt` is a number of seconds, 0 or more.
fn check_dt(dt: f32) -> mlua::Result<()> {
    if dt.is_finite() && dt >= 0.0 {
        Ok(())
    } else {
        let message = format!("dt must be a number of seconds, 0 or more, not {dt}");
        Err(mlua::Error::runtime(message))
    }
}

impl mlua::UserData for Particles {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method_mut("emit", |_, particles, count: u32| {
            particles.emit(count);
            Ok(())
        });
        methods.add_method_mut("advance", |_, particles, dt: f32| {
            check_dt(dt)?;
            particles.advance(dt);
            Ok(())
        });
        methods.add_method("count", |_, particles, ()| Ok(particles.count()));
        methods.add_method_mut("clear", |_, particles, ()| {
            particles.clear();
            Ok(())
        });
        methods.add_method(
            "is_emitting",
            |_, particles, ()| Ok(particles.is_emitting()),
        );
        methods.add_method_mut("set_emitting", |_, particles, emitting: bool| {
            particles.set_emitting(emitting);
            Ok(())
        });
        methods.add_method("position", |_, particles, ()| {
            let [x, y] = particles.origin().translation;
            Ok((x, y))
        });
        methods.add_method_mut("set_position", |_, particles, (x, y): (f32, f32)| {
            check_finite(&[x, y], "a position")?;
            let origin = Affine {
                translation: [x, y],
                ..particles.origin()
            };
            particles.set_origin(origin, particles.area());
            Ok(())
        });
        methods.add_method_mut("set_rotation", |_, particles, angle: f32| {
            check_finite(&[angle], "a rotation")?;
            let origin = particles.origin();
            let turned = Affine::from_parts_exact(origin.translation, angle, [1.0, 1.0]);
            particles.set_origin(turned, particles.area());
            Ok(())
        });
        // A rect `width` by `height` about where it is, which turns with it.
        methods.add_method_mut(
            "set_spawn_size",
            |_, particles, (width, height): (f32, f32)| {
                check_finite(&[width, height], "a spawn size")?;
                if width < 0.0 || height < 0.0 {
                    return Err(mlua::Error::runtime("a spawn size must be nonnegative"));
                }
                let area = Rect::new(-width / 2.0, -height / 2.0, width, height);
                particles.set_origin(particles.origin(), area);
                Ok(())
            },
        );
        methods.add_method("settings", |lua, particles, ()| {
            (&particle_settings_value(particles.settings())).into_lua(lua)
        });
        methods.add_method_mut("set_settings", |_, particles, change: mlua::Table| {
            let change =
                plain(mlua::Value::Table(change), "the settings").map_err(mlua::Error::runtime)?;
            particle_settings(change, particles.settings())
                .and_then(|settings| particles.set_settings(settings))
                .map_err(mlua::Error::runtime)
        });
        methods.add_method_mut(
            "set_sprite",
            |_, particles, sprite: Option<mlua::UserDataRef<Sprite>>| {
                particles.set_sprite(sprite.map(|sprite| Sprite::clone(&sprite)));
                Ok(())
            },
        );
    }
}

/// An emitter in a 3D view, from `graphics.new_particles`: as a 2D one, placed and turned in 3D.
impl mlua::UserData for Particles3d {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method_mut("emit", |_, particles, count: u32| {
            particles.emit(count);
            Ok(())
        });
        methods.add_method_mut("advance", |_, particles, dt: f32| {
            check_dt(dt)?;
            particles.advance(dt);
            Ok(())
        });
        methods.add_method("count", |_, particles, ()| Ok(particles.count()));
        methods.add_method_mut("clear", |_, particles, ()| {
            particles.clear();
            Ok(())
        });
        methods.add_method(
            "is_emitting",
            |_, particles, ()| Ok(particles.is_emitting()),
        );
        methods.add_method_mut("set_emitting", |_, particles, emitting: bool| {
            particles.set_emitting(emitting);
            Ok(())
        });
        methods.add_method("position", |_, particles, ()| {
            Ok(vector(particles.origin().translation))
        });
        methods.add_method_mut("set_position", |_, particles, position: mlua::Vector| {
            let at = vector3(position);
            check_finite(&at, "a position")?;
            let origin = Affine3 {
                translation: at,
                ..particles.origin()
            };
            particles.set_origin(origin, particles.spawn_size());
            Ok(())
        });
        // Turned as a node in a view is: rolled, then pitched, then turned about `y`.
        methods.add_method_mut(
            "set_orientation",
            |_, particles, (yaw, pitch, roll): (f32, Option<f32>, Option<f32>)| {
                let [pitch, roll] = [pitch.unwrap_or(0.0), roll.unwrap_or(0.0)];
                check_finite(&[yaw, pitch, roll], "an orientation")?;
                let turned = Affine3::from_rotation_y(yaw)
                    * Affine3::from_rotation_x(pitch)
                    * Affine3::from_rotation_z(roll);
                let origin = Affine3 {
                    translation: particles.origin().translation,
                    ..turned
                };
                particles.set_origin(origin, particles.spawn_size());
                Ok(())
            },
        );
        methods.add_method("settings", |lua, particles, ()| {
            (&particle_settings_3d_value(particles.settings())).into_lua(lua)
        });
        methods.add_method_mut("set_spawn_size", |_, particles, size: mlua::Vector| {
            let size = vector3(size);
            check_finite(&size, "a spawn size")?;
            if size.iter().any(|&extent| extent < 0.0) {
                return Err(mlua::Error::runtime("a spawn size must be nonnegative"));
            }
            particles.set_origin(particles.origin(), size);
            Ok(())
        });
        methods.add_method_mut("set_settings", |_, particles, change: mlua::Table| {
            let change =
                plain(mlua::Value::Table(change), "the settings").map_err(mlua::Error::runtime)?;
            particle_settings_3d(change, particles.settings())
                .and_then(|settings| particles.set_settings(settings))
                .map_err(mlua::Error::runtime)
        });
        methods.add_method_mut(
            "set_sprite",
            |_, particles, sprite: Option<mlua::UserDataRef<Sprite>>| {
                particles.set_sprite(sprite.map(|sprite| Sprite::clone(&sprite)));
                Ok(())
            },
        );
        methods.add_method_mut(
            "set_mesh",
            |_, particles, mesh: Option<mlua::UserDataRef<Mesh>>| {
                particles.set_mesh(mesh.map(|mesh| Mesh::clone(&mesh)));
                Ok(())
            },
        );
    }
}

/// Fails unless every one of `numbers` is finite, which positions and the like must be so the
/// scene can be drawn, and written.
fn check_finite(numbers: &[f32], what: &str) -> mlua::Result<()> {
    if numbers.iter().all(|n| n.is_finite()) {
        Ok(())
    } else {
        let message = format!("{what} must be finite, not {numbers:?}");
        Err(mlua::Error::runtime(message))
    }
}

/// How many world units apart a mesh's sprite repeats, as `graphics.draw_mesh`'s `tile` and
/// `node:set_tiling` take it: 0, as `nil` is, for once across each face. Fails for a number
/// below 0 or not finite.
pub(crate) fn mesh_tile(tile: Option<f32>) -> mlua::Result<f32> {
    match tile {
        None => Ok(0.0),
        Some(tile) if tile.is_finite() && tile >= 0.0 => Ok(tile),
        Some(tile) => Err(mlua::Error::runtime(format!(
            "a mesh's tile is a number of world units, 0 or more, not {tile}"
        ))),
    }
}

impl mlua::UserData for SceneNode {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("name", |_, node, ()| {
            node.read(|scene, id| scene.node(id).name().to_owned())
        });
        methods.add_method("kind", |_, node, ()| {
            node.read(|scene, id| scene.node(id).kind().name())
        });
        methods.add_method("path", |_, node, ()| node.read(|scene, id| scene.path(id)));
        methods.add_method("parent", |_, node, ()| {
            let parent = node.read(|scene, id| scene.node(id).parent())?;
            Ok(parent.map(|parent| node.at(parent)))
        });
        methods.add_method("children", |_, node, ()| {
            let children = node.read(|scene, id| scene.node(id).children().to_vec())?;
            Ok(children
                .into_iter()
                .map(|child| node.at(child))
                .collect::<Vec<_>>())
        });
        methods.add_method("find", |_, node, path: String| {
            let found = node.read(|scene, id| scene.find(id, &path))?;
            Ok(found.map(|found| node.at(found)))
        });
        methods.add_method("tagged", |_, node, tag: String| {
            let found = node.read(|scene, id| scene.tagged(id, &tag))?;
            Ok(found.into_iter().map(|id| node.at(id)).collect::<Vec<_>>())
        });
        methods.add_method("position", |_, node, ()| {
            let [x, y] = node.read(|scene, id| scene.node(id).position())?;
            Ok((x, y))
        });
        methods.add_method("set_position", |_, node, (x, y): (f32, f32)| {
            check_finite(&[x, y], "a position")?;
            node.write(|scene, id| scene.node_mut(id).set_position([x, y]))
        });
        methods.add_method("rotation", |_, node, ()| {
            node.check_2d("rotation", TURNS_3D)?;
            node.read(|scene, id| scene.node(id).rotation())
        });
        methods.add_method("set_rotation", |_, node, rotation: f32| {
            check_finite(&[rotation], "a rotation")?;
            node.check_2d("rotation", TURNS_3D)?;
            node.write(|scene, id| scene.node_mut(id).set_rotation(rotation))
        });
        methods.add_method("scale", |_, node, ()| {
            let [x, y] = node.read(|scene, id| scene.node(id).scale())?;
            Ok((x, y))
        });
        methods.add_method("set_scale", |_, node, (x, y): (f32, Option<f32>)| {
            let y = y.unwrap_or(x);
            check_finite(&[x, y], "a scale")?;
            node.write(|scene, id| scene.node_mut(id).set_scale([x, y]))
        });
        methods.add_method("anchor", |_, node, ()| {
            let anchor = node.read(|scene, id| scene.node(id).anchor())?;
            Ok(match anchor {
                Some([x, y]) => (Some(x), Some(y)),
                None => (None, None),
            })
        });
        methods.add_method(
            "set_anchor",
            |_, node, (x, y): (Option<f32>, Option<f32>)| {
                let anchor = match (x, y) {
                    (Some(x), Some(y)) => {
                        check_finite(&[x, y], "an anchor")?;
                        Some([x, y])
                    }
                    (None, None) => None,
                    _ => {
                        let message = "set_anchor takes fractions, x and y, or nil for none";
                        return Err(mlua::Error::runtime(message));
                    }
                };
                if anchor.is_some() {
                    node.check_2d("anchor", TURNS_3D)?;
                }
                node.write(|scene, id| scene.node_mut(id).set_anchor(anchor))
            },
        );
        methods.add_method("position_3d", |_, node, ()| {
            node.read_3d(|node, placement| {
                let [x, y] = node.position();
                vector([x, y, placement.z])
            })
        });
        methods.add_method("set_position_3d", |_, node, position: mlua::Vector| {
            let [x, y, z] = vector3(position);
            check_finite(&[x, y, z], "a position")?;
            node.write_3d(|node, placement| {
                node.set_position([x, y]);
                placement.z = z;
            })
        });
        methods.add_method("orientation", |_, node, ()| {
            node.read_3d(|_, placement| (placement.yaw, placement.pitch, placement.roll))
        });
        methods.add_method(
            "set_orientation",
            |_, node, (yaw, pitch, roll): (f32, Option<f32>, Option<f32>)| {
                let [pitch, roll] = [pitch.unwrap_or(0.0), roll.unwrap_or(0.0)];
                check_finite(&[yaw, pitch, roll], "an orientation")?;
                node.write_3d(|_, placement| {
                    placement.yaw = yaw;
                    placement.pitch = pitch;
                    placement.roll = roll;
                })
            },
        );
        methods.add_method("scale_3d", |_, node, ()| {
            node.read_3d(|node, placement| {
                let [x, y] = node.scale();
                vector([x, y, placement.scale_z])
            })
        });
        methods.add_method("set_scale_3d", |_, node, scale: mlua::Value| {
            let [x, y, z] = match scale {
                mlua::Value::Vector(scale) => vector3(scale),
                mlua::Value::Number(scale) => [scale as f32; 3],
                mlua::Value::Integer(scale) => [scale as f32; 3],
                _ => {
                    let message = "a scale is a number, or a vector to scale each axis";
                    return Err(mlua::Error::runtime(message));
                }
            };
            check_finite(&[x, y, z], "a scale")?;
            node.write_3d(|node, placement| {
                node.set_scale([x, y]);
                placement.scale_z = z;
            })
        });
        methods.add_method("world_position_3d", |_, node, ()| {
            let transform = node.read(|scene, id| match scene.transform_3d(id) {
                Some(transform) => Ok(transform),
                None => Err(not_3d(&scene.describe(id))),
            })??;
            Ok(vector(transform.translation))
        });
        methods.add_method("bounds_3d", |_, node, ()| {
            node.read(|scene, id| corners(scene.bounds_3d(id)))
        });
        methods.add_method("camera", |_, node, ()| {
            node.read_kind("camera", |kind| match kind {
                Kind::View3d(view) => Some(view.camera),
                _ => None,
            })
        });
        methods.add_method("set_camera", |_, node, camera: Camera3d| {
            node.write_kind("camera", |kind| match kind {
                Kind::View3d(view) => {
                    view.camera = camera;
                    Some(())
                }
                _ => None,
            })
        });
        methods.add_method("lighting", |_, node, ()| {
            node.read_kind("lighting", |kind| match kind {
                Kind::View3d(view) => Some(view.lighting),
                _ => None,
            })
        });
        methods.add_method("set_lighting", |lua, node, lighting: mlua::Value| {
            if let mlua::Value::Table(table) = &lighting
                && table.contains_key("lights")?
            {
                let message = "a scene's view is lit by its light nodes, not by `lights` in \
                               its lighting";
                return Err(mlua::Error::runtime(message));
            }
            let lighting = Lighting::from_lua(lighting, lua)?;
            node.write_kind("lighting", |kind| match kind {
                Kind::View3d(view) => {
                    view.lighting = lighting;
                    Some(())
                }
                _ => None,
            })
        });
        methods.add_method("fog", |_, node, ()| {
            node.read_kind("fog", |kind| match kind {
                Kind::View3d(view) => Some(view.fog),
                _ => None,
            })
        });
        methods.add_method("set_fog", |_, node, fog: Option<Fog>| {
            node.write_kind("fog", |kind| match kind {
                Kind::View3d(view) => {
                    view.fog = fog;
                    Some(())
                }
                _ => None,
            })
        });
        methods.add_method("sky", |_, node, ()| {
            node.read_kind("sky", |kind| match kind {
                Kind::View3d(view) => Some(view.sky),
                _ => None,
            })
        });
        methods.add_method("set_sky", |_, node, sky: Option<Sky>| {
            node.write_kind("sky", |kind| match kind {
                Kind::View3d(view) => {
                    view.sky = sky;
                    Some(())
                }
                _ => None,
            })
        });
        methods.add_method("light", |_, node, ()| {
            node.read_kind("light", |kind| match kind {
                Kind::Light(light) => Some(*light),
                _ => None,
            })
        });
        methods.add_method("set_light", |_, node, settings: mlua::Table| {
            let mut changed = node.read_kind("light", |kind| match kind {
                Kind::Light(light) => Some(*light),
                _ => None,
            })?;
            light_settings(&settings, &mut changed)?;
            node.write_kind("light", |kind| match kind {
                Kind::Light(light) => {
                    *light = changed;
                    Some(())
                }
                _ => None,
            })
        });
        methods.add_method("pick", |_, node, (x, y): (f32, f32)| {
            node.read_kind("nodes to pick", |kind| {
                matches!(kind, Kind::View3d(_)).then_some(())
            })?;
            let picked = node.read(|scene, id| scene.pick(id, [x, y]))?;
            Ok(picked.into_iter().map(|id| node.at(id)).collect::<Vec<_>>())
        });
        methods.add_method("project", |_, node, point: mlua::Vector| {
            node.read_kind("camera", |kind| {
                matches!(kind, Kind::View3d(_)).then_some(())
            })?;
            Ok(
                match node.read(|scene, id| scene.project(id, vector3(point)))? {
                    Some([x, y]) => (Some(x), Some(y)),
                    None => (None, None),
                },
            )
        });
        methods.add_method("ray", |_, node, (x, y): (f32, f32)| {
            node.read_kind("camera", |kind| {
                matches!(kind, Kind::View3d(_)).then_some(())
            })?;
            Ok(match node.read(|scene, id| scene.ray(id, [x, y]))? {
                Some(ray) => (Some(vector(ray.origin)), Some(vector(ray.direction))),
                None => (None, None),
            })
        });
        methods.add_method("world_position", |_, node, ()| {
            node.check_2d(
                "world position in the scene",
                "node:world_position_3d() is where it is in its view's world",
            )?;
            let [x, y] = node.read(|scene, id| scene.transform(id).apply([0.0, 0.0]))?;
            Ok((x, y))
        });
        methods.add_method("is_visible", |_, node, ()| {
            node.read(|scene, id| scene.node(id).is_visible())
        });
        methods.add_method("set_visible", |_, node, visible: bool| {
            node.write(|scene, id| scene.node_mut(id).set_visible(visible))
        });
        methods.add_method("tags", |_, node, ()| {
            node.read(|scene, id| scene.node(id).tags().to_vec())
        });
        methods.add_method("has_tag", |_, node, tag: String| {
            node.read(|scene, id| scene.node(id).has_tag(&tag))
        });
        methods.add_method("props", |lua, node, ()| {
            node.read(|scene, id| props_table(lua, scene.node(id).props()))?
        });
        methods.add_method("bounds", |_, node, ()| {
            node.read(|scene, id| scene.bounds(id))
        });
        methods.add_method("contains", |_, node, (x, y): (f32, f32)| {
            node.read(|scene, id| scene.contains(id, [x, y]))
        });
        methods.add_method(
            "add",
            |_, node, (source, name): (mlua::UserDataRef<SceneNode>, Option<String>)| {
                let name = name.as_deref();
                let id = if Rc::ptr_eq(&source.scene, &node.scene) {
                    // Copied out first, so a node can be copied into its own scene.
                    let (copy, from) = source.read(|scene, id| scene.copy_of(id))?;
                    node.write(|scene, parent| scene.add(parent, &copy, from, name))?
                } else {
                    // From another scene, as a prefab is, it's copied from where it is.
                    source.read(|from, id| {
                        node.write(|scene, parent| scene.add(parent, from, id, name))
                    })??
                };
                Ok(node.at(id.map_err(mlua::Error::runtime)?))
            },
        );
        methods.add_method("remove", |_, node, ()| {
            node.write(|scene, id| scene.remove(id))?
                .map_err(mlua::Error::runtime)
        });
        methods.add_method("is_removed", |_, node, ()| {
            let scene = node
                .scene
                .try_borrow()
                .map_err(|_| mlua::Error::runtime("the scene is being changed"))?;
            Ok(!scene.contains_node(node.id))
        });
        methods.add_method("is_solid", |_, node, (column, row): (i32, i32)| {
            node.read_tilemap(|_, _, map| Ok(map.map.is_solid([column, row])))
        });
        methods.add_method("tile_to_world", |_, node, (column, row): (f32, f32)| {
            node.read_tilemap(|scene, map_id, map| {
                let [left, top] = scene.transform(map_id).translation;
                let [x, y] = map.map.tile_to_world([column, row]);
                Ok((left + x, top + y))
            })
        });
        methods.add_method("world_to_tile", |_, node, (x, y): (f32, f32)| {
            node.read_tilemap(|scene, map_id, map| {
                let [left, top] = scene.transform(map_id).translation;
                let [column, row] = map.map.world_to_tile([x - left, y - top]);
                Ok((column, row))
            })
        });
        methods.add_method("grid_size", |_, node, ()| {
            node.read_tilemap(|_, _, map| Ok((map.map.columns(), map.map.rows())))
        });
        methods.add_method("tile_size", |_, node, ()| {
            node.read_tilemap(|_, _, map| {
                let tileset = map.map.tileset();
                Ok((tileset.tile_width(), tileset.tile_height()))
            })
        });
        methods.add_method("tile_props", |lua, node, name: String| {
            node.read_tilemap(|_, _, map| match map.tile_props(&name) {
                Some(props) => props_table(lua, props),
                None => Err(mlua::Error::runtime(format!(
                    "there's no tile `{name}` in the tilemap's tileset"
                ))),
            })
        });
        methods.add_method("tile", |_, node, (column, row): (i32, i32)| {
            node.check_tile_layer()?;
            node.read(|scene, id| scene.tile(id, [column, row]).map(str::to_owned))
        });
        methods.add_method(
            "set_tile",
            |_, node, (column, row, name): (i32, i32, Option<String>)| {
                node.check_tile_layer()?;
                node.write(|scene, id| scene.set_tile(id, [column, row], name.as_deref()))?
                    .map_err(mlua::Error::runtime)
            },
        );
        methods.add_method("size", |_, node, ()| {
            let [width, height] = node.read(|scene, id| {
                let node = scene.node(id);
                if let Kind::Billboard(billboard) = node.kind() {
                    return Ok(billboard.size);
                }
                scene.size_of(id).ok_or_else(|| {
                    let described = scene.describe(id);
                    let is = a_node_of(node.kind().name());
                    mlua::Error::runtime(format!("{described} is {is}, which has no size"))
                })
            })??;
            Ok((width, height))
        });
        methods.add_method("set_size", |_, node, (width, height): (f32, f32)| {
            check_finite(&[width, height], "a size")?;
            node.write_kind("size it can change", |kind| {
                match kind {
                    Kind::Sprite(SpriteNode { size, .. })
                    | Kind::Rect(RectNode { size, .. })
                    | Kind::Area(AreaNode { size, .. })
                    | Kind::View3d(View3dNode { size, .. })
                    | Kind::Particles(ParticlesNode { size, .. })
                    | Kind::Billboard(BillboardNode { size, .. }) => *size = [width, height],
                    Kind::Stack(stack) | Kind::Panel(PanelNode { stack, .. }) => {
                        stack.size = [Some(width), Some(height)];
                    }
                    _ => return None,
                }
                Some(())
            })
        });
        methods.add_method(
            "set_sprite",
            |_, node, sprite: mlua::UserDataRef<Sprite>| {
                node.write_kind("sprite", |kind| match kind {
                    Kind::Sprite(node) => {
                        node.sprite = Sprite::clone(&sprite);
                        Some(())
                    }
                    Kind::Particles(node) => {
                        node.particles.set_sprite(Some(Sprite::clone(&sprite)));
                        Some(())
                    }
                    _ => None,
                })
            },
        );
        methods.add_method("set_cell", |_, node, (column, row): (u32, u32)| {
            node.write_kind("cell", |kind| kind.set_cell([column, row]))?
                .map_err(mlua::Error::runtime)
        });
        methods.add_method(
            "pose",
            |_, node, (clip, time, weight): (mlua::UserDataRef<Clip>, f32, Option<f32>)| {
                let weight = weight.unwrap_or(1.0);
                check_finite(&[time], "a time")?;
                check_finite(&[weight], "a weight")?;
                node.write(|scene, id| scene.pose(id, &clip, time, weight))?
                    .map_err(mlua::Error::runtime)
            },
        );
        methods.add_method("set_tint", |_, node, tint: Color| {
            node.write_kind("tint", |kind| {
                match kind {
                    Kind::Sprite(SpriteNode { tint: t, .. })
                    | Kind::Mesh(MeshNode { tint: t, .. })
                    | Kind::Model(ModelNode { tint: t, .. })
                    | Kind::Billboard(BillboardNode { tint: t, .. }) => *t = tint,
                    _ => return None,
                }
                Some(())
            })
        });
        methods.add_method("glow", |_, node, ()| {
            node.read_kind("glow", |kind| match kind {
                Kind::Mesh(MeshNode { glow, .. })
                | Kind::Model(ModelNode { glow, .. })
                | Kind::Billboard(BillboardNode { glow, .. }) => Some(packed_color(*glow)),
                _ => None,
            })
        });
        methods.add_method("set_glow", |_, node, glow: Color| {
            node.write_kind("glow", |kind| {
                match kind {
                    Kind::Mesh(MeshNode { glow: g, .. })
                    | Kind::Model(ModelNode { glow: g, .. })
                    | Kind::Billboard(BillboardNode { glow: g, .. }) => *g = glow,
                    _ => return None,
                }
                Some(())
            })
        });
        methods.add_method("casts_shadow", |_, node, ()| {
            node.read_kind("shadow", |kind| match kind {
                Kind::Mesh(MeshNode { casts_shadow, .. })
                | Kind::Model(ModelNode { casts_shadow, .. }) => Some(*casts_shadow),
                _ => None,
            })
        });
        methods.add_method("set_casts_shadow", |_, node, casts: bool| {
            node.write_kind("shadow", |kind| {
                match kind {
                    Kind::Mesh(MeshNode { casts_shadow, .. })
                    | Kind::Model(ModelNode { casts_shadow, .. }) => *casts_shadow = casts,
                    _ => return None,
                }
                Some(())
            })
        });
        methods.add_method("tiling", |_, node, ()| {
            node.read_kind("tiling", |kind| match kind {
                Kind::Mesh(MeshNode { tile, .. }) => Some(*tile),
                _ => None,
            })
        });
        methods.add_method("set_tiling", |_, node, tile: Option<f32>| {
            let tile = mesh_tile(tile)?;
            node.write_kind("tiling", |kind| match kind {
                Kind::Mesh(mesh) => {
                    mesh.tile = (tile > 0.0).then_some(tile);
                    Some(())
                }
                _ => None,
            })
        });
        methods.add_method("set_color", |_, node, color: Color| {
            node.write_kind("color", |kind| {
                match kind {
                    Kind::Rect(RectNode { color: c, .. })
                    | Kind::Text(TextNode { color: c, .. })
                    | Kind::Panel(PanelNode {
                        look: PanelLook::Fill(PanelFill { color: c, .. }),
                        ..
                    }) => {
                        *c = color;
                    }
                    _ => return None,
                }
                Some(())
            })
        });
        methods.add_method("blend", |_, node, ()| {
            node.read_kind("blend mode", Kind::blend)
        });
        methods.add_method("set_blend", |_, node, blend: Blend| {
            node.write_kind("blend mode", |kind| kind.set_blend(blend))
        });
        methods.add_method("emit", |_, node, count: u32| {
            node.check_particles()?;
            node.write(|scene, id| scene.emit(id, count))?;
            Ok(())
        });
        methods.add_method("is_emitting", |_, node, ()| {
            node.read_kind("particles", |kind| match kind {
                Kind::Particles(node) => Some(node.particles.is_emitting()),
                _ => None,
            })
        });
        methods.add_method("set_emitting", |_, node, emitting: bool| {
            node.write_kind("particles", |kind| match kind {
                Kind::Particles(node) => {
                    node.particles.set_emitting(emitting);
                    Some(())
                }
                _ => None,
            })
        });
        methods.add_method("particle_settings", |lua, node, ()| {
            let settings = node.read_kind("particles", |kind| match kind {
                Kind::Particles(node) => Some(match &node.particles {
                    Emitter::Flat(particles) => particle_settings_value(particles.settings()),
                    Emitter::View(particles) => particle_settings_3d_value(particles.settings()),
                }),
                _ => None,
            })?;
            (&settings).into_lua(lua)
        });
        methods.add_method("set_particle_settings", |_, node, change: mlua::Table| {
            let change =
                plain(mlua::Value::Table(change), "the settings").map_err(mlua::Error::runtime)?;
            node.write_kind("particles", |kind| match kind {
                Kind::Particles(node) => Some(match &mut node.particles {
                    Emitter::Flat(particles) => particle_settings(change, particles.settings())
                        .and_then(|settings| particles.set_settings(settings)),
                    Emitter::View(particles) => particle_settings_3d(change, particles.settings())
                        .and_then(|settings| particles.set_settings(settings)),
                }),
                _ => None,
            })?
            .map_err(mlua::Error::runtime)
        });
        methods.add_method("advance_particles", |_, node, dt: f32| {
            check_dt(dt)?;
            node.write(|scene, id| scene.advance_particles(id, dt))
        });
        methods.add_method("particle_count", |_, node, ()| {
            node.read(|scene, id| scene.particle_count(id))
        });
        methods.add_method("clear_particles", |_, node, ()| {
            node.write(|scene, id| scene.clear_particles(id))
        });
        methods.add_method("text", |_, node, ()| {
            node.read_kind("text", |kind| match kind {
                Kind::Text(text) => Some(text.text().to_owned()),
                _ => None,
            })
        });
        methods.add_method("set_text", |_, node, text: mlua::LuaString| {
            let text = text.to_str()?.to_owned();
            node.write_kind("text", |kind| match kind {
                Kind::Text(node) => {
                    node.set_text(text);
                    Some(())
                }
                _ => None,
            })
        });
        methods.add_meta_method(mlua::MetaMethod::Eq, |_, node, other: mlua::AnyUserData| {
            Ok(other
                .borrow::<SceneNode>()
                .is_ok_and(|other| Rc::ptr_eq(&node.scene, &other.scene) && node.id == other.id))
        });
        methods.add_meta_method(mlua::MetaMethod::ToString, |_, node, ()| {
            let described = node
                .read(Scene::describe)
                .unwrap_or_else(|_| "removed".into());
            Ok(format!("SceneNode({described})"))
        });
    }
}

impl mlua::UserData for Clip {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("duration", |_, clip, ()| Ok(clip.duration));
        methods.add_method("is_looping", |_, clip, ()| Ok(clip.looping));
        methods.add_method("is_finished", |_, clip, time: f32| {
            Ok(clip.is_finished(time))
        });
    }
}

/// `props` as a Luau table.
fn props_table(lua: &mlua::Lua, props: &Props) -> mlua::Result<mlua::Table> {
    let table = lua.create_table_with_capacity(0, props.len())?;
    for (name, value) in props {
        table.set(name.as_str(), value)?;
    }
    Ok(table)
}

impl IntoLua for &Value {
    fn into_lua(self, lua: &mlua::Lua) -> mlua::Result<mlua::Value> {
        match self {
            Value::Bool(value) => Ok(mlua::Value::Boolean(*value)),
            Value::Number(number) => Ok(mlua::Value::Number(*number)),
            Value::String(string) => string.as_str().into_lua(lua),
            Value::List(items) => {
                let table = lua.create_table_with_capacity(items.len(), 0)?;
                for item in items {
                    table.raw_push(item)?;
                }
                Ok(mlua::Value::Table(table))
            }
            Value::Map(map) => props_table(lua, map).map(mlua::Value::Table),
        }
    }
}

impl mlua::UserData for GridMover {
    fn add_methods<M: mlua::UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("tile", |_, mover, ()| {
            let [column, row] = mover.tile();
            Ok((column, row))
        });
        methods.add_method("position", |_, mover, ()| {
            let [x, y] = mover.position();
            Ok((x, y))
        });
        methods.add_method("facing", |_, mover, ()| Ok(mover.facing()));
        methods.add_method_mut("face", |_, mover, direction: Direction| {
            mover.face(direction);
            Ok(())
        });
        methods.add_method("is_moving", |_, mover, ()| Ok(mover.is_moving()));
        methods.add_method("step_time", |_, mover, ()| Ok(mover.step_time()));
        methods.add_method_mut("set_step_time", |_, mover, seconds: f32| {
            mover
                .try_set_step_time(seconds)
                .map_err(mlua::Error::runtime)
        });
        methods.add_method_mut("place", |_, mover, (column, row): (i32, i32)| {
            mover.place([column, row]);
            Ok(())
        });
        methods.add_method_mut("update", |_, mover, dt: f32| {
            if !(dt.is_finite() && dt >= 0.0) {
                let message = format!("dt must be a number of seconds, 0 or more, not {dt}");
                return Err(mlua::Error::runtime(message));
            }
            mover.update(dt);
            Ok(())
        });
        // `blocked` runs while the mover isn't borrowed, so it can look at this mover too.
        methods.add_function(
            "step",
            |_, (this, direction, blocked): (mlua::AnyUserData, Direction, Option<mlua::Function>)| {
                let next = {
                    let mover = this.borrow::<GridMover>()?;
                    if mover.is_moving() {
                        return Ok(false);
                    }
                    direction.checked_neighbor(mover.tile())
                };
                // Without a next tile, `step` only turns.
                let is_blocked = match (next, blocked) {
                    (Some([column, row]), Some(blocked)) => blocked.call::<bool>((column, row))?,
                    _ => false,
                };
                let mut mover = this.borrow_mut::<GridMover>()?;
                Ok(mover.step(direction, |_| is_blocked))
            },
        );
    }
}

/// Converts a string to `T` by parsing it, for engine types scripts refer to by name.
fn from_name<T>(value: &mlua::Value, to: &str) -> mlua::Result<T>
where
    T: FromStr,
    T::Err: fmt::Display,
{
    let mlua::Value::String(name) = value else {
        return Err(conversion_error(value, to, "expected a name".into()));
    };
    name.to_str()?
        .parse()
        .map_err(|err: T::Err| conversion_error(value, to, err.to_string()))
}

fn conversion_error(value: &mlua::Value, to: &str, message: String) -> mlua::Error {
    mlua::Error::FromLuaConversionError {
        from: value.type_name(),
        to: to.into(),
        message: Some(message),
    }
}

/// Whether `name` is a Luau identifier: a name scripts can use, as a global table's name, or a
/// table's field written bare, `name = value`, rather than bracketed, `["name"] = value`.
/// Luau's keywords aren't identifiers, apart from `continue`, which is one only where a
/// statement could start, so scripts can name things `continue`.
pub(crate) fn is_identifier(name: &str) -> bool {
    const KEYWORDS: [&str; 21] = [
        "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "if", "in",
        "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
    ];
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !KEYWORDS.contains(&name)
}

/// Parses a color written `#rrggbb` or `#rrggbbaa`.
pub(crate) fn parse_hex(text: &str) -> Option<Color> {
    let digits = text.strip_prefix('#')?;
    if !matches!(digits.len(), 6 | 8) || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&digits[i * 2..i * 2 + 2], 16).ok();
    let alpha = if digits.len() == 8 { byte(3)? } else { 255 };
    Some(Color::rgba8(byte(0)?, byte(1)?, byte(2)?, alpha))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    const FRAME: f32 = 1.0 / 60.0;

    #[test]
    fn a_particle_spawn_box_moves_and_turns_with_its_emitter() {
        let lua = mlua::Lua::new();
        let emitter = lua
            .create_userdata(Particles3d::new(Default::default(), None, 7))
            .unwrap();
        lua.globals().set("p", emitter.clone()).unwrap();
        lua.load(
            r#"
            p:set_spawn_size(vector.create(2, 0, 0))
            p:set_position(vector.create(1, 2, 3))
            p:set_orientation(math.pi / 2)
            assert(not pcall(function() p:set_spawn_size(vector.create(-1, 0, 0)) end))
            assert(not pcall(function() p:set_spawn_size(vector.create(0, math.huge, 0)) end))
            p:emit(8)
        "#,
        )
        .exec()
        .unwrap();
        let emitter = emitter.borrow::<Particles3d>().unwrap();
        assert_eq!(emitter.count(), 8);
        assert!(emitter.positions().any(|p| (p[2] - 3.0).abs() > 0.1));
        for [x, y, z] in emitter.positions() {
            assert!((x - 1.0).abs() < 1e-5 && y == 2.0 && (2.0..=4.0).contains(&z));
        }
    }

    #[test]
    fn a_2d_emitters_spawn_rect_moves_and_turns_with_it() {
        let lua = mlua::Lua::new();
        let emitter = lua
            .create_userdata(Particles::new(Default::default(), None, 7))
            .unwrap();
        lua.globals().set("p", emitter.clone()).unwrap();
        lua.load(
            r#"
            p:set_spawn_size(4, 0)
            p:set_position(10, 20)
            p:set_rotation(math.pi / 2)
            assert(not pcall(function() p:set_spawn_size(-1, 0) end))
            assert(not pcall(function() p:set_spawn_size(0, math.huge) end))
            p:emit(8)
        "#,
        )
        .exec()
        .unwrap();
        let emitter = emitter.borrow::<Particles>().unwrap();
        assert_eq!(emitter.count(), 8);
        // Across 4 about where it is, turned a quarter, so down the canvas.
        assert!(emitter.positions().any(|[_, y]| (y - 20.0).abs() > 0.1));
        for [x, y] in emitter.positions() {
            assert!(
                (x - 10.0).abs() < 1e-4 && (18.0..=22.0).contains(&y),
                "{x}, {y}"
            );
        }
    }

    fn scripts(source: &str) -> Scripts {
        let scripts = Scripts::new().unwrap();
        scripts.load_source("test", source).unwrap();
        scripts
    }

    /// Counts calls to the global `tick`, for watching tasks progress.
    fn counter(scripts: &Scripts) -> Rc<Cell<u32>> {
        let count = Rc::new(Cell::new(0));
        let ticks = Rc::clone(&count);
        scripts
            .set_function("tick", move |_, ()| {
                ticks.set(ticks.get() + 1);
                Ok(())
            })
            .unwrap();
        count
    }

    #[test]
    fn kept_bytecode_compiles_a_source_once_and_loads_as_the_source_would() {
        let bytecode = Bytecode::default();
        let source = b"local function twice(n) return n * 2 end return twice(21)";
        for _ in 0..2 {
            let scripts = Scripts::new().unwrap();
            let loaded = load_script(scripts.lua(), source, "=kept".into(), None, Some(&bytecode));
            assert_eq!(loaded.unwrap().call::<i32>(()).unwrap(), 42);
        }
        assert_eq!(bytecode.0.borrow().len(), 1, "compiled once");

        // A script that doesn't compile fails as it does without, and isn't kept.
        let broken = b"return (";
        let scripts = Scripts::new().unwrap();
        let lua = scripts.lua();
        let kept = load_script(lua, broken, "=broken".into(), None, Some(&bytecode));
        let compiled = load_script(lua, broken, "=broken".into(), None, None);
        assert_eq!(
            kept.unwrap_err().to_string(),
            compiled.unwrap_err().to_string()
        );
        assert_eq!(bytecode.0.borrow().len(), 1);
    }

    #[test]
    fn a_script_of_bytecode_is_refused() {
        // Luau runs bytecode unchecked, so a file of it must never load, kept bytecode or not.
        let blob = compiler().compile("return 42").unwrap();
        let kept = Bytecode::default();
        let scripts = Scripts::new().unwrap();
        for bytecode in [None, Some(&kept)] {
            let loaded = load_script(scripts.lua(), &blob, "=blob".into(), None, bytecode);
            let err = loaded.unwrap_err().to_string();
            assert!(err.contains("binary chunk"), "{err}");
        }
        assert!(kept.0.borrow().is_empty(), "and none is kept for it");
        let as_text = String::from_utf8_lossy(&blob);
        assert!(scripts.load_source("blob", &as_text).is_err());
    }

    #[test]
    fn calls_functions_with_arguments_and_results() {
        let scripts = scripts("function add(a: number, b: number) return a + b end");
        assert_eq!(scripts.call::<i32>("add", (2, 3)).unwrap(), 5);
    }

    #[test]
    fn rust_functions_are_callable() {
        let scripts = Scripts::new().unwrap();
        scripts
            .set_function("double", |_, n: i32| Ok(n * 2))
            .unwrap();
        scripts
            .load_source("test", "function quadruple(n) return double(double(n)) end")
            .unwrap();
        assert_eq!(scripts.call::<i32>("quadruple", 3).unwrap(), 12);
    }

    #[test]
    fn a_task_runs_until_it_waits_then_once_a_frame() {
        let mut scripts = scripts(
            "local wg = require('@wingine') function run() tick() wg.wait() tick() wg.wait() tick() end",
        );
        let count = counter(&scripts);
        let task = scripts.spawn("run", ()).unwrap();
        assert_eq!(count.get(), 1, "ran up to the first wait");
        assert!(scripts.is_running(task));
        scripts.update(FRAME).unwrap();
        assert_eq!(count.get(), 2);
        scripts.update(FRAME).unwrap();
        assert_eq!(count.get(), 3);
        assert!(!scripts.is_running(task), "finished");
        assert_eq!(scripts.task_count(), 0);
    }

    #[test]
    fn waiting_takes_game_time() {
        let mut scripts =
            scripts("local wg = require('@wingine') function run() wg.wait(0.5) tick() end");
        let count = counter(&scripts);
        scripts.spawn("run", ()).unwrap();
        for _ in 0..29 {
            scripts.update(FRAME).unwrap();
        }
        assert_eq!(count.get(), 0);
        scripts.update(FRAME).unwrap();
        assert_eq!(count.get(), 1, "after 30 frames");
    }

    #[test]
    fn waiting_counts_frames_of_any_length_as_luau_would() {
        let mut scripts =
            scripts("local wg = require('@wingine') function run() wg.wait(0.3) tick() end");
        let count = counter(&scripts);
        scripts.spawn("run", ()).unwrap();
        // Counted in Luau's numbers, 0.3 less three of `f32`'s 0.1, a little over a tenth, is a
        // little under 0, so it takes three.
        for _ in 0..2 {
            scripts.update(0.1).unwrap();
        }
        assert_eq!(count.get(), 0);
        scripts.update(0.1).unwrap();
        assert_eq!(count.get(), 1);
    }

    #[test]
    fn only_wait_makes_a_task_wait_out_its_time() {
        // Yielding a number itself waits a frame, as yielding anything does.
        let mut yielding = scripts("function run() coroutine.yield(5) tick() end");
        let count = counter(&yielding);
        yielding.spawn("run", ()).unwrap();
        yielding.update(FRAME).unwrap();
        assert_eq!(count.get(), 1);

        let mut late = scripts("local wg = require('@wingine') function run() wg.wait('soon') end");
        let err = late.spawn("run", ()).unwrap_err();
        assert!(err.to_string().contains("arithmetic"), "{err}");
    }

    #[test]
    fn waiting_on_nan_fails_the_task_rather_than_never_resuming_it() {
        // `nan` is a number, so the arithmetic lets it by, and counted down it's never over.
        let mut scripts =
            scripts("local wg = require('@wingine') function run() wg.wait(0/0) tick() end");
        let count = counter(&scripts);
        let err = scripts.spawn("run", ()).unwrap_err();
        assert!(err.to_string().contains("nan"), "{err}");
        assert_eq!(scripts.task_count(), 0);
        assert_eq!(count.get(), 0);
    }

    #[test]
    fn wait_until_checks_once_a_frame() {
        let mut scripts = scripts(
            "local wg = require('@wingine') function run() wg.wait_until(is_open) tick() end",
        );
        let count = counter(&scripts);
        let open = Rc::new(Cell::new(false));
        let is_open = Rc::clone(&open);
        scripts
            .set_function("is_open", move |_, ()| Ok(is_open.get()))
            .unwrap();
        scripts.spawn("run", ()).unwrap();
        scripts.update(FRAME).unwrap();
        assert_eq!(count.get(), 0);
        open.set(true);
        scripts.update(FRAME).unwrap();
        assert_eq!(count.get(), 1);
    }

    #[test]
    fn rect_tests_rectangles_as_rect_does() {
        let scripts = Scripts::new().unwrap();
        let rect: mlua::Table = scripts.api().get("rect").unwrap();
        let overlaps: mlua::Function = rect.get("overlaps").unwrap();
        let contains: mlua::Function = rect.get("contains").unwrap();
        let a = Rect::new(1.0, 2.0, 3.0, 2.0);
        let mut overlapping = 0;
        // Points, and rectangles from them, on a grid of halves around `a`, touching it and not,
        // some with no width or height.
        let steps = (-2..=12).map(|i| i as f32 / 2.0);
        for x in steps.clone() {
            for y in steps.clone() {
                let inside: bool = contains.call((a, x, y)).unwrap();
                assert_eq!(inside, a.contains([x, y]), "{x}, {y} in {a:?}");
                for size in [0.0, 0.5, 1.0, 3.0] {
                    let b = Rect::new(x, y, size, size / 2.0);
                    let overlap: bool = overlaps.call((a, b)).unwrap();
                    assert_eq!(overlap, a.overlaps(&b), "{a:?} and {b:?}");
                    overlapping += usize::from(overlap);
                }
            }
        }
        assert!(overlapping > 0);
        let err = scripts
            .load_source(
                "change",
                "local wg = require('@wingine') wg.rect.overlaps = nil",
            )
            .unwrap_err();
        assert!(err.to_string().contains("readonly"), "{err}");
    }

    #[test]
    fn approach_moves_toward_a_target_without_passing_it() {
        let scripts = Scripts::new().unwrap();
        let function: mlua::Function = scripts.api().get("approach").unwrap();
        let approach = |value: f64, target: f64, step: f64| -> f64 {
            function.call((value, target, step)).unwrap()
        };
        assert_eq!(approach(0.0, 10.0, 3.0), 3.0);
        assert_eq!(approach(9.0, 10.0, 3.0), 10.0);
        assert_eq!(approach(10.0, 0.0, 4.0), 6.0);
        assert_eq!(approach(1.0, 0.0, 4.0), 0.0);
        assert_eq!(approach(-1.0, -1.0, 2.0), -1.0);
        assert_eq!(approach(0.25, 0.75, 0.0), 0.25);
    }

    #[test]
    fn scripts_spawn_tasks_that_run_alongside() {
        let mut scripts = scripts(
            "local wg = require('@wingine')
             function child(times) for _ = 1, times do tick() wg.wait() end end
             function parent() wg.spawn(child, 3) wg.wait() tick() end",
        );
        let count = counter(&scripts);
        let parent = scripts.spawn("parent", ()).unwrap();
        assert_eq!(count.get(), 1, "the child ran right away");
        assert_eq!(scripts.task_count(), 2);
        scripts.update(FRAME).unwrap();
        assert_eq!(count.get(), 3, "both ran");
        assert!(!scripts.is_running(parent));
        scripts.update(FRAME).unwrap();
        scripts.update(FRAME).unwrap();
        assert_eq!(count.get(), 4);
        assert_eq!(scripts.task_count(), 0);
    }

    #[test]
    fn tasks_spawned_while_loading_resume_on_the_next_update() {
        let mut scripts = Scripts::new().unwrap();
        let count = counter(&scripts);
        scripts
            .load_source(
                "test",
                "local wg = require('@wingine') wg.spawn(function() tick() wg.wait() tick() end)",
            )
            .unwrap();
        assert_eq!(count.get(), 1);
        scripts.update(FRAME).unwrap();
        assert_eq!(count.get(), 2, "resumed on the first update");
        assert_eq!(scripts.task_count(), 0, "finished");
    }

    #[test]
    fn a_failing_task_stops_and_the_others_carry_on() {
        let mut scripts = scripts(
            "local wg = require('@wingine')
             function fail() wg.wait() error(\"broken\") end
             function steady() while true do tick() wg.wait() end end",
        );
        let count = counter(&scripts);
        let failing = scripts.spawn("fail", ()).unwrap();
        let steady = scripts.spawn("steady", ()).unwrap();
        let err = scripts.update(FRAME).unwrap_err();
        assert!(err.to_string().contains("test:2: broken"), "{err}");
        assert!(!scripts.is_running(failing));
        assert!(scripts.is_running(steady));
        assert_eq!(count.get(), 2);
        scripts.update(FRAME).unwrap();
        assert_eq!(count.get(), 3);
    }

    #[test]
    fn a_task_failing_as_it_starts_does_not_fail_its_caller() {
        let mut scripts = scripts(
            "local wg = require('@wingine') function parent() wg.spawn(function() error('broken') end) tick() wg.wait() tick() end",
        );
        let count = counter(&scripts);
        let parent = scripts.spawn("parent", ()).unwrap();
        assert_eq!(count.get(), 1, "the parent carried on");
        let err = scripts.update(FRAME).unwrap_err();
        assert!(err.to_string().contains("broken"), "{err}");
        assert_eq!(count.get(), 2);
        assert!(!scripts.is_running(parent));
        scripts.update(FRAME).unwrap();
    }

    #[test]
    fn cancelled_tasks_stop() {
        let mut scripts = scripts(
            "local wg = require('@wingine') function run() while true do tick() wg.wait() end end",
        );
        let count = counter(&scripts);
        let task = scripts.spawn("run", ()).unwrap();
        scripts.cancel(task);
        scripts.update(FRAME).unwrap();
        assert_eq!(count.get(), 1);
        assert!(!scripts.is_running(task));
    }

    #[test]
    fn calling_a_function_that_waits_fails() {
        let scripts = scripts("local wg = require('@wingine') function run() wg.wait(1) end");
        let err = scripts.call::<()>("run", ()).unwrap_err();
        assert!(
            err.to_string().contains("start it with `Scripts::spawn`"),
            "{err}"
        );
    }

    #[test]
    fn missing_functions_are_named() {
        let mut scripts = scripts("value = 3");
        let err = scripts.spawn("value", ()).unwrap_err();
        assert!(err.to_string().contains("`value` is integer"), "{err}");
        let err = scripts.call::<()>("nothing", ()).unwrap_err();
        assert!(err.to_string().contains("`nothing` is nil"), "{err}");
    }

    #[test]
    fn syntax_errors_name_the_file_and_line() {
        // Named for this process, so test runs from other checkouts don't share it.
        let directory =
            std::env::temp_dir().join(format!("wingine-lua-tests-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("broken.luau");
        fs::write(&path, "function ok() end\nfunction broken(\n").unwrap();
        let err = Scripts::new().unwrap().load(&path).unwrap_err();
        fs::remove_dir_all(&directory).unwrap();
        assert!(err.to_string().contains("broken.luau:"), "{err}");
    }

    #[test]
    fn missing_files_fail_to_load() {
        let err = Scripts::new().unwrap().load("no/such/script.luau");
        assert!(matches!(err, Err(Error::ReadFile { .. })));
    }

    #[test]
    fn the_standard_library_is_read_only() {
        let scripts = Scripts::new().unwrap();
        assert!(scripts.load_source("test", "string.upper = nil").is_err());
        assert!(
            scripts
                .load_source("test", "print('hello', 1, nil)")
                .is_ok()
        );
    }

    #[test]
    fn globals_carry_over_between_scripts() {
        let scripts = scripts("greeting = 'hi'");
        scripts
            .load_source("second", "function greet() return greeting end")
            .unwrap();
        assert_eq!(scripts.call::<String>("greet", ()).unwrap(), "hi");
    }

    #[test]
    fn directions_are_strings() {
        let scripts = scripts("function turn(d) return d end");
        let turned: Direction = scripts.call("turn", Direction::Left).unwrap();
        assert_eq!(turned, Direction::Left);
        assert_eq!(scripts.call::<String>("turn", Direction::Up).unwrap(), "up");
        assert!(scripts.call::<Direction>("turn", "north").is_err());
    }

    /// Converts the Luau `expression` to `T`.
    fn convert<T: FromLua>(expression: &str) -> mlua::Result<T> {
        let scripts = Scripts::new().unwrap();
        scripts.lua().load(format!("return {expression}")).eval()
    }

    #[test]
    fn keys_and_buttons_are_names() {
        assert_eq!(convert::<Key>("'space'").unwrap(), Key::Space);
        assert_eq!(convert::<MouseButton>("'Left'").unwrap(), MouseButton::Left);
        let err = convert::<Key>("'Shift'").unwrap_err();
        assert!(err.to_string().contains("unknown key `Shift`"), "{err}");
        assert!(convert::<Key>("32").is_err());
    }

    #[test]
    fn colors_are_hex_strings_tables_or_numbers() {
        assert_eq!(
            convert::<Color>("'#f2c14e'").unwrap(),
            Color::rgb8(0xf2, 0xc1, 0x4e)
        );
        assert_eq!(
            convert::<Color>("0xf2c14e80").unwrap(),
            Color::rgba8(0xf2, 0xc1, 0x4e, 0x80)
        );
        assert_eq!(convert::<Color>("3").unwrap(), Color::rgba8(0, 0, 0, 3));
        let color = Color::rgba8(0x12, 0x34, 0x56, 0x78);
        assert_eq!(packed_color(color), 0x12345678);
        assert_eq!(
            convert::<Color>("'#00000080'").unwrap(),
            Color::rgba8(0, 0, 0, 0x80)
        );
        assert_eq!(
            convert::<Color>("{ r = 1, g = 0.5, b = 0 }").unwrap(),
            Color::rgb(1.0, 0.5, 0.0)
        );
        assert_eq!(
            convert::<Color>("{ r = 0, g = 0, b = 0, a = 0.25 }").unwrap(),
            Color::rgba(0.0, 0.0, 0.0, 0.25)
        );
        for invalid in [
            "'f2c14e'",
            "'#f2c14'",
            "'#+2c14e'",
            "'red'",
            "-1",
            "0.5",
            "0x100000000",
            "true",
        ] {
            assert!(convert::<Color>(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn identifiers_are_names_luau_accepts() {
        for name in ["graphics", "_x1", "continue", "A1"] {
            assert!(is_identifier(name), "{name}");
        }
        for name in ["", "1x", "the mill", "my-name", "end", "until", "nil"] {
            assert!(!is_identifier(name), "{name}");
        }
    }

    #[test]
    fn play_settings_default_what_they_leave_out() {
        assert_eq!(
            convert::<PlaySettings>("nil").unwrap(),
            PlaySettings::default()
        );
        assert_eq!(
            convert::<PlaySettings>("{ pan = -0.5 }").unwrap(),
            PlaySettings {
                pan: -0.5,
                ..Default::default()
            }
        );
        assert_eq!(
            convert::<PlaySettings>("{ looping = true, fade_in = 0.5 }").unwrap(),
            PlaySettings {
                looping: true,
                fade_in: 0.5,
                ..Default::default()
            }
        );
        assert!(convert::<PlaySettings>("1").is_err());
        for invalid in [
            "{ speed = 0 }",
            "{ speed = -1 }",
            "{ volume = math.huge }",
            "{ pan = 0/0 }",
            "{ fade_in = 'slowly' }",
        ] {
            assert!(convert::<PlaySettings>(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn stream_settings_default_what_they_leave_out() {
        assert_eq!(
            convert::<StreamSettings>("nil").unwrap(),
            StreamSettings::default()
        );
        assert_eq!(
            convert::<StreamSettings>("{ channels = 2, music = true }").unwrap(),
            StreamSettings {
                channels: 2,
                music: true,
                ..Default::default()
            }
        );
        for invalid in [
            "1",
            "{ channels = 1.5 }",
            "{ channels = 3 }",
            "{ volume = 'loud' }",
        ] {
            assert!(convert::<StreamSettings>(invalid).is_err(), "{invalid}");
        }
    }
}
