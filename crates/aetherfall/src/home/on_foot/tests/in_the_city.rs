//! The walk on the cells of a made-up city, through the whole app.

use std::{
    future::poll_fn,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::Poll,
    time::{Duration, Instant},
};

use bevy::{
    tasks::{TaskPool, block_on},
    time::TimeUpdateStrategy,
    world_serialization::{WorldAsset, WorldAssetRoot, WorldInstanceSpawner},
};
use serde_json::{Value, json};

use super::super::{
    ground::tests::{
        baked,
        greenhouse::{HALF_DEEP, add_greenhouse},
        ground_tiles, pins,
        rooms::{HOUSE, add_rooms},
        wall,
        water::{FILE_NAME, Pond, water_file},
    },
    solid,
    stone::{self, Footing, StoneFiles},
};
use super::*;
use crate::home::art::greenhouse::StandingHouse;

type Face = [Vec3; 3];

const WAIT: Duration = Duration::from_secs(30);
/// Eight units north of the place under the pointer, over a border of cells.
const NORTH_EDGE: f32 = 92.;
const CITY_WORDS: &str = "Click any clear street to start. Right click to cancel.";

/// Level paving at `height` over the city's root, round the place under the test's pointer. Two
/// cells meet in it at z = 96.
fn paving(height: f32) -> Vec<Face> {
    let centre = Vec3::new(0., height, 100.);
    ground_tiles(-30., 30., 2.)
        .into_iter()
        .map(|face| face.map(|corner| corner + centre))
        .collect()
}

/// `trial` with no stone yet: the cells of a city round the place under the pointer are still to
/// be read.
struct Town {
    app: App,
    /// The place under the pointer.
    at: Vec3,
    cells: Scratch,
    _home: Scratch,
}

fn town(test: &str, faces: impl FnOnce(f32) -> Vec<Face>) -> Town {
    town_with(test, faces, |_| {})
}

/// `faces` gets the height of the street over the city's root.
fn town_with(
    test: &str,
    faces: impl FnOnce(f32) -> Vec<Face>,
    prepare: impl FnOnce(&mut App),
) -> Town {
    let home = Scratch::new(&format!("walk-town-{test}"));
    let (mut app, _) = trial_with(&home, prepare);
    let table = &app.world().resource::<HomeLook>().table;
    let at = Vec3::new(3., table.ground_height_m([3., 100.]), 100.);
    let cells = baked(
        &format!("walk-{test}"),
        &faces(at.y - table.root_height_m()),
    );
    app.world_mut().remove_resource::<Stone>();
    app.insert_resource(StoneFiles {
        cells: Some(cells.0.clone()),
        square: None,
        city: pins(),
    });
    app.insert_resource(CoverMap::of_boxes(&[(
        [-30., at.y - 1., 70.],
        [30., at.y, 130.],
    )]));
    Town {
        app,
        at,
        cells,
        _home: home,
    }
}

/// Pictures until `done`, however long the reads off the picture's thread take.
fn until(app: &mut App, mut done: impl FnMut(&mut App) -> bool) {
    let began = Instant::now();
    while !done(app) {
        assert!(began.elapsed() < WAIT, "still waiting");
        app.update();
        std::thread::yield_now();
    }
}

fn mark_is_shown(app: &mut App) -> bool {
    let mark = app.world().resource::<Trial>().mark;
    mark.and_then(|mark| app.world().get::<Visibility>(mark)) == Some(&Visibility::Visible)
}

fn is_held(app: &App, at: Vec3) -> bool {
    app.world()
        .get_resource::<Stone>()
        .is_some_and(|stone| stone.knows(at))
}

/// Presses Walk and starts the walk as soon as the mark shows.
fn start(app: &mut App) -> Entity {
    tap(app, KeyCode::KeyG);
    until(app, mark_is_shown);
    click(app);
    app.world().resource::<OnFoot>().figure
}

fn stone_of(cells: Option<&Path>, square: &Path, root: f32) -> Result<Stone, SolidError> {
    AsyncComputeTaskPool::get_or_init(TaskPool::default);
    let files = StoneFiles {
        cells: cells.map(Path::to_path_buf),
        square: Some(square.into()),
        city: pins(),
    };
    block_on(Stone::read(files, root))
}

fn house_models(app: &mut App) -> usize {
    let world = app.world_mut();
    world
        .query::<&WorldAssetRoot>()
        .iter(world)
        .filter(|root| {
            root.0
                .path()
                .is_some_and(|path| path.source().as_str() == Some("house"))
        })
        .count()
}

#[test]
fn a_city_with_cells_is_walked_over_their_border() {
    let mut town = town("border", paving);
    let app = &mut town.app;
    tap(app, KeyCode::KeyG);
    until(app, mark_is_shown);
    assert!(says(app, CITY_WORDS));
    click(app);

    key(app, KeyCode::KeyW, Pressed);
    key(app, KeyCode::ShiftLeft, Pressed);
    until(app, |app| feet(app).z < 90.);

    assert!((feet(app).y - town.at.y).abs() < 0.02, "{}", feet(app));
}

/// Where the walker of a new town of `faces` has got to north with these keys held down.
fn stop_north(test: &str, faces: impl FnOnce(f32) -> Vec<Face>, codes: &[KeyCode]) -> Vec3 {
    let mut town = town(test, faces);
    let at = town.at;
    let app = &mut town.app;
    start(app);
    until(app, |app| is_held(app, at - Vec3::Z * 6.));
    for &code in codes {
        key(app, code, Pressed);
    }
    updates(app, 200);
    feet(app)
}

/// `paving` with `change` done to each corner north of the edge at z = 92.
fn paving_with_north(height: f32, change: impl Fn(Vec3) -> Vec3) -> Vec<Face> {
    let is_north = |face: &Face| face.iter().all(|corner| corner.z <= NORTH_EDGE);
    paving(height)
        .into_iter()
        .map(|face| {
            if is_north(&face) {
                face.map(&change)
            } else {
                face
            }
        })
        .collect()
}

fn across_the_edge(bottom: f32, high: f32) -> Vec<Face> {
    wall(Vec3::new(-9., bottom, NORTH_EDGE), Vec3::X * 0.8, high)
}

fn ending_at_a_wall(height: f32) -> Vec<Face> {
    [paving(height), across_the_edge(height, 6.)].concat()
}

fn ending_at_a_rim(height: f32) -> Vec<Face> {
    paving_with_north(height, |corner| corner - Vec3::Y * 12.)
}

/// Its bed alone would let a body step down: the baker's unseen band stops it.
fn ending_at_the_water(height: f32) -> Vec<Face> {
    let bed = paving_with_north(height, |corner| corner - Vec3::Y * 0.6);
    [bed, across_the_edge(height - 1., 5.5)].concat()
}

/// `apart` is how far from each other a run and a roll may end there.
fn check_a_long_roll_at(name: &str, faces: fn(f32) -> Vec<Face>, apart: f32) {
    let keys = [KeyCode::KeyW, KeyCode::ShiftLeft];
    let run = stop_north(&format!("run-{name}"), faces, &keys);
    let roll = stop_north(&format!("roll-{name}"), faces, &[KeyCode::Digit2]);

    assert!(
        run.z > NORTH_EDGE - 0.1 && run.z < NORTH_EDGE + 2.,
        "{name}: {run}"
    );
    assert!(roll.distance(run) < apart, "{name}: {roll}, the run {run}");
}

#[test]
fn a_long_roll_stops_at_a_wall_and_the_water_where_a_run_does() {
    check_a_long_roll_at("wall", ending_at_a_wall, 0.1);
    check_a_long_roll_at("water", ending_at_the_water, 0.1);
}

#[test]
fn a_roll_stops_at_a_rim_but_a_runner_lands_in_the_lower_yard() {
    let roll = stop_north("roll-rim", ending_at_a_rim, &[KeyCode::Digit2]);
    assert!(
        (NORTH_EDGE - 0.1..NORTH_EDGE + 0.5).contains(&roll.z),
        "{roll}"
    );

    let mut town = town("run-rim", ending_at_a_rim);
    let at = town.at;
    let app = &mut town.app;
    start(app);
    until(app, |app| is_held(app, at - Vec3::Z * 6.));
    key(app, KeyCode::KeyW, Pressed);
    key(app, KeyCode::ShiftLeft, Pressed);
    // Stop at first contact, before a long run would leave this test's lower yard too.
    for _ in 0..200 {
        app.update();
        if feet(app).y < at.y - 11.99
            && app.world().resource::<OnFoot>().walker.posture == Posture::Standing
        {
            break;
        }
    }
    let run = feet(app);
    assert!(
        run.z < NORTH_EDGE && (run.y - at.y + 12.).abs() < 0.01,
        "{run}"
    );
    assert_eq!(
        app.world().resource::<OnFoot>().walker.posture,
        Posture::Standing
    );
}

#[test]
fn a_roll_ends_before_a_cell_that_cannot_be_read() {
    let mut town = town("roll-failed", paving);
    std::fs::write(town.cells.0.join("0_2.solid"), b"other").unwrap();
    let app = &mut town.app;
    start(app);

    key(app, KeyCode::Digit2, Pressed);
    // A roll that nothing stops takes twice as long.
    updates(app, 8);

    let at = feet(app);
    assert!((96. ..99.).contains(&at.z), "{at}");
    let posture = app.world().resource::<OnFoot>().walker.posture;
    assert_eq!(posture, Posture::Standing);
}

#[test]
fn a_greenhouse_that_the_picture_shows_stops_the_walker() {
    let mut town = town("greenhouse", paving);
    add_greenhouse(&town.cells);
    let plot = town.at - Vec3::Z * 15.;
    town.app.world_mut().spawn(StandingHouse(plot));
    let app = &mut town.app;
    start(app);

    check_the_glass_behind_stops(app, plot);
}

fn check_the_glass_behind_stops(app: &mut App, plot: Vec3) {
    key(app, KeyCode::KeyW, Pressed);
    key(app, KeyCode::ShiftLeft, Pressed);
    updates(app, 200);

    let body = app.world().resource::<OnFoot>().rules.body().radius_m;
    let glass_behind = plot.z - HALF_DEEP;
    let gap = feet(app).z - glass_behind;
    assert!((gap - body).abs() < 0.1, "{gap} from the glass");
}

#[test]
fn a_greenhouse_that_is_built_during_a_walk_stops_the_walker_too() {
    let mut town = town("greenhouse-built", paving);
    add_greenhouse(&town.cells);
    let plot = town.at - Vec3::Z * 15.;
    let app = &mut town.app;
    start(app);
    app.world_mut().spawn(StandingHouse(plot));
    until(app, |app| {
        let body = app.world().resource::<OnFoot>().rules.body();
        let glass_behind = plot - Vec3::Z * HALF_DEEP;
        let stone = app.world().resource::<Stone>();
        stone.knows(glass_behind) && !stone.is_clear(glass_behind, body)
    });

    check_the_glass_behind_stops(app, plot);
}

#[test]
fn a_new_greenhouse_waits_for_the_lying_walkers_boots() {
    let mut town = town("greenhouse-boots", paving);
    add_greenhouse(&town.cells);
    let app = &mut town.app;
    start(app);
    key(app, KeyCode::ControlLeft, Pressed);
    until(app, |app| is_lying(app));

    // The heels reach 2.88 city units behind the middle, past the 2-unit tile border.
    let near = feet(app) + Vec3::Z * 2.5;
    let far = near + Vec3::X * 14.;
    let wall_is_solid = |app: &App, at| {
        let stone = app.world().resource::<Stone>();
        stone.knows(at) && !stone.is_clear(at, app.world().resource::<OnFoot>().rules.body())
    };
    for wall in [near, far] {
        app.world_mut()
            .spawn(StandingHouse(wall + Vec3::Z * HALF_DEEP));
    }
    // Both changes share a tile. The other wall proves that the read has finished.
    until(app, |app| wall_is_solid(app, far));
    assert!(is_lying(app));
    assert!(
        !wall_is_solid(app, near),
        "glass appeared through the boots"
    );

    key(app, KeyCode::ControlLeft, Released);
    until(app, |app| wall_is_solid(app, near));
    assert_eq!(posture(app), Posture::Standing);
}

#[test]
fn a_greenhouse_could_hide_the_street_from_the_pointer() {
    let mut town = town("greenhouse-sight", paving);
    add_greenhouse(&town.cells);
    let (street, plot) = (town.at, town.at - Vec3::Z * 7.5);
    let app = &mut town.app;
    tap(app, KeyCode::KeyG);
    until(app, mark_is_shown);
    app.world_mut().spawn(StandingHouse(plot));
    app.update();
    let world = app.world();
    let Stone::City(ground) = world.resource::<Stone>() else {
        panic!("the city has cells");
    };
    let eye = street + Vec3::new(0., 12., -30.);
    let ray = Ray3d::new(eye, Dir3::new(street - eye).unwrap());
    let (rules, table) = (
        world.resource::<Trial>().rules,
        &world.resource::<HomeLook>().table,
    );

    let places = stone::sight_of_the_street(ray, &rules, table, None, ground).unwrap();

    let over_the_street = |place: &&Vec3| place.y > street.y + rules.limits().up_m + 0.1;
    let hidden: Vec<_> = places.iter().filter(over_the_street).collect();
    assert!(!hidden.is_empty(), "{places:?}");
    assert!(
        hidden
            .iter()
            .all(|place| (place.z - plot.z).abs() <= HALF_DEEP)
    );
}

#[test]
fn cells_that_cannot_be_walked_leave_the_square() {
    let scratch = Scratch::new("walk-town-refused");
    let square = scratch.0.join("square.solid");
    let mut bytes = solid::tests::file();
    bytes[8..40].fill(0x1a);
    std::fs::write(&square, bytes).unwrap();
    let cells = baked("walk-refused", &paving(0.));
    let is_square = |folder| matches!(stone_of(folder, &square, 0.), Ok(Stone::Square(_)));
    let sound_city = stone_of(Some(&cells.0), &square, 0.);
    assert!(matches!(sound_city, Ok(Stone::City(_))));
    assert!(is_square(None));
    assert!(is_square(Some(&scratch.0)), "a folder without an index");

    let index = cells.0.join("cells.json");
    let sound = std::fs::read(&index).unwrap();
    for (field, other) in [
        ("register_sha256", json!("3c".repeat(32))),
        ("flow_sha256", json!("3c".repeat(32))),
        ("steps_per_unit", json!(64)),
    ] {
        let mut changed: Value = serde_json::from_slice(&sound).unwrap();
        changed[field] = other;
        std::fs::write(&index, changed.to_string()).unwrap();
        assert!(is_square(Some(&cells.0)), "{field}");
    }
}

#[test]
fn the_house_has_rooms_where_the_citys_index_names_them() {
    let cells = baked("walk-has-rooms", &paving(0.));
    let has_rooms = || stone_of(Some(&cells.0), &cells.0, 0.).unwrap().has_rooms();
    assert!(!has_rooms());

    add_rooms(&cells, &paving(0.), HOUSE);

    assert!(has_rooms());
}

#[test]
fn the_mark_waits_for_the_ground_under_the_pointer() {
    let mut town = town("late-mark", paving);
    let app = &mut town.app;
    key(app, KeyCode::KeyG, Pressed);
    app.update();

    until(app, |app| app.world().contains_resource::<Stone>());

    assert!(!mark_is_shown(app), "nothing is held yet");
    until(app, mark_is_shown);
}

/// `town` under a height map that has stone 60 units over the street: the pointer's ray goes under it
/// south of z = 128, in the cell behind the street's.
fn town_in_a_ravine(test: &str) -> Town {
    let mut town = town(test, paving);
    let y = town.at.y;
    town.app.insert_resource(CoverMap::of_boxes(&[(
        [-30., y - 1., 70.],
        [30., y + 60., 170.],
    )]));
    town
}

#[test]
fn the_mark_waits_for_all_cells_whose_stone_could_hide_the_street() {
    let mut sound = town_in_a_ravine("sound-sight");
    tap(&mut sound.app, KeyCode::KeyG);
    until(&mut sound.app, mark_is_shown);
    let before_the_street = Vec3::new(3., sound.at.y, 129.);
    assert!(is_held(&sound.app, before_the_street));

    let mut hidden = town_in_a_ravine("lost-sight");
    let south = hidden.cells.0.join("0_4.solid");
    let mut bytes = std::fs::read(&south).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    std::fs::write(&south, bytes).unwrap();
    let at = hidden.at;
    tap(&mut hidden.app, KeyCode::KeyG);
    until(&mut hidden.app, |app| is_held(app, at));
    updates(&mut hidden.app, 20);

    assert!(!mark_is_shown(&mut hidden.app));
    click(&mut hidden.app);
    until(&mut hidden.app, |app| says(app, NO_START_HERE));
}

#[test]
fn a_city_without_a_height_map_can_be_walked_too() {
    let mut town = town("no-map", paving);
    town.app.insert_resource(CoverMap::given_up());

    tap(&mut town.app, KeyCode::KeyG);

    until(&mut town.app, mark_is_shown);
}

#[test]
fn no_mark_shows_where_a_body_has_no_room() {
    let mut town = town("no-room", |height| {
        let mut faces = paving(height);
        // So low that the pointer looks over it, half a unit beside its place.
        faces.extend(wall(Vec3::new(2.5, height, 95.), Vec3::Z * 0.35, 0.5));
        faces
    });
    let at = town.at;
    let app = &mut town.app;
    tap(app, KeyCode::KeyG);

    until(app, |app| is_held(app, at));
    app.update();

    assert!(!mark_is_shown(app));
}

#[test]
fn the_stone_is_held_before_the_step_and_before_the_mark_of_the_same_picture() {
    fn between_the_step_and_the_hold() {}
    fn between_the_mark_and_the_hold() {}
    let scratch = Scratch::new("walk-town-step-order");
    let mut app = live_home_app(&scratch, |_| {});
    assert!(!has_an_order_with(
        &mut app,
        between_the_step_and_the_hold
            .after(step)
            .before(stone::hold)
    ));
    let scratch = Scratch::new("walk-town-mark-order");
    let mut app = live_home_app(&scratch, |_| {});
    assert!(!has_an_order_with(
        &mut app,
        between_the_mark_and_the_hold
            .after(point)
            .before(stone::hold)
    ));
}

#[test]
fn minimum_walk_keeps_the_gate_shut_and_clears_the_waiting_hall_on_exit() {
    let mut town = town_with("waiting-hall", paving, |app| {
        app.init_asset::<WorldAsset>()
            .init_resource::<WorldInstanceSpawner>();
    });
    add_rooms(&town.cells, &paving(0.), HOUSE);
    let app = &mut town.app;
    app.insert_resource(crate::graphics::StartupGraphics::Minimum);
    let roots = |world: &mut World| world.query::<&rooms::HouseModel>().iter(world).count();
    for _ in 0..2 {
        start(app);
        assert_eq!(roots(app.world_mut()), 4);
        assert_eq!(house_models(app), 3);
        assert!(!app.world().resource::<rooms::House>().lets_a_body_through());
        tap(app, KeyCode::KeyG);
        assert_eq!(roots(app.world_mut()), 0);
    }
}

#[test]
fn leaving_takes_the_citys_stone_and_the_next_walk_reads_it_again() {
    let with_scenes = |app: &mut App| {
        app.init_asset::<WorldAsset>()
            .init_resource::<WorldInstanceSpawner>();
    };
    let mut town = town_with("again", paving, with_scenes);
    add_rooms(&town.cells, &paving(0.), HOUSE);
    let app = &mut town.app;
    for walk in ["first", "second"] {
        let figure = start(app);
        // Three rooms and the gate.
        assert_eq!(house_models(app), 4, "{walk}");

        tap(app, KeyCode::KeyG);

        assert!(!app.world().contains_resource::<Stone>(), "{walk}");
        assert!(app.world().get_entity(figure).is_err(), "{walk}");
        assert_eq!(house_models(app), 0, "{walk}");
    }
}

#[test]
fn a_click_right_after_g_starts_the_walk_once_the_stone_is_there() {
    let mut town = town("click-at-once", paving);
    let at = town.at;
    let app = &mut town.app;
    tap(app, KeyCode::KeyG);
    let gate = hold_the_loading_back(app);

    click(app);
    // Nobody waits with the pointer on the place.
    move_the_pointer_away(app);
    updates(app, 5);
    assert!(!app.world().contains_resource::<OnFoot>());
    gate.store(true, Ordering::Release);
    until(app, |app| app.world().contains_resource::<OnFoot>());

    assert!(feet(app).xz().distance(at.xz()) < 0.5, "{}", feet(app));
}

#[test]
fn a_right_click_forgets_a_click_that_waits() {
    let mut town = town("click-taken-back", paving);
    let app = &mut town.app;
    tap(app, KeyCode::KeyG);
    let _shut = hold_the_loading_back(app);
    click(app);
    mouse(app, MouseButton::Right, Pressed);
    app.update();
    mouse(app, MouseButton::Right, Released);

    tap(app, KeyCode::KeyG);
    until(app, mark_is_shown);
    updates(app, 20);

    assert!(!app.world().contains_resource::<OnFoot>());
}

/// The city's stone as it is right after G, and until the gate that is returned opens.
fn hold_the_loading_back(app: &mut App) -> Arc<AtomicBool> {
    let world = app.world_mut();
    world.remove_resource::<Stone>();
    let root = world.resource::<HomeLook>().table.root_height_m();
    let loading = stone::load(world.get_resource::<StoneFiles>(), root);
    let gate = Arc::new(AtomicBool::new(false));
    let opened = gate.clone();
    let behind_the_gate = AsyncComputeTaskPool::get().spawn(async move {
        poll_fn(|context| {
            if opened.load(Ordering::Acquire) {
                return Poll::Ready(());
            }
            context.waker().wake_by_ref();
            Poll::Pending
        })
        .await;
        loading.await
    });
    world.resource_mut::<Trial>().loading = Some(behind_the_gate);
    gate
}

#[test]
fn a_click_that_waits_is_forgotten_when_home_is_left() {
    let mut town = town("click-leave-home", paving);
    let app = &mut town.app;
    tap(app, KeyCode::KeyG);
    let _shut = hold_the_loading_back(app);
    click(app);

    tap(app, KeyCode::F9);
    tap(app, KeyCode::F9);
    tap(app, KeyCode::KeyG);
    until(app, |app| app.world().contains_resource::<Stone>());
    updates(app, 20);

    assert!(app.world().resource::<Trial>().mark.is_some());
    assert!(!app.world().contains_resource::<OnFoot>());
}

#[test]
fn a_click_that_waits_is_forgotten_under_a_window_and_the_player_is_told() {
    let mut town = town("click-under-a-window", paving);
    let app = &mut town.app;
    tap(app, KeyCode::KeyG);
    let gate = hold_the_loading_back(app);
    click(app);

    let window = app.world_mut().spawn(Dialog::default()).id();
    app.update();
    assert!(says(app, CLICK_AGAIN));
    app.world_mut().despawn(window);
    gate.store(true, Ordering::Release);
    until(app, mark_is_shown);

    assert!(!app.world().contains_resource::<OnFoot>());
}

fn move_the_pointer_away(app: &mut App) {
    let world = app.world_mut();
    let mut windows = world.query::<&mut Window>();
    for mut window in windows.iter_mut(world) {
        window.set_cursor_position(Some(Vec2::new(2., 2.)));
    }
}

#[test]
fn a_right_click_on_the_mark_takes_the_citys_stone() {
    let mut town = town("right-click", paving);
    let app = &mut town.app;
    tap(app, KeyCode::KeyG);
    until(app, mark_is_shown);

    mouse(app, MouseButton::Right, Pressed);
    app.update();

    assert!(app.world().resource::<Trial>().mark.is_none());
    assert!(!app.world().contains_resource::<Stone>());
}

#[test]
fn leaving_home_takes_the_citys_stone() {
    let mut town = town("leave-home", paving);
    let app = &mut town.app;
    start(app);

    tap(app, KeyCode::F9);

    assert!(!app.world().contains_resource::<OnFoot>());
    assert!(!app.world().contains_resource::<Stone>());
}

#[test]
fn the_square_stays_when_a_walk_ends() {
    let scratch = Scratch::new("walk-town-square-stays");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);

    tap(&mut app, KeyCode::KeyG);

    assert!(!app.world().contains_resource::<OnFoot>());
    assert!(matches!(
        app.world().get_resource::<Stone>(),
        Some(Stone::Square(_))
    ));
}

#[test]
fn a_cell_that_cannot_be_read_says_so_once_where_it_stops_the_body() {
    let mut town = town("failed", paving);
    let north = town.cells.0.join("0_2.solid");
    let mut bytes = std::fs::read(&north).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    std::fs::write(&north, bytes).unwrap();
    let app = &mut town.app;
    start(app);
    key(app, KeyCode::KeyW, Pressed);
    until(app, |app| says(app, NOT_WALKED_YET));
    let world = app.world_mut();
    let mut notices = world.query_filtered::<&mut Text, With<HomeNotice>>();
    for mut notice in notices.iter_mut(world) {
        notice.0.clear();
    }

    // In short pictures the body walks some steps more and is stopped after them.
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(5)));
    app.world_mut().resource_mut::<OnFoot>().walker.feet.z = 96.1;
    updates(app, 60);

    assert!((96. ..96.05).contains(&feet(app).z), "{}", feet(app));
    assert!(!says(app, NOT_WALKED_YET));
}

#[test]
fn the_eye_asks_the_height_map_only_past_the_cells_that_are_held() {
    let mut town = town("eye", paving);
    let at = town.at;
    let app = &mut town.app;
    start(app);
    // A roof far over the whole street.
    app.insert_resource(CoverMap::of_boxes(&[(
        [-60., at.y, 40.],
        [60., at.y + 60., 400.],
    )]));
    updates(app, 10);
    let near = view(app).1.translation;
    assert!(near.y < at.y + 30., "{near}");

    // Behind the cells of this city.
    app.world_mut().resource_mut::<OnFoot>().eye.arm_m = 40.;
    updates(app, 10);

    let far = view(app).1.translation;
    assert!(far.y > at.y + 60., "{far}");
}

#[test]
fn in_the_city_too_the_shut_gate_stops_body_and_eye() {
    let scratch = Scratch::new("walk-town-gate");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);
    let root_m = stand_before_the_gate(&mut app);
    // The paving goes on through the gateway, at the height of the hall's floor.
    let floor: Vec<Face> = ground_tiles(-32., 32., 2.)
        .into_iter()
        .map(|face| face.map(|corner| corner + Vec3::Y * 57.))
        .collect();
    let cells = baked("walk-gate", &floor);
    app.insert_resource(stone_of(Some(&cells.0), &cells.0, root_m).unwrap());
    let behind_the_gate = Vec3::new(2., root_m + 57., -12.);
    until(&mut app, |app| is_held(app, behind_the_gate));
    updates(&mut app, 3);
    let eye = view(&mut app).1.translation;
    assert!((-7.6..0.).contains(&eye.z), "before the leaves: {eye}");

    key(&mut app, KeyCode::KeyS, Pressed);
    updates(&mut app, 200);

    let stopped = feet(&app);
    assert!((-7.6..-5.).contains(&stopped.z), "{stopped}");
    app.insert_resource(rooms::House::ready());
    updates(&mut app, 200);
    assert!(feet(&app).z < -9.2, "{}", feet(&app));
}

/// The whole way from the key to the water's file, with the gate and the people between.
#[test]
fn a_jump_into_deep_water_leads_back_to_the_take_off() {
    for is_there_water in [true, false] {
        let mut town = town(&format!("water-{is_there_water}"), paving);
        let app = &mut town.app;
        let street = town.at.y - app.world().resource::<HomeLook>().table.root_height_m();
        if is_there_water {
            let north = Vec2::new(-20., 75.)..Vec2::new(20., 98.5);
            flood(&town.cells, street, 0.6, north);
        }
        start(app);
        until(app, |app| is_held(app, town.at - Vec3::Z * 6.));
        key(app, KeyCode::KeyW, Pressed);
        updates(app, 2);
        let from = feet(app);
        assert!(from.z > 99., "{from}");
        tap(app, KeyCode::Space);
        highest_until_landed(app);
        let end = feet(app);
        if is_there_water {
            assert_eq!(end, from);
        } else {
            assert!(end.z < 98., "{end}");
        }
    }
}

/// Water so deep over the street, in city units.
fn flood(cells: &Scratch, street: f32, depth: f32, plan: std::ops::Range<Vec2>) {
    let pond = Pond {
        low: plan.start,
        high: plan.end,
        surface: street + depth,
        bed: street,
    };
    std::fs::write(cells.0.join(FILE_NAME), water_file(&[pond])).unwrap();
}

#[test]
fn a_walk_begins_in_shallow_water_and_never_in_deep() {
    for (centimetres, begins) in [(9_u8, true), (11, false)] {
        let mut town = town(&format!("begins-{centimetres}"), paving);
        let app = &mut town.app;
        let street = town.at.y - app.world().resource::<HomeLook>().table.root_height_m();
        let everywhere = Vec2::new(-20., 80.)..Vec2::new(20., 120.);
        flood(
            &town.cells,
            street,
            f32::from(centimetres) * 0.03,
            everywhere,
        );
        tap(app, KeyCode::KeyG);
        until(app, |app| is_held(app, town.at));
        updates(app, 5);
        assert_eq!(mark_is_shown(app), begins, "{centimetres} cm");
    }
}

#[test]
fn space_takes_a_fitted_climb_across_a_seam_and_a_menu_holds_it() {
    let mut town = town("climb-space", |height| {
        let at = Vec3::new(3., height, 100.);
        climb::obstacle(1., 0.07, 0.)
            .into_iter()
            .map(|face| face.map(|p| at + p * 3.))
            .collect()
    });
    std::fs::write(town.cells.0.join(FILE_NAME), water_file(&[])).unwrap();
    let app = &mut town.app;
    start(app);
    until(app, |app| is_held(app, town.at - Vec3::Z * 7.));
    app.world_mut().resource_mut::<OnFoot>().walker.has_climb = true;
    tap(app, KeyCode::Space);
    let held = posture(app);
    assert!(matches!(held, Posture::Climbing(_)), "{held:?}");
    tap(app, KeyCode::Escape);
    let mark = (feet(app), posture(app));
    updates(app, 12);
    assert_eq!((feet(app), posture(app)), mark);
    tap(app, KeyCode::Escape);
    updates(app, 100);
    assert_eq!(posture(app), Posture::Standing);
    let end = feet(app);
    assert!(end.z < 96. && (end.y - town.at.y).abs() < 0.02, "{end}");
}
