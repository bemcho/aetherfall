//! Fixed lighting samples for the ordinary Rock City preview.

use af_home::time::DUSK_TICK;
use bevy::{input::keyboard::KeyboardInput, prelude::*};
use gt_settings::{Actions, settings_closed};

use crate::{Action, AppState, pause::pause_closed, ui_feedback::settings_closed_at_frame_start};

use super::light::{DAWN_TICKS, DUSK_FADE_TICKS, daylight_look};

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

enum Mode {
    Original,
    Dawn,
    Night,
}

/// The Home camera owns the original look for this visit.
#[derive(Component)]
pub(super) struct PreviewLight {
    mode: Mode,
    illuminance: f32,
    sky: Color,
}

impl PreviewLight {
    pub(super) fn new(illuminance: f32, sky: Color) -> Self {
        Self {
            mode: Mode::Original,
            illuminance,
            sky,
        }
    }
}

#[derive(Component)]
pub(super) struct PreviewSun;

pub(super) fn add(app: &mut App) {
    // Let Update finish routing Settings requests before acting on the shortcut.
    app.add_systems(
        PostUpdate,
        cycle_light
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
    mut cameras: Query<(&mut Camera, &mut PreviewLight)>,
    mut suns: Query<&mut DirectionalLight, With<PreviewSun>>,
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
    let (Ok((mut camera, mut look)), Ok(mut sun)) = (cameras.single_mut(), suns.single_mut())
    else {
        return;
    };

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
    sun.illuminance = illuminance;
    camera.clear_color = ClearColorConfig::Custom(sky);
    look.mode = mode;
    info!("{message}");
}
