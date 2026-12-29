//! The gardens fitted into a city through the real glTF loader: files written by the tests and
//! served from memory, so a test can leave one out or hold one back.

use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use bevy::{
    asset::{
        AssetPath, LoadContext,
        io::{
            AssetReader, AssetReaderError, AssetSourceBuilder, PathStream, Reader,
            memory::{Dir, MemoryAssetReader},
        },
    },
    camera::{
        Hdr,
        primitives::Aabb,
        visibility::{NoFrustumCulling, VisibilityRange},
    },
    core_pipeline::{
        prepass::{DepthPrepass, MotionVectorPrepass, NormalPrepass},
        tonemapping::Tonemapping,
    },
    ecs::{schedule::SingleThreadedExecutor, system::RunSystemOnce},
    gltf::{
        GltfMaterial, GltfPlugin,
        extensions::{ErasedGltfExtensionHandler, GltfExtensionHandler, GltfExtensionHandlers},
        gltf,
    },
    image::{CompressedImageFormatSupport, CompressedImageFormats, ImageLoader},
    light::{EnvironmentMapLight, NotShadowCaster, TransmittedShadowReceiver},
    mesh::{
        Indices, MeshAttributeCompressionFlags, MeshPlugin, MeshTag, MeshVertexBufferLayoutRef,
        MeshVertexBufferLayouts, PrimitiveTopology, VertexAttributeValues, morph::MorphAttributes,
    },
    pbr::{DistanceFog, ScreenSpaceAmbientOcclusion, gltf::standard_material_from_gltf_material},
    render::{camera::TemporalJitter, render_resource::TextureFormat, view::Msaa},
    state::app::StatesPlugin,
    tasks::futures_lite::future::yield_now,
    time::TimeUpdateStrategy,
    world_serialization::WorldSerializationPlugin,
};
use gt_gpu::{PipelineBacklog, WarmUpRules};
use serde_json::{Value, json};

use super::{
    casting::OWN_SHADE,
    changing::ChangesInTime,
    layout::{Refusal, fixtures},
    planting::{GardenDecoration, SpeciesMeshes},
    swap::{CloseLoad, Fitted, GardenBytes, LateSpecies, OutgoingBed, Uprooted},
    tests::{INFILL_COVER, count, hidden_modules, shown_replacements, stand_the_city},
    warming::{PipelineSample, three_corners},
    *,
};
use crate::{
    AetherfallPlugin,
    home::art::{
        city::{GARDENS_FOLDER, GARDENS_SOURCE, GardenReplacement, MemoryMoment, ModuleDigest},
        water::{ShaderReport, StoneMaterial},
    },
    tests::Scratch,
};

pub(super) use crate::tests::logged_by;

/// How long a test waits for loads, which run off the main thread.
const DEADLINE: Duration = Duration::from_secs(20);
/// Frames given to a gardens that must not change, after everything else has arrived.
const QUIET_FRAMES: usize = 10;
/// The time one frame of these tests takes.
pub(super) const TEST_FRAME: Duration = Duration::from_millis(100);
/// The map the replaced `infill` binds, in the folder beside its own.
pub(super) const INFILL_MAP: &str = "replacements/maps/ashlar-colour.ktx2";
/// The modules the fixture release supersedes: `planting` stays for its flower.
pub(super) const SUPERSEDED: [&str; 3] = ["garden-09-cypress", "grove-0-0", "infill"];
pub(super) const REPLACED: [&str; 2] = ["grove-0-0", "infill"];

/// A 1x1 sRGB KTX2 image.
fn ktx2() -> Vec<u8> {
    let mut bytes = vec![
        0xAB, b'K', b'T', b'X', b' ', b'2', b'0', 0xBB, b'\r', b'\n', 0x1A, b'\n',
    ];
    // R8G8B8A8_SRGB, type size, width, height, depth, layers, faces, levels, no
    // supercompression; then the descriptor at 104, 28 bytes long, and no key or value data.
    for word in [43_u32, 1, 1, 1, 0, 0, 1, 1, 0, 104, 28, 0, 0] {
        bytes.extend(word.to_le_bytes());
    }
    // No supercompression data; level 0 is the 4 bytes at 132.
    for long in [0_u64, 0, 132, 4, 4] {
        bytes.extend(long.to_le_bytes());
    }
    // The descriptor: its length, a basic block of version 2 and 24 bytes, RGB with BT.709
    // primaries and the sRGB transfer, texels of one pixel, 4 bytes a plane.
    bytes.extend(28_u32.to_le_bytes());
    bytes.extend(0_u32.to_le_bytes());
    bytes.extend(2_u16.to_le_bytes());
    bytes.extend(24_u16.to_le_bytes());
    bytes.extend([1, 1, 2, 0, 0, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0]);
    bytes.extend([200, 120, 40, 255]);
    bytes
}

/// Where a model's first material takes its colour map from.
enum ColourMap<'a> {
    None,
    Inside(&'a [u8]),
    Beside(&'a str),
}

/// A GLB of one node with a triangle for each of the named materials.
fn glb(materials: &[&str], map: ColourMap<'_>) -> Vec<u8> {
    let mut binary: Vec<u8> = [[0.0_f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]
        .iter()
        .flatten()
        .chain([0.0_f32, 0.0, 1.0, 0.0, 0.0, 1.0].iter())
        .flat_map(|value| value.to_le_bytes())
        .collect();
    let mut views = vec![
        json!({"buffer": 0, "byteOffset": 0, "byteLength": 36}),
        json!({"buffer": 0, "byteOffset": 36, "byteLength": 24}),
    ];
    let image = match map {
        ColourMap::None => None,
        ColourMap::Inside(bytes) => {
            views.push(json!({"buffer": 0, "byteOffset": binary.len(), "byteLength": bytes.len()}));
            binary.extend(bytes);
            Some(json!({"mimeType": "image/ktx2", "bufferView": 2}))
        }
        ColourMap::Beside(uri) => Some(json!({"mimeType": "image/ktx2", "uri": uri})),
    };
    let mut named: Vec<Value> = materials.iter().map(|name| json!({"name": name})).collect();
    let primitives: Vec<Value> = (0..materials.len())
        .map(|material| {
            json!({"attributes": {"POSITION": 0, "TEXCOORD_0": 1}, "material": material})
        })
        .collect();
    let mut document = json!({
        "asset": {"version": "2.0"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"name": "module", "mesh": 0}],
        "meshes": [{"primitives": primitives}],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3",
             "min": [0, 0, 0], "max": [1, 1, 0]},
            {"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC2"},
        ],
        "bufferViews": views,
        "buffers": [{"byteLength": binary.len()}],
    });
    if let Some(image) = image {
        named[0]["pbrMetallicRoughness"] = json!({"baseColorTexture": {"index": 0}});
        document["images"] = json!([image]);
        document["textures"] = json!([{"source": 0}]);
    }
    document["materials"] = named.into();
    container(document.to_string().into_bytes(), binary)
}

/// The GLB container of a JSON chunk and a binary chunk.
pub(super) fn container(mut text: Vec<u8>, mut binary: Vec<u8>) -> Vec<u8> {
    text.resize(text.len().next_multiple_of(4), b' ');
    binary.resize(binary.len().next_multiple_of(4), 0);
    let length = 12 + 8 + text.len() + 8 + binary.len();
    let mut bytes = b"glTF".to_vec();
    bytes.extend(2_u32.to_le_bytes());
    bytes.extend((length as u32).to_le_bytes());
    for (kind, chunk) in [(b"JSON", text), (b"BIN\0", binary)] {
        bytes.extend((chunk.len() as u32).to_le_bytes());
        bytes.extend(kind);
        bytes.extend(chunk);
    }
    bytes
}

/// The fixture release with real models: the species with a KTX2 map inside, the replacements
/// with the given materials of `infill` and a KTX2 map beside them.
pub(super) fn release_with_models(scratch: &Scratch, infill: &[&str]) -> PathBuf {
    let folder = scratch.0.join(GARDENS_FOLDER);
    fixtures::write_release(&folder);
    let map = ktx2();
    for tier in Tier::EVERY_PLANT {
        for species in fixtures::SPECIES {
            fixtures::write(
                &folder,
                &layout::species_file(tier, species),
                &glb(&[species], ColourMap::Inside(&map)),
            );
        }
    }
    fixtures::write(&folder, INFILL_MAP, &map);
    let replacements = [
        ("grove-0-0", glb(&["Grove | Olive"], ColourMap::None)),
        (
            "infill",
            glb(infill, ColourMap::Beside("../maps/ashlar-colour.ktx2")),
        ),
    ];
    let mut subtractions = fixtures::subtractions();
    for (module, bytes) in replacements {
        fixtures::write(
            &folder,
            &format!("replacements/detail/{module}.glb"),
            &bytes,
        );
        for entry in subtractions["detail"].as_array_mut().expect("a list") {
            if entry["module"] == module {
                entry["replacement_sha256"] = fixtures::sha256(&bytes).into();
            }
        }
    }
    fixtures::write(
        &folder,
        "subtractions.json",
        subtractions.to_string().as_bytes(),
    );
    fixtures::seal(&folder);
    folder
}

/// `release_with_models` with the close tier and its shares of light.
pub(super) fn release_with_close_models(scratch: &Scratch) -> PathBuf {
    let folder = release_with_models(scratch, &[INFILL_COVER]);
    let layout = fixtures::close_layout().to_string();
    fixtures::write(&folder, "garden-layout.json", layout.as_bytes());
    fixtures::write(&folder, &close_file(), &close_model());
    fixtures::seal(&folder);
    folder
}

/// `release_with_close_models` with a close mesh of `OTHER_SPECIES` too.
fn release_with_two_close_models(scratch: &Scratch) -> PathBuf {
    let folder = release_with_close_models(scratch);
    let layout = fixtures::two_close_layout().to_string();
    fixtures::write(&folder, "garden-layout.json", layout.as_bytes());
    let model = glb(&[fixtures::OTHER_SPECIES], ColourMap::Inside(&ktx2()));
    fixtures::write(&folder, &other_close_file(), &model);
    fixtures::seal(&folder);
    folder
}

pub(super) fn close_file() -> String {
    layout::species_file(Tier::Close, fixtures::CLOSE_SPECIES)
}

fn other_close_file() -> String {
    layout::species_file(Tier::Close, fixtures::OTHER_SPECIES)
}

fn middle_file() -> String {
    layout::species_file(Tier::Middle, fixtures::CLOSE_SPECIES)
}

/// `release_with_close_models` with a middle form of `CLOSE_SPECIES`.
fn release_with_a_middle_model(scratch: &Scratch) -> PathBuf {
    let folder = release_with_close_models(scratch);
    let layout = fixtures::middle_layout().to_string();
    fixtures::write(&folder, "garden-layout.json", layout.as_bytes());
    fixtures::write(&folder, &middle_file(), &close_model());
    fixtures::seal(&folder);
    folder
}

fn close_model() -> Vec<u8> {
    glb(&[fixtures::CLOSE_SPECIES], ColourMap::Inside(&ktx2()))
}

fn files_under(root: &Path, folder: &Path, files: &mut Vec<String>) {
    for entry in std::fs::read_dir(folder).expect("a folder").flatten() {
        let path = entry.path();
        if path.is_dir() {
            files_under(root, &path, files);
        } else {
            let file = path.strip_prefix(root).expect("inside");
            files.push(file.to_string_lossy().into_owned());
        }
    }
}

/// What the gardens' source does not serve at once.
#[derive(Default)]
pub(super) struct Source<'a> {
    pub(super) absent: &'a [&'a str],
    pub(super) held: &'a [&'a str],
}

/// Serves a release from memory, answering for a held file only once it is let go.
#[derive(Clone)]
pub(super) struct HeldReader {
    files: MemoryAssetReader,
    held: Arc<Mutex<BTreeSet<PathBuf>>>,
    reads: Arc<Mutex<Vec<PathBuf>>>,
}

impl HeldReader {
    /// The files of the release in `folder`, as `source` serves them.
    pub(super) fn serving(folder: &Path, source: &Source<'_>) -> Self {
        let memory = Dir::default();
        let mut files = Vec::new();
        files_under(folder, folder, &mut files);
        for file in files
            .iter()
            .filter(|file| !source.absent.contains(&file.as_str()))
        {
            let bytes = std::fs::read(folder.join(file)).expect("a release file");
            memory.insert_asset(Path::new(file), bytes);
        }
        Self {
            files: MemoryAssetReader { root: memory },
            held: Arc::new(Mutex::new(source.held.iter().map(PathBuf::from).collect())),
            reads: Arc::default(),
        }
    }

    fn holds(&self, path: &Path) -> bool {
        self.held.lock().expect("the held files").contains(path)
    }

    pub(super) fn times_read(&self, file: &str) -> usize {
        let reads = self.reads.lock().expect("the reads");
        reads
            .iter()
            .filter(|read| **read == Path::new(file))
            .count()
    }

    pub(super) fn let_go(&self, file: &str) {
        self.held
            .lock()
            .expect("the held files")
            .remove(Path::new(file));
    }

    /// Answers the reads of `file` that are still to come with `bytes`.
    fn serve(&self, file: &str, bytes: &[u8]) {
        self.files
            .root
            .insert_asset(Path::new(file), bytes.to_vec());
    }
}

impl AssetReader for HeldReader {
    async fn read<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        while self.holds(path) {
            yield_now().await;
        }
        self.reads.lock().expect("the reads").push(path.to_owned());
        self.files.read(path).await
    }

    async fn read_meta<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        self.files.read_meta(path).await
    }

    async fn read_directory<'a>(
        &'a self,
        path: &'a Path,
    ) -> Result<Box<PathStream>, AssetReaderError> {
        self.files.read_directory(path).await
    }

    async fn is_directory<'a>(&'a self, path: &'a Path) -> Result<bool, AssetReaderError> {
        self.files.is_directory(path).await
    }
}

/// A city with the fixture's modules and the gardens' systems over the real glTF loader, with the
/// Gardens row on High.
pub(super) fn city_with_gardens(folder: &Path, source: Source<'_>) -> (App, HeldReader) {
    city_with_gardens_in(App::new(), folder, source)
}

/// `city_with_gardens` built into `app`, which may have registered asset sources of its own.
pub(super) fn city_with_gardens_in(
    mut app: App,
    folder: &Path,
    source: Source<'_>,
) -> (App, HeldReader) {
    let reader = HeldReader::serving(folder, &source);
    let served = reader.clone();
    app.register_asset_source(
        GARDENS_SOURCE,
        AssetSourceBuilder::new(move || Box::new(served.clone())),
    );
    app.add_plugins((
        MinimalPlugins,
        StatesPlugin,
        AssetPlugin::default(),
        WorldSerializationPlugin,
        MeshPlugin,
        GltfPlugin::default(),
    ))
    .insert_resource(TimeUpdateStrategy::ManualDuration(TEST_FRAME))
    .init_asset::<Image>()
    .init_asset::<StandardMaterial>()
    .init_asset::<GardenMaterial>()
    .init_asset::<AnimationClip>()
    .register_type::<MeshMaterial3d<StandardMaterial>>()
    .insert_resource(CompressedImageFormatSupport(CompressedImageFormats::BC))
    .register_asset_loader(ImageLoader::new(CompressedImageFormats::BC))
    .insert_state(AppState::Home)
    .insert_resource(GardenFolder(Ok(folder.to_owned())));
    add_wind_clock(&mut app);
    add_planting(&mut app, false);
    // Files load on other threads in real time, so the close meshes get all the game time that
    // passes meanwhile; the tests of the limit set it.
    app.insert_resource(CloseWaitLimit(f32::INFINITY));
    run_the_logging_schedules_on_this_thread(&mut app);
    app.world()
        .resource::<GltfExtensionHandlers>()
        .0
        .write_blocking()
        .push(Box::new(PbrStandIn));
    app.finish();
    app.cleanup();
    stand_the_city(&mut app);
    choose(&mut app, GardenChoice::High);
    (app, reader)
}

/// All tests share one task pool, and a thread that waits there runs systems of other apps: their
/// lines would land in the log that `logged_by` takes on that thread. Keep the release check in
/// `PreUpdate` and the later planting and fitting logs on the thread that runs the app.
pub(super) fn run_the_logging_schedules_on_this_thread(app: &mut App) {
    app.edit_schedule(PreUpdate, |schedule| {
        schedule.set_executor(SingleThreadedExecutor::new());
    });
    app.edit_schedule(Update, |schedule| {
        schedule.set_executor(SingleThreadedExecutor::new());
    });
    app.edit_schedule(PostUpdate, |schedule| {
        schedule.set_executor(SingleThreadedExecutor::new());
    });
}

/// Gives each glTF material and primitive the `StandardMaterial` that `PbrPlugin` gives them,
/// which cannot be added without a renderer.
#[derive(Clone)]
struct PbrStandIn;

impl GltfExtensionHandler for PbrStandIn {
    fn dyn_clone(&self) -> Box<dyn ErasedGltfExtensionHandler> {
        Box::new(self.clone())
    }

    fn on_material(
        &mut self,
        load_context: &mut LoadContext<'_>,
        _gltf_material: &gltf::Material,
        _material: Handle<GltfMaterial>,
        material_asset: &GltfMaterial,
        material_label: &str,
    ) {
        load_context.add_labeled_asset(
            format!("{material_label}/std"),
            standard_material_from_gltf_material(material_asset),
        );
    }

    fn on_spawn_mesh_and_material(
        &mut self,
        load_context: &mut LoadContext<'_>,
        _primitive: &gltf::Primitive,
        _mesh: &gltf::Mesh,
        _material: &gltf::Material,
        entity: &mut EntityWorldMut,
        material_label: &str,
    ) {
        let surface =
            load_context.get_label_handle::<StandardMaterial>(format!("{material_label}/std"));
        entity.insert(MeshMaterial3d(surface));
    }
}

pub(super) fn choose(app: &mut App, choice: GardenChoice) {
    app.world_mut().resource_mut::<GardenRow>().0 = choice;
}

pub(super) fn run_until(app: &mut App, what: &str, mut done: impl FnMut(&mut App) -> bool) {
    let deadline = Instant::now() + DEADLINE;
    while !done(app) {
        assert!(Instant::now() < deadline, "{what} never happened");
        app.update();
    }
}

pub(super) fn fit(app: &mut App) {
    run_until(app, "the fit", |app| count::<Fitted>(app) > 0);
}

pub(super) fn refusal(app: &mut App) -> Refusal {
    run_until(app, "a refusal", |app| {
        matches!(
            app.world().resource::<GardenState>().release,
            ReleaseCheck::Refused(_)
        )
    });
    match &app.world().resource::<GardenState>().release {
        ReleaseCheck::Refused(error) => error.refusal(),
        _ => unreachable!("the run ended on a refusal"),
    }
}

pub(super) fn refused_error(app: &App) -> GardenError {
    match &app.world().resource::<GardenState>().release {
        ReleaseCheck::Refused(error) => error.clone(),
        _ => panic!("the gardens are not refused"),
    }
}

/// Every module of the city is as the city left it, and nothing of the gardens stands.
fn assert_the_city_is_as_it_was(app: &mut App) {
    assert_eq!(hidden_modules(app), Vec::<String>::new());
    assert_eq!(count::<GardenReplacement>(app), 0);
    assert_eq!(count::<GardenBed>(app), 0);
    assert_eq!(count::<GardenRoot>(app), 0);
    assert_eq!(count::<GardenDecoration>(app), 0);
    let world = app.world_mut();
    let modules = world
        .query_filtered::<&Visibility, With<ModuleDigest>>()
        .iter(world)
        .map(|visibility| assert_eq!(*visibility, Visibility::Inherited))
        .count();
    assert_eq!(modules, 5);
    assert!(app.world().resource::<GardenSpecies>().0.is_empty());
    assert!(app.world().resource::<GardenScenes>().0.is_empty());
}

pub(super) fn garden_root_shown(app: &mut App) -> bool {
    let world = app.world_mut();
    world
        .query_filtered::<&Visibility, With<GardenRoot>>()
        .iter(world)
        .any(|visibility| *visibility == Visibility::Inherited)
}

#[test]
fn the_originals_go_and_the_replacements_and_plants_come_and_off_swaps_back() {
    let scratch = Scratch::new("gardens-swap");
    let folder = release_with_models(&scratch, &[INFILL_COVER, "Stone"]);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());

    fit(&mut app);
    assert!(garden_root_shown(&mut app));
    assert_eq!(hidden_modules(&mut app), SUPERSEDED);
    assert_eq!(shown_replacements(&mut app), REPLACED);
    assert!(app.world().resource::<GardenState>().weighed.is_some());

    choose(&mut app, GardenChoice::Off);
    app.update();
    app.update();
    assert_the_city_is_as_it_was(&mut app);

    choose(&mut app, GardenChoice::High);
    fit(&mut app);
    assert_eq!(hidden_modules(&mut app), SUPERSEDED);
}

#[test]
fn a_change_of_quality_replants_without_bringing_the_originals_back() {
    let scratch = Scratch::new("gardens-swap-quality");
    let folder = release_with_models(&scratch, &[INFILL_COVER]);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    fit(&mut app);

    choose(&mut app, GardenChoice::Low);
    app.update();

    assert_eq!(count::<GardenDecoration>(&mut app), fixtures::PLANTS.len());
    assert!(garden_root_shown(&mut app));
    assert_eq!(hidden_modules(&mut app), SUPERSEDED);
    assert_eq!(shown_replacements(&mut app), REPLACED);
}

/// Every species and replacement the gardens asked for is loaded with its maps, but for the
/// replacements of `without_maps`, which need only their own file.
pub(super) fn files_loaded_but_the_maps_of(app: &App, without_maps: &[&str]) -> bool {
    species_loaded(app, &Tier::ALL) && scenes_loaded_but_the_maps_of(app, without_maps)
}

/// Every replacement and every species mesh but the close ones is loaded with its maps.
pub(super) fn files_loaded_but_the_close_meshes(app: &App) -> bool {
    species_loaded(app, &Tier::EVERY_PLANT) && scenes_loaded_but_the_maps_of(app, &[])
}

fn is_loaded(app: &App, meshes: &SpeciesMeshes) -> bool {
    let server = app.world().resource::<AssetServer>();
    server.is_loaded_with_dependencies(&meshes.mesh)
        && meshes
            .surface
            .as_ref()
            .is_some_and(|surface| server.is_loaded_with_dependencies(surface))
}

/// The gardens have asked for species meshes, and each of them in `tiers` is loaded.
fn species_loaded(app: &App, tiers: &[Tier]) -> bool {
    let species = &app.world().resource::<GardenSpecies>().0;
    !species.is_empty()
        && species
            .iter()
            .filter(|((tier, _), _)| tiers.contains(tier))
            .all(|(_, meshes)| is_loaded(app, meshes))
}

fn scenes_loaded_but_the_maps_of(app: &App, without_maps: &[&str]) -> bool {
    let world = app.world();
    let server = world.resource::<AssetServer>();
    let scenes = &world.resource::<GardenScenes>().0;
    !scenes.is_empty()
        && scenes.iter().all(|(module, scene)| {
            if without_maps.contains(&module.as_str()) {
                server.load_state(scene).is_loaded()
            } else {
                server.is_loaded_with_dependencies(scene)
            }
        })
}

/// Every file is in but `INFILL_MAP`: only from then on does a frame without a swap show that the
/// gardens wait for that map.
fn all_but_the_infill_map_loaded(app: &App) -> bool {
    files_loaded_but_the_maps_of(app, &["infill"])
}

#[test]
fn nothing_changes_until_the_last_file_arrives_and_then_everything_does_in_one_frame() {
    let scratch = Scratch::new("gardens-swap-held");
    let folder = release_with_models(&scratch, &[INFILL_COVER]);
    let held = Source {
        held: &[INFILL_MAP],
        ..default()
    };
    let (mut app, source) = city_with_gardens(&folder, held);

    run_until(&mut app, "every file but the held map", |app| {
        count::<MeshMaterial3d<StandardMaterial>>(app) >= 2 && all_but_the_infill_map_loaded(app)
    });
    for _ in 0..QUIET_FRAMES {
        app.update();
        assert!(!garden_root_shown(&mut app));
        assert_eq!(hidden_modules(&mut app), Vec::<String>::new());
        assert_eq!(shown_replacements(&mut app), Vec::<String>::new());
    }

    source.let_go(INFILL_MAP);
    run_until(&mut app, "the fit", |app| {
        let fitted = count::<Fitted>(app) > 0;
        assert_eq!(garden_root_shown(app), fitted);
        assert_eq!(!hidden_modules(app).is_empty(), fitted);
        assert_eq!(!shown_replacements(app).is_empty(), fitted);
        fitted
    });
    assert_eq!(hidden_modules(&mut app), SUPERSEDED);
    assert_eq!(shown_replacements(&mut app), REPLACED);
}

/// `city_with_gardens` under the weathered stone as a launch without a settings file has it, which
/// takes the replacements' stone meshes.
fn city_with_stone(folder: &Path, source: Source<'_>) -> (App, HeldReader) {
    let (mut app, reader) = city_with_gardens(folder, source);
    let flags = crate::args::parse(&[]).expect("no flags");
    AetherfallPlugin::add_city_stone(&mut app, &flags);
    (app, reader)
}

/// What the fitted gardens of a fresh release weigh without the stone.
fn plain_weight() -> Option<GardenBytes> {
    let scratch = Scratch::new("gardens-swap-plain-weight");
    let folder = release_with_models(&scratch, &[INFILL_COVER]);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    fit(&mut app);
    app.world().resource::<GardenState>().weighed
}

#[test]
fn a_weathered_replacement_is_swapped_in_only_with_its_textures() {
    let scratch = Scratch::new("gardens-swap-stone");
    let folder = release_with_models(&scratch, &[INFILL_COVER]);
    let held = Source {
        held: &[INFILL_MAP],
        ..default()
    };
    let (mut app, source) = city_with_stone(&folder, held);

    run_until(
        &mut app,
        "the stone and every file but the held map",
        |app| count::<MeshMaterial3d<StoneMaterial>>(app) > 0 && all_but_the_infill_map_loaded(app),
    );
    for _ in 0..QUIET_FRAMES {
        app.update();
        assert_nothing_has_swapped(&mut app);
    }

    source.let_go(INFILL_MAP);
    fit(&mut app);

    assert_eq!(shown_replacements(&mut app), REPLACED);
    assert_eq!(
        app.world().resource::<GardenState>().weighed,
        plain_weight()
    );
}

#[test]
fn files_that_arrive_after_off_leave_nothing_over() {
    let scratch = Scratch::new("gardens-swap-late");
    let folder = release_with_models(&scratch, &[INFILL_COVER]);
    let held = Source {
        held: &[INFILL_MAP],
        ..default()
    };
    let (mut app, source) = city_with_gardens(&folder, held);
    run_until(
        &mut app,
        "the plants and every file but the held map",
        |app| count::<GardenDecoration>(app) > 0 && all_but_the_infill_map_loaded(app),
    );
    // The gardens' own load of the map, kept so that it still ends once they have let go.
    let map: Handle<Image> = app
        .world()
        .resource::<AssetServer>()
        .load(AssetPath::from(INFILL_MAP).with_source(GARDENS_SOURCE));

    choose(&mut app, GardenChoice::Off);
    app.update();
    source.let_go(INFILL_MAP);
    run_until(&mut app, "the late map", |app| {
        app.world()
            .resource::<AssetServer>()
            .load_state(&map)
            .is_loaded()
    });
    for _ in 0..QUIET_FRAMES {
        app.update();
    }

    assert_the_city_is_as_it_was(&mut app);
    assert!(matches!(
        app.world().resource::<GardenState>().release,
        ReleaseCheck::Ready(_)
    ));
}

#[test]
fn a_city_the_release_was_not_fitted_to_stays_whole() {
    let scratch = Scratch::new("gardens-swap-other-module");
    let folder = release_with_models(&scratch, &[INFILL_COVER]);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    let world = app.world_mut();
    for mut digest in world.query::<&mut ModuleDigest>().iter_mut(world) {
        digest.0 = "0".repeat(64);
    }

    assert_eq!(refusal(&mut app), Refusal::Invalid);
    app.update();

    assert!(matches!(refused_error(&app), GardenError::Plan(_)));
    assert_the_city_is_as_it_was(&mut app);
}

#[test]
fn a_replacement_without_its_flower_refuses_the_swap() {
    let scratch = Scratch::new("gardens-swap-flower");
    let folder = release_with_models(&scratch, &["Stone"]);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());

    assert_eq!(refusal(&mut app), Refusal::Invalid);
    app.update();

    assert_eq!(
        refused_error(&app),
        GardenError::LostCover {
            module: "infill".to_owned(),
            cover: INFILL_COVER.to_owned(),
        }
    );
    assert_the_city_is_as_it_was(&mut app);
}

#[test]
fn a_missing_map_refuses_the_swap_and_names_it() {
    let scratch = Scratch::new("gardens-swap-missing-map");
    let folder = release_with_models(&scratch, &[INFILL_COVER]);
    let without_the_map = Source {
        absent: &[INFILL_MAP],
        ..default()
    };
    let (mut app, _source) = city_with_gardens(&folder, without_the_map);

    assert_eq!(refusal(&mut app), Refusal::Invalid);
    app.update();

    assert_eq!(
        refused_error(&app),
        GardenError::DoesNotLoad {
            first: format!("{GARDENS_SOURCE}://{INFILL_MAP}"),
            count: 1,
        }
    );
    assert_the_city_is_as_it_was(&mut app);
}

#[test]
fn a_species_with_a_ktx2_map_loads_and_wears_it() {
    let scratch = Scratch::new("gardens-swap-ktx2");
    let folder = release_with_models(&scratch, &[INFILL_COVER]);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());

    fit(&mut app);

    let species = app.world().resource::<GardenSpecies>();
    let meshes = &species.0[&(Tier::Detail, "cypress".to_owned())];
    let material = app
        .world()
        .resource::<Assets<GardenMaterial>>()
        .get(&meshes.material)
        .expect("the species material");
    let texture = material.base.base_color_texture.as_ref().expect("a map");
    let image = app
        .world()
        .resource::<Assets<Image>>()
        .get(texture)
        .expect("the map loaded");
    assert_eq!(
        image.texture_descriptor.format,
        TextureFormat::Rgba8UnormSrgb
    );
}

/// Stops or restarts game time. Files load on other threads in real time, so a test that waits
/// for them must not let a limit run on meanwhile.
pub(super) fn set_frame_time(app: &mut App, frame: Duration) {
    app.insert_resource(TimeUpdateStrategy::ManualDuration(frame));
}

/// Says `waiting` render pipelines are still compiling, as the render world would.
pub(super) fn compiling(app: &App, waiting: usize) {
    app.world().resource::<PipelineBacklog>().publish(waiting);
}

/// Nothing of the gardens shows and the city stands whole, whatever is planted behind the scenes.
pub(super) fn assert_nothing_has_swapped(app: &mut App) {
    assert!(!garden_root_shown(app));
    assert_eq!(hidden_modules(app), Vec::<String>::new());
    assert_eq!(shown_replacements(app), Vec::<String>::new());
}

fn assert_stays_unswapped(app: &mut App) {
    for _ in 0..QUIET_FRAMES {
        app.update();
        assert_nothing_has_swapped(app);
    }
}

pub(super) fn samples_drawn(app: &mut App) {
    run_until(app, "the samples", |app| count::<PipelineSample>(app) > 0);
}

/// The mesh of every species and tier the gardens have asked for, by its material.
fn species_draws(app: &App) -> BTreeMap<AssetId<GardenMaterial>, AssetId<Mesh>> {
    app.world()
        .resource::<GardenSpecies>()
        .0
        .values()
        .map(|meshes| (meshes.material.id(), meshes.mesh.id()))
        .collect()
}

/// What of a mesh picks its pipelines: its topology and its vertex layout.
fn drawn_like(
    mesh: &Mesh,
    layouts: &mut MeshVertexBufferLayouts,
) -> (PrimitiveTopology, MeshVertexBufferLayoutRef) {
    let layout = mesh.get_mesh_vertex_buffer_layout(layouts);
    (mesh.primitive_topology(), layout)
}

#[test]
fn nothing_swaps_while_a_pipeline_is_compiling() {
    let scratch = Scratch::new("gardens-warm-wait");
    let folder = release_with_models(&scratch, &[INFILL_COVER]);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    compiling(&app, 1);
    samples_drawn(&mut app);

    assert_stays_unswapped(&mut app);

    compiling(&app, 0);
    fit(&mut app);
    assert!(garden_root_shown(&mut app));
    assert_eq!(hidden_modules(&mut app), SUPERSEDED);
    assert_eq!(shown_replacements(&mut app), REPLACED);
}

#[test]
fn a_sample_of_every_species_and_tier_is_drawn_unseen_through_the_camera() {
    let scratch = Scratch::new("gardens-warm-samples");
    let folder = release_with_models(&scratch, &[INFILL_COVER]);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    compiling(&app, 1);
    samples_drawn(&mut app);
    app.update();

    let wanted = species_draws(&app);
    assert_eq!(
        wanted.len(),
        fixtures::SPECIES.len() * Tier::EVERY_PLANT.len()
    );
    let world = app.world_mut();
    let mut samples = world.query_filtered::<(
        &Mesh3d,
        &MeshMaterial3d<GardenMaterial>,
        &Visibility,
        &VisibilityRange,
        &Transform,
        Has<NoFrustumCulling>,
        Has<NotShadowCaster>,
        Has<ChildOf>,
    ), With<PipelineSample>>();
    let meshes = world.resource::<Assets<Mesh>>();
    let mut layouts = MeshVertexBufferLayouts::default();
    let mut drawn = BTreeSet::new();
    for (mesh, material, visibility, range, transform, unculled, shadowless, hung) in
        samples.iter(world)
    {
        let mesh = meshes.get(mesh).expect("the sample's mesh");
        let whole = meshes
            .get(wanted[&material.id()])
            .expect("the plant's mesh");
        assert_eq!(mesh.count_vertices(), 3, "it costs next to nothing to draw");
        assert_eq!(mesh.indices().map(Indices::len), Some(3));
        assert_eq!(
            drawn_like(mesh, &mut layouts),
            drawn_like(whole, &mut layouts),
            "it asks for its plant's pipelines"
        );
        drawn.insert(material.id());
        assert_eq!(*visibility, Visibility::Visible, "nothing hides a sample");
        assert!(unculled && !hung, "every view keeps it");
        assert!(!shadowless, "it casts, so the shadow pipeline is made too");
        assert!(
            !range.is_abrupt(),
            "a crossfade is part of the pipeline's key"
        );
        assert!(range.is_visible_at_all(0.0) && range.is_visible_at_all(100_000.0));
        assert!(
            transform.scale.max_element() <= 1e-3,
            "it covers no pixel: {}",
            transform.scale
        );
    }
    assert_eq!(drawn, wanted.keys().copied().collect());
    assert_eq!(samples.iter(world).count(), wanted.len());
}

/// The corner formats the plants' files have: places, normals, tangents, two maps and a colour.
fn many_corners() -> Mesh {
    let sphere = Sphere::new(1.0)
        .mesh()
        .uv(16, 8)
        .with_generated_tangents()
        .expect("a sphere has what tangents need");
    let corners = sphere.count_vertices();
    sphere
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, vec![[0.5_f32; 2]; corners])
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1.0_f32; 4]; corners])
}

#[test]
fn a_sample_needs_only_three_corners_of_a_large_mesh() {
    let whole = many_corners();
    let mut layouts = MeshVertexBufferLayouts::default();

    let corners = three_corners(&whole).expect("three corners");

    assert_eq!(corners.count_vertices(), 3);
    assert_eq!(corners.indices().map(Indices::len), Some(3));
    assert_eq!(
        drawn_like(&corners, &mut layouts),
        drawn_like(&whole, &mut layouts)
    );
}

#[test]
fn balanced_auto_packs_close_plants_but_manual_ultra_uses_the_full_profile() {
    use StartupGraphics::{Balanced, Compact, Full, High, Minimum};
    for (graphics, profile, packed) in [
        (Minimum, Full, true),
        (Compact, Full, true),
        (Balanced, Balanced, true),
        (Balanced, Full, false),
        (High, High, false),
        (Full, Full, false),
    ] {
        let close = |name| planting::species_compression(Tier::Close, name, graphics, profile);
        assert_eq!(
            close("cypress").is_some(),
            packed,
            "{graphics:?} {profile:?}"
        );
        assert!(close("bed-earth-p0p0").is_some());
        assert!(close("bed-moss-p0p0").is_some());
        assert!(
            planting::species_compression(Tier::Middle, "cypress", graphics, profile).is_none()
        );
    }
}

#[test]
fn only_close_sheets_pack_and_warm_the_same_layout() {
    use StartupGraphics::{Compact, Full};
    let name = "bed-earth-p0p0";
    for tier in [Tier::Middle, Tier::Detail, Tier::Distance] {
        assert!(planting::species_compression(tier, name, Compact, Full).is_none());
    }
    assert!(planting::species_compression(Tier::Close, "cypress", Full, Full).is_none());
    assert!(planting::species_compression(Tier::Close, "bed-other", Full, Full).is_none());
    for (sheet, coloured, weighted, stride) in [
        (name, true, true, 40),
        (name, true, false, 36),
        ("bed-moss-p0p0", false, false, 28),
    ] {
        let mut mesh = many_corners();
        let count = mesh.count_vertices();
        if coloured {
            mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1., 2., 4., 1.]; count]);
        } else {
            mesh.remove_attribute(Mesh::ATTRIBUTE_COLOR);
        }
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[-9.25, 11.5]; count]);
        if weighted {
            mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, vec![[0., 0.]; count]);
        } else {
            mesh.remove_attribute(Mesh::ATTRIBUTE_UV_1);
        }
        mesh.insert_attribute(Mesh::ATTRIBUTE_TANGENT, vec![[1., 0., 0., -1.]; count]);
        let before = mesh.clone();
        let packing =
            planting::species_compression(Tier::Close, sheet, Full, Full).expect("a close bed");
        mesh.compress_mesh(&packing).expect("supported formats");
        assert_eq!(mesh.get_vertex_size(), stride);
        for attr in [Mesh::ATTRIBUTE_POSITION, Mesh::ATTRIBUTE_UV_0] {
            assert_eq!(mesh.attribute(attr), before.attribute(attr));
        }
        assert!(matches!(mesh.indices(), Some(Indices::U16(_))));
        assert!(
            mesh.indices()
                .expect("packed indices")
                .iter()
                .eq(before.indices().expect("source indices").iter())
        );
        if weighted {
            assert!(matches!(mesh.attribute(Mesh::ATTRIBUTE_UV_1),
                Some(VertexAttributeValues::Float16x2(weights)) if weights[0].map(|v| v.to_f32()) == [0., 0.]));
        }
        assert!(matches!(mesh.attribute(Mesh::ATTRIBUTE_TANGENT),
            Some(VertexAttributeValues::Snorm16x2(tangents)) if tangents[0][1] < 0));
        if coloured {
            assert!(matches!(mesh.attribute(Mesh::ATTRIBUTE_COLOR),
                Some(VertexAttributeValues::Float16x4(colours)) if colours[0][2].to_f32() == 4.));
        }
        let sample = three_corners(&mesh).expect("no whole-sheet warm-up");
        assert_eq!(sample.count_vertices(), 3);
        let mut layouts = MeshVertexBufferLayouts::default();
        assert_eq!(
            drawn_like(&sample, &mut layouts),
            drawn_like(&mesh, &mut layouts)
        );
    }
}

#[test]
fn a_packed_sample_decodes_against_the_bounds_of_the_whole_group() {
    let mut group = many_corners();
    group.compress_positions().unwrap();
    let sample = three_corners(&group).expect("one triangle for a distant group");
    let positions = |mesh: &Mesh| match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(VertexAttributeValues::Snorm16x4(points)) => points[..3].to_vec(),
        _ => panic!("missing packed positions"),
    };
    assert_eq!(sample.count_vertices(), 3);
    assert_eq!(positions(&sample), positions(&group));
    assert_eq!(sample.final_aabb, group.final_aabb);
}

#[test]
fn packed_close_plants_still_warm_from_three_corners() {
    let mut whole = many_corners();
    let vertices = whole.count_vertices();
    whole.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![[5.5, 0.5, 0.0, 1.0]; vertices]);
    let original = whole.get_vertex_buffer_size();
    let args = planting::species_compression(
        Tier::Close,
        "cypress",
        StartupGraphics::Compact,
        StartupGraphics::Full,
    )
    .unwrap();
    whole.compress_mesh(&args).unwrap();
    assert_eq!(whole.get_vertex_buffer_size(), vertices * 44);
    assert_eq!(original, vertices * 72);
    assert!(matches!(whole.indices(), Some(Indices::U16(_))));
    let Some(VertexAttributeValues::Float16x4(colors)) = whole.attribute(Mesh::ATTRIBUTE_COLOR)
    else {
        panic!("bright vertex colors must retain their range");
    };
    assert_eq!(colors[0][0].to_f32().to_bits(), 5.5_f32.to_bits());
    let mut layouts = MeshVertexBufferLayouts::default();
    let corners = three_corners(&whole).expect("a small sample for a packed plant");
    assert_eq!(corners.count_vertices(), 3);
    assert_eq!(
        drawn_like(&corners, &mut layouts),
        drawn_like(&whole, &mut layouts)
    );
}

/// No Settings plugin in the real-loader fixture. Select the corresponding
/// default through the regular row reader before the next planting.
fn request_profile(app: &mut App, profile: StartupGraphics) {
    use bevy::ecs::system::RunSystemOnce;

    app.insert_resource(profile);
    app.world_mut()
        .run_system_once(read_the_gardens_row)
        .unwrap();
    app.update();
}

#[test]
fn garden_switch_reuses_shared_files_and_releases_unselected_tiers() {
    use StartupGraphics::{Full, Minimum};

    let scratch = Scratch::new("gardens-share-on-switch");
    let folder = release_with_two_close_models(&scratch);
    let (mut app, source) = city_with_gardens(&folder, Source::default());
    let shared = layout::species_file(Tier::Detail, "cypress");
    let optional = layout::species_file(Tier::Detail, "dandelion");
    for (profile, optional_reads) in [(Minimum, 0), (Full, 1), (Minimum, 1)] {
        request_profile(&mut app, profile);
        fit(&mut app);
        let species = app.world().resource::<GardenSpecies>();
        assert_eq!(source.times_read(&shared), 1, "{profile} tree");
        assert_eq!(
            source.times_read("replacements/detail/infill.glb"),
            1,
            "{profile} replacement"
        );
        assert_eq!(source.times_read(&optional), optional_reads);
        assert_eq!(
            species.0.contains_key(&(Tier::Detail, "dandelion".into())),
            profile == Full
        );
        assert_eq!(species.has_close_meshes(), profile == Full);
        assert!(garden_root_shown(&mut app));
    }
    choose(&mut app, GardenChoice::Off);
    app.update();
    assert!(app.world().resource::<GardenSpecies>().0.is_empty());
    assert!(app.world().resource::<GardenScenes>().0.is_empty());
    request_profile(&mut app, Full);
    fit(&mut app);
    assert_eq!(source.times_read(&shared), 2, "Off lets the tree go");
    assert_eq!(source.times_read("replacements/detail/infill.glb"), 2);
}

#[test]
fn garden_switch_cancelled_by_off_drops_the_pending_files() {
    let scratch = Scratch::new("gardens-switch-off");
    let folder = release_with_models(&scratch, &[INFILL_COVER]);
    let (mut app, source) = city_with_gardens(&folder, Source::default());
    request_profile(&mut app, StartupGraphics::Minimum);
    fit(&mut app);
    request_profile(&mut app, StartupGraphics::Full);
    assert!(app.world().resource::<GardenState>().shared.is_some());
    choose(&mut app, GardenChoice::Off);
    app.update();
    assert!(app.world().resource::<GardenState>().shared.is_none());
    assert!(matches!(
        app.world().resource::<GardenState>().release,
        ReleaseCheck::NotAsked
    ));
    assert_the_city_is_as_it_was(&mut app);
    request_profile(&mut app, StartupGraphics::Full);
    fit(&mut app);
    assert_eq!(source.times_read("species/detail/cypress.glb"), 2);
}

#[test]
fn garden_switch_rechecks_even_the_files_it_could_reuse() {
    let scratch = Scratch::new("gardens-switch-rechecks-shared");
    let folder = release_with_models(&scratch, &[INFILL_COVER]);
    let (mut app, _) = city_with_gardens(&folder, Source::default());
    request_profile(&mut app, StartupGraphics::Minimum);
    fit(&mut app);
    let shared = layout::species_file(Tier::Detail, "cypress");
    fixtures::write(&folder, &shared, b"changed without a new checksum");
    request_profile(&mut app, StartupGraphics::Full);
    assert_eq!(refusal(&mut app), Refusal::Pin);
    app.update();
    assert!(app.world().resource::<GardenSpecies>().0.is_empty());
    assert!(app.world().resource::<GardenScenes>().0.is_empty());
}

#[test]
fn garden_switch_does_not_reuse_handles_for_a_different_sealed_release() {
    let scratch = Scratch::new("gardens-switch-new-seal");
    let folder = release_with_models(&scratch, &[INFILL_COVER]);
    let (mut app, source) = city_with_gardens(&folder, Source::default());
    request_profile(&mut app, StartupGraphics::Minimum);
    fit(&mut app);
    let shared = layout::species_file(Tier::Detail, "cypress");
    let model = glb(&["second tree"], ColourMap::Inside(&ktx2()));
    fixtures::write(&folder, &shared, &model);
    source.files.root.insert_asset(Path::new(&shared), model);
    fixtures::seal(&folder);
    request_profile(&mut app, StartupGraphics::Full);
    fit(&mut app);
    assert_eq!(
        source.times_read(&shared),
        2,
        "a different file needs a fresh handle"
    );
}

#[test]
fn garden_switch_rejects_bad_close_maps_and_checks_a_new_manifest_independently() {
    for changed_manifest in [false, true] {
        let scratch = Scratch::new("gardens-switch-new-map");
        let folder = release_with_a_shared_close_map(&scratch);
        let (mut app, source) = city_with_gardens(&folder, Source::default());
        request_profile(&mut app, StartupGraphics::Minimum);
        fit(&mut app);
        if changed_manifest {
            // The old pin would still pass, but the new manifest no longer lists this file.
            fixtures::unlist(&folder, &close_map());
        } else {
            fixtures::write(&folder, &close_map(), b"changed after the Auto fit");
        }
        request_profile(&mut app, StartupGraphics::Full);
        fit(&mut app);
        assert!(close_meshes_asked_for(&app).is_empty());
        assert_eq!(source.times_read(&close_file()), 0);
        assert!(garden_root_shown(&mut app));
    }
}

#[test]
fn a_reloaded_surface_keeps_the_live_close_mesh_packed() {
    let scratch = Scratch::new("gardens-live-packed-mesh");
    let folder = release_with_close_models(&scratch);
    let (mut app, source) = city_with_gardens(&folder, Source::default());
    app.insert_resource(StartupGraphics::Compact);
    choose(&mut app, GardenChoice::Ultra);
    fit(&mut app);
    let close = close_species(&app);
    let mesh = close.mesh.clone();
    let surface = close.surface.as_ref().unwrap().id();
    fit_anew(&mut app, GardenChoice::High);
    run_until(&mut app, "the old source material to leave", |app| {
        !app.world()
            .resource::<Assets<StandardMaterial>>()
            .contains(surface)
    });
    fit_anew(&mut app, GardenChoice::Ultra);
    assert_eq!(source.times_read(&close_file()), 2);
    assert_eq!(close_species(&app).mesh.id(), mesh.id());
    let loaded = app.world().resource::<Assets<Mesh>>().get(&mesh).unwrap();
    assert!(matches!(
        loaded.attribute(Mesh::ATTRIBUTE_NORMAL),
        Some(VertexAttributeValues::Snorm16x2(_))
    ));
}

#[test]
fn only_small_presets_pack_close_plants_and_leave_other_tiers_unchanged() {
    use StartupGraphics::{Balanced, Compact, Full, High, Minimum};

    let scratch = Scratch::new("gardens-small-presets");
    let folder = release_with_a_middle_model(&scratch);
    for preset in [Minimum, Compact, Balanced, High, Full] {
        let (mut app, source) = city_with_gardens(&folder, Source::default());
        app.insert_resource(preset);
        choose(&mut app, GardenChoice::Ultra);
        fit(&mut app);

        let species = app.world().resource::<GardenSpecies>();
        let meshes = app.world().resource::<Assets<Mesh>>();
        for tier in Tier::EVERY_FORM {
            let plant = &species.0[&(tier, fixtures::CLOSE_SPECIES.to_owned())];
            let mesh = meshes.get(&plant.mesh).unwrap();
            let packed = matches!(
                mesh.attribute(Mesh::ATTRIBUTE_NORMAL),
                Some(VertexAttributeValues::Snorm16x2(_))
            );
            assert_eq!(
                packed,
                tier == Tier::Close && matches!(preset, Minimum | Compact),
                "{preset} {tier:?}"
            );
            assert!(matches!(
                mesh.attribute(Mesh::ATTRIBUTE_POSITION),
                Some(VertexAttributeValues::Float32x3(_))
            ));
            assert!(matches!(
                mesh.attribute(Mesh::ATTRIBUTE_UV_0),
                Some(VertexAttributeValues::Float32x2(_))
            ));
        }
        assert_eq!(source.times_read(&close_file()), 1);
    }
}

#[test]
fn a_corner_format_no_plant_has_is_not_guessed() {
    let corners = many_corners().count_vertices();
    let packed = many_corners().with_inserted_attribute(
        Mesh::ATTRIBUTE_JOINT_INDEX,
        VertexAttributeValues::Uint16x4(vec![[0; 4]; corners]),
    );

    assert!(
        three_corners(&packed).is_none(),
        "its sample is drawn whole"
    );
}

#[test]
fn a_mesh_that_changes_its_shape_is_sampled_whole() {
    let mut changing = many_corners();
    let corners = changing.count_vertices();
    changing.set_morph_targets(vec![MorphAttributes::default(); corners]);

    assert!(
        three_corners(&changing).is_none(),
        "it needs other pipelines than three corners without a change"
    );
}

#[test]
fn a_mesh_kept_for_the_card_alone_is_sampled_whole() {
    let mut kept = many_corners();
    kept.take_gpu_data().expect("the corners for the card");

    assert!(three_corners(&kept).is_none(), "no corner is left to read");
}

#[test]
fn a_new_look_of_the_camera_gives_the_city_back_until_its_pipelines_are_quiet() {
    type NewLook = fn(&mut EntityWorldMut);
    let looks: [(&str, NewLook); 10] = [
        ("HDR", |camera| {
            camera.insert(Hdr);
        }),
        ("no MSAA", |camera| {
            camera.insert(Msaa::Off);
        }),
        ("a depth prepass", |camera| {
            camera.insert(DepthPrepass);
        }),
        ("a normal prepass", |camera| {
            camera.insert(NormalPrepass);
        }),
        ("a motion vector prepass", |camera| {
            camera.insert(MotionVectorPrepass);
        }),
        ("a temporal jitter", |camera| {
            camera.insert(TemporalJitter::default());
        }),
        ("SSAO", |camera| {
            camera.insert(ScreenSpaceAmbientOcclusion::default());
        }),
        ("fog", |camera| {
            camera.insert(DistanceFog::default());
        }),
        ("a sky light", |camera| {
            camera.insert(EnvironmentMapLight::default());
        }),
        ("another tonemapper", |camera| {
            camera.insert(Tonemapping::None);
        }),
    ];
    let scratch = Scratch::new("gardens-warm-looks");
    let folder = release_with_models(&scratch, &[INFILL_COVER]);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    let camera = app.world_mut().spawn(Camera3d::default()).id();
    fit(&mut app);

    for (name, change) in looks {
        compiling(&app, 1);
        change(&mut app.world_mut().entity_mut(camera));
        app.update();
        assert!(!garden_root_shown(&mut app), "{name}: the same frame");
        assert_stays_unswapped(&mut app);
        compiling(&app, 0);
        fit(&mut app);
        assert_eq!(hidden_modules(&mut app), SUPERSEDED, "{name}");
    }
}

/// TAA moves its jitter every frame, and only having one picks other pipelines.
#[test]
fn a_moving_jitter_keeps_the_gardens() {
    let scratch = Scratch::new("gardens-warm-moving-jitter");
    let folder = release_with_models(&scratch, &[INFILL_COVER]);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    let camera = app
        .world_mut()
        .spawn((Camera3d::default(), TemporalJitter::default()))
        .id();
    fit(&mut app);

    for offset in [Vec2::new(0.25, -0.25), Vec2::new(-0.125, 0.375)] {
        app.world_mut()
            .entity_mut(camera)
            .insert(TemporalJitter { offset });
        app.update();
        assert!(garden_root_shown(&mut app), "jitter {offset}");
        assert_eq!(hidden_modules(&mut app), SUPERSEDED);
    }
}

#[test]
fn an_unchanged_look_keeps_the_gardens_through_other_compiles() {
    let scratch = Scratch::new("gardens-warm-other-compiles");
    let folder = release_with_models(&scratch, &[INFILL_COVER]);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    app.world_mut().spawn(Camera3d::default());
    fit(&mut app);

    compiling(&app, 3);
    for _ in 0..QUIET_FRAMES {
        app.update();
        assert!(garden_root_shown(&mut app));
        assert_eq!(hidden_modules(&mut app), SUPERSEDED);
    }
}

#[test]
fn low_to_high_keeps_the_city_whole_until_the_detail_pipelines_are_quiet() {
    let scratch = Scratch::new("gardens-warm-low-to-high");
    let folder = release_with_models(&scratch, &[INFILL_COVER]);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    choose(&mut app, GardenChoice::Low);
    fit(&mut app);

    compiling(&app, 1);
    choose(&mut app, GardenChoice::High);
    let all_tiers = fixtures::SPECIES.len() * Tier::EVERY_PLANT.len();
    run_until(&mut app, "the detail samples", |app| {
        count::<PipelineSample>(app) == all_tiers
    });
    assert_stays_unswapped(&mut app);

    compiling(&app, 0);
    fit(&mut app);
    assert_eq!(hidden_modules(&mut app), SUPERSEDED);
}

/// Runs the game for longer than a wait may take before the log says so.
fn run_past_the_limit(app: &mut App) {
    let limit = WarmUpRules::default().max_s;
    let frames = (limit / TEST_FRAME.as_secs_f32()) as usize + QUIET_FRAMES;
    for _ in 0..frames {
        app.update();
    }
}

fn long_wait_warnings(log: &str) -> usize {
    log.matches("shader pipelines are still compiling").count()
}

#[test]
fn a_backlog_past_the_limit_keeps_the_city_whole_until_it_empties() {
    let scratch = Scratch::new("gardens-warm-past-limit");
    let folder = release_with_models(&scratch, &[INFILL_COVER]);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    compiling(&app, 1);
    samples_drawn(&mut app);

    run_past_the_limit(&mut app);
    assert_nothing_has_swapped(&mut app);

    compiling(&app, 0);
    fit(&mut app);
    assert!(garden_root_shown(&mut app));
    assert_eq!(hidden_modules(&mut app), SUPERSEDED);
    assert_eq!(shown_replacements(&mut app), REPLACED);
}

#[test]
fn each_wait_past_the_limit_is_warned_of_once() {
    let scratch = Scratch::new("gardens-warm-warnings");
    let folder = release_with_models(&scratch, &[INFILL_COVER]);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    let camera = app.world_mut().spawn(Camera3d::default()).id();
    compiling(&app, 1);
    samples_drawn(&mut app);

    let first_wait = logged_by(&scratch, || {
        run_past_the_limit(&mut app);
        run_past_the_limit(&mut app);
    });
    assert_eq!(long_wait_warnings(&first_wait), 1, "{first_wait}");

    compiling(&app, 0);
    fit(&mut app);
    compiling(&app, 1);
    app.world_mut().entity_mut(camera).insert(Hdr);
    let second_wait = logged_by(&scratch, || run_past_the_limit(&mut app));
    assert_eq!(long_wait_warnings(&second_wait), 1, "{second_wait}");
}

#[test]
fn a_sample_is_small_from_the_frame_it_is_spawned() {
    let scratch = Scratch::new("gardens-warm-spawn");
    let folder = release_with_models(&scratch, &[INFILL_COVER]);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    compiling(&app, 1);

    samples_drawn(&mut app);

    // No transform propagation runs here, as in the frame of the spawn in the game, where it has
    // run already: a sample has the global transform it was spawned with.
    let world = app.world_mut();
    let mut samples =
        world.query_filtered::<(&Transform, &GlobalTransform), With<PipelineSample>>();
    assert!(samples.iter(world).next().is_some());
    for (local, global) in samples.iter(world) {
        assert_eq!(*global, GlobalTransform::from(*local));
    }
}

#[test]
fn the_samples_leave_with_the_species_they_draw() {
    let scratch = Scratch::new("gardens-warm-off");
    let folder = release_with_models(&scratch, &[INFILL_COVER]);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    fit(&mut app);

    choose(&mut app, GardenChoice::Off);
    app.update();
    app.update();

    assert_eq!(count::<PipelineSample>(&mut app), 0);
}

fn samples(app: &mut App) -> BTreeSet<Entity> {
    let world = app.world_mut();
    world
        .query_filtered::<Entity, With<PipelineSample>>()
        .iter(world)
        .collect()
}

/// Every species in the tiers each plant has, and the one close mesh.
const EVERY_SAMPLE_AT_ULTRA: usize = fixtures::SPECIES.len() * Tier::EVERY_PLANT.len() + 1;

#[test]
fn to_and_from_ultra_every_sample_is_drawn_anew_and_the_city_waits_for_them() {
    let scratch = Scratch::new("gardens-warm-ultra");
    let folder = release_with_close_models(&scratch);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    fit(&mut app);
    let mut before = samples(&mut app);
    let ways = [
        (GardenChoice::Ultra, EVERY_SAMPLE_AT_ULTRA),
        (GardenChoice::High, EVERY_SAMPLE_AT_ULTRA - 1),
    ];

    for (choice, expected) in ways {
        compiling(&app, 1);
        choose(&mut app, choice);
        run_until(&mut app, "the new samples", |app| {
            let drawn = samples(app);
            drawn.len() == expected && drawn.is_disjoint(&before)
        });
        assert_stays_unswapped(&mut app);

        compiling(&app, 0);
        fit(&mut app);
        assert_eq!(hidden_modules(&mut app), SUPERSEDED);
        before = samples(&mut app);
    }
}

/// How the gardens' source serves a file of Ultra's that the release check passed, or not.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Served {
    AsItIs,
    Absent,
    Never,
}

impl Served {
    fn source<'a>(self, files: &'a [&'a str]) -> Source<'a> {
        match self {
            Self::AsItIs => Source::default(),
            Self::Absent => Source {
                absent: files,
                ..Source::default()
            },
            Self::Never => Source {
                held: files,
                ..Source::default()
            },
        }
    }
}

/// One way for a mesh file of Ultra's to be bad.
struct BadFile {
    name: &'static str,
    /// Changes the release, at that file, before the game reads it.
    spoil: fn(&Path, &str),
    served: Served,
    reason: Refusal,
}

fn bad_files() -> [BadFile; 5] {
    [
        BadFile {
            name: "missing",
            spoil: |folder, file| {
                std::fs::remove_file(folder.join(file)).expect("the file goes");
            },
            served: Served::AsItIs,
            reason: Refusal::Missing,
        },
        BadFile {
            name: "wrong-checksum",
            spoil: |folder, file| {
                fixtures::write(folder, file, b"changed after sealing");
            },
            served: Served::AsItIs,
            reason: Refusal::Pin,
        },
        BadFile {
            name: "unlisted",
            spoil: fixtures::unlist,
            served: Served::AsItIs,
            reason: Refusal::Invalid,
        },
        BadFile {
            name: "does-not-load",
            spoil: |_, _| {},
            served: Served::Absent,
            reason: Refusal::Invalid,
        },
        BadFile {
            name: "does-not-decode",
            spoil: |folder, file| {
                fixtures::write(folder, file, b"no glTF at all");
                fixtures::seal(folder);
            },
            served: Served::AsItIs,
            reason: Refusal::Invalid,
        },
    ]
}

/// The frames, of those in which only close meshes are waited for, that are surely under the
/// limit.
fn frames_under_the_close_limit() -> usize {
    (CLOSE_WAIT_LIMIT_S / TEST_FRAME.as_secs_f32()) as usize - 5
}

/// Chooses Ultra under the game's own limit, with a mesh file of Ultra's that never arrives
/// while the close mesh of `CLOSE_SPECIES` does, and checks that the gardens wait for it up to the
/// limit while the city stands whole. Leaves no limit behind.
fn wait_out_the_close_file(app: &mut App) {
    app.insert_resource(CloseWaitLimit(CLOSE_WAIT_LIMIT_S));
    set_frame_time(app, Duration::ZERO);
    choose(app, GardenChoice::Ultra);
    app.update();
    run_until(app, "the close mesh that does arrive", |app| {
        app.world()
            .resource::<GardenSpecies>()
            .close_of(fixtures::CLOSE_SPECIES)
            .is_some_and(|meshes| is_loaded(app, meshes))
    });
    set_frame_time(app, TEST_FRAME);
    for _ in 0..frames_under_the_close_limit() {
        app.update();
        assert_eq!(count::<Fitted>(app), 0, "still waited for");
        assert_nothing_has_swapped(app);
    }
    fit(app);
    app.insert_resource(CloseWaitLimit(f32::INFINITY));
}

/// Chooses Ultra under no limit at all, so that it is fitted without every mesh of its own that
/// is held. Leaves no limit behind.
fn open_ultra_without_waiting(app: &mut App) {
    app.insert_resource(CloseWaitLimit(0.0));
    fit_anew(app, GardenChoice::Ultra);
    app.insert_resource(CloseWaitLimit(f32::INFINITY));
}

/// The species whose close mesh is late, in name order.
fn late_close_meshes(app: &App) -> Vec<String> {
    match &app.world().resource::<GardenState>().release {
        ReleaseCheck::Ready(release) => release.late_close().iter().cloned().collect(),
        _ => panic!("the release is not ready"),
    }
}

fn late_close_is_loaded(app: &App, species: &str) -> bool {
    app.world()
        .resource::<LateSpecies>()
        .0
        .close_of(species)
        .is_some_and(|meshes| is_loaded(app, meshes))
}

pub(super) fn fitted_bed(app: &mut App) -> Entity {
    let world = app.world_mut();
    world
        .query_filtered::<Entity, With<Fitted>>()
        .single(world)
        .expect("one fitted garden")
}

/// The fitted garden shows and no other, not even one on its way out, and the city stays
/// swapped for it.
pub(super) fn assert_one_garden_is_shown(app: &mut App) {
    let fitted = fitted_bed(app);
    let world = app.world_mut();
    let shown: Vec<Entity> = world
        .query_filtered::<(Entity, &Visibility), Or<(With<GardenBed>, With<Uprooted>)>>()
        .iter(world)
        .filter(|(_, visibility)| **visibility != Visibility::Hidden)
        .map(|(bed, _)| bed)
        .collect();
    assert_eq!(shown, [fitted], "the gardens shown");
    assert_eq!(hidden_modules(app), SUPERSEDED);
    assert_eq!(shown_replacements(app), REPLACED);
}

fn assert_stays_fitted(app: &mut App, bed: Entity) {
    for _ in 0..QUIET_FRAMES {
        app.update();
        assert_one_garden_is_shown(app);
        assert_eq!(fitted_bed(app), bed);
    }
}

/// Runs until another garden than `opened` is fitted and nothing of that one is left, holding every
/// frame to one shown garden.
fn run_until_planted_anew(app: &mut App, opened: Entity) {
    run_until(app, "the fit of the garden planted anew", |app| {
        assert_one_garden_is_shown(app);
        fitted_bed(app) != opened && count::<Uprooted>(app) == 0
    });
}

/// Runs until a second garden is being fitted beside the shown one, which `compiling` holds back.
fn run_until_two_gardens_stand(app: &mut App) {
    run_until(app, "the second garden", |app| {
        assert_one_garden_is_shown(app);
        count::<OutgoingBed>(app) > 0
    });
}

fn late_line(meshes: usize) -> String {
    format!("Home gardens: {meshes} close meshes are late, the gardens open without them")
}

fn planted_anew_line(species: usize) -> String {
    format!("Home gardens: the late close meshes are in, planted anew with {species} species")
}

const UNAVAILABLE: &str = "garden close mesh unavailable";

fn assert_the_gardens_are_whole(app: &mut App, when: &str) {
    assert!(garden_root_shown(app), "{when}");
    assert_eq!(hidden_modules(app), SUPERSEDED, "{when}");
    assert_eq!(shown_replacements(app), REPLACED, "{when}");
}

fn close_meshes_asked_for(app: &App) -> Vec<String> {
    app.world()
        .resource::<GardenSpecies>()
        .0
        .keys()
        .filter(|(tier, _)| *tier == Tier::Close)
        .map(|(_, species)| species.clone())
        .collect()
}

/// One planted mesh of a plant: its tier, the mesh and where it shows.
type Level = (Tier, AssetId<Mesh>, VisibilityRange);

/// The planted meshes of each plant, by the plant's id, nearest first. Two that take turns are in
/// range together, so the tiers tell the order.
fn planted_levels(app: &mut App) -> BTreeMap<String, Vec<Level>> {
    let world = app.world_mut();
    let mut levels: BTreeMap<String, Vec<Level>> = BTreeMap::new();
    let mut planted = world.query::<(&GardenDecoration, &Mesh3d, &VisibilityRange)>();
    for (decoration, mesh, range) in planted.iter(world) {
        let (id, tier) = decoration.0.split_once(' ').expect("`<id> <tier>`");
        let tier = Tier::EVERY_FORM
            .into_iter()
            .find(|known| known.name() == tier)
            .expect("a tier");
        levels
            .entry(id.to_owned())
            .or_default()
            .push((tier, mesh.id(), range.clone()));
    }
    for of_one_plant in levels.values_mut() {
        of_one_plant
            .sort_by_key(|(tier, ..)| Tier::EVERY_FORM.iter().position(|form| form == tier));
    }
    levels
}

/// The plants whose close mesh and next one take turns, by the plant's id. Of each pair one mesh is
/// shown whole and the other hidden, whatever the camera does: no camera moves here.
fn plants_that_take_turns(app: &mut App, when: &str) -> BTreeSet<String> {
    let world = app.world_mut();
    let mut pairs: BTreeMap<String, Vec<(ChangesInTime, bool, u32)>> = BTreeMap::new();
    let mut changing = world.query::<(
        &GardenDecoration,
        &ChangesInTime,
        &Visibility,
        Option<&MeshTag>,
    )>();
    for (decoration, change, visibility, tag) in changing.iter(world) {
        if change.takes_turns() {
            let (id, _) = decoration.0.split_once(' ').expect("`<id> <tier>`");
            let is_shown = *visibility != Visibility::Hidden;
            let tag = tag.map_or(0, |tag| tag.value);
            pairs
                .entry(id.to_owned())
                .or_default()
                .push((*change, is_shown, tag));
        }
    }
    for (id, pair) in &pairs {
        let [(one, one_shown, one_tag), (other, other_shown, other_tag)] = pair[..] else {
            panic!("{when}: {id} has {} meshes that take turns", pair.len());
        };
        assert!(one.takes_turns_with(&other), "{when}: {id}");
        assert!(one_shown != other_shown, "{when}: {id} shows both or none");
        assert!(one_tag.max(other_tag) <= OWN_SHADE, "{when}: {id} is mixed");
    }
    pairs.into_keys().collect()
}

/// Every fixture plant draws from the camera to where it vanishes with meshes that were asked for
/// and are here, and with a close mesh just if its species is in `close`. Each range begins where
/// the one before ends, save for a close mesh and the next one that take turns: they are in range
/// together and one of them is shown.
fn assert_every_plant_is_drawn_whole(app: &mut App, close: &[&str], when: &str) {
    let levels = planted_levels(app);
    let take_turns = plants_that_take_turns(app, when);
    assert_eq!(levels.len(), fixtures::PLANTS.len(), "{when}");
    for (id, species, ..) in fixtures::PLANTS {
        let of_one_plant = &levels[id];
        assert_eq!(of_one_plant[0].2.start_margin, 0.0..0.0, "{when}: {id}");
        for pair in of_one_plant.windows(2) {
            if pair[0].0 == Tier::Close && take_turns.contains(id) {
                assert!(
                    pair[0].2 == pair[1].2,
                    "{when}: {id} takes turns in one range"
                );
            } else {
                assert_eq!(pair[0].2.end_margin, pair[1].2.start_margin, "{when}: {id}");
            }
        }
        assert_eq!(
            of_one_plant.iter().any(|(tier, ..)| *tier == Tier::Close),
            close.contains(&species),
            "{when}: {id}"
        );
        for &(tier, mesh, _) in of_one_plant {
            let asked_for = app
                .world()
                .resource::<GardenSpecies>()
                .0
                .get(&(tier, species.to_owned()));
            assert_eq!(
                asked_for.map(|meshes| meshes.mesh.id()),
                Some(mesh),
                "{when}: {id} {tier:?} is not asked for"
            );
            assert!(
                app.world().resource::<Assets<Mesh>>().contains(mesh),
                "{when}: {id} {tier:?} has no mesh"
            );
        }
    }
}

/// Chooses Ultra and runs until it is fitted, holding every frame that shows the gardens to
/// showing them whole.
fn fit_ultra_without_a_hole(app: &mut App, close: &[&str], when: &str) {
    choose(app, GardenChoice::Ultra);
    app.update();
    run_until(app, "the fit", |app| {
        if garden_root_shown(app) {
            assert_every_plant_is_drawn_whole(app, close, when);
        }
        count::<Fitted>(app) > 0
    });
}

#[test]
fn every_plant_is_drawn_whole_at_ultra_however_its_close_file_fares() {
    type Spoil = fn(&Path, &str);
    let both = [fixtures::CLOSE_SPECIES, fixtures::OTHER_SPECIES];
    let one = [fixtures::CLOSE_SPECIES];
    let present: (&str, Spoil, Served, &[&str]) = ("present", |_, _| {}, Served::AsItIs, &both);
    let late: (&str, Spoil, Served, &[&str]) = ("late", |_, _| {}, Served::Never, &one);
    let bad = bad_files().map(|case| (case.name, case.spoil, case.served, &one[..]));
    for (name, spoil, served, close) in [present, late].into_iter().chain(bad) {
        let scratch = Scratch::new(&format!("gardens-whole-{name}"));
        let folder = release_with_two_close_models(&scratch);
        let file = other_close_file();
        spoil(&folder, &file);
        let files = [file.as_str()];
        let (mut app, _source) = city_with_gardens(&folder, served.source(&files));
        fit(&mut app);
        assert_every_plant_is_drawn_whole(&mut app, &[], name);

        match served {
            Served::Never => wait_out_the_close_file(&mut app),
            Served::AsItIs | Served::Absent => fit_ultra_without_a_hole(&mut app, close, name),
        }

        assert_every_plant_is_drawn_whole(&mut app, close, name);
        for choice in [GardenChoice::Low, GardenChoice::High] {
            fit_anew(&mut app, choice);
            assert_every_plant_is_drawn_whole(&mut app, &[], name);
        }
    }
}

/// Writes `release_with_close_models` again without its shares of light.
fn take_out_the_leaf_light(folder: &Path) {
    let mut layout = fixtures::close_layout();
    layout
        .as_object_mut()
        .expect("an object")
        .remove("diffuse_transmission");
    fixtures::write(folder, "garden-layout.json", layout.to_string().as_bytes());
    fixtures::seal(folder);
}

/// With no leaf light the samples drawn at High stand for Ultra too, and with one close species no
/// other sample is owed: only the return on a loss keeps the plants, still ranged for the lost
/// mesh, from being fitted and shown in that frame.
#[test]
fn a_close_mesh_lost_at_fit_time_shows_no_frame_with_a_hole() {
    let scratch = Scratch::new("gardens-close-lost-at-fit");
    let folder = release_with_close_models(&scratch);
    take_out_the_leaf_light(&folder);
    let file = close_file();
    let files = [file.as_str()];
    let (mut app, _source) = city_with_gardens(&folder, Served::Absent.source(&files));
    fit(&mut app);

    fit_ultra_without_a_hole(&mut app, &[], "lost at fit");

    assert!(!close_mesh_is_usable(&app));
    assert_every_plant_is_drawn_whole(&mut app, &[], "lost at fit");
}

#[test]
fn a_bad_close_file_costs_its_species_the_close_mesh_and_nothing_else() {
    for case in bad_files() {
        let name = case.name;
        let scratch = Scratch::new(&format!("gardens-close-{name}"));
        let folder = release_with_two_close_models(&scratch);
        let file = other_close_file();
        (case.spoil)(&folder, &file);
        let files = [file.as_str()];
        let (mut app, _source) = city_with_gardens(&folder, case.served.source(&files));

        let log = logged_by(&scratch, || {
            fit(&mut app);
            assert_the_gardens_are_whole(&mut app, name);
            fit_anew(&mut app, GardenChoice::Ultra);
            assert_the_gardens_are_whole(&mut app, name);
            assert_eq!(samples(&mut app).len(), EVERY_SAMPLE_AT_ULTRA, "{name}");
            for choice in [GardenChoice::High, GardenChoice::Low] {
                fit_anew(&mut app, choice);
                assert_the_gardens_are_whole(&mut app, name);
            }
            fit_anew(&mut app, GardenChoice::Ultra);
            assert_the_gardens_are_whole(&mut app, name);
            for choice in [GardenChoice::High, GardenChoice::Ultra] {
                fit_anew(&mut app, choice);
                assert_the_gardens_are_whole(&mut app, name);
            }
        });

        let line = format!(
            "Home: garden close mesh unavailable file={file} reason={}",
            case.reason
        );
        assert_eq!(log.matches(&line).count(), 1, "{name}: {log}");
        assert_eq!(late_close_meshes(&app), Vec::<String>::new(), "{name}");
        assert_eq!(
            close_meshes_asked_for(&app),
            [fixtures::CLOSE_SPECIES],
            "{name}: the other stays, and this one is not asked for again"
        );
    }
}

#[test]
fn a_bad_close_file_leaves_ultra_chosen_at_start_whole() {
    let scratch = Scratch::new("gardens-close-at-start");
    let folder = release_with_two_close_models(&scratch);
    let file = other_close_file();
    let files = [file.as_str()];
    let (mut app, _source) = city_with_gardens(&folder, Served::Absent.source(&files));
    choose(&mut app, GardenChoice::Ultra);

    fit(&mut app);

    assert_the_gardens_are_whole(&mut app, "at start");
    assert_eq!(close_meshes_asked_for(&app), [fixtures::CLOSE_SPECIES]);
    assert_every_plant_is_drawn_whole(&mut app, &[fixtures::CLOSE_SPECIES], "at start");
}

#[test]
fn a_late_close_file_is_used_when_ultra_is_chosen_again() {
    let scratch = Scratch::new("gardens-close-second-try");
    let folder = release_with_two_close_models(&scratch);
    let file = other_close_file();
    let files = [file.as_str()];
    let (mut app, source) = city_with_gardens(&folder, Served::Never.source(&files));
    fit(&mut app);
    wait_out_the_close_file(&mut app);
    assert_eq!(close_meshes_asked_for(&app), [fixtures::CLOSE_SPECIES]);
    source.let_go(&file);

    fit_anew(&mut app, GardenChoice::High);
    fit_anew(&mut app, GardenChoice::Ultra);

    let both = [fixtures::CLOSE_SPECIES, fixtures::OTHER_SPECIES];
    assert_eq!(close_meshes_asked_for(&app), both);
    assert_every_plant_is_drawn_whole(&mut app, &both, "tried again");
}

#[test]
fn a_late_close_mesh_is_planted_once_when_it_arrives_and_no_frame_lacks_a_garden() {
    let scratch = Scratch::new("gardens-late-comes-in");
    let folder = release_with_two_close_models(&scratch);
    let file = other_close_file();
    let files = [file.as_str()];
    let (mut app, source) = city_with_gardens(&folder, Served::Never.source(&files));
    app.insert_resource(StartupGraphics::Compact);
    fit(&mut app);
    let both = [fixtures::CLOSE_SPECIES, fixtures::OTHER_SPECIES];

    let log = logged_by(&scratch, || {
        wait_out_the_close_file(&mut app);
        assert_eq!(source.times_read(&close_file()), 1);
        let one = [fixtures::CLOSE_SPECIES];
        assert_every_plant_is_drawn_whole(&mut app, &one, "opened without the late one");
        let opened = fitted_bed(&mut app);
        assert_stays_fitted(&mut app, opened);

        compiling(&app, 1);
        source.let_go(&file);
        run_until_two_gardens_stand(&mut app);
        assert_stays_fitted(&mut app, opened);
        compiling(&app, 0);
        run_until_planted_anew(&mut app, opened);
        let anew = fitted_bed(&mut app);
        assert_stays_fitted(&mut app, anew);
    });

    assert_eq!(count::<GardenBed>(&mut app), 1);
    assert_every_plant_is_drawn_whole(&mut app, &both, "planted anew");
    assert_eq!(late_close_meshes(&app), Vec::<String>::new());
    assert_eq!(source.times_read(&close_file()), 1);
    assert_eq!(source.times_read(&file), 1);
    assert_packed_normals(&app, fixtures::OTHER_SPECIES);
    assert_eq!(log.matches(&late_line(1)).count(), 1, "{log}");
    assert_eq!(log.matches(&planted_anew_line(1)).count(), 1, "{log}");
    assert!(!log.contains(UNAVAILABLE), "{log}");
}

#[test]
fn late_close_meshes_come_in_together_once_the_last_has_arrived() {
    let scratch = Scratch::new("gardens-late-together");
    let folder = release_with_two_close_models(&scratch);
    let (first, last) = (close_file(), other_close_file());
    let files = [first.as_str(), last.as_str()];
    let (mut app, source) = city_with_gardens(&folder, Served::Never.source(&files));
    fit(&mut app);

    let log = logged_by(&scratch, || {
        open_ultra_without_waiting(&mut app);
        let opened = fitted_bed(&mut app);
        source.let_go(&first);
        run_until(&mut app, "the first late mesh", |app| {
            late_close_is_loaded(app, fixtures::CLOSE_SPECIES)
        });
        assert_stays_fitted(&mut app, opened);
        source.let_go(&last);
        run_until_planted_anew(&mut app, opened);
    });

    let both = [fixtures::CLOSE_SPECIES, fixtures::OTHER_SPECIES];
    assert_every_plant_is_drawn_whole(&mut app, &both, "both came in");
    assert_eq!(log.matches(&late_line(2)).count(), 1, "{log}");
    assert_eq!(log.matches(&planted_anew_line(2)).count(), 1, "{log}");
}

#[test]
fn a_late_close_mesh_that_is_damaged_is_given_up_and_the_other_still_comes_in() {
    let scratch = Scratch::new("gardens-late-damaged");
    let folder = release_with_two_close_models(&scratch);
    let (sound, damaged) = (close_file(), other_close_file());
    let files = [sound.as_str(), damaged.as_str()];
    let (mut app, source) = city_with_gardens(&folder, Served::Never.source(&files));
    fit(&mut app);

    let log = logged_by(&scratch, || {
        open_ultra_without_waiting(&mut app);
        let opened = fitted_bed(&mut app);
        source.serve(&damaged, b"no glTF at all");
        source.let_go(&damaged);
        run_until(&mut app, "the damaged mesh given up", |app| {
            late_close_meshes(app) == [fixtures::CLOSE_SPECIES]
        });
        assert_stays_fitted(&mut app, opened);
        source.let_go(&sound);
        run_until_planted_anew(&mut app, opened);
    });

    let one = [fixtures::CLOSE_SPECIES];
    assert_every_plant_is_drawn_whole(&mut app, &one, "the sound one came in");
    let line = format!(
        "Home: {UNAVAILABLE} file={damaged} reason={}",
        Refusal::Invalid
    );
    assert_eq!(log.matches(&line).count(), 1, "{log}");
    assert_eq!(log.matches(&planted_anew_line(1)).count(), 1, "{log}");
}

#[test]
fn leaving_ultra_while_a_close_mesh_is_late_leaves_nothing_of_it() {
    let scratch = Scratch::new("gardens-late-ultra-left");
    let folder = release_with_two_close_models(&scratch);
    let file = other_close_file();
    let files = [file.as_str()];
    let (mut app, source) = city_with_gardens(&folder, Served::Never.source(&files));
    fit(&mut app);
    wait_out_the_close_file(&mut app);

    fit_anew(&mut app, GardenChoice::High);

    assert_eq!(late_close_meshes(&app), Vec::<String>::new());
    assert!(app.world().resource::<LateSpecies>().0.is_empty());
    assert!(!app.world().resource::<GardenSpecies>().has_close_meshes());
    source.let_go(&file);
    fit_anew(&mut app, GardenChoice::Ultra);
    let both = [fixtures::CLOSE_SPECIES, fixtures::OTHER_SPECIES];
    assert_every_plant_is_drawn_whole(&mut app, &both, "Ultra again");
}

#[test]
fn leaving_ultra_while_the_late_meshes_are_planted_takes_both_gardens_along() {
    let scratch = Scratch::new("gardens-late-left-planting");
    let folder = release_with_two_close_models(&scratch);
    let file = other_close_file();
    let files = [file.as_str()];
    let (mut app, source) = city_with_gardens(&folder, Served::Never.source(&files));
    fit(&mut app);
    wait_out_the_close_file(&mut app);
    compiling(&app, 1);
    source.let_go(&file);
    run_until_two_gardens_stand(&mut app);

    compiling(&app, 0);
    fit_anew(&mut app, GardenChoice::High);

    assert_eq!(count::<GardenBed>(&mut app), 1);
    assert_eq!(count::<OutgoingBed>(&mut app), 0);
    assert!(!app.world().resource::<GardenSpecies>().has_close_meshes());
    assert_the_gardens_are_whole(&mut app, "High after all");
    assert_every_plant_is_drawn_whole(&mut app, &[], "High after all");
}

fn holds_a_middle_form(app: &App) -> bool {
    let species = &app.world().resource::<GardenSpecies>().0;
    species.keys().any(|(tier, _)| *tier == Tier::Middle)
}

/// Where the planted meshes of each plant show, by the plant's id.
fn planted_ranges(app: &mut App) -> BTreeMap<String, Vec<(Tier, VisibilityRange)>> {
    planted_levels(app)
        .into_iter()
        .map(|(id, levels)| {
            let ranges = levels.into_iter().map(|(tier, _, range)| (tier, range));
            (id, ranges.collect())
        })
        .collect()
}

#[test]
fn a_middle_form_is_loaded_and_planted_at_ultra_alone() {
    let scratch = Scratch::new("gardens-middle-held");
    let folder = release_with_a_middle_model(&scratch);
    let (mut app, source) = city_with_gardens(&folder, Source::default());
    fit(&mut app);
    assert!(!holds_a_middle_form(&app));
    assert_eq!(source.times_read(&middle_file()), 0);

    fit_ultra_without_a_hole(&mut app, &[fixtures::CLOSE_SPECIES], "with a middle form");

    let reads = Tier::EVERY_FORM
        .map(|tier| source.times_read(&layout::species_file(tier, fixtures::CLOSE_SPECIES)));
    assert_eq!(
        reads, [1; 4],
        "one GLB read supplies both mesh and material"
    );
    assert_eq!(samples(&mut app).len(), EVERY_SAMPLE_AT_ULTRA + 1);
    let levels = planted_levels(&mut app);
    for (id, species, ..) in fixtures::PLANTS {
        let expected: &[Tier] = if species == fixtures::CLOSE_SPECIES {
            &Tier::EVERY_FORM
        } else {
            &Tier::EVERY_PLANT
        };
        let tiers: Vec<Tier> = levels[id].iter().map(|(tier, ..)| *tier).collect();
        assert_eq!(tiers, expected, "{id}");
    }
    for choice in [GardenChoice::High, GardenChoice::Low] {
        fit_anew(&mut app, choice);
        assert!(!holds_a_middle_form(&app), "{choice:?}");
        assert_every_plant_is_drawn_whole(&mut app, &[], "after Ultra");
    }
}

#[test]
fn a_bad_middle_file_costs_the_middle_form_and_nothing_else() {
    let reference = Scratch::new("gardens-middle-without");
    let folder = release_with_close_models(&reference);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    fit(&mut app);
    fit_anew(&mut app, GardenChoice::Ultra);
    let without = planted_ranges(&mut app);

    for case in bad_files() {
        let name = case.name;
        let scratch = Scratch::new(&format!("gardens-middle-{name}"));
        let folder = release_with_a_middle_model(&scratch);
        let file = middle_file();
        (case.spoil)(&folder, &file);
        let files = [file.as_str()];
        let (mut app, _source) = city_with_gardens(&folder, case.served.source(&files));

        let log = logged_by(&scratch, || {
            fit(&mut app);
            assert_the_gardens_are_whole(&mut app, name);
            fit_anew(&mut app, GardenChoice::Ultra);
            assert_the_gardens_are_whole(&mut app, name);
            assert!(planted_ranges(&mut app) == without, "{name}");
            assert_eq!(samples(&mut app).len(), EVERY_SAMPLE_AT_ULTRA, "{name}");
            for choice in [GardenChoice::High, GardenChoice::Ultra] {
                fit_anew(&mut app, choice);
                assert_the_gardens_are_whole(&mut app, name);
            }
            assert!(planted_ranges(&mut app) == without, "{name}: chosen again");
        });

        let line = format!(
            "Home: garden middle form unavailable file={file} reason={}",
            case.reason
        );
        assert_eq!(log.matches(&line).count(), 1, "{name}: {log}");
        assert!(
            !log.contains("garden close mesh unavailable"),
            "{name}: {log}"
        );
        assert!(!holds_a_middle_form(&app), "{name}");
    }
}

#[test]
fn a_late_middle_form_is_planted_when_it_arrives() {
    let scratch = Scratch::new("gardens-middle-late");
    let folder = release_with_a_middle_model(&scratch);
    let file = middle_file();
    let files = [file.as_str()];
    let (mut app, source) = city_with_gardens(&folder, Served::Never.source(&files));
    fit(&mut app);
    let has_a_middle_level = |app: &mut App| {
        let ranges = planted_ranges(app);
        let mut levels = ranges.values().flatten();
        levels.any(|(tier, _)| *tier == Tier::Middle)
    };

    let log = logged_by(&scratch, || {
        wait_out_the_close_file(&mut app);
        assert!(!has_a_middle_level(&mut app));
        let opened = fitted_bed(&mut app);
        source.let_go(&file);
        run_until_planted_anew(&mut app, opened);
    });

    assert!(has_a_middle_level(&mut app));
    assert_eq!(source.times_read(&file), 1);
    assert_every_plant_is_drawn_whole(&mut app, &[fixtures::CLOSE_SPECIES], "with the middle");
    assert_eq!(log.matches(&planted_anew_line(1)).count(), 1, "{log}");
    assert!(!log.contains("unavailable"), "{log}");
}

#[test]
fn a_lost_close_mesh_takes_its_middle_form_along() {
    let scratch = Scratch::new("gardens-middle-close-lost");
    let folder = release_with_a_middle_model(&scratch);
    let file = close_file();
    let files = [file.as_str()];
    let (mut app, _source) = city_with_gardens(&folder, Served::Absent.source(&files));

    let log = logged_by(&scratch, || {
        fit(&mut app);
        fit_ultra_without_a_hole(&mut app, &[], "the close mesh lost");
    });

    assert!(!holds_a_middle_form(&app));
    assert_every_plant_is_drawn_whole(&mut app, &[], "the close mesh lost");
    assert!(!log.contains("garden middle form unavailable"), "{log}");
}

/// Puts a FIFO where `file` stands: opening it to read waits for a writer that never comes.
pub(super) fn make_the_read_never_return(folder: &Path, file: &str) {
    let path = folder.join(file);
    std::fs::remove_file(&path).expect("the file goes");
    let made = std::process::Command::new("mkfifo")
        .arg(&path)
        .status()
        .expect("mkfifo runs");
    assert!(made.success(), "mkfifo: {made}");
}

#[test]
fn a_close_file_whose_read_never_returns_costs_high_and_low_nothing() {
    let scratch = Scratch::new("gardens-close-hung-read");
    let folder = release_with_two_close_models(&scratch);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    let file = other_close_file();
    make_the_read_never_return(&folder, &file);

    let log = logged_by(&scratch, || {
        fit(&mut app);
        for choice in [GardenChoice::Low, GardenChoice::High] {
            fit_anew(&mut app, choice);
            assert_the_gardens_are_whole(&mut app, "a hung close file");
        }
        assert!(app.world().resource::<CloseLoad>().checks.is_empty());
        wait_out_the_close_file(&mut app);
    });

    assert_the_gardens_are_whole(&mut app, "opened without it");
    assert_eq!(close_meshes_asked_for(&app), [fixtures::CLOSE_SPECIES]);
    assert_eq!(late_close_meshes(&app), [fixtures::OTHER_SPECIES]);
    assert_eq!(log.matches(&late_line(1)).count(), 1, "{log}");
    assert!(!log.contains(UNAVAILABLE), "{log}");
}

fn choose_ultra_for_one_frame(app: &mut App) {
    choose(app, GardenChoice::Ultra);
    app.update();
}

#[test]
fn ultra_leaves_the_bed_empty_while_a_verified_mesh_is_still_decoding() {
    let scratch = Scratch::new("gardens-wait-for-decoding");
    let folder = release_with_two_close_models(&scratch);
    let late = other_close_file();
    // The disk checks pass. Only Bevy's asset reader is delayed.
    let (mut app, source) = city_with_gardens(
        &folder,
        Source {
            held: &[&late],
            ..default()
        },
    );
    fit(&mut app);
    choose(&mut app, GardenChoice::Ultra);
    run_until(
        &mut app,
        "one close model loaded and one still decoding",
        |app| close_meshes_asked_for(app).len() == 2 && is_loaded(app, close_species(app)),
    );
    assert_stays_unswapped(&mut app);
    assert_eq!(count::<GardenBed>(&mut app), 1);
    assert_eq!(count::<GardenChunk>(&mut app), 0);
    assert_eq!(count::<GardenDecoration>(&mut app), 0);
    source.let_go(&late);
    fit(&mut app);
    assert_every_plant_is_drawn_whole(
        &mut app,
        &[fixtures::CLOSE_SPECIES, fixtures::OTHER_SPECIES],
        "after the last model arrived",
    );
    assert_eq!(source.times_read(&late), 1);
}

#[test]
fn ultra_waits_for_the_last_close_check_before_planting_any_chunks() {
    let scratch = Scratch::new("gardens-plant-once");
    let folder = release_with_two_close_models(&scratch);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    let file = other_close_file();
    let bytes = std::fs::read(folder.join(&file)).expect("the close file");
    make_the_read_never_return(&folder, &file);
    fit(&mut app);
    choose_ultra_for_one_frame(&mut app);
    run_until(&mut app, "one close mesh requested", |app| {
        close_meshes_asked_for(app) == [fixtures::CLOSE_SPECIES]
    });
    let world = app.world_mut();
    let bed = world
        .query_filtered::<Entity, With<GardenBed>>()
        .single(world)
        .unwrap();
    for _ in 0..QUIET_FRAMES {
        app.update();
        assert_nothing_has_swapped(&mut app);
        assert_eq!(count::<GardenChunk>(&mut app), 0);
        assert_eq!(count::<GardenDecoration>(&mut app), 0);
    }

    std::fs::write(folder.join(&file), bytes).expect("the FIFO takes the file");
    fit(&mut app);
    assert!(app.world().get::<Fitted>(bed).is_some());
    assert_the_gardens_are_whole(&mut app, "last check passed");
    assert_every_plant_is_drawn_whole(
        &mut app,
        &[fixtures::CLOSE_SPECIES, fixtures::OTHER_SPECIES],
        "both checks passed",
    );
}

#[test]
fn a_close_read_that_has_not_answered_is_kept_and_its_answer_used() {
    type TryUltra = fn(&mut App);
    let cases: [(&str, TryUltra); 2] = [
        ("left-early", choose_ultra_for_one_frame),
        ("late", wait_out_the_close_file),
    ];
    for (name, try_ultra) in cases {
        let scratch = Scratch::new(&format!("gardens-close-kept-read-{name}"));
        let folder = release_with_two_close_models(&scratch);
        let (mut app, _source) = city_with_gardens(&folder, Source::default());
        let file = other_close_file();
        let bytes = std::fs::read(folder.join(&file)).expect("the close file");
        make_the_read_never_return(&folder, &file);
        fit(&mut app);

        try_ultra(&mut app);
        fit_anew(&mut app, GardenChoice::High);
        let checks = &app.world().resource::<CloseLoad>().checks;
        assert!(checks.contains_key(fixtures::OTHER_SPECIES), "{name}");
        // Answers the read that waits on the FIFO: another one, started now, would never end.
        std::fs::write(folder.join(&file), bytes).expect("the FIFO takes the file");
        fit_anew(&mut app, GardenChoice::Ultra);

        assert_eq!(
            close_meshes_asked_for(&app),
            [fixtures::CLOSE_SPECIES, fixtures::OTHER_SPECIES],
            "{name}"
        );
    }
}

/// Runs most of the close meshes' limit in game time.
fn run_most_of_the_close_limit(app: &mut App) {
    for _ in 0..frames_under_the_close_limit() {
        app.update();
    }
}

fn leave_home_and_come_back(app: &mut App) {
    for state in [AppState::Menu, AppState::Home] {
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(state);
        app.update();
    }
}

fn close_mesh_is_usable(app: &App) -> bool {
    match &app.world().resource::<GardenState>().release {
        ReleaseCheck::Ready(release) => release.has_usable_close(fixtures::CLOSE_SPECIES),
        _ => panic!("the release is not ready"),
    }
}

#[test]
fn leaving_home_gives_a_close_mesh_the_whole_limit_again() {
    let scratch = Scratch::new("gardens-close-limit-new-visit");
    let folder = release_with_close_models(&scratch);
    let close = close_file();
    let source = Source {
        held: &[&close],
        ..Source::default()
    };
    let (mut app, _source) = city_with_gardens(&folder, source);
    fit(&mut app);
    app.insert_resource(CloseWaitLimit(CLOSE_WAIT_LIMIT_S));
    set_frame_time(&mut app, Duration::ZERO);
    choose(&mut app, GardenChoice::Ultra);
    run_until(&mut app, "the close mesh asked for", |app| {
        !close_meshes_asked_for(app).is_empty()
    });
    set_frame_time(&mut app, TEST_FRAME);

    run_most_of_the_close_limit(&mut app);
    leave_home_and_come_back(&mut app);
    run_most_of_the_close_limit(&mut app);

    assert!(close_mesh_is_usable(&app), "the limit started over");
    fit(&mut app);
    assert_eq!(
        late_close_meshes(&app),
        [fixtures::CLOSE_SPECIES],
        "the new limit runs out too"
    );
    leave_home_and_come_back(&mut app);
    assert!(close_mesh_is_usable(&app), "the next visit waits for it");
}

#[test]
fn a_lost_file_is_refused_while_a_close_file_is_still_waited_for() {
    let scratch = Scratch::new("gardens-close-and-lost-map");
    let folder = release_with_close_models(&scratch);
    let close = close_file();
    let source = Source {
        absent: &[INFILL_MAP],
        held: &[&close],
    };
    // No limit on the close file: only a refusal that does not wait for it ever comes.
    let (mut app, _source) = city_with_gardens(&folder, source);
    choose(&mut app, GardenChoice::Ultra);

    assert_eq!(refusal(&mut app), Refusal::Invalid);

    assert_eq!(
        refused_error(&app),
        GardenError::DoesNotLoad {
            first: format!("{GARDENS_SOURCE}://{INFILL_MAP}"),
            count: 1,
        }
    );
}

/// The close species' handles, while the gardens hold them.
fn close_species(app: &App) -> &SpeciesMeshes {
    let key = (Tier::Close, fixtures::CLOSE_SPECIES.to_owned());
    &app.world().resource::<GardenSpecies>().0[&key]
}

#[test]
fn a_close_file_that_arrives_after_ultra_is_left_changes_nothing() {
    let scratch = Scratch::new("gardens-ultra-left-loading");
    let folder = release_with_close_models(&scratch);
    let close = close_file();
    let source = Source {
        held: &[&close],
        ..Source::default()
    };
    let (mut app, reader) = city_with_gardens(&folder, source);
    fit(&mut app);
    choose(&mut app, GardenChoice::Ultra);
    run_until(&mut app, "the close mesh asked for", |app| {
        !close_meshes_asked_for(app).is_empty()
    });
    assert_stays_unswapped(&mut app);
    // Kept so that the load still ends once the gardens have let go.
    let late = close_species(&app).mesh.clone();

    choose(&mut app, GardenChoice::High);
    fit(&mut app);
    reader.let_go(&close);
    run_until(&mut app, "the late close mesh", |app| {
        app.world()
            .resource::<AssetServer>()
            .load_state(&late)
            .is_loaded()
    });

    for _ in 0..QUIET_FRAMES {
        app.update();
        assert!(garden_root_shown(&mut app));
        assert_eq!(hidden_modules(&mut app), SUPERSEDED);
    }
    assert!(!app.world().resource::<GardenSpecies>().has_close_meshes());
    assert_eq!(samples(&mut app).len(), EVERY_SAMPLE_AT_ULTRA - 1);
}

/// Whether the mesh and the map are each in `Assets`.
fn stored(app: &App, mesh: AssetId<Mesh>, map: AssetId<Image>) -> (bool, bool) {
    let world = app.world();
    (
        world.resource::<Assets<Mesh>>().contains(mesh),
        world.resource::<Assets<Image>>().contains(map),
    )
}

/// The close sheets use authored directions, repeating UVs and u32 indices on disk.
/// Pad the legacy case to put its last corner beyond the u16 compression limit.
fn close_bed_glb(name: &str, legacy: bool) -> Vec<u8> {
    let count = if legacy { 65_537_u32 } else { 3 };
    let mut binary = Vec::new();
    let mut views = Vec::new();
    let mut accessors = Vec::new();
    let mut attributes = json!({});
    let mut stream = |key: &str, values: &[f32]| {
        let index = views.len();
        let start = binary.len();
        for (corner, row) in values.chunks_exact(values.len() / 3).enumerate() {
            let bytes: Vec<_> = row.iter().flat_map(|x| x.to_le_bytes()).collect();
            let copies = if corner == 1 { count - 2 } else { 1 };
            for _ in 0..copies {
                binary.extend_from_slice(&bytes);
            }
        }
        views.push(json!({"buffer": 0, "byteOffset": start, "byteLength": binary.len() - start}));
        accessors.push(
            json!({"bufferView": index, "componentType": 5126, "count": count,
                              "type": format!("VEC{}", values.len() / 3)}),
        );
        attributes[key] = json!(index);
    };
    stream("POSITION", &[0., 0., 0., 1., 0., 0., 0., 1., 0.]);
    stream("TEXCOORD_0", &[-9.25, 11.5, -9., 11.5, -9.25, 11.]);
    stream("NORMAL", &[0., 0., 1.].repeat(3));
    stream("TANGENT", &[1., 0., 0., -1.].repeat(3));
    if legacy || name.starts_with("bed-earth-") {
        stream("COLOR_0", &[1., 2., 4., 1.].repeat(3));
    }
    if legacy {
        stream("TEXCOORD_1", &[0.; 6]);
    }
    accessors[0]["min"] = json!([0, 0, 0]);
    accessors[0]["max"] = json!([1, 1, 0]);
    let index = views.len();
    views.push(json!({"buffer": 0, "byteOffset": binary.len(), "byteLength": 12}));
    binary.extend([0, 1, count - 1].into_iter().flat_map(u32::to_le_bytes));
    accessors
        .push(json!({"bufferView": index, "componentType": 5125, "count": 3, "type": "SCALAR"}));
    let mut primitive = json!({"attributes": attributes, "indices": index, "material": 0});
    if !legacy {
        primitive["extras"] = json!({"stationaryBed": true});
    }
    let map = ktx2();
    views.push(json!({"buffer": 0, "byteOffset": binary.len(), "byteLength": map.len()}));
    binary.extend(map);
    let doc = json!({
        "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0}], "meshes": [{"primitives": [primitive]}],
        "materials": [{"name": name, "doubleSided": true,
                       "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}}],
        "textures": [{"source": 0}], "images": [{"mimeType": "image/ktx2", "bufferView": index + 1}],
        "accessors": accessors, "bufferViews": views, "buffers": [{"byteLength": binary.len()}],
    });
    container(doc.to_string().into_bytes(), binary)
}

#[test]
fn a_close_bed_arrives_packed_and_still_and_leaves_with_ultra() {
    for preset in [StartupGraphics::Compact, StartupGraphics::Full] {
        check_loaded_bed("bed-earth-p0p0", true, 40, preset);
        check_loaded_bed("bed-earth-p0p0", false, 36, preset);
        check_loaded_bed("bed-moss-p0p0", false, 28, preset);
    }
}

fn check_loaded_bed(name: &str, legacy: bool, stride: u64, preset: StartupGraphics) {
    let scratch = Scratch::new("gardens-packed-bed");
    let folder = release_with_bed(&scratch, name, legacy);
    let (mut app, reader) = city_with_gardens(&folder, Source::default());
    app.insert_resource(preset);
    fit(&mut app);
    assert_eq!(
        reader.times_read(&layout::species_file(Tier::Close, name)),
        0
    );
    fit_anew(&mut app, GardenChoice::Ultra);
    assert_eq!(
        reader.times_read(&layout::species_file(Tier::Close, name)),
        1
    );
    check_packed_bed_and_release(&mut app, name, legacy, stride);
}

fn release_with_bed(scratch: &Scratch, name: &str, legacy: bool) -> PathBuf {
    let folder = release_with_close_models(scratch);
    fixtures::write(&folder, &close_file(), &close_bed_glb(name, legacy));
    let layout = fixtures::close_layout()
        .to_string()
        .replace(fixtures::CLOSE_SPECIES, name);
    fixtures::write(&folder, "garden-layout.json", layout.as_bytes());
    for tier in Tier::ALL {
        std::fs::rename(
            folder.join(layout::species_file(tier, fixtures::CLOSE_SPECIES)),
            folder.join(layout::species_file(tier, name)),
        )
        .expect("a bed in place of the fixture tree");
    }
    fixtures::seal(&folder);
    folder
}

fn check_packed_bed_and_release(app: &mut App, name: &str, legacy: bool, stride: u64) {
    let world = app.world();
    let species = world.resource::<GardenSpecies>();
    let close = &species.0[&(Tier::Close, name.to_owned())];
    let id = close.mesh.id();
    let meshes = world.resource::<Assets<Mesh>>();
    let mesh = meshes.get(id).expect("the packed close mesh");
    assert!(matches!(
        mesh.attribute(Mesh::ATTRIBUTE_NORMAL),
        Some(VertexAttributeValues::Snorm16x2(_))
    ));
    assert!(matches!(
        mesh.attribute(Mesh::ATTRIBUTE_POSITION),
        Some(VertexAttributeValues::Float32x3(_))
    ));
    assert!(matches!(mesh.attribute(Mesh::ATTRIBUTE_TANGENT),
        Some(VertexAttributeValues::Snorm16x2(t)) if t[0][1] < 0));
    assert!(matches!(mesh.attribute(Mesh::ATTRIBUTE_UV_0),
        Some(VertexAttributeValues::Float32x2(uv)) if uv[0] == [-9.25, 11.5]));
    if name.starts_with("bed-earth-") {
        assert!(matches!(mesh.attribute(Mesh::ATTRIBUTE_COLOR),
            Some(VertexAttributeValues::Float16x4(c)) if c[0][2].to_f32() == 4.));
    } else {
        assert!(mesh.attribute(Mesh::ATTRIBUTE_COLOR).is_none());
    }
    if legacy {
        assert!(matches!(mesh.attribute(Mesh::ATTRIBUTE_UV_1),
            Some(VertexAttributeValues::Float16x2(w)) if w[0].map(|v| v.to_f32()) == [0., 0.]));
        assert!(matches!(mesh.indices(), Some(Indices::U32(i)) if i == &[0, 1, 65_536]));
    } else {
        assert!(mesh.attribute(Mesh::ATTRIBUTE_UV_1).is_none());
        assert!(matches!(mesh.indices(), Some(Indices::U16(i)) if i == &[0, 1, 2]));
    }
    assert_eq!(mesh.get_vertex_size(), stride);
    let mut layouts = MeshVertexBufferLayouts::default();
    let layout = mesh.get_mesh_vertex_buffer_layout(&mut layouts);
    assert_eq!(
        layout.0.get_attribute_compression(),
        MeshAttributeCompressionFlags::COMPRESS_NORMAL
            | MeshAttributeCompressionFlags::COMPRESS_TANGENT
    );
    let sample = three_corners(mesh).expect("a packed warm-up sample");
    assert_eq!(sample.get_mesh_vertex_buffer_layout(&mut layouts), layout);
    let detail = &species.0[&(Tier::Detail, name.to_owned())];
    assert_eq!(
        meshes
            .get(&detail.mesh)
            .expect("the detail mesh")
            .get_vertex_size(),
        12 + 12 + 8
    );
    let material = world
        .resource::<Assets<GardenMaterial>>()
        .get(&close.material)
        .expect("the close bed material");
    assert!(material.base.double_sided && material.base.cull_mode.is_none());
    assert!(material.base.base_color_texture.is_some());
    let wind = material.extension.wind;
    assert_eq!((wind.breeze, wind.contact_gain), (0., 0.));
    fit_anew(app, GardenChoice::High);
    run_until(app, "close bed released", |app| {
        !app.world().resource::<Assets<Mesh>>().contains(id)
    });
}

fn assert_packed_normals(app: &App, name: &str) {
    let world = app.world();
    let key = (Tier::Close, name.to_owned());
    let plant = &world.resource::<GardenSpecies>().0[&key];
    let mesh = world.resource::<Assets<Mesh>>().get(&plant.mesh).unwrap();
    assert!(
        matches!(
            mesh.attribute(Mesh::ATTRIBUTE_NORMAL),
            Some(VertexAttributeValues::Snorm16x2(_))
        ),
        "{name} lost its packed normals"
    );
}

/// During gradual removal the old entities can hold their mesh past the surface's lifetime.
fn return_with_old_mesh(folder: &Path, name: &str, preset: StartupGraphics) {
    let (mut app, reader) = city_with_gardens(folder, Source::default());
    app.insert_resource(preset);
    choose(&mut app, GardenChoice::Ultra);
    fit(&mut app);
    assert_packed_normals(&app, name);
    let key = (Tier::Close, name.to_owned());
    let close = &app.world().resource::<GardenSpecies>().0[&key];
    let held = close.mesh.clone();
    let surface = close.surface.as_ref().unwrap().id();
    fit_anew(&mut app, GardenChoice::High);
    run_until(&mut app, "the old material to leave", |app| {
        !app.world()
            .resource::<Assets<StandardMaterial>>()
            .contains(surface)
    });
    assert!(app.world().resource::<Assets<Mesh>>().contains(&held));
    fit_anew(&mut app, GardenChoice::Ultra);
    assert_eq!(
        app.world().resource::<GardenSpecies>().0[&key].mesh.id(),
        held.id()
    );
    assert_packed_normals(&app, name);
    assert_eq!(
        reader.times_read(&layout::species_file(Tier::Close, name)),
        2
    );
}

#[test]
fn returning_to_ultra_keeps_the_old_bed_mesh_packed() {
    let scratch = Scratch::new("gardens-return-packed-bed");
    let name = "bed-earth-p0p0";
    let folder = release_with_bed(&scratch, name, false);
    return_with_old_mesh(&folder, name, StartupGraphics::Full);
}

#[test]
fn returning_to_ultra_keeps_the_old_plant_mesh_packed_on_compact() {
    let scratch = Scratch::new("gardens-return-packed-plant");
    let folder = release_with_close_models(&scratch);
    return_with_old_mesh(&folder, fixtures::CLOSE_SPECIES, StartupGraphics::Compact);
}

#[test]
fn detail_that_finishes_on_low_keeps_its_surface_for_high() {
    let scratch = Scratch::new("gardens-finish-detail-on-low");
    let folder = release_with_close_models(&scratch);
    let name = fixtures::CLOSE_SPECIES;
    let file = layout::species_file(Tier::Detail, name);
    let key = (Tier::Detail, name.to_owned());
    let (mut app, source) = city_with_gardens(&folder, Served::Never.source(&[&file]));
    run_until(&mut app, "High to request detail", |app| {
        app.world().resource::<GardenSpecies>().0.contains_key(&key)
    });
    fit_anew(&mut app, GardenChoice::Low);
    source.let_go(&file);
    run_until(&mut app, "the detail primitive on Low", |app| {
        let plant = &app.world().resource::<GardenSpecies>().0[&key];
        app.world().resource::<Assets<Mesh>>().contains(&plant.mesh)
    });
    app.update();
    assert!(
        app.world().resource::<GardenSpecies>().0[&key]
            .surface
            .is_some()
    );
    fit_anew(&mut app, GardenChoice::High);
    assert_eq!(source.times_read(&file), 1);
}

#[test]
fn leaving_ultra_takes_the_close_mesh_and_its_map_out_of_the_assets() {
    let scratch = Scratch::new("gardens-ultra-left-assets");
    let folder = release_with_close_models(&scratch);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    choose(&mut app, GardenChoice::Ultra);
    fit(&mut app);
    let close = close_species(&app);
    let material = app
        .world()
        .resource::<Assets<GardenMaterial>>()
        .get(&close.material)
        .expect("the close material");
    let mesh = close.mesh.id();
    let map = material
        .base
        .base_color_texture
        .as_ref()
        .expect("a map")
        .id();
    assert_eq!(stored(&app, mesh, map), (true, true), "held at Ultra");

    fit_anew(&mut app, GardenChoice::High);

    run_until(&mut app, "the end of the close mesh and map", |app| {
        stored(app, mesh, map) == (false, false)
    });
}

/// Chooses `choice` and runs until its gardens are fitted and told of.
fn fit_anew(app: &mut App, choice: GardenChoice) {
    choose(app, choice);
    app.update();
    fit(app);
}

/// The quality and plant bytes of every fit marked for the memory log since the last call.
fn fits_marked(app: &mut App) -> Vec<(&'static str, u64)> {
    app.world_mut()
        .resource_mut::<Messages<MemoryMoment>>()
        .drain()
        .filter_map(|moment| match moment {
            MemoryMoment::GardensFitted {
                quality,
                plant_bytes,
            } => Some((quality, plant_bytes)),
            MemoryMoment::HomeShown => None,
        })
        .collect()
}

#[test]
fn each_fitted_quality_is_marked_once_with_the_bytes_of_its_plants() {
    let scratch = Scratch::new("gardens-memory-moments");
    let folder = release_with_close_models(&scratch);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    fit(&mut app);
    let high = fits_marked(&mut app);
    app.update();
    assert!(fits_marked(&mut app).is_empty(), "once a choice");

    fit_anew(&mut app, GardenChoice::Ultra);
    let ultra = fits_marked(&mut app);

    let ([("high", high_bytes)], [("ultra", ultra_bytes)]) = (high.as_slice(), ultra.as_slice())
    else {
        panic!("{high:?} then {ultra:?}");
    };
    assert!(*high_bytes > 0);
    assert!(ultra_bytes > high_bytes, "the close mesh and its map");
}

#[test]
fn ultra_says_once_which_close_meshes_it_draws() {
    type WriteRelease = fn(&Scratch) -> PathBuf;
    let cases: [(&str, WriteRelease, &str); 3] = [
        (
            "close",
            release_with_close_models,
            "Ultra draws the close meshes of 1 species, ranged for 720 lines",
        ),
        (
            "two-tiers",
            |scratch| release_with_models(scratch, &[INFILL_COVER]),
            "Ultra draws as High: this release has no close meshes",
        ),
        (
            "no-usable-close",
            |scratch| {
                let folder = release_with_close_models(scratch);
                std::fs::remove_file(folder.join(close_file())).expect("the file goes");
                folder
            },
            "Ultra holds no close mesh: none of the release's can be used",
        ),
    ];
    for (name, release, line) in cases {
        let scratch = Scratch::new(&format!("gardens-ultra-told-{name}"));
        let folder = release(&scratch);
        let (mut app, _source) = city_with_gardens(&folder, Source::default());
        fit(&mut app);

        let log = logged_by(&scratch, || {
            fit_anew(&mut app, GardenChoice::Ultra);
            app.update();
        });

        assert_eq!(log.matches(line).count(), 1, "{log}");
    }
}

/// The map that both close meshes name, in the folder beside them.
fn close_map() -> String {
    format!("{}leaf.ktx2", layout::close_maps_folder())
}

/// `release_with_two_close_models` whose close meshes name one map beside them.
fn release_with_a_shared_close_map(scratch: &Scratch) -> PathBuf {
    let folder = release_with_two_close_models(scratch);
    for (species, file) in [
        (fixtures::CLOSE_SPECIES, close_file()),
        (fixtures::OTHER_SPECIES, other_close_file()),
    ] {
        let model = glb(&[species], ColourMap::Beside("maps/leaf.ktx2"));
        fixtures::write(&folder, &file, &model);
    }
    fixtures::write(&folder, &close_map(), &ktx2());
    fixtures::seal(&folder);
    folder
}

/// The colour map that the close mesh of `species` wears.
fn close_colour_map(app: &App, species: &str) -> AssetId<Image> {
    let meshes = app
        .world()
        .resource::<GardenSpecies>()
        .close_of(species)
        .expect("a close mesh");
    let material = app
        .world()
        .resource::<Assets<GardenMaterial>>()
        .get(&meshes.material)
        .expect("its material");
    material
        .base
        .base_color_texture
        .as_ref()
        .expect("a map")
        .id()
}

#[test]
fn two_species_that_name_one_close_map_hold_one_image() {
    let scratch = Scratch::new("gardens-close-shared-map");
    let folder = release_with_a_shared_close_map(&scratch);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    fit(&mut app);

    fit_anew(&mut app, GardenChoice::Ultra);

    let [one, other] = [fixtures::CLOSE_SPECIES, fixtures::OTHER_SPECIES]
        .map(|species| close_colour_map(&app, species));
    assert_eq!(one, other);
    let path = app.world().resource::<AssetServer>().get_path(one);
    assert_eq!(
        path.map(|path| path.to_string()),
        Some(format!("{GARDENS_SOURCE}://{}", close_map()))
    );
}

#[test]
fn a_bad_missing_or_unlisted_close_map_costs_the_close_meshes_and_nothing_else() {
    type Spoil = fn(&Path);
    let cases: [(&str, Spoil, Refusal); 3] = [
        (
            "pin",
            |folder| fixtures::write(folder, &close_map(), b"changed after sealing"),
            Refusal::Pin,
        ),
        (
            "missing",
            |folder| std::fs::remove_file(folder.join(close_map())).expect("the map goes"),
            Refusal::Missing,
        ),
        (
            "unlisted",
            |folder| fixtures::unlist(folder, &close_map()),
            Refusal::Invalid,
        ),
    ];
    for (name, spoil, reason) in cases {
        let scratch = Scratch::new(&format!("gardens-close-map-{name}"));
        let folder = release_with_a_shared_close_map(&scratch);
        spoil(&folder);
        let (mut app, _source) = city_with_gardens(&folder, Source::default());

        let log = logged_by(&scratch, || {
            fit(&mut app);
            fit_anew(&mut app, GardenChoice::Ultra);
        });

        assert_the_gardens_are_whole(&mut app, name);
        assert_eq!(close_meshes_asked_for(&app), Vec::<String>::new(), "{name}");
        assert_every_plant_is_drawn_whole(&mut app, &[], name);
        for file in [close_file(), other_close_file()] {
            let line = format!(
                "Home: garden close mesh unavailable file={file} reason={reason}: \
                 the gardens file {} ",
                close_map()
            );
            assert_eq!(log.matches(&line).count(), 1, "{name}: {log}");
        }
    }
}

#[test]
fn no_close_mesh_is_asked_for_before_the_close_maps_are_read() {
    let scratch = Scratch::new("gardens-close-map-hung-read");
    let folder = release_with_a_shared_close_map(&scratch);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    let bytes = std::fs::read(folder.join(close_map())).expect("the close map");
    make_the_read_never_return(&folder, &close_map());
    fit(&mut app);
    choose(&mut app, GardenChoice::Ultra);
    run_until(&mut app, "the close files read", |app| {
        let checks = &app.world().resource::<CloseLoad>().checks;
        !checks.is_empty() && checks.values().all(|check| check.is_finished())
    });

    for _ in 0..QUIET_FRAMES {
        app.update();
        assert_eq!(close_meshes_asked_for(&app), Vec::<String>::new());
        assert_eq!(count::<GardenDecoration>(&mut app), 0);
        assert_nothing_has_swapped(&mut app);
    }

    // The limit on the close meshes covers their maps too.
    app.insert_resource(CloseWaitLimit(CLOSE_WAIT_LIMIT_S));
    let log = logged_by(&scratch, || fit(&mut app));
    let both = [fixtures::CLOSE_SPECIES, fixtures::OTHER_SPECIES];
    assert_the_gardens_are_whole(&mut app, "the maps late");
    assert_eq!(close_meshes_asked_for(&app), Vec::<String>::new());
    assert_every_plant_is_drawn_whole(&mut app, &[], "the maps late");
    assert_eq!(late_close_meshes(&app), both);
    assert_eq!(log.matches(&late_line(2)).count(), 1, "{log}");
    assert!(!log.contains(UNAVAILABLE), "{log}");

    let opened = fitted_bed(&mut app);
    std::fs::write(folder.join(close_map()), bytes).expect("the FIFO takes the map");
    run_until_planted_anew(&mut app, opened);
    assert_every_plant_is_drawn_whole(&mut app, &both, "the maps came in");
}

#[test]
fn the_close_maps_are_read_anew_when_ultra_is_chosen_again() {
    let scratch = Scratch::new("gardens-close-map-anew");
    let folder = release_with_a_shared_close_map(&scratch);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    fit(&mut app);
    fit_anew(&mut app, GardenChoice::Ultra);
    assert!(!close_meshes_asked_for(&app).is_empty());
    fit_anew(&mut app, GardenChoice::High);
    fixtures::write(&folder, &close_map(), b"changed since");

    fit_anew(&mut app, GardenChoice::Ultra);

    assert_eq!(close_meshes_asked_for(&app), Vec::<String>::new());
}

/// Says what the render world saw of the plants' shader, as its watch would.
fn plant_shader_reads(app: &App, report: ShaderReport) {
    app.world()
        .resource::<ShaderWatch<Plants>>()
        .publish(report);
}

/// How many quiet frames pass after the samples are drawn before the next one swaps.
fn quiet_frames_before_the_swap() -> usize {
    let scratch = Scratch::new("gardens-shader-control");
    let folder = release_with_models(&scratch, &[INFILL_COVER]);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    samples_drawn(&mut app);
    let mut frames = 0;
    run_until(&mut app, "the fit", |app| {
        frames += 1;
        count::<Fitted>(app) > 0
    });
    // The first count is made before any frame, and the last frame swaps.
    frames - 2
}

#[test]
fn a_plant_shader_that_fails_before_the_swap_keeps_the_old_trees() {
    let quiet = quiet_frames_before_the_swap();
    let scratch = Scratch::new("gardens-shader-before");
    let folder = release_with_models(&scratch, &[INFILL_COVER]);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    samples_drawn(&mut app);
    for _ in 0..quiet {
        app.update();
    }
    assert_nothing_has_swapped(&mut app);

    // The next frame would swap.
    let reason = "failed before the swap".to_owned();
    plant_shader_reads(&app, ShaderReport::Failed(reason.clone()));
    let log = logged_by(&scratch, || assert_stays_unswapped(&mut app));

    let error = refused_error(&app);
    assert_eq!(error, GardenError::BrokenShader { reason });
    // Only this app's refusal names this error: another test's lines can land in the log.
    let refused_for_this = format!("gardens unavailable reason=invalid: {error}\n");
    assert_eq!(log.matches(&refused_for_this).count(), 1, "{log}");
    assert_the_city_is_as_it_was(&mut app);
}

#[test]
fn a_plant_shader_that_fails_after_the_swap_gives_the_old_trees_back() {
    let scratch = Scratch::new("gardens-shader-after");
    let folder = release_with_models(&scratch, &[INFILL_COVER]);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    fit(&mut app);
    assert!(garden_root_shown(&mut app));

    let reason = "failed after the swap".to_owned();
    plant_shader_reads(&app, ShaderReport::Failed(reason.clone()));
    // One frame refuses, the next takes the gardens away.
    app.update();
    app.update();

    assert_eq!(refused_error(&app), GardenError::BrokenShader { reason });
    assert_the_city_is_as_it_was(&mut app);
}

#[test]
fn a_plant_shader_that_is_retried_and_then_built_swaps_as_ever() {
    let scratch = Scratch::new("gardens-shader-retried");
    let folder = release_with_models(&scratch, &[INFILL_COVER]);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    compiling(&app, 1);
    let retrying = ShaderReport::Retrying("an import is not there yet".to_owned());
    plant_shader_reads(&app, retrying);
    samples_drawn(&mut app);

    // Longer than the retry after which the city's other shaders are given up.
    run_past_the_limit(&mut app);
    assert_nothing_has_swapped(&mut app);
    assert!(matches!(
        app.world().resource::<GardenState>().release,
        ReleaseCheck::Ready(_)
    ));

    plant_shader_reads(&app, ShaderReport::Clear);
    compiling(&app, 0);
    fit(&mut app);
    assert!(garden_root_shown(&mut app));
    assert_eq!(hidden_modules(&mut app), SUPERSEDED);
    assert_eq!(shown_replacements(&mut app), REPLACED);
}

/// The plant meshes of the fixture at High: a detail and a distance mesh for each plant.
const MESHES_AT_HIGH: usize = 2 * fixtures::PLANTS.len();
/// The meshes of the fixture's largest cell at High; the two others hold two each.
const LARGEST_CELL_AT_HIGH: usize = 4;

/// Sets how many meshes a picture may plant or remove once the city shows.
pub(super) fn set_portion(app: &mut App, meshes: usize) {
    app.world_mut().resource_mut::<Portion>().size = meshes;
}

/// How many plant meshes each bed holds, one on its way out too.
fn meshes_by_bed(app: &mut App) -> BTreeMap<Entity, usize> {
    let world = app.world_mut();
    let chunks: Vec<Entity> = world
        .query_filtered::<&ChildOf, With<GardenDecoration>>()
        .iter(world)
        .map(ChildOf::parent)
        .collect();
    let mut beds = BTreeMap::new();
    for chunk in chunks {
        let bed = world
            .get::<ChildOf>(chunk)
            .expect("a chunk under its bed")
            .parent();
        *beds.entry(bed).or_default() += 1;
    }
    beds
}

/// How many meshes `now` holds that `before` did not, bed by bed.
fn gained(before: &BTreeMap<Entity, usize>, now: &BTreeMap<Entity, usize>) -> usize {
    now.iter()
        .map(|(bed, &meshes)| meshes.saturating_sub(before.get(bed).copied().unwrap_or(0)))
        .sum()
}

/// Runs pictures until `done`, telling it how many meshes each one planted and removed.
fn run_pictures_until(
    app: &mut App,
    what: &str,
    mut done: impl FnMut(&mut App, usize, usize) -> bool,
) {
    let mut before = meshes_by_bed(app);
    run_until(app, what, |app| {
        let now = meshes_by_bed(app);
        let (planted, removed) = (gained(&before, &now), gained(&now, &before));
        before = now;
        done(app, planted, removed)
    });
}

fn largest_chunk(app: &mut App) -> usize {
    let world = app.world_mut();
    world
        .query_filtered::<&Children, With<GardenChunk>>()
        .iter(world)
        .map(|plants| plants.len())
        .max()
        .expect("a chunk")
}

fn beds_shown(app: &mut App) -> usize {
    let world = app.world_mut();
    world
        .query_filtered::<&Visibility, With<GardenBed>>()
        .iter(world)
        .filter(|visibility| **visibility != Visibility::Hidden)
        .count()
}

#[test]
fn a_bed_goes_in_a_portion_a_picture_and_is_not_shown_until_it_is_whole() {
    // Chunks of 2, 4 and 2 meshes: a chunk larger than the portion takes a picture of its own.
    for (portion, pictures) in [(1, 3), (6, 2)] {
        let scratch = Scratch::new(&format!("gardens-portions-{portion}"));
        let folder = release_with_models(&scratch, &[INFILL_COVER]);
        let (mut app, _source) = city_with_gardens(&folder, Source::default());
        set_portion(&mut app, portion);
        let most = portion.max(LARGEST_CELL_AT_HIGH);
        let (mut meshes, mut planting_pictures) = (0, 0);

        let log = logged_by(&scratch, || {
            run_pictures_until(&mut app, "the whole bed", |app, planted, _| {
                assert!(planted <= most, "{planted} meshes in one picture");
                meshes += planted;
                planting_pictures += usize::from(planted > 0);
                if meshes < MESHES_AT_HIGH {
                    assert_eq!(beds_shown(app), 0, "half a bed");
                    assert_eq!(count::<GardenRoot>(app), 0, "not whole");
                    assert_nothing_has_swapped(app);
                }
                count::<Fitted>(app) > 0
            });
        });

        assert_eq!((meshes, planting_pictures), (MESHES_AT_HIGH, pictures));
        let line = format!("Home gardens: planted in {pictures} pictures, ");
        assert_eq!(log.matches(&line).count(), 1, "{log}");
    }
}

/// A plant mesh's place in its chunk, where it fades in and out, its chunk's place, reach and roots, and
/// whether it changes in time and takes shadows on its back.
type Placed = (Transform, [Range<f32>; 2], Transform, f32, Aabb, bool, bool);

/// Every plant mesh by its name.
fn planted_places(app: &mut App) -> BTreeMap<String, Placed> {
    let world = app.world_mut();
    let mut plants = world.query::<(
        &GardenDecoration,
        &Transform,
        &VisibilityRange,
        &ChildOf,
        Has<ChangesInTime>,
        Has<TransmittedShadowReceiver>,
    )>();
    let mut places = BTreeMap::new();
    for (name, place, range, chunk, changes, lit) in plants.iter(world) {
        let chunk = world.entity(chunk.parent());
        let of_chunk = chunk.get::<GardenChunk>().expect("a chunk");
        let at = *chunk.get::<Transform>().expect("a chunk's place");
        let placed = (
            *place,
            [range.start_margin.clone(), range.end_margin.clone()],
            at,
            of_chunk.reach_m,
            of_chunk.roots,
            changes,
            lit,
        );
        assert!(places.insert(name.0.clone(), placed).is_none());
    }
    places
}

/// The fitted Ultra bed, planted a `portion` a picture, its picture's height turning to `lines`
/// once the first chunk is in.
fn ultra_bed(name: &str, portion: usize, lines: ViewLines) -> BTreeMap<String, Placed> {
    let scratch = Scratch::new(name);
    let folder = release_with_close_models(&scratch);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    set_portion(&mut app, portion);
    choose(&mut app, GardenChoice::Ultra);
    run_until(&mut app, "the first chunk", |app| {
        count::<GardenDecoration>(app) > 0
    });
    app.insert_resource(lines);
    fit(&mut app);
    planted_places(&mut app)
}

#[test]
fn a_bed_planted_in_portions_is_the_one_planted_in_one_go() {
    let at_once = ultra_bed("gardens-portions-at-once", usize::MAX, ViewLines::L720);
    let in_portions = ultra_bed("gardens-portions-one-by-one", 1, ViewLines::L720);

    assert_eq!(in_portions, at_once);
}

#[test]
fn a_picture_height_changed_mid_planting_leaves_every_chunk_with_the_new_ranges() {
    // Planted in one go, the whole bed is there before the height turns, and is ranged anew.
    let before = ultra_bed(
        "gardens-portions-height-before",
        usize::MAX,
        ViewLines::L720,
    );
    let at_once = ultra_bed(
        "gardens-portions-height-at-once",
        usize::MAX,
        ViewLines::L2160,
    );
    let in_portions = ultra_bed("gardens-portions-height-in-portions", 1, ViewLines::L2160);

    assert_ne!(at_once, before, "the height changes the ranges");
    assert_eq!(in_portions, at_once);
}

#[test]
fn a_takeover_shows_one_bed_in_every_picture_and_removes_the_old_one_in_portions() {
    let scratch = Scratch::new("gardens-portions-takeover");
    let folder = release_with_two_close_models(&scratch);
    let file = other_close_file();
    let files = [file.as_str()];
    let (mut app, source) = city_with_gardens(&folder, Served::Never.source(&files));
    fit(&mut app);
    wait_out_the_close_file(&mut app);
    let opened = fitted_bed(&mut app);
    let portion = largest_chunk(&mut app);
    set_portion(&mut app, portion);
    source.let_go(&file);
    let (mut most, mut removing_pictures) = (0, 0);

    run_pictures_until(&mut app, "the old bed removed", |app, planted, removed| {
        assert_one_garden_is_shown(app);
        most = most.max(planted + removed);
        removing_pictures += usize::from(removed > 0);
        fitted_bed(app) != opened && count::<Uprooted>(app) == 0
    });

    assert!(most <= portion.max(largest_chunk(&mut app)), "{most}");
    assert!(removing_pictures > 1, "{removing_pictures}");
    assert_eq!(count::<GardenBed>(&mut app), 1);
    assert_eq!(meshes_by_bed(&mut app).len(), 1);
}

/// A High bed with its first chunk in and more to come, a chunk a picture.
fn mid_planting(scratch: &Scratch) -> App {
    let folder = release_with_models(scratch, &[INFILL_COVER]);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    set_portion(&mut app, 1);
    run_until(&mut app, "the first chunk", |app| {
        count::<GardenDecoration>(app) > 0
    });
    assert!(count::<GardenDecoration>(&mut app) < MESHES_AT_HIGH);
    app
}

fn run_until_nothing_is_uprooted(app: &mut App) {
    run_until(app, "the removal", |app| count::<Uprooted>(app) == 0);
}

fn assert_no_bed_and_no_plant(app: &mut App) {
    for _ in 0..QUIET_FRAMES {
        assert_eq!(count::<GardenBed>(app), 0);
        assert_eq!(count::<Uprooted>(app), 0);
        assert_eq!(count::<GardenChunk>(app), 0);
        assert_eq!(count::<GardenDecoration>(app), 0);
        app.update();
    }
}

#[test]
fn changing_auto_profiles_mid_planting_keeps_only_the_final_bed() {
    let scratch = Scratch::new("gardens-auto-half-bed");
    let folder = release_with_two_close_models(&scratch);
    let (mut app, _) = city_with_gardens(&folder, Source::default());
    set_portion(&mut app, 1);
    // Both profiles request Ultra. Changing the plant list must replace
    // a partial bed even when the row's effective quality is unchanged.
    for profile in [
        StartupGraphics::Balanced,
        StartupGraphics::Full,
        StartupGraphics::Balanced,
    ] {
        app.insert_resource(profile);
        app.world_mut()
            .run_system_once(read_the_gardens_row)
            .unwrap();
        app.update();
        run_until(&mut app, "a partial Ultra bed", |app| {
            count::<BedBeingPlanted>(app) > 0 && count::<GardenChunk>(app) > 0
        });
        assert_eq!(count::<GardenRoot>(&mut app), 0);
        let ReleaseCheck::Ready(release) = &app.world().resource::<GardenState>().release else {
            panic!("a partial bed has a checked release");
        };
        assert_eq!(release.profile, profile);
        if profile == StartupGraphics::Balanced {
            assert_packed_normals(&app, fixtures::CLOSE_SPECIES);
        }
    }
    fit(&mut app);
    run_until_nothing_is_uprooted(&mut app);
    assert_eq!(count::<GardenBed>(&mut app), 1);
    assert_every_plant_is_drawn_whole(
        &mut app,
        &[fixtures::CLOSE_SPECIES, fixtures::OTHER_SPECIES],
        "back on Balanced Auto",
    );
}

#[test]
fn a_new_quality_mid_planting_leaves_nothing_of_the_half_bed() {
    let scratch = Scratch::new("gardens-portions-new-quality");
    let mut app = mid_planting(&scratch);

    choose(&mut app, GardenChoice::Low);
    fit(&mut app);
    run_until_nothing_is_uprooted(&mut app);

    assert_eq!(count::<GardenBed>(&mut app), 1);
    assert_eq!(count::<GardenDecoration>(&mut app), fixtures::PLANTS.len());
    assert_the_gardens_are_whole(&mut app, "Low");
}

#[test]
fn the_next_bed_is_whole_before_anything_of_the_last_one_is_removed() {
    let scratch = Scratch::new("gardens-portions-next-first");
    let folder = release_with_models(&scratch, &[INFILL_COVER]);
    let (mut app, _source) = city_with_gardens(&folder, Source::default());
    fit(&mut app);
    let last = count::<GardenDecoration>(&mut app);
    set_portion(&mut app, 1);

    choose(&mut app, GardenChoice::Low);
    app.update();
    run_until(&mut app, "the next bed", |app| {
        count::<GardenRoot>(app) == 1
    });

    assert_eq!(count::<Uprooted>(&mut app), 1);
    assert_eq!(
        count::<GardenDecoration>(&mut app),
        last + fixtures::PLANTS.len()
    );
}

#[test]
fn a_bed_on_its_way_out_is_no_bed_to_anyone() {
    let scratch = Scratch::new("gardens-portions-off");
    let mut app = mid_planting(&scratch);
    app.update();

    choose(&mut app, GardenChoice::Off);
    app.update();

    assert_eq!(count::<Uprooted>(&mut app), 1, "still being removed");
    assert!(count::<GardenDecoration>(&mut app) > 0);
    assert_eq!(count::<GardenBed>(&mut app), 0);
    assert_eq!(count::<GardenRoot>(&mut app), 0);
    assert_eq!(count::<GardenChunk>(&mut app), 0);
    let world = app.world_mut();
    let shown = world
        .query_filtered::<&Visibility, With<Uprooted>>()
        .single(world)
        .expect("the bed on its way out");
    assert_eq!(*shown, Visibility::Hidden);
    assert_nothing_has_swapped(&mut app);
    run_until_nothing_is_uprooted(&mut app);
    assert_no_bed_and_no_plant(&mut app);
    assert_the_city_is_as_it_was(&mut app);
}

#[test]
fn leaving_home_takes_the_half_bed_and_the_one_on_its_way_out_at_once() {
    let scratch = Scratch::new("gardens-portions-leave");
    let mut app = mid_planting(&scratch);
    app.update();
    // The High bed is on its way out and the Low one is laid out.
    choose(&mut app, GardenChoice::Low);
    app.update();
    assert_eq!(count::<Uprooted>(&mut app), 1);
    assert_eq!(count::<GardenBed>(&mut app), 1);

    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Match);
    app.update();

    assert_no_bed_and_no_plant(&mut app);
}

#[test]
fn a_refused_release_mid_planting_ends_it() {
    let scratch = Scratch::new("gardens-portions-refused");
    let mut app = mid_planting(&scratch);

    let reason = "failed mid planting".to_owned();
    plant_shader_reads(&app, ShaderReport::Failed(reason));
    // One picture refuses, the next takes the gardens away.
    app.update();
    app.update();
    run_until_nothing_is_uprooted(&mut app);

    assert_no_bed_and_no_plant(&mut app);
    assert_the_city_is_as_it_was(&mut app);
}

#[test]
fn a_close_mesh_late_mid_planting_starts_the_bed_anew_without_it() {
    let scratch = Scratch::new("gardens-portions-lost-close");
    let folder = release_with_two_close_models(&scratch);
    // Planting waits for decoded geometry. A texture can still be outstanding
    // when the first chunk is planted. Delay only the second model's map.
    let model = glb(
        &[fixtures::OTHER_SPECIES],
        ColourMap::Beside("maps/leaf.ktx2"),
    );
    fixtures::write(&folder, &other_close_file(), &model);
    let file = close_map();
    fixtures::write(&folder, &file, &ktx2());
    fixtures::seal(&folder);
    let files = [file.as_str()];
    let (mut app, _source) = city_with_gardens(&folder, Served::Never.source(&files));
    fit(&mut app);
    set_portion(&mut app, 1);
    choose(&mut app, GardenChoice::Ultra);
    run_pictures_until(&mut app, "a chunk of the Ultra bed", |_, planted, _| {
        planted > 0
    });
    let half: Vec<Entity> = meshes_by_bed(&mut app).into_keys().collect();
    assert!(!half.is_empty());
    assert_eq!(count::<GardenRoot>(&mut app), 0, "still being planted");

    app.insert_resource(CloseWaitLimit(0.0));
    fit(&mut app);
    run_until_nothing_is_uprooted(&mut app);

    assert!(half.iter().all(|&bed| app.world().get_entity(bed).is_err()));
    assert_eq!(count::<GardenBed>(&mut app), 1);
    assert_eq!(late_close_meshes(&app), [fixtures::OTHER_SPECIES]);
    assert_every_plant_is_drawn_whole(&mut app, &[fixtures::CLOSE_SPECIES], "after the timeout");
}

#[test]
fn a_city_lost_mid_planting_takes_the_half_bed_with_it() {
    let scratch = Scratch::new("gardens-portions-lost-city");
    let mut app = mid_planting(&scratch);

    let world = app.world_mut();
    let city = world
        .query_filtered::<Entity, With<CityRoot>>()
        .single(world)
        .expect("the city");
    world.despawn(city);
    app.update();

    assert_no_bed_and_no_plant(&mut app);
}

#[test]
fn a_city_that_stops_mid_planting_lets_go_of_the_half_bed() {
    let scratch = Scratch::new("gardens-portions-stopped-city");
    let mut app = mid_planting(&scratch);

    app.world_mut()
        .run_system_once(super::swap::uproot_the_unfinished)
        .expect("the system runs");

    assert_eq!(count::<GardenBed>(&mut app), 0);
    assert_eq!(count::<Uprooted>(&mut app), 1);
}

#[test]
fn two_beds_going_at_once_and_a_third_choice_leave_nothing() {
    let scratch = Scratch::new("gardens-portions-two-going");
    let folder = release_with_two_close_models(&scratch);
    let file = other_close_file();
    let files = [file.as_str()];
    let (mut app, source) = city_with_gardens(&folder, Served::Never.source(&files));
    fit(&mut app);
    open_ultra_without_waiting(&mut app);
    set_portion(&mut app, 1);
    source.let_go(&file);
    run_until(&mut app, "the next bed's first chunk", |app| {
        meshes_by_bed(app).len() == 2
    });

    choose(&mut app, GardenChoice::High);
    app.update();
    assert_eq!(count::<Uprooted>(&mut app), 2);
    assert_eq!(count::<GardenBed>(&mut app), 1, "the High one");
    choose(&mut app, GardenChoice::Off);
    app.update();
    run_until_nothing_is_uprooted(&mut app);

    assert_no_bed_and_no_plant(&mut app);
    assert_the_city_is_as_it_was(&mut app);
    choose(&mut app, GardenChoice::High);
    fit(&mut app);
    assert_eq!(count::<GardenBed>(&mut app), 1);
    assert_eq!(meshes_by_bed(&mut app).len(), 1);
}

#[test]
fn a_late_file_still_awaited_after_a_minute_is_named_once() {
    let scratch = Scratch::new("gardens-late-a-minute");
    let folder = release_with_two_close_models(&scratch);
    let file = other_close_file();
    let files = [file.as_str()];
    let (mut app, _source) = city_with_gardens(&folder, Served::Never.source(&files));
    fit(&mut app);
    wait_out_the_close_file(&mut app);
    let waited = "Home gardens: still waiting for";
    let line = format!("{waited} 1 close files after 60 s: {file}");

    let early = logged_by(&scratch, || {
        for _ in 0..500 {
            app.update();
        }
    });
    let later = logged_by(&scratch, || {
        for _ in 0..620 {
            app.update();
        }
    });

    assert!(!early.contains(waited), "{early}");
    assert_eq!(later.matches(&line).count(), 1, "{later}");
    assert_eq!(later.matches(waited).count(), 1, "{later}");
    assert_eq!(late_close_meshes(&app), [fixtures::OTHER_SPECIES]);
}

#[test]
fn the_line_about_a_long_wait_names_ten_files_at_most() {
    let awaited: Vec<(Tier, String)> = (0..12)
        .map(|number| (Tier::Close, format!("kind-{number:02}")))
        .collect();

    let line = super::swap::long_wait_line(&awaited);

    let start = "Home gardens: still waiting for 12 close files after 60 s: \
                 species/close/kind-00.glb, ";
    assert!(line.starts_with(start), "{line}");
    assert!(line.ends_with(", species/close/kind-09.glb"), "{line}");
}
