//! A companion's own way through one trip: from its place at the stop it leaves onto its file,
//! along the file's mitred corners, and off it to its place at the next stop. A point of the way is
//! named by how far along the route it stands for, which the party's clock goes by, or by how far
//! the companion has walked to it, which its feet go by.

use super::heading;
use crate::home::crowd::{Point, Route, between, distance};

/// The cosine of 150°. Round a sharper corner the two places a companion looks from and to pass so
/// close by each other that the way between them would whirl round.
const ABOUT_TURN_COS: f32 = -0.866;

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

fn is_about_turn(before: Point, after: Point) -> bool {
    before[0] * after[0] + before[1] * after[1] < ABOUT_TURN_COS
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
        let on_file = |along_m: f32| (along_m, route.at(along_m, right_m).0);
        let [joins_m, leaves_m] = file_m;
        let places = [(left_m, seat_left), on_file(joins_m)]
            .into_iter()
            .chain(route.corners(right_m, file_m))
            .chain([on_file(leaves_m), (next_m, seat_next)]);

        let mut knots: Vec<Knot> = Vec::new();
        for (along_m, at) in places {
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
        let legs = knots
            .windows(2)
            .enumerate()
            .map(|(leg, ends)| {
                let (_, way_ahead) = route.at(ends[0].along_m.midpoint(ends[1].along_m), 0.0);
                if leg == 0 || leg == last_leg {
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

    /// The way of the leg at `walked_m`.
    pub fn heading_at(&self, walked_m: f32) -> Point {
        self.legs[self.leg_at_walked(walked_m).0]
    }

    /// The way from `swing_m` behind `walked_m` to `swing_m` ahead of it, both on this way: it
    /// swings round a corner as the companion passes it. An about-turn it swings round evenly over
    /// the same stretch.
    pub fn swung_heading_at(&self, walked_m: f32, swing_m: f32) -> Point {
        let ends_m =
            [walked_m - swing_m, walked_m + swing_m].map(|end_m| end_m.clamp(0.0, self.length_m()));
        let [behind, ahead] = ends_m.map(|end_m| self.leg_at_walked(end_m).0);
        if behind == ahead {
            // Its own heading, free of what rounding adds to two places on it.
            return self.legs[behind];
        }
        let [before, after] = [behind, ahead].map(|leg| self.legs[leg]);
        if ahead == behind + 1 && is_about_turn(before, after) {
            let corner_m = self.knots[ahead].walked_m;
            let swung = share_between([corner_m - swing_m, corner_m + swing_m], walked_m);
            return turned(before, left_angle(before, after) * swung);
        }
        let [from, to] = ends_m.map(|end_m| self.place_at(end_m));
        heading(from, to).unwrap_or_else(|| self.heading_at(walked_m))
    }
}
