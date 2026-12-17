//! Tiled atlas finishes for the deck, stone proxies, and window housings.

use bevy::{
    asset::RenderAssetUsages,
    image::{
        CompressedImageFormatSupport, CompressedImageFormats, ImageLoaderSettings, ImageSampler,
        ImageSamplerDescriptor,
    },
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
    render::render_resource::TextureFormat,
};

use crate::AppState;
use crate::home::layout::Place;
use crate::home::scene::{PlaceView, SELECTED_HALL};

const ATLAS_SIZE: u32 = 2048;
const CELL_SIZE: f32 = 512.0;
const GUTTER: f32 = 16.0;

#[derive(Component, Clone, Copy)]
pub(in crate::home) enum Surface {
    Masonry,
    Ashlar,
    Bronze,
}

impl Surface {
    pub(in crate::home) fn mesh(self, size: Vec3, size_m: Vec3) -> Mesh {
        // All three swatches are in the first row of their respective atlas.
        let (column, tile_m) = match self {
            Self::Masonry => (2.0, 24.0), // Four pavers across the swatch.
            Self::Ashlar => (0.0, 24.0),  // Three staggered blocks per course.
            Self::Bronze => (2.0, 12.0),
        };
        let swatch_min = (Vec2::new(column * CELL_SIZE, 0.0) + GUTTER + 0.5) / ATLAS_SIZE as f32;
        let uv_per_m = (CELL_SIZE - 2.0 * GUTTER - 1.0) / (ATLAS_SIZE as f32 * tile_m);
        let mut positions = Vec::new();
        let mut normals = Vec::new();
        let mut tangents = Vec::new();
        let mut uvs = Vec::new();
        let mut indices = Vec::new();
        for (normal, u) in [
            (Vec3::X, Vec3::NEG_Z),
            (Vec3::NEG_X, Vec3::Z),
            (Vec3::Y, Vec3::X),
            (Vec3::NEG_Y, Vec3::X),
            (Vec3::Z, Vec3::X),
            (Vec3::NEG_Z, Vec3::NEG_X),
        ] {
            // UV rows run down the face. Bevy reconstructs V as cross(N, U) * tangent.w.
            let v = u.cross(normal);
            let tangent = u.extend(-1.0);
            let center = normal * (size.dot(normal.abs()) * 0.5);
            let face_size = Vec2::new(size.dot(u.abs()), size.dot(v.abs()));
            let face_m = Vec2::new(size_m.dot(u.abs()), size_m.dot(v.abs()));
            let tiles = (face_m / tile_m).ceil().as_uvec2();
            for y in 0..tiles.y {
                for x in 0..tiles.x {
                    // Wrap within one swatch and clip the last tile at the original box edge.
                    let start = Vec2::new(x as f32, y as f32) * tile_m;
                    let end = (start + tile_m).min(face_m);
                    let first =
                        u32::try_from(positions.len()).expect("Table mesh vertex index fits");
                    for point in [
                        start,
                        Vec2::new(end.x, start.y),
                        end,
                        Vec2::new(start.x, end.y),
                    ] {
                        let offset = (point / face_m - 0.5) * face_size;
                        positions.push((center + u * offset.x + v * offset.y).to_array());
                        normals.push(normal.to_array());
                        tangents.push(tangent.to_array());
                        uvs.push((swatch_min + (point - start) * uv_per_m).to_array());
                    }
                    indices.extend([first, first + 2, first + 1, first, first + 3, first + 2]);
                }
            }
        }
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, tangents)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        .with_inserted_indices(Indices::U32(indices))
    }
}

pub(in crate::home) fn add(app: &mut App) {
    app.init_resource::<Atlases>()
        .add_systems(Update, apply_surfaces.run_if(in_state(AppState::Home)));
}

#[derive(Resource, Default)]
struct Atlases(Option<[Atlas; 2]>);

pub(in crate::home) fn pending(world: &World) -> bool {
    let Some(atlases) = &world.resource::<Atlases>().0 else {
        return false;
    };
    let server = world.resource::<AssetServer>();
    let images = world.resource::<Assets<Image>>();
    atlases.iter().any(|atlas| atlas.pending(server, images))
}

struct Atlas {
    name: &'static str,
    maps: [Handle<Image>; 3],
    material: Option<Handle<StandardMaterial>>,
}

impl Atlas {
    fn load(server: &AssetServer, name: &'static str) -> Self {
        let maps = [("base", true), ("normal", false), ("orm", false)].map(|(map, is_srgb)| {
            server
                .load_builder()
                .with_settings(move |settings: &mut ImageLoaderSettings| {
                    settings.is_srgb = is_srgb;
                    settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                        // The 16 px gutters still cover half a texel at mip 5.
                        lod_max_clamp: 5.0,
                        ..ImageSamplerDescriptor::linear()
                    });
                })
                .load(format!("models/table/textures/{name}_{map}.ktx2"))
        });
        Self {
            name,
            maps,
            material: None,
        }
    }

    fn pending(&self, server: &AssetServer, images: &Assets<Image>) -> bool {
        self.material.is_none()
            && !self
                .maps
                .iter()
                .any(|map| server.load_state(map.id()).is_failed())
            && self.maps.iter().any(|map| !images.contains(map.id()))
    }

    fn ready(
        &mut self,
        images: &Assets<Image>,
        materials: &mut Assets<StandardMaterial>,
    ) -> Option<&Handle<StandardMaterial>> {
        if self.material.is_none() {
            let [base, normal, orm] = &self.maps;
            let formats = [
                TextureFormat::Bc7RgbaUnormSrgb,
                TextureFormat::Bc5RgUnorm,
                TextureFormat::Bc7RgbaUnorm,
            ];
            for (handle, format) in self.maps.iter().zip(formats) {
                let texture = &images.get(handle)?.texture_descriptor;
                if texture.format != format
                    || texture.size.width != ATLAS_SIZE
                    || texture.size.height != ATLAS_SIZE
                    || texture.size.depth_or_array_layers != 1
                {
                    return None;
                }
            }
            self.material = Some(materials.add(StandardMaterial {
                base_color_texture: Some(base.clone()),
                normal_map_texture: Some(normal.clone()),
                // The bake's +Y points up the atlas, opposite increasing UV rows.
                flip_normal_map_y: true,
                occlusion_texture: Some(orm.clone()),
                metallic_roughness_texture: Some(orm.clone()),
                metallic: 1.0,
                perceptual_roughness: 1.0,
                ..default()
            }));
            info!("Rock City {} surface ready", self.name);
        }
        self.material.as_ref()
    }
}

fn apply_surfaces(
    support: Option<Res<CompressedImageFormatSupport>>,
    server: Res<AssetServer>,
    images: Res<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut atlases: ResMut<Atlases>,
    mut logged_fallback: Local<bool>,
    mut surfaces: Query<(
        &Surface,
        &mut MeshMaterial3d<StandardMaterial>,
        Option<&PlaceView>,
    )>,
) {
    let Some(support) = support else {
        return;
    };
    if !support.0.contains(CompressedImageFormats::BC) {
        if !*logged_fallback {
            info!("Rock City surfaces using grey fallback without BC support");
            *logged_fallback = true;
        }
        return;
    }
    let [masonry, metal] = atlases.0.get_or_insert_with(|| {
        [
            Atlas::load(&server, "masonry"),
            Atlas::load(&server, "metal"),
        ]
    });
    let masonry = masonry.ready(&images, &mut materials);
    let metal = metal.ready(&images, &mut materials);
    // Keep the spawned grey material until all three maps for that finish are usable.
    for (surface, mut material, place) in &mut surfaces {
        let ready = match surface {
            Surface::Masonry | Surface::Ashlar => masonry,
            Surface::Bronze => metal,
        };
        let Some(ready) = ready else { continue };
        if matches!(place, Some(PlaceView(Place::BenchHall(_) | Place::Vault))) {
            finish_private_material(&mut materials, &material.0, ready);
        } else if material.0 != *ready {
            material.0 = ready.clone();
        }
    }
}

// Keep hall selection and Vault light on their own materials, off the shared deck.
fn finish_private_material(
    materials: &mut Assets<StandardMaterial>,
    private: &Handle<StandardMaterial>,
    atlas: &Handle<StandardMaterial>,
) {
    let Some(current) = materials.get(private) else {
        return;
    };
    if current.base_color_texture.is_some() {
        return;
    }
    let Some(mut finish) = materials.get(atlas).cloned() else {
        return;
    };
    if current.base_color == SELECTED_HALL {
        finish.base_color = SELECTED_HALL;
    }
    finish.emissive = current.emissive;
    *materials.get_mut(private).unwrap() = finish;
}

#[cfg(test)]
mod tests {
    use bevy::mesh::VertexAttributeValues;

    use super::*;

    #[test]
    fn a_plain_surface_waits_for_missing_maps_unless_the_finish_failed() {
        use crate::tests::{Scratch, base_app};
        use std::time::{Duration, Instant};

        let scratch = Scratch::new("home-surface-fallback");
        let mut app = base_app(&scratch, &[]);
        let server = app.world().resource::<AssetServer>().clone();
        let failed =
            server.add_async(async { Err::<Image, _>(std::io::Error::other("missing base")) });
        let maps = || {
            let images = app.world().resource::<Assets<Image>>();
            [
                failed.clone(),
                images.reserve_handle(),
                images.reserve_handle(),
            ]
        };
        let atlases = ["masonry", "metal"].map(|name| Atlas {
            name,
            maps: maps(),
            material: None,
        });
        app.insert_resource(Atlases(Some(atlases)));
        assert!(pending(app.world()));
        let deadline = Instant::now() + Duration::from_secs(2);
        while !server.load_state(failed.id()).is_failed() {
            app.update();
            assert!(Instant::now() < deadline);
        }
        assert!(!pending(app.world()));
    }

    #[test]
    fn loading_the_atlas_keeps_hall_selection_private() {
        let mut materials = Assets::<StandardMaterial>::default();
        let atlas = materials.add(StandardMaterial {
            base_color_texture: Some(Handle::default()),
            ..default()
        });
        let selected = materials.add(SELECTED_HALL);
        let idle = materials.add(crate::home::scene::PLACE_GREY);
        let vault = materials.add(StandardMaterial {
            emissive: LinearRgba::WHITE,
            ..default()
        });
        for handle in [&selected, &idle, &vault] {
            finish_private_material(&mut materials, handle, &atlas);
            assert!(materials.get(handle).unwrap().base_color_texture.is_some());
        }
        assert_eq!(materials.get(&vault).unwrap().emissive, LinearRgba::WHITE);
        assert_eq!(materials.get(&atlas).unwrap().emissive, LinearRgba::BLACK);
        assert_eq!(materials.get(&selected).unwrap().base_color, SELECTED_HALL);
        assert_eq!(materials.get(&idle).unwrap().base_color, Color::WHITE);
        assert_eq!(materials.get(&atlas).unwrap().base_color, Color::WHITE);
    }

    #[test]
    fn ashlar_uvs_stay_in_the_wall_cell_at_the_same_density_on_walls_and_steps() {
        let inner_min = 16.5 / 2_048.0;
        let inner_max = 495.5 / 2_048.0;
        let uv_per_m = (inner_max - inner_min) / 24.0;
        for size in [Vec3::new(120.0, 40.0, 80.0), Vec3::new(20.0, 7.5, 60.0)] {
            let mesh = Surface::Ashlar.mesh(Vec3::ONE, size);
            let Some(VertexAttributeValues::Float32x2(uvs)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0)
            else {
                panic!("expected ashlar UVs");
            };
            let Some(VertexAttributeValues::Float32x3(positions)) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                panic!("expected ashlar positions");
            };
            assert_eq!(uvs.len(), positions.len());
            assert!(!uvs.is_empty());
            for value in uvs.iter().flatten() {
                assert!(value.is_finite() && (inner_min..=inner_max).contains(value));
            }
            let (uv_quads, remainder) = uvs.as_chunks::<4>();
            let (position_quads, _) = positions.as_chunks::<4>();
            assert!(remainder.is_empty());
            for (uv, position) in uv_quads.iter().zip(position_quads) {
                let origin = Vec3::from_array(position[0]);
                for (axis, corner) in [(0, 1), (1, 3)] {
                    let edge_m = ((Vec3::from_array(position[corner]) - origin) * size).length();
                    let uv_span = uv[corner][axis] - uv[0][axis];
                    assert!((uv_span - edge_m * uv_per_m).abs() < 0.000_001);
                }
            }
        }
    }
}
