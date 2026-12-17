//! Screen-space squad figures and shared standing-height thresholds.

use bevy::prelude::{Camera, GlobalTransform, Vec3};

pub(super) const MEDIUM_ENTER_PX: f32 = 18.0;
pub(super) const MEDIUM_KEEP_PX: f32 = 13.0;

/// Project the nominal standing sole and crown on the rendered support pose.
/// Use the shared standing height and apply Hand visibility and viewport culling separately.
pub(super) fn projected_height_px(
    camera: &Camera,
    eye: &GlobalTransform,
    foot: Vec3,
    head: Vec3,
) -> Option<f32> {
    let viewport = camera.physical_viewport_size()?;
    if viewport.x == 0 || viewport.y == 0 {
        return None;
    }
    let foot = camera.world_to_ndc(eye, foot)?;
    let head = camera.world_to_ndc(eye, head)?;
    if !(0.0..=1.0).contains(&foot.z) || !(0.0..=1.0).contains(&head.z) {
        return None;
    }

    let span_px = (head - foot).truncate() * viewport.as_vec2() * 0.5;
    let height = span_px.length();
    height.is_finite().then_some(height)
}
