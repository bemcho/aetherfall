//! A runner plants a leading heel, carries the chest over it and brings
//! the trailing foot forward. The same limited stride still meets the scene.
use super::{Balance, ContactPhase, RULES, Skin, WalkRules, direction_of, smooth};
use bevy::prelude::*;

#[derive(Clone, Copy, Debug)]
pub(super) struct Stop {
    along: Vec2,
    strength: f32,
    duration: f32,
    age: f32,
    remaining: f32,
}

impl Balance {
    /// A kick away from a wall ends in a backward step. Residual speed
    /// alone should not turn the player around. Steering clears the stop.
    pub(in super::super) fn braking_backwards(&self, yaw: f32) -> bool {
        self.brake
            .is_some_and(|stop| stop.along.dot(direction_of(yaw)) < 0.)
    }

    pub(in super::super) fn braking_stride(
        &mut self,
        velocity: Vec2,
        wanted: Vec2,
        rules: &WalkRules,
        seconds: f32,
    ) -> Option<(Vec2, Vec2)> {
        if wanted != Vec2::ZERO || !self.ready {
            self.brake = None;
            return None;
        }
        let speed = velocity.length();
        let deceleration = RULES.brake_m_s2;
        if self.brake.is_none() && speed > rules.walk_m_s * 1.5 {
            self.brake = Some(Stop {
                along: velocity / speed,
                strength: ((speed - rules.walk_m_s) / (rules.run_m_s - rules.walk_m_s))
                    .clamp(0., 1.),
                duration: speed / deceleration,
                age: 0.,
                remaining: 0.,
            });
        }
        let stop = self.brake.as_mut()?;
        stop.age += seconds;
        if stop.age > stop.duration + 0.38 {
            self.brake = None;
            return None;
        }
        // Integrate to the actual stop, including when it lands mid-frame.
        let dt = (speed / deceleration).min(seconds);
        let next = velocity.move_towards(Vec2::ZERO, deceleration * seconds);
        stop.remaining = next.length_squared() / (2. * deceleration);
        Some((next, (velocity + next) * (0.5 * dt)))
    }
}

impl Skin {
    pub(super) fn stance(
        &self,
        local: &mut [Transform],
        balance: &mut Balance,
        yaw: f32,
        phase: ContactPhase,
    ) {
        let legs = self.layout().legs;
        let ankles = legs.map(|leg| self.joint(local, leg[2]));
        // While the jump clip is still visible, keep its bend plane.
        // Pointing both knees straight ahead on the first grounded
        // picture can move a bent knee sideways faster than the ankle.
        let knees = legs.map(|leg| {
            if phase.jump <= 0. {
                return Vec3::Z;
            }
            let pole = self.knee_pole(local, leg);
            let flex = smooth(pole.z / 0.06);
            Vec3::Z.lerp(pole.normalize_or_zero(), smooth(phase.jump) * flex)
        });
        let mut load = *balance;
        let mut settle = smooth(phase.idle * 1.6);
        let mut plant = 0.;
        let mut lead_z = 0.;
        let mut back_z = 0.;
        let mut passing = 0.;
        let backwards = balance.braking_backwards(yaw);
        if let Some(stop) = balance.brake {
            let time = stop.age;
            let weight = smooth(time / (stop.duration * 0.68))
                * (1. - smooth((time - stop.duration + 0.04) / 0.33))
                * stop.strength;
            // Keep the response after controller speed reaches zero. The head
            // trails the trunk, and the arms swing through on the release.
            load.lower_m = (load.lower_m + weight * RULES.brake_sink_m).min(RULES.max_squat_m);
            load.lean += stop.along * (weight * 0.25);
            let close = smooth((time - stop.duration - 0.02) / 0.27);
            plant = smooth(time / (stop.duration * 0.58)) * (1. - close) * stop.strength;
            let sign = if backwards { -1. } else { 1. };
            lead_z = sign * (RULES.brace_step_m + stop.remaining.min(0.27));
            back_z = -sign * RULES.brace_step_m;
            passing = 0.075 * (std::f32::consts::PI * close).sin() * stop.strength;
            settle = settle.max(plant);
        } else {
            balance.lead_foot = usize::from(ankles[1].translation.z > ankles[0].translation.z);
        }
        self.loading(local, load, yaw);
        if settle <= 0. && phase.jump <= 0. {
            return;
        }
        let lead = if backwards {
            1 - balance.lead_foot
        } else {
            balance.lead_foot
        };
        for (i, (leg, ankle)) in legs.into_iter().zip(ankles).enumerate() {
            let rest = self.joint(&self.bind, leg[2]);
            let ahead = i == lead;
            let side = if i == 0 { 1. } else { -1. };
            let mut goal = ankle.translation;
            goal.x = goal.x.lerp(side * RULES.idle_foot_spacing_m * 0.5, settle);
            goal.z = goal.z.lerp(if ahead { lead_z } else { back_z }, plant);
            goal.y = goal.y.lerp(rest.translation.y, plant) + if ahead { 0. } else { passing };
            self.plant(
                local,
                leg,
                goal,
                knees[i],
                ankle.rotation.slerp(rest.rotation, plant),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn run_out_depends_on_speed_not_the_number_of_updates() {
        let rules = WalkRules::in_metres();
        for rate in [20, 60, 144] {
            let mut b = Balance {
                ready: true,
                ..default()
            };
            let mut v = Vec2::NEG_Y * rules.run_m_s;
            let mut travel = Vec2::ZERO;
            for _ in 0..rate {
                if let Some((next, delta)) =
                    b.braking_stride(v, Vec2::ZERO, &rules, 1. / rate as f32)
                {
                    v = next;
                    travel += delta;
                }
            }
            assert_eq!(v, Vec2::ZERO);
            let expected = rules.run_m_s.powi(2) / (2. * RULES.brake_m_s2);
            assert!((travel.y + expected).abs() < 0.0001);
            assert!(b.brake.is_none());
        }
    }
}
