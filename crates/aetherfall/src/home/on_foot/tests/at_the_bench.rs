//! F8 on foot: the pointer is for the Science Bench while the player sees it, and the walk goes on
//! when they do not.

use super::*;
use crate::home::ui_toggle::fixtures::{
    Showing, hide, minimize, press_the_chip_of, restore, showing,
};

const BENCH: &str = "science_bench";

/// Something the player does to the window.
type PlayerAct = fn(&mut App);

fn walker_in_the_square(scratch: &Scratch) -> (App, Entity) {
    let (mut app, window) = trial(scratch);
    begin(&mut app);
    assert!(is_locked(&app, window));
    (app, window)
}

fn is_locked(app: &App, window: Entity) -> bool {
    let cursor = app.world().get::<CursorOptions>(window).unwrap();
    let locked = cursor.grab_mode == CursorGrabMode::Locked;
    assert_eq!(cursor.visible, !locked, "a held pointer is never shown");
    locked
}

#[test]
fn f8_frees_the_pointer_and_closing_the_window_takes_it_back() {
    let scratch = Scratch::new("foot-bench-pointer");
    let (mut app, window) = walker_in_the_square(&scratch);
    for close_with in [KeyCode::F8, KeyCode::Escape] {
        tap(&mut app, KeyCode::F8);
        app.update();
        assert_eq!(showing(&mut app, BENCH), Showing::InFull);
        assert!(!is_locked(&app, window));

        tap(&mut app, close_with);
        app.update();
        assert!(is_locked(&app, window), "{close_with:?}");
        assert!(app.world().contains_resource::<OnFoot>());
    }
}

#[test]
fn a_window_out_of_view_leaves_the_pointer_to_the_walk() {
    let scratch = Scratch::new("foot-bench-out-of-view");
    let (mut app, window) = walker_in_the_square(&scratch);
    tap(&mut app, KeyCode::F8);
    app.update();
    let out_and_back: [(&str, PlayerAct, PlayerAct); 3] = [
        (
            "F1",
            |app| tap(app, KeyCode::F1),
            |app| tap(app, KeyCode::F1),
        ),
        (
            "Minimize",
            |app| minimize(app, BENCH),
            |app| restore(app, BENCH),
        ),
        (
            "Hide",
            |app| hide(app, BENCH),
            |app| press_the_chip_of(app, BENCH),
        ),
    ];
    for (name, out_of_view, back) in out_and_back {
        out_of_view(&mut app);
        app.update();
        assert!(is_locked(&app, window), "{name}");
        back(&mut app);
        app.update();
        assert!(!is_locked(&app, window), "{name} back");
    }
}

#[test]
fn the_month_takes_the_pointer_as_the_bench_does() {
    let scratch = Scratch::new("foot-month-pointer");
    let (mut app, window) = walker_in_the_square(&scratch);
    tap(&mut app, KeyCode::KeyM);
    app.update();
    assert_eq!(showing(&mut app, "month"), Showing::InFull);
    assert!(!is_locked(&app, window));

    let at = feet(&app);
    key(&mut app, KeyCode::KeyW, Pressed);
    updates(&mut app, 5);
    assert_eq!(feet(&app), at);
    key(&mut app, KeyCode::KeyW, Released);

    tap(&mut app, KeyCode::KeyM);
    app.update();
    assert!(is_locked(&app, window));
}

#[test]
fn other_windows_leave_the_pointer_to_the_walk_as_before() {
    let scratch = Scratch::new("foot-bench-others");
    let (mut app, window) = walker_in_the_square(&scratch);
    tap(&mut app, KeyCode::F7);
    app.update();
    assert!(is_locked(&app, window));
}

#[test]
fn keys_and_mouse_at_the_bench_move_nobody_and_order_nothing() {
    let scratch = Scratch::new("foot-bench-input");
    let (mut app, _) = walker_in_the_square(&scratch);
    tap(&mut app, KeyCode::F8);
    app.update();
    let speed = app.world().resource::<HomeGame>().speed;
    let ledger = app.world().resource::<HomeGame>().sim.state_hash();
    let (at, looks) = (feet(&app), view(&mut app).0.yaw);

    key(&mut app, KeyCode::KeyW, Pressed);
    key(&mut app, KeyCode::Space, Pressed);
    app.world_mut().write_message(MouseMotion {
        delta: Vec2::X * 300.,
    });
    updates(&mut app, 5);
    assert_eq!(feet(&app), at);
    assert_eq!(view(&mut app).0.yaw, looks);
    let game = app.world().resource::<HomeGame>();
    assert_eq!((game.speed, game.sim.state_hash()), (speed, ledger));
    assert!(game.outbox.is_empty());

    // The held W leads on once the window is closed, and the old press of Space jumps no more.
    tap(&mut app, KeyCode::F8);
    updates(&mut app, 5);
    assert!(feet(&app).z < at.z);
    assert!(!is_in_the_air(&app));
}

#[test]
fn a_run_ends_by_itself_at_the_bench() {
    let scratch = Scratch::new("foot-bench-run");
    let (mut app, _) = walker_in_the_square(&scratch);
    for code in [KeyCode::ShiftLeft, KeyCode::KeyW] {
        key(&mut app, code, Pressed);
    }
    updates(&mut app, 10);
    assert!(speed_m_s(&app) > 4.);
    tap(&mut app, KeyCode::F8);
    updates(&mut app, 40);
    assert_eq!(speed_m_s(&app), 0.);
}

#[test]
fn a_jump_lands_while_the_window_is_open() {
    let scratch = Scratch::new("foot-bench-jump");
    let (mut app, window) = walker_in_the_square(&scratch);
    let ground = feet(&app).y;
    tap(&mut app, KeyCode::Space);
    assert!(is_in_the_air(&app));
    tap(&mut app, KeyCode::F8);
    assert!(is_in_the_air(&app), "F8 came in mid-air");

    highest_until_landed(&mut app);

    assert_eq!(showing(&mut app, BENCH), Showing::InFull);
    assert!(!is_locked(&app, window));
    assert!((feet(&app).y - ground).abs() < 0.01);
}
