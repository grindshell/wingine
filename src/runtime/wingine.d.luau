-- The types of the engine's API for Luau games, as a definitions file for luau-lsp, which checks
-- scripts against them and shows their docs on hover. The editor hands it to luau-lsp itself; to
-- use it from another editor, see `docs/editor.md`. It follows the reference in `docs/api/`, and
-- `tests/runtime.rs` checks it declares every function the engine's tables hold, and
-- `src/runtime/gui.rs` every method of `Ui`.
--
-- The API is a module, not globals, so this declares no globals but tests': its tables are types,
-- gathered in `Wingine`, which `require("@wingine")` returns. luau-lsp reads that through a file
-- a game's `.luaurc` aliases as `wingine`, `wingine.luau` beside this one, which says only that
-- it returns a `Wingine`; the engine never follows the alias. Every type is exported, so a script
-- can name one: `local camera: Camera3d`.
--
-- A game's own `update`, `draw`, `gui`, `close_requested` and `reloading` aren't declared, since
-- the game defines them. Write `function gui(ui: Ui)`, so luau-lsp knows what `ui` is.

--- A color: a hex string such as `"#f2c14e"` or `"#00000080"`, a table of components from 0 to 1
--- (`a` is 1 if left out), or a number `0xRRGGBBAA`, which passes fastest.
export type Color = string | number | ColorComponents

--- A color as components from 0 to 1. `a` is opacity, and 1 if left out.
export type ColorComponents = { r: number, g: number, b: number, a: number? }

--- A rectangle: its top-left corner, `x` and `y`, and its size.
export type Rect = { x: number, y: number, width: number, height: number }

--- A key's name, such as `"Space"`, `"W"` or `"Digit1"`, in any case. Keys are physical, named for
--- where they are on a US QWERTY keyboard.
export type Key = string

--- `"left"`, `"right"`, `"middle"`, `"back"` or `"forward"`, in any case.
export type MouseButton = string

--- A gamepad button's name, such as `"South"`, `"Start"` or `"DPadUp"`, or a stick's direction,
--- such as `"LeftStickLeft"`, in any case. Buttons are named for where they are on the gamepad.
export type GamepadButton = string

--- What an action is bound to: a `Key`, a `GamepadButton`, or a mouse button as `"MouseLeft"`,
--- `"MouseRight"`, `"MouseMiddle"`, `"MouseBack"` or `"MouseForward"`, in any case, since `"Left"`
--- and `"Right"` are the arrow keys.
export type Control = string

--- A direction on the grid.
export type Direction = "up" | "down" | "left" | "right"

--- How a window covers the screen: `"borderless"`, a window without borders covering it, or
--- `"exclusive"`, the screen given over to the game at a video mode of its own. Nil where these
--- take one is a window of its own size.
export type Fullscreen = "borderless" | "exclusive"

--- How a fixed resolution fills the window: `"whole"`, scaled up by the largest whole number that
--- fits, with black bars; `"fit"`, as large as fits keeping its shape, filling the window's height
--- or width; or `"stretch"`, filling it both ways.
export type Scaling = "whole" | "fit" | "stretch"

--- How what's drawn mixes with what's under it: `"normal"`, covering it as much as it's opaque;
--- `"add"`, adding to it, only ever brightening, for fire and glows; `"multiply"`, multiplying it,
--- only ever darkening, for shadows and night; or `"screen"`, brightening it as much as its color
--- is bright, never past white, for soft light.
export type Blend = "normal" | "add" | "multiply" | "screen"

--- What an emitter of particles sends out, how often, and how its particles move and look as they
--- age: for `graphics.new_particles` and particles nodes. Ranges are `{ least, most }`, each
--- particle getting a value between them at random, or one number for every particle. Lists over a
--- particle's life are spread evenly from its start to its end.
export type ParticleSettings = {
    --- Whether it sends particles out at its `rate`. By default, true.
    emitting: boolean?,
    --- Particles a second, while emitting. By default, 10.
    rate: number?,
    --- The most particles alive at once, from 1 to 100,000. By default, 500.
    limit: number?,
    --- Seconds it runs for as it first advances, so a fire is already burning. By default, 0.
    warmup: number?,
    --- Where its randomness starts. By default, the emitter's own.
    seed: number?,
    --- Seconds a particle lives, above 0. By default, 1.
    lifetime: (number | { number })?,
    --- How fast a particle starts, in units a second. By default, 20.
    speed: (number | { number })?,
    --- The way particles fly, in radians clockwise from right, as the emitter is turned: `-math.pi
    --- / 2` is up. By default, 0.
    direction: number?,
    --- How many radians wide the ways they fly are, centered on `direction`. By default, a full
    --- turn, every way.
    spread: number?,
    --- How much faster particles fly each second, `{ x, y }`. By default, `{ 0, 0 }`.
    gravity: { number }?,
    --- How quickly particles slow down: each second, they keep `e^-drag` of their speed. By
    --- default, 0.
    drag: number?,
    --- How far a particle is turned as it starts, in radians, clockwise. By default, 0.
    angle: (number | { number })?,
    --- How fast a particle turns, in radians a second, clockwise. By default, 0.
    spin: (number | { number })?,
    --- A particle's sizes over its life: times its sprite's size, or its width without one. By
    --- default, `{ 1 }`.
    scales: { number }?,
    --- A particle's colors over its life, multiplying its sprite's. By default, white.
    colors: { Color }?,
    --- How particles mix with what's under them. By default, `"normal"`.
    blend: Blend?,
    --- Whether particles move with the emitter after they've left it. By default, false: they stay
    --- where they were sent out, so a moving emitter leaves a trail.
    attached: boolean?,
}

--- What a particle in a 3D view is drawn as: its sprite, or a square, facing the camera; the same
--- stretched back along the way it flies; or its emitter's mesh, turned in 3D.
export type Look = "billboard" | "streak" | "mesh"

--- What an emitter in a 3D view sends out, and how its particles move and look: for
--- `graphics.new_particles` and particles nodes in a view. As `ParticleSettings`, but that its
--- particles fly along its `+z`, within a cone `spread` is half the angle of, so it has no
--- `direction`; its `gravity` has three numbers; and its scales are widths in world units.
export type ParticleSettings3d = {
    --- What each particle is drawn as. By default, `"billboard"`. A script's emitter is a 3D one
    --- by having it, or a `gravity` of three numbers.
    look: Look?,
    --- A streak's length, for each world unit a second it flies, added to its width. By default,
    --- 0.02.
    streak: number?,
    --- Whether the view's light falls on its particles; unlit, they show their colors as they
    --- are. By default, false.
    lit: boolean?,
    --- How much of their own colors lit particles show whatever lights them. By default, black.
    glow: Color?,
    --- How much of its speed a particle keeps as it bounces off the plane it was sent out from,
    --- or `false` to pass through everything, as by default.
    bounce: (number | boolean)?,
    emitting: boolean?,
    rate: number?,
    limit: number?,
    warmup: number?,
    seed: number?,
    lifetime: (number | { number })?,
    speed: (number | { number })?,
    --- Half the angle of the cone particles fly in, about the emitter's `+z`, in radians: pi or
    --- more every way, as by default.
    spread: number?,
    --- How much faster particles fly each second, `{ x, y, z }`. By default, `{ 0, 0, 0 }`.
    gravity: { number }?,
    drag: number?,
    angle: (number | { number })?,
    spin: (number | { number })?,
    --- A particle's widths over its life, in world units. By default, `{ 1 }`.
    scales: { number }?,
    colors: { Color }?,
    blend: Blend?,
    attached: boolean?,
}

--- How `audio.play` plays a sound.
export type PlaySettings = {
    --- Linear volume: 1 is as recorded. By default, 1.
    volume: number?,
    --- Playback speed, which changes the pitch with it: 2 is twice as fast and an octave higher.
    --- Above 0, and by default 1.
    speed: number?,
    --- From -1 (left) through 0 (center) to 1 (right). By default, 0.
    pan: number?,
    --- Whether the sound plays over and over until its voice stops it. By default, false.
    looping: boolean?,
    --- Seconds it fades in over from silence. By default, 0: at once.
    fade_in: number?,
}

--- How `audio.play_song` plays a song.
export type SongSettings = {
    --- Linear volume: 1 is as written. By default, 1.
    volume: number?,
    --- Seconds it fades in over from silence. By default, 0: at once.
    fade_in: number?,
    --- The section it starts with, by name. By default, the song's start.
    section: string?,
    --- Beats into that section it starts. By default, 0.
    beat: number?,
}

--- How `audio.play_stream` plays a stream.
export type StreamSettings = {
    --- Samples for each moment: 1, heard from both speakers alike, or 2, one for the left then one
    --- for the right. By default, 1.
    channels: number?,
    --- Linear volume: 1 is as pushed. By default, 1.
    volume: number?,
    --- Seconds it fades in over from silence. By default, 0: at once.
    fade_in: number?,
    --- Whether it's music, so `audio.set_music_volume` sets its volume, rather than a sound effect.
    --- By default, false.
    music: boolean?,
}

--- When a change to a song playing happens: at once, at the start of the next beat or bar, or
--- when the section playing ends, in place of what would follow it.
export type SongTime = "now" | "beat" | "bar" | "section"

--- How `performance:set_tempo` changes the tempo.
export type TempoSettings = {
    --- When it starts to change. By default, now.
    at: SongTime?,
    --- How many beats it slides to the new tempo over. By default, 0: at once.
    over: number?,
}

--- Something that happened in a song playing, as `performance:events` lists them and listeners
--- get them. Its `kind` says which of its other fields it has.
export type SongEvent = {
    --- "section", a section started: `section`. "beat", a beat started: `bar` and `beat`, each
    --- from 1. "marker", the song passed a marker: `section` and `name`. "note", a note started
    --- on a track listened to: `track`, `pitch`, such as "C#4", and `velocity`. "end", the song
    --- ended: its last section is over and its notes have faded.
    kind: "section" | "beat" | "marker" | "note" | "end",
    section: string?,
    bar: number?,
    beat: number?,
    name: string?,
    track: string?,
    pitch: string?,
    velocity: number?,
}

--- A listener `performance:on` started, for `performance:off` to stop.
export type SongListener = {
    --- Whether it's still listening.
    listening: boolean,
}

--- How `graphics.load_sprite_sheet` samples an image.
export type SheetSettings = {
    --- Whether it's filtered where it's drawn larger or smaller than its texels, with mipmaps, as
    --- painted art is, or each pixel takes the texel nearest it, so pixel art stays crisp. Its
    --- texels blend with those beside them, so keep a smooth picture to a file of its own. By
    --- default, false.
    smooth: boolean?,
}

--- How `graphics.load_font` draws a TrueType or OpenType font.
export type FontSettings = {
    --- How many pixels its em is. A pixel font made as a TrueType font is drawn at the size it was
    --- made for, or a whole number of times it, to fit its pixels.
    size: number,
    --- Whether pixels its outlines partly cover are partly opaque, or each opaque or clear, so a
    --- pixel font stays crisp. By default, true.
    smooth: boolean?,
}

--- A kind of tile, for `tileset:add`.
export type Tile = {
    --- The sprite drawn, stretched to fill the cell.
    sprite: Sprite,
    --- A color the sprite's colors are multiplied by. By default, white.
    tint: Color?,
    --- Whether a cell holding this tile, on any layer, blocks movement. By default, false.
    solid: boolean?,
}

--- How long the frame before took, in seconds measured on the CPU, and how much it drew.
export type FrameStats = {
    --- The whole frame: updating, drawing, rendering, and waiting for vsync and the GPU.
    frame: number,
    --- The frame's updates: `update`, the tasks and native libraries' update hooks.
    update: number,
    --- `draw` and native libraries' draw hooks: recording what to draw.
    draw: number,
    --- Uploading what was drawn to the GPU and submitting draw calls.
    render: number,
    --- Quads drawn: sprites, rectangles and glyphs of text.
    quads: number,
    --- Triangles of the meshes and billboards drawn in 3D views, less those out of sight.
    triangles: number,
    --- Draw calls: one for each run of quads with the same texture, and one for each kind of mesh,
    --- or billboard, each 3D view drew: the same mesh showing the same texture.
    draw_calls: number,
    --- Meshes, parts of models, billboards and glyphs of 3D text that 3D views left out for
    --- being out of sight.
    out_of_sight: number,
    --- Lights that lit 3D views.
    lights: number,
    --- Lights that reached what a 3D view saw but didn't light it, there being more than the 32
    --- that light a view at once.
    lights_left_out: number,
    --- Shadow maps those lights took, and one for each 3D view whose sun cast shadows. Each draws
    --- its view's meshes that cast shadows again, from a light or along the sunlight, in draw
    --- calls `draw_calls` doesn't count.
    shadow_maps: number,
    --- Meshes and parts of models drawn into those shadow maps, each counted once for each map
    --- that drew it: a map leaves out those wholly outside what it takes in, but for a native
    --- library's meshes drawn in sight, all of which a sun's map draws. 0 for a frame that
    --- wasn't rendered.
    shadow_meshes: number,
    --- Lights with `shadows` that lit a 3D view without them, there being more than the 24
    --- shadow maps a view has.
    shadows_left_out: number,
    --- What each native library cost the frame, by the name of its table: its share of `update`
    --- and `draw`.
    libraries: { [string]: LibraryStats },
}

--- What a native library cost a frame: in its updates, and in laying out its interface and
--- drawing.
export type LibraryStats = {
    update: LibraryPhaseStats,
    draw: LibraryPhaseStats,
}

--- What a native library cost a frame's updates, or its drawing.
export type LibraryPhaseStats = {
    --- The seconds its hooks took.
    hooks: number,
    --- How many calls scripts made into it.
    calls: number,
    --- The seconds those calls took, or nil unless calls were timed through the whole frame, as
    --- `graphics.time_library_calls` has them.
    call_time: number?,
}

--- A camera looking into a 3D world, for a `View3d`. 3D coordinates are right-handed with `y` up:
--- looking along `-z`, `x` points right and `z` toward the camera.
export type Camera3d = {
    --- Where the camera is.
    position: vector,
    --- The point it looks at, which shows in the middle of the view.
    target: vector,
    --- Which way is up the view, as near as it can be. By default, `vector.create(0, 1, 0)`.
    up: vector?,
    --- With perspective, the angle the view takes in from its bottom edge to its top, in
    --- radians. By default, 0.8.
    fov: number?,
    --- Without perspective, how many world units the view shows from its bottom edge to its top.
    --- A camera has a `fov` or a `height`, not both.
    height: number?,
    --- How near to the camera things show. By default, 0.1.
    near: number?,
    --- How far from the camera things show. By default, 1000.
    far: number?,
}

--- How a 3D view is lit: by a sun, from one direction, and ambient light from all around. White
--- light shows surfaces as they are, and the two together light them no brighter than that,
--- unless the view's highlights let light past white.
export type Lighting = {
    --- The way the sun's light goes. By default, down from above, a little to the right and in
    --- front: `vector.create(-0.3, -1, -0.5)`.
    direction: vector?,
    --- The sun's light, on surfaces facing it. By default, `"#cccccc"`.
    color: Color?,
    --- The light on every surface. By default, `"#808080"`.
    ambient: Color?,
    --- How the sun casts shadows. By default, it casts none.
    shadows: SunShadows?,
    --- How light past white shows. By default, light stops at white, and a surface shows no
    --- brighter than its own color.
    highlights: Highlights?,
    --- Lights at places in the view, for `graphics.begin_3d`. A scene's view is lit by its light
    --- nodes instead. A view is lit by 32 at once: of those that reach what its camera sees, the
    --- nearest to the camera.
    lights: { Light }?,
}

--- How a view's sun casts shadows: its meshes and models in the sunlight's way shade what's behind
--- them, but for those drawn with `casts_shadow = false` or a `blend`, and never billboards. They
--- have hard edges, and reach only so far from the point the camera looks at.
export type SunShadows = {
    --- How far from the point the camera looks at shadows fall, fading out over the last tenth,
    --- in world units, above 0. The shorter, the finer their edges: a 2048th of twice the reach.
    --- A first-person camera looks at a point about half the reach ahead, so they reach ahead.
    reach: number,
    --- How much of the sun's light a shadow takes, from 0 to 1. By default, 1, all of it.
    darkness: number?,
}

--- Light past white in a view: all its light together can be as much as `most` times white on a
--- surface, which then shows up to that many times its color, and what the view shows eases
--- toward white past `knee` rather than stopping there, each channel apart, so what's lit
--- brighter than white turns pale. Its sky, and what blends onto the canvas, such as particles
--- that add, still stop at white.
export type Highlights = {
    --- How many times white light can be on a surface, 1 or more.
    most: number,
    --- How bright a channel of what the view shows can be before it eases toward white, from 0
    --- to below 1: no brighter, it shows as it would without highlights, and white shows a little
    --- below white. By default, 0.8.
    knee: number?,
}

--- What a light gives: a light node's settings, for `node:light` and `node:set_light`. Its light
--- falls off in a straight line, to nothing at its range, and adds to the view's other light, all
--- of it together no brighter than white, or than its highlights' `most` times white.
export type LightSettings = {
    --- Its light on a surface facing it squarely, at its place. By default, white. From
    --- `node:light`, a number.
    color: Color?,
    --- How far it reaches, in world units, above 0. By default, 5.
    range: number?,
    --- How many times its color it gives, 0 or more: over 1 keeps it bright farther out. By
    --- default, 1.
    energy: number?,
    --- Half the angle of a spot light's cone, in radians, above 0 and up to pi. Without one,
    --- it's a point light, shining every way.
    cone: number?,
    --- The part of the cone, from its rim inward, across which a spot light fades, from 0, a
    --- hard rim, to 1. By default, 0.
    edge: number?,
    --- Whether the view's meshes and models in its way shade what's behind them, with a hard
    --- edge. Billboards shade nothing. A view has 24 shadow maps, which the lights nearest its
    --- camera take first: a spot light whose cone is no more than a sixth of a turn takes one,
    --- and any other light six. A light there are none left for lights without shadows. By
    --- default, `false`.
    shadows: boolean?,
    --- The box it lights within, faces and all (allowing for floating-point roundoff at a face),
    --- if it keeps to one: six numbers, its least
    --- corner and then its most, `{ x0, y0, z0, x1, y1, z1 }`, each less than the other every
    --- way. A light node's is in the coordinates its node's place is in, its parent's, and moves,
    --- turns and stretches with that; one for `graphics.begin_3d` is in the world's. Outside it,
    --- it lights nothing, whatever its range, so a light without shadows can be kept from
    --- lighting through walls and floors. `false`, for `node:set_light`, takes it away. By
    --- default, none.
    bounds: ({ number } | false)?,
}

--- A light at a place in a 3D view, for `graphics.begin_3d`.
export type Light = LightSettings & {
    --- Where it is.
    position: vector,
    --- The way a spot light shines: a light with a `cone` has one.
    direction: vector?,
}

--- Fog in a 3D view: what it shows fades to a color with its distance from the camera, in a
--- straight line, from none at `near` to nothing but the fog at `far` and beyond. The distance is
--- from where the camera is, or for an orthographic camera, how far ahead of it. In a view with a
--- `sky`, what's far fades into the sky instead, the way it's seen from the camera, and `color`
--- goes unused. A view without one draws no background, so clear the canvas to the fog's color
--- for the far side of a world to fade into what's behind it. A light none of whose reach is
--- nearer than `far` lights nothing that shows, so isn't one of the view's.
export type Fog = {
    --- What things fade to. By default, white. From `node:fog`, a number.
    color: Color?,
    --- How far from the camera fog begins, in world units, 0 or more. By default, 0.
    near: number?,
    --- How far from the camera there's nothing but fog, in world units, more than `near`.
    far: number,
}

--- A 3D view's sky: what it shows wherever nothing is drawn, all round the camera as though
--- infinitely far off, so it turns as the camera does and never comes nearer. It's the color of
--- its horizon level with the camera, becoming its zenith's up to `band` radians over it and its
--- ground's down to `band` under it, in a straight line in the height of the way each pixel
--- looks, mixed in linear light. It covers what was drawn on the canvas before the view, and the
--- view's fog fades into it. It lights nothing. An orthographic camera looks the same way from
--- every pixel, so its sky is one color.
export type Sky = {
    --- Its color straight up, and from `band` up. By default, the horizon's. From `node:sky`, a
    --- number.
    zenith: Color?,
    --- Its color level with the camera. By default, black. From `node:sky`, a number.
    horizon: Color?,
    --- Its color straight down, and from `band` down. By default, the horizon's. From
    --- `node:sky`, a number.
    ground: Color?,
    --- How far up and down from the horizon it becomes the zenith's color and the ground's, in
    --- radians, above 0: past a quarter turn is a quarter turn. By default, a quarter turn.
    band: number?,
}

--- A 3D view, for `graphics.begin_3d`, `graphics.project` and `graphics.ray`.
export type View3d = {
    camera: Camera3d,
    --- Where on the canvas the view shows. By default, the whole canvas.
    rect: Rect?,
    --- By default, the default sun and ambient light.
    lighting: Lighting?,
    --- What it shows fades to with distance. By default, nothing.
    fog: Fog?,
    --- What it shows wherever nothing is drawn, which its fog fades into. By default, nothing:
    --- what was drawn before it shows.
    sky: Sky?,
}

--- How `graphics.draw_text_3d` sizes, lines up and colors its text.
export type Text3dOptions = {
    --- How far apart its lines are, in world units: a line's height. By default, 1.
    height: number?,
    --- Which of its ends, or its middle, is at its position, which lines its lines up the same
    --- way. By default, `"center"`.
    align: ("left" | "center" | "right")?,
    --- What its colors are multiplied by, as a billboard's tint. By default, white.
    color: Color?,
    --- How much of its own colors it shows whatever lights it, as a billboard's glow. By
    --- default, black: none.
    glow: Color?,
}

--- How something placed in 3D is turned and stretched about its origin: scaled, rolled,
--- pitched and turned, in that order, or by `axes`, which say all of that at once.
export type Orientation3d = {
    --- Radians to turn about `y`, counter-clockwise seen from above.
    yaw: number?,
    --- Radians to turn about `x`, counter-clockwise seen from `+x`.
    pitch: number?,
    --- Radians to turn about `z`, counter-clockwise seen from `+z`.
    roll: number?,
    --- A scale along every axis, or a vector of one for each.
    scale: (number | vector)?,
    --- Where its `x`, `y` and `z` axes go, as `pose:placed` and `model:node` give them, to put
    --- it where a node is: in its place of `yaw`, `pitch`, `roll` and `scale`, which it can't
    --- be given with.
    axes: { vector }?,
}

--- How `graphics.draw_mesh` and `graphics.draw_model` place, color and light what they draw:
--- scaled, rolled, pitched and turned, in that order, about its origin, or by `axes`.
export type DrawOptions3d = Orientation3d & {
    --- A color its colors are multiplied by. By default, white.
    tint: Color?,
    --- Whether it shades what's behind it from lights with `shadows`. By default, `true`.
    casts_shadow: boolean?,
    --- How much of its own colors it shows whatever lights it, as full light would show them at
    --- white. By default, black: none. A model's parts give off their file's emission besides.
    glow: Color?,
    --- How it blends with what's behind it, as see-through as its colors say: drawn after the
    --- view's opaque meshes, and while any of the view blends `"normal"`, among all that blend
    --- the farthest first, showing both its sides and casting no shadow. By default, none: it's
    --- opaque.
    blend: Blend?,
}

--- How `graphics.draw_mesh` places, colors and lights a mesh, and what it shows.
export type MeshOptions = DrawOptions3d & {
    --- The sprite the mesh shows. By default, none: white.
    sprite: Sprite?,
    --- How many world units apart the sprite repeats across each face, whatever the mesh's
    --- scale, measured along its axes from the world's origin, so blocks side by side show it
    --- with no seam. By default, 0: once across each face, as the mesh's corners say.
    tile: number?,
    --- RGB light added by `draw_mesh` independently of its tint. Defaults to black.
    emission: Color?,
}

--- Placement and lighting as for a mesh. A model's parts show their own sprites as modelled and
--- give off their materials' emission, so it takes no `sprite`, `tile` or `emission`.
export type ModelOptions = DrawOptions3d & {
    --- Bends the model by this pose. By default it is drawn as modelled.
    pose: Pose?,
}

export type ModelPartOptions = ModelOptions & {
    --- Replaces the material's base color before multiplying by tint and vertex colors.
    color: Color?,
}

--- A corner of a mesh's triangles, for `graphics.new_mesh`.
export type MeshVertex = {
    position: vector,
    --- Which way the surface faces here, for lighting. By default, up.
    normal: vector?,
    --- Where on the sprite this corner shows, from 0 at its left and top to 1 at its right and
    --- bottom. By default, 0.
    u: number?,
    v: number?,
    --- Multiplies the sprite's colors here. By default, white.
    color: Color?,
}

--- The triangles of a mesh, for `graphics.new_mesh`.
export type MeshData = {
    vertices: { MeshVertex },
    --- Three vertices for each triangle, counting from 1, counter-clockwise seen from the side it
    --- faces. Triangles show only from that side.
    indices: { number },
}

--- A 2D physics world, for `physics.world`.
export type WorldOptions = {
    --- How many of the scene's units make a metre, which Rapier tunes itself for and densities
    --- are of a square of. By default, 16.
    metre: number?,
    --- How fast dynamic bodies falling speed up each second, down the scene, in its units. By
    --- default, 9.81 metres' worth, as Earth's gravity does; 0 for a game seen from above.
    gravity: number?,
}

--- How `world:add` makes a node solid in 2D, or gives it a body. A tile map or a tile layer is
--- solid where its solid tiles are, and takes none of these.
export type ColliderOptions = {
    --- Whether only the node's edges are solid, keeping what's inside in and what's outside out,
    --- rather than all of it. Only for a fixed box. By default, false.
    edges: boolean?,
    --- Makes it a sensor: an area nothing bumps into, which `world:inside` tells what's in. Fixed
    --- or kinematic, and not with `edges`.
    sensor: boolean?,
    --- How it moves: not at all (`"fixed"`, the default), as it's pushed and falls
    --- (`"dynamic"`), or where its node is put (`"kinematic"`, a character's).
    body: ("fixed" | "dynamic" | "kinematic")?,
    --- What it's shaped as, from what its node covers: that (`"box"`, the default), or the circle
    --- inside it as wide as its widest side (`"circle"`).
    shape: ("box" | "circle")?,
    --- How heavy each square metre of it is. By default, 1.
    density: number?,
    --- How much it grips what slides along it, from 0 for ice. By default, 0.5.
    friction: number?,
    --- How much it bounces, from 0 for not at all to 1 for as fast as it hit. By default, 0.
    bounce: number?,
    --- Makes it a character, which `world:walk` walks: an upright box, kinematic.
    character: CharacterOptions2d?,
}

--- A 2D character's size and how it walks, for `ColliderOptions.character`.
export type CharacterOptions2d = {
    --- How wide its box is. By default, as wide as what its node covers.
    width: number?,
    --- How tall it is, from its feet, its node's position. By default, as tall as what its node
    --- covers.
    height: number?,
    --- The highest it steps up, as onto a stair. By default, a third of its height.
    step: number?,
    --- The steepest slope it walks up and stands on, in radians. By default, 45 degrees
    --- (`math.pi / 4`).
    slope: number?,
    --- How heavy it is, for how hard it pushes dynamic bodies. By default, 1.
    mass: number?,
}

--- A 3D physics world, for `physics.world_3d`.
export type World3dOptions = {
    --- How fast dynamic bodies falling speed up each second. By default, 9.81 down, as Earth's
    --- gravity does in metres.
    gravity: vector?,
}

--- How `world:add` gives a node in a 3D view a body.
export type BodyOptions = {
    --- How it moves: not at all (`"fixed"`, the default), as it's pushed and falls
    --- (`"dynamic"`), or where its node is put (`"kinematic"`, a character's).
    body: ("fixed" | "dynamic" | "kinematic")?,
    --- What it's shaped as, from what its node shows: its triangles (`"triangles"`, by default
    --- for fixed bodies, and only for them), the convex shape around them (`"hull"`, by default
    --- for the rest), the box around them (`"box"`), or the ball inside that box as wide as its
    --- widest side (`"ball"`).
    shape: ("triangles" | "hull" | "box" | "ball")?,
    --- How heavy each unit of its volume is. By default, 1.
    density: number?,
    --- How much it grips what slides along it, from 0 for ice. By default, 0.5.
    friction: number?,
    --- How much it bounces, from 0 for not at all to 1 for as fast as it hit. By default, 0.
    bounce: number?,
    --- Makes it a character, which `world:walk` walks: an upright cylinder, kinematic.
    character: CharacterOptions?,
    --- Makes it a sensor: an area nothing bumps into, which `world:inside` tells what's in.
    --- Fixed or kinematic, and shaped as a hull (by default), a box or a ball.
    sensor: boolean?,
}

--- How `world:ray` looks, in 2D or 3D.
export type RayOptions = {
    --- How far it goes, in lengths of its direction. By default, as far as there is.
    distance: number?,
    --- A node, or a list of them, whose colliders or bodies it goes through.
    except: (SceneNode | { SceneNode })?,
    --- Tags whose nodes' colliders or bodies it goes through: those of a node tagged with any
    --- of them, its own tags, not those of nodes it's in. As quick however many have them.
    except_tagged: { string }?,
}

--- How a world's overlaps look: `overlap_circle`, `overlap_ball` and `overlap_box`.
export type OverlapOptions = {
    --- A node, or a list of them, whose colliders or bodies don't count.
    except: (SceneNode | { SceneNode })?,
    --- Tags whose nodes' colliders or bodies don't count: those of a node tagged with any of
    --- them, its own tags, not those of nodes it's in. As quick however many have them.
    except_tagged: { string }?,
}

--- Where a 2D world's `world:ray` hit a collider, in the scene's coordinates.
export type RayHit = {
    --- The node whose collider it hit.
    node: SceneNode,
    --- How far along the ray, in lengths of its direction.
    distance: number,
    --- Where.
    x: number,
    y: number,
    --- The way out of the collider there, of length 1, facing back along the ray, or zero if the
    --- ray started inside the collider.
    normal_x: number,
    normal_y: number,
}

--- Where a 3D world's `world:ray` hit a body.
export type RayHit3d = {
    --- The node whose body it hit.
    node: SceneNode,
    --- How far along the ray, in lengths of its direction.
    distance: number,
    --- Where, in the view's world.
    point: vector,
    --- The way out of the body there, of length 1, facing back along the ray, or zero if the ray
    --- started inside the body.
    normal: vector,
}

--- A character's size and how it walks, for `BodyOptions.character`.
export type CharacterOptions = {
    --- How far it reaches out from its middle. By default, half the widest its node's box is
    --- across the ground.
    radius: number?,
    --- How tall it is. By default, as tall as its node's box.
    height: number?,
    --- The highest it steps up, as onto a stair. By default, a third of its height.
    step: number?,
    --- The steepest slope it walks up and stands on, in radians. By default, 45 degrees
    --- (`math.pi / 4`).
    slope: number?,
    --- How heavy it is, for how hard it pushes dynamic bodies. By default, 1.
    mass: number?,
}

--- A window of an interface, for `ui:window`. Positions and sizes are in points: the window's
--- logical pixels, not the canvas's.
export type WindowOptions = {
    --- The text in its title bar, which also tells it apart from other windows.
    title: string,
    --- Where its top-left corner starts. It can be dragged elsewhere.
    x: number?,
    y: number?,
    --- The size it starts at.
    width: number?,
    height: number?,
    --- Whether its edges can be dragged to resize it. By default, true.
    resizable: boolean?,
    --- Whether its title bar folds it away. By default, true.
    collapsible: boolean?,
}

--- An edge of the window, which a panel runs along.
export type PanelSide = "left" | "right" | "top" | "bottom"

--- A panel of an interface, for `ui:panel`.
export type PanelOptions = {
    side: PanelSide,
    --- Distinguishes panels on the same side. Give each a stable name.
    id: string?,
    --- The width it starts at, or for the top and bottom, its height, in points.
    size: number?,
    --- Whether its inner edge can be dragged to resize it.
    resizable: boolean?,
}

--- A box of an interface at a place of the game's choosing, for `ui:area`. Its place and size are
--- in points from the window's top-left corner, which `ui:to_points` finds from canvas pixels,
--- and nothing can drag or resize it.
export type AreaOptions = {
    --- Tells it apart from other areas. Required.
    id: string,
    --- Where its top-left corner is.
    x: number,
    y: number,
    --- Its size, frame and all, whatever it holds.
    width: number,
    height: number,
    --- What it's filled with, by default the panels' color. A game that draws what's under it
    --- itself gives a clear color, such as `"#00000000"`.
    fill: Color?,
}

--- A button's options, for `ui:button` and `ui:sprite_button`.
export type ButtonOptions = {
    --- Its size in points: at least this wide and tall, its text wrapping to its width. By
    --- default, its text's size. A sprite button's sprite is this size inside its frame.
    width: number?,
    height: number?,
    --- Text shown when the pointer lingers over the button: for a sprite button, by default its
    --- text.
    hover: string?,
    --- Whether it's shown as chosen, as one of a set of toggles is: the page or tool in use. Left
    --- out, it's a plain button.
    selected: boolean?,
}

--- A sprite button's options, for `ui:sprite_button`: a button's, and a color its sprite's are
--- multiplied by.
export type SpriteButtonOptions = ButtonOptions & { tint: Color? }

--- The modifiers held as a button was clicked.
export type Modifiers = { ctrl: boolean, alt: boolean, shift: boolean }

--- A field of many lines of text, for `ui:text_edit`.
export type TextEditOptions = {
    --- Which text it holds, when a field in one place holds one text then another: its cursor,
    --- selection and undo history are kept by it. By default, where the field is.
    id: string?,
    --- What tests and screen readers find it by. Nothing shows it.
    label: string?,
    --- Shown greyed out while it's empty.
    hint: string?,
    --- How many lines tall it is at least. It grows with its text. By default, 4.
    rows: number?,
    --- Whether its text is in the monospace font. By default, false.
    monospace: boolean?,
    --- Whether it takes all the room its container has left, scrolling its text within it when
    --- there's more than fits. By default, false.
    fill: boolean?,
    --- What Tab does in it: by default, moves on to the next widget. `true` types a tab
    --- character. A number from 1 to 16 indents by that many spaces, to the next stop, or each
    --- line selected a level more. Either way Shift+Tab takes a level off each line.
    tab: (boolean | number)?,
}

--- Where the cursor of a `ui:text_edit` is in its text.
export type TextCursor = {
    --- The line it's on, from 1, and how far along it, from 1, counting characters.
    line: number,
    column: number,
    --- How many bytes of the text are before it: `string.sub(text, 1, offset)` is that text.
    offset: number,
    --- The same of the other end of what's selected: `offset`, when nothing is.
    anchor: number,
}

--- A field of one line of text, for `ui:text_input`.
export type TextInputOptions = {
    --- Which text it holds, when a field in one place holds one text then another: its cursor,
    --- selection and undo history are kept by it. By default, where the field is.
    id: string?,
    --- What tests and screen readers find it by. Nothing shows it.
    label: string?,
    --- Shown greyed out while it's empty.
    hint: string?,
}

--- A bar, for `ui:progress`.
export type ProgressOptions = {
    --- Text on the bar.
    text: string?,
    --- Text shown under the bar while the pointer is over it.
    hover: string?,
    --- What tests and screen readers find it by, in place of its text. Nothing shows it.
    label: string?,
    --- Its width in points. By default, all the room left across, at least 96.
    width: number?,
}

--- A grid, for `ui:grid`.
export type GridOptions = {
    --- Tells it apart from other grids. Required.
    name: string,
    --- How many columns it has, so that its last has the rest of each row. By default, it
    --- doesn't know, and the last is as wide as what it holds.
    columns: number?,
}

--- How `ui:scroll` scrolls.
export type ScrollOptions = {
    --- Whether it keeps to its end as more is added, while it's scrolled there. By default,
    --- false.
    stick_to_bottom: boolean?,
    --- Maximum height in interface points.
    height: number?,
    --- Space to request for overflowing content when the parent offers less. Short content still shrinks to fit.
    min_height: number?,
}

--- Colors shared by the game's egui widgets, panels and popups.
export type GuiTheme = {
    dark: boolean?,
    panel: Color, window: Color, field: Color, control: Color, hover: Color, active: Color,
    text: Color, muted: Color, border: Color, accent: Color,
    radius: number?,
}

--- The font of one role text plays in an interface: the path of a TrueType or OpenType file in
--- the game's folder, or a table of it and a size in points. What's left out is egui's.
export type GuiFont = string | {
    file: string?,
    size: number?,
}

--- The fonts of an interface, for `ui:set_fonts`. Those left out are egui's own.
export type GuiFonts = {
    --- Labels, buttons, fields, small text and what canvases paint.
    body: GuiFont?,
    --- Headings and windows' titles. By default, the body's font, at 18 points.
    heading: GuiFont?,
    --- Monospace text.
    monospace: GuiFont?,
}

--- A canvas of an interface, for `ui:canvas`.
export type CanvasOptions = {
    --- What tests and screen readers find it by. Nothing shows it.
    label: string,
    --- Its size in points. By default, all the room its container has left that way.
    width: number?,
    height: number?,
}

--- What the pointer did to a `ui:canvas` this frame. Positions are in points from the canvas's
--- top-left corner.
export type CanvasInput = {
    --- Whether the pointer is over it, with nothing else in the way.
    hovered: boolean,
    --- Where the pointer is, while it's over it or dragging it: nil otherwise.
    x: number?,
    y: number?,
    --- Whether it was clicked, with the primary button pressed and let go without dragging.
    clicked: boolean,
    --- How far it was dragged this frame with the primary button held, 0 otherwise.
    dragged_x: number,
    dragged_y: number,
    --- How far the wheel scrolled this frame while the pointer was over it: positive `y` as
    --- the wheel turns away, to scroll up, and positive `x` as what shows moves right.
    scrolled_x: number,
    scrolled_y: number,
    --- How much a held Ctrl's scroll, or a pinch, zoomed this frame while the pointer was over it:
    --- above 1 in, below 1 out, and 1 for neither.
    zoom: number,
}

--- How `paint:text` and `paint:measure` lay text out.
export type PaintTextOptions = {
    --- Its size in points. By default, the interface's text's.
    size: number?,
    --- Whether it's in the monospace font. By default, false.
    monospace: boolean?,
    --- Which of its edges, or its middle, is at the `x` it's painted at. By default, `"left"`.
    align: ("left" | "center" | "right")?,
}

--- How `ui.menu` finds its items and takes input. The actions are named as `input.bind` binds
--- them, and one that isn't bound does nothing.
export type MenuOptions = {
    --- Makes the items the nodes inside the menu's node with this tag, in the order they draw,
    --- rather than its children.
    tag: string?,
    --- Whether moving past the last item that way goes round to the farthest the other way. By
    --- default, true.
    wrap: boolean?,
    --- Whether the mouse moving onto an item selects it, and clicking one picks it. By default,
    --- true.
    mouse: boolean?,
    --- The actions that move the selection, by default `"up"`, `"down"`, `"left"` and `"right"`.
    up: string?,
    down: string?,
    left: string?,
    right: string?,
    --- The action that picks the selected item, by default `"confirm"`.
    confirm: string?,
    --- The action that cancels the menu, by default `"cancel"`.
    cancel: string?,
}

--- What happened to a menu in an update.
export type MenuEvent = "moved" | "picked" | "cancelled"

--- An item of a menu from `ui.new_menu`, as the game says it is each update: where it's drawn, in
--- canvas pixels, and whether it can be selected and picked, which it can unless this says not.
export type MenuItem = {
    x: number,
    y: number,
    width: number,
    height: number,
    enabled: boolean?,
}

--- A file or folder in a folder the player picked, as `folder:list` finds it.
export type FolderEntry = {
    --- Its path in the folder picked, which the folder's methods take.
    path: string,
    kind: "file" | "folder",
    --- Its size in bytes, or 0 for a folder.
    size: number,
    --- When it last changed, in seconds since 1970 began, UTC, or 0 where the system can't tell.
    modified: number,
}

--- A folder the player picked, from `files.pick_folder` or `files.folders`, which reaches the
--- files in it and in the folders inside it, and nothing else. Paths are relative to it, names
--- joined by `/`, and can't leave it. Its methods work at any time. Two are equal when they're
--- the same folder. In a folder that has gone, moved or deleted, no file is found, `list()` is
--- nil, and writing or renaming is an error.
declare extern type Folder with
    --- Returns the folder's name, the last of its path's.
    function name(self): string
    --- Returns the files and folders in the folder at `path`, or in this one without it, in order
    --- of their paths, or nil if there's no such folder.
    function list(self, path: string?): { FolderEntry }?
    --- Returns what the file at `path` holds, or nil if there's no such file.
    function read(self, path: string): string?
    --- Writes `contents` to the file at `path`, replacing any, and making the folders it's in inside
    --- this one. It's written in full first, so stopping partway through leaves the old file as it
    --- was.
    function write(self, path: string, contents: string): ()
    --- Moves the file or folder at `from` to `to`, which mustn't be there already.
    function rename(self, from: string, to: string): ()
    --- Removes the file at `path`, if there is one. Folders are never removed.
    function remove(self, path: string): ()
    --- Returns the git repository the folder is in, the nearest at the folder or above it, or nil
    --- if it's in none. An error if it's in one kept in a way that isn't read.
    function repository(self): Repository?
end

--- A commit, as `repository:history` finds it.
export type Commit = {
    --- Its name, forty hexadecimal digits, which `repository:read` takes.
    id: string,
    --- The first line of its message.
    summary: string,
    --- Who wrote it, by name.
    author: string,
    --- When it was committed, in seconds since 1970 began, UTC.
    time: number,
}

--- The git repository a folder is in, from `folder:repository`, read and never changed. Paths are
--- the folder's, and can't leave it. Its methods work at any time, and read the repository as it
--- is then.
declare extern type Repository with
    --- Returns the branch checked out, or nil with a commit checked out that's no branch's.
    function branch(self): string?
    --- Returns the repository's branches, in order of their names.
    function branches(self): { string }
    --- Returns what the file at `path` held at `version`, or nil if there was no such file there,
    --- or there's no such version: a branch's name, else a tag's, a ref's whole name, `"HEAD"`,
    --- or a commit's `id`.
    function read(self, version: string, path: string): string?
    --- Returns the commits that changed the file or folder at `path`, or anything in the folder
    --- for `""`, the latest first, at most `limit` of them, back from the commit checked out.
    function history(self, path: string, limit: number): { Commit }
end

--- A rectangle of an image, to draw, from a sprite sheet.
declare extern type Sprite with
    --- Returns the sprite's width and height in texels.
    function size(self): (number, number)
    --- Returns a copy mirrored left to right.
    function flipped_x(self): Sprite
    --- Returns a copy mirrored top to bottom.
    function flipped_y(self): Sprite
end

--- An image divided into a grid of sprites the same size.
declare extern type SpriteSheet with
    --- Returns the sprite at `column` and `row`, counting from 0 at the top-left. A position
    --- outside the sheet is an error.
    function sprite(self, column: number, row: number): Sprite
    --- Returns how many columns and rows of sprites the sheet has.
    function size(self): (number, number)
end

--- An image of pixels a game worked out, which it can write again.
declare extern type Texture with
    --- Returns its width and height in pixels.
    function size(self): (number, number)
    --- Returns a sprite of all of it.
    function sprite(self): Sprite
    --- Writes `pixels`, sRGB RGBA bytes, four to a pixel, row by row from the top, over all of
    --- it, at any time. A frame shows what was written last before it. Fewer or more bytes than
    --- it has pixels are an error.
    function write(self, pixels: buffer): ()
end

--- A mesh uploaded to the GPU, to draw in 3D views.
declare extern type Mesh with
    --- Returns how many triangles it has.
    function triangle_count(self): number
    --- Returns the least and greatest corners of the box its vertices take up, or nothing if it
    --- has none.
    function bounds(self): (vector?, vector?)
end

--- Meshes placed together, each showing a sprite or none, loaded from a model file.
declare extern type Model with
    --- Returns how many triangles its parts have together.
    function triangle_count(self): number
    --- Returns the least and greatest corners enclosing its parts, as modelled or in this pose.
    function bounds(self, pose: Pose?): (vector?, vector?)
    --- Returns the drawable primitives in file order. Cache this list for repeated draws.
    function parts(self): { ModelPart }
    --- Returns the names of the skin joints the model's parts follow, each once: an unnamed one,
    --- which no other model could name, isn't among them.
    function joints(self): { string }
    --- Whether the scene contains a node with this name, including nodes without meshes.
    function has_node(self, name: string): boolean
    --- Where the node named `name` is in the model as modelled, with every node above it
    --- applied, though it places no mesh: its origin, then its `x`, `y` and `z` axes, scaled as
    --- it is. A marker a modeller left, such as where smoke rises or a hand holds a tool. Given
    --- where the model is drawn and how, as `graphics.draw_model` takes them, where that puts
    --- the node. Nothing if the scene has no node of the name.
    function node(
        self,
        name: string,
        position: vector?,
        options: Orientation3d?
    ): (vector?, vector?, vector?, vector?)
    --- Returns the animations in file order.
    function clips(self): { ModelClip }
    --- Returns the first clip with this name, or nil if there is none.
    function clip(self, name: string): ModelClip?
    --- Creates an independent rest pose of the file's nodes, or nil for a model the file of
    --- which has none.
    function new_pose(self): Pose?
end

declare extern type ModelPart with
    --- The file's name for the node placing this part, or nil if unnamed.
    function node(self): string?
    --- The file's name for its material, or nil if unnamed.
    function material(self): string?
    --- The material's base color as a packed 0xRRGGBBAA number.
    function color(self): number
    --- Whether a pose can move this part with its nodes or skin joints.
    function has_binding(self): boolean
    --- Nearest hit on this part's posed joint boxes, in model space. A unit direction gives distance.
    function hit_posed(self, pose: Pose, origin: vector, direction: vector): number?
end

declare extern type ModelClip with
    function name(self): string
    --- Seconds to the last key. A game wraps time by this duration to loop.
    function duration(self): number
end

declare extern type Pose with
    --- Returns this pose to rest.
    function reset(self): ()
    --- Samples at time in seconds, holding the end keys outside the clip. A clip of another
    --- model's file moves the nodes named as its own: it turns them as it turns its own, but
    --- moves and stretches them only as far as it moves and stretches its own from rest.
    function sample(self, clip: ModelClip, time: number): ()
    --- Blends toward another pose by an amount from 0 to 1: all of it, or only the node named
    --- `from` and the nodes in it, such as an arm's action over a walk. Errors if the skeleton
    --- has no node named `from`.
    function mix(self, other: Pose, amount: number, from: string?): ()
    --- Returns a pose of the same skeleton as this one is now, which changes apart from it: what
    --- to cross-fade from when one clip takes over from another.
    function copy(self): Pose
    --- Where the node named `name` stands in the model in this pose: its origin, then its `x`,
    --- `y` and `z` axes, scaled as it is. Given where the model is drawn and how, as
    --- `graphics.draw_model` takes them, where that puts the node, to draw something there with
    --- `axes`. Nothing if the skeleton has no node of the name.
    function placed(
        self,
        name: string,
        position: vector?,
        options: Orientation3d?
    ): (vector?, vector?, vector?, vector?)
    --- Turns the node named `name` by `angle` radians about `axis`, a direction in the model,
    --- counter-clockwise seen from where `axis` points, about the node's origin. The nodes in
    --- it turn with it. Errors if the skeleton has no node of the name.
    function turn(self, name: string, axis: vector, angle: number): ()
    --- Moves the node named `name` by `offset` in the model, and the nodes in it with it.
    --- Errors if the skeleton has no node of the name.
    function shift(self, name: string, offset: vector): ()
end

--- Sprites shown one after another at a steady pace. It doesn't keep time: games keep how long
--- it has played and ask for the frame to draw.
declare extern type Animation with
    --- Returns the sprite showing `time` seconds after the animation started.
    function frame(self, time: number): Sprite
    --- Returns the number of the frame showing at `time`, counting from 1.
    function frame_index(self, time: number): number
    --- Returns how many frames the animation has.
    function frame_count(self): number
    --- Returns the seconds it takes to show every frame once.
    function duration(self): number
    --- Returns a copy that plays once, then holds its last frame.
    function once(self): Animation
    --- Returns whether an animation made with `once` has finished by `time`. One that loops never
    --- finishes.
    function is_finished(self, time: number): boolean
    --- Returns a copy with every frame mirrored left to right.
    function flipped_x(self): Animation
    --- Returns a copy with every frame mirrored top to bottom.
    function flipped_y(self): Animation
end

--- An emitter of particles, from `graphics.new_particles`, which `graphics.draw_particles` draws.
--- It doesn't keep time: games advance it.
declare extern type Particles with
    --- Sends `count` particles out at once from where it is, emitting or not, as many as its
    --- limit leaves room for.
    function emit(self, count: number): ()
    --- Moves its particles on by `dt` seconds, ending those whose lives are over, and sends new
    --- ones out at its rate while emitting, spread along the way it moved since it last advanced.
    function advance(self, dt: number): ()
    --- Returns how many particles are alive.
    function count(self): number
    --- Ends every particle's life at once.
    function clear(self): ()
    --- Returns whether it sends particles out at its rate.
    function is_emitting(self): boolean
    --- Starts or stops sending particles out at its rate. Those it sent live out their lives.
    function set_emitting(self, emitting: boolean): ()
    --- Returns where it sends particles out from.
    function position(self): (number, number)
    --- Moves where it sends particles out from.
    function set_position(self, x: number, y: number): ()
    --- Turns it, in radians, clockwise, which turns the way its particles fly.
    function set_rotation(self, angle: number): ()
    --- Sets the full width and height of the rect new particles start in, centered on the
    --- emitter and turned with it. The default is a point. Each must be finite and nonnegative.
    function set_spawn_size(self, width: number, height: number): ()
    --- Returns its settings, every one of them.
    function settings(self): ParticleSettings
    --- Changes the settings `settings` has, keeping the rest and its particles.
    function set_settings(self, settings: ParticleSettings): ()
    --- Changes what its particles show, or with `nil`, white squares.
    function set_sprite(self, sprite: Sprite?): ()
end

--- An emitter of particles in a 3D view, from `graphics.new_particles` with settings that say
--- how its particles `look` or give `gravity` three numbers, which `graphics.draw_particles` draws
--- in the view begun last. It doesn't keep time: games advance it.
declare extern type Particles3d with
    --- Sends `count` particles out at once from where it is, emitting or not.
    function emit(self, count: number): ()
    --- Moves its particles on by `dt` seconds, and sends new ones out at its rate while emitting.
    function advance(self, dt: number): ()
    --- Returns how many particles are alive.
    function count(self): number
    --- Ends every particle's life at once.
    function clear(self): ()
    --- Returns whether it sends particles out at its rate.
    function is_emitting(self): boolean
    --- Starts or stops sending particles out at its rate.
    function set_emitting(self, emitting: boolean): ()
    --- Returns where it sends particles out from.
    function position(self): vector
    --- Moves where it sends particles out from.
    function set_position(self, position: vector): ()
    --- Turns it, as a node in a view turns, which turns the way its particles fly: along its
    --- `+z`.
    function set_orientation(self, yaw: number, pitch: number?, roll: number?): ()
    --- Sets the full size of the box new particles start in, centered on the emitter and turned
    --- with it. The default is a point. Each dimension must be finite and nonnegative.
    function set_spawn_size(self, size: vector): ()
    --- Returns its settings, every one of them.
    function settings(self): ParticleSettings3d
    --- Changes the settings `settings` has, keeping the rest and its particles.
    function set_settings(self, settings: ParticleSettings3d): ()
    --- Changes what its billboards and streaks show, or with `nil`, white squares.
    function set_sprite(self, sprite: Sprite?): ()
    --- Changes the mesh its particles are when they look like one.
    function set_mesh(self, mesh: Mesh?): ()
end

--- A font to draw text with: the built-in pixel font, `graphics.default_font()`, or one from
--- `graphics.load_font`.
declare extern type Font with
    --- Returns the font drawn `scale` times as large. Whole numbers keep a pixel font crisp; a
    --- TrueType or OpenType font is rasterized at the new size, so it stays sharp at any.
    function scaled(self, scale: number): Font
    --- Returns the width and height of `text`, drawn without wrapping. The width runs to the edge
    --- of the ink, so text centers exactly.
    function measure(self, text: string): (number, number)
    --- Returns the distance from one line of text to the next.
    function line_height(self): number
    --- Returns the lines `font:layout` breaks `text` into to fit `max_width`, as strings, for a
    --- game that draws each line itself. A line leaves out the spaces it was broken at.
    function wrap(self, text: string, max_width: number): { string }
    --- Lays `text` out once, to draw with `graphics.draw_text_layout`. With `max_width`, lines wrap
    --- between words to fit it.
    function layout(self, text: string, max_width: number?): TextLayout
end

--- Text laid out once by `font:layout`, to draw a little at a time.
declare extern type TextLayout with
    --- Returns the width and height the text takes up.
    function size(self): (number, number)
    --- Returns how many glyphs there are to draw. Spaces and line breaks don't count.
    function glyph_count(self): number
    --- Returns how many lines the text takes.
    function line_count(self): number
end

--- A sound effect in memory: decoded from a file by `audio.load`, or made of samples by
--- `audio.make`.
declare extern type Sound with
    --- Returns how long the sound lasts at its normal speed, in seconds.
    function duration(self): number
end

--- A sound effect playing, from `audio.play`, by which it's changed, paused or stopped as it
--- plays. Once it's over, changing it does nothing. Its methods work where `audio`'s do.
declare extern type Voice with
    --- Stops the sound, fading it out over `fade` seconds (by default, at once). It can't start
    --- again.
    function stop(self, fade: number?): ()
    --- Pauses the sound, fading it out over `fade` seconds, until it's resumed.
    function pause(self, fade: number?): ()
    --- Resumes the sound where it paused, fading it in over `fade` seconds.
    function resume(self, fade: number?): ()
    --- Changes the sound's volume over `fade` seconds.
    function set_volume(self, volume: number, fade: number?): ()
    --- Changes the sound's speed, and its pitch with it, over `fade` seconds. Above 0.
    function set_speed(self, speed: number, fade: number?): ()
    --- Moves the sound between the speakers, from -1 (left) to 1 (right), over `fade` seconds.
    function set_pan(self, pan: number, fade: number?): ()
    --- Returns whether the sound hasn't finished or been stopped. A paused one is still playing.
    function is_playing(self): boolean
    --- Returns whether the sound is paused.
    function is_paused(self): boolean
end

--- A song of Wingine's own instruments, from `audio.load_song`: sections, each some bars of
--- patterns its tracks play. Its methods tell what's in it, at any time.
declare extern type Song with
    --- Returns the names of its sections, in order of their names.
    function sections(self): { string }
    --- Returns the names of its tracks, in order.
    function tracks(self): { string }
    --- Returns the name of the section it starts with.
    function start(self): string
    --- Returns its tempo as it starts, in beats a minute.
    function tempo(self): number
    --- Returns its meter: beats a bar, and the note that's a beat, such as 6 and 8.
    function meter(self): (number, number)
    --- Returns how many bars the section named `section` lasts, or nil if there's none.
    function bars(self, section: string): number?
    --- Returns the names of the markers in the section named `section`, in order, or nil if
    --- there's none.
    function markers(self, section: string): { string }?
end

--- A song playing, from `audio.play_song`, by which the game changes it and hears what happens in
--- it. Once it's stopped, or the update after it ends, it's over: changing it does nothing, and it
--- has no events or position. Its methods work where `audio`'s do; `wait_for` only in a task.
declare extern type Performance with
    --- Moves to the section named `section`, `at` the time given (by default, at once). A section
    --- playing starts again.
    function go_to(self, section: string, at: SongTime?): ()
    --- Changes the tempo, in beats a minute, kept from 1 to 999.
    function set_tempo(self, tempo: number, settings: TempoSettings?): ()
    --- Fades the track named `track` to `volume` over `fade` seconds (by default, at once).
    function set_track_volume(self, track: string, volume: number, fade: number?): ()
    --- Has `events` list the notes the track named `track` starts, or with `false`, stop.
    function listen(self, track: string, listen: boolean?): ()
    --- Changes the song's volume over `fade` seconds.
    function set_volume(self, volume: number, fade: number?): ()
    --- Pauses the song, fading it out over `fade` seconds, until it's resumed.
    function pause(self, fade: number?): ()
    --- Resumes the song where it paused, fading it in over `fade` seconds.
    function resume(self, fade: number?): ()
    --- Stops the song, fading it out over `fade` seconds. It's over at once.
    function stop(self, fade: number?): ()
    --- Returns whether the song isn't over. A paused one is still playing.
    function is_playing(self): boolean
    --- Returns whether the song is paused.
    function is_paused(self): boolean
    --- Returns whether the song ended in the last update, which is the last it plays.
    function has_ended(self): boolean
    --- Returns the section playing, the bar of it, from 1, and how far into the bar, from 1 at its
    --- start: 2.5 is halfway through its second beat. Nil once it's over.
    function position(self): (string?, number?, number?)
    --- Returns the tempo now, in beats a minute, or nil once it's over.
    function tempo(self): number?
    --- Returns what happened in the song as the last update played, in order.
    function events(self): { SongEvent }
    --- Returns the song playing.
    function song(self): Song
    --- Calls `listener` with each event named `event` from the next update on, each call a task
    --- of its own: "beat", "bar", "section", "marker", "note:<track>" or "end", or a section or
    --- marker by name, as "section:chorus" or "marker:drop".
    function on(self, event: string, listener: (SongEvent) -> ()): SongListener
    --- Stops a listener `on` started.
    function off(self, listener: SongListener): ()
    --- Waits, in a task, for the next event named `event`, as `on` names them, and returns it; or
    --- nil if the song is over first.
    function wait_for(self, event: string): SongEvent?
end

--- A sound the game works out as it plays, from `audio.play_stream`: it plays the samples pushed
--- to it, and silence whenever it has none. Once it's over, changing it does nothing. Its methods
--- work where `audio`'s do.
declare extern type Stream with
    --- Queues the samples in a buffer, 32-bit floats from -1 to 1, to play after those pushed
    --- before with no gap: all of them, or the first `count` for each channel. They're copied, so
    --- the buffer can be filled again at once.
    function push(self, samples: buffer, count: number?): ()
    --- Returns how many seconds of what was pushed are still to play: 0 once it's over.
    function queued(self): number
    --- Returns how many seconds of what was pushed have played, leaving out any silence for want of
    --- samples.
    function played(self): number
    --- Says nothing more will be pushed, so it's over once it has played what was.
    function finish(self): ()
    --- Changes the stream's volume over `fade` seconds.
    function set_volume(self, volume: number, fade: number?): ()
    --- Pauses the stream, fading it out over `fade` seconds, until it's resumed.
    function pause(self, fade: number?): ()
    --- Resumes the stream where it paused, fading it in over `fade` seconds.
    function resume(self, fade: number?): ()
    --- Stops the stream, fading it out over `fade` seconds, whatever is queued. It's over at once.
    function stop(self, fade: number?): ()
    --- Returns whether the stream isn't over: neither stopped, nor finished and through what was
    --- pushed. A paused one is still playing, and so is one with nothing to play yet.
    function is_playing(self): boolean
    --- Returns whether the stream is paused.
    function is_paused(self): boolean
end

--- Kinds of tile, for building maps with `tilemap.new`.
declare extern type Tileset with
    --- Adds a kind of tile and returns its ID, for `map:set`. IDs count from 0.
    function add(self, tile: Tile): number
end

--- A grid of cells in layers, each holding a tile of its tileset or nothing.
declare extern type Tilemap with
    --- Adds an empty layer on top of the others and returns its number.
    function add_layer(self): number
    --- Returns how many layers the map has.
    function layer_count(self): number
    --- Returns the map's columns and rows.
    function size(self): (number, number)
    --- Returns the ID of the tile in a cell on `layer`, or `nil` if it's empty or outside the map.
    function get(self, layer: number, column: number, row: number): number?
    --- Puts the tile with ID `tile` in a cell on `layer`, or with `nil`, empties it.
    function set(self, layer: number, column: number, row: number, tile: number?): ()
    --- Returns whether a cell is inside the map.
    function contains(self, column: number, row: number): boolean
    --- Returns whether a cell blocks movement: whether it holds a solid tile on any layer, or is
    --- outside the map.
    function is_solid(self, column: number, row: number): boolean
    --- Returns the world area the map covers.
    function bounds(self): Rect
    --- Returns the world position of the top-left corner of a cell, which may be a fraction of the
    --- way between cells.
    function tile_to_world(self, column: number, row: number): (number, number)
    --- Returns the cell containing a world position, which may be outside the map.
    function world_to_tile(self, x: number, y: number): (number, number)
end

--- A character that walks from tile to tile. Call `update` every update, then `step`.
declare extern type GridMover with
    --- Moves the step under way on by `dt` seconds. Call it every update.
    function update(self, dt: number): ()
    --- Turns toward `direction` and starts a step onto the next tile that way, unless `blocked`
    --- returns true for it. Returns whether a step started; while one is under way, does nothing.
    function step(self, direction: Direction, blocked: ((column: number, row: number) -> boolean)?): boolean
    --- Returns the tile the mover stands on, or while stepping, the tile it's stepping onto.
    function tile(self): (number, number)
    --- Returns where the mover is, in tiles: between two during a step.
    function position(self): (number, number)
    --- Returns the direction the mover faces: the way it last stepped, or tried to.
    function facing(self): Direction
    --- Turns the mover to face `direction` without moving.
    function face(self, direction: Direction): ()
    --- Returns whether a step is under way.
    function is_moving(self): boolean
    --- Returns the seconds the mover takes to walk one tile.
    function step_time(self): number
    --- Changes how long walking one tile takes. A step under way keeps the share already walked.
    function set_step_time(self, seconds: number): ()
    --- Moves the mover straight to a tile, ending any step under way.
    function place(self, column: number, row: number): ()
end

--- Tracks of keyframes on nodes' properties, from `scene.clips`, which pose nodes with
--- `node:pose`. It doesn't keep time: games keep how long it has played.
declare extern type Clip with
    --- Returns how many seconds it lasts.
    function duration(self): number
    --- Returns whether it starts over at its end, rather than holding its last pose.
    function is_looping(self): boolean
    --- Returns whether a clip that doesn't loop has reached its end by `time`.
    function is_finished(self, time: number): boolean
end

--- A node of a loaded scene. Every node of a scene shares it, and two of the same node are `==`.
declare extern type SceneNode with
    --- Returns the node's name, unique among its siblings. The root's is `""`.
    function name(self): string
    --- Returns `"node"`, `"sprite"`, `"rect"`, `"text"`, `"area"`, `"stack"`, `"panel"`,
    --- `"particles"`, `"tilemap"`, `"tile_layer"`, `"view3d"`, `"mesh"`, `"model"`,
    --- `"billboard"` or `"light"`.
    function kind(self): string
    --- Returns the names from the root to the node, separated by `/`.
    function path(self): string
    --- Returns the node `path` leads to from this one, such as `"mill/sails"`, or `nil`.
    function find(self, path: string): SceneNode?
    --- Returns this node and every node inside it with the tag `tag`, in the order they draw.
    function tagged(self, tag: string): { SceneNode }
    --- Returns the node it's inside, or `nil` for the root.
    function parent(self): SceneNode?
    --- Returns the nodes directly inside it, in the order they draw.
    function children(self): { SceneNode }
    --- Returns the node's tags.
    function tags(self): { string }
    --- Returns whether the node has the tag `tag`.
    function has_tag(self, tag: string): boolean
    --- Returns a copy of the node's props, the game's data from the scene file.
    function props(self): { [string]: any }
    --- Returns where its origin is within its parent: from the parent's origin, or its anchor.
    function position(self): (number, number)
    --- Moves its origin within its parent.
    function set_position(self, x: number, y: number): ()
    --- Returns the point of its parent's rectangle its position is from, as fractions of the
    --- rectangle's size, or `nil` if it's placed from its parent's origin.
    function anchor(self): (number?, number?)
    --- Places it from the point `x`, `y` of its parent's rectangle, keeping its position, or with
    --- `nil`, from its parent's origin.
    function set_anchor(self, x: number?, y: number?): ()
    --- Returns how far it's turned about its origin, in radians, clockwise. Not for nodes in 3D
    --- views, which turn by `set_orientation`.
    function rotation(self): number
    --- Turns it about its origin, in radians, clockwise.
    function set_rotation(self, angle: number): ()
    --- Returns where the origin of a node in a 3D view is within its parent: `position`'s `x` and
    --- `y`, and its `z`.
    function position_3d(self): vector
    --- Moves the origin of a node in a 3D view within its parent.
    function set_position_3d(self, position: vector): ()
    --- Returns how a node in a 3D view is turned about its origin: its yaw, pitch and roll.
    function orientation(self): (number, number, number)
    --- Turns a node in a 3D view about its origin: by `roll` about `z`, `pitch` about `x` and
    --- `yaw` about `y`, in that order, in radians, counter-clockwise seen from the axis's end.
    function set_orientation(self, yaw: number, pitch: number?, roll: number?): ()
    --- Returns how much a node in a 3D view is stretched along its own axes.
    function scale_3d(self): vector
    --- Stretches a node in a 3D view by a vector, or a number for every axis.
    function set_scale_3d(self, scale: number | vector): ()
    --- Returns where a node in a 3D view is in its view's world.
    function world_position_3d(self): vector
    --- Returns the least and greatest corners of the box in its view's world around what a mesh,
    --- model or billboard shows, or nothing.
    function bounds_3d(self): (vector?, vector?)
    --- Returns a 3D view's camera.
    function camera(self): Camera3d
    --- Changes a 3D view's camera.
    function set_camera(self, camera: Camera3d): ()
    --- Returns a 3D view's lighting, its colors as numbers.
    function lighting(self): Lighting
    --- Changes a 3D view's lighting: its sun and ambient light. Its lights at places are its
    --- light nodes, so `lights` here is an error.
    function set_lighting(self, lighting: Lighting): ()
    --- Returns a 3D view's fog, its color as a number, or nothing if it has none.
    function fog(self): Fog?
    --- Changes a 3D view's fog, whole, or with `nil`, takes it away.
    function set_fog(self, fog: Fog?): ()
    --- Returns a 3D view's sky, its colors as numbers, or nothing if it has none.
    function sky(self): Sky?
    --- Changes a 3D view's sky, whole, or with `nil`, takes it away.
    function set_sky(self, sky: Sky?): ()
    --- Returns a light node's settings, its color as a number, `cone` only for a spot light,
    --- and `bounds` only for one that keeps to a box.
    function light(self): LightSettings
    --- Changes those of a light node's settings that `settings` gives. A light is where its node
    --- is, and a spot light shines along its node's `+z`, so those are the node's to change.
    function set_light(self, settings: LightSettings): ()
    --- Returns the nodes of a 3D view under a point in the scene's coordinates, nearest first.
    function pick(self, x: number, y: number): { SceneNode }
    --- Returns where a point in a 3D view's world shows in the scene, or nothing if it's behind
    --- the camera.
    function project(self, point: vector): (number?, number?)
    --- Returns the ray into a 3D view's world through a point in the scene's coordinates: where it
    --- starts and the way it goes, of length 1, or nothing outside the view.
    function ray(self, x: number, y: number): (vector?, vector?)
    --- Returns how much it's stretched along its own axes. Negative scales mirror it.
    function scale(self): (number, number)
    --- Stretches it by `x` and `y`, or by `x` both ways.
    function set_scale(self, x: number, y: number?): ()
    --- Returns where its origin is in the scene, after every node it's inside has placed it. An
    --- error for a node in a 3D view: see `world_position_3d`.
    function world_position(self): (number, number)
    --- Returns whether it's shown.
    function is_visible(self): boolean
    --- Shows or hides it and everything inside it.
    function set_visible(self, visible: boolean): ()
    --- Returns the width and height it covers, before any scaling, or a billboard's.
    function size(self): (number, number)
    --- Changes the size of a sprite, a rect, an area, a stack, a panel, a 3D view, a billboard, or
    --- the rectangle particles start in. A stack or a panel then has a size of its own both ways,
    --- rather than fitting what it holds.
    function set_size(self, width: number, height: number): ()
    --- Returns the smallest rectangle in the scene's coordinates around what it covers, or `nil`
    --- for a plain node.
    function bounds(self): Rect?
    --- Returns whether a point in the scene's coordinates is inside what it covers.
    function contains(self, x: number, y: number): boolean
    --- Changes the sprite a sprite node shows, which keeps its size, or a particles node's
    --- particles show.
    function set_sprite(self, sprite: Sprite): ()
    --- Shows another cell of the sheet of a sprite, a billboard, a mesh or particles, counting from
    --- 0 at the top-left.
    function set_cell(self, column: number, row: number): ()
    --- Changes the color the colors of a sprite, mesh, model or billboard are multiplied by.
    function set_tint(self, tint: Color): ()
    --- Returns how much of its own colors a mesh, model or billboard shows whatever lights it, as
    --- a number.
    function glow(self): number
    --- Changes how much of its own colors a mesh, model or billboard shows whatever lights it:
    --- black for none, white for as full light would show them.
    function set_glow(self, glow: Color): ()
    --- Returns whether a mesh or model shades what's behind it from lights with `shadows`.
    function casts_shadow(self): boolean
    --- Changes whether a mesh or model shades what's behind it from lights with `shadows`.
    function set_casts_shadow(self, casts: boolean): ()
    --- Returns how many world units apart a mesh's sprite repeats across each face, its file's
    --- `tile`, or `nil` for once across each face.
    function tiling(self): number?
    --- Changes how many world units apart a mesh's sprite repeats across each face, whatever its
    --- size and scale, or with 0 or `nil`, shows it once across each face.
    function set_tiling(self, tile: number?): ()
    --- Changes the color of a rect or text node, or the fill of a panel that isn't showing a
    --- sprite.
    function set_color(self, color: Color): ()
    --- Returns how a sprite, rect, text, tile layer or particles node mixes with what's under it.
    function blend(self): Blend
    --- Changes how a sprite, rect, text, tile layer or particles node mixes with what's under it.
    function set_blend(self, blend: Blend): ()
    --- Sends `count` of a particles node's particles out at once from where it is, emitting or
    --- not.
    function emit(self, count: number): ()
    --- Returns whether a particles node sends particles out at its rate.
    function is_emitting(self): boolean
    --- Starts or stops a particles node sending particles out at its rate.
    function set_emitting(self, emitting: boolean): ()
    --- Returns a particles node's settings, every one of them: a 3D view's, for one in a view.
    function particle_settings(self): ParticleSettings | ParticleSettings3d
    --- Changes the settings of a particles node that `settings` has, keeping the rest.
    function set_particle_settings(self, settings: ParticleSettings | ParticleSettings3d): ()
    --- Moves the particles of this node and every particles node inside it on by `dt` seconds,
    --- sending new ones out from where each node is now. Scenes keep no time, so games call it.
    function advance_particles(self, dt: number): ()
    --- Returns how many particles this node and every particles node inside it have alive.
    function particle_count(self): number
    --- Ends the lives of the particles of this node and every particles node inside it.
    function clear_particles(self): ()
    --- Returns a text node's text.
    function text(self): string
    --- Changes a text node's text.
    function set_text(self, text: string): ()
    --- Poses it and the nodes inside it as `clip` has them `time` seconds after it started.
    --- `weight`, from 0 to 1, is how much the clip counts.
    function pose(self, clip: Clip, time: number, weight: number?): ()
    --- Adds a copy of `source` and everything inside it as the last child, named `name` or as
    --- `source` is, and returns the copy.
    function add(self, source: SceneNode, name: string?): SceneNode
    --- Takes the node and everything inside it out of its scene.
    function remove(self): ()
    --- Returns whether the node has been removed.
    function is_removed(self): boolean
    --- Returns whether a cell of the tilemap blocks movement.
    function is_solid(self, column: number, row: number): boolean
    --- Returns the position in the scene of the top-left corner of a cell of the tilemap.
    function tile_to_world(self, column: number, row: number): (number, number)
    --- Returns the cell of the tilemap containing a position in the scene.
    function world_to_tile(self, x: number, y: number): (number, number)
    --- Returns how many columns and rows the tilemap has.
    function grid_size(self): (number, number)
    --- Returns the width and height of the tilemap's tiles.
    function tile_size(self): (number, number)
    --- Returns the props of the tile named `name` in the tilemap's tileset.
    function tile_props(self, name: string): { [string]: any }
    --- Returns the name of the tile in a cell of this tile layer, or `nil` if it's empty.
    function tile(self, column: number, row: number): string?
    --- Puts the tile named `name` in a cell of this tile layer, or with `nil`, empties it.
    function set_tile(self, column: number, row: number, name: string?): ()
end

--- Colliders covering nodes of one scene as they're drawn, or tile maps' solid tiles, and bodies,
--- which follow the nodes as they move and go when they do, nodes moved and characters walked
--- among them, from `physics.world()`. Dynamic bodies move their nodes as the world steps.
declare extern type PhysicsWorld with
    --- Makes `node` solid where it's drawn, turned and stretched as it is, or with `edges`, only
    --- along its edges, or gives it a body. A tile map is solid where its solid tiles are. Adding
    --- a node again changes how solid it is.
    function add(self, node: SceneNode, options: ColliderOptions?): ()
    --- Makes `node` solid nowhere, if it was.
    function remove(self, node: SceneNode): ()
    --- Moves the world on by `dt` seconds: dynamic bodies fall, roll and come to rest, moving and
    --- turning their nodes, and kinematic bodies go where their nodes are.
    function step(self, dt: number): ()
    --- Walks the character `node` by up to `dx`, `dy`, along the ground, up steps and slopes, and
    --- along with what it stands on, and returns how far it moved and whether it's on the ground.
    function walk(self, node: SceneNode, dx: number, dy: number): (number, number, boolean)
    --- How fast `node`'s body is moving, in units a second.
    function velocity(self, node: SceneNode): (number, number)
    --- Sets how fast `node`'s dynamic body is moving.
    function set_velocity(self, node: SceneNode, vx: number, vy: number): ()
    --- Pushes `node`'s dynamic body through its middle, changing its velocity by the impulse over
    --- its mass.
    function push(self, node: SceneNode, x: number, y: number): ()
    --- Whether `node`'s body is at rest.
    function is_resting(self, node: SceneNode): boolean
    --- Moves `node` by up to `dx`, `dy` in the scene, as `box` around its position does, stopping
    --- at what's solid and sliding along it, and returns how far it moved.
    function move(self, node: SceneNode, dx: number, dy: number, box: Rect): (number, number)
    --- Returns where a ray from `x`, `y` going `dx`, `dy` first hits a collider, or nil. Sensors
    --- are never hit.
    function ray(self, x: number, y: number, dx: number, dy: number, options: RayOptions?): RayHit?
    --- Returns the nodes whose colliders touch a circle, in the order they were added.
    function overlap_circle(self, x: number, y: number, radius: number, options: OverlapOptions?): { SceneNode }
    --- Returns the nodes whose colliders touch a box in the scene, in the order they were added.
    function overlap_box(self, box: Rect, options: OverlapOptions?): { SceneNode }
    --- Returns the nodes whose colliders are in the sensor `sensor`'s, even partly, in the order
    --- they were added.
    function inside(self, sensor: SceneNode): { SceneNode }
end

--- Bodies of nodes of one 3D view, shaped like what they show, from `physics.world_3d()`: fixed
--- and kinematic bodies follow their nodes, dynamic bodies move their nodes as the world steps,
--- and characters walk their nodes among them. Bodies go when their nodes do.
declare extern type PhysicsWorld3d with
    --- Gives `node` a body, or a new one if it has one. Nodes around a body that moves may move
    --- it, but not turn or stretch it.
    function add(self, node: SceneNode, options: BodyOptions?): ()
    --- Takes away `node`'s body, if it has one.
    function remove(self, node: SceneNode): ()
    --- Moves the world on by `dt` seconds: dynamic bodies fall, tumble and come to rest, moving
    --- their nodes, and kinematic bodies move to their nodes.
    function step(self, dt: number): ()
    --- Walks the character `node` by up to `motion`: across the ground, up stairs and slopes it
    --- can walk up, along walls, pushing dynamic bodies; or off the ground, or rising, as `motion`
    --- says. Returns how far it moved, and whether it's on the ground.
    function walk(self, node: SceneNode, motion: vector): (vector, boolean)
    --- Returns how fast `node`'s body is moving, in units a second.
    function velocity(self, node: SceneNode): vector
    --- Sets how fast `node`'s dynamic body is moving.
    function set_velocity(self, node: SceneNode, velocity: vector): ()
    --- Pushes `node`'s dynamic body through its middle, changing its velocity by `impulse` over
    --- its mass.
    function push(self, node: SceneNode, impulse: vector): ()
    --- Returns whether `node`'s body is at rest: always for a fixed body, and for a dynamic one
    --- once it has stopped.
    function is_resting(self, node: SceneNode): boolean
    --- Returns where a ray from `origin` going `direction` first hits a body, by its shape, or
    --- nil. Sensors are never hit.
    function ray(self, origin: vector, direction: vector, options: RayOptions?): RayHit3d?
    --- Returns the nodes whose bodies touch a ball, in the order they were added.
    function overlap_ball(self, center: vector, radius: number, options: OverlapOptions?): { SceneNode }
    --- Returns the nodes whose bodies touch a box along the world's axes, between two corners, in
    --- the order they were added.
    function overlap_box(self, min: vector, max: vector, options: OverlapOptions?): { SceneNode }
    --- Returns the nodes whose bodies are in the sensor `sensor`'s, even partly, in the order they
    --- were added.
    function inside(self, sensor: SceneNode): { SceneNode }
end

--- A selection among rectangles a game draws itself, from `ui.new_menu`, chosen as a menu over a
--- scene's nodes is, by the same actions and the mouse. Its items are whatever each update says
--- they are, numbered from 1 in order.
declare extern type RectMenu with
    --- Takes the player's input for this update, among `items` as they are now, and returns what
    --- they did, if anything, and to which item, as `Menu`'s does. With `clip`, the mouse selects
    --- and picks only inside it: the part of a list that shows, whose items scrolled out of it
    --- are past its edges, where the keys still find them.
    function update(self, items: { MenuItem }, clip: Rect?): (MenuEvent?, number?)
    --- Returns the selected item's number, as of the last update, or nil if none is.
    function selected(self): number?
    --- Selects item `item`, or nothing. The next update moves it on to one that can be picked.
    function select(self, item: number?): ()
end

--- A selection among a node's items, its children or the nodes inside it with a tag, those shown,
--- from `ui.menu`. Items are numbered from 1 in order, and found again each call, so they may come
--- and go; the selection stays on its item while it's there, and on one that can be picked.
declare extern type Menu with
    --- Takes the player's input, in `update`, and returns what they did, if anything, and to
    --- which item: `"moved"` the selection to it, by an action or the mouse moving onto it,
    --- `"picked"` it, by the confirm action or a click, or `"cancelled"` the menu.
    function update(self): (MenuEvent?, number?)
    --- Returns the selected item's number, or nil without an item that can be picked.
    function selected(self): number?
    --- Selects item `item`, or if it can't be picked, the next that can.
    function select(self, item: number): ()
    --- Returns the items, in order.
    function items(self): { SceneNode }
    --- Sets whether item `item` can be selected and picked. Every item can, until this says not.
    function set_enabled(self, item: number, enabled: boolean): ()
    --- Returns whether item `item` can be selected and picked.
    function is_enabled(self, item: number): boolean
end

--- Where an interface is laid out, with egui, in the game's `gui(ui)`: the whole window, or the
--- inside of a container. Widgets that change a value take it and return the new one. It works
--- only until the function it was passed to returns, and inside a container, use the `Ui` the
--- container passes to its function.
declare extern type Ui with
    --- The current zoom relative to the display's logical pixels, which players change with Ctrl and
    --- plus, minus or 0. A new factor takes effect next pass.
    function scale(self, factor: number?): number
    --- Applies the palette to this interface and to subsequent panels, menus and windows.
    function set_theme(self, palette: GuiTheme): ()
    --- Sets the interface's text in fonts from the game's folder, and at sizes, or in egui's own
    --- for those left out, from this pass, or the next once text has been laid out in this one.
    function set_fonts(self, fonts: GuiFonts): ()
    --- A window over the game, named by its title or with options, which `contents` fills.
    function window(self, window: string | WindowOptions, contents: (Ui) -> ()): ()
    --- A panel along an edge of the window, by its side or with options, which `contents` fills.
    function panel(self, panel: PanelSide | PanelOptions, contents: (Ui) -> ()): ()
    --- A box over the game, framed as a panel is, at the place and size `area` gives, which
    --- `contents` fills. Unlike a panel's, the space beside it along its edge is the game's.
    function area(self, area: AreaOptions, contents: (Ui) -> ()): ()
    --- Lays out what `contents` adds from left to right.
    function horizontal(self, contents: (Ui) -> ()): ()
    --- Lays out what `contents` adds from top to bottom, as inside `horizontal`.
    function vertical(self, contents: (Ui) -> ()): ()
    --- Frames what `contents` adds.
    function group(self, contents: (Ui) -> ()): ()
    --- A header that opens and closes what `contents` adds, which runs only while it's open.
    function collapsing(self, title: string, contents: (Ui) -> ()): ()
    --- Scrolls what `contents` adds up and down when it doesn't fit: `ui:scroll(contents)`, or
    --- with options first, `ui:scroll(options, contents)`.
    function scroll(self, options: ScrollOptions | ((Ui) -> ()), contents: ((Ui) -> ())?): ()
    --- A box in the middle of the window, over everything, which `contents` fills, and which
    --- must be answered: nothing behind it can be used while it's laid out. `name` tells it
    --- apart from other modals. Returns whether the player asked to be rid of it, with Escape or
    --- a click outside it.
    function modal(self, name: string, contents: (Ui) -> ()): boolean
    --- Lines what `contents` adds up in columns, a row at a time: `ui:end_row()` ends each.
    --- Told how many `columns` it has, its last has the rest of each row.
    function grid(self, grid: string | GridOptions, contents: (Ui) -> ()): ()
    --- Ends a row of a grid.
    function end_row(self): ()
    --- Greys out what `contents` adds, which can't be used, unless `enabled`.
    function enabled(self, enabled: boolean, contents: (Ui) -> ()): ()
    --- Shows `text`, if given, beside the pointer while it's over what `contents` adds.
    function hover(self, text: string?, contents: (Ui) -> ()): ()
    --- Text, in `color` if given.
    function label(self, text: string, color: Color?): ()
    --- Large text, in the heading's font.
    function heading(self, text: string): ()
    --- Text in a monospace font.
    function monospace(self, text: string): ()
    --- Small text.
    function small(self, text: string): ()
    --- Returns whether the button was clicked, whether it was clicked with the secondary button,
    --- and if either, the modifiers held as it was. It's as big as its text, or with options, at
    --- least as big as they say.
    function button(self, text: string, options: ButtonOptions?): (boolean, boolean, Modifiers?)
    --- Returns whether the box is checked, after any click.
    function checkbox(self, text: string, checked: boolean): boolean
    --- One of a set of buttons choosing between values: returns `value` if it was clicked, and
    --- `current` otherwise. It shows as chosen when `current` is `value`.
    radio: <T>(self: Ui, current: T, value: T, text: string) -> T
    --- A drop-down list of `choices`, shown with `tostring`: returns the one chosen, or `current`.
    combo: <T>(self: Ui, text: string, current: T, choices: { T }) -> T
    --- Returns `value` after any dragging between `min` and `max`, by `step` if given.
    function slider(self, text: string, value: number, min: number, max: number, step: number?): number
    --- A number field, changed by dragging or typing: returns `value` after any change, by
    --- `speed` for each point dragged (1 by default), kept between `min` and `max` if given.
    function drag(self, text: string, value: number, speed: number?, min: number?, max: number?): number
    --- A text field, showing its hint while empty, given as the hint or with options: returns
    --- its text after any typing, and whether Enter was pressed in it.
    function text_input(self, text: string, field: (string | TextInputOptions)?): (string, boolean)
    --- A field of many lines of text, as wide as there's room for: returns its text after any
    --- typing, whether that changed it, and where its cursor is, once it has had one.
    function text_edit(self, text: string, options: TextEditOptions?): (string, boolean, TextCursor?)
    --- A bar filled `fraction` of the way, from 0 to 1, with its text on it, or with options:
    --- text on it, text shown while the pointer is over it, what tests find it by, and its width.
    function progress(self, fraction: number, bar: (string | ProgressOptions)?): ()
    --- Shows `sprite`, its colors multiplied by `tint`, at `width` by `height` points, or its own
    --- size.
    function sprite(self, sprite: Sprite, tint: Color?, width: number?, height: number?): ()
    --- A button showing `sprite` as `ui:sprite` does, in a frame, named `text`, which shows when
    --- it's hovered: returns what `ui:button` does.
    function sprite_button(self, sprite: Sprite, text: string, options: SpriteButtonOptions?): (boolean, boolean, Modifiers?)
    --- A canvas to paint on, named by its label or with options, as big as given or as all the
    --- room its container has left: calls `paint` with what to paint it with and what the
    --- pointer did to it this frame.
    function canvas(self, canvas: string | CanvasOptions, paint: (Paint, CanvasInput) -> ()): ()
    --- A line between what comes before and after.
    function separator(self): ()
    --- Empty space, `amount` points of it, or the usual space between widgets.
    function space(self, amount: number?): ()
    --- Returns the room left in this `Ui`, across and down, in points: in a row, the rest of the
    --- row.
    function available_size(self): (number, number)
    --- Returns where a point in points is on the game's canvas, in canvas pixels, as the window
    --- shows the canvas: through a fixed resolution's scale and bars, and the interface's zoom.
    function to_canvas(self, x: number, y: number): (number, number)
    --- Returns where a point on the game's canvas, in canvas pixels, is in points, as for placing
    --- an area beside what the game draws.
    function to_points(self, x: number, y: number): (number, number)
end

--- What a `ui:canvas` is painted with, in the function it's passed to, which it works only
--- until that returns. Positions are in points from the canvas's top-left corner, and nothing
--- shows outside the canvas. Later things are painted over earlier ones.
declare extern type Paint with
    --- Returns the canvas's width and height in points.
    function size(self): (number, number)
    --- Returns where the canvas is on the game's canvas, in canvas pixels, where `draw` draws and
    --- the mouse is: to draw behind it, as a 3D view whose rect it is.
    function bounds(self): Rect
    --- Draws with wingine.graphics on a separate canvas of this many pixels, then fills the
    --- paint area with it using nearest-neighbor sampling.
    function scene(self, width: number, height: number, draw: () -> ()): ()
    --- A line from `x1`, `y1` to `x2`, `y2`, `thickness` wide (by default, 1).
    function line(self, x1: number, y1: number, x2: number, y2: number, color: Color, thickness: number?): ()
    --- Lines through `points`, `{ x1, y1, x2, y2, ... }`: two points or more.
    function path(self, points: { number }, color: Color, thickness: number?): ()
    --- Fills the convex polygon whose corners are `points`, `{ x1, y1, x2, y2, ... }`: three or
    --- more.
    function fill_polygon(self, points: { number }, color: Color): ()
    --- Fills a rectangle with its top-left corner at `x`, `y`, its corners rounded `rounding` points.
    function fill_rect(self, x: number, y: number, width: number, height: number, color: Color, rounding: number?): ()
    --- The outline of the rectangle `fill_rect` fills, `thickness` wide (by default, 1) inside its
    --- edges.
    function outline_rect(self, x: number, y: number, width: number, height: number, color: Color, thickness: number?, rounding: number?): ()
    --- Fills a circle of `radius` about `x`, `y`.
    function fill_circle(self, x: number, y: number, radius: number, color: Color): ()
    --- The outline of the circle `fill_circle` fills, `thickness` wide (by default, 1) inside its
    --- edge.
    function outline_circle(self, x: number, y: number, radius: number, color: Color, thickness: number?): ()
    --- Text on one line, with its top at `y` and its left edge at `x`, or as `options` align it:
    --- returns its width and height.
    function text(self, text: string, x: number, y: number, color: Color, options: PaintTextOptions?): (number, number)
    --- Returns the width and height `text` would take, painted with `options`.
    function measure(self, text: string, options: PaintTextOptions?): (number, number)
end

--- Drawing, the camera, blend modes, sprites, animations, particles, text and 3D views. Drawing
--- works in `draw` and in a `paint:scene` callback.
export type GraphicsApi = {
    --- Fills the canvas with `color`, discarding anything drawn so far this frame.
    clear: (color: Color) -> (),
    --- Fills a rectangle with its top-left corner at `x`, `y`.
    fill_rect: (x: number, y: number, width: number, height: number, color: Color) -> (),
    --- Draws a rectangle's outline, `thickness` wide (1 by default) inside its edges.
    outline_rect: (x: number, y: number, width: number, height: number, color: Color, thickness: number?) -> (),
    --- Draws a line from `x1`, `y1` to `x2`, `y2`, `thickness` wide (1 by default).
    draw_line: (x1: number, y1: number, x2: number, y2: number, color: Color, thickness: number?) -> (),
    --- Fills a circle of `radius` about `x`, `y`.
    fill_circle: (x: number, y: number, radius: number, color: Color) -> (),
    --- Draws a circle's outline, `thickness` wide (1 by default) inside its edge.
    outline_circle: (x: number, y: number, radius: number, color: Color, thickness: number?) -> (),
    --- Draws `sprite` with its top-left corner at `x`, `y`, stretched to `width` by `height`, with
    --- its colors multiplied by `tint`.
    draw_sprite: (sprite: Sprite, x: number, y: number, tint: Color?, width: number?, height: number?) -> (),
    --- Draws `sprite` as `draw_sprite` does, turned by `angle` radians clockwise about the center
    --- of where it's drawn.
    draw_sprite_rotated: (sprite: Sprite, x: number, y: number, angle: number, tint: Color?, width: number?, height: number?) -> (),
    --- Draws `sprite` sliced to fill `width` by `height`, as a frame is drawn at any size: the
    --- `slice` texels along its edges (one number for all four, or `{ left, top, right, bottom }`)
    --- keep their size, so its corners stay as they are and the rest stretches.
    draw_sprite_sliced: (sprite: Sprite, x: number, y: number, width: number, height: number, slice: number | { number }, tint: Color?) -> (),
    --- Draws `text` with its top-left corner at `x`, `y`. `"\n"` starts a new line.
    draw_text: (font: Font, text: string, x: number, y: number, color: Color) -> (),
    --- Draws text laid out with `font:layout`, or only its first `glyphs` glyphs.
    draw_text_layout: (layout: TextLayout, x: number, y: number, color: Color, glyphs: number?) -> (),
    --- Draws every layer of `map` in order, or only `layer`, at the world's origin.
    draw_tilemap: (map: Tilemap, layer: number?) -> (),
    --- Draws `node` and every node inside it, laid out on the canvas.
    draw_scene: (node: SceneNode) -> (),
    --- Centers the view on world position `x`, `y` for what's drawn after, kept inside `bounds`,
    --- at `zoom` canvas pixels a world unit (1 by default), or with `nil`, goes back to canvas
    --- pixels.
    set_camera: ((x: number, y: number, bounds: Rect?, zoom: number?) -> ()) & ((nothing: nil) -> ()),
    --- Blends what's drawn after with what's under it as `blend` says, until the frame ends.
    set_blend: (blend: Blend) -> (),
    --- Returns an emitter of particles with `settings`, each showing `sprite` or a white square;
    --- or with settings that say how its particles `look` or give `gravity` three numbers, one
    --- for a 3D view, whose particles show a sprite, or are a mesh. It works anywhere.
    new_particles: ((settings: ParticleSettings?, sprite: Sprite?) -> Particles) & ((settings: ParticleSettings3d, shown: (Sprite | Mesh)?) -> Particles3d),
    --- Draws the particles of `particles`, in its blend mode: a 3D emitter's in the 3D view begun
    --- last, and a 2D one's anywhere else.
    draw_particles: (particles: Particles | Particles3d) -> (),
    --- Returns the canvas's width and height in canvas pixels.
    size: () -> (number, number),
    --- Returns `color` as a number `0xRRGGBBAA`, the fastest way to pass it, with its alpha
    --- multiplied by `opacity` if given, as for fading it.
    color: (color: Color, opacity: number?) -> number,
    --- Returns how long the frame before took, and how much it drew.
    frame_stats: () -> FrameStats,
    --- Times the calls scripts make into native libraries, for `frame_stats`' `libraries`, from
    --- the next frame on, or stops. Timing a call costs about a tenth of the call, so calls aren't
    --- timed until a game asks.
    time_library_calls: (on: boolean) -> (),
    --- Loads the PNG image at `path`, divided into sprites `tile_width` by `tile_height` texels,
    --- sampled as `settings` say: by default, nearest-neighbor.
    load_sprite_sheet: (path: string, tile_width: number, tile_height: number, settings: SheetSettings?) -> SpriteSheet,
    --- Returns a texture of `width` by `height` pixels: `pixels` is a buffer of sRGB RGBA bytes,
    --- four to a pixel, row by row from the top, or `nil` for clear ones. `texture:write` writes
    --- them again, so what's worked out again and again, such as a minimap, is made once.
    new_texture: (width: number, height: number, pixels: buffer?) -> Texture,
    --- Returns an animation that shows each of `frames` for `frame_time` seconds, then starts over.
    new_animation: (frames: { Sprite }, frame_time: number) -> Animation,
    --- Returns the built-in pixel font.
    default_font: () -> Font,
    --- Loads a font. Without `settings`, `path` is a font file (`*.font.luau`): a bitmap font,
    --- its glyphs drawn in a PNG, or a TrueType or OpenType font at a size. With them, it's a
    --- `.ttf` or `.otf` file, drawn as they say.
    load_font: (path: string, settings: FontSettings?) -> Font,
    --- Begins a 3D view, over what was drawn before. Meshes and billboards drawn after go in it,
    --- until anything else is drawn, which goes over it.
    begin_3d: (view: View3d) -> (),
    --- Draws `mesh` in the 3D view begun last, its origin at `position`.
    draw_mesh: (mesh: Mesh, position: vector, options: MeshOptions?) -> (),
    --- Draws `model`'s parts in the 3D view begun last, its origin at `position`, placed by
    --- `options` as a mesh is. Its parts show their own sprites, so `options.sprite` is an error.
    draw_model: (model: Model, position: vector, options: ModelOptions?) -> (),
    --- Draws one part in model coordinates, preserving its textures, sides and emission.
    draw_model_part: (part: ModelPart, position: vector, options: ModelPartOptions?) -> (),
    --- Draws `sprite` standing upright in the 3D view begun last, facing the camera, with the
    --- middle of its bottom edge at `position`: `height` world units tall (1 by default), and
    --- `width` wide (by default, as its shape makes it). A negative `width` mirrors it. It shows
    --- `glow` of its own colors whatever lights it, by default black: none. One wholly out of
    --- sight is left out, as a mesh is.
    draw_billboard: (sprite: Sprite, position: vector, tint: Color?, width: number?, height: number?, glow: Color?) -> (),
    --- Draws `text` in `font` standing upright in the 3D view begun last as a sign, facing the
    --- camera as a billboard does, with the middle of its bottom edge at `position`, or an end
    --- as `options.align` says. Each glyph is a billboard, hiding what's behind it.
    draw_text_3d: (font: Font, text: string, position: vector, options: Text3dOptions?) -> (),
    --- Returns where `point` shows on the canvas through `view`, or nothing if it's nearer than
    --- the camera's near plane, such as behind it, or beyond its far plane.
    project: (view: View3d, point: vector) -> (number?, number?),
    --- Returns the ray into `view` through `x`, `y` on the canvas: where it starts, on the near
    --- plane, and the way it goes, of length 1.
    ray: (view: View3d, x: number, y: number) -> (vector, vector),
    --- Returns how far along the ray from `origin` going `direction` it enters the box between
    --- corners `min` and `max`, in lengths of `direction`: 0 if it starts inside, or nothing if
    --- it misses.
    hit_box: (origin: vector, direction: vector, min: vector, max: vector) -> number?,
    --- Loads the model file at `path`, glTF 2.0 as `.glb` or `.gltf`. Each file is read once,
    --- and models whose files store the same texture share it.
    load_model: (path: string) -> Model,
    --- Forgets every image, font, model and scene file the game has loaded, which the engine
    --- otherwise keeps as long as the game runs: each is freed once nothing the game holds uses
    --- it. What's still held works as it did, and a file loaded again is read again.
    unload: () -> (),
    --- Returns a mesh of `data`'s triangles.
    new_mesh: (data: MeshData) -> Mesh,
    --- Returns a cube `size` along each side, centered on its origin, showing the whole sprite on
    --- each side.
    new_cube: (size: number) -> Mesh,
    --- Returns a box `width`, `height` and `depth` along `x`, `y` and `z`, as `new_cube` does.
    new_cuboid: (width: number, height: number, depth: number) -> Mesh,
    --- Returns a flat rectangle facing up, `width` along `x` and `depth` along `z`, centered on
    --- its origin, showing the sprite with its top toward `-z`.
    new_plane: (width: number, depth: number) -> Mesh,
    --- Returns a sphere of `radius`, `segments` slices around (16 by default) and `rings` from top
    --- to bottom (8 by default), each from 2 or 3 to 512. Sizes and radii must be above 0.
    new_sphere: (radius: number, segments: number?, rings: number?) -> Mesh,
}

--- A key pressed, for a keyboard shortcut, from `input.key_presses`: named for what it types on
--- the player's layout, or else for where it is, as `input.key_name` gives names, with the
--- modifiers held as it was pressed.
export type KeyPress = { key: string, ctrl: boolean, alt: boolean, shift: boolean }

--- The keyboard, mouse and gamepads, and actions bound to keys and buttons. Works while the game
--- loads and in `update`.
export type InputApi = {
    --- Binds `action` to keys, mouse buttons and gamepad buttons, replacing what it was bound to
    --- before. With `gamepad`, only that gamepad's buttons count; without, any gamepad's do.
    bind: (action: string, controls: { Control }, gamepad: number?) -> (),
    --- Returns what `action` is bound to, in the order it was bound, empty if it isn't, and the
    --- gamepad whose buttons count, if one was given.
    bindings: (action: string) -> ({ Control }, number?),
    --- Returns the keys, mouse buttons and gamepad buttons pressed for this update, in the order
    --- they were pressed, named as `bind` takes them: what a screen choosing controls binds.
    --- Gamepad buttons are any gamepad's.
    pressed_controls: () -> { Control },
    --- Returns the keys pressed for this update, in the order they were pressed, for keyboard
    --- shortcuts: each named for what it types on the player's layout, or else for where it is,
    --- with the modifiers held as it was pressed. Skips repeats, keys the interface takes, and
    --- what was pressed before the window lost focus.
    key_presses: () -> { KeyPress },
    --- Returns the name a press of the key named `name` has, from another of its names, such as
    --- `"Digit1"` for `"1"`, or a character it types, such as `"-"` for `"Minus"`: nil for a key
    --- no press is named for. Works anywhere, with no game running.
    key_name: (name: string) -> string?,
    --- Returns whether anything bound to `action` is down.
    held: (action: string) -> boolean,
    --- Returns whether anything bound to `action` was pressed for this update.
    pressed: (action: string) -> boolean,
    --- Returns whether anything bound to `action` was released for this update.
    released: (action: string) -> boolean,
    --- Returns whether a key bound to `action` repeated for this update, as `key_repeated` says.
    repeated: (action: string) -> boolean,
    --- Returns how far `action` is pushed, from 0 to 1: 1 while a key or mouse button bound to it
    --- is down, and otherwise as far as the furthest of its gamepad buttons, such as a trigger or
    --- a stick's direction.
    strength: (action: string) -> number,
    --- Returns how far `positive` is pushed less how far `negative` is, from -1 to 1.
    axis: (negative: string, positive: string) -> number,
    --- Returns whether `key` is down.
    key_held: (key: Key) -> boolean,
    --- Returns whether `key` was pressed for this update.
    key_pressed: (key: Key) -> boolean,
    --- Returns whether `key` was released for this update.
    key_released: (key: Key) -> boolean,
    --- Returns whether the system repeated `key`, held down, for this update, as it does after a
    --- delay and then at a steady rate. The press that started it isn't a repeat.
    key_repeated: (key: Key) -> boolean,
    --- Returns what was typed for this update, as the player's keyboard layout made it, without
    --- control characters or shortcuts' letters.
    text: () -> string,
    --- Returns what the input method is composing, or `""`.
    composition: () -> string,
    --- Takes the system's input method while `area`, around where text goes, is given, or with
    --- `nil`, lets it go. While it composes, keys reach it rather than the game.
    set_input_method: (area: Rect?) -> (),
    --- Returns the cursor's position in canvas pixels, or `nil, nil` outside the window, and
    --- while the mouse is captured.
    mouse_position: () -> (number?, number?),
    --- Captures the mouse, or with `false`, releases it. Captured, its cursor is hidden and held
    --- in the window, `mouse_motion` tells how far it moves, and its buttons and wheel are the
    --- game's, not the interface's. The window captures it once the frame has drawn, and releases
    --- it when it loses focus.
    set_mouse_captured: (captured: boolean) -> (),
    --- Returns whether the mouse is captured: as the game last set it, unless the window couldn't
    --- capture it or has lost focus since.
    mouse_captured: () -> boolean,
    --- Returns how far the mouse moved for this update while it's captured: `x` positive moved
    --- right, and `y` positive moved toward the player. It's in the mouse's own units, not canvas
    --- pixels, and `0, 0` while the mouse isn't captured.
    mouse_motion: () -> (number, number),
    --- Returns whether `button` is down.
    mouse_held: (button: MouseButton) -> boolean,
    --- Returns whether `button` was pressed for this update.
    mouse_pressed: (button: MouseButton) -> boolean,
    --- Returns whether `button` was released for this update.
    mouse_released: (button: MouseButton) -> boolean,
    --- Whether the window lost focus since the last update, even if focus has already returned.
    focus_lost: () -> boolean,
    --- Whether the last GUI layout covers a canvas point, including an active GUI drag.
    gui_covers: (x: number, y: number) -> boolean,
    --- Returns how far the mouse wheel turned for this update, in notches: `y` positive turned
    --- away from the player, as to scroll up, and `x` positive tilted right. A touchpad scrolls by
    --- fractions of a notch.
    wheel: () -> (number, number),
    --- Returns the numbers of the gamepads connected, in order. They count from 1, in the order
    --- gamepads first connect.
    gamepads: () -> { number },
    --- Returns the name of gamepad `gamepad`, or `nil` if it's never been connected.
    gamepad_name: (gamepad: number) -> string?,
    --- Returns whether `button` is down on `gamepad`, or without it, on any gamepad.
    button_held: (button: GamepadButton, gamepad: number?) -> boolean,
    --- Returns whether `button` was pressed for this update on `gamepad`, or on any gamepad.
    button_pressed: (button: GamepadButton, gamepad: number?) -> boolean,
    --- Returns whether `button` was released for this update on `gamepad`, or on any gamepad.
    button_released: (button: GamepadButton, gamepad: number?) -> boolean,
    --- Returns how far `button` is pushed on `gamepad`, or the furthest on any, from 0 to 1.
    button_strength: (button: GamepadButton, gamepad: number?) -> number,
}

--- Sound effects and music, from WAV or OGG Vorbis files, songs of Wingine's own instruments, and
--- streams of samples the game works out as it plays. Volumes are linear: 1 is as recorded.
export type AudioApi = {
    --- Loads the sound effect at `path`, decoding all of it into memory.
    load: (path: string) -> Sound,
    --- Makes a sound effect of the samples in a buffer, 32-bit floats from -1 to 1, `rate` of them
    --- a second for each of its `channels`: 1, by default, or 2, left then right.
    make: (samples: buffer, rate: number, channels: number?) -> Sound,
    --- Plays `sound`, once or looping, and returns its voice, by which it's changed as it plays.
    play: (sound: Sound, settings: PlaySettings?) -> Voice,
    --- Stops every sound effect playing, fading them out over `fade` seconds.
    stop_sounds: (fade: number?) -> (),
    --- Pauses every sound effect playing, fading them out over `fade` seconds.
    pause_sounds: (fade: number?) -> (),
    --- Resumes every sound effect paused, fading them in over `fade` seconds.
    resume_sounds: (fade: number?) -> (),
    --- Returns how many sound effects are playing, paused ones too.
    sounds_playing: () -> number,
    --- Starts looping the music file at `path`, crossfading from what's playing over `fade` seconds.
    play_music: (path: string, fade: number?) -> (),
    --- Stops the music, fading it out over `fade` seconds.
    stop_music: (fade: number?) -> (),
    --- Returns whether music is playing.
    music_playing: () -> boolean,
    --- Loads the song file at `path`.
    load_song: (path: string) -> Song,
    --- Plays `song` live, on the music track, and returns its performance, by which it's changed
    --- and heard as it plays.
    play_song: (song: Song, settings: SongSettings?) -> Performance,
    --- Returns how many songs are playing, paused ones too.
    songs_playing: () -> number,
    --- Stops every song, fading them out over `fade` seconds.
    stop_songs: (fade: number?) -> (),
    --- Starts a stream, which plays the samples the game pushes to it, `rate` of them a second for
    --- each of its channels.
    play_stream: (rate: number, settings: StreamSettings?) -> Stream,
    --- Returns how many streams are playing, paused ones too.
    streams_playing: () -> number,
    --- Stops every stream, fading them out over `fade` seconds.
    stop_streams: (fade: number?) -> (),
    --- Sets the volume of everything: sound effects and music.
    set_volume: (volume: number) -> (),
    --- Sets the volume of sound effects.
    set_sound_volume: (volume: number) -> (),
    --- Sets the volume of music.
    set_music_volume: (volume: number) -> (),
}

--- Tilesets and maps of tiles in layers.
export type TilemapApi = {
    --- Returns an empty tileset of tiles `tile_width` by `tile_height` world units.
    new_tileset: (tile_width: number, tile_height: number) -> Tileset,
    --- Returns a map `columns` by `rows` cells, with no layers yet, of a copy of `tileset`.
    new: (tileset: Tileset, columns: number, rows: number) -> Tilemap,
}

--- Characters that walk from tile to tile.
export type GridApi = {
    --- Returns a mover on the tile at `column`, `row`, facing down, that takes `step_time` seconds
    --- a step.
    new_mover: (column: number, row: number, step_time: number) -> GridMover,
    --- Returns the next tile from `column`, `row` in `direction`.
    neighbor: (direction: Direction, column: number, row: number) -> (number, number),
    --- Returns the opposite direction.
    opposite: (direction: Direction) -> Direction,
}

--- Bodies and characters among a scene's nodes, in 2D and in its 3D views.
export type PhysicsApi = {
    --- Returns an empty physics world, which the first node given to it makes a world of that
    --- node's scene.
    world: (options: WorldOptions?) -> PhysicsWorld,
    --- Returns an empty 3D physics world, which the first node given to it makes a world of the
    --- 3D view that node is in.
    world_3d: (options: World3dOptions?) -> PhysicsWorld3d,
}

export type SceneApi = {
    --- Loads the scene file at `path` and returns its root, a scene of its own.
    load: (path: string) -> SceneNode,
    --- Returns the clips of the scene file at `path`, by name.
    clips: (path: string) -> { [string]: Clip },
}

--- Menus over scenes' nodes, which games show as they like.
export type UiApi = {
    --- Returns a menu of `node`'s items: its children, such as a stack's, or with `options.tag`,
    --- the nodes inside it with that tag. Those shown are the items, where they're drawn, which
    --- must be in canvas pixels, without a camera, for the mouse to point at them.
    menu: (node: SceneNode, options: MenuOptions?) -> Menu,
    --- Returns a menu of items the game says where are each update, as `menu:update(items)`:
    --- for an interface a script draws itself. `options` are `ui.menu`'s, but for `tag`.
    new_menu: (options: MenuOptions?) -> RectMenu,
}

--- Data kept between runs of the game, in saves named with letters, digits, `_` and `-`, but no
--- name Windows keeps for a device, such as "con". Saves hold plain data: booleans, numbers, strings, and tables of them that are lists or have strings
--- for keys. Works at any time.
export type SaveApi = {
    --- Writes `data` to the save `name`, replacing any.
    write: (name: string, data: any) -> (),
    --- Returns the data in the save `name`, or nil if there's no such save.
    read: (name: string) -> any,
    --- Removes the save `name`, if there is one.
    remove: (name: string) -> (),
    --- Returns the names of the game's saves, in order.
    list: () -> { string },
}

--- Folders the player picks, whose files the game reads and writes, as an application's
--- documents.
export type FilesApi = {
    --- Opens the system's dialog for picking a folder once the frame is done, waits until the
    --- player has picked one, and returns it, or nil if they picked none. It waits, so it works
    --- only in tasks, and fails while a dialog is open already.
    pick_folder: () -> Folder?,
    --- Returns the folders the player has picked and the game hasn't forgotten, most recently
    --- first, as the engine remembers them between runs. Works at any time.
    folders: () -> { Folder },
    --- Leaves `folder` out of `files.folders` from now on, until it's picked again. Works at any
    --- time.
    forget: (folder: Folder) -> (),
}

--- The game's window.
export type WindowApi = {
    --- Closes the window once the frame has drawn, which ends the game. Works while the game
    --- loads, in `update`, `gui` and `close_requested`.
    quit: () -> (),
    --- Returns a copy of what the game before this one returned from its `reloading`, if the
    --- game was reloaded, or nil. Works at any time.
    reloaded: () -> any,
    --- Returns how the window covers the screen, or nil if it's a window of its own size: as it
    --- opened, as the game last set it, or as the player changed it through the system. A window
    --- that couldn't be exclusive is borderless. Works while the game loads, in `update`, `gui`
    --- and `close_requested`.
    fullscreen: () -> Fullscreen?,
    --- Makes the window cover the screen as `mode` says, or a window of its own size again for
    --- nil, once the frame has drawn. Works while the game loads, in `update`, `gui` and
    --- `close_requested`.
    set_fullscreen: (mode: Fullscreen?) -> (),
    --- Returns how a fixed resolution fills the window. Works while the game loads, in `update`,
    --- `gui` and `close_requested`.
    scaling: () -> Scaling,
    --- Scales a fixed resolution to the window by `scaling`, from the frame that draws next. It
    --- changes nothing without one. Works while the game loads, in `update`, `gui` and
    --- `close_requested`.
    set_scaling: (scaling: Scaling) -> (),
}

--- Math functions that give the same bits on every platform, unlike `math`'s, which come from the
--- C library Luau is built with. Each takes what `math`'s function of the same name takes, and
--- costs about five times as much to call.
export type ExactApi = {
    sin: (x: number) -> number,
    cos: (x: number) -> number,
    tan: (x: number) -> number,
    asin: (x: number) -> number,
    acos: (x: number) -> number,
    atan: (x: number) -> number,
    atan2: (y: number, x: number) -> number,
    sinh: (x: number) -> number,
    cosh: (x: number) -> number,
    tanh: (x: number) -> number,
    exp: (x: number) -> number,
    --- The natural logarithm of `x`, or with `base`, its logarithm in that base.
    log: (x: number, base: number?) -> number,
    log10: (x: number) -> number,
    pow: (x: number, y: number) -> number,
}

--- Rectangles, such as `node:bounds()` returns. Written in Luau, so they cost what a script's own
--- functions do.
export type RectApi = {
    --- Whether `a` and `b` overlap. Rectangles that only touch don't.
    overlaps: (a: Rect, b: Rect) -> boolean,
    --- Whether the point `x`, `y` is in `r`, counting its top and left edges but not its bottom and
    --- right, so a point on the edge between two rectangles side by side is in one of them.
    contains: (r: Rect, x: number, y: number) -> boolean,
}

--- The engine's API, which `require("@wingine")` returns: `local wg = require("@wingine")`.
export type Wingine = {
    --- Drawing, the camera, blend modes, sprites, animations, particles, text and 3D views.
    --- Drawing works only in `draw`.
    graphics: GraphicsApi,
    --- Actions, keys, the mouse, gamepads and typed text.
    input: InputApi,
    --- Sounds and music.
    audio: AudioApi,
    --- Tilesets and maps of tiles in layers.
    tilemap: TilemapApi,
    --- Characters that walk from tile to tile.
    grid: GridApi,
    --- Bodies and characters among a scene's nodes, in 2D and in its 3D views.
    physics: PhysicsApi,
    --- Scene files, loaded.
    scene: SceneApi,
    --- Menus over scenes' nodes, which games show as they like.
    ui: UiApi,
    --- Data kept between runs of the game.
    save: SaveApi,
    --- Folders the player picks, whose files the game reads and writes.
    files: FilesApi,
    --- The game's window.
    window: WindowApi,
    --- Math functions that give the same bits on every platform, unlike `math`'s.
    exact: ExactApi,
    --- Rectangles, such as `node:bounds()` returns.
    rect: RectApi,
    --- Returns `value` moved toward `target` by `step`, 0 or more, but no further than `target`.
    approach: (value: number, target: number, step: number) -> number,
    --- Returns the words the command that ran the game gave it after `--`, in order, as a new
    --- table each call: empty when there are none. Works at any time.
    arguments: () -> { string },
    --- Starts `f(...)` as a task, running it until it first waits or finishes. The engine resumes
    --- it every update from then on.
    spawn: <A...>(f: (A...) -> ...any, A...) -> (),
    --- Pauses the task for `seconds` of game time, or until the next update. Works only in tasks.
    wait: (seconds: number?) -> (),
    --- Pauses the task until `condition()` returns true, checking once each update. Works only in
    --- tasks.
    wait_until: (condition: () -> boolean) -> (),
}

-- What only tests have: the files named `*.test.luau` that `wingine test` runs.

--- How a test runs.
export type TestOptions = {
    --- Seconds of game time it may run before it fails, 60 by default.
    time_limit: number?,
    --- Whether it runs only when the ignored tests are asked for (`wingine test --ignored`), as a
    --- benchmark does: false by default.
    ignored: boolean?,
}

--- How a screenshot matches its reference.
export type ScreenshotOptions = {
    --- How much a channel of a pixel may differ, from 0 to 255: 2 by default.
    tolerance: number?,
    --- How many pixels may differ by more: 0 by default.
    pixels: number?,
}

--- Declares a test, which runs against a fresh copy of the game once the file has loaded. Only
--- in tests, and only as their file loads.
declare function test(name: string, run: () -> (), options: TestOptions?): ()

--- Fails the test unless `actual` and `expected` are equal, tables by their fields, saying what
--- each was. Only in tests.
declare function assert_equal(actual: any, expected: any, message: string?): ()

--- Fails the test unless `actual` is within `tolerance` (1e-6 by default) of `expected`. Only in
--- tests.
declare function assert_near(actual: number, expected: number, tolerance: number?, message: string?): ()

--- Drives the game in a test, as a player would, and runs its frames. Only in tests.
declare sim: {
    --- Runs `frames` frames, 1 by default.
    step: (frames: number?) -> (),
    --- Runs `seconds` of game time, in whole frames of a sixtieth of a second.
    run_for: (seconds: number) -> (),
    --- Returns how many frames have run.
    frame_count: () -> number,
    --- Holds `key` down until `sim.release(key)`.
    press: (key: Key) -> (),
    release: (key: Key) -> (),
    --- Presses `key`, runs a frame, and lets it go.
    tap: (key: Key) -> (),
    --- Holds `key` down for `seconds` of game time.
    hold: (key: Key, seconds: number) -> (),
    --- Types `text`, without pressing keys.
    type_text: (text: string) -> (),
    --- Holds down what the game bound `action` to: its first key, or else its first mouse button,
    --- or else its first button of a connected gamepad.
    press_action: (action: string) -> (),
    release_action: (action: string) -> (),
    tap_action: (action: string) -> (),
    hold_action: (action: string, seconds: number) -> (),
    --- Moves the cursor to `x`, `y` in canvas pixels.
    move_mouse: (x: number, y: number) -> (),
    --- Moves the mouse `x` right and `y` toward the player, in the units of `input.mouse_motion`,
    --- which the game sees only while it has captured the mouse.
    move_mouse_by: (x: number, y: number) -> (),
    --- Holds a mouse button down, the left by default.
    press_mouse: (button: MouseButton?) -> (),
    release_mouse: (button: MouseButton?) -> (),
    --- Moves the cursor to `x`, `y`, presses a mouse button (the left by default), runs a frame,
    --- and lets it go.
    click: (x: number, y: number, button: MouseButton?) -> (),
    --- Turns the mouse wheel `x`, `y` notches where the cursor is: positive `y` away from the
    --- player, as to scroll up, and positive `x` tilted right.
    scroll: (x: number, y: number) -> (),
    --- Connects a gamepad, and returns its number.
    connect_gamepad: (name: string?) -> number,
    disconnect_gamepad: (gamepad: number) -> (),
    --- Pushes a gamepad's button `strength` of the way, from 0 to 1 (all the way by default).
    press_button: (gamepad: number, button: GamepadButton, strength: number?) -> (),
    release_button: (gamepad: number, button: GamepadButton) -> (),
    tap_button: (gamepad: number, button: GamepadButton) -> (),
    hold_button: (gamepad: number, button: GamepadButton, seconds: number) -> (),
    --- Moves a gamepad's stick to `x`, `y`, each from -1 to 1, with `y` down.
    move_stick: (gamepad: number, stick: "left" | "right", x: number, y: number) -> (),
    --- Clicks the interface's widget labelled `label`, laid out in the frame before, and runs the
    --- frames that complete the click.
    click_gui: (label: string) -> (),
    --- Returns where the interface's widget labelled `label` is, in canvas pixels, or nil.
    gui_rect: (label: string) -> Rect?,
    --- Resizes the window, in pixels.
    resize: (width: number, height: number) -> (),
    --- Gives the simulated window focus or takes it away. It starts focused.
    set_focused: (focused: boolean) -> (),
    --- Presses the window's close button, and returns whether the window would close.
    request_close: () -> boolean,
    --- Returns whether the game called `window.quit`.
    has_quit: () -> boolean,
    --- Saves the latest frame as a PNG at `path`, relative to the test file.
    screenshot: (path: string) -> (),
    --- Returns whether the latest frame matches the PNG at `path`, relative to the test file, and
    --- if not, what differs: `assert(sim.matches_screenshot(path))`.
    matches_screenshot: (path: string, options: ScreenshotOptions?) -> (boolean, string?),
    --- Returns the red, green, blue and alpha, each from 0 to 255, of the latest frame's pixel at
    --- `x`, `y`: whole numbers of the window's pixels from 0 at the top-left, as a screenshot has
    --- them.
    pixel: (x: number, y: number) -> (number, number, number, number),
    --- Returns what the file at `path`, relative to the test file, holds.
    read_file: (path: string) -> string,
    --- Answers the game's dialog for picking a folder, the one open or else the next, with a copy
    --- of the folder at `path`, relative to the test file, or with none for nil, as when the
    --- player cancels. Returns the copy, which goes when the test ends.
    pick: (path: string?) -> Folder?,
}
