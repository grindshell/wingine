//! What the index and the ways cost, against asking every box. Run with
//! `cargo bench -p wingine-nav`.
//!
//! A field 400 by 600 metres, in cells 8 across, for bodies reaching up to 8 from their middle,
//! with 6 to 400 boxes, 2 to 12 metres by 1 to 7, scattered by a seed over 130 by 200 between
//! 1000 bodies, in rows of ten, and a point 260 metres up the field they're all headed for: a
//! crowd ordered across a ground of walls and buildings. Each case reports the median of
//! [`RUNS`] runs of what a frame of 1000 bodies would ask, or of making the ways.
//!
//! Then the ways over ground 2400 by 1340 metres, of blocks in a grid and of the same with 1,500
//! stalls about it: made whole, and by region at squares 60 to 480 across, doors 16 to 64 apart
//! or at the ends alone, each made, made again for a box taken out, and searched a short way,
//! across a few blocks and across the ground, with how much longer than the shortest they are.
//!
//! Then the index of bodies against a uniform grid, in cells of 2 metres: building each, and
//! every body asking which are in the cells within 0.9 metres of it, as bodies pushing apart
//! would. The bodies are 1000 in rows on a field 200 metres square, 2000 to 20000 scattered over
//! that ground, 2400 by 1340, and 20000 packed into five squares of it 150 across; then
//! scattered over square fields of about 4,000 to 800,000 cells, 4 to 128 cells a body, which is
//! where `Bodies` chooses between listing them by cell, as the grid does, and by row.

use std::hint::black_box;
use std::time::Instant;

use wingine_nav::{Area, Bodies, Obstacles, Point, Way, Ways};

const RUNS: usize = 31;
const BODIES: usize = 1000;
const RADIUS: f32 = 0.4;

fn main() {
    obstacles_and_ways();
    ways_over_blocks();
    index_of_bodies();
}

/// The ways over ground 2400 by 1340 metres: blocks 72 across in a grid, 16 apart, every
/// seventh left out for a square, and then 1,500 stalls 4 by 2.4 scattered over the lanes and
/// squares as well. Made whole, and by region in squares 60 to 480 across with doors 16 to 64
/// apart or at the ends of each open stretch alone: making them, making them again for one box
/// taken out, a way found a short way, across a few blocks and across the ground, and how much
/// longer the ways by region are than the shortest.
fn ways_over_blocks() {
    let ground = Area::from_corners(Point::new(-1200.0, -600.0), Point::new(1200.0, 740.0));
    let mut blocks = Vec::new();
    let mut index = 0;
    let mut y = ground.min.y + 8.0;
    while y + 72.0 < ground.max.y {
        let mut x = ground.min.x + 8.0;
        while x + 72.0 < ground.max.x {
            if index % 7 != 3 {
                blocks.push(Area::from_corners(
                    Point::new(x, y),
                    Point::new(x + 72.0, y + 72.0),
                ));
            }
            index += 1;
            x += 88.0;
        }
        y += 88.0;
    }
    let mut seed = 9_u32;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed % 100_000) as f32 / 100_000.0
    };
    let open = |obstacles: &Obstacles, next: &mut dyn FnMut() -> f32| loop {
        let at = Point::new(
            ground.min.x + next() * (ground.max.x - ground.min.x),
            ground.min.y + next() * (ground.max.y - ground.min.y),
        );
        if obstacles.inside(at, 3.0).is_none() {
            return at;
        }
    };
    let mut plain = Obstacles::new(ground, 10.0, 8.0);
    plain.extend(blocks.iter().copied());
    let mut stalls = plain.clone();
    let scattered: Vec<Area> = (0..1500)
        .map(|_| {
            let at = open(&plain, &mut next);
            Area::from_corners(at, at + Point::new(4.0, 2.4))
        })
        .collect();
    stalls.extend(scattered);

    println!("Ways over blocks on ground 2400 by 1340:");
    for (name, obstacles) in [("blocks", &plain), ("blocks and 1500 stalls", &stalls)] {
        // Pairs of open points, a short way, across a few blocks and across the ground apart.
        let mut pairs: Vec<(&str, Point, Point)> = Vec::new();
        for (kind, least, most) in [
            ("100 m", 60.0, 140.0),
            ("500 m", 400.0, 600.0),
            ("2000 m", 1700.0, 2500.0),
        ] {
            while pairs.iter().filter(|pair| pair.0 == kind).count() < 40 {
                let (a, b) = (open(obstacles, &mut next), open(obstacles, &mut next));
                if (least..most).contains(&(b - a).length()) {
                    pairs.push((kind, a, b));
                }
            }
        }
        println!("{name}, {} boxes:", obstacles.len());
        let started = Instant::now();
        let mut whole = Ways::new(obstacles, RADIUS, 0.6);
        let making = started.elapsed().as_secs_f64() * 1000.0;
        report(
            &format!("making them whole, {} corners, once", whole.len()),
            making,
        );
        let mut way = Way::new();
        let shortest: Vec<f32> = pairs
            .iter()
            .map(|&(_, a, b)| {
                if whole.find(obstacles, a, b, &mut way) {
                    walked(a, &way)
                } else {
                    f32::NAN
                }
            })
            .collect();
        searches(&mut whole, obstacles, &pairs);
        for region in [60.0, 120.0, 240.0, 480.0] {
            for door in [16.0, 32.0, 64.0, f32::INFINITY] {
                let doors = if door.is_finite() {
                    format!("doors {door} apart")
                } else {
                    "doors at the ends".to_string()
                };
                println!(" squares {region} across, {doors}:");
                let mut ways = Ways::by_region(obstacles, RADIUS, 0.6, region, door);
                report(
                    &format!("making them, {} points", ways.len()),
                    time_some(5, || {
                        black_box(Ways::by_region(obstacles, RADIUS, 0.6, region, door));
                    }),
                );
                // One box taken out, and the ways caught up with it.
                let mut fewer = obstacles.clone();
                fewer.remove(blocks.len() / 2);
                report(
                    "making them again for one box taken out",
                    time_some(5, || {
                        let mut again = ways.clone();
                        again.update(&fewer);
                        black_box(again);
                    }),
                );
                searches(&mut ways, obstacles, &pairs);
                let (mut sum, mut most, mut count) = (0.0, 1.0_f32, 0);
                for (index, &(_, a, b)) in pairs.iter().enumerate() {
                    if shortest[index].is_finite() && ways.find(obstacles, a, b, &mut way) {
                        let ratio = walked(a, &way) / shortest[index];
                        sum += ratio;
                        most = most.max(ratio);
                        count += 1;
                    }
                }
                println!(
                    "  the ways {:.3} times the shortest on average, {most:.3} at most",
                    sum / count.max(1) as f32
                );
            }
        }
    }
}

/// The median time of a way found between each kind of `pairs`.
fn searches(ways: &mut Ways, obstacles: &Obstacles, pairs: &[(&str, Point, Point)]) {
    let mut way = Way::new();
    for kind in ["100 m", "500 m", "2000 m"] {
        let mut times: Vec<f64> = pairs
            .iter()
            .filter(|pair| pair.0 == kind)
            .map(|&(_, a, b)| {
                let started = Instant::now();
                black_box(ways.find(obstacles, a, b, &mut way));
                started.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        times.sort_by(f64::total_cmp);
        report(&format!("a way {kind} long"), times[times.len() / 2]);
    }
}

/// How long `way` is, walked from `from`.
fn walked(from: Point, way: &Way) -> f32 {
    let mut at = from;
    let mut length = 0.0;
    for &point in way.points() {
        length += (point - at).length();
        at = point;
    }
    length
}

/// The median of `runs` runs of `run`, in milliseconds, for what's too slow for [`RUNS`].
fn time_some(runs: usize, mut run: impl FnMut()) -> f64 {
    let mut times: Vec<f64> = (0..runs)
        .map(|_| {
            let start = Instant::now();
            run();
            start.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    times.sort_by(f64::total_cmp);
    times[runs / 2]
}

fn obstacles_and_ways() {
    println!("1000 bodies' questions, and the ways, the median of {RUNS} runs:");
    for count in [6, 20, 47, 100, 400] {
        let obstacles = field(count);
        let bodies = bodies(&obstacles);
        let target = Point::new(7.0, -260.0);
        println!("{count} boxes:");

        report(
            "the first in the way, by the cells",
            time(|| {
                for &body in &bodies {
                    black_box(obstacles.first(body, target, RADIUS));
                }
            }),
        );
        report(
            "the first in the way, every box asked",
            time(|| {
                for &body in &bodies {
                    black_box(first_of_all(&obstacles, body, target));
                }
            }),
        );
        report(
            "pushed out, by the cells",
            time(|| {
                for &body in &bodies {
                    let mut at = body;
                    obstacles.push_out(&mut at, RADIUS, |_, _| {});
                    black_box(at);
                }
            }),
        );
        report(
            "pushed out, every box asked",
            time(|| {
                for &body in &bodies {
                    let mut at = body;
                    for (_, area) in obstacles.iter() {
                        area.push_out(&mut at, RADIUS);
                    }
                    black_box(at);
                }
            }),
        );
        report(
            "those within 8, by the cells",
            time(|| {
                for &body in &bodies {
                    let mut near = 0;
                    obstacles.near(body, 8.0, |_, _| near += 1);
                    black_box(near);
                }
            }),
        );
        report(
            "those within 8, every box asked",
            time(|| {
                for &body in &bodies {
                    let near = obstacles
                        .iter()
                        .filter(|(_, area)| area.distance(body) <= 8.0)
                        .count();
                    black_box(near);
                }
            }),
        );

        let mut ways = Ways::new(&obstacles, RADIUS, 0.6);
        report(
            &format!("making the ways, {} corners", ways.len()),
            time(|| {
                black_box(Ways::new(&obstacles, RADIUS, 0.6));
            }),
        );
        let mut way = Way::new();
        let mut found = 0;
        report(
            "1000 ways found, one from each body",
            time(|| {
                found = 0;
                for &body in &bodies {
                    found += usize::from(ways.find(&obstacles, body, target, &mut way));
                }
            }),
        );
        println!("  ({found} of {BODIES} found)");
        report(
            "1000 bodies walking a way: where each heads",
            time(|| {
                for &body in &bodies {
                    black_box(way.clone().toward(&obstacles, body, RADIUS));
                }
            }),
        );
    }
}

/// The index of bodies against a uniform grid, as the module's docs say.
fn index_of_bodies() {
    const CELL: f32 = 2.0;
    const APART: f32 = 0.9;
    println!("Bodies, in cells of {CELL}, the median of {RUNS} runs:");
    let stage = Area::from_corners(Point::new(-100.0, -100.0), Point::new(100.0, 100.0));
    let ground = Area::from_corners(Point::new(-1200.0, -600.0), Point::new(1200.0, 740.0));
    let mut seed = 5_u32;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed % 100_000) as f32 / 100_000.0
    };
    let mut scatter = |count: usize, over: Area| -> Vec<Point> {
        (0..count)
            .map(|_| {
                let (x, y) = (next(), next());
                Point::new(
                    over.min.x + x * (over.max.x - over.min.x),
                    over.min.y + y * (over.max.y - over.min.y),
                )
            })
            .collect()
    };
    let rows: Vec<Point> = (0..1000)
        .map(|index| Point::new((index % 40) as f32 * 1.2 - 24.0, (index / 40) as f32 * 1.2))
        .collect();
    let mut cases = vec![(
        "1000 in rows on a field 200 across".to_string(),
        stage,
        rows,
    )];
    for count in [2_000, 5_000, 10_000, 20_000] {
        cases.push((
            format!("{count} over 2400 by 1340"),
            ground,
            scatter(count, ground),
        ));
    }
    let mut packed = Vec::new();
    for square in 0..5 {
        let x = -1000.0 + square as f32 * 450.0;
        packed.extend(scatter(
            4_000,
            Area::from_corners(Point::new(x, 0.0), Point::new(x + 150.0, 150.0)),
        ));
    }
    cases.push(("20000 packed in five squares".to_string(), ground, packed));
    // Square fields of about 4,000 to 800,000 cells, each with bodies scattered over it, 3 to
    // 128 cells a body, no more, to find where listing by cell stops paying.
    for side in [126.0_f32, 252.0, 510.0, 1022.0, 1796.0] {
        let field = Area::from_corners(Point::ZERO, Point::new(side, side));
        let cells = ((side / CELL) as usize + 1).pow(2);
        for per_body in [3, 8, 16, 32, 64, 128] {
            let count = cells.div_ceil(per_body);
            cases.push((
                format!("{count} over {cells} cells, {per_body} a body"),
                field,
                scatter(count, field),
            ));
        }
    }

    for (name, bounds, points) in &cases {
        println!("{name}:");
        let mut index = Bodies::new(*bounds, CELL);
        report(
            "building the index",
            time(|| index.build(black_box(points))),
        );
        let mut grid = Grid::default();
        report(
            "building a uniform grid",
            time(|| grid.build(*bounds, CELL, black_box(points))),
        );
        report(
            "every body asking, of the index",
            time(|| {
                let mut found = 0;
                for &centre in points {
                    index.near(centre, APART, |other| {
                        found += usize::from((points[other] - centre).length() < APART);
                    });
                }
                black_box(found);
            }),
        );
        report(
            "every body asking, of the grid",
            time(|| {
                let mut found = 0;
                for &centre in points {
                    grid.near(centre, APART, |other| {
                        found += usize::from((points[other] - centre).length() < APART);
                    });
                }
                black_box(found);
            }),
        );
    }
}

/// A uniform grid, rebuilt whole: where every cell's run of bodies starts, cell by cell.
#[derive(Default)]
struct Grid {
    min: Point,
    cell: f32,
    columns: usize,
    rows: usize,
    cells: Vec<usize>,
    starts: Vec<usize>,
    next: Vec<usize>,
    items: Vec<usize>,
}

impl Grid {
    fn build(&mut self, bounds: Area, cell: f32, points: &[Point]) {
        self.min = bounds.min;
        self.cell = cell;
        self.columns = ((bounds.max.x - bounds.min.x) / cell) as usize + 1;
        self.rows = ((bounds.max.y - bounds.min.y) / cell) as usize + 1;
        let count = self.columns * self.rows;
        self.cells.clear();
        for &point in points {
            let (column, row) = self.coordinates(point);
            self.cells.push(row * self.columns + column);
        }
        self.starts.clear();
        self.starts.resize(count + 1, 0);
        for &cell in &self.cells {
            self.starts[cell + 1] += 1;
        }
        for cell in 0..count {
            self.starts[cell + 1] += self.starts[cell];
        }
        self.next.clear();
        self.next.extend_from_slice(&self.starts[..count]);
        self.items.clear();
        self.items.resize(points.len(), 0);
        for (index, &cell) in self.cells.iter().enumerate() {
            self.items[self.next[cell]] = index;
            self.next[cell] += 1;
        }
    }

    fn coordinates(&self, point: Point) -> (usize, usize) {
        let column = ((point.x - self.min.x) / self.cell).max(0.0) as usize;
        let row = ((point.y - self.min.y) / self.cell).max(0.0) as usize;
        (column.min(self.columns - 1), row.min(self.rows - 1))
    }

    fn near(&self, centre: Point, radius: f32, mut visit: impl FnMut(usize)) {
        let (low_column, low_row) =
            self.coordinates(Point::new(centre.x - radius, centre.y - radius));
        let (high_column, high_row) =
            self.coordinates(Point::new(centre.x + radius, centre.y + radius));
        for row in low_row..=high_row {
            for column in low_column..=high_column {
                let cell = row * self.columns + column;
                for &item in &self.items[self.starts[cell]..self.starts[cell + 1]] {
                    visit(item);
                }
            }
        }
    }
}

/// `count` boxes, scattered as `main` says.
fn field(count: usize) -> Obstacles {
    let bounds = Area::from_corners(Point::new(-200.0, -400.0), Point::new(200.0, 200.0));
    let mut obstacles = Obstacles::new(bounds, 8.0, 8.0);
    let mut seed = 7_u32;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed % 10_000) as f32 / 10_000.0
    };
    for _ in 0..count {
        let at = Point::new(-60.0 + next() * 130.0, -230.0 + next() * 200.0);
        let size = Point::new(2.0 + next() * 10.0, 1.0 + next() * 6.0);
        obstacles.add(Area::from_corners(at, at + size));
    }
    obstacles
}

/// Bodies in rows of ten, a metre and a half apart, from the origin down the field, out of any
/// box.
fn bodies(obstacles: &Obstacles) -> Vec<Point> {
    (0..BODIES)
        .map(|index| {
            let mut at = Point::new((index % 10) as f32 * 1.5, (index / 10) as f32 * 1.5);
            obstacles.push_out(&mut at, RADIUS, |_, _| {});
            at
        })
        .collect()
}

fn first_of_all(obstacles: &Obstacles, a: Point, b: Point) -> Option<(usize, f32)> {
    let mut best: Option<(usize, f32)> = None;
    for (id, area) in obstacles.iter() {
        let grown = area.grown(RADIUS);
        if grown.surrounds(a) || grown.surrounds(b) {
            continue;
        }
        if let Some(at) = area.entry(a, b, RADIUS)
            && best.is_none_or(|(_, least)| at < least)
        {
            best = Some((id, at));
        }
    }
    best
}

/// The median of [`RUNS`] runs of `run`, in milliseconds.
fn time(mut run: impl FnMut()) -> f64 {
    let mut times: Vec<f64> = (0..RUNS)
        .map(|_| {
            let start = Instant::now();
            run();
            start.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    times.sort_by(f64::total_cmp);
    times[RUNS / 2]
}

fn report(case: &str, milliseconds: f64) {
    println!("  {case}: {milliseconds:.3} ms");
}
