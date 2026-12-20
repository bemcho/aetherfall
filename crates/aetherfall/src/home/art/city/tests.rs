//! The new city's states and its placing, over the made-up city of `files::fixtures` and a
//! `StreamedModels` the tests fill by hand where a real card would.

use std::time::{Duration, Instant};

use bevy::time::TimeUpdateStrategy;

use super::hide::OldCity;
use super::{
    files::fixtures::{PARTS, write_city},
    *,
};
use crate::{
    camera::{CameraBounds, FocusAlt},
    home::{
        driver::{HomeGame, HomeSpeed, build_home},
        ground::StreetGrid,
        hud::fly_to,
        input::ShelfTool,
        layout::builtin_table,
        pick::{TableSolids, straight_down},
        scene::{PlotOutline, TableDeck},
        tests::run,
        text::HomeText,
    },
    tests::{Scratch, launch_app_with, tap},
    widgets::WorldAnchor,
};

const ROOT_HEIGHT_M: f32 = 1_600.0;
const PLENTY: u64 = 1 << 30;

fn missing_city() -> CityLocation {
    CityLocation {
        art: Err(CityProblem::NoDataFolder),
        layout: None,
    }
}

#[test]
#[ignore = "requires --skip city-dir=<private step 6b folder> and installed city art"]
fn private_city_step7a() {
    let layout = std::env::args()
        .find_map(|arg| arg.strip_prefix("city-dir=").map(PathBuf::from))
        .expect("pass --skip city-dir=<private step 6b folder>");
    let art = locate().unwrap();
    assert!(!files::check_city(&art).unwrap().is_empty());
    let scratch = Scratch::new("city-live-save");
    let copy = scratch.0.join("month.ron");
    std::fs::copy(
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../data/home/saves/board_day8.ron"
        ),
        &copy,
    )
    .unwrap();
    let mut flags = vec![
        "--home",
        "--continue",
        "--home-save",
        copy.to_str().unwrap(),
    ];
    let args = flags
        .iter()
        .map(|flag| (*flag).to_owned())
        .collect::<Vec<_>>();
    let legacy = build_home(&crate::args::parse(&args).unwrap()).unwrap();
    flags.push("--new-city");
    let app = launch_app_with(&scratch, &flags, |app| {
        app.insert_resource(CityLocation {
            art: Ok(art),
            layout: Some(layout),
        });
    });
    let sim = &app.world().resource::<HomeGame>().sim;
    assert!(sim.tick() > 0);
    assert_eq!(sim.tick(), legacy.sim.tick());
    assert_eq!(sim.state_hash(), legacy.sim.state_hash());
    let table = &app.world().resource::<HomeLook>().table;
    assert!(city(&app).fallback.is_some());
    assert!(awaited(app.world()));
    assert_eq!(
        CameraBounds::table(table).focus_alt_m,
        FocusAlt::TableGround
    );
    table.check_plot_count(sim.data().shelf.plots).unwrap();
    assert_eq!(table.places.len(), 11);
    let solids = TableSolids {
        layout: table,
        case: None,
    };
    for part in &table.places {
        let target = fly_to(table, part.place);
        assert_eq!(
            solids.place_under(straight_down((target.x_m, target.y_m))),
            Some(part.place)
        );
    }
}

#[test]
fn new_city_missing_or_invalid_keeps_live_and_f3_on_the_old_table() {
    let scratch = Scratch::new("city-live-missing");
    let save = scratch.0.join("month.ron");
    std::fs::write(scratch.0.join("table_city.ron"), "wrong export").unwrap();
    for location in [
        missing_city(),
        CityLocation {
            art: Ok(scratch.0.clone()),
            layout: None,
        },
        CityLocation {
            art: Ok(scratch.0.clone()),
            layout: Some(scratch.0.clone()),
        },
    ] {
        let flags = [
            "--home",
            "--new",
            "--home-save",
            save.to_str().unwrap(),
            "--new-city",
        ];
        let mut app = launch_app_with(&scratch, &flags, |app| {
            app.insert_resource(location);
        });
        run(&mut app, 2);
        assert!(matches!(city(&app).phase, Phase::Failed));
        assert!(
            app.world()
                .resource::<HomeLook>()
                .table
                .street_grid
                .is_none()
        );
        assert!(app.world_mut().run_system_cached(can_interact).unwrap());
        tap(&mut app, KeyCode::F3);
        assert_eq!(*app.world().resource::<HomeMode>(), HomeMode::Preview);
        assert!(!awaited(app.world()));
        assert!(!app.world_mut().run_system_cached(shows).unwrap());
        assert!(!app.world_mut().run_system_cached(can_interact).unwrap());
    }
}

/// Home with a checked made-up city that is streaming, its parts pinned and none on the card yet.
fn streaming_app(scratch: &Scratch, mode: HomeMode, budget: u64) -> App {
    write_city(&scratch.0);
    let checked = files::check_city(&scratch.0).unwrap();
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            100,
        )))
        .insert_resource(mode)
        .insert_resource(HomeLook {
            table: builtin_table(),
            text: HomeText::builtin().unwrap(),
        })
        .insert_resource(PipelineBacklog::default())
        .insert_resource(StreamedModels::new(budget));
    let mut city = NewCity::new(Ok(scratch.0.clone()));
    city.start_streaming(
        checked,
        &mut app.world_mut().resource_mut::<StreamedModels>(),
    );
    app.insert_resource(city);
    add_streaming_systems(&mut app, || true);
    app
}

/// The card has these parts, as the render world's confirmation would say.
fn land(app: &mut App, parts: impl IntoIterator<Item = usize>) {
    let paths: Vec<&'static str> = app
        .world()
        .resource::<NewCity>()
        .parts
        .iter()
        .map(|part| part.path)
        .collect();
    let mut models = app.world_mut().resource_mut::<StreamedModels>();
    for index in parts {
        models.insert_resident(paths[index], Handle::default());
    }
}

/// The card holds exactly these parts, as if the others were dropped (an out-of-memory recovery
/// drops them) or had never come.
fn card_with(app: &mut App, parts: impl IntoIterator<Item = usize>) {
    let paths: Vec<&'static str> = city(app).parts.iter().map(|part| part.path).collect();
    let mut models = StreamedModels::new(PLENTY);
    for path in &paths {
        models.estimate(path, 1);
        models.pin(path);
    }
    for index in parts {
        models.insert_resident(paths[index], Handle::default());
    }
    app.insert_resource(models);
}

fn city(app: &App) -> &NewCity {
    app.world().resource::<NewCity>()
}

fn covers(app: &mut App) -> usize {
    let world = app.world_mut();
    world
        .query_filtered::<(), With<HomeCover>>()
        .iter(world)
        .count()
}

/// What the loading cover does when the picture is prepared.
fn lift_the_cover(app: &mut App) {
    let world = app.world_mut();
    let covers: Vec<Entity> = world
        .query_filtered::<Entity, With<HomeCover>>()
        .iter(world)
        .collect();
    for cover in covers {
        world.despawn(cover);
    }
}

fn root_visibility(app: &mut App) -> Option<Visibility> {
    let world = app.world_mut();
    world
        .query_filtered::<&Visibility, With<CityRoot>>()
        .iter(world)
        .next()
        .copied()
}

/// The player's picture is never half a city: the old city is hidden only over a complete new
/// one, and the new root is drawn beside the old city only under the loading cover.
fn assert_no_half_city(app: &mut App, when: &str) {
    let old_hidden = app.world_mut().run_system_cached(shows).unwrap();
    let drawn = root_visibility(app) == Some(Visibility::Visible);
    let complete = placed(app).len() == PARTS.len();
    assert!(
        !old_hidden || (drawn && complete),
        "{when}: the old city is hidden and the new one is not complete"
    );
    assert!(
        !drawn || old_hidden || covers(app) > 0,
        "{when}: both cities are in sight"
    );
}

/// A Rock City launch whose city stands complete and shown, its cover lifted.
fn shown_city(scratch: &Scratch) -> App {
    let mut app = streaming_app(scratch, HomeMode::RockCity, PLENTY);
    land(&mut app, 0..PARTS.len());
    run(&mut app, 10);
    assert!(matches!(city(&app).phase, Phase::Shown));
    lift_the_cover(&mut app);
    app
}

/// Runs frames, checking after each that the picture is not half a city.
fn run_watched(app: &mut App, frames: usize) {
    for frame in 0..frames {
        app.update();
        assert_no_half_city(app, &format!("frame {frame}"));
    }
}

/// Each standing part: its number, its parent and its translation.
fn placed(app: &mut App) -> Vec<(usize, Entity, Vec3)> {
    let world = app.world_mut();
    let mut standing = world.query::<(&PartNumber, &ChildOf, &Transform)>();
    let mut placed: Vec<_> = standing
        .iter(world)
        .map(|(number, parent, at)| (number.0, parent.parent(), at.translation))
        .collect();
    placed.sort_by_key(|(number, ..)| *number);
    placed
}

#[test]
fn every_part_stands_at_its_translation_under_one_root_at_1600_m() {
    let scratch = Scratch::new("city-placed");
    let mut app = streaming_app(&scratch, HomeMode::RockCity, PLENTY);
    land(&mut app, 0..PARTS.len());
    run(&mut app, 2);

    let world = app.world_mut();
    let root = world
        .query_filtered::<(Entity, &Transform), With<CityRoot>>()
        .single(world)
        .map(|(root, at)| (root, at.translation))
        .expect("one root, and no second one from a second frame");
    assert_eq!(
        builtin_table().root_height_m(),
        ROOT_HEIGHT_M,
        "the city root is today's deck height"
    );
    assert_eq!(root.1, Vec3::new(0.0, ROOT_HEIGHT_M, 0.0));
    let expected: Vec<_> = PARTS
        .iter()
        .enumerate()
        .map(|(index, (_, _, at))| (index, root.0, Vec3::from(*at)))
        .collect();
    assert_eq!(
        placed(&mut app),
        expected,
        "without the placing no part would stand anywhere, or under another parent"
    );
}

#[test]
fn the_city_shows_only_when_every_part_is_there_and_the_shaders_are_quiet() {
    let scratch = Scratch::new("city-warm");
    let mut app = streaming_app(&scratch, HomeMode::RockCity, PLENTY);
    land(&mut app, [0, 1]);
    run(&mut app, 5);
    assert!(!city(&app).shows(), "one part is still off the card");
    assert_eq!(placed(&mut app).len(), 2, "the two that landed stand");

    land(&mut app, [2]);
    app.world().resource::<PipelineBacklog>().publish(2);
    run(&mut app, 10);
    assert!(
        matches!(city(&app).phase, Phase::Warming(_)) && !city(&app).shows(),
        "the city warms up while the old one still stands, for the cover to hide"
    );
    assert_eq!(root_visibility(&mut app), Some(Visibility::Visible));
    assert_eq!(covers(&mut app), 1, "the warm-up is under the cover");

    app.world().resource::<PipelineBacklog>().publish(0);
    run(&mut app, 6);
    assert!(
        matches!(city(&app).phase, Phase::Shown),
        "quiet shaders end the warm-up"
    );
    assert!(city(&app).shows());
    assert!(!awaited(app.world()), "the cover may lift");
}

#[test]
fn a_city_that_does_not_fit_the_card_is_not_shown_at_all() {
    let scratch = Scratch::new("city-too-big");
    let mut app = streaming_app(&scratch, HomeMode::RockCity, 1);
    run(&mut app, 2);
    assert!(
        matches!(city(&app).phase, Phase::Failed),
        "settled is also true for parts that did not fit, so every part must be counted"
    );
    assert!(placed(&mut app).is_empty());
    assert!(!awaited(app.world()), "the cover has nothing to wait for");
    assert!(!city(&app).shows());
}

#[test]
fn a_city_that_cannot_be_checked_leaves_the_old_one_and_the_cover_free() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(HomeMode::RockCity)
        .insert_resource(NewCity::new(Err(CityProblem::MissingFolder(
            "/nowhere/city".into(),
        ))))
        .add_systems(Update, begin_checking);
    assert!(
        awaited(app.world()),
        "the cover waits for the check in the Rock City view"
    );
    app.update();
    assert!(matches!(city(&app).phase, Phase::Failed));
    assert!(!awaited(app.world()));
    assert!(!city(&app).shows());
}

#[test]
fn live_home_without_the_flag_never_asks_for_the_new_city() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(HomeMode::Live)
        .insert_resource(NewCity::new(Err(CityProblem::NoDataFolder)))
        .add_systems(Update, begin_checking);
    app.update();
    assert!(matches!(city(&app).phase, Phase::Idle));
    assert!(
        !awaited(app.world()),
        "live Home's cover waits for nothing of it"
    );
}

#[test]
fn the_check_pins_every_part_or_fails_naming_the_problem() {
    AsyncComputeTaskPool::get_or_init(bevy::tasks::TaskPool::new);
    for (name, spoil, streams) in [
        ("city-check-good", false, true),
        ("city-check-bad", true, false),
    ] {
        let scratch = Scratch::new(name);
        write_city(&scratch.0);
        if spoil {
            std::fs::remove_file(scratch.0.join("modules/detail/island.glb")).unwrap();
        }
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(HomeMode::RockCity)
            .insert_resource(StreamedModels::new(PLENTY))
            .insert_resource(NewCity::new(Ok(scratch.0.clone())))
            .add_systems(Update, (begin_checking, finish_checking).chain());
        let deadline = Instant::now() + Duration::from_secs(10);
        while matches!(city(&app).phase, Phase::Idle | Phase::Checking(_)) {
            assert!(Instant::now() < deadline, "the check did not end");
            app.update();
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(
            matches!(city(&app).phase, Phase::Streaming),
            streams,
            "{name}"
        );
        if streams {
            assert_eq!(city(&app).parts.len(), PARTS.len());
            assert!(
                !app.world().resource::<StreamedModels>().settled(),
                "every part is pinned, so the city is not settled before it is loaded"
            );
        }
    }
}

#[test]
fn only_the_rock_city_view_shows_the_new_city_when_it_is_ready() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    let cases = [
        (HomeMode::RockCity, Phase::Shown, true),
        (HomeMode::Preview, Phase::Warming(WarmUp::default()), false),
        (HomeMode::Live, Phase::Shown, false),
        (HomeMode::Preview, Phase::Streaming, false),
        (HomeMode::RockCity, Phase::Failed, false),
    ];
    for (mode, phase, shown) in cases {
        let mut city = NewCity::new(Err(CityProblem::NoDataFolder));
        city.phase = phase;
        app.insert_resource(mode).insert_resource(city);
        let answer = app.world_mut().run_system_cached(shows).unwrap();
        assert_eq!(answer, shown, "{mode:?}");
    }
}

#[test]
fn a_key_on_the_town_does_nothing_in_a_rock_city_launch_while_the_new_city_shows() {
    for (new_city_shown, armed) in [(false, true), (true, false)] {
        let scratch = Scratch::new("city-inert");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |app| {
            app.insert_resource(missing_city());
        });
        // The first frame enters Home, and `return_to_streaming` sends a city that draws back to
        // `Streaming` as it does on a return from battle. Show the city only after that.
        run(&mut app, 2);
        if new_city_shown {
            app.world_mut().resource_mut::<NewCity>().phase = Phase::Shown;
        }
        tap(&mut app, KeyCode::KeyB);
        assert_eq!(
            city(&app).shows(),
            new_city_shown,
            "the city holds its phase through the frames the key runs"
        );
        assert_eq!(
            app.world().resource::<ShelfTool>().0,
            armed,
            "B arms the shelf tool on the old city, as before, and on the new one it is ignored \
             (new city shown: {new_city_shown})"
        );
    }
}

/// The old base's labels that `widgets::project_anchors` would place, with where each stands.
fn old_label_anchors(app: &mut App) -> Vec<(Entity, Vec3)> {
    let world = app.world_mut();
    let mut anchors: Vec<_> = world
        .query_filtered::<(Entity, &WorldAnchor), With<OldCity>>()
        .iter(world)
        .map(|(label, anchor)| (label, anchor.0))
        .collect();
    anchors.sort_by_key(|(label, _)| *label);
    anchors
}

fn deck_visibility(app: &mut App) -> Visibility {
    let world = app.world_mut();
    *world
        .query_filtered::<&Visibility, With<TableDeck>>()
        .single(world)
        .unwrap()
}

/// Run the real Home schedules with a stand-in street grid and a card we control.
fn live_stream(scratch: &Scratch) -> App {
    write_city(&scratch.0);
    let save = scratch.0.join("month.ron");
    let flags = ["--home", "--new", "--home-save", save.to_str().unwrap()];
    let mut app = launch_app_with(scratch, &flags, |app| {
        crate::home::tests::add_headless_visibility(app);
        let mut models = StreamedModels::new(PLENTY);
        let mut city = NewCity::awaiting();
        city.fallback = Some(Box::new(builtin_table()));
        city.start_streaming(files::check_city(&scratch.0).unwrap(), &mut models);
        app.insert_resource(city)
            .insert_resource(models)
            .insert_resource(PipelineBacklog::default());
    });
    app.world_mut().resource_mut::<HomeLook>().table.street_grid =
        Some(StreetGrid::new([0, 0], 1, &[Some(0.0)]).unwrap());
    add_streaming_systems(&mut app, in_state(AppState::Home));
    app
}

#[test]
fn new_city_allows_live_input_only_with_its_art_and_restores_the_whole_scene_on_failure() {
    let scratch = Scratch::new("city-live-stream");
    let mut app = live_stream(&scratch);
    run(&mut app, 2);
    assert!(awaited(app.world()));
    assert!(!app.world_mut().run_system_cached(can_interact).unwrap());
    land(&mut app, 0..PARTS.len());
    app.update();
    assert!(matches!(city(&app).phase, Phase::Warming(_)));
    tap(&mut app, KeyCode::KeyB);
    assert!(!app.world().resource::<ShelfTool>().0);
    run(&mut app, 20);
    assert!(app.world_mut().run_system_cached(shows).unwrap());
    assert_eq!(deck_visibility(&mut app), Visibility::Hidden);
    assert_eq!(
        app.world().resource::<CameraBounds>().focus_alt_m,
        FocusAlt::TableGround
    );
    lift_the_cover(&mut app);
    app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::Paused;
    let sim = &app.world().resource::<HomeGame>().sim;
    let before = (sim.tick(), sim.state_hash());
    assert!(!old_label_anchors(&mut app).is_empty());
    tap(&mut app, KeyCode::KeyL);
    assert!(old_label_anchors(&mut app).is_empty());
    tap(&mut app, KeyCode::KeyL);
    assert!(!old_label_anchors(&mut app).is_empty());
    tap(&mut app, KeyCode::F3);
    assert!(app.world_mut().run_system_cached(shows).unwrap());
    tap(&mut app, KeyCode::KeyB);
    assert!(!app.world().resource::<ShelfTool>().0);
    tap(&mut app, KeyCode::F3);
    tap(&mut app, KeyCode::KeyB);
    assert!(app.world().resource::<ShelfTool>().0);
    let world = app.world_mut();
    assert_eq!(
        world
            .query_filtered::<&Visibility, With<PlotOutline>>()
            .iter(world)
            .filter(|visibility| **visibility != Visibility::Hidden)
            .count(),
        2
    );

    card_with(&mut app, [0, 1]);
    app.update();
    assert_eq!(root_visibility(&mut app), Some(Visibility::Hidden));
    assert_eq!(covers(&mut app), 1);
    assert!(!app.world_mut().run_system_cached(can_interact).unwrap());
    app.world_mut().resource_mut::<NewCity>().waited_s = WAIT_LIMIT_S;
    app.update();
    assert!(city(&app).needs_fallback());
    assert!(awaited(app.world()));
    assert!(!app.world_mut().run_system_cached(can_interact).unwrap());
    app.update();
    assert!(city(&app).fallback.is_none());
    assert!(
        app.world()
            .resource::<HomeLook>()
            .table
            .street_grid
            .is_none()
    );
    assert_eq!(
        *app.world().resource::<CameraBounds>(),
        CameraBounds::table(&builtin_table())
    );
    assert_ne!(deck_visibility(&mut app), Visibility::Hidden);
    assert_eq!(root_visibility(&mut app), None);
    assert!(!awaited(app.world()));
    assert!(app.world_mut().run_system_cached(can_interact).unwrap());
    let sim = &app.world().resource::<HomeGame>().sim;
    assert_eq!(before, (sim.tick(), sim.state_hash()));
}

/// The wiring of `hide::add` in the real `city::add`, over the real F3 round trip from live Home.
/// `hide.rs`'s own tests run `hide::add` with a made-up condition.
#[test]
fn the_old_labels_leave_the_label_layout_while_f3_shows_the_new_city_and_come_back_with_f3() {
    let scratch = Scratch::new("city-old-labels");
    let save = scratch.0.join("home-save.ron");
    let flags = ["--home", "--new", "--home-save", save.to_str().unwrap()];
    let mut app = launch_app_with(&scratch, &flags, |app| {
        app.insert_resource(missing_city());
    });
    run(&mut app, 2);
    let live_home = old_label_anchors(&mut app);
    assert!(
        !live_home.is_empty(),
        "live Home has the old base's labels, each with its anchor"
    );

    tap(&mut app, KeyCode::F3);
    assert_eq!(*app.world().resource::<HomeMode>(), HomeMode::Preview);
    app.world_mut().resource_mut::<NewCity>().phase = Phase::Shown;
    run(&mut app, 3);
    assert!(app.world_mut().run_system_cached(shows).unwrap());
    assert!(
        old_label_anchors(&mut app).is_empty(),
        "without `hide::add` in `city::add` the hidden old labels keep their anchors, and \
         `project_anchors` gives them room that a place name then cannot have"
    );

    tap(&mut app, KeyCode::F3);
    assert_eq!(*app.world().resource::<HomeMode>(), HomeMode::Live);
    run(&mut app, 2);
    assert_eq!(
        old_label_anchors(&mut app),
        live_home,
        "live Home must have the same labels at the same points after the trip"
    );
}

#[test]
fn f3_into_the_preview_raises_the_cover_and_a_view_that_waits_for_nothing_raises_none() {
    let scratch = Scratch::new("city-f3-cover");
    let mut app = streaming_app(&scratch, HomeMode::Live, PLENTY);
    run(&mut app, 3);
    assert_eq!(
        covers(&mut app),
        0,
        "live Home waits for nothing of the city"
    );

    *app.world_mut().resource_mut::<HomeMode>() = HomeMode::Preview;
    run(&mut app, 3);
    assert_eq!(
        covers(&mut app),
        1,
        "without it the new city would load and warm up in plain sight over live Home"
    );

    land(&mut app, 0..PARTS.len());
    run(&mut app, 10);
    assert!(city(&app).shows());
    lift_the_cover(&mut app);
    for settled in [Phase::Shown, Phase::Failed] {
        app.world_mut().resource_mut::<NewCity>().phase = settled;
        run(&mut app, 3);
        assert_eq!(covers(&mut app), 0, "nothing is left to wait for");
    }
}

#[test]
fn the_cover_is_held_while_the_city_warms_up_and_the_city_fails_on_its_limit() {
    let scratch = Scratch::new("city-limit");
    let mut app = streaming_app(&scratch, HomeMode::RockCity, PLENTY);
    land(&mut app, 0..PARTS.len());
    app.world().resource::<PipelineBacklog>().publish(2);
    let frames_per_limit = (WAIT_LIMIT_S * 10.0) as usize;

    run_watched(&mut app, frames_per_limit / 2);
    assert!(
        matches!(city(&app).phase, Phase::Warming(_)),
        "the warm-up's own 12 s cap is not accepted while shaders still compile"
    );
    assert!(awaited(app.world()), "the cover is held while Warming");

    run_watched(&mut app, frames_per_limit / 2 + 10);
    assert!(
        matches!(city(&app).phase, Phase::Failed),
        "the city fails on its limit, and the cover is no longer held"
    );
    assert!(!awaited(app.world()));
    assert!(placed(&mut app).is_empty(), "no part is left standing");
    assert_eq!(root_visibility(&mut app), Some(Visibility::Hidden));
}

#[test]
fn the_failure_names_the_phase_it_stopped_at() {
    let problem = CityProblem::TooSlow {
        phase: Phase::Warming(WarmUp::default()).name(),
        limit_s: WAIT_LIMIT_S as u64,
    };
    assert_eq!(
        problem.to_string(),
        "not shown after 60 s, still warming up the shaders"
    );
}

#[test]
fn a_failed_city_leaves_no_part_in_the_scene() {
    let scratch = Scratch::new("city-failed");
    let mut app = shown_city(&scratch);
    assert_eq!(placed(&mut app).len(), PARTS.len());
    app.world_mut()
        .resource_mut::<NewCity>()
        .fail(&CityProblem::NoParts);
    run(&mut app, 2);
    assert!(placed(&mut app).is_empty());
    assert_eq!(root_visibility(&mut app), Some(Visibility::Hidden));
    assert!(!city(&app).shows());
}

#[test]
fn a_part_lost_after_the_city_shows_brings_the_old_city_back_and_hides_the_root() {
    let scratch = Scratch::new("city-lost-part");
    let mut app = shown_city(&scratch);
    assert!(city(&app).shows());
    assert_eq!(root_visibility(&mut app), Some(Visibility::Visible));

    card_with(&mut app, [0, 1]);
    run_watched(&mut app, 1);
    assert!(
        !city(&app).shows(),
        "without the check every frame the old city stays hidden over a hole"
    );
    assert_eq!(root_visibility(&mut app), Some(Visibility::Hidden));
    assert!(matches!(city(&app).phase, Phase::Streaming));

    card_with(&mut app, 0..PARTS.len());
    run_watched(&mut app, 12);
    assert!(
        city(&app).shows(),
        "the city shows again once it is complete"
    );
    assert_eq!(placed(&mut app).len(), PARTS.len());
}

#[test]
fn the_warm_ups_time_cap_never_shows_a_city_with_a_part_or_a_shader_missing() {
    let scratch = Scratch::new("city-cap");
    let mut app = streaming_app(&scratch, HomeMode::RockCity, PLENTY);
    land(&mut app, 0..PARTS.len());
    app.world().resource::<PipelineBacklog>().publish(1);
    run_watched(&mut app, 5);
    assert!(matches!(city(&app).phase, Phase::Warming(_)));

    card_with(&mut app, [0, 1]);
    run_watched(&mut app, 150);
    assert!(
        matches!(city(&app).phase, Phase::Streaming),
        "15 s with a part missing is past the 12 s cap, and the city is still not shown"
    );

    card_with(&mut app, 0..PARTS.len());
    run_watched(&mut app, 150);
    assert!(
        matches!(city(&app).phase, Phase::Warming(_)),
        "15 s with a shader waiting is past the cap too"
    );
}

#[test]
fn the_return_from_battle_is_covered_until_the_new_city_stands_again() {
    let scratch = Scratch::new("city-return");
    let mut app = shown_city(&scratch);

    // Leaving Home despawned the root and its parts; Home is built anew on the return.
    let world = app.world_mut();
    let root = world
        .query_filtered::<Entity, With<CityRoot>>()
        .single(world)
        .unwrap();
    world.despawn(root);
    app.world_mut()
        .run_system_cached(return_to_streaming)
        .unwrap();

    // The first frame of the return decides it: without the reset the phase stays `Shown`, the
    // old city is hidden over parts that were only just instanced, and no cover is raised.
    app.update();
    assert!(
        !city(&app).shows(),
        "the return sends the city back through its warm-up"
    );
    assert_return_frame_is_covered(&mut app, 0);
    for frame in 1..12 {
        app.update();
        assert_return_frame_is_covered(&mut app, frame);
    }
    assert!(city(&app).shows());
    assert_eq!(placed(&mut app).len(), PARTS.len());
}

fn assert_return_frame_is_covered(app: &mut App, frame: usize) {
    assert_no_half_city(app, &format!("return frame {frame}"));
    assert_eq!(
        covers(app),
        1,
        "return frame {frame}: without the cover the old city, or nothing, is in sight"
    );
}
