use bevy::input::ButtonState::{Pressed, Released};
use bevy::input::mouse::MouseMotion;
use bevy::tasks::AsyncComputeTaskPool;
use gt_collision::SolidMesh;
use gt_settings::{Dialog, SettingsOpen};

use super::*;
use crate::{
    home::{
        cover_map::CoverMap,
        driver::{ChosenMonth, HomeGame, HomeSpeed},
        ground::StreetGrid,
        input::{ShelfTool, test_view},
        live_home_app, live_home_app_with, reach_tick,
        tests::stand_the_clock_at,
        walkers::WalkClock,
        watch::WatchView,
    },
    tests::{Scratch, key, mouse, tap},
};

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
    let mut app = live_home_app_with(scratch, &["--walk-trial"], |_| {});
    stand_the_clock_at(&mut app, 2);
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
    world.insert_resource(Square::flat(at));
    (app, window)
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

#[test]
fn without_the_flag_there_is_no_button_and_no_system() {
    let scratch = Scratch::new("foot-off");
    let mut app = live_home_app(&scratch, |_| {});
    stand_the_clock_at(&mut app, 2);
    tap(&mut app, KeyCode::KeyG);
    let world = app.world_mut();
    assert!(!world.contains_resource::<Trial>());
    assert_eq!(world.query::<&WalkButton>().iter(world).count(), 0);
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
    assert!(words.iter().any(|text| text == KEYS_WHILE_WALKING));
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

#[test]
fn the_walk_trial_is_only_for_live_home() {
    use crate::args::parse;
    assert!(parse(&["--walk-trial".into()]).unwrap().walk_trial);
    assert!(parse(&["--walk-trial".into(), "--speed".into(), "2".into()]).is_err());
    for other in ["--rock-city", "--skip-menu", "--bot"] {
        assert!(parse(&[other.into(), "--walk-trial".into()]).is_err());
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
        app.insert_resource(wrong);
        click(&mut app);
        assert!(!app.world().contains_resource::<OnFoot>());
    }
    app.insert_resource(Square::flat(paving));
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
    let world = app.world_mut();
    let said = world
        .query_filtered::<&Text, With<HomeNotice>>()
        .iter(world)
        .any(|text| text.0 == SolidError::WrongCity.to_string());
    assert!(said);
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
    world.insert_resource(square);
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
    assert!(world.resource::<Square>().is_indoors(over));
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
