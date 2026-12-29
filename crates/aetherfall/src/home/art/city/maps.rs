//! Use a smaller level already in the checked KTX2 map. Keep the handle shared by all
//! the modules, the original sampler and colour space, and the rest of the mip chain.

use bevy::{prelude::*, render::render_resource::TextureDimension};

use super::{GARDENS_SOURCE, StartupGraphics};

/// Garden GLBs load their maps as dependencies, without the city's pre-load pass.
/// The renderer reads the same Added event after PostUpdate. Edit in place before
/// extraction, without a second change event or another upload on the next frame.
pub(super) fn limit_garden_images(
    graphics: Res<StartupGraphics>,
    mut events: MessageReader<AssetEvent<Image>>,
    server: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
) {
    let Some(edge) = graphics.garden_map_edge() else {
        return;
    };
    for event in events.read() {
        if let AssetEvent::Added { id } = *event
            && let Some(path) = server.get_path(id)
            && path.source().as_str() == Some(GARDENS_SOURCE)
            && let Some(image) = images.get_mut_untracked(id)
            && let Some(saved) = drop_large_mips(image, edge)
        {
            debug!("Garden map: {path} reduced to {edge} or smaller, saved {saved} bytes");
        }
    }
}

/// One total in the log, regardless of how many batches fit in RAM.
#[derive(Default)]
pub(super) struct Savings {
    edge: Option<u32>,
    changed: usize,
    bytes: u64,
}

impl Savings {
    pub(super) fn limit_size(
        &mut self,
        handles: &[Handle<Image>],
        images: &mut Assets<Image>,
        edge: u32,
    ) {
        self.edge = Some(edge);
        for handle in handles {
            if let Some(mut image) = images.get_mut(handle)
                && let Some(bytes) = drop_large_mips(&mut image, edge)
            {
                self.bytes += bytes as u64;
                self.changed += 1;
            }
        }
    }

    pub(super) fn report(&self) {
        if let Some(edge) = self.edge {
            info!(
                "Rock City maps: maximum edge {edge}, reduced {} maps, saved {} MiB before upload",
                self.changed,
                self.bytes >> 20
            );
        }
    }
}

/// Bevy's KTX2 loader stores a single layer from the largest mip to the smallest.
/// Only change a complete chain with a usable, block-aligned new base level.
fn drop_large_mips(image: &mut Image, edge: u32) -> Option<usize> {
    let desc = &mut image.texture_descriptor;
    if desc.dimension != TextureDimension::D2
        || desc.size.depth_or_array_layers != 1
        || desc.mip_level_count <= 1
        || desc.size.width.max(desc.size.height) <= edge
    {
        return None;
    }
    let data = image.data.as_mut()?;
    let mut total = 0;
    let mut base = None;
    for mip in 0..desc.mip_level_count {
        let size = desc.size.mip_level_size(mip, desc.dimension);
        if base.is_none() && size.width.max(size.height) <= edge {
            base = Some((mip, size, total));
        }
        total += desc.format.theoretical_memory_footprint(size);
    }
    let (mip, size, skipped) = base?;
    let (width, height) = desc.format.block_dimensions();
    if total != data.len() as u64
        || !size.width.is_multiple_of(width)
        || !size.height.is_multiple_of(height)
    {
        return None;
    }
    let skipped = usize::try_from(skipped).ok()?;
    *data = data.split_off(skipped);
    desc.size = size;
    desc.mip_level_count -= mip;
    Some(skipped)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use bevy::{
        image::{CompressedImageFormats, ImageLoader},
        render::render_resource::{Extent3d, TextureFormat},
    };

    use super::*;

    #[test]
    fn only_garden_dependencies_shrink_in_the_frame_they_arrive() {
        let mut app = App::new();
        let folder = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/models/table/textures"
        );
        super::super::register_folder(&mut app, GARDENS_SOURCE, folder.into());
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin {
                file_path: folder.into(),
                ..default()
            },
        ))
        .init_asset::<Image>()
        .register_asset_loader(ImageLoader::new(CompressedImageFormats::BC))
        .insert_resource(StartupGraphics::Minimum)
        .add_systems(
            PostUpdate,
            limit_garden_images.after(bevy::asset::AssetEventSystems),
        );
        let server = app.world().resource::<AssetServer>();
        let plant = server.load::<Image>("gardens://metal_base.ktx2");
        let table = server.load::<Image>("metal_base.ktx2");
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            app.update();
            let images = app.world().resource::<Assets<Image>>();
            if let Some(image) = images.get(&plant) {
                assert_eq!(image.width(), 512);
                if let Some(original) = images.get(&table) {
                    assert_eq!(original.width(), 2048);
                    break;
                }
            }
            assert!(Instant::now() < deadline, "the table maps did not load");
            std::thread::yield_now();
        }
    }

    fn city_map() -> Image {
        let mut image = Image::default();
        let desc = &mut image.texture_descriptor;
        desc.format = TextureFormat::Bc7RgbaUnormSrgb;
        desc.size = Extent3d {
            width: 32,
            height: 16,
            depth_or_array_layers: 1,
        };
        desc.mip_level_count = 6;
        // The last three levels each need a whole BC7 block.
        image.data = Some(
            [
                vec![0; 512],
                vec![1; 128],
                vec![2; 32],
                vec![3; 16],
                vec![4; 16],
                vec![5; 16],
            ]
            .concat(),
        );
        image
    }

    #[test]
    fn the_new_base_keeps_the_compressed_blocks_and_all_smaller_levels() {
        let mut image = city_map();
        assert_eq!(drop_large_mips(&mut image, 8), Some(640));
        let desc = &image.texture_descriptor;
        assert_eq!((desc.size.width, desc.size.height), (8, 4));
        assert_eq!(desc.mip_level_count, 4);
        assert_eq!(desc.format, TextureFormat::Bc7RgbaUnormSrgb);
        assert_eq!(
            image.data.as_ref().unwrap(),
            &[vec![2; 32], vec![3; 16], vec![4; 16], vec![5; 16]].concat()
        );
        assert_eq!(drop_large_mips(&mut image, 8), None);
    }

    #[test]
    fn no_replacement_for_an_incomplete_or_unsuitable_map() {
        let mut image = city_map();
        assert_eq!(drop_large_mips(&mut image, 32), None);
        assert_eq!(
            drop_large_mips(&mut image, 4),
            None,
            "4 by 2 is not block aligned"
        );
        image.data.as_mut().unwrap().pop();
        assert_eq!(drop_large_mips(&mut image, 8), None);
        assert_eq!(image.texture_descriptor.size.width, 32);
        assert_eq!(image.texture_descriptor.mip_level_count, 6);
        assert_eq!(image.data.unwrap().len(), 719);
        assert_eq!(drop_large_mips(&mut Image::default(), 1), None);
    }
}
