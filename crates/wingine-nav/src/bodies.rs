//! Bodies on the plane, sorted into square cells by where they stand, so that a question about a
//! place visits only the bodies near it. Built whole again as they move, for a cost by how many
//! there are, not by how big the plane is.
//!
//! Every answer is the one a uniform grid over the same bounds, in the same cells, would give,
//! in the same order: cell by cell, row by row, and within a cell by index. A uniform grid lists
//! where every cell's bodies start, so building one costs by its cells, and over a city in cells
//! of a body's width that's most of a frame, nearly all of them empty. This sorts the bodies
//! instead, each by its cell and then its index, as one number, so a cell's bodies are a run of
//! the list in the grid's order; and it lists where each row's run starts, a number a row, so a
//! question searches only its own rows.

use crate::area::{Area, Point};

/// Bodies on the plane, by where they stand, sorted into square cells.
#[derive(Clone, Debug)]
pub struct Bodies {
    bounds: Area,
    cell: f32,
    columns: usize,
    rows: usize,
    /// Each body's cell, numbered row by row, above its index: sorted, a cell's bodies are a run,
    /// by index.
    keys: Vec<u64>,
    /// Where each row's run of `keys` starts; one more than there are rows.
    starts: Vec<u32>,
}

impl Bodies {
    /// An empty index over `bounds`, in square cells `cell` across. A body outside the bounds
    /// counts as in the nearest cell inside them.
    ///
    /// # Panics
    ///
    /// If `cell` isn't more than 0, or either isn't finite, or the bounds hold more than 2³²
    /// cells.
    pub fn new(bounds: Area, cell: f32) -> Self {
        let mut bodies = Self {
            bounds,
            cell,
            columns: 0,
            rows: 0,
            keys: Vec::new(),
            starts: Vec::new(),
        };
        bodies.reframe(bounds, cell);
        bodies
    }

    /// Changes the bounds and the cells' size, and empties it, keeping what it allocated.
    ///
    /// # Panics
    ///
    /// As [`Bodies::new`].
    pub fn reframe(&mut self, bounds: Area, cell: f32) {
        assert!(
            cell > 0.0 && cell.is_finite(),
            "a cell must be wider than 0, not {cell}"
        );
        assert!(
            [bounds.min, bounds.max]
                .iter()
                .all(|corner| corner.x.is_finite() && corner.y.is_finite()),
            "the bounds must be finite: {bounds:?}"
        );
        // Truncating a float to an integer is exact.
        let columns = ((bounds.max.x - bounds.min.x) / cell) as usize + 1;
        let rows = ((bounds.max.y - bounds.min.y) / cell) as usize + 1;
        assert!(
            columns as u64 * rows as u64 <= 1 << 32,
            "{columns} by {rows} cells are more than 2^32"
        );
        self.bounds = bounds;
        self.cell = cell;
        self.columns = columns;
        self.rows = rows;
        self.keys.clear();
        self.starts.clear();
        self.starts.resize(rows + 1, 0);
    }

    /// The area it's laid over.
    pub fn bounds(&self) -> Area {
        self.bounds
    }

    /// How wide its cells are.
    pub fn cell(&self) -> f32 {
        self.cell
    }

    /// How many bodies it holds.
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// Sorts `points` into their cells, from scratch: a body's index is its place in `points`.
    /// It keeps what the last build allocated, and no positions, so the caller keeps its own.
    ///
    /// # Panics
    ///
    /// If there are 2³² points or more, more than it can number.
    pub fn build(&mut self, points: &[Point]) {
        assert!(
            u32::try_from(points.len()).is_ok(),
            "{} bodies are more than it can number",
            points.len()
        );
        self.keys.clear();
        self.starts.clear();
        self.starts.resize(self.rows + 1, 0);
        for (index, &point) in points.iter().enumerate() {
            let (column, row) = self.coordinates(point);
            self.starts[row + 1] += 1;
            let cell = (row * self.columns + column) as u64;
            self.keys.push((cell << 32) | index as u64);
        }
        for row in 0..self.rows {
            self.starts[row + 1] += self.starts[row];
        }
        // Every key is its body's own, so however the sort goes about it, the order is one.
        self.keys.sort_unstable();
    }

    /// Calls `visit` with the index of each body in a cell within `radius` of `centre`: cell by
    /// cell, row by row, and within a cell by index, as a uniform grid would. The caller checks
    /// how far each is.
    pub fn near(&self, centre: Point, radius: f32, mut visit: impl FnMut(usize)) {
        if self.keys.is_empty() {
            return;
        }
        let (low_column, low_row) =
            self.coordinates(Point::new(centre.x - radius, centre.y - radius));
        let (high_column, high_row) =
            self.coordinates(Point::new(centre.x + radius, centre.y + radius));
        for row in low_row..=high_row {
            let run = &self.keys[self.starts[row] as usize..self.starts[row + 1] as usize];
            if run.is_empty() {
                continue;
            }
            let first = ((row * self.columns + low_column) as u64) << 32;
            let last = (((row * self.columns + high_column) as u64) << 32) | u64::from(u32::MAX);
            let start = run.partition_point(|&key| key < first);
            for &key in &run[start..] {
                if key > last {
                    break;
                }
                visit((key & u64::from(u32::MAX)) as usize);
            }
        }
    }

    /// The column and row of the cell holding `point`, clamped to the bounds.
    fn coordinates(&self, point: Point) -> (usize, usize) {
        // `max` first, so a point below the bounds, or not a number, is in the first cell.
        let column = ((point.x - self.bounds.min.x) / self.cell).max(0.0) as usize;
        let row = ((point.y - self.bounds.min.y) / self.cell).max(0.0) as usize;
        (column.min(self.columns - 1), row.min(self.rows - 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds() -> Area {
        Area::from_corners(Point::new(-20.0, -20.0), Point::new(20.0, 20.0))
    }

    #[test]
    fn finds_bodies_near_a_place_cell_by_cell_and_by_index() {
        let points = [
            Point::new(0.5, 0.5),
            Point::new(10.0, 10.0),
            Point::new(-0.5, 0.5),
            Point::new(0.2, 0.3),
            Point::new(-9.0, 3.0),
        ];
        let mut bodies = Bodies::new(bounds(), 2.0);
        bodies.build(&points);
        let mut found = Vec::new();
        bodies.near(Point::ZERO, 1.0, |index| found.push(index));
        // The cell left of the origin's first, then the origin's, each by index.
        assert_eq!(found, [2, 0, 3]);
        assert_eq!(bodies.len(), 5);
    }

    #[test]
    fn counts_bodies_outside_the_bounds_in_the_nearest_cell() {
        let mut bodies = Bodies::new(bounds(), 2.0);
        bodies.build(&[Point::new(500.0, -500.0), Point::new(f32::NAN, 0.0)]);
        let mut found = Vec::new();
        bodies.near(Point::new(20.0, -20.0), 1.0, |index| found.push(index));
        assert_eq!(found, [0]);
        found.clear();
        bodies.near(Point::new(-20.0, 0.0), 1.0, |index| found.push(index));
        assert_eq!(found, [1], "what isn't a number is at the least edge");
    }

    #[test]
    fn built_again_forgets_the_bodies_before() {
        let mut bodies = Bodies::new(bounds(), 2.0);
        bodies.build(&[Point::ZERO, Point::ZERO]);
        bodies.build(&[Point::new(5.0, 5.0)]);
        let mut found = Vec::new();
        bodies.near(Point::ZERO, 1.0, |index| found.push(index));
        assert!(found.is_empty());
        bodies.reframe(bounds(), 4.0);
        assert!(bodies.is_empty());
        bodies.near(Point::ZERO, 100.0, |_| panic!("there are none"));
    }

    #[test]
    #[should_panic(expected = "more than 2^32")]
    fn refuses_more_cells_than_it_can_number() {
        let huge = Area::from_corners(Point::ZERO, Point::new(1.0e6, 1.0e6));
        Bodies::new(huge, 0.01);
    }
}
