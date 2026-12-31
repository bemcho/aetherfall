//! The ways out of the places at narrow ways and into them, looked at one by one. In ten minutes of
//! street life somebody who finds none only stands a little longer.

use super::*;
use crate::home::crowd::{Berth, off_path_m};

/// How exactly two f32 places on the map can be compared.
const ROUNDING_M: f32 = 1e-3;
const LOOKED_AT_EVERY_S: f32 = 0.05;

/// The trips one party can take out of one place at a narrow way, or into it, in one of its two
/// orders. Those on which its companions come too close to each other are never taken.
pub(in crate::home) struct Trips {
    pub party: usize,
    pub people: usize,
    pub has_a_child: bool,
    pub place: Point,
    pub leads_out: bool,
    pub is_turned_round: bool,
    pub free: usize,
    pub refused: usize,
    /// Who could touch somebody at another place before the lane.
    pub touches: Vec<String>,
    /// The slowest and the fastest that anybody walks on a leg of theirs, next to their pace.
    pub paces: [f32; 2],
}

/// The trips of every party of `area` between each of its places at narrow ways that it fits in and
/// everywhere else it can go from there.
pub(in crate::home) fn trips_at_narrow_ways(life: &StreetLife, area: &str) -> Vec<Trips> {
    let mut areas = life.areas.iter();
    let area = areas
        .find(|one| one.town.name == area)
        .expect("a carried area");
    let parties = 0..area.parties.len();
    parties
        .flat_map(|party| trips_of_a_party(area, party))
        .collect()
}

fn trips_of_a_party(area: &AreaLife, party: usize) -> Vec<Trips> {
    let band = &area.parties[party].band;
    let planner = Planner {
        town: &area.town,
        band,
    };
    let mut members = area.residents.iter().zip(&area.seats);
    let has_a_child = members.any(|(walker, seat)| seat.0 == party && walker.role == Role::Child);
    let mut trips = Vec::new();
    for place in places_at_narrow_ways(&area.town.streets, band) {
        for (leads_out, is_turned_round) in
            [(true, false), (true, true), (false, false), (false, true)]
        {
            let mut seen = Trips {
                party,
                people: band.people,
                has_a_child,
                place: planner.standing_point(place),
                leads_out,
                is_turned_round,
                free: 0,
                refused: 0,
                touches: Vec::new(),
                paces: [f32::INFINITY, 0.0],
            };
            planner.look_at_all(place, &mut seen);
            trips.push(seen);
        }
    }
    trips
}

fn is_on_the_strip_of_a_lane(streets: &Streets, at: Point) -> bool {
    let mut lanes = streets.lanes.iter();
    lanes.any(|lane| off_path_m(&lane.path, at) < lane.half_width_m)
}

fn places_at_narrow_ways(streets: &Streets, band: &Band) -> Vec<usize> {
    let is_at_a_narrow_way = |stop: Stop| {
        let lane = &streets.lanes[stop.berth.expect("a berth").lane];
        lane.half_width_m < streets.half_width_m
    };
    let stops = streets.stops.iter().enumerate();
    stops
        .filter(|&(_, &stop)| is_at_a_narrow_way(stop) && band.fits(stop))
        .map(|(place, _)| place)
        .collect()
}

impl StreetLife {
    /// Whether the trip of `walker`'s party leads over a narrow way.
    pub(in crate::home) fn takes_a_narrow_way(&self, walker: WalkerId) -> bool {
        self.place_of(walker).1.trip.single_file.is_some()
    }

    /// How often in a row `walker`'s party has now found no free trip.
    pub(in crate::home) fn waits_in_a_row(&self, walker: WalkerId) -> u64 {
        self.place_of(walker).1.waited
    }
}

impl Planner<'_> {
    /// Plans the trips of `seen` between `place` and every other stop.
    fn look_at_all(&self, place: usize, seen: &mut Trips) {
        for other in (0..self.town.streets.stops.len()).filter(|&other| other != place) {
            let ends = if seen.leads_out {
                [place, other]
            } else {
                [other, place]
            };
            self.look_at(ends, seen);
        }
    }

    /// Plans the trip between the stops `from` and `to`, if they are far enough apart for one.
    fn look_at(&self, [from, to]: [usize; 2], seen: &mut Trips) {
        if !self.band.fits(self.town.streets.stops[from]) {
            return;
        }
        let all_others = (0..self.town.streets.stops.len()).filter(|&stop| stop != to);
        let taken: BTreeSet<usize> = all_others.collect();
        let number = u64::from(seen.is_turned_round);
        let Some(trip) = self.plan(number, 0, from, 0.0, &taken, None) else {
            return;
        };
        let outing = Outing {
            band: self.band,
            trip: &trip,
        };
        if companions_meet(self.town, outing, 0.0) {
            seen.refused += 1;
            return;
        }
        seen.free += 1;
        for one in &trip.itineraries {
            let [slowest, fastest] = one.track.paces();
            seen.paces = [seen.paces[0].min(slowest), seen.paces[1].max(fastest)];
        }
        seen.touches.extend(self.touches(&trip, seen.leads_out));
    }

    /// Who comes so near to a place other than the trip's own two that they could touch somebody who
    /// stands there. They are looked at off the lanes, on the way out of the first place or into the
    /// last one. On the strip of a lane the parties themselves are compared before one sets off.
    fn touches(&self, trip: &Trip, leads_out: bool) -> Option<String> {
        let stops = &self.town.streets.stops;
        let berths = ResidentRules::shipped().berth;
        let others: Vec<Berth> = (0..stops.len())
            .filter(|stop| ![trip.origin, trip.destination].contains(stop))
            .filter_map(|stop| stops[stop].berth)
            .collect();
        let courses = &trip.single_file.as_ref()?.courses;
        let mut at_s = 0.0;
        while at_s < trip.closed_s {
            for (seat, companion) in self.band.companions.iter().enumerate() {
                let along_m = trip.itineraries[seat].along_at(at_s);
                let passages = &courses[seat].passages;
                let is_off_the_lane = if leads_out {
                    along_m < passages[0].along_m
                } else {
                    along_m > passages[passages.len() - 1].along_m
                };
                let at = self.band.pose(self.town, trip, seat, at_s).at;
                if !is_off_the_lane || is_on_the_strip_of_a_lane(&self.town.streets, at) {
                    continue;
                }
                let is_near = |other: &&Berth| {
                    let both_reach_m = companion.reach_m + berths.reach_of_m(other.size);
                    distance(at, other.at) < both_reach_m - ROUNDING_M
                };
                if let Some(other) = others.iter().find(is_near) {
                    return Some(format!(
                        "companion {seat} at {at:?} reaches those at {:?}",
                        other.at
                    ));
                }
            }
            at_s += LOOKED_AT_EVERY_S;
        }
        None
    }
}
