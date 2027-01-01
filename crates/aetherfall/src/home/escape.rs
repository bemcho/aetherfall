//! Escape over the open Home panels: one press closes the panel in front, which is the one opened
//! last until the player brings another to the front (owner decision 2026-12-16, R-LOOK-16; lead
//! 01/01/2027). The next press closes the one behind it. A panel the player minimized or hid is
//! passed over.

use bevy::{input::InputSystems, prelude::*};
use gt_settings::{SettingsSystems, settings_closed};

use super::{ui_toggle::home_ui_shown, window_order::WindowOrder};
use crate::{AppState, pause::pause_closed, widgets::OpensInFront};

/// A panel that Escape closes.
#[derive(Component)]
#[require(OpensInFront)]
pub(super) struct ClosesOnEscape;

/// Escape was pressed for this panel: the one in front. The panel observes it to close.
#[derive(EntityEvent)]
pub(super) struct EscapePressed {
    entity: Entity,
}

pub(super) fn add_escape(app: &mut App) {
    app.add_systems(
        PreUpdate,
        pass_escape_to_the_panel_in_front
            .after(InputSystems)
            .before(SettingsSystems::Actions)
            .run_if(in_state(AppState::Home))
            .run_if(home_ui_shown)
            .run_if(pause_closed)
            .run_if(settings_closed()),
    );
}

/// The press is spent here, so it reaches neither another panel nor the pause menu. With no panel in
/// full, or while F1 hides them all, it opens the pause menu.
fn pass_escape_to_the_panel_in_front(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    open: Query<Entity, With<ClosesOnEscape>>,
    order: WindowOrder,
    mut commands: Commands,
) {
    let Some(entity) = order.front_of(&open) else {
        return;
    };
    if keys.clear_just_pressed(KeyCode::Escape) {
        commands.trigger(EscapePressed { entity });
    }
}

/// Closes a panel that leaves nothing behind.
pub(super) fn despawn_on_escape(escape: On<EscapePressed>, mut commands: Commands) {
    commands.entity(escape.entity).despawn();
}
