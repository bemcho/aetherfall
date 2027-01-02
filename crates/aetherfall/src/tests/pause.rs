use bevy::{input::ButtonState, prelude::*};
use gt_camera::OrbitCamera;
use gt_settings::{Dialog, DialogCursor, DialogRowNode, MenuMove, SettingsOpen, WidgetMoved};

use super::{Scratch, app, key, mouse, tap};
use crate::{
    driver::Match,
    home::live_home_app,
    input::Selection,
    ui_feedback::{
        UiCue, UiCueEvent,
        fixtures::{cues, release, ui_app},
    },
    ui_theme::fixtures::{light_quit, light_settings},
};

const MENU_ROWS: [&str; 6] = [
    "Resume",
    "Save game",
    "Load game",
    "Credits",
    "Settings",
    "Quit",
];

fn tick(app: &App) -> af_sim::Tick {
    app.world().resource::<Match>().sim.tick()
}

fn orbit(app: &mut App) -> gt_camera::Orbit {
    let world = app.world_mut();
    world.query::<&OrbitCamera>().single(world).unwrap().0
}

fn assert_page(app: &mut App, title: &str, rows: &[&str], lit: &str) -> Entity {
    let world = app.world_mut();
    let (root, dialog, cursor) = world
        .query::<(Entity, &Dialog, &DialogCursor)>()
        .single(world)
        .expect("one dialog");
    assert_eq!(dialog.title, title);
    assert!(
        dialog
            .rows
            .iter()
            .map(|row| row.name.as_str())
            .eq(rows.iter().copied())
    );
    assert_eq!(rows[cursor.lit()], lit);
    root
}

fn menu(app: &mut App, lit: &str) -> Entity {
    assert_page(app, "Paused", &MENU_ROWS, lit)
}

fn confirm_quit(app: &mut App, lit: &str) {
    assert_page(app, "Quit to the desktop?", &["Cancel", "Quit"], lit);
}

fn row_entity(app: &mut App, root: Entity, name: &str) -> Entity {
    let world = app.world_mut();
    let rows = &world.get::<Dialog>(root).expect("a dialog").rows;
    let index = rows.iter().position(|row| row.name == name);
    world
        .query::<(Entity, &DialogRowNode)>()
        .iter(world)
        .find_map(|(entity, row)| (row.dialog == root && Some(row.row) == index).then_some(entity))
        .expect("a drawn dialog row")
}

fn assert_resumed(app: &mut App, paused_at: af_sim::Tick) {
    let world = app.world_mut();
    assert_eq!(world.query::<&Dialog>().iter(world).count(), 0);
    assert!(tick(app) > paused_at);
}

/// The rows of the Pause menu, opened with Escape, and whether each is on.
fn opened_rows(app: &mut App) -> Vec<(String, bool)> {
    tap(app, KeyCode::Escape);
    let root = menu(app, "Resume");
    let rows = &app.world().get::<Dialog>(root).unwrap().rows;
    rows.iter()
        .map(|row| (row.name.clone(), row.enabled))
        .collect()
}

#[test]
fn the_six_rows_keep_their_order_and_a_battle_turns_the_saves_off() {
    let scratch = Scratch::new("pause-rows");
    let rows = |saves_on: bool| {
        [true, saves_on, saves_on, true, true, true]
            .into_iter()
            .zip(MENU_ROWS)
            .map(|(on, name)| (name.to_owned(), on))
            .collect::<Vec<_>>()
    };
    let mut home = live_home_app(&scratch, |_| {});
    assert_eq!(opened_rows(&mut home), rows(true));
    let mut battle = app(&scratch, &[]);
    assert_eq!(opened_rows(&mut battle), rows(false));
}

#[test]
fn escape_holds_the_sim_and_either_resume_key_restarts_it() {
    let scratch = Scratch::new("pause-resume");
    let mut app = app(&scratch, &[]);

    for close in [KeyCode::Enter, KeyCode::Escape] {
        let paused_at = tick(&app);
        key(&mut app, KeyCode::Escape, ButtonState::Pressed);
        app.update();
        assert_eq!(tick(&app), paused_at);
        key(&mut app, KeyCode::Escape, ButtonState::Released);
        app.update();
        menu(&mut app, "Resume");
        assert!(!app.world().contains_resource::<SettingsOpen>());
        assert_eq!(tick(&app), paused_at);

        tap(&mut app, close);
        assert_resumed(&mut app, paused_at);
    }
}

#[test]
fn opening_and_resuming_in_one_update_holds_only_that_frame() {
    let scratch = Scratch::new("pause-immediate-resume");
    let mut app = app(&scratch, &[]);
    let paused_at = tick(&app);
    key(&mut app, KeyCode::Escape, ButtonState::Pressed);
    key(&mut app, KeyCode::Enter, ButtonState::Pressed);
    app.update();
    assert_eq!(tick(&app), paused_at);
    key(&mut app, KeyCode::Escape, ButtonState::Released);
    key(&mut app, KeyCode::Enter, ButtonState::Released);
    app.update();
    assert_resumed(&mut app, paused_at);
}

#[test]
fn opening_pause_consumes_only_its_shortcut() {
    let scratch = Scratch::new("pause-opening-up");
    let mut app = ui_app(&scratch, &[], false);
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(super::FRAME));
    let paused_at = tick(&app);

    key(&mut app, KeyCode::Escape, ButtonState::Pressed);
    key(&mut app, KeyCode::ArrowUp, ButtonState::Pressed);
    app.update();

    let root = menu(&mut app, "Quit");
    assert_eq!(tick(&app), paused_at);
    app.update();
    assert_eq!(
        cues(&mut app),
        [UiCueEvent {
            cue: UiCue::Focus,
            element: root
        }]
    );
}

#[test]
fn settings_keeps_opening_tab_before_the_next_frames_down() {
    let scratch = Scratch::new("pause-settings-tab-down");
    let mut app = app(&scratch, &[]);
    tap(&mut app, KeyCode::Escape);
    light_settings(&mut app);
    let root = menu(&mut app, "Settings");
    key(&mut app, KeyCode::Enter, ButtonState::Pressed);
    app.update();
    key(&mut app, KeyCode::Enter, ButtonState::Released);

    let mut moves = app
        .world()
        .resource::<Messages<WidgetMoved>>()
        .get_cursor_current();
    let mut order = Vec::new();
    for press in [Some(KeyCode::Tab), Some(KeyCode::ArrowDown), None] {
        if let Some(code) = press {
            key(&mut app, code, ButtonState::Pressed);
        }
        app.update();
        assert!(app.world().contains_resource::<SettingsOpen>());
        assert_eq!(menu(&mut app, "Settings"), root);
        for movement in moves.read(app.world().resource::<Messages<WidgetMoved>>()) {
            assert_ne!(movement.widget, root);
            order.push(movement.kind);
        }
        if let Some(code) = press {
            key(&mut app, code, ButtonState::Released);
        }
    }
    assert_eq!(order, [MenuMove::Tab, MenuMove::Step]);
}

#[test]
fn settings_returns_to_the_menu_without_resuming_the_match() {
    let scratch = Scratch::new("pause-settings");
    let mut app = app(&scratch, &[]);
    tap(&mut app, KeyCode::Escape);
    let paused_at = tick(&app);
    light_settings(&mut app);
    let root = menu(&mut app, "Settings");
    tap(&mut app, KeyCode::Enter);
    assert!(app.world().contains_resource::<SettingsOpen>());
    tap(&mut app, KeyCode::ArrowDown);
    assert_eq!(tick(&app), paused_at);

    tap(&mut app, KeyCode::Escape);
    assert!(!app.world().contains_resource::<SettingsOpen>());
    assert_eq!(menu(&mut app, "Settings"), root);
    assert_eq!(tick(&app), paused_at);

    // Past Quit, the last row, the light comes round to the first.
    tap(&mut app, KeyCode::ArrowDown);
    tap(&mut app, KeyCode::ArrowDown);
    menu(&mut app, "Resume");
    tap(&mut app, KeyCode::Enter);
    assert_resumed(&mut app, paused_at);
}

#[test]
fn down_on_the_settings_opening_frame_belongs_to_settings() {
    let scratch = Scratch::new("pause-settings-opening-down");
    let mut app = app(&scratch, &[]);
    tap(&mut app, KeyCode::Escape);
    light_settings(&mut app);
    let root = menu(&mut app, "Settings");
    let mut moves = app
        .world()
        .resource::<Messages<WidgetMoved>>()
        .get_cursor_current();

    key(&mut app, KeyCode::Enter, ButtonState::Pressed);
    app.update();
    assert!(!app.world().contains_resource::<SettingsOpen>());
    key(&mut app, KeyCode::Enter, ButtonState::Released);
    key(&mut app, KeyCode::ArrowDown, ButtonState::Pressed);
    app.update();
    assert!(app.world().contains_resource::<SettingsOpen>());
    assert_eq!(menu(&mut app, "Settings"), root);

    key(&mut app, KeyCode::ArrowDown, ButtonState::Released);
    app.update();
    let steps: Vec<_> = moves
        .read(app.world().resource::<Messages<WidgetMoved>>())
        .filter(|movement| movement.kind == MenuMove::Step)
        .copied()
        .collect();
    assert_eq!(steps.len(), 1);
    assert_ne!(steps[0].widget, root);
    tap(&mut app, KeyCode::Escape);
    assert_eq!(menu(&mut app, "Settings"), root);
}

#[test]
fn escape_on_the_settings_opening_frame_returns_to_pause() {
    let scratch = Scratch::new("pause-settings-opening-escape");
    let mut app = app(&scratch, &[]);
    tap(&mut app, KeyCode::Escape);
    light_settings(&mut app);
    let root = menu(&mut app, "Settings");
    let paused_at = tick(&app);

    key(&mut app, KeyCode::Enter, ButtonState::Pressed);
    app.update();
    key(&mut app, KeyCode::Enter, ButtonState::Released);
    key(&mut app, KeyCode::Escape, ButtonState::Pressed);
    app.update();

    assert!(!app.world().contains_resource::<SettingsOpen>());
    assert_eq!(menu(&mut app, "Settings"), root);
    key(&mut app, KeyCode::Escape, ButtonState::Released);
    app.update();
    assert_eq!(menu(&mut app, "Settings"), root);
    assert_eq!(tick(&app), paused_at);
}

#[test]
fn clicking_a_pause_row_on_the_settings_opening_frame_keeps_pause_focus() {
    let scratch = Scratch::new("pause-settings-opening-click");
    let mut app = ui_app(&scratch, &[], false);
    tap(&mut app, KeyCode::Escape);
    light_settings(&mut app);
    let root = menu(&mut app, "Settings");
    let quit = row_entity(&mut app, root, "Quit");

    key(&mut app, KeyCode::Enter, ButtonState::Pressed);
    app.update();
    key(&mut app, KeyCode::Enter, ButtonState::Released);
    release(&mut app, quit);

    assert!(app.world().contains_resource::<SettingsOpen>());
    assert_eq!(menu(&mut app, "Settings"), root);
    tap(&mut app, KeyCode::Escape);
    assert_eq!(menu(&mut app, "Settings"), root);
}

#[test]
fn quit_asks_with_cancel_focused_and_only_quits_when_confirmed() {
    let scratch = Scratch::new("pause-quit");
    let mut app = app(&scratch, &[]);
    tap(&mut app, KeyCode::Escape);
    let paused_at = tick(&app);
    light_quit(&mut app);
    menu(&mut app, "Quit");

    for cancel in [KeyCode::Enter, KeyCode::Escape] {
        tap(&mut app, KeyCode::Enter);
        confirm_quit(&mut app, "Cancel");
        tap(&mut app, cancel);
        menu(&mut app, "Quit");
        assert!(app.should_exit().is_none());
        assert_eq!(tick(&app), paused_at);
    }

    tap(&mut app, KeyCode::Enter);
    tap(&mut app, KeyCode::ArrowRight);
    confirm_quit(&mut app, "Quit");
    tap(&mut app, KeyCode::Enter);
    assert_eq!(app.should_exit(), Some(AppExit::Success));
    assert_eq!(tick(&app), paused_at);
}

#[test]
fn escape_on_the_quit_opening_frame_cancels_the_question() {
    let scratch = Scratch::new("pause-quit-opening-escape");
    let mut app = app(&scratch, &[]);
    tap(&mut app, KeyCode::Escape);
    light_quit(&mut app);
    let paused_at = tick(&app);

    key(&mut app, KeyCode::Enter, ButtonState::Pressed);
    app.update();
    menu(&mut app, "Quit");
    key(&mut app, KeyCode::Enter, ButtonState::Released);
    key(&mut app, KeyCode::Escape, ButtonState::Pressed);
    app.update();
    key(&mut app, KeyCode::Escape, ButtonState::Released);
    app.update();

    menu(&mut app, "Quit");
    assert_eq!(tick(&app), paused_at);
    assert!(app.should_exit().is_none());
}

#[test]
fn the_menu_owns_the_arrows_and_holds_match_input() {
    let scratch = Scratch::new("pause-match-input");
    let mut app = app(&scratch, &["--scenario", super::SKELETON_SCENARIO]);
    let squad = app
        .world()
        .resource::<Match>()
        .sim
        .squads()
        .next()
        .unwrap()
        .id;
    app.world_mut().resource_mut::<Selection>().0.push(squad);
    let start = orbit(&mut app);

    tap(&mut app, KeyCode::Escape);
    light_quit(&mut app);
    menu(&mut app, "Quit");
    tap(&mut app, KeyCode::ArrowRight);
    super::shift_right_drag(&mut app, Vec2::new(100.0, 100.0));
    assert_eq!(orbit(&mut app), start);

    mouse(&mut app, MouseButton::Left, ButtonState::Pressed);
    tap(&mut app, KeyCode::KeyS);
    assert_eq!(app.world().resource::<Selection>().0, [squad]);
    assert!(app.world().resource::<Match>().outbox.is_empty());
}

#[test]
fn mouse_pause_consumes_the_press_before_dialog_or_squad_input() {
    use gt_settings::{Binding, DialogChosen, Rebind};

    // Left would select the squad, right would order it across the deck.
    for (button, local, selected) in [
        (MouseButton::Left, [0.0, 0.0], vec![]),
        (MouseButton::Right, [69.0, -0.5], vec![af_sim::SquadId(1)]),
    ] {
        let scratch = Scratch::new("pause-mouse-binding");
        let mut app = app(&scratch, &["--scenario", super::SKELETON_SCENARIO]);
        app.world_mut().write_message(Rebind {
            action: crate::Action::Pause,
            binding: Binding::Mouse(button),
        });
        app.update();

        app.world_mut().resource_mut::<Selection>().0 = selected.clone();
        app.insert_resource(crate::input::Pointer {
            screen: Some(Vec2::splat(100.0)),
            deck: Some(crate::pick::DeckHit {
                island: af_sim::IslandId(0),
                local,
                distance: 540.0,
            }),
        });
        let paused_at = tick(&app);
        mouse(&mut app, button, ButtonState::Pressed);
        app.update();
        let root = menu(&mut app, "Resume");
        let buttons = app.world().resource::<ButtonInput<MouseButton>>();
        assert!(!buttons.just_pressed(button));
        assert!(app.world().resource::<Messages<DialogChosen>>().is_empty());
        mouse(&mut app, button, ButtonState::Released);
        app.update();
        assert_eq!(menu(&mut app, "Resume"), root);
        assert!(!app.world().contains_resource::<SettingsOpen>());
        assert_eq!(tick(&app), paused_at);
        assert_eq!(app.world().resource::<Selection>().0, selected);
        assert!(app.world().resource::<Match>().outbox.is_empty());
    }
}

#[test]
fn a_mouse_click_can_resume_the_match() {
    let scratch = Scratch::new("pause-click");
    let mut app = ui_app(&scratch, &[], false);
    tap(&mut app, KeyCode::Escape);
    let root = menu(&mut app, "Resume");
    let paused_at = tick(&app);
    let resume = row_entity(&mut app, root, "Resume");

    release(&mut app, resume);
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(super::FRAME));
    app.update();
    assert_resumed(&mut app, paused_at);
}

#[test]
fn each_cursor_move_uses_the_cue_path_once() {
    let scratch = Scratch::new("pause-cues");
    let mut app = ui_app(&scratch, &[], false);
    tap(&mut app, KeyCode::Escape);
    let root = menu(&mut app, "Resume");
    assert!(cues(&mut app).is_empty());
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(super::FRAME));

    let down = [
        "Save game",
        "Load game",
        "Credits",
        "Settings",
        "Quit",
        "Resume",
    ];
    let up = [
        "Quit",
        "Settings",
        "Credits",
        "Load game",
        "Save game",
        "Resume",
    ];
    let moves = down
        .map(|lit| (KeyCode::ArrowDown, lit))
        .into_iter()
        .chain(up.map(|lit| (KeyCode::ArrowUp, lit)));
    for (arrow, lit) in moves {
        tap(&mut app, arrow);
        menu(&mut app, lit);
        assert_eq!(
            cues(&mut app),
            [UiCueEvent {
                cue: UiCue::Focus,
                element: root
            }]
        );
    }
}

#[test]
fn fresh_escape_after_resume_reopens_pause_before_the_fixed_loop() {
    let scratch = Scratch::new("pause-resume-escape");
    let mut app = app(&scratch, &[]);
    tap(&mut app, KeyCode::Escape);
    let paused_at = tick(&app);
    let old = menu(&mut app, "Resume");

    key(&mut app, KeyCode::Enter, ButtonState::Pressed);
    app.update();
    assert_eq!(menu(&mut app, "Resume"), old);
    assert_eq!(tick(&app), paused_at);
    key(&mut app, KeyCode::Enter, ButtonState::Released);
    key(&mut app, KeyCode::Escape, ButtonState::Pressed);
    app.update();
    let reopened = menu(&mut app, "Resume");
    assert_ne!(reopened, old);
    key(&mut app, KeyCode::Escape, ButtonState::Released);
    app.update();
    assert_eq!(menu(&mut app, "Resume"), reopened);
    assert_eq!(tick(&app), paused_at);
    tap(&mut app, KeyCode::Enter);
    assert_resumed(&mut app, paused_at);
}

#[test]
fn credits_list_every_recording_and_go_back_to_pause() {
    let scratch = Scratch::new("pause-sound-credits");
    let mut app = app(&scratch, &[]);
    tap(&mut app, KeyCode::Escape);
    light_settings(&mut app);
    tap(&mut app, KeyCode::ArrowUp);
    let menu_root = menu(&mut app, "Credits");
    tap(&mut app, KeyCode::Enter);
    let world = app.world_mut();
    let (window, credits) = world
        .query::<(Entity, &Dialog)>()
        .iter(world)
        .find(|(_, dialog)| dialog.title == "Credits")
        .expect("credits over Pause");
    assert_eq!(credits.rows.len(), 48);
    assert!(credits.rows[20].detail.contains("Ian Mason"));
    assert!(credits.rows[21].detail.contains("Fission9"));
    assert!(credits.rows[27].detail.contains("D-Ryro"));
    assert!(credits.rows[27].detail.contains("CC BY 4.0"));
    assert!(credits.rows[30].detail.contains("OpenAI Sound"));
    assert!(credits.rows[31].detail.contains("AardsReal"));
    assert!(credits.rows[47].detail.contains("suonidigenova"));
    assert!(credits.rows[0].detail.contains("W. J. Reynolds"));
    assert!(credits.rows[0].detail.contains("CC BY 4.0"));
    tap(&mut app, KeyCode::ArrowDown);
    tap(&mut app, KeyCode::Enter);
    assert!(
        app.world()
            .get::<Dialog>(window)
            .unwrap()
            .hint
            .contains("824430")
    );
    tap(&mut app, KeyCode::Escape);
    assert_eq!(menu(&mut app, "Credits"), menu_root);
}

#[test]
fn the_mouse_can_open_the_credits_and_go_back() {
    let scratch = Scratch::new("pause-sound-credits-mouse");
    let mut app = ui_app(&scratch, &[], false);
    tap(&mut app, KeyCode::Escape);
    let root = menu(&mut app, "Resume");
    let sound = row_entity(&mut app, root, "Credits");
    release(&mut app, sound);
    let world = app.world_mut();
    let back = world
        .query_filtered::<Entity, With<gt_settings::DialogBack>>()
        .single(world)
        .expect("Back above the pause menu");
    release(&mut app, back);
    let world = app.world_mut();
    assert_eq!(
        world
            .query_filtered::<Entity, With<Dialog>>()
            .single(world)
            .unwrap(),
        root
    );
}
