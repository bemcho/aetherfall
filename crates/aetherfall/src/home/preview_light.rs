//! Fixed lighting samples for the ordinary Rock City preview.

use af_home::time::DUSK_TICK;
use bevy::{
    camera::visibility::VisibilitySystems, input::keyboard::KeyboardInput, prelude::*,
    transform::TransformSystems,
};
use gt_camera::OrbitCameraPlace;
use gt_settings::{Actions, settings_closed};

use crate::{Action, AppState, pause::pause_closed, ui_feedback::settings_closed_at_frame_start};

use super::{
    art::glow::{GlowInsert, TableLight, UpdateGlow},
    light::{DAWN_TICKS, DUSK_FADE_TICKS, daylight_look, daylight_pm},
    scene::WindowBox,
};

const MODIFIERS: [KeyCode; 8] = [
    KeyCode::AltLeft,
    KeyCode::AltRight,
    KeyCode::ControlLeft,
    KeyCode::ControlRight,
    KeyCode::ShiftLeft,
    KeyCode::ShiftRight,
    KeyCode::SuperLeft,
    KeyCode::SuperRight,
];
const DAWN_ELEVATION: f32 = 12.0_f32.to_radians();
const DAWN_TINT: Color = Color::srgb(1.0, 0.78, 0.55);
const NIGHT_TINT: Color = Color::srgb(0.55, 0.70, 1.0);

enum Mode {
    Original,
    Dawn,
    Night,
}

struct SunLook {
    transform: Transform,
    color: Color,
}

/// The Home camera owns the original look for this visit.
#[derive(Component)]
pub(super) struct PreviewLight {
    mode: Mode,
    illuminance: f32,
    sky: Color,
    original_sun: Option<SunLook>,
}

impl PreviewLight {
    pub(super) fn new(illuminance: f32, sky: Color) -> Self {
        Self {
            mode: Mode::Original,
            illuminance,
            sky,
            original_sun: None,
        }
    }
}

#[derive(Component)]
pub(super) struct PreviewSun;

pub(super) fn add(app: &mut App) {
    // Let Update finish routing Settings requests before acting on the shortcut.
    app.add_systems(OnEnter(AppState::Home), |mut commands: Commands| {
        commands.insert_resource(TableLight {
            daylight_pm: daylight_pm(DAWN_TICKS),
        });
    })
    .add_systems(OnExit(AppState::Home), |mut commands: Commands| {
        commands.remove_resource::<TableLight>();
    })
    .add_systems(
        PostUpdate,
        cycle_light
            .after(OrbitCameraPlace)
            .before(TransformSystems::Propagate)
            .before(UpdateGlow)
            .before(VisibilitySystems::VisibilityPropagate)
            .run_if(fresh_light_press)
            .run_if(in_state(AppState::Home))
            .run_if(pause_closed)
            .run_if(settings_closed())
            .run_if(settings_closed_at_frame_start),
    );
}

fn fresh_light_press(mut keyboard: MessageReader<KeyboardInput>) -> bool {
    let pressed = keyboard
        .read()
        .any(|key| key.key_code == KeyCode::F4 && key.state.is_pressed() && !key.repeat);
    // Drain every frame so a press in a modal or battle cannot carry into Home.
    keyboard.clear();
    pressed
}

fn cycle_light(
    keys: Res<ButtonInput<KeyCode>>,
    actions: Res<Actions<Action>>,
    mut cameras: Query<(&mut Camera, &Transform, &mut PreviewLight), Without<PreviewSun>>,
    mut suns: Query<(&mut DirectionalLight, &mut Transform), With<PreviewSun>>,
    mut table_light: ResMut<TableLight>,
    mut inserts: Query<&mut Visibility, (With<GlowInsert>, Without<WindowBox>)>,
) {
    // A modifier released this frame may have been held when F4 was pressed.
    // F9 can enter Home before PostUpdate, so it takes precedence over F4.
    if !keys.just_pressed(KeyCode::F4)
        || keys.any_pressed(MODIFIERS)
        || keys.any_just_released(MODIFIERS)
        || keys.just_pressed(KeyCode::F9)
        || actions.just_pressed(Action::Pause)
    {
        return;
    }
    let (Ok((mut camera, camera_transform, mut look)), Ok((mut sun, mut sun_transform))) =
        (cameras.single_mut(), suns.single_mut())
    else {
        return;
    };

    let SunLook { transform, color } = *look.original_sun.get_or_insert_with(|| SunLook {
        transform: *sun_transform,
        color: sun.color,
    });
    let (mode, sample, message) = match look.mode {
        Mode::Original => (Mode::Dawn, Some(DAWN_TICKS / 2), "Home light dawn"),
        Mode::Dawn => (
            Mode::Night,
            Some(DUSK_TICK + DUSK_FADE_TICKS),
            "Home light night",
        ),
        Mode::Night => (Mode::Original, None, "Home light original"),
    };
    let (illuminance, sky) = sample.map_or((look.illuminance, look.sky), |tick| {
        daylight_look(tick, look.illuminance, look.sky)
    });
    let (transform, color) = match mode {
        Mode::Original => (transform, color),
        Mode::Dawn => (dawn_sun(transform, camera_transform), DAWN_TINT),
        Mode::Night => (transform, NIGHT_TINT),
    };
    *sun_transform = transform;
    sun.color = color;
    sun.illuminance = illuminance;
    camera.clear_color = ClearColorConfig::Custom(sky);
    table_light.daylight_pm = daylight_pm(sample.unwrap_or(DAWN_TICKS));
    let visibility = if sample.is_some() {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut insert in &mut inserts {
        insert.set_if_neq(visibility);
    }
    look.mode = mode;
    info!("{message}");
}

fn dawn_sun(sun: Transform, camera: &Transform) -> Transform {
    let right = camera.right();
    let horizontal_right = Vec3::new(right.x, 0.0, right.z).normalize_or(Vec3::X);
    let (rise, run) = DAWN_ELEVATION.sin_cos();
    let toward_sun = horizontal_right * run + Vec3::Y * rise;
    // The light's forward vector points from the source toward the Table.
    sun.looking_to(-toward_sun, Vec3::Y)
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use bevy::input::ButtonState;
    use gt_camera::OrbitCamera;

    use super::*;
    use crate::tests::{Scratch, key, launch_app_with, tap};

    fn preview_sun(world: &mut World) -> Entity {
        world
            .query_filtered::<Entity, With<PreviewSun>>()
            .single(world)
            .unwrap()
    }

    fn lighting(world: &World, sun: Entity) -> (Transform, Color, u32) {
        let transform = *world.get::<Transform>(sun).unwrap();
        let light = world.get::<DirectionalLight>(sun).unwrap();
        (transform, light.color, light.illuminance.to_bits())
    }

    fn set_baseline(world: &mut World, sun: Entity, transform: Transform, color: Color) {
        *world.get_mut::<Transform>(sun).unwrap() = transform;
        world.get_mut::<DirectionalLight>(sun).unwrap().color = color;
    }

    #[test]
    fn dawn_grazes_from_camera_right_on_the_frame_f4_is_pressed() {
        let scratch = Scratch::new("preview-dawn-direction");
        let mut app = launch_app_with(&scratch, &[], |_| {});
        app.update();
        let sun = preview_sun(app.world_mut());
        let world = app.world_mut();
        let camera = world
            .query_filtered::<Entity, With<PreviewLight>>()
            .single(world)
            .unwrap();

        for turn in [0.0, FRAC_PI_2] {
            app.world_mut()
                .get_mut::<OrbitCamera>(camera)
                .unwrap()
                .0
                .yaw += turn;
            key(&mut app, KeyCode::F4, ButtonState::Pressed);
            app.update();
            let world = app.world();
            let right = world.get::<Transform>(camera).unwrap().right();
            let toward_sun = -*world.get::<GlobalTransform>(sun).unwrap().forward();
            assert!(toward_sun.dot(*right) > 0.95);
            assert!((0.1..0.3).contains(&toward_sun.y));

            key(&mut app, KeyCode::F4, ButtonState::Released);
            app.update();
            tap(&mut app, KeyCode::F4);
            tap(&mut app, KeyCode::F4);
        }
    }

    #[test]
    fn dawn_and_night_tints_restore_the_actual_sun_exactly_over_repeated_cycles() {
        let scratch = Scratch::new("preview-sun-cycles");
        let mut app = launch_app_with(&scratch, &[], |_| {});
        app.update();
        let sun = preview_sun(app.world_mut());
        let transform = Transform::from_xyz(2.5, 1.25, -4.5)
            .with_rotation(Quat::from_rotation_x(-0.4))
            .with_scale(Vec3::new(0.5, 1.0, 2.0));
        let color = Color::linear_rgba(0.23, 0.63, 0.43, 0.8);
        set_baseline(app.world_mut(), sun, transform, color);
        let original = lighting(app.world(), sun);

        for _ in 0..3 {
            tap(&mut app, KeyCode::F4);
            let (dawn, tint, _) = lighting(app.world(), sun);
            let warm = tint.to_linear();
            assert!(warm.red > warm.green && warm.green > warm.blue);
            assert_ne!(dawn.rotation, transform.rotation);
            assert_eq!(dawn.translation, transform.translation);
            assert_eq!(dawn.scale, transform.scale);

            tap(&mut app, KeyCode::F4);
            let (night, tint, _) = lighting(app.world(), sun);
            let cool = tint.to_linear();
            assert!(cool.blue > cool.green && cool.green > cool.red);
            assert_eq!(night, transform);

            tap(&mut app, KeyCode::F4);
            assert_eq!(lighting(app.world(), sun), original);
        }
    }

    #[test]
    fn f4_only_changes_the_marked_sun() {
        let scratch = Scratch::new("preview-sun-isolation");
        let mut app = launch_app_with(&scratch, &[], |_| {});
        app.update();
        let sun = preview_sun(app.world_mut());
        let unrelated = app
            .world_mut()
            .spawn((
                DirectionalLight {
                    illuminance: 3_000.0,
                    color: Color::srgb(0.2, 0.8, 0.4),
                    ..default()
                },
                Transform::from_xyz(1.0, 3.0, 2.0).looking_at(Vec3::ZERO, Vec3::Y),
            ))
            .id();
        let original = lighting(app.world(), sun);
        let unrelated_look = lighting(app.world(), unrelated);

        for expected in [false, false, true] {
            tap(&mut app, KeyCode::F4);
            assert_eq!(lighting(app.world(), unrelated), unrelated_look);
            assert_eq!(lighting(app.world(), sun) == original, expected);
        }
    }

    #[test]
    fn home_reentry_captures_a_fresh_baseline_after_leaving_at_night() {
        let scratch = Scratch::new("preview-sun-reentry");
        let mut app = launch_app_with(&scratch, &[], |_| {});
        app.update();
        let first = preview_sun(app.world_mut());
        let startup = lighting(app.world(), first);
        set_baseline(app.world_mut(), first, Transform::IDENTITY, Color::BLACK);
        tap(&mut app, KeyCode::F4);
        tap(&mut app, KeyCode::F4);
        tap(&mut app, KeyCode::F9);
        assert!(app.world().get_entity(first).is_err());
        let world = app.world_mut();
        let battle_sun = world
            .query_filtered::<Entity, With<DirectionalLight>>()
            .single(world)
            .unwrap();
        let battle_look = lighting(world, battle_sun);
        tap(&mut app, KeyCode::F4);
        assert_eq!(lighting(app.world(), battle_sun), battle_look);

        tap(&mut app, KeyCode::F9);
        let second = preview_sun(app.world_mut());
        assert_eq!(lighting(app.world(), second), startup);
        let transform = Transform::from_rotation(Quat::from_rotation_z(0.6));
        let color = Color::srgb(0.3, 0.6, 0.7);
        set_baseline(app.world_mut(), second, transform, color);
        let original = lighting(app.world(), second);
        tap(&mut app, KeyCode::F4);
        assert_eq!(lighting(app.world(), second).1, DAWN_TINT);
        tap(&mut app, KeyCode::F4);
        tap(&mut app, KeyCode::F4);
        assert_eq!(lighting(app.world(), second), original);
    }
}
