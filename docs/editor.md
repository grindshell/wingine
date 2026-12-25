# The editor

The editor edits a game's [scenes](scenes.md): it shows them as the game draws them, and changes
their nodes with the mouse and the Inspector instead of by hand. It writes scene files back in
the canonical layout, so what it saves stays easy to read and diffs stay small. It edits the game's
scripts too, checking them against the engine's API as they're typed, and its songs. It's laid out like
[Godot](https://godotengine.org)'s editor, and is itself a game made with Wingine, drawing its
interface with [egui](https://github.com/emilk/egui).

![The editor with the garden open, its pond selected](screenshots/editor.png)

Run it from the repository with the game to edit:

```bash
cargo run -p wingine-editor -- examples/garden
```

Without a folder, it starts with a choice of the repository's examples, and **Project > Open
Folder…** opens any game.

## The layout

- **The top bar**: the **Scene**, **Edit**, **Project** and **Help** menus on the left; the main
  screens in the middle, the **2D** view of the
  open scene, the **Script** screen of the open scripts and the **Music** screen of the open songs,
  then any the game's [plugins](#plugins) add, marked 🔌; and **Play** and **Stop** on the right.
- **The Scene dock**, at the top left: the open scene's tree of nodes.
- **The FileSystem dock**, below it: the files in the game's folder, with its
  [plugins'](#plugins) in `.editor`, but no other whose name starts with `.`. Double-click a scene
  to open it, or drag it into the viewport or onto a node to place it there. Drag a model file,
  `.glb` or `.gltf`, into a [3D view](#3d-views) to add it. Double-click a song to
  [write it](#writing-songs), and any other Luau file to [edit it](#editing-scripts).
- **The Inspector**, on the right: every field of the selected node.
- **The bottom panel**: **Output**, with what the editor says and what a game played from it
  prints, **Tiles**, to [paint tilemaps](#painting-tiles) with, and **Animation**, to
  [animate rigs](#animating-rigs). Click a tab to show it, and click it again to hide the panel.
- **The middle**: in the 2D screen, a tab for each open scene, the viewport's toolbar, and the
  viewport; in the Script screen, the open scripts and the one being edited; in the Music screen,
  the open songs, and the one shown's instruments, arrangement and patterns. More tabs than fit
  across, of scenes, songs or a plugin screen's files, scroll sideways, by the mouse wheel too,
  and the row scrolls to the tab shown as it changes.

Drag the edges between them to resize them.

## The viewport

The viewport shows the open scene as the game draws it, laid out on the game's canvas: the size of
the [`resolution`](project-structure.md#resolution) in `conf.luau`, or of its window. A purple
rectangle outlines the canvas, and red and green lines are the scene's x and y axes through its
origin. A screen anchored to the canvas's edges is laid out as it is in the game, and can be
[previewed on canvases of other sizes](#laying-out-screens).

- **Pan** by dragging with the middle button, or with the left while holding Space.
- **Zoom** with the wheel, about the pointer. **Frame** shows the whole canvas again, and **1:1**
  shows a pixel of the scene for each of the screen's.
- **Select** a node by clicking it. What can be seen comes first, a 3D view's nodes before the
  view, then areas, stacks and the rectangles particles start in, then plain nodes and particles
  from a point near their origins, then tilemaps. Click again in the same place for the node under
  that one, and so on, round to the first.

The selected node is outlined in blue, with a cross at its origin. Text and tilemaps move with
their node but don't turn or stretch, and their outline shows that.

Particles show as they'd be once they've been going a few seconds, still. While a particles node
is selected, or a node holding one, or the scene itself, they move, as they would in the game.

## Changing nodes

The toolbar's tools, or their keys, decide what dragging in the viewport does:

| Tool | Key | Dragging |
|---|---|---|
| Select | Q | Selects the node under the pointer, and moves it; the selected node's handles resize it |
| Move | W | Moves the selected node, wherever the drag starts |
| Rotate | E | Turns the selected node about its origin |
| Scale | S | Stretches the selected node along its own axes; with Shift, evenly |

A node moves within its parent, so moving a node inside a turned parent changes its `x` and `y`
along the parent's axes. With **Snap** on, moving snaps `x` and `y` to the grid's spacing, turning
snaps to 15°, and stretching to tenths. Holding Shift snaps turning without it.

The **Inspector** shows the selected node's fields, as scene files name them:

- **Node**: whether it's `visible`, and its `tags`.
- **Transform**: `x` and `y`, `rotation` in degrees (scene files hold radians), `scale_x` and
  `scale_y`, and its `anchor`, if it has one. Drag a number to change it, or click it to type one.
- **Its kind's fields**: a sprite's sheet and cell (**Pick…** shows the sheet to click a cell
  in), its size, stretch, pivot, tint and blend mode; a rect's size, stretch, pivot, color and
  blend mode; text's text, font (**Built-in**, or one of the game's `*.font.luau` files), scale,
  wrap, alignment, pivot, color and blend mode; an area's size, stretch and pivot; a particles
  node's sprite, or squares, the rectangle particles start in, and every one of its
  [settings](api/graphics.md#particle-settings), its angles in degrees, and its colors and scales
  over a particle's life as lists, **+** adding one and **−** taking the last away, and in a 3D
  view, the box's depth in place of its stretch and pivot, a third number of its gravity, and
  what only [particles in a view](api/graphics.md#particles-in-a-3d-view) have, its look, a
  streak's length or a mesh's shape, whether it's lit and its glow, and its bounce; a stack's width
  and height, each its own or **fits** what it holds, its stretch, direction, gap, padding and
  pivot, and a panel's too, with its look: a fill's color and border, or a sprite's sheet, cell,
  slice and tint; a tilemap's tileset and size, which resizes its layers, and a tile layer's blend
  mode; an instance's scene,
  and the overrides it has, each of which selects the node it changes when clicked.
- **Props**: the node's data for the game. Add one by typing its name and choosing its kind of
  value; lists and tables hold more values.

Select the scene itself, at the top of the Scene dock, to change its sheets and props.

## Laying out screens

Screens, such as menus and HUDs, are laid out with [anchors](scenes.md#laying-out-screens): a node with an `anchor` is
placed from that point of its parent's rectangle, the canvas's for the nodes at the top of a scene,
so it stays in its corner or middle on a canvas of any size, and a node with a `stretch` grows and
shrinks with its parent.

- **Anchors**, in the toolbar, lays the selected node out in its parent by a preset, as Godot's do:
  into a corner, the middle of an edge or the middle, keeping its size, or stretched across its
  parent, along its top, middle or bottom, its left, middle or right, or all of it. The preset sets
  its `anchor`, a `pivot` at the same point of the node, and its size and `stretch`; `x` and `y`
  become the **margin** set below the presets, in from the parent's edges. Text lines up with the
  edge or middle it's put at, a stack or a panel by its anchor alone, keeping on fitting what it
  holds unless it's stretched across, and only sprites, rects, areas, stacks, panels, views and
  particles stretch. **No Anchor** takes the anchor away, leaving the node where it is.
- With the **Select** tool, a selected sprite, rect, area, stack, panel, view or particles node has
  handles on its
  edges and corners: drag one to resize the node, its other edges staying where they are. A sprite
  takes a size of its own the first time, and so does a stack or a panel, along the way it's
  resized.
- [Stacks and panels](scenes.md#stacks-and-panels) place the nodes inside them themselves, one
  after another: add nodes to one, or hide them, and the rest move along. Moving a node in a stack
  nudges it from where the stack puts it, and its anchor lines it up across the stack.
- The canvas's size, in the toolbar, previews the scene laid out on canvases of other sizes:
  common ones, or any typed in, or drag the purple handle on the canvas's bottom-right corner. A
  preview changes nothing in the scene; **The game's** goes back to the game's own.

## The Scene dock

- **➕** adds a node of a kind inside the selected one, and **⛓** places another scene file in
  it, an instance. Right-click a node for the same, and more.
- **Rename** a node by double-clicking it or pressing F2, then typing a name and pressing Enter.
  Escape keeps the old name. Clips' tracks follow a node that's renamed or moved.
- **Duplicate** a node with Ctrl+D, and **delete** it with Delete, which takes out the tracks of
  clips that pose it or nodes inside it.
- **Drag** a node onto another to move it inside it, onto the top edge of one to move it before it,
  or onto the bottom edge to move it after it. **Move Up** and **Move Down**, in its menu, change
  its place among its siblings: later nodes draw over earlier ones.

## Painting tiles

Select a tilemap's layer, in the Scene dock or with **Tiles** after selecting the tilemap, and the
**Tiles** panel shows the tiles of the map's tileset. Click one to paint with it; the viewport shows
it under the pointer, over a grid of the map's cells. Pressing in the viewport then paints the
layer, by the panel's tool:

| Tool | Pressing |
|---|---|
| Paint | Puts the tile in each cell dragged across |
| Rect | Fills the rectangle dragged out |
| Fill | Fills the cell clicked and the cells joined to it that hold the same tile |
| Pick | Chooses the tile in the cell clicked, then paints with it |

The right button empties cells instead, as **Erase** does with the left, and Control picks with any
tool. Each stroke is one change to undo. The editor keeps the layer's `legend` for you: a tile
painted for the first time gets a character, from its name where it can, and a character no cell
holds any more leaves it.

A selected tilemap, or a selected layer's, has handles on its right edge, its bottom edge and its
bottom-right corner: drag them to give it more or fewer columns and rows. Cells off the new edges
go, and new cells are empty.

## Instances and overrides

Drag a scene file from the FileSystem dock into the viewport to place it where it's dropped, as a
child of the selected node, or onto a node in the Scene dock to place it in that node. **⛓**, and
**Instance Child Scene** in a node's menu, place one too.

An instance in the Scene dock opens to show the nodes of the scene it places, in italics. Select
one to see it in the Inspector as the instance makes it, and change it there: the changes go into
the instance's `overrides`, as the scene file names them, and leave the scene it places alone.
Fields the overrides change are marked in blue, each with **⟲** to put it back as the scene has it,
and **Revert All** puts back every field. Changing a field back to the scene's value takes it out
of the overrides too. Props the overrides add can be removed, but those the scene has can only be
changed, since overrides change props one by one.

## 3D views

A [3D view](scenes.md#3d-views) shows its world in the viewport as the game draws it, through its
own camera: the editor has no camera of its own, so what you edit is what the game shows. Add one
with **➕**, as any node; it's laid out as an area, so the Anchors menu and its handles place and
size it.

- **➕** inside a view adds what views hold: a **mesh**, a **model** of one of the game's model
  files, a **billboard** of one of the scene's sheets, a **light**, **particles**, rising, or a
  plain **node**. Instances can go in views too, from **⛓** or dropped in, placed in 3D.
- **Dragging a model file** from the FileSystem dock into a view adds a model node showing it,
  where the ray under the pointer meets the ground. A scene file dropped in a view is placed there
  the same way. A scene holding what a view can't, such as sprites, isn't placed in one, nor a
  scene of meshes in the 2D scene, and Output says why.
- **Clicking** in a view selects what's under the pointer, by the boxes around what nodes show,
  the nearest first; clicking again in the same place reaches the next, as elsewhere. The
  selection's box is outlined.
- **A light** shows nothing to click, having no box: select it in the Scene dock. While it's
  selected, the viewport shows how far it reaches: three rings about a point light, and a spot
  light's cone, out to its rim.
- **The Move tool**, or the Select tool's drag, moves the selected node across the ground at its
  height, or holding Shift, up and down. The Rotate and Scale tools leave nodes in views alone;
  turn and stretch them in the Inspector.

The Inspector shows a node in a view by `x`, `y` and `z`, `yaw`, `pitch` and `roll` in degrees,
and its scale along each axis, with no rotation or anchor; a view's camera (where it is and looks,
which way is up, perspective with a field of view or orthographic with a height, and how near and
far it sees) and lighting, with **sun's shadows**, a checkbox that has its sun cast them, and then
how far they reach and how dark they are, and **highlights**, a checkbox that lets its light pass
white, and then how many times white it can be and the knee past which it eases toward white,
**fog**, a checkbox that gives it fog, and then the fog's color
and how far off it begins and is whole, and **sky**, a checkbox that gives it a sky of its fog's
color every way, and then the sky's zenith, horizon and ground and its band; a mesh's shape, its size, and a sprite of the scene's sheets to show,
and **tile**, a checkbox that repeats the sprite every world unit, and then how many world units
apart; a model's file; for both, a tint, **casts shadow**, whether it shades what's behind it from
lights with shadows, and **glow**, how much of its own colors it shows whatever lights it; a
billboard's sprite, size, tint and glow; and a light's color, range and energy,
with a checkbox that gives it a cone, making it a spot light, and then half the cone's angle, in
degrees, and its edge, **shadows**, whether the view's meshes and models in its way shade
what's behind them, and **bounds**, a checkbox that keeps it to a box, and then the box's least
corner and its most, in its parent's coordinates, which the viewport draws with its reach.
While the Animation panel shows a clip, **♦** keys a node's `z`, `yaw`,
`pitch`, `roll` and scale as it does `x` and `y`.

## Animating rigs

A scene's [clips](scenes.md#clips) animate its nodes, as a character's walk turns its limbs. The
**Animation** panel shows one at a time, chosen at its left; **New Clip** adds one a second long,
and **Rename Clip** and **Delete Clip** do what they say. Beside them are the clip's length, which
can't be shorter than its last key, and **Loop**, whether it starts over at its end.

While the panel shows, the clip poses the open scene in the viewport, as the game would at the
time its playhead is at, shown at the viewport's top right. Only the viewport is posed: the scene
file keeps its nodes as they were. Below the ruler of seconds, each of the clip's tracks is a row,
named for its node and property, with its keys along it: diamonds for numbers that move in a
straight line, squares for those that jump, and for visibility and cells.

- **Scrub** by clicking or dragging along the ruler or a row. **▶** plays the clip from the
  playhead, round and round if it loops, and **⏮** goes back to its start. With **Snap** on, the
  playhead and keys snap to the step beside it.
- **Click a key** to select it and move the playhead to it, and **drag** it to move it in time.
  Right-click it to delete it, or with the pointer over the panel, press Delete. Right-click a row
  to insert a key at that time, of the value the track has then.
- **Click a track's name** to select its node. A track whose node isn't in the scene is red.
  **linear** or **step** beside it switches how a number gets from key to key, and **🗑** removes
  the track.

Key nodes' properties from the Inspector. While the panel shows a clip, each property a clip can
change, `visible`, `x`, `y`, `rotation`, `scale` and a sprite's `cell`, or in a 3D view `z`,
`yaw`, `pitch` and `roll` too, and a billboard's or mesh's `cell`, has a **♦** beside it,
which puts a key of its value at the playhead, adding a track for it if the clip has none.
Properties the clip has tracks of are marked in yellow, and show as the clip poses them. Changing
one, in the Inspector or with the viewport's tools, keys it at the playhead: it changes the key
there, or adds one. Changing a property the clip has no track of changes the node itself, as it
does without a clip. The Inspector keys the scene's own nodes: to animate the nodes of a scene an
instance places, open that scene and give it clips of its own.

## Editing scripts

Double-click a script in the FileSystem dock to open it in the **Script** screen, which lists the
open scripts on its left and edits the one chosen. Its own **File** and **Edit** menus are along
its top: **File > New Script…** makes a script, at a path
in the game's folder, and opens it. Scripts are colored as Godot colors its own: keywords, names
of the engine's tables, functions called, strings, numbers and comments each in a color of their
own.

- **Enter** starts a line indented as the one before, and a level more after a line that opens a
  block, such as one ending in `then` or `do`.
- **Tab** indents by four spaces, or with lines selected, indents them all; **Shift+Tab** takes a
  level away.
- **Ctrl+Z** and **Ctrl+Y** undo and redo typing.
- **Ctrl+S** saves the script shown. Its name shows `*` while it has unsaved changes, and closing it
  or the editor asks first.
- A script changed on disk by another program is read again. One with unsaved changes is kept, and
  a bar over the script asks whether to **Replace the File** or **Read It Again**, as for
  [every file](#saving-undo-and-playing) open in the editor.

The status line under the script shows where the cursor is and how luau-lsp is doing.

### Checking scripts with luau-lsp

With [luau-lsp](https://github.com/JohnnyMorganz/luau-lsp), the Luau language server, installed
and on the `PATH` (or `WINGINE_LUAU_LSP` set to it), the editor checks scripts as they're typed,
against the engine's API:

- **Problems** are underlined, in red for errors and yellow for warnings, their line numbers are
  colored, and they're listed under the script; click one to go to it. **⛔ ⚠** in the status line
  shows and hides the list.
- **Resting the pointer** on a name shows what it is: its type, and for the engine's functions and
  types, their docs.
- **Typing** a name, or `.` or `:` after one, offers what could come next, narrowed as more is
  typed. **Up** and **Down** choose, **Enter** or **Tab** takes one, and **Escape** closes the list.
  **Ctrl+Space** offers them anywhere.
- **Typing `(`** in a call shows the function's parameters, the one the cursor is at underlined.

Without luau-lsp, scripts are edited all the same, unchecked, and Output says how to install it.
luau-lsp knows the engine from its definitions file,
[`src/runtime/wingine.d.luau`](../src/runtime/wingine.d.luau), which declares every table,
function and type scripts use, with their docs, and the module `require("@wingine")` returns as the
type `Wingine`. luau-lsp reads that module from a file, which the engine never runs,
[`src/runtime/wingine.luau`](../src/runtime/wingine.luau): it says only that it returns a
`Wingine`. The editor hands both to luau-lsp itself, aliasing the file as `wingine`.

A game whose modules share a global table, as the RPG's do with `rpg`, names it in a `.luaurc` in
its folder, so luau-lsp knows it, and lets `main.luau` set it:

```json
{
    "globals": ["rpg"],
    "lint": { "BuiltinGlobalWrite": false }
}
```

### Other editors

luau-lsp checks scripts the same way in other editors, such as VS Code with its
[Luau Language Server](https://marketplace.visualstudio.com/items?itemName=JohnnyMorganz.luau-lsp)
extension, given the engine's definitions file. In VS Code's settings for the game's folder,
`.vscode/settings.json`:

```json
{
    "luau-lsp.platform.type": "standard",
    "luau-lsp.sourcemap.enabled": false,
    "luau-lsp.types.definitionFiles": { "@wingine": "path/to/wingine/src/runtime/wingine.d.luau" }
}
```

And in the game's `.luaurc`, an alias of `wingine` to the engine's `wingine.luau`, or to a copy of
it, its path from the `.luaurc`'s folder, without `.luau`:

```json
{
    "aliases": { "wingine": "path/to/wingine/src/runtime/wingine" }
}
```

The engine never follows that alias: it answers `@wingine` itself.

The engine calls a game's `update` and `draw`, so luau-lsp would warn they're never used; the
editor turns that warning off, and a `.luaurc` can too, with `"FunctionUnused": false` in its
`lint`.

## Writing songs

Double-click a [song](music.md) in the FileSystem dock to open it in the **Music** screen, which
shows the open songs as tabs, under **File** and **Edit** menus of its own. **File > New Song…**
makes one, at a path in the game's folder: a
section of four bars that loops, with a track playing a square-wave lead in an empty pattern.

- **The transport**, along the top: **▶ Song** plays the song from its start, **▶ Section** from the
  selected section, and **⏹ Stop** stops it. Beside them are the song's tempo, meter and starting
  section, and while it plays, where it is. A song that can't play, such as one starting with a
  section it doesn't have, says why there.
- **Instruments**, on the left: **+** adds one and 🗑 deletes the selected one, unless a track plays
  it. Below are its name and every setting, with the shape of its envelope, and a keyboard of an
  octave that plays it.
- **The arrangement**, in the middle: the sections as columns, in the order they play, and the
  tracks as rows. Each cell picks the pattern the track plays in that section, or none. Click a
  section's name to select it and show its name, bars, the section that follows it, and its
  markers above the grid. Each track has its instrument, volume and pan, buttons to move it up and
  down, and **M** and **S** to mute and solo it while listening, which the file doesn't keep.
  **+ Track** and **+ Section** add them; a new section follows the last.
- **The piano roll**, at the bottom: the selected pattern's notes, a row for each pitch and a column
  for each step of the grid, the bars and beats marked. Click to add a note a step long, drag a
  note to move it, drag its right end to lengthen it, and right-click it, or select it and press
  Delete, to remove it. Each note plays as it's added or moved, on the instrument of a track that
  plays the pattern. **Snap** sets the grid's step, from a beat down to a sixteenth of one, thirds
  and sixths among them, and **Zoom** its
  width. While the song plays a section that plays the pattern, a line shows where it is.

Renaming an instrument, track, pattern or section renames it wherever the song names it. Changing a
song while it plays plays the changed song from where it was, once the change is made. **File >
Bake to WAV** renders the song once through to a WAV file beside it, as
[`wingine bake`](music.md#baking) does.

## Plugins

A game can carry plugins for the editor, which add screens of its own, for authoring what the
game is made of in ways the editor's screens don't: its items laid out as a table, say, or its
story as a map. Each is a folder in the game's `.editor` folder with a `plugin.luau`, which
returns what the plugin adds. The RPG has one,
[`examples/rpg/.editor/items/plugin.luau`](../examples/rpg/.editor/items/plugin.luau), whose
**🔌 Items** screen lists every kind of item from the game's own `items.luau`:

```lua
local items = require("../../items")

local function gui(ui: Ui, editor)
    ui:heading("Every Item")
    for name, item in items.kinds do
        ui:label(`{item.name}: {items.describe(name)}`)
    end
end

return {
    name = "Items",
    api = 1,
    screens = {
        items = { title = "Items", gui = gui },
    },
}
```

- **`name`** is what the editor calls the plugin, in Output.
- **`api`** is the version of the editor's plugin API it's written for, which is 1. A plugin for a
  newer one doesn't load, and Output says why.
- **`screens`** are main screens, by id, each with its `title` in the top bar and a `gui` that
  lays it out, called with the [`Ui`](api/gui.md) a game's `gui(ui)` gets, the `editor`, and the
  [document](#documents) of the file it shows, if it shows one. The screens show in the order of
  their ids.
- **`opens`** says which screen, by id, a file opens in when it's double-clicked in the
  FileSystem dock, by patterns of paths in the game's folder, `*` standing for any run of
  characters: `opens = { ["*.card.luau"] = "cards" }`. The file opens in a tab of the screen,
  whose `gui` is given its document; the screen as the top bar opens it shows no file, and its
  `gui` is given nil. Each tab keeps its own of what the interface keeps between frames, as how
  far it's scrolled. Where patterns of more than one screen match a file, the longest wins. The
  file's menu in the dock still opens it in the Script screen, **Open as a Script**, as one that
  isn't plain values needs to be.

What a plugin can ask of the editor is in `editor`: `editor.print(...)` writes a line to Output,
`editor.redraw()` asks for another frame, since the editor draws only when something changes,
so a screen that animates asks for each frame it wants, and `editor.open(path)` opens a file of
the game's as a document to edit.

### Documents

A document is a file of plain values, by its path in the game's folder: booleans, finite numbers,
strings, and tables that are lists or have strings for keys, read with nothing in scope, as a
scene file is, and written in the canonical layout saves are: a table on one line where it fits
in 100 columns, and an entry to a line where it doesn't, a table with strings for keys in their
order; and a string too long for its line in parts at its spaces, joined with `..`, a line each.
So writing a document gives the same text each time, and a change changes the lines it's on. The
editor holds one for each file, shared by every plugin, and keeps it as plugins load again,
unsaved changes and all. A file that isn't there yet is an empty table until it's saved.

```lua
local layout = editor.open(".editor/story/layout.luau")
local data = layout:data()
layout:change(function(data)
    data.camp = { x = 284, y = 367 }
end)
```

- **`doc:data()`** returns a copy of its values, so changing it changes nothing.
- **`doc:change(f)`** gives `f` a copy to change, and makes what `f` leaves, or returns, the
  document's, if `f` doesn't fail, what it made is plain values, and the plugin's check for the
  file finds nothing wrong. Otherwise the document stays as it was, Output says why, and `change`
  returns false.
- **`doc:save()`**, **`doc:is_dirty()`** and **`doc:path()`**.
- **Checks**: a plugin's `checks`, by the pattern of the paths they check, `*` standing for any
  run of characters, are given a document's data before each change the plugin makes to it, and
  return why it's wrong, or nil.

A change lasts until a frame with no button held and no field focused, as the editor's own do, so
a drag that changes a document every frame is one change. **Ctrl+Z** on a plugin's screen undoes
the last change made from it, in whichever document, and **Ctrl+Y** redoes it; each of its tabs
undoes its own. While a document the screen has opened or changed has unsaved changes, its button
in the top bar has a `*`, and **Ctrl+S** saves them, those of the tab shown; Play saves them, and
closing asks first. A file's tab has a `*` while its document has unsaved changes, and closing the
tab asks first too. The document stays open once its tab closes, as other screens may use it.

A document with no unsaved changes is read again when its file changes on disk. One with unsaved
changes is kept, and the screens that opened it show that its file changed, asking whether to
**Replace the File** or **Read It Again**, so neither is lost until the person chooses. Saving
doesn't choose for them.

Plugins run in the editor, not the game: export and the web build leave out every name starting
with `.`, so `.editor` never ships. Their files are in the FileSystem dock all the same, to open
in the Script screen, though the images, scenes and models in `.editor` aren't offered to scenes.
They don't run until the person trusts the game's folder, as a bar along the top asks, naming the
plugins' folders, the first time the folder is opened. The editor remembers the folders trusted,
in saves of its own that no game can claim the name of. An editor built from the repository
without optimizations, as `cargo run -p wingine-editor` builds it, trusts the repository's
examples without asking; a release asks for them as for any folder. Each plugin runs in a Luau VM
of its own, kept from the rest of the editor:

- **`require` and files stay in the game's folder.** A plugin requires the game's own modules, as
  the RPG's requires `items.luau`, but not one outside the folder, wherever links lead.
- **No running game.** The engine's API is all there, so the game's modules that require it still
  load, but what needs a running game fails when it's called, naming itself: loading and drawing
  graphics, audio, input, saves, picking folders and the window. Painting on a canvas works.
  Native libraries aren't loaded.
- **The `Ui`, less what restyles the editor.** `ui:set_theme`, `ui:set_fonts` and `ui:scale` given
  a factor fail, since they'd change the whole editor.
- **Limits.** A call into a plugin that runs too long, as one stuck in a loop would, is stopped,
  and so is a plugin that takes more than 256 MiB.

Plugins load again whenever a Luau file in the game's folder changes, `.editor` included, but for
their documents, so a plugin that reads the game's modules shows them as they're saved. A document
a plugin has required as a module too, as a screen of a game's story may require the story whose
files it edits, loads them again as it's saved. A plugin that fails to load, or whose
screen fails, stops, and Output and its screens say why, naming the file and line, until it loads
again. **Project > Read Files Again** loads every plugin again too.

## Saving, undo and playing

- **Ctrl+Z** undoes a change and **Ctrl+Y** (or Ctrl+Shift+Z) redoes it. A drag, or typing in a
  field, is one change. Undo selects what was selected before the change, and redo what was
  selected when it was undone.
- **Ctrl+S** saves the open scene, or in the Script or Music screen, the script or song shown. A
  tab shows `*` while
  its scene has unsaved changes, and closing it, the editor or the game asks first. What fails to
  save stays open, and Output says why.
- **F5**, or **Play**, saves every scene, script and song and plays the game in a window of its own, as
  `cargo run -- --watch path/to/game` would, so it
  [reloads](running-games.md#reloading-as-you-work) whenever a file changes: save a scene or a
  script while it plays and the game starts again with it. What it prints shows in Output. **F8**,
  or **Stop**, ends it.

The editor writes scene files in the [canonical layout](scenes.md#files-that-tools-write). A file
already in it changes only where the scene did, but
the layout has no comments: saving a scene written by hand drops its comments.

Each file is written whole to a new file that then takes the old one's place, so a save that stops
partway leaves the old file as it was.

The editor looks at the game's folder every second, and reads what's changed elsewhere, such as an
image, or a scene, script or song with no unsaved changes, without opening it again. One with
unsaved changes is left as it is: Output says its file changed, and a bar over it asks whether to
**Replace the File** or **Read It Again**, so neither is lost until the person chooses. Reading a
scene or a song again is a change **Ctrl+Z** undoes. Saving doesn't choose for them: it looks at
the file itself first, and writes over nothing that changed there. Until they choose, Play runs
the file as it is on disk.

The editor draws only when something changes: when it's used, when a clip plays, while what's
selected holds particles, while a song plays, when the game it's playing prints something, or when
luau-lsp has something to say. While nothing happens, it
waits, using next to no power.

## Shortcuts

| Keys | |
|---|---|
| Ctrl+S | Save the open scene, or the script or song shown |
| Ctrl+Z, Ctrl+Y | Undo, redo |
| Ctrl+Space | Offer what could be typed, in a script |
| Tab, Shift+Tab | Indent and unindent lines, in a script |
| Ctrl+D | Duplicate the selected node |
| Delete | Delete the selected node, or over the timeline, the selected key, or over the piano roll, the selected note |
| Escape | Select nothing |
| F2 | Rename the selected node |
| Q, W, E, S | The Select, Move, Rotate and Scale tools |
| F5, F8 | Play, stop |
| Right button, Ctrl+click | Erase, pick, while painting tiles |
| Middle drag, Space+drag | Pan the viewport |
| Wheel | Zoom the viewport |
