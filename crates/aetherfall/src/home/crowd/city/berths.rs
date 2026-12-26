//! Where the parties stand at the ends of the city's ways: each in a berth of its own off every
//! lane, so that two which stand never come closer than their bodies allow, and those who walk
//! pass clear of them. A berth is a stop of its own that one party has at a time: the rule holds by
//! where the berths are, and all a party has to do is not to choose a taken one. The ground under a
//! berth is level, so that nobody stands on a step.

use std::iter;

use super::{
    super::{BERTH_REACH_M, Berth, Block, Point, Stop, StopKind, Streets, distance, off_path_m},
    Cell, cell_heights_cm, envelope, supported,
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
/// The most the walk map differs under a party that stands.
const LEVEL_CM: i32 = 20;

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
    for end in DeadEnd::all(streets) {
        let before = stops.len();
        for berth in end.candidates(half_width_m) {
            // The way in runs straight from where the party turns off the lane to its berth.
            let turn = end.point(-berth.back_m, 0.0);
            if is_apart(&stops, berth)
                && is_off_the_lanes(streets, berth)
                && carries(grid, north_west_m, [turn, berth.at], half_width_m)
                && is_level(grid, north_west_m, berth.at)
            {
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

/// Whether a party stands level at `at`.
fn is_level(grid: &StreetGrid, north_west_m: Cell, at: Point) -> bool {
    let under = Block { min: at, max: at }.grown([BERTH_REACH_M; 2]);
    cell_heights_cm(grid, north_west_m, &[under]).is_some_and(|heights| {
        let lowest = heights.values().min();
        let highest = heights.values().max();
        lowest
            .zip(highest)
            .is_some_and(|(low, high)| high - low <= LEVEL_CM)
    })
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
