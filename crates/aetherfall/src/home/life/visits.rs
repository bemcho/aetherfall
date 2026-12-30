//! A resident can leave a reserved street berth, walk a surveyed house path, then return to
//! the exact same berth before the street planner sends them on their next trip.

use std::collections::BTreeSet;

use bevy::math::{Vec2, Vec3, Vec3Swizzles};
use serde::Deserialize;

use super::{
    Activity, AreaLife, Gait, LifeState, Moment, Party, Planner, Role, Side, Stood, StreetLife,
    TRIPS_LOOKED_AT, Talk, Walker, WalkerId,
};
use crate::home::{
    crowd::{StopKind, walker_altitude_m},
    layout::TableLayout,
};

const ROUTES: &str = include_str!("../../../../../data/home/house_visits.ron");
/// Rounding allowance when matching an authored start to the street planner's actual berth.
const BERTH_EPSILON: f32 = 0.015;
/// Seconds spent in the room, on the same virtual clock as street walkers.
const ROOM_STAY_S: f32 = 8.0;
/// A short standing pause after the resident returns to the berth.
const RETURN_STAY_S: f32 = 0.5;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SurveyedRoute {
    door: u16,
    area: String,
    /// Feet in city space (east, world altitude, south), from berth to room.
    points: Vec<[f32; 3]>,
    /// Safe stops on each side of the door's entire sweep.
    outside_wait: usize,
    inside_wait: usize,
    /// Maximum resident reach and height proved along the full path, in city units.
    body: [f32; 2],
}

impl SurveyedRoute {
    fn is_valid(&self) -> bool {
        !self.area.is_empty()
            && self.door > 0
            && self.outside_wait > 0
            && self.outside_wait < self.inside_wait
            && self.inside_wait < self.points.len().saturating_sub(1)
            && self
                .body
                .iter()
                .all(|value| value.is_finite() && *value > 0.0)
            && self.points.iter().flatten().all(|value| value.is_finite())
            && self.points.windows(2).all(|pair| {
                let a = Vec3::from_array(pair[0]);
                let b = Vec3::from_array(pair[1]);
                a.xz().distance_squared(b.xz()) > f32::EPSILON
            })
    }
}

struct HouseRoute {
    door: u16,
    area: usize,
    stop: usize,
    first_party: usize,
    points: Vec<Vec3>,
    outside_wait: usize,
    inside_wait: usize,
    body: [f32; 2],
    last_visit: Option<(WalkerId, u64)>,
    completed: bool,
    visitor: Option<Visitor>,
}

impl HouseRoute {
    fn admits(&self, party: &Party, walker: &Walker, shown: &[bool], index: usize) -> bool {
        shown
            .get(self.first_party + index)
            .copied()
            .unwrap_or(false)
            && party.band.companions.len() == 1
            && walker.role == Role::Adult
            && walker.reach_m <= self.body[0]
            && walker.height_m <= self.body[1]
    }

    /// Use the ordinary street planner for a first visit. Only the destination is chosen here.
    fn plan_first_visit(&self, area: &mut AreaLife, index: usize, shown: &[bool]) -> bool {
        let party = &area.parties[index];
        let walker = &area.residents[party.first_person];
        if !self.admits(party, walker, shown, index) {
            return false;
        }
        let departs_s = party.trip.over_s();
        let origin = party.trip.destination;
        if origin == self.stop || area.taken_stops(index, departs_s).contains(&self.stop) {
            return false;
        }
        let taken = (0..area.town.streets.stops.len())
            .filter(|&stop| stop != self.stop)
            .collect();
        let stood = Stood {
            facings: vec![party.trip.standing_facing(0)],
            on_the_bench: party.trip.bench_place(0).copied().map(|place| vec![place]),
            sits: party.trip.activity == Activity::Sit,
        };
        let planner = Planner {
            town: &area.town,
            band: &party.band,
        };
        let first = party.waited * TRIPS_LOOKED_AT;
        let trip = (first..first + TRIPS_LOOKED_AT)
            .map_while(|look| {
                planner.plan(
                    party.trip.number + 1,
                    look,
                    origin,
                    departs_s,
                    &taken,
                    Some(&stood),
                )
            })
            .find(|trip| area.route_is_free(index, trip, departs_s));
        let Some(mut trip) = trip else {
            return false;
        };
        // Someone who comes here to visit stops at the berth before walking to the house.
        trip.activity = Activity::Stand;
        let party = &mut area.parties[index];
        party.trip = trip;
        party.waited = 0;
        true
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::home) enum DoorPassage {
    Missing,
    Waiting,
    Clear,
}

#[derive(Clone, Copy)]
pub(in crate::home) struct PersonInTheWay {
    pub feet: Vec3,
    pub radius: f32,
    pub height: f32,
}

impl PersonInTheWay {
    fn blocks(self, from: Vec3, to: Vec3, radius: f32, height: f32) -> bool {
        if self.feet.y >= from.y.max(to.y) + height || self.feet.y + self.height <= from.y.min(to.y)
        {
            return false;
        }
        let from = from.xz() - self.feet.xz();
        let step = to.xz() - self.feet.xz() - from;
        if step == Vec2::ZERO {
            return false;
        }
        let share = (-from.dot(step) / step.length_squared()).clamp(0.0, 1.0);
        let nearest = (from + share * step).length_squared();
        nearest < (radius + self.radius).powi(2).min(from.length_squared())
    }
}

#[derive(Default)]
pub(super) struct HouseVisits {
    routes: Vec<HouseRoute>,
    clock_s: f32,
    occupied: Vec<bool>,
    first_visits: Vec<Option<usize>>,
}

impl HouseVisits {
    pub(super) fn on(table: &TableLayout, areas: &[AreaLife]) -> Self {
        if table.street_grid.is_none() {
            return Self::default();
        }
        let routes: Vec<SurveyedRoute> = ron::from_str(ROUTES).expect("valid house_visits.ron");
        let mut used = BTreeSet::new();
        let mut used_stops = BTreeSet::new();
        let routes = routes
            .into_iter()
            .filter(|route| route.is_valid() && used.insert(route.door))
            .filter_map(|route| {
                let (area, life) = areas
                    .iter()
                    .enumerate()
                    .find(|(_, life)| life.town.name == route.area)?;
                let first = Vec3::from_array(route.points[0]);
                let streets = &life.town.streets;
                let (stop, berth) =
                    streets.stops.iter().enumerate().find_map(|(stop, place)| {
                        let berth = place.berth?;
                        let matches =
                            Vec2::from_array(berth.at).distance(first.xz()) <= BERTH_EPSILON;
                        (matches && place.kind == StopKind::StreetEnd).then_some((stop, berth))
                    })?;
                let y = streets
                    .step_height_m(berth.at)
                    .map(|height| table.root_height_m() + height)
                    .or_else(|| walker_altitude_m(table, berth.at, || 0.0))?;
                let start = Vec3::new(berth.at[0], y, berth.at[1]);
                if start.distance(first) > BERTH_EPSILON || !used_stops.insert((area, stop)) {
                    return None;
                }
                let mut points: Vec<_> = route.points.into_iter().map(Vec3::from_array).collect();
                points[0] = start;
                Some(HouseRoute {
                    door: route.door,
                    area,
                    stop,
                    first_party: areas[..area].iter().map(|one| one.parties.len()).sum(),
                    points,
                    outside_wait: route.outside_wait,
                    inside_wait: route.inside_wait,
                    body: route.body,
                    last_visit: None,
                    completed: false,
                    visitor: None,
                })
            })
            .collect();
        Self {
            routes,
            clock_s: 0.0,
            occupied: vec![false; areas.len()],
            first_visits: vec![None; areas.len()],
        }
    }

    fn pose(&self, walker: WalkerId) -> Option<(Moment, f32)> {
        self.routes.iter().find_map(|route| {
            let visit = route
                .visitor
                .as_ref()
                .filter(|visit| visit.walker == walker)?;
            Some(visit.pose(self.clock_s))
        })
    }

    fn advance(
        &mut self,
        areas: &mut [AreaLife],
        clock_s: f32,
        shown: &[bool],
        player: Option<PersonInTheWay>,
        can_leave: impl Fn(WalkerId, Moment) -> bool,
        mut door: impl FnMut(u16, bool) -> DoorPassage,
    ) {
        if self.routes.is_empty() {
            return;
        }
        let elapsed_s = (clock_s - self.clock_s).max(0.0);
        self.clock_s = clock_s;
        self.occupied.fill(false);
        for route in self.routes.iter().filter(|route| route.visitor.is_some()) {
            self.occupied[route.area] = true;
        }
        self.first_visits.fill(None);
        for (index, route) in self.routes.iter().enumerate() {
            let first = &mut self.first_visits[route.area];
            if first.is_some()
                || route.completed
                || !self
                    .routes
                    .iter()
                    .any(|other| other.area == route.area && other.completed)
                || door(route.door, false) == DoorPassage::Missing
            {
                continue;
            }
            let area = &areas[route.area];
            if area.parties.iter().enumerate().any(|(index, party)| {
                route.admits(party, &area.residents[party.first_person], shown, index)
            }) {
                *first = Some(index);
            }
        }
        for (route_index, route) in self.routes.iter_mut().enumerate() {
            let area = &mut areas[route.area];
            if let Some(mut visit) = route.visitor.take() {
                let was_held = visit.holds_door(route);
                let passage = door(route.door, was_held);
                let finished = visit.advance(route, elapsed_s, passage, player);
                if !was_held && visit.holds_door(route) {
                    door(route.door, true);
                }
                // Keep both the berth reservation and the existing street itinerary. Even a
                // closed or temporarily unavailable door can never make the walker skip home.
                let trip = &mut area.parties[visit.party].trip;
                trip.ends_s = trip.ends_s.max(clock_s - trip.departs_s + RETURN_STAY_S);
                if finished {
                    route.completed |= visit.room_left_s == 0.0;
                } else {
                    route.visitor = Some(visit);
                }
                continue;
            }
            if elapsed_s == 0.0
                || self.occupied[route.area]
                || self.first_visits[route.area].is_some_and(|first| first != route_index)
                || door(route.door, false) == DoorPassage::Missing
            {
                continue;
            }
            // Party indices in the culling list are ordered the same way as the street areas.
            let candidate = area.parties.iter().enumerate().find_map(|(index, party)| {
                let trip = &party.trip;
                let walker = &area.residents[party.first_person];
                if trip.destination != route.stop
                    || trip.activity != Activity::Stand
                    || trip.number == 0
                    || clock_s < trip.departs_s + trip.closed_s
                    || clock_s >= trip.over_s()
                    || !route.admits(party, walker, shown, index)
                    || route.last_visit == Some((walker.id, trip.number))
                {
                    return None;
                }
                let moment = party.moment(&area.town, 0, clock_s);
                let first = route.points[0];
                let start = Vec2::from_array(moment.at);
                (moment.state.activity == Activity::Stand
                    && start.distance(first.xz()) <= BERTH_EPSILON
                    && can_leave(walker.id, moment))
                .then_some((index, walker, trip.number, moment))
            });
            if let Some((party, walker, number, moment)) = candidate {
                self.occupied[route.area] = true;
                route.last_visit = Some((walker.id, number));
                let feet = Vec3::new(moment.at[0], route.points[0].y, moment.at[1]);
                route.visitor = Some(Visitor {
                    party,
                    walker: walker.id,
                    feet,
                    home: feet,
                    facing: moment.facing,
                    original_facing: moment.facing,
                    pace: walker.pace_m_s,
                    radius: walker.reach_m,
                    height: walker.height_m,
                    next: 1,
                    room_left_s: ROOM_STAY_S,
                    phase: Phase::Entering,
                    speed: 0.0,
                    started_s: clock_s,
                });
            }
        }
        // Give each available house its first turn before this area takes repeat visits. Plan
        // at the usual departure time, in the same order as AreaLife::advance.
        for (area_index, area) in areas.iter_mut().enumerate() {
            let Some(first) = self.first_visits[area_index] else {
                continue;
            };
            if self.occupied[area_index] {
                continue;
            }
            while let Some(party) = area.first_to_finish_by(clock_s) {
                if !self.routes[first].plan_first_visit(area, party, shown) {
                    area.go_on(party);
                }
            }
        }
    }
}

impl StreetLife {
    pub(in crate::home) fn visit_pose(&self, walker: WalkerId) -> Option<(Moment, f32)> {
        self.visits.pose(walker)
    }

    pub(in crate::home) fn advance_with_house_visits(
        &mut self,
        clock_s: f32,
        shown: &[bool],
        player: Option<PersonInTheWay>,
        can_leave: impl Fn(WalkerId, Moment) -> bool,
        door: impl FnMut(u16, bool) -> DoorPassage,
    ) {
        self.visits
            .advance(&mut self.areas, clock_s, shown, player, can_leave, door);
        self.advance(clock_s);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Entering,
    Inside,
    Leaving,
}

struct Visitor {
    party: usize,
    walker: WalkerId,
    feet: Vec3,
    home: Vec3,
    facing: [f32; 2],
    original_facing: [f32; 2],
    pace: f32,
    radius: f32,
    height: f32,
    /// Next point on the route in the current direction.
    next: usize,
    room_left_s: f32,
    phase: Phase,
    speed: f32,
    started_s: f32,
}

impl Visitor {
    fn holds_door(&self, route: &HouseRoute) -> bool {
        match self.phase {
            Phase::Entering => self.next > route.outside_wait,
            Phase::Inside => true,
            Phase::Leaving => self.next >= route.outside_wait,
        }
    }

    fn crosses_door(&self, route: &HouseRoute) -> bool {
        let leg = match self.phase {
            Phase::Entering => self.next - 1,
            Phase::Inside => return false,
            Phase::Leaving => self.next,
        };
        (route.outside_wait..route.inside_wait).contains(&leg)
    }

    /// Advance over each leg separately, including when a long frame reaches a waiting point.
    fn advance(
        &mut self,
        route: &HouseRoute,
        mut elapsed_s: f32,
        passage: DoorPassage,
        player: Option<PersonInTheWay>,
    ) -> bool {
        if elapsed_s == 0.0 {
            return false;
        }
        self.speed = 0.0;
        // If a door unloads before the visitor steps into its sweep, return by the same path.
        if passage == DoorPassage::Missing
            && self.phase == Phase::Entering
            && (self.next <= route.outside_wait
                || (self.next == route.outside_wait + 1
                    && self.feet == route.points[route.outside_wait]))
        {
            self.phase = Phase::Leaving;
            self.next = self.next.min(route.outside_wait) - 1;
        }
        if self.phase == Phase::Inside {
            let staying_s = self.room_left_s.min(elapsed_s);
            self.room_left_s -= staying_s;
            elapsed_s -= staying_s;
            if self.room_left_s > 0.0 {
                return false;
            }
            self.phase = Phase::Leaving;
            self.next = route.points.len() - 2;
        }
        while elapsed_s > 0.0 {
            let target = if self.next == 0 {
                self.home
            } else {
                route.points[self.next]
            };
            let can_pass = !self.crosses_door(route) || passage == DoorPassage::Clear;
            let way = target - self.feet;
            let distance = way.xz().length();
            let duration_s = distance / self.pace;
            let arrives = duration_s <= elapsed_s;
            let feet = if arrives {
                target
            } else {
                self.feet.lerp(target, elapsed_s / duration_s)
            };
            if !can_pass
                || player
                    .is_some_and(|player| player.blocks(self.feet, feet, self.radius, self.height))
            {
                self.speed = 0.0;
                break;
            }
            if let Some(ahead) = way.xz().try_normalize() {
                self.facing = ahead.to_array();
            }
            self.feet = feet;
            self.speed = self.pace;
            if !arrives {
                break;
            }
            elapsed_s -= duration_s;
            match self.phase {
                Phase::Entering if self.next + 1 == route.points.len() => {
                    self.phase = Phase::Inside;
                    self.speed = 0.0;
                    break;
                }
                Phase::Entering => self.next += 1,
                Phase::Leaving if self.next == 0 => {
                    self.facing = self.original_facing;
                    return true;
                }
                Phase::Leaving => self.next -= 1,
                Phase::Inside => unreachable!(),
            }
        }
        false
    }

    fn pose(&self, clock_s: f32) -> (Moment, f32) {
        let moving = self.speed > 0.0;
        let activity = match self.phase {
            Phase::Entering if moving => Activity::Enter,
            Phase::Inside => Activity::Inside,
            Phase::Leaving if moving => Activity::Exit,
            _ => Activity::Wait,
        };
        let gait = if moving {
            Gait::Follows
        } else {
            Gait::Stands {
                for_s: 1.0,
                left_s: 1.0,
            }
        };
        (
            Moment {
                at: self.feet.xz().to_array(),
                facing: self.facing,
                state: LifeState {
                    activity,
                    phase: 0.0,
                    speed_mps: self.speed,
                    talk: Talk::Silent,
                    side: Side::Right,
                    is_beside: false,
                    started_s: self.started_s,
                    ends_s: clock_s,
                    gait,
                },
            },
            self.feet.y,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route() -> HouseRoute {
        HouseRoute {
            door: 1,
            area: 0,
            stop: 0,
            first_party: 0,
            points: [
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [2.0, 0.1, 0.0],
                [3.0, 0.2, 0.0],
                [3.0, 0.2, 1.0],
            ]
            .map(Vec3::from_array)
            .to_vec(),
            outside_wait: 1,
            inside_wait: 3,
            body: [0.25, 1.0],
            last_visit: None,
            completed: false,
            visitor: None,
        }
    }

    fn visitor() -> Visitor {
        Visitor {
            party: 0,
            walker: WalkerId(12),
            feet: Vec3::ZERO,
            home: Vec3::ZERO,
            facing: [1.0, 0.0],
            original_facing: [1.0, 0.0],
            pace: 1.0,
            radius: 0.25,
            height: 1.0,
            next: 1,
            room_left_s: ROOM_STAY_S,
            phase: Phase::Entering,
            speed: 0.0,
            started_s: 0.0,
        }
    }

    #[test]
    fn waits_on_both_sides_of_the_leaf_then_returns_to_the_same_position() {
        let route = route();
        let mut visitor = visitor();
        assert!(!visitor.advance(&route, 3.0, DoorPassage::Waiting, None));
        assert_eq!(visitor.feet, route.points[1]);
        assert!(visitor.holds_door(&route));
        assert_eq!(visitor.pose(3.0).0.state.activity, Activity::Wait);
        assert!(!visitor.advance(&route, 0.5, DoorPassage::Clear, None));
        assert_eq!(visitor.feet, Vec3::new(1.5, 0.05, 0.0));
        assert!(!visitor.advance(&route, 3.0, DoorPassage::Clear, None));
        assert_eq!(visitor.feet, route.points[4]);
        assert_eq!(visitor.pose(6.5).0.state.activity, Activity::Inside);
        assert!(!visitor.advance(&route, 0.0, DoorPassage::Clear, None));
        assert_eq!(visitor.room_left_s, ROOM_STAY_S);
        assert!(!visitor.advance(&route, ROOM_STAY_S + 5.0, DoorPassage::Waiting, None));
        assert_eq!(visitor.feet, route.points[3]);
        assert!(visitor.holds_door(&route));
        assert!(visitor.advance(&route, 3.0, DoorPassage::Clear, None));
        assert_eq!(visitor.feet, visitor.home);
        assert_eq!(visitor.facing, visitor.original_facing);
    }

    #[test]
    fn never_walks_into_a_lost_door_and_can_leave_the_outside_wait() {
        let route = route();
        let mut visitor = visitor();
        assert!(!visitor.advance(&route, 1.5, DoorPassage::Clear, None));
        let between = visitor.feet;
        assert!(!visitor.advance(&route, 3.0, DoorPassage::Missing, None));
        assert_eq!(visitor.feet, between);
        assert!(visitor.holds_door(&route));
        let mut visitor = self::visitor();
        assert!(!visitor.advance(&route, 1.5, DoorPassage::Waiting, None));
        assert!(visitor.advance(&route, 1.5, DoorPassage::Missing, None));
        assert_eq!(visitor.feet, visitor.home);

        let mut visitor = self::visitor();
        assert!(!visitor.advance(&route, 0.75, DoorPassage::Waiting, None));
        assert!(!visitor.advance(&route, 0.25, DoorPassage::Missing, None));
        // The intermediate lerp uses one third, which rounds differently with fused operations.
        let half = 0.5_f32;
        assert!((half.next_down()..=half.next_up()).contains(&visitor.feet.x));
        assert_eq!((visitor.feet.y, visitor.feet.z), (0., 0.));
        assert!(visitor.advance(&route, 0.5, DoorPassage::Missing, None));
        assert_eq!(visitor.feet, visitor.home);
    }

    #[test]
    fn yields_to_someone_on_the_path_without_stepping_sideways() {
        let route = route();
        let mut visitor = visitor();
        let player = PersonInTheWay {
            feet: Vec3::new(1.0, 0.0, 0.0),
            radius: 0.25,
            height: 1.0,
        };
        assert!(!visitor.advance(&route, 1.0, DoorPassage::Clear, Some(player)));
        assert_eq!(visitor.feet, Vec3::ZERO);
        assert!(!visitor.advance(&route, 1.0, DoorPassage::Clear, None));
        assert_eq!(visitor.feet, route.points[1]);
    }

    #[test]
    fn shipped_berths_let_existing_residents_complete_visits() {
        let Some(table) = super::super::city_table() else {
            return;
        };
        let residents = super::super::ResidentRules::shipped();
        let ways = crate::home::crowd::walking_ways(&table, &residents.berth).unwrap();
        let mut streets = StreetLife::on(&table, ways, &residents).unwrap();
        let routes: Vec<SurveyedRoute> = ron::from_str(ROUTES).unwrap();
        assert_eq!(
            streets.visits.routes.len(),
            routes.len(),
            "every route binds a berth"
        );
        let shown: Vec<_> = streets.parties_among(residents.people).collect();
        for route in &streets.visits.routes {
            let area = &streets.areas[route.area];
            assert!(
                area.parties
                    .iter()
                    .enumerate()
                    .any(|(index, party)| route.admits(
                        party,
                        &area.residents[party.first_person],
                        &shown,
                        index,
                    )),
                "door {} must admit an existing solo resident",
                route.door,
            );
        }
        let mut rooms = BTreeSet::new();
        let mut returned = BTreeSet::new();
        for frame in 1..=6_000 {
            let clock = frame as f32 * 0.1;
            streets.advance_with_house_visits(
                clock,
                &shown,
                None,
                |_, _| true,
                |_, _| DoorPassage::Clear,
            );
            for route in &streets.visits.routes {
                if let Some(visit) = &route.visitor {
                    if visit.phase == Phase::Inside {
                        rooms.insert(route.door);
                    }
                } else if rooms.contains(&route.door) {
                    returned.insert(route.door);
                }
            }
            if returned.len() == routes.len() {
                return;
            }
        }
        panic!(
            "visits did not all return within ten minutes: rooms {rooms:?}, returned {returned:?}"
        );
    }

    #[test]
    fn shipped_paths_are_nonempty_and_each_door_has_only_one() {
        let routes: Vec<SurveyedRoute> = ron::from_str(ROUTES).unwrap();
        assert!(!routes.is_empty());
        let mut doors = BTreeSet::new();
        for route in routes {
            assert!(route.is_valid(), "invalid path for door {}", route.door);
            assert!(doors.insert(route.door), "duplicate door {}", route.door);
        }
    }
}
