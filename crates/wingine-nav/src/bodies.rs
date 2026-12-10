//! Bodies on the plane, sorted into square cells by where they stand, so that a question about a
//! place visits only the bodies near it. Built whole again as they move, for a cost by how many
//! there are, not by how big the plane is.
//!
//! Every answer is the one a uniform grid over the same bounds, in the same cells, would give,
//! in the same order: cell by cell, row by row, and within a cell by index. It lists the bodies
//! one of two ways, whichever costs less for the bounds and the bodies it's built with, and
//! answers the same either way:
//!
//! - **By cell**, as a uniform grid does: each body counted into its cell, with where every
//!   cell's run starts, so a question goes straight to its cells' runs. Building it costs by the
//!   cells as well as the bodies, which pays while there are few cells for the bodies and the
//!   list of them is small.
//! - **By row**, past that: the bodies sorted, each by its cell and then its index, as one
//!   number, so a cell's bodies are a run of the list in a grid's order, with where each row's
//!   run starts, so a question searches only its own rows. Building it costs by the bodies, so
//!   over ground kilometres across in cells of a body's width, nearly all of them empty, it costs
//!   what the bodies do, not the ground.

use crate::area::{Area, Point};

/// Listing by cell pays while the bounds have no more than this many cells a body and the list of
/// them is small, no more than [`SMALL`] cells, which a processor's caches hold…
const CELLS_A_BODY: usize = 24;
const SMALL: usize = 1 << 16;
/// …and, however many cells there are, while there are no more than this many a body. All three
/// measured by `benches/nav.rs`.
const CELLS_A_BODY_ANYWHERE: usize = 8;

/// Bodies on the plane, by where they stand, sorted into square cells.
#[derive(Clone, Debug)]
pub struct Bodies {
    bounds: Area,
    cell: f32,
    columns: usize,
    rows: usize,
    /// How many bodies it was last built with.
    count: usize,
    /// Whether they're listed by cell, or by row.
    by_cell: bool,
    /// By row: each body's cell, numbered row by row, above its index, sorted, so a cell's bodies
    /// are a run, by index; and where each row's run starts, one more than there are rows.
    keys: Vec<u64>,
    row_starts: Vec<u32>,
    /// By cell: each body's cell; the bodies, cell by cell and within a cell by index; and where
    /// each cell's run starts, one more than there are cells, and one more again for counting.
    cells: Vec<u32>,
    items: Vec<u32>,
    cell_starts: Vec<u32>,
}

impl Bodies {
    /// An empty index over `bounds`, in square cells `cell` across. A body outside the bounds
    /// counts as in the nearest cell inside them.
    ///
    /// # Panics
    ///
    /// If `cell` isn't more than 0, or either isn't finite, or the bounds' least corner is past
    /// their greatest, or they hold more than 2³² cells.
    pub fn new(bounds: Area, cell: f32) -> Self {
        let mut bodies = Self {
            bounds,
            cell,
            columns: 0,
            rows: 0,
            count: 0,
            by_cell: false,
            keys: Vec::new(),
            row_starts: Vec::new(),
            cells: Vec::new(),
            items: Vec::new(),
            cell_starts: Vec::new(),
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
        let (columns, rows) = bounds.cells(cell);
        self.bounds = bounds;
        self.cell = cell;
        self.columns = columns;
        self.rows = rows;
        self.count = 0;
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
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Sorts `points` into their cells, from scratch: a body's index is its place in `points`.
    /// It lists them by cell or by row, whichever costs less for its bounds and so many bodies,
    /// keeps what the last build allocated, and keeps no positions, so the caller keeps its own.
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
        let cells = self.columns * self.rows;
        let bodies = points.len();
        self.count = bodies;
        self.by_cell = cells <= CELLS_A_BODY_ANYWHERE.saturating_mul(bodies)
            || (cells <= SMALL && cells <= CELLS_A_BODY.saturating_mul(bodies));
        if self.by_cell {
            self.list_by_cell(points);
        } else {
            self.list_by_row(points);
        }
    }

    /// Counts each body into its cell, then puts each in its cell's run, by index: the runs'
    /// starts are counted one cell on, so that putting the bodies in moves each to where the
    /// next cell's run starts.
    fn list_by_cell(&mut self, points: &[Point]) {
        let cells = self.columns * self.rows;
        self.cells.clear();
        self.cell_starts.clear();
        self.cell_starts.resize(cells + 2, 0);
        for &point in points {
            let (column, row) = self.coordinates(point);
            let cell = row * self.columns + column;
            self.cell_starts[cell + 2] += 1;
            self.cells.push(cell as u32);
        }
        for cell in 2..cells + 2 {
            self.cell_starts[cell] += self.cell_starts[cell - 1];
        }
        self.items.clear();
        self.items.resize(points.len(), 0);
        for (index, &cell) in self.cells.iter().enumerate() {
            let next = &mut self.cell_starts[cell as usize + 1];
            self.items[*next as usize] = index as u32;
            *next += 1;
        }
    }

    /// Sorts each body by its cell and then its index, and counts where each row's run starts.
    fn list_by_row(&mut self, points: &[Point]) {
        self.keys.clear();
        self.row_starts.clear();
        self.row_starts.resize(self.rows + 1, 0);
        for (index, &point) in points.iter().enumerate() {
            let (column, row) = self.coordinates(point);
            self.row_starts[row + 1] += 1;
            let cell = (row * self.columns + column) as u64;
            self.keys.push((cell << 32) | index as u64);
        }
        for row in 0..self.rows {
            self.row_starts[row + 1] += self.row_starts[row];
        }
        // Every key is its body's own, so however the sort goes about it, the order is one.
        self.keys.sort_unstable();
    }

    /// Calls `visit` with the index of each body in a cell within `radius` of `centre`: cell by
    /// cell, row by row, and within a cell by index, as a uniform grid would. The caller checks
    /// how far each is. None within a radius less than 0, or one that isn't a number.
    pub fn near(&self, centre: Point, radius: f32, mut visit: impl FnMut(usize)) {
        // Less than nothing would have its least cell past its greatest, a run backwards.
        if self.count == 0 || radius < 0.0 || radius.is_nan() {
            return;
        }
        let (low_column, low_row) =
            self.coordinates(Point::new(centre.x - radius, centre.y - radius));
        let (high_column, high_row) =
            self.coordinates(Point::new(centre.x + radius, centre.y + radius));
        for row in low_row..=high_row {
            let first = row * self.columns + low_column;
            let last = row * self.columns + high_column;
            if self.by_cell {
                // A row's cells are one run, each cell's bodies by index.
                let run = self.cell_starts[first] as usize..self.cell_starts[last + 1] as usize;
                for &item in &self.items[run] {
                    visit(item as usize);
                }
                continue;
            }
            let run = &self.keys[self.row_starts[row] as usize..self.row_starts[row + 1] as usize];
            if run.is_empty() {
                continue;
            }
            let first = (first as u64) << 32;
            let last = ((last as u64) << 32) | u64::from(u32::MAX);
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
    fn lists_by_cell_where_cells_are_few_for_the_bodies_and_by_row_where_they_are_many() {
        let spread = |count: usize, side: f32| -> Vec<Point> {
            (0..count)
                .map(|index| {
                    let along = index as f32 / count as f32;
                    Point::new(along * side, (along * 7919.0).fract() * side)
                })
                .collect()
        };
        let square = |side: f32| Area::from_corners(Point::ZERO, Point::new(side, side));
        let by = |side: f32, count: usize| {
            let mut bodies = Bodies::new(square(side), 2.0);
            bodies.build(&spread(count, side));
            bodies.by_cell
        };
        // A stage's thousand, five cells a body; and a field of 51 by 51 cells, 2,601, with
        // about 24 a body and about 25.
        assert!(by(140.0, 1_000));
        assert!(by(100.0, 109));
        assert!(!by(100.0, 104));
        // Ground kilometres across: 1,201 by 1,201 cells with 2,000 bodies by row; and 801 by
        // 801, 641,601 cells, a list too long to be small, by cell only with eight a body or
        // fewer.
        assert!(!by(2_400.0, 2_000));
        assert!(!by(1_600.0, 30_000));
        assert!(by(1_600.0, 170_000));
        // With none, by row, which has no list of cells to clear.
        assert!(!by(10.0, 0));
    }

    #[test]
    fn finds_nothing_within_less_than_nothing_listed_either_way() {
        // Five bodies are few for the cells, and listed by row; fifty are many, by cell. Along
        // the first row, one in the first cell and the rest by the middle.
        for count in [5, 50] {
            let points: Vec<Point> = (0..count)
                .map(|index| {
                    let x = if index == 0 {
                        -20.0
                    } else {
                        (index % 10) as f32 - 5.0
                    };
                    Point::new(x, -19.0)
                })
                .collect();
            let mut bodies = Bodies::new(bounds(), 2.0);
            bodies.build(&points);
            assert_eq!(bodies.by_cell, count == 50);
            // Past the bounds, where the rows above and below are both the first, and within a
            // cell; and what isn't a number, which places a cell's corners in the first.
            for (centre, radius) in [
                (Point::new(0.0, -500.0), -5.0),
                (Point::ZERO, -0.5),
                (Point::new(-20.0, -19.0), f32::NAN),
            ] {
                bodies.near(centre, radius, |index| {
                    panic!("{index} within {radius} of {centre:?}")
                });
            }
        }
    }

    #[test]
    #[should_panic(expected = "past")]
    fn refuses_bounds_turned_inside_out() {
        // Which counted no cells, and the first body then placed in the last of none.
        let bounds = Area {
            min: Point::new(20.0, -20.0),
            max: Point::new(-20.0, 20.0),
        };
        Bodies::new(bounds, 2.0);
    }

    #[test]
    #[should_panic(expected = "more than 2^32")]
    fn refuses_more_cells_than_it_can_number() {
        let huge = Area::from_corners(Point::ZERO, Point::new(1.0e6, 1.0e6));
        Bodies::new(huge, 0.01);
    }

    #[test]
    #[should_panic(expected = "more than 2^32")]
    fn refuses_a_cell_too_small_to_count() {
        // More cells than a `usize` holds, which a cast to one saturates at rather than says, so
        // that a release build went on to index nothing.
        let field = Area::from_corners(Point::ZERO, Point::new(100.0, 100.0));
        Bodies::new(field, 1e-20);
    }
}
