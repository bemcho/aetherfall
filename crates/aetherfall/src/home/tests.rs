use af_home::ids::PlotId;
use bevy::audio::{AudioSource, PlaybackMode, PlaybackSettings};
use bevy::prelude::*;
use gt_settings::SettingsOpen;

use super::{
    BATTLE_HINT_TOP_PX, TO_BATTLE, TO_ROCK_CITY,
    layout::Place,
    scene::{PlaceLabel, TableDeck},
};
use crate::{
    AppState,
    driver::Match,
    pause::MatchPhase,
    scene::TidePlaneView,
    tests::{SKELETON_SCENARIO, Scratch, launch_app_with, tap},
    widgets::{CHIP_PADDING, PANEL_MARGIN_PX, WorldAnchor, WorldAnchorExclusion},
};

// Test the recovered sky while runtime registration waits for the Table art.
#[path = "art/sky.rs"]
mod sky;

fn scene(app: &App) -> AppState {
    *app.world().resource::<State<AppState>>().get()
}

fn tick(app: &App) -> af_sim::Tick {
    app.world().resource::<Match>().sim.tick()
}

fn count<T: Component>(world: &mut World) -> usize {
    world.query::<&T>().iter(world).count()
}

fn assert_view(app: &mut App, state: AppState, hint: Option<&str>) {
    assert_eq!(scene(app), state);
    let world = app.world_mut();
    let home = state == AppState::Home;
    assert_eq!(count::<Camera>(world), 1);
    assert_eq!(count::<Camera3d>(world), 1);
    assert_eq!(count::<DirectionalLight>(world), 1);
    assert_eq!(count::<TableDeck>(world), usize::from(home));
    assert_eq!(count::<TidePlaneView>(world), usize::from(!home));
    // The Table has eleven place labels, including both Garden shelf plots, and six district labels.
    assert_eq!(count::<WorldAnchor>(world), if home { 17 } else { 0 });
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
        .filter(|text| [TO_BATTLE, TO_ROCK_CITY].contains(text));
    assert!(hints.eq(hint));
    assert_preview_chip(world, state, hint);
    assert!(audio_loops(world) <= 1);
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
    if state == AppState::Home {
        assert_eq!((node.left, node.top), (margin, margin));
    } else {
        assert_eq!(
            (node.right, node.top),
            (margin, Val::Px(BATTLE_HINT_TOP_PX))
        );
    }
    assert_eq!(node.padding, CHIP_PADDING);
    assert_eq!(surface.get::<BoxShadow>().unwrap().len(), 2);
    assert_eq!(surface.get::<Pickable>(), Some(&Pickable::IGNORE));
    let children = surface.get::<Children>().unwrap();
    assert_eq!(children.len(), 1);
    let label = world.entity(children[0]);
    assert_eq!(label.get::<Text>().unwrap().0, hint);
    assert!(!label.contains::<BackgroundGradient>());
    assert_eq!(label.get::<Pickable>(), Some(&Pickable::IGNORE));
}

fn audio_loops(world: &mut World) -> usize {
    world
        .query::<&PlaybackSettings>()
        .iter(world)
        .filter(|settings| matches!(settings.mode, PlaybackMode::Loop))
        .count()
}

#[test]
fn ordinary_launch_goes_directly_to_rock_city() {
    let scratch = Scratch::new("ordinary-home-launch");
    for flags in [&[][..], &["--agent-playtest"]] {
        let mut app = launch_app_with(&scratch, flags, |_| {});
        assert_eq!(scene(&app), AppState::Loading);
        let initial_tick = tick(&app);
        app.update();
        assert_view(&mut app, AppState::Home, Some(TO_BATTLE));
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(tick(&app), initial_tick);
    }
}

#[test]
fn explicit_battle_launches_keep_their_path() {
    const REPLAY: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../af_sim/tests/fixtures/skeleton_walk.log"
    );
    let scratch = Scratch::new("explicit-battle-launches");
    let trace = scratch.0.join("frames.csv");
    for flags in [
        &["--scenario", SKELETON_SCENARIO][..],
        &["--replay", REPLAY],
        &["--script", "0 look 0 0 300"],
        &["--script", ""],
        &["--skip-menu"],
        &["--skip-menu", "--agent-playtest"],
        &["--trace-frames", trace.to_str().unwrap()],
    ] {
        let mut app = launch_app_with(&scratch, flags, |_| {});
        let initial_tick = tick(&app);
        app.update();
        assert_view(&mut app, AppState::Match, None);
        tap(&mut app, KeyCode::F9);
        assert_view(&mut app, AppState::Match, None);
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
    let mut app = launch_app_with(&scratch, &[], |app| {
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
        assert_eq!(audio_loops(app.world_mut()), 1);
    }
}

#[test]
fn rock_city_uses_the_pause_settings_and_quit_dialogs() {
    let scratch = Scratch::new("preview-pause-settings-quit");
    let mut app = launch_app_with(&scratch, &[], |_| {});
    app.update();
    tap(&mut app, KeyCode::Escape);
    assert_eq!(
        *app.world().resource::<State<MatchPhase>>().get(),
        MatchPhase::PauseMenu
    );
    tap(&mut app, KeyCode::F9);
    assert_eq!(scene(&app), AppState::Home);

    tap(&mut app, KeyCode::ArrowDown);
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
        MatchPhase::ConfirmQuit
    );
    tap(&mut app, KeyCode::ArrowRight);
    tap(&mut app, KeyCode::Enter);
    assert_eq!(app.should_exit(), Some(AppExit::Success));
}
