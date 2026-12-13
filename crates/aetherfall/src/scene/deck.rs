//! Fitted masonry drawn as the deck plate's own surface.

use af_sim::Half;
use bevy::{
    asset::{LoadState, RenderAssetUsages},
    image::{
        CompressedImageFormatSupport, CompressedImageFormats, ImageLoaderSettings, ImageSampler,
        ImageSamplerDescriptor,
    },
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

const ATLAS: &str = "models/table/textures/masonry_base.ktx2";
const ATLAS_SIZE: f32 = 2048.0;
const TEXELS_PER_METRE: f32 = 3.5;
// Texel centres inside individual stones in the paving swatch (column 2, row 0).
// The joints are fitted in the mesh, so each UV patch stays inside one stone.
const STONE_CENTRES: [Vec2; 4] = [
    Vec2::new(1100.5, 76.5),
    Vec2::new(1160.5, 196.5),
    Vec2::new(1100.5, 316.5),
    Vec2::new(1460.5, 316.5),
];
const SIDE_TEXEL: Vec2 = Vec2::new(1220.5, 316.5);
const PAVING_REFERENCE: Color = Color::srgb_u8(163, 154, 138);

const FIELD_STONE_M: Vec2 = Vec2::new(16.0, 9.0);
const COURSE_WIDTH_M: f32 = 2.4;
const COURSE_STONE_M: Vec2 = Vec2::splat(12.0);
const JOINT_SHOULDER_M: f32 = 0.32;

#[derive(Component)]
pub(super) struct PendingAtlas(pub Handle<Image>);

pub(super) fn request_atlas(
    server: Option<&AssetServer>,
    compression: Option<&CompressedImageFormatSupport>,
) -> Option<Handle<Image>> {
    let server = server?;
    if !compression?.0.contains(CompressedImageFormats::BC) {
        return None;
    }
    Some(
        server
            .load_builder()
            .with_settings(|settings: &mut ImageLoaderSettings| {
                settings.is_srgb = true;
                settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                    // Match Home's sampler on this shared path whichever scene loads it first.
                    lod_max_clamp: 5.0,
                    ..ImageSamplerDescriptor::linear()
                });
            })
            .load(ATLAS),
    )
}

pub(super) fn finish_atlas(
    server: Option<Res<AssetServer>>,
    mut commands: Commands,
    mut materials: ResMut<Assets<StandardMaterial>>,
    decks: Query<(Entity, &PendingAtlas, &MeshMaterial3d<StandardMaterial>)>,
) {
    let Some(server) = server else { return };
    for (entity, pending, material) in &decks {
        match server.get_load_state(pending.0.id()) {
            Some(LoadState::Loaded) => {
                if let Some(mut material) = materials.get_mut(&material.0) {
                    apply_atlas(&mut material, pending.0.clone());
                }
            }
            Some(LoadState::Failed(_)) => {}
            _ => continue,
        }
        commands.entity(entity).remove::<PendingAtlas>();
    }
}

fn apply_atlas(material: &mut StandardMaterial, atlas: Handle<Image>) {
    // PBR multiplies the decoded sRGB texture and the faction tint in linear light.
    // Normalise around a representative paving texel to retain the deck palette.
    let tint = material.base_color.to_linear();
    let stone = PAVING_REFERENCE.to_linear();
    material.base_color = Color::linear_rgba(
        tint.red / stone.red,
        tint.green / stone.green,
        tint.blue / stone.blue,
        tint.alpha,
    );
    material.base_color_texture = Some(atlas);
}

pub(super) fn mesh([width, thickness, depth]: [f32; 3], half: Half) -> Mesh {
    let mut plate = Plate::default();
    let [x, y, z] = [width, thickness, depth].map(|size| size * 0.5);
    let [nw, ne, se, sw] = corners(Rect::new(-x, -z, x, z), y);
    let [base_nw, base_ne, base_se, base_sw] = corners(Rect::new(-x, -z, x, z), -y);
    for (face, normal) in [
        ([base_ne, base_nw, nw, ne], Vec3::NEG_Z),
        ([base_se, base_ne, ne, se], Vec3::X),
        ([base_sw, base_se, se, sw], Vec3::Z),
        ([base_nw, base_sw, sw, nw], Vec3::NEG_X),
        ([base_nw, base_ne, base_se, base_sw], Vec3::NEG_Y),
    ] {
        let start = plate.push_corners(face, normal, [SIDE_TEXEL; 4], [1.0; 4]);
        plate.quad([start, start + 1, start + 2, start + 3]);
    }

    // The top partitions the same rectangle as the original slab. Only the
    // island's perimeter gets edge courses, leaving a single joint at the hinge.
    let course = COURSE_WIDTH_M.min(width.min(depth) / 4.0);
    let west = -x + course;
    let east = x - course;
    let (north, south) = match half {
        Half::North => {
            plate.pave(Rect::new(west, -z, east, -z + course), y, true);
            (-z + course, z)
        }
        Half::South => {
            plate.pave(Rect::new(west, z - course, east, z), y, true);
            (-z, z - course)
        }
    };
    plate.pave(Rect::new(-x, -z, west, z), y, true);
    plate.pave(Rect::new(east, -z, x, z), y, true);
    plate.pave(Rect::new(west, north, east, south), y, false);
    plate.into_mesh()
}

fn corners(area: Rect, y: f32) -> [[f32; 3]; 4] {
    let (min, max) = (area.min, area.max);
    [
        [min.x, y, min.y],
        [max.x, y, min.y],
        [max.x, y, max.y],
        [min.x, y, max.y],
    ]
}

fn cut(min: f32, max: f32, index: f32, count: usize) -> f32 {
    if index <= 0.0 {
        min
    } else if index >= count as f32 {
        max
    } else {
        min + (max - min) * index / count as f32
    }
}

#[derive(Default)]
struct Plate {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl Plate {
    fn pave(&mut self, area: Rect, y: f32, edge_course: bool) {
        let target = if edge_course {
            COURSE_STONE_M
        } else {
            FIELD_STONE_M
        };
        let count = (area.size() / target).round().max(Vec2::ONE).as_uvec2();
        let (cols, rows) = (count.x as usize, count.y as usize);
        for row in 0..rows {
            let stagger = !edge_course && cols > 1 && row % 2 == 1;
            let offset = if stagger { 0.5 } else { 0.0 };
            let z_at = |i| cut(area.min.y, area.max.y, i as f32, rows);
            let x_at = |i| cut(area.min.x, area.max.x, i as f32 - offset, cols);
            for col in 0..cols + usize::from(stagger) {
                let stone = Rect::new(x_at(col), z_at(row), x_at(col + 1), z_at(row + 1));
                self.stone(stone, y, edge_course);
            }
        }
    }

    fn stone(&mut self, area: Rect, y: f32, edge_course: bool) {
        let seed = (self.positions.len() as u32).wrapping_mul(0x9e37_79b9);
        let centre = STONE_CENTRES[((seed >> 16) as usize) % STONE_CENTRES.len()];
        let wear = ((seed >> 24) as f32 / 255.0 - 0.5) * 0.14;
        let course_tone = if edge_course { 1.06 } else { 1.0 };
        let face = course_tone + wear;
        let shoulder = JOINT_SHOULDER_M.min(area.width().min(area.height()) / 4.0);
        let inset = Rect::from_corners(
            area.min + Vec2::splat(shoulder),
            area.max - Vec2::splat(shoulder),
        );
        let uv = |p: [f32; 3]| centre + (Vec2::new(p[0], p[2]) - area.center()) * TEXELS_PER_METRE;

        // A shaded joint shoulder around each face keeps both surfaces on the
        // original plane. Adjacent stones meet at their shared outer edges.
        let outer = corners(area, y);
        let inner = corners(inset, y);
        let rim = self.push_corners(outer, Vec3::Y, outer.map(uv), [face * 0.67; 4]);
        let top = self.push_corners(
            inner,
            Vec3::Y,
            inner.map(uv),
            [face + 0.02, face, face - 0.03, face - 0.01],
        );
        for i in 0..4 {
            let next = (i + 1) % 4;
            self.quad([rim + next, rim + i, top + i, top + next]);
        }
        self.quad([top + 3, top + 2, top + 1, top]);
    }

    fn push_corners(
        &mut self,
        corners: [[f32; 3]; 4],
        normal: Vec3,
        texels: [Vec2; 4],
        light: [f32; 4],
    ) -> u32 {
        let start = self.positions.len() as u32;
        self.positions.extend(corners);
        self.normals.extend([normal.to_array(); 4]);
        self.uvs
            .extend(texels.map(|uv| (uv / ATLAS_SIZE).to_array()));
        self.colors
            .extend(light.map(|value| [value, value, value, 1.0]));
        start
    }

    fn quad(&mut self, [a, b, c, d]: [u32; 4]) {
        self.indices.extend([a, b, c, a, c, d]);
    }

    fn into_mesh(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
        .with_inserted_indices(Indices::U32(self.indices))
    }
}

#[cfg(test)]
mod tests {
    use std::{
        thread,
        time::{Duration, Instant},
    };

    use bevy::{
        asset::{AssetApp, AssetPlugin},
        image::ImageLoader,
        mesh::VertexAttributeValues,
        render::render_resource::TextureFormat,
    };

    use super::*;

    #[test]
    fn battle_atlas_matches_home_and_keeps_mip_five_samples_inside_the_paving_cell() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin {
                file_path: concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets").into(),
                ..default()
            },
        ))
        .init_asset::<Image>()
        .register_asset_loader(ImageLoader::new(CompressedImageFormats::BC));
        app.finish();
        app.cleanup();

        let server = app.world().resource::<AssetServer>();
        let unsupported = CompressedImageFormatSupport(CompressedImageFormats::NONE);
        assert!(request_atlas(Some(server), Some(&unsupported)).is_none());
        let bc = CompressedImageFormatSupport(CompressedImageFormats::BC);
        let handle = request_atlas(Some(server), Some(&bc)).expect("BC atlas request");
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            app.update();
            let server = app.world().resource::<AssetServer>();
            match server.get_load_state(handle.id()) {
                Some(LoadState::Loaded) => break,
                Some(LoadState::Failed(error)) => panic!("loading the deck atlas failed: {error}"),
                _ => {}
            }
            assert!(
                Instant::now() < deadline,
                "timed out loading the deck atlas"
            );
            thread::sleep(Duration::from_millis(1));
        }

        let image = app
            .world()
            .resource::<Assets<Image>>()
            .get(&handle)
            .unwrap();
        assert_eq!(
            image.texture_descriptor.format,
            TextureFormat::Bc7RgbaUnormSrgb
        );
        let ImageSampler::Descriptor(sampler) = &image.sampler else {
            panic!("the battle atlas needs an explicit sampler");
        };
        assert_eq!(
            *sampler,
            ImageSamplerDescriptor {
                lod_max_clamp: 5.0,
                ..ImageSamplerDescriptor::linear()
            }
        );
        assert!(image.texture_descriptor.mip_level_count > 5);
        let atlas_size = image.size_f32();
        assert_eq!(atlas_size, Vec2::splat(ATLAS_SIZE));

        // Bilinear sampling can touch a neighbouring cell within half a mip texel.
        // Measure the safe region in base-level texels, starting with paving's 512 px cell.
        let margin = Vec2::splat(2.0_f32.powf(sampler.lod_max_clamp) * 0.5);
        let safe = Rect::from_corners(
            Vec2::new(1024.0, 0.0) + margin,
            Vec2::new(1536.0, 512.0) - margin,
        );
        for half in [Half::North, Half::South] {
            // The wide plates include staggered rows clipped at both ends. The
            // narrow custom plate also clips the perimeter course width.
            for [width, depth] in [
                [260.0, 130.0],
                [150.0, 76.0],
                [150.0, 74.0],
                [60.0, 30.0],
                [2.0, 4.0],
            ] {
                let mesh = mesh([width, 4.0, depth], half);
                let Some(VertexAttributeValues::Float32x2(uvs)) =
                    mesh.attribute(Mesh::ATTRIBUTE_UV_0)
                else {
                    panic!("deck UVs should have two channels");
                };
                // This rectangle is convex, so checking every vertex also covers
                // interpolation within faces, joint shoulders, sides and bottom.
                for (vertex, uv) in uvs.iter().enumerate() {
                    let texel = Vec2::from_array(*uv) * atlas_size;
                    assert!(
                        safe.contains(texel),
                        "{half:?} {width}x{depth} vertex {vertex} samples outside paving at {texel:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn fitted_stones_cover_the_original_top_with_outward_winding() {
        for half in [Half::North, Half::South] {
            for [width, depth] in [[260.0, 130.0], [150.0, 74.0], [2.0, 4.0]] {
                let mesh = mesh([width, 4.0, depth], half);
                let positions = mesh
                    .attribute(Mesh::ATTRIBUTE_POSITION)
                    .unwrap()
                    .as_float3()
                    .unwrap();
                let normals = mesh
                    .attribute(Mesh::ATTRIBUTE_NORMAL)
                    .unwrap()
                    .as_float3()
                    .unwrap();
                let Some(Indices::U32(indices)) = mesh.indices() else {
                    panic!("deck should use indexed triangles");
                };
                let (triangles, remainder) = indices.as_chunks::<3>();
                assert!(remainder.is_empty());
                let mut top_area = 0.0;
                let mut top_triangles = 0;
                for face in triangles {
                    let [i, j, k] = face.map(|index| index as usize);
                    let [a, b, c] = [i, j, k].map(|index| Vec3::from_array(positions[index]));
                    let normal = Vec3::from_array(normals[i]);
                    let twice_area = (b - a).cross(c - a).dot(normal);
                    assert!(twice_area > 0.0);
                    if normal == Vec3::Y {
                        assert_eq!([a.y, b.y, c.y], [2.0; 3]);
                        for point in [a, b, c] {
                            assert!(point.x.abs() <= width / 2.0);
                            assert!(point.z.abs() <= depth / 2.0);
                        }
                        top_area += f64::from(twice_area) / 2.0;
                        top_triangles += 1;
                    }
                }
                assert!(top_triangles >= 30);
                assert!((top_area - f64::from(width * depth)).abs() < 0.01);
            }
        }
    }

    #[test]
    fn stone_uvs_keep_world_scale_and_vertex_shading_survives_without_the_atlas() {
        let mesh = mesh([150.0, 4.0, 76.0], Half::North);
        let positions = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let Some(VertexAttributeValues::Float32x2(uvs)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0)
        else {
            panic!("deck UVs should have two channels");
        };
        let Some(VertexAttributeValues::Float32x4(colors)) = mesh.attribute(Mesh::ATTRIBUTE_COLOR)
        else {
            panic!("deck colours should have four channels");
        };

        assert_eq!(positions.len(), uvs.len());
        assert_eq!(positions.len(), colors.len());
        assert!(colors.iter().all(|color| color[3] == 1.0));

        // The sides and bottom use a single sample. Each group of eight top
        // vertices is a stone's outer joint and inner face.
        let sides = 5 * 4;
        let (stones, remainder) = positions[sides..].as_chunks::<8>();
        assert!(remainder.is_empty());
        for ((points, uvs), colors) in stones
            .iter()
            .zip(uvs[sides..].as_chunks::<8>().0)
            .zip(colors[sides..].as_chunks::<8>().0)
        {
            let texel = |i: usize| Vec2::from_array(uvs[i]) * ATLAS_SIZE;
            let centre = (texel(0) + texel(2)) * 0.5;
            assert!(STONE_CENTRES.iter().any(|c| c.abs_diff_eq(centre, 0.001)));
            for i in 0..8 {
                let [x, _, z] = points[i];
                let [x0, _, z0] = points[0];
                let expected = Vec2::new(x - x0, z - z0) * TEXELS_PER_METRE;
                assert!((texel(i) - texel(0)).abs_diff_eq(expected, 0.001));
                assert!((1040.0..1520.0).contains(&texel(i).x));
                assert!((16.0..496.0).contains(&texel(i).y));
            }
            assert!(colors[4..].iter().all(|face| face[0] > colors[0][0]));
        }
    }

    #[test]
    fn the_atlas_is_colour_balanced_in_linear_light_and_preserves_alpha() {
        for (alpha, mode) in [(1.0, AlphaMode::Opaque), (0.25, AlphaMode::Blend)] {
            let tint = Color::srgba(0.21, 0.46, 0.49, alpha);
            let mut material = StandardMaterial {
                base_color: tint,
                alpha_mode: mode,
                ..default()
            };
            let atlas = Handle::default();
            apply_atlas(&mut material, atlas.clone());
            assert_eq!(material.base_color_texture, Some(atlas));
            assert_eq!(material.alpha_mode, mode);
            let stone = PAVING_REFERENCE.to_linear();
            let applied = material.base_color.to_linear();
            let tint = tint.to_linear();
            assert_eq!(applied.alpha, tint.alpha);
            let visible = Vec3::new(
                applied.red * stone.red,
                applied.green * stone.green,
                applied.blue * stone.blue,
            );
            assert!(visible.abs_diff_eq(Vec3::new(tint.red, tint.green, tint.blue), 0.00001));
        }
    }
}
