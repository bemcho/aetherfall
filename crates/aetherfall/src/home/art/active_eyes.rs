//! Active 3D camera positions for distance-based detail and shadows.

use bevy::{ecs::system::SystemParam, prelude::*};

/// Each system keeps its own last sample, including when there was no active camera.
#[derive(SystemParam)]
pub(super) struct ActiveEyes<'w, 's> {
    cameras: Query<'w, 's, (&'static Camera, &'static GlobalTransform), With<Camera3d>>,
    current: Local<'s, Vec<Vec3>>,
    previous: Local<'s, Vec<Vec3>>,
}

impl ActiveEyes<'_, '_> {
    /// Reuse both buffers. Compare exact positions so even a small camera step counts.
    pub(super) fn sample(&mut self) -> (&[Vec3], &[Vec3]) {
        std::mem::swap(&mut *self.current, &mut *self.previous);
        self.current.clear();
        self.current.extend(
            self.cameras
                .iter()
                .filter(|(camera, _)| camera.is_active)
                .map(|(_, transform)| transform.translation()),
        );
        (&self.current, &self.previous)
    }
}
