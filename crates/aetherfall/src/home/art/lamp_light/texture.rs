//! Writes the lamps' map into its texture in place, so that no asset changes.

use std::sync::Arc;

use bevy::{
    prelude::*,
    render::{
        Extract, ExtractSchedule, Render, RenderApp, RenderSystems,
        render_asset::RenderAssets,
        render_resource::{Extent3d, TexelCopyBufferLayout, TextureId},
        renderer::RenderQueue,
        texture::GpuImage,
    },
};

use super::{
    LampMap, LampPixels, LampShare, MAP,
    map::{SHARE_AT, TEXEL_BYTES, texel},
};

/// What the render world is to draw with.
#[derive(Resource, Default)]
pub(super) struct ExtractedLamps {
    pub(super) map: Option<LampPixels>,
    pub(super) share: f32,
}

/// What the lamps' texture holds.
#[derive(Default)]
pub(super) struct Written {
    texture: Option<TextureId>,
    map: Option<LampPixels>,
    share: f32,
}

/// What has to be written into the texture now.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Due {
    pub(super) map: Option<LampPixels>,
    pub(super) share: Option<f32>,
}

impl Written {
    /// What `texture` lacks to show `lamps`, which counts as written from now on. Before there is
    /// a map nothing is due: the texture's zeros are a share of 0.
    pub(super) fn due(&mut self, texture: TextureId, lamps: &ExtractedLamps) -> Due {
        let Some(map) = &lamps.map else {
            return Due::default();
        };
        let holds_the_map = self.texture == Some(texture)
            && self.map.as_ref().is_some_and(|held| Arc::ptr_eq(held, map));
        // The map's own point of the hour is 0, so a new map needs the share again.
        let due = Due {
            map: (!holds_the_map).then(|| map.clone()),
            share: (!holds_the_map || self.share != lamps.share).then_some(lamps.share),
        };
        if !holds_the_map {
            self.texture = Some(texture);
            self.map = Some(map.clone());
        }
        self.share = lamps.share;
        due
    }
}

fn extract_the_lamps(
    map: Extract<Res<LampMap>>,
    share: Extract<Res<LampShare>>,
    mut lamps: ResMut<ExtractedLamps>,
) {
    lamps.map.clone_from(&map.0);
    lamps.share = share.0;
}

fn write_the_lamps(
    lamps: Res<ExtractedLamps>,
    images: Res<RenderAssets<GpuImage>>,
    queue: Res<RenderQueue>,
    mut written: Local<Written>,
) {
    let Some(gpu) = images.get(MAP.id()) else {
        return;
    };
    let due = written.due(gpu.texture.id(), &lamps);
    if let Some(map) = due.map {
        write_texels(&queue, gpu, 0, &map, gpu.texture_descriptor.size);
    }
    if let Some(share) = due.share {
        let point = texel([share, 0.0, 0.0, 0.0]);
        write_texels(&queue, gpu, SHARE_AT as u32, &point, Extent3d::default());
    }
}

/// Writes `size` texels into the texture's first rows, from `column` on.
fn write_texels(queue: &RenderQueue, gpu: &GpuImage, column: u32, bytes: &[u8], size: Extent3d) {
    let mut at = gpu.texture.as_image_copy();
    at.origin.x = column;
    let layout = TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some(size.width * TEXEL_BYTES as u32),
        rows_per_image: None,
    };
    queue.write_texture(at, bytes, layout, size);
}

pub(super) fn add_writer(app: &mut App) {
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render_app
        .init_resource::<ExtractedLamps>()
        .add_systems(ExtractSchedule, extract_the_lamps)
        .add_systems(
            Render,
            write_the_lamps.in_set(RenderSystems::PrepareResources),
        );
}
