//! The evaluated skin in Home and its small, transform-only copy in the physics world.
//! Home's actor is in city units. Its GLB children keep their own model units throughout.
use avian3d::prelude::*;
use bevy::prelude::*;
use gt_ragdoll::{
    JointLimit, PartKind, PartShape, Ragdoll, RagdollBody, RagdollPart, RagdollRules,
};

use super::{Balance, anatomy::tidewarden};

#[derive(Component)]
pub(in super::super) struct Skin {
    pub(super) nodes: Vec<Entity>,
    pub(super) bind: Vec<Transform>,
    pub(super) parents: Vec<Option<usize>>,
    pub(super) scale: f32,
    pub(super) roadside: bool,
}

impl Skin {
    /// Resolve exactly one skeleton under this animation player, before any track runs.
    pub(in super::super) fn bind(
        members: impl Iterator<Item = Entity>,
        joints: &Query<(&Name, &Transform, &ChildOf)>,
        scale: f32,
        roadside: bool,
    ) -> Option<Self> {
        let body = if roadside {
            tidewarden()
        } else {
            RagdollBody::compact_humanoid()
        };
        let mut found = vec![None; body.bones.len()];
        for e in members {
            let Ok((name, pose, parent)) = joints.get(e) else {
                continue;
            };
            let Some(i) = body.bones.iter().position(|s| s == name.as_str()) else {
                continue;
            };
            if found[i].replace((e, *pose, parent.parent())).is_some() {
                return None;
            }
        }
        let found = found.into_iter().collect::<Option<Vec<_>>>()?;
        let nodes: Vec<_> = found.iter().map(|n| n.0).collect();
        let parents = found
            .iter()
            .map(|n| nodes.iter().position(|&e| e == n.2))
            .collect();
        let bind = found.iter().map(|n| n.1).collect();
        let skin = Self {
            nodes,
            bind,
            parents,
            scale,
            roadside,
        };
        skin.matches(&body).then_some(skin)
    }

    fn matches(&self, body: &RagdollBody) -> bool {
        let checked = self.bind.iter().all(|t| {
            t.translation.is_finite()
                && t.rotation.is_normalized()
                && t.scale.abs_diff_eq(Vec3::ONE, 0.001)
        });
        let root_ok = if self.roadside {
            self.parents[0].is_none()
        } else {
            self.parents[15].is_none() && self.parents[0] == Some(15)
        };
        checked
            && root_ok
            && body.parts.iter().all(|p| {
                p.parent
                    .is_none_or(|i| self.parents[p.bone] == Some(body.parts[i].bone))
            })
            && body
                .contacts
                .iter()
                .all(|c| self.parents[c.bone] == Some(c.bone - 1))
    }

    pub(super) fn read(&self, transforms: &Query<&mut Transform>) -> Option<Vec<Transform>> {
        self.nodes
            .iter()
            .map(|&e| transforms.get(e).ok().copied())
            .collect()
    }

    pub(super) fn write(&self, transforms: &mut Query<&mut Transform>, local: &[Transform]) {
        for (&e, shown) in self.nodes.iter().zip(local) {
            if let Ok(mut node) = transforms.get_mut(e) {
                *node = *shown;
            }
        }
    }

    /// The clip is still in charge of the feet. The trunk and head absorb a change of pace.
    pub(super) fn loading(&self, pose: &mut [Transform], balance: Balance, yaw: f32) {
        let lean = Vec2::from_angle(yaw + std::f32::consts::PI).rotate(balance.lean);
        let turn =
            Quat::from_rotation_x(lean.y + balance.bend * 0.35) * Quat::from_rotation_z(-lean.x);
        pose[1].rotation = (turn * pose[1].rotation).normalize();
        let head = if self.roadside { 4 } else { 2 };
        pose[head].rotation =
            (turn.inverse().slerp(Quat::IDENTITY, 0.4) * pose[head].rotation).normalize();
        if balance.bend > 0.001 {
            for i in if self.roadside { [6, 10] } else { [3, 6] } {
                pose[i].rotation *= Quat::from_rotation_x(-balance.bend * 0.65);
                pose[i + 1].rotation *= Quat::from_rotation_x(-balance.bend * 0.4);
            }
        }
    }

    /// The ghost skeleton is world-local, never parented to the game camera or renderer.
    pub(super) fn copy_into(&self, world: &mut World) -> Option<Body> {
        let description = if self.roadside {
            tidewarden()
        } else {
            RagdollBody::compact_humanoid()
        };
        let root = world
            .spawn(Transform::from_scale(Vec3::splat(self.scale)))
            .id();
        let joints: Vec<_> = self
            .bind
            .iter()
            .zip(&description.bones)
            .map(|(&at, name)| world.spawn((at, Name::new(name.clone()))).id())
            .collect();
        for (i, &parent) in self.parents.iter().enumerate() {
            world
                .entity_mut(joints[i])
                .insert(ChildOf(parent.map_or(root, |index| joints[index])));
        }
        let rules = RagdollRules {
            // In flight, let the spin travel with the body. Friction and the joint drives
            // do the work at contact. Keep a little extra inertia for the thin limbs.
            inertia_scale: 2.5,
            angular_damping: 0.65,
            linear_damping: 0.025,
            joint_damping: 1.8,
            ..default()
        };
        let model = if self.roadside {
            description
        } else {
            let fitted = Ragdoll::resolve_scaled(world, root, description, rules, 1.).ok()?;
            let mut model = fitted.body().clone();
            fit_ends(&mut model, &self.bind);
            model
        };
        let rig = Ragdoll::resolve(world, root, model, rules)?;
        Some(Body { rig, root, joints })
    }

    /// Start a hinge in a legal pose. Share the correction with the upper limb so the
    /// direction from shoulder to wrist (or hip to ankle) is preserved. A flexed knee
    /// cannot ask the solver to take the whole error out in one tick.
    pub(super) fn fit_hinges(&self, local: &mut [Transform]) {
        let joints = if self.roadside {
            [7, 11, 14, 17]
        } else {
            [4, 7, 10, 13]
        };
        for (index, i) in joints.into_iter().enumerate() {
            let a = local[i].translation;
            let b = local[i + 1].translation;
            let end = a + local[i].rotation * b;
            let (lo, hi) = match (self.roadside, index < 2) {
                (true, true) => (-1.65, 0.25),
                (true, false) => (-0.18, 1.65),
                (false, true) => (-2.50, 0.06),
                (false, false) => (-0.035, 2.54),
            };
            let bind = self.bind[i].rotation;
            let axis = (bind.inverse() * local[i].rotation).to_scaled_axis();
            let angle = axis.x.clamp(lo, hi);
            let hinge = bind * Quat::from_rotation_x(angle);
            let fitted = a + hinge * b;
            if let (Some(from), Some(to)) = (fitted.try_normalize(), end.try_normalize()) {
                let align = Quat::from_rotation_arc(from, to);
                local[i - 1].rotation = (local[i - 1].rotation * align).normalize();
                local[i + 1].rotation =
                    (hinge.inverse() * align.inverse() * local[i].rotation * local[i + 1].rotation)
                        .normalize();
                local[i].rotation = hinge;
            }
        }
    }

    /// Centre positions in actor space, excluding the actor's own translation and turn.
    pub(super) fn centres(&self, model: &RagdollBody, pose: &[Transform]) -> Vec<Vec3> {
        model
            .parts
            .iter()
            .map(|part| {
                let mut p = Vec3::from_array(part.center);
                let mut next = Some(part.bone);
                while let Some(i) = next {
                    p = pose[i].transform_point(p);
                    next = self.parents[i];
                }
                p * self.scale
            })
            .collect()
    }
}

/// m04 has a real wrist and ankle on each side. The fitted shin originally extended
/// to the floor. End it at the ankle now and keep the sole samples for the rise.
fn fit_ends(model: &mut RagdollBody, bind: &[Transform]) {
    for contact in &model.contacts {
        let bone = contact.bone;
        let parent = model
            .parts
            .iter()
            .position(|p| p.bone == bone - 1)
            .expect("paired limb");
        let limb = &mut model.parts[parent];
        let end = bind[bone].translation;
        limb.center = (0.5 * end).to_array();
        if let PartShape::Capsule { length, .. } = &mut limb.shape {
            *length = end.y.abs();
        }
        let (kind, center, size, swing, twist) = if contact.foot {
            limb.limit = JointLimit::Hinge {
                min: -0.035,
                max: 2.54,
            };
            (
                PartKind::Leg,
                [0., 0.052 - contact.radius, 0.055],
                [0.107, 0.104, 0.255],
                0.74,
                0.40,
            )
        } else {
            limb.limit = JointLimit::Hinge {
                min: -2.50,
                max: 0.06,
            };
            (
                PartKind::Arm,
                [0., -0.076, 0.014],
                [0.069, 0.145, 0.07],
                0.86,
                0.67,
            )
        };
        model.parts.push(RagdollPart {
            bone,
            parent: Some(parent),
            center,
            shape: PartShape::Box { size },
            limit: JointLimit::Ball { swing, twist },
            kind,
        });
    }
    model.parts[2].center = [0., 0.125, 0.012];
    model.parts[2].shape = PartShape::Sphere { radius: 0.126 };
}

pub(super) struct Body {
    pub rig: Ragdoll,
    pub root: Entity,
    pub joints: Vec<Entity>,
}

impl Body {
    pub fn set(&self, world: &mut World, pose: &[Transform]) {
        for (&joint, &local) in self.joints.iter().zip(pose) {
            *world.get_mut::<Transform>(joint).expect("private bone") = local;
        }
    }

    pub fn pose(&self, world: &World) -> Vec<Transform> {
        self.joints
            .iter()
            .map(|&e| *world.get::<Transform>(e).expect("private bone"))
            .collect()
    }

    pub fn take_pose(&self, local: &[Transform]) -> Vec<(Entity, Transform)> {
        self.joints
            .iter()
            .copied()
            .zip(local.iter().copied())
            .collect()
    }

    pub fn bodies(&self) -> impl Iterator<Item = Entity> + '_ {
        self.rig.bodies()
    }

    pub fn support(&self, world: &World) -> bool {
        let Some(graph) = world.get_resource::<ContactGraph>() else {
            return false;
        };
        self.bodies()
            .zip(&self.rig.body().parts)
            .any(|(entity, part)| {
                if part.kind == PartKind::Head || part.kind == PartKind::Arm {
                    return false;
                }
                graph
                    .contact_pairs_with(entity)
                    .filter(|pair| pair.is_touching())
                    .any(|pair| {
                        let (other, sign) = if pair.collider1 == entity {
                            (pair.collider2, -1.)
                        } else {
                            (pair.collider1, 1.)
                        };
                        world.get::<RigidBody>(other) == Some(&RigidBody::Static)
                            && pair.manifolds.iter().any(|m| m.normal.y * sign > 0.6)
                    })
            })
    }
}
