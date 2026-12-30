//! Physical effort is always relative to a neighbouring bone. A held key can tuck a
//! leg or offer a palm in flight. Only an external impact can kick the whole player.
use avian3d::prelude::*;
use bevy::prelude::*;
use gt_ragdoll::{
    BallArc, JointDriveRules, JointLimit, JointTarget, MotionRules, PartKind, Ragdoll,
};

use super::{
    Launch, RULES,
    anatomy::Role,
    body::{Body, Skin},
};

#[derive(Clone, Copy)]
struct Segment {
    entity: Entity,
    mass: f32,
    role: Role,
    side: f32,
    kind: PartKind,
}

pub(super) struct Drive {
    links: Vec<Segment>,
    duration: f32,
    incoming: Vec2,
}

impl Drive {
    pub fn start(
        world: &mut World,
        body: &mut Body,
        skin: &Skin,
        launch: Launch,
        previous: Option<&[Transform]>,
        dt: f32,
    ) -> Self {
        let model = body.rig.body();
        let role = |i: usize| Role::from_name(&model.bones[i]);
        let sum: f32 = model
            .parts
            .iter()
            .map(|p| role(p.bone).mass_share(skin.roadside))
            .sum();
        let weight = RULES.mass_kg;
        let links: Vec<_> = body
            .bodies()
            .zip(&model.parts)
            .map(|(e, part)| {
                let role = role(part.bone);
                let mass = weight * role.mass_share(skin.roadside) / sum;
                if role == Role::Boot && !skin.roadside {
                    // The m04 boot runs along local Z. A rounded sole keeps a
                    // heel strike on the upper side of thin paving. Retain the
                    // enclosing box for get-up clearance, including the corners.
                    let toe = Vec3::Z * 0.0755;
                    world
                        .entity_mut(e)
                        .insert(Collider::capsule_endpoints(0.052, -toe, toe));
                }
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
                    SweptCcd::new().with_threshold(0.18),
                ));
                Segment {
                    entity: e,
                    mass,
                    role,
                    side: if model.bones[part.bone].ends_with(".L") {
                        1.
                    } else {
                        -1.
                    },
                    kind: part.kind,
                }
            })
            .collect();

        let root = world.get::<Transform>(body.root).unwrap().rotation;
        if let Some(previous) = previous.filter(|pose| pose.len() == skin.bind.len()) {
            let mut last = previous.to_vec();
            skin.fit_hinges(&mut last);
            // The previous clip belongs to the displayed skin. Pair its fitted
            // transforms with the private skeleton, and weight the physical parts.
            let masses: Vec<_> = links.iter().map(|link| link.mass).collect();
            let previous = body.take_pose(&last);
            body.rig
                .inherit_motion(world, &previous, dt, MotionRules::default(), Some(&masses));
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
        let link = self
            .links
            .iter()
            .find(|l| l.role == Role::Chest)
            .unwrap_or(&self.links[1]);
        let q = world.get::<Rotation>(link.entity).unwrap().0;
        let inertia = world.get::<AngularInertia>(link.entity).unwrap();
        let frame = q * inertia.local_frame;
        let offset = if link.role == Role::Chest { 0.09 } else { 0.16 };
        let moment = (q * Vec3::Y * offset).cross(impulse);
        let spin = frame * ((frame.inverse() * moment) / inertia.principal);
        world.get_mut::<LinearVelocity>(link.entity).unwrap().0 += impulse / link.mass;
        world.get_mut::<AngularVelocity>(link.entity).unwrap().0 += spin;
    }

    /// Current support weights the choice of targets, not the centre velocity.
    pub fn step(
        &mut self,
        world: &mut World,
        rig: &Ragdoll,
        intent: Vec3,
        supported: bool,
        seconds: f32,
    ) {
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
        let gains = JointDriveRules {
            stiffness: RULES.stiffness,
            damping: RULES.damping,
            reference_torque: RULES.trunk_nm,
            // Both installed rigs were tuned with the signed rotation error.
            // Taking the short arc can reverse a brace on the same input.
            ball_arc: BallArc::Signed,
        };
        rig.drive_joints(world, gains, effort, |i, joint| {
            target(&self.links[i], toward, joint)
        });
    }

    pub fn core_quiet(&self, world: &World) -> bool {
        self.links
            .iter()
            // A neck can still turn on an otherwise stable chest. Keep a hard
            // linear safety bound on the head, but measure spin on the trunk.
            .filter(|l| matches!(l.kind, PartKind::Torso | PartKind::Head))
            .all(|l| {
                let speed_sq = world
                    .get::<LinearVelocity>(l.entity)
                    .unwrap()
                    .0
                    .length_squared();
                if l.kind == PartKind::Head {
                    return speed_sq < 1.;
                }
                speed_sq < 0.45_f32.powi(2)
                    && world
                        .get::<AngularVelocity>(l.entity)
                        .unwrap()
                        .0
                        .length_squared()
                        < 2.4_f32.powi(2)
            })
    }

    #[cfg(test)]
    pub fn boot_depth(&self, world: &World, floor: impl Fn(Vec3) -> Option<f32>) -> f32 {
        self.links
            .iter()
            .filter(|l| l.role == Role::Boot)
            .filter_map(|l| {
                let pos = world.get::<Position>(l.entity).unwrap().0;
                let rot = world.get::<Rotation>(l.entity).unwrap().0;
                let shape = world.get::<Collider>(l.entity).unwrap().shape();
                let pose = avian3d::parry::math::Pose::from_parts(pos, rot);
                let sole = shape
                    .as_support_map()
                    .expect("convex boot")
                    .support_point(&pose, Vec3::NEG_Y);
                Some(floor(sole)? - sole.y)
            })
            .fold(0., f32::max)
    }

    #[cfg(test)]
    pub fn momentum(&self, world: &World) -> Vec3 {
        self.links
            .iter()
            .map(|part| world.get::<LinearVelocity>(part.entity).unwrap().0 * part.mass)
            .sum()
    }
}

/// The local bend is relative to each rig's own bind rotation.
fn target(link: &Segment, toward: Vec2, joint: JointLimit) -> JointTarget {
    use Role::*;
    let side = link.side;
    let lead = (side * toward.x).max(0.);
    let (pitch, roll, max_torque) = match link.role {
        Spine => (0.25 + toward.y * 0.1, -0.21 * toward.x, RULES.trunk_nm),
        Chest => (0.16 + toward.y * 0.09, -0.15 * toward.x, RULES.trunk_nm),
        Neck => (0.15, 0.07 * toward.x, RULES.extremity_nm),
        Head => (0.34, 0.12 * toward.x, RULES.extremity_nm),
        Collar => (0.12, -side * 0.16 * lead, RULES.extremity_nm),
        UpperArm => (
            -0.65 - 0.45 * toward.y,
            side * (0.32 + 0.65 * lead),
            RULES.limb_nm,
        ),
        Forearm => (-0.82 + 0.36 * lead, 0., RULES.limb_nm),
        Thigh => (-0.60 - 0.23 * lead, side * 0.10, RULES.trunk_nm),
        Shin => (1.12 - 0.22 * lead, 0., RULES.limb_nm),
        Hand | Boot | Pelvis => (0., 0., RULES.extremity_nm),
    };
    match joint {
        JointLimit::Hinge { .. } => JointTarget::Hinge {
            angle: pitch,
            max_torque,
        },
        JointLimit::Ball { .. } => JointTarget::Ball {
            bend: Quat::from_euler(EulerRot::XZY, pitch, roll, 0.),
            max_torque,
        },
    }
}
