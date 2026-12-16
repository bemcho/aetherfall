//! Escape over the open Home panels: one press closes the panel opened last (owner decision
//! 2026-12-16, R-LOOK-16), and the next press the one opened before it. A panel the player minimized
//! or hid is passed over.

use bevy::{input::InputSystems, prelude::*};
use gt_settings::{SettingsSystems, settings_closed};

use super::ui_toggle::{WindowsInFull, home_ui_shown};
use crate::{AppState, pause::pause_closed};

/// A panel that Escape closes. It opens when it gets this marker and closes when it loses it.
#[derive(Component)]
pub(super) struct ClosesOnEscape;

/// Escape was pressed for this panel: the one opened last. The panel observes it to close.
#[derive(EntityEvent)]
pub(super) struct EscapePressed {
    entity: Entity,
}

/// The open panels in the order they opened.
#[derive(Resource, Default)]
struct OpenPanels(Vec<Entity>);

pub(super) fn add_escape(app: &mut App) {
    app.init_resource::<OpenPanels>()
        .add_observer(note_the_opened_panel)
        .add_observer(forget_the_closed_panel)
        .add_systems(
            PreUpdate,
            pass_escape_to_the_newest_panel
                .after(InputSystems)
                .before(SettingsSystems::Actions)
                .run_if(in_state(AppState::Home))
                .run_if(home_ui_shown)
                .run_if(pause_closed)
                .run_if(settings_closed()),
        );
}

fn note_the_opened_panel(opened: On<Add<ClosesOnEscape>>, mut open: ResMut<OpenPanels>) {
    open.0.push(opened.entity);
}

fn forget_the_closed_panel(closed: On<Remove<ClosesOnEscape>>, mut open: ResMut<OpenPanels>) {
    open.0.retain(|&panel| panel != closed.entity);
}

/// The press is spent here, so it reaches neither another panel nor the pause menu. With no panel in
/// full, or while F1 hides them all, it opens the pause menu.
fn pass_escape_to_the_newest_panel(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    open: Res<OpenPanels>,
    in_full: WindowsInFull,
    mut commands: Commands,
) {
    let Some(&newest) = open
        .0
        .iter()
        .rev()
        .find(|&&panel| in_full.shows_panel(panel))
    else {
        return;
    };
    if keys.clear_just_pressed(KeyCode::Escape) {
        commands.trigger(EscapePressed { entity: newest });
    }
}

/// Closes a panel that leaves nothing behind.
pub(super) fn despawn_on_escape(escape: On<EscapePressed>, mut commands: Commands) {
    commands.entity(escape.entity).despawn();
}
