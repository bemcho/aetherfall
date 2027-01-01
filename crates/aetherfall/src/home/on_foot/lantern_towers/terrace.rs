//! What moves and what stops a body on a tower's terrace: the two halves of the door in the lamp ring,
//! and the edge before the low railing. In real metres about the tower's axis, as `pieces.rs`.
//!
//! The door is a piece of the lamp ring. Its halves come in by a hand's breadth and then slide aside
//! behind their neighbours.

use std::f32::consts::TAU;

use bevy::prelude::*;

use super::{
    super::{fixtures::MovingBox, sliding_doors::DoorsForPassers},
    pieces::{FLOOR_M, Side},
};

const OPENS_IN_S: f32 = 0.9;
/// How near somebody comes before it opens.
const NEAR_M: f32 = 1.6;
const STOREY_M: f32 = 1.;

const COMES_IN_M: f32 = 0.08;
/// The share of its time in which it comes in. It slides in the rest.
const COMES_IN_SHARE: f32 = 0.2;
const SLIDES_DEG: f32 = 36.;
/// A half as a box, shut.
const HALF_MIDDLE: Vec3 = Vec3::new(0.355, FLOOR_M + 1., -1.29);
const HALF_SIZE: Vec3 = Vec3::new(0.37, 1., 0.15);

/// The railing is too low to stop a body. Higher than this, the player could take hold of the edge.
const EDGE_HIGH_M: f32 = 0.9;
const EDGE_FROM_AXIS_M: f32 = 2.13;
const EDGE_THICK_M: f32 = 0.06;
const EDGE_PIECES: u8 = 24;

pub(super) struct Terrace {
    door: DoorsForPassers,
    /// The walk's boxes are not yet those of a rest in this place.
    boxes_are_old: bool,
}

impl Default for Terrace {
    fn default() -> Self {
        Self {
            door: DoorsForPassers::shut(OPENS_IN_S),
            boxes_are_old: true,
        }
    }
}

impl Terrace {
    pub(super) fn is_shut(&self) -> bool {
        self.door.share() == 0.
    }

    /// Where a half of the door has gone from its place in the shut ring.
    pub(super) fn half_at(&self, side: Side) -> Transform {
        moved(side, self.door.share())
    }

    /// Goes on by `seconds`. Returns the boxes if they are other ones than in the picture before.
    pub(super) fn step(&mut self, feet: Option<Vec3>, seconds: f32) -> Option<Vec<MovingBox>> {
        let before = self.door.share();
        self.door.step(feet.is_some_and(is_near), seconds);
        let now = self.door.share();
        let moves = before != now;
        // One picture more after a stop, for a box at rest must say that it has no speed.
        let are_new = moves || self.boxes_are_old;
        self.boxes_are_old = moves;
        are_new.then(|| {
            let halves =
                [Side::West, Side::East].map(|side| half_as_box(side, before, now, seconds));
            halves.into_iter().chain(edge()).collect()
        })
    }
}

fn is_near(feet: Vec3) -> bool {
    let from_the_door = Vec2::new(feet.x, feet.z - HALF_MIDDLE.z).length();
    from_the_door < NEAR_M && (feet.y - FLOOR_M).abs() < STOREY_M
}

/// West is on the left of whoever goes out, and each half goes away from the other.
fn sign(side: Side) -> f32 {
    match side {
        Side::West => 1.,
        Side::East => -1.,
    }
}

fn moved(side: Side, share: f32) -> Transform {
    let comes_in = (share / COMES_IN_SHARE).min(1.);
    let slides = ((share - COMES_IN_SHARE) / (1. - COMES_IN_SHARE)).max(0.);
    let turn = Quat::from_rotation_y(sign(side) * slides * SLIDES_DEG.to_radians());
    Transform::from_translation(turn * Vec3::Z * (comes_in * COMES_IN_M)).with_rotation(turn)
}

fn half_as_box(side: Side, before: f32, now: f32, seconds: f32) -> MovingBox {
    let middle = HALF_MIDDLE * Vec3::new(-sign(side), 1., 1.);
    let shut = Transform::from_translation(middle).with_rotation(facing_out(middle.xz()));
    let [was, is] = [before, now].map(|share| moved(side, share) * shut);
    let per_second = |way: f32| if seconds > 0. { way / seconds } else { 0. };
    let turned = (was.rotation.inverse() * is.rotation).to_scaled_axis().y;
    MovingBox {
        placed: is,
        half: HALF_SIZE,
        velocity: (is.translation - was.translation) * per_second(1.),
        spin_rad_s: per_second(turned),
        carries: false,
    }
}

fn facing_out(from_axis: Vec2) -> Quat {
    Quat::from_rotation_y(from_axis.x.atan2(from_axis.y))
}

fn edge() -> impl Iterator<Item = MovingBox> {
    let step = TAU / f32::from(EDGE_PIECES);
    let half_wide = EDGE_FROM_AXIS_M * (step / 2.).tan() + EDGE_THICK_M;
    (0..EDGE_PIECES).map(move |piece| {
        let at = EDGE_FROM_AXIS_M * Vec2::from_angle(step * f32::from(piece));
        MovingBox {
            placed: Transform::from_xyz(at.x, FLOOR_M + EDGE_HIGH_M / 2., at.y)
                .with_rotation(facing_out(at)),
            half: Vec3::new(half_wide, EDGE_HIGH_M / 2., EDGE_THICK_M),
            velocity: Vec3::ZERO,
            spin_rad_s: 0.,
            carries: false,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::super::super::fixtures::MovingSolids;
    use super::*;

    const PICTURE_S: f32 = 1. / 60.;
    const IN_THE_LAMP_ROOM: Vec3 = Vec3::new(0., FLOOR_M, -0.6);

    fn run(terrace: &mut Terrace, feet: Option<Vec3>, seconds: f32) -> Vec<MovingBox> {
        let pictures = (seconds / PICTURE_S).round() as usize;
        let boxes = (0..pictures).filter_map(|_| terrace.step(feet, PICTURE_S));
        boxes.last().unwrap_or_default()
    }

    /// The share of the way out through the middle of the door that a body as thick as a thigh gets.
    fn way_out(boxes: &[MovingBox]) -> f32 {
        let mut solids = MovingSolids::default();
        solids.set("terrace", boxes.to_vec());
        let hip = Vec3::Y * 1.;
        solids.ball_way(
            IN_THE_LAMP_ROOM + hip,
            Vec3::new(0., FLOOR_M + 1., -1.8),
            0.25,
        )
    }

    #[test]
    fn the_door_is_shut_to_the_pond_and_opens_for_whoever_comes_up() {
        let mut terrace = Terrace::default();
        let shut = run(&mut terrace, None, 0.1);
        assert!(terrace.is_shut() && way_out(&shut) < 0.5);
        let open = run(&mut terrace, Some(IN_THE_LAMP_ROOM), 1.);
        assert_eq!(terrace.door.share(), 1.);
        assert_eq!(way_out(&open), 1.);
        assert!(open.iter().all(|one| one.spin_rad_s == 0.), "they stand");
        run(&mut terrace, None, 4.);
        assert!(terrace.is_shut());
    }

    #[test]
    fn nobody_below_opens_it() {
        let mut terrace = Terrace::default();
        run(&mut terrace, Some(Vec3::new(0., 4., -0.6)), 2.);
        assert!(terrace.is_shut());
    }

    /// Fails if the halves cross, go out over the terrace, or slide through the posts beside them.
    #[test]
    fn each_half_comes_in_and_then_goes_to_its_own_side() {
        for (side, east) in [(Side::West, -1.), (Side::East, 1.)] {
            let edge = Vec3::new(0., FLOOR_M, -1.41);
            let in_front = moved(side, COMES_IN_SHARE) * edge;
            assert!(in_front.abs_diff_eq(edge + Vec3::Z * COMES_IN_M, 1e-5));
            let open = moved(side, 1.) * edge;
            assert!(open.x * east > 0.7, "{side:?} {open}");
            assert!(open.xz().length() < 1.41, "{side:?} {open}");
        }
    }

    #[test]
    fn a_half_says_how_fast_it_goes() {
        let mut terrace = Terrace::default();
        run(&mut terrace, Some(IN_THE_LAMP_ROOM), 0.5);
        let [first, second] = [0, 1].map(|_| terrace.step(Some(IN_THE_LAMP_ROOM), PICTURE_S));
        let [first, second] = [first.unwrap()[0], second.unwrap()[0]];
        let gone = (second.placed.translation - first.placed.translation) / PICTURE_S;
        assert!(gone.length() > 0.1 && gone.abs_diff_eq(second.velocity, 1e-2));
        assert!(second.spin_rad_s > 0.);
    }

    #[test]
    fn nobody_falls_from_the_terrace_on_any_side() {
        let mut solids = MovingSolids::default();
        solids.set("terrace", run(&mut Terrace::default(), None, 0.1));
        for turn in 0..90_u8 {
            let out = Vec2::from_angle(f32::from(turn) * TAU / 90.);
            let at = |from_axis: f32, up: f32| {
                Vec3::new(out.x * from_axis, FLOOR_M + up, out.y * from_axis)
            };
            assert!(
                solids.ball_way(at(1.8, 0.7), at(2.6, 0.7), 0.05) < 1.,
                "{turn}"
            );
            assert_eq!(
                solids.ball_way(at(1.8, 1.1), at(2.6, 1.1), 0.05),
                1.,
                "{turn}"
            );
        }
    }
}
