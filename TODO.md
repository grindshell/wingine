# TODO

What's left from the code review of November 2026, after the crash and hang fixes in `6376aff`
and the correctness fixes after them. Places are named by file and function, since line numbers
drift. Items marked (checked) were confirmed by reading the code; the rest were traced by a
reviewer but not checked again.

## Performance

The review's list is done. Two of its items were measured and left as they were, since the
changes it suggested measured no quicker. Measure any change to them with `cargo bench`
(`--bench drawing`, `physics`, `scenes` or `scripts`), as AGENTS.md asks, on the forge.

- [ ] **`Scene::pose`** was said to repeat work per track: texture handles cloned for every cell
  key, and each number track's transform worked out with libm. On the orchard's picker it takes
  about 45 ns a track (0.43-0.47 us a pose in `--bench scenes`), and checking only the cell set at
  `time` and updating each node once measured no quicker. Should posing ever show in a profile,
  finding each track's node by its path, every pose, is the likelier cost.
- [ ] **Native methods cost two callbacks.** A method call costs about 300 ns more than a function
  call (`--bench drawing`: 540-600 ns against 250-270), which is mlua calling `__index` on the
  object (`runtime/native.rs`). Keeping the class's method table in `NativeObject`, rather than
  looking it up, measured no quicker: the cost is the callback. mlua finds methods without one
  through `__namecall`, but only those its `UserData` registers, and a library's classes are only
  known as it registers. Making them as cheap as functions means objects of another make, such as
  a metatable for each class, which is a change to how scripts see them: ask first.

# Review of December 2026: what other games asked for

What's left from a review of the commits from `6602d79` to `0af0315`, made for Wastrone, Qwine
and Man Versus Mech, for whether each is general rather than shaped round the game that asked.
The editor's plugins were left out. Items marked (checked) were confirmed by reading the code.

## Shaped round one game

- [x] **A garment follows only a wearer with every one of its nodes** (checked).
  `Binding::stands` (`pose.rs`) places a node the wearer's skeleton has no node of its name for
  where its own file has it at rest, in the model: a cape's own bones, or a helmet parented to
  `head` in its file, stay standing as the wearer moves. Wastrone puts every garment's joint on
  its rig. Place such a node by its nearest matched ancestor, worked out once for each `onto`.
  Fixed: `Skeleton::onto` keeps, for each node the other lacks, the other's node of its nearest
  matched ancestor and where it stands from that at rest (`Onto::below`), and `stands` places it
  from there; one with none above it stays at rest.
- [x] **Only a file with a skin or an animation has a skeleton** (checked).
  `Context::load_model` makes none for a file of rigid nodes, so a turret, a door or Qwine's
  rigid rigs can't be posed, and Luau's `model:new_pose()` is nil. Give any file with nodes one.
  Fixed: every file with nodes has one, and each part a `Binding` by its node.
- [x] **Shortcut keys are read in the interface's pass.** `ui:key_presses` and `ui:key_name`
  hang off `Ui`, so a game reads presses in `gui` that it acts on in `update`, and parses saved
  bindings only in a pass: Wastrone works round it (`shortcuts.luau`). Tab now comes, since the
  presses are the keys the game hears (see below), so Wastrone's Tab from `input` can go.
  `input.key_presses()` and `input.key_name()`, kept by `Input`, would serve any game.
  Fixed: `Input::key_presses` keeps them for the update, without egui (`KeyPress`, named as
  egui names keys by the engine's own table), and `input.key_name` works anywhere; the `ui`
  methods are gone. A window names a key for what it types without modifiers
  (`key_without_modifiers`), so Shift and 1 is `"1"`, as simulations had it. The RPG's debug
  panel jumps between maps by Ctrl and a number.
- [x] **Widget options added a widget at a time.** `hover` is only on `button` and `progress`;
  `selected` is an option of `button` but an argument of `sprite_button`, which has no secondary
  click; and `on_secondary_click` is a callback, so one that calls its `ui` again fails to
  borrow it. One set of button options for both, `hover` on any widget, and `clicked,
  secondary_clicked` returned would make them one shape.
  Fixed: both buttons take `{ width, height, hover, selected }` (and a sprite button `tint`),
  and return `clicked, secondary_clicked, modifiers`; `ui:hover(text, fn)` shows text over
  anything. Games calling `sprite_button` with arguments in a row get an error saying so. The
  RPG's debug panel uses each.
- [x] **`set_spawn_size` is 3D's alone.** The 2D Luau emitter still starts its particles at a
  point after `set_position` or `set_rotation` (`lua.rs`), and has no setter.
  Fixed: `particles:set_spawn_size(width, height)`, a rect about the emitter that turns with
  it, which `set_position` and `set_rotation` keep (`Particles::area`). The bandstand's confetti
  flies from across its cannons' mouths.
- [x] **The sun's shadows are round `Camera3d::target`** (`View3d::sun_map`). A first-person
  camera, Qwine's, looks at a point a unit ahead, so half the map is behind the player and
  shadows end at the reach less one ahead. Say so in the docs, or let `SunShadows` take a middle.
  Shadows also end at a hard edge (`sun_lit`): a short fade would hide it without fog.
  Fixed: the docs say so, since how far the target is changes nothing a camera sees, so a
  first-person camera looks at a point half the reach ahead; and shadows fade over the last
  tenth of their reach (`SunShadows::FADE`).
- [x] **`ui:area` is placed in egui's points**, where games lay out in canvas pixels and
  `input.gui_covers` takes them: Wastrone works the scale out by hand, missing a fixed
  resolution's bars. `ui:to_canvas` and `ui:to_points`, or an area in canvas pixels.
  Fixed: `ui:to_canvas` and `ui:to_points`, by the screen's mapping `paint:bounds` uses. The
  RPG's debug bar keeps to the canvas's bottom edge by them.
- [ ] **A library's only test of sight is a billboard's** (checked). `MeshOptions::in_sight`'s
  docs (`native.md`) tell a library to leave out meshes with `Sight`, whose one test,
  `hides_billboard`, is of a flat quad: with a level camera it reaches nothing across the near
  and far sides, so a mesh whose middle is just past them but whose front shows is left out.
  mech-sweep tests its blocks that way. Move the engine's test of a placed box into
  `wingine-abi` (`Sight::hides_box`), have `sees_placed` call it, and document `in_sight` by it.
- [ ] **A library that leaves out what's out of sight loses its shadows from there.** The crowd
  in `MeshOptions`' docs is tested against the view's sight and casts shadows, so a body just off
  the screen under a low sun casts none into it. Say culling first is for draws that cast none,
  or give libraries the sight of what casts.
- [ ] **`MeshOptions` can't grow.** It's passed by pointer with no size, so each new option is
  another entry point (`draw_meshes`, `_glowing`, `_with`): Luau's `emission` and `blend` can't
  reach libraries. `BillboardOptions` (0.12: `draw_billboards_with`, for `in_sight`) is passed
  the same way.
- [x] **Game names in the engine's text.** "Qwine's row homes" in a test of `view3d.rs`; "tracers
  and the fallen of a crowd" in `native.md`; "a city's floor" in the README and `nav.md`.
  Fixed: a room in the test, rocks and pebbles in `native.md`, and ground kilometres across, or
  2400 by 1340 metres, in the README, `nav.md`, wingine-nav's docs and its bench.
- [ ] **What no example uses.** wingine-nav (its one user is Man Versus Mech), and the Luau
  features from Wastrone's patches: 3D's `set_spawn_size`, `emission`, `gui_covers` and a pose's
  `turn` and `shift` (the course's figure now turns its head with `turn`; `shift` is still
  unused; the RPG's debug panel now uses `ui:area`, `selected`, key presses and secondary
  clicks). AGENTS.md has
  each finished with a game or example that uses it. A second game would also want of
  wingine-nav boxes at an angle, a radius for each search and costs; Qwine's "Finding a way"
  needs storeys and Luau.
- [x] **A texture made of pixels can't be written again.** `create_texture` has no
  `write_texture`, as `write_mesh` is to meshes, so a minimap or fog of war redrawn each frame
  makes a texture and a bind group each frame. Fixed: `Context::write_texture`, keeping the last
  pixels written until a canvas renders, with egui's copies following; Luau's
  `graphics.new_texture` and `texture:write`, which it had no way to make a texture of pixels
  before; and the ABI's `write_sprite` (0.11). The RPG's debug panel shows a map of the level
  and who's on it, written each frame.
- [x] **Luau lacks a model's nodes and poses' copies.** `pose:placed` gives axes but draws take
  yaw, pitch and roll, so a gun in a hand is worked out by hand; there's no `model:node(name)`
  for a marker on a still model, no `pose:copy` (Wastrone mixes by 1) and no mask for `mix`, so
  an upper body's action can't lie over a walk. Fixed: draws take `axes`; `model:node` and
  `pose:placed` take where the model is drawn and how, and give the node there; `pose:copy`;
  and `pose:mix(other, amount, from)` mixes a node and those in it (`Pose::mix_from`). The
  course's figure uses each.
- [x] **A clip from another file copies its translations and scales**, so it stretches a body of
  other proportions to its own (`ModelClip` onto another skeleton, `pose.rs`). Move only by how
  far each is from the clip's skeleton at rest. Fixed in `Pose::sample`, which still copies a
  clip's values to the bit where the files have a node at rest alike.

## Correctness

- [x] **Copy, cut and paste never reach `ui:key_presses` in a window** (checked).
  egui-winit's `clipboard_shortcuts`, on by default, turns Ctrl+C, X and V, and Shift+Delete,
  Ctrl+Insert and Shift+Insert, into `Event::Copy`, `Cut` and `Paste` with no `Event::Key`, while
  `SimulatedInput::key` always sends the key: a game's tests pass, and the binding never fires.
  Fixed with the next: the window and simulations note each key the game hears
  (now `Input::press_key`), and `ui:key_presses` (now `input.key_presses`) reads those, not
  egui's events.
- [x] **`ui:key_presses` reports keys a text field took.** It asks whether a field has focus when
  it's called: a field that loses focus to Enter in the same pass, and Escape, which egui takes
  focus away for before any widget runs, are reported as shortcuts, though `input` never saw them.
  Fixed: the presses are those that reached `input`, decided as each arrived.
- [x] **A doorway a body fits through is on no whole way** (checked). `Ways::make` puts corners
  only the radius and the clearance out, so a gap between two boxes, grown by the radius, no
  wider than about twice the clearance has no corner in line with it: with radius 0.4 and
  clearance 0.6, `Ways::new` finds no way through a 1.2 wide doorway in a wall, which `by_region`
  finds through a door at its middle, as `nav.md` says they never differ. Between two corners
  nearer than that, neither corner stands at all. Fixed: such a gap has doorways in its middle
  (`Ways::doorways`), at each end of it, or one between the corners.
- [x] **`by_region` finds nothing from inside a box that covers its square.** The square has no
  corners or doors to start from, where `Ways::new`'s `first` passes over a box the start is in.
  The test leaves such starts out. Fixed: from inside a box, a search starts from the squares
  round it too (`Ways::seed`), and the test takes such starts.
- [x] **The sun's map clamps depth a corner at a time** (checked). `vs_sun` and `vs_posed_sun`
  (`shadow.wgsl`) move a corner nearer the sun than the map's box to its near side, which tilts
  a large triangle crossing it: a ceiling 100 across over the camera's target shades too deep,
  and the ground under it shows sunlit; at 200 across its middle is clipped and casts nothing.
  Clamp each pixel instead (`unclipped_depth`, where the GPU has it), or move the near side to
  the highest caster's box. Fixed: the vertex shaders put every corner inside the box and pass
  its depth on, and `fs_sun` writes each pixel's, clamped, which every GPU can.
- [x] **Blended draws of other modes all go before those blended normally** (checked).
  `MeshOrder::arrange_blended` draws every add, multiply and screen draw first, however far, so a
  spark in front of a see-through pane or a warning tile is drawn over by it. Order them all far
  to near together while a view has normal ones, runs of a kind kept where they're neighbours.
  Blended meshes also show both sides always, and are ordered by their transform's origin, not
  their placed box's middle; scene nodes can't blend. Fixed: the order, and blended meshes and
  models' parts are as far as the middles of their boxes, placed or posed. Both sides and scene
  nodes are as they were.
- [x] **A file is refused whole for one cubic spline or a skin over 256 joints** (checked).
  `model_file::read` fails a file that a game might only draw still. Blender exports bones that
  move nothing unless told not to, so rigs past 256 are common: keep only the joints some
  vertex is weighted to before counting, or index them by `u16`. Hermite sampling is short.
  Fixed: cubic splines are sampled as glTF's Hermite curves (`Track::tangents`), and a skin of
  more than 256 keeps the joints its vertices follow (`keep_followed`), failing only past 256
  of those, or for a mesh another skin binds too.
- [x] **`by_region` overflows on a tiny square or door.** `Ways::by_region` counts squares by a
  saturating cast and adds one, and doors in a `u32`, as `293b02e` fixed for cells: count them
  as `Area::cells` does, and cap them. Fixed: more than 2³² squares, or doors along a side,
  panic, saying how many (`ways::cut`).
- [x] **Posed parts are left out by boxes from before `write_mesh`.** `draw_part_posed` and the
  shadow maps' casters test a skinned part by its joints' boxes as loaded, where `draw_model`
  checks `Mesh::is_rewritten`. Fixed: a rewritten one has no box, so it's never left out and
  casts into every map.
- [x] **`ui:area` rises over windows when pressed.** It's an interactable `Order::Middle` layer,
  which egui moves to the top: a bar clicked under a dragged window comes over it. Fixed: it's
  on the background's order, over the panels and under every window; it came over them even
  unpressed, as egui raises a layer it first shows.
- [x] **`emission` is declared where it does nothing.** It's in `MeshOptions` in
  `wingine.d.luau`, which `ModelOptions` and `ModelPartOptions` take, so luau-lsp passes it on
  `draw_model` and `draw_model_part`, which ignore it. Fixed: they share `DrawOptions3d`, which
  `MeshOptions` adds `sprite` and `emission` to, and a model's draws refuse `emission` as they
  refuse `sprite`.
- [x] **Skinned normals turn by the joints' transform, not its inverse transpose** (`vs_posed`,
  `mesh.wgsl`), so a joint scaled unevenly lights wrongly. Fixed: by its cofactors, turned
  over for a mirroring joint.
- [x] **A view of only sky still renders its lights' shadow maps**, and its `FrameStats` say no
  lights or maps while `shadow_meshes` counts some (`view_uniform`, `Canvas::light_counts`).
  Fixed: it takes no lights or maps, the sun's included.
- [x] **A mesh both skinned and not** is moved by `model_file::rest_move` for its skin, and its
  unskinned part corrected by `back`, which posed draws and `posed_boxes` don't apply. Fixed:
  the part keeps it (`moved_back`), and its `Binding` places the mesh by it in the node.
- [x] **Smaller, in the definitions:** `RectMenu` sits under `Menu`'s doc comment in
  `wingine.d.luau`; `Model::joints` gives `""` for an unnamed joint, where the definitions say
  named. Fixed: each has its own, and unnamed joints are left out.
- [x] **Smaller:** `rest_move`'s tolerance is absolute; a garment on more than 8 wearers a frame
  matches names again each draw (`MATCHES_KEPT`). Fixed: the tolerance is relative to the
  numbers, and a skeleton keeps its matches with every skeleton still kept.
- [x] **Smaller, in wingine-nav:** `Obstacles::walk` adds its crossings up in `f32`, which drifts
  past its slack on fields thousands of cells across; `Bodies::near` with a negative radius
  panics listed by cell and answers listed by row; an `Area` whose `min` is past its `max`
  underflows `Bodies` and `Obstacles`; `Ways::update` knows an index only by its version. Fixed:
  the walk sums in `f64` (100,000 cells across, it reached the way's end 98 cells early, and
  asked none after); less than nothing, or not a number, has none near; such bounds and boxes
  are refused; and an index has an identity, a clone's its own, by which `Ways` knows another
  and makes its ways again whole.
