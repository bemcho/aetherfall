//! Parts of the city that the eye looks through and the sun does not.

use std::iter;

use bevy::{camera::visibility::RenderLayers, ecs::system::SystemParam, prelude::*};

/// What only the sun sees: it throws its shadow and is in no picture.
pub(super) const FOR_THE_SUN: usize = 1;

/// Takes what a node of the city, or one surface of it, draws out of the picture and leaves its
/// shadow. Layers do not go down to a node's children, so each surface gets its own.
#[derive(SystemParam)]
pub(super) struct ShadowKeepers<'w, 's> {
    commands: Commands<'w, 's>,
    children: Query<'w, 's, &'static Children>,
    surfaces: Query<'w, 's, Option<&'static RenderLayers>, With<Mesh3d>>,
}

impl ShadowKeepers<'_, '_> {
    pub(super) fn show(&mut self, node: Entity, is_seen: bool) {
        let wanted = if is_seen {
            RenderLayers::default()
        } else {
            RenderLayers::layer(FOR_THE_SUN)
        };
        for surface in iter::once(node).chain(self.children.iter_descendants(node)) {
            let Ok(layers) = self.surfaces.get(surface) else {
                continue;
            };
            if layers.cloned().unwrap_or_default() != wanted {
                self.commands.entity(surface).insert(wanted.clone());
            }
        }
    }
}
