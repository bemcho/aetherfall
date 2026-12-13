//! Runs the integer Home simulation from Bevy's 20 Hz fixed update.

use std::path::PathBuf;

use af_home::{
    command::{HomeAction, HomeCommand, HomeEvent},
    data::HomeData,
    save::default_save_path,
    sim::{HomeSetup, HomeSim},
    time::HomeTick,
    trace::HomeLog,
};
use bevy::prelude::*;
use gt_settings::settings_closed;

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
    let data = match &flags.data {
        Some(dir) => HomeData::from_dir(dir),
        None => HomeData::builtin(),
    }
    .map_err(|error| error.to_string())?;
    let rate = HomeRate::new(data.clock.fast_multiplier);
    let setup = HomeSetup {
        age_seed: 1,
        fast_from_start: flags.home_debug,
    };
    let log = HomeLog::new(data.hash(), None, setup.clone());
    let sim = HomeSim::new(data, &setup).map_err(|error| error.to_string())?;
    // M9 resolves the path here. Reading and writing saves starts in M13.
    let save_path = flags.home_save.clone().unwrap_or_else(default_save_path);

    Ok(HomeGame {
        sim,
        log,
        outbox: Vec::new(),
        speed: HomeSpeed::One,
        rate,
        save_path,
    })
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
    let game = build_home(flags).unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
    let look = build_look(flags).unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
    app.insert_resource(game)
        .insert_resource(look)
        .add_message::<HomeEventMsg>()
        .add_systems(
            FixedUpdate,
            step_home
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

fn step_home(mut game: ResMut<HomeGame>, mut messages: MessageWriter<HomeEventMsg>) {
    let speed = game.speed;
    for _ in 0..game.rate.advance(speed) {
        game.step(&mut messages);
    }
}

impl HomeGame {
    pub(super) fn step(&mut self, messages: &mut MessageWriter<HomeEventMsg>) {
        let tick = self.sim.tick();
        let first = self.log.commands.len();
        for action in self.outbox.drain(..) {
            self.log.push(HomeCommand { tick, action });
        }
        // A prompt can hold the same tick across several steps. Apply each live action once.
        self.sim.step(&self.log.commands[first..]);
        for event in self.sim.events() {
            messages.write(HomeEventMsg {
                tick,
                event: event.clone(),
            });
        }
        let sim = &self.sim;
        if sim.tick() > tick && sim.tick().is_multiple_of(sim.data().clock.hash_every_ticks) {
            info!("Home {} hash {:016x}", sim.tick(), sim.state_hash());
        }
    }
}

fn log_home_events(mut events: MessageReader<HomeEventMsg>) {
    for HomeEventMsg { tick, event } in events.read() {
        info!("Home {tick}: {event:?}");
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        io::{self, Write},
        sync::{Arc, Mutex},
    };

    use af_home::{
        command::{HomeRefusal, Prompt},
        rate::FIXED_STEPS_PER_HOME_TICK,
        trace::run_log,
    };
    use bevy::{
        ecs::schedule::SingleThreadedExecutor,
        input_focus::InputFocus,
        log::{tracing, tracing_subscriber},
        time::TimeUpdateStrategy,
    };
    use gt_settings::SettingsOpen;

    use super::*;
    use crate::{
        args,
        driver::{self as battle, build_match},
        home::add_home,
        tests::{FRAME, Scratch, base_app, tap},
        ui_theme::add_ui_theme,
    };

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

    fn reach_tick(app: &mut App, target: HomeTick) {
        let remaining = target.saturating_sub(game(app).sim.tick());
        for _ in 0..remaining * FIXED_STEPS_PER_HOME_TICK {
            if game(app).sim.tick() >= target {
                break;
            }
            app.update();
        }
        assert_eq!(game(app).sim.tick(), target);
    }

    fn enqueue(app: &mut App, action: HomeAction) {
        app.world_mut()
            .resource_mut::<HomeGame>()
            .outbox
            .push(action);
    }

    fn begin(app: &mut App) {
        reach_tick(app, 1);
        assert!(game(app).sim.blocked());
        enqueue(app, HomeAction::Dismiss(Prompt::StartCard));
        reach_tick(app, 2);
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
        let log = capture_log(&mut app, Update, |app| tap(app, KeyCode::Equal));
        assert!(
            log.lines()
                .map(str::trim)
                .any(|line| line == "Home speed: 3x is locked until day 16")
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
        assert_eq!(game(&app).outbox, [HomeAction::Dismiss(Prompt::Say)]);
        assert_eq!(game(&app).log.commands.len(), 1);
        tap(&mut app, KeyCode::Space);
        assert_eq!(game(&app).speed, HomeSpeed::Three);
        reach_tick(&mut app, paused_at + 2);
        assert!(game(&app).outbox.is_empty());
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
        enqueue(&mut app, HomeAction::Dismiss(Prompt::Say));
        let log = capture_log(&mut app, Update, |app| frames(app, 20));
        assert_eq!(game(&app).sim.tick(), 1);
        assert_eq!(game(&app).log.commands.len(), 1);
        assert_eq!(
            log.lines()
                .map(str::trim)
                .filter(|line| *line == "Home 1: Refused { reason: Blocked }")
                .count(),
            1
        );
    }

    #[test]
    fn speed_pause_and_the_settings_screen_do_not_change_the_home_hashes() {
        let scratch = Scratch::new("home-clock-hashes");
        let mut normal = home_app(&scratch, &["--home-debug"]);
        let mut switched = home_app(&scratch, &["--home-debug"]);
        let mut accelerated = home_app(&scratch, &["--home-debug", "--speed", "16"]);
        begin(&mut normal);
        begin(&mut switched);
        // Use a single fixed step per frame for Begin and the exact endpoint.
        accelerated.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME / 16));
        begin(&mut accelerated);

        let normal_log = capture_log(&mut normal, FixedUpdate, |app| reach_tick(app, 240));
        let switched_log = capture_log(&mut switched, FixedUpdate, |app| {
            tap(app, KeyCode::Equal);
            frames(app, 60);
            tap(app, KeyCode::Space);
            let paused_at = game(app).sim.tick();
            frames(app, 40);
            assert_eq!(game(app).sim.tick(), paused_at);
            tap(app, KeyCode::Minus);
            assert_eq!(game(app).speed, HomeSpeed::One);
            app.insert_resource(SettingsOpen);
            let settings_at = game(app).sim.tick();
            frames(app, 40);
            assert_eq!(game(app).sim.tick(), settings_at);
            app.world_mut().remove_resource::<SettingsOpen>();
            reach_tick(app, 240);
        });
        let accelerated_log = capture_log(&mut accelerated, FixedUpdate, |app| {
            app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
            frames(app, 74);
            app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME / 16));
            reach_tick(app, 240);
        });

        let expected = run_log(game(&normal).sim.data().clone(), &game(&normal).log, 240);
        assert_eq!(expected.len(), 4);
        for (live_log, app) in [
            (normal_log, &normal),
            (switched_log, &switched),
            (accelerated_log, &accelerated),
        ] {
            assert_eq!(game(app).log.commands, game(&normal).log.commands);
            assert_eq!(game(app).sim.state_hash(), game(&normal).sim.state_hash());
            assert_eq!(
                live_log
                    .lines()
                    .map(str::trim)
                    .filter_map(|line| {
                        let (tick, hash) = line.strip_prefix("Home ")?.split_once(" hash ")?;
                        Some(format!("{tick} {hash}"))
                    })
                    .collect::<Vec<_>>(),
                expected
            );
        }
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

    #[derive(Clone, Default)]
    struct TestLog(Arc<Mutex<Vec<u8>>>);

    impl Write for TestLog {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().write(bytes)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn capture_log(
        app: &mut App,
        schedule: impl bevy::ecs::schedule::ScheduleLabel,
        run: impl FnOnce(&mut App),
    ) -> String {
        // The subscriber is thread-local. Run the observed systems on this thread.
        app.edit_schedule(schedule, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });
        let output = TestLog::default();
        let subscriber = tracing_subscriber::fmt()
            .without_time()
            .with_ansi(false)
            .with_target(false)
            .with_level(false)
            .with_writer({
                let output = output.clone();
                move || output.clone()
            })
            .finish();
        tracing::subscriber::with_default(subscriber, || run(app));
        String::from_utf8(std::mem::take(&mut *output.0.lock().unwrap())).unwrap()
    }
}
