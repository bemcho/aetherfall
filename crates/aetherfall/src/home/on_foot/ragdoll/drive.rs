//! Physical effort is always relative to a neighbouring bone. A held key can tuck a
//! leg or offer a palm in flight. Only an external impact can kick the whole player.
use avian3d::prelude::*;
use bevy::prelude::*;
use gt_ragdoll::{JointLimit, PartKind};

use super::{
    Launch, RULES,
    body::{Body, Skin},
};

#[derive(Clone, Copy)]
struct Segment {
    entity: Entity,
    mass: f32,
    parent: Option<usize>,
    rest: Quat,
    bone: usize,
    kind: PartKind,
    hinge: Option<Entity>,
}

pub(super) struct Drive {
    links: Vec<Segment>,
    duration: f32,
    incoming: Vec2,
}

fn share(bone: usize) -> f32 {
    // Anatomical mass budget. A longer sleeve or a bigger collision box should not
    // change the player's overall weight. Normalize before applying the fitted density.
    match bone {
        0 => 14.,
        1 => 32.,
        2 => 7.,
        3 | 6 => 2.7,
        4 | 7 => 1.6,
        5 | 8 => 0.6,
        9 | 12 => 14.,
        10 | 13 => 4.4,
        11 | 14 => 1.4,
        _ => unreachable!("a model root carries no mass"),
    }
}

impl Drive {
    pub fn start(
        world: &mut World,
        body: &Body,
        skin: &Skin,
        launch: Launch,
        previous: Option<&[Transform]>,
        dt: f32,
    ) -> Self {
        let model = body.rig.body();
        let sum: f32 = model.parts.iter().map(|p| share(p.bone)).sum();
        let weight = RULES.mass_kg;
        let mut hinges = world.query::<(Entity, &RevoluteJoint)>();
        let hinges: Vec<_> = hinges.iter(world).map(|(e, j)| (e, j.body2)).collect();
        let links: Vec<_> = body
            .bodies()
            .zip(&model.parts)
            .map(|(e, part)| {
                let mass = weight * share(part.bone) / sum;
                let shape = world.get::<Collider>(e).expect("physical part");
                let density = mass / shape.mass(1.);
                let props = shape.mass_properties(density);
                let inertia = AngularInertia::new_with_local_frame(
                    props.principal_angular_inertia * body.rig.rules().inertia_scale,
                    props.local_inertial_frame,
                );
                world.entity_mut(e).insert((
                    ColliderDensity(density),
                    inertia,
                    ConstantTorque::default(),
                ));
                let hinge = match part.limit {
                    JointLimit::Ball { .. } => None,
                    JointLimit::Hinge { .. } => hinges.iter().find(|h| h.1 == e).map(|h| h.0),
                };
                Segment {
                    entity: e,
                    mass,
                    parent: part.parent,
                    rest: skin.bind[part.bone].rotation,
                    bone: part.bone,
                    kind: part.kind,
                    hinge,
                }
            })
            .collect();

        let root = world.get::<Transform>(body.root).unwrap().rotation;
        if let Some(previous) = previous.filter(|_| (0.001..=0.10).contains(&dt)) {
            let old = skin.centres(model, previous);
            let new = skin.centres(model, &body.pose(world));
            let swing: Vec<_> = old
                .iter()
                .zip(new)
                .map(|(a, b)| (root * ((b - *a) / dt)).clamp_length_max(5.5))
                .collect();
            let drift = links
                .iter()
                .zip(&swing)
                .map(|(link, u)| *u * link.mass)
                .sum::<Vec3>()
                / weight;
            for (link, u) in links.iter().zip(swing) {
                world.get_mut::<LinearVelocity>(link.entity).unwrap().0 += u - drift;
            }
        }
        let incoming = root.inverse() * (launch.velocity + launch.shove / weight);
        let mut drive = Self {
            links,
            duration: 0.,
            incoming: incoming.xz().normalize_or_zero(),
        };
        if launch.shove != Vec3::ZERO {
            drive.shove(world, launch.shove);
        }
        drive
    }

    /// One external impulse at the upper trunk. Its line of action is above the centre
    /// of the chest, so the shoulders turn as well as travelling sideways.
    fn shove(&mut self, world: &mut World, impulse: Vec3) {
        let link = self.links[1];
        let q = world.get::<Rotation>(link.entity).unwrap().0;
        let inertia = world.get::<AngularInertia>(link.entity).unwrap();
        let frame = q * inertia.local_frame;
        let moment = (q * Vec3::Y * 0.16).cross(impulse);
        let spin = frame * ((frame.inverse() * moment) / inertia.principal);
        world.get_mut::<LinearVelocity>(link.entity).unwrap().0 += impulse / link.mass;
        world.get_mut::<AngularVelocity>(link.entity).unwrap().0 += spin;
    }

    /// Current support weights the choice of targets, not the centre velocity.
    pub fn step(&mut self, world: &mut World, intent: Vec3, supported: bool, seconds: f32) {
        self.duration += seconds;
        let pelvis = world.get::<Rotation>(self.links[0].entity).unwrap().0;
        let keys = (pelvis.inverse() * intent).xz();
        let toward = (self.incoming + keys * 0.8).clamp_length_max(1.);
        let protect = (1. - self.duration / RULES.brace_s).clamp(0., 1.);
        let effort = if supported {
            protect * 0.60
        } else {
            protect.max(0.35)
        };
        let mut torques = vec![Vec3::ZERO; self.links.len()];
        for (i, link) in self.links.iter().enumerate().skip(1) {
            let parent = link.parent.expect("not the pelvis");
            let above = self.links[parent].entity;
            let (pitch, roll, limit) = target(link, toward);
            if let Some(hinge) = link.hinge {
                let mut joint = world.get_mut::<RevoluteJoint>(hinge).unwrap();
                joint.motor = if effort > 0. {
                    AngularMotor::new(MotorModel::DEFAULT)
                        .with_target_position(pitch)
                        .with_max_torque(limit * effort)
                } else {
                    AngularMotor::new_disabled(MotorModel::DEFAULT)
                };
                continue;
            }
            if effort == 0. {
                continue;
            }
            let a = world.get::<Rotation>(above).unwrap().0;
            let b = world.get::<Rotation>(link.entity).unwrap().0;
            let desired = a * link.rest * Quat::from_euler(EulerRot::XZY, pitch, roll, 0.);
            let relative = world.get::<AngularVelocity>(link.entity).unwrap().0
                - world.get::<AngularVelocity>(above).unwrap().0;
            let error = (desired * b.inverse()).normalize().to_scaled_axis();
            let scale = limit / RULES.trunk_nm;
            let torque = ((error * RULES.stiffness - relative * RULES.damping) * scale)
                .clamp_length_max(limit)
                * effort;
            torques[i] += torque;
            torques[parent] -= torque;
        }
        for (link, torque) in self.links.iter().zip(torques) {
            world.get_mut::<ConstantTorque>(link.entity).unwrap().0 = torque;
        }
    }

    pub fn core_quiet(&self, world: &World) -> bool {
        self.links
            .iter()
            .filter(|l| matches!(l.kind, PartKind::Torso | PartKind::Head))
            .all(|l| {
                world
                    .get::<LinearVelocity>(l.entity)
                    .unwrap()
                    .0
                    .length_squared()
                    < 0.45_f32.powi(2)
                    && world
                        .get::<AngularVelocity>(l.entity)
                        .unwrap()
                        .0
                        .length_squared()
                        < 2.4_f32.powi(2)
            })
    }

    #[cfg(test)]
    pub fn momentum(&self, world: &World) -> Vec3 {
        self.links
            .iter()
            .map(|part| world.get::<LinearVelocity>(part.entity).unwrap().0 * part.mass)
            .sum()
    }
}

/// In m04's bind frame +Z is forward, +X left, with hanging arms and legs.
fn target(link: &Segment, toward: Vec2) -> (f32, f32, f32) {
    let side = if matches!(link.bone,3..=5|9..=11) {
        1.
    } else {
        -1.
    };
    let lead = (side * toward.x).max(0.);
    match link.bone {
        1 => (0.32 + toward.y * 0.14, -0.26 * toward.x, RULES.trunk_nm),
        2 => (0.42, 0.12 * toward.x, RULES.extremity_nm),
        3 | 6 => (
            -0.65 - 0.45 * toward.y,
            side * (0.32 + 0.65 * lead),
            RULES.limb_nm,
        ),
        4 | 7 => (-0.82 + 0.36 * lead, 0., RULES.limb_nm),
        9 | 12 => (-0.6 - 0.23 * lead, side * 0.10, RULES.trunk_nm),
        10 | 13 => (1.12 - 0.22 * lead, 0., RULES.limb_nm),
        _ => (0., 0., RULES.extremity_nm),
    }
}
