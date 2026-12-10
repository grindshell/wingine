# `wingine-nav`

A Rust crate of obstacles on a plane, the ways round them, and the bodies on it, for crowds of
bodies that walk among walls and buildings. A [native library](../native-libraries.md) compiles it in, as a game
written in Rust can: it knows nothing of the engine, so nothing of it crosses into Luau, and a
library's tests use it with no engine running. Luau can't reach it.

```toml
[dependencies]
wingine-nav = { path = "path/to/wingine/crates/wingine-nav" }
```

Everything below is in the crate's root, `wingine_nav`. For its full Rust docs, run
`cargo doc --open -p wingine-nav` in the engine's repository.

- [`Point` and `Area`](#point-and-area): places and boxes, and what one box answers
- [`Obstacles`](#obstacles): boxes indexed in cells, and what a body asks of them
- [`Ways`](#ways) and [`Way`](#way): the shortest way round them, and walking it, and
  [by region](#by-region), over ground kilometres across
- [`Bodies`](#bodies): bodies indexed by where they stand, and those near a place
- [The same on every platform](#the-same-on-every-platform)
- [What it costs](#what-it-costs)

It's 2D: a game on the ground of a 3D view gives its `x` and `z` as a point's `x` and `y`.

## `Point` and `Area`

```rust
pub struct Point { pub x: f32, pub y: f32 }
pub struct Area { pub min: Point, pub max: Point }
```

A `Point` is a place or a direction, with `+`, `-`, `*` by a number and `length`. An `Area` is a
box with its sides along the axes, made with `Area::from_corners(a, b)`, whichever two opposite
corners they are. What one box answers by itself:

| Method | Returns |
|---|---|
| `contains(point)` | Whether the point is in it, or on its edge |
| `surrounds(point)` | Whether the point is inside it: its edge isn't |
| `overlaps(other)` | Whether two boxes share any point, an edge's included |
| `grown(margin)` | It, wider by `margin` on every side |
| `distance(point)` | How far the point is from it, 0 inside |
| `entry(a, b, margin)` | Where the way from `a` to `b` first enters it, grown by `margin`, as a share of the way, 0 if `a` is inside: `None` if it never passes through its inside. A way along its edge doesn't |
| `push_out(&mut point, margin)` | Moves a point inside it, grown by `margin`, across the side it's nearest onto the edge, and returns the side's outward direction |
| `corners(margin)` | Its four corners, grown by `margin`: the least, along `x`, the greatest, along `y` |

## `Obstacles`

```rust
let field = Area::from_corners(Point::new(-200.0, -300.0), Point::new(200.0, 300.0));
let mut obstacles = Obstacles::new(field, 8.0, 8.0);
let wall = obstacles.add(Area::from_corners(Point::new(-10.0, -1.0), Point::new(10.0, 1.0)));
```

`Obstacles::new(bounds, cell, reach)` is an empty index over `bounds`, in square cells `cell`
across, for bodies that reach no further than `reach` from their middle. `add` returns a box's
id, how many were added before it, and `extend(areas)` adds many at once, sorting them into the
cells once, and returns their ids; `remove(id)` takes one out, and its id isn't given again. A
box, or the bounds, whose least corner is past its greatest is refused with a panic.
`area(id)`, `iter()` (every box and its id, by id), `len`, `bounds` and `reach` read it back.
`version()` changes with every box added or removed, and `identity()` is the index's own, which
no other has, a clone included: what's made from the boxes knows by the two whether they're the
ones it was made from.

What a body asks of the boxes:

| Method | Answers |
|---|---|
| `first(a, b, radius)` | The first box a body reaching `radius` enters going from `a` to `b`, and how far along, as a share of the way. Boxes either end is inside are passed over. Ties go to the lower id |
| `crossed(a, b, radius, visit)` | Calls `visit(id, share)` with every box the way enters, each once, in an order of the index's own |
| `near(point, reach, visit)` | Calls `visit(id, distance)` with every box within `reach` of the point, by id |
| `inside(point, margin)` | The first box, by id, the point is inside, grown by `margin`: where a body can't stand |
| `push_out(&mut point, radius, out)` | Moves a body out of each box it's inside, by id, as `Area::push_out` does, calling `out(id, side)` for each |

**Every answer is the one asking every box in order of ids would give, to the bit**, whatever
the size of the cells: they only pass over boxes that couldn't change it. So a game can move a
loop over its walls onto the index and play the same. A question about a place, within the
index's reach, asks only the boxes near the place's cell; a question about a way asks those of
the cells along it, near enough the way to be entered, and stops once nothing further on could
come first. A question asked outside the bounds, or further than the reach, asks every box, and
so does a question about a way among 24 boxes or fewer, which it takes less time to ask than to
walk the cells.

Choose a cell about as wide as the reach, and the reach as far as the furthest place question
asks: a unit's cover within 8 metres, say. The cells list each box within the reach of them, so a
long reach in small cells lists each box many times.

## `Ways`

```rust
// Bodies reaching 0.4 from their middle, passing 0.6 further off each corner.
let mut ways = Ways::new(&obstacles, 0.4, 0.6);
let mut way = Way::new();
if ways.find(&obstacles, from, to, &mut way) {
    // way.points(): the corners to pass, then `to`.
}
```

`Ways::new(obstacles, radius, clearance)` is the ways round an index's boxes for bodies reaching
`radius`, through each box's corners, grown by the radius and the clearance, but for those out of
the bounds or where a body can't stand. Where two boxes, grown by the radius, leave a gap no wider
than twice the clearance, a doorway, say, the corners either side would stand past each other, so
**doorways** stand in the middle of the gap instead, at each end of it, and ways through it pass
along its middle. Every two corners that see each other are joined (a visibility graph), and round
boxes no way is shorter than one along those joins.

- `find(obstacles, from, to, &mut way)` fills `way` with the shortest way, and returns false if
  `to` is inside a box or can't be got to. A way in the clear is just `to`. It searches by A*,
  asking whether the start sees a corner and whether a corner sees the end only as it comes to
  each, so it asks about few; a way that doesn't exist takes it longest to find out.
- `reachable(obstacles, from, to)` says whether there's a way at all, without searching: corners
  joined, however far round, are kept in groups, and it asks only which groups each end sees.
- `update(obstacles)` makes the corners again once boxes have been added or removed, which
  `find` and `reachable` call first: so a box removed in the middle of a game opens its ways at
  once, at the cost of making them all again. Asked of another index, a clone included, it makes
  them all again from that one's boxes and bounds.

### By region

```rust
// Ground cut into squares 240 across, doors along their sides no more than 32 apart.
let mut ways = Ways::by_region(&obstacles, 0.4, 0.6, 240.0, 32.0);
```

Making the ways asks of every two corners whether they see each other, and a search starts from
every corner, so both grow with how many corners there are: past a few hundred boxes, as over
ground kilometres across, they're slow.
`Ways::by_region(obstacles, radius, clearance, region, door)` cuts the index's bounds into
squares `region` across, from their least corner, the last row and column cut short, and joins
each corner only to those of its own square and to its **doors**: points along each side it
shares with a square beside it where a body can stand, at the ends of each open stretch of the
side, in by the clearance, and between them no more than `door` apart, or at its middle for a
stretch too narrow for both. A door is a point of both squares, the two joined at no length.

- Making them asks only the pairs within each square, and a box added or taken out makes again
  only the squares it reaches and those across a side from them: made again in part, they're the
  ways made whole, to the bit.
- `find` starts from the points of the start's square alone, and asks only those of the end's
  whether they see the end, so a search goes about as far round as its way needs. A body inside a
  box walks out of it, as `first` passes over a box either end is inside, and the box may cover
  its whole square, so from inside a box a search starts from the squares round it too.
- There are at most 2³² squares, and doors along a side, as for the cells of an index: more
  panics, saying how many.
- A way is the shortest through the corners and the doors, which may be a little longer than the
  shortest of all, where it crosses a side away from a door, or a little shorter, a door standing
  only the radius off a box where a corner stands the clearance further. `Way::toward` heads past
  a point once a body sees the one after it, which straightens most of the difference as it
  walks.
- No way is found where none is, nor missed where one is, but through a gap narrower than nothing
  once the boxes either side are grown by the radius.
- `regions()` is how many squares there are, and `len()` counts each door once a square.

Squares as wide as the bounds are one square, which is `Ways::new`: its ways, to the bit.

`Obstacles::extend(areas)` adds many boxes at once, sorting them into the cells once, where adding
them one at a time sorts every box again each time. It returns their ids.

## `Way`

A way found, kept by whatever walks it and handed to `find` again for the next. `points()` is
what's left of it, `end()` where it ends, `is_empty()` whether there's nowhere to go, and
`clear()` forgets it.

`way.toward(obstacles, at, radius)` is where a body at `at` heads: the point it heads for, or one
further on, once the body is within `radius` of that point or sees the one after it. So a body
pushed aside by the crowd still takes the straightest line it can, asking one question a frame.

## `Bodies`

```rust
let field = Area::from_corners(Point::new(-1200.0, -600.0), Point::new(1200.0, 740.0));
// Cells 2 across, about a body's reach and its neighbours'.
let mut bodies = Bodies::new(field, 2.0);
// Every frame, from where every body stands now: a body's index is its place in the list.
bodies.build(&positions);
bodies.near(positions[0], 0.9, |other| {
    // The caller measures: `near` visits whoever is in the cells.
    if other != 0 && (positions[other] - positions[0]).length() < 0.9 { /* .. */ }
});
```

`Bodies::new(bounds, cell)` is an empty index over `bounds`, in square cells `cell` across, of at
most 2³² cells; a body outside the bounds counts as in the nearest cell inside them.
`reframe(bounds, cell)` changes both and empties it. `build(points)` sorts the points into their
cells from scratch, keeping no positions, so a game keeps its own and builds again each frame as
its bodies move. `len`, `is_empty`, `bounds` and `cell` read it back.

`near(centre, radius, visit)` calls `visit(index)` with each body in a cell within `radius` of
`centre`, **cell by cell, row by row, and within a cell by index: the bodies, and the order, a
uniform grid of the same bounds and cells would give.** A game that sums what its bodies do to
each other in that order, as pushing apart does, can move a grid of its own onto it and play the
same, to the bit. A radius less than 0, or one that isn't a number, has none within it.

It lists the bodies one of two ways at each `build`, whichever costs less for its bounds and so
many bodies, and answers the same either way:

- **By cell**, as a uniform grid does, where every cell's run starts, so a question goes
  straight to its cells. Building it costs by the cells as well as the bodies: over ground
  kilometres across in cells of a body's width, most of a millisecond and more, however few
  bodies there are. It lists by cell while the bounds have no more than 24 cells a body and no
  more than 65,536 in all, or no more than 8 a body however many: a stage's field, say, or a
  crowd packed close.
- **By row**, past that: the bodies sorted, each by its cell and then its index, with where each
  row's run starts, so building costs by the bodies, and a question searches its own rows. Asking
  is about what a grid's is with bodies spread out, and up to twice where they're packed.

## The same on every platform

The crate uses `f32`, and `f64` where a sum along a way would drift, and only `+`, `-`, `*`, `/`
and `sqrt`, keeps every list in order, and settles every tie by the lower id or corner, so the
same boxes and questions give the same answers on every platform, as a game that replays needs. A test pins the ways found over seeded fields to
one number, the same on Windows and Linux, and another the ways by region.

## What it costs

`cargo bench -p wingine-nav` times a field 400 by 600 metres in cells of 8, with boxes 2 to 12
metres by 1 to 7 scattered over 130 by 200 between 1000 bodies and a point 260 metres up the field
they're all headed for. Medians on a Ryzen 7 5800X, for what 1000 bodies ask:

| Boxes | `first`, by the cells | Every box asked | `push_out`, by the cells | Every box asked | `near` 8, by the cells | Every box asked |
|---:|---:|---:|---:|---:|---:|---:|
| 20 | 0.051 ms | 0.098 ms | 0.007 ms | 0.014 ms | 0.006 ms | 0.033 ms |
| 47 | 0.100 ms | 0.227 ms | 0.007 ms | 0.034 ms | 0.005 ms | 0.078 ms |
| 100 | 0.075 ms | 0.494 ms | 0.007 ms | 0.068 ms | 0.006 ms | 0.163 ms |
| 400 | 0.098 ms | 2.074 ms | 0.007 ms | 0.260 ms | 0.005 ms | 0.643 ms |

And the ways, made, and found from each of the 1000 bodies:

| Boxes | Corners | Making them | 1000 ways found |
|---:|---:|---:|---:|
| 20 | 80 | 0.47 ms | 1.7 ms |
| 47 | 182 | 2.0 ms | 5.9 ms |
| 100 | 359 | 7.4 ms | 31.7 ms |
| 400 | 928 | 80 ms | 560 ms |

And over ground 2400 by 1340 metres: blocks 72 across in a grid 16 apart, every seventh
left out for a square, 347 of them, and then with 1,500 stalls 4 by 2.4 scattered over its lanes
and squares, 1,847 boxes. The ways made whole, and by region with doors no more than 32 apart:
making them, making them again for one box taken out, a way found 100 metres long and 2,000 (the
median of 40), and how long the ways by region are against the shortest, on average and at most.

| Boxes | Squares | Making them | One box out | A way of 100 m | Of 2000 m | Against the shortest |
|---:|---|---:|---:|---:|---:|---|
| 347 | whole | 104 ms | 104 ms | 0.001 ms | 0.35 ms | |
| 347 | 120 across | 5.5 ms | 0.9 ms | 0.001 ms | 0.18 ms | 1.004, 1.04 |
| 347 | 240 across | 6.9 ms | 1.7 ms | 0.001 ms | 0.18 ms | 1.001, 1.03 |
| 1,847 | whole | 1,934 ms | 1,934 ms | 0.103 ms | 1.89 ms | |
| 1,847 | 60 across | 22 ms | 3.1 ms | 0.008 ms | 0.76 ms | 1.010, 1.06 |
| 1,847 | 120 across | 35 ms | 2.9 ms | 0.009 ms | 0.71 ms | 1.005, 1.04 |
| 1,847 | 240 across | 69 ms | 14 ms | 0.011 ms | 0.78 ms | 1.002, 1.03 |
| 1,847 | 480 across | 177 ms | 67 ms | 0.024 ms | 0.96 ms | 1.001, 1.02 |

Doors at the ends of each open stretch alone make ways up to two thirds longer in squares 120
across, and doors 16 apart cost a third more to make for ways little shorter than 32's.

Making the ways asks of every two corners whether they see each other, so it grows with the
square of the corners, and searches grow with their joins: past a hundred boxes, a game finds a
way for a group, not for each of its bodies.

And `Bodies`, in cells of 2, against a uniform grid of the same cells that keeps what it
allocated between builds: building each, and every body asking which are in the cells within 0.9
of it, as bodies pushing apart do. The bodies are 1000 in rows 1.2 apart on a field 200 across,
2000 to 20000 scattered over that ground, 2400 by 1340, and 20000 packed into five squares of it
150 across; then scattered over square fields of 4,096 to 808,201 cells, a few of which are here:

| Bodies | Listed | Building the index | Building a grid | Every body asking, of the index | Of the grid |
|---|---|---:|---:|---:|---:|
| 1000 in rows on a field 200 across | by cell | 0.012 ms | 0.012 ms | 0.026 ms | 0.028 ms |
| 2000 over 2400 by 1340 | by row | 0.019 ms | 1.194 ms | 0.038 ms | 0.039 ms |
| 5000 over 2400 by 1340 | by row | 0.049 ms | 1.302 ms | 0.142 ms | 0.137 ms |
| 10000 over 2400 by 1340 | by row | 0.103 ms | 1.496 ms | 0.327 ms | 0.308 ms |
| 20000 over 2400 by 1340 | by row | 0.235 ms | 1.844 ms | 0.710 ms | 0.651 ms |
| 20000 packed in five squares | by row | 0.227 ms | 1.423 ms | 1.247 ms | 0.726 ms |
| 2048 over 65,536 cells, 32 a body | by row | 0.019 ms | 0.192 ms | 0.044 ms | 0.037 ms |
| 4096 over 65,536 cells, 16 a body | by cell | 0.060 ms | 0.236 ms | 0.066 ms | 0.091 ms |
| 16384 over 262,144 cells, 16 a body | by row | 0.179 ms | 0.929 ms | 0.619 ms | 0.531 ms |
| 32768 over 262,144 cells, 8 a body | by cell | 0.897 ms | 1.377 ms | 0.959 ms | 1.202 ms |
| 101026 over 808,201 cells, 8 a body | by cell | 2.657 ms | 4.241 ms | 3.188 ms | 3.862 ms |

Where it's chosen, each way built and asked cost less, together, than the other: by cell, about
half as much to ask, packed in rows on a field 200 across, 0.039 ms against 0.054 by row; and by
row, over ground 2400 by 1340 with 2000 bodies, 0.060 ms against 0.714 by cell.
