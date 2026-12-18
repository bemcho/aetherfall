//! The new city's states and its placing, over the made-up city of `files::fixtures` and a
//! `StreamedModels` the tests fill by hand where a real card would.

use std::time::{Duration, Instant};

use bevy::time::TimeUpdateStrategy;

use super::{
    files::fixtures::{PARTS, write_city},
    *,
};
use crate::{
    home::{input::ShelfTool, layout::builtin_table, text::HomeText},
    tests::{Scratch, launch_app_with, tap},
};

const ROOT_HEIGHT_M: f32 = 1_600.0;
const PLENTY: u64 = 1 << 30;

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

fn city(app: &App) -> &NewCity {
    app.world().resource::<NewCity>()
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

fn run(app: &mut App, frames: usize) {
    for _ in 0..frames {
        app.update();
    }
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
        city(&app).shows() && !city(&app).finished(),
        "the city is drawn behind the cover while the shaders compile"
    );

    app.world().resource::<PipelineBacklog>().publish(0);
    run(&mut app, 6);
    assert!(
        matches!(city(&app).phase, Phase::Shown),
        "quiet shaders end the warm-up"
    );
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
    assert!(prepared(app.world()).1, "the cover has nothing to wait for");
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
        !prepared(app.world()).1,
        "the cover waits for the check in the Rock City view"
    );
    app.update();
    assert!(matches!(city(&app).phase, Phase::Failed));
    assert!(prepared(app.world()).1);
    assert!(!city(&app).shows());
}

#[test]
fn live_home_never_asks_for_the_new_city() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(HomeMode::Live)
        .insert_resource(NewCity::new(Err(CityProblem::NoDataFolder)))
        .add_systems(Update, begin_checking);
    app.update();
    assert!(matches!(city(&app).phase, Phase::Idle));
    assert!(
        prepared(app.world()).1,
        "live Home's cover waits for nothing of it"
    );
}

#[test]
fn the_check_runs_off_the_main_thread_and_pins_every_part_or_fails_naming_the_problem() {
    IoTaskPool::get_or_init(bevy::tasks::TaskPool::new);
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
        (HomeMode::Preview, Phase::Warming(WarmUp::default()), true),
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
            app.insert_resource(CityLocation(Err(CityProblem::NoDataFolder)));
        });
        if new_city_shown {
            app.world_mut().resource_mut::<NewCity>().phase = Phase::Shown;
        }
        run(&mut app, 2);
        tap(&mut app, KeyCode::KeyB);
        assert_eq!(
            app.world().resource::<ShelfTool>().0,
            armed,
            "B arms the shelf tool on the old city, as before, and on the new one it is ignored \
             (new city shown: {new_city_shown})"
        );
    }
}
