use std::f32::consts::{PI, TAU};

use bevy::prelude::*;
use gt_camera::OrbitCamera;
use gt_collision::SolidMesh;
use gt_settings::ReduceMotion;

use super::{OnFoot, Square, walker::PeopleScale};
use crate::home::cover_map::CoverMap;

const JOIN_M: f32 = 5.;
const LINES: f32 = 12.;
const POWER: f32 = 1.264;
const ZOOM: f32 = 0.9;
/// Up to here the eye keeps to its person: a wall behind them stops it, however high the roofs are.
const COMPANION_M: f32 = 8.;
const TURN_PER_PIXEL: f32 = 0.002;
/// The room the eye needs. From the eyes' height it stays below the crown, so a lintel that the
/// person passes does not press the eye onto them.
const BALL_M: f32 = 0.11;
/// After a look aside about two thirds of the way back are done in this time.
const BACK_S: f32 = 0.10;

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

#[derive(Clone, Copy)]
struct Gaze {
    yaw: f32,
    pitch: f32,
}

#[derive(Default)]
pub(super) struct Eye {
    yaw: f32,
    pitch: f32,
    /// Where the walk goes on to, while the eye looks aside or comes back from it.
    ahead: Option<Gaze>,
    pub(super) arm_m: f32,
    limited_m: Option<f32>,
}

impl Eye {
    pub(super) fn behind(yaw: f32) -> Self {
        Self {
            yaw,
            pitch: 15_f32.to_radians(),
            arm_m: JOIN_M,
            ..default()
        }
    }

    pub(super) fn look(&mut self, delta: Vec2, lines: f32, max_m: f32) {
        self.arm_m = arm_after(self.arm_m, lines).min(max_m);
        self.yaw -= delta.x * TURN_PER_PIXEL;
        let city = ease((self.arm_m - 3.) / 5.);
        let low = (-80. + 92. * city).to_radians();
        let high = (80. + 6. * city).to_radians();
        self.pitch = (self.pitch + delta.y * TURN_PER_PIXEL).clamp(low, high);
    }

    /// The way that forward means, also while the eye looks elsewhere.
    pub(super) fn way_yaw(&self) -> f32 {
        self.ahead.map_or(self.yaw, |ahead| ahead.yaw)
    }

    pub(super) fn look_aside(&mut self) {
        self.ahead.get_or_insert(Gaze {
            yaw: self.yaw,
            pitch: self.pitch,
        });
    }

    pub(super) fn look_ahead_again(&mut self, seconds: f32, reduced: bool) {
        let Some(ahead) = self.ahead else {
            return;
        };
        let turn = (ahead.yaw - self.yaw + PI).rem_euclid(TAU) - PI;
        let nod = ahead.pitch - self.pitch;
        if reduced || turn.abs().max(nod.abs()) < 0.005 {
            self.yaw = ahead.yaw;
            self.pitch = ahead.pitch;
            self.ahead = None;
            return;
        }
        let share = 1. - (-seconds / BACK_S).exp();
        self.yaw += turn * share;
        self.pitch += nod * share;
    }

    fn position(
        &mut self,
        pivot: Vec3,
        scale: PeopleScale,
        mesh: &SolidMesh,
        floor: impl FnOnce(Vec3) -> Option<f32>,
        seconds: f32,
        reduced: bool,
    ) -> Transform {
        let turn = Quat::from_rotation_y(self.yaw);
        let mut rotation = turn * Quat::from_rotation_x(-self.pitch);
        let offset = shoulder(self.arm_m);
        let shift = (turn * Vec3::X) * scale.metres(offset.x) + Vec3::Y * scale.metres(offset.y);
        let behind = self.arm_m - 0.10 * (1. - ease(self.arm_m / 0.6));
        let mut wanted = pivot + shift + (rotation * Vec3::Z) * scale.metres(behind);
        let ball_m = scale.metres(BALL_M);
        let held_close = self.arm_m <= COMPANION_M && mesh.ball_way(pivot, wanted, ball_m) < 1.;
        if !held_close
            && let Some(y) = floor(wanted)
            && y > wanted.y
        {
            wanted.y = y;
            let back = wanted - pivot - shift;
            rotation = turn * Quat::from_rotation_x(-back.y.atan2(back.xz().length()));
        }

        let way = mesh.ball_way(pivot, wanted, ball_m);
        let length = scale.real(pivot.distance(wanted));
        let clear = length * way;
        let distance = match self.limited_m {
            Some(last) if !reduced => clear.min(last + 6. * seconds),
            _ => clear,
        };
        self.limited_m = (distance < length).then_some(distance);
        let share = if length > 0. { distance / length } else { 0. };
        Transform::from_translation(pivot.lerp(wanted, share)).with_rotation(rotation)
    }

    pub(super) fn hides_figure(&self) -> bool {
        self.limited_m.unwrap_or(self.arm_m) < 0.6 || self.arm_m < 0.6
    }
}

pub(super) fn place(
    mut person: ResMut<OnFoot>,
    square: Res<Square>,
    cover: Res<CoverMap>,
    time: Res<Time<Real>>,
    reduced: Option<Res<ReduceMotion>>,
    mut cameras: Query<(&mut OrbitCamera, &mut Transform)>,
) {
    let walk = &mut *person;
    let scale = walk.rules.scale;
    let pivot = walk.walker.feet + Vec3::Y * walk.rules.eye_height();
    let seconds = if walk.active {
        time.delta_secs().min(0.25)
    } else {
        0.
    };
    let position = walk.eye.position(
        pivot,
        scale,
        &square.mesh,
        |at| {
            if square.bounds.contains(at.xz()) {
                None
            } else {
                cover.standing()?.height_m(at)
            }
        },
        seconds,
        reduced.is_some_and(|motion| motion.on()),
    );
    for (mut camera, mut transform) in &mut cameras {
        let orbit = &mut camera.0;
        orbit.focus = pivot.to_array();
        orbit.yaw = walk.eye.yaw;
        orbit.pitch = walk.eye.pitch;
        orbit.distance = position.translation.distance(pivot).max(scale.metres(0.05));
        *transform = position;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::on_foot::walker::WalkRules;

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
                    yaw: (yaw as f32).to_radians(),
                    pitch: 0.,
                    arm_m: n as f32 * 0.5,
                    ..default()
                };
                let at = eye.position(pivot, rules.scale, &mesh, |_| None, 0.05, false);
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
        let clipped = eye.position(pivot, scale, &mesh, |_| None, 0.05, false);
        assert!(scale.real(pivot.distance(clipped.translation)) < 0.2);
        assert_eq!(eye.arm_m, 5.);
        eye.yaw = std::f32::consts::PI;
        let first = eye.position(pivot, scale, &mesh, |_| None, 0.05, false);
        assert!(
            (scale.real(pivot.distance(first.translation) - pivot.distance(clipped.translation))
                - 0.3)
                .abs()
                < 0.001
        );
        let reduced = eye.position(pivot, scale, &mesh, |_| None, 0.05, true);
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
        eye.pitch = -10_f32.to_radians();
        let pivot = Vec3::Y * rules.eye_height();
        let at = eye.position(pivot, rules.scale, &lintel, |_| None, 0.05, false);
        assert!(rules.scale.real(pivot.distance(at.translation)) > 1.9);
    }

    #[test]
    fn a_house_behind_the_person_does_not_lift_the_eye_over_its_roof() {
        let rules = WalkRules::trial();
        let mut eye = Eye::behind(0.);
        let pivot = Vec3::Y * rules.eye_height();
        let roof = |_| Some(rules.scale.metres(20.));
        let at = eye.position(pivot, rules.scale, &wall(rules), roof, 0.05, false);
        assert!(rules.scale.real(pivot.distance(at.translation)) < 0.3);
        assert!((at.forward().y + 15_f32.to_radians().sin()).abs() < 1e-4);
    }

    #[test]
    fn a_look_aside_keeps_the_way_and_comes_back_the_short_way_round() {
        let mut eye = Eye::behind(3.);
        eye.look_aside();
        eye.look(Vec2::new(-500., 200.), 0., 500.);
        eye.look_aside();
        assert_eq!(eye.way_yaw(), 3.);
        assert!((eye.yaw - 4.).abs() < 1e-5);
        eye.look_ahead_again(0.05, false);
        assert!(eye.yaw < 4. && eye.yaw > 3. && eye.way_yaw() == 3.);
        for _ in 0..30 {
            eye.look_ahead_again(0.05, false);
        }
        assert_eq!((eye.yaw, eye.pitch), (3., 15_f32.to_radians()));
        assert!(eye.ahead.is_none());

        eye.look_aside();
        eye.look(Vec2::X * 2000., 0., 500.);
        eye.look_ahead_again(0.05, false);
        assert!(eye.yaw < -1., "round by the near side");
        eye.look_ahead_again(0.05, true);
        assert_eq!(eye.yaw, 3.);
    }

    #[test]
    fn looking_straight_down_and_up_is_finite() {
        let rules = WalkRules::trial();
        let mesh = wall(rules);
        for sign in [-1., 1.] {
            let mut eye = Eye::default();
            eye.look(Vec2::Y * sign * 10000., 0., 500.);
            let at = eye.position(Vec3::ZERO, rules.scale, &mesh, |_| None, 0.05, false);
            assert!(at.translation.is_finite() && at.rotation.is_finite());
            assert!((eye.pitch.to_degrees() - sign * 80.).abs() < 1e-4);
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
            yaw: std::f32::consts::PI,
            ..default()
        };
        eye.look(Vec2::ZERO, -100., 300.);
        assert_eq!(eye.arm_m, 300.);
        assert!((eye.pitch.to_degrees() - 12.).abs() < 1e-4);
        let at = eye.position(
            Vec3::ZERO,
            rules.scale,
            &wall(rules),
            |_| Some(300.),
            0.05,
            false,
        );
        assert!(at.translation.y >= 299.99);
    }
}
