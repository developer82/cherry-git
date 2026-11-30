//! Idle train: the route a small steam train drives up the commit graph
//! when the app sits idle, and where its cars and steam puffs are at any
//! moment of the trip.
//!
//! Coordinates are pixels of the history list's content: `x` from the
//! graph column's start edge (as the graph cells draw lanes) and `y` from
//! the top of the first row, so the train stays on the lines while the
//! list scrolls.

use std::time::Duration;

use super::history::{ROW_HEIGHT, lane_x};
use crate::view_models::GraphCell;

/// Cars in the train, the engine included.
pub const TRAIN_CARS: usize = 4;
/// Length of one car along the track.
pub const CAR_LENGTH: f32 = 20.0;
/// Space between two cars.
pub const CAR_GAP: f32 = 4.0;
/// Distance between the centers of two neighboring cars.
pub const CAR_SPACING: f32 = CAR_LENGTH + CAR_GAP;
/// Usual speed, in pixels per second.
pub const TRAIN_SPEED: f32 = 70.0;
/// Longest trip: on long routes (a list scrolled far down) the train
/// speeds up so it still arrives in this time.
pub const MAX_TRIP: Duration = Duration::from_secs(60);
/// Time between two steam puffs.
pub const PUFF_INTERVAL: Duration = Duration::from_millis(150);
/// How long a steam puff lasts.
pub const PUFF_LIFETIME: Duration = Duration::from_millis(1200);
/// Steam puffs alive at the same time, at most.
pub const PUFF_SLOTS: usize = 8;
/// How far a puff drifts sideways over its life.
const PUFF_DRIFT: f32 = 6.0;
/// Where the chimney is, ahead of the engine's center.
const CHIMNEY_OFFSET: f32 = 5.0;
/// Points sampled along each curved half-row.
const CURVE_SAMPLES: usize = 12;

/// Length of the whole train, from the engine's front to the last car's
/// back.
#[must_use]
pub fn train_length() -> f32 {
    // TRAIN_CARS is tiny, so the conversion is exact.
    TRAIN_CARS as f32 * CAR_SPACING
}

/// Where a car (or the chimney) is and which way it faces.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    /// Horizontal center.
    pub x: f32,
    /// Vertical center.
    pub y: f32,
    /// Heading in degrees, clockwise from straight up (0 = driving up the
    /// list, 90 = to the right).
    pub heading: f32,
}

/// A path through the graph, from the bottom of the trip to past the top
/// of the list, as a polyline with its running lengths.
#[derive(Debug, Clone, PartialEq)]
pub struct TrainRoute {
    points: Vec<(f32, f32)>,
    /// `lengths[i]` is the distance along the route to `points[i]`.
    lengths: Vec<f32>,
}

impl TrainRoute {
    /// Total length.
    #[must_use]
    pub fn length(&self) -> f32 {
        self.lengths.last().copied().unwrap_or_default()
    }

    /// Where the route is `distance` from its start (clamped to the route).
    #[must_use]
    pub fn pose_at(&self, distance: f32) -> Pose {
        let distance = distance.clamp(0.0, self.length());
        // The first point at or beyond `distance` ends the piece it is on.
        let end = self
            .lengths
            .partition_point(|&length| length < distance)
            .clamp(1, self.points.len() - 1);
        let (x1, y1) = self.points[end - 1];
        let (x2, y2) = self.points[end];
        let piece = self.lengths[end] - self.lengths[end - 1];
        let along = if piece > 0.0 {
            (distance - self.lengths[end - 1]) / piece
        } else {
            0.0
        };
        Pose {
            x: x1 + (x2 - x1) * along,
            y: y1 + (y2 - y1) * along,
            heading: (x2 - x1).atan2(y1 - y2).to_degrees(),
        }
    }

    fn from_points(points: Vec<(f32, f32)>) -> Self {
        let mut lengths = Vec::with_capacity(points.len());
        let mut total = 0.0;
        let mut previous = points[0];
        for &point in &points {
            total += (point.0 - previous.0).hypot(point.1 - previous.1);
            lengths.push(total);
            previous = point;
        }
        Self { points, lengths }
    }
}

/// Plans the trip up the graph of `rows` (newest first): from row
/// `start_row` (typically the first row below the visible part of the list)
/// along the lane lines to the node of row 0, and then on past the top of
/// the list.
///
/// The way is left to chance: the train starts on one of the lanes that
/// leads up to row 0, and wherever its line splits on the way up (at a
/// commit with several children, or where lines part between two nodes) it
/// takes one of the branches with equal odds, through `choose`. `choose(n)`
/// returns an index below `n`; it is only asked when there is a real
/// choice (`n` ≥ 2). Branches that end before row 0 (another branch's tip)
/// are never taken.
///
/// When no line leads up from `start_row` (the history ends above it, e.g.
/// at a root commit), the trip starts at the lowest row a line reaches.
/// Returns `None` when there are no rows.
#[must_use]
pub fn plan_route(
    rows: &[GraphCell],
    start_row: usize,
    choose: &mut dyn FnMut(usize) -> usize,
) -> Option<TrainRoute> {
    let first = rows.first()?;
    let last_row = start_row.min(rows.len() - 1);

    // `reachable[r][lane]`: a line leads from `lane` at row r's node height
    // up to row 0's node.
    let mut first_lanes = lane_slots(first, first.node_lane);
    first_lanes[first.node_lane] = true;
    let mut reachable: Vec<Vec<bool>> = vec![first_lanes];
    for row in 0..last_row {
        let below = &rows[row + 1];
        let mut next = lane_slots(below, 0);
        for (lane, _) in reachable[row].iter().enumerate().filter(|(_, r)| **r) {
            for out in rows[row]
                .bottom_edges
                .iter()
                .filter(|e| e.from_lane == lane)
            {
                for into in below
                    .top_edges
                    .iter()
                    .filter(|e| e.from_lane == out.to_lane)
                {
                    next[into.to_lane] = true;
                }
            }
        }
        if !next.contains(&true) {
            break;
        }
        reachable.push(next);
    }

    // The lowest row reached, at one of its lanes.
    let bottom = reachable.len() - 1;
    let starts: Vec<usize> = reachable[bottom]
        .iter()
        .enumerate()
        .filter_map(|(lane, &r)| r.then_some(lane))
        .collect();
    let mut lane = pick(&starts, choose)?;

    let mid = ROW_HEIGHT / 2.0;
    let node_y = |row: usize| row as f32 * ROW_HEIGHT + mid;
    let leads_up = |row: usize, lane: usize| reachable[row].get(lane).copied().unwrap_or(false);
    // Bottom to top.
    let mut points = vec![(lane_x(lane), node_y(bottom) + train_length())];
    points.push((lane_x(lane), node_y(bottom)));
    for row in (1..=bottom).rev() {
        let above = &rows[row - 1];
        // Lanes at the boundary above `row`'s node (upper half of `row`)
        // that continue to a lane leading on up.
        let from_boundary = |boundary: usize| -> Vec<usize> {
            let mut lanes: Vec<usize> = above
                .bottom_edges
                .iter()
                .filter(|e| e.to_lane == boundary && leads_up(row - 1, e.from_lane))
                .map(|e| e.from_lane)
                .collect();
            lanes.sort_unstable();
            lanes.dedup();
            lanes
        };
        let mut boundaries: Vec<usize> = rows[row]
            .top_edges
            .iter()
            .filter(|e| e.to_lane == lane && !from_boundary(e.from_lane).is_empty())
            .map(|e| e.from_lane)
            .collect();
        boundaries.sort_unstable();
        boundaries.dedup();
        let boundary = pick(&boundaries, choose)?;
        let from = pick(&from_boundary(boundary), choose)?;
        // Upper half of `row`, then lower half of the row above.
        push_half(&mut points, lane_x(boundary), row as f32 * ROW_HEIGHT);
        push_half(&mut points, lane_x(from), node_y(row - 1));
        lane = from;
    }
    // On past the top edge until the last car is out of sight.
    points.push((lane_x(lane), -(CAR_LENGTH + mid)));
    Some(TrainRoute::from_points(points))
}

/// One of `options`, by `choose` when there is more than one.
fn pick(options: &[usize], choose: &mut dyn FnMut(usize) -> usize) -> Option<usize> {
    match options {
        [] => None,
        [only] => Some(*only),
        _ => options.get(choose(options.len())).copied(),
    }
}

/// `false` for every lane `cell` uses, and for `at_least`.
fn lane_slots(cell: &GraphCell, at_least: usize) -> Vec<bool> {
    let lanes = cell
        .top_edges
        .iter()
        .chain(&cell.bottom_edges)
        .flat_map(|edge| [edge.from_lane, edge.to_lane])
        .chain([cell.node_lane, at_least])
        .max()
        .unwrap_or_default();
    vec![false; lanes + 1]
}

/// Fair coin tosses (and dice) for the train's route: a small
/// pseudo-random generator (xorshift64*). Decorative, not for security.
#[derive(Debug, Clone)]
pub struct RouteDice {
    state: u64,
}

impl RouteDice {
    /// Dice that always roll the same sequence for the same `seed`.
    #[must_use]
    pub fn seeded(seed: u64) -> Self {
        // Zero would stay zero forever.
        Self { state: seed.max(1) }
    }

    /// Dice seeded differently each time (from the standard library's
    /// per-process random hash keys).
    #[must_use]
    pub fn from_entropy() -> Self {
        use std::hash::{BuildHasher, RandomState};
        use std::time::SystemTime;
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default();
        Self::seeded(RandomState::new().hash_one(now))
    }

    /// A number below `count` (0 when `count` is 0), each equally likely.
    pub fn roll(&mut self, count: usize) -> usize {
        if count == 0 {
            return 0;
        }
        self.state ^= self.state >> 12;
        self.state ^= self.state << 25;
        self.state ^= self.state >> 27;
        let value = self.state.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32;
        // `count` fits in u64, and the remainder is below it.
        usize::try_from(value % count as u64).unwrap_or_default()
    }
}

/// Continues `points` with one half-row ending at `(x, y)`: straight when
/// the lane stays, otherwise the graph's S-curve (vertical tangents at both
/// ends), sampled.
fn push_half(points: &mut Vec<(f32, f32)>, x: f32, y: f32) {
    let (x0, y0) = points.last().copied().unwrap_or((x, y));
    if (x0 - x).abs() < f32::EPSILON {
        points.push((x, y));
        return;
    }
    let mid = f32::midpoint(y0, y);
    for sample in 1..=CURVE_SAMPLES {
        let t = sample as f32 / CURVE_SAMPLES as f32;
        let u = 1.0 - t;
        // Cubic Bézier with control points (x0, mid) and (x, mid).
        let px = u * u * u * x0 + 3.0 * u * u * t * x0 + 3.0 * u * t * t * x + t * t * t * x;
        let py = u * u * u * y0 + 3.0 * u * u * t * mid + 3.0 * u * t * t * mid + t * t * t * y;
        points.push((px, py));
    }
}

/// A steam puff at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Puff {
    /// Horizontal center.
    pub x: f32,
    /// Vertical center.
    pub y: f32,
    /// How far through its life the puff is, 0 (just out of the chimney)
    /// to 1 (gone).
    pub age: f32,
}

/// What the train looks like at one moment of a trip.
#[derive(Debug, Clone, PartialEq)]
pub struct TrainFrame {
    /// The cars, the engine first.
    pub cars: [Pose; TRAIN_CARS],
    /// Steam puffs by slot; `None` for an empty slot.
    pub puffs: [Option<Puff>; PUFF_SLOTS],
    /// Engine center height (for following it while scrolling).
    pub engine_y: f32,
    /// Whether every car is past the end of the route.
    pub finished: bool,
}

/// One trip of the train along a route.
#[derive(Debug, Clone, PartialEq)]
pub struct TrainTrip {
    route: TrainRoute,
    /// Pixels per second.
    speed: f32,
}

impl TrainTrip {
    /// A trip along `route`, at [`TRAIN_SPEED`] or faster so it takes at
    /// most [`MAX_TRIP`].
    #[must_use]
    pub fn new(route: TrainRoute) -> Self {
        let distance = route.length() + train_length();
        let speed = TRAIN_SPEED.max(distance / MAX_TRIP.as_secs_f32());
        Self { route, speed }
    }

    /// Pixels per second.
    #[must_use]
    pub fn speed(&self) -> f32 {
        self.speed
    }

    /// The route driven.
    #[must_use]
    pub fn route(&self) -> &TrainRoute {
        &self.route
    }

    /// The train `elapsed` after the trip started. It starts with the
    /// engine one train length up the route, the cars behind it.
    #[must_use]
    pub fn frame(&self, elapsed: Duration) -> TrainFrame {
        let head = self.head_at(elapsed.as_secs_f32());
        let cars = std::array::from_fn(|car| self.route.pose_at(head - car as f32 * CAR_SPACING));
        let last_car = head - (TRAIN_CARS - 1) as f32 * CAR_SPACING;

        let mut puffs = [None; PUFF_SLOTS];
        let lifetime = PUFF_LIFETIME.as_secs_f32();
        let interval = PUFF_INTERVAL.as_secs_f32();
        let now = elapsed.as_secs_f32();
        // Puff k leaves the chimney at k * interval; only recent ones live.
        let newest = (now / interval).floor();
        let oldest = ((now - lifetime) / interval).ceil().max(0.0);
        let mut k = oldest;
        while k <= newest {
            let born = k * interval;
            let age = (now - born) / lifetime;
            if age < 1.0 && self.head_at(born) < self.route.length() {
                let chimney = self.route.pose_at(self.head_at(born) + CHIMNEY_OFFSET);
                // Alternate puffs drift to either side of the track.
                let side = if k % 2.0 == 0.0 { 1.0 } else { -1.0 };
                let drift = side * PUFF_DRIFT * age;
                let heading = chimney.heading.to_radians();
                // `k` is a small non-negative whole number here.
                let slot = (k as usize) % PUFF_SLOTS;
                puffs[slot] = Some(Puff {
                    x: chimney.x + drift * heading.cos(),
                    y: chimney.y + drift * heading.sin(),
                    age,
                });
            }
            k += 1.0;
        }

        TrainFrame {
            engine_y: cars[0].y,
            cars,
            puffs,
            finished: last_car >= self.route.length(),
        }
    }

    /// Distance along the route of the engine's center `seconds` into the
    /// trip.
    fn head_at(&self, seconds: f32) -> f32 {
        train_length() - CAR_SPACING / 2.0 + seconds * self.speed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view_models::{GraphNodeStyle, LaneEdge};

    /// Always continues on the first branch (the lowest lane).
    fn straight(_: usize) -> usize {
        0
    }

    fn edge(from_lane: usize, to_lane: usize) -> LaneEdge {
        LaneEdge { from_lane, to_lane }
    }

    fn cell(node_lane: usize, top: &[(usize, usize)], bottom: &[(usize, usize)]) -> GraphCell {
        GraphCell {
            strokes: Vec::new(),
            node_x: lane_x(node_lane),
            node_lane,
            node_style: GraphNodeStyle::Filled,
            top_edges: top.iter().map(|&(a, b)| edge(a, b)).collect(),
            bottom_edges: bottom.iter().map(|&(a, b)| edge(a, b)).collect(),
        }
    }

    /// One straight lane of `count` commits.
    fn line(count: usize) -> Vec<GraphCell> {
        (0..count)
            .map(|row| {
                let top: &[(usize, usize)] = if row == 0 { &[] } else { &[(0, 0)] };
                cell(0, top, &[(0, 0)])
            })
            .collect()
    }

    /// Row 0 merges a side branch (lane 1) that forks off row 3:
    ///
    /// ```text
    /// 0  M     lane 0, merge: down to 0 and to 1
    /// 1  | o   side commit on lane 1
    /// 2  o |   main commit on lane 0
    /// 3  o     fork point: lanes 0 and 1 come in
    /// 4  o
    /// ```
    fn merge() -> Vec<GraphCell> {
        vec![
            cell(0, &[], &[(0, 0), (0, 1)]),
            cell(1, &[(0, 0), (1, 1)], &[(0, 0), (1, 1)]),
            cell(0, &[(0, 0), (1, 1)], &[(1, 1), (0, 0)]),
            cell(0, &[(0, 0), (1, 0)], &[(0, 0)]),
            cell(0, &[(0, 0)], &[(0, 0)]),
        ]
    }

    #[test]
    fn no_rows_no_route() {
        assert_eq!(plan_route(&[], 3, &mut straight), None);
    }

    #[test]
    fn straight_history_gives_a_vertical_route_from_below_the_start() {
        let route = plan_route(&line(5), 3, &mut straight).expect("route");
        let start = route.pose_at(0.0);
        assert_eq!(start.x, lane_x(0));
        assert_eq!(
            start.y,
            3.0 * ROW_HEIGHT + ROW_HEIGHT / 2.0 + train_length()
        );
        assert_eq!(start.heading, 0.0, "drives straight up");
        let end = route.pose_at(route.length());
        assert_eq!(
            end.y,
            -(CAR_LENGTH + ROW_HEIGHT / 2.0),
            "ends above the list"
        );
        assert_eq!(
            route.length(),
            train_length() + 3.0 * ROW_HEIGHT + ROW_HEIGHT + CAR_LENGTH
        );
    }

    #[test]
    fn start_row_beyond_the_history_starts_at_the_last_row() {
        let near = plan_route(&line(3), 2, &mut straight).expect("route");
        let far = plan_route(&line(3), 40, &mut straight).expect("route");
        assert_eq!(near, far);
    }

    #[test]
    fn start_at_row_zero_drives_off_the_top() {
        let route = plan_route(&line(3), 0, &mut straight).expect("route");
        assert_eq!(route.pose_at(0.0).y, ROW_HEIGHT / 2.0 + train_length());
        assert!(route.pose_at(route.length()).y < 0.0);
    }

    #[test]
    fn route_starts_at_the_lowest_row_a_line_reaches() {
        // Row 1 is a root commit: nothing leads further down.
        let rows = vec![
            cell(0, &[], &[(0, 0)]),
            cell(0, &[(0, 0)], &[]),
            cell(0, &[], &[(0, 0)]),
        ];
        let route = plan_route(&rows, 2, &mut straight).expect("route");
        assert_eq!(
            route.pose_at(train_length()).y,
            ROW_HEIGHT + ROW_HEIGHT / 2.0,
            "starts at the root's node"
        );
    }

    /// Whether `route` drives along lane 1 anywhere.
    fn uses_side_lane(route: &TrainRoute) -> bool {
        route
            .points
            .iter()
            .skip(1)
            .any(|&(x, _)| (x - lane_x(1)).abs() < 0.01)
    }

    #[test]
    fn taking_the_branch_at_a_split_drives_along_the_side_lane() {
        let route = plan_route(&merge(), 4, &mut |_| 1).expect("route");
        assert!(uses_side_lane(&route), "drives along lane 1");
        let headings: Vec<f32> = (0..=route.length() as usize)
            .map(|d| route.pose_at(d as f32).heading)
            .collect();
        assert!(headings.iter().any(|&h| h > 10.0), "turns right");
        assert!(headings.iter().any(|&h| h < -10.0), "turns back left");
        let end = route.pose_at(route.length());
        assert_eq!(end.x, lane_x(0), "arrives at row 0's lane");
    }

    #[test]
    fn going_straight_at_a_split_stays_on_the_lane() {
        let route = plan_route(&merge(), 4, &mut straight).expect("route");
        assert!(!uses_side_lane(&route));
        assert!(route.points.iter().all(|&(x, _)| x == lane_x(0)));
    }

    #[test]
    fn each_split_is_an_even_choice_between_its_branches() {
        let mut asked = Vec::new();
        let _ = plan_route(&merge(), 4, &mut |count| {
            asked.push(count);
            0
        });
        // Row 3's fork: straight on lane 0 or into lane 1. Staying on lane
        // 0, there is no other split on the way up.
        assert_eq!(asked, vec![2]);
        assert_eq!(
            plan_route(&line(10), 9, &mut |_| panic!("no split to choose at")),
            plan_route(&line(10), 9, &mut straight)
        );
    }

    #[test]
    fn splits_between_nodes_are_choices_too() {
        // Lane 1 passes row 1's node and joins lane 0 in row 1's lower
        // half: going up from row 2, the line splits between the nodes.
        //
        // ```text
        // 0  M      lane 0, merge of lanes 0 and 1
        // 1  o |    lane 1 passes row 1's node
        //    |/     and joins lane 0 here
        // 2  o
        // ```
        let rows = vec![
            cell(0, &[], &[(0, 0), (0, 1)]),
            cell(0, &[(0, 0), (1, 1)], &[(0, 0), (1, 0)]),
            cell(0, &[(0, 0)], &[(0, 0)]),
        ];
        let mut asked = Vec::new();
        let route = plan_route(&rows, 2, &mut |count| {
            asked.push(count);
            1
        })
        .expect("route");
        assert_eq!(asked, vec![2], "one even split, inside row 1");
        assert!(uses_side_lane(&route));
        let route = plan_route(&rows, 2, &mut straight).expect("route");
        assert!(!uses_side_lane(&route));
    }

    #[test]
    fn never_takes_a_branch_that_ends_before_the_top() {
        // Row 1 is a branch tip on lane 1 (no line goes up from it); it
        // forks off row 2 next to the main line.
        //
        // ```text
        // 0  o      lane 0
        // 1  | o    tip on lane 1
        // 2  o/     fork: lanes 0 and 1 come in
        // ```
        let rows = vec![
            cell(0, &[], &[(0, 0)]),
            cell(1, &[(0, 0)], &[(0, 0), (1, 1)]),
            cell(0, &[(0, 0), (1, 0)], &[(0, 0)]),
        ];
        for pick in 0..2 {
            let route = plan_route(&rows, 2, &mut |count| pick % count).expect("route");
            assert!(!uses_side_lane(&route), "dead end avoided");
            assert_eq!(route.pose_at(route.length()).x, lane_x(0));
        }
    }

    #[test]
    fn random_trips_take_both_ways_about_half_the_time() {
        let mut dice = RouteDice::seeded(7);
        let trips = 400;
        let side = (0..trips)
            .filter(|_| {
                let route = plan_route(&merge(), 4, &mut |n| dice.roll(n)).expect("route");
                uses_side_lane(&route)
            })
            .count();
        assert!(
            (150..=250).contains(&side),
            "took the side lane {side} times"
        );
    }

    #[test]
    fn dice_roll_below_the_count_and_repeat_for_a_seed() {
        let mut dice = RouteDice::seeded(42);
        let rolls: Vec<usize> = (0..1000).map(|_| dice.roll(3)).collect();
        assert!(rolls.iter().all(|&roll| roll < 3));
        for face in 0..3 {
            let count = rolls.iter().filter(|&&roll| roll == face).count();
            assert!((250..=420).contains(&count), "face {face}: {count}");
        }
        let mut again = RouteDice::seeded(42);
        assert!(rolls.iter().all(|&roll| again.roll(3) == roll));
        assert_eq!(dice.roll(0), 0);
        let mut zero = RouteDice::seeded(0);
        assert!((0..10).any(|_| zero.roll(2) == 1), "zero seed still rolls");
        let mut entropy = RouteDice::from_entropy();
        assert!(entropy.roll(5) < 5);
    }

    #[test]
    fn route_follows_the_lane_lines_exactly() {
        let route = plan_route(&merge(), 4, &mut |_| 1).expect("route");
        // On the side commit's node.
        assert!(
            route
                .points
                .iter()
                .any(|&(x, y)| x == lane_x(1) && y == ROW_HEIGHT + ROW_HEIGHT / 2.0)
        );
        // Every point stays between the two lanes.
        assert!(
            route
                .points
                .iter()
                .all(|&(x, _)| (lane_x(0)..=lane_x(1)).contains(&x))
        );
    }

    #[test]
    fn pose_between_points_interpolates_and_clamps() {
        let route = plan_route(&line(2), 1, &mut straight).expect("route");
        let start = route.pose_at(-10.0);
        assert_eq!(start, route.pose_at(0.0));
        let halfway = route.pose_at(10.0);
        assert_eq!(halfway.y, start.y - 10.0);
        assert_eq!(
            route.pose_at(route.length() + 50.0),
            route.pose_at(route.length())
        );
    }

    #[test]
    fn curve_heading_points_right_then_left_of_up() {
        let mut points = vec![(0.0, 32.0)];
        push_half(&mut points, 14.0, 0.0);
        let route = TrainRoute::from_points(points);
        assert!(route.pose_at(route.length() / 2.0).heading > 30.0);
        let start = route.pose_at(0.1).heading;
        assert!(start.abs() < 20.0, "leaves vertically, got {start}");
        assert_eq!(route.pose_at(route.length()).x, 14.0);
    }

    #[test]
    fn cars_follow_the_engine_one_spacing_apart() {
        let trip = TrainTrip::new(plan_route(&line(10), 9, &mut straight).expect("route"));
        let frame = trip.frame(Duration::from_secs(1));
        for pair in frame.cars.windows(2) {
            assert!((pair[1].y - pair[0].y - CAR_SPACING).abs() < 0.01);
        }
        assert_eq!(frame.engine_y, frame.cars[0].y);
        assert!(!frame.finished);
    }

    #[test]
    fn train_starts_on_the_route_and_moves_up_at_its_speed() {
        let trip = TrainTrip::new(plan_route(&line(10), 9, &mut straight).expect("route"));
        assert_eq!(trip.speed(), TRAIN_SPEED);
        let start = trip.frame(Duration::ZERO);
        let later = trip.frame(Duration::from_secs(2));
        assert!((start.engine_y - later.engine_y - 2.0 * TRAIN_SPEED).abs() < 0.01);
        let last = start.cars[TRAIN_CARS - 1];
        assert!(last.y <= trip.route().pose_at(0.0).y);
        assert!(last.y > trip.route().pose_at(0.0).y - CAR_SPACING);
    }

    #[test]
    fn trip_finishes_once_the_last_car_is_past_the_top() {
        let trip = TrainTrip::new(plan_route(&line(4), 3, &mut straight).expect("route"));
        let seconds = (trip.route().length() + train_length()) / trip.speed();
        let done = trip.frame(Duration::from_secs_f32(seconds));
        assert!(done.finished);
        assert!(done.cars.iter().all(|car| car.y < -CAR_LENGTH / 2.0));
        assert!(!trip.frame(Duration::from_secs_f32(seconds / 2.0)).finished);
    }

    #[test]
    fn long_routes_are_driven_faster_to_keep_the_trip_short() {
        let trip = TrainTrip::new(plan_route(&line(2000), 1999, &mut straight).expect("route"));
        assert!(trip.speed() > TRAIN_SPEED);
        let seconds = MAX_TRIP.as_secs_f32();
        assert!(trip.frame(Duration::from_secs_f32(seconds + 0.1)).finished);
    }

    #[test]
    fn steam_puffs_appear_age_and_fade() {
        let trip = TrainTrip::new(plan_route(&line(20), 19, &mut straight).expect("route"));
        let first = trip.frame(Duration::ZERO);
        let alive: Vec<Puff> = first.puffs.iter().flatten().copied().collect();
        assert_eq!(alive.len(), 1, "one fresh puff at the start");
        assert_eq!(alive[0].age, 0.0);

        assert!(
            alive[0].y < first.engine_y,
            "chimney is ahead of the center"
        );

        let later = trip.frame(Duration::from_millis(3070));
        let alive: Vec<Puff> = later.puffs.iter().flatten().copied().collect();
        let expected = (PUFF_LIFETIME.as_millis() / PUFF_INTERVAL.as_millis()) as usize;
        assert_eq!(alive.len(), expected);
        assert!(alive.iter().all(|puff| (0.0..1.0).contains(&puff.age)));
        // Older puffs were left further down the track.
        let oldest = alive
            .iter()
            .max_by(|a, b| a.age.total_cmp(&b.age))
            .expect("puff");
        let newest = alive
            .iter()
            .min_by(|a, b| a.age.total_cmp(&b.age))
            .expect("puff");
        assert!(oldest.y > newest.y);
    }

    #[test]
    fn puffs_stop_once_the_engine_has_left() {
        let trip = TrainTrip::new(plan_route(&line(3), 2, &mut straight).expect("route"));
        let seconds = (trip.route().length() + train_length()) / trip.speed() + 2.0;
        assert!(
            trip.frame(Duration::from_secs_f32(seconds))
                .puffs
                .iter()
                .all(Option::is_none)
        );
    }
}
