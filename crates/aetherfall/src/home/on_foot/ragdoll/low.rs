//! Low poses in the player's frame. The hands take turns carrying weight,
//! with the knees a quarter-cycle out of phase and the toes trailing on stone.
use super::super::figure::CRAWL_CYCLE_M;
use super::{ContactPhase, Skin, Stone, smooth};
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, TAU};

fn swing(phase: f32) -> f32 {
    if phase < 0.5 {
        0.
    } else {
        (TAU * (phase - 0.5)).sin().powi(2)
    }
}

/// During stance the palm travels back by exactly the path travelled
/// by the walker. Bring it forward again only when it is off the ground.
fn palm_z(t: f32) -> f32 {
    let start = 0.885;
    if t < 0.5 {
        start - t * CRAWL_CYCLE_M
    } else {
        start - 0.5 * CRAWL_CYCLE_M * (1. - smooth(2. * t - 1.))
    }
}

struct Floor<'a> {
    stone: &'a Stone,
    actor: Transform,
}

impl Floor<'_> {
    fn height(&self, p: Vec3) -> f32 {
        let unit = self.actor.scale.x;
        let base = self.actor.transform_point(p.with_y(0.));
        let up = self.actor.rotation * Vec3::Y;
        let Some((y, n)) = self.stone.floor(base, 0.28 * unit, 0.36 * unit) else {
            return 0.;
        };
        if n.y < 0.65 {
            return 0.;
        }
        (y - base.y) / (unit * up.y.max(0.5))
    }

    /// Keep a full-length link when fitting its end to a particular tread.
    fn joint(&self, from: Vec3, axis: Vec3, length: f32, above: f32) -> Vec3 {
        let mut to = from + axis * length;
        for _ in 0..2 {
            let dy = (self.height(to) + above - from.y).clamp(-length, length);
            to = from + Vec3::Y * dy + axis * (length * length - dy * dy).max(0.).sqrt();
        }
        to
    }
}

impl Skin {
    /// Hold a low centre while the squat walk's alternating contacts
    /// take the hips gently from one supporting foot to the other.
    pub(super) fn squat(&self, pose: &mut [Transform], phase: ContactPhase) {
        let weight = phase.crouch;
        if weight <= 0.001 {
            return;
        }
        let rig = self.layout();
        let soles = rig.legs.map(|leg| self.joint(pose, leg[2]));
        let across = 0.028 * phase.moving * (TAU * (phase.phase - 0.25)).cos() * weight;
        pose[0].translation.x += across / self.scale;
        for (i, (leg, foot)) in rig.legs.into_iter().zip(soles).enumerate() {
            let side = if i == 0 { 1. } else { -1. };
            let goal = foot
                .translation
                .with_x(foot.translation.x.lerp(0.127 * side, weight));
            let original = leg.map(|k| pose[k].rotation);
            self.plant(
                pose,
                leg,
                goal,
                Vec3::new(side * 0.14, 0., 1.),
                foot.rotation,
            );
            if weight < 1. {
                for (idx, rotation) in leg.into_iter().zip(original) {
                    pose[idx].rotation = rotation.slerp(pose[idx].rotation, weight).normalize();
                }
            }
        }
    }

    /// The standing and crawling clips have different heel heights.
    /// Roll onto the toes continuously, then plant each sole on the stone.
    pub(super) fn kneel(
        &self,
        pose: &mut [Transform],
        prone: f32,
        actor: Transform,
        stone: &Stone,
    ) {
        let floor = Floor { stone, actor };
        for leg in self.layout().legs {
            let [thigh, shin, boot] = leg;
            let rest = self.joint(&self.bind, boot);
            let foot = self.joint(pose, boot);
            let roll = 1.25 * smooth(prone * 1.65);
            let rotation = Quat::from_rotation_x(roll) * rest.rotation;
            // Keep the outside of the toe just above the tread, including
            // the part of the arc where it is lower than in either clip.
            let toe = if self.roadside { 0.201 } else { 0.184 };
            let sole = rest.translation.y * roll.cos() + toe * roll.sin();
            let at = foot.translation;
            let target = at.with_y(at.y.max(floor.height(at) + sole));
            let pole = self.knee_pole(pose, leg);
            let forward = if pole.z > 0.015 { pole } else { Vec3::Z };
            self.plant(pose, leg, target, forward, rotation);

            // Once the knee bears weight, it becomes the pivot. Slide the
            // boot back along the tread without shortening either link.
            let knee = self.joint(pose, shin).translation;
            if knee.y >= floor.height(knee) + 0.111 {
                continue;
            }
            let hip = self.joint(pose, thigh).translation;
            let direction = (knee - hip).with_y(0.).normalize_or(Vec3::NEG_Z);
            let held = floor.joint(hip, direction, hip.distance(knee), 0.111);
            let back = (target - knee).with_y(0.).normalize_or(Vec3::NEG_Z);
            let heel = floor.joint(
                held,
                back,
                knee.distance(self.joint(pose, boot).translation),
                sole,
            );
            let axis = (heel - hip).normalize_or_zero();
            let bend = held - hip;
            self.plant(pose, leg, heel, bend - axis * bend.dot(axis), rotation);
        }
    }

    pub(super) fn crawl(
        &self,
        pose: &mut [Transform],
        phase: ContactPhase,
        actor: Transform,
        stone: &Stone,
    ) {
        let down = smooth((phase.prone - 0.40) / 0.60);
        if down <= 0. {
            return;
        }
        let floor = Floor { stone, actor };
        let rig = self.layout();
        // Heights include the glove, knee pad and toe, measured on the
        // actual two skins with their different rest orientations.
        let (palm, knee, toe) = if self.roadside {
            ([0.068, 0.068], [0.111, 0.111], [0.238, 0.238])
        } else {
            // The compact knee pads cross-fade into the opposite thigh's
            // cloth. The loaded centres sit lower than the bind outline.
            ([0.030, 0.038], [0.113, 0.110], [0.209, 0.199])
        };
        let walk = phase.moving;
        for side in 0..2 {
            let sign = if side == 0 { 1. } else { -1. };
            let hand_phase = (phase.phase + 0.5 * side as f32).fract();
            let knee_phase = (hand_phase + 0.25).fract();
            let arm = rig.arms[side];
            let leg = rig.legs[side];
            let old_arm = arm.map(|i| pose[i].rotation);
            let old_leg = leg.map(|i| pose[i].rotation);

            let mut wrist = Vec3::new(sign * 0.242, 0., 0.80_f32.lerp(palm_z(hand_phase), walk));
            wrist.y = floor.height(wrist) + palm[side] + swing(hand_phase) * 0.103 * walk;
            let rest = self.joint(&self.bind, arm[2]);
            let glove = Quat::from_rotation_x(-1.43) * rest.rotation;
            self.plant(pose, arm, wrist, Vec3::new(sign, 0.12, -0.52), glove);

            let [thigh, shin, boot] = leg;
            let hip = self.joint(pose, thigh).translation;
            let open = 0.37 + 0.32 * walk * (TAU * knee_phase).cos();
            let aim = Vec3::new(sign * open.sin(), 0., -open.cos());
            let knee_lift = if self.roadside { 0.088 } else { 0.070 };
            let bend = floor.joint(
                hip,
                aim,
                pose[shin].translation.length() * self.scale,
                knee[side] + swing(knee_phase) * knee_lift * walk,
            );
            // The compact rig can bear on both knees at once. Roll off
            // one toe while both hands plant. Transfer the load to the
            // other toe during the reach, leaving the last one up at rest.
            let relax = if self.roadside {
                if side == 0 {
                    // Start rolling off before the reaching palm and
                    // the opposite knee can settle on the same tick.
                    0.052 * (1. - smooth((walk - 0.20) / 0.30))
                } else {
                    0.
                }
            } else {
                let turn = (TAU * hand_phase).cos();
                let at_rest = f32::from(turn > 0.);
                0.052 * at_rest.lerp(smooth(turn / 0.60), walk)
            };
            let back = Vec3::new(-sign * 0.11, 0., -1.).normalize();
            let ankle = floor.joint(
                bend,
                back,
                pose[boot].translation.length() * self.scale,
                toe[side] + relax,
            );

            for (bone, child, direction) in [(thigh, shin, bend - hip), (shin, boot, ankle - bend)]
            {
                let base = Quat::from_rotation_x(FRAC_PI_2) * self.joint(&self.bind, bone).rotation;
                let axis = base * pose[child].translation;
                let align = Quat::from_rotation_arc(axis.normalize(), direction.normalize());
                self.face(pose, bone, align * base);
            }
            self.face(
                pose,
                boot,
                Quat::from_rotation_x(1.25) * self.joint(&self.bind, boot).rotation,
            );
            if down < 1. {
                for (ids, before) in [(arm, old_arm), (leg, old_leg)] {
                    for (i, from) in ids.into_iter().zip(before) {
                        pose[i].rotation = from.slerp(pose[i].rotation, down).normalize();
                    }
                }
            }
        }
    }
}
