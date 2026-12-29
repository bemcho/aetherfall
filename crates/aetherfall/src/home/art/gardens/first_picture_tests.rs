//! Home's first picture has the gardens: the city's own systems over a made-up city, warmed under
//! a loading cover, beside the gardens' systems over the real glTF loader.

use std::time::Duration;

use bevy::{
    asset::io::{AssetSourceBuilder, AssetSourceId},
    ecs::system::RunSystemOnce,
    shader::{Shader, ShaderLoader},
};

use super::{
    layout::{Refusal, fixtures},
    planting::GardenDecoration,
    swap_tests::{
        HeldReader, INFILL_MAP, REPLACED, SUPERSEDED, Source, TEST_FRAME,
        assert_nothing_has_swapped, assert_one_garden_is_shown, choose, city_with_gardens,
        city_with_gardens_in, close_file, compiling, files_loaded_but_the_close_meshes,
        files_loaded_but_the_maps_of, fit, fitted_bed, garden_root_shown, logged_by, refusal,
        refused_error, release_with_close_models, release_with_models, run_until, samples_drawn,
        set_frame_time, set_portion,
    },
    tests::{INFILL_COVER, count, hidden_modules, shown_replacements},
    warming::PipelineSample,
    *,
};
use crate::{
    home::art::city::{self, FirstPictureHold, HeldForFirstPicture, stand_in},
    tests::Scratch,
};

/// Any shader that loads: these apps draw nothing with it.
const SHADER: &str =
    "@vertex\nfn vertex() -> @builtin(position) vec4<f32> { return vec4<f32>(); }\n";

/// The longest a quiet city takes to show on a return with the gardens: its own quiet time, the
/// samples' quiet time and a few frames between them.
const RETURN_FRAMES: usize = 15;
/// Frames within which a city nothing holds shows.
const UNHELD_FRAMES: usize = 8;
/// A plant file of the fixture release.
const PLANT_FILE: &str = "species/detail/cypress.glb";

/// The gardens on High in a fresh folder, and a made-up city that has yet to warm up.
fn launch(scratch: &Scratch, source: Source<'_>) -> (App, HeldReader) {
    let folder = release_with_models(scratch, &[INFILL_COVER]);
    let (mut app, reader) = city_with_gardens(&folder, source);
    stand_in::stream_into(&mut app, &scratch.0.join("city"));
    (app, reader)
}

/// `launch` in an app that holds the plants' shader, as one with a renderer does, and reads it
/// from a game asset folder with these `files`, of which `held` wait to be let go.
fn launch_with_shader(
    scratch: &Scratch,
    files: &[(&str, &str)],
    held: &[&str],
) -> (App, HeldReader) {
    let assets = scratch.0.join("game-assets");
    std::fs::create_dir_all(&assets).expect("an asset folder");
    for (file, source) in files {
        fixtures::write(&assets, file, source.as_bytes());
    }
    let reader = HeldReader::serving(&assets, &Source { held, ..default() });
    let served = reader.clone();
    let mut app = App::new();
    app.register_asset_source(
        AssetSourceId::Default,
        AssetSourceBuilder::new(move || Box::new(served.clone())),
    );
    let folder = release_with_models(scratch, &[INFILL_COVER]);
    let (mut app, _) = city_with_gardens_in(app, &folder, Source::default());
    app.init_asset::<Shader>()
        .init_asset_loader::<ShaderLoader>();
    let shader = app.world().resource::<AssetServer>().load(SHADER_PATH);
    app.insert_resource(GardenShader(shader));
    stand_in::stream_into(&mut app, &scratch.0.join("city"));
    (app, reader)
}

/// Lets the gardens read their release and load every file, in no game time.
fn load_the_files(app: &mut App) {
    set_frame_time(app, Duration::ZERO);
    run_until(app, "the files", |app| {
        files_loaded_but_the_maps_of(app, &[])
    });
    set_frame_time(app, TEST_FRAME);
}

/// Waits, in no game time, for the plants' shader.
fn load_the_shader(app: &mut App) {
    set_frame_time(app, Duration::ZERO);
    run_until(app, "the shader", |app| {
        let world = app.world();
        let shader = &world.resource::<GardenShader>().0;
        world
            .resource::<AssetServer>()
            .load_state(shader)
            .is_loaded()
    });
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

/// Simulate a long load without allowing a partial first picture.
fn wait_a_minute(app: &mut App) {
    for _ in 0..(60. / TEST_FRAME.as_secs_f32()) as usize {
        app.update();
        assert!(!city_shows(app));
    }
}

/// Runs the frames in which a city nothing holds would have shown, and checks that this one is
/// held for the meshes the cover leaves to the hold. Those stand only once the release is read,
/// on another thread, so they are waited for first, in no game time.
fn run_into_the_hold(app: &mut App) {
    set_frame_time(app, Duration::ZERO);
    run_until(app, "a mesh left to the hold", |app| {
        count::<HeldForFirstPicture>(app) > 0
    });
    set_frame_time(app, TEST_FRAME);
    for _ in 0..UNHELD_FRAMES {
        app.update();
    }
    assert!(!city_shows(app), "the city is held");
    assert!(app.world().resource::<FirstPictureHold>().0);
    assert!(count::<HeldForFirstPicture>(app) > 0);
}

/// What a picture of Home has when the gardens are in it.
fn assert_the_gardens_stand(app: &mut App) {
    assert!(garden_root_shown(app), "the plants show");
    assert_eq!(hidden_modules(app), SUPERSEDED, "the old trees are gone");
    assert_eq!(shown_replacements(app), REPLACED);
}

#[test]
fn behind_the_cover_a_bed_goes_in_whole_and_once_the_city_shows_in_portions() {
    let scratch = Scratch::new("gardens-first-portions");
    let (mut app, _source) = launch(&scratch, Source::default());
    set_portion(&mut app, 1);
    let whole = 2 * fixtures::PLANTS.len();

    set_frame_time(&mut app, Duration::ZERO);
    run_until(&mut app, "the plants", |app| {
        count::<GardenDecoration>(app) > 0
    });
    assert_eq!(count::<GardenDecoration>(&mut app), whole, "in one picture");
    assert!(!city_shows(&mut app));

    load_the_files(&mut app);
    frames_until_the_city_shows(&mut app, RETURN_FRAMES);
    choose(&mut app, GardenChoice::Off);
    run_until(&mut app, "the removal", |app| {
        count::<GardenDecoration>(app) == 0
    });
    choose(&mut app, GardenChoice::High);
    run_until(&mut app, "the next plants", |app| {
        count::<GardenDecoration>(app) > 0
    });
    assert!(count::<GardenDecoration>(&mut app) < whole, "a portion");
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
fn a_slow_garden_file_is_in_the_first_picture() {
    let scratch = Scratch::new("gardens-first-late");
    let held = Source {
        held: &[INFILL_MAP],
        ..default()
    };
    let (mut app, source) = launch(&scratch, held);

    run_into_the_hold(&mut app);
    wait_a_minute(&mut app);
    assert_nothing_has_swapped(&mut app);
    source.let_go(INFILL_MAP);
    fit(&mut app);
    assert_the_gardens_stand(&mut app);
}

#[test]
fn a_playtests_deadline_opens_the_city_without_a_late_close_file_which_comes_in_later() {
    let scratch = Scratch::new("gardens-first-close-late");
    let folder = release_with_close_models(&scratch);
    let close = close_file();
    let held = Source {
        held: &[&close],
        ..default()
    };
    let (mut app, source) = city_with_gardens(&folder, held);
    stand_in::stream_into(&mut app, &scratch.0.join("city"));
    app.insert_resource(CloseWaitLimit(CLOSE_WAIT_LIMIT_S));
    choose(&mut app, GardenChoice::Ultra);
    set_frame_time(&mut app, Duration::ZERO);
    run_until(&mut app, "every file but the close mesh", |app| {
        files_loaded_but_the_close_meshes(app)
    });
    set_frame_time(&mut app, TEST_FRAME);

    frames_until_the_city_shows(
        &mut app,
        (CLOSE_WAIT_LIMIT_S / TEST_FRAME.as_secs_f32()) as usize + RETURN_FRAMES,
    );
    assert_the_gardens_stand(&mut app);

    let opened = fitted_bed(&mut app);
    source.let_go(&close);
    run_until(&mut app, "the late close mesh planted", |app| {
        assert!(city_shows(app), "no loading cover comes back");
        assert!(!app.world().resource::<FirstPictureHold>().0);
        assert_one_garden_is_shown(app);
        fitted_bed(app) != opened
    });
}

#[test]
fn a_slow_garden_pipeline_finishes_before_the_city_is_shown() {
    let scratch = Scratch::new("gardens-first-stuck");
    let (mut app, _source) = launch(&scratch, Source::default());
    load_the_files(&mut app);
    samples_drawn(&mut app);
    compiling(&app, 1);

    wait_a_minute(&mut app);
    assert_nothing_has_swapped(&mut app);
    compiling(&app, 0);
    frames_until_the_city_shows(&mut app, RETURN_FRAMES);
    assert_the_gardens_stand(&mut app);
}

#[test]
fn garden_progress_and_readiness_ignore_the_same_abandoned_shader() {
    let scratch = Scratch::new("gardens-stranded");
    let (mut app, _source) = launch(&scratch, Source::default());
    load_the_files(&mut app);
    samples_drawn(&mut app);
    app.insert_resource(city::StrandedPipelines(1));
    compiling(&app, 2);
    let step = app
        .world_mut()
        .run_system_once(|loading: GardenLoading| loading.step())
        .unwrap();
    assert_eq!(step, LoadingStep::GardenShaders(1));
    wait_a_minute(&mut app);
    assert_nothing_has_swapped(&mut app);
    compiling(&app, 1);
    frames_until_the_city_shows(&mut app, RETURN_FRAMES);
    assert_the_gardens_stand(&mut app);
}

#[test]
fn a_refused_release_does_not_hold_the_city() {
    type Spoil = fn(&std::path::Path);
    let cases: [(&str, Spoil, &'static [&'static str]); 3] = [
        (
            "missing-folder",
            |folder| std::fs::remove_dir_all(folder).expect("the folder goes"),
            &[],
        ),
        ("missing-map", |_| {}, &[INFILL_MAP]),
        ("missing-plant", |_| {}, &[PLANT_FILE]),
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
        assert!(!app.world().resource::<FirstPictureHold>().0, "{name}");
        assert_eq!(count::<HeldForFirstPicture>(&mut app), 0, "{name}");
    }
}

/// Refuses the gardens for the plants' shader and checks that the city then shows without them,
/// at launch and on a return from battle, with no sample left to ask for a pipeline.
fn assert_refused_at_launch_and_on_a_return(scratch: &Scratch, app: &mut App, lost: &str) {
    set_frame_time(app, Duration::ZERO);
    let log = logged_by(scratch, || assert_eq!(refusal(app), Refusal::Invalid));
    set_frame_time(app, TEST_FRAME);
    let error = refused_error(app);
    assert_eq!(
        error,
        GardenError::DoesNotLoad {
            first: lost.to_owned(),
            count: 1,
        }
    );
    // All tests share one task pool, so this thread can run a system of another test's app, and
    // its refusal lands in this log too. Only this app's refusal names this error.
    let refused_for_this = format!("gardens unavailable reason=invalid: {error}\n");
    assert_eq!(log.matches(&refused_for_this).count(), 1, "{log}");

    for visit in ["launch", "return"] {
        if visit == "return" {
            go_to(app, AppState::Match);
            go_to(app, AppState::Home);
        }
        frames_until_the_city_shows(app, UNHELD_FRAMES);
        assert_nothing_has_swapped(app);
        assert_eq!(count::<GardenDecoration>(app), 0, "{visit}");
        assert_eq!(count::<PipelineSample>(app), 0, "{visit}");
        assert_eq!(count::<HeldForFirstPicture>(app), 0, "{visit}");
    }
}

#[test]
fn a_missing_plant_shader_refuses_the_gardens() {
    let scratch = Scratch::new("gardens-first-no-shader");
    let (mut app, _source) = launch_with_shader(&scratch, &[], &[]);

    assert_refused_at_launch_and_on_a_return(&scratch, &mut app, SHADER_PATH);
}

#[test]
fn no_sample_is_drawn_and_no_plant_shows_before_the_shader_is_in() {
    let scratch = Scratch::new("gardens-first-late-shader");
    let (mut app, shader_files) =
        launch_with_shader(&scratch, &[(SHADER_PATH, SHADER)], &[SHADER_PATH]);
    load_the_files(&mut app);

    for _ in 0..UNHELD_FRAMES {
        app.update();
    }
    assert!(!city_shows(&mut app), "the city waits for the shader");
    assert_eq!(count::<PipelineSample>(&mut app), 0);
    assert_nothing_has_swapped(&mut app);

    shader_files.let_go(SHADER_PATH);
    load_the_shader(&mut app);
    fit(&mut app);
    assert_the_gardens_stand(&mut app);
}

#[test]
fn gardens_switched_off_while_the_city_is_held_give_it_back_at_once() {
    let scratch = Scratch::new("gardens-first-held-off");
    let held = Source {
        held: &[INFILL_MAP],
        ..default()
    };
    let (mut app, _source) = launch(&scratch, held);
    run_into_the_hold(&mut app);

    choose(&mut app, GardenChoice::Off);
    frames_until_the_city_shows(&mut app, UNHELD_FRAMES);

    assert_nothing_has_swapped(&mut app);
    assert_eq!(count::<HeldForFirstPicture>(&mut app), 0);
}

#[test]
fn gardens_switched_to_low_while_the_city_is_held_keep_it_until_they_stand() {
    let scratch = Scratch::new("gardens-first-held-low");
    let held = Source {
        held: &[INFILL_MAP],
        ..default()
    };
    let (mut app, source) = launch(&scratch, held);
    run_into_the_hold(&mut app);

    choose(&mut app, GardenChoice::Low);
    run_into_the_hold(&mut app);
    source.let_go(INFILL_MAP);
    load_the_files(&mut app);
    frames_until_the_city_shows(&mut app, RETURN_FRAMES);

    assert_the_gardens_stand(&mut app);
}

#[test]
fn the_first_picture_is_held_even_before_home_can_request_the_release() {
    let scratch = Scratch::new("gardens-hold-before-home");
    let folder = release_with_models(&scratch, &[INFILL_COVER]);
    let (mut app, _reader) = city_with_gardens(&folder, Source::default());
    go_to(&mut app, AppState::Loading);
    assert!(matches!(
        app.world().resource::<GardenState>().release,
        ReleaseCheck::NotAsked
    ));
    assert!(app.world().resource::<FirstPictureHold>().0);
    choose(&mut app, GardenChoice::Off);
    app.update();
    assert!(!app.world().resource::<FirstPictureHold>().0);
    choose(&mut app, GardenChoice::Ultra);
    app.update();
    assert!(app.world().resource::<FirstPictureHold>().0);
    go_to(&mut app, AppState::Home);
    fit(&mut app);
    assert!(!app.world().resource::<FirstPictureHold>().0);
}

#[test]
fn gardens_off_never_hold_the_city() {
    let scratch = Scratch::new("gardens-first-off");
    let (mut app, _source) = launch(&scratch, Source::default());
    choose(&mut app, GardenChoice::Off);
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
