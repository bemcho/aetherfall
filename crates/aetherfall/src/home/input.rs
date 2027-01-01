//! Home's speed controls, the start card's Enter key, and the Table's left clicks and drags:
//! a click opens the Tender card or selects a place, a click on the tree-wall board opens or
//! closes its panel, a drag selects Bench halls, S stops them. B arms the shelf tool, and the
//! next left click on a Plot orders a Garden shelf there (M10 Task 12). With the call banner
//! shown, a click on the Cradle goes to the Weighing (M12 Task 11).

use af_home::{
    command::{HomeAction, Prompt},
    ids::PlotId,
    sim::HomeSim,
};
use bevy::{
    diagnostic::FrameCount,
    ecs::system::SystemParam,
    picking::{
        events::PointerClick,
        hover::HoverMap,
        pointer::{PointerButton, PointerId},
    },
    prelude::*,
    ui::UiScale,
    window::{PrimaryWindow, WindowEvent},
};
use gt_hud::{WorldInput, keys_on_world};
use gt_settings::{Actions, settings_closed};

use crate::camera::CityFlight;
use crate::driver::LookAt;
use crate::time_buttons::speed_name;
use crate::widgets::{Dragged, WindowPlaces, no_window_is_dragged};
use crate::{Action, AppState, pause::pause_closed, ui_theme::UiTheme};

use super::{
    HomeMode, HomeScene,
    cards::{CallBanner, OpenTenderCard, go_to_the_weighing},
    driver::{HomeGame, HomeLook, HomeReplay, HomeSpeed, HomeSystems},
    hud::{self, enter_begins},
    hud_alerts::SELECTION_WINDOW,
    layout::Place,
    month_words::words_of_day,
    pick::{HomeSelection, Solid, TableSolids, is_click},
    scene::{DrawnCase, PlaceLabel, show_armed_plots, show_selected_halls},
    text::HomeText,
    time_buttons::ClockAnswer,
    tree_wall::{TREE_WALL_WINDOW, TreeWallOpen},
    ui_toggle::{OpenInFull, WindowsInFull, home_ui_shown},
    watch::WatchView,
};

/// The speed Space goes back to from a pause.
#[derive(Resource)]
pub(super) struct PreviousSpeed(pub(super) HomeSpeed);

impl Default for PreviousSpeed {
    fn default() -> Self {
        Self(HomeSpeed::One)
    }
}

/// Armed by B: the next left click on a Plot places a Garden shelf there (V2 L1340, R31 B).
#[derive(Resource, Default)]
pub struct ShelfTool(pub bool);

/// A left press that began on the world (`WorldInput::pointer`), followed to its release
/// wherever that is. A press on a UI layer starts no gesture.
#[derive(Resource, Default)]
struct LeftGesture {
    press: Option<Vec2>,
    cursor: Option<Vec2>,
    released: bool,
    /// The click opened the Tender card, went to the Weighing or ordered a shelf, so it changes
    /// no selection.
    spent: bool,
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

/// Registers the speed keys, B, the Table's left gestures and S to stop. One left gesture
/// serves every click: a click that opens the Tender card or orders a shelf does not also
/// change the selection. The gesture and S read `WorldInput` themselves, so a drag that began
/// on the world still ends when it is released over a panel, and a press on a panel (the tree
/// wall's among them) starts no gesture and places no shelf.
pub(crate) fn add_input(app: &mut App) {
    app.init_resource::<PreviousSpeed>()
        .init_resource::<HomeSelection>()
        .init_resource::<LeftGesture>()
        .init_resource::<WindowPlaces>()
        .init_resource::<TreeWallOpen>()
        .init_resource::<ShelfTool>()
        .add_systems(OnEnter(AppState::Home), spawn_drag_box)
        .add_systems(OnExit(AppState::Home), disarm_on_leaving_home)
        .add_systems(
            Update,
            (
                read_home_keys,
                arm_shelf_tool_on_b.run_if(super::on_foot::city_input),
            )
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
                go_to_the_weighing_on_a_cradle_click,
                toggle_tree_wall_on_click,
                place_shelf_on_click,
                select_on_release,
            )
                .run_if(super::on_foot::city_input)
                .chain()
                .in_set(HomeSystems::Input)
                .run_if(pause_closed)
                .run_if(settings_closed()),
        )
        .add_systems(
            Update,
            (stop_selected_benches, disarm_shelf_tool_on_right_click)
                .run_if(super::on_foot::city_input)
                .in_set(HomeSystems::Input)
                .run_if(pause_closed)
                .run_if(settings_closed()),
        )
        .add_systems(
            Update,
            (show_selected_halls, show_armed_plots).in_set(HomeSystems::Sync),
        )
        .add_systems(
            PostUpdate,
            draw_drag_box
                .before(bevy::ui::UiSystems::Layout)
                .run_if(in_state(AppState::Home)),
        );
}

/// Only mounted for a live city launch with --agent-playtest. The city may
/// still be loading or showing its F3 preview.
pub(super) fn add_city_walk<Marker>(app: &mut App, city_shows: impl SystemCondition<Marker>) {
    crate::camera::add_city_arrivals(app);
    app.init_resource::<CityWalkButton>()
        .add_systems(PreUpdate, read_city_walk_button);
    app.add_systems(
        Update,
        (
            keep_city_walk_press
                .after(follow_left_button)
                .before(open_tender_card_on_click),
            walk_city.after(select_on_release),
            inspect_city_buildings.after(walk_city),
            inspect_city_canal.after(inspect_city_buildings),
            super::art::city::toggle_water_for_timing,
        )
            .in_set(HomeSystems::Input)
            .run_if(city_shows)
            .run_if(super::on_foot::city_input)
            .run_if(pause_closed)
            .run_if(settings_closed())
            .run_if(not(any_with_component::<gt_settings::Dialog>))
            .run_if(no_window_is_dragged)
            .run_if(
                |mode: Res<HomeMode>, look: Res<HomeLook>, watch: Res<WatchView>| {
                    *mode == HomeMode::Live
                        && look.table.street_grid.is_some()
                        && watch.saved.is_none()
                },
            ),
    );
}

#[derive(Resource, Default)]
struct CityWalkButton {
    pressed: bool,
    released: bool,
    can_continue: bool,
}

// Keep reading even when a cover or preview skips walk_city. Window.focused already
// has the final value, so start with the previous frame and follow the ordered edges.
fn read_city_walk_button(
    mut events: MessageReader<WindowEvent>,
    windows: Query<(Entity, &Window), With<PrimaryWindow>>,
    mut previous: Local<Option<(Entity, bool)>>,
    mut button: ResMut<CityWalkButton>,
) {
    *button = default();
    let Ok((primary, window)) = windows.single() else {
        events.clear();
        *previous = None;
        return;
    };
    let mut focused = match *previous {
        Some((id, focused)) if id == primary => Some(focused),
        _ => None,
    };
    button.can_continue = focused == Some(true);
    for event in events.read() {
        match event {
            WindowEvent::WindowFocused(change) if change.window == primary => {
                // With no prior observation, discard any press preceding the first gain.
                if focused.is_none() || !change.focused {
                    *button = default();
                }
                focused = Some(change.focused);
            }
            WindowEvent::MouseButtonInput(edge)
                if edge.window == primary
                    && edge.button == MouseButton::Left
                    && focused != Some(false) =>
            {
                if edge.state.is_pressed() {
                    button.pressed = true;
                    button.released = false;
                } else {
                    button.released = true;
                }
            }
            _ => {}
        }
    }
    *previous = Some((primary, window.focused));
    if !window.focused {
        *button = default();
    }
}

// Bevy retains both edges when an interrupted hold ends and a fresh press follows.
// Keep the new world gesture open before any click handler can spend or select it.
fn keep_city_walk_press(
    button: Res<CityWalkButton>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut gesture: ResMut<LeftGesture>,
) {
    if gesture.released && button.pressed && !button.released && mouse.pressed(MouseButton::Left) {
        gesture.released = false;
    }
}

#[derive(SystemParam)]
struct CityClick<'w, 's> {
    frame: Res<'w, FrameCount>,
    mouse: Res<'w, ButtonInput<MouseButton>>,
    button: Res<'w, CityWalkButton>,
    gesture: Res<'w, LeftGesture>,
    selection: Res<'w, HomeSelection>,
    last_held: Local<'s, Option<u32>>,
}

impl CityClick<'_, '_> {
    fn picked(&mut self) -> Option<Place> {
        // A cover or preview can skip input for part of a held gesture. Require an
        // uninterrupted world press, including when picking the same place again.
        let frame = self.frame.0;
        let active = self.gesture.press.is_some()
            && if self.mouse.just_pressed(MouseButton::Left) {
                self.button.pressed
            } else {
                self.button.can_continue && *self.last_held == Some(frame.wrapping_sub(1))
            };
        *self.last_held = (active && !self.gesture.released).then_some(frame);
        if !active || !self.button.released || self.gesture.spent {
            return None;
        }
        self.gesture.finished_click()?;
        self.selection.place
    }
}

fn walk_city(
    mut click: CityClick,
    keys: Res<ButtonInput<KeyCode>>,
    world: Res<WorldInput>,
    look: Res<HomeLook>,
    mut looks: MessageWriter<LookAt>,
    mut flights: MessageWriter<CityFlight>,
) {
    let (key, target) = if let Some(place) = click.picked() {
        let key = place.key();
        info!("Home picked {key}");
        hud::fly(&look.table, place, &mut looks);
        (key, hud::fly_to(&look.table, place))
    } else if world.keys {
        let (key, x_m, y_m) = if keys.just_pressed(KeyCode::BracketLeft) {
            ("terrace_ne", 101.0, -210.0)
        } else if keys.just_pressed(KeyCode::BracketRight) {
            ("terrace_e", 100.0, -183.0)
        } else if keys.just_pressed(KeyCode::NumpadDivide) {
            ("street_ne", 120.0, -223.0)
        } else if keys.just_pressed(KeyCode::NumpadMultiply) {
            ("street_e", 138.0, -183.0)
        } else if keys.just_pressed(KeyCode::NumpadAdd) {
            ("north_row", 175.0, -235.0)
        } else if keys.just_pressed(KeyCode::NumpadSubtract) {
            ("compass_vault", 205.0, -132.0)
        } else {
            return;
        };
        let target = LookAt {
            x_m,
            y_m,
            distance_m: 40.0,
        };
        looks.write(target);
        (key.to_owned(), target)
    } else {
        return;
    };
    flights.write(CityFlight { key, target });
}

// Live agent walk only. Look from the gap between the works, then along
// the streets. The western approaches avoid the Weigh House and outer dome.
// land_looks sets ground height and report_city_arrival checks the actual view.
fn inspect_city_buildings(
    keys: Res<ButtonInput<KeyCode>>,
    world: Res<WorldInput>,
    mut cameras: Query<&mut gt_camera::OrbitCamera, With<HomeScene>>,
    mut looks: MessageWriter<LookAt>,
    mut flights: MessageWriter<CityFlight>,
) {
    if !world.keys {
        return;
    }
    let stops = [
        (KeyCode::Comma, "south-works", [298., 39.], [180., 35.]),
        (
            KeyCode::Period,
            "site-21-north-rotunda",
            [80., -306.],
            [-20., 32.],
        ),
        (KeyCode::Slash, "north-works", [292., -5.], [0., 35.]),
        (
            KeyCode::Semicolon,
            "site-18-east-exchange",
            [368., 31.],
            [0., 50.],
        ),
        (
            KeyCode::Quote,
            "garden-04-south-loggia",
            [-90., 314.],
            [0., 35.],
        ),
        (
            KeyCode::Backslash,
            "rc-26-west-terrace-corner",
            [-92., -173.],
            [-90., 60.],
        ),
        (
            KeyCode::Backquote,
            "rc-80-west-edge-lodge",
            [-431., -172.],
            [-90., 30.],
        ),
    ];
    let Some((_, id, [x_m, y_m], [yaw, pitch])) =
        stops.into_iter().find(|s| keys.just_pressed(s.0))
    else {
        return;
    };
    let target = LookAt {
        x_m,
        y_m,
        distance_m: 40.0,
    };
    let key = format!("building id={id} tier=detail yaw={yaw} pitch={pitch}");
    look_from(
        &mut cameras,
        &mut looks,
        &mut flights,
        key,
        target,
        [yaw, pitch],
    );
}

/// The canal stop of the building walk: 40 m from the flowing water north of the Cradle, low
/// enough to see the static canal bed under it, for the overlap pictures and the GPU windows.
const CANAL_STOP: (KeyCode, &str, [f32; 2], [f32; 2]) =
    (KeyCode::Numpad5, "canal", [185., 165.], [0., 30.]);

fn inspect_city_canal(
    keys: Res<ButtonInput<KeyCode>>,
    world: Res<WorldInput>,
    mut cameras: Query<&mut gt_camera::OrbitCamera, With<HomeScene>>,
    mut looks: MessageWriter<LookAt>,
    mut flights: MessageWriter<CityFlight>,
) {
    let (code, id, [x_m, y_m], [yaw, pitch]) = CANAL_STOP;
    if !world.keys || !keys.just_pressed(code) {
        return;
    }
    let target = LookAt {
        x_m,
        y_m,
        distance_m: 40.0,
    };
    let key = format!("{id} yaw={yaw} pitch={pitch}");
    look_from(
        &mut cameras,
        &mut looks,
        &mut flights,
        key,
        target,
        [yaw, pitch],
    );
}

/// Turns the camera to `yaw` and `pitch` in degrees and flies it to `target`; the arrival logs
/// `Home arrived <key> x= y= distance=`.
fn look_from(
    cameras: &mut Query<&mut gt_camera::OrbitCamera, With<HomeScene>>,
    looks: &mut MessageWriter<LookAt>,
    flights: &mut MessageWriter<CityFlight>,
    key: String,
    target: LookAt,
    [yaw, pitch]: [f32; 2],
) {
    let Ok(mut camera) = cameras.single_mut() else {
        return;
    };
    camera.0.yaw = f32::to_radians(yaw);
    camera.0.pitch = f32::to_radians(pitch);
    looks.write(target);
    flights.write(CityFlight { key, target });
}

/// Enter presses the start card's Begin, the default button of the topmost card (HA 3.26 Keys).
pub(crate) fn add_begin_key(app: &mut App) {
    app.add_systems(
        Update,
        press_begin_on_enter
            .in_set(HomeSystems::Input)
            .run_if(keys_on_world())
            .run_if(pause_closed)
            .run_if(settings_closed())
            .run_if(home_ui_shown),
    );
}

fn press_begin_on_enter(keys: Res<ButtonInput<KeyCode>>, mut game: ResMut<HomeGame>) {
    let home = game.bypass_change_detection();
    if enter_begins(&keys, &home.sim.ledger().prompts, &mut home.outbox) {
        game.set_changed();
    }
}

fn read_home_keys(
    actions: Res<Actions<Action>>,
    mut game: ResMut<HomeGame>,
    mut previous: ResMut<PreviousSpeed>,
    look: Res<HomeLook>,
    mut answers: Query<&mut Text, With<ClockAnswer>>,
) {
    if actions.just_pressed(Action::Pause) {
        return;
    }
    if actions.just_pressed(Action::HomePause) {
        toggle_pause(&mut game, &mut previous);
    } else if actions.just_pressed(Action::HomeNormal) {
        set_speed(&mut game, &mut previous, HomeSpeed::One);
    } else if actions.just_pressed(Action::HomeDouble) {
        set_speed(&mut game, &mut previous, HomeSpeed::Two);
    } else if actions.just_pressed(Action::HomeTriple) {
        ask_for_fast(&mut game, &mut previous, &look.text, &mut answers);
    }
}

/// 3x once the Month has unlocked it. Before that nothing changes, and the log and the line under
/// the time buttons say from which day it works.
pub(super) fn ask_for_fast(
    game: &mut HomeGame,
    previous: &mut PreviousSpeed,
    text: &HomeText,
    answers: &mut Query<&mut Text, With<ClockAnswer>>,
) {
    let Some(line) = fast_speed_lock_line(&game.sim) else {
        set_speed(game, previous, HomeSpeed::Three);
        return;
    };
    info!("{line}");
    let from = words_of_day(game.sim.data().clock.fast_from_day, &game.sim, text);
    let words = text.line("clock.fast_locked").replace("{date}", &from);
    for mut answer in answers {
        answer.0.clone_from(&words);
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

pub(super) fn toggle_pause(game: &mut HomeGame, previous: &mut PreviousSpeed) {
    if game.speed == HomeSpeed::Paused {
        game.speed = previous.0;
    } else {
        previous.0 = game.speed;
        game.speed = HomeSpeed::Paused;
    }
    log_speed(game.speed);
}

pub(super) fn set_speed(game: &mut HomeGame, previous: &mut PreviousSpeed, speed: HomeSpeed) {
    game.speed = speed;
    previous.0 = speed;
    log_speed(speed);
}

fn log_speed(speed: HomeSpeed) {
    info!("Home speed: {}", speed_name(speed));
}

type IsUi = Or<(With<Node>, With<TextSpan>)>;

/// WorldInput keeps a held press where it began. Check the current hit separately.
#[derive(SystemParam)]
struct MouseHover<'w, 's> {
    hover: Option<Res<'w, HoverMap>>,
    ui: Query<'w, 's, (), IsUi>,
}

impl MouseHover<'_, '_> {
    fn over_ui(&self) -> bool {
        self.hover
            .as_deref()
            .and_then(|map| map.get(&PointerId::Mouse))
            .is_some_and(|hits| hits.keys().any(|&entity| self.ui.contains(entity)))
    }
}

/// What a click on the Table can meet this frame: its buildings, and the sealed case as drawn.
#[derive(SystemParam)]
pub(super) struct ClickSolids<'w, 's> {
    look: Res<'w, HomeLook>,
    case: DrawnCase<'w, 's>,
}

impl ClickSolids<'_, '_> {
    pub(super) fn now(&self) -> TableSolids<'_> {
        TableSolids {
            layout: &self.look.table,
            case: self.case.bounds(),
        }
    }
}

/// Follows the left button: a press on the world starts a gesture, the cursor moves it, and
/// the release finishes it for this frame's click and selection systems.
fn follow_left_button(
    mouse: Res<ButtonInput<MouseButton>>,
    world: Res<WorldInput>,
    hover: MouseHover,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut gesture: ResMut<LeftGesture>,
    places: Res<WindowPlaces>,
    dragged: Query<(), With<Dragged>>,
) {
    let cursor = windows.single().ok().and_then(Window::cursor_position);
    if (mouse.just_pressed(MouseButton::Left) || mouse.just_released(MouseButton::Left))
        && cursor.is_some()
        && hover.over_ui()
    {
        *gesture = LeftGesture::default();
        return;
    }
    if mouse.just_pressed(MouseButton::Left) {
        *gesture = LeftGesture {
            press: cursor.filter(|_| world.pointer && !places.drag_owns_press(&dragged, &mouse)),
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
    solids: ClickSolids,
    game: Res<HomeGame>,
    mut gesture: ResMut<LeftGesture>,
    mut opens: MessageWriter<OpenTenderCard>,
) {
    let Some(click) = gesture.finished_click() else {
        return;
    };
    let Ok((camera, eye)) = cameras.single() else {
        return;
    };
    let Some(ray) = ray_under(camera, eye, click) else {
        return;
    };
    if click_opens_the_tender_card(solids.now(), ray, &game.sim.ledger().prompts) {
        opens.write(OpenTenderCard);
        gesture.spent = true;
    }
}

/// With the call banner shown, a left click on the Cradle goes to the Weighing, as the banner's
/// button does (HA 3.26). That click is spent: it changes no selection and, with the shelf tool
/// armed, places no shelf.
fn go_to_the_weighing_on_a_cradle_click(
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    solids: ClickSolids,
    banners: Query<(), With<CallBanner>>,
    mut gesture: ResMut<LeftGesture>,
    mut game: ResMut<HomeGame>,
) {
    let Some(click) = gesture.finished_click() else {
        return;
    };
    if gesture.spent || banners.is_empty() {
        return;
    }
    let place = cameras
        .single()
        .ok()
        .and_then(|(camera, eye)| place_under(camera, eye, click, solids.now()));
    if place == Some(Place::Cradle) {
        go_to_the_weighing(&mut game);
        gesture.spent = true;
    }
}

/// A left click on the tree-wall board opens its panel, and a second click closes it (M10 Task
/// 11). A click on the board of a panel the player put away brings it back in full. A click spent on
/// the Tender card does none of these.
fn toggle_tree_wall_on_click(
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    solids: ClickSolids,
    gesture: Res<LeftGesture>,
    in_full: WindowsInFull,
    mut open: ResMut<TreeWallOpen>,
    mut commands: Commands,
) {
    let Some(click) = gesture.finished_click() else {
        return;
    };
    if gesture.spent {
        return;
    }
    let Ok((camera, eye)) = cameras.single() else {
        return;
    };
    if place_under(camera, eye, click, solids.now()) == Some(Place::TreeWall) {
        open.0 = !open.0 || !in_full.shows(TREE_WALL_WINDOW);
        if open.0 {
            commands.trigger(OpenInFull(TREE_WALL_WINDOW));
        }
    }
}

/// A finished click selects the place under it; a finished drag selects the Bench halls in its
/// box (V2 L1336, L1342). Without a home camera nothing is under the pointer. What the player
/// selects shows in full.
fn select_on_release(
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    solids: ClickSolids,
    gesture: Res<LeftGesture>,
    replay: Option<Res<HomeReplay>>,
    mut selection: ResMut<HomeSelection>,
    mut commands: Commands,
) {
    let Some((press, release)) = gesture.finished() else {
        return;
    };
    let view = cameras.single().ok();
    selection.apply_gesture(
        solids.now(),
        press.into(),
        release.into(),
        replay.is_some(),
        gesture.spent,
        |point| view.and_then(|(camera, eye)| ray_under(camera, eye, point.into())),
    );
    if !gesture.spent && *selection != HomeSelection::default() {
        commands.trigger(OpenInFull(SELECTION_WINDOW));
    }
}

/// A primary click on a live name chip selects its place, as a click on the building does. The
/// chip is UI over the scene, so the world gesture under it never starts: where a chip lies over
/// another building's roof, the chip's place is the one selected.
pub(super) fn select_the_place_of_the_chip(
    click: On<PointerClick>,
    labels: Query<&PlaceLabel>,
    replay: Option<Res<HomeReplay>>,
    mut selection: ResMut<HomeSelection>,
    mut commands: Commands,
) {
    if click.button != PointerButton::Primary || replay.is_some() {
        return;
    }
    let Ok(label) = labels.get(click.entity) else {
        return;
    };
    selection.select(Some(label.0));
    commands.trigger(OpenInFull(SELECTION_WINDOW));
}

/// B arms the shelf tool. B is not a settings action: Home reads the key itself, as it reads
/// Enter for the start card, and the camera leaves it free.
fn arm_shelf_tool_on_b(keys: Res<ButtonInput<KeyCode>>, mut tool: ResMut<ShelfTool>) {
    if keys.just_pressed(KeyCode::KeyB) && !tool.0 {
        tool.0 = true;
    }
}

/// With the shelf tool armed, the next left gesture that ends on the world disarms it. A click
/// on a Plot also orders a Garden shelf there, once, and is spent; any other click or drag goes
/// on to select as usual (V2 L1528, R32). The sim refuses a taken Plot.
fn place_shelf_on_click(
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    solids: ClickSolids,
    mut tool: ResMut<ShelfTool>,
    mut gesture: ResMut<LeftGesture>,
    mut game: ResMut<HomeGame>,
) {
    if !tool.0 || gesture.finished().is_none() {
        return;
    }
    tool.0 = false;
    if gesture.spent {
        return;
    }
    let plot = gesture.finished_click().and_then(|click| {
        let (camera, eye) = cameras.single().ok()?;
        plot_under(camera, eye, click, solids.now())
    });
    if let Some(plot) = plot {
        game.outbox.push(HomeAction::PlaceShelf { plot });
        gesture.spent = true;
    }
}

/// A right press on the world disarms the shelf tool.
fn disarm_shelf_tool_on_right_click(
    mouse: Res<ButtonInput<MouseButton>>,
    world: Res<WorldInput>,
    hover: MouseHover,
    mut tool: ResMut<ShelfTool>,
) {
    if mouse.just_pressed(MouseButton::Right) && tool.0 && world.pointer && !hover.over_ui() {
        tool.0 = false;
    }
}

/// Home starts unarmed on every entry.
fn disarm_on_leaving_home(mut tool: ResMut<ShelfTool>) {
    tool.0 = false;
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
    solids: TableSolids,
) -> Option<Place> {
    solids.place_under(ray_under(camera, camera_tf, cursor)?)
}

/// The Plot under a screen point, if a Plot is the place there.
fn plot_under(
    camera: &Camera,
    camera_tf: &GlobalTransform,
    cursor: Vec2,
    solids: TableSolids,
) -> Option<PlotId> {
    match place_under(camera, camera_tf, cursor, solids)? {
        Place::Plot(plot) => Some(plot),
        _ => None,
    }
}

/// The ray from the eye through a screen point.
fn ray_under(camera: &Camera, camera_tf: &GlobalTransform, cursor: Vec2) -> Option<Ray3d> {
    camera.viewport_to_world(camera_tf, cursor).ok()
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

/// Whether a click opens the Tender card: whether the ray from the eye through the click enters
/// the Vault or the sealed case (at Bench 1's hall while the Tender is open) before any other box.
fn click_opens_the_tender_card(solids: TableSolids, ray: Ray3d, prompts: &[Prompt]) -> bool {
    if !prompts.contains(&Prompt::Tender) {
        return false;
    }
    let first = solids.first_under(ray);
    matches!(first, Some(Solid::SealedCase | Solid::Place(Place::Vault)))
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
pub(super) fn isolate_walk_events(app: &mut App) {
    use bevy::ecs::schedule::{Schedule, SingleThreadedExecutor};

    // A thread-local subscriber could see another app's work on the shared pool.
    // Check before set_executor, which itself resets the initialization flag.
    fn isolate(schedule: &mut Schedule) {
        assert!(schedule.systems().is_err());
        schedule.set_executor(SingleThreadedExecutor::new());
    }

    assert!(app.world().resource::<Time<Real>>().last_update().is_none());
    app.edit_schedule(Update, isolate);
    app.edit_schedule(PostUpdate, isolate);
    app.insert_resource(WalkExecutorsInstalled);
}

#[cfg(test)]
#[derive(Resource)]
struct WalkExecutorsInstalled;

#[cfg(test)]
mod tests {
    use af_home::{
        command::{HomeEvent, HomeRefusal},
        ids::BenchId,
    };
    use bevy::{
        ecs::{
            message::{MessageCursor, Messages},
            system::SystemState,
        },
        input::{ButtonState, mouse::MouseMotion},
        picking::{backend::HitData, events::PointerState},
    };

    use super::*;
    use crate::{
        home::{
            covenant_scene::say_homes::staged_save,
            driver::HomeEventMsg,
            ground::StreetGrid,
            home_app_with,
            hud::HomeNotice,
            layout::{TableLayout, builtin_table, table_orbit},
            live_home_app, live_home_playtest_app,
            pick::{ray_toward, straight_down},
            reach_tick,
            scene::{CaseSpot, HallView, PlotOutline, SELECTED_HALL, case_bounds, case_point},
            tree_wall::TreeCard,
            trial_card::trial_homes::trial_and_call_sim,
            ui_toggle::fixtures::{Showing, put_away, showing},
            views::{ShelfLabel, ShelfProp},
        },
        tests::{Scratch, key, launch_app_with, mouse, tap},
        widgets::ui_fixtures::queue_button,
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

    /// The place under a screen point as the click systems find it, with the case as drawn.
    fn place_under_point(app: &mut App, point: Vec2) -> Option<Place> {
        let (camera, eye, _) = home_camera(app.world_mut());
        let world = app.world_mut();
        let mut state = SystemState::<ClickSolids>::new(world);
        let solids = state.get(world).unwrap();
        place_under(&camera, &eye, point, solids.now())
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
        queue_button(app, window, ButtonState::Pressed);
        app.update();
    }

    fn drag_left_to(app: &mut App, window: Entity, from: Vec2, to: Vec2) {
        move_cursor(app, window, to);
        app.world_mut()
            .write_message(MouseMotion { delta: to - from });
        app.update();
    }

    fn release_left(app: &mut App) {
        let world = app.world_mut();
        let window = world
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(world)
            .unwrap();
        queue_button(app, window, ButtonState::Released);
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

    // Stand in for streamed art only. Use the real click, selection, HUD and camera systems.
    fn walk_app(scratch: &Scratch) -> (App, Entity) {
        let (mut app, window) = begun_live_home(scratch, isolate_walk_events);
        assert!(!app.world().contains_resource::<Messages<CityFlight>>());
        add_city_walk(&mut app, || true);
        app.world_mut().resource_mut::<HomeLook>().table.street_grid =
            Some(StreetGrid::new([0, 0], 1, &[Some(0.0)]).unwrap());
        (app, window)
    }

    fn walk_stops(app: &App) -> Vec<(&str, [f32; 3])> {
        let flights = app
            .world()
            .resource::<Messages<CityFlight>>()
            .iter_current_update_messages();
        let looks = app
            .world()
            .resource::<Messages<LookAt>>()
            .iter_current_update_messages();
        assert_eq!(flights.len(), looks.len());
        flights
            .zip(looks)
            .map(|(flight, look)| {
                let actual = [look.x_m, look.y_m, look.distance_m];
                let target = flight.target;
                assert_eq!(actual, [target.x_m, target.y_m, target.distance_m]);
                (flight.key.as_str(), actual)
            })
            .collect()
    }

    fn walk_log(scratch: &Scratch, app: &mut App, run: impl FnOnce(&mut App)) -> Vec<String> {
        use bevy::log::tracing_subscriber::{self, util::SubscriberInitExt};
        use std::fs;

        let log = scratch.0.join("walk.log");
        let _subscriber = tracing_subscriber::registry().set_default();
        let _capture = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(fs::File::create(&log).unwrap())
            .set_default();
        run(app);
        fs::read_to_string(log)
            .unwrap()
            .lines()
            .filter_map(|line| line.split_once("Home ").map(|(_, stop)| stop))
            .filter(|stop| {
                stop.starts_with("picked ")
                    || stop.starts_with("fly to ")
                    || stop.starts_with("arrived ")
            })
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn city_walk_each_real_click_flies_even_on_the_same_hall() {
        let scratch = Scratch::new("city-walk-pick");
        let (mut app, window) = walk_app(&scratch);
        let [x, y] = hall_centre(&app, 0).map(|m| m as f32);
        let stops = walk_log(&scratch, &mut app, |app| {
            for _ in 0..2 {
                let hall = hall_screen_point(app, 0);
                left_drag(app, window, hall, hall);
                assert_eq!(selection(app).place, Some(Place::BenchHall(BenchId(0))));
                assert_eq!(walk_stops(app), [("bench_hall_1", [x, y, 300.0])]);
                app.update();
                assert!(walk_stops(app).is_empty());
            }
        });
        let arrived = format!("arrived bench_hall_1 x={x} y={y} distance=300");
        assert_eq!(
            stops,
            ["picked bench_hall_1", "fly to bench_hall_1", &arrived].repeat(2)
        );
    }

    fn queue_focus(app: &mut App, window: Entity, focused: bool) {
        let world = app.world_mut();
        world.get_mut::<Window>(window).unwrap().focused = focused;
        world.write_message(WindowEvent::WindowFocused(bevy::window::WindowFocused {
            window,
            focused,
        }));
    }

    #[test]
    fn city_walk_requires_a_fresh_press_after_focus_loss() {
        let scratch = Scratch::new("city-walk-focus");
        let (mut app, window) = walk_app(&scratch);
        let [x, y] = hall_centre(&app, 0).map(|m| m as f32);
        let stops = walk_log(&scratch, &mut app, |app| {
            let hall = hall_screen_point(app, 0);
            for between_frames in [false, true] {
                press_left_at(app, window, hall);
                queue_focus(app, window, false);
                if !between_frames {
                    app.update();
                }
                queue_focus(app, window, true);
                app.update();
                assert!(
                    app.world()
                        .resource::<ButtonInput<MouseButton>>()
                        .pressed(MouseButton::Left)
                );
                release_left(app);
                // Ordinary Home selection still runs. Only the walkthrough lost its press.
                assert_eq!(selection(app).place, Some(Place::BenchHall(BenchId(0))));
                assert!(walk_stops(app).is_empty());
            }

            queue_focus(app, window, false);
            app.update();
            press_left_at(app, window, hall);
            queue_focus(app, window, true);
            release_left(app);
            assert!(walk_stops(app).is_empty());

            left_drag(app, window, hall, hall);
            assert_eq!(walk_stops(app), [("bench_hall_1", [x, y, 300.0])]);
            app.update();
        });
        let arrived = format!("arrived bench_hall_1 x={x} y={y} distance=300");
        assert_eq!(
            stops,
            ["picked bench_hall_1", "fly to bench_hall_1", &arrived]
        );
    }

    #[test]
    fn city_walk_orders_primary_press_and_focus_regain_in_one_update() {
        let scratch = Scratch::new("city-walk-focus-order");
        let (mut app, window) = walk_app(&scratch);
        let [x, y] = hall_centre(&app, 0).map(|m| m as f32);
        let stops = walk_log(&scratch, &mut app, |app| {
            let hall = hall_screen_point(app, 0);
            move_cursor(app, window, hall);
            for regain_first in [false, true] {
                queue_focus(app, window, false);
                app.update();
                if regain_first {
                    queue_focus(app, window, true);
                    queue_button(app, window, ButtonState::Pressed);
                } else {
                    queue_button(app, window, ButtonState::Pressed);
                    queue_focus(app, window, true);
                }
                app.update();
                assert_eq!(
                    app.world().resource::<CityWalkButton>().pressed,
                    regain_first
                );
                assert!(walk_stops(app).is_empty());
                release_left(app);
                assert_eq!(selection(app).place, Some(Place::BenchHall(BenchId(0))));
                if regain_first {
                    assert_eq!(walk_stops(app), [("bench_hall_1", [x, y, 300.0])]);
                } else {
                    assert!(walk_stops(app).is_empty());
                }
                app.update();
                assert!(walk_stops(app).is_empty());
            }
        });
        let arrived = format!("arrived bench_hall_1 x={x} y={y} distance=300");
        assert_eq!(
            stops,
            ["picked bench_hall_1", "fly to bench_hall_1", &arrived]
        );
    }

    #[test]
    fn city_walk_preset_and_focus_regain_keep_separate_logs() {
        // Keep the focus capture open across both producers. Each endpoint has
        // one owner so a panic disconnects its peer instead of stranding it.
        let (preset, focus) = std::sync::mpsc::sync_channel(0);
        let (uncaptured, producer) = std::sync::mpsc::sync_channel(0);
        std::thread::scope(|scope| {
            scope.spawn(move || {
                let scratch = Scratch::new("city-walk-concurrent-uncaptured");
                let (mut app, _) = walk_app(&scratch);
                // Installing executors only in walk_log would leave this app unprepared.
                assert!(app.world().contains_resource::<WalkExecutorsInstalled>());
                uncaptured.send(()).unwrap();
                key(&mut app, KeyCode::BracketLeft, ButtonState::Pressed);
                app.update();
                assert_eq!(walk_stops(&app), [("terrace_ne", [101.0, -210.0, 40.0])]);
                uncaptured.send(()).unwrap();
            });
            scope.spawn(move || {
                let scratch = Scratch::new("city-walk-concurrent-preset");
                let (mut app, _) = walk_app(&scratch);
                let stops = walk_log(&scratch, &mut app, |app| {
                    preset.send(()).unwrap();
                    tap(app, KeyCode::BracketLeft);
                    preset.send(()).unwrap();
                });
                assert_eq!(stops, ["arrived terrace_ne x=101 y=-210 distance=40"]);
            });
            scope.spawn(move || {
                let scratch = Scratch::new("city-walk-concurrent-focus");
                let (mut app, window) = walk_app(&scratch);
                let [x, y] = hall_centre(&app, 0).map(|m| m as f32);
                let stops = walk_log(&scratch, &mut app, |app| {
                    let hall = hall_screen_point(app, 0);
                    move_cursor(app, window, hall);
                    queue_focus(app, window, false);
                    app.update();
                    focus.recv().unwrap();
                    producer.recv().unwrap();
                    queue_focus(app, window, true);
                    queue_button(app, window, ButtonState::Pressed);
                    app.update();
                    release_left(app);
                    app.update();
                    focus.recv().unwrap();
                    producer.recv().unwrap();
                });
                let arrived = format!("arrived bench_hall_1 x={x} y={y} distance=300");
                assert_eq!(
                    stops,
                    ["picked bench_hall_1", "fly to bench_hall_1", &arrived]
                );
            });
        });
    }

    #[test]
    fn city_walk_keeps_a_fresh_press_after_an_interrupted_release_in_one_update() {
        let scratch = Scratch::new("city-walk-fresh-press");
        let (mut app, window) = walk_app(&scratch);
        let [x, y] = hall_centre(&app, 0).map(|m| m as f32);
        let stops = walk_log(&scratch, &mut app, |app| {
            let hall = hall_screen_point(app, 0);
            press_left_at(app, window, hall);
            queue_focus(app, window, false);
            app.update();

            queue_focus(app, window, true);
            queue_button(app, window, ButtonState::Released);
            queue_button(app, window, ButtonState::Pressed);
            app.update();
            let mouse = app.world().resource::<ButtonInput<MouseButton>>();
            assert!(mouse.just_released(MouseButton::Left));
            assert!(mouse.just_pressed(MouseButton::Left));
            assert!(mouse.pressed(MouseButton::Left));
            assert_eq!(selection(app).place, None);
            assert!(walk_stops(app).is_empty());

            release_left(app);
            assert_eq!(selection(app).place, Some(Place::BenchHall(BenchId(0))));
            assert_eq!(walk_stops(app), [("bench_hall_1", [x, y, 300.0])]);
            app.update();
            assert!(walk_stops(app).is_empty());
        });
        let arrived = format!("arrived bench_hall_1 x={x} y={y} distance=300");
        assert_eq!(
            stops,
            ["picked bench_hall_1", "fly to bench_hall_1", &arrived]
        );
    }

    #[test]
    fn city_walk_spends_a_fresh_plot_press_only_on_release_after_cover() {
        let scratch = Scratch::new("city-walk-fresh-plot");
        let (mut app, window) = walk_app(&scratch);
        tap(&mut app, KeyCode::KeyB);
        let plot = plot_screen_point(&mut app, PlotId(0));
        press_left_at(&mut app, window, plot);
        let cover = app.world_mut().spawn(crate::scene::HomeCover).id();
        app.update();
        app.world_mut().despawn(cover);

        queue_focus(&mut app, window, false);
        queue_focus(&mut app, window, true);
        queue_button(&mut app, window, ButtonState::Released);
        queue_button(&mut app, window, ButtonState::Pressed);
        app.update();
        assert!(armed(&app));
        assert!(walk_stops(&app).is_empty());

        release_left(&mut app);
        assert!(app.world().resource::<LeftGesture>().spent);
        assert_eq!(outbox(&app), [HomeAction::PlaceShelf { plot: PlotId(0) }]);
        assert!(walk_stops(&app).is_empty());
    }

    #[test]
    fn city_walk_tracks_primary_focus_under_cover_and_ignores_other_windows() {
        let scratch = Scratch::new("city-walk-window");
        let (mut app, window) = walk_app(&scratch);
        let other = app.world_mut().spawn(Window::default()).id();
        let [x, y] = hall_centre(&app, 0).map(|m| m as f32);
        let hall = hall_screen_point(&mut app, 0);
        move_cursor(&mut app, window, hall);
        app.update();
        let cover = app.world_mut().spawn(crate::scene::HomeCover).id();
        queue_focus(&mut app, window, false);
        app.update();
        app.update();
        app.world_mut().despawn(cover);

        queue_focus(&mut app, other, true);
        queue_button(&mut app, window, ButtonState::Pressed);
        queue_focus(&mut app, window, true);
        app.update();
        release_left(&mut app);
        assert!(walk_stops(&app).is_empty());

        queue_button(&mut app, other, ButtonState::Pressed);
        app.update();
        release_left(&mut app);
        assert!(walk_stops(&app).is_empty());

        press_left_at(&mut app, window, hall);
        queue_button(&mut app, other, ButtonState::Released);
        app.update();
        assert!(walk_stops(&app).is_empty());

        queue_focus(&mut app, window, false);
        queue_focus(&mut app, window, true);
        queue_button(&mut app, window, ButtonState::Pressed);
        queue_focus(&mut app, other, false);
        app.update();
        release_left(&mut app);
        assert_eq!(walk_stops(&app), [("bench_hall_1", [x, y, 300.0])]);
    }

    #[test]
    fn city_walk_rejects_preview_art_on_the_fallback_table() {
        let scratch = Scratch::new("city-walk-fallback");
        let (mut app, window) =
            begin_the_month(live_home_playtest_app(&scratch, isolate_walk_events));
        app.insert_resource(crate::home::NewCity::showing());
        app.world_mut().resource_mut::<HomeLook>().table.street_grid =
            Some(StreetGrid::new([0, 0], 1, &[Some(0.0)]).unwrap());
        let hall = hall_screen_point(&mut app, 0);
        left_drag(&mut app, window, hall, hall);
        assert_eq!(selection(&app).place, Some(Place::BenchHall(BenchId(0))));
        assert!(walk_stops(&app).is_empty());
        tap(&mut app, KeyCode::F3);
        assert_eq!(*app.world().resource::<HomeMode>(), HomeMode::Preview);
        key(&mut app, KeyCode::BracketLeft, ButtonState::Pressed);
        app.update();
        assert!(walk_stops(&app).is_empty());
    }

    #[test]
    fn city_walk_ignores_spent_clicks_and_presses_interrupted_by_cover() {
        let scratch = Scratch::new("city-walk-spent");
        let (mut app, window) = walk_app(&scratch);
        let hall = hall_screen_point(&mut app, 0);
        press_left_at(&mut app, window, hall);
        let cover = app.world_mut().spawn(crate::scene::HomeCover).id();
        tap(&mut app, KeyCode::BracketLeft);
        assert!(app.world().resource::<Messages<CityFlight>>().is_empty());
        app.world_mut().despawn(cover);
        release_left(&mut app);
        assert!(walk_stops(&app).is_empty());

        tap(&mut app, KeyCode::KeyB);
        let plot = plot_screen_point(&mut app, PlotId(0));
        left_drag(&mut app, window, plot, plot);
        assert!(app.world().resource::<LeftGesture>().spent);
        assert!(walk_stops(&app).is_empty());
    }

    #[test]
    fn city_walk_presets_send_one_look_without_picking_and_require_layout() {
        let scratch = Scratch::new("city-walk-presets");
        let (mut app, _) = walk_app(&scratch);
        let presets = [
            (KeyCode::BracketLeft, "terrace_ne", [101.0, -210.0]),
            (KeyCode::BracketRight, "terrace_e", [100.0, -183.0]),
            (KeyCode::NumpadDivide, "street_ne", [120.0, -223.0]),
            (KeyCode::NumpadMultiply, "street_e", [138.0, -183.0]),
            (KeyCode::NumpadAdd, "north_row", [175.0, -235.0]),
            (KeyCode::NumpadSubtract, "compass_vault", [205.0, -132.0]),
        ];
        for (code, name, xy) in presets {
            key(&mut app, code, ButtonState::Pressed);
            app.update();
            assert_eq!(walk_stops(&app), [(name, [xy[0], xy[1], 40.0])]);
            assert_eq!(*selection(&app), HomeSelection::default());
            app.update();
            assert!(walk_stops(&app).is_empty());
            key(&mut app, code, ButtonState::Released);
            app.update();
        }
        app.world_mut().resource_mut::<HomeLook>().table.street_grid = None;
        for (code, _, _) in presets {
            key(&mut app, code, ButtonState::Pressed);
            app.update();
            assert!(walk_stops(&app).is_empty());
            key(&mut app, code, ButtonState::Released);
            app.update();
        }
    }

    fn drag_box_display(app: &mut App) -> Display {
        let world = app.world_mut();
        let mut boxes = world.query_filtered::<&Node, With<DragBox>>();
        boxes.single(world).expect("one drag box").display
    }

    fn visible_hall_outlines(app: &mut App) -> Vec<BenchId> {
        let world = app.world_mut();
        let mut halls = world.query::<(&HallView, &Children)>();
        let materials = world.resource::<Assets<StandardMaterial>>();
        let mut visible = Vec::new();
        for (hall, children) in halls.iter(world) {
            assert_eq!(children.len(), 4);
            for &child in children {
                let bar = world.entity(child);
                assert!(bar.contains::<Mesh3d>());
                let handle = bar.get::<MeshMaterial3d<StandardMaterial>>().unwrap();
                assert_eq!(materials.get(&handle.0).unwrap().base_color, SELECTED_HALL);
                if bar.get::<InheritedVisibility>().unwrap().get() {
                    visible.push(hall.0);
                }
            }
        }
        visible
    }

    #[test]
    fn a_hall_press_in_the_window_release_frame_stays_held_on_the_table() {
        use crate::widgets::{
            Draggable, WindowHeader,
            ui_fixtures::{
                add_ui_layout, open_the_screen, point_at, press_at, queue_motion, release,
            },
        };
        use bevy::ui_widgets::ButtonPlugin;

        let scratch = Scratch::new("window-release-hall-press");
        let mut app = live_home_app(&scratch, |app| {
            add_ui_layout(app);
            app.add_plugins(ButtonPlugin);
            open_the_screen(app);
        });
        tap(&mut app, KeyCode::F1);
        let world = app.world_mut();
        let screen = world
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(world)
            .unwrap();
        let window = world
            .spawn((
                Draggable("box"),
                WindowHeader,
                Node {
                    position_type: PositionType::Absolute,
                    left: px(100.0),
                    top: px(100.0),
                    width: px(120.0),
                    height: px(14.0),
                    ..default()
                },
            ))
            .id();
        app.update();
        app.update();
        press_at(&mut app, screen, Vec2::new(160.0, 107.0));
        point_at(&mut app, screen, Vec2::new(160.0, 150.0));
        point_at(&mut app, screen, Vec2::new(160.0, 200.0));
        assert!(app.world().get::<Dragged>(window).is_some());

        let hall = hall_screen_point(&mut app, 0).round();
        queue_button(&mut app, screen, ButtonState::Released);
        move_cursor(&mut app, screen, hall);
        queue_motion(&mut app, screen, hall);
        queue_button(&mut app, screen, ButtonState::Pressed);
        app.update();

        app.update();
        assert_eq!(app.world().resource::<LeftGesture>().press, Some(hall));
        release(&mut app, screen);
        assert_eq!(selection(&app).place, Some(Place::BenchHall(BenchId(0))));
    }

    #[test]
    fn releasing_a_splash_skip_over_a_hall_does_not_select_it() {
        use crate::splash::tests::{advance, loaded_home, uncover};

        let scratch = Scratch::new("splash-hall");
        let mut app = loaded_home(&scratch);
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::Paused;
        uncover(&mut app);
        app.update();
        let window = test_view(&mut app);
        let hall = hall_screen_point(&mut app, 0);
        assert_eq!(*selection(&app), HomeSelection::default());
        press_left_at(&mut app, window, hall);
        advance(&mut app, 400);
        assert!(!crate::splash::tests::has::<gt_splash::Splash>(&mut app));
        release_left(&mut app);
        assert_eq!(*selection(&app), HomeSelection::default());

        left_drag(&mut app, window, hall, hall);
        assert_eq!(selection(&app).benches, [BenchId(0)]);
    }

    #[test]
    fn a_click_on_bench_1s_hall_selects_bench_1() {
        let scratch = Scratch::new("home-click-bench-1");
        let (mut app, window) = viewed_live_home(&scratch);
        let hall = hall_screen_point(&mut app, 0);
        assert_eq!(
            place_under_point(&mut app, hall),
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

    fn chip_of(app: &mut App, place: Place) -> Entity {
        let world = app.world_mut();
        world
            .query::<(Entity, &PlaceLabel)>()
            .iter(world)
            .find(|(_, label)| label.0 == place)
            .map(|(entity, _)| entity)
            .unwrap_or_else(|| panic!("no chip for {place:?}"))
    }

    /// A click on `chip` as picking delivers one: the chip under the pointer at press and release.
    fn click_chip(app: &mut App, window: Entity, chip: Entity, button: PointerButton) {
        let target = bevy::window::WindowRef::Entity(window)
            .normalize(None)
            .unwrap();
        let location = bevy::picking::pointer::Location {
            target: bevy::camera::NormalizedRenderTarget::Window(target),
            position: Vec2::ZERO,
        };
        app.world_mut().trigger(PointerClick {
            entity: chip,
            pointer: bevy::picking::events::Pointer::new(PointerId::Mouse, location),
            button,
            hit: HitData::new(Entity::PLACEHOLDER, 0.0, None, None),
            duration: std::time::Duration::ZERO,
            count: 1,
        });
        app.world_mut().flush();
    }

    #[test]
    fn a_click_on_a_live_chip_selects_its_place() {
        let scratch = Scratch::new("home-click-chip");
        let (mut app, window) = viewed_live_home(&scratch);
        for (place, benches) in [
            (Place::Vault, vec![]),
            (Place::BenchHall(BenchId(1)), vec![BenchId(1)]),
        ] {
            let chip = chip_of(&mut app, place);
            assert_eq!(
                app.world().get::<Pickable>(chip),
                Some(&Pickable::default())
            );
            click_chip(&mut app, window, chip, PointerButton::Primary);
            assert_eq!(
                *selection(&app),
                HomeSelection {
                    benches,
                    place: Some(place),
                }
            );
        }
        let chip = chip_of(&mut app, Place::Cradle);
        click_chip(&mut app, window, chip, PointerButton::Secondary);
        assert_eq!(selection(&app).place, Some(Place::BenchHall(BenchId(1))));
    }

    #[test]
    fn a_click_on_a_chip_over_another_roof_selects_the_chips_place() {
        let scratch = Scratch::new("home-click-chip-over-roof");
        let (mut app, window) = viewed_live_home(&scratch);
        let hall = hall_screen_point(&mut app, 0);
        let chip = chip_of(&mut app, Place::Plot(PlotId(0)));
        // The chip lies over Bench 1's hall: picking finds the chip, not the roof behind it.
        hover(&mut app, &[chip, window]);
        left_drag(&mut app, window, hall, hall);
        assert_eq!(
            *selection(&app),
            HomeSelection::default(),
            "the roof takes no click"
        );
        click_chip(&mut app, window, chip, PointerButton::Primary);
        assert_eq!(selection(&app).place, Some(Place::Plot(PlotId(0))));
    }

    #[test]
    fn a_click_on_the_building_still_selects_it() {
        let scratch = Scratch::new("home-click-building-with-chips");
        let (mut app, window) = viewed_live_home(&scratch);
        let hall = hall_screen_point(&mut app, 1);
        hover(&mut app, &[window]);
        left_drag(&mut app, window, hall, hall);
        assert_eq!(selection(&app).place, Some(Place::BenchHall(BenchId(1))));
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
    fn a_click_on_the_board_of_a_put_away_tree_wall_shows_it_in_full() {
        let scratch = Scratch::new("home-click-put-away-wall");
        let (mut app, window) = viewed_live_home(&scratch);
        let centre = app
            .world()
            .resource::<HomeLook>()
            .table
            .place_box(Place::TreeWall)
            .centre_m;
        let board = screen_point(&mut app, centre);
        left_drag(&mut app, window, board, board);
        for away in [Showing::Minimized, Showing::Hidden] {
            put_away(&mut app, "tree_wall", away);
            left_drag(&mut app, window, board, board);
            app.update();
            assert_eq!(showing(&mut app, "tree_wall"), Showing::InFull);
        }
    }

    #[test]
    fn a_click_on_a_hall_shows_the_put_away_selection_in_full() {
        let scratch = Scratch::new("home-click-put-away-selection");
        let (mut app, window) = viewed_live_home(&scratch);
        let hall = hall_screen_point(&mut app, 0);
        left_drag(&mut app, window, hall, hall);
        app.update();
        for away in [Showing::Minimized, Showing::Hidden] {
            put_away(&mut app, "selection", away);
            left_drag(&mut app, window, hall, hall);
            app.update();
            assert_eq!(showing(&mut app, "selection"), Showing::InFull);
        }
    }

    #[test]
    fn real_hall_clicks_move_the_visible_outline_without_place_meshes() {
        let scratch = Scratch::new("home-hall-outline");
        let (mut app, window) =
            begun_live_home(&scratch, crate::home::tests::add_headless_visibility);
        let world = app.world_mut();
        assert_eq!(
            world
                .query_filtered::<&Mesh3d, With<crate::home::scene::PlaceView>>()
                .iter(world)
                .count(),
            0
        );
        assert!(visible_hall_outlines(&mut app).is_empty());
        for bench in [1, 0] {
            let hall = hall_screen_point(&mut app, bench);
            left_drag(&mut app, window, hall, hall);
            assert_eq!(selection(&app).benches, [BenchId(bench)]);
            assert_eq!(visible_hall_outlines(&mut app), [BenchId(bench); 4]);
        }
        let gap = screen_point(&mut app, [45, 270]);
        left_drag(&mut app, window, gap, gap);
        assert!(visible_hall_outlines(&mut app).is_empty());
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

    fn start_card_open(app: &App) -> bool {
        let game = app.world().resource::<HomeGame>();
        game.sim.ledger().prompts.contains(&Prompt::StartCard)
    }

    /// Live Home at the start card, paused on day 1 so each order applies at once. `prepare` runs
    /// before the game is added.
    fn live_home_at_the_start_card(scratch: &Scratch, prepare: impl FnOnce(&mut App)) -> App {
        hold_at_the_start_card(live_home_app(scratch, prepare))
    }

    fn hold_at_the_start_card(mut app: App) -> App {
        reach_tick(&mut app, 1);
        assert!(start_card_open(&app));
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::Paused;
        app
    }

    #[test]
    fn enter_leaves_the_start_card_alone_while_f1_hides_it() {
        let scratch = Scratch::new("home-enter-hidden-start-card");
        let mut app = live_home_at_the_start_card(&scratch, |_| {});

        tap(&mut app, KeyCode::F1);
        tap(&mut app, KeyCode::Enter);
        app.update();
        assert!(start_card_open(&app));
        assert!(outbox(&app).is_empty());

        tap(&mut app, KeyCode::F1);
        tap(&mut app, KeyCode::Enter);
        app.update();
        assert!(!start_card_open(&app));
    }

    /// Live Home past the start card, still paused on day 1, with its test view; returns the
    /// window. `prepare` runs before the game is added.
    fn begun_live_home(scratch: &Scratch, prepare: impl FnOnce(&mut App)) -> (App, Entity) {
        begin_the_month(live_home_app(scratch, prepare))
    }

    fn begin_the_month(app: App) -> (App, Entity) {
        let mut app = hold_at_the_start_card(app);
        let mut game = app.world_mut().resource_mut::<HomeGame>();
        assert!(game.sim.ledger().shelves.is_empty());
        game.outbox.push(HomeAction::Dismiss(Prompt::StartCard));
        app.update();
        let game = app.world().resource::<HomeGame>();
        assert!(game.outbox.is_empty() && !game.sim.blocked());
        assert_eq!(game.sim.ledger().day, 1);
        let window = test_view(&mut app);
        (app, window)
    }

    fn plot_screen_point(app: &mut App, plot: PlotId) -> Vec2 {
        let centre = app
            .world()
            .resource::<HomeLook>()
            .table
            .place_box(Place::Plot(plot))
            .centre_m;
        screen_point(app, centre)
    }

    fn armed(app: &App) -> bool {
        app.world().resource::<ShelfTool>().0
    }

    fn outbox(app: &App) -> Vec<HomeAction> {
        app.world().resource::<HomeGame>().outbox.clone()
    }

    /// Whether every Plot's outline is shown; fails if the two disagree.
    fn plot_outlines_shown(app: &mut App) -> bool {
        let world = app.world_mut();
        let mut outlines = world.query_filtered::<&Visibility, With<PlotOutline>>();
        let shown: Vec<bool> = outlines
            .iter(world)
            .map(|visibility| *visibility == Visibility::Inherited)
            .collect();
        assert_eq!(shown.len(), 2, "one outline per Plot");
        assert_eq!(shown[0], shown[1], "both Plots are outlined together");
        shown[0]
    }

    fn shelf_props(app: &mut App) -> Vec<ShelfProp> {
        let world = app.world_mut();
        let mut props = world.query::<&ShelfProp>();
        props
            .iter(world)
            .map(|prop| ShelfProp {
                plot: prop.plot,
                built: prop.built,
            })
            .collect()
    }

    /// The line each shelf label shows.
    fn shelf_lines(app: &mut App) -> Vec<String> {
        let mut labels = app
            .world_mut()
            .query_filtered::<&Children, With<ShelfLabel>>();
        let world = app.world();
        labels
            .iter(world)
            .map(|children| {
                children
                    .into_iter()
                    .find_map(|&child| world.get::<Text>(child))
                    .map(|text| text.0.clone())
                    .expect("a shelf label has its line")
            })
            .collect()
    }

    fn placed_shelf_orders(app: &App) -> usize {
        let log = &app.world().resource::<HomeGame>().log;
        log.commands
            .iter()
            .filter(|command| matches!(command.action, HomeAction::PlaceShelf { .. }))
            .count()
    }

    fn refusals_since(app: &App, cursor: &mut MessageCursor<HomeEventMsg>) -> Vec<HomeRefusal> {
        let messages = app.world().resource::<Messages<HomeEventMsg>>();
        cursor
            .read(messages)
            .filter_map(|message| match &message.event {
                HomeEvent::Refused { reason } => Some(*reason),
                _ => None,
            })
            .collect()
    }

    /// This frame's picking hits under the mouse, as picking's hover would leave them.
    fn hover(app: &mut App, entities: &[Entity]) {
        let hits = entities
            .iter()
            .map(|&entity| (entity, HitData::new(Entity::PLACEHOLDER, 0.0, None, None)))
            .collect();
        app.world_mut()
            .resource_mut::<HoverMap>()
            .insert(PointerId::Mouse, hits);
    }

    #[test]
    fn b_then_a_click_on_plot_1_places_one_shelf_and_shows_it_on_the_plot() {
        let scratch = Scratch::new("home-b-plot-1");
        let (mut app, window) = begun_live_home(&scratch, |_| {});
        assert!(!armed(&app));
        assert!(!plot_outlines_shown(&mut app));
        assert!(shelf_props(&mut app).is_empty());

        tap(&mut app, KeyCode::KeyB);
        assert!(armed(&app));
        assert!(plot_outlines_shown(&mut app));

        let plot = plot_screen_point(&mut app, PlotId(0));
        left_drag(&mut app, window, plot, plot);
        assert_eq!(outbox(&app), [HomeAction::PlaceShelf { plot: PlotId(0) }]);
        assert!(!armed(&app));
        assert_eq!(
            *selection(&app),
            HomeSelection::default(),
            "the spent click selects nothing"
        );

        app.update();
        app.update();
        assert_eq!(placed_shelf_orders(&app), 1, "the click orders once");
        assert!(!plot_outlines_shown(&mut app));
        assert_eq!(
            shelf_props(&mut app),
            [ShelfProp {
                plot: PlotId(0),
                built: false,
            }]
        );
        assert_eq!(shelf_lines(&mut app), ["Garden shelf: ready on day 5"]);
    }

    /// The line the Home notice shows; empty while it waits for a refusal.
    fn notice_line(app: &mut App) -> String {
        let world = app.world_mut();
        let mut notices = world.query_filtered::<&Text, With<HomeNotice>>();
        notices.single(world).expect("one Home notice").0.clone()
    }

    #[test]
    fn a_second_shelf_on_a_taken_plot_is_refused_and_shows_the_notice() {
        let scratch = Scratch::new("home-b-plot-taken");
        let (mut app, window) = begun_live_home(&scratch, |_| {});
        let plot = plot_screen_point(&mut app, PlotId(0));
        tap(&mut app, KeyCode::KeyB);
        left_drag(&mut app, window, plot, plot);
        app.update();
        assert_eq!(shelf_props(&mut app).len(), 1);
        assert!(
            notice_line(&mut app).is_empty(),
            "the first shelf is not refused"
        );

        let mut cursor = app
            .world()
            .resource::<Messages<HomeEventMsg>>()
            .get_cursor_current();
        tap(&mut app, KeyCode::KeyB);
        left_drag(&mut app, window, plot, plot);
        assert_eq!(outbox(&app), [HomeAction::PlaceShelf { plot: PlotId(0) }]);
        app.update();
        assert_eq!(refusals_since(&app, &mut cursor), [HomeRefusal::PlotTaken]);
        assert_eq!(placed_shelf_orders(&app), 2);
        assert_eq!(shelf_props(&mut app).len(), 1, "still one shelf");
        assert_eq!(notice_line(&mut app), "That Plot already has a shelf");
    }

    #[test]
    fn a_click_off_the_plots_disarms_without_an_order() {
        let scratch = Scratch::new("home-b-off-plots");
        let (mut app, window) = begun_live_home(&scratch, |_| {});
        let hall = hall_screen_point(&mut app, 0);
        tap(&mut app, KeyCode::KeyB);
        assert!(armed(&app));

        left_drag(&mut app, window, hall, hall);
        assert!(!armed(&app));
        assert!(outbox(&app).is_empty());
        assert_eq!(
            selection(&app).benches,
            [BenchId(0)],
            "the click selects as without the tool"
        );
        app.update();
        assert!(!plot_outlines_shown(&mut app));
        assert_eq!(placed_shelf_orders(&app), 0);
    }

    #[test]
    fn a_right_click_disarms_the_shelf_tool() {
        let scratch = Scratch::new("home-b-right-click");
        let (mut app, window) = begun_live_home(&scratch, |_| {});
        tap(&mut app, KeyCode::KeyB);
        assert!(armed(&app));

        mouse(&mut app, MouseButton::Right, ButtonState::Pressed);
        app.update();
        assert!(!armed(&app), "the world press disarms immediately");
        mouse(&mut app, MouseButton::Right, ButtonState::Released);
        app.update();
        assert!(!armed(&app));

        let plot = plot_screen_point(&mut app, PlotId(1));
        left_drag(&mut app, window, plot, plot);
        assert!(outbox(&app).is_empty(), "a disarmed click orders nothing");
    }

    #[test]
    fn b_does_nothing_while_replaying() {
        let scratch = Scratch::new("home-b-replaying");
        let mut app = launch_app_with(&scratch, &["--home-replay", LONG_COUNT_LOG], |_| {});
        app.update();
        assert!(app.world().get_resource::<HomeReplay>().is_some());

        tap(&mut app, KeyCode::KeyB);
        assert!(!armed(&app));
        assert!(!plot_outlines_shown(&mut app));
    }

    fn armed_with_tree_wall(scratch: &Scratch) -> (App, Entity, Entity) {
        let (mut app, window) = begun_live_home(scratch, |app| {
            app.init_resource::<HoverMap>()
                .init_resource::<PointerState>();
        });
        app.world_mut().resource_mut::<TreeWallOpen>().0 = true;
        app.update();
        let card = {
            let world = app.world_mut();
            let mut cards = world.query_filtered::<Entity, With<TreeCard>>();
            cards.iter(world).next().expect("the panel shows its cards")
        };
        tap(&mut app, KeyCode::KeyB);
        assert!(armed(&app));
        (app, window, card)
    }

    #[test]
    fn a_world_press_released_on_the_panel_cancels_the_click_and_drag() {
        let scratch = Scratch::new("home-panel-release");
        let (mut app, window, card) = armed_with_tree_wall(&scratch);
        let plot = plot_screen_point(&mut app, PlotId(0));
        hover(&mut app, &[window]);
        press_left_at(&mut app, window, plot);
        assert!(app.world().resource::<LeftGesture>().press.is_some());
        hover(&mut app, &[card, window]);
        release_left(&mut app);
        assert!(app.world().resource::<WorldInput>().pointer);
        assert!(armed(&app));
        assert!(outbox(&app).is_empty());
        assert!(app.world().resource::<LeftGesture>().press.is_none());

        let hall = hall_screen_point(&mut app, 0);
        let from = hall - Vec2::splat(20.0);
        let to = hall + Vec2::splat(20.0);
        hover(&mut app, &[window]);
        press_left_at(&mut app, window, from);
        drag_left_to(&mut app, window, from, to);
        assert_eq!(drag_box_display(&mut app), Display::Flex);
        hover(&mut app, &[card]);
        release_left(&mut app);
        assert_eq!(drag_box_display(&mut app), Display::None);
        assert_eq!(*selection(&app), HomeSelection::default());
        assert!(armed(&app));

        hover(&mut app, &[window]);
        left_drag(&mut app, window, plot, plot);
        assert_eq!(outbox(&app), [HomeAction::PlaceShelf { plot: PlotId(0) }]);
        assert!(!armed(&app));
    }

    #[test]
    fn releasing_outside_the_window_keeps_the_last_world_position() {
        let scratch = Scratch::new("home-release-outside");
        let (mut app, window, _) = armed_with_tree_wall(&scratch);
        let plot = plot_screen_point(&mut app, PlotId(0));
        hover(&mut app, &[window]);
        press_left_at(&mut app, window, plot);
        app.world_mut()
            .get_mut::<Window>(window)
            .unwrap()
            .set_physical_cursor_position(None);
        hover(&mut app, &[]);
        release_left(&mut app);
        assert_eq!(outbox(&app), [HomeAction::PlaceShelf { plot: PlotId(0) }]);
    }

    #[test]
    fn a_right_press_over_ui_keeps_the_tool_armed_even_with_a_world_hit() {
        let scratch = Scratch::new("home-panel-right");
        let (mut app, window, card) = armed_with_tree_wall(&scratch);
        hover(&mut app, &[card, window]);
        mouse(&mut app, MouseButton::Right, ButtonState::Pressed);
        app.update();
        assert!(app.world().resource::<WorldInput>().pointer);
        assert!(armed(&app));
        mouse(&mut app, MouseButton::Right, ButtonState::Released);
        app.update();
        assert!(armed(&app));
        assert!(outbox(&app).is_empty());
    }

    #[test]
    fn a_click_on_the_tree_wall_panel_over_a_plot_places_no_shelf() {
        let scratch = Scratch::new("home-b-tree-wall-panel");
        let (mut app, window, card) = armed_with_tree_wall(&scratch);
        let plot = plot_screen_point(&mut app, PlotId(0));
        hover(&mut app, &[card]);
        left_drag(&mut app, window, plot, plot);
        assert!(outbox(&app).is_empty(), "the panel takes the click");
        assert!(armed(&app), "a click on the panel leaves the tool armed");

        hover(&mut app, &[window]);
        left_drag(&mut app, window, plot, plot);
        assert_eq!(
            outbox(&app),
            [HomeAction::PlaceShelf { plot: PlotId(0) }],
            "the same click on the world places the shelf"
        );
    }

    /// The Table with the case drawn at Bench 1's hall, as while the Tender is open.
    fn with_the_case_at_the_hall(table: &TableLayout) -> TableSolids<'_> {
        let case = case_bounds(case_point(table, CaseSpot::BenchHall));
        TableSolids {
            layout: table,
            case: Some(case),
        }
    }

    /// A click from straight above a Table point (east, south).
    fn opens_the_tender_card(table: &TableLayout, point: (f32, f32), prompts: &[Prompt]) -> bool {
        let solids = with_the_case_at_the_hall(table);
        click_opens_the_tender_card(solids, straight_down(point), prompts)
    }

    #[test]
    fn a_click_just_inside_each_visible_corner_of_the_case_from_the_opening_view_opens_the_card() {
        let table = builtin_table();
        let eye = Vec3::from(table_orbit(&table).eye());
        let solids = with_the_case_at_the_hall(&table);
        let case = solids.case.unwrap();
        let [min, max] = [case.min, case.max].map(Vec3::from);
        // The north half of the case stands inside the hall: its visible part starts at the
        // hall's south face.
        let hall = table.place_box(Place::BenchHall(BenchId(0)));
        let hall_face = (hall.centre_m[1] * 2 + hall.size_m[1]) as f32 * 0.5;
        let inside = 0.5;
        for east in [min.x + inside, max.x - inside] {
            for south in [hall_face + inside, max.z - inside] {
                for altitude in [min.y + inside, max.y - inside] {
                    let corner = Vec3::new(east, altitude, south);
                    let ray = ray_toward(eye, corner);
                    assert!(
                        click_opens_the_tender_card(solids, ray, &[Prompt::Tender]),
                        "{corner}"
                    );
                }
            }
        }
    }

    #[test]
    fn in_a_made_up_city_the_case_and_the_vault_raised_by_10_m_take_a_click_over_their_old_roofs() {
        // A level ray from the south at 1,623 m: over the flat case's lid (1,618 m) and the flat
        // Vault's roof (1,620 m); the flat hall behind the case (1,624 m) takes it there.
        let opens = |table: &TableLayout, [east, south]: [i32; 2]| {
            let eye = Vec3::new(east as f32, 1_623.0, south as f32 + 200.0);
            let ray = ray_toward(eye, eye - Vec3::Z);
            click_opens_the_tender_card(with_the_case_at_the_hall(table), ray, &[Prompt::Tender])
        };
        let mut table = builtin_table();
        let case = table.case_centre_m();
        assert!(!opens(&table, case));
        table.street_grid = Some(StreetGrid::new(case, 1, &[Some(10.0)]).unwrap());
        assert!(opens(&table, case));

        let vault = table.place_box(Place::Vault).centre_m;
        assert!(!opens(&table, vault));
        for box_ in &mut table.places {
            if box_.place == Place::Vault {
                box_.foot_cm = 1_000;
            }
        }
        assert!(opens(&table, vault));
    }

    #[test]
    fn a_click_on_the_vault_or_the_case_opens_the_tender_card_while_its_prompt_is_open() {
        let table = builtin_table();
        let [vault_east, vault_south] = table.place_box(Place::Vault).centre_m;
        let vault = (vault_east as f32, vault_south as f32);
        // The south half of the case, which stands in front of the hall.
        let case = case_point(&table, CaseSpot::BenchHall);
        let case = (case.x, case.z + 7.5);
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

    /// Live Home standing at the Call of the staged save `call_planet`, paused so an order applies
    /// at once, Nadia's box continued so the call banner shows, with its test view; returns the
    /// window.
    fn live_home_at_the_banner(scratch: &Scratch) -> (App, Entity) {
        let mut app = live_home_app(scratch, |_| {});
        app.update();
        {
            let mut game = app.world_mut().resource_mut::<HomeGame>();
            game.sim = staged_save("call_planet");
            game.speed = HomeSpeed::Paused;
            game.outbox.clear();
        }
        app.update();
        tap(&mut app, KeyCode::Enter);
        let world = app.world_mut();
        let banners = world
            .query_filtered::<(), With<CallBanner>>()
            .iter(world)
            .count();
        assert_eq!(banners, 1);
        let window = test_view(&mut app);
        (app, window)
    }

    fn cradle_screen_point(app: &mut App) -> Vec2 {
        let centre = app
            .world()
            .resource::<HomeLook>()
            .table
            .place_box(Place::Cradle)
            .centre_m;
        screen_point(app, centre)
    }

    fn logged_go_to_weighings(app: &App) -> usize {
        let log = &app.world().resource::<HomeGame>().log;
        log.commands
            .iter()
            .filter(|command| command.action == HomeAction::GoToWeighing)
            .count()
    }

    #[test]
    fn a_click_on_the_cradle_goes_to_the_weighing_once() {
        let scratch = Scratch::new("home-click-cradle");
        let (mut app, window) = live_home_at_the_banner(&scratch);
        let cradle = cradle_screen_point(&mut app);
        assert_eq!(place_under_point(&mut app, cradle), Some(Place::Cradle));

        left_drag(&mut app, window, cradle, cradle);
        assert_eq!(outbox(&app), [HomeAction::GoToWeighing]);
        assert_eq!(
            *selection(&app),
            HomeSelection::default(),
            "the spent click selects nothing"
        );
        left_drag(&mut app, window, cradle, cradle);
        app.update();
        assert_eq!(logged_go_to_weighings(&app), 1, "the click goes once");
        let game = app.world().resource::<HomeGame>();
        assert!(game.sim.ledger().prompts.contains(&Prompt::AwaitResult));
    }

    #[test]
    fn a_click_on_the_cradle_without_the_banner_does_not_go() {
        let scratch = Scratch::new("home-click-cradle-no-banner");
        let (mut app, window) = viewed_live_home(&scratch);
        let cradle = cradle_screen_point(&mut app);
        left_drag(&mut app, window, cradle, cradle);
        assert!(outbox(&app).is_empty());
        assert_eq!(selection(&app).place, Some(Place::Cradle));
    }

    /// Day 15 with a Trial and the Call: the Trial's card takes the banner off the screen, so the
    /// Cradle starts no battle until the card is put aside.
    #[test]
    fn a_click_on_the_cradle_goes_nowhere_while_a_trial_is_on_screen() {
        let scratch = Scratch::new("home-click-cradle-trial");
        let mut app = live_home_app(&scratch, |_| {});
        app.update();
        {
            let mut game = app.world_mut().resource_mut::<HomeGame>();
            game.sim = trial_and_call_sim();
            game.speed = HomeSpeed::Paused;
            game.outbox.clear();
        }
        app.update();
        app.update();
        let window = test_view(&mut app);
        let cradle = cradle_screen_point(&mut app);
        left_drag(&mut app, window, cradle, cradle);
        assert!(outbox(&app).is_empty());
        assert_eq!(logged_go_to_weighings(&app), 0);

        tap(&mut app, KeyCode::Escape);
        app.update();
        tap(&mut app, KeyCode::Enter);
        app.update();
        left_drag(&mut app, window, cradle, cradle);
        app.update();
        assert_eq!(logged_go_to_weighings(&app), 1);
    }

    #[test]
    fn a_click_on_the_cradle_with_b_armed_places_no_shelf() {
        let scratch = Scratch::new("home-click-cradle-armed");
        let (mut app, window) = live_home_at_the_banner(&scratch);
        let cradle = cradle_screen_point(&mut app);
        tap(&mut app, KeyCode::KeyB);
        assert!(armed(&app));

        left_drag(&mut app, window, cradle, cradle);
        assert_eq!(outbox(&app), [HomeAction::GoToWeighing]);
        assert!(!armed(&app), "the world click disarms the tool");
        app.update();
        assert_eq!(placed_shelf_orders(&app), 0);
        assert_eq!(logged_go_to_weighings(&app), 1);
    }
}
