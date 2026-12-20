//! Rock City's street life (LIFE-04): who the walkers are, which of them travel together, and what
//! each one does at any moment of the Home walk clock. Every choice is drawn with an integer hash
//! from a walker's or a group's number and its trip's, so a visit always replays the same way. The
//! planning is plain data; `walkers.rs` shows it.

use std::f32::consts::TAU;

use bevy::prelude::{Component, Resource};
use serde::Deserialize;

use crate::home::{
    crowd::{
        Point, Route, Stop, StopKind, Streets, WalkerRules, between, distance, map_point,
        path_length_m,
    },
    layout::TableLayout,
};

/// The most people in a group.
const MAX_GROUP: usize = 5;
/// The most walkers side by side.
const MAX_ABREAST: usize = 3;
/// The room between two bodies that stand or walk beside each other.
const SHOULDER_GAP_M: f32 = 0.05;
/// How far a person's cloak reaches from their middle, for each metre of height.
const CLOAK_REACH: f32 = 0.28;
/// How far a dog reaches from its middle, for each metre of shoulder height.
const DOG_REACH: f32 = 0.8;
/// The shortest walk between two waits, so a party does not stop twice at close junctions. It is
/// longer than any companion's drawn lag, so a whole file is on its way before its first row waits:
/// `table.ron` is refused when `LifeRules::lag_m` is not shorter.
pub const MIN_STAGE_M: f32 = 10.0;
/// The most of its pace a companion loses, however short the stage it falls behind on.
const MAX_LAG_SHARE: f32 = 0.2;
/// The part of a game that a player spends running out, and again running back.
const PLAY_RUN_SHARE: f32 = 0.125;
/// The most of the true-size play circle a party's ring takes. Drawn people are far wider than the
/// streets and the plaza's spots allow a full ring for, so they stand close (the accepted overlap in
/// the tests).
const RING_ROOM_SHARE: f32 = 0.8;

/// Set from the walker's slot for one Home visit, and never reused in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct WalkerId(pub u16);

/// The people who live together, and their dog.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct HouseholdId(pub u16);

/// Two to five people who make every trip together.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct GroupId(pub u16);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Adult,
    Child,
    Dog,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body {
    Man,
    Woman,
}

/// How wide and deep a body is for its height.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Build {
    Slim,
    Usual,
    Broad,
}

/// The builds in the order `Builds` lists them.
const BUILDS: [Build; 3] = [Build::Slim, Build::Usual, Build::Broad];

/// Who a walker is; it stays the same for the whole Home visit.
#[allow(dead_code, reason = "LIFE-07's renderer reads the rest")]
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Walker {
    pub id: WalkerId,
    pub role: Role,
    /// None for a dog.
    pub body: Option<Body>,
    /// As drawn, `people_scale` times the true height: to the crown, or to the shoulder for a dog.
    pub height_m: f32,
    /// How many times the usual width and depth the body is drawn. Its height stays `height_m`.
    pub breadth: f32,
    /// None for a Bench hall's crew.
    pub household: Option<HouseholdId>,
    /// None for someone who walks alone. A dog has its party's group.
    pub group: Option<GroupId>,
    /// Where in the stride the walker starts, from 0 to 1. No two companions share one.
    pub gait_offset: f32,
}

#[allow(dead_code, reason = "LIFE-06 routes the visits through the doors")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    Walk,
    Stand,
    Greet,
    Play,
    /// For the last companion, at a junction.
    Wait,
    Enter,
    /// Never shown.
    Inside,
    Exit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Talk {
    Speaker,
    Listener,
    Silent,
}

/// A walker's place in its party, seen along the way it walks. The middle of a front row of three
/// and a walker alone count as `Right`, the side everyone keeps to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Behind,
}

/// What a walker is doing. Its times are on the Home walk clock, so they stop with it.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct LifeState {
    pub activity: Activity,
    /// How much of the activity has passed, from 0 to 1.
    pub phase: f32,
    pub speed_mps: f32,
    pub talk: Talk,
    pub side: Side,
    pub started_s: f32,
    pub ends_s: f32,
}

/// `table.ron`'s `walkers.life`. Shares are thousandths and ranges run from low to high.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LifeRules {
    pub heights: HeightRules,
    /// Each build's width and depth, in thousandths of the usual body's.
    pub build_pm: Builds<[u16; 2]>,
    /// The adults' shares of the builds. Children and dogs are all of the usual build.
    pub build_share_pm: Builds<u16>,
    /// How many times their true size people and dogs are drawn. Their pace and lag grow with it.
    pub people_scale: i32,
    /// The shares of households of one to six people.
    pub household_size_pm: [u16; 6],
    /// The shares of one to five people travelling together.
    pub group_size_pm: [u16; MAX_GROUP],
    pub child_pm: u16,
    pub dog_pm: u16,
    pub mixed_party_pm: u16,
    pub trips: TripRules,
    pub activities: ActivityRules,
    pub talk: TalkRules,
    /// The play circle's width at true size, in metres: players keep within it of each other. It is
    /// drawn `people_scale` times as wide; a party's ring keeps within its true size.
    pub child_near_m: u16,
    /// How far from the plaza's edge play keeps.
    pub play_margin_m: u16,
    /// How far from the lanes play keeps.
    pub play_clear_m: u16,
}

/// True heights, each drawn evenly over its range.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeightRules {
    /// Every adult's, on the streets and in the hall crews.
    pub adult_cm: [u16; 2],
    pub child_cm: [u16; 2],
    pub dog_cm: [u16; 2],
}

/// One value for each build.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Builds<T> {
    pub slim: T,
    pub usual: T,
    pub broad: T,
}

impl<T: Copy> Builds<T> {
    pub fn of(&self, build: Build) -> T {
        match build {
            Build::Slim => self.slim,
            Build::Usual => self.usual,
            Build::Broad => self.broad,
        }
    }

    /// Slim, usual, then broad.
    pub fn in_order(&self) -> [T; 3] {
        BUILDS.map(|build| self.of(build))
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TripRules {
    pub plaza_pm: u16,
    pub hall_pm: u16,
    /// How much longer than it is a lane may seem to a party drawing its route.
    pub detour_pm: u16,
    pub pause_s: [u16; 2],
    pub lag_cm: u16,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActivityRules {
    pub greet_pm: u16,
    pub play_pm: u16,
    pub stand_s: [u16; 2],
    pub greet_s: [u16; 2],
    pub play_s: [u16; 2],
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TalkRules {
    pub turn_s: [u16; 2],
    pub gap_s: [u16; 2],
    pub silence_pm: u16,
}

impl LifeRules {
    /// A true length in centimetres as drawn, in metres. The one place `people_scale` applies.
    pub fn drawn_m(&self, true_cm: f32) -> f32 {
        true_cm * self.people_scale as f32 / 100.0
    }

    /// How far a companion falls behind before a junction, as drawn.
    pub fn lag_m(&self) -> f32 {
        self.drawn_m(f32::from(self.trips.lag_cm))
    }

    /// The radius of the circle players run round, as drawn: any two players on it are at most
    /// `child_near_m` apart at true size.
    fn play_radius_m(&self) -> f32 {
        self.drawn_m(f32::from(self.child_near_m) * 100.0) * 0.5
    }

    /// How far from its middle a party's ring may reach: within the true-size play circle. Spots
    /// that far apart fit every party in the plaza, and a ring that small keeps its seats off the
    /// places and the hall crews' loops round a stop.
    fn ring_room_m(&self) -> f32 {
        f32::from(self.child_near_m) * 0.5 * RING_ROOM_SHARE
    }
}

/// What a draw decides. Each topic has its own stream, so no choice leans on another.
#[derive(Clone, Copy)]
enum Topic {
    Household,
    Size,
    Children,
    Dog,
    Outing,
    Mixed,
    Height,
    // 7 drew the rare tall adults. The topics after it keep their numbers, so their draws stay.
    Body = 8,
    Gait,
    Solo,
    Group,
    Home,
    RingTurn,
    HeadStart,
    Trip,
    Destination,
    Detour,
    Order,
    Abreast,
    Lag,
    Pause,
    Play,
    Greet,
    Dwell,
    Chase,
    Talk,
    Gap,
    Silence,
    Speaker,
    // The builds came after every other draw, so no earlier draw moved for them.
    Build,
    Breadth,
}

/// One value of the integer hash every choice comes from. It has no state to carry: the same
/// topics and numbers always give the same draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Draw(u64);

impl Draw {
    fn of(topic: Topic) -> Self {
        Self(splitmix(topic as u64))
    }

    fn on(self, topic: Topic) -> Self {
        self.nth(topic as u64)
    }

    fn nth(self, number: u64) -> Self {
        Self(splitmix(self.0 ^ number))
    }

    /// From 0 up to 1.
    fn unit(self) -> f32 {
        const STEPS: u64 = 1 << 24;
        (self.0 % STEPS) as f32 / STEPS as f32
    }

    fn within(self, [low, high]: [u16; 2]) -> f32 {
        let [low, high] = [low, high].map(f32::from);
        low + (high - low) * self.unit()
    }

    fn below(self, count: usize) -> usize {
        (self.0 % count as u64) as usize
    }

    fn chance(self, share_pm: u16) -> bool {
        self.0 % 1_000 < u64::from(share_pm)
    }

    /// The index of one of `shares_pm`, which add up to 1000.
    fn pick(self, shares_pm: &[u16]) -> usize {
        let mut left = self.0 % 1_000;
        for (index, &share) in shares_pm.iter().enumerate() {
            if left < u64::from(share) {
                return index;
            }
            left -= u64::from(share);
        }
        shares_pm.len() - 1
    }
}

/// The splitmix64 step and finaliser.
fn splitmix(value: u64) -> u64 {
    let mut mixed = value.wrapping_add(0x9E37_79B9_7F4A_7C15);
    mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    mixed ^ (mixed >> 31)
}

fn height_draw(id: WalkerId) -> Draw {
    Draw::of(Topic::Height).nth(id.0.into())
}

/// The drawn height of the walker numbered `id`, the same on every visit.
fn walker_height_m(id: WalkerId, role: Role, rules: &LifeRules) -> f32 {
    let heights = &rules.heights;
    let range_cm = match role {
        Role::Adult => heights.adult_cm,
        Role::Child => heights.child_cm,
        Role::Dog => heights.dog_cm,
    };
    rules.drawn_m(height_draw(id).within(range_cm))
}

/// The build of the walker numbered `id`: an adult's is drawn by the shares, and children and dogs
/// are all of the usual build.
fn build_of(id: WalkerId, role: Role, rules: &LifeRules) -> Build {
    match role {
        Role::Adult => {
            let shares_pm = rules.build_share_pm.in_order();
            BUILDS[Draw::of(Topic::Build).nth(id.0.into()).pick(&shares_pm)]
        }
        Role::Child | Role::Dog => Build::Usual,
    }
}

/// How many times the usual width and depth the walker numbered `id` is drawn, the same on every
/// visit.
fn walker_breadth(id: WalkerId, role: Role, rules: &LifeRules) -> f32 {
    let range_pm = rules.build_pm.of(build_of(id, role, rules));
    Draw::of(Topic::Breadth).nth(id.0.into()).within(range_pm) / 1_000.0
}

/// A person's body, or none for a dog.
fn body_of(id: WalkerId, role: Role) -> Option<Body> {
    let is_man = Draw::of(Topic::Body).nth(id.0.into()).chance(500);
    match role {
        Role::Dog => None,
        Role::Adult | Role::Child if is_man => Some(Body::Man),
        Role::Adult | Role::Child => Some(Body::Woman),
    }
}

/// How wide and deep, front to back, a body `height_m` tall of `breadth` is drawn for each unit of
/// its one-unit figure. The one place a build widens a body.
fn drawn_depth_m(height_m: f32, breadth: f32) -> f32 {
    height_m * breadth
}

/// How far a body of `role`, `height_m` and `breadth` reaches from its middle.
fn reach_m(role: Role, height_m: f32, breadth: f32) -> f32 {
    let for_each_metre = match role {
        Role::Adult | Role::Child => CLOAK_REACH,
        Role::Dog => DOG_REACH,
    };
    drawn_depth_m(height_m, breadth) * for_each_metre
}

impl Walker {
    /// How far the drawn body reaches from its middle, its build included.
    pub fn reach_m(&self) -> f32 {
        reach_m(self.role, self.height_m, self.breadth)
    }

    /// How wide and deep the drawn body is: its height times its build. The figure is scaled by it
    /// across and front to back, and its steps are as much longer.
    pub fn drawn_depth_m(&self) -> f32 {
        drawn_depth_m(self.height_m, self.breadth)
    }
}

/// Someone who works at a Bench hall: an adult of the street adults' heights, in no household or
/// group.
pub fn crew_member(id: WalkerId, rules: &LifeRules) -> Walker {
    Walker {
        id,
        role: Role::Adult,
        body: body_of(id, Role::Adult),
        height_m: walker_height_m(id, Role::Adult, rules),
        breadth: walker_breadth(id, Role::Adult, rules),
        household: None,
        group: None,
        gait_offset: Draw::of(Topic::Gait).nth(id.0.into()).unit(),
    }
}

/// What a hall's crew does while its loop takes `lap_s` to walk: a working crew walks it, an idle
/// one stands.
pub fn crew_state(is_working: bool, clock_s: f32, lap_s: f32, pace_m_s: f32) -> LifeState {
    let started_s = (clock_s / lap_s).floor() * lap_s;
    let (activity, speed_mps) = if is_working {
        (Activity::Walk, pace_m_s)
    } else {
        (Activity::Stand, 0.0)
    };
    LifeState {
        activity,
        phase: ((clock_s - started_s) / lap_s).clamp(0.0, 1.0),
        speed_mps,
        talk: Talk::Silent,
        side: Side::Right,
        started_s,
        ends_s: started_s + lap_s,
    }
}

/// People and dogs who travel together, as indexes into the census.
#[derive(Debug, Default)]
struct PartyList {
    people: Vec<usize>,
    dogs: Vec<usize>,
}

/// Who lives in the town, counted household by household.
#[derive(Default)]
struct Census {
    people: Vec<(Role, HouseholdId)>,
    /// Each dog's household, and its owner as an index into `people`.
    dogs: Vec<(HouseholdId, usize)>,
    parties: Vec<PartyList>,
}

impl Census {
    fn take(people: u16, rules: &LifeRules) -> Self {
        let mut census = Self::default();
        for household in 0.. {
            let room = usize::from(people) - census.people.len();
            if room == 0 {
                break;
            }
            census.settle(HouseholdId(household), room, rules);
        }
        census
    }

    /// Adds a household of at most `room` people: an adult, the children, then the other adults.
    fn settle(&mut self, household: HouseholdId, room: usize, rules: &LifeRules) {
        let draw = Draw::of(Topic::Household).nth(household.0.into());
        let size = (1 + draw.on(Topic::Size).pick(&rules.household_size_pm)).min(room);
        let children = (1..size)
            .filter(|&member| {
                let child = draw.on(Topic::Children).nth(member as u64);
                child.chance(rules.child_pm)
            })
            .count()
            .min(MAX_GROUP - 1);
        let owner = self.people.len();
        self.people.extend((0..size).map(|member| {
            let is_child = (1..=children).contains(&member);
            let role = if is_child { Role::Child } else { Role::Adult };
            (role, household)
        }));
        let first_party = self.send_out(draw, owner, children, rules);
        if draw.on(Topic::Dog).chance(rules.dog_pm) {
            self.parties[first_party].dogs.push(self.dogs.len());
            self.dogs.push((household, owner));
        }
    }

    /// Splits the household that starts at `first` into parties and gives the index of the first,
    /// which has every child. That party may join the neighbours' last one.
    fn send_out(&mut self, draw: Draw, first: usize, children: usize, rules: &LifeRules) -> usize {
        let mut start = first;
        let mut first_party = self.parties.len();
        for outing in 0.. {
            let left = self.people.len() - start;
            if left == 0 {
                break;
            }
            let drawn = 1 + draw
                .on(Topic::Outing)
                .nth(outing)
                .pick(&rules.group_size_pm);
            let least = if outing == 0 { 1 + children } else { 1 };
            let people = start..start + drawn.max(least).min(left);
            start = people.end;

            let joins = outing == 0 && draw.on(Topic::Mixed).chance(rules.mixed_party_pm);
            match self.parties.last_mut() {
                Some(neighbours)
                    if joins && neighbours.people.len() + people.len() <= MAX_GROUP =>
                {
                    neighbours.people.extend(people);
                    first_party -= 1;
                }
                _ => self.parties.push(PartyList {
                    people: people.collect(),
                    dogs: Vec::new(),
                }),
            }
        }
        first_party
    }

    /// The walkers numbered people first, then dogs, and their parties.
    fn into_town(self, rules: &LifeRules) -> (Vec<Resident>, Vec<PartyList>) {
        let people = self.people.len();
        let dogs = self
            .dogs
            .iter()
            .map(|&(home, owner)| (Role::Dog, home, owner));
        let everyone = self
            .people
            .iter()
            .enumerate()
            .map(|(index, &(role, household))| (role, household, index))
            .chain(dogs);
        let mut residents: Vec<Resident> = everyone
            .zip(0..)
            .map(|((role, household, shows_with), number)| {
                let id = WalkerId(number);
                let walker = Walker {
                    id,
                    role,
                    body: body_of(id, role),
                    height_m: walker_height_m(id, role, rules),
                    breadth: walker_breadth(id, role, rules),
                    household: Some(household),
                    group: None,
                    gait_offset: 0.0,
                };
                Resident { walker, shows_with }
            })
            .collect();

        let mut groups = (0..).map(GroupId);
        let mut parties = self.parties;
        for party in &mut parties {
            for dog in &mut party.dogs {
                *dog += people;
            }
            let group = if party.people.len() > 1 {
                groups.next()
            } else {
                None
            };
            let members: Vec<usize> = party.people.iter().chain(&party.dogs).copied().collect();
            let first_stride = Draw::of(Topic::Gait).nth(members[0] as u64).unit();
            for (seat, &member) in members.iter().enumerate() {
                let walker = &mut residents[member].walker;
                walker.group = group;
                walker.gait_offset = (first_stride + seat as f32 / members.len() as f32).fract();
            }
        }
        (residents, parties)
    }
}

struct Resident {
    walker: Walker,
    /// The person whose turn it is to show when this walker does: itself, or a dog's owner.
    shows_with: usize,
}

/// A walker's place in its party's rows.
#[derive(Clone, Copy, Debug)]
struct Slot {
    /// From the middle of the street.
    right_m: f32,
    /// Behind the front row.
    back_m: f32,
    side: Side,
}

/// Rows of at most `abreast` bodies with the given reaches, each row in the middle of a lane
/// `lane_m` wide. A body that does not fit beside the others starts a new row, `lag_m` farther back
/// than it needs to be, so a front row that falls behind stays clear of it.
fn formation(reaches_m: &[f32], lane_m: f32, abreast: usize, lag_m: f32) -> Vec<Slot> {
    let mut slots = Vec::with_capacity(reaches_m.len());
    let mut back_m = 0.0;
    let mut row_ahead_reach_m = None;
    let mut rest = reaches_m;
    while !rest.is_empty() {
        let (row, behind) = rest.split_at(row_length(rest, lane_m, abreast));
        let row_reach_m = row.iter().copied().fold(0.0, f32::max);
        if let Some(ahead_m) = row_ahead_reach_m {
            back_m += ahead_m + row_reach_m + lag_m + SHOULDER_GAP_M;
        }
        let mut edge_m = (lane_m - row_width_m(row)) * 0.5;
        for (index, &reach_m) in row.iter().enumerate() {
            let side = match (row_ahead_reach_m, index) {
                (Some(_), _) => Side::Behind,
                (None, 0) if row.len() > 1 => Side::Left,
                (None, _) => Side::Right,
            };
            slots.push(Slot {
                right_m: edge_m + reach_m,
                back_m,
                side,
            });
            edge_m += reach_m * 2.0 + SHOULDER_GAP_M;
        }
        row_ahead_reach_m = Some(row_reach_m);
        rest = behind;
    }
    slots
}

/// How many of the first bodies fit beside each other: at least one.
fn row_length(reaches_m: &[f32], lane_m: f32, abreast: usize) -> usize {
    (2..=abreast.min(reaches_m.len()))
        .take_while(|&count| row_width_m(&reaches_m[..count]) <= lane_m)
        .last()
        .unwrap_or(1)
}

fn row_width_m(row: &[f32]) -> f32 {
    row.iter().sum::<f32>() * 2.0 + SHOULDER_GAP_M * (row.len() - 1) as f32
}

/// The circle a party stands in: every companion has the same seat in it at each stop.
#[derive(Clone, Copy, Debug)]
struct Ring {
    radius_m: f32,
    turn: f32,
    seats: usize,
}

impl Ring {
    /// Shoulder to shoulder, but never wider than `most_m` from its middle.
    fn round(reaches_m: &[f32], turn: f32, most_m: f32) -> Self {
        let seats = reaches_m.len();
        let widest_m = reaches_m.iter().copied().fold(0.0, f32::max);
        let radius_m = if seats > 1 {
            ((widest_m + SHOULDER_GAP_M) / (TAU * 0.5 / seats as f32).sin()).min(most_m)
        } else {
            0.0
        };
        Self {
            radius_m,
            turn,
            seats,
        }
    }

    fn angle(&self, seat: usize) -> f32 {
        self.turn + TAU * seat as f32 / self.seats as f32
    }

    fn seat_at(&self, centre: Point, seat: usize) -> Point {
        around(centre, self.radius_m, self.angle(seat))
    }
}

fn around([east, south]: Point, radius_m: f32, angle: f32) -> Point {
    let (sin, cos) = angle.sin_cos();
    [east + radius_m * cos, south + radius_m * sin]
}

/// The way from `from` to `to`, unless they are the same point.
fn heading(from: Point, to: Point) -> Option<Point> {
    let length = distance(from, to);
    (length > f32::EPSILON).then(|| [0, 1].map(|axis| (to[axis] - from[axis]) / length))
}

/// The middles of the plaza's spots, the nearest to its centre first. Each spot's ring keeps clear
/// of the others' rings, and its drawn play circle of the plaza's edge, the lanes and the gate.
/// Neighbouring play circles overlap (the accepted overlap in the tests).
pub fn play_spots(table: &TableLayout, streets: &Streets) -> Vec<Point> {
    let rules = &table.walkers.life;
    let plaza = &table.town_anchors.plaza;
    let centre = map_point(plaza.centre_m);
    let circle_m = rules.play_radius_m();
    let room_m = plaza.radius_m as f32 - f32::from(rules.play_margin_m) - circle_m;
    let off_lane_m = streets.half_width_m + f32::from(rules.play_clear_m) + circle_m;
    let pitch_m = rules.ring_room_m() * 2.0 + 1.0;
    let row_pitch_m = pitch_m * 0.75_f32.sqrt();
    let rows = (room_m / row_pitch_m).max(0.0) as i16 + 1;

    let mut spots: Vec<Point> = (-rows..=rows)
        .flat_map(|row| (-rows..=rows).map(move |column| (row, column)))
        .map(|(row, column)| {
            let stagger = f32::from(row.rem_euclid(2)) * 0.5;
            [
                centre[0] + (f32::from(column) + stagger) * pitch_m,
                centre[1] + f32::from(row) * row_pitch_m,
            ]
        })
        .filter(|&spot| distance(spot, centre) <= room_m)
        .filter(|&spot| streets.off_lane_m(spot) >= off_lane_m)
        .collect();
    spots.sort_by(|&a, &b| distance(a, centre).total_cmp(&distance(b, centre)));
    spots
}

/// What every party shares: the streets, the plaza's spots and the rules.
struct Town {
    streets: Streets,
    spots: Vec<Point>,
    rules: LifeRules,
    pace_m_s: f32,
}

impl Town {
    fn of(table: &TableLayout) -> Self {
        let streets = Streets::of(table);
        Self {
            spots: play_spots(table, &streets),
            streets,
            rules: table.walkers.life.clone(),
            pace_m_s: table.walkers.speed_m_s(),
        }
    }

    /// How often a trip ends at `stop`, before its distance counts.
    fn pull(&self, stop: Stop) -> f32 {
        let trips = &self.rules.trips;
        let kind_pm = match stop.kind {
            StopKind::Plaza => trips.plaza_pm,
            StopKind::Hall => trips.hall_pm,
            StopKind::StreetEnd => 1_000 - trips.plaza_pm - trips.hall_pm,
        };
        let same_kind = self.streets.stops.iter();
        let same_kind = same_kind.filter(|other| other.kind == stop.kind).count();
        f32::from(kind_pm) / same_kind as f32
    }

    /// One of the stops, each drawn as often as its weight says.
    fn choose_stop(&self, draw: Draw, weight: impl Fn(Stop) -> f32) -> usize {
        let weights: Vec<f32> = self
            .streets
            .stops
            .iter()
            .map(|&stop| weight(stop))
            .collect();
        let mut left = draw.unit() * weights.iter().sum::<f32>();
        for (stop, &weight) in weights.iter().enumerate() {
            if left < weight {
                return stop;
            }
            left -= weight;
        }
        // Rounding may leave a sliver past the last weight.
        weights
            .iter()
            .rposition(|&weight| weight > 0.0)
            .expect("a trip has somewhere to go")
    }
}

/// A walk of the party's front row between two waits. Times are from the trip's start.
struct Stage {
    starts_s: f32,
    ends_s: f32,
    from_m: f32,
    to_m: f32,
    /// When each companion gets there; the party waits for the last.
    arrives_s: Vec<f32>,
}

impl Stage {
    /// When each companion, at its own pace on each stage, is as far along the route as `along_m`
    /// gives for it.
    fn when_each_reaches(
        stages: &[Self],
        slots: &[Slot],
        along_m: impl Iterator<Item = f32>,
    ) -> Vec<f32> {
        let in_file = along_m.zip(slots).enumerate();
        in_file
            .map(|(seat, (along_m, slot))| Self::reaches_s(stages, seat, along_m + slot.back_m))
            .collect()
    }

    /// When the companion in `seat` has its own front row `front_m` along the route.
    fn reaches_s(stages: &[Self], seat: usize, front_m: f32) -> f32 {
        let index = stages.partition_point(|stage| stage.to_m < front_m);
        // The last stage, should rounding leave `front_m` a hair past its end.
        let stage = &stages[index.min(stages.len() - 1)];
        let walked = (front_m - stage.from_m) / (stage.to_m - stage.from_m);
        stage.starts_s + walked * (stage.arrives_s[seat] - stage.starts_s)
    }
}

/// A companion's way through one trip: from its seat at the stop it leaves onto its place in the
/// file, along the route, and off it to its seat at the next stop. Lengths along it are measured on
/// the route, so the way onto the file lies before 0 and the way off it past the route's end.
struct Way {
    /// Its seat at the stop it leaves, and where it joins the file.
    onto_file: [Point; 2],
    /// How far right of the route's middle line it walks in the file.
    right_m: f32,
    /// Where it leaves the file, and its seat at the next stop.
    off_file: [Point; 2],
}

impl Way {
    fn new(route: &Route, right_m: f32, [seat_left, seat_next]: [Point; 2]) -> Self {
        let (joins, _) = route.at(0.0, right_m);
        let (leaves, _) = route.at(route.length_m(), right_m);
        Self {
            onto_file: [seat_left, joins],
            right_m,
            off_file: [leaves, seat_next],
        }
    }

    /// How far along the route the companion is as it leaves its seat: before the route's start.
    fn leaves_seat_m(&self) -> f32 {
        -distance(self.onto_file[0], self.onto_file[1])
    }

    /// How far along the route the companion is as it reaches its seat at the next stop.
    fn seated_m(&self, route: &Route) -> f32 {
        route.length_m() + distance(self.off_file[0], self.off_file[1])
    }

    /// Where the companion is `along_m` along the route, and the way it faces there. Before it
    /// leaves its seat it stands on it, and once at its next seat it stays there.
    fn at(&self, route: &Route, along_m: f32) -> (Point, Point) {
        let (on_route, way_ahead) = route.at(along_m, self.right_m);
        let past_end_m = along_m - route.length_m();
        let (leg, walked_m) = if along_m < 0.0 {
            (self.onto_file, along_m - self.leaves_seat_m())
        } else if past_end_m > 0.0 {
            (self.off_file, past_end_m)
        } else {
            return (on_route, way_ahead);
        };
        let facing = heading(leg[0], leg[1]).unwrap_or(way_ahead);
        (on_leg(leg, walked_m), facing)
    }
}

/// The point `walked_m` along `leg`, kept between its ends.
fn on_leg([from, to]: [Point; 2], walked_m: f32) -> Point {
    let length_m = distance(from, to);
    if length_m <= f32::EPSILON {
        return to;
    }
    between(from, to, (walked_m / length_m).clamp(0.0, 1.0))
}

/// How far along the route the front row is as the file sets off with every companion still on
/// its seat, once the last has left its seat, and once the last is on its seat at the next stop.
struct FrontAt {
    sets_off_m: f32,
    all_left_m: f32,
    gathered_m: f32,
}

impl FrontAt {
    fn of(route: &Route, ways: &[Way], slots: &[Slot]) -> Self {
        let in_file = || ways.iter().zip(slots);
        let leaving = || in_file().map(|(way, slot)| way.leaves_seat_m() + slot.back_m);
        let seated = in_file().map(|(way, slot)| way.seated_m(route) + slot.back_m);
        Self {
            sets_off_m: leaving().fold(f32::INFINITY, f32::min),
            all_left_m: leaving().fold(f32::NEG_INFINITY, f32::max),
            gathered_m: seated.fold(f32::NEG_INFINITY, f32::max),
        }
    }
}

/// One trip: the party leaves its seats row by row, walks its route in stages, takes its seats at
/// the next stop row by row and stays a while. Times are from `departs_s`, which is on the walk
/// clock.
struct Trip {
    number: u64,
    departs_s: f32,
    /// An index into `Streets::stops`.
    destination: usize,
    centre: Point,
    route: Route,
    slots: Vec<Slot>,
    ways: Vec<Way>,
    stages: Vec<Stage>,
    /// When each companion leaves its seat, and when it is on its seat at the next stop.
    leaves_s: Vec<f32>,
    seated_s: Vec<f32>,
    /// When the last companion is on its seat.
    closed_s: f32,
    activity: Activity,
    ends_s: f32,
    /// Whether the players run round clockwise, seen from above.
    chases_clockwise: bool,
}

/// Where a walker is and what it does there. Times are from the trip's start.
struct Pose {
    at: Point,
    facing: Point,
    activity: Activity,
    speed_m_s: f32,
    starts_s: f32,
    ends_s: f32,
}

/// Where a walker is on the map, the way it faces there and what it does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    pub at: Point,
    pub facing: Point,
    pub state: LifeState,
}

/// A person or a dog in a party.
struct Companion {
    reach_m: f32,
    plays: bool,
}

/// Those who travel together, or someone alone: people first, then dogs.
struct Band {
    companions: Vec<Companion>,
    people: usize,
    draw: Draw,
    /// Their own spot in the plaza.
    spot: Point,
    ring: Ring,
}

impl Band {
    fn of(walkers: &[&Walker], spot: Point, ring_room_m: f32) -> Self {
        let draw = match walkers[0].group {
            Some(group) => Draw::of(Topic::Group).nth(group.0.into()),
            None => Draw::of(Topic::Solo).nth(walkers[0].id.0.into()),
        };
        let companions: Vec<Companion> = walkers
            .iter()
            .map(|walker| Companion {
                reach_m: walker.reach_m(),
                plays: walker.role != Role::Adult,
            })
            .collect();
        let reaches_m: Vec<f32> = companions.iter().map(|one| one.reach_m).collect();
        Self {
            people: walkers
                .iter()
                .filter(|walker| walker.role != Role::Dog)
                .count(),
            ring: Ring::round(
                &reaches_m,
                draw.on(Topic::RingTurn).unit() * TAU,
                ring_room_m,
            ),
            companions,
            draw,
            spot,
        }
    }
}

struct Party {
    band: Band,
    trip: Trip,
}

impl Party {
    /// The party already on its way at 0 on the walk clock, somewhere in its first trip.
    fn new(town: &Town, band: Band) -> Self {
        let home = town.choose_stop(band.draw.on(Topic::Home), |stop| town.pull(stop));
        let mut trip = Planner { town, band: &band }.plan(0, home, 0.0);
        trip.departs_s = -trip.ends_s * band.draw.on(Topic::HeadStart).unit();
        Self { band, trip }
    }

    /// Plans trips until one is under way at `clock_s`.
    fn advance(&mut self, town: &Town, clock_s: f32) {
        loop {
            let over_s = self.trip.departs_s + self.trip.ends_s;
            if clock_s < over_s {
                return;
            }
            let planner = Planner {
                town,
                band: &self.band,
            };
            self.trip = planner.plan(self.trip.number + 1, self.trip.destination, over_s);
        }
    }

    fn moment(&self, town: &Town, seat: usize, clock_s: f32) -> Moment {
        let trip = &self.trip;
        let pose = self.pose(town, seat, clock_s - trip.departs_s);
        let lasts_s = pose.ends_s - pose.starts_s;
        let passed_s = clock_s - trip.departs_s - pose.starts_s;
        Moment {
            at: pose.at,
            facing: pose.facing,
            state: LifeState {
                activity: pose.activity,
                phase: (passed_s / lasts_s).clamp(0.0, 1.0),
                speed_mps: pose.speed_m_s,
                talk: self.talk(&town.rules.talk, seat, clock_s),
                side: trip.slots[seat].side,
                started_s: trip.departs_s + pose.starts_s,
                ends_s: trip.departs_s + pose.ends_s,
            },
        }
    }

    fn pose(&self, town: &Town, seat: usize, at_s: f32) -> Pose {
        let trip = &self.trip;
        if let Some(stage) = trip.stages.iter().find(|stage| at_s < stage.ends_s) {
            return self.stage_pose(stage, seat, at_s);
        }
        if trip.activity == Activity::Play && self.band.companions[seat].plays {
            return self.play_pose(town, seat, at_s);
        }
        self.standing_pose(seat)
    }

    fn stage_pose(&self, stage: &Stage, seat: usize, at_s: f32) -> Pose {
        let trip = &self.trip;
        let arrives_s = stage.arrives_s[seat];
        let pace_m_s = (stage.to_m - stage.from_m) / (arrives_s - stage.starts_s);
        let front_m = stage.from_m + pace_m_s * (at_s.min(arrives_s) - stage.starts_s);
        let along_m = front_m - trip.slots[seat].back_m;
        let (at, facing) = trip.ways[seat].at(&trip.route, along_m);
        let [leaves_s, seated_s] = [trip.leaves_s[seat], trip.seated_s[seat]];
        let (activity, speed_m_s, starts_s, ends_s) = if at_s < leaves_s {
            // On its seat until its row's turn to leave.
            (Activity::Wait, 0.0, 0.0, leaves_s)
        } else if at_s >= seated_s {
            (Activity::Wait, 0.0, seated_s, trip.closed_s)
        } else if at_s >= arrives_s {
            // Before a junction, until the last companion is there.
            (Activity::Wait, 0.0, arrives_s, stage.ends_s)
        } else {
            let walks_s = [stage.starts_s.max(leaves_s), arrives_s.min(seated_s)];
            (Activity::Walk, pace_m_s, walks_s[0], walks_s[1])
        };
        Pose {
            at,
            facing,
            activity,
            speed_m_s,
            starts_s,
            ends_s,
        }
    }

    /// In the ring, facing the companions. Someone alone faces the way they came.
    fn standing_pose(&self, seat: usize) -> Pose {
        let trip = &self.trip;
        let at = self.band.ring.seat_at(trip.centre, seat);
        let (_, way_ahead) = trip.route.at(trip.route.length_m(), 0.0);
        let activity = match trip.activity {
            Activity::Play => Activity::Stand,
            activity => activity,
        };
        Pose {
            at,
            facing: heading(at, trip.centre).unwrap_or(way_ahead),
            activity,
            speed_m_s: 0.0,
            starts_s: trip.closed_s,
            ends_s: trip.ends_s,
        }
    }

    /// The players run out from the ring to the play circle, chase each other round it in whole
    /// laps, and run back to their seats.
    fn play_pose(&self, town: &Town, seat: usize, at_s: f32) -> Pose {
        let trip = &self.trip;
        let lasts_s = trip.ends_s - trip.closed_s;
        let run_s = lasts_s * PLAY_RUN_SHARE;
        let chase_s = lasts_s - run_s * 2.0;
        let circle_m = town.rules.play_radius_m();
        let laps = (town.pace_m_s * chase_s / (TAU * circle_m))
            .floor()
            .max(1.0);
        let one_lap = if trip.chases_clockwise { TAU } else { -TAU };
        let turn = one_lap * laps;

        let played_s = at_s - trip.closed_s;
        let out = (played_s / run_s).min((lasts_s - played_s) / run_s);
        let chased = ((played_s - run_s) / chase_s).clamp(0.0, 1.0);
        let radius_m =
            self.band.ring.radius_m + (circle_m - self.band.ring.radius_m) * out.clamp(0.0, 1.0);
        let angle = self.band.ring.angle(seat) + turn * chased;
        let outward = around([0.0, 0.0], 1.0, angle);
        let (facing, speed_m_s) = if out < 1.0 {
            let is_running_out = played_s < run_s;
            let speed_m_s = (circle_m - self.band.ring.radius_m).abs() / run_s;
            let facing = if is_running_out {
                outward
            } else {
                outward.map(|part| -part)
            };
            (facing, speed_m_s)
        } else {
            let [east, south] = outward.map(|part| part * turn.signum());
            ([-south, east], turn.abs() * circle_m / chase_s)
        };
        Pose {
            at: around(trip.centre, radius_m, angle),
            facing,
            activity: Activity::Play,
            speed_m_s,
            starts_s: trip.closed_s,
            ends_s: trip.ends_s,
        }
    }

    /// Dogs, players and people alone say nothing; someone alone who greets takes turns with
    /// whoever they met.
    fn talk(&self, rules: &TalkRules, seat: usize, clock_s: f32) -> Talk {
        let trip = &self.trip;
        let is_there = clock_s - trip.departs_s >= trip.closed_s;
        let is_playing = |seat: usize| {
            is_there && trip.activity == Activity::Play && self.band.companions[seat].plays
        };
        let greets = is_there && trip.activity == Activity::Greet;
        let talkers = if self.band.people == 1 && greets {
            2
        } else {
            self.band.people
        };
        if talkers == 1 || seat >= self.band.people || is_playing(seat) {
            return Talk::Silent;
        }
        match speaker(self.band.draw.on(Topic::Talk), rules, talkers, clock_s) {
            Some(speaking) if speaking == seat => Talk::Speaker,
            Some(speaking) if speaking >= self.band.people || !is_playing(speaking) => {
                Talk::Listener
            }
            _ => Talk::Silent,
        }
    }
}

/// Who of `talkers` has the word at `clock_s`, if anyone. Turns come at a pace of the group's own,
/// each with a quiet gap after it, and no one has two in a row: even turns go to one half of the
/// talkers and odd turns to the other.
fn speaker(talk: Draw, rules: &TalkRules, talkers: usize, clock_s: f32) -> Option<usize> {
    let every_s = f32::from(rules.turn_s[1]) + talk.on(Topic::Gap).within(rules.gap_s);
    let since_start_s = clock_s + talk.unit() * every_s;
    let turn = (since_start_s / every_s).floor();
    let draw = talk.nth(turn as u64);
    let is_silent = draw.on(Topic::Silence).chance(rules.silence_pm)
        || since_start_s - turn * every_s >= draw.within(rules.turn_s);
    if is_silent {
        return None;
    }
    let first_half = talkers.div_ceil(2);
    let draw = draw.on(Topic::Speaker);
    Some(if (turn as u64).is_multiple_of(2) {
        draw.below(first_half)
    } else {
        first_half + draw.below(talkers - first_half)
    })
}

/// Draws a band's trips.
struct Planner<'a> {
    town: &'a Town,
    band: &'a Band,
}

impl Planner<'_> {
    /// Trip `number`, from the stop `from` at `departs_s` on the walk clock.
    fn plan(&self, number: u64, from: usize, departs_s: f32) -> Trip {
        let draw = self.band.draw.on(Topic::Trip).nth(number);
        let (destination, route, junctions_m) = self.route(draw, from);
        let slots = self.slots(draw);
        let centre = self.standing_point(destination);

        let ways = self.ways(&route, &slots, [self.standing_point(from), centre]);
        let front = FrontAt::of(&route, &ways, &slots);
        let stages = self.stages(draw, &junctions_m, &front);
        let leaves = ways.iter().map(Way::leaves_seat_m);
        let leaves_s = Stage::when_each_reaches(&stages, &slots, leaves);
        let seated = ways.iter().map(|way| way.seated_m(&route));
        let seated_s = Stage::when_each_reaches(&stages, &slots, seated);
        let closed_s = stages[stages.len() - 1].ends_s;
        let (activity, dwell_s) = self.dwell(draw, destination);
        Trip {
            number,
            departs_s,
            destination,
            centre,
            route,
            slots,
            ways,
            stages,
            leaves_s,
            seated_s,
            closed_s,
            activity,
            ends_s: closed_s + dwell_s,
            chases_clockwise: draw.on(Topic::Chase).chance(500),
        }
    }

    /// Each companion's way from its seat in the ring round `rings[0]` to its seat in the ring
    /// round `rings[1]`. It waits on its own seat until its row's turn to leave and goes to its own
    /// seat when it gets there, so no two stand on one point and no one cuts a corner of the route
    /// to their place in the file, however long the file.
    fn ways(&self, route: &Route, slots: &[Slot], rings: [Point; 2]) -> Vec<Way> {
        let seats = |seat: usize| rings.map(|middle| self.band.ring.seat_at(middle, seat));
        let in_file = slots.iter().enumerate();
        in_file
            .map(|(seat, slot)| Way::new(route, slot.right_m, seats(seat)))
            .collect()
    }

    /// Where the party's ring stands at a stop.
    fn standing_point(&self, stop: usize) -> Point {
        let stop = self.town.streets.stops[stop];
        match stop.kind {
            StopKind::Plaza => self.band.spot,
            StopKind::StreetEnd | StopKind::Hall => self.town.streets.nodes[stop.node],
        }
    }

    /// A stop to go to, the nearer the likelier, the way there, and how far along it the party
    /// crosses each junction.
    fn route(&self, draw: Draw, from: usize) -> (usize, Route, Vec<f32>) {
        let town = self.town;
        let streets = &town.streets;
        let detour = f32::from(town.rules.trips.detour_pm) / 1_000.0;
        let origin = streets.stops[from].node;
        let ways = streets.ways_from(origin, |lane| {
            let seems_longer = detour * draw.on(Topic::Detour).nth(lane as u64).unit();
            streets.lanes[lane].length_m() * (1.0 + seems_longer)
        });
        let destination = town.choose_stop(draw.on(Topic::Destination), |stop| {
            if stop.node == origin {
                0.0
            } else {
                town.pull(stop) / ways.cost[stop.node]
            }
        });

        let mut points = vec![self.standing_point(from)];
        let mut reached_m = distance(points[0], streets.nodes[origin]);
        let mut junctions_m = Vec::new();
        for (path, node) in streets.paths_to(&ways, streets.stops[destination].node) {
            reached_m += path_length_m(&path);
            points.extend(path);
            if streets.is_junction(node) {
                junctions_m.push(reached_m);
            }
        }
        points.push(self.standing_point(destination));
        (destination, Route::through(points), junctions_m)
    }

    /// Each companion's place in this trip's rows. The people start from a different companion each
    /// time, and the dogs come last.
    fn slots(&self, draw: Draw) -> Vec<Slot> {
        let first = draw.on(Topic::Order).below(self.band.people);
        let seats = (first..self.band.people)
            .chain(0..first)
            .chain(self.band.people..self.band.companions.len());
        let in_rows: Vec<usize> = seats.collect();
        let reaches_m: Vec<f32> = in_rows
            .iter()
            .map(|&seat| self.band.companions[seat].reach_m)
            .collect();
        let abreast = MAX_ABREAST - draw.on(Topic::Abreast).below(2);
        let lane_m = self.town.streets.half_width_m;
        let rows = formation(&reaches_m, lane_m, abreast, self.town.rules.lag_m());
        let mut slots: Vec<(usize, Slot)> = in_rows.into_iter().zip(rows).collect();
        slots.sort_by_key(|&(seat, _)| seat);
        slots.into_iter().map(|(_, slot)| slot).collect()
    }

    /// The walks of the front row between waits, from the seats to the seats. A party of two or
    /// more waits before each junction, in its own lane, once all of it is on its way.
    fn stages(&self, draw: Draw, junctions_m: &[f32], front: &FrontAt) -> Vec<Stage> {
        let mut stages = Vec::new();
        let (mut starts_s, mut from_m) = (0.0, front.sets_off_m);
        if self.band.companions.len() > 1 {
            for junction_m in junctions_m {
                let to_m = junction_m - self.town.streets.half_width_m;
                let on_its_way_m = to_m - from_m.max(front.all_left_m);
                if on_its_way_m < MIN_STAGE_M || front.gathered_m - to_m < MIN_STAGE_M {
                    continue;
                }
                let mut stage = self.stage(draw, stages.len(), starts_s, [from_m, to_m]);
                let pause = draw.on(Topic::Pause).nth(stages.len() as u64);
                stage.ends_s += pause.within(self.town.rules.trips.pause_s);
                (starts_s, from_m) = (stage.ends_s, to_m);
                stages.push(stage);
            }
        }
        stages.push(self.stage(draw, stages.len(), starts_s, [from_m, front.gathered_m]));
        stages
    }

    /// A walk that ends as the last companion arrives. Each falls behind by a different length.
    fn stage(&self, draw: Draw, index: usize, starts_s: f32, [from_m, to_m]: [f32; 2]) -> Stage {
        let length_m = to_m - from_m;
        let lags = draw.on(Topic::Lag).nth(index as u64);
        let arrives_s: Vec<f32> = (0..self.band.companions.len())
            .map(|seat| {
                let lag_m = if self.band.companions.len() > 1 {
                    lags.nth(seat as u64).unit() * self.town.rules.lag_m()
                } else {
                    0.0
                };
                let lag_share = (lag_m / length_m).min(MAX_LAG_SHARE);
                starts_s + length_m / (self.town.pace_m_s * (1.0 - lag_share))
            })
            .collect();
        Stage {
            starts_s,
            ends_s: arrives_s.iter().copied().fold(starts_s, f32::max),
            from_m,
            to_m,
            arrives_s,
        }
    }

    /// What the party does once it is there, and for how long.
    fn dwell(&self, draw: Draw, destination: usize) -> (Activity, f32) {
        let rules = &self.town.rules.activities;
        let may_play = self.town.streets.stops[destination].kind == StopKind::Plaza
            && self.band.companions.iter().any(|companion| companion.plays);
        let (activity, range_s) = if may_play && draw.on(Topic::Play).chance(rules.play_pm) {
            (Activity::Play, rules.play_s)
        } else if draw.on(Topic::Greet).chance(rules.greet_pm) {
            (Activity::Greet, rules.greet_s)
        } else {
            (Activity::Stand, rules.stand_s)
        };
        (activity, draw.on(Topic::Dwell).within(range_s))
    }
}

/// How many walkers of each kind the streets have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Headcount {
    pub people: usize,
    pub dogs: usize,
    pub groups: usize,
}

/// Everyone on the streets for one Home visit.
#[derive(Resource)]
pub struct StreetLife {
    town: Town,
    residents: Vec<Resident>,
    parties: Vec<Party>,
    /// Each resident's party and its place among the companions.
    seats: Vec<(usize, usize)>,
}

impl StreetLife {
    /// The streets at 0 on the walk clock.
    pub fn of(table: &TableLayout) -> Self {
        let town = Town::of(table);
        // Every party needs a plaza spot, even if its first trip ends elsewhere.
        if town.spots.is_empty() {
            return Self {
                town,
                residents: Vec::new(),
                parties: Vec::new(),
                seats: Vec::new(),
            };
        }
        let WalkerRules { count, life, .. } = &table.walkers;
        let (residents, lists) = Census::take(*count, life).into_town(life);
        let mut seats = vec![(0, 0); residents.len()];
        let mut parties = Vec::with_capacity(lists.len());
        for (index, list) in lists.iter().enumerate() {
            let members: Vec<usize> = list.people.iter().chain(&list.dogs).copied().collect();
            for (seat, &member) in members.iter().enumerate() {
                seats[member] = (index, seat);
            }
            let walkers: Vec<&Walker> = members
                .iter()
                .map(|&member| &residents[member].walker)
                .collect();
            let spot = town.spots[index % town.spots.len()];
            let band = Band::of(&walkers, spot, town.rules.ring_room_m());
            parties.push(Party::new(&town, band));
        }
        Self {
            town,
            residents,
            parties,
            seats,
        }
    }

    /// The walkers in order of their ids: the people, then the dogs.
    pub fn walkers(&self) -> impl Iterator<Item = &Walker> {
        self.residents.iter().map(|resident| &resident.walker)
    }

    pub fn headcount(&self) -> Headcount {
        let dogs = self
            .walkers()
            .filter(|walker| walker.role == Role::Dog)
            .count();
        Headcount {
            people: self.residents.len() - dogs,
            dogs,
            groups: self
                .parties
                .iter()
                .filter(|party| party.band.people > 1)
                .count(),
        }
    }

    /// Brings every party to the trip it is on at `clock_s`, which never runs back.
    pub fn advance(&mut self, clock_s: f32) {
        for party in &mut self.parties {
            party.advance(&self.town, clock_s);
        }
    }

    /// Where `walker` is at `clock_s`, to which the streets have advanced.
    pub fn moment(&self, walker: WalkerId, clock_s: f32) -> Moment {
        let (party, seat) = self.seats[usize::from(walker.0)];
        self.parties[party].moment(&self.town, seat, clock_s)
    }

    /// Whether `walker` is among the first `shown` people, or is the dog of one who is.
    pub fn is_among(&self, walker: WalkerId, shown: u16) -> bool {
        self.residents[usize::from(walker.0)].shows_with < usize::from(shown)
    }

    /// How high the ground is at `at`, from the deck at 0 to the stair strips' top at 1.
    pub fn strip_rise(&self, at: Point) -> f32 {
        self.town.streets.strip_rise(at)
    }
}

/// Every interior fixture point is a required junction candidate. Measure the
/// front row's limits from the fixture and seat geometry, before looking at stages.
#[cfg(test)]
fn expected_pauses_m(
    points: &[Point],
    route: &Route,
    ring: &Ring,
    slots: &[Slot],
    half_width_m: f32,
) -> Vec<f32> {
    assert!(slots.len() > 1);
    let mut all_left = f32::NEG_INFINITY;
    let mut gathered = f32::NEG_INFINITY;
    for (seat, slot) in slots.iter().enumerate() {
        let start = ring.seat_at(points[0], seat);
        let end = ring.seat_at(*points.last().unwrap(), seat);
        let join = route.at(0.0, slot.right_m).0;
        let exit = route.at(route.length_m(), slot.right_m).0;
        all_left = all_left.max(slot.back_m - distance(start, join));
        gathered = gathered.max(route.length_m() + distance(exit, end) + slot.back_m);
    }

    // Leave a full walk after the last departure or accepted pause, and
    // another before the last companion reaches the destination ring.
    let mut earliest = all_left + MIN_STAGE_M;
    let latest = gathered - MIN_STAGE_M;
    let mut pauses = Vec::new();
    for i in 1..points.len() - 1 {
        let stop = path_length_m(&points[..=i]) - half_width_m;
        if (earliest..=latest).contains(&stop) {
            pauses.push(stop);
            earliest = stop + MIN_STAGE_M;
        }
    }
    pauses
}

/// Exercise an owned candidate without using the live street or plaza selection.
#[cfg(test)]
pub(in crate::home) fn check_party_schedule(
    table: &TableLayout,
    streets: Streets,
    path: &[Point],
    required_pauses_m: [&[f32]; 2],
    supported: impl Fn(Point) -> bool,
) {
    let town = Town {
        streets,
        spots: Vec::new(),
        rules: table.walkers.life.clone(),
        pace_m_s: table.walkers.speed_m_s(),
    };
    let stops = &town.streets.stops;
    assert_eq!(stops.len(), 2);
    assert!(stops.iter().all(|stop| stop.kind == StopKind::StreetEnd));
    let (residents, lists) = Census::take(table.walkers.count, &town.rules).into_town(&town.rules);
    let list = lists
        .iter()
        .find(|list| !list.dogs.is_empty())
        .expect("a household walking its dog");
    let walkers: Vec<_> = list
        .people
        .iter()
        .chain(&list.dogs)
        .map(|&i| &residents[i].walker)
        .collect();
    assert!(walkers.iter().any(|w| w.role != Role::Dog));
    assert!(walkers.iter().any(|w| w.role == Role::Dog));

    let mut points = path.to_vec();
    for (from, stop) in stops.iter().enumerate() {
        assert_eq!(town.streets.nodes[stop.node], points[0]);
        // The plaza spot is unused. Zero departure keeps boundary clocks exact.
        let band = Band::of(&walkers, points[0], town.rules.ring_room_m());
        let trip = Planner {
            town: &town,
            band: &band,
        }
        .plan(0, from, 0.0);
        assert_eq!(trip.destination, 1 - from);
        assert_eq!(trip.centre, *points.last().unwrap());
        let expected = Route::through(points.clone());
        let pauses = expected_pauses_m(
            &points,
            &expected,
            &band.ring,
            &trip.slots,
            town.streets.half_width_m,
        );
        assert!(!pauses.is_empty(), "no eligible junction from {from}");
        assert_eq!(
            pauses.as_slice(),
            required_pauses_m[from],
            "eligibility from {from}"
        );
        let actual: Vec<_> = trip.stages.windows(2).map(|pair| pair[0].to_m).collect();
        assert_eq!(
            actual, pauses,
            "junction pauses from {from}: expected {pauses:?}, got {actual:?}"
        );
        assert!(matches!(trip.activity, Activity::Stand | Activity::Greet));
        let party = Party { band, trip };
        for seat in 0..walkers.len() {
            party.check_schedule(&town, seat, &points, &expected, &supported);
        }
        points.reverse();
    }
}

#[cfg(test)]
impl Party {
    fn check_schedule(
        &self,
        town: &Town,
        seat: usize,
        points: &[Point],
        expected: &Route,
        supported: &impl Fn(Point) -> bool,
    ) {
        let trip = &self.trip;
        let slot = &trip.slots[seat];
        assert!(slot.right_m > 0.0 && slot.right_m <= town.streets.half_width_m);
        let sample = |clock| {
            let m = self.moment(town, seat, clock);
            assert!(supported(m.at), "seat {seat} at {clock}: {m:?}");
            m
        };
        // Converting an individual distance to a clock and back rounds in f32.
        let near = |at, target| {
            assert!(
                distance(at, target) < 0.001,
                "seat {seat}: {at:?} vs {target:?}"
            );
        };
        let origin = self.band.ring.seat_at(points[0], seat);
        let departure = sample(0.0);
        near(departure.at, origin);
        if trip.leaves_s[seat] > 0.0 {
            assert_eq!(departure.state.activity, Activity::Wait);
            assert_eq!(departure.state.speed_mps, 0.0);
        }
        let leaving = sample(trip.leaves_s[seat]);
        near(leaving.at, origin);
        assert_eq!(leaving.state.activity, Activity::Walk);

        for pair in trip.stages.windows(2) {
            let [stage, next] = [&pair[0], &pair[1]];
            assert_eq!(stage.ends_s, next.starts_s);
            let last = stage.arrives_s.iter().copied().fold(0.0, f32::max);
            assert!(last < stage.ends_s);
            let arrives = stage.arrives_s[seat];
            let wait = sample(arrives);
            let middle = sample(last.midpoint(stage.ends_s));
            let along = stage.to_m - slot.back_m;
            let target = expected.at(along, slot.right_m).0;
            near(wait.at, target);
            assert_eq!(wait.at, middle.at);
            for m in [wait, middle] {
                assert_eq!(m.state.activity, Activity::Wait);
                assert_eq!(m.state.speed_mps, 0.0);
                assert_eq!(m.state.started_s, arrives);
                assert_eq!(m.state.ends_s, stage.ends_s);
            }
            // Stages are half-open. At the end the next walk owns the pose.
            let resumed = sample(stage.ends_s);
            near(resumed.at, target);
            assert_eq!(resumed.state.activity, Activity::Walk);
            assert_eq!(resumed.state.started_s, stage.ends_s);
            assert!(resumed.state.speed_mps > 0.0);
        }

        // Straddle each join to witness the actual headings on both legs.
        // At the mitre itself rounding can put the facing on either leg.
        for i in 1..points.len() - 1 {
            let join = path_length_m(&points[..=i]);
            for along in [join - 1.0, join, join + 1.0] {
                let clock = Stage::reaches_s(&trip.stages, seat, along + slot.back_m);
                let m = sample(clock);
                let (at, facing) = expected.at(along, slot.right_m);
                near(m.at, at);
                if along != join {
                    assert_eq!(m.facing, facing);
                }
            }
        }

        let destination = self.band.ring.seat_at(trip.centre, seat);
        let final_stage = trip.stages.last().unwrap();
        assert_eq!(final_stage.ends_s, trip.closed_s);
        near(sample(final_stage.arrives_s[seat]).at, destination);
        let seated = sample(trip.seated_s[seat]);
        near(seated.at, destination);
        if trip.seated_s[seat] < trip.closed_s {
            assert_eq!(seated.state.activity, Activity::Wait);
            assert_eq!(seated.state.speed_mps, 0.0);
        }
        for clock in [trip.closed_s, trip.closed_s.midpoint(trip.ends_s)] {
            let m = sample(clock);
            assert_eq!(m.at, destination);
            assert_eq!(m.state.activity, trip.activity);
            assert_eq!(m.state.started_s, trip.closed_s);
            assert_eq!(m.state.ends_s, trip.ends_s);
            assert_eq!(m.state.speed_mps, 0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::home::{
        crowd::{Block, CLEARANCE_M, off_path_m},
        layout::{Place, builtin_table},
    };

    /// The Home walk clock through the first five minutes of a visit, twice a second.
    fn five_minutes() -> impl Iterator<Item = f32> {
        (0..600_u16).map(|half_second| f32::from(half_second) * 0.5)
    }

    fn life() -> StreetLife {
        StreetLife::of(&builtin_table())
    }

    fn ids(life: &StreetLife) -> Vec<WalkerId> {
        life.walkers().map(|walker| walker.id).collect()
    }

    fn moments(life: &StreetLife, clock_s: f32) -> Vec<Moment> {
        ids(life)
            .into_iter()
            .map(|id| life.moment(id, clock_s))
            .collect()
    }

    /// Each party's moments, people first, with the party.
    fn party_moments(life: &StreetLife, clock_s: f32) -> Vec<(&Party, Vec<Moment>)> {
        life.parties
            .iter()
            .map(|party| {
                let seats = 0..party.band.companions.len();
                let moments = seats.map(|seat| party.moment(&life.town, seat, clock_s));
                (party, moments.collect())
            })
            .collect()
    }

    fn is_speaking(moment: &Moment) -> bool {
        moment.state.talk == Talk::Speaker
    }

    /// The builtin rules with every person and dog at true size.
    fn true_size_rules() -> LifeRules {
        LifeRules {
            people_scale: 1,
            ..builtin_table().walkers.life
        }
    }

    /// How long `party` is standing in one file: every body end to end, each with a lag behind it.
    fn single_file_m(party: &Party, lag_m: f32) -> f32 {
        let companions = party.band.companions.iter();
        companions
            .map(|companion| companion.reach_m * 2.0 + lag_m + SHOULDER_GAP_M)
            .sum()
    }

    /// How much farther apart than along their route two companions of `party` can be. Each stands
    /// off the route's middle line by at most the larger of its ring's radius (on its seat or on
    /// the way between it and the file) and its file's distance at the route's sharpest corner,
    /// where the mitre spreads the file.
    fn off_middle_allowance_m(party: &Party) -> f32 {
        let trip = &party.trip;
        let file_m = trip
            .slots
            .iter()
            .map(|slot| slot.right_m)
            .fold(0.0, f32::max);
        let farthest_m = trip.route.farthest_off_middle_m(file_m);
        farthest_m.max(party.band.ring.radius_m) * 2.0
    }

    /// How many times the usual width a walker of `role` is drawn, at the narrowest and the widest:
    /// an adult's from the slim build's to the broad one's.
    fn breadth_range(role: Role, rules: &LifeRules) -> [f32; 2] {
        let builds = &rules.build_pm;
        let range_pm = match role {
            Role::Adult => [builds.slim[0], builds.broad[1]],
            Role::Child | Role::Dog => builds.usual,
        };
        range_pm.map(|pm| f32::from(pm) / 1_000.0)
    }

    #[test]
    fn a_walkers_height_and_build_are_the_same_every_visit_and_in_its_roles_ranges() {
        let rules = builtin_table().walkers.life;
        let heights = &rules.heights;
        let (first, second) = (life(), life());
        assert!(first.walkers().eq(second.walkers()));
        for walker in first.walkers() {
            let range_cm = match walker.role {
                Role::Adult => heights.adult_cm,
                Role::Child => heights.child_cm,
                Role::Dog => heights.dog_cm,
            };
            let [low_m, high_m] = range_cm.map(|cm| rules.drawn_m(f32::from(cm)));
            assert!((low_m..=high_m).contains(&walker.height_m), "{walker:?}");
            let [narrowest, widest] = breadth_range(walker.role, &rules);
            assert!((narrowest..=widest).contains(&walker.breadth), "{walker:?}");
            assert_eq!(walker.body.is_none(), walker.role == Role::Dog);
        }
        for role in [Role::Adult, Role::Child, Role::Dog] {
            assert!(first.walkers().any(|walker| walker.role == role));
        }
    }

    #[test]
    fn adults_spread_evenly_from_1_7_to_3_m_at_true_size() {
        let rules = true_size_rules();
        let adults: Vec<f32> = (0..10_000)
            .map(|id| walker_height_m(WalkerId(id), Role::Adult, &rules))
            .collect();
        // Owner 2026-12-18: "also various heights - 1.7 to 3m current scale".
        assert!(adults.iter().all(|height| (1.7..=3.0).contains(height)));
        for fifth in 0..5_u8 {
            let low_m = 1.7 + 0.26 * f32::from(fifth);
            let in_fifth = adults
                .iter()
                .filter(|&&height| (low_m..low_m + 0.26).contains(&height))
                .count();
            assert!(
                (1_800..2_200).contains(&in_fifth),
                "{in_fifth} from {low_m} m"
            );
        }
    }

    #[test]
    fn people_scale_draws_every_person_and_dog_four_times_their_true_height() {
        let (drawn, true_size) = (builtin_table().walkers.life, true_size_rules());
        assert_eq!(drawn.people_scale, 4); // owner, 2026-12-18
        for (id, role) in [(3, Role::Adult), (5, Role::Child), (8, Role::Dog)] {
            let id = WalkerId(id);
            let true_m = walker_height_m(id, role, &true_size);
            let drawn_m = walker_height_m(id, role, &drawn);
            assert!(
                (drawn_m - true_m * 4.0).abs() < 1e-4,
                "{role:?}: {drawn_m} m"
            );
        }
        let crew = WalkerId(250);
        let true_m = crew_member(crew, &true_size).height_m;
        assert!((crew_member(crew, &drawn).height_m - true_m * 4.0).abs() < 1e-4);
        assert!((1.7..=3.0).contains(&true_m), "{true_m}");
    }

    #[test]
    fn the_pace_and_the_lag_grow_with_the_people() {
        let mut rules = builtin_table().walkers;
        let drawn_pace_m_s = rules.speed_m_s();
        rules.life.people_scale = 1;
        assert!((rules.speed_m_s() - 1.4).abs() < 1e-6);
        assert!(
            (drawn_pace_m_s - 1.4 * 4.0).abs() < 1e-5,
            "{drawn_pace_m_s}"
        );
        assert!((life().town.rules.lag_m() - 0.6 * 4.0).abs() < 1e-5);
    }

    #[test]
    fn hall_crews_are_drawn_from_the_street_adults_range() {
        let rules = builtin_table().walkers.life;
        let [shortest_m, tallest_m] = rules
            .heights
            .adult_cm
            .map(|cm| rules.drawn_m(f32::from(cm)));
        let crews: Vec<f32> = (0..10_000)
            .map(|id| crew_member(WalkerId(id), &rules).height_m)
            .collect();
        assert!(
            crews
                .iter()
                .all(|height| (shortest_m..=tallest_m).contains(height))
        );
        let middle_m = (shortest_m + tallest_m) * 0.5;
        let short = crews.iter().filter(|&&height| height < middle_m).count();
        assert!((4_500..5_500).contains(&short), "{short}");
        // And of the street adults' builds, slim and broad among them.
        let breadths: Vec<f32> = (0..1_000)
            .map(|id| crew_member(WalkerId(id), &rules).breadth)
            .collect();
        let [usual_low, usual_high] = rules.build_pm.usual.map(|pm| f32::from(pm) / 1_000.0);
        assert!(breadths.iter().any(|&breadth| breadth < usual_low));
        assert!(breadths.iter().any(|&breadth| breadth > usual_high));
    }

    #[test]
    fn adults_builds_come_out_in_their_shares_and_children_and_dogs_are_of_the_usual_build() {
        // Owner 2026-12-18 15:40: "some of them should be more bulki /wide etc".
        let rules = builtin_table().walkers.life;
        let adults: Vec<Build> = (0..10_000)
            .map(|id| build_of(WalkerId(id), Role::Adult, &rules))
            .collect();
        for build in BUILDS {
            let share_pm = adults.iter().filter(|&&drawn| drawn == build).count() / 10;
            let expected_pm = usize::from(rules.build_share_pm.of(build));
            assert!(
                share_pm.abs_diff(expected_pm) <= 25,
                "{build:?}: {share_pm}"
            );
        }
        for id in (0..1_000).map(WalkerId) {
            assert_eq!(build_of(id, Role::Child, &rules), Build::Usual);
            assert_eq!(build_of(id, Role::Dog, &rules), Build::Usual);
        }
    }

    #[test]
    fn a_broad_person_is_wider_and_a_slim_one_narrower_than_a_usual_one_of_the_same_height() {
        let rules = builtin_table().walkers.life;
        let first_of = |build: Build| {
            (0..)
                .map(WalkerId)
                .find(|&id| build_of(id, Role::Adult, &rules) == build)
                .unwrap()
        };
        let [slim_m, usual_m, broad_m] = BUILDS.map(|build| {
            let breadth = walker_breadth(first_of(build), Role::Adult, &rules);
            let [low, high] = rules.build_pm.of(build).map(|pm| f32::from(pm) / 1_000.0);
            assert!((low..=high).contains(&breadth), "{build:?}: {breadth}");
            reach_m(Role::Adult, 8.0, breadth)
        });
        assert!(
            slim_m < usual_m && usual_m < broad_m,
            "{slim_m} {usual_m} {broad_m}"
        );
    }

    #[test]
    fn the_build_draws_come_after_every_other_so_no_other_draw_moved() {
        let earlier = [
            Topic::Household,
            Topic::Size,
            Topic::Children,
            Topic::Dog,
            Topic::Outing,
            Topic::Mixed,
            Topic::Height,
            Topic::Body,
            Topic::Gait,
            Topic::Solo,
            Topic::Group,
            Topic::Home,
            Topic::RingTurn,
            Topic::HeadStart,
            Topic::Trip,
            Topic::Destination,
            Topic::Detour,
            Topic::Order,
            Topic::Abreast,
            Topic::Lag,
            Topic::Pause,
            Topic::Play,
            Topic::Greet,
            Topic::Dwell,
            Topic::Chase,
            Topic::Talk,
            Topic::Gap,
            Topic::Silence,
            Topic::Speaker,
        ]
        .map(|topic| topic as u64);
        let numbers: Vec<u64> = (0..=6).chain(8..=29).collect();
        assert_eq!(earlier.to_vec(), numbers);
        assert_eq!([Topic::Build as u64, Topic::Breadth as u64], [30, 31]);

        // With every body of the usual width, each walker is the one drawn with the builds.
        let mut usual_only = builtin_table();
        usual_only.walkers.life.build_pm = Builds {
            slim: [1_000; 2],
            usual: [1_000; 2],
            broad: [1_000; 2],
        };
        let without_build = |walker: &Walker| Walker {
            breadth: 1.0,
            ..walker.clone()
        };
        let plain = StreetLife::of(&usual_only);
        assert!(
            life()
                .walkers()
                .map(without_build)
                .eq(plain.walkers().cloned())
        );
    }

    #[test]
    fn the_hall_loop_clears_the_broadest_tallest_adults_cloak() {
        let walkers = builtin_table().walkers;
        let rules = &walkers.life;
        let tallest_m = rules.drawn_m(f32::from(rules.heights.adult_cm[1]));
        let broadest = breadth_range(Role::Adult, rules)[1];
        let reach = reach_m(Role::Adult, tallest_m, broadest);
        assert!(reach < walkers.hall_loop_offset_m as f32, "{reach} m");
    }

    #[test]
    fn the_streets_have_200_people_and_count_their_dogs_apart() {
        let life = life();
        let headcount = life.headcount();
        assert_eq!(headcount.people, 200); // V2 L1529
        assert!(headcount.dogs > 0);
        assert_eq!(ids(&life).len(), 200 + headcount.dogs);
        assert!(
            ids(&life)
                .into_iter()
                .eq((0..).map(WalkerId).take(200 + headcount.dogs))
        );
        let dogs = life.walkers().skip(200);
        assert!(dogs.into_iter().all(|walker| walker.role == Role::Dog));
    }

    #[test]
    fn households_have_one_to_six_people_and_at_most_one_dog() {
        let life = life();
        let households: BTreeSet<HouseholdId> = life
            .walkers()
            .filter_map(|walker| walker.household)
            .collect();
        for household in households {
            let home: Vec<&Walker> = life
                .walkers()
                .filter(|walker| walker.household == Some(household))
                .collect();
            let dogs = home
                .iter()
                .filter(|walker| walker.role == Role::Dog)
                .count();
            assert!(dogs <= 1);
            assert!((1..=6).contains(&(home.len() - dogs)), "{household:?}");
            assert!(home.iter().any(|walker| walker.role == Role::Adult));
        }
    }

    #[test]
    fn groups_of_every_size_from_two_to_five_walk_and_no_child_walks_without_an_adult() {
        let life = life();
        let sizes: BTreeSet<usize> = life.parties.iter().map(|party| party.band.people).collect();
        assert!(sizes.into_iter().eq(1..=5));
        for party in 0..life.parties.len() {
            let members: Vec<&Walker> = life
                .walkers()
                .zip(&life.seats)
                .filter(|(_, (of, _))| *of == party)
                .map(|(walker, _)| walker)
                .collect();
            assert!(members.iter().any(|walker| walker.role == Role::Adult));
            let people = life.parties[party].band.people;
            assert_eq!(members[0].group.is_some(), people > 1);
            assert!(
                members
                    .iter()
                    .all(|walker| walker.group == members[0].group)
            );
            let strides: BTreeSet<u32> = members
                .iter()
                .map(|walker| walker.gait_offset.to_bits())
                .collect();
            assert_eq!(strides.len(), members.len(), "they walk in step");
        }
    }

    #[test]
    fn a_dog_shows_with_its_household_and_is_never_one_of_the_shown_people() {
        let life = life();
        for shown in [0, 40, 80, 200] {
            let people = life.walkers().take(200);
            let shown_people = people.filter(|walker| life.is_among(walker.id, shown));
            assert_eq!(shown_people.count(), usize::from(shown));
            for dog in life.walkers().skip(200) {
                let owner = life
                    .walkers()
                    .find(|walker| walker.household == dog.household)
                    .unwrap();
                assert_eq!(life.is_among(dog.id, shown), life.is_among(owner.id, shown));
            }
        }
    }

    #[test]
    fn companions_stay_together_through_a_trip_and_into_the_next() {
        let mut life = life();
        let lag_m = life.town.rules.lag_m();
        let mut trips = BTreeSet::new();
        for clock_s in five_minutes().map(|clock_s| clock_s * 2.0) {
            life.advance(clock_s);
            for (party, moments) in party_moments(&life, clock_s) {
                trips.insert(party.trip.number);
                // The streets are too narrow for drawn people to walk abreast, so a party walks in
                // one file and never stretches past it.
                let most_m = single_file_m(party, lag_m) + off_middle_allowance_m(party);
                for moment in &moments {
                    let apart_m = distance(moment.at, moments[0].at);
                    assert!(apart_m < most_m, "{apart_m} m apart at {clock_s}");
                }
            }
        }
        assert!(trips.len() > 2, "{trips:?}");
    }

    #[test]
    fn every_walker_keeps_to_the_lanes_or_the_plaza_and_out_of_the_places() {
        let table = builtin_table();
        let mut life = life();
        let plaza = &table.town_anchors.plaza;
        let blocks: Vec<Block> = table.places.iter().map(Block::under).collect();
        for clock_s in five_minutes() {
            life.advance(clock_s);
            for moment in moments(&life, clock_s) {
                let at = moment.at;
                // A lane's corner is farther from its middle line than its side is.
                let on_lane =
                    life.town.streets.off_lane_m(at) <= life.town.streets.half_width_m * 1.5;
                let in_plaza = distance(at, map_point(plaza.centre_m)) <= plaza.radius_m as f32;
                assert!(on_lane || in_plaza, "{at:?} at {clock_s}");
                assert!(blocks.iter().all(|block| !block.contains(at)), "{at:?}");
            }
        }
    }

    #[test]
    fn no_walker_jumps_between_two_moments() {
        let mut life = life();
        // A step of 0.2 m in a twentieth of a second at true size, and the pace grows with people.
        let most_m = 0.2 * life.town.rules.people_scale as f32;
        let mut before: Option<Vec<Moment>> = None;
        for clock_s in (0..12_000_u16).map(|tick| f32::from(tick) * 0.05) {
            life.advance(clock_s);
            let now = moments(&life, clock_s);
            for (was, is) in before.iter().flatten().zip(&now) {
                // An outer file walks its corner faster than the party's pace.
                assert!(distance(was.at, is.at) < most_m, "{was:?} then {is:?}");
            }
            before = Some(now);
        }
    }

    #[test]
    fn a_visit_replays_the_same_however_its_clock_is_cut() {
        let (mut at_one, mut at_three) = (life(), life());
        for step in 0..1_200_u16 {
            let clock_s = f32::from(step) * 0.25;
            at_one.advance(clock_s);
            if step % 3 == 0 {
                at_three.advance(clock_s);
                assert_eq!(moments(&at_one, clock_s), moments(&at_three, clock_s));
            }
        }
    }

    #[test]
    fn a_held_clock_holds_every_walker_and_lets_them_go_on_from_there() {
        let (mut held, mut running) = (life(), life());
        held.advance(90.0);
        let paused = moments(&held, 90.0);
        for _ in 0..20 {
            held.advance(90.0);
            assert_eq!(moments(&held, 90.0), paused);
        }
        for clock_s in [90.0, 91.0, 250.0] {
            held.advance(clock_s);
            running.advance(clock_s);
            assert_eq!(moments(&held, clock_s), moments(&running, clock_s));
        }
    }

    #[test]
    fn a_moment_lies_between_its_activitys_start_and_end() {
        let mut life = life();
        for clock_s in five_minutes() {
            life.advance(clock_s);
            for Moment { state, .. } in moments(&life, clock_s) {
                assert!((0.0..=1.0).contains(&state.phase), "{state:?}");
                assert!(state.started_s <= clock_s + 0.01, "{state:?} at {clock_s}");
                assert!(clock_s <= state.ends_s + 0.01, "{state:?} at {clock_s}");
                let moves = matches!(state.activity, Activity::Walk | Activity::Play);
                assert_eq!(state.speed_mps > 0.0, moves, "{state:?}");
            }
        }
    }

    #[test]
    fn parties_change_their_destinations_routes_and_stays() {
        let mut life = life();
        let mut kinds = BTreeSet::new();
        let mut stays = BTreeSet::new();
        let mut destinations = vec![BTreeSet::new(); life.parties.len()];
        for clock_s in five_minutes().map(|clock_s| clock_s * 4.0) {
            life.advance(clock_s);
            for (index, party) in life.parties.iter().enumerate() {
                let stop = life.town.streets.stops[party.trip.destination];
                kinds.insert(format!("{:?}", stop.kind));
                stays.insert((party.trip.ends_s - party.trip.closed_s) as u16);
                destinations[index].insert(party.trip.destination);
            }
        }
        assert_eq!(kinds.len(), 3, "{kinds:?}");
        assert!(stays.len() > 20, "{stays:?}");
        let roaming = destinations.iter().filter(|been| been.len() > 1).count();
        assert!(roaming * 10 > destinations.len() * 9, "{roaming}");
    }

    #[test]
    fn at_most_three_walk_abreast_and_fewer_where_the_lane_is_narrow() {
        let five = [0.48; 5];
        let rows = |lane_m, abreast| {
            let slots = formation(&five, lane_m, abreast, 0.6);
            let mut rows: Vec<u32> = slots.iter().map(|slot| slot.back_m.to_bits()).collect();
            rows.dedup();
            rows.iter()
                .map(|row| {
                    let in_row = slots.iter().filter(|slot| slot.back_m.to_bits() == *row);
                    in_row.count()
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(rows(3.0, MAX_ABREAST), [3, 2]);
        assert_eq!(rows(9.0, MAX_ABREAST), [3, 2]);
        assert_eq!(rows(3.0, 2), [2, 2, 1]);
        assert_eq!(rows(2.0, MAX_ABREAST), [2, 2, 1]);
        assert_eq!(rows(1.0, MAX_ABREAST), [1; 5]);
    }

    #[test]
    fn a_companions_side_is_where_it_walks() {
        let sides: Vec<Side> = formation(&[0.48; 5], 3.0, 3, 0.6)
            .iter()
            .map(|slot| slot.side)
            .collect();
        let expected = [
            Side::Left,
            Side::Right,
            Side::Right,
            Side::Behind,
            Side::Behind,
        ];
        assert_eq!(sides, expected);
        assert_eq!(formation(&[0.48], 3.0, 3, 0.6)[0].side, Side::Right);
    }

    /// The reaches of the bodies `rules` draw, builds included, from the largest of each kind to
    /// the smallest.
    fn reaches_m(rules: &LifeRules) -> [f32; 5] {
        let heights = &rules.heights;
        let drawn = |role: Role, cm: u16, breadth: f32| {
            reach_m(role, rules.drawn_m(f32::from(cm)), breadth)
        };
        let narrowest = |role: Role, cm: u16| {
            let [breadth, _] = breadth_range(role, rules);
            drawn(role, cm, breadth)
        };
        let widest = |role: Role, cm: u16| {
            let [_, breadth] = breadth_range(role, rules);
            drawn(role, cm, breadth)
        };
        [
            widest(Role::Adult, heights.adult_cm[1]),
            narrowest(Role::Child, heights.child_cm[0]),
            widest(Role::Dog, heights.dog_cm[1]),
            narrowest(Role::Adult, heights.adult_cm[0]),
            narrowest(Role::Dog, heights.dog_cm[0]),
        ]
    }

    /// The widest any body `rules` draw reaches from its middle.
    fn widest_reach_m(rules: &LifeRules) -> f32 {
        reaches_m(rules).into_iter().fold(0.0, f32::max)
    }

    /// A body's centre and its reach.
    type Placed = (Point, f32);

    /// Groups of two to five with the reaches `rules` draw meet groups of two to five coming the
    /// other way on every lane longer than 50 m. Every half metre of the way, `meet` sees the
    /// lane's middle line, the slots of the first group and where both groups' bodies are.
    fn oncoming_groups(
        rules: &LifeRules,
        mut meet: impl FnMut(&[Point], &[Slot], &[Placed], &[Placed]),
    ) {
        let streets = Streets::of(&builtin_table());
        let (reaches_m, lag_m) = (reaches_m(rules), rules.lag_m());
        let file =
            |reaches_m: &[f32]| formation(reaches_m, streets.half_width_m, MAX_ABREAST, lag_m);
        for lane in streets.lanes.iter().filter(|lane| lane.length_m() > 50.0) {
            let there = Route::through(lane.path.clone());
            let back = Route::through(lane.path.iter().rev().copied().collect());
            for (size, met_by) in (2..=5).flat_map(|size| (2..=5).map(move |other| (size, other))) {
                let (ours, theirs) = (&reaches_m[..size], &reaches_m[5 - met_by..]);
                let (our_slots, their_slots) = (file(ours), file(theirs));
                for step in 0..=(there.length_m() * 2.0) as u16 {
                    let front_m = f32::from(step) * 0.5;
                    let us = placed(&there, &our_slots, ours, front_m);
                    let them = placed(&back, &their_slots, theirs, front_m);
                    meet(&lane.path, &our_slots, &us, &them);
                }
            }
        }
    }

    /// Where the bodies in `slots` are with their front row `front_m` along `route`.
    fn placed(route: &Route, slots: &[Slot], reaches_m: &[f32], front_m: f32) -> Vec<Placed> {
        let at = |slot: &Slot| route.at(front_m - slot.back_m, slot.right_m).0;
        slots
            .iter()
            .map(at)
            .zip(reaches_m.iter().copied())
            .collect()
    }

    // The accepted overlap. Owner 2026-12-18 14:03, "ok lets make people taller x4": people are
    // drawn four times their true size and the city keeps its size. Until the owner decides
    // whether the streets and the stops widen, drawn bodies overlap one another and the buildings
    // by at most these worst cases, each worked out from the rules. The widest body is the tallest
    // adult of the broadest build, 12 m x 0.28 x 1.35 = 4.54 m from its middle.
    // - Oncoming files on a street walk their lane centres 3 m apart, so two bodies overlap by up
    //   to 2 x 4.54 - 3 = 6.1 m, and a cloak reaches 4.54 - 3.5 = 1.0 m into a building face 3.5 m
    //   from the street's middle.
    // - Seats at a stop: a ring keeps within 2 m of its middle, so in a party of ten (five people,
    //   each with their household's dog) the nearest seats are 2 x 2 m x sin(18 deg) = 1.24 m apart
    //   and two of the widest bodies overlap by up to 9.07 - 1.24 = 7.8 m.
    // - A cloak into a building face at a street end: the stop stands half a street and its
    //   clearance, 3.5 m, from every place, and a seat up to 2 m from the stop, so a cloak reaches
    //   up to 4.54 + 2 - 3.5 = 3.0 m into the face.
    // - A crew passing a hall stop: the stop stands 3.5 m outside the crew's loop and a seat up to
    //   2 m from the stop, so a visitor and a crew member overlap by up to 9.07 - 1.5 = 7.6 m.
    // - Play circles in the plaza: spots 5 m apart and circles drawn 20 m across, so the players
    //   of two neighbouring parties that play at once run through each other's circles.
    // The tests below hold each worst case to these numbers, so none grows unnoticed.

    /// The accepted worst overlap of two bodies in oncoming files.
    const ACCEPTED_ONCOMING_OVERLAP_M: f32 = 6.1;
    /// The accepted worst overlap of two companions on their seats at a stop.
    const ACCEPTED_SEAT_OVERLAP_M: f32 = 7.9;
    /// The accepted worst depth of a cloak in a building face at a stop.
    const ACCEPTED_INTO_A_FACE_AT_A_STOP_M: f32 = 3.1;
    /// The accepted worst overlap of a visitor at a hall stop and a crew member on its loop.
    const ACCEPTED_CREW_OVERLAP_AT_A_HALL_STOP_M: f32 = 7.6;
    /// The most companions a party has: five people, each with their household's dog.
    const MOST_COMPANIONS: usize = MAX_GROUP * 2;

    #[test]
    fn oncoming_drawn_files_keep_to_their_lane_centres_and_never_cross_the_streets_middle() {
        // No two drawn bodies (3 to 9.1 m wide with their builds) fit side by side in a 3 m lane,
        // so every party walks one file on its lane's centre line (the accepted overlap above).
        let rules = builtin_table().walkers.life;
        let lane_centre_m = Streets::of(&builtin_table()).half_width_m * 0.5;
        oncoming_groups(&rules, |middle, slots, us, them| {
            for slot in slots {
                assert!((slot.right_m - lane_centre_m).abs() < 1e-4, "{slot:?}");
            }
            for &(at, _) in us.iter().chain(them) {
                let off_m = off_path_m(middle, at);
                assert!(
                    off_m >= lane_centre_m - 0.01,
                    "{at:?} is {off_m} m off the middle"
                );
            }
            for (&(a, reach_a), &(b, reach_b)) in
                us.iter().flat_map(|a| them.iter().map(move |b| (a, b)))
            {
                assert!(
                    distance(a, b) >= lane_centre_m * 2.0 - 0.01,
                    "{a:?} meets {b:?}"
                );
                let overlap_m = reach_a + reach_b - distance(a, b);
                assert!(overlap_m <= ACCEPTED_ONCOMING_OVERLAP_M, "{overlap_m} m");
            }
        });
    }

    #[test]
    fn true_size_groups_walk_abreast_and_pass_each_other_without_touching() {
        // Rows abreast still serve a people_scale whose bodies fit their lane.
        oncoming_groups(&true_size_rules(), |_, slots, us, them| {
            assert!(slots.iter().any(|slot| slot.side == Side::Left));
            for (&(a, reach_a), &(b, reach_b)) in
                us.iter().flat_map(|a| them.iter().map(move |b| (a, b)))
            {
                assert!(distance(a, b) >= reach_a + reach_b, "{a:?} meets {b:?}");
            }
        });
    }

    /// Where each companion of `party` sits in its ring round `centre`, and its reach.
    fn seated_round(party: &Party, centre: Point) -> Vec<Placed> {
        let ring = party.band.ring;
        let companions = party.band.companions.iter().enumerate();
        companions
            .map(|(seat, companion)| (ring.seat_at(centre, seat), companion.reach_m))
            .collect()
    }

    /// Every party seated round every stop of the kinds given.
    fn seated_at_stops(life: &StreetLife, kinds: &[StopKind]) -> Vec<Placed> {
        let streets = &life.town.streets;
        let stops = streets
            .stops
            .iter()
            .filter(|stop| kinds.contains(&stop.kind));
        let centres: Vec<Point> = stops.map(|stop| streets.nodes[stop.node]).collect();
        centres
            .iter()
            .flat_map(|&centre| {
                let parties = life.parties.iter();
                parties.flat_map(move |party| seated_round(party, centre))
            })
            .collect()
    }

    /// How far a stop stands from every place and from a hall crew's loop: half a street and its
    /// clearance.
    fn stop_clearance_m(streets: &Streets) -> f32 {
        streets.half_width_m + CLEARANCE_M
    }

    #[test]
    fn seated_companions_overlap_at_most_by_the_accepted_worst_case() {
        let life = life();
        let rules = &life.town.rules;
        let nearest_seats_m =
            2.0 * rules.ring_room_m() * (TAU * 0.5 / MOST_COMPANIONS as f32).sin();
        let worst_m = widest_reach_m(rules) * 2.0 - nearest_seats_m;
        assert!(worst_m <= ACCEPTED_SEAT_OVERLAP_M, "{worst_m} m");
        let mut deepest_m = f32::NEG_INFINITY;
        for party in &life.parties {
            assert!(party.band.companions.len() <= MOST_COMPANIONS);
            let seated = seated_round(party, [0.0, 0.0]);
            for (index, &(a, reach_a)) in seated.iter().enumerate() {
                for &(b, reach_b) in &seated[index + 1..] {
                    deepest_m = deepest_m.max(reach_a + reach_b - distance(a, b));
                }
            }
        }
        assert!(
            deepest_m <= worst_m + 1e-3,
            "{deepest_m} m, worst {worst_m} m"
        );
    }

    #[test]
    fn a_seated_cloak_reaches_into_a_building_face_at_most_by_the_accepted_worst_case() {
        let table = builtin_table();
        let life = life();
        let rules = &life.town.rules;
        let worst_m =
            widest_reach_m(rules) + rules.ring_room_m() - stop_clearance_m(&life.town.streets);
        assert!(worst_m <= ACCEPTED_INTO_A_FACE_AT_A_STOP_M, "{worst_m} m");
        let faces: Vec<Block> = table.places.iter().map(Block::under).collect();
        let seated = seated_at_stops(&life, &[StopKind::StreetEnd, StopKind::Hall]);
        assert!(!seated.is_empty());
        let deepest_m = seated
            .into_iter()
            .map(|(at, reach_m)| {
                let nearest_m = faces.iter().map(|face| face.outside_m(at));
                reach_m - nearest_m.fold(f32::INFINITY, f32::min)
            })
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            deepest_m <= worst_m + 1e-3,
            "{deepest_m} m, worst {worst_m} m"
        );
    }

    #[test]
    fn a_visitor_at_a_hall_stop_and_a_passing_crew_overlap_at_most_by_the_accepted_worst_case() {
        let table = builtin_table();
        let life = life();
        let rules = &life.town.rules;
        // Hall crews are adults of the street adults' heights and builds.
        let widest_m = widest_reach_m(rules);
        let seat_to_loop_m = stop_clearance_m(&life.town.streets) - rules.ring_room_m();
        let worst_m = widest_m * 2.0 - seat_to_loop_m;
        assert!(
            worst_m <= ACCEPTED_CREW_OVERLAP_AT_A_HALL_STOP_M,
            "{worst_m} m"
        );
        let offset_m = table.walkers.hall_loop_offset_m as f32;
        let loops: Vec<Block> = table
            .places
            .iter()
            .filter(|place| matches!(place.place, Place::BenchHall(_)))
            .map(|hall| Block::hall_loop(hall, offset_m))
            .collect();
        let seated = seated_at_stops(&life, &[StopKind::Hall]);
        assert!(!loops.is_empty() && !seated.is_empty());
        let deepest_m = seated
            .into_iter()
            .map(|(at, reach_m)| {
                let to_loop_m = loops.iter().map(|hall_loop| hall_loop.outside_m(at));
                reach_m + widest_m - to_loop_m.fold(f32::INFINITY, f32::min)
            })
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            deepest_m <= worst_m + 1e-3,
            "{deepest_m} m, worst {worst_m} m"
        );
    }

    #[test]
    fn a_group_waits_before_a_junction_until_its_last_companion_is_there() {
        let mut life = life();
        let mut waits = 0;
        for clock_s in five_minutes() {
            life.advance(clock_s);
            for (party, moments) in party_moments(&life, clock_s) {
                let waiting = |moment: &&Moment| moment.state.activity == Activity::Wait;
                waits += moments.iter().filter(waiting).count();
                for pair in party.trip.stages.windows(2) {
                    let last_s = pair[0].arrives_s.iter().copied().fold(0.0, f32::max);
                    assert!(pair[1].starts_s > last_s);
                }
            }
        }
        assert!(waits > 0);
    }

    /// How far apart the nearest two seats of `ring` are.
    fn seat_spacing_m(ring: &Ring) -> f32 {
        ring.radius_m * (TAU * 0.5 / ring.seats as f32).sin() * 2.0
    }

    #[test]
    fn no_two_companions_wait_on_one_point_while_their_party_forms_up_or_gathers() {
        // The ring keeps within 2 m of its middle, too small for drawn shoulders 2.5 to 9.1 m
        // wide, so two companions who wait are as far apart as the ring's seats, not a shoulder.
        let mut life = life();
        let (mut forming, mut gathering) = (0, 0);
        for clock_s in five_minutes() {
            life.advance(clock_s);
            for (party, moments) in party_moments(&life, clock_s) {
                let (trip, ring) = (&party.trip, &party.band.ring);
                let at_s = clock_s - trip.departs_s;
                let is_forming = trip.leaves_s.iter().any(|&leaves_s| at_s < leaves_s);
                let is_gathering = trip.seated_s.iter().any(|&seated_s| at_s >= seated_s);
                if !is_forming && !is_gathering {
                    continue;
                }
                forming += usize::from(is_forming);
                gathering += usize::from(is_gathering);
                let middles = [trip.route.at(0.0, 0.0).0, trip.centre];
                let waiting: Vec<(usize, Point)> = moments
                    .iter()
                    .enumerate()
                    .filter(|(_, moment)| moment.state.activity == Activity::Wait)
                    .map(|(seat, moment)| {
                        let on_own_seat = |&middle: &Point| {
                            distance(moment.at, ring.seat_at(middle, seat)) < 0.01
                        };
                        let middle = middles.iter().position(on_own_seat);
                        let middle = middle.unwrap_or_else(|| panic!("{moment:?} off its seat"));
                        (middle, moment.at)
                    })
                    .collect();
                for (index, &(middle, at)) in waiting.iter().enumerate() {
                    for &(other_middle, other_at) in &waiting[index + 1..] {
                        if middle == other_middle {
                            let apart_m = distance(at, other_at);
                            assert!(apart_m >= seat_spacing_m(ring) - 0.01, "{apart_m} m");
                        }
                    }
                }
            }
        }
        assert!(
            forming > 0 && gathering > 0,
            "{forming} forming, {gathering} gathering"
        );
    }

    #[test]
    fn a_companion_waits_on_its_seat_until_the_moment_it_sets_off() {
        let life = life();
        let pace_m_s = life.town.pace_m_s;
        let mut checked = 0;
        for party in &life.parties {
            let trip = &party.trip;
            for (seat, &leaves_s) in trip.leaves_s.iter().enumerate() {
                if leaves_s < 0.1 {
                    continue;
                }
                let moment_at = |at_s: f32| party.moment(&life.town, seat, trip.departs_s + at_s);
                let waiting = moment_at(leaves_s * 0.5).state;
                assert_eq!(waiting.activity, Activity::Wait);
                assert!(
                    (waiting.started_s - trip.departs_s).abs() < 1e-3,
                    "{waiting:?}"
                );
                assert!(
                    (waiting.ends_s - trip.departs_s - leaves_s).abs() < 1e-3,
                    "{waiting:?}"
                );
                assert!((waiting.phase - 0.5).abs() < 1e-3, "{waiting:?}");

                let walking = moment_at(leaves_s + 0.05);
                let state = walking.state;
                assert_eq!(state.activity, Activity::Walk);
                assert!(
                    (state.started_s - trip.departs_s - leaves_s).abs() < 1e-3,
                    "{state:?}"
                );
                let walks_s = state.ends_s - state.started_s;
                assert!((state.phase - 0.05 / walks_s).abs() < 1e-3, "{state:?}");
                // It has just stepped off its seat.
                let seat_at = moment_at(leaves_s).at;
                let stepped_m = distance(seat_at, walking.at);
                assert!(
                    stepped_m > 0.0 && stepped_m < pace_m_s * 0.1,
                    "{stepped_m} m"
                );
                checked += 1;
            }
        }
        assert!(checked > 10, "{checked}");
    }

    #[test]
    fn children_stay_within_half_their_partys_file_of_its_middle() {
        let mut life = life();
        let lag_m = life.town.rules.lag_m();
        let children: Vec<WalkerId> = life
            .walkers()
            .filter(|walker| walker.role == Role::Child)
            .map(|walker| walker.id)
            .collect();
        for clock_s in five_minutes().map(|clock_s| clock_s * 2.0) {
            life.advance(clock_s);
            let groups = party_moments(&life, clock_s);
            for child in &children {
                let (party, seat) = life.seats[usize::from(child.0)];
                let (party, moments) = &groups[party];
                let people = &moments[..party.band.people];
                let middle = [0, 1].map(|axis| {
                    let sum: f32 = people.iter().map(|moment| moment.at[axis]).sum();
                    sum / people.len() as f32
                });
                // Within the group's own file, however far drawn people make it reach.
                let near_m = single_file_m(party, lag_m) * 0.5 + off_middle_allowance_m(party);
                let away_m = distance(moments[seat].at, middle);
                assert!(away_m <= near_m, "{child:?} is {away_m} m away");
            }
        }
    }

    #[test]
    fn a_group_has_at_most_one_speaker_and_falls_silent_between_turns() {
        let mut life = life();
        let (mut spoken, mut silent) = (0, 0);
        for clock_s in five_minutes() {
            life.advance(clock_s);
            for (party, moments) in party_moments(&life, clock_s) {
                let speakers = moments.iter().filter(|moment| is_speaking(moment)).count();
                assert!(speakers <= 1);
                let (people, dogs) = moments.split_at(party.band.people);
                assert!(dogs.iter().all(|dog| dog.state.talk == Talk::Silent));
                if party.band.people > 1 {
                    spoken += speakers;
                    silent += 1 - speakers;
                    let listens = |moment: &Moment| moment.state.talk == Talk::Listener;
                    assert!(speakers == 1 || !people.iter().any(listens));
                } else if people[0].state.activity != Activity::Greet {
                    assert_eq!(people[0].state.talk, Talk::Silent);
                }
            }
        }
        assert!(spoken > 0 && silent > 0, "{spoken} spoken, {silent} silent");
    }

    #[test]
    fn someone_alone_takes_turns_only_while_greeting() {
        let mut life = life();
        let mut talks = BTreeSet::new();
        for clock_s in five_minutes().map(|clock_s| clock_s * 4.0) {
            life.advance(clock_s);
            for (party, moments) in party_moments(&life, clock_s) {
                let state = moments[0].state;
                if party.band.people == 1 && state.activity == Activity::Greet {
                    talks.insert(format!("{:?}", state.talk));
                }
            }
        }
        assert!(talks.contains("Speaker"), "{talks:?}");
        assert!(talks.contains("Listener"), "{talks:?}");
    }

    #[test]
    fn two_groups_never_keep_the_same_conversation() {
        let rules = builtin_table().walkers.life.talk;
        let turns_of = |group: u16| -> Vec<Option<usize>> {
            let talk = Draw::of(Topic::Group).nth(group.into()).on(Topic::Talk);
            five_minutes()
                .map(|clock_s| speaker(talk, &rules, 3, clock_s))
                .collect()
        };
        for group in 0..40 {
            let turns = turns_of(group);
            for other in 0..group {
                assert_ne!(turns, turns_of(other), "groups {group} and {other}");
            }
            for person in 0..3 {
                assert!(turns.contains(&Some(person)), "{person} never speaks");
            }
        }
    }

    #[test]
    fn no_one_has_two_turns_in_a_row() {
        let rules = TalkRules {
            silence_pm: 0,
            ..builtin_table().walkers.life.talk
        };
        for talkers in 2..=5 {
            let talk = Draw::of(Topic::Group).nth(7).on(Topic::Talk);
            let mut turns: Vec<Option<usize>> = (0..6_000_u16)
                .map(|tenth| speaker(talk, &rules, talkers, f32::from(tenth) * 0.1))
                .collect();
            turns.dedup();
            let speakers: Vec<usize> = turns.into_iter().flatten().collect();
            assert!(speakers.len() > 50);
            assert!(speakers.windows(2).all(|pair| pair[0] != pair[1]));
        }
    }

    #[test]
    fn only_children_and_dogs_play_and_only_on_clear_ground_in_the_plaza() {
        let table = builtin_table();
        let plaza = &table.town_anchors.plaza;
        let rules = &table.walkers.life;
        let room_m = plaza.radius_m as f32 - f32::from(rules.play_margin_m);
        let mut life = life();
        let clear_m = life.town.streets.half_width_m + f32::from(rules.play_clear_m);
        let roles: Vec<Role> = life.walkers().map(|walker| walker.role).collect();
        let mut playing = BTreeSet::new();
        for clock_s in five_minutes().map(|clock_s| clock_s * 2.0) {
            life.advance(clock_s);
            for (role, moment) in roles.iter().zip(moments(&life, clock_s)) {
                if moment.state.activity != Activity::Play {
                    continue;
                }
                playing.insert(format!("{role:?}"));
                let from_centre_m = distance(moment.at, map_point(plaza.centre_m));
                assert!(from_centre_m <= room_m + 0.01, "{moment:?}");
                let off_lane_m = life.town.streets.off_lane_m(moment.at);
                assert!(off_lane_m >= clear_m - 0.01, "{moment:?}");
            }
        }
        assert!(playing.into_iter().eq(["Child", "Dog"]));
    }

    #[test]
    fn players_run_round_a_circle_drawn_people_scale_times_its_true_size() {
        let drawn = builtin_table().walkers.life;
        let true_size = true_size_rules();
        let radius_m = drawn.play_radius_m();
        assert!((true_size.play_radius_m() - f32::from(drawn.child_near_m) * 0.5).abs() < 1e-4);
        let scaled_m = true_size.play_radius_m() * drawn.people_scale as f32;
        assert!((radius_m - scaled_m).abs() < 1e-4, "{radius_m} m");
        let mut life = life();
        let mut on_the_circle = 0;
        for clock_s in five_minutes().map(|clock_s| clock_s * 2.0) {
            life.advance(clock_s);
            for (party, moments) in party_moments(&life, clock_s) {
                let playing = moments
                    .iter()
                    .filter(|moment| moment.state.activity == Activity::Play);
                for moment in playing {
                    let from_middle_m = distance(moment.at, party.trip.centre);
                    assert!(from_middle_m <= radius_m + 0.01, "{moment:?}");
                    on_the_circle += usize::from((from_middle_m - radius_m).abs() < 0.01);
                }
            }
        }
        assert!(on_the_circle > 0);
    }

    #[test]
    fn no_plaza_spots_leaves_no_street_parties_to_advance() {
        let mut table = builtin_table();
        table.town_anchors.plaza.radius_m = 1;
        let mut life = StreetLife::of(&table);
        assert!(life.town.spots.is_empty());
        assert_eq!(life.walkers().count(), 0);
        assert!(life.parties.is_empty());
        life.advance(60.0);
    }

    #[test]
    fn every_party_has_its_own_spot_in_the_plaza() {
        let life = life();
        assert!(life.parties.len() <= life.town.spots.len());
    }

    #[test]
    fn a_working_crew_walks_its_loop_and_an_idle_one_stands() {
        let walking = crew_state(true, 250.0, 100.0, 1.4);
        assert_eq!(walking.activity, Activity::Walk);
        assert_eq!((walking.started_s, walking.ends_s), (200.0, 300.0));
        assert!((walking.phase - 0.5).abs() < 1e-4);
        let standing = crew_state(false, 250.0, 100.0, 1.4);
        assert_eq!(standing.activity, Activity::Stand);
        assert_eq!(standing.speed_mps, 0.0);
    }
}
