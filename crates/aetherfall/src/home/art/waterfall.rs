//! The real waterfall: how the weather's camera and the steam are tied to it. Nothing draws it yet,
//! so the city keeps the fall it has.

use bevy::prelude::*;

#[path = "waterfall/light.rs"]
mod light;
pub(in crate::home::art) use self::light::evening_light;

/// How far the real waterfall has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FallStage {
    /// Its maps load or its pipelines compile. The city shows its own fall meanwhile.
    #[allow(
        dead_code,
        reason = "the passes that wait for the maps come with the next commit"
    )]
    Awaited,
    Stands,
}

/// What became of the waterfall since it was asked for; none while nothing asks for it.
#[derive(Resource, Debug, Default)]
pub(super) struct HeldFall(Option<FallStage>);

impl HeldFall {
    pub(super) fn stage(&self) -> Option<FallStage> {
        self.0
    }
}

/// The waterfall on the Home camera.
#[derive(Component, Clone, Debug)]
#[allow(
    dead_code,
    reason = "the passes that draw it come with the next commit"
)]
pub(super) struct HomeFall;

pub(super) fn add(app: &mut App) {
    app.init_resource::<HeldFall>();
}
