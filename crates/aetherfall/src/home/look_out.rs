//! What a view can show of the outside, so that the passes that draw only the sky around the city can
//! leave out a picture of an eye in the house that looks away from it. The walk writes [`LookOut`] in
//! the main world, the render world gets it with the view of the same picture and asks it there. And
//! the box in which that question, and the waterfall's, is put to a view.
//!
//! Places are from the city root.

use bevy::{
    prelude::*,
    render::{RenderApp, extract_resource::ExtractResource, view::ExtractedView},
};

/// How far each side of the view is widened: TAA moves the picture by part of a pixel.
const SIDE_SLACK_PX: f32 = 4.0;

/// Where the eye can see the outside.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum LookOut {
    #[default]
    Everywhere,
    /// The eye is closed in, and this box holds the one opening.
    OnlyThrough(RootBox),
}

impl LookOut {
    /// Whether a view can show any of the outside. `clip_from_root` takes a place from the city root
    /// into the clip space of a perspective view with reversed, endless depth, without TAA's jitter;
    /// `picture` is its size in pixels.
    pub(super) fn shows_the_outside(self, clip_from_root: Mat4, picture: UVec2) -> bool {
        match self {
            Self::Everywhere => true,
            Self::OnlyThrough(opening) => !opening.is_out_of_view(clip_from_root, picture),
        }
    }
}

impl ExtractResource<RenderApp> for LookOut {
    type Source = Self;

    fn extract_resource(source: &Self) -> Self {
        *source
    }
}

/// The view's camera without TAA's jitter: from a place in the world into its clip space.
pub(super) fn unjittered_clip_from_world(view: &ExtractedView) -> Mat4 {
    view.clip_from_view * view.world_from_view.to_matrix().inverse()
}

/// [`unjittered_clip_from_world`] for a place from the city root `root`.
pub(super) fn unjittered_clip_from_root(view: &ExtractedView, root: Vec3) -> Mat4 {
    unjittered_clip_from_world(view) * Mat4::from_translation(root)
}

/// A box from the city root that something to be seen stays in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct RootBox {
    pub(super) low: Vec3,
    pub(super) high: Vec3,
}

impl RootBox {
    pub(super) fn grown(self, by: f32) -> Self {
        Self {
            low: self.low - by,
            high: self.high + by,
        }
    }

    pub(super) fn corners(self) -> [Vec3; 8] {
        std::array::from_fn(|corner| {
            let is_high = BVec3::new(corner & 1 != 0, corner & 2 != 0, corner & 4 != 0);
            Vec3::select(is_high, self.high, self.low)
        })
    }

    /// Whether all corners lie beyond one and the same side of the view. It may say no for a box
    /// that is out of view, and never yes for one that is in it.
    pub(super) fn is_out_of_view(self, clip_from_root: Mat4, picture: UVec2) -> bool {
        let widened = Vec2::ONE + 2.0 * SIDE_SLACK_PX / picture.as_vec2();
        let shared = self
            .corners()
            .into_iter()
            .map(|corner| sides_beyond(clip_from_root * corner.extend(1.0), widened))
            .fold(u8::MAX, |shared, sides| shared & sides);
        shared != 0
    }
}

/// One bit for each side of the view that a place in clip space lies beyond: left, right, bottom,
/// top and behind the near plane, which reversed depth puts where `z` is `w`. Never divided by `w`,
/// which is negative behind the eye.
fn sides_beyond(clip: Vec4, widened: Vec2) -> u8 {
    let reach = widened * clip.w;
    [
        clip.x < -reach.x,
        clip.x > reach.x,
        clip.y < -reach.y,
        clip.y > reach.y,
        clip.z > clip.w,
    ]
    .into_iter()
    .fold(0, |sides, is_beyond| sides << 1 | u8::from(is_beyond))
}
