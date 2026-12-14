//! Home's speed controls and the start card's Enter key.

use af_home::sim::HomeSim;
use bevy::prelude::*;
use gt_hud::keys_on_world;
use gt_settings::{Actions, settings_closed};

use crate::{Action, pause::pause_closed};

use super::{
    driver::{HomeGame, HomeSpeed, HomeSystems},
    hud::enter_begins,
};

#[derive(Resource)]
struct PreviousSpeed(HomeSpeed);

pub(crate) fn add_input(app: &mut App) {
    app.insert_resource(PreviousSpeed(HomeSpeed::One))
        .add_systems(
            Update,
            read_home_keys
                .in_set(HomeSystems::Input)
                .run_if(keys_on_world())
                .run_if(pause_closed)
                .run_if(settings_closed()),
        );
}

/// Enter presses the start card's Begin, the default button of the topmost card (HA 3.26 Keys).
pub(crate) fn add_begin_key(app: &mut App) {
    app.add_systems(
        Update,
        press_begin_on_enter
            .in_set(HomeSystems::Input)
            .run_if(keys_on_world())
            .run_if(pause_closed)
            .run_if(settings_closed()),
    );
}

fn press_begin_on_enter(keys: Res<ButtonInput<KeyCode>>, mut game: ResMut<HomeGame>) {
    let game = &mut *game;
    enter_begins(&keys, &game.sim.ledger().prompts, &mut game.outbox);
}

fn read_home_keys(
    actions: Res<Actions<Action>>,
    mut game: ResMut<HomeGame>,
    mut previous: ResMut<PreviousSpeed>,
) {
    if actions.just_pressed(Action::Pause) {
        return;
    }
    if actions.just_pressed(Action::HomePause) {
        toggle_pause(&mut game, &mut previous);
    } else if actions.just_pressed(Action::HomeSlower) {
        set_speed(&mut game, &mut previous, HomeSpeed::One);
    } else if actions.just_pressed(Action::HomeFaster) {
        if let Some(line) = fast_speed_lock_line(&game.sim) {
            info!("{line}");
        } else {
            set_speed(&mut game, &mut previous, HomeSpeed::Three);
        }
    }
}

pub(super) fn fast_speed_lock_line(sim: &HomeSim) -> Option<String> {
    (!sim.fast_allowed()).then(|| {
        format!(
            "Home speed: 3x is locked until day {}",
            sim.data().clock.fast_from_day
        )
    })
}

fn toggle_pause(game: &mut HomeGame, previous: &mut PreviousSpeed) {
    if game.speed == HomeSpeed::Paused {
        game.speed = previous.0;
    } else {
        previous.0 = game.speed;
        game.speed = HomeSpeed::Paused;
    }
    log_speed(game.speed);
}

fn set_speed(game: &mut HomeGame, previous: &mut PreviousSpeed, speed: HomeSpeed) {
    game.speed = speed;
    previous.0 = speed;
    log_speed(speed);
}

fn log_speed(speed: HomeSpeed) {
    match speed {
        HomeSpeed::Paused => info!("Home speed: paused"),
        HomeSpeed::One => info!("Home speed: 1x"),
        HomeSpeed::Three => info!("Home speed: 3x"),
    }
}
