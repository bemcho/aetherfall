//! A motion source has no mesh. Bevy evaluates the existing m04 tracks on its
//! transforms, including the 100STYLE walk, the fitted run and the hand climb.
//! Retarget the blended pose once, then apply load and physics on the actual rig.
use super::{Skin, anatomy::Layout};
use bevy::{
    animation::{AnimatedBy, AnimationTargetId},
    gltf::{Gltf, GltfNode},
    prelude::*,
};
use gt_ragdoll::RagdollBody;

pub(in super::super) struct MotionSource {
    bind: Vec<Transform>,
    parents: Vec<Option<usize>>,
    ids: Vec<AnimationTargetId>,
}

impl MotionSource {
    pub(in super::super) fn read(file: &Gltf, assets: &Assets<GltfNode>) -> Option<Self> {
        let names = RagdollBody::compact_humanoid().bones;
        let handles = names
            .iter()
            .map(|name| file.named_nodes.get(name.as_str()))
            .collect::<Option<Vec<_>>>()?;
        let nodes = handles
            .iter()
            .map(|&id| assets.get(id))
            .collect::<Option<Vec<_>>>()?;
        let parents = handles
            .iter()
            .map(|&child| nodes.iter().position(|node| node.children.contains(child)))
            .collect::<Vec<_>>();
        let mut ids = Vec::new();
        for i in 0..nodes.len() {
            let mut path = vec![Name::new(names[i].clone())];
            let mut root = i;
            while let Some(parent) = parents[root] {
                if path.len() == nodes.len() {
                    return None;
                }
                root = parent;
                path.push(Name::new(names[parent].clone()));
            }
            if !nodes[root].is_animation_root {
                return None;
            }
            ids.push(AnimationTargetId::from_names(path.iter().rev()));
        }
        let bind = nodes.iter().map(|n| n.transform).collect();
        Some(Self { bind, parents, ids })
    }

    pub(in super::super) fn attach(
        &self,
        commands: &mut Commands,
        player: Entity,
        visible: &Skin,
    ) -> Motion {
        let nodes = self
            .bind
            .iter()
            .zip(&self.ids)
            .map(|(&at, &id)| {
                commands
                    .spawn((ChildOf(player), at, id, AnimatedBy(player)))
                    .id()
            })
            .collect();
        let source = Skin {
            nodes,
            bind: self.bind.clone(),
            parents: self.parents.clone(),
            scale: 1.,
            roadside: false,
        };
        Motion::new(source, visible)
    }
}

/// Rest frames are measured at bind, never from an already loaded pose.
#[derive(Component)]
pub(in super::super) struct Motion {
    source: Skin,
    reference: Vec<Transform>,
    fitted: Vec<Transform>,
}

impl Motion {
    pub(super) fn new(source: Skin, visible: &Skin) -> Self {
        let rest = |skin: &Skin| {
            (0..skin.bind.len())
                .map(|i| skin.joint(&skin.bind, i))
                .collect()
        };
        Self {
            reference: rest(&source),
            fitted: rest(visible),
            source,
        }
    }

    pub(super) fn read(
        &self,
        skin: &Skin,
        transforms: &Query<&mut Transform>,
    ) -> Option<Vec<Transform>> {
        let local = self.source.read(transforms)?;
        Some(self.transfer(skin, &local))
    }

    /// The motion file supplies the path of a wrist or ankle, not the length
    /// of the player's arm or leg. Fit the joints in the actor's metre frame.
    pub(super) fn transfer(&self, skin: &Skin, source: &[Transform]) -> Vec<Transform> {
        let src = Layout::COMPACT;
        let dst = skin.layout();
        let sample = |i: usize| self.source.joint(source, i);
        let turn = |i: usize| sample(i).rotation * self.reference[i].rotation.inverse();
        let mut pose = skin.bind.clone();
        let height = self.fitted[0].translation.y - self.reference[0].translation.y;
        let hips = sample(0);
        pose[0].translation = (hips.translation + Vec3::Y * height) / skin.scale;
        pose[0].rotation = (turn(0) * self.fitted[0].rotation).normalize();

        let spine = turn(1);
        let head = turn(src.head);
        if let Some(chest) = dst.chest {
            skin.face(
                &mut pose,
                1,
                turn(0).slerp(spine, 0.55) * self.fitted[1].rotation,
            );
            skin.face(&mut pose, chest, spine * self.fitted[chest].rotation);
        } else {
            skin.face(&mut pose, 1, spine * self.fitted[1].rotation);
        }
        if let Some(neck) = dst.neck {
            skin.face(
                &mut pose,
                neck,
                spine.slerp(head, 0.40) * self.fitted[neck].rotation,
            );
        }
        skin.face(&mut pose, dst.head, head * self.fitted[dst.head].rotation);

        for (reference, chain) in src
            .legs
            .into_iter()
            .zip(dst.legs)
            .chain(src.arms.into_iter().zip(dst.arms))
        {
            let leg = src.legs.contains(&reference);
            let [base, mid, end] = reference.map(sample);
            let [a, b, c] = chain;
            // Keep the source segment's roll and point it down the measured
            // limb direction. This also supplies a stable knee/elbow pole to IK.
            for (bone, child, original, direction) in [
                (a, b, reference[0], mid.translation - base.translation),
                (b, c, reference[1], end.translation - mid.translation),
            ] {
                let frame = turn(original) * self.fitted[bone].rotation;
                let axis = frame * skin.bind[child].translation;
                let align = Quat::from_rotation_arc(axis.normalize(), direction.normalize());
                skin.face(&mut pose, bone, align * frame);
            }
            let delta = turn(reference[2]);
            let aim = (delta * self.fitted[c].rotation).normalize();
            let mut goal = end.translation;
            if leg {
                // Both boots touch the same floor. A taller boot needs a
                // higher ankle, and the sole rotates with the authored foot.
                let extra =
                    self.fitted[c].translation.y - self.reference[reference[2]].translation.y;
                goal += delta * Vec3::Y * extra;
            }
            let direction = (end.translation - base.translation).normalize_or_zero();
            let offset = mid.translation - base.translation;
            let mut pole = offset - direction * direction.dot(offset);
            if leg {
                // Near full extension the small lateral bind offset has no
                // reliable information about the direction of flexion.
                let forward = turn(0) * Vec3::Z;
                let amount = ((pole.dot(forward) - 0.02) / 0.07).clamp(0., 1.);
                pole = forward.lerp(pole.normalize_or_zero(), amount);
            }
            skin.plant(&mut pose, chain, goal, pole, aim);
        }
        pose
    }
}

impl Skin {
    pub(super) fn face(&self, local: &mut [Transform], index: usize, orientation: Quat) {
        let parent = self.parents[index].map_or(Quat::IDENTITY, |p| self.orientation(local, p));
        local[index].rotation = (parent.inverse() * orientation).normalize();
    }
}
