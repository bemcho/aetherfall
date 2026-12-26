//! How far to a side a model's skin reaches in its walk, measured from the model file itself.

use bevy::{
    gltf::gltf::{self, animation::util::ReadOutputs},
    prelude::{Mat4, Quat, Vec3},
};

/// The widest reach from the middle line at any key of the `Walk` clip. The models face along Z,
/// so X is to their side.
pub(super) fn walking_reach_m(file: &str) -> f32 {
    let path = format!(
        "{}/../../assets/models/residents/{file}.glb",
        env!("CARGO_MANIFEST_DIR")
    );
    let glb = std::fs::read(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
    let model = gltf::Gltf::from_slice(&glb).unwrap_or_else(|error| panic!("{path}: {error}"));
    let blob = model.blob.as_deref().expect("a GLB carries its own data");
    let walk = model
        .animations()
        .find(|clip| clip.name() == Some("Walk"))
        .expect("a walk clip");
    key_times_s(&walk, blob)
        .into_iter()
        .map(|at_s| widest_m(&model, blob, &poses(&model, &walk, blob, at_s)))
        .fold(0.0, f32::max)
}

fn key_times_s(clip: &gltf::Animation, blob: &[u8]) -> Vec<f32> {
    let mut times: Vec<f32> = clip
        .channels()
        .flat_map(|channel| {
            let reader = channel.reader(|buffer| (buffer.index() == 0).then_some(blob));
            reader.read_inputs().expect("key times")
        })
        .collect();
    times.sort_by(f32::total_cmp);
    times.dedup();
    times
}

/// A node's own transform, which a clip changes part by part.
struct Local {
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

    fn matrix(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
    }
}

/// Every node's place in the model at `at_s` of `clip`.
fn poses(model: &gltf::Gltf, clip: &gltf::Animation, blob: &[u8], at_s: f32) -> Vec<Mat4> {
    let mut locals: Vec<Local> = model.nodes().map(|node| Local::of(&node)).collect();
    for channel in clip.channels() {
        let reader = channel.reader(|buffer| (buffer.index() == 0).then_some(blob));
        let times: Vec<f32> = reader.read_inputs().expect("key times").collect();
        let local = &mut locals[channel.target().node().index()];
        match reader.read_outputs().expect("key values") {
            ReadOutputs::Translations(values) => {
                let keys: Vec<Vec3> = values.map(Vec3::from_array).collect();
                local.translation = sampled(&times, &keys, at_s, Vec3::lerp);
            }
            ReadOutputs::Rotations(values) => {
                let keys: Vec<Quat> = values.into_f32().map(Quat::from_array).collect();
                local.rotation = sampled(&times, &keys, at_s, Quat::slerp);
            }
            ReadOutputs::Scales(values) => {
                let keys: Vec<Vec3> = values.map(Vec3::from_array).collect();
                local.scale = sampled(&times, &keys, at_s, Vec3::lerp);
            }
            ReadOutputs::MorphTargetWeights(_) => {}
        }
    }

    let mut poses = vec![Mat4::IDENTITY; locals.len()];
    let mut open: Vec<(gltf::Node, Mat4)> = model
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

/// The value between the two keys round `at_s`; the shipped walks are all linear.
fn sampled<T: Copy>(times: &[f32], keys: &[T], at_s: f32, blend: impl Fn(T, T, f32) -> T) -> T {
    let next = times.partition_point(|&time| time <= at_s);
    if next == 0 || next == times.len() {
        return keys[next.saturating_sub(1)];
    }
    let share = (at_s - times[next - 1]) / (times[next] - times[next - 1]);
    blend(keys[next - 1], keys[next], share)
}

/// The furthest to a side any vertex of a skinned mesh stands in `poses`.
fn widest_m(model: &gltf::Gltf, blob: &[u8], poses: &[Mat4]) -> f32 {
    let mut widest_m = 0.0_f32;
    let skinned = model
        .nodes()
        .filter_map(|node| Some((node.mesh()?, node.skin()?)));
    for (mesh, skin) in skinned {
        let bones = bones(&skin, blob, poses);
        for primitive in mesh.primitives() {
            let reader = primitive.reader(|buffer| (buffer.index() == 0).then_some(blob));
            let positions = reader.read_positions().expect("positions");
            let joints = reader.read_joints(0).expect("joints").into_u16();
            let weights = reader.read_weights(0).expect("weights").into_f32();
            for ((position, joints), weights) in positions.zip(joints).zip(weights) {
                let at = Vec3::from_array(position);
                let side_m: f32 = joints
                    .into_iter()
                    .zip(weights)
                    .map(|(joint, weight)| {
                        weight * bones[usize::from(joint)].transform_point3(at).x
                    })
                    .sum();
                widest_m = widest_m.max((side_m / weights.iter().sum::<f32>()).abs());
            }
        }
    }
    widest_m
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
