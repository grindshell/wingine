# `wingine-native`

The Rust crate native libraries are written with. A library depends on it alone, not on the
`wingine` crate. [Native libraries](../native-libraries.md) explains how libraries work, and the
[quick start](../native-quick-start.md) builds one.

```toml
[lib]
crate-type = ["cdylib"]

[dependencies]
wingine-native = { path = "path/to/wingine/crates/wingine-native" }
```

Everything below is in the crate's root, `wingine_native`. For its full Rust docs, run
`cargo doc --open -p wingine-native` in the engine's repository.

- [Defining a library](#defining-a-library): [`Library`](#library), [`export!`](#export),
  [`Registry`](#registry), [`Class`](#class), [`ClassRegistry`](#classregistry)
- [Calls](#calls): [`Call`](#call), [converting arguments and results](#converting-arguments-and-results),
  [lists](#lists)
- [Definitions](#definitions): what a library says of its functions, for a language server
- [The engine's services](#the-engines-services): [`Context`](#context), [`Canvas`](#canvas),
  [`Sprite`](#sprite), [`SpriteDraw`](#spritedraw), [`Color`](#color), [`Rect`](#rect)
- [3D](#3d): [`Mesh`](#mesh), [`Vec3`](#vec3), [`Affine3`](#affine3),
  [`MeshVertex`](#meshvertex), [`View3d`, `Camera3d` and `Lighting`](#view3d-camera3d-and-lighting),
  [`MeshDraw`](#meshdraw), [`MeshOptions`](#meshoptions), [`BillboardDraw`](#billboarddraw),
  [`BillboardOptions`](#billboardoptions), [`Sight`](#sight)
- [Errors and logging](#errors-and-logging): [`Error`](#error-and-result), [`log`](#log)
- [Linking a library in](#linking-a-library-in): [`library`](#library-1)

## Defining a library

### `Library`

```rust
pub trait Library: Sized + 'static {
    const NAME: &'static str;
    fn new(ctx: &mut Context) -> Result<Self>;
    fn register(registry: &mut Registry<Self>);
}
```

The library: a type holding its state for one game, and how it registers its functions, classes
and hooks.

- `NAME` is the name of the library's global table in Luau, which must be a Luau identifier, such
  as `"particles"`. It needn't match the library's file name, which is what games list in
  `conf.luau`, but keeping them the same saves confusion.
- `new` creates the library's state for a game when the game loads it, before its `main.luau`
  runs, with the engine's [`Context`](#context). An error stops the game from loading.
- `register` registers the library's functions, classes and hooks, once per process, the first
  time a game loads the library. It runs before any game's state exists, so it describes the
  library rather than doing anything for a game.

When the game ends, the engine drops its state.

### `export!`

```rust
wingine_native::export!(MyLibrary);
```

Exports a type implementing `Library` as the library the crate builds, so the engine finds it
when it loads the file. Use it once, at the crate's root.

### `Registry`

Passed to [`Library::register`](#library). Its methods return the registry, so calls chain:

```rust
registry
    .function("count", |particles, _, ()| Ok(particles.live.len()))
    .after_update(|particles, _, dt| {
        particles.advance(dt);
        Ok(())
    });
```

Functions and hooks receive the library's state for the game that's running, `&mut L`, first.
They must be `Send + Sync + 'static`: they're shared by every game in the process, so state they
change belongs in `L`, not in what they capture.

#### `registry.function`

```rust
fn function<A, R, F>(&mut self, name: &str, function: F) -> &mut Self
where
    A: FromArgs,
    R: IntoResults,
    F: Fn(&mut L, &mut Call, A) -> Result<R> + Send + Sync + 'static;
```

Adds `function` to the library's table as `name`. Scripts call it as `library.name(...)`, and it
receives the library's state, the [`Call`](#call), and the script's arguments
[converted](#converting-arguments-and-results) to `A`. What it returns converts back to Luau. An
error it returns is a Luau error for the script that called it.

```rust
// particles.burst_at(x, y, count?): `count` white particles, or 16.
registry.function("burst_at", |particles, _, (x, y, count): (f32, f32, Option<u32>)| {
    particles.burst([x, y], count.unwrap_or(16), Color::WHITE);
    Ok(())
});
```

#### `registry.class`

```rust
fn class<T: Class>(&mut self) -> ClassRegistry<'_, L, T>;
```

Adds the class `T`, whose objects scripts hold, and returns a [`ClassRegistry`](#classregistry) for
its methods. Adding a class twice is an error that fails the library's registration.

#### `registry.before_update` and `registry.after_update`

```rust
fn before_update<F>(&mut self, hook: F) -> &mut Self
where
    F: Fn(&mut L, &mut Context, f32) -> Result<()> + Send + Sync + 'static;

fn after_update<F>(&mut self, hook: F) -> &mut Self
where
    F: Fn(&mut L, &mut Context, f32) -> Result<()> + Send + Sync + 'static;
```

Runs `hook` before or after each of the game's updates, with the [`Context`](#context) and the
`dt` the game updates by, in seconds: the frame's time, or the step of the game's update rate.
Hooks after the update run after the tasks it resumes, too. An error stops the game.

#### `registry.before_draw` and `registry.after_draw`

```rust
fn before_draw<F>(&mut self, hook: F) -> &mut Self
where
    F: Fn(&mut L, &mut Canvas) -> Result<()> + Send + Sync + 'static;

fn after_draw<F>(&mut self, hook: F) -> &mut Self
where
    F: Fn(&mut L, &mut Canvas) -> Result<()> + Send + Sync + 'static;
```

Runs `hook` each frame before or after the game's `draw`, with the [`Canvas`](#canvas). Hooks
before `draw` draw under what the game draws; hooks after draw over it, in canvas pixels, whatever
camera the game set. An error stops the game.

Hooks of all kinds run in the order the game lists its libraries, and a library's hooks of one
kind in the order it registered them.

#### `registry.luau`

```rust
fn luau(&mut self, name: &str, source: &str) -> &mut Self;
```

Adds Luau `source` that runs as the library loads, after its functions are in its table, which the
chunk receives as `...`. It can add functions written in Luau, such as ones that wait, and
functions it calls get the [`Context`](#context), as they would while the game loads. `name` names
the chunk in errors.

```rust
registry.luau(
    "wait",
    "local particles = ...
    local wg = require('@wingine')
    function particles.wait_until_gone()
        wg.wait_until(function() return particles.count() == 0 end)
    end",
);
```

### `Class`

```rust
pub trait Class: Sized + 'static {
    const NAME: &'static str;
}
```

A type whose objects scripts hold, registered with [`registry.class`](#registryclass). `NAME` is
what scripts see in errors and from `tostring`.

A function or method returns a new object by returning a value of the type, which scripts own from
then on. The engine drops it once scripts no longer hold it, which may be after the game's library
state is gone, so an object shouldn't depend on that state outliving it.

```rust
struct Emitter {
    color: Color,
    bursts: u32,
}

impl Class for Emitter {
    const NAME: &str = "Emitter";
}

// In `register`: particles.new_emitter(color)
registry.function("new_emitter", |_, _, color: Color| Ok(Emitter { color, bursts: 0 }));
```

### `ClassRegistry`

Returned by [`registry.class`](#registryclass).

#### `class.method`

```rust
fn method<A, R, F>(&mut self, name: &str, method: F) -> &mut Self
where
    A: FromArgs,
    R: IntoResults,
    F: Fn(&mut L, &mut T, &mut Call, A) -> Result<R> + Send + Sync + 'static;
```

Adds `method` to the class as `name`. Scripts call it as `object:name(...)`, and it receives the
library's state, the object, the [`Call`](#call), and the script's arguments, not counting the
object. Calling it with `.` rather than `:` is an error that says so.

```rust
registry
    .class::<Emitter>()
    // emitter:burst(x, y, count)
    .method("burst", |particles, emitter, _, (x, y, count): (f32, f32, u32)| {
        particles.burst([x, y], count, emitter.color);
        emitter.bursts += 1;
        Ok(())
    })
    // emitter:bursts()
    .method("bursts", |_, emitter, _, ()| Ok(emitter.bursts));
```

The object is borrowed exclusively while its method runs.

## Calls

### `Call`

A call from a script to a function or method: its arguments, and the services the engine lent
for it.

#### `call.arg_count`

```rust
fn arg_count(&self) -> usize;
```

How many arguments the script passed, not counting the object a method is called on.

#### `call.arg`

```rust
fn arg<T: FromArg>(&self, index: usize) -> Result<T>;
```

The argument at `index`, counting from 0, [converted](#converting-arguments-and-results) to `T`.
Arguments past the last are `nil`. Most functions take their arguments as the closure's `A` instead;
`arg` is for reading them by hand, such as in a type implementing `FromArgs`.

#### `call.object` and `call.object_mut`

```rust
fn object<T: Class>(&self, index: usize) -> Result<&T>;
fn object_mut<T: Class>(&self, index: usize) -> Result<&mut T>;
```

The object of class `T` at argument `index`, borrowed until the call returns: shared with
`object`, and exclusive with `object_mut`. An argument of another class is an error. So is
borrowing an object exclusively while anything else has it borrowed, such as when it's the object
the method was called on, or an earlier argument.

```rust
// particles.merge(into, from): `from`'s bursts join `into`'s.
registry.function("merge", |_, call, ()| {
    let bursts = call.object::<Emitter>(1)?.bursts;
    call.object_mut::<Emitter>(0)?.bursts += bursts;
    Ok(())
});
```

#### `call.buffer` and `call.write_buffer`

```rust
fn buffer(&self, index: usize) -> Result<&[u8]>;
fn write_buffer(&mut self, index: usize, offset: usize, bytes: &[u8]) -> Result<()>;
```

`buffer` is the bytes of the Luau `buffer` at argument `index`, as they are when it's called,
borrowed until the call returns. `write_buffer` writes `bytes` into that buffer, from its byte
`offset` on, for the script to read once the call returns; it's an error if they'd reach past the
buffer's end, since a buffer never grows. What `buffer` returned is a copy, which a later
`write_buffer` doesn't change.

A script that asks for the same [list](#lists) every frame can keep one buffer and have the
library fill it, so nothing is allocated:

```rust
// particles.read_positions(into): writes every particle's x and y into `into`, 32-bit floats,
// and returns how many particles that is.
registry.function("read_positions", |particles, call, ()| {
    particles.bytes.clear();
    for particle in &particles.live {
        particles.bytes.extend_from_slice(&particle.x.to_le_bytes());
        particles.bytes.extend_from_slice(&particle.y.to_le_bytes());
    }
    call.write_buffer(0, 0, &particles.bytes)?;
    Ok(particles.live.len())
});
```

```lua
local at = buffer.create(8 * 1000)

function update()
    for index = 0, particles.read_positions(at) - 1 do
        local x, y = buffer.readf32(at, index * 8), buffer.readf32(at, index * 8 + 4)
    end
end
```

#### `call.context`

```rust
fn context(&mut self) -> Result<&mut Context>;
```

The engine's [`Context`](#context), which the engine lends while the game loads and in `update`
and its tasks. Called from `draw`, it's an error.

#### `call.canvas`

```rust
fn canvas(&mut self) -> Result<&mut Canvas>;
```

The [`Canvas`](#canvas), which the engine lends in `draw`. Called at any other time, it's an
error.

### Converting arguments and results

A function's arguments convert to `A`: one value, a tuple of up to 8, or `()` for none. Arguments
beyond those are ignored. A conversion that fails is an error naming the argument as Luau counts
it, from 1.

| Rust | From Luau |
|---|---|
| `bool` | Any value: `nil` and `false` are false, everything else true. |
| `f64`, `f32` | A number. |
| `i8` to `i64`, `u8` to `u64`, `isize`, `usize` | A whole number in the type's range. A fraction or a number out of range is an error. |
| `String` | A string. |
| `Color` | A color in any form the engine takes: a hex string, a table, or a number `0xRRGGBBAA`. |
| `Rect` | A table `{ x, y, width, height }`. |
| `Sprite` | A sprite, such as from `sheet:sprite`. The library gets a copy of its own. |
| `Mesh` | A mesh, such as from `graphics.new_cube`. The library gets a handle of its own. |
| `Vec3` | A vector, `vector.create(x, y, z)`. |
| `Option<T>` | `nil` or a missing argument as `None`, anything else as `T`. |
| `Vec<T>` | An array: a table's values from 1 to its length, each converted to `T`. An error in one names its place in the array. |
| [`Buffer`](#lists) | A `buffer`. The library gets a copy of its bytes. |

Objects of the library's classes are read with [`call.object`](#callobject-and-callobject_mut).

A function's results convert from `R`: one value, a tuple of up to 8, which Luau receives as that
many results, or `()` for none.

| Rust | To Luau |
|---|---|
| `bool` | A boolean. |
| `f64`, `f32` | A number. |
| Integers | A number. Luau numbers are 64-bit floats, so integers beyond 2^53 lose precision. |
| `&str`, `String` | A string. |
| `Sprite` | A sprite scripts can draw. |
| `Mesh` | A mesh scripts can draw. |
| `Vec3` | A vector. |
| `Option<T>` | `nil` for `None`. |
| `Vec<T>` | An array: a new table of the values, from 1. |
| [`Buffer`](#lists) | A new `buffer` of its bytes. |
| A type implementing `Class` | A new object, which scripts own. |

For more than 8 arguments or results, or optional arguments with defaults, implement `FromArgs` or
`IntoResults` for a type of your own, reading each argument with [`call.arg`](#callarg) or pushing
each result with `IntoResult::push`:

```rust
use wingine_native::{Call, FromArgs, Result};

/// The arguments of `bullets.fire(x, y, angle, speed, count?)`.
struct Fire {
    x: f32,
    y: f32,
    angle: f32,
    speed: f32,
    count: u32,
}

impl FromArgs for Fire {
    fn from_args(call: &Call) -> Result<Self> {
        Ok(Self {
            x: call.arg(0)?,
            y: call.arg(1)?,
            angle: call.arg(2)?,
            speed: call.arg(3)?,
            count: call.arg::<Option<u32>>(4)?.unwrap_or(1),
        })
    }
}

// In `register`:
registry.function("fire", |bullets, _, fire: Fire| bullets.fire(fire));
```

### Lists

```rust
pub struct Buffer(pub Vec<u8>);
```

A call from Luau costs the same however much it carries, so a list crosses in one call, as an
array or as a buffer, either way.

- **An array** is a `Vec` of anything that converts: numbers, strings, vectors, objects, other
  arrays. Scripts pass and get a table of the values from 1. It suits short lists, and ones of
  strings or objects: each value is converted on its way, and a result is a new table.
- **A `Buffer`** is the bytes of a Luau [`buffer`](https://luau.org/library#buffer-library): a
  list of anything, packed as the library and its scripts agree, such as 12 bytes for each of a
  thousand units. It suits long lists of numbers, and ones asked for every frame: the bytes are
  copied across whole, and scripts read them where they are, with `buffer.readf32` and the like.
  Luau's buffers hold numbers little-endian, as `to_le_bytes` writes them and `from_le_bytes`
  reads them. A `Vec<u8>` is an array of numbers, not a buffer.

```rust
// particles.near(x, y, radius): the ids of the particles within `radius` of a point.
registry.function("near", |particles, _, (x, y, radius): (f32, f32, f32)| {
    let near = particles.live.iter().filter(|particle| particle.within(x, y, radius));
    Ok(near.map(|particle| particle.id).collect::<Vec<u32>>())
});

// particles.positions(): every particle's x and y, 32-bit floats.
registry.function("positions", |particles, _, ()| {
    let mut bytes = Vec::with_capacity(particles.live.len() * 8);
    for particle in &particles.live {
        bytes.extend_from_slice(&particle.x.to_le_bytes());
        bytes.extend_from_slice(&particle.y.to_le_bytes());
    }
    Ok(Buffer(bytes))
});
```

```lua
for _, id in particles.near(160, 90, 24) do
    print(id)
end

local at = particles.positions()
for offset = 0, buffer.len(at) - 8, 8 do
    local x, y = buffer.readf32(at, offset), buffer.readf32(at, offset + 4)
end
```

As an argument, a `Buffer` is a copy of the script's; [`call.buffer`](#callbuffer-and-callwrite_buffer)
borrows the bytes instead, and `call.write_buffer` writes into the script's buffer, which saves
making a new one each call. Nothing describes a buffer's layout to both sides: the library and
its scripts each say where every field is, and must agree.

## Definitions

`wingine definitions` writes a [definitions file](../native-libraries.md#checking-scripts-against-a-library)
of a library, for a language server to check a game's scripts against, from what the library says
as it registers. A function's or method's types are those of its closure, as the tables above
convert them:

| Rust | Luau type |
|---|---|
| `bool` | `boolean` |
| `f64`, `f32` and integers | `number` |
| `String`, `&str` | `string` |
| `Color`, `Rect`, `Sprite`, `Mesh` | The engine's types of those names. |
| `Vec3` | `vector` |
| `Option<T>` | `T?` |
| `Vec<T>` | `{ T }` |
| `Buffer` | `buffer` |
| A type implementing `Class` | The class's `NAME`. |
| `()`, as all the arguments or results | None. |

The rest is said with methods of the [`Registry`](#registry) and the
[`ClassRegistry`](#classregistry), each about the function or method registered just before it:

```rust
registry
    .function("burst_at", |particles, _, (x, y, count): (f32, f32, Option<u32>)| {
        particles.burst([x, y], count.unwrap_or(16), Color::WHITE);
        Ok(())
    })
    .named(&["x", "y", "count"])
    .doc("Bursts `count` white particles at a point of the canvas, or 16.");
```

```lua
--- Bursts `count` white particles at a point of the canvas, or 16.
burst_at: (x: number, y: number, count: number?) -> (),
```

Called with no function or method registered just before, any of them fails the library's
registration.

#### `named`

```rust
fn named(&mut self, params: &[&str]) -> &mut Self;
```

Names the parameters, a method's not counting its object. Unnamed, they're `arg1`, `arg2` and so
on. A name for each is needed: any other number fails the library's registration, so the names
can't fall behind the closure.

#### `doc`

```rust
fn doc(&mut self, doc: &str) -> &mut Self;
```

Says what it does, in words a language server shows. The file wraps them to lines of 100
columns, and keeps the lines the text has.

#### `takes` and `returns`

```rust
fn takes(&mut self, params: &str) -> &mut Self;
fn returns(&mut self, results: &str) -> &mut Self;
```

Say what it takes and returns as Luau writes them, in place of what the closure's types say:
`takes` a function's parameters, such as `into: buffer, count: number?` or nothing, and `returns`
what follows a function's `:`, such as `number`, `(number, string)` or `()`. They're for what the
types don't say: arguments read by hand, as objects ([`call.object`](#callobject-and-callobject_mut))
and buffers written into are, and types narrower than a conversion's, such as a `string` that's
one of a few. A type implementing `FromArgs` or `IntoResults` itself can say its types instead,
with `luau_types`, and one implementing `FromArg` or `IntoResult`, with `luau_type`; left unsaid,
arguments are `...: any` and a value is `any`.

```rust
// particles.merge(into, from): `from`'s bursts join `into`'s.
registry
    .function("merge", |_, call, ()| {
        let bursts = call.object::<Emitter>(1)?.bursts;
        call.object_mut::<Emitter>(0)?.bursts += bursts;
        Ok(())
    })
    .takes("into: Emitter, from: Emitter");
```

#### `registry.declare`

```rust
fn declare(&mut self, name: &str, params: &str, results: &str, doc: &str) -> &mut Self;
```

Declares a function the library's [Luau](#registryluau) adds to its table, which the engine
can't tell from the source: its parameters and results as `takes` and `returns` take them, and
what it does.

```rust
registry.declare("wait_until_gone", "", "()", "Waits until no particles are left.");
```

#### `registry.declare_type`

```rust
fn declare_type(&mut self, name: &str, definition: &str, doc: &str) -> &mut Self;
```

Has the definitions export a type, `export type name = definition`, for descriptions to name:

```rust
registry.declare_type("Point", "{ x: number, y: number }", "A place on the canvas.");
```

Declaring a type twice fails the library's registration.

## The engine's services

### `Context`

The engine's services, lent while a game loads and updates. Hooks around `update` receive it, and
functions get it from [`call.context`](#callcontext).

| Method | What it does |
|---|---|
| `fn canvas_size(&self) -> [f32; 2]` | The width and height of the canvas the frame will be drawn on, in canvas pixels. |
| `fn held(&self, action: &str) -> bool` | Whether anything bound to `action` is held. Games bind actions with `input.bind`. |
| `fn pressed(&self, action: &str) -> bool` | Whether anything bound to `action` was pressed for this update. |
| `fn released(&self, action: &str) -> bool` | Whether anything bound to `action` was released for this update. |
| `fn mouse_position(&self) -> Option<[f32; 2]>` | The cursor's position in canvas pixels, or `None` when it's outside the window. |
| `fn create_sprite(&mut self, width: u32, height: u32, rgba: &[u8]) -> Result<Sprite>` | Creates a sprite from `width` by `height` pixels: sRGB RGBA bytes, row by row from the top. Fails if `rgba` isn't `width * height * 4` bytes, or the size is empty or too large. |
| `fn write_sprite(&mut self, sprite: &Sprite, rgba: &[u8]) -> Result<()>` | Writes `rgba` over the pixels of the whole texture `sprite` was cut from, so an image worked out again and again, such as a minimap, is made once and written each time. Every handle to the texture, scripts' among them, shows them from the next frame rendered, which shows only what was written last before it. Fails unless `rgba` is four bytes for each of the texture's pixels. |
| `fn create_mesh(&mut self, vertices: &[MeshVertex], indices: &[u32]) -> Result<Mesh>` | Creates a [mesh](#mesh) of `vertices`, and `indices` into them counting from 0, three for each triangle, counter-clockwise seen from the side it faces, the only side that shows. Fails if the indices aren't three for each triangle or reach past the vertices. |
| `fn write_mesh(&mut self, mesh: &Mesh, vertices: &[MeshVertex]) -> Result<()>` | Writes `vertices` over those a [mesh](#mesh) was made with, so one whose corners move is made once and written again, which costs less than making it anew. Its triangles stay between the same corners, and every handle to it, scripts' among them, shows them from the next frame rendered. Fails unless there are as many vertices as the mesh was made with. |

### `Canvas`

What a game draws on, lent while it draws. Hooks around `draw` receive it, and functions get it
from [`call.canvas`](#callcanvas). Positions are in the coordinates of whatever camera the game
set, or canvas pixels without one.

| Method | What it does |
|---|---|
| `fn size(&self) -> [f32; 2]` | The canvas's width and height, in canvas pixels. |
| `fn fill_rect(&mut self, rect: Rect, color: Color)` | Fills `rect` with `color`. |
| `fn draw_sprite(&mut self, sprite: &Sprite, dest: Rect, tint: Color)` | Draws `sprite` stretched over `dest`, its colors multiplied by `tint`. |
| `fn draw_sprites(&mut self, sprite: &Sprite, draws: &[SpriteDraw])` | Draws `sprite` as each of `draws` says, in order. |
| `fn set_blend(&mut self, blend: Blend) -> Result<()>` | Blends what's drawn after it as `blend` says, `Blend::NORMAL`, `ADD`, `MULTIPLY` or `SCREEN`, as [`graphics.set_blend`](graphics.md#graphicsset_blend) does, until the frame ends, it's set again, or the game's `draw` returns. Fails for a `Blend` that isn't one of those. |
| `fn begin_3d(&mut self, view: &View3d) -> Result<()>` | Begins a [3D view](#view3d-camera3d-and-lighting) over what's been drawn, as `graphics.begin_3d` does. Fails if its camera's projection, `near` or `far` aren't ones it allows. |
| `fn draw_meshes(&mut self, mesh: &Mesh, sprite: Option<&Sprite>, draws: &[MeshDraw]) -> Result<()>` | Draws `mesh` as each of [`draws`](#meshdraw) says, showing `sprite`, or white without one, in the 3D view begun last, leaving out those wholly [out of sight](graphics.md#whats-out-of-sight) that cast no shadow. The engine records the call as one run: a draw for those whose transforms mirror them, and one for the rest, for a fraction of what each mesh would cost drawn alone. |
| `fn draw_billboards(&mut self, sprite: &Sprite, draws: &[BillboardDraw]) -> Result<()>` | Draws `sprite` standing upright as each of [`draws`](#billboarddraw) says, facing the camera, in the 3D view begun last, leaving out those wholly [out of sight](graphics.md#whats-out-of-sight). The engine records the call as one run, as it does `draw_meshes`': a draw for those mirrored, and one for the rest. |
| `fn draw_meshes_glowing(&mut self, mesh: &Mesh, sprite: Option<&Sprite>, draws: &[MeshDraw], glow: Color) -> Result<()>` | Draws `mesh` as `draw_meshes` does, [glowing](graphics.md#glow): each shows `glow` of its own colors whatever lights it, white as full light would show them, black none. |
| `fn draw_billboards_glowing(&mut self, sprite: &Sprite, draws: &[BillboardDraw], glow: Color) -> Result<()>` | Draws `sprite` as `draw_billboards` does, glowing the same way. |
| `fn draw_meshes_with(&mut self, mesh: &Mesh, sprite: Option<&Sprite>, draws: &[MeshDraw], options: MeshOptions) -> Result<()>` | Draws `mesh` as `draw_meshes` does, as [`options`](#meshoptions) say: glowing, casting shadows or not, and tested against the view's sight or not. |
| `fn draw_billboards_with(&mut self, sprite: &Sprite, draws: &[BillboardDraw], options: BillboardOptions) -> Result<()>` | Draws `sprite` as `draw_billboards` does, as [`options`](#billboardoptions) say: glowing, and tested against the view's sight or not. |
| `fn sight(&mut self) -> Result<Sight>` | What the 3D view begun last can [show](#sight), whoever began it, for leaving out what's out of sight before working anything out for it. Fails if no view is open. |

`draw_sprites` draws any number of sprites for the cost of one call into the engine, so it's how
to draw many. Keep a `Vec<SpriteDraw>` in the library's state, fill it each frame, and pass it,
so drawing doesn't allocate:

```rust
// bullets.draw(): every bullet, an 8x8 sprite centered on it and turned the way it's heading.
registry.function("draw", |bullets, call, ()| {
    let canvas = call.canvas()?;
    bullets.draws.clear();
    bullets.draws.extend(bullets.live.iter().map(|bullet| SpriteDraw {
        angle: bullet.angle,
        ..SpriteDraw::new(Rect::new(bullet.x - 4.0, bullet.y - 4.0, 8.0, 8.0))
    }));
    canvas.draw_sprites(&bullets.sprite, &bullets.draws);
    Ok(())
});
```

### `Sprite`

An image, or part of one, to draw: the same sprites scripts hold. A library gets them as
arguments from scripts, or creates them with [`Context::create_sprite`](#context).

| Method | What it does |
|---|---|
| `fn size(&self) -> [f32; 2]` | Its width and height in texels. |
| `clone()` | Another handle to the same image. Cheap: the image isn't copied. |

### `SpriteDraw`

```rust
pub struct SpriteDraw {
    pub dest: Rect,
    pub angle: f32,
    pub tint: Color,
}
```

How [`Canvas::draw_sprites`](#canvas) draws one sprite: stretched over `dest`, then turned by
`angle` radians about the center of `dest` (positive angles turn clockwise), its colors multiplied
by `tint`. `SpriteDraw::new(dest)` is a sprite stretched over `dest`, unturned and untinted.

### `Color`

```rust
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}
```

An RGBA color with sRGB components from 0 to 1. `Color::rgb(r, g, b)` and
`Color::rgba(r, g, b, a)` make one from components, `Color::rgb8` and `Color::rgba8` from bytes,
and `Color::WHITE`, `Color::BLACK` and `Color::TRANSPARENT` are constants.

### `Rect`

```rust
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
```

A rectangle whose top-left corner is `x`, `y`, made with `Rect::new(x, y, w, h)`. In Luau, it's a
table `{ x, y, width, height }`.

## 3D

Libraries draw in [3D views](graphics.md#3d-views) as scripts do. `Canvas::begin_3d` begins one,
and `Canvas::draw_meshes` and `Canvas::draw_billboards` draw in the view begun last, whether the
library or the script began it, so a library's function can draw into a script's view:

```lua
wg.graphics.begin_3d(view)
wg.graphics.draw_mesh(floor, vector.zero)
particles.draw_3d() -- billboards, from the library, in the same view
```

Drawing in a view when none is open, because none was begun this frame or something else has been
drawn since, is an error. A batch of draws is one call into the engine, which is why these take
slices, and since its draws are of one mesh or sprite, they take a draw call for those that mirror
and one for those that don't, drawn with the view's other draws of that mesh. 3D positions are right-handed with `y` up, as for scripts.

### `Mesh`

Triangles on the GPU: the same meshes scripts hold. A library gets them as arguments from scripts,
or creates them with [`Context::create_mesh`](#context), and returns them as results. `clone()` is
another handle to the same triangles, and cheap.

A mesh whose shape changes, such as a character bent at its joints, a flag or a wave, is made once
and its corners written again with [`Context::write_mesh`](#context), while the game loads or
updates: as many vertices as it was made with, between which its triangles stay. Whoever holds the
mesh shows what was written last before a frame is rendered, and
[`mesh:bounds`](graphics.md#meshbounds) follows. Colliders shaped like the mesh stay the shape it
was made in.

### `Vec3`

```rust
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}
```

A point or a direction, made with `Vec3::new(x, y, z)`, with constants `Vec3::ZERO`, `Vec3::ONE`
and `Vec3::Y`. In Luau, it's a vector.

### `Affine3`

```rust
pub struct Affine3 {
    pub x_axis: Vec3,
    pub y_axis: Vec3,
    pub z_axis: Vec3,
    pub translation: Vec3,
}
```

A 3D transform: where it takes each unit axis, then the origin, so a point `p` goes to
`x_axis * p.x + y_axis * p.y + z_axis * p.z + translation`. `Affine3::IDENTITY` leaves things where
they are, `Affine3::from_translation(v)` moves them, `Affine3::from_scale(v)` scales them along
each axis, and `Affine3::from_scale_translation(s, v)` scales them by `s`, then moves them. For a
turn, set the axes: turning by `angle` about `y` takes `x` to `(cos, 0, -sin)` and `z` to
`(sin, 0, cos)`.

### `MeshVertex`

```rust
pub struct MeshVertex {
    pub position: Vec3,
    pub normal: Vec3,
    pub u: f32,
    pub v: f32,
    pub color: Color,
}
```

A corner of a mesh's triangles: where it is, which way the surface faces there for lighting (of any
length), where on the sprite it shows (from 0 at its left and top to 1 at its right and bottom),
and a color the sprite's colors are multiplied by there. `MeshVertex::new(position, normal)` is a
white corner showing the sprite's top-left.

### `View3d`, `Camera3d` and `Lighting`

```rust
pub struct View3d {
    pub camera: Camera3d,
    pub rect: Rect,
    pub lighting: Lighting,
}

pub struct Camera3d {
    pub position: Vec3,
    pub target: Vec3,
    pub up: Vec3,
    pub projection: Projection,
    pub fov_y: f32,
    pub height: f32,
    pub near: f32,
    pub far: f32,
}

pub struct Lighting {
    pub direction: Vec3,
    pub color: Color,
    pub ambient: Color,
}
```

A view, its camera and its lighting, as the table [`graphics.begin_3d`](graphics.md#graphicsbegin_3d)
takes. The view's `rect` is where it shows, in the coordinates drawing uses when it begins: canvas
pixels in a hook after `draw`. `View3d::new(camera, rect)` is lit by `Lighting::DEFAULT`, the
engine's default sun and ambient light; `Lighting::UNLIT` shows every surface as it is. A
`Lighting` has no `lights` and no `shadows`, and a `View3d` no `fog` or `sky`: a library can't
add lights at places to a view, or have its sun cast shadows, or fog, or a sky. What it draws in a
view a script began is lit by that view's lights, as the rest of the view is, and shaded from
those with `shadows`, and from its sun if that casts them. Its meshes are always opaque, and cast
shadows from them unless drawn with [`MeshOptions`](#meshoptions) that say not to; its billboards
never do. A [`MeshDraw`](#meshdraw) has no `casts_shadow`, `blend` or `glow` of its own, nor has a
billboard's draw: what a library draws casts shadows and [glows](graphics.md#glow) a call at a
time, with `Canvas::draw_meshes_with`, `Canvas::draw_meshes_glowing`,
`Canvas::draw_billboards_with` and `Canvas::draw_billboards_glowing`, so draws that differ go in
calls of their own.

A camera's `projection` is `Projection::PERSPECTIVE`, which uses `fov_y`, the angle the view takes
in from its bottom edge to its top in radians, or `Projection::ORTHOGRAPHIC`, which uses `height`,
how many world units the view shows from its bottom edge to its top.
`Camera3d::perspective(position, target, fov_y)` and `Camera3d::orthographic(position, target,
height)` make one looking from `position` at `target`, with `+y` up, seeing from 0.1 to 1000 world
units away.

### `MeshDraw`

```rust
pub struct MeshDraw {
    pub transform: Affine3,
    pub tint: Color,
}
```

How [`Canvas::draw_meshes`](#canvas) draws a mesh: placed by `transform`, its colors multiplied by
`tint`. `MeshDraw::new(transform)` is untinted.

### `MeshOptions`

```rust
pub struct MeshOptions {
    pub glow: Color,
    pub casts_shadow: bool,
    pub in_sight: bool,
}
```

How [`Canvas::draw_meshes_with`](#canvas) draws its meshes: each showing `glow` of its own colors
whatever lights it, as `draw_meshes_glowing`'s do; shading what's behind it from the view's
lights and sun with shadows if `casts_shadow`; and if `in_sight`, without the engine testing each
against the view's sight, for a library that has left out those wholly out of it already with
its own [`Sight`](#sight). `MeshOptions::DEFAULT` draws as `draw_meshes` does: not glowing,
casting shadows, and tested. A mesh is a few nanoseconds less untested; one out of sight that's
drawn anyway shows nothing, but costs the GPU, and casts its shadow if it casts one. Meshes drawn
`in_sight` that cast shadows go into the sun's shadow map untested too, all of them, and the GPU
leaves out those outside it, which costs less than the engine testing each; a light's shadow maps
still take in only those it reaches.

Leave out of shadows what wouldn't cast one worth seeing, such as sparks, or pebbles lying flat:
each mesh that casts a shadow is drawn again into the view's shadow maps.

```rust
// field.draw(): its rocks, tested against the view's sight already, casting shadows, and its
// pebbles, which don't.
let rocks = MeshOptions { in_sight: true, ..MeshOptions::DEFAULT };
canvas.draw_meshes_with(&field.rock, None, &field.rocks, rocks)?;
let pebbles = MeshOptions { casts_shadow: false, ..rocks };
canvas.draw_meshes_with(&field.rock, None, &field.pebbles, pebbles)?;
```

### `BillboardDraw`

```rust
pub struct BillboardDraw {
    pub position: Vec3,
    pub size: Size,
    pub tint: Color,
}
```

How [`Canvas::draw_billboards`](#canvas) draws a sprite: standing upright with the middle of its
bottom edge at `position`, `size` world units wide and tall (`Size::new(width, height)`, a negative
width mirroring it), turned to face the camera across the ground, its colors multiplied by `tint`.
`BillboardDraw::new(position, size)` is untinted.

```rust
// particles.draw_3d(): each spark a small square, shrinking as it ages.
registry.function("draw_3d", |particles, call, ()| {
    let draws: Vec<BillboardDraw> = particles
        .sparks
        .iter()
        .map(|spark| {
            let size = 0.08 * (1.0 - spark.age / LIFETIME);
            BillboardDraw {
                tint: spark.color,
                ..BillboardDraw::new(spark.position, Size::new(size, size))
            }
        })
        .collect();
    call.canvas()?.draw_billboards(&particles.white, &draws)
});
```

### `BillboardOptions`

```rust
pub struct BillboardOptions {
    pub glow: Color,
    pub in_sight: bool,
}
```

How [`Canvas::draw_billboards_with`](#canvas) draws its billboards: each showing `glow` of its own
colors whatever lights it, as `draw_billboards_glowing`'s do; and if `in_sight`, without the
engine testing each against the view's sight, for a library that has left out those wholly out of
it already with its own [`Sight`](#sight). `BillboardOptions::DEFAULT` draws as `draw_billboards`
does: not glowing, and tested. One out of sight that's drawn anyway shows nothing, but costs the
GPU. Tested or not, a view's billboards of a texture are one draw call.

### `Sight`

What a 3D view can show, from [`Canvas::sight`](#canvas): the sides of what its camera sees, and
in a view with a [sky](graphics.md#sky), how far its fog lets anything show. The engine leaves
out of a view the billboards wholly [out of sight](graphics.md#whats-out-of-sight), and
`sight.hides_billboard(position, size)` is its own test of one, a `BillboardDraw`'s position and
size, so a library that skips what it says is hidden leaves out just what the engine would have.
It's a few nanoseconds; working out each one's sprite and pose, and handing the engine its draw,
may be much more, so a library drawing a crowd, most of it beside the camera, behind it or past
the fog, skips those first. Ask for the sight once a view, after beginning it, not once a
billboard. Its fields are numbers the engine worked out; read them only through its test. A
library that has left out what's out of sight this way can have the engine skip testing each
again, with `in_sight` in [`BillboardOptions`](#billboardoptions) or
[`MeshOptions`](#meshoptions).

```rust
// crowd.draw(): its people, but those out of sight.
registry.function("draw", |crowd, call, ()| {
    let canvas = call.canvas()?;
    let sight = canvas.sight()?;
    crowd.draws.clear();
    for person in &crowd.people {
        let size = Size::new(0.6, 1.8);
        if sight.hides_billboard(person.position, size) {
            continue;
        }
        crowd.draws.push(BillboardDraw::new(person.position, size));
    }
    // Tested already, so the engine needn't test each again.
    let options = BillboardOptions { in_sight: true, ..BillboardOptions::DEFAULT };
    canvas.draw_billboards_with(&crowd.sprite, &crowd.draws, options)
});
```

## Errors and logging

### `Error` and `Result`

```rust
pub struct Error { /* ... */ }
pub type Result<T, E = Error> = std::result::Result<T, E>;
```

An error from a library, which scripts see as a Luau error with its message. Make one with
`Error::new(message)`. Any `std::error::Error` converts to one, so `?` works on other crates'
errors.

A panic in a function, method or hook is caught and becomes an error, `panicked: ...`, rather than
unwinding into the engine.

### `log`

```rust
pub fn log(level: Level, message: &str);
pub enum Level { Error, Warn, Info, Debug, Trace }
```

Logs `message` through the engine, with the tag `native`. The `wingine` executable shows `Info`
and more important messages:

```rust
wingine_native::log(wingine_native::Level::Info, "loaded 12 bullet kinds");
```

## Linking a library in

### `library`

```rust
pub fn library<L: Library>() -> abi::Library;
```

How `L` describes itself to the engine. A Rust program that runs Luau games, such as a test, can
link a library in rather than load it from a file, by passing this to
`wingine::runtime::link_library`:

```rust
wingine::runtime::link_library("particles", wingine_native::library::<Particles>());
```

Games that list `"particles"` then use the linked library in place of a file in their `native`
folder.

## Threads

A game's callbacks run on the thread running that game, and several games may run in one process,
on different threads, as the engine's tests do. A library's state for a game is only ever used on
that game's thread, but anything a library keeps outside it, such as in a `static`, must be
thread-safe.
