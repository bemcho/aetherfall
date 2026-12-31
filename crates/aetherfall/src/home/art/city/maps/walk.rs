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

fn house_model(path: &AssetPath) -> bool {
    path.source().as_str() == Some("house")
        && path.label().is_some()
        && path.path().extension().is_some_and(|ext| ext == "glb")
}

fn texture_edge(path: &AssetPath) -> Option<u32> {
    match path.source().as_str()? {
        "house" if house_model(path) || path.path().starts_with("gate-maps") => Some(ROOM_EDGE),
        "walk-trial" | "figures" | "walk-motion" if path.label().is_some() => Some(FIGURE_EDGE),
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
        let started = std::time::Instant::now();
        let count = rooms.len();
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
        debug!(target: "walk_memory", "Walk room maps: {count} in {} us", started.elapsed().as_micros());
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
    Some(room_thumbnail(&input))
}

fn room_thumbnail(input: &ImageBuffer<Rgba<u8>, &[u8]>) -> image::RgbaImage {
    let (width, height) = input.dimensions();
    let longest = u64::from(width.max(height));
    let scaled =
        |n: u32| ((u64::from(n) * u64::from(ROOM_EDGE) + longest / 2) / longest).max(1) as u32;
    let (w, h) = (scaled(width), scaled(height));
    // House PNGs usually shrink by an exact number of columns. Keep the
    // general filter for other ratios and unusually tall sampling blocks.
    if height <= h * 16 && width.is_multiple_of(w) {
        match width / w {
            2 => return average_columns::<2>(input, w, h),
            4 => return average_columns::<4>(input, w, h),
            8 => return average_columns::<8>(input, w, h),
            _ => {}
        }
    }
    imageops::thumbnail(input, w, h)
}

/// Read consecutive RGBA blocks across the source rows. Match image's
/// thumbnail row boundaries and round once, after summing all four channels.
fn average_columns<const N: usize>(
    input: &ImageBuffer<Rgba<u8>, &[u8]>,
    width: u32,
    height: u32,
) -> image::RgbaImage {
    let pixels = input.as_raw().as_chunks::<4>().0;
    let blocks = pixels.as_chunks::<N>().0;
    let stride = width as usize;
    let step = input.height() as f32 / height as f32;
    let mut output = image::RgbaImage::new(width, height);
    // At most 8 columns by 16 rows of 8-bit values fit comfortably in u16.
    let mut sums = vec![[0u16; 4]; stride];
    for (y, row) in output.rows_mut().enumerate() {
        let start = y as f32 * step;
        let first = start.ceil() as usize;
        let end = ((start + step).ceil() as usize).min(input.height() as usize);
        sums.fill([0; 4]);
        for source in blocks[first * stride..end * stride].chunks_exact(stride) {
            for (sum, block) in sums.iter_mut().zip(source) {
                for pixel in block {
                    for channel in 0..4 {
                        sum[channel] += u16::from(pixel[channel]);
                    }
                }
            }
        }
        let count = ((end - first) * N) as u16;
        for (pixel, sum) in row.zip(&sums) {
            pixel.0 = sum.map(|value| ((value + count / 2) / count) as u8);
        }
    }
    output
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
            ("walk-motion://m04-moves.glb#Texture1", Some(1024)),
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
    fn room_filter_matches_thumbnail_including_alpha_rounding_and_partial_rows() {
        for (w, h) in [
            (1024, 17),
            (2048, 131),
            (4096, 11),
            (4096, 273),
            (1024, 2048),
            (1024, 1058),
            (1536, 7),
        ] {
            let mut source = room_map(w, h);
            let bytes = source.data.as_mut().unwrap();
            for (i, byte) in bytes.iter_mut().enumerate() {
                *byte = (i.wrapping_mul(71) ^ (i >> 7)) as u8;
            }
            let input = ImageBuffer::<Rgba<u8>, _>::from_raw(w, h, bytes.as_slice()).unwrap();
            let scaled = |n: u32| ((n * ROOM_EDGE + w.max(h) / 2) / w.max(h)).max(1);
            let expected = imageops::thumbnail(&input, scaled(w), scaled(h));
            assert!(smaller_room_map(&source).unwrap() == expected, "{w} by {h}");
        }
    }

    #[test]
    #[ignore = "compares every embedded PNG in the installed Weigh House"]
    fn installed_room_maps_match_thumbnail_byte_for_byte() {
        use bevy::gltf::gltf;
        use std::time::{Duration, Instant};

        let house = crate::home::art::city::walk_folder().unwrap().join("house");
        let mut reference = Duration::ZERO;
        let mut filtered = Duration::ZERO;
        let mut count = 0;
        for file in ["Approach.glb", "GreatHall-near.glb", "GreatHall-far.glb"] {
            let model = gltf::Gltf::open(house.join(file)).unwrap();
            let blob = model.blob.as_deref().unwrap();
            for map in model.images() {
                let gltf::image::Source::View { view, mime_type } = map.source() else {
                    panic!("expected embedded image in {file}");
                };
                assert_eq!(mime_type, "image/png");
                let data = &blob[view.offset()..view.offset() + view.length()];
                let rgba = image::load_from_memory(data).unwrap().into_rgba8();
                let (w, h) = rgba.dimensions();
                let input =
                    ImageBuffer::<Rgba<u8>, _>::from_raw(w, h, rgba.as_raw().as_slice()).unwrap();
                let scaled = |n: u32| ((n * ROOM_EDGE + w.max(h) / 2) / w.max(h)).max(1);
                let started = Instant::now();
                let original = imageops::thumbnail(&input, scaled(w), scaled(h));
                reference += started.elapsed();
                let started = Instant::now();
                let result = room_thumbnail(&input);
                filtered += started.elapsed();
                assert!(result == original, "{file} image {}", map.index());
                count += 1;
            }
        }
        assert_eq!(count, 32);
        println!("{count} maps, sequential thumbnail {reference:?}, room filter {filtered:?}");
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
