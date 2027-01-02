use bevy::ecs::system::ScheduleSystem;
use bevy::input::ButtonState::{Pressed, Released};
use bevy::input::mouse::MouseMotion;
use bevy::tasks::AsyncComputeTaskPool;
use bevy::ui_widgets::ButtonPlugin;
use gt_collision::SolidMesh;
use gt_settings::{Binding, Bindings, Dialog, Rebind, SettingsOpen};

use super::{solid::Square, walker::Posture, *};
use crate::{
    Action,
    home::{
        cover_map::CoverMap,
        driver::{ChosenMonth, HomeGame, HomeSpeed},
        ground::StreetGrid,
        hud::{ClockButtons, ClockPanel, DateText, NoticeRow},
        hud_alerts::AlertButton,
        input::{ShelfTool, test_view},
        live_home_app, live_home_app_with,
        news_panel::{NewsButton, NewsSwitchButton},
        reach_tick,
        tests::stand_the_clock_at,
        walkers::{WalkClock, life},
        watch::WatchView,
    },
    tests::{Scratch, key, mouse, tap},
    time_buttons::TimeButton,
    widgets::ui_fixtures::{
        SCREEN, add_ui_layout, load_theme_fonts, open_the_screen, rect_on_screen, resize_view,
    },
};

mod at_the_bench;
pub(super) mod climb;
mod in_the_city;
mod looking_out;
mod next_step;
mod people;

#[test]
fn the_walk_takes_the_named_place_then_the_citys_then_the_data_folders() {
    let scratch = Scratch::new("walk-places");
    let with_city = scratch.0.join("square.solid");
    let [named, in_data] = ["named", "in-data"].map(PathBuf::from);
    let place = |named| first_place(named, Some(with_city.clone()), Some(in_data.clone()));
    assert_eq!(place(None), Some(in_data.clone()), "the city has none");
    std::fs::write(&with_city, b"paving").unwrap();
    assert_eq!(place(None), Some(with_city.clone()));
    assert_eq!(place(Some(named.clone())), Some(named));
}

fn trial(scratch: &Scratch) -> (App, Entity) {
    trial_with(scratch, |_| {})
}

/// Nobody else is out: the old Table's people walk past the place under the pointer.
fn trial_with(scratch: &Scratch, prepare: impl FnOnce(&mut App)) -> (App, Entity) {
    let mut app = live_home_app(scratch, prepare);
    stand_the_clock_at(&mut app, 2);
    take_everybody_away(&mut app);
    let window = test_view(&mut app);
    let world = app.world_mut();
    let y = world
        .resource::<HomeLook>()
        .table
        .ground_height_m([3., 100.]);
    let at = Vec3::new(3., y, 100.);
    let (camera, eye) = world
        .query_filtered::<(&Camera, &GlobalTransform), With<OrbitCamera>>()
        .single(world)
        .unwrap();
    let point = camera.world_to_viewport(eye, at).unwrap();
    let mut win = world.get_mut::<Window>(window).unwrap();
    win.focused = true;
    win.set_cursor_position(Some(point));
    world.insert_resource(Stone::Square(Square::flat(at)));
    (app, window)
}

fn take_everybody_away(app: &mut App) {
    let world = app.world_mut();
    let everybody: Vec<Entity> = world
        .query_filtered::<Entity, With<life::Walker>>()
        .iter(world)
        .collect();
    for one in everybody {
        world.despawn(one);
    }
}

fn begin(app: &mut App) -> Entity {
    tap(app, KeyCode::KeyG);
    mouse(app, MouseButton::Left, Pressed);
    app.update();
    let figure = app.world().resource::<OnFoot>().figure;
    mouse(app, MouseButton::Left, Released);
    app.update();
    figure
}

fn view(app: &mut App) -> (Orbit, Transform) {
    let world = app.world_mut();
    let (camera, position) = world
        .query::<(&OrbitCamera, &Transform)>()
        .single(world)
        .unwrap();
    (camera.0, *position)
}

fn feet(app: &App) -> Vec3 {
    app.world().resource::<OnFoot>().walker.feet
}

fn walk_buttons(app: &mut App) -> usize {
    let world = app.world_mut();
    world.query::<&WalkButton>().iter(world).count()
}

#[test]
fn live_home_without_a_flag_has_the_button_and_nothing_of_a_walk() {
    let scratch = Scratch::new("foot-unasked");
    let mut app = live_home_app(&scratch, |_| {});
    stand_the_clock_at(&mut app, 2);
    app.update();
    assert_eq!(walk_buttons(&mut app), 1);
    let world = app.world();
    assert!(!world.contains_resource::<Stone>());
    assert!(!world.contains_resource::<OnFoot>(), "no figure");
    let trial = world.resource::<Trial>();
    assert!(trial.loading.is_none() && trial.mark.is_none());
}

/// Whether the frame's systems can still be put in an order after `system` has joined them.
fn has_an_order_with<M>(
    app: &mut App,
    system: impl IntoScheduleConfigs<ScheduleSystem, M>,
) -> bool {
    app.add_systems(Update, system)
        .world_mut()
        .schedule_scope(Update, |world, frame| frame.initialize(world).is_ok())
}

#[test]
fn the_walk_button_never_runs_before_the_row_that_it_stands_in() {
    fn row_first() {}
    fn button_first() {}
    let scratch = Scratch::new("foot-button-order");
    let mut app = live_home_app(&scratch, |_| {});
    assert!(has_an_order_with(
        &mut app,
        row_first
            .after(add_buttons_beside_the_date)
            .before(add_button)
    ));
    assert!(!has_an_order_with(
        &mut app,
        button_first
            .after(add_button)
            .before(add_buttons_beside_the_date)
    ));
}

#[test]
fn the_walk_button_comes_in_the_same_frame_as_its_row() {
    #[derive(Resource, Default)]
    struct RowsWithoutIt(usize);
    fn count(
        rows: Query<Entity, With<ClockButtonRow>>,
        buttons: Query<&ChildOf, With<WalkButton>>,
        mut missing: ResMut<RowsWithoutIt>,
    ) {
        missing.0 += rows
            .iter()
            .filter(|&row| buttons.iter().all(|button| button.parent() != row))
            .count();
    }
    let scratch = Scratch::new("foot-button-frame");
    let mut app = live_home_app(&scratch, |app| {
        app.init_resource::<RowsWithoutIt>()
            .add_systems(Last, count);
    });
    stand_the_clock_at(&mut app, 2);
    let world = app.world_mut();
    let row = world
        .query_filtered::<Entity, With<ClockButtonRow>>()
        .single(world)
        .unwrap();
    let panel = world.get::<ChildOf>(row).unwrap().parent();
    world.despawn(row);
    // The panel appears again, as it does after a load.
    world
        .entity_mut(panel)
        .remove::<ClockPanel>()
        .insert(ClockPanel);
    app.update();
    assert_eq!(walk_buttons(&mut app), 1);
    assert_eq!(app.world().resource::<RowsWithoutIt>().0, 0);
}

#[test]
fn a_start_that_is_paused_or_has_a_battle_flag_has_no_button_and_no_walk() {
    for flags in [&["--paused-start"][..], &["--speed", "2"]] {
        let scratch = Scratch::new("foot-refused-start");
        let mut app = live_home_app_with(&scratch, flags, |_| {});
        stand_the_clock_at(&mut app, 2);
        tap(&mut app, KeyCode::KeyG);
        assert_eq!(walk_buttons(&mut app), 0, "{flags:?}");
        assert!(!app.world().contains_resource::<Trial>(), "{flags:?}");
    }
}

fn launch(words: &str) -> crate::args::Flags {
    let args: Vec<String> = words.split_whitespace().map(str::to_owned).collect();
    crate::args::parse(&args).unwrap()
}

#[test]
fn walking_is_offered_in_live_home_as_the_player_plays_it_and_nowhere_else() {
    for words in [
        "",
        "--home",
        "--continue",
        "--new",
        "--home-save s.ron",
        "--home --data d",
        "--agent-playtest",
    ] {
        assert!(launch(words).offers_walk(), "{words}");
    }
    for words in [
        "--rock-city",
        "--mock-board 1",
        "--home-replay r.log",
        "--bot",
        "--paused-start",
        "--skip-menu",
        "--scenario a.ron",
        "--replay r.log",
        "--trace-frames f.csv",
        "--speed 2",
        "--home --seat east",
    ] {
        assert!(!launch(words).offers_walk(), "{words}");
    }
}

#[test]
fn the_walk_trial_flag_is_accepted_and_changes_nothing() {
    for words in [
        "",
        "--rock-city",
        "--mock-board 1",
        "--home-replay r.log",
        "--bot",
        "--paused-start",
        "--skip-menu",
        "--speed 2",
        "--trace-frames f.csv",
    ] {
        let mut with_it = launch(&format!("--walk-trial {words}"));
        assert!(with_it.walk_trial);
        with_it.walk_trial = false;
        assert_eq!(with_it, launch(words), "{words}");
    }
}

#[test]
fn a_click_on_paving_starts_and_g_ends_where_the_view_was() {
    let scratch = Scratch::new("foot-start");
    let (mut app, win) = trial(&scratch);
    let saved = view(&mut app);
    let figure = begin(&mut app);
    assert!(feet(&app).xz().distance(Vec2::new(3., 100.)) < 0.25);
    assert!(!app.world().get::<CursorOptions>(win).unwrap().visible);
    assert_ne!(saved.0, view(&mut app).0);
    tap(&mut app, KeyCode::KeyG);
    assert_eq!(view(&mut app).0, saved.0);
    assert!(app.world().get_entity(figure).is_err());
    assert!(app.world().get::<CursorOptions>(win).unwrap().visible);
}

#[test]
fn w_moves_the_figure_and_the_camera_in_the_same_update() {
    let scratch = Scratch::new("foot-w");
    let (mut app, _) = trial(&scratch);
    let figure = begin(&mut app);
    let before = feet(&app);
    let camera = view(&mut app).1;
    key(&mut app, KeyCode::KeyW, Pressed);
    app.update();
    let delta = feet(&app) - before;
    assert!((delta.z + 0.21).abs() < 0.001);
    assert_eq!(
        app.world().get::<Transform>(figure).unwrap().translation,
        feet(&app)
    );
    assert!((view(&mut app).1.translation - camera.translation).distance(delta) < 0.001);
}

fn speed_m_s(app: &App) -> f32 {
    app.world()
        .resource::<OnFoot>()
        .walker
        .velocity_m_s
        .length()
}

#[test]
fn either_shift_runs_and_shift_alone_does_not_move() {
    for shift in [KeyCode::ShiftLeft, KeyCode::ShiftRight] {
        let scratch = Scratch::new("foot-shift");
        let (mut app, _) = trial(&scratch);
        begin(&mut app);
        let at = feet(&app);
        key(&mut app, shift, Pressed);
        updates(&mut app, 10);
        assert_eq!(feet(&app), at, "{shift:?} alone");
        key(&mut app, KeyCode::KeyW, Pressed);
        updates(&mut app, 10);
        assert!((speed_m_s(&app) - 4.5).abs() < 1e-4, "{shift:?}");
    }
}

#[test]
fn the_eye_keeps_up_with_a_run() {
    let scratch = Scratch::new("foot-run-eye");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);
    app.update();
    let rules = WalkRules::trial();
    // What a picture of the fixture's twentieth of a second may cover at the run's pace.
    let farthest = rules.scale.metres(rules.run_m_s) * 0.05 + 0.001;
    let away = |app: &mut App| {
        let pivot = feet(app) + Vec3::Y * rules.eye_height();
        view(app).1.translation.distance(pivot)
    };
    let distance = away(&mut app);
    let (mut last_eye, mut last_feet) = (view(&mut app).1.translation, feet(&app));
    key(&mut app, KeyCode::ShiftLeft, Pressed);
    // Starting and running, turning back, stopping.
    for (pressed, released, pictures) in [
        (Some(KeyCode::KeyW), None, 20),
        (Some(KeyCode::KeyS), Some(KeyCode::KeyW), 20),
        (None, Some(KeyCode::KeyS), 10),
    ] {
        if let Some(code) = released {
            key(&mut app, code, Released);
        }
        if let Some(code) = pressed {
            key(&mut app, code, Pressed);
        }
        for _ in 0..pictures {
            app.update();
            let (eye, now) = (view(&mut app).1.translation, feet(&app));
            let way = now - last_feet;
            assert!(way.length() <= farthest, "{way}");
            assert!((eye - last_eye).distance(way) < 0.001, "{eye} {way}");
            assert!((away(&mut app) - distance).abs() < 0.001);
            (last_eye, last_feet) = (eye, now);
        }
    }
    assert_eq!(speed_m_s(&app), 0.);
}

#[test]
fn a_card_in_the_middle_of_a_run_leaves_no_speed() {
    let scratch = Scratch::new("foot-run-card");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);
    for code in [KeyCode::ShiftLeft, KeyCode::KeyW] {
        key(&mut app, code, Pressed);
    }
    updates(&mut app, 10);
    assert!(speed_m_s(&app) > 4.);
    let at = feet(&app);
    let card = app
        .world_mut()
        .spawn(crate::home::cards::BenchPanelCard {
            picks: [None, None],
        })
        .id();
    app.update();
    assert_eq!((feet(&app), speed_m_s(&app)), (at, 0.));
    for code in [KeyCode::ShiftLeft, KeyCode::KeyW] {
        key(&mut app, code, Released);
    }
    app.update();
    app.world_mut().despawn(card);
    updates(&mut app, 10);
    assert_eq!(feet(&app), at, "no sliding on");
}

#[test]
fn a_run_into_the_shut_leaves_stops_there() {
    let scratch = Scratch::new("foot-run-gate");
    let (mut app, _) = trial(&scratch);
    before_the_gate(&mut app);
    // Turned away from the gate, S leads to it.
    for code in [KeyCode::ShiftLeft, KeyCode::KeyS] {
        key(&mut app, code, Pressed);
    }
    updates(&mut app, 100);
    let stopped = feet(&app);
    // The leaves' front and the body's radius before the gateway.
    assert!((stopped.z + 6.7).abs() < 0.05, "{stopped}");
    assert!(speed_m_s(&app) < 0.05);
}

#[test]
fn the_right_button_looks_around_while_the_walk_goes_on_straight() {
    let scratch = Scratch::new("foot-aside");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);
    let ahead = view(&mut app).0.yaw;
    key(&mut app, KeyCode::KeyW, Pressed);
    mouse(&mut app, MouseButton::Right, Pressed);
    app.update();
    let before = feet(&app);
    app.world_mut().write_message(MouseMotion {
        delta: Vec2::X * 500.,
    });
    app.update();
    let way = feet(&app) - before;
    assert!(way.z < 0. && way.x.abs() < 0.001, "{way}");
    assert!((view(&mut app).0.yaw - ahead).abs() > 0.9);
    mouse(&mut app, MouseButton::Right, Released);
    for _ in 0..60 {
        app.update();
    }
    assert!((view(&mut app).0.yaw - ahead).abs() < 0.001);
}

#[test]
fn the_mouse_steers_on_after_a_look_aside_in_first_person() {
    let scratch = Scratch::new("foot-steer");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);
    app.world_mut().resource_mut::<OnFoot>().eye.zoom(12., 500.);
    mouse(&mut app, MouseButton::Right, Pressed);
    let turn = |app: &mut App| {
        app.world_mut().write_message(MouseMotion {
            delta: Vec2::X * 5.,
        });
        app.update();
    };
    let facing = |app: &App| app.world().resource::<OnFoot>().walker.facing;
    let before = facing(&app);
    turn(&mut app);
    assert_eq!(facing(&app), before);
    mouse(&mut app, MouseButton::Right, Released);
    for _ in 0..60 {
        turn(&mut app);
    }
    assert!((before - facing(&app) - 0.6).abs() < 0.02);
    assert!((view(&mut app).0.yaw - facing(&app)).abs() < 1e-5);
}

#[test]
fn a_right_press_in_the_moment_of_leaving_does_not_turn_the_city() {
    let scratch = Scratch::new("foot-leave-right");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);
    mouse(&mut app, MouseButton::Right, Pressed);
    tap(&mut app, KeyCode::KeyG);
    assert!(!app.world().contains_resource::<OnFoot>());
    let before = view(&mut app).0.yaw;
    for _ in 0..3 {
        app.world_mut().write_message(MouseMotion {
            delta: Vec2::X * 100.,
        });
        app.update();
    }
    assert_eq!(view(&mut app).0.yaw, before);
}

#[test]
fn lost_focus_stops_and_does_not_go_on_by_itself() {
    let scratch = Scratch::new("foot-focus");
    let (mut app, win) = trial(&scratch);
    begin(&mut app);
    key(&mut app, KeyCode::KeyW, Pressed);
    app.update();
    let at = feet(&app);
    app.world_mut().get_mut::<Window>(win).unwrap().focused = false;
    app.update();
    assert!(app.world().get::<CursorOptions>(win).unwrap().visible);
    app.world_mut().get_mut::<Window>(win).unwrap().focused = true;
    app.update();
    assert_eq!(at, feet(&app));
    key(&mut app, KeyCode::KeyW, Released);
    app.update();
    tap(&mut app, KeyCode::KeyW);
    assert_ne!(at, feet(&app));
}

#[test]
fn pause_settings_and_a_dialog_hold_the_walker() {
    let scratch = Scratch::new("foot-hold");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);
    let at = feet(&app);
    app.insert_resource(SettingsOpen);
    tap(&mut app, KeyCode::KeyW);
    app.world_mut().remove_resource::<SettingsOpen>();
    let dialog = app.world_mut().spawn(Dialog::default()).id();
    tap(&mut app, KeyCode::KeyW);
    app.world_mut().despawn(dialog);
    tap(&mut app, KeyCode::Escape);
    tap(&mut app, KeyCode::KeyW);
    assert_eq!(feet(&app), at);
    let world = app.world_mut();
    assert!(
        world
            .query::<&Dialog>()
            .iter(world)
            .any(|menu| menu.rows.iter().any(|row| row.name == "Leave walk"))
    );
}

#[test]
fn the_city_walks_on_beside_the_player_while_the_month_is_paused() {
    let scratch = Scratch::new("foot-beside");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);
    let walked_s = |app: &App| app.world().resource::<WalkClock>().0;
    let before = walked_s(&app);
    app.update();
    let after = walked_s(&app);
    assert_eq!(app.world().resource::<HomeGame>().speed, HomeSpeed::Paused);
    assert!(after > before);
    app.insert_resource(SettingsOpen);
    app.update();
    assert_eq!(walked_s(&app), after);
}

#[test]
fn the_month_runs_on_and_its_hash_is_that_of_a_month_without_a_walk() {
    let scratch = Scratch::new("foot-hash");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);
    key(&mut app, KeyCode::KeyW, Pressed);
    app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;
    reach_tick(&mut app, 202);
    let mut reference = af_home::testkit::home();
    af_home::testkit::start_day1(&mut reference);
    af_home::testkit::run_to_tick(&mut reference, 202);
    assert_eq!(
        app.world().resource::<HomeGame>().sim.state_hash(),
        reference.state_hash()
    );
}

#[test]
fn loading_a_month_ends_the_walk() {
    let scratch = Scratch::new("foot-load");
    let (mut app, win) = trial(&scratch);
    let figure = begin(&mut app);
    app.insert_resource(ChosenMonth::Read {
        sim: Box::new(af_home::testkit::home()),
        path: scratch.0.join("slot.ron"),
    });
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Home);
    app.update();
    assert!(!app.world().contains_resource::<OnFoot>());
    assert!(app.world().get_entity(figure).is_err());
    assert!(app.world().get::<CursorOptions>(win).unwrap().visible);
}

#[test]
fn s_and_a_do_nothing_else_while_walking() {
    let scratch = Scratch::new("foot-input");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);
    let at = feet(&app);
    for code in [KeyCode::KeyS, KeyCode::KeyA, KeyCode::KeyB, KeyCode::KeyV] {
        key(&mut app, code, Pressed);
    }
    app.update();
    let after = feet(&app);
    assert!(after.z > at.z && after.x < at.x);
    assert!(app.world().resource::<HomeGame>().outbox.is_empty());
    assert!(!app.world().resource::<ShelfTool>().0);
    assert!(app.world().resource::<WatchView>().saved.is_none());
}

#[test]
fn the_walk_shows_only_its_keys_and_the_size_stays() {
    let scratch = Scratch::new("foot-size");
    let (mut app, _) = trial(&scratch);
    let figure = begin(&mut app);
    let world = app.world_mut();
    let words: Vec<_> = world
        .query::<&Text>()
        .iter(world)
        .map(|text| text.0.clone())
        .collect();
    let keys = keys_while_walking(world.resource());
    assert!(words.contains(&keys));
    assert!(!words.iter().any(|text| text == LIVE_TO_BATTLE));
    assert!(!words.iter().any(|text| text.contains("m tall")));
    let before = view(&mut app);
    for code in [
        KeyCode::BracketRight,
        KeyCode::BracketLeft,
        KeyCode::BracketRight,
        KeyCode::KeyH,
    ] {
        tap(&mut app, code);
    }
    assert_eq!(
        app.world().get::<Transform>(figure).unwrap().scale,
        Vec3::splat(3.)
    );
    assert_eq!(view(&mut app), before);
}

fn posture(app: &App) -> Posture {
    app.world().resource::<OnFoot>().walker.posture
}

#[test]
fn c_and_left_alt_crouch_and_the_eye_goes_down_and_up_again() {
    for code in [KeyCode::KeyC, KeyCode::AltLeft] {
        let scratch = Scratch::new("foot-crouch");
        let (mut app, _) = trial(&scratch);
        begin(&mut app);
        let eyes_over_the_feet = |app: &mut App| view(app).0.focus[1] - feet(app).y;
        app.update();
        let standing = eyes_over_the_feet(&mut app);
        key(&mut app, KeyCode::KeyW, Pressed);
        key(&mut app, code, Pressed);
        app.update();
        let sinking = eyes_over_the_feet(&mut app);
        assert!(standing - 1.02 < sinking && sinking < standing, "{sinking}");
        updates(&mut app, 30);
        assert_eq!(posture(&app), Posture::Crouched, "{code:?}");
        assert!((speed_m_s(&app) - 1.).abs() < 1e-4, "{code:?}");
        assert!((standing - eyes_over_the_feet(&mut app) - 1.02).abs() < 0.01);
        key(&mut app, code, Released);
        updates(&mut app, 30);
        assert_eq!(posture(&app), Posture::Standing, "{code:?}");
        assert!((speed_m_s(&app) - 1.4).abs() < 1e-4, "{code:?}");
        assert!((standing - eyes_over_the_feet(&mut app)).abs() < 0.01);
    }
}

#[test]
fn the_crouch_keys_do_nothing_else_while_walking_whatever_the_player_put_on_them() {
    let scratch = Scratch::new("foot-crouch-keys");
    let (mut app, _) = trial(&scratch);
    for (action, code) in [
        (Action::HomeDouble, KeyCode::KeyC),
        (Action::HomePause, KeyCode::AltLeft),
    ] {
        let binding = Binding::Key(code);
        app.world_mut().write_message(Rebind { action, binding });
    }
    app.update();
    let speed = |app: &App| app.world().resource::<HomeGame>().speed;
    let before = speed(&app);
    begin(&mut app);
    for code in [KeyCode::KeyC, KeyCode::AltLeft] {
        tap(&mut app, code);
        assert_eq!(speed(&app), before, "{code:?}");
        tap(&mut app, KeyCode::KeyG);
        tap(&mut app, code);
        assert_ne!(speed(&app), before, "{code:?} is the city's again");
        app.world_mut().resource_mut::<HomeGame>().speed = before;
        begin(&mut app);
    }
}

#[test]
fn a_menu_key_put_on_the_crouch_opens_no_menu_while_walking() {
    let scratch = Scratch::new("foot-crouch-pause");
    let (mut app, _) = trial(&scratch);
    app.world_mut().write_message(Rebind {
        action: Action::Pause,
        binding: Binding::Key(KeyCode::KeyC),
    });
    app.update();
    begin(&mut app);
    let menus = |app: &mut App| {
        let world = app.world_mut();
        world.query::<&Dialog>().iter(world).count()
    };
    key(&mut app, KeyCode::KeyC, Pressed);
    updates(&mut app, 2);
    assert_eq!((menus(&mut app), posture(&app)), (0, Posture::Crouched));
    key(&mut app, KeyCode::KeyC, Released);
    app.update();
    tap(&mut app, KeyCode::KeyG);
    tap(&mut app, KeyCode::KeyC);
    app.update();
    assert_eq!(menus(&mut app), 1, "outside the walk it is the menu's");
}

const OWN_KEYS: [(Action, KeyCode); WALK_ACTIONS.len()] = [
    (Action::FootJump, KeyCode::Space),
    (Action::FootCrouch, KeyCode::KeyC),
    (Action::FootCrawl, KeyCode::ControlLeft),
    (Action::FootRollAhead, KeyCode::Digit2),
    (Action::FootRollBack, KeyCode::Digit3),
    (Action::FootRollLeft, KeyCode::KeyQ),
    (Action::FootRollRight, KeyCode::KeyE),
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    (Action::FootFall, KeyCode::KeyZ),
];

#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
#[test]
fn losing_balance_is_rebindable_and_a_missing_rig_keeps_walking() {
    let scratch = Scratch::new("foot-fall-key");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);
    assert!(corner_words(&mut app).contains("Z fall"));
    app.world_mut().write_message(Rebind {
        action: Action::FootFall,
        binding: Binding::Key(KeyCode::KeyY),
    });
    updates(&mut app, 2);
    assert!(corner_words(&mut app).contains("Y fall"));
    let from = feet(&app);
    key(&mut app, KeyCode::KeyW, Pressed);
    tap(&mut app, KeyCode::KeyY);
    assert_ne!(feet(&app), from);
    assert!(!app.world().resource::<OnFoot>().walker.balance.down());
}

/// What a settings file from before the walk's keys holds, with the default keys.
const CITY_KEYS: [(&str, Action, KeyCode); 23] = [
    ("settings", Action::Pause, KeyCode::Escape),
    ("stop", Action::Stop, KeyCode::KeyS),
    ("attack_move", Action::AttackMove, KeyCode::KeyA),
    ("hold", Action::Hold, KeyCode::KeyH),
    ("follow", Action::Follow, KeyCode::KeyF),
    (
        "group_modifier",
        Action::GroupModifier,
        KeyCode::ControlLeft,
    ),
    ("group_1", Action::Group1, KeyCode::Digit1),
    ("group_2", Action::Group2, KeyCode::Digit2),
    ("group_3", Action::Group3, KeyCode::Digit3),
    ("group_4", Action::Group4, KeyCode::Digit4),
    ("group_5", Action::Group5, KeyCode::Digit5),
    ("group_6", Action::Group6, KeyCode::Digit6),
    ("group_7", Action::Group7, KeyCode::Digit7),
    ("group_8", Action::Group8, KeyCode::Digit8),
    ("group_9", Action::Group9, KeyCode::Digit9),
    ("home_alerts", Action::HomeAlerts, KeyCode::Tab),
    ("home_pause", Action::HomePause, KeyCode::Space),
    ("home_normal", Action::HomeNormal, KeyCode::Digit0),
    ("home_slower", Action::HomeDouble, KeyCode::Minus),
    ("home_faster", Action::HomeTriple, KeyCode::Equal),
    ("watch_stair", Action::WatchStair, KeyCode::KeyV),
    ("home_month", Action::HomeMonth, KeyCode::KeyM),
    ("home_next_step", Action::HomeNextStep, KeyCode::KeyN),
];

#[test]
fn the_walks_actions_are_refused_on_every_key_that_does_something_else() {
    let scratch = Scratch::new("foot-refused");
    let mut app = live_home_app(&scratch, |_| {});
    // Written out, so that a key lost from the list fails here.
    use KeyCode::*;
    let keys = [
        Escape, Enter, F1, F2, F3, F4, F5, F6, F7, F8, F9, KeyL, Numpad1, Numpad2, Numpad3,
        Numpad6, KeyW, KeyA, KeyS, KeyD, ShiftLeft, ShiftRight, AltLeft, KeyG,
    ];
    let right_button = Binding::Mouse(MouseButton::Right);
    for (action, own) in OWN_KEYS {
        for binding in keys.map(Binding::Key).into_iter().chain([right_button]) {
            app.world_mut().write_message(Rebind { action, binding });
            app.update();
            let bound = app.world().resource::<Bindings<Action>>().binding(action);
            assert_eq!(bound, Binding::Key(own), "{action:?} on {binding:?}");
        }
    }
}

#[test]
fn what_a_player_put_on_a_key_of_the_city_stays_there() {
    // Keys that nothing has by default, the reserved ones first.
    let keys = [
        KeyCode::F1,
        KeyCode::F2,
        KeyCode::F3,
        KeyCode::F4,
        KeyCode::F5,
        KeyCode::F6,
        KeyCode::F7,
        KeyCode::F8,
        KeyCode::F9,
        KeyCode::KeyL,
        KeyCode::KeyW,
        KeyCode::KeyD,
        KeyCode::ShiftLeft,
        KeyCode::ShiftRight,
        KeyCode::AltLeft,
    ];
    for (round, actions) in CITY_KEYS.chunks(keys.len()).enumerate() {
        let scratch = Scratch::new(&format!("foot-old-keys-{round}"));
        let stored: String = actions
            .iter()
            .zip(keys)
            .map(|((name, ..), code)| format!("keys.{name} = {code:?}\n"))
            .collect();
        std::fs::write(
            scratch.0.join("settings.txt"),
            format!("version = 1\n{stored}"),
        )
        .unwrap();
        let app = live_home_app(&scratch, |_| {});
        let bindings = app.world().resource::<Bindings<Action>>();
        for ((name, action, _), code) in actions.iter().zip(keys) {
            assert_eq!(bindings.binding(*action), Binding::Key(code), "{name}");
        }
    }
}

#[test]
fn the_help_names_the_second_crouch_key_as_the_corner_does() {
    let help = include_str!("../../../../../data/home/settings_help.ron");
    assert!(help.contains(&format!("{CROUCH_TOO_NAME} does the same")));
}

#[test]
fn lost_focus_lets_go_of_the_crouch() {
    for code in [KeyCode::KeyC, KeyCode::AltLeft] {
        let scratch = Scratch::new("foot-crouch-focus");
        let (mut app, win) = trial(&scratch);
        begin(&mut app);
        key(&mut app, code, Pressed);
        app.update();
        assert_eq!(posture(&app), Posture::Crouched, "{code:?}");
        app.world_mut().get_mut::<Window>(win).unwrap().focused = false;
        app.update();
        app.world_mut().get_mut::<Window>(win).unwrap().focused = true;
        updates(&mut app, 2);
        assert_eq!(posture(&app), Posture::Standing, "{code:?}");
    }
}

#[test]
fn a_menu_lets_go_of_the_crouch() {
    let scratch = Scratch::new("foot-crouch-menu");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);
    key(&mut app, KeyCode::KeyC, Pressed);
    app.update();
    assert_eq!(posture(&app), Posture::Crouched);
    tap(&mut app, KeyCode::Escape);
    updates(&mut app, 5);
    assert_eq!(posture(&app), Posture::Crouched, "held as it was, unseen");
    key(&mut app, KeyCode::KeyC, Released);
    tap(&mut app, KeyCode::Escape);
    updates(&mut app, 2);
    assert_eq!(posture(&app), Posture::Standing);
}

#[test]
fn an_old_settings_file_keeps_its_keys_and_the_walk_has_them_too() {
    let scratch = Scratch::new("foot-keys-file");
    let stored = "version = 1\nkeys.watch_stair = KeyC\nkeys.hold = KeyQ\nkeys.home_slower = KeyE\n\
                  keys.follow = KeyJ\nkeys.home_pause = Space\n";
    std::fs::write(scratch.0.join("settings.txt"), stored).unwrap();
    let app = live_home_app(&scratch, |_| {});
    let bindings = app.world().resource::<Bindings<Action>>();
    let old = [
        (Action::WatchStair, KeyCode::KeyC),
        (Action::Hold, KeyCode::KeyQ),
        (Action::HomeDouble, KeyCode::KeyE),
        // Were the jump in one group with it, the group would go back to its own keys.
        (Action::HomePause, KeyCode::Space),
        (Action::Follow, KeyCode::KeyJ),
        (Action::Group2, KeyCode::Digit2),
    ];
    for (action, code) in old.into_iter().chain(OWN_KEYS) {
        assert_eq!(bindings.binding(action), Binding::Key(code), "{action:?}");
    }
}

#[test]
fn a_full_settings_file_from_before_the_walks_keys_moves_no_key() {
    // One that the player chose among the defaults.
    let stored = CITY_KEYS.map(|(name, action, code)| match action {
        Action::Follow => (name, action, KeyCode::KeyJ),
        _ => (name, action, code),
    });
    let lines = stored.map(|(name, _, code)| format!("keys.{name} = {code:?}\n"));
    let scratch = Scratch::new("foot-keys-full-file");
    std::fs::write(
        scratch.0.join("settings.txt"),
        format!("version = 1\n{}", lines.concat()),
    )
    .unwrap();
    let app = live_home_app(&scratch, |_| {});
    let bindings = app.world().resource::<Bindings<Action>>();
    let old = stored.map(|(_, action, code)| (action, code));
    for (action, code) in old.into_iter().chain(OWN_KEYS) {
        assert_eq!(bindings.binding(action), Binding::Key(code), "{action:?}");
    }
}

#[test]
fn a_crouch_key_from_before_the_rolls_stays_and_the_roll_moves() {
    let scratch = Scratch::new("foot-keys-crouch-file");
    let stored = "version = 1\nkeys.foot_crouch = Digit2\n";
    std::fs::write(scratch.0.join("settings.txt"), stored).unwrap();
    let app = live_home_app(&scratch, |_| {});
    let bindings = app.world().resource::<Bindings<Action>>();
    for (action, code) in [
        (Action::FootCrouch, KeyCode::Digit2),
        (Action::FootRollAhead, KeyCode::KeyC),
        (Action::FootRollBack, KeyCode::Digit3),
    ] {
        assert_eq!(bindings.binding(action), Binding::Key(code), "{action:?}");
    }
}

#[test]
fn a_crouch_key_from_before_the_crawl_stays_and_the_crawl_moves() {
    let scratch = Scratch::new("foot-keys-crouch-on-ctrl");
    let stored = "version = 1\nkeys.foot_crouch = ControlLeft\nkeys.foot_roll_left = KeyX\n";
    std::fs::write(scratch.0.join("settings.txt"), stored).unwrap();
    let app = live_home_app(&scratch, |_| {});
    let bindings = app.world().resource::<Bindings<Action>>();
    for (action, code) in [
        (Action::FootCrouch, KeyCode::ControlLeft),
        (Action::FootCrawl, KeyCode::KeyC),
        (Action::FootRollLeft, KeyCode::KeyX),
        (Action::FootRollRight, KeyCode::KeyE),
    ] {
        assert_eq!(bindings.binding(action), Binding::Key(code), "{action:?}");
    }
}

fn is_lying(app: &App) -> bool {
    matches!(posture(app), Posture::Lying(_))
}

#[test]
fn left_ctrl_lies_down_and_crawls_and_the_eye_goes_down_and_up_again() {
    let scratch = Scratch::new("foot-crawl");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);
    let eyes_over_the_feet = |app: &mut App| view(app).0.focus[1] - feet(app).y;
    app.update();
    let standing = eyes_over_the_feet(&mut app);
    // It wins over the crouch.
    for code in [KeyCode::KeyW, KeyCode::KeyC, KeyCode::ControlLeft] {
        key(&mut app, code, Pressed);
    }
    updates(&mut app, 60);
    assert!(is_lying(&app));
    assert!((speed_m_s(&app) - 0.7).abs() < 1e-4);
    assert!((standing - eyes_over_the_feet(&mut app) - 3. * 1.27).abs() < 0.01);
    key(&mut app, KeyCode::ControlLeft, Released);
    updates(&mut app, 2);
    assert_eq!(posture(&app), Posture::Crouched);
    key(&mut app, KeyCode::KeyC, Released);
    updates(&mut app, 60);
    assert_eq!(posture(&app), Posture::Standing);
    assert!((standing - eyes_over_the_feet(&mut app)).abs() < 0.01);
}

#[test]
fn from_the_own_eyes_the_view_turns_at_once_and_the_lying_body_after_it() {
    let scratch = Scratch::new("foot-crawl-eyes");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);
    app.world_mut().resource_mut::<OnFoot>().eye.arm_m = 0.;
    key(&mut app, KeyCode::ControlLeft, Pressed);
    updates(&mut app, 2);
    let turned = |app: &App| {
        let walk = app.world().resource::<OnFoot>();
        (walk.eye.way_yaw(), walk.walker.facing)
    };
    let (before, _) = turned(&app);
    app.world_mut()
        .resource_mut::<OnFoot>()
        .eye
        .turn(Vec2::X * -1000.);
    app.update();
    let (eye, body) = turned(&app);
    assert!((eye - before - 2.).abs() < 0.01, "{eye}");
    assert!((0.0..0.5).contains(&(body - before)), "{body}");
    updates(&mut app, 100);
    let (eye, body) = turned(&app);
    assert!((eye - body).abs() < 0.01, "{eye} {body}");
}

#[test]
fn from_the_own_eyes_the_lying_body_turns_no_faster_while_it_crawls() {
    let scratch = Scratch::new("foot-crawl-eyes-on");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);
    app.world_mut().resource_mut::<OnFoot>().eye.arm_m = 0.;
    key(&mut app, KeyCode::ControlLeft, Pressed);
    key(&mut app, KeyCode::KeyW, Pressed);
    updates(&mut app, 2);
    let facing = |app: &App| app.world().resource::<OnFoot>().walker.facing;
    let before = facing(&app);
    let mut walk = app.world_mut().resource_mut::<OnFoot>();
    walk.eye.turn(Vec2::X * -1000.);
    app.update();
    let turned = facing(&app) - before;
    let half_a_turn_a_second = std::f32::consts::PI * picture_s(&app);
    assert!((turned - half_a_turn_a_second).abs() < 1e-3, "{turned}");
}

#[test]
fn whoever_lies_down_on_rising_ground_comes_to_lie_along_it() {
    let scratch = Scratch::new("foot-crawl-slope");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);
    let at = feet(&app);
    // Small triangles, 2 units long: parry's touch test goes wrong with huge ones (todo-new.md).
    let on = |east: i8, north: i8| {
        at + (Vec3::X * f32::from(east) + Vec3::new(0., 0.3, -1.) * f32::from(north)) * 2.
    };
    let faces: Vec<_> = (-10..10)
        .flat_map(|east| (-10..10).map(move |north| (east, north)))
        .flat_map(|(east, north)| {
            let far = on(east + 1, north + 1);
            [
                [on(east, north), on(east + 1, north), far],
                [on(east, north), far, on(east, north + 1)],
            ]
        })
        .collect();
    let mesh = SolidMesh::new(&faces).unwrap();
    app.insert_resource(Stone::Square(Square {
        mesh,
        ..Square::flat(at)
    }));
    app.world_mut().resource_mut::<OnFoot>().walker.facing = 0.;
    key(&mut app, KeyCode::ControlLeft, Pressed);
    updates(&mut app, 60);
    assert!(is_lying(&app));
    let pitch = app.world().resource::<OnFoot>().walker.slope.pitch;
    assert!((pitch - 0.3_f32.atan()).abs() < 0.02, "{pitch}");
}

#[test]
fn a_lying_figure_has_its_head_up_where_the_ground_rises() {
    let level = figure_place(Vec3::ZERO, 0., Slope::default(), 3.);
    let rising = Slope {
        pitch: 0.4,
        lift: 0.5,
    };
    let raised = figure_place(Vec3::ZERO, 0., rising, 3.);
    // The models look to their own +z, the walk's north is -z.
    let head = Vec3::Z * 0.9;
    assert!(level.transform_point(head).distance(Vec3::Z * -2.7) < 1e-5);
    let head = raised.transform_point(head);
    assert!((head.y - 0.5 - 2.7 * 0.4_f32.sin()).abs() < 1e-5, "{head}");
    assert!(head.z < 0., "{head}");
}

#[test]
fn lost_focus_lets_go_of_the_crawl() {
    let scratch = Scratch::new("foot-crawl-focus");
    let (mut app, win) = trial(&scratch);
    begin(&mut app);
    key(&mut app, KeyCode::ControlLeft, Pressed);
    app.update();
    assert!(is_lying(&app));
    app.world_mut().get_mut::<Window>(win).unwrap().focused = false;
    app.update();
    app.world_mut().get_mut::<Window>(win).unwrap().focused = true;
    updates(&mut app, 2);
    assert_eq!(posture(&app), Posture::Standing);
}

#[test]
fn the_crawl_key_does_nothing_else_while_walking() {
    let scratch = Scratch::new("foot-crawl-key");
    let (mut app, _) = trial(&scratch);
    for (action, code) in [
        (Action::GroupModifier, KeyCode::KeyJ),
        (Action::HomeDouble, KeyCode::ControlLeft),
    ] {
        let binding = Binding::Key(code);
        app.world_mut().write_message(Rebind { action, binding });
        app.update();
    }
    let speed = |app: &App| app.world().resource::<HomeGame>().speed;
    let before = speed(&app);
    begin(&mut app);
    tap(&mut app, KeyCode::ControlLeft);
    assert_eq!(speed(&app), before);
    tap(&mut app, KeyCode::KeyG);
    tap(&mut app, KeyCode::ControlLeft);
    assert_ne!(speed(&app), before, "it is the city's again");
}

#[test]
fn nobody_lies_through_the_shut_leaves() {
    let scratch = Scratch::new("foot-crawl-gate");
    let (mut app, _) = trial(&scratch);
    before_the_gate(&mut app);
    // Turned away from the gate, S leads to it.
    key(&mut app, KeyCode::KeyS, Pressed);
    updates(&mut app, 100);
    key(&mut app, KeyCode::ControlLeft, Pressed);
    updates(&mut app, 2);
    assert_eq!(posture(&app), Posture::Crouched, "{}", feet(&app));
    key(&mut app, KeyCode::KeyS, Released);
    key(&mut app, KeyCode::KeyW, Pressed);
    updates(&mut app, 100);
    assert!(is_lying(&app), "{}", feet(&app));
}

#[test]
fn a_lying_body_neither_crawls_nor_turns_through_the_shut_leaves() {
    let scratch = Scratch::new("foot-crawl-into-gate");
    let (mut app, _) = trial(&scratch);
    before_the_gate(&mut app);
    // S leads to the gate. In front of the leaves it turns round.
    key(&mut app, KeyCode::ControlLeft, Pressed);
    for (code, pictures) in [(KeyCode::KeyS, 600), (KeyCode::KeyW, 200)] {
        key(&mut app, code, Pressed);
        for _ in 0..pictures {
            app.update();
            let Posture::Lying(lying) = posture(&app) else {
                panic!("not lying at {}", feet(&app));
            };
            for post in lying.ends() {
                assert!(post.z > -6.75, "{post}");
            }
        }
        key(&mut app, code, Released);
        if code == KeyCode::KeyS {
            assert!((feet(&app).z + 4.).abs() < 0.2, "{}", feet(&app));
        }
    }
}

fn is_rolling(app: &App) -> bool {
    matches!(posture(app), Posture::Rolling(_))
}

/// The way of a roll, in real metres, once it is over.
fn rolled(app: &mut App, code: KeyCode) -> Vec3 {
    let from = feet(app);
    tap(app, code);
    assert!(is_rolling(app), "{code:?}");
    updates(app, 60);
    assert_eq!(posture(app), Posture::Standing, "{code:?}");
    (feet(app) - from) / 3.
}

#[test]
fn each_roll_key_rolls_two_metres_its_own_way() {
    let ways = [
        (KeyCode::Digit2, Vec3::NEG_Z),
        (KeyCode::Digit3, Vec3::Z),
        (KeyCode::KeyQ, Vec3::NEG_X),
        (KeyCode::KeyE, Vec3::X),
    ];
    for (code, way) in ways {
        let scratch = Scratch::new("foot-roll");
        let (mut app, _) = trial(&scratch);
        begin(&mut app);
        let covered = rolled(&mut app, code);
        assert!(covered.distance(way * 2.) < 0.02, "{code:?}: {covered}");
        assert_eq!(speed_m_s(&app), 0., "{code:?}: nobody slides on");
    }
}

#[test]
fn a_held_key_rolls_far_and_only_once() {
    let scratch = Scratch::new("foot-roll-held");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);
    let from = feet(&app);
    key(&mut app, KeyCode::Digit2, Pressed);
    updates(&mut app, 100);
    assert_eq!(posture(&app), Posture::Standing);
    let covered = (feet(&app) - from) / 3.;
    assert!((covered.z + 6.).abs() < 0.02, "{covered}");
}

#[test]
fn the_eye_goes_down_with_a_roll_and_up_again() {
    let scratch = Scratch::new("foot-roll-eye");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);
    updates(&mut app, 5);
    let over_the_feet = |app: &mut App| view(app).0.focus[1] - feet(app).y;
    let standing = over_the_feet(&mut app);
    key(&mut app, KeyCode::Digit2, Pressed);
    let mut lowest = standing;
    for _ in 0..60 {
        app.update();
        lowest = lowest.min(over_the_feet(&mut app));
    }
    let sunk_m = (standing - lowest) / 3.;
    assert!(sunk_m > 0.7 && sunk_m < 0.83, "{sunk_m}");
    assert!((over_the_feet(&mut app) - standing).abs() < 0.01);
}

#[test]
fn a_menu_and_lost_focus_hold_a_roll_and_it_ends_after_them() {
    let scratch = Scratch::new("foot-roll-held-up");
    let (mut app, win) = trial(&scratch);
    begin(&mut app);
    let from = feet(&app);
    tap(&mut app, KeyCode::Digit2);
    let focus = |app: &mut App, on| app.world_mut().get_mut::<Window>(win).unwrap().focused = on;
    focus(&mut app, false);
    app.update();
    let at = feet(&app);
    updates(&mut app, 30);
    assert!(is_rolling(&app));
    assert_eq!(feet(&app), at, "it waits");
    focus(&mut app, true);
    app.update();
    let dialog = app.world_mut().spawn(Dialog::default()).id();
    app.update();
    let at = feet(&app);
    tap(&mut app, KeyCode::KeyQ);
    updates(&mut app, 30);
    assert_eq!(feet(&app), at, "it waits");
    app.world_mut().despawn(dialog);
    updates(&mut app, 60);
    assert_eq!(posture(&app), Posture::Standing);
    let covered = (feet(&app) - from) / 3.;
    assert!((covered - Vec3::NEG_Z * 2.).length() < 0.02, "{covered}");
}

#[test]
fn a_roll_into_the_shut_leaves_ends_there() {
    let scratch = Scratch::new("foot-roll-gate");
    let (mut app, _) = trial(&scratch);
    before_the_gate(&mut app);
    key(&mut app, KeyCode::Digit2, Pressed);
    let mut pictures = 0;
    app.update();
    while is_rolling(&app) {
        app.update();
        pictures += 1;
        assert!(pictures < 100);
    }
    let stopped = feet(&app);
    assert!((stopped.z + 6.7).abs() < 0.05, "{stopped}");
    let rolled_s = pictures as f32 * picture_s(&app);
    assert!(
        rolled_s < 0.7,
        "not on the spot until the key is let go: {rolled_s}"
    );
}

fn picture_s(app: &App) -> f32 {
    app.world().resource::<Time<Real>>().delta_secs()
}

#[test]
fn lost_focus_lets_go_of_a_roll_key() {
    let scratch = Scratch::new("foot-roll-focus");
    let (mut app, win) = trial(&scratch);
    begin(&mut app);
    let from = feet(&app);
    key(&mut app, KeyCode::Digit2, Pressed);
    app.update();
    app.world_mut().get_mut::<Window>(win).unwrap().focused = false;
    app.update();
    app.world_mut().get_mut::<Window>(win).unwrap().focused = true;
    updates(&mut app, 100);
    let covered = (feet(&app) - from) / 3.;
    assert!((covered.z + 2.).abs() < 0.02, "a short roll: {covered}");
}

#[test]
fn the_roll_keys_do_nothing_else_while_walking() {
    let scratch = Scratch::new("foot-roll-keys");
    let (mut app, _) = trial(&scratch);
    let codes = [KeyCode::KeyQ, KeyCode::KeyE];
    for (action, code) in [Action::HomeDouble, Action::HomePause]
        .into_iter()
        .zip(codes)
    {
        let binding = Binding::Key(code);
        app.world_mut().write_message(Rebind { action, binding });
    }
    app.update();
    let speed = |app: &App| app.world().resource::<HomeGame>().speed;
    let before = speed(&app);
    begin(&mut app);
    for code in codes {
        rolled(&mut app, code);
        assert_eq!(speed(&app), before, "{code:?}");
    }
    tap(&mut app, KeyCode::KeyG);
    for code in codes {
        tap(&mut app, code);
        assert_ne!(speed(&app), before, "{code:?} is the city's again");
        app.world_mut().resource_mut::<HomeGame>().speed = before;
    }
}

fn corner_words(app: &mut App) -> String {
    let world = app.world_mut();
    let children = world
        .query_filtered::<&Children, With<LiveHint>>()
        .single(world)
        .unwrap();
    world.get::<Text>(children[0]).unwrap().0.clone()
}

#[test]
fn the_corner_names_the_walks_keys_as_they_are_bound_and_then_the_citys_again() {
    let scratch = Scratch::new("foot-corner");
    let (mut app, _) = trial(&scratch);
    assert_eq!(corner_words(&mut app), LIVE_TO_BATTLE);
    begin(&mut app);
    assert!(
        corner_words(&mut app).contains(" C or Left Alt crouch · Left Ctrl crawl · 2 3 Q E roll ")
    );
    app.world_mut().write_message(Rebind {
        action: Action::FootCrouch,
        binding: Binding::Key(KeyCode::KeyX),
    });
    app.world_mut().write_message(Rebind {
        action: Action::FootRollLeft,
        binding: Binding::Key(KeyCode::KeyR),
    });
    updates(&mut app, 2);
    assert!(
        corner_words(&mut app).contains(" X or Left Alt crouch · Left Ctrl crawl · 2 3 R E roll ")
    );
    tap(&mut app, KeyCode::KeyG);
    app.update();
    assert_eq!(corner_words(&mut app), LIVE_TO_BATTLE);
}

#[test]
fn the_walks_keys_stand_whole_in_the_corner_and_cover_nothing() {
    let scratch = Scratch::new("foot-corner-place");
    let mut screen = Entity::PLACEHOLDER;
    let mut app = live_home_app(&scratch, |app| {
        add_ui_layout(app);
        app.add_plugins(ButtonPlugin);
        screen = open_the_screen(app);
    });
    load_theme_fonts(&mut app);
    let orbit = view(&mut app).0;
    let figure = app.world_mut().spawn_empty().id();
    let world = app.world_mut();
    let at = Vec3::new(3., world.resource::<HomeLook>().table.root_height_m(), 100.);
    world.insert_resource(Stone::Square(Square::flat(at)));
    world.insert_resource(OnFoot {
        walker: Walker {
            feet: at,
            ..default()
        },
        rules: WalkRules::trial(),
        saved: SavedView {
            orbit,
            transform: default(),
            grab_cursor: false,
        },
        figure,
        eye: eye::Eye::behind(0.),
        steering: default(),
        active: false,
        moving: false,
        leave: false,
    });
    for (size, scale) in [
        (SCREEN, 1.),
        (UVec2::new(1920, 1080), 1.),
        (UVec2::new(1920, 1080), 1.25),
    ] {
        resize_view(&mut app, screen, size, scale);
        settle(&mut app);
        assert!(corner_words(&mut app).starts_with("W A S D walk"));
        let world = app.world_mut();
        let (hint, words) = world
            .query_filtered::<(Entity, &Children), With<LiveHint>>()
            .single(world)
            .map(|(hint, children)| (hint, children[0]))
            .unwrap();
        let others: Vec<Entity> = world
            .query_filtered::<Entity, Or<(
                With<NewsButton>,
                With<NewsSwitchButton>,
                With<ClockPanel>,
                With<TimeButton>,
                With<AlertButton>,
            )>>()
            .iter(world)
            .collect();
        assert!(others.len() > 4, "the news, the clock and its buttons");
        let (hint, words) = (rect_on_screen(&app, hint), rect_on_screen(&app, words));
        let at = format!("{size} x{scale}: {hint:?}");
        assert!(
            hint.contains(words.min) && hint.contains(words.max),
            "{at} cuts {words:?}"
        );
        let right_edge = size.x as f32;
        assert!(
            hint.max.x <= right_edge && hint.max.y <= size.y as f32,
            "{at}"
        );
        let free = right_edge * 0.9 - hint.width();
        assert!(free > 0., "{at} leaves {free}");
        for other in others {
            let other = rect_on_screen(&app, other);
            assert!(hint.intersect(other).is_empty(), "{at} over {other:?}");
        }
    }
}

#[test]
fn f9_frees_the_pointer_before_battle() {
    let scratch = Scratch::new("foot-f9");
    let (mut app, win) = trial(&scratch);
    let figure = begin(&mut app);
    tap(&mut app, KeyCode::F9);
    assert!(!app.world().contains_resource::<OnFoot>());
    assert!(app.world().get_entity(figure).is_err());
    assert!(app.world().get::<CursorOptions>(win).unwrap().visible);
}

fn wheel(app: &mut App, window: Entity, lines: f32) {
    use bevy::input::{
        mouse::{MouseScrollUnit, MouseWheel},
        touch::TouchPhase,
    };
    app.world_mut().write_message(MouseWheel {
        unit: MouseScrollUnit::Line,
        x: 0.,
        y: lines,
        window,
        phase: TouchPhase::Moved,
    });
    app.update();
}

#[test]
fn leaving_from_the_eyes_gives_the_city_view_back() {
    let scratch = Scratch::new("foot-eyes");
    let (mut app, win) = trial(&scratch);
    let saved = view(&mut app);
    begin(&mut app);
    wheel(&mut app, win, 12.);
    let (orbit, at) = view(&mut app);
    assert!((orbit.distance - 0.30).abs() < 0.001);
    assert!(at.rotation.is_finite());
    assert_eq!(app.world().resource::<OnFoot>().eye.arm_m, 0.);
    tap(&mut app, KeyCode::KeyG);
    assert_eq!(view(&mut app).0, saved.0);
}

#[test]
fn the_figure_vanishes_below_0_6_m_and_its_shadow_stays() {
    use bevy::camera::visibility::{CascadesVisibleEntities, VisibleEntities, VisibleMeshEntities};
    use std::any::TypeId;
    let scratch = Scratch::new("foot-shadow");
    let (mut app, win) = trial(&scratch);
    let root = begin(&mut app);
    let world = app.world_mut();
    let skin = world.spawn((ChildOf(root), figure::FigureSkin)).id();
    let mut camera = world.query_filtered::<(Entity, &mut VisibleEntities), With<OrbitCamera>>();
    let (camera, mut visible) = camera.single_mut(world).unwrap();
    let meshes = TypeId::of::<Mesh3d>();
    visible.push(skin, meshes);
    let mut lists = CascadesVisibleEntities::default();
    lists.entities.insert(
        camera,
        vec![VisibleMeshEntities {
            entities: vec![skin],
        }],
    );
    let sun = world.spawn(lists).id();
    wheel(&mut app, win, 9.);
    assert!(
        app.world()
            .get::<VisibleEntities>(camera)
            .unwrap()
            .get(meshes)
            .contains(&skin)
    );
    wheel(&mut app, win, 1.);
    assert!(
        !app.world()
            .get::<VisibleEntities>(camera)
            .unwrap()
            .get(meshes)
            .contains(&skin)
    );
    assert!(
        app.world()
            .get::<CascadesVisibleEntities>(sun)
            .unwrap()
            .entities[&camera][0]
            .entities
            .contains(&skin)
    );
}

#[test]
fn the_figure_loader_accepts_both_the_original_and_packed_maps() {
    for mime in ["image/jpeg", "image/ktx2"] {
        assert!(
            bevy::image::ImageFormat::from_mime_type(mime).is_some(),
            "{mime}"
        );
    }
}

#[test]
fn the_walk_button_arms_a_mark_and_right_click_cancels_it() {
    let scratch = Scratch::new("foot-mark");
    let (mut app, _) = trial(&scratch);
    app.update();
    let world = app.world_mut();
    let entity = world
        .query_filtered::<Entity, With<WalkButton>>()
        .single(world)
        .unwrap();
    world.trigger(Activate { entity });
    app.update();
    let mark = app.world().resource::<Trial>().mark.unwrap();
    assert_eq!(
        *app.world().get::<Visibility>(mark).unwrap(),
        Visibility::Visible
    );
    mouse(&mut app, MouseButton::Right, Pressed);
    app.update();
    assert!(app.world().get_entity(mark).is_err());
    assert!(!app.world().contains_resource::<OnFoot>());
}

#[test]
fn f1_leaves_the_mark_and_its_words_in_sight_until_the_start_is_cancelled() {
    let scratch = Scratch::new("foot-mark-f1");
    let (mut app, _) = trial(&scratch);
    tap(&mut app, KeyCode::F1);
    assert_eq!(notice_row(&mut app), Visibility::Hidden);

    tap(&mut app, KeyCode::KeyG);
    app.update();
    let mark = app.world().resource::<Trial>().mark.unwrap();
    assert_eq!(
        *app.world().get::<Visibility>(mark).unwrap(),
        Visibility::Visible
    );
    assert_eq!(notice_row(&mut app), Visibility::Inherited);

    tap(&mut app, KeyCode::KeyG);
    app.update();
    assert!(app.world().get_entity(mark).is_err());
    assert_eq!(notice_row(&mut app), Visibility::Hidden);
}

fn notice_row(app: &mut App) -> Visibility {
    let world = app.world_mut();
    let mut rows = world.query_filtered::<&Visibility, With<NoticeRow>>();
    *rows.single(world).unwrap()
}

fn click(app: &mut App) {
    for state in [Pressed, Released] {
        mouse(app, MouseButton::Left, state);
        app.update();
    }
}

#[test]
fn a_roof_and_a_steep_slope_are_no_place_to_start() {
    let scratch = Scratch::new("foot-paving");
    let (mut app, _) = trial(&scratch);
    let mut look = app.world_mut().resource_mut::<HomeLook>();
    let street = StreetGrid::new([-20, 80], 40, &[Some(0.); 40 * 40]).unwrap();
    look.table.street_grid = Some(street);
    let paving = Vec3::new(3., look.table.ground_height_m([3., 100.]), 100.);
    let x = Vec3::new(100., 119., 0.);
    let z = Vec3::Z * 100.;
    let slope = Square {
        mesh: SolidMesh::new(&[
            [paving - x - z, paving + x + z, paving + x - z],
            [paving - x - z, paving - x + z, paving + x + z],
        ])
        .unwrap(),
        ..Square::flat(paving)
    };
    tap(&mut app, KeyCode::KeyG);
    for wrong in [Square::flat(paving + Vec3::Y * 12.), slope] {
        app.insert_resource(Stone::Square(wrong));
        click(&mut app);
        assert!(!app.world().contains_resource::<OnFoot>());
        assert!(says(&mut app, NO_START_HERE));
    }
    app.insert_resource(Stone::Square(Square::flat(paving)));
    click(&mut app);
    assert!(app.world().contains_resource::<OnFoot>());
}

#[test]
fn a_square_that_cannot_be_used_says_why_and_takes_the_mark_away() {
    let scratch = Scratch::new("foot-refused");
    let (mut app, _) = trial(&scratch);
    tap(&mut app, KeyCode::KeyG);
    let refused = AsyncComputeTaskPool::get().spawn(async { Err(SolidError::WrongCity) });
    app.world_mut().resource_mut::<Trial>().loading = Some(refused);
    while app.world().resource::<Trial>().loading.is_some() {
        app.update();
    }
    assert!(app.world().resource::<Trial>().mark.is_none());
    assert!(says(&mut app, &SolidError::WrongCity.to_string()));
}

fn says(app: &mut App, words: &str) -> bool {
    let world = app.world_mut();
    let mut notices = world.query_filtered::<&Text, With<HomeNotice>>();
    notices.iter(world).any(|text| text.0 == words)
}

#[test]
fn a_press_on_walk_under_a_window_says_what_to_do() {
    let scratch = Scratch::new("foot-under-a-window");
    let (mut app, _) = trial(&scratch);
    app.world_mut().spawn(Dialog::default());
    app.world_mut().resource_mut::<Trial>().toggle = true;
    app.update();
    assert!(app.world().resource::<Trial>().mark.is_none());
    assert!(says(&mut app, CLOSE_FIRST));
}

#[test]
fn an_action_that_a_settings_file_puts_on_the_walks_key_goes_back_to_its_own() {
    let scratch = Scratch::new("foot-key");
    let stored = "version = 1\nkeys.follow = KeyG\nkeys.hold = KeyJ\n";
    std::fs::write(scratch.0.join("settings.txt"), stored).unwrap();
    let app = live_home_app(&scratch, |_| {});
    let bindings = app.world().resource::<Bindings<Action>>();
    for (action, code) in [
        (Action::Follow, KeyCode::KeyF),
        (Action::Hold, KeyCode::KeyJ),
    ] {
        assert_eq!(bindings.binding(action), Binding::Key(code), "{action:?}");
    }
}

#[test]
fn leave_walk_in_pause_restores_the_city() {
    use gt_settings::{PauseAction, PauseMenu, PauseMenuAction};
    let scratch = Scratch::new("foot-leave");
    let (mut app, win) = trial(&scratch);
    let saved = view(&mut app).0;
    let figure = begin(&mut app);
    tap(&mut app, KeyCode::Escape);
    let world = app.world_mut();
    let (menu, dialog) = world
        .query_filtered::<(Entity, &Dialog), With<PauseMenu>>()
        .single(world)
        .unwrap();
    let row = dialog
        .rows
        .iter()
        .position(|row| row.name == "Leave walk")
        .unwrap();
    world.write_message(PauseMenuAction {
        menu,
        action: PauseAction::GameRow(row - 1),
    });
    app.update();
    app.update();
    assert_eq!(view(&mut app).0, saved);
    assert!(app.world().get_entity(figure).is_err());
    assert!(app.world().get::<CursorOptions>(win).unwrap().visible);
}

#[test]
fn g_leaves_the_walk_while_the_bench_panel_holds_the_clock() {
    let scratch = Scratch::new("foot-held");
    let (mut app, _) = trial(&scratch);
    let saved = view(&mut app).0;
    begin(&mut app);
    app.world_mut().spawn(crate::home::cards::BenchPanelCard {
        picks: [None, None],
    });
    app.update();
    tap(&mut app, KeyCode::KeyG);
    assert!(!app.world().contains_resource::<OnFoot>());
    assert_eq!(view(&mut app).0, saved);
}

#[test]
fn the_names_over_the_city_are_gone_while_walking() {
    let scratch = Scratch::new("foot-names");
    let (mut app, _) = trial(&scratch);
    app.insert_resource(crate::home::NewCity::showing());
    let names = |app: &mut App| {
        app.update();
        let world = app.world_mut();
        world
            .query_filtered::<(), (With<crate::home::LiveLabel>, With<widgets::WorldAnchor>)>()
            .iter(world)
            .count()
    };
    let before = names(&mut app);
    assert!(before > 0);
    begin(&mut app);
    assert_eq!(names(&mut app), 0);
    tap(&mut app, KeyCode::KeyG);
    assert_eq!(names(&mut app), before);
}

#[test]
fn the_near_shadows_are_fitted_to_the_walkers_eye() {
    let scratch = Scratch::new("foot-cascade");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);
    app.update();
    let (orbit, eye) = view(&mut app);
    let away = eye.translation.distance(Vec3::from_array(orbit.focus));
    let world = app.world_mut();
    let sun = world
        .query::<&bevy::light::CascadeShadowConfig>()
        .iter(world)
        .next()
        .unwrap();
    assert!(
        away < 20. && sun.bounds[0] < 2. * away,
        "{away} {:?}",
        sun.bounds
    );
}

#[test]
fn returning_from_f9_recalls_the_view_from_before_the_walk() {
    let scratch = Scratch::new("foot-back");
    let (mut app, _) = trial(&scratch);
    let mut city = view(&mut app).0;
    city.yaw += 0.1;
    let world = app.world_mut();
    world
        .query::<&mut OrbitCamera>()
        .single_mut(world)
        .unwrap()
        .0 = city;
    begin(&mut app);
    tap(&mut app, KeyCode::F9);
    tap(&mut app, KeyCode::F9);
    assert_eq!(view(&mut app).0, city);
    assert!(!app.world().contains_resource::<OnFoot>());
}

fn is_in_the_air(app: &App) -> bool {
    matches!(posture(app), Posture::InTheAir(_))
}

/// Goes on until the feet stand again. Returns the height of the highest feet.
fn highest_until_landed(app: &mut App) -> f32 {
    let mut highest = feet(app).y;
    for _ in 0..40 {
        app.update();
        highest = highest.max(feet(app).y);
        if !is_in_the_air(app) {
            return highest;
        }
    }
    panic!("still in the air");
}

#[test]
fn space_jumps_in_the_walk_and_is_the_citys_again_after_it() {
    let scratch = Scratch::new("foot-jump-key");
    let (mut app, _) = trial(&scratch);
    let speed = |app: &App| app.world().resource::<HomeGame>().speed;
    let before = speed(&app);
    begin(&mut app);
    let from = feet(&app);
    tap(&mut app, KeyCode::Space);
    assert!(is_in_the_air(&app));
    let height_m = (highest_until_landed(&mut app) - from.y) / 3.;
    assert!((height_m - 0.68).abs() < 0.01, "{height_m}");
    assert!(feet(&app).distance(from) < 0.02);
    assert_eq!(speed(&app), before, "the month is as it was");
    tap(&mut app, KeyCode::KeyG);
    tap(&mut app, KeyCode::Space);
    assert_ne!(speed(&app), before);
}

#[test]
fn a_held_space_jumps_once() {
    let scratch = Scratch::new("foot-jump-held");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);
    key(&mut app, KeyCode::Space, Pressed);
    app.update();
    highest_until_landed(&mut app);
    for _ in 0..10 {
        app.update();
        assert!(!is_in_the_air(&app));
    }
}

#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
#[test]
fn automatic_climbing_uses_the_bound_jump_and_manual_disarms_it() {
    let scratch = Scratch::new("foot-climb-action");
    let (mut app, _) = trial(&scratch);
    app.world_mut().write_message(Rebind {
        action: Action::FootJump,
        binding: Binding::Key(KeyCode::KeyJ),
    });
    app.update();
    begin(&mut app);
    let held = |app: &App| {
        app.world()
            .resource::<OnFoot>()
            .walker
            .balance
            .climbing
            .held()
    };
    key(&mut app, KeyCode::KeyJ, Pressed);
    updates(&mut app, 2);
    assert!(held(&app));
    app.world_mut().write_message(gt_settings::SetGameValue {
        key: "climbing".into(),
        value: "manual".into(),
    });
    app.update();
    assert!(!held(&app));
}

#[test]
fn space_does_nothing_while_somebody_lies_and_jumps_once_they_stand() {
    let scratch = Scratch::new("foot-jump-lying");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);
    key(&mut app, KeyCode::ControlLeft, Pressed);
    updates(&mut app, 2);
    let from = feet(&app);
    tap(&mut app, KeyCode::Space);
    updates(&mut app, 10);
    assert!(is_lying(&app));
    assert_eq!(feet(&app), from);
    key(&mut app, KeyCode::ControlLeft, Released);
    updates(&mut app, 10);
    assert_eq!(posture(&app), Posture::Standing, "that press is forgotten");
    tap(&mut app, KeyCode::Space);
    assert!(is_in_the_air(&app));
    key(&mut app, KeyCode::ControlLeft, Pressed);
    highest_until_landed(&mut app);
    updates(&mut app, 2);
    assert!(is_lying(&app), "the crawl waits for the ground");
}

#[test]
fn out_of_their_own_eyes_somebody_jumps_as_high_and_looks_where_they_did() {
    let scratch = Scratch::new("foot-jump-eyes");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);
    app.world_mut().resource_mut::<OnFoot>().eye.arm_m = 0.;
    let from = feet(&app);
    tap(&mut app, KeyCode::Space);
    key(&mut app, KeyCode::KeyD, Pressed);
    let height_m = (highest_until_landed(&mut app) - from.y) / 3.;
    assert!((height_m - 0.68).abs() < 0.01, "{height_m}");
    let walk = app.world().resource::<OnFoot>();
    assert_eq!(walk.walker.facing, walk.eye.way_yaw());
}

#[test]
fn a_space_in_the_picture_that_ends_a_menu_does_not_jump() {
    let scratch = Scratch::new("foot-jump-first-picture");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);
    let dialog = app.world_mut().spawn(Dialog::default()).id();
    updates(&mut app, 2);
    app.world_mut().despawn(dialog);
    key(&mut app, KeyCode::Space, Pressed);
    for _ in 0..3 {
        app.update();
        assert!(!is_in_the_air(&app));
    }
    key(&mut app, KeyCode::Space, Released);
    app.update();
    tap(&mut app, KeyCode::Space);
    assert!(is_in_the_air(&app), "the next one does");
}

#[test]
fn a_menu_and_lost_focus_hold_a_jump_and_it_lands_after_them() {
    let scratch = Scratch::new("foot-jump-held-up");
    let (mut app, win) = trial(&scratch);
    begin(&mut app);
    tap(&mut app, KeyCode::Space);
    let focus = |app: &mut App, on| app.world_mut().get_mut::<Window>(win).unwrap().focused = on;
    focus(&mut app, false);
    app.update();
    let at = feet(&app);
    updates(&mut app, 30);
    assert_eq!(feet(&app), at, "it waits");
    focus(&mut app, true);
    app.update();
    let dialog = app.world_mut().spawn(Dialog::default()).id();
    app.update();
    let at = feet(&app);
    updates(&mut app, 30);
    assert_eq!(feet(&app), at, "it waits");
    app.world_mut().despawn(dialog);
    highest_until_landed(&mut app);
}

#[test]
fn a_running_jump_into_the_shut_leaves_ends_before_them() {
    let scratch = Scratch::new("foot-jump-gate");
    let (mut app, _) = trial(&scratch);
    before_the_gate(&mut app);
    // Turned away from the gate, S leads to it.
    for code in [KeyCode::ShiftLeft, KeyCode::KeyS] {
        key(&mut app, code, Pressed);
    }
    updates(&mut app, 5);
    tap(&mut app, KeyCode::Space);
    assert!(is_in_the_air(&app));
    highest_until_landed(&mut app);
    updates(&mut app, 20);
    let stopped = feet(&app);
    assert!((stopped.z + 6.7).abs() < 0.05, "{stopped}");
}

#[test]
fn the_eye_follows_a_jump_softly_and_stands_where_it_was_after_it() {
    let scratch = Scratch::new("foot-jump-eye");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);
    updates(&mut app, 5);
    let over_the_feet = |app: &mut App| view(app).0.focus[1] - feet(app).y;
    let standing = over_the_feet(&mut app);
    tap(&mut app, KeyCode::Space);
    // The key's press and release are the first 0.1 s, in which the feet rise by 0.32 m.
    let behind_m = (standing - over_the_feet(&mut app)) / 3.;
    assert!((0.1..0.25).contains(&behind_m), "{behind_m}");
    highest_until_landed(&mut app);
    updates(&mut app, 30);
    assert!((over_the_feet(&mut app) - standing).abs() < 0.001);
}

/// The walker 4 m before the great gate, turned away from it, on a floor that goes on through it.
fn before_the_gate(app: &mut App) -> f32 {
    begin(app);
    stand_before_the_gate(app)
}

fn stand_before_the_gate(app: &mut App) -> f32 {
    let world = app.world_mut();
    let root_m = world.resource::<HomeLook>().table.root_height_m();
    let at = Vec3::new(2., root_m + 57., 2.8);
    let mut square = Square::flat(at);
    square.bounds = Rect::new(-90., -9.2, 90., 90.);
    square.rooms = Some(solid::Extent {
        low: Vec3::new(-50., root_m + 56., -160.),
        high: Vec3::new(50., root_m + 106., -4.8),
    });
    world.insert_resource(Stone::Square(square));
    let mut walk = world.resource_mut::<OnFoot>();
    walk.walker.feet = at;
    walk.eye = eye::Eye::behind(std::f32::consts::PI);
    root_m
}

fn updates(app: &mut App, count: u32) {
    for _ in 0..count {
        app.update();
    }
}

#[test]
fn the_shut_gate_stops_the_eye_and_the_open_one_lets_it_into_the_hall() {
    let scratch = Scratch::new("foot-gate-eye");
    let (mut app, _) = trial(&scratch);
    before_the_gate(&mut app);
    updates(&mut app, 3);
    let shut = view(&mut app).1.translation;
    assert!((-7.6..0.).contains(&shut.z), "before the leaves: {shut}");

    app.insert_resource(rooms::House::ready());
    updates(&mut app, 60);
    let open = view(&mut app).1.translation;
    assert!(open.z < -10., "behind them: {open}");
    let shows_the_rock = app.world().resource::<rooms::House>().shows_the_rock();
    assert!(!shows_the_rock, "no stone stands before an eye in the hall");
}

/// How far the eye goes in one picture, at most, while the walker goes south to `to_z` and then
/// stands there for a while.
fn farthest_leap(app: &mut App, to_z: f32) -> f32 {
    let mut leap = 0_f32;
    let mut last = view(app).1.translation;
    let mut stands = 0;
    while stands < 80 {
        let mut walk = app.world_mut().resource_mut::<OnFoot>();
        if walk.walker.feet.z < to_z {
            walk.walker.feet.z += 0.2;
        } else {
            stands += 1;
        }
        app.update();
        let eye = view(app).1.translation;
        leap = leap.max(eye.distance(last));
        last = eye;
    }
    leap
}

#[test]
fn an_eye_behind_somebody_who_leaves_the_house_comes_out_without_a_leap() {
    // In a twentieth of a second an eye 8 m away eases by 1.2 m, and closing leaves bring one that
    // is 22 m away nearer by 1.1 m.
    const EASED: f32 = 4.;
    let scratch = Scratch::new("foot-out-of-the-house");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);
    for (starts_at_z, arm_m, to_z) in [
        (-20., 20., 40.),
        (-20., 20., 10.3),
        (2.8, 7.9, 10.3),
        (2.8, 20., 10.3),
    ] {
        let root_m = stand_before_the_gate(&mut app);
        app.insert_resource(CoverMap::of_boxes(&[(
            [-60., root_m, -200.],
            [60., root_m + 95., -12.],
        )]));
        app.insert_resource(rooms::House::ready());
        let mut walk = app.world_mut().resource_mut::<OnFoot>();
        walk.walker.feet.z = starts_at_z;
        walk.eye.arm_m = arm_m;
        updates(&mut app, 60);
        assert!(view(&mut app).1.translation.z < -9.2, "behind the gate");
        let leap = farthest_leap(&mut app, to_z);
        assert!(leap < EASED, "{arm_m} m behind, to {to_z}: {leap}");
        let eye = view(&mut app).1.translation;
        assert!(eye.z > -9.2 && eye.y < root_m + 75., "{eye}");
    }
}

#[test]
fn far_from_the_house_the_wheels_distance_returns() {
    let scratch = Scratch::new("foot-far-from-the-house");
    let (mut app, _) = trial(&scratch);
    before_the_gate(&mut app);
    app.insert_resource(rooms::House::ready());
    let mut walk = app.world_mut().resource_mut::<OnFoot>();
    walk.walker.feet.z = -20.;
    walk.eye.arm_m = 20.;
    let mut away_at = |to_z: f32| {
        farthest_leap(&mut app, to_z);
        let (orbit, eye) = view(&mut app);
        eye.translation.distance(Vec3::from_array(orbit.focus))
    };
    let [near, far] = [40., 60.].map(&mut away_at);
    assert!((23. ..25.).contains(&near), "it still follows: {near}");
    assert!(
        (59. ..61.).contains(&far),
        "20 m, as the wheel wants: {far}"
    );
}

#[test]
fn a_glance_aside_does_not_send_an_eye_in_the_hall_over_the_roof() {
    let scratch = Scratch::new("foot-glance");
    let (mut app, _) = trial(&scratch);
    let root_m = before_the_gate(&mut app);
    app.insert_resource(CoverMap::of_boxes(&[(
        [-60., root_m, -200.],
        [60., root_m + 95., -9.2],
    )]));
    app.insert_resource(rooms::House::ready());
    let mut walk = app.world_mut().resource_mut::<OnFoot>();
    walk.walker.feet.z = -20.;
    walk.eye.arm_m = 20.;
    updates(&mut app, 60);
    app.world_mut().resource_mut::<OnFoot>().walker.feet.z = -4.1;
    updates(&mut app, 40);
    assert!(view(&mut app).1.translation.z < -20., "it follows");

    mouse(&mut app, MouseButton::Right, Pressed);
    app.world_mut().write_message(MouseMotion {
        delta: Vec2::X * 785.,
    });
    updates(&mut app, 10);
    assert!(view(&mut app).1.translation.z > -9.2, "it looks aside");
    mouse(&mut app, MouseButton::Right, Released);
    for _ in 0..40 {
        app.update();
        let eye = view(&mut app).1.translation;
        assert!(eye.y < root_m + 75., "{eye}");
    }
    assert!(view(&mut app).1.translation.z < -20., "it is back");
}

#[test]
fn an_eye_far_behind_somebody_outside_goes_over_the_house() {
    let scratch = Scratch::new("foot-over-the-house");
    let (mut app, _) = trial(&scratch);
    let root_m = before_the_gate(&mut app);
    let roof_m = root_m + 95.;
    app.insert_resource(CoverMap::of_boxes(&[(
        [-60., root_m, -200.],
        [60., roof_m, -12.],
    )]));
    app.insert_resource(rooms::House::ready());
    app.world_mut().resource_mut::<OnFoot>().eye.arm_m = 20.;
    updates(&mut app, 100);
    let over = view(&mut app).1.translation;
    assert!(over.z < -12. && over.y > roof_m, "{over}");
    let world = app.world();
    assert!(world.resource::<Stone>().is_indoors(over));
    let shows_the_rock = world.resource::<rooms::House>().shows_the_rock();
    assert!(shows_the_rock, "above a low roof one is not in a room");

    // The same place is in a room for somebody who is in the house.
    let mut walk = app.world_mut().resource_mut::<OnFoot>();
    walk.walker.feet.z = -20.;
    updates(&mut app, 60);
    let inside = view(&mut app).1.translation;
    assert!(inside.y < roof_m, "{inside}");
}

#[test]
fn without_its_rooms_nobody_walks_through_the_shut_gate() {
    let scratch = Scratch::new("foot-gate-body");
    let (mut app, _) = trial(&scratch);
    before_the_gate(&mut app);
    // Turned away from the gate, S leads to it.
    key(&mut app, KeyCode::KeyS, Pressed);
    updates(&mut app, 200);
    let stopped = feet(&app);
    assert!((-7.6..-5.).contains(&stopped.z), "{stopped}");
    key(&mut app, KeyCode::KeyD, Pressed);
    updates(&mut app, 20);
    let along = (feet(&app).x - stopped.x).abs();
    assert!(along > 1., "along the leaves one gets on: {along}");
    key(&mut app, KeyCode::KeyD, Released);

    app.insert_resource(rooms::House::ready());
    updates(&mut app, 200);
    assert!(feet(&app).z < -9.2);
}

struct ClockRow {
    buttons: ClockButtons,
    date: Rect,
    /// Pause, play, 2x and 3x.
    time_buttons: [Rect; 4],
}

fn settle(app: &mut App) {
    for _ in 0..4 {
        app.update();
    }
}

fn clock_row(app: &mut App) -> ClockRow {
    let world = app.world_mut();
    let buttons = *world.query::<&ClockButtons>().single(world).unwrap();
    let date = world
        .query_filtered::<Entity, With<DateText>>()
        .single(world)
        .unwrap();
    let found: Vec<(Entity, TimeButton)> = world
        .query::<(Entity, &TimeButton)>()
        .iter(world)
        .map(|(entity, &button)| (entity, button))
        .collect();
    ClockRow {
        buttons,
        date: rect_on_screen(app, date),
        time_buttons: TimeButton::ALL.map(|kind| {
            let (entity, _) = found.iter().find(|(_, button)| *button == kind).unwrap();
            rect_on_screen(app, *entity)
        }),
    }
}

/// Live Home's clock row at `size`, the walk button on it, and the row as it is without that
/// button.
fn with_and_without_the_walk_button(size: UVec2) -> (ClockRow, Rect, ClockRow) {
    let scratch = Scratch::new("foot-clock-row");
    let mut screen = Entity::PLACEHOLDER;
    let mut app = live_home_app(&scratch, |app| {
        add_ui_layout(app);
        app.add_plugins(ButtonPlugin);
        screen = open_the_screen(app);
    });
    load_theme_fonts(&mut app);
    resize_view(&mut app, screen, size, 1.);
    settle(&mut app);
    let world = app.world_mut();
    let button = world
        .query_filtered::<Entity, With<WalkButton>>()
        .single(world)
        .unwrap();
    let with_it = clock_row(&mut app);
    let walk = rect_on_screen(&app, button);
    app.world_mut().despawn(button);
    settle(&mut app);
    (with_it, walk, clock_row(&mut app))
}

#[test]
fn the_walk_button_stands_after_3x_and_moves_neither_the_date_nor_a_time_button() {
    for size in [SCREEN, UVec2::new(1920, 1080)] {
        let (with_it, walk, without) = with_and_without_the_walk_button(size);
        assert_eq!(with_it.buttons, ClockButtons::Full, "{size}");
        assert_eq!(with_it.date, without.date, "{size}");
        assert_eq!(with_it.time_buttons, without.time_buttons, "{size}");
        let triple = with_it.time_buttons[3];
        assert!(walk.min.x > triple.max.x, "{size}: {walk:?} {triple:?}");
        assert_eq!((walk.min.y, walk.max.y), (triple.min.y, triple.max.y));
        assert!(walk.max.x <= size.x as f32, "{size}: {walk:?}");
    }
}

/// The walks click these points (`tools/walk_settings_help.sh`, `tools/walk_month_end.sh`).
#[test]
fn at_1280_by_720_the_time_buttons_are_where_the_walks_click_them() {
    let (row, walk, _) = with_and_without_the_walk_button(SCREEN);
    let middles = row.time_buttons.map(|button| button.center());
    for (middle, x) in middles.into_iter().zip([759., 789., 827., 873.]) {
        assert!(middle.distance(Vec2::new(x, 28.)) <= 1., "{middle}");
    }
    assert!(
        walk.center().distance(Vec2::new(918., 28.)) <= 1.,
        "{walk:?}"
    );
}

#[test]
fn in_a_low_window_the_row_with_the_walk_button_ends_where_it_ended_without_it() {
    let (with_it, walk, without) = with_and_without_the_walk_button(UVec2::new(720, 400));
    assert_eq!(with_it.buttons, ClockButtons::Compact);
    assert!(
        (walk.max.x - without.time_buttons[3].max.x).abs() <= 1.,
        "{walk:?}"
    );
    let triple = with_it.time_buttons[3];
    assert_eq!((walk.min.y, walk.max.y), (triple.min.y, triple.max.y));
    assert!(with_it.date.min.x >= 0. && with_it.date.max.x <= with_it.time_buttons[0].min.x);
}
