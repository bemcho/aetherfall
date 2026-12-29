//! Pin the palms in the lip's world frame and fold the feet away from the
//! face while the arms take load. Both the detector and pose use this fit.
use super::{super::climb::ArmReach, Skin};
use bevy::prelude::*;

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

    /// Unload in the same frame used by the catch. Taking the air clip
    /// directly would put the wrists back at belt height in one picture.
    pub(super) fn withdraw(&self, local: &mut [Transform], lip: Vec2, held: f32, seconds: f32) {
        let t = (seconds / 0.235).clamp(0., 1.);
        let weight = held * (1. - t * t * (3. - 2. * t));
        if weight > 0. {
            self.hold_lip(local, lip, weight, 0.);
        }
    }

    pub(in super::super) fn hold_lip(
        &self,
        local: &mut [Transform],
        edge: Vec2,
        weight: f32,
        phase: f32,
    ) {
        let reach = self.arm_reach();
        let rig = self.layout();
        let assist = (1. - (phase / 0.48).clamp(0., 1.)) * weight;
        // Reach from raised shoulders. Keep the pelvis away from the stone
        // so the knees have room to fold and the toes can press the face.
        local[0].translation += Vec3::new(0., 0.075, -0.063) * (assist / self.scale);
        local[1].rotation = (Quat::from_rotation_x(0.23 * assist) * local[1].rotation).normalize();
        local[rig.head].rotation =
            (Quat::from_rotation_x(-0.49 * assist) * local[rig.head].rotation).normalize();
        for (i, (arm, leg)) in rig.arms.into_iter().zip(rig.legs).enumerate() {
            let sign = if i == 0 { 1. } else { -1. };
            let wrist = Vec3::new(sign * reach.half_m, edge.y + reach.glove_m, edge.x - 0.045);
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
            // Let the heel rise past the corner before the knee drives
            // forward. Joint blending alone cuts diagonally through it.
            let foot = self.joint(local, leg[2]);
            let tip = edge.x - 0.235;
            if phase > 0. && foot.translation.y < edge.y + 0.15 && foot.translation.z > tip {
                let pole = self.knee_pole(local, leg);
                self.plant(
                    local,
                    leg,
                    foot.translation.with_z(tip),
                    pole,
                    foot.rotation,
                );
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
        // Keep the glove on the near side until the palm is over the lip.
        // On release the same arc takes the fingers out before lowering.
        if phase == 0. {
            let clear = ((wrist.y - goal.y) / 0.13).clamp(0., 1.);
            goal.z = goal.z.min(wrist.z - clear * 0.15);
        }
        let aim = before.rotation.slerp(glove, weight).normalize();
        self.plant(local, arm, goal, Vec3::new(0.55 * sign, -0.5, -1.), aim);
        // Ease the elbow pole in and out at the free end of the reach.
        let blend = (weight * 5.).min(1.);
        for (j, from) in arm.into_iter().zip(old) {
            local[j].rotation = from.slerp(local[j].rotation, blend).normalize();
        }
    }
}
