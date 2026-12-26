//! Where the parties stand beside the city's ways and past their ends: each in a berth of its own
//! off every lane and every way into another berth, so that two which stand never come closer than
//! their bodies allow, and those who walk pass clear of them. A berth is a stop of its own that one
//! party has at a time: the rule holds by where the berths are, and all a party has to do is not to
//! choose a taken one. The ground under a berth is level, so that nobody stands on a step.

use std::iter;

use super::{
    super::{Berth, BerthRoom, Block, Point, Stop, StopKind, Streets, distance, off_path_m},
    Cell, envelope, supported,
};
use crate::home::ground::StreetGrid;

const ROUNDING_M: f32 = 1e-4;
/// The most the ground differs under a party that stands.
const LEVEL_CM: f32 = 20.0;
/// How far apart the points lie at which the ground under a berth is looked at.
const SAMPLE_M: f32 = 0.1;
/// How far apart along a lane the places are tried for a berth beside it.
const STEP_ALONG_M: f32 = 1.0;
/// How far past a lane's half width from its end a party may turn off it: clear of the corner.
const PAST_THE_CORNER_M: f32 = 1.0;

/// The end of a lane that no other lane goes on from.
struct DeadEnd {
    node: usize,
    /// The other end of its lane.
    inward: usize,
}

impl DeadEnd {
    fn all(streets: &Streets) -> impl Iterator<Item = Self> + '_ {
        (0..streets.nodes.len()).filter_map(move |node| {
            let mut lanes = streets.lanes.iter().filter_map(|lane| lane.beyond(node));
            let (Some(inward), None) = (lanes.next(), lanes.next()) else {
                return None;
            };
            Some(Self { node, inward })
        })
    }

    /// The berths to try: past the end, then beside it and beside the lane behind it.
    fn candidates<'a>(
        &'a self,
        streets: &'a Streets,
        room: &'a BerthRoom,
    ) -> impl Iterator<Item = (usize, Berth)> + 'a {
        let node = self.node;
        let lane = LaneFrom::towards(streets, node, self.inward);
        let past = Berth {
            at: lane.point(-room.row_m, 0.0),
            turn: lane.point(0.0, 0.0),
        };
        let beside = [0.0, room.row_m]
            .into_iter()
            .filter(move |&back_m| back_m <= lane.farthest_turn_m(streets))
            // The right hand one first, seen on the way out to the end.
            .flat_map(move |back_m| lane.beside(streets, room, back_m).into_iter().rev());
        iter::once(past)
            .chain(beside)
            .map(move |berth| (node, berth))
    }
}

/// A lane seen from one of its ends.
#[derive(Clone, Copy)]
struct LaneFrom {
    from: Point,
    /// The way along the lane from that end, one metre long.
    ahead: Point,
    length_m: f32,
}

impl LaneFrom {
    fn towards(streets: &Streets, from: usize, to: usize) -> Self {
        let [from, to] = [streets.nodes[from], streets.nodes[to]];
        let length_m = distance(from, to);
        Self {
            from,
            ahead: [0, 1].map(|axis| (to[axis] - from[axis]) / length_m),
            length_m,
        }
    }

    /// `along_m` along the lane from its end and `right_m` to the right of it, seen from there.
    fn point(&self, along_m: f32, right_m: f32) -> Point {
        let [east, south] = self.ahead;
        let right = [-south, east];
        [0, 1].map(|axis| self.from[axis] + self.ahead[axis] * along_m + right[axis] * right_m)
    }

    /// The farthest from its end that a party may turn off the lane, short of the other end.
    fn farthest_turn_m(&self, streets: &Streets) -> f32 {
        self.length_m - streets.half_width_m * 2.0 - PAST_THE_CORNER_M
    }

    /// The berths beside the lane, one on each side, for parties that turn off it `along_m` from
    /// its end.
    fn beside(&self, streets: &Streets, room: &BerthRoom, along_m: f32) -> [Berth; 2] {
        let side_m = streets.half_width_m.max(room.reach_m) + room.reach_m;
        [-side_m, side_m].map(|right_m| Berth {
            at: self.point(along_m, right_m),
            turn: self.point(along_m, 0.0),
        })
    }
}

/// The berths to try beside every lane, away from both its ends, each with the node it is reached
/// from: not the lane's dead end, where it has one.
fn along_the_lanes<'a>(
    streets: &'a Streets,
    room: &'a BerthRoom,
    dead_ends: &'a [DeadEnd],
) -> impl Iterator<Item = (usize, Berth)> + 'a {
    streets.lanes.iter().flat_map(move |lane| {
        let [first, second] = lane.ends;
        let is_dead = dead_ends.iter().any(|end| end.node == first);
        let (from, to) = if is_dead {
            (second, first)
        } else {
            (first, second)
        };
        let lane = LaneFrom::towards(streets, from, to);
        let nearest_m = streets.half_width_m * 2.0 + PAST_THE_CORNER_M;
        let farthest_m = lane.farthest_turn_m(streets) + ROUNDING_M;
        (0_u16..)
            .map(move |step| nearest_m + f32::from(step) * STEP_ALONG_M)
            .take_while(move |&along_m| along_m <= farthest_m)
            .flat_map(move |along_m| lane.beside(streets, room, along_m))
            .map(move |berth| (from, berth))
    })
}

/// The stops of the berths taken so far, and the ways into them.
struct Taken<'a> {
    grid: &'a StreetGrid,
    north_west_m: Cell,
    streets: &'a Streets,
    room: &'a BerthRoom,
    stops: Vec<Stop>,
    ways_in: Vec<[Point; 2]>,
}

impl Taken<'_> {
    /// Takes `berth`, reached from `node`, unless it has no room beside those taken.
    fn take(&mut self, (node, berth): (usize, Berth)) {
        // The way in runs straight from where the party turns off the lane to its berth.
        let way_in = [berth.turn, berth.at];
        if self.is_apart(berth)
            && self.is_off_the_lanes(berth)
            && self.is_off_the_ways_in(way_in)
            && self.carries(way_in)
            && is_level(self.grid, self.streets, berth.at, self.room.reach_m)
        {
            self.ways_in.push(way_in);
            self.stops.push(Stop {
                node,
                kind: StopKind::StreetEnd,
                berth: Some(berth),
            });
        }
    }

    fn berths(&self) -> impl Iterator<Item = Berth> + '_ {
        self.stops.iter().filter_map(|stop| stop.berth)
    }

    fn is_apart(&self, berth: Berth) -> bool {
        let apart_m = self.room.reach_m * 2.0 + self.room.between_parties_m;
        self.berths()
            .all(|other| distance(other.at, berth.at) >= apart_m)
    }

    /// Whether a party in `berth` keeps out of every lane.
    fn is_off_the_lanes(&self, berth: Berth) -> bool {
        let off_middle_m = self.streets.half_width_m + self.room.reach_m - ROUNDING_M;
        self.streets
            .lanes
            .iter()
            .all(|lane| off_path_m(&lane.path, berth.at) >= off_middle_m)
    }

    /// Whether a party in the berth at the end of `way_in` keeps out of every accepted way into a
    /// berth, and every accepted berth keeps out of `way_in`.
    fn is_off_the_ways_in(&self, way_in: [Point; 2]) -> bool {
        let [_, at] = way_in;
        let off_middle_m = self.room.reach_m * 2.0 - ROUNDING_M;
        self.ways_in
            .iter()
            .all(|other| off_path_m(other, at) >= off_middle_m)
            && self
                .berths()
                .all(|other| off_path_m(&way_in, other.at) >= off_middle_m)
    }

    /// Whether the walk map carries a party on its way in and in its berth.
    fn carries(&self, way_in: [Point; 2]) -> bool {
        let [turn, at] = way_in.map(|point| Block {
            min: point,
            max: point,
        });
        let reach_m = self.streets.half_width_m.max(self.room.reach_m);
        let area = envelope(turn, at).grown([reach_m; 2]);
        supported(self.grid, self.north_west_m, &[area])
    }
}

/// A stop for every berth of `room` at the dead ends of `streets` and beside its lanes, or the
/// first dead end with no room for one.
pub(super) fn stops(
    grid: &StreetGrid,
    north_west_m: Cell,
    streets: &Streets,
    room: &BerthRoom,
) -> Result<Vec<Stop>, Point> {
    let dead_ends: Vec<DeadEnd> = DeadEnd::all(streets).collect();
    let mut taken = Taken {
        grid,
        north_west_m,
        streets,
        room,
        stops: Vec::new(),
        ways_in: Vec::new(),
    };
    for end in &dead_ends {
        let before = taken.stops.len();
        for berth in end.candidates(streets, room) {
            taken.take(berth);
        }
        if taken.stops.len() == before {
            return Err(streets.nodes[end.node]);
        }
    }
    for berth in along_the_lanes(streets, room, &dead_ends) {
        taken.take(berth);
    }
    Ok(taken.stops)
}

/// Whether a party that reaches `reach_m` from `at` stands level there: on the drawn stair where
/// the ways climb it, and on the walk map elsewhere.
fn is_level(grid: &StreetGrid, streets: &Streets, at: Point, reach_m: f32) -> bool {
    level_cm(grid, streets, at, reach_m).is_some_and(|cm| cm <= LEVEL_CM)
}

/// By how many centimetres the ground differs under a party that reaches `reach_m` from `at`; none
/// where some of it has no ground.
pub(super) fn level_cm(
    grid: &StreetGrid,
    streets: &Streets,
    at: Point,
    reach_m: f32,
) -> Option<f32> {
    let steps = (reach_m * 2.0 / SAMPLE_M).round() as u16;
    let offsets = || (0..=steps).map(|step| f32::from(step) * SAMPLE_M - reach_m);
    let under = offsets()
        .flat_map(|east_m| offsets().map(move |south_m| [at[0] + east_m, at[1] + south_m]));
    let mut bounds_m = [f32::INFINITY, f32::NEG_INFINITY];
    for point in under {
        let height_m = streets
            .step_height_m(point)
            .or_else(|| grid.street_height_m(point))?;
        bounds_m = [bounds_m[0].min(height_m), bounds_m[1].max(height_m)];
    }
    Some(((bounds_m[1] - bounds_m[0]) * 100.0).round())
}
