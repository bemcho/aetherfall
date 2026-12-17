use bevy::{input::ButtonState, prelude::*};
use gt_camera::OrbitCamera;
use gt_settings::{Dialog, DialogCursor, DialogRowNode, MenuMove, SettingsOpen, WidgetMoved};

use super::{Scratch, app, key, mouse, tap};
use crate::{
    driver::Match,
    input::Selection,
    ui_feedback::{
        UiCue, UiCueEvent,
        fixtures::{cues, release, ui_app},
    },
};

fn tick(app: &App) -> af_sim::Tick {
    app.world().resource::<Match>().sim.tick()
}

fn orbit(app: &mut App) -> gt_camera::Orbit {
    let world = app.world_mut();
    world.query::<&OrbitCamera>().single(world).unwrap().0
}

fn assert_page(app: &mut App, title: &str, rows: &[&str], lit: usize) -> Entity {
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
    assert_eq!(cursor.lit(), lit);
    root
}

fn menu(app: &mut App, lit: usize) -> Entity {
    assert_page(app, "Paused", &["Resume", "Settings", "Quit"], lit)
}

fn confirm_quit(app: &mut App, lit: usize) {
    assert_page(app, "Quit to the desktop?", &["Cancel", "Quit"], lit);
}

fn row_entity(app: &mut App, root: Entity, index: usize) -> Entity {
    let world = app.world_mut();
    world
        .query::<(Entity, &DialogRowNode)>()
        .iter(world)
        .find_map(|(entity, row)| (row.dialog == root && row.row == index).then_some(entity))
        .expect("a drawn dialog row")
}

fn assert_resumed(app: &mut App, paused_at: af_sim::Tick) {
    let world = app.world_mut();
    assert_eq!(world.query::<&Dialog>().iter(world).count(), 0);
    assert!(tick(app) > paused_at);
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
        menu(&mut app, 0);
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
    let scratch = Scratch::new("pause-opening-down");
    let mut app = ui_app(&scratch, &[], false);
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(super::FRAME));
    let paused_at = tick(&app);

    key(&mut app, KeyCode::Escape, ButtonState::Pressed);
    key(&mut app, KeyCode::ArrowDown, ButtonState::Pressed);
    app.update();

    let root = menu(&mut app, 1);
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
    tap(&mut app, KeyCode::ArrowDown);
    let root = menu(&mut app, 1);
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
        assert_eq!(menu(&mut app, 1), root);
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
    tap(&mut app, KeyCode::ArrowDown);
    let root = menu(&mut app, 1);
    tap(&mut app, KeyCode::Enter);
    assert!(app.world().contains_resource::<SettingsOpen>());
    tap(&mut app, KeyCode::ArrowDown);
    assert_eq!(tick(&app), paused_at);

    tap(&mut app, KeyCode::Escape);
    assert!(!app.world().contains_resource::<SettingsOpen>());
    assert_eq!(menu(&mut app, 1), root);
    assert_eq!(tick(&app), paused_at);

    tap(&mut app, KeyCode::ArrowUp);
    tap(&mut app, KeyCode::Enter);
    assert_resumed(&mut app, paused_at);
}

#[test]
fn down_on_the_settings_opening_frame_belongs_to_settings() {
    let scratch = Scratch::new("pause-settings-opening-down");
    let mut app = app(&scratch, &[]);
    tap(&mut app, KeyCode::Escape);
    tap(&mut app, KeyCode::ArrowDown);
    let root = menu(&mut app, 1);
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
    assert_eq!(menu(&mut app, 1), root);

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
    assert_eq!(menu(&mut app, 1), root);
}

#[test]
fn escape_on_the_settings_opening_frame_returns_to_pause() {
    let scratch = Scratch::new("pause-settings-opening-escape");
    let mut app = app(&scratch, &[]);
    tap(&mut app, KeyCode::Escape);
    tap(&mut app, KeyCode::ArrowDown);
    let root = menu(&mut app, 1);
    let paused_at = tick(&app);

    key(&mut app, KeyCode::Enter, ButtonState::Pressed);
    app.update();
    key(&mut app, KeyCode::Enter, ButtonState::Released);
    key(&mut app, KeyCode::Escape, ButtonState::Pressed);
    app.update();

    assert!(!app.world().contains_resource::<SettingsOpen>());
    assert_eq!(menu(&mut app, 1), root);
    key(&mut app, KeyCode::Escape, ButtonState::Released);
    app.update();
    assert_eq!(menu(&mut app, 1), root);
    assert_eq!(tick(&app), paused_at);
}

#[test]
fn clicking_a_pause_row_on_the_settings_opening_frame_keeps_pause_focus() {
    let scratch = Scratch::new("pause-settings-opening-click");
    let mut app = ui_app(&scratch, &[], false);
    tap(&mut app, KeyCode::Escape);
    tap(&mut app, KeyCode::ArrowDown);
    let root = menu(&mut app, 1);
    let quit = row_entity(&mut app, root, 2);

    key(&mut app, KeyCode::Enter, ButtonState::Pressed);
    app.update();
    key(&mut app, KeyCode::Enter, ButtonState::Released);
    release(&mut app, quit);

    assert!(app.world().contains_resource::<SettingsOpen>());
    assert_eq!(menu(&mut app, 1), root);
    tap(&mut app, KeyCode::Escape);
    assert_eq!(menu(&mut app, 1), root);
}

#[test]
fn quit_asks_with_cancel_focused_and_only_quits_when_confirmed() {
    let scratch = Scratch::new("pause-quit");
    let mut app = app(&scratch, &[]);
    tap(&mut app, KeyCode::Escape);
    let paused_at = tick(&app);
    tap(&mut app, KeyCode::ArrowUp);
    menu(&mut app, 2);

    for cancel in [KeyCode::Enter, KeyCode::Escape] {
        tap(&mut app, KeyCode::Enter);
        confirm_quit(&mut app, 0);
        tap(&mut app, cancel);
        menu(&mut app, 2);
        assert!(app.should_exit().is_none());
        assert_eq!(tick(&app), paused_at);
    }

    tap(&mut app, KeyCode::Enter);
    tap(&mut app, KeyCode::ArrowRight);
    confirm_quit(&mut app, 1);
    tap(&mut app, KeyCode::Enter);
    assert_eq!(app.should_exit(), Some(AppExit::Success));
    assert_eq!(tick(&app), paused_at);
}

#[test]
fn escape_on_the_quit_opening_frame_cancels_the_question() {
    let scratch = Scratch::new("pause-quit-opening-escape");
    let mut app = app(&scratch, &[]);
    tap(&mut app, KeyCode::Escape);
    tap(&mut app, KeyCode::ArrowUp);
    let paused_at = tick(&app);

    key(&mut app, KeyCode::Enter, ButtonState::Pressed);
    app.update();
    menu(&mut app, 2);
    key(&mut app, KeyCode::Enter, ButtonState::Released);
    key(&mut app, KeyCode::Escape, ButtonState::Pressed);
    app.update();
    key(&mut app, KeyCode::Escape, ButtonState::Released);
    app.update();

    menu(&mut app, 2);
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
    tap(&mut app, KeyCode::ArrowDown);
    menu(&mut app, 1);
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
        let root = menu(&mut app, 0);
        let buttons = app.world().resource::<ButtonInput<MouseButton>>();
        assert!(!buttons.just_pressed(button));
        assert!(app.world().resource::<Messages<DialogChosen>>().is_empty());
        mouse(&mut app, button, ButtonState::Released);
        app.update();
        assert_eq!(menu(&mut app, 0), root);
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
    let root = menu(&mut app, 0);
    let paused_at = tick(&app);
    let resume = row_entity(&mut app, root, 0);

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
    let root = menu(&mut app, 0);
    assert!(cues(&mut app).is_empty());
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(super::FRAME));

    for (arrow, lit) in [(KeyCode::ArrowDown, 1), (KeyCode::ArrowUp, 0)] {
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
    let old = menu(&mut app, 0);

    key(&mut app, KeyCode::Enter, ButtonState::Pressed);
    app.update();
    assert_eq!(menu(&mut app, 0), old);
    assert_eq!(tick(&app), paused_at);
    key(&mut app, KeyCode::Enter, ButtonState::Released);
    key(&mut app, KeyCode::Escape, ButtonState::Pressed);
    app.update();
    let reopened = menu(&mut app, 0);
    assert_ne!(reopened, old);
    key(&mut app, KeyCode::Escape, ButtonState::Released);
    app.update();
    assert_eq!(menu(&mut app, 0), reopened);
    assert_eq!(tick(&app), paused_at);
    tap(&mut app, KeyCode::Enter);
    assert_resumed(&mut app, paused_at);
}
