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
        let old = local.to_vec();
        // Reach from raised shoulders. Keep the pelvis away from the stone
        // so the knees have room to fold and the toes can press the face.
        local[0].translation += Vec3::new(0., 0.075, -0.063) * (assist / self.scale);
        local[1].rotation = (Quat::from_rotation_x(0.23 * assist) * local[1].rotation).normalize();
        local[rig.head].rotation =
            (Quat::from_rotation_x(-0.49 * assist) * local[rig.head].rotation).normalize();
        for (i, (arm, leg)) in rig.arms.into_iter().zip(rig.legs).enumerate() {
            let sign = if i == 0 { 1. } else { -1. };
            let wrist = Vec3::new(sign * reach.half_m, edge.y + reach.glove_m, edge.x - 0.045);
            let glove = Quat::from_rotation_x(-1.48) * self.joint(&self.bind, arm[2]).rotation;
            self.plant(local, arm, wrist, Vec3::new(0.36 * sign, -0.5, -1.), glove);
            let boot = self.joint(&self.bind, leg[2]);
            let stride = if i == 0 {
                0.24 + phase * 0.49
            } else {
                0.10 + phase * 0.28
            };
            let target = Vec3::new(sign * 0.14, stride, edge.x - 0.215);
            self.plant(
                local,
                leg,
                target,
                Vec3::new(sign, 0., 0.53),
                Quat::from_rotation_x(-0.28) * boot.rotation,
            );
            for joint in arm {
                local[joint].rotation = old[joint]
                    .rotation
                    .slerp(local[joint].rotation, weight)
                    .normalize();
            }
            let support = weight * (1. - ((phase - 0.30) / 0.22).clamp(0., 1.));
            for joint in leg {
                local[joint].rotation = old[joint]
                    .rotation
                    .slerp(local[joint].rotation, support)
                    .normalize();
            }
        }
    }
}
