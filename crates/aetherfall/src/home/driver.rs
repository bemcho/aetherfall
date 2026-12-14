//! Runs the integer Home simulation from Bevy's 20 Hz fixed update.

use std::{
    error::Error,
    fmt, fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use af_home::{
    command::{HomeAction, HomeCommand, HomeEvent, Prompt},
    data::HomeData,
    ledger::Job,
    save::default_save_path,
    sim::{HomeSetup, HomeSim},
    time::HomeTick,
    trace::{HomeLog, home_hashes_text},
};
use af_sim::trace::{hash_line, read_fixture};
use bevy::prelude::*;
use gt_settings::{SettingsSystems, settings_closed};

use crate::{AppState, args::Flags, pause::pause_closed};

pub(crate) use super::HomeSystems;
use super::{
    layout::{TableLayout, load_table},
    text::HomeText,
};
pub use af_home::rate::{HomeRate, HomeSpeed};

#[derive(Resource)]
pub struct HomeGame {
    pub sim: HomeSim,
    pub log: HomeLog,
    pub outbox: Vec<HomeAction>,
    pub speed: HomeSpeed,
    pub rate: HomeRate,
    pub save_path: PathBuf,
    recording: Option<HomeRecording>,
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

pub fn build_home(flags: &Flags) -> Result<HomeGame, String> {
    prepare_home(flags).map(|(game, _)| game)
}

fn prepare_home(flags: &Flags) -> Result<(HomeGame, Option<HomeReplay>), String> {
    let recording = flags
        .home_record
        .as_deref()
        .map(HomeRecording::new)
        .transpose()
        .map_err(|error| error.to_string())?;
    let data = match &flags.data {
        Some(dir) => HomeData::from_dir(dir),
        None => HomeData::builtin(),
    }
    .map_err(|error| error.to_string())?;
    let rate = HomeRate::new(data.clock.fast_multiplier);
    let data_hash = data.hash();
    let (log, replay) = if let Some(path) = &flags.home_replay {
        let (log, replay) = read_replay(path).map_err(|error| error.to_string())?;
        if log.data_hash != data_hash {
            warn!(
                "--home-replay: {}: the log was recorded with other data (log {:016x}, loaded {data_hash:016x})",
                path.display(),
                log.data_hash
            );
        }
        (log, Some(replay))
    } else {
        let setup = HomeSetup {
            age_seed: 1,
            fast_from_start: flags.home_debug,
        };
        (HomeLog::new(data_hash, None, setup), None)
    };
    let sim = HomeSim::new(data, &log.setup).map_err(|error| match &flags.home_replay {
        Some(path) => HomeReplayError::new(path, error).to_string(),
        None => error.to_string(),
    })?;
    // M9 resolves the path here. Reading and writing saves starts in M13.
    let save_path = flags.home_save.clone().unwrap_or_else(default_save_path);

    let game = HomeGame {
        sim,
        log,
        outbox: Vec::new(),
        speed: HomeSpeed::One,
        rate,
        save_path,
        recording,
    };
    Ok((game, replay))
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

pub fn build_look(flags: &Flags) -> Result<HomeLook, String> {
    let table = load_table(flags.data.as_deref()).map_err(|error| error.to_string())?;
    let text = match &flags.data {
        Some(dir) => HomeText::from_dir(dir),
        None => HomeText::builtin(),
    }
    .map_err(|error| error.to_string())?;
    Ok(HomeLook { table, text })
}

pub(crate) fn add_driver(app: &mut App, flags: &Flags) {
    let (game, replay) =
        prepare_home(flags).unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
    let look = build_look(flags).unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
    if let Some(replay) = replay {
        app.insert_resource(replay);
    }
    app.insert_resource(game)
        .insert_resource(look)
        .add_message::<HomeEventMsg>()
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
}

fn suppress_replay_preview_shortcuts(mut keys: ResMut<ButtonInput<KeyCode>>) {
    // Rock City reads these raw shortcuts outside HomeSystems::Input.
    keys.clear_just_pressed(KeyCode::F5);
    keys.clear_just_pressed(KeyCode::F9);
}

fn step_home(mut game: ResMut<HomeGame>, mut messages: MessageWriter<HomeEventMsg>) {
    if game.speed == HomeSpeed::Paused {
        if !game.outbox.is_empty() {
            game.apply_held(&mut messages);
        }
        return;
    }
    for _ in 0..game.steps_due() {
        game.step(&mut messages);
        if game.opened_a_pausing_prompt() || game.proved_research() {
            game.pause_for_the_player();
            break;
        }
    }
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
    game.outbox.clear();
    if progress.finished {
        return;
    }
    for _ in 0..game.steps_due() {
        let tick = game.sim.tick();
        if replay.until == Some(tick) || progress.attempted == Some(tick) {
            break;
        }
        // A blocking prompt can hold the tick after its recorded commands were consumed.
        progress.attempted = Some(tick);
        game.replay_step(&mut messages);
    }
    let tick = game.sim.tick();
    if replay.until == Some(tick) {
        game.speed = HomeSpeed::Paused;
        progress.finished = true;
        info!("Home replay done {tick}");
    }
}

impl HomeGame {
    fn steps_due(&mut self) -> u32 {
        self.rate.advance(self.speed)
    }

    pub(super) fn step(&mut self, messages: &mut MessageWriter<HomeEventMsg>) {
        let tick = self.sim.tick();
        let first = self.log_outbox(tick);
        // A prompt can hold the same tick across several steps. Apply each live action once.
        self.sim.step(&self.log.commands[first..]);
        self.finish_step(tick, messages);
    }

    fn replay_step(&mut self, messages: &mut MessageWriter<HomeEventMsg>) {
        let tick = self.sim.tick();
        self.sim.step(self.log.for_tick(tick));
        self.finish_step(tick, messages);
    }

    fn apply_held(&mut self, messages: &mut MessageWriter<HomeEventMsg>) {
        let tick = self.sim.tick();
        let first = self.log_outbox(tick);
        self.sim.apply_held(&self.log.commands[first..]);
        self.emit_events(tick, messages);
    }

    /// Whether the last step opened a prompt that does not hold the clock but waits for the
    /// player: the Tender card, or the free-use buttons once the lamp is out (M14).
    fn opened_a_pausing_prompt(&self) -> bool {
        self.sim.events().iter().any(|event| {
            matches!(
                event,
                HomeEvent::PromptOpened(Prompt::Tender | Prompt::FreeUse)
            )
        })
    }

    /// Whether the last step finished a Research project: Long Count's proof in M10.
    fn proved_research(&self) -> bool {
        finishes_research(self.sim.events())
    }

    /// Live Home pauses itself on the Tender and free-use prompts and on a Research proof, so the
    /// player can read the card and see the proof (HA H23). A replay never pauses itself.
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
    use std::time::Duration;

    use af_home::{
        command::HomeRefusal,
        ids::{BenchId, PlotId, ProjectId},
        jobs::JobChoice,
        ledger::DiscoveryState,
        rate::FIXED_STEPS_PER_HOME_TICK,
        testkit::{run_to_tick, start_day1},
        time::{dawn_of, dusk_of},
        trace::{HOME_LAYOUT_VERSION, replay_steps, run_log},
    };
    use af_sim::fixed::aether;
    use bevy::{input_focus::InputFocus, time::TimeUpdateStrategy};
    use gt_settings::SettingsOpen;

    use super::*;
    use crate::{
        args,
        driver::{self as battle, build_match},
        home::{add_home, home_app_with, input::fast_speed_lock_line, reach_tick},
        tests::{FRAME, Scratch, base_app, launch_app_with, tap},
        ui_theme::add_ui_theme,
    };

    const LONG_COUNT_LOG: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../af_home/tests/fixtures/long_count_day10.log"
    );
    const LONG_COUNT_END: HomeTick = 2_400;
    /// The tick after Long Count's proof at the dusk of day 10, when the Tender card is open.
    const TENDER_OPEN: HomeTick = 2_341;

    fn flags(args: &[&str]) -> Flags {
        args::parse(&args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>()).unwrap()
    }

    fn home_app(scratch: &Scratch, extra: &[&str]) -> App {
        let save_path = scratch.0.join("save.ron");
        let home = [
            "--home",
            "--new",
            "--home-save",
            save_path.to_str().unwrap(),
        ];
        let args = [&home[..], extra].concat();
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
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/home/saves/free_use_d46.log");
        let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let log = HomeLog::from_text(&text).unwrap();
        let mut sim = HomeSim::new(HomeData::builtin().unwrap(), &log.setup).unwrap();
        replay_steps(&mut sim, &log, dawn_of(46), |_, _| {});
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
    fn the_proof_does_not_pause_a_replay() {
        let scratch = Scratch::new("home-replay-proof");
        let mut app = home_app(&scratch, &["--home-replay", LONG_COUNT_LOG]);
        let after_the_proof = long_count_proof_step() + 1;

        reach_tick(&mut app, after_the_proof);
        let long_count = &game(&app).sim.data().jobs.long_count.discovery;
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
        let mut normal = home_app(&scratch, &["--home-debug"]);
        let mut switched = home_app(&scratch, &["--home-debug"]);
        let mut accelerated = home_app(&scratch, &["--home-debug", "--speed", "16"]);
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
        tap(&mut switched, KeyCode::Minus);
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

        let expected = run_log(game(&normal).sim.data().clone(), &game(&normal).log, 240);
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

        let flags = flags(&["--home-replay", path.to_str().unwrap(), "--home-debug"]);
        let (game, replay) = prepare_home(&flags).unwrap();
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
        let rules = &game(&app).sim.data().jobs.long_count;
        let assign = HomeAction::Assign {
            bench: BenchId(rules.bench),
            job: JobChoice::Research {
                discovery: rules.discovery.clone(),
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

        resume_after_the_tender_pause(&mut app);
        reach_tick(&mut app, LONG_COUNT_END);
        let (log, hashes) = log_and_hashes(&path);
        let data = HomeData::builtin().unwrap();
        assert_eq!(hashes.len(), 40);
        assert_eq!(hashes, run_log(data, &log, LONG_COUNT_END));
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
            run_log(HomeData::builtin().unwrap(), &log, LONG_COUNT_END)
        );
        assert_home_hash_lines(&app, &hashes);
    }

    #[test]
    fn the_home_resources_exist_from_the_build_in_any_start_state() {
        let scratch = Scratch::new("home-resources-at-build");
        for state in [AppState::Loading, AppState::Menu, AppState::Match] {
            let mut app = base_app(&scratch, &[]);
            app.insert_state(state);
            add_home(&mut app, &flags(&[]));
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
        let home = include_str!("../../../../data/home/home.ron");
        let table = include_str!("../../../../data/home/table.ron");
        fs::write(dir.join("pattern_book.ron"), pattern_book).unwrap();
        fs::write(dir.join("tree_pla.ron"), tree).unwrap();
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
}
