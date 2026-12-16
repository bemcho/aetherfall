use std::collections::BTreeMap;

use bevy::{
    asset::{LoadState, RecursiveDependencyLoadState, UntypedHandle},
    gltf::GltfAssetLabel,
    image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    world_serialization::WorldAsset,
};

const MODULES: &[&str] = &[
    "slab",
    "parapet",
    "corner",
    "arcade",
    "stair",
    "plaza_tile",
    "column",
    "arch",
    "hall_bay",
    "drum",
    "dome",
    "armillary",
    "compass",
    "banner",
    "pipe",
    "elbow",
    "cistern",
    "tank",
    "gear",
    "flue",
    "rooflight",
    "workshop",
    "planter",
    "post",
    "window",
    "door",
    "wall_panel",
    "cypress",
    "cliff",
    "rock_spur",
];

const TEXTURES: &[&str] = &[
    "masonry_base",
    "masonry_normal",
    "masonry_orm",
    "metal_base",
    "metal_normal",
    "metal_orm",
];

#[derive(Clone, Debug, Resource)]
pub struct TableKit {
    pub models: BTreeMap<&'static str, LodPair>,
    pub textures: BTreeMap<&'static str, Handle<Image>>,
    assets: Vec<UntypedHandle>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KitTier {
    Medium,
    Low,
}

impl KitTier {
    pub fn for_diameter_px(self, diameter_px: f32) -> Self {
        match self {
            Self::Medium if diameter_px < 40.0 => Self::Low,
            Self::Low if diameter_px > 52.0 => Self::Medium,
            _ => self,
        }
    }
}

#[derive(Clone, Debug)]
pub struct LodPair {
    pub medium: Handle<WorldAsset>,
    pub low: Handle<WorldAsset>,
}

impl LodPair {
    pub fn scene(&self, tier: KitTier) -> &Handle<WorldAsset> {
        match tier {
            KitTier::Medium => &self.medium,
            KitTier::Low => &self.low,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KitStatus {
    Loading,
    Ready,
    Failed(Vec<String>),
}

/// A token identifies the kit request started for one live Home root.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KitLoadToken(u64);

/// The action a Home root should take after checking the kit's current status.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KitLifecycleAction {
    KeepFallback,
    SwapToKit,
    Diagnose(Vec<String>),
    IgnoreStale,
    AlreadyHandled,
}

/// Retain this state across Home visits so tokens stay unique.
#[derive(Debug, Default, Resource)]
pub struct KitLifecycle {
    generation: u64,
    request: Option<KitRequest>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KitRequest {
    Pending,
    Handled,
}

impl KitLifecycle {
    /// Begin a fresh request while keeping the grey fallback active.
    pub fn enter(&mut self) -> KitLoadToken {
        self.generation = self
            .generation
            .checked_add(1)
            .expect("Table kit load generation exhausted");
        self.request = Some(KitRequest::Pending);
        KitLoadToken(self.generation)
    }

    /// Invalidate the request before despawning its Home root.
    pub fn exit(&mut self, token: KitLoadToken) {
        if token.0 == self.generation {
            self.request = None;
        }
    }

    /// Poll assets only while this root's request is pending.
    pub fn is_pending(&self, token: KitLoadToken) -> bool {
        token.0 == self.generation && self.request == Some(KitRequest::Pending)
    }

    /// Apply a status only to the request that is still current for this Home root.
    pub fn observe(&mut self, token: KitLoadToken, status: KitStatus) -> KitLifecycleAction {
        if token.0 != self.generation {
            return KitLifecycleAction::IgnoreStale;
        }

        match self.request {
            None => KitLifecycleAction::IgnoreStale,
            Some(KitRequest::Handled) => KitLifecycleAction::AlreadyHandled,
            Some(KitRequest::Pending) => match status {
                KitStatus::Loading => KitLifecycleAction::KeepFallback,
                KitStatus::Ready => {
                    self.request = Some(KitRequest::Handled);
                    KitLifecycleAction::SwapToKit
                }
                KitStatus::Failed(paths) => {
                    self.request = Some(KitRequest::Handled);
                    KitLifecycleAction::Diagnose(paths)
                }
            },
        }
    }
}

/// Request one shared atlas map. Use this for both the deck pilot and the Table kit
/// so the initial request for each path sets the same color space and sampler.
pub fn load_table_texture(asset_server: &AssetServer, name: &str) -> Handle<Image> {
    let is_srgb = name.ends_with("_base");
    asset_server
        .load_builder()
        .with_settings(move |settings: &mut ImageLoaderSettings| {
            settings.is_srgb = is_srgb;
            settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                address_mode_u: ImageAddressMode::Repeat,
                address_mode_v: ImageAddressMode::Repeat,
                ..ImageSamplerDescriptor::linear()
            });
        })
        .load(format!("models/table/textures/{name}.ktx2"))
}

/// Request the shared Table scenes and atlases and retain their handles.
pub fn load_kit(asset_server: &AssetServer) -> TableKit {
    let mut models = BTreeMap::new();
    let mut textures = BTreeMap::new();
    let mut assets = Vec::with_capacity(MODULES.len() * 2 + TEXTURES.len());

    for &module in MODULES {
        let scene = |tier| {
            asset_server.load::<WorldAsset>(
                GltfAssetLabel::Scene(0).from_asset(format!("models/table/{tier}/{module}.glb")),
            )
        };
        let medium = scene("medium");
        let low = scene("low");
        assets.push(medium.clone().untyped());
        assets.push(low.clone().untyped());
        models.insert(module, LodPair { medium, low });
    }

    for &texture in TEXTURES {
        let handle = load_table_texture(asset_server, texture);
        assets.push(handle.clone().untyped());
        textures.insert(texture, handle);
    }

    TableKit {
        models,
        textures,
        assets,
    }
}

/// Report readiness only when every required asset and its dependencies are loaded.
/// A failed GLB/KTX2 load (including an unhydrated Git LFS pointer) fails the whole kit.
pub fn kit_status(kit: &TableKit, asset_server: &AssetServer) -> KitStatus {
    let mut pending = false;
    let mut failed = Vec::new();

    for asset in &kit.assets {
        match asset_server.get_load_states(asset.id()) {
            Some((LoadState::Loaded, _, RecursiveDependencyLoadState::Loaded)) => {}
            Some((LoadState::Failed(_), _, _))
            | Some((_, _, RecursiveDependencyLoadState::Failed(_))) => {
                let path = asset.path().expect("Table kit handle has an asset path");
                failed.push(path.to_string());
            }
            _ => pending = true,
        }
    }

    if !failed.is_empty() {
        KitStatus::Failed(failed)
    } else if pending {
        KitStatus::Loading
    } else {
        KitStatus::Ready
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
            AssetApp, AssetPlugin, LoadContext,
            io::{
                AssetSourceBuilder, AssetSourceId,
                memory::{Dir, MemoryAssetReader},
            },
        },
        gltf::{
            GltfPlugin,
            extensions::{ErasedGltfExtensionHandler, GltfExtensionHandler, GltfExtensionHandlers},
            gltf,
        },
        image::{CompressedImageFormatSupport, CompressedImageFormats, ImageLoader},
        mesh::MeshPlugin,
        render::render_resource::TextureFormat,
        world_serialization::WorldSerializationPlugin,
    };

    use super::*;
    use crate::home::{
        art::{
            layout::{TABLE_ART_RON, parse_table_art},
            pilot::PilotKit,
        },
        layout::{Place, builtin_table},
        scene::{PLACE_GREY, PlaceView},
    };

    const LFS_POINTER: &str = concat!(
        "version https://git-lfs.github.com/spec/v1\n",
        "oid sha256:0000000000000000000000000000000000000000000000000000000000000000\n",
        "size 1024\n",
    );

    #[test]
    fn kit_tier_selection_has_hysteresis() {
        assert_eq!(KitTier::Medium.for_diameter_px(39.0), KitTier::Low);
        assert_eq!(KitTier::Medium.for_diameter_px(40.0), KitTier::Medium);
        assert_eq!(KitTier::Medium.for_diameter_px(46.0), KitTier::Medium);
        assert_eq!(KitTier::Low.for_diameter_px(46.0), KitTier::Low);
        assert_eq!(KitTier::Low.for_diameter_px(52.0), KitTier::Low);
        assert_eq!(KitTier::Low.for_diameter_px(53.0), KitTier::Medium);
    }

    #[test]
    fn kit_reentry_ignores_stale_completions_and_swaps_once() {
        let mut lifecycle = KitLifecycle::default();
        let first = lifecycle.enter();
        assert_eq!(
            lifecycle.observe(first, KitStatus::Loading),
            KitLifecycleAction::KeepFallback
        );
        lifecycle.exit(first);
        assert_eq!(
            lifecycle.observe(first, KitStatus::Ready),
            KitLifecycleAction::IgnoreStale
        );

        let second = lifecycle.enter();
        lifecycle.exit(first);
        assert_eq!(
            lifecycle.observe(first, KitStatus::Failed(vec!["old.glb".to_owned()])),
            KitLifecycleAction::IgnoreStale
        );
        assert_eq!(
            lifecycle.observe(second, KitStatus::Ready),
            KitLifecycleAction::SwapToKit
        );
        assert_eq!(
            lifecycle.observe(second, KitStatus::Ready),
            KitLifecycleAction::AlreadyHandled
        );
    }

    #[test]
    fn kit_pointer_and_missing_files_keep_the_fallback() {
        const MODEL: &str = "models/table/medium/slab.glb";
        const MISSING: &str = "models/table/low/slab.glb";
        const ATLAS: &str = "models/table/textures/masonry_base.ktx2";
        let dir = Dir::default();
        dir.insert_asset_text(Path::new(MODEL), LFS_POINTER);
        dir.insert_asset_text(Path::new(ATLAS), LFS_POINTER);
        let mut app = asset_app(Some(&dir));
        let server = app.world().resource::<AssetServer>();
        let assets = vec![
            server
                .load::<WorldAsset>(GltfAssetLabel::Scene(0).from_asset(MODEL))
                .untyped(),
            server
                .load::<WorldAsset>(GltfAssetLabel::Scene(0).from_asset(MISSING))
                .untyped(),
            load_table_texture(server, "masonry_base").untyped(),
        ];
        let kit = test_kit(assets);
        let paths = vec![
            format!("{MODEL}#Scene0"),
            format!("{MISSING}#Scene0"),
            ATLAS.to_owned(),
        ];
        wait_for(
            &mut app,
            |server| matches!(kit_status(&kit, server), KitStatus::Failed(failed) if failed == paths),
        );

        let mut lifecycle = KitLifecycle::default();
        let first = lifecycle.enter();
        assert_eq!(
            lifecycle.observe(first, KitStatus::Failed(paths.clone())),
            KitLifecycleAction::Diagnose(paths.clone())
        );
        assert_eq!(
            lifecycle.observe(first, KitStatus::Failed(paths)),
            KitLifecycleAction::AlreadyHandled
        );
        lifecycle.exit(first);
        let second = lifecycle.enter();
        assert_eq!(
            lifecycle.observe(second, KitStatus::Loading),
            KitLifecycleAction::KeepFallback
        );
    }

    #[test]
    fn kit_rejects_a_loaded_scene_with_a_failed_dependency() {
        const MODEL: &str = "dependent.gltf";
        let dir = Dir::default();
        dir.insert_asset_text(
            Path::new(MODEL),
            r#"{
                "asset":{"version":"2.0"},
                "scene":0, "scenes":[{"name":"RequiresAtlas","nodes":[0]}],
                "nodes":[{}]
            }"#,
        );
        let mut app = asset_app(Some(&dir));
        let scene = app
            .world()
            .resource::<AssetServer>()
            .load::<WorldAsset>(GltfAssetLabel::Scene(0).from_asset(MODEL));
        let kit = test_kit(vec![scene.clone().untyped()]);
        wait_for(&mut app, |server| {
            matches!(
                server.get_load_states(scene.id()),
                Some((
                    LoadState::Loaded,
                    _,
                    RecursiveDependencyLoadState::Failed(_)
                ))
            )
        });
        let server = app.world().resource::<AssetServer>();
        assert_eq!(
            kit_status(&kit, server),
            KitStatus::Failed(vec![format!("{MODEL}#Scene0")])
        );
    }

    #[test]
    fn pilot_preparation_leaves_materials_unchanged_when_a_scene_is_unavailable() {
        let mut meshes = Assets::<Mesh>::default();
        let mut world = World::new();
        world.spawn(Mesh3d(meshes.add(Cuboid::new(1.0, 1.0, 1.0))));
        let mut scenes = Assets::<WorldAsset>::default();
        let available = scenes.add(WorldAsset::new(world));
        let mut kit = test_kit(Vec::new());
        // Only the last scene that preparation needs is unavailable.
        for (name, low) in [
            ("hall_bay", available.clone()),
            ("tank", scenes.reserve_handle()),
        ] {
            kit.models.insert(
                name,
                LodPair {
                    medium: available.clone(),
                    low,
                },
            );
        }
        let mut images = Assets::<Image>::default();
        for &name in TEXTURES {
            kit.textures.insert(name, images.add(Image::default()));
        }

        let mut materials = Assets::<StandardMaterial>::default();
        let fallback_color = Color::srgb(0.2, 0.3, 0.4);
        let fallback = materials.add(StandardMaterial::from(fallback_color));

        let result = PilotKit::prepare(&kit, &scenes, &mut materials);

        assert_eq!(
            result.err().as_deref(),
            Some("Table kit tank Low needs one untransformed primitive")
        );
        assert_eq!(materials.len(), 1);
        assert_eq!(materials.get(&fallback).unwrap().base_color, fallback_color);
    }

    #[test]
    #[ignore = "requires hydrated Table kit Git LFS objects"]
    fn shipped_table_kit_loads_both_tiers_and_reuses_atlases() {
        let mut app = asset_app(None);
        let server = app.world().resource::<AssetServer>();
        let pilot_maps = ["masonry_base", "masonry_normal", "masonry_orm"]
            .map(|name| (name, load_table_texture(server, name)));
        let kit = load_kit(server);
        let again = load_kit(server);
        assert_eq!(kit.models.len(), 30);
        assert_eq!(kit.textures.len(), 6);
        for (name, handle) in pilot_maps {
            assert_eq!(kit.textures[name].id(), handle.id());
        }

        for (&name, pair) in &kit.models {
            let medium = pair.scene(KitTier::Medium);
            let low = pair.scene(KitTier::Low);
            assert_ne!(medium.id(), low.id());
            for (tier, directory) in [(KitTier::Medium, "medium"), (KitTier::Low, "low")] {
                let handle = pair.scene(tier);
                assert_eq!(handle.id(), again.models[name].scene(tier).id());
                assert_eq!(
                    handle.path().unwrap().to_string(),
                    format!("models/table/{directory}/{name}.glb#Scene0")
                );
            }
        }

        wait_for(&mut app, |server| match kit_status(&kit, server) {
            KitStatus::Loading => false,
            KitStatus::Ready => true,
            KitStatus::Failed(paths) => panic!("Table kit asset load failed: {paths:?}"),
        });
        let images = app.world().resource::<Assets<Image>>();
        for (&name, handle) in &kit.textures {
            assert_eq!(handle.id(), again.textures[name].id());
            let image = images.get(handle).expect("loaded atlas");
            let format = match name.rsplit_once('_').unwrap().1 {
                "base" => TextureFormat::Bc7RgbaUnormSrgb,
                "normal" => TextureFormat::Bc5RgUnorm,
                "orm" => TextureFormat::Bc7RgbaUnorm,
                suffix => panic!("unexpected atlas map suffix: {suffix}"),
            };
            assert_eq!(image.texture_descriptor.format, format);
            assert_eq!(image.texture_descriptor.mip_level_count, 12);
            let ImageSampler::Descriptor(sampler) = &image.sampler else {
                panic!("{name} has no atlas sampler");
            };
            assert!(matches!(sampler.address_mode_u, ImageAddressMode::Repeat));
            assert!(matches!(sampler.address_mode_v, ImageAddressMode::Repeat));
        }

        let scenes = app.world().resource::<Assets<WorldAsset>>();
        let mut materials = Assets::<StandardMaterial>::default();
        let pilot = PilotKit::prepare(&kit, scenes, &mut materials)
            .unwrap_or_else(|error| panic!("Table kit pilot preparation failed: {error}"));

        assert_eq!(materials.len(), 2);
        for [base, normal, orm] in [
            ["masonry_base", "masonry_normal", "masonry_orm"],
            ["metal_base", "metal_normal", "metal_orm"],
        ] {
            let base_texture = Some(&kit.textures[base]);
            let normal_texture = Some(&kit.textures[normal]);
            let orm_texture = Some(&kit.textures[orm]);
            let (_, material) = materials
                .iter()
                .find(|(_, material)| material.base_color_texture.as_ref() == base_texture)
                .unwrap_or_else(|| panic!("no pilot material uses {base} in its base color slot"));
            assert_eq!(
                material.normal_map_texture.as_ref(),
                normal_texture,
                "{base}"
            );
            assert_eq!(material.occlusion_texture.as_ref(), orm_texture, "{base}");
            assert_eq!(
                material.metallic_roughness_texture.as_ref(),
                orm_texture,
                "{base}"
            );
        }

        assert_hydrated_pilot_reentry(&pilot, &kit, app.world_mut(), &mut materials);
    }

    fn assert_hydrated_pilot_reentry(
        pilot: &PilotKit,
        kit: &TableKit,
        assets: &mut World,
        materials: &mut Assets<StandardMaterial>,
    ) {
        let table = builtin_table();
        let art = parse_table_art(TABLE_ART_RON, &table).unwrap();
        let cube = assets.resource_mut::<Assets<Mesh>>().add(Cuboid::default());
        let grey = materials.add(PLACE_GREY);
        let scenes = assets.resource::<Assets<WorldAsset>>();
        let mut world = World::new();
        let mut visit = || {
            let root = world.spawn(Transform::IDENTITY).id();
            let place = world
                .spawn((
                    PlaceView(Place::WeighHouse),
                    Mesh3d(cube.clone()),
                    MeshMaterial3d(grey.clone()),
                    ChildOf(root),
                ))
                .id();
            pilot
                .mount(&mut world.commands(), root, place, &art, &table)
                .unwrap();
            world.flush();

            let (entity, view) = world
                .query::<(Entity, &PlaceView)>()
                .single(&world)
                .unwrap();
            assert_eq!(entity, place);
            assert_eq!(view.0, Place::WeighHouse);
            let mut named = world.query::<(Entity, &Name)>();
            let mut unique_part = |name: &str| {
                let mut matches = named.iter(&world).filter(|(_, id)| id.as_str() == name);
                let (entity, _) = matches.next().unwrap_or_else(|| panic!("missing {name}"));
                assert!(matches.next().is_none(), "duplicate {name}");
                entity
            };
            let tank = unique_part("hanging_tank_pilot");
            let support = unique_part("hanging_tank_support");
            for (part, parent) in [(place, root), (tank, root), (support, tank)] {
                assert_eq!(world.get::<ChildOf>(part).unwrap().parent(), parent);
            }
            for part in [tank, support] {
                assert_eq!(world.get::<Pickable>(part), Some(&Pickable::IGNORE));
            }

            let ids = [
                (place, "hall_bay", "masonry_base"),
                (tank, "tank", "metal_base"),
                (support, "pipe", "metal_base"),
            ]
            .map(|(part, module, atlas)| {
                let mesh = &world.get::<Mesh3d>(part).unwrap().0;
                let material = &world
                    .get::<MeshMaterial3d<StandardMaterial>>(part)
                    .unwrap()
                    .0;
                let scene = &scenes.get(&kit.models[module].medium).unwrap().world;
                let medium = scene.try_query::<&Mesh3d>().unwrap().single(scene).unwrap();
                assert_eq!(mesh.id(), medium.0.id(), "{module}");
                assert_eq!(
                    materials.get(material).unwrap().base_color_texture.as_ref(),
                    Some(&kit.textures[atlas]),
                    "{module}"
                );
                (mesh.id(), material.id())
            });

            world.despawn(root);
            for part in [place, tank, support] {
                assert!(world.get_entity(part).is_err());
            }
            ids
        };
        let first = visit();
        assert_eq!(visit(), first);
    }

    fn test_kit(assets: Vec<UntypedHandle>) -> TableKit {
        TableKit {
            models: BTreeMap::new(),
            textures: BTreeMap::new(),
            assets,
        }
    }

    fn asset_app(dir: Option<&Dir>) -> App {
        let mut app = App::new();
        if let Some(dir) = dir {
            let reader = MemoryAssetReader { root: dir.clone() };
            app.register_asset_source(
                AssetSourceId::Default,
                AssetSourceBuilder::new(move || Box::new(reader.clone())),
            );
        }
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin {
                file_path: concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets").to_owned(),
                ..default()
            },
            WorldSerializationPlugin,
            MeshPlugin,
            GltfPlugin::default(),
        ))
        .init_asset::<Image>()
        .init_asset::<AnimationClip>()
        .insert_resource(CompressedImageFormatSupport(CompressedImageFormats::BC))
        .register_asset_loader(ImageLoader::new(CompressedImageFormats::BC));
        if dir.is_some() {
            app.world()
                .resource::<GltfExtensionHandlers>()
                .0
                .write_blocking()
                .push(Box::new(SceneAtlasDependency));
        }
        app.finish();
        app.cleanup();
        app
    }

    fn wait_for(app: &mut App, mut loaded: impl FnMut(&AssetServer) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            app.update();
            if loaded(app.world().resource::<AssetServer>()) {
                return;
            }
            assert!(Instant::now() < deadline, "Table kit asset load timed out");
            thread::sleep(Duration::from_millis(1));
        }
    }

    struct SceneAtlasDependency;

    impl GltfExtensionHandler for SceneAtlasDependency {
        fn dyn_clone(&self) -> Box<dyn ErasedGltfExtensionHandler> {
            Box::new(Self)
        }

        fn on_scene_completed(
            &mut self,
            context: &mut LoadContext<'_>,
            scene: &gltf::Scene<'_>,
            _root: Entity,
            world: &mut World,
        ) {
            if scene.name() == Some("RequiresAtlas") {
                world.insert_resource(RequiredAtlas {
                    _image: context.load("missing.ktx2"),
                });
            }
        }
    }

    #[derive(Resource)]
    struct RequiredAtlas {
        _image: Handle<Image>,
    }
}
