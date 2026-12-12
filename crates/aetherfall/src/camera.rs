//! The fixed match view and its pan and zoom controls.

use af_sim::IslandId;
use bevy::prelude::*;
use gt_camera::{
    DragPan, Orbit, OrbitCamera, OrbitCameraAdjust, OrbitCameraSystems, OrbitControls, PanKeys,
};
use gt_settings::settings_closed;

use crate::AppState;
use crate::driver::LookAt;
use crate::pause::pause_closed;
use crate::pick::{DeckRect, nearest_deck};

pub(crate) const PITCH_DEG: f32 = 60.0; // L3942
pub(crate) const MIN_ZOOM_M: f32 = 200.0; // L3942
pub(crate) const MAX_ZOOM_M: f32 = 1_500.0; // L3942
pub(crate) const FOCUS_BOUNDS: [[f32; 2]; 2] = [[-760.0, -160.0], [760.0, 310.0]]; // AC15
const SKY: Color = Color::srgb(0.05, 0.05, 0.07);

#[derive(Resource, Clone, Debug)]
pub(crate) struct DeckRects {
    pub all: Vec<DeckRect>,
    pub home: IslandId,
}

#[derive(Resource, Default)]
struct PendingLook(Option<LookAt>);

pub(crate) fn controls(agent_playtest: bool) -> OrbitControls {
    OrbitControls {
        rotate_button: MouseButton::Other(255),
        pan_button: Some(MouseButton::Middle),
        pan_keys: Some(PanKeys {
            forward: KeyCode::ArrowUp,
            back: KeyCode::ArrowDown,
            left: KeyCode::ArrowLeft,
            right: KeyCode::ArrowRight,
        }),
        edge_pan: (!agent_playtest).then_some(8.0),
        drag_pan: DragPan::Ground,
        ..default()
    }
}

pub(crate) fn start_orbit(home: &DeckRect) -> Orbit {
    let pitch = PITCH_DEG.to_radians();
    Orbit {
        focus: [home.centre[0], home.alt, home.centre[1]],
        yaw: 0.0,
        pitch,
        min_pitch: pitch,
        max_pitch: pitch,
        distance: 300.0,
        min_distance: MIN_ZOOM_M,
        max_distance: MAX_ZOOM_M,
        focus_bounds: Some(FOCUS_BOUNDS),
        ..default()
    }
}

pub(crate) fn add_camera(app: &mut App, agent_playtest: bool) {
    app.add_systems(
        OnEnter(AppState::Match),
        move |mut commands: Commands, decks: Res<DeckRects>| {
            commands.init_resource::<PendingLook>();
            let home = decks
                .all
                .iter()
                .find(|deck| deck.island == decks.home)
                .expect("a home deck");
            commands.spawn((
                Camera3d::default(),
                Camera {
                    clear_color: ClearColorConfig::Custom(SKY),
                    ..default()
                },
                DespawnOnExit(AppState::Match),
                Projection::Perspective(PerspectiveProjection {
                    far: 8_000.0,
                    ..default()
                }),
                OrbitCamera(start_orbit(home)),
                controls(agent_playtest),
            ));
        },
    )
    .add_systems(OnExit(AppState::Match), |mut commands: Commands| {
        commands.remove_resource::<PendingLook>();
    })
    .add_systems(
        PostUpdate,
        capture_look
            .before(OrbitCameraSystems)
            .run_if(in_state(AppState::Match)),
    )
    .configure_sets(
        PostUpdate,
        OrbitCameraSystems
            .run_if(pause_closed)
            .run_if(settings_closed()),
    )
    .add_systems(
        PostUpdate,
        lock_view
            .in_set(OrbitCameraAdjust)
            .run_if(in_state(AppState::Match)),
    );
}

fn capture_look(mut looks: MessageReader<LookAt>, mut pending: ResMut<PendingLook>) {
    // Several fixed steps can send looks in one frame, including the frame that opens Settings.
    if let Some(look) = looks.read().last() {
        pending.0 = Some(*look);
    }
}

fn lock_view(
    decks: Res<DeckRects>,
    mut cameras: Query<&mut OrbitCamera>,
    mut pending: ResMut<PendingLook>,
) {
    if cameras.is_empty() {
        return;
    }
    let [low, high] = FOCUS_BOUNDS;
    let look = pending.0.take();
    for mut camera in &mut cameras {
        let mut orbit = camera.0;
        if let Some(look) = look {
            orbit.focus[0] = look.x_m;
            orbit.focus[2] = look.y_m;
            orbit.distance = look.distance_m;
        }
        orbit.yaw = 0.0;
        orbit.pitch = PITCH_DEG.to_radians();
        orbit.pending_turn = 0.0;
        let x = orbit.focus[0].clamp(low[0], high[0]);
        let z = orbit.focus[2].clamp(low[1], high[1]);
        orbit.focus = [x, nearest_deck(x, z, &decks.all).alt, z];
        orbit.distance = orbit.distance.clamp(MIN_ZOOM_M, MAX_ZOOM_M);
        if orbit != camera.0 {
            camera.0 = orbit;
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::input::ButtonState;
    use bevy::input::mouse::{MouseMotion, MouseScrollUnit, MouseWheel};
    use bevy::input::touch::TouchPhase;
    use gt_settings::{OpenSettings, SettingsOpen};

    use super::*;
    use crate::pick::tests::DECKS;
    use crate::tests::{Scratch, base_app, key, mouse, tap};

    fn setup_app(scratch: &Scratch, home: IslandId) -> App {
        let mut app = base_app(scratch, &[]);
        app.add_message::<LookAt>()
            .insert_state(AppState::Match)
            .insert_resource(DeckRects {
                all: DECKS.to_vec(),
                home,
            });
        add_camera(&mut app, false);
        app
    }

    fn app(scratch: &Scratch, home: IslandId) -> App {
        let mut app = setup_app(scratch, home);
        app.update();
        app.update();
        app
    }

    fn orbit(app: &mut App) -> Orbit {
        let world = app.world_mut();
        world.query::<&OrbitCamera>().single(world).unwrap().0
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
    fn a_left_drag_does_not_turn_the_view() {
        let scratch = Scratch::new("camera-left-right");
        let mut app = app(&scratch, IslandId(0));
        let start = orbit(&mut app);
        // The lock would hide a turn by the rig from the final orbit.
        let world = app.world_mut();
        let controls = world.query::<&OrbitControls>().single(world).unwrap();
        assert_eq!(controls.rotate_button, MouseButton::Other(255));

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
    fn the_wheel_stops_at_200_and_1500_m() {
        let scratch = Scratch::new("camera-zoom");
        let mut app = app(&scratch, IslandId(0));
        wheel(&mut app, 100.0);
        assert_eq!(orbit(&mut app).distance, 200.0);
        wheel(&mut app, -100.0);
        assert_eq!(orbit(&mut app).distance, 1_500.0);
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
        camera.0.distance = 50.0;
        app.update();
        let view = orbit(&mut app);
        assert_eq!(view.focus, [760.0, 400.0, 310.0]);
        assert_eq!(view.distance, 200.0);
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
            distance_m: 50.0,
        });
        app.update();
        let view = orbit(&mut app);
        assert_eq!(view.focus, [760.0, 400.0, 310.0]);
        assert_eq!(view.distance, 200.0);
    }

    #[test]
    fn the_edge_does_not_pan_under_the_agent_playtest() {
        assert_eq!(controls(true).edge_pan, None);
        assert_eq!(controls(false).edge_pan, Some(8.0));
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
        assert_eq!(orbit(&mut app), start);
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
