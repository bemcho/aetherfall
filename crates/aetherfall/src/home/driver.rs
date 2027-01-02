//! Runs the integer Home simulation from Bevy's 20 Hz fixed update.

use std::{
    error::Error,
    fmt, fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use af_cards::pack::{SlicePack, builtin_slice, load_pack_dir};
use af_home::{
    command::{HomeAction, HomeCommand, HomeEvent, Prompt},
    data::HomeData,
    ledger::Job,
    save::{read_save, save_text, write_save_text},
    sim::{HomeSetup, HomeSim},
    summary::{format_seed, summary_lines},
    time::{Day, HomeTick, TICKS_PER_DAY, day_of},
    trace::{HomeLog, home_hashes_text, pack_for_log},
};
use af_sim::trace::{hash_line, read_fixture};
use bevy::{
    app::OnAppExitSystems,
    ecs::component::Mutable,
    prelude::*,
    tasks::{IoTaskPool, Task, block_on, poll_once},
};
use gt_settings::{SettingsSystems, settings_closed};

use crate::{
    AppState, GameFlags,
    args::{Flags, LaunchScene, age_seed_for},
    pause::pause_closed,
};

pub(crate) use super::HomeSystems;
use super::{
    HomeMode,
    art::city,
    cards::{FreeUseLater, LoadedAtTheGate},
    hud::FlyQueue,
    hud_alerts::HomeAlerts,
    hud_model::{Alert, AlertKind},
    input::PreviousSpeed,
    kite::KiteLifetime,
    layout::TableLayout,
    month_window::MonthView,
    next_step_line::Hint,
    pay_and_work::CostsHeard,
    pick::HomeSelection,
    save_folder, save_on_disk,
    save_slot::{
        NEW_AFTER_CLOSED_LINE, Opened, SaveError, SaveJob, loaded_line, month_after, open_home,
        written_line,
    },
    text::{HomeText, no_next_month_line, save_failed_line, set_aside_line},
    travel::CradleReached,
    unread_days::UnreadDays,
};
pub use af_home::rate::{HomeRate, HomeSpeed};

/// Session totals survive a Month replacement. Count actual simulation calls and
/// save attempts, never elapsed frames, loaded ticks or queued saves.
#[derive(Resource, Default)]
pub(super) struct HomeActivity {
    steps: Arc<AtomicU64>,
    writes: Arc<AtomicU64>,
    renames: u64,
}

impl HomeActivity {
    pub(super) fn record_slot_writes(&self, count: usize) {
        if count > 0 {
            self.writes.fetch_add(count as u64, Ordering::Relaxed);
        }
    }

    pub(super) fn totals(&self) -> (u64, u64, u64) {
        (
            self.steps.load(Ordering::Relaxed),
            self.writes.load(Ordering::Relaxed),
            self.renames,
        )
    }
}

#[derive(Resource)]
pub struct HomeGame {
    steps: Arc<AtomicU64>,
    pub(super) new_player_month: bool,
    pub sim: HomeSim,
    pub log: HomeLog,
    pub outbox: Vec<HomeAction>,
    pub speed: HomeSpeed,
    pub rate: HomeRate,
    pub save_path: PathBuf,
    /// Nothing of this Month is written to the save: it is a finished one opened from the Load
    /// window, or one whose kept file the player has just deleted.
    is_never_saved: bool,
    recording: Option<HomeRecording>,
}

/// The slice pack the app runs on, loaded once at start (HA 3.26), or why it was refused. Without
/// one a new Month has no pack, so no question is offered.
#[derive(Resource)]
pub struct HomePack(pub Result<SlicePack, String>);

impl HomePack {
    /// The pack in `--pack DIR`, else the embedded slice.
    fn load(flags: &Flags) -> Self {
        Self(match &flags.pack {
            Some(dir) => {
                load_pack_dir(dir, false).map_err(|error| format!("{}: {error:?}", dir.display()))
            }
            None => builtin_slice().map_err(|error| format!("built-in slice: {error:?}")),
        })
    }

    pub(super) fn installed(&self) -> Option<SlicePack> {
        self.0.as_ref().ok().cloned()
    }

    /// The log line of a refused pack.
    fn refused_line(&self) -> Option<String> {
        let error = self.0.as_ref().err()?;
        Some(format!("Home pack: refused: {error}"))
    }
}

#[derive(Resource)]
pub struct HomeReplay {
    pub until: Option<HomeTick>,
}

pub fn replaying(replay: Option<Res<HomeReplay>>) -> bool {
    replay.is_some()
}

#[derive(Resource)]
pub struct HomeLook {
    pub table: TableLayout,
    pub text: HomeText,
}

#[derive(Message, Clone, Debug)]
pub struct HomeEventMsg {
    pub tick: HomeTick,
    pub event: HomeEvent,
}

/// What `build_home` found when it opened the save, told on the first entry to Home: the loaded
/// or set-aside save, and whether `--home-record` and `--age-seed` were ignored because a saved
/// Month was loaded, or the seed because a closed one goes on.
#[derive(Resource, Debug)]
pub struct OpenedNotice {
    pub opened: Opened,
    pub record_ignored: bool,
    pub seed_ignored: bool,
}

const RECORD_IGNORED_LINE: &str =
    "Home: --home-record ignored: a loaded Month cannot be recorded; start with --new to record";

/// The log line of an `--age-seed` given with a save that has its own.
fn seed_ignored_line(saved_seed: u64) -> String {
    format!(
        "Home seed: --age-seed ignored, the save has {}",
        format_seed(saved_seed)
    )
}

/// Live Home reads the save (HA 3.27). `--new` and a replay (which implies it) start a new Month
/// and leave the save alone, as `--rock-city` does with its preview's own.
fn reads_the_save(flags: &Flags) -> bool {
    flags.scene() == LaunchScene::LiveHome && !flags.home_new
}

/// Live Home writes the save at its save points; the `--rock-city` preview, a replay and a film
/// write none (HA 3.16).
pub(crate) fn writes_the_save(flags: &Flags) -> bool {
    flags.scene() == LaunchScene::LiveHome && flags.home_replay.is_none() && flags.capture.is_none()
}

/// Refuses to film a save that opening would not load: it would be renamed aside, or a new Month
/// would take its place in the film. It changes no file.
pub(crate) fn check_film_save(flags: &Flags) -> Result<(), String> {
    if !reads_the_save(flags) {
        return Ok(());
    }
    let path = save_path_in_use(flags);
    let refused = |reason: String| format!("could not film save {}: {reason}", path.display());
    let save = read_save(&path).map_err(refused)?;
    let pack = HomePack::load(flags).installed();
    let sim = HomeSim::from_save(home_data(flags)?, save, pack)
        .map_err(|error| refused(error.to_string()))?;
    if sim.ledger().closed {
        return Err(refused("its Month is closed".to_owned()));
    }
    Ok(())
}

/// The Age seed of a film's new Month, so that every run films the same one.
const FILM_AGE_SEED: u64 = 1;

/// The player's save. Only a run that writes it moves one left at the old place.
fn players_save_path(flags: &Flags) -> PathBuf {
    // No test may open the developer's own save: one that opens live Home names its `--home-save`.
    #[cfg(test)]
    assert!(
        !reads_the_save(flags) && !writes_the_save(flags),
        "a test of live Home must name its own --home-save"
    );
    if writes_the_save(flags) {
        save_folder::brought_over()
    } else {
        save_folder::in_data_folder()
    }
}

fn save_path_in_use(flags: &Flags) -> PathBuf {
    flags
        .home_save
        .clone()
        .unwrap_or_else(|| players_save_path(flags))
}

#[cfg(test)]
pub fn build_home(flags: &Flags) -> Result<HomeGame, String> {
    prepare_home(
        flags,
        &HomePack::load(flags),
        home_data(flags)?,
        &city::table_for(flags)?,
    )
    .map(|start| start.game)
    .map_err(|error| error.to_string())
}

/// Why Home cannot start.
#[derive(Debug)]
enum HomeStartError {
    /// The `--home-replay` log was recorded on another pack than the loaded one.
    ReplayRefused(String),
    /// A flag, a data file, the log or the save cannot be used.
    Unusable(String),
}

impl From<String> for HomeStartError {
    fn from(message: String) -> Self {
        Self::Unusable(message)
    }
}

impl fmt::Display for HomeStartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReplayRefused(message) => write!(f, "Home replay: refused: {message}"),
            Self::Unusable(message) => f.write_str(message),
        }
    }
}

/// The exit code of a refused replay, as `af-headless home-replay` exits.
const REPLAY_REFUSED_EXIT: i32 = 2;

/// Ends the app before it runs: a refused replay logs its line and exits, any other error panics
/// as every broken start does.
fn refuse_to_start(error: &HomeStartError) -> ! {
    match error {
        HomeStartError::ReplayRefused(_) => {
            error!("{error}");
            std::process::exit(REPLAY_REFUSED_EXIT)
        }
        HomeStartError::Unusable(_) => panic!("aetherfall cannot start: {error}"),
    }
}

/// The Home `add_driver` inserts: the game, the replay it follows, and what opening the save found.
struct HomeStart {
    game: HomeGame,
    replay: Option<HomeReplay>,
    notice: Option<OpenedNotice>,
}

impl HomeStart {
    fn insert_into(mut self, world: &mut World) {
        let mut activity = world.resource_mut::<HomeActivity>();
        self.game.steps = activity.steps.clone();
        if self
            .notice
            .as_ref()
            .is_some_and(|notice| matches!(notice.opened, Opened::SetAside { .. }))
        {
            activity.renames += 1;
        }
        match self.replay {
            Some(replay) => world.insert_resource(replay),
            // The Month that follows a replayed one is played, not replayed.
            None => {
                world.remove_resource::<HomeReplay>();
            }
        }
        if let Some(notice) = self.notice {
            world.insert_resource(notice);
        }
        world.insert_resource(self.game);
    }
}

fn home_data(flags: &Flags) -> Result<HomeData, String> {
    match &flags.data {
        Some(dir) => HomeData::from_dir(dir),
        None => HomeData::builtin(),
    }
    .map_err(|error| error.to_string())
}

fn prepare_home(
    flags: &Flags,
    pack: &HomePack,
    data: HomeData,
    table: &TableLayout,
) -> Result<HomeStart, HomeStartError> {
    table
        .check_plot_count(data.shelf.plots)
        .and_then(|()| table.check_event_places(&data.events))
        .map_err(|error| error.to_string())?;
    let save_path = save_path_in_use(flags);
    match &flags.home_replay {
        Some(path) => start_replay(flags, path, data, pack.installed(), save_path),
        None => open_month(flags, data, pack.installed(), save_path),
    }
}

fn start_replay(
    flags: &Flags,
    path: &Path,
    data: HomeData,
    installed: Option<SlicePack>,
    save_path: PathBuf,
) -> Result<HomeStart, HomeStartError> {
    let recording = new_recording(flags)?;
    let rate = HomeRate::new(data.clock.fast_multiplier);
    let data_hash = data.hash();
    let (log, replay) = read_replay(path).map_err(|error| error.to_string())?;
    if log.data_hash != data_hash {
        warn!(
            "--home-replay: {}: the log was recorded with other data (log {:016x}, loaded {data_hash:016x})",
            path.display(),
            log.data_hash
        );
    }
    let pack = pack_for_log(&log, installed).map_err(HomeStartError::ReplayRefused)?;
    let sim = HomeSim::new(data, &log.setup, pack)
        .map_err(|error| HomeReplayError::new(path, error).to_string())?;
    let game = HomeGame {
        steps: default(),
        new_player_month: false,
        sim,
        log,
        outbox: Vec::new(),
        speed: HomeSpeed::One,
        rate,
        save_path,
        is_never_saved: false,
        recording,
    };
    Ok(HomeStart {
        game,
        replay: Some(replay),
        notice: None,
    })
}

/// A new Month, or the saved one.
fn open_month(
    flags: &Flags,
    data: HomeData,
    pack: Option<SlicePack>,
    save_path: PathBuf,
) -> Result<HomeStart, HomeStartError> {
    let setup = new_setup(flags)?;
    let (sim, opened) = open_home(&save_path, reads_the_save(flags), data, &setup, pack)?;
    if matches!(opened, Opened::Loaded { .. }) {
        return Ok(resume_month(flags, sim, opened, save_path));
    }
    let game = new_game(flags, sim, save_path, new_recording(flags)?);
    let keeps_its_seed = opened == Opened::NewAfterClosed;
    let notice = reads_the_save(flags).then_some(OpenedNotice {
        opened,
        record_ignored: false,
        seed_ignored: keeps_its_seed && flags.age_seed.is_some(),
    });
    Ok(HomeStart {
        game,
        replay: None,
        notice,
    })
}

/// The setup of a home's first Month, on `--age-seed`'s seed or one of its own; a film's is always
/// the same. A later Month keeps the seed of the one before (`month_after`).
fn new_setup(flags: &Flags) -> Result<HomeSetup, String> {
    let film_seed = flags.capture.is_some().then_some(FILM_AGE_SEED);
    let chosen_seed = flags.age_seed.or(film_seed);
    let age_seed = age_seed_for(chosen_seed, unix_nanos()?, std::process::id());
    Ok(HomeSetup {
        fast_from_start: flags.home_debug,
        ..HomeSetup::first_month(age_seed)
    })
}

/// A new Month before its first step, its clock at 1x.
fn new_game(
    flags: &Flags,
    sim: HomeSim,
    save_path: PathBuf,
    recording: Option<HomeRecording>,
) -> HomeGame {
    HomeGame {
        steps: default(),
        // A film's clock stands while it loads, so it must not wait for a first dawn.
        new_player_month: flags.home_script.is_none() && flags.capture.is_none(),
        log: new_log(&sim),
        rate: HomeRate::new(sim.data().clock.fast_multiplier),
        sim,
        outbox: Vec::new(),
        speed: HomeSpeed::One,
        save_path,
        is_never_saved: false,
        recording,
    }
}

const NEXT_MONTH_NOT_RECORDED_LINE: &str =
    "Home: --home-record keeps the closed Month's recording; the new Month is not recorded";

/// The Month after `closed`, which the player closed. No save is read, so neither the closed Month
/// nor a staged one opens again.
///
/// # Errors
/// When no Month can follow `closed`, or the data or the clock cannot be read.
pub(super) fn next_month(
    flags: &Flags,
    closed: &HomeSim,
    pack: &HomePack,
) -> Result<HomeSim, String> {
    month_after(
        closed,
        home_data(flags)?,
        new_setup(flags)?,
        pack.installed(),
    )
}

/// Home on `sim`, the Month after a closed one. It is new however the game was started: a replay is
/// not played a second time, and nothing is written over the closed Month's recording.
fn start_next_month(flags: &Flags, sim: HomeSim) -> HomeStart {
    if flags.home_record.is_some() {
        info!("{NEXT_MONTH_NOT_RECORDED_LINE}");
    }
    if flags.age_seed.is_some() {
        info!("{}", seed_ignored_line(sim.setup().age_seed));
    }
    HomeStart {
        game: new_game(flags, sim, save_path_in_use(flags), None),
        replay: None,
        notice: None,
    }
}

fn paused_game(sim: HomeSim, save_path: PathBuf) -> HomeGame {
    HomeGame {
        steps: default(),
        new_player_month: false,
        log: new_log(&sim),
        rate: HomeRate::new(sim.data().clock.fast_multiplier),
        sim,
        outbox: Vec::new(),
        speed: HomeSpeed::Paused,
        save_path,
        is_never_saved: false,
        recording: None,
    }
}

/// A loaded Month, paused where it was saved. It is never recorded: a `HomeLog` starts from a fresh
/// setup at tick 0, so its log could not be replayed (HA 3.26).
fn resume_month(flags: &Flags, sim: HomeSim, opened: Opened, save_path: PathBuf) -> HomeStart {
    // Only a kept finished Month is ever loaded closed: `open_home` and the slots refuse one.
    let is_never_saved = sim.ledger().closed;
    let game = HomeGame {
        is_never_saved,
        ..paused_game(sim, save_path)
    };
    HomeStart {
        game,
        replay: None,
        notice: Some(OpenedNotice {
            opened,
            record_ignored: flags.home_record.is_some(),
            seed_ignored: flags.age_seed.is_some(),
        }),
    }
}

/// An empty log of `sim`, naming the data and the pack it runs on.
fn new_log(sim: &HomeSim) -> HomeLog {
    let pack_hash = sim.pack().map(|pack| pack.pack.content_hash.clone());
    HomeLog::new(sim.data().hash(), pack_hash, sim.setup().clone())
}

/// The wall clock, read only to seed a new save.
fn unix_nanos() -> Result<u64, String> {
    let since_1970 = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("the clock gives no Age seed: {error}"))?;
    u64::try_from(since_1970.as_nanos())
        .map_err(|error| format!("the clock gives no Age seed: {error}"))
}

fn new_recording(flags: &Flags) -> Result<Option<HomeRecording>, String> {
    flags
        .home_record
        .as_deref()
        .map(HomeRecording::new)
        .transpose()
        .map_err(|error| error.to_string())
}

#[derive(Debug)]
struct HomeReplayError {
    path: PathBuf,
    cause: Box<dyn Error>,
}

impl HomeReplayError {
    fn new(path: &Path, cause: impl Into<Box<dyn Error>>) -> Self {
        Self {
            path: path.to_owned(),
            cause: cause.into(),
        }
    }
}

impl fmt::Display for HomeReplayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "--home-replay: {}: {}", self.path.display(), self.cause)
    }
}

fn read_replay(path: &Path) -> Result<(HomeLog, HomeReplay), HomeReplayError> {
    let text = fs::read_to_string(path).map_err(|error| HomeReplayError::new(path, error))?;
    let log = HomeLog::from_text(&text).map_err(|error| HomeReplayError::new(path, error))?;
    let hashes = path.with_extension("hashes");
    let until = match fs::read_to_string(&hashes) {
        Ok(text) => {
            Some(read_replay_end(&text).map_err(|error| HomeReplayError::new(&hashes, error))?)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(HomeReplayError::new(&hashes, error)),
    };
    Ok((log, HomeReplay { until }))
}

fn read_replay_end(text: &str) -> Result<HomeTick, String> {
    let (_, lines) = read_fixture(text)?;
    let (tick, _) = lines
        .last()
        .and_then(|line| line.split_once(' '))
        .ok_or("expected at least one hash line")?;
    Ok(tick.parse().expect("validated hash tick"))
}

#[cfg(test)]
pub fn build_look(flags: &Flags) -> Result<HomeLook, String> {
    look_for(flags, city::table_for(flags)?)
}

fn look_for(flags: &Flags, table: TableLayout) -> Result<HomeLook, String> {
    let text = match &flags.data {
        Some(dir) => HomeText::from_dir(dir),
        None => HomeText::builtin(),
    }
    .map_err(|error| error.to_string())?;
    Ok(HomeLook { table, text })
}

pub(crate) fn add_driver(app: &mut App, flags: &Flags) -> bool {
    app.init_resource::<HomeActivity>();
    let Some(table) = city::prepare_table(app, flags) else {
        return false;
    };
    let pack = HomePack::load(flags);
    if let Some(line) = pack.refused_line() {
        warn!("{line}");
    }
    if !app.world().contains_resource::<city::NewCity>() {
        // Battle-only wiring and isolated headless fixtures have no streaming phase.
        let data = home_data(flags).unwrap_or_else(|error| refuse_to_start(&error.into()));
        prepare_home(flags, &pack, data, &table)
            .unwrap_or_else(|error| refuse_to_start(&error))
            .insert_into(app.world_mut());
    }
    let look =
        look_for(flags, table).unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
    app.insert_resource(pack)
        .insert_resource(look)
        .add_message::<HomeEventMsg>()
        .add_message::<CradleReached>()
        .add_systems(
            OnEnter(AppState::Menu),
            drop_a_closed_month.run_if(resource_exists::<HomeGame>),
        )
        .add_systems(
            StateTransition,
            open_the_month_for_the_table
                .in_set(TransitionSchedules::<AppState>::default())
                .run_if(in_state(AppState::Home))
                .run_if(city::ready)
                .run_if(not(resource_exists::<HomeGame>).or_else(resource_exists::<ChosenMonth>)),
        )
        .configure_sets(Update, HomeSystems::Input.run_if(not(replaying)))
        .add_systems(
            PreUpdate,
            suppress_replay_preview_shortcuts
                .after(SettingsSystems::Apply)
                .before(SettingsSystems::Actions)
                .run_if(in_state(AppState::Home))
                .run_if(replaying),
        )
        .add_systems(
            OnEnter(AppState::Home),
            pause_on_open_leads
                .run_if(resource_exists::<HomeGame>)
                .run_if(not(replaying)),
        )
        .add_systems(
            FixedUpdate,
            (
                step_home.run_if(not(replaying)),
                step_replay.run_if(replaying),
            )
                .in_set(HomeSystems::Step)
                .run_if(in_state(AppState::Home))
                .run_if(pause_closed)
                .run_if(settings_closed()),
        )
        .add_systems(
            Update,
            log_home_events
                .in_set(HomeSystems::Sync)
                .run_if(in_state(AppState::Home)),
        );
    true
}

/// Slot registration needs only the path, but takes it from HomeGame. Supply a
/// disposable in-memory Month for that call alone. No file or recording is opened.
pub(super) fn register_slots(app: &mut App, flags: &Flags) {
    if app.world().contains_resource::<HomeGame>() {
        super::saved_games::add_saved_games(app);
        return;
    }
    let data = home_data(flags).unwrap_or_else(|error| refuse_to_start(&error.into()));
    let setup = HomeSetup::first_month(0);
    let sim = HomeSim::new(data, &setup, None)
        .unwrap_or_else(|error| refuse_to_start(&error.to_string().into()));
    app.insert_resource(paused_game(sim, save_path_in_use(flags)));
    super::saved_games::add_saved_games(app);
    app.world_mut().remove_resource::<HomeGame>();
}

/// The menu holds no closed `HomeGame` (M14 Task 10, HA 3.16); a Month that is not closed stays,
/// as the Home clock only stops outside Home. Nothing draws the menu yet, so no player is sent
/// there until it is built (B108).
fn drop_a_closed_month(mut commands: Commands, game: Res<HomeGame>) {
    if game.sim.ledger().closed {
        commands.remove_resource::<HomeGame>();
    }
}

/// The Month Home opens on when it is entered again from itself.
#[derive(Resource)]
pub(super) enum ChosenMonth {
    /// The one the player chose to load, read from `path`.
    Read { sim: Box<HomeSim>, path: PathBuf },
    /// The one a start of the game would open.
    AsAtStart,
    /// The new Month that follows the closed one, in the view the player has.
    AfterTheClose { next: Box<HomeSim> },
}

/// Home entered from any state with no `HomeGame` (M14 Task 10, HA 3.26): Home is built as at
/// start-up, from the same flags, pack and save path, so `--continue` reopens the save, and a closed
/// save starts a new Month. Home entered from itself with a `ChosenMonth` opens that one. It runs
/// between leaving the old state and entering Home, so every `OnEnter(Home)` system finds the Month
/// and what opening the save found. Home's build errors are fatal here as at start-up.
fn open_the_month_for_the_table(world: &mut World) {
    let chosen = world.remove_resource::<ChosenMonth>();
    // Under F3's preview the clock of a Month from the Load window would stand still.
    if matches!(
        chosen,
        Some(ChosenMonth::Read { .. } | ChosenMonth::AsAtStart)
    ) {
        world.insert_resource(HomeMode::Live);
    }
    let flags = &world.resource::<GameFlags>().0;
    let start = match chosen {
        Some(ChosenMonth::Read { sim, path }) => {
            let hash = sim.state_hash();
            let opened = Opened::Loaded { path, hash };
            Ok(resume_month(flags, *sim, opened, save_path_in_use(flags)))
        }
        Some(ChosenMonth::AfterTheClose { next }) => Ok(start_next_month(flags, *next)),
        Some(ChosenMonth::AsAtStart) | None => home_data(flags)
            .map_err(HomeStartError::from)
            .and_then(|data| {
                prepare_home(
                    flags,
                    world.resource::<HomePack>(),
                    data,
                    &world.resource::<HomeLook>().table,
                )
            }),
    };
    start
        .unwrap_or_else(|error| refuse_to_start(&error))
        .insert_into(world);
    forget_the_old_month(world);
}

/// What the app keeps about a Month outside its `HomeGame` and its scene goes with that Month.
fn forget_the_old_month(world: &mut World) {
    reset::<HomeAlerts>(world);
    reset::<HomeSelection>(world);
    reset::<KiteLifetime>(world);
    reset::<FlyQueue>(world);
    reset::<PreviousSpeed>(world);
    reset::<FreeUseLater>(world);
    reset::<MonthView>(world);
    reset::<Hint>(world);
    reset::<CostsHeard>(world);
}

fn reset<R: Resource<Mutability = Mutable> + Default>(world: &mut World) {
    if let Some(mut kept) = world.get_resource_mut::<R>() {
        *kept = R::default();
    }
}

fn suppress_replay_preview_shortcuts(mut keys: ResMut<ButtonInput<KeyCode>>) {
    // Rock City reads these raw shortcuts outside HomeSystems::Input.
    keys.clear_just_pressed(KeyCode::F5);
    keys.clear_just_pressed(KeyCode::F9);
}

/// Home entered with the card of a Trial open, its leads or its choice, after a load or back from the
/// menu, waits for the player as it did when the card opened (H23).
pub(super) fn pause_on_open_leads(mut game: ResMut<HomeGame>) {
    if game.speed != HomeSpeed::Paused && trial_card_open(&game.sim) {
        game.pause_for_the_player();
    }
}

fn trial_card_open(sim: &HomeSim) -> bool {
    let prompts = &sim.ledger().prompts;
    prompts
        .iter()
        .any(|prompt| matches!(prompt, Prompt::Leads { .. } | Prompt::Trial { .. }))
}

/// Steps Home and hands each due save to the writer. The Rock City preview and a replay have no
/// `SaveWriter`, so they write no save. A `Called` raised by either path, a step or the held apply
/// while paused, starts the run to the gate in the same frame (Decision M12-8).
fn step_home(
    mut game: ResMut<HomeGame>,
    mut writer: Option<ResMut<SaveWriter>>,
    mut alerts: Option<ResMut<HomeAlerts>>,
    look: Res<HomeLook>,
    mut messages: MessageWriter<HomeEventMsg>,
    mut arrivals: MessageWriter<CradleReached>,
) {
    let logged = game.log.commands.len();
    let called = if game.speed == HomeSpeed::Paused {
        if game.outbox.is_empty() {
            return;
        }
        apply_the_held_outbox(&mut game, writer.as_deref_mut(), &mut messages)
    } else {
        // Advancing the fractional clock alone changes nothing the HUD can display.
        let due = game.bypass_change_detection().steps_due();
        if due == 0 {
            return;
        }
        step_the_due_ticks(&mut game, writer.as_deref_mut(), &mut messages, due)
    };
    if called {
        run_to_gate(&mut game, &mut messages);
    }
    // The gate card's "Go to the Cradle" raises no `Called`: only the log tells of it.
    let went = called || starts_again(&game.log.commands[logged..]);
    let Some(writer) = writer.as_deref_mut().filter(|_| went) else {
        return;
    };
    // The save the Weighing is played from (R6, HA 3.16): written here and now, before anything
    // can leave Home. A failed write has raised its alert, and Home keeps running at the gate.
    let written = write_the_save_now(&game, writer, alerts.as_deref_mut(), &look.text);
    if game.sim.ledger().prompts.contains(&Prompt::AwaitResult) {
        arrivals.write(match written {
            Ok(()) => CradleReached::GateSaved,
            Err(_) => CradleReached::GateNotSaved,
        });
    }
}

fn starts_again(commands: &[HomeCommand]) -> bool {
    commands
        .iter()
        .any(|command| command.action == HomeAction::StartWeighing)
}

/// M10's held apply: an action given while paused applies at once, with no step and no hash
/// line. Returns whether it raised `Called`.
fn apply_the_held_outbox(
    game: &mut HomeGame,
    writer: Option<&mut SaveWriter>,
    messages: &mut MessageWriter<HomeEventMsg>,
) -> bool {
    game.apply_held(messages);
    after_the_step(game, writer);
    raised_called(game.sim.events())
}

/// The home ticks `HomeRate` owes this fixed step, one `step_once` each, until a prompt pauses
/// Home or a step raises `Called`. Returns whether one did.
fn step_the_due_ticks(
    game: &mut HomeGame,
    mut writer: Option<&mut SaveWriter>,
    messages: &mut MessageWriter<HomeEventMsg>,
    due: u32,
) -> bool {
    for _ in 0..due {
        let called = step_once(game, messages);
        after_the_step(game, writer.as_deref_mut());
        if called {
            return true;
        }
        if game.opened_a_pausing_prompt() || game.proved_research() {
            game.pause_for_the_player();
            break;
        }
    }
    false
}

/// One home tick, the driver's whole per-tick body (Decision M12-8, Addition A17): the outbox
/// stamped with the tick and pushed on the log, the step, one `HomeEventMsg` per event, the
/// `Home <tick> hash` line after `hash_line_after`'s rule and the record. Returns whether the
/// step raised `Called`.
fn step_once(game: &mut HomeGame, messages: &mut MessageWriter<HomeEventMsg>) -> bool {
    game.step(messages);
    raised_called(game.sim.events())
}

/// The rest of the Weighing's day in one frame, whatever the speed: `step_once` until the gate
/// holds the clock, at most a day of ticks. Every tick sends its events and writes its hash and
/// record lines as at any speed, so a recorded log replays headless (HA 3.26).
fn run_to_gate(game: &mut HomeGame, messages: &mut MessageWriter<HomeEventMsg>) {
    let mut steps = 0;
    while !game.sim.blocked() && steps < TICKS_PER_DAY {
        step_once(game, messages);
        steps += 1;
    }
    if !game.sim.ledger().prompts.contains(&Prompt::AwaitResult) {
        warn!(
            "Home: the run to the Weighing gate stopped at tick {} without the gate: {:?}",
            game.sim.tick(),
            game.sim.ledger().prompts
        );
    }
}

/// Writes Home's save here and now, after any write in flight. A failed write is one alert, and
/// its error is returned so the caller can stay in Home. A finished Month that is only looked at
/// is never written.
pub(super) fn write_the_save_now(
    game: &HomeGame,
    writer: &mut SaveWriter,
    alerts: Option<&mut HomeAlerts>,
    text: &HomeText,
) -> Result<(), SaveError> {
    if game.is_never_saved {
        return Ok(());
    }
    let tick = game.sim.tick();
    writer.flush(game.save_job()).inspect_err(|error| {
        if let Some(alerts) = alerts {
            alert_save_failed(alerts, text, tick, error);
        }
    })
}

fn raised_called(events: &[HomeEvent]) -> bool {
    events.contains(&HomeEvent::Called)
}

/// What follows every step and held apply: the save that fell due goes to the writer, and a
/// closed Month's summary goes to the log.
fn after_the_step(game: &HomeGame, writer: Option<&mut SaveWriter>) {
    submit_a_due_save(game, writer);
    log_the_summary_of_a_closed_month(&game.sim);
}

/// A day began, or the Month closed, and the step only turns the save into text; the writer
/// writes it off the step (HA 3.16, H8). The first dawn is skipped: its save would only hold a
/// new Month. The gate's save is written by `step_home` after the run to the gate.
fn submit_a_due_save(game: &HomeGame, writer: Option<&mut SaveWriter>) {
    let Some(writer) = writer else {
        return;
    };
    if save_falls_due(game.sim.events()) {
        writer.submit(game.save_job());
    }
}

fn save_falls_due(events: &[HomeEvent]) -> bool {
    events.iter().any(|event| {
        matches!(event, HomeEvent::DayBegan { day } if *day > 1) || *event == HomeEvent::MonthClosed
    })
}

fn log_the_summary_of_a_closed_month(sim: &HomeSim) {
    for line in closed_month_log_lines(sim) {
        info!("{line}");
    }
}

/// "Home summary: <line>" for each of `summary_lines` after the step that closed the Month (HA
/// 3.12), and none after any other: a closed Month raises no event again.
fn closed_month_log_lines(sim: &HomeSim) -> Vec<String> {
    if !sim.events().contains(&HomeEvent::MonthClosed) {
        return Vec::new();
    }
    let summary = sim.summary().expect("a closed Month has its summary");
    summary_lines(&summary)
        .iter()
        .map(|line| format!("Home summary: {line}"))
        .collect()
}

#[derive(Default)]
struct ReplayProgress {
    attempted: Option<HomeTick>,
    finished: bool,
}

fn step_replay(
    mut game: ResMut<HomeGame>,
    replay: Res<HomeReplay>,
    mut progress: Local<ReplayProgress>,
    mut messages: MessageWriter<HomeEventMsg>,
) {
    if !game.outbox.is_empty() {
        game.outbox.clear();
    }
    if progress.finished {
        return;
    }
    for _ in 0..game.bypass_change_detection().steps_due() {
        let tick = game.sim.tick();
        if replay.until == Some(tick) || progress.attempted == Some(tick) {
            break;
        }
        // A blocking prompt can hold the tick after its recorded commands were consumed.
        progress.attempted = Some(tick);
        game.replay_step(&mut messages);
        log_the_summary_of_a_closed_month(&game.sim);
    }
    let tick = game.sim.tick();
    if replay.until == Some(tick) {
        game.speed = HomeSpeed::Paused;
        progress.finished = true;
        info!("Home replay done {tick}");
    }
}

impl HomeGame {
    pub(super) fn is_never_saved(&self) -> bool {
        self.is_never_saved
    }

    /// Writes nothing more of this Month, or a deleted one would come back.
    pub(super) fn save_no_more(&mut self) {
        self.is_never_saved = true;
    }

    /// The save of Home as it stands now, ready for the writer.
    pub fn save_job(&self) -> SaveJob {
        SaveJob {
            path: self.save_path.clone(),
            text: save_text(&self.sim.save()),
            tick: self.sim.tick(),
            hash: self.sim.state_hash(),
            rules: self.sim.shared_data(),
        }
    }

    fn steps_due(&mut self) -> u32 {
        self.rate.advance(self.speed)
    }

    pub(super) fn step(&mut self, messages: &mut MessageWriter<HomeEventMsg>) {
        let tick = self.sim.tick();
        let first = self.log_outbox(tick);
        // A prompt can hold the same tick across several steps. Apply each live action once.
        self.steps.fetch_add(1, Ordering::Relaxed);
        self.sim.step(&self.log.commands[first..]);
        self.finish_step(tick, messages);
    }

    fn replay_step(&mut self, messages: &mut MessageWriter<HomeEventMsg>) {
        let tick = self.sim.tick();
        self.steps.fetch_add(1, Ordering::Relaxed);
        self.sim.step(self.log.for_tick(tick));
        self.finish_step(tick, messages);
    }

    pub(super) fn apply_held(&mut self, messages: &mut MessageWriter<HomeEventMsg>) {
        let tick = self.sim.tick();
        let first = self.log_outbox(tick);
        self.sim.apply_held(&self.log.commands[first..]);
        self.emit_events(tick, messages);
    }

    /// Whether the last step opened a prompt that does not hold the clock but waits for the
    /// player: the Tender card, the leads at a question's Trial (M16), the choice at a topic's Trial
    /// (H3), or the free-use buttons once the lamp is out (M14).
    fn opened_a_pausing_prompt(&self) -> bool {
        self.sim.events().iter().any(|event| {
            matches!(
                event,
                HomeEvent::PromptOpened(
                    Prompt::Tender | Prompt::FreeUse | Prompt::Leads { .. } | Prompt::Trial { .. }
                )
            )
        })
    }

    /// Whether the last step finished a Research project: Long Count's proof in M10.
    fn proved_research(&self) -> bool {
        finishes_research(self.sim.events())
    }

    /// Live Home pauses itself on the Tender, Trial and free-use prompts and on a Research proof, so
    /// the player can read the card and see the proof (HA H23). A replay never pauses itself.
    fn pause_for_the_player(&mut self) {
        self.speed = HomeSpeed::Paused;
        info!("Home speed: paused");
    }

    fn log_outbox(&mut self, tick: HomeTick) -> usize {
        let first = self.log.commands.len();
        for action in self.outbox.drain(..) {
            self.log.push(HomeCommand { tick, action });
        }
        first
    }

    fn finish_step(&mut self, tick: HomeTick, messages: &mut MessageWriter<HomeEventMsg>) {
        self.emit_events(tick, messages);
        if let Some(hash) = home_hash_after(&self.sim, tick) {
            info!("{}", home_hash_line(&hash));
            if let Some(recording) = &mut self.recording {
                recording.record(&self.log, hash);
            }
        }
    }

    fn emit_events(&self, tick: HomeTick, messages: &mut MessageWriter<HomeEventMsg>) {
        for event in self.sim.events() {
            messages.write(HomeEventMsg {
                tick,
                event: event.clone(),
            });
        }
    }
}

fn finishes_research(events: &[HomeEvent]) -> bool {
    events.iter().any(|event| {
        matches!(
            event,
            HomeEvent::ProjectDone {
                job: Job::Research { .. },
                ..
            }
        )
    })
}

fn home_hash_after(sim: &HomeSim, before: HomeTick) -> Option<String> {
    let tick = sim.tick();
    (tick > before && tick.is_multiple_of(sim.data().clock.hash_every_ticks))
        .then(|| hash_line(tick, sim.state_hash()))
}

fn home_hash_line(hash_line: &str) -> String {
    let (tick, hash) = hash_line.split_once(' ').expect("formatted hash line");
    format!("Home {tick} hash {hash}")
}

struct HomeRecording {
    path: PathBuf,
    hashes: Vec<String>,
}

impl HomeRecording {
    fn new(path: &Path) -> io::Result<Self> {
        if path == path.with_extension("hashes") {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "--home-record: {} would overwrite its command log with the hashes",
                    path.display()
                ),
            ));
        }
        Ok(Self {
            path: path.to_owned(),
            hashes: Vec::new(),
        })
    }

    fn record(&mut self, log: &HomeLog, hash: String) {
        self.hashes.push(hash);
        if let Err(error) = self.publish(log) {
            warn!(
                "--home-record: could not write {} and its hashes: {error}",
                self.path.display()
            );
        }
    }

    fn publish(&self, log: &HomeLog) -> io::Result<()> {
        let mut staging = RecordingStage::new(&self.path)?;
        let next_log = staging.directory.join("log");
        let next_hashes = staging.directory.join("hashes");
        let previous_log = staging.directory.join("previous");
        fs::write(&next_log, log.to_text())?;
        fs::write(&next_hashes, home_hashes_text(&self.hashes))?;
        let previous = match fs::copy(&self.path, &previous_log) {
            Ok(_) => Some(previous_log),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        fs::rename(next_log, &self.path)?;
        if let Err(error) = fs::rename(next_hashes, self.path.with_extension("hashes")) {
            let restored = match &previous {
                Some(path) => fs::rename(path, &self.path),
                None => fs::remove_file(&self.path),
            };
            if let Err(restore_error) = restored {
                staging.keep = previous.is_some();
                warn!(
                    "--home-record: could not restore {}: {restore_error}; staging at {}",
                    self.path.display(),
                    staging.directory.display()
                );
            }
            return Err(error);
        }
        Ok(())
    }
}

struct RecordingStage {
    directory: PathBuf,
    keep: bool,
}

impl RecordingStage {
    fn new(destination: &Path) -> io::Result<Self> {
        static NEXT_STAGE: AtomicU64 = AtomicU64::new(0);
        loop {
            let id = NEXT_STAGE.fetch_add(1, Ordering::Relaxed);
            let directory =
                destination.with_file_name(format!(".aetherfall-home-{}-{id}", std::process::id()));
            if directory == destination {
                continue;
            }
            match fs::create_dir(&directory) {
                Ok(()) => {
                    return Ok(Self {
                        directory,
                        keep: false,
                    });
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
    }
}

impl Drop for RecordingStage {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_dir_all(&self.directory);
        }
    }
}

/// Writes the save off the step (HA 3.16): at most one write is in flight on the `IoTaskPool`, and
/// a save that falls due meanwhile replaces `queued`, so the newest text is the last one written.
#[derive(Resource, Default)]
pub struct SaveWriter {
    writes: Arc<AtomicU64>,
    in_flight: Option<(SaveJob, Task<Result<(), SaveError>>)>,
    queued: Option<SaveJob>,
    stopped: bool,
}

impl SaveWriter {
    /// Queues `job` in place of any queued one; never touches the disk.
    pub fn submit(&mut self, job: SaveJob) {
        if !self.stopped {
            self.queued = Some(job);
        }
    }

    /// Polls the write in flight; once it has ended, returns its job and result and starts the
    /// queued job on the `IoTaskPool`.
    pub fn start_next(&mut self) -> Option<(SaveJob, Result<(), SaveError>)> {
        let finished = self.take_finished();
        if self.in_flight.is_none()
            && let Some(job) = self.queued.take()
        {
            self.in_flight = Some(start_write(job, self.writes.clone()));
        }
        finished
    }

    /// Waits for the write in flight, drops `queued` (the job is newer) and writes `job` here and
    /// now, logging both writes' lines before it returns.
    pub fn flush(&mut self, job: SaveJob) -> Result<(), SaveError> {
        if self.stopped {
            return Err(SaveError::NotWritten("Rock City is unavailable".into()));
        }
        self.settle();
        let result = write_home_save(&job, &self.writes);
        log_written(&job, &result);
        result
    }

    /// Waits for the write in flight, logging its line, and drops `queued`.
    pub(super) fn settle(&mut self) {
        self.finish_the_write_in_flight();
        self.queued = None;
    }

    /// Lets no write of the Month with `hash` come later: the player deletes it.
    pub(super) fn forget(&mut self, hash: u64) {
        self.finish_the_write_in_flight();
        self.queued.take_if(|job| job.hash == hash);
    }

    /// Waits for the write in flight, if there is one, and logs its line.
    pub(super) fn finish_the_write_in_flight(&mut self) {
        if let Some((job, task)) = self.in_flight.take() {
            log_written(&job, &block_on(task));
        }
    }

    /// Terminal city loss. Unlike settling a Month change, cancel even a dispatched
    /// task if it hasn't started. The disk operation runs in one poll, so cancellation
    /// waits for an active write (including its counter and rename) to finish.
    pub(super) async fn stop(&mut self) {
        self.stopped = true;
        self.queued = None;
        if let Some((job, task)) = self.in_flight.take()
            && let Some(result) = task.cancel().await
        {
            log_written(&job, &result);
        }
    }

    fn take_finished(&mut self) -> Option<(SaveJob, Result<(), SaveError>)> {
        let (_, task) = self.in_flight.as_mut()?;
        let result = block_on(poll_once(task))?;
        let (job, _) = self.in_flight.take()?;
        Some((job, result))
    }
}

fn start_write(job: SaveJob, writes: Arc<AtomicU64>) -> (SaveJob, Task<Result<(), SaveError>>) {
    let pending = job.clone();
    let task = IoTaskPool::get().spawn(async move { write_home_save(&pending, &writes) });
    (job, task)
}

/// The one place that replaces the save file, so a finished Month in it, or a list of past days
/// that this game cannot read, is kept here first.
fn write_home_save(job: &SaveJob, writes: &AtomicU64) -> Result<(), SaveError> {
    writes.fetch_add(1, Ordering::Relaxed);
    save_on_disk::keep_before_replacing(&job.path, &job.rules)?;
    write_save_text(&job.path, &job.text).map_err(SaveError::NotWritten)
}

fn log_written(job: &SaveJob, result: &Result<(), SaveError>) {
    let line = written_line(job, result);
    match result {
        Ok(()) => info!("{line}"),
        Err(_) => warn!("{line}"),
    }
}

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct DriveSaves;

/// Registers the save points' writer, its quit save and the notice of what opening found, for
/// live Home play (`writes_the_save`). The quit save runs in `OnAppExitSystems`, after
/// `bevy_window` sends a closed window's `AppExit` in `Last`, so closing the window saves too.
pub(crate) fn add_save_writer(app: &mut App) {
    let writes = app.world().resource::<HomeActivity>().writes.clone();
    app.insert_resource(SaveWriter {
        writes,
        ..default()
    })
    .add_systems(
        OnEnter(AppState::Home),
        tell_what_opening_found.run_if(resource_exists::<OpenedNotice>),
    )
    .add_systems(
        Last,
        (drive_save_writer, save_on_quit.in_set(OnAppExitSystems))
            .chain()
            .in_set(DriveSaves)
            .run_if(city::ready)
            .run_if(in_state(AppState::Home)),
    );
}

/// Logs a finished write and starts the queued one.
fn drive_save_writer(
    mut writer: ResMut<SaveWriter>,
    look: Res<HomeLook>,
    mut alerts: ResMut<HomeAlerts>,
) {
    if let Some((job, result)) = writer.start_next() {
        log_written(&job, &result);
        if let Err(error) = result {
            alert_save_failed(&mut alerts, &look.text, job.tick, &error);
        }
    }
}

/// Quitting from Home writes the save as it stands, after any older write in flight.
fn save_on_quit(
    mut exits: MessageReader<AppExit>,
    game: Res<HomeGame>,
    mut writer: ResMut<SaveWriter>,
    look: Res<HomeLook>,
    mut alerts: ResMut<HomeAlerts>,
) {
    if exits.is_empty() {
        return;
    }
    exits.clear();
    // A failed write has raised its alert, and there is no Home left to stay in.
    let _alerted = write_the_save_now(&game, &mut writer, Some(&mut alerts), &look.text);
}

/// A failed write is one alert; Home keeps running.
pub(super) fn alert_save_failed(
    alerts: &mut HomeAlerts,
    text: &HomeText,
    tick: HomeTick,
    error: &SaveError,
) {
    raise_alert(alerts, save_failed_line(error, text), day_of(tick));
}

/// No Month can follow the finished one for `error`; it stays on the screen.
pub(super) fn alert_no_next_month(
    alerts: &mut HomeAlerts,
    text: &HomeText,
    tick: HomeTick,
    error: &str,
) {
    raise_alert(alerts, no_next_month_line(error, text), day_of(tick));
}

fn raise_alert(alerts: &mut HomeAlerts, text: String, day: Day) {
    // The alert kinds are the HUD's (M11); a save alert is told like a prompt's, with no place.
    let alert = Alert {
        kind: AlertKind::Prompt,
        text,
        place: None,
        day,
    };
    info!("Home alert {}: {}", alert.kind.name(), alert.text);
    alerts.0.push(alert);
}

/// Logs the loaded save, alerts a list of past days that could not be read with it and marks a gate
/// save for the "Weighing was not finished" card, logs a closed save that started a new Month,
/// alerts a set-aside save and logs an ignored `--home-record` or `--age-seed`, once.
fn tell_what_opening_found(
    mut commands: Commands,
    notice: Res<OpenedNotice>,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    mut alerts: ResMut<HomeAlerts>,
    mut at_the_gate: ResMut<LoadedAtTheGate>,
) {
    match &notice.opened {
        Opened::New => {}
        Opened::Loaded { path, hash } => {
            info!("{}", loaded_line(game.sim.tick(), path, *hash));
            tell_unread_days(&mut alerts, &look.text, &game.sim, path);
            *at_the_gate = LoadedAtTheGate::opened_on(&game.sim);
        }
        Opened::NewAfterClosed => info!("{NEW_AFTER_CLOSED_LINE}"),
        Opened::SetAside { bad, reason } => {
            warn!("Home: {reason}; it was kept as {}", bad.display());
            raise_alert(&mut alerts, set_aside_line(bad, &look.text), game.sim.day());
        }
    }
    if notice.record_ignored {
        info!("{RECORD_IGNORED_LINE}");
    }
    if notice.seed_ignored {
        info!("{}", seed_ignored_line(game.sim.setup().age_seed));
    }
    commands.remove_resource::<OpenedNotice>();
}

/// Logs and alerts that the list of past days saved at `path` with the Month of `sim` was refused, if
/// it was.
fn tell_unread_days(alerts: &mut HomeAlerts, text: &HomeText, sim: &HomeSim, path: &Path) {
    let Some(misfit) = sim.refused_day_book() else {
        return;
    };
    let unread = UnreadDays::of(sim);
    warn!("{}", unread.log_line(path, misfit));
    raise_alert(alerts, text.line(unread.alert()).to_owned(), sim.day());
}

fn home_event_line(tick: HomeTick, event: &HomeEvent) -> String {
    format!("Home {tick}: {event:?}")
}

fn log_home_events(mut events: MessageReader<HomeEventMsg>) {
    for HomeEventMsg { tick, event } in events.read() {
        info!("{}", home_event_line(*tick, event));
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use af_cards::testkit::test_pack;
    use af_home::{
        command::HomeRefusal,
        ids::{BenchId, PlotId, ProjectId},
        jobs::JobChoice,
        ledger::DiscoveryState,
        rate::FIXED_STEPS_PER_HOME_TICK,
        save::read_save,
        testkit::{home_with, run_to_tick, start_day1},
        time::{dawn_of, dusk_of},
        trace::{HOME_LAYOUT_VERSION, replay_steps, run_log},
    };
    use af_sim::fixed::aether;
    use bevy::{
        ecs::{message::MessageCursor, schedule::SingleThreadedExecutor},
        input_focus::InputFocus,
        time::TimeUpdateStrategy,
        ui::InteractionDisabled,
        ui_widgets::Activate,
    };
    use gt_settings::SettingsOpen;

    use super::*;
    use crate::home::HomeScene;
    use crate::{
        args,
        driver::{self as battle, build_match},
        home::{
            add_home,
            cards::card_homes::staged_at,
            cards::{CallBanner, StoryBox, WeighingNotFinishedCard},
            finished_months, home_app_with,
            input::fast_speed_lock_line,
            library::question_homes::at_the_trial,
            reach_tick,
            save_slot::saved_line,
        },
        tests::{
            FRAME, Scratch, base_app, close_the_window_in_last, launch_app_with, logged_by, tap,
        },
        ui_theme::add_ui_theme,
    };

    const LONG_COUNT_LOG: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../af_home/tests/fixtures/long_count_day10.log"
    );
    const LONG_COUNT_END: HomeTick = 2_400;
    const FREE_USE_CLOSE_LOG: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../af_home/tests/fixtures/free_use_close.log"
    );
    /// The tick `free_use_close` closes the Month at, after the Close prompt of the last dawn.
    const FREE_USE_CLOSE: HomeTick = 10_801;
    /// The tick after Long Count's proof at the dusk of day 10, when the Tender card is open.
    const TENDER_OPEN: HomeTick = 2_341;

    fn flags(args: &[&str]) -> Flags {
        args::parse(&args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>()).unwrap()
    }

    fn home_app(scratch: &Scratch, extra: &[&str]) -> App {
        home_app_at(
            &scratch.0.join("save.ron"),
            scratch,
            &["--home", "--new"],
            extra,
        )
    }

    /// A live Home app with its save at `save`, started with `start` (nothing more, or `--home` and
    /// `--new` or `--continue`), entered once.
    fn home_app_at(save: &Path, scratch: &Scratch, start: &[&str], extra: &[&str]) -> App {
        let home = ["--home-save", save.to_str().unwrap()];
        let args = [start, &home[..], extra].concat();
        let flags = flags(&args);
        let mut app = base_app(scratch, &args);
        app.insert_state(AppState::Loading)
            .insert_resource(build_match(&flags).unwrap());
        battle::add_driver(&mut app, &flags);
        add_ui_theme(&mut app);
        add_home(&mut app, &flags);
        app.update();
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Home);
        app.update();
        app
    }

    fn game(app: &App) -> &HomeGame {
        app.world().resource::<HomeGame>()
    }

    /// Home as `add_driver` prepares it from `args`.
    fn prepared(args: &[&str]) -> Result<HomeStart, HomeStartError> {
        let flags = flags(args);
        prepare_home(
            &flags,
            &HomePack::load(&flags),
            home_data(&flags)?,
            &city::table_for(&flags)?,
        )
    }

    /// The pack the app runs on with no `--pack`.
    fn installed() -> Option<SlicePack> {
        builtin_slice().ok()
    }

    /// The hash lines of a headless run of `log` on the pack its header names.
    fn headless_hashes(data: HomeData, log: &HomeLog, until: HomeTick) -> Vec<String> {
        let pack = pack_for_log(log, installed()).unwrap();
        run_log(data, pack, log, until)
    }

    /// The staged log `data/home/saves/<name>.log` replayed to `until` on the pack its header
    /// names.
    fn replayed_staged_log(name: &str, until: HomeTick) -> (HomeSim, HomeLog) {
        let path = Path::new(STAGED_SAVES).join(format!("{name}.log"));
        let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let log = HomeLog::from_text(&text).unwrap();
        let pack = pack_for_log(&log, installed()).unwrap();
        let mut sim = HomeSim::new(HomeData::builtin().unwrap(), &log.setup, pack).unwrap();
        replay_steps(&mut sim, &log, until, |_, _| {});
        (sim, log)
    }

    fn frames(app: &mut App, count: u32) {
        for _ in 0..count {
            app.update();
        }
    }

    fn enqueue(app: &mut App, action: HomeAction) {
        app.world_mut()
            .resource_mut::<HomeGame>()
            .outbox
            .push(action);
    }

    fn set_speed(app: &mut App, speed: HomeSpeed) {
        app.world_mut().resource_mut::<HomeGame>().speed = speed;
    }

    /// Long Count's Trial asks its choice at the dawn of day 5, and home pauses for the player.
    fn resume_after_the_trial_pause(app: &mut App) {
        reach_tick(app, dawn_of(5) + 1);
        assert_eq!(game(app).speed, HomeSpeed::Paused);
        set_speed(app, HomeSpeed::One);
    }

    /// Long Count's proof opens the Tender prompt and home pauses itself until the player resumes.
    fn resume_after_the_tender_pause(app: &mut App) {
        reach_tick(app, TENDER_OPEN);
        assert_eq!(game(app).speed, HomeSpeed::Paused);
        frames(app, 20);
        assert_eq!(game(app).sim.tick(), TENDER_OPEN);
        set_speed(app, HomeSpeed::One);
    }

    /// Without Long Count on its Bench nothing is proved at the dusk of day 10,
    /// so no Tender card opens and home keeps its speed through `TENDER_OPEN`.
    fn run_past_dusk_ten_without_a_tender_pause(app: &mut App) {
        reach_tick(app, TENDER_OPEN);
        assert_eq!(game(app).speed, HomeSpeed::One);
        assert!(!game(app).sim.ledger().prompts.contains(&Prompt::Tender));
    }

    fn begin(app: &mut App) {
        reach_tick(app, 1);
        assert!(game(app).sim.blocked());
        enqueue(app, HomeAction::Dismiss(Prompt::StartCard));
        reach_tick(app, 2);
    }

    /// The tick whose step proves Long Count: the dusk of day 10.
    fn long_count_proof_step() -> HomeTick {
        dusk_of(10)
    }

    #[test]
    fn only_a_finished_research_project_is_a_proof() {
        let proof = HomeEvent::ProjectDone {
            project: ProjectId(0),
            job: Job::Research {
                discovery: "PLA-2c".into(),
            },
        };
        let nets = HomeEvent::ProjectDone {
            project: ProjectId(1),
            job: Job::MendingNets,
        };
        assert!(finishes_research(&[nets.clone(), proof]));
        assert!(!finishes_research(&[nets, HomeEvent::DayBegan { day: 10 }]));
    }

    #[test]
    fn the_proof_pauses_the_home_clock() {
        let proof_step = long_count_proof_step();
        let mut sim = af_home::testkit::home();
        start_day1(&mut sim);
        run_to_tick(&mut sim, proof_step);
        let mut app = home_app_with(sim);
        set_speed(&mut app, HomeSpeed::One);

        reach_tick(&mut app, proof_step + 1);
        assert_eq!(game(&app).speed, HomeSpeed::Paused);
        frames(&mut app, 20);
        assert_eq!(game(&app).sim.tick(), proof_step + 1);
    }

    /// The staged save `free_use_d46`'s log replayed to the dawn of day 46, one step before the lamp
    /// goes out and the free-use buttons open.
    fn before_the_free_use() -> HomeSim {
        let (sim, _) = replayed_staged_log("free_use_d46", dawn_of(46));
        assert_eq!(sim.tick(), dawn_of(46));
        assert!(!sim.ledger().prompts.contains(&Prompt::FreeUse));
        sim
    }

    #[test]
    fn the_free_use_prompt_pauses_the_clock() {
        let lamp_out = dawn_of(46);
        let mut app = home_app_with(before_the_free_use());
        set_speed(&mut app, HomeSpeed::One);

        reach_tick(&mut app, lamp_out + 1);
        assert!(
            game(&app)
                .sim
                .events()
                .contains(&HomeEvent::PromptOpened(Prompt::FreeUse))
        );
        assert_eq!(game(&app).speed, HomeSpeed::Paused);
    }

    #[test]
    fn entering_home_with_the_leads_open_pauses_the_clock() {
        let mut app = home_app_with(at_the_trial(test_pack()));
        set_speed(&mut app, HomeSpeed::One);
        for state in [AppState::Match, AppState::Home] {
            app.world_mut()
                .resource_mut::<NextState<AppState>>()
                .set(state);
            app.update();
        }
        assert_eq!(game(&app).speed, HomeSpeed::Paused);
    }

    #[test]
    fn a_topics_trial_pauses_the_clock_when_it_opens_and_when_home_is_entered() {
        let mut app = home_app_with(staged_at(dawn_of(5) - 1));
        set_speed(&mut app, HomeSpeed::One);
        reach_tick(&mut app, dawn_of(5) + 1);
        assert!(trial_card_open(&game(&app).sim));
        assert_eq!(game(&app).speed, HomeSpeed::Paused);

        set_speed(&mut app, HomeSpeed::One);
        for state in [AppState::Match, AppState::Home] {
            app.world_mut()
                .resource_mut::<NextState<AppState>>()
                .set(state);
            app.update();
        }
        assert_eq!(game(&app).speed, HomeSpeed::Paused);
    }

    #[test]
    fn the_proof_does_not_pause_a_replay() {
        let scratch = Scratch::new("home-replay-proof");
        let mut app = home_app(&scratch, &["--home-replay", LONG_COUNT_LOG]);
        let after_the_proof = long_count_proof_step() + 1;

        reach_tick(&mut app, after_the_proof);
        let long_count = &game(&app).sim.data().jobs.research.topics[0].discovery;
        assert_eq!(
            game(&app).sim.ledger().discoveries.get(long_count),
            Some(&DiscoveryState::Proved)
        );
        assert_eq!(game(&app).speed, HomeSpeed::One);
        reach_tick(&mut app, after_the_proof + 1);
    }

    #[test]
    fn the_start_card_holds_the_clock_until_begin() {
        let scratch = Scratch::new("home-start-card");
        let mut app = home_app(&scratch, &[]);
        frames(&mut app, 200);
        begin(&mut app);
        assert_eq!(
            game(&app).log.commands,
            [HomeCommand {
                tick: 1,
                action: HomeAction::Dismiss(Prompt::StartCard),
            }]
        );
        assert_eq!(game(&app).save_path, scratch.0.join("save.ron"));
        assert!(!game(&app).save_path.exists());
    }

    #[test]
    fn sixty_seconds_at_1x_is_one_home_day() {
        let scratch = Scratch::new("home-day-normal");
        let mut app = home_app(&scratch, &[]);
        begin(&mut app);
        frames(&mut app, 1200);
        assert_eq!((game(&app).sim.tick(), game(&app).sim.day()), (242, 2));
    }

    #[test]
    fn at_3x_a_day_takes_twenty_seconds() {
        let scratch = Scratch::new("home-day-fast");
        let mut app = home_app(&scratch, &["--home-debug"]);
        begin(&mut app);
        tap(&mut app, KeyCode::Equal);
        assert_eq!(game(&app).speed, HomeSpeed::Three);
        let tick = game(&app).sim.tick();
        frames(&mut app, 400);
        assert_eq!(game(&app).sim.tick(), tick + 240);
    }

    #[test]
    fn the_faster_key_is_refused_before_day_16_without_home_debug() {
        let scratch = Scratch::new("home-speed-locked");
        let mut app = home_app(&scratch, &[]);
        begin(&mut app);
        tap(&mut app, KeyCode::Equal);
        assert_eq!(
            fast_speed_lock_line(&game(&app).sim).as_deref(),
            Some("Home speed: 3x is locked until day 16")
        );
        assert_eq!(game(&app).speed, HomeSpeed::One);
    }

    #[test]
    fn space_pauses_and_resumes_at_the_last_speed() {
        let scratch = Scratch::new("home-speed-pause");
        let mut app = home_app(&scratch, &["--home-debug"]);
        begin(&mut app);
        tap(&mut app, KeyCode::Equal);
        tap(&mut app, KeyCode::Space);
        assert_eq!(game(&app).speed, HomeSpeed::Paused);
        enqueue(&mut app, HomeAction::Dismiss(Prompt::Say));
        let paused_at = game(&app).sim.tick();
        frames(&mut app, 100);
        assert_eq!(game(&app).sim.tick(), paused_at);
        assert!(game(&app).outbox.is_empty());
        assert_eq!(
            game(&app).log.commands[1..],
            [HomeCommand {
                tick: paused_at,
                action: HomeAction::Dismiss(Prompt::Say),
            }]
        );
        tap(&mut app, KeyCode::Space);
        assert_eq!(game(&app).speed, HomeSpeed::Three);
        reach_tick(&mut app, paused_at + 2);
        assert!(game(&app).outbox.is_empty());
        assert_eq!(game(&app).log.commands.len(), 2);
    }

    #[test]
    fn an_action_is_stamped_with_the_tick_it_is_applied_at() {
        let scratch = Scratch::new("home-stamped-action");
        let mut app = home_app(&scratch, &[]);
        begin(&mut app);
        reach_tick(&mut app, 13);
        enqueue(&mut app, HomeAction::Dismiss(Prompt::Say));
        let mut events = app
            .world()
            .resource::<Messages<HomeEventMsg>>()
            .get_cursor_current();
        reach_tick(&mut app, 14);
        assert_eq!(
            game(&app).log.commands[1],
            HomeCommand {
                tick: 13,
                action: HomeAction::Dismiss(Prompt::Say),
            }
        );
        let observed: Vec<_> = events
            .read(app.world().resource::<Messages<HomeEventMsg>>())
            .collect();
        assert!(matches!(
            observed.as_slice(),
            [HomeEventMsg {
                tick: 13,
                event: HomeEvent::Refused {
                    reason: HomeRefusal::NotOffered
                },
            }]
        ));
    }

    #[test]
    fn an_action_at_a_held_tick_is_logged_and_applied_once() {
        let scratch = Scratch::new("home-held-action");
        let mut app = home_app(&scratch, &[]);
        reach_tick(&mut app, 1);
        let mut events = app
            .world()
            .resource::<Messages<HomeEventMsg>>()
            .get_cursor_current();
        enqueue(&mut app, HomeAction::Dismiss(Prompt::Say));
        let mut lines = Vec::new();
        for _ in 0..20 {
            app.update();
            lines.extend(
                events
                    .read(app.world().resource::<Messages<HomeEventMsg>>())
                    .map(|message| home_event_line(message.tick, &message.event)),
            );
        }
        assert_eq!(game(&app).sim.tick(), 1);
        assert_eq!(
            game(&app).log.commands,
            [HomeCommand {
                tick: 1,
                action: HomeAction::Dismiss(Prompt::Say),
            }]
        );
        assert_eq!(lines, ["Home 1: Refused { reason: Blocked }"]);
    }

    #[derive(Resource)]
    struct HomeHashLines {
        previous_tick: HomeTick,
        lines: Vec<String>,
    }

    fn collect_home_hash_lines(game: Res<HomeGame>, mut trace: ResMut<HomeHashLines>) {
        let before = trace.previous_tick;
        let tick = game.sim.tick();
        // The built-in 1x and 3x rates advance at most one Home tick per fixed step.
        assert!(tick == before || tick == before + 1);
        if let Some(hash) = home_hash_after(&game.sim, before) {
            trace.lines.push(home_hash_line(&hash));
        }
        trace.previous_tick = tick;
    }

    fn observe_hash_lines(app: &mut App) {
        let previous_tick = game(app).sim.tick();
        // An accelerated frame can run several fixed steps.
        app.insert_resource(HomeHashLines {
            previous_tick,
            lines: Vec::new(),
        })
        .add_systems(
            FixedUpdate,
            collect_home_hash_lines.after(HomeSystems::Step),
        );
    }

    fn assert_home_hash_lines(app: &App, hashes: &[String]) {
        let expected: Vec<_> = hashes
            .iter()
            .map(|line| {
                let (tick, hash) = line.split_once(' ').unwrap();
                format!("Home {tick} hash {hash}")
            })
            .collect();
        assert_eq!(app.world().resource::<HomeHashLines>().lines, expected);
    }

    #[test]
    fn speed_pause_and_the_settings_screen_do_not_change_the_home_hashes() {
        let scratch = Scratch::new("home-clock-hashes");
        let one_seed = ["--home-debug", "--age-seed", "1"];
        let mut normal = home_app(&scratch, &one_seed);
        let mut switched = home_app(&scratch, &one_seed);
        let mut accelerated = home_app(&scratch, &[&one_seed[..], &["--speed", "16"]].concat());
        for app in [&mut normal, &mut switched, &mut accelerated] {
            observe_hash_lines(app);
        }
        begin(&mut normal);
        begin(&mut switched);
        // Use a single fixed step per frame for Begin and the exact endpoint.
        accelerated.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME / 16));
        begin(&mut accelerated);

        reach_tick(&mut normal, 240);

        tap(&mut switched, KeyCode::Equal);
        assert_eq!(game(&switched).speed, HomeSpeed::Three);
        frames(&mut switched, 60);
        tap(&mut switched, KeyCode::Space);
        assert_eq!(game(&switched).speed, HomeSpeed::Paused);
        let paused_at = game(&switched).sim.tick();
        frames(&mut switched, 40);
        assert_eq!(game(&switched).sim.tick(), paused_at);
        tap(&mut switched, KeyCode::Digit0);
        assert_eq!(game(&switched).speed, HomeSpeed::One);
        switched.insert_resource(SettingsOpen);
        let settings_at = game(&switched).sim.tick();
        frames(&mut switched, 40);
        assert_eq!(game(&switched).sim.tick(), settings_at);
        switched.world_mut().remove_resource::<SettingsOpen>();
        reach_tick(&mut switched, 240);

        accelerated.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        frames(&mut accelerated, 74);
        accelerated.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME / 16));
        reach_tick(&mut accelerated, 240);

        let expected = headless_hashes(game(&normal).sim.data().clone(), &game(&normal).log, 240);
        assert_eq!(expected.len(), 4);
        for app in [&normal, &switched, &accelerated] {
            assert_eq!(game(app).log.commands, game(&normal).log.commands);
            assert_eq!(game(app).sim.state_hash(), game(&normal).sim.state_hash());
            assert_home_hash_lines(app, &expected);
        }
    }

    fn log_and_hashes(path: &Path) -> (HomeLog, Vec<String>) {
        let log = HomeLog::from_text(&fs::read_to_string(path).unwrap()).unwrap();
        let hashes = fs::read_to_string(path.with_extension("hashes")).unwrap();
        let (layout, hashes) = read_fixture(&hashes).unwrap();
        assert_eq!(layout, HOME_LAYOUT_VERSION);
        (log, hashes)
    }

    #[test]
    fn replay_without_hashes_uses_the_log_setup_and_has_no_end() {
        let scratch = Scratch::new("home-replay-without-hashes");
        let path = scratch.0.join("replay.log");
        let (mut log, _) = log_and_hashes(Path::new(LONG_COUNT_LOG));
        log.setup.age_seed = 42;
        log.data_hash = 0;
        fs::write(&path, log.to_text()).unwrap();

        let args = ["--home-replay", path.to_str().unwrap(), "--home-debug"];
        let HomeStart { game, replay, .. } = prepared(&args).unwrap();
        assert_eq!(game.sim.setup(), &log.setup);
        assert_eq!(game.log, log);
        assert_eq!(replay.unwrap().until, None);

        let hashes = path.with_extension("hashes");
        fs::write(&hashes, "malformed hashes\n").unwrap();
        let error = read_replay(&path).err().unwrap().to_string();
        assert!(error.starts_with(&format!("--home-replay: {}: ", hashes.display())));
    }

    #[test]
    fn a_failed_home_recording_keeps_the_previous_log() {
        let scratch = Scratch::new("home-record-rollback");
        let path = scratch.0.join("record.log");
        let (log, _) = log_and_hashes(Path::new(LONG_COUNT_LOG));
        let recording = HomeRecording::new(&path).unwrap();
        fs::write(&path, "previous log\n").unwrap();
        fs::create_dir(path.with_extension("hashes")).unwrap();

        assert!(recording.publish(&log).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "previous log\n");
    }

    #[test]
    fn a_home_log_recorded_in_the_app_replays_headless_to_the_same_hashes() {
        let scratch = Scratch::new("home-record-long-count");
        let path = scratch.0.join("r.log");
        let mut app = home_app(&scratch, &["--home-record", path.to_str().unwrap()]);
        observe_hash_lines(&mut app);
        reach_tick(&mut app, 1);
        enqueue(&mut app, HomeAction::Dismiss(Prompt::StartCard));
        let rules = &game(&app).sim.data().jobs.research;
        let assign = HomeAction::Assign {
            bench: BenchId(rules.bench),
            job: JobChoice::Research {
                discovery: rules.topics[0].discovery.clone(),
            },
        };
        enqueue(&mut app, assign.clone());
        reach_tick(&mut app, 59);
        assert!(!path.exists() && !path.with_extension("hashes").exists());
        reach_tick(&mut app, 60);
        let (log, first_hashes) = log_and_hashes(&path);
        assert_eq!(first_hashes, [hash_line(60, game(&app).sim.state_hash())]);
        assert_eq!(
            log.commands,
            [
                HomeCommand {
                    tick: 1,
                    action: HomeAction::Dismiss(Prompt::StartCard),
                },
                HomeCommand {
                    tick: 1,
                    action: assign,
                },
            ]
        );

        resume_after_the_trial_pause(&mut app);
        resume_after_the_tender_pause(&mut app);
        reach_tick(&mut app, LONG_COUNT_END);
        let (log, hashes) = log_and_hashes(&path);
        let data = HomeData::builtin().unwrap();
        assert_eq!(hashes.len(), 40);
        assert_eq!(log.pack_hash, installed().map(|p| p.pack.content_hash));
        assert_eq!(hashes, headless_hashes(data, &log, LONG_COUNT_END));
        assert_home_hash_lines(&app, &hashes);
    }

    #[test]
    fn the_replay_of_long_count_day10_pauses_at_2400_with_the_fixtures_last_hash() {
        let scratch = Scratch::new("home-replay-end");
        let mut app = home_app(&scratch, &["--home-replay", LONG_COUNT_LOG]);
        let (log, hashes) = log_and_hashes(Path::new(LONG_COUNT_LOG));
        assert_eq!(game(&app).sim.setup(), &log.setup);
        assert_eq!(game(&app).speed, HomeSpeed::One);
        assert_eq!(
            app.world().resource::<HomeReplay>().until,
            Some(LONG_COUNT_END)
        );
        reach_tick(&mut app, LONG_COUNT_END);
        tap(&mut app, KeyCode::Space);
        frames(&mut app, 100);
        assert_eq!(game(&app).sim.tick(), LONG_COUNT_END);
        assert_eq!(game(&app).speed, HomeSpeed::Paused);
        assert_eq!(
            &hash_line(LONG_COUNT_END, game(&app).sim.state_hash()),
            hashes.last().unwrap()
        );
    }

    #[test]
    fn rock_city_shortcuts_cannot_step_or_leave_home_during_replay() {
        let scratch = Scratch::new("home-replay-rock-city");
        let mut app = launch_app_with(&scratch, &["--home-replay", LONG_COUNT_LOG], |_| {});
        app.update();
        reach_tick(&mut app, 2);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));

        tap(&mut app, KeyCode::F8);
        tap(&mut app, KeyCode::F5);
        assert_eq!(game(&app).sim.tick(), 2);
        tap(&mut app, KeyCode::F9);
        assert_eq!(
            app.world().resource::<State<AppState>>().get(),
            &AppState::Home
        );
    }

    #[test]
    fn one_home_log_gives_one_hash_trace_at_1x_3x_and_paused() {
        let scratch = Scratch::new("home-replay-rates");
        let args = ["--home-replay", LONG_COUNT_LOG, "--home-debug"];
        let (_, hashes) = log_and_hashes(Path::new(LONG_COUNT_LOG));
        for (rate, extra) in [
            (HomeSpeed::One, &[][..]),
            (HomeSpeed::Three, &[][..]),
            (HomeSpeed::One, &["--speed", "16"][..]),
        ] {
            let mut app = home_app(&scratch, &[&args[..], extra].concat());
            observe_hash_lines(&mut app);
            // Replay uses the fixture's setup and ignores player speed controls.
            set_speed(&mut app, rate);
            reach_tick(&mut app, LONG_COUNT_END);
            assert_home_hash_lines(&app, &hashes);
        }

        let mut paused = home_app(&scratch, &args);
        observe_hash_lines(&mut paused);
        reach_tick(&mut paused, 1_000);
        set_speed(&mut paused, HomeSpeed::Paused);
        frames(&mut paused, 200);
        assert_eq!(game(&paused).sim.tick(), 1_000);
        paused.insert_resource(SettingsOpen);
        set_speed(&mut paused, HomeSpeed::One);
        frames(&mut paused, 20);
        assert_eq!(game(&paused).sim.tick(), 1_000);
        paused.world_mut().remove_resource::<SettingsOpen>();
        reach_tick(&mut paused, LONG_COUNT_END);
        assert_home_hash_lines(&paused, &hashes);
    }

    #[test]
    fn the_outbox_is_ignored_while_replaying() {
        let scratch = Scratch::new("home-replay-outbox");
        let mut app = home_app(&scratch, &["--home-replay", LONG_COUNT_LOG]);
        let (log, _) = log_and_hashes(Path::new(LONG_COUNT_LOG));
        reach_tick(&mut app, 5);
        let mut events = app
            .world()
            .resource::<Messages<HomeEventMsg>>()
            .get_cursor_current();
        enqueue(&mut app, HomeAction::PlaceShelf { plot: PlotId(0) });
        for _ in 0..FIXED_STEPS_PER_HOME_TICK {
            app.update();
            assert!(
                !events
                    .read(app.world().resource::<Messages<HomeEventMsg>>())
                    .any(|message| matches!(message.event, HomeEvent::ShelfPlaced { .. }))
            );
        }
        assert_eq!(game(&app).sim.tick(), 6);
        assert!(game(&app).outbox.is_empty());
        assert_eq!(game(&app).log.commands, log.commands);
    }

    #[test]
    fn an_action_given_while_paused_applies_at_once_and_replays_to_the_same_hashes() {
        let scratch = Scratch::new("home-record-paused");
        let path = scratch.0.join("p.log");
        let mut app = home_app(&scratch, &["--home-record", path.to_str().unwrap()]);
        observe_hash_lines(&mut app);
        begin(&mut app);
        set_speed(&mut app, HomeSpeed::Paused);
        let mut events = app
            .world()
            .resource::<Messages<HomeEventMsg>>()
            .get_cursor_current();
        let mut lines = Vec::new();
        let action = HomeAction::PlaceShelf { plot: PlotId(0) };
        enqueue(&mut app, action.clone());
        for frame in 0..20 {
            app.update();
            if frame == 0 {
                assert!(game(&app).outbox.is_empty());
                assert_eq!(game(&app).sim.ledger().aether, aether(310));
            }
            lines.extend(
                events
                    .read(app.world().resource::<Messages<HomeEventMsg>>())
                    .map(|message| home_event_line(message.tick, &message.event)),
            );
        }
        assert_eq!(game(&app).sim.tick(), 2);
        assert_eq!(lines, ["Home 2: ShelfPlaced { plot: PlotId(0) }"]);
        assert_eq!(game(&app).log.commands[1], HomeCommand { tick: 2, action });
        assert_home_hash_lines(&app, &[]);
        assert!(!path.exists());

        set_speed(&mut app, HomeSpeed::One);
        run_past_dusk_ten_without_a_tender_pause(&mut app);
        reach_tick(&mut app, LONG_COUNT_END);
        let (log, hashes) = log_and_hashes(&path);
        assert_eq!(log, game(&app).log);
        assert_eq!(hashes.len(), 40);
        assert_eq!(
            hashes,
            headless_hashes(HomeData::builtin().unwrap(), &log, LONG_COUNT_END)
        );
        assert_home_hash_lines(&app, &hashes);
    }

    #[test]
    fn the_home_resources_exist_from_the_build_in_any_start_state() {
        let scratch = Scratch::new("home-resources-at-build");
        for state in [AppState::Loading, AppState::Menu, AppState::Match] {
            let mut app = base_app(&scratch, &[]);
            app.insert_state(state);
            add_home(&mut app, &flags(&["--rock-city"]));
            assert_eq!(game(&app).sim.tick(), 0);
            assert!(app.world().contains_resource::<HomeLook>());
        }
    }

    #[test]
    fn home_does_not_step_outside_the_home_state() {
        let scratch = Scratch::new("home-clock-in-menu");
        let mut app = home_app(&scratch, &[]);
        begin(&mut app);
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Menu);
        frames(&mut app, 100);
        assert_eq!(
            *app.world().resource::<State<AppState>>().get(),
            AppState::Menu
        );
        assert_eq!(game(&app).sim.tick(), 2);
    }

    #[test]
    fn home_speed_keys_respect_world_focus() {
        let scratch = Scratch::new("home-key-focus");
        let mut app = home_app(&scratch, &[]);
        reach_tick(&mut app, 1);
        let focused = app.world_mut().spawn_empty().id();
        app.insert_resource(InputFocus::from_entity(focused));
        tap(&mut app, KeyCode::Space);
        assert_eq!(game(&app).speed, HomeSpeed::One);
        app.world_mut().remove_resource::<InputFocus>();
        tap(&mut app, KeyCode::Space);
        assert_eq!(game(&app).speed, HomeSpeed::Paused);
    }

    #[test]
    fn a_broken_home_data_dir_stops_the_build_naming_the_file() {
        let scratch = Scratch::new("home-invalid-data");
        let dir = scratch.0.join("home");
        fs::create_dir(&dir).unwrap();
        let flags = flags(&["--data", scratch.0.to_str().unwrap()]);
        let pattern_book = include_str!("../../../../data/home/pattern_book.ron");
        let tree = include_str!("../../../../data/home/tree_pla.ron");
        let events = include_str!("../../../../data/home/events.ron");
        let home = include_str!("../../../../data/home/home.ron");
        let table = include_str!("../../../../data/home/table.ron");
        fs::write(dir.join("pattern_book.ron"), pattern_book).unwrap();
        fs::write(dir.join("tree_pla.ron"), tree).unwrap();
        fs::write(dir.join("events.ron"), events).unwrap();
        fs::write(
            dir.join("home.ron"),
            home.replace("hash_every_ticks: 60", "hash_every_ticks: 0"),
        )
        .unwrap();
        let error = build_home(&flags).err().unwrap();
        assert!(
            error.contains("home.ron") && error.contains("clock.hash_every_ticks"),
            "{error}"
        );
        fs::write(dir.join("home.ron"), home).unwrap();

        fs::write(
            dir.join("table.ron"),
            table.replacen("(-180, -370)", "(700, -370)", 1),
        )
        .unwrap();
        let error = build_look(&flags).err().unwrap();
        assert!(
            error.contains("table.ron") && error.contains("window_boxes[3]"),
            "{error}"
        );
        fs::write(dir.join("table.ron"), table).unwrap();

        fs::write(dir.join("text.ron"), r#"{"places.cradle": (draft: true)}"#).unwrap();
        let error = build_look(&flags).err().unwrap();
        assert!(
            error.contains("text.ron") && error.contains("places.cradle"),
            "{error}"
        );
    }

    const STAGED_SAVES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/home/saves");

    /// A scratch copy of the staged save `name` at `<scratch>/save.ron`; no test touches the
    /// committed file.
    fn staged_copy(scratch: &Scratch, name: &str) -> PathBuf {
        let path = scratch.0.join("save.ron");
        fs::copy(Path::new(STAGED_SAVES).join(format!("{name}.ron")), &path).unwrap();
        path
    }

    /// `--home --continue` on a scratch copy of the staged save `name`.
    fn continued_app(scratch: &Scratch, name: &str, extra: &[&str]) -> App {
        let save = staged_copy(scratch, name);
        home_app_at(&save, scratch, &["--home", "--continue"], extra)
    }

    /// The save at `path`, a staged one or one the app wrote, on the pack the app runs on.
    fn loaded(path: &Path) -> HomeSim {
        let save = read_save(path).unwrap();
        HomeSim::from_save(HomeData::builtin().unwrap(), save, installed()).unwrap()
    }

    #[test]
    fn a_new_home_with_age_seed_7_has_seed_7_and_the_shipped_pack() {
        let scratch = Scratch::new("home-age-seed");
        let app = home_app(&scratch, &["--age-seed", "7"]);
        let game = game(&app);
        assert_eq!(game.sim.ledger().age_seed, 7);
        assert_eq!(game.sim.pack(), installed().as_ref());
        assert!(game.sim.pack().is_some());
        assert!(app.world().resource::<HomePack>().0.is_ok());
    }

    #[test]
    fn a_pack_dir_that_does_not_load_leaves_home_with_no_pack_and_says_why() {
        let scratch = Scratch::new("home-bad-pack");
        let dir = scratch.0.join("pack");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("pack.ron"), "Pack(id:").unwrap();
        fs::write(dir.join("cards.ron"), "[]").unwrap();
        let app = home_app(&scratch, &["--pack", dir.to_str().unwrap()]);
        assert!(game(&app).sim.pack().is_none());
        assert_eq!(game(&app).log.pack_hash, None);
        let line = app.world().resource::<HomePack>().refused_line().unwrap();
        assert!(
            line.starts_with(&format!("Home pack: refused: {}: ", dir.display()))
                && line.contains("pack.ron"),
            "{line}"
        );
    }

    #[test]
    fn home_replay_takes_the_pack_from_the_log() {
        let scratch = Scratch::new("home-replay-pack");
        let mut app = home_app(&scratch, &["--home-replay", LONG_COUNT_LOG]);
        assert!(app.world().resource::<HomePack>().0.is_ok());
        assert!(game(&app).sim.pack().is_none());
        reach_tick(&mut app, LONG_COUNT_END);
        let (_, hashes) = log_and_hashes(Path::new(LONG_COUNT_LOG));
        assert_eq!(
            hashes.last(),
            Some(&hash_line(LONG_COUNT_END, game(&app).sim.state_hash()))
        );
    }

    #[test]
    fn home_replay_refuses_a_log_from_another_pack() {
        let scratch = Scratch::new("home-replay-other-pack");
        let path = scratch.0.join("other.log");
        let (mut log, _) = log_and_hashes(Path::new(LONG_COUNT_LOG));
        log.pack_hash = Some("sha256:00".into());
        fs::write(&path, log.to_text()).unwrap();
        let error = prepared(&["--home-replay", path.to_str().unwrap()])
            .err()
            .expect("the log names another pack");
        assert!(matches!(error, HomeStartError::ReplayRefused(_)));
        assert_eq!(
            error.to_string(),
            format!(
                "Home replay: refused: the log was recorded on pack sha256:00, the installed pack is {}",
                installed().unwrap().pack.content_hash
            )
        );
    }

    #[test]
    fn a_staged_save_continues_on_the_shipped_pack() {
        let scratch = Scratch::new("home-continue-pack");
        let save = staged_copy(&scratch, "free_use_d46");
        let continued = [
            "--home",
            "--continue",
            "--home-save",
            save.to_str().unwrap(),
        ];
        let notice = prepared(&continued).unwrap().notice.unwrap();
        assert!(
            matches!(notice.opened, Opened::Loaded { .. }),
            "{:?}",
            notice.opened
        );
        let app = home_app_at(&save, &scratch, &["--home", "--continue"], &[]);
        assert_still_home(&app);
        assert!(!scratch.0.join("save.bad.ron").exists());
        assert!(game(&app).sim.pack().is_some());
    }

    #[test]
    fn home_does_not_start_with_an_event_that_has_no_place_on_the_table() {
        let flags = flags(&["--home", "--new"]);
        let mut data = home_data(&flags).unwrap();
        data.events[0].id = "ferry-late".into();
        let table = city::table_for(&flags).unwrap();
        let refused = prepare_home(&flags, &HomePack::load(&flags), data, &table).err();
        let refused = refused.expect("the start is refused").to_string();
        assert!(
            refused.contains("table.ron: event_places: missing ferry-late"),
            "{refused}"
        );
    }

    #[test]
    fn an_age_seed_is_ignored_when_a_save_is_loaded() {
        let scratch = Scratch::new("home-age-seed-ignored");
        let save = staged_copy(&scratch, "say_people_win");
        let continued = [
            "--home",
            "--continue",
            "--age-seed",
            "7",
            "--home-save",
            save.to_str().unwrap(),
        ];
        let start = prepared(&continued).unwrap();
        assert!(start.notice.is_some_and(|notice| notice.seed_ignored));
        assert_eq!(start.game.sim.setup().age_seed, 1);
        assert_eq!(
            seed_ignored_line(1),
            "Home seed: --age-seed ignored, the save has 0x0000000000000001"
        );

        fs::remove_file(&save).unwrap();
        let start = prepared(&continued).unwrap();
        assert!(start.notice.is_some_and(|notice| !notice.seed_ignored));
        assert_eq!(start.game.sim.setup().age_seed, 7);
    }

    /// Puts `sim` in the app's Home, with a fresh log, at `speed`.
    fn stand_at(app: &mut App, sim: HomeSim, speed: HomeSpeed) {
        let mut game = app.world_mut().resource_mut::<HomeGame>();
        game.log = new_log(&sim);
        game.sim = sim;
        game.speed = speed;
        game.outbox.clear();
    }

    /// A new Month one tick before the dawn of day 2, the Start card dismissed.
    fn before_the_dawn_of_day_2() -> HomeSim {
        let new_month = af_home::testkit::home();
        let (data, setup) = (new_month.data().clone(), new_month.setup().clone());
        let mut sim = home_with(data, setup, installed());
        start_day1(&mut sim);
        run_to_tick(&mut sim, dawn_of(2) - 1);
        assert!(!sim.blocked());
        sim
    }

    fn writer(app: &App) -> &SaveWriter {
        app.world().resource::<SaveWriter>()
    }

    impl SaveWriter {
        pub(in crate::home) fn idle(&self) -> bool {
            self.in_flight.is_none() && self.queued.is_none()
        }

        /// Control when the worker reaches the disk without racing the pool.
        pub(in crate::home) fn dispatch_after(
            &mut self,
            job: SaveJob,
            ready: impl Future<Output = ()> + Send + 'static,
        ) {
            assert!(self.idle());
            let writes = self.writes.clone();
            let pending = job.clone();
            let task = IoTaskPool::get().spawn(async move {
                ready.await;
                write_home_save(&pending, &writes)
            });
            self.in_flight = Some((job, task));
        }
    }

    /// How long a test waits for the save writer.
    const WRITER_LIMIT: Duration = Duration::from_secs(10);

    const WRITER_STILL_BUSY: &str = "the save writer is still busy";

    /// Waits for the write in flight, if there is one, to end; it does not take up the result.
    fn wait_for_the_write_in_flight(writer: &SaveWriter, deadline: Instant) {
        let Some((_, task)) = &writer.in_flight else {
            return;
        };
        while !task.is_finished() {
            assert!(Instant::now() < deadline, "{WRITER_STILL_BUSY}");
            std::thread::yield_now();
        }
    }

    /// Updates the app until the writer has no write in flight or queued, failing if it never
    /// gets there.
    fn until_the_writer_is_idle(app: &mut App) {
        until_the_writer_is_idle_within(app, WRITER_LIMIT);
    }

    fn until_the_writer_is_idle_within(app: &mut App, limit: Duration) {
        let deadline = Instant::now() + limit;
        while !writer(app).idle() {
            assert!(Instant::now() < deadline, "{WRITER_STILL_BUSY}");
            wait_for_the_write_in_flight(writer(app), deadline);
            app.update();
        }
    }

    /// Waits for the write in flight to end, then calls `start_next` as the next frame's
    /// `drive_save_writer` does.
    fn start_next_after_the_write(
        writer: &mut SaveWriter,
    ) -> Option<(SaveJob, Result<(), SaveError>)> {
        wait_for_the_write_in_flight(writer, Instant::now() + WRITER_LIMIT);
        writer.start_next()
    }

    #[test]
    #[should_panic(expected = "the save writer is still busy")]
    fn waiting_for_the_writer_gives_up_on_a_write_that_never_ends() {
        let scratch = Scratch::new("home-save-never-ends");
        let mut app = home_app(&scratch, &[]);
        let job = game(&app).save_job();
        app.world_mut()
            .resource_mut::<SaveWriter>()
            .dispatch_after(job, std::future::pending());
        until_the_writer_is_idle_within(&mut app, Duration::from_millis(20));
    }

    fn alert_texts(app: &App) -> Vec<String> {
        let alerts = app.world().resource::<HomeAlerts>();
        alerts
            .0
            .list()
            .iter()
            .map(|alert| alert.text.clone())
            .collect()
    }

    #[test]
    fn the_save_write_does_not_block_the_step() {
        let scratch = Scratch::new("home-save-off-the-step");
        let save = scratch.0.join("save.ron");
        let mut app = home_app(&scratch, &[]);
        stand_at(&mut app, before_the_dawn_of_day_2(), HomeSpeed::One);
        let after_dawn = dawn_of(2) + 1;

        for _ in 0..2 * FIXED_STEPS_PER_HOME_TICK {
            if game(&app).sim.tick() == after_dawn {
                break;
            }
            app.world_mut().run_schedule(FixedUpdate);
        }
        assert_eq!(game(&app).sim.tick(), after_dawn);
        let queued = writer(&app)
            .queued
            .clone()
            .expect("the dawn save is queued");
        assert_eq!(queued.tick, after_dawn);
        assert_eq!(queued.hash, game(&app).sim.state_hash());
        assert!(writer(&app).in_flight.is_none());
        assert!(!save.exists());

        app.world_mut().run_schedule(Last);
        let mut writer = app.world_mut().resource_mut::<SaveWriter>();
        assert!(writer.queued.is_none());
        let (written, result) = start_next_after_the_write(&mut writer).unwrap();
        assert_eq!((written, result), (queued.clone(), Ok(())));
        assert_eq!(loaded(&save).state_hash(), queued.hash);
    }

    fn builtin_rules() -> Arc<HomeData> {
        Arc::new(HomeData::builtin().unwrap())
    }

    #[test]
    fn a_save_due_during_a_write_is_written_after_it() {
        IoTaskPool::get_or_init(bevy::tasks::TaskPool::new);
        let scratch = Scratch::new("home-save-overtaken");
        let path = scratch.0.join("save.ron");
        let job = |tick: HomeTick| SaveJob {
            path: path.clone(),
            text: format!("the save at {tick}\n"),
            tick,
            hash: u64::from(tick),
            rules: builtin_rules(),
        };
        let mut writer = SaveWriter::default();
        writer.submit(job(1));
        assert_eq!(writer.start_next(), None);
        assert!(writer.in_flight.is_some());
        writer.submit(job(2));
        writer.submit(job(3));

        let mut lines = Vec::new();
        while !writer.idle() {
            if let Some((done, result)) = start_next_after_the_write(&mut writer) {
                lines.push(written_line(&done, &result));
            }
        }
        assert_eq!(lines, [saved_line_for(&path, 1), saved_line_for(&path, 3),]);
        assert_eq!(fs::read_to_string(&path).unwrap(), "the save at 3\n");
    }

    #[test]
    fn city_stop_waits_for_an_active_write_and_discards_the_next() {
        let scratch = Scratch::new("home-save-active-loss");
        let mut app = home_app(&scratch, &[]);
        let job = game(&app).save_job();
        let (started, active) = std::sync::mpsc::channel();
        let (release, wait) = std::sync::mpsc::channel();
        let mut writer = app.world_mut().resource_mut::<SaveWriter>();
        writer.dispatch_after(job.clone(), async move {
            // Hold the worker inside the same poll that will write and rename.
            started.send(()).unwrap();
            wait.recv().unwrap();
        });
        active.recv().unwrap();
        writer.submit(SaveJob {
            text: "queued".into(),
            ..job.clone()
        });
        {
            let mut stop = std::pin::pin!(writer.stop());
            assert!(block_on(poll_once(&mut stop)).is_none());
            assert!(!job.path.exists());
            release.send(()).unwrap();
            block_on(stop);
        }
        assert!(writer.idle());
        assert!(writer.flush(job.clone()).is_err());
        assert_eq!(fs::read_to_string(&job.path).unwrap(), job.text);
        assert_eq!(app.world().resource::<HomeActivity>().totals().1, 1);
    }

    #[test]
    fn settling_ends_the_write_in_flight_and_drops_the_queued_one() {
        IoTaskPool::get_or_init(bevy::tasks::TaskPool::new);
        let scratch = Scratch::new("home-save-settled");
        let path = scratch.0.join("save.ron");
        let job = |text: &str| SaveJob {
            path: path.clone(),
            text: text.to_owned(),
            tick: 1,
            hash: 1,
            rules: builtin_rules(),
        };
        let mut writer = SaveWriter::default();
        writer.submit(job("in flight"));
        assert_eq!(writer.start_next(), None);
        writer.submit(job("queued"));
        writer.settle();
        assert!(writer.idle());
        assert_eq!(fs::read_to_string(&path).unwrap(), "in flight");
    }

    #[test]
    fn a_forgotten_month_is_written_no_more_and_another_still_is() {
        IoTaskPool::get_or_init(bevy::tasks::TaskPool::new);
        let scratch = Scratch::new("home-save-forgotten");
        let job = |hash: u64| SaveJob {
            path: scratch.0.join("save.ron"),
            text: format!("the Month {hash}"),
            tick: 1,
            hash,
            rules: builtin_rules(),
        };
        let mut writer = SaveWriter::default();
        writer.submit(job(1));
        assert_eq!(writer.start_next(), None);

        writer.submit(job(1));
        writer.forget(1);
        assert!(writer.idle());

        writer.submit(job(2));
        writer.forget(1);
        assert_eq!(writer.queued, Some(job(2)));
    }

    fn saved_line_for(path: &Path, tick: HomeTick) -> String {
        saved_line(tick, path, u64::from(tick))
    }

    #[test]
    fn the_home_writes_its_save_at_each_dawn() {
        let scratch = Scratch::new("home-save-at-dawn");
        let save = scratch.0.join("save.ron");
        let mut app = home_app(&scratch, &[]);
        stand_at(&mut app, before_the_dawn_of_day_2(), HomeSpeed::One);
        let after_dawn = dawn_of(2) + 1;

        reach_tick(&mut app, after_dawn);
        set_speed(&mut app, HomeSpeed::Paused);
        until_the_writer_is_idle(&mut app);
        let saved = read_save(&save).unwrap();
        assert_eq!(saved.state.tick, after_dawn);
        assert_eq!(loaded(&save).state_hash(), game(&app).sim.state_hash());
    }

    /// The tick the Call save's Weighing gate opens: the dawn of day 16.
    fn the_gate() -> HomeTick {
        dawn_of(16)
    }

    fn awaiting_the_result(app: &App) -> bool {
        game(app)
            .sim
            .ledger()
            .prompts
            .contains(&Prompt::AwaitResult)
    }

    /// Live play from a scratch copy of the Call save: the player goes to the Weighing and Home
    /// runs to the frame the gate opens.
    fn live_run_to_the_gate(scratch: &Scratch) -> App {
        let mut app = continued_app(scratch, "call_planet", &[]);
        assert!(game(&app).sim.ledger().prompts.contains(&Prompt::Call));
        assert!(!awaiting_the_result(&app));
        enqueue(&mut app, HomeAction::GoToWeighing);
        set_speed(&mut app, HomeSpeed::One);
        reach_tick(&mut app, the_gate());
        for _ in 0..2 * FIXED_STEPS_PER_HOME_TICK {
            if awaiting_the_result(&app) {
                break;
            }
            app.update();
        }
        assert!(awaiting_the_result(&app));
        app
    }

    #[test]
    fn going_to_the_weighing_writes_the_gate_save() {
        let scratch = Scratch::new("home-gate-save");
        let app = live_run_to_the_gate(&scratch);
        let save = game(&app).save_path.clone();
        let gate = the_gate();
        // The gate save is written in the frame the gate opens, with no write left behind.
        assert!(writer(&app).idle());
        let saved = read_save(&save).unwrap();
        assert_eq!(saved.state.tick, gate);
        assert!(saved.state.ledger.prompts.contains(&Prompt::AwaitResult));
        assert_eq!(saved.state.ledger.weighing_starts, 1);
        assert_eq!(loaded(&save).state_hash(), game(&app).sim.state_hash());
    }

    #[test]
    fn a_live_run_to_the_gate_shows_no_unfinished_weighing_card() {
        let scratch = Scratch::new("home-gate-live-no-card");
        let mut app = live_run_to_the_gate(&scratch);
        assert_eq!(game(&app).sim.ledger().weighing_starts, 1);
        frames(&mut app, 20);
        assert!(awaiting_the_result(&app));
        assert!(card_texts(&mut app).is_empty());

        tap(&mut app, KeyCode::Enter);
        frames(&mut app, 5);
        assert!(card_texts(&mut app).is_empty());
        assert_eq!(game(&app).sim.ledger().weighing_starts, 1);
    }

    #[test]
    fn a_gate_save_opens_on_the_weighing_was_not_finished_card() {
        let scratch = Scratch::new("home-gate-card");
        let mut app = continued_app(&scratch, "gate_planet", &[]);
        assert!(
            game(&app)
                .sim
                .ledger()
                .prompts
                .contains(&Prompt::AwaitResult)
        );
        app.update();
        assert_eq!(
            card_texts(&mut app),
            ["The Weighing was not finished", "Go to the Cradle"]
        );
    }

    /// The texts of the "Weighing was not finished" card, top to bottom.
    fn card_texts(app: &mut App) -> Vec<String> {
        let world = app.world_mut();
        let cards: Vec<Entity> = world
            .query_filtered::<Entity, With<WeighingNotFinishedCard>>()
            .iter(world)
            .collect();
        let mut children = world.query::<&Children>();
        let mut texts = world.query::<&Text>();
        let (children, texts) = (children.query(world), texts.query(world));
        cards
            .into_iter()
            .flat_map(|card| children.iter_descendants(card).collect::<Vec<_>>())
            .filter_map(|entity| texts.get(entity).ok())
            .map(|text| text.0.clone())
            .collect()
    }

    #[test]
    fn go_to_the_cradle_on_a_gate_save_counts_a_second_start() {
        let scratch = Scratch::new("home-gate-restart");
        let mut app = continued_app(&scratch, "gate_planet", &[]);
        app.update();
        let gate = game(&app).sim.tick();
        assert_eq!(game(&app).speed, HomeSpeed::Paused);
        assert_eq!(game(&app).sim.ledger().weighing_starts, 1);
        assert_eq!(card_texts(&mut app).len(), 2);

        tap(&mut app, KeyCode::Enter);
        assert_eq!(game(&app).sim.ledger().weighing_starts, 2);
        assert_eq!(game(&app).sim.tick(), gate);
        assert_eq!(
            game(&app).log.commands,
            [HomeCommand {
                tick: gate,
                action: HomeAction::StartWeighing,
            }]
        );
        assert!(
            game(&app)
                .sim
                .ledger()
                .prompts
                .contains(&Prompt::AwaitResult)
        );
        frames(&mut app, 20);
        assert!(card_texts(&mut app).is_empty());
        assert_eq!(game(&app).sim.ledger().weighing_starts, 2);
    }

    #[test]
    fn quitting_from_home_writes_the_save() {
        let scratch = Scratch::new("home-save-on-quit");
        let save = scratch.0.join("save.ron");
        let mut app = home_app(&scratch, &[]);
        let older = game(&app).save_job();
        stand_at(&mut app, before_the_dawn_of_day_2(), HomeSpeed::Paused);
        {
            let mut writer = app.world_mut().resource_mut::<SaveWriter>();
            writer.submit(older.clone());
            assert_eq!(writer.start_next(), None);
            assert!(writer.in_flight.is_some());
        }
        assert_ne!(older.hash, game(&app).sim.state_hash());

        app.world_mut().write_message(AppExit::Success);
        app.update();
        assert!(writer(&app).idle());
        assert_eq!(loaded(&save).state_hash(), game(&app).sim.state_hash());
    }

    #[test]
    fn closing_the_window_writes_the_save() {
        let scratch = Scratch::new("home-save-on-window-close");
        let save = scratch.0.join("save.ron");
        let mut app = home_app(&scratch, &[]);
        stand_at(&mut app, before_the_dawn_of_day_2(), HomeSpeed::Paused);
        assert!(!save.exists());
        assert!(writer(&app).idle());

        close_the_window_in_last(&mut app);
        // The app ends after this frame.
        app.update();
        assert!(writer(&app).idle());
        assert_eq!(loaded(&save).state_hash(), game(&app).sim.state_hash());
    }

    #[test]
    fn continue_loads_the_save_paused_with_the_same_hash() {
        let scratch = Scratch::new("home-continue");
        let expected = loaded(&staged_copy(&scratch, "say_people_win"));
        let mut app = continued_app(&scratch, "say_people_win", &[]);
        assert_eq!(game(&app).speed, HomeSpeed::Paused);
        assert_eq!(game(&app).sim.tick(), expected.tick());
        assert_eq!(game(&app).sim.state_hash(), expected.state_hash());
        assert!(!app.world().contains_resource::<OpenedNotice>());
        frames(&mut app, 20);
        assert_eq!(game(&app).sim.tick(), expected.tick());

        for live in [&[][..], &["--home"], &["--continue"]] {
            let live = flags(live);
            assert!(reads_the_save(&live) && writes_the_save(&live));
        }
    }

    #[test]
    fn a_plain_launch_with_no_save_starts_a_month_at_the_start_card_and_saves_it() {
        let scratch = Scratch::new("home-plain-no-save");
        let save = scratch.0.join("save.ron");
        let mut app = home_app_at(&save, &scratch, &[], &[]);
        reach_tick(&mut app, 1);
        assert!(game(&app).sim.ledger().prompts.contains(&Prompt::StartCard));
        assert!(!save.exists());

        app.world_mut().write_message(AppExit::Success);
        app.update();
        assert_eq!(loaded(&save).state_hash(), game(&app).sim.state_hash());
    }

    #[test]
    fn a_plain_launch_opens_the_saved_month_paused_and_replaces_no_file() {
        let scratch = Scratch::new("home-plain-saved");
        let save = staged_copy(&scratch, "say_people_win");
        let before = fs::read_to_string(&save).unwrap();
        let expected = loaded(&save);
        let mut app = home_app_at(&save, &scratch, &[], &[]);
        frames(&mut app, 20);
        assert_eq!(game(&app).speed, HomeSpeed::Paused);
        assert_eq!(game(&app).sim.tick(), expected.tick());
        assert_eq!(game(&app).sim.state_hash(), expected.state_hash());
        assert_eq!(fs::read_to_string(&save).unwrap(), before);
        assert!(!scratch.0.join("save.bad.ron").exists());
    }

    const DAMAGED: &str = "(format: 1, game:";

    #[test]
    fn a_plain_launch_keeps_a_damaged_save_beside_the_new_one() {
        let scratch = Scratch::new("home-plain-damaged");
        let save = scratch.0.join("save.ron");
        fs::write(&save, DAMAGED).unwrap();
        let mut app = home_app_at(&save, &scratch, &[], &[]);
        let bad = scratch.0.join("save.bad.ron");
        let set_aside = format!(
            "Your save could not be read and was kept as {}. A new Month has begun.",
            bad.display()
        );
        assert!(
            alert_texts(&app).contains(&set_aside),
            "{:?}",
            alert_texts(&app)
        );

        app.world_mut().write_message(AppExit::Success);
        app.update();
        assert_eq!(loaded(&save).state_hash(), game(&app).sim.state_hash());
        assert_eq!(fs::read_to_string(&bad).unwrap(), DAMAGED);
    }

    #[test]
    fn the_rock_city_preview_mounts_no_save_writer() {
        let scratch = Scratch::new("home-rock-city-no-save");
        let start = flags(&["--rock-city"]);
        assert!(!reads_the_save(&start) && !writes_the_save(&start));
        let app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        assert!(!app.world().contains_resource::<SaveWriter>());
        assert!(!app.world().contains_resource::<OpenedNotice>());
    }

    /// `args` with a film asked for, its folder in `scratch`.
    fn filming(scratch: &Scratch, args: &[&str]) -> Vec<String> {
        let out = scratch.0.join("film").display().to_string();
        let film = ["--capture", "shot.ron", "--capture-out", &out];
        args.iter()
            .chain(film.iter())
            .map(|arg| (*arg).to_owned())
            .collect()
    }

    #[test]
    fn a_film_of_a_saved_month_leaves_the_save_and_the_settings_as_they_were() {
        let scratch = Scratch::new("home-film-save");
        let save = staged_copy(&scratch, "say_people_win");
        let settings = scratch.0.join("settings.txt");
        fs::write(&settings, "").unwrap();
        let saved = fs::read(&save).unwrap();
        let args = filming(&scratch, &["--home-save", save.to_str().unwrap()]);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let start = flags(&args);
        assert!(reads_the_save(&start) && !writes_the_save(&start));
        assert_eq!(check_film_save(&start), Ok(()));

        let mut app = launch_app_with(&scratch, &args, |_| {});
        frames(&mut app, 5);
        assert!(!app.world().contains_resource::<SaveWriter>());
        app.world_mut().write_message(AppExit::Success);
        app.update();

        assert_eq!(fs::read(&save).unwrap(), saved);
        assert_eq!(fs::read_to_string(&settings).unwrap(), "");
    }

    #[test]
    fn a_film_refuses_a_save_that_cannot_be_loaded_and_does_not_set_it_aside() {
        let scratch = Scratch::new("home-film-damaged");
        let save = scratch.0.join("save.ron");
        let args = filming(&scratch, &["--home-save", save.to_str().unwrap()]);
        let start = flags(&args.iter().map(String::as_str).collect::<Vec<_>>());

        let missing = check_film_save(&start).unwrap_err();
        assert!(missing.contains("save.ron"), "{missing}");
        fs::write(&save, DAMAGED).unwrap();
        assert!(check_film_save(&start).is_err());
        assert_eq!(fs::read_to_string(&save).unwrap(), DAMAGED);
        assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 1);
    }

    #[test]
    fn a_film_of_a_new_month_has_the_same_age_seed_on_every_run() {
        let scratch = Scratch::new("home-film-seed");
        let args = filming(&scratch, &[]);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let app = home_app(&scratch, &args);
        assert_eq!(game(&app).sim.ledger().age_seed, FILM_AGE_SEED);
        assert!(!game(&app).new_player_month);
    }

    #[test]
    #[should_panic(expected = "must name its own --home-save")]
    fn a_test_of_live_home_cannot_open_the_developers_save() {
        drop(prepared(&[]));
    }

    #[test]
    fn a_replay_writes_no_save() {
        let scratch = Scratch::new("home-replay-no-save");
        let save = scratch.0.join("save.ron");
        let mut app = home_app(&scratch, &["--home-replay", LONG_COUNT_LOG]);
        assert!(!app.world().contains_resource::<SaveWriter>());
        reach_tick(&mut app, dawn_of(3) + 1);
        app.world_mut().write_message(AppExit::Success);
        frames(&mut app, 5);
        assert!(!save.exists());
    }

    #[test]
    fn recording_is_ignored_after_a_load() {
        let scratch = Scratch::new("home-record-after-load");
        let record = scratch.0.join("r.log");
        let record_flag = ["--home-record", record.to_str().unwrap()];
        let mut app = continued_app(&scratch, "say_people_win", &record_flag);
        assert!(game(&app).sim.ledger().prompts.contains(&Prompt::Say));
        enqueue(&mut app, HomeAction::Dismiss(Prompt::Say));
        set_speed(&mut app, HomeSpeed::One);
        let tick = game(&app).sim.tick();
        reach_tick(&mut app, tick + 10);
        assert!(!record.exists() && !record.with_extension("hashes").exists());

        let save = scratch.0.join("save.ron");
        let continued = [
            &[
                "--home",
                "--continue",
                "--home-save",
                save.to_str().unwrap(),
            ][..],
            &record_flag[..],
        ]
        .concat();
        let start = prepared(&continued).unwrap();
        assert!(start.game.recording.is_none());
        assert!(start.notice.is_some_and(|notice| notice.record_ignored));
        assert_eq!(
            RECORD_IGNORED_LINE,
            "Home: --home-record ignored: a loaded Month cannot be recorded; start with --new to record"
        );

        let fresh = Scratch::new("home-record-new");
        let new_record = fresh.0.join("n.log");
        let mut app = home_app(&fresh, &["--home-record", new_record.to_str().unwrap()]);
        begin(&mut app);
        reach_tick(&mut app, 60);
        assert!(new_record.exists() && new_record.with_extension("hashes").exists());
    }

    #[test]
    fn an_unwritable_save_path_is_reported_and_home_keeps_running() {
        let scratch = Scratch::new("home-save-unwritable");
        let blocker = scratch.0.join("blocker");
        fs::write(&blocker, "a file, not a folder").unwrap();
        let save = blocker.join("save.ron");
        let mut app = home_app_at(&save, &scratch, &["--home", "--new"], &[]);
        stand_at(&mut app, before_the_dawn_of_day_2(), HomeSpeed::One);
        let after_dawn = dawn_of(2) + 1;
        reach_tick(&mut app, after_dawn);
        let failed = |app: &App| {
            alert_texts(app)
                .iter()
                .any(|text| text.starts_with("The Table could not be saved: could not write save"))
        };
        until_the_writer_is_idle(&mut app);
        assert!(failed(&app), "{:?}", alert_texts(&app));
        let tick = game(&app).sim.tick();
        reach_tick(&mut app, tick + 2);
        assert_eq!(
            fs::read_to_string(&blocker).unwrap(),
            "a file, not a folder"
        );
    }

    #[test]
    fn a_damaged_save_raises_the_set_aside_alert_on_entering_home() {
        let scratch = Scratch::new("home-save-set-aside");
        let save = scratch.0.join("save.ron");
        fs::write(&save, "(format: 1, game:").unwrap();
        let app = home_app_at(&save, &scratch, &["--home", "--continue"], &[]);
        let bad = scratch.0.join("save.bad.ron");
        assert_eq!(fs::read_to_string(&bad).unwrap(), "(format: 1, game:");
        assert!(game(&app).sim.tick() <= 1);
        let set_aside = format!(
            "Your save could not be read and was kept as {}. A new Month has begun.",
            bad.display()
        );
        assert!(
            alert_texts(&app).contains(&set_aside),
            "{:?}",
            alert_texts(&app)
        );
    }

    #[test]
    fn new_leaves_the_save_alone() {
        let scratch = Scratch::new("home-new-ignores-save");
        let save = staged_copy(&scratch, "say_people_win");
        let before = fs::read_to_string(&save).unwrap();
        let app = home_app(&scratch, &[]);
        assert_eq!(game(&app).speed, HomeSpeed::One);
        assert!(game(&app).sim.tick() <= 1);
        assert!(!app.world().contains_resource::<OpenedNotice>());
        assert_eq!(fs::read_to_string(&save).unwrap(), before);
    }

    // M14 Task 10 (R090): the save at the close, the summary in the log, a closed save starting a
    // new Month, and the button of the summary.

    fn closed(path: &Path) -> bool {
        read_save(path).unwrap().state.ledger.closed
    }

    /// A scratch copy of the staged save `free_use_d46` with "Close the Month" pressed: the closed
    /// save written at the close.
    fn closed_save(scratch: &Scratch) -> PathBuf {
        let path = staged_copy(scratch, "free_use_d46");
        let mut sim = loaded(&path);
        let events = af_home::testkit::act(&mut sim, HomeAction::CloseMonth);
        assert!(events.contains(&HomeEvent::MonthClosed), "{events:?}");
        write_save_text(&path, &save_text(&sim.save())).unwrap();
        path
    }

    #[test]
    fn month_closed_writes_the_save_and_logs_the_summary() {
        let scratch = Scratch::new("home-close-save");
        let mut app = continued_app(&scratch, "free_use_d46", &[]);
        let save = scratch.0.join("save.ron");
        assert_eq!(game(&app).speed, HomeSpeed::Paused);
        assert!(game(&app).sim.ledger().prompts.contains(&Prompt::Close));
        assert!(!closed(&save));
        assert!(closed_month_log_lines(&game(&app).sim).is_empty());

        enqueue(&mut app, HomeAction::CloseMonth);
        app.update();
        assert!(game(&app).sim.ledger().closed);
        let lines = closed_month_log_lines(&game(&app).sim);
        for line in [
            "Home summary: aim hearth 57 of 58 missed",
            "Home summary: aim guard 61 of 60 met",
            // The staged save has paid the 120 of the quiet answers (V2 L1570 to L1576).
            "Home summary: aim purse 945 of 800 met",
            "Home summary: aether 945",
        ] {
            assert!(
                lines.iter().any(|logged| logged == line),
                "{line}: {lines:?}"
            );
        }
        until_the_writer_is_idle(&mut app);
        assert!(closed(&save));
        assert_eq!(loaded(&save).state_hash(), game(&app).sim.state_hash());
    }

    /// A replay of `free_use_close` standing at the Close prompt, its logged `CloseMonth` next.
    /// Its fixed steps run on the calling thread, where `logged_by` listens.
    fn replay_at_the_close(scratch: &Scratch) -> App {
        // Copied without its hashes, whose last line would end the replay before the close.
        let path = scratch.0.join("close.log");
        fs::copy(FREE_USE_CLOSE_LOG, &path).unwrap();
        let mut app = home_app(scratch, &["--home-replay", path.to_str().unwrap()]);
        assert_eq!(app.world().resource::<HomeReplay>().until, None);
        app.edit_schedule(FixedUpdate, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });

        let game = app.world_mut().resource_mut::<HomeGame>().into_inner();
        replay_steps(&mut game.sim, &game.log, FREE_USE_CLOSE, |_, _| {});
        assert_eq!(game.sim.tick(), FREE_USE_CLOSE);
        assert!(game.sim.ledger().prompts.contains(&Prompt::Close));
        app
    }

    #[test]
    fn a_replay_that_closes_the_month_logs_its_summary_once() {
        let scratch = Scratch::new("home-replay-close");
        let mut app = replay_at_the_close(&scratch);

        let log = logged_by(&scratch, || frames(&mut app, 3 * FIXED_STEPS_PER_HOME_TICK));

        let sim = &game(&app).sim;
        assert!(sim.ledger().closed);
        let summary: Vec<_> = log
            .lines()
            .filter_map(|line| line.find("Home summary: ").map(|start| &line[start..]))
            .collect();
        assert!(
            summary.contains(&"Home summary: aim hearth 57 of 58 missed"),
            "{log}"
        );
        assert_eq!(summary, closed_month_log_lines(sim));
    }

    #[test]
    fn continue_on_a_closed_save_starts_a_new_month() {
        let scratch = Scratch::new("home-continue-closed");
        let save = closed_save(&scratch);
        let before = fs::read_to_string(&save).unwrap();
        let continued = [
            "--home",
            "--continue",
            "--home-save",
            save.to_str().unwrap(),
        ];
        let start = prepared(&continued).unwrap();
        assert_eq!(
            start.notice.map(|notice| notice.opened),
            Some(Opened::NewAfterClosed)
        );
        assert_eq!(
            NEW_AFTER_CLOSED_LINE,
            "Home: the saved Month was closed; a new Month begins"
        );

        let mut app = home_app_at(&save, &scratch, &["--home", "--continue"], &[]);
        assert!(!app.world().contains_resource::<OpenedNotice>());
        assert_eq!(game(&app).speed, HomeSpeed::One);
        reach_tick(&mut app, 1);
        let sim = &game(&app).sim;
        assert_eq!(sim.day(), 1);
        assert!(!sim.ledger().closed);
        assert!(sim.ledger().prompts.contains(&Prompt::StartCard));
        assert_eq!(fs::read_to_string(&save).unwrap(), before);
    }

    fn go_to(app: &mut App, state: AppState) {
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(state);
        app.update();
    }

    fn state(app: &App) -> AppState {
        *app.world().resource::<State<AppState>>().get()
    }

    /// The end of a Month on the staged `free_use_d46`: a live Home started with `start` and `extra`
    /// flags, at the summary after "Close the Month" was pressed.
    fn at_the_summary(scratch: &Scratch, start: &[&str], extra: &[&str]) -> (App, PathBuf) {
        let save = staged_copy(scratch, "free_use_d46");
        let home = ["--home-save", save.to_str().unwrap()];
        let args = [start, &home[..], extra].concat();
        let mut app = launch_app_with(scratch, &args, |_| {});
        frames(&mut app, 2);
        assert!(game(&app).sim.ledger().prompts.contains(&Prompt::Close));
        close_the_month(&mut app);
        (app, save)
    }

    fn close_the_month(app: &mut App) {
        use crate::home::cards::{CloseMonthButton, SummaryDialog};

        let close = the_one::<CloseMonthButton>(app);
        app.world_mut().trigger(Activate { entity: close });
        frames(app, 2);
        assert!(game(app).sim.ledger().closed);
        assert_eq!(count::<SummaryDialog>(app), 1);
    }

    fn press_the_new_month_button(app: &mut App) {
        use crate::home::cards::NewMonthButton;

        let button = the_one::<NewMonthButton>(app);
        app.world_mut().trigger(Activate { entity: button });
        frames(app, 2);
    }

    /// Home on a new Month of day 1: not closed, with no summary and nothing told about a save.
    fn assert_a_new_month_is_on_the_screen(app: &mut App) {
        use crate::home::cards::SummaryDialog;

        assert_eq!(state(app), AppState::Home);
        assert!(!app.world().contains_resource::<OpenedNotice>());
        let sim = &game(app).sim;
        assert!(sim.tick() <= 1 && sim.day() == 1);
        assert!(!sim.ledger().closed);
        assert_eq!(count::<SummaryDialog>(app), 0);
        assert_eq!(home_cameras(app), 1);
    }

    fn home_cameras(app: &mut App) -> usize {
        let world = app.world_mut();
        world
            .query_filtered::<(), (With<Camera3d>, With<HomeScene>)>()
            .iter(world)
            .count()
    }

    fn home_scene(app: &mut App) -> Vec<Entity> {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<HomeScene>>()
            .iter(world)
            .collect()
    }

    #[test]
    fn the_button_of_the_summary_opens_a_new_month_at_once() {
        let scratch = Scratch::new("home-new-month-button");
        let (mut app, save) = at_the_summary(&scratch, &["--home", "--continue"], &[]);
        let old_scene = home_scene(&mut app);

        press_the_new_month_button(&mut app);

        assert_a_new_month_is_on_the_screen(&mut app);
        assert_eq!(game(&app).speed, HomeSpeed::One);
        assert!(
            old_scene
                .iter()
                .all(|&entity| app.world().get_entity(entity).is_err())
        );
        reach_tick(&mut app, 1);
        assert!(game(&app).sim.ledger().prompts.contains(&Prompt::StartCard));
        // The closed save stays until the new Month's first save replaces it.
        assert!(closed(&save));
    }

    /// The Month `app` begins with, after its first step: its seed, what it was handed on and the
    /// days of its events, and the hash of its state.
    fn begun(app: &mut App) -> (HomeSetup, u64) {
        reach_tick(app, 1);
        let sim = &game(app).sim;
        (sim.setup().clone(), sim.state_hash())
    }

    fn start_on(save: &Path, scratch: &Scratch) -> App {
        home_app_at(save, scratch, &["--home", "--continue"], &[])
    }

    #[test]
    fn the_summary_button_and_a_start_on_the_closed_save_open_the_same_month() {
        let scratch = Scratch::new("home-new-month-both-ways");
        let (mut app, save) = at_the_summary(&scratch, &["--home", "--continue"], &[]);
        until_the_writer_is_idle(&mut app);
        press_the_new_month_button(&mut app);
        let by_the_button = begun(&mut app);

        assert!(closed(&save));
        let by_the_start = begun(&mut start_on(&save, &scratch));

        assert_eq!(by_the_button, by_the_start);
        let (setup, _) = by_the_start;
        let before = loaded(&save);
        assert_eq!(setup.age_seed, before.setup().age_seed);
        assert_eq!(setup.carried, before.carried_over().unwrap());
        assert_eq!(setup.carried.month.get(), 2);
        assert!(setup.carried.findings.contains("PLA-2c"));
        assert_eq!(setup.event_days.map(|days| days.len()), Some(6));
    }

    #[test]
    fn a_new_month_quit_at_its_start_card_is_the_same_month_at_the_next_start() {
        let scratch = Scratch::new("home-new-month-quit-at-the-card");
        let save = closed_save(&scratch);
        let mut app = start_on(&save, &scratch);
        let at_the_card = begun(&mut app);
        assert!(game(&app).sim.ledger().prompts.contains(&Prompt::StartCard));

        app.world_mut().write_message(AppExit::Success);
        app.update();
        assert!(!closed(&save));

        assert_eq!(begun(&mut start_on(&save, &scratch)), at_the_card);
    }

    /// Presses Enter on the start card, whose default button is Begin.
    fn begin_at_the_start_card(app: &mut App) {
        reach_tick(app, 1);
        tap(app, KeyCode::Enter);
        reach_tick(app, 2);
    }

    /// Presses the first choice the open event card lets the player take.
    fn answer_the_open_card(app: &mut App) {
        use crate::home::event_cards::{ChoiceButton, EventCard};

        let world = app.world_mut();
        let mut open =
            world.query_filtered::<Entity, (With<ChoiceButton>, Without<InteractionDisabled>)>();
        let choice = open.iter(world).next().expect("a choice to take");
        world.trigger(Activate { entity: choice });
        frames(app, 3);
        assert_eq!(count::<EventCard>(app), 0, "the event card stays open");
    }

    /// Escape leaves the Benches as they are.
    fn leave_the_bench_panel(app: &mut App) {
        use crate::home::cards::BenchPanelCard;

        tap(app, KeyCode::Escape);
        assert_eq!(
            count::<BenchPanelCard>(app),
            0,
            "the Bench panel stays open"
        );
    }

    /// Plays on at the fastest speed until "Close the Month" waits. Each event is answered on its
    /// card, and the Bench panel is closed whenever it opens.
    fn play_to_the_closing_page(app: &mut App) {
        use crate::home::{
            cards::{BenchPanelCard, CloseMonthButton},
            event_cards::EventCard,
        };

        let month_days = game(app).sim.data().clock.month_days;
        let most_frames = dawn_of(month_days + 1) * FIXED_STEPS_PER_HOME_TICK;
        for _ in 0..most_frames {
            if count::<CloseMonthButton>(app) == 1 {
                return;
            }
            if count::<EventCard>(app) == 1 {
                answer_the_open_card(app);
            }
            if count::<BenchPanelCard>(app) == 1 {
                leave_the_bench_panel(app);
            }
            set_speed(app, HomeSpeed::Three);
            app.update();
        }
        panic!("no closing page: {:?}", game(app).sim.ledger().prompts);
    }

    #[test]
    fn a_later_month_is_played_in_the_app_from_its_start_card_to_the_next_month() {
        let scratch = Scratch::new("home-later-month-played");
        let save = closed_save(&scratch);
        let start = [
            "--home",
            "--continue",
            "--home-save",
            save.to_str().unwrap(),
        ];
        let mut app = launch_app_with(&scratch, &start, |_| {});
        frames(&mut app, 2);
        begin_at_the_start_card(&mut app);
        let second = game(&app).sim.setup().clone();
        let drawn = second.event_days.expect("a later Month keeps its days");

        play_to_the_closing_page(&mut app);
        let answered = &game(&app).sim.ledger().events_done;
        let answered: Vec<_> = answered.iter().map(|(event, _)| event.clone()).collect();
        assert_eq!(answered.len(), 6);
        assert_eq!(
            answered,
            Vec::from_iter(drawn.into_iter().map(|day| day.id))
        );

        close_the_month(&mut app);
        press_the_new_month_button(&mut app);
        assert_a_new_month_is_on_the_screen(&mut app);
        assert_eq!(second.carried.month.get(), 2);
        assert_eq!(game(&app).sim.setup().carried.month.get(), 3);
    }

    #[test]
    fn a_new_month_keeps_the_seed_of_the_closed_one_whatever_age_seed_says() {
        let scratch = Scratch::new("home-new-month-seed-ignored");
        let save = closed_save(&scratch);
        let seed_before = loaded(&save).setup().age_seed;
        let continued = [
            "--home",
            "--continue",
            "--age-seed",
            "7",
            "--home-save",
            save.to_str().unwrap(),
        ];
        let start = prepared(&continued).unwrap();
        assert_ne!(seed_before, 7);
        assert_eq!(start.game.sim.setup().age_seed, seed_before);
        assert!(start.notice.is_some_and(|notice| notice.seed_ignored));
    }

    #[test]
    fn a_new_month_after_a_start_with_new_or_no_flag_is_a_new_one() {
        for start in [&["--home", "--new"][..], &["--home"], &[]] {
            let scratch = Scratch::new(&format!("home-new-month-{}", start.len()));
            let save = staged_copy(&scratch, "free_use_d46");
            let args = [start, &["--home-save", save.to_str().unwrap()][..]].concat();
            let mut app = launch_app_with(&scratch, &args, |_| {});
            frames(&mut app, 2);
            stand_at(&mut app, loaded(&save), HomeSpeed::Paused);
            frames(&mut app, 2);
            close_the_month(&mut app);

            press_the_new_month_button(&mut app);

            assert_a_new_month_is_on_the_screen(&mut app);
        }
    }

    #[test]
    fn a_new_month_after_a_replay_is_played_not_replayed() {
        let scratch = Scratch::new("home-new-month-replay");
        // Copied without its hashes, whose last line would end the replay before the close.
        let log = scratch.0.join("close.log");
        fs::copy(FREE_USE_CLOSE_LOG, &log).unwrap();
        let save = scratch.0.join("save.ron");
        let args = [
            "--home-replay",
            log.to_str().unwrap(),
            "--home-save",
            save.to_str().unwrap(),
        ];
        let mut app = launch_app_with(&scratch, &args, |_| {});
        frames(&mut app, 2);
        let game_mut = app.world_mut().resource_mut::<HomeGame>().into_inner();
        replay_steps(&mut game_mut.sim, &game_mut.log, FREE_USE_CLOSE, |_, _| {});
        frames(&mut app, 3 * FIXED_STEPS_PER_HOME_TICK);
        assert!(game(&app).sim.ledger().closed);

        press_the_new_month_button(&mut app);

        assert_a_new_month_is_on_the_screen(&mut app);
        assert!(!app.world().contains_resource::<HomeReplay>());
        reach_tick(&mut app, 1);
        assert!(game(&app).sim.ledger().prompts.contains(&Prompt::StartCard));
    }

    #[test]
    fn a_new_month_after_a_recorded_one_leaves_its_recording_alone() {
        let scratch = Scratch::new("home-new-month-record");
        let record = scratch.0.join("month.log");
        let save = scratch.0.join("save.ron");
        let args = [
            "--home",
            "--new",
            "--home-save",
            save.to_str().unwrap(),
            "--home-record",
            record.to_str().unwrap(),
        ];
        let mut app = launch_app_with(&scratch, &args, |_| {});
        frames(&mut app, 2);
        let finished = Path::new(STAGED_SAVES).join("free_use_d46.ron");
        stand_at(&mut app, loaded(&finished), HomeSpeed::Paused);
        fs::write(&record, "the closed Month's log").unwrap();
        frames(&mut app, 2);
        close_the_month(&mut app);

        press_the_new_month_button(&mut app);
        begin(&mut app);
        reach_tick(
            &mut app,
            HomeData::builtin().unwrap().clock.hash_every_ticks,
        );

        assert_eq!(
            fs::read_to_string(&record).unwrap(),
            "the closed Month's log"
        );
    }

    #[test]
    fn a_new_month_in_rock_city_stays_in_rock_city() {
        let scratch = Scratch::new("home-new-month-rock-city");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        frames(&mut app, 2);
        let finished = Path::new(STAGED_SAVES).join("free_use_d46.ron");
        stand_at(&mut app, loaded(&finished), HomeSpeed::Paused);
        frames(&mut app, 2);
        close_the_month(&mut app);

        press_the_new_month_button(&mut app);

        assert_eq!(state(&app), AppState::Home);
        assert_eq!(*app.world().resource::<HomeMode>(), HomeMode::RockCity);
        // Seeded as a `--rock-city` start seeds its Month.
        let sim = &game(&app).sim;
        assert!(sim.day() == 2 && !sim.ledger().closed, "day {}", sim.day());
        assert_eq!(home_cameras(&mut app), 1);
    }

    #[test]
    fn a_month_whose_write_at_the_close_failed_is_in_the_list_after_the_button() {
        let scratch = Scratch::new("home-new-month-late-write");
        let (mut app, save) = at_the_summary(&scratch, &["--home", "--continue"], &[]);
        until_the_writer_is_idle(&mut app);
        let finished = fs::read_to_string(&save).unwrap();
        // As if that write had failed: the file still holds the running Month.
        fs::copy(Path::new(STAGED_SAVES).join("free_use_d46.ron"), &save).unwrap();

        press_the_new_month_button(&mut app);

        assert_a_new_month_is_on_the_screen(&mut app);
        assert_kept(&save, &finished);
    }

    #[test]
    fn a_failed_write_keeps_the_player_on_the_summary_with_one_alert() {
        use crate::home::cards::SummaryDialog;

        let scratch = Scratch::new("home-new-month-not-saved");
        // The finished Month cannot be kept, so the save that holds it is not replaced.
        fs::write(scratch.0.join("save-slots"), "a file, not a folder").unwrap();
        let (mut app, save) = at_the_summary(&scratch, &["--home", "--continue"], &[]);
        until_the_writer_is_idle(&mut app);
        let finished = fs::read_to_string(&save).unwrap();
        assert!(closed(&save));

        press_the_new_month_button(&mut app);

        assert_eq!(state(&app), AppState::Home);
        assert!(game(&app).sim.ledger().closed);
        assert_eq!(count::<SummaryDialog>(&mut app), 1);
        let not_kept = "The finished Month could not be kept, so the Table was not saved:";
        let alerts = alert_texts(&app);
        assert_eq!(
            alerts
                .iter()
                .filter(|alert| alert.starts_with(not_kept))
                .count(),
            1,
            "{alerts:?}"
        );
        assert_eq!(fs::read_to_string(&save).unwrap(), finished);
    }

    /// Leaves a closed Month for the menu, which drops it, then enters Home from `source`.
    fn assert_home_entered_from_opens_a_new_month(source: AppState) {
        let scratch = Scratch::new(&format!("home-entered-from-{source:?}"));
        let save = closed_save(&scratch);
        let args = [
            "--home",
            "--continue",
            "--home-save",
            save.to_str().unwrap(),
        ];
        let mut app = launch_app_with(&scratch, &args, |_| {});
        frames(&mut app, 2);
        stand_at(&mut app, loaded(&save), HomeSpeed::Paused);
        go_to(&mut app, AppState::Menu);
        go_to(&mut app, source);
        assert_eq!(state(&app), source);
        assert!(!app.world().contains_resource::<HomeGame>());

        go_to(&mut app, AppState::Home);
        assert_eq!(state(&app), AppState::Home);
        assert!(!app.world().contains_resource::<OpenedNotice>());
        let sim = &game(&app).sim;
        assert!(sim.tick() <= 1 && sim.day() == 1);
        assert!(!sim.ledger().closed);
    }

    #[test]
    fn home_entered_from_loading_without_a_month_opens_one() {
        assert_home_entered_from_opens_a_new_month(AppState::Loading);
    }

    #[test]
    fn home_entered_from_the_match_without_a_month_opens_one() {
        assert_home_entered_from_opens_a_new_month(AppState::Match);
    }

    #[test]
    fn home_entered_from_the_results_without_a_month_opens_one() {
        assert_home_entered_from_opens_a_new_month(AppState::Results);
    }

    fn the_one<C: Component>(app: &mut App) -> Entity {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<C>>()
            .single(world)
            .unwrap()
    }

    // Finished Months (owner, 23/12/2026): every way in goes through the writer, which keeps them.

    /// One Month is kept beside `save`, and its file holds `finished`.
    fn assert_kept(save: &Path, finished: &str) {
        let months = finished_months::kept_months(save);
        assert_eq!(months.len(), 1, "{months:?}");
        assert_eq!(fs::read_to_string(&months[0].path).unwrap(), finished);
    }

    #[test]
    fn rule_2_a_new_start_keeps_the_finished_month_at_its_first_write() {
        let scratch = Scratch::new("home-finished-new-start");
        let save = closed_save(&scratch);
        let finished = fs::read_to_string(&save).unwrap();
        let mut app = home_app(&scratch, &[]);
        assert!(finished_months::kept_months(&save).is_empty());

        stand_at(&mut app, before_the_dawn_of_day_2(), HomeSpeed::One);
        reach_tick(&mut app, dawn_of(2) + 1);
        until_the_writer_is_idle(&mut app);

        assert_kept(&save, &finished);
        assert!(!closed(&save));
    }

    #[test]
    fn rule_2_quitting_the_next_month_keeps_the_finished_one_first() {
        let scratch = Scratch::new("home-finished-quit");
        let save = closed_save(&scratch);
        let finished = fs::read_to_string(&save).unwrap();
        let mut app = home_app_at(&save, &scratch, &["--home", "--continue"], &[]);

        app.world_mut().write_message(AppExit::Success);
        app.update();

        assert_kept(&save, &finished);
        assert!(!closed(&save));
    }

    #[test]
    fn rule_2_the_button_of_the_summary_keeps_the_month() {
        let scratch = Scratch::new("home-finished-new-month-button");
        let (mut app, save) = at_the_summary(&scratch, &["--home", "--continue"], &[]);

        press_the_new_month_button(&mut app);

        let finished = fs::read_to_string(&save).unwrap();
        assert!(closed(&save));
        assert_kept(&save, &finished);

        stand_at(&mut app, before_the_dawn_of_day_2(), HomeSpeed::One);
        reach_tick(&mut app, dawn_of(2) + 1);
        until_the_writer_is_idle(&mut app);

        assert_kept(&save, &finished);
        assert!(!closed(&save));
    }

    #[test]
    fn rule_4_a_month_that_cannot_be_kept_is_not_saved_over_and_the_next_write_tries_again() {
        let scratch = Scratch::new("home-finished-not-kept");
        let save = closed_save(&scratch);
        let finished = fs::read_to_string(&save).unwrap();
        let slots = scratch.0.join("save-slots");
        fs::write(&slots, "a file, not a folder").unwrap();
        let mut app = home_app(&scratch, &[]);

        stand_at(&mut app, before_the_dawn_of_day_2(), HomeSpeed::One);
        reach_tick(&mut app, dawn_of(2) + 1);
        until_the_writer_is_idle(&mut app);

        assert_eq!(fs::read_to_string(&save).unwrap(), finished);
        let not_kept = "The finished Month could not be kept, so the Table was not saved:";
        assert!(
            alert_texts(&app)
                .iter()
                .any(|alert| alert.starts_with(not_kept)),
            "{:?}",
            alert_texts(&app)
        );

        fs::remove_file(&slots).unwrap();
        app.world_mut().write_message(AppExit::Success);
        app.update();
        assert_kept(&save, &finished);
        assert!(!closed(&save));
    }

    // M12 Task 11 (R062): the Call on screen and the run to the Weighing gate. These apps have no
    // battle to go to (`travel.rs` adds it), so Home reaches the gate once and stays there.

    /// The tick the staged `call_planet` log stops at: the dawn of day 15 stepped, the Call open.
    const AT_THE_CALL: HomeTick = 3_361;

    /// The `call_planet` log replayed to the Call, with that log.
    fn replayed_to_the_call() -> (HomeSim, HomeLog) {
        let (sim, log) = replayed_staged_log("call_planet", AT_THE_CALL);
        assert_eq!(sim.tick(), AT_THE_CALL);
        assert_eq!(sim.ledger().prompts, [Prompt::Call]);
        assert!(sim.ledger().weighing.is_some());
        (sim, log)
    }

    /// A live `--home --new` app (with `extra` flags) standing at the Call with the log that got
    /// there, at `speed`; the update this makes opens Nadia's box.
    fn live_at_the_call(scratch: &Scratch, extra: &[&str], speed: HomeSpeed) -> App {
        let mut app = home_app(scratch, extra);
        let (sim, log) = replayed_to_the_call();
        stand_at(&mut app, sim, speed);
        app.world_mut().resource_mut::<HomeGame>().log = log;
        app.update();
        assert_eq!(count::<StoryBox>(&mut app), 1);
        app
    }

    fn count<C: Component>(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query_filtered::<(), With<C>>().iter(world).count()
    }

    /// Every `HomeEventMsg` since `cursor`, as (tick, event).
    fn events_since(
        app: &App,
        cursor: &mut MessageCursor<HomeEventMsg>,
    ) -> Vec<(HomeTick, HomeEvent)> {
        let messages = app.world().resource::<Messages<HomeEventMsg>>();
        cursor
            .read(messages)
            .map(|message| (message.tick, message.event.clone()))
            .collect()
    }

    /// Taps `key`, reading the events of both frames; messages live two frames.
    fn tap_reading(
        app: &mut App,
        key: KeyCode,
        cursor: &mut MessageCursor<HomeEventMsg>,
        seen: &mut Vec<(HomeTick, HomeEvent)>,
    ) {
        tap(app, key);
        seen.extend(events_since(app, cursor));
    }

    /// Updates until the gate holds the clock, reading the events, and fails unless the clock went
    /// from the Call to the gate in one frame.
    fn until_the_gate(
        app: &mut App,
        cursor: &mut MessageCursor<HomeEventMsg>,
        seen: &mut Vec<(HomeTick, HomeEvent)>,
    ) {
        for _ in 0..2 * FIXED_STEPS_PER_HOME_TICK {
            if awaiting_the_result(app) {
                break;
            }
            app.update();
            seen.extend(events_since(app, cursor));
            let tick = game(app).sim.tick();
            assert!(tick == AT_THE_CALL || tick == the_gate(), "tick {tick}");
        }
        assert!(awaiting_the_result(app));
    }

    fn go_to_weighings(log: &HomeLog) -> Vec<HomeTick> {
        log.commands
            .iter()
            .filter(|command| command.action == HomeAction::GoToWeighing)
            .map(|command| command.tick)
            .collect()
    }

    /// The hash lines written so far for the recording, `<tick> <16 hex>`.
    fn recorded_hashes(app: &App) -> Vec<String> {
        game(app)
            .recording
            .as_ref()
            .expect("the app records")
            .hashes
            .clone()
    }

    fn hash_lines_at(hashes: &[String], tick: HomeTick) -> usize {
        let prefix = format!("{tick} ");
        hashes
            .iter()
            .filter(|line| line.starts_with(&prefix))
            .count()
    }

    fn assert_still_home(app: &App) {
        assert_eq!(
            *app.world().resource::<State<AppState>>().get(),
            AppState::Home
        );
    }

    #[test]
    fn the_run_to_the_gate_sends_every_event_of_the_rest_of_day_fifteen() {
        let scratch = Scratch::new("home-call-run-to-gate");
        let record = scratch.0.join("call.log");
        let flags = ["--home-record", record.to_str().unwrap()];
        let mut app = live_at_the_call(&scratch, &flags, HomeSpeed::One);
        let mut cursor = app
            .world()
            .resource::<Messages<HomeEventMsg>>()
            .get_cursor_current();
        let mut seen = Vec::new();

        tap_reading(&mut app, KeyCode::Enter, &mut cursor, &mut seen);
        assert_eq!(count::<CallBanner>(&mut app), 1);
        tap_reading(&mut app, KeyCode::Enter, &mut cursor, &mut seen);
        let tick = game(&app).sim.tick();
        assert!(tick == AT_THE_CALL || tick == the_gate(), "tick {tick}");
        until_the_gate(&mut app, &mut cursor, &mut seen);

        let dusk = dusk_of(15);
        assert!(seen.contains(&(AT_THE_CALL, HomeEvent::Called)));
        assert!(
            seen.iter()
                .any(|(tick, event)| *tick == dusk && matches!(event, HomeEvent::Dusk { .. }))
        );
        assert!(seen.iter().any(|(tick, event)| *tick == dusk
            && matches!(
                event,
                HomeEvent::BenchDay {
                    bench: BenchId(1),
                    ..
                }
            )));
        assert!(seen.contains(&(the_gate(), HomeEvent::PromptOpened(Prompt::AwaitResult))));
        // The held step at the gate writes no hash line: one line at 3540 and one at 3600.
        let hashes = recorded_hashes(&app);
        assert_eq!(
            (
                hash_lines_at(&hashes, dusk),
                hash_lines_at(&hashes, the_gate())
            ),
            (1, 1)
        );
        // The recorded log replays headless to the same hashes as the app wrote.
        let (log, written) = log_and_hashes(&record);
        assert_eq!(go_to_weighings(&log), [AT_THE_CALL]);
        assert_eq!(written, hashes);
        let headless = headless_hashes(HomeData::builtin().unwrap(), &log, the_gate());
        assert!(headless.ends_with(&hashes), "{hashes:?}");
    }

    #[test]
    fn enter_twice_on_the_banner_reaches_the_gate_once() {
        let scratch = Scratch::new("home-call-enter-twice");
        let record = scratch.0.join("call.log");
        let flags = ["--home-record", record.to_str().unwrap()];
        let mut app = live_at_the_call(&scratch, &flags, HomeSpeed::One);
        for _ in 0..4 {
            tap(&mut app, KeyCode::Enter);
        }
        frames(&mut app, 80);

        let sim = &game(&app).sim;
        assert_eq!(go_to_weighings(&game(&app).log), [AT_THE_CALL]);
        assert_eq!(sim.tick(), the_gate());
        assert_eq!(sim.ledger().prompts, [Prompt::AwaitResult]);
        assert_eq!(sim.ledger().weighing_starts, 1);
        assert_eq!(hash_lines_at(&recorded_hashes(&app), the_gate()), 1);
        assert!(game(&app).outbox.is_empty());
        // Without `travel.rs` Home holds at the gate.
        assert_still_home(&app);
    }

    #[test]
    fn go_to_weighing_while_paused_still_reaches_the_gate_once() {
        let scratch = Scratch::new("home-call-paused");
        let record = scratch.0.join("call.log");
        let flags = ["--home-record", record.to_str().unwrap()];
        let mut app = live_at_the_call(&scratch, &flags, HomeSpeed::One);
        let mut cursor = app
            .world()
            .resource::<Messages<HomeEventMsg>>()
            .get_cursor_current();
        let mut seen = Vec::new();

        tap_reading(&mut app, KeyCode::Space, &mut cursor, &mut seen);
        assert_eq!(game(&app).speed, HomeSpeed::Paused);
        tap_reading(&mut app, KeyCode::Enter, &mut cursor, &mut seen);
        tap_reading(&mut app, KeyCode::Enter, &mut cursor, &mut seen);
        until_the_gate(&mut app, &mut cursor, &mut seen);

        assert_eq!(go_to_weighings(&game(&app).log), [AT_THE_CALL]);
        assert_eq!(game(&app).sim.tick(), the_gate());
        assert!(
            seen.iter().any(
                |(tick, event)| *tick == dusk_of(15) && matches!(event, HomeEvent::Dusk { .. })
            )
        );
        assert_eq!(hash_lines_at(&recorded_hashes(&app), the_gate()), 1);
        // The run leaves the speed as it was.
        assert_eq!(game(&app).speed, HomeSpeed::Paused);

        // Without `travel.rs` Home holds at the gate, paused or not.
        frames(&mut app, 80);
        set_speed(&mut app, HomeSpeed::One);
        frames(&mut app, 20);
        assert_eq!(game(&app).sim.tick(), the_gate());
        assert_eq!(game(&app).sim.ledger().prompts, [Prompt::AwaitResult]);
        assert_eq!(go_to_weighings(&game(&app).log), [AT_THE_CALL]);
        assert_eq!(hash_lines_at(&recorded_hashes(&app), the_gate()), 1);
        assert_still_home(&app);
    }

    #[test]
    fn the_gate_save_of_the_run_reloads_on_the_weighing_was_not_finished_card() {
        let scratch = Scratch::new("home-call-gate-reload");
        let mut app = live_at_the_call(&scratch, &[], HomeSpeed::Paused);
        tap(&mut app, KeyCode::Enter);
        tap(&mut app, KeyCode::Enter);
        app.update();
        assert!(awaiting_the_result(&app));
        // `step_home` flushed the save in the frame of the run, with nothing left to write.
        assert!(writer(&app).idle());
        let save = game(&app).save_path.clone();
        assert_eq!(loaded(&save).state_hash(), game(&app).sim.state_hash());

        let mut reloaded = home_app_at(&save, &scratch, &["--home", "--continue"], &[]);
        reloaded.update();
        assert_eq!(game(&reloaded).sim.tick(), the_gate());
        assert!(awaiting_the_result(&reloaded));
        assert_eq!(game(&reloaded).sim.ledger().weighing_starts, 1);
        assert_eq!(
            game(&reloaded).sim.state_hash(),
            game(&app).sim.state_hash()
        );
        assert_eq!(
            card_texts(&mut reloaded),
            ["The Weighing was not finished", "Go to the Cradle"]
        );
        assert_eq!(count::<StoryBox>(&mut reloaded), 0);
    }

    #[test]
    fn a_replay_through_the_call_takes_no_enter_and_runs_no_gate() {
        let scratch = Scratch::new("home-call-replay");
        let mut app = home_app(&scratch, &["--home-replay", LONG_COUNT_LOG]);
        let (sim, mut log) = replayed_to_the_call();
        log.push(HomeCommand {
            tick: AT_THE_CALL,
            action: HomeAction::GoToWeighing,
        });
        stand_at(&mut app, sim, HomeSpeed::One);
        app.world_mut().resource_mut::<HomeGame>().log = log;
        let mut cursor = app
            .world()
            .resource::<Messages<HomeEventMsg>>()
            .get_cursor_current();
        let mut seen = Vec::new();

        tap_reading(&mut app, KeyCode::Enter, &mut cursor, &mut seen);
        tap_reading(&mut app, KeyCode::Enter, &mut cursor, &mut seen);
        assert_eq!(count::<CallBanner>(&mut app), 0, "Enter is off in a replay");
        // The replay applies its logged answer and steps on at its rate: no run to the gate.
        for _ in 0..2 * FIXED_STEPS_PER_HOME_TICK {
            if game(&app).sim.tick() > AT_THE_CALL {
                break;
            }
            app.update();
            seen.extend(events_since(&app, &mut cursor));
        }
        assert_eq!(game(&app).sim.tick(), AT_THE_CALL + 1);
        assert!(seen.contains(&(AT_THE_CALL, HomeEvent::Called)));
        frames(&mut app, 2);
        assert!(game(&app).sim.tick() <= AT_THE_CALL + 2);
        assert_eq!(go_to_weighings(&game(&app).log), [AT_THE_CALL]);
        assert!(game(&app).outbox.is_empty());
    }
}
