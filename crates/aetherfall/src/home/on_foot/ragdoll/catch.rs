//! A supported player has another option before fully giving way. A small shove
//! can be taken by the free foot or by the nearer hand against actual masonry.
use super::{Footing, RULES, Skin, WalkRules, Walker};
use bevy::prelude::*;

pub(super) enum Landing {
    Step(Vec2),
    Palm(Vec3),
    Fall,
}

/// Probe the next left and right plant, including the distance needed to
/// arrest horizontal travel. A tread a normal step above or below is valid.
/// A missing tile is still the walker's responsibility, never a new cliff.
pub(super) fn can_plant(
    walker: &Walker,
    solid: &impl Footing,
    rules: &WalkRules,
    at: Vec3,
) -> bool {
    let Some(stone) = solid.climbing_stone() else {
        return true;
    };
    let unit = rules.scale.metres(1.);
    let limits = rules.limits();
    let forward = walker
        .velocity_m_s
        .normalize_or(super::super::walker::direction_of(walker.facing));
    let catch = (walker.velocity_m_s.length() * 0.10).min(RULES.catch_m);
    let centre = at + (forward * catch * unit).extend(0.).xzy();
    let across = (forward.perp() * 0.10 * unit).extend(0.).xzy();
    [centre - across, centre + across].into_iter().any(|point| {
        !stone.knows(point)
            || stone
                .floor(point, limits.up_m, limits.down_m)
                .is_some_and(|(y, n)| {
                    n.y >= limits.steepest_rad.cos()
                        && !stone.is_in_deep_water(point.with_y(y), limits)
                })
    })
}

/// For a sideways perturbation, how far the next foothold needs to be from the
/// current one. Use the extra sideways speed, not the forward speed of a healthy gait.
pub(super) fn landing(
    w: &Walker,
    solid: &impl Footing,
    rules: &WalkRules,
    impulse: Vec2,
) -> Landing {
    let push = impulse / RULES.mass_kg;
    let offset = push * (0.926 / rules.jump.gravity_m_s2()).sqrt();
    if offset.length() > RULES.catch_m {
        return Landing::Fall;
    }
    let Some(stone) = solid.climbing_stone() else {
        return Landing::Fall;
    };
    let unit = rules.scale.metres(1.);
    let side = push.normalize_or_zero().extend(0.).xzy();
    let shoulder = w.feet + Vec3::Y * (1.28 * unit);
    let far = shoulder + side * (0.69 * unit);
    let wall = stone.ball_way(shoulder, far, 0.055 * unit);
    if (0.28..0.98).contains(&wall) {
        return Landing::Palm(shoulder.lerp(far, wall));
    }
    let stride = offset * unit;
    let step = solid.step(w.feet, stride, rules.body(), rules.limits());
    // Require a genuine tread directly under the plant. A round character capsule
    // can bridge a slot much too wide to bear the point of a boot.
    let supported = stone
        .floor(step.feet, 0.04 * unit, 0.05 * unit)
        .is_some_and(|(_, n)| n.y >= rules.limits().steepest_rad.cos());
    if !supported
        || step.blocked
        || (step.feet.xz() - w.feet.xz()).distance(stride) > 0.01 * unit
        || solid.is_in_deep_water(step.feet, rules.limits())
    {
        Landing::Fall
    } else {
        Landing::Step(offset)
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Brace {
    pub at: Vec3,
    pub age: f32,
}

impl Skin {
    /// Locate the wrist with the elbow kept to its own side. Both arm bones
    /// turn in their own parent frames so this also fits the Roadside bind axes.
    pub(super) fn reach(&self, local: &mut [Transform], point: Vec3, weight: f32) {
        let [arm, forearm, hand] = self.layout().arms[usize::from(point.x <= 0.)];
        let frame = self.joint(local, arm);
        let to = (point - frame.translation) / self.scale;
        let length = to.length();
        let a = local[forearm].translation;
        let b = local[hand].translation;
        let upper = a.length();
        let lower = b.length();
        let wrist = length - 0.045 / self.scale;
        if wrist <= (upper - lower).abs() || wrist > upper + lower || length < 0.001 {
            return;
        }
        let toward = to / length;
        let across = (upper * upper + wrist * wrist - lower * lower) / (2. * wrist);
        let away = (upper * upper - across * across).max(0.).sqrt();
        let pole = (Vec3::NEG_Y - 0.4 * Vec3::Z)
            .reject_from_normalized(toward)
            .normalize_or_zero();
        let elbow = toward * across + pole * away;
        let elbow_axis = frame.rotation * a;
        let turn = Quat::from_rotation_arc(elbow_axis.normalize(), elbow.normalize());
        let target = turn * frame.rotation;
        let next = local[arm].rotation * frame.rotation.inverse() * target;
        let hand_axis = target.inverse() * (toward * wrist - elbow);
        let lower_turn = Quat::from_rotation_arc(
            (local[forearm].rotation * b).normalize(),
            hand_axis.normalize(),
        );
        let flex = lower_turn * local[forearm].rotation;
        local[arm].rotation = local[arm].rotation.slerp(next.normalize(), weight);
        local[forearm].rotation = local[forearm].rotation.slerp(flex.normalize(), weight);
    }
}
