# Wingine

Wingine is a desktop game engine written in Rust, built as a library crate (`wingine`). It is
primarily a **2D** engine, with limited 3D: meshes and billboarded sprites drawn in 3D views
among the 2D, from Rust and Luau. 3D is not a focus — don't let 3D concerns drive the design of 2D
systems, and don't build more 3D features unless asked.

## Scope

Wingine has what its examples need, which the README's features list. Each feature is finished
with a game or example that uses it, with tests.

- Scenes are data: files of plain Luau values, with no calls or expressions, so tools write back
  what they read. Behavior stays in games, which find nodes by path, tag or kind and read their
  props; nodes don't have scripts.
- The shmup's two bullet systems are one game, and its Luau one is written as well as Luau allows
  (pooled bullets, `--!native`), so comparing it with Rust stays fair.
- Speedups come from measurements, and CI never asserts timings.

Ask before starting new features, and especially general-purpose ones such as physics engines,
networking or 3D pipelines.

## Tech stack

| Concern   | Crate   | Notes                                    |
|-----------|---------|------------------------------------------|
| Rendering | `wgpu`  | All GPU work goes through wgpu           |
| Windowing | `winit` | Window creation, event loop, raw input   |
| Audio     | `kira`  | Music and sound effects                  |
| Scripting | `mlua`  | Luau, with `luau-jit` off the web        |
| Native libraries | `libloading` | Loads them, and never unloads them |
| Interfaces | `egui` | With `egui-winit` and `egui-wgpu`, behind the default `egui` feature |
| Gamepads | `gilrs` | Read by the window; simulated without one |
| Models | `gltf` | glTF 2.0 files, behind the default `models` feature |
| Physics | `rapier2d`, `rapier3d` | Behind the default `physics` feature |
| Fonts | `ab_glyph` | TrueType and OpenType fonts, rasterized as text needs their glyphs |
| Folder dialogs | `rfd` | The system's dialog for picking a folder, off the web; on Linux, the desktop's portal, not GTK |
| Repositories | `flate2` | Unpacks git's objects, which the engine reads itself; `png` builds it already |
| Exact math | `libm` | The same bits on every platform, for what must replay: `exact`, particles, songs, nodes' 2D placement, turns in 3D (`Affine3`) |

- Rust edition 2024. Licensed under MIT or Apache 2.0 (`LICENSE-MIT`, `LICENSE-APACHE`); every
  crate's manifest says `license = "MIT OR Apache-2.0"`, and new crates say so too.
- Targets: Windows, macOS, Linux, and the web (`wasm32-unknown-unknown` with WebGPU, as
  `docs/web.md` describes, built by `web/build.sh`). Code that differs on the web is behind
  `cfg(target_arch = "wasm32")`, and files games load are read through `crate::files`, never
  `std::fs`.
- `wgpu`, `winit`, `mlua`, `kira` and `egui` change their APIs substantially between releases:
  check the version pinned in `Cargo.toml` and its docs on docs.rs rather than memory. egui's
  crates must target the engine's wgpu and winit, so they're upgraded together.
- Default features, which CI also lints without:
  - `egui` brings egui in. Its icon fonts are left out unless `monochrome_emoji_fonts` is on, as
    the editor turns it on.
  - `models` reads glTF with `gltf` built without its default features (whose `import` brings a
    JPEG decoder); the engine reads buffers, data URIs and PNG textures itself. Without it,
    `Context::load_model` doesn't exist and `graphics.load_model` fails.
  - `physics` brings `rapier2d` and `rapier3d` in, with `enhanced-determinism`, without which
    their results differ between Windows and Linux. Meshes then keep their triangles on the CPU
    too (`Mesh::geometry`). Rapier breaks its API in most minor releases, and is Apache-2.0 only,
    shipping no license file.
- `kira` is built with only the WAV and OGG Vorbis decoders. On Linux, `cpal` needs
  `libasound2-dev` and `gilrs` needs `libudev-dev` (CI installs both). gilrs hears gamepads on
  Windows only while the process has a focused window; the engine skips gilrs's filters but the
  D-pad's and the jitter's, applying its own dead zone.
- Scripts are **Luau**, not Lua 5.x: type annotations, compound assignment, `continue`,
  generalized `for ... in t`, and a sandboxed standard library. `mlua` builds Luau from C++, so
  building needs a C++ compiler.
- The editor's Script screen runs [luau-lsp](https://github.com/JohnnyMorganz/luau-lsp) if it's on
  the `PATH` or in `WINGINE_LUAU_LSP`. Tests that need it check nothing without it, unless
  `WINGINE_LUAU_LSP` is set, as CI sets it to the release pinned in `ci.yml`. Its definitions
  syntax is unstable, so check `wingine.d.luau` still loads after upgrading it.

## Layout

A map of where things are and the rules that aren't obvious from the code. Module and item docs
hold the rest; the module docs of `src/runtime/mod.rs`, `src/lua.rs`, `src/scene/mod.rs`,
`src/music/mod.rs`, `src/runtime/testing.rs`, `src/script.rs` and `crates/wingine-native` are
references in their own right.

### Engine

- `src/app.rs`: `run`, the `Game` trait and the winit event loop. `run_frame` runs a frame for the
  window and `Simulation` alike: updates as `Timestep` decides (one by the frame's time, or with
  `WindowConfig::update_rate`, as many fixed steps as the frame holds, tolerant of jitter), then
  egui (`Game::gui`), then `draw`. `WINGINE_SCRIPT` hands off to the script runner. Fullscreen
  falls back to borderless where there's no exclusive mode. With `Redraw::OnDemand`, frames come
  only when asked for (`Redraws`, shared with the `Context`, `Waker`s and egui). A window opens
  where `WindowConfig::position` says, if it says; `conf.luau` has no setting for it.
- `src/context.rs`: `Context`, the services games get: input, audio, saves, canvas size, fonts,
  loading textures, fonts and models, making a texture of pixels a game worked out
  (`create_texture`, the upload `load_texture` and the ABI's `create_sprite` end in) and writing
  one again (`write_texture`, Luau's `texture:write`, the ABI's `write_sprite`: the texture keeps
  the last pixels written until the renderer uploads every texture written since
  (`texture::Written`) before it renders a canvas, and `gui_texture` copies one again once its
  count of writes changes), `FrameStats`, redraw requests, whether the interface has a point of the canvas (`gui_covers`,
  what the engine asks of a press, and Luau's `input.gui_covers`) and whether the game has an
  interface just now (`set_has_gui`, which Luau has no call for). `src/error.rs`: `Error`, whose `Game` holds a
  game's own error as it starts (`Error::game`).
- `src/graphics/`: `Canvas` records quads, all through one textured shader (fills use a white
  texture), batched by texture and `Blend` into draw calls, a pipeline for each blend mode, all
  blending premultiplied colors; rotation, transforms, slicing, outlines, lines and circles are
  worked out on the CPU as quads are recorded. Vertices are 20 bytes, colors sRGB bytes made
  linear in the shader. A fixed resolution renders offscreen, its target cleared opaque since
  drawing it onto the output premultiplies again, then onto the output as its `Scaling` says.
  Its target is `density` times its size (`WindowConfig::density`), the canvas filling it, so
  drawing stays in canvas pixels while a sprite drawn smaller than its texels keeps them.
  Sprites aren't instanced: rendering is a fifth of the shmup's frame, so it isn't the limit. An
  `Animation` doesn't keep time; games ask it for the frame at a time. Shaders are WGSL files
  beside the code that loads them.
- 3D (`camera3d.rs`, `mesh.rs`, `mesh_buffers.rs`, `view3d.rs`, `model.rs`, `model_file.rs`,
  `mesh.wgsl`, `shadow.wgsl`): `Canvas::begin_3d` records a `View3d` and starts the next batch of
  quads empty, so 2D never joins across a view; `Renderer::render` draws each view in a pass of
  its own with a depth buffer, and its shadow maps, the same ones for every view, just before it.
  Right-handed, `y` up, as glTF. Texels under half opaque are discarded, and nothing blends but
  particles and the meshes and models a game draws blended (`Canvas3d::set_blend`, Luau's `blend`
  option), so billboards need no sorting; a view's draws of a kind are one instanced draw, in the
  order `MeshOrder` gives, the kinds that look alike (`MeshDraw::look`: the same textures, drawn
  the same way, in the same arena) one after another, binding nothing between them, blended ones
  after the opaque, showing both sides and casting no shadow: by kind too while none blends
  normally, and otherwise all far to near, each ordered whole by the distance to the middle of
  its box. Every mesh's corners and triangles are at offsets in the arenas of buffers meshes share
  (`MeshBuffers`), which grow by copying, to 64 MiB, and take back a dropped mesh's room. Drawing
  the runs that look alike in one call from a buffer (`multi_draw_indexed_indirect`) was
  measured and left out: wgpu checks such draws on the GPU first, which made it slower than the
  draws one after another, and without the checks it was no faster. Model files' textures are
  shared by a hash of the image as stored, opaque or not and wrapped the same
  (`model_file::TextureKey`), held weakly by the renderer, so a file storing one held isn't
  decoded again. A `MeshDraw` is a run of instances one after another (`first`, `count`): one
  for each mesh drawn alone, and a crowd's for `Canvas3d::draw_meshes` (`draw_run`), which
  records a run for each way round, in sight or out of it, reading the mesh, its box and the
  sprite once and keeping mirrored instances apart until the rest are in (`run_mirrored`,
  `run_shadows`); blended, it draws each alone. `Canvas3d::draw_billboards` records a crowd of
  billboards the same way (`draw_billboard_run`), those mirrored after the rest, reading the
  sprite and the way the view's billboards face once, and `draw_billboards_in_sight` skips the
  sight test (`BillboardOptions::in_sight`, the ABI's `draw_billboards_with`); tested or not
  they're one kind, since no shadow map draws them: on the forge, `benches/drawing` measured
  10,000 billboards recorded at 60 ns each alone, 21 as a run and 13 untested. The sight test is
  `#[inline]`, being another crate's: called, it cost a run's billboard 23 ns, and inlined 8.
  `MeshOrder` orders draws, so a run costs the
  renderer one draw, and the renderer copies each draw's instances where its order puts them.
  `draw_meshes_in_sight` skips the sight test, for a native library that tested with `view_sight`
  (`MeshOptions::in_sight`, the ABI's `draw_meshes_with`, which also says whether they cast
  shadows): `benches/drawing` measured 10,000 cubes recorded at 73 ns each alone, 27 as a run
  and 19 untested. Native libraries' draws are never blended, and always runs. A view leaves out
  each mesh and model's part whose box, placed, is wholly out of its `Sight` (outside a side of
  what its camera sees, or with a sky, past where its fog is whole), a model wholly in or out by
  its own box unless a part's mesh was written since (`Mesh::is_rewritten`), by the box round
  it in the world worked out from its middle and reach. One that casts shadows is recorded
  apart (`Canvas::shadow_draws`, `shadow_instances`), so what the view draws keeps its order
  and its fast path, and only a view with shadow maps arranges and uploads them, after its other
  instances, for its shadow maps alone (`shadow_runs`). Each shadow map draws only the meshes
  that cast shadows whose boxes, placed, reach into what it takes in (`MapSight`: the six sides
  of what a light's map sees, and no farther from the light than its range; or a sun's map's
  sides but its near one, since `fs_sun` draws what's nearer at its near side). A light's own
  box doesn't bound what casts for it. The boxes are worked out once a view for all its maps
  (`Casters`), and whether a light reaches each once for the light, not for each of its maps
  (`near`); a draw call a map takes in whole draws from where its instances are, and one it
  takes in part of from copies after the rest (`map_instances`). A sun's map draws a run drawn in
  sight untested whole (`MeshDraw::untested`, part of its kind, so a call's draws all are or
  aren't), with no boxes worked out unless the view has a light's maps, which still test it: the
  GPU leaves out what's outside the map for less than testing each costs, and copying:
  `benches/drawing`'s run of 10,000 cubes, 4,291 of them in the sun's map, renders in 0.38 ms on
  the CPU tested and 0.18 untested; in a scratch build with the GPU's timestamps, a scene's map
  drawing 2,900 more small meshes so took the GPU 0.015 ms more. The renderer counts what the
  maps draw as it uploads (`FrameStats::shadow_meshes`, zero for a frame not rendered), and a
  unit test renders with and without leaving out (the canvas's test-only `maps_leave_out`) and
  holds the frames to the same. Working it out costs a few nanoseconds for each mesh that casts
  in each map, which `benches/drawing`'s lamps measure. A billboard, and so each glyph of 3D
  text, is left out the same way, but tested as the flat quad it is, against all the sides at
  once (`wingine_abi::Sight::hides_billboard`, eight lanes, two of them nothing): `sees_placed`
  cost a crowd in sight half again what recording it did, and this costs a few nanoseconds.
  The test is the ABI's so a native library handed the view's sight (`view_sight`) leaves out
  what the engine would, to the bit. Particles aren't tested. A unit test renders with and without leaving out (the canvas's test-only
  `leaves_out`) and holds the frames to the same. `model_file::read` reads glTF without a GPU into `ModelData`, leaving out the lights of a file
  that requires them (`KHR_lights_punctual`) as of one that only uses them. It keeps the file's
  names: a `ModelPart` has its node's and its material's (`node`, `material`), and a `Model` its
  scene's named nodes with where each is (`Model::node`), mesh or none. A material's base color
  is its part's `color` and not in its mesh's vertices: `draw_model` multiplies it by the tint
  (`Color::times`, which leaves white's other as it is, to the bit, so a model of white
  materials or drawn untinted shows as it did when the color was in the vertices), and
  `Canvas3d::draw_part` draws one part in a color it's handed, which is how a Rust game leaves
  a part out or recolors one. Luau draws a part from `model:parts()` with `graphics.draw_model_part`.
  A file's skins and
  animations are read too (`pose.rs`): a `Skeleton` is every node its scene reaches, which
  every file with nodes has, skinned, animated or neither, a `Pose`
  where each is in its parent (`Pose::sample` from a `ModelClip` at a time, `Pose::mix`, and
  `mix_from` a node down, its turns by `libm`), and a part's `Binding` how a pose moves it, a
  skinned mesh by its joints and another whole by its node. `Canvas3d::draw_model_posed` and
  `draw_part_posed` draw by one, and files meet by their nodes' names (`Skeleton::onto`, an
  `Onto` kept for each pair): a garment on its wearer's pose, its nodes the wearer lacks
  following the nearest one above that it has (`Onto::below`), and a clip on another file's,
  turning nodes as its own and moving and stretching them by how far it moves its own from rest,
  so proportions keep. A skinned mesh is read where its joints have it at
  rest (`model_file::rest_move`), which Blender stores apart from them for an armature off the
  file's origin, so posed at rest and as modelled it's in one place; a part placing the same
  mesh without a skin is moved back (`PartData::moved_back`), posed or not. A skin of more
  joints than a byte names keeps those its vertices follow (`keep_followed`). Its corners' joints and
  weights, 8 bytes each, are in a third buffer of an arena of skinned meshes alone
  (`MeshBuffers`), so the vertex stays 36 bytes and unposed draws of it are any mesh's. A posed
  draw's `Instance` has where its joints begin among the frame's (`Canvas::joints`, a storage
  buffer of three rows a joint) and the box round it as posed, where another has what moves its
  normals (`Instance::posed`), which `vs_posed` works out from the model's transform instead,
  and leaves out the instance's `tile`, since nothing posed tiles: that keeps it to fifteen
  vertex attributes of the sixteen a device is sure to take, where an unposed draw's are all
  sixteen, so an `Instance` can hold nothing more without packing what it has, lets
  copies of a part in poses of their own be one instanced draw, and hands shadow maps each
  one's box (`Casters`). A view works a pose out once for the parts drawn by it one after
  another (`Posing`, by the pose's stamp, which every change to it renews). The pipelines for
  posed meshes, their bind group and the joints' buffer are made when one is first drawn
  (`Posed`), so a game with none makes none. The pipelines for meshes as they are and for a
  view's sky, and both shaders, are made by the first frame with a 3D view (`Plain`): they were
  most of what making a renderer took, which a game with no view no longer pays, and one that
  first shows a view later pays in that frame. Luau samples, mixes (whole, or a node down) and
  copies poses from `model:new_pose()`, bends them a node at a time by name, in the model
  (`placed`, `turn`, `shift`: `Pose::node`, `turn`, `shift`), and supplies them to whole-model
  or part draws. `placed` and `model:node` take a draw's position and turns, and draws take
  `axes` (`lua::orientation`, which reads every draw's turns), to draw something where a node
  is: the course's figure holds a coin so. Picking is by boxes
  (`Bounds3`, `Ray::hit_box`), and in Rust by triangles a game holds itself (`Ray::hit_triangle`):
  no mesh keeps its own where games read them, so a model file's are read again, without a GPU
  or its textures (`Model::read_triangles`). A mesh's vertices can be written again
  (`Context::write_mesh`, the ABI's `write_mesh`; Luau has no call for it): the mesh keeps them
  until the renderer uploads them for a frame that draws it (`Mesh::upload`), so writes in a
  simulation that renders nothing queue nothing, and its bounds are worked out when asked for.
  Physics' copy of a mesh (`Mesh::geometry`) stays as it was made. Luau's points are native `vector`s; `draw_mesh` and
  `draw_billboard` add to the view begun last only while nothing else has been drawn since
  (`Canvas::open_view`).
- A view's lights (`Light`: points and spots, kept to boxes, casting shadows), glow, fog and sky
  are worked out for each pixel in `mesh.wgsl`, and on the CPU by `Light::level_at`,
  `Fog::amount_at` and `Sky::color_at`, which follow the shader: change them together.
  `lights_of` and `shadows_of` choose a view's lights and shadow maps for the renderer and the
  frame's stats alike. Glow rides each draw's `Instance`, so it never splits a draw call, and so
  does a mesh's tile (`Canvas3d::set_tile`, Luau's `tile`, a mesh node's `tile`): `vs_main`
  projects each corner onto the two of the mesh's axes it faces across, in world units from the
  world's origin, so blocks side by side meet with no seam, and the fragment shaders repeat it
  within the sprite's cell (`texture_uv`), choosing with `select` so every texture is sampled in
  uniform control flow. `shadow.wgsl` has the same `tiled_uv` for what a sprite's holes let
  through: change them together. Model parts, billboards, particles and native libraries' draws
  never tile.
  A view's sun casts shadows if its `Lighting` says how (`SunShadows`), from one map of its own,
  2048 texels across, made when first wanted: `View3d::sun_map` gives what looks along the
  sunlight, without perspective, at the box a little past the shadows' reach each way from the
  camera's target, its middle a whole number of texels from the world's origin, so shadows keep
  still as the camera moves. `shadow.wgsl`'s `fs_sun` writes each pixel's depth, clamped to the
  box, so what's nearer the sun than the box still casts, from its near side, whatever the GPU
  clips (a triangle's corners clamped would tilt it), and `mesh.wgsl`'s `sun_lit` fades shadows
  out over the last tenth of the reach from the target (`SunShadows::FADE`) and shades nothing
  farther. A first-person camera looks at a point half the reach ahead for shadows to reach
  ahead of it, which changes nothing it sees. A view showing only its sky takes no lights or
  shadow maps.
  With `Highlights`, `shade` caps light at their `most` rather than white and eases what it
  shows past their knee (`eased`, which `Highlights::shown` follows); the sky and blending still
  stop at white, the canvas being 8 bits a channel.
  `Lighting` and `View3d` stay `Copy`, and the ABI's view is unchanged, so native libraries can't
  add lights, a sun's shadows, highlights, fog or a sky, and their draws glow and cast shadows a batch at a
  time, not each (`draw_meshes_with`, `draw_meshes_glowing`, `draw_billboards_with`,
  `draw_billboards_glowing`;
  `native.rs` sets glow black and shadows cast for the rest).
- `src/graphics/font.rs`: `Font` and `TextLayout`. Built-in and bitmap fonts have their glyphs in
  one texture (`Metrics`; bitmap glyphs cut from a font file's PNG, as wide as their ink).
  TrueType and OpenType fonts (`Face`, `FaceSize`) rasterize a glyph with `ab_glyph` the first time
  layout asks for it, into pages written by `GlyphPages` (`renderer.rs`), whose writes land before
  the frame's draw calls. `scaled` rasterizes a vector font again at the new size, keeping the
  last few sizes. Layout rounds the pen to whole pixels and kerns by the `kern` table.
  `Font::wrap` gives the lines it breaks text into as strings, by the line it put each glyph on. The
  built-in font is drawn as rows of `#` in `default_font.rs`.
- `src/gui.rs`: egui over games (`wingine::gui` re-exports egui). egui blends in sRGB, so it
  renders through a non-sRGB view of the frame and samples engine textures through non-sRGB views
  of them, which is why textures keep their format without sRGB among their view formats.
  egui expects premultiplied colors, so `Context::gui_texture` shows a copy drawn through the quad
  pipeline, as `GuiCanvas` does.
  Events egui wants don't reach `Input`. Tab reaches egui only while one of its widgets has focus
  (`Gui::hears_key`), since egui focuses its first widget on Tab even when none has focus, which
  would take Tab, and the keys after it, from a game showing an interface. `GuiCanvas` renders a
  `Canvas` into a texture egui shows.
- `src/audio.rs`: `Audio`, `Sound`, `Voice` and `Stream`. kira's state catches up only when its mixer
  renders, so `Audio` keeps what the game asked of each voice (`Playing`), and a voice is over as
  soon as it's stopped. A `Sound` is a file's, or made of samples a game works out
  (`Sound::from_samples`, Luau's `audio.make`, which takes a `buffer` of 32-bit floats),
  checked to be numbers, since one NaN would fill the mix. Headless, and without a sound device,
  audio plays to a silent mixer advanced by game time, so tests can check what's playing.
  - A `Stream` (`audio/stream.rs`, Luau's `audio.play_stream`) plays what the game pushes to it: a
    chain of chunks the audio thread walks, which the game's side holds until it has moved on, so
    nothing is allocated, freed or waited for there. How much has played is an atomic, so
    `queued()` is as of now. At the mixer's own rate its samples come out to the bit.
  - `audio/fader.rs` is the volume, fades and pausing of what the engine renders itself: streams
    and live songs.
- `src/music/`: songs (`*.song.luau`), whose module docs are the format's reference.
  - `SongFile` (`file.rs`) is the plain data the editor edits, read through `scene::file`'s
    helpers and written canonically by `scene::writer`'s `Writer`, with a format version of its
    own; `Song::new` checks its names and resolves them to indices, so a file can name what it
    lacks and say so only when it's played.
  - `synth.rs` renders a note: an oscillator, an envelope, a pitch sweep and vibrato, and a
    state-variable filter. `sequencer.rs` walks sections and patterns in control steps of 32
    frames from the song's start, placing events by its tempo's segments, so what it renders
    never depends on how the mixer cuts its buffers. All of it is `libm`'s math, so hashes of a
    note and a bake pinned in tests check platforms agree.
  - `render.rs` bakes a song to a 16-bit WAV, a loop's tails mixed into its start
    (`wingine bake`). `live.rs` plays one on the audio thread (`Audio::play_song`,
    `PlayingSong`): commands in and events out over bounded channels, nothing allocated there,
    the sequencer made at the mixer's rate on its first `process`. Where it is and that it ended
    aren't queued but kept for the game to read (`Shared`), so a game that stops updating, as a
    minimized one does, loses neither. A live song and a bake at that rate are the same samples.
  - Events and positions reach the game in `Audio::advance`, after each update, so an update
    hears what the mixer played to the last. A Luau test resumes after its frame's advance, so it
    hears a song's events an update before the game does.
- `src/input.rs` and `gamepads.rs`: `Input`, keys, mouse, gamepads and actions. A system's repeat
  of a held key is a repeat, not a press. `text` is what keys typed; input methods are off unless a
  game takes one, since they change which key events arrive. `key_presses` are for shortcuts:
  keys named, as egui names them, for what they type with no modifiers (`KeyPress::key_name`,
  a table of the engine's own, so it works without egui), with the modifiers held, noted by the
  window and simulations as the game hears each. Actions keep their controls in the
  order bound, so the first names them; a mouse button is a control by a name of its own
  (`MouseLeft`), since `Left` is the arrow key. Sticks and triggers go through a radial dead zone
  and hold from 0.5 and release below 0.4. Gamepads are numbered from 1 and polled only while the
  window is focused. A captured mouse (`set_mouse_captured`) is the game's wish until the window
  grants it after the frame (`State::capture_mouse`), locking the cursor or else confining it,
  and goes with the window's focus. Its motion is winit's `DeviceEvent::MouseMotion`, counted
  only while it's captured, when egui hears nothing of the mouse but its buttons' releases.
- `src/particles.rs`: `Particles`, an emitter with `ParticleSettings` that keeps no time:
  `advance` steps it in parts of at most 1/60 s. Each emitter has a xorshift seeded by its
  settings or its owner (a scene node's path, a game's count of emitters), and starting
  particles uses `libm`, so a hash pinned in its tests checks Windows and Linux agree.
  `Canvas::draw_particles` culls each, taking `sin_cos` only for turned ones. Attached particles
  are in the emitter's coordinates. `particles/view.rs`'s `Particles3d` is the same in a 3D
  view, sharing the 2D one's steps, generator and colors and scales over a life, and nothing of
  the 2D one changes for it. `Canvas3d::draw_particles` pushes an instance for each, an unlit
  one's colors riding its emission, so no shader knows it's a particle. An emitter's are one
  run (two if some are mirrored) where the view orders them as one draw anyway: opaque, or
  blended another way than normally in a view with nothing yet blended normally. Something
  blended normally drawn in the view after takes those runs apart (`part_runs`), into the draws
  recording each particle alone leaves, and the canvas's next frame then records such particles
  alone from the first (`Canvas::mixed_blends`), a run taken apart costing more than one never
  made. Unit tests hold the draw calls, instances and frames to those of each recorded alone
  (the canvas's test-only `runs_particles`).
- `src/menu.rs`: `Menu`, a selection that holds no items: each `update` takes them as they are.
  Directions go by where items are, so lists, rows and ragged grids move as they look. Luau has
  it over a scene's nodes (`ui.menu`) and over rects a script hands it (`ui.new_menu`), where a
  `clip` keeps the mouse to the part of a scrolled list that shows.
- `src/physics.rs`, `physics/world2d.rs` and `physics/world3d.rs`: `World` and `World3d`, by
  Rapier, sharing `BodyKind` and `Material`: fixed, dynamic and kinematic bodies, and `walk` for
  characters, flat-footed boxes in 2D and cylinders in 3D, that step and slope. 2D also has fixed
  rects without bodies and tiles, every collider one `ColliderId`, in pixels (`set_length_unit`
  tunes Rapier); its characters cast their box itself (`slide`), since Rapier's
  `KinematicCharacterController` rounds it and creeps along walls. Where Rapier's own behavior
  bites, item docs say how it's worked around (`true_normal`, `refresh`, kinematic bodies never
  asleep). A step up to 5% past a sixtieth is taken whole (`physics::parts`). Queries never find
  sensors, and pass over what `Passing` says, tags among it (bits in each collider's
  `user_data`). Rapier's `enhanced-determinism` and nodes' 2D placement by `libm`
  (`Affine::from_parts_exact`) keep results the same to the bit; hashes pinned in unit tests and
  `tests/runtime.rs` check Windows and Linux agree.
- Luau's worlds (`src/lua/physics.rs`, and `lua/physics/world2d.rs` beside it) are of scene
  nodes, followed before each move, walk, step or query to where scripts moved them, unless the
  scene's `revision` (bumped by every `get_mut`, but not by particles) hasn't changed; tile maps
  are solid by `Tilemap::solid_rects`. Both worlds read only the nodes that changed
  (`Scene::keep_changes`, `Holder`), telling Rapier what reading every body would, in the same
  order, which `tests/runtime.rs` pins and debug builds check after each follow
  (`check_followed`). The 2D world reads again the colliders at and inside each node that
  changed, or at and inside the highest stack or panel it's in, which lays out everything in it
  by the rest (`placing`); and every collider once the scene's size changes, which lists
  nothing, or the changes are more than twice the colliders. The 3D world makes each model's or
  mesh's shape once for each way it's shaped and stretched (`Shapes`, `split`), shared by every
  copy.
- `src/headless.rs`: `Headless` renders a canvas to an image; `Simulation` runs a whole `Game` at
  60 fps with simulated input, egui included, and screenshots. Key repeats run in game time, and
  typing is as on a US keyboard. All simulations in a process share one GPU device, held by one
  thread at a time (a reentrant lease): lavapipe crashes with a device per thread and WARP
  renders wrongly with a shared one. A `Headless` dropped submits and waits for the device
  (`Release`), which frees what it made only then: one that rendered nothing left every upload
  waiting for a submission, and with it every texture, so a run of tests held each game's.
  Frames render only for screenshots unless asked, and come as
  fast as they're made unless asked to keep the wall's pace (`set_real_time`, a script's
  `real-time on`), for a game that talks to a server; a frame is a sixtieth either way. `Image`
  compares frames (`compare`, `diff`), as screenshot tests and games' tests do.
- `src/lua.rs`: `Scripts`, a sandboxed Luau VM with tasks (`wait`, `wait_until`, `spawn`), and
  the conversions and userdata of engine types. Its built-ins are the start of the API module
  (`Scripts::api`), which its own `require` answers when a game gives it no other. `wait` tells
  the scheduler its seconds before it yields, and the scheduler counts them down in `f64`,
  resuming the task only once they've passed; Luau tests' runner does the same. `exact` holds
  `libm`'s math, for what must replay; `math`'s are builtins about five times quicker, for show.
  Scripts compile at optimization level 2.
- `src/save.rs`: `Saves`, files of plain values in `Wingine/<identity>` among the system's
  applications' data, each written to a file of its own then renamed over the old. Simulations
  keep theirs in a temporary folder, so tests never touch the player's.
- `src/folders.rs`: `Folder`, a folder the player picked, reached by paths relative to it that
  can't leave it (`resolve` follows every link on the way and checks where it led), which never
  tells scripts its path; and `Folders`, those picked and the dialog for picking another, which
  the window opens after the frame (`State::pick_folder`). The folders picked are remembered in
  `.folders.luau` beside the saves, which isn't a save. Simulations open no dialog
  (`Simulation::pick` answers with a copy of a folder) and remember folders only in memory, so
  neither tests nor a scripted run from copies of a player's saves reach the player's files.
  `folders/repository.rs`: `Repository`, the git repository a folder is in (`Folder::repository`),
  read and never changed: its branches, a file in the folder at a branch, tag or commit, and the
  commits that changed one, by the folder's paths. It reads `.git` itself (objects on their own
  and in packs, refs as files and packed) and runs no git, so nothing in a folder opened before
  anyone trusts it is run; every size a repository claims is capped (`MAX_OBJECT`), and what
  isn't a repository's is an error, never a panic, which a test holds by changing a pack a byte
  at a time. It keeps no file open between calls, since Windows then stops git repacking, only
  each pack's index and the last few histories. Its tests read `tests/repositories/novel/git`,
  which `tests/repositories/novel.sh` makes with git: a `.git` under a name git will keep,
  whose bytes `.gitattributes` keeps as they are.
- `src/icon.rs`: `WindowIcon`, scaled up by whole numbers so systems only shrink it.
- Also: `tilemap.rs` (`Tilemap` and `Tileset`; outside the map is solid; `solid_rects` merges
  solid cells into boxes for physics), `grid.rs` (`GridMover`,
  carrying leftover time between steps), `math.rs` (`Rect`, `Affine`, `Affine3`, `Bounds3`),
  `watch.rs` (`Watcher`, hashing a folder's files in a thread), `script.rs` (scripted runs).

### Luau runtime

- `src/runtime/`: games written entirely in Luau, from a folder with `main.luau` and an optional
  `conf.luau`. `LuauGame` runs one; its API is a module, `require("@wingine")`, not globals:
  `Scripts::api`'s built-ins, and the tables `graphics`, `input`, `audio`, `tilemap`, `grid`,
  `physics`, `scene`, `ui`, `save`, `files` and `window`, a file each, frozen as the first script
  loads. Requirers answer `@wingine` first (`lua::ApiModule`, through `to_alias_override`), so a game's
  `.luaurc` alias of it, for luau-lsp, is never followed. The module docs are the reference for
  script authors, and `wingine.d.luau` declares the API's types for luau-lsp, every one exported,
  the module as `Wingine`, which `wingine.luau` returns for luau-lsp to read through that alias;
  `tests/runtime.rs` checks it declares exactly what the module and its tables hold.
- `Textures` caches images, fonts and models by path, so each is read once, and the `scene`
  table its files and the scene built of each, until `graphics.unload` forgets them all: what
  scripts still hold stays, and the rest is freed.
- `ui.menu`, `audio.play`, `audio.play_song` and `audio.play_stream` hand out userdata holding the
  `Lent`, so they're documented with their tables. A performance's `on`, `off` and `wait_for`
  are Luau (`SONG_LISTENERS`, in `runtime/audio.rs`) over its `events`. A game's `gui(ui)` gets egui's
  `Ui` borrowed through `Lua::scope`, so a `Ui` kept past its call fails rather than dangle, and
  `ui:canvas` lends its function a `Paint` the same way. `Ui`'s methods are functions that borrow
  the `Ui` they're called on, not mlua mutable methods, which refuse to run inside themselves, so
  a container can hold another of its kind.
- `LuauGame::reload` loads a whole new game in place, after the old one's `reloading` returns
  plain data for the new one's `window.reloaded()`. A game that fails to load becomes a stopped
  game holding that data for the next reload. `--watch` reloads on changes.
- `native.rs`: native libraries, registered once per process and never unloaded, each game
  getting state of its own. `Timing`, among the VM's app data, is what each cost the frame:
  its hooks timed, its calls counted, and timed only once `graphics.time_library_calls` asks,
  since two readings of the clock are a tenth of a call. A frame ends for it as the game's
  `draw` returns. `crates/wingine-abi` is the C ABI (`ABI_MAJOR`, `ABI_MINOR`), plain
  `#[repr(C)]` data but for `Sight`'s test, which the engine and libraries share, and
  `crates/wingine-native` the crate libraries are written with, which never depends on `wingine`.
  `crates/wingine-nav` is obstacles on a plane, the ways round them, and the bodies on it, which a
  library or a Rust game compiles in: it depends on nothing, uses only `+`, `-`, `*`, `/` and
  `sqrt`, and each of its index's answers is held, by its tests, to the one asking every box would
  give, to the bit, and each of `Bodies`' to a uniform grid's, in its order. Its ways by region
  (`Ways::by_region`) are held to the ways made whole: one square is them, to the bit, several
  find a way wherever they do, and made again in part they're made whole.
- `export.rs`: `wingine export`, the CLI's executable copied as the game, beside `game/` and
  `licenses/`; on Windows it's patched to open no console and given the game's icon.
- `testing.rs`: Luau games' own tests in `*.test.luau`, each against a fresh `Simulation`. A test
  file's environment isn't Luau's "safe" one, so it reads the game's globals as they are. A run
  shares one `Reuse` between its games: `require`'s lookups and each script's bytecode, by its
  source (`lua::Bytecode`), never anything a script made.
- `fs_require.rs`: `require` off the web, navigating as mlua's `FsRequirer` does (a test holds it
  to mlua's answers), but remembering whether each path is a file or folder (`Lookups`), once a
  load in a window and once a run in tests, since asking the file system each time was a third of
  a large game's load. `require.rs` is the web's, over the page's files.
- A game is kept to its folder, since an editor opens one before anyone trusts it: `conf.luau`
  runs in a scene file's bounded VM (`scene::file_lua`) without `require`; scripts load as text
  only (`lua::load_script`), Luau running bytecode unchecked; a game's `require` loads modules
  only in its folder, links followed, and reads no `.luaurc` above it (`FsRequirer::for_game`, as
  plugins' `rooted`); and every path a script or a file gives to load goes through
  `files::inside`, which refuses roots, drives, servers and `..` out of the folder by the path
  alone, with no call to the file system, so a link in the folder is still followed. A model's and
  a font file's own paths are kept to that file's folder. New loaders join paths with it, never
  `folder.join`.
- `src/main.rs`: the `wingine` executable: run a game, `--watch`, `test`, `export`, `bake`, `definitions`, and
  with no arguments, the `game` folder beside it. Its `Logger` writes to standard error, but for
  what scripts and native libraries print, which `--log` sends to a file, untagged, a line at a
  time (`PRINTS`).

### Web

- `web/`: two crates that only build for the web, members of the workspace but not among its
  default ones, so `cargo build`, `test` and `clippy` leave them out. CI lints them and builds a
  page, but runs none in a browser.
- `wingine-web` is what a game's module needs beside the engine: WASI libc's allocator as Rust's,
  the C++ constructors run once from the module's start function, the console log, `start`, and
  `embed_game` for build scripts (host-only), which `game!` reads back. `player` is the module of
  a game without native libraries of its own; a game with some builds its own module, in a
  workspace of its own. `build.sh` builds a module into a page with `page/`, sourcing
  `wasm-env.sh` for WASI SDK's compilers and flags.

### Scenes

- `src/scene/`: `file.rs` reads scene, tileset and font files by running them as Luau with nothing
  in scope and reading the plain values back, errors naming the node; `writer.rs` writes the
  canonical layout. The module docs are the formats' reference.
- `Scene::new` expands instances, applying overrides by writing the node back to values, setting
  the fields and reading it again, so overrides are checked as files are; then builds live nodes
  through `Assets`. `NodeId`s name their scene and have generations, so an id never reaches
  another scene's node or one added since its own was removed.
- Layout walks down from the root: anchors and stretch place nodes in their parent's rect, stacks
  and panels place their children and fit what they hold, and 3D views' children are placed in
  3D (`placement3`). `Scene::pose` applies `Clip`s, finding every track's node before changing any.
- Drawing nodes carry a `blend`, which `draw_tree` sets before each, and `draw_from` restores the
  canvas's after. Particles nodes are laid out as areas (their rect is where particles start, 0 by
  0 by default) and keep their emitter's state; scenes keep no time, so games call
  `advance_particles`, which lays emitters out in one walk down through the nodes holding them.
  Particle settings are read by the file reader for files and for Luau alike
  (`file::particle_settings`, through `plain`), so both take the same fields with the same errors.
  A particles node in a view holds an `Emitter::View`, a `Particles3d` placed by `transform_3d`.
- Scripts hold nodes as `lua::SceneNode`, an `Rc<RefCell<Scene>>` and a `NodeId`.

### Editor

- `crates/wingine-editor/`: an `Editor` `Game` whose `gui` is the whole interface, laid out like
  Godot's. It edits `SceneFile`s, never live scenes: a `Document` holds the file, its undo
  history of whole-file snapshots (a change lasts until a frame with no button held and no field
  focused, so a drag is one), the selection as a `NodePath`, and a preview `Scene` built through
  `AssetCache`, which rereads a file only when it changes. Painting tiles, and moving, turning or
  stretching a node, change the preview as well as the file rather than building it again, and a
  preview built again keeps its particles going. `edit.rs`, `clips.rs`, `layout.rs` and
  `instance.rs` are pure operations on files.
- The viewport renders the preview into a `GuiCanvas` and picks, paints tiles, resizes, and drags
  in 3D. The Animation panel keys what the clip it shows tracks. The Script screen checks scripts
  with luau-lsp (`lsp.rs`, with the engine's definitions). Play runs the editor's own executable
  with `--run`, watching the folder.
- A file changed on disk while it's open is read again unless it has unsaved changes, which put
  it in conflict: a bar over it offers to settle it (**Replace the File**, **Read It Again**,
  `disk::conflict_row`), and saving refuses until it is, looking at the file itself first, since
  the watcher may not have said yet that it changed. `disk.rs`'s `OnDisk<F>` is that for scenes
  and songs, by the text last read or written, then by what the text makes, so a file written
  out another way is no change; scripts and plugins' documents do the same over their own text
  and values. Everything the editor saves is written by `save::write_replacing`, whole to a new
  file that then takes the old one's place.
- It redraws on demand: threads (luau-lsp, the game played, the `Watcher`) wake it with a `Waker`.
  A rebuilt preview runs its particles a few seconds to show them; they animate, asking for frames,
  only while the selection holds a particles node (`Document::animate_particles`).
  Its tests (`crates/wingine-editor/tests/editor.rs`) click widgets by label; those that wait in
  real time run frames
  only when it wants them (`wait_for`), and `settle` checks it stops wanting them.
- Plugins (`plugins.rs`): a game's `.editor/<name>/plugin.luau`, found without running anything,
  run only once the folder is trusted (remembered in the editor's saves, under
  `save::EDITOR_IDENTITY`, which no game's `conf.luau` may claim; a debug build trusts the
  repository's examples, and a release, whose `CARGO_MANIFEST_DIR` is a path on the machine that
  built it, never does), each in a `runtime::PluginVm` (`src/runtime/plugin.rs`): the game VM's API with a
  `Lent` never lent, whose errors are `NoGame`, which the tables of what needs a running game turn
  into errors naming the function; a `require` rooted at the game's folder (`FsRequirer::rooted`);
  the `Ui` refusing what restyles egui's whole context; and an interrupt counting each call.
  Plugins load again when a Luau file other than their documents changes, or a document one of
  them required as a module (`PluginVm::required`, which their `require` records), which the
  project's watcher, or one of `.editor/` of their own (the project's skips names starting with
  `.`), says to look for. Documents and saves are written in `write_value`'s compact layout, scene
  files in their own. A plugin whose screen fails stops until it loads again, keeping its screens, which
  show why. Their documents (`plugin_documents.rs`) are `scene::Value`s, held by the editor
  through reloads, each with a `History`, and each screen keeps the order of the documents its
  changes were in, which its undo follows; a plugin reaches one through a `Handle` userdata.
  A file a plugin `opens` opens in a tab of its screen, kept in `Plugins` by the screen's key,
  `folder:id`, through reloads; a tab's own key, `folder:id:path`, is a screen of its own to
  documents, for undo, saving and conflicts.
- The Music screen (`music.rs`) edits `SongFile`s: a `SongDocument` (`song_document.rs`) holds
  one, what's selected in it by name, and the song it makes, made again only once the file
  changes. `history.rs`'s `History<S>`, undo of whole-file snapshots, is shared with `Document`.
  `songs.rs` holds the pure edits, which keep names in step as things are renamed. A song changed
  as it plays plays again from where it was once the change is made, and the screen asks for
  frames only while one plays (`MusicEditor::keep_playing`).

### Examples

In `examples/`. Each Luau game keeps its state in one global table named for it, which its
`.luaurc` names for luau-lsp; `examples/.luaurc` aliases `wingine` for all of them. Scripts
require the API as `local wg = require("@wingine")`. Scene files in the examples are in the
canonical layout, which each
game's tests check: after editing one, write it again with `SceneFile::write`.

- `rpg/`: a top-down RPG: maps are scenes over `world.tileset.luau`, conversations and events in
  `story.luau`, turn-based battles (tests replace `battle.roll`), a shop, a bag, saves after
  every event, a controls screen, and a title whose name is a bitmap font (`title.png`).
- `shmup/`: a bullet hell at 60 updates a second. Bullets go through one interface, in Luau
  (`bullets.luau`) and in the `danmaku` native library (`native-danmaku/`), which follows the Luau
  step for step in `f64`, so both produce the same bullets to the bit: change them together. Only
  the game's seed may feed `math.random`.
- `pong/`: Pong in Luau, with Luau tests and an icon; its match hash is pinned in `tests/pong.rs`.
- `garden/`, `orchard/`, `cellar/`, `course/`, `quarry/`, `bonfire/`, `lettering/`: a scene with
  2D physics seen from above, a rigged character, a 2.5D cellar whose candles smoke in 3D, a 3D
  course with physics and a figure the game poses by its clips, mixed, masked and bent, over a
  hidden node the world walks, a level seen from the side with 2D bodies (both with their run's hash
  pinned), a night of particles and blend modes with fireworks, whose fire's crackling is a stream
  worked out as it burns, and a type specimen of the
  engine's fonts.
- `bandstand/`: a rhythm game played to a song played live: layers faded in as the player keeps
  time, the chorus at the next bar after a long streak, quicker each verse, the lights flashing
  on the drums' notes and confetti at a marker. Presses are judged against beats counted from the
  song's events and its `position()`, the mixer's time rather than the game's. Its song is in the
  canonical layout, which its tests check: after editing it by hand, save it in the editor.
- `sprites.rs`, `shapes.rs`, `meshes.rs`, `gui.rs`: examples in Rust; `native-particles/` a native
  library that `tests/native.rs` builds. `meshes.rs` is the one with a skinned model, its
  scarecrows.
- Assets: art drawn for the examples is under the project's licenses; Kenney's packs are CC0 and
  Hack ships with its license. `models/props.blend` is the source of the Blender props: export
  again and copy them to `cellar/models` after changing it. Its scarecrow's armature is in two
  collections, its own and its hat's, so each exports with the bones. Build or save props in a Blender of
  their own (`blender --background --factory-startup --python ...`), and never write a `.blend`
  from a session holding someone's unsaved work.

### Tests, benches and docs

- `tests/`: a file per area (`runtime`, `scene`, `screenshots`, `simulation`, `testing`, `gui`,
  `export`, `native`) and per example game. Games' tests check their Luau state through
  `Simulation::eval` and `exec`, and run their own Luau tests through `runtime::testing::run`.
- `benches/` (`drawing`, `physics`, `scenes`, `scripts`, `music`): each file's module docs say
  what it measures. CI doesn't run them. Their numbers shift by a third with unrelated changes, and by a quarter between runs of one
  build, so run each a few times, and compare builds by running them in turn. A build started
  before an edit is newer than it, so touch the sources before rebuilding to measure.
- `docs/`: the user docs, restating the module docs for game authors, with `docs/api/` the API
  reference. Change the docs, the module docs and `wingine.d.luau` together; `docs/editor.md`
  follows the editor. Check docs' examples by running them headlessly.
- `README.md`: a screenshot of each example in `docs/screenshots/`, taken headlessly at 640x360
  (768x432 for `sprites`, 960x720 for `shmup`, 960x540 for `course` and `quarry`, 1280x720 for the
  editor with the garden open and its pond selected); retake them when an example changes how it
  looks. The shmup's numbers come from its stress test and benchmark, measured on a Ryzen 7 5800X
  with an RTX 3080; measure again on that machine after changes that could move them.

## Conventions

- Drawing coordinates are canvas pixels, origin top-left, `y` down. The canvas is the window's
  logical size (`Resolution::Window`), or a fixed size scaled up by whole numbers with bars
  (`Resolution::Fixed`, for pixel art), or by `Scaling::Fit` or `Stretch`, rendered at its
  size or `density` times it, for art finer than the canvas.
- `Canvas::set_camera` switches to world coordinates, applied on the CPU as quads are recorded,
  so switching costs nothing. Draw the world with a camera, then `set_camera(None)` for the HUD.
- Tiles are `[column, row]` (`[i32; 2]`), the map's top-left at the world origin. A `GridMover`
  occupies its destination from the start of a step, and asks a `blocked` closure where it may go.
- Text positions are the top-left of the first line, rounded to whole pixels; measured widths run
  to the edge of the ink, so centering is exact.
- `Color`s are sRGB, as authored; rendering and blending are linear, and textures are uploaded as
  sRGB. Textures are sampled nearest-neighbor, but for one loaded smooth
  (`TextureSettings::smooth`, `load_sprite_sheet`'s `smooth`), for painted art: filtered, with
  mipmaps the engine makes as it's loaded and again as it's written (`smooth_levels`), averaged
  in linear light by alpha, clear texels taking their neighbors' color, since the quad shader
  multiplies by alpha after sampling. egui shows a smooth texture through a smooth copy, each
  level rendered from the texture's own.
- Recording a quad runs for every sprite, so keep it free of math-library calls (`f32::round`,
  `powf` are calls on baseline x86-64, each costing as much as the rest of the quad). Measure
  changes to it with `cargo bench`.
- What runs for every mesh, placing its box (`placed_box`, `Affine3::apply`) and testing it, is
  written out axis by axis, not built with `[0, 1, 2].map`, which compiled to code several times
  slower, and `placed_box` is always inlined: called across modules, it wasn't, which cost as
  much again.
- Luau reaches game state only through registered functions, which share it through
  `Rc<RefCell<_>>`, so never hold a borrow while scripts run. A function that waits is a Rust
  function that starts the action plus Luau that `wait_until`s it's done.
- Script errors don't stop the game: a failing task stops and `update` returns the error to log.
- Volumes are linear (1 as recorded). Failing to play a sound effect logs a warning; loading and
  music return errors.
- Keys are physical, named for US QWERTY. Games bind named actions and query those. The mouse is
  in canvas pixels; `Camera::canvas_to_world` converts it. A captured mouse's motion is in the
  mouse's own units, which differ between mice and systems, so games scale it by a sensitivity.
- egui draws over the whole frame at the output's resolution, in logical window pixels. Tests find
  widgets by label, through the AccessKit tree simulations turn on, so give one whose label egui
  doesn't know a label of its own (`Response::widget_info`). egui sizes a new window or menu in its first frame and shows it in
  the next, so tests run frames before looking for them.
- wgpu and winit types stay `pub(crate)`. `wingine::lua` re-exports mlua and `wingine::gui` egui,
  whose types are their APIs. Engine types scripts use implement `FromLua`/`IntoLua` or
  `UserData` in `src/lua.rs`.
- The Luau runtime lends its functions the `Context` while the game loads, updates and lays out
  its interface, and the `Canvas` while it draws (`Lent`, `lent.context(...)`,
  `lent.canvas(...)`); called at other times, they fail with a Lua error. Each update runs
  `update(dt)` then resumes tasks; each frame runs its updates, then `gui(ui)`, then `draw()`.
  Presses last until an update has seen them. Conversions through mlua's `Value` cost more than
  drawing, so code that draws a lot passes colors as numbers.
- Luau resolves a global's fields named in a chunk when it loads, if the global exists then, so a
  chunk that changes a field and reads it back sees the old value. Games create their global table
  after requiring their modules, and tests read state back in a chunk of its own
  (`Simulation::eval`).
- Native libraries reach the engine only through the ABI, getting the same lent services scripts
  do. Hooks run in the order libraries are listed. Drawing many sprites goes through one
  `draw_sprites` call, since each call from Luau into a library costs far more than a sprite.
  Lists cross in one call too: arrays, whose values the library reads as arguments of the call at
  indices past the script's own (`ITEMS`), and buffers, whose bytes are copied, since mlua lends
  no pointer to them. A library says what its functions take, return and do as it registers them
  (`wingine-native` reads the types off each closure, `luau_type`), and `wingine definitions`
  writes a definitions file of it (`Library::definitions`), registering it without loading a
  game; classes are `declare extern type`s there, as the engine's own userdata are.
  Errors cross as strings (`set_error`, `Status::ERROR`), and panics never unwind into the engine.
  Change the ABI only by adding to the end of `Host` and bumping `ABI_MINOR`; anything else bumps
  `ABI_MAJOR`.

## Commands

```bash
cargo build
cargo test
cargo clippy --all-targets
cargo clippy -p wingine --no-default-features --all-targets
cargo fmt
cargo run -- examples/pong
cargo run -- --watch examples/pong
cargo run -- test examples/pong
cargo run --release -- export examples/pong target/export/pong
cargo run -- bake examples/bandstand/bandstand.song.luau target/bandstand.wav
cargo run --release -- examples/shmup
cargo run -p wingine-editor -- examples/garden
cargo run --example sprites
cargo build --release -p native-danmaku
cargo bench
web/build.sh --game examples/pong
```

The README's examples table lists how to run each example.

Run `cargo fmt` and `cargo clippy --all-targets` before considering a change finished, and keep
clippy clean without default features too. After changing code that differs on the web, lint it
there too, with `web/wasm-env.sh` sourced:
`cargo clippy -p wingine -p wingine-web -p wingine-player --lib --target wasm32-unknown-unknown`.
CI (`.github/workflows/ci.yml`) runs fmt, clippy with `-D warnings` with and without default
features and for the web, `web/build.sh`, and `cargo test` on Linux and Windows.
`release.yml` builds the runtime and editor for Windows and Linux (on the oldest Ubuntu runner,
for glibc; Windows links the C runtime statically), and a `v*` tag publishes them. Each night the
default branch has commits the last nightly wasn't built from, it builds its head and publishes a
prerelease tagged `nightly-<date>-<commit>`, deleting all but the last seven. Each archive
has `THIRD-PARTY-NOTICES.txt`, written by `cargo about` (pinned in `release.yml`) with `about.toml`
and `about.hbs`. It fails on a license `about.toml` doesn't accept, so a new dependency may need
its license added there; its clarifications match license files by checksum, which upgrading
those crates can change.

## Checking game behavior

Check how a game behaves headlessly instead of opening a window and driving it by hand:

- **Ad hoc:** write a script and run the game with `WINGINE_SCRIPT` pointing at it. The game
  runs without a window, follows the script's simulated input, and saves screenshots next to the
  script, then exits. The format is documented in `src/script.rs`:

  ```text
  screenshot shots/start.png
  hold Right 0.5s
  tap Up
  click 88 72
  wait 1s
  screenshot shots/after.png
  ```

  ```bash
  WINGINE_SCRIPT=path/to/check.txt cargo run -- examples/pong
  ```

  Mouse positions are canvas pixels; screenshots are window-sized, so with a fixed resolution
  divide screenshot coordinates by the scale (and subtract the bars) to aim a click.
  `benchmark 10s results.csv` renders every frame for that long and reports frame times; benchmark
  release builds, since Luau and the engine are far slower in debug.
- **As tests:** drive the game with `Simulation` and assert on its state, as
  `examples/sprites.rs` does; for a Luau game, use `eval` and `exec`, as `tests/pong.rs` does, or
  write its tests in Luau, in `*.test.luau` files that `cargo run -- test path/to/game` runs.
  Prefer this for anything worth keeping, so CI catches regressions.

Windowing itself (focus, minimizing, real resizes, DPI, capturing the mouse) still needs a real
window: a simulation only notes that the mouse is captured, and takes its motion from
`move_mouse_by`. Audio in these
runs is silent; `cargo test -- --ignored` runs a check that plays (muted) through the real sound
device.

To check Windows redraws, run `cargo run -- examples/pong`, press Space to serve, and
right-click the title bar while the ball is moving. Dismiss the menu with Escape and leave the
pointer still. The ball should move again immediately. Repeat with Alt+Space to open the menu.

## Screenshot tests

Rendering changes are covered by screenshot tests: each renders a scene with `Headless` and
compares it with a reference PNG in `tests/screenshots/` (`Image::compare`), allowing a
per-channel difference of 2 so references pass on any GPU. Add a test there when adding a drawing
feature.

- A mismatch writes the rendered frame and a diff (mismatched pixels in magenta) to
  `target/tmp/screenshots/`; CI uploads them, and the examples' `.test-output` folders, as an
  artifact.
- `UPDATE_SCREENSHOTS=1` creates or rewrites missing or mismatched references. Look at every
  changed PNG before committing it.
- Where a pixel's middle lands on the edge between two texels, GPUs pick either, so 2D scenes keep
  sprites on whole pixels at whole scales; `meshes_textured` lets a few pixels differ
  (`assert_screenshot_allowing`), since textures in perspective can't.
- CI runners have no GPU: Linux uses lavapipe (`mesa-vulkan-drivers`) and Windows uses WARP. To
  reproduce WARP on Windows: `WGPU_BACKEND=dx12 WGPU_ADAPTER_NAME="Microsoft Basic Render Driver"
  WGPU_DX12_COMPILER=fxc`. Always set `WGPU_DX12_COMPILER=fxc` on WARP: the Vulkan SDK's
  `dxcompiler.dll` crashes it if it's on `PATH`.
