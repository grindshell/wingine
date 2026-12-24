# Built-ins

The functions a game defines for the engine to call, the engine's built-in functions, and Luau's
`print` and `require`. The game's functions and Luau's are globals; the engine's are in the module
`require("@wingine")` returns, with the rest of its API, and the examples call them through it, as
`wg.spawn`. See [Project structure](../project-structure.md#mainluau) for how a game runs.

## The game's functions

An error in `update`, `gui`, `draw` or `close_requested` stops the game and shows the error in the
window. A stopped game's window closes when asked.

### `update`

```lua
function update(dt: number)
```

Defined by the game, and called by the engine to move the game on: once a frame with `dt`, the
seconds since the frame before, or with an [update rate](../project-structure.md#update_rate),
that many times a second, each time with `dt = 1 / update_rate`. A frame never updates for more
than a quarter of a second, however long it took.

Read input, move things, and play sounds here. Optional.

### `gui`

```lua
function gui(ui: Ui)
```

Defined by the game, and called by the engine once a frame, after the frame's updates and before
`draw`, to lay out an interface over the game with `ui`, such as a window of debug tools. See
[`gui`](gui.md). Optional, and most games have none.

### `draw`

```lua
function draw()
```

Defined by the game, and called by the engine once a frame, after the frame's updates, to draw
the game. The canvas starts each frame cleared to black, with no camera set. Drawing functions
work only here. Optional.

### `close_requested`

```lua
function close_requested(): boolean?
```

Defined by the game, and called by the engine when the player presses the window's close button.
The window closes unless it returns `false`, as a game does to ask the player first, then calling
[`window.quit`](window.md#windowquit) once they've answered. What works in `update` works here too.
Optional: without it, the close button closes the window.

### `reloading`

```lua
function reloading(): any
```

Defined by the game, and called by the engine just before the game
[reloads](../running-games.md#reloading-as-you-work), as it does when it's run with `--watch` and
a file in its folder changes. What it returns, plain data as [`save.write`](save.md#savewrite)
takes, the reloaded game gets from [`window.reloaded`](window.md#windowreloaded), so it can carry
on where it was. What works in `update` works here too, and it's called even when an error has
stopped the game, so a fix doesn't lose the game's state. Optional: without it, or if it returns
nil, the game reloads as it starts.

```lua
function reloading()
    return { level = level.name, x = player.x, y = player.y, coins = coins }
end
```

An error in `reloading`, or data that isn't plain, such as a function, is logged, and the game
reloads keeping nothing.

## Tasks

A task is a function that runs alongside the game across many frames, pausing with `wait` or
`wait_until`. The engine resumes waiting tasks every update, after `update`, in the order they
started. `wait` and `wait_until` work only in tasks: called from `update`, `draw` or the top level
of a script, they raise an error, since those must run to the end.

### `spawn`

```lua
wg.spawn(f: (...any) -> (), ...: any)
```

Starts `f(...)` as a task, running it right away until it first waits or finishes, then returns.
From then on, the engine resumes it every update until it finishes.

A task that raises an error stops, and the error is logged. The script that spawned it, and every
other task, carries on.

```lua
local function patrol(guard)
    while true do
        guard.x += 16
        wg.wait(1)
        guard.x -= 16
        wg.wait(1)
    end
end

wg.spawn(patrol, guards[1])
wg.spawn(patrol, guards[2])
```

A task can't be stopped from outside. To stop one, have it check a flag and return.

### `wait`

```lua
wg.wait(seconds: number?)
```

Pauses the task for `seconds` of game time, then carries on. Without `seconds`, it waits for the
next update. Waits are counted in updates, so a task waits a whole number of them: at 60 updates
a second, `wait(0.5)` waits 30 updates. The engine counts the time, and the task doesn't run
again until it's up, so thousands of tasks can wait at once for next to nothing. A time that
isn't a number fails the task with an error, `nan` (which Luau counts as a number) among them,
since a wait on `nan` would never be over.

### `wait_until`

```lua
wg.wait_until(condition: () -> boolean)
```

Pauses the task until `condition()` returns true, checking once each update. If it's true already,
the task carries on at once.

```lua
-- Shows a message until the player dismisses it.
local function show(text: string)
    message = text
    -- A press lasts the whole update, so without this, the press that dismissed the message
    -- before would dismiss this one too.
    wg.wait()
    wg.wait_until(function()
        return wg.input.pressed("confirm")
    end)
    message = nil
end

wg.spawn(function()
    show("The door is locked.")
    show("Maybe there's a key somewhere.")
end)
```

## Other built-ins

### `print`

```lua
print(...: any)
```

Logs its arguments, converted to strings and separated by tabs, as a line on standard error
tagged `lua`:

```text
[INFO lua] score	1200	nil
```

Run with [`--log`](../running-games.md#errors-and-output), the line goes to the file it names
instead, untagged.

### `require`

```lua
require(path: string): any
```

Runs the script at `path`, relative to the script calling `require`, and returns what it returns.
Leave out the `.luau`, and start the path with `./` or `../`:

```lua
local player = require("./player") -- player.luau, next to this script
local bat = require("./enemies/bat") -- enemies/bat.luau
local util = require("../util") -- util.luau, in the folder above
```

A script runs once, the first time it's required; requiring it again returns the same value.
`main.luau` can require `conf.luau` to read the game's settings.

A module is a file of Luau text in the game's folder. `require` fails for one outside the folder,
whether `..`, an alias in the game's `.luaurc` or a link leads there, saying it's outside the
game's folder, and for a file of compiled bytecode. A `.luaurc` above the game's folder isn't
read.

`require("@wingine")` is the engine's API, the one module that isn't a file, and every script that
requires it gets the same table:

```lua
local wg = require("@wingine")
```

The engine answers `@wingine` before it looks at any `.luaurc`, so an alias of that name in one,
which a game gives its language server (see [the editor](../editor.md#checking-scripts-with-luau-lsp)),
is never followed.

### `approach`

```lua
wg.approach(value: number, target: number, step: number): number
```

Returns `value` moved toward `target` by `step`, 0 or more, but no further than `target`, so a
speed eases toward another a frame at a time and settles on it exactly:

```lua
-- Speeds up toward a run, and slows to a stop on letting go.
local target = if wg.input.held("right") then RUN_SPEED else 0
player.vx = wg.approach(player.vx, target, ACCELERATION * dt)
```

It's written in Luau, so calling it costs what calling a script's own function does. Functions of
rectangles are in [`rect`](rect.md).

### `arguments`

```lua
wg.arguments(): { string }
```

Returns the words the command that ran the game gave it, after `--`, in order, as a new table each
call: empty when there are none. They're the game's, whatever they look like, and the engine makes
nothing of them:

```bash
wingine path/to/game -- urban 7
wingine test path/to/game -- timing=2
```

```lua
-- Starts in the level the command names, if it names one.
local level, seed = table.unpack(wg.arguments())
load_level(level or "town", tonumber(seed) or 1)
```

Every test of a run gets the same, a game [reloaded](../running-games.md#reloading-as-you-work)
keeps them, and an [exported](../running-games.md#shipping-a-game) game started from a command
gets those after its `--` too. Works at any time.

## Luau

Scripts are [Luau](https://luau.org), with its sandboxed standard library. A few things that
differ from Lua 5.x come up often in games:

- Compound assignment: `x += speed * dt`.
- `continue` in loops.
- `if` expressions: `local sign = if x < 0 then -1 else 1`.
- Interpolated strings: `` `score: {score}` ``.
- Optional type annotations, which the engine ignores when running: `function update(dt: number)`.
- `math.clamp(x, min, max)`, `math.sign(x)` and `math.round(x)`.
- Integer division with `//`.

`math.sin`, `math.cos` and their kin come from the C library, which rounds differently on
different platforms. Games whose state must play out the same everywhere, such as to replay
inputs, use [`exact`](exact.md)'s instead.

The engine adds no globals but `print` and `require`, and a game's native libraries' tables.
Globals a script defines are seen by every script loaded after it, but see
[Globals and the sandbox](../project-structure.md#globals-and-the-sandbox) before keeping the
game's state in a global table.
