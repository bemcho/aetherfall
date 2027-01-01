//! Match and Home camera orbit, pan and zoom.

use af_sim::{IslandId, Place, SquadId};
use bevy::camera::RenderTarget;
use bevy::ecs::system::SystemParam;
use bevy::input::common_conditions::{input_just_pressed, input_just_released};
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, WindowRef};
use gt_camera::{
    DragPan, Orbit, OrbitCamera, OrbitCameraAdjust, OrbitCameraFloor, OrbitCameraMouse,
    OrbitCameraPan, OrbitCameraPlace, OrbitCameraSystems, OrbitControls, OrbitView, PanKeys,
    edge_direction, response,
};
use gt_settings::{Actions, Dialog, ReduceMotion, settings_closed};

use crate::convert::mix;
use crate::driver::{LookAt, Match};
use crate::home::{
    HomeMode, MonthInView, MonthWindow, ShownHouse, WindowOrder,
    cards::QuietSayCard,
    cover_map::{self, CoverMap, HeightMap},
    driver::{HomeGame, HomeLook},
    layout::{Roof, TableLayout},
    trial_card::TrialCard,
};
use crate::input::{MouseGestures, Selection};
use crate::pause::pause_closed;
use crate::pick::{DeckRect, DeckSurface, nearest_deck};
use crate::sync::SquadView;
use crate::widgets::no_window_is_dragged;
use crate::{Action, AppState};

pub(crate) const PITCH_DEG: f32 = 60.0; // L3942
const MIN_PITCH_DEG: f32 = 35.0;
const MAX_PITCH_DEG: f32 = 80.0;
const ROTATION_OFF: MouseButton = MouseButton::Other(255);
const PAN_KEYS: PanKeys = PanKeys {
    forward: KeyCode::ArrowUp,
    back: KeyCode::ArrowDown,
    left: KeyCode::ArrowLeft,
    right: KeyCode::ArrowRight,
};
pub(crate) const MIN_ZOOM_M: f32 = 5.0; // Owner, 2026-12-12
const START_DISTANCE_M: f32 = 300.0;
const STRATEGY_DISTANCE_M: f32 = 200.0;
pub(crate) const CLOSE_VIEW_M: f32 = 25.0;
const CLOSE_PITCH_DEG: f32 = 12.0;
const CLOSE_MIN_PITCH_DEG: f32 = -5.0;
const CLOSE_MAX_PITCH_DEG: f32 = 35.0;
const CLOSE_FOCUS_HEIGHT_M: f32 = 3.0;
const FOLLOW_DISTANCE_M: f32 = 8.0;
const FOLLOW_PITCH_DEG: f32 = 20.0;
const FOLLOW_HEIGHT_M: f32 = 0.825;
// sync::position_squads puts the capsule centre 3 m above its local support point.
const CAPSULE_VIEW_LIFT_M: f32 = 3.0;
const CLEARANCE_M: f32 = 0.6;
const ROOF_CLEARANCE_M: f32 = 2.0;
/// How far outside a building the Home eye starts to rise to its roof.
const ROOF_APPROACH_M: f32 = 15.0;
/// How fast the Home focus closes in on the height of the ground, per second. A jump of 13 m takes
/// 1.8 s, in frames of at most 1.63 m at 30 frames per second and 0.36 m at 144.
const FOCUS_HEIGHT_RATE: f32 = 4.0;
/// The gap at which the Home focus has reached the ground.
const FOCUS_HEIGHT_REACHED_M: f32 = 0.01;
/// The fastest the Home focus rises or sinks, in orbit distances per second.
const FOCUS_HEIGHT_SPEED: f32 = 0.7;
/// How fast the Home picture follows the wheel, per second, on the logarithm of the distance.
const WHEEL_RATE: f32 = 6.0;
/// The gap, as a share of the distance, at which the picture has reached the wheel.
const WHEEL_ARRIVED: f32 = 0.001;
/// How far ahead along its own movement the Home eye starts to climb.
const LOOK_AHEAD_S: f32 = 0.8;
const LOOKS: u8 = 12;
/// How far, in seconds, the speed the eye looks ahead with trails a steady movement.
const SPEED_LAG_S: f32 = 0.1;
const CLIMB_RATE: f32 = 12.0;
const SINK_RATE: f32 = 5.0;
/// How fast, in radians per second, climbing and coming down may turn the Home view.
const TURN_RATE: f32 = 1.0;
const RISE_ARRIVED_M: f32 = 0.01;
/// A close view whose eye the builtin Table's roofs have to lift.
#[cfg(test)]
const PROBE_M: f32 = 40.0;
const EDGE_PX: f32 = 8.0;
const WHEEL_FACTOR: f32 = 0.9;
pub(crate) const NEAR_M: f32 = 0.03;
pub(crate) const STRATEGY_NEAR_M: f32 = 0.1;
pub(crate) const FAR_M: f32 = 8_000.0;
pub(crate) const MAX_ZOOM_M: f32 = 1_500.0; // L3942
pub(crate) const FOCUS_BOUNDS: [[f32; 2]; 2] = [[-760.0, -160.0], [760.0, 310.0]]; // AC15
pub(crate) const SKY: Color = Color::srgb(0.05, 0.05, 0.07);

#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct CameraBounds {
    pub min_x_m: f32,
    pub max_x_m: f32,
    pub min_y_m: f32,
    pub max_y_m: f32,
    pub focus_alt_m: FocusAlt,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FocusAlt {
    NearestDeck,
    Fixed(f32),
    /// The ground of a Table with streets, which the focus eases to.
    TableGround,
}

impl CameraBounds {
    pub fn strait() -> Self {
        Self::from_corners(FOCUS_BOUNDS, FocusAlt::NearestDeck)
    }

    pub fn table(layout: &TableLayout) -> Self {
        let focus_alt = match layout.street_grid {
            Some(_) => FocusAlt::TableGround,
            None => FocusAlt::Fixed(layout.root_height_m()),
        };
        Self::from_corners(layout.camera.focus_corners(), focus_alt)
    }

    fn from_corners(
        [[min_x_m, min_y_m], [max_x_m, max_y_m]]: [[f32; 2]; 2],
        focus_alt_m: FocusAlt,
    ) -> Self {
        Self {
            min_x_m,
            max_x_m,
            min_y_m,
            max_y_m,
            focus_alt_m,
        }
    }

    pub fn corners(&self) -> [[f32; 2]; 2] {
        [[self.min_x_m, self.min_y_m], [self.max_x_m, self.max_y_m]]
    }
}

#[derive(Resource, Clone, Debug)]
pub(crate) struct DeckRects {
    pub all: Vec<DeckRect>,
    pub home: IslandId,
}

#[derive(Resource, Default)]
struct PendingLook(Option<LookAt>);

#[derive(Message)]
pub(crate) struct CityFlight {
    pub key: String,
    pub target: LookAt,
}

impl CityFlight {
    fn arrival(&self, orbit: &Orbit) -> Option<String> {
        let [x, _, y] = orbit.focus;
        let distance = orbit.distance;
        // Home cuts to whole metres. Compare before formatting so even a small pan
        // or wheel movement in the landing frame invalidates the stop.
        ([x, y, distance] == [self.target.x_m, self.target.y_m, self.target.distance_m]).then(
            || {
                format!(
                    "Home arrived {} x={x:.0} y={y:.0} distance={distance:.0}",
                    self.key
                )
            },
        )
    }
}

pub(crate) fn add_city_arrivals(app: &mut App) {
    app.add_message::<CityFlight>()
        .add_systems(PostUpdate, report_city_arrival.after(OrbitCameraSystems));
}

fn report_city_arrival(
    mut flights: MessageReader<CityFlight>,
    cameras: Query<(&OrbitCamera, Ref<OrbitView>), With<crate::home::HomeScene>>,
    covers: Query<(), With<crate::scene::HomeCover>>,
) {
    // land_looks applies the last request this frame. Always drain the requests,
    // even if the camera was interrupted or covered: a later return is not an arrival.
    let Some(flight) = flights.read().last() else {
        return;
    };
    if covers.is_empty()
        && let Ok((camera, view)) = cameras.single()
        && view.is_changed()
        && view.focus() == camera.0.focus
        && view.eye() == camera.0.eye()
        && let Some(line) = flight.arrival(&camera.0)
    {
        info!("{line}");
    }
}

pub(crate) fn controls(no_edge_pan: bool) -> OrbitControls {
    OrbitControls {
        rotate_button: ROTATION_OFF,
        grab_cursor: true,
        pan_button: Some(MouseButton::Middle),
        pan_keys: Some(PAN_KEYS),
        edge_pan: (!no_edge_pan).then_some(EDGE_PX),
        drag_pan: DragPan::Ground,
        ..default()
    }
}

pub(crate) fn start_orbit(home: &DeckRect) -> Orbit {
    Orbit {
        focus: [home.centre[0], home.alt, home.centre[1]],
        yaw: 0.0,
        pitch: PITCH_DEG.to_radians(),
        min_pitch: MIN_PITCH_DEG.to_radians(),
        max_pitch: MAX_PITCH_DEG.to_radians(),
        distance: START_DISTANCE_M,
        zoom_step: WHEEL_FACTOR,
        min_distance: MIN_ZOOM_M,
        max_distance: MAX_ZOOM_M,
        focus_bounds: Some(CameraBounds::strait().corners()),
        ..default()
    }
}

fn match_camera(decks: &DeckRects, controls: OrbitControls) -> impl Bundle {
    let home = decks
        .all
        .iter()
        .find(|deck| deck.island == decks.home)
        .expect("a home deck");
    (
        Camera3d::default(),
        Camera {
            clear_color: ClearColorConfig::Custom(SKY),
            ..default()
        },
        DespawnOnExit(AppState::Match),
        Projection::Perspective(PerspectiveProjection {
            near: STRATEGY_NEAR_M,
            far: FAR_M,
            ..default()
        }),
        DistanceFog {
            color: SKY,
            falloff: FogFalloff::Linear {
                start: 1800.0,
                end: 2800.0,
            },
            ..default()
        },
        OrbitCamera(start_orbit(home)),
        ViewState::default(),
        controls,
    )
}

fn disable_edge_pan(mut cameras: Query<&mut OrbitControls, Added<OrbitControls>>) {
    for mut controls in &mut cameras {
        controls.edge_pan = None;
    }
}

type ArrowCards = Or<(With<QuietSayCard>, With<TrialCard>)>;

/// What the left and right arrows pick on. They go to what stands in front, so neither a card nor
/// The Month gets them under a window.
#[derive(SystemParam)]
pub(crate) struct ArrowPicks<'w, 's> {
    cards: Query<'w, 's, (Entity, &'static Visibility), ArrowCards>,
    months: Query<'w, 's, Entity, With<MonthWindow>>,
    month: MonthInView<'w, 's>,
    order: WindowOrder<'w, 's>,
}

impl ArrowPicks<'_, '_> {
    fn are_on_a_card(&self) -> bool {
        self.cards.iter().any(|(card, shown)| {
            *shown != Visibility::Hidden && !self.order.lies_under_a_window(card)
        })
    }

    fn are_in_the_month(&self) -> bool {
        let is_covered = |month| self.order.lies_under_a_window(month);
        !self.are_on_a_card() && self.month.is_in_view() && !self.months.iter().any(is_covered)
    }
}

pub(crate) fn a_card_picks_with_the_arrows(picks: ArrowPicks) -> bool {
    picks.are_on_a_card()
}

pub(crate) fn the_month_picks_with_the_arrows(picks: ArrowPicks) -> bool {
    picks.are_in_the_month()
}

/// The camera pans with the arrows while nothing picks with them. The mouse still moves it.
/// It runs in `Last`, where a card that F1 or F3 hides from the player is hidden, so an arrow held
/// as the card comes on screen pans for one more frame.
fn lend_the_arrows_to_what_picks_with_them(
    picks: ArrowPicks,
    mut cameras: Query<&mut OrbitControls>,
) {
    let are_lent = picks.are_on_a_card() || picks.are_in_the_month();
    let pan_keys = (!are_lent).then_some(PAN_KEYS);
    for mut controls in &mut cameras {
        if controls.pan_keys != pan_keys {
            controls.pan_keys = pan_keys;
        }
    }
}

fn configure_edge_pan(
    buttons: Res<ButtonInput<MouseButton>>,
    mut cameras: Query<(&OrbitCamera, &mut OrbitControls)>,
) {
    let selecting = buttons.pressed(MouseButton::Left) || buttons.just_released(MouseButton::Left);
    for (camera, mut controls) in &mut cameras {
        controls.edge_pan = (!selecting && camera.0.distance > CLOSE_VIEW_M).then_some(EDGE_PX);
    }
}

pub(crate) fn add_camera(app: &mut App, no_edge_pan: bool) {
    if no_edge_pan {
        // Home spawns its own camera with the shared default controls.
        app.add_systems(PostUpdate, disable_edge_pan.before(OrbitCameraSystems));
    }
    app.insert_resource(CameraBounds::strait())
        .init_resource::<CoverMap>()
        .init_resource::<ShownHouse>()
        .add_message::<LookAt>();
    app.add_systems(
        OnEnter(AppState::Match),
        move |mut commands: Commands, decks: Res<DeckRects>, mut bounds: ResMut<CameraBounds>| {
            *bounds = CameraBounds::strait();
            commands.init_resource::<PendingLook>();
            commands.spawn(match_camera(&decks, controls(no_edge_pan)));
        },
    )
    .add_systems(OnExit(AppState::Match), |mut commands: Commands| {
        commands.remove_resource::<PendingLook>();
    })
    .add_systems(
        OnEnter(AppState::Home),
        |mut bounds: ResMut<CameraBounds>, look: Res<HomeLook>| {
            *bounds = CameraBounds::table(&look.table);
        },
    )
    .add_systems(
        Last,
        lend_the_arrows_to_what_picks_with_them.run_if(in_state(AppState::Home)),
    )
    .add_systems(
        PostUpdate,
        (
            capture_look.run_if(in_state(AppState::Match)),
            end_rotation.run_if(
                input_just_released(MouseButton::Right)
                    .or_else(|mouse: Res<MouseGestures>| mouse.focus_lost),
            ),
        )
            .before(OrbitCameraSystems)
            .run_if(in_state(AppState::Match).or_else(in_state(AppState::Home))),
    )
    // The orbit controller reads raw mouse input even when a UI target stops propagation.
    .configure_sets(
        PostUpdate,
        OrbitCameraMouse.run_if(crate::input::pointer_reaches_scene),
    )
    .configure_sets(
        PostUpdate,
        OrbitCameraSystems
            .run_if(not(crate::home::on_foot::walking))
            .run_if(pause_closed)
            .run_if(settings_closed())
            .run_if(not(any_with_component::<Dialog>))
            // The rig reads the raw mouse, so it would pan under a dragged window.
            .run_if(no_window_is_dragged),
    )
    .add_systems(
        PostUpdate,
        begin_rotation
            .in_set(OrbitCameraSystems)
            .before(OrbitCameraMouse)
            .run_if(
                in_state(AppState::Match)
                    .and_then(|mouse: Res<MouseGestures>| mouse.start_rotation)
                    .or_else(
                        in_state(AppState::Home)
                            .and_then(input_just_pressed(MouseButton::Right))
                            .and_then(crate::input::pointer_reaches_scene),
                    ),
            ),
    )
    .add_systems(
        PostUpdate,
        (
            move_focus.in_set(OrbitCameraAdjust).before(lock_view),
            clear_deck.in_set(OrbitCameraFloor),
            configure_edge_pan
                .run_if(move || !no_edge_pan)
                .after(OrbitCameraMouse)
                .before(OrbitCameraPan)
                .in_set(OrbitCameraSystems),
        )
            .run_if(in_state(AppState::Match)),
    )
    .add_systems(
        PostUpdate,
        (
            forget_the_eye_at_a_cut,
            // Across the rig's mouse step the orbit's distance changes by the wheel alone.
            note_the_distance
                .in_set(OrbitCameraSystems)
                .before(OrbitCameraMouse),
            note_the_wheel
                .in_set(OrbitCameraSystems)
                .after(OrbitCameraMouse)
                .before(OrbitCameraPan),
            place_home_eye
                .in_set(OrbitCameraSystems)
                .after(OrbitCameraPlace),
        )
            .chain()
            .run_if(in_state(AppState::Home)),
    )
    .add_systems(
        PostUpdate,
        lock_view
            .in_set(OrbitCameraAdjust)
            .before(bevy::camera::CameraUpdateSystems)
            .run_if(in_state(AppState::Match).or_else(in_state(AppState::Home))),
    )
    .add_systems(
        PostUpdate,
        refresh_match_camera_for_window_size
            .before(bevy::camera::CameraUpdateSystems)
            .run_if(in_state(AppState::Match)),
    );
}

fn refresh_match_camera_for_window_size(
    primary_windows: Query<&Window, (With<PrimaryWindow>, Changed<Window>)>,
    mut cameras: Query<(&Camera, &RenderTarget, &mut Projection), With<OrbitCamera>>,
) {
    let Ok(window) = primary_windows.single() else {
        return;
    };
    let physical_size = window.resolution.physical_size();
    for (camera, target, mut projection) in &mut cameras {
        if camera.viewport.is_none()
            && matches!(target, RenderTarget::Window(WindowRef::Primary))
            && camera.computed.target_info.as_ref().is_some_and(|info| {
                info.physical_size != physical_size
                    || info.scale_factor != window.resolution.scale_factor()
            })
        {
            // Bevy's camera_system refreshes target info when Projection changes.
            projection.set_changed();
        }
    }
}

fn begin_rotation(mut cameras: Query<&mut OrbitControls, With<OrbitCamera>>) {
    for mut controls in &mut cameras {
        controls.rotate_button = MouseButton::Right;
    }
}

// End the drag on release or focus loss even while a dialog holds the orbit systems.
fn end_rotation(mut cameras: Query<&mut OrbitControls, With<OrbitCamera>>) {
    for mut controls in &mut cameras {
        controls.rotate_button = ROTATION_OFF;
    }
}

fn capture_look(mut looks: MessageReader<LookAt>, mut pending: ResMut<PendingLook>) {
    // Several fixed steps can send looks in one frame, including the frame that opens Settings.
    if let Some(look) = looks.read().last() {
        pending.0 = Some(*look);
    }
}

#[derive(Component)]
struct ViewState {
    distance: f32,
    following: Option<FollowTarget>,
}

struct FollowTarget {
    id: SquadId,
    selection: Vec<SquadId>,
}

impl Default for ViewState {
    fn default() -> Self {
        Self {
            distance: START_DISTANCE_M,
            following: None,
        }
    }
}

#[derive(SystemParam)]
struct FollowInput<'w, 's> {
    keys: Res<'w, ButtonInput<KeyCode>>,
    buttons: Res<'w, ButtonInput<MouseButton>>,
    motion: Res<'w, AccumulatedMouseMotion>,
    mouse: Res<'w, MouseGestures>,
    windows: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
}

fn move_focus(
    actions: Res<Actions<Action>>,
    selection: Res<Selection>,
    game: Option<Res<Match>>,
    squads: Query<(&SquadView, &Transform)>,
    mut cameras: Query<(&mut OrbitCamera, &OrbitControls, &mut ViewState)>,
    mut pending: ResMut<PendingLook>,
    input: FollowInput,
) {
    let Ok((mut camera, controls, mut state)) = cameras.single_mut() else {
        return;
    };
    if let Some(look) = pending.0.take() {
        state.following = None;
        camera.0.focus = [look.x_m, 0.0, look.y_m];
        camera.0.distance = look.distance_m;
        return;
    }
    let window = input.windows.single().ok();
    let toggle = actions.just_pressed(Action::Follow)
        && !input.mouse.focus_lost
        && window.is_none_or(|window| window.focused);
    if !toggle && state.following.is_none() {
        return;
    }
    // Even a pan clamped by the map bounds releases follow.
    if pan_requested(controls, &input, window) {
        state.following = None;
        return;
    }

    let Some(game) = game else {
        state.following = None;
        return;
    };
    let friendly = |id| game.sim.squad(id).filter(|squad| squad.seat == game.human);
    let target = match &state.following {
        Some(target) if !toggle && target.selection == selection.0 => Some(target.id),
        None if toggle => selection
            .0
            .iter()
            .copied()
            .filter(|&id| friendly(id).is_some())
            .min(),
        _ => None,
    };
    let Some(id) = target.filter(|&id| {
        friendly(id).is_some_and(|squad| matches!(squad.place, Place::Ground { .. }))
    }) else {
        state.following = None;
        return;
    };
    let Some((_, squad)) = squads.iter().find(|(view, _)| view.0 == id) else {
        state.following = None;
        return;
    };
    let feet = squad.transform_point(Vec3::NEG_Y * CAPSULE_VIEW_LIFT_M);
    camera.0.focus = (feet + Vec3::Y * FOLLOW_HEIGHT_M).to_array();
    if state.following.is_none() {
        state.following = Some(FollowTarget {
            id,
            selection: selection.0.clone(),
        });
        camera.0.distance = FOLLOW_DISTANCE_M;
        camera.0.pitch = FOLLOW_PITCH_DEG.to_radians();
        info!("Following squad {} at {:.1} m", id.0, camera.0.distance);
    }
}

fn pan_requested(controls: &OrbitControls, input: &FollowInput, window: Option<&Window>) -> bool {
    let dragging = controls.drag_pan == DragPan::Ground
        && controls
            .pan_button
            .is_some_and(|button| input.buttons.pressed(button));
    if dragging && input.motion.delta != Vec2::ZERO {
        return true;
    }
    let from_keys = controls.pan_keys.map_or(Vec2::ZERO, |pan| {
        let axis = |positive, negative| {
            f32::from(input.keys.pressed(positive) as i8 - input.keys.pressed(negative) as i8)
        };
        Vec2::new(axis(pan.right, pan.left), axis(pan.forward, pan.back))
    });
    let from_edge = controls
        .edge_pan
        .filter(|_| !dragging)
        .zip(window.filter(|window| window.focused))
        .map_or(Vec2::ZERO, |(margin, window)| {
            let cursor = window.cursor_position().map(|at| at.to_array());
            Vec2::from_array(edge_direction(cursor, window.size().to_array(), margin))
        });
    from_keys + from_edge != Vec2::ZERO
}

// Smoothstep in wheel space for free focus height, pitch limits and the near plane.
pub(crate) fn strategy_weight(distance: f32) -> f32 {
    smoothstep(
        ((distance / MIN_ZOOM_M).ln() / (STRATEGY_DISTANCE_M / MIN_ZOOM_M).ln()).clamp(0.0, 1.0),
    )
}

/// Eases `t` from 0 to 1, level at both ends.
fn smoothstep(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// What the Home focus needs to follow the ground of a Table with streets.
#[derive(SystemParam)]
struct TableGround<'w> {
    look: Option<Res<'w, HomeLook>>,
    time: Res<'w, Time>,
    reduced: Option<Res<'w, ReduceMotion>>,
}

impl TableGround<'_> {
    /// The height of the focus this frame: on the ground with Reduce Motion, else closer to it.
    fn focus_height(&self, orbit: &Orbit) -> f32 {
        let [x, height, z] = orbit.focus;
        let look = self
            .look
            .as_ref()
            .expect("the Table's bounds come from Home's look");
        let ground = look.table.ground_height_m([x, z]);
        if self.reduced.as_ref().is_some_and(|reduced| reduced.on()) {
            ground
        } else {
            let dt = self.time.delta_secs();
            ease_height(height, ground, FOCUS_HEIGHT_SPEED * orbit.distance * dt, dt)
        }
    }
}

fn ease_height(from: f32, to: f32, most_m: f32, dt: f32) -> f32 {
    let next = from + ((to - from) * response(FOCUS_HEIGHT_RATE, dt)).clamp(-most_m, most_m);
    if (to - next).abs() < FOCUS_HEIGHT_REACHED_M {
        to
    } else {
        next
    }
}

fn hold_table_angles(orbit: &mut Orbit) {
    orbit.pitch = orbit.pitch.clamp(orbit.min_pitch, orbit.max_pitch);
    orbit.cancel_turn();
}

fn lock_view(
    bounds: Res<CameraBounds>,
    ground: TableGround,
    decks: Option<Res<DeckRects>>,
    surfaces: Query<(&DeckSurface, &Transform)>,
    mut cameras: Query<(&mut OrbitCamera, Option<&mut ViewState>, &mut Projection)>,
) {
    let corners @ [low, high] = bounds.corners();
    for (mut camera, state, projection) in &mut cameras {
        let mut orbit = camera.0;
        orbit.focus_bounds = Some(corners);
        orbit.focus[0] = orbit.focus[0].clamp(low[0], high[0]);
        orbit.focus[2] = orbit.focus[2].clamp(low[1], high[1]);
        orbit.distance = orbit.distance.clamp(orbit.min_distance, orbit.max_distance);

        match (bounds.focus_alt_m, state) {
            (FocusAlt::Fixed(altitude), _) => {
                orbit.focus[1] = altitude;
                hold_table_angles(&mut orbit);
            }
            (FocusAlt::TableGround, _) => {
                orbit.focus[1] = ground.focus_height(&orbit);
                hold_table_angles(&mut orbit);
            }
            (FocusAlt::NearestDeck, Some(state)) => {
                constrain_battle_view(&mut orbit, state, projection, decks.as_deref(), &surfaces);
            }
            (FocusAlt::NearestDeck, None) => {}
        }
        if orbit != camera.0 {
            camera.0 = orbit;
        }
    }
}

fn constrain_battle_view(
    orbit: &mut Orbit,
    mut state: Mut<ViewState>,
    mut projection: Mut<Projection>,
    decks: Option<&DeckRects>,
    surfaces: &Query<(&DeckSurface, &Transform)>,
) {
    let weight = strategy_weight(orbit.distance);
    if state.distance != orbit.distance {
        let angle = |close: f32, far: f32| (close + (far - close) * weight).to_radians();
        orbit.min_pitch = angle(CLOSE_MIN_PITCH_DEG, MIN_PITCH_DEG);
        orbit.max_pitch = angle(CLOSE_MAX_PITCH_DEG, MAX_PITCH_DEG);
        orbit.pitch = if state.following.is_some() {
            orbit.pitch.clamp(orbit.min_pitch, orbit.max_pitch)
        } else {
            angle(CLOSE_PITCH_DEG, PITCH_DEG)
        };
        state.distance = orbit.distance;
        if let Projection::Perspective(lens) = &mut *projection {
            lens.near = mix(NEAR_M, STRATEGY_NEAR_M, weight);
        }
    }
    if state.following.is_none() {
        let [x, _, z] = orbit.focus;
        let height = surface_height(surfaces, x, z).or_else(|| {
            let decks = &decks?.all;
            (!decks.is_empty()).then(|| nearest_deck(x, z, decks).alt)
        });
        if let Some(deck) = height {
            orbit.focus[1] = deck + CLOSE_FOCUS_HEIGHT_M * (1.0 - weight);
        }
    }
}

fn clear_deck(surfaces: Query<(&DeckSurface, &Transform)>, mut cameras: Query<&mut OrbitView>) {
    for mut view in &mut cameras {
        let [x, _, z] = view.eye();
        keep_above(&mut view, surface_height(&surfaces, x, z), CLEARANCE_M);
    }
}

/// Keeps the eye `clearance_m` above `floor`, or exactly on its orbit where there is none.
fn keep_above(view: &mut OrbitView, floor: Option<f32>, clearance_m: f32) {
    view.clearance = floor.map(|_| clearance_m);
    if let Some(height) = floor {
        view.floor = height;
    }
}

/// The height the eye has to clear at `at_m`: a roof's over its building, easing down to the
/// building's foot over the last `ROOF_APPROACH_M` outside it. None away from every building.
fn roof_floor(roofs: impl Iterator<Item = Roof>, at_m: [f32; 2]) -> Option<f32> {
    roofs
        .filter_map(|roof| {
            let nearness = 1.0 - roof.outside_m(at_m) / ROOF_APPROACH_M;
            (nearness > 0.0).then(|| mix(roof.foot_alt_m, roof.alt_m, smoothstep(nearness)))
        })
        .max_by(f32::total_cmp)
}

/// The height the eye keeps over at `at`: that of the city's `map`, and of the shelves the player
/// has built in it, which no file of the city holds.
fn city_floor(map: &HeightMap, shelves: &[Roof], at: Vec3) -> Option<f32> {
    shelves
        .iter()
        .map(|shelf| cover_map::height_beside_m(shelf.alt_m, shelf.outside_m([at.x, at.z])))
        .chain(map.height_m(at))
        .max_by(f32::total_cmp)
}

/// What the Home eye keeps over.
#[derive(SystemParam)]
struct HomeSolids<'w> {
    look: Res<'w, HomeLook>,
    cover: Res<'w, CoverMap>,
    game: Option<Res<'w, HomeGame>>,
    house: Res<'w, ShownHouse>,
    mode: Res<'w, HomeMode>,
}

impl HomeSolids<'_> {
    /// The roofs of the built Garden shelves. The Rock City view shows none (`art/city/hide.rs`).
    fn shelf_roofs(&self) -> Vec<Roof> {
        let table = &self.look.table;
        let extent = self.house.built_extent(table);
        self.game
            .iter()
            .filter(|_| *self.mode != HomeMode::RockCity)
            .flat_map(|game| &game.sim.ledger().shelves)
            .filter(|shelf| shelf.built)
            .map(|shelf| table.built_shelf_roof(shelf.plot, extent))
            .collect()
    }
}

/// Exercise the same eye position, roof easing and clearance as the live Home camera while the
/// city's own height map is not read.
#[cfg(test)]
pub(crate) fn assert_close_view_clear(table: &TableLayout, name: &str, at: [i32; 2]) {
    let mut orbit = crate::home::layout::table_orbit(table);
    let [x, z] = at.map(|m| m as f32);
    orbit.focus = [x, table.ground_height_m([x, z]), z];
    orbit.distance = PROBE_M;
    let [x, y, z] = orbit.eye();
    let floor = roof_floor(table.roofs(), [x, z]).expect("the probe must exercise a roof");
    assert!(
        y >= floor + ROOF_CLEARANCE_M,
        "{name} at {at:?}: eye {y} m over ({x}, {z}) must clear roof floor {floor} m"
    );
}

/// What the Home eye carries from frame to frame.
#[derive(Component, Default)]
pub(crate) struct HomeEye {
    before_wheel_m: Option<f32>,
    /// The logarithm of the shown distance over the orbit's.
    zoom_lag: f32,
    last: Option<Stood>,
}

#[cfg(test)]
impl HomeEye {
    /// An eye that has risen over something and still follows the wheel.
    pub(crate) fn risen() -> Self {
        Self {
            before_wheel_m: None,
            zoom_lag: 0.5,
            last: Some(Stood {
                focus: Vec3::ZERO,
                place: Vec3::ZERO,
                back: Vec3::Y,
                rise_m: 10.0,
                speed: Speed::default(),
            }),
        }
    }

    pub(crate) fn remembers_nothing(&self) -> bool {
        self.before_wheel_m.is_none() && self.zoom_lag == 0.0 && self.last.is_none()
    }
}

/// Where the Home eye stood a frame ago.
#[derive(Clone, Copy)]
struct Stood {
    focus: Vec3,
    /// The eye's place on its orbit.
    place: Vec3,
    /// From the focus to the orbit's eye, per metre of distance.
    back: Vec3,
    rise_m: f32,
    speed: Speed,
}

/// The speed of the eye's pan and turn, smoothed by two equal low passes in a row. A mouse reports
/// less often than most screens draw, and the speed of one frame alone, now zero and now twice too
/// high, would shake the picture.
#[derive(Clone, Copy, Default)]
struct Speed {
    passes: [Vec3; 2],
}

impl Speed {
    /// The speed after the eye moved `moved_m` in `dt` seconds. Of a steady movement it is the
    /// same however the time is cut into frames.
    fn after(self, moved_m: Vec3, dt: f32) -> Self {
        if dt <= 0.0 {
            return self;
        }
        let rate = 2.0 / SPEED_LAG_S;
        let keep = 1.0 - response(rate, dt);
        let steady = moved_m / dt;
        let [first, second] = self.passes.map(|pass| pass - steady);
        Self {
            passes: [
                steady + first * keep,
                steady + (second + first * (rate * dt)) * keep,
            ],
        }
    }

    fn metres_per_s(self) -> Vec3 {
        self.passes[1]
    }
}

/// The orbit of the Home eye this frame.
#[derive(Clone, Copy)]
struct Orbiting {
    focus: Vec3,
    eye: Vec3,
    back: Vec3,
    zoom_lag: f32,
}

impl Orbiting {
    /// The eye's place on the orbit, `seconds` from now, as the picture closes in on the wheel.
    fn place_in(self, seconds: f32) -> Vec3 {
        let lag = self.zoom_lag * (1.0 - response(WHEEL_RATE, seconds));
        self.eye + (self.eye - self.focus) * lag.exp_m1()
    }
}

/// The metres the eye stands over its place on the orbit, so that it stays over `floor`: it climbs
/// ahead of what it moves toward at `velocity` and comes down behind it, turning the view no faster
/// than `TURN_RATE`. Where only that limit and the floor disagree, the floor wins, unless the eye
/// has not moved: then the floor is a new map, and the eye climbs to it as to anything ahead, no
/// lower meanwhile than the old floor held it there. With no `from`, the frame before, it stands
/// on the floor at once.
fn rise(
    orbit: Orbiting,
    from: Option<Stood>,
    velocity: Vec3,
    floor: impl Fn(Vec3) -> Option<f32>,
    dt: f32,
) -> f32 {
    let short = |at: Vec3| floor(at).map_or(0.0, |floor_m| floor_m - at.y);
    let place = orbit.place_in(0.0);
    let least = short(place).max(0.0);
    let Some(last) = from else {
        return least;
    };
    let speed = climbing_speed(orbit.focus, place + Vec3::Y * last.rise_m);
    // What the way ahead asks for, less what can still be climbed before the eye is there.
    let wanted = (1..=LOOKS)
        .map(|look| f32::from(look) * LOOK_AHEAD_S / f32::from(LOOKS))
        .map(|seconds| short(orbit.place_in(seconds) + velocity * seconds) - speed * seconds)
        .fold(least, f32::max);
    let held_m = if place == last.place {
        least.min(last.rise_m)
    } else {
        least
    };
    eased_rise(last.rise_m, wanted, speed * dt, dt).max(held_m)
}

/// The metres a second the eye may climb or come down and still turn the view by `TURN_RATE`.
fn climbing_speed(focus: Vec3, eye: Vec3) -> f32 {
    let reach_m = focus.distance(eye).max(0.5);
    // Almost straight over the focus a climb hardly turns the view, so the level part has a floor.
    let level_m = focus.xz().distance(eye.xz()).max(0.3 * reach_m);
    TURN_RATE * reach_m * reach_m / level_m
}

/// How far the pan and the turn moved the eye since `last`. The wheel's way is known, so it is not
/// guessed here.
fn moved_since(orbit: Orbiting, last: Stood) -> Vec3 {
    let shown_m = orbit.focus.distance(orbit.place_in(0.0));
    orbit.focus - last.focus + (orbit.back - last.back) * shown_m
}

fn eased_rise(from: f32, to: f32, most_m: f32, dt: f32) -> f32 {
    let rate = if from < to { CLIMB_RATE } else { SINK_RATE };
    let next = from + ((to - from) * response(rate, dt)).clamp(-most_m, most_m);
    if (to - next).abs() < RISE_ARRIVED_M {
        to
    } else {
        next
    }
}

fn note_the_distance(mut cameras: Query<(&OrbitCamera, &mut HomeEye)>) {
    for (camera, mut eye) in &mut cameras {
        eye.before_wheel_m = Some(camera.0.distance);
    }
}

/// Leaves the picture where it was as the wheel moves the orbit, for `place_home_eye` to follow.
fn note_the_wheel(mut cameras: Query<(&OrbitCamera, &mut HomeEye)>) {
    for (camera, mut eye) in &mut cameras {
        if let Some(before_m) = eye.before_wheel_m.take() {
            eye.zoom_lag += (before_m / camera.0.distance).ln();
        }
    }
}

/// Places the Home eye: straight over its place on the orbit, over the city's height map and the
/// built shelves, or over the roof boxes while there is no map.
fn place_home_eye(
    time: Res<Time>,
    reduced: Option<Res<ReduceMotion>>,
    solids: HomeSolids,
    mut cameras: Query<(&OrbitCamera, &OrbitView, &mut HomeEye, &mut Transform)>,
) {
    let dt = time.delta_secs();
    let shelves = solids.shelf_roofs();
    let reduced = reduced.is_some_and(|reduced| reduced.on());
    for (camera, view, mut eye, mut transform) in &mut cameras {
        let lag = eye.zoom_lag * (1.0 - response(WHEEL_RATE, dt));
        eye.zoom_lag = if reduced || lag.abs() < WHEEL_ARRIVED {
            0.0
        } else {
            lag
        };
        let [focus, on_orbit] = [view.focus(), view.eye()].map(Vec3::from_array);
        let orbit = Orbiting {
            focus,
            eye: on_orbit,
            back: (on_orbit - focus) / camera.0.distance,
            zoom_lag: eye.zoom_lag,
        };
        let speed = eye.last.map_or_else(Speed::default, |last| {
            last.speed.after(moved_since(orbit, last), dt)
        });
        let rise_m = match solids.cover.standing() {
            Some(map) => {
                let from = eye.last.filter(|_| !reduced);
                let velocity = speed.metres_per_s();
                rise(
                    orbit,
                    from,
                    velocity,
                    |at| city_floor(map, &shelves, at),
                    dt,
                )
            }
            None => {
                let over_the_roofs = |at: Vec3| {
                    let roofs = solids.look.table.roofs().chain(shelves.iter().copied());
                    roof_floor(roofs, [at.x, at.z]).map(|roof_m| roof_m + ROOF_CLEARANCE_M)
                };
                rise(orbit, None, Vec3::ZERO, over_the_roofs, dt)
            }
        };
        eye.last = Some(Stood {
            focus,
            place: orbit.place_in(0.0),
            back: orbit.back,
            rise_m,
            speed,
        });
        let at = orbit.place_in(0.0) + Vec3::Y * rise_m;
        transform.set_if_neq(Transform::from_translation(at).looking_at(focus, Vec3::Y));
    }
}

/// A look elsewhere, or another Home view, is a cut: the eye does not travel there.
fn forget_the_eye_at_a_cut(
    mut looks: MessageReader<LookAt>,
    mode: Res<HomeMode>,
    mut cameras: Query<&mut HomeEye>,
) {
    if looks.read().count() > 0 || mode.is_changed() {
        for mut eye in &mut cameras {
            *eye = HomeEye::default();
        }
    }
}

fn surface_height(surfaces: &Query<(&DeckSurface, &Transform)>, x: f32, z: f32) -> Option<f32> {
    surfaces
        .iter()
        .filter_map(|(deck, transform)| deck.height_at(transform, x, z))
        .max_by(f32::total_cmp)
}

#[cfg(test)]
pub(crate) mod wheel_tests {
    use bevy::{
        camera::NormalizedRenderTarget,
        input::{
            mouse::{MouseScrollUnit, MouseWheel},
            touch::TouchPhase,
        },
        picking::{
            backend::HitData,
            events::{Pointer, PointerScroll},
            hover::HoverMap,
            pointer::{Location, PointerId},
        },
        prelude::*,
        window::WindowRef,
    };
    use gt_camera::OrbitCamera;

    fn mouse_hit() -> HitData {
        HitData::new(Entity::PLACEHOLDER, 0.0, None, None)
    }

    /// The wheel as the app gets it: the camera's message and picking's event on `under`.
    pub(crate) fn wheel_over(
        app: &mut App,
        window: Entity,
        under: Entity,
        unit: MouseScrollUnit,
        amount: f32,
    ) {
        app.world_mut().write_message(MouseWheel {
            unit,
            x: 0.0,
            y: amount,
            window,
            phase: TouchPhase::Moved,
        });
        let mut hover = app.world_mut().resource_mut::<HoverMap>();
        hover.insert(
            PointerId::Mouse,
            [(under, mouse_hit())].into_iter().collect(),
        );
        let target = WindowRef::Entity(window).normalize(None).unwrap();
        let location = Location {
            target: NormalizedRenderTarget::Window(target),
            position: Vec2::ZERO,
        };
        app.world_mut().trigger(PointerScroll {
            entity: under,
            pointer: Pointer::new(PointerId::Mouse, location),
            unit,
            x: 0.0,
            y: amount,
            hit: mouse_hit(),
            phase: TouchPhase::Moved,
        });
        app.update();
    }

    pub(crate) fn camera_distance(app: &mut App) -> f32 {
        let world = app.world_mut();
        let mut cameras = world.query::<&OrbitCamera>();
        cameras.single(world).unwrap().0.distance
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use af_cards::use_row::Area;
    use af_home::{ids::BenchId, rate::FIXED_STEPS_PER_HOME_TICK};
    use bevy::asset::AssetApp;
    use bevy::input::ButtonState;
    use bevy::input::mouse::{MouseMotion, MouseScrollUnit, MouseWheel};
    use bevy::input::touch::TouchPhase;
    use bevy::render::{camera::camera_system, texture::ManualTextureViews};
    use bevy::time::TimeUpdateStrategy;
    use bevy::window::{
        CursorGrabMode, CursorOptions, PrimaryWindow, WindowCreated, WindowEvent, WindowFocused,
        WindowResized, WindowScaleFactorChanged,
    };
    use gt_settings::{OpenSettings, SettingsOpen};

    use super::*;
    use crate::home::{
        cards::card_homes::quiet_say_sim,
        driver::HomeSpeed,
        ground::StreetGrid,
        layout::{Place as TablePlace, builtin_table, table_orbit},
        trial_card::trial_homes::trial_and_call_sim,
    };
    use crate::input::add_mouse_gestures;
    use crate::pick::tests::DECKS;
    use crate::tests::{Scratch, base_app, key, launch_app_with, mouse, shift_right_drag, tap};
    use crate::widgets::ui_fixtures::hold_a_window;

    #[test]
    fn city_walk_arrival_requires_exact_observed_focus_and_distance() {
        let mut orbit = table_orbit(&builtin_table());
        let flight = CityFlight {
            key: "terrace_ne".to_owned(),
            target: LookAt {
                x_m: 101.0,
                y_m: -210.0,
                distance_m: 40.0,
            },
        };
        orbit.focus = [101.0, 7.5, -210.0];
        orbit.distance = 40.0;
        assert_eq!(
            flight.arrival(&orbit).as_deref(),
            Some("Home arrived terrace_ne x=101 y=-210 distance=40")
        );
        orbit.focus[0] += 0.1;
        assert_eq!(flight.arrival(&orbit), None);
        orbit.focus[0] = 101.0;
        orbit.focus[2] += 0.1;
        assert_eq!(flight.arrival(&orbit), None);
        orbit.focus[2] = -210.0;
        orbit.distance += 0.1;
        assert_eq!(flight.arrival(&orbit), None);
    }

    fn setup_app(scratch: &Scratch, home: IslandId) -> App {
        let mut app = base_app(scratch, &[]);
        app.init_resource::<Selection>()
            .add_message::<LookAt>()
            .insert_state(AppState::Match)
            .insert_resource(DeckRects {
                all: DECKS.to_vec(),
                home,
            });
        add_camera(&mut app, false);
        add_mouse_gestures(&mut app);
        app
    }

    fn app(scratch: &Scratch, home: IslandId) -> App {
        let mut app = setup_app(scratch, home);
        app.update();
        app.update();
        app
    }

    fn home_app(scratch: &Scratch) -> App {
        let save = scratch.0.join("home-save.ron");
        let flags = ["--home", "--new", "--home-save", save.to_str().unwrap()];
        let mut app = launch_app_with(scratch, &flags, |_| {});
        assert_eq!(
            app.world().resource::<State<AppState>>().get(),
            &AppState::Loading
        );
        assert_eq!(
            *app.world().resource::<CameraBounds>(),
            CameraBounds::strait()
        );
        app.update();
        assert_eq!(
            app.world().resource::<State<AppState>>().get(),
            &AppState::Home
        );
        app
    }

    fn camera_target_size(app: &mut App) -> UVec2 {
        let world = app.world_mut();
        world
            .query_filtered::<&Camera, With<OrbitCamera>>()
            .single(world)
            .unwrap()
            .computed
            .target_info
            .as_ref()
            .unwrap()
            .physical_size
    }

    fn orbit(app: &mut App) -> Orbit {
        let world = app.world_mut();
        world.query::<&OrbitCamera>().single(world).unwrap().0
    }

    fn placed_eye(app: &mut App) -> Vec3 {
        let world = app.world_mut();
        world
            .query_filtered::<&Transform, With<OrbitCamera>>()
            .single(world)
            .unwrap()
            .translation
    }

    /// Orbits the Home camera at 40 m with its eye over `at_m`, and gives the eye as placed.
    fn home_eye_over(app: &mut App, at_m: [f32; 2], pitch_deg: f32) -> Vec3 {
        let mut view = orbit(app);
        view.distance = 40.0;
        view.pitch = pitch_deg.to_radians();
        view.focus = [at_m[0], view.focus[1], at_m[1]];
        let [x, _, z] = view.eye();
        view.focus[0] += at_m[0] - x;
        view.focus[2] += at_m[1] - z;
        let world = app.world_mut();
        let mut cameras = world.query::<&mut OrbitCamera>();
        cameras.single_mut(world).unwrap().0 = view;
        app.update();
        let eye = placed_eye(app);
        assert!(eye.xz().abs_diff_eq(Vec2::from(at_m), 0.01), "{eye}");
        eye
    }

    fn drag_frame(app: &mut App) {
        app.world_mut().write_message(MouseMotion {
            delta: Vec2::new(40.0, 25.0),
        });
        app.update();
    }

    fn wheel(app: &mut App, lines: f32) {
        write_wheel(app, lines);
        app.update();
    }

    fn write_wheel(app: &mut App, lines: f32) {
        app.world_mut().write_message(MouseWheel {
            unit: MouseScrollUnit::Line,
            x: 0.0,
            y: lines,
            window: Entity::PLACEHOLDER,
            phase: TouchPhase::Moved,
        });
    }

    fn hold_key(app: &mut App, code: KeyCode) {
        key(app, code, ButtonState::Pressed);
        app.update();
        app.update();
        key(app, code, ButtonState::Released);
        app.update();
    }

    fn follow_app(scratch: &Scratch) -> App {
        let mut app = app(scratch, IslandId(0));
        let args = [
            "aetherfall",
            "--scenario",
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../data/scenarios/plateau_firefight.ron"
            ),
        ]
        .map(str::to_owned);
        let game = crate::driver::build_match(&crate::args::parse(&args).unwrap()).unwrap();
        app.insert_resource(game);
        app
    }

    fn spawn_squad_view(app: &mut App, id: SquadId, x: f32) -> Entity {
        app.world_mut()
            .spawn((SquadView(id), Transform::from_xyz(x, 463.0, 0.0)))
            .id()
    }

    fn move_squad_view(app: &mut App, squad: Entity, x: f32) {
        app.world_mut()
            .get_mut::<Transform>(squad)
            .unwrap()
            .translation
            .x = x;
        app.update();
    }

    #[test]
    fn reentering_match_leaves_one_camera() {
        let scratch = Scratch::new("camera-reenter-match");
        let mut app = app(&scratch, IslandId(0));
        let mut cameras = app.world_mut().query::<&OrbitCamera>();
        assert_eq!(cameras.iter(app.world()).count(), 1);

        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Results);
        app.update();
        assert_eq!(cameras.iter(app.world()).count(), 0);

        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Match);
        app.update();
        assert_eq!(cameras.iter(app.world()).count(), 1);
    }

    #[test]
    fn the_table_view_starts_at_the_shipped_frame_facing_north() {
        let scratch = Scratch::new("camera-table-start");
        let mut app = home_app(&scratch);
        let start = table_orbit(&builtin_table());
        let expected_focus = [0.0, 1_600.0, 200.0];
        let expected_distance = 970.0;
        let expected_pitch = 60.0_f32.to_radians();
        assert_eq!(start.focus, expected_focus);
        assert_eq!(start.distance, expected_distance);
        assert_eq!(start.yaw, 0.0);
        assert_eq!(start.pitch, expected_pitch);
        assert_eq!(orbit(&mut app), start);

        let (sin, cos) = expected_pitch.sin_cos();
        let world = app.world_mut();
        let eye = world
            .query_filtered::<&Transform, With<OrbitCamera>>()
            .single(world)
            .unwrap()
            .translation;
        let offset = eye - Vec3::from_array(expected_focus);
        assert!(offset.abs_diff_eq(expected_distance * Vec3::new(0.0, sin, cos), 1e-3));
    }

    #[test]
    fn the_focus_stays_on_the_table_deck() {
        let scratch = Scratch::new("camera-table-clamps");
        let mut app = home_app(&scratch);
        let bounds = *app.world().resource::<CameraBounds>();
        assert_eq!(bounds.corners(), [[-600.0, -400.0], [600.0, 400.0]]);
        assert_eq!(bounds.focus_alt_m, FocusAlt::Fixed(1_600.0));
        let world = app.world_mut();
        world.remove_resource::<DeckRects>();
        let mut cameras = world.query::<&mut OrbitCamera>();
        for (focus, distance, clamped_focus, clamped_distance) in [
            ([5_000.0, 0.0, 5_000.0], 1.0, [600.0, 1_600.0, 400.0], 5.0),
            (
                [-5_000.0, 0.0, -5_000.0],
                3_000.0,
                [-600.0, 1_600.0, -400.0],
                2_400.0,
            ),
        ] {
            let mut camera = cameras.single_mut(app.world_mut()).unwrap();
            camera.0.focus = focus;
            camera.0.focus_bounds = Some(FOCUS_BOUNDS);
            camera.0.distance = distance;
            camera.0.yaw = 0.25;
            camera.0.pitch = 0.5;
            camera.0.pending_turn = 0.2;
            app.update();
            let view = orbit(&mut app);
            assert_eq!(view.focus, clamped_focus);
            assert_eq!(view.focus_bounds, Some(bounds.corners()));
            assert_eq!(view.distance, clamped_distance);
            assert_eq!(view.yaw, 0.25);
            assert_eq!(view.pitch, 0.5);
            assert_eq!(view.pending_turn, 0.0);
        }
    }

    #[test]
    fn the_wheel_stops_at_5_and_2400_m_at_home() {
        let scratch = Scratch::new("camera-table-zoom");
        let mut app = home_app(&scratch);
        for (lines, limit_m) in [(100.0, 5.0), (-100.0, 2_400.0)] {
            wheel(&mut app, lines);
            let view = orbit(&mut app);
            assert_eq!(view.distance, limit_m);
            assert_eq!(view.pitch, PITCH_DEG.to_radians());
        }
    }

    /// The distance from the eye to a corner of the near plane of a picture `aspect` wide.
    fn near_corner_m(lens: &PerspectiveProjection, aspect: f32) -> f32 {
        let half_height = (0.5 * lens.fov).tan();
        lens.near * Vec3::new(half_height * aspect, half_height, 1.0).length()
    }

    /// The least distance the city's map keeps between the eye and a face: the way to a lone point
    /// at the far corner of its cell, from the nearest place on or over the map.
    fn least_room_m() -> f32 {
        let tip = Vec3::new(0.499, 0.0, 0.499);
        let low = tip - Vec3::splat(0.001);
        let cover = CoverMap::of_boxes(&[(low.into(), tip.into())]);
        let map = cover.standing().unwrap();
        let steps = -150..=150_i16;
        steps
            .clone()
            .flat_map(|east| steps.clone().map(move |south| (east, south)))
            .map(|(east, south)| {
                let off = Vec2::new(f32::from(east), f32::from(south)) * 0.005;
                let at = tip + Vec3::new(off.x, 0.0, off.y);
                let over_m = (map.height_m(at).unwrap() - tip.y).max(0.0);
                Vec3::new(off.x, over_m, off.y).length()
            })
            .fold(f32::MAX, f32::min)
    }

    // A smaller near plane is no way out: Bevy's ambient shading shifts its depth by a fixed step,
    // which grows in metres as the near plane shrinks and takes the shade from the foot of walls.
    #[test]
    fn the_home_near_plane_stays_inside_the_maps_least_room_at_both_zoom_limits() {
        let scratch = Scratch::new("camera-table-near");
        let room_m = least_room_m();
        let mut app = home_app(&scratch);
        for lines in [100.0, -100.0] {
            wheel(&mut app, lines);
            let world = app.world_mut();
            let mut lenses = world.query_filtered::<&Projection, With<OrbitCamera>>();
            let Projection::Perspective(lens) = lenses.single(world).unwrap() else {
                panic!("expected a perspective Home camera");
            };
            assert_eq!(lens.near, STRATEGY_NEAR_M);
            assert!(near_corner_m(lens, 32.0 / 9.0) < room_m, "{room_m} m");
        }
    }

    #[test]
    fn a_home_drag_pans_in_proportion_to_the_zoom() {
        let scratch = Scratch::new("camera-table-pan-rate");
        let mut app = home_app(&scratch);
        for lines in [100.0, -100.0] {
            wheel(&mut app, lines);
            let before = orbit(&mut app);
            mouse(&mut app, MouseButton::Middle, ButtonState::Pressed);
            drag_frame(&mut app);
            let moved_m = before.focus[0] - orbit(&mut app).focus[0];
            assert!((moved_m / before.distance - 0.04).abs() < 0.0001);
            mouse(&mut app, MouseButton::Middle, ButtonState::Released);
            app.update();
        }
    }

    #[test]
    fn the_closest_home_eye_stays_2_m_above_the_roofs() {
        let scratch = Scratch::new("camera-table-roofs");
        let mut app = home_app(&scratch);
        let table = builtin_table();
        let weigh_house = table.place_box(TablePlace::WeighHouse);
        let hall = table.place_box(TablePlace::BenchHall(BenchId(0)));
        let window_box = [60, 160];
        assert!(table.window_boxes.contains(&window_box));
        for (centre_m, [_, _, height_m], pitch_deg) in [
            (weigh_house.centre_m, weigh_house.size_m, PITCH_DEG),
            (hall.centre_m, hall.size_m, 12.0),
            (window_box, table.window_box_size_m, 12.0),
        ] {
            let eye = home_eye_over(&mut app, centre_m.map(|metres| metres as f32), pitch_deg);
            let roof_m = (table.deck.top_alt_m + height_m) as f32;
            assert!(orbit(&mut app).eye()[1] < roof_m, "nothing to clear");
            assert!(eye.y >= roof_m + 2.0, "{eye} over a roof at {roof_m}");
        }
    }

    #[test]
    fn the_home_eye_rises_smoothly_over_the_weigh_houses_edge() {
        let scratch = Scratch::new("camera-table-edge");
        let mut app = home_app(&scratch);
        for pitch_deg in [PITCH_DEG, 12.0] {
            // The east wall is at 100 m.
            let heights: Vec<f32> = (0..=30_u8)
                .map(|step| [120.0 - f32::from(step), -60.0])
                .map(|at_m| home_eye_over(&mut app, at_m, pitch_deg).y)
                .collect();
            assert_eq!(heights[0], orbit(&mut app).eye()[1]);
            assert_eq!(heights[30], 1_642.0);
            for pair in heights.windows(2) {
                assert!((pair[1] - pair[0]).abs() <= 5.0, "{pair:?}");
            }
        }
    }

    #[test]
    fn the_home_eye_keeps_its_orbit_over_the_plaza() {
        let scratch = Scratch::new("camera-table-plaza");
        let mut app = home_app(&scratch);
        let plaza_m = builtin_table().town_anchors.plaza.centre_m;
        for pitch_deg in [PITCH_DEG, 12.0] {
            let eye = home_eye_over(&mut app, plaza_m.map(|metres| metres as f32), pitch_deg);
            assert_eq!(eye.to_array(), orbit(&mut app).eye());
        }
    }

    #[test]
    fn the_roof_floor_eases_to_the_deck_15_m_out_and_follows_the_tallest_roof() {
        let mut table = builtin_table();
        for (x, floor) in [
            (40.0, Some(1_640.0)),
            (100.0, Some(1_640.0)),
            (107.5, Some(1_620.0)),
            (115.0, None),
        ] {
            assert_eq!(roof_floor(table.roofs(), [x, -60.0]), floor, "at {x}");
        }
        let beside_the_wall = [104.0, -60.0];
        let floor = roof_floor(table.roofs(), beside_the_wall);
        table.window_boxes = vec![[110, -60]];
        assert_eq!(roof_floor(table.roofs(), beside_the_wall), floor);
        assert_eq!(roof_floor(table.roofs(), [116.0, -60.0]), Some(1_610.0));
    }

    fn raise_the_weigh_house(table: &mut TableLayout) {
        for box_ in &mut table.places {
            if box_.place == TablePlace::WeighHouse {
                box_.foot_cm = 1_000;
            }
        }
    }

    #[test]
    fn the_home_eye_stays_2_m_above_the_roof_of_a_raised_place() {
        let scratch = Scratch::new("camera-raised-roof");
        let mut app = home_app(&scratch);
        raise_the_weigh_house(&mut app.world_mut().resource_mut::<HomeLook>().table);
        // Its roof is 40 m over its foot, at 1,650 m.
        let eye = home_eye_over(&mut app, [40.0, -60.0], PITCH_DEG);
        assert_eq!(eye.y, 1_652.0);
    }

    #[test]
    fn the_roof_floor_eases_to_the_foot_of_a_raised_place() {
        let mut table = builtin_table();
        raise_the_weigh_house(&mut table);
        // Half of the way between the foot at 1,610 m and the roof at 1,650 m.
        assert_eq!(roof_floor(table.roofs(), [107.5, -60.0]), Some(1_630.0));
    }

    /// Home over a street 13 m higher east of the middle line than west of it, its focus on the
    /// low side.
    fn home_app_at_a_jump(scratch: &Scratch) -> App {
        let mut app = home_app(scratch);
        let streets: Vec<_> = (0..40 * 20)
            .map(|cell| Some(if cell % 40 < 20 { 0.0 } else { 13.0 }))
            .collect();
        let mut look = app.world_mut().resource_mut::<HomeLook>();
        look.table.street_grid = Some(StreetGrid::new([-20, 190], 40, &streets).unwrap());
        let bounds = CameraBounds::table(&look.table);
        app.insert_resource(bounds);
        assert_eq!(focus_height_over(&mut app, [-5.0, 200.0]), 1_600.0);
        app
    }

    /// Moves the focus level to `at_m`, as a pan does, and gives its height after one frame.
    fn focus_height_over(app: &mut App, at_m: [f32; 2]) -> f32 {
        let world = app.world_mut();
        let mut cameras = world.query::<&mut OrbitCamera>();
        let mut camera = cameras.single_mut(world).unwrap();
        camera.0.focus = [at_m[0], camera.0.focus[1], at_m[1]];
        app.update();
        orbit(app).focus[1]
    }

    /// The seconds the focus takes over the 13 m jump, in steps of at most `largest_step_m`.
    fn seconds_over_the_jump(frames_per_second: u16, largest_step_m: f32) -> f32 {
        let scratch = Scratch::new(&format!("camera-jump-{frames_per_second}"));
        let mut app = home_app_at_a_jump(&scratch);
        let frame_s = 1.0 / f32::from(frames_per_second);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
            frame_s,
        )));
        let mut height = 1_600.0;
        for frame in 1..=10 * frames_per_second {
            let next = focus_height_over(&mut app, [5.0, 200.0]);
            let step = next - height;
            assert!((0.0..=largest_step_m).contains(&step), "a step of {step} m");
            if next == 1_613.0 {
                return f32::from(frame) * frame_s;
            }
            height = next;
        }
        panic!("the focus stays at {height} m");
    }

    #[test]
    fn the_home_focus_crosses_a_13_m_jump_calmly_and_as_fast_at_any_frame_rate() {
        let slow = seconds_over_the_jump(30, 1.63);
        let fast = seconds_over_the_jump(144, 0.36);
        assert!((slow - fast).abs() <= 1.0 / 30.0, "{slow} s and {fast} s");
    }

    #[test]
    fn reduce_motion_sets_the_home_focus_on_the_ground_at_once() {
        let scratch = Scratch::new("camera-jump-reduced");
        let mut app = home_app_at_a_jump(&scratch);
        app.insert_resource(ReduceMotion {
            setting: true,
            forced: false,
        });
        assert_eq!(focus_height_over(&mut app, [5.0, 200.0]), 1_613.0);
    }

    #[test]
    fn a_home_look_lands_on_the_ground_at_once() {
        let scratch = Scratch::new("camera-jump-look");
        let mut app = home_app_at_a_jump(&scratch);
        app.world_mut().write_message(LookAt {
            x_m: 5.0,
            y_m: 200.0,
            distance_m: 300.0,
        });
        app.update();
        assert_eq!(orbit(&mut app).focus, [5.0, 1_613.0, 200.0]);
    }

    #[test]
    fn rock_city_right_drag_orbits_and_zoom_keeps_the_chosen_angle() {
        let scratch = Scratch::new("rock-orbit");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        let start = orbit(&mut app);
        mouse(&mut app, MouseButton::Right, ButtonState::Pressed);
        app.update();
        drag_frame(&mut app);
        let turned = orbit(&mut app);
        assert_ne!(turned.yaw, start.yaw);
        assert_ne!(turned.pitch, start.pitch);
        assert_eq!(turned.focus, start.focus);
        for (dy, limit) in [(10000.0, 86.0_f32), (-10000.0, 12.0)] {
            app.world_mut().write_message(MouseMotion {
                delta: Vec2::new(0.0, dy),
            });
            app.update();
            assert_eq!(orbit(&mut app).pitch, limit.to_radians());
        }
        mouse(&mut app, MouseButton::Right, ButtonState::Released);
        app.update();
        drag_frame(&mut app);
        wheel(&mut app, -100.0);
        let wide = orbit(&mut app);
        assert_eq!(wide.distance, 2_400.0);
        assert_eq!(wide.yaw, turned.yaw);
        assert_eq!(wide.pitch, 12.0_f32.to_radians());
    }

    #[test]
    fn a_right_press_over_ui_cannot_start_a_home_orbit() {
        use bevy::picking::hover::HoverMap;
        let scratch = Scratch::new("rock-orbit-ui");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        let start = orbit(&mut app);
        let node = app.world_mut().spawn(Node::default()).id();
        hover_over(&mut app, node);
        mouse(&mut app, MouseButton::Right, ButtonState::Pressed);
        app.update();
        app.world_mut().resource_mut::<HoverMap>().clear();
        drag_frame(&mut app);
        assert_eq!(orbit(&mut app), start);
    }

    #[test]
    fn the_wheel_and_a_right_drag_over_a_name_on_the_table_still_move_the_camera() {
        let scratch = Scratch::new("rock-orbit-name");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        let start = orbit(&mut app);
        let name = app
            .world_mut()
            .spawn((Node::default(), crate::widgets::WorldAnchor(Vec3::ZERO)))
            .id();
        hover_over(&mut app, name);
        wheel(&mut app, 1.0);
        let zoomed = orbit(&mut app);
        assert!(zoomed.distance < start.distance);
        mouse(&mut app, MouseButton::Right, ButtonState::Pressed);
        app.update();
        drag_frame(&mut app);
        assert_ne!(orbit(&mut app).yaw, zoomed.yaw);
    }

    fn hover_over(app: &mut App, entity: Entity) {
        use bevy::picking::{backend::HitData, hover::HoverMap, pointer::PointerId};
        app.init_resource::<HoverMap>();
        app.world_mut().resource_mut::<HoverMap>().insert(
            PointerId::Mouse,
            [(entity, HitData::new(Entity::PLACEHOLDER, 0.0, None, None))]
                .into_iter()
                .collect(),
        );
    }

    #[test]
    fn the_arrows_and_a_middle_drag_pan_at_home_and_wasd_do_not() {
        let scratch = Scratch::new("camera-table-pan");
        let mut app = home_app(&scratch);
        let start = orbit(&mut app);
        hold_key(&mut app, KeyCode::ArrowRight);
        let right = orbit(&mut app);
        assert!(right.focus[0] > start.focus[0]);
        hold_key(&mut app, KeyCode::ArrowUp);
        let up = orbit(&mut app);
        assert!(up.focus[2] < right.focus[2]);

        mouse(&mut app, MouseButton::Middle, ButtonState::Pressed);
        drag_frame(&mut app);
        mouse(&mut app, MouseButton::Middle, ButtonState::Released);
        app.update();
        let dragged = orbit(&mut app);
        assert!(dragged.focus[0] < up.focus[0]);
        assert!(dragged.focus[2] < up.focus[2]);
        assert_eq!(dragged.focus[1], start.focus[1]);

        for code in [KeyCode::KeyW, KeyCode::KeyA, KeyCode::KeyS, KeyCode::KeyD] {
            tap(&mut app, code);
            assert_eq!(orbit(&mut app), dragged, "{code:?}");
        }
    }

    #[test]
    fn entering_the_match_restores_the_strait_bounds() {
        let scratch = Scratch::new("camera-table-to-strait");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        let table = CameraBounds::table(&builtin_table());
        assert_eq!(*app.world().resource::<CameraBounds>(), table);

        tap(&mut app, KeyCode::F9);
        assert_eq!(
            app.world().resource::<State<AppState>>().get(),
            &AppState::Match
        );
        assert_eq!(
            *app.world().resource::<CameraBounds>(),
            CameraBounds::strait()
        );
        let decks = &app.world().resource::<DeckRects>().all;
        let expected_alt = nearest_deck(760.0, -160.0, decks).alt;
        app.world_mut().write_message(LookAt {
            x_m: 5_000.0,
            y_m: -5_000.0,
            distance_m: 300.0,
        });
        app.update();
        let battle = orbit(&mut app);
        assert_eq!(battle.focus_bounds, Some(FOCUS_BOUNDS));
        assert_eq!(battle.focus, [760.0, expected_alt, -160.0]);

        tap(&mut app, KeyCode::F9);
        assert_eq!(*app.world().resource::<CameraBounds>(), table);
        assert_eq!(orbit(&mut app), table_orbit(&builtin_table()));
    }

    #[test]
    fn u_and_the_battle_keys_do_nothing_at_home() {
        let scratch = Scratch::new("camera-table-battle-keys");
        let mut app = home_app(&scratch);
        let start = orbit(&mut app);
        for code in [KeyCode::KeyU, KeyCode::KeyB, KeyCode::KeyG, KeyCode::KeyC] {
            tap(&mut app, code);
            assert_eq!(orbit(&mut app), start, "{code:?}");
        }
    }

    #[test]
    fn primary_window_resize_refreshes_the_match_camera_without_a_resize_message() {
        let scratch = Scratch::new("camera-window-resize");
        let mut app = setup_app(&scratch, IslandId(0));
        app.init_asset::<Image>()
            .init_resource::<ManualTextureViews>()
            .add_message::<WindowCreated>()
            .add_message::<WindowResized>()
            .add_message::<WindowScaleFactorChanged>()
            .add_systems(
                PostUpdate,
                camera_system.in_set(bevy::camera::CameraUpdateSystems),
            );
        let window = app
            .world_mut()
            .spawn((
                Window {
                    resolution: bevy::window::WindowResolution::new(1280, 720),
                    ..default()
                },
                PrimaryWindow,
            ))
            .id();
        app.update();
        app.update();
        assert_eq!(camera_target_size(&mut app), UVec2::new(1280, 720));

        app.world_mut()
            .get_mut::<Window>(window)
            .unwrap()
            .resolution
            .set_physical_resolution(1920, 1080);
        app.update();
        assert_eq!(camera_target_size(&mut app), UVec2::new(1920, 1080));

        let world = app.world_mut();
        let mut cameras = world.query_filtered::<Ref<Projection>, With<OrbitCamera>>();
        let last_changed = cameras.single(world).unwrap().last_changed();
        app.update();
        assert_eq!(
            cameras.single(app.world()).unwrap().last_changed(),
            last_changed,
            "an unchanged window must not force another camera refresh"
        );
    }

    #[test]
    fn the_second_update_without_input_does_not_mark_the_camera_changed() {
        let scratch = Scratch::new("camera-idle");
        let mut app = setup_app(&scratch, IslandId(0));
        let mut cameras = app.world_mut().query::<Ref<OrbitCamera>>();
        app.update();
        let last_changed = cameras.single(app.world()).unwrap().last_changed();

        app.update();
        assert_eq!(
            cameras.single(app.world()).unwrap().last_changed(),
            last_changed
        );
    }

    #[test]
    fn the_eye_is_south_of_the_focus_and_60_degrees_up() {
        let scratch = Scratch::new("camera-eye");
        let mut app = app(&scratch, IslandId(0));
        let orbit = orbit(&mut app);
        let world = app.world_mut();
        let transform = world
            .query_filtered::<&Transform, With<OrbitCamera>>()
            .single(world)
            .unwrap();
        let offset = transform.translation - Vec3::from_array(orbit.focus);
        let (sin, cos) = 60.0_f32.to_radians().sin_cos();
        let expected = orbit.distance * Vec3::new(0.0, sin, cos);
        assert!(offset.abs_diff_eq(expected, 1e-3), "{offset:?}");
        assert!(offset.z > 0.0);
    }

    #[test]
    fn the_view_starts_over_the_home_deck() {
        let west = Scratch::new("camera-home-west");
        let east = Scratch::new("camera-home-east");
        assert_eq!(
            orbit(&mut app(&west, IslandId(0))).focus,
            [-600.0, 460.0, 0.0]
        );
        assert_eq!(
            orbit(&mut app(&east, IslandId(5))).focus,
            [600.0, 400.0, 0.0]
        );
    }

    #[test]
    fn plain_left_and_right_drags_do_not_turn_the_view() {
        let scratch = Scratch::new("camera-left-right");
        let mut app = app(&scratch, IslandId(0));
        let start = orbit(&mut app);

        for button in [MouseButton::Left, MouseButton::Right] {
            mouse(&mut app, button, ButtonState::Pressed);
            for _ in 0..3 {
                drag_frame(&mut app);
                let view = orbit(&mut app);
                assert_eq!(view.yaw, 0.0);
                assert_eq!(view.pitch, 60.0_f32.to_radians());
                assert_eq!(view.focus, start.focus);
            }
            mouse(&mut app, button, ButtonState::Released);
            app.update();
        }
    }

    #[test]
    fn the_right_press_decides_whether_to_turn_until_release() {
        let scratch = Scratch::new("camera-turn");
        let mut app = app(&scratch, IslandId(0));
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        mouse(&mut app, MouseButton::Right, ButtonState::Pressed);
        app.update();
        key(&mut app, KeyCode::ShiftRight, ButtonState::Pressed);
        drag_frame(&mut app);
        assert_eq!(orbit(&mut app).yaw, 0.0);
        mouse(&mut app, MouseButton::Right, ButtonState::Released);
        app.update();

        mouse(&mut app, MouseButton::Right, ButtonState::Pressed);
        app.update();
        let cursor = app.world().get::<CursorOptions>(window).unwrap();
        assert_eq!(cursor.grab_mode, CursorGrabMode::Locked);
        assert!(!cursor.visible);
        key(&mut app, KeyCode::ShiftRight, ButtonState::Released);
        drag_frame(&mut app);
        let turned = orbit(&mut app);
        assert_ne!(turned.yaw, 0.0);
        mouse(&mut app, MouseButton::Right, ButtonState::Released);
        drag_frame(&mut app);
        assert_eq!(orbit(&mut app), turned);
        let cursor = app.world().get::<CursorOptions>(window).unwrap();
        assert_eq!(cursor.grab_mode, CursorGrabMode::None);
        assert!(cursor.visible);
    }

    #[test]
    fn focus_loss_ends_rotation_and_releases_the_cursor_without_mouse_up() {
        let scratch = Scratch::new("camera-focus-loss");
        let mut app = app(&scratch, IslandId(0));
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        key(&mut app, KeyCode::ShiftLeft, ButtonState::Pressed);
        mouse(&mut app, MouseButton::Right, ButtonState::Pressed);
        app.update();
        drag_frame(&mut app);
        let turned = orbit(&mut app);
        assert_ne!(turned.yaw, 0.0);
        let cursor = app.world().get::<CursorOptions>(window).unwrap();
        assert_eq!(cursor.grab_mode, CursorGrabMode::Locked);
        assert!(!cursor.visible);

        let world = app.world_mut();
        world.get_mut::<Window>(window).unwrap().focused = false;
        world.write_message(WindowEvent::WindowFocused(WindowFocused {
            window,
            focused: false,
        }));
        drag_frame(&mut app);
        assert_eq!(orbit(&mut app), turned);
        let cursor = app.world().get::<CursorOptions>(window).unwrap();
        assert_eq!(cursor.grab_mode, CursorGrabMode::None);
        assert!(cursor.visible);
        assert!(
            !app.world()
                .resource::<ButtonInput<MouseButton>>()
                .pressed(MouseButton::Right)
        );

        let world = app.world_mut();
        world.get_mut::<Window>(window).unwrap().focused = true;
        world.write_message(WindowEvent::WindowFocused(WindowFocused {
            window,
            focused: true,
        }));
        mouse(&mut app, MouseButton::Right, ButtonState::Pressed);
        app.update();
        drag_frame(&mut app);
        assert_eq!(orbit(&mut app), turned);
        let cursor = app.world().get::<CursorOptions>(window).unwrap();
        assert_eq!(cursor.grab_mode, CursorGrabMode::None);
        assert!(cursor.visible);
    }

    #[test]
    fn a_dialog_holds_the_view_and_a_release_behind_it_ends_the_drag() {
        let scratch = Scratch::new("camera-dialog");
        let mut app = app(&scratch, IslandId(0));
        key(&mut app, KeyCode::ShiftLeft, ButtonState::Pressed);
        mouse(&mut app, MouseButton::Right, ButtonState::Pressed);
        app.update();
        drag_frame(&mut app);
        let turned = orbit(&mut app);
        let dialog = app.world_mut().spawn(Dialog::default()).id();
        drag_frame(&mut app);
        assert_eq!(orbit(&mut app), turned);
        mouse(&mut app, MouseButton::Right, ButtonState::Released);
        app.update();
        mouse(&mut app, MouseButton::Right, ButtonState::Pressed);
        app.update();
        app.world_mut().despawn(dialog);
        drag_frame(&mut app);
        assert_eq!(orbit(&mut app), turned);
    }

    #[test]
    fn shift_right_drag_clamps_pitch_at_both_strategy_limits() {
        let scratch = Scratch::new("camera-pitch");
        let mut app = app(&scratch, IslandId(0));
        shift_right_drag(&mut app, Vec2::new(0.0, 1000.0));
        assert_eq!(orbit(&mut app).pitch, 80_f32.to_radians());
        shift_right_drag(&mut app, Vec2::new(0.0, -1000.0));
        assert_eq!(orbit(&mut app).pitch, 35_f32.to_radians());
    }

    #[test]
    fn a_middle_drag_pans_and_does_not_turn() {
        let scratch = Scratch::new("camera-middle");
        let mut app = app(&scratch, IslandId(0));
        let [x, _, z] = orbit(&mut app).focus;
        mouse(&mut app, MouseButton::Middle, ButtonState::Pressed);
        drag_frame(&mut app);
        let view = orbit(&mut app);
        assert_ne!([view.focus[0], view.focus[2]], [x, z]);
        assert_eq!(view.focus[1], 460.0);
        assert_eq!(view.yaw, 0.0);
    }

    #[test]
    fn the_wheel_stops_at_5_and_1500_m() {
        let scratch = Scratch::new("camera-zoom");
        let mut app = app(&scratch, IslandId(0));
        wheel(&mut app, 100.0);
        assert_eq!(orbit(&mut app).distance, 5.0);
        wheel(&mut app, -100.0);
        assert_eq!(orbit(&mut app).distance, 1_500.0);
    }

    #[test]
    fn wheel_scales_through_the_range_and_pitch_levels_out() {
        let scratch = Scratch::new("camera-curve");
        let mut app = app(&scratch, IslandId(0));
        wheel(&mut app, 100.0);
        let close = orbit(&mut app);
        assert_eq!(close.pitch, 12_f32.to_radians());
        assert_eq!(close.focus[1], 463.0);
        shift_right_drag(&mut app, Vec2::new(0.0, -1000.0));
        assert_eq!(orbit(&mut app).pitch, -5_f32.to_radians());
        shift_right_drag(&mut app, Vec2::new(0.0, 1000.0));
        assert_eq!(orbit(&mut app).pitch, 35_f32.to_radians());

        for _ in 0..70 {
            let before = orbit(&mut app);
            if before.distance == MAX_ZOOM_M {
                break;
            }
            wheel(&mut app, -1.0);
            let after = orbit(&mut app);
            assert!(after.distance > before.distance);
            assert!(after.distance <= before.distance * 1.13);
            if (50.0..56.0).contains(&before.distance) {
                assert!((35.0..50.0).contains(&before.pitch.to_degrees()));
            }
        }
        let far = orbit(&mut app);
        assert_eq!(far.distance, MAX_ZOOM_M);
        assert_eq!(far.pitch, PITCH_DEG.to_radians());
        for _ in 0..70 {
            let before = orbit(&mut app);
            if before.distance == MIN_ZOOM_M {
                break;
            }
            wheel(&mut app, 1.0);
            assert!(orbit(&mut app).distance < before.distance);
        }
        assert_eq!(orbit(&mut app), close);
    }

    #[test]
    fn the_eye_clears_a_leaning_and_descending_section() {
        let scratch = Scratch::new("camera-clearance");
        let mut app = app(&scratch, IslandId(0));
        let deck = app
            .world_mut()
            .spawn((
                DeckSurface {
                    island: IslandId(0),
                    centre: Vec2::ZERO,
                    half: Vec2::splat(50.0),
                },
                Transform::from_xyz(-600.0, 460.0, 0.0)
                    .with_rotation(Quat::from_rotation_x(-3_f32.to_radians())),
            ))
            .id();
        wheel(&mut app, 100.0);
        for height in [460.0, 420.0] {
            app.world_mut()
                .get_mut::<Transform>(deck)
                .unwrap()
                .translation
                .y = height;
            app.update();
            let world = app.world_mut();
            let eye = world
                .query_filtered::<&Transform, With<OrbitCamera>>()
                .single(world)
                .unwrap()
                .translation;
            let surface = height + eye.z * 3_f32.to_radians().tan();
            assert!(eye.y >= surface + CLEARANCE_M);
            assert!((eye.y - surface).abs() < 5.0);
        }

        // A higher neighbouring deck under the eye must force a lift even
        // though the focus is on the lower section.
        app.world_mut().spawn((
            DeckSurface {
                island: IslandId(0),
                centre: Vec2::ZERO,
                half: Vec2::splat(2.0),
            },
            Transform::from_xyz(-600.0, 425.0, 5.0),
        ));
        app.update();
        let world = app.world_mut();
        let eye = world
            .query_filtered::<&Transform, With<OrbitCamera>>()
            .single(world)
            .unwrap();
        assert_eq!(eye.translation.y, 425.0 + CLEARANCE_M);
    }

    #[test]
    fn pan_scales_with_distance_and_the_close_edge_is_inactive() {
        let scratch = Scratch::new("camera-pan-rate");
        let mut app = app(&scratch, IslandId(0));
        for lines in [100.0, -100.0] {
            wheel(&mut app, lines);
            let before = orbit(&mut app);
            let world = app.world_mut();
            let controls = world.query::<&OrbitControls>().single(world).unwrap();
            assert_eq!(controls.edge_pan.is_none(), before.distance == MIN_ZOOM_M);
            mouse(&mut app, MouseButton::Middle, ButtonState::Pressed);
            drag_frame(&mut app);
            let delta = before.focus[0] - orbit(&mut app).focus[0];
            assert!((delta / before.distance - 0.04).abs() < 0.0001);
            mouse(&mut app, MouseButton::Middle, ButtonState::Released);
            app.update();
        }
    }

    #[test]
    fn follow_toggles_the_lowest_friendly_and_keeps_wheel_and_orbit_attached() {
        let scratch = Scratch::new("camera-follow-toggle");
        let mut app = follow_app(&scratch);
        app.world_mut().resource_mut::<Match>().human = af_sim::Seat::East;
        let (enemy, first, second) = (SquadId(1), SquadId(5), SquadId(6));
        spawn_squad_view(&mut app, enemy, -570.0);
        spawn_squad_view(&mut app, second, -560.0);
        let squad = spawn_squad_view(&mut app, first, -580.0);
        let support = Transform::from_xyz(-580.0, 430.0, 6.0)
            .with_rotation(Quat::from_rotation_x(3_f32.to_radians()));
        *app.world_mut().get_mut::<Transform>(squad).unwrap() =
            support.mul_transform(Transform::from_xyz(0.0, 3.0, 0.0));

        shift_right_drag(&mut app, Vec2::new(60.0, 0.0));
        let before = orbit(&mut app);
        app.insert_resource(Selection(vec![enemy, second, first]));
        tap(&mut app, KeyCode::KeyF);
        let followed = orbit(&mut app);
        assert_eq!(followed.yaw, before.yaw);
        assert_eq!(followed.distance, 8.0);
        assert_eq!(followed.pitch, 20_f32.to_radians());
        let expected = support.translation + Vec3::Y * 0.825;
        assert!(Vec3::from_array(followed.focus).abs_diff_eq(expected, 0.0001));

        shift_right_drag(&mut app, Vec2::new(30.0, 10.0));
        let turned = orbit(&mut app);
        assert_ne!(turned.yaw, followed.yaw);
        assert_ne!(turned.pitch, followed.pitch);
        wheel(&mut app, 1.0);
        let zoomed = orbit(&mut app);
        assert!(zoomed.distance < followed.distance);
        assert_eq!(zoomed.pitch, turned.pitch);
        move_squad_view(&mut app, squad, -550.0);
        assert_eq!(orbit(&mut app).focus[0], -550.0);

        tap(&mut app, KeyCode::KeyF);
        move_squad_view(&mut app, squad, -520.0);
        assert_eq!(orbit(&mut app).focus[0], -550.0);
        assert_eq!(orbit(&mut app).distance, zoomed.distance);
    }

    #[test]
    fn follow_tracks_the_view_until_pan_or_loss() {
        let scratch = Scratch::new("camera-follow");
        let mut app = follow_app(&scratch);
        let (first, second) = (SquadId(1), SquadId(2));
        app.insert_resource(Selection(vec![first, second]));
        let squad = spawn_squad_view(&mut app, first, -580.0);
        spawn_squad_view(&mut app, second, -570.0);
        tap(&mut app, KeyCode::KeyF);
        assert_eq!(orbit(&mut app).focus[0], -580.0);
        move_squad_view(&mut app, squad, -550.0);
        assert_eq!(orbit(&mut app).focus[0], -550.0);
        hold_key(&mut app, KeyCode::ArrowRight);
        let panned = orbit(&mut app);
        assert!(panned.focus[0] > -550.0);
        move_squad_view(&mut app, squad, -530.0);
        assert_eq!(orbit(&mut app).focus[0], panned.focus[0]);
        tap(&mut app, KeyCode::KeyF);
        app.world_mut().despawn(squad);
        app.update();
        spawn_squad_view(&mut app, first, -500.0);
        app.update();
        assert_eq!(orbit(&mut app).focus[0], -530.0);
    }

    #[test]
    fn selection_changes_and_scripted_looks_release_follow_without_retargeting() {
        let scratch = Scratch::new("camera-follow-release");
        let mut app = follow_app(&scratch);
        let (first, second) = (SquadId(1), SquadId(2));
        let squad = spawn_squad_view(&mut app, first, -580.0);
        spawn_squad_view(&mut app, second, -540.0);
        app.insert_resource(Selection(vec![first]));
        tap(&mut app, KeyCode::KeyF);
        app.world_mut().resource_mut::<Selection>().0 = vec![first];
        move_squad_view(&mut app, squad, -570.0);
        assert_eq!(orbit(&mut app).focus[0], -570.0);

        app.world_mut().resource_mut::<Selection>().0.push(second);
        move_squad_view(&mut app, squad, -560.0);
        assert_eq!(orbit(&mut app).focus[0], -570.0);

        tap(&mut app, KeyCode::KeyF);
        assert_eq!(orbit(&mut app).focus[0], -560.0);
        app.world_mut().write_message(LookAt {
            x_m: 0.0,
            y_m: 205.0,
            distance_m: 300.0,
        });
        move_squad_view(&mut app, squad, -550.0);
        app.update();
        assert_eq!(orbit(&mut app).focus, [0.0, 340.0, 205.0]);
        assert_eq!(orbit(&mut app).distance, 300.0);
    }

    #[test]
    fn panning_at_the_map_limit_releases_follow() {
        let scratch = Scratch::new("camera-follow-bounds");
        let mut app = follow_app(&scratch);
        let id = SquadId(1);
        let squad = spawn_squad_view(&mut app, id, 800.0);
        app.insert_resource(Selection(vec![id]));
        tap(&mut app, KeyCode::KeyF);
        assert_eq!(orbit(&mut app).focus, [760.0, 460.825, 0.0]);

        mouse(&mut app, MouseButton::Middle, ButtonState::Pressed);
        app.world_mut().write_message(MouseMotion {
            delta: Vec2::new(-40.0, 0.0),
        });
        app.update();
        mouse(&mut app, MouseButton::Middle, ButtonState::Released);
        move_squad_view(&mut app, squad, 730.0);
        assert_eq!(orbit(&mut app).focus[0], 760.0);
    }

    #[test]
    fn edge_pan_releases_follow_outside_close_view() {
        let scratch = Scratch::new("camera-follow-edge");
        let mut app = follow_app(&scratch);
        let id = SquadId(1);
        let squad = spawn_squad_view(&mut app, id, -580.0);
        app.insert_resource(Selection(vec![id]));
        let mut window = Window {
            focused: true,
            ..default()
        };
        window.set_cursor_position(Some(Vec2::new(1.0, 100.0)));
        tap(&mut app, KeyCode::KeyF);
        let window = app.world_mut().spawn((window, PrimaryWindow)).id();
        app.update();
        assert_eq!(orbit(&mut app).focus[0], -580.0);

        wheel(&mut app, -20.0);
        let panned = orbit(&mut app);
        assert!(panned.distance > CLOSE_VIEW_M);
        assert!(panned.focus[0] < -580.0);
        app.world_mut().despawn(window);
        move_squad_view(&mut app, squad, -550.0);
        assert_eq!(orbit(&mut app).focus[0], panned.focus[0]);
    }

    #[test]
    fn follow_ignores_empty_and_hostile_selections_and_guarded_input() {
        let scratch = Scratch::new("camera-follow-guards");
        let mut app = follow_app(&scratch);
        let start = orbit(&mut app);
        let (friendly, enemy) = (SquadId(1), SquadId(5));
        spawn_squad_view(&mut app, friendly, -580.0);
        spawn_squad_view(&mut app, enemy, -550.0);
        for selection in [Vec::new(), vec![enemy]] {
            app.insert_resource(Selection(selection));
            tap(&mut app, KeyCode::KeyF);
            assert_eq!(orbit(&mut app), start);
        }

        app.insert_resource(Selection(vec![friendly]));
        let dialog = app.world_mut().spawn(Dialog::default()).id();
        tap(&mut app, KeyCode::KeyF);
        assert_eq!(orbit(&mut app), start);
        app.world_mut().despawn(dialog);
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        app.world_mut().get_mut::<Window>(window).unwrap().focused = false;
        tap(&mut app, KeyCode::KeyF);
        assert_eq!(orbit(&mut app), start);

        app.world_mut().get_mut::<Window>(window).unwrap().focused = true;
        app.world_mut().write_message(OpenSettings);
        app.update();
        assert!(app.world().contains_resource::<SettingsOpen>());
        tap(&mut app, KeyCode::KeyF);
        assert_eq!(orbit(&mut app), start);
        tap(&mut app, KeyCode::Escape);

        tap(&mut app, KeyCode::KeyF);
        assert_eq!(orbit(&mut app).focus[0], -580.0);
    }

    #[test]
    fn the_arrows_pan_and_wasd_do_not() {
        let scratch = Scratch::new("camera-arrows");
        let mut app = app(&scratch, IslandId(0));
        let start = orbit(&mut app);
        hold_key(&mut app, KeyCode::ArrowRight);
        let right = orbit(&mut app);
        assert!(right.focus[0] > start.focus[0]);
        hold_key(&mut app, KeyCode::ArrowUp);
        let up = orbit(&mut app);
        assert!(up.focus[2] < right.focus[2]);

        for code in [KeyCode::KeyW, KeyCode::KeyA, KeyCode::KeyS, KeyCode::KeyD] {
            tap(&mut app, code);
            assert_eq!(orbit(&mut app).focus, up.focus, "{code:?}");
        }
    }

    #[test]
    fn the_focus_stays_inside_the_map_and_on_the_nearest_deck() {
        let scratch = Scratch::new("camera-focus-bounds");
        let mut app = app(&scratch, IslandId(0));
        let world = app.world_mut();
        let mut cameras = world.query::<&mut OrbitCamera>();
        cameras.single_mut(world).unwrap().0.focus = [0.0, 0.0, 205.0];
        app.update();
        assert_eq!(orbit(&mut app).focus, [0.0, 340.0, 205.0]);

        let mut camera = cameras.single_mut(app.world_mut()).unwrap();
        camera.0.focus = [5_000.0, 0.0, 5_000.0];
        camera.0.focus_bounds = None;
        camera.0.distance = 0.5;
        app.update();
        let view = orbit(&mut app);
        assert_eq!(view.focus, [760.0, 403.0, 310.0]);
        assert_eq!(view.focus_bounds, Some(FOCUS_BOUNDS));
        assert_eq!(view.distance, 5.0);
    }

    #[test]
    fn a_look_event_moves_the_view_and_is_clamped() {
        let scratch = Scratch::new("camera-look");
        let mut app = app(&scratch, IslandId(0));
        app.world_mut().write_message(LookAt {
            x_m: 0.0,
            y_m: 205.0,
            distance_m: 300.0,
        });
        app.update();
        let view = orbit(&mut app);
        assert_eq!(view.focus, [0.0, 340.0, 205.0]);
        assert_eq!(view.distance, 300.0);

        app.world_mut().write_message(LookAt {
            x_m: 5_000.0,
            y_m: 5_000.0,
            distance_m: 0.5,
        });
        app.update();
        let view = orbit(&mut app);
        assert_eq!(view.focus, [760.0, 403.0, 310.0]);
        assert_eq!(view.distance, 5.0);
    }

    #[test]
    fn home_edge_pan_is_on_unless_disabled() {
        for (flags, expected) in [
            (&[][..], Some(EDGE_PX)),
            (&["--agent-playtest"][..], Some(EDGE_PX)),
            (&["--no-edge-pan"][..], None),
        ] {
            let scratch = Scratch::new("camera-home-edge");
            let save = scratch.0.join("home-save.ron");
            let mut args = vec!["--home-save", save.to_str().unwrap()];
            args.extend_from_slice(flags);
            let mut app = crate::tests::launch_app_with(&scratch, &args, |_| {});
            app.update();
            let world = app.world_mut();
            assert_eq!(
                world
                    .query::<&OrbitControls>()
                    .single(world)
                    .unwrap()
                    .edge_pan,
                expected
            );
        }
    }

    #[test]
    fn no_edge_pan_disables_panning_at_every_zoom() {
        let scratch = Scratch::new("camera-no-edge");
        let mut app = crate::tests::app(&scratch, &["--no-edge-pan"]);
        for distance_m in [START_DISTANCE_M, MIN_ZOOM_M, MAX_ZOOM_M] {
            app.world_mut().write_message(LookAt {
                x_m: -600.0,
                y_m: 0.0,
                distance_m,
            });
            app.update();
            // The zoom policy runs before scripted looks in the orbit schedule.
            app.update();
            let world = app.world_mut();
            let (camera, controls) = world
                .query::<(&OrbitCamera, &OrbitControls)>()
                .single(world)
                .unwrap();
            assert_eq!(camera.0.distance, distance_m);
            assert_eq!(controls.edge_pan, None);
        }
    }

    #[test]
    fn the_camera_holds_still_while_the_settings_are_open() {
        let scratch = Scratch::new("camera-settings");
        let mut app = app(&scratch, IslandId(0));
        let start = orbit(&mut app);
        app.world_mut().write_message(OpenSettings);
        app.update();
        assert!(app.world().contains_resource::<SettingsOpen>());
        hold_key(&mut app, KeyCode::ArrowRight);
        shift_right_drag(&mut app, Vec2::splat(100.0));
        assert_eq!(orbit(&mut app), start);
    }

    #[test]
    fn the_camera_holds_still_while_a_window_is_dragged_to_the_edge() {
        let scratch = Scratch::new("camera-window-drag");
        let mut app = home_app(&scratch);
        let mut window = Window {
            focused: true,
            ..default()
        };
        window.set_cursor_position(Some(Vec2::new(1.0, 300.0)));
        app.world_mut().spawn((window, PrimaryWindow));
        let start = orbit(&mut app);
        app.update();
        let panned = orbit(&mut app);
        assert!(panned.focus[0] < start.focus[0], "the edge pans at Home");

        hold_a_window(&mut app);
        for button in [MouseButton::Middle, MouseButton::Right] {
            mouse(&mut app, button, ButtonState::Pressed);
        }
        drag_frame(&mut app);
        wheel(&mut app, 3.0);
        assert_eq!(orbit(&mut app), panned);

        for button in [MouseButton::Middle, MouseButton::Right, MouseButton::Left] {
            mouse(&mut app, button, ButtonState::Released);
        }
        app.update();
        app.update();
        let resumed = orbit(&mut app);
        assert!(resumed.focus[0] < panned.focus[0], "the edge pans again");
    }

    fn quiet_say_cards(app: &mut App) -> usize {
        let world = app.world_mut();
        world
            .query_filtered::<(), With<QuietSayCard>>()
            .iter(world)
            .count()
    }

    /// Where the camera looks on the map: the height eases to the ground by itself.
    fn looks_at(app: &mut App) -> [f32; 2] {
        let [x, _, z] = orbit(app).focus;
        [x, z]
    }

    fn assert_the_arrows_pan(app: &mut App) {
        for code in ARROWS {
            let before = looks_at(app);
            hold_key(app, code);
            assert_ne!(looks_at(app), before, "{code:?} pans");
        }
    }

    fn assert_the_arrows_leave_the_view(app: &mut App) {
        let before = looks_at(app);
        for code in ARROWS {
            hold_key(app, code);
            assert_eq!(looks_at(app), before, "{code:?} belongs to the card");
        }
    }

    const ARROWS: [KeyCode; 4] = [
        KeyCode::ArrowLeft,
        KeyCode::ArrowRight,
        KeyCode::ArrowUp,
        KeyCode::ArrowDown,
    ];

    #[test]
    fn the_arrows_leave_the_view_while_the_quiet_say_card_is_on_screen() {
        let scratch = Scratch::new("camera-quiet-say");
        let mut app = home_app(&scratch);
        assert_the_arrows_pan(&mut app);

        app.world_mut().resource_mut::<HomeGame>().sim = quiet_say_sim();
        app.update();
        app.update();
        assert_eq!(quiet_say_cards(&mut app), 1);
        assert_the_arrows_leave_the_view(&mut app);

        let far = orbit(&mut app).distance;
        wheel(&mut app, 3.0);
        assert!(orbit(&mut app).distance < far, "the wheel still zooms");

        tap(&mut app, KeyCode::F1);
        assert_the_arrows_pan(&mut app);
        tap(&mut app, KeyCode::F1);
        assert_the_arrows_leave_the_view(&mut app);

        // Each round of the arrows ends on War: left to the last seal, right again to the first.
        tap(&mut app, KeyCode::Enter);
        assert_eq!(quiet_say_cards(&mut app), 0);
        for _ in 0..FIXED_STEPS_PER_HOME_TICK {
            app.update();
        }
        let quiet_says = &app.world().resource::<HomeGame>().sim.ledger().quiet_says;
        assert_eq!(quiet_says.len(), 1, "the Month has the answer");
        assert_eq!(quiet_says[0].area, Area::War, "the arrows picked it");
        assert_eq!(quiet_say_cards(&mut app), 0);
        assert_the_arrows_pan(&mut app);
    }

    #[test]
    fn the_arrows_leave_the_view_only_while_a_trial_is_on_screen() {
        let scratch = Scratch::new("camera-trial");
        let mut app = home_app(&scratch);
        let day_15 = trial_and_call_sim();
        // Long Count has already closed. Arrow keys must leave that history intact.
        let before = day_15.ledger().trial_manners.clone();
        {
            let mut game = app.world_mut().resource_mut::<HomeGame>();
            game.sim = day_15;
            game.speed = HomeSpeed::Paused;
        }
        app.update();
        app.update();
        assert_the_arrows_leave_the_view(&mut app);

        tap(&mut app, KeyCode::F1);
        assert_the_arrows_pan(&mut app);
        tap(&mut app, KeyCode::F1);
        assert_the_arrows_leave_the_view(&mut app);

        tap(&mut app, KeyCode::Escape);
        app.update();
        assert_the_arrows_pan(&mut app);
        let ledger = app.world().resource::<HomeGame>().sim.ledger();
        assert_eq!(ledger.trial_manners, before, "the arrows sent nothing");
    }

    #[test]
    fn a_scripted_look_survives_settings_opening_on_its_tick() {
        use crate::driver::Match;

        let scratch = Scratch::new("camera-settings-look");
        let mut app = crate::tests::app(
            &scratch,
            &["--script", "4 look -600 0 500; 4 look 0 205 400"],
        );
        let tick = app.world().resource::<Match>().sim.tick();
        for _ in tick..4 {
            app.update();
        }
        assert_eq!(app.world().resource::<Match>().sim.tick(), 4);
        let start = orbit(&mut app);
        app.world_mut().write_message(OpenSettings);
        app.update();
        assert_eq!(app.world().resource::<Match>().sim.tick(), 5);
        assert!(app.world().contains_resource::<SettingsOpen>());
        assert_eq!(app.world().resource::<Messages<LookAt>>().len(), 2);
        assert_eq!(orbit(&mut app), start);

        for _ in 0..4 {
            app.update();
        }
        assert!(app.world().resource::<Messages<LookAt>>().is_empty());
        assert_eq!(orbit(&mut app), start);

        tap(&mut app, KeyCode::Escape);
        assert!(!app.world().contains_resource::<SettingsOpen>());
        let view = orbit(&mut app);
        assert_eq!(view.focus, [0.0, 340.0, 205.0]);
        assert_eq!(view.distance, 400.0);
    }

    /// The Home eye over made-up walls, and over the installed city.
    mod home_eye {
        use std::{f32::consts::FRAC_PI_2, path::PathBuf};

        use af_home::{
            command::HomeAction,
            ids::PlotId,
            sim::HomeSim,
            testkit::{act, act_nothing, dismiss_start_card, home, run_to_tick},
            time::dawn_of,
        };

        use super::*;

        const FRAMES_PER_SECOND: f32 = 60.0;
        const FRAME_S: f32 = 1.0 / FRAMES_PER_SECOND;
        /// What the player sees: in none of these scenes does the picture turn faster, a pan's or
        /// a quarter turn's own turning included. The aim is `TURN_RATE`, 57 degrees a second;
        /// where a wall asks for more the floor wins. The worst measured is the wheel over a wall,
        /// 115 degrees a second (a Python copy of the scenes, 22/12/2026). A pan that comes in the
        /// mouse's own reports is left out: it turns the picture faster, one report at a time.
        const MOST_PICTURE_TURN_DEG_PER_S: f32 = 120.0;
        /// Thin along x, 12 m over the builtin Table's deck.
        const WALL: ([f32; 3], [f32; 3]) = ([-0.1, 1_600.0, 270.0], [0.1, 1_612.0, 330.0]);
        const HOUSE: ([f32; 3], [f32; 3]) = ([-5.0, 1_600.0, 290.0], [5.0, 1_614.0, 310.0]);

        #[derive(Clone, Copy, Debug)]
        struct Pose {
            distance_m: f32,
            yaw_deg: f32,
            pitch_deg: f32,
        }

        const LOW_30: Pose = Pose {
            distance_m: 30.0,
            yaw_deg: 90.0,
            pitch_deg: 12.0,
        };

        impl Pose {
            /// Level, from the focus to the eye of the orbit.
            fn reach(self) -> Vec2 {
                let orbit = Orbit {
                    focus: [0.0; 3],
                    yaw: self.yaw_deg.to_radians(),
                    pitch: self.pitch_deg.to_radians(),
                    distance: self.distance_m,
                    ..default()
                };
                Vec3::from(orbit.eye()).xz()
            }
        }

        #[derive(Clone, Copy)]
        struct Shot {
            eye: Transform,
            orbit: Orbit,
        }

        impl Shot {
            /// How far the eye stands over its orbit.
            fn risen_m(self) -> f32 {
                self.eye.translation.y - self.orbit.eye()[1]
            }
        }

        fn shot(app: &mut App) -> Shot {
            let world = app.world_mut();
            let mut cameras = world.query::<(&Transform, &OrbitCamera)>();
            let (eye, camera) = cameras.single(world).unwrap();
            Shot {
                eye: *eye,
                orbit: camera.0,
            }
        }

        fn set_orbit(app: &mut App, view: Orbit) {
            let world = app.world_mut();
            let mut cameras = world.query::<&mut OrbitCamera>();
            cameras.single_mut(world).unwrap().0 = view;
        }

        fn framed_home_app(scratch: &Scratch) -> App {
            let mut app = home_app(scratch);
            app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
                FRAME_S,
            )));
            app
        }

        fn walled_app(scratch: &Scratch, walls: &[([f32; 3], [f32; 3])]) -> App {
            let mut app = framed_home_app(scratch);
            app.insert_resource(CoverMap::of_boxes(walls));
            app
        }

        /// Cuts the view to `pose` round `focus`.
        fn stand(app: &mut App, pose: Pose, focus: Vec2) {
            let look = app.world().resource::<HomeLook>();
            let ground_m = look.table.ground_height_m(focus.to_array());
            let mut view = orbit(app);
            view.focus = [focus.x, ground_m, focus.y];
            view.distance = pose.distance_m;
            view.yaw = pose.yaw_deg.to_radians();
            view.pitch = pose.pitch_deg.to_radians();
            set_orbit(app, view);
            let world = app.world_mut();
            let mut eyes = world.query::<&mut HomeEye>();
            *eyes.single_mut(world).unwrap() = HomeEye::default();
            app.update();
        }

        /// Cuts the view to `pose` with its eye over `at`.
        fn stand_the_eye(app: &mut App, pose: Pose, at: Vec2) {
            stand(app, pose, at - pose.reach());
        }

        /// The shots before and after each frame, `input` acting ahead of each.
        fn film(app: &mut App, frames: u16, mut input: impl FnMut(&mut App, u16)) -> Vec<Shot> {
            let mut shots = vec![shot(app)];
            for frame in 0..frames {
                input(app, frame);
                app.update();
                shots.push(shot(app));
            }
            shots
        }

        /// Moves the focus level by `metres`, as a pan does.
        fn shift(app: &mut App, metres: Vec2) {
            let mut view = orbit(app);
            view.focus[0] += metres.x;
            view.focus[2] += metres.y;
            set_orbit(app, view);
        }

        /// Moves the focus as a held pan key does in one frame.
        fn pan(app: &mut App, velocity: Vec2) {
            shift(app, velocity * FRAME_S);
        }

        /// How far the picture's eye looks down at its focus.
        fn tilt_deg(shot: Shot) -> f32 {
            let back = shot.eye.translation - Vec3::from(shot.orbit.focus);
            back.y.atan2(back.xz().length()).to_degrees()
        }

        /// How often the tilt goes from rising to sinking or back.
        fn reversals(shots: &[Shot]) -> usize {
            let ways: Vec<bool> = shots
                .windows(2)
                .map(|pair| tilt_deg(pair[1]) - tilt_deg(pair[0]))
                .filter(|step_deg| step_deg.abs() > 0.02)
                .map(|step_deg| step_deg > 0.0)
                .collect();
            ways.windows(2).filter(|pair| pair[0] != pair[1]).count()
        }

        fn assert_over_the_map(app: &App, shots: &[Shot]) {
            let map = app.world().resource::<CoverMap>().standing().unwrap();
            for (frame, shot) in shots.iter().enumerate() {
                let eye = shot.eye.translation;
                let floor_m = map.height_m(eye).unwrap_or(f32::MIN);
                assert!(
                    eye.y >= floor_m - 1e-3,
                    "frame {frame}: {eye} under {floor_m}"
                );
            }
        }

        /// The picture never turns faster than the limit: its whole rotation, roll and heading
        /// too.
        fn assert_calm(shots: &[Shot]) {
            let most_rad = MOST_PICTURE_TURN_DEG_PER_S.to_radians() * FRAME_S;
            for (frame, pair) in shots.windows(2).enumerate() {
                let [before, now] = [pair[0], pair[1]];
                let eye = now.eye.translation;
                let turned = before.eye.rotation.angle_between(now.eye.rotation);
                assert!(
                    turned <= most_rad + 1e-3,
                    "frame {frame}: turned {turned} rad at {eye}"
                );
            }
        }

        /// The eye is never under the map, and the picture stays calm.
        fn assert_over_the_map_and_calm(app: &App, shots: &[Shot]) {
            assert_over_the_map(app, shots);
            assert_calm(shots);
        }

        /// Away from the builtin Table's roofs, and the same wall 6 m taller.
        const FAR_WALL: ([f32; 3], [f32; 3]) = ([-0.1, 1_600.0, 120.0], [0.1, 1_612.0, 180.0]);
        const TALL_WALL: ([f32; 3], [f32; 3]) = ([-0.1, 1_600.0, 120.0], [0.1, 1_618.0, 180.0]);
        const BY_THE_FAR_WALL: Vec2 = Vec2::new(-2.0, 150.0);

        /// Puts `wall`'s map under an eye that stands still, and waits until it has climbed: from
        /// where it stood, never lower, calmly, to over the new map. Until then it may be under it.
        fn assert_climbs_onto(app: &mut App, wall: ([f32; 3], [f32; 3])) {
            app.insert_resource(CoverMap::of_boxes(&[wall]));
            let shots = film(app, 120, |_, _| {});
            assert_calm(&shots);
            for pair in shots.windows(2) {
                assert!(pair[1].eye.translation.y >= pair[0].eye.translation.y - 1e-3);
            }
            assert_over_the_map(app, &shots[shots.len() - 1..]);
        }

        #[test]
        fn a_map_that_arrives_under_a_standing_eye_is_climbed_to() {
            let scratch = Scratch::new("camera-eye-arrival");
            let mut app = framed_home_app(&scratch);
            stand_the_eye(&mut app, LOW_30, BY_THE_FAR_WALL);
            assert_eq!(shot(&mut app).risen_m(), 0.0);
            assert_climbs_onto(&mut app, FAR_WALL);
        }

        #[test]
        fn a_map_that_replaces_another_under_a_standing_eye_is_climbed_to() {
            let scratch = Scratch::new("camera-eye-replaced");
            let mut app = walled_app(&scratch, &[FAR_WALL]);
            stand_the_eye(&mut app, LOW_30, BY_THE_FAR_WALL);
            assert_climbs_onto(&mut app, TALL_WALL);
        }

        #[test]
        fn an_eye_that_moves_stands_over_a_new_map_at_once() {
            let scratch = Scratch::new("camera-eye-replaced-moving");
            let mut app = walled_app(&scratch, &[FAR_WALL]);
            stand_the_eye(&mut app, LOW_30, BY_THE_FAR_WALL);
            app.insert_resource(CoverMap::of_boxes(&[TALL_WALL]));
            let shots = film(&mut app, 1, |app, _| pan(app, Vec2::X));
            assert_over_the_map(&app, &shots[1..]);
        }

        #[test]
        fn the_eye_climbs_before_a_thin_wall_along_a_pan_and_comes_down_behind_it() {
            let scratch = Scratch::new("camera-eye-wall");
            let mut app = walled_app(&scratch, &[WALL]);
            stand_the_eye(&mut app, LOW_30, Vec2::new(-30.0, 300.0));
            let shots = film(&mut app, 240, |app, frame| {
                if frame < 120 {
                    pan(app, Vec2::X * LOW_30.distance_m);
                }
            });
            assert_over_the_map_and_calm(&app, &shots);
            let map = app.world().resource::<CoverMap>().standing().unwrap();
            let rose = shots.iter().find(|shot| shot.risen_m() > 0.1).unwrap();
            let asked_m = map.height_m(rose.eye.translation).unwrap();
            assert!(
                asked_m <= rose.orbit.eye()[1],
                "it rose only once {asked_m} m asked"
            );
            assert!(shots.iter().any(|shot| shot.eye.translation.y >= 1_613.0));
            assert!(shots.last().unwrap().risen_m() < 0.05);
            for pair in shots.windows(2) {
                let step_m = pair[1].eye.translation.y - pair[0].eye.translation.y;
                assert!(step_m.abs() <= 1.2, "a step of {step_m} m");
            }
        }

        #[test]
        fn a_pan_into_a_house_and_back_goes_over_it_and_never_spins_the_picture() {
            let scratch = Scratch::new("camera-eye-house");
            let mut app = walled_app(&scratch, &[HOUSE]);
            for (distance_m, pitch_deg) in [(5.0, 35.0), (12.0, 35.0), (33.3, 12.0), (5.0, 86.0)] {
                let pose = Pose {
                    distance_m,
                    yaw_deg: 90.0,
                    pitch_deg,
                };
                stand_the_eye(&mut app, pose, Vec2::new(-13.0, 300.0));
                let there = (13.0 / distance_m * FRAMES_PER_SECOND) as u16;
                let shots = film(&mut app, 2 * there + 120, |app, frame| {
                    if frame < there {
                        pan(app, Vec2::X * distance_m);
                    } else if (there + 60..2 * there + 60).contains(&frame) {
                        pan(app, Vec2::NEG_X * distance_m);
                    }
                });
                assert_over_the_map_and_calm(&app, &shots);
                let highest = shots.iter().map(|shot| shot.eye.translation.y);
                assert!(
                    highest.fold(f32::MIN, f32::max) >= 1_615.0 - 0.01,
                    "{pose:?}"
                );
            }
        }

        // A mouse reports less often than a fast screen draws: here on every second or fifth
        // frame.
        #[test]
        fn a_pan_that_moves_on_some_frames_climbs_over_a_house_once_and_comes_down_once() {
            let pose = Pose {
                distance_m: 15.0,
                yaw_deg: 90.0,
                pitch_deg: 30.0,
            };
            for (frames_per_second, every) in [(144_u16, 2_u16), (144, 5), (240, 2), (240, 5)] {
                let scratch = Scratch::new(&format!("camera-eye-{frames_per_second}-{every}"));
                let mut app = walled_app(&scratch, &[HOUSE]);
                let frame_s = 1.0 / f32::from(frames_per_second);
                app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
                    frame_s,
                )));
                stand_the_eye(&mut app, pose, Vec2::new(-30.0, 300.0));
                let moved_m = Vec2::X * 20.0 * frame_s * f32::from(every);
                let panning = 3 * frames_per_second;
                let shots = film(&mut app, panning + 2 * frames_per_second, |app, frame| {
                    if frame < panning && frame % every == every - 1 {
                        shift(app, moved_m);
                    }
                });
                assert_over_the_map(&app, &shots);
                let highest = shots.iter().map(|shot| shot.eye.translation.y);
                assert!(highest.fold(f32::MIN, f32::max) >= 1_615.0 - 0.01);
                assert_eq!(
                    reversals(&shots),
                    1,
                    "every {every}th frame of {frames_per_second} a second"
                );
            }
        }

        #[test]
        fn the_wheel_brings_the_eye_over_a_wall_and_past_40_m_without_a_jump() {
            let scratch = Scratch::new("camera-eye-wheel-wall");
            let mut app = framed_home_app(&scratch);
            let pose = Pose {
                distance_m: 60.0,
                ..LOW_30
            };
            let focus = Vec2::new(0.0, 300.0);
            stand(&mut app, pose, focus);
            // Halfway between the focus and the eye, so that zooming in crosses it.
            let x = pose.reach().x / 2.0;
            app.insert_resource(CoverMap::of_boxes(&[(
                [x - 0.1, 1_600.0, 270.0],
                [x + 0.1, 1_625.0, 330.0],
            )]));
            app.update();
            let shots = film(&mut app, 420, |app, frame| {
                if frame % 10 == 0 && frame < 240 {
                    write_wheel(app, 1.0);
                }
            });
            assert_over_the_map_and_calm(&app, &shots);
            assert_eq!(shots.last().unwrap().orbit.distance, MIN_ZOOM_M);
            assert!(shots.last().unwrap().risen_m() < 0.05);
            for pair in shots.windows(2) {
                let step_m = pair[1].eye.translation.distance(pair[0].eye.translation);
                assert!(step_m <= 2.0, "a step of {step_m} m");
            }
        }

        #[test]
        fn the_picture_closes_in_on_the_wheel_over_frames_while_the_orbit_takes_it_at_once() {
            let scratch = Scratch::new("camera-eye-wheel-eased");
            let mut app = framed_home_app(&scratch);
            let from = shot(&mut app);
            write_wheel(&mut app, -5.0);
            let shots = film(&mut app, 120, |_, _| {});
            let to = shots[1].orbit;
            assert!(to.distance > from.orbit.distance);
            let shown = |shot: &Shot| shot.eye.translation.distance(Vec3::from(shot.orbit.focus));
            assert!(shown(&shots[1]) < from.orbit.distance * 1.1);
            for pair in shots.windows(2) {
                assert!(shown(&pair[1]) >= shown(&pair[0]) - 1e-3);
                assert!(shown(&pair[1]) <= shown(&pair[0]) * 1.06);
            }
            assert_eq!(shots[120].eye.translation, Vec3::from(to.eye()));
        }

        #[test]
        fn a_distance_the_wheel_did_not_set_is_shown_at_once() {
            let scratch = Scratch::new("camera-eye-posed");
            let mut app = framed_home_app(&scratch);
            let pose = |mut cameras: Query<&mut OrbitCamera>| {
                for mut camera in &mut cameras {
                    camera.0.distance = 500.0;
                }
            };
            app.add_systems(
                PostUpdate,
                pose.after(OrbitCameraAdjust).before(OrbitCameraPlace),
            );
            app.update();
            let now = shot(&mut app);
            assert_eq!(now.orbit.distance, 500.0);
            assert_eq!(now.eye.translation, Vec3::from(now.orbit.eye()));
        }

        #[test]
        fn with_reduce_motion_the_eye_stands_on_the_map_and_the_wheel_applies_at_once() {
            let scratch = Scratch::new("camera-eye-reduced");
            let mut app = walled_app(&scratch, &[WALL]);
            app.insert_resource(ReduceMotion {
                setting: true,
                forced: false,
            });
            stand_the_eye(&mut app, LOW_30, Vec2::new(-10.0, 300.0));
            let shots = film(&mut app, 40, |app, frame| {
                if frame == 20 {
                    write_wheel(app, 1.0);
                }
                pan(app, Vec2::X * LOW_30.distance_m);
            });
            let map = app.world().resource::<CoverMap>().standing().unwrap();
            for shot in &shots[1..] {
                let on_orbit = Vec3::from(shot.orbit.eye());
                let eye = shot.eye.translation;
                assert!(eye.xz().abs_diff_eq(on_orbit.xz(), 1e-3), "{eye}");
                let floor_m = map.height_m(on_orbit).unwrap_or(f32::MIN);
                assert!((eye.y - on_orbit.y.max(floor_m)).abs() < 1e-3, "{eye}");
            }
        }

        #[test]
        fn a_look_elsewhere_is_a_cut_for_the_eye_and_the_zoom() {
            let scratch = Scratch::new("camera-eye-cut");
            let mut app = walled_app(&scratch, &[WALL]);
            stand_the_eye(&mut app, LOW_30, Vec2::new(-2.0, 300.0));
            assert!(shot(&mut app).risen_m() > 2.0);
            app.world_mut().write_message(LookAt {
                x_m: 200.0,
                y_m: 200.0,
                distance_m: 300.0,
            });
            app.update();
            let now = shot(&mut app);
            assert_eq!(now.eye.translation, Vec3::from(now.orbit.eye()));
        }

        #[test]
        fn once_the_map_stands_the_roof_boxes_hold_the_eye_no_more() {
            let scratch = Scratch::new("camera-eye-no-boxes");
            let mut app = walled_app(&scratch, &[FAR_OFF]);
            let weigh_house = builtin_table().place_box(TablePlace::WeighHouse).centre_m;
            let pose = Pose {
                distance_m: 40.0,
                yaw_deg: 0.0,
                pitch_deg: PITCH_DEG,
            };
            stand_the_eye(&mut app, pose, IVec2::from(weigh_house).as_vec2());
            assert_eq!(shot(&mut app).risen_m(), 0.0);
        }

        /// The first Plot of the built-in Table, and a wall so far off that it holds no eye there.
        const PLOT: Vec2 = Vec2::new(-200.0, 330.0);
        const FAR_OFF: ([f32; 3], [f32; 3]) = ([500.0, 1_600.0, -300.0], [501.0, 1_601.0, -299.0]);
        const CLOSEST: Pose = Pose {
            distance_m: MIN_ZOOM_M,
            yaw_deg: 0.0,
            pitch_deg: 12.0,
        };
        /// The built-in shelf's roof over the deck, and the 1.3 m the city's map keeps over a face.
        const OVER_THE_SHELF_M: f32 = 1_609.0 + 1.3;

        /// A Month whose shelf on the first Plot has been placed and, on its day, built.
        fn month_with_a_built_shelf() -> HomeSim {
            let mut sim = home();
            dismiss_start_card(&mut sim);
            act(&mut sim, HomeAction::PlaceShelf { plot: PlotId(0) });
            run_to_tick(&mut sim, dawn_of(5));
            act_nothing(&mut sim);
            assert!(sim.ledger().shelves[0].built);
            sim
        }

        /// The eye over `at` in `pose`, with the shelf built on the first Plot, in `mode`.
        fn eye_with_a_built_shelf(app: &mut App, mode: HomeMode, pose: Pose, at: Vec2) -> Shot {
            app.insert_resource(mode);
            app.world_mut().resource_mut::<HomeGame>().sim = month_with_a_built_shelf();
            stand_the_eye(app, pose, at);
            shot(app)
        }

        #[test]
        fn the_eye_stands_over_a_built_shelf_the_map_does_not_hold() {
            let scratch = Scratch::new("camera-eye-shelf");
            let mut app = walled_app(&scratch, &[FAR_OFF]);
            stand_the_eye(&mut app, LOW_30, PLOT);
            assert_eq!(shot(&mut app).risen_m(), 0.0, "nothing is built yet");

            let over = eye_with_a_built_shelf(&mut app, HomeMode::Live, LOW_30, PLOT);
            assert!((over.eye.translation.y - OVER_THE_SHELF_M).abs() < 1e-3);
        }

        #[test]
        fn the_closest_view_of_a_built_shelfs_wall_is_not_lifted() {
            let scratch = Scratch::new("camera-eye-shelf-near");
            let mut app = walled_app(&scratch, &[FAR_OFF]);
            // The south wall stands 10 m from the Plot's middle.
            let before_the_wall = PLOT + Vec2::Y * (10.0 + MIN_ZOOM_M);
            let near = eye_with_a_built_shelf(&mut app, HomeMode::Live, CLOSEST, before_the_wall);
            assert_eq!(near.risen_m(), 0.0);
        }

        #[test]
        fn the_eye_stands_over_a_built_shelf_while_there_is_no_map() {
            let scratch = Scratch::new("camera-eye-shelf-boxes");
            let mut app = framed_home_app(&scratch);
            let over = eye_with_a_built_shelf(&mut app, HomeMode::Live, LOW_30, PLOT);
            assert!((over.eye.translation.y - (1_609.0 + ROOF_CLEARANCE_M)).abs() < 1e-3);
        }

        #[test]
        fn a_shelf_that_is_only_placed_holds_no_eye() {
            let scratch = Scratch::new("camera-eye-shelf-placed");
            let mut app = walled_app(&scratch, &[FAR_OFF]);
            let mut month = home();
            dismiss_start_card(&mut month);
            act(&mut month, HomeAction::PlaceShelf { plot: PlotId(0) });
            assert!(!month.ledger().shelves[0].built);
            app.world_mut().resource_mut::<HomeGame>().sim = month;
            stand_the_eye(&mut app, LOW_30, PLOT);
            assert_eq!(shot(&mut app).risen_m(), 0.0);
        }

        #[test]
        fn a_shelf_that_rock_city_hides_holds_no_eye() {
            let scratch = Scratch::new("camera-eye-shelf-hidden");
            let mut app = walled_app(&scratch, &[FAR_OFF]);
            let hidden = eye_with_a_built_shelf(&mut app, HomeMode::RockCity, LOW_30, PLOT);
            assert_eq!(hidden.risen_m(), 0.0);
        }

        #[test]
        fn the_focus_climbs_a_jump_no_faster_than_the_close_view_can_bear() {
            let scratch = Scratch::new("camera-eye-ground");
            let mut app = home_app_at_a_jump(&scratch);
            app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
                FRAME_S,
            )));
            let close = Pose {
                distance_m: MIN_ZOOM_M,
                yaw_deg: 0.0,
                pitch_deg: 35.0,
            };
            stand(&mut app, close, Vec2::new(-5.0, 200.0));
            let shots = film(&mut app, 420, |app, frame| {
                if frame == 0 {
                    let mut view = orbit(app);
                    view.focus[0] = 5.0;
                    set_orbit(app, view);
                }
            });
            let most_m = 0.7 * MIN_ZOOM_M * FRAME_S;
            for pair in shots.windows(2) {
                let step_m = pair[1].orbit.focus[1] - pair[0].orbit.focus[1];
                assert!((0.0..=most_m + 1e-3).contains(&step_m), "{step_m} m");
            }
            assert_eq!(shots[420].orbit.focus[1], 1_613.0);
        }

        /// What the player does at one of the review's places.
        #[derive(Clone, Copy, Debug)]
        enum Input {
            /// A pan key held for 3 s, toward this, then 2 s of waiting.
            Pan(Vec2),
            /// The wheel in at 5 lines a second.
            Wheel,
            /// A quarter turn in 1 s.
            Turn,
        }

        impl Input {
            fn act(self, app: &mut App, frame: u16) {
                match self {
                    Self::Pan(toward) if frame < 180 => {
                        let speed = orbit(app).distance;
                        pan(app, toward * speed);
                    }
                    Self::Wheel if frame.is_multiple_of(12) && frame < 240 => write_wheel(app, 1.0),
                    Self::Turn if frame < 60 => {
                        let mut view = orbit(app);
                        view.yaw += FRAC_PI_2 / FRAMES_PER_SECOND;
                        set_orbit(app, view);
                    }
                    _ => {}
                }
            }
        }

        /// Review 3 of this task: focus, zoom, yaw, tilt and input.
        const REVIEWED: [([f32; 2], f32, f32, f32, Input); 7] = [
            ([-417.5, -199.5], 33.3, 180.0, 60.0, Input::Pan(Vec2::Y)),
            ([-43.5, 110.5], 10.0, -90.0, 35.0, Input::Pan(Vec2::NEG_Y)),
            ([-316.5, -302.5], 5.0, 180.0, 35.0, Input::Pan(Vec2::NEG_Y)),
            ([1.5, -4.5], 33.3, 180.0, 60.0, Input::Pan(Vec2::X)),
            ([29.0, -97.0], 41.1, -90.0, 35.0, Input::Wheel),
            ([-53.5, 69.5], 5.0, 90.0, 35.0, Input::Turn),
            ([366.5, -305.5], 5.0, 180.0, 60.0, Input::Pan(Vec2::NEG_X)),
        ];

        fn folder_from(variable: &str) -> Option<PathBuf> {
            std::env::var_os(variable).map(PathBuf::from)
        }

        #[test]
        #[ignore = "slow: reads and maps an installed city release"]
        fn at_the_reviewed_places_the_eye_keeps_over_the_installed_city_and_never_spins() {
            let city = folder_from("AETHERFALL_CITY_DIR").expect("AETHERFALL_CITY_DIR");
            let layout = folder_from("AETHERFALL_CITY_LAYOUT_DIR").unwrap_or_else(|| city.clone());
            let table = TableLayout::of_installed_city(&layout).unwrap();
            let scratch = Scratch::new("camera-eye-city");
            let mut app = framed_home_app(&scratch);
            app.insert_resource(CoverMap::of_installed_city(&city, table.root_height_m()))
                .insert_resource(CameraBounds::table(&table));
            app.world_mut().resource_mut::<HomeLook>().table = table;
            for (focus, distance_m, yaw_deg, pitch_deg, input) in REVIEWED {
                let pose = Pose {
                    distance_m,
                    yaw_deg,
                    pitch_deg,
                };
                stand(&mut app, pose, Vec2::from(focus));
                let shots = film(&mut app, 300, |app, frame| input.act(app, frame));
                assert_over_the_map_and_calm(&app, &shots);
            }
        }
    }
}
