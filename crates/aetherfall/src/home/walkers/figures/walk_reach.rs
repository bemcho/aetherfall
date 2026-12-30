//! Where a model's joints and skin are as its clips pose them, measured from the model file itself.

use std::collections::BTreeMap;

use bevy::{
    gltf::gltf::{self, animation::util::ReadOutputs},
    prelude::{Mat4, Quat, Vec3},
};

/// The widest reach from the middle line at any key of the `Walk` clip. The models face along Z,
/// so X is to their side.
pub(super) fn walking_reach_m(file: &str) -> f32 {
    let skeleton = Skeleton::open(file);
    skeleton
        .key_times_s("Walk")
        .into_iter()
        .map(|at_s| skeleton.widest_m(&skeleton.locals("Walk", at_s)))
        .fold(0.0, f32::max)
}

/// A shipped model and its clips, read once.
pub(in crate::home) struct Skeleton {
    model: gltf::Gltf,
    clips: BTreeMap<String, Vec<Channel>>,
}

/// What one clip does to one part of one node's transform.
struct Channel {
    node: usize,
    times_s: Vec<f32>,
    keys: Keys,
}

enum Keys {
    Translations(Vec<Vec3>),
    Rotations(Vec<Quat>),
    Scales(Vec<Vec3>),
}

/// A node's own transform, which a clip changes part by part.
#[derive(Clone, Copy)]
pub(in crate::home) struct Local {
    translation: Vec3,
    rotation: Quat,
    scale: Vec3,
}

impl Local {
    fn of(node: &gltf::Node) -> Self {
        let (translation, rotation, scale) = node.transform().decomposed();
        Self {
            translation: Vec3::from_array(translation),
            rotation: Quat::from_array(rotation),
            scale: Vec3::from_array(scale),
        }
    }

    /// As Bevy mixes two clips: `share` of the way from this one to `other`.
    pub(in crate::home) fn blended(&self, other: &Self, share: f32) -> Self {
        Self {
            translation: self.translation.lerp(other.translation, share),
            rotation: self.rotation.slerp(other.rotation, share),
            scale: self.scale.lerp(other.scale, share),
        }
    }

    fn matrix(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
    }
}

fn channels(clip: &gltf::Animation, blob: &[u8]) -> Vec<Channel> {
    clip.channels()
        .filter_map(|channel| {
            let reader = channel.reader(|buffer| (buffer.index() == 0).then_some(blob));
            let times_s = reader.read_inputs().expect("key times").collect();
            let keys = match reader.read_outputs().expect("key values") {
                ReadOutputs::Translations(values) => {
                    Keys::Translations(values.map(Vec3::from_array).collect())
                }
                ReadOutputs::Rotations(values) => {
                    Keys::Rotations(values.into_f32().map(Quat::from_array).collect())
                }
                ReadOutputs::Scales(values) => Keys::Scales(values.map(Vec3::from_array).collect()),
                ReadOutputs::MorphTargetWeights(_) => return None,
            };
            Some(Channel {
                node: channel.target().node().index(),
                times_s,
                keys,
            })
        })
        .collect()
}

impl Skeleton {
    pub(in crate::home) fn open(file: &str) -> Self {
        let path = format!(
            "{}/../../assets/models/residents/{file}.glb",
            env!("CARGO_MANIFEST_DIR")
        );
        let glb = std::fs::read(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
        let model = gltf::Gltf::from_slice(&glb).unwrap_or_else(|error| panic!("{path}: {error}"));
        let blob = model.blob.as_deref().expect("a GLB carries its own data");
        let clips = model
            .animations()
            .map(|clip| {
                let name = clip.name().expect("a named clip").to_owned();
                (name, channels(&clip, blob))
            })
            .collect();
        Self { model, clips }
    }

    fn blob(&self) -> &[u8] {
        self.model
            .blob
            .as_deref()
            .expect("a GLB carries its own data")
    }

    fn clip(&self, name: &str) -> &[Channel] {
        self.clips
            .get(name)
            .unwrap_or_else(|| panic!("no clip {name}"))
    }

    pub(in crate::home) fn key_times_s(&self, clip: &str) -> Vec<f32> {
        let channels = self.clip(clip).iter();
        let mut times_s: Vec<f32> = channels
            .flat_map(|channel| channel.times_s.iter().copied())
            .collect();
        times_s.sort_by(f32::total_cmp);
        times_s.dedup();
        times_s
    }

    /// Every node's own transform `at_s` of the clip named `clip`.
    pub(in crate::home) fn locals(&self, clip: &str, at_s: f32) -> Vec<Local> {
        let mut locals: Vec<Local> = self.model.nodes().map(|node| Local::of(&node)).collect();
        for Channel {
            node,
            times_s,
            keys,
        } in self.clip(clip)
        {
            let local = &mut locals[*node];
            match keys {
                Keys::Translations(keys) => {
                    local.translation = sampled(times_s, keys, at_s, Vec3::lerp);
                }
                Keys::Rotations(keys) => {
                    local.rotation = sampled(times_s, keys, at_s, Quat::slerp);
                }
                Keys::Scales(keys) => local.scale = sampled(times_s, keys, at_s, Vec3::lerp),
            }
        }
        locals
    }

    /// Every node's place in the model when the nodes stand as `locals` say.
    fn poses(&self, locals: &[Local]) -> Vec<Mat4> {
        let mut poses = vec![Mat4::IDENTITY; locals.len()];
        let mut open: Vec<(gltf::Node, Mat4)> = self
            .model
            .scenes()
            .flat_map(|scene| scene.nodes())
            .map(|node| (node, Mat4::IDENTITY))
            .collect();
        while let Some((node, parent)) = open.pop() {
            let pose = parent * locals[node.index()].matrix();
            poses[node.index()] = pose;
            open.extend(node.children().map(|child| (child, pose)));
        }
        poses
    }

    fn joint_nodes(&self) -> Vec<gltf::Node<'_>> {
        let skin = self.model.skins().next().expect("a skin");
        skin.joints().collect()
    }

    /// Where the joints are in the model when its nodes stand as `locals` say.
    pub(in crate::home) fn joints_m(&self, locals: &[Local]) -> Vec<Vec3> {
        let poses = self.poses(locals);
        self.joint_nodes()
            .into_iter()
            .map(|joint| poses[joint.index()].w_axis.truncate())
            .collect()
    }

    /// The place of the joint named `name` in `joints_m`.
    pub(in crate::home) fn joint(&self, name: &str) -> usize {
        self.joint_nodes()
            .into_iter()
            .position(|joint| joint.name() == Some(name))
            .unwrap_or_else(|| panic!("no joint {name}"))
    }

    /// The furthest to a side any vertex of a skinned mesh stands when its nodes stand as `locals`
    /// say.
    fn widest_m(&self, locals: &[Local]) -> f32 {
        let skin = self.skin(locals).into_iter();
        skin.map(|point| point.at_m.x.abs()).fold(0.0, f32::max)
    }

    /// Every vertex of the skinned meshes when the nodes stand as `locals` say.
    pub(in crate::home) fn skin(&self, locals: &[Local]) -> Vec<SkinPoint> {
        let poses = self.poses(locals);
        let blob = self.blob();
        let mut points = Vec::new();
        let skinned = self
            .model
            .nodes()
            .filter_map(|node| Some((node.mesh()?, node.skin()?)));
        for (mesh, skin) in skinned {
            let bones = bones(&skin, blob, &poses);
            for primitive in mesh.primitives() {
                let reader = primitive.reader(|buffer| (buffer.index() == 0).then_some(blob));
                let positions = reader.read_positions().expect("positions");
                let joints = reader.read_joints(0).expect("joints").into_u16();
                let weights = reader.read_weights(0).expect("weights").into_f32();
                points.extend(positions.zip(joints).zip(weights).map(
                    |((position, joints), weights)| {
                        let bound_m = Vec3::from_array(position);
                        let whole: f32 = weights.iter().sum();
                        let moved: Vec3 = joints
                            .into_iter()
                            .zip(weights)
                            .map(|(joint, weight)| {
                                weight * bones[usize::from(joint)].transform_point3(bound_m)
                            })
                            .sum();
                        SkinPoint {
                            bound_m,
                            at_m: moved / whole,
                            joints: joints.map(usize::from),
                            weights: weights.map(|weight| weight / whole),
                        }
                    },
                ));
            }
        }
        points
    }
}

/// A vertex of the skin.
pub(in crate::home) struct SkinPoint {
    /// Where the model file has it.
    pub bound_m: Vec3,
    /// Where the joints hold it now.
    pub at_m: Vec3,
    joints: [usize; 4],
    weights: [f32; 4],
}

impl SkinPoint {
    /// How much of it `joints`, by their places in `joints_m`, hold between them, from 0 to 1.
    pub(in crate::home) fn held_by(&self, joints: &[usize]) -> f32 {
        let held = self.joints.iter().zip(self.weights);
        held.filter(|(joint, _)| joints.contains(joint))
            .map(|(_, weight)| weight)
            .sum()
    }
}

/// The value between the two keys round `at_s`; the shipped clips are all linear.
fn sampled<T: Copy>(times: &[f32], keys: &[T], at_s: f32, blend: impl Fn(T, T, f32) -> T) -> T {
    let next = times.partition_point(|&time| time <= at_s);
    if next == 0 || next == times.len() {
        return keys[next.saturating_sub(1)];
    }
    let share = (at_s - times[next - 1]) / (times[next] - times[next - 1]);
    blend(keys[next - 1], keys[next], share)
}

/// What each joint of `skin` does to the vertices bound to it.
fn bones(skin: &gltf::Skin, blob: &[u8], poses: &[Mat4]) -> Vec<Mat4> {
    let reader = skin.reader(|buffer| (buffer.index() == 0).then_some(blob));
    let inverse_binds = reader
        .read_inverse_bind_matrices()
        .expect("inverse bind matrices");
    skin.joints()
        .zip(inverse_binds)
        .map(|(joint, inverse)| poses[joint.index()] * Mat4::from_cols_array_2d(&inverse))
        .collect()
}
