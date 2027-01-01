//! Where the Table's walkers may walk and how many show (V2 L1524, L1529): the lanes along the
//! stair-streets, the routes over them and the loops round the Bench halls. Points are map metres,
//! east and south.

mod city;

#[cfg(test)]
pub(in crate::home) use city::HALF_WIDTH_M as CITY_HALF_WIDTH_M;

use std::fmt;

use af_home::{
    ledger::Bench,
    time::{DayPhase, HomeTick, TICKS_PER_DAY},
};
use bevy::log::{error, warn};
use serde::Deserialize;

use super::{
    layout::{Place, PlaceBox, TableLayout},
    walkers::life::LifeRules,
};

/// A day has four equal phases (V2 L481).
pub(super) const TICKS_PER_PHASE: HomeTick = TICKS_PER_DAY / 4;

const WHOLE_CROWD_PM: u32 = 1_000;

/// How far a lane's edge keeps from a Place's walls, and a visitor's stop from a hall crew's loop.
pub(super) const CLEARANCE_M: f32 = 0.5;
/// How far inside the plaza its gate stands: far enough that a party turns in and turns again
/// without its inner file doubling back.
const PLAZA_GATE_M: f32 = 8.0;
/// Over how many metres beside a strip the ground rises from the deck to the strip's top.
const KERB_RUN_M: f32 = 0.5;
/// Points closer than this are one point.
pub(in crate::home) const SAME_POINT_M: f32 = 1e-3;

/// A place on the map: metres east and south.
pub type Point = [f32; 2];

/// The room a party has at a berth, in the map's metres.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BerthRoom {
    /// How far from the middle of its berth a party may stand, the bodies included.
    pub reach_m: f32,
    /// The same in a berth for somebody who walks alone.
    pub alone_reach_m: f32,
    /// The least room between the bodies of two parties that stand.
    pub between_parties_m: f32,
    /// How far past a lane's end a berth lies, and how far back from it the second row beside it.
    pub row_m: f32,
    /// The most the ground differs under those who stand.
    pub level_m: f32,
}

impl BerthRoom {
    /// How far from its middle those in a berth of `size` may stand.
    pub fn reach_of_m(&self, size: BerthSize) -> f32 {
        match size {
            BerthSize::Party => self.reach_m,
            BerthSize::Alone => self.alone_reach_m,
        }
    }
}

/// Who a berth has room for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BerthSize {
    /// Any party.
    Party,
    /// Only somebody who walks alone.
    Alone,
}

/// Sample the walker's feet after all offsets. Only the old Table has a continuous deck.
pub(super) fn walker_altitude_m(
    table: &TableLayout,
    at: Point,
    deck_rise_m: impl FnOnce() -> f32,
) -> Option<f32> {
    let rise_m = match &table.street_grid {
        Some(grid) => grid.street_height_m(at)?,
        None => deck_rise_m(),
    };
    Some(table.root_height_m() + rise_m)
}

/// The thousandths of the street walkers that show in each phase.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhaseCounts {
    pub dawn_pm: u16,
    pub work_pm: u16,
    pub commons_pm: u16,
    pub night_pm: u16,
}

impl PhaseCounts {
    fn during(&self, phase: DayPhase) -> u16 {
        match phase {
            DayPhase::Dawn => self.dawn_pm,
            DayPhase::Work => self.work_pm,
            DayPhase::Commons => self.commons_pm,
            DayPhase::Night => self.night_pm,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WalkerRules {
    pub count: u16,
    pub per_hall: u8,
    /// The true walking pace.
    pub speed_cm_s: u32,
    pub visible: PhaseCounts,
    /// How long a phase takes to move from the previous phase's count to its own.
    pub ramp_ticks: u32,
    /// How far outside a hall's walls its crew walks.
    pub hall_loop_offset_m: u32,
    pub life: LifeRules,
}

/// Who may show on the streets, and how one phase's share takes over from the last one's.
#[derive(Clone, Copy, Debug)]
pub struct Crowding<'a> {
    pub count: u16,
    pub shares: &'a PhaseCounts,
    /// How long a phase takes to move from the previous phase's count to its own.
    pub ramp_ticks: u32,
}

impl Crowding<'_> {
    fn shown_during(&self, phase: DayPhase) -> i64 {
        let shown = u32::from(self.count) * u32::from(self.shares.during(phase)) / WHOLE_CROWD_PM;
        i64::from(shown)
    }
}

/// How many street walkers show at `tick_of_day`, which lies in `phase`.
pub fn visible_walkers(crowd: &Crowding, phase: DayPhase, tick_of_day: HomeTick) -> u16 {
    let before = crowd.shown_during(phase_before(phase));
    let after = crowd.shown_during(phase);
    let elapsed = (tick_of_day % TICKS_PER_PHASE).min(crowd.ramp_ticks);
    let shown = before + (after - before) * i64::from(elapsed) / i64::from(crowd.ramp_ticks);
    u16::try_from(shown).expect("a share of the walkers fits their count")
}

/// Ways with people of their own, who never leave them.
#[derive(Debug)]
pub struct Area {
    /// As the log calls it.
    pub name: String,
    /// How many people walk there; none for as many as `residents.ron` says.
    pub people: Option<u16>,
    /// None where the city does not carry its ways. Nobody walks there, and still its people count,
    /// so that those of the other areas are the same with and without it.
    pub streets: Option<Streets>,
    /// The earlier area, by its index, whose ways its people walk instead of their own.
    pub lives_with: Option<usize>,
}

impl Area {
    /// The one area of a town that has no others.
    pub fn whole(streets: Streets) -> Self {
        Self {
            name: "the town".to_owned(),
            people: None,
            streets: Some(streets),
            lives_with: None,
        }
    }
}

/// Says that nobody lives in the area numbered `index`, and why. The first one is the great
/// stair's square, the only one the game must not be without.
pub(super) fn report_empty(index: usize, name: &str, reason: &dyn fmt::Display) {
    if index == 0 {
        error!("Home life: nobody lives in the area {name}: {reason}");
    } else {
        warn!("Home life: nobody lives in the area {name}: {reason}");
    }
}

/// The ways the walkers walk, area by area. A city's are proven against its walk map, with places
/// of `room` for the parties; a Table without one is walked along its own lanes.
pub(super) fn walking_ways(
    table: &TableLayout,
    room: &BerthRoom,
) -> Result<Vec<Area>, city::WaysError> {
    match table.street_grid {
        Some(_) => city::city_areas(table, room),
        None => Ok(vec![Area::whole(Streets::of(table))]),
    }
}

fn phase_before(phase: DayPhase) -> DayPhase {
    match phase {
        DayPhase::Dawn => DayPhase::Night,
        DayPhase::Work => DayPhase::Dawn,
        DayPhase::Commons => DayPhase::Work,
        DayPhase::Night => DayPhase::Commons,
    }
}

/// What the walkers at a Bench hall do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HallCrew {
    Working,
    Idle,
    /// The Bench has gone to the nurse, the net or the rim.
    Away,
}

pub fn hall_crew(bench: &Bench) -> HallCrew {
    if bench.away.is_some() {
        HallCrew::Away
    } else if bench.project.is_some() {
        HallCrew::Working
    } else {
        HallCrew::Idle
    }
}

/// How long the loop `offset_m` outside a hall's walls is.
pub fn hall_loop_m(size: [f32; 2], offset_m: f32) -> f32 {
    size.iter().map(|side| side + offset_m * 2.0).sum::<f32>() * 2.0
}

/// Where the walker in `slot` of a hall's `per_hall` is on the loop `offset_m` outside the hall's
/// walls. Slots are evenly spaced; a crew that is not `moving` stands at them.
#[expect(
    clippy::too_many_arguments,
    reason = "the signature M17 Task 9 fixes for this function"
)]
pub fn hall_point(
    centre: [f32; 2],
    size: [f32; 2],
    offset_m: f32,
    slot: u8,
    per_hall: u8,
    walk_s: f32,
    speed_m_s: f32,
    moving: bool,
) -> [f32; 2] {
    let [width, depth] = size.map(|side| side + offset_m * 2.0);
    let perimeter = hall_loop_m(size, offset_m);
    let slot_m = f32::from(slot) / f32::from(per_hall) * perimeter;
    let walked_m = if moving { walk_s * speed_m_s } else { 0.0 };
    let [east, south] = loop_point(width, depth, (slot_m + walked_m).rem_euclid(perimeter));
    [
        centre[0] - width * 0.5 + east,
        centre[1] - depth * 0.5 + south,
    ]
}

/// The point `along` metres round a `width` by `depth` rectangle from its north-west corner,
/// first east, then south, west and north.
fn loop_point(width: f32, depth: f32, along: f32) -> [f32; 2] {
    if along < width {
        [along, 0.0]
    } else if along < width + depth {
        [width, along - width]
    } else if along < width * 2.0 + depth {
        [width * 2.0 + depth - along, depth]
    } else {
        [0.0, (width + depth) * 2.0 - along]
    }
}

/// The seat of a bench on the map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BenchSeat {
    /// The middle of its front edge.
    pub edge: Point,
    /// The way a seated person looks, one long.
    pub looks: Point,
}

/// Where a trip may end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StopKind {
    StreetEnd,
    /// Beside a Bench hall's loop, where the street comes nearest to it.
    Hall,
    /// The plaza's gate, from which a party goes on to its own spot.
    Plaza,
    /// Before a bench, for a party that will sit on it.
    Bench(BenchSeat),
    /// Before a bench that nobody sets out for: whoever waits long for a free way goes and sits there.
    BenchToWaitOn(BenchSeat),
}

#[derive(Clone, Copy, Debug)]
pub struct Stop {
    pub node: usize,
    pub kind: StopKind,
    /// A stop with a berth is one party's at a time. Without one, the parties that come to a stop
    /// meet on its node.
    pub berth: Option<Berth>,
}

impl Stop {
    pub fn is_before_a_bench(&self) -> bool {
        self.bench().is_some()
    }

    pub fn is_only_to_wait_on(&self) -> bool {
        matches!(self.kind, StopKind::BenchToWaitOn(_))
    }

    /// The bench it is before.
    pub fn bench(&self) -> Option<BenchSeat> {
        match self.kind {
            StopKind::Bench(bench) | StopKind::BenchToWaitOn(bench) => Some(bench),
            StopKind::StreetEnd | StopKind::Hall | StopKind::Plaza => None,
        }
    }
}

/// Where one party stands: beside a lane or beyond its end, off every lane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Berth {
    /// The middle of the party's ring.
    pub at: Point,
    /// Where on a lane of its stop's node the party turns off to it: the node itself where the
    /// party goes straight on.
    pub turn: Point,
    /// The lane it lies beside or past the end of, as an index into `Streets::lanes`.
    pub lane: usize,
    pub size: BerthSize,
}

/// The middle line of a two-way lane between two nodes. Its sides are `half_width_m` away.
#[derive(Debug)]
pub struct Lane {
    pub ends: [usize; 2],
    pub path: Vec<Point>,
    pub half_width_m: f32,
}

impl Lane {
    pub fn length_m(&self) -> f32 {
        path_length_m(&self.path)
    }

    /// The end that is not `node`, if `node` is one of the ends.
    fn beyond(&self, node: usize) -> Option<usize> {
        let [a, b] = self.ends;
        if node == a {
            Some(b)
        } else if node == b {
            Some(a)
        } else {
            None
        }
    }

    /// The lane's path walked from `node`.
    fn path_from(&self, node: usize) -> Vec<Point> {
        let mut path = self.path.clone();
        if self.ends[0] != node {
            path.reverse();
        }
        path
    }
}

/// Ground that something stands on.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(from = "[f32; 3]")]
pub struct Circle {
    pub at: Point,
    pub radius_m: f32,
}

impl From<[f32; 3]> for Circle {
    fn from([east, south, radius_m]: [f32; 3]) -> Self {
        Self {
            at: [east, south],
            radius_m,
        }
    }
}

/// The walkable network: the stair-streets led round every Place, and spurs from them to the
/// Bench halls and into the plaza.
#[derive(Debug)]
pub struct Streets {
    /// The most any of the lanes has. Parties walk a narrower one in single file.
    pub half_width_m: f32,
    pub nodes: Vec<Point>,
    pub lanes: Vec<Lane>,
    pub stops: Vec<Stop>,
    /// What stands beside the lanes, where nobody waits.
    in_the_way: Vec<Circle>,
    /// Whether a party waits for its last member before each junction. It waits in its lane, so
    /// only lanes with room to pass a standing party may ask for it.
    pub halts_at_junctions: bool,
    /// Whether nobody walks into anybody: a party sets off only when nobody on its way meets a
    /// stranger, and it keeps its own rows at every stop, which then has to be a berth.
    pub parties_keep_apart: bool,
    /// The raised stair strips as `scene.rs` draws them.
    strips: Vec<Block>,
    /// Whether these ways climb the city's drawn great stair, whose steps the walk map rounds off.
    climbs_the_drawn_stair: bool,
}

impl Streets {
    pub fn of(table: &TableLayout) -> Self {
        let half_width_m = table.stair_width_m as f32 * 0.5;
        let keep_off_m = half_width_m + CLEARANCE_M;
        let blocks: Vec<Block> = table
            .places
            .iter()
            .map(|place| Block::under(place).grown([keep_off_m; 2]))
            .collect();
        let segments: Vec<[Point; 2]> = table
            .stair_segments
            .iter()
            .map(|ends| ends.map(map_point))
            .collect();
        let spurs = spurs(table, &segments, keep_off_m);

        let mut corners = Corners::default();
        let mut lanes = Vec::new();
        let mut stops: Vec<Stop> = Vec::new();
        for segment in &segments {
            for pair in split_at_spurs(segment, &spurs).windows(2) {
                lanes.push(corners.lane(pair[0], pair[1], half_width_m, &blocks));
            }
            for &end in segment {
                let node = corners.node(end);
                if stops.iter().all(|stop| stop.node != node) {
                    let kind = StopKind::StreetEnd;
                    stops.push(Stop {
                        node,
                        kind,
                        berth: None,
                    });
                }
            }
        }
        for spur in &spurs {
            let lane = corners.lane(spur.from, spur.to, half_width_m, &blocks);
            stops.push(Stop {
                node: lane.ends[1],
                kind: spur.kind,
                berth: None,
            });
            lanes.push(lane);
        }
        Self {
            half_width_m,
            nodes: corners
                .0
                .iter()
                .map(|&corner| pushed_out(corner, &blocks))
                .collect(),
            lanes,
            stops,
            in_the_way: Vec::new(),
            halts_at_junctions: true,
            parties_keep_apart: false,
            strips: segments
                .iter()
                .map(|segment| Block::strip(segment, half_width_m))
                .collect(),
            climbs_the_drawn_stair: false,
        }
    }

    /// Whether a trip may lead from the stop `from` to the stop `to`. Berths beside one lane need
    /// their turn-offs four half widths apart, and berths of two lanes round one node each two
    /// half widths from it, so that no file folds back on a short leg.
    pub fn is_a_trip(&self, from: Stop, to: Stop) -> bool {
        match (from.berth, to.berth) {
            (Some(one), Some(other)) if one.lane == other.lane => {
                distance(one.turn, other.turn) >= self.lanes[one.lane].half_width_m * 4.0
            }
            (Some(one), Some(other)) if from.node == to.node => [one, other].iter().all(|berth| {
                distance(self.nodes[from.node], berth.turn) >= self.widest_at_m(from.node) * 2.0
            }),
            _ => from.node != to.node,
        }
    }

    /// The lane points from where a party turns off to the berth of `from` to where it turns off to
    /// that of `to`, where they lie on one lane or on two that meet at one node: straight along the
    /// one, or round the corner of the two. None where the way leads over other lanes.
    pub fn short_way(&self, from: Stop, to: Stop) -> Option<Vec<Point>> {
        let (one, other) = (from.berth?, to.berth?);
        if one.lane == other.lane {
            Some(vec![one.turn, other.turn])
        } else {
            (from.node == to.node).then(|| vec![one.turn, self.nodes[from.node], other.turn])
        }
    }

    /// The half width of the widest lane that meets others at `node`.
    pub fn widest_at_m(&self, node: usize) -> f32 {
        let lanes = self.lanes.iter().filter(|lane| lane.ends.contains(&node));
        lanes.map(|lane| lane.half_width_m).fold(0.0, f32::max)
    }

    /// Whether some lanes are narrower than the others.
    pub fn has_narrow_lanes(&self) -> bool {
        let mut lanes = self.lanes.iter();
        lanes.any(|lane| lane.half_width_m < self.half_width_m)
    }

    /// The half width of the lane that a way over the lanes takes between two of its points.
    pub fn half_width_between_m(&self, [from, to]: [Point; 2]) -> f32 {
        let middle = between(from, to, 0.5);
        self.lanes
            .iter()
            .min_by(|one, other| {
                off_path_m(&one.path, middle).total_cmp(&off_path_m(&other.path, middle))
            })
            .map_or(self.half_width_m, |lane| lane.half_width_m)
    }

    /// Whether more than two lanes meet at `node`.
    pub fn is_junction(&self, node: usize) -> bool {
        self.lanes
            .iter()
            .filter(|lane| lane.ends.contains(&node))
            .count()
            > 2
    }

    /// How far `at` is from the nearest lane's middle line.
    pub fn off_lane_m(&self, at: Point) -> f32 {
        self.lanes
            .iter()
            .map(|lane| off_path_m(&lane.path, at))
            .fold(f32::INFINITY, f32::min)
    }

    /// The height over the root of the drawn step under `at`, where the walk map is not the ground
    /// to stand on.
    pub fn step_height_m(&self, at: Point) -> Option<f32> {
        self.climbs_the_drawn_stair
            .then(|| city::stair::height_m(at))
            .flatten()
    }

    /// How far up from the deck to the strips' top the ground is at `at`, from 0 to 1.
    pub fn strip_rise(&self, at: Point) -> f32 {
        let outside_m = self
            .strips
            .iter()
            .map(|strip| strip.outside_m(at))
            .fold(f32::INFINITY, f32::min);
        (1.0 - outside_m / KERB_RUN_M).clamp(0.0, 1.0)
    }

    /// The best ways from `from` when each lane has a nonnegative `cost`.
    pub fn ways_from(&self, from: usize, cost: impl Fn(usize) -> f32) -> Ways {
        let mut ways = Ways {
            cost: vec![f32::INFINITY; self.nodes.len()],
            last_lane: vec![None; self.nodes.len()],
        };
        ways.cost[from] = 0.0;
        let mut open: Vec<usize> = (0..self.nodes.len()).collect();
        while let Some(next) =
            (0..open.len()).min_by(|&a, &b| ways.cost[open[a]].total_cmp(&ways.cost[open[b]]))
        {
            let node = open.swap_remove(next);
            for (index, lane) in self.lanes.iter().enumerate() {
                let Some(other) = lane.beyond(node) else {
                    continue;
                };
                // A return along this lane cannot improve the cheaper end. In particular
                // there is no need to measure the whole lane again from the other end.
                if ways.cost[other] <= ways.cost[node] {
                    continue;
                }
                let total = ways.cost[node] + cost(index);
                if total < ways.cost[other] {
                    ways.cost[other] = total;
                    ways.last_lane[other] = Some(index);
                }
            }
        }
        ways
    }

    /// The paths along `ways` to the node `to`, in walking order, each with the node it leads to.
    pub fn paths_to(&self, ways: &Ways, to: usize) -> Vec<(Vec<Point>, usize)> {
        let mut paths = Vec::new();
        let mut node = to;
        while let Some(index) = ways.last_lane[node] {
            let lane = &self.lanes[index];
            let before = lane.beyond(node).expect("the last lane ends at its node");
            paths.push((lane.path_from(before), node));
            node = before;
        }
        paths.reverse();
        paths
    }
}

/// What it costs to reach each node, and the last lane on the best way there.
pub struct Ways {
    pub cost: Vec<f32>,
    last_lane: Vec<Option<usize>>,
}

/// The points where lanes meet, as `table.ron` has them.
#[derive(Default)]
struct Corners(Vec<Point>);

impl Corners {
    fn node(&mut self, corner: Point) -> usize {
        let known = self.0.iter().position(|&known| known == corner);
        known.unwrap_or_else(|| {
            self.0.push(corner);
            self.0.len() - 1
        })
    }

    fn lane(&mut self, from: Point, to: Point, half_width_m: f32, blocks: &[Block]) -> Lane {
        Lane {
            ends: [from, to].map(|end| self.node(end)),
            path: path_round(from, to, blocks),
            half_width_m,
        }
    }
}

/// A walk-only side path from a stair-street to a stop.
struct Spur {
    from: Point,
    to: Point,
    kind: StopKind,
}

fn spurs(table: &TableLayout, segments: &[[Point; 2]], keep_off_m: f32) -> Vec<Spur> {
    let loop_offset_m = table.walkers.hall_loop_offset_m as f32;
    let halls = table
        .places
        .iter()
        .filter(|place| matches!(place.place, Place::BenchHall(_)))
        .map(|hall| {
            let hall_loop = Block::hall_loop(hall, loop_offset_m);
            let (street, approach) = nearest_to_block(segments, &hall_loop);
            Spur {
                from: street,
                to: towards(approach, street, keep_off_m),
                kind: StopKind::Hall,
            }
        });
    let plaza = &table.town_anchors.plaza;
    let centre = map_point(plaza.centre_m);
    let (street, _) = nearest_to_block(
        segments,
        &Block {
            min: centre,
            max: centre,
        },
    );
    let outside_m = (distance(street, centre) - plaza.radius_m as f32).max(0.0);
    let gate = Spur {
        from: street,
        to: towards(street, centre, outside_m + PLAZA_GATE_M),
        kind: StopKind::Plaza,
    };
    halls.chain([gate]).collect()
}

/// The closest pair of points on the segments and on `block`.
fn nearest_to_block(segments: &[[Point; 2]], block: &Block) -> (Point, Point) {
    segments
        .iter()
        .map(|segment| block.nearest_to(segment))
        .min_by(|a, b| distance(a.0, a.1).total_cmp(&distance(b.0, b.1)))
        .expect("table.ron has a stair segment")
}

/// The segment's ends with the spurs that leave it between them, in order.
fn split_at_spurs(&[start, end]: &[Point; 2], spurs: &[Spur]) -> Vec<Point> {
    let length = distance(start, end);
    let mut between_ends: Vec<Point> = spurs
        .iter()
        .map(|spur| spur.from)
        .filter(|&from| from != start && from != end)
        .filter(|&from| distance(start, from) + distance(from, end) <= length + SAME_POINT_M)
        .collect();
    between_ends.sort_by(|&a, &b| distance(start, a).total_cmp(&distance(start, b)));
    [vec![start], between_ends, vec![end]].concat()
}

/// The straight path from `from` to `to`, led round each block in its way. An end inside a block
/// moves to the nearest point outside it.
fn path_round(from: Point, to: Point, blocks: &[Block]) -> Vec<Point> {
    let mut crossings: Vec<([f32; 2], &Block)> = blocks
        .iter()
        .filter_map(|block| Some((block.crossing(from, to)?, block)))
        .collect();
    crossings.sort_by(|(a, _), (b, _)| a[0].total_cmp(&b[0]));

    let [start, end] = [from, to].map(|point| pushed_out(point, blocks));
    let mut path = vec![start];
    for ([entry, exit], block) in crossings {
        let enters = if entry <= 0.0 {
            start
        } else {
            between(from, to, entry)
        };
        let leaves = if exit >= 1.0 {
            end
        } else {
            between(from, to, exit)
        };
        path.extend(block.walk_round(enters, leaves));
    }
    path.push(end);
    path.dedup_by(|a, b| distance(*a, *b) < SAME_POINT_M);
    path
}

fn pushed_out(point: Point, blocks: &[Block]) -> Point {
    blocks
        .iter()
        .find(|block| block.contains(point))
        .map_or(point, |block| block.nearest_edge_point(point))
}

/// A rectangle on the map, by its north-west and south-east corners.
#[derive(Clone, Copy, Debug)]
pub struct Block {
    min: Point,
    max: Point,
}

impl Block {
    /// The ground a Place covers.
    pub fn under(place: &PlaceBox) -> Self {
        let centre = map_point(place.centre_m);
        let [width, depth, _] = place.size_m;
        let centred = Self {
            min: centre,
            max: centre,
        };
        centred.grown([width, depth].map(|side| side as f32 * 0.5))
    }

    /// The ground inside a Bench hall crew's loop, which runs `offset_m` outside the hall's walls.
    pub fn hall_loop(hall: &PlaceBox, offset_m: f32) -> Self {
        Self::under(hall).grown([offset_m; 2])
    }

    /// The strip of pavement along a segment that runs due east or due south.
    fn strip(&[a, b]: &[Point; 2], half_width_m: f32) -> Self {
        let middle_line = Self {
            min: [0, 1].map(|axis| a[axis].min(b[axis])),
            max: [0, 1].map(|axis| a[axis].max(b[axis])),
        };
        middle_line.grown([0, 1].map(|axis| {
            if a[axis] == b[axis] {
                half_width_m
            } else {
                0.0
            }
        }))
    }

    fn grown(&self, by_m: [f32; 2]) -> Self {
        Self {
            min: [0, 1].map(|axis| self.min[axis] - by_m[axis]),
            max: [0, 1].map(|axis| self.max[axis] + by_m[axis]),
        }
    }

    /// Whether `point` is inside, not on the edge.
    pub fn contains(&self, point: Point) -> bool {
        (0..2).all(|axis| self.min[axis] < point[axis] && point[axis] < self.max[axis])
    }

    /// How far `point` is outside the block: 0 inside it.
    pub fn outside_m(&self, point: Point) -> f32 {
        let [east, south] = [0, 1].map(|axis| {
            (self.min[axis] - point[axis])
                .max(point[axis] - self.max[axis])
                .max(0.0)
        });
        east.hypot(south)
    }

    /// The fractions of the way from `from` to `to` where it enters and leaves the block.
    fn crossing(&self, from: Point, to: Point) -> Option<[f32; 2]> {
        let mut inside = [0.0_f32, 1.0];
        for axis in 0..2 {
            let run = to[axis] - from[axis];
            if run == 0.0 {
                if from[axis] <= self.min[axis] || self.max[axis] <= from[axis] {
                    return None;
                }
                continue;
            }
            let a = (self.min[axis] - from[axis]) / run;
            let b = (self.max[axis] - from[axis]) / run;
            inside = [inside[0].max(a.min(b)), inside[1].min(a.max(b))];
        }
        (inside[0] < inside[1]).then_some(inside)
    }

    fn nearest_edge_point(&self, [east, south]: Point) -> Point {
        [
            [self.min[0], south],
            [self.max[0], south],
            [east, self.min[1]],
            [east, self.max[1]],
        ]
        .into_iter()
        .min_by(|&a, &b| distance([east, south], a).total_cmp(&distance([east, south], b)))
        .expect("a block has four edges")
    }

    /// The closest pair of points on a segment that runs due east or due south and on the block.
    fn nearest_to(&self, &[a, b]: &[Point; 2]) -> (Point, Point) {
        let pairs = [0, 1].map(|axis| {
            let (low, high) = (a[axis].min(b[axis]), a[axis].max(b[axis]));
            let (from, to) = (low.max(self.min[axis]), high.min(self.max[axis]));
            if from <= to {
                [(from + to) * 0.5; 2]
            } else if high < self.min[axis] {
                [high, self.min[axis]]
            } else {
                [low, self.max[axis]]
            }
        });
        (pairs.map(|pair| pair[0]), pairs.map(|pair| pair[1]))
    }

    /// The shorter way along the edge between two points on it, both included.
    fn walk_round(&self, from: Point, to: Point) -> Vec<Point> {
        let [width, depth] = [0, 1].map(|axis| self.max[axis] - self.min[axis]);
        let perimeter = (width + depth) * 2.0;
        let [start, end] = [from, to].map(|point| self.along_edge(point));
        let clockwise = (end - start).rem_euclid(perimeter);
        let anticlockwise = clockwise > perimeter * 0.5;
        let (first, span) = if anticlockwise {
            (end, perimeter - clockwise)
        } else {
            (start, clockwise)
        };

        let mut corners: Vec<(f32, f32)> = [0.0, width, width + depth, width * 2.0 + depth]
            .map(|corner| ((corner - first).rem_euclid(perimeter), corner))
            .into_iter()
            .filter(|&(walked, _)| 0.0 < walked && walked < span)
            .collect();
        corners.sort_by(|a, b| a.0.total_cmp(&b.0));
        if anticlockwise {
            corners.reverse();
        }
        let corners = corners.into_iter().map(|(_, corner)| {
            let [east, south] = loop_point(width, depth, corner);
            [self.min[0] + east, self.min[1] + south]
        });
        [from].into_iter().chain(corners).chain([to]).collect()
    }

    /// How far round the edge a point on it is, as `loop_point` counts.
    fn along_edge(&self, point: Point) -> f32 {
        let [width, depth] = [0, 1].map(|axis| self.max[axis] - self.min[axis]);
        let [east, south] = [0, 1].map(|axis| point[axis] - self.min[axis]);
        if south.abs() < SAME_POINT_M {
            east
        } else if (east - width).abs() < SAME_POINT_M {
            width + south
        } else if (south - depth).abs() < SAME_POINT_M {
            width * 2.0 + depth - east
        } else {
            (width + depth) * 2.0 - south
        }
    }
}

/// A way over the lanes that walkers keep to the right of.
#[derive(Debug)]
pub struct Route {
    points: Vec<Point>,
    /// How far along the route each point is.
    reached_m: Vec<f32>,
    /// The direction of each leg.
    headings: Vec<Point>,
    /// From each point, the way to the file one metre to its right: the corners are mitred, so a
    /// file neither breaks nor leaves its side of the lane.
    rights: Vec<Point>,
}

impl Route {
    pub fn through(mut points: Vec<Point>) -> Self {
        points.dedup_by(|a, b| distance(*a, *b) < SAME_POINT_M);
        let mut reached_m = vec![0.0];
        let mut headings = Vec::new();
        for leg in points.windows(2) {
            let length = distance(leg[0], leg[1]);
            reached_m.push(reached_m[reached_m.len() - 1] + length);
            headings.push([0, 1].map(|axis| (leg[1][axis] - leg[0][axis]) / length));
        }
        let sides: Vec<Point> = headings
            .iter()
            .map(|[east, south]| [-south, *east])
            .collect();
        let mut rights = vec![sides[0]];
        rights.extend(sides.windows(2).map(|pair| mitre(pair[0], pair[1])));
        rights.push(sides[sides.len() - 1]);
        Self {
            points,
            reached_m,
            headings,
            rights,
        }
    }

    pub fn length_m(&self) -> f32 {
        self.reached_m[self.reached_m.len() - 1]
    }

    /// The ends of each leg.
    pub fn legs(&self) -> impl Iterator<Item = [Point; 2]> + '_ {
        self.points.windows(2).map(|leg| [leg[0], leg[1]])
    }

    /// How far along the route each leg begins and ends.
    pub fn legs_m(&self) -> impl Iterator<Item = [f32; 2]> + '_ {
        self.reached_m.windows(2).map(|leg| [leg[0], leg[1]])
    }

    /// How long the first leg and the last one are.
    pub fn end_legs_m(&self) -> [f32; 2] {
        let before_the_last_m = self.reached_m[self.reached_m.len() - 2];
        [self.reached_m[1], self.length_m() - before_the_last_m]
    }

    /// How far from the route's middle line the file `right_m` to its right ever is: the most at
    /// its sharpest corner, where the mitre spreads the file.
    #[cfg(test)]
    pub fn farthest_off_middle_m(&self, right_m: f32) -> f32 {
        let widest = self.rights.iter().map(|[east, south]| east.hypot(*south));
        widest.fold(0.0, f32::max) * right_m
    }

    /// The point `along_m` from the start and `right_m` to the right, and the way ahead there.
    pub fn at(&self, along_m: f32, right_m: f32) -> (Point, Point) {
        let along_m = along_m.clamp(0.0, self.length_m());
        let inner_points = &self.reached_m[1..self.headings.len()];
        let leg = inner_points.partition_point(|&reached_m| reached_m <= along_m);
        let [from, to] = [leg, leg + 1].map(|index| self.file_point(index, right_m));
        let leg_m = self.reached_m[leg + 1] - self.reached_m[leg];
        let walked = (along_m - self.reached_m[leg]) / leg_m;
        (between(from, to, walked), self.headings[leg])
    }

    /// The corners of the file `right_m` to the right strictly between `from_m` and `to_m` along
    /// the route, each with how far along the route it is.
    pub fn corners(
        &self,
        right_m: f32,
        [from_m, to_m]: [f32; 2],
    ) -> impl Iterator<Item = (f32, Point)> + '_ {
        let is_between = move |reached_m: f32| {
            from_m + SAME_POINT_M < reached_m && reached_m < to_m - SAME_POINT_M
        };
        (1..self.headings.len())
            .filter(move |&index| is_between(self.reached_m[index]))
            .map(move |index| (self.reached_m[index], self.file_point(index, right_m)))
    }

    /// Where the file `right_m` to the right passes the route's point numbered `index`.
    fn file_point(&self, index: usize, right_m: f32) -> Point {
        [0, 1].map(|axis| self.points[index][axis] + self.rights[index][axis] * right_m)
    }
}

/// The corner of two files, each one metre along its own unit side.
fn mitre(before: Point, after: Point) -> Point {
    let spread = 1.0 + before[0] * after[0] + before[1] * after[1];
    [0, 1].map(|axis| (before[axis] + after[axis]) / spread)
}

pub fn map_point(point_m: [i32; 2]) -> Point {
    point_m.map(|metres| metres as f32)
}

pub fn path_length_m(path: &[Point]) -> f32 {
    path.windows(2).map(|leg| distance(leg[0], leg[1])).sum()
}

pub fn distance(a: Point, b: Point) -> f32 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

/// The point `metres` from `from` on the way to `to`.
fn towards(from: Point, to: Point, metres: f32) -> Point {
    between(from, to, metres / distance(from, to))
}

/// How far `at` is from the nearest point of `path`.
pub fn off_path_m(path: &[Point], at: Point) -> f32 {
    path.windows(2)
        .map(|leg| distance(at, nearest_on_leg(at, leg[0], leg[1])))
        .fold(f32::INFINITY, f32::min)
}

fn nearest_on_leg(at: Point, a: Point, b: Point) -> Point {
    let run = [0, 1].map(|axis| b[axis] - a[axis]);
    let along = (at[0] - a[0]) * run[0] + (at[1] - a[1]) * run[1];
    let square_m = run[0] * run[0] + run[1] * run[1];
    let fraction = if square_m > 0.0 {
        along / square_m
    } else {
        0.0
    };
    between(a, b, fraction.clamp(0.0, 1.0))
}

/// The point of the spot `[right_m, ahead_m]` round `middle`, seen along the way `[east, south]`.
pub fn on_spot(middle: Point, [east, south]: Point, [right_m, ahead_m]: [f32; 2]) -> Point {
    [
        middle[0] - south * right_m + east * ahead_m,
        middle[1] + east * right_m + south * ahead_m,
    ]
}

pub fn between(from: Point, to: Point, fraction: f32) -> Point {
    [0, 1].map(|axis| from[axis] + (to[axis] - from[axis]) * fraction)
}

#[cfg(test)]
mod tests {
    use af_home::{
        ids::{BenchId, ProjectId},
        ledger::{Away, AwayReason},
        time::{phase_of, tick_of_day},
    };

    use super::*;
    use crate::home::layout::builtin_table;

    const SPEED_M_S: f32 = 1.4;

    fn assert_near(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 0.01,
            "{actual} is not {expected}"
        );
    }

    fn shown_at(tick: HomeTick) -> u16 {
        let rules = builtin_table().walkers;
        let crowd = Crowding {
            count: rules.count,
            shares: &rules.visible,
            ramp_ticks: rules.ramp_ticks,
        };
        visible_walkers(&crowd, phase_of(tick), tick_of_day(tick))
    }

    fn is_near(a: Point, b: Point) -> bool {
        distance(a, b) < 0.01
    }

    fn streets() -> Streets {
        Streets::of(&builtin_table())
    }

    fn lane_between(streets: &Streets, a: Point, b: Point) -> &Lane {
        streets
            .lanes
            .iter()
            .find(|lane| {
                let [start, end] = lane.ends.map(|node| streets.nodes[node]);
                is_near(start, a) && is_near(end, b) || is_near(start, b) && is_near(end, a)
            })
            .unwrap_or_else(|| panic!("no lane from {a:?} to {b:?}"))
    }

    #[test]
    fn a_path_that_goes_nowhere_is_as_far_as_its_point() {
        assert_near(off_path_m(&[[1.0, 0.0], [1.0, 0.0]], [0.0, 0.0]), 1.0);
    }

    #[test]
    fn no_point_of_any_lane_lies_in_a_place() {
        let table = builtin_table();
        let streets = streets();
        for lane in &streets.lanes {
            let there = Route::through(lane.path.clone());
            let back = Route::through(lane.path.iter().rev().copied().collect());
            for route in [there, back] {
                for step in 0..=(route.length_m() * 4.0) as u16 {
                    for file in 0..=6_u8 {
                        let right_m = streets.half_width_m * f32::from(file) / 6.0;
                        let (at, _) = route.at(f32::from(step) * 0.25, right_m);
                        for place in &table.places {
                            let inside = Block::under(place).contains(at);
                            assert!(!inside, "{at:?} is in {}", place.place.key());
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_streets_are_led_round_the_watch_stair_and_both_plots() {
        let streets = streets();
        let watch_stair = lane_between(&streets, [476.5, -280.0], [480.0, 20.0]);
        assert!(watch_stair.path.contains(&[476.5, -216.5]));
        let first_plot = lane_between(&streets, [0.0, 320.0], [-480.0, 320.0]);
        let farthest_north = |lane: &Lane| {
            lane.path
                .iter()
                .map(|point| point[1])
                .fold(f32::INFINITY, f32::min)
        };
        assert_near(farthest_north(first_plot), 306.5);
        let second_plot = lane_between(&streets, [150.0, 320.0], [0.0, 320.0]);
        assert_near(farthest_north(second_plot), 316.5);
    }

    #[test]
    fn the_streets_stop_short_of_the_weigh_house() {
        let nodes = streets().nodes;
        assert!(nodes.contains(&[0.0, -103.5]));
        assert!(nodes.contains(&[0.0, -16.5]));
    }

    #[test]
    fn spurs_reach_both_halls_and_the_plaza_from_the_nearest_street() {
        let streets = streets();
        let spur_ends = |kind| -> Vec<Point> {
            let of_kind = streets.stops.iter().filter(|stop| stop.kind == kind);
            of_kind.map(|stop| streets.nodes[stop.node]).collect()
        };
        assert_eq!(spur_ends(StopKind::Hall).len(), 2);
        assert_eq!(spur_ends(StopKind::Plaza).len(), 1);
        assert_eq!(spur_ends(StopKind::StreetEnd).len(), 12);
        // Each hall's stop is a street's half width and its clearance outside the crew's loop,
        // which runs 5 m outside the walls.
        lane_between(&streets, [0.0, 270.0], [-6.5, 270.0]);
        lane_between(&streets, [150.0, 320.0], [150.0, 308.5]);
        lane_between(&streets, [0.0, 100.0], [8.0, 100.0]);
    }

    #[test]
    fn a_route_search_measures_each_lane_at_most_once() {
        let streets = streets();
        let measured = vec![std::cell::Cell::new(false); streets.lanes.len()];
        let ways = streets.ways_from(0, |lane| {
            assert!(!measured[lane].replace(true));
            streets.lanes[lane].length_m()
        });
        assert!(
            streets
                .stops
                .iter()
                .all(|stop| ways.cost[stop.node].is_finite())
        );
    }

    #[test]
    fn every_stop_can_be_reached_from_every_other() {
        let streets = streets();
        for from in &streets.stops {
            let ways = streets.ways_from(from.node, |lane| streets.lanes[lane].length_m());
            for to in &streets.stops {
                assert!(ways.cost[to.node].is_finite());
                let paths = streets.paths_to(&ways, to.node);
                let mut at = streets.nodes[from.node];
                for (path, node) in &paths {
                    assert_eq!(path[0], at);
                    at = streets.nodes[*node];
                    assert_eq!(path[path.len() - 1], at);
                }
                assert_eq!(at, streets.nodes[to.node]);
            }
        }
    }

    #[test]
    fn a_route_keeps_its_files_to_the_right_round_a_corner() {
        let route = Route::through(vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]);
        assert_near(route.length_m(), 20.0);
        // South is the right of a walker heading east, and west of one heading south.
        assert_eq!(route.at(0.0, 2.0), ([0.0, 2.0], [1.0, 0.0]));
        assert_eq!(route.at(10.0, 2.0), ([8.0, 2.0], [0.0, 1.0]));
        assert_eq!(route.at(20.0, 2.0), ([8.0, 10.0], [0.0, 1.0]));
    }

    #[test]
    fn the_ground_rises_to_the_strip_at_its_kerb() {
        let streets = streets();
        for (at, rise) in [
            ([-200.0, -280.0], 1.0),
            ([-200.0, -277.0], 1.0),
            ([-200.0, -276.75], 0.5),
            ([-200.0, -276.5], 0.0),
            ([40.0, 100.0], 0.0),
        ] {
            assert_near(streets.strip_rise(at), rise);
        }
    }

    #[test]
    fn dawn_and_commons_show_200_walkers_and_work_80_and_night_40() {
        assert_eq!([30, 90, 150, 210].map(shown_at), [200, 80, 200, 40]); // V2 L1529
    }

    #[test]
    fn the_count_ramps_over_the_first_20_ticks_of_a_phase() {
        assert_eq!([59, 60, 70, 80, 119].map(shown_at), [200, 200, 140, 80, 80]);
        // Dawn ramps up from the night before.
        assert_eq!([0, 10, 20].map(shown_at), [40, 120, 200]);
    }

    #[test]
    fn an_away_bench_has_an_away_crew_and_an_idle_one_an_idle_crew() {
        let idle = Bench {
            id: BenchId(1),
            project: None,
            away: None,
        };
        let working = Bench {
            project: Some(ProjectId(3)),
            ..idle
        };
        let away = Bench {
            away: Some(Away {
                back_on: 27,
                reason: AwayReason::Nursing,
                pay_on_return: 0,
            }),
            ..working
        };
        assert_eq!(hall_crew(&idle), HallCrew::Idle);
        assert_eq!(hall_crew(&working), HallCrew::Working);
        assert_eq!(hall_crew(&away), HallCrew::Away);
    }

    const CENTRE: [f32; 2] = [-60.0, 270.0];
    const SIZE: [f32; 2] = [90.0, 60.0];
    const OFFSET_M: f32 = 4.0;
    const PER_HALL: u8 = 12;

    fn crew_point(slot: u8, walk_s: f32, moving: bool) -> [f32; 2] {
        hall_point(
            CENTRE, SIZE, OFFSET_M, slot, PER_HALL, walk_s, SPEED_M_S, moving,
        )
    }

    #[test]
    fn a_working_crew_walks_the_loop_4_m_outside_the_walls() {
        for slot in 0..PER_HALL {
            for second in 0..600_u16 {
                let [east, south] = crew_point(slot, f32::from(second), true);
                // How far outside the nearer pair of walls: 4 m on one axis, no more on the other.
                let outside = [
                    (east - CENTRE[0]).abs() - SIZE[0] * 0.5,
                    (south - CENTRE[1]).abs() - SIZE[1] * 0.5,
                ];
                assert_near(outside[0].max(outside[1]), OFFSET_M);
            }
        }
        let step = distance(crew_point(0, 0.0, true), crew_point(0, 1.0, true));
        assert_near(step, SPEED_M_S);
    }

    #[test]
    fn only_the_idle_crew_slot_inside_the_street_grid_has_support() {
        use crate::home::ground::StreetGrid;

        let mut table = builtin_table();
        let first = crew_point(0, 0.0, false);
        let cell = first.map(|metres| metres.floor() as i32);
        table.street_grid = Some(StreetGrid::new(cell, 1, &[Some(0.0)]).unwrap());
        let at_slot = |slot| walker_altitude_m(&table, crew_point(slot, 0.0, false), || 0.0);
        assert_eq!(at_slot(0), Some(table.root_height_m()));
        assert_eq!(at_slot(1), None);
    }

    #[test]
    fn an_idle_crew_stands_at_its_slots() {
        for slot in 0..PER_HALL {
            let standing = crew_point(slot, 0.0, false);
            assert_eq!(crew_point(slot, 500.0, false), standing);
            assert_eq!(crew_point(slot, 0.0, true), standing);
            for other in 0..slot {
                assert!(distance(crew_point(other, 0.0, false), standing) > 1.0);
            }
        }
    }
}
