use std::f32::consts::{PI, TAU};

use bevy::{ecs::system::SystemParam, prelude::*};
use gt_camera::OrbitCamera;
use gt_settings::ReduceMotion;

use super::{
    OnFoot, fixtures::MovingSolids, gate, lantern_towers::LanternTowers, rooms::House,
    stone::Stone, walker::PeopleScale,
};
use crate::home::{cover_map::CoverMap, driver::HomeLook};

const JOIN_M: f32 = 5.;
const LINES: f32 = 12.;
const POWER: f32 = 1.264;
const ZOOM: f32 = 0.9;
/// Up to here the eye keeps to its person: a wall behind them stops it, however high the roofs are.
const COMPANION_M: f32 = 8.;
const TURN_PER_PIXEL: f32 = 0.002;
/// The room the eye needs. From the eyes' height it stays below the crown, so a lintel that the
/// person passes does not press the eye onto them.
pub(super) const BALL_M: f32 = 0.11;
/// After a look aside about two thirds of the way back are done in this time.
const BACK_S: f32 = 0.10;
/// How fast the eye comes nearer in a narrow room and goes back out of it, as shares of its distance
/// in a second.
const CLOSES_PER_S: f32 = 6.;
const OPENS_PER_S: f32 = 3.;
/// About two thirds of the way down to a crouch, or up again, are done in this time.
const SINK_S: f32 = 0.10;
/// How far the eye stays behind a jump: about two thirds of the way after it are made up for in this
/// time.
const TRAILS_S: f32 = 0.10;
/// The eye looks over the shoulder only where a room lets it stand farther off than this.
const NARROW_M: f32 = 1.6;

// Signed wheel position from the join. Do the addition here so a fraction of a
// line that crosses the join uses both curves, in either direction.
fn arm_after(arm_m: f32, lines: f32) -> f32 {
    if lines == 0. {
        return arm_m;
    }
    let ratio = arm_m / JOIN_M;
    let before = if ratio > 1. {
        ratio.log(ZOOM)
    } else {
        LINES * (1. - ratio.powf(1. / POWER))
    };
    let after = before + lines;
    if after >= LINES - 1e-5 {
        0.
    } else if after >= 0. {
        JOIN_M * (1. - after / LINES).powf(POWER)
    } else {
        JOIN_M * ZOOM.powf(after)
    }
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn shoulder(arm_m: f32) -> Vec2 {
    Vec2::new(0.45, 0.15) * ease(arm_m / 1.5) * ease((12. - arm_m) / 6.)
}

#[derive(Clone, Copy, Default)]
struct Gaze {
    yaw: f32,
    pitch: f32,
}

#[derive(Default)]
pub(super) struct Eye {
    /// Where the walk goes on to.
    way: Gaze,
    /// How far the eye looks away from the way: only during a look aside and on the way back.
    aside: Gaze,
    /// The distance that the wheel has chosen.
    pub(super) arm_m: f32,
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    fall_arm_m: f32,
    /// How much of it the room allows, where the person is in one.
    room_m: Option<f32>,
    limited_m: Option<f32>,
    /// Of the person's eyes over the feet, on its way to where the posture has them.
    height_m: Option<f32>,
    /// How far below them it still is on the way up of a jump, and above them on the way down.
    behind_m: f32,
    /// The person is in the house, or has come out of it and still has it behind them.
    follows_out: bool,
}

impl Eye {
    pub(super) fn behind(yaw: f32) -> Self {
        Self {
            way: Gaze {
                yaw,
                pitch: 15_f32.to_radians(),
            },
            arm_m: JOIN_M,
            ..default()
        }
    }

    /// The way that forward means, also while the eye looks elsewhere.
    pub(super) fn way_yaw(&self) -> f32 {
        self.way.yaw
    }

    fn yaw(&self) -> f32 {
        self.way.yaw + self.aside.yaw
    }

    fn pitch(&self) -> f32 {
        self.way.pitch + self.aside.pitch
    }

    fn reach_m(&self) -> f32 {
        let wanted = self.arm_m;
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        let wanted = wanted.max(self.fall_arm_m);
        wanted.min(self.room_m.unwrap_or(f32::INFINITY))
    }

    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    fn follow_fall(&mut self, down: bool, seconds: f32, reduced: bool) {
        let goal = if down { 2.6 } else { 0. };
        let rate = if down { 0.085 } else { 0.13 };
        self.fall_arm_m = if reduced || (self.fall_arm_m - goal).abs() < 0.001 {
            goal
        } else {
            goal + (self.fall_arm_m - goal) * (-seconds / rate).exp()
        };
    }

    fn keeps_close(&self) -> bool {
        self.reach_m() <= COMPANION_M
    }

    /// The eye stands in the house behind somebody who is in there, and close behind somebody who
    /// has just come out. Any other goes over the roof.
    pub(super) fn may_be_indoors(&self) -> bool {
        self.follows_out || self.keeps_close()
    }

    /// Where the wheel wants the eye behind the walk, also during a look aside.
    fn wheels_place(&self, pivot: Vec3, scale: PeopleScale) -> Vec3 {
        let turn = Quat::from_rotation_y(self.way.yaw) * Quat::from_rotation_x(-self.way.pitch);
        pivot + turn * Vec3::Z * scale.metres(self.arm_m)
    }

    fn follow_out(&mut self, is_indoors: bool, has_the_house_behind: bool) {
        self.follows_out = is_indoors || self.follows_out && has_the_house_behind;
    }

    /// Comes as near as the room needs; outside, the wheel's own distance returns.
    pub(super) fn settle_into(&mut self, room_m: Option<f32>, seconds: f32, reduced: bool) {
        let nearer = (-CLOSES_PER_S * seconds).exp();
        let farther = 1. + OPENS_PER_S * seconds;
        self.room_m = match (self.room_m, room_m) {
            (_, wanted) if reduced => wanted,
            (None, None) => None,
            (Some(last), None) => Some(last * farther).filter(|&next| next < self.arm_m),
            (last, Some(wanted)) => {
                let last = last.unwrap_or(self.arm_m.max(wanted));
                Some(if last > wanted {
                    (last * nearer).max(wanted)
                } else {
                    (last * farther).min(wanted)
                })
            }
        };
    }

    /// Sinks and rises softly with the person. Returns the height, in real metres.
    pub(super) fn follow_height(&mut self, wanted_m: f32, seconds: f32, reduced: bool) -> f32 {
        let height_m = match self.height_m {
            Some(last) if !reduced && (last - wanted_m).abs() > 0.001 => {
                wanted_m + (last - wanted_m) * (-seconds / SINK_S).exp()
            }
            _ => wanted_m,
        };
        self.height_m = Some(height_m);
        height_m
    }

    /// Softens a jump that led up by `up_m` in these `seconds`. Returns how far the eye is below the
    /// person's eyes, in real metres. On the ground it makes up for that, and then keeps to them.
    pub(super) fn trail(&mut self, up_m: f32, seconds: f32, reduced: bool) -> f32 {
        if seconds > 0. {
            let left = (-seconds / TRAILS_S).exp();
            let behind_m = self.behind_m * left + up_m * (1. - left) * TRAILS_S / seconds;
            let has_caught_up = up_m == 0. && behind_m.abs() < 0.001;
            self.behind_m = if reduced || has_caught_up {
                0.
            } else {
                behind_m
            };
        }
        self.behind_m
    }

    /// In a room the wheel goes on from the distance that is seen. It also sends an eye that
    /// follows somebody out of the house on over its roof.
    pub(super) fn zoom(&mut self, lines: f32, max_m: f32) {
        if lines != 0. {
            self.follows_out = false;
            self.arm_m = arm_after(self.reach_m(), lines);
        }
        self.arm_m = self.arm_m.min(max_m);
        self.keep_within_the_pitch();
    }

    pub(super) fn turn(&mut self, mouse: Vec2) {
        self.way.yaw -= mouse.x * TURN_PER_PIXEL;
        self.way.pitch += mouse.y * TURN_PER_PIXEL;
        self.keep_within_the_pitch();
    }

    pub(super) fn look_aside(&mut self, mouse: Vec2) {
        self.aside.yaw -= mouse.x * TURN_PER_PIXEL;
        self.aside.pitch += mouse.y * TURN_PER_PIXEL;
        self.keep_within_the_pitch();
    }

    pub(super) fn look_ahead_again(&mut self, seconds: f32, reduced: bool) {
        let turn = (self.aside.yaw + PI).rem_euclid(TAU) - PI;
        let nod = self.aside.pitch;
        self.aside = if reduced || turn.abs().max(nod.abs()) < 0.005 {
            Gaze::default()
        } else {
            let left = (-seconds / BACK_S).exp();
            Gaze {
                yaw: turn * left,
                pitch: nod * left,
            }
        };
    }

    /// A far eye looks down on the city; only a near one may look up.
    fn keep_within_the_pitch(&mut self) {
        let city = ease((self.reach_m() - 3.) / 5.);
        let low = (-80. + 92. * city).to_radians();
        let high = (80. + 6. * city).to_radians();
        let seen = self.pitch().clamp(low, high);
        self.way.pitch = self.way.pitch.clamp(low, high);
        self.aside.pitch = seen - self.way.pitch;
    }

    /// `way` is the share of a way that a ball gets before it touches.
    fn position(
        &mut self,
        pivot: Vec3,
        scale: PeopleScale,
        way: impl Fn(Vec3, Vec3, f32) -> f32,
        floor: impl FnOnce(Vec3) -> Option<f32>,
        seconds: f32,
        reduced: bool,
    ) -> Transform {
        let turn = Quat::from_rotation_y(self.yaw());
        let mut rotation = turn * Quat::from_rotation_x(-self.pitch());
        let arm_m = self.reach_m();
        let wide = ease(self.room_m.map_or(1., |room| room - NARROW_M));
        let offset = shoulder(arm_m) * wide;
        let shift = (turn * Vec3::X) * scale.metres(offset.x) + Vec3::Y * scale.metres(offset.y);
        let behind = arm_m - 0.10 * (1. - ease(arm_m / 0.6));
        let mut wanted = pivot + shift + (rotation * Vec3::Z) * scale.metres(behind);
        let ball_m = scale.metres(BALL_M);
        let held_close = self.keeps_close() && way(pivot, wanted, ball_m) < 1.;
        if !held_close
            && let Some(y) = floor(wanted)
            && y > wanted.y
        {
            wanted.y = y;
            let back = wanted - pivot - shift;
            rotation = turn * Quat::from_rotation_x(-back.y.atan2(back.xz().length()));
        }

        let length = scale.real(pivot.distance(wanted));
        let clear = length * way(pivot, wanted, ball_m);
        let distance = match self.limited_m {
            Some(last) if !reduced => clear.min(last + 6. * seconds),
            _ => clear,
        };
        self.limited_m = (distance < length).then_some(distance);
        let share = if length > 0. { distance / length } else { 0. };
        Transform::from_translation(pivot.lerp(wanted, share)).with_rotation(rotation)
    }

    pub(super) fn hides_figure(&self) -> bool {
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        if self.fall_arm_m > 0. {
            return self.limited_m.unwrap_or(self.reach_m()) < 0.6;
        }
        self.limited_m.unwrap_or(self.arm_m) < 0.6 || self.arm_m < 0.6
    }
}

/// What the eye may not go through, and what it goes over.
#[derive(SystemParam)]
pub(super) struct Surroundings<'w> {
    stone: Res<'w, Stone>,
    house: Res<'w, House>,
    look: Res<'w, HomeLook>,
    cover: Res<'w, CoverMap>,
    moving: Res<'w, MovingSolids>,
}

impl Surroundings<'_> {
    /// The share of a way that a ball gets before it touches.
    pub(super) fn way(&self, from: Vec3, to: Vec3, radius: f32) -> f32 {
        let before_the_walls = self.stone.ball_way(from, to, radius);
        let root = Vec3::Y * self.look.table.root_height_m();
        let before_the_leaves = gate::way_before_the_leaves(from - root, to - root, radius);
        before_the_walls
            .min(1_f32.lerp(before_the_leaves, self.house.holds_an_eye()))
            .min(self.moving.ball_way(from, to, radius))
    }
}

pub(super) fn place(
    mut person: ResMut<OnFoot>,
    around: Surroundings,
    towers: Res<LanternTowers>,
    time: Res<Time<Real>>,
    reduced: Option<Res<ReduceMotion>>,
    mut cameras: Query<(&mut OrbitCamera, &mut Transform)>,
) {
    let walk = &mut *person;
    let scale = walk.rules.scale;
    let seconds = if walk.active {
        time.delta_secs().min(0.25)
    } else {
        0.
    };
    let reduced = reduced.is_some_and(|motion| motion.on());
    let root_m = around.look.table.root_height_m();
    let way = |from, to, radius| {
        towers.way_through(root_m, [from, to], |from, to| around.way(from, to, radius))
    };
    let wanted_m = walk.rules.eye_height_m(walk.walker.posture);
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    let wanted_m = {
        let down = walk.walker.balance.down();
        walk.eye.follow_fall(down, seconds, reduced);
        if down { 0.65 } else { wanted_m }
    };
    let height_m = walk.eye.follow_height(wanted_m, seconds, reduced);
    let eyes = walk.walker.feet + Vec3::Y * scale.metres(height_m);
    let behind_m = walk.eye.trail(walk.walker.flown_up_m, seconds, reduced);
    let pivot = if behind_m == 0. {
        eyes
    } else {
        // Above somebody who comes down there may be a beam that they have just passed.
        let trailing = eyes - Vec3::Y * scale.metres(behind_m);
        eyes.lerp(trailing, way(eyes, trailing, scale.metres(BALL_M)))
    };
    let stone = &around.stone;
    let has_the_house_behind = stone.leads_indoors(pivot, walk.eye.wheels_place(pivot, scale));
    walk.eye
        .follow_out(stone.is_indoors(walk.walker.feet), has_the_house_behind);
    let room_m = stone.reach_m(walk.walker.feet).or(towers.reach_m());
    let behind_somebody_who_left = walk.eye.follows_out.then_some(COMPANION_M);
    walk.eye
        .settle_into(room_m.or(behind_somebody_who_left), seconds, reduced);
    let may_be_indoors = walk.eye.may_be_indoors();
    let position = walk.eye.position(
        pivot,
        scale,
        way,
        |at| {
            if stone.knows(at) || may_be_indoors && stone.is_indoors(at) {
                None
            } else {
                around.cover.standing()?.height_m(at)
            }
        },
        seconds,
        reduced,
    );
    for (mut camera, mut transform) in &mut cameras {
        let orbit = &mut camera.0;
        orbit.focus = pivot.to_array();
        orbit.yaw = walk.eye.yaw();
        orbit.pitch = walk.eye.pitch();
        orbit.distance = position.translation.distance(pivot).max(scale.metres(0.05));
        *transform = position;
    }
}

#[cfg(test)]
mod tests {
    use gt_collision::SolidMesh;

    use super::*;
    use crate::home::on_foot::walker::WalkRules;

    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    #[test]
    fn the_eye_steps_out_of_a_fall_then_returns_to_the_original_zoom() {
        for hz in [20, 60, 144] {
            let mut eye = Eye::default();
            let dt = 1. / hz as f32;
            eye.follow_fall(true, dt, false);
            assert!((0.05..1.3).contains(&eye.reach_m()));
            let held = eye.reach_m();
            eye.follow_fall(true, 0., false);
            assert!((eye.reach_m() - held).abs() < 0.00001);
            for _ in 1..hz {
                eye.follow_fall(true, dt, false);
            }
            assert!(!eye.hides_figure());
            assert!((eye.reach_m() - 2.6).abs() < 0.001);
            eye.room_m = Some(0.35);
            assert!(eye.hides_figure());
            eye.room_m = None;
            for _ in 0..hz * 2 {
                eye.follow_fall(false, dt, false);
            }
            assert_eq!(eye.reach_m(), 0.);
            assert!(eye.hides_figure());
            eye.follow_fall(true, dt, true);
            assert_eq!(eye.reach_m(), 2.6);
            eye.follow_fall(false, dt, true);
            assert_eq!(eye.arm_m, 0.);
        }
    }

    fn way(mesh: &SolidMesh) -> impl Fn(Vec3, Vec3, f32) -> f32 {
        move |from, to, radius| mesh.ball_way(from, to, radius)
    }

    #[test]
    fn twelve_lines_lead_from_five_metres_to_the_eyes_and_twelve_back() {
        let mut arm = 5.;
        for _ in 0..12 {
            arm = arm_after(arm, 1.);
        }
        assert_eq!(arm, 0.);
        for _ in 0..12 {
            arm = arm_after(arm, -1.);
        }
        assert!((arm - 5.).abs() < 1e-4);
    }

    #[test]
    fn half_lines_add_up() {
        for start in [5., 8., 300.] {
            let mut arm = start;
            for _ in 0..11 {
                arm = arm_after(arm, 0.5);
            }
            assert!((arm - arm_after(start, 5.5)).abs() < 0.001);
            assert!((arm_after(arm, -5.5) - start).abs() < 0.001);
        }
    }

    /// Half a second in a room of this reach.
    fn stay(eye: &mut Eye, room_m: Option<f32>) {
        for _ in 0..30 {
            eye.settle_into(room_m, 1. / 60., false);
        }
    }

    #[test]
    fn a_passage_brings_the_eye_near_and_outside_the_wheels_distance_returns() {
        let mut eye = Eye {
            arm_m: 20.,
            ..default()
        };
        eye.settle_into(Some(1.6), 1. / 60., false);
        assert!(eye.reach_m() > 18., "it comes nearer step by step");
        stay(&mut eye, Some(1.6));
        assert_eq!((eye.reach_m(), eye.arm_m), (1.6, 20.));
        stay(&mut eye, Some(5.));
        assert_eq!(eye.reach_m(), 5.);
        stay(&mut eye, None);
        stay(&mut eye, None);
        assert_eq!((eye.reach_m(), eye.room_m), (20., None));
    }

    #[test]
    fn in_a_room_the_wheel_starts_from_the_seen_distance() {
        let mut eye = Eye {
            arm_m: 20.,
            ..default()
        };
        eye.settle_into(Some(1.6), 0., true);
        eye.zoom(0., 300.);
        assert_eq!(eye.arm_m, 20.);
        eye.zoom(1., 300.);
        assert_eq!(eye.arm_m, arm_after(1.6, 1.));
    }

    #[test]
    fn the_join_at_five_metres_has_one_slope() {
        assert!((5. - arm_after(5., 1.) - 0.52).abs() < 0.02);
        assert!((arm_after(5., -1.) * 0.9 - 5.).abs() < 1e-5);
        let inside = 5. - arm_after(5., 0.01);
        let outside = arm_after(5., -0.01) - 5.;
        assert!((outside - inside).abs() < 0.00002);
        assert_eq!(shoulder(0.), Vec2::ZERO);
        assert_eq!(shoulder(1.5), Vec2::new(0.45, 0.15));
        assert_eq!(shoulder(6.), shoulder(1.5));
        assert_eq!(shoulder(12.), Vec2::ZERO);
    }

    #[test]
    fn the_eye_trails_a_jump_alike_at_every_picture_rate_and_catches_up() {
        for rate in [20_u16, 60, 200] {
            let (mut eye, picture) = (Eye::default(), 1. / f32::from(rate));
            let mut trail = |up_m_s: f32, seconds: f32, reduced| {
                let pictures = (seconds * f32::from(rate)).round() as u32;
                (0..pictures).fold(0., |_, _| eye.trail(up_m_s * picture, picture, reduced))
            };
            let behind_m = trail(2., 0.3, false);
            assert!((behind_m - 0.19).abs() < 0.001, "{rate}: {behind_m}");
            assert!(
                trail(-2., 0.3, false) < -0.17,
                "{rate}: above on the way down"
            );
            assert_eq!(
                trail(0., 1., false),
                0.,
                "{rate}: on the ground it is exact"
            );
            assert_eq!(trail(2., 0.3, true), 0., "{rate}: Reduce Motion");
        }
    }

    #[test]
    fn the_eye_sinks_softly_alike_at_every_picture_rate() {
        let after = |rate: u16, seconds: f32| {
            let mut eye = Eye::default();
            assert_eq!(
                eye.follow_height(1.62, 0., false),
                1.62,
                "a walk begins there"
            );
            let pictures = (seconds * f32::from(rate)).round() as u32;
            (0..pictures).fold(1.62, |last, _| {
                let next = eye.follow_height(1.28, 1. / f32::from(rate), false);
                assert!(next <= last);
                next
            })
        };
        for rate in [20, 30, 200] {
            assert!((after(rate, 0.1) - 1.405).abs() < 0.001, "{rate} pictures");
            assert_eq!(after(rate, 1.), 1.28, "{rate} pictures");
        }
    }

    #[test]
    fn with_reduced_motion_the_eye_is_down_at_once() {
        let mut eye = Eye::default();
        eye.follow_height(1.62, 0.05, true);
        assert_eq!(eye.follow_height(1.28, 0.05, true), 1.28);
    }

    fn wall(rules: WalkRules) -> SolidMesh {
        let z = rules.scale.metres(0.3);
        let p = Vec3::new;
        SolidMesh::new(&[
            [p(-100., -100., z), p(100., -100., z), p(100., 100., z)],
            [p(-100., -100., z), p(100., 100., z), p(-100., 100., z)],
        ])
        .unwrap()
    }

    #[test]
    fn the_eye_never_stands_in_the_wall() {
        let rules = WalkRules::trial();
        let mesh = wall(rules);
        let pivot = Vec3::Y * rules.eye_height();
        for yaw in (0..360).step_by(5) {
            for n in 0..=24 {
                let mut eye = Eye {
                    way: Gaze {
                        yaw: (yaw as f32).to_radians(),
                        pitch: 0.,
                    },
                    arm_m: n as f32 * 0.5,
                    ..default()
                };
                let at = eye.position(pivot, rules.scale, way(&mesh), |_| None, 0.05, false);
                assert_eq!(
                    mesh.ball_way(pivot, at.translation, rules.scale.metres(BALL_M - 0.02)),
                    1.
                );
            }
        }
    }

    #[test]
    fn a_wall_does_not_turn_the_wheel() {
        let rules = WalkRules::trial();
        let mesh = wall(rules);
        let scale = rules.scale;
        let mut eye = Eye {
            arm_m: 5.,
            ..default()
        };
        let pivot = Vec3::Y * rules.eye_height();
        let clipped = eye.position(pivot, scale, way(&mesh), |_| None, 0.05, false);
        assert!(scale.real(pivot.distance(clipped.translation)) < 0.2);
        assert_eq!(eye.arm_m, 5.);
        eye.way.yaw = PI;
        let first = eye.position(pivot, scale, way(&mesh), |_| None, 0.05, false);
        assert!(
            (scale.real(pivot.distance(first.translation) - pivot.distance(clipped.translation))
                - 0.3)
                .abs()
                < 0.001
        );
        let reduced = eye.position(pivot, scale, way(&mesh), |_| None, 0.05, true);
        assert!(pivot.distance(reduced.translation) >= scale.metres(5.));
        assert_eq!(eye.arm_m, 5.);
    }

    #[test]
    fn a_lintel_just_over_the_crown_does_not_press_the_eye_onto_the_person() {
        let rules = WalkRules::trial();
        let up = rules.body().height_m + rules.scale.metres(0.01);
        let p = Vec3::new;
        let lintel = SolidMesh::new(&[
            [p(-9., up, -9.), p(9., up, 9.), p(9., up, -9.)],
            [p(-9., up, -9.), p(-9., up, 9.), p(9., up, 9.)],
        ])
        .unwrap();
        let mut eye = Eye {
            arm_m: 2.,
            ..default()
        };
        eye.way.pitch = -10_f32.to_radians();
        let pivot = Vec3::Y * rules.eye_height();
        let at = eye.position(pivot, rules.scale, way(&lintel), |_| None, 0.05, false);
        assert!(rules.scale.real(pivot.distance(at.translation)) > 1.9);
    }

    #[test]
    fn a_house_behind_the_person_does_not_lift_the_eye_over_its_roof() {
        let rules = WalkRules::trial();
        let mut eye = Eye::behind(0.);
        let pivot = Vec3::Y * rules.eye_height();
        let roof = |_| Some(rules.scale.metres(20.));
        let at = eye.position(pivot, rules.scale, way(&wall(rules)), roof, 0.05, false);
        assert!(rules.scale.real(pivot.distance(at.translation)) < 0.3);
        assert!((at.forward().y + 15_f32.to_radians().sin()).abs() < 1e-4);
    }

    fn come_back(eye: &mut Eye) {
        for _ in 0..60 {
            eye.look_ahead_again(0.05, false);
        }
    }

    #[test]
    fn a_look_aside_keeps_the_way_and_comes_back_the_short_way_round() {
        let mut eye = Eye::behind(3.);
        eye.look_aside(Vec2::new(-500., 200.));
        assert_eq!(eye.way_yaw(), 3.);
        assert!((eye.yaw() - 4.).abs() < 1e-5);
        eye.look_ahead_again(0.05, false);
        assert!(eye.yaw() < 4. && eye.yaw() > 3. && eye.way_yaw() == 3.);
        come_back(&mut eye);
        assert_eq!((eye.yaw(), eye.pitch()), (3., 15_f32.to_radians()));

        eye.look_aside(Vec2::X * 2000.);
        eye.look_ahead_again(0.05, false);
        assert!(
            eye.yaw() > 3. && eye.yaw() < 3. + PI,
            "round by the near side"
        );
        come_back(&mut eye);
        assert_eq!(eye.yaw(), 3.);

        eye.look_aside(Vec2::X * 100.);
        eye.look_ahead_again(0.05, true);
        assert_eq!(eye.yaw(), 3.);
    }

    #[test]
    fn the_mouse_steers_at_once_after_a_look_aside() {
        let mut eye = Eye::behind(0.);
        eye.look_aside(Vec2::X * 500.);
        for _ in 0..60 {
            eye.look_ahead_again(1. / 60., false);
            eye.turn(Vec2::X * 5.);
        }
        assert!((eye.way_yaw() + 300. * TURN_PER_PIXEL).abs() < 1e-4);
        assert_eq!(eye.yaw(), eye.way_yaw());
    }

    #[test]
    fn the_wheel_during_a_look_aside_does_not_hold_the_eye_there() {
        for (first, pitch, then, back_at) in [(0., 0., -5., 12.), (-30., 86., 40., 80.)] {
            let mut eye = Eye::behind(0.);
            eye.zoom(first, 500.);
            eye.way.pitch = f32::to_radians(pitch);
            eye.look_aside(Vec2::X * 300.);
            eye.zoom(then, 500.);
            for _ in 0..60 {
                eye.zoom(0., 500.);
                eye.look_ahead_again(0.05, false);
                eye.turn(Vec2::ZERO);
            }
            assert_eq!(eye.yaw(), 0.);
            assert!((eye.pitch().to_degrees() - back_at).abs() < 1e-3);
        }
    }

    #[test]
    fn the_wheel_does_not_nod_an_eye_that_looks_aside() {
        let mut eye = Eye::behind(0.);
        eye.way.pitch = 0.;
        eye.look_aside(Vec2::Y * 30_f32.to_radians() / TURN_PER_PIXEL);
        for _ in 0..5 {
            eye.zoom(-1., 500.);
            assert!((eye.pitch().to_degrees() - 30.).abs() < 1e-3);
        }
    }

    #[test]
    fn looking_straight_down_and_up_is_finite() {
        let rules = WalkRules::trial();
        let mesh = wall(rules);
        for sign in [-1., 1.] {
            let mut eye = Eye::default();
            eye.turn(Vec2::Y * sign * 10000.);
            let at = eye.position(Vec3::ZERO, rules.scale, way(&mesh), |_| None, 0.05, false);
            assert!(at.translation.is_finite() && at.rotation.is_finite());
            assert!((eye.pitch().to_degrees() - sign * 80.).abs() < 1e-4);
            assert!(
                at.translation
                    .distance(*at.forward() * rules.scale.metres(0.1))
                    < 1e-5
            );
        }
    }

    #[test]
    fn wide_views_clear_the_city_beyond_the_rim() {
        let rules = WalkRules::trial();
        let mut eye = Eye {
            way: Gaze { yaw: PI, pitch: 0. },
            ..default()
        };
        eye.zoom(-100., 300.);
        assert_eq!(eye.arm_m, 300.);
        assert!((eye.pitch().to_degrees() - 12.).abs() < 1e-4);
        let at = eye.position(
            Vec3::ZERO,
            rules.scale,
            way(&wall(rules)),
            |_| Some(300.),
            0.05,
            false,
        );
        assert!(at.translation.y >= 299.99);
    }
}
