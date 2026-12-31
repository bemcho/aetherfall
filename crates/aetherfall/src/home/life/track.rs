//! A companion's own way through one trip: from its place at the stop it leaves onto its file,
//! along the file's mitred corners, and off it to its place at the next stop. A point of the way is
//! named by how far along the route it stands for, which the party's clock goes by, or by how far
//! the companion has walked to it, which its feet go by.

use super::{heading, single_file::Course};
use crate::home::crowd::{Point, Route, between, distance};
use std::{iter, ops::RangeInclusive};

/// The cosine of 150°. Round a sharper corner the two places a companion looks from and to pass so
/// close by each other that the way between them would whirl round.
const ABOUT_TURN_COS: f32 = -0.866;

/// A first or last leg shorter than this share of the swing is a shuffle on the spot: nobody turns
/// about for it, and the swing reaches past it.
const SHUFFLE_SHARE: f32 = 0.25;

/// How far `to` lies to the left of `from`, the shorter way round: counterclockwise seen from above.
pub(super) fn left_angle([east, south]: Point, [to_east, to_south]: Point) -> f32 {
    let left = south * to_east - east * to_south;
    let ahead = east * to_east + south * to_south;
    left.atan2(ahead)
}

/// `facing` turned by `angle` radians to its left.
pub(super) fn turned([east, south]: Point, angle: f32) -> Point {
    let (sin, cos) = angle.sin_cos();
    [east * cos + south * sin, south * cos - east * sin]
}

/// `place` moved by the step from `from` to `to`, that step turned by `angle` radians to its left.
fn walked_on(place: Point, from: Point, to: Point, angle: f32) -> Point {
    let step = turned([to[0] - from[0], to[1] - from[1]], angle);
    [place[0] + step[0], place[1] + step[1]]
}

#[derive(Clone, Copy, Debug)]
struct Knot {
    along_m: f32,
    at: Point,
    walked_m: f32,
}

/// How much of the way from `from` to `to` lies before `value`: all of it where there is none.
pub(super) fn share_between([from, to]: [f32; 2], value: f32) -> f32 {
    if to - from > f32::EPSILON {
        ((value - from) / (to - from)).clamp(0.0, 1.0)
    } else {
        1.0
    }
}

/// A point a way leads through, before the way to it is measured.
struct Place {
    along_m: f32,
    /// How far along the route it lies.
    lies_m: f32,
    right_m: f32,
    at: Point,
}

#[derive(Debug)]
pub(super) struct Track {
    knots: Vec<Knot>,
    /// The way of the leg that leads from each knot to the next.
    legs: Vec<Point>,
}

impl Track {
    /// From a seat off the route to its start, and from its end to the next seat. The way onto the
    /// file lies before 0 and the way off it past the route's end.
    pub fn past_the_ends(route: &Route, right_m: f32, seats: [Point; 2]) -> Self {
        let length_m = route.length_m();
        let (joins, _) = route.at(0.0, right_m);
        let (leaves, _) = route.at(length_m, right_m);
        let [seat_left, seat_next] = seats;
        let seats_along_m = [
            -distance(seat_left, joins),
            length_m + distance(leaves, seat_next),
        ];
        Self::over(route, right_m, seats, seats_along_m, [0.0, length_m])
    }

    /// From a spot in a berth to the corner where the way out of it meets the lane, and from the
    /// corner before the next berth to the spot there. These legs stand for the same stretch of the
    /// route in every file, so those who walk abreast stay level on them.
    pub fn through_the_corners(route: &Route, right_m: f32, seats: [Point; 2]) -> Self {
        let [first_m, last_m] = route.end_legs_m();
        let length_m = route.length_m();
        let file_m = [first_m, length_m - last_m];
        Self::over(route, right_m, seats, [0.0, length_m], file_m)
    }

    fn over(
        route: &Route,
        right_m: f32,
        [seat_left, seat_next]: [Point; 2],
        [left_m, next_m]: [f32; 2],
        file_m: [f32; 2],
    ) -> Self {
        let place = |(along_m, at): (f32, Point)| Place {
            along_m,
            lies_m: along_m,
            right_m,
            at,
        };
        let on_file = |along_m: f32| (along_m, route.at(along_m, right_m).0);
        let [joins_m, leaves_m] = file_m;
        let places = [(left_m, seat_left), on_file(joins_m)]
            .into_iter()
            .chain(route.corners(right_m, file_m))
            .chain([on_file(leaves_m), (next_m, seat_next)]);
        Self::through(route, places.map(place).collect())
    }

    /// From a spot in a berth over `course` to the spot in the next one.
    pub fn on_a_course(route: &Route, course: &Course, seats: [Point; 2]) -> Self {
        let ends_m = [0.0, route.length_m()];
        // `ahead_m` past the place at one end of the route, straight on from it.
        let from_seat = |end: usize, ahead_m: f32| {
            let [east, south] = seats[end];
            let (middle, [to_east, to_south]) = route.at(ends_m[end], 0.0);
            Place {
                along_m: course.seats_along_m[end] + ahead_m,
                lies_m: ends_m[end] + ahead_m,
                right_m: (south - middle[1]) * to_east - (east - middle[0]) * to_south,
                at: [east + to_east * ahead_m, south + to_south * ahead_m],
            }
        };
        let [out_m, in_m] = course.straight_m;
        let over_the_lanes = course.passages.iter().map(|passage| Place {
            along_m: passage.along_m,
            lies_m: passage.lies_m,
            right_m: passage.right_m,
            at: route.at(passage.lies_m, passage.right_m).0,
        });
        let places = iter::once(from_seat(0, 0.0))
            .chain((out_m > 0.0).then(|| from_seat(0, out_m)))
            .chain(over_the_lanes)
            .chain((in_m > 0.0).then(|| from_seat(1, -in_m)))
            .chain([from_seat(1, 0.0)]);
        Self::through(route, places.collect())
    }

    fn through(route: &Route, places: Vec<Place>) -> Self {
        let mut knots: Vec<Knot> = Vec::new();
        for &Place { along_m, at, .. } in &places {
            let walked_m = knots
                .last()
                .map_or(0.0, |before| before.walked_m + distance(before.at, at));
            knots.push(Knot {
                along_m,
                at,
                walked_m,
            });
        }
        let last_leg = knots.len() - 2;
        let legs = places
            .windows(2)
            .enumerate()
            .map(|(leg, ends)| {
                let (_, way_ahead) = route.at(ends[0].lies_m.midpoint(ends[1].lies_m), 0.0);
                let steps_aside = ends[0].right_m != ends[1].right_m;
                if leg == 0 || leg == last_leg || steps_aside {
                    heading(ends[0].at, ends[1].at).unwrap_or(way_ahead)
                } else {
                    way_ahead
                }
            })
            .collect();
        Self { knots, legs }
    }

    /// How far along the route the companion is as it leaves its place.
    pub fn leaves_seat_m(&self) -> f32 {
        self.knots[0].along_m
    }

    /// How far along the route the companion is as it reaches its place at the next stop.
    pub fn seated_m(&self) -> f32 {
        self.knots[self.knots.len() - 1].along_m
    }

    /// How far the whole way is to walk.
    pub fn length_m(&self) -> f32 {
        self.knots[self.knots.len() - 1].walked_m
    }

    /// Its place at the next stop.
    pub fn next_seat(&self) -> Point {
        self.knots[self.knots.len() - 1].at
    }

    /// The leg that `value` of `measure` lies on, and how much of that leg lies before it.
    fn leg_by(&self, value: f32, measure: impl Fn(&Knot) -> f32) -> (usize, f32) {
        let reached = self.knots.partition_point(|knot| measure(knot) <= value);
        let leg = reached.saturating_sub(1).min(self.knots.len() - 2);
        let [from, to] = [leg, leg + 1].map(|index| measure(&self.knots[index]));
        (leg, share_between([from, to], value))
    }

    fn leg_at_walked(&self, walked_m: f32) -> (usize, f32) {
        self.leg_by(walked_m, |knot| knot.walked_m)
    }

    pub fn walked_at(&self, along_m: f32) -> f32 {
        let (leg, share) = self.leg_by(along_m, |knot| knot.along_m);
        let [from, to] = [self.knots[leg], self.knots[leg + 1]];
        from.walked_m + (to.walked_m - from.walked_m) * share
    }

    pub fn place_at(&self, walked_m: f32) -> Point {
        let (leg, share) = self.leg_at_walked(walked_m);
        between(self.knots[leg].at, self.knots[leg + 1].at, share)
    }

    /// The metres walked for each metre along the route at `along_m`.
    pub fn walked_per_along(&self, along_m: f32) -> f32 {
        let (leg, _) = self.leg_by(along_m, |knot| knot.along_m);
        let [from, to] = [self.knots[leg], self.knots[leg + 1]];
        let along_m = to.along_m - from.along_m;
        if along_m > f32::EPSILON {
            (to.walked_m - from.walked_m) / along_m
        } else {
            1.0
        }
    }

    /// The least and the most metres walked on a leg for each metre along the route.
    #[cfg(test)]
    pub fn paces(&self) -> [f32; 2] {
        let paces = || {
            let legs = self.knots.windows(2);
            let legs = legs.filter(|leg| leg[1].along_m > leg[0].along_m);
            legs.map(|leg| (leg[1].walked_m - leg[0].walked_m) / (leg[1].along_m - leg[0].along_m))
        };
        [
            paces().fold(f32::INFINITY, f32::min),
            paces().fold(0.0, f32::max),
        ]
    }

    /// The way of the leg at `walked_m`.
    pub fn heading_at(&self, walked_m: f32) -> Point {
        self.legs[self.leg_at_walked(walked_m).0]
    }

    /// The way from `swing_m` behind `walked_m` to `swing_m` ahead of it, both on this way: it
    /// swings round a corner as the companion passes it. About-turns it swings round evenly over the
    /// same stretch, whatever other corners lie close by.
    pub fn swung_heading_at(&self, walked_m: f32, swing_m: f32) -> Point {
        let ends_m =
            [walked_m - swing_m, walked_m + swing_m].map(|end_m| end_m.clamp(0.0, self.length_m()));
        let [behind, ahead] = ends_m.map(|end_m| self.leg_at_walked(end_m).0);
        if behind == ahead {
            // Its own heading, free of what rounding adds to two places on it.
            return self.legs[behind];
        }
        let ends = ends_m.map(|end_m| self.place_at(end_m));
        let corners = behind + 1..=ahead;
        let turns_about = corners
            .clone()
            .any(|corner| self.about_turn_at(corner, swing_m).is_some());
        let swung = if turns_about {
            self.swung_round_about_turns(corners, ends, walked_m, swing_m)
        } else {
            let [from, to] = ends;
            heading(from, to)
        };
        swung.unwrap_or_else(|| self.heading_at(walked_m))
    }

    /// How far to its left the way turns at the knot `corner`, if it turns about there.
    fn about_turn_at(&self, corner: usize, swing_m: f32) -> Option<f32> {
        let is_shuffle = |leg: usize| {
            let is_at_an_end = leg == 0 || leg + 1 == self.legs.len();
            let leg_m = self.knots[leg + 1].walked_m - self.knots[leg].walked_m;
            is_at_an_end && leg_m < swing_m * SHUFFLE_SHARE
        };
        if [corner - 1, corner].into_iter().any(is_shuffle) {
            return None;
        }
        let [before, after] = [corner - 1, corner].map(|leg| self.legs[leg]);
        let ahead = before[0] * after[0] + before[1] * after[1];
        (ahead < ABOUT_TURN_COS).then(|| left_angle(before, after))
    }

    /// The way from one place to the other as if each about-turn at a corner between them were
    /// folded open, so that it does not bring the two close to each other. The about-turns are
    /// added again by how much of the swing about `walked_m` lies past them.
    fn swung_round_about_turns(
        &self,
        corners: RangeInclusive<usize>,
        [from, to]: [Point; 2],
        walked_m: f32,
        swing_m: f32,
    ) -> Option<Point> {
        let mut unfolded = [0.0, 0.0];
        let mut reached = from;
        let mut folded = 0.0;
        let mut swung = 0.0;
        for corner in corners {
            let knot = self.knots[corner];
            unfolded = walked_on(unfolded, reached, knot.at, -folded);
            reached = knot.at;
            if let Some(angle) = self.about_turn_at(corner, swing_m) {
                let over_m = [knot.walked_m - swing_m, knot.walked_m + swing_m];
                folded += angle;
                swung += angle * share_between(over_m, walked_m);
            }
        }
        unfolded = walked_on(unfolded, reached, to, -folded);
        heading([0.0, 0.0], unfolded).map(|ahead| turned(ahead, swung))
    }
}
