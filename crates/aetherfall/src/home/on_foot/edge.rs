//! The edge of the walking square brakes a runner. It goes once the whole city can be walked.

use bevy::prelude::*;

use super::{
    gate,
    solid::Square,
    walker::{ANY_VELOCITY, WalkRules},
};

/// The velocities, in real metres a second, that somebody at `feet` may have: towards a side of
/// the square no more than what `slow_down_m_s2` still brakes on the way left to it, though never
/// less than the walk's pace. In the house and through its open gate the square has no side.
pub(super) fn velocities_before_the_edge(
    feet: Vec3,
    square: &Square,
    gate_is_open: bool,
    rules: &WalkRules,
) -> Rect {
    if square.is_indoors(feet) {
        return ANY_VELOCITY;
    }
    let fastest = |to_the_side: f32| {
        let left_m = rules
            .scale
            .real(to_the_side - rules.body().radius_m)
            .max(0.);
        (2. * rules.slow_down_m_s2 * left_m)
            .sqrt()
            .max(rules.walk_m_s)
    };
    let (at, sides) = (feet.xz(), square.bounds);
    let [west, east] = gate::GATEWAY.vertices;
    let north = if gate_is_open && (west.x..=east.x).contains(&at.x) {
        ANY_VELOCITY.min.y
    } else {
        -fastest(at.y - sides.min.y)
    };
    Rect {
        min: Vec2::new(-fastest(at.x - sides.min.x), north),
        max: Vec2::new(fastest(sides.max.x - at.x), fastest(sides.max.y - at.y)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::on_foot::walker::{PeopleScale, Steering, Walker};

    fn unit_rules() -> WalkRules {
        WalkRules {
            scale: PeopleScale::of(1.0),
            ..WalkRules::trial()
        }
    }

    fn square(sides: Rect) -> Square {
        Square {
            bounds: sides,
            ..Square::flat(Vec3::ZERO)
        }
    }

    #[test]
    fn a_runner_comes_to_the_side_of_the_square_at_the_walks_pace() {
        let (rules, picture) = (unit_rules(), 1. / 60.);
        let square = square(Rect::new(-5., -5., 5., 5.));
        let right = Steering {
            right: 1.,
            runs: true,
            ..default()
        };
        let mut walker = Walker::default();
        let (mut fastest, mut last) = (0_f32, 0_f32);
        while walker.feet.x < square.bounds.max.x - 0.3 {
            let allowed = velocities_before_the_edge(walker.feet, &square, false, &rules);
            let way = walker.pace(right, 0., allowed, &rules, picture);
            walker.feet += Vec3::new(way.x, 0., way.y);
            let speed = walker.velocity_m_s.length();
            assert!(last - speed < 0.5, "it brakes softly: {last} to {speed}");
            (fastest, last) = (fastest.max(speed), speed);
        }
        assert_eq!(fastest, 4.5);
        assert!((last - 1.4).abs() < 0.01, "{last}");
    }

    #[test]
    fn along_the_side_the_run_goes_on_and_inwards_nothing_holds_it() {
        let square = square(Rect::new(-5., -5., 5., 5.));
        let at = Vec3::new(4.7, 0., 0.);
        let allowed = velocities_before_the_edge(at, &square, false, &unit_rules());
        let held = |velocity: Vec2| velocity.clamp(allowed.min, allowed.max);
        assert_eq!(held(Vec2::new(4.5, -4.5)), Vec2::new(1.4, -4.5));
        assert_eq!(held(Vec2::new(-4.5, 4.5)), Vec2::new(-4.5, 4.5));
    }

    #[test]
    fn the_open_gate_is_no_side_of_the_square() {
        let square = square(Rect::new(-90., -9.2, 90., 90.));
        let north = |x, gate_is_open| {
            let at = Vec3::new(x, 0., -8.9);
            velocities_before_the_edge(at, &square, gate_is_open, &unit_rules())
                .min
                .y
        };
        assert_eq!(north(2., false), -1.4);
        assert_eq!(north(-20., true), -1.4);
        assert!(north(2., true) < -4.5);
    }
}
