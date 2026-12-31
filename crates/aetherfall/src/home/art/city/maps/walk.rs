//! Minimum-preset assets first requested on foot. Only the house's embedded
//! colour and material maps need filtering. Its HDR light probes are cubes.
use bevy::{
    asset::AssetPath,
    prelude::*,
    render::render_resource::{TextureDimension, TextureFormat},
    tasks::ComputeTaskPool,
};
use image::{ImageBuffer, Rgba, imageops};

use super::drop_large_mips;

const ROOM_EDGE: u32 = 512;
const FIGURE_EDGE: u32 = 1024;

pub(super) fn house_model(path: &AssetPath) -> bool {
    path.source().as_str() == Some("house")
        && path.label().is_some()
        && path.path().extension().is_some_and(|ext| ext == "glb")
}

fn texture_edge(path: &AssetPath) -> Option<u32> {
    match path.source().as_str()? {
        "house" if house_model(path) || path.path().starts_with("gate-maps") => Some(ROOM_EDGE),
        "walk-trial" | "figures" if path.label().is_some() => Some(FIGURE_EDGE),
        _ => None,
    }
}

/// KTX2 maps already contain smaller levels. The Weigh House also has
/// single-level PNGs. Filter those in parallel before the first GPU upload,
/// keeping the original handles, sampler, colour space and asset usage.
pub(super) fn limit_images(
    mut events: MessageReader<AssetEvent<Image>>,
    server: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
) {
    let mut rooms = Vec::new();
    let mut saved = 0;
    for event in events.read() {
        let AssetEvent::LoadedWithDependencies { id } = *event else {
            continue;
        };
        let Some(path) = server.get_path(id) else {
            continue;
        };
        let Some(edge) = texture_edge(&path) else {
            continue;
        };
        let Some(image) = images.get_mut_untracked(id) else {
            continue;
        };
        if let Some(bytes) = drop_large_mips(image, edge) {
            saved += bytes;
        } else if house_model(&path) && image.width().max(image.height()) > edge {
            rooms.push(id);
        }
    }
    if !rooms.is_empty() {
        let reduced = ComputeTaskPool::get().scope(|scope| {
            for id in rooms {
                if let Some(image) = images.get(id) {
                    scope.spawn(async move { smaller_room_map(image).map(|map| (id, map)) });
                }
            }
        });
        for (id, map) in reduced.into_iter().flatten() {
            if let Some(image) = images.get_mut_untracked(id)
                && let Some(data) = &mut image.data
            {
                image.texture_descriptor.size.width = map.width();
                image.texture_descriptor.size.height = map.height();
                saved += data.len() - map.as_raw().len();
                *data = map.into_raw();
            }
        }
    }
    if saved > 0 {
        debug!(target: "walk_memory", "Walk textures: saved {saved} bytes");
    }
}

fn smaller_room_map(image: &Image) -> Option<image::RgbaImage> {
    let desc = &image.texture_descriptor;
    let (width, height) = (image.width(), image.height());
    let longest = width.max(height);
    if longest <= ROOM_EDGE
        || width == 0
        || height == 0
        || desc.dimension != TextureDimension::D2
        || desc.size.depth_or_array_layers != 1
        || desc.mip_level_count != 1
        || !matches!(
            desc.format,
            TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb
        )
    {
        return None;
    }
    let bytes = image.data.as_deref()?;
    if bytes.len() as u64 != u64::from(width) * u64::from(height) * 4 {
        return None;
    }
    let input = ImageBuffer::<Rgba<u8>, _>::from_raw(width, height, bytes)?;
    let scaled = |n: u32| ((n * ROOM_EDGE + longest / 2) / longest).max(1);
    Some(imageops::thumbnail(&input, scaled(width), scaled(height)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::render::render_resource::Extent3d;

    #[test]
    fn only_walking_textures_have_a_limit() {
        for (path, edge) in [
            ("house://Approach.glb#Texture9", Some(512)),
            ("house://gate-maps/front-great-gate-normal.ktx2", Some(512)),
            ("walk-trial://Tidewarden-Bevy.glb#Texture0", Some(1024)),
            ("figures://m04-moves.glb#Texture1", Some(1024)),
            ("house://hall-day-specular.ktx2", None),
            ("house://Approach.glb", None),
            ("city://modules/detail/cliff.glb#Texture0", None),
            ("houses://Approach.glb#Texture0", None),
        ] {
            assert_eq!(texture_edge(&AssetPath::from(path)), edge, "{path}");
        }
    }

    fn room_map(width: u32, height: u32) -> Image {
        Image::new_fill(
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            &[32, 127, 218, 255],
            TextureFormat::Rgba8UnormSrgb,
            default(),
        )
    }

    #[test]
    fn room_maps_keep_aspect_and_all_channels() {
        for (w, h, expected) in [
            (1024, 512, (512, 256)),
            (256, 513, (256, 512)),
            (1, 2048, (1, 512)),
        ] {
            let image = room_map(w, h);
            let result = smaller_room_map(&image).unwrap();
            assert_eq!(result.dimensions(), expected);
            assert!(result.pixels().all(|pixel| pixel.0 == [32, 127, 218, 255]));
        }
        let mut linear = room_map(1024, 2);
        linear.texture_descriptor.format = TextureFormat::Rgba8Unorm;
        assert_eq!(smaller_room_map(&linear).unwrap().dimensions(), (512, 1));
    }

    #[test]
    fn small_incomplete_and_layered_images_stay_unchanged() {
        assert!(smaller_room_map(&room_map(512, 512)).is_none());
        let mut image = room_map(1024, 512);
        image.texture_descriptor.size.depth_or_array_layers = 6;
        assert!(smaller_room_map(&image).is_none());
        image.texture_descriptor.size.depth_or_array_layers = 1;
        image.texture_descriptor.mip_level_count = 2;
        assert!(smaller_room_map(&image).is_none());
        image.texture_descriptor.mip_level_count = 1;
        image.data.as_mut().unwrap().pop();
        assert!(smaller_room_map(&image).is_none());
    }
}
