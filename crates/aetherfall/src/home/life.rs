//! Rock City's street life (LIFE-04): who the walkers are, which of them travel together, and what
//! each one does at any moment of the walk clock. Every choice is drawn with an integer hash
//! from a walker's or a group's number and its trip's, so a visit always replays the same way. The
//! planning is plain data; `walkers.rs` shows it.

#[path = "walkers/apart.rs"]
mod apart;
#[path = "life/bench.rs"]
mod bench;
#[path = "life/playground.rs"]
pub(super) mod playground;
#[path = "life/row.rs"]
mod row;
#[path = "life/single_file.rs"]
mod single_file;
#[path = "life/steps.rs"]
mod steps;
#[cfg(test)]
#[path = "life/tests_bench.rs"]
mod tests_bench;
#[cfg(test)]
#[path = "life/tests_give_way.rs"]
mod tests_give_way;
#[cfg(test)]
#[path = "life/tests_places.rs"]
pub(in crate::home) mod tests_places;
#[cfg(test)]
#[path = "life/tests_steps.rs"]
mod tests_steps;
#[path = "life/track.rs"]
mod track;
#[path = "life/visits.rs"]
pub(super) mod visits;

#[cfg(test)]
pub(in crate::home) use self::tests_steps::city_table;

use std::{collections::BTreeSet, error::Error, f32::consts::TAU, fmt};

use bevy::prelude::{Component, Resource, warn};
use serde::Deserialize;

use self::{
    apart::{
        FIRST_TRIPS_LOOKED_AT, Outing, TRIPS_LOOKED_AT, WAIT_S, WAITS_BEFORE_WARNING,
        companions_meet, parties_meet,
    },
    bench::{BeforeSeat, BenchPlace},
    playground::{Equipment, OnPiece, PlayPlan, Playgrounds, Seat},
    row::RowWalk,
    single_file::SingleFile,
    steps::{Arriving, Itinerary, Stepper},
    track::Track,
};
pub use self::{
    bench::{BenchRules, GET_UP_S, PIECE_S, SIT_DOWN_S, TURN_ROUND_S},
    row::{HALT_LASTS, SET_OFF_LASTS},
    steps::{Foot, GETS_OFF_PIECE_S, GETS_ON_PIECE_S, Gait, TurnClip},
};
use super::figures::{Heights, Kind, ResidentRules};
use crate::home::{
    crowd::{
        Area, BerthSize, Point, Route, SAME_POINT_M, Stop, StopKind, Streets, Ways, distance,
        map_point, on_spot, path_length_m, report_empty,
    },
    layout::TableLayout,
};

/// The most people in a group.
pub(super) const MAX_GROUP: usize = 5;
/// The most walkers side by side. A row of a party too broad for its side of a lane holds fewer.
const MAX_ABREAST: usize = 3;
/// The shortest walk between two waits, so a party does not stop twice at close junctions, in real
/// metres. It is longer than any companion's lag, so a whole file is on its way before its first
/// row waits: `table.ron` is refused when `LifeRules::lag_m` is not shorter.
pub const MIN_STAGE_M: f32 = 10.0;
/// The most of its pace a companion loses, however short the stage it falls behind on.
const MAX_LAG_SHARE: f32 = 0.2;
/// The part of a game that a player spends running out, and again running back.
const PLAY_RUN_SHARE: f32 = 0.125;
/// The most of the play circle a party's ring takes.
const RING_ROOM_SHARE: f32 = 0.8;
/// How much longer a party stays when every other place it could go to is taken.
const STAY_ON_S: f32 = 5.0;
/// How far behind and ahead of itself, in real metres, someone looks to tell which way it faces as
/// it walks: round a corner it turns over twice that way.
const SWING_M: f32 = 0.6;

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
    /// An index into `ResidentRules::figures`: the model the walker is drawn as.
    pub figure: usize,
    /// Its own height, soles to top, in the map's metres.
    pub height_m: f32,
    /// How far one cycle of its walk carries it.
    pub cycle_m: f32,
    /// How far it reaches to a side of its middle line as it walks.
    pub reach_m: f32,
    /// How many times its model's size it is drawn, in all directions alike.
    pub size: f32,
    /// The pace of someone as tall as it is.
    pub pace_m_s: f32,
    /// None for a Bench hall's crew.
    pub household: Option<HouseholdId>,
    /// None for someone who walks alone. A dog has its party's group.
    pub group: Option<GroupId>,
    /// Where in the stride the walker starts, from 0 to 1. No two companions share one.
    pub gait_offset: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    Walk,
    Stand,
    Greet,
    Play,
    /// On a bench.
    Sit,
    /// Waiting for a companion or for the way to clear.
    Wait,
    Enter,
    /// Pausing within a room.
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
/// and a walker alone count as `Right`, the side everyone keeps to. Two on a bench see it as they
/// sit: a companion is on the other side of each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Behind,
}

/// What a walker is doing. Its times are on the walk clock: real time without the menus.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct LifeState {
    pub activity: Activity,
    /// How much of the activity has passed, from 0 to 1.
    pub phase: f32,
    pub speed_mps: f32,
    pub talk: Talk,
    pub side: Side,
    /// Whether a companion walks or stands beside the walker in its row.
    pub is_beside: bool,
    pub started_s: f32,
    pub ends_s: f32,
    pub gait: Gait,
}

impl LifeState {
    /// Whether the walker is on the way somewhere. Whoever plays stays about where they are.
    pub fn is_on_the_way(&self) -> bool {
        self.speed_mps > 0.0 && self.activity != Activity::Play
    }
}

/// `table.ron`'s `walkers.life`. Shares are thousandths and ranges run from low to high.
///
/// The heights, builds and `people_scale` are those of the Table's old figures. Residents are drawn
/// at the sizes of their own models (`ResidentRules`), so only the table's own check reads them.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LifeRules {
    pub heights: HeightRules,
    /// Each build's width and depth, in thousandths of the usual body's.
    pub build_pm: Builds<[u16; 2]>,
    /// The adults' shares of the builds. Children and dogs are all of the usual build.
    pub build_share_pm: Builds<u16>,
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
    /// The play circle's width in metres: players keep within it of each other.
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
    /// A length in centimetres `people_scale` times over, in metres, as the table's check reads it.
    pub fn drawn_m(&self, true_cm: f32) -> f32 {
        true_cm * self.people_scale as f32 / 100.0
    }

    /// The table's lag as its check reads it.
    pub fn lag_m(&self) -> f32 {
        self.drawn_m(f32::from(self.trips.lag_cm))
    }

    /// How far a resident falls behind its companions before a junction.
    fn resident_lag_m(&self) -> f32 {
        f32::from(self.trips.lag_cm) / 100.0
    }

    /// The radius of the circle players run round: any two players on it are at most
    /// `child_near_m` apart.
    pub(in crate::home) fn play_radius_m(&self) -> f32 {
        f32::from(self.child_near_m) * 0.5
    }

    /// How far from its middle a party's ring may reach: within the play circle. Spots that far
    /// apart fit every party in the plaza, and a ring that small keeps its seats off the places and
    /// the hall crews' loops round a stop.
    pub(in crate::home) fn ring_room_m(&self) -> f32 {
        self.play_radius_m() * RING_ROOM_SHARE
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
    // 6 drew heights and 7 the rare tall adults. The topics after them keep their numbers, so their
    // draws stay.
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
    // 30 and 31 drew builds. The figures came after every other draw, so no earlier draw moved.
    Figure = 32,
    /// The trips a party looks at when the one it drew first would meet somebody.
    Retry,
    /// How tall a grown person is.
    Stature,
    /// What a person wears.
    Outfit,
    /// Which end of a bench somebody alone sits on.
    Seat,
    /// When the children beside a playground go to a piece, and to which.
    Playground,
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

    /// This draw for the trip looked at as number `look`, the first being 0.
    fn retried(self, look: u64) -> Self {
        match look {
            0 => self,
            _ => self.on(Topic::Retry).nth(look),
        }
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

/// Which of `count` choices of clothes the walker numbered `id` likes best.
pub(super) fn first_choice_of(id: WalkerId, count: usize) -> usize {
    Draw::of(Topic::Outfit).nth(id.0.into()).below(count)
}

/// The splitmix64 step and finaliser.
fn splitmix(value: u64) -> u64 {
    let mut mixed = value.wrapping_add(0x9E37_79B9_7F4A_7C15);
    mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    mixed ^ (mixed >> 31)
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

/// The kind of figure the walker numbered `id` is drawn as.
fn kind_of(id: WalkerId, role: Role) -> Kind {
    match (role, body_of(id, role)) {
        (Role::Adult, Some(Body::Man)) => Kind::Man,
        (Role::Adult, _) => Kind::Woman,
        (Role::Child, _) => Kind::Child,
        (Role::Dog, _) => Kind::Dog,
    }
}

/// The figure of the walker numbered `id`, the same on every visit: one that no companion in `worn`
/// wears.
fn figure_of(id: WalkerId, role: Role, worn: &[usize], residents: &ResidentRules) -> usize {
    let draw = Draw::of(Topic::Figure).nth(id.0.into());
    residents
        .figure_for(kind_of(id, role), draw.0, worn)
        .expect("residents.ron has a figure for each member of the largest party")
}

impl Walker {
    /// Someone in the figure numbered `figure`, `height_m` tall, in no household or group yet.
    fn dressed(
        id: WalkerId,
        role: Role,
        figure: usize,
        height_m: f32,
        residents: &ResidentRules,
    ) -> Self {
        let model = &residents.figures[figure];
        let grown = height_m / model.height_m;
        Self {
            id,
            role,
            body: body_of(id, role),
            figure,
            height_m,
            cycle_m: model.cycle_m * grown,
            reach_m: model.reach_m * grown,
            size: residents.metres(grown),
            pace_m_s: residents.pace_of_m_s(height_m),
            household: None,
            group: None,
            gait_offset: 0.0,
        }
    }
}

/// The height of the grown walker numbered `id`, the same on every visit: one of the spread, and
/// unlike every one in `beside_m`.
fn grown_height_m(id: WalkerId, beside_m: &[f32], heights: &Heights) -> f32 {
    let draw = Draw::of(Topic::Stature).nth(id.0.into());
    let shares_pm: Vec<u16> = heights.bands.iter().map(|band| band.share_pm).collect();
    let band = heights.bands[draw.pick(&shares_pm)];
    let drawn_m = band.from_m + (band.to_m - band.from_m) * draw.nth(1).unit();
    heights.clear_of(drawn_m, beside_m)
}

/// Someone who works at a Bench hall: an adult in no household or group.
pub fn crew_member(id: WalkerId, residents: &ResidentRules) -> Walker {
    let figure = figure_of(id, Role::Adult, &[], residents);
    let height_m = grown_height_m(id, &[], &residents.heights);
    Walker {
        gait_offset: Draw::of(Topic::Gait).nth(id.0.into()).unit(),
        ..Walker::dressed(id, Role::Adult, figure, height_m, residents)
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
        is_beside: false,
        started_s,
        ends_s: started_s + lap_s,
        gait: Gait::Follows,
    }
}

/// The first numbers that nobody has yet. Every draw comes from a number, so the people of each area
/// go on from those before them: they are other people, and move none of those. The people of an
/// area that stays empty keep their numbers, and nobody else gets them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct FreeNumbers {
    walker: u16,
    household: u16,
    group: u16,
}

impl FreeNumbers {
    /// The number of the walker who is `member` in the census of an area.
    fn walker(self, member: usize) -> WalkerId {
        let member = u16::try_from(member).expect("a walker's number fits its id");
        WalkerId(self.walker + member)
    }

    /// What is free after `residents` have taken theirs.
    fn after(self, residents: &[Walker]) -> Self {
        let households = residents.iter().filter_map(|one| one.household);
        let groups = residents.iter().filter_map(|one| one.group);
        Self {
            walker: self.walker(residents.len()).0,
            household: households
                .map(|one| one.0 + 1)
                .fold(self.household, u16::max),
            group: groups.map(|one| one.0 + 1).fold(self.group, u16::max),
        }
    }
}

/// People and dogs who travel together, as indexes into the census.
#[derive(Debug, Default)]
struct PartyList {
    people: Vec<usize>,
    dogs: Vec<usize>,
}

impl PartyList {
    /// The people, then the dogs.
    fn members(&self) -> impl Iterator<Item = usize> {
        self.people.iter().chain(&self.dogs).copied()
    }
}

/// Who lives in an area, counted household by household.
#[derive(Default)]
struct Census {
    people: Vec<(Role, HouseholdId)>,
    /// Each dog's household.
    dogs: Vec<HouseholdId>,
    parties: Vec<PartyList>,
}

impl Census {
    /// Counts `people`, whose households are numbered from `first_household`.
    fn take(
        people: u16,
        first_household: u16,
        residents: &ResidentRules,
        rules: &LifeRules,
    ) -> Self {
        let mut census = Self::default();
        for household in first_household.. {
            let room = usize::from(people) - census.people.len();
            if room == 0 {
                break;
            }
            let most_dogs = residents.most_dogs_together();
            census.settle(HouseholdId(household), room, most_dogs, rules);
        }
        census
    }

    /// Adds a household of at most `room` people: an adult, the child if there is one, then the
    /// other adults. It brings a dog only to a party with fewer than `most_dogs`.
    fn settle(&mut self, household: HouseholdId, room: usize, most_dogs: usize, rules: &LifeRules) {
        let draw = Draw::of(Topic::Household).nth(household.0.into());
        let size = (1 + draw.on(Topic::Size).pick(&rules.household_size_pm)).min(room);
        // At most one child, so a party needs only one child's figure to dress it.
        let children = usize::from((1..size).any(|member| {
            let child = draw.on(Topic::Children).nth(member as u64);
            child.chance(rules.child_pm)
        }));
        let first = self.people.len();
        self.people.extend((0..size).map(|member| {
            let is_child = (1..=children).contains(&member);
            let role = if is_child { Role::Child } else { Role::Adult };
            (role, household)
        }));
        let first_party = self.send_out(draw, first, children, rules);
        let has_room_for_a_dog = self.parties[first_party].dogs.len() < most_dogs;
        if draw.on(Topic::Dog).chance(rules.dog_pm) && has_room_for_a_dog {
            self.parties[first_party].dogs.push(self.dogs.len());
            self.dogs.push(household);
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

            let joins = outing == 0
                && draw.on(Topic::Mixed).chance(rules.mixed_party_pm)
                && self
                    .parties
                    .last()
                    .is_some_and(|neighbours| self.may_join(&neighbours.people, people.clone()));
            match self.parties.last_mut() {
                Some(neighbours) if joins => {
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

    /// Whether the people numbered `newcomers` fit into the party of `neighbours`: no larger than a
    /// group, and still with at most one child.
    fn may_join(&self, neighbours: &[usize], newcomers: std::ops::Range<usize>) -> bool {
        let is_child = |person: usize| self.people[person].0 == Role::Child;
        neighbours.len() + newcomers.len() <= MAX_GROUP
            && !(neighbours.iter().any(|&person| is_child(person))
                && newcomers.into_iter().any(is_child))
    }

    /// The walkers numbered from `free`, people first, then dogs, and their parties.
    fn into_town(
        self,
        free: FreeNumbers,
        residents: &ResidentRules,
    ) -> (Vec<Walker>, Vec<PartyList>) {
        let people = self.people.len();
        let mut parties = self.parties;
        for dog in parties.iter_mut().flat_map(|party| &mut party.dogs) {
            *dog += people;
        }
        let dogs = self.dogs.iter().map(|&household| (Role::Dog, household));
        let everyone: Vec<(Role, HouseholdId)> = self.people.iter().copied().chain(dogs).collect();
        let figures = figures_worn(&parties, &everyone, free, residents);
        let heights_m = heights_m(&parties, &everyone, &figures, free, residents);
        let mut town: Vec<Walker> = everyone
            .into_iter()
            .zip(figures.into_iter().zip(heights_m))
            .enumerate()
            .map(|(member, ((role, household), (figure, height_m)))| Walker {
                household: Some(household),
                ..Walker::dressed(free.walker(member), role, figure, height_m, residents)
            })
            .collect();

        let mut groups = (free.group..).map(GroupId);
        for party in &parties {
            let group = if party.people.len() > 1 {
                groups.next()
            } else {
                None
            };
            let members: Vec<usize> = party.members().collect();
            let first = free.walker(members[0]);
            let first_stride = Draw::of(Topic::Gait).nth(first.0.into()).unit();
            for (seat, &member) in members.iter().enumerate() {
                let walker = &mut town[member];
                walker.group = group;
                walker.gait_offset = (first_stride + seat as f32 / members.len() as f32).fract();
            }
        }
        (town, parties)
    }
}

/// The figure of each walker, by its index in `everyone`. Nobody in a party wears what a companion
/// wears.
fn figures_worn(
    parties: &[PartyList],
    everyone: &[(Role, HouseholdId)],
    free: FreeNumbers,
    residents: &ResidentRules,
) -> Vec<usize> {
    let mut figures = vec![0; everyone.len()];
    for party in parties {
        let mut worn = Vec::new();
        for member in party.members() {
            let id = free.walker(member);
            figures[member] = figure_of(id, everyone[member].0, &worn, residents);
            worn.push(figures[member]);
        }
    }
    figures
}

/// The height of each walker, by its index in `everyone`: a grown one's own, unlike every grown companion's; a
/// child's and a dog's that of its figure.
fn heights_m(
    parties: &[PartyList],
    everyone: &[(Role, HouseholdId)],
    figures: &[usize],
    free: FreeNumbers,
    residents: &ResidentRules,
) -> Vec<f32> {
    let of_figures = figures
        .iter()
        .map(|&figure| residents.figures[figure].height_m);
    let mut heights_m: Vec<f32> = of_figures.collect();
    for party in parties {
        let mut grown_m = Vec::new();
        let people = party.people.iter().copied();
        for member in people.filter(|&member| everyone[member].0 == Role::Adult) {
            let id = free.walker(member);
            heights_m[member] = grown_height_m(id, &grown_m, &residents.heights);
            grown_m.push(heights_m[member]);
        }
    }
    heights_m
}

/// A walker's place in its party's rows.
#[derive(Clone, Copy, Debug)]
struct Slot {
    /// From the middle of the street.
    right_m: f32,
    /// Behind the front row.
    back_m: f32,
    side: Side,
    /// Whether the row has somebody else in it.
    is_beside: bool,
}

/// Rows of at most `abreast` bodies with the given reaches, `shoulders_m` apart, each row in the
/// middle of a lane `lane_m` wide. A body that does not fit beside the others starts a new row,
/// `lag_m` farther back than it needs to be, so a front row that falls behind stays clear of it. A
/// `lag_m` of 0 gives the rows of a party that stands.
fn formation(
    reaches_m: &[f32],
    lane_m: f32,
    abreast: usize,
    lag_m: f32,
    shoulders_m: f32,
) -> Vec<Slot> {
    let mut slots = Vec::with_capacity(reaches_m.len());
    let mut back_m = 0.0;
    let mut row_ahead_reach_m = None;
    let mut rest = reaches_m;
    while !rest.is_empty() {
        let (row, behind) = rest.split_at(row_length(rest, lane_m, abreast, shoulders_m));
        let row_reach_m = row.iter().copied().fold(0.0, f32::max);
        if let Some(ahead_m) = row_ahead_reach_m {
            back_m += ahead_m + row_reach_m + lag_m + shoulders_m;
        }
        let mut edge_m = (lane_m - row_width_m(row, shoulders_m)) * 0.5;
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
                is_beside: row.len() > 1,
            });
            edge_m += reach_m * 2.0 + shoulders_m;
        }
        row_ahead_reach_m = Some(row_reach_m);
        rest = behind;
    }
    slots
}

/// How many of the first bodies fit beside each other: at least one.
fn row_length(reaches_m: &[f32], lane_m: f32, abreast: usize, shoulders_m: f32) -> usize {
    (2..=abreast.min(reaches_m.len()))
        .take_while(|&count| row_width_m(&reaches_m[..count], shoulders_m) <= lane_m)
        .last()
        .unwrap_or(1)
}

fn row_width_m(row: &[f32], shoulders_m: f32) -> f32 {
    row.iter().sum::<f32>() * 2.0 + shoulders_m * (row.len() - 1) as f32
}

/// A party's places in its rows on one trip, by seat, on ways where it keeps its rows.
struct Rows {
    /// Each one's file as it walks.
    walking: Vec<Slot>,
    /// Each one's spot at a berth: how far to the right of the berth's middle and ahead of it, seen
    /// along the way it leaves by or arrives by.
    spots: Vec<[f32; 2]>,
}

/// The rows of a party that has turned round: the last row leads, and left is right.
fn turned_round(mut slots: Vec<Slot>, lane_m: f32) -> Vec<Slot> {
    let depth_m = depth_m(&slots);
    for slot in &mut slots {
        slot.right_m = lane_m - slot.right_m;
        slot.back_m = depth_m - slot.back_m;
    }
    let front_left_m = slots
        .iter()
        .filter(|slot| slot.back_m <= 0.0)
        .map(|slot| slot.right_m)
        .fold(f32::INFINITY, f32::min);
    for slot in &mut slots {
        slot.side = if slot.back_m > 0.0 {
            Side::Behind
        } else if slot.is_beside && slot.right_m <= front_left_m {
            Side::Left
        } else {
            Side::Right
        };
    }
    slots
}

/// How far the last row is behind the front one.
fn depth_m(slots: &[Slot]) -> f32 {
    slots.iter().map(|slot| slot.back_m).fold(0.0, f32::max)
}

/// The spots of the rows `standing`, round their middle.
fn spots(standing: &[Slot], lane_m: f32) -> Vec<[f32; 2]> {
    let depth_m = depth_m(standing);
    standing
        .iter()
        .map(|slot| [slot.right_m - lane_m * 0.5, depth_m * 0.5 - slot.back_m])
        .collect()
}

/// The circle a party stands in at a stop without a berth: every companion has the same seat in it
/// at each such stop.
#[derive(Clone, Copy, Debug)]
struct Ring {
    radius_m: f32,
    turn: f32,
    seats: usize,
}

impl Ring {
    /// Shoulder to shoulder, `shoulders_m` apart, but never wider than `most_m` from its middle.
    fn round(reaches_m: &[f32], turn: f32, most_m: f32, shoulders_m: f32) -> Self {
        let seats = reaches_m.len();
        let widest_m = reaches_m.iter().copied().fold(0.0, f32::max);
        let radius_m = if seats > 1 {
            ((widest_m + shoulders_m) / (TAU * 0.5 / seats as f32).sin()).min(most_m)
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
/// of the others' rings, and its play circle of the plaza's edge, the lanes and the gate.
/// Neighbouring play circles overlap (the accepted overlap in the tests).
pub fn play_spots(table: &TableLayout, streets: &Streets) -> Vec<Point> {
    spots_of_size(table, streets, |real_m| real_m)
}

/// `play_spots` for people whose every `real_m` real metres are `metres(real_m)` of the map's.
fn spots_of_size(
    table: &TableLayout,
    streets: &Streets,
    metres: impl Fn(f32) -> f32,
) -> Vec<Point> {
    let rules = &table.walkers.life;
    let plaza = &table.town_anchors.plaza;
    let centre = map_point(plaza.centre_m);
    let circle_m = metres(rules.play_radius_m());
    let margin_m = metres(f32::from(rules.play_margin_m));
    let room_m = plaza.radius_m as f32 - margin_m - circle_m;
    let off_lane_m = streets.half_width_m + metres(f32::from(rules.play_clear_m)) + circle_m;
    let pitch_m = metres(rules.ring_room_m() * 2.0 + 1.0);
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

/// The lengths the residents keep as they walk and wait, in the map's metres.
#[derive(Clone, Copy)]
struct Spacing {
    shoulders_m: f32,
    turn_m: f32,
    strangers_m: f32,
    /// How far a resident falls behind its companions before a junction.
    lag_m: f32,
    play_radius_m: f32,
    ring_room_m: f32,
    min_stage_m: f32,
    swing_m: f32,
}

impl Spacing {
    fn of(rules: &LifeRules, residents: &ResidentRules) -> Self {
        Self {
            shoulders_m: residents.body_room.shoulders_m,
            turn_m: residents.body_room.turn_m,
            strangers_m: residents.body_room.strangers_m,
            lag_m: residents.metres(rules.resident_lag_m()),
            play_radius_m: residents.metres(rules.play_radius_m()),
            ring_room_m: residents.metres(rules.ring_room_m()),
            min_stage_m: residents.metres(MIN_STAGE_M),
            swing_m: residents.metres(SWING_M),
        }
    }
}

/// What every party of an area shares: its streets, the plaza's spots and the rules.
struct Town {
    /// The area's name.
    name: String,
    streets: Streets,
    /// Base trip weights, in the same order as the stops for this visit.
    pulls: Vec<f32>,
    spots: Vec<Point>,
    benches: BenchRules,
    rules: LifeRules,
    spacing: Spacing,
    /// No party walks faster.
    fastest_m_s: f32,
}

impl Town {
    fn of(table: &TableLayout, name: String, streets: Streets, residents: &ResidentRules) -> Self {
        let mut rules = table.walkers.life.clone();
        // The city's ways have stays of their own; the table's are those of its own lanes.
        if streets.parties_keep_apart {
            rules.activities.stand_s = residents.city_stays.stand_s;
            rules.activities.greet_s = residents.city_stays.greet_s;
        }
        Self {
            name,
            spots: spots_of_size(table, &streets, |real_m| residents.metres(real_m)),
            pulls: stop_pulls(&streets, &rules.trips, residents.benches.visits_pm),
            streets,
            benches: residents.benches,
            spacing: Spacing::of(&rules, residents),
            rules,
            fastest_m_s: residents.fastest_pace_m_s(),
        }
    }

    /// Whether a party can be given its spot: only ways that lead into the plaza need one.
    fn has_the_spots_it_needs(&self) -> bool {
        let stops = &self.streets.stops;
        !self.spots.is_empty() || stops.iter().all(|stop| stop.kind != StopKind::Plaza)
    }

    /// The plaza spot of the party numbered `index`, where there is a plaza.
    fn spot_of(&self, index: usize) -> Option<Point> {
        let index = index.checked_rem(self.spots.len())?;
        Some(self.spots[index])
    }

    /// One encounter rules out a route. There is no need to measure how long it lasts.
    fn is_free<'a>(
        &self,
        outing: Outing,
        mut others: impl Iterator<Item = &'a Party>,
        from_s: f32,
    ) -> bool {
        if !self.streets.parties_keep_apart {
            return true;
        }
        !others.any(|other| {
            let other = Outing {
                band: &other.band,
                trip: &other.trip,
            };
            parties_meet(self, [outing, other], from_s)
        }) && !companions_meet(self, outing, from_s)
    }

    /// How many groups can each have a stop to themselves; none where they share the stops.
    fn places_for_groups(&self) -> Option<usize> {
        let stops = &self.streets.stops;
        let is_for_groups = |stop: &&Stop| {
            let berth = stop.berth.filter(|berth| berth.size == BerthSize::Party);
            berth.is_some() && !stop.is_before_a_bench()
        };
        let are_shared = stops.iter().any(|stop| stop.berth.is_none());
        (!are_shared).then(|| stops.iter().filter(is_for_groups).count())
    }

    /// The stops before the benches that only those go to who wait for a free way.
    fn benches_to_wait_on(&self) -> impl Iterator<Item = usize> {
        let stops = self.streets.stops.iter().enumerate();
        stops.filter_map(|(index, stop)| stop.is_only_to_wait_on().then_some(index))
    }

    /// Whether one party at a time has `stop`.
    fn is_one_partys(&self, stop: usize) -> bool {
        self.streets.stops[stop].berth.is_some()
    }

    /// Only the Table weights a destination by route length.
    fn pull_over(&self, stop: usize, way_m: impl FnOnce() -> f32) -> f32 {
        if self.streets.parties_keep_apart {
            self.pulls[stop]
        } else {
            self.pulls[stop] / way_m()
        }
    }

    /// One of the stops, each drawn as often as its weight says; none when they all weigh nothing.
    fn choose_stop(&self, draw: Draw, weight: impl Fn(usize, Stop) -> f32) -> Option<usize> {
        let stops = self.streets.stops.iter().enumerate();
        let weights: Vec<f32> = stops.map(|(index, &stop)| weight(index, stop)).collect();
        let mut left = draw.unit() * weights.iter().sum::<f32>();
        for (stop, &weight) in weights.iter().enumerate() {
            if left < weight {
                return Some(stop);
            }
            left -= weight;
        }
        // Rounding may leave a sliver past the last weight.
        weights.iter().rposition(|&weight| weight > 0.0)
    }
}

/// Divide each kind's share between its nodes and then between that kind's stops
/// on each node. Keep the two divisions in order so the same draw picks the same trip.
/// The benches weigh `benches_pm` thousandths of the whole, and no other stop less for it: with 0
/// every draw is as it would be without them. A bench to wait on weighs nothing.
fn stop_pulls(streets: &Streets, trips: &TripRules, benches_pm: u16) -> Vec<f32> {
    let mut pulls = vec![0.0; streets.stops.len()];
    let mut counts = vec![0_usize; streets.nodes.len()];
    for (kind, share) in [
        (StopKind::Plaza, trips.plaza_pm),
        (StopKind::Hall, trips.hall_pm),
        (StopKind::StreetEnd, 1_000 - trips.plaza_pm - trips.hall_pm),
    ] {
        counts.fill(0);
        let mut nodes = 0;
        for stop in streets.stops.iter().filter(|stop| stop.kind == kind) {
            nodes += usize::from(counts[stop.node] == 0);
            counts[stop.node] += 1;
        }
        for (pull, stop) in pulls.iter_mut().zip(&streets.stops) {
            if stop.kind == kind {
                *pull = f32::from(share) / nodes as f32 / counts[stop.node] as f32;
            }
        }
    }
    let elsewhere: f32 = pulls.iter().sum();
    let all_benches = elsewhere * f32::from(benches_pm) / f32::from(1_000 - benches_pm);
    let is_to_visit = |stop: &Stop| stop.is_before_a_bench() && !stop.is_only_to_wait_on();
    let benches = streets.stops.iter();
    let benches = benches.filter(|stop| is_to_visit(stop)).count();
    for (pull, stop) in pulls.iter_mut().zip(&streets.stops) {
        if is_to_visit(stop) {
            *pull = all_benches / benches as f32;
        }
    }
    pulls
}

/// A walk of the party's front row between two waits. Times are from the trip's start.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the walks are what is shown; the tests ask for the party's stages"
    )
)]
struct Stage {
    starts_s: f32,
    ends_s: f32,
    from_m: f32,
    to_m: f32,
    /// When each companion stands there; the party waits for the last.
    arrives_s: Vec<f32>,
}

/// How far along the route the front row is as the file sets off with every companion still on
/// its seat, once the last has left its seat, and once the last is on its seat at the next stop.
struct FrontAt {
    sets_off_m: f32,
    all_left_m: f32,
    gathered_m: f32,
}

impl FrontAt {
    fn of(tracks: &[Track], slots: &[Slot]) -> Self {
        let in_file = || tracks.iter().zip(slots);
        let leaving = || in_file().map(|(track, slot)| track.leaves_seat_m() + slot.back_m);
        let seated = in_file().map(|(track, slot)| track.seated_m() + slot.back_m);
        Self {
            sets_off_m: leaving().fold(f32::INFINITY, f32::min),
            all_left_m: leaving().fold(f32::NEG_INFINITY, f32::max),
            gathered_m: seated.fold(f32::NEG_INFINITY, f32::max),
        }
    }
}

/// One trip: the party leaves its places row by row, walks its route in stages, takes its places at
/// the next stop row by row and stays a while. Times are from `departs_s`, which is on the walk
/// clock.
struct Trip {
    number: u64,
    departs_s: f32,
    /// Indexes into `Streets::stops`.
    origin: usize,
    destination: usize,
    centre: Point,
    route: Route,
    slots: Vec<Slot>,
    /// How it goes over the narrow ways, where the trip leads over any.
    single_file: Option<SingleFile>,
    itineraries: Vec<Itinerary>,
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the itineraries hold every walk; the tests ask for the stages"
        )
    )]
    stages: Vec<Stage>,
    /// When the last companion is on its seat and has turned to the others.
    closed_s: f32,
    /// From when the party has been standing: `closed_s`, or when its stay was last lengthened.
    stands_from_s: f32,
    activity: Activity,
    ends_s: f32,
    /// Whether the players run round clockwise, seen from above.
    chases_clockwise: bool,
}

impl Trip {
    /// When it is over, on the walk clock.
    fn over_s(&self) -> f32 {
        self.departs_s + self.ends_s
    }

    /// When the last companion has left the stop it came from, on the walk clock.
    fn all_left_s(&self) -> f32 {
        let leaves = self.itineraries.iter().map(Itinerary::leaves_s);
        self.departs_s + leaves.fold(0.0, f32::max)
    }

    /// The way the companion in `seat` faces as it stands at the stop the trip ends at.
    fn standing_facing(&self, seat: usize) -> Point {
        if let Some(place) = self.bench_place(seat) {
            return place.looks;
        }
        let at = self.itineraries[seat].track.next_seat();
        standing_facing(at, self.centre, &self.route)
    }

    /// The place of the companion in `seat` on the bench the trip ends at.
    fn bench_place(&self, seat: usize) -> Option<&BenchPlace> {
        match &self.itineraries[seat].arriving {
            Arriving::TurnsToSit(turn) => Some(&turn.place),
            Arriving::Turns(_) => None,
        }
    }

    /// The place among its companions that the one in `seat` has at `at_s`: in its row, or in the
    /// file for a narrow way.
    fn slot_at(&self, seat: usize, at_s: f32) -> &Slot {
        self.single_file
            .as_ref()
            .and_then(|file| file.slot_at(seat, self.itineraries[seat].along_at(at_s)))
            .unwrap_or(&self.slots[seat])
    }

    /// The side of the companion in `seat` during `activity`, whose place is `slot`: on the bench
    /// that of their place there, for they may have changed sides on the way.
    fn side_of(&self, seat: usize, slot: &Slot, activity: Activity) -> Side {
        self.bench_place(seat)
            .filter(|_| activity == Activity::Sit)
            .map_or(slot.side, |place| place.side)
    }

    /// How long the party will have stood at its stop when the trip is over.
    fn stood_s(&self) -> f32 {
        match self.activity {
            Activity::Sit => 0.0,
            _ => self.ends_s - self.closed_s,
        }
    }

    /// Stays `by_s` longer at its stop, standing anew. A greeting is over by then. Who sits stays
    /// for one more piece of their visit.
    fn stay_on(&mut self, by_s: f32) {
        if self.activity == Activity::Sit {
            self.ends_s += PIECE_S;
            return;
        }
        self.stands_from_s = self.ends_s;
        self.ends_s += by_s;
        if self.activity == Activity::Greet {
            self.activity = Activity::Stand;
        }
    }

    /// When the companion in `seat` has its own front row `front_m` along the route.
    #[cfg(test)]
    fn reaches_s(&self, seat: usize, front_m: f32) -> f32 {
        self.itineraries[seat].reaches_s(front_m - self.slots[seat].back_m)
    }
}

/// The way somebody stands at `at` when its party gathers round `centre` after `route`: to the
/// others, and someone alone the way it came.
fn standing_facing(at: Point, centre: Point, route: &Route) -> Point {
    let (_, way_ahead) = route.at(route.length_m(), 0.0);
    heading(at, centre).unwrap_or(way_ahead)
}

/// Where a walker is and what it does there. Times are from the trip's start.
struct Pose {
    at: Point,
    facing: Point,
    activity: Activity,
    speed_m_s: f32,
    starts_s: f32,
    ends_s: f32,
    gait: Gait,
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
    /// None for a dog.
    stepper: Option<Stepper>,
    /// None for whoever does not sit on benches.
    before_seat: Option<BeforeSeat>,
}

/// Those who travel together, or someone alone: people first, then dogs.
struct Band {
    companions: Vec<Companion>,
    people: usize,
    /// The pace of its shortest person, at which all of it walks.
    pace_m_s: f32,
    draw: Draw,
    /// Their own spot in the plaza, where there is one.
    spot: Option<Point>,
    ring: Ring,
}

impl Band {
    /// Whether `stop` has room for the party.
    fn fits(&self, stop: Stop) -> bool {
        if stop.is_before_a_bench() {
            let mut companions = self.companions.iter();
            return bench::holds(self.companions.len())
                && companions.all(|companion| companion.before_seat.is_some());
        }
        stop.berth
            .is_none_or(|berth| berth.size == BerthSize::Party || self.companions.len() == 1)
    }

    fn of(
        walkers: &[&Walker],
        spot: Option<Point>,
        spacing: &Spacing,
        residents: &ResidentRules,
    ) -> Self {
        let draw = match walkers[0].group {
            Some(group) => Draw::of(Topic::Group).nth(group.0.into()),
            None => Draw::of(Topic::Solo).nth(walkers[0].id.0.into()),
        };
        let companions: Vec<Companion> = walkers
            .iter()
            .map(|walker| Companion {
                reach_m: walker.reach_m,
                plays: walker.role != Role::Adult,
                stepper: (walker.role != Role::Dog)
                    .then(|| Stepper::of(walker.cycle_m, walker.gait_offset)),
                before_seat: BeforeSeat::of(walker, residents),
            })
            .collect();
        let reaches_m: Vec<f32> = companions.iter().map(|one| one.reach_m).collect();
        let people = || walkers.iter().filter(|walker| walker.role != Role::Dog);
        let paces = people().map(|person| person.pace_m_s);
        Self {
            people: people().count(),
            pace_m_s: paces.reduce(f32::min).expect("a party has a person"),
            ring: Ring::round(
                &reaches_m,
                draw.on(Topic::RingTurn).unit() * TAU,
                spacing.ring_room_m,
                spacing.shoulders_m,
            ),
            companions,
            draw,
            spot,
        }
    }

    fn pose(&self, town: &Town, trip: &Trip, seat: usize, at_s: f32) -> Pose {
        if at_s < trip.closed_s {
            return trip.itineraries[seat].under_way(at_s, trip.closed_s);
        }
        if trip.activity == Activity::Play && self.companions[seat].plays {
            return self.play_pose(town, trip, seat, at_s);
        }
        if let Some(place) = trip.bench_place(seat) {
            return bench::pose(place, trip, at_s);
        }
        self.standing_pose(trip, seat, at_s)
    }

    /// In its place at the stop, facing the companions. Someone alone faces the way they came.
    fn standing_pose(&self, trip: &Trip, seat: usize, at_s: f32) -> Pose {
        let itinerary = &trip.itineraries[seat];
        let activity = match trip.activity {
            Activity::Play => Activity::Stand,
            activity => activity,
        };
        Pose {
            at: itinerary.track.next_seat(),
            facing: trip.standing_facing(seat),
            activity,
            speed_m_s: 0.0,
            starts_s: trip.closed_s,
            ends_s: trip.ends_s,
            gait: Gait::Stands {
                for_s: at_s - trip.stands_from_s,
                left_s: trip.ends_s - at_s,
            },
        }
    }

    /// The players run out from the ring to the play circle, chase each other round it in whole
    /// laps, and run back to their seats.
    fn play_pose(&self, town: &Town, trip: &Trip, seat: usize, at_s: f32) -> Pose {
        let lasts_s = trip.ends_s - trip.closed_s;
        let run_s = lasts_s * PLAY_RUN_SHARE;
        let chase_s = lasts_s - run_s * 2.0;
        let circle_m = town.spacing.play_radius_m;
        let laps = (self.pace_m_s * chase_s / (TAU * circle_m))
            .floor()
            .max(1.0);
        let one_lap = if trip.chases_clockwise { TAU } else { -TAU };
        let turn = one_lap * laps;

        let played_s = at_s - trip.closed_s;
        let out = (played_s / run_s).min((lasts_s - played_s) / run_s);
        let chased = ((played_s - run_s) / chase_s).clamp(0.0, 1.0);
        let radius_m = self.ring.radius_m + (circle_m - self.ring.radius_m) * out.clamp(0.0, 1.0);
        let angle = self.ring.angle(seat) + turn * chased;
        let outward = around([0.0, 0.0], 1.0, angle);
        let (facing, speed_m_s) = if out < 1.0 {
            let is_running_out = played_s < run_s;
            let speed_m_s = (circle_m - self.ring.radius_m).abs() / run_s;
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
            gait: Gait::Follows,
        }
    }
}

struct Party {
    /// The number of its first person. Its other people's follow.
    first_person: usize,
    /// How many people of its area are numbered before that one.
    people_before: usize,
    band: Band,
    trip: Trip,
    /// How often in a row it has waited for a trip on which it meets nobody.
    waited: u64,
}

impl Party {
    /// The first trip of a party, to a stop that is not in `taken`: of the trips it looks at, the
    /// first that meets none of `others`. When every one does, the party starts where the first of
    /// them ends, standing: a place is off every way, so nobody walks into it there. None when there
    /// is no stop for it.
    fn choose_first_trip(
        town: &Town,
        band: &Band,
        others: &[Self],
        taken: &BTreeSet<usize>,
    ) -> Option<Trip> {
        let free = Self::first_trips(town, band, taken).find(|trip| {
            let outing = Outing { band, trip };
            town.is_free(outing, others.iter(), 0.0)
        });
        free.or_else(|| {
            let mut trip = Self::first_trips(town, band, taken).next()?;
            warn!(
                "Home life: party {} of {} starts standing, for no first trip of it was free",
                others.len(),
                town.name
            );
            trip.departs_s = -trip.closed_s;
            Some(trip)
        })
    }

    /// The first trips a party may look at.
    fn first_trips<'a>(
        town: &'a Town,
        band: &'a Band,
        taken: &'a BTreeSet<usize>,
    ) -> impl Iterator<Item = Trip> + 'a {
        (0..FIRST_TRIPS_LOOKED_AT).filter_map(move |look| Self::first_trip(town, band, look, taken))
    }

    /// A first trip that the party is somewhere in at 0 on the walk clock. One that comes from a
    /// berth has all left it by then.
    fn first_trip(town: &Town, band: &Band, look: u64, taken: &BTreeSet<usize>) -> Option<Trip> {
        let home = band.draw.on(Topic::Home).retried(look);
        let home = town.choose_stop(home, |index, stop| {
            if band.fits(stop) {
                town.pulls[index]
            } else {
                0.0
            }
        })?;
        let goal = Goal::AnyBut(taken);
        let mut trip = Planner { town, band }.plan(0, look, home, 0.0, goal, None)?;
        let left_s = if town.is_one_partys(home) {
            trip.all_left_s()
        } else {
            0.0
        };
        let head_start = band.draw.on(Topic::HeadStart).retried(look).unit();
        trip.departs_s = -(left_s + (trip.ends_s - left_s) * head_start);
        Some(trip)
    }

    fn moment(&self, town: &Town, seat: usize, clock_s: f32) -> Moment {
        let trip = &self.trip;
        let pose = self.band.pose(town, trip, seat, clock_s - trip.departs_s);
        let slot = trip.slot_at(seat, clock_s - trip.departs_s);
        let lasts_s = pose.ends_s - pose.starts_s;
        let passed_s = clock_s - trip.departs_s - pose.starts_s;
        Moment {
            at: pose.at,
            facing: pose.facing,
            state: LifeState {
                activity: pose.activity,
                phase: (passed_s / lasts_s).clamp(0.0, 1.0),
                speed_mps: pose.speed_m_s,
                talk: self.talk(town, seat, clock_s),
                side: trip.side_of(seat, slot, pose.activity),
                is_beside: slot.is_beside,
                started_s: trip.departs_s + pose.starts_s,
                ends_s: trip.departs_s + pose.ends_s,
                gait: pose.gait,
            },
        }
    }

    /// Dogs, players and people alone say nothing; someone alone who greets takes turns with
    /// whoever they met.
    fn talk(&self, town: &Town, seat: usize, clock_s: f32) -> Talk {
        let trip = &self.trip;
        let is_there = clock_s - trip.departs_s >= trip.closed_s;
        if is_there && trip.activity == Activity::Sit {
            return self.seated_talk(town.benches.silent_pm, seat, clock_s);
        }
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
        let rules = &town.rules.talk;
        match speaker(self.band.draw.on(Topic::Talk), rules, talkers, clock_s) {
            Some(speaking) if speaking == seat => Talk::Speaker,
            Some(speaking) if speaking >= self.band.people || !is_playing(speaking) => {
                Talk::Listener
            }
            _ => Talk::Silent,
        }
    }
}

impl Party {
    /// Of two on a bench one speaks for a whole piece of their visit, and in some pieces nobody.
    fn seated_talk(&self, silent_pm: u16, seat: usize, clock_s: f32) -> Talk {
        let trip = &self.trip;
        let piece = bench::piece_at(clock_s - trip.departs_s - trip.closed_s);
        let Some((piece, _)) = piece.filter(|_| self.band.people > 1) else {
            return Talk::Silent;
        };
        let visit = self.band.draw.on(Topic::Talk).nth(trip.number);
        let draw = visit.nth(piece);
        if draw.on(Topic::Silence).chance(silent_pm) {
            Talk::Silent
        } else if draw.on(Topic::Speaker).below(self.band.people) == seat {
            Talk::Speaker
        } else {
            Talk::Listener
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

/// Makes `path`, which starts on a stop's node, start where a party turns off to that stop at
/// `turn`, and gives how far along the path the node then lies: less than 0 where the path now
/// starts past it.
fn start_at_turn(path: &mut Vec<Point>, turn: Point) -> f32 {
    let node = path[0];
    let off_m = distance(node, turn);
    if off_m <= SAME_POINT_M {
        return 0.0;
    }
    let is_on_the_way = off_m + distance(turn, path[1]) - distance(node, path[1]) < SAME_POINT_M;
    if is_on_the_way {
        path[0] = turn;
        -off_m
    } else {
        path.insert(0, turn);
        off_m
    }
}

/// Draws a band's trips.
struct Planner<'a> {
    town: &'a Town,
    band: &'a Band,
}

/// Where each companion stands in the berth the route starts in and in the one it ends in.
fn seats_in_berths(route: &Route, rows: &Rows) -> [Vec<Point>; 2] {
    // The route's ends are the middles of its two berths.
    [0.0, route.length_m()].map(|along_m| {
        let (middle, way_ahead) = route.at(along_m, 0.0);
        let spots = rows.spots.iter();
        spots
            .map(|&spot| on_spot(middle, way_ahead, spot))
            .collect()
    })
}

/// Each companion's way from its first seat to its last.
fn tracks_from_rows(route: &Route, rows: &Rows, seats: &[Vec<Point>; 2]) -> Vec<Track> {
    let in_rows = rows.walking.iter().enumerate();
    in_rows
        .map(|(seat, slot)| {
            let ends = [seats[0][seat], seats[1][seat]];
            Track::through_the_corners(route, slot.right_m, ends)
        })
        .collect()
}

/// The places of a party on the bench its trip leaves and on the one it reaches, where there is one.
#[derive(Default)]
struct OnBenches {
    left: Option<Vec<BenchPlace>>,
    reached: Option<Vec<BenchPlace>>,
}

impl OnBenches {
    /// Puts the seats before the benches in the place of those in their berths.
    fn bring_to_them(&self, [first, last]: &mut [Vec<Point>; 2]) {
        if let Some(places) = &self.left {
            *first = places.iter().map(|place| place.stands).collect();
        }
        if let Some(places) = &self.reached {
            *last = places.iter().map(|place| place.arrives).collect();
        }
    }

    /// The same trips with the getting up from the bench left, where there is one.
    fn getting_up(&self, itineraries: Vec<Itinerary>) -> Vec<Itinerary> {
        if self.left.is_none() {
            return itineraries;
        }
        let itineraries = itineraries.into_iter();
        itineraries.map(Itinerary::leaving_a_bench).collect()
    }

    /// The same trips with the turning round before the bench reached, where there is one.
    fn turning_round(&self, itineraries: Vec<Itinerary>) -> Vec<Itinerary> {
        let Some(places) = &self.reached else {
            return itineraries;
        };
        let reached = itineraries.into_iter().zip(places);
        reached
            .map(|(itinerary, &place)| itinerary.reaching_a_bench(place))
            .collect()
    }
}

/// Where a trip may lead.
#[derive(Clone, Copy)]
enum Goal<'a> {
    /// To any stop but these, each as often as it weighs.
    AnyBut(&'a BTreeSet<usize>),
    /// To this stop, whatever it weighs.
    Only(usize),
}

/// How a party is at a stop as its next trip begins.
struct Stood {
    /// The way each companion faces.
    facings: Vec<Point>,
    /// Their places on the bench, where the stop is one.
    on_the_bench: Option<Vec<BenchPlace>>,
    /// Whether they sit there.
    sits: bool,
}

impl Planner<'_> {
    /// Trip `number` as looked at for the time `look`, from the stop `from` at `departs_s` on the
    /// walk clock, to its `goal`. None when no stop is one it can go to. `stood` is how the party was
    /// after the trip before; a first trip has none before it.
    fn plan(
        &self,
        number: u64,
        look: u64,
        from: usize,
        departs_s: f32,
        goal: Goal,
        stood: Option<&Stood>,
    ) -> Option<Trip> {
        let draw = self.band.draw.on(Topic::Trip).nth(number).retried(look);
        let (destination, route, junctions_m) = self.route(draw, from, goal)?;
        let centre = self.standing_point(destination);

        let mut single_file = None;
        let (slots, tracks, on_benches) = if self.town.streets.parties_keep_apart {
            let rows = self.kept_rows(number);
            let mut seats = seats_in_berths(&route, &rows);
            let on_benches = self.places_on_benches(&seats, [from, destination], stood);
            on_benches.bring_to_them(&mut seats);
            single_file = self.single_file(number, &rows, &route, &seats);
            let tracks = match &single_file {
                Some(file) => file.tracks(&route, &seats),
                None => tracks_from_rows(&route, &rows, &seats),
            };
            (rows.walking, tracks, on_benches)
        } else {
            let lane_m = self.town.streets.half_width_m;
            let slots = self.slots(
                draw,
                lane_m,
                self.most_abreast(draw),
                self.town.spacing.lag_m,
            );
            let rings = [self.standing_point(from), centre];
            let tracks = self.tracks_from_rings(&route, &slots, rings);
            (slots, tracks, OnBenches::default())
        };
        let front = FrontAt::of(&tracks, &slots);
        let itineraries = self.itineraries(tracks, &route, centre, stood);
        let mut itineraries = on_benches.turning_round(itineraries);
        if stood.is_none_or(|stood| stood.sits) {
            itineraries = on_benches.getting_up(itineraries);
        }
        let stages = self.stages(draw, &junctions_m, &front, &slots, &mut itineraries);
        let closed_s = itineraries
            .iter()
            .map(|one| one.seated_s() + one.arriving.lasts_s())
            .fold(0.0, f32::max);
        let (activity, dwell_s) = self.dwell(draw, destination);
        Some(Trip {
            number,
            departs_s,
            origin: from,
            destination,
            centre,
            route,
            slots,
            single_file,
            itineraries,
            stages,
            closed_s,
            stands_from_s: closed_s,
            activity,
            ends_s: closed_s + dwell_s,
            chases_clockwise: draw.on(Topic::Chase).chance(500),
        })
    }

    /// Each companion's way from its seat in the ring round `rings[0]` to its seat in the ring
    /// round `rings[1]`. It waits on its own seat until its row's turn to leave and goes to its own
    /// seat when it gets there, so no two stand on one point and no one cuts a corner of the route
    /// to their place in the file, however long the file.
    fn tracks_from_rings(&self, route: &Route, slots: &[Slot], rings: [Point; 2]) -> Vec<Track> {
        let seats = |seat: usize| rings.map(|middle| self.band.ring.seat_at(middle, seat));
        let in_file = slots.iter().enumerate();
        in_file
            .map(|(seat, slot)| Track::past_the_ends(route, slot.right_m, seats(seat)))
            .collect()
    }

    /// The rows of trip `number`. A party keeps its rows from trip to trip and leaves a berth the
    /// way it came, so on every other trip it has turned round, and each stays on its own spot
    /// while the party stands. Companions then never cross one another's way.
    fn kept_rows(&self, number: u64) -> Rows {
        let lane_m = self.town.streets.half_width_m;
        let walking_room_m = self.town.spacing.lag_m + self.town.spacing.turn_m;
        let abreast = self.most_abreast(self.band.draw);
        let walking = self.slots(self.band.draw, lane_m, abreast, walking_room_m);
        let spots = spots(&self.slots(self.band.draw, lane_m, abreast, 0.0), lane_m);
        if number.is_multiple_of(2) {
            return Rows { walking, spots };
        }
        Rows {
            walking: turned_round(walking, lane_m),
            spots: spots
                .into_iter()
                .map(|[right_m, ahead_m]| [-right_m, -ahead_m])
                .collect(),
        }
    }

    /// The places of the companions on the benches among the stops a trip leaves and reaches, by the
    /// `seats` they would have there without a bench. They leave the places in which they `stood`.
    fn places_on_benches(
        &self,
        seats: &[Vec<Point>; 2],
        [from, to]: [usize; 2],
        stood: Option<&Stood>,
    ) -> OnBenches {
        OnBenches {
            left: stood.map_or_else(
                || self.places_on_a_bench(&seats[0], from),
                |stood| stood.on_the_bench.clone(),
            ),
            reached: self.places_on_a_bench(&seats[1], to),
        }
    }

    /// None where the stop is no bench.
    fn places_on_a_bench(&self, seats: &[Point], stop_number: usize) -> Option<Vec<BenchPlace>> {
        let stop = self.town.streets.stops[stop_number];
        let (Some(bench), Some(berth)) = (stop.bench(), stop.berth) else {
            return None;
        };
        let to_the_right = if seats.len() > 1 {
            Some(bench::who_sits_to_the_right(seats, bench, berth))
        } else {
            let draw = self.band.draw.on(Topic::Seat).nth(stop_number as u64);
            draw.chance(500).then_some(0)
        };
        let seat_m = self.town.benches.seat_m;
        let companions = self.band.companions.iter().enumerate();
        let places = companions.map(|(seat, companion)| {
            let is_right = to_the_right == Some(seat);
            let right_m = if is_right { seat_m } else { -seat_m };
            let before = companion.before_seat;
            let before = before.expect("only who sits on benches goes to one");
            BenchPlace::of(bench, right_m, before)
        });
        Some(places.collect())
    }

    /// Each companion's way not yet walked, from how it stood to how it will stand. Before a first
    /// trip it stood as it would stand at the stop it leaves.
    fn itineraries(
        &self,
        tracks: Vec<Track>,
        route: &Route,
        centre: Point,
        stood: Option<&Stood>,
    ) -> Vec<Itinerary> {
        let (origin, _) = route.at(0.0, 0.0);
        let at_first = |track: &Track| {
            let against_its_way = track.heading_at(0.0).map(|part| -part);
            heading(track.place_at(0.0), origin).unwrap_or(against_its_way)
        };
        tracks
            .into_iter()
            .zip(&self.band.companions)
            .enumerate()
            .map(|(seat, (track, companion))| {
                let stood = stood.map_or_else(|| at_first(&track), |stood| stood.facings[seat]);
                let stands = standing_facing(track.next_seat(), centre, route);
                let swing_m = self.town.spacing.swing_m;
                Itinerary::new(track, companion.stepper, swing_m, [stood, stands])
            })
            .collect()
    }

    /// Where the party's ring stands at a stop.
    fn standing_point(&self, stop: usize) -> Point {
        let stop = self.town.streets.stops[stop];
        match stop.kind {
            StopKind::Plaza => self.band.spot.expect("ways into a plaza have its spots"),
            StopKind::StreetEnd
            | StopKind::Hall
            | StopKind::Bench(_)
            | StopKind::BenchToWaitOn(_) => {
                let node = self.town.streets.nodes[stop.node];
                stop.berth.map_or(node, |berth| berth.at)
            }
        }
    }

    /// A stop to go to, the nearer the likelier, the way there, and how far along it the party
    /// halts at each junction.
    fn route(&self, draw: Draw, from: usize, goal: Goal) -> Option<(usize, Route, Vec<f32>)> {
        let town = self.town;
        let streets = &town.streets;
        let detour = f32::from(town.rules.trips.detour_pm) / 1_000.0;
        let origin = streets.stops[from];
        let find_ways = || {
            streets.ways_from(origin.node, |lane| {
                let seems_longer = detour * draw.on(Topic::Detour).nth(lane as u64).unit();
                streets.lanes[lane].length_m() * (1.0 + seems_longer)
            })
        };
        // City trips along a shared lane can go straight to their berth without a graph search.
        let ways = std::cell::LazyCell::new(find_ways);
        let can_go_to = |stop: Stop| self.band.fits(stop) && streets.is_a_trip(origin, stop);
        let destination = match goal {
            Goal::Only(stop) => can_go_to(streets.stops[stop]).then_some(stop),
            Goal::AnyBut(taken) => town.choose_stop(draw.on(Topic::Destination), |index, stop| {
                if !taken.contains(&index) && can_go_to(stop) {
                    town.pull_over(index, || ways.cost[stop.node])
                } else {
                    0.0
                }
            }),
        }?;

        let to = streets.stops[destination];
        let start = self.standing_point(from);
        let (mut along, junctions_m) = match streets.short_way(origin, to) {
            Some(along) => (along, Vec::new()),
            None => self.way_over_the_nodes(&ways, [origin, to], start),
        };
        let mut points = vec![start];
        points.append(&mut along);
        points.push(self.standing_point(destination));
        Some((destination, Route::through(points), junctions_m))
    }

    /// The lane points from where the party turns off to `from` to where it turns off to `to` over
    /// the nodes of `ways`, and how far along a route from `start` it halts at each junction.
    fn way_over_the_nodes(
        &self,
        ways: &Ways,
        [from, to]: [Stop; 2],
        start: Point,
    ) -> (Vec<Point>, Vec<f32>) {
        let streets = &self.town.streets;
        let paths = streets.paths_to(ways, to.node);
        let along = paths.iter().flat_map(|(path, _)| path.iter().copied());
        let mut along: Vec<Point> = along.collect();
        let turn = |stop: Stop| {
            let node = streets.nodes[stop.node];
            stop.berth.map_or(node, |berth| berth.turn)
        };
        let node_along_m = start_at_turn(&mut along, turn(from));
        along.reverse();
        start_at_turn(&mut along, turn(to));
        along.reverse();

        let mut reached_m = distance(start, along[0]) + node_along_m;
        let mut junctions_m = Vec::new();
        for (path, node) in &paths {
            reached_m += path_length_m(path);
            if streets.halts_at_junctions && streets.is_junction(*node) {
                junctions_m.push(reached_m);
            }
        }
        (along, junctions_m)
    }

    fn most_abreast(&self, draw: Draw) -> usize {
        MAX_ABREAST - draw.on(Topic::Abreast).below(2)
    }

    /// Each companion's place in rows drawn from `draw`, of at most `abreast` in a lane `lane_m`
    /// wide and `room_m` farther apart than they need to be. The people start from the companion it
    /// draws, and the dogs come last.
    fn slots(&self, draw: Draw, lane_m: f32, abreast: usize, room_m: f32) -> Vec<Slot> {
        let first = draw.on(Topic::Order).below(self.band.people);
        let seats = (first..self.band.people)
            .chain(0..first)
            .chain(self.band.people..self.band.companions.len());
        let in_rows: Vec<usize> = seats.collect();
        let reaches_m: Vec<f32> = in_rows
            .iter()
            .map(|&seat| self.band.companions[seat].reach_m)
            .collect();
        let shoulders_m = self.town.spacing.shoulders_m;
        let rows = formation(&reaches_m, lane_m, abreast, room_m, shoulders_m);
        let mut slots: Vec<(usize, Slot)> = in_rows.into_iter().zip(rows).collect();
        slots.sort_by_key(|&(seat, _)| seat);
        slots.into_iter().map(|(_, slot)| slot).collect()
    }

    /// The walks of the front row between waits, from the seats to the seats. A party of two or
    /// more waits before each junction, in its own lane, once all of it is on its way.
    fn stages(
        &self,
        draw: Draw,
        junctions_m: &[f32],
        front: &FrontAt,
        slots: &[Slot],
        itineraries: &mut [Itinerary],
    ) -> Vec<Stage> {
        let mut stages = Vec::new();
        let (mut starts_s, mut from_m) = (0.0, front.sets_off_m);
        if self.band.companions.len() > 1 {
            for junction_m in junctions_m {
                let to_m = junction_m - self.town.streets.half_width_m;
                let on_its_way_m = to_m - from_m.max(front.all_left_m);
                let least_m = self.town.spacing.min_stage_m;
                if on_its_way_m < least_m || front.gathered_m - to_m < least_m {
                    continue;
                }
                let index = stages.len();
                let mut stage =
                    self.stage(draw, index, starts_s, [from_m, to_m], slots, itineraries);
                let pause = draw.on(Topic::Pause).nth(stages.len() as u64);
                stage.ends_s += pause.within(self.town.rules.trips.pause_s);
                (starts_s, from_m) = (stage.ends_s, to_m);
                stages.push(stage);
            }
        }
        let to_the_end = [from_m, front.gathered_m];
        let index = stages.len();
        stages.push(self.stage(draw, index, starts_s, to_the_end, slots, itineraries));
        stages
    }

    /// A walk that ends as the last companion stands. Each falls behind by a different length; in
    /// rows that are kept, each row does, so that those abreast stay level. All are at their full
    /// pace on one clock, which starts late enough for each to turn and take its first step.
    fn stage(
        &self,
        draw: Draw,
        index: usize,
        starts_s: f32,
        [from_m, to_m]: [f32; 2],
        slots: &[Slot],
        itineraries: &mut [Itinerary],
    ) -> Stage {
        let length_m = to_m - from_m;
        let lags = draw.on(Topic::Lag).nth(index as u64);
        let rows: Vec<Option<RowWalk>> = (0..slots.len())
            .map(|seat| {
                let lag_m = if self.band.companions.len() > 1 {
                    lags.nth(self.lag_number(slots, seat)).unit() * self.town.spacing.lag_m
                } else {
                    0.0
                };
                let lag_share = (lag_m / length_m).min(MAX_LAG_SHARE);
                let pace_m_s = self.band.pace_m_s * (1.0 - lag_share);
                self.row_walk(seat, [from_m, to_m], pace_m_s, slots, itineraries)
            })
            .collect();
        let late_s = itineraries
            .iter()
            .zip(&rows)
            .filter_map(|(itinerary, row)| Some(itinerary.turns_first_s() - row.as_ref()?.leaves_s))
            .fold(0.0, f32::max);
        let arrives_s: Vec<f32> = itineraries
            .iter_mut()
            .zip(rows)
            .map(|(itinerary, row)| {
                let Some(row) = row else {
                    return starts_s;
                };
                let row = row.delayed(starts_s + late_s);
                itinerary.walk_in(row);
                row.stands_s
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

    /// How the row of the companion in `seat` goes as the party's front goes over `front_m`, timed
    /// from when the front would be under way at full pace. None when it does not walk then.
    fn row_walk(
        &self,
        seat: usize,
        front_m: [f32; 2],
        pace_m_s: f32,
        slots: &[Slot],
        itineraries: &[Itinerary],
    ) -> Option<RowWalk> {
        let back_m = slots[seat].back_m;
        let along_m = itineraries[seat].along_behind(back_m, front_m)?;
        let is_abreast =
            |other: usize| self.town.streets.parties_keep_apart && slots[other].back_m == back_m;
        let strides_m = (0..slots.len())
            .filter(|&other| other == seat || is_abreast(other))
            .filter_map(|other| itineraries[other].strides_m(along_m))
            .reduce(|longest_m, own_m| [0, 1].map(|end| longest_m[end].max(own_m[end])));
        let waits_s = (along_m[0] + back_m - front_m[0]) / pace_m_s;
        Some(RowWalk::over(along_m, pace_m_s, strides_m).delayed(waits_s))
    }

    /// The number of the draw of a companion's lag: its own, or its row's in rows that are kept.
    fn lag_number(&self, slots: &[Slot], seat: usize) -> u64 {
        if !self.town.streets.parties_keep_apart {
            return seat as u64;
        }
        let ahead = slots
            .iter()
            .filter(|other| other.back_m < slots[seat].back_m);
        ahead.count() as u64
    }

    /// What the party does once it is there, and for how long.
    fn dwell(&self, draw: Draw, destination: usize) -> (Activity, f32) {
        let stop = self.town.streets.stops[destination];
        if stop.is_only_to_wait_on() {
            return (Activity::Sit, bench::visit_s(1.0));
        }
        if stop.is_before_a_bench() {
            let pieces = draw.on(Topic::Dwell).within(self.town.benches.pieces);
            return (Activity::Sit, bench::visit_s(pieces.round()));
        }
        let rules = &self.town.rules.activities;
        let may_play = stop.kind == StopKind::Plaza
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

/// Why the ways of an area have no room for its people.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoStopLeft {
    /// As many groups as places for them, or more.
    ForAnyGroupToGoTo { groups: usize, places: usize },
    /// Those `before` it have a place to go to, and the next of the `parties` has none.
    ForOneParty { before: usize, parties: usize },
}

impl fmt::Display for NoStopLeft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ForAnyGroupToGoTo { groups, places } => write!(
                f,
                "it has {groups} groups and {places} places for groups, and none of them goes \
                 anywhere unless a place is left over"
            ),
            Self::ForOneParty { before, parties } => write!(
                f,
                "{before} of its {parties} parties find a place to go to, and the next one none"
            ),
        }
    }
}

impl Error for NoStopLeft {}

/// The people and dogs of one area, whether they find room there or not.
#[derive(Default)]
struct Residents {
    /// In order of their ids.
    walkers: Vec<Walker>,
    parties: Vec<PartyList>,
}

impl Residents {
    /// The `people` of an area, numbered from `free`.
    fn numbered_from(
        free: FreeNumbers,
        people: u16,
        table: &TableLayout,
        rules: &ResidentRules,
    ) -> Self {
        let census = Census::take(people, free.household, rules, &table.walkers.life);
        let (walkers, parties) = census.into_town(free, rules);
        Self { walkers, parties }
    }

    /// Takes in those of a later area, who keep their numbers and their parties.
    fn take_in(&mut self, others: Self) {
        let here = self.walkers.len();
        let moved = |members: Vec<usize>| members.into_iter().map(|member| here + member).collect();
        self.walkers.extend(others.walkers);
        self.parties
            .extend(others.parties.into_iter().map(|party| PartyList {
                people: moved(party.people),
                dogs: moved(party.dogs),
            }));
    }

    /// How many people, without the dogs, are numbered before `member`.
    fn people_before(&self, member: usize) -> usize {
        let before = self.walkers[..member].iter();
        before.filter(|walker| walker.role != Role::Dog).count()
    }
}

/// Everyone who lives in one area. They never leave its ways, and nobody else comes there, so its
/// parties choose, wait and look out for each other among themselves.
struct AreaLife {
    town: Town,
    /// In order of their ids. There is a gap before those of an area that lives with this one.
    residents: Vec<Walker>,
    parties: Vec<Party>,
    /// Each resident's party and its place among the companions.
    seats: Vec<(usize, usize)>,
}

impl AreaLife {
    /// The life of `residents` in `town` at 0 on the walk clock.
    fn of(town: Town, residents: Residents, rules: &ResidentRules) -> Result<Self, NoStopLeft> {
        // Every party needs a plaza spot, even if its first trip ends elsewhere.
        if !town.has_the_spots_it_needs() {
            return Ok(Self {
                town,
                residents: Vec::new(),
                parties: Vec::new(),
                seats: Vec::new(),
            });
        }
        let people_before: Vec<usize> = (residents.parties.iter())
            .map(|list| residents.people_before(list.people[0]))
            .collect();
        let Residents {
            walkers: residents,
            parties: lists,
        } = residents;
        let groups = lists.iter().filter(|list| list.members().count() > 1);
        let groups = groups.count();
        if let Some(places) = town
            .places_for_groups()
            .filter(|&places| groups > 0 && places <= groups)
        {
            return Err(NoStopLeft::ForAnyGroupToGoTo { groups, places });
        }
        let mut seats = vec![(0, 0); residents.len()];
        let mut parties = Vec::with_capacity(lists.len());
        let mut taken = BTreeSet::new();
        for (index, list) in lists.iter().enumerate() {
            let members: Vec<usize> = list.members().collect();
            for (seat, &member) in members.iter().enumerate() {
                seats[member] = (index, seat);
            }
            let walkers: Vec<&Walker> = members.iter().map(|&member| &residents[member]).collect();
            let spot = town.spot_of(index);
            let band = Band::of(&walkers, spot, &town.spacing, rules);
            let trip = Party::choose_first_trip(&town, &band, &parties, &taken).ok_or(
                NoStopLeft::ForOneParty {
                    before: index,
                    parties: lists.len(),
                },
            )?;
            if town.is_one_partys(trip.destination) {
                taken.insert(trip.destination);
            }
            parties.push(Party {
                first_person: list.people[0],
                people_before: people_before[index],
                band,
                trip,
                waited: 0,
            });
        }
        Ok(Self {
            town,
            residents,
            parties,
            seats,
        })
    }

    /// Which of the residents `walker` is, if they live here.
    fn member(&self, walker: WalkerId) -> Option<usize> {
        let by_id = |resident: &Walker| resident.id;
        self.residents.binary_search_by_key(&walker, by_id).ok()
    }

    /// How many people live here, without their dogs.
    fn people(&self) -> usize {
        self.parties.iter().map(|party| party.band.people).sum()
    }

    /// The parties whose first person is among the `shown` of every `of` people, each as a whole.
    fn parties_among(&self, shown: u16, of: u16) -> impl Iterator<Item = bool> {
        let shown_here = usize::from(shown) * self.people();
        let parties = self.parties.iter();
        parties.map(move |party| party.people_before * usize::from(of) < shown_here)
    }

    /// Brings every party to the trip it is on at `clock_s`, which never runs back. Trips are
    /// planned in the order in which the ones before them end, so that each party finds the stops
    /// as they are at that time, however far the clock jumps.
    fn advance(&mut self, clock_s: f32) {
        while let Some(index) = self.first_to_finish_by(clock_s) {
            self.go_on(index);
        }
    }

    /// The party whose trip ends first, if it has ended by `clock_s`.
    fn first_to_finish_by(&self, clock_s: f32) -> Option<usize> {
        let ends = self.parties.iter().map(|party| party.trip.over_s());
        ends.enumerate()
            .filter(|&(_, over_s)| over_s <= clock_s)
            .min_by(|(_, a), (_, b)| a.total_cmp(b))
            .map(|(index, _)| index)
    }

    /// Sends the party numbered `index` on its next trip, one that meets nobody. When the trips
    /// it looks at all do, it goes and sits down where its area has a bench to wait on, once it has
    /// stood for long, or goes on waiting in its place and looks again. It stays a little longer when
    /// every other stop is taken.
    fn go_on(&mut self, index: usize) {
        let over_s = self.parties[index].trip.over_s();
        let taken = self.taken_stops(index, over_s);
        let party = &self.parties[index];
        let planner = Planner {
            town: &self.town,
            band: &party.band,
        };
        let (number, from) = (party.trip.number + 1, party.trip.destination);
        let first_look = party.waited * TRIPS_LOOKED_AT;
        let stood = Stood {
            facings: (0..party.band.companions.len())
                .map(|seat| party.trip.standing_facing(seat))
                .collect(),
            on_the_bench: (0..party.band.companions.len())
                .map(|seat| party.trip.bench_place(seat).copied())
                .collect(),
            sits: party.trip.activity == Activity::Sit,
        };
        let plan = |look, goal| planner.plan(number, look, from, over_s, goal, Some(&stood));
        let is_free = |trip: &Trip| self.route_is_free(index, trip, over_s);
        let (has_somewhere_to_go, free) = {
            let mut trips = (first_look..first_look + TRIPS_LOOKED_AT)
                .map_while(|look| plan(look, Goal::AnyBut(&taken)))
                .peekable();
            let has_somewhere_to_go = trips.peek().is_some();
            (has_somewhere_to_go, trips.find(is_free))
        };
        let has_stood_long = party.trip.stood_s() >= self.town.benches.stands_waiting_s;
        let free = free.or_else(|| {
            let benches = self.town.benches_to_wait_on();
            let mut benches = benches.filter(|bench| has_stood_long && !taken.contains(bench));
            benches.find_map(|bench| plan(first_look, Goal::Only(bench)).filter(is_free))
        });
        let party = &mut self.parties[index];
        match free {
            Some(trip) => {
                party.trip = trip;
                party.waited = 0;
            }
            None if has_somewhere_to_go => {
                party.trip.stay_on(WAIT_S);
                party.waited += 1;
                if party.waited == WAITS_BEFORE_WARNING {
                    warn!(
                        "Home life: party {index} of {} has waited {WAITS_BEFORE_WARNING} times for \
                         a free way and waits on",
                        self.town.name
                    );
                }
            }
            None => party.trip.stay_on(STAY_ON_S),
        }
    }

    fn route_is_free(&self, index: usize, trip: &Trip, from_s: f32) -> bool {
        let outing = Outing {
            band: &self.parties[index].band,
            trip,
        };
        let others = self.parties.iter().enumerate();
        let others = others.filter_map(|(other, party)| (other != index).then_some(party));
        self.town.is_free(outing, others, from_s)
    }

    /// The stops that parties other than the one numbered `index` have to themselves at `at_s`:
    /// where each is going, and where it has not all left yet.
    fn taken_stops(&self, index: usize, at_s: f32) -> BTreeSet<usize> {
        let mut taken = BTreeSet::new();
        for (other, party) in self.parties.iter().enumerate() {
            if other == index {
                continue;
            }
            let trip = &party.trip;
            taken.insert(trip.destination);
            if at_s < trip.all_left_s() {
                taken.insert(trip.origin);
            }
        }
        taken.retain(|&stop| self.town.is_one_partys(stop));
        taken
    }
}

/// Everyone on the streets for one Home visit, area by area.
#[derive(Resource)]
pub struct StreetLife {
    /// Only those with people. The parties are numbered through all of them in this order. The
    /// walkers' ids rise in each.
    areas: Vec<AreaLife>,
    /// The children's groups, numbered after all of those.
    playgrounds: Option<Playgrounds>,
    /// Of how many people the number to show is said.
    counted_of: u16,
    visits: visits::HouseVisits,
    free: FreeNumbers,
}

/// The number and the name of each area whose people live with another one, and that one's name.
fn guests_and_hosts(areas: &[Area]) -> Vec<(usize, String, String)> {
    let guests = areas.iter().enumerate().filter_map(|(index, area)| {
        let host = &areas[area.lives_with?];
        Some((index, area.name.clone(), host.name.clone()))
    });
    guests.collect()
}

impl StreetLife {
    /// The street life on the Table's own lanes.
    #[cfg(test)]
    pub fn of(table: &TableLayout, residents: &ResidentRules) -> Self {
        let areas = vec![Area::whole(Streets::of(table))];
        Self::on(table, areas, residents).expect("the Table's stops take any number")
    }

    /// The street life of `areas`, at 0 on the walk clock. In an area without ways, or without room
    /// for its people, nobody walks, and that moves nobody of the others: each planned area takes
    /// its numbers first. It fails when no area has room.
    pub fn on(
        table: &TableLayout,
        areas: Vec<Area>,
        residents: &ResidentRules,
    ) -> Result<Self, NoStopLeft> {
        let mut free = FreeNumbers::default();
        let mut homes: Vec<Residents> = Vec::with_capacity(areas.len());
        for (index, area) in areas.iter().enumerate() {
            let people = area.people.unwrap_or(residents.people);
            let its_own = Residents::numbered_from(free, people, table, residents);
            free = free.after(&its_own.walkers);
            homes.push(Residents::default());
            homes[area.lives_with.unwrap_or(index)].take_in(its_own);
        }
        let guests = guests_and_hosts(&areas);
        let mut settled: Vec<AreaLife> = Vec::with_capacity(areas.len());
        let mut without_room = None;
        for (index, (area, its_own)) in areas.into_iter().zip(homes).enumerate() {
            let Some(streets) = area.streets else {
                continue;
            };
            let town = Town::of(table, area.name.clone(), streets, residents);
            match AreaLife::of(town, its_own, residents) {
                Ok(life) => settled.push(life),
                Err(error) => {
                    report_empty(index, &area.name, &error);
                    without_room = Some(error);
                }
            }
        }
        for (index, guest, host) in guests {
            if settled.iter().all(|life| life.town.name != host) {
                report_empty(index, &guest, &format!("they live with {host}"));
            }
        }
        match without_room {
            Some(error) if settled.is_empty() => Err(error),
            _ => Ok(Self {
                visits: visits::HouseVisits::on(table, &settled),
                areas: settled,
                playgrounds: None,
                counted_of: residents.people,
                free,
            }),
        }
    }

    /// The same with the groups of `plan` beside the playgrounds. Nobody of the areas moves for them.
    pub fn with_playgrounds(self, plan: PlayPlan, residents: &ResidentRules) -> Self {
        Self {
            playgrounds: Some(Playgrounds::of(plan, self.free, residents)),
            ..self
        }
    }

    /// The names of the pieces that the children use, in the order of their numbers.
    pub(super) fn play_pieces(&self) -> &[String] {
        self.playgrounds.as_ref().map_or(&[], Playgrounds::pieces)
    }

    /// Brings the children's groups to `clock_s`, which never runs back. `shown` says for each party
    /// of the streets whether it shows.
    pub(super) fn advance_play(
        &mut self,
        clock_s: f32,
        shown: &[bool],
        equipment: &mut impl Equipment,
    ) {
        let before = self.parties_of_the_areas();
        if let Some(playgrounds) = &mut self.playgrounds {
            let shown = shown.iter().copied().skip(before);
            playgrounds.advance(clock_s, shown, equipment);
        }
    }

    /// The seat of a play piece that `walker` is on, or on its way onto or off, and how.
    pub(super) fn ride_of(&self, walker: WalkerId, clock_s: f32) -> Option<(Seat, OnPiece)> {
        self.playgrounds.as_ref()?.ride_of(walker, clock_s)
    }

    /// The height over the root of the floor under `walker`, where their group has one of its own.
    pub(super) fn own_floor_m(&self, walker: WalkerId) -> Option<f32> {
        let (playgrounds, (group, _)) = self.play_place_of(walker)?;
        playgrounds.floor_m(group)
    }

    /// The children's group of `walker` and their place in it.
    fn play_place_of(&self, walker: WalkerId) -> Option<(&Playgrounds, (usize, usize))> {
        let playgrounds = self.playgrounds.as_ref()?;
        Some((playgrounds, playgrounds.place_of(walker)?))
    }

    fn parties_of_the_areas(&self) -> usize {
        self.areas.iter().map(|area| area.parties.len()).sum()
    }

    /// The life of the first area, for the tests that look into a single one.
    #[cfg(test)]
    fn first(&self) -> &AreaLife {
        &self.areas[0]
    }

    #[cfg(test)]
    fn first_mut(&mut self) -> &mut AreaLife {
        &mut self.areas[0]
    }

    /// The name of the area `walker` lives in.
    #[cfg(test)]
    pub(in crate::home) fn area_of(&self, walker: WalkerId) -> &str {
        &self.areas[self.home_of(walker).0].town.name
    }

    /// The walkers area by area, in each in order of their ids, and at last the groups beside the
    /// playgrounds.
    pub fn walkers(&self) -> impl Iterator<Item = &Walker> {
        let residents = self.areas.iter().flat_map(|area| &area.residents);
        residents.chain(self.playgrounds.iter().flat_map(Playgrounds::walkers))
    }

    /// The numbers after the highest of a walker, for those who do not walk the streets. How many
    /// walkers there are does not say: an area that stays empty leaves a gap in their numbers.
    pub fn free_ids(&self) -> impl Iterator<Item = WalkerId> + use<> {
        let first = (self.walkers().map(|walker| walker.id.0 + 1))
            .max()
            .unwrap_or(0);
        (first..).map(WalkerId)
    }

    pub fn headcount(&self) -> Headcount {
        let play_groups = self.playgrounds.iter();
        let at_play = play_groups.clone().flat_map(Playgrounds::walkers).count();
        let in_the_areas: usize = self.areas.iter().map(AreaLife::people).sum();
        let people = in_the_areas + at_play;
        let parties = self.areas.iter().flat_map(|area| &area.parties);
        Headcount {
            people,
            dogs: self.walkers().count() - people,
            groups: parties.filter(|party| party.band.people > 1).count()
                + play_groups.map(Playgrounds::groups).sum::<usize>(),
        }
    }

    /// Brings every party to the trip it is on at `clock_s`, which never runs back.
    pub fn advance(&mut self, clock_s: f32) {
        for area in &mut self.areas {
            area.advance(clock_s);
        }
    }

    /// The number of `walker`'s area, and which of its residents they are.
    fn home_of(&self, walker: WalkerId) -> (usize, usize) {
        let mut areas = self.areas.iter().enumerate();
        areas
            .find_map(|(index, area)| Some((index, area.member(walker)?)))
            .unwrap_or_else(|| panic!("{walker:?} lives in no area"))
    }

    /// `walker`'s area, their party in it and their place among the companions.
    fn place_of(&self, walker: WalkerId) -> (&AreaLife, &Party, usize) {
        let (area, member) = self.home_of(walker);
        let area = &self.areas[area];
        let (party, seat) = area.seats[member];
        (area, &area.parties[party], seat)
    }

    /// Where `walker` is at `clock_s`, to which the streets have advanced.
    pub fn moment(&self, walker: WalkerId, clock_s: f32) -> Moment {
        if let Some((playgrounds, place)) = self.play_place_of(walker) {
            return playgrounds.moment(place, clock_s);
        }
        let (area, party, seat) = self.place_of(walker);
        party.moment(&area.town, seat, clock_s)
    }

    /// Where `walker` will be at `clock_s`, as far as that is planned: at the end of its trip it
    /// stays where it is.
    pub(in crate::home) fn foreseen(&self, walker: WalkerId, clock_s: f32) -> Moment {
        if let Some((playgrounds, place)) = self.play_place_of(walker) {
            return playgrounds.moment(place, clock_s);
        }
        let (area, party, seat) = self.place_of(walker);
        party.moment(&area.town, seat, clock_s.min(party.trip.over_s()))
    }

    /// Where `walker` stands to sit down, if their party goes to a bench or is on one.
    pub(in crate::home) fn before_its_bench(&self, walker: WalkerId) -> Option<Point> {
        if self.play_place_of(walker).is_some() {
            return None;
        }
        let (_, party, seat) = self.place_of(walker);
        let place = party.trip.bench_place(seat)?;
        Some(place.stands)
    }

    /// For each party whether it shows when `shown` of the people `residents.ron` counts are to:
    /// when its first person is among the first `shown`. An area with more or fewer people shows
    /// the same share of them. A party shows as a whole, so there may be a few people more. The
    /// children's groups show while more than half of the people do, so they are gone at night.
    pub fn parties_among(&self, shown: u16) -> impl Iterator<Item = bool> {
        let areas = self.areas.iter();
        let play_groups = self.playgrounds.as_ref().map_or(0, Playgrounds::groups);
        let is_day = u32::from(shown) * 2 > u32::from(self.counted_of);
        areas
            .flat_map(move |area| area.parties_among(shown, self.counted_of))
            .chain(std::iter::repeat_n(is_day, play_groups))
    }

    /// How high the ground is at `at`, from the deck at 0 to the stair strips' top at 1.
    pub fn strip_rise(&self, at: Point) -> f32 {
        let rises = self
            .areas
            .iter()
            .map(|area| area.town.streets.strip_rise(at));
        rises.fold(0.0, f32::max)
    }

    /// The height over the root of the drawn step under `at`, if the ways climb one there.
    pub fn step_height_m(&self, at: Point) -> Option<f32> {
        let mut areas = self.areas.iter();
        areas.find_map(|area| area.town.streets.step_height_m(at))
    }

    /// The stop the party of `walker` is on its way to, or stands in.
    #[cfg(test)]
    pub(in crate::home) fn destination_of(&self, walker: WalkerId) -> Stop {
        let (area, party, _) = self.place_of(walker);
        area.town.streets.stops[party.trip.destination]
    }

    /// How many trips `walker`'s party has begun after 0 and ended by `clock_s`, to which the
    /// streets have advanced. The first trip of all is under way at 0.
    #[cfg(test)]
    pub(in crate::home) fn trips_ended(&self, walker: WalkerId, clock_s: f32) -> u64 {
        let (_, party, _) = self.place_of(walker);
        let trip = &party.trip;
        if clock_s - trip.departs_s >= trip.closed_s {
            trip.number
        } else {
            trip.number.saturating_sub(1)
        }
    }

    /// The number of the party `walker` travels with. Someone alone is a party.
    pub(in crate::home) fn party_of(&self, walker: WalkerId) -> usize {
        if let Some((_, (group, _))) = self.play_place_of(walker) {
            return self.parties_of_the_areas() + group;
        }
        let (area, member) = self.home_of(walker);
        let before = self.areas[..area].iter().map(|area| area.parties.len());
        before.sum::<usize>() + self.areas[area].seats[member].0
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

/// The shipped residents, more of them: the planner's tests read it at 200 people, the size their
/// bounds on shares and parties were set for.
#[cfg(test)]
pub(in crate::home) fn planner_residents() -> ResidentRules {
    ResidentRules {
        people: 200,
        ..ResidentRules::as_written()
    }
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
    let rules = planner_residents();
    let town = Town {
        name: "the only area".to_owned(),
        pulls: stop_pulls(&streets, &table.walkers.life.trips, 0),
        benches: rules.benches,
        streets,
        spots: Vec::new(),
        spacing: Spacing::of(&table.walkers.life, &rules),
        rules: table.walkers.life.clone(),
        fastest_m_s: rules.fastest_pace_m_s(),
    };
    let stops = &town.streets.stops;
    assert_eq!(stops.len(), 2);
    assert!(stops.iter().all(|stop| stop.kind == StopKind::StreetEnd));
    let free = FreeNumbers::default();
    let census = Census::take(rules.people, free.household, &rules, &town.rules);
    let (residents, lists) = census.into_town(free, &rules);
    let list = lists
        .iter()
        .find(|list| !list.dogs.is_empty())
        .expect("a household walking its dog");
    let walkers: Vec<_> = list
        .people
        .iter()
        .chain(&list.dogs)
        .map(|&i| &residents[i])
        .collect();
    assert!(walkers.iter().any(|w| w.role != Role::Dog));
    assert!(walkers.iter().any(|w| w.role == Role::Dog));

    let mut points = path.to_vec();
    for (from, stop) in stops.iter().enumerate() {
        assert_eq!(town.streets.nodes[stop.node], points[0]);
        // There is no plaza. Zero departure keeps boundary clocks exact.
        let band = Band::of(&walkers, None, &town.spacing, &rules);
        let trip = Planner {
            town: &town,
            band: &band,
        }
        .plan(0, 0, from, 0.0, Goal::AnyBut(&BTreeSet::new()), None)
        .expect("the other end");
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
        let party = Party {
            first_person: list.people[0],
            people_before: 0,
            band,
            trip,
            waited: 0,
        };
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
        let itinerary = &trip.itineraries[seat];
        if itinerary.leaves_s() > 0.0 {
            assert_eq!(departure.state.activity, Activity::Wait);
            assert_eq!(departure.state.speed_mps, 0.0);
        }
        let leaving = sample(itinerary.leaves_s());
        near(leaving.at, origin);
        assert_eq!(leaving.state.activity, Activity::Walk);

        for (index, pair) in trip.stages.windows(2).enumerate() {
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
                assert_eq!(m.state.ends_s, itinerary.walks[index + 1].row.leaves_s);
            }
            // Walks are half-open. As it leaves, the next walk owns the pose.
            let leaves = itinerary.walks[index + 1].row.leaves_s;
            assert!(leaves >= stage.ends_s);
            let resumed = sample(leaves);
            near(resumed.at, target);
            assert_eq!(resumed.state.activity, Activity::Walk);
            assert_eq!(resumed.state.started_s, leaves);
            assert!(resumed.state.speed_mps > 0.0);
        }

        // Straddle each join to witness the actual headings on both legs, farther from it than
        // the facing swings round it.
        let clear_m = town.spacing.swing_m + 1.0;
        for i in 1..points.len() - 1 {
            let join = path_length_m(&points[..=i]);
            for off_m in [-clear_m, -1.0, 0.0, 1.0, clear_m] {
                let along = join + off_m;
                let clock = trip.reaches_s(seat, along + slot.back_m);
                let m = sample(clock);
                let (at, facing) = expected.at(along, slot.right_m);
                near(m.at, at);
                if off_m.abs() == clear_m {
                    assert_eq!(m.facing, facing);
                }
            }
        }

        let destination = self.band.ring.seat_at(trip.centre, seat);
        let final_stage = trip.stages.last().unwrap();
        let turned_s = trip
            .itineraries
            .iter()
            .map(|one| one.seated_s() + one.arriving.lasts_s());
        assert_eq!(turned_s.fold(0.0, f32::max), trip.closed_s);
        near(sample(final_stage.arrives_s[seat]).at, destination);
        let seated = sample(itinerary.seated_s());
        near(seated.at, destination);
        if itinerary.seated_s() < trip.closed_s {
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
    use std::collections::BTreeMap;

    use super::*;
    use crate::home::{
        city_scale::CityScale,
        crowd::{BenchSeat, Block, CITY_HALF_WIDTH_M},
        layout::{Place, builtin_table},
    };

    /// The room between shoulders on the old Table, in its metres.
    fn shoulders_m() -> f32 {
        ResidentRules::as_written().body_room.shoulders_m
    }

    /// The Home walk clock through the first five minutes of a visit, twice a second.
    fn five_minutes() -> impl Iterator<Item = f32> {
        (0..600_u16).map(|half_second| f32::from(half_second) * 0.5)
    }

    fn life() -> StreetLife {
        StreetLife::of(&builtin_table(), &planner_residents())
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
        life.first()
            .parties
            .iter()
            .map(|party| {
                let seats = 0..party.band.companions.len();
                let moments = seats.map(|seat| party.moment(&life.first().town, seat, clock_s));
                (party, moments.collect())
            })
            .collect()
    }

    fn is_speaking(moment: &Moment) -> bool {
        moment.state.talk == Talk::Speaker
    }

    /// How long `party` is standing in one file: every body end to end, each with a lag behind it.
    fn single_file_m(party: &Party, lag_m: f32) -> f32 {
        let companions = party.band.companions.iter();
        companions
            .map(|companion| companion.reach_m * 2.0 + lag_m + shoulders_m())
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

    /// Everything a walker is, as far as two visits must agree on it.
    fn everyone(life: &StreetLife) -> Vec<Walker> {
        life.walkers().cloned().collect()
    }

    #[test]
    fn a_visit_gives_every_walker_the_same_figure_again() {
        let (first, second) = (life(), life());
        assert_eq!(everyone(&first), everyone(&second));
    }

    #[test]
    fn every_walker_has_a_figure_of_its_kind_and_stride_and_reach_in_step_with_its_height() {
        let residents = planner_residents();
        let life = life();
        for walker in life.walkers() {
            let figure = &residents.figures[walker.figure];
            assert_eq!(figure.kind, kind_of(walker.id, walker.role), "{walker:?}");
            let grown = walker.height_m / figure.height_m;
            assert_eq!(walker.size, grown, "{walker:?}");
            assert_eq!(walker.cycle_m, figure.cycle_m * grown, "{walker:?}");
            assert_eq!(walker.reach_m, figure.reach_m * grown, "{walker:?}");
            if walker.role != Role::Adult {
                assert_eq!(walker.height_m, figure.height_m, "{walker:?}");
            }
            assert_eq!(walker.body.is_none(), walker.role == Role::Dog);
        }
        // Every one of the figures walks somewhere.
        let worn: BTreeSet<usize> = life.walkers().map(|walker| walker.figure).collect();
        assert!(worn.into_iter().eq(0..residents.figures.len()));
    }

    /// The walkers of each party, by the party's number.
    fn companions_of(life: &StreetLife) -> Vec<Vec<&Walker>> {
        let mut companions = vec![Vec::new(); life.first().parties.len()];
        for (walker, &(party, _)) in life.walkers().zip(&life.first().seats) {
            companions[party].push(walker);
        }
        companions
    }

    #[test]
    fn grown_people_are_of_the_spread_most_of_the_middle_and_no_two_companions_alike() {
        let residents = ResidentRules {
            people: 1_000,
            ..ResidentRules::as_written()
        };
        let heights = &residents.heights;
        let life = StreetLife::of(&builtin_table(), &residents);
        let is_grown = |walker: &&Walker| walker.role == Role::Adult;
        for party in companions_of(&life) {
            let grown: Vec<f32> = party
                .into_iter()
                .filter(is_grown)
                .map(|walker| walker.height_m)
                .collect();
            for (index, &height_m) in grown.iter().enumerate() {
                for &other_m in &grown[index + 1..] {
                    let differ_m = (height_m - other_m).abs();
                    assert!(differ_m >= heights.apart_m - 1e-4, "{grown:?}");
                }
            }
        }
        let within = heights.shortest_m()..=heights.tallest_m();
        let grown: Vec<f32> = life
            .walkers()
            .filter(is_grown)
            .map(|walker| walker.height_m)
            .collect();
        assert!(grown.iter().all(|height_m| within.contains(height_m)));
        let middle = &heights.bands[1];
        let middling = grown
            .iter()
            .filter(|&&height_m| (middle.from_m..=middle.to_m).contains(&height_m));
        assert!(middling.count() * 2 > grown.len());
    }

    #[test]
    fn a_party_walks_at_the_pace_of_its_shortest_person_and_dogs_do_not_count() {
        let residents = planner_residents();
        let life = life();
        for (party, companions) in life.first().parties.iter().zip(companions_of(&life)) {
            let people = companions.iter().filter(|walker| walker.role != Role::Dog);
            let shortest_m = people.map(|walker| walker.height_m);
            let shortest_m = shortest_m.fold(f32::INFINITY, f32::min);
            assert_eq!(party.band.pace_m_s, residents.pace_of_m_s(shortest_m));
        }
    }

    #[test]
    fn in_the_city_a_person_is_the_declared_number_of_times_as_large_and_as_fast() {
        let scale = CityScale::shipped();
        let written = ResidentRules::as_written();
        let city = ResidentRules::shipped();
        for id in (0..200).map(WalkerId) {
            let [own, in_city] = [&written, &city].map(|rules| crew_member(id, rules));
            let follows =
                |of_city: f32, of_table: f32| (of_city - scale.metres(of_table)).abs() < 1e-3;
            assert!(follows(in_city.height_m, own.height_m), "{id:?}");
            assert!(follows(in_city.cycle_m, own.cycle_m), "{id:?}");
            assert!(follows(in_city.reach_m, own.reach_m), "{id:?}");
            assert!(follows(in_city.pace_m_s, own.pace_m_s), "{id:?}");
            assert!(follows(in_city.size, own.size), "{id:?}");
        }
    }

    #[test]
    fn no_figure_is_twice_in_one_party_and_a_party_has_at_most_one_child() {
        for people in [60, 200, 1_000] {
            let residents = ResidentRules {
                people,
                ..ResidentRules::as_written()
            };
            let life = StreetLife::of(&builtin_table(), &residents);
            for party in &companions_of(&life) {
                let figures: BTreeSet<usize> = party.iter().map(|walker| walker.figure).collect();
                assert_eq!(figures.len(), party.len(), "twins in {party:?}");
                let children = party.iter().filter(|walker| walker.role == Role::Child);
                assert!(children.count() <= 1, "{party:?}");
            }
            assert!(life.walkers().any(|walker| walker.role == Role::Child));
        }
    }

    #[test]
    fn the_citys_own_sizes_heights_pace_and_count_change_no_walker() {
        let residents = ResidentRules::as_written();
        let mut other = builtin_table();
        other.walkers.count = 7;
        other.walkers.speed_cm_s = 900;
        other.walkers.visible.dawn_pm = 0;
        other.walkers.life.people_scale = 9;
        other.walkers.life.heights = HeightRules {
            adult_cm: [900, 901],
            child_cm: [800, 801],
            dog_cm: [700, 701],
        };
        other.walkers.life.build_pm = Builds {
            slim: [2_000; 2],
            usual: [3_000; 2],
            broad: [4_000; 2],
        };
        let mut plain = StreetLife::of(&builtin_table(), &residents);
        let mut changed = StreetLife::of(&other, &residents);
        assert_eq!(everyone(&plain), everyone(&changed));
        for clock_s in five_minutes() {
            plain.advance(clock_s);
            changed.advance(clock_s);
            assert_eq!(moments(&plain, clock_s), moments(&changed, clock_s));
        }
    }

    #[test]
    fn residents_walk_at_the_real_pace_with_the_true_lag() {
        let residents = ResidentRules::as_written();
        assert!((residents.pace_of_m_s(residents.pace_height_m) - 1.4).abs() < 1e-6);
        assert!((life().first().town.spacing.lag_m - 0.6).abs() < 1e-6);
    }

    #[test]
    fn hall_crews_wear_every_adults_figure() {
        let residents = ResidentRules::as_written();
        let worn: BTreeSet<usize> = (0..1_000)
            .map(|id| crew_member(WalkerId(id), &residents).figure)
            .collect();
        let adults = residents
            .figures
            .iter()
            .enumerate()
            .filter_map(|(index, figure)| {
                matches!(figure.kind, Kind::Woman | Kind::Man).then_some(index)
            });
        assert!(worn.into_iter().eq(adults));
    }

    #[test]
    fn the_figure_draws_come_after_every_other_so_no_other_draw_moved() {
        let earlier = [
            Topic::Household,
            Topic::Size,
            Topic::Children,
            Topic::Dog,
            Topic::Outing,
            Topic::Mixed,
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
        let numbers: Vec<u64> = (0..=5).chain(8..=29).collect();
        assert_eq!(earlier.to_vec(), numbers);
        assert_eq!(Topic::Figure as u64, 32);
        assert_eq!(Topic::Stature as u64, 34);
    }

    #[test]
    fn the_hall_loop_clears_the_broadest_adults_body() {
        let walkers = builtin_table().walkers;
        let reach_m = reach_of(&[Kind::Woman, Kind::Man], f32::max);
        assert!(reach_m < walkers.hall_loop_offset_m as f32, "{reach_m} m");
    }

    #[test]
    fn the_streets_have_residents_rons_60_people_and_count_their_dogs_apart() {
        let life = StreetLife::of(&builtin_table(), &ResidentRules::as_written());
        let headcount = life.headcount();
        assert_eq!(headcount.people, 60); // owner: about 60
        assert!(headcount.dogs > 0);
        assert_eq!(ids(&life).len(), 60 + headcount.dogs);
        assert!(
            ids(&life)
                .into_iter()
                .eq((0..).map(WalkerId).take(60 + headcount.dogs))
        );
        let dogs = life.walkers().skip(60);
        assert!(dogs.into_iter().all(|walker| walker.role == Role::Dog));
    }

    /// The Table's own lanes twice, for 60 people and for 10.
    fn two_areas() -> Vec<Area> {
        let area = |name: &str, people| Area {
            name: name.to_owned(),
            people: Some(people),
            streets: Some(Streets::of(&builtin_table())),
            lives_with: None,
        };
        vec![area("first", 60), area("second", 10)]
    }

    #[test]
    fn the_people_of_a_later_area_are_others_and_change_nobody_before_them() {
        let (table, residents) = (builtin_table(), ResidentRules::as_written());
        let mut alone = StreetLife::of(&table, &residents);
        let mut both = StreetLife::on(&table, two_areas(), &residents).unwrap();
        let before = everyone(&alone);
        let (first, second) = (everyone(&both), everyone(&both).split_off(before.len()));
        assert_eq!(first[..before.len()], before);
        assert!(
            ids(&both)
                .into_iter()
                .eq((0..).map(WalkerId).take(first.len()))
        );
        assert_eq!(
            second.iter().filter(|one| one.role != Role::Dog).count(),
            10
        );
        for one in &second {
            assert_eq!(both.area_of(one.id), "second");
            assert!(before.iter().all(|other| other.household != one.household));
            let is_of_its_group = |other: &Walker| one.group.is_some() && other.group == one.group;
            assert!(!before.iter().any(is_of_its_group));
            assert!(both.party_of(one.id) >= alone.first().parties.len());
        }
        assert_eq!(both.headcount().people, 70);
        for clock_s in five_minutes() {
            alone.advance(clock_s);
            both.advance(clock_s);
            for walker in &before {
                assert_eq!(
                    both.moment(walker.id, clock_s),
                    alone.moment(walker.id, clock_s)
                );
            }
        }
    }

    #[test]
    fn who_lives_with_another_area_stays_who_they_are_and_moves_nobody_of_the_rest() {
        let (table, residents) = (builtin_table(), ResidentRules::as_written());
        let third = || Area {
            name: "third".to_owned(),
            ..two_areas().remove(1)
        };
        let areas_with = |second: Area| vec![two_areas().remove(0), second, third()];
        let on = |areas| StreetLife::on(&table, areas, &residents).unwrap();
        let mut apart = on(areas_with(two_areas().remove(1)));
        let mut together = on(areas_with(Area {
            streets: None,
            lives_with: Some(0),
            ..two_areas().remove(1)
        }));
        assert_eq!(everyone(&together), everyone(&apart));
        assert_eq!(together.headcount().people, 80);
        let mut guests: BTreeMap<WalkerId, Moment> = BTreeMap::new();
        let mut walked = BTreeSet::new();
        for clock_s in five_minutes() {
            apart.advance(clock_s);
            together.advance(clock_s);
            for id in ids(&apart) {
                let now = together.moment(id, clock_s);
                match apart.area_of(id) {
                    "third" => assert_eq!(now, apart.moment(id, clock_s)),
                    "second" => {
                        assert_eq!(together.area_of(id), "first");
                        if guests
                            .insert(id, now)
                            .is_some_and(|before| before.at != now.at)
                        {
                            walked.insert(id);
                        }
                    }
                    _ => {}
                }
            }
        }
        assert!(walked.into_iter().eq(guests.into_keys()));
    }

    #[test]
    fn those_who_live_with_an_area_show_after_all_of_its_own() {
        let (table, residents) = (builtin_table(), ResidentRules::as_written());
        let mut areas = two_areas();
        (areas[1].streets, areas[1].lives_with) = (None, Some(0));
        let life = StreetLife::on(&table, areas, &residents).unwrap();
        // 70 people of whom 12, 54 or all of every 60 are to show.
        for (shown, share) in [(0, 0), (12, 14), (54, 63), (60, 70)] {
            let among = life.parties_among(shown);
            let shows = among.filter(|&shows| shows).count();
            let sizes = life.first().parties.iter().map(|party| party.band.people);
            let people: Vec<usize> = sizes.collect();
            let shown_people: usize = people[..shows].iter().sum();
            let last = shows.checked_sub(1).map_or(0, |last| people[last]);
            assert!(shown_people >= share && shown_people < share + last.max(1));
        }
    }

    #[test]
    fn every_area_shows_the_same_share_of_its_people() {
        let (table, residents) = (builtin_table(), ResidentRules::as_written());
        let alone = StreetLife::of(&table, &residents);
        let both = StreetLife::on(&table, two_areas(), &residents).unwrap();
        let first = alone.first().parties.len();
        for (shown, share) in [(0, 0), (12, 2), (54, 9), (60, 10), (u16::MAX, 10)] {
            let among: Vec<bool> = both.parties_among(shown).collect();
            assert!(
                alone
                    .parties_among(shown)
                    .eq(among[..first].iter().copied())
            );
            let of_the_second = both.areas[1]
                .parties
                .iter()
                .map(|party| party.people_before);
            for (person, &shows) in of_the_second.zip(&among[first..]) {
                assert_eq!(shows, person < share, "person {person} for {shown}");
            }
        }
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
            let walks_with_its_own = |dog: &&Walker| {
                home.iter()
                    .any(|of| of.role != Role::Dog && life.party_of(of.id) == life.party_of(dog.id))
            };
            let mut own_dogs = home.iter().filter(|walker| walker.role == Role::Dog);
            assert!(own_dogs.all(walks_with_its_own), "{household:?}");
        }
    }

    #[test]
    fn groups_of_every_size_from_two_to_five_walk_and_no_child_walks_without_an_adult() {
        let life = life();
        let sizes: BTreeSet<usize> = life
            .first()
            .parties
            .iter()
            .map(|party| party.band.people)
            .collect();
        assert!(sizes.into_iter().eq(1..=5));
        for party in 0..life.first().parties.len() {
            let members: Vec<&Walker> = life
                .walkers()
                .zip(&life.first().seats)
                .filter(|(_, (of, _))| *of == party)
                .map(|(walker, _)| walker)
                .collect();
            assert!(members.iter().any(|walker| walker.role == Role::Adult));
            let people = life.first().parties[party].band.people;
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
    fn a_party_shows_as_a_whole_with_the_first_of_its_people() {
        let life = life();
        let party_of = |walker: &Walker| life.party_of(walker.id);
        for shown in [0, 20, 40, 60] {
            let among: Vec<bool> = life.parties_among(shown).collect();
            assert_eq!(among.len(), life.first().parties.len());
            for (party, &shows) in among.iter().enumerate() {
                let first = life.walkers().find(|walker| party_of(walker) == party);
                assert_eq!(shows, first.unwrap().id.0 < shown, "party {party}");
            }
            let people = life.walkers().filter(|walker| walker.role != Role::Dog);
            let shown_people = people.filter(|walker| among[party_of(walker)]).count();
            let more = shown_people - usize::from(shown);
            assert!(more < MAX_GROUP, "{shown_people} for {shown}");
        }
    }

    #[test]
    fn companions_stay_together_through_a_trip_and_into_the_next() {
        let mut life = life();
        let lag_m = life.first().town.spacing.lag_m;
        let mut trips = BTreeSet::new();
        for clock_s in five_minutes().map(|clock_s| clock_s * 2.0) {
            life.advance(clock_s);
            for (party, moments) in party_moments(&life, clock_s) {
                trips.insert(party.trip.number);
                // However its rows form, a party never stretches past one file of all its bodies.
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
                let on_lane = life.first().town.streets.off_lane_m(at)
                    <= life.first().town.streets.half_width_m * 1.5;
                let in_plaza = distance(at, map_point(plaza.centre_m)) <= plaza.radius_m as f32;
                assert!(on_lane || in_plaza, "{at:?} at {clock_s}");
                assert!(blocks.iter().all(|block| !block.contains(at)), "{at:?}");
            }
        }
    }

    #[test]
    fn no_walker_jumps_between_two_moments() {
        let mut life = life();
        // A step of 0.2 m in a twentieth of a second.
        let most_m = 0.2;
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
        // And one jump to where the small steps have come.
        let last_s = f32::from(1_199_u16) * 0.25;
        let mut jumped = life();
        jumped.advance(last_s);
        assert_eq!(moments(&jumped, last_s), moments(&at_one, last_s));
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
        let mut destinations = vec![BTreeSet::new(); life.first().parties.len()];
        for clock_s in five_minutes().map(|clock_s| clock_s * 4.0) {
            life.advance(clock_s);
            for (index, party) in life.first().parties.iter().enumerate() {
                let stop = life.first().town.streets.stops[party.trip.destination];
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
            let slots = formation(&five, lane_m, abreast, 0.6, shoulders_m());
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
        let sides: Vec<Side> = formation(&[0.48; 5], 3.0, 3, 0.6, shoulders_m())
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
        let alone = formation(&[0.48], 3.0, 3, 0.6, shoulders_m());
        assert_eq!(alone[0].side, Side::Right);
    }

    /// The reach of the broadest or the narrowest of the figures of `kinds`: a grown one's at the
    /// tallest a person may be or the shortest.
    fn reach_of(kinds: &[Kind], pick: fn(f32, f32) -> f32) -> f32 {
        let residents = ResidentRules::as_written();
        let heights = &residents.heights;
        let of_kinds = residents
            .figures
            .iter()
            .filter(|figure| kinds.contains(&figure.kind));
        of_kinds
            .flat_map(|figure| match figure.kind {
                Kind::Woman | Kind::Man => [heights.shortest_m(), heights.tallest_m()]
                    .map(|height_m| figure.reach_m * height_m / figure.height_m),
                Kind::Child | Kind::Dog => [figure.reach_m; 2],
            })
            .reduce(pick)
            .expect("a figure of each kind")
    }

    /// The reaches of the residents' bodies, from the broadest of each kind to the narrowest.
    fn reaches_m() -> [f32; 5] {
        let adults = [Kind::Woman, Kind::Man];
        [
            reach_of(&adults, f32::max),
            reach_of(&[Kind::Child], f32::min),
            reach_of(&[Kind::Dog], f32::max),
            reach_of(&adults, f32::min),
            reach_of(&[Kind::Dog], f32::min),
        ]
    }

    /// The widest any resident reaches from its middle.
    fn widest_reach_m() -> f32 {
        reaches_m().into_iter().fold(0.0, f32::max)
    }

    /// A body's centre and its reach.
    type Placed = (Point, f32);

    /// Groups of two to five residents meet groups of two to five coming the other way on every lane
    /// longer than 50 m, the lanes `half_width_m` to a side. Every half metre of the way, `meet`
    /// sees the slots of the first group and where both groups' bodies are.
    fn oncoming_groups(half_width_m: f32, mut meet: impl FnMut(&[Slot], &[Placed], &[Placed])) {
        let streets = Streets::of(&builtin_table());
        let rules = builtin_table().walkers.life;
        let (reaches_m, lag_m) = (reaches_m(), rules.resident_lag_m());
        let shoulders_m = shoulders_m();
        let file =
            |reaches_m: &[f32]| formation(reaches_m, half_width_m, MAX_ABREAST, lag_m, shoulders_m);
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
                    meet(&our_slots, &us, &them);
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

    /// The most companions a party has: five people and two dogs.
    const MOST_COMPANIONS: usize = MAX_GROUP + 2;
    /// The half width of the city's ways in the real metres of the people on them.
    fn city_half_width_m() -> f32 {
        CITY_HALF_WIDTH_M / CityScale::shipped().metres(1.0)
    }

    #[test]
    fn groups_walk_abreast_and_pass_each_other_without_touching() {
        let half_width_m = Streets::of(&builtin_table()).half_width_m;
        oncoming_groups(half_width_m, |slots, us, them| {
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
        let streets = &life.first().town.streets;
        let stops = streets
            .stops
            .iter()
            .filter(|stop| kinds.contains(&stop.kind));
        let centres: Vec<Point> = stops.map(|stop| streets.nodes[stop.node]).collect();
        centres
            .iter()
            .flat_map(|&centre| {
                let parties = life.first().parties.iter();
                parties.flat_map(move |party| seated_round(party, centre))
            })
            .collect()
    }

    #[test]
    fn in_the_city_stays_are_the_residents_own_and_far_places_pull_like_near_ones() {
        let table = builtin_table();
        let residents = ResidentRules::as_written();
        let town = |parties_keep_apart| {
            let mut streets = Streets::of(&table);
            streets.parties_keep_apart = parties_keep_apart;
            Town::of(&table, "the only area".to_owned(), streets, &residents)
        };
        let [city, table_town] = [town(true), town(false)];
        assert_eq!(city.rules.activities.stand_s, residents.city_stays.stand_s);
        assert_eq!(city.rules.activities.greet_s, residents.city_stays.greet_s);
        let written = &table.walkers.life.activities;
        assert_eq!(table_town.rules.activities.stand_s, written.stand_s);
        assert_eq!(table_town.rules.activities.greet_s, written.greet_s);
        assert_eq!(
            city.pull_over(0, || panic!("no route needed")),
            city.pulls[0]
        );
        assert!(table_town.pull_over(0, || 10.0) > table_town.pull_over(0, || 100.0));
    }

    #[test]
    fn shared_nodes_keep_their_weight_per_kind_and_per_stop() {
        let table = builtin_table();
        let mut streets = Streets::of(&table);
        let mut first = streets.stops[0];
        first.kind = StopKind::StreetEnd;
        let mut second = first;
        second.node = (first.node + 1) % streets.nodes.len();
        let hall = Stop {
            kind: StopKind::Hall,
            ..first
        };
        streets.stops = vec![first, first, hall, second, first];
        let trips = &table.walkers.life.trips;
        let street_end = f32::from(1_000 - trips.plaza_pm - trips.hall_pm) / 2.0;
        let share = street_end / 3.0;
        assert_eq!(
            stop_pulls(&streets, trips, 0),
            [share, share, f32::from(trips.hall_pm), street_end, share]
        );
        // Two benches share a tenth of all visits, and nobody sets out for the one to wait on.
        let seat = BenchSeat {
            edge: [0.0; 2],
            looks: [0.0, 1.0],
        };
        let before_it = |kind| Stop { kind, ..first };
        let [bench, to_wait_on] =
            [StopKind::Bench(seat), StopKind::BenchToWaitOn(seat)].map(before_it);
        streets.stops.extend([bench, bench, to_wait_on]);
        let pulls = stop_pulls(&streets, trips, 100);
        let all: f32 = pulls.iter().sum();
        assert!(
            (pulls[5] / all - 0.05).abs() < 1e-5 && pulls[5] == pulls[6],
            "{pulls:?}"
        );
        assert_eq!(pulls[7], 0.0);
    }

    #[test]
    fn the_first_encounter_rejects_a_trip_without_looking_at_later_parties() {
        let mut life = life();
        life.first_mut().town.streets.parties_keep_apart = true;
        let first = &life.first().parties[0];
        let outing = Outing {
            band: &first.band,
            trip: &first.trip,
        };
        let others = std::iter::once(first).chain(std::iter::from_fn(|| panic!("already blocked")));
        assert!(!life.first().town.is_free(outing, others, 0.0));
        assert!(!parties_meet(
            &life.first().town,
            [outing, outing],
            first.trip.over_s()
        ));
    }

    #[test]
    fn every_partys_ring_fits_a_berth() {
        let berth_reach_m = ResidentRules::as_written().berth.reach_m;
        for party in &life().first().parties {
            let companions = party.band.companions.iter();
            let widest_m = companions.map(|one| one.reach_m).fold(0.0, f32::max);
            let reaches_m = party.band.ring.radius_m + widest_m;
            assert!(reaches_m <= berth_reach_m, "{reaches_m} m");
        }
    }

    #[test]
    fn every_partys_rows_fit_a_berth_and_keep_apart_there() {
        let mut life = life();
        let (half_width_m, berth_reach_m) = (
            city_half_width_m(),
            ResidentRules::as_written().berth.reach_m,
        );
        life.first_mut().town.streets.half_width_m = half_width_m;
        for party in &life.first().parties {
            let planner = Planner {
                town: &life.first().town,
                band: &party.band,
            };
            let draw = party.band.draw;
            let standing = planner.slots(draw, half_width_m, planner.most_abreast(draw), 0.0);
            let spots = spots(&standing, half_width_m);
            let companions = party.band.companions.iter();
            let placed: Vec<Placed> = spots
                .into_iter()
                .zip(companions)
                .map(|(spot, one)| (spot, one.reach_m))
                .collect();
            for (index, &(a, reach_a)) in placed.iter().enumerate() {
                let out_m = distance([0.0, 0.0], a) + reach_a;
                assert!(out_m <= berth_reach_m, "{out_m} m");
                for &(b, reach_b) in &placed[index + 1..] {
                    let room_m = distance(a, b) - reach_a - reach_b;
                    assert!(room_m >= shoulders_m() - 1e-4, "{room_m} m");
                }
            }
        }
    }

    #[test]
    fn a_party_that_turns_round_leads_with_its_last_row() {
        let rows = formation(&[0.3, 0.3, 0.3], 1.5, 2, 0.0, shoulders_m());
        let turned = turned_round(rows.clone(), 1.5);
        let sides: Vec<Side> = turned.iter().map(|slot| slot.side).collect();
        assert_eq!(sides, [Side::Behind, Side::Behind, Side::Right]);
        for (before, after) in rows.iter().zip(&turned) {
            assert!((before.right_m + after.right_m - 1.5).abs() < 1e-6);
            assert_eq!(before.back_m + after.back_m, rows[2].back_m);
        }
    }

    #[test]
    fn companions_on_their_seats_at_a_stop_never_touch() {
        let life = life();
        for party in &life.first().parties {
            assert!(party.band.companions.len() <= MOST_COMPANIONS);
            let seated = seated_round(party, [0.0, 0.0]);
            for (index, &(a, reach_a)) in seated.iter().enumerate() {
                for &(b, reach_b) in &seated[index + 1..] {
                    let room_m = distance(a, b) - reach_a - reach_b;
                    assert!(room_m >= 0.0, "{room_m} m");
                }
            }
        }
    }

    #[test]
    fn nobody_seated_reaches_into_a_building_face() {
        let table = builtin_table();
        let life = life();
        let faces: Vec<Block> = table.places.iter().map(Block::under).collect();
        let seated = seated_at_stops(&life, &[StopKind::StreetEnd, StopKind::Hall]);
        assert!(!seated.is_empty());
        for (at, reach_m) in seated {
            let nearest_m = faces.iter().map(|face| face.outside_m(at));
            assert!(reach_m <= nearest_m.fold(f32::INFINITY, f32::min), "{at:?}");
        }
    }

    #[test]
    fn a_visitor_at_a_hall_stop_and_a_passing_crew_never_touch() {
        let table = builtin_table();
        let life = life();
        let offset_m = table.walkers.hall_loop_offset_m as f32;
        let loops: Vec<Block> = table
            .places
            .iter()
            .filter(|place| matches!(place.place, Place::BenchHall(_)))
            .map(|hall| Block::hall_loop(hall, offset_m))
            .collect();
        let seated = seated_at_stops(&life, &[StopKind::Hall]);
        assert!(!loops.is_empty() && !seated.is_empty());
        for (at, reach_m) in seated {
            let to_loop_m = loops.iter().map(|hall_loop| hall_loop.outside_m(at));
            let room_m = to_loop_m.fold(f32::INFINITY, f32::min) - reach_m - widest_reach_m();
            assert!(room_m >= 0.0, "{at:?}: {room_m} m");
        }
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
        // Two companions who wait are at least as far apart as the ring's seats.
        let mut life = life();
        let (mut forming, mut gathering) = (0, 0);
        for clock_s in five_minutes() {
            life.advance(clock_s);
            for (party, moments) in party_moments(&life, clock_s) {
                let (trip, ring) = (&party.trip, &party.band.ring);
                let at_s = clock_s - trip.departs_s;
                let is_forming = trip.itineraries.iter().any(|one| at_s < one.leaves_s());
                let is_gathering = trip.itineraries.iter().any(|one| at_s >= one.seated_s());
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
        let mut checked = 0;
        for party in &life.first().parties {
            let trip = &party.trip;
            for (seat, itinerary) in trip.itineraries.iter().enumerate() {
                let leaves_s = itinerary.leaves_s();
                if leaves_s < 0.1 {
                    continue;
                }
                let moment_at =
                    |at_s: f32| party.moment(&life.first().town, seat, trip.departs_s + at_s);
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
                    stepped_m > 0.0 && stepped_m < party.band.pace_m_s * 0.1,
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
        let lag_m = life.first().town.spacing.lag_m;
        let children: Vec<WalkerId> = life
            .walkers()
            .filter(|walker| walker.role == Role::Child)
            .map(|walker| walker.id)
            .collect();
        for clock_s in five_minutes().map(|clock_s| clock_s * 2.0) {
            life.advance(clock_s);
            let groups = party_moments(&life, clock_s);
            for child in &children {
                let (party, seat) = life.first().seats[usize::from(child.0)];
                let (party, moments) = &groups[party];
                let people = &moments[..party.band.people];
                let middle = [0, 1].map(|axis| {
                    let sum: f32 = people.iter().map(|moment| moment.at[axis]).sum();
                    sum / people.len() as f32
                });
                // Within the group's own file.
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
        let clear_m = life.first().town.streets.half_width_m + f32::from(rules.play_clear_m);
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
                let off_lane_m = life.first().town.streets.off_lane_m(moment.at);
                assert!(off_lane_m >= clear_m - 0.01, "{moment:?}");
            }
        }
        assert!(playing.into_iter().eq(["Child", "Dog"]));
    }

    #[test]
    fn players_run_round_the_true_size_play_circle() {
        let rules = builtin_table().walkers.life;
        let radius_m = rules.play_radius_m();
        assert!((radius_m - f32::from(rules.child_near_m) * 0.5).abs() < 1e-4);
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
        let mut life = StreetLife::of(&table, &ResidentRules::as_written());
        assert!(life.first().town.spots.is_empty());
        assert_eq!(life.walkers().count(), 0);
        assert!(life.first().parties.is_empty());
        life.advance(60.0);
    }

    #[test]
    fn every_party_has_its_own_spot_in_the_plaza() {
        let life = life();
        assert!(life.first().parties.len() <= life.first().town.spots.len());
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
