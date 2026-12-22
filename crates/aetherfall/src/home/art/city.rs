//! Rock City is required for every Home view. Validate the layout before wiring
//! Home, hash the full release off-thread, then stream and warm it in Loading.
//! A failure is terminal for this launch, including loss of a resident part.
//!
//! `gt_stream` names a model by a static path, leaked once per part per launch.
//! The city has its own asset source outside Bevy's default assets folder.

mod files;
mod hide;
mod names;
#[cfg(test)]
mod tests;

pub(super) use self::graphics_memory::MemoryMoment;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use bevy::{
    asset::{
        AssetPath, LoadState, RenderAssetUsages,
        io::{AssetSourceBuilder, file::FileAssetReader},
    },
    ecs::system::SystemParam,
    gltf::DefaultGltfImageSampler,
    image::{
        CompressedImageFormatSupport, CompressedImageFormats, ImageAddressMode,
        ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor,
    },
    prelude::*,
    render::error_handler::RenderErrorHandler,
    tasks::{AsyncComputeTaskPool, Task, block_on, poll_once},
    world_serialization::{WorldInstance, WorldInstanceSpawner},
};
use gt_gpu::{PipelineBacklog, PipelineBacklogPlugin, WarmUp, WarmUpRules};
use gt_stream::{StreamPlugin, StreamedModels, recover_from_out_of_memory};

pub(super) use self::files::CityProblem;
use self::files::{Bounds, CityPart, MapFormat, SharedMap};
pub(in crate::home) use self::hide::LiveLabel;
// For the agent playtest's walk systems in `home::input`, outside `art`.
pub(in crate::home) use super::water::toggle_water_for_timing;
use super::water::{FlowProgress, FlowReadings, SHADER_PATH as FLOW_SHADER};
use crate::{
    AppState,
    args::Flags,
    home::{
        HomeMode, HomeSystems,
        driver::{HomeActivity, HomeLook, SaveWriter},
        layout::{self, TableLayout, load_city_table},
    },
    scene::{Cover, HomeCover},
};

/// Art and layout may live in separate folders, but must match one release.
pub(in crate::home) struct CityRelease<'a> {
    /// The release's own folder under the player's data folder. Each release keeps its own, so
    /// a new one never overwrites, reads or falls back to an older city.
    pub(in crate::home) folder_in_data: &'a str,
    art: ArtPins<'a>,
    pub(in crate::home) table_pin: &'a str,
    pub(in crate::home) heights_pin: &'a str,
}

struct ArtPins<'a> {
    register: &'static str,
    placement_pin: &'a str,
    register_pin: &'a str,
    /// The flowing water, for a release that has one. The 51e4bd78 control has none.
    water: Option<FilePin<'a>>,
}

/// The size and SHA-256 of one city file, checked like a part's.
#[derive(Clone, Copy)]
struct FilePin<'a> {
    bytes: u64,
    sha256: &'a str,
}

/// RC-09 v2 R7, compressed: release 2c4e6706 with the RC-12 and RC-14 repair, one skin on the
/// south stair's treads and risers, the R4b round (surfaces that touched, planted garden cells),
/// the R4c round (RC-32 gatehouse bays, dark holes, shrub colour), the R5a repairs of touching
/// surfaces, the R6 round (LOOK-02: stray paving on the slopes painted as rock again, an unneeded
/// strip of paving taken away), the R7 round (materials marked where rock meets paving, so the
/// border blends softly, and the island rift's colour as the shared map `bank-rock`) and its own
/// placement and register. The floor is R6's. Its maps and images are KTX2 with every mip level.
/// 191 parts, the measured west arcade and the flowing water. Its register names every part file
/// by the file's own measured size and digest.
pub(in crate::home) const INSTALLED: CityRelease<'static> = CityRelease {
    folder_in_data: "release-2c4e6706-r7-map38-ktx2/city",
    art: ArtPins {
        register: "release-2c4e6706/parts.json",
        placement_pin: "0528dcd3ffba0f56ab3bc39a53f77ca4e8194c222784a74c70aa10f02d6dd5cf",
        register_pin: "6fde3a20981fd43d621655ecca280d5c02483d11b51a9d55e5801418c7f11bb9",
        water: Some(FilePin {
            bytes: 3_572_996,
            sha256: "b53ec23f5cddd928287531b49105078986f0e50498c590264f275a09912cbd58",
        }),
    },
    table_pin: "b6e6d0708ee27ce3ade7e1797c5ca1ce24679986a63ad95e7b64cf9478d8c620",
    heights_pin: "2f2b9d769af5281ca03a279cafc0e9b18abcc7b7be727865bd11c66f421bdc1e",
};

/// The release the game checks and shows.
const INSTALLED_ART: &ArtPins<'static> = &INSTALLED.art;
/// The asset source the city's files load from.
const SOURCE: &str = "city";
/// The asset source the gardens release's files load from, rooted at its folder.
pub(super) const GARDENS_SOURCE: &str = "gardens";
/// The gardens release's folder beside the city folder.
pub(super) const GARDENS_FOLDER: &str = "gardens";
/// The log line a walk waits for.
const SHOWN_LINE: &str = "New Rock City shown";
/// Logged when the city shows without waiting longer for the rest of its first picture.
pub(super) const HOLD_GIVEN_UP_LINE: &str = "Home: the city waits no longer for its first picture";
/// Maximum combined check, streaming and warm-up time. Cold starts still need measurement.
const WAIT_LIMIT_S: f32 = 60.0;
/// How long Bevy may keep queueing a flow shader pipeline whose shader or import has not loaded
/// before the city fails naming the shader, well inside `WAIT_LIMIT_S`.
pub(super) const FLOW_SHADER_RETRY_LIMIT_S: f32 = 10.0;
/// Anisotropic filtering of the shared maps, which keeps ground seen at a low angle sharp.
const MAP_ANISOTROPY: u16 = 16;

/// Where the game looks for the city, settled once before the plugins are built.
#[derive(Resource, Clone)]
pub(in crate::home) struct CityLocation {
    art: Result<PathBuf, CityProblem>,
    layout: Option<PathBuf>,
}

impl CityLocation {
    fn discover() -> Self {
        Self {
            art: locate(),
            layout: std::env::var_os("AETHERFALL_CITY_LAYOUT_DIR").map(PathBuf::from),
        }
    }
}

/// Registers the city's folder, and the gardens folder beside it, as asset sources. It must run
/// before `DefaultPlugins`, which build the sources once. Without the city folder there is no
/// source and no new city.
pub(in crate::home) fn register_source(app: &mut App) {
    let location = CityLocation::discover();
    if let Ok(folder) = &location.art {
        register_folder(app, SOURCE, folder.clone());
        register_folder(app, GARDENS_SOURCE, gardens_folder(folder));
    }
    app.insert_resource(location);
}

fn register_folder(app: &mut App, source: &'static str, root: PathBuf) {
    app.register_asset_source(
        source,
        AssetSourceBuilder::new(move || Box::new(FileAssetReader::new(&root))),
    );
}

/// The city folder this launch's environment names, whether it is there or not.
pub(super) fn folder_of_this_launch() -> Result<PathBuf, CityProblem> {
    files::city_folder(
        std::env::var_os(files::FOLDER_VARIABLE),
        gt_settings::data_folder(crate::GAME_ID).ok(),
    )
}

/// The gardens release's folder, which stands beside the city folder.
pub(super) fn gardens_folder(city: &Path) -> PathBuf {
    city.with_file_name(GARDENS_FOLDER)
}

/// The SHA-256 of the installed city's part register, which names the city a release fits.
pub(super) const fn installed_register_digest() -> &'static str {
    INSTALLED.art.register_pin
}

fn locate() -> Result<PathBuf, CityProblem> {
    let folder = folder_of_this_launch()?;
    if folder.is_dir() {
        Ok(folder)
    } else {
        Err(CityProblem::MissingFolder(folder))
    }
}

#[cfg(test)]
pub(in crate::home) fn table_for(flags: &Flags) -> Result<TableLayout, String> {
    layout::load_table(flags.data.as_deref()).map_err(|error| error.to_string())
}

/// Battle's pause dialog uses HomeLook for text, but that launch cannot enter Home.
/// Headless unit fixtures without a registered source provide their own test table.
pub(in crate::home) fn prepare_table(app: &mut App, flags: &Flags) -> Option<TableLayout> {
    if crate::first_state(flags) == AppState::Match {
        return Some(layout::builtin_table());
    }
    #[cfg(test)]
    if !app.world().contains_resource::<CityLocation>() {
        return Some(table_for(flags).unwrap());
    }
    let location = app
        .world()
        .get_resource::<CityLocation>()
        .cloned()
        .unwrap_or(CityLocation {
            art: Err(CityProblem::NoDataFolder),
            layout: None,
        });
    let mut city = NewCity::new(location.art);
    let table = match city.folder.clone() {
        Ok(art) => {
            let layout = location.layout.as_deref().unwrap_or(&art);
            load_city_table(layout).map_err(|error| CityProblem::Layout {
                missing: error.kind() == std::io::ErrorKind::NotFound,
                detail: format!("{} — {error}", layout.display()),
            })
        }
        Err(problem) => Err(problem),
    };
    match table {
        Ok(table) => {
            app.insert_resource(city);
            Some(table)
        }
        Err(problem) => {
            city.fail(&problem, None);
            app.insert_resource(city);
            add_recovery(app);
            None
        }
    }
}

enum Phase {
    /// Not asked for yet.
    Idle,
    /// Every file is being checked against the register, off the main thread.
    Checking(Task<Result<files::CheckedCity, CityProblem>>),
    /// Keep the checked parts back until every shared image is loaded.
    Maps(Vec<CityPart>),
    /// The parts are loading and landing on the graphics card.
    Streaming,
    /// Draw under the splash or Home cover until shaders are quiet.
    Warming(WarmUp),
    /// The city's own picture is complete under Home's loading cover, and someone is still
    /// preparing their part of it (`FirstPictureHold`). Ends at the warm-up's time cap.
    Holding(WarmUp),
    Shown,
    /// Terminal until restart.
    Failed,
}

/// One module of the city, ready to place.
struct Part {
    id: String,
    path: &'static str,
    translation: Vec3,
    bounds: Bounds,
}

impl Phase {
    fn name(&self) -> &'static str {
        match self {
            Self::Idle => "waiting to start",
            Self::Checking(_) => "checking the files",
            Self::Maps(_) => "loading the shared maps",
            Self::Streaming => "loading the parts",
            Self::Warming(_) => "warming up the shaders",
            Self::Holding(_) => "waiting for the rest of the first picture",
            Self::Shown => "shown",
            Self::Failed => "failed",
        }
    }
}

#[derive(Resource)]
pub(crate) struct NewCity {
    folder: Result<PathBuf, CityProblem>,
    art: &'static ArtPins<'static>,
    phase: Phase,
    failure: Option<String>,
    reported_totals: Option<(u64, u64, u64)>,
    parts: Vec<Part>,
    /// The SHA-256 of each checked part's file, by the part's name.
    digests: BTreeMap<String, String>,
    /// Some GLBs declare maps that no material binds. Their loader drops those temporary
    /// handles before another GLB necessarily asks for the same path.
    shared_maps: Vec<Handle<Image>>,
    /// Seconds the view has waited for the city, which `WAIT_LIMIT_S` ends.
    waited_s: f32,
    /// Seconds the flow shader has been retried without a break, which
    /// `FLOW_SHADER_RETRY_LIMIT_S` ends.
    shader_retry_s: f32,
    /// The city has been held on this visit to Home, which it is once at most: a hold it gave up
    /// on must not start again while the cover is still lifting.
    held_this_visit: bool,
}

/// What one frame learned of the streaming.
struct Progress {
    missing: usize,
    first_missing: Option<&'static str>,
    /// `StreamedModels::settled`, which is also true after a failure or a part that did not fit.
    settled: bool,
    pipelines_waiting: usize,
    /// The release's flowing water, which must stand bound before the city shows.
    flow: FlowProgress,
    /// Someone is still preparing their part of the picture under Home's loading cover.
    held: bool,
    delta_s: f32,
}

impl Progress {
    /// Nothing of the city, its water or any shader is still on its way.
    fn quiet(&self) -> bool {
        self.settled && self.pipelines_waiting == 0 && self.flow.settled()
    }
}

/// The pipelines of a shader given up after its retries: Bevy keeps them queued for good, so the
/// city does not wait for them.
#[derive(Resource, Clone, Copy, Default)]
pub(super) struct StrandedPipelines(pub(super) usize);

impl StrandedPipelines {
    /// Those of the `waiting` pipelines that may still be built.
    pub(super) fn still_compiling(self, waiting: usize) -> usize {
        waiting.saturating_sub(self.0)
    }
}

/// Set while someone still has something to put into Home's first picture. The city, drawn under
/// the loading cover, waits for it, at most for its warm-up's time cap.
#[derive(Resource, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct FirstPictureHold(pub(super) bool);

/// On a mesh Home's loading cover does not wait for: its owner holds the city through
/// `FirstPictureHold` instead, which gives up in time.
#[derive(Component)]
pub(in crate::home) struct HeldForFirstPicture;

/// The made-up city of `files::fixtures`: its register, no pins and no water.
#[cfg(test)]
const FIXTURE_ART: ArtPins<'static> = ArtPins {
    register: INSTALLED.art.register,
    placement_pin: "",
    register_pin: "",
    water: None,
};

#[cfg(test)]
impl NewCity {
    /// The made-up city in `folder`, which streams without asking for water.
    fn fixture(folder: Result<PathBuf, CityProblem>) -> Self {
        Self::new(folder).with_release(&FIXTURE_ART)
    }

    /// For the loading cover's tests in `scene`: a city the Rock City view waits for.
    pub(crate) fn awaiting() -> Self {
        Self::fixture(Err(CityProblem::NoDataFolder))
    }

    /// For the same tests: a city that shows, so that nothing is awaited.
    pub(crate) fn showing() -> Self {
        Self {
            phase: Phase::Shown,
            ..Self::awaiting()
        }
    }

    /// A city that shows and holds `shared_maps`, for the border's tests.
    pub(super) fn holding(shared_maps: Vec<Handle<Image>>) -> Self {
        Self {
            shared_maps,
            ..Self::showing()
        }
    }

    /// A city of another release than the installed one, for the flowing water's tests.
    fn with_release(self, art: &'static ArtPins<'static>) -> Self {
        Self { art, ..self }
    }
}

impl NewCity {
    fn new(folder: Result<PathBuf, CityProblem>) -> Self {
        Self {
            folder,
            art: INSTALLED_ART,
            phase: Phase::Idle,
            failure: None,
            reported_totals: None,
            parts: Vec::new(),
            digests: BTreeMap::new(),
            shared_maps: Vec::new(),
            waited_s: 0.0,
            shader_retry_s: 0.0,
            held_this_visit: false,
        }
    }

    /// The shared map at `path`, if the release lists it: those are checked and loaded.
    pub(super) fn shared_map(&self, path: &AssetPath) -> Option<Handle<Image>> {
        self.shared_maps
            .iter()
            .find(|map| map.path() == Some(path))
            .cloned()
    }

    /// The box of the module `id`, as the checked placement gives it.
    fn bounds_of(&self, id: &str) -> Option<Bounds> {
        self.parts
            .iter()
            .find(|part| part.id == id)
            .map(|part| part.bounds)
    }

    /// The new city is complete and the old one is hidden. `Shown` is left in the very frame a
    /// part goes missing, before anything is drawn.
    fn shows(&self) -> bool {
        matches!(self.phase, Phase::Shown)
    }

    /// The root is drawn: the city shows, or it is made ready under the cover.
    fn draws(&self) -> bool {
        matches!(
            self.phase,
            Phase::Warming(_) | Phase::Holding(_) | Phase::Shown
        )
    }

    /// Every part, shader and sheet of water of the city's own is ready.
    fn own_picture_complete(&self) -> bool {
        matches!(self.phase, Phase::Holding(_) | Phase::Shown)
    }

    fn awaited(&self) -> bool {
        !self.shows()
    }

    /// The flowing water's scene, once the files of a release that has water passed the check.
    pub(super) fn flow_scene(&self) -> Option<AssetPath<'static>> {
        (self.streams() && self.art.water.is_some()).then(|| city_asset(files::FLOW_SCENE))
    }

    /// The checked files are loading or resident.
    fn streams(&self) -> bool {
        matches!(self.phase, Phase::Streaming) || self.draws()
    }

    /// Counts one frame of waiting. The city fails when the limit has run out, unless its own
    /// picture is complete: then it is a hold that ran out.
    fn wait(&mut self, delta_s: f32, writer: Option<&mut SaveWriter>) {
        self.waited_s += delta_s;
        if self.waited_s >= WAIT_LIMIT_S {
            if self.own_picture_complete() {
                self.give_up_the_hold();
                return;
            }
            self.fail(
                &CityProblem::TooSlow {
                    phase: self.phase.name(),
                    limit_s: WAIT_LIMIT_S as u64,
                },
                writer,
            );
        }
    }

    fn fail(&mut self, problem: &CityProblem, writer: Option<&mut SaveWriter>) {
        if matches!(self.phase, Phase::Failed) {
            return;
        }
        // Publish neither the failure nor its log until no Home write can cross it.
        if let Some(writer) = writer {
            block_on(writer.stop());
        }
        let reason = match problem {
            CityProblem::MissingFolder(_)
            | CityProblem::MissingFile(_)
            | CityProblem::NoDataFolder
            | CityProblem::Layout { missing: true, .. } => "missing",
            _ => "invalid",
        };
        let folder = self.folder.as_ref().map_or_else(
            |_| files::FOLDER_VARIABLE.to_owned(),
            |path| path.display().to_string(),
        );
        let advice = problem.advice();
        let message = format!(
            "Rock City unavailable\n\n{folder}\n{problem}\n\n{advice}\n\nPress F12 to quit."
        );
        warn!("Home: city unavailable reason={reason}");
        warn!("{message}");
        self.failure = Some(message);
        self.phase = Phase::Failed;
    }

    fn wait_for_maps(
        &mut self,
        models: &mut StreamedModels,
        writer: Option<&mut SaveWriter>,
        state: impl Fn(AssetId<Image>) -> LoadState,
    ) {
        let mut waiting = false;
        for handle in &self.shared_maps {
            match state(handle.id()) {
                LoadState::Loaded => {}
                LoadState::Loading | LoadState::NotLoaded => waiting = true,
                LoadState::Failed(error) => {
                    let problem = CityProblem::Unreadable {
                        file: handle
                            .path()
                            .map_or_else(|| "shared map".into(), ToString::to_string),
                        reason: error.to_string(),
                    };
                    self.fail(&problem, writer);
                    return;
                }
            }
        }
        if !waiting && let Phase::Maps(parts) = &mut self.phase {
            let parts = std::mem::take(parts);
            self.start_streaming(parts, models);
        }
    }

    /// Takes the checked parts, tells `gt_stream` each file's size and pins them all, so the
    /// whole city loads and none leaves for another model.
    fn start_streaming(&mut self, parts: Vec<CityPart>, models: &mut StreamedModels) {
        self.digests = parts
            .iter()
            .map(|part| (part.id.clone(), part.sha256.clone()))
            .collect();
        self.parts = parts
            .into_iter()
            .map(|part| {
                let path: &'static str = Box::leak(part.path.into_boxed_str());
                models.estimate(path, part.bytes);
                models.pin(path);
                Part {
                    id: part.id,
                    path,
                    translation: part.translation,
                    bounds: part.bounds,
                }
            })
            .collect();
        info!("New Rock City checked: {} parts, loading", self.parts.len());
        self.phase = Phase::Streaming;
    }

    /// The water of this release, if it declares any.
    fn flow_progress(&self, readings: &FlowReadings) -> FlowProgress {
        if self.art.water.is_some() {
            readings.progress()
        } else {
            FlowProgress::NoWater
        }
    }

    fn advance(&mut self, progress: &Progress, writer: Option<&mut SaveWriter>) {
        if let Some(problem) = self.flow_problem(&progress.flow, progress.delta_s) {
            // Like a missing part: the city fails at once instead of waiting out its limit.
            self.fail(&problem, writer);
            return;
        }
        match self.phase {
            Phase::Warming(_) | Phase::Holding(_) | Phase::Shown if progress.missing > 0 => {
                self.fail(
                    &CityProblem::Incomplete {
                        missing: progress.missing,
                        first: progress.first_missing.unwrap_or("city root").to_owned(),
                    },
                    writer,
                );
            }
            Phase::Warming(_) => self.warm_up(progress),
            Phase::Holding(_) => self.wait_for_the_holder(progress),
            // Shown before Home was entered, as under the splash: Home's cover can still wait.
            Phase::Shown if progress.held && !self.held_this_visit => {
                self.hold(WarmUp::default());
            }
            Phase::Streaming if progress.settled => {
                self.finish_streaming(progress, writer);
            }
            _ => {}
        }
    }

    /// A flow that cannot load, a flow shader that cannot be built, or one Bevy has retried for
    /// longer than `FLOW_SHADER_RETRY_LIMIT_S`. Each retry is timed from its own start.
    fn flow_problem(&mut self, flow: &FlowProgress, delta_s: f32) -> Option<CityProblem> {
        let shader_failed = |reason: &String| CityProblem::FlowShader {
            shader: FLOW_SHADER.to_owned(),
            reason: reason.clone(),
        };
        if !matches!(flow, FlowProgress::ShaderRetrying(_)) {
            self.shader_retry_s = 0.0;
        }
        match flow {
            FlowProgress::Failed(reason) => Some(CityProblem::Unreadable {
                file: files::FLOW_FILE.to_owned(),
                reason: reason.clone(),
            }),
            FlowProgress::ShaderFailed(reason) => Some(shader_failed(reason)),
            FlowProgress::ShaderRetrying(reason) => {
                self.shader_retry_s += delta_s;
                (self.shader_retry_s >= FLOW_SHADER_RETRY_LIMIT_S).then(|| shader_failed(reason))
            }
            FlowProgress::NoWater | FlowProgress::Loading | FlowProgress::Bound => None,
        }
    }

    /// `WarmUp` also ends at its time cap, which is not accepted while a part, the water or a
    /// shader is still on its way: a city shown then would be half drawn. Binding the water's
    /// sheets queues their pipelines, so the same quiet time covers them.
    fn warm_up(&mut self, progress: &Progress) {
        let Phase::Warming(warm_up) = &mut self.phase else {
            return;
        };
        let rules = WarmUpRules::default();
        warm_up.step(progress.delta_s, !progress.quiet(), rules);
        if warm_up.settled() < rules.settle_s {
            return;
        }
        let warm_up = *warm_up;
        if progress.held {
            self.hold(warm_up);
        } else {
            self.show();
        }
    }

    fn hold(&mut self, warm_up: WarmUp) {
        self.held_this_visit = true;
        self.phase = Phase::Holding(warm_up);
    }

    /// The hold ends when its owner is done and all is quiet again. At the warm-up's time cap it
    /// ends whatever still compiles: the city's own picture was complete before the hold.
    fn wait_for_the_holder(&mut self, progress: &Progress) {
        let Phase::Holding(warm_up) = &mut self.phase else {
            return;
        };
        let rules = WarmUpRules::default();
        warm_up.step(progress.delta_s, !progress.quiet(), rules);
        let done = !progress.held && progress.quiet();
        if done {
            self.show();
        } else if warm_up.shown() >= rules.max_s {
            self.give_up_the_hold();
        }
    }

    fn give_up_the_hold(&mut self) {
        warn!("{HOLD_GIVEN_UP_LINE}: the wait for it ran out");
        self.show();
    }

    fn show(&mut self) {
        info!("{SHOWN_LINE}: {} parts", self.parts.len());
        self.waited_s = 0.0;
        self.phase = Phase::Shown;
    }

    fn finish_streaming(&mut self, progress: &Progress, writer: Option<&mut SaveWriter>) {
        match progress.first_missing {
            None => self.phase = Phase::Warming(WarmUp::default()),
            Some(first) => self.fail(
                &CityProblem::Incomplete {
                    missing: progress.missing,
                    first: first.to_owned(),
                },
                writer,
            ),
        }
    }
}

pub(crate) fn ready(city: Option<Res<NewCity>>) -> bool {
    city.is_none_or(|city| city.shows())
}

/// The city is drawn, under the loading cover or shown: what it carries can be prepared.
pub(super) fn drawn(city: Option<Res<NewCity>>) -> bool {
    city.is_none_or(|city| city.draws())
}

/// The city's own picture is complete: a shader that compiles from now on is not the city's.
pub(super) fn own_picture_complete(city: Option<Res<NewCity>>) -> bool {
    city.is_none_or(|city| city.own_picture_complete())
}

pub(in crate::home) fn stopped(city: Option<Res<NewCity>>) -> bool {
    city.is_some_and(|city| matches!(city.phase, Phase::Failed))
}

pub(in crate::home) fn shows(city: Option<Res<NewCity>>, mode: Option<Res<HomeMode>>) -> bool {
    let (Some(city), Some(mode)) = (city, mode) else {
        return false;
    };
    // A preview alone cannot attest to a playable city for the live walk.
    city.shows() && (*mode != HomeMode::Live || !city.parts.is_empty())
}

pub(in crate::home) fn can_interact(city: Option<Res<NewCity>>, mode: Res<HomeMode>) -> bool {
    match *mode {
        HomeMode::Preview => false,
        HomeMode::RockCity => city.is_none(),
        HomeMode::Live => ready(city),
    }
}

pub(crate) fn awaited(world: &World) -> bool {
    world
        .get_resource::<NewCity>()
        .is_some_and(NewCity::awaited)
}

#[derive(SystemParam)]
pub(crate) struct CityWait<'w> {
    city: Option<Res<'w, NewCity>>,
}

impl CityWait<'_> {
    pub(crate) fn awaited(&self) -> bool {
        self.city.as_deref().is_some_and(NewCity::awaited)
    }
}

pub(in crate::home) fn add_names(app: &mut App) {
    names::add(app);
    hide::add(app);
}

pub(in crate::home) fn add(app: &mut App) {
    if !app.world().contains_resource::<NewCity>() {
        return;
    }
    add_recovery(app);
    app.add_systems(
        First,
        (
            verify_residency,
            discard_slot_loads.run_if(not(ready)),
            stop_failed_home.run_if(failed),
        )
            .chain()
            .after(gt_stream::StreamSystems),
    )
    .add_systems(
        Last,
        (verify_residency, discard_slot_writes.run_if(not(ready)))
            .chain()
            .after(gt_stream::StreamSystems)
            .before(bevy::app::OnAppExitSystems)
            .before(crate::home::driver::DriveSaves),
    )
    .add_systems(Startup, warm_up_camera)
    .add_systems(
        Update,
        begin_checking
            .before(CityUpdate)
            .run_if(in_state(AppState::Loading)),
    )
    .add_systems(Last, report_ready.run_if(in_state(AppState::Home)));
    graphics_memory::add(app);
    add_visit_systems(app);
    if !app.world().contains_resource::<StreamedModels>() {
        install_streaming(app);
    }
    add_streaming_systems(
        app,
        in_state(AppState::Loading).or_else(in_state(AppState::Home)),
    );
}

/// The city over a visit to Home: hidden on leaving, warmed again on coming back.
fn add_visit_systems(app: &mut App) {
    app.add_systems(OnExit(AppState::Home), hide_root)
        .add_systems(OnEnter(AppState::Home), warm_on_return.before(HomeCover));
}

/// gt_stream reports GPU loss in First. Check before state transitions, slot
/// requests and the fixed clock, and again before Last dispatches any writes.
fn verify_residency(
    mut city: ResMut<NewCity>,
    writer: Option<ResMut<SaveWriter>>,
    models: Res<StreamedModels>,
    roots: Query<(), With<CityRoot>>,
    instances: CityInstances,
    mut commands: Commands,
) {
    if !city.draws() {
        return;
    }
    let missing = city
        .parts
        .iter()
        .find(|part| models.scene(part.path).is_none());
    let first = if let Some(part) = missing {
        part.path
    } else if roots.single().is_err() || !instances.complete(city.parts.len()) {
        "city instance"
    } else {
        return;
    };
    city.fail(
        &CityProblem::Incomplete {
            missing: 1,
            first: first.to_owned(),
        },
        writer.map(ResMut::into_inner),
    );
    commands.insert_resource(gt_save::SavesOff);
}

// gt_save consumes slot messages in PreUpdate and OnAppExitSystems even outside Home.
fn discard_slot_loads(loads: Option<ResMut<Messages<gt_save::LoadFrom>>>) {
    if let Some(mut loads) = loads {
        loads.clear();
    }
}

fn discard_slot_writes(writes: Option<ResMut<Messages<gt_save::SaveTo>>>) {
    if let Some(mut writes) = writes {
        writes.clear();
    }
}

fn stop_failed_home(state: Res<State<AppState>>, mut next: ResMut<NextState<AppState>>) {
    if *state.get() != AppState::Loading {
        next.set(AppState::Loading);
    } else {
        next.reset();
    }
}

fn warm_up_camera(mut commands: Commands, look: Res<HomeLook>) {
    let orbit = layout::table_orbit(&look.table);
    commands.spawn((
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            near: crate::camera::STRATEGY_NEAR_M,
            far: crate::camera::FAR_M,
            ..default()
        }),
        Transform::from_translation(orbit.eye().into()).looking_at(orbit.focus.into(), Vec3::Y),
        DespawnOnExit(AppState::Loading),
    ));
}

fn add_recovery(app: &mut App) {
    // Read F12 before the splash and loading cover discard keyboard input.
    app.add_systems(
        First,
        crate::home::agent_quit_outside_match
            .after(bevy::ecs::message::MessageUpdateSystems)
            .after(verify_residency)
            .before(gt_splash::SplashSystems::Skip)
            .run_if(failed),
    )
    .add_systems(Update, show_failure.after(CityUpdate).run_if(failed))
    .add_systems(
        Last,
        report_stopped
            .after(bevy::app::OnAppExitSystems)
            .after(crate::home::saved_games::count_slot_writes)
            .run_if(failed),
    );
}

fn show_failure(
    mut commands: Commands,
    city: Res<NewCity>,
    assets: Res<AssetServer>,
    splash: Query<Entity, With<gt_splash::Splash>>,
    cameras: Query<(), With<Camera>>,
    mut displayed: Local<bool>,
) {
    if cameras.is_empty() {
        commands.spawn(Camera2d);
    }
    if *displayed {
        return;
    }
    *displayed = true;
    commands.insert_resource(gt_save::SavesOff);
    for entity in &splash {
        commands.entity(entity).despawn();
    }
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        GlobalZIndex(i32::MAX),
        BackgroundColor(Color::BLACK),
        children![(
            Text::new(city.failure.clone().expect("failed city has a diagnosis")),
            TextFont::from_font_size(22.).with_font(assets.load("fonts/Inter-Regular.ttf")),
            TextColor(Color::WHITE),
            Node {
                max_width: percent(85),
                ..default()
            },
        )],
    ));
}

fn report_stopped(
    mut exits: MessageReader<AppExit>,
    activity: Res<HomeActivity>,
    mut city: ResMut<NewCity>,
) {
    if city.reported_totals.is_none() && exits.read().next().is_some() {
        let (steps, writes, renames) = activity.totals();
        info!("Home: city stopped steps={steps} writes={writes} renames={renames}");
        city.reported_totals = Some((steps, writes, renames));
    }
}

fn report_ready(
    city: Res<NewCity>,
    mode: Res<HomeMode>,
    look: Res<HomeLook>,
    roots: Query<&Visibility, With<CityRoot>>,
    covers: Query<(), With<HomeCover>>,
    mut reported: Local<bool>,
) {
    let ready = *mode == HomeMode::Live
        && city.shows()
        && look.table.street_grid.is_some()
        && matches!(roots.single(), Ok(Visibility::Visible))
        && covers.is_empty();
    if ready && !*reported {
        info!("Home: new city ready");
    }
    *reported = ready;
}

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct CityUpdate;

/// The game's graphics memory in the log, from the readings `gt_stream` takes: when Home comes
/// into view, when the gardens are fitted, and the most of them at quit. The driver's budget is the
/// one of its first reading, as `gt_stream` shows no later one. Nothing else reads the driver.
mod graphics_memory {
    use bevy::prelude::*;
    use gt_stream::{StreamedModels, VramReading};

    use super::{CityUpdate, NewCity};
    use crate::{AppState, scene::HomeCover};

    /// `gt_stream` reads the driver once a second: a line waits for a reading taken after its
    /// moment.
    const READING_SETTLES_S: f32 = 1.5;
    const MIB: u64 = 1 << 20;
    /// Ends a line that quitting writes before a reading taken after its moment is sure to be in.
    const EARLY_READING: &str = " reading=may-be-before-the-moment";

    /// A moment whose graphics memory goes into the log.
    #[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
    pub(in crate::home::art) enum MemoryMoment {
        HomeShown,
        /// The gardens of the row's `quality` stand, their own meshes and textures taking
        /// `plant_bytes`.
        GardensFitted {
            quality: &'static str,
            plant_bytes: u64,
        },
    }

    impl MemoryMoment {
        fn named(self) -> String {
            match self {
                Self::HomeShown => "home-shown".to_owned(),
                Self::GardensFitted {
                    quality,
                    plant_bytes,
                } => format!(
                    "gardens-fitted quality={quality} plants_mib={}",
                    plant_bytes / MIB
                ),
            }
        }
    }

    /// The lines still to write, and the most memory the driver has reported in use.
    #[derive(Resource, Default)]
    pub(super) struct MemoryLog {
        /// Each with the time from which its reading is fresh.
        due: Vec<(f32, MemoryMoment)>,
        peak: Option<u64>,
        told_silent: bool,
    }

    impl MemoryLog {
        fn note(&mut self, moment: MemoryMoment, now_s: f32) {
            self.due.push((now_s + READING_SETTLES_S, moment));
        }

        /// The lines of the moments whose reading is fresh by `now_s`.
        fn due_lines(
            &mut self,
            usage: Option<u64>,
            first: Option<VramReading>,
            now_s: f32,
        ) -> Vec<String> {
            self.take_lines(usage, first, now_s, now_s)
        }

        /// Writes at `now_s` the lines of the moments whose reading is fresh by `until_s`. One
        /// whose reading is not yet fresh at `now_s` says so.
        fn take_lines(
            &mut self,
            usage: Option<u64>,
            first: Option<VramReading>,
            now_s: f32,
            until_s: f32,
        ) -> Vec<String> {
            self.peak = self.peak.max(usage);
            let taken = |(from_s, _): &(f32, MemoryMoment)| *from_s <= until_s;
            if !self.due.iter().any(taken) {
                return Vec::new();
            }
            let Some(usage) = usage else {
                self.due.retain(|due| !taken(due));
                return self.tell_silence();
            };
            // The budget and the card's size come with the first reading `gt_stream` takes in,
            // which waits until nothing is uploading.
            let Some(first) = first else {
                return Vec::new();
            };
            let (now, later): (Vec<_>, Vec<_>) =
                std::mem::take(&mut self.due).into_iter().partition(taken);
            self.due = later;
            now.into_iter()
                .map(|(from_s, moment)| {
                    let written = line(&moment.named(), "use_mib", usage, first);
                    if from_s <= now_s {
                        written
                    } else {
                        written + EARLY_READING
                    }
                })
                .collect()
        }

        /// What is left to write when the game quits: the lines still waiting, then the peak.
        fn closing_lines(
            &mut self,
            usage: Option<u64>,
            first: Option<VramReading>,
            now_s: f32,
        ) -> Vec<String> {
            let mut lines = self.take_lines(usage, first, now_s, f32::INFINITY);
            match (self.peak, first) {
                (Some(peak), Some(first)) => lines.push(line("quit", "peak_mib", peak, first)),
                (None, _) => lines.extend(self.tell_silence()),
                (Some(_), None) => {}
            }
            lines
        }

        fn tell_silence(&mut self) -> Vec<String> {
            if std::mem::replace(&mut self.told_silent, true) {
                return Vec::new();
            }
            vec!["Home: graphics memory is not reported by the driver".to_owned()]
        }
    }

    fn line(moment: &str, amount: &str, bytes: u64, first: VramReading) -> String {
        format!(
            "Home: graphics memory moment={moment} {amount}={} first_budget_mib={} card_mib={}",
            bytes / MIB,
            first.budget / MIB,
            first.card / MIB
        )
    }

    pub(super) fn add(app: &mut App) {
        app.add_message::<MemoryMoment>()
            .init_resource::<MemoryLog>()
            .add_systems(Update, tell_that_home_shows.after(CityUpdate))
            // A closed window's `AppExit` comes in `Last` too, and no update follows it.
            .add_systems(Last, write_memory_lines.after(bevy::app::OnAppExitSystems));
    }

    /// Notes each time Home comes into view: the city shows and no loading cover is up.
    fn tell_that_home_shows(
        state: Res<State<AppState>>,
        city: Res<NewCity>,
        covers: Query<(), With<HomeCover>>,
        mut told: Local<bool>,
        mut moments: MessageWriter<MemoryMoment>,
    ) {
        let shows = *state.get() == AppState::Home && city.shows() && covers.is_empty();
        if shows && !*told {
            moments.write(MemoryMoment::HomeShown);
        }
        *told = shows;
    }

    fn write_memory_lines(
        mut moments: MessageReader<MemoryMoment>,
        mut exits: MessageReader<AppExit>,
        models: Option<Res<StreamedModels>>,
        time: Res<Time<Real>>,
        mut log: ResMut<MemoryLog>,
    ) {
        let now_s = time.elapsed_secs();
        for &moment in moments.read() {
            log.note(moment, now_s);
        }
        let usage = models.as_ref().and_then(|models| models.driver_usage());
        let first = models.as_ref().and_then(|models| models.first_reading());
        let lines = if exits.read().next().is_some() {
            log.closing_lines(usage, first, now_s)
        } else {
            log.due_lines(usage, first, now_s)
        };
        for line in lines {
            info!("{line}");
        }
    }

    #[cfg(test)]
    mod tests {
        use bevy::{ecs::schedule::SingleThreadedExecutor, state::app::StatesPlugin};

        use super::*;
        use crate::{
            home::{driver::HomeLook, layout::builtin_table, text::HomeText},
            tests::{Scratch, close_the_window_in_last, logged_by},
        };

        const GIB: u64 = 1 << 30;
        const SILENCE: &str = "Home: graphics memory is not reported by the driver";

        fn first() -> Option<VramReading> {
            Some(VramReading {
                budget: 5 * GIB,
                usage: GIB,
                card: 6 * GIB,
            })
        }

        fn noted_home() -> MemoryLog {
            let mut log = MemoryLog::default();
            log.note(MemoryMoment::HomeShown, 10.0);
            log
        }

        #[test]
        fn a_line_waits_for_a_fresh_reading_and_names_use_budget_and_card() {
            let mut log = noted_home();
            assert!(log.due_lines(Some(2 * GIB), first(), 11.0).is_empty());
            assert_eq!(
                log.due_lines(Some(2 * GIB), first(), 11.5),
                [
                    "Home: graphics memory moment=home-shown use_mib=2048 first_budget_mib=5120 \
                     card_mib=6144"
                ]
            );
            assert!(log.due_lines(Some(2 * GIB), first(), 12.0).is_empty());
        }

        #[test]
        fn a_fitted_quality_is_named_with_the_bytes_of_its_plants() {
            let mut log = MemoryLog::default();
            let fitted = MemoryMoment::GardensFitted {
                quality: "ultra",
                plant_bytes: 300 * MIB,
            };
            log.note(fitted, 0.0);
            assert_eq!(
                log.due_lines(Some(3 * GIB), first(), 2.0),
                [
                    "Home: graphics memory moment=gardens-fitted quality=ultra plants_mib=300 \
                     use_mib=3072 first_budget_mib=5120 card_mib=6144"
                ]
            );
        }

        #[test]
        fn a_line_waits_for_the_reading_that_has_the_budget() {
            let mut log = noted_home();
            assert!(log.due_lines(Some(GIB), None, 12.0).is_empty());
            assert_eq!(log.due_lines(Some(GIB), first(), 13.0).len(), 1);
        }

        #[test]
        fn a_driver_that_reports_nothing_is_told_once() {
            let mut log = noted_home();
            assert_eq!(log.due_lines(None, None, 12.0), [SILENCE]);
            log.note(MemoryMoment::HomeShown, 20.0);
            assert!(log.due_lines(None, None, 22.0).is_empty());
            assert!(log.closing_lines(None, None, 22.0).is_empty());
            assert_eq!(noted_home().closing_lines(None, None, 10.2), [SILENCE]);
        }

        #[test]
        fn the_quit_line_has_the_most_use_seen_after_the_lines_still_waiting() {
            let mut log = MemoryLog::default();
            assert!(log.due_lines(Some(4 * GIB), first(), 1.0).is_empty());
            log.note(MemoryMoment::HomeShown, 2.0);
            assert_eq!(
                log.closing_lines(Some(2 * GIB), first(), 3.5),
                [
                    "Home: graphics memory moment=home-shown use_mib=2048 first_budget_mib=5120 \
                     card_mib=6144",
                    "Home: graphics memory moment=quit peak_mib=4096 first_budget_mib=5120 \
                     card_mib=6144",
                ]
            );
        }

        #[test]
        fn a_line_written_at_quit_says_when_its_reading_may_be_older_than_its_moment() {
            for (quit_s, mark) in [(11.4, " reading=may-be-before-the-moment"), (11.5, "")] {
                let lines = noted_home().closing_lines(Some(2 * GIB), first(), quit_s);
                let home_shown = format!(
                    "Home: graphics memory moment=home-shown use_mib=2048 first_budget_mib=5120 \
                     card_mib=6144{mark}"
                );
                assert_eq!(lines.first(), Some(&home_shown), "quit at {quit_s} s");
            }
        }

        /// The city's systems as the game wires them, over a made-up city that is not asked for
        /// in the menu, with the driver's first reading taken in.
        fn city_app_with_a_reading() -> App {
            let mut models = StreamedModels::new(GIB);
            models.note_usage(2 * GIB, 5 * GIB);
            let taken = models.apply_reading(first().expect("a reading"), None, 0.0);
            assert!(taken, "nothing uploads");
            let mut app = App::new();
            app.add_plugins((MinimalPlugins, StatesPlugin))
                .insert_state(AppState::Menu)
                .insert_resource(NewCity::awaiting())
                .insert_resource(HomeLook {
                    table: builtin_table(),
                    text: HomeText::builtin().expect("the built-in text"),
                })
                .insert_resource(models);
            super::super::add(&mut app);
            // The line must come on this thread, where `logged_by` listens.
            app.edit_schedule(Last, |schedule| {
                schedule.set_executor(SingleThreadedExecutor::new());
            });
            app
        }

        #[test]
        fn closing_the_window_writes_the_peak_through_the_citys_own_wiring() {
            let scratch = Scratch::new("city-memory-window-close");
            let mut app = city_app_with_a_reading();
            app.update();

            close_the_window_in_last(&mut app);
            // The app ends after this update.
            let log = logged_by(&scratch, || app.update());

            let quit = "Home: graphics memory moment=quit peak_mib=2048 first_budget_mib=5120 \
                        card_mib=6144";
            assert_eq!(log.matches(quit).count(), 1, "{log}");
        }

        fn noted(app: &mut App) -> usize {
            app.world_mut()
                .resource_mut::<Messages<MemoryMoment>>()
                .drain()
                .count()
        }

        fn enter(app: &mut App, state: AppState) {
            app.world_mut()
                .resource_mut::<NextState<AppState>>()
                .set(state);
            app.update();
        }

        #[test]
        fn home_is_noted_each_time_it_comes_into_view() {
            let mut app = App::new();
            app.add_plugins((MinimalPlugins, StatesPlugin))
                .insert_state(AppState::Home)
                .insert_resource(NewCity::showing())
                .add_message::<MemoryMoment>()
                .add_systems(Update, tell_that_home_shows);
            let cover = app.world_mut().spawn(HomeCover).id();
            app.update();
            assert_eq!(noted(&mut app), 0, "under the loading cover");

            app.world_mut().despawn(cover);
            app.update();
            assert_eq!(noted(&mut app), 1);
            app.update();
            assert_eq!(noted(&mut app), 0, "it stays in view");

            enter(&mut app, AppState::Menu);
            enter(&mut app, AppState::Home);
            assert_eq!(noted(&mut app), 1, "a new visit");
        }
    }
}

/// `gt_stream`, the shaders' backlog and the render error handler that drops streamed parts when
/// the graphics card runs out of memory and goes on: the smallest card is 4 GB, and a load must
/// never end the game.
fn install_streaming(app: &mut App) {
    // gt_stream accepts one state. Keep its GPU ledger active across Loading and Home.
    #[derive(States, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    struct CityStreaming;
    app.init_state::<CityStreaming>()
        .insert_resource(RenderErrorHandler(recover_from_out_of_memory))
        .add_plugins((
            PipelineBacklogPlugin,
            StreamPlugin {
                asset_path: city_asset,
                log_noun: "city part",
                log_nouns: "city parts",
                ..StreamPlugin::new(CityStreaming)
            },
        ));
}

fn add_streaming_systems<Marker>(app: &mut App, in_home: impl SystemCondition<Marker>) {
    app.init_resource::<FirstPictureHold>().add_systems(
        Update,
        (
            limit_the_wait,
            finish_checking,
            ensure_root.run_if(streaming),
            stream_city.run_if(streaming),
            cover_the_wait,
            drop_the_parts.run_if(failed),
            show_the_root,
        )
            .chain()
            .in_set(CityUpdate)
            .after(gt_stream::StreamSystems)
            .before(HomeSystems::Input)
            .run_if(in_home),
    );
}

fn city_asset(path: &'static str) -> AssetPath<'static> {
    AssetPath::from(path).with_source(SOURCE)
}

fn streaming(city: Res<NewCity>) -> bool {
    city.streams()
}

fn failed(city: Res<NewCity>) -> bool {
    matches!(city.phase, Phase::Failed)
}

/// Keep the checked instances resident when the rest of Home is torn down.
/// This also lets us detect loss before a menu choice can reopen a Month.
fn hide_root(mut roots: Query<&mut Visibility, With<CityRoot>>) {
    for mut root in &mut roots {
        *root = Visibility::Hidden;
    }
}

fn warm_on_return(mut city: ResMut<NewCity>, roots: Query<&Visibility, With<CityRoot>>) {
    city.held_this_visit = false;
    if city.shows() && matches!(roots.single(), Ok(Visibility::Hidden)) {
        city.phase = Phase::Warming(WarmUp::default());
    }
}

/// Fails the city when the view has waited for it too long.
fn limit_the_wait(
    mut city: ResMut<NewCity>,
    time: Res<Time<Real>>,
    writer: Option<ResMut<SaveWriter>>,
    models: Res<StreamedModels>,
    instances: CityInstances,
    server: Option<Res<AssetServer>>,
    materials: Option<Res<Assets<StandardMaterial>>>,
) {
    if city.awaited() && !matches!(city.phase, Phase::Failed) {
        if city.waited_s + time.delta_secs() >= WAIT_LIMIT_S && !city.own_picture_complete() {
            instances.log_wait(&city.parts, &models);
            if let (Some(server), Some(materials)) = (server, materials) {
                log_pending_assets(&city.parts, &server, &materials);
            }
        }
        city.wait(time.delta_secs(), writer.map(ResMut::into_inner));
    }
}

/// Match Bevy's dependency warnings to paths without retaining any extra handles.
fn log_pending_assets(parts: &[Part], server: &AssetServer, materials: &Assets<StandardMaterial>) {
    use bevy::asset::VisitAssetDependencies;

    for part in parts {
        let path = city_asset(part.path);
        for id in server.get_path_ids(path.clone()) {
            if !server.is_loaded_with_dependencies(id) {
                warn!("City pending {path} {id} {:?}", server.get_load_states(id));
            }
        }
    }
    for (id, material) in materials.iter() {
        if let Some(path) = server.get_path(id)
            && !server.is_loaded_with_dependencies(id)
        {
            warn!("City pending material {path} {}", id.untyped());
            material.visit_dependencies(&mut |dep| {
                if !server.is_loaded_with_dependencies(dep) {
                    warn!("City pending dependency {dep} {:?}", server.get_path(dep));
                }
            });
        }
    }
}

/// A Home loading cover itself. The splash also carries `HomeCover`, but it fades on its own
/// clock and is no cover to warm the city under (the same test as the splash's `home_ready`).
type HomeLoadingCover = (With<Cover>, With<HomeCover>);

/// The splash covers initial loading. On return, cover Home until the view is warm.
fn cover_the_wait(
    mut commands: Commands,
    city: Res<NewCity>,
    state: Option<Res<State<AppState>>>,
    covers: Query<(), HomeLoadingCover>,
) {
    if state.is_some_and(|state| *state.get() == AppState::Loading) {
        return;
    }
    if city.awaited() && covers.is_empty() {
        commands.queue(HomeCover::raise);
    }
}

/// A city that failed leaves nothing of itself in the scene. Its parts stay pinned in the
/// streaming ledger, which has no way back yet (a gap in the template).
fn drop_the_parts(mut commands: Commands, standing: Query<Entity, With<PartNumber>>) {
    for part in &standing {
        commands.entity(part).despawn();
    }
}

fn begin_checking(mut city: ResMut<NewCity>, writer: Option<ResMut<SaveWriter>>) {
    if !matches!(city.phase, Phase::Idle) {
        return;
    }
    match city.folder.clone() {
        Ok(folder) => {
            let art = city.art;
            let check = AsyncComputeTaskPool::get()
                .spawn(async move { files::check_for_streaming(&folder, art) });
            city.phase = Phase::Checking(check);
        }
        Err(problem) => city.fail(&problem, writer.map(ResMut::into_inner)),
    }
}

/// How the city's maps are sampled: glTF's repeat in U and V over Bevy's default, filtered
/// anisotropically.
pub(super) fn map_sampler(mut sampler: ImageSamplerDescriptor) -> ImageSamplerDescriptor {
    sampler.address_mode_u = ImageAddressMode::Repeat;
    sampler.address_mode_v = ImageAddressMode::Repeat;
    sampler.set_anisotropic_filter(MAP_ANISOTROPY);
    sampler
}

/// The shared maps have no explicit samplers on their material bindings. gt_stream holds images
/// back until it schedules the upload.
fn configure_map(
    settings: &mut ImageLoaderSettings,
    is_srgb: bool,
    sampler: ImageSamplerDescriptor,
) {
    settings.sampler = ImageSampler::Descriptor(map_sampler(sampler));
    settings.is_srgb = is_srgb;
    settings.asset_usage = RenderAssetUsages::MAIN_WORLD;
}

/// Whether the graphics card can read every one of these maps. A card nothing is known of
/// cannot read compressed ones.
fn card_reads(maps: &[SharedMap], card: Option<&CompressedImageFormatSupport>) -> bool {
    let reads_bc = card.is_some_and(|card| card.0.contains(CompressedImageFormats::BC));
    reads_bc || maps.iter().all(|map| map.format == MapFormat::Png)
}

fn finish_checking(
    mut city: ResMut<NewCity>,
    mut models: ResMut<StreamedModels>,
    writer: Option<ResMut<SaveWriter>>,
    server: Option<Res<AssetServer>>,
    sampler: Option<Res<DefaultGltfImageSampler>>,
    card: Option<Res<CompressedImageFormatSupport>>,
) {
    if matches!(city.phase, Phase::Maps(_)) {
        let server = server.expect("the shared maps were requested from this server");
        city.wait_for_maps(&mut models, writer.map(ResMut::into_inner), |id| {
            server.load_state(id)
        });
        return;
    }
    let finished = match &mut city.phase {
        Phase::Checking(check) => block_on(poll_once(check)),
        _ => None,
    };
    match finished {
        Some(Ok(checked)) if !card_reads(&checked.maps, card.as_deref()) => city.fail(
            &CityProblem::NoBlockCompression,
            writer.map(ResMut::into_inner),
        ),
        Some(Ok(checked)) if checked.maps.is_empty() => {
            city.start_streaming(checked.parts, &mut models)
        }
        Some(Ok(checked)) => {
            let server = server.expect("city maps need the asset server");
            let sampler = sampler.map_or_else(ImageSamplerDescriptor::linear, |s| s.get());
            city.shared_maps = checked
                .maps
                .into_iter()
                .map(|map| {
                    let path = AssetPath::from_path_buf(map.path.into()).with_source(SOURCE);
                    let sampler = sampler.clone();
                    server
                        .load_builder()
                        .with_settings(move |settings| {
                            configure_map(settings, map.is_srgb, sampler.clone())
                        })
                        .load(path)
                })
                .collect();
            city.phase = Phase::Maps(checked.parts);
        }
        Some(Err(problem)) => city.fail(&problem, writer.map(ResMut::into_inner)),
        None => {}
    }
}

/// The city's root: the city hangs from it at the root height, with no turning or scaling.
#[derive(Component)]
pub(super) struct CityRoot;

/// Which of the city's parts a spawned module is.
#[derive(Component)]
struct PartNumber(usize);

/// The placement's name of a city module: on every part, and on what draws in a part's place.
#[derive(Component, Clone)]
pub(in crate::home) struct CityModule(pub(in crate::home) String);

/// The SHA-256 of a resident part's file.
#[derive(Component)]
pub(in crate::home) struct ModuleDigest(pub(in crate::home) String);

/// Draws in the place of a part the gardens hide, and must still show these flowering covers.
#[derive(Component)]
pub(in crate::home) struct GardenReplacement {
    pub(in crate::home) keep_covers: Vec<String>,
}

/// On a part the gardens hide: the visibility it had. While it is there nothing else may write the
/// part's `Visibility`: the gardens give this one back, which would undo that write, and a part
/// shown meanwhile would stand beside what replaced it.
#[derive(Component)]
pub(in crate::home) struct HiddenByGardens {
    pub(in crate::home) had: Visibility,
}

fn ensure_root(mut commands: Commands, look: Res<HomeLook>, roots: Query<(), With<CityRoot>>) {
    if roots.is_empty() {
        commands.spawn((
            CityRoot,
            Transform::from_xyz(0.0, look.table.root_height_m(), 0.0),
            Visibility::Hidden,
        ));
    }
}

/// A resident handle can precede the scene it describes by several frames.
#[derive(SystemParam)]
struct CityInstances<'w, 's> {
    spawner: Option<Res<'w, WorldInstanceSpawner>>,
    roots:
        Query<'w, 's, (&'static PartNumber, Option<&'static WorldInstance>), With<WorldAssetRoot>>,
}

impl CityInstances<'_, '_> {
    fn complete(&self, count: usize) -> bool {
        if self.roots.iter().len() != count {
            return false;
        }
        let Some(spawner) = &self.spawner else {
            // Headless fixtures insert model handles without a world spawner.
            return cfg!(test);
        };
        self.roots
            .iter()
            .all(|(_, instance)| instance.is_some_and(|id| spawner.instance_is_ready(**id)))
    }

    fn log_wait(&self, parts: &[Part], models: &StreamedModels) {
        let mut ready = vec![false; parts.len()];
        for (number, instance) in &self.roots {
            if let Some(slot) = ready.get_mut(number.0) {
                *slot = self.spawner.as_ref().is_some_and(|spawner| {
                    instance.is_some_and(|id| spawner.instance_is_ready(**id))
                });
            }
        }
        let mut missing = Vec::new();
        let mut unready = Vec::new();
        for (part, ready) in parts.iter().zip(ready) {
            if models.scene(part.path).is_none() {
                missing.push(&part.id);
            } else if !ready {
                unready.push(&part.id);
            }
        }
        let source = if models.first_reading().is_some() {
            "driver"
        } else {
            "fixed"
        };
        warn!(
            "City stream timeout: settled={} used={} resident={} budget={} source={source} driver_usage={:?} missing={missing:?} unready={unready:?}",
            models.settled(),
            models.used(),
            models.resident_bytes(),
            models.budget(),
            models.driver_usage(),
        );
    }
}

/// Place each resident part once. After warm-up starts, loss is terminal.
fn stream_city(
    mut commands: Commands,
    mut city: ResMut<NewCity>,
    writer: Option<ResMut<SaveWriter>>,
    frame: FrameReadings,
    instances: CityInstances,
    roots: Query<Entity, With<CityRoot>>,
    standing: Query<(Entity, &PartNumber)>,
) {
    let FrameReadings {
        models,
        backlog,
        stranded,
        time,
        flow: water,
        hold,
        covers,
    } = frame;
    let Ok(root) = roots.single() else {
        return;
    };
    let mut standing_at = vec![None; city.parts.len()];
    for (entity, number) in &standing {
        standing_at[number.0] = Some(entity);
    }
    let mut missing = 0;
    let mut first_missing = None;
    for (index, part) in city.parts.iter().enumerate() {
        match (models.scene(part.path), standing_at[index]) {
            (Some(_), None) if city.draws() => {
                missing += 1;
                first_missing = first_missing.or(Some(part.path));
            }
            (Some(scene), None) => {
                let mut placed = commands.spawn((
                    ChildOf(root),
                    PartNumber(index),
                    CityModule(part.id.clone()),
                    WorldAssetRoot(scene),
                    Transform::from_translation(part.translation),
                ));
                if let Some(digest) = city.digests.get(&part.id) {
                    placed.insert(ModuleDigest(digest.clone()));
                }
            }
            (Some(_), Some(_)) => {}
            (None, taken) => {
                missing += 1;
                first_missing = first_missing.or(Some(part.path));
                if let Some(entity) = taken {
                    commands.entity(entity).despawn();
                }
            }
        }
    }
    let settled = models.settled() && (missing > 0 || instances.complete(city.parts.len()));
    let flow = city.flow_progress(&water);
    let waiting = backlog.pending();
    city.advance(
        &Progress {
            missing,
            first_missing,
            settled,
            pipelines_waiting: stranded
                .map_or(waiting, |stranded| stranded.still_compiling(waiting)),
            flow,
            held: hold.0 && !covers.is_empty(),
            delta_s: time.delta_secs(),
        },
        writer.map(ResMut::into_inner),
    );
}

/// What this frame says about the parts, the shaders, the water, the first picture and the clock.
#[derive(SystemParam)]
struct FrameReadings<'w, 's> {
    models: Res<'w, StreamedModels>,
    backlog: Res<'w, PipelineBacklog>,
    stranded: Option<Res<'w, StrandedPipelines>>,
    time: Res<'w, Time<Real>>,
    flow: FlowReadings<'w, 's>,
    hold: Res<'w, FirstPictureHold>,
    covers: Query<'w, 's, (), HomeLoadingCover>,
}

fn show_the_root(city: Res<NewCity>, mut roots: Query<&mut Visibility, With<CityRoot>>) {
    let visibility = if city.draws() {
        Visibility::Visible
    } else {
        Visibility::Hidden
    };
    for mut root in &mut roots {
        root.set_if_neq(visibility);
    }
}

/// A city for the gardens' tests: the made-up city, streaming under the city's own systems.
#[cfg(test)]
pub(super) mod stand_in {
    use super::*;
    use crate::home::{layout::builtin_table, text::HomeText};

    /// Streams the made-up city written into `folder`, with every part's scene on the card.
    pub(in crate::home::art) fn stream_into(app: &mut App, folder: &Path) {
        files::fixtures::write_city(folder);
        let parts = files::check_fixture(folder).expect("the made-up city");
        let scene = app
            .world_mut()
            .resource_mut::<Assets<WorldAsset>>()
            .add(WorldAsset::new(World::new()));
        let mut city = NewCity::fixture(Ok(folder.to_owned()));
        let mut models = StreamedModels::new(1 << 30);
        city.start_streaming(parts, &mut models);
        for part in &city.parts {
            models.insert_resident(part.path, scene.clone());
        }
        app.insert_resource(city)
            .insert_resource(models)
            .init_resource::<PipelineBacklog>()
            .insert_resource(HomeLook {
                table: builtin_table(),
                text: HomeText::builtin().expect("the home text"),
            });
        add_visit_systems(app);
        add_streaming_systems(app, in_state(AppState::Home));
    }
}

/// Here and not in `tests`: what the gardens rely on to know the city they were fitted to.
#[cfg(test)]
mod digest_tests {
    use super::*;
    use crate::{
        home::{layout::builtin_table, tests::run, text::HomeText},
        tests::Scratch,
    };

    #[test]
    fn every_streamed_module_carries_the_digest_of_its_file() {
        let scratch = Scratch::new("city-digests");
        files::fixtures::write_city(&scratch.0);
        let parts = files::check_fixture(&scratch.0).expect("the made-up city");
        let expected: BTreeMap<String, String> = parts
            .iter()
            .map(|part| (part.id.clone(), part.sha256.clone()))
            .collect();

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(HomeMode::RockCity)
            .insert_resource(HomeLook {
                table: builtin_table(),
                text: HomeText::builtin().expect("the home text"),
            })
            .insert_resource(PipelineBacklog::default())
            .insert_resource(StreamedModels::new(1 << 30));
        let mut city = NewCity::fixture(Ok(scratch.0.clone()));
        let mut models = app.world_mut().resource_mut::<StreamedModels>();
        city.start_streaming(parts, &mut models);
        for part in &city.parts {
            models.insert_resident(part.path, Handle::default());
        }
        app.insert_resource(city);
        add_streaming_systems(&mut app, || true);
        run(&mut app, 2);

        let world = app.world_mut();
        let carried: BTreeMap<String, String> = world
            .query::<(&CityModule, &ModuleDigest)>()
            .iter(world)
            .map(|(module, digest)| (module.0.clone(), digest.0.clone()))
            .collect();
        assert_eq!(carried, expected);
    }
}
