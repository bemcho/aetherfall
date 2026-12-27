use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use af_home::{command::Prompt, ids::PlotId, time::HomeTick};
use af_sim::{Action, Seat};
use bevy::audio::{AudioSource, PlaybackMode, PlaybackSettings};
use bevy::{
    camera::{
        CameraProjection, RenderTargetInfo,
        primitives::MeshAabb,
        visibility::{RenderLayers, VisibilityPlugin},
    },
    input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
    },
    input_focus::InputFocus,
    mesh::skinning::SkinnedMeshInverseBindposes,
    prelude::*,
    time::TimeUpdateStrategy,
    window::{PrimaryWindow, WindowResolution},
};
use gt_camera::OrbitCamera;
use gt_settings::{Dialog, OpenSettings, PauseMenu, PausePage, SettingsOpen};

use super::{
    BELOW_TOP_ROW_PX, HomeMode, HomeScene, HomeSystems, LIVE_TO_BATTLE, PREVIEW_TO_HOME, TO_BATTLE,
    TO_ROCK_CITY,
    art::{
        glow::{GlowInsert, TableLight},
        look::HOME_LOOK_SETTING,
    },
    driver::{HomeGame, HomeSpeed, build_home},
    layout::Place,
    light::daylight_look,
    live_home_app, live_home_playtest_app,
    people_shadow::seen_by_the_eye,
    preview_light::{PreviewLight, PreviewSun},
    reach_tick,
    scene::{AmberWindowAnchor, PlaceLabel, PlaceView, TableDeck},
};
use crate::{
    AppState, args, camera,
    driver::Match,
    input::{OnScreenSquads, Selection},
    pause::MatchPhase,
    scene::TidePlaneView,
    sync::{FogView, SquadView},
    tests::{FRAME, SKELETON_SCENARIO, Scratch, key, launch_app_with, mouse, tap},
    ui_theme::fixtures::{light_quit, light_settings},
    widgets::{CHIP_PADDING, PANEL_MARGIN_PX, WorldAnchor, WorldAnchorExclusion},
};

/// Home with Long Count proved at the dusk of day 10 and the Tender card open, nothing filed.
pub(super) fn tender_open() -> af_home::sim::HomeSim {
    use af_home::{
        testkit::{home, run_to_tick, start_day1},
        time::dusk_of,
    };
    let mut sim = home();
    start_day1(&mut sim);
    run_to_tick(&mut sim, dusk_of(10) + 1);
    assert!(sim.ledger().prompts.contains(&Prompt::Tender));
    assert!(sim.ledger().tenders.is_empty());
    sim
}

fn scene(app: &App) -> AppState {
    *app.world().resource::<State<AppState>>().get()
}

fn tick(app: &App) -> af_sim::Tick {
    app.world().resource::<Match>().sim.tick()
}

fn count<T: Component>(world: &mut World) -> usize {
    world.query::<&T>().iter(world).count()
}

pub(super) fn assert_no_legacy_effects(world: &mut World) {
    use super::{
        scene::{SealedCase, SilhouetteView},
        walkers::{Crowd, life::Walker},
    };

    // Count hidden entities too. Steam and cloth were independent shadowless meshes.
    let mut effects = world.query_filtered::<Entity, (
        With<Mesh3d>,
        With<bevy::light::NotShadowCaster>,
        Without<ChildOf>,
    )>();
    assert_eq!(effects.iter(world).next(), None);
    assert_eq!(count::<PointLight>(world), 0);
    let decks = count::<TableDeck>(world);
    assert!(decks <= 1);
    assert_eq!(count::<Crowd>(world), decks);
    assert_eq!(count::<PlaceView>(world), 11 * decks);
    assert_eq!(count::<SilhouetteView>(world), 6 * decks);
    assert_eq!(count::<GlowInsert>(world), 2 * decks);
    assert!(count::<SealedCase>(world) <= decks);
    for case in world
        .query_filtered::<EntityRef, With<SealedCase>>()
        .iter(world)
    {
        assert!(!case.contains::<Mesh3d>() && !case.contains::<Children>());
    }

    // Every walker is one of the one crowd's, and no walker is there twice.
    let roots: Vec<Entity> = world
        .query_filtered::<Entity, With<Crowd>>()
        .iter(world)
        .collect();
    let mut ids = std::collections::BTreeSet::new();
    for (walker, parent) in world.query::<(&Walker, &ChildOf)>().iter(world) {
        assert!(roots.contains(&parent.parent()));
        assert!(ids.insert(walker.id.0));
    }
    assert_eq!(ids.len(), count::<Walker>(world));
}

fn assert_view(app: &mut App, state: AppState, hint: Option<&str>) {
    assert_eq!(scene(app), state);
    let world = app.world_mut();
    let home = state == AppState::Home;
    if home {
        assert_no_legacy_effects(world);
    }
    assert_eq!(count::<Camera>(world), 1);
    assert_eq!(count::<Camera3d>(world), 1);
    assert_eq!(count::<DirectionalLight>(world), 1);
    assert_eq!(count::<HomeScene>(world) > 0, home);
    assert_eq!(count::<TableDeck>(world), usize::from(home));
    let visits = usize::from(home);
    assert_eq!(count::<super::scene::TableGeometry>(world), visits);
    assert_eq!(count::<PlaceView>(world), 11 * visits);
    assert_eq!(count::<AmberWindowAnchor>(world), visits);
    assert_eq!(count::<super::scene::HallView>(world), 2 * visits);
    assert_eq!(count::<super::scene::SilhouetteView>(world), 6 * visits);
    assert_eq!(count::<GlowInsert>(world), 2 * visits);
    assert_eq!(count::<TidePlaneView>(world), usize::from(!home));
    // The Table has eleven place labels, including both Garden shelf plots, six district labels,
    // a live label over each of the two Bench halls, the nine Tally Wall names and the Library
    // marker over them. Live Home play adds the Covenant lamp's plate, which shows the HUD's lamp
    // line. The Rock City preview seeds a Garden shelf on Plot 1, whose label shows its ready day
    // (M10 Task 12); a new live Month has no shelf.
    const PLACE_LABELS: usize = 11;
    const DISTRICT_LABELS: usize = 6;
    const HALL_LABELS: usize = 2;
    const TALLY_NAMES: usize = 9;
    const LIBRARY_MARKERS: usize = 1;
    let lamp_plates = usize::from(hint == Some(LIVE_TO_BATTLE));
    let shelf_labels = usize::from(hint == Some(TO_BATTLE));
    let table_labels = PLACE_LABELS
        + DISTRICT_LABELS
        + HALL_LABELS
        + TALLY_NAMES
        + LIBRARY_MARKERS
        + lamp_plates
        + shelf_labels;
    assert_eq!(
        count::<WorldAnchor>(world),
        if home { table_labels } else { 0 }
    );
    if home {
        let mut plots: Vec<_> = world
            .query_filtered::<&PlaceLabel, With<WorldAnchor>>()
            .iter(world)
            .filter_map(|label| match label.0 {
                Place::Plot(id) => Some(id),
                _ => None,
            })
            .collect();
        plots.sort_unstable();
        assert_eq!(plots, [PlotId(0), PlotId(1)]);
    }
    for scope in world.query::<&DespawnOnExit<AppState>>().iter(world) {
        assert_eq!(scope.0, state, "a view from the previous scene survived");
    }
    let mut texts = world.query::<&Text>();
    let hints = texts
        .iter(world)
        .map(|text| text.0.as_str())
        .filter(|text| [TO_BATTLE, LIVE_TO_BATTLE, TO_ROCK_CITY].contains(text));
    assert!(hints.eq(hint));
    assert_preview_chip(world, state, hint);
    assert!(ambience_players(world) <= 1);
}

fn assert_preview_chip(world: &mut World, state: AppState, hint: Option<&str>) {
    let mut surfaces = world.query_filtered::<Entity, With<WorldAnchorExclusion>>();
    let Some(hint) = hint else {
        assert_eq!(surfaces.iter(world).count(), 0);
        return;
    };
    let surface = world.entity(surfaces.single(world).unwrap());
    let node = surface.get::<Node>().unwrap();
    let margin = Val::Px(PANEL_MARGIN_PX);
    assert_eq!(node.position_type, PositionType::Absolute);
    match (state, hint) {
        (AppState::Home, TO_BATTLE | PREVIEW_TO_HOME) => {
            assert_eq!((node.left, node.top), (margin, margin));
        }
        (AppState::Home, LIVE_TO_BATTLE) => {
            assert_eq!((node.right, node.bottom), (margin, margin));
        }
        _ => assert_eq!((node.right, node.top), (margin, Val::Px(BELOW_TOP_ROW_PX))),
    }
    assert_eq!(node.padding, CHIP_PADDING);
    assert_eq!(surface.get::<BoxShadow>().unwrap().len(), 2);
    // Its tooltip may have the pointer rest on it; what is below still gets the pointer.
    assert!(
        surface
            .get::<Pickable>()
            .is_some_and(|pickable| !pickable.should_block_lower)
    );
    let children = surface.get::<Children>().unwrap();
    assert_eq!(children.len(), 1);
    let label = world.entity(children[0]);
    assert_eq!(label.get::<Text>().unwrap().0, hint);
    assert!(!label.contains::<BackgroundGradient>());
    assert_eq!(label.get::<Pickable>(), Some(&Pickable::IGNORE));
}

/// One-shot cues despawn when they end, so every other player is an ambience bed.
pub(super) fn ambience_players(world: &mut World) -> usize {
    world
        .query::<&PlaybackSettings>()
        .iter(world)
        .filter(|settings| !matches!(settings.mode, PlaybackMode::Despawn))
        .count()
}

#[test]
fn the_rock_city_launch_waits_then_opens_and_resumes_a_playable_firefight() {
    let scratch = Scratch::new("rock-city-launch");
    for flags in [&["--rock-city"][..], &["--rock-city", "--agent-playtest"]] {
        let mut app = launch_app_with(&scratch, flags, |_| {});
        let window = app
            .world_mut()
            .spawn((
                Window {
                    focused: true,
                    ..default()
                },
                PrimaryWindow,
            ))
            .id();
        assert_eq!(scene(&app), AppState::Loading);
        let initial = battle_snapshot(&app);
        app.update();
        assert_view(&mut app, AppState::Home, Some(TO_BATTLE));
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(battle_snapshot(&app), initial);

        tap(&mut app, KeyCode::F9);
        assert_view(&mut app, AppState::Match, Some(TO_ROCK_CITY));
        if flags.contains(&"--agent-playtest") {
            assert!(tick(&app) > initial.0);
        } else {
            assert_eq!(tick(&app), initial.0, "it waits for the player");
        }
        let world = app.world_mut();
        let fog_count = count::<FogView>(world);
        let mut views = world.query::<(&SquadView, &Visibility)>();
        let game = world.resource::<Match>();
        assert_eq!(game.human, Seat::West);
        assert_eq!(
            Seat::BOTH.map(|seat| game.sim.squads().filter(|squad| squad.seat == seat).count()),
            [4, 4],
        );
        assert_eq!(fog_count, game.sim.islands().len());
        assert_eq!(views.iter(world).count(), 8);
        assert!(views.iter(world).any(|(view, visibility)| {
            game.sim.squad(view.0).unwrap().seat != game.human && *visibility == Visibility::Hidden
        }));
        for (view, visibility) in views.iter(world) {
            assert_eq!(
                *visibility,
                if game.sim.sees(game.human, view.0) {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                },
            );
        }
        assert!(game.log.commands.is_empty());
        assert!(game.outbox.is_empty());

        set_headless_viewport(world, window);
        app.update();
        let projected = &app.world().resource::<OnScreenSquads>().0;
        assert_eq!(
            projected.len(),
            4,
            "the opening view frames all friendly squads"
        );
        let (squad, pixel) = (projected[0].squad, projected[0].at);
        app.world_mut()
            .get_mut::<Window>(window)
            .unwrap()
            .set_physical_cursor_position(Some(pixel.as_dvec2()));
        mouse(&mut app, MouseButton::Left, ButtonState::Pressed);
        app.update();
        mouse(&mut app, MouseButton::Left, ButtonState::Released);
        app.update();
        assert_eq!(app.world().resource::<Selection>().0, [squad]);
        tap(&mut app, KeyCode::KeyH);
        app.update();
        let game = app.world().resource::<Match>();
        let [command] = game.log.commands.as_slice() else {
            panic!("expected one player order");
        };
        assert_eq!(command.seat, game.human);
        assert_eq!(
            command.action,
            Action::Hold {
                squads: vec![squad]
            }
        );
        let log = game.log.to_text();

        let paused = battle_snapshot(&app);
        tap(&mut app, KeyCode::F9);
        assert_view(&mut app, AppState::Home, Some(TO_BATTLE));
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(battle_snapshot(&app), paused);

        // Inspect reentry before the fixed clock advances the battle again.
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        tap(&mut app, KeyCode::F9);
        assert_view(&mut app, AppState::Match, Some(TO_ROCK_CITY));
        assert_eq!(battle_snapshot(&app), paused);
        assert_eq!(app.world().resource::<Match>().log.to_text(), log);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        app.update();
        assert!(tick(&app) > paused.0);
        if flags.contains(&"--agent-playtest") {
            tap(&mut app, KeyCode::F12);
            assert_eq!(app.should_exit(), Some(AppExit::Success));
        }
    }
}

fn battle_snapshot(app: &App) -> (af_sim::Tick, u64) {
    let sim = &app.world().resource::<Match>().sim;
    (sim.tick(), sim.state_hash())
}

fn set_headless_viewport(world: &mut World, window: Entity) {
    let size = UVec2::new(1_280, 720);
    world.get_mut::<Window>(window).unwrap().resolution =
        WindowResolution::new(size.x, size.y).with_scale_factor_override(1.0);
    set_camera_viewport(world, size);
}

// The headless harness has no render plugin to populate the camera's viewport.
pub(super) fn set_camera_viewport(world: &mut World, size: UVec2) {
    let (mut camera, projection) = world
        .query_filtered::<(&mut Camera, &Projection), With<OrbitCamera>>()
        .single_mut(world)
        .unwrap();
    let Projection::Perspective(projection) = projection else {
        panic!("expected a perspective orbit camera");
    };
    let mut projection = projection.clone();
    projection.update(size.x as f32, size.y as f32);
    camera.computed.clip_from_view = projection.get_clip_from_view();
    camera.computed.target_info = Some(RenderTargetInfo {
        physical_size: size,
        scale_factor: 1.0,
    });
}

#[test]
fn a_live_home_launch_goes_from_loading_to_home() {
    let scratch = Scratch::new("live-home-launch");
    let save = scratch.0.join("home-save.ron");
    let save = save.to_str().unwrap();
    for flags in [
        &["--home-save", save][..],
        &["--home", "--home-save", save],
        &["--new", "--home-save", save],
        &["--continue", "--home-save", save],
        &["--home", "--new", "--speed", "2", "--home-save", save],
    ] {
        let mut app = launch_app_with(&scratch, flags, |_| {});
        assert_eq!(scene(&app), AppState::Loading);
        app.update();
        assert_view(&mut app, AppState::Home, Some(LIVE_TO_BATTLE));
    }
}

#[test]
fn home_systems_run_in_order_and_stop_on_exit() {
    #[derive(Resource, Default)]
    struct Visits(Vec<HomeSystems>);

    use HomeSystems::{Input, Step, Sync};

    let scratch = Scratch::new("home-system-sets");
    let mut app = launch_app_with(&scratch, &["--rock-city"], |app| {
        app.init_resource::<Visits>()
            .add_systems(
                FixedUpdate,
                (|mut visits: ResMut<Visits>| visits.0.push(Step)).in_set(Step),
            )
            .add_systems(
                Update,
                (
                    (|mut visits: ResMut<Visits>| visits.0.push(Sync)).in_set(Sync),
                    (|mut visits: ResMut<Visits>| visits.0.push(Input)).in_set(Input),
                ),
            );
    });
    app.update();
    app.world_mut().resource_mut::<Visits>().0.clear();
    app.update();
    assert_eq!(app.world().resource::<Visits>().0, [Step, Input, Sync]);

    let world = app.world_mut();
    world.resource_mut::<Visits>().0.clear();
    world
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Menu);
    app.update();
    assert_eq!(scene(&app), AppState::Menu);
    assert!(app.world().resource::<Visits>().0.is_empty());
    assert_eq!(count::<HomeScene>(app.world_mut()), 0);
}

#[test]
fn f12_quits_at_home_only_under_agent_playtest() {
    let scratch = Scratch::new("home-agent-quit");
    // Quitting from live Home writes the save (M13 Task 9): keep it in the scratch folder.
    let save = scratch.0.join("home-save.ron");
    let save = save.to_str().unwrap();
    for (flags, exits) in [
        (&["--home", "--new", "--home-save", save][..], 0),
        (
            &["--agent-playtest", "--home", "--new", "--home-save", save][..],
            1,
        ),
        (&["--agent-playtest", "--home-save", save][..], 1),
        (&["--agent-playtest", "--rock-city"][..], 1),
    ] {
        let mut app = launch_app_with(&scratch, flags, |_| {});
        app.update();
        assert_eq!(scene(&app), AppState::Home);
        key(&mut app, KeyCode::F12, ButtonState::Pressed);
        app.update();
        assert_eq!(app.world().resource::<Messages<AppExit>>().len(), exits);
        assert_eq!(app.should_exit(), (exits == 1).then_some(AppExit::Success));
    }
}

#[test]
fn explicit_battle_launches_keep_their_path() {
    const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data");
    const REPLAY: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../af_sim/tests/fixtures/skeleton_walk.log"
    );
    let scratch = Scratch::new("explicit-battle-launches");
    let trace = scratch.0.join("frames.csv");
    let record = scratch.0.join("battle.log");
    for (flags, squads) in [
        (&["--scenario", SKELETON_SCENARIO][..], 1),
        (&["--replay", REPLAY][..], 1),
        (&["--script", "0 look 0 0 300"][..], 0),
        (&["--script", ""][..], 0),
        (&["--data", DATA][..], 0),
        (&["--record", record.to_str().unwrap()][..], 0),
        (&["--skip-menu"][..], 0),
        (&["--skip-menu", "--agent-playtest"][..], 0),
        (&["--trace-frames", trace.to_str().unwrap()][..], 0),
    ] {
        let mut app = launch_app_with(&scratch, flags, |_| {});
        let initial_tick = tick(&app);
        app.update();
        assert_view(&mut app, AppState::Match, None);
        tap(&mut app, KeyCode::F9);
        assert_view(&mut app, AppState::Match, None);
        assert_eq!(
            app.world().resource::<Match>().sim.squads().count(),
            squads,
            "{flags:?}"
        );
        assert!(tick(&app) > initial_tick, "{flags:?}");
        if flags.contains(&"--agent-playtest") {
            tap(&mut app, KeyCode::F12);
            assert_eq!(app.should_exit(), Some(AppExit::Success));
        }
    }
    assert!(trace.is_file());
}

#[test]
fn repeated_f9_round_trips_keep_one_view_and_suspend_the_same_battle() {
    let scratch = Scratch::new("preview-round-trips");
    let flags = ["--rock-city", "--agent-playtest"];
    let mut app = launch_app_with(&scratch, &flags, |app| {
        app.init_asset::<AudioSource>();
    });
    app.update();
    for _ in 0..3 {
        let before_battle = tick(&app);
        tap(&mut app, KeyCode::F9);
        assert_view(&mut app, AppState::Match, Some(TO_ROCK_CITY));
        let before_home = tick(&app);
        assert!(before_home > before_battle);

        tap(&mut app, KeyCode::F9);
        for _ in 0..3 {
            app.update();
        }
        assert_view(&mut app, AppState::Home, Some(TO_BATTLE));
        assert_eq!(tick(&app), before_home);
        assert_eq!(ambience_players(app.world_mut()), 1);
    }
}

fn lighting(app: &mut App) -> (u32, Color) {
    let world = app.world_mut();
    let camera = world.query::<&Camera>().single(world).unwrap();
    let ClearColorConfig::Custom(sky) = camera.clear_color else {
        panic!("the preview and battle cameras each have their own sky colour");
    };
    let sun = world.query::<&DirectionalLight>().single(world).unwrap();
    (sun.illuminance.to_bits(), sky)
}

fn original_lighting() -> (u32, Color) {
    (
        DirectionalLight::default().illuminance.to_bits(),
        camera::SKY,
    )
}

/// The headless Home apps carry no render plugins, so a `Mesh3d` brings no `Visibility` unless this
/// plugin registers it, as the game does.
pub(super) fn add_headless_visibility(app: &mut App) {
    app.init_resource::<Assets<SkinnedMeshInverseBindposes>>()
        .add_plugins(VisibilityPlugin);
}

/// Runs `frames` frames.
pub(super) fn run(app: &mut App, frames: usize) {
    for _ in 0..frames {
        app.update();
    }
}

/// Home after its first frames, with the clock stopped so that only the keys change it.
pub(super) fn settled(mut app: App) -> App {
    run(&mut app, 10);
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
    app.update();
    app
}

/// The gates that are shut now, among a dialog, the Pause menu and Settings.
pub(super) fn shut_gates(app: &mut App) -> Vec<&'static str> {
    let world = app.world_mut();
    let dialog_open = world.query::<&Dialog>().iter(world).next().is_some();
    let paused = world
        .get_resource::<State<MatchPhase>>()
        .is_some_and(|phase| *phase.get() != MatchPhase::Running);
    [
        (dialog_open, "dialog"),
        (paused, "pause"),
        (world.contains_resource::<SettingsOpen>(), "settings"),
    ]
    .into_iter()
    .filter_map(|(shut, gate)| shut.then_some(gate))
    .collect()
}

fn assert_glow(app: &mut App, visible: bool, strength: f32) -> [AssetId<StandardMaterial>; 2] {
    let world = app.world_mut();
    let mut ids = [None; 2];
    let mut inserts = world.query::<(
        &GlowInsert,
        &ChildOf,
        &Mesh3d,
        &Transform,
        &MeshMaterial3d<StandardMaterial>,
        &InheritedVisibility,
        &Pickable,
    )>();
    let materials = world.resource::<Assets<StandardMaterial>>();
    for (insert, parent, mesh, transform, material, visibility, pickable) in inserts.iter(world) {
        let parent = world.entity(parent.parent());
        assert!(!parent.contains::<Mesh3d>());
        assert!(!parent.contains::<MeshMaterial3d<StandardMaterial>>());
        let bounds = world
            .resource::<Assets<Mesh>>()
            .get(&mesh.0)
            .unwrap()
            .get_aabb()
            .unwrap();
        assert_eq!(Vec3::from(bounds.center), Vec3::ZERO);
        assert_eq!(Vec3::from(bounds.half_extents), Vec3::splat(0.5));
        let (index, colour) = match insert {
            GlowInsert::Amber => {
                assert_eq!(parent.get::<AmberWindowAnchor>().unwrap().0, 25);
                assert_eq!(
                    *transform,
                    Transform::from_xyz(0.0, 0.0, 0.51).with_scale(Vec3::new(0.8, 0.60, 0.04))
                );
                (0, Vec3::new(1.0, 0.52, 0.16))
            }
            GlowInsert::Teal => {
                assert_eq!(parent.get::<PlaceView>().unwrap().0, Place::CovenantLamp);
                // In parent space the insert straddles the south face below the label.
                assert_eq!(
                    *transform,
                    Transform::from_xyz(0.0, 0.18, 0.51).with_scale(Vec3::new(0.8, 0.40, 0.04))
                );
                (1, Vec3::new(0.10, 0.65, 0.60))
            }
        };
        assert_eq!(visibility.get(), visible);
        assert_eq!(*pickable, Pickable::IGNORE);
        let emissive = materials.get(&material.0).unwrap().emissive;
        let expected = colour * strength;
        assert!(Vec3::new(emissive.red, emissive.green, emissive.blue).abs_diff_eq(expected, 1e-6));
        assert!(ids[index].replace(material.0.id()).is_none());
    }
    let [amber, teal] = ids.map(Option::unwrap);
    assert_ne!(amber, teal);
    [amber, teal]
}

fn chord(app: &mut App, keys: &[KeyCode]) {
    for &code in keys {
        key(app, code, ButtonState::Pressed);
    }
    app.update();
    for &code in keys {
        key(app, code, ButtonState::Released);
    }
    app.update();
}

#[test]
fn f4_cycles_fixed_light_samples_from_the_original_look() {
    use af_home::time::{DUSK_TICK, TICKS_PER_DAY};

    let scratch = Scratch::new("preview-light-cycle");
    let global_clear = Color::srgb(0.7, 0.6, 0.5);
    let mut app = launch_app_with(&scratch, &["--rock-city"], |app| {
        add_headless_visibility(app);
        app.insert_resource(ClearColor(global_clear));
    });
    app.update();
    let original = original_lighting();
    assert_eq!(lighting(&mut app), original);
    let glow_ids = assert_glow(&mut app, false, 0.35);
    assert_eq!(count::<AmberWindowAnchor>(app.world_mut()), 1);
    let material_count = app.world().resource::<Assets<StandardMaterial>>().len();
    let mesh_count = app.world().resource::<Assets<Mesh>>().len();
    let initial_tick = tick(&app);

    let sample = |tick| {
        let (illuminance, sky) = daylight_look(tick, f32::from_bits(original.0), original.1);
        (illuminance.to_bits(), sky)
    };
    let dawn = sample(TICKS_PER_DAY / 8);
    let night = sample(DUSK_TICK + super::light::DUSK_FADE_TICKS);
    assert!(night.0 < dawn.0 && dawn.0 < original.0);
    assert_ne!(dawn.1, original.1);
    assert_ne!(night.1, dawn.1);
    for _ in 0..2 {
        for (expected, visible, strength) in [
            (dawn, true, 0.675),
            (night, true, 1.0),
            (original, false, 0.35),
        ] {
            key(&mut app, KeyCode::F4, ButtonState::Pressed);
            app.update();
            assert_eq!(lighting(&mut app), expected);
            assert_eq!(assert_glow(&mut app, visible, strength), glow_ids);
            assert_eq!(count::<AmberWindowAnchor>(app.world_mut()), 1);
            assert_eq!(
                app.world().resource::<Assets<StandardMaterial>>().len(),
                material_count
            );
            assert_eq!(app.world().resource::<Assets<Mesh>>().len(), mesh_count);
            assert_eq!(app.world().resource::<ClearColor>().0, global_clear);
            assert_eq!(tick(&app), initial_tick);
            key(&mut app, KeyCode::F4, ButtonState::Released);
            app.update();
        }
    }
}

#[test]
fn f4_requires_a_fresh_unmodified_press_outside_modals() {
    let scratch = Scratch::new("preview-light-guards");
    let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
    app.update();
    let original = original_lighting();
    for modifier in [
        KeyCode::AltLeft,
        KeyCode::AltRight,
        KeyCode::ControlLeft,
        KeyCode::ShiftRight,
        KeyCode::SuperLeft,
    ] {
        chord(&mut app, &[modifier, KeyCode::F4]);
        assert_eq!(lighting(&mut app), original);
    }

    chord(&mut app, &[KeyCode::Escape, KeyCode::F4]);
    assert_eq!(
        *app.world().resource::<State<MatchPhase>>().get(),
        MatchPhase::PauseMenu
    );
    tap(&mut app, KeyCode::F4);
    assert_eq!(lighting(&mut app), original);
    chord(&mut app, &[KeyCode::Escape, KeyCode::F4]);
    assert_eq!(
        *app.world().resource::<State<MatchPhase>>().get(),
        MatchPhase::Running
    );
    assert_eq!(lighting(&mut app), original);

    app.world_mut().write_message(OpenSettings);
    tap(&mut app, KeyCode::F4);
    assert!(app.world().contains_resource::<SettingsOpen>());
    assert_eq!(lighting(&mut app), original);
    tap(&mut app, KeyCode::F4);
    assert_eq!(lighting(&mut app), original);
    chord(&mut app, &[KeyCode::Escape, KeyCode::F4]);
    assert!(!app.world().contains_resource::<SettingsOpen>());
    assert_eq!(lighting(&mut app), original);

    let repeat = KeyboardInput {
        key_code: KeyCode::F4,
        logical_key: Key::Dead(None),
        state: ButtonState::Pressed,
        text: None,
        repeat: true,
        window: Entity::PLACEHOLDER,
    };
    app.world_mut().write_message(repeat.clone());
    app.update();
    assert_eq!(lighting(&mut app), original);
    key(&mut app, KeyCode::F4, ButtonState::Released);
    app.update();

    key(&mut app, KeyCode::F4, ButtonState::Pressed);
    app.update();
    let dawn = lighting(&mut app);
    assert_ne!(dawn, original);
    app.update();
    app.world_mut().write_message(repeat);
    app.update();
    assert_eq!(lighting(&mut app), dawn);
}

#[test]
fn f9_cleans_up_preview_light_and_each_home_visit_starts_at_original() {
    let scratch = Scratch::new("preview-light-round-trips");
    let mut app = launch_app_with(&scratch, &["--rock-city"], add_headless_visibility);
    app.update();
    let original = original_lighting();
    let glow_ids = assert_glow(&mut app, false, 0.35);

    for _ in 0..2 {
        tap(&mut app, KeyCode::F4);
        tap(&mut app, KeyCode::F4);
        assert_ne!(lighting(&mut app), original);
        assert_eq!(assert_glow(&mut app, true, 1.0), glow_ids);

        chord(&mut app, &[KeyCode::F4, KeyCode::F9]);
        assert_eq!(scene(&app), AppState::Match);
        assert_eq!(count::<PreviewLight>(app.world_mut()), 0);
        assert_eq!(count::<PreviewSun>(app.world_mut()), 0);
        assert_eq!(count::<GlowInsert>(app.world_mut()), 0);
        assert!(!app.world().contains_resource::<TableLight>());
        tap(&mut app, KeyCode::F4);
        assert_eq!(lighting(&mut app), original);

        chord(&mut app, &[KeyCode::F4, KeyCode::F9]);
        assert_eq!(scene(&app), AppState::Home);
        assert_eq!(count::<PreviewLight>(app.world_mut()), 1);
        assert_eq!(count::<PreviewSun>(app.world_mut()), 1);
        assert_eq!(lighting(&mut app), original);
        assert_eq!(assert_glow(&mut app, false, 0.35), glow_ids);
    }
}

fn pause_page(app: &mut App) -> PausePage {
    let world = app.world_mut();
    world.query::<&PauseMenu>().single(world).unwrap().page()
}

#[test]
fn rock_city_uses_the_pause_settings_and_quit_dialogs() {
    let scratch = Scratch::new("preview-pause-settings-quit");
    let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
    app.update();
    tap(&mut app, KeyCode::Escape);
    assert_eq!(
        *app.world().resource::<State<MatchPhase>>().get(),
        MatchPhase::PauseMenu
    );
    assert!(!app.world().contains_resource::<SettingsOpen>());
    tap(&mut app, KeyCode::F9);
    assert_eq!(scene(&app), AppState::Home);

    light_settings(&mut app);
    tap(&mut app, KeyCode::Enter);
    assert!(app.world().contains_resource::<SettingsOpen>());
    tap(&mut app, KeyCode::F9);
    assert_eq!(scene(&app), AppState::Home);
    tap(&mut app, KeyCode::Escape);
    assert!(!app.world().contains_resource::<SettingsOpen>());
    tap(&mut app, KeyCode::ArrowDown);
    tap(&mut app, KeyCode::Enter);
    assert_eq!(
        *app.world().resource::<State<MatchPhase>>().get(),
        MatchPhase::PauseMenu
    );
    assert_eq!(pause_page(&mut app), PausePage::ConfirmQuit);
    tap(&mut app, KeyCode::ArrowRight);
    tap(&mut app, KeyCode::Enter);
    assert_eq!(app.should_exit(), Some(AppExit::Success));
}

/// Stores the player's choice of live Home's golden light, for a launch after it.
pub(super) fn store_the_golden_light(scratch: &Scratch, choice: &str) {
    let line = format!("game.{HOME_LOOK_SETTING} = {choice}\n");
    std::fs::write(scratch.0.join("settings.txt"), line).expect("a settings file");
}

/// Stands the Home clock, paused, at `tick` of a Month begun on day 1, past the start card, and
/// draws the frame.
pub(super) fn stand_the_clock_at(app: &mut App, tick: af_home::time::HomeTick) {
    let mut sim = af_home::testkit::home();
    af_home::testkit::start_day1(&mut sim);
    af_home::testkit::run_to_tick(&mut sim, tick);
    let mut game = app.world_mut().resource_mut::<HomeGame>();
    game.sim = sim;
    game.speed = HomeSpeed::Paused;
    app.update();
}

/// Without the people's layer the eye would see no skin that throws a people's shadow.
#[test]
fn homes_eye_sees_the_people_who_throw_shadows() {
    let scratch = Scratch::new("home-eye-layers");
    let mut app = live_home_app(&scratch, |_| {});
    let world = app.world_mut();

    let mut eyes = world.query_filtered::<&RenderLayers, (With<Camera3d>, With<HomeScene>)>();

    assert_eq!(*eyes.single(world).unwrap(), seen_by_the_eye());
}

#[test]
fn leaving_home_despawns_the_table() {
    let scratch = Scratch::new("home-table-despawn");
    let mut app = live_home_app(&scratch, |_| {});
    assert_eq!(count::<TableDeck>(app.world_mut()), 1);
    assert!(count::<PlaceView>(app.world_mut()) > 0);
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Menu);
    app.update();
    assert_eq!(scene(&app), AppState::Menu);
    let world = app.world_mut();
    assert_eq!(count::<HomeScene>(world), 0);
    assert_eq!(count::<TableDeck>(world), 0);
    assert_eq!(count::<PlaceView>(world), 0);
    assert_eq!(count::<AmberWindowAnchor>(world), 0);
    assert_eq!(count::<PlaceLabel>(world), 0);
}

#[test]
fn night_is_darker_than_work_on_the_table() {
    let scratch = Scratch::new("home-light-night");
    let mut app = live_home_app(&scratch, add_headless_visibility);
    stand_the_clock_at(&mut app, 100);
    let (work_illuminance, work_sky) = lighting(&mut app);
    let (original_illuminance, original_sky) = original_lighting();
    let (illuminance, sky) = daylight_look(100, f32::from_bits(original_illuminance), original_sky);
    assert_eq!((work_illuminance, work_sky), (illuminance.to_bits(), sky));
    assert_eq!(app.world().resource::<TableLight>().daylight_pm, 1_000);

    stand_the_clock_at(&mut app, 200);
    let (night_illuminance, night_sky) = lighting(&mut app);
    assert!(f32::from_bits(night_illuminance) < f32::from_bits(work_illuminance));
    assert_ne!(night_sky, work_sky);
    assert_eq!(
        app.world().resource::<TableLight>().daylight_pm,
        super::light::NIGHT_PM
    );
    assert_glow(&mut app, true, 1.0);
}

#[test]
fn leaving_home_restores_the_battle_light_and_clear_colour() {
    let scratch = Scratch::new("home-light-restore");
    let global_clear = Color::srgb(0.7, 0.6, 0.5);
    let mut app = live_home_app(&scratch, |app| {
        app.init_asset::<AudioSource>()
            .insert_resource(ClearColor(global_clear));
    });
    tap(&mut app, KeyCode::F9);
    assert_eq!(scene(&app), AppState::Match);
    let battle = lighting(&mut app);

    tap(&mut app, KeyCode::F9);
    assert_eq!(scene(&app), AppState::Home);
    stand_the_clock_at(&mut app, 200);
    assert_ne!(lighting(&mut app), battle);
    assert_eq!(app.world().resource::<ClearColor>().0, global_clear);

    tap(&mut app, KeyCode::F9);
    assert_eq!(scene(&app), AppState::Match);
    assert_eq!(lighting(&mut app), battle);
    assert_eq!(app.world().resource::<ClearColor>().0, global_clear);
}

#[test]
fn f4_leaves_the_clock_driven_light_alone_in_live_home_play() {
    let scratch = Scratch::new("home-light-f4-live");
    let mut app = live_home_app(&scratch, |_| {});
    stand_the_clock_at(&mut app, 100);
    let work = lighting(&mut app);
    tap(&mut app, KeyCode::F4);
    assert_eq!(lighting(&mut app), work);
}

/// What F3 must leave alone: the tick, the state hash, the purse and the speed setting.
fn month(app: &App) -> (HomeTick, u64, i64, HomeSpeed) {
    let game = app.world().resource::<HomeGame>();
    let sim = &game.sim;
    (
        sim.tick(),
        sim.state_hash(),
        sim.ledger().aether,
        game.speed,
    )
}

fn mode(app: &App) -> HomeMode {
    *app.world().resource::<HomeMode>()
}

fn assert_home_hint(app: &mut App, hint: &str) {
    assert_eq!(scene(app), AppState::Home);
    assert_preview_chip(app.world_mut(), AppState::Home, Some(hint));
}

/// The Home sun's place, tint and shadows, and whether the camera has a sky fill of its own.
fn sun_and_fill(app: &mut App) -> (Transform, Color, bool, bool) {
    let world = app.world_mut();
    let (transform, sun) = world
        .query_filtered::<(&Transform, &DirectionalLight), With<PreviewSun>>()
        .single(world)
        .unwrap();
    let (transform, color, shadows) = (*transform, sun.color, sun.shadow_maps_enabled);
    let filled = world
        .query_filtered::<Has<AmbientLight>, With<PreviewLight>>()
        .single(world)
        .unwrap();
    (transform, color, shadows, filled)
}

#[test]
fn f3_shows_rock_city_over_a_month_that_stands_still_and_returns_to_it() {
    let scratch = Scratch::new("f3-round-trip");
    let mut app = live_home_playtest_app(&scratch, add_headless_visibility);
    stand_the_clock_at(&mut app, 200);
    let night = lighting(&mut app);
    let sun = sun_and_fill(&mut app);
    assert_ne!(night, original_lighting());
    app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;
    let before = month(&app);

    tap(&mut app, KeyCode::F3);
    assert_eq!(mode(&app), HomeMode::Preview);
    assert_home_hint(&mut app, PREVIEW_TO_HOME);
    assert_eq!(lighting(&mut app), original_lighting());
    assert_glow(&mut app, false, 0.35);
    tap(&mut app, KeyCode::F4);
    let dawn = lighting(&mut app);
    assert_ne!(dawn, original_lighting());
    for _ in 0..200 {
        app.update();
    }
    assert_eq!(lighting(&mut app), dawn);
    assert_eq!(month(&app), before);

    // Read the Month on the way back before its clock runs on.
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
    tap(&mut app, KeyCode::F3);
    assert_eq!(mode(&app), HomeMode::Live);
    assert_home_hint(&mut app, LIVE_TO_BATTLE);
    assert_eq!(month(&app), before);
    assert_eq!(lighting(&mut app), night);
    assert_eq!(sun_and_fill(&mut app), sun);
    assert_glow(&mut app, true, 1.0);

    app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
    reach_tick(&mut app, before.0 + 1);
}

#[test]
fn f3_changes_neither_view_nor_hint_for_a_player() {
    let scratch = Scratch::new("f3-player");
    let mut app = live_home_app(&scratch, |_| {});

    tap(&mut app, KeyCode::F3);

    assert_eq!(mode(&app), HomeMode::Live);
    assert_home_hint(&mut app, LIVE_TO_BATTLE);
}

#[test]
fn every_hint_a_player_sees_names_esc_and_not_f3() {
    for hint in [LIVE_TO_BATTLE, TO_BATTLE, TO_ROCK_CITY] {
        assert!(hint.contains("Esc Menu"), "{hint}");
        assert!(!hint.contains("F3"), "{hint}");
    }
}

#[test]
fn f3_then_battle_and_back_ends_on_live_home_with_the_same_month() {
    let scratch = Scratch::new("f3-battle");
    let mut app = live_home_playtest_app(&scratch, |_| {});
    assert_no_legacy_effects(app.world_mut());
    stand_the_clock_at(&mut app, 100);
    let before = month(&app);

    tap(&mut app, KeyCode::F3);
    assert_eq!(mode(&app), HomeMode::Preview);
    assert_no_legacy_effects(app.world_mut());
    tap(&mut app, KeyCode::F9);
    assert_eq!(scene(&app), AppState::Match);
    tap(&mut app, KeyCode::F3);
    tap(&mut app, KeyCode::F9);
    assert_home_hint(&mut app, PREVIEW_TO_HOME);
    assert_eq!(lighting(&mut app), original_lighting());
    assert_no_legacy_effects(app.world_mut());
    assert_eq!(month(&app), before);

    tap(&mut app, KeyCode::F3);
    assert_home_hint(&mut app, LIVE_TO_BATTLE);
    assert_eq!(mode(&app), HomeMode::Live);
    assert_no_legacy_effects(app.world_mut());
    assert_eq!(month(&app), before);
}

#[test]
fn f3_does_nothing_in_pause_or_settings_or_after_a_rock_city_launch() {
    let scratch = Scratch::new("f3-guards");
    let mut app = live_home_playtest_app(&scratch, |_| {});
    tap(&mut app, KeyCode::Escape);
    assert_eq!(pause_page(&mut app), PausePage::Menu);
    tap(&mut app, KeyCode::F3);
    assert_eq!(mode(&app), HomeMode::Live, "the Pause page");

    light_quit(&mut app);
    tap(&mut app, KeyCode::Enter);
    assert_eq!(pause_page(&mut app), PausePage::ConfirmQuit);
    tap(&mut app, KeyCode::F3);
    assert_eq!(mode(&app), HomeMode::Live, "the quit question");
    assert_eq!(pause_page(&mut app), PausePage::ConfirmQuit);

    app.world_mut()
        .resource_mut::<NextState<MatchPhase>>()
        .set(MatchPhase::Running);
    app.update();
    app.world_mut().write_message(OpenSettings);
    app.update();
    assert!(app.world().contains_resource::<SettingsOpen>());
    tap(&mut app, KeyCode::F3);
    assert_eq!(mode(&app), HomeMode::Live);

    let mut rock_city = launch_app_with(&scratch, &["--rock-city", "--agent-playtest"], |_| {});
    rock_city.update();
    tap(&mut rock_city, KeyCode::F3);
    assert_eq!(mode(&rock_city), HomeMode::RockCity);
    assert_home_hint(&mut rock_city, TO_BATTLE);
}

#[test]
fn the_live_homes_keys_do_nothing_behind_the_preview() {
    let scratch = Scratch::new("f3-keys");
    let mut app = live_home_playtest_app(&scratch, |_| {});
    reach_tick(&mut app, 1);
    let focused = app.world_mut().spawn_empty().id();
    app.insert_resource(InputFocus::from_entity(focused));
    let before = month(&app);

    tap(&mut app, KeyCode::F3);
    assert_eq!(app.world().resource::<InputFocus>().get(), None);
    for code in [
        KeyCode::Enter,
        KeyCode::Space,
        KeyCode::Digit0,
        KeyCode::Minus,
        KeyCode::Equal,
        KeyCode::Tab,
        KeyCode::KeyB,
    ] {
        tap(&mut app, code);
    }
    let game = app.world().resource::<HomeGame>();
    assert!(game.outbox.is_empty());
    assert!(game.sim.ledger().prompts.contains(&Prompt::StartCard));
    assert_eq!(month(&app), before);
}

const SHIPPED_DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data");

/// A scratch copy of the shipped data whose `home.ron` rules on `plots` Plots.
fn data_with_home_plots(scratch: &Scratch, plots: u8) -> PathBuf {
    let copy = scratch.0.join("data");
    copy_dir(Path::new(SHIPPED_DATA), &copy);
    let home_ron = copy.join("home/home.ron");
    let shipped = fs::read_to_string(&home_ron).unwrap();
    let rule = "plots: 2),";
    assert_eq!(
        shipped.matches(rule).count(),
        1,
        "home.ron's one shelf rule"
    );
    let changed = shipped.replace(rule, &format!("plots: {plots}),"));
    fs::write(&home_ron, changed).unwrap();
    copy
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// `--data <data>` with the save kept in the scratch folder.
fn data_flags(scratch: &Scratch, data: &Path) -> args::Flags {
    let save = scratch.0.join("home-save.ron");
    let argv = [
        "--data",
        data.to_str().unwrap(),
        "--home-save",
        save.to_str().unwrap(),
    ];
    args::parse(&argv.map(str::to_owned)).unwrap()
}

#[test]
fn build_home_refuses_a_table_whose_plot_count_differs_from_home_ron() {
    let scratch = Scratch::new("home-plot-count-build");
    let three = data_with_home_plots(&scratch, 3);
    let error = build_home(&data_flags(&scratch, &three))
        .err()
        .expect("the Table's two Plots against home.ron's three");
    assert_eq!(
        error,
        "table.ron: places: 2 Plots, but home.ron shelf.plots is 3"
    );
}

#[test]
fn the_shipped_data_builds_home_from_the_data_dir_and_the_builtin_copy() {
    let scratch = Scratch::new("home-plot-count-shipped");
    let shipped = data_flags(&scratch, Path::new(SHIPPED_DATA));
    assert!(build_home(&shipped).is_ok(), "the shipped data dir");
    let mut builtin = shipped;
    builtin.data = None;
    assert!(build_home(&builtin).is_ok(), "the built-in data");
}

#[test]
#[should_panic(
    expected = "aetherfall cannot start: table.ron: places: 2 Plots, but home.ron shelf.plots is 3"
)]
fn live_startup_refuses_a_table_whose_plot_count_differs_from_home_ron() {
    let scratch = Scratch::new("home-plot-count-live");
    let three = data_with_home_plots(&scratch, 3);
    let save = scratch.0.join("home-save.ron");
    let flags = [
        "--home",
        "--new",
        "--data",
        three.to_str().unwrap(),
        "--home-save",
        save.to_str().unwrap(),
    ];
    let _never_started = launch_app_with(&scratch, &flags, |_| {});
}

#[test]
fn live_startup_on_the_shipped_data_dir_enters_home() {
    let scratch = Scratch::new("home-plot-count-live-shipped");
    let save = scratch.0.join("home-save.ron");
    let flags = [
        "--home",
        "--new",
        "--data",
        SHIPPED_DATA,
        "--home-save",
        save.to_str().unwrap(),
    ];
    let mut app = launch_app_with(&scratch, &flags, |_| {});
    app.update();
    app.update();
    assert_eq!(scene(&app), AppState::Home);
    assert_eq!(count::<TableDeck>(app.world_mut()), 1);
}
