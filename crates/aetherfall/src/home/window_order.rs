//! Which Home window stands in front, and that the window in front gets the key: Escape closes it,
//! and Enter gives no order on a card that lies under it.

use bevy::{ecs::system::SystemParam, prelude::*};

use super::ui_toggle::WindowsInFull;
use crate::widgets::{Draggable, ui_rect};

/// The front as it is drawn: by layer, and within a layer by turn.
#[derive(SystemParam)]
pub(crate) struct WindowOrder<'w, 's> {
    layers: Query<'w, 's, (Option<&'static GlobalZIndex>, &'static ZIndex)>,
    windows: Query<
        'w,
        's,
        (
            Entity,
            &'static Visibility,
            &'static ComputedNode,
            &'static UiGlobalTransform,
        ),
        With<Draggable>,
    >,
    frames: Query<'w, 's, (&'static ComputedNode, &'static UiGlobalTransform)>,
    in_full: WindowsInFull<'w, 's>,
}

impl WindowOrder<'_, '_> {
    /// The one of `panels` that stands before the others. One that the player put away is passed
    /// over.
    pub(super) fn front_of(&self, panels: impl IntoIterator<Item = Entity>) -> Option<Entity> {
        panels
            .into_iter()
            .filter(|&panel| self.in_full.shows_panel(panel))
            .max_by_key(|&panel| self.layer(panel))
    }

    /// Whether a window that stands before `card` lies over any part of it.
    pub(crate) fn lies_under_a_window(&self, card: Entity) -> bool {
        let Ok((node, place)) = self.frames.get(card) else {
            return false;
        };
        let card_rect = ui_rect(node, place);
        self.windows.iter().any(|(window, shown, node, place)| {
            *shown != Visibility::Hidden
                && self.in_full.shows_panel(window)
                && self.layer(window) > self.layer(card)
                && !ui_rect(node, place).intersect(card_rect).is_empty()
        })
    }

    fn layer(&self, panel: Entity) -> Option<(i32, i32)> {
        let (layer, turn) = self.layers.get(panel).ok()?;
        Some((layer.map_or(0, |layer| layer.0), turn.0))
    }
}

#[cfg(test)]
mod tests;
