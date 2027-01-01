//! The trip from the Table to the Weighing and back. Reaching the Cradle by the player's choice
//! opens the battle. When it has ended its result is recorded once and saved at once, before the
//! player reads the card, so closing the game there takes nothing back.

use af_home::{
    command::HomeAction,
    data::WeighRules,
    rate::HomeSpeed,
    report::{BattleTally, report_from_battle},
    weighing::{WeighingReport, result_lines, result_name},
};
use af_sim::{
    Seat, Sim, TICK_HZ, Tick,
    outcome::{EndReason, Outcome},
    trace::{CommandLog, MatchSetup, Scenario},
};
use bevy::prelude::*;
use gt_camera::{Orbit, OrbitCamera};
use gt_settings::{Dialog, DialogChoice, DialogChosen, DialogDirection, DialogRow, DialogSystems};

use super::{
    HomeScene, HomeSystems,
    cards::LoadedAtTheGate,
    driver::{self, HomeEventMsg, HomeGame, HomeLook, SaveWriter, write_the_save_now},
    hud_alerts::HomeAlerts,
    input::{PreviousSpeed, set_speed},
    text::{HomeText, faction_name, result_name_text},
    watch::WatchView,
};
use crate::{
    AppState, GameFlags,
    args::Flags,
    driver::{self as battle, BattlePace, Driver, Match},
    text::clock,
};

const SCENARIO_PATH: &str = "data/scenarios/bellwether_clash.ron";
const SCENARIO: &str = include_str!("../../../../data/scenarios/bellwether_clash.ron");
/// The steward's seat at the Weighing: the Tidewardens hold the east.
const STEWARD: Seat = Seat::East;

/// The player's choice has brought Home to the Cradle: whether the gate save was written.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CradleReached {
    GateSaved,
    GateNotSaved,
}

/// This battle is a Weighing. F9's battle has none, so nothing of the trip runs for it.
#[derive(Resource, Default)]
pub(crate) struct Weighing {
    pub(crate) tally: BattleTally,
    /// The battle has ended: its result is recorded and its card shown.
    ended: bool,
}

/// Where the player left Home's camera before they went to the Cradle.
#[derive(Resource)]
pub(super) struct HomeView(pub(super) Orbit);

#[derive(Component)]
pub(super) struct ResultCard;

/// The trip starts only where a player plays the Month: live, writing its save, and with no script
/// answering the Call in their place.
pub(crate) fn add_travel(app: &mut App, flags: &Flags) {
    if !driver::writes_the_save(flags) || flags.home_script.is_some() {
        return;
    }
    app.add_systems(
        Update,
        (
            set_out
                .in_set(HomeSystems::Sync)
                .run_if(on_message::<CradleReached>),
            show_the_result
                .pipe(record_the_result)
                .after(DialogSystems::Keys)
                .before(DialogSystems::Input)
                .run_if(in_state(AppState::Match))
                .run_if(resource_exists::<Weighing>),
            leave_on_the_card
                .after(DialogSystems::Input)
                .before(DialogSystems::Draw)
                .run_if(resource_exists::<Weighing>),
        ),
    )
    .add_systems(
        OnEnter(AppState::Home),
        (come_home, lay_out_the_try_out)
            .chain()
            .before(driver::pause_on_open_leads)
            .run_if(resource_exists::<Weighing>),
    );
}

fn set_out(
    mut arrivals: MessageReader<CradleReached>,
    (flags, game): (Res<GameFlags>, Res<HomeGame>),
    (cameras, watch): (Query<&OrbitCamera, With<HomeScene>>, Res<WatchView>),
    mut at_the_gate: ResMut<LoadedAtTheGate>,
    mut next: ResMut<NextState<AppState>>,
    mut commands: Commands,
) {
    let Some(&arrival) = arrivals.read().last() else {
        return;
    };
    let seed = game.sim.data().weighing.match_seed;
    let weighing_battle = match arrival {
        CradleReached::GateSaved => weighing_battle(&flags.0, seed)
            .inspect_err(|error| warn!("Home: the Weighing cannot start: {error}"))
            .ok(),
        CradleReached::GateNotSaved => None,
    };
    let Some(weighing_battle) = weighing_battle else {
        // The player stays at Home, and the card offers the Cradle again.
        *at_the_gate = LoadedAtTheGate::opened_on(&game.sim);
        return;
    };
    if let Ok(camera) = cameras.single() {
        commands.insert_resource(HomeView(own_view(camera.0, &watch)));
    }
    let driver = Driver::fresh(&weighing_battle.sim, flags.0.record.clone());
    battle::lay_out_battle(
        &mut commands,
        weighing_battle,
        driver,
        Some(STEWARD.other()),
        BattlePace::of_flags(&flags.0),
    );
    commands.insert_resource(Weighing::default());
    info!("Home: to the Weighing, seed {seed}");
    next.set(AppState::Match);
}

/// The player's own view: `orbit`, or while the Watch Stair's key is held the one from before it.
fn own_view(orbit: Orbit, watch: &WatchView) -> Orbit {
    watch.saved.map_or(orbit, |(focus, distance)| Orbit {
        focus,
        distance,
        ..orbit
    })
}

/// A new battle for the Weighing: Bellwether with this Month's seed, the steward in the east.
fn weighing_battle(flags: &Flags, seed: u64) -> Result<Match, String> {
    let data = battle::game_data(flags)?;
    let scenario =
        ron::from_str::<Scenario>(SCENARIO).map_err(|error| format!("{SCENARIO_PATH}: {error}"))?;
    let log = CommandLog::new(data.hash(), MatchSetup { seed, scenario });
    Match::new(data, log, STEWARD).map_err(|error| format!("{SCENARIO_PATH}: {error}"))
}

/// Once the battle has ended, makes its report and lays the card over it.
fn show_the_result(
    mut weighing: ResMut<Weighing>,
    battle: Res<Match>,
    home: Res<HomeGame>,
    look: Res<HomeLook>,
    mut commands: Commands,
) -> Option<WeighingReport> {
    if weighing.ended {
        return None;
    }
    let rules = &home.sim.data().weighing;
    let outcome = battle.sim.outcome()?;
    let report = report_from_battle(&battle.sim, &weighing.tally, rules)?;
    commands.spawn((
        result_card(&battle, outcome, &report, rules, &look.text),
        ResultCard,
        DespawnOnExit(AppState::Match),
    ));
    weighing.ended = true;
    Some(report)
}

/// The report goes into the Month and the Month into its save in the frame the battle ends.
fn record_the_result(
    In(report): In<Option<WeighingReport>>,
    mut game: ResMut<HomeGame>,
    mut writer: ResMut<SaveWriter>,
    mut alerts: Option<ResMut<HomeAlerts>>,
    look: Res<HomeLook>,
    mut events: MessageWriter<HomeEventMsg>,
) {
    let Some(report) = report else {
        return;
    };
    game.outbox.push(HomeAction::RecordWeighing(report));
    game.apply_held(&mut events);
    info!("Home: the Weighing is recorded");
    // A failed write has raised its alert, which Home shows; the next dawn and quitting from Home
    // write the save again.
    let _alerted = write_the_save_now(&game, &mut writer, alerts.as_deref_mut(), &look.text);
}

/// What the card says of the end: who won, why, how long the battle took, and the two result lines
/// Home has.
fn result_card(
    battle: &Match,
    outcome: &Outcome,
    report: &WeighingReport,
    rules: &WeighRules,
    text: &HomeText,
) -> Dialog {
    let sim = &battle.sim;
    let lasted = outcome
        .tick
        .saturating_sub(battle.log.setup.scenario.start_tick);
    let winner = match report.winner {
        Some(faction) => text
            .line("travel.won")
            .replace("{faction}", faction_name(faction, text)),
        None => text.line("travel.draw").to_owned(),
    };
    let mut lines = vec![winner];
    lines.extend(reason_lines(sim, outcome, lasted, text));
    lines.push(text.line("travel.lasted").replace("{time}", &clock(lasted)));
    lines.extend(result_lines(
        report,
        sim.player(battle.human).faction,
        rules,
    ));
    Dialog {
        title: result_name_text(result_name(report, rules)).to_owned(),
        hint: lines.join("\n"),
        rows: vec![DialogRow::new(text.line("travel.back"))],
        direction: DialogDirection::Row,
        ..default()
    }
}

/// Why the battle ended, in plain words. The report counts a side that was wiped out as one that
/// surrendered; the card tells the two apart by whether that side has squads left.
fn reason_lines(sim: &Sim, outcome: &Outcome, lasted: Tick, text: &HomeText) -> Vec<String> {
    let losers = Seat::BOTH
        .into_iter()
        .filter(|&seat| outcome.winner != Some(seat));
    let said_of = |key: &str, seat: Seat| {
        text.line(key)
            .replace("{faction}", faction_name(sim.player(seat).faction, text))
    };
    match outcome.reason {
        EndReason::Timeout => {
            let minutes = lasted / (60 * TICK_HZ);
            vec![
                text.line("travel.time_up")
                    .replace("{minutes}", &minutes.to_string()),
            ]
        }
        EndReason::CommandCore => losers
            .map(|seat| said_of("travel.core_lost", seat))
            .collect(),
        EndReason::Surrender => losers
            .map(|seat| {
                let key = if outcome.standing[seat.index()] == 0 {
                    "travel.wiped_out"
                } else {
                    "travel.surrendered"
                };
                said_of(key, seat)
            })
            .collect(),
    }
}

/// "Back to the Table", by click or Enter. Home is entered in the next frame, so the press that
/// leaves the battle reaches nothing there.
fn leave_on_the_card(
    mut choices: MessageReader<DialogChosen>,
    cards: Query<(), With<ResultCard>>,
    mut next: ResMut<NextState<AppState>>,
) {
    let back = |chosen: &DialogChosen| {
        chosen.choice == DialogChoice::Row(0) && cards.contains(chosen.dialog)
    };
    if choices.read().any(back) {
        next.set(AppState::Home);
    }
}

/// Home again: the Month goes on by itself.
fn come_home(mut game: ResMut<HomeGame>, mut previous: ResMut<PreviousSpeed>) {
    if game.speed == HomeSpeed::Paused {
        set_speed(&mut game, &mut previous, HomeSpeed::One);
    }
}

/// The Weighing is over: F9 opens a try-out of its own again, not the battle that has ended.
fn lay_out_the_try_out(flags: Res<GameFlags>, mut commands: Commands) {
    let flags = &flags.0;
    commands.remove_resource::<Weighing>();
    match battle::build_match(flags) {
        Ok(game) => {
            let driver = Driver::of_flags(&game.sim, flags);
            let opponent = flags.bot.then(|| flags.seat.other());
            battle::lay_out_battle(
                &mut commands,
                game,
                driver,
                opponent,
                BattlePace::of_flags(flags),
            );
        }
        Err(error) => warn!("Home: F9 keeps the ended Weighing, no try-out can be built: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::{Path, PathBuf},
    };

    use af_cards::pack::builtin_slice;
    use af_home::{
        command::HomeEvent,
        data::HomeData,
        ledger::TrialManner,
        rate::FIXED_STEPS_PER_HOME_TICK,
        save::{SaveFile, read_save, write_save},
        sim::HomeSim,
        time::dawn_of,
        trace::{HomeLog, pack_for_log, replay_steps},
        weighing::ResultName,
    };
    use af_sim::{Action, Faction, data::GameData};
    use bevy::audio::AudioSource;
    use gt_settings::{PauseMenu, Settings};

    use super::*;
    use crate::{
        camera::DeckRects,
        home::{
            cards::{CallBanner, StoryBox, WeighingNotFinishedCard},
            trial_card::{
                TrialCard,
                trial_homes::{STORM_SALT, trial_and_call_sim},
            },
        },
        hud::TimeLeftText,
        tests::{Scratch, launch_app_with, tap},
        widgets::Draggable,
    };

    const STAGED_SAVES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/home/saves");

    /// What Home logged at the dawn of day 16 and at the Weighing's record.
    #[derive(Resource, Default)]
    struct Told {
        sixteenth_dawns: u32,
        recorded: u32,
    }

    fn listen_to_home(mut messages: MessageReader<HomeEventMsg>, mut told: ResMut<Told>) {
        for message in messages.read() {
            match message.event {
                HomeEvent::DayBegan { day: 16 } => told.sixteenth_dawns += 1,
                HomeEvent::WeighingRecorded { .. } => told.recorded += 1,
                _ => {}
            }
        }
    }

    /// The state hash and tick of each battle as it was entered, before its first step.
    #[derive(Resource, Default)]
    struct Starts(Vec<(u64, Tick)>);

    fn note_the_start(battle: Res<Match>, mut starts: ResMut<Starts>) {
        starts.0.push((battle.sim.state_hash(), battle.sim.tick()));
    }

    fn frames(app: &mut App, count: u32) {
        for _ in 0..count {
            app.update();
        }
    }

    fn state(app: &App) -> AppState {
        *app.world().resource::<State<AppState>>().get()
    }

    fn until_state(app: &mut App, wanted: AppState) {
        for _ in 0..200 {
            if state(app) == wanted {
                return;
            }
            app.update();
        }
        panic!("the app did not reach {wanted:?}");
    }

    fn count<C: Component>(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query_filtered::<(), With<C>>().iter(world).count()
    }

    fn home(app: &App) -> &HomeGame {
        app.world().resource::<HomeGame>()
    }

    fn home_mut(app: &mut App) -> Mut<'_, HomeGame> {
        app.world_mut().resource_mut::<HomeGame>()
    }

    fn battle(app: &App) -> &Match {
        app.world().resource::<Match>()
    }

    fn pace(app: &App) -> BattlePace {
        *app.world().resource::<BattlePace>()
    }

    fn in_a_weighing(app: &App) -> bool {
        app.world().contains_resource::<Weighing>()
    }

    fn logged(app: &App, matching: impl Fn(&HomeAction) -> bool) -> usize {
        let commands = &home(app).log.commands;
        commands
            .iter()
            .filter(|command| matching(&command.action))
            .count()
    }

    fn records(app: &App) -> usize {
        logged(app, |action| {
            matches!(action, HomeAction::RecordWeighing(_))
        })
    }

    fn staged_copy(scratch: &Scratch, name: &str) -> PathBuf {
        let save = scratch.0.join("save.ron");
        fs::copy(Path::new(STAGED_SAVES).join(format!("{name}.ron")), &save).unwrap();
        save
    }

    /// The game as `--home --continue` starts it on `save`, standing at Home.
    fn continued_app(scratch: &Scratch, save: &Path) -> App {
        let flags = [
            "--home",
            "--continue",
            "--home-save",
            save.to_str().unwrap(),
        ];
        let mut app = launch_app_with(scratch, &flags, |app| {
            app.init_asset::<AudioSource>();
        });
        app.init_resource::<Told>()
            .init_resource::<Starts>()
            .add_systems(OnEnter(AppState::Match), note_the_start)
            .add_systems(Last, listen_to_home);
        frames(&mut app, 4);
        assert_eq!(state(&app), AppState::Home);
        app
    }

    fn month_app(scratch: &Scratch, staged: &str) -> App {
        continued_app(scratch, &staged_copy(scratch, staged))
    }

    /// Nadia's box, then the banner's "Go to the Cradle": one Enter each.
    fn answer_the_call(app: &mut App) {
        assert_eq!(count::<StoryBox>(app), 1);
        tap(app, KeyCode::Enter);
        assert_eq!(count::<CallBanner>(app), 1);
        tap(app, KeyCode::Enter);
    }

    fn go_to_the_battle(app: &mut App) {
        answer_the_call(app);
        until_state(app, AppState::Match);
    }

    fn surrender(app: &mut App) {
        let mut battle = app.world_mut().resource_mut::<Match>();
        battle.outbox.push(Action::Surrender);
    }

    fn surrender_from_the_pause_menu(app: &mut App) {
        tap(app, KeyCode::Escape);
        for _ in 0..4 {
            tap(app, KeyCode::ArrowDown);
        }
        tap(app, KeyCode::Enter);
        tap(app, KeyCode::ArrowRight);
        tap(app, KeyCode::Enter);
    }

    /// Waits for the card over the ended battle and returns its title and lines.
    fn result_card_words(app: &mut App) -> (String, Vec<String>) {
        for _ in 0..2_000 {
            if count::<ResultCard>(app) == 1 {
                break;
            }
            app.update();
        }
        frames(app, 2);
        let world = app.world_mut();
        let card = world
            .query_filtered::<&Dialog, With<ResultCard>>()
            .single(world)
            .expect("one result card");
        assert_eq!(card.rows.len(), 1);
        assert_eq!(card.rows[0].name, "Back to the Table");
        let lines = card.hint.lines().map(str::to_owned).collect();
        (card.title.clone(), lines)
    }

    /// Enter on the card, and Home for long enough to step past the gate.
    fn back_to_the_table(app: &mut App) {
        tap(app, KeyCode::Enter);
        until_state(app, AppState::Home);
        frames(app, 4 * FIXED_STEPS_PER_HOME_TICK);
    }

    fn saved(save: &Path) -> SaveFile {
        read_save(save).unwrap()
    }

    #[test]
    fn in_the_battle_the_keys_of_the_month_and_of_the_hint_open_nothing() {
        let scratch = Scratch::new("travel-month-keys");
        let mut app = month_app(&scratch, "call_planet");
        go_to_the_battle(&mut app);
        let windows = count::<Draggable>(&mut app);

        for home_key in [KeyCode::KeyM, KeyCode::KeyN] {
            tap(&mut app, home_key);
            frames(&mut app, 2);
        }

        assert_eq!(state(&app), AppState::Match);
        assert_eq!(count::<Draggable>(&mut app), windows);
    }

    #[test]
    fn the_call_opens_the_battle_once_paused_or_running_and_however_often_enter_comes() {
        for (name, speed) in [
            ("travel-call-paused", HomeSpeed::Paused),
            ("travel-call-running", HomeSpeed::One),
        ] {
            let scratch = Scratch::new(name);
            let mut app = month_app(&scratch, "call_planet");
            home_mut(&mut app).speed = speed;

            answer_the_call(&mut app);
            tap(&mut app, KeyCode::Enter);
            until_state(&mut app, AppState::Match);
            let entered = battle(&app).sim.tick();
            frames(&mut app, 10);

            assert_eq!(app.world().resource::<Starts>().0.len(), 1, "{name}");
            assert_eq!(battle(&app).sim.tick(), entered, "it waits for the player");
            assert!(in_a_weighing(&app));
            let go = |action: &HomeAction| *action == HomeAction::GoToWeighing;
            assert_eq!(logged(&app, go), 1);
            assert_eq!(home(&app).sim.ledger().weighing_starts, 1);

            let game = battle(&app);
            assert_eq!(game.human, Seat::East);
            assert_eq!(game.sim.player(Seat::East).faction, Faction::Tidewardens);
            assert_eq!(
                game.log.setup.seed,
                home(&app).sim.data().weighing.match_seed
            );
            assert_eq!(
                app.world().resource::<DeckRects>().home,
                crate::deck_rects(game).home
            );
        }
    }

    #[test]
    fn a_gate_save_opens_the_battle_only_by_go_to_the_cradle() {
        let scratch = Scratch::new("travel-gate-card");
        let mut app = month_app(&scratch, "gate_planet");
        frames(&mut app, 30);
        assert_eq!(
            state(&app),
            AppState::Home,
            "a save at the gate is no choice"
        );
        assert!(!in_a_weighing(&app));
        assert_eq!(count::<WeighingNotFinishedCard>(&mut app), 1);

        tap(&mut app, KeyCode::Enter);
        until_state(&mut app, AppState::Match);

        assert!(in_a_weighing(&app));
        assert_eq!(home(&app).sim.ledger().weighing_starts, 2);
    }

    #[test]
    fn a_surrender_in_the_first_second_is_recorded_once_and_day_sixteen_dawns_once() {
        let scratch = Scratch::new("travel-surrender");
        let mut app = month_app(&scratch, "call_planet");
        go_to_the_battle(&mut app);

        surrender_from_the_pause_menu(&mut app);
        let (title, lines) = result_card_words(&mut app);

        assert!(battle(&app).sim.tick() < TICK_HZ);
        assert_eq!(title, "Set down");
        assert_eq!(
            lines[..4],
            [
                "Ironcrown won the Weighing",
                "Tidewardens laid down its arms",
                "It lasted 00:00",
                "Hands lost to the storm: 0",
            ]
        );
        let written = saved(&home(&app).save_path).state.ledger.weighing.unwrap();
        assert_eq!(
            written.result,
            Some(ResultName::SetDown),
            "saved before the card is read"
        );
        assert_eq!(home(&app).sim.ledger().day, 15, "Home waits for the player");

        tap(&mut app, KeyCode::Enter);
        until_state(&mut app, AppState::Home);
        assert_eq!(
            home(&app).speed,
            HomeSpeed::One,
            "the Month goes on by itself"
        );

        frames(&mut app, 4 * FIXED_STEPS_PER_HOME_TICK);
        assert_eq!(records(&app), 1);
        let told = app.world().resource::<Told>();
        assert_eq!((told.recorded, told.sixteenth_dawns), (1, 1));
        assert_eq!(home(&app).sim.ledger().day, 16);
        assert_eq!(home(&app).sim.ledger().weighing_starts, 1);
        assert!(!in_a_weighing(&app));
    }

    /// Updates until Home has laid the battle out and asked for it, without entering it.
    fn until_the_battle_is_laid_out(app: &mut App) {
        for _ in 0..200 {
            if matches!(
                app.world().resource::<NextState<AppState>>(),
                NextState::Pending(AppState::Match)
                    | NextState::PendingIfDifferent(AppState::Match)
            ) {
                return;
            }
            assert_eq!(state(app), AppState::Home);
            app.update();
        }
        panic!("no battle was laid out");
    }

    /// Puts in place of the battle laid out one in which only `seats` have squads and nobody gives
    /// orders. With one side or none it ends on its first step, with both on `time_limit_s`.
    fn swap_in_a_battle(app: &mut App, seats: &[Seat], time_limit_s: u32) {
        let mut scenario = ron::from_str::<Scenario>(SCENARIO).unwrap();
        scenario.squads.retain(|squad| seats.contains(&squad.seat));
        if let Some(ending) = &mut scenario.ending {
            ending.time_limit_s = time_limit_s;
        }
        let data = GameData::builtin();
        let log = CommandLog::new(data.hash(), MatchSetup { seed: 1, scenario });
        let game = Match::new(data, log, STEWARD).unwrap();
        let driver = Driver::fresh(&game.sim, None);
        let commands = &mut app.world_mut().commands();
        battle::lay_out_battle(commands, game, driver, None, BattlePace::RUNNING);
        app.world_mut().flush();
    }

    #[test]
    fn a_win_a_loss_and_a_draw_come_home_with_the_winner_that_won() {
        /// The test's name, who has squads, who wins, and the card's title and words.
        type Ending = (
            &'static str,
            &'static [Seat],
            Option<Faction>,
            &'static str,
            &'static [&'static str],
        );
        let endings: [Ending; 3] = [
            (
                "travel-win",
                &[Seat::East],
                Some(Faction::Tidewardens),
                "Set down",
                &[
                    "Tidewardens won the Weighing",
                    "No squad of Ironcrown is left",
                ],
            ),
            (
                "travel-loss",
                &[Seat::West],
                Some(Faction::Ironcrown),
                "Set down",
                &[
                    "Ironcrown won the Weighing",
                    "No squad of Tidewardens is left",
                ],
            ),
            (
                "travel-draw",
                &[],
                None,
                "Unweighed",
                &[
                    "Nobody won: a draw",
                    "No squad of Ironcrown is left",
                    "No squad of Tidewardens is left",
                ],
            ),
        ];
        for (name, seats, winner, title, said) in endings {
            let scratch = Scratch::new(name);
            let mut app = month_app(&scratch, "call_planet");
            answer_the_call(&mut app);
            until_the_battle_is_laid_out(&mut app);
            swap_in_a_battle(&mut app, seats, 900);

            let (card_title, lines) = result_card_words(&mut app);
            assert_eq!(card_title, title, "{name}");
            assert_eq!(&lines[..said.len()], said, "{name}");
            back_to_the_table(&mut app);

            let weighing = home(&app).sim.ledger().weighing.as_ref().unwrap();
            assert_eq!(weighing.report.as_ref().unwrap().winner, winner, "{name}");
        }
    }

    #[test]
    fn the_card_says_that_the_time_is_up() {
        let scratch = Scratch::new("travel-time-up");
        let mut app = month_app(&scratch, "call_planet");
        answer_the_call(&mut app);
        until_the_battle_is_laid_out(&mut app);
        swap_in_a_battle(&mut app, &Seat::BOTH, 60);

        let (_, lines) = result_card_words(&mut app);

        assert_eq!(lines[1..3], ["Time: 1 minutes are up", "It lasted 01:00"]);
    }

    /// What of the Month a battle could change.
    fn month(app: &App) -> (u32, u64, usize) {
        let game = home(app);
        (
            game.sim.tick(),
            game.sim.state_hash(),
            game.log.commands.len(),
        )
    }

    #[test]
    fn an_f9_battle_records_nothing_and_changes_nothing_at_home() {
        let scratch = Scratch::new("travel-f9");
        let mut app = month_app(&scratch, "call_planet");
        let before = month(&app);

        tap(&mut app, KeyCode::F9);
        until_state(&mut app, AppState::Match);
        assert!(!in_a_weighing(&app));
        surrender(&mut app);
        frames(&mut app, 20);
        assert!(battle(&app).sim.outcome().is_some());
        assert_eq!(count::<ResultCard>(&mut app), 0);
        tap(&mut app, KeyCode::F9);
        until_state(&mut app, AppState::Home);
        frames(&mut app, 5);

        assert_eq!(month(&app), before);
        assert_eq!(app.world().resource::<Told>().recorded, 0);
    }

    fn texts(app: &mut App) -> Vec<String> {
        let world = app.world_mut();
        world
            .query::<&Text>()
            .iter(world)
            .map(|text| text.0.clone())
            .collect()
    }

    #[test]
    fn f9_does_nothing_during_a_weighing() {
        let scratch = Scratch::new("travel-no-f9");
        let mut app = month_app(&scratch, "call_planet");
        go_to_the_battle(&mut app);
        tap(&mut app, KeyCode::Space);
        assert!(texts(&mut app).contains(&"Esc Menu".to_owned()));
        let before = battle(&app).sim.tick();

        tap(&mut app, KeyCode::F9);
        frames(&mut app, 3);

        assert_eq!(state(&app), AppState::Match);
        assert!(in_a_weighing(&app));
        assert!(battle(&app).sim.tick() > before);
    }

    #[test]
    fn a_weighing_offers_surrender_and_neither_save_nor_load() {
        let scratch = Scratch::new("travel-pause-rows");
        let mut app = month_app(&scratch, "call_planet");
        go_to_the_battle(&mut app);

        tap(&mut app, KeyCode::Escape);
        let world = app.world_mut();
        let menu = world
            .query_filtered::<&Dialog, With<PauseMenu>>()
            .single(world)
            .expect("the Pause menu");
        let rows: Vec<_> = menu
            .rows
            .iter()
            .map(|row| (row.name.as_str(), row.enabled))
            .collect();

        assert_eq!(
            rows,
            [
                ("Resume", true),
                ("Save game", false),
                ("Load game", false),
                ("Credits", true),
                ("Surrender", true),
                ("Settings", true),
                ("Quit", true),
            ]
        );
        assert_eq!(menu.hint, "The Month was saved at the Call.");
    }

    #[test]
    fn a_second_enter_on_the_surrender_question_gives_up_nothing() {
        let scratch = Scratch::new("travel-surrender-no");
        let mut app = month_app(&scratch, "call_planet");
        go_to_the_battle(&mut app);
        tap(&mut app, KeyCode::Space);

        tap(&mut app, KeyCode::Escape);
        for _ in 0..4 {
            tap(&mut app, KeyCode::ArrowDown);
        }
        tap(&mut app, KeyCode::Enter);
        tap(&mut app, KeyCode::Enter);
        frames(&mut app, 10);

        assert!(battle(&app).sim.outcome().is_none());
    }

    #[test]
    fn the_top_bar_counts_the_time_left_in_whole_seconds() {
        let scratch = Scratch::new("travel-time-left");
        let mut app = month_app(&scratch, "call_planet");
        go_to_the_battle(&mut app);
        tap(&mut app, KeyCode::Space);
        while battle(&app).sim.tick() < TICK_HZ + 2 {
            app.update();
        }

        let world = app.world_mut();
        let shown = world
            .query_filtered::<&Text, With<TimeLeftText>>()
            .single(world)
            .expect("the time left");

        assert_eq!(shown.0, "Time left 14:59");
    }

    #[test]
    fn no_step_and_no_command_follow_the_end_of_the_battle() {
        let scratch = Scratch::new("travel-after-the-end");
        let mut app = month_app(&scratch, "call_planet");
        go_to_the_battle(&mut app);
        surrender(&mut app);
        result_card_words(&mut app);
        let ended = |app: &App| {
            let game = battle(app);
            (
                game.sim.tick(),
                game.sim.state_hash(),
                game.log.commands.len(),
            )
        };
        let at_the_end = ended(&app);

        surrender(&mut app);
        frames(&mut app, 40);

        assert_eq!(ended(&app), at_the_end);
        assert!(battle(&app).outbox.is_empty());
    }

    #[test]
    fn an_app_stopped_in_a_weighing_opens_on_the_card_once_and_starts_the_same_battle() {
        let scratch = Scratch::new("travel-stopped");
        let save = staged_copy(&scratch, "gate_planet");
        let first = {
            let mut app = continued_app(&scratch, &save);
            // A try-out before it, so anything it leaves behind would show in the start.
            tap(&mut app, KeyCode::F9);
            until_state(&mut app, AppState::Match);
            tap(&mut app, KeyCode::Space);
            frames(&mut app, 20);
            tap(&mut app, KeyCode::F9);
            until_state(&mut app, AppState::Home);
            frames(&mut app, 3);
            tap(&mut app, KeyCode::Enter);
            until_state(&mut app, AppState::Match);
            frames(&mut app, 30);
            *app.world().resource::<Starts>().0.last().unwrap()
        };
        let left_behind = saved(&save).state.ledger;
        assert!(left_behind.weighing.unwrap().report.is_none());

        let mut app = continued_app(&scratch, &save);
        frames(&mut app, 20);
        assert_eq!(state(&app), AppState::Home);
        assert_eq!(count::<WeighingNotFinishedCard>(&mut app), 1);
        tap(&mut app, KeyCode::Enter);
        until_state(&mut app, AppState::Match);

        assert_eq!(app.world().resource::<Starts>().0, [first]);
        assert_eq!(records(&app), 0);
    }

    #[test]
    fn a_game_closed_on_the_card_keeps_the_result_and_the_month_goes_on_from_it() {
        let scratch = Scratch::new("travel-closed-on-the-card");
        let save = staged_copy(&scratch, "call_planet");
        {
            let mut app = continued_app(&scratch, &save);
            go_to_the_battle(&mut app);
            surrender(&mut app);
            result_card_words(&mut app);
        }

        let mut app = continued_app(&scratch, &save);
        frames(&mut app, 20);

        assert_eq!(count::<WeighingNotFinishedCard>(&mut app), 0);
        let result = |app: &App| home(app).sim.ledger().weighing.as_ref().unwrap().result;
        assert_eq!(result(&app), Some(ResultName::SetDown));
        home_mut(&mut app).speed = HomeSpeed::One;
        frames(&mut app, 4 * FIXED_STEPS_PER_HOME_TICK);
        assert_eq!(home(&app).sim.ledger().day, 16);
        assert_eq!(result(&app), Some(ResultName::SetDown));
    }

    /// Home on the morning of the Call with a Trial to answer. The player puts it aside with
    /// Escape and goes to the battle.
    fn gone_to_the_battle_past_the_trial(scratch: &Scratch) -> App {
        let save = scratch.0.join("save.ron");
        let before = trial_and_call_sim();
        write_save(&save, &before.save()).unwrap();
        let mut app = continued_app(scratch, &save);
        assert_eq!(home(&app).sim.state_hash(), before.state_hash());
        assert_eq!(count::<TrialCard>(&mut app), 1);
        tap(&mut app, KeyCode::Escape);
        frames(&mut app, 3);
        go_to_the_battle(&mut app);
        app
    }

    fn assert_the_trial_was_closed(app: &mut App) {
        let ledger = home(app).sim.ledger();
        assert_eq!(
            ledger.trial_manners.get(STORM_SALT),
            Some(&TrialManner::Closed)
        );
        assert_eq!(count::<TrialCard>(app), 0);
    }

    fn lose_and_come_home(app: &mut App) {
        surrender(app);
        result_card_words(app);
        tap(app, KeyCode::Enter);
        until_state(app, AppState::Home);
    }

    /// The Month goes on by itself after the battle, and nobody asks about the Trial again.
    fn assert_the_month_goes_on(app: &mut App) {
        assert_eq!(home(app).speed, HomeSpeed::One);
        frames(app, 4 * FIXED_STEPS_PER_HOME_TICK);
        assert_eq!(home(app).sim.ledger().day, 16);
        assert_the_trial_was_closed(app);
    }

    #[test]
    fn a_trial_put_aside_for_the_battle_is_closed_and_the_month_goes_on_after_it() {
        let scratch = Scratch::new("travel-trial-aside");
        let mut app = gone_to_the_battle_past_the_trial(&scratch);

        lose_and_come_home(&mut app);

        assert_the_month_goes_on(&mut app);
    }

    #[test]
    fn after_the_battle_space_resumes_the_speed_home_ran_at_since() {
        let scratch = Scratch::new("travel-speed-after");
        let mut app = gone_to_the_battle_past_the_trial(&scratch);
        home_mut(&mut app).speed = HomeSpeed::Paused;
        app.insert_resource(PreviousSpeed(HomeSpeed::Three));

        lose_and_come_home(&mut app);
        assert_eq!(home(&app).speed, HomeSpeed::One);
        // As the Bench panel does it.
        home_mut(&mut app).speed = HomeSpeed::Paused;
        tap(&mut app, KeyCode::Space);

        assert_eq!(home(&app).speed, HomeSpeed::One);
    }

    #[test]
    fn a_game_stopped_in_the_battle_opens_at_the_gate_with_the_trial_closed() {
        let scratch = Scratch::new("travel-trial-reload");
        let save = home(&gone_to_the_battle_past_the_trial(&scratch))
            .save_path
            .clone();

        let mut app = continued_app(&scratch, &save);
        assert_eq!(count::<WeighingNotFinishedCard>(&mut app), 1);
        assert_the_trial_was_closed(&mut app);

        tap(&mut app, KeyCode::Enter);
        until_state(&mut app, AppState::Match);
        lose_and_come_home(&mut app);
        assert_the_month_goes_on(&mut app);
    }

    #[test]
    fn the_view_kept_for_the_return_is_the_one_from_before_the_watch_stair() {
        let watched = Orbit {
            distance: 30.0,
            ..Orbit::default()
        };
        let own = ([4.0, 0.0, 5.0], 400.0);

        let kept = own_view(watched, &WatchView { saved: Some(own) });
        assert_eq!((kept.focus, kept.distance), own);
        assert_eq!(own_view(watched, &WatchView::default()), watched);
    }

    #[test]
    fn a_result_that_cannot_be_written_is_kept_and_told_at_home() {
        let scratch = Scratch::new("travel-result-unwritten");
        let mut app = month_app(&scratch, "call_planet");
        go_to_the_battle(&mut app);
        let not_a_folder = scratch.0.join("not-a-folder");
        fs::write(&not_a_folder, "").unwrap();
        home_mut(&mut app).save_path = not_a_folder.join("save.ron");
        let alerts = |app: &App| app.world().resource::<HomeAlerts>().0.list().len();
        let before = alerts(&app);

        surrender(&mut app);
        result_card_words(&mut app);
        assert_eq!(alerts(&app), before + 1);
        back_to_the_table(&mut app);

        assert_eq!(home(&app).sim.ledger().day, 16);
        assert_eq!(records(&app), 1);
    }

    #[test]
    fn f9_after_a_weighing_opens_a_try_out_that_has_not_begun() {
        let scratch = Scratch::new("travel-f9-after");
        let mut app = month_app(&scratch, "call_planet");
        go_to_the_battle(&mut app);
        surrender(&mut app);
        result_card_words(&mut app);
        back_to_the_table(&mut app);
        let recorded = records(&app);

        tap(&mut app, KeyCode::F9);
        until_state(&mut app, AppState::Match);

        assert!(!in_a_weighing(&app));
        assert_eq!(pace(&app), BattlePace::PAUSED);
        assert!(battle(&app).sim.outcome().is_none());
        assert_eq!(count::<TimeLeftText>(&mut app), 0);
        assert_eq!(records(&app), recorded);
    }

    #[test]
    fn a_home_log_through_the_whole_trip_replays_to_the_same_hash() {
        let scratch = Scratch::new("travel-replay");
        let mut app = month_app(&scratch, "call_planet");
        // The app's log starts at the loaded save: give it the one that led there from day 1.
        let text = fs::read_to_string(Path::new(STAGED_SAVES).join("call_planet.log")).unwrap();
        let log = HomeLog::from_text(&text).unwrap();
        let fresh = |log: &HomeLog| {
            let pack = pack_for_log(log, builtin_slice().ok()).unwrap();
            HomeSim::new(HomeData::builtin().unwrap(), &log.setup, pack).unwrap()
        };
        let mut sim = fresh(&log);
        replay_steps(&mut sim, &log, home(&app).sim.tick(), |_, _| {});
        assert_eq!(sim.state_hash(), home(&app).sim.state_hash());
        home_mut(&mut app).log = log;

        go_to_the_battle(&mut app);
        surrender(&mut app);
        result_card_words(&mut app);
        back_to_the_table(&mut app);

        let game = home(&app);
        assert!(game.sim.tick() > dawn_of(16));
        assert_eq!(records(&app), 1);
        let log = HomeLog::from_text(&game.log.to_text()).unwrap();
        let mut replayed = fresh(&log);
        replay_steps(&mut replayed, &log, game.sim.tick(), |_, _| {});
        assert_eq!(replayed.state_hash(), game.sim.state_hash());
    }

    #[test]
    fn a_failed_gate_save_keeps_the_player_at_home_and_offers_the_cradle_again() {
        let scratch = Scratch::new("travel-no-save");
        let mut app = month_app(&scratch, "call_planet");
        let not_a_folder = scratch.0.join("not-a-folder");
        fs::write(&not_a_folder, "").unwrap();
        home_mut(&mut app).save_path = not_a_folder.join("save.ron");

        answer_the_call(&mut app);
        frames(&mut app, 20);
        assert_eq!(state(&app), AppState::Home);
        assert!(!in_a_weighing(&app));
        assert_eq!(count::<WeighingNotFinishedCard>(&mut app), 1);

        home_mut(&mut app).save_path = scratch.0.join("save.ron");
        tap(&mut app, KeyCode::Enter);
        until_state(&mut app, AppState::Match);
        assert!(in_a_weighing(&app));
    }

    fn orbit(app: &mut App) -> Orbit {
        let world = app.world_mut();
        world
            .query_filtered::<&OrbitCamera, With<HomeScene>>()
            .single(world)
            .expect("Home's camera")
            .0
    }

    #[test]
    fn the_camera_and_the_settings_after_the_return_are_those_from_before() {
        let scratch = Scratch::new("travel-camera");
        let mut app = month_app(&scratch, "call_planet");
        let world = app.world_mut();
        for mut camera in world
            .query_filtered::<&mut OrbitCamera, With<HomeScene>>()
            .iter_mut(world)
        {
            camera.0.distance = 400.0;
            camera.0.yaw += 0.5;
        }
        frames(&mut app, 2);
        let settings_file = scratch.0.join("settings.txt");
        let before = (
            orbit(&mut app),
            app.world().resource::<Settings>().display(),
            fs::read_to_string(&settings_file).ok(),
        );

        go_to_the_battle(&mut app);
        surrender(&mut app);
        result_card_words(&mut app);
        back_to_the_table(&mut app);

        let after = (
            orbit(&mut app),
            app.world().resource::<Settings>().display(),
            fs::read_to_string(&settings_file).ok(),
        );
        assert_eq!(after, before);
    }

    #[test]
    fn a_weighing_waits_for_its_player_and_so_does_the_opponent() {
        let scratch = Scratch::new("travel-waits");
        let mut app = month_app(&scratch, "call_planet");
        go_to_the_battle(&mut app);
        frames(&mut app, 100);
        assert_eq!(pace(&app), BattlePace::PAUSED);
        assert!(!battle(&app).has_begun());
        assert!(battle(&app).log.commands.is_empty());

        tap(&mut app, KeyCode::Space);
        frames(&mut app, 40);
        assert_eq!(pace(&app), BattlePace::RUNNING);
        let commands = &battle(&app).log.commands;
        assert!(!commands.is_empty(), "the opponent plays once time runs");
    }

    #[test]
    fn a_try_out_keeps_its_speed_over_a_visit_home_and_a_new_battle_opens_paused() {
        let scratch = Scratch::new("travel-pace-left");
        let mut app = month_app(&scratch, "gate_planet");
        let f9_to = |app: &mut App, wanted| {
            tap(app, KeyCode::F9);
            until_state(app, wanted);
            frames(app, 3);
        };
        f9_to(&mut app, AppState::Match);
        assert_eq!(pace(&app), BattlePace::PAUSED);
        tap(&mut app, KeyCode::Equal);
        frames(&mut app, 10);
        f9_to(&mut app, AppState::Home);
        let left_at = battle(&app).sim.tick();
        assert!(left_at > 0);

        f9_to(&mut app, AppState::Match);
        assert_eq!(pace(&app).speed(), HomeSpeed::Three);
        assert!(battle(&app).sim.tick() > left_at, "it goes on");

        f9_to(&mut app, AppState::Home);
        tap(&mut app, KeyCode::Enter);
        until_state(&mut app, AppState::Match);
        assert!(in_a_weighing(&app));
        assert_eq!(pace(&app), BattlePace::PAUSED);
        assert!(!battle(&app).has_begun());
    }

    #[test]
    fn a_surrender_in_a_later_pause_ends_the_battle() {
        let scratch = Scratch::new("travel-surrender-paused");
        let mut app = month_app(&scratch, "call_planet");
        go_to_the_battle(&mut app);
        tap(&mut app, KeyCode::Space);
        frames(&mut app, 5);
        tap(&mut app, KeyCode::Space);
        assert!(pace(&app).is_paused());

        surrender_from_the_pause_menu(&mut app);
        frames(&mut app, 10);
        assert!(battle(&app).sim.outcome().is_some());
    }
}
