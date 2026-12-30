//! People on their way step aside for whoever walks the city on foot (Gregory, *Game Engine
//! Architecture*, steering and avoidance). The timetable knows nothing of it: a sidestep lies on
//! top of the place it gives, and is nothing at all while nobody is on foot.
//!
//! Each party looks a few seconds ahead. It goes its planned way when that is free, else on as it
//! steps aside now, and only when neither is free it looks for another way past, some on the left
//! and some on the right. A party that another one's sidestep crowds does the same, by less. Where
//! only people who walk are in the way past, they are asked for room in the same look.
//!
//! A sidestep lies beside the way as it goes now. Round a corner it would have to be walked anew, so
//! a party that passes the player after one also looks for ways beside the way as it goes there.
//!
//! Whoever sits on a bench stays there. Who comes to one beside their own line, or while the player
//! stands where they would sit, stays on their feet for that visit.

use std::{collections::BTreeMap, iter};

use bevy::prelude::*;
use serde::Deserialize;

use super::{
    figures::ResidentRules,
    life::{Activity, Gait, Moment, StreetLife, Walker, WalkerId},
};
use crate::home::{
    crowd::{Point, off_path_m, walker_altitude_m},
    layout::TableLayout,
};

/// How far apart in time the looks ahead are.
const LOOK_STEP_S: f32 = 0.125;
/// How often the parties look ahead.
const LOOKS_EVERY_S: f32 = 0.1;
/// The aims a party chooses from, from its planned way to the farthest.
const AIMS_A_SIDE: u16 = 18;
/// A sidestep has its full speed after this long.
const EASES_FOR_S: f32 = 0.4;
/// Two ways past this near in how crowded they are, are as good as each other. In real metres.
const AS_GOOD_M: f32 = 0.03;
/// What each metre of a sidestep weighs against a metre of being crowded.
const SIDESTEP_WEIGHT: f32 = 0.03;
/// The room kept to the player beyond their body, for the looks ahead are a little rough. In real
/// metres.
const ROOM_TO_THE_PLAYER_M: f32 = 0.05;
/// Who steps aside goes back only where this much more room is left. In real metres.
const ROOM_TO_GO_BACK_M: f32 = 0.05;
/// A sidestep this small is over. In real metres.
const OVER_M: f32 = 0.002;
/// Who comes up from behind by less than this is followed by and gets no room, in real metres a
/// second.
const OVERTAKES_BY_M_S: f32 = 1.0;
/// Who comes nearer than this to a stranger's body counts as stepping into them, for the looks
/// ahead are a little rough. In real metres.
const ROOM_TO_A_STRANGER_M: f32 = 0.05;
/// Who comes to a bench farther than this beside their seat does not sit on it. In real metres.
const OFF_SEAT_M: f32 = 0.05;
/// The cosine of 15°. A way that turns by less until the party passes the player goes straight on.
const STRAIGHT_ON_COS: f32 = 0.966;
/// What two distances may lose to rounding.
const ROUNDING_M: f32 = 1e-3;

/// How crowded a way is, in the map's metres. Of two ways the one that leads less into strangers
/// is better, and only between ways as good in that the rest counts: rather into the player.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Crowding {
    /// By how much it leads into somebody of another party.
    into_strangers_m: f32,
    /// By how much it comes too near to the player, or nearer to a stranger than people like.
    too_near_m: f32,
}

impl Crowding {
    /// There is ground no foot may be set on, which is worse than any body.
    const WITHOUT_GROUND: Self = Self {
        into_strangers_m: f32::INFINITY,
        too_near_m: 0.0,
    };

    fn is_free(self) -> bool {
        self == Self::default()
    }

    /// Whether it is as good as free, for ways within `as_good_m` are as good as each other.
    fn is_as_good_as_free(self, as_good_m: f32) -> bool {
        self.into_strangers_m <= as_good_m && self.too_near_m <= as_good_m
    }

    fn is_better_than(self, other: Self, as_good_m: f32) -> bool {
        if self.into_strangers_m + as_good_m < other.into_strangers_m {
            return true;
        }
        self.into_strangers_m <= other.into_strangers_m + as_good_m
            && self.too_near_m + as_good_m < other.too_near_m
    }

    fn worst_of(self, other: Self) -> Self {
        Self {
            into_strangers_m: self.into_strangers_m.max(other.into_strangers_m),
            too_near_m: self.too_near_m.max(other.too_near_m),
        }
    }
}

/// Measure each leg only once for both the body and comfort limits. A pair
/// that starts inside a limit and only draws apart does not count against it.
/// They may have cleared one limit while still drawing apart inside the other.
fn nearest_anew_m<const N: usize>(
    first_m: f32,
    legs: impl Iterator<Item = (f32, f32)>,
    lines_m: [f32; N],
) -> [f32; N] {
    let mut leaving = lines_m.map(|line| first_m < line);
    let mut previous = first_m;
    let mut nearest = [f32::INFINITY; N];
    for (least_m, end_m) in legs {
        let draws_apart = least_m >= previous - ROUNDING_M && end_m > previous + ROUNDING_M;
        for i in 0..N {
            if leaving[i] && draws_apart {
                leaving[i] = end_m < lines_m[i];
            } else {
                leaving[i] = false;
                nearest[i] = nearest[i].min(least_m);
            }
        }
        previous = end_m;
    }
    nearest
}

/// How people step aside. Lengths are in the map's metres once the rules are in a city.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GiveWayRules {
    /// The farthest for the player.
    pub most_m: f32,
    /// The farthest for another party's sidestep.
    pub neighbour_m: f32,
    /// The player's body, from its middle.
    pub player_m: f32,
    /// How much the ground may rise or fall under a sidestep.
    pub level_m: f32,
    /// Who is farther above or below the player than this is not in their way.
    pub storey_m: f32,
    pub looks_ahead_s: f32,
    /// How fast they go sideways, for each metre a second of their pace.
    pub slant: f32,
}

/// Whoever walks the city on foot, in the map's metres.
#[derive(Clone, Copy, Debug)]
pub(super) struct Player {
    pub at: Vec2,
    pub altitude_m: f32,
    pub goes_m_s: Vec2,
}

impl Player {
    fn at_look(&self, look: usize) -> Vec2 {
        self.at + self.goes_m_s * (look as f32 * LOOK_STEP_S)
    }
}

/// What the parties look at.
#[derive(Clone, Copy)]
pub(super) struct Surroundings<'a> {
    pub table: &'a TableLayout,
    pub streets: &'a StreetLife,
    pub residents: &'a ResidentRules,
    /// Whether each party shows, by its number. Who does not is in nobody's way.
    pub shown: &'a [bool],
}

impl Surroundings<'_> {
    fn shows(&self, walker: WalkerId) -> bool {
        self.shown[self.streets.party_of(walker)]
    }
}

/// Where somebody who steps aside wants to be, from the place their timetable gives.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Aim {
    /// How far to the right.
    right_m: f32,
    /// Where on the map the right is for a corner ahead. Else it is to the right of the way they face.
    right: Option<Vec2>,
}

impl Aim {
    /// `right_m` to the `right`. Who steps nowhere aside has no side.
    fn beside(right_m: f32, right: Option<Vec2>) -> Self {
        Self {
            right_m,
            right: right.filter(|_| right_m != 0.0),
        }
    }

    fn offset(self, facing: Point) -> Vec2 {
        self.right.unwrap_or_else(|| to_the_right(facing)) * self.right_m
    }
}

/// How far somebody is from the place their timetable gives, and how that changes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Sidestep {
    by: Vec2,
    velocity_m_s: Vec2,
    aim: Aim,
    /// Where they stand while the others of their party sit, until they walk on.
    stays_up_at: Option<Vec2>,
}

impl Sidestep {
    fn is_over(&self) -> bool {
        *self == Self::default()
    }

    /// `lasts_s` later, for somebody who goes as `moment`. Who stands comes to rest where they are.
    fn later(self, moment: &Moment, lasts_s: f32, residents: &ResidentRules) -> Self {
        let rules = &residents.gives_way;
        let speed_m_s = if walks(moment) {
            moment.state.speed_mps
        } else {
            0.0
        };
        let to_go = self.aim.offset(moment.facing) - self.by;
        let left_m = to_go.length();
        let gain_m_s2 = rules.slant * residents.pace_m_s / EASES_FOR_S;
        let wanted_m_s = (rules.slant * speed_m_s).min((2.0 * gain_m_s2 * left_m).sqrt());
        let change = to_go.normalize_or_zero() * wanted_m_s - self.velocity_m_s;
        let velocity_m_s = self.velocity_m_s + change.clamp_length_max(gain_m_s2 * lasts_s);
        if speed_m_s > 0.0
            && left_m <= (velocity_m_s.length() * lasts_s).max(residents.metres(OVER_M))
        {
            return Self {
                by: self.by + to_go,
                velocity_m_s: Vec2::ZERO,
                ..self
            };
        }
        Self {
            by: self.by + velocity_m_s * lasts_s,
            velocity_m_s,
            ..self
        }
    }
}

impl Sidestep {
    /// The same for somebody who goes to a bench or is on one by their timetable. Nobody sits beside the seat or
    /// steps back or sits down into the player: they turn round where they are and stand there until
    /// they walk on. Of two, the first may wait for the second with the player before the seat.
    fn before_a_bench(self, moment: &Moment, player_is_in_the_way: bool, off_seat_m: f32) -> Self {
        let is_beside = self.by.length() > off_seat_m;
        let must_stay_up = match moment.state.gait {
            Gait::TurnsToSit { .. } => player_is_in_the_way || is_beside,
            Gait::Stands { .. } => player_is_in_the_way,
            Gait::SitsDown { .. } | Gait::Sits { .. } => is_beside,
            _ => false,
        };
        let here = Vec2::from(moment.at) + self.by;
        let stays_up_at = self.stays_up_at.or(must_stay_up.then_some(here));
        Self {
            stays_up_at,
            ..self
        }
        .staying_up(moment)
    }

    /// The same as whoever stays up keeps their place, until they walk on.
    fn staying_up(self, moment: &Moment) -> Self {
        let Some(stays_at) = self.stays_up_at else {
            return self;
        };
        if walks(moment) {
            return Self {
                stays_up_at: None,
                ..self
            };
        }
        Self {
            by: stays_at - Vec2::from(moment.at),
            velocity_m_s: Vec2::ZERO,
            ..self
        }
    }
}

fn walks(moment: &Moment) -> bool {
    moment.state.is_on_the_way()
}

fn to_the_right([ahead_east, ahead_south]: Point) -> Vec2 {
    Vec2::new(-ahead_south, ahead_east)
}

/// Everybody's sidestep on this visit.
#[derive(Resource, Default)]
pub(super) struct GivesWay {
    /// By the number of the walker. Whoever is not in it goes their planned way.
    sidesteps: BTreeMap<u16, Sidestep>,
    next_look_in_s: f32,
    /// The walk clock up to which they have come.
    clock_s: f32,
}

impl GivesWay {
    /// Brings every sidestep on to `clock_s` on the walk clock.
    pub fn bring_to(&mut self, clock_s: f32, around: Surroundings, player: Option<Player>) {
        let lasts_s = (clock_s - self.clock_s).max(0.0);
        self.clock_s = clock_s;
        if player.is_none() && self.sidesteps.is_empty() {
            self.next_look_in_s = 0.0;
            return;
        }
        self.sidesteps
            .retain(|&walker, _| around.shows(WalkerId(walker)));
        self.next_look_in_s -= lasts_s;
        if self.next_look_in_s <= 0.0 {
            self.next_look_in_s = LOOKS_EVERY_S;
            self.look_ahead(around, player, clock_s);
        }
        for (&walker, sidestep) in &mut self.sidesteps {
            let moment = around.streets.moment(WalkerId(walker), clock_s);
            *sidestep = sidestep.later(&moment, lasts_s, around.residents);
        }
        self.keep_off_the_seats(around, player);
        self.sidesteps.retain(|_, sidestep| !sidestep.is_over());
    }

    /// Who has come to a bench beside their own line, or with the player where they would sit, stays
    /// on their feet.
    fn keep_off_the_seats(&mut self, around: Surroundings, player: Option<Player>) {
        let Surroundings {
            table,
            streets,
            residents,
            ..
        } = around;
        let off_seat_m = residents.metres(OFF_SEAT_M);
        for walker in streets.walkers().filter(|walker| around.shows(walker.id)) {
            let Some(seat) = streets.before_its_bench(walker.id) else {
                // They have left the bench, or never went to one.
                if let Some(sidestep) = self.sidesteps.get_mut(&walker.id.0) {
                    let moment = streets.moment(walker.id, self.clock_s);
                    *sidestep = sidestep.staying_up(&moment);
                }
                continue;
            };
            let is_in_the_way = player.is_some_and(|player| {
                let rules = &residents.gives_way;
                Vec2::from(seat).distance(player.at) < walker.reach_m + rules.player_m
                    && walker_altitude_m(table, seat, || 0.0)
                        .is_some_and(|m| (m - player.altitude_m).abs() < rules.storey_m)
            });
            let now = self.sidesteps.get(&walker.id.0).copied();
            let moment = streets.moment(walker.id, self.clock_s);
            let now = now.unwrap_or_default();
            let then = now.before_a_bench(&moment, is_in_the_way, off_seat_m);
            if then != now {
                self.sidesteps.insert(walker.id.0, then);
            }
        }
    }

    /// `moment` of `walker` with the sidestep: beside the planned place, turned the way they go.
    pub fn beside(&self, walker: WalkerId, moment: Moment, pace_m_s: f32) -> Moment {
        let Some(sidestep) = self.sidesteps.get(&walker.0) else {
            return moment;
        };
        let ahead = Vec2::from(moment.facing) * pace_m_s + sidestep.velocity_m_s;
        let mut state = moment.state;
        if sidestep.stays_up_at.is_some() {
            state.gait = state.gait.without_a_seat();
            if state.activity == Activity::Sit {
                state.activity = Activity::Stand;
            }
        }
        Moment {
            state,
            at: (Vec2::from(moment.at) + sidestep.by).into(),
            facing: ahead.try_normalize().map_or(moment.facing, Into::into),
        }
    }

    fn look_ahead(&mut self, around: Surroundings, player: Option<Player>, clock_s: f32) {
        let mut look = LookAhead {
            table: around.table,
            residents: around.residents,
            player,
            parties: self.parties_near(around, player, clock_s),
        };
        for index in 0..look.parties.len() {
            look.decide(index);
        }
        for companion in look.parties.iter().flat_map(|party| &party.companions) {
            if companion.now.is_over() {
                self.sidesteps.remove(&companion.walker);
            } else {
                self.sidesteps.insert(companion.walker, companion.now);
            }
        }
    }

    /// All who show and step aside or could meet the player within the look ahead, with every party that
    /// one of them could meet.
    fn parties_near(
        &self,
        around: Surroundings,
        player: Option<Player>,
        clock_s: f32,
    ) -> Vec<Nearby> {
        let Surroundings {
            streets, residents, ..
        } = around;
        let rules = &residents.gives_way;
        let pace_m_s = residents.fastest_pace_m_s();
        let meets_within_m =
            |other_m_s: f32| (pace_m_s + other_m_s) * rules.looks_ahead_s + 2.0 * rules.most_m;
        let mut parties: BTreeMap<usize, Vec<(&Walker, Vec2)>> = BTreeMap::new();
        for walker in streets.walkers().filter(|walker| around.shows(walker.id)) {
            let at = Vec2::from(streets.moment(walker.id, clock_s).at);
            let companions = parties.entry(streets.party_of(walker.id)).or_default();
            companions.push((walker, at));
        }
        let steps_aside_or_may = |&&(walker, at): &&(&Walker, Vec2)| {
            self.sidesteps.contains_key(&walker.id.0)
                || player.is_some_and(|player| {
                    at.distance(player.at) < meets_within_m(player.goes_m_s.length())
                })
        };
        let asked: Vec<Vec2> = parties
            .values()
            .flatten()
            .filter(steps_aside_or_may)
            .map(|&(_, at)| at)
            .collect();
        let near_m = meets_within_m(pace_m_s);
        parties
            .into_values()
            .filter(|companions| {
                companions
                    .iter()
                    .any(|(_, at)| asked.iter().any(|one| one.distance(*at) < near_m))
            })
            .map(|companions| Nearby {
                companions: companions
                    .into_iter()
                    .map(|(walker, _)| {
                        let now = self.sidesteps.get(&walker.id.0).copied();
                        Companion::of(walker, now.unwrap_or_default(), around, player, clock_s)
                    })
                    .collect(),
            })
            .collect()
    }
}

/// Somebody near the player, for as long as the look ahead goes.
struct Companion {
    walker: u16,
    reach_m: f32,
    now: Sidestep,
    planned: Vec<Moment>,
    /// How high the ground is there, where there is some.
    planned_altitudes_m: Vec<Option<f32>>,
    way: Way,
    /// Whether the player is on their storey and does not just follow them.
    heeds_the_player: bool,
}

impl Companion {
    fn of(
        walker: &Walker,
        now: Sidestep,
        around: Surroundings,
        player: Option<Player>,
        clock_s: f32,
    ) -> Self {
        let looks_ahead_s = around.residents.gives_way.looks_ahead_s;
        let looks = (looks_ahead_s / LOOK_STEP_S).ceil() as u16;
        let planned = (0..=looks).map(|look| {
            let at_s = clock_s + f32::from(look) * LOOK_STEP_S;
            around.streets.foreseen(walker.id, at_s)
        });
        let (table, residents) = (around.table, around.residents);
        let who = (walker.id.0, walker.reach_m);
        Self::who_goes(who, now, planned.collect(), (table, residents), player)
    }

    /// The walker of this number and reach, who will be at the `planned` places at each look.
    fn who_goes(
        (walker, reach_m): (u16, f32),
        now: Sidestep,
        planned: Vec<Moment>,
        (table, residents): (&TableLayout, &ResidentRules),
        player: Option<Player>,
    ) -> Self {
        let rules = &residents.gives_way;
        let planned_altitudes_m: Vec<Option<f32>> = planned
            .iter()
            .map(|moment| walker_altitude_m(table, moment.at, || 0.0))
            .collect();
        let heeds_the_player = player.is_some_and(|player| {
            planned_altitudes_m[0]
                .is_some_and(|altitude_m| (altitude_m - player.altitude_m).abs() < rules.storey_m)
                && !is_left_behind(player, player.at, &planned[0], now.by, residents)
        });
        Self {
            walker,
            reach_m,
            now,
            way: Way::of(now, &planned, residents),
            planned,
            planned_altitudes_m,
            heeds_the_player,
        }
    }

    fn walks(&self) -> bool {
        walks(&self.planned[0])
    }

    /// Reuse a projection only while its starting sidestep and aim still match.
    fn trial<'a>(&'a self, aim: Aim, residents: &ResidentRules, scratch: &'a mut Way) -> &'a Way {
        if self.now.aim == aim {
            return &self.way;
        }
        scratch.project(Sidestep { aim, ..self.now }, &self.planned, residents);
        scratch
    }

    fn way_with(&self, aim: Aim, residents: &ResidentRules) -> Way {
        Way::of(Sidestep { aim, ..self.now }, &self.planned, residents)
    }
}

fn is_behind(player: Vec2, moment: &Moment, sidestep: Vec2) -> bool {
    let to_the_player = player - (Vec2::from(moment.at) + sidestep);
    to_the_player.dot(Vec2::from(moment.facing)) < 0.0
}

/// Whether `player` is at `from` behind somebody who walks, and does not overtake them.
fn is_left_behind(
    player: Player,
    from: Vec2,
    moment: &Moment,
    sidestep: Vec2,
    residents: &ResidentRules,
) -> bool {
    let closing_m_s = player.goes_m_s.dot(Vec2::from(moment.facing)) - moment.state.speed_mps;
    walks(moment)
        && is_behind(from, moment, sidestep)
        && closing_m_s < residents.metres(OVERTAKES_BY_M_S)
}

/// Where somebody will be at each look.
#[derive(Default)]
struct Way {
    places: Vec<Vec2>,
    low: Vec2,
    high: Vec2,
    is_as_planned: bool,
}

impl Way {
    fn of(sidestep: Sidestep, planned: &[Moment], residents: &ResidentRules) -> Self {
        let mut way = Self::default();
        way.project(sidestep, planned, residents);
        way
    }

    /// Reuse the same storage for consecutive trial steps. Each leg lies
    /// inside the box of its endpoints, including where the route bends.
    fn project(&mut self, mut sidestep: Sidestep, planned: &[Moment], residents: &ResidentRules) {
        #[cfg(test)]
        tests::count_a_way();
        self.places.clear();
        self.places.reserve(planned.len());
        self.low = Vec2::INFINITY;
        self.high = Vec2::NEG_INFINITY;
        self.is_as_planned = true;
        let follows_plan = sidestep.is_over();
        for moment in planned {
            let at = Vec2::from(moment.at) + sidestep.by;
            self.places.push(at);
            self.low = self.low.min(at);
            self.high = self.high.max(at);
            self.is_as_planned &= Point::from(at) == moment.at;
            if !follows_plan {
                sidestep = sidestep.later(moment, LOOK_STEP_S, residents);
            }
        }
    }

    fn may_meet(&self, other: &Self, needed_m: f32) -> bool {
        let gap = (self.low - other.high).max(other.low - self.high);
        gap.max_element() <= needed_m + ROUNDING_M
    }

    fn nearest_anew_m(&self, other: &Self, lines_m: [f32; 2]) -> [f32; 2] {
        let legs = self.places.windows(2).zip(other.places.windows(2));
        let legs = legs.map(|(one, other)| leg_m([one[0] - other[0], one[1] - other[1]]));
        nearest_anew_m(self.places[0].distance(other.places[0]), legs, lines_m)
    }
}

/// How near somebody comes who goes straight past `from` one place to the other, and how near they
/// are at the end.
fn leg_m([from, to]: [Vec2; 2]) -> (f32, f32) {
    (off_path_m(&[from.into(), to.into()], [0.0; 2]), to.length())
}

/// A party near the player.
struct Nearby {
    companions: Vec<Companion>,
}

/// A party that parts round somebody.
struct PartedWay<'a> {
    among: &'a WeighedSteps,
    /// How many go to the left, from the left.
    cut: usize,
    /// How far those on the left go, and those on the right, in steps.
    steps: [u16; 2],
    crowding: Crowding,
}

impl Nearby {
    /// Where each wants to be now.
    fn aims(&self) -> Vec<Aim> {
        self.companions.iter().map(|one| one.now.aim).collect()
    }

    fn take(&mut self, aims: &[Aim], residents: &ResidentRules) {
        for (companion, &aim) in self.companions.iter_mut().zip(aims) {
            if companion.now.aim != aim {
                companion.now.aim = aim;
                companion
                    .way
                    .project(companion.now, &companion.planned, residents);
            }
        }
    }

    /// How far to the right of the map's middle a companion is now, seen along the party's way.
    fn right_m(&self, seat: usize) -> f32 {
        let right = to_the_right(self.companions[0].planned[0].facing);
        self.companions[seat].way.places[0].dot(right)
    }

    /// Its companions from its left to its right.
    fn left_to_right(&self) -> Vec<usize> {
        let mut seats: Vec<usize> = (0..self.companions.len()).collect();
        seats.sort_by(|&one, &other| self.right_m(one).total_cmp(&self.right_m(other)));
        seats
    }

    /// Whether the party can part before the `cut`th of `seats` with one side going ahead and the
    /// other back, as before a corner: not between two in one file, who would walk into each other.
    fn can_shear_at(&self, seats: &[usize], cut: usize) -> bool {
        if cut == 0 || cut == seats.len() {
            return true;
        }
        let [left, right] = [seats[cut - 1], seats[cut]];
        let bodies_m = self.companions[left].reach_m + self.companions[right].reach_m;
        self.right_m(right) - self.right_m(left) >= bodies_m
    }
}

/// Whom a party looks out for among the strangers.
#[derive(Clone, Copy)]
enum LooksOutFor {
    Everybody,
    /// Who walks can be asked for room.
    WhoStands,
}

/// How crowded one way is by the player and the strangers: by those who stand, and by everybody.
#[derive(Clone, Copy)]
struct Weighed {
    by_who_stands: Crowding,
    by_everybody: Crowding,
}

impl Weighed {
    const WITHOUT_GROUND: Self = Self {
        by_who_stands: Crowding::WITHOUT_GROUND,
        by_everybody: Crowding::WITHOUT_GROUND,
    };

    fn by(self, whom: LooksOutFor) -> Crowding {
        match whom {
            LooksOutFor::Everybody => self.by_everybody,
            LooksOutFor::WhoStands => self.by_who_stands,
        }
    }
}

/// How crowded each of a party is step by step to a side. It holds whatever the party itself aims
/// at now, and until another one steps aside.
struct WeighedSteps {
    /// The companions from the left to the right. The rows are in the same order.
    seats: Vec<usize>,
    /// Where the party can part: how many of the seats go to the left.
    cuts: Vec<usize>,
    /// Which way the right is, as in [`Aim`].
    right: Option<Vec2>,
    most_m: f32,
    to_the_left: Vec<Vec<Weighed>>,
    to_the_right: Vec<Vec<Weighed>>,
}

impl WeighedSteps {
    fn aim_m(&self, step: u16) -> f32 {
        aim_at_m(step, self.most_m)
    }
}

fn aim_at_m(step: u16, most_m: f32) -> f32 {
    most_m * f32::from(step) / f32::from(AIMS_A_SIDE)
}

/// One look of all parties near the player.
struct LookAhead<'a> {
    table: &'a TableLayout,
    residents: &'a ResidentRules,
    player: Option<Player>,
    parties: Vec<Nearby>,
}

impl LookAhead<'_> {
    fn as_good_m(&self) -> f32 {
        self.residents.metres(AS_GOOD_M)
    }

    /// Chooses how far to their right each of the party numbered `index` goes, and makes room
    /// among those who walk beside it where it has no way past without.
    fn decide(&mut self, index: usize) {
        let now = self.crowding_at_home_or_as_now(index);
        if now.is_as_good_as_free(self.as_good_m()) {
            return;
        }
        let steps = self.weigh_steps(index);
        let alone = self.take_a_better_way(index, now, &steps);
        if !alone.is_as_good_as_free(self.as_good_m()) {
            self.ask_who_walks(index, alone, &steps);
        }
    }

    /// The party goes its planned way if that is free, else on as it does. Gives how crowded it is
    /// then.
    fn crowding_at_home_or_as_now(&mut self, index: usize) -> Crowding {
        let party = &self.parties[index];
        let steps_aside = party.companions.iter().any(|one| !one.now.is_over());
        let room_m = if steps_aside {
            self.residents.metres(ROOM_TO_GO_BACK_M)
        } else {
            0.0
        };
        let home = vec![Aim::default(); party.companions.len()];
        let at_home = self.crowding(index, &home, room_m);
        if !steps_aside {
            return at_home;
        }
        if at_home.is_free() {
            self.take(index, &home);
            return Crowding::default();
        }
        self.crowding(index, &party.aims(), 0.0)
    }

    /// The party takes the best way past if it is better than `now`. Gives how crowded it is then.
    fn take_a_better_way(
        &mut self,
        index: usize,
        now: Crowding,
        steps: &[WeighedSteps],
    ) -> Crowding {
        let (best, crowding) = self.best_way_past(steps, LooksOutFor::Everybody);
        if !crowding.is_better_than(now, self.as_good_m()) {
            return now;
        }
        self.take(index, &best);
        crowding
    }

    /// Lets the party numbered `index` take the way past that is free but for people who walk, if
    /// each of them can make room without being worse off than now. Else all stays as it is, for
    /// which the party is as crowded as `alone`.
    fn ask_who_walks(&mut self, index: usize, alone: Crowding, steps: &[WeighedSteps]) {
        let as_good_m = self.as_good_m();
        let (aims, crowding) = self.best_way_past(steps, LooksOutFor::WhoStands);
        if !crowding.is_better_than(alone, as_good_m) {
            return;
        }
        let ways = self.ways_with(index, &aims);
        let asked: Vec<usize> = (0..self.parties.len())
            .filter(|&other| other != index && self.is_in_the_way(other, &ways))
            .collect();
        let before: Vec<(usize, Vec<Aim>, Crowding)> = asked
            .iter()
            .map(|&party| {
                let aims = self.parties[party].aims();
                let crowding = self.crowding(party, &aims, 0.0);
                (party, aims, crowding)
            })
            .collect();
        let own_before = self.parties[index].aims();
        self.take(index, &aims);
        for &party in &asked {
            let (reply, _) = self.best_way_past(&self.weigh_steps(party), LooksOutFor::Everybody);
            self.take(party, &reply);
        }
        let helps = self
            .crowding(index, &aims, 0.0)
            .is_better_than(alone, as_good_m)
            && before.iter().all(|(party, _, was)| {
                let now = self.crowding(*party, &self.parties[*party].aims(), 0.0);
                !was.is_better_than(now, as_good_m)
            });
        if !helps {
            self.take(index, &own_before);
            for (party, aims, _) in &before {
                self.take(*party, aims);
            }
        }
    }

    /// The companions of the party numbered `index`, each with their way with `aims`.
    fn ways_with(&self, index: usize, aims: &[Aim]) -> Vec<(&Companion, Way)> {
        let companions = self.parties[index].companions.iter().zip(aims);
        companions
            .map(|(companion, &aim)| (companion, companion.way_with(aim, self.residents)))
            .collect()
    }

    /// Whether somebody who walks in the party numbered `other` is in one of `ways`.
    fn is_in_the_way(&self, other: usize, ways: &[(&Companion, Way)]) -> bool {
        let as_good_m = self.as_good_m();
        let who_walk = self.parties[other].companions.iter();
        who_walk.filter(|one| one.walks()).any(|one| {
            ways.iter().any(|(companion, way)| {
                let crowding = self.crowding_by(companion, way, one);
                !crowding.is_as_good_as_free(as_good_m)
            })
        })
    }

    fn take(&mut self, index: usize, aims: &[Aim]) {
        self.parties[index].take(aims, self.residents);
    }

    /// Weighs every step of the party numbered `index` to either side of its way as it goes now,
    /// and before a corner also as it goes past the player.
    fn weigh_steps(&self, index: usize) -> Vec<WeighedSteps> {
        let most_m = self.farthest_m(index);
        let past_the_player = self.right_past_the_player(index).map(Some);
        iter::once(None)
            .chain(past_the_player)
            .map(|right| self.weigh_steps_beside(index, right, most_m))
            .collect()
    }

    /// Where on the map the right is as the party numbered `index` passes the player, if its way
    /// turns before that.
    fn right_past_the_player(&self, index: usize) -> Option<Vec2> {
        let player = self.player?;
        let who_heed = self.parties[index].companions.iter();
        let looks = who_heed.filter(|one| one.heeds_the_player).flat_map(|one| {
            let looks = one.planned.iter().enumerate();
            looks.map(move |(look, there)| {
                let away_m = Vec2::from(there.at).distance(player.at_look(look));
                (away_m, one.planned[0].facing, there.facing)
            })
        });
        let (_, now, there) =
            looks.min_by(|(one_m, ..), (other_m, ..)| one_m.total_cmp(other_m))?;
        let goes_straight_on = Vec2::from(now).dot(there.into()) >= STRAIGHT_ON_COS;
        (!goes_straight_on).then(|| to_the_right(there))
    }

    fn weigh_steps_beside(&self, index: usize, right: Option<Vec2>, most_m: f32) -> WeighedSteps {
        let party = &self.parties[index];
        let seats = party.left_to_right();
        let cuts = (0..=seats.len())
            .filter(|&cut| right.is_none() || party.can_shear_at(&seats, cut))
            .collect();
        let mut trial = Way::default();
        let mut to_the_left = Vec::with_capacity(seats.len());
        let mut to_the_right = Vec::with_capacity(seats.len());
        for &seat in &seats {
            let companion = &party.companions[seat];
            let mut weigh = |aim| {
                let way = companion.trial(aim, self.residents, &mut trial);
                self.weigh(index, companion, way, 0.0)
            };
            // Step zero is the same straight-ahead route on both sides.
            let home = weigh(Aim::default());
            for (side, rows) in [(-1.0, &mut to_the_left), (1.0, &mut to_the_right)] {
                let steps = (1..=AIMS_A_SIDE)
                    .map(|step| weigh(Aim::beside(side * aim_at_m(step, most_m), right)));
                rows.push(iter::once(home).chain(steps).collect());
            }
        }
        WeighedSteps {
            seats,
            cuts,
            right,
            most_m,
            to_the_left,
            to_the_right,
        }
    }

    /// The aims with which a party gets by best, some to the left and the rest to the right, and
    /// how crowded it is then. Of ways as good as each other, the one with the shortest sidestep.
    fn best_way_past(&self, steps: &[WeighedSteps], whom: LooksOutFor) -> (Vec<Aim>, Crowding) {
        let cuts = steps
            .iter()
            .flat_map(|steps| steps.cuts.iter().map(move |&cut| (steps, cut)));
        let ways: Vec<PartedWay> = cuts
            .map(|(steps, cut)| {
                let left = self.least_sidestep(&steps.to_the_left[..cut], whom);
                let right = self.least_sidestep(&steps.to_the_right[cut..], whom);
                PartedWay {
                    among: steps,
                    cut,
                    steps: [left.1, right.1],
                    crowding: left.0.worst_of(right.0),
                }
            })
            .collect();
        let as_good_m = self.as_good_m();
        let least_into_m = ways.iter().map(|way| way.crowding.into_strangers_m);
        let least_into_m = least_into_m.fold(f32::INFINITY, f32::min);
        let worth = |way: &PartedWay| {
            let sidestep_m = way.among.aim_m(way.steps[0].max(way.steps[1]));
            way.crowding.too_near_m.max(as_good_m) + sidestep_m * SIDESTEP_WEIGHT
        };
        let best = ways
            .iter()
            .filter(|way| way.crowding.into_strangers_m <= least_into_m + as_good_m)
            .min_by(|one, other| worth(one).total_cmp(&worth(other)))
            .expect("a party goes by whole at least");
        let WeighedSteps { seats, right, .. } = best.among;
        let mut aims = vec![Aim::default(); seats.len()];
        for (place, &seat) in seats.iter().enumerate() {
            let right_m = if place < best.cut {
                -best.among.aim_m(best.steps[0])
            } else {
                best.among.aim_m(best.steps[1])
            };
            aims[seat] = Aim::beside(right_m, *right);
        }
        (aims, best.crowding)
    }

    /// The least sidestep of a group among those that are as good as its best, for companions who
    /// are each as crowded as their row says step by step.
    fn least_sidestep(&self, group: &[Vec<Weighed>], whom: LooksOutFor) -> (Crowding, u16) {
        let as_good_m = self.as_good_m();
        let steps: [_; AIMS_A_SIDE as usize + 1] = std::array::from_fn(|step| {
            let companions = group.iter().map(|steps| steps[step].by(whom));
            companions.fold(Crowding::default(), Crowding::worst_of)
        });
        let least_into_m = steps.iter().map(|step| step.into_strangers_m);
        let least_into_m = least_into_m.fold(f32::INFINITY, f32::min);
        let leads_least_into = |step: &Crowding| step.into_strangers_m <= least_into_m + as_good_m;
        let candidates = steps.iter().filter(|step| leads_least_into(step));
        let least_near_m = candidates.map(|step| step.too_near_m);
        let good_m = least_near_m.fold(f32::INFINITY, f32::min).max(as_good_m);
        (0..)
            .zip(&steps)
            .find(|(_, step)| leads_least_into(step) && step.too_near_m <= good_m)
            .map(|(step, &crowding)| (crowding, step))
            .expect("the best is among them")
    }

    /// How far the party numbered `index` steps aside at the most: far only for the player, and to
    /// get round somebody who stands on its way and cannot make room. Who had to go that far has
    /// the same choice until they are back, for the way on may lie out there.
    fn farthest_m(&self, index: usize) -> f32 {
        let rules = &self.residents.gives_way;
        let strangers = self.strangers_of(index).filter(|other| !other.walks());
        let strangers: Vec<&Companion> = strangers.collect();
        let mut trial = Way::default();
        let mut meets_who_makes_no_room = |companion: &Companion| {
            let way = companion.trial(Aim::default(), self.residents, &mut trial);
            self.crowded_by_the_player_m(companion, way, 0.0) > 0.0
                || strangers
                    .iter()
                    .any(|other| !self.crowding_by(companion, way, other).is_free())
        };
        let far_m = rules.neighbour_m + ROUNDING_M;
        let is_far_aside = |companion: &Companion| companion.now.by.length() > far_m;
        let mut companions = self.parties[index].companions.iter();
        if companions.any(|one| is_far_aside(one) || meets_who_makes_no_room(one)) {
            rules.most_m
        } else {
            rules.neighbour_m
        }
    }

    fn strangers_of(&self, index: usize) -> impl Iterator<Item = &Companion> {
        let parties = self.parties.iter().enumerate();
        parties
            .filter(move |&(other, _)| other != index)
            .flat_map(|(_, party)| &party.companions)
    }

    /// How crowded the party numbered `index` is with `aims`. `room_m` more is asked for to the
    /// player.
    fn crowding(&self, index: usize, aims: &[Aim], room_m: f32) -> Crowding {
        let mut trial = Way::default();
        let companions = self.parties[index].companions.iter().zip(aims);
        companions
            .map(|(companion, &aim)| {
                let way = companion.trial(aim, self.residents, &mut trial);
                self.weigh(index, companion, way, room_m)
            })
            .map(|weighed| weighed.by_everybody)
            .fold(Crowding::default(), Crowding::worst_of)
    }

    fn weigh(&self, index: usize, companion: &Companion, way: &Way, room_m: f32) -> Weighed {
        if !self.stays_level(companion, way) {
            return Weighed::WITHOUT_GROUND;
        }
        let by_the_player = Crowding {
            into_strangers_m: 0.0,
            too_near_m: self.crowded_by_the_player_m(companion, way, room_m),
        };
        let alone = Weighed {
            by_who_stands: by_the_player,
            by_everybody: by_the_player,
        };
        self.strangers_of(index).fold(alone, |so_far, other| {
            let crowding = self.crowding_by(companion, way, other);
            Weighed {
                by_who_stands: if other.walks() {
                    so_far.by_who_stands
                } else {
                    so_far.by_who_stands.worst_of(crowding)
                },
                by_everybody: so_far.by_everybody.worst_of(crowding),
            }
        })
    }

    /// How crowded somebody who goes `way` is by `other`.
    fn crowding_by(&self, companion: &Companion, way: &Way, other: &Companion) -> Crowding {
        // Two who go as planned were compared when their trips were made.
        if way.is_as_planned && other.now.is_over() {
            return Crowding::default();
        }
        let bodies_m = companion.reach_m + other.reach_m;
        let body_limit = bodies_m + self.residents.metres(ROOM_TO_A_STRANGER_M);
        let liked_m = bodies_m + self.residents.body_room.strangers_m;
        if !way.may_meet(&other.way, liked_m.max(body_limit)) {
            return Crowding::default();
        }
        let [body, comfort] = way.nearest_anew_m(&other.way, [body_limit, liked_m]);
        let into_strangers_m = (body_limit - body).max(0.0);
        Crowding {
            into_strangers_m,
            too_near_m: (liked_m - comfort).max(0.0) - into_strangers_m,
        }
    }

    /// By how much somebody who goes `way` comes too near to the player.
    fn crowded_by_the_player_m(&self, companion: &Companion, way: &Way, room_m: f32) -> f32 {
        let Some(player) = self.player.filter(|_| companion.heeds_the_player) else {
            return 0.0;
        };
        let residents = self.residents;
        let kept_m = residents.metres(ROOM_TO_THE_PLAYER_M) + room_m;
        let needed_m = companion.reach_m + residents.gives_way.player_m + kept_m;
        let looks = way.places.windows(2).zip(&companion.planned).enumerate();
        let legs = looks.map(|(look, (leg, moment))| {
            let from = player.at_look(look);
            let sidestep = leg[0] - Vec2::from(moment.at);
            if is_left_behind(player, from, moment, sidestep, residents) {
                return (f32::INFINITY, f32::INFINITY);
            }
            leg_m([leg[0] - from, leg[1] - player.at_look(look + 1)])
        });
        let nearest_m = nearest_anew_m(way.places[0].distance(player.at), legs, [needed_m])[0];
        (needed_m - nearest_m).max(0.0)
    }

    /// Whether there is ground, as high as on the planned way, all along `way`.
    fn stays_level(&self, companion: &Companion, way: &Way) -> bool {
        if way.is_as_planned {
            return true;
        }
        let planned = companion.planned.iter().zip(&companion.planned_altitudes_m);
        way.places
            .iter()
            .zip(planned)
            .all(|(&at, (moment, planned_m))| {
                let at: Point = at.into();
                at == moment.at
                    || matches!(
                        (planned_m, walker_altitude_m(self.table, at, || 0.0)),
                        (Some(planned_m), Some(beside_m))
                            if (planned_m - beside_m).abs() <= self.residents.gives_way.level_m
                    )
            })
    }
}

#[cfg(test)]
pub(in crate::home) mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::home::{
        crowd::Route,
        layout::builtin_table,
        walkers::life::{LifeState, Side, Talk},
    };

    thread_local! {
        static WAYS: Cell<u64> = const { Cell::new(0) };
    }

    pub(super) fn count_a_way() {
        WAYS.set(WAYS.get() + 1);
    }

    /// How many ways were weighed on this thread so far: what the looks ahead cost.
    pub(in crate::home) fn ways_counted() -> u64 {
        WAYS.get()
    }

    /// How far each of these people's bodies reaches.
    const REACH_M: f32 = 0.3;
    const PACE_M_S: f32 = 1.4;

    /// Somebody who starts at `at` and goes north at `pace_m_s`, or stands there.
    struct Someone {
        at: Vec2,
        pace_m_s: f32,
        now: Sidestep,
    }

    impl Someone {
        fn who_walks(east: f32) -> Self {
            Self {
                at: Vec2::new(east, 0.0),
                pace_m_s: PACE_M_S,
                now: Sidestep::default(),
            }
        }

        /// Somebody who has stepped aside to `east`, `ahead_m` to the north, and stands there.
        fn who_stands(east: f32, ahead_m: f32) -> Self {
            const BY: Vec2 = Vec2::new(0.1, 0.0);
            Self {
                at: Vec2::new(east, -ahead_m) - BY,
                pace_m_s: 0.0,
                now: Sidestep {
                    by: BY,
                    aim: Aim::beside(BY.x, None),
                    ..Sidestep::default()
                },
            }
        }

        /// Somebody who has stepped aside to `east`, 3.3 m to the north, and hardly walks on.
        fn who_dawdles(east: f32) -> Self {
            Self {
                pace_m_s: 0.1,
                ..Self::who_stands(east, 3.3)
            }
        }

        /// Somebody at 0 who walks `aside_m` to the right of their line and wants to be at `aim_m`.
        fn who_is_aside(aside_m: f32, aim_m: f32) -> Self {
            Self {
                now: Sidestep {
                    by: Vec2::new(aside_m, 0.0),
                    aim: Aim::beside(aim_m, None),
                    ..Sidestep::default()
                },
                ..Self::who_walks(0.0)
            }
        }

        fn planned(&self, looks: u16) -> Vec<Moment> {
            let activity = if self.pace_m_s > 0.0 {
                Activity::Walk
            } else {
                Activity::Stand
            };
            let state = LifeState {
                activity,
                phase: 0.0,
                speed_mps: self.pace_m_s,
                talk: Talk::Silent,
                side: Side::Right,
                is_beside: false,
                started_s: 0.0,
                ends_s: 60.0,
                gait: Gait::Follows,
            };
            (0..=looks)
                .map(|look| {
                    let gone_m = self.pace_m_s * f32::from(look) * LOOK_STEP_S;
                    Moment {
                        at: (self.at - Vec2::new(0.0, gone_m)).into(),
                        facing: [0.0, -1.0],
                        state,
                    }
                })
                .collect()
        }
    }

    /// Runs `check` on one look at `people`, each a party of their own. The player, if any, stands
    /// as many metres to the east and to the north of where a walker at 0 starts.
    fn with_a_look(
        people: &[Someone],
        player: Option<[f32; 2]>,
        check: impl FnOnce(&mut LookAhead),
    ) {
        with_parties(people.chunks(1), player, check);
    }

    /// The same for `parties` of several.
    fn with_parties<'p>(
        parties: impl Iterator<Item = &'p [Someone]>,
        player: Option<[f32; 2]>,
        check: impl FnOnce(&mut LookAhead),
    ) {
        let table = builtin_table();
        let residents = ResidentRules::as_written();
        let player = player.map(|[east, ahead_m]| Player {
            at: Vec2::new(east, -ahead_m),
            altitude_m: table.root_height_m(),
            goes_m_s: Vec2::ZERO,
        });
        let looks = (residents.gives_way.looks_ahead_s / LOOK_STEP_S).ceil() as u16;
        let mut numbers = 0..;
        let parties = parties.map(|people| {
            let companions = people.iter().zip(&mut numbers).map(|(someone, number)| {
                Companion::who_goes(
                    (number, REACH_M),
                    someone.now,
                    someone.planned(looks),
                    (&table, &residents),
                    player,
                )
            });
            Nearby {
                companions: companions.collect(),
            }
        });
        check(&mut LookAhead {
            table: &table,
            residents: &residents,
            player,
            parties: parties.collect(),
        });
    }

    fn aim_m(look: &LookAhead, party: usize) -> f32 {
        look.parties[party].aims()[0].right_m
    }

    /// Lets a party that is not free choose for itself. Gives how crowded it is then.
    fn choose_alone(look: &mut LookAhead, party: usize) -> (Crowding, Vec<WeighedSteps>) {
        let now = look.crowding_at_home_or_as_now(party);
        let steps = look.weigh_steps(party);
        (look.take_a_better_way(party, now, &steps), steps)
    }

    fn is_past(look: &LookAhead, party: usize) -> bool {
        let crowding = look.crowding(party, &look.parties[party].aims(), 0.0);
        crowding.is_as_good_as_free(look.as_good_m())
    }

    #[test]
    fn a_stranger_close_by_does_not_hide_the_player() {
        // The stranger walks abreast on the left, 4 cm from body to body. The way on the right is
        // free, and every way comes from as near to the stranger.
        let people = [Someone::who_walks(0.0), Someone::who_walks(-0.64)];
        with_a_look(&people, Some([-0.1, 3.3]), |look| {
            look.decide(0);
            assert!(aim_m(look, 0) > 0.4, "{}", aim_m(look, 0));
            assert!(is_past(look, 0));
        });
    }

    #[test]
    fn who_draws_apart_from_somebody_is_not_crowded_by_them() {
        let line_m = 1.0;
        let nearest_m = |distances_m: &[f32]| {
            let legs = distances_m
                .windows(2)
                .map(|leg| (leg[0].min(leg[1]), leg[1]));
            nearest_anew_m(distances_m[0], legs, [line_m])[0]
        };
        assert_eq!(nearest_m(&[0.5, 0.7, 0.9]), f32::INFINITY);
        // Nearer first, no farther at all, and apart but back again: each counts.
        assert_eq!(nearest_m(&[0.5, 0.4, 0.9]), 0.4);
        assert_eq!(nearest_m(&[0.5, 0.5, 0.5]), 0.5);
        assert_eq!(nearest_m(&[0.5, 1.2, 0.8]), 0.8);
        assert_eq!(nearest_m(&[1.2, 0.9, 1.4]), 0.9);
    }

    #[test]
    fn crossing_the_body_limit_does_not_end_the_comfort_exemption() {
        let legs = [(0.4, 0.7), (0.7, 0.8), (0.8, 1.2)];
        let mut measured = 0;
        let distances = legs.into_iter().inspect(|_| measured += 1);
        assert_eq!(
            nearest_anew_m(0.4, distances, [0.6, 1.0]),
            [0.7, f32::INFINITY]
        );
        assert_eq!(measured, legs.len());
        let returning = legs.into_iter().chain([(0.55, 0.55)]);
        assert_eq!(nearest_anew_m(0.4, returning, [0.6, 1.0]), [0.55; 2]);
    }

    #[test]
    fn swept_boxes_reject_parallel_paths_but_keep_crossings_and_bends() {
        let residents = ResidentRules::as_written();
        let walker = Someone::who_walks(0.0);
        let path = walker.planned(20);
        let straight = Way::of(walker.now, &path, &residents);
        let mut other = Way::of(walker.now, &Someone::who_walks(2.0).planned(20), &residents);
        assert!(!straight.may_meet(&other, 1.0));
        assert!(straight.may_meet(&other, 2.0));

        let mut bend = path[..3].to_vec();
        for (moment, x) in bend.iter_mut().zip([-2., 2., -2.]) {
            moment.at[0] = x;
        }
        let storage = other.places.as_ptr();
        other.project(walker.now, &bend, &residents);
        assert_eq!(storage, other.places.as_ptr());
        assert_eq!(other.places.len(), 3);
        assert!(straight.may_meet(&other, 0.1));
        assert_eq!(straight.nearest_anew_m(&other, [0.1, 0.5]), [0.; 2]);
        other.project(walker.now, &Someone::who_walks(3.0).planned(20), &residents);
        assert!(!straight.may_meet(&other, 1.0));
    }

    #[test]
    fn who_walks_beside_makes_room_in_the_same_look_where_there_is_no_way_without() {
        // Somebody who stands closes the left, and on the right one walks abreast, 1 m away.
        let people = [
            Someone::who_walks(0.0),
            Someone::who_walks(1.0),
            Someone::who_stands(-0.8, 3.3),
        ];
        with_a_look(&people, Some([0.0, 3.3]), |look| {
            let (alone, _) = choose_alone(look, 0);
            assert!(!alone.is_as_good_as_free(look.as_good_m()), "{alone:?}");

            look.decide(0);

            assert!(aim_m(look, 1) > 0.1, "{}", aim_m(look, 1));
            assert!(is_past(look, 0) && is_past(look, 1));
        });
    }

    #[test]
    fn nobody_moves_for_a_neighbour_whom_it_does_not_help() {
        // As above, but on the neighbour's right somebody stands too.
        let people = [
            Someone::who_walks(0.0),
            Someone::who_walks(1.0),
            Someone::who_stands(-0.8, 3.3),
            Someone::who_stands(1.7, 3.3),
        ];
        with_a_look(&people, Some([0.0, 3.3]), |look| {
            let (alone, steps) = choose_alone(look, 0);
            let before = [0, 1].map(|party| aim_m(look, party));

            look.ask_who_walks(0, alone, &steps);

            assert_eq!([0, 1].map(|party| aim_m(look, party)), before);
        });
    }

    /// Fails if whoever is asked for room counts only as crowded by strangers, not by the player.
    #[test]
    fn a_neighbour_is_asked_for_room_but_not_to_step_into_the_player() {
        // Straight on and on the left people stand, on the right a neighbour with a free way walks
        // abreast. Beside them the player stands far enough away, and then where they would go.
        let people = [
            Someone::who_walks(0.0),
            Someone::who_walks(1.0),
            Someone::who_stands(0.0, 3.3),
            Someone::who_stands(-0.8, 3.3),
        ];
        for (player_east, makes_room) in [(2.5, true), (1.7, false)] {
            with_a_look(&people, Some([player_east, 3.3]), |look| {
                let alone = look.crowding(0, &[Aim::default()], 0.0);
                assert!(!alone.is_as_good_as_free(look.as_good_m()), "{alone:?}");
                assert!(look.crowding(1, &[Aim::default()], 0.0).is_free());

                let steps = look.weigh_steps(0);
                look.ask_who_walks(0, alone, &steps);

                let aims_m = [0, 1].map(|party| aim_m(look, party));
                if makes_room {
                    assert!(aims_m[1] > 0.1, "{aims_m:?}");
                } else {
                    assert_eq!(aims_m, [0.0, 0.0]);
                }
            });
        }
    }

    #[test]
    fn somebody_who_stands_beside_their_place_is_walked_round_without_a_player() {
        let people = [Someone::who_walks(0.0), Someone::who_stands(0.0, 3.3)];
        with_a_look(&people, None, |look| {
            look.decide(0);
            assert!(aim_m(look, 0).abs() > look.residents.gives_way.neighbour_m);
            assert!(is_past(look, 0));
        });
    }

    /// Fails if who had to go far aside for the player finds no way there once the player is gone.
    #[test]
    fn who_is_far_aside_still_finds_the_way_between_two_people_there() {
        // One is on their line, and the farthest way leads into the other.
        let people = [
            Someone::who_is_aside(-0.61, -0.9),
            Someone::who_dawdles(0.0),
            Someone::who_dawdles(-1.47),
        ];
        with_a_look(&people, None, |look| {
            assert!(!is_past(look, 0));
            look.decide(0);
            assert!(is_past(look, 0), "aims {}", aim_m(look, 0));
        });
    }

    #[test]
    fn who_is_not_far_aside_goes_no_farther_for_somebody_who_walks() {
        let people = [Someone::who_is_aside(-0.3, -0.3), Someone::who_dawdles(0.0)];
        with_a_look(&people, None, |look| {
            look.decide(0);
            assert!(!is_past(look, 0));
            assert!(aim_m(look, 0).abs() <= look.residents.gives_way.neighbour_m);
        });
    }

    #[test]
    fn who_is_far_aside_goes_back_to_their_way_when_it_is_free() {
        with_a_look(&[Someone::who_is_aside(-0.61, -0.9)], None, |look| {
            look.decide(0);
            assert_eq!(aim_m(look, 0), 0.0);
        });
    }

    /// How far people walk north before they come to the corner, which is at 0.
    const TO_THE_CORNER_M: f32 = 6.0;

    /// People who walk north to a corner and round it to the east or the west, each the length of
    /// their own line. They come abreast, and behind the corner the inner one is ahead by twice the
    /// room between their lines: 1.4 m for two who walk 0.7 m apart. Parties of the game stay level
    /// round a corner, as on a [`Route`].
    #[derive(Clone, Copy)]
    struct RoundACorner {
        /// 1 to the east, -1 to the west.
        turns_right: f32,
    }

    impl RoundACorner {
        fn at(self, file_m: f32, walked_m: f32) -> Vec2 {
            let corner = Vec2::new(file_m, self.turns_right * file_m);
            let to_the_corner_m = TO_THE_CORNER_M - corner.y - walked_m;
            if to_the_corner_m > 0.0 {
                corner + Vec2::new(0.0, to_the_corner_m)
            } else {
                corner - Vec2::new(self.turns_right * to_the_corner_m, 0.0)
            }
        }
    }

    /// Somebody who walks a line that has them `at` a place after so many metres, at `clock_s`.
    fn moment_on(at: impl Fn(f32) -> Vec2, clock_s: f32) -> Moment {
        /// As the city's ways swing round a corner.
        const SWING_M: f32 = 0.6;
        let walked_m = PACE_M_S * clock_s;
        let [behind, ahead] = [-SWING_M, SWING_M].map(|by_m| at(walked_m + by_m));
        Moment {
            at: at(walked_m).into(),
            facing: (ahead - behind).normalize().into(),
            ..Someone::who_walks(0.0).planned(0)[0]
        }
    }

    /// How far the deepest of a party comes into the player, and into another of them. Less than 0
    /// is room.
    struct Deepest {
        into_the_player_m: f32,
        into_each_other_m: f32,
    }

    /// Walks a party past a player who stands at `stands_at`, from long before they see them until
    /// all are past. `at` has the place of whoever walks in a file after so many metres.
    fn walk_past_the_player(
        files_m: &[f32],
        at: impl Fn(f32, f32) -> Vec2,
        stands_at: Vec2,
    ) -> Deepest {
        const PICTURE_S: f32 = 1.0 / 30.0;
        const PICTURES_A_LOOK: u16 = 3;
        let table = builtin_table();
        let residents = ResidentRules::as_written();
        let rules = &residents.gives_way;
        let player = Player {
            at: stands_at,
            altitude_m: table.root_height_m(),
            goes_m_s: Vec2::ZERO,
        };
        let moment = |file_m, clock_s| moment_on(|walked_m| at(file_m, walked_m), clock_s);
        let looks = (rules.looks_ahead_s / LOOK_STEP_S).ceil() as u16;
        let mut sidesteps = vec![Sidestep::default(); files_m.len()];
        let mut deepest = Deepest {
            into_the_player_m: f32::NEG_INFINITY,
            into_each_other_m: f32::NEG_INFINITY,
        };
        for picture in 0..240_u16 {
            let clock_s = f32::from(picture) * PICTURE_S;
            if picture.is_multiple_of(PICTURES_A_LOOK) {
                let companions = (0..).zip(files_m).zip(&sidesteps);
                let companions = companions.map(|((number, &file_m), &now)| {
                    let planned = (0..=looks)
                        .map(|look| moment(file_m, clock_s + f32::from(look) * LOOK_STEP_S))
                        .collect();
                    let around = (&table, &residents);
                    Companion::who_goes((number, REACH_M), now, planned, around, Some(player))
                });
                let mut look = LookAhead {
                    table: &table,
                    residents: &residents,
                    player: Some(player),
                    parties: vec![Nearby {
                        companions: companions.collect(),
                    }],
                };
                look.decide(0);
                let companions = &look.parties[0].companions;
                sidesteps = companions.iter().map(|one| one.now).collect();
            }
            let mut places: Vec<Vec2> = Vec::with_capacity(files_m.len());
            for (&file_m, sidestep) in files_m.iter().zip(&mut sidesteps) {
                let moment = moment(file_m, clock_s);
                let place = Vec2::from(moment.at) + sidestep.by;
                let into_the_player_m = REACH_M + rules.player_m - place.distance(player.at);
                deepest.into_the_player_m = deepest.into_the_player_m.max(into_the_player_m);
                for other in &places {
                    let into_the_other_m = 2.0 * REACH_M - place.distance(*other);
                    deepest.into_each_other_m = deepest.into_each_other_m.max(into_the_other_m);
                }
                places.push(place);
                *sidestep = sidestep.later(&moment, PICTURE_S, &residents);
            }
        }
        deepest
    }

    /// Fails if a sidestep taken before a corner does not lead past the player behind it.
    #[test]
    fn a_player_who_stands_just_round_a_corner_is_passed_and_not_touched() {
        const ALONE: &[f32] = &[0.0];
        const ABREAST: &[f32] = &[-0.35, 0.35];
        for (files_m, beyond_m) in [(ALONE, 0.7), (ALONE, 1.0), (ABREAST, 0.7), (ABREAST, 0.9)] {
            for turns_right in [1.0, -1.0] {
                let party = RoundACorner { turns_right };
                let stands_at = Vec2::new(turns_right * beyond_m, 0.0);
                let at = |file_m, walked_m| party.at(file_m, walked_m);
                let into_m = walk_past_the_player(files_m, at, stands_at).into_the_player_m;
                assert!(
                    into_m <= 0.0,
                    "{files_m:?} turn {turns_right}, {beyond_m} m on: {into_m} m into the player"
                );
            }
        }
    }

    /// Fails if two abreast, as far apart as a party walks on the city's own way round a corner,
    /// touch the player behind it or each other.
    #[test]
    fn two_abreast_on_a_route_round_a_corner_touch_neither_the_player_nor_each_other() {
        const BEHIND_THE_CORNER_M: f32 = 10.0;
        let shoulders_m = ResidentRules::as_written().body_room.shoulders_m;
        let files_m = [-0.5, 0.5].map(|share: f32| share * (2.0 * REACH_M + shoulders_m));
        for turns_right in [1.0, -1.0] {
            let route = Route::through(vec![
                [0.0, TO_THE_CORNER_M],
                [0.0, 0.0],
                [turns_right * BEHIND_THE_CORNER_M, 0.0],
            ]);
            let at = |file_m, walked_m| Vec2::from(route.at(walked_m, file_m).0);
            for beyond_m in [0.7, 0.9] {
                let stands_at = Vec2::new(turns_right * beyond_m, 0.0);
                let Deepest {
                    into_the_player_m,
                    into_each_other_m,
                } = walk_past_the_player(&files_m, at, stands_at);
                assert!(
                    into_the_player_m <= 0.0 && into_each_other_m <= 0.0,
                    "turn {turns_right}, {beyond_m} m on: {into_the_player_m} m into the player, \
                     {into_each_other_m} m into each other"
                );
            }
        }
    }

    /// Fails if of two in one file the one could go back and the other ahead before a corner.
    #[test]
    fn a_party_parts_before_a_corner_only_between_people_abreast() {
        let mut behind = Someone::who_walks(0.0);
        behind.at.y = 1.2;
        let party = [Someone::who_walks(0.0), behind, Someone::who_walks(0.7)];
        with_parties([&party[..]].into_iter(), None, |look| {
            let cuts = |right| look.weigh_steps_beside(0, right, 0.9).cuts;
            assert_eq!(cuts(Some(Vec2::Y)), [0, 2, 3]);
            assert_eq!(cuts(None), [0, 1, 2, 3]);
        });
    }

    /// The look ahead with every way built and weighed anew for each question, once for everybody
    /// and once for who stands: what weighing them once has to come to.
    mod anew {
        use super::*;

        pub fn decide(look: &mut LookAhead, index: usize) {
            let as_good_m = look.as_good_m();
            let now = look.crowding_at_home_or_as_now(index);
            if now.is_as_good_as_free(as_good_m) {
                return;
            }
            let (best, crowding) = best_way_past(look, index, LooksOutFor::Everybody);
            let alone = if crowding.is_better_than(now, as_good_m) {
                look.take(index, &best);
                crowding
            } else {
                now
            };
            if !alone.is_as_good_as_free(as_good_m) {
                ask_who_walks(look, index, alone);
            }
        }

        fn ask_who_walks(look: &mut LookAhead, index: usize, alone: Crowding) {
            let as_good_m = look.as_good_m();
            let (aims, crowding) = best_way_past(look, index, LooksOutFor::WhoStands);
            if !crowding.is_better_than(alone, as_good_m) {
                return;
            }
            let is_asked = |&other: &usize| {
                other != index && look.is_in_the_way(other, &look.ways_with(index, &aims))
            };
            let asked: Vec<usize> = (0..look.parties.len()).filter(is_asked).collect();
            let before: Vec<(usize, Vec<Aim>, Crowding)> = asked
                .iter()
                .map(|&party| (party, look.parties[party].aims(), crowding_of(look, party)))
                .collect();
            let own_before = look.parties[index].aims();
            look.take(index, &aims);
            for &party in &asked {
                let (reply, _) = best_way_past(look, party, LooksOutFor::Everybody);
                look.take(party, &reply);
            }
            let helps = crowding_of(look, index).is_better_than(alone, as_good_m)
                && before.iter().all(|(party, _, was)| {
                    !was.is_better_than(crowding_of(look, *party), as_good_m)
                });
            if !helps {
                look.take(index, &own_before);
                for (party, aims, _) in &before {
                    look.take(*party, aims);
                }
            }
        }

        fn best_way_past(
            look: &LookAhead,
            index: usize,
            whom: LooksOutFor,
        ) -> (Vec<Aim>, Crowding) {
            let most_m = look.farthest_m(index);
            let seats = look.parties[index].left_to_right();
            let weigh_to = |side: f32| {
                let row = |&seat: &usize| {
                    let companion = &look.parties[index].companions[seat];
                    let weigh = |step| {
                        let aim = Aim::beside(side * aim_at_m(step, most_m), None);
                        let way = companion.way_with(aim, look.residents);
                        let crowding = crowding_on(look, index, companion, &way, whom);
                        Weighed {
                            by_who_stands: crowding,
                            by_everybody: crowding,
                        }
                    };
                    (0..=AIMS_A_SIDE).map(weigh).collect()
                };
                seats.iter().map(row).collect()
            };
            let steps = WeighedSteps {
                to_the_left: weigh_to(-1.0),
                to_the_right: weigh_to(1.0),
                most_m,
                cuts: (0..=seats.len()).collect(),
                right: None,
                seats: seats.clone(),
            };
            look.best_way_past(&[steps], whom)
        }

        /// How crowded a party is as it goes now.
        pub fn crowding_of(look: &LookAhead, index: usize) -> Crowding {
            look.parties[index]
                .companions
                .iter()
                .map(|one| crowding_on(look, index, one, &one.way, LooksOutFor::Everybody))
                .fold(Crowding::default(), Crowding::worst_of)
        }

        fn crowding_on(
            look: &LookAhead,
            index: usize,
            companion: &Companion,
            way: &Way,
            whom: LooksOutFor,
        ) -> Crowding {
            if !look.stays_level(companion, way) {
                return Crowding::WITHOUT_GROUND;
            }
            let by_the_player = Crowding {
                into_strangers_m: 0.0,
                too_near_m: look.crowded_by_the_player_m(companion, way, 0.0),
            };
            look.strangers_of(index)
                .filter(|other| matches!(whom, LooksOutFor::Everybody) || !other.walks())
                .map(|other| look.crowding_by(companion, way, other))
                .fold(by_the_player, Crowding::worst_of)
        }
    }

    /// From 0 to 1, and always the same.
    fn drawn(number: u32) -> f32 {
        let mixed = number.wrapping_mul(0x9E37_79B9);
        let mixed = (mixed ^ (mixed >> 15)).wrapping_mul(0x85EB_CA6B);
        f32::from((mixed >> 16) as u16) / 65_536.0
    }

    /// Three to six people close together, some of whom stand or step aside already.
    fn made_up_people(scene: u32) -> Vec<Someone> {
        let people = (0..3 + scene % 4).map(|one| {
            let draw = |nth: u32| drawn(scene * 64 + one * 8 + nth);
            let east = 2.8 * draw(1) - 1.4;
            let mut someone = if draw(0) < 0.4 {
                Someone::who_stands(east, 2.0 + 2.0 * draw(2))
            } else {
                Someone::who_walks(east)
            };
            someone.at.y -= draw(5);
            if draw(4) < 0.5 {
                let aside_m = 0.3 * draw(3) - 0.15;
                someone.now.by.x = aside_m;
                someone.now.aim = Aim::beside(aside_m, None);
            }
            someone
        });
        people.collect()
    }

    /// Every aim and every crowding after each party has decided, in bits, and in how many of the
    /// decisions somebody else stepped aside too.
    fn decided(scene: u32, decide: impl Fn(&mut LookAhead, usize)) -> (Vec<[u32; 3]>, u32) {
        let people = made_up_people(scene);
        let [east, ahead_m] = [60, 61].map(|nth| 2.0 * drawn(scene * 64 + nth));
        let player = (!scene.is_multiple_of(5)).then_some([east - 1.0, ahead_m + 2.0]);
        let (mut bits, mut asked) = (Vec::new(), 0);
        with_parties(people.chunks(1 + scene as usize % 2), player, |look| {
            for index in 0..look.parties.len() {
                let aims = |look: &LookAhead| -> Vec<Vec<Aim>> {
                    look.parties.iter().map(Nearby::aims).collect()
                };
                let before = aims(look);
                decide(look, index);
                let after = aims(look);
                let others = before.iter().zip(&after).enumerate();
                asked += u32::from(
                    others
                        .filter(|(other, _)| *other != index)
                        .any(|(_, (a, b))| a != b),
                );
                for (party, aims) in after.iter().enumerate() {
                    let crowding = anew::crowding_of(look, party);
                    let crowding = [crowding.into_strangers_m, crowding.too_near_m];
                    bits.extend(
                        aims.iter()
                            .map(|aim| [aim.right_m, crowding[0], crowding[1]].map(f32::to_bits)),
                    );
                }
            }
        });
        (bits, asked)
    }

    /// Fails if a way weighed once is used where it no longer holds, or if who stands and who walks
    /// are mixed up.
    #[test]
    fn ways_weighed_once_lead_everybody_where_ways_weighed_anew_do_to_the_bit() {
        let mut others_asked = 0;
        for scene in 0..200 {
            let (once, asked) = decided(scene, |look, index| look.decide(index));
            let (anew, _) = decided(scene, anew::decide);
            assert_eq!(once, anew, "scene {scene}");
            others_asked += asked;
        }
        assert!(
            others_asked > 10,
            "only {others_asked} decisions ask others"
        );
    }

    /// Somebody at a bench by their timetable, `at` there.
    fn at_a_bench(at: Vec2, gait: Gait) -> Moment {
        let who_stands = Someone {
            at,
            pace_m_s: 0.0,
            now: Sidestep::default(),
        };
        let mut moment = who_stands.planned(0)[0];
        moment.state.gait = gait;
        moment
    }

    const TURNS: Gait = Gait::TurnsToSit {
        angle: 3.0,
        done: 0.5,
    };

    #[test]
    fn who_is_beside_the_seat_stays_where_they_are_until_they_walk_on() {
        let beside = Sidestep {
            by: Vec2::new(0.4, 0.0),
            ..Sidestep::default()
        };
        let [arrives, stands] = [Vec2::ZERO, Vec2::new(0.0, 0.5)];

        let stays = beside.before_a_bench(&at_a_bench(arrives, TURNS), false, OFF_SEAT_M);
        let still = stays.before_a_bench(&at_a_bench(stands, TURNS), false, OFF_SEAT_M);

        assert_eq!(stays.stays_up_at, Some(Vec2::new(0.4, 0.0)));
        assert_eq!(stands + still.by, Vec2::new(0.4, 0.0));
        let walks_on = Someone::who_walks(0.0).planned(0)[0];
        let leaves = still.before_a_bench(&walks_on, false, OFF_SEAT_M);
        assert_eq!((leaves.stays_up_at, leaves.by), (None, still.by));
    }

    #[test]
    fn nobody_steps_back_into_the_player_and_who_sits_already_stays_seated() {
        let on_their_line = Sidestep::default();
        let turns = at_a_bench(Vec2::ZERO, TURNS);
        let sits = at_a_bench(Vec2::ZERO, Gait::Sits { done: 0.5 });
        let stays_up = |moment: &Moment, player_is_in_the_way: bool| {
            let then = on_their_line.before_a_bench(moment, player_is_in_the_way, OFF_SEAT_M);
            then.stays_up_at.is_some()
        };
        assert!(stays_up(&turns, true));
        assert!(!stays_up(&turns, false));
        // The first of two waits there for the second.
        let waits = at_a_bench(
            Vec2::ZERO,
            Gait::Stands {
                for_s: 0.5,
                left_s: 1.0,
            },
        );
        assert!(stays_up(&waits, true));
        assert!(!stays_up(&waits, false));
        assert!(!stays_up(&sits, true));
    }

    #[test]
    fn a_hair_beside_the_seat_is_no_reason_to_stand() {
        let nearly = Sidestep {
            by: Vec2::new(0.9 * OFF_SEAT_M, 0.0),
            ..Sidestep::default()
        };
        let turns = at_a_bench(Vec2::ZERO, TURNS);
        assert_eq!(nearly.before_a_bench(&turns, false, OFF_SEAT_M), nearly);
    }
}
