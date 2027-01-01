//! Rock City is required for every Home view. Validate the layout before wiring
//! Home, hash the full release off-thread, then stream and warm it in Loading.
//! A failure is terminal for this launch, including loss of a resident part.
//!
//! `gt_stream` names a model by a static path, leaked once per part per launch.
//! The city has its own asset source outside Bevy's default assets folder.

mod files;
mod graphics_memory;
mod hide;
mod maps;
mod names;
#[cfg(test)]
mod tests;

pub(super) use self::graphics_memory::MemoryMoment;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use bevy::{
    asset::{
        AssetPath, LoadState, RenderAssetUsages,
        io::{AssetSourceBuilder, AssetSourceId, file::FileAssetReader},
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

use self::files::{Bounds, CityPart, MapFormat, SharedMap};
pub(super) use self::files::{CityProblem, check_folder, check_payload, read_json};
pub(in crate::home) use self::hide::LiveLabel;
pub(in crate::home) use self::maps::city_mesh_format;
// For the agent playtest's walk systems in `home::input`, outside `art`.
pub(in crate::home) use super::water::toggle_water_for_timing;
use super::water::{FlowProgress, FlowReadings, SHADER_PATH as FLOW_SHADER};
use crate::{
    AppState,
    args::Flags,
    graphics::{CityMapBatch, StartupGraphics},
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

/// RC-09 v2 R8, compressed: release 2c4e6706 with the RC-12 and RC-14 repair, one skin on the
/// south stair's treads and risers, the R4b round (surfaces that touched, planted garden cells),
/// the R4c round (RC-32 gatehouse bays, dark holes, shrub colour), the R5a repairs of touching
/// surfaces, the R6 round (LOOK-02: stray paving on the slopes painted as rock again, an unneeded
/// strip of paving taken away), the R7 round (materials marked where rock meets paving, so the
/// border blends softly, and the island rift's colour as the shared map `bank-rock`), the R8 round
/// (two new engine halls after the artwork, with their own stone and metal maps, repaired paving
/// and rims, new beds, ramps in the far stairs) and its own placement, register, table and floor.
/// The water is R7's. Its maps and images are KTX2 with every mip level. 191 parts, the measured
/// west arcade and the flowing water. Its register names every part file by the file's own
/// measured size and digest.
/// R8e1 is R8's city, part for part at the same places, in the owner's new stone: worn joints with
/// depth, one warm tone from the Weigh House to the canal, moss in the joints, irregular rock left
/// as rock, the grain's maps, the real waterfall's maps, and the four largest parts cut into 64 m
/// cells. Its table and floor are R8's, its gardens are its own.
/// R9 is R8e1 with tall windows and lit rooms behind them (the part `tall-windows`), 31 copper
/// barrel roofs (`barrel-roofs`) and 87 stair lanterns (`stair-lanterns`), so 194 parts, and with
/// its own island, quays, table and gardens. The floor and the water are R8e1's.
/// R10 is R9 with the great stair's three flights in steps and railings of their own
/// (`flight-steps`), the halls' two big wheels in three levels each and 264 lamps on streets,
/// bridges and houses (`city-lamps`), so 196 parts. Its ground and groves are cut into 64 m
/// cells. The table, the floor, the water and the quays are R9's.
/// R11 is R10 with 27 domes on the houses (`house-domes`), railings on the ramp and the Weigh
/// House's stairs (`stair-rails`), those stairs in steps of their own (`short-steps`) and RC-32's
/// roof garden (`roof-garden`), so 200 parts. The sphere's sun, planets and moon turn as parts of
/// their own, and the far kerb strips lie as high as the near stones. Its table is its own. The
/// floor, the water and the quays are R9's.
/// R12 is R11 with new doors and windows in the houses and halls and lamps beside the doors
/// (`great-doors`), copper domes on the small towers (`tower-domes`), so 202 parts, a new front
/// and top of the Weigh House with banners, a wall of rock in the west garden (`rc-03`), nineteen
/// new bays in the north arcades and a compass on the roof of the Compass Vault. Its table is its
/// own. The floor, the water and the quays are R9's.
/// R13 is R12 with the rock and the ground of both big gardens mended, and with the lit hall
/// behind the glass of the Weigh House's three gates. Its table and its floor are its own.
/// R14 is R13 with the bare ground of the west garden's yard, the boulder at the west house's door
/// and leftover shards of old rock mended in stone. The table, the floor, the water and the maps
/// are R13's.
/// R15 is R14 with the torn blades of rock beside the ways taken away or covered, three stairs in the
/// west side's banks (`garden-stairs`), and benches, tables, gazebos and play pieces
/// (`people-places`), so 205 parts. Its maps, table and floor are its own. The water and the
/// quays are R9's.
/// R16 is R15 with the small compass and its needle on the roof beside the Compass Vault (rc-42). Its
/// maps and table are its own, the floor, the water and the island are R15's.
/// R17 is R16's city, file for file, with lighter close beds of soil and moss in the gardens beside
/// it, so every pin there is R16's and the folder's name alone tells the two apart.
/// R18 is R17 with soft seams where paving meets rock: the island is cut along them, and their
/// stones stand in a part of their own (`island-seams`), so 206 parts. The maps, the table, the
/// floor, the water and the quays are R17's.
/// R19 moves one bench to the river and two to the rock beside the west pond's oak. The stone
/// around them and the walking ground change. The floor, table, maps and water still match R18.
/// R20 lowers the raised earth strips and thin ridges beside the paving and closes the gaps in the
/// ground. One house's foot in the table is 0.1 city units lower. The floor, maps and water still match R19.
/// R21 lowers five paving and rock ridges, fits four garden edges into the banks and moves
/// one elder with its ledge. The floor, table, maps and water still match R20.
/// R22 adds the stair to door 021 and repairs the Orchard Court planter and rock strips.
/// RC31's lower edge now meets the stair. Its picking bounds follow the new stone.
/// Street heights, water, maps and quays still match R21.
/// R23 fits the west lodge bank to the paving and closes the opening beyond door 021.
/// Only RC69's north picking bound moves. Water, heights, plants and the surveyor stay the same.
/// R24 backs the flowers by door 021 and seals the pond joint and the return at the lodge.
/// The layout, water, heights, plants and surveyor are unchanged from the lodge build.
/// R25 pairs the opening house doors with the new rooms, restores the arcade paths and
/// widens the two sides of the central stair. New walking cells enable the moving lift.
/// Playground hinges, garden placements and the picking table follow the new geometry.
/// R26 puts the great stair's railing on the side flights and the east flight, its hand rail
/// one real metre over the steps. At the two turns of the east flight it runs on level, 0.84 m over
/// the step of who stands 0.4 m from it (owner, 31/12/2026: "keep the smooth rail"). The two
/// railings outward from the great stair's lowest lanterns are gone (owner, the same day: "remove
/// those railings").
/// Streets, heights, water, maps and plants still match R25.
/// R27 adds six of the square's benches beside narrow ways, and the side stairs' low walls end inside
/// the four lantern pillars. The two lantern towers have a door, a stair and a terrace one can walk on,
/// and their boxes in the table are as wide as the terraces. Streets, heights, water, maps and plants
/// still match R26.
/// R28 closes the stone inside both lantern towers, so that neither sky nor water shows through a wall
/// one looks at from the stair. Only their near models and the walking ground differ from R27.
pub(in crate::home) const INSTALLED: CityRelease<'static> = CityRelease {
    folder_in_data: "release-2c4e6706-r28/city",
    art: ArtPins {
        register: "release-2c4e6706/parts.json",
        placement_pin: "e5d731cda8dfb542b1aca4b915b3b2b5adb6be5b458c88729a79d6fd21c988ad",
        register_pin: "b86004561800a8bf5724386ad824cf4857dc29b68daffe5c89184ac7cb0db0e0",
        water: Some(FilePin {
            bytes: 3_572_996,
            sha256: "b53ec23f5cddd928287531b49105078986f0e50498c590264f275a09912cbd58",
        }),
    },
    table_pin: "b7ed8b36a357cd8e61919cf8dfb7f7fe5c18997f6d47b19f21cd040cccb63897",
    heights_pin: "1b5e3fdea936c623485240fb6973a595d76c8be1ae92638020a0d7191307c30b",
};

/// The release the game checks and shows.
const INSTALLED_ART: &ArtPins<'static> = &INSTALLED.art;

impl CityRelease<'_> {
    /// The release alone, such as `release-2c4e6706-r22`.
    fn name(&self) -> &str {
        self.folder_in_data
            .split_once('/')
            .map_or(self.folder_in_data, |(name, _)| name)
    }
}

/// The asset source the city's files load from.
pub(super) const SOURCE: &str = "city";
/// The asset source the gardens release's files load from, rooted at its folder.
pub(super) const GARDENS_SOURCE: &str = "gardens";
/// The gardens release's folder beside the city folder.
pub(super) const GARDENS_FOLDER: &str = "gardens";
/// The asset source the greenhouse's files load from, rooted at its folder.
pub(super) const GREENHOUSE_SOURCE: &str = "greenhouse";
/// The greenhouse's folder beside the city folder.
const GREENHOUSE_FOLDER: &str = "greenhouse";
/// The folder beside the city folder with what the walk on foot needs.
const WALK_FOLDER: &str = "walk";
/// The log line a walk waits for.
const SHOWN_LINE: &str = "New Rock City shown";
/// Cap the time credited to optional material retries when a frame is suspended.
const MOST_WAIT_PER_FRAME_S: f32 = 0.1;
/// How long the optional material effects may retry a shader before falling back to
/// their plain material. Loading the required city and its water has no deadline.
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

/// Registers the city's folder, and the gardens' and the greenhouse's beside it, as asset sources.
/// It must run before `DefaultPlugins`, which build the sources once. Without the city folder there
/// is no source and no new city.
pub(in crate::home) fn register_source(app: &mut App) {
    let location = CityLocation::discover();
    if let Ok(folder) = &location.art {
        register_folder(app, SOURCE, folder.clone());
        register_folder(app, GARDENS_SOURCE, gardens_folder(folder));
        register_folder(app, GREENHOUSE_SOURCE, greenhouse_folder(folder));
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

/// The greenhouse's folder, which stands beside the city folder.
pub(super) fn greenhouse_folder(city: &Path) -> PathBuf {
    city.with_file_name(GREENHOUSE_FOLDER)
}

/// The folder of the walk on foot that came with this launch's city, whether it is there or not.
pub(in crate::home) fn walk_folder() -> Option<PathBuf> {
    folder_of_this_launch()
        .ok()
        .map(|city| city.with_file_name(WALK_FOLDER))
}

/// The SHA-256 of the installed city's part register, which names the city a release fits.
pub(in crate::home) const fn installed_register_digest() -> &'static str {
    INSTALLED.art.register_pin
}

/// The SHA-256 of the installed city's flowing water, which its register does not name. Empty for
/// a release without water: what is made of a city names its water, so nothing fits that one.
pub(in crate::home) const fn installed_flow_digest() -> &'static str {
    match INSTALLED.art.water {
        Some(water) => water.sha256,
        None => "",
    }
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
            if flags.agent_playtest {
                app.add_systems(Update, report_stalled_load.after(CityUpdate));
            }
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
    Checking {
        task: Task<Result<files::CheckedCity, CityProblem>>,
        checks: Arc<files::FileChecks>,
    },
    /// Keep the checked parts back until every shared image is loaded.
    Maps(PendingMaps),
    /// The parts are loading and landing on the graphics card.
    Streaming,
    /// Draw under the splash or Home cover until shaders are quiet.
    Warming(WarmUp),
    /// The city is ready but the gardens still have work under Home's cover.
    Holding,
    Shown,
    /// Terminal until restart.
    Failed,
}

/// The handles before `first` have already been trimmed. Keep them alive for the
/// GLBs, but poll only the current batch while the rest wait for space in RAM.
#[derive(Default)]
struct PendingMaps {
    parts: Vec<CityPart>,
    remaining: std::vec::IntoIter<SharedMap>,
    first: usize,
    batch: usize,
    savings: maps::Savings,
}

impl PendingMaps {
    fn request_batch(
        &mut self,
        handles: &mut Vec<Handle<Image>>,
        request: impl FnMut(SharedMap) -> Handle<Image>,
    ) {
        self.first = handles.len();
        handles.extend(self.remaining.by_ref().take(self.batch.max(1)).map(request));
    }
}

/// One module of the city, ready to place.
struct Part {
    id: String,
    path: &'static str,
    translation: Vec3,
    bounds: Bounds,
}

/// What the player can see while Home is still covered. Counts are work completed,
/// except for the shader queue, which can grow as new materials arrive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LoadingStep {
    Starting,
    Validating(usize, usize),
    Textures(usize, usize),
    CityParts(usize, usize),
    Assembling,
    Water,
    Shaders(usize),
    OpeningHome,
    CheckingGardens,
    Gardens,
    PlantSurfaces(usize, usize),
    GardenShaders(usize),
    FirstFrame,
}

#[cfg(test)]
impl Phase {
    fn name(&self) -> &'static str {
        match self {
            Self::Idle => "waiting to start",
            Self::Checking { .. } => "checking the files",
            Self::Maps(_) => "loading the shared maps",
            Self::Streaming => "loading the parts",
            Self::Warming(_) => "warming up the shaders",
            Self::Holding => "waiting for the rest of the first picture",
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
    /// Whether the log says that this release loaded. A return to Home warms it up again.
    reported_loaded: bool,
    parts: Vec<Part>,
    /// The SHA-256 of each checked part's file, by the part's name.
    digests: BTreeMap<String, String>,
    /// Some GLBs declare maps that no material binds. Their loader drops those temporary
    /// handles before another GLB necessarily asks for the same path.
    shared_maps: Vec<Handle<Image>>,
    /// Updated in the same pass that counts the textures, models and pending shaders.
    loading: LoadingStep,
    /// Prepare the first picture at most once per visit, even while the cover is lifting.
    held_this_visit: bool,
}

/// What one frame learned of the streaming.
struct Progress {
    missing: usize,
    first_missing: Option<&'static str>,
    /// `has_what_it_streams`, which is also true after a failure or a part that did not fit, and
    /// every part there is placed.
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

/// Abandoned optional materials can leave permanent entries in Bevy's pipeline queue.
/// The final image must use the same exemption as the city that it covers.
pub(crate) fn stranded_pipelines(world: &World) -> usize {
    if world.get_resource::<State<AppState>>().map(State::get) != Some(&AppState::Home) {
        return 0;
    }
    world.get_resource::<StrandedPipelines>().map_or(0, |p| p.0)
}

#[derive(SystemParam)]
pub(super) struct CityShaders<'w> {
    backlog: Option<Res<'w, PipelineBacklog>>,
    stranded: Option<Res<'w, StrandedPipelines>>,
}

impl CityShaders<'_> {
    pub(super) fn pending(&self) -> usize {
        let waiting = self.backlog.as_deref().map_or(0, PipelineBacklog::pending);
        self.stranded
            .as_ref()
            .map_or(waiting, |s| s.still_compiling(waiting))
    }
}

/// Set while someone still has something to put into Home's first picture. The city, drawn under
/// the loading cover, waits for it to be ready or explicitly refused.
#[derive(Resource, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct FirstPictureHold(pub(super) bool);

/// On a mesh Home's loading cover does not wait for: its owner holds the city through
/// `FirstPictureHold` instead.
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
            reported_loaded: false,
            parts: Vec::new(),
            digests: BTreeMap::new(),
            shared_maps: Vec::new(),
            loading: LoadingStep::Starting,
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

    /// The box in the world round every part where the checked placement has it, for a city root
    /// at `root`. None until the parts are known.
    pub(in crate::home) fn box_round_its_parts(&self, root: Vec3) -> Option<bevy::shape::Aabb3d> {
        self.parts
            .iter()
            .map(|part| bevy::shape::Aabb3d {
                min: (root + Vec3::from(part.bounds.min)).into(),
                max: (root + Vec3::from(part.bounds.max)).into(),
            })
            .reduce(|round, part| bevy::shape::BoundingVolume::merge(&round, &part))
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
            Phase::Warming(_) | Phase::Holding | Phase::Shown
        )
    }

    /// Whether everything asked of the card is there. The city warms up only with all its parts on
    /// the card, so what still loads then is not the city's (the greenhouse) and must not fail it.
    fn has_what_it_streams(&self, models: &StreamedModels) -> bool {
        matches!(self.phase, Phase::Warming(_)) || models.settled()
    }

    /// Every part, shader and sheet of water of the city's own is ready.
    fn own_picture_complete(&self) -> bool {
        matches!(self.phase, Phase::Holding | Phase::Shown)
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

    fn loading_step(&self) -> Option<LoadingStep> {
        Some(match &self.phase {
            Phase::Idle => LoadingStep::Starting,
            Phase::Checking { checks, .. } => {
                let (done, total) = checks.progress();
                LoadingStep::Validating(done, total)
            }
            Phase::Maps(_) | Phase::Streaming | Phase::Warming(_) => self.loading,
            Phase::Holding => LoadingStep::Gardens,
            Phase::Shown => LoadingStep::FirstFrame,
            Phase::Failed => return None,
        })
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
            CityProblem::Incomplete { .. } => "residency",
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
        info!("City release {}: not loaded", INSTALLED.name());
        warn!("Home: city unavailable reason={reason}");
        warn!("{message}");
        self.failure = Some(message);
        self.phase = Phase::Failed;
    }

    fn begin_maps(
        &mut self,
        checked: files::CheckedCity,
        batch: usize,
        request: impl FnMut(SharedMap) -> Handle<Image>,
    ) {
        self.loading = LoadingStep::Textures(0, checked.maps.len());
        let mut pending = PendingMaps {
            parts: checked.parts,
            remaining: checked.maps.into_iter(),
            batch,
            ..default()
        };
        self.shared_maps.clear();
        pending.request_batch(&mut self.shared_maps, request);
        self.phase = Phase::Maps(pending);
    }

    fn wait_for_maps(
        &mut self,
        models: &mut StreamedModels,
        writer: Option<&mut SaveWriter>,
        state: impl Fn(AssetId<Image>) -> LoadState,
        prepare: impl FnOnce(&[Handle<Image>], &mut maps::Savings),
        request: impl FnMut(SharedMap) -> Handle<Image>,
    ) {
        let Phase::Maps(pending) = &mut self.phase else {
            return;
        };
        let batch = &self.shared_maps[pending.first..];
        let mut loaded = pending.first;
        for handle in batch {
            match state(handle.id()) {
                LoadState::Loaded => loaded += 1,
                LoadState::Loading | LoadState::NotLoaded => {}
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
        self.loading =
            LoadingStep::Textures(loaded, self.shared_maps.len() + pending.remaining.len());
        if loaded != self.shared_maps.len() {
            return;
        }
        // Still MAIN_WORLD images. Drop unneeded mips before loading any more.
        prepare(batch, &mut pending.savings);
        if pending.remaining.len() > 0 {
            pending.request_batch(&mut self.shared_maps, request);
            return;
        }
        pending.savings.report();
        let parts = std::mem::take(&mut pending.parts);
        self.start_streaming(parts, models);
    }

    /// Takes the checked parts, tells `gt_stream` each file's size and pins them all, so the
    /// whole city loads first and none leaves for another model. A pin does not hold a part
    /// when the budget falls: `want_the_drawn_parts` does.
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
        self.loading = LoadingStep::CityParts(0, self.parts.len());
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
        if let Some(problem) = Self::flow_problem(&progress.flow) {
            self.fail(&problem, writer);
            return;
        }
        self.loading = if progress.missing > 0 {
            LoadingStep::CityParts(
                self.parts.len().saturating_sub(progress.missing),
                self.parts.len(),
            )
        } else if !progress.settled {
            LoadingStep::Assembling
        } else if !progress.flow.settled() {
            LoadingStep::Water
        } else {
            LoadingStep::Shaders(progress.pipelines_waiting)
        };
        match self.phase {
            Phase::Warming(_) | Phase::Holding | Phase::Shown if progress.missing > 0 => {
                self.fail(
                    &CityProblem::Incomplete {
                        missing: progress.missing,
                        first: progress.first_missing.unwrap_or("city root").to_owned(),
                    },
                    writer,
                );
            }
            Phase::Warming(_) => self.warm_up(progress),
            Phase::Holding if !progress.held && progress.quiet() => self.show(),
            // Shown before Home was entered, as under the splash: Home's cover can still wait.
            Phase::Shown if progress.held && !self.held_this_visit => {
                self.hold();
            }
            Phase::Streaming if progress.settled => {
                self.finish_streaming(progress, writer);
            }
            _ => {}
        }
    }

    /// A queued shader import is still loading. Only an actual error stops the city.
    fn flow_problem(flow: &FlowProgress) -> Option<CityProblem> {
        match flow {
            FlowProgress::Failed(reason) => Some(CityProblem::Unreadable {
                file: files::FLOW_FILE.to_owned(),
                reason: reason.clone(),
            }),
            FlowProgress::ShaderFailed(reason) => Some(CityProblem::FlowShader {
                shader: FLOW_SHADER.to_owned(),
                reason: reason.clone(),
            }),
            FlowProgress::NoWater
            | FlowProgress::Loading
            | FlowProgress::ShaderRetrying(_)
            | FlowProgress::Bound => None,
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
        if !self.reported_loaded {
            info!("City release {}: loaded", INSTALLED.name());
            self.reported_loaded = true;
        }
        if progress.held {
            self.hold();
        } else {
            self.show();
        }
    }

    fn hold(&mut self) {
        self.held_this_visit = true;
        self.phase = Phase::Holding;
    }

    fn show(&mut self) {
        info!("{SHOWN_LINE}: {} parts", self.parts.len());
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
    hold: Option<Res<'w, FirstPictureHold>>,
}

/// The check in `First` that the city's models are still on the graphics card.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct ResidencyCheck;

impl CityWait<'_> {
    /// Whoever reads the city in `First` runs after this set, or sees a lost city one update late.
    pub(crate) fn checked() -> impl SystemSet {
        ResidencyCheck
    }

    pub(crate) fn awaited(&self) -> bool {
        self.city.as_deref().is_some_and(NewCity::awaited)
    }

    pub(crate) fn loading_step(&self) -> Option<LoadingStep> {
        let city = self.city.as_deref()?;
        // The garden hold can change in PostUpdate, before the next city update.
        if matches!(city.phase, Phase::Shown | Phase::Holding) && self.first_picture_held() {
            return Some(LoadingStep::Gardens);
        }
        city.loading_step()
    }

    /// The city cannot be shown in this launch.
    pub(crate) fn has_failed(&self) -> bool {
        self.city
            .as_deref()
            .is_some_and(|city| matches!(city.phase, Phase::Failed))
    }

    /// The gardens still have something to put into the first picture.
    pub(crate) fn first_picture_held(&self) -> bool {
        self.hold.as_deref().is_some_and(|hold| hold.0)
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
            verify_residency.in_set(ResidencyCheck),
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
    let mut missing = city
        .parts
        .iter()
        .filter(|part| models.scene(part.path).is_none());
    let (first, count) = if let Some(part) = missing.next() {
        // The render error handler can release every model at once. The
        // first name alone doesn't tell us how much of the city was lost.
        (part.path, 1 + missing.count())
    } else if roots.single().is_err() || !instances.complete(city.parts.len()) {
        ("city instance", 1)
    } else {
        return;
    };
    instances.log_wait(&city.parts, &models);
    city.fail(
        &CityProblem::Incomplete {
            missing: count,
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

/// `gt_stream`, the shaders' backlog and the render error handler that drops streamed parts when
/// the graphics card runs out of memory and goes on: the smallest card is 4 GB, and a load must
/// never end the game.
fn install_streaming(app: &mut App) {
    // gt_stream accepts one state. Keep its GPU ledger active across Loading and Home.
    #[derive(States, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    struct CityStreaming;
    maps::add_city_packing(app);
    app.init_state::<CityStreaming>()
        .init_resource::<StartupGraphics>()
        .insert_resource(RenderErrorHandler(recover_from_out_of_memory))
        .add_systems(
            PostUpdate,
            maps::limit_garden_images.after(bevy::asset::AssetEventSystems),
        )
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
    app.init_resource::<FirstPictureHold>()
        // Not only in Home: `verify_residency` looks in battle too.
        .add_systems(
            Last,
            want_the_drawn_parts
                .run_if(drawn)
                .before(gt_stream::StreamSystems),
        )
        .add_systems(
            Update,
            (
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

/// Wants every part as showing now, before `gt_stream` plans the frame. When the budget falls
/// below what the parts take, it drops a part nobody wants, pinned or not, and one part gone
/// fails the city. Running out of memory still drops them all.
fn want_the_drawn_parts(city: Res<NewCity>, mut models: ResMut<StreamedModels>) {
    for part in &city.parts {
        models.want(part.path, 0.0);
    }
}

/// The asset at `path`: in the city's folder, unless the path names a source itself.
fn city_asset(path: &'static str) -> AssetPath<'static> {
    let asset = AssetPath::from(path);
    if matches!(asset.source(), AssetSourceId::Default) {
        asset.with_source(SOURCE)
    } else {
        asset
    }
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

/// What of a frame that took `frame_s` counts as waiting.
pub(super) fn counted_wait_s(frame_s: f32) -> f32 {
    frame_s.min(MOST_WAIT_PER_FRAME_S)
}

/// Diagnostic for --agent-playtest only. The external walk sets its own deadline.
/// Do not end a load, change the save state, or assume a particular disk or GPU speed.
fn report_stalled_load(
    city: Res<NewCity>,
    time: Res<Time<Real>>,
    mut last: Local<Option<(LoadingStep, f32)>>,
    models: Res<StreamedModels>,
    instances: CityInstances,
    server: Option<Res<AssetServer>>,
    materials: Option<Res<Assets<StandardMaterial>>>,
) {
    let Some(step) = city.loading_step().filter(|_| city.awaited()) else {
        *last = None;
        return;
    };
    let now = time.elapsed_secs();
    if let Some((previous, since)) = *last
        && previous == step
    {
        if now - since < 60.0 {
            return;
        }
        warn!("Rock City still loading at {step:?}");
        instances.log_wait(&city.parts, &models);
        if let (Some(server), Some(materials)) = (server, materials) {
            log_pending_assets(&city.parts, &server, &materials);
        }
    }
    *last = Some((step, now));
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
            let checks = Arc::new(files::FileChecks::default());
            let worker = Arc::clone(&checks);
            let task = AsyncComputeTaskPool::get()
                .spawn(async move { files::check_for_streaming(&folder, art, &worker) });
            city.phase = Phase::Checking { task, checks };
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

#[derive(SystemParam)]
struct MapAssets<'w> {
    server: Option<Res<'w, AssetServer>>,
    sampler: Option<Res<'w, DefaultGltfImageSampler>>,
    card: Option<Res<'w, CompressedImageFormatSupport>>,
    images: Option<ResMut<'w, Assets<Image>>>,
    graphics: Option<Res<'w, StartupGraphics>>,
    batch: Option<Res<'w, CityMapBatch>>,
}

fn request_map(
    server: &AssetServer,
    sampler: Option<&DefaultGltfImageSampler>,
    map: SharedMap,
) -> Handle<Image> {
    let path = AssetPath::from_path_buf(map.path.into()).with_source(SOURCE);
    let sampler = sampler.map_or_else(ImageSamplerDescriptor::linear, |s| s.get());
    server
        .load_builder()
        .with_settings(move |settings| configure_map(settings, map.is_srgb, sampler.clone()))
        .load(path)
}

fn finish_checking(
    mut city: ResMut<NewCity>,
    mut models: ResMut<StreamedModels>,
    writer: Option<ResMut<SaveWriter>>,
    maps: MapAssets,
) {
    if matches!(city.phase, Phase::Maps(_)) {
        let server = maps
            .server
            .expect("the shared maps were requested from this server");
        city.wait_for_maps(
            &mut models,
            writer.map(ResMut::into_inner),
            |id| server.load_state(id),
            |handles, savings| {
                if let Some(edge) = maps.graphics.and_then(|g| g.city_map_edge()) {
                    let mut images = maps.images.expect("the city's loaded images");
                    savings.limit_size(handles, &mut images, edge);
                }
            },
            |map| request_map(&server, maps.sampler.as_deref(), map),
        );
        return;
    }
    // Polling the task alone changes no city data. Publishing its answer below does.
    let Phase::Checking { task, .. } = &mut city.bypass_change_detection().phase else {
        return;
    };
    let finished = block_on(poll_once(task));
    match finished {
        Some(Ok(checked)) if !card_reads(&checked.maps, maps.card.as_deref()) => city.fail(
            &CityProblem::NoBlockCompression,
            writer.map(ResMut::into_inner),
        ),
        Some(Ok(checked)) if checked.maps.is_empty() => {
            city.start_streaming(checked.parts, &mut models)
        }
        Some(Ok(checked)) => {
            let server = maps.server.expect("city maps need the asset server");
            let batch = maps.batch.map_or(usize::MAX, |batch| batch.0);
            city.begin_maps(checked, batch, |map| {
                request_map(&server, maps.sampler.as_deref(), map)
            });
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
            "City stream diagnostics: settled={} used={} resident={} budget={} source={source} driver_usage={:?} missing={missing:?} unready={unready:?}",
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
        shaders,
        time,
        flow_readings,
        hold,
        covers,
        mut standing_at,
    } = frame;
    let Ok(root) = roots.single() else {
        return;
    };
    standing_at.clear();
    standing_at.resize(city.parts.len(), None);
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
    let flow_progress = city.flow_progress(&flow_readings);
    let held = hold.0 && !covers.is_empty();
    // Keep checking residency and water failures. A settled picture needs no
    // instance readiness sweep or writes to NewCity (which move the name anchors).
    if city.shows() && missing == 0 && flow_progress.settled() && (!held || city.held_this_visit) {
        return;
    }
    let settled =
        city.has_what_it_streams(&models) && (missing > 0 || instances.complete(city.parts.len()));
    if missing > 0 && (settled || city.draws()) {
        instances.log_wait(&city.parts, &models);
    }
    city.advance(
        &Progress {
            missing,
            first_missing,
            settled,
            pipelines_waiting: shaders.pending(),
            flow: flow_progress,
            held,
            delta_s: time.delta_secs(),
        },
        writer.map(ResMut::into_inner),
    );
}

/// What this frame says about the parts, the shaders, the water, the first picture and the clock.
#[derive(SystemParam)]
struct FrameReadings<'w, 's> {
    models: Res<'w, StreamedModels>,
    shaders: CityShaders<'w>,
    time: Res<'w, Time<Real>>,
    flow_readings: FlowReadings<'w, 's>,
    hold: Res<'w, FirstPictureHold>,
    covers: Query<'w, 's, (), HomeLoadingCover>,
    standing_at: Local<'s, Vec<Option<Entity>>>,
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
pub(in crate::home) mod stand_in {
    use super::*;
    use crate::home::{layout::builtin_table, text::HomeText};

    pub(in crate::home) fn hold_first_picture(app: &mut App, held: bool) {
        app.insert_resource(FirstPictureHold(held));
    }

    /// Streams the made-up city written into `folder`, with every part's scene on the card.
    pub(in crate::home) fn stream_into(app: &mut App, folder: &Path) {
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

#[cfg(test)]
mod asset_path_tests {
    use super::*;

    #[test]
    fn a_path_that_names_its_own_source_keeps_it() {
        let asked = |path| city_asset(path).to_string();
        assert_eq!(
            asked("modules/detail/island.glb"),
            "city://modules/detail/island.glb"
        );
        assert_eq!(
            asked("greenhouse://level-1.glb"),
            "greenhouse://level-1.glb"
        );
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
