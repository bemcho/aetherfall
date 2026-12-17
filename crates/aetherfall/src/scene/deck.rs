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
const PLAIN_TEXEL: Vec2 = Vec2::new(1220.5, 316.5);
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
    cover: Query<&super::cover::Cover>,
    mut commands: Commands,
    mut materials: ResMut<Assets<StandardMaterial>>,
    decks: Query<(Entity, &PendingAtlas, &MeshMaterial3d<StandardMaterial>)>,
) {
    let Some(server) = server else { return };
    let cover = cover.single().ok();
    for (entity, pending, material) in &decks {
        match server.get_load_state(pending.0.id()) {
            Some(LoadState::Loaded) => {
                // Bevy drops the old material before retrying a missing GPU texture.
                if cover.is_some_and(|cover| cover.uploaded != Some(pending.0.id())) {
                    continue;
                }
                let Some(mut material) = materials.get_mut(&material.0) else {
                    continue;
                };
                apply_atlas(&mut material, pending.0.clone());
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
    let hinge = match half {
        Half::North => ([base_sw, base_se, se, sw], Vec3::Z),
        Half::South => ([base_ne, base_nw, nw, ne], Vec3::NEG_Z),
    };
    for (face, normal) in [hinge, ([base_nw, base_ne, base_se, base_sw], Vec3::NEG_Y)] {
        let start = plate.push_corners(face, normal, [PLAIN_TEXEL; 4], [1.0; 4]);
        plate.quad([start, start + 1, start + 2, start + 3]);
    }

    // The top partitions the same rectangle as the original slab. Only the
    // island's perimeter gets edge courses, leaving a single joint at the hinge.
    let course = COURSE_WIDTH_M.min(width.min(depth) / 4.0);
    let west = -x + course;
    let east = x - course;
    let (end_course, north, south) = match half {
        Half::North => (Rect::new(west, -z, east, -z + course), -z + course, z),
        Half::South => (Rect::new(west, z - course, east, z), -z, z - course),
    };

    // Keep the original finish sequence (five slab quads, then eight vertices per top stone).
    let mut finish_seed = 20_u32;
    for (area, edge_course) in [
        (end_course, true),
        (Rect::new(-x, -z, west, z), true),
        (Rect::new(east, -z, x, z), true),
        (Rect::new(west, north, east, south), false),
    ] {
        for stone in paving_stones(area, edge_course) {
            let seed = finish_seed.wrapping_mul(0x9e37_79b9);
            finish_seed += 8;
            let centre = STONE_CENTRES[((seed >> 16) as usize) % STONE_CENTRES.len()];
            let wear = ((seed >> 24) as f32 / 255.0 - 0.5) * 0.14;
            let shoulder = JOINT_SHOULDER_M.min(stone.width().min(stone.height()) / 4.0);
            let tone = if edge_course { 1.06 } else { 1.0 };
            plate.stone(stone, y, centre, tone + wear, shoulder);

            if edge_course {
                let [nw, ne, se, sw] = corners(stone, y);
                // Use the stone's own edge so end-course cuts and corner pieces wrap exactly.
                for (exposed, edge, normal) in [
                    (
                        half == Half::North && stone.min.y == -z,
                        [ne, nw],
                        Vec3::NEG_Z,
                    ),
                    (stone.max.x == x, [se, ne], Vec3::X),
                    (half == Half::South && stone.max.y == z, [sw, se], Vec3::Z),
                    (stone.min.x == -x, [nw, sw], Vec3::NEG_X),
                ] {
                    if exposed {
                        plate.side_stone(edge, normal, centre, 1.02 + wear * 0.65, shoulder);
                    }
                }
            }
        }
    }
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

fn paving_stones(area: Rect, edge_course: bool) -> impl Iterator<Item = Rect> {
    let target = if edge_course {
        COURSE_STONE_M
    } else {
        FIELD_STONE_M
    };
    let count = (area.size() / target).round().max(Vec2::ONE).as_uvec2();
    let (cols, rows) = (count.x as usize, count.y as usize);
    (0..rows).flat_map(move |row| {
        let stagger = !edge_course && cols > 1 && row % 2 == 1;
        let offset = if stagger { 0.5 } else { 0.0 };
        let z_at = |i| cut(area.min.y, area.max.y, i as f32, rows);
        let (north, south) = (z_at(row), z_at(row + 1));
        let x_at = move |i| cut(area.min.x, area.max.x, i as f32 - offset, cols);
        (0..cols + usize::from(stagger))
            .map(move |col| Rect::new(x_at(col), north, x_at(col + 1), south))
    })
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
    fn stone(&mut self, area: Rect, y: f32, centre: Vec2, face: f32, shoulder: f32) {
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

    fn side_stone(
        &mut self,
        edge: [[f32; 3]; 2],
        normal: Vec3,
        centre: Vec2,
        face: f32,
        shoulder: f32,
    ) {
        let [a, b] = edge.map(Vec3::from_array);
        let across = Vec3::Y.cross(normal);
        let inset = across * shoulder;
        let outer = [Vec3::new(a.x, -a.y, a.z), Vec3::new(b.x, -b.y, b.z), b, a];
        let inner = [outer[0] + inset, outer[1] - inset, b - inset, a + inset];
        let middle = (a + b) * 0.5;
        let uv = |p: Vec3| centre + Vec2::new((p - middle).dot(across), -p.y) * TEXELS_PER_METRE;

        // One course covers the full edge. Shade the vertical joints and the foot in-plane.
        let joint = [face * 0.69, face * 0.69, face * 0.78, face * 0.78];
        let light = [face * 0.89, face * 0.89, face, face];
        let rim = self.push_corners(outer.map(|p| p.to_array()), normal, outer.map(uv), joint);
        let wall = self.push_corners(inner.map(|p| p.to_array()), normal, inner.map(uv), light);
        self.quad([rim, wall, wall + 3, rim + 3]);
        self.quad([wall, wall + 1, wall + 2, wall + 3]);
        self.quad([wall + 1, rim + 1, rim + 2, wall + 2]);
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
    fn fitted_stones_cover_the_original_slab_with_outward_winding() {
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
                let bounds = Vec3::new(width / 2.0, 2.0, depth / 2.0);
                let mut faces = [
                    (Vec3::Y, width * depth),
                    (Vec3::NEG_Y, width * depth),
                    (Vec3::X, 4.0 * depth),
                    (Vec3::NEG_X, 4.0 * depth),
                    (Vec3::Z, 4.0 * width),
                    (Vec3::NEG_Z, 4.0 * width),
                ]
                .map(|(normal, expected)| (normal, expected, 0.0_f64));
                let mut top_triangles = 0;
                for face in triangles {
                    let [i, j, k] = face.map(|index| index as usize);
                    let [a, b, c] = [i, j, k].map(|index| Vec3::from_array(positions[index]));
                    let normal = Vec3::from_array(normals[i]);
                    let twice_area = (b - a).cross(c - a).dot(normal);
                    assert!(twice_area > 0.0);
                    assert_eq!([normals[i], normals[j], normals[k]], [normal.to_array(); 3]);
                    let plane = bounds.dot(normal.abs());
                    for point in [a, b, c] {
                        assert!(point.abs().cmple(bounds).all());
                        assert_eq!(point.dot(normal), plane);
                    }
                    let (_, _, area) = faces.iter_mut().find(|face| face.0 == normal).unwrap();
                    *area += f64::from(twice_area) / 2.0;
                    top_triangles += usize::from(normal == Vec3::Y);
                }
                assert!(top_triangles >= 30);
                for (normal, expected, area) in faces {
                    assert!(
                        (area - f64::from(expected)).abs() < 0.01,
                        "{half:?} {width}x{depth} {normal:?}: expected {expected}, got {area}"
                    );
                }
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

        // Each group of eight upward-facing vertices belongs to a single top stone.
        let normals = mesh
            .attribute(Mesh::ATTRIBUTE_NORMAL)
            .unwrap()
            .as_float3()
            .unwrap();
        let top: Vec<_> = (0..positions.len())
            .filter(|&i| normals[i] == Vec3::Y.to_array())
            .collect();
        let (stones, remainder) = top.as_chunks::<8>();
        assert!(remainder.is_empty());
        assert!(!stones.is_empty());
        for &stone in stones {
            let points = stone.map(|i| positions[i]);
            let texel = |i: usize| Vec2::from_array(uvs[stone[i]]) * ATLAS_SIZE;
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
            assert!(
                stone[4..]
                    .iter()
                    .all(|&i| colors[i][0] > colors[stone[0]][0])
            );
        }
    }

    #[test]
    fn exterior_stones_follow_top_joints_and_have_shaded_faces_and_scaled_uvs() {
        for half in [Half::North, Half::South] {
            for [width, depth] in [[260.0, 130.0], [150.0, 74.0], [2.0, 30.0], [30.0, 2.0]] {
                let mesh = mesh([width, 4.0, depth], half);
                let float3 = |attr| mesh.attribute(attr).unwrap().as_float3().unwrap();
                let positions = float3(Mesh::ATTRIBUTE_POSITION);
                let normals = float3(Mesh::ATTRIBUTE_NORMAL);
                let Some(VertexAttributeValues::Float32x2(uvs)) =
                    mesh.attribute(Mesh::ATTRIBUTE_UV_0)
                else {
                    panic!("deck UVs should have two channels");
                };
                let Some(VertexAttributeValues::Float32x4(colors)) =
                    mesh.attribute(Mesh::ATTRIBUTE_COLOR)
                else {
                    panic!("deck colours should have four channels");
                };
                let texel = |i: usize| Vec2::from_array(uvs[i]) * ATLAS_SIZE;
                let point = |i: usize| Vec3::from_array(positions[i]);
                let hinge = match half {
                    Half::North => Vec3::Z,
                    Half::South => Vec3::NEG_Z,
                };
                for normal in [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z, Vec3::NEG_Y] {
                    let face: Vec<_> = (0..positions.len())
                        .filter(|&i| normals[i] == normal.to_array())
                        .collect();
                    if normal == hinge || normal == Vec3::NEG_Y {
                        assert_eq!(face.len(), 4);
                        for i in face {
                            assert_eq!(texel(i), PLAIN_TEXEL);
                            assert_eq!(colors[i], [1.0; 4]);
                        }
                        continue;
                    }

                    let across = Vec3::Y.cross(normal);
                    let plane = Vec3::new(width / 2.0, 0.0, depth / 2.0).dot(normal.abs());
                    let mut top_joints: Vec<_> = (0..positions.len())
                        .filter(|&i| {
                            normals[i] == Vec3::Y.to_array() && point(i).dot(normal) == plane
                        })
                        .map(|i| point(i).dot(across))
                        .collect();
                    top_joints.sort_by(f32::total_cmp);
                    top_joints.dedup();

                    let (stones, remainder) = face.as_chunks::<8>();
                    assert!(remainder.is_empty());
                    let mut spans = Vec::new();
                    let mut tones = Vec::new();
                    for &stone in stones {
                        let (joint, wall) = stone.split_at(4);
                        let origin = joint[0];
                        spans.push([point(joint[3]).dot(across), point(joint[2]).dot(across)]);
                        let centre = (texel(origin) + texel(joint[2])) * 0.5;
                        assert!(STONE_CENTRES.iter().any(|c| c.abs_diff_eq(centre, 0.001)));
                        for i in stone {
                            let delta = point(i) - point(origin);
                            let expected =
                                Vec2::new(delta.dot(across), -delta.y) * TEXELS_PER_METRE;
                            assert!((texel(i) - texel(origin)).abs_diff_eq(expected, 0.001));
                            assert_eq!(colors[i][3], 1.0);
                        }
                        // The UVs supply texture when BC is available, and vertex colour
                        // carries the joints and foot shading in either material path.
                        for (joint, wall) in joint.iter().zip(wall) {
                            assert!(colors[*wall][0] > colors[*joint][0]);
                        }
                        assert!(colors[wall[2]][0] > colors[wall[1]][0]);
                        assert!(colors[wall[3]][0] > colors[wall[0]][0]);
                        tones.push(colors[wall[2]][0]);
                    }
                    spans.sort_by(|a, b| a[0].total_cmp(&b[0]));
                    assert_eq!(spans.len() + 1, top_joints.len());
                    for (span, expected) in spans.iter().zip(top_joints.windows(2)) {
                        assert_eq!(span.as_slice(), expected);
                    }
                    if stones.len() > 1 {
                        assert!(tones.windows(2).any(|pair| pair[0] != pair[1]));
                    }
                }
            }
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
