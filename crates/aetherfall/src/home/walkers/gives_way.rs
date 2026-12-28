//! People on their way step aside for whoever walks the city on foot (Gregory, *Game Engine
//! Architecture*, steering and avoidance). The timetable knows nothing of it: a sidestep lies on
//! top of the place it gives, and is nothing at all while nobody is on foot.
//!
//! Each party looks a few seconds ahead. It goes its planned way when that is free, else on as it
//! steps aside now, and only when neither is free it looks for another way past, some on the left
//! and some on the right. A party that another one's sidestep crowds does the same, by less.

use std::collections::BTreeMap;

use bevy::prelude::*;
use serde::Deserialize;

use super::{
    figures::ResidentRules,
    life::{Activity, Moment, StreetLife, Walker, WalkerId},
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
/// Ground no foot may be set on counts as this crowded: far more than any body.
const NO_GROUND_M: f32 = 100.0;
/// Stepping into somebody of another party counts as this crowded and more: rather into the player.
const INTO_A_STRANGER_M: f32 = 10.0;
/// Who comes nearer than this to a stranger's body counts as stepping into them, for the looks
/// ahead are a little rough. In real metres.
const ROOM_TO_A_STRANGER_M: f32 = 0.05;
/// A party in the way that walks can step aside itself, so it counts for less than one that stands.
const WALKING_STRANGER_SHARE: f32 = 0.5;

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
}

/// How far somebody is from the place their timetable gives, and how that changes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Sidestep {
    by: Vec2,
    velocity_m_s: Vec2,
    /// How far to their right they want to be.
    aim_m: f32,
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
        let to_go = to_the_right(moment.facing) * self.aim_m - self.by;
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

fn walks(moment: &Moment) -> bool {
    moment.state.speed_mps > 0.0 && moment.state.activity != Activity::Play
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
        self.next_look_in_s -= lasts_s;
        if self.next_look_in_s <= 0.0 {
            self.next_look_in_s = LOOKS_EVERY_S;
            self.look_ahead(around, player, clock_s);
        }
        for (&walker, sidestep) in &mut self.sidesteps {
            let moment = around.streets.moment(WalkerId(walker), clock_s);
            *sidestep = sidestep.later(&moment, lasts_s, around.residents);
        }
        self.sidesteps.retain(|_, sidestep| !sidestep.is_over());
    }

    /// `moment` of `walker` with the sidestep: beside the planned place, turned the way they go.
    pub fn beside(&self, walker: WalkerId, moment: Moment, pace_m_s: f32) -> Moment {
        let Some(sidestep) = self.sidesteps.get(&walker.0) else {
            return moment;
        };
        let ahead = Vec2::from(moment.facing) * pace_m_s + sidestep.velocity_m_s;
        Moment {
            at: (Vec2::from(moment.at) + sidestep.by).into(),
            facing: ahead.try_normalize().map_or(moment.facing, Into::into),
            ..moment
        }
    }

    fn look_ahead(&mut self, around: Surroundings, player: Option<Player>, clock_s: f32) {
        let mut look = LookAhead {
            around,
            player,
            parties: self.parties_near(around, player, clock_s),
        };
        for index in 0..look.parties.len() {
            let aims_m = look.aims_of(index);
            look.parties[index].take(&aims_m, around.residents);
        }
        for companion in look.parties.iter().flat_map(|party| &party.companions) {
            if companion.now.is_over() {
                self.sidesteps.remove(&companion.walker);
            } else {
                self.sidesteps.insert(companion.walker, companion.now);
            }
        }
    }

    /// All that step aside or could meet the player within the look ahead, with every party that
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
        for walker in streets.walkers() {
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
        let Surroundings {
            table,
            streets,
            residents,
        } = around;
        let rules = &residents.gives_way;
        let looks = (rules.looks_ahead_s / LOOK_STEP_S).ceil() as u16;
        let planned: Vec<Moment> = (0..=looks)
            .map(|look| streets.foreseen(walker.id, clock_s + f32::from(look) * LOOK_STEP_S))
            .collect();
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
            walker: walker.id.0,
            reach_m: walker.reach_m,
            now,
            way: Way::of(now, &planned, residents),
            planned,
            planned_altitudes_m,
            heeds_the_player,
        }
    }

    fn aiming_at(&self, aim_m: f32) -> Sidestep {
        Sidestep { aim_m, ..self.now }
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
struct Way {
    places: Vec<Vec2>,
    /// No place on it is farther than this from the first.
    spread_m: f32,
    is_as_planned: bool,
}

impl Way {
    fn of(sidestep: Sidestep, planned: &[Moment], residents: &ResidentRules) -> Self {
        let mut sidestep = sidestep;
        let places: Vec<Vec2> = planned
            .iter()
            .map(|moment| {
                let at = Vec2::from(moment.at) + sidestep.by;
                sidestep = sidestep.later(moment, LOOK_STEP_S, residents);
                at
            })
            .collect();
        let from_the_first_m = places.iter().map(|at| at.distance(places[0]));
        Self {
            spread_m: from_the_first_m.fold(0.0, f32::max),
            is_as_planned: places
                .iter()
                .zip(planned)
                .all(|(&at, moment)| Point::from(at) == moment.at),
            places,
        }
    }

    /// Whether two who go these ways come nearer than `needed_m` at all, by their first places.
    fn may_meet(&self, other: &Self, needed_m: f32) -> bool {
        let apart_m = self.places[0].distance(other.places[0]);
        apart_m <= self.spread_m + other.spread_m + needed_m
    }

    /// How near two come to each other who each go straight from look to look.
    fn least_distance_m(&self, other: &Self) -> f32 {
        let legs = self.places.windows(2).zip(other.places.windows(2));
        legs.map(|(one, other)| {
            let [from, to] = [0, 1].map(|end| Point::from(one[end] - other[end]));
            off_path_m(&[from, to], [0.0; 2])
        })
        .fold(f32::INFINITY, f32::min)
    }
}

/// A party near the player.
struct Nearby {
    companions: Vec<Companion>,
}

impl Nearby {
    fn take(&mut self, aims_m: &[f32], residents: &ResidentRules) {
        for (companion, &aim_m) in self.companions.iter_mut().zip(aims_m) {
            if companion.now.aim_m.to_bits() != aim_m.to_bits() {
                companion.now.aim_m = aim_m;
                companion.way = Way::of(companion.now, &companion.planned, residents);
            }
        }
    }

    /// Its companions from its left to its right.
    fn left_to_right(&self) -> Vec<usize> {
        let right = to_the_right(self.companions[0].planned[0].facing);
        let right_m = |&seat: &usize| self.companions[seat].way.places[0].dot(right);
        let mut seats: Vec<usize> = (0..self.companions.len()).collect();
        seats.sort_by(|one, other| right_m(one).total_cmp(&right_m(other)));
        seats
    }
}

/// One look of all parties near the player.
struct LookAhead<'a> {
    around: Surroundings<'a>,
    player: Option<Player>,
    parties: Vec<Nearby>,
}

impl LookAhead<'_> {
    /// How far to their right each of the party numbered `index` shall go.
    fn aims_of(&self, index: usize) -> Vec<f32> {
        let party = &self.parties[index];
        let residents = self.around.residents;
        let home = vec![0.0; party.companions.len()];
        let current: Vec<f32> = party.companions.iter().map(|one| one.now.aim_m).collect();
        let steps_aside = party.companions.iter().any(|one| !one.now.is_over());
        let room_m = if steps_aside {
            residents.metres(ROOM_TO_GO_BACK_M)
        } else {
            0.0
        };
        if self.crowded_m(index, &home, room_m) <= 0.0 {
            return home;
        }
        let as_good_m = residents.metres(AS_GOOD_M);
        let crowded_m = self.crowded_m(index, &current, 0.0);
        if crowded_m <= as_good_m {
            return current;
        }
        let (best, best_m) = self.best_way_past(index);
        if best_m + as_good_m < crowded_m {
            best
        } else {
            current
        }
    }

    /// The aims with which the party gets by best, some to the left and the rest to the right, and
    /// how crowded it is then. Of ways as good as each other, the one with the shortest sidestep.
    fn best_way_past(&self, index: usize) -> (Vec<f32>, f32) {
        let party = &self.parties[index];
        let residents = self.around.residents;
        let rules = &residents.gives_way;
        let meets_the_player = (0..party.companions.len())
            .any(|seat| self.crowded_by_the_player_m(&party.companions[seat], 0.0) > 0.0);
        let most_m = if meets_the_player {
            rules.most_m
        } else {
            rules.neighbour_m
        };
        let aim_m = |step: u16| most_m * f32::from(step) / f32::from(AIMS_A_SIDE);
        let seats = party.left_to_right();
        let crowded_m = |side: f32| -> Vec<Vec<f32>> {
            seats
                .iter()
                .map(|&seat| {
                    (0..=AIMS_A_SIDE)
                        .map(|step| self.companion_crowded_m(index, seat, side * aim_m(step), 0.0))
                        .collect()
                })
                .collect()
        };
        let [to_the_left, to_the_right] = [-1.0, 1.0].map(crowded_m);
        let as_good_m = residents.metres(AS_GOOD_M);
        // The least sidestep of a group among those that are as good as its best.
        let least = |group: &[Vec<f32>]| -> (f32, u16) {
            let group_m = |step: u16| {
                let companions = group.iter().map(|steps_m| steps_m[usize::from(step)]);
                companions.fold(0.0, f32::max)
            };
            let best_m = (0..=AIMS_A_SIDE).map(group_m).fold(f32::INFINITY, f32::min);
            (0..=AIMS_A_SIDE)
                .map(|step| (group_m(step), step))
                .find(|&(crowded_m, _)| crowded_m <= best_m.max(as_good_m))
                .expect("the best is among them")
        };
        let ways = (0..=seats.len()).map(|cut| {
            let left = least(&to_the_left[..cut]);
            let right = least(&to_the_right[cut..]);
            (cut, left, right)
        });
        let worth = |left: (f32, u16), right: (f32, u16)| {
            let crowded_m = left.0.max(right.0).max(as_good_m);
            crowded_m + aim_m(left.1.max(right.1)) * SIDESTEP_WEIGHT
        };
        let (cut, left, right) = ways
            .min_by(|one, other| worth(one.1, one.2).total_cmp(&worth(other.1, other.2)))
            .expect("a party goes by whole at least");
        let mut aims_m = vec![0.0; seats.len()];
        for (place, &seat) in seats.iter().enumerate() {
            aims_m[seat] = if place < cut {
                -aim_m(left.1)
            } else {
                aim_m(right.1)
            };
        }
        (aims_m, left.0.max(right.0))
    }

    /// By how much too near the party comes to somebody, or 0. `room_m` is asked for on top.
    fn crowded_m(&self, index: usize, aims_m: &[f32], room_m: f32) -> f32 {
        let seats = aims_m.iter().enumerate();
        seats
            .map(|(seat, &aim_m)| self.companion_crowded_m(index, seat, aim_m, room_m))
            .fold(0.0, f32::max)
    }

    fn companion_crowded_m(&self, index: usize, seat: usize, aim_m: f32, room_m: f32) -> f32 {
        let companion = &self.parties[index].companions[seat];
        let way = Way::of(
            companion.aiming_at(aim_m),
            &companion.planned,
            self.around.residents,
        );
        if !self.stays_level(companion, &way) {
            return NO_GROUND_M;
        }
        let strangers = self.parties.iter().enumerate();
        let strangers = strangers.filter(|&(other, _)| other != index);
        let by_strangers_m = strangers
            .flat_map(|(_, party)| &party.companions)
            .map(|other| self.crowded_by_m(companion, &way, other))
            .fold(0.0, f32::max);
        self.crowded_by_the_player_on_m(companion, &way, room_m)
            .max(by_strangers_m)
    }

    /// By how much `other` comes too near to somebody who goes `way`.
    fn crowded_by_m(&self, companion: &Companion, way: &Way, other: &Companion) -> f32 {
        // Two who go as planned were compared when their trips were made.
        if way.is_as_planned && other.now.is_over() {
            return 0.0;
        }
        let residents = self.around.residents;
        let strangers_m = residents.body_room.strangers_m;
        let needed_m = companion.reach_m + other.reach_m + strangers_m;
        if !way.may_meet(&other.way, needed_m) {
            return 0.0;
        }
        let crowded_m = (needed_m - way.least_distance_m(&other.way)).max(0.0);
        let into_them_m = crowded_m - strangers_m + residents.metres(ROOM_TO_A_STRANGER_M);
        if into_them_m > 0.0 {
            return INTO_A_STRANGER_M + into_them_m;
        }
        if walks(&other.planned[0]) {
            crowded_m * WALKING_STRANGER_SHARE
        } else {
            crowded_m
        }
    }

    fn crowded_by_the_player_m(&self, companion: &Companion, aim_m: f32) -> f32 {
        let sidestep = companion.aiming_at(aim_m);
        let way = Way::of(sidestep, &companion.planned, self.around.residents);
        self.crowded_by_the_player_on_m(companion, &way, 0.0)
    }

    fn crowded_by_the_player_on_m(&self, companion: &Companion, way: &Way, room_m: f32) -> f32 {
        let Some(player) = self.player.filter(|_| companion.heeds_the_player) else {
            return 0.0;
        };
        let residents = self.around.residents;
        let kept_m = residents.metres(ROOM_TO_THE_PLAYER_M) + room_m;
        let needed_m = companion.reach_m + residents.gives_way.player_m + kept_m;
        let looks = way.places.windows(2).zip(&companion.planned).enumerate();
        looks
            .map(|(look, (leg, moment))| {
                let from = player.at_look(look);
                let sidestep = leg[0] - Vec2::from(moment.at);
                if is_left_behind(player, from, moment, sidestep, residents) {
                    return 0.0;
                }
                let to = player.at_look(look + 1);
                needed_m - off_path_m(&[(leg[0] - from).into(), (leg[1] - to).into()], [0.0; 2])
            })
            .fold(0.0, f32::max)
    }

    /// Whether there is ground, as high as on the planned way, all along `way`.
    fn stays_level(&self, companion: &Companion, way: &Way) -> bool {
        let Surroundings {
            table, residents, ..
        } = self.around;
        let planned = companion.planned.iter().zip(&companion.planned_altitudes_m);
        way.places
            .iter()
            .zip(planned)
            .all(|(&at, (moment, planned_m))| {
                let at: Point = at.into();
                at == moment.at
                    || matches!(
                        (planned_m, walker_altitude_m(table, at, || 0.0)),
                        (Some(planned_m), Some(beside_m))
                            if (planned_m - beside_m).abs() <= residents.gives_way.level_m
                    )
            })
    }
}
