//! Where the parties stand beside the city's ways and past their ends: each in a berth of its own
//! off every lane and every way into another berth, so that two which stand never come closer than
//! their bodies allow, and those who walk pass clear of them. A berth is a stop of its own that one
//! party has at a time: the rule holds by where the berths are, and all a party has to do is not to
//! choose a taken one. The ground under a berth is level by the measure of the people, so that
//! nobody stands on a step too high for them.
//!
//! The berths for parties are found first. Smaller ones for somebody who walks alone then fill what
//! is left beside the lanes, such as a landing of the great stair.
//!
//! The benches stand where they are, so the places before them are taken before all of these, and
//! every berth keeps out of them and of the ways in to them. Whatever else stands beside the ways
//! has its place before anybody, and nobody waits there or comes past it.

use std::{fmt, iter, ops::RangeInclusive};

use super::{
    super::{
        Berth, BerthRoom, BerthSize, Block, Circle, Lane, Point, Stop, StopKind, Streets, distance,
        off_path_m,
    },
    Cell,
    benches::{Bench, Benches},
    envelope, supported,
};
use crate::home::ground::StreetGrid;

const ROUNDING_M: f32 = 1e-4;
/// How far apart the points lie at which the ground under a berth is looked at.
const SAMPLE_M: f32 = 0.1;
/// How far apart along a lane the places are tried for a berth beside it.
const STEP_ALONG_M: f32 = 1.0;
/// How far past a lane's half width from its end a party may turn off it: clear of the corner.
const PAST_THE_CORNER_M: f32 = 1.0;

/// The end of a lane that no other lane goes on from.
struct DeadEnd {
    node: usize,
    /// Its one lane, as an index into `Streets::lanes`.
    lane: usize,
}

impl DeadEnd {
    fn all(streets: &Streets) -> impl Iterator<Item = Self> + '_ {
        (0..streets.nodes.len()).filter_map(move |node| {
            let lanes = streets.lanes.iter().enumerate();
            let mut lanes =
                lanes.filter_map(|(index, lane)| lane.ends.contains(&node).then_some(index));
            let (Some(lane), None) = (lanes.next(), lanes.next()) else {
                return None;
            };
            Some(Self { node, lane })
        })
    }

    /// The berths to try: past the end, then beside it and beside the lane behind it.
    fn candidates<'a>(
        &'a self,
        streets: &'a Streets,
        room: &'a BerthRoom,
    ) -> impl Iterator<Item = (usize, Berth)> + 'a {
        let node = self.node;
        let lane = LaneFrom::of(streets, self.lane, node);
        let past = lane.berth(lane.point(-room.row_m, 0.0), 0.0, BerthSize::Party);
        let beside = [0.0, room.row_m]
            .into_iter()
            .filter(move |&back_m| back_m <= lane.farthest_turn_m)
            // The right hand one first, seen on the way out to the end.
            .flat_map(move |back_m| {
                let berths = lane.beside(room, back_m, BerthSize::Party);
                berths.into_iter().rev()
            });
        iter::once(past)
            .chain(beside)
            .map(move |berth| (node, berth))
    }
}

/// A lane seen from one of its ends.
#[derive(Clone, Copy)]
struct LaneFrom {
    /// As an index into `Streets::lanes`.
    index: usize,
    from: Point,
    /// The way along the lane from that end, one metre long.
    ahead: Point,
    length_m: f32,
    half_width_m: f32,
    /// The nearest to that end and the farthest from it that a party may turn off, clear of the
    /// widest lane it meets there.
    nearest_turn_m: f32,
    farthest_turn_m: f32,
}

impl LaneFrom {
    /// The lane numbered `index` seen from its end at the node `from`.
    fn of(streets: &Streets, index: usize, from: usize) -> Self {
        let [first, second] = streets.lanes[index].ends;
        let to = if from == first { second } else { first };
        let [widest_here_m, widest_there_m] = [from, to].map(|node| streets.widest_at_m(node));
        let [from, to] = [streets.nodes[from], streets.nodes[to]];
        let length_m = distance(from, to);
        Self {
            index,
            from,
            ahead: [0, 1].map(|axis| (to[axis] - from[axis]) / length_m),
            length_m,
            half_width_m: streets.lanes[index].half_width_m,
            nearest_turn_m: widest_here_m * 2.0 + PAST_THE_CORNER_M,
            farthest_turn_m: length_m - widest_there_m * 2.0 - PAST_THE_CORNER_M,
        }
    }

    /// `along_m` along the lane from its end and `right_m` to the right of it, seen from there.
    fn point(&self, along_m: f32, right_m: f32) -> Point {
        let [east, south] = self.ahead;
        let right = [-south, east];
        [0, 1].map(|axis| self.from[axis] + self.ahead[axis] * along_m + right[axis] * right_m)
    }

    /// The place `at` before a bench whose people turn off the lane as near to it as `turns_m`
    /// from its end lets them.
    fn before_a_bench(&self, at: Point, turns_m: RangeInclusive<f32>) -> Option<Berth> {
        let along_m = [0, 1]
            .map(|axis| (at[axis] - self.from[axis]) * self.ahead[axis])
            .iter()
            .sum::<f32>();
        let [nearest_m, farthest_m] = [*turns_m.start(), *turns_m.end()];
        (nearest_m <= farthest_m)
            .then(|| self.berth(at, along_m.clamp(nearest_m, farthest_m), BerthSize::Party))
    }

    /// A berth of `size` at `at` whose party turns off the lane `along_m` from its end.
    fn berth(&self, at: Point, along_m: f32, size: BerthSize) -> Berth {
        Berth {
            at,
            turn: self.point(along_m, 0.0),
            lane: self.index,
            size,
        }
    }

    /// The berths of `size` beside the lane, one on each side, for parties that turn off it
    /// `along_m` from its end.
    fn beside(&self, room: &BerthRoom, along_m: f32, size: BerthSize) -> [Berth; 2] {
        let reach_m = room.reach_of_m(size);
        let side_m = self.half_width_m.max(reach_m) + reach_m;
        [-side_m, side_m].map(|right_m| self.berth(self.point(along_m, right_m), along_m, size))
    }
}

/// The end of the lane numbered `index` that its places are reached from: not its dead end, where
/// it has one.
fn end_reached_from(streets: &Streets, index: usize, dead_ends: &[DeadEnd]) -> usize {
    let [first, second] = streets.lanes[index].ends;
    if is_dead(first, dead_ends) {
        second
    } else {
        first
    }
}

fn is_dead(node: usize, dead_ends: &[DeadEnd]) -> bool {
    dead_ends.iter().any(|end| end.node == node)
}

/// The berths of `size` to try beside every lane, away from both its ends, each with the node it is
/// reached from.
fn along_the_lanes<'a>(
    streets: &'a Streets,
    room: &'a BerthRoom,
    dead_ends: &'a [DeadEnd],
    size: BerthSize,
) -> impl Iterator<Item = (usize, Berth)> + 'a {
    (0..streets.lanes.len()).flat_map(move |index| {
        let from = end_reached_from(streets, index, dead_ends);
        let lane = LaneFrom::of(streets, index, from);
        let nearest_m = lane.nearest_turn_m;
        let farthest_m = lane.farthest_turn_m + ROUNDING_M;
        (0_u16..)
            .map(move |step| nearest_m + f32::from(step) * STEP_ALONG_M)
            .take_while(move |&along_m| along_m <= farthest_m)
            .flat_map(move |along_m| lane.beside(room, along_m, size))
            .map(move |berth| (from, berth))
    })
}

/// A place that is taken, and the way into it.
#[derive(Clone, Copy)]
struct Spot {
    way_in: [Point; 2],
    reach_m: f32,
}

impl Spot {
    /// The place of a thing. It has no way in.
    fn of_a_thing(thing: &Circle) -> Self {
        Self {
            way_in: [thing.at; 2],
            reach_m: thing.radius_m,
        }
    }

    fn at(&self) -> Point {
        self.way_in[1]
    }

    /// Whether those in either place keep `between_m` from those in the other, and out of the way
    /// in to it.
    fn is_clear_of(&self, other: &Self, between_m: f32) -> bool {
        let reaches_m = self.reach_m + other.reach_m;
        distance(self.at(), other.at()) >= reaches_m + between_m
            && off_path_m(&other.way_in, self.at()) >= reaches_m - ROUNDING_M
            && off_path_m(&self.way_in, other.at()) >= reaches_m - ROUNDING_M
    }
}

/// Why nobody goes to a bench.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BenchRefusal {
    /// No lane has room to turn off to it.
    NoWayIn,
    /// The place before it lies in a lane, or too near a bench already taken or something that stands
    /// before it, or its way in does. Or the way in comes from behind, through the bench.
    InTheWay,
    /// The ground before it or on its way in has a hole.
    NoGround,
    NotLevel,
}

impl fmt::Display for BenchRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoWayIn => "no lane has room to turn off to it",
            Self::InTheWay => "its place or the way in is in the way of others",
            Self::NoGround => "the ground before it or on the way in has a hole",
            Self::NotLevel => "the ground before it is not level",
        })
    }
}

/// The stops of the benches and berths taken so far.
struct Taken<'a> {
    grid: &'a StreetGrid,
    north_west_m: Cell,
    streets: &'a Streets,
    room: &'a BerthRoom,
    spots: Vec<Spot>,
    stops: Vec<Stop>,
}

/// The way into a berth: straight from where the party turns off the lane.
fn way_in(berth: Berth) -> [Point; 2] {
    [berth.turn, berth.at]
}

fn stop(node: usize, kind: StopKind, berth: Berth) -> Stop {
    Stop {
        node,
        kind,
        berth: Some(berth),
    }
}

impl Taken<'_> {
    /// Takes `berth`, reached from `node`, unless it has no room beside those taken.
    fn take(&mut self, (node, berth): (usize, Berth)) {
        let spot = Spot {
            way_in: way_in(berth),
            reach_m: self.room.reach_of_m(berth.size),
        };
        if self.is_free(&spot) && self.carries(berth) && self.is_level_within(berth, spot.reach_m) {
            self.spots.push(spot);
            self.stops.push(stop(node, StopKind::StreetEnd, berth));
        }
    }

    /// Takes the place before `bench` and gives its stop.
    fn take_bench(
        &mut self,
        benches: &Benches,
        bench: Bench,
        dead_ends: &[DeadEnd],
    ) -> Result<Stop, BenchRefusal> {
        let (node, berth) = self
            .way_to_a_bench(benches.stand_at(bench), dead_ends)
            .ok_or(BenchRefusal::NoWayIn)?;
        let spot = Spot {
            way_in: way_in(berth),
            reach_m: benches.reach_m,
        };
        // The city names the bench itself among the things beside the ways.
        let mut others = self.spots.iter();
        let is_clear_of_others = others.all(|other| {
            benches.is_at_or_behind(bench, other.at(), other.reach_m)
                || spot.is_clear_of(other, self.room.between_parties_m)
        });
        let comes_from_before_it =
            off_path_m(&spot.way_in, bench.at) >= distance(spot.at(), bench.at) - ROUNDING_M;
        if !(self.is_off_every_lane(&spot) && is_clear_of_others && comes_from_before_it) {
            return Err(BenchRefusal::InTheWay);
        }
        if !self.carries_to_a_side(berth, benches.side_m) {
            return Err(BenchRefusal::NoGround);
        }
        if !self.is_level_within(berth, benches.side_m) {
            return Err(BenchRefusal::NotLevel);
        }
        self.spots.push(spot);
        let seat = benches.seat_of(bench);
        let kind = if bench.to_wait_on {
            StopKind::BenchToWaitOn(seat)
        } else {
            StopKind::Bench(seat)
        };
        Ok(stop(node, kind, berth))
    }

    /// The shortest way in to a bench's place `at`, with the node it is reached from. People turn
    /// off a lane at its dead end or clear of the corner. Of two as short, the first lane's counts.
    fn way_to_a_bench(&self, at: Point, dead_ends: &[DeadEnd]) -> Option<(usize, Berth)> {
        let streets = self.streets;
        let ways = (0..streets.lanes.len()).filter_map(|index| {
            let node = end_reached_from(streets, index, dead_ends);
            let lane = LaneFrom::of(streets, index, node);
            let is_dead_beyond = streets.lanes[index]
                .beyond(node)
                .is_some_and(|beyond| is_dead(beyond, dead_ends));
            let farthest_m = if is_dead_beyond {
                lane.length_m
            } else {
                lane.farthest_turn_m
            };
            let berth = lane.before_a_bench(at, lane.nearest_turn_m..=farthest_m)?;
            Some((node, berth))
        });
        ways.min_by(|(_, one), (_, other)| {
            let [one_m, other_m] = [one, other].map(|berth| distance(berth.turn, berth.at));
            one_m.total_cmp(&other_m)
        })
    }

    /// Whether those in `spot` keep out of every lane and clear of everybody in a place taken.
    fn is_free(&self, spot: &Spot) -> bool {
        let mut others = self.spots.iter();
        self.is_off_every_lane(spot)
            && others.all(|other| spot.is_clear_of(other, self.room.between_parties_m))
    }

    fn is_off_every_lane(&self, spot: &Spot) -> bool {
        let mut lanes = self.streets.lanes.iter();
        let is_clear_of = |lane: &Lane| {
            let off_middle_m = lane.half_width_m + spot.reach_m - ROUNDING_M;
            off_path_m(&lane.path, spot.at()) >= off_middle_m
        };
        lanes.all(is_clear_of)
    }

    /// Whether the walk map carries a party on its way in and in its berth. A party has the lane's
    /// half width to each side of its way, somebody alone only their own reach.
    fn carries(&self, berth: Berth) -> bool {
        let reach_m = self.room.reach_of_m(berth.size);
        let side_m = match berth.size {
            BerthSize::Party => self.streets.lanes[berth.lane].half_width_m.max(reach_m),
            BerthSize::Alone => reach_m,
        };
        self.carries_to_a_side(berth, side_m)
    }

    fn carries_to_a_side(&self, berth: Berth, side_m: f32) -> bool {
        let [turn, at] = way_in(berth).map(|point| Block {
            min: point,
            max: point,
        });
        let area = envelope(turn, at).grown([side_m; 2]);
        supported(self.grid, self.north_west_m, &[area])
    }

    /// Whether those within `reach_m` of `berth` stand level there: on the drawn stair where the
    /// ways climb it, and on the walk map elsewhere.
    fn is_level_within(&self, berth: Berth, reach_m: f32) -> bool {
        let most_cm = (self.room.level_m * 100.0).round();
        level_cm(self.grid, self.streets, berth.at, reach_m).is_some_and(|cm| cm <= most_cm)
    }
}

/// The places found on the ways.
pub(super) struct Places {
    pub benches: Vec<Stop>,
    pub benches_left_out: Vec<(Bench, BenchRefusal)>,
    pub berths: Vec<Stop>,
}

/// The places before `benches`, then a stop for every berth of `room` at the dead ends of `streets`
/// and beside its lanes, those for parties first, or the first dead end with no room for a party.
pub(super) fn places(
    grid: &StreetGrid,
    north_west_m: Cell,
    streets: &Streets,
    room: &BerthRoom,
    benches: &Benches,
) -> Result<Places, Point> {
    let dead_ends: Vec<DeadEnd> = DeadEnd::all(streets).collect();
    let mut taken = Taken {
        grid,
        north_west_m,
        streets,
        room,
        spots: streets.in_the_way.iter().map(Spot::of_a_thing).collect(),
        stops: Vec::new(),
    };
    let mut bench_stops = Vec::new();
    let mut benches_left_out = Vec::new();
    for &bench in &benches.all {
        match taken.take_bench(benches, bench, &dead_ends) {
            Ok(stop) => bench_stops.push(stop),
            Err(refusal) => benches_left_out.push((bench, refusal)),
        }
    }
    for end in &dead_ends {
        let before = taken.stops.len();
        for berth in end.candidates(streets, room) {
            taken.take(berth);
        }
        if taken.stops.len() == before {
            return Err(streets.nodes[end.node]);
        }
    }
    for size in [BerthSize::Party, BerthSize::Alone] {
        for berth in along_the_lanes(streets, room, &dead_ends, size) {
            taken.take(berth);
        }
    }
    Ok(Places {
        benches: bench_stops,
        benches_left_out,
        berths: taken.stops,
    })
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
