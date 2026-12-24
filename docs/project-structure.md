# Project structure

A game is a folder. The engine runs its `main.luau`, reads its settings from `conf.luau`, loads
files from it by their paths relative to the folder, and loads native libraries from its `native`
folder:

```text
my-game/
├── main.luau          the game's script: the only file a game needs
├── conf.luau          settings: the window, the resolution, the update rate, native libraries
├── player.luau        modules that main.luau requires
├── enemies/
│   └── bat.luau
├── level.scene.luau   scenes, laid out as data (see Scenes)
├── player.test.luau   tests, which `wingine test` runs (see Running games)
├── sprites.png        images, sounds and music, wherever the game likes
├── fonts/
│   ├── title.font.luau   a font: a bitmap font's glyphs in a PNG, or a TrueType font at a size
│   ├── title.png
│   └── Body.ttf
├── sounds/
│   ├── jump.wav
│   └── music.ogg
└── native/            native libraries, built for each platform the game runs on
    ├── particles.dll          Windows
    ├── libparticles.so        Linux
    └── libparticles.dylib     macOS
```

The folder's name is the window's title, unless `conf.luau` gives one. What the game
[saves](api/save.md) is kept elsewhere, in a folder of the game's own among the player's
applications' data. A game reaches the player's own files only in folders the player picks, with
[`files`](api/files.md).

A game is whole in its folder. Every path a script or a scene gives to load a file is from the
game's folder, and one that leads out of it fails: a path from a root, a drive or a server
(`/sounds/jump.wav`, `C:\sounds\jump.wav`, `\\server\sounds\jump.wav`), or one whose `..` climbs
out (`../shared/jump.wav`). A `..` that stays inside is fine. The files a font file or a `.gltf`
names are in its own folder the same way: beside it, or in folders beside it.

## `main.luau`

`main.luau` is the game. The engine runs it in three parts, and a fourth if the game has an
interface:

1. **Its top level runs once**, when the window and GPU are ready, to set the game up: require
   modules, load sprites and sounds, bind keys to actions, build maps, start music, and start any
   tasks.
2. **`update(dt)` runs every frame** with `dt`, the seconds since the frame before, to move the
   game on. (With an [update rate](#update_rate), it runs at that rate instead.)
3. **`gui(ui)` runs every frame**, after the frame's updates, to lay out an interface over the
   game, such as a window of debug tools: see [`gui`](api/gui.md).
4. **`draw()` runs every frame**, after the frame's updates, to draw the game as it now is.

`update`, `gui` and `draw` are global functions the script defines. All are optional: a game that
only draws needs no `update`, and most games need no `gui`. A game that wants to ask before its
window closes defines a fifth, [`close_requested`](api/globals.md#close_requested), which the
engine calls when the player presses the close button, and one that carries on where it was as it
[reloads](running-games.md#reloading-as-you-work) defines [`reloading`](api/globals.md#reloading).

```lua
local wg = require("@wingine")
local player = require("./player")

local sheet = wg.graphics.load_sprite_sheet("sprites.png", 16, 16)
local jump = wg.audio.load("sounds/jump.wav")

wg.input.bind("jump", { "Space", "W", "Up" })
wg.audio.play_music("sounds/music.ogg")

function update(dt: number)
    if wg.input.pressed("jump") and player.on_ground() then
        player.jump()
        wg.audio.play(jump)
    end
    player.update(dt)
end

function draw()
    wg.graphics.clear("#1d232b")
    player.draw(sheet)
end
```

### A frame

Each frame, the engine:

1. Runs the hooks of native libraries that go before `update`.
2. Calls `update(dt)`.
3. Resumes the tasks that are waiting (see [Tasks](#tasks)), each with the same `dt`.
4. Runs the hooks of native libraries that go after `update`.
5. Calls `gui(ui)`, if the game has one.
6. Clears the canvas to black, with no camera set.
7. Runs the hooks that go before `draw`, calls `draw()`, then runs the hooks after `draw`.
8. Shows the frame, with the interface over it.

With an update rate, steps 1 to 4 run as many times as the frame's time holds, possibly none,
before the frame draws.

A key pressed or released between frames counts as pressed or released in the next update, and
only that one: `input.pressed` is true for one update per press, however many frames pass. A key
tapped and let go between two updates counts as both pressed and released.

### What works when

The engine lends scripts its services at the times they make sense, and a function used at
another time raises an error saying so. In short:

| | Top level | `update` and tasks | `gui` | `draw` |
|---|:---:|:---:|:---:|:---:|
| Drawing: `graphics.clear`, `graphics.draw_*`, `graphics.fill_*`, `graphics.outline_*`, `graphics.set_camera`, `graphics.set_blend` and `graphics.begin_3d` | | | | ✓ |
| Input, playing sound, `window`, and loading sprite sheets, fonts, models, meshes and scenes | ✓ | ✓ | ✓ | |
| Waiting: `wait`, `wait_until`, and picking a folder, `files.pick_folder` | | tasks only | | |
| Most of the rest, such as `graphics.size`, `graphics.color`, `tilemap`, `grid` and `save` | ✓ | ✓ | ✓ | ✓ |

[When functions work](api/README.md#when-functions-work) says which each function is.

So read input and change the game's state in `update`, and only draw in `draw`. By the time `gui`
runs, the frame's updates have seen its key presses, so `input.pressed` is false there.
`close_requested` and `reloading`, which run between frames, can use what `update` can.

### Tasks

Some things take longer than a frame: a cutscene, an enemy's attack pattern, a door that opens,
waits, then closes. A task is a function that runs alongside the game and can wait, so these read
as a list of steps:

```lua
local function blink_warning()
    for _ = 1, 3 do
        warning_visible = true
        wg.wait(0.25)
        warning_visible = false
        wg.wait(0.25)
    end
end

wg.spawn(blink_warning)
```

`spawn(f, ...)` starts `f(...)` as a task, which runs straight away until it first waits.
`wait(seconds)` pauses it for that long in game time, and `wait_until(condition)` until
`condition()` returns true. The engine resumes waiting tasks every update, after `update`. A task
that raises an error stops, logging the error, and the game and other tasks carry on.

`update` and `draw` themselves can't wait: they must return each frame. [Built-ins](api/globals.md)
documents the task functions.

### Modules

`require` loads another script by its path relative to the script that requires it, without the
`.luau`:

```lua
-- main.luau
local player = require("./player")
local bat = require("./enemies/bat")
```

```lua
-- player.luau
local player = { x = 0, y = 0 }

function player.update(dt: number)
    -- ...
end

return player
```

A module runs once, the first time it's required, and `require` returns what it returns. Modules
see the game's globals, as `main.luau` does. `main.luau` can require `conf.luau` too, to read the
game's settings, such as its resolution.

Modules are in the game's folder: `require` fails for one outside it, whether `..`, an alias in
the game's `.luaurc` or a link leads there, and a `.luaurc` above the folder isn't read. Scripts
are text, and a file of compiled Luau bytecode isn't loaded.

The engine's API is a module too, which isn't a file: every script that uses it requires it,
`local wg = require("@wingine")`, and calls `wg.graphics.draw_text`, `wg.input.held` and the rest
through it. None of it is a global. See [the API reference](api/README.md).

### Globals and the sandbox

Scripts run in Luau's sandbox, which reads and writes no files: the engine reads the game's own
for it, writes its [saves](api/save.md), and reaches the player's only in folders the player
picks, through [`files`](api/files.md). The standard library (`math`, `string`, `table` and the rest) and
the engine's module and its tables are read-only, so a script can't add to them or replace their
functions. Globals a script defines, such as `update`, are seen by every script loaded after it.

One consequence of the sandbox surprises people. Luau assumes that, in a sandbox, globals don't
change under a script, so when a script loads, it looks up each `global.field` and
`global.field.field` the script names, if that global exists by then, and the script sees those
values from then on, however the fields change:

```lua
-- main.luau
state = { score = 0 }
local hud = require("./hud") -- loads after `state` exists
```

```lua
-- hud.luau
local wg = require("@wingine")
local hud = {}

function hud.draw()
    -- Always "0": `state.score` was looked up when hud.luau loaded.
    wg.graphics.draw_text(wg.graphics.default_font(), tostring(state.score), 4, 4, "#ffffff")
end

return hud
```

A global that didn't exist yet when the script loaded is looked up each time, so `main.luau`
sees the changes to globals it creates itself, and so do modules it required before creating
them. So:

- Prefer locals and module tables to globals for the game's state: a module that returns a
  table, `local state = require("./state")`, shares it with every script that requires it.
- If the game keeps its state in a global table, create it in `main.luau` after requiring every
  module, as the examples' `pong`, `rpg` and `shmup` tables are.

### Errors

An error while the game loads, at the top level of `main.luau` or in a module it requires, closes
the window and prints the error. An error in `update` or `draw` stops the
game and shows the error in the window, with the script's name and line. An error in a task stops
that task only. [Running games](running-games.md#errors-and-output) has more.

## `conf.luau`

`conf.luau` is optional, and returns a table of settings. Every setting is optional, and a setting
the engine doesn't know is an error, so a misspelling doesn't go unnoticed:

```lua
return {
    title = "My Game",
    icon = "icon.png",
    width = 1280,
    height = 720,
    resizable = true,
    fullscreen = "borderless",
    resolution = { width = 320, height = 180 },
    scaling = "fit",
    density = 2,
    vsync = true,
    update_rate = 60,
    debug_key = "F3",
    identity = "my-game",
    libraries = { "particles", { name = "danmaku", optional = true } },
}
```

The engine reads it before the game starts, in a sandbox of its own: the engine's tables aren't
there, so `conf.luau` holds plain values. It can work them out with Luau's own libraries, such as
`math`, but it can't `require`, and it's stopped if it loops for long or takes more than 256 MiB
of memory, since the editor reads it as soon as it opens a game's folder.

### `title`

The window's title. By default, the name of the game's folder.

### `icon`

The path, from the game's folder, of a square PNG the window shows in its title bar and taskbar
button, such as pixel art 16, 32 or 48 pixels across. By default, the system's own.

Systems show icons at sizes of their own, so the engine scales an icon up by the largest whole
number that keeps it within 256 pixels, and pixel art stays crisp as the system shrinks it to
fit. A game [exported](running-games.md#shipping-a-game) on Windows shows it on its executable too,
in Explorer and in shortcuts to it.

Windows and Linux's X11 show windows' icons. Wayland and macOS show an application's icon rather
than its window's, so a game there shows the system's, and on the web, the page's.

### `width` and `height`

The window's size when it opens, in logical pixels: on a display scaled to 150%, a window 1280
logical pixels wide is 1920 physical pixels wide. By default, 1280 by 720.

### `resizable`

Whether the player can resize the window. By default, `true`.

### `fullscreen`

Whether the window opens covering the screen: `"borderless"`, a window without borders as big as
the screen, or `"exclusive"`, the screen given over to the game at a video mode of its own. By
default, `false`, a window of its `width` and `height`. The game changes it as it plays with
[`window.set_fullscreen`](api/window.md#windowset_fullscreen), which
[Covering the screen](api/window.md#covering-the-screen) tells more of.

### `resolution`

The size of the canvas the game draws on, as `{ width = ..., height = ... }`.

Without it, the canvas is the window's size in logical pixels, and it changes size when the
window does: call `graphics.size()` for its size this frame, and lay the game out to fit.

With it, the canvas is always that size, and the engine scales it to the window as
[`scaling`](#scaling) says: by default, up by the largest whole number that fits, filling the
space left over with black bars. A 320x180 canvas fills a 1280x720 window four times over, and
1920x1080 six times over. This is the choice for pixel art: pixels stay square and crisp, and
every player sees the same area. A window smaller than the canvas shows it scaled down to fit.

### `scaling`

How a fixed [`resolution`](#resolution) fills the window, and the screen when the window covers
it: `"whole"`, the default, by the largest whole number that fits, with black bars; `"fit"`, as
large as fits keeping its shape, by fractions too; or `"stretch"`, filling it both ways, its
texels no longer square:

```lua
return { resolution = { width = 320, height = 180 }, scaling = "fit" }
```

It's an error without a fixed resolution, since the canvas is then the window. The game changes it
as it plays with [`window.set_scaling`](api/window.md#windowset_scaling), and
[Scaling a fixed resolution](api/window.md#scaling-a-fixed-resolution) says how each fills
screens of different shapes.

### `density`

How finely a fixed [`resolution`](#resolution) renders: each of its canvas pixels is `density`
pixels across, before the canvas is scaled to the window as [`scaling`](#scaling) says. By
default, 1, the canvas's own size. A whole number of at least 1:

```lua
return { resolution = { width = 320, height = 180 }, density = 2 }
```

The canvas stays the resolution's size, and the game draws in its pixels, as the mouse's position
is: what it draws a whole number of canvas pixels wide looks as it does at 1. But it renders at
`density` times that size, 640x360 at 2, so a sprite drawn smaller than its texels keeps them: a
64x64 sprite drawn 32x32 shows every one, where at 1 it shows a quarter of them. That's art drawn
finer than the canvas, such as characters with twice the detail of the tiles they stand on, or a
game moving from coarse art to finer art a sprite at a time.

What it renders is scaled to the window by the canvas's scale over the density, which is whole
only where the canvas's scale is a multiple of it. At 2, a 640x360 canvas renders at 1280x720,
which a 2560x1440 screen shows twice over, but a 1920x1080 screen one and a half times, so art
drawn finer than the canvas looks uneven there, its texels 1 and 2 pixels wide by turns, as
[`"fit"`](#scaling) makes them. It's an error without a fixed resolution, since the canvas is then
the window, which renders at the screen's own pixels.

### `vsync`

Whether frames wait for the display to refresh before the next starts. By default, `true`, which
keeps frames in step with the display and saves power. Turned off, frames come as fast as the game
makes them, which shows how long a frame really takes: see
[Measuring performance](running-games.md#measuring-performance).

### `update_rate`

How many times a second the game updates, each time by the same `dt`. By default, there's no
rate: the game updates once a frame, by however long the frame took.

```lua
return { update_rate = 60 }
```

With a rate, the game plays the same at any frame rate: on a 144 Hz display, most frames run no
update, and if a frame takes long, the next runs two. Games that must play exactly the same every
time, such as those that replay inputs or count in frames, want a rate. So do games whose physics
behaves differently with different steps. Each update gets `dt = 1 / update_rate`.

A frame never updates for more than a quarter of a second, so a stall, such as dragging the
window, doesn't make the game leap forward.

### `debug_key`

A key, named as [`input.bind`](api/input.md) names keys, that shows and hides the engine's window
of how long frames take: updating, drawing and rendering, a graph of the last two seconds, how many
quads and draw calls the frame took, the canvas's size and the GPU. By default, there's no such key.
The game never sees the key, so pick one it doesn't use:

```lua
return { debug_key = "F3" }
```

[Measuring performance](running-games.md#measuring-performance) says what the numbers mean.

### `identity`

The name of the folder the game's [saves](api/save.md) are kept in, such as `"my-game"`, of
letters, digits, `_` and `-`, but not a name Windows keeps for a device, such as `con`, nor
`wingine-editor`, where the editor keeps what it remembers. By default,
the name of the game's folder, with `_` in place of anything else. Games that save should give one, so that renaming the game's folder, or another
game whose folder has the same name, doesn't change which saves it finds:

```lua
return { identity = "wingine-rpg" }
```

An identity is a name, not a secret: two games that give the same one share their saves, and the
folders their player [picked](api/files.md) for either.

[`save`](api/save.md#where-saves-are-kept) says where the folder is on each system.

### `libraries`

The native libraries the game loads, in order, from its `native` folder. Each entry is a
library's name, or a table with its `name` and whether it's `optional`:

```lua
return {
    libraries = {
        "particles",
        { name = "danmaku", optional = true },
    },
}
```

See the next section.

## Native libraries

A native library is compiled code, written in Rust, that the engine loads when the game starts. It
adds a global table of functions and objects for the game's scripts, and can run code before and
after each `update` and `draw`. [Native libraries](native-libraries.md) explains them, and the
[native library quick start](native-quick-start.md) builds one.

A game lists the libraries it loads in `conf.luau`, and keeps them in its `native` folder, each
named as its platform names libraries:

| Platform | `particles` is |
|---|---|
| Windows | `native/particles.dll` |
| Linux | `native/libparticles.so` |
| macOS | `native/libparticles.dylib` |

So a game that runs everywhere ships each library three times, built on each platform. Names may
hold letters, digits, `_` and `-`, and can't be a name Windows keeps for a device, such as `con`,
`nul` or `com1`, on any system. [How a game loads one](native-libraries.md#how-a-game-loads-one)
says when they load, and what happens when one is missing.

Unlike scripts, native libraries aren't sandboxed: a game that loads one runs it with the
player's full permissions. Only load libraries you trust.
