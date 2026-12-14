//! Home's speed controls, the start card's Enter key, and the Table's left clicks and drags:
//! a click opens the Tender card or selects a place, a click on the tree-wall board opens or
//! closes its panel, a drag selects Bench halls, S stops them.

use af_home::{command::Prompt, sim::HomeSim};
use bevy::{prelude::*, ui::UiScale, window::PrimaryWindow};
use gt_hud::{WorldInput, keys_on_world};
use gt_settings::{Actions, settings_closed};

use crate::{Action, AppState, pause::pause_closed, ui_theme::UiTheme};

use super::{
    HomeScene,
    cards::OpenTenderCard,
    driver::{HomeGame, HomeLook, HomeReplay, HomeSpeed, HomeSystems},
    hud::enter_begins,
    layout::{Place, TableLayout},
    pick::{HomeSelection, is_click, place_at, table_point},
    scene::{on_the_case_at_the_hall, show_selected_halls},
    tree_wall::TreeWallOpen,
};

#[derive(Resource)]
struct PreviousSpeed(HomeSpeed);

/// A left press that began on the world (`WorldInput::pointer`), followed to its release
/// wherever that is. A press on a UI layer starts no gesture.
#[derive(Resource, Default)]
struct LeftGesture {
    press: Option<Vec2>,
    cursor: Option<Vec2>,
    released: bool,
    opened_the_tender_card: bool,
}

impl LeftGesture {
    /// The press and release points of a gesture that ended this frame.
    fn finished(&self) -> Option<(Vec2, Vec2)> {
        if !self.released {
            return None;
        }
        Some((self.press?, self.cursor?))
    }

    /// The release point of a click (a gesture within the click radius) that ended this frame.
    fn finished_click(&self) -> Option<Vec2> {
        self.finished()
            .filter(|&(press, release)| is_click(press.into(), release.into()))
            .map(|(_, release)| release)
    }

    /// The screen rectangle of a held drag past the click radius.
    fn drag_rect(&self) -> Option<Rect> {
        let (press, cursor) = (self.press?, self.cursor?);
        (!self.released && !is_click(press.into(), cursor.into()))
            .then(|| Rect::from_corners(press, cursor))
    }
}

/// The Table's drag box, styled as the battle's selection box.
#[derive(Component)]
struct DragBox;

/// Registers the speed keys, the Table's left gestures and S to stop. One left gesture serves
/// both clicks: a click that opens the Tender card does not also change the selection. The
/// gesture and S read `WorldInput` themselves, so a drag that began on the world still ends
/// when it is released over a panel.
pub(crate) fn add_input(app: &mut App) {
    app.insert_resource(PreviousSpeed(HomeSpeed::One))
        .init_resource::<HomeSelection>()
        .init_resource::<LeftGesture>()
        .init_resource::<TreeWallOpen>()
        .add_systems(OnEnter(AppState::Home), spawn_drag_box)
        .add_systems(
            Update,
            read_home_keys
                .in_set(HomeSystems::Input)
                .run_if(keys_on_world())
                .run_if(pause_closed)
                .run_if(settings_closed()),
        )
        .add_systems(
            Update,
            (
                follow_left_button,
                open_tender_card_on_click,
                toggle_tree_wall_on_click,
                select_on_release,
            )
                .chain()
                .in_set(HomeSystems::Input)
                .run_if(pause_closed)
                .run_if(settings_closed()),
        )
        .add_systems(
            Update,
            stop_selected_benches
                .in_set(HomeSystems::Input)
                .run_if(pause_closed)
                .run_if(settings_closed()),
        )
        .add_systems(Update, show_selected_halls.in_set(HomeSystems::Sync))
        .add_systems(
            PostUpdate,
            draw_drag_box
                .before(bevy::ui::UiSystems::Layout)
                .run_if(in_state(AppState::Home)),
        );
}

/// Enter presses the start card's Begin, the default button of the topmost card (HA 3.26 Keys).
pub(crate) fn add_begin_key(app: &mut App) {
    app.add_systems(
        Update,
        press_begin_on_enter
            .in_set(HomeSystems::Input)
            .run_if(keys_on_world())
            .run_if(pause_closed)
            .run_if(settings_closed()),
    );
}

fn press_begin_on_enter(keys: Res<ButtonInput<KeyCode>>, mut game: ResMut<HomeGame>) {
    let game = &mut *game;
    enter_begins(&keys, &game.sim.ledger().prompts, &mut game.outbox);
}

fn read_home_keys(
    actions: Res<Actions<Action>>,
    mut game: ResMut<HomeGame>,
    mut previous: ResMut<PreviousSpeed>,
) {
    if actions.just_pressed(Action::Pause) {
        return;
    }
    if actions.just_pressed(Action::HomePause) {
        toggle_pause(&mut game, &mut previous);
    } else if actions.just_pressed(Action::HomeSlower) {
        set_speed(&mut game, &mut previous, HomeSpeed::One);
    } else if actions.just_pressed(Action::HomeFaster) {
        if let Some(line) = fast_speed_lock_line(&game.sim) {
            info!("{line}");
        } else {
            set_speed(&mut game, &mut previous, HomeSpeed::Three);
        }
    }
}

pub(super) fn fast_speed_lock_line(sim: &HomeSim) -> Option<String> {
    (!sim.fast_allowed()).then(|| {
        format!(
            "Home speed: 3x is locked until day {}",
            sim.data().clock.fast_from_day
        )
    })
}

fn toggle_pause(game: &mut HomeGame, previous: &mut PreviousSpeed) {
    if game.speed == HomeSpeed::Paused {
        game.speed = previous.0;
    } else {
        previous.0 = game.speed;
        game.speed = HomeSpeed::Paused;
    }
    log_speed(game.speed);
}

fn set_speed(game: &mut HomeGame, previous: &mut PreviousSpeed, speed: HomeSpeed) {
    game.speed = speed;
    previous.0 = speed;
    log_speed(speed);
}

fn log_speed(speed: HomeSpeed) {
    match speed {
        HomeSpeed::Paused => info!("Home speed: paused"),
        HomeSpeed::One => info!("Home speed: 1x"),
        HomeSpeed::Three => info!("Home speed: 3x"),
    }
}

/// Follows the left button: a press on the world starts a gesture, the cursor moves it, and
/// the release finishes it for this frame's click and selection systems.
fn follow_left_button(
    mouse: Res<ButtonInput<MouseButton>>,
    world: Res<WorldInput>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut gesture: ResMut<LeftGesture>,
) {
    let cursor = windows.single().ok().and_then(Window::cursor_position);
    if mouse.just_pressed(MouseButton::Left) {
        *gesture = LeftGesture {
            press: cursor.filter(|_| world.pointer),
            cursor,
            ..default()
        };
    } else if !mouse.pressed(MouseButton::Left) && !mouse.just_released(MouseButton::Left) {
        *gesture = LeftGesture::default();
        return;
    }
    // A release outside the window keeps the last cursor position.
    if cursor.is_some() {
        gesture.cursor = cursor;
    }
    gesture.released = gesture.press.is_some() && mouse.just_released(MouseButton::Left);
}

/// A left click on the Vault, or on the sealed case at Bench 1's hall, opens the Tender card while
/// its prompt is open (M12 Task 9). That click is then spent: it does not change the selection.
fn open_tender_card_on_click(
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    look: Res<HomeLook>,
    game: Res<HomeGame>,
    mut gesture: ResMut<LeftGesture>,
    mut opens: MessageWriter<OpenTenderCard>,
) {
    let Some(click) = gesture.finished_click() else {
        return;
    };
    let point = cameras
        .single()
        .ok()
        .and_then(|(camera, eye)| table_point_under(camera, eye, click, &look.table));
    let prompts = &game.sim.ledger().prompts;
    if point.is_some_and(|point| opens_the_tender_card(&look.table, point, prompts)) {
        opens.write(OpenTenderCard);
        gesture.opened_the_tender_card = true;
    }
}

/// A left click on the tree-wall board opens its panel, and a second click closes it (M10 Task
/// 11). A click spent on the Tender card does neither.
fn toggle_tree_wall_on_click(
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    look: Res<HomeLook>,
    gesture: Res<LeftGesture>,
    mut open: ResMut<TreeWallOpen>,
) {
    let Some(click) = gesture.finished_click() else {
        return;
    };
    if gesture.opened_the_tender_card {
        return;
    }
    let Ok((camera, eye)) = cameras.single() else {
        return;
    };
    if place_under(camera, eye, click, &look.table) == Some(Place::TreeWall) {
        open.0 = !open.0;
    }
}

/// A finished click selects the place under it; a finished drag selects the Bench halls in its
/// box (V2 L1336, L1342). Without a home camera nothing is under the pointer.
fn select_on_release(
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    look: Res<HomeLook>,
    gesture: Res<LeftGesture>,
    replay: Option<Res<HomeReplay>>,
    mut selection: ResMut<HomeSelection>,
) {
    let Some((press, release)) = gesture.finished() else {
        return;
    };
    let view = cameras.single().ok();
    selection.select_gesture(
        &look.table,
        press.into(),
        release.into(),
        replay.is_some(),
        gesture.opened_the_tender_card,
        |point| {
            view.and_then(|(camera, eye)| table_point_under(camera, eye, point.into(), &look.table))
        },
    );
}

/// S (the battle's Stop binding) stops each selected Bench, Bench 1 first.
fn stop_selected_benches(
    actions: Res<Actions<Action>>,
    world: Res<WorldInput>,
    replay: Option<Res<HomeReplay>>,
    selection: Res<HomeSelection>,
    mut game: ResMut<HomeGame>,
) {
    if actions.just_pressed(Action::Stop) {
        let stops = selection.stop_actions(replay.is_some(), !world.keys);
        game.outbox.extend(stops);
    }
}

/// The place under a screen point: the one path from the screen to a Table place.
pub fn place_under(
    camera: &Camera,
    camera_tf: &GlobalTransform,
    cursor: Vec2,
    layout: &TableLayout,
) -> Option<Place> {
    table_point_under(camera, camera_tf, cursor, layout).and_then(|point| place_at(layout, point))
}

/// The Table point (east, south) on the deck top under a screen point.
fn table_point_under(
    camera: &Camera,
    camera_tf: &GlobalTransform,
    cursor: Vec2,
    layout: &TableLayout,
) -> Option<(f32, f32)> {
    let ray = camera.viewport_to_world(camera_tf, cursor).ok()?;
    let deck_top = layout.deck.top_alt_m as f32;
    table_point(ray.origin.to_array(), ray.direction.to_array(), deck_top)
}

fn spawn_drag_box(mut commands: Commands) {
    // The battle's selection box style (crate::input::spawn_selection_box).
    commands.spawn((
        DragBox,
        HomeScene,
        Node {
            position_type: PositionType::Absolute,
            display: Display::None,
            ..default()
        },
        BorderColor::all(UiTheme::ACCENT),
        BackgroundColor(UiTheme::ACCENT.with_alpha(0.12)),
        GlobalZIndex(-1),
        Pickable::IGNORE,
    ));
}

fn draw_drag_box(
    gesture: Res<LeftGesture>,
    scale: Option<Res<UiScale>>,
    mut node: Single<&mut Node, With<DragBox>>,
) {
    let Some(rect) = gesture.drag_rect() else {
        if node.display != Display::None {
            node.display = Display::None;
        }
        return;
    };
    let scale = scale.as_deref().map_or(1.0, |scale| scale.0);
    let min = rect.min / scale;
    let size = rect.size() / scale;
    node.display = Display::Flex;
    node.left = Val::Px(min.x);
    node.top = Val::Px(min.y);
    node.width = Val::Px(size.x);
    node.height = Val::Px(size.y);
    node.border = UiRect::all(Val::Px(1.0 / scale));
}

/// Whether a click at the Table point (east, south) opens the Tender card.
fn opens_the_tender_card(table: &TableLayout, point: (f32, f32), prompts: &[Prompt]) -> bool {
    prompts.contains(&Prompt::Tender)
        && (place_at(table, point) == Some(Place::Vault) || on_the_case_at_the_hall(table, point))
}

/// Gives the test app a 1280 x 720 primary window and the home camera a viewport, which the
/// headless harness never computes (no `camera_system`, no render target). Call it after the
/// last update that can move the camera. Returns the window entity.
#[cfg(test)]
pub(crate) fn test_view(app: &mut App) -> Entity {
    use bevy::{
        camera::{CameraProjection, ComputedCameraValues, RenderTargetInfo},
        window::WindowResolution,
    };

    const SIZE: UVec2 = UVec2::new(1_280, 720);
    let world = app.world_mut();
    let existing = world
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .iter(world)
        .next();
    let window = existing.unwrap_or_else(|| {
        world
            .spawn((
                Window {
                    resolution: WindowResolution::new(SIZE.x, SIZE.y)
                        .with_scale_factor_override(1.0),
                    ..default()
                },
                PrimaryWindow,
            ))
            .id()
    });
    let mut cameras = world.query_filtered::<
        (&mut Camera, &Projection, &Transform, &mut GlobalTransform),
        (With<Camera3d>, With<HomeScene>),
    >();
    let (mut camera, projection, transform, mut eye) =
        cameras.single_mut(world).expect("one home camera");
    let Projection::Perspective(projection) = projection else {
        panic!("expected the home camera's perspective projection");
    };
    let mut projection = projection.clone();
    projection.update(SIZE.x as f32, SIZE.y as f32);
    *eye = GlobalTransform::from(*transform);
    camera.computed = ComputedCameraValues {
        clip_from_view: projection.get_clip_from_view(),
        target_info: Some(RenderTargetInfo {
            physical_size: SIZE,
            scale_factor: 1.0,
        }),
        ..default()
    };
    window
}

#[cfg(test)]
mod tests {
    use af_home::{command::HomeAction, ids::BenchId};
    use bevy::input::{ButtonState, mouse::MouseMotion};

    use super::*;
    use crate::{
        home::{
            covenant_scene::say_homes::staged_save,
            home_app_with,
            layout::builtin_table,
            live_home_app,
            scene::{CaseSpot, HallView, PLACE_GREY, SELECTED_HALL, case_point},
        },
        tests::{Scratch, key, launch_app_with, mouse, tap},
    };

    /// Home loaded from the staged save `name` at 1x, with the speed keys read.
    fn speed_app(name: &str) -> App {
        let mut app = home_app_with(staged_save(name));
        // `open_tender_card_on_click` writes it; `add_cards` registers it in the game.
        app.add_message::<OpenTenderCard>();
        add_input(&mut app);
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;
        app.update();
        app
    }

    fn speed(app: &App) -> HomeSpeed {
        app.world().resource::<HomeGame>().speed
    }

    /// M9's `=` rule is unchanged: refused until `fast_allowed()`, which the Say makes true (R10).
    #[test]
    fn three_x_is_refused_on_day_15_and_accepted_after_the_say() {
        let mut gate = speed_app("gate_planet");
        assert_eq!(gate.world().resource::<HomeGame>().sim.ledger().day, 15);
        tap(&mut gate, KeyCode::Equal);
        assert_eq!(speed(&gate), HomeSpeed::One);

        let mut said = speed_app("say_people_win");
        said.world_mut()
            .resource_mut::<HomeGame>()
            .outbox
            .push(HomeAction::Dismiss(Prompt::Say));
        said.update();
        assert!(said.world().resource::<HomeGame>().sim.fast_allowed());
        tap(&mut said, KeyCode::Equal);
        assert_eq!(speed(&said), HomeSpeed::Three);
    }

    const LONG_COUNT_LOG: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../af_home/tests/fixtures/long_count_day10.log"
    );
    // How far past a hall's centre a drag corner lies, in metres east and south.
    const DRAG_MARGIN_M: i32 = 20;

    /// A live `--home --new` app after one more update, with its test view; returns the window.
    fn viewed_live_home(scratch: &Scratch) -> (App, Entity) {
        let mut app = live_home_app(scratch, |_| {});
        app.update();
        let window = test_view(&mut app);
        (app, window)
    }

    fn home_camera(world: &mut World) -> (Camera, GlobalTransform, Transform) {
        let mut cameras = world.query_filtered::<
            (&Camera, &GlobalTransform, &Transform),
            (With<Camera3d>, With<HomeScene>),
        >();
        let (camera, eye, transform) = cameras.single(world).expect("one home camera");
        (camera.clone(), *eye, *transform)
    }

    /// The screen point of a Table point (east, south) on the deck top.
    fn screen_point(app: &mut App, [east, south]: [i32; 2]) -> Vec2 {
        let deck_top = app.world().resource::<HomeLook>().table.deck.top_alt_m as f32;
        let (camera, eye, _) = home_camera(app.world_mut());
        let point = Vec3::new(east as f32, deck_top, south as f32);
        camera
            .world_to_viewport(&eye, point)
            .expect("the point is on screen")
    }

    fn hall_centre(app: &App, bench: u8) -> [i32; 2] {
        let table = &app.world().resource::<HomeLook>().table;
        table.place_box(Place::BenchHall(BenchId(bench))).centre_m
    }

    /// The screen point of the centre of Bench `bench`'s hall.
    fn hall_screen_point(app: &mut App, bench: u8) -> Vec2 {
        let centre = hall_centre(app, bench);
        screen_point(app, centre)
    }

    fn move_cursor(app: &mut App, window: Entity, at: Vec2) {
        app.world_mut()
            .get_mut::<Window>(window)
            .unwrap()
            .set_physical_cursor_position(Some(at.as_dvec2()));
    }

    fn press_left_at(app: &mut App, window: Entity, at: Vec2) {
        move_cursor(app, window, at);
        mouse(app, MouseButton::Left, ButtonState::Pressed);
        app.update();
    }

    fn drag_left_to(app: &mut App, window: Entity, from: Vec2, to: Vec2) {
        move_cursor(app, window, to);
        app.world_mut()
            .write_message(MouseMotion { delta: to - from });
        app.update();
    }

    fn release_left(app: &mut App) {
        mouse(app, MouseButton::Left, ButtonState::Released);
        app.update();
    }

    fn left_drag(app: &mut App, window: Entity, from: Vec2, to: Vec2) {
        press_left_at(app, window, from);
        drag_left_to(app, window, from, to);
        release_left(app);
    }

    fn selection(app: &App) -> &HomeSelection {
        app.world().resource::<HomeSelection>()
    }

    fn drag_box_display(app: &mut App) -> Display {
        let world = app.world_mut();
        let mut boxes = world.query_filtered::<&Node, With<DragBox>>();
        boxes.single(world).expect("one drag box").display
    }

    fn hall_colours(app: &mut App) -> Vec<(BenchId, Color)> {
        let world = app.world_mut();
        let mut halls = world.query::<(&HallView, &MeshMaterial3d<StandardMaterial>)>();
        let materials = world.resource::<Assets<StandardMaterial>>();
        let mut colours: Vec<_> = halls
            .iter(world)
            .map(|(hall, material)| (hall.0, materials.get(&material.0).unwrap().base_color))
            .collect();
        colours.sort_by_key(|(bench, _)| *bench);
        colours
    }

    #[test]
    fn a_click_on_bench_1s_hall_selects_bench_1() {
        let scratch = Scratch::new("home-click-bench-1");
        let (mut app, window) = viewed_live_home(&scratch);
        let hall = hall_screen_point(&mut app, 0);
        let (camera, eye, _) = home_camera(app.world_mut());
        let table = &app.world().resource::<HomeLook>().table;
        assert_eq!(
            place_under(&camera, &eye, hall, table),
            Some(Place::BenchHall(BenchId(0)))
        );

        left_drag(&mut app, window, hall, hall);
        assert_eq!(
            *selection(&app),
            HomeSelection {
                benches: vec![BenchId(0)],
                place: Some(Place::BenchHall(BenchId(0))),
            }
        );
    }

    #[test]
    fn a_click_on_the_tree_wall_board_opens_its_panel_and_a_second_closes_it() {
        let scratch = Scratch::new("home-click-tree-wall");
        let (mut app, window) = viewed_live_home(&scratch);
        let centre = app
            .world()
            .resource::<HomeLook>()
            .table
            .place_box(Place::TreeWall)
            .centre_m;
        let board = screen_point(&mut app, centre);
        let open = |app: &App| app.world().resource::<TreeWallOpen>().0;
        assert!(!open(&app), "the panel starts closed");

        left_drag(&mut app, window, board, board);
        assert!(open(&app));
        left_drag(&mut app, window, board, board);
        assert!(!open(&app));
    }

    #[test]
    fn a_selected_hall_wears_the_squads_selection_colour() {
        let scratch = Scratch::new("home-hall-colour");
        let (mut app, window) = viewed_live_home(&scratch);
        let hall = hall_screen_point(&mut app, 1);
        left_drag(&mut app, window, hall, hall);
        assert_eq!(
            hall_colours(&mut app),
            [(BenchId(0), PLACE_GREY), (BenchId(1), SELECTED_HALL)]
        );
    }

    #[test]
    fn a_click_off_every_place_clears_the_selection() {
        let scratch = Scratch::new("home-click-off");
        let (mut app, window) = viewed_live_home(&scratch);
        let hall = hall_screen_point(&mut app, 0);
        left_drag(&mut app, window, hall, hall);
        // The deck between the two halls is no place's footprint.
        let gap = screen_point(&mut app, [45, 270]);
        left_drag(&mut app, window, gap, gap);
        assert_eq!(*selection(&app), HomeSelection::default());
    }

    #[test]
    fn a_drag_box_over_both_halls_selects_both_benches() {
        let scratch = Scratch::new("home-drag-both-halls");
        let (mut app, window) = viewed_live_home(&scratch);
        let [west, north] = hall_centre(&app, 0).map(|metres| metres - DRAG_MARGIN_M);
        let [east, south] = hall_centre(&app, 1).map(|metres| metres + DRAG_MARGIN_M);
        let from = screen_point(&mut app, [west, north]);
        let to = screen_point(&mut app, [east, south]);

        left_drag(&mut app, window, from, to);
        assert_eq!(
            *selection(&app),
            HomeSelection {
                benches: vec![BenchId(0), BenchId(1)],
                place: None,
            }
        );
    }

    #[test]
    fn s_with_bench_1_selected_pushes_stop() {
        let scratch = Scratch::new("home-s-stops-bench-1");
        let mut app = live_home_app(&scratch, |_| {});
        *app.world_mut().resource_mut::<HomeSelection>() = HomeSelection {
            benches: vec![BenchId(0)],
            place: Some(Place::BenchHall(BenchId(0))),
        };
        app.world_mut().resource_mut::<HomeGame>().outbox.clear();

        key(&mut app, KeyCode::KeyS, ButtonState::Pressed);
        app.update();
        assert_eq!(
            app.world().resource::<HomeGame>().outbox,
            [HomeAction::Stop { bench: BenchId(0) }]
        );
    }

    #[test]
    fn a_left_drag_does_not_move_the_camera() {
        let scratch = Scratch::new("home-left-drag-camera");
        let (mut app, window) = viewed_live_home(&scratch);
        let from = hall_screen_point(&mut app, 0);
        let to = hall_screen_point(&mut app, 1);
        let (_, _, before) = home_camera(app.world_mut());

        press_left_at(&mut app, window, from);
        drag_left_to(&mut app, window, from, to);
        assert_eq!(drag_box_display(&mut app), Display::Flex);
        assert_eq!(home_camera(app.world_mut()).2, before);
        release_left(&mut app);
        app.update();
        assert_eq!(drag_box_display(&mut app), Display::None);
        assert_eq!(home_camera(app.world_mut()).2, before);
    }

    #[test]
    fn s_does_nothing_while_replaying() {
        let scratch = Scratch::new("home-s-replaying");
        let mut app = launch_app_with(&scratch, &["--home-replay", LONG_COUNT_LOG], |_| {});
        app.update();
        *app.world_mut().resource_mut::<HomeSelection>() = HomeSelection {
            benches: vec![BenchId(0)],
            place: Some(Place::BenchHall(BenchId(0))),
        };

        // The replay clears the outbox each fixed step, so look in the frame S is pressed.
        key(&mut app, KeyCode::KeyS, ButtonState::Pressed);
        app.update();
        assert!(app.world().resource::<HomeGame>().outbox.is_empty());
    }

    #[test]
    fn a_click_on_the_vault_or_the_case_opens_the_tender_card_while_its_prompt_is_open() {
        let table = builtin_table();
        let [vault_east, vault_south] = table.place_box(Place::Vault).centre_m;
        let vault = (vault_east as f32, vault_south as f32);
        let case = case_point(&table, CaseSpot::BenchHall);
        let case = (case.x, case.z);
        let [hall_east, hall_south] = table
            .place_box(Place::BenchHall(af_home::ids::BenchId(1)))
            .centre_m;
        let elsewhere = (hall_east as f32, hall_south as f32);
        let open = [Prompt::Tender];
        assert!(opens_the_tender_card(&table, vault, &open));
        assert!(opens_the_tender_card(&table, case, &open));
        assert!(!opens_the_tender_card(&table, elsewhere, &open));
        assert!(!opens_the_tender_card(&table, vault, &[]));
        assert!(!opens_the_tender_card(&table, case, &[Prompt::Call]));
    }
}
