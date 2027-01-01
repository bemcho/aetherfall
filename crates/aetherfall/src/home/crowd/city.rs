//! The residents' ways through the city: the straight runs of each area, turned into lanes and
//! proven against the city's walk map. In an area that is not carried nobody walks, and the others
//! keep their people. No way leads to a hall or into the plaza yet.

mod areas;
mod benches;
mod berths;
pub(super) mod stair;
#[cfg(test)]
mod walk_tests;

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use bevy::log::{info, warn};

use self::{areas::AreaPlan, benches::Benches, berths::Places};
use super::{
    Area, BerthRoom, Block, Corners, Lane, Point, Route, Streets, TableLayout, between, distance,
    map_point, report_empty,
};
#[cfg(test)]
use super::{Berth, BerthSize, Circle, SAME_POINT_M, Stop, StopKind, mitre, off_path_m};
use crate::home::ground::StreetGrid;

type Cell = [i32; 2];
type Run = [Cell; 2];

/// A straight way over the city's ground.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Way {
    run: Run,
    /// From its middle to its side.
    half_width_m: f32,
}

const MAX_STEP_CM: u32 = 36;
/// The city's walk map starts here.
const CITY_NORTH_WEST: Cell = [-492, -380];
/// From a way's middle to its side: room for people several times a real person's size. It measures
/// the ways over the city's ground, as the runs do, so it stays in city units: a larger size of
/// people never widens them.
pub(in crate::home) const HALF_WIDTH_M: f32 = 5.0;
/// The great stair as the city's table has it. The runs that climb it were measured beside it.
const MAIN_STAIR: Run = [[3, 146], [3, 340]];
const MAIN_STAIR_WIDTH_M: i32 = 6;
/// Why the residents of an area have no ways to walk.
#[derive(Debug, PartialEq)]
pub(in crate::home) enum WaysError {
    NoWalkMap,
    /// The great stair is not the one the runs were measured beside.
    AnotherStair,
    /// The walk map does not carry this run.
    Run(Run),
    /// Each run is carried alone, but not the crossings and turns between them.
    Joins,
    /// The walk map carries no party waiting at this end of a run.
    NoRoomToWait(Point),
    /// The walk map does not have the drawn steps of the great stair here.
    StairSteps(Point),
}

impl fmt::Display for WaysError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoWalkMap => write!(f, "the city has no walk map"),
            Self::AnotherStair => write!(f, "the great stair is not where the ways were measured"),
            Self::Run([from, to]) => {
                write!(f, "the walk map does not carry the run {from:?} to {to:?}")
            }
            Self::Joins => write!(f, "the walk map does not carry the runs joined"),
            Self::NoRoomToWait(at) => {
                write!(f, "the walk map has no room to wait at the end {at:?}")
            }
            Self::StairSteps(at) => {
                write!(
                    f,
                    "the walk map does not have the great stair's steps at {at:?}"
                )
            }
        }
    }
}

impl std::error::Error for WaysError {}

/// Check the union, including steps across box seams and diagonal neighbours at corners.
/// Use the same north-west corner as StreetGrid::new. Subtract it in f32 before
/// flooring either limit, since the subtraction can round onto the next cell.
fn supported(grid: &StreetGrid, north_west_m: Cell, boxes: &[Block]) -> bool {
    let Some(heights) = cell_heights_cm(grid, north_west_m, boxes) else {
        return false;
    };
    heights.iter().all(|(&[x, z], &cm)| {
        [[1, 0], [-1, 1], [0, 1], [1, 1]]
            .into_iter()
            .all(|[dx, dz]| {
                heights
                    .get(&[x + dx, z + dz])
                    .is_none_or(|&other| cm.abs_diff(other) <= MAX_STEP_CM)
            })
    })
}

/// The height of every cell of the walk map under `boxes`, or none where one has no ground.
fn cell_heights_cm(
    grid: &StreetGrid,
    north_west_m: Cell,
    boxes: &[Block],
) -> Option<BTreeMap<Cell, i32>> {
    let origin = map_point(north_west_m);
    let cell = |p: Point| [0, 1].map(|i| (p[i] - origin[i]).floor() as i32);
    let mut heights = BTreeMap::new();
    for block in boxes {
        let [west, north] = cell(block.min);
        let [east, south] = cell(block.max);
        for z in north..=south {
            for x in west..=east {
                let at = [origin[0] + x as f32, origin[1] + z as f32];
                let m = grid.street_height_m(at)?;
                // The export is signed centimetres. Recover them before subtracting.
                heights.insert([x, z], (m * 100.0).round() as i32);
            }
        }
    }
    Some(heights)
}

fn envelope(a: Block, b: Block) -> Block {
    Block {
        min: [0, 1].map(|i| a.min[i].min(b.min[i])),
        max: [0, 1].map(|i| a.max[i].max(b.max[i])),
    }
}

/// Largest spacing up to the exact distance between two f32 coordinates.
fn displacement_spacing(a: f32, b: f32) -> f32 {
    // Put the larger magnitude first so FastTwoSum recovers the rounding
    // residual exactly, even if the smaller coordinate is tiny.
    let (a, b) = if a.abs() >= b.abs() { (a, b) } else { (b, a) };
    let delta = a - b;
    let residual = (a - delta) - b;
    let span = delta.abs();
    // At a power of two the lower spacing suffices unless the exact
    // magnitude was larger and rounded down onto the boundary.
    if residual != 0.0 && residual.is_sign_positive() == delta.is_sign_positive() {
        span.next_up() - span
    } else {
        span - span.next_down()
    }
}

/// Route::at offsets both ends before computing from + (to - from) * t.
/// For each file this is monotone in t, so two sections bound the whole interval.
fn section(from: Block, to: Block, unchanged: [bool; 2], t: f32) -> Block {
    let mut bounds = Block {
        min: between(from.min, to.min, t),
        max: between(from.max, to.max, t),
    };
    for (i, constant) in unchanged.into_iter().enumerate() {
        // With a fixed start, interpolation is monotone in the destination too.
        // A constant coordinate along each file needs no rounding allowance either.
        if from.min[i] == from.max[i] || constant {
            continue;
        }
        // When the start varies across files, cancellation can put an interior
        // file beyond both outside ones. Bound the exact interpolation in f64.
        // Subtraction and multiplication each round by at most half a spacing
        // at the largest displacement. Multiplying by one is exact. The cast
        // accounts for the final f32 addition's rounding.
        let spacing = displacement_spacing(to.max[i], from.min[i])
            .max(displacement_spacing(from.max[i], to.min[i]));
        let spacing = f64::from(spacing);
        let error = if t == 1.0 { spacing * 0.5 } else { spacing };
        let t = f64::from(t);
        let lerp = |a: f32, b: f32| f64::from(a) * (1.0 - t) + f64::from(b) * t;
        bounds.min[i] = (lerp(from.min[i], to.min[i]) - error) as f32;
        bounds.max[i] = (lerp(from.max[i], to.max[i]) + error) as f32;
    }
    bounds
}

fn cover_leg(
    boxes: &mut Vec<Block>,
    route: &Route,
    i: usize,
    [start, end]: [Point; 2],
    half_width_m: f32,
) -> bool {
    // Route::at divides by the difference of the accumulated f32 distances.
    if route.reached_m[i + 1] <= route.reached_m[i] {
        return false;
    }
    let [a, b] = [route.points[i], route.points[i + 1]];
    let heading = route.headings[i];
    // Two nearby turns can fold a file back.
    let inset = (end[0] - start[0]) * heading[0] + (end[1] - start[1]) * heading[1];
    let length = distance(a, b);
    if inset.abs() * half_width_m >= length {
        return false;
    }
    let files =
        |p, right: Point| Block { min: p, max: p }.grown(right.map(|r| r.abs() * half_width_m));
    let from = files(a, start);
    let to = files(b, end);
    let unchanged = [0, 1].map(|i| a[i] == b[i] && start[i] == end[i]);
    // Keep slanted spurs in short sections instead of filling the entire rectangle.
    let count = if a[0] == b[0] || a[1] == b[1] {
        1
    } else {
        length.ceil() as usize
    };
    let mut previous = from;
    for step in 1..=count {
        let mut next = section(from, to, unchanged, step as f32 / count as f32);
        if step == count {
            // Include both the incoming file at t = 1 and the declared join
            // where Route::at switches to the next leg at t = 0.
            next = envelope(next, to);
        }
        boxes.push(envelope(previous, next));
        previous = next;
    }
    true
}

/// Check a complete path, including the closing turn of a hall loop. A width of
/// zero checks the track of a single walker. Straight ends have no extra cap.
/// Pass the north-west corner used to construct the grid. The tests walk every
/// trip of a network through it.
#[cfg(test)]
pub(super) fn safe_corridor(
    grid: &StreetGrid,
    north_west_m: Cell,
    path: &[Point],
    half_width_m: f32,
) -> bool {
    if path.len() < 2
        || !half_width_m.is_finite()
        || half_width_m < 0.0
        || path.iter().any(|&p| grid.street_height_m(p).is_none())
        || path.windows(2).any(|p| distance(p[0], p[1]) < SAME_POINT_M)
    {
        return false;
    }
    let route = Route::through(path.to_vec());
    let last = path.len() - 1;
    let closing = (path[0] == path[last]).then(|| mitre(route.rights[last], route.rights[0]));
    // At a reversal the sides cancel. Depending on rounding, mitre can produce
    // either a zero vector or a non-finite one.
    if route
        .rights
        .iter()
        .chain(closing.iter())
        .any(|&[x, z]| !x.is_finite() || !z.is_finite() || [x, z] == [0.0, 0.0])
    {
        return false;
    }
    let mut boxes = Vec::new();
    for i in 0..last {
        let mut rights = [route.rights[i], route.rights[i + 1]];
        if !cover_leg(&mut boxes, &route, i, rights, half_width_m) {
            return false;
        }
        // Cover the closing mitre in addition to the sampler's open ends.
        if let Some(corner) = closing
            && (i == 0 || i + 1 == last)
        {
            if i == 0 {
                rights[0] = corner;
            } else {
                rights[1] = corner;
            }
            if !cover_leg(&mut boxes, &route, i, rights, half_width_m) {
                return false;
            }
        }
    }
    supported(grid, north_west_m, &boxes)
}

/// A route can end here or continue along any other edge, including straight on.
fn continuations(neighbours: &[Cell], back: Cell) -> impl Iterator<Item = Option<Cell>> + '_ {
    let onward = neighbours.iter().copied().filter(move |&p| p != back);
    std::iter::once(None).chain(onward.map(Some))
}

/// Only the immediately preceding and following legs affect the two mitres.
/// Include open ends as well, since interpolation can overshoot an unoffset end.
fn edge_bounds(
    [a, b]: Run,
    neighbours: &BTreeMap<Cell, Vec<Cell>>,
    half_width_m: f32,
) -> Option<Block> {
    let mut boxes = Vec::new();
    for [from, to] in [[a, b], [b, a]] {
        for before in continuations(&neighbours[&from], to) {
            for after in continuations(&neighbours[&to], from) {
                let points = before.into_iter().chain([from, to]).chain(after);
                let route = Route::through(points.map(map_point).collect());
                let i = usize::from(before.is_some());
                let rights = [route.rights[i], route.rights[i + 1]];
                if !cover_leg(&mut boxes, &route, i, rights, half_width_m) {
                    return None;
                }
            }
        }
    }
    // All traversals sweep the same transverse width. Combine their longitudinal
    // bounds (including the corner squares) before checking the grid once.
    boxes.into_iter().reduce(envelope)
}

/// Return canonical east/south edges with common endpoints at crosses and tees.
/// Reject the whole candidate on an unsafe join, so equal endpoints can never
/// silently connect two streets whose turn is unsupported.
/// Pass the north-west corner used to construct the grid.
fn split_crossings(grid: &StreetGrid, north_west_m: Cell, ways: &[Way]) -> Option<Vec<Way>> {
    let mut ways = ways.to_vec();
    for way in &mut ways {
        way.run.sort();
        let [a, b] = way.run;
        let is_wide = way.half_width_m.is_finite() && way.half_width_m > 0.0;
        if !is_wide || a == b || (a[0] != b[0] && a[1] != b[1]) {
            return None;
        }
    }
    ways.sort_by_key(|way| way.run);
    ways.dedup();
    let mut cuts: Vec<_> = ways.iter().map(|way| BTreeSet::from(way.run)).collect();
    let mut turns = BTreeSet::new();
    for (i, [a, b]) in ways.iter().map(|way| way.run).enumerate() {
        for (j, [c, d]) in ways.iter().map(|way| way.run).enumerate().skip(i + 1) {
            let lo = [a[0].max(c[0]), a[1].max(c[1])];
            let hi = [b[0].min(d[0]), b[1].min(d[1])];
            if lo[0] > hi[0] || lo[1] > hi[1] {
                continue;
            }
            if lo != hi {
                return None; // Overlapping collinear runs have no unique crossing.
            }
            if (a[0] == b[0]) != (c[0] == d[0]) {
                cuts[i].insert(lo);
                cuts[j].insert(lo);
                turns.insert(lo);
            }
        }
    }
    let mut edges = Vec::new();
    let mut neighbours: BTreeMap<Cell, Vec<Cell>> = BTreeMap::new();
    for (points, half_width_m) in cuts.iter().zip(ways.iter().map(|way| way.half_width_m)) {
        for (&a, &b) in points.iter().zip(points.iter().skip(1)) {
            let corners = [a, b].into_iter().filter(|p| turns.contains(p)).count();
            if distance(map_point(a), map_point(b)) <= corners as f32 * half_width_m {
                return None;
            }
            edges.push(Way {
                run: [a, b],
                half_width_m,
            });
            neighbours.entry(a).or_default().push(b);
            neighbours.entry(b).or_default().push(a);
        }
    }
    let mut boxes = Vec::with_capacity(edges.len());
    for &edge in &edges {
        boxes.push(edge_bounds(edge.run, &neighbours, edge.half_width_m)?);
    }
    supported(grid, north_west_m, &boxes).then_some(edges)
}

/// The areas of the city, with places of `room` where its walk map carries their ways. It fails
/// when it carries none.
pub(super) fn city_areas(table: &TableLayout, room: &BerthRoom) -> Result<Vec<Area>, WaysError> {
    let areas = proven_areas(table, room, &areas::shipped())?;
    let ways = areas.iter().filter_map(|area| area.streets.as_ref());
    let stops = ways.flat_map(|streets| &streets.stops);
    let benches = stops.filter(|stop| stop.is_before_a_bench()).count();
    info!("Home life: ways to {benches} benches");
    Ok(areas)
}

/// The areas of `plans`. Each is proven by itself, so one that the city does not carry has no ways
/// and changes none of the others.
fn proven_areas(
    table: &TableLayout,
    room: &BerthRoom,
    plans: &[AreaPlan],
) -> Result<Vec<Area>, WaysError> {
    let grid = table.street_grid.as_ref().ok_or(WaysError::NoWalkMap)?;
    let all_benches = Benches::shipped();
    let mut proven = Vec::with_capacity(plans.len());
    let mut refusal = None;
    for (index, plan) in plans.iter().enumerate() {
        if let Some(host) = &plan.lives_with {
            proven.push(Area {
                name: plan.name.clone(),
                people: Some(plan.people),
                streets: None,
                lives_with: plans.iter().position(|other| other.name == *host),
            });
            continue;
        }
        let benches = areas::benches_of(index, plans, &all_benches);
        let streets = match area_streets(table, grid, plan, room, &benches) {
            Ok(streets) => Some(streets),
            Err(error) => {
                report_empty(index, &plan.name, &error);
                refusal = Some(error);
                None
            }
        };
        proven.push(Area {
            name: plan.name.clone(),
            people: Some(plan.people),
            streets,
            lives_with: None,
        });
    }
    match refusal {
        Some(error) if proven.iter().all(|area| area.streets.is_none()) => Err(error),
        _ => Ok(proven),
    }
}

/// The ways of `plan` with places of `room`, all of them or none, and the places before `benches`.
fn area_streets(
    table: &TableLayout,
    grid: &StreetGrid,
    plan: &AreaPlan,
    room: &BerthRoom,
    benches: &Benches,
) -> Result<Streets, WaysError> {
    let half_width_m = plan.half_width_m();
    let stair_side_m = MAIN_STAIR_WIDTH_M as f32 * 0.5;
    let climbs_the_drawn_stair = plan.comes_within(half_width_m + stair_side_m, MAIN_STAIR);
    if climbs_the_drawn_stair && !has_the_main_stair(table) {
        return Err(WaysError::AnotherStair);
    }
    let ways: Vec<Way> = plan.ways().collect();
    let lanes = proven_lanes(grid, CITY_NORTH_WEST, &ways)?;
    let disagreement = |way: &Way| stair::first_disagreement(grid, &[way.run], way.half_width_m);
    if climbs_the_drawn_stair && let Some(at) = ways.iter().find_map(disagreement) {
        return Err(WaysError::StairSteps(at));
    }
    let streets = Streets {
        climbs_the_drawn_stair,
        in_the_way: plan.in_the_way.clone(),
        ..lanes
    };
    with_places(grid, CITY_NORTH_WEST, streets, room, benches)
}

fn has_the_main_stair(table: &TableLayout) -> bool {
    let mut stairs = table.stair_segments.clone();
    stairs.iter_mut().for_each(|ends| ends.sort());
    stairs == [MAIN_STAIR] && table.stair_width_m == MAIN_STAIR_WIDTH_M
}

/// The ways of `runs` over a map that has no drawn stair and no benches, proven as the city's are.
#[cfg(test)]
fn proven_ways(
    grid: &StreetGrid,
    origin: Cell,
    runs: &[Run],
    room: &BerthRoom,
) -> Result<Streets, WaysError> {
    let lanes = proven_lanes(grid, origin, &ways_of(runs, HALF_WIDTH_M))?;
    with_places(grid, origin, lanes, room, &Benches::none())
}

/// Ways along `runs`, all of one width.
#[cfg(test)]
fn ways_of(runs: &[Run], half_width_m: f32) -> Vec<Way> {
    let runs = runs.iter();
    runs.map(|&run| Way { run, half_width_m }).collect()
}

/// The lanes of `ways`, only if the map carries every one and every join of them.
fn proven_lanes(grid: &StreetGrid, origin: Cell, ways: &[Way]) -> Result<Streets, WaysError> {
    let Some(streets) = lanes(grid, origin, ways).filter(is_joined) else {
        let is_missing = |way: &&Way| split_crossings(grid, origin, &[**way]).is_none();
        let missing = ways.iter().find(is_missing);
        return Err(missing.map_or(WaysError::Joins, |way| WaysError::Run(way.run)));
    };
    Ok(streets)
}

/// `streets` with their berths and `benches`, only if there is room for a party at every end.
fn with_places(
    grid: &StreetGrid,
    origin: Cell,
    mut streets: Streets,
    room: &BerthRoom,
    benches: &Benches,
) -> Result<Streets, WaysError> {
    let places = places(grid, origin, &streets, room, benches).map_err(WaysError::NoRoomToWait)?;
    streets.stops = places.berths;
    if streets.stops.len() < 2 {
        return Err(WaysError::Joins);
    }
    // After the others, whose numbers stay the same with and without benches.
    streets.stops.extend(places.benches);
    // A party that waited before a junction would stand in the way of those who walk past.
    streets.halts_at_junctions = false;
    streets.parties_keep_apart = true;
    Ok(streets)
}

/// The places of `streets`. People come before benches: where the benches take the last room of an
/// end, nobody goes to any of them.
fn places(
    grid: &StreetGrid,
    origin: Cell,
    streets: &Streets,
    room: &BerthRoom,
    benches: &Benches,
) -> Result<Places, Point> {
    let find = |benches: &Benches| berths::places(grid, origin, streets, room, benches);
    if benches.all.is_empty() {
        return find(benches);
    }
    let places = match find(benches) {
        Ok(places) => places,
        Err(at) => {
            let without = find(&Benches::none())?;
            let number = benches.all.len();
            warn!("Home life: no bench of {number} is used, they leave no room to wait at {at:?}");
            return Ok(without);
        }
    };
    for (bench, refusal) in &places.benches_left_out {
        warn!(
            "Home life: nobody goes to the bench at {:?}: {refusal}",
            bench.at
        );
    }
    Ok(places)
}

/// The lanes of `ways`, without any stop yet.
fn lanes(grid: &StreetGrid, origin: Cell, ways: &[Way]) -> Option<Streets> {
    // Canonical edge order also fixes node, stop and detour-draw indices.
    let edges = split_crossings(grid, origin, ways)?;
    let widths_m = edges.iter().map(|edge| edge.half_width_m);
    let half_width_m = widths_m.fold(0.0, f32::max);
    let mut corners = Corners::default();
    let mut lanes = Vec::new();
    for edge in edges {
        let path = edge.run.map(map_point);
        lanes.push(Lane {
            ends: path.map(|p| corners.node(p)),
            path: path.to_vec(),
            half_width_m: edge.half_width_m,
        });
    }
    Some(Streets {
        half_width_m,
        nodes: corners.0,
        lanes,
        stops: Vec::new(),
        in_the_way: Vec::new(),
        halts_at_junctions: true,
        parties_keep_apart: false,
        strips: Vec::new(), // Grid heights replace the old raised strips.
        climbs_the_drawn_stair: false,
    })
}

/// Whether every node can be walked to from every other.
fn is_joined(streets: &Streets) -> bool {
    !streets.nodes.is_empty()
        && streets
            .ways_from(0, |_| 1.0)
            .cost
            .iter()
            .all(|cost| cost.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::layout::{Place, builtin_table, parse_city_table};
    use crate::home::walkers::figures::ResidentRules;
    use crate::home::walkers::life::{
        Activity, Moment, Role, StreetLife, check_party_schedule, planner_residents,
    };
    use sha2::{Digest, Sha256};
    use std::{env, fs, path::PathBuf};

    const ORIGIN: Cell = [-5, -5];

    fn grid(height: impl FnMut(Cell) -> Option<f32>) -> StreetGrid {
        square_grid(5, height)
    }

    fn square_grid(radius: i32, mut height: impl FnMut(Cell) -> Option<f32>) -> StreetGrid {
        let mut cells = Vec::new();
        for z in -radius..=radius {
            for x in -radius..=radius {
                cells.push(height([x, z]));
            }
        }
        StreetGrid::new([-radius; 2], (2 * radius + 1) as usize, &cells).unwrap()
    }

    const EAST: Run = [[-4, 0], [4, 0]];
    const SOUTH: Run = [[0, -4], [0, 4]];

    /// The edges of `runs`, all of one width.
    fn split_crossings(
        grid: &StreetGrid,
        origin: Cell,
        runs: &[Run],
        half_width_m: f32,
    ) -> Option<Vec<Run>> {
        let edges = super::split_crossings(grid, origin, &ways_of(runs, half_width_m))?;
        Some(edges.into_iter().map(|edge| edge.run).collect())
    }

    /// Ways for the planner's tests: the lanes of `runs`, with a stop without a berth on every
    /// dead end the map carries a ring round.
    fn network(
        grid: &StreetGrid,
        origin: Cell,
        runs: &[Run],
        half_width_m: f32,
        ring_m: f32,
    ) -> Option<Streets> {
        let mut streets = lanes(grid, origin, &ways_of(runs, half_width_m))?;
        let carries_a_ring = |node: usize| {
            let mut others = streets.lanes.iter().filter_map(|lane| lane.beyond(node));
            let (Some(other), None) = (others.next(), others.next()) else {
                return false;
            };
            // Life's Way joins each seat to the offset file by a straight segment, in either
            // direction. Bound both by one rectangle: full file width across the lane, ring
            // reach even past its end.
            let at = streets.nodes[node];
            let across = usize::from(at[0] != streets.nodes[other][0]);
            let mut reach = [ring_m; 2];
            reach[across] = ring_m.max(half_width_m);
            supported(grid, origin, &[Block { min: at, max: at }.grown(reach)])
        };
        let stops = (0..streets.nodes.len())
            .filter(|&node| carries_a_ring(node))
            .map(|node| Stop {
                node,
                kind: StopKind::StreetEnd,
                berth: None,
            })
            .collect();
        streets.stops = stops;
        (streets.stops.len() >= 2 && is_joined(&streets)).then_some(streets)
    }

    fn check_trips(streets: &Streets, grid: &StreetGrid, origin: Cell) {
        for from in &streets.stops {
            let ways = streets.ways_from(from.node, |i| streets.lanes[i].length_m());
            for to in &streets.stops {
                if from.node == to.node {
                    continue;
                }
                let mut points = vec![streets.nodes[from.node]];
                for (path, node) in streets.paths_to(&ways, to.node) {
                    assert_eq!(path.first(), points.last());
                    assert_eq!(path.last(), Some(&streets.nodes[node]));
                    points.extend(path.into_iter().skip(1));
                }
                assert_eq!(points.last(), Some(&streets.nodes[to.node]));
                assert!(
                    safe_corridor(grid, origin, &points, streets.half_width_m),
                    "{points:?}"
                );
            }
        }
    }

    #[test]
    fn bridge_joins_both_banks_in_both_directions_with_stable_stops() {
        let west = [[-3, -4], [-3, 4]];
        let east = [[3, -4], [3, 4]];
        let bridge = [[-3, 0], [3, 0]];
        let runs = [west, bridge, east];
        // Include two metres beyond each bank end for the waiting parties.
        let origin = [-6, -6];
        let banks = square_grid(6, |[x, _]| Some(if x.abs() < 2 { 0.25 } else { 0.0 }));
        let streets = network(&banks, origin, &runs, 1.0, 2.0).unwrap();
        assert_eq!(streets.lanes.len(), 5);
        let destinations = |s: &Streets| {
            s.stops
                .iter()
                .map(|stop| {
                    assert_eq!(stop.kind, StopKind::StreetEnd);
                    s.nodes[stop.node]
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            destinations(&streets),
            [west[0], west[1], east[0], east[1]].map(map_point)
        );
        check_trips(&streets, &banks, origin);

        let shuffled = [east, [bridge[1], bridge[0]], west, bridge];
        let again = network(&banks, origin, &shuffled, 1.0, 2.0).unwrap();
        assert_eq!(streets.nodes, again.nodes);
        assert_eq!(destinations(&streets), destinations(&again));
        assert!(
            streets
                .lanes
                .iter()
                .map(|l| l.ends)
                .eq(again.lanes.iter().map(|l| l.ends))
        );

        // Even a completely supported space between runs is not a declared lane.
        assert!(network(&banks, origin, &[east, west], 1.0, 2.0).is_none());
        for gap in [[0, 0], [1, 1], [-4, 1]] {
            let broken = square_grid(6, |p| (p != gap).then_some(0.0));
            assert!(network(&broken, origin, &runs, 1.0, 2.0).is_none());
        }
    }

    #[test]
    fn supported_legs_cannot_turn_across_a_missing_outer_corner() {
        let bend = [[[-4, 0], [0, 0]], [[0, 0], [0, 4]]];
        let gap = grid(|p| (p != [1, -1]).then_some(0.0));
        for leg in bend {
            assert!(split_crossings(&gap, ORIGIN, &[leg], 1.0).is_some());
        }
        assert!(split_crossings(&gap, ORIGIN, &bend, 1.0).is_none());
    }

    /// A flat map under the city's runs, but for the cells `is_missing` picks.
    pub(super) fn square_map(is_missing: impl Fn(Cell) -> bool) -> (StreetGrid, Cell) {
        square_map_of(|cell| (!is_missing(cell)).then_some(0.0))
    }

    /// A map under the city's runs with the height `height` gives each cell.
    fn square_map_of(height: impl Fn(Cell) -> Option<f32>) -> (StreetGrid, Cell) {
        const WEST: i32 = -60;
        const NORTH: i32 = 40;
        const WIDTH: i32 = 125;
        const DEPTH: i32 = 310;
        let cells: Vec<_> = (0..WIDTH * DEPTH)
            .map(|i| [WEST + i % WIDTH, NORTH + i / WIDTH])
            .map(height)
            .collect();
        let grid = StreetGrid::new([WEST, NORTH], WIDTH as usize, &cells).unwrap();
        (grid, [WEST, NORTH])
    }

    /// The runs of the square before the Weigh House and of the great stair.
    pub(super) fn square_runs() -> Vec<Run> {
        areas::shipped().swap_remove(0).runs
    }

    /// The room a party of the city's residents has at a berth.
    fn room() -> BerthRoom {
        ResidentRules::shipped().berth
    }

    fn city_ways(is_missing: impl Fn(Cell) -> bool) -> Result<Streets, WaysError> {
        let (grid, origin) = square_map(is_missing);
        proven_ways(&grid, origin, &square_runs(), &room())
    }

    #[test]
    fn the_citys_runs_cross_the_square_both_ways_and_join_the_great_stair() {
        let (grid, origin) = square_map(|_| false);
        let streets = proven_ways(&grid, origin, &square_runs(), &room()).unwrap();
        assert_eq!(streets.half_width_m, HALF_WIDTH_M);
        assert!(!streets.halts_at_junctions);
        // Every dead end has berths, and all reach one another.
        let is_dead_end = |node: &usize| {
            let lanes = streets.lanes.iter();
            lanes.filter(|lane| lane.ends.contains(node)).count() == 1
        };
        let dead_ends = (0..streets.nodes.len()).filter(is_dead_end);
        for node in dead_ends.clone() {
            assert!(
                streets.stops.iter().any(|stop| stop.node == node),
                "no berth at {:?}",
                streets.nodes[node]
            );
        }
        assert_eq!(dead_ends.count(), 5);
        check_trips(&streets, &grid, origin);
        let lanes_along = |axis: usize| {
            streets
                .lanes
                .iter()
                .filter(|lane| lane.path[0][axis] == lane.path[1][axis])
                .count()
        };
        assert!(lanes_along(0) > 0 && lanes_along(1) > 0);
        let head = [3.0, 295.0];
        assert!(streets.nodes.contains(&head));
    }

    /// Where a party turns off a lane for the berth of `stop`, and the berth.
    fn way_in(stop: &Stop) -> [Point; 2] {
        let berth = stop.berth.expect("every stop of the city has a berth");
        [berth.turn, berth.at]
    }

    /// Starts `points`, which leave a stop's node, where the party turns off to it at `turn`.
    fn start_at(points: &mut Vec<Point>, turn: Point) {
        let [node, next] = [points[0], points[1]];
        let through_m = distance(node, turn) + distance(turn, next);
        if through_m - distance(node, next) < SAME_POINT_M {
            points[0] = turn;
        } else {
            points.insert(0, turn);
        }
    }

    #[test]
    fn berths_keep_apart_and_out_of_every_lane_and_every_other_way_in() {
        let streets = city_ways(|_| false).unwrap();
        let room = room();
        let reach_m = |stop: &Stop| room.reach_of_m(stop.berth.expect("a berth").size);
        for (index, stop) in streets.stops.iter().enumerate() {
            let [_, at] = way_in(stop);
            let off_lane_m = HALF_WIDTH_M + reach_m(stop) - 1e-3;
            assert!(streets.off_lane_m(at) >= off_lane_m, "{at:?} in a lane");
            for (other, neighbour) in streets.stops.iter().enumerate() {
                if other == index {
                    continue;
                }
                let way = way_in(neighbour);
                let off_way_m = reach_m(stop) + reach_m(neighbour) - 1e-3;
                let apart_m = off_way_m + room.between_parties_m;
                assert!(distance(at, way[1]) >= apart_m, "{at:?} by {way:?}");
                if distance(way[0], way[1]) > 0.0 {
                    let off_m = super::super::off_path_m(&way, at);
                    assert!(off_m >= off_way_m, "{at:?} in the way {way:?}");
                }
            }
        }
    }

    /// The ways with the shipped benches over a flat square but for the cells `is_missing` picks.
    fn ways_with_benches(is_missing: impl Fn(Cell) -> bool) -> Streets {
        let (grid, origin) = square_map(is_missing);
        let lanes = proven_lanes(&grid, origin, &ways_of(&square_runs(), HALF_WIDTH_M)).unwrap();
        with_places(&grid, origin, lanes, &room(), &Benches::to_visit()).unwrap()
    }

    /// The places to wait in, without those before the benches.
    fn waits_of(streets: &Streets) -> Vec<Berth> {
        let stops = streets
            .stops
            .iter()
            .filter(|stop| !stop.is_before_a_bench());
        stops.filter_map(|stop| stop.berth).collect()
    }

    fn benches_of(streets: &Streets) -> Vec<Berth> {
        let stops = streets.stops.iter().filter(|stop| stop.is_before_a_bench());
        stops.filter_map(|stop| stop.berth).collect()
    }

    #[test]
    fn there_is_a_way_to_every_shipped_bench_clear_of_all_who_wait() {
        let streets = ways_with_benches(|_| false);
        let room = room();
        let shipped = Benches::to_visit();
        let benches = benches_of(&streets);
        assert_eq!(benches.len(), shipped.all.len());
        let waiting = waits_of(&streets);
        let waiting = waiting.iter().map(|one| (*one, room.reach_of_m(one.size)));
        let everybody: Vec<(Berth, f32)> = benches
            .iter()
            .map(|&bench| (bench, shipped.reach_m))
            .chain(waiting)
            .collect();
        for (index, bench) in benches.iter().enumerate() {
            assert!(streets.off_lane_m(bench.at) >= HALF_WIDTH_M + shipped.reach_m - 1e-3);
            let others = everybody.iter().enumerate();
            for (_, (other, reach_m)) in others.filter(|&(other, _)| other != index) {
                let reaches_m = shipped.reach_m + reach_m - 1e-3;
                let ways = [[bench.turn, bench.at], [other.turn, other.at]];
                let off_m = [(ways[0], other.at), (ways[1], bench.at)]
                    .map(|(way, at)| super::super::off_path_m(&way, at));
                assert!(off_m.iter().all(|&m| m >= reaches_m), "{bench:?} {other:?}");
            }
        }
    }

    /// The point `share` of the way in to `berth`.
    fn along(berth: &Berth, share: f32) -> Point {
        [0, 1].map(|axis| berth.turn[axis] + (berth.at[axis] - berth.turn[axis]) * share)
    }

    #[test]
    fn people_turn_off_to_a_bench_at_a_dead_end_or_clear_of_the_corners_and_cross_no_other_lane() {
        let streets = ways_with_benches(|_| false);
        let lanes_at = |node: usize| {
            let lanes = streets.lanes.iter();
            lanes.filter(|lane| lane.ends.contains(&node)).count()
        };
        let corners = (0..streets.nodes.len()).filter(|&node| lanes_at(node) > 1);
        let corners: Vec<Point> = corners.map(|node| streets.nodes[node]).collect();
        for bench in benches_of(&streets) {
            for &corner in &corners {
                let off_m = distance(bench.turn, corner);
                assert!(off_m > HALF_WIDTH_M * 2.0, "{bench:?} at {corner:?}");
            }
            for (index, lane) in streets.lanes.iter().enumerate() {
                if index == bench.lane {
                    continue;
                }
                for step in 0..=20_u8 {
                    let share = f32::from(step) / 20.0;
                    let on_the_way = along(&bench, share);
                    let off_m = super::super::off_path_m(&lane.path, on_the_way);
                    assert!(off_m > HALF_WIDTH_M, "{bench:?} crosses {:?}", lane.path);
                }
            }
        }
    }

    #[test]
    fn a_bench_before_uneven_ground_is_left_out_as_not_level() {
        let shipped = Benches::to_visit();
        let under_it = shipped.stand_at(shipped.all[0]).map(|m| m.floor() as i32);
        let step_m = room().level_m + 0.01;
        let (grid, origin) = square_map_of(|cell| {
            let off = [0, 1].map(|axis| cell[axis].abs_diff(under_it[axis]));
            Some(match off[0].max(off[1]) {
                0 => step_m,
                1 => step_m * 0.5,
                _ => 0.0,
            })
        });
        let lanes = proven_lanes(&grid, origin, &ways_of(&square_runs(), HALF_WIDTH_M)).unwrap();

        let places = berths::places(&grid, origin, &lanes, &room(), &shipped).unwrap();

        assert_eq!(
            places.benches_left_out,
            [(shipped.all[0], berths::BenchRefusal::NotLevel)]
        );
    }

    /// Why each of `benches` is left out of the flat square, with `things` beside its ways.
    fn refusals(benches: &Benches, things: Vec<Circle>) -> Vec<berths::BenchRefusal> {
        let (grid, origin) = square_map(|_| false);
        let ways = ways_of(&square_runs(), HALF_WIDTH_M);
        let streets = Streets {
            in_the_way: things,
            ..proven_lanes(&grid, origin, &ways).unwrap()
        };
        let places = berths::places(&grid, origin, &streets, &room(), benches).unwrap();
        let left_out = places.benches_left_out.into_iter();
        left_out.map(|(_, refusal)| refusal).collect()
    }

    /// The city's table of furniture names each bench, and its walk map the stones it stands on.
    #[test]
    fn a_bench_is_not_in_its_own_way_but_what_stands_before_it_is() {
        let shipped = Benches::to_visit();
        let thing = |at, radius_m| Circle { at, radius_m };
        let mut things = Vec::new();
        for bench in &shipped.all {
            let [east, south] = bench.looks;
            let beside = |ahead_m: f32, right_m: f32| {
                let [x, z] = bench.at;
                [
                    x + east * ahead_m - south * right_m,
                    z + south * ahead_m + east * right_m,
                ]
            };
            things.extend([-2.1, 0.0, 2.1].map(|right_m| thing(beside(0.0, right_m), 1.7)));
            let stones = [-3.7, 3.7].map(|right_m| thing(beside(0.5, right_m), 0.5));
            things.extend(stones);
        }
        assert_eq!(refusals(&shipped, things.clone()), []);

        let [x, z] = shipped.all[0].at;
        for in_the_way in [
            thing(shipped.stand_at(shipped.all[0]), 0.5),
            // Its middle is the bench's own, and its edge reaches over where people stand.
            thing([x, z], 2.5),
        ] {
            let with_it = [things.clone(), vec![in_the_way]].concat();
            assert_eq!(
                refusals(&shipped, with_it),
                [berths::BenchRefusal::InTheWay],
                "{in_the_way:?}"
            );
        }
    }

    #[test]
    fn nobody_goes_through_a_bench_to_sit_down_on_it() {
        let mut benches = Benches::to_visit();
        benches.all.truncate(1);
        assert_eq!(refusals(&benches, Vec::new()), []);
        // The same place to stand, with the bench between it and the lane.
        let stands_at = benches.stand_at(benches.all[0]);
        let bench = &mut benches.all[0];
        bench.at = [0, 1].map(|axis| 2.0 * stands_at[axis] - bench.at[axis]);
        bench.looks = bench.looks.map(|along| -along);
        assert_eq!(
            refusals(&benches, Vec::new()),
            [berths::BenchRefusal::InTheWay]
        );
    }

    #[test]
    fn a_bench_with_a_hole_on_the_way_to_it_is_left_out() {
        let shipped = Benches::to_visit();
        let first = shipped.stand_at(shipped.all[0]);
        let ways = ways_with_benches(|_| false);
        let ways = benches_of(&ways);
        let way = ways.iter().find(|bench| bench.at == first).expect("a way");
        // Past the lane's edge, and too far from the bench to lie under those who stand there.
        let past_the_edge = (HALF_WIDTH_M + 2.0) / distance(way.turn, way.at);
        let hole = along(way, past_the_edge);
        assert!(distance(hole, way.at) > shipped.side_m * 2.0);
        let hole = hole.map(|m| m.floor() as i32);

        let streets = ways_with_benches(|cell| cell == hole);

        let benches = benches_of(&streets);
        assert_eq!(benches.len(), shipped.all.len() - 1);
        assert!(benches.iter().all(|bench| bench.at != first));
    }

    #[test]
    fn a_bench_without_ground_before_it_is_left_out_and_the_others_stay() {
        let shipped = Benches::to_visit();
        let at = shipped.stand_at(shipped.all[0]);
        let under_it = at.map(|m| m.floor() as i32);

        let streets = ways_with_benches(|cell| cell == under_it);

        let benches = benches_of(&streets);
        assert_eq!(benches.len(), shipped.all.len() - 1);
        assert!(benches.iter().all(|bench| bench.at != at));
    }

    #[test]
    fn benches_that_take_the_last_room_of_an_end_are_all_left_out() {
        // One bench on the only place where a party can wait at the head of the stair.
        let is_missing = |[x, z]: Cell| z > 270 && (x == -6 || x == 12);
        let (grid, origin) = square_map(is_missing);
        let mut benches = Benches::to_visit();
        benches.all.truncate(1);
        let to_the_place = benches.stand_at(benches.all[0]);
        let past = [3.0, 295.0 + room().row_m];
        benches.all[0].at =
            [0, 1].map(|axis| benches.all[0].at[axis] + past[axis] - to_the_place[axis]);
        let lanes = proven_lanes(&grid, origin, &ways_of(&square_runs(), HALF_WIDTH_M)).unwrap();
        let with_the_bench = berths::places(&grid, origin, &lanes, &room(), &benches);
        assert_eq!(with_the_bench.err(), Some([3.0, 295.0]));

        let streets = with_places(&grid, origin, lanes, &room(), &benches).unwrap();

        assert!(benches_of(&streets).is_empty());
        let without = city_ways(is_missing).unwrap();
        assert_eq!(waits_of(&streets), waits_of(&without));
    }

    #[test]
    fn places_for_parties_come_first_and_places_for_one_fill_what_is_left() {
        let streets = city_ways(|_| false).unwrap();
        let sizes: Vec<BerthSize> = streets
            .stops
            .iter()
            .map(|stop| stop.berth.expect("a berth").size)
            .collect();
        let is_alone = |size: &BerthSize| *size == BerthSize::Alone;
        let first_alone = sizes.iter().position(is_alone);
        let first_alone = first_alone.expect("a place for one");
        assert!(sizes[first_alone..].iter().all(is_alone), "{sizes:?}");
    }

    #[test]
    fn a_trip_between_places_of_one_lane_or_node_goes_straight_and_is_long_enough() {
        let streets = city_ways(|_| false).unwrap();
        let [mut on_one_lane, mut round_a_node] = [0, 0];
        for &from in &streets.stops {
            let has_a_trip = streets.stops.iter().any(|&to| streets.is_a_trip(from, to));
            assert!(has_a_trip, "no trip from {from:?}");
            assert!(!streets.is_a_trip(from, from), "{from:?}");
            for &to in &streets.stops {
                let [one, other] = [from, to].map(|stop| stop.berth.expect("a berth"));
                let Some(way) = streets.short_way(from, to) else {
                    assert_ne!(from.node, to.node);
                    continue;
                };
                if !streets.is_a_trip(from, to) {
                    continue;
                }
                if one.lane == other.lane {
                    assert_eq!(way, [one.turn, other.turn]);
                    assert!(distance(one.turn, other.turn) >= HALF_WIDTH_M * 4.0);
                    on_one_lane += 1;
                } else {
                    let node = streets.nodes[from.node];
                    assert_eq!(way, [one.turn, node, other.turn]);
                    let clear_m = HALF_WIDTH_M * 2.0;
                    assert!(distance(node, one.turn) >= clear_m);
                    assert!(distance(node, other.turn) >= clear_m);
                    round_a_node += 1;
                }
            }
        }
        assert!(on_one_lane > 0 && round_a_node > 0);
    }

    #[test]
    fn a_party_can_walk_from_every_berth_to_every_berth_at_another_end() {
        let (grid, origin) = square_map(|_| false);
        let streets = proven_ways(&grid, origin, &square_runs(), &room()).unwrap();
        let for_parties = || {
            let stops = streets.stops.iter();
            stops.filter(|stop| {
                stop.berth
                    .is_some_and(|berth| berth.size == BerthSize::Party)
            })
        };
        for from in for_parties() {
            let ways = streets.ways_from(from.node, |i| streets.lanes[i].length_m());
            for to in for_parties().filter(|to| to.node != from.node) {
                let mut points: Vec<Point> = Vec::new();
                for (path, _) in streets.paths_to(&ways, to.node) {
                    points.extend(path.into_iter().skip(usize::from(!points.is_empty())));
                }
                let [turn_from, berth_from] = way_in(from);
                let [turn_to, berth_to] = way_in(to);
                start_at(&mut points, turn_from);
                points.reverse();
                start_at(&mut points, turn_to);
                points.reverse();
                points.insert(0, berth_from);
                points.push(berth_to);
                points.dedup_by(|a, b| distance(*a, *b) < SAME_POINT_M);
                assert!(
                    safe_corridor(&grid, origin, &points, streets.half_width_m),
                    "{points:?}"
                );
            }
        }
    }

    #[test]
    fn nobody_waits_at_a_thing_beside_the_ways_or_passes_it_on_the_way_in() {
        let (grid, origin) = square_map(|_| false);
        let places_beside = |in_the_way: Vec<Circle>| {
            let lanes =
                proven_lanes(&grid, origin, &ways_of(&square_runs(), HALF_WIDTH_M)).unwrap();
            let streets = Streets {
                in_the_way,
                ..lanes
            };
            with_places(&grid, origin, streets, &room(), &Benches::none()).unwrap()
        };
        let free = places_beside(Vec::new());
        let taken = waits_of(&free)[waits_of(&free).len() / 2];
        let thing = Circle {
            at: taken.at,
            radius_m: 2.0,
        };
        let streets = places_beside(vec![thing]);
        assert!(streets.stops.len() > 2);
        for stop in &streets.stops {
            let berth = stop.berth.unwrap();
            let reaches_m = room().reach_of_m(berth.size) + thing.radius_m;
            assert!(distance(berth.at, thing.at) >= reaches_m + room().between_parties_m);
            assert!(off_path_m(&way_in(stop), thing.at) >= reaches_m - 1e-3);
        }
    }

    #[test]
    fn a_run_without_ground_fails_the_whole_network_and_is_named() {
        // Under the run up the stair, clear of every other run.
        let stair = city_ways(|cell| cell == [6, 229]);
        assert_eq!(stair.err(), Some(WaysError::Run([[3, 50], [3, 295]])));
        // Under the western run across the square.
        let square = city_ways(|cell| cell == [-36, 80]);
        assert_eq!(square.err(), Some(WaysError::Run([[-32, 50], [-32, 111]])));
    }

    #[test]
    fn no_party_stands_where_the_ground_under_it_is_not_level() {
        // The place past the south end of the run up the stair.
        let past = [3.0, 295.0 + room().row_m];
        let under_it = [4, past[1] as i32];
        let is_a_stop = |streets: &Streets| {
            let mut berths = streets.stops.iter().filter_map(|stop| stop.berth);
            berths.any(|berth| distance(berth.at, past) < 0.01)
        };
        let level_m = room().level_m;
        for (step_m, stands) in [(level_m, true), (level_m + 0.01, false)] {
            // One cell under that place, outside every run, and half its height round it, so
            // that the map itself still carries the way there.
            let (grid, origin) = square_map_of(|cell| {
                let off = [0, 1].map(|axis| cell[axis].abs_diff(under_it[axis]));
                Some(match off[0].max(off[1]) {
                    0 => step_m,
                    1 => step_m * 0.5,
                    _ => 0.0,
                })
            });
            let streets = proven_ways(&grid, origin, &square_runs(), &room()).unwrap();
            assert_eq!(is_a_stop(&streets), stands, "a step of {step_m} m");
        }
    }

    #[test]
    fn an_end_without_room_to_wait_fails_the_whole_network() {
        // Past the head of the stair and on both sides of it: the run is carried, no party
        // waiting there is.
        let ways = city_ways(|[x, z]| [x, z] == [3, 297] || (z > 270 && (x == -6 || x == 12)));
        assert_eq!(ways.err(), Some(WaysError::NoRoomToWait([3.0, 295.0])));
    }

    #[test]
    fn a_city_without_its_stair_or_a_walk_map_has_no_ways() {
        let mut table = builtin_table();
        let square = &areas::shipped()[..1];
        let refused = |table: &TableLayout| proven_areas(table, &room(), square).err();
        assert_eq!(refused(&table), Some(WaysError::NoWalkMap));
        table.street_grid = Some(grid(|_| Some(0.0)));
        assert_eq!(refused(&table), Some(WaysError::AnotherStair));
    }

    #[test]
    fn a_map_without_the_steps_of_the_great_stair_is_refused() {
        // Every run has ground, and all of it is level.
        let mut table = builtin_table();
        table.stair_segments = vec![MAIN_STAIR];
        table.stair_width_m = MAIN_STAIR_WIDTH_M;
        table.street_grid = Some(square_map(|_| false).0);
        let refused = proven_areas(&table, &room(), &areas::shipped()[..1]).err();
        assert!(
            matches!(refused, Some(WaysError::StairSteps([_, south_m])) if south_m >= 142.0),
            "{refused:?}"
        );
    }

    #[test]
    fn no_network_without_two_distinct_destinations() {
        let flat = grid(|_| Some(0.0));
        let ring = [[-3, -3], [3, -3], [3, 3], [-3, 3]];
        let runs = [0, 1, 2, 3].map(|i| [ring[i], ring[(i + 1) % 4]]);
        assert!(network(&flat, ORIGIN, &runs, 1.0, 2.0).is_none());
        assert!(network(&flat, ORIGIN, &[], 1.0, 2.0).is_none());
    }

    #[test]
    fn gaps_anywhere_in_the_swept_width_reject_the_run() {
        let path = EAST.map(map_point);
        for gap in [[-4, -2], [-2, 1], [1, 0], [3, -1], [4, 2]] {
            let streets = grid(|p| (p != gap).then_some(0.0));
            assert!(!safe_corridor(&streets, ORIGIN, &path, 2.0), "{gap:?}");
            assert_eq!(split_crossings(&streets, ORIGIN, &[EAST], 2.0), None);
        }
        let streets = grid(|p| (p != [-1, -2]).then_some(0.0));
        assert!(safe_corridor(&streets, ORIGIN, &path, 1.0));
        assert!(!safe_corridor(&streets, ORIGIN, &path, 1.1));
        assert!(!safe_corridor(
            &streets,
            ORIGIN,
            &[[0.0, 0.0], [6.0, 0.0]],
            1.0
        ));
    }

    #[test]
    fn fractional_edges_follow_street_grid_rounding_on_both_axes() {
        let centre = 0.999_999_76_f32;
        let half = 3.0;
        for (run, gap, before) in [(EAST, [0, 4], [0, -1]), (SOUTH, [4, 0], [-1, 0])] {
            let point = |along, across| {
                if run == EAST {
                    [along, across]
                } else {
                    [across, along]
                }
            };
            let path = |at| [point(-4.0, at), point(4.0, at)];
            let streets = grid(|p| (p != gap).then_some(0.0));
            // The outer file is just short of 4 m, but 9 m from the grid origin in f32.
            let edge = centre + half;
            assert!(edge < 4.0);
            assert_eq!(streets.street_height_m(point(0.0, edge)), None);
            assert!(!safe_corridor(&streets, ORIGIN, &path(centre), half));
            assert_eq!(split_crossings(&streets, ORIGIN, &[run], edge), None);

            // Moving inwards keeps the outer file in the preceding cell.
            let inside = 0.999_999;
            assert_eq!(
                streets.street_height_m(point(0.0, inside + half)),
                Some(0.0)
            );
            assert!(safe_corridor(&streets, ORIGIN, &path(inside), half));
            assert!(split_crossings(&streets, ORIGIN, &[run], inside + half).is_some());
            for (height, safe) in [(0.36, true), (0.37, false)] {
                let raised = grid(|p| Some(if p == gap { height } else { 0.0 }));
                assert_eq!(safe_corridor(&raised, ORIGIN, &path(centre), half), safe);
            }

            // The lower limit can also round up, leaving the preceding cell untouched.
            let streets = grid(|p| (p != before).then_some(0.0));
            assert_eq!(streets.street_height_m(point(0.0, centre - 1.0)), Some(0.0));
            assert!(safe_corridor(&streets, ORIGIN, &path(centre), 1.0));
            assert!(!safe_corridor(&streets, ORIGIN, &path(inside), 1.0));
        }
    }

    #[test]
    fn interpolated_ends_reach_the_preceding_cell_on_both_axes() {
        for (gap, adjacent_gap, right) in [([-5, -1], [-5, -4], 1.0), ([-1, -5], [-4, -5], -1.0)] {
            let point = |along, across| {
                if right > 0.0 {
                    [along, across]
                } else {
                    [across, along]
                }
            };
            let path = [point(4.1, 0.0), point(-4.0, 0.0)];
            let route = Route::through(path.to_vec());
            let streets = grid(|p| (p != gap).then_some(0.0));
            let at = route.at(route.length_m(), right).0;
            assert_eq!(at, point((-4.0_f32).next_down(), -1.0));
            assert_eq!(streets.street_height_m(at), None);
            assert!(!safe_corridor(&streets, ORIGIN, &path, 3.0));

            let exact = [point(4.0, 0.0), path[1]];
            assert!(safe_corridor(&streets, ORIGIN, &exact, 3.0));
            let inside = [path[0], point((-4.0_f32).next_up(), 0.0)];
            assert!(safe_corridor(&streets, ORIGIN, &inside, 3.0));
            let adjacent = grid(|p| (p != adjacent_gap).then_some(0.0));
            assert!(safe_corridor(&adjacent, ORIGIN, &path, 3.0));
            for (height, safe) in [(0.36, true), (0.37, false)] {
                let raised = grid(|p| Some(if p == gap { height } else { 0.0 }));
                assert_eq!(safe_corridor(&raised, ORIGIN, &path, 3.0), safe);
            }
        }
    }

    #[test]
    fn incoming_legs_keep_their_interpolated_bound_at_a_join() {
        let streets = grid(|p| (p != [-5, 0]).then_some(0.0));
        for across in [0.0, 1.0] {
            let path = [[4.1, across], [-4.0, 0.0], [-4.0, 4.0]];
            assert!(!safe_corridor(&streets, ORIGIN, &path[..2], 0.0));
            // The outgoing leg starts exactly at the join. Keep the incoming
            // bound even when the join itself selects the outgoing leg.
            let route = Route::through(path.to_vec());
            assert_eq!(route.at(route.reached_m[1], 0.0).0, path[1]);
            assert!(!safe_corridor(&streets, ORIGIN, &path, 0.0));
            assert!(safe_corridor(&grid(|_| Some(0.0)), ORIGIN, &path, 0.0));
        }
    }

    #[test]
    fn a_mitred_interior_file_can_round_past_both_outer_files() {
        let path = [[4.0, -4.0], [4.0, 0.0], [-4.0, 0.0]];
        let route = Route::through(path.to_vec());
        let arrival = |right| route.at(route.length_m(), right).0;
        let streets = grid(|p| (p != [-5, 0]).then_some(0.0));
        for right in [-1.0, 0.0, 1.0] {
            assert_eq!(arrival(right)[0], -4.0);
        }
        // The turn offsets the start of the final leg to x = 4.1.
        assert_eq!(streets.street_height_m(arrival(-0.1)), None);
        assert!(!safe_corridor(&streets, ORIGIN, &path, 1.0));
        assert!(safe_corridor(&streets, ORIGIN, &path, 0.0));
        assert!(safe_corridor(&grid(|_| Some(0.0)), ORIGIN, &path, 1.0));
    }

    #[test]
    fn steps_allow_36_cm_but_reject_37_cm_along_and_across_the_lane() {
        for axis in 0..2 {
            for (height, safe) in [(8.36, true), (8.37, false)] {
                let streets = grid(|p| Some(if p[axis] < 1 { 8.0 } else { height }));
                for run in [EAST, [EAST[1], EAST[0]]] {
                    assert_eq!(
                        safe_corridor(&streets, ORIGIN, &run.map(map_point), 1.0),
                        safe
                    );
                }
                assert_eq!(
                    split_crossings(&streets, ORIGIN, &[EAST], 1.0).is_some(),
                    safe
                );
            }
        }
    }

    #[test]
    fn a_spur_must_clear_the_wall_between_street_and_hall() {
        let streets = grid(|[x, z]| (x != 0 || z.abs() > 1).then_some(0.0));
        let [street, hall] = EAST.map(map_point);
        assert!(!safe_corridor(&streets, ORIGIN, &[street, hall], 1.0));
        let around = [[-3.0, 0.0], [-3.0, 3.0], [3.0, 3.0], [3.0, 0.0]];
        assert!(safe_corridor(&streets, ORIGIN, &around, 1.0));
        assert!(!safe_corridor(&streets, ORIGIN, &around, 2.0));
        let diagonal = [[-4.0, -4.0], [4.0, 4.0]];
        assert!(!safe_corridor(&streets, ORIGIN, &diagonal, 1.0));
        assert!(safe_corridor(&grid(|_| Some(0.0)), ORIGIN, &diagonal, 1.0));
    }

    #[test]
    fn turns_require_the_outer_corner_and_room_for_the_inner_file() {
        let west = [EAST[0], [0, 0]];
        let south = [[0, 0], SOUTH[1]];
        let turn = [west[0], [0, 0], south[1]].map(map_point);
        for corner in [None, Some(0.37)] {
            let streets = grid(|p| if p == [1, -1] { corner } else { Some(0.0) });
            for run in [west, south] {
                assert!(safe_corridor(&streets, ORIGIN, &run.map(map_point), 1.0));
            }
            assert!(!safe_corridor(&streets, ORIGIN, &turn, 1.0));
            assert_eq!(split_crossings(&streets, ORIGIN, &[west, south], 1.0), None);
        }
        let streets = grid(|_| Some(0.0));
        assert!(safe_corridor(&streets, ORIGIN, &turn, 1.0));
        assert!(!safe_corridor(
            &streets,
            ORIGIN,
            &[turn[0], turn[1], turn[0]],
            1.0
        ));
        let backtrack = [[0.0, 0.0], [3.0, 3.0], [0.0, 0.0]];
        assert!(!safe_corridor(&streets, ORIGIN, &backtrack, 1.0));
        let short = [[-1, 0], [0, 0]];
        assert_eq!(
            split_crossings(&streets, ORIGIN, &[short, south], 1.0),
            None
        );
    }

    #[test]
    fn bridge_bank_turns_reject_folded_files_even_on_flat_ground() {
        // RC-13 eastbound points 4..8. Centre the grid on point 6 and
        // double both short legs for the wider landing, preserving the turns.
        let bank = [
            [238.75, 190.875],
            [238.75, 178.375],
            [239.0, 176.0],
            [242.0, 176.0],
            [245.0, 178.0],
        ];
        let streets = square_grid(32, |_| Some(0.0));
        let cases: &[(f32, f32, &[usize])] = &[
            (1.0, 2.0, &[]),
            (1.0, 2.5, &[6]),
            (1.0, 3.0, &[5, 6]),
            (2.0, 3.0, &[]),
        ];
        for &(scale, half, folded_legs) in cases {
            let mut path = bank.map(|[x, z]| [(x - 239.0) * scale, (z - 176.0) * scale]);
            for eastbound in [true, false] {
                if !eastbound {
                    path.reverse();
                }
                let route = Route::through(path.to_vec());
                for right in [half, -half] {
                    // The same physical file is on the left going west.
                    let inside = (right > 0.0) == eastbound;
                    for (i, leg) in route.reached_m.windows(2).enumerate() {
                        let audit_leg = if eastbound { 4 + i } else { 7 - i };
                        let (a, heading) = route.at(leg[0], right);
                        let (b, _) = route.at(leg[1], right);
                        let progress = (b[0] - a[0]) * heading[0] + (b[1] - a[1]) * heading[1];
                        let folds = inside && folded_legs.contains(&audit_leg);
                        assert!(
                            if folds {
                                progress < 0.0
                            } else {
                                progress > 0.0
                            },
                            "scale {scale}, eastbound {eastbound}, right {right}, leg {audit_leg}, progress {progress}"
                        );
                    }
                }
                assert_eq!(
                    safe_corridor(&streets, [-32; 2], &path, half),
                    folded_legs.is_empty(),
                    "scale {scale}, eastbound {eastbound}, half width {half}"
                );
            }
        }
    }

    #[test]
    fn a_closed_loop_checks_the_mitre_at_its_first_point() {
        let path = [
            [-2.0, -2.0],
            [2.0, -2.0],
            [2.0, 2.0],
            [-2.0, 2.0],
            [-2.0, -2.0],
        ];
        let streets = grid(|p| (p != [-3, -3]).then_some(0.0));
        assert!(safe_corridor(&streets, ORIGIN, &path, 0.0));
        assert!(!safe_corridor(&streets, ORIGIN, &path, 1.0));
        assert!(safe_corridor(&grid(|_| Some(0.0)), ORIGIN, &path, 1.0));
    }

    #[test]
    fn crossings_and_tees_split_once_in_canonical_order() {
        let streets = grid(|_| Some(0.0));
        let tee = [[-3, -4], [-3, 0]];
        let main = [[-5, 0], [4, 0]];
        let expected = vec![
            [[-5, 0], [-3, 0]],
            [[-3, 0], [0, 0]],
            [[0, 0], [4, 0]],
            tee,
            [[0, -4], [0, 0]],
            [[0, 0], [0, 4]],
        ];
        let reversed = [main[1], main[0]];
        for runs in [[main, tee, SOUTH], [SOUTH, reversed, tee]] {
            assert_eq!(
                split_crossings(&streets, ORIGIN, &runs, 1.0).unwrap(),
                expected
            );
        }
        let cliff = grid(|[x, z]| Some(if x == 0 && z == 0 { 0.37 } else { 0.0 }));
        assert_eq!(split_crossings(&cliff, ORIGIN, &[EAST, SOUTH], 1.0), None);
    }

    #[test]
    fn boundary_tee_distinguishes_exact_and_rounded_spans_on_both_axes() {
        let step = 3.0_f32.next_up() - 3.0;
        for transpose in [false, true] {
            let point = |x, z| if transpose { [z, x] } else { [x, z] };
            let end = point(-5, 0);
            let join = point(2, 0);
            let cross = [point(2, -4), point(2, 4)];
            let runs = [cross, [end, join]];
            let full = grid(|_| Some(0.0));
            let gap = grid(|p| (p != point(-5, -1)).then_some(0.0));
            let adjacent = grid(|p| (p != point(-5, -2)).then_some(0.0));
            for start in cross {
                let path = [start, join, end].map(map_point);
                let route = Route::through(path.to_vec());
                let arrival = |offset: f32| {
                    let right = if transpose { -offset } else { offset };
                    route.at(route.length_m(), right).0
                };
                for offset in [-1.0, -0.5, 0.0, 0.5, 1.0] {
                    assert_eq!(full.street_height_m(arrival(offset)), Some(0.0));
                }
                assert_eq!(gap.street_height_m(arrival(1.0)), None);
                for (streets, safe) in [(&full, true), (&gap, false), (&adjacent, true)] {
                    assert_eq!(safe_corridor(streets, ORIGIN, &path, 1.0), safe);
                    assert_eq!(split_crossings(streets, ORIGIN, &runs, 1.0).is_some(), safe);
                }

                // All three subtractions round to eight. Only the last needs
                // the conservative upper spacing, even on a complete grid.
                for (half, safe) in [(1.0 - step, true), (1.0, true), (1.0 + step, false)] {
                    assert_eq!((2.0 + half) - (-5.0), 8.0);
                    assert_eq!(safe_corridor(&full, ORIGIN, &path, half), safe);
                    assert_eq!(split_crossings(&full, ORIGIN, &runs, half).is_some(), safe);
                }
                // A slightly wider turn really does overshoot the grid.
                let half = 1.0 + 6.0 * step;
                let outside = if start == cross[1] { half } else { -half };
                assert_eq!(full.street_height_m(arrival(outside)), None);
                assert!(!safe_corridor(&full, ORIGIN, &path, half));
                assert_eq!(split_crossings(&full, ORIGIN, &runs, half), None);
            }
        }
    }

    #[test]
    fn tee_turns_check_interpolated_files_in_both_directions_and_axes() {
        for transpose in [false, true] {
            let point = |x, z| if transpose { [z, x] } else { [x, z] };
            let end = point(-4, 0);
            let join = point(2, 0);
            let cross = [point(2, -4), point(2, 4)];
            let runs = [cross, [end, join]];
            let reversed = [[join, end], [cross[1], cross[0]]];
            for (start, offset, row) in [(cross[1], 2.1, -3), (cross[0], -2.1, 2)] {
                let gap = point(-5, row);
                let streets = grid(|p| (p != gap).then_some(0.0));
                let path = [start, join, end].map(map_point);
                let route = Route::through(path.to_vec());
                let right = if transpose { -offset } else { offset };
                let at = route.at(route.length_m(), right).0;
                assert_eq!(streets.street_height_m(at), None);
                assert!(!safe_corridor(&streets, ORIGIN, &path, 3.0));

                // Starting at the branch end is safe. The graph also permits
                // arriving there, with the last leg starting at 4.1 m.
                let back = [end, join, start].map(map_point);
                assert!(safe_corridor(&streets, ORIGIN, &back, 3.0));
                for input in [runs, reversed] {
                    assert_eq!(split_crossings(&streets, ORIGIN, &input, 3.0), None);
                    assert!(split_crossings(&streets, ORIGIN, &input, 1.5).is_some());
                }
                for (height, safe) in [(0.36, true), (0.37, false)] {
                    let raised = grid(|p| Some(if p == gap { height } else { 0.0 }));
                    assert_eq!(split_crossings(&raised, ORIGIN, &runs, 3.0).is_some(), safe);
                }
            }
            let adjacent = grid(|p| (p != point(-5, -4)).then_some(0.0));
            let edges = split_crossings(&adjacent, ORIGIN, &runs, 3.0).unwrap();
            assert_eq!(edges.len(), 3);
            assert_eq!(
                split_crossings(&adjacent, ORIGIN, &reversed, 3.0),
                Some(edges)
            );
        }
    }

    #[test]
    fn consecutive_turns_bound_both_mitres_on_the_shared_leg() {
        let path = [[4, 4], [4, 0], [-3, 0], [-3, 4]];
        let runs = [[path[0], path[1]], [path[1], path[2]], [path[2], path[3]]];
        let points = path.map(map_point);
        let streets = grid(|p| (p != [-5, 0]).then_some(0.0));
        // Only the two mitres together bound a 9 m displacement ending at -4 m.
        for i in 0..2 {
            assert!(safe_corridor(&streets, ORIGIN, &points[i..i + 3], 1.0));
            assert!(split_crossings(&streets, ORIGIN, &runs[i..i + 2], 1.0).is_some());
        }
        assert!(!safe_corridor(&streets, ORIGIN, &points, 1.0));
        assert_eq!(split_crossings(&streets, ORIGIN, &runs, 1.0), None);
        let adjacent = grid(|p| (p != [-5, -2]).then_some(0.0));
        assert!(safe_corridor(&adjacent, ORIGIN, &points, 1.0));
        assert!(split_crossings(&adjacent, ORIGIN, &runs, 1.0).is_some());
    }

    #[test]
    fn straight_joins_keep_their_open_ends_on_both_axes() {
        for (run, gap) in [(EAST, [-5, -3]), (SOUTH, [-3, -5])] {
            let streets = grid(|p| (p != gap).then_some(0.0));
            let edges = [[run[0], [0, 0]], [[0, 0], run[1]]];
            for [start, end] in [run, [run[1], run[0]]] {
                let path = [start, [0, 0], end].map(map_point);
                assert!(safe_corridor(&streets, ORIGIN, &path, 3.0));
                let runs = [[[0, 0], end], [start, [0, 0]]];
                assert_eq!(
                    split_crossings(&streets, ORIGIN, &runs, 3.0),
                    Some(edges.to_vec())
                );
            }
        }
    }

    #[test]
    fn legacy_lanes_keep_their_order_endpoints_and_detours() {
        let streets = Streets::of(&builtin_table());
        let expected: &[&[Point]] = &[
            &[[-480.0, -280.0], [0.0, -280.0]],
            &[[0.0, -280.0], [476.5, -280.0]],
            &[
                [476.5, -280.0],
                [476.5, -216.5],
                [480.0, -216.5],
                [480.0, 20.0],
            ],
            &[[480.0, 20.0], [480.0, 320.0]],
            &[[480.0, 320.0], [150.0, 320.0]],
            &[
                [150.0, 320.0],
                [73.5, 320.0],
                [73.5, 316.5],
                [6.5, 316.5],
                [6.5, 320.0],
                [0.0, 320.0],
            ],
            &[
                [0.0, 320.0],
                [-166.5, 320.0],
                [-166.5, 306.5],
                [-233.5, 306.5],
                [-233.5, 320.0],
                [-480.0, 320.0],
            ],
            &[[-480.0, 320.0], [-480.0, 20.0]],
            &[[-480.0, 20.0], [-480.0, -280.0]],
            &[[0.0, -280.0], [0.0, -103.5]],
            &[[0.0, 320.0], [0.0, 270.0]],
            &[[0.0, 270.0], [0.0, 100.0]],
            &[[0.0, 100.0], [0.0, -16.5]],
            &[[-480.0, 20.0], [-240.0, 20.0]],
            &[[480.0, 20.0], [420.0, 20.0]],
            &[[0.0, 270.0], [-6.5, 270.0]],
            &[[150.0, 320.0], [150.0, 308.5]],
            &[[0.0, 100.0], [8.0, 100.0]],
        ];
        assert_eq!(streets.half_width_m, 3.0);
        assert_eq!(streets.lanes.len(), expected.len());
        for (lane, &path) in streets.lanes.iter().zip(expected) {
            assert_eq!(lane.path, path);
            assert_eq!(
                lane.ends.map(|n| streets.nodes[n]),
                [path[0], path[path.len() - 1]]
            );
        }
    }

    /// The runs across the stair that the pinned step 6b map was measured with, at its half width.
    fn step_6b_ways(city: &TableLayout) -> Streets {
        let runs = [
            MAIN_STAIR,
            [[-14, 156], [20, 156]],
            [[-15, 210], [20, 210]],
            [[-31, 275], [45, 275]],
        ];
        let grid = city.street_grid.as_ref().unwrap();
        network(grid, CITY_NORTH_WEST, &runs, 3.0, 2.0).unwrap()
    }

    const STAIR: [Point; 5] = [
        [3.0, 146.0],
        [3.0, 156.0],
        [3.0, 210.0],
        [3.0, 275.0],
        [3.0, 340.0],
    ];

    // StreetLife builds Streets::of internally. Reproduce the three junctions
    // with unreachable-by-draw spurs in memory. Keep the census, formations,
    // pace, pauses and dwell rules intact. The census still needs plaza spots.
    fn stage_stair(table: &mut TableLayout, turn: bool) {
        table.walkers.life.trips.hall_pm = 0;
        table.walkers.life.trips.plaza_pm = 0;
        table.town_anchors.plaza.centre_m = [100, 275];
        table.places.retain(|p| {
            matches!(p.place, Place::BenchHall(_)) || (turn && p.place == Place::WeighHouse)
        });
        for place in &mut table.places {
            match place.place {
                Place::BenchHall(i) => {
                    place.centre_m = [-50, if i.0 == 0 { 156 } else { 210 }];
                    place.size_m = [10; 3];
                }
                // A synthetic obstacle forces four bends between junctions.
                Place::WeighHouse => {
                    place.centre_m = [5, 242];
                    place.size_m = [33, 17, 10];
                }
                _ => unreachable!(),
            }
        }
    }

    fn stair_path(streets: &Streets, reverse: bool) -> Vec<Point> {
        let mut ends = streets
            .stops
            .iter()
            .filter(|s| s.kind == StopKind::StreetEnd);
        let mut from = ends.next().unwrap().node;
        let mut to = ends.next().unwrap().node;
        assert!(ends.next().is_none());
        let mut expected = STAIR;
        if reverse {
            std::mem::swap(&mut from, &mut to);
            expected.reverse();
        }
        let ways = streets.ways_from(from, |i| streets.lanes[i].length_m());
        let mut path = vec![streets.nodes[from]];
        let mut nodes = path.clone();
        for (leg, node) in streets.paths_to(&ways, to) {
            assert_eq!(leg.first(), path.last());
            assert!(node == to || streets.is_junction(node));
            nodes.push(streets.nodes[node]);
            path.extend(leg.into_iter().skip(1));
        }
        assert_eq!(nodes, expected);
        path
    }

    fn supported_sample(grid: &StreetGrid, at: Point) -> bool {
        at.into_iter().all(f32::is_finite) && grid.street_height_m(at).is_some()
    }

    fn check_traversal(route: &Route, samples: &[Moment], companions: bool) {
        use super::super::off_path_m;

        let start = samples[0].at;
        let end = samples.last().unwrap().at;
        assert!(distance(start, route.points[0]) <= 2.001);
        assert!(distance(end, *route.points.last().unwrap()) <= 2.001);

        // Recover this seat's actual lateral offset on an unobstructed leg.
        // Follow that same file through each mitre and both seat approaches.
        let crossing = samples
            .iter()
            .find(|m| (m.at[1] - 180.0).abs() < 0.5)
            .unwrap();
        let right = (3.0 - crossing.at[0]) * route.headings[0][1];
        assert!(right > 0.0 && right <= 3.0);
        let mut track = vec![start];
        for &along in &route.reached_m {
            let at = route.at(along, right).0;
            assert!(
                samples.iter().any(|m| distance(m.at, at) < 0.5),
                "missed {at:?}"
            );
            track.push(at);
        }
        track.push(end);
        let mut paused = false;
        for pair in samples.windows(2) {
            let [a, b] = [pair[0], pair[1]];
            assert!(
                off_path_m(&track, a.at) < SAME_POINT_M,
                "{a:?} off {track:?}"
            );
            assert!(distance(a.at, b.at) < 0.5);
            if a.state.activity == Activity::Wait
                && b.state.activity == Activity::Wait
                && a.state.started_s == b.state.started_s
            {
                assert!(distance(a.at, b.at) < SAME_POINT_M);
                assert_eq!(a.state.speed_mps, 0.0);
                if (165.0..320.0).contains(&a.at[1]) {
                    paused = true;
                }
            }
        }
        if companions {
            assert!(paused, "no junction pause on {track:?}");
        }
    }

    fn check_parties(table: &TableLayout, grid: &StreetGrid, paths: [Vec<Point>; 2]) {
        let routes = paths.map(Route::through);
        let residents = planner_residents();
        let mut life = StreetLife::of(table, &residents);
        let walkers: Vec<_> = life.walkers().cloned().collect();
        assert_eq!(
            walkers.iter().filter(|w| w.role != Role::Dog).count(),
            usize::from(residents.people)
        );
        assert!(walkers.iter().any(|w| w.role == Role::Dog));
        let mut traces = vec![Vec::<Moment>::new(); walkers.len()];
        let mut done = vec![[false; 2]; walkers.len()];
        // Each party starts partway through a trip. Trace from the first
        // observed dwell to the next two arrivals at 20 samples per second,
        // at most 2000 s: at a real pace the stair alone takes over 2 minutes.
        for tick in 0..40_000 {
            let clock = tick as f32 / 20.0;
            life.advance(clock);
            for (i, walker) in walkers.iter().enumerate() {
                if done[i] == [true; 2] {
                    continue;
                }
                let m = life.moment(walker.id, clock);
                assert!(supported_sample(grid, m.at), "{walker:?} at {clock}: {m:?}");
                let trace = &mut traces[i];
                match m.state.activity {
                    Activity::Stand | Activity::Greet => {
                        if trace.len() == 1 {
                            assert_eq!(trace[0].at, m.at);
                        } else if trace.len() > 1 {
                            let direction = usize::from(trace[0].at[1] > 240.0);
                            assert!(!done[i][direction]);
                            trace.push(m);
                            check_traversal(
                                &routes[direction],
                                trace,
                                walker.group.is_some() || walker.role == Role::Dog,
                            );
                            done[i][direction] = true;
                        }
                        trace.clear();
                        trace.push(m);
                    }
                    Activity::Walk | Activity::Wait => {
                        if !trace.is_empty() {
                            trace.push(m);
                        }
                    }
                    other => panic!("unexpected stair activity {other:?}"),
                }
            }
            if done.iter().all(|both| *both == [true; 2]) {
                return;
            }
        }
        panic!("incomplete stair round trips: {done:?}");
    }

    #[test]
    #[ignore = "requires --skip city-dir=<private step 6b folder>"]
    fn private_city_parties_cross_the_straight_stair_both_ways() {
        let mut city = pinned_city();
        let candidate = step_6b_ways(&city);
        assert_eq!(candidate.stops.len(), 2);
        stage_stair(&mut city, false);
        let staged = Streets::of(&city);
        assert_eq!(staged.half_width_m, candidate.half_width_m);
        let grid = city.street_grid.as_ref().unwrap();
        let paths = [false, true].map(|reverse| {
            let path = stair_path(&candidate, reverse);
            assert_eq!(path.len(), STAIR.len());
            assert_eq!(stair_path(&staged, reverse), path);
            assert!(safe_corridor(
                grid,
                [-492, -380],
                &path,
                candidate.half_width_m
            ));
            path
        });
        check_parties(&city, grid, paths);
    }

    #[test]
    #[ignore = "requires --skip city-dir=<private step 6b folder>"]
    fn private_city_planner_pauses_on_the_straight_stair_both_ways() {
        let city = pinned_city();
        let streets = step_6b_ways(&city);
        let grid = city.street_grid.as_ref().unwrap();
        // The first southbound junction is only 10 m from the start.
        let pauses: [&[f32]; 2] = [&[61.0, 126.0], &[62.0, 127.0, 181.0]];
        check_party_schedule(&city, streets, &STAIR, pauses, |at| {
            supported_sample(grid, at)
        });
    }

    #[test]
    fn synthetic_planner_pauses_and_turns_at_the_elbow_both_ways() {
        // The third arm makes the bend a junction. Its lane is supported,
        // but the missing cell beyond its tip rules out a third seat ring.
        let grid = square_grid(65, |p| (p != [22, 0]).then_some(0.0));
        let runs = [[[-60, 0], [20, 0]], [[0, 0], [0, 60]]];
        let streets = network(&grid, [-65; 2], &runs, 3.0, 2.0).unwrap();
        let elbow = [[-60.0, 0.0], [0.0, 0.0], [0.0, 60.0]];
        let pauses: [&[f32]; 2] = [&[57.0], &[57.0]];
        check_party_schedule(&builtin_table(), streets, &elbow, pauses, |at| {
            supported_sample(&grid, at)
        });
    }

    fn check_two_junction_elbow(with_spur: bool) {
        // Keep both expected junctions fixed even when the planner loses
        // the first spur. The elbow still requires a pause in either case.
        let grid = square_grid(105, |p| (![[22, 0], [-30, 22]].contains(&p)).then_some(0.0));
        let mut runs = vec![[[-100, 0], [20, 0]], [[0, 0], [0, 60]]];
        if with_spur {
            runs.push([[-30, 0], [-30, 20]]);
        }
        let streets = network(&grid, [-105; 2], &runs, 3.0, 2.0).unwrap();
        let path = [[-100.0, 0.0], [-30.0, 0.0], [0.0, 0.0], [0.0, 60.0]];
        // Crossings are 70 and 100 m out, 60 and 90 m back. Stopping 3 m
        // short still leaves the whole file 10 m to walk after departure.
        let pauses: [&[f32]; 2] = [&[67.0, 97.0], &[57.0, 87.0]];
        check_party_schedule(&builtin_table(), streets, &path, pauses, |at| {
            supported_sample(&grid, at)
        });
    }

    #[test]
    fn synthetic_planner_pauses_at_the_spur_and_elbow_both_ways() {
        check_two_junction_elbow(true);
    }

    #[test]
    #[should_panic(expected = "junction pauses from 0: expected [67.0, 97.0], got [97.0]")]
    fn missing_spur_pause_is_detected_even_when_the_elbow_pause_remains() {
        check_two_junction_elbow(false);
    }

    #[test]
    fn synthetic_parties_keep_their_files_around_turns_both_ways() {
        let mut table = builtin_table();
        table.stair_segments = vec![[[3, 146], [3, 340]]];
        table.stair_width_m = 6;
        stage_stair(&mut table, true);
        let streets = Streets::of(&table);
        let grid = square_grid(350, |_| Some(0.0));
        let paths = [false, true].map(|reverse| {
            let path = stair_path(&streets, reverse);
            assert_eq!(path.len(), STAIR.len() + 4);
            assert!(safe_corridor(&grid, [-350; 2], &path, streets.half_width_m));
            path
        });
        check_parties(&table, &grid, paths);
    }

    #[test]
    fn reject_unsupported_files_and_invalid_party_routes_before_sampling() {
        let grid = grid(|p| (p != [-2, 0]).then_some(0.0));
        let straight = SOUTH.map(map_point);
        assert!(safe_corridor(&grid, ORIGIN, &straight, 0.0));
        let route = Route::through(straight.to_vec());
        let off_middle = route.at(4.0, 1.5).0;
        assert!(!supported_sample(&grid, off_middle));
        assert!(!safe_corridor(&grid, ORIGIN, &straight, 1.5));
        for bad in [[f32::NAN, 0.0], [0.0, f32::INFINITY], [6.0, 0.0]] {
            assert!(!supported_sample(&grid, bad));
            assert!(!safe_corridor(&grid, ORIGIN, &[straight[0], bad], 0.0));
        }
        let [a, b] = straight;
        for path in [vec![], vec![a], vec![a, a], vec![a, b, a]] {
            assert!(!safe_corridor(&grid, ORIGIN, &path, 0.0));
        }
    }

    fn pinned_city() -> TableLayout {
        let dir = env::args()
            .find_map(|arg| arg.strip_prefix("city-dir=").map(PathBuf::from))
            .expect("pass --skip city-dir=<private step 6b folder>");
        let text = fs::read_to_string(dir.join("table_city.ron")).unwrap();
        let bytes = fs::read(dir.join("heights.bin")).unwrap();
        assert_eq!(
            format!("{:x}", Sha256::digest(text.as_bytes())),
            "f79384e7030f21ad33c2bd173670884a6243131e67075db5c406d3a9c7fe1af9"
        );
        assert_eq!(
            format!("{:x}", Sha256::digest(&bytes)),
            "7a070d3cde643b952b019ebf6a5fe81ab58dab6a22568ef517577db8ad4aedcc"
        );
        parse_city_table(&text, &bytes).unwrap()
    }

    #[test]
    #[ignore = "requires --skip city-dir=<private step 6b folder>"]
    fn private_city_rejects_missing_bridge_and_both_bank_approaches() {
        let city = pinned_city();
        let grid = city.street_grid.as_ref().unwrap();
        let origin = [-492, -380];

        // Installed placement.json (SHA-256 51e4bd78), RC 70 at (x=179, z=199).
        // Its x bounds 153.4927..204.6364 locate the section, not a walkable height.
        // routes.npz (SHA-256 f0480a4d), row 579: NaN and direction 0 at every
        // x=150..=247. The two flanking samples round to 224 and 116 cm.
        let west = [149, 199];
        let east = [248, 199];
        for (bank, cm) in [(west, 224), (east, 116)] {
            let height = grid.street_height_m(map_point(bank)).unwrap();
            assert_eq!((height * 100.0).round() as i32, cm);
            let x = bank[0];
            for path in [[[x, 198], [x, 201]], [[x, 201], [x, 198]]] {
                assert!(safe_corridor(grid, origin, &path.map(map_point), 0.0));
            }
        }

        for (part, first, last) in [
            ("west approach", 150, 153),
            ("RC 70", 154, 204),
            ("east approach", 205, 247),
        ] {
            for x in first..=last {
                assert_eq!(
                    grid.street_height_m(map_point([x, 199])),
                    None,
                    "{part} at x={x}"
                );
            }
        }

        // Check each approach without entering the section. Only the complete
        // crossing has two supported ends, so it also exercises interior checks.
        let half = city.stair_width_m as f32 / 2.0;
        assert!(network(grid, origin, &city.stair_segments, half, 2.0).is_some());
        for [a, b] in [
            [west, [153, 199]],
            [[154, 199], [204, 199]],
            [[205, 199], east],
            [west, east],
        ] {
            for run in [[a, b], [b, a]] {
                for width in [0.0, half] {
                    assert!(
                        !safe_corridor(grid, origin, &run.map(map_point), width),
                        "{run:?} at half width {width}"
                    );
                }
                assert!(
                    split_crossings(grid, origin, &[run], half).is_none(),
                    "{run:?}"
                );
                assert!(
                    network(grid, origin, &[run], half, 2.0).is_none(),
                    "{run:?}"
                );
            }
        }
    }

    #[test]
    #[ignore = "requires --skip city-dir=<private step 6b folder>"]
    fn private_city_stair_passes_but_three_spurs_and_two_hall_loops_fail() {
        let city = pinned_city();
        let grid = city.street_grid.as_ref().unwrap();
        let origin = [-492, -380]; // NORTH_WEST of the pinned step 6b export.
        let candidate = step_6b_ways(&city);
        assert_eq!(candidate.nodes.len(), 11);
        assert_eq!(candidate.lanes.len(), 10);
        assert_eq!(
            candidate.lanes.iter().map(Lane::length_m).sum::<f32>(),
            339.0
        );
        // All six transverse ends lack cells in the seat/file envelope.
        for gap in [
            [-16, 157],
            [22, 156],
            [-17, 211],
            [22, 210],
            [-33, 272],
            [47, 272],
        ] {
            assert_eq!(grid.street_height_m(map_point(gap)), None, "{gap:?}");
        }
        let destinations: Vec<_> = candidate
            .stops
            .iter()
            .map(|s| candidate.nodes[s.node])
            .collect();
        assert_eq!(destinations, city.stair_segments[0].map(map_point));
        assert!(
            candidate
                .stops
                .iter()
                .all(|s| s.kind == StopKind::StreetEnd)
        );
        check_trips(&candidate, grid, origin);

        // Compare with the legacy geometry only to document why it cannot be activated.
        let streets = Streets::of(&city);
        let half = streets.half_width_m;
        let stair = [[3, 146], [3, 340]];
        assert_eq!(city.stair_segments, [stair]);
        assert_eq!(half, 3.0);
        assert!(safe_corridor(grid, origin, &stair.map(map_point), half));
        assert_eq!(
            split_crossings(grid, origin, &[stair], half),
            Some(vec![stair])
        );

        let mut spurs = Vec::new();
        for stop in &streets.stops {
            if stop.kind == StopKind::StreetEnd {
                continue;
            }
            let lane = streets
                .lanes
                .iter()
                .find(|lane| lane.ends[1] == stop.node)
                .unwrap();
            assert!(!safe_corridor(grid, origin, &lane.path, half), "{lane:?}");
            spurs.push(stop.kind);
        }
        assert_eq!(spurs, [StopKind::Hall, StopKind::Hall, StopKind::Plaza]);

        let mut loops = 0;
        for hall in &city.places {
            if matches!(hall.place, Place::BenchHall(_)) {
                let bounds = Block::hall_loop(hall, city.walkers.hall_loop_offset_m as f32);
                let [w, n] = bounds.min;
                let [e, s] = bounds.max;
                let path = [[w, n], [e, n], [e, s], [w, s], [w, n]];
                assert!(!safe_corridor(grid, origin, &path, 0.0), "{path:?}");
                loops += 1;
            }
        }
        assert_eq!(loops, 2);
    }
}
