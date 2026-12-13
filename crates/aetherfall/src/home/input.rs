//! Home's speed controls.

use bevy::prelude::*;
use gt_hud::keys_on_world;
use gt_settings::{Actions, settings_closed};

use crate::{Action, AppState};

use super::driver::{HomeGame, HomeSpeed, HomeSystems};

#[derive(Resource)]
struct PreviousSpeed(HomeSpeed);

pub(crate) fn add_input(app: &mut App, pause: Action, slower: Action, faster: Action) {
    app.insert_resource(PreviousSpeed(HomeSpeed::One))
        .configure_sets(Update, HomeSystems::Input.run_if(keys_on_world()))
        .add_systems(
            Update,
            (move |actions: Res<Actions<Action>>,
                   mut game: ResMut<HomeGame>,
                   mut previous: ResMut<PreviousSpeed>| {
                if actions.just_pressed(pause) {
                    toggle_pause(&mut game, &mut previous);
                } else if actions.just_pressed(slower) {
                    set_speed(&mut game, &mut previous, HomeSpeed::One);
                } else if actions.just_pressed(faster) {
                    if game.sim.fast_allowed() {
                        set_speed(&mut game, &mut previous, HomeSpeed::Three);
                    } else {
                        info!(
                            "Home speed: 3x is locked until day {}",
                            game.sim.data().clock.fast_from_day
                        );
                    }
                }
            })
            .in_set(HomeSystems::Input)
            .run_if(in_state(AppState::Home))
            .run_if(settings_closed()),
        );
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

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gt_hud::WorldInput;
    use gt_settings::{Binding, Rebind};

    use super::*;
    use crate::{
        home::driver::build_home,
        tests::{Scratch, base_app, tap},
    };

    #[test]
    fn pause_resumes_the_previous_speed() {
        let mut game = build_home(None, true, Some(Path::new("unused-save.ron"))).unwrap();
        let mut previous = PreviousSpeed(HomeSpeed::One);

        set_speed(&mut game, &mut previous, HomeSpeed::Three);
        toggle_pause(&mut game, &mut previous);
        assert_eq!(game.speed, HomeSpeed::Paused);
        toggle_pause(&mut game, &mut previous);

        assert_eq!(game.speed, HomeSpeed::Three);
    }

    #[test]
    fn the_bound_speed_keys_respect_focus_and_the_debug_unlock() {
        for debug in [false, true] {
            let scratch = Scratch::new(if debug {
                "home-keys-debug"
            } else {
                "home-keys"
            });
            let game = build_home(None, debug, Some(&scratch.0.join("save.ron"))).unwrap();
            let mut app = base_app(&scratch, &[]);
            app.insert_state(AppState::Home)
                .init_resource::<WorldInput>()
                .insert_resource(game);
            // Exercise the real bindings reader with the planned Home keys.
            // The test borrows existing action IDs until the Home IDs are registered.
            let [pause, slower, faster] = [Action::Group1, Action::Group2, Action::Group3];
            add_input(&mut app, pause, slower, faster);
            for (action, key) in [
                (pause, KeyCode::Space),
                (slower, KeyCode::Minus),
                (faster, KeyCode::Equal),
            ] {
                app.world_mut().write_message(Rebind {
                    action,
                    binding: Binding::Key(key),
                });
            }
            app.update();

            app.world_mut().resource_mut::<WorldInput>().keys = false;
            tap(&mut app, KeyCode::Space);
            assert_eq!(app.world().resource::<HomeGame>().speed, HomeSpeed::One);
            app.world_mut().resource_mut::<WorldInput>().keys = true;

            let running_speed = if debug {
                HomeSpeed::Three
            } else {
                HomeSpeed::One
            };
            for (key, expected) in [
                (KeyCode::Equal, running_speed),
                (KeyCode::Space, HomeSpeed::Paused),
                (KeyCode::Space, running_speed),
                (KeyCode::Minus, HomeSpeed::One),
            ] {
                tap(&mut app, key);
                assert_eq!(app.world().resource::<HomeGame>().speed, expected);
            }
        }
    }
}
