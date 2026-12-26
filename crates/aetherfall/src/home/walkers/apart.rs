//! Nobody walks through anybody. Before a party sets off on a trip, the trip is compared with every
//! other party's over the time they share. Trips are planned one after the other, so every two that
//! overlap are compared once, by the later one.

use super::{Band, Town, Trip};
use crate::home::crowd::{Point, distance, off_path_m};

/// How many trips a party looks at before it waits, where it may.
pub(super) const TRIPS_LOOKED_AT: u64 = 4;
/// How often in a row a party waits for a trip on which it meets nobody, before it takes the one
/// with the shortest contact.
pub(super) const MOST_WAITS: u64 = 10;
pub(super) const WAIT_S: f32 = 2.0;
/// How many first trips a party looks at: it is on its way already, so it cannot wait.
pub(super) const FIRST_TRIPS_LOOKED_AT: u64 = 64;

/// The shortest look ahead. When two are so near that they could meet sooner, the way of each pair
/// between the two looks is checked as a straight one.
const MIN_STEP_S: f32 = 0.05;
/// Two walkers close in at no more than this many paces: each may go twice the pace on the outside
/// of a turn.
const CLOSING_PACES: f32 = 4.0;

/// A party on one of its trips.
#[derive(Clone, Copy)]
pub(super) struct Outing<'a> {
    pub band: &'a Band,
    pub trip: &'a Trip,
}

impl Outing<'_> {
    /// Fills `places` with where each companion is at `clock_s`.
    fn places_at(&self, town: &Town, clock_s: f32, places: &mut Vec<Point>) {
        let at_s = clock_s - self.trip.departs_s;
        places.clear();
        places.extend(
            (0..self.band.companions.len())
                .map(|seat| self.band.pose(town, self.trip, seat, at_s).at),
        );
    }
}

/// A trip and for how long somebody on it is closer to a stranger than their bodies allow.
pub(super) struct Looked {
    pub contact_s: f32,
    pub trip: Trip,
}

/// The first of `trips` without any contact, or else the one with the shortest. None when there is
/// no trip at all.
pub(super) fn least_contact(
    trips: impl Iterator<Item = Option<Trip>>,
    contact_s: impl Fn(&Trip) -> f32,
) -> Option<Looked> {
    let mut best: Option<Looked> = None;
    for trip in trips.flatten() {
        let looked = Looked {
            contact_s: contact_s(&trip),
            trip,
        };
        let is_free = looked.contact_s <= 0.0;
        if best
            .as_ref()
            .is_none_or(|best| looked.contact_s < best.contact_s)
        {
            best = Some(looked);
        }
        if is_free {
            break;
        }
    }
    best
}

/// For how many seconds from `from_s` somebody of one party is closer to somebody of the other than
/// their reaches, while both trips run.
pub(super) fn contact_s(town: &Town, [one, other]: [Outing; 2], from_s: f32) -> f32 {
    let starts_s = from_s
        .max(one.trip.departs_s)
        .max(other.trip.departs_s)
        .max(0.0);
    let ends_s = one.trip.over_s().min(other.trip.over_s());
    let closing_m_s = town.pace_m_s * CLOSING_PACES;
    let (mut here, mut there) = (Vec::new(), Vec::new());
    let (mut next_here, mut next_there) = (Vec::new(), Vec::new());
    one.places_at(town, starts_s, &mut here);
    other.places_at(town, starts_s, &mut there);

    let mut clock_s = starts_s;
    let mut contact_s = 0.0;
    while clock_s < ends_s {
        // Nobody can meet sooner than this.
        let safe_s = least_room_m([one.band, other.band], [&here, &there]) / closing_m_s;
        let step_s = safe_s.max(MIN_STEP_S).min(ends_s - clock_s);
        one.places_at(town, clock_s + step_s, &mut next_here);
        other.places_at(town, clock_s + step_s, &mut next_there);
        if safe_s < step_s
            && passes_too_close(
                [one.band, other.band],
                [&here, &there],
                [&next_here, &next_there],
            )
        {
            contact_s += step_s;
        }
        std::mem::swap(&mut here, &mut next_here);
        std::mem::swap(&mut there, &mut next_there);
        clock_s += step_s;
    }
    contact_s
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

/// Whether two bodies come closer than their reaches while each goes straight from where it is to
/// where it is next.
fn passes_too_close(
    [one, other]: [&Band; 2],
    [here, there]: [&[Point]; 2],
    [next_here, next_there]: [&[Point]; 2],
) -> bool {
    let offset = |a: Point, b: Point| [a[0] - b[0], a[1] - b[1]];
    let mut ones = one.companions.iter().zip(here.iter().zip(next_here));
    ones.any(|(a, (&at, &next_at))| {
        let mut others = other.companions.iter().zip(there.iter().zip(next_there));
        others.any(|(b, (&other_at, &other_next))| {
            // How the two lie to each other, at the first look and at the next.
            let way = [offset(at, other_at), offset(next_at, other_next)];
            off_path_m(&way, [0.0, 0.0]) < a.reach_m + b.reach_m
        })
    })
}
