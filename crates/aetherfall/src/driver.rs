//! Match setup, fixed simulation steps and recording.

use std::{
    collections::VecDeque,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

use af_bot::{Bot, BotRules};
use af_home::rate::HomeSpeed;
use af_sim::{
    Action, Command, Seat, Sim, SimEvent, SquadId, TICK_HZ, Tick,
    data::GameData,
    trace::{CommandLog, MatchSetup, Scenario, hash_line, hashes_text},
};
use bevy::{app::RunFixedMainLoopSystems, prelude::*};
use gt_settings::settings_closed;

use crate::{
    AppState, MatchSystems,
    args::Flags,
    convert::metres,
    home::travel::Weighing,
    pause::pause_closed,
    script::{ScriptAct, ScriptEvent},
    time_buttons::speed_name,
};

/// The time between two steps of the simulation at normal speed, at Home and in a battle.
const STEP: Duration = Duration::from_millis(1_000 / TICK_HZ as u64);

const PREVIEW_SCENARIO_PATH: &str = "data/scenarios/plateau_firefight.ron";
const PREVIEW_SCENARIO: &str = include_str!("../../../data/scenarios/plateau_firefight.ron");

#[derive(Resource)]
pub struct Match {
    pub sim: Sim,
    pub human: Seat,
    pub log: CommandLog,
    pub outbox: Vec<Action>,
}

impl Match {
    /// A new battle of what `log` sets up, seen from `human`'s seat.
    pub(crate) fn new(data: GameData, log: CommandLog, human: Seat) -> Result<Self, String> {
        let sim = Sim::new(data, &log.setup).map_err(|error| error.to_string())?;
        Ok(Self {
            sim,
            human,
            log,
            outbox: Vec::new(),
        })
    }

    /// Whether time has run in this battle.
    pub(crate) fn has_begun(&self) -> bool {
        self.sim.tick() > self.log.setup.scenario.start_tick
    }
}

/// How fast the steps of the battle follow each other, as the player chose. It changes when a step
/// comes and never what it does, so no hash and no command knows of it.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BattlePace {
    speed: HomeSpeed,
    /// What play goes back to from a pause.
    before_pause: HomeSpeed,
}

impl BattlePace {
    pub(crate) const RUNNING: Self = Self {
        speed: HomeSpeed::One,
        before_pause: HomeSpeed::One,
    };
    pub(crate) const PAUSED: Self = Self {
        speed: HomeSpeed::Paused,
        before_pause: HomeSpeed::One,
    };

    /// The pace a new battle opens at.
    pub(crate) fn of_flags(flags: &Flags) -> Self {
        if opens_running(flags) {
            Self::RUNNING
        } else {
            Self::PAUSED
        }
    }

    pub(crate) fn speed(self) -> HomeSpeed {
        self.speed
    }

    pub(crate) fn is_paused(self) -> bool {
        self.speed == HomeSpeed::Paused
    }

    pub(crate) fn toggle_pause(&mut self) {
        if self.is_paused() {
            self.speed = self.before_pause;
        } else {
            self.before_pause = self.speed;
            self.speed = HomeSpeed::Paused;
        }
        self.log();
    }

    /// Time runs at `speed` from now on.
    pub(crate) fn run_at(&mut self, speed: HomeSpeed) {
        *self = Self {
            speed,
            before_pause: speed,
        };
        self.log();
    }

    fn log(self) {
        info!("Battle speed: {}", speed_name(self.speed));
    }
}

/// Whether a battle of this launch runs from its first frame instead of waiting for the player.
/// That is so where nobody is there to press play: in a walk, beside the scripted opponent of
/// `--bot`, at a raised `--speed`, and in a battle the flags themselves ask for, which every
/// `--script`, `--replay` and `--record` does. `--paused-start` wins over all of them.
fn opens_running(flags: &Flags) -> bool {
    !flags.paused_start
        && (flags.agent_playtest || flags.bot || flags.speed > 1 || flags.battle_requested)
}

#[derive(Message, Clone, Debug)]
pub struct SimEventMsg {
    pub tick: Tick,
    pub event: SimEvent,
    pub known_to_human: bool,
}

// Events can refer to squads removed by the step. Keep the pre-step IDs
// in simulation order so membership needs no sort or per-tick tree.
fn capture_visible(sim: &Sim, human: Seat, ids: &mut Vec<SquadId>) {
    ids.clear();
    ids.extend(
        sim.squads()
            .filter(|squad| sim.sees(human, squad.id))
            .map(|squad| squad.id),
    );
    debug_assert!(ids.is_sorted());
}

fn event_known_to_human(event: &SimEvent, human: Seat, visible_before_step: &[SquadId]) -> bool {
    match event {
        SimEvent::VolleyFired { squad, .. } | SimEvent::SquadLost { squad, .. } => {
            visible_before_step.binary_search(squad).is_ok()
        }
        SimEvent::UnderAttack { seat, .. } => *seat == human,
        _ => true,
    }
}

#[derive(Message, Clone, Copy, Debug)]
pub struct LookAt {
    pub x_m: f32,
    pub y_m: f32,
    pub distance_m: f32,
}

#[derive(Resource)]
pub struct Driver {
    pub replaying: bool,
    pub script: VecDeque<ScriptEvent>,
    pub record: Option<PathBuf>,
    pub hashes: Vec<String>,
    /// The initial or most recent checkpoint hash, updated every step for a battle trace.
    pub last_hash: u64,
    pub sim_ms: f32,
}

impl Driver {
    /// The driver of a battle that starts at `sim`: no script, no replay and no hash line yet.
    pub(crate) fn fresh(sim: &Sim, record: Option<PathBuf>) -> Self {
        Self {
            replaying: false,
            script: VecDeque::new(),
            record,
            hashes: Vec::new(),
            last_hash: sim.state_hash(),
            sim_ms: 0.0,
        }
    }

    /// The driver of the battle the launch flags ask for.
    pub(crate) fn of_flags(sim: &Sim, flags: &Flags) -> Self {
        Self {
            replaying: flags.replay.is_some(),
            script: flags.script.clone().into(),
            ..Self::fresh(sim, flags.record.clone())
        }
    }
}

/// The scripted player of the seat the human does not play (`--bot`).
#[derive(Resource)]
struct Opponent(Bot);

impl Opponent {
    fn seated(seat: Seat) -> Self {
        let rules =
            BotRules::builtin().unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
        info!("Opponent: {seat:?} gives its own orders");
        Self(Bot::new(seat, rules))
    }

    /// This tick's orders, with a warning when some had to be held back.
    fn orders(&mut self, sim: &Sim) -> Vec<Action> {
        let before = self.0.withheld();
        let orders = self.0.think(sim);
        let withheld = self.0.withheld();
        if withheld > before {
            warn!("Opponent: orders the battle would refuse were not given, {withheld} so far");
        }
        orders
    }
}

fn add_opponent(app: &mut App, seat: Seat) {
    app.insert_resource(Opponent::seated(seat));
}

/// Puts a battle in the place of the last one. Everything a battle is made of besides its views
/// goes in together, so nothing of the last one is left over.
pub(crate) fn lay_out_battle(
    commands: &mut Commands,
    game: Match,
    driver: Driver,
    opponent: Option<Seat>,
    pace: BattlePace,
) {
    commands.insert_resource(crate::deck_rects(&game));
    commands.insert_resource(game);
    commands.insert_resource(driver);
    commands.insert_resource(pace);
    match opponent {
        Some(seat) => commands.insert_resource(Opponent::seated(seat)),
        None => commands.remove_resource::<Opponent>(),
    }
}

pub(crate) fn add_driver(app: &mut App, flags: &Flags) {
    let mut virtual_time = Time::<Virtual>::default();
    virtual_time.set_max_delta(virtual_time.max_delta() * flags.speed);
    virtual_time.set_relative_speed_f64(f64::from(flags.speed));
    let driver = Driver::of_flags(&app.world().resource::<Match>().sim, flags);
    app.insert_resource(Time::<Fixed>::from_duration(STEP))
        .insert_resource(virtual_time)
        .insert_resource(driver)
        .insert_resource(BattlePace::of_flags(flags))
        .add_message::<SimEventMsg>()
        .add_message::<LookAt>()
        .add_systems(First, |mut driver: ResMut<Driver>| driver.sim_ms = 0.0)
        .add_systems(
            FixedUpdate,
            step_match
                .in_set(MatchSystems::Step)
                .run_if(in_state(AppState::Match))
                .run_if(|pace: Res<BattlePace>| !pace.is_paused())
                .run_if(pause_closed)
                .run_if(settings_closed()),
        )
        .add_systems(OnEnter(AppState::Match), keep_pace)
        .add_systems(
            RunFixedMainLoop,
            keep_pace
                .in_set(RunFixedMainLoopSystems::BeforeFixedMainLoop)
                .run_if(in_state(AppState::Match))
                .run_if(resource_changed::<BattlePace>),
        )
        .add_systems(OnExit(AppState::Match), |mut fixed: ResMut<Time<Fixed>>| {
            set_step(&mut fixed, STEP);
        })
        .add_systems(
            Update,
            begin_on_the_first_order
                .after(MatchSystems::Input)
                .before(MatchSystems::Sync)
                .run_if(in_state(AppState::Match))
                // A refused order stays, and to ask about it again may search a whole deck.
                .run_if(resource_changed::<Match>),
        );
    if !flags.battle_requested {
        app.add_systems(OnEnter(AppState::Match), frame_preview_battle);
    }
    if flags.bot {
        add_opponent(app, flags.seat.other());
    }
}

/// The speed shortens the step instead of raising `Time<Virtual>`, which the camera, the sky and Home
/// follow too. A frame gives at most `Time<Virtual>`'s `max_delta` to the steps: a machine too slow
/// for 3x gets slower time, and takes each step once.
fn keep_pace(pace: Res<BattlePace>, mut fixed: ResMut<Time<Fixed>>) {
    set_step(&mut fixed, step_at(pace.speed()));
}

/// In a pause the fixed schedule still runs, so that the views come to rest on the last step.
fn step_at(speed: HomeSpeed) -> Duration {
    match speed {
        HomeSpeed::Paused | HomeSpeed::One => STEP,
        HomeSpeed::Two => STEP / 2,
        HomeSpeed::Three => STEP / 3,
    }
}

/// Keeps the share of a step that has passed, so that nothing on the screen jumps and no step comes
/// early.
fn set_step(fixed: &mut Time<Fixed>, step: Duration) {
    if fixed.timestep() == step {
        return;
    }
    let passed = step.mul_f64(fixed.overstep_fraction_f64());
    fixed.discard_overstep(Duration::MAX);
    fixed.accumulate_overstep(passed);
    fixed.set_timestep(step);
}

/// The first order the battle takes starts a battle that waits for its player; a refused one does
/// not. Later an order given in a pause waits for the player to press play.
fn begin_on_the_first_order(game: Res<Match>, mut pace: ResMut<BattlePace>) {
    if pace.is_paused()
        && !game.has_begun()
        && game
            .outbox
            .iter()
            .any(|order| game.sim.check(game.human, order).is_ok())
    {
        pace.run_at(HomeSpeed::One);
    }
}

fn frame_preview_battle(game: Res<Match>, mut looks: MessageWriter<LookAt>) {
    let Some(spawn) = game
        .log
        .setup
        .scenario
        .squads
        .iter()
        .find(|spawn| spawn.seat == game.human)
    else {
        return;
    };
    let Some(island) = game
        .sim
        .islands()
        .iter()
        .find(|island| island.id == spawn.at.island)
    else {
        return;
    };
    looks.write(LookAt {
        x_m: metres(island.centre.x),
        y_m: metres(island.centre.y),
        distance_m: 260.0,
    });
}

fn step_match(
    mut game: ResMut<Match>,
    mut driver: ResMut<Driver>,
    tracing: Option<Res<crate::show::BattleTrace>>,
    opponent: Option<ResMut<Opponent>>,
    weighing: Option<ResMut<Weighing>>,
    (mut looks, mut events): (MessageWriter<LookAt>, MessageWriter<SimEventMsg>),
    mut visible_before_step: Local<Vec<SquadId>>,
) {
    // A battle that has ended stands still: no step, and nothing more goes into its log.
    if game.sim.outcome().is_some() {
        game.outbox.clear();
        return;
    }
    let Match {
        sim,
        human,
        log,
        outbox,
    } = &mut *game;
    let tick = sim.tick();
    let delay = sim.data().balance.match_rules.input_delay_ticks;
    let cadence = sim.data().balance.match_rules.hash_every_ticks;

    let mut batch = Vec::new();
    while driver
        .script
        .front()
        .is_some_and(|event| event.tick <= tick)
    {
        let event = driver.script.pop_front().expect("a due script event");
        match event.act {
            ScriptAct::Cmd { seat, action } if !driver.replaying => batch.push((seat, action)),
            ScriptAct::Cmd { .. } => {}
            ScriptAct::Look {
                x_m,
                y_m,
                distance_m,
            } => {
                looks.write(LookAt {
                    x_m,
                    y_m,
                    distance_m,
                });
            }
        }
    }
    if driver.replaying {
        outbox.clear();
    } else {
        batch.extend(outbox.drain(..).map(|action| (*human, action)));
    }
    if let Some(mut opponent) = opponent {
        let seat = opponent.0.seat();
        let orders = opponent.orders(sim);
        batch.extend(orders.into_iter().map(|action| (seat, action)));
    }
    batch.sort_by_key(|(seat, _)| *seat);
    if let Some(stamp) = tick.checked_add(delay) {
        for (seat, action) in batch {
            log.push(Command {
                tick: stamp,
                seat,
                action,
            });
        }
    } else if !batch.is_empty() {
        warn!("cannot stamp commands beyond the last simulation tick");
    }

    let commands = log.for_tick(tick);
    capture_visible(sim, *human, &mut visible_before_step);
    let start = Instant::now();
    sim.step(commands);
    if let Some(mut weighing) = weighing {
        weighing.tally.observe(sim);
    }
    let completed = sim.tick();
    let checkpoint =
        completed != tick && (sim.outcome().is_some() || completed.is_multiple_of(cadence));
    if checkpoint || tracing.is_some() {
        driver.last_hash = sim.state_hash();
    }
    driver.sim_ms += start.elapsed().as_secs_f32() * 1_000.0;

    for event in sim.events() {
        events.write(SimEventMsg {
            tick,
            event: *event,
            known_to_human: event_known_to_human(event, *human, &visible_before_step),
        });
    }

    if checkpoint {
        let hash = driver.last_hash;
        driver.hashes.push(hash_line(completed, hash));
        if let Some(path) = &driver.record {
            write_recording(path, log, &driver.hashes);
        }
    }
}

fn write_recording(path: &Path, log: &CommandLog, hashes: &[String]) {
    if let Err(error) = publish_recording(path, log, hashes, |from, to| fs::rename(from, to)) {
        warn!("could not write recording {}: {error}", path.display());
    }
}

fn publish_recording(
    path: &Path,
    log: &CommandLog,
    hashes: &[String],
    mut rename: impl FnMut(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    let companion = path.with_extension("hashes");
    let next_log = StagedFile::write_next_to(path, log.to_text().as_bytes())?;
    let next_hashes = StagedFile::write_next_to(path, hashes_text(hashes).as_bytes())?;
    // Until the hash rename succeeds, the previous hashes are still in place.
    let previous_log = match File::open(path) {
        Ok(file) => Some(StagedFile::write_next_to(path, file)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };

    rename(&next_log.path, path)?;
    if let Err(error) = rename(&next_hashes.path, &companion) {
        if let Some(mut previous_log) = previous_log {
            if let Err(restore_error) = fs::rename(&previous_log.path, path) {
                previous_log.remove_on_drop = false;
                warn!(
                    "could not restore recording {}: {restore_error}; previous log kept at {}",
                    path.display(),
                    previous_log.path.display(),
                );
            }
        } else if let Err(remove_error) = fs::remove_file(path) {
            warn!(
                "could not remove recording {}: {remove_error}",
                path.display()
            );
        }
        return Err(error);
    }
    Ok(())
}

struct StagedFile {
    path: PathBuf,
    remove_on_drop: bool,
}

impl StagedFile {
    fn write_next_to(destination: &Path, mut contents: impl Read) -> io::Result<Self> {
        static NEXT_FILE: AtomicU64 = AtomicU64::new(0);

        loop {
            let id = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
            let path = destination.with_file_name(format!(
                ".aetherfall-recording-{}-{id}.tmp",
                std::process::id()
            ));
            if path == destination {
                continue;
            }
            match File::create_new(&path) {
                Ok(mut file) => {
                    let staged = Self {
                        path,
                        remove_on_drop: true,
                    };
                    let result = io::copy(&mut contents, &mut file);
                    drop(file);
                    result?;
                    return Ok(staged);
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
    }
}

impl Drop for StagedFile {
    fn drop(&mut self) {
        if self.remove_on_drop {
            let _ = fs::remove_file(&self.path);
        }
    }
}

pub(crate) fn build_match(flags: &Flags) -> Result<Match, String> {
    let (game, warning) = build_match_with_warning(flags)?;
    if let Some(warning) = warning {
        warn!("{warning}");
    }
    Ok(game)
}

fn build_match_with_warning(flags: &Flags) -> Result<(Match, Option<&'static str>), String> {
    if let Some(path) = &flags.record
        && path == &path.with_extension("hashes")
    {
        return Err(format!(
            "--record: {} would overwrite its command log with the hashes",
            path.display()
        ));
    }
    let data = game_data(flags)?;
    let data_hash = data.hash();
    let (source, log) = if let Some(path) = &flags.replay {
        let log = CommandLog::from_text(&read_file(path)?)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        (path.display().to_string(), log)
    } else {
        let (source, scenario) = match &flags.scenario {
            Some(path) => {
                let scenario = ron::from_str::<Scenario>(&read_file(path)?)
                    .map_err(|error| format!("{}: {error}", path.display()))?;
                (path.display().to_string(), scenario)
            }
            None if !flags.battle_requested => {
                let scenario = ron::from_str::<Scenario>(PREVIEW_SCENARIO)
                    .map_err(|error| format!("{PREVIEW_SCENARIO_PATH}: {error}"))?;
                (PREVIEW_SCENARIO_PATH.to_owned(), scenario)
            }
            None => ("--scenario".to_owned(), Scenario::default()),
        };
        let setup = MatchSetup {
            seed: flags.seed,
            scenario,
        };
        (source, CommandLog::new(data_hash, setup))
    };
    let warning = (log.data_hash != data_hash).then_some("the log was recorded with other data");
    let game = Match::new(data, log, flags.seat).map_err(|error| {
        // The caller never sees the warning when the setup fails, and it often explains the failure.
        if let Some(warning) = warning {
            warn!("{warning}");
        }
        format!("{source}: {error}")
    })?;
    Ok((game, warning))
}

/// The battle's numbers: the built-in ones, or those of `--data`.
pub(crate) fn game_data(flags: &Flags) -> Result<GameData, String> {
    match &flags.data {
        Some(dir) => GameData::from_dir(dir).map_err(|error| format!("{}: {error}", dir.display())),
        None => Ok(GameData::builtin()),
    }
}

fn read_file(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use af_sim::{
        Cell, Dest, IslandId, Layer, LossCause, Pos3, Refusal,
        hash::LAYOUT_VERSION,
        trace::{assert_lines_match, read_fixture, run_log},
    };
    use bevy::time::TimeUpdateStrategy;
    use gt_settings::{OpenSettings, SettingsOpen};

    use super::*;
    use crate::{
        args,
        tests::{FRAME, Scratch, app, launch_app_with, logged_by, tap},
    };

    const SCENARIO: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/scenarios/skeleton.ron"
    );
    const REPLAY: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../af_sim/tests/fixtures/skeleton_walk.log"
    );

    fn game(app: &App) -> &Match {
        app.world().resource::<Match>()
    }

    fn tick(app: &App) -> Tick {
        game(app).sim.tick()
    }

    #[test]
    fn pre_step_visibility_reuses_storage_without_leaking_the_previous_seat() {
        let scratch = Scratch::new("driver-visible-ids");
        let app = app(&scratch, &["--scenario", FIREFIGHT]);
        let sim = &game(&app).sim;
        let mut ids = Vec::with_capacity(sim.squads().count());
        let storage = ids.as_ptr();
        for seat in [Seat::West, Seat::East, Seat::West] {
            capture_visible(sim, seat, &mut ids);
            assert_eq!(storage, ids.as_ptr());
            for squad in sim.squads() {
                assert_eq!(
                    ids.binary_search(&squad.id).is_ok(),
                    sim.sees(seat, squad.id)
                );
            }
        }
    }

    #[test]
    fn volley_logging_requires_pre_step_visibility() {
        let visible = [SquadId(1)];
        let volley = |squad| SimEvent::VolleyFired {
            squad,
            target: af_sim::Target::Squad(SquadId(2)),
        };
        assert!(event_known_to_human(
            &volley(SquadId(1)),
            Seat::West,
            &visible
        ));
        assert!(!event_known_to_human(
            &volley(SquadId(2)),
            Seat::West,
            &visible
        ));
    }

    #[test]
    fn squad_loss_logging_requires_pre_step_visibility_for_every_cause() {
        let visible = [SquadId(1)];
        for cause in [
            LossCause::Combat,
            LossCause::Flood,
            LossCause::Fall,
            LossCause::Swallow,
            LossCause::SpanLost,
        ] {
            let loss = |squad| SimEvent::SquadLost {
                squad,
                seat: Seat::East,
                cause,
            };
            assert!(
                event_known_to_human(&loss(SquadId(1)), Seat::West, &visible),
                "visible {cause:?} loss must be logged"
            );
            assert!(
                !event_known_to_human(&loss(SquadId(2)), Seat::West, &visible),
                "hidden {cause:?} loss must be suppressed"
            );
        }
    }

    #[test]
    fn event_logging_keeps_public_state_and_human_attack_diagnostics() {
        let visible = [];
        let human_attack = SimEvent::UnderAttack {
            seat: Seat::West,
            what: af_sim::Target::Squad(SquadId(1)),
        };
        let enemy_attack = SimEvent::UnderAttack {
            seat: Seat::East,
            what: af_sim::Target::Squad(SquadId(1)),
        };

        assert!(event_known_to_human(&human_attack, Seat::West, &visible));
        assert!(!event_known_to_human(&enemy_attack, Seat::West, &visible));
        assert!(event_known_to_human(
            &SimEvent::FloodStarted {
                island: IslandId(1),
            },
            Seat::West,
            &visible,
        ));
        assert!(event_known_to_human(
            &SimEvent::SectionGone {
                section: af_sim::SectionId(3),
            },
            Seat::West,
            &visible,
        ));
    }

    fn frames(app: &mut App, count: usize) {
        for _ in 0..count {
            app.update();
        }
    }

    fn set_frame(app: &mut App, duration: Duration) {
        app.insert_resource(TimeUpdateStrategy::ManualDuration(duration));
    }

    fn issue(app: &mut App, action: Action) {
        app.world_mut().resource_mut::<Match>().outbox.push(action);
    }

    fn move_east(id: u32) -> Action {
        Action::Move {
            squads: vec![SquadId(id)],
            to: Dest {
                island: IslandId(0),
                layer: Layer::Deck,
                cell: Cell { col: 90, row: 64 },
            },
            attack: false,
        }
    }

    fn squad_position(app: &App) -> Pos3 {
        let sim = &game(app).sim;
        sim.world_pos(sim.squad(SquadId(1)).unwrap())
    }

    fn flags(args: &[&str]) -> Flags {
        let argv = std::iter::once(crate::GAME_ID)
            .chain(args.iter().copied())
            .map(str::to_owned)
            .collect::<Vec<_>>();
        args::parse(&argv).unwrap()
    }

    #[test]
    fn a_match_is_built_from_the_scenario_file() {
        let game = build_match(&flags(&["--scenario", SCENARIO])).unwrap();
        assert_eq!(game.sim.squads().count(), 1);
        assert_eq!(game.human, Seat::West);
        assert_eq!(game.log.data_hash, GameData::builtin().hash());
        assert!(game.log.commands.is_empty());
        assert!(game.outbox.is_empty());
    }

    #[test]
    fn a_direct_match_without_a_scenario_has_seven_decks_and_no_squads() {
        let game = build_match(&flags(&["--skip-menu"])).unwrap();
        assert_eq!(game.sim.islands().len(), 7);
        assert_eq!(game.sim.squads().count(), 0);
    }

    #[test]
    fn a_replay_takes_its_setup_from_the_log() {
        let game = build_match(&flags(&["--replay", REPLAY])).unwrap();
        assert_eq!(game.sim.squads().count(), 1);
        assert_eq!(game.log.commands.len(), 3);
    }

    #[test]
    fn a_replay_with_other_data_warns_and_still_builds_the_match() {
        let scratch = Scratch::new("replay-data-warning");
        let replay = scratch.0.join("replay.log");
        let replay_flags = flags(&["--replay", replay.to_str().unwrap()]);
        let data_hash = GameData::builtin().hash();
        let mut log = CommandLog::new(
            data_hash ^ 1,
            MatchSetup {
                seed: 1,
                scenario: Scenario {
                    start_tick: 10,
                    ..Scenario::default()
                },
            },
        );
        fs::write(&replay, log.to_text()).unwrap();

        let (game, warning) = build_match_with_warning(&replay_flags).unwrap();
        assert_eq!(game.sim.tick(), 10);
        assert_eq!(game.log, log);
        assert_eq!(warning, Some("the log was recorded with other data"));

        log.data_hash = data_hash;
        fs::write(&replay, log.to_text()).unwrap();
        let (_, warning) = build_match_with_warning(&replay_flags).unwrap();
        assert_eq!(warning, None);
    }

    #[test]
    fn a_missing_or_broken_file_is_named() {
        let scratch = Scratch::new("match-files");
        let missing = scratch.0.join("nope.ron");
        let scenario_flags = flags(&["--scenario", missing.to_str().unwrap()]);
        let error = build_match(&scenario_flags).err().unwrap();
        assert!(error.contains("nope.ron"), "{error}");

        let error = build_match(&flags(&["--data", scratch.0.to_str().unwrap()]))
            .err()
            .unwrap();
        assert!(error.contains("balance.ron"), "{error}");

        std::fs::write(&missing, "(").unwrap();
        let error = build_match(&scenario_flags).err().unwrap();
        assert!(error.contains("nope.ron"), "{error}");
    }

    #[test]
    fn the_driver_steps_once_per_50_ms() {
        let scratch = Scratch::new("driver-step-rate");
        let mut app = app(&scratch, &[]);
        let start = tick(&app);
        frames(&mut app, 10);
        assert_eq!(tick(&app), start + 10);

        let start = tick(&app);
        set_frame(&mut app, Duration::from_millis(16));
        frames(&mut app, 100);
        assert_eq!(tick(&app), start + 32);
    }

    #[test]
    fn a_command_is_stamped_one_tick_ahead_and_applied_then() {
        let scratch = Scratch::new("driver-stamp");
        let mut app = app(&scratch, &["--scenario", SCENARIO]);
        let start = tick(&app);
        frames(&mut app, (5 - start) as usize);
        let origin = squad_position(&app);
        issue(&mut app, move_east(1));
        app.update();

        assert_eq!(tick(&app), 6);
        assert_eq!(
            game(&app).log.commands,
            [Command {
                tick: 6,
                seat: Seat::West,
                action: move_east(1),
            }]
        );
        assert!(game(&app).outbox.is_empty());
        assert_eq!(squad_position(&app), origin);
        app.update();
        assert_eq!(
            squad_position(&app),
            Pos3 {
                x: origin.x + 2_000,
                ..origin
            }
        );
    }

    #[test]
    fn commands_of_one_tick_are_logged_west_first() {
        let scratch = Scratch::new("driver-seat-order");
        let mut app = app(
            &scratch,
            &[
                "--script",
                "3 cmd east Stop(squads: [2]); 3 cmd west Stop(squads: [1])",
            ],
        );
        let start = tick(&app);
        frames(&mut app, (3 - start) as usize);
        issue(&mut app, move_east(1));
        app.update();

        assert_eq!(
            game(&app).log.commands,
            [
                Command {
                    tick: 4,
                    seat: Seat::West,
                    action: Action::Stop {
                        squads: vec![SquadId(1)],
                    },
                },
                Command {
                    tick: 4,
                    seat: Seat::West,
                    action: move_east(1),
                },
                Command {
                    tick: 4,
                    seat: Seat::East,
                    action: Action::Stop {
                        squads: vec![SquadId(2)],
                    },
                },
            ]
        );
    }

    #[test]
    fn a_refused_command_becomes_a_message() {
        let scratch = Scratch::new("driver-refused");
        let mut app = app(&scratch, &["--scenario", SCENARIO]);
        let mut cursor = app
            .world()
            .resource::<Messages<SimEventMsg>>()
            .get_cursor_current();
        let stamped_tick = tick(&app) + 1;
        issue(&mut app, move_east(99));
        app.update();
        assert_eq!(
            cursor
                .read(app.world().resource::<Messages<SimEventMsg>>())
                .count(),
            0
        );
        app.update();

        let mut events = cursor.read(app.world().resource::<Messages<SimEventMsg>>());
        let event = events.next().unwrap();
        assert_eq!(event.tick, stamped_tick);
        assert_eq!(
            event.event,
            SimEvent::Refused {
                seat: Seat::West,
                reason: Refusal::UnknownId,
            }
        );
        assert!(events.next().is_none());
    }

    const FIREFIGHT: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/scenarios/plateau_firefight.ron"
    );

    fn ordering_seats(app: &App) -> std::collections::BTreeSet<Seat> {
        let commands = &game(app).log.commands;
        commands.iter().map(|command| command.seat).collect()
    }

    #[test]
    fn bot_orders_reach_the_log_with_the_seat_the_human_does_not_play() {
        for (human, opponent) in [("west", Seat::East), ("east", Seat::West)] {
            let scratch = Scratch::new(&format!("driver-bot-{human}"));
            let mut app = app(
                &scratch,
                &["--scenario", FIREFIGHT, "--seat", human, "--bot"],
            );
            frames(&mut app, 40);
            assert_eq!(
                ordering_seats(&app),
                std::collections::BTreeSet::from([opponent])
            );
        }
    }

    #[test]
    fn without_the_bot_flag_only_the_player_gives_orders() {
        let scratch = Scratch::new("driver-no-bot");
        let mut app = app(&scratch, &["--scenario", FIREFIGHT]);
        frames(&mut app, 40);
        assert!(game(&app).log.commands.is_empty());
    }

    #[test]
    fn the_opponent_gives_no_orders_while_paused() {
        let scratch = Scratch::new("driver-bot-paused");
        let mut app = app(&scratch, &["--scenario", FIREFIGHT]);
        tap(&mut app, KeyCode::Escape);
        let paused_at = tick(&app);
        add_opponent(&mut app, Seat::East);

        frames(&mut app, 40);
        assert_eq!(tick(&app), paused_at);
        assert!(game(&app).log.commands.is_empty());

        tap(&mut app, KeyCode::Escape);
        frames(&mut app, 10);
        assert_eq!(
            ordering_seats(&app),
            std::collections::BTreeSet::from([Seat::East])
        );
    }

    #[test]
    fn a_battle_against_the_opponent_replays_without_it() {
        let scratch = Scratch::new("driver-bot-replay");
        let mut app = app(&scratch, &["--scenario", FIREFIGHT, "--bot"]);
        let start = tick(&app);
        frames(&mut app, (400 - start) as usize);

        let log = &game(&app).log;
        assert!(!log.commands.is_empty());
        let hashes = &app.world().resource::<Driver>().hashes;
        assert_lines_match(&run_log(GameData::builtin(), log, 400), hashes);
    }

    #[test]
    fn the_start_names_the_opponent_once() {
        let scratch = Scratch::new("driver-bot-log");
        let logged = logged_by(&scratch, || {
            let mut app = app(&scratch, &["--scenario", FIREFIGHT, "--bot"]);
            frames(&mut app, 10);
        });
        let line = "Opponent: East gives its own orders";
        assert_eq!(logged.matches(line).count(), 1, "{logged}");
    }

    #[test]
    fn frame_length_does_not_change_the_hashes() {
        let scratch = Scratch::new("driver-frame-length");
        let script = "1 cmd west Move(squads:[1],to:(island:0,layer:Deck,cell:(col:90,row:40)),attack:false); \
             60 cmd west Move(squads:[1],to:(island:0,layer:Deck,cell:(col:20,row:100)),attack:false); \
             200 cmd west Stop(squads:[1])";
        let mut previous_hashes: Option<Vec<String>> = None;
        for millis in [10, 50, 100] {
            let mut app = app(&scratch, &["--scenario", SCENARIO, "--script", script]);
            let start = tick(&app);
            frames(&mut app, (2 - start) as usize);
            assert_eq!(tick(&app), 2);
            set_frame(&mut app, Duration::from_millis(millis));
            frames(&mut app, (398 * 50 / millis) as usize);

            assert_eq!(tick(&app), 400);
            let log = &game(&app).log;
            assert_eq!(
                log.commands
                    .iter()
                    .map(|command| command.tick)
                    .collect::<Vec<_>>(),
                [2, 61, 201]
            );
            let hashes = &app.world().resource::<Driver>().hashes;
            assert_lines_match(&run_log(GameData::builtin(), log, 400), hashes);
            if let Some(previous) = &previous_hashes {
                assert_lines_match(previous, hashes);
            }
            previous_hashes = Some(hashes.clone());
        }
    }

    #[test]
    fn a_replay_gives_the_recorded_hash_lines() {
        let scratch = Scratch::new("driver-replay");
        let record = scratch.0.join("replay.log");
        let mut app = app(
            &scratch,
            &["--replay", REPLAY, "--record", record.to_str().unwrap()],
        );
        let start = tick(&app);
        issue(&mut app, move_east(1));
        frames(&mut app, (400 - start) as usize);

        assert_eq!(tick(&app), 400);
        assert!(game(&app).outbox.is_empty());
        assert_eq!(
            game(&app).log,
            CommandLog::from_text(&fs::read_to_string(REPLAY).unwrap()).unwrap()
        );
        let fixture = fs::read_to_string(Path::new(REPLAY).with_extension("hashes")).unwrap();
        let (layout, expected) = read_fixture(&fixture).unwrap();
        assert_eq!(layout, LAYOUT_VERSION);
        let driver = app.world().resource::<Driver>();
        assert!(driver.replaying);
        assert_lines_match(&expected, &driver.hashes);
        assert_eq!(driver.last_hash, game(&app).sim.state_hash());
        assert_eq!(fs::read(record).unwrap(), fs::read(REPLAY).unwrap());
    }

    #[test]
    fn speed_8_runs_eight_steps_per_50_ms() {
        let scratch = Scratch::new("driver-speed");
        let mut app = app(&scratch, &["--speed", "8"]);
        let start = tick(&app);
        frames(&mut app, 10);
        assert_eq!(tick(&app), start + 80);
    }

    #[test]
    fn the_simulation_waits_while_the_settings_are_open() {
        let scratch = Scratch::new("driver-settings");
        let mut app = app(&scratch, &[]);
        let start = tick(&app);
        frames(&mut app, (10 - start) as usize);

        set_frame(&mut app, Duration::ZERO);
        app.world_mut().write_message(OpenSettings);
        app.update();
        assert!(app.world().contains_resource::<SettingsOpen>());
        set_frame(&mut app, FRAME);
        frames(&mut app, 20);
        assert_eq!(tick(&app), 10);
        assert_eq!(app.world().resource::<Driver>().sim_ms, 0.0);

        set_frame(&mut app, Duration::ZERO);
        tap(&mut app, KeyCode::Escape);
        assert!(!app.world().contains_resource::<SettingsOpen>());
        set_frame(&mut app, FRAME);
        frames(&mut app, 5);
        assert_eq!(tick(&app), 15);
    }

    #[test]
    fn untraced_play_keeps_the_checkpoint_hash_between_checkpoints() {
        let scratch = Scratch::new("driver-no-trace");
        let mut app = app(&scratch, &["--scenario", SCENARIO]);
        let initial = app.world().resource::<Driver>().last_hash;
        let start = tick(&app);
        frames(&mut app, (39 - start) as usize);
        assert_eq!(app.world().resource::<Driver>().last_hash, initial);
        app.update();
        let checkpoint = game(&app).sim.state_hash();
        assert_eq!(app.world().resource::<Driver>().last_hash, checkpoint);
        app.update();
        assert_eq!(app.world().resource::<Driver>().last_hash, checkpoint);
    }

    #[test]
    fn a_recording_is_a_log_and_its_hash_lines() {
        let scratch = Scratch::new("driver-record");
        let record = scratch.0.join("walk.log");
        let companion = record.with_extension("hashes");
        let mut app = app(
            &scratch,
            &["--record", record.to_str().unwrap(), "--scenario", SCENARIO],
        );
        let start = tick(&app);
        frames(&mut app, (3 - start) as usize);
        issue(&mut app, move_east(1));
        frames(&mut app, 36);
        assert!(!record.exists());
        assert!(!companion.exists());
        app.update();
        let (layout, first) = read_fixture(&fs::read_to_string(&companion).unwrap()).unwrap();
        assert_eq!(layout, LAYOUT_VERSION);
        assert_eq!(first, [hash_line(40, game(&app).sim.state_hash())]);

        frames(&mut app, 40);
        assert_eq!(tick(&app), 80);
        let log = CommandLog::from_text(&fs::read_to_string(record).unwrap()).unwrap();
        assert_eq!(
            log.commands,
            [Command {
                tick: 4,
                seat: Seat::West,
                action: move_east(1),
            }]
        );
        let (layout, lines) = read_fixture(&fs::read_to_string(companion).unwrap()).unwrap();
        assert_eq!(layout, LAYOUT_VERSION);
        assert_eq!(
            lines,
            [first[0].clone(), hash_line(80, game(&app).sim.state_hash())]
        );
        assert_lines_match(&lines, &app.world().resource::<Driver>().hashes);
        assert_lines_match(&lines, &run_log(GameData::builtin(), &log, 80));
    }

    const CLASH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/scenarios/bellwether_clash.ron"
    );

    #[test]
    fn the_step_that_ends_a_battle_writes_its_recording_and_nothing_follows_it() {
        let scratch = Scratch::new("driver-record-end");
        let record = scratch.0.join("clash.log");
        let companion = record.with_extension("hashes");
        let recorded = || CommandLog::from_text(&fs::read_to_string(&record).unwrap()).unwrap();
        let mut app = app(
            &scratch,
            &["--record", record.to_str().unwrap(), "--scenario", CLASH],
        );

        issue(&mut app, Action::Surrender);
        frames(&mut app, 10);
        let end = game(&app).sim.outcome().expect("a surrendered battle").tick;
        assert!(end < 40, "before the first recording the cadence owes");
        assert_eq!(tick(&app), end);
        let log = recorded();
        let (_, lines) = read_fixture(&fs::read_to_string(&companion).unwrap()).unwrap();
        assert_lines_match(&lines, &run_log(GameData::builtin(), &log, end));

        issue(&mut app, Action::Surrender);
        frames(&mut app, 50);
        assert_eq!(tick(&app), end);
        assert_eq!(game(&app).log, log);
        assert_eq!(recorded(), log);
    }

    #[test]
    fn a_failed_hash_publication_keeps_the_last_good_recording_pair() {
        let scratch = Scratch::new("driver-record-publish-failure");
        let record = scratch.0.join("walk.log");
        let companion = record.with_extension("hashes");
        let mut log = build_match(&flags(&["--scenario", SCENARIO])).unwrap().log;
        let old_hashes = run_log(GameData::builtin(), &log, 40);
        write_recording(&record, &log, &old_hashes);
        let old_log = fs::read(&record).unwrap();
        let old_hashes = fs::read(&companion).unwrap();

        log.push(Command {
            tick: 41,
            seat: Seat::West,
            action: move_east(1),
        });
        let new_log = log.to_text();
        let new_hashes = run_log(GameData::builtin(), &log, 80);
        let result = publish_recording(&record, &log, &new_hashes, |source, target| {
            assert_ne!(source, target);
            assert_eq!(source.parent(), target.parent());
            if target == companion.as_path() {
                assert_eq!(fs::read(&record).unwrap(), new_log.as_bytes());
                assert_eq!(fs::read(&companion).unwrap(), old_hashes);
                assert_eq!(
                    fs::read_to_string(source).unwrap(),
                    hashes_text(&new_hashes)
                );
                return Err(std::io::Error::other("injected hash publication failure"));
            }
            fs::rename(source, target)
        });
        assert_eq!(
            result.unwrap_err().to_string(),
            "injected hash publication failure"
        );
        assert_eq!(fs::read(&record).unwrap(), old_log);
        assert_eq!(fs::read(&companion).unwrap(), old_hashes);
        assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 2);

        write_recording(&record, &log, &new_hashes);
        assert_eq!(fs::read_to_string(record).unwrap(), new_log);
        assert_eq!(
            fs::read_to_string(companion).unwrap(),
            hashes_text(&new_hashes)
        );
    }

    #[test]
    fn a_recording_path_cannot_also_name_its_hashes() {
        let error = build_match(&flags(&["--record", "walk.hashes"]))
            .err()
            .unwrap();
        assert!(
            error.contains("--record") && error.contains("walk.hashes"),
            "{error}"
        );
    }

    #[test]
    fn a_look_event_is_sent_at_its_tick() {
        for replay in [false, true] {
            let scratch = Scratch::new("driver-look");
            let mut args = vec!["--script", "4 look 0 205 400"];
            if replay {
                args.extend(["--replay", REPLAY]);
            }
            let mut app = app(&scratch, &args);
            let mut cursor = app.world().resource::<Messages<LookAt>>().get_cursor();
            let start = tick(&app);
            for _ in start..4 {
                app.update();
                assert_eq!(
                    cursor
                        .read(app.world().resource::<Messages<LookAt>>())
                        .count(),
                    0
                );
            }
            assert_eq!(tick(&app), 4);
            app.update();
            let mut looks = cursor.read(app.world().resource::<Messages<LookAt>>());
            let look = looks.next().unwrap();
            assert_eq!([look.x_m, look.y_m, look.distance_m], [0.0, 205.0, 400.0]);
            assert!(looks.next().is_none());
            app.update();
            assert_eq!(
                cursor
                    .read(app.world().resource::<Messages<LookAt>>())
                    .count(),
                0
            );
        }
    }

    /// A battle that waits for its player, with time standing still between the test's frames.
    fn waiting_app(scratch: &Scratch, flags: &[&str]) -> App {
        let mut app = app(scratch, &[flags, &["--paused-start"]].concat());
        assert_eq!(pace(&app), BattlePace::PAUSED);
        assert!(!game(&app).has_begun());
        set_frame(&mut app, Duration::ZERO);
        app
    }

    fn pace(app: &App) -> BattlePace {
        *app.world().resource::<BattlePace>()
    }

    fn run_to(app: &mut App, wanted: Tick) {
        set_frame(app, FRAME);
        for _ in 0..2 * wanted {
            if tick(app) >= wanted {
                set_frame(app, Duration::ZERO);
                return;
            }
            app.update();
        }
        panic!("the battle did not reach tick {wanted}");
    }

    #[test]
    fn only_a_launch_without_a_player_at_its_start_opens_a_battle_that_runs() {
        let running: [&[&str]; 7] = [
            &["--agent-playtest"],
            &["--bot"],
            &["--speed", "2"],
            &["--script", "4 look 0 205 400"],
            &["--replay", REPLAY],
            &["--record", "walk.log"],
            &["--scenario", SCENARIO],
        ];
        for args in running {
            assert_eq!(BattlePace::of_flags(&flags(args)), BattlePace::RUNNING);
            let paused = [args, &["--paused-start"]].concat();
            assert_eq!(BattlePace::of_flags(&flags(&paused)), BattlePace::PAUSED);
        }
        let waiting: [&[&str]; 3] = [&[], &["--home"], &["--rock-city"]];
        for args in waiting {
            assert_eq!(BattlePace::of_flags(&flags(args)), BattlePace::PAUSED);
        }
    }

    fn run_at(app: &mut App, speed: HomeSpeed) {
        app.world_mut().resource_mut::<BattlePace>().run_at(speed);
    }

    fn toggle_pause(app: &mut App) {
        app.world_mut().resource_mut::<BattlePace>().toggle_pause();
    }

    /// The first western squad of `CLASH` goes for the enemy.
    fn west_advances() -> Action {
        Action::Move {
            squads: vec![SquadId(1)],
            to: Dest {
                island: IslandId(1),
                layer: Layer::Deck,
                cell: Cell { col: 30, row: 34 },
            },
            attack: true,
        }
    }

    /// The hash lines up to tick 600, and every command that led there.
    fn first_600_ticks(app: &App) -> (Vec<String>, Vec<Command>) {
        let lines = app.world().resource::<Driver>().hashes[..15].to_vec();
        assert!(lines[14].starts_with("600 "), "{lines:?}");
        let mut commands = game(app).log.commands.clone();
        commands.retain(|command| command.tick <= 600);
        (lines, commands)
    }

    #[test]
    fn the_hash_of_tick_600_is_the_same_at_every_speed_and_with_a_pause_in_the_middle() {
        let battle = |name: &str, speed: HomeSpeed, pause: bool| {
            let scratch = Scratch::new(name);
            let mut app = waiting_app(&scratch, &["--scenario", CLASH, "--bot"]);
            issue(&mut app, west_advances());
            app.update();
            run_at(&mut app, speed);
            run_to(&mut app, 300);
            if pause {
                toggle_pause(&mut app);
                set_frame(&mut app, FRAME);
                frames(&mut app, 50);
                assert_eq!(tick(&app), 300);
                toggle_pause(&mut app);
            }
            issue(
                &mut app,
                Action::Stop {
                    squads: vec![SquadId(1)],
                },
            );
            run_to(&mut app, 600);
            let log = &game(&app).log;
            let (lines, commands) = first_600_ticks(&app);
            assert_lines_match(&run_log(GameData::builtin(), log, 600), &lines);
            (lines, commands)
        };
        let normal = battle("pace-hash-1x", HomeSpeed::One, false);
        assert_eq!(battle("pace-hash-2x", HomeSpeed::Two, false), normal);
        assert_eq!(battle("pace-hash-3x", HomeSpeed::Three, false), normal);
        assert_eq!(battle("pace-hash-pause", HomeSpeed::One, true), normal);
    }

    #[test]
    fn a_minute_before_the_first_order_loses_nothing_and_the_opponent_orders_nothing_in_it() {
        let quarter_second = Duration::from_millis(250);
        let battle = |name: &str, waited_frames: usize| {
            let scratch = Scratch::new(name);
            let mut app = waiting_app(&scratch, &["--scenario", CLASH, "--bot"]);
            set_frame(&mut app, quarter_second);
            frames(&mut app, waited_frames);
            assert!(!game(&app).has_begun());
            assert!(game(&app).log.commands.is_empty());
            set_frame(&mut app, Duration::ZERO);

            issue(&mut app, west_advances());
            app.update();
            assert_eq!(pace(&app), BattlePace::RUNNING);
            run_to(&mut app, 600);
            first_600_ticks(&app)
        };
        let at_once = battle("pace-at-once", 0);
        assert!(
            at_once.1.iter().any(|command| command.seat == Seat::East),
            "the opponent plays once time runs"
        );
        assert_eq!(battle("pace-after-a-minute", 240), at_once);
    }

    #[test]
    fn orders_of_a_later_pause_wait_in_their_order_behind_escape_and_settings_too() {
        let scratch = Scratch::new("pace-later-orders");
        let mut app = waiting_app(&scratch, &["--scenario", SCENARIO]);
        run_at(&mut app, HomeSpeed::Two);
        run_to(&mut app, 10);
        toggle_pause(&mut app);

        let orders = [
            move_east(1),
            Action::Stop {
                squads: vec![SquadId(1)],
            },
            move_east(1),
        ];
        set_frame(&mut app, FRAME);
        for order in &orders {
            issue(&mut app, order.clone());
            frames(&mut app, 5);
        }
        tap(&mut app, KeyCode::Escape);
        frames(&mut app, 5);
        tap(&mut app, KeyCode::Escape);
        app.world_mut().write_message(OpenSettings);
        frames(&mut app, 5);
        assert!(app.world().contains_resource::<SettingsOpen>());
        tap(&mut app, KeyCode::Escape);
        assert!(!app.world().contains_resource::<SettingsOpen>());
        frames(&mut app, 5);
        assert!(pace(&app).is_paused(), "an order ends no later pause");
        assert_eq!(tick(&app), 10);
        assert_eq!(game(&app).outbox, orders);
        assert!(game(&app).log.commands.is_empty());

        toggle_pause(&mut app);
        app.update();
        let went_in = orders.map(|action| Command {
            tick: 11,
            seat: Seat::West,
            action,
        });
        assert_eq!(game(&app).log.commands, went_in);
        assert_eq!(pace(&app).speed(), HomeSpeed::Two, "play goes on as before");
    }

    #[test]
    fn a_slow_frame_at_3x_makes_time_slower_and_skips_no_step() {
        let scratch = Scratch::new("pace-slow-machine");
        let mut app = waiting_app(&scratch, &["--scenario", SCENARIO]);
        run_at(&mut app, HomeSpeed::Three);
        for (frame, steps) in [
            (FRAME, 3),
            (5 * FRAME, 15),
            (Duration::from_secs(1), 15),
            (FRAME, 3),
            (FRAME, 3),
        ] {
            let before = tick(&app);
            set_frame(&mut app, frame);
            app.update();
            assert_eq!(tick(&app), before + steps, "a frame of {frame:?}");
        }
        // The driver notes a hash at tick 40.
        run_at(&mut app, HomeSpeed::One);
        app.update();
        assert_eq!(tick(&app), 40);
        let lines = run_log(GameData::builtin(), &game(&app).log, tick(&app));
        assert_lines_match(&lines, &app.world().resource::<Driver>().hashes);
    }

    #[test]
    fn a_change_of_speed_keeps_the_share_of_the_step_that_has_passed() {
        let scratch = Scratch::new("pace-share");
        let mut app = waiting_app(&scratch, &["--scenario", SCENARIO]);
        run_at(&mut app, HomeSpeed::One);
        set_frame(&mut app, FRAME / 2);
        app.update();
        set_frame(&mut app, Duration::ZERO);
        for speed in [HomeSpeed::Two, HomeSpeed::Three, HomeSpeed::One] {
            run_at(&mut app, speed);
            app.update();
            let fixed = app.world().resource::<Time<Fixed>>();
            assert_eq!(fixed.timestep(), step_at(speed));
            assert!((fixed.overstep_fraction() - 0.5).abs() < 1e-3);
            assert!(!game(&app).has_begun(), "no step comes early");
        }
    }

    #[test]
    fn the_speed_flag_multiplies_the_chosen_speed() {
        let scratch = Scratch::new("pace-times-flag");
        let mut app = app(&scratch, &["--speed", "4"]);
        for (speed, steps) in [
            (HomeSpeed::One, 4),
            (HomeSpeed::Two, 8),
            (HomeSpeed::Three, 12),
        ] {
            run_at(&mut app, speed);
            let before = tick(&app);
            app.update();
            assert_eq!(tick(&app), before + steps, "{speed:?}");
        }
    }

    #[test]
    fn escape_and_settings_stop_time_and_give_the_speed_back() {
        let scratch = Scratch::new("pace-behind-menus");
        let mut app = waiting_app(&scratch, &["--scenario", SCENARIO]);
        run_at(&mut app, HomeSpeed::Three);
        run_to(&mut app, 30);
        let menus: [fn(&mut App); 2] = [
            |app| tap(app, KeyCode::Escape),
            |app| {
                app.world_mut().write_message(OpenSettings);
                app.update();
            },
        ];
        for open in menus {
            let before = tick(&app);
            open(&mut app);
            set_frame(&mut app, FRAME);
            frames(&mut app, 20);
            assert_eq!(tick(&app), before);
            set_frame(&mut app, Duration::ZERO);
            tap(&mut app, KeyCode::Escape);
            assert_eq!(pace(&app).speed(), HomeSpeed::Three);
            set_frame(&mut app, FRAME);
            app.update();
            assert_eq!(tick(&app), before + 3);
            set_frame(&mut app, Duration::ZERO);
        }
    }

    #[test]
    fn the_speed_of_a_battle_stays_out_of_home_and_is_back_with_the_battle() {
        let scratch = Scratch::new("pace-and-home");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        let clocks = |app: &App| {
            let world = app.world();
            (
                *world.resource::<State<AppState>>().get(),
                world.resource::<Time<Fixed>>().timestep(),
                world.resource::<Time<Virtual>>().relative_speed(),
            )
        };
        assert_eq!(clocks(&app), (AppState::Home, STEP, 1.0));
        tap(&mut app, KeyCode::F9);
        assert_eq!(clocks(&app), (AppState::Match, STEP, 1.0));
        assert_eq!(pace(&app), BattlePace::PAUSED);
        run_at(&mut app, HomeSpeed::Three);
        frames(&mut app, 10);
        assert_eq!(clocks(&app), (AppState::Match, STEP / 3, 1.0));

        set_frame(&mut app, Duration::ZERO);
        tap(&mut app, KeyCode::F9);
        let left_at = tick(&app);
        assert!(left_at > 0);
        assert_eq!(clocks(&app), (AppState::Home, STEP, 1.0));
        set_frame(&mut app, FRAME);
        frames(&mut app, 10);
        assert_eq!(clocks(&app), (AppState::Home, STEP, 1.0));

        set_frame(&mut app, Duration::ZERO);
        tap(&mut app, KeyCode::F9);
        assert_eq!(clocks(&app), (AppState::Match, STEP / 3, 1.0));
        assert_eq!(pace(&app).speed(), HomeSpeed::Three);
        assert_eq!(tick(&app), left_at);
    }
}
