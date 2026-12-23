//! Match setup, fixed simulation steps and recording.

use std::{
    collections::VecDeque,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::Instant,
};

use af_bot::{Bot, BotRules};
use af_sim::{
    Action, Command, Seat, Sim, SimEvent, Tick,
    data::GameData,
    trace::{CommandLog, MatchSetup, Scenario, hash_line, hashes_text},
};
use bevy::prelude::*;
use gt_settings::settings_closed;

use crate::{
    AppState, MatchSystems,
    args::Flags,
    convert::metres,
    home::travel::Weighing,
    pause::pause_closed,
    script::{ScriptAct, ScriptEvent},
};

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
}

#[derive(Message, Clone, Debug)]
pub struct SimEventMsg {
    pub tick: Tick,
    pub event: SimEvent,
    pub known_to_human: bool,
}

fn event_known_to_human(
    event: &SimEvent,
    human: Seat,
    visible_before_step: &std::collections::BTreeSet<af_sim::SquadId>,
) -> bool {
    match event {
        SimEvent::VolleyFired { squad, .. } | SimEvent::SquadLost { squad, .. } => {
            visible_before_step.contains(squad)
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
) {
    commands.insert_resource(crate::deck_rects(&game));
    commands.insert_resource(game);
    commands.insert_resource(driver);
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
    app.insert_resource(Time::<Fixed>::from_hz(20.0))
        .insert_resource(virtual_time)
        .insert_resource(driver)
        .add_message::<SimEventMsg>()
        .add_message::<LookAt>()
        .add_systems(First, |mut driver: ResMut<Driver>| driver.sim_ms = 0.0)
        .add_systems(
            FixedUpdate,
            step_match
                .in_set(MatchSystems::Step)
                .run_if(in_state(AppState::Match))
                .run_if(pause_closed)
                .run_if(settings_closed()),
        );
    if !flags.battle_requested {
        app.add_systems(OnEnter(AppState::Match), frame_preview_battle);
    }
    if flags.bot {
        add_opponent(app, flags.seat.other());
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
    opponent: Option<ResMut<Opponent>>,
    weighing: Option<ResMut<Weighing>>,
    mut looks: MessageWriter<LookAt>,
    mut events: MessageWriter<SimEventMsg>,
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
    let visible_before_step: std::collections::BTreeSet<_> = sim
        .squads()
        .filter(|squad| sim.sees(*human, squad.id))
        .map(|squad| squad.id)
        .collect();
    let start = Instant::now();
    sim.step(commands);
    if let Some(mut weighing) = weighing {
        weighing.tally.observe(sim);
    }
    let hash = sim.state_hash();
    driver.sim_ms += start.elapsed().as_secs_f32() * 1_000.0;
    driver.last_hash = hash;

    for event in sim.events() {
        events.write(SimEventMsg {
            tick,
            event: *event,
            known_to_human: event_known_to_human(event, *human, &visible_before_step),
        });
    }

    let completed = sim.tick();
    let ended = sim.outcome().is_some();
    if completed != tick && (ended || completed.is_multiple_of(cadence)) {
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
        Cell, Dest, IslandId, Layer, LossCause, Pos3, Refusal, SquadId,
        hash::LAYOUT_VERSION,
        trace::{assert_lines_match, read_fixture, run_log},
    };
    use bevy::time::TimeUpdateStrategy;
    use gt_settings::{OpenSettings, SettingsOpen};

    use super::*;
    use crate::{
        args,
        tests::{FRAME, Scratch, app, logged_by, tap},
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
    fn volley_logging_requires_pre_step_visibility() {
        let visible = std::collections::BTreeSet::from([SquadId(1)]);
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
        let visible = std::collections::BTreeSet::from([SquadId(1)]);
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
        let visible = std::collections::BTreeSet::new();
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
}
