//! Apply the memory preset to shared maps and the contents of streamed models.

mod walk;

use bevy::{
    asset::AssetPath,
    mesh::{MeshAttributeCompressionFlags, MeshCompressionArgs},
    prelude::*,
    render::render_resource::TextureDimension,
};

use super::{GARDENS_SOURCE, GREENHOUSE_SOURCE, SOURCE, StartupGraphics};

/// The 4 GB profile also packs the assets inside city modules. Shared maps
/// already have a separate pre-load pass before any module is requested.
fn compact_city_asset(graphics: StartupGraphics, path: &AssetPath) -> bool {
    graphics == StartupGraphics::Minimum
        && path.source().as_str() == Some(SOURCE)
        && path.path().starts_with("modules/detail")
        && path.label().is_some()
}

/// The greenhouse streams separately from the city's shared map register.
fn greenhouse_map(path: &AssetPath) -> bool {
    path.source().as_str() == Some(GREENHOUSE_SOURCE) && path.path().starts_with("maps")
}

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

/// Bevy publishes LoadedWithDependencies during PreUpdate. Its Added events
/// arrive in PostUpdate, too late for gt_stream's Update-time size measurement.
pub(super) fn add_city_packing(app: &mut App) {
    app.add_systems(
        PreUpdate,
        (limit_streamed_images, pack_city_meshes, walk::limit_images)
            .after(bevy::asset::AssetTrackingSystems)
            .run_if(resource_equals(StartupGraphics::Minimum)),
    );
}

fn limit_streamed_images(
    graphics: Res<StartupGraphics>,
    mut events: MessageReader<AssetEvent<Image>>,
    server: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
) {
    let Some(edge) = graphics.city_map_edge() else {
        return;
    };
    for event in events.read() {
        if let AssetEvent::LoadedWithDependencies { id } = *event
            && let Some(path) = server.get_path(id)
            && (compact_city_asset(*graphics, &path) || greenhouse_map(&path))
            && let Some(image) = images.get_mut_untracked(id)
            && let Some(saved) = drop_large_mips(image, edge)
        {
            debug!("Model map: {path} reduced to {edge} or smaller, saved {saved} bytes");
        }
    }
}

/// gt_stream measures the completed GLB in the following Update. Pack the
/// directions before measurement and before stone samples copy the layout.
/// Positions, UVs and vertex colours retain their original precision.
fn pack_city_meshes(
    graphics: Res<StartupGraphics>,
    mut events: MessageReader<AssetEvent<Mesh>>,
    server: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let args = city_mesh_format();
    for event in events.read() {
        if let AssetEvent::LoadedWithDependencies { id } = *event
            && let Some(path) = server.get_path(id)
            && (compact_city_asset(*graphics, &path) || walk::house_model(&path))
            && let Some(mesh) = meshes.get_mut_untracked(id)
            && let Err(errors) = mesh.compress_mesh(&args)
        {
            warn!("City mesh {path} kept uncompressed attributes: {errors:?}");
        }
    }
}

fn city_mesh_format() -> MeshCompressionArgs {
    MeshCompressionArgs {
        compress_indices: true,
        compress_attributes: MeshAttributeCompressionFlags::COMPRESS_NORMAL
            | MeshAttributeCompressionFlags::COMPRESS_TANGENT,
        ..MeshCompressionArgs::none()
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
    fn only_the_minimum_profile_packs_city_module_subassets() {
        let minimum = StartupGraphics::Minimum;
        for label in ["Texture0", "Mesh0/Primitive0"] {
            let path = AssetPath::from(format!("city://modules/detail/cliff.glb#{label}"));
            assert!(compact_city_asset(minimum, &path));
            assert!(!compact_city_asset(StartupGraphics::Compact, &path));
            assert!(!compact_city_asset(StartupGraphics::Full, &path));
        }
        for path in [
            "city://modules/detail/cliff.glb",
            "city://modules/maps/stone.ktx2",
            "gardens://modules/detail/tree.glb#Texture0",
            "city://water/flow.glb#Mesh0/Primitive0",
            "modules/detail/test.glb#Texture0",
        ] {
            assert!(
                !compact_city_asset(minimum, &AssetPath::from(path)),
                "{path}"
            );
        }
    }

    #[test]
    fn greenhouse_maps_exclude_other_sources_and_the_model_itself() {
        assert!(greenhouse_map(&AssetPath::from(
            "greenhouse://maps/stair-post-normal.ktx2"
        )));
        assert!(!greenhouse_map(&AssetPath::from(
            "greenhouse://level-1.glb"
        )));
        assert!(!greenhouse_map(&AssetPath::from(
            "gardens://maps/stair-post-normal.ktx2"
        )));
    }

    #[test]
    fn city_mesh_packing_preserves_geometry_and_surface_coordinates() {
        use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, default())
            .with_inserted_attribute(
                Mesh::ATTRIBUTE_POSITION,
                vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
            )
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0., 0., 1.]; 3])
            .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, vec![[1., 0., 0., -1.]; 3])
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[-2., 8.]; 3])
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, vec![[0.25, 0.5]; 3])
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1.5, 0.5, 0., 1.]; 3])
            .with_inserted_indices(Indices::U32(vec![0, 2, 1]));
        let before = mesh.clone();
        mesh.compress_mesh(&city_mesh_format()).unwrap();
        for attribute in [
            Mesh::ATTRIBUTE_POSITION,
            Mesh::ATTRIBUTE_UV_0,
            Mesh::ATTRIBUTE_UV_1,
            Mesh::ATTRIBUTE_COLOR,
        ] {
            assert_eq!(
                mesh.attribute(attribute).unwrap().get_bytes(),
                before.attribute(attribute).unwrap().get_bytes()
            );
        }
        for attribute in [Mesh::ATTRIBUTE_NORMAL, Mesh::ATTRIBUTE_TANGENT] {
            assert!(matches!(
                mesh.attribute(attribute),
                Some(VertexAttributeValues::Snorm16x2(_))
            ));
        }
        assert!(matches!(mesh.indices(), Some(Indices::U16(_))));
        assert!(
            mesh.indices()
                .unwrap()
                .iter()
                .eq(before.indices().unwrap().iter())
        );
    }

    #[test]
    #[ignore = "loads an R22 city module from the installed pack"]
    fn installed_module_packs_embedded_images_and_meshes_before_upload() {
        use bevy::{
            gltf::GltfPlugin,
            image::CompressedImageFormatSupport,
            mesh::{MeshPlugin, VertexAttributeValues},
            world_serialization::WorldSerializationPlugin,
        };
        let folder = std::path::PathBuf::from(std::env::var_os("HOME").unwrap())
            .join(".local/share/aetherfall")
            .join(super::super::INSTALLED.folder_in_data);
        let mut app = App::new();
        super::super::register_folder(&mut app, SOURCE, folder);
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            WorldSerializationPlugin,
            MeshPlugin,
            GltfPlugin::default(),
        ))
        .init_asset::<Image>()
        .init_asset::<AnimationClip>()
        .insert_resource(CompressedImageFormatSupport(CompressedImageFormats::BC))
        .register_asset_loader(ImageLoader::new(CompressedImageFormats::BC))
        .insert_resource(StartupGraphics::Minimum);
        add_city_packing(&mut app);
        app.finish();
        app.cleanup();
        let server = app.world().resource::<AssetServer>().clone();
        let model = server.load::<Gltf>("city://modules/detail/rc-04-reservoir-towers.glb");
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            // Stop before Update, where the streamer reads the completed model.
            app.world_mut().run_schedule(PreUpdate);
            if server.is_loaded_with_dependencies(model.id()) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "{:?}",
                server.get_load_states(model.id())
            );
            std::thread::yield_now();
        }
        let images = app.world().resource::<Assets<Image>>();
        assert!(!images.is_empty());
        for (_, image) in images.iter() {
            assert!(image.width().max(image.height()) <= 512);
        }
        let meshes = app.world().resource::<Assets<Mesh>>();
        assert!(!meshes.is_empty());
        for (_, mesh) in meshes.iter() {
            assert!(matches!(
                mesh.attribute(Mesh::ATTRIBUTE_NORMAL),
                Some(VertexAttributeValues::Snorm16x2(_))
            ));
        }
    }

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
