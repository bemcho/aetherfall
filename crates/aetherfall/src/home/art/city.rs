//! The streamed Rock City for preview and opt-in live Home.
//!
//! The city's files stand in a folder of the player's data folder (or where `AETHERFALL_CITY_DIR`
//! says), outside the repository. The game reads it for `--new-city`, `--rock-city` and F3.
//! It checks every part against the register off the main thread, streams the full-detail part
//! of each module through `gt_stream`,
//! lets the shaders compile, and only then shows the whole city and hides the old base. A city
//! that cannot be shown whole is not shown at all: one log line names why, and the old city stays.
//!
//! Two rules keep a half city off the screen. The new city warms up only under the Home loading
//! cover, which stays up while the view waits for the city (F3's preview raises it, as a return
//! from battle does), and the old city is hidden only while the new one is complete: a part that
//! goes missing (running out of graphics memory drops parts) brings the old city back at once.
//!
//! The check hashes about 300 MB, which is CPU work as much as reading: it runs on the compute pool,
//! so the loads of the asset server on the IO pool do not wait behind it.
//!
//! `gt_stream` names a model by a `&'static str`, so each part's path is leaked once per run.
//! The RAM fill of `gt_stream` is left out: it fills from the folder of Bevy's default asset
//! source, and the city is a source of its own.

mod files;
mod hide;
mod names;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use bevy::{
    asset::{
        AssetPath,
        io::{AssetSourceBuilder, file::FileAssetReader},
    },
    ecs::system::SystemParam,
    prelude::*,
    render::error_handler::RenderErrorHandler,
    tasks::{AsyncComputeTaskPool, Task, block_on, poll_once},
};
use gt_gpu::{PipelineBacklog, PipelineBacklogPlugin, WarmUp, WarmUpRules};
use gt_stream::{StreamPlugin, StreamedModels, recover_from_out_of_memory};

use self::files::{Bounds, CityPart, CityProblem};
pub(in crate::home) use self::hide::OldCity;
use crate::{
    AppState,
    args::Flags,
    home::{
        HomeMode, HomeScene, HomeSystems,
        driver::HomeLook,
        layout::{TableLayout, load_city_table, load_table},
    },
    scene::{Cover, HomeCover},
};

/// The asset source the city's files load from.
const SOURCE: &str = "city";
/// The log line a walk waits for.
const SHOWN_LINE: &str = "New Rock City shown";
/// How long the view may wait for the new city before it fails, one line is logged, and the Home
/// loading cover lifts over the old city. The cover itself holds on for the city until then. The
/// wait clock runs while the city is awaited and starts again from zero only when the city shows:
/// a part lost in `Streaming` or `Warming` does not reset it, and neither does a trip to battle or
/// F3 away and back (the time away is not counted).
/// This is an estimate: nothing has measured the real city's check, load and shader warm-up on a
/// cold start (todo B126). The Home cover's own limit is 10 s.
const WAIT_LIMIT_S: f32 = 60.0;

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

/// Registers the city's folder as an asset source. It must run before `DefaultPlugins`, which
/// build the sources once. Without the folder there is no source and no new city.
pub(in crate::home) fn register_source(app: &mut App) {
    let location = CityLocation::discover();
    if let Ok(folder) = &location.art {
        let root = folder.clone();
        app.register_asset_source(
            SOURCE,
            AssetSourceBuilder::new(move || Box::new(FileAssetReader::new(&root))),
        );
    }
    app.insert_resource(location);
}

fn locate() -> Result<PathBuf, CityProblem> {
    let folder = files::city_folder(
        std::env::var_os(files::FOLDER_VARIABLE),
        gt_settings::data_folder(crate::GAME_ID).ok(),
    )?;
    if folder.is_dir() {
        Ok(folder)
    } else {
        Err(CityProblem::MissingFolder(folder))
    }
}

/// Standalone save and look validation use the same choice as a registered launch.
pub(in crate::home) fn table_for(flags: &Flags) -> Result<TableLayout, String> {
    let location = flags.new_city.then(CityLocation::discover);
    select_table(flags, location.as_ref()).map(|(table, _)| table)
}

/// Settle the layout once, before the scene, camera and the Month's plot check read it.
pub(in crate::home) fn prepare_table(app: &mut App, flags: &Flags) -> Result<TableLayout, String> {
    let (table, city) = select_table(flags, app.world().get_resource::<CityLocation>())?;
    // A battle-only launch never mounts add_preview or the city's streaming systems.
    if crate::first_state(flags) == AppState::Home
        && let Some(city) = city
    {
        app.insert_resource(city);
    }
    Ok(table)
}

fn select_table(
    flags: &Flags,
    location: Option<&CityLocation>,
) -> Result<(TableLayout, Option<NewCity>), String> {
    let legacy = load_table(flags.data.as_deref()).map_err(|error| error.to_string())?;
    let Some(location) = location else {
        if flags.new_city {
            warn!("Home: --new-city unavailable, using old city: no registered city source");
        }
        return Ok((legacy, None));
    };
    let mut city = NewCity::new(location.art.clone());
    let table = if flags.new_city {
        city.choose_table(legacy, location.layout.as_deref())
    } else {
        legacy
    };
    Ok((table, Some(city)))
}

/// How far the new city has come. The old city shows until `Shown`.
enum Phase {
    /// Not asked for yet.
    Idle,
    /// Every file is being checked against the register, off the main thread.
    Checking(Task<Result<Vec<CityPart>, CityProblem>>),
    /// The parts are loading and landing on the graphics card.
    Streaming,
    /// Every part stands under the root, which is drawn so that the shaders compile. The old city
    /// is drawn too, so this phase runs only under the loading cover.
    Warming(WarmUp),
    /// Complete: the new city is drawn and the old one is hidden.
    Shown,
    /// The city cannot be shown. It was logged, and the old city stays.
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
            Self::Streaming => "loading the parts",
            Self::Warming(_) => "warming up the shaders",
            Self::Shown => "shown",
            Self::Failed => "failed",
        }
    }
}

#[derive(Resource)]
pub(crate) struct NewCity {
    folder: Result<PathBuf, CityProblem>,
    phase: Phase,
    /// Present exactly while HomeLook holds the opt-in table, including under the cover.
    fallback: Option<Box<TableLayout>>,
    parts: Vec<Part>,
    /// Seconds the view has waited for the city, which `WAIT_LIMIT_S` ends.
    waited_s: f32,
}

/// What one frame learned of the streaming.
struct Progress {
    missing: usize,
    first_missing: Option<&'static str>,
    /// `StreamedModels::settled`, which is also true after a failure or a part that did not fit.
    settled: bool,
    pipelines_waiting: usize,
    /// The view is one that shows the new city.
    wanted: bool,
    delta_s: f32,
}

#[cfg(test)]
impl NewCity {
    /// For the loading cover's tests in `scene`: a city the Rock City view waits for.
    pub(crate) fn awaiting() -> Self {
        Self::new(Err(CityProblem::NoDataFolder))
    }

    /// For the same tests: a city that shows, so that nothing is awaited.
    pub(crate) fn showing() -> Self {
        Self {
            phase: Phase::Shown,
            ..Self::awaiting()
        }
    }
}

impl NewCity {
    fn new(folder: Result<PathBuf, CityProblem>) -> Self {
        Self {
            folder,
            phase: Phase::Idle,
            fallback: None,
            parts: Vec::new(),
            waited_s: 0.0,
        }
    }

    fn choose_table(
        &mut self,
        legacy: TableLayout,
        layout: Option<&std::path::Path>,
    ) -> TableLayout {
        let table = self
            .folder
            .as_ref()
            .map_err(ToString::to_string)
            .and_then(|art| {
                let layout = layout.ok_or("AETHERFALL_CITY_LAYOUT_DIR is not set")?;
                load_city_table(layout, art)
            });
        match table {
            Ok(table) => {
                self.fallback = Some(Box::new(legacy));
                table
            }
            Err(error) => {
                warn!("Home: --new-city unavailable, using old city: {error}");
                // F3 must stay on the same legacy layout after a refused opt-in.
                self.phase = Phase::Failed;
                legacy
            }
        }
    }

    fn wanted(&self, mode: HomeMode) -> bool {
        mode != HomeMode::Live || self.fallback.is_some()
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

    /// The root is drawn: the city shows, or its shaders compile under the cover.
    fn draws(&self) -> bool {
        matches!(self.phase, Phase::Warming(_) | Phase::Shown)
    }

    /// The view wants the new city and it neither shows nor has failed. The Home loading cover
    /// stays up meanwhile.
    fn awaited(&self, mode: HomeMode) -> bool {
        self.wanted(mode) && (!self.finished() || self.needs_fallback())
    }

    /// Nothing is left to wait for: the city shows, or it never will.
    fn finished(&self) -> bool {
        matches!(self.phase, Phase::Shown | Phase::Failed)
    }

    fn needs_fallback(&self) -> bool {
        matches!(self.phase, Phase::Failed) && self.fallback.is_some()
    }

    /// Counts one frame of waiting. The city fails when the limit has run out.
    fn wait(&mut self, delta_s: f32) {
        self.waited_s += delta_s;
        if self.waited_s >= WAIT_LIMIT_S {
            self.fail(&CityProblem::TooSlow {
                phase: self.phase.name(),
                limit_s: WAIT_LIMIT_S as u64,
            });
        }
    }

    fn fail(&mut self, problem: &CityProblem) {
        warn!("New Rock City unavailable, the old city stays: {problem}");
        self.phase = Phase::Failed;
    }

    /// Takes the checked parts, tells `gt_stream` each file's size and pins them all, so the
    /// whole city loads and none leaves for another model.
    fn start_streaming(&mut self, parts: Vec<CityPart>, models: &mut StreamedModels) {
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

    /// Moves one phase on when the frame's progress says so. A part that is missing sends a
    /// drawn city back to `Streaming`, which hides the root and gives the old city back. Streaming
    /// ends when nothing loads: then every part must be there, or the city is not shown. Warming
    /// ends when the shaders and the parts have been quiet for a while, never earlier.
    fn advance(&mut self, progress: &Progress) {
        match self.phase {
            Phase::Warming(_) | Phase::Shown if progress.missing > 0 => {
                self.phase = Phase::Streaming;
            }
            Phase::Warming(_) if !progress.wanted => self.phase = Phase::Streaming,
            Phase::Warming(_) => self.warm_up(progress),
            Phase::Streaming if progress.settled && progress.wanted => {
                self.finish_streaming(progress);
            }
            _ => {}
        }
    }

    /// `WarmUp` also ends at its time cap, which is not accepted while a part or a shader is
    /// still on its way: a city shown then would be half drawn.
    fn warm_up(&mut self, progress: &Progress) {
        let quiet = progress.settled && progress.pipelines_waiting == 0;
        let Phase::Warming(warm_up) = &mut self.phase else {
            return;
        };
        let over = warm_up.step(progress.delta_s, !quiet, WarmUpRules::default());
        if over && quiet {
            info!("{SHOWN_LINE}: {} parts", self.parts.len());
            self.waited_s = 0.0;
            self.phase = Phase::Shown;
        }
    }

    fn finish_streaming(&mut self, progress: &Progress) {
        match progress.first_missing {
            None => self.phase = Phase::Warming(WarmUp::default()),
            Some(first) => self.fail(&CityProblem::Incomplete {
                missing: progress.missing,
                first: first.to_owned(),
            }),
        }
    }
}

/// Whether the new city is on screen in place of the old one.
pub(in crate::home) fn shows(city: Option<Res<NewCity>>, mode: Option<Res<HomeMode>>) -> bool {
    matches!((city, mode), (Some(city), Some(mode)) if city.shows() && city.wanted(*mode))
}

/// With the opt-in table, no pick may reach Home until the matching art is complete.
/// A standalone preview keeps its old input behaviour when its art is unavailable.
pub(in crate::home) fn can_interact(city: Option<Res<NewCity>>, mode: Res<HomeMode>) -> bool {
    match *mode {
        HomeMode::Preview => false,
        HomeMode::RockCity => !city.is_some_and(|city| city.shows()),
        HomeMode::Live => city.is_none_or(|city| city.fallback.is_none() || city.shows()),
    }
}

/// The view waits for the new city, which neither shows nor has failed: the Home loading cover
/// holds on and its picture is not prepared. A view that does not show the new city waits for
/// nothing.
pub(crate) fn awaited(world: &World) -> bool {
    awaited_by(
        world.get_resource::<NewCity>(),
        world.get_resource::<HomeMode>(),
    )
}

/// `awaited` for a system: the Home loading cover asks it every frame.
#[derive(SystemParam)]
pub(crate) struct CityWait<'w> {
    city: Option<Res<'w, NewCity>>,
    mode: Option<Res<'w, HomeMode>>,
}

impl CityWait<'_> {
    pub(crate) fn awaited(&self) -> bool {
        awaited_by(self.city.as_deref(), self.mode.as_deref())
    }
}

fn awaited_by(city: Option<&NewCity>, mode: Option<&HomeMode>) -> bool {
    matches!((city, mode), (Some(city), Some(mode)) if city.awaited(*mode))
}

/// Adds the place names over the new city. They need no city location of their own: they stand
/// only while the city shows.
pub(in crate::home) fn add_names(app: &mut App) {
    if app
        .world()
        .get_resource::<NewCity>()
        .is_some_and(|city| city.fallback.is_some())
    {
        hide::add_live_names(app);
    } else {
        names::add(app);
    }
}

/// Mount the streaming and visibility systems for the choice made by `prepare_table`.
pub(in crate::home) fn add(app: &mut App) {
    let Some(city) = app.world().get_resource::<NewCity>() else {
        return;
    };
    let can_stream = city.folder.is_ok() && !city.finished();
    if city.fallback.is_some() {
        add_fallback(app);
    }
    app.add_systems(OnEnter(AppState::Home), return_to_streaming)
        .add_systems(
            Update,
            begin_checking
                .before(CityUpdate)
                .run_if(in_state(AppState::Home)),
        );
    hide::add(app, shows);
    if can_stream {
        install_streaming(app);
    }
}

/// On failure keep the cover and input lock through the end of the frame. Re-entering
/// Home rebuilds all the layout-dependent entities and camera bounds together, without
/// reopening the save. An already requested departure also runs the same cleanup.
fn add_fallback(app: &mut App) {
    app.add_systems(
        Update,
        request_rebuild
            .after(CityUpdate)
            .run_if(in_state(AppState::Home)),
    )
    .add_systems(OnExit(AppState::Home), restore_table)
    .add_systems(Last, report_ready.run_if(in_state(AppState::Home)));
}

fn request_rebuild(city: Res<NewCity>, mut next: ResMut<NextState<AppState>>) {
    if city.needs_fallback() && matches!(*next, NextState::Unchanged) {
        next.set(AppState::Home);
    }
}

fn restore_table(mut city: ResMut<NewCity>, mut look: ResMut<HomeLook>) {
    if matches!(city.phase, Phase::Failed)
        && let Some(table) = city.fallback.take()
    {
        look.table = *table;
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
        && city.fallback.is_some()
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
    app.insert_resource(RenderErrorHandler(recover_from_out_of_memory))
        .add_plugins((
            PipelineBacklogPlugin,
            StreamPlugin {
                asset_path: city_asset,
                log_noun: "city part",
                log_nouns: "city parts",
                ..StreamPlugin::new(AppState::Home)
            },
        ));
    add_streaming_systems(app, in_state(AppState::Home));
}

fn add_streaming_systems<Marker>(app: &mut App, in_home: impl SystemCondition<Marker>) {
    app.add_systems(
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
    matches!(
        city.phase,
        Phase::Streaming | Phase::Warming(_) | Phase::Shown
    )
}

fn failed(city: Res<NewCity>) -> bool {
    matches!(city.phase, Phase::Failed)
}

/// Home is built anew on every return from battle: the streamed parts stay, and the new city
/// goes through its warm-up again under the cover (`cover_the_wait`), which also keeps the first
/// frames of the new instances from standing in place of the old city.
fn return_to_streaming(mut city: ResMut<NewCity>) {
    if city.draws() {
        city.phase = Phase::Streaming;
    }
}

/// Fails the city when the view has waited for it too long.
fn limit_the_wait(mut city: ResMut<NewCity>, mode: Res<HomeMode>, time: Res<Time<Real>>) {
    if city.awaited(*mode) && !city.finished() {
        city.wait(time.delta_secs());
    }
}

/// A Home loading cover itself. The splash also carries `HomeCover`, but it fades on its own
/// clock and is no cover to warm the city under (the same test as the splash's `home_ready`).
type HomeLoadingCover = (With<Cover>, With<HomeCover>);

/// The new city never warms up or loads in sight of the player: while the view waits for it, the
/// Home loading cover stands. F3's preview, a return from battle and a city that lost a part all
/// raise it here, the frame they begin.
fn cover_the_wait(
    mut commands: Commands,
    city: Res<NewCity>,
    mode: Res<HomeMode>,
    covers: Query<(), HomeLoadingCover>,
) {
    if city.awaited(*mode) && covers.is_empty() {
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

fn begin_checking(mut city: ResMut<NewCity>, mode: Res<HomeMode>) {
    if !matches!(city.phase, Phase::Idle) || !city.wanted(*mode) {
        return;
    }
    match city.folder.clone() {
        Ok(folder) => {
            let check =
                AsyncComputeTaskPool::get().spawn(async move { files::check_city(&folder) });
            city.phase = Phase::Checking(check);
        }
        Err(problem) => city.fail(&problem),
    }
}

fn finish_checking(mut city: ResMut<NewCity>, mut models: ResMut<StreamedModels>) {
    let finished = match &mut city.phase {
        Phase::Checking(check) => block_on(poll_once(check)),
        _ => None,
    };
    match finished {
        Some(Ok(parts)) => city.start_streaming(parts, &mut models),
        Some(Err(problem)) => city.fail(&problem),
        None => {}
    }
}

/// The city's root: the city hangs from it at the root height, with no turning or scaling.
#[derive(Component)]
struct CityRoot;

/// Which of the city's parts a spawned module is.
#[derive(Component)]
struct PartNumber(usize);

fn ensure_root(mut commands: Commands, look: Res<HomeLook>, roots: Query<(), With<CityRoot>>) {
    if roots.is_empty() {
        commands.spawn((
            CityRoot,
            HomeScene,
            Transform::from_xyz(0.0, look.table.root_height_m(), 0.0),
            Visibility::Hidden,
        ));
    }
}

/// Puts each part that is on the graphics card at its place under the root, takes away a part
/// that left it (running out of memory drops parts, which come back by themselves), and moves the
/// phase on.
fn stream_city(
    mut commands: Commands,
    mut city: ResMut<NewCity>,
    frame: FrameReadings,
    roots: Query<Entity, With<CityRoot>>,
    standing: Query<(Entity, &PartNumber)>,
) {
    let FrameReadings {
        models,
        backlog,
        mode,
        time,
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
    let mut spawned = false;
    for (index, part) in city.parts.iter().enumerate() {
        match (models.scene(part.path), standing_at[index]) {
            (Some(scene), None) => {
                spawned = true;
                commands.spawn((
                    ChildOf(root),
                    PartNumber(index),
                    WorldAssetRoot(scene),
                    Transform::from_translation(part.translation),
                ));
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
    // Recreated instances need the same covered warm-up as a return to Home.
    if spawned && city.draws() {
        city.phase = Phase::Streaming;
    }
    let wanted = city.wanted(*mode);
    city.advance(&Progress {
        missing,
        first_missing,
        settled: models.settled(),
        pipelines_waiting: backlog.pending(),
        wanted,
        delta_s: time.delta_secs(),
    });
}

/// What this frame says about the parts, the shaders, the view and the clock.
#[derive(SystemParam)]
struct FrameReadings<'w> {
    models: Res<'w, StreamedModels>,
    backlog: Res<'w, PipelineBacklog>,
    mode: Res<'w, HomeMode>,
    time: Res<'w, Time<Real>>,
}

fn show_the_root(
    city: Res<NewCity>,
    mode: Res<HomeMode>,
    mut roots: Query<&mut Visibility, With<CityRoot>>,
) {
    let visibility = if city.draws() && city.wanted(*mode) {
        Visibility::Visible
    } else {
        Visibility::Hidden
    };
    for mut root in &mut roots {
        root.set_if_neq(visibility);
    }
}
