//! The index of bodies against a uniform grid over the same bounds and cells, over bodies a seed
//! scatters, packs and stacks: the same bodies, in the same order, for every question.

use wingine_nav::{Area, Bodies, Point};

/// Xorshift, so the bodies and the questions are the same on every run.
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 % 100_000) as f32 / 100_000.0
    }

    fn between(&mut self, low: f32, high: f32) -> f32 {
        low + self.next() * (high - low)
    }
}

/// A uniform grid: every cell's run of bodies, listed cell by cell, row by row, each by index,
/// with where each starts. What the index has to answer as.
struct Grid {
    bounds: Area,
    cell: f32,
    columns: usize,
    rows: usize,
    starts: Vec<usize>,
    items: Vec<usize>,
}

impl Grid {
    fn new(bounds: Area, cell: f32, points: &[Point]) -> Self {
        let columns = ((bounds.max.x - bounds.min.x) / cell) as usize + 1;
        let rows = ((bounds.max.y - bounds.min.y) / cell) as usize + 1;
        let mut grid = Self {
            bounds,
            cell,
            columns,
            rows,
            starts: vec![0; columns * rows + 1],
            items: vec![0; points.len()],
        };
        let cells: Vec<usize> = points
            .iter()
            .map(|&point| {
                let (column, row) = grid.coordinates(point);
                row * columns + column
            })
            .collect();
        for &cell in &cells {
            grid.starts[cell + 1] += 1;
        }
        for cell in 0..columns * rows {
            grid.starts[cell + 1] += grid.starts[cell];
        }
        let mut next = grid.starts.clone();
        for (index, &cell) in cells.iter().enumerate() {
            grid.items[next[cell]] = index;
            next[cell] += 1;
        }
        grid
    }

    fn coordinates(&self, point: Point) -> (usize, usize) {
        let column = ((point.x - self.bounds.min.x) / self.cell).max(0.0) as usize;
        let row = ((point.y - self.bounds.min.y) / self.cell).max(0.0) as usize;
        (column.min(self.columns - 1), row.min(self.rows - 1))
    }

    fn near(&self, centre: Point, radius: f32) -> Vec<usize> {
        let (low_column, low_row) =
            self.coordinates(Point::new(centre.x - radius, centre.y - radius));
        let (high_column, high_row) =
            self.coordinates(Point::new(centre.x + radius, centre.y + radius));
        let mut found = Vec::new();
        for row in low_row..=high_row {
            for column in low_column..=high_column {
                let cell = row * self.columns + column;
                found.extend_from_slice(&self.items[self.starts[cell]..self.starts[cell + 1]]);
            }
        }
        found
    }
}

fn bounds() -> Area {
    Area::from_corners(Point::new(-100.0, -60.0), Point::new(100.0, 60.0))
}

/// `count` bodies: some scattered over and past the bounds, some packed in a few crowds, some
/// stacked on one spot, and some on the cells' edges.
fn bodies(seed: u32, count: usize, cell: f32) -> Vec<Point> {
    let mut rng = Rng(seed);
    let crowds: Vec<Point> = (0..4)
        .map(|_| Point::new(rng.between(-90.0, 90.0), rng.between(-50.0, 50.0)))
        .collect();
    (0..count)
        .map(|index| match index % 5 {
            0 | 1 => Point::new(rng.between(-110.0, 110.0), rng.between(-70.0, 70.0)),
            2 => {
                let crowd = crowds[index % crowds.len()];
                crowd + Point::new(rng.between(-3.0, 3.0), rng.between(-3.0, 3.0))
            }
            3 => crowds[0],
            _ => Point::new(
                (rng.between(-50.0, 50.0) / cell).floor() * cell,
                (rng.between(-30.0, 30.0) / cell).floor() * cell,
            ),
        })
        .collect()
}

const CELLS: [f32; 3] = [0.5, 2.0, 8.0];
const RADII: [f32; 6] = [0.0, 0.4, 0.9, 2.0, 8.0, 30.0];

#[test]
fn every_question_visits_what_a_uniform_grid_would_in_its_order() {
    for seed in [3, 17, 101] {
        for cell in CELLS {
            for count in [0, 1, 40, 700] {
                let points = bodies(seed, count, cell);
                let grid = Grid::new(bounds(), cell, &points);
                let mut index = Bodies::new(bounds(), cell);
                index.build(&points);
                assert_eq!(index.len(), count);
                let mut rng = Rng(seed + 1);
                let questions = points.iter().copied().take(120).chain(
                    (0..40)
                        .map(|_| Point::new(rng.between(-120.0, 120.0), rng.between(-80.0, 80.0))),
                );
                for centre in questions {
                    for radius in RADII {
                        let mut found = Vec::new();
                        index.near(centre, radius, |body| found.push(body));
                        assert_eq!(
                            found,
                            grid.near(centre, radius),
                            "seed {seed}, cells of {cell}, {count} bodies, {radius} from {centre:?}"
                        );
                        // And it misses nobody that near.
                        for (body, &point) in points.iter().enumerate() {
                            if (point - centre).length() <= radius {
                                assert!(found.contains(&body), "{body} at {point:?}");
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn built_again_answers_for_the_bodies_given_last() {
    let mut index = Bodies::new(bounds(), 2.0);
    for count in [700, 40, 0, 300] {
        let points = bodies(9, count, 2.0);
        index.build(&points);
        let grid = Grid::new(bounds(), 2.0, &points);
        for centre in [
            Point::ZERO,
            Point::new(-37.5, 12.0),
            Point::new(99.0, -59.0),
        ] {
            let mut found = Vec::new();
            index.near(centre, 9.0, |body| found.push(body));
            assert_eq!(found, grid.near(centre, 9.0));
        }
    }
    // Reframed in larger cells, over other bounds, as a uniform grid of those would.
    let other = Area::from_corners(Point::new(0.0, 0.0), Point::new(50.0, 50.0));
    index.reframe(other, 5.0);
    let points = bodies(9, 300, 5.0);
    index.build(&points);
    let grid = Grid::new(other, 5.0, &points);
    let mut found = Vec::new();
    index.near(Point::new(25.0, 25.0), 12.0, |body| found.push(body));
    assert_eq!(found, grid.near(Point::new(25.0, 25.0), 12.0));
}
