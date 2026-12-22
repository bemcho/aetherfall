//! Match and Home camera orbit, pan and zoom.

use af_sim::{IslandId, Place, SquadId};
use bevy::camera::RenderTarget;
use bevy::ecs::system::SystemParam;
use bevy::input::common_conditions::{input_just_pressed, input_just_released};
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use bevy::window::{PrimaryWindow, WindowRef};
use gt_camera::{
    DragPan, Orbit, OrbitCamera, OrbitCameraAdjust, OrbitCameraFloor, OrbitCameraMouse,
    OrbitCameraPan, OrbitCameraSystems, OrbitControls, OrbitView, PanKeys, edge_direction,
    response,
};
use gt_settings::{Actions, Dialog, ReduceMotion, settings_closed};

use crate::convert::mix;
use crate::driver::{LookAt, Match};
use crate::home::{driver::HomeLook, layout::TableLayout, sightline::Sightline};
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
/// From this zoom out only the table's roofs hold the Home eye back.
const ROOFS_ONLY_ZOOM_M: f32 = 40.0;
/// From this zoom in only what the city draws does. In between, the one fades into the other.
const DRAWN_ONLY_ZOOM_M: f32 = 30.0;
/// How far over the focus the line of sight to the Home eye starts: clear of curbs and steps.
const SIGHT_LIFT_M: f32 = 1.0;
/// A face this far over the focus is a roof over it, not a floor or a step.
const HEADROOM_M: f32 = 2.0;
/// The line of sight starts to climb this far from a roof on the eye's side, and is on it from
/// this near.
const ROOF_AHEAD_M: f32 = 3.0;
const ROOF_REACHED_M: f32 = 1.0;
/// The places on the way to a roof at which the sky over the focus is tried.
const ROOF_SAMPLES: u8 = 10;
/// How fast the Home eye gets out of the way of the city, per second, and how fast it goes back.
const PULL_IN_RATE: f32 = 12.0;
const LET_OUT_RATE: f32 = 3.0;
/// The gap at which an eased value has arrived.
const ARRIVED_GAP: f32 = 0.001;
/// How fast the Home focus closes in on the height of the ground, per second. A jump of 13 m takes
/// 1.8 s, in frames of at most 1.63 m at 30 frames per second and 0.36 m at 144.
const FOCUS_HEIGHT_RATE: f32 = 4.0;
/// The gap at which the Home focus has reached the ground.
const FOCUS_HEIGHT_REACHED_M: f32 = 0.01;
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
        pan_keys: Some(PanKeys {
            forward: KeyCode::ArrowUp,
            back: KeyCode::ArrowDown,
            left: KeyCode::ArrowLeft,
            right: KeyCode::ArrowRight,
        }),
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
        .init_resource::<Sightline>();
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
            clear_roofs.in_set(OrbitCameraFloor),
            pull_home_eye_in
                .after(OrbitCameraSystems)
                .before(TransformSystems::Propagate),
        )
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
    fn focus_height(&self, [x, height, z]: [f32; 3]) -> f32 {
        let look = self
            .look
            .as_ref()
            .expect("the Table's bounds come from Home's look");
        let ground = look.table.ground_height_m([x, z]);
        if self.reduced.as_ref().is_some_and(|reduced| reduced.on()) {
            ground
        } else {
            ease_height(height, ground, self.time.delta_secs())
        }
    }
}

fn ease_height(from: f32, to: f32, dt: f32) -> f32 {
    let next = from + (to - from) * response(FOCUS_HEIGHT_RATE, dt);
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
                orbit.focus[1] = ground.focus_height(orbit.focus);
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

/// Lifts the Home eye over the buildings, whose roofs it would orbit into from 40 m out. Closer,
/// the lift fades out once the city's own walls are read: there they count (`pull_home_eye_in`),
/// not the boxes.
fn clear_roofs(
    look: Res<HomeLook>,
    sight: Res<Sightline>,
    mut cameras: Query<(&OrbitCamera, &mut OrbitView)>,
) {
    for (camera, mut view) in &mut cameras {
        let drawn = drawn_weight(camera.0.distance) * sight.in_force();
        let floor = eye_floor(&look.table, view.eye(), drawn);
        keep_above(&mut view, floor, 0.0);
    }
}

/// The height the roofs keep an eye orbiting to `[x, y, z]` above, with `drawn` of the drawn
/// city's rule in force: none once that is all of it.
fn eye_floor(table: &TableLayout, [x, y, z]: [f32; 3], drawn: f32) -> Option<f32> {
    let over_roof_m = (roof_floor(table, [x, z])? + ROOF_CLEARANCE_M).max(y);
    (drawn < 1.0).then(|| mix(over_roof_m, y, drawn))
}

/// How much of the drawn city's rule is in force at this zoom: none from 40 m out, all of it from
/// 30 m in.
fn drawn_weight(distance_m: f32) -> f32 {
    let into = (ROOFS_ONLY_ZOOM_M - distance_m) / (ROOFS_ONLY_ZOOM_M - DRAWN_ONLY_ZOOM_M);
    smoothstep(into.clamp(0.0, 1.0))
}

/// What the Home eye does about the drawn city.
#[derive(Clone, Copy)]
struct Hold {
    /// How far over the focus the roof stands that the line of sight starts from.
    rise_m: f32,
    /// The eye's share of its way from there.
    share: f32,
}

impl Hold {
    /// What the city asks of an eye orbiting `focus`, with `drawn` of its rule in force.
    fn wanted(
        table: &TableLayout,
        sight: &mut Sightline,
        focus: Vec3,
        orbit_eye: Vec3,
        drawn: f32,
    ) -> Self {
        if drawn == 0.0 {
            return Self {
                rise_m: 0.0,
                share: 1.0,
            };
        }
        let rise_m = roof_rise(table, sight, focus, orbit_eye);
        let open = Self { rise_m, share: 1.0 };
        let from = open.sight_start(focus);
        let clear = sight.clear_share(from, open.eye(focus, orbit_eye, drawn));
        Self {
            rise_m,
            share: mix(1.0, clear, drawn),
        }
    }

    fn sight_start(self, focus: Vec3) -> Vec3 {
        focus + Vec3::Y * (SIGHT_LIFT_M + self.rise_m)
    }

    fn eye(self, focus: Vec3, orbit_eye: Vec3, drawn: f32) -> Vec3 {
        let raised = orbit_eye + Vec3::Y * drawn * self.rise_m;
        if self.share < 1.0 {
            self.sight_start(focus).lerp(raised, self.share)
        } else {
            raised
        }
    }

    /// This hold, unless it leaves the eye indoors: then onto the roof at once, and all the way
    /// to what is wanted only where that is not enough.
    fn kept_outdoors(self, wanted: Self, is_indoors: impl Fn(Self) -> bool) -> Self {
        if !is_indoors(self) {
            return self;
        }
        let climbed = Self {
            rise_m: wanted.rise_m,
            share: self.share.min(wanted.share),
        };
        if is_indoors(climbed) { wanted } else { climbed }
    }

    fn eased_to(self, wanted: Self, seconds: f32) -> Self {
        Self {
            rise_m: ease_rise(self.rise_m, wanted.rise_m, seconds),
            share: ease_share(self.share, wanted.share, seconds),
        }
    }
}

/// How far over `focus` the line of sight starts: on the roof of the building it is in, and
/// climbing there as it nears one on the eye's side.
fn roof_rise(table: &TableLayout, sight: &Sightline, focus: Vec3, orbit_eye: Vec3) -> f32 {
    let ahead = (orbit_eye - focus).with_y(0.0).normalize_or_zero() * ROOF_AHEAD_M;
    (0..ROOF_SAMPLES)
        .map(|sample| {
            let share = f32::from(sample) / f32::from(ROOF_SAMPLES);
            let reached = ROOF_AHEAD_M * (1.0 - share) / (ROOF_AHEAD_M - ROOF_REACHED_M);
            roof_over(table, sight, focus + ahead * share) * smoothstep(reached.min(1.0))
        })
        .fold(0.0, f32::max)
}

/// How far over `focus` the roof of the building it is in stands, 0 in the open.
fn roof_over(table: &TableLayout, sight: &Sightline, focus: Vec3) -> f32 {
    if !in_roof_box(table, focus) {
        return 0.0;
    }
    let top = sight.top_above(focus + Vec3::Y * HEADROOM_M);
    top.map_or(0.0, |top| top - focus.y)
}

/// Inside a building: within its box on the table and under something the city draws. An arch or
/// a bridge outside every box is open.
fn is_indoors(table: &TableLayout, sight: &Sightline, at: Vec3) -> bool {
    in_roof_box(table, at) && sight.top_above(at).is_some()
}

fn in_roof_box(table: &TableLayout, at: Vec3) -> bool {
    table
        .roofs()
        .any(|roof| roof.outside_m([at.x, at.z]) == 0.0)
}

/// Closer than 40 m the real walls count: keeps the Home eye outside the buildings, in front of
/// what the city draws between it and its focus and over the ground. It moves softly, except where
/// that would leave it indoors.
fn pull_home_eye_in(
    time: Res<Time>,
    reduced: Option<Res<ReduceMotion>>,
    look: Res<HomeLook>,
    mut sight: ResMut<Sightline>,
    mut cameras: Query<(&OrbitCamera, &OrbitView, &mut Transform)>,
    mut shown: Local<Option<Hold>>,
) {
    let seconds = if reduced.is_some_and(|reduced| reduced.on()) {
        f32::INFINITY
    } else {
        time.delta_secs()
    };
    for (camera, view, mut transform) in &mut cameras {
        let near = drawn_weight(camera.0.distance);
        let drawn = near * sight.in_force();
        let focus = Vec3::from_array(view.focus());
        let eye = orbit_placed_eye(view);
        let wanted = Hold::wanted(&look.table, &mut sight, focus, eye, drawn);
        let mut hold = shown.map_or(wanted, |shown| shown.eased_to(wanted, seconds));
        if drawn > 0.0 {
            hold = hold.kept_outdoors(wanted, |held| {
                is_indoors(&look.table, &sight, held.eye(focus, eye, drawn))
            });
        }
        *shown = Some(hold);
        if near == 0.0 && hold.share == 1.0 {
            continue;
        }
        let mut held = hold.eye(focus, eye, drawn);
        let target = focus + Vec3::Y * drawn * hold.rise_m;
        let ground_m = look.table.ground_height_m([held.x, held.z]) + CLEARANCE_M;
        held.y = mix(held.y, held.y.max(ground_m), near);
        transform.set_if_neq(Transform::from_translation(held).looking_at(target, Vec3::Y));
    }
}

/// Where `gt_camera` placed the eye: on its orbit, kept over the floor the game gave.
fn orbit_placed_eye(view: &OrbitView) -> Vec3 {
    let mut eye = Vec3::from_array(view.eye());
    if let Some(clearance) = view.clearance {
        eye.y = eye.y.max(view.floor + clearance);
    }
    eye
}

/// The eye's share of its way `seconds` on: it comes in front of a wall faster than it goes back.
fn ease_share(from: f32, to: f32, seconds: f32) -> f32 {
    let rate = if to < from {
        PULL_IN_RATE
    } else {
        LET_OUT_RATE
    };
    ease(from, to, rate * seconds)
}

/// The sight's start over the focus `seconds` on: it climbs onto a roof faster than it comes down.
fn ease_rise(from: f32, to: f32, seconds: f32) -> f32 {
    let rate = if to > from {
        PULL_IN_RATE
    } else {
        LET_OUT_RATE
    };
    ease(from, to, rate * seconds)
}

fn ease(from: f32, to: f32, amount: f32) -> f32 {
    let eased = to + (from - to) * (-amount).exp();
    if (eased - to).abs() < ARRIVED_GAP {
        to
    } else {
        eased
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
fn roof_floor(table: &TableLayout, at_m: [f32; 2]) -> Option<f32> {
    table
        .roofs()
        .filter_map(|roof| {
            let nearness = 1.0 - roof.outside_m(at_m) / ROOF_APPROACH_M;
            (nearness > 0.0).then(|| mix(roof.foot_alt_m, roof.alt_m, smoothstep(nearness)))
        })
        .max_by(f32::total_cmp)
}

/// Exercise the same eye position, roof easing and clearance as the live Home camera at 40 m,
/// the closest zoom at which the roofs alone hold it.
#[cfg(test)]
pub(crate) fn assert_close_view_clear(table: &TableLayout, name: &str, at: [i32; 2]) {
    let mut orbit = crate::home::layout::table_orbit(table);
    let [x, z] = at.map(|m| m as f32);
    orbit.focus = [x, table.ground_height_m([x, z]), z];
    orbit.distance = ROOFS_ONLY_ZOOM_M;
    let [x, y, z] = orbit.eye();
    let floor = roof_floor(table, [x, z]).expect("the probe must exercise a roof");
    assert!(
        y >= floor + ROOF_CLEARANCE_M,
        "{name} at {at:?}: eye {y} m over ({x}, {z}) must clear roof floor {floor} m"
    );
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
    use std::f32::consts::FRAC_PI_2;
    use std::time::Duration;

    use af_home::ids::BenchId;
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
        ground::StreetGrid,
        layout::{Place as TablePlace, builtin_table, table_orbit},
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
        app.world_mut().write_message(MouseWheel {
            unit: MouseScrollUnit::Line,
            x: 0.0,
            y: lines,
            window: Entity::PLACEHOLDER,
            phase: TouchPhase::Moved,
        });
        app.update();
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

    // Bevy's depth is reversed and in floats, so the near plane takes no precision from the far
    // view and one value serves every zoom.
    #[test]
    fn the_home_near_plane_stays_inside_the_eyes_clearance_at_both_zoom_limits() {
        let scratch = Scratch::new("camera-table-near");
        let mut app = home_app(&scratch);
        for lines in [100.0, -100.0] {
            wheel(&mut app, lines);
            let world = app.world_mut();
            let mut lenses = world.query_filtered::<&Projection, With<OrbitCamera>>();
            let Projection::Perspective(lens) = lenses.single(world).unwrap() else {
                panic!("expected a perspective Home camera");
            };
            assert_eq!(lens.near, STRATEGY_NEAR_M);
            assert!(near_corner_m(lens, 32.0 / 9.0) < CLEARANCE_M);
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

    /// Where the tests of the drawn city's rule stand: open deck, far from every box.
    const OPEN_DECK_M: [f32; 2] = [0.0, 300.0];
    /// A pillar 2 m south of `OPEN_DECK_M`.
    const PILLAR_M: ([f32; 3], [f32; 3]) = ([-0.5, 1_600.0, 302.0], [0.5, 1_610.0, 303.0]);

    /// Home with Reduce Motion, so the eye goes straight to where it belongs.
    fn still_home_app(scratch: &Scratch) -> App {
        let mut app = home_app(scratch);
        app.insert_resource(ReduceMotion {
            setting: true,
            forced: false,
        });
        app
    }

    /// The city read as these solid boxes, each from its low to its high corner.
    fn read_walls(app: &mut App, boxes: &[([f32; 3], [f32; 3])]) {
        app.insert_resource(Sightline::of_boxes(boxes));
    }

    /// A house 6 m wide inside the Weigh House's box on the Table, its roof 9 m over the deck.
    const HOUSE_M: [([f32; 3], [f32; 3]); 5] = [
        ([37.0, 1_600.0, -63.0], [37.5, 1_608.0, -57.0]),
        ([42.5, 1_600.0, -63.0], [43.0, 1_608.0, -57.0]),
        ([37.0, 1_600.0, -63.0], [43.0, 1_608.0, -62.5]),
        ([37.0, 1_600.0, -57.5], [43.0, 1_608.0, -57.0]),
        ([37.0, 1_608.0, -63.0], [43.0, HOUSE_ROOF_M, -57.0]),
    ];
    const HOUSE_ROOF_M: f32 = 1_609.0;
    const HOUSE_CENTRE_M: [f32; 2] = [40.0, -60.0];

    fn assert_outside_the_house(eye: Vec3) {
        let inside = (37.0..=43.0).contains(&eye.x)
            && (-63.0..=-57.0).contains(&eye.z)
            && eye.y <= HOUSE_ROOF_M;
        assert!(!inside, "{eye} is in the house");
    }

    /// Home with the eye moving softly, at 60 frames a second.
    fn easing_home_app(scratch: &Scratch) -> App {
        let mut app = home_app(scratch);
        app.insert_resource(ReduceMotion {
            setting: false,
            forced: false,
        })
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
            1.0 / 60.0,
        )));
        app
    }

    /// `look_at_deck` for 4 seconds, long enough for an easing eye to arrive.
    fn settle_at_deck(
        app: &mut App,
        at_m: [f32; 2],
        distance_m: f32,
        yaw: f32,
        pitch_deg: f32,
    ) -> Vec3 {
        for _ in 0..240 {
            look_at_deck(app, at_m, distance_m, yaw, pitch_deg);
        }
        placed_eye(app)
    }

    /// Looks at the deck at `at_m` from `distance_m`, and gives the eye as placed. At yaw 0 it
    /// is south of its focus, toward larger z.
    fn look_at_deck(
        app: &mut App,
        at_m: [f32; 2],
        distance_m: f32,
        yaw: f32,
        pitch_deg: f32,
    ) -> Vec3 {
        let world = app.world_mut();
        let mut cameras = world.query::<&mut OrbitCamera>();
        let mut camera = cameras.single_mut(world).unwrap();
        camera.0.focus = [at_m[0], camera.0.focus[1], at_m[1]];
        camera.0.distance = distance_m;
        camera.0.yaw = yaw;
        camera.0.pitch = pitch_deg.to_radians();
        app.update();
        placed_eye(app)
    }

    fn orbit_eye(app: &mut App) -> Vec3 {
        Vec3::from_array(orbit(app).eye())
    }

    #[test]
    fn closer_than_40_m_the_roof_boxes_let_go_of_the_eye() {
        let scratch = Scratch::new("camera-drawn-boxes");
        let mut app = still_home_app(&scratch);
        read_walls(&mut app, &[]);
        let table = builtin_table();
        let weigh_house = table.place_box(TablePlace::WeighHouse);
        let at_m = weigh_house.centre_m.map(|metres| metres as f32);
        let eye = look_at_deck(&mut app, at_m, 5.0, 0.0, PITCH_DEG);
        assert!(eye.abs_diff_eq(orbit_eye(&mut app), 0.001), "{eye}");
    }

    #[test]
    fn the_eye_comes_in_front_of_a_pillar_that_would_hide_the_focus() {
        let scratch = Scratch::new("camera-drawn-pillar");
        let mut app = still_home_app(&scratch);
        read_walls(&mut app, &[PILLAR_M]);
        let eye = look_at_deck(&mut app, OPEN_DECK_M, 5.0, 0.0, 12.0);
        assert!((301.0..=301.51).contains(&eye.z), "{eye}");
    }

    #[test]
    fn a_narrow_street_leaves_the_eye_along_it_and_holds_it_across() {
        let scratch = Scratch::new("camera-drawn-street");
        let mut app = still_home_app(&scratch);
        let sides = [-3.0, 2.0].map(|west| ([west, 1_600.0, 290.0], [west + 1.0, 1_610.0, 320.0]));
        read_walls(&mut app, &sides);
        let along = look_at_deck(&mut app, OPEN_DECK_M, 5.0, 0.0, 12.0);
        assert!(along.abs_diff_eq(orbit_eye(&mut app), 0.001), "{along}");
        let across = look_at_deck(&mut app, OPEN_DECK_M, 5.0, FRAC_PI_2, 12.0);
        assert!((1.0..=1.51).contains(&across.x), "{across}");
    }

    #[test]
    fn the_eye_looks_under_an_arch_and_stays_below_it_from_above() {
        let scratch = Scratch::new("camera-drawn-arch");
        let mut app = still_home_app(&scratch);
        read_walls(&mut app, &[([-3.0, 1_603.0, 301.0], [3.0, 1_604.0, 303.0])]);
        let low = look_at_deck(&mut app, OPEN_DECK_M, 5.0, 0.0, 12.0);
        assert!(low.abs_diff_eq(orbit_eye(&mut app), 0.001), "{low}");
        let high = look_at_deck(&mut app, OPEN_DECK_M, 5.0, 0.0, PITCH_DEG);
        assert!(high.y <= 1_602.51, "{high}");
    }

    #[test]
    fn the_eye_stays_in_front_of_stairs_that_rise_behind_the_focus() {
        let scratch = Scratch::new("camera-drawn-stairs");
        let mut app = still_home_app(&scratch);
        let steps = [1.0, 2.0, 3.0, 4.0, 5.0].map(|step: f32| {
            let near_z = 300.0 + step;
            let top = 1_600.0 + 0.8 * step;
            ([-3.0, 1_600.0, near_z], [3.0, top, near_z + 1.0])
        });
        read_walls(&mut app, &steps);
        let eye = look_at_deck(&mut app, OPEN_DECK_M, 5.0, 0.0, 12.0);
        assert!(eye.z <= 301.51, "{eye}");
    }

    #[test]
    fn a_slow_zoom_from_60_to_5_m_past_a_pillar_never_jumps() {
        let scratch = Scratch::new("camera-drawn-zoom");
        let mut app = still_home_app(&scratch);
        read_walls(&mut app, &[PILLAR_M]);
        let mut distance_m = 60.0;
        let mut last = look_at_deck(&mut app, OPEN_DECK_M, distance_m, 0.0, 12.0);
        while distance_m > 5.0 {
            distance_m = (distance_m * 0.99_f32).max(5.0);
            let eye = look_at_deck(&mut app, OPEN_DECK_M, distance_m, 0.0, 12.0);
            assert!(eye.distance(last) <= 4.0, "{distance_m} m: {last} to {eye}");
            last = eye;
        }
        assert!(last.z <= 301.51, "{last}");
    }

    #[test]
    fn a_soft_zoom_past_a_pillar_moves_the_eye_in_step_with_the_wheel() {
        let scratch = Scratch::new("camera-drawn-soft-zoom");
        let mut app = easing_home_app(&scratch);
        read_walls(&mut app, &[PILLAR_M]);
        let mut distance_m = 60.0_f32;
        let mut last = look_at_deck(&mut app, OPEN_DECK_M, distance_m, 0.0, 12.0);
        while distance_m > 5.0 {
            let next_m = (distance_m * 0.99).max(5.0);
            let step_m = distance_m - next_m;
            distance_m = next_m;
            let eye = look_at_deck(&mut app, OPEN_DECK_M, distance_m, 0.0, 12.0);
            assert!(
                eye.distance(last) <= 6.0 * step_m,
                "{distance_m} m: {last} to {eye}"
            );
            last = eye;
        }
    }

    #[test]
    fn zooming_in_over_a_roof_ends_above_it() {
        let scratch = Scratch::new("camera-drawn-roof");
        let mut app = easing_home_app(&scratch);
        read_walls(&mut app, &HOUSE_M);
        let mut distance_m = 60.0_f32;
        let mut last = look_at_deck(&mut app, HOUSE_CENTRE_M, distance_m, 0.0, PITCH_DEG);
        while distance_m > 5.0 {
            distance_m = (distance_m * 0.99).max(5.0);
            let eye = look_at_deck(&mut app, HOUSE_CENTRE_M, distance_m, 0.0, PITCH_DEG);
            assert_outside_the_house(eye);
            assert!(eye.distance(last) <= 1.0, "{distance_m} m: {last} to {eye}");
            last = eye;
        }
        let eye = settle_at_deck(&mut app, HOUSE_CENTRE_M, 5.0, 0.0, PITCH_DEG);
        let on_the_roof = Vec3::new(HOUSE_CENTRE_M[0], HOUSE_ROOF_M, HOUSE_CENTRE_M[1]);
        assert!((eye.distance(on_the_roof) - 5.0).abs() < 0.01, "{eye}");
    }

    #[test]
    fn panning_into_a_building_and_back_neither_enters_it_nor_jumps() {
        let scratch = Scratch::new("camera-drawn-pan");
        let mut app = easing_home_app(&scratch);
        read_walls(&mut app, &HOUSE_M);
        let into: Vec<f32> = (0..=120_u8)
            .map(|step| 28.0 + 0.1 * f32::from(step))
            .collect();
        // The eye behind the focus, ahead of it, where the climb is quicker, and beside it.
        for (yaw, largest_step_m) in [(-FRAC_PI_2, 2.0), (FRAC_PI_2, 4.0), (0.0, 2.0)] {
            let mut last = settle_at_deck(&mut app, [into[0], -60.0], 5.0, yaw, 12.0);
            for &x in into.iter().chain(into.iter().rev()) {
                let eye = look_at_deck(&mut app, [x, -60.0], 5.0, yaw, 12.0);
                assert_outside_the_house(eye);
                assert!(
                    eye.distance(last) <= largest_step_m,
                    "yaw {yaw} at {x}: {last} to {eye}"
                );
                last = eye;
            }
        }
    }

    #[test]
    fn until_the_walls_are_read_the_roof_boxes_keep_holding_the_eye() {
        let scratch = Scratch::new("camera-drawn-unread");
        let mut app = still_home_app(&scratch);
        let table = builtin_table();
        let weigh_house = table.place_box(TablePlace::WeighHouse);
        let at_m = weigh_house.centre_m.map(|metres| metres as f32);
        let roof_m = (table.deck.top_alt_m + weigh_house.size_m[2]) as f32;
        let eye = look_at_deck(&mut app, at_m, 5.0, 0.0, PITCH_DEG);
        assert!(eye.y >= roof_m + ROOF_CLEARANCE_M, "{eye} over {roof_m}");
    }

    #[test]
    fn a_freed_eye_goes_back_out_more_slowly_than_it_came_in() {
        let frame_s = 1.0 / 60.0;
        let in_front = ease_share(1.0, 0.2, frame_s);
        let back_out = ease_share(0.2, 1.0, frame_s);
        assert!(1.0 - in_front > back_out - 0.2, "{in_front} {back_out}");
        assert!(0.2 < in_front && back_out < 1.0);
        assert_eq!(ease_share(1.0, 0.2, f32::INFINITY), 0.2);
    }

    #[test]
    fn the_close_home_eye_never_goes_under_the_ground() {
        let scratch = Scratch::new("camera-drawn-ground");
        let mut app = home_app_at_a_jump(&scratch);
        app.insert_resource(ReduceMotion {
            setting: true,
            forced: false,
        });
        for distance_m in [30.0, 5.0] {
            for pitch_deg in [12.0, PITCH_DEG, 86.0] {
                for step in -20..=0_i8 {
                    let at_m = [f32::from(step), 200.0];
                    let eye = look_at_deck(&mut app, at_m, distance_m, FRAC_PI_2, pitch_deg);
                    let table = &app.world().resource::<HomeLook>().table;
                    let ground_m = table.ground_height_m([eye.x, eye.z]);
                    assert!(
                        eye.y >= ground_m + CLEARANCE_M - 0.001,
                        "{eye} over {ground_m}"
                    );
                }
            }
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
            assert_eq!(roof_floor(&table, [x, -60.0]), floor, "at {x}");
        }
        let beside_the_wall = [104.0, -60.0];
        let floor = roof_floor(&table, beside_the_wall);
        table.window_boxes = vec![[110, -60]];
        assert_eq!(roof_floor(&table, beside_the_wall), floor);
        assert_eq!(roof_floor(&table, [116.0, -60.0]), Some(1_610.0));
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
        assert_eq!(roof_floor(&table, [107.5, -60.0]), Some(1_630.0));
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
}
