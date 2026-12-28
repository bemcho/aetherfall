//! Nobody walks through anybody. Before a party sets off on a trip, the trip is compared with every
//! other party's over the time they share, and trips are planned one after the other, so the later
//! of two compares them. A party that waits after that stands in its place, which is off every way.
//! Its companions are compared with one another on the way too: where a short leg between two turns
//! would close their rows up, it takes another trip.

use super::{Band, MAX_GROUP, Town, Trip};
use crate::home::crowd::{Point, distance, off_path_m};

/// How many trips a party looks at before it waits, where it may.
pub(super) const TRIPS_LOOKED_AT: u64 = 4;
/// How often in a row a party waits for a trip on which it meets nobody before the log says so. It
/// waits on for as long as it takes.
pub(super) const WAITS_BEFORE_WARNING: u64 = 10;
pub(super) const WAIT_S: f32 = 2.0;
/// How many first trips a party looks at. When none is free it starts standing in a place.
pub(super) const FIRST_TRIPS_LOOKED_AT: u64 = 64;

/// The shortest look ahead. When two are so near that they could meet sooner, the way of each pair
/// between the two looks is checked as a straight one.
const MIN_STEP_S: f32 = 0.05;
/// Two walkers close in at no more than this many paces: each may go twice the pace on the outside
/// of a turn.
const CLOSING_PACES: f32 = 4.0;
/// What two f32 places may lose of a distance.
const ROUNDING_M: f32 = 1e-3;

/// A party on one of its trips.
#[derive(Clone, Copy)]
pub(super) struct Outing<'a> {
    pub band: &'a Band,
    pub trip: &'a Trip,
}

// A party has at most MAX_GROUP people. Each household brings at most one dog
// and only to a party that includes one of its people.
type Places = [Point; 2 * MAX_GROUP];

impl Outing<'_> {
    /// Only the entries for this band's companions are read.
    fn places_at(&self, town: &Town, clock_s: f32) -> Places {
        let at_s = clock_s - self.trip.departs_s;
        let mut places = [[0.0; 2]; 2 * MAX_GROUP];
        for (seat, place) in places[..self.band.companions.len()].iter_mut().enumerate() {
            *place = self.band.pose(town, self.trip, seat, at_s).at;
        }
        places
    }
}

/// Whether two parties ever come too close while both trips run.
pub(super) fn parties_meet(town: &Town, [one, other]: [Outing; 2], from_s: f32) -> bool {
    let starts_s = from_s
        .max(one.trip.departs_s)
        .max(other.trip.departs_s)
        .max(0.0);
    let ends_s = one.trip.over_s().min(other.trip.over_s());
    if starts_s >= ends_s {
        return false;
    }
    let closing_m_s = town.fastest_m_s * CLOSING_PACES;
    let strangers_m = town.spacing.strangers_m;
    let mut here = one.places_at(town, starts_s);
    let mut there = other.places_at(town, starts_s);

    let mut clock_s = starts_s;
    while clock_s < ends_s {
        // Nobody can come too near sooner than this.
        let spare_m = least_room_m([one.band, other.band], [&here, &there]) - strangers_m;
        let safe_s = spare_m / closing_m_s;
        let step_s = safe_s.max(MIN_STEP_S).min(ends_s - clock_s);
        let next_here = one.places_at(town, clock_s + step_s);
        let next_there = other.places_at(town, clock_s + step_s);
        if safe_s < step_s
            && passes_too_close(
                [one.band, other.band],
                [&here, &there],
                [&next_here, &next_there],
                strangers_m,
            )
        {
            return true;
        }
        here = next_here;
        there = next_there;
        clock_s += step_s;
    }
    false
}

/// Whether two companions ever come closer than their reaches and the room between shoulders.
pub(super) fn companions_meet(town: &Town, outing: Outing, from_s: f32) -> bool {
    if outing.band.companions.len() < 2 {
        return false;
    }
    let starts_s = from_s.max(outing.trip.departs_s).max(0.0);
    let ends_s = outing.trip.departs_s + outing.trip.closed_s;
    let room_m = town.spacing.shoulders_m - ROUNDING_M;
    if starts_s >= ends_s {
        return false;
    }
    let mut here = outing.places_at(town, starts_s);

    let mut clock_s = starts_s;
    while clock_s < ends_s {
        let step_s = MIN_STEP_S.min(ends_s - clock_s);
        let next = outing.places_at(town, clock_s + step_s);
        if closes_up(outing.band, [&here, &next], room_m) {
            return true;
        }
        here = next;
        clock_s += step_s;
    }
    false
}

/// Whether two companions come closer than their reaches and `room_m` while each goes straight
/// from where it is to where it is next.
fn closes_up(band: &Band, [here, next]: [&[Point]; 2], room_m: f32) -> bool {
    let offset = |a: Point, b: Point| [a[0] - b[0], a[1] - b[1]];
    let companions = &band.companions;
    (0..companions.len()).any(|a| {
        (a + 1..companions.len()).any(|b| {
            let way = [offset(here[a], here[b]), offset(next[a], next[b])];
            off_path_m(&way, [0.0, 0.0]) < companions[a].reach_m + companions[b].reach_m + room_m
        })
    })
}

/// The room left between the two nearest bodies; less than none when two are into each other.
fn least_room_m([one, other]: [&Band; 2], [here, there]: [&[Point]; 2]) -> f32 {
    let mut room_m = f32::INFINITY;
    for (a, &at) in one.companions.iter().zip(here) {
        for (b, &other_at) in other.companions.iter().zip(there) {
            room_m = room_m.min(distance(at, other_at) - a.reach_m - b.reach_m);
        }
    }
    room_m
}

/// Whether two bodies come closer than their reaches and `room_m` while each goes straight from
/// where it is to where it is next.
fn passes_too_close(
    [one, other]: [&Band; 2],
    [here, there]: [&[Point]; 2],
    [next_here, next_there]: [&[Point]; 2],
    room_m: f32,
) -> bool {
    let offset = |a: Point, b: Point| [a[0] - b[0], a[1] - b[1]];
    let mut ones = one.companions.iter().zip(here.iter().zip(next_here));
    ones.any(|(a, (&at, &next_at))| {
        let mut others = other.companions.iter().zip(there.iter().zip(next_there));
        others.any(|(b, (&other_at, &other_next))| {
            // How the two lie to each other, at the first look and at the next.
            let way = [offset(at, other_at), offset(next_at, other_next)];
            off_path_m(&way, [0.0, 0.0]) < a.reach_m + b.reach_m + room_m
        })
    })
}
