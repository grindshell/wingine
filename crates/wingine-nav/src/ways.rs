//! The ways round an index's boxes: the boxes' corners, a little way out, and which of them see
//! each other, searched for the shortest way between two points.
//!
//! Round boxes, no way is shorter than one from corner to corner, so the corners are all a way
//! needs (a visibility graph). A corner stands the clearance off its box, so where two boxes leave
//! a gap a body fits through but too narrow for the clearance off each, their corners would stand
//! past each other, and no way between them pass through: **doorways** stand in the middle of it
//! instead, at each end of it. Every two corners that see each other are joined: leaving out the
//! joins a way could never turn at would make fewer, but the ways found among the boxes a seed
//! scatters were then longer, now and then, than the shortest. Corners joined, however far round,
//! are kept in groups, so a way that doesn't exist can be known without searching for it
//! ([`Ways::reachable`]).
//!
//! A search runs A* from every corner the start might see, with the straight line to the end as
//! its guess, taking the lower-numbered corner of two as near. It asks whether the start sees a
//! corner, and whether a corner sees the end, only as it comes to the corner, so it asks about few
//! of them: most are further round than the way it finds.
//!
//! **By region** ([`Ways::by_region`]), the bounds are cut into squares, and a corner is joined
//! only to those of its own square, and to **doors**: points along each side two squares share
//! where a body can stand, at the ends of each open stretch of it and between them. A door is in
//! both squares, as a point of each, the two joined at no length. Making the ways then asks only
//! the pairs within each square, a box added or taken out makes again only the squares it reaches
//! and those beside them, and a search starts from the start's square alone, or from inside a
//! box, which may cover all of it, from the squares round the box too, and asks only the end's
//! whether they see the end, so it goes about as far round as its way needs. The ways are
//! the shortest through the corners and the doors, which may be a little longer than the shortest
//! of all, where one crosses a side away from a door. One square is the ways made whole, to the
//! bit: [`Ways::new`].

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use crate::area::{Area, Point};
use crate::obstacles::Obstacles;

/// No point, in a list of them.
const NONE: u32 = u32::MAX;

/// How many squares, or doors along a side, there may be at most: as many as a `u32` numbers.
const MOST: f64 = (1u64 << 32) as f64;

/// The sides of a square, by their number: toward `-x`, toward `+x`, toward `-y` and toward
/// `+y`. A side's opposite is the one the square beside it across that side has there.
const SIDES: usize = 4;

fn opposite(side: usize) -> usize {
    side ^ 1
}

/// How many columns and rows of squares `region` across `bounds` are cut into: as many as each
/// span holds, the last cut short, and at least one. Panics, saying how many, if there'd be more
/// than 2³² squares, or doors `door` apart along a side, as nothing could number them.
///
/// Each span is divided in `f32`, as the squares are placed, and a quotient too large to count
/// is counted in `f64`, as a cast to `usize` saturates at its most rather than says, and one
/// more overflows.
fn cut(bounds: Area, region: f32, door: f32) -> (usize, usize) {
    let count = |span: f32| {
        let quotient = span / region;
        if f64::from(quotient) >= MOST {
            return f64::from(quotient) + 1.0;
        }
        let whole = quotient as u64;
        let count = if (whole as f32) * region < span {
            whole + 1
        } else {
            whole.max(1)
        };
        count as f64
    };
    let spans = [bounds.max.x - bounds.min.x, bounds.max.y - bounds.min.y];
    let [across, down] = spans.map(count);
    assert!(
        across * down <= MOST,
        "{across} by {down} squares are more than 2^32"
    );
    // A stretch of a side is no longer than the side, and holds as many doors as it does, and
    // one more at its end.
    let side = region.min(spans[0].max(spans[1]));
    let doors = f64::from(side / door) + 2.0;
    assert!(
        doors <= MOST,
        "{doors} doors along a side are more than 2^32"
    );
    (across as usize, down as usize)
}

/// The ways round an index's boxes for bodies reaching `radius` from their middle, passing
/// `clearance` further off each corner.
#[derive(Clone, Debug)]
pub struct Ways {
    radius: f32,
    clearance: f32,
    /// How wide each square is, and how far apart its doors along a side are at most.
    region: f32,
    door: f32,
    /// The index the squares are of, by its identity and version, and the boxes they were made
    /// from, by id.
    made_of: Option<(u64, u64)>,
    made_from: Vec<(usize, Area)>,
    /// The bounds the squares are cut from, and how many columns and rows of them.
    bounds: Area,
    columns: usize,
    rows: usize,
    squares: Vec<Square>,
    /// Every square's points, square by square, row by row: where each square's start, and one
    /// past the last.
    offsets: Vec<u32>,
    points: Vec<Point>,
    /// Each point's joins, as runs of `joined` and `lengths`, from `starts[point]` up to the next
    /// point's.
    starts: Vec<u32>,
    joined: Vec<u32>,
    lengths: Vec<f32>,
    /// Each point's square, and for a door the same door of the square across its side.
    homes: Vec<u32>,
    twins: Vec<u32>,
    /// Each point's group: the lowest point it's joined to, however far round.
    groups: Vec<u32>,
    search: Search,
}

/// What a square holds: its points, the corners in it by their box's id and then its doors, and
/// their joins, by their number in it.
#[derive(Clone, Debug, Default)]
struct Square {
    points: Vec<Point>,
    /// Each side's doors among its points: where they start and how many.
    sides: [(u32, u32); SIDES],
    starts: Vec<u32>,
    joined: Vec<u32>,
    lengths: Vec<f32>,
}

/// What a search keeps, kept between searches so they don't allocate.
#[derive(Clone, Debug, Default)]
struct Search {
    /// How far each point is from the start, by the best way so far that it's known to see.
    cost: Vec<f32>,
    /// The point each was come to from, or `NONE` for one the start sees.
    came: Vec<u32>,
    closed: Vec<bool>,
    /// Which groups have a point that sees the end, for `reachable`.
    groups: Vec<bool>,
    open: BinaryHeap<Open>,
    /// The squares it starts in, ascending.
    seeds: Vec<u32>,
}

/// A point to search on from, by how long a way through it could be at least.
#[derive(Clone, Copy, Debug)]
struct Open {
    least: f32,
    corner: u32,
    /// Whether it's straight from the start, which isn't known to see it yet.
    direct: bool,
}

impl PartialEq for Open {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Open {}

impl PartialOrd for Open {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Open {
    /// The least first, out of a heap that gives the greatest; of two as short, the lower point,
    /// and of one point's two, the one straight from the start.
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .least
            .total_cmp(&self.least)
            .then(other.corner.cmp(&self.corner))
            .then(self.direct.cmp(&other.direct))
    }
}

impl Ways {
    /// The ways round the boxes of `obstacles` for bodies reaching `radius` from their middle,
    /// passing `clearance` further off each corner, made whole: every two corners that see each
    /// other joined. Through a gap between two boxes narrower than twice the clearance, as each
    /// grows by the radius, ways pass along its middle.
    ///
    /// # Panics
    ///
    /// If `radius` or `clearance` is less than 0, or either isn't finite.
    pub fn new(obstacles: &Obstacles, radius: f32, clearance: f32) -> Self {
        Self::by_region(obstacles, radius, clearance, f32::INFINITY, f32::INFINITY)
    }

    /// The ways round the boxes of `obstacles`, as [`new`](Self::new) makes them, but with the
    /// index's bounds cut into squares `region` across, counted from their least corner, the last
    /// row and column cut short. Each corner is joined to those of its own square that it sees,
    /// and to the doors on its sides: points along each side where a body reaching `radius` can
    /// stand, at each end of each open stretch of it, in by `clearance`, and between them no
    /// further than `door` apart, or at its middle alone, for a stretch too narrow for both.
    ///
    /// Squares as wide as the bounds are one square, and its ways are `new`'s, to the bit.
    ///
    /// # Panics
    ///
    /// If `radius` or `clearance` is less than 0, or either isn't finite, or `region` or `door`
    /// isn't more than 0, or there'd be more than 2³² squares, or doors along a side.
    pub fn by_region(
        obstacles: &Obstacles,
        radius: f32,
        clearance: f32,
        region: f32,
        door: f32,
    ) -> Self {
        assert!(
            radius >= 0.0 && radius.is_finite(),
            "a radius can't be less than 0: {radius}"
        );
        assert!(
            clearance >= 0.0 && clearance.is_finite(),
            "a clearance can't be less than 0: {clearance}"
        );
        assert!(region > 0.0, "a square must be wider than 0, not {region}");
        assert!(door > 0.0, "doors must be further apart than 0, not {door}");
        let bounds = obstacles.bounds();
        let (columns, rows) = cut(bounds, region, door);
        let mut ways = Self {
            radius,
            clearance,
            region,
            door,
            made_of: None,
            made_from: Vec::new(),
            bounds,
            columns,
            rows,
            squares: Vec::new(),
            offsets: Vec::new(),
            points: Vec::new(),
            starts: Vec::new(),
            joined: Vec::new(),
            lengths: Vec::new(),
            homes: Vec::new(),
            twins: Vec::new(),
            groups: Vec::new(),
            search: Search::default(),
        };
        ways.update(obstacles);
        ways
    }

    /// How many points its ways turn at: every square's corners, and each door once a square.
    pub fn len(&self) -> usize {
        self.points.len()
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// How many squares its bounds are cut into.
    pub fn regions(&self) -> usize {
        self.columns * self.rows
    }

    /// Catches up with boxes added to `obstacles` or taken out since it was made, or last caught
    /// up: the squares each reaches, and those beside them, made again. Asked of another index, a
    /// clone's included, it's made again whole, its bounds cut again. `find` and `reachable`
    /// call it first.
    ///
    /// # Panics
    ///
    /// As [`by_region`](Self::by_region), if another index's bounds hold too many squares.
    pub fn update(&mut self, obstacles: &Obstacles) {
        let index = (obstacles.identity(), obstacles.version());
        if self.made_of == Some(index) {
            return;
        }
        let whole = self.made_of.is_none_or(|(identity, _)| identity != index.0);
        self.made_of = Some(index);
        let now: Vec<(usize, Area)> = obstacles.iter().collect();
        if whole {
            // Another index's ids are no others', and its bounds may be cut otherwise.
            if obstacles.bounds() != self.bounds {
                self.bounds = obstacles.bounds();
                (self.columns, self.rows) = cut(self.bounds, self.region, self.door);
            }
            let every = vec![true; self.regions()];
            self.make(obstacles, &every);
        } else {
            // The boxes added or taken out since, from the two lists by id.
            let mut changed = Vec::new();
            let (mut i, mut j) = (0, 0);
            loop {
                match (self.made_from.get(i), now.get(j)) {
                    (Some(&(a, _)), Some(&(b, _))) if a == b => {
                        i += 1;
                        j += 1;
                    }
                    (Some(&(a, area)), Some(&(b, _))) if a < b => {
                        changed.push(area);
                        i += 1;
                    }
                    (Some(&(_, area)), None) => {
                        changed.push(area);
                        i += 1;
                    }
                    (_, Some(&(_, area))) => {
                        changed.push(area);
                        j += 1;
                    }
                    (None, None) => break,
                }
            }
            let mut redo = vec![false; self.regions()];
            for area in changed {
                self.reached(area, |square| redo[square] = true);
            }
            self.make(obstacles, &redo);
        }
        self.made_from = now;
    }

    /// Calls `visit` with each square the box `area` reaches, as far off it as its corners and
    /// doorways stand, and a little more, and each across a side from them: those whose points
    /// it may change.
    fn reached(&self, area: Area, mut visit: impl FnMut(usize)) {
        let reach = area.grown(self.radius + self.clearance + 0.01);
        let (low_column, low_row) = self.square_at(reach.min);
        let (high_column, high_row) = self.square_at(reach.max);
        for row in low_row.saturating_sub(1)..=(high_row + 1).min(self.rows - 1) {
            for column in low_column.saturating_sub(1)..=(high_column + 1).min(self.columns - 1) {
                let within_rows = (low_row..=high_row).contains(&row);
                let within_columns = (low_column..=high_column).contains(&column);
                if within_rows || within_columns {
                    visit(row * self.columns + column);
                }
            }
        }
    }

    /// The squares a search from `from` starts in, ascending, into the search's `seeds`: its own,
    /// and where it's inside boxes, grown by the radius, every square [`reached`](Self::reached)
    /// by each. A body inside a box walks out of it, as [`Obstacles::first`] passes over a box
    /// either end is inside, and the box may cover all of its square, leaving nothing in it to
    /// start from.
    fn seed(&mut self, obstacles: &Obstacles, from: Point) {
        let mut seeds = std::mem::take(&mut self.search.seeds);
        seeds.clear();
        seeds.push(self.square_of(from) as u32);
        if self.regions() > 1 {
            obstacles.near(from, self.radius, |id, _| {
                let area = obstacles.area(id).expect("a box near is there");
                if area.grown(self.radius).surrounds(from) {
                    self.reached(area, |square| seeds.push(square as u32));
                }
            });
            seeds.sort_unstable();
            seeds.dedup();
        }
        self.search.seeds = seeds;
    }

    /// The column and row of the square `point` is in: the one after a side it's on, and the
    /// nearest for a point outside the bounds.
    fn square_at(&self, point: Point) -> (usize, usize) {
        let along = |value: f32, low: f32, count: usize| {
            let at = ((value - low) / self.region).max(0.0) as usize;
            at.min(count - 1)
        };
        (
            along(point.x, self.bounds.min.x, self.columns),
            along(point.y, self.bounds.min.y, self.rows),
        )
    }

    fn square_of(&self, point: Point) -> usize {
        let (column, row) = self.square_at(point);
        row * self.columns + column
    }

    /// The square at `column` and `row`, as the bounds cut it: the last row and column cut
    /// short, at the bounds' edge.
    fn square_area(&self, column: usize, row: usize) -> Area {
        let edge = |index: usize, low: f32| {
            if index == 0 {
                low
            } else {
                low + index as f32 * self.region
            }
        };
        let (min, max) = (self.bounds.min, self.bounds.max);
        let x1 = if column + 1 == self.columns {
            max.x
        } else {
            edge(column + 1, min.x)
        };
        let y1 = if row + 1 == self.rows {
            max.y
        } else {
            edge(row + 1, min.y)
        };
        Area {
            min: Point::new(edge(column, min.x), edge(row, min.y)),
            max: Point::new(x1, y1),
        }
    }

    /// The square across side `side` of the square at `column` and `row`, if there's one.
    fn beside(&self, column: usize, row: usize, side: usize) -> Option<usize> {
        let (column, row) = match side {
            0 => (column.checked_sub(1)?, row),
            1 => (column + 1, row),
            2 => (column, row.checked_sub(1)?),
            _ => (column, row + 1),
        };
        (column < self.columns && row < self.rows).then(|| row * self.columns + column)
    }

    /// Makes again each square `redo` marks, from the boxes of `obstacles`, then lays every
    /// square's points and joins out together.
    fn make(&mut self, obstacles: &Obstacles, redo: &[bool]) {
        if self.squares.len() != self.regions() {
            self.squares = vec![Square::default(); self.regions()];
        }
        // The corners in each square made again, by their box's id, each box's doorways after
        // its corners.
        let out = self.radius + self.clearance;
        let mut corners: Vec<Vec<Point>> = vec![Vec::new(); self.regions()];
        let mut doorways = Vec::new();
        for (id, area) in obstacles.iter() {
            // A box's doorways are no further off it than its corners.
            doorways.clear();
            let reach = area.grown(out);
            if self.clearance > 0.0 && reach.overlaps(self.bounds) && self.meets(redo, reach) {
                self.doorways(obstacles, id, area, &mut doorways);
            }
            for at in area
                .corners(out)
                .into_iter()
                .chain(doorways.iter().copied())
            {
                let square = self.square_of(at);
                if redo[square]
                    && self.bounds.contains(at)
                    && obstacles.inside(at, self.radius).is_none()
                {
                    corners[square].push(at);
                }
            }
        }
        for (index, corners) in corners.into_iter().enumerate() {
            if redo[index] {
                self.squares[index] = self.square(obstacles, index, corners);
            }
        }
        self.lay_out();
    }

    /// Whether `area` meets a square `redo` marks.
    fn meets(&self, redo: &[bool], area: Area) -> bool {
        let (low_column, low_row) = self.square_at(area.min);
        let (high_column, high_row) = self.square_at(area.max);
        (low_row..=high_row)
            .any(|row| (low_column..=high_column).any(|column| redo[row * self.columns + column]))
    }

    /// Adds to `points` the doorways between the box `id`, `area`, and each box after it, where
    /// the two, grown by the radius, have a gap between them no wider than twice the clearance:
    /// too narrow for the corners either side, the clearance off each box, to stand in it, so
    /// they'd stand past each other and no way between them would pass through. Doorways stand in
    /// the middle of it instead, as doors on a stretch too narrow for two do. Across a gap where
    /// the two face each other along an axis, one at each end of the stretch they face each other
    /// along, the clearance past it; at one between a corner of each, one between the two.
    fn doorways(&self, obstacles: &Obstacles, id: usize, area: Area, points: &mut Vec<Point>) {
        let (radius, clearance) = (self.radius, self.clearance);
        let widest = 2.0 * clearance;
        let grown = area.grown(radius);
        obstacles.overlapping(area.grown(2.0 * (radius + clearance)), |other_id, other| {
            if other_id <= id {
                return;
            }
            let other = other.grown(radius);
            // How far apart they are along an axis, less than 0 where they overlap along it, and
            // where the middle of the gap is.
            let gap = |low: f32, high: f32, other_low: f32, other_high: f32| {
                if other_low >= high {
                    (other_low - high, (high + other_low) / 2.0)
                } else {
                    (low - other_high, (other_high + low) / 2.0)
                }
            };
            let (across_x, middle_x) = gap(grown.min.x, grown.max.x, other.min.x, other.max.x);
            let (across_y, middle_y) = gap(grown.min.y, grown.max.y, other.min.y, other.max.y);
            if across_x > widest || across_y > widest || (across_x <= 0.0 && across_y <= 0.0) {
                return;
            }
            if across_x > 0.0 && across_y > 0.0 {
                points.push(Point::new(middle_x, middle_y));
            } else if across_y > 0.0 {
                let (low, high) = (grown.min.x.max(other.min.x), grown.max.x.min(other.max.x));
                points.push(Point::new(low - clearance, middle_y));
                points.push(Point::new(high + clearance, middle_y));
            } else {
                let (low, high) = (grown.min.y.max(other.min.y), grown.max.y.min(other.max.y));
                points.push(Point::new(middle_x, low - clearance));
                points.push(Point::new(middle_x, high + clearance));
            }
        });
    }

    /// The square `index`, holding `corners`: those and the doors on its sides, and every two of
    /// them that see each other joined.
    fn square(&self, obstacles: &Obstacles, index: usize, corners: Vec<Point>) -> Square {
        let (column, row) = (index % self.columns, index / self.columns);
        let area = self.square_area(column, row);
        let mut points = corners;
        let mut sides = [(0, 0); SIDES];
        for (side, doors) in sides.iter_mut().enumerate() {
            let start = points.len() as u32;
            if self.beside(column, row, side).is_some() {
                let (a, b) = match side {
                    0 => (area.min, Point::new(area.min.x, area.max.y)),
                    1 => (Point::new(area.max.x, area.min.y), area.max),
                    2 => (area.min, Point::new(area.max.x, area.min.y)),
                    _ => (Point::new(area.min.x, area.max.y), area.max),
                };
                self.doors(obstacles, a, b, &mut points);
            }
            *doors = (start, points.len() as u32 - start);
        }

        let count = points.len();
        let mut joins: Vec<Vec<(u32, f32)>> = vec![Vec::new(); count];
        for (i, &a) in points.iter().enumerate() {
            for (j, &b) in points.iter().enumerate().skip(i + 1) {
                if obstacles.first(a, b, self.radius).is_none() {
                    let length = (b - a).length();
                    joins[i].push((j as u32, length));
                    joins[j].push((i as u32, length));
                }
            }
        }
        let mut square = Square {
            points,
            sides,
            ..Square::default()
        };
        for list in &joins {
            square.starts.push(square.joined.len() as u32);
            for &(point, length) in list {
                square.joined.push(point);
                square.lengths.push(length);
            }
        }
        square.starts.push(square.joined.len() as u32);
        square
    }

    /// Adds to `points` the doors along the side from `a` to `b`, which runs along an axis, `a`
    /// the lesser end: where a body can stand on it, the open stretches between the boxes its way
    /// passes through, grown by the radius.
    fn doors(&self, obstacles: &Obstacles, a: Point, b: Point, points: &mut Vec<Point>) {
        let along_x = a.y == b.y;
        let (start, end) = if along_x { (a.x, b.x) } else { (a.y, b.y) };
        let mut blocked: Vec<(f32, f32)> = Vec::new();
        obstacles.crossed(a, b, self.radius, |id, _| {
            let area = obstacles
                .area(id)
                .expect("a box a way crosses is there")
                .grown(self.radius);
            blocked.push(if along_x {
                (area.min.x, area.max.x)
            } else {
                (area.min.y, area.max.y)
            });
        });
        blocked.sort_by(|p, q| p.0.total_cmp(&q.0).then(p.1.total_cmp(&q.1)));
        let at_place = |value: f32| {
            if along_x {
                Point::new(value, a.y)
            } else {
                Point::new(a.x, value)
            }
        };
        let mut stretch = |low: f32, high: f32| {
            if high <= low {
                return;
            }
            let inset = self.clearance;
            let mut places = Vec::new();
            if high - low > 2.0 * inset {
                let (first, last) = (low + inset, high - inset);
                let span = last - first;
                // No more than `cut` allowed for a side.
                let mut parts = (span / self.door) as u64;
                if (parts as f32) * self.door < span {
                    parts += 1;
                }
                let parts = parts.max(1);
                for part in 0..=parts {
                    places.push(if part == parts {
                        last
                    } else {
                        first + span * (part as f32 / parts as f32)
                    });
                }
                if span == 0.0 {
                    places.truncate(1);
                }
            } else {
                places.push((low + high) / 2.0);
            }
            for place in places {
                let point = at_place(place);
                if self.bounds.contains(point) && obstacles.inside(point, self.radius).is_none() {
                    points.push(point);
                }
            }
        };
        let mut at = start;
        for (low, high) in blocked {
            if low > at {
                stretch(at, low.min(end));
            }
            at = at.max(high);
            if at >= end {
                break;
            }
        }
        if at < end {
            stretch(at, end);
        }
    }

    /// Lays every square's points and joins out together, square by square: each door joined to
    /// the same door of the square across its side, and the groups of points joined however far
    /// round.
    fn lay_out(&mut self) {
        self.offsets.clear();
        self.points.clear();
        self.starts.clear();
        self.joined.clear();
        self.lengths.clear();
        self.homes.clear();
        for (index, square) in self.squares.iter().enumerate() {
            let offset = self.points.len() as u32;
            self.offsets.push(offset);
            self.points.extend_from_slice(&square.points);
            for point in 0..square.points.len() {
                self.starts.push(self.joined.len() as u32);
                let (from, to) = (square.starts[point], square.starts[point + 1]);
                for join in from..to {
                    self.joined.push(offset + square.joined[join as usize]);
                    self.lengths.push(square.lengths[join as usize]);
                }
                self.homes.push(index as u32);
            }
        }
        self.offsets.push(self.points.len() as u32);
        self.starts.push(self.joined.len() as u32);

        let count = self.points.len();
        self.twins.clear();
        self.twins.resize(count, NONE);
        for (index, square) in self.squares.iter().enumerate() {
            let (column, row) = (index % self.columns, index / self.columns);
            for (side, &(start, doors)) in square.sides.iter().enumerate() {
                let Some(other) = self.beside(column, row, side) else {
                    continue;
                };
                let (their_start, theirs) = self.squares[other].sides[opposite(side)];
                debug_assert_eq!(
                    doors, theirs,
                    "a side's doors are the same from either side"
                );
                for door in 0..doors.min(theirs) {
                    self.twins[(self.offsets[index] + start + door) as usize] =
                        self.offsets[other] + their_start + door;
                }
            }
        }

        // Each group by its lowest point: joined pairs merged, the higher root under the lower.
        let mut parents: Vec<u32> = (0..count as u32).collect();
        fn root(parents: &mut [u32], mut point: u32) -> u32 {
            while parents[point as usize] != point {
                let up = parents[parents[point as usize] as usize];
                parents[point as usize] = up;
                point = up;
            }
            point
        }
        let merge = |parents: &mut [u32], a: u32, b: u32| {
            let (a, b) = (root(parents, a), root(parents, b));
            parents[a.max(b) as usize] = a.min(b);
        };
        for point in 0..count {
            let joins = self.starts[point] as usize..self.starts[point + 1] as usize;
            for &joined in &self.joined[joins] {
                merge(&mut parents, point as u32, joined);
            }
            if self.twins[point] != NONE {
                merge(&mut parents, point as u32, self.twins[point]);
            }
        }
        self.groups = (0..count as u32)
            .map(|point| root(&mut parents, point))
            .collect();
    }

    /// The points of the square `square`, by their numbers among every square's.
    fn square_points(&self, square: usize) -> std::ops::Range<usize> {
        self.offsets[square] as usize..self.offsets[square + 1] as usize
    }

    /// Whether a body at `from`, reaching the ways' radius, can get to `to` at all. It asks
    /// whether each end sees each point of its square, or for a start inside a box, those of the
    /// squares round the box too, but doesn't search.
    pub fn reachable(&mut self, obstacles: &Obstacles, from: Point, to: Point) -> bool {
        self.update(obstacles);
        if obstacles.inside(to, self.radius).is_some() {
            return false;
        }
        if obstacles.first(from, to, self.radius).is_none() {
            return true;
        }
        self.seed(obstacles, from);
        let mut groups = std::mem::take(&mut self.search.groups);
        groups.clear();
        groups.resize(self.points.len(), false);
        for index in self.square_points(self.square_of(to)) {
            if obstacles
                .first(self.points[index], to, self.radius)
                .is_none()
            {
                groups[self.groups[index] as usize] = true;
            }
        }
        let found = self.search.seeds.iter().any(|&square| {
            self.square_points(square as usize).any(|index| {
                groups[self.groups[index] as usize]
                    && obstacles
                        .first(from, self.points[index], self.radius)
                        .is_none()
            })
        });
        self.search.groups = groups;
        found
    }

    /// Fills `way` with the shortest way for a body at `from`, reaching the ways' radius, to
    /// `to`: the points to pass, in order, then `to`. Returns false, with `way` empty, if `to` is
    /// inside a box, grown by the radius, or can't be got to from `from`: which takes the longest
    /// to find out, as it asks about every point the start's square sees. A start inside a box
    /// walks out of it, and starts from the squares round the box too.
    pub fn find(&mut self, obstacles: &Obstacles, from: Point, to: Point, way: &mut Way) -> bool {
        self.update(obstacles);
        way.clear();
        if obstacles.inside(to, self.radius).is_some() {
            return false;
        }
        if obstacles.first(from, to, self.radius).is_none() {
            way.points.push(to);
            return true;
        }

        self.seed(obstacles, from);
        let count = self.points.len();
        let end = self.square_of(to);
        let search = &mut self.search;
        search.cost.clear();
        search.cost.resize(count, f32::INFINITY);
        search.came.clear();
        search.came.resize(count, NONE);
        search.closed.clear();
        search.closed.resize(count, false);
        search.open.clear();
        for &square in &search.seeds {
            let square = square as usize;
            let seeds = self.offsets[square] as usize..self.offsets[square + 1] as usize;
            for index in seeds {
                let corner = self.points[index];
                search.open.push(Open {
                    least: (corner - from).length() + (to - corner).length(),
                    corner: index as u32,
                    direct: true,
                });
            }
        }
        let mut best = (f32::INFINITY, NONE);
        while let Some(Open {
            least,
            corner,
            direct,
        }) = search.open.pop()
        {
            if least >= best.0 {
                break;
            }
            let index = corner as usize;
            if search.closed[index] {
                continue;
            }
            let at = self.points[index];
            if direct {
                // Straight from the start, if it sees the point and there's no better way known.
                let cost = (at - from).length();
                if cost >= search.cost[index] || obstacles.first(from, at, self.radius).is_some() {
                    continue;
                }
                search.cost[index] = cost;
                search.came[index] = NONE;
            }
            search.closed[index] = true;
            let cost = search.cost[index];
            if self.homes[index] as usize == end && obstacles.first(at, to, self.radius).is_none() {
                let whole = cost + (to - at).length();
                if whole < best.0 {
                    best = (whole, corner);
                }
            }
            let joins = self.starts[index]..self.starts[index + 1];
            let twin = self.twins[index];
            let across = (twin != NONE).then_some((twin, 0.0));
            let mut relax = |next: u32, length: f32| {
                let further = cost + length;
                if !search.closed[next as usize] && further < search.cost[next as usize] {
                    search.cost[next as usize] = further;
                    search.came[next as usize] = corner;
                    search.open.push(Open {
                        least: further + (to - self.points[next as usize]).length(),
                        corner: next,
                        direct: false,
                    });
                }
            };
            for join in joins {
                relax(self.joined[join as usize], self.lengths[join as usize]);
            }
            if let Some((next, length)) = across {
                relax(next, length);
            }
        }
        if best.1 == NONE {
            return false;
        }
        let mut corner = best.1;
        let mut last = NONE;
        while corner != NONE {
            // A door and the same door of the square across its side are one place: passed once.
            if last == NONE || self.twins[last as usize] != corner {
                way.points.push(self.points[corner as usize]);
            }
            last = corner;
            corner = search.came[corner as usize];
        }
        way.points.reverse();
        way.points.push(to);
        true
    }
}

/// A way found, kept by what walks it, and reused for the next.
#[derive(Clone, Debug, Default)]
pub struct Way {
    points: Vec<Point>,
    /// The point it heads for.
    next: usize,
}

impl Way {
    pub fn new() -> Self {
        Self::default()
    }

    /// Forgets it.
    pub fn clear(&mut self) {
        self.points.clear();
        self.next = 0;
    }

    /// Whether there's nowhere to go: none found, or it's been cleared.
    pub fn is_empty(&self) -> bool {
        self.next >= self.points.len()
    }

    /// The points still to go, the one it heads for first, and its end last.
    pub fn points(&self) -> &[Point] {
        &self.points[self.next.min(self.points.len())..]
    }

    /// Where it ends.
    pub fn end(&self) -> Option<Point> {
        self.points.last().copied()
    }

    /// Where a body at `at`, reaching `radius` from its middle, heads: the point it heads for,
    /// or one further on, once it's within `radius` of that point or sees the one after it. Its
    /// end once it gets there, and none if it's empty.
    pub fn toward(&mut self, obstacles: &Obstacles, at: Point, radius: f32) -> Option<Point> {
        while self.next + 1 < self.points.len() {
            let point = self.points[self.next];
            let after = self.points[self.next + 1];
            if (point - at).length() <= radius || obstacles.first(at, after, radius).is_none() {
                self.next += 1;
            } else {
                break;
            }
        }
        self.points.get(self.next).copied()
    }
}
