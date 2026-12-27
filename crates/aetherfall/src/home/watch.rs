//! The Watch Stair view (R24, R31): holding V frames the Fallow, and letting go returns the
//! Table's view and bounds. Home's looks land on the Table's orbit here.

use bevy::prelude::*;
use gt_camera::{Orbit, OrbitCamera, OrbitCameraSystems};
use gt_settings::Actions;

use super::{HomeSystems, driver::HomeLook, hud::FlyQueue, layout::TableLayout};
#[cfg(test)]
use super::{layout::Place, pick::place_at};
use crate::{Action, AppState, camera::CameraBounds, driver::LookAt};

/// The orbit's focus and distance from before V, while V is held.
#[derive(Resource, Default)]
pub struct WatchView {
    pub saved: Option<([f32; 3], f32)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WatchCamera {
    pub focus_bounds: [[f32; 2]; 2],
    pub focus: [f32; 3],
    pub distance_m: f32,
}

/// Apply the bounds before sending the look. On entry, also clear the fly queue.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WatchTransition {
    Enter(WatchCamera),
    Return(WatchCamera),
}

// The live Table click is input.rs's, which does not ask the Watch Stair yet; this rule stays
// staged for it, compiled for test evidence.
#[cfg(test)]
#[derive(Debug, PartialEq, Eq)]
pub enum PlaceClick {
    Ignored,
    Select(Option<Place>),
}

impl WatchView {
    /// Reconcile the held V key with the camera. The caller supplies the configured
    /// Fallow view when available. Pause, replay and cards leave this view operable.
    pub fn update(
        &mut self,
        held: bool,
        table: &TableLayout,
        orbit: &Orbit,
        fallow: Option<WatchCamera>,
    ) -> Option<WatchTransition> {
        if !held {
            return self.restore(table);
        }
        if self.saved.is_some() {
            return None;
        }
        let fallow = fallow?;
        self.saved = Some((orbit.focus, orbit.distance));
        Some(WatchTransition::Enter(fallow))
    }

    /// Release V or leave Home, even if the Fallow view is no longer available.
    pub fn restore(&mut self, table: &TableLayout) -> Option<WatchTransition> {
        let (focus, distance_m) = self.saved.take()?;
        Some(WatchTransition::Return(WatchCamera {
            focus_bounds: table.camera.focus_corners(),
            focus,
            distance_m,
        }))
    }

    /// Resolve a primary world click from its projected Table point. The caller
    /// supplies the world input gate. An allowed miss clears the selection.
    #[cfg(test)]
    pub fn click_place(
        &self,
        table: &TableLayout,
        point: Option<(f32, f32)>,
        blocked: bool,
    ) -> PlaceClick {
        if blocked || self.saved.is_some() {
            return PlaceClick::Ignored;
        }
        PlaceClick::Select(point.and_then(|point| place_at(table, point)))
    }
}

/// Mounts V on the Table camera, and lands Home's looks on the Table's orbit. V is a view, not a
/// `HomeAction`: it works while the clock is paused, while replaying and with a card open, so it
/// runs ahead of `HomeSystems::Input`, which the driver turns off during a replay.
pub(crate) fn add_watch(app: &mut App) {
    app.init_resource::<WatchView>()
        .add_message::<LookAt>()
        .add_systems(
            Update,
            hold_watch_stair
                .run_if(super::on_foot::city_input)
                .before(HomeSystems::Input)
                .run_if(in_state(AppState::Home))
                .run_if(resource_exists::<CameraBounds>),
        )
        .add_systems(
            OnExit(AppState::Home),
            leave_watch_stair.run_if(resource_exists::<CameraBounds>),
        )
        .add_systems(
            PostUpdate,
            land_looks
                .run_if(not(super::on_foot::walking))
                .before(OrbitCameraSystems)
                .run_if(in_state(AppState::Home)),
        );
}

/// The Fallow from the Watch Stair: `fallow.spot_m` at `fallow.view_distance_m`, inside the
/// widened `camera.watch_bounds_m`.
fn fallow_view(table: &TableLayout) -> WatchCamera {
    let [x_m, south_m] = table.fallow.spot_m.map(|metres| metres as f32);
    WatchCamera {
        focus_bounds: watch_bounds(table).corners(),
        focus: [x_m, table.root_height_m(), south_m],
        distance_m: table.fallow.view_distance_m as f32,
    }
}

/// The Table's bounds widened to take in the Fallow, with the Table's focus altitude.
fn watch_bounds(table: &TableLayout) -> CameraBounds {
    bounds_at(watch_corners(table), table)
}

fn watch_corners(table: &TableLayout) -> [[f32; 2]; 2] {
    table
        .camera
        .watch_bounds_m
        .map(|corner| corner.map(|metres| metres as f32))
}

/// `corners` with the Table's focus altitude, as `CameraBounds::table` holds it.
fn bounds_at(
    [[min_x_m, min_y_m], [max_x_m, max_y_m]]: [[f32; 2]; 2],
    table: &TableLayout,
) -> CameraBounds {
    CameraBounds {
        min_x_m,
        max_x_m,
        min_y_m,
        max_y_m,
        focus_alt_m: CameraBounds::table(table).focus_alt_m,
    }
}

fn look_at(view: WatchCamera) -> LookAt {
    LookAt {
        x_m: view.focus[0],
        y_m: view.focus[2],
        distance_m: view.distance_m,
    }
}

/// Pressing V saves the view, widens the bounds, drops any queued fly-to and looks at the Fallow;
/// letting go restores the Table's bounds first, then looks back at the saved view.
fn hold_watch_stair(
    actions: Res<Actions<Action>>,
    look: Res<HomeLook>,
    cameras: Query<&OrbitCamera>,
    mut watch: ResMut<WatchView>,
    mut bounds: ResMut<CameraBounds>,
    fly_queue: Option<ResMut<FlyQueue>>,
    mut looks: MessageWriter<LookAt>,
) {
    let Ok(camera) = cameras.single() else {
        return;
    };
    let table = &look.table;
    let held = actions.pressed(Action::WatchStair);
    let view = match watch.update(held, table, &camera.0, Some(fallow_view(table))) {
        Some(WatchTransition::Enter(view)) => {
            if let Some(mut queue) = fly_queue {
                queue.stops.clear();
            }
            info!("Home watch stair on");
            view
        }
        Some(WatchTransition::Return(view)) => {
            info!("Home watch stair off");
            view
        }
        None => return,
    };
    *bounds = bounds_at(view.focus_bounds, table);
    looks.write(look_at(view));
}

/// Leaving Home with V held restores the Table's bounds. The Table camera leaves with the scene,
/// so no look follows: a stray look would move the next scene's camera.
fn leave_watch_stair(
    look: Res<HomeLook>,
    mut watch: ResMut<WatchView>,
    mut bounds: ResMut<CameraBounds>,
) {
    if let Some(WatchTransition::Return(view)) = watch.restore(&look.table) {
        *bounds = bounds_at(view.focus_bounds, &look.table);
        info!("Home watch stair off");
    }
}

/// Moves the Table's orbit to the last look of the frame: the Watch Stair's and every fly-to's.
/// A look is a cut, so the focus lands on the ground there at once. The camera's `lock_view` then
/// holds it inside the bounds.
fn land_looks(
    home: Res<HomeLook>,
    mut looks: MessageReader<LookAt>,
    mut cameras: Query<&mut OrbitCamera>,
) {
    let Some(look) = looks.read().last() else {
        return;
    };
    let ground_m = home.table.ground_height_m([look.x_m, look.y_m]);
    for mut camera in &mut cameras {
        camera.0.focus = [look.x_m, ground_m, look.y_m];
        camera.0.distance = look.distance_m;
    }
}

#[cfg(test)]
mod tests {
    use af_home::{
        command::Prompt,
        sim::HomeSim,
        testkit::{Staged, act_nothing, home, staged},
    };
    use bevy::{
        ecs::message::{MessageCursor, Messages},
        input::ButtonState,
    };

    use super::*;
    use crate::{
        home::{
            driver::HomeReplay,
            home_app_mounting,
            hud::{FLY_HOLD_MS, add_hud},
            layout::{builtin_table, table_orbit},
        },
        tests::key,
    };

    const FALLOW: WatchCamera = WatchCamera {
        focus_bounds: [[-600.0, -400.0], [1_200.0, 400.0]],
        focus: [1_200.0, 1_600.0, -250.0],
        distance_m: 1_100.0,
    };

    #[test]
    fn holding_v_requests_one_fallow_look_and_releasing_restores_the_table_view() {
        let table = builtin_table();
        let mut orbit = table_orbit(&table);
        orbit.focus = [82.0, 1_600.0, -56.0];
        orbit.distance = 500.0;
        let mut watch = WatchView::default();

        assert_eq!(
            watch.update(true, &table, &orbit, Some(FALLOW)),
            Some(WatchTransition::Enter(FALLOW))
        );

        let table_camera = WatchCamera {
            focus_bounds: table.camera.focus_corners(),
            focus: orbit.focus,
            distance_m: orbit.distance,
        };
        orbit.focus = FALLOW.focus;
        orbit.distance = FALLOW.distance_m;
        orbit.focus_bounds = Some(FALLOW.focus_bounds);
        assert_eq!(watch.update(true, &table, &orbit, Some(FALLOW)), None);
        assert_eq!(
            watch.update(false, &table, &orbit, None),
            Some(WatchTransition::Return(table_camera))
        );
        assert_eq!(watch.saved, None);
        assert_eq!(watch.update(false, &table, &orbit, None), None);
    }

    #[test]
    fn leaving_home_restores_the_table_bounds_with_v_held() {
        let table = builtin_table();
        let orbit = table_orbit(&table);
        let mut watch = WatchView::default();

        assert_eq!(
            watch.update(true, &table, &orbit, Some(FALLOW)),
            Some(WatchTransition::Enter(FALLOW))
        );
        assert_eq!(
            watch.restore(&table),
            Some(WatchTransition::Return(WatchCamera {
                focus_bounds: table.camera.focus_corners(),
                focus: orbit.focus,
                distance_m: orbit.distance,
            }))
        );
        assert_eq!(watch.restore(&table), None);
    }

    #[test]
    fn v_without_fallow_framing_keeps_the_table_view() {
        let table = builtin_table();
        let orbit = table_orbit(&table);
        let mut watch = WatchView::default();

        assert_eq!(watch.update(true, &table, &orbit, None), None);
        assert_eq!(watch.saved, None);
        assert_eq!(watch.update(false, &table, &orbit, None), None);
    }

    #[test]
    fn place_clicks_only_select_and_empty_ground_clears_the_selection() {
        let table = builtin_table();
        let watch = WatchView::default();

        for place in [Place::WatchStair, Place::WeighHouse, Place::Cradle] {
            let [x, y] = table.place_box(place).centre_m.map(|m| m as f32);
            assert_eq!(
                watch.click_place(&table, Some((x, y)), false),
                PlaceClick::Select(Some(place))
            );
        }
        assert_eq!(
            watch.click_place(&table, Some((0.0, 0.0)), false),
            PlaceClick::Select(None)
        );
        assert_eq!(
            watch.click_place(&table, None, false),
            PlaceClick::Select(None)
        );
        assert_eq!(watch.saved, None);
    }

    #[test]
    fn blocked_clicks_leave_selection_alone_without_disabling_v() {
        let table = builtin_table();
        let orbit = table_orbit(&table);
        let mut watch = WatchView::default();
        let [x, y] = table
            .place_box(Place::WatchStair)
            .centre_m
            .map(|m| m as f32);
        let point = Some((x, y));

        assert_eq!(watch.click_place(&table, point, true), PlaceClick::Ignored);
        assert!(matches!(
            watch.update(true, &table, &orbit, Some(FALLOW)),
            Some(WatchTransition::Enter(_))
        ));
        assert_eq!(watch.click_place(&table, point, false), PlaceClick::Ignored);
        assert!(matches!(
            watch.update(false, &table, &orbit, Some(FALLOW)),
            Some(WatchTransition::Return(_))
        ));
        assert_eq!(watch.click_place(&table, point, true), PlaceClick::Ignored);
        assert_eq!(
            watch.click_place(&table, point, false),
            PlaceClick::Select(Some(Place::WatchStair))
        );
    }

    /// Home standing at `sim` with the HUD and V mounted as the plugin mounts them, and a Table
    /// camera at its opening view.
    fn watch_app(sim: HomeSim) -> App {
        let mut app = home_app_mounting(sim, |app| {
            add_hud(app);
            add_watch(app);
            // camera::add_camera owns the bounds; the Watch Stair swaps them.
            app.insert_resource(CameraBounds::table(&builtin_table()));
        });
        app.world_mut()
            .spawn(OrbitCamera(table_orbit(&builtin_table())));
        app.update();
        app
    }

    fn orbit(app: &mut App) -> Orbit {
        let world = app.world_mut();
        world.query::<&OrbitCamera>().single(world).unwrap().0
    }

    fn bounds(app: &App) -> CameraBounds {
        *app.world().resource::<CameraBounds>()
    }

    fn v(app: &mut App, state: ButtonState) {
        key(app, KeyCode::KeyV, state);
        app.update();
    }

    fn new_cursor(app: &App) -> MessageCursor<LookAt> {
        app.world()
            .resource::<Messages<LookAt>>()
            .get_cursor_current()
    }

    /// The looks sent since `cursor`, as focus east, focus south and distance.
    fn looks_since(app: &App, mut cursor: MessageCursor<LookAt>) -> Vec<[f32; 3]> {
        cursor
            .read(app.world().resource::<Messages<LookAt>>())
            .map(|look| [look.x_m, look.y_m, look.distance_m])
            .collect()
    }

    #[test]
    fn holding_v_frames_the_fallow_and_widens_the_bounds() {
        let table = builtin_table();
        let mut app = watch_app(staged(Staged::ShelfDayEight));
        let cursor = new_cursor(&app);

        v(&mut app, ButtonState::Pressed);

        assert_eq!(bounds(&app), watch_bounds(&table));
        let [x_m, y_m] = table.fallow.spot_m.map(|metres| metres as f32);
        let distance_m = table.fallow.view_distance_m as f32;
        assert_eq!(looks_since(&app, cursor), [[x_m, y_m, distance_m]]);
        let framed = orbit(&mut app);
        assert_eq!((framed.focus[0], framed.focus[2]), (x_m, y_m));
        assert_eq!(framed.distance, distance_m);
        assert!(app.world().resource::<WatchView>().saved.is_some());
    }

    #[test]
    fn releasing_v_restores_the_table_view_and_bounds_in_any_state() {
        // Review Focus 5: the clock paused, a blocking prompt open, a fly-to pending, and a
        // replay running (R31), which turns off HomeSystems::Input.
        let paused = watch_app(staged(Staged::ShelfDayEight));
        let mut start_card = home();
        act_nothing(&mut start_card);
        assert!(start_card.ledger().prompts.contains(&Prompt::StartCard));
        let with_card = watch_app(start_card);
        let mut flying = watch_app(staged(Staged::ShelfDayEight));
        {
            let mut queue = flying.world_mut().resource_mut::<FlyQueue>();
            queue.stops.push_back(Place::WeighHouse);
            queue.next_in_ms = FLY_HOLD_MS;
        }
        let mut replaying = watch_app(staged(Staged::ShelfDayEight));
        replaying.insert_resource(HomeReplay { until: None });
        let table = CameraBounds::table(&builtin_table());

        for mut app in [paused, with_card, flying, replaying] {
            let before = orbit(&mut app);
            let cursor = new_cursor(&app);
            v(&mut app, ButtonState::Pressed);
            assert!(app.world().resource::<FlyQueue>().stops.is_empty());
            v(&mut app, ButtonState::Released);

            assert_eq!(bounds(&app), table);
            let looks = looks_since(&app, cursor);
            assert_eq!(looks.len(), 2, "one look out and one back: {looks:?}");
            assert_eq!(
                looks[1],
                [before.focus[0], before.focus[2], before.distance]
            );
            let after = orbit(&mut app);
            assert_eq!(
                (after.focus, after.distance),
                (before.focus, before.distance)
            );
            assert_eq!(app.world().resource::<WatchView>().saved, None);
        }
    }

    #[test]
    fn leaving_home_with_v_held_restores_the_bounds() {
        let table = builtin_table();
        let mut app = watch_app(staged(Staged::ShelfDayEight));
        v(&mut app, ButtonState::Pressed);
        assert_eq!(bounds(&app), watch_bounds(&table));

        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Match);
        app.update();

        assert_ne!(bounds(&app), watch_bounds(&table));
        assert_eq!(bounds(&app), CameraBounds::table(&table));
        assert_eq!(app.world().resource::<WatchView>().saved, None);
    }
}
