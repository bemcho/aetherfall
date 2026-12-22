//! Home's first picture has the gardens: the city's own systems over a made-up city, warmed under
//! a loading cover, beside the gardens' systems over the real glTF loader.

use std::time::Duration;

use bevy::time::TimeUpdateStrategy;
use gt_gpu::WarmUpRules;

use super::{
    planting::GardenDecoration,
    swap::GardenScenes,
    swap_tests::{
        HeldReader, INFILL_MAP, REPLACED, SUPERSEDED, Source, TEST_FRAME,
        assert_nothing_has_swapped, choose, city_with_gardens, compiling, fit, garden_root_shown,
        refusal, release_with_models, run_until, samples_drawn,
    },
    tests::{INFILL_COVER, count, hidden_modules, shown_replacements},
    warming::PipelineSample,
    *,
};
use crate::{
    home::art::city::{self, FirstPictureHold, stand_in},
    tests::Scratch,
};

/// The longest a quiet city takes to show on a return with the gardens: its own quiet time, the
/// samples' quiet time and a few frames between them.
const RETURN_FRAMES: usize = 15;
/// Frames within which a city nothing holds shows.
const UNHELD_FRAMES: usize = 8;

/// The gardens on High in a fresh folder, and a made-up city that has yet to warm up.
fn launch(scratch: &Scratch, source: Source<'_>) -> (App, HeldReader) {
    let folder = release_with_models(scratch, &[INFILL_COVER]);
    let (mut app, reader) = city_with_gardens(&folder, source);
    stand_in::stream_into(&mut app, &scratch.0.join("city"));
    (app, reader)
}

/// Stops or restarts game time. Files load on other threads in real time, so a test that waits
/// for them must not let the city's limits run on meanwhile.
fn set_frame_time(app: &mut App, frame: Duration) {
    app.insert_resource(TimeUpdateStrategy::ManualDuration(frame));
}

fn files_arrived(app: &mut App) -> bool {
    let world = app.world();
    let server = world.resource::<AssetServer>();
    let species = &world.resource::<GardenSpecies>().0;
    let scenes = &world.resource::<GardenScenes>().0;
    !species.is_empty()
        && !scenes.is_empty()
        && species.values().all(|meshes| {
            server.is_loaded_with_dependencies(&meshes.mesh)
                && server.is_loaded_with_dependencies(&meshes.surface)
        })
        && scenes
            .values()
            .all(|scene| server.is_loaded_with_dependencies(scene))
}

/// Lets the gardens read their release and load every file, in no game time.
fn load_the_files(app: &mut App) {
    set_frame_time(app, Duration::ZERO);
    run_until(app, "the files", files_arrived);
    set_frame_time(app, TEST_FRAME);
}

fn city_shows(app: &mut App) -> bool {
    app.world_mut().run_system_cached(city::ready).unwrap()
}

/// Runs frames until the city shows and returns how many that took.
fn frames_until_the_city_shows(app: &mut App, at_most: usize) -> usize {
    for frame in 1..=at_most {
        app.update();
        if city_shows(app) {
            return frame;
        }
    }
    panic!("the city did not show within {at_most} frames");
}

fn go_to(app: &mut App, state: AppState) {
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(state);
    app.update();
}

fn cap_frames() -> usize {
    (WarmUpRules::default().max_s / TEST_FRAME.as_secs_f32()) as usize
}

/// What a picture of Home has when the gardens are in it.
fn assert_the_gardens_stand(app: &mut App) {
    assert!(garden_root_shown(app), "the plants show");
    assert_eq!(hidden_modules(app), SUPERSEDED, "the old trees are gone");
    assert_eq!(shown_replacements(app), REPLACED);
}

#[test]
fn the_first_picture_of_a_launch_has_the_gardens() {
    let scratch = Scratch::new("gardens-first-launch");
    let (mut app, _source) = launch(&scratch, Source::default());
    load_the_files(&mut app);

    frames_until_the_city_shows(&mut app, RETURN_FRAMES);

    assert_the_gardens_stand(&mut app);
}

#[test]
fn a_return_to_home_shows_no_old_trees() {
    let scratch = Scratch::new("gardens-first-return");
    let (mut app, _source) = launch(&scratch, Source::default());
    load_the_files(&mut app);
    frames_until_the_city_shows(&mut app, RETURN_FRAMES);

    for _ in 0..2 {
        go_to(&mut app, AppState::Match);
        go_to(&mut app, AppState::Home);
        assert!(!city_shows(&mut app));
        frames_until_the_city_shows(&mut app, RETURN_FRAMES);
        assert_the_gardens_stand(&mut app);
    }
}

#[test]
fn the_gardens_plant_while_the_city_warms_and_sample_once_its_own_picture_is_complete() {
    let scratch = Scratch::new("gardens-first-order");
    let (mut app, _source) = launch(&scratch, Source::default());
    compiling(&app, 1);
    load_the_files(&mut app);
    for _ in 0..UNHELD_FRAMES {
        app.update();
    }
    assert!(count::<GardenDecoration>(&mut app) > 0, "planted");
    assert_eq!(
        count::<PipelineSample>(&mut app),
        0,
        "no pipeline of the gardens is asked for while the city's own compile"
    );

    compiling(&app, 0);
    samples_drawn(&mut app);
    assert!(!city_shows(&mut app), "the city waits for the samples");
}

#[test]
fn a_file_that_never_arrives_holds_the_city_no_longer_than_the_cap() {
    let scratch = Scratch::new("gardens-first-late");
    let held = Source {
        held: &[INFILL_MAP],
        ..default()
    };
    let (mut app, source) = launch(&scratch, held);

    let frames = frames_until_the_city_shows(&mut app, cap_frames() + UNHELD_FRAMES);

    assert!(
        frames + UNHELD_FRAMES >= cap_frames(),
        "held to the cap: {frames}"
    );
    assert_nothing_has_swapped(&mut app);
    source.let_go(INFILL_MAP);
    fit(&mut app);
    assert_the_gardens_stand(&mut app);
}

#[test]
fn a_garden_pipeline_that_never_finishes_holds_the_city_no_longer_than_the_cap() {
    let scratch = Scratch::new("gardens-first-stuck");
    let (mut app, _source) = launch(&scratch, Source::default());
    load_the_files(&mut app);
    samples_drawn(&mut app);
    compiling(&app, 1);

    frames_until_the_city_shows(&mut app, cap_frames() + UNHELD_FRAMES);

    assert_nothing_has_swapped(&mut app);
}

#[test]
fn a_refused_release_does_not_hold_the_city() {
    type Spoil = fn(&std::path::Path);
    let cases: [(&str, Spoil, &'static [&'static str]); 2] = [
        (
            "missing-folder",
            |folder| std::fs::remove_dir_all(folder).expect("the folder goes"),
            &[],
        ),
        ("missing-map", |_| {}, &[INFILL_MAP]),
    ];
    for (name, spoil, absent) in cases {
        let scratch = Scratch::new(&format!("gardens-first-{name}"));
        let folder = release_with_models(&scratch, &[INFILL_COVER]);
        let source = Source {
            absent,
            ..default()
        };
        let (mut app, _source) = city_with_gardens(&folder, source);
        spoil(&folder);
        stand_in::stream_into(&mut app, &scratch.0.join("city"));
        set_frame_time(&mut app, Duration::ZERO);
        refusal(&mut app);
        set_frame_time(&mut app, TEST_FRAME);

        frames_until_the_city_shows(&mut app, UNHELD_FRAMES);

        assert_nothing_has_swapped(&mut app);
    }
}

#[test]
fn gardens_off_never_hold_the_city() {
    let scratch = Scratch::new("gardens-first-off");
    let (mut app, _source) = launch(&scratch, Source::default());
    choose(&mut app, GardenQuality::Off);
    let unheld = |app: &mut App| {
        assert!(!app.world().resource::<FirstPictureHold>().0);
        city_shows(app)
    };

    for _ in 0..2 {
        let shown = (0..UNHELD_FRAMES).any(|_| {
            app.update();
            unheld(&mut app)
        });
        assert!(shown);
        go_to(&mut app, AppState::Match);
        go_to(&mut app, AppState::Home);
        assert!(!unheld(&mut app), "the city warms again, as before");
    }
}

#[test]
fn the_home_cover_waits_for_no_mesh_of_the_gardens() {
    let scratch = Scratch::new("gardens-first-cover");
    let (mut app, _source) = launch(&scratch, Source::default());
    load_the_files(&mut app);
    frames_until_the_city_shows(&mut app, RETURN_FRAMES);
    assert!(
        count::<Mesh3d>(&mut app) > 0,
        "plants, samples and replacements"
    );

    let mut pending = Vec::new();
    crate::home::picture_prepared(
        app.world_mut(),
        |_| false,
        |_| false,
        |_| false,
        &mut pending,
    );

    assert_eq!(pending, Vec::new());
}
