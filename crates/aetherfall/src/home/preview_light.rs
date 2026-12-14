//! Fixed lighting samples for the ordinary Rock City preview.

use af_home::time::DUSK_TICK;
use bevy::{camera::visibility::VisibilitySystems, input::keyboard::KeyboardInput, prelude::*};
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

    /// The sun's illuminance and the sky this visit started with.
    pub(super) fn original(&self) -> (f32, Color) {
        (self.illuminance, self.sky)
    }
}

#[derive(Component)]
pub(super) struct PreviewSun;

/// The Table glow's daylight input for each Home visit.
pub(super) fn add(app: &mut App) {
    app.add_systems(OnEnter(AppState::Home), |mut commands: Commands| {
        commands.insert_resource(TableLight {
            daylight_pm: daylight_pm(DAWN_TICKS),
        });
    })
    .add_systems(OnExit(AppState::Home), |mut commands: Commands| {
        commands.remove_resource::<TableLight>();
    });
}

/// F4's fixed dawn and night samples. Rock City only: in live Home play the clock owns the light.
pub(super) fn add_samples(app: &mut App) {
    // Let Update finish routing Settings requests before acting on the shortcut.
    app.add_systems(
        PostUpdate,
        cycle_light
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
    mut cameras: Query<(&mut Camera, &mut PreviewLight)>,
    mut suns: Query<&mut DirectionalLight, With<PreviewSun>>,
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
