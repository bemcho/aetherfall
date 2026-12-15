//! Shared soldier scenes and their animation and skin contract.
//!
//! Clip resolution adapted from Roadside Picnic Overwatch, copyright (c) 2026
//! Emil Tomov, under the MIT license. See the repository LICENSE.

use bevy::{
    animation::{AnimatedBy, graph::AnimationNodeIndex},
    asset::{LoadState, RecursiveDependencyLoadState},
    gltf::Gltf,
    mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes},
    prelude::*,
    world_serialization::{
        WorldAsset, WorldAssetRoot, WorldInstance, WorldInstanceReady, WorldInstanceSpawner,
    },
};

/// Sole-to-crown height of the pinned Roadside rig at unit scale.
pub const BIND_HEIGHT_M: f32 = 0.977_325;
pub const SHELL_HEIGHT_M: f32 = 1.65;
pub const SHELL_SCALE: f32 = SHELL_HEIGHT_M / BIND_HEIGHT_M;

pub const CLIPS: [&str; 14] = [
    "Crawl",
    "Idle",
    "Jump",
    "Run",
    "Walk",
    "CrouchIdle",
    "CrouchWalk",
    "JumpFall",
    "JumpLand",
    "Roll",
    "RollBack",
    "RollLeft",
    "RollRight",
    "Pickup",
];

pub const JOINTS: [&str; 19] = [
    "hips",
    "spine",
    "chest",
    "neck",
    "head",
    "shoulder.L",
    "upper_arm.L",
    "forearm.L",
    "hand.L",
    "shoulder.R",
    "upper_arm.R",
    "forearm.R",
    "hand.R",
    "thigh.L",
    "shin.L",
    "foot.L",
    "thigh.R",
    "shin.R",
    "foot.R",
];

const JOINT_PARENTS: [Option<usize>; JOINTS.len()] = [
    None, // hips hangs from Stalker
    Some(0),
    Some(1),
    Some(2),
    Some(3), // spine to head
    Some(2),
    Some(5),
    Some(6),
    Some(7), // left arm
    Some(2),
    Some(9),
    Some(10),
    Some(11), // right arm
    Some(0),
    Some(13),
    Some(14), // left leg
    Some(0),
    Some(16),
    Some(17), // right leg
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellTier {
    High,
    Medium,
}

/// The scene retains shared mesh, material and texture handles.
pub struct ReadyShell {
    pub scene: Handle<WorldAsset>,
    pub graph: Handle<AnimationGraph>,
    clips: Vec<AnimationNodeIndex>,
}

impl ReadyShell {
    pub fn clip(&self, name: &str) -> Option<AnimationNodeIndex> {
        CLIPS
            .iter()
            .position(|&clip| clip == name)
            .map(|i| self.clips[i])
    }

    /// Bind the rig on its scene child before the caller reveals it.
    pub fn bind_instance(
        &self,
        world: &mut World,
        root: Entity,
        ready: &WorldInstanceReady,
    ) -> Result<ShellRig, ShellRigError> {
        if world
            .get::<WorldAssetRoot>(root)
            .is_none_or(|scene| scene.0 != self.scene)
        {
            return Err(ShellRigError::StaleInstance);
        }
        let rig = ShellRig::bind(world, root, ready)?;
        world.entity_mut(rig.player).insert((
            AnimationGraphHandle(self.graph.clone()),
            AnimationTransitions::new(),
        ));
        Ok(rig)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ShellAssetError {
    File(String),
    Dependency(String),
    Scene,
    Clip(&'static str),
    Joint(&'static str),
}

pub enum ShellAssetState {
    Loading,
    Ready(ReadyShell),
    Failed(ShellAssetError),
}

struct TierAsset {
    path: String,
    file: Handle<Gltf>,
    state: ShellAssetState,
}

impl TierAsset {
    fn request(server: &AssetServer, path: String) -> Self {
        let file = server.load(path.clone());
        Self {
            path,
            file,
            state: ShellAssetState::Loading,
        }
    }

    fn poll(
        &mut self,
        server: &AssetServer,
        files: &Assets<Gltf>,
        graphs: &mut Assets<AnimationGraph>,
    ) -> Option<(&str, &ShellAssetError)> {
        if !matches!(self.state, ShellAssetState::Loading) {
            return None;
        }
        self.state = match self.resolve(server, files, graphs)? {
            Ok(asset) => ShellAssetState::Ready(asset),
            Err(error) => ShellAssetState::Failed(error),
        };
        match &self.state {
            ShellAssetState::Failed(error) => Some((&self.path, error)),
            _ => None,
        }
    }

    fn resolve(
        &self,
        server: &AssetServer,
        files: &Assets<Gltf>,
        graphs: &mut Assets<AnimationGraph>,
    ) -> Option<Result<ReadyShell, ShellAssetError>> {
        if let Err(error) = load_result(server, &self.file, ShellAssetError::File)? {
            return Some(Err(error));
        }
        let file = files.get(&self.file)?;
        let Some(scene) = file.default_scene.as_ref().or_else(|| file.scenes.first()) else {
            return Some(Err(ShellAssetError::Scene));
        };
        if let Err(error) = load_result(server, scene, ShellAssetError::Dependency)? {
            return Some(Err(error));
        }
        Some(prepare_shell(file, scene.clone(), graphs))
    }
}

fn load_result<A: Asset>(
    server: &AssetServer,
    asset: &Handle<A>,
    direct_error: fn(String) -> ShellAssetError,
) -> Option<Result<(), ShellAssetError>> {
    match server.get_load_states(asset.id())? {
        (LoadState::Failed(error), _, _) => Some(Err(direct_error(error.to_string()))),
        (_, _, RecursiveDependencyLoadState::Failed(error)) => {
            Some(Err(ShellAssetError::Dependency(error.to_string())))
        }
        (LoadState::Loaded, _, RecursiveDependencyLoadState::Loaded) => Some(Ok(())),
        _ => None,
    }
}

fn prepare_shell(
    file: &Gltf,
    scene: Handle<WorldAsset>,
    graphs: &mut Assets<AnimationGraph>,
) -> Result<ReadyShell, ShellAssetError> {
    let clips = CLIPS
        .into_iter()
        .map(|name| {
            file.named_animations
                .get(name)
                .cloned()
                .ok_or(ShellAssetError::Clip(name))
        })
        .collect::<Result<Vec<_>, _>>()?;
    for joint in JOINTS {
        if !file.named_nodes.contains_key(joint) {
            return Err(ShellAssetError::Joint(joint));
        }
    }
    let (graph, clips) = AnimationGraph::from_clips(clips);
    Ok(ReadyShell {
        scene,
        graph: graphs.add(graph),
        clips,
    })
}

/// Opt-in shared loading for a probe or the production pair.
#[derive(Resource)]
pub struct ShellAssets {
    high: TierAsset,
    medium: TierAsset,
}

impl ShellAssets {
    pub fn request(server: &AssetServer) -> Self {
        Self::request_paths(server, "models/shells/high.glb", "models/shells/medium.glb")
    }

    pub fn request_paths(
        server: &AssetServer,
        high: impl Into<String>,
        medium: impl Into<String>,
    ) -> Self {
        Self {
            high: TierAsset::request(server, high.into()),
            medium: TierAsset::request(server, medium.into()),
        }
    }

    pub fn state(&self, tier: ShellTier) -> &ShellAssetState {
        match tier {
            ShellTier::High => &self.high.state,
            ShellTier::Medium => &self.medium.state,
        }
    }

    /// Resolve the actual tier even while its asset is still loading.
    pub fn resolve(&self, requested: ShellTier) -> (ShellTier, &ShellAssetState) {
        match (requested, self.state(requested)) {
            (ShellTier::High, ShellAssetState::Failed(_)) => {
                (ShellTier::Medium, self.state(ShellTier::Medium))
            }
            resolved => resolved,
        }
    }

    /// An absent ready asset leaves the caller's selectable capsule visible.
    pub fn ready(&self, requested: ShellTier) -> Option<&ReadyShell> {
        match self.resolve(requested).1 {
            ShellAssetState::Ready(asset) => Some(asset),
            _ => None,
        }
    }

    fn poll(
        &mut self,
        server: &AssetServer,
        files: &Assets<Gltf>,
        graphs: &mut Assets<AnimationGraph>,
        mut report: impl FnMut(&str, &ShellAssetError),
    ) {
        for tier in [&mut self.high, &mut self.medium] {
            if let Some((path, error)) = tier.poll(server, files, graphs) {
                report(path, error);
            }
        }
    }
}

pub(super) fn poll_shell_assets(
    assets: Option<ResMut<ShellAssets>>,
    server: Option<Res<AssetServer>>,
    files: Option<Res<Assets<Gltf>>>,
    graphs: Option<ResMut<Assets<AnimationGraph>>>,
) {
    let (Some(mut assets), Some(server), Some(files), Some(mut graphs)) =
        (assets, server, files, graphs)
    else {
        return;
    };
    assets.poll(&server, &files, &mut graphs, |path, error| {
        warn!("Shell asset {path} failed: {error:?}");
    });
}

pub struct ShellRig {
    pub player: Entity,
    pub joints: [Entity; JOINTS.len()],
}

#[derive(Debug, PartialEq, Eq)]
pub enum ShellRigError {
    StaleInstance,
    Player,
    Skin,
    Joint(&'static str),
}

impl ShellRig {
    /// Resolve only the current scene instance before attaching a graph or showing it.
    pub fn bind(
        world: &World,
        root: Entity,
        ready: &WorldInstanceReady,
    ) -> Result<Self, ShellRigError> {
        if root != ready.entity
            || world
                .get::<WorldInstance>(root)
                .is_none_or(|instance| **instance != ready.instance_id)
        {
            return Err(ShellRigError::StaleInstance);
        }
        let spawner = world
            .get_resource::<WorldInstanceSpawner>()
            .filter(|spawner| spawner.instance_is_ready(ready.instance_id))
            .ok_or(ShellRigError::StaleInstance)?;
        let instance_entities: Vec<_> = spawner.iter_instance_entities(ready.instance_id).collect();
        Self::resolve(world, &instance_entities)
    }

    fn resolve(world: &World, instance_entities: &[Entity]) -> Result<Self, ShellRigError> {
        let mut player = None;
        let mut skin: Option<&SkinnedMesh> = None;
        for &entity in instance_entities {
            if world.get::<AnimationPlayer>(entity).is_some() && player.replace(entity).is_some() {
                return Err(ShellRigError::Player);
            }
            // Bevy spawns one mesh entity per glTF primitive, even when they share a skin.
            if let Some(mesh) = world.get::<SkinnedMesh>(entity)
                && let Some(first) = skin.replace(mesh)
                && (first.joints != mesh.joints
                    || first.inverse_bindposes != mesh.inverse_bindposes)
            {
                return Err(ShellRigError::Skin);
            }
        }
        let player = player.ok_or(ShellRigError::Player)?;
        let skin = skin.ok_or(ShellRigError::Skin)?;
        let joints: [Entity; JOINTS.len()] = skin
            .joints
            .as_slice()
            .try_into()
            .map_err(|_| ShellRigError::Skin)?;
        // Bevy pairs each joint with its inverse bind matrix by index.
        let inverse_bindposes = world
            .get_resource::<Assets<SkinnedMeshInverseBindposes>>()
            .and_then(|assets| assets.get(&skin.inverse_bindposes))
            .ok_or(ShellRigError::Skin)?;
        if inverse_bindposes.len() != joints.len() || !inverse_bindposes.iter().all(Mat4::is_finite)
        {
            return Err(ShellRigError::Skin);
        }
        for ((joint, name), parent) in joints.into_iter().zip(JOINTS).zip(JOINT_PARENTS) {
            let expected_parent = parent.map_or(player, |index| joints[index]);
            if !instance_entities.contains(&joint)
                || world.get::<Name>(joint).map(Name::as_str) != Some(name)
                || world.get::<ChildOf>(joint).map(ChildOf::parent) != Some(expected_parent)
                || world.get::<AnimatedBy>(joint).map(|owner| owner.0) != Some(player)
            {
                return Err(ShellRigError::Joint(name));
            }
        }
        Ok(Self { player, joints })
    }
}

#[cfg(test)]
mod tests {
    use std::{
        path::Path,
        thread,
        time::{Duration, Instant},
    };

    use bevy::{
        asset::{
            AssetApp, AssetPlugin,
            io::{
                AssetSourceBuilder, AssetSourceId,
                memory::{Dir, MemoryAssetReader},
            },
        },
        gltf::GltfPlugin,
        image::{CompressedImageFormats, ImageLoader},
        mesh::MeshPlugin,
        world_serialization::WorldSerializationPlugin,
    };

    use super::*;
    use crate::soldier_lod::{
        HandCandidate, HandLod, LodTier, SkinBudget, SkinUsage, SwapReadiness, SwapRequestId,
        select_hands,
    };

    #[derive(Resource, Default)]
    struct Observed {
        failures: Vec<String>,
        ready: Vec<WorldInstanceReady>,
        graph_inserts: Vec<Entity>,
        transition_inserts: Vec<Entity>,
    }

    fn shell_app(dir: &Dir, paths: Option<(&str, &str)>) -> App {
        let reader = MemoryAssetReader { root: dir.clone() };
        let mut app = App::new();
        app.register_asset_source(
            AssetSourceId::Default,
            AssetSourceBuilder::new(move || Box::new(reader.clone())),
        )
        .add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            WorldSerializationPlugin,
            MeshPlugin,
            GltfPlugin::default(),
        ))
        .init_asset::<Image>()
        .init_asset::<AnimationClip>()
        .init_asset::<AnimationGraph>()
        .register_asset_loader(ImageLoader::new(CompressedImageFormats::NONE))
        .init_resource::<Observed>()
        .add_observer(
            |event: On<WorldInstanceReady>, mut observed: ResMut<Observed>| {
                observed.ready.push(*event.event());
            },
        );
        app.finish();
        app.cleanup();
        let server = app.world().resource::<AssetServer>();
        if let Some((high, medium)) = paths {
            let assets = ShellAssets::request_paths(server, high, medium);
            app.insert_resource(assets);
            app.add_systems(
                Update,
                |mut assets: ResMut<ShellAssets>,
                 server: Res<AssetServer>,
                 files: Res<Assets<Gltf>>,
                 mut graphs: ResMut<Assets<AnimationGraph>>,
                 mut observed: ResMut<Observed>| {
                    assets.poll(&server, &files, &mut graphs, |path, _| {
                        observed.failures.push(path.to_owned());
                    });
                },
            );
        } else {
            let assets = ShellAssets::request(server);
            app.insert_resource(assets);
            app.add_systems(Update, poll_shell_assets);
        }
        app
    }

    fn update_until(app: &mut App, condition: impl Fn(&World) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !condition(app.world()) {
            assert!(Instant::now() < deadline, "timed out waiting for Bevy");
            app.update();
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn wait_for_tiers(app: &mut App) {
        update_until(app, |world| {
            let assets = world.resource::<ShellAssets>();
            [ShellTier::High, ShellTier::Medium]
                .into_iter()
                .all(|tier| !matches!(assets.state(tier), ShellAssetState::Loading))
        });
    }

    fn join_indices(indices: impl Iterator<Item = usize>) -> String {
        indices
            .map(|index| index.to_string())
            .collect::<Vec<_>>()
            .join(",")
    }

    fn insert_rig(dir: &Dir, path: &str, clips: &[&str], joint_names: &[&str; JOINTS.len()]) {
        // A two-primitive triangle mesh weighted to hips, and one translation curve
        // shared by all named clips. All fixture bytes go through the glTF loader.
        let mut buffer = Vec::new();
        for position in [0.0_f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
            buffer.extend(position.to_le_bytes());
        }
        buffer.extend([0_u8; 12]); // JOINTS_0
        buffer.extend([255_u8, 0, 0, 0].repeat(3)); // WEIGHTS_0
        for sample in [0.0_f32, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
            buffer.extend(sample.to_le_bytes());
        }
        let path = Path::new(path);
        dir.insert_asset(&path.with_file_name("shell.bin"), buffer);

        let mesh_node = JOINTS.len() + 1;
        let mut nodes = vec![format!(
            r#"{{"name":"Stalker","children":[1,{mesh_node}]}}"#
        )];
        for (index, name) in joint_names.iter().enumerate() {
            let children = join_indices(
                JOINT_PARENTS
                    .into_iter()
                    .enumerate()
                    .filter_map(|(child, parent)| (parent == Some(index)).then_some(child + 1)),
            );
            nodes.push(if children.is_empty() {
                format!(r#"{{"name":"{name}"}}"#)
            } else {
                format!(r#"{{"name":"{name}","children":[{children}]}}"#)
            });
        }
        nodes.push(r#"{"name":"Shell","mesh":0,"skin":0}"#.to_owned());
        let nodes = nodes.join(",");
        let joints = join_indices(1..=JOINTS.len());
        let animations = clips
            .iter()
            .map(|name| {
                format!(
                    r#"{{"name":"{name}","samplers":[{{"input":3,"output":4}}],
                         "channels":[{{"sampler":0,"target":{{"node":1,"path":"translation"}}}}]}}"#
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let primitive = r#"{"attributes":{"POSITION":0,"JOINTS_0":1,"WEIGHTS_0":2}}"#;
        let gltf = format!(
            r#"{{
                "asset":{{"version":"2.0"}},
                "scene":0, "scenes":[{{"nodes":[0]}}],
                "nodes":[{nodes}], "animations":[{animations}],
                "skins":[{{"joints":[{joints}],"skeleton":1}}],
                "meshes":[{{"primitives":[{primitive},{primitive}]}}],
                "buffers":[{{"uri":"shell.bin","byteLength":92}}],
                "bufferViews":[
                    {{"buffer":0,"byteOffset":0,"byteLength":36}},
                    {{"buffer":0,"byteOffset":36,"byteLength":12}},
                    {{"buffer":0,"byteOffset":48,"byteLength":12}},
                    {{"buffer":0,"byteOffset":60,"byteLength":8}},
                    {{"buffer":0,"byteOffset":68,"byteLength":24}}
                ],
                "accessors":[
                    {{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3",
                      "min":[0,0,0],"max":[1,1,0]}},
                    {{"bufferView":1,"componentType":5121,"count":3,"type":"VEC4"}},
                    {{"bufferView":2,"componentType":5121,"count":3,"type":"VEC4","normalized":true}},
                    {{"bufferView":3,"componentType":5126,"count":2,"type":"SCALAR","min":[0],"max":[1]}},
                    {{"bufferView":4,"componentType":5126,"count":2,"type":"VEC3"}}
                ]
            }}"#
        );
        dir.insert_asset_text(path, &gltf);
    }

    #[test]
    fn soldiers_assets_dimensions_use_one_child_scale() {
        assert!((BIND_HEIGHT_M * SHELL_SCALE - 1.65).abs() < 0.000_001);
        assert!((SHELL_SCALE / 1.84 - 0.917_544).abs() < 0.000_001);
    }

    #[test]
    fn soldiers_assets_rejects_malformed_and_lfs_pointer_files_and_uses_ready_medium() {
        const LFS_POINTER: &str = concat!(
            "version https://git-lfs.github.com/spec/v1\n",
            "oid sha256:0000000000000000000000000000000000000000000000000000000000000000\n",
            "size 1024\n"
        );
        let dir = Dir::default();
        insert_rig(&dir, "medium.gltf", &CLIPS, &JOINTS);
        for (path, contents) in [("malformed.glb", "glTF"), ("pointer.glb", LFS_POINTER)] {
            dir.insert_asset_text(Path::new(path), contents);
            let mut app = shell_app(&dir, Some((path, "medium.gltf")));
            let assets = app.world().resource::<ShellAssets>();
            assert!(matches!(
                assets.state(ShellTier::High),
                ShellAssetState::Loading
            ));
            assert!(assets.ready(ShellTier::High).is_none());
            wait_for_tiers(&mut app);
            for _ in 0..3 {
                app.update();
            }
            let world = app.world();
            let assets = world.resource::<ShellAssets>();
            assert!(matches!(
                assets.state(ShellTier::High),
                ShellAssetState::Failed(ShellAssetError::File(message)) if message.contains(path)
            ));
            let medium = assets.ready(ShellTier::Medium).expect("medium rig loaded");
            assert!(std::ptr::eq(
                assets.ready(ShellTier::High).expect("medium fallback"),
                medium
            ));
            for name in CLIPS {
                assert!(medium.clip(name).is_some(), "missing graph node for {name}");
            }
            assert_eq!(world.resource::<Assets<AnimationGraph>>().len(), 1);
            assert_eq!(world.resource::<Observed>().failures, [path]);
        }
    }

    #[test]
    fn soldiers_assets_dependency_failure_and_missing_file_leave_the_capsule() {
        const TEXTURED: &str = r#"{
            "asset":{"version":"2.0"},
            "scene":0, "scenes":[{"nodes":[0]}],
            "nodes":[{"name":"Textured"}],
            "images":[{"uri":"texture.ktx2"}],
            "textures":[{"source":0}],
            "materials":[{"pbrMetallicRoughness":{"baseColorTexture":{"index":0}}}]
        }"#;
        for texture in [None, Some("bad KTX2")] {
            let dir = Dir::default();
            dir.insert_asset_text(Path::new("textured.gltf"), TEXTURED);
            if let Some(texture) = texture {
                dir.insert_asset_text(Path::new("texture.ktx2"), texture);
            }
            let mut app = shell_app(&dir, Some(("textured.gltf", "missing.glb")));
            wait_for_tiers(&mut app);
            for _ in 0..3 {
                app.update();
            }
            let world = app.world();
            let assets = world.resource::<ShellAssets>();
            let server = world.resource::<AssetServer>();
            assert!(matches!(
                server.get_load_states(assets.high.file.id()),
                Some((
                    LoadState::Loaded,
                    _,
                    RecursiveDependencyLoadState::Failed(_)
                ))
            ));
            assert!(matches!(
                assets.state(ShellTier::High),
                ShellAssetState::Failed(ShellAssetError::Dependency(message))
                    if message.contains("texture.ktx2")
            ));
            assert!(matches!(
                assets.state(ShellTier::Medium),
                ShellAssetState::Failed(ShellAssetError::File(message))
                    if message.contains("missing.glb")
            ));
            assert!(assets.ready(ShellTier::High).is_none());
            assert!(assets.ready(ShellTier::Medium).is_none());
            assert!(world.resource::<Assets<AnimationGraph>>().is_empty());
            let mut failures = world.resource::<Observed>().failures.clone();
            failures.sort_unstable();
            assert_eq!(failures, ["missing.glb", "textured.gltf"]);
        }
    }

    #[test]
    fn soldiers_assets_names_missing_clip_and_joint() {
        let dir = Dir::default();
        let clips = CLIPS
            .into_iter()
            .filter(|name| *name != "Walk")
            .collect::<Vec<_>>();
        let mut joint_names = JOINTS;
        joint_names[4] = "unexpected_head";
        insert_rig(&dir, "missing-walk.gltf", &clips, &JOINTS);
        insert_rig(&dir, "missing-head.gltf", &CLIPS, &joint_names);
        let mut app = shell_app(&dir, Some(("missing-walk.gltf", "missing-head.gltf")));
        wait_for_tiers(&mut app);
        let world = app.world();
        let assets = world.resource::<ShellAssets>();
        assert!(matches!(
            assets.state(ShellTier::High),
            ShellAssetState::Failed(ShellAssetError::Clip("Walk"))
        ));
        assert!(matches!(
            assets.state(ShellTier::Medium),
            ShellAssetState::Failed(ShellAssetError::Joint("head"))
        ));
        assert!(assets.ready(ShellTier::High).is_none());
        assert!(world.resource::<Assets<AnimationGraph>>().is_empty());
        let mut failures = world.resource::<Observed>().failures.clone();
        failures.sort_unstable();
        assert_eq!(failures, ["missing-head.gltf", "missing-walk.gltf"]);
    }

    fn bind(
        app: &mut App,
        tier: ShellTier,
        root: Entity,
        event: &WorldInstanceReady,
    ) -> Result<ShellRig, ShellRigError> {
        app.world_mut()
            .resource_scope(|world, assets: Mut<ShellAssets>| {
                assets
                    .ready(tier)
                    .unwrap()
                    .bind_instance(world, root, event)
            })
    }

    fn marker_hand(height_px: f32) -> HandCandidate<'static> {
        HandCandidate {
            squad: af_sim::SquadId(1),
            selected: true,
            living: 5,
            height_px,
            previous_preference: LodTier::Marker,
            visible: LodTier::Marker,
            pending: None,
        }
    }

    fn advance_hand(
        app: &App,
        budget: SkinBudget,
        hand: &mut HandCandidate<'_>,
        readiness: &mut SwapReadiness,
    ) -> (HandLod, Option<SwapRequestId>) {
        let decision = select_hands(
            app.world().resource::<ShellAssets>(),
            budget,
            SkinUsage::default(),
            &[],
            Some(hand.squad),
            &[HandCandidate {
                pending: readiness.pending(),
                ..*hand
            }],
        )
        .hands[0];
        hand.previous_preference = decision.preferred;
        hand.visible = decision.visible;
        (decision, readiness.apply(decision, hand.living))
    }

    const SHELL_BUDGET: SkinBudget = SkinBudget {
        max_skins: SkinUsage {
            high: 10,
            medium: 80,
        },
        max_triangles: 1_280_000,
        high_triangles_per_skin: 80_000,
        medium_triangles_per_skin: 6_000,
    };

    #[test]
    fn soldiers_assets_late_medium_fallback_admits_only_survivors() {
        use LodTier::{High, Marker, Medium};

        let dir = Dir::default();
        insert_rig(&dir, "medium.gltf", &CLIPS, &JOINTS);
        let mut app = shell_app(&dir, Some(("missing.glb", "medium.gltf")));
        // Keep the medium file out of the poller until casualties have been observed.
        let medium_file =
            std::mem::take(&mut app.world_mut().resource_mut::<ShellAssets>().medium.file);
        update_until(&mut app, |world| {
            matches!(
                world.resource::<ShellAssets>().state(ShellTier::High),
                ShellAssetState::Failed(ShellAssetError::File(_))
            )
        });
        let assets = app.world().resource::<ShellAssets>();
        assert!(matches!(
            assets.resolve(ShellTier::High),
            (ShellTier::Medium, ShellAssetState::Loading)
        ));
        assert!(assets.ready(ShellTier::High).is_none());
        assert!(app.world().resource::<Assets<AnimationGraph>>().is_empty());

        let mut hand = marker_hand(160.0);
        let mut readiness = SwapReadiness::default();
        for living in [5, 3] {
            hand.living = living;
            let (decision, request) = advance_hand(&app, SHELL_BUDGET, &mut hand, &mut readiness);
            assert_eq!(decision.preferred, High);
            assert_eq!(decision.allocated, Medium);
            assert_eq!(
                (decision.visible, decision.pending, request),
                (Marker, None, None)
            );
        }
        app.world_mut().resource_mut::<ShellAssets>().medium.file = medium_file;
        wait_for_tiers(&mut app);

        let budget = SkinBudget {
            max_skins: SkinUsage {
                high: 10,
                medium: 3,
            },
            ..SHELL_BUDGET
        };
        let (_, request) = advance_hand(&app, budget, &mut hand, &mut readiness);
        let cancelled = request.expect("room for three medium skins");
        for insufficient in [
            SkinBudget {
                max_skins: SkinUsage {
                    high: 10,
                    medium: 2,
                },
                ..budget
            },
            SkinBudget {
                max_triangles: 17_999,
                ..budget
            },
        ] {
            let (decision, request) = advance_hand(&app, insufficient, &mut hand, &mut readiness);
            assert_eq!(decision.preferred, High);
            assert_eq!(
                (
                    decision.allocated,
                    decision.visible,
                    decision.pending,
                    request
                ),
                (Marker, Marker, None, None),
            );
            assert!(!readiness.report_ready(cancelled, 0));
        }
        let (decision, request) = advance_hand(&app, budget, &mut hand, &mut readiness);
        let request = request.unwrap();
        assert_ne!(request, cancelled);
        assert_eq!(
            (decision.allocated, decision.visible, decision.pending),
            (Medium, Marker, Some(Medium))
        );
        let plan = select_hands(
            app.world().resource::<ShellAssets>(),
            budget,
            SkinUsage::default(),
            &[Medium],
            Some(hand.squad),
            &[HandCandidate {
                pending: readiness.pending(),
                ..hand
            }],
        );
        assert_eq!(
            plan.evict_oldest, 1,
            "the pending Hand uses all three medium slots"
        );
        assert_eq!(plan.hands, [decision]);

        let assets = app.world().resource::<ShellAssets>();
        let medium = assets.ready(ShellTier::Medium).unwrap();
        assert!(std::ptr::eq(assets.ready(ShellTier::High).unwrap(), medium));
        let scene = medium.scene.clone();
        let graph = medium.graph.clone();
        let roots: [_; 3] =
            std::array::from_fn(|_| app.world_mut().spawn(WorldAssetRoot(scene.clone())).id());
        update_until(&mut app, |world| {
            world.resource::<Observed>().ready.len() == roots.len()
        });

        for slot in 0..5 {
            assert!(!readiness.report_ready(cancelled, slot));
        }
        for slot in 3..5 {
            assert!(!readiness.report_ready(request, slot));
        }
        for slot in [2, 0, 1] {
            let root = roots[usize::from(slot)];
            let event = *app
                .world()
                .resource::<Observed>()
                .ready
                .iter()
                .find(|event| event.entity == root)
                .unwrap();
            let rig = bind(&mut app, ShellTier::Medium, root, &event).unwrap();
            assert_eq!(
                app.world()
                    .get::<AnimationGraphHandle>(rig.player)
                    .unwrap()
                    .0,
                graph
            );
            assert!(readiness.report_ready(request, slot));
            assert!(!readiness.report_ready(request, slot));
            let (decision, new_request) = advance_hand(&app, budget, &mut hand, &mut readiness);
            let expected = if slot == 1 {
                (Medium, None)
            } else {
                (Marker, Some(Medium))
            };
            assert_eq!((decision.visible, decision.pending), expected);
            assert!(new_request.is_none());
        }
        assert!(readiness.pending().is_none());
        assert!(!readiness.report_ready(request, 0));
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(app.world().resource::<Assets<AnimationGraph>>().len(), 1);
        assert_eq!(app.world().resource::<Observed>().failures, ["missing.glb"]);
    }

    #[test]
    fn soldiers_assets_ready_high_is_admitted_without_promoting_medium() {
        use LodTier::{High, Marker};

        let dir = Dir::default();
        insert_rig(&dir, "high.gltf", &CLIPS, &JOINTS);
        let mut app = shell_app(&dir, Some(("high.gltf", "missing.glb")));
        wait_for_tiers(&mut app);
        let assets = app.world().resource::<ShellAssets>();
        assert!(matches!(
            assets.resolve(ShellTier::High),
            (ShellTier::High, ShellAssetState::Ready(_))
        ));
        assert!(assets.ready(ShellTier::Medium).is_none());

        let mut hand = marker_hand(100.0);
        let mut readiness = SwapReadiness::default();
        let (decision, request) = advance_hand(&app, SHELL_BUDGET, &mut hand, &mut readiness);
        assert_eq!(
            (
                decision.allocated,
                decision.visible,
                decision.pending,
                request
            ),
            (Marker, Marker, None, None)
        );

        hand.height_px = 160.0;
        let (decision, request) = advance_hand(&app, SHELL_BUDGET, &mut hand, &mut readiness);
        assert_eq!(
            (decision.allocated, decision.visible, decision.pending),
            (High, Marker, Some(High))
        );
        let request = request.unwrap();
        for slot in 0..hand.living {
            assert!(readiness.report_ready(request, slot));
        }
        let (decision, request) = advance_hand(&app, SHELL_BUDGET, &mut hand, &mut readiness);
        assert_eq!(
            (decision.visible, decision.pending, request),
            (High, None, None)
        );
    }

    #[test]
    fn soldiers_assets_rejects_invalid_skins_and_binds_valid_retry_once() {
        let dir = Dir::default();
        insert_rig(&dir, "shell.gltf", &CLIPS, &JOINTS);
        let mut app = shell_app(&dir, Some(("shell.gltf", "missing.glb")));
        app.add_observer(
            |event: On<Insert<AnimationGraphHandle>>, mut observed: ResMut<Observed>| {
                observed.graph_inserts.push(event.entity);
            },
        )
        .add_observer(
            |event: On<Insert<AnimationTransitions>>, mut observed: ResMut<Observed>| {
                observed.transition_inserts.push(event.entity);
            },
        );
        wait_for_tiers(&mut app);
        let assets = app.world().resource::<ShellAssets>();
        let shell = assets.ready(ShellTier::High).unwrap();
        let graph = shell.graph.clone();
        let scene = shell.scene.clone();
        let root = app.world_mut().spawn(WorldAssetRoot(scene)).id();
        update_until(&mut app, |world| {
            world.resource::<Observed>().ready.len() == 1
        });

        let world = app.world();
        let ready = world.resource::<Observed>().ready[0];
        let [first, second]: [Entity; 2] = world
            .resource::<WorldInstanceSpawner>()
            .iter_instance_entities(ready.instance_id)
            .filter(|&entity| world.get::<SkinnedMesh>(entity).is_some())
            .collect::<Vec<_>>()
            .try_into()
            .expect("one scene instance with two skinned primitives");
        let original = world.get::<SkinnedMesh>(second).unwrap().clone();
        let matching = world.get::<SkinnedMesh>(first).unwrap();
        assert_eq!(matching.joints, original.joints);
        assert_eq!(matching.inverse_bindposes, original.inverse_bindposes);
        let player = world.get::<AnimatedBy>(original.joints[0]).unwrap().0;

        // Keep the matrices identical so this case tests handle identity alone.
        let matrices = world
            .resource::<Assets<SkinnedMeshInverseBindposes>>()
            .get(&original.inverse_bindposes)
            .unwrap()
            .to_vec();
        let mut different_handle = original.clone();
        different_handle.inverse_bindposes = app
            .world_mut()
            .resource_mut::<Assets<SkinnedMeshInverseBindposes>>()
            .add(SkinnedMeshInverseBindposes::from(matrices.clone()));
        let mut reordered = original.clone();
        reordered.joints.swap(0, 1);

        let assert_rejected = |app: &mut App, case: &str, error: ShellRigError| {
            let result = bind(app, ShellTier::High, root, &ready);
            assert_eq!(result.err(), Some(error), "{case}");
            let world = app.world();
            let observed = world.resource::<Observed>();
            assert!(observed.graph_inserts.is_empty(), "{case}");
            assert!(observed.transition_inserts.is_empty(), "{case}");
            assert!(
                world.get::<AnimationGraphHandle>(player).is_none(),
                "{case}"
            );
            assert!(
                world.get::<AnimationTransitions>(player).is_none(),
                "{case}"
            );
        };
        for (case, skin) in [
            ("joint order", reordered),
            ("inverse bind handle", different_handle),
        ] {
            app.world_mut().entity_mut(second).insert(skin);
            assert_rejected(&mut app, case, ShellRigError::Skin);
        }

        // Keep both primitives on the original shared handle while changing its contents.
        let bindposes_id = original.inverse_bindposes.id();
        app.world_mut().entity_mut(second).insert(original.clone());
        let valid_bindposes = app
            .world_mut()
            .resource_mut::<Assets<SkinnedMeshInverseBindposes>>()
            .remove(bindposes_id)
            .unwrap();
        assert_rejected(&mut app, "missing inverse bind asset", ShellRigError::Skin);

        let short = matrices[..matrices.len() - 1].to_vec();
        let mut long = matrices.clone();
        long.push(Mat4::IDENTITY);
        let mut nonfinite = matrices;
        nonfinite[0] = Mat4::NAN;
        for (case, matrices) in [
            ("too few inverse bind matrices", short),
            ("too many inverse bind matrices", long),
            ("nonfinite inverse bind matrix", nonfinite),
        ] {
            app.world_mut()
                .resource_mut::<Assets<SkinnedMeshInverseBindposes>>()
                .insert(bindposes_id, matrices.into())
                .unwrap();
            assert_rejected(&mut app, case, ShellRigError::Skin);
        }

        app.world_mut()
            .resource_mut::<Assets<SkinnedMeshInverseBindposes>>()
            .insert(bindposes_id, valid_bindposes)
            .unwrap();

        // The extra head matches the rig links but was spawned outside the scene instance.
        let foreign_head = app
            .world_mut()
            .spawn((
                Name::new("head"),
                ChildOf(original.joints[3]),
                AnimatedBy(player),
            ))
            .id();
        let mut foreign_skin = original.clone();
        foreign_skin.joints[4] = foreign_head;
        for primitive in [first, second] {
            app.world_mut()
                .entity_mut(primitive)
                .insert(foreign_skin.clone());
        }
        assert_rejected(&mut app, "foreign head", ShellRigError::Joint("head"));

        // Restore the shared skin and retry the same ready event.
        for primitive in [first, second] {
            app.world_mut()
                .entity_mut(primitive)
                .insert(original.clone());
        }
        let rig = bind(&mut app, ShellTier::High, root, &ready).unwrap();
        assert_eq!(rig.player, player);
        assert_eq!(rig.joints.as_slice(), original.joints.as_slice());
        let world = app.world();
        let observed = world.resource::<Observed>();
        assert_eq!(observed.graph_inserts, [player]);
        assert_eq!(observed.transition_inserts, [player]);
        assert_eq!(world.get::<AnimationGraphHandle>(player).unwrap().0, graph);
        assert!(world.get::<AnimationTransitions>(player).is_some());
    }

    #[test]
    fn soldiers_assets_binds_only_the_current_bevy_scene_instance() {
        let dir = Dir::default();
        // The glTF loader accepts JSON fixture bytes at the default request paths.
        insert_rig(&dir, "models/shells/high.glb", &CLIPS, &JOINTS);
        insert_rig(&dir, "models/shells/medium.glb", &CLIPS, &JOINTS);
        let mut app = shell_app(&dir, None);
        wait_for_tiers(&mut app);
        let assets = app.world().resource::<ShellAssets>();
        let high = assets.ready(ShellTier::High).unwrap().scene.clone();
        let medium = assets.ready(ShellTier::Medium).unwrap().scene.clone();
        let graph = assets.ready(ShellTier::Medium).unwrap().graph.clone();

        let root = app.world_mut().spawn(WorldAssetRoot(high)).id();
        update_until(&mut app, |world| {
            world.resource::<Observed>().ready.len() == 1
        });
        let old = app.world().resource::<Observed>().ready[0];
        let first = bind(&mut app, ShellTier::High, root, &old).unwrap();
        app.world_mut()
            .entity_mut(root)
            .insert(WorldAssetRoot(medium.clone()));
        assert!(matches!(
            bind(&mut app, ShellTier::High, root, &old),
            Err(ShellRigError::StaleInstance)
        ));
        update_until(&mut app, |world| {
            world.resource::<Observed>().ready.len() == 2
        });
        let current = app.world().resource::<Observed>().ready[1];
        assert_eq!(old.entity, current.entity);
        assert_ne!(old.instance_id, current.instance_id);
        assert!(matches!(
            bind(&mut app, ShellTier::Medium, root, &old),
            Err(ShellRigError::StaleInstance)
        ));
        let rig = ShellRig::bind(app.world(), root, &current).unwrap();
        assert_ne!(rig.player, first.player);
        assert!(
            app.world()
                .get::<AnimationGraphHandle>(rig.player)
                .is_none()
        );

        // Rig validation precedes graph attachment, so a failed bind has no side effects.
        let hips = rig.joints[0];
        app.world_mut().entity_mut(hips).insert(AnimatedBy(root));
        assert!(matches!(
            bind(&mut app, ShellTier::Medium, root, &current),
            Err(ShellRigError::Joint("hips"))
        ));
        assert!(
            app.world()
                .get::<AnimationGraphHandle>(rig.player)
                .is_none()
        );
        assert!(
            app.world()
                .get::<AnimationTransitions>(rig.player)
                .is_none()
        );
        app.world_mut()
            .entity_mut(hips)
            .insert(AnimatedBy(rig.player));
        let bound = bind(&mut app, ShellTier::Medium, root, &current).unwrap();
        assert_eq!(bound.joints, rig.joints);
        assert_eq!(
            app.world()
                .get::<AnimationGraphHandle>(rig.player)
                .unwrap()
                .0,
            graph
        );
        assert!(
            app.world()
                .get::<AnimationTransitions>(rig.player)
                .is_some()
        );

        app.world_mut().despawn(root);
        let replacement = app.world_mut().spawn(WorldAssetRoot(medium)).id();
        assert!(matches!(
            bind(&mut app, ShellTier::Medium, replacement, &current),
            Err(ShellRigError::StaleInstance)
        ));
    }
}
