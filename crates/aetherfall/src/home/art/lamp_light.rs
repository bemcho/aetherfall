//! The lamps of the city light the stone around them from dusk to dawn: a soft pool at each lamp,
//! drawn by the stone's own shader (`lamp_light.wesl`).
//!
//! - **Which lamps.** A node of the city whose name is a `node` of `data/home/lamp_light.ron` and
//!   then a number. The light stands at the kind's `flame` in the node's own axes, so a lamp that
//!   is moved, turned or scaled takes its light along.
//! - **The map.** One texture shared by all stone materials. Wait for city streaming to finish
//!   before building it, then replace it only when the lamps change. Its first row is
//!   the head, below it each 2 m cell's nearest lamps that reach it. It is written in place in
//!   the render world, so no asset changes and no material is prepared again.
//! - **When.** By the daylight Home shows ([`TableLight`]): [`lamp_share`]. The Game tab's
//!   "Lantern light" row switches it off.
//! - **`gt_*`.** Looked for many still lamps lighting surfaces in rust-game-template: `gt_vfx` has
//!   only the flashes of blasts and `gt_atmos` lights fog, so neither fits.

use std::sync::Arc;

use bevy::{
    asset::{RenderAssetUsages, uuid_handle},
    prelude::*,
    render::render_resource::{
        Extent3d, RenderPipelineDescriptor, TextureDimension, TextureFormat,
    },
    shader::Shader,
    transform::TransformSystems,
};
use gt_settings::{Settings, SettingsSystems};

use super::glow::{TableLight, UpdateGlow, lamp_share};
use lamps::{map_the_lamps, mark_lamps};
use map::{MAP_HEIGHT, MAP_WIDTH};
pub(in crate::home) use setting::add_row;
use setting::{LanternLight, read_the_setting};
use table::{LAMPS_RON, LampTable};
use texture::add_writer;

#[path = "lamp_light/lamps.rs"]
mod lamps;
#[path = "lamp_light/map.rs"]
mod map;
#[path = "lamp_light/setting.rs"]
mod setting;
#[path = "lamp_light/table.rs"]
mod table;
#[cfg(test)]
#[path = "lamp_light/tests.rs"]
mod tests;
#[path = "lamp_light/texture.rs"]
mod texture;

/// The map every stone material holds.
pub(in crate::home) const MAP: Handle<Image> = uuid_handle!("9d4f1a86-2b7c-4e35-a0d9-6c8e51f3b724");
/// The shader module of the light, compiled into the game: `city_stone.wesl` imports it.
pub(in crate::home) const SHADER: Handle<Shader> =
    uuid_handle!("e27b8c05-94a1-4f6d-8b3e-0d5a2c9f7146");
/// The import the stone's shader names it by.
#[cfg(test)]
pub(in crate::home) const IMPORT: &str = "aetherfall::lamp_light";
const SHADER_PATH: &str = "embedded://aetherfall/lamp_light.wesl";
pub(in crate::home) const SOURCE: &str =
    include_str!("../../../../../assets/shaders/lamp_light.wesl");
/// Set for a stone that the lamps light.
pub(in crate::home) const SHADER_DEF: &str = "LAMP_LIGHT";

/// Share the original pixel allocation with the renderer without copying it into a new slice.
type LampPixels = Arc<Vec<u8>>;

/// The whole map as the texture is to hold it; none until lamps were read.
#[derive(Resource, Default)]
struct LampMap(Option<LampPixels>);

/// How far the lamps are lit, 0 to 1.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
struct LampShare(f32);

fn share_of(light: Option<&TableLight>, row: LanternLight) -> f32 {
    match (row, light) {
        (LanternLight::On, Some(light)) => lamp_share(light.daylight_pm),
        (LanternLight::On, None) | (LanternLight::Off, _) => 0.0,
    }
}

fn work_out_the_share(
    light: Option<Res<TableLight>>,
    row: Res<LanternLight>,
    mut share: ResMut<LampShare>,
) {
    share.set_if_neq(LampShare(share_of(light.as_deref(), *row)));
}

/// Makes the map that every stone material binds: all zeros, so no light, until lamps are read.
pub(in crate::home) fn add_map(app: &mut App) {
    if !app.world().contains_resource::<Assets<Image>>() {
        app.init_asset::<Image>();
    }
    let size = Extent3d {
        width: MAP_WIDTH as u32,
        height: MAP_HEIGHT as u32,
        depth_or_array_layers: 1,
    };
    let map = Image::new_uninit(
        size,
        TextureDimension::D2,
        TextureFormat::Rgba16Float,
        RenderAssetUsages::default(),
    );
    app.world_mut()
        .resource_mut::<Assets<Image>>()
        .insert(MAP.id(), map)
        .expect("a fixed id takes any asset");
}

/// Registers the shader module, whether or not any stone is lit.
pub(in crate::home) fn add_shader(shaders: &mut Assets<Shader>) {
    shaders
        .insert(SHADER.id(), Shader::from_wesl(SOURCE, SHADER_PATH))
        .expect("a fixed id takes any asset");
}

/// Lets the lamps light a stone's pipeline.
pub(in crate::home) fn specialize(descriptor: &mut RenderPipelineDescriptor) {
    if let Some(fragment) = descriptor.fragment.as_mut() {
        fragment.shader_defs.push(SHADER_DEF.into());
    }
}

/// Reads the lamps of the city and the hour, and with a renderer writes them to the map.
pub(in crate::home) fn add(app: &mut App) {
    let table = LampTable::parse(LAMPS_RON)
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
    app.insert_resource(table)
        .init_resource::<LanternLight>()
        .init_resource::<LampShare>()
        .init_resource::<LampMap>()
        .add_systems(
            PreUpdate,
            read_the_setting
                .after(SettingsSystems::Apply)
                .run_if(resource_exists_and_changed::<Settings>),
        )
        .add_systems(
            PostUpdate,
            (
                work_out_the_share.in_set(UpdateGlow),
                // A node that has just arrived knows its place only after this.
                (mark_lamps, map_the_lamps)
                    .chain()
                    .after(TransformSystems::Propagate),
            ),
        );
    add_writer(app);
}
