//! Runs the integer Home simulation from Bevy's 20 Hz fixed update.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use af_home::{
    command::{HomeAction, HomeCommand, HomeEvent},
    data::HomeData,
    sim::{HomeSetup, HomeSim},
    time::HomeTick,
    trace::HomeLog,
};
use bevy::prelude::*;
use gt_settings::settings_closed;

use crate::AppState;

pub use af_home::rate::{HomeRate, HomeSpeed};

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum HomeSystems {
    Input,
    Step,
    Sync,
}

#[derive(Resource)]
pub struct HomeGame {
    pub sim: HomeSim,
    pub log: HomeLog,
    pub outbox: Vec<HomeAction>,
    pub speed: HomeSpeed,
    pub rate: HomeRate,
    pub save_path: PathBuf,
}

#[derive(Message, Clone, Debug)]
pub struct HomeEventMsg {
    pub tick: HomeTick,
    pub event: HomeEvent,
}

pub fn build_home(
    data_dir: Option<&Path>,
    fast_from_start: bool,
    save_override: Option<&Path>,
) -> Result<HomeGame, String> {
    let data = match data_dir {
        Some(dir) => HomeData::from_dir(dir),
        None => HomeData::builtin(),
    }
    .map_err(|error| error.to_string())?;
    let rate = HomeRate::new(data.clock.fast_multiplier);
    let setup = HomeSetup {
        age_seed: 1,
        fast_from_start,
    };
    let log = HomeLog::new(data.hash(), None, setup.clone());
    let sim = HomeSim::new(data, &setup).map_err(|error| error.to_string())?;
    // M9 resolves the path here. Reading and writing saves starts in M13.
    let save_path = resolve_save_path(save_override, |name| std::env::var_os(name));

    Ok(HomeGame {
        sim,
        log,
        outbox: Vec::new(),
        speed: HomeSpeed::One,
        rate,
        save_path,
    })
}

/// Resolve the M9 save path without file I/O or changes to the process environment.
fn resolve_save_path(requested: Option<&Path>, var: impl Fn(&str) -> Option<OsString>) -> PathBuf {
    if let Some(path) = requested {
        return path.to_path_buf();
    }

    let data_home = var("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| var("HOME").map(|home| PathBuf::from(home).join(".local/share")));
    match data_home {
        Some(dir) => dir.join("aetherfall/home/save.ron"),
        None => PathBuf::from("aetherfall-home-save.ron"),
    }
}

pub(crate) fn add_driver(
    app: &mut App,
    data_dir: Option<&Path>,
    fast_from_start: bool,
    save_override: Option<&Path>,
) {
    let game = build_home(data_dir, fast_from_start, save_override)
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
    app.insert_resource(game)
        .add_message::<HomeEventMsg>()
        .add_systems(
            FixedUpdate,
            step_home
                .in_set(HomeSystems::Step)
                .run_if(in_state(AppState::Home))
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
    let HomeGame {
        sim,
        log,
        outbox,
        speed,
        rate,
        ..
    } = &mut *game;
    for _ in 0..rate.advance(*speed) {
        let tick = sim.tick();
        let first = log.commands.len();
        for action in outbox.drain(..) {
            log.push(HomeCommand { tick, action });
        }
        // A prompt can hold the same tick across several steps. Apply each live action once.
        sim.step(&log.commands[first..]);
        for event in sim.events() {
            messages.write(HomeEventMsg {
                tick,
                event: event.clone(),
            });
        }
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
    use af_home::{
        command::{HomeRefusal, Prompt},
        rate::FIXED_STEPS_PER_HOME_TICK,
        trace::run_log,
    };
    use af_sim::trace::hash_line;
    use bevy::state::app::StatesPlugin;
    use gt_settings::SettingsOpen;

    use super::*;

    fn driver_app(state: AppState) -> App {
        let mut app = App::new();
        // Nothing is saved in M9. An explicit path keeps these tests off the real data folder.
        app.add_plugins(StatesPlugin).insert_state(state);
        add_driver(&mut app, None, true, Some(Path::new("unused-save.ron")));
        app
    }

    fn fixed_steps(app: &mut App, count: u32) {
        for _ in 0..count {
            app.world_mut().run_schedule(FixedUpdate);
        }
    }

    fn game(app: &App) -> &HomeGame {
        app.world().resource::<HomeGame>()
    }

    #[test]
    fn home_build_uses_debug_unlock_and_save_override() {
        let game = build_home(None, true, Some(Path::new("save.ron"))).unwrap();

        assert!(game.sim.fast_allowed());
        assert_eq!(game.speed, HomeSpeed::One);
        assert_eq!(game.save_path, PathBuf::from("save.ron"));
        assert!(game.log.commands.is_empty());
    }

    #[test]
    fn an_absolute_xdg_data_home_takes_precedence_over_home() {
        let path = resolve_save_path(None, |name| match name {
            "XDG_DATA_HOME" => Some("/xdg".into()),
            "HOME" => Some("/user".into()),
            _ => None,
        });

        assert_eq!(path, Path::new("/xdg/aetherfall/home/save.ron"));
    }

    #[test]
    fn a_relative_xdg_data_home_falls_back_to_home() {
        let path = resolve_save_path(None, |name| match name {
            "XDG_DATA_HOME" => Some("relative".into()),
            "HOME" => Some("/user".into()),
            _ => None,
        });

        assert_eq!(
            path,
            Path::new("/user/.local/share/aetherfall/home/save.ron")
        );
    }

    #[test]
    fn a_missing_data_folder_uses_the_working_directory() {
        let path = resolve_save_path(None, |_| None);

        assert_eq!(path, Path::new("aetherfall-home-save.ron"));
    }

    #[test]
    fn a_requested_save_never_looks_up_the_data_folder() {
        let requested = Path::new("elsewhere/save.ron");
        let path = resolve_save_path(Some(requested), |_| panic!("unexpected lookup"));

        assert_eq!(path, requested);
    }

    #[test]
    fn the_registered_driver_advances_at_four_hz_after_begin() {
        let mut app = driver_app(AppState::Home);
        fixed_steps(&mut app, FIXED_STEPS_PER_HOME_TICK * 2);
        assert_eq!(game(&app).sim.tick(), 1);
        assert!(game(&app).sim.blocked());

        let begin = HomeAction::Dismiss(Prompt::StartCard);
        {
            let mut game = app.world_mut().resource_mut::<HomeGame>();
            game.speed = HomeSpeed::Paused;
            game.outbox.push(begin.clone());
        }
        fixed_steps(&mut app, FIXED_STEPS_PER_HOME_TICK);
        assert_eq!(game(&app).sim.tick(), 1);
        assert!(game(&app).log.commands.is_empty());
        assert_eq!(game(&app).outbox.as_slice(), std::slice::from_ref(&begin));

        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;
        fixed_steps(&mut app, FIXED_STEPS_PER_HOME_TICK - 1);
        assert_eq!(game(&app).sim.tick(), 1);
        fixed_steps(&mut app, 1);
        assert_eq!(game(&app).sim.tick(), 2);
        assert!(game(&app).outbox.is_empty());
        assert_eq!(
            game(&app).log.commands,
            [HomeCommand {
                tick: 1,
                action: begin,
            }]
        );

        // A 20 Hz fixed schedule takes 60 seconds at 1x and 20 seconds at 3x.
        fixed_steps(&mut app, 1_200);
        assert_eq!(game(&app).sim.tick(), 242);
        assert_eq!(game(&app).sim.day(), 2);
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::Three;
        fixed_steps(&mut app, 400);
        assert_eq!(game(&app).sim.tick(), 482);
        assert_eq!(game(&app).sim.day(), 3);
    }

    #[test]
    fn an_action_at_a_held_tick_is_logged_and_applied_once() {
        let mut app = driver_app(AppState::Home);
        fixed_steps(&mut app, FIXED_STEPS_PER_HOME_TICK);
        app.world_mut()
            .resource_mut::<HomeGame>()
            .outbox
            .push(HomeAction::Dismiss(Prompt::Say));
        let mut events = app
            .world()
            .resource::<Messages<HomeEventMsg>>()
            .get_cursor_current();

        fixed_steps(&mut app, FIXED_STEPS_PER_HOME_TICK);
        assert_eq!(
            game(&app).log.commands,
            [HomeCommand {
                tick: 1,
                action: HomeAction::Dismiss(Prompt::Say),
            }]
        );
        let new_events: Vec<_> = events
            .read(app.world().resource::<Messages<HomeEventMsg>>())
            .collect();
        assert!(matches!(
            new_events.as_slice(),
            [HomeEventMsg {
                tick: 1,
                event: HomeEvent::Refused {
                    reason: HomeRefusal::Blocked,
                },
            }]
        ));

        fixed_steps(&mut app, FIXED_STEPS_PER_HOME_TICK);
        assert_eq!(game(&app).sim.tick(), 1);
        assert!(game(&app).sim.events().is_empty());
        assert_eq!(
            events
                .read(app.world().resource::<Messages<HomeEventMsg>>())
                .count(),
            0
        );
    }

    #[test]
    fn speed_and_settings_changes_keep_replay_hashes() {
        let mut app = driver_app(AppState::Home);
        fixed_steps(&mut app, FIXED_STEPS_PER_HOME_TICK);
        assert_eq!(game(&app).sim.tick(), 1);
        {
            let mut game = app.world_mut().resource_mut::<HomeGame>();
            game.outbox.push(HomeAction::Dismiss(Prompt::StartCard));
            game.speed = HomeSpeed::Three;
        }

        let mut hashes = Vec::new();
        // From tick 1, 99 fixed steps at 3x add the 59 ticks to the first hash.
        for (target, steps) in [(60, 99), (120, 300), (180, 300), (240, 300)] {
            fixed_steps(&mut app, steps);
            assert_eq!(game(&app).sim.tick(), target);
            hashes.push(hash_line(target, game(&app).sim.state_hash()));

            app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::Paused;
            fixed_steps(&mut app, 40);
            app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;
            app.insert_resource(SettingsOpen);
            fixed_steps(&mut app, 40);
            app.world_mut().remove_resource::<SettingsOpen>();
            assert_eq!(game(&app).sim.tick(), target);
        }

        let game = game(&app);
        assert_eq!(hashes, run_log(game.sim.data().clone(), &game.log, 240));
    }

    #[test]
    fn home_does_not_step_while_settings_are_open_or_outside_home() {
        let mut home = driver_app(AppState::Home);
        home.insert_resource(SettingsOpen);
        fixed_steps(&mut home, FIXED_STEPS_PER_HOME_TICK * 2);
        assert_eq!(game(&home).sim.tick(), 0);
        home.world_mut().remove_resource::<SettingsOpen>();
        fixed_steps(&mut home, FIXED_STEPS_PER_HOME_TICK);
        assert_eq!(game(&home).sim.tick(), 1);

        let mut menu = driver_app(AppState::Menu);
        fixed_steps(&mut menu, FIXED_STEPS_PER_HOME_TICK * 2);
        assert_eq!(game(&menu).sim.tick(), 0);
    }
}
