use std::f32::consts::{PI, TAU};

use bevy::prelude::*;
use gt_collision::{BodySize, SolidMesh, StepLimits};
use serde::Deserialize;

#[derive(Clone, Copy, Deserialize)]
#[serde(transparent)]
pub(super) struct PeopleScale(f32);

impl PeopleScale {
    pub(super) fn metres(self, real_m: f32) -> f32 {
        real_m * self.0
    }

    pub(super) fn real(self, units: f32) -> f32 {
        units / self.0
    }
}

#[derive(Clone, Copy, Deserialize)]
pub(super) struct WalkRules {
    #[serde(rename = "city_units_per_m")]
    pub(super) scale: PeopleScale,
    pub(super) start_yaw_deg: f32,
    pub(super) walk_m_s: f32,
    radius_m: f32,
    height_m: f32,
    tall_height_m: f32,
    step_up_m: f32,
    step_down_m: f32,
    steepest_deg: f32,
    eye_height_m: f32,
    #[serde(skip)]
    tall: bool,
}

impl WalkRules {
    pub(super) fn trial() -> Self {
        ron::from_str(include_str!("../../../../../data/home/walk_trial.ron"))
            .expect("built-in walk trial rules")
    }

    pub(super) fn height_m(self) -> f32 {
        if self.tall {
            self.tall_height_m
        } else {
            self.height_m
        }
    }

    pub(super) fn proportions(self) -> f32 {
        self.height_m() / self.height_m
    }

    pub(super) fn eye_height(self) -> f32 {
        self.scale.metres(self.eye_height_m * self.proportions())
    }

    pub(super) fn body(self) -> BodySize {
        BodySize {
            radius_m: self.scale.metres(self.radius_m * self.proportions()),
            height_m: self.scale.metres(self.height_m()),
        }
    }

    pub(super) fn limits(self) -> StepLimits {
        StepLimits {
            up_m: self.scale.metres(self.step_up_m),
            down_m: self.scale.metres(self.step_down_m),
            steepest_rad: self.steepest_deg.to_radians(),
        }
    }

    pub(super) fn rescaled(self, quarters: f32) -> Self {
        Self {
            scale: PeopleScale((self.scale.0 + 0.25 * quarters).clamp(1.0, 5.0)),
            ..self
        }
    }

    pub(super) fn of_the_other_height(self) -> Self {
        Self {
            tall: !self.tall,
            ..self
        }
    }

    /// Takes the size of `next` where that body has room.
    pub(super) fn grow_into(&mut self, next: Self, feet: Vec3, solid: &SolidMesh) -> bool {
        if next.body().height_m > self.body().height_m && !solid.is_clear(feet, next.body()) {
            return false;
        }
        *self = next;
        true
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Steering {
    pub(super) forward: f32,
    pub(super) right: f32,
}

pub(super) fn steering(keys: &ButtonInput<KeyCode>) -> Steering {
    let held = |key| f32::from(keys.pressed(key) as u8);
    Steering {
        forward: held(KeyCode::KeyW) - held(KeyCode::KeyS),
        right: held(KeyCode::KeyD) - held(KeyCode::KeyA),
    }
}

pub(super) fn level_way(steering: Steering, view_yaw: f32, speed: f32, seconds: f32) -> Vec2 {
    let local = Vec2::new(steering.right, -steering.forward).normalize_or_zero();
    Vec2::from_angle(-view_yaw).rotate(local) * speed * seconds.min(0.25)
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Walker {
    pub(super) feet: Vec3,
    pub(super) facing: f32,
    pub(super) walked_m: f32,
}

impl Walker {
    pub(super) fn step(&mut self, solid: &SolidMesh, way: Vec2, rules: &WalkRules, seconds: f32) {
        if way == Vec2::ZERO {
            return;
        }
        let landing = solid.step(self.feet, way, rules.body(), rules.limits());
        let delta = landing.feet - self.feet;
        self.feet = landing.feet;
        self.walked_m += rules.scale.real(delta.length());
        if delta.xz() != Vec2::ZERO {
            let target = (-delta.x).atan2(-delta.z);
            let turn = (target - self.facing + PI).rem_euclid(TAU) - PI;
            let limit = 2.0 * TAU * seconds.min(0.25);
            self.facing += turn.clamp(-limit, limit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    fn forward() -> Steering {
        steering(&{
            let mut keys = ButtonInput::default();
            keys.press(KeyCode::KeyW);
            keys
        })
    }

    fn unit_rules() -> WalkRules {
        WalkRules {
            scale: PeopleScale(1.0),
            ..WalkRules::trial()
        }
    }

    fn yard() -> SolidMesh {
        let p = Vec3::new;
        SolidMesh::new(&[
            [p(-5., 0., -5.), p(5., 0., 5.), p(5., 0., -5.)],
            [p(-5., 0., -5.), p(-5., 0., 5.), p(5., 0., 5.)],
            [p(-5., 0., -1.), p(5., 0., -1.), p(5., 5., -1.)],
            [p(-5., 0., -1.), p(5., 5., -1.), p(-5., 5., -1.)],
        ])
        .unwrap()
    }

    #[test]
    fn the_first_picture_moves() {
        for (rate, expected) in [(20., 0.070), (30., 0.047), (60., 0.023)] {
            let mut walker = Walker::default();
            walker.step(
                &yard(),
                level_way(forward(), 0., 1.4, 1. / rate),
                &unit_rules(),
                1. / rate,
            );
            assert!((walker.feet.z + expected).abs() < 0.001);
        }
    }

    #[test]
    fn many_small_pictures_lead_where_few_long_ones_do() {
        let slanting = Steering {
            right: 1.,
            ..forward()
        };
        let after_two_seconds = |rate: u16| {
            let seconds = 1. / f32::from(rate);
            let mut walker = Walker::default();
            for _ in 0..2 * rate {
                let way = level_way(slanting, 0., 1.4, seconds);
                walker.step(&yard(), way, &unit_rules(), seconds);
            }
            walker.feet
        };
        let slow = after_two_seconds(10);
        assert!(slow.x > 1.9 && slow.z < -0.69, "{slow}");
        for rate in [30, 200] {
            let feet = after_two_seconds(rate);
            assert!(feet.distance(slow) < 0.03, "{rate} pictures: {feet} {slow}");
        }
    }

    #[test]
    fn letting_go_stops_in_the_same_picture() {
        let mut keys = ButtonInput::default();
        keys.press(KeyCode::KeyW);
        let mut walker = Walker::default();
        let floor = yard();
        walker.step(
            &floor,
            level_way(steering(&keys), 0., 1.4, 0.05),
            &unit_rules(),
            0.05,
        );
        let feet = walker.feet;
        keys.release(KeyCode::KeyW);
        walker.step(
            &floor,
            level_way(steering(&keys), 0., 1.4, 0.05),
            &unit_rules(),
            0.05,
        );
        assert_eq!(walker.feet, feet);
    }

    #[test]
    fn turning_back_has_the_new_sign_at_once() {
        let mut keys = ButtonInput::default();
        keys.press(KeyCode::KeyS);
        assert_eq!(
            level_way(steering(&keys), 0., 1.4, 0.05),
            -level_way(forward(), 0., 1.4, 0.05)
        );
        keys.press(KeyCode::KeyW);
        assert_eq!(steering(&keys), Steering::default());
    }

    #[test]
    fn a_diagonal_is_as_fast_as_straight() {
        let diagonal = Steering {
            right: 1.,
            ..forward()
        };
        assert!((level_way(diagonal, 0., 1.4, 0.1).length() - 0.14).abs() < 1e-6);
    }

    #[test]
    fn forward_follows_the_view() {
        for (i, axis) in [Vec2::NEG_Y, Vec2::NEG_X, Vec2::Y, Vec2::X]
            .into_iter()
            .enumerate()
        {
            assert!(level_way(forward(), i as f32 * FRAC_PI_2, 4., 0.25).distance(axis) < 1e-6);
        }
    }

    #[test]
    fn against_a_wall_no_ground_is_walked() {
        let mut walker = Walker::default();
        let floor = yard();
        let rules = unit_rules();
        walker.step(&floor, Vec2::NEG_Y, &rules, 0.25);
        let stopped = walker.walked_m;
        for _ in 0..60 {
            walker.step(&floor, Vec2::NEG_Y * 0.03, &rules, 0.02);
        }
        assert!((walker.walked_m - stopped).abs() < 0.001);
    }

    #[test]
    fn one_picture_of_half_a_second_stays_before_the_wall() {
        let mut walker = Walker::default();
        let way = level_way(forward(), 0., 5., 0.5);
        assert_eq!(way.length(), 1.25);
        walker.step(&yard(), way, &unit_rules(), 0.5);
        assert!((walker.feet.z + 0.70).abs() < 0.01);
    }

    #[test]
    fn real_distance_and_turn_rate_do_not_depend_on_city_scale() {
        let rules = WalkRules::trial();
        assert_eq!(rules.scale.metres(1.), 3.);
        assert!((rules.body().height_m - 5.22).abs() < 1e-5);
        assert!((rules.limits().up_m - 1.05).abs() < 1e-5);
        let mut walker = Walker::default();
        walker.step(&yard(), Vec2::X * rules.scale.metres(0.07), &rules, 0.05);
        assert!((walker.walked_m - 0.07).abs() < 1e-5);
        assert!((walker.facing.to_degrees() + 36.).abs() < 0.01);
    }

    #[test]
    fn growth_needs_room_and_never_moves_the_feet() {
        let mut rules = WalkRules::trial();
        let feet = Vec3::new(0., 0., -0.05);
        let floor = yard();
        assert!(!rules.grow_into(rules.rescaled(1.), feet, &floor));
        assert_eq!(rules.scale.metres(1.), 3.);
        assert!(rules.grow_into(rules.rescaled(-1.), feet, &floor));
        assert_eq!(rules.scale.metres(1.), 2.75);
        assert!(rules.grow_into(rules.of_the_other_height(), Vec3::Z, &floor));
        assert_eq!(rules.height_m(), 2.30);
        assert!(rules.grow_into(rules.of_the_other_height(), Vec3::Z, &floor));
        assert_eq!(rules.height_m(), 1.74);
    }
}
