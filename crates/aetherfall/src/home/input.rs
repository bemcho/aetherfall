//! Home's speed controls, the start card's Enter key and the click that opens the Tender card.

use af_home::{command::Prompt, sim::HomeSim};
use bevy::{prelude::*, window::PrimaryWindow};
use gt_hud::{keys_on_world, pointer_on_world};
use gt_settings::{Actions, settings_closed};

use crate::{Action, pause::pause_closed};

use super::{
    cards::OpenTenderCard,
    driver::{HomeGame, HomeLook, HomeSpeed, HomeSystems},
    hud::enter_begins,
    layout::{Place, TableLayout},
    pick::{is_click, place_at, table_point},
    scene::on_the_case_at_the_hall,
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
        )
        .add_systems(
            Update,
            open_tender_card_on_click
                .in_set(HomeSystems::Input)
                .run_if(pointer_on_world())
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

/// A left click on the Vault, or on the sealed case at Bench 1's hall, opens the Tender card while
/// its prompt is open (M12 Task 9). A press and release more than a few pixels apart is a drag.
fn open_tender_card_on_click(
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    look: Res<HomeLook>,
    game: Res<HomeGame>,
    mut pressed_at: Local<Option<Vec2>>,
    mut opens: MessageWriter<OpenTenderCard>,
) {
    let cursor = windows.single().ok().and_then(Window::cursor_position);
    if mouse.just_pressed(MouseButton::Left) {
        *pressed_at = cursor;
    }
    if !mouse.just_released(MouseButton::Left) {
        return;
    }
    let (Some(press), Some(release)) = (pressed_at.take(), cursor) else {
        return;
    };
    if !is_click(press.into(), release.into()) {
        return;
    }
    let point = cameras.single().ok().and_then(|(camera, eye)| {
        let ray = camera.viewport_to_world(eye, release).ok()?;
        let deck_top = look.table.deck.top_alt_m as f32;
        table_point(ray.origin.to_array(), ray.direction.to_array(), deck_top)
    });
    let prompts = &game.sim.ledger().prompts;
    if point.is_some_and(|point| opens_the_tender_card(&look.table, point, prompts)) {
        opens.write(OpenTenderCard);
    }
}

/// Whether a click at the Table point (east, south) opens the Tender card.
fn opens_the_tender_card(table: &TableLayout, point: (f32, f32), prompts: &[Prompt]) -> bool {
    prompts.contains(&Prompt::Tender)
        && (place_at(table, point) == Some(Place::Vault) || on_the_case_at_the_hall(table, point))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::{
        layout::builtin_table,
        scene::{CaseSpot, case_point},
    };

    #[test]
    fn a_click_on_the_vault_or_the_case_opens_the_tender_card_while_its_prompt_is_open() {
        let table = builtin_table();
        let [vault_east, vault_south] = table.place_box(Place::Vault).centre_m;
        let vault = (vault_east as f32, vault_south as f32);
        let case = case_point(&table, CaseSpot::BenchHall);
        let case = (case.x, case.z);
        let [hall_east, hall_south] = table
            .place_box(Place::BenchHall(af_home::ids::BenchId(1)))
            .centre_m;
        let elsewhere = (hall_east as f32, hall_south as f32);
        let open = [Prompt::Tender];
        assert!(opens_the_tender_card(&table, vault, &open));
        assert!(opens_the_tender_card(&table, case, &open));
        assert!(!opens_the_tender_card(&table, elsewhere, &open));
        assert!(!opens_the_tender_card(&table, vault, &[]));
        assert!(!opens_the_tender_card(&table, case, &[Prompt::Call]));
    }
}
