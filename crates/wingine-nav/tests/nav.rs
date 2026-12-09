//! The index against asking every box, over fields a seed scatters, and the ways round them.

use wingine_nav::{Area, Obstacles, Point, Way, Ways};

/// Xorshift, so a field and its questions are the same on every run.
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

    fn point(&mut self, reach: f32) -> Point {
        Point::new(self.between(-reach, reach), self.between(-reach, reach))
    }
}

fn bounds() -> Area {
    Area::from_corners(Point::new(-100.0, -100.0), Point::new(100.0, 100.0))
}

/// `count` boxes scattered over and a little past `bounds()`, some touching or overlapping, with
/// every seventh taken out again.
fn field(seed: u32, count: usize, cell: f32) -> Obstacles {
    let mut rng = Rng(seed);
    let mut obstacles = Obstacles::new(bounds(), cell, 8.0);
    for index in 0..count {
        let at = rng.point(110.0);
        let size = Point::new(rng.between(0.5, 20.0), rng.between(0.5, 20.0));
        let id = obstacles.add(Area::from_corners(at, at + size));
        // Another flush against its side now and then.
        if index % 5 == 0 {
            let side = Point::new(at.x + size.x, at.y);
            obstacles.add(Area::from_corners(side, side + Point::new(3.0, size.y)));
        }
        if index % 7 == 3 {
            assert!(obstacles.remove(id));
        }
    }
    obstacles
}

/// Questions: points scattered over and past the bounds, and some on the boxes' corners and
/// edges, where rounding is closest.
fn points(obstacles: &Obstacles, seed: u32, count: usize) -> Vec<Point> {
    let mut rng = Rng(seed);
    let mut points: Vec<Point> = (0..count).map(|_| rng.point(105.0)).collect();
    for (_, area) in obstacles.iter().take(count / 4) {
        points.push(area.min);
        points.push(Point::new(area.max.x, rng.between(area.min.y, area.max.y)));
        points.push(area.corners(0.4)[2]);
    }
    points
}

const RADII: [f32; 6] = [0.0, 0.4, 1.0, 8.0, 9.5, 30.0];

fn first_of_all(obstacles: &Obstacles, a: Point, b: Point, radius: f32) -> Option<(usize, u32)> {
    let mut best: Option<(usize, f32)> = None;
    for (id, area) in obstacles.iter() {
        let grown = area.grown(radius);
        if grown.surrounds(a) || grown.surrounds(b) {
            continue;
        }
        if let Some(at) = area.entry(a, b, radius)
            && best.is_none_or(|(_, least)| at < least)
        {
            best = Some((id, at));
        }
    }
    best.map(|(id, at)| (id, at.to_bits()))
}

/// Each field, at three sizes of cell, and every question of `ask`.
fn every_field(mut ask: impl FnMut(&Obstacles, &[Point])) {
    for seed in [1, 2, 3] {
        for count in [1, 12, 60, 200] {
            for cell in [3.0, 8.0, 25.0] {
                let obstacles = field(seed, count, cell);
                let points = points(&obstacles, seed * 31 + count as u32, 120);
                ask(&obstacles, &points);
            }
        }
    }
}

#[test]
fn the_first_box_on_a_way_is_the_one_every_box_asked_gives() {
    every_field(|obstacles, points| {
        for pair in points.windows(2) {
            // Each way, along each axis from its start too, as walls' sides run.
            let (a, b) = (pair[0], pair[1]);
            for (a, b) in [(a, b), (a, Point::new(b.x, a.y)), (a, Point::new(a.x, b.y))] {
                for radius in RADII {
                    let got = obstacles
                        .first(a, b, radius)
                        .map(|(id, at)| (id, at.to_bits()));
                    assert_eq!(got, first_of_all(obstacles, a, b, radius), "{a:?} to {b:?}");
                }
            }
        }
    });
}

#[test]
fn the_boxes_a_way_crosses_are_those_every_box_asked_gives() {
    every_field(|obstacles, points| {
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            for radius in RADII {
                let mut got = Vec::new();
                obstacles.crossed(a, b, radius, |id, at| got.push((id, at.to_bits())));
                got.sort();
                let all: Vec<(usize, u32)> = obstacles
                    .iter()
                    .filter_map(|(id, area)| area.entry(a, b, radius).map(|at| (id, at.to_bits())))
                    .collect();
                assert_eq!(got, all, "{a:?} to {b:?}, {radius}");
            }
        }
    });
}

#[test]
fn the_boxes_near_a_place_are_those_every_box_asked_gives() {
    every_field(|obstacles, points| {
        for &point in points {
            for reach in RADII {
                let mut got = Vec::new();
                obstacles.near(point, reach, |id, distance| {
                    got.push((id, distance.to_bits()))
                });
                let all: Vec<(usize, u32)> = obstacles
                    .iter()
                    .map(|(id, area)| (id, area.distance(point)))
                    .filter(|&(_, distance)| distance <= reach)
                    .map(|(id, distance)| (id, distance.to_bits()))
                    .collect();
                assert_eq!(got, all, "{point:?}, {reach}");

                let inside = obstacles
                    .iter()
                    .find(|(_, area)| area.grown(reach).surrounds(point))
                    .map(|(id, _)| id);
                assert_eq!(obstacles.inside(point, reach), inside, "{point:?}, {reach}");
            }
        }
    });
}

#[test]
fn a_body_is_pushed_out_as_every_box_asked_in_turn_would() {
    every_field(|obstacles, points| {
        for &point in points {
            for radius in RADII {
                let mut got = point;
                let mut sides = Vec::new();
                obstacles.push_out(&mut got, radius, |id, side| sides.push((id, side)));
                let mut all = point;
                let mut all_sides = Vec::new();
                for (id, area) in obstacles.iter() {
                    if let Some(side) = area.push_out(&mut all, radius) {
                        all_sides.push((id, side));
                    }
                }
                assert_eq!(
                    (got.x.to_bits(), got.y.to_bits()),
                    (all.x.to_bits(), all.y.to_bits())
                );
                assert_eq!(sides, all_sides, "{point:?}, {radius}");
            }
        }
    });
}

#[test]
fn a_box_taken_out_is_asked_about_no_more() {
    let mut obstacles = Obstacles::new(bounds(), 8.0, 8.0);
    let wall = Area::from_corners(Point::new(-10.0, -1.0), Point::new(10.0, 1.0));
    let (a, b) = (Point::new(0.0, -20.0), Point::new(0.0, 20.0));
    let id = obstacles.add(wall);
    assert_eq!(obstacles.first(a, b, 0.4).map(|(id, _)| id), Some(id));
    let version = obstacles.version();
    assert!(obstacles.remove(id));
    assert!(!obstacles.remove(id), "it's gone already");
    assert_ne!(obstacles.version(), version);
    assert_eq!(obstacles.first(a, b, 0.4), None);
    assert_eq!(obstacles.inside(Point::ZERO, 0.0), None);
    assert!(obstacles.is_empty());
    // Ids aren't given again.
    assert_eq!(obstacles.add(wall), id + 1);
}

/// How long a way is from `from`.
fn length(from: Point, way: &Way) -> f32 {
    let mut at = from;
    let mut length = 0.0;
    for &point in way.points() {
        length += (point - at).length();
        at = point;
    }
    length
}

/// The doorways between every two boxes, asked of every pair: where the two, grown by `radius`,
/// leave a gap no wider than twice `clearance`, a point in its middle at each end of the stretch
/// they face each other along, `clearance` past it, or one between a corner of each.
fn doorways_of_all(obstacles: &Obstacles, radius: f32, clearance: f32) -> Vec<Point> {
    let boxes: Vec<Area> = obstacles
        .iter()
        .map(|(_, area)| area.grown(radius))
        .collect();
    let mut points = Vec::new();
    for (i, a) in boxes.iter().enumerate() {
        for b in &boxes[i + 1..] {
            // How far apart along an axis, and the middle of the gap.
            let apart = |a_low: f32, a_high: f32, b_low: f32, b_high: f32| {
                if b_low >= a_high {
                    (b_low - a_high, (a_high + b_low) / 2.0)
                } else {
                    (a_low - b_high, (b_high + a_low) / 2.0)
                }
            };
            let (x, middle_x) = apart(a.min.x, a.max.x, b.min.x, b.max.x);
            let (y, middle_y) = apart(a.min.y, a.max.y, b.min.y, b.max.y);
            let widest = 2.0 * clearance;
            if x > widest || y > widest || (x <= 0.0 && y <= 0.0) {
                continue;
            }
            if x > 0.0 && y > 0.0 {
                points.push(Point::new(middle_x, middle_y));
            } else if y > 0.0 {
                points.push(Point::new(a.min.x.max(b.min.x) - clearance, middle_y));
                points.push(Point::new(a.max.x.min(b.max.x) + clearance, middle_y));
            } else {
                points.push(Point::new(middle_x, a.min.y.max(b.min.y) - clearance));
                points.push(Point::new(middle_x, a.max.y.min(b.max.y) + clearance));
            }
        }
    }
    points
}

/// The shortest way by every corner and doorway that sees another, turning or not: what the
/// ways' joins leave out must never make one longer.
fn shortest_of_all(
    obstacles: &Obstacles,
    radius: f32,
    clearance: f32,
    from: Point,
    to: Point,
) -> f32 {
    if obstacles.first(from, to, radius).is_none() {
        return (to - from).length();
    }
    let mut points = vec![from, to];
    let corners = obstacles
        .iter()
        .flat_map(|(_, area)| area.corners(radius + clearance));
    for corner in corners.chain(doorways_of_all(obstacles, radius, clearance)) {
        if obstacles.bounds().contains(corner) && obstacles.inside(corner, radius).is_none() {
            points.push(corner);
        }
    }
    let mut cost = vec![f32::INFINITY; points.len()];
    let mut done = vec![false; points.len()];
    cost[0] = 0.0;
    loop {
        let Some(next) = (0..points.len())
            .filter(|&i| !done[i] && cost[i].is_finite())
            .min_by(|&i, &j| cost[i].total_cmp(&cost[j]))
        else {
            return f32::INFINITY;
        };
        if next == 1 {
            return cost[1];
        }
        done[next] = true;
        for other in 0..points.len() {
            if !done[other]
                && obstacles
                    .first(points[next], points[other], radius)
                    .is_none()
            {
                cost[other] = cost[other].min(cost[next] + (points[other] - points[next]).length());
            }
        }
    }
}

#[test]
fn a_way_found_is_the_shortest_and_walks_into_nothing() {
    for seed in [4, 5, 6, 9, 10, 11] {
        for count in [6, 20, 47, 100] {
            let obstacles = field(seed, count, 8.0);
            let mut ways = Ways::new(&obstacles, 0.4, 0.6);
            let mut way = Way::new();
            let mut rng = Rng(seed * 7 + count as u32);
            for _ in 0..20 {
                let (from, to) = (rng.point(95.0), rng.point(95.0));
                if obstacles.inside(from, 0.4).is_some() {
                    continue;
                }
                let found = ways.find(&obstacles, from, to, &mut way);
                let shortest = shortest_of_all(&obstacles, 0.4, 0.6, from, to);
                if !found {
                    assert!(
                        shortest.is_infinite() || obstacles.inside(to, 0.4).is_some(),
                        "no way from {from:?} to {to:?}, though there's one {shortest} long"
                    );
                    assert!(!ways.reachable(&obstacles, from, to));
                    continue;
                }
                assert!(ways.reachable(&obstacles, from, to));
                let got = length(from, &way);
                assert!(
                    (got - shortest).abs() <= 1e-3 * shortest.max(1.0),
                    "{got} long from {from:?} to {to:?}, where {shortest} is the shortest"
                );
                let mut at = from;
                for &point in way.points() {
                    assert_eq!(obstacles.first(at, point, 0.4), None, "{at:?} to {point:?}");
                    at = point;
                }
                assert_eq!(way.end(), Some(to));
            }
        }
    }
}

/// Walls of a pen round the origin, 20 across and a metre thick, its side toward `+x` left out
/// if `open`.
fn pen(open: bool) -> Obstacles {
    let mut obstacles = Obstacles::new(bounds(), 8.0, 8.0);
    let wall = |a: (f32, f32), b: (f32, f32)| {
        Area::from_corners(Point::new(a.0, a.1), Point::new(b.0, b.1))
    };
    obstacles.add(wall((-10.0, -10.0), (10.0, -9.0)));
    obstacles.add(wall((-10.0, 9.0), (10.0, 10.0)));
    obstacles.add(wall((-10.0, -10.0), (-9.0, 10.0)));
    if !open {
        obstacles.add(wall((9.0, -10.0), (10.0, 10.0)));
    }
    obstacles
}

#[test]
fn a_way_out_of_a_pocket_goes_back_the_way_it_opens() {
    let obstacles = pen(true);
    let mut ways = Ways::new(&obstacles, 0.4, 0.6);
    let mut way = Way::new();
    // From inside, to behind its back wall: out of the open side and round.
    let (from, to) = (Point::new(-5.0, 0.0), Point::new(-20.0, 0.0));
    assert!(ways.find(&obstacles, from, to, &mut way));
    assert!(
        way.points().iter().any(|point| point.x > 10.0),
        "{:?}",
        way.points()
    );
    // Walked, by a body that heads where the way says, it never walks into a wall.
    let mut at = from;
    for _ in 0..2000 {
        let Some(toward) = way.toward(&obstacles, at, 0.4) else {
            panic!("the way ran out");
        };
        let step = toward - at;
        let length = step.length();
        if length < 0.05 {
            break;
        }
        at = at + step * (0.05 / length);
        assert_eq!(
            obstacles.inside(at, 0.4),
            None,
            "walked into a wall at {at:?}"
        );
    }
    assert!((at - to).length() < 0.05, "it stopped at {at:?}");
}

#[test]
fn there_is_no_way_into_a_closed_pen_until_a_wall_is_taken_out() {
    let mut obstacles = pen(false);
    let mut ways = Ways::new(&obstacles, 0.4, 0.6);
    let mut way = Way::new();
    let (inside, outside) = (Point::new(0.0, 0.0), Point::new(30.0, 0.0));
    assert!(!ways.reachable(&obstacles, outside, inside));
    assert!(!ways.find(&obstacles, outside, inside, &mut way));
    assert!(way.is_empty());
    assert!(!ways.find(&obstacles, inside, outside, &mut way));
    // Inside a wall is nowhere to go.
    assert!(!ways.find(&obstacles, outside, Point::new(0.0, 9.5), &mut way));
    // With the side toward `+x` taken out, the ways catch up.
    obstacles.remove(3);
    assert!(ways.find(&obstacles, outside, inside, &mut way));
    assert_eq!(way.end(), Some(inside));
}

#[test]
fn a_way_in_the_clear_goes_straight_there() {
    let obstacles = pen(false);
    let mut ways = Ways::new(&obstacles, 0.4, 0.6);
    let mut way = Way::new();
    let (from, to) = (Point::new(30.0, -30.0), Point::new(30.0, 30.0));
    assert!(ways.find(&obstacles, from, to, &mut way));
    assert_eq!(way.points(), [to]);
    assert_eq!(way.toward(&obstacles, from, 0.4), Some(to));
}

/// FNV-1a over the bits of every way found over seeded fields: the same on every platform, or
/// the ways aren't, and games that replay would drift.
#[test]
fn the_same_fields_give_the_same_ways_on_every_platform() {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut fold = |bits: u32| {
        for byte in bits.to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    };
    for seed in [7, 8] {
        let obstacles = field(seed, 47, 8.0);
        let mut ways = Ways::new(&obstacles, 0.4, 0.6);
        fold(ways.len() as u32);
        let mut way = Way::new();
        let mut rng = Rng(seed);
        for _ in 0..60 {
            let (from, to) = (rng.point(95.0), rng.point(95.0));
            fold(u32::from(ways.find(&obstacles, from, to, &mut way)));
            for point in way.points() {
                fold(point.x.to_bits());
                fold(point.y.to_bits());
            }
        }
    }
    assert_eq!(hash, 9_306_444_706_592_794_482);
}

/// Squares 50 across, four by four over `bounds()`, and doors no more than 16 apart.
const REGION: f32 = 50.0;
const DOOR: f32 = 16.0;

/// Each leg of `way` from `from` walks into nothing.
fn clear(obstacles: &Obstacles, from: Point, way: &Way) {
    let mut at = from;
    for &point in way.points() {
        assert_eq!(obstacles.first(at, point, 0.4), None, "{at:?} to {point:?}");
        at = point;
    }
}

#[test]
fn ways_in_one_square_are_the_ways_made_whole() {
    for seed in [4, 5, 6] {
        for count in [6, 47, 100] {
            let obstacles = field(seed, count, 8.0);
            let mut whole = Ways::new(&obstacles, 0.4, 0.6);
            let mut one = Ways::by_region(&obstacles, 0.4, 0.6, 1000.0, DOOR);
            assert_eq!(one.regions(), 1);
            assert_eq!(one.len(), whole.len());
            let (mut a, mut b) = (Way::new(), Way::new());
            let mut rng = Rng(seed * 13 + count as u32);
            for _ in 0..20 {
                let (from, to) = (rng.point(95.0), rng.point(95.0));
                let found = whole.find(&obstacles, from, to, &mut a);
                assert_eq!(one.find(&obstacles, from, to, &mut b), found);
                let bits = |way: &Way| -> Vec<(u32, u32)> {
                    way.points()
                        .iter()
                        .map(|p| (p.x.to_bits(), p.y.to_bits()))
                        .collect()
                };
                assert_eq!(bits(&a), bits(&b), "{from:?} to {to:?}");
            }
        }
    }
}

#[test]
fn ways_by_region_walk_into_nothing_and_are_found_wherever_there_are_some() {
    let mut longest: f32 = 1.0;
    let mut longer = 0;
    let mut found_count = 0;
    let mut sum = 0.0;
    for seed in [4, 5, 6, 9, 10, 11] {
        for count in [20, 47, 100, 200] {
            let obstacles = field(seed, count, 8.0);
            let mut whole = Ways::new(&obstacles, 0.4, 0.6);
            let mut squares = Ways::by_region(&obstacles, 0.4, 0.6, REGION, DOOR);
            assert_eq!(squares.regions(), 16);
            let (mut a, mut b) = (Way::new(), Way::new());
            let mut rng = Rng(seed * 7 + count as u32);
            for _ in 0..30 {
                // From inside a box too, which a body walks out of.
                let (from, to) = (rng.point(95.0), rng.point(95.0));
                let found = whole.find(&obstacles, from, to, &mut a);
                assert_eq!(
                    squares.find(&obstacles, from, to, &mut b),
                    found,
                    "found whole and by region alike, {from:?} to {to:?}"
                );
                assert_eq!(squares.reachable(&obstacles, from, to), found);
                if !found {
                    continue;
                }
                found_count += 1;
                clear(&obstacles, from, &b);
                assert_eq!(b.end(), Some(to));
                // A door stands only the radius off a box, where a corner stands the clearance
                // further, so a way through one may pass a little nearer, and be a little
                // shorter than the shortest made whole.
                let ratio = length(from, &b) / length(from, &a).max(1e-3);
                assert!(ratio > 0.95, "{ratio} of the shortest, {from:?} to {to:?}");
                longest = longest.max(ratio);
                longer += usize::from(ratio > 1.0 + 1e-3);
                sum += ratio;
            }
        }
    }
    println!(
        "{found_count} ways found; {longer} longer than the shortest, {} times it on average, \
         {longest} at most",
        sum / found_count as f32
    );
    assert!(
        longest < 1.2,
        "a way by region is {longest} times the shortest"
    );
}

#[test]
fn a_wall_along_a_side_is_passed_through_its_one_gap() {
    // A wall along the side between the squares either side of `x` = 0, but for a gap of 4.
    let mut obstacles = Obstacles::new(bounds(), 8.0, 8.0);
    obstacles.add(Area::from_corners(
        Point::new(-1.0, -100.0),
        Point::new(1.0, 20.0),
    ));
    obstacles.add(Area::from_corners(
        Point::new(-1.0, 24.0),
        Point::new(1.0, 100.0),
    ));
    let mut ways = Ways::by_region(&obstacles, 0.4, 0.6, REGION, DOOR);
    let mut way = Way::new();
    let (from, to) = (Point::new(-30.0, -60.0), Point::new(30.0, -60.0));
    assert!(ways.reachable(&obstacles, from, to));
    assert!(ways.find(&obstacles, from, to, &mut way));
    clear(&obstacles, from, &way);
    assert!(
        way.points()
            .iter()
            .any(|point| point.y > 20.0 && point.y < 24.0),
        "through the gap: {:?}",
        way.points()
    );
}

/// The ways made whole and by region over `obstacles`, for bodies reaching 0.4 that pass 0.6
/// further off each corner.
fn both_ways(obstacles: &Obstacles) -> [Ways; 2] {
    [
        Ways::new(obstacles, 0.4, 0.6),
        Ways::by_region(obstacles, 0.4, 0.6, REGION, DOOR),
    ]
}

#[test]
fn a_doorway_narrower_than_the_clearance_either_side_is_passed_through() {
    // A wall across the bounds along `x` = 0 but for a doorway 1.2 wide: 0.4 once each side of
    // it grows by the radius, where a corner either side stands 0.6 off its own.
    let mut obstacles = Obstacles::new(bounds(), 8.0, 8.0);
    obstacles.add(Area::from_corners(
        Point::new(-0.5, -100.0),
        Point::new(0.5, 20.0),
    ));
    obstacles.add(Area::from_corners(
        Point::new(-0.5, 21.2),
        Point::new(0.5, 100.0),
    ));
    let (from, to) = (Point::new(10.0, 22.0), Point::new(-10.0, 19.0));
    for mut ways in both_ways(&obstacles) {
        let mut way = Way::new();
        assert!(ways.reachable(&obstacles, from, to));
        assert!(ways.find(&obstacles, from, to, &mut way));
        clear(&obstacles, from, &way);
        assert_eq!(way.end(), Some(to));
        assert!(
            way.points()
                .iter()
                .any(|point| point.y > 20.4 && point.y < 20.8 && point.x.abs() <= 1.5),
            "through the doorway: {:?}",
            way.points()
        );
    }
}

#[test]
fn a_way_passes_between_two_corners_nearer_than_the_clearance() {
    // Two boxes from opposite corners, past the bounds, nearly meeting at the origin: 0.4 apart
    // each way once grown by the radius, where each one's corner there would stand in the other.
    let mut obstacles = Obstacles::new(bounds(), 8.0, 8.0);
    obstacles.add(Area::from_corners(
        Point::new(-200.0, -200.0),
        Point::new(0.0, 0.0),
    ));
    obstacles.add(Area::from_corners(
        Point::new(1.2, 1.2),
        Point::new(200.0, 200.0),
    ));
    let (from, to) = (Point::new(-5.0, 5.0), Point::new(5.0, -5.0));
    for mut ways in both_ways(&obstacles) {
        let mut way = Way::new();
        assert!(ways.reachable(&obstacles, from, to));
        assert!(ways.find(&obstacles, from, to, &mut way));
        clear(&obstacles, from, &way);
        assert_eq!(way.end(), Some(to));
    }
    // Made whole, through the doorway midway between the corners, the one point between.
    let [mut whole, _] = both_ways(&obstacles);
    let mut way = Way::new();
    assert!(whole.find(&obstacles, from, to, &mut way));
    let between = |value: f32| value > 0.4 && value < 0.8;
    assert!(
        matches!(way.points(), [door, end] if between(door.x) && between(door.y) && *end == to),
        "{:?}",
        way.points()
    );
}

#[test]
fn a_box_where_four_squares_meet_is_walked_round() {
    let mut obstacles = Obstacles::new(bounds(), 8.0, 8.0);
    obstacles.add(Area::from_corners(
        Point::new(-5.0, -5.0),
        Point::new(5.0, 5.0),
    ));
    let mut ways = Ways::by_region(&obstacles, 0.4, 0.6, REGION, DOOR);
    let mut way = Way::new();
    for (from, to) in [
        (Point::new(-20.0, 0.0), Point::new(20.0, 0.0)),
        (Point::new(0.0, -20.0), Point::new(0.0, 20.0)),
        // From on a side to on another.
        (Point::new(0.0, -50.0), Point::new(0.0, 50.0)),
    ] {
        assert!(
            ways.find(&obstacles, from, to, &mut way),
            "{from:?} to {to:?}"
        );
        clear(&obstacles, from, &way);
    }
    // Into a square with nothing in it but its doors, and out of the bounds' far corner.
    let far = Point::new(95.0, 95.0);
    assert!(ways.find(&obstacles, Point::new(-95.0, -95.0), far, &mut way));
}

#[test]
fn a_body_inside_a_box_covering_its_square_walks_out_of_it() {
    // A block over the whole square from the origin to (50, 50), and a wall beyond it, between
    // a body inside the block and where it's going: the block's square has nothing in it to
    // start from, but its corners and the wall's stand in the squares round it.
    let mut obstacles = Obstacles::new(bounds(), 8.0, 8.0);
    obstacles.add(Area::from_corners(
        Point::new(-2.0, -2.0),
        Point::new(52.0, 52.0),
    ));
    obstacles.add(Area::from_corners(
        Point::new(60.0, -40.0),
        Point::new(61.0, 90.0),
    ));
    let (from, to) = (Point::new(25.0, 25.0), Point::new(75.0, 25.0));
    for mut ways in both_ways(&obstacles) {
        let mut way = Way::new();
        assert!(ways.reachable(&obstacles, from, to));
        assert!(ways.find(&obstacles, from, to, &mut way));
        clear(&obstacles, from, &way);
        assert_eq!(way.end(), Some(to));
    }
}

/// An index over `bounds` of `areas`, added one at a time.
fn index(bounds: Area, areas: &[Area]) -> Obstacles {
    let mut obstacles = Obstacles::new(bounds, 8.0, 8.0);
    for &area in areas {
        obstacles.add(area);
    }
    obstacles
}

/// Ways made whole and by region of `made`, asked of `asked`, find what those made of `asked`
/// find.
fn asked_of_another(made: &Obstacles, asked: &Obstacles) {
    let make: [fn(&Obstacles) -> Ways; 2] = [
        |obstacles| Ways::new(obstacles, 0.4, 0.6),
        |obstacles| Ways::by_region(obstacles, 0.4, 0.6, REGION, DOOR),
    ];
    for make in make {
        let (mut ways, mut fresh) = (make(made), make(asked));
        let (mut a, mut b) = (Way::new(), Way::new());
        let mut rng = Rng(17);
        let across = (Point::new(0.0, -10.0), Point::new(0.0, 10.0));
        let pairs = std::iter::once(across)
            .chain((0..40).map(|_| (rng.point(95.0), rng.point(95.0))))
            .collect::<Vec<_>>();
        for (from, to) in pairs {
            assert_eq!(
                ways.find(asked, from, to, &mut a),
                fresh.find(asked, from, to, &mut b),
                "{from:?} to {to:?}"
            );
            assert_eq!(ways.len(), fresh.len());
            assert_eq!(a.points(), b.points(), "{from:?} to {to:?}");
        }
    }
}

#[test]
fn ways_asked_of_another_index_are_made_of_it() {
    let wall = |a: (f32, f32), b: (f32, f32)| {
        Area::from_corners(Point::new(a.0, a.1), Point::new(b.0, b.1))
    };
    let (across, along) = (
        wall((-0.5, -30.0), (0.5, 30.0)),
        wall((-30.0, -0.5), (30.0, 0.5)),
    );
    // Indexes each changed as often as the other: of another box, over other bounds, and a copy
    // of one changed apart from it.
    let mut first = index(bounds(), &[across]);
    let mut copy = first.clone();
    let other = index(bounds(), &[along]);
    let moved = Area::from_corners(Point::new(-60.0, -60.0), Point::new(140.0, 140.0));
    let shifted = index(moved, &[along]);
    asked_of_another(&first, &other);
    asked_of_another(&first, &shifted);
    first.add(wall((-30.0, 10.0), (30.0, 11.0)));
    copy.add(wall((-30.0, -11.0), (30.0, -10.0)));
    asked_of_another(&first, &copy);
}

#[test]
fn ways_made_again_in_part_are_the_ways_made_whole() {
    for seed in [12, 13] {
        let mut obstacles = field(seed, 60, 8.0);
        let mut ways = Ways::by_region(&obstacles, 0.4, 0.6, 40.0, 12.0);
        let mut rng = Rng(seed);
        // Some taken out, and others added, as walls that give way and things put up do.
        let ids: Vec<usize> = obstacles.iter().map(|(id, _)| id).collect();
        for &id in ids.iter().step_by(9) {
            obstacles.remove(id);
        }
        for _ in 0..5 {
            let at = rng.point(90.0);
            obstacles.add(Area::from_corners(at, at + Point::new(6.0, 3.0)));
        }
        let mut fresh = Ways::by_region(&obstacles, 0.4, 0.6, 40.0, 12.0);
        let (mut a, mut b) = (Way::new(), Way::new());
        for _ in 0..40 {
            let (from, to) = (rng.point(95.0), rng.point(95.0));
            assert_eq!(
                ways.find(&obstacles, from, to, &mut a),
                fresh.find(&obstacles, from, to, &mut b)
            );
            assert_eq!(ways.len(), fresh.len());
            assert_eq!(a.points(), b.points(), "{from:?} to {to:?}");
        }
    }
}

#[test]
fn boxes_added_at_once_are_those_added_one_at_a_time() {
    let mut rng = Rng(21);
    let areas: Vec<Area> = (0..80)
        .map(|_| {
            let at = rng.point(110.0);
            Area::from_corners(at, at + Point::new(rng.between(1.0, 15.0), 4.0))
        })
        .collect();
    let mut one_by_one = Obstacles::new(bounds(), 8.0, 8.0);
    for &area in &areas {
        one_by_one.add(area);
    }
    let mut at_once = Obstacles::new(bounds(), 8.0, 8.0);
    let version = at_once.version();
    assert_eq!(at_once.extend(areas.iter().copied()), 0..80);
    assert_eq!(at_once.version(), version + 1, "sorted into the cells once");
    assert_eq!(
        at_once.iter().collect::<Vec<_>>(),
        one_by_one.iter().collect::<Vec<_>>()
    );
    let points = points(&at_once, 22, 60);
    for pair in points.windows(2) {
        assert_eq!(
            at_once.first(pair[0], pair[1], 0.4),
            one_by_one.first(pair[0], pair[1], 0.4)
        );
    }
    assert_eq!(at_once.extend([]), 80..80);
}

/// As `the_same_fields_give_the_same_ways_on_every_platform`, of ways by region.
#[test]
fn the_same_fields_give_the_same_ways_by_region_on_every_platform() {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut fold = |bits: u32| {
        for byte in bits.to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    };
    for seed in [7, 8] {
        let obstacles = field(seed, 100, 8.0);
        let mut ways = Ways::by_region(&obstacles, 0.4, 0.6, REGION, DOOR);
        fold(ways.len() as u32);
        let mut way = Way::new();
        let mut rng = Rng(seed);
        for _ in 0..60 {
            let (from, to) = (rng.point(95.0), rng.point(95.0));
            fold(u32::from(ways.find(&obstacles, from, to, &mut way)));
            for point in way.points() {
                fold(point.x.to_bits());
                fold(point.y.to_bits());
            }
        }
    }
    assert_eq!(hash, 14_243_291_120_399_517_276);
}

/// The index lays out a list as long as its cells at once, so it refuses a field of more than
/// 2³² of them, as `Bodies` does, rather than ask for the memory.
#[test]
#[should_panic(expected = "more than 2^32")]
fn an_index_refuses_more_cells_than_it_can_number() {
    let huge = Area::from_corners(Point::ZERO, Point::new(1.0e6, 1.0e6));
    Obstacles::new(huge, 0.01, 8.0);
}

/// A cell so small that the count saturates a cast to `usize`, which went on to wrap to 0.
#[test]
#[should_panic(expected = "more than 2^32")]
fn an_index_refuses_a_cell_too_small_to_count() {
    let field = Area::from_corners(Point::ZERO, Point::new(100.0, 100.0));
    Obstacles::new(field, 1e-20, 8.0);
}

/// Bounds whose least corner is past their greatest, which counted no cells, and the first
/// question then asked of the last of none.
#[test]
#[should_panic(expected = "past")]
fn an_index_refuses_bounds_turned_inside_out() {
    let field = Area {
        min: Point::new(100.0, 0.0),
        max: Point::new(0.0, 100.0),
    };
    Obstacles::new(field, 8.0, 8.0);
}

#[test]
#[should_panic(expected = "past")]
fn an_index_refuses_a_box_turned_inside_out() {
    // Placed in no cell, so asking the cells and asking every box would differ.
    let mut obstacles = Obstacles::new(bounds(), 8.0, 8.0);
    obstacles.extend([Area {
        min: Point::new(5.0, 0.0),
        max: Point::new(-5.0, 1.0),
    }]);
}

/// Squares so small that their count saturates a cast to `usize`, which adding one to overflowed.
#[test]
#[should_panic(expected = "more than 2^32")]
fn ways_by_region_refuse_more_squares_than_they_can_number() {
    Ways::by_region(&field(1, 12, 8.0), 0.4, 0.6, 1e-30, DOOR);
}

/// Doors so close that their count along a side saturates a `u32`, which adding one to
/// overflowed.
#[test]
#[should_panic(expected = "more than 2^32")]
fn ways_by_region_refuse_more_doors_than_they_can_number() {
    let obstacles = Obstacles::new(bounds(), 8.0, 8.0);
    Ways::by_region(&obstacles, 0.4, 0.6, REGION, 1e-30);
}
