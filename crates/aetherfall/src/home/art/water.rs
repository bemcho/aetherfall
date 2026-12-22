//! The flowing water of a city release that has one (RC-09 v2 `water/flow.glb`).
//!
//! The release's two sheets hang from the city root at zero translation and wear one
//! `FlowMaterial`. Its shader moves the surface along the arrival time `1 - V` the export bakes
//! into the sheets, so the flow follows the canal and the falls without any per-frame mesh work,
//! and lights it on Bevy's PBR path. A release without water (the 51e4bd78 control) loads and
//! spawns nothing here. The sheets take no collision and no picking. A city with water is not
//! shown before its sheets wear the flow material (`FlowReadings`), a flow that cannot load fails
//! the city, and so does a flow shader whose pipeline cannot be built (`FlowShaderWatch`), before
//! the city shows or after.
//!
//! The watch of a shader's pipelines (`ShaderWatch`) also serves the weathered stone (`stone`).
//!
//! The values come from the release's `water/water.json` contract.

use std::{
    collections::BTreeMap,
    marker::PhantomData,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use bevy::{
    asset::{AssetApp, AssetPath, LoadState, RecursiveDependencyLoadState},
    diagnostic::FrameCount,
    ecs::system::SystemParam,
    pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin, PbrPlugin},
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        render_resource::{
            AsBindGroup, CachedPipelineState, PipelineCache, PipelineDescriptor, ShaderType,
        },
    },
    shader::{Shader, ShaderCacheError, ShaderRef},
    world_serialization::WorldAsset,
};
use gt_settings::{ReduceMotion, settings_closed};

use super::city::{CityRoot, NewCity};
use crate::{AetherfallPlugin, AppState, pause::pause_closed};

// Moves to `home/mod.rs` once that file is free.
#[path = "stone.rs"]
mod stone;
pub(in crate::home) use stone::StoneMaterial;
#[cfg(test)]
pub(in crate::home) use stone::test_stone_material;

pub(super) const SHADER_PATH: &str = "shaders/city_flow.wesl";
/// With `--agent-playtest`, hides and shows the flowing water so a walk can time the frames
/// with and without it from the same camera.
pub(in crate::home) const WATER_TIMING_KEY: KeyCode = KeyCode::Numpad0;

/// `phase_s = (1 - V) - elapsed_seconds * speed_factor`: the contract's speed factors.
const MAIN_SPEED: f32 = 1.0;
const SMALL_CHOP_SPEED: f32 = 0.81;
const BUBBLES_SPEED: f32 = 0.993;

/// The contract's noise layers: scale, along-stream stretch, speed factor and distortion.
const STREAM: Vec4 = Vec4::new(0.36, 2.95, MAIN_SPEED, 0.41);
const CHOP: Vec4 = Vec4::new(1.26, 10.45, SMALL_CHOP_SPEED, 0.26);
const LACE: Vec4 = Vec4::new(1.02, 1.88, MAIN_SPEED, 0.7);
const SILK: Vec4 = Vec4::new(2.3, 0.74, MAIN_SPEED, 0.19);
const CURL: Vec4 = Vec4::new(0.28, 0.53, MAIN_SPEED, 0.43);
const BUBBLES: Vec4 = Vec4::new(4.1, 14.2, BUBBLES_SPEED, 0.23);
const LAYERS: [Vec4; 6] = [STREAM, CHOP, LACE, SILK, CURL, BUBBLES];

/// Noise cells along the stream after which every layer's noise repeats (`NOISE_PERIOD` in the
/// shader), so a layer offset wrapped to it moves the pattern without a seam.
const NOISE_PERIOD_CELLS: u32 = 256;

/// The contract's surface: clear water at the low roughness, foam at the high one.
const ROUGHNESS_CLEAR: f32 = 0.112;
const ROUGHNESS_FOAM: f32 = 0.462;
const COAT: f32 = 0.22;
const COAT_ROUGHNESS: f32 = 0.09;
const METALLIC: f32 = 0.13;
const TRANSMISSION: f32 = 0.23;
const NORMAL_STRENGTH: f32 = 0.67;
const WATER_IOR: f32 = 1.333;
/// Deep canal water. The shader replaces it with its own body and foam colour.
const DEEP_WATER: Color = Color::srgb(0.05, 0.16, 0.18);

/// The city's flowing water material: Bevy's standard surface values with the flow on top.
pub(in crate::home) type FlowMaterial = ExtendedMaterial<StandardMaterial, FlowExtension>;

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub(in crate::home) struct FlowExtension {
    #[uniform(100)]
    flow: FlowUniform,
}

/// What `city_flow.wesl` reads, in its field order. The base `StandardMaterial` carries the
/// metallic, the coat and its roughness.
#[derive(Clone, Copy, Debug, PartialEq, ShaderType, Reflect)]
struct FlowUniform {
    roughness_clear: f32,
    roughness_foam: f32,
    transmission: f32,
    normal_strength: f32,
    /// Stream, chop, lace, silk, curl and bubbles.
    noise: [Vec4; 6],
    /// Each layer's downstream offset in noise cells, wrapped to `NOISE_PERIOD_CELLS`: stream,
    /// chop, lace and silk in the first, curl and bubbles in the second. Held while Reduce Motion
    /// is on.
    offsets: [Vec4; 2],
}

impl MaterialExtension for FlowExtension {
    fn fragment_shader() -> ShaderRef {
        SHADER_PATH.into()
    }

    /// Light passes through water: a sheet's shadow would darken its own canal bed.
    fn enable_shadows() -> bool {
        false
    }
}

/// The water of the checked release: its scene, its one material and its flow time.
#[derive(Resource)]
pub(super) struct CityFlow {
    scene: Handle<WorldAsset>,
    material: Handle<FlowMaterial>,
    elapsed: Duration,
}

/// The flowing water's scene root, a child of the city root.
#[derive(Component)]
pub(in crate::home) struct FlowWater;

/// How far the water of a release that declares it has come, for the city's warm-up.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum FlowProgress {
    /// The release has no water to wait for.
    NoWater,
    /// The scene is loading, or its sheets do not wear the flow material yet.
    Loading,
    /// Every sheet wears the flow material, so its pipeline goes through the shader backlog.
    Bound,
    /// The scene cannot load, for this reason.
    Failed(String),
    /// Bevy queues a pipeline of the flow shader again each frame, for this reason: an import or
    /// the shader itself has not arrived yet. The city times it out (`FLOW_SHADER_RETRY_LIMIT_S`).
    ShaderRetrying(String),
    /// A pipeline of the flow shader cannot be built, for this reason.
    ShaderFailed(String),
}

impl FlowProgress {
    /// Nothing about the water keeps the city from showing.
    pub(super) fn settled(&self) -> bool {
        matches!(self, Self::NoWater | Self::Bound)
    }
}

/// What the city's warm-up reads of the water. Every resource is optional, as headless fixtures
/// without an asset server or the flow plugin still run the city's streaming.
#[derive(SystemParam)]
pub(super) struct FlowReadings<'w, 's> {
    flow: Option<Res<'w, CityFlow>>,
    server: Option<Res<'w, AssetServer>>,
    roots: Query<'w, 's, Entity, With<FlowWater>>,
    children: Query<'w, 's, &'static Children>,
    sheets: Query<'w, 's, Has<MeshMaterial3d<FlowMaterial>>, With<Mesh3d>>,
    shader: Option<Res<'w, FlowShaderWatch>>,
}

impl FlowReadings<'_, '_> {
    /// The water of a release that declares it. Until it is requested, it is still loading. What
    /// the render world says of the flow shader comes first: it holds whatever the scene does.
    pub(super) fn progress(&self) -> FlowProgress {
        let report = self.shader.as_ref().map(|watch| watch.report());
        match report.unwrap_or_default() {
            FlowShaderReport::Failed(reason) => FlowProgress::ShaderFailed(reason),
            FlowShaderReport::Retrying(reason) => FlowProgress::ShaderRetrying(reason),
            FlowShaderReport::Clear => self.scene_progress(),
        }
    }

    fn scene_progress(&self) -> FlowProgress {
        let Some(flow) = &self.flow else {
            return FlowProgress::Loading;
        };
        if let Some(reason) = self.load_failure(&flow.scene) {
            FlowProgress::Failed(reason)
        } else if self.sheets_bound() {
            FlowProgress::Bound
        } else {
            FlowProgress::Loading
        }
    }

    fn load_failure(&self, scene: &Handle<WorldAsset>) -> Option<String> {
        let (load, _, recursive) = self.server.as_ref()?.get_load_states(scene.id())?;
        match (load, recursive) {
            (LoadState::Failed(error), _) | (_, RecursiveDependencyLoadState::Failed(error)) => {
                Some(error.to_string())
            }
            _ => None,
        }
    }

    /// The scene's instance stands, it has sheets, and each wears the flow material.
    fn sheets_bound(&self) -> bool {
        let mut bound = self
            .roots
            .iter()
            .flat_map(|root| self.children.iter_descendants(root))
            .filter_map(|entity| self.sheets.get(entity).ok())
            .peekable();
        bound.peek().is_some() && bound.all(|sheet| sheet)
    }
}

/// A material's fragment shader of Home, loaded from the default assets folder, whose pipelines
/// are watched: a pipeline that cannot be built leaves its meshes undrawn.
pub(in crate::home) trait WatchedShader: 'static {
    const PATH: &'static str;
}

/// The flow's shader.
pub(in crate::home) struct Flow;

impl WatchedShader for Flow {
    const PATH: &'static str = SHADER_PATH;
}

pub(in crate::home) type FlowShaderWatch = ShaderWatch<Flow>;
pub(in crate::home) type FlowShaderReport = ShaderReport;

/// What the render world saw of a watched shader's pipelines in its last frame.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::home) enum ShaderReport {
    #[default]
    Clear,
    /// Bevy queues a pipeline again each frame because an import or the shader is not there yet.
    Retrying(String),
    /// A pipeline of the shader cannot be built: the shader does not process or does not compile.
    Failed(String),
}

/// One report shared by the main and the render world: the render world publishes it after its
/// pipeline queue ran, the main world reads it.
#[derive(Resource)]
pub(in crate::home) struct ShaderWatch<S: WatchedShader> {
    report: Arc<Mutex<ShaderReport>>,
    shader: PhantomData<fn() -> S>,
}

// Written out, as a derive would ask the shader's marker type to be `Clone` and `Default` too.
impl<S: WatchedShader> Clone for ShaderWatch<S> {
    fn clone(&self) -> Self {
        Self {
            report: Arc::clone(&self.report),
            shader: PhantomData,
        }
    }
}

impl<S: WatchedShader> Default for ShaderWatch<S> {
    fn default() -> Self {
        Self {
            report: Arc::default(),
            shader: PhantomData,
        }
    }
}

impl<S: WatchedShader> ShaderWatch<S> {
    pub(in crate::home) fn publish(&self, report: ShaderReport) {
        *self.lock() = report;
    }

    pub(in crate::home) fn report(&self) -> ShaderReport {
        self.lock().clone()
    }

    /// A panic while the report was written leaves a whole report behind, so it stays readable.
    fn lock(&self) -> MutexGuard<'_, ShaderReport> {
        self.report.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The watched pipelines Bevy is retrying, by pipeline id, with the reason of each. Bevy turns a
/// retryable error back into `Queued` the next frame, so a pipeline stays unresolved until it is
/// built or gone.
#[derive(Default)]
struct UnresolvedPipelines {
    retrying: BTreeMap<usize, String>,
}

impl UnresolvedPipelines {
    fn report<'a>(
        &mut self,
        pipelines: impl IntoIterator<Item = (usize, &'a CachedPipelineState)>,
    ) -> ShaderReport {
        let mut failed = None;
        let mut present = Vec::new();
        for (id, state) in pipelines {
            present.push(id);
            match state {
                CachedPipelineState::Err(error) => match shader_error(error) {
                    ShaderReport::Retrying(reason) => {
                        self.retrying.insert(id, reason);
                    }
                    report => {
                        failed.get_or_insert(report);
                    }
                },
                CachedPipelineState::Ok(_) => {
                    self.retrying.remove(&id);
                }
                CachedPipelineState::Queued | CachedPipelineState::Creating(_) => {}
            }
        }
        self.retrying.retain(|id, _| present.contains(id));
        match (failed, self.retrying.values().next()) {
            (Some(failed), _) => failed,
            (None, Some(reason)) => ShaderReport::Retrying(reason.clone()),
            (None, None) => ShaderReport::Clear,
        }
    }
}

/// Bevy retries a pipeline whose shader or import has not loaded (pipeline_cache.rs); any other
/// error is final.
fn shader_error(error: &ShaderCacheError) -> ShaderReport {
    match error {
        ShaderCacheError::ShaderNotLoaded(_) | ShaderCacheError::ShaderImportNotYetAvailable => {
            ShaderReport::Retrying(error.to_string())
        }
        ShaderCacheError::ProcessShaderError(reason)
        | ShaderCacheError::CreateShaderModule(reason) => ShaderReport::Failed(reason.clone()),
    }
}

/// The shader at `wanted` in the default assets folder.
fn is_shader(path: Option<&AssetPath>, wanted: &'static str) -> bool {
    path.is_some_and(|path| *path == AssetPath::from(wanted))
}

fn fragment_shader(descriptor: &PipelineDescriptor) -> Option<&Handle<Shader>> {
    let fragment = match descriptor {
        PipelineDescriptor::RenderPipelineDescriptor(pipeline) => pipeline.fragment.as_ref(),
        PipelineDescriptor::MeshPipelineDescriptor(pipeline) => pipeline.fragment.as_ref(),
        PipelineDescriptor::ComputePipelineDescriptor(_) => None,
    };
    fragment.map(|fragment| &fragment.shader)
}

/// Runs in the render world after its pipeline queue, over every pipeline of the shader.
fn watch_shader<S: WatchedShader>(
    cache: Res<PipelineCache>,
    watch: Res<ShaderWatch<S>>,
    mut unresolved: Local<UnresolvedPipelines>,
) {
    let watched = cache
        .pipelines()
        .enumerate()
        .filter(|(_, pipeline)| {
            fragment_shader(&pipeline.descriptor)
                .is_some_and(|shader| is_shader(shader.path(), S::PATH))
        })
        .map(|(id, pipeline)| (id, &pipeline.state));
    watch.publish(unresolved.report(watched));
}

/// Shares one watch of the shader between the main and the render world.
fn add_shader_watch<S: WatchedShader>(app: &mut App) {
    let watch = ShaderWatch::<S>::default();
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render.insert_resource(watch.clone()).add_systems(
            Render,
            watch_shader::<S>
                .in_set(RenderSystems::Cleanup)
                .run_if(resource_exists::<PipelineCache>),
        );
    }
    app.insert_resource(watch);
}

/// Hides or shows the flowing water and logs the frame, for the walk's matched GPU windows.
pub(in crate::home) fn toggle_water_for_timing(
    keys: Res<ButtonInput<KeyCode>>,
    frame: Res<FrameCount>,
    mut water: Query<&mut Visibility, With<FlowWater>>,
) {
    if !keys.just_pressed(WATER_TIMING_KEY) {
        return;
    }
    for mut visibility in &mut water {
        let state = if *visibility == Visibility::Hidden {
            *visibility = Visibility::Inherited;
            "Shown"
        } else {
            *visibility = Visibility::Hidden;
            "Hidden"
        };
        info!("City water: {state} at frame {}", frame.0);
    }
}

impl AetherfallPlugin {
    pub(crate) fn add_city_flow(app: &mut App) {
        if app.is_plugin_added::<PbrPlugin>() {
            app.add_plugins(MaterialPlugin::<FlowMaterial>::default());
        } else {
            app.init_asset::<FlowMaterial>();
        }
        add_shader_watch::<Flow>(app);
        app.add_systems(
            Update,
            (
                request_flow.run_if(flow_wanted),
                (spawn_flow, bind_flow_sheets)
                    .chain()
                    .run_if(resource_exists::<CityFlow>),
            )
                .chain(),
        )
        .add_systems(
            Update,
            advance_flow_clock
                .run_if(resource_exists::<CityFlow>)
                .run_if(in_state(AppState::Home))
                .run_if(pause_closed)
                .run_if(settings_closed()),
        );
    }
}

#[cfg(test)]
pub(in crate::home) fn test_flow_material() -> FlowMaterial {
    flow_material()
}

fn flow_material() -> FlowMaterial {
    ExtendedMaterial {
        base: StandardMaterial {
            base_color: DEEP_WATER,
            perceptual_roughness: ROUGHNESS_CLEAR,
            metallic: METALLIC,
            clearcoat: COAT,
            clearcoat_perceptual_roughness: COAT_ROUGHNESS,
            // The shader lights the body from `transmission` itself. A base transmission would
            // move the sheets into Bevy's transmissive pass, whose texture the shader never reads.
            specular_transmission: 0.0,
            ior: WATER_IOR,
            ..default()
        },
        extension: FlowExtension {
            flow: FlowUniform {
                roughness_clear: ROUGHNESS_CLEAR,
                roughness_foam: ROUGHNESS_FOAM,
                transmission: TRANSMISSION,
                normal_strength: NORMAL_STRENGTH,
                noise: LAYERS,
                offsets: layer_offsets(Duration::ZERO),
            },
        },
    }
}

/// Each layer's downstream offset after `elapsed` of flow, in noise cells, wrapped to the noise
/// period: the shader's `phase_s * stretch * scale` term, which never grows.
fn layer_offsets(elapsed: Duration) -> [Vec4; 2] {
    let seconds = elapsed.as_secs_f64();
    let [stream, chop, lace, silk, curl, bubbles] =
        LAYERS.map(|layer| wrapped_offset(layer, seconds));
    [
        Vec4::new(stream, chop, lace, silk),
        Vec4::new(curl, bubbles, 0.0, 0.0),
    ]
}

/// `seconds * speed * stretch * scale` cells, wrapped to `[0, NOISE_PERIOD_CELLS)` in double
/// precision before the shader's single precision sees it.
fn wrapped_offset(layer: Vec4, seconds: f64) -> f32 {
    let period = f64::from(NOISE_PERIOD_CELLS);
    let cells_per_second = f64::from(layer.x) * f64::from(layer.y) * f64::from(layer.z);
    let wrapped = (seconds * cells_per_second).rem_euclid(period) as f32;
    // Rounding to single precision can land on the period itself, which is the start again.
    if wrapped < NOISE_PERIOD_CELLS as f32 {
        wrapped
    } else {
        0.0
    }
}

/// Only a release that declares water, once its files passed the check, asks for the flow.
fn flow_wanted(city: Option<Res<NewCity>>, flow: Option<Res<CityFlow>>) -> bool {
    flow.is_none() && city.is_some_and(|city| city.flow_scene().is_some())
}

fn request_flow(
    mut commands: Commands,
    city: Res<NewCity>,
    server: Res<AssetServer>,
    mut materials: ResMut<Assets<FlowMaterial>>,
) {
    let Some(scene) = city.flow_scene() else {
        return;
    };
    commands.insert_resource(CityFlow {
        scene: server.load(scene),
        material: materials.add(flow_material()),
        elapsed: Duration::ZERO,
    });
}

/// One instance at zero translation under the city root, shown and hidden with the city.
fn spawn_flow(
    mut commands: Commands,
    flow: Res<CityFlow>,
    roots: Query<Entity, With<CityRoot>>,
    spawned: Query<(), With<FlowWater>>,
) {
    if !spawned.is_empty() {
        return;
    }
    if let Ok(root) = roots.single() {
        commands.spawn((
            ChildOf(root),
            FlowWater,
            WorldAssetRoot(flow.scene.clone()),
            Transform::IDENTITY,
            Visibility::Inherited,
        ));
    }
}

/// The export carries no material, so each sheet arrives with the default standard one.
fn bind_flow_sheets(
    mut commands: Commands,
    flow: Res<CityFlow>,
    roots: Query<Entity, With<FlowWater>>,
    children: Query<&Children>,
    unbound: Query<(), (With<Mesh3d>, Without<MeshMaterial3d<FlowMaterial>>)>,
) {
    for root in &roots {
        for sheet in children.iter_descendants(root) {
            if unbound.contains(sheet) {
                commands
                    .entity(sheet)
                    .remove::<MeshMaterial3d<StandardMaterial>>()
                    .insert(MeshMaterial3d(flow.material.clone()));
            }
        }
    }
}

/// The flow time accumulates frame steps as a `Duration`, so a step stays exact after hours, and
/// the shader gets it only as wrapped layer offsets. It holds while Reduce Motion is on and
/// resumes from the held time.
fn advance_flow_clock(
    time: Res<Time<Virtual>>,
    reduced: Option<Res<ReduceMotion>>,
    mut flow: ResMut<CityFlow>,
    mut materials: ResMut<Assets<FlowMaterial>>,
) {
    let delta = time.delta();
    if delta.is_zero() || reduced.is_some_and(|reduced| reduced.on()) {
        return;
    }
    flow.elapsed += delta;
    if let Some(mut material) = materials.get_mut(&flow.material) {
        material.extension.flow.offsets = layer_offsets(flow.elapsed);
    }
}

#[cfg(test)]
impl CityFlow {
    /// The water of a release whose flow scene is `scene`, as `request_flow` would ask for it, for
    /// the city's warm-up tests.
    pub(super) fn of_scene(
        scene: Handle<WorldAsset>,
        materials: &mut Assets<FlowMaterial>,
    ) -> Self {
        Self {
            scene,
            material: materials.add(flow_material()),
            elapsed: Duration::ZERO,
        }
    }
}

/// Home's shaders compiled offline the way Bevy's shader cache compiles a `.wesl` asset: WESL
/// imports and conditional translation, the pipeline's shader defs as feature flags and a virtual
/// `constants` module, then validated by naga. After gt_terrain's `tests/ground_shader.rs` (the
/// template has no shared harness).
#[cfg(test)]
mod shader_build {
    use std::{borrow::Cow, env, fs, path::PathBuf};

    use wesl::{
        CompileOptions, Resolver,
        error::ResolveError,
        syntax::{ModulePath, PathOrigin},
    };

    /// The Bevy whose shaders are imported: the workspace's, as
    /// `the_imported_bevy_is_the_locked_one` holds it to be.
    const BEVY: &str = "0.20.1";

    /// The flags Bevy's pipeline cache derives from a desktop device's storage-buffer limit
    /// (`AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_3` and `__GE_6`, with the limit itself in
    /// [`VALUES`]). A device with storage buffers has no `PER_OBJECT_BUFFER_BATCH_SIZE`.
    ///
    /// The WebGL path (no `__GE_3`) is not validated: Bevy 0.20.1's fallback
    /// `light_probe_iterator_next` in `bevy_pbr/src/light_probe.wesl` reads a bare
    /// `is_irradiance_volume` (line 213) where its sibling reads
    /// `(*iterator).is_irradiance_volume`, so any build with an environment map fails there.
    /// That is Bevy's bug, not the shaders'.
    const DESKTOP_DEVICE: &[&str] = &[
        "AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_3",
        "AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_6",
    ];

    /// Live Home's camera without the look: it tonemaps in the shader with TonyMcMapface
    /// (`look.rs`), dithers and draws with 4x MSAA, as Bevy's mesh pipeline names these.
    pub(super) const PLAIN_VIEW: &[&str] = &[
        "TONEMAP_IN_SHADER",
        "TONEMAP_METHOD_TONY_MC_MAPFACE",
        "DEBAND_DITHER",
        "MULTISAMPLED",
    ];

    /// The Rock City look (`home/art/look.rs`): HDR for the bloom, depth and normal
    /// prepasses for the SSAO without MSAA, the generated environment light and the fog.
    pub(super) const CITY_LOOK: &[&str] = &[
        "DEPTH_PREPASS",
        "NORMAL_PREPASS",
        "LOAD_PREPASS_NORMALS",
        "SCREEN_SPACE_AMBIENT_OCCLUSION",
        "ENVIRONMENT_MAP",
        "MULTIPLE_LIGHT_PROBES_IN_ARRAY",
        "DISTANCE_FOG",
    ];

    /// The shader defs that have a value. `AVAILABLE_STORAGE_BUFFER_BINDINGS` is what the
    /// pipeline cache passes from `max_storage_buffers_per_shader_stage`: 8, wgpu's default
    /// limit and typical for a desktop device (only `>= 6` matters to the shaders).
    const VALUES: &[(&str, u32)] = &[
        ("AVAILABLE_STORAGE_BUFFER_BINDINGS", 8),
        ("MATERIAL_BIND_GROUP", 3),
        ("VIEW_BIND_GROUP", 0),
        ("MAX_DIRECTIONAL_LIGHTS", 10),
        ("MAX_CASCADES_PER_LIGHT", 4),
        ("MAX_RECT_LIGHTS", 4),
        ("TONEMAPPING_LUT_TEXTURE_BINDING_INDEX", 18),
        ("TONEMAPPING_LUT_SAMPLER_BINDING_INDEX", 19),
    ];

    /// The source of the shader asset at `asset_path`.
    pub(super) fn source(asset_path: &str) -> String {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets")
            .join(asset_path);
        fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
    }

    /// The field names of `struct NAME { .. }` in the shader source, in order.
    pub(super) fn wgsl_fields<'a>(source: &'a str, name: &str) -> Vec<&'a str> {
        let (_, rest) = source
            .split_once(&format!("struct {name} {{"))
            .unwrap_or_else(|| panic!("no struct {name}"));
        let (body, _) = rest.split_once('}').expect("the struct closes");
        body.lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with("//"))
            .map(|line| line.split_once(':').expect("a typed field").0.trim())
            .collect()
    }

    /// Finds the shader, Bevy's modules, a library's modules and the `constants` module.
    struct Modules<'a> {
        root: ModulePath,
        shader: &'a str,
        constants: String,
        /// Each library module's import path and source.
        libraries: &'a [(&'a str, &'a str)],
    }

    impl Resolver for Modules<'_> {
        /// Bevy's rule: the package `bevy_pbr/bevy_render` is `bevy_render`.
        fn canonical_path(&self, path: &ModulePath) -> ModulePath {
            match &path.origin {
                PathOrigin::Package(name) if name.contains('/') => ModulePath {
                    origin: PathOrigin::Package(name.rsplit('/').next().unwrap_or(name).into()),
                    components: path.components.clone(),
                },
                _ => path.clone(),
            }
        }

        fn resolve_source(&self, path: &ModulePath) -> Result<Cow<'_, str>, ResolveError> {
            let path = &self.canonical_path(path);
            let missing = |why: String| ResolveError::ModuleNotFound(path.clone(), why);
            if *path == self.root {
                return Ok(Cow::Borrowed(self.shader));
            }
            let PathOrigin::Package(package) = &path.origin else {
                return Err(missing("not the shader nor a package".into()));
            };
            if package == "constants" {
                return Ok(Cow::Borrowed(&self.constants));
            }
            let import = format!("{package}::{}", path.components.join("::"));
            if let Some((_, source)) = self.libraries.iter().find(|(name, _)| *name == import) {
                return Ok(Cow::Borrowed(source));
            }
            // `bevy_pbr::render::forward_io` is `src/render/forward_io.wesl`.
            let mut file = registry_source(package).map_err(missing)?;
            file.extend(&path.components);
            file.set_extension("wesl");
            fs::read_to_string(&file)
                .map(Cow::Owned)
                .map_err(|error| missing(format!("{}: {error}", file.display())))
        }
    }

    /// The `src` folder of a Bevy crate in the cargo registry.
    fn registry_source(package: &str) -> Result<PathBuf, String> {
        let cargo_home = env::var_os("CARGO_HOME")
            .map(PathBuf::from)
            .or_else(|| env::home_dir().map(|home| home.join(".cargo")))
            .ok_or("no cargo home")?;
        let registries = cargo_home.join("registry/src");
        fs::read_dir(&registries)
            .map_err(|error| format!("{}: {error}", registries.display()))?
            .flatten()
            .map(|registry| registry.path().join(format!("{package}-{BEVY}/src")))
            .find(|source| source.is_dir())
            .ok_or_else(|| format!("{package} {BEVY} is not in {}", registries.display()))
    }

    /// The module path Bevy gives a `.wesl` asset: its asset path without the extension.
    fn asset_module(asset_path: &str) -> ModulePath {
        let (stem, _) = asset_path.rsplit_once('.').expect("an extension");
        ModulePath {
            origin: PathOrigin::Absolute,
            components: stem.split('/').map(str::to_owned).collect(),
        }
    }

    /// Compiles the shader at `asset_path` with the source `shader` under the shader defs `flags`,
    /// validates it and returns the WGSL.
    pub(super) fn compile(
        asset_path: &str,
        shader: &str,
        flags: &[&[&str]],
        libraries: &[(&str, &str)],
    ) -> Result<String, String> {
        let mut options = CompileOptions {
            imports: true,
            condcomp: true,
            visibility: false,
            ..Default::default()
        };
        let names = VALUES.iter().map(|(name, _)| name);
        for flag in flags
            .iter()
            .copied()
            .flatten()
            .chain(DESKTOP_DEVICE)
            .chain(names)
        {
            options.features.flags.insert((*flag).into(), true.into());
        }
        let modules = Modules {
            root: asset_module(asset_path),
            shader,
            constants: VALUES
                .iter()
                .map(|(name, value)| format!("const {name} = {value};\n"))
                .collect(),
            libraries,
        };

        let wgsl = wesl::compile(&modules.root, &options, &modules)
            .map_err(|error| format!("WESL: {}", error.diagnostic().render_plain()))?
            .to_string();
        let module = naga::front::wgsl::parse_str(&wgsl)
            .map_err(|error| format!("WGSL: {}", error.emit_to_string(&wgsl)))?;
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .map_err(|error| format!("naga: {}", error.emit_to_string(&wgsl)))?;
        Ok(wgsl)
    }

    /// The registry keeps old versions, so after an upgrade a stale [`BEVY`] would go on
    /// checking the shaders against the old modules.
    #[test]
    fn the_imported_bevy_is_the_locked_one() {
        let lock = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock");
        let lock = fs::read_to_string(lock).expect("the workspace's Cargo.lock");
        let mut lines = lock.lines();
        let mut locked = Vec::new();
        while let Some(line) = lines.next() {
            if line == r#"name = "bevy_pbr""# {
                locked.extend(lines.next());
            }
        }
        assert_eq!(locked, [format!(r#"version = "{BEVY}""#)]);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use bevy::{
        app::SubApp,
        ecs::system::RunSystemOnce,
        picking::Pickable,
        reflect::{TypeInfo, Typed},
    };
    use serde_json::Value;

    use super::*;

    /// Headless Home pieces the flow needs, wired by the plugin's own `add_city_flow`, with the
    /// checked release's flow already requested.
    fn flow_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()));
        AetherfallPlugin::add_city_flow(&mut app);
        let material = app
            .world_mut()
            .resource_mut::<Assets<FlowMaterial>>()
            .add(flow_material());
        app.insert_resource(CityFlow {
            scene: Handle::default(),
            material,
            elapsed: Duration::ZERO,
        });
        app
    }

    fn flow_uniform(world: &World) -> FlowUniform {
        let flow = world.resource::<CityFlow>();
        world
            .resource::<Assets<FlowMaterial>>()
            .get(&flow.material)
            .expect("the flow material stays")
            .extension
            .flow
    }

    /// One frame of `delta` for the flow clock, as the Home schedule would run it: the layer
    /// offsets the shader then gets.
    fn offsets_after(app: &mut App, delta: Duration) -> [Vec4; 2] {
        let world = app.world_mut();
        world.resource_mut::<Time<Virtual>>().advance_by(delta);
        world.run_system_once(advance_flow_clock).unwrap();
        flow_uniform(world).offsets
    }

    /// The six layer offsets in the contract's order: stream, chop, lace, silk, curl, bubbles.
    fn per_layer([first, second]: [Vec4; 2]) -> [f32; 6] {
        [first.x, first.y, first.z, first.w, second.x, second.y]
    }

    #[test]
    fn both_flow_sheets_get_the_flow_material_and_nothing_to_pick_or_collide() {
        let mut app = flow_app();
        let world = app.world_mut();
        let material = world.resource::<CityFlow>().material.id();
        let standard = Handle::<StandardMaterial>::default();
        let root = world.spawn(FlowWater).id();
        // glTF wraps each mesh in its node.
        let node = world.spawn(ChildOf(root)).id();
        let sheets = ["RC22 | West", "RC22 | East"].map(|name| {
            world
                .spawn((
                    ChildOf(node),
                    Name::new(name),
                    Mesh3d::default(),
                    MeshMaterial3d(standard.clone()),
                ))
                .id()
        });
        let elsewhere = world
            .spawn((Mesh3d::default(), MeshMaterial3d(standard.clone())))
            .id();
        app.update();

        for sheet in sheets {
            let sheet = app.world().entity(sheet);
            assert_eq!(
                sheet
                    .get::<MeshMaterial3d<FlowMaterial>>()
                    .map(|m| m.0.id()),
                Some(material),
                "{:?}",
                sheet.get::<Name>()
            );
            assert!(!sheet.contains::<MeshMaterial3d<StandardMaterial>>());
            assert!(!sheet.contains::<Pickable>(), "the water takes no clicks");
        }
        let elsewhere = app.world().entity(elsewhere);
        assert!(elsewhere.contains::<MeshMaterial3d<StandardMaterial>>());
        assert!(!elsewhere.contains::<MeshMaterial3d<FlowMaterial>>());
    }

    #[test]
    fn only_the_flow_shader_asset_is_watched() {
        assert!(is_shader(Some(&AssetPath::from(SHADER_PATH)), SHADER_PATH));
        for other in [
            AssetPath::from("shaders/city_flowing.wesl"),
            AssetPath::from("shaders/sky.wesl"),
            AssetPath::from(SHADER_PATH).with_source("city"),
        ] {
            assert!(!is_shader(Some(&other), SHADER_PATH), "{other}");
        }
        assert!(
            !is_shader(None, SHADER_PATH),
            "an embedded shader has no asset path"
        );
    }

    #[test]
    fn a_flow_pipeline_that_cannot_be_built_is_a_failure_with_the_shader_error() {
        let process = CachedPipelineState::Err(ShaderCacheError::ProcessShaderError(
            "expected `;`, found `}`".into(),
        ));
        let module = CachedPipelineState::Err(ShaderCacheError::CreateShaderModule(
            "invalid binding".into(),
        ));
        let queued = CachedPipelineState::Queued;
        let mut unresolved = UnresolvedPipelines::default();
        assert_eq!(
            unresolved.report([(4, &queued), (7, &process)]),
            FlowShaderReport::Failed("expected `;`, found `}`".into())
        );
        let mut unresolved = UnresolvedPipelines::default();
        assert_eq!(
            unresolved.report([(2, &module)]),
            FlowShaderReport::Failed("invalid binding".into())
        );
    }

    #[test]
    fn a_flow_pipeline_waiting_for_its_import_stays_unresolved_while_bevy_queues_it_again() {
        let waiting = CachedPipelineState::Err(ShaderCacheError::ShaderImportNotYetAvailable);
        let queued = CachedPipelineState::Queued;
        let mut unresolved = UnresolvedPipelines::default();
        let retrying = FlowShaderReport::Retrying("Shader import not yet available.".into());
        assert_eq!(unresolved.report([(3, &waiting)]), retrying);
        // pipeline_cache.rs turns the error back into Queued and tries again next frame.
        assert_eq!(unresolved.report([(3, &queued)]), retrying);
        assert_eq!(unresolved.report([(3, &waiting)]), retrying);
        assert_eq!(
            UnresolvedPipelines::default().report([(3, &queued)]),
            FlowShaderReport::Clear
        );
        assert_eq!(
            UnresolvedPipelines::default().report(std::iter::empty()),
            FlowShaderReport::Clear,
            "no flow pipeline yet is nothing to report"
        );
    }

    #[test]
    fn the_render_world_shares_the_flow_shader_watch() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()));
        app.insert_sub_app(RenderApp, SubApp::new());
        AetherfallPlugin::add_city_flow(&mut app);
        assert_eq!(
            app.world().resource::<FlowShaderWatch>().report(),
            FlowShaderReport::Clear
        );
        app.sub_app(RenderApp)
            .world()
            .resource::<FlowShaderWatch>()
            .publish(FlowShaderReport::Failed("boom".into()));
        assert_eq!(
            app.world().resource::<FlowShaderWatch>().report(),
            FlowShaderReport::Failed("boom".into())
        );
    }

    #[test]
    fn the_timing_key_hides_and_shows_the_water_and_logs_the_frame() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, toggle_water_for_timing);
        let water = app
            .world_mut()
            .spawn((FlowWater, Visibility::Inherited))
            .id();
        let press = |app: &mut App| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.release(WATER_TIMING_KEY);
            keys.clear();
            keys.press(WATER_TIMING_KEY);
            app.update();
            *app.world().get::<Visibility>(water).unwrap()
        };
        assert_eq!(press(&mut app), Visibility::Hidden);
        assert_eq!(press(&mut app), Visibility::Inherited);
        assert_eq!(press(&mut app), Visibility::Hidden);
        assert_eq!(WATER_TIMING_KEY, KeyCode::Numpad0);
    }

    #[test]
    fn flow_time_runs_with_frames_holds_under_reduce_motion_and_resumes_without_a_jump() {
        let mut app = flow_app();
        let frame = Duration::from_millis(50);
        for frames in 1..=3 {
            assert_eq!(
                offsets_after(&mut app, frame),
                layer_offsets(frame * frames)
            );
        }
        for preference in [
            ReduceMotion {
                setting: true,
                ..default()
            },
            ReduceMotion {
                forced: true,
                ..default()
            },
        ] {
            app.insert_resource(preference);
            for _ in 0..4 {
                assert_eq!(offsets_after(&mut app, frame), layer_offsets(frame * 3));
            }
        }
        app.insert_resource(ReduceMotion::default());
        assert_eq!(
            offsets_after(&mut app, frame),
            layer_offsets(frame * 4),
            "the flow resumes from the held time, one frame on"
        );
    }

    #[test]
    fn each_layer_offset_stays_within_one_period_and_moves_one_frame_on_after_a_million_seconds() {
        let mut app = flow_app();
        let period = NOISE_PERIOD_CELLS as f32;
        let frame = Duration::from_millis(16);
        let mut before = per_layer(offsets_after(&mut app, Duration::from_secs(1_000_000)));
        for _ in 0..10 {
            let after = per_layer(offsets_after(&mut app, frame));
            for (layer, row) in LAYERS.iter().enumerate() {
                assert!(
                    (0.0..period).contains(&after[layer]),
                    "layer {layer}: {} is outside one period",
                    after[layer]
                );
                let moved = (after[layer] - before[layer]).rem_euclid(period);
                let expected = frame.as_secs_f32() * row.x * row.y * row.z;
                assert!(
                    (moved - expected).abs() < 1e-3,
                    "layer {layer} moved {moved} cells in a frame, not {expected}"
                );
            }
            before = after;
        }
    }

    #[test]
    fn the_flow_material_carries_the_water_contract() {
        let material = flow_material();
        let base = &material.base;
        assert_eq!(
            (
                base.perceptual_roughness,
                base.metallic,
                base.clearcoat,
                base.clearcoat_perceptual_roughness,
                base.ior,
            ),
            (0.112, 0.13, 0.22, 0.09, 1.333)
        );
        assert_eq!(
            base.specular_transmission, 0.0,
            "no transmissive pass for a shader that does not read it"
        );
        let flow = material.extension.flow;
        assert_eq!(
            (
                flow.roughness_clear,
                flow.roughness_foam,
                flow.transmission,
                flow.normal_strength,
            ),
            (0.112, 0.462, 0.23, 0.67)
        );
        assert_eq!(flow.offsets, [Vec4::ZERO; 2], "the flow starts at rest");
        assert_eq!(
            flow.noise,
            [
                Vec4::new(0.36, 2.95, 1.0, 0.41),
                Vec4::new(1.26, 10.45, 0.81, 0.26),
                Vec4::new(1.02, 1.88, 1.0, 0.7),
                Vec4::new(2.3, 0.74, 1.0, 0.19),
                Vec4::new(0.28, 0.53, 1.0, 0.43),
                Vec4::new(4.1, 14.2, 0.993, 0.23),
            ],
            "stream, chop, lace, silk, curl and bubbles move at the main, small chop and bubbles \
             speed factors"
        );
        assert!(!FlowExtension::enable_shadows());
    }

    fn shader_source() -> String {
        shader_build::source(SHADER_PATH)
    }

    #[test]
    fn the_flow_shader_reads_the_uniform_the_material_sends() {
        let source = shader_source();
        let TypeInfo::Struct(uniform) = FlowUniform::type_info() else {
            panic!("FlowUniform is a struct");
        };
        assert_eq!(
            shader_build::wgsl_fields(&source, "FlowUniform"),
            uniform.field_names()
        );
        assert!(source.contains(
            "@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> flow: FlowUniform;"
        ));
        assert!(
            source.contains(&format!("const NOISE_PERIOD: i32 = {NOISE_PERIOD_CELLS};")),
            "the shader's noise repeats where the game wraps the layer offsets"
        );
    }

    /// The flow shader as Bevy would build it. It proves that the shader builds against Bevy's own
    /// modules, not that it looks right or that the GPU accepts it.
    mod shader_check {
        use super::{super::SHADER_PATH, shader_build, shader_source};

        /// The shader defs of Bevy's forward main pass for a flow sheet: positions, normals, UVs
        /// and COLOR_0 without tangents, a perspective camera and the material's clear coat.
        const SHEET_PASS: &[&str] = &[
            "VERTEX_POSITIONS",
            "VERTEX_NORMALS",
            "VERTEX_UVS",
            "VERTEX_UVS_A",
            "VERTEX_COLORS",
            "VERTEX_OUTPUT_INSTANCE_INDEX",
            "VIEW_PROJECTION_PERSPECTIVE",
            "SHADOW_FILTER_METHOD_GAUSSIAN",
            "STANDARD_MATERIAL_CLEARCOAT",
        ];

        fn check(shader: &str, view: &[&str]) -> Result<String, String> {
            shader_build::compile(SHADER_PATH, shader, &[SHEET_PASS, view], &[])
        }

        /// The compiled shader lights the water with Bevy's PBR functions. Unused declarations
        /// are stripped, so a function that is in the output is called.
        fn assert_on_the_lighting_path(view: &[&str]) {
            let wgsl = check(&shader_source(), view).unwrap_or_else(|error| panic!("{error}"));
            for function in ["apply_pbr_lighting", "main_pass_post_lighting_processing"] {
                assert!(wgsl.contains(function), "the water skips {function}");
            }
        }

        #[test]
        fn the_flow_shader_is_a_wesl_asset() {
            assert!(
                SHADER_PATH.ends_with(".wesl"),
                "Bevy resolves imports only in a .wesl shader"
            );
        }

        #[test]
        fn the_flow_shader_compiles_on_the_lighting_path_for_a_plain_camera() {
            assert_on_the_lighting_path(shader_build::PLAIN_VIEW);
        }

        #[test]
        fn the_flow_shader_compiles_on_the_lighting_path_under_the_city_look() {
            assert_on_the_lighting_path(shader_build::CITY_LOOK);
        }

        #[test]
        fn the_flow_shader_lights_the_sheet_through_sheet_normal() {
            let shader = shader_source();
            assert!(shader.contains(
                "let surface_normal = sheet_normal(normalize(pbr_input.world_normal), at.y);"
            ));
            // Unused declarations are stripped, so a function that is in the output is called.
            let wgsl =
                check(&shader, shader_build::CITY_LOOK).unwrap_or_else(|error| panic!("{error}"));
            assert!(
                wgsl.contains("sheet_normal"),
                "the sheet normal is not used"
            );
        }

        #[test]
        fn a_broken_flow_shader_fails_the_check() {
            let shader = shader_source();
            // The import and its use, so that the module asks for something Bevy lacks.
            let broken = shader.replace("apply_pbr_lighting", "apply_no_lighting");
            assert_ne!(broken, shader, "the import to rename is gone");

            let error = check(&broken, shader_build::CITY_LOOK).expect_err("a renamed import");

            assert!(error.contains("apply_no_lighting"), "{error}");
        }
    }

    /// The `const NAME: f32 = value;` of the flow shader.
    fn shader_constant(source: &str, name: &str) -> f32 {
        let (_, rest) = source
            .split_once(&format!("const {name}: f32 = "))
            .unwrap_or_else(|| panic!("no constant {name}"));
        let (value, _) = rest.split_once(';').expect("the constant ends");
        value.parse().expect("a number")
    }

    /// The body of the shader's `sheet_normal`, on one line.
    fn sheet_normal_body(source: &str) -> String {
        let (_, rest) = source
            .split_once("fn sheet_normal(")
            .expect("the shader has sheet_normal");
        let (_, body) = rest.split_once('{').expect("the function opens");
        let (body, _) = body.split_once("\n}").expect("the function closes");
        body.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn the_level_canal_is_shaded_as_flat_water() {
        let source = shader_source();
        assert_eq!(
            shader_constant(&source, "LEVEL_WAVE_KEPT"),
            0.0,
            "no share of the baked wave is kept"
        );
        let blend = shader_constant(&source, "LIP_BLEND_S");
        assert!(
            blend > 0.0 && blend <= 0.25,
            "only the last {blend} s before the lip"
        );
        let body = sheet_normal_body(&source);
        assert!(body.ends_with(
            "let share = mix(LEVEL_WAVE_KEPT, 1.0, smoothstep(-LIP_BLEND_S, 0.0, arrival_s)); \
             return normalize(mix(vec3<f32>(0.0, 1.0, 0.0), mesh_normal, share));"
        ));
    }

    #[test]
    fn the_falls_keep_the_sheets_own_normal_from_the_lip_on() {
        let body = sheet_normal_body(&shader_source());
        // Returned as it came in: a blend or a second normalize would change its last bits.
        assert!(
            body.starts_with("if (arrival_s >= 0.0) { return mesh_normal; }"),
            "{body}"
        );
    }

    /// The along-flow ripple of `city_flow.wesl` up close, where every octave shows: its lattice
    /// hash, value noise, domain warp and fbm, at flow time zero.
    mod ripple {
        use super::super::{LAYERS, NOISE_PERIOD_CELLS};

        const PERIOD: i32 = NOISE_PERIOD_CELLS as i32;
        /// The shader's slope weights, by row of `LAYERS`: stream, chop, silk and curl.
        const WEIGHTS: [(usize, f32); 4] = [(0, 0.45), (1, 0.15), (3, 0.10), (4, 0.30)];

        fn corner(x: f32, y: f32, period: i32) -> f32 {
            let across = (x as i32) as u32;
            let along = (y as i32).rem_euclid(period) as u32;
            let state = across
                .wrapping_mul(1_597_334_677)
                .wrapping_add(along.wrapping_mul(3_812_015_801))
                .wrapping_add(2_891_336_453);
            let word = ((state >> ((state >> 28) + 4)) ^ state).wrapping_mul(277_803_737);
            ((word >> 22) ^ word) as f32 * (1.0 / 4_294_967_296.0)
        }

        /// The noise at `(x, y)` and its change along the flow.
        fn value_noise(x: f32, y: f32, period: i32) -> (f32, f32) {
            let (cell_x, cell_y) = (x.floor(), y.floor());
            let (fx, fy) = (x - cell_x, y - cell_y);
            let (ux, uy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
            let a = corner(cell_x, cell_y, period);
            let b = corner(cell_x + 1.0, cell_y, period);
            let c = corner(cell_x, cell_y + 1.0, period);
            let d = corner(cell_x + 1.0, cell_y + 1.0, period);
            let twist = a - b - c + d;
            let value = a + (b - a) * ux + (c - a) * uy + twist * ux * uy;
            (value, 6.0 * fy * (1.0 - fy) * (c - a + twist * ux))
        }

        /// One layer's slope per arrival second at (across metres, arrival seconds).
        fn layer_slope(layer: usize, across_m: f32, arrival_s: f32) -> f32 {
            let row = LAYERS[layer];
            let (cells_x, cells_y) = (row.x, row.x * row.y);
            let (x, y) = (across_m * cells_x, arrival_s * cells_y);
            let warp_x = value_noise(x + 5.2, y + 1.3, PERIOD).0 - 0.5;
            let warp_y = value_noise(x + 1.7, y + 9.2, PERIOD).0 - 0.5;
            let (x, y) = (x + warp_x * row.w * 4.0, y + warp_y * row.w * 4.0);
            let low = value_noise(x, y, PERIOD).1;
            let high = value_noise(2.0 * x + 17.1, 2.0 * y + 9.2, 2 * PERIOD).1;
            (2.0 * low + 2.0 * high) / 3.0 * cells_y
        }

        /// The weighted slope of the ripple layers per arrival second.
        pub(super) fn slope(across_m: f32, arrival_s: f32) -> f32 {
            WEIGHTS
                .iter()
                .map(|&(layer, weight)| weight * layer_slope(layer, across_m, arrival_s))
                .sum()
        }
    }

    /// Samples of arrival in the crest test, this far apart.
    const ARRIVAL_STEP_S: f32 = 0.01;

    /// How like itself a series along the flow is about one baked wave further on: the largest
    /// correlation at shifts of 0.8 to 1.4 s, over all columns. 1 is a perfect grating.
    fn evenness(columns: &[Vec<f32>]) -> f32 {
        let centred: Vec<Vec<f32>> = columns
            .iter()
            .map(|column| {
                let mean = column.iter().sum::<f32>() / column.len() as f32;
                column.iter().map(|value| value - mean).collect()
            })
            .collect();
        let correlation = |lag: usize| {
            let products: Vec<f32> = centred
                .iter()
                .flat_map(|column| column[lag..].iter().zip(column).map(|(a, b)| a * b))
                .collect();
            products.iter().sum::<f32>() / products.len() as f32
        };
        (80..=140).map(correlation).fold(f32::MIN, f32::max) / correlation(0)
    }

    #[test]
    fn the_level_canals_crests_along_the_flow_are_not_even() {
        let source = shader_source();
        let kept = shader_constant(&source, "LEVEL_WAVE_KEPT");
        let blend = shader_constant(&source, "LIP_BLEND_S");
        assert!(source.contains(
            "let slope = 0.45 * stream.slope + 0.30 * curl.slope + 0.15 * chop.slope \
             + 0.10 * silk.slope;"
        ));
        // A second of arrival is this many metres of canal (the contract's upstream speed).
        let surface_m_s = 3.4;
        let ripple_tilt = NORMAL_STRENGTH * shader_constant(&source, "RIPPLE_TILT") / surface_m_s;
        // The sheets' baked wave: crests 1.05 s apart, about 2 degrees rms.
        let wave_tilt = |arrival_s: f32| {
            2.9_f32.to_radians() * (std::f32::consts::TAU * arrival_s / 1.05).sin()
        };
        // `sheet_normal` along the flow, for the level canal.
        let shaded_wave = |arrival_s: f32| {
            let lip = ((arrival_s + blend) / blend).clamp(0.0, 1.0);
            let share = kept + (1.0 - kept) * lip * lip * (3.0 - 2.0 * lip);
            let (along, up) = wave_tilt(arrival_s).sin_cos();
            let (along, up) = (share * along, 1.0 - share + share * up);
            along / along.hypot(up)
        };
        // Twenty seconds of level canal in columns across both sheets' 46 m.
        let shaded_columns = |wave: &dyn Fn(f32) -> f32| -> Vec<Vec<f32>> {
            (0..23)
                .map(|column| {
                    let across_m = 1.0 + 2.0 * column as f32;
                    (0..2000)
                        .map(|sample| {
                            let arrival_s = -52.0 + sample as f32 * ARRIVAL_STEP_S;
                            // A normal leans against the slope.
                            wave(arrival_s) - ripple_tilt * ripple::slope(across_m, arrival_s)
                        })
                        .collect()
                })
                .collect()
        };

        let as_baked = evenness(&shaded_columns(&|arrival_s: f32| {
            wave_tilt(arrival_s).sin()
        }));
        let as_shaded = evenness(&shaded_columns(&shaded_wave));

        assert!(as_baked > 0.5, "the baked wave is a grating: {as_baked}");
        assert!(as_shaded < 0.2, "the rows are still even: {as_shaded}");
    }

    /// The private RC-09 v2 water, as the staged release holds it.
    const RC09_V2_FLOW_BYTES: u64 = 3_572_996;

    fn glb_json(glb: &[u8]) -> Value {
        assert_eq!(&glb[..4], b"glTF");
        let length = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        assert_eq!(&glb[16..20], b"JSON");
        serde_json::from_slice(&glb[20..20 + length]).unwrap()
    }

    fn private_flow_glb() -> Vec<u8> {
        let path = std::env::args()
            .find_map(|arg| arg.strip_prefix("flow-glb=").map(PathBuf::from))
            .expect("pass --skip flow-glb=<private RC-09 v2 water/flow.glb>");
        let glb = std::fs::read(path).unwrap();
        assert_eq!(glb.len() as u64, RC09_V2_FLOW_BYTES);
        glb
    }

    /// The float vectors of the accessor numbered `accessor`, read from the GLB's binary chunk.
    fn glb_vectors<const N: usize>(glb: &[u8], json: &Value, accessor: &Value) -> Vec<[f32; N]> {
        let number = |value: &Value| value.as_u64().unwrap_or(0) as usize;
        let accessor = &json["accessors"][number(accessor)];
        assert_eq!(accessor["componentType"], 5126, "32-bit floats");
        let view = &json["bufferViews"][number(&accessor["bufferView"])];
        let json_length = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        // The binary chunk's data follows the JSON and the chunk's own 8-byte header.
        let start =
            28 + json_length + number(&view["byteOffset"]) + number(&accessor["byteOffset"]);
        let stride = match number(&view["byteStride"]) {
            0 => 4 * N,
            stride => stride,
        };
        (0..number(&accessor["count"]))
            .map(|row| {
                std::array::from_fn(|component| {
                    let from = start + row * stride + 4 * component;
                    f32::from_le_bytes(glb[from..from + 4].try_into().unwrap())
                })
            })
            .collect()
    }

    /// The shader flattens what arrives before the lip (arrival below 0) and nothing after it, so
    /// all of that has to be level water.
    #[test]
    #[ignore = "requires --skip flow-glb=<private RC-09 v2 water/flow.glb>"]
    fn private_rc09_flow_sheets_run_level_until_the_lip() {
        let glb = private_flow_glb();
        let json = glb_json(&glb);
        let level_up = 5.0_f32.to_radians().cos();
        for mesh in json["meshes"].as_array().expect("meshes") {
            let attributes = &mesh["primitives"][0]["attributes"];
            let positions = glb_vectors::<3>(&glb, &json, &attributes["POSITION"]);
            let normals = glb_vectors::<3>(&glb, &json, &attributes["NORMAL"]);
            let uvs = glb_vectors::<2>(&glb, &json, &attributes["TEXCOORD_0"]);
            let (mut level, mut falling) = (0, 0);
            for ((position, normal), uv) in positions.iter().zip(&normals).zip(&uvs) {
                let arrival_s = 1.0 - uv[1];
                if arrival_s < 0.0 {
                    level += 1;
                    assert!((-2.0..0.0).contains(&position[1]), "a drop at {position:?}");
                    assert!(normal[1] >= level_up, "steep water at {position:?}");
                } else if normal[1] < 0.5 {
                    falling += 1;
                }
            }
            assert!(level > 0 && falling > 0, "{}", mesh["name"]);
        }
    }

    #[test]
    #[ignore = "requires --skip flow-glb=<private RC-09 v2 water/flow.glb>"]
    fn private_rc09_flow_sheets_carry_the_shader_inputs() {
        let glb = private_flow_glb();
        let json = glb_json(&glb);
        let meshes = json["meshes"].as_array().expect("meshes");
        let names: Vec<_> = meshes.iter().map(|mesh| mesh["name"].as_str()).collect();
        assert_eq!(names, [Some("RC22 | West"), Some("RC22 | East")]);
        for mesh in meshes {
            for primitive in mesh["primitives"].as_array().unwrap() {
                let attributes = primitive["attributes"].as_object().unwrap();
                for needed in ["POSITION", "NORMAL", "TEXCOORD_0", "COLOR_0"] {
                    assert!(
                        attributes.contains_key(needed),
                        "{needed} in {}",
                        mesh["name"]
                    );
                }
                assert!(
                    primitive.get("material").is_none(),
                    "the flow material is the game's"
                );
            }
        }
        assert_eq!(json["nodes"].as_array().unwrap().len(), 2);
    }
}
