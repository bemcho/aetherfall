//! Pin the palms in the lip's world frame and fold the feet away from the
//! face while the arms take load. Both the detector and pose use this fit.
use super::{super::climb::ArmReach, Skin, smooth};
use bevy::prelude::*;

/// Take the ankle up the face, then over the lip. The clip alone
/// crosses the corner diagonally. A hard clamp releases it in one frame.
fn over_lip(at: Vec3, edge: Vec2, phase: f32) -> Vec3 {
    let toe = edge.x - 0.235;
    let high = at.y - edge.y;
    let near = smooth((at.z - toe + 0.15) / 0.15);
    let lift = smooth((high + 0.38) / 0.36) * near;
    let over = smooth((high + 0.055) / 0.22);
    let mut goal = at;
    goal.y = at.y.lerp(at.y.max(edge.y + 0.175), lift);
    goal.z = at.z.min(toe).lerp(at.z, over);
    let carrying = smooth(phase / 0.2) * (1. - smooth((phase - 0.50) / 0.11));
    at.lerp(goal, carrying)
}

/// A two-link reach fixes the elbow and wrist but leaves the roll around
/// each bone unconstrained. Reaching overhead from an arm at the side
/// can otherwise spin the sleeve almost half a turn.
/// Align the elbow's bend plane with its own bind frame on both links.
fn follow_elbow(
    bind: &[Transform],
    pose: &mut [Transform],
    [upper, elbow, hand]: [usize; 3],
    weight: f32,
) {
    let planes = |p: &[Transform]| {
        let joint = p[elbow];
        let normal = joint
            .translation
            .cross(joint.rotation * p[hand].translation);
        let n = normal.try_normalize()?;
        Some([n, joint.rotation.inverse() * n])
    };
    let (Some(rest), Some(current)) = (planes(bind), planes(pose)) else {
        return;
    };
    // The wrist weight already eases to zero. Keep the elbow aligned
    // longer as the hand comes down, especially on a short drop where
    // the landing clip is changing the shoulder at the same time.
    let alignment = smooth(weight.sqrt());
    let turn = |child: usize, link: usize| {
        let axis = pose[child].translation.normalize();
        let (a, b) = (rest[link], current[link]);
        let angle = axis.dot(a.cross(b)).atan2(a.dot(b));
        Quat::from_axis_angle(axis, alignment * angle)
    };
    let (arm_roll, forearm_roll) = (turn(elbow, 0), turn(hand, 1));
    // Undo each roll in the child. Both joint positions and the glove's
    // orientation are unchanged, including at a partial grip.
    pose[upper].rotation = (pose[upper].rotation * arm_roll).normalize();
    pose[elbow].rotation = (arm_roll.inverse() * pose[elbow].rotation * forearm_roll).normalize();
    pose[hand].rotation = (forearm_roll.inverse() * pose[hand].rotation).normalize();
}

/// The lip in actor metres. The face is forward and up from the feet.
/// Each hand has its own lateral, vertical and forward target, +x first.
#[derive(Clone, Copy, Debug)]
pub(in super::super) struct Lips {
    pub edge: Vec2,
    pub crouch_m: f32,
    pub hands: [Vec3; 2],
}

impl Skin {
    pub(in super::super) fn arm_reach(&self) -> ArmReach {
        let shoulders = self.layout().arms.map(|arm| {
            let p = arm.map(|i| self.joint(&self.bind, i).translation);
            (p[0], p[0].distance(p[1]) + p[1].distance(p[2]))
        });
        ArmReach {
            shoulder_m: shoulders[0].0.y.min(shoulders[1].0.y),
            half_m: (shoulders[0].0.x - shoulders[1].0.x).abs() * 0.5,
            length_m: shoulders[0].1.min(shoulders[1].1),
            glove_m: if self.roadside { 0.067 } else { 0.034 },
        }
    }

    /// Fold the forearm in front of the chest on the side of a jamb.
    /// Keep the clip's shoulder, wrist angle and leg motion. As the hand
    /// comes in, lower the elbow instead of pushing it out sideways.
    pub(in super::super) fn tuck_arms(
        &self,
        pose: &mut [Transform],
        sides: [bool; 2],
        weight: f32,
    ) {
        if weight <= 0. {
            return;
        }
        for (i, arm) in self.layout().arms.into_iter().enumerate() {
            if !sides[i] {
                continue;
            }
            let [shoulder, elbow, wrist] = arm.map(|j| self.joint(pose, j));
            let origin = shoulder.translation;
            let side = if i == 0 { 1. } else { -1. };
            let guard = Vec3::new(side * 0.17, origin.y - 0.13, origin.z + 0.31);
            let goal = wrist.translation.lerp(guard, weight);
            let bend = elbow.translation - origin;
            let pole = bend.lerp(Vec3::NEG_Y * bend.length(), weight);
            self.plant(pose, arm, goal, pole, wrist.rotation);
        }
    }

    pub(in super::super) fn hold_lip(
        &self,
        local: &mut [Transform],
        lips: Lips,
        weight: f32,
        phase: f32,
    ) {
        let edge = lips.edge;
        let reach = self.arm_reach();
        let rig = self.layout();
        let assist = (1. - (phase / 0.48).clamp(0., 1.)) * weight;
        // Reach from raised shoulders. Keep the pelvis away from the stone
        // so the knees have room to fold and the toes can press the face.
        local[0].translation +=
            Vec3::new(0., 0.075 - lips.crouch_m, -0.063) * (assist / self.scale);
        local[1].rotation = (Quat::from_rotation_x(0.23 * assist) * local[1].rotation).normalize();
        local[rig.head].rotation =
            (Quat::from_rotation_x(-0.49 * assist) * local[rig.head].rotation).normalize();
        for (i, (arm, leg)) in rig.arms.into_iter().zip(rig.legs).enumerate() {
            let sign = if i == 0 { 1. } else { -1. };
            let lip = lips.hands[i];
            let wrist = Vec3::new(lip.x, lip.y + reach.glove_m, lip.z - 0.045);
            self.grip_hand(local, arm, wrist, sign, weight, phase);
            let boot = self.joint(&self.bind, leg[2]);
            let stride = if i == 0 {
                0.24 + phase * 0.49
            } else {
                0.10 + phase * 0.28
            };
            let target = Vec3::new(sign * 0.14, stride, edge.x - 0.215);
            let old = leg.map(|j| local[j].rotation);
            self.plant(
                local,
                leg,
                target,
                Vec3::new(sign, 0., 0.53),
                Quat::from_rotation_x(-0.28) * boot.rotation,
            );
            let support = weight * (1. - ((phase - 0.30) / 0.22).clamp(0., 1.));
            for (j, from) in leg.into_iter().zip(old) {
                local[j].rotation = from.slerp(local[j].rotation, support).normalize();
            }
            if phase > 0. {
                let foot = self.joint(local, leg[2]);
                let goal = over_lip(foot.translation, edge, phase);
                if goal.distance_squared(foot.translation) > 1e-8 {
                    let pole = self.knee_pole(local, leg);
                    self.plant(local, leg, goal, pole, foot.rotation);
                }
            }
        }
    }

    fn grip_hand(
        &self,
        local: &mut [Transform],
        arm: [usize; 3],
        wrist: Vec3,
        sign: f32,
        weight: f32,
        phase: f32,
    ) {
        let old = arm.map(|i| local[i].rotation);
        let before = self.joint(local, arm[2]);
        let glove = Quat::from_rotation_x(-1.48) * self.joint(&self.bind, arm[2]).rotation;
        let mut goal = before.translation.lerp(wrist, weight);
        let mut turn = weight;
        if phase == 0. {
            // A straight line from belt to lip passes close to the
            // shoulder and flips the elbow as the wrist passes it.
            // Swing outside the shoulder, flatten the palm and only
            // then reach across. Reverse this arc on release.
            let outside = 4. * weight * (1. - weight);
            goal.x += sign * 0.215 * outside;
            goal.y = before.translation.y.lerp(wrist.y, (weight / 0.82).min(1.)) + 0.045 * outside;
            goal.z = goal.z.min(wrist.z - 0.17 * smooth((1. - weight) / 0.22));
            turn = (weight / 0.77).min(1.);
        }
        let aim = before.rotation.slerp(glove, turn).normalize();
        self.plant(local, arm, goal, Vec3::new(0.55 * sign, -0.5, -1.), aim);
        // Ease the elbow pole in and out at the free end of the reach.
        let blend = (weight * 5.).min(1.);
        for (j, from) in arm.into_iter().zip(old) {
            local[j].rotation = from.slerp(local[j].rotation, blend).normalize();
        }
        follow_elbow(&self.bind, local, arm, weight);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn elbow_roll_preserves_the_grip_through_the_whole_reach() {
        let bind = [
            Transform::IDENTITY,
            Transform::from_xyz(0., -0.31, 0.),
            Transform::from_xyz(0., -0.25, 0.11),
        ];
        let mut wound = bind;
        wound[0].rotation = Quat::from_rotation_y(2.15);
        wound[1].rotation = wound[0].rotation.inverse() * Quat::from_rotation_x(-0.74);
        wound[2].rotation = Quat::from_rotation_x(-1.28);
        let elbow = wound[0] * wound[1];
        let palm = elbow * wound[2];
        for weight in [0., 0.35, 0.80, 1.] {
            let mut shown = wound;
            follow_elbow(&bind, &mut shown, [0, 1, 2], weight);
            let held = shown[0] * shown[1];
            let after = held * shown[2];
            assert!(held.translation.distance(elbow.translation) < 1e-5);
            assert!(after.translation.distance(palm.translation) < 1e-5);
            assert!(after.rotation.dot(palm.rotation).abs() > 0.99999);
            if weight == 1. {
                assert!(shown[0].rotation.dot(bind[0].rotation).abs() > 0.99999);
            }
        }
        let mut straight = bind;
        straight[2].translation.z = 0.;
        let before = straight;
        follow_elbow(&bind, &mut straight, [0, 1, 2], 1.);
        assert_eq!(straight, before);
    }
}
