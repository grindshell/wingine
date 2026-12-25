# `files`

Folders the player picks, and the files in them, for a game that works on the player's own files,
as a text editor does on its documents.

Scripts are sandboxed: they read the game's own files, by paths that
[stay in its folder](../project-structure.md), and keep [saves](save.md), and reach nothing else
on the player's computer. A game that needs the player's files asks the player to
pick a folder, in the system's own dialog, and gets a [`Folder`](#folder), which reaches the files
in that folder, and in the folders inside it, and nothing outside it. The engine remembers the
folders picked, so the game can open the one it had open last without asking again. A folder in
a git repository also reads what its files were, at a branch or a commit, through a
[`Repository`](#repository).

```lua
local project = nil

-- Opens the folder the game had open last, if there is one.
project = wg.files.folders()[1]

function open_folder()
    -- Picking waits for the player, so it runs in a task.
    wg.spawn(function()
        local picked = wg.files.pick_folder()
        if picked then
            project = picked
        end
    end)
end

function save_draft(name: string, text: string)
    project:write(`drafts/{name}.md`, text)
end
```

`files.pick_folder` works only in tasks, since it waits. Everything else in `files`, and a
folder's methods, works any time.

## Paths

A folder's methods name what's in it by paths relative to it: names joined by `/` on every
system, such as `"wanderer.md"` or `"dialogs/wanderer.md"`. A path can't leave its folder, and
anything that would is an error:

- no `..` or `.`, and no `/` at the start or end, or two together;
- no `\` or `:`, so no absolute path;
- no link, such as a symbolic link or a Windows junction, on the way that leads out of the folder.
  A link that leads to somewhere in it is followed.

So that a game's paths work on every system, a name can't end with `.` or a space, which Windows
drops, nor be a name Windows keeps for a device, such as `con`, `nul` or `com1`, with or without an
extension, on any system. [`folder:list`](#folderlist) leaves out what no path could name.

## Functions

### `files.pick_folder`

```lua
wg.files.pick_folder(): Folder?
```

Opens the system's dialog for picking a folder, over the window, once the frame is done, then
waits until the player has picked one, and returns it, or `nil` if they cancelled. The engine
remembers it, first among [`files.folders`](#filesfolders).

It waits, so it works only in a task: call it in a function [`spawn`](globals.md#spawn) starts.
While a dialog is open, the player can't use the window behind it, and asking for another is an
error.

There are no folders to pick on the web yet: there, it's an error.

### `files.folders`

```lua
wg.files.folders(): { Folder }
```

Returns the folders the player has picked and the game hasn't forgotten, most recently first,
as the engine remembers them between runs: the last twenty, those still there.

The engine keeps them beside the game's [saves](save.md#where-saves-are-kept), in a file named
`.folders.luau`, which isn't a save, so `save` never lists or changes it.

### `files.forget`

```lua
wg.files.forget(folder: Folder)
```

Leaves `folder` out of [`files.folders`](#filesfolders) from now on, until it's picked again, as
when the player closes a project. The folder itself still works.

## `Folder`

A folder the player picked. Two are equal, `==`, when they're the same folder, however they were
reached.

A folder can go while the game has it: moved, deleted, or on a drive taken out. Then reading in
it finds no file, [`list`](#folderlist) returns `nil` for it, as for any folder that isn't
there, and writing and renaming in it are errors, never making it again where it was. A game
that lists the folder now and then can tell the player it's gone. Put back, it works again.

### `folder:name`

```lua
folder:name(): string
```

Returns the folder's name: the last of its path's names, such as `"dialogs"`. A script never sees
the rest of its path.

### `folder:list`

```lua
folder:list(path: string?): { FolderEntry }?
```

Returns what's in the folder at `path`, or in this one without it: a list of its files and
folders, in order of their paths, each a table of:

- `path`: its path in the folder picked, which the folder's other methods take, such as
  `"dialogs/wanderer.md"`;
- `kind`: `"file"` or `"folder"`;
- `size`: its size in bytes, or 0 for a folder;
- `modified`: when it last changed, in seconds since 1970 began, UTC, or 0 where the system can't
  tell. A game that looks for changes made outside it, as by another program, compares these.

It returns `nil` if there's no such folder, and fails if `path` names a file. It lists only what's
in that folder, not what's in the folders inside it: list those by their paths. A link is listed
as what it leads to, if that's in the folder picked, and left out if it leads out of it.

```lua
for _, entry in project:list("dialogs") or {} do
    if entry.kind == "file" and string.sub(entry.path, -3) == ".md" then
        print(entry.path)
    end
end
```

### `folder:read`

```lua
folder:read(path: string): string?
```

Returns what the file at `path` holds, as a string of its bytes, or `nil` if there's no such file.
A path that names a folder is an error. Text is returned as it's kept, line endings included, so
a game that writes it back keeps them.

### `folder:write`

```lua
folder:write(path: string, contents: string)
```

Writes `contents` to the file at `path`, replacing any, and makes the folders it's in if they
aren't there. The file is written in full to a file of its own first, then takes the old one's
place, as saves are, so a game that stops partway through writing leaves the old one as it was.

A path that names a folder is an error, as is writing in a folder that [has gone](#folder): the
folders made are only those inside it.

### `folder:rename`

```lua
folder:rename(from: string, to: string)
```

Moves the file or folder at `from` to `to`, making the folders `to` is in if they aren't there.
Renaming never replaces anything: it's an error if there's something at `to` already, unless it's
what's at `from`, as when a name changes only its case on a system that doesn't tell cases apart.
It's an error too if there's nothing at `from`, or the folder [has gone](#folder).

### `folder:remove`

```lua
folder:remove(path: string)
```

Removes the file at `path`, if there is one. A link is removed, not what it leads to. It never
removes a folder: a path that names one is an error.

### `folder:repository`

```lua
folder:repository(): Repository?
```

Returns the git repository the folder is in, a [`Repository`](#repository): the nearest whose
top is the folder or a folder above it. It returns `nil` if the folder is in none, and fails if
it's in one that [isn't read](#what-is-read).

## `Repository`

The git repository a folder is in, for what the folder's files were: a writer's chapter on
another branch, or as it was three commits ago.

```lua
local repository = project:repository()
if repository then
    -- The chapter as another branch has it.
    local other = repository:read("second-draft", "chapters/01-arrival.md")
    -- And the commits that changed it, the latest first.
    for _, commit in repository:history("chapters/01-arrival.md", 20) do
        print(commit.summary, repository:read(commit.id, "chapters/01-arrival.md") ~= nil)
    end
end
```

It only reads. Committing, switching branches and merging stay with git, and nothing here
changes a repository. The engine reads what git keeps on disk itself, and runs no program: it
works where git isn't installed, and nothing a repository holds is run, no hook and no command
its settings name, so opening someone's folder is as safe with a repository in it as without.

Paths are the folder's, as [`folder:read`](#folderread) takes them, and [stay in it](#paths) the
same way. In a repository whose top is above the folder, a script reads only what's under the
folder: a history is of the commits that changed something there, though the branches are all of
the repository's.

Its methods work at any time, and read the repository as it is when they're called, so a game
that asks again now and then, as one does that [lists its folder](#folderlist) for what changed
outside it, sees what git has done since. Asking for a [history](#repositoryhistory) again
costs little: the engine keeps the last few it read.

### `repository:branch`

```lua
repository:branch(): string?
```

Returns the branch checked out, such as `"master"`, or `nil` with a commit checked out that's no
branch's, as after `git checkout` of a tag. In a repository with no commit yet, it's the branch
the first will be on, which [`branches`](#repositorybranches) doesn't list yet.

### `repository:branches`

```lua
repository:branches(): { string }
```

Returns the repository's branches, in order of their names. A name may hold `/`, as
`"drafts/second"` does.

### `repository:read`

```lua
repository:read(version: string, path: string): string?
```

Returns what the file at `path` held at `version`, as a string of its bytes, or `nil` if there
was no such file there, or there's no such version. A version is:

- a branch's name, such as `"second-draft"`;
- else a tag's, such as `"v1"`;
- a ref's whole name, such as `"refs/remotes/origin/master"`;
- `"HEAD"`, for the commit checked out;
- a commit's `id`, all forty digits of it, as [`history`](#repositoryhistory) gives them.

What's read is what was committed, not the file in the folder now, which
[`folder:read`](#folderread) reads: the two differ while there are changes not committed. A path
that names a folder, or a link, at that version reads as `nil`.

### `repository:history`

```lua
repository:history(path: string, limit: number): { Commit }
```

Returns the commits that changed the file or folder at `path`, the latest first, and at most
`limit` of them, back from the commit checked out: the ones `git log` lists for a path. `""` is
the folder itself, so every commit that changed anything in it. Each is a table of:

- `id`: its name, forty hexadecimal digits, which [`read`](#repositoryread) takes;
- `summary`: the first line of its message;
- `author`: who wrote it, by name;
- `time`: when it was committed, in seconds since 1970 began, UTC.

A commit that removed the file changed it, and is listed. A merge that took one side's version
changed nothing, so it's left out, and only that side's commits are followed. A file renamed has
the history of its name: git keeps no record of the rename.

It returns none in a repository with no commit yet. The engine walks back until it has `limit`
commits, so the history of a file changed fewer times than that takes reading every commit there
is, once: the engine keeps the last few histories it read, each good until another commit is
checked out.

### What is read

What git writes by default: objects on their own and in packs, branches and tags as files and
packed, a work tree linked to another's repository (`git worktree`), and a repository cloned
without all its history, whose histories end where the clone's does.

Not read: a repository that names its objects by SHA-256, or keeps its branches in a reftable,
for which [`folder:repository`](#folderrepository) fails, saying which; and objects a repository
borrows from another (`objects/info/alternates`), which read as missing.

## Errors

A path that isn't one, or that leads out of the folder, or names a folder where a file is wanted,
or is written to in a folder that has gone, is an error naming the folder and the path:

```text
folder `dialogs`, path `../secrets.md`: `.` and `..` aren't names, and a path stays in its folder
```

So is a file that can't be read or written, naming it, as when the player has taken away the
permission to, or the disk is full.

A repository that can't be read is an error naming the folder: one kept in a way that
[isn't read](#what-is-read), or whose files aren't a repository's, as when one is cut short.

```text
the repository folder `novel` is in: it keeps its branches in a reftable, which isn't read
```

## Testing

A test, or a run [without a window](../running-games.md#checking-a-game-without-a-window), opens
no dialog: it answers the game's with [`sim.pick`](testing.md#simpick), or a script's `pick`
command, which hand the game a copy of a folder, so checks and tests never change the player's
files. They remember the folders picked only while they run.

The copy is in no repository, whatever the folder it's a copy of is in, unless it holds a `.git`
of its own. Git keeps no folder named `.git` in a repository, so a game whose tests are kept in
one keeps a test's repository under another name, and the test writes it into the copy as
`.git`, a file at a time, with [`folder:write`](#folderwrite).
