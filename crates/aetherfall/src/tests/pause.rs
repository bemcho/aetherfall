use bevy::{input::ButtonState, prelude::*};
use gt_camera::OrbitCamera;
use gt_settings::{Dialog, DialogCursor, DialogRowNode, SettingsOpen};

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
    assert_eq!(orbit(&mut app), start);

    mouse(&mut app, MouseButton::Left, ButtonState::Pressed);
    tap(&mut app, KeyCode::KeyS);
    assert_eq!(app.world().resource::<Selection>().0, [squad]);
    assert!(app.world().resource::<Match>().outbox.is_empty());
}

#[test]
fn a_mouse_click_can_resume_the_match() {
    let scratch = Scratch::new("pause-click");
    let mut app = ui_app(&scratch, &[], false);
    tap(&mut app, KeyCode::Escape);
    let root = menu(&mut app, 0);
    let paused_at = tick(&app);
    let world = app.world_mut();
    let resume = world
        .query::<(Entity, &DialogRowNode)>()
        .iter(world)
        .find_map(|(entity, row)| (row.dialog == root && row.row == 0).then_some(entity))
        .expect("the Resume row");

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
