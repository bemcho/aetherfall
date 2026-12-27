//! The graphics card's side of the record: what it offers, and the writing of one strip a frame
//! into the pictures, which were made empty.

use std::sync::Arc;

use bevy::{
    pbr::decal::clustered::clustered_decals_are_usable,
    prelude::*,
    render::{
        Extract, ExtractSchedule, Render, RenderApp, RenderSystems,
        render_asset::RenderAssets,
        render_resource::{Extent3d, TexelCopyBufferLayout},
        renderer::{RenderAdapter, RenderDevice, RenderQueue},
        settings::WgpuFeatures,
        texture::GpuImage,
    },
};

use super::{
    Carrying,
    conditions::Card,
    reading::{Delivery, Strip},
};

pub(super) fn read_the_card(
    device: Res<RenderDevice>,
    adapter: Res<RenderAdapter>,
    mut card: ResMut<Card>,
) {
    card.set_if_neq(Card {
        reads_16_bit: device
            .features()
            .contains(WgpuFeatures::TEXTURE_FORMAT_16BIT_NORM),
        widest_picture: device.limits().max_texture_dimension_2d,
        clustered_decals: clustered_decals_are_usable(&device, &adapter),
        free_bytes: gt_stream::read_vram(&device)
            .map(|reading| reading.budget.saturating_sub(reading.usage)),
    });
}

/// The delivery the render world writes from.
#[derive(Resource, Default)]
struct OnTheWay(Option<Arc<Delivery>>);

fn extract_the_delivery(carrying: Extract<Res<Carrying>>, mut on_the_way: ResMut<OnTheWay>) {
    on_the_way.0 = carrying.delivery().cloned();
}

fn write_a_strip(
    on_the_way: Res<OnTheWay>,
    images: Res<RenderAssets<GpuImage>>,
    queue: Res<RenderQueue>,
) {
    let Some(delivery) = &on_the_way.0 else {
        return;
    };
    let pictures = delivery.pictures().map(|picture| images.get(picture));
    // A strip taken before its picture is there would be lost.
    if pictures.iter().any(Option::is_none) {
        return;
    }
    delivery.hand_on(|strip| {
        if let Some(picture) = pictures[strip.slot as usize] {
            write(&queue, picture, strip);
        }
    });
}

fn write(queue: &RenderQueue, picture: &GpuImage, strip: &Strip) {
    let width = picture.texture_descriptor.size.width;
    let mut at = picture.texture.as_image_copy();
    at.origin.y = strip.first_row;
    let layout = TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some(width * strip.slot.point_bytes()),
        rows_per_image: None,
    };
    let size = Extent3d {
        width,
        height: strip.rows,
        depth_or_array_layers: 1,
    };
    queue.write_texture(at, &strip.bytes, layout, size);
}

pub(super) fn add_writer(app: &mut App) {
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render_app
        .init_resource::<OnTheWay>()
        .add_systems(ExtractSchedule, extract_the_delivery)
        .add_systems(
            Render,
            write_a_strip.in_set(RenderSystems::PrepareResources),
        );
}
