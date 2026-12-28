//! Use a smaller level already in the checked KTX2 map. Keep the handle shared by all
//! the modules, the original sampler and colour space, and the rest of the mip chain.

use bevy::{prelude::*, render::render_resource::TextureDimension};

pub(super) fn limit_size(handles: &[Handle<Image>], images: &mut Assets<Image>, edge: u32) {
    let mut saved = 0;
    let mut changed = 0;
    for handle in handles {
        if let Some(mut image) = images.get_mut(handle)
            && let Some(bytes) = drop_large_mips(&mut image, edge)
        {
            saved += bytes;
            changed += 1;
        }
    }
    info!(
        "Rock City maps: maximum edge {edge}, reduced {changed} maps, saved {} MiB before upload",
        saved >> 20
    );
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
    use bevy::render::render_resource::{Extent3d, TextureFormat};

    use super::*;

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
