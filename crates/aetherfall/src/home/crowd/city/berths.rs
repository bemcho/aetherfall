//! Where the parties stand at the ends of the city's ways: each in a berth of its own off every
//! lane and every way into another berth, so that two which stand never come closer than their
//! bodies allow, and those who walk pass clear of them. A berth is a stop of its own that one party
//! has at a time: the rule holds by where the berths are, and all a party has to do is not to
//! choose a taken one. The ground under a berth is level, so that nobody stands on a step.

use std::iter;

use super::{
    super::{BERTH_REACH_M, Berth, Block, Point, Stop, StopKind, Streets, distance, off_path_m},
    Cell, envelope, supported,
};
use crate::home::ground::StreetGrid;

/// The least room between the bodies of two parties that stand.
const BETWEEN_PARTIES_M: f32 = 0.3;
/// How far apart the middles of two berths lie at least.
const APART_M: f32 = BERTH_REACH_M * 2.0 + BETWEEN_PARTIES_M;
/// How far past a lane's end a berth lies, and how far back from it the second row beside it.
const ROW_M: f32 = 3.4;
const ROWS_BACK_M: [f32; 2] = [0.0, ROW_M];
const ROUNDING_M: f32 = 1e-4;
/// The most the ground differs under a party that stands.
const LEVEL_CM: f32 = 20.0;
/// How far apart the points lie at which the ground under a berth is looked at.
const SAMPLE_M: f32 = 0.1;

/// The end of a lane that no other lane goes on from.
struct DeadEnd {
    node: usize,
    at: Point,
    /// The way of the lane towards this end, one metre long.
    outward: Point,
    lane_m: f32,
}

impl DeadEnd {
    fn all(streets: &Streets) -> impl Iterator<Item = Self> + '_ {
        (0..streets.nodes.len()).filter_map(move |node| {
            let mut lanes = streets.lanes.iter().filter_map(|lane| lane.beyond(node));
            let (Some(other), None) = (lanes.next(), lanes.next()) else {
                return None;
            };
            let [at, from] = [streets.nodes[node], streets.nodes[other]];
            let lane_m = distance(from, at);
            Some(Self {
                node,
                at,
                outward: [0, 1].map(|axis| (at[axis] - from[axis]) / lane_m),
                lane_m,
            })
        })
    }

    /// `ahead_m` past the end and `right_m` to the right of the lane.
    fn point(&self, ahead_m: f32, right_m: f32) -> Point {
        let [east, south] = self.outward;
        let right = [-south, east];
        [0, 1].map(|axis| self.at[axis] + self.outward[axis] * ahead_m + right[axis] * right_m)
    }

    /// The berths to try: past the end, then beside it and beside the lane behind it.
    fn candidates(&self, half_width_m: f32) -> impl Iterator<Item = Berth> + '_ {
        let side_m = half_width_m + BERTH_REACH_M;
        let past = Berth {
            at: self.point(ROW_M, 0.0),
            back_m: 0.0,
        };
        let beside = ROWS_BACK_M
            .into_iter()
            .filter(move |&back_m| back_m == 0.0 || self.lane_m - back_m >= half_width_m * 2.0)
            .flat_map(move |back_m| {
                [-side_m, side_m].map(|right_m| Berth {
                    at: self.point(-back_m, right_m),
                    back_m,
                })
            });
        iter::once(past).chain(beside)
    }
}

/// A stop for every berth at the dead ends of `streets`, or the first end with no room for one.
pub(super) fn stops_at_dead_ends(
    grid: &StreetGrid,
    north_west_m: Cell,
    streets: &Streets,
) -> Result<Vec<Stop>, Point> {
    let half_width_m = streets.half_width_m;
    let mut stops: Vec<Stop> = Vec::new();
    let mut ways_in: Vec<[Point; 2]> = Vec::new();
    for end in DeadEnd::all(streets) {
        let before = stops.len();
        for berth in end.candidates(half_width_m) {
            // The way in runs straight from where the party turns off the lane to its berth.
            let turn = end.point(-berth.back_m, 0.0);
            let way_in = [turn, berth.at];
            if is_apart(&stops, berth)
                && is_off_the_lanes(streets, berth)
                && is_off_the_ways_in(&stops, &ways_in, way_in)
                && carries(grid, north_west_m, way_in, half_width_m)
                && is_level(grid, streets, berth.at)
            {
                ways_in.push(way_in);
                stops.push(Stop {
                    node: end.node,
                    kind: StopKind::StreetEnd,
                    berth: Some(berth),
                });
            }
        }
        if stops.len() == before {
            return Err(end.at);
        }
    }
    Ok(stops)
}

fn is_apart(stops: &[Stop], berth: Berth) -> bool {
    stops
        .iter()
        .filter_map(|stop| stop.berth)
        .all(|other| distance(other.at, berth.at) >= APART_M)
}

/// Whether a party in `berth` keeps out of every lane.
fn is_off_the_lanes(streets: &Streets, berth: Berth) -> bool {
    let off_middle_m = streets.half_width_m + BERTH_REACH_M - ROUNDING_M;
    streets
        .lanes
        .iter()
        .all(|lane| off_path_m(&lane.path, berth.at) >= off_middle_m)
}

/// Whether a party in the berth at the end of `way_in` keeps out of every accepted way into a
/// berth, and every accepted berth keeps out of `way_in`.
fn is_off_the_ways_in(stops: &[Stop], ways_in: &[[Point; 2]], way_in: [Point; 2]) -> bool {
    let [_, at] = way_in;
    let off_middle_m = BERTH_REACH_M * 2.0 - ROUNDING_M;
    ways_in
        .iter()
        .all(|other| off_path_m(other, at) >= off_middle_m)
        && stops
            .iter()
            .filter_map(|stop| stop.berth)
            .all(|other| off_path_m(&way_in, other.at) >= off_middle_m)
}

/// Whether a party stands level at `at`: on the drawn stair where the ways climb it, and on the
/// walk map elsewhere.
fn is_level(grid: &StreetGrid, streets: &Streets, at: Point) -> bool {
    level_cm(grid, streets, at).is_some_and(|cm| cm <= LEVEL_CM)
}

/// By how many centimetres the ground differs under a party at `at`; none where some of it has no
/// ground.
pub(super) fn level_cm(grid: &StreetGrid, streets: &Streets, at: Point) -> Option<f32> {
    let steps = (BERTH_REACH_M * 2.0 / SAMPLE_M).round() as u16;
    let offsets = || (0..=steps).map(|step| f32::from(step) * SAMPLE_M - BERTH_REACH_M);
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

/// Whether the walk map carries a party on its way in and in its berth.
fn carries(grid: &StreetGrid, north_west_m: Cell, way_in: [Point; 2], half_width_m: f32) -> bool {
    let [turn, at] = way_in.map(|point| Block {
        min: point,
        max: point,
    });
    let reach_m = half_width_m.max(BERTH_REACH_M);
    let area = envelope(turn, at).grown([reach_m; 2]);
    supported(grid, north_west_m, &[area])
}
