# `save`

Data kept between runs of the game, such as the player's progress or their settings.

A game keeps any number of saves, each with a name of letters, digits, `_` and `-`, such as
`"progress"` or `"slot-2"`, but not a name Windows keeps for a device, such as `"con"`, `"nul"` or
`"com1"`, on any system, so saves work on every one. A save holds plain data: a boolean, number,
string, or table of them, where a table is a list or has strings for keys, nested up to 200 deep. That's what a scene's
props hold, and saves are files of Luau like scene files, so they're easy to read: a table on one
line where it fits in 100 columns, and an entry to a line where it doesn't, as the editor writes
[plugins' documents](../editor.md#documents).

Everything in `save` works any time.

```lua
local SAVE = "progress"

local saved = wg.save.read(SAVE)
local progress = saved or { level = 1, coins = 0, unlocked = {} }

-- After finishing a level.
progress.level += 1
wg.save.write(SAVE, progress)
```

## Where saves are kept

Each game keeps its saves in a folder of its own, named by its
[`identity`](../project-structure.md#identity), in the folder the system keeps applications' data
in:

| System | Folder |
|---|---|
| Windows | `%APPDATA%\Wingine\<identity>` |
| macOS | `~/Library/Application Support/Wingine/<identity>` |
| Linux | `$XDG_DATA_HOME/Wingine/<identity>`, or `~/.local/share/Wingine/<identity>` |
| [The web](../web.md) | The browser's local storage, under `Wingine/<identity>/` |

Each save is a file there named for it, `<name>.luau`. The folder is made when the first save is
written. Games that give the same identity share the folder, and so each other's saves: an
identity names a game's saves, and keeps no other game from them.

A game run [without a window](../running-games.md#checking-a-game-without-a-window) keeps its
saves in a temporary folder instead, which starts empty and goes when the run ends, so checks and
tests never see or change the player's saves. A scripted run can start with copies of a folder's
saves instead, with its `saves` command.

## Functions

### `save.write`

```lua
wg.save.write(name: string, data: any)
```

Writes `data` to the save `name`, replacing any save of that name. The save is written in full to
a file of its own, then takes the old one's place, so a game that stops partway through writing
leaves the old save as it was.

Anything that isn't plain data is an error, naming where it is: a function, a sprite or other
engine object, a number that isn't finite, a table with both numbers and strings for keys, a
list with a gap, such as `{ 1, nil, 3 }`, or a table that holds itself. Nothing is written then.

```lua
wg.save.write("progress", { level = 3, player = { name = "Pat", items = { "key", "lamp" } } })
wg.save.write("best_time", 92.4)
```

A table is saved for its contents: a table with a metatable is saved as a plain one, and two
references to one table are saved as two tables. Numbers read back exactly as they were written.

### `save.read`

```lua
wg.save.read(name: string): any
```

Returns the data in the save `name`, as it was written, or `nil` if there's no such save. A save
that can't be read, such as one changed by hand into something that isn't plain data, is an error.

A game that changes what it saves can keep a version number in its saves, to tell older ones
apart:

```lua
local VERSION = 2

local saved = wg.save.read("progress")
if saved and saved.version ~= VERSION then
    saved = nil -- Saved by an older version of the game.
end
```

### `save.remove`

```lua
wg.save.remove(name: string)
```

Removes the save `name`, if there is one.

### `save.list`

```lua
wg.save.list(): { string }
```

Returns the names of the game's saves, in order, as for a menu of save slots.

## An example

The [RPG](../../examples/rpg) saves after every conversation, battle and trip between maps, in
[`progress.luau`](../../examples/rpg/progress.luau), and opens on a title screen whose Continue
picks up from there.
