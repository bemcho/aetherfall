//! F1 hides every Home window and shows them back as they were (owner decision 2026-12-16). Each
//! window is minimized or hidden on its own in [`windows`]. F3's Rock City preview hides them in
//! the same way, all but what it shows itself ([`RockCityView`]).
//!
//! A Home window is a root UI node that leaves with Home. Only its visibility changes, so it keeps
//! its place and contents, and the Home clock runs on. Hidden UI takes no pointer events, so clicks
//! and the wheel reach the Table. Keys follow the same rule: `home_ui_shown` keeps Escape and Enter
//! from windows the player cannot see, and `WindowsInFull` from one put away by itself. Pause,
//! Settings and other dialogs do not belong to Home.

use bevy::{camera::visibility::VisibilitySystems, prelude::*, ui::UiSystems};
use gt_settings::{Dialog, SettingsSystems, settings_closed};

use crate::{
    AppState,
    pause::pause_closed,
    widgets::{Draggable, WorldAnchor},
};

use super::{HomeMode, library::LibraryMarker, previewing};

mod windows;

use self::windows::PutAwayWindows;
#[cfg(test)]
pub(crate) use self::windows::fixtures;
pub(crate) use self::windows::{
    HeaderIsFull, HoldsTheClock, OpenInFull, WindowButtonsSlot, WindowsInFull,
};

/// What the last F1 press asked for.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum HomeWindows {
    #[default]
    Shown,
    Hidden,
}

impl HomeWindows {
    fn toggled(self) -> Self {
        match self {
            Self::Shown => Self::Hidden,
            Self::Hidden => Self::Shown,
        }
    }
}

/// What F3's Rock City preview shows of Home's UI: its key hint, its F7 and F8 panels and the
/// Table's fixed labels. The labels that come and go have a [`WorldAnchor`] of their own.
#[derive(Component)]
pub(super) struct RockCityView;

/// Restore the visibility each window chose before we hid it for drawing. Keep one list
/// across frames so hiding a window doesn't move it between archetypes twice per frame.
#[derive(Resource, Default)]
struct HiddenWindows(Vec<(Entity, Visibility)>);

/// A root that F1 leaves in sight: what the player needs for the thing they are doing in the city.
#[derive(Component)]
pub(super) struct StaysUnderF1;

type RootNodes<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static DespawnOnExit<AppState>,
        Option<&'static Draggable>,
        Has<RockCityView>,
        Has<WorldAnchor>,
        Has<StaysUnderF1>,
        &'static mut Visibility,
    ),
    (With<Node>, Without<ChildOf>),
>;

pub(super) fn add_ui_toggle(app: &mut App) {
    windows::add_window_buttons(app);
    app.init_resource::<HomeWindows>()
        .init_resource::<HiddenWindows>()
        .add_systems(
            PreUpdate,
            (
                toggle_windows_on_f1
                    .run_if(pause_closed)
                    .run_if(settings_closed())
                    .run_if(not(any_with_component::<Dialog>)),
                show_hidden_windows,
            )
                .chain()
                .after(SettingsSystems::Actions)
                .run_if(in_state(AppState::Home)),
        )
        .add_systems(
            Update,
            let_the_library_marker_take_clicks.run_if(in_state(AppState::Home)),
        )
        .add_systems(
            PostUpdate,
            hide_windows
                // The Table labels' `project_anchors` sets their visibility just before layout.
                .after(UiSystems::Layout)
                .before(VisibilitySystems::VisibilityPropagate)
                .run_if(in_state(AppState::Home)),
        );
}

/// Whether the player sees the Home windows, so keys may act on them.
pub(super) fn home_ui_shown(
    windows: Option<Res<HomeWindows>>,
    mode: Option<Res<HomeMode>>,
) -> bool {
    windows.is_none_or(|windows| *windows == HomeWindows::Shown) && !previewing(mode)
}

fn toggle_windows_on_f1(keys: Res<ButtonInput<KeyCode>>, mut windows: ResMut<HomeWindows>) {
    if keys.just_pressed(KeyCode::F1) {
        *windows = windows.toggled();
        info!("Home windows: {:?}", *windows);
    }
}

/// Between this and `hide_windows` each window has the visibility its own systems give it, so a
/// window with nothing to show can be told from one the player hid. Nothing is drawn or picked
/// meanwhile.
fn show_hidden_windows(
    mut hidden: ResMut<HiddenWindows>,
    mut windows: Query<&mut Visibility, With<Node>>,
) {
    // F3 replaces the key hint. A window that has closed needs no restoration.
    for (window, shown_as) in hidden.0.drain(..) {
        if let Ok(mut visibility) = windows.get_mut(window) {
            *visibility = shown_as;
        }
    }
}

/// Runs on every frame, so a window that opens or shows itself while hidden is caught before it is
/// drawn. A window already hidden for its own reasons is left alone.
fn hide_windows(
    mut restore: ResMut<HiddenWindows>,
    all: Res<HomeWindows>,
    mode: Option<Res<HomeMode>>,
    put_away: Res<PutAwayWindows>,
    mut roots: RootNodes,
) {
    let previewing = previewing(mode);
    if *all == HomeWindows::Shown && !previewing && !put_away.hides_any() {
        return;
    }
    for (root, scope, window, in_rock_city, table_label, stays, mut visibility) in &mut roots {
        let hidden = (*all == HomeWindows::Hidden && !stays)
            || (previewing && !in_rock_city && !table_label)
            || window.is_some_and(|window| put_away.hides(*window));
        if hidden && scope.0 == AppState::Home && *visibility != Visibility::Hidden {
            restore.0.push((root, *visibility));
            *visibility = Visibility::Hidden;
        }
    }
}

/// The "Library" label stays on the Table in F3's preview, where a click on it must not open a
/// window the player cannot see.
fn let_the_library_marker_take_clicks(
    mode: Option<Res<HomeMode>>,
    mut markers: Query<&mut Pickable, With<LibraryMarker>>,
) {
    let pickable = if previewing(mode) {
        Pickable::IGNORE
    } else {
        Pickable::default()
    };
    for mut marker in &mut markers {
        marker.set_if_neq(pickable);
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, time::Duration};

    use af_home::time::HomeTick;
    use bevy::time::TimeUpdateStrategy;
    use gt_settings::{OpenSettings, SettingsOpen};

    use super::{
        fixtures::{hide, minimize, press_the_chip_of},
        *,
    };
    use crate::{
        home::{
            HomeScene, LIVE_TO_BATTLE, PREVIEW_TO_HOME, TO_BATTLE,
            driver::HomeGame,
            escape::{ClosesOnEscape, despawn_on_escape},
            library::OpenLibrary,
            live_home_app, live_home_playtest_app,
            tree_wall::TreeWallOpen,
        },
        pause::MatchPhase,
        tests::{Scratch, launch_app_with, tap},
    };

    type Shown = BTreeMap<Entity, Visibility>;

    fn rock_city(scratch: &Scratch) -> App {
        let mut app = launch_app_with(scratch, &["--rock-city"], |_| {});
        app.update();
        settle(&mut app);
        app
    }

    fn live_home(scratch: &Scratch) -> App {
        let mut app = live_home_app(scratch, |_| {});
        settle(&mut app);
        app
    }

    /// Lets the first windows open, then stops the clock so that only F1 changes them.
    fn settle(app: &mut App) {
        for _ in 0..10 {
            app.update();
        }
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.update();
    }

    fn windows(app: &mut App) -> Shown {
        let world = app.world_mut();
        world
            .query_filtered::<(Entity, &DespawnOnExit<AppState>, &Visibility), (With<Node>, Without<ChildOf>)>()
            .iter(world)
            .filter(|(_, scope, _)| scope.0 == AppState::Home)
            .map(|(window, _, visibility)| (window, *visibility))
            .collect()
    }

    fn scenery(app: &mut App) -> Shown {
        let world = app.world_mut();
        world
            .query_filtered::<(Entity, &Visibility), (With<HomeScene>, Without<Node>)>()
            .iter(world)
            .map(|(view, visibility)| (view, *visibility))
            .collect()
    }

    fn window_reading(app: &mut App, words: &str) -> Entity {
        let world = app.world_mut();
        world
            .query::<(&Text, &ChildOf)>()
            .iter(world)
            .find_map(|(text, parent)| (text.0 == words).then_some(parent.parent()))
            .unwrap()
    }

    fn assert_all_hidden(windows: &Shown) {
        assert!(
            windows.values().all(|shown| *shown == Visibility::Hidden),
            "{windows:?}"
        );
    }

    fn assert_f1_hides_and_restores(mut app: App, hint: &str) {
        let already_hidden = app
            .world_mut()
            .spawn((HomeScene, Node::default(), Visibility::Hidden))
            .id();
        let hint = window_reading(&mut app, hint);
        let windows_before = windows(&mut app);
        let scenery_before = scenery(&mut app);
        assert_eq!(windows_before[&hint], Visibility::Inherited);
        assert!(!scenery_before.is_empty());

        tap(&mut app, KeyCode::F1);
        let hidden = windows(&mut app);
        assert!(hidden.keys().eq(windows_before.keys()));
        assert_all_hidden(&hidden);
        assert_eq!(scenery(&mut app), scenery_before);

        tap(&mut app, KeyCode::F1);
        assert_eq!(windows(&mut app), windows_before);
        assert_eq!(windows_before[&already_hidden], Visibility::Hidden);
    }

    #[test]
    fn f1_hides_every_rock_city_window_and_shows_each_as_it_was() {
        let scratch = Scratch::new("ui-toggle-rock-city");
        assert_f1_hides_and_restores(rock_city(&scratch), TO_BATTLE);
    }

    #[test]
    fn f1_hides_every_live_home_window_and_shows_each_as_it_was() {
        let scratch = Scratch::new("ui-toggle-live-home");
        assert_f1_hides_and_restores(live_home(&scratch), LIVE_TO_BATTLE);
    }

    fn library_label_takes_clicks(app: &mut App) -> bool {
        let world = app.world_mut();
        *world
            .query_filtered::<&Pickable, With<LibraryMarker>>()
            .single(world)
            .unwrap()
            == Pickable::default()
    }

    fn live_playtest_home(scratch: &Scratch) -> App {
        let mut app = live_home_playtest_app(scratch, |_| {});
        settle(&mut app);
        app
    }

    #[test]
    fn hidden_windows_keep_their_archetype_and_f3_replaces_only_the_hint() {
        let scratch = Scratch::new("ui-hidden-f3");
        let mut app = live_playtest_home(&scratch);
        let window = app.world_mut().spawn((HomeScene, Node::default())).id();
        app.update();
        let archetype = app.world().entity(window).archetype().id();
        let tick = app.world().resource::<HomeGame>().sim.tick();
        tap(&mut app, KeyCode::F1);
        for words in [PREVIEW_TO_HOME, LIVE_TO_BATTLE] {
            tap(&mut app, KeyCode::F3);
            let hint = window_reading(&mut app, words);
            let hidden = windows(&mut app);
            assert_eq!(hidden[&hint], Visibility::Hidden);
            assert_eq!(hidden[&window], Visibility::Hidden);
            assert_eq!(app.world().entity(window).archetype().id(), archetype);
            assert_eq!(app.world().resource::<HomeGame>().sim.tick(), tick);
        }
        tap(&mut app, KeyCode::F1);
        let hint = window_reading(&mut app, LIVE_TO_BATTLE);
        let shown = windows(&mut app);
        assert_eq!(shown[&window], Visibility::Inherited);
        assert_eq!(shown[&hint], Visibility::Inherited);
    }

    #[test]
    fn f3_hides_the_home_windows_and_shows_each_as_it_was() {
        let scratch = Scratch::new("ui-toggle-f3");
        let mut app = live_playtest_home(&scratch);
        app.world_mut().trigger(OpenLibrary { card: None });
        app.update();
        app.update();
        let live_hint = window_reading(&mut app, LIVE_TO_BATTLE);
        let mut before = windows(&mut app);
        assert!(library_label_takes_clicks(&mut app));

        tap(&mut app, KeyCode::F3);
        let hint = window_reading(&mut app, PREVIEW_TO_HOME);
        let in_preview = windows(&mut app);
        assert_eq!(in_preview[&hint], Visibility::Inherited);
        for (window, visibility) in &in_preview {
            let window = app.world().entity(*window);
            assert!(
                *visibility == Visibility::Hidden
                    || window.contains::<RockCityView>()
                    || window.contains::<WorldAnchor>(),
                "{:?} shows over Rock City",
                window.id()
            );
        }
        assert!(!library_label_takes_clicks(&mut app));

        tap(&mut app, KeyCode::F1);
        assert_all_hidden(&windows(&mut app));
        tap(&mut app, KeyCode::F1);
        assert_eq!(windows(&mut app), in_preview);

        tap(&mut app, KeyCode::F3);
        let live_hint_again = window_reading(&mut app, LIVE_TO_BATTLE);
        let mut after = windows(&mut app);
        assert_eq!(before.remove(&live_hint), after.remove(&live_hint_again));
        assert_eq!(after, before);
        assert!(library_label_takes_clicks(&mut app));
    }

    #[test]
    fn escape_over_the_f3_preview_opens_pause_and_closes_no_panel() {
        let scratch = Scratch::new("ui-toggle-f3-escape");
        let mut app = live_playtest_home(&scratch);
        let panel = open_panel(&mut app);
        tap(&mut app, KeyCode::F3);

        tap(&mut app, KeyCode::Escape);
        assert!(windows(&mut app).contains_key(&panel));
        assert_eq!(current_phase(&app), MatchPhase::PauseMenu);
    }

    fn set_phase(app: &mut App, phase: MatchPhase) {
        app.world_mut()
            .resource_mut::<NextState<MatchPhase>>()
            .set(phase);
        app.update();
        assert_eq!(current_phase(app), phase);
    }

    fn current_phase(app: &App) -> MatchPhase {
        *app.world().resource::<State<MatchPhase>>().get()
    }

    fn assert_f1_does_nothing(app: &mut App, modal: &str) {
        let before = windows(app);
        tap(app, KeyCode::F1);
        assert_eq!(windows(app), before, "{modal}");
        assert_eq!(
            *app.world().resource::<HomeWindows>(),
            HomeWindows::Shown,
            "{modal}"
        );
    }

    #[test]
    fn f1_does_nothing_while_a_modal_is_open() {
        let scratch = Scratch::new("ui-toggle-modals");
        let mut app = rock_city(&scratch);

        set_phase(&mut app, MatchPhase::PauseMenu);
        assert_f1_does_nothing(&mut app, "Pause");
        tap(&mut app, KeyCode::ArrowUp);
        tap(&mut app, KeyCode::Enter);
        let world = app.world_mut();
        assert_eq!(
            world
                .query::<&gt_settings::PauseMenu>()
                .single(world)
                .unwrap()
                .page(),
            gt_settings::PausePage::ConfirmQuit
        );
        assert_f1_does_nothing(&mut app, "the quit confirmation");
        set_phase(&mut app, MatchPhase::Running);

        let dialog = app.world_mut().spawn(Dialog::default()).id();
        assert_f1_does_nothing(&mut app, "a dialog");
        app.world_mut().despawn(dialog);

        app.world_mut().write_message(OpenSettings);
        app.update();
        assert!(app.world().contains_resource::<SettingsOpen>());
        assert_f1_does_nothing(&mut app, "Settings");
    }

    /// The Home clock after `act` on the open Library and tree wall, and 200 running frames.
    fn clock_after(test: &str, act: impl FnOnce(&mut App)) -> (HomeTick, u64) {
        let scratch = Scratch::new(&format!("ui-toggle-clock-{test}"));
        // The runs that are compared must start from the same Age.
        let mut app = launch_app_with(&scratch, &["--rock-city", "--age-seed", "7"], |_| {});
        app.update();
        app.world_mut().trigger(OpenLibrary { card: None });
        app.world_mut().resource_mut::<TreeWallOpen>().0 = true;
        app.update();
        let start = app.world().resource::<HomeGame>().sim.tick();
        act(&mut app);
        for _ in 0..200 {
            app.update();
        }
        let sim = &app.world().resource::<HomeGame>().sim;
        assert!(sim.tick() > start);
        (sim.tick(), sim.state_hash())
    }

    #[test]
    fn the_home_clock_runs_the_same_with_the_windows_hidden() {
        let unbound_key = KeyCode::F10;
        assert_eq!(
            clock_after("f1", |app| tap(app, KeyCode::F1)),
            clock_after("unbound", |app| tap(app, unbound_key))
        );
    }

    #[test]
    fn the_home_clock_runs_the_same_with_windows_minimized_hidden_and_brought_back() {
        let touched = clock_after("window-buttons", |app| {
            minimize(app, "library");
            hide(app, "tree_wall");
            press_the_chip_of(app, "tree_wall");
            minimize(app, "tree_wall");
            hide(app, "library");
        });
        let untouched = clock_after("no-window-buttons", |app| {
            for _ in 0..5 {
                app.update();
            }
        });
        assert_eq!(touched, untouched);
    }

    #[test]
    fn a_panel_opened_while_hidden_waits_for_f1() {
        let scratch = Scratch::new("ui-toggle-opened-hidden");
        let mut app = rock_city(&scratch);
        tap(&mut app, KeyCode::F1);
        let before = windows(&mut app);

        // The Home overview spawns in PostUpdate, the latest a window can open.
        tap(&mut app, KeyCode::F7);
        let hidden = windows(&mut app);
        assert_all_hidden(&hidden);
        let opened: Vec<Entity> = hidden
            .into_keys()
            .filter(|window| !before.contains_key(window))
            .collect();
        let [overview] = opened[..] else {
            panic!("expected the Home overview alone, got {opened:?}");
        };

        tap(&mut app, KeyCode::F1);
        assert_eq!(windows(&mut app)[&overview], Visibility::Inherited);
    }

    #[test]
    fn a_window_that_shows_itself_while_hidden_waits_for_f1() {
        let scratch = Scratch::new("ui-toggle-shows-itself");
        let mut app = rock_city(&scratch);
        let window = app
            .world_mut()
            .spawn((HomeScene, Node::default(), Visibility::Hidden))
            .id();
        tap(&mut app, KeyCode::F1);

        app.world_mut()
            .entity_mut(window)
            .insert(Visibility::Inherited);
        app.update();
        assert_eq!(windows(&mut app)[&window], Visibility::Hidden);

        tap(&mut app, KeyCode::F1);
        assert_eq!(windows(&mut app)[&window], Visibility::Inherited);
    }

    fn open_panel(app: &mut App) -> Entity {
        app.world_mut()
            .spawn((HomeScene, Node::default(), ClosesOnEscape))
            .observe(despawn_on_escape)
            .id()
    }

    #[test]
    fn escape_over_hidden_windows_opens_pause_and_closes_no_panel() {
        let scratch = Scratch::new("ui-toggle-escape-hidden");
        let mut app = rock_city(&scratch);
        let panel = open_panel(&mut app);
        tap(&mut app, KeyCode::F1);

        tap(&mut app, KeyCode::Escape);
        assert!(windows(&mut app).contains_key(&panel));
        assert_eq!(current_phase(&app), MatchPhase::PauseMenu);

        set_phase(&mut app, MatchPhase::Running);
        tap(&mut app, KeyCode::F1);
        tap(&mut app, KeyCode::Escape);
        assert!(!windows(&mut app).contains_key(&panel));
        assert_eq!(current_phase(&app), MatchPhase::Running);
    }

    #[test]
    fn escape_still_closes_the_newest_panel_first_after_showing_again() {
        let scratch = Scratch::new("ui-toggle-escape");
        let mut app = rock_city(&scratch);
        let [older, newer] = [(); 2].map(|()| open_panel(&mut app));
        tap(&mut app, KeyCode::F1);
        tap(&mut app, KeyCode::F1);

        tap(&mut app, KeyCode::Escape);
        let open = windows(&mut app);
        assert!(open.contains_key(&older) && !open.contains_key(&newer));
        tap(&mut app, KeyCode::Escape);
        assert!(!windows(&mut app).contains_key(&older));
    }
}
