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
//! A prepass runs a second shader of the flow (`city_flow_prepass.wesl`), so that the screen-space
//! occlusion reads the normals the water is lit with.
//!
//! Where the real waterfall can stand (`waterfall.rs`), the sheets wear a build that can tear
//! ([`SheetBuild::Tearable`]), and `FlowExtension::tear` tells the shaders where. That build is
//! watched by itself ([`TornFlow`]): when it fails, the sheets go back to the whole one and the
//! city stays.
//!
//! The watch of a shader's pipelines (`ShaderWatch`) also serves the weathered stone, the metal and the plants.
//!
//! The values come from the release's `water/water.json` contract.

use std::{
    collections::BTreeMap,
    marker::PhantomData,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use bevy::{
    asset::{AssetApp, AssetPath, LoadState, RecursiveDependencyLoadState, uuid_handle},
    diagnostic::FrameCount,
    ecs::system::SystemParam,
    pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin, PbrPlugin},
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        render_resource::{
            AsBindGroup, CachedPipelineState, Face, PipelineCache, PipelineDescriptor, ShaderType,
        },
    },
    shader::{Shader, ShaderCacheError, ShaderDefVal, ShaderRef},
    world_serialization::WorldAsset,
};
use gt_settings::{ReduceMotion, settings_closed};

use super::city::{CityRoot, NewCity};
use crate::{AetherfallPlugin, AppState, pause::pause_closed};

#[path = "pond_water.rs"]
mod pond_water;
#[cfg(test)]
pub(in crate::home) use pond_water::test_pond_material;
pub(in crate::home) use pond_water::{PondMaterial, ponds_pending};
// Moves to `home/mod.rs` once that file is free.
#[path = "stone.rs"]
mod stone;
pub(super) use stone::release_held_map;
pub(in crate::home) use stone::{StoneMaterial, border_pending};
#[cfg(test)]
pub(in crate::home) use stone::{test_bordered_stone_material, test_stone_material};

pub(super) const SHADER_PATH: &str = "shaders/city_flow.wesl";
/// The sheets' prepass shader, compiled into the game: a prepass runs it, and the flow's main
/// pass imports from it the surface the ripples tilt.
const PREPASS_SHADER: Handle<Shader> = uuid_handle!("93847172-1e02-48d0-b0fe-6497d6a5e442");
/// The path that gives the prepass shader the import the main pass names it by.
const PREPASS_SHADER_PATH: &str = "embedded://aetherfall/city_flow_prepass.wesl";
const PREPASS_SOURCE: &str = include_str!("../../../../../assets/shaders/city_flow_prepass.wesl");
#[cfg(test)]
const PREPASS_IMPORT: &str = "aetherfall::city_flow_prepass";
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
    /// The rest is read only by the build that can tear. The maps are absent, and Bevy binds blank
    /// ones, until the real waterfall stands.
    #[uniform(101)]
    fall: FallSheet,
    #[texture(102, dimension = "3d")]
    #[sampler(103)]
    plumes: Option<Handle<Image>>,
    #[texture(104, dimension = "3d")]
    shreds: Option<Handle<Image>>,
    #[texture(105, dimension = "3d")]
    web: Option<Handle<Image>>,
    #[texture(106, dimension = "3d")]
    #[sampler(107)]
    stone_distance: Option<Handle<Image>>,
}

/// What the sheets' shaders read of the real waterfall, in the field order of `FallSheet` in
/// `city_flow_prepass.wesl`. All zero, the sheets look as the release made them.
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType, Reflect)]
struct FallSheet {
    /// The water's clock and its last step in seconds, the frame's dither or less than zero
    /// without one, and 1 while the real waterfall stands.
    clock: Vec4,
    root: Vec4,
    zenith: Vec4,
    horizon: Vec4,
    nadir: Vec4,
}

/// The real waterfall at the lip, as `waterfall.rs` tells it to the sheets each frame.
pub(in crate::home::art) struct FallenSheet {
    pub clock_s: f32,
    pub step_s: f32,
    /// What this frame adds to the dither that TAA gathers. None without TAA.
    pub dither: Option<f32>,
    /// The city root in the world.
    pub root: Vec3,
    /// The sky's light above, level and below, before the camera's exposure.
    pub zenith: Vec3,
    pub horizon: Vec3,
    pub nadir: Vec3,
    pub plumes: Handle<Image>,
    pub shreds: Handle<Image>,
    pub web: Handle<Image>,
    pub stone_distance: Handle<Image>,
}

/// The shader's sign that nothing gathers a dither.
const NO_DITHER: f32 = -1.0;

impl FlowExtension {
    /// Tears the sheets past the lip, where the real waterfall takes over.
    pub(in crate::home::art) fn tear(&mut self, sheet: FallenSheet) {
        self.fall = FallSheet {
            clock: Vec4::new(
                sheet.clock_s,
                sheet.step_s,
                sheet.dither.unwrap_or(NO_DITHER),
                1.0,
            ),
            root: sheet.root.extend(0.0),
            zenith: sheet.zenith.extend(0.0),
            horizon: sheet.horizon.extend(0.0),
            nadir: sheet.nadir.extend(0.0),
        };
        self.plumes = Some(sheet.plumes);
        self.shreds = Some(sheet.shreds);
        self.web = Some(sheet.web);
        self.stone_distance = Some(sheet.stone_distance);
    }

    pub(in crate::home::art) fn is_torn(&self) -> bool {
        self.fall != FallSheet::default()
    }

    /// Gives the sheets back the whole fall the release made.
    pub(in crate::home::art) fn mend(&mut self) {
        self.fall = FallSheet::default();
        self.plumes = None;
        self.shreds = None;
        self.web = None;
        self.stone_distance = None;
    }
}

/// How the sheets' pipelines are built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::home::art) enum SheetBuild {
    /// As the release made them.
    Whole,
    /// A mask that can tear, and whose torn water is seen from behind and from below as well.
    /// Mended, it looks like [`Self::Whole`].
    Tearable,
}

impl SheetBuild {
    fn alpha_mode(self) -> AlphaMode {
        match self {
            Self::Whole => AlphaMode::Opaque,
            // The shaders cut the water away by themselves, so that any share does.
            Self::Tearable => AlphaMode::Mask(0.5),
        }
    }

    fn culled(self) -> Option<Face> {
        match self {
            Self::Whole => Some(Face::Back),
            Self::Tearable => None,
        }
    }

    pub(in crate::home::art) fn differs_from(self, sheet: &FlowMaterial) -> bool {
        sheet.base.alpha_mode != self.alpha_mode()
    }

    pub(in crate::home::art) fn make(self, sheet: &mut FlowMaterial) {
        sheet.base.alpha_mode = self.alpha_mode();
        sheet.base.cull_mode = self.culled();
    }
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

    /// The vertex stage, and with it the depth, stays Bevy's.
    fn prepass_fragment_shader() -> ShaderRef {
        PREPASS_SHADER.into()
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
    torn_shader: Option<Res<'w, ShaderWatch<TornFlow>>>,
}

impl FlowReadings<'_, '_> {
    /// The water of a release that declares it. Until it is requested, it is still loading. What
    /// the render world says of the flow shader comes first: it holds whatever the scene does.
    pub(super) fn progress(&self) -> FlowProgress {
        let report = self.shader.as_ref().map(|watch| watch.report());
        let torn_report = self.torn_shader.as_ref().map(|watch| watch.report());
        match (report.unwrap_or_default(), torn_report.unwrap_or_default()) {
            (FlowShaderReport::Failed(reason), _) => FlowProgress::ShaderFailed(reason),
            // A torn build that fails is no matter of the city's: the sheets go back to the whole
            // one. One that waits lacks a file the whole one needs as well.
            (FlowShaderReport::Retrying(reason), _)
            | (FlowShaderReport::Clear, FlowShaderReport::Retrying(reason)) => {
                FlowProgress::ShaderRetrying(reason)
            }
            (FlowShaderReport::Clear, FlowShaderReport::Clear | FlowShaderReport::Failed(_)) => {
                self.scene_progress()
            }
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

/// A material's own shader of Home, loaded from the default assets folder, whose pipelines
/// are watched: a pipeline that cannot be built leaves its meshes undrawn.
pub(in crate::home) trait WatchedShader: 'static {
    const PATH: &'static str;
    /// Shaders without a path in that folder whose pipelines are watched with it.
    const FURTHER: &'static [Handle<Shader>] = &[];

    /// Whether the build of the shader under these defs is one of those watched.
    fn watches_build(_defs: &[ShaderDefVal]) -> bool {
        true
    }
}

/// The flow's shader, for the watch of its pipelines, and with it the sheets' prepass shader: the
/// build of the whole sheets, without which the city has no water.
pub(in crate::home) struct Flow;

impl WatchedShader for Flow {
    const PATH: &'static str = SHADER_PATH;
    const FURTHER: &'static [Handle<Shader>] = &[PREPASS_SHADER];

    fn watches_build(defs: &[ShaderDefVal]) -> bool {
        !can_tear(defs)
    }
}

/// The same two shaders, in the build of the sheets that can tear.
pub(in crate::home) struct TornFlow;

impl WatchedShader for TornFlow {
    const PATH: &'static str = Flow::PATH;
    const FURTHER: &'static [Handle<Shader>] = Flow::FURTHER;

    fn watches_build(defs: &[ShaderDefVal]) -> bool {
        can_tear(defs)
    }
}

/// Bevy gives this def to a material that is a mask, in the main pass and in the prepasses.
const MASK_DEF: &str = "MAY_DISCARD";

fn can_tear(defs: &[ShaderDefVal]) -> bool {
    defs.contains(&MASK_DEF.into())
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

/// Whether a pipeline with this shader is one of `S`'s.
fn is_watched<S: WatchedShader>(shader: &Handle<Shader>) -> bool {
    is_shader(shader.path(), S::PATH) || S::FURTHER.contains(shader)
}

/// Whether a pipeline draws with one of `S`'s shaders in a build it watches, as its vertex or its
/// fragment stage. A depth or shadow pipeline can have the vertex stage alone.
fn draws_with<S: WatchedShader>(descriptor: &PipelineDescriptor) -> bool {
    let (vertex, fragment) = match descriptor {
        PipelineDescriptor::RenderPipelineDescriptor(pipeline) => {
            (Some(&pipeline.vertex), pipeline.fragment.as_ref())
        }
        PipelineDescriptor::MeshPipelineDescriptor(pipeline) => (None, pipeline.fragment.as_ref()),
        PipelineDescriptor::ComputePipelineDescriptor(_) => (None, None),
    };
    let vertex = vertex.map(|stage| (&stage.shader, &stage.shader_defs));
    let fragment = fragment.map(|stage| (&stage.shader, &stage.shader_defs));
    vertex
        .into_iter()
        .chain(fragment)
        .any(|(shader, defs)| is_watched::<S>(shader) && S::watches_build(defs))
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
        .filter(|(_, pipeline)| draws_with::<S>(&pipeline.descriptor))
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

/// Registers the compiled-in prepass shader, for an app that renders.
fn add_prepass_shader(shaders: &mut Assets<Shader>) {
    shaders
        .insert(
            PREPASS_SHADER.id(),
            Shader::from_wesl(PREPASS_SOURCE, PREPASS_SHADER_PATH),
        )
        .expect("a fixed id takes any asset");
}

impl AetherfallPlugin {
    pub(crate) fn add_city_flow(app: &mut App) {
        if app.is_plugin_added::<PbrPlugin>() {
            add_prepass_shader(&mut app.world_mut().resource_mut::<Assets<Shader>>());
            app.add_plugins(MaterialPlugin::<FlowMaterial>::default());
        } else {
            app.init_asset::<FlowMaterial>();
        }
        add_shader_watch::<Flow>(app);
        add_shader_watch::<TornFlow>(app);
        pond_water::add(app);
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
            fall: FallSheet::default(),
            plumes: None,
            shreds: None,
            web: None,
            stone_distance: None,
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
pub(super) mod shader_build {
    use std::{borrow::Cow, env, fs, path::PathBuf};

    use sha2::{Digest, Sha256};
    use wesl::{
        CompileOptions, Resolver,
        error::ResolveError,
        syntax::{ModulePath, PathOrigin},
    };

    use crate::home::preview_light::sun_penumbra;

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
    /// Add the WebGL shader variant to the tests once the pinned Bevy revision fixes
    /// that lookup. See the WebGL light-probe issue in `todo-issues.md`.
    const DESKTOP_DEVICE: &[&str] = &[
        "AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_3",
        "AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_6",
    ];

    /// Live Home's camera without the look, as Bevy's mesh pipeline names its parts:
    /// single-sampled, with a depth prepass and no normal prepass, SMAA or TAA smoothing its
    /// edges. Without the weather's HDR it tonemaps in the shader with TonyMcMapface
    /// (`look.rs`) and dithers.
    pub(in crate::home::art) const PLAIN_VIEW: &[&str] = &[
        "TONEMAP_IN_SHADER",
        "TONEMAP_METHOD_TONY_MC_MAPFACE",
        "DEBAND_DITHER",
        "DEPTH_PREPASS",
    ];

    /// The Rock City look (`home/art/look.rs`): HDR for the bloom, depth and normal
    /// prepasses for the SSAO without MSAA, the generated environment light and the fog.
    pub(in crate::home::art) const CITY_LOOK: &[&str] = &[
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
    pub(in crate::home::art) fn source(asset_path: &str) -> String {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets")
            .join(asset_path);
        fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
    }

    /// The field names of `struct NAME { .. }` in the shader source, in order.
    pub(in crate::home::art) fn wgsl_fields<'a>(source: &'a str, name: &str) -> Vec<&'a str> {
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

    /// The import path of Bevy's shadow shader. A library of this name stands in for Bevy's file.
    pub(in crate::home::art) const SHADOWS_IMPORT: &str = "bevy_pbr::render::shadows";

    /// Bevy's shadow shader as the game changes it (`sun_penumbra.rs`), to be compiled against as
    /// the library [`SHADOWS_IMPORT`]. The game then defines `PEOPLE_SUN` for all who import it.
    pub(in crate::home::art) fn shadows_with_the_penumbra() -> String {
        let file = registry_source("bevy_pbr")
            .expect("Bevy's source")
            .join("render/shadows.wesl");
        let engine =
            fs::read_to_string(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
        sun_penumbra::with_the_penumbra(&engine).unwrap_or_else(|error| panic!("{error}"))
    }

    /// Holds a game shader that was written after one of Bevy's texts to that text.
    pub(in crate::home::art) fn assert_text_of_bevys(package: &str, file: &str, sha256: &str) {
        let path = registry_source(package).expect("Bevy's source").join(file);
        let text =
            fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let found = format!("{:x}", Sha256::digest(text));
        assert_eq!(found, sha256, "{}", path.display());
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
    pub(in crate::home::art) fn compile(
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
        render::render_resource::{FragmentState, RenderPipelineDescriptor, VertexState},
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
        let progress = |world: &mut World| {
            world
                .run_system_once(|flow: FlowReadings| flow.progress())
                .unwrap()
        };
        assert_eq!(
            progress(world),
            FlowProgress::Loading,
            "plain sheets are still waiting"
        );
        app.update();
        assert_eq!(progress(app.world_mut()), FlowProgress::Bound);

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
    fn a_shader_file_is_known_by_its_exact_asset_path() {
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
        assert!(
            base.alpha_mode == AlphaMode::Opaque
                && !base.double_sided
                && !base.unlit
                && base.normal_map_texture.is_none(),
            "the prepass shader writes the normals of an opaque, single-sided, lit surface without \
             a normal map"
        );
    }

    #[test]
    fn a_prepass_runs_the_flows_own_fragment_stage_after_bevys_vertex_stage() {
        assert!(matches!(
            FlowExtension::prepass_fragment_shader(),
            ShaderRef::Handle(shader) if shader == PREPASS_SHADER
        ));
        assert!(matches!(
            FlowExtension::prepass_vertex_shader(),
            ShaderRef::Default
        ));
    }

    #[test]
    fn the_app_compiles_in_the_module_the_main_pass_imports() {
        let mut shaders = Assets::<Shader>::default();

        add_prepass_shader(&mut shaders);

        let module = shaders.get(&PREPASS_SHADER).expect("registered");
        let main_pass = Shader::from_wesl(shader_source(), SHADER_PATH);
        assert!(
            main_pass.imports.contains(&module.import_path),
            "{:?} is not among {:?}",
            module.import_path,
            main_pass.imports
        );
    }

    #[test]
    fn a_pipeline_is_watched_by_its_vertex_and_by_its_fragment_shader() {
        let bevys: Handle<Shader> = uuid_handle!("5b1f6c0a-6c0e-4c55-9a3e-2f0f3f1f7d11");
        let pipeline = |vertex: Handle<Shader>, fragment: Option<Handle<Shader>>| {
            PipelineDescriptor::RenderPipelineDescriptor(Box::new(RenderPipelineDescriptor {
                vertex: VertexState {
                    shader: vertex,
                    ..default()
                },
                fragment: fragment.map(|shader| FragmentState {
                    shader,
                    ..default()
                }),
                ..default()
            }))
        };

        for watched in [
            pipeline(PREPASS_SHADER, Some(bevys.clone())),
            pipeline(PREPASS_SHADER, None),
            pipeline(bevys.clone(), Some(PREPASS_SHADER)),
        ] {
            assert!(draws_with::<Flow>(&watched), "{watched:?}");
        }
        for other in [
            pipeline(bevys.clone(), Some(bevys.clone())),
            pipeline(bevys.clone(), None),
        ] {
            assert!(!draws_with::<Flow>(&other), "{other:?}");
        }
    }

    /// A failed build of the torn sheets must not take the city down, and the city must still hear of
    /// a failed build of the whole ones.
    #[test]
    fn the_torn_sheets_are_watched_apart_from_the_whole_ones() {
        let sheet = |defs: Vec<ShaderDefVal>| {
            PipelineDescriptor::RenderPipelineDescriptor(Box::new(RenderPipelineDescriptor {
                fragment: Some(FragmentState {
                    shader: PREPASS_SHADER,
                    shader_defs: defs,
                    ..default()
                }),
                ..default()
            }))
        };
        let whole = sheet(vec!["NORMAL_PREPASS".into()]);
        let torn = sheet(vec!["NORMAL_PREPASS".into(), MASK_DEF.into()]);
        assert!(draws_with::<Flow>(&whole) && !draws_with::<TornFlow>(&whole));
        assert!(draws_with::<TornFlow>(&torn) && !draws_with::<Flow>(&torn));
    }

    #[test]
    fn torn_sheets_that_fail_leave_the_city_and_whole_ones_do_not() {
        let mut world = World::new();
        world.insert_resource(FlowShaderWatch::default());
        world.insert_resource(ShaderWatch::<TornFlow>::default());
        let progress = |world: &mut World| {
            world
                .run_system_once(|readings: FlowReadings| readings.progress())
                .expect("the system runs")
        };
        let failed = || FlowShaderReport::Failed("boom".into());
        let waiting = || FlowShaderReport::Retrying("soon".into());

        world.resource::<ShaderWatch<TornFlow>>().publish(failed());
        assert_eq!(progress(&mut world), FlowProgress::Loading);
        world.resource::<ShaderWatch<TornFlow>>().publish(waiting());
        assert_eq!(
            progress(&mut world),
            FlowProgress::ShaderRetrying("soon".into())
        );
        world.resource::<FlowShaderWatch>().publish(failed());
        assert_eq!(
            progress(&mut world),
            FlowProgress::ShaderFailed("boom".into())
        );
    }

    #[test]
    fn a_flow_prepass_that_fails_alone_fails_the_flow() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Shader>();
        let main_pass: Handle<Shader> = app.world().resource::<AssetServer>().load(SHADER_PATH);
        let queued = CachedPipelineState::Queued;
        let failed =
            CachedPipelineState::Err(ShaderCacheError::ProcessShaderError("prepass".into()));
        let pipelines = [(main_pass, &queued), (PREPASS_SHADER, &failed)];

        let watched = pipelines
            .iter()
            .enumerate()
            .filter(|(_, (shader, _))| is_watched::<Flow>(shader))
            .map(|(id, (_, state))| (id, *state));

        assert_eq!(
            UnresolvedPipelines::default().report(watched),
            FlowShaderReport::Failed("prepass".into())
        );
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

    #[test]
    fn the_sheet_shaders_read_the_waterfall_the_material_sends() {
        let TypeInfo::Struct(sheet) = FallSheet::type_info() else {
            panic!("FallSheet is a struct");
        };
        assert_eq!(
            shader_build::wgsl_fields(PREPASS_SOURCE, "FallSheet"),
            sheet.field_names()
        );
    }

    #[test]
    fn a_mended_sheet_is_the_one_the_release_made() {
        let mut water = flow_material().extension;
        water.tear(FallenSheet {
            clock_s: 12.0,
            step_s: 0.02,
            dither: None,
            root: Vec3::ONE,
            zenith: Vec3::ONE,
            horizon: Vec3::ONE,
            nadir: Vec3::ONE,
            plumes: Handle::default(),
            shreds: Handle::default(),
            web: Handle::default(),
            stone_distance: Handle::default(),
        });
        assert_eq!(water.fall.clock, Vec4::new(12.0, 0.02, NO_DITHER, 1.0));
        assert!(water.is_torn());

        water.mend();

        assert!(!water.is_torn());
        assert!(water.plumes.is_none() && water.stone_distance.is_none());
    }

    #[test]
    fn a_sheet_that_can_tear_goes_back_to_the_releases_build() {
        let mut sheet = flow_material();
        assert!(!SheetBuild::Whole.differs_from(&sheet));
        assert!(SheetBuild::Tearable.differs_from(&sheet));

        SheetBuild::Tearable.make(&mut sheet);
        assert!(!SheetBuild::Tearable.differs_from(&sheet));
        assert_eq!(sheet.base.cull_mode, None);

        SheetBuild::Whole.make(&mut sheet);
        let made = flow_material().base;
        assert_eq!(sheet.base.alpha_mode, made.alpha_mode);
        assert_eq!(sheet.base.cull_mode, made.cull_mode);
    }

    /// The flow's shaders as Bevy would build them. It proves that they build against Bevy's own
    /// modules, not that they look right or that the GPU accepts them.
    mod shader_check {
        use super::{
            super::{PREPASS_IMPORT, PREPASS_SOURCE, SHADER_PATH},
            shader_build, shader_source,
        };
        use crate::home::preview_light::sun_penumbra::PEOPLE_SUN;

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
            shader_build::compile(
                SHADER_PATH,
                shader,
                &[SHEET_PASS, view],
                &[(PREPASS_IMPORT, PREPASS_SOURCE)],
            )
        }

        /// `check` as the game builds it: against Bevy's shadow shader with the penumbra, and with
        /// the def that the shader then gives.
        fn check_with_the_peoples_sun(shader: &str, view: &[&str]) -> Result<String, String> {
            let shadows = shader_build::shadows_with_the_penumbra();
            shader_build::compile(
                SHADER_PATH,
                shader,
                &[SHEET_PASS, view, &[PEOPLE_SUN]],
                &[
                    (PREPASS_IMPORT, PREPASS_SOURCE),
                    (shader_build::SHADOWS_IMPORT, shadows.as_str()),
                ],
            )
        }

        /// The shader defs of every prepass of a flow sheet.
        const SHEET_PREPASS: &[&str] = &[
            "PREPASS_PIPELINE",
            "PREPASS_FRAGMENT",
            "VERTEX_POSITIONS",
            "VERTEX_NORMALS",
            "VERTEX_UVS",
            "VERTEX_UVS_A",
            "VERTEX_COLORS",
            "VERTEX_OUTPUT_INSTANCE_INDEX",
            "VIEW_PROJECTION_PERSPECTIVE",
        ];
        /// For the screen-space occlusion.
        const NORMALS: &[&str] = &["NORMAL_PREPASS", "NORMAL_PREPASS_OR_DEFERRED_PREPASS"];
        /// For the temporal antialiasing.
        const MOTION: &[&str] = &[
            "MOTION_VECTOR_PREPASS",
            "MOTION_VECTOR_PREPASS_OR_DEFERRED_PREPASS",
        ];
        /// The depth a card without depth clip control has to write itself.
        const EMULATED_DEPTH: &[&str] = &["UNCLIPPED_DEPTH_ORTHO_EMULATION"];

        fn prepass(outputs: &[&[&str]]) -> String {
            let flags = [&[SHEET_PREPASS], outputs].concat();
            shader_build::compile(
                "shaders/city_flow_prepass.wesl",
                PREPASS_SOURCE,
                &flags,
                &[],
            )
            .unwrap_or_else(|error| panic!("{outputs:?}: {error}"))
        }

        /// The build of the sheets that can tear.
        const TORN: &[&str] = &[super::super::MASK_DEF];

        #[test]
        fn a_torn_sheet_tears_in_the_main_pass_and_in_every_prepass() {
            for view in [shader_build::PLAIN_VIEW, shader_build::CITY_LOOK] {
                let wgsl = check(&shader_source(), &[view, TORN].concat())
                    .unwrap_or_else(|error| panic!("{error}"));
                assert!(wgsl.contains("discard"), "{view:?}");
            }
            for outputs in [
                &[TORN, NORMALS][..],
                &[TORN, MOTION][..],
                &[TORN, NORMALS, MOTION][..],
            ] {
                assert!(prepass(outputs).contains("discard"), "{outputs:?}");
            }
        }

        #[test]
        fn a_torn_sheet_has_a_fragment_stage_in_a_prepass_of_the_depth_alone() {
            let depth_alone: Vec<&str> = SHEET_PREPASS
                .iter()
                .copied()
                .filter(|flag| *flag != "PREPASS_FRAGMENT")
                .collect();

            let wgsl = shader_build::compile(
                "shaders/city_flow_prepass.wesl",
                PREPASS_SOURCE,
                &[&depth_alone, TORN],
                &[],
            )
            .unwrap_or_else(|error| panic!("{error}"));

            assert!(wgsl.contains("@fragment") && wgsl.contains("discard"));
        }

        #[test]
        fn a_whole_sheet_reads_nothing_of_the_waterfall() {
            for wgsl in [
                check(&shader_source(), shader_build::PLAIN_VIEW)
                    .unwrap_or_else(|error| panic!("{error}")),
                prepass(&[NORMALS, MOTION]),
            ] {
                assert!(!wgsl.contains("fall_sheet"));
            }
        }

        fn writes_depth(wgsl: &str) -> bool {
            let module = naga::front::wgsl::parse_str(wgsl).expect("checked WGSL");
            let fragment = module
                .entry_points
                .iter()
                .find(|entry| entry.stage == naga::ShaderStage::Fragment)
                .expect("a fragment stage");
            let result = fragment.function.result.as_ref().expect("an output");
            let naga::TypeInner::Struct { members, .. } = &module.types[result.ty].inner else {
                panic!("the outputs are not a struct");
            };
            let depth = naga::Binding::BuiltIn(naga::BuiltIn::FragDepth);
            members
                .iter()
                .any(|member| member.binding.as_ref() == Some(&depth))
        }

        #[test]
        fn each_prepass_writes_what_its_camera_asks_for() {
            for (outputs, normals, motion) in [
                (&[NORMALS][..], true, false),
                (&[MOTION][..], false, true),
                (&[NORMALS, MOTION][..], true, true),
            ] {
                let wgsl = prepass(outputs);
                assert_eq!(wgsl.contains("sheet_normal"), normals, "{outputs:?}");
                assert_eq!(
                    wgsl.contains("calculate_motion_vector"),
                    motion,
                    "{outputs:?}"
                );
                assert!(!writes_depth(&wgsl), "{outputs:?}: the depth is the mesh's");
            }
        }

        #[test]
        fn a_prepass_that_emulates_unclipped_depth_writes_it() {
            assert!(writes_depth(&prepass(&[NORMALS, EMULATED_DEPTH])));
        }

        #[test]
        fn the_main_pass_tilts_the_surface_the_prepass_writes() {
            let main_pass = check(&shader_source(), shader_build::CITY_LOOK)
                .unwrap_or_else(|error| panic!("{error}"));
            for wgsl in [main_pass, prepass(&[NORMALS])] {
                assert!(wgsl.contains("sheet_normal"));
            }
            assert!(
                !shader_source().contains("fn sheet_normal"),
                "the main pass must not have a surface of its own"
            );
        }

        /// The compiled shader lights the water with Bevy's PBR functions, for a whole sheet and a
        /// torn one, against Bevy's own shadow shader and the game's. Unused declarations are
        /// stripped, so a function that is in the output is called.
        fn assert_on_the_lighting_path(view: &[&str]) {
            for view in [view.to_vec(), [view, TORN].concat()] {
                for built in [
                    check(&shader_source(), &view),
                    check_with_the_peoples_sun(&shader_source(), &view),
                ] {
                    let wgsl = built.unwrap_or_else(|error| panic!("{view:?}: {error}"));
                    for function in ["apply_pbr_lighting", "main_pass_post_lighting_processing"] {
                        assert!(
                            wgsl.contains(function),
                            "{view:?}: the water skips {function}"
                        );
                    }
                }
            }
        }

        #[test]
        fn the_flow_shader_is_a_wesl_asset() {
            assert!(
                SHADER_PATH.ends_with(".wesl"),
                "Bevy resolves imports only in a .wesl shader"
            );
        }

        /// Live Home with the HDR the weather asks for: it tonemaps in a pass of its own.
        const WEATHER_HDR_VIEW: &[&str] = &["DEPTH_PREPASS"];
        /// The main pass under TAA, which has a motion vector prepass.
        const MAIN_PASS_MOTION: &[&str] = &["MOTION_VECTOR_PREPASS"];

        #[test]
        fn the_flow_shader_compiles_on_the_lighting_path_for_live_home() {
            for picture in [shader_build::PLAIN_VIEW, WEATHER_HDR_VIEW] {
                for antialiasing in [&[][..], MAIN_PASS_MOTION] {
                    assert_on_the_lighting_path(&[picture, antialiasing].concat());
                }
            }
        }

        #[test]
        fn the_flow_shader_compiles_on_the_lighting_path_under_the_city_look() {
            assert_on_the_lighting_path(shader_build::CITY_LOOK);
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

        /// What stands behind `@if(PEOPLE_SUN)` is built only as the game builds the shader.
        #[test]
        fn a_wrong_name_behind_the_peoples_sun_fails_the_check() {
            let shader = shader_source();
            let broken = shader.replace("is_the_sun", "is_the_son");
            assert_ne!(broken, shader, "the name to break is gone");
            let torn = [shader_build::CITY_LOOK, TORN].concat();
            check(&broken, &torn).unwrap_or_else(|error| panic!("without the def: {error}"));

            let error = check_with_the_peoples_sun(&broken, &torn).expect_err("a wrong name");

            assert!(error.contains("is_the_son"), "{error}");
        }
    }

    /// Only the source is read: what the light does with it is judged on the water walk's pictures.
    #[test]
    fn the_level_canal_is_lit_flat_and_the_falls_as_the_sheets_were_made() {
        let one_line = |source: &str| source.split_whitespace().collect::<Vec<_>>().join(" ");
        let main_pass = one_line(&shader_source());
        let surface = one_line(PREPASS_SOURCE);
        for (source, line) in [
            (&main_pass, "vec2<f32>(in.uv.x, arrival_seconds(in.uv))"),
            (
                &main_pass,
                "sheet_normal(normalize(pbr_input.world_normal), at.y)",
            ),
            (
                &surface,
                "sheet_normal(normalize(in.world_normal), arrival_seconds(in.uv))",
            ),
            (&surface, "if (arrival_s >= 0.0) { return mesh_normal; }"),
            (
                &surface,
                "let share = smoothstep(-LIP_BLEND_S, 0.0, arrival_s);",
            ),
            (
                &surface,
                "return normalize(mix(vec3<f32>(0.0, 1.0, 0.0), mesh_normal, share));",
            ),
        ] {
            assert!(source.contains(line), "the flow shaders lost: {line}");
        }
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
        let number = |value: &Value| value.as_u64().expect("a whole number") as usize;
        // glTF leaves these two out when they are 0.
        let offset = |value: &Value| value.as_u64().unwrap_or(0) as usize;
        let accessor = &json["accessors"][number(accessor)];
        assert_eq!(accessor["componentType"], 5126, "32-bit floats");
        let view = &json["bufferViews"][number(&accessor["bufferView"])];
        let json_length = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        // The binary chunk's data follows the JSON and the chunk's own 8-byte header.
        let start =
            28 + json_length + offset(&view["byteOffset"]) + offset(&accessor["byteOffset"]);
        let stride = match offset(&view["byteStride"]) {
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
