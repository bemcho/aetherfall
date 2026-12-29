//! The far shapes: from its distance on, one simple mesh stands for all plants of a small cell.
//!
//! The release says which plant belongs to which shape and from where each shape shows
//! (`layout.rs`). A plant fades out only where its shape, measured to its own middle, is already
//! there whole, however the camera stands: `tiers.rs` ends the plant's ranges there. So nothing
//! has to watch the camera, and a release without shapes is planted as if there were none.
//!
//! A file holds many shapes, and Bevy reads a whole file again for each part that is asked for
//! before the file is in. So the files are asked for first, while the city loads, and their meshes
//! once every file has answered. Reduced layouts first load the multi-mesh files into
//! main memory. Only the surviving groups go to the renderer.
//!
//! A shape wears the gardens' own material without wind, texture or weights: one material for all
//! plain shapes, and one for each glowing species, lit by the night like its plants. It throws no
//! shadow.

use std::collections::{BTreeMap, BTreeSet};

use bevy::{
    asset::{AssetPath, LoadState, RenderAssetUsages},
    camera::{primitives::Aabb, visibility::NoAutoAabb},
    gltf::{Gltf, GltfAssetLabel, GltfLoaderSettings},
    light::{NotShadowCaster, TransmittedShadowReceiver},
    mesh::{AttributeQuantization, MeshAttributeCompressionFlags, MeshCompressionArgs},
    prelude::*,
};

use super::{
    GardenChoice, StartupGraphics,
    layout::{FarShape, GardenRelease},
    planting::{GardenDecoration, GardenSpecies, PLANT_REFLECTANCE, ULTRA_SHADES_LEAF_BACKS},
    tiers::far_shape_range,
    wind::{GardenMaterial, WindUniform, garden_material},
};
use crate::home::art::city::{GARDENS_SOURCE, HeldForFirstPicture};

/// The roughness of every far shape: the plants' own is 0.88 to 0.9.
const ROUGHNESS: f32 = 0.9;

/// What tells the material of one shape from another's.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct FarPaint {
    /// The species whose glow the shape has.
    glow: Option<String>,
    two_sided: bool,
}

impl FarPaint {
    fn of(shape: &FarShape) -> Self {
        Self {
            glow: shape.glow.clone(),
            two_sided: shape.two_sided,
        }
    }
}

/// The far shapes' files, their meshes in the release's order, and their materials.
#[derive(Resource, Default)]
pub(super) struct FarGreen {
    /// Hold the file only until its selected primitives have strong handles.
    files: BTreeMap<String, Handle<Gltf>>,
    meshes: Vec<Handle<Mesh>>,
    paints: BTreeMap<FarPaint, Handle<GardenMaterial>>,
    leaf_light: f32,
}

impl FarGreen {
    /// Whether the files of `release` have yet to be asked for.
    pub(super) fn is_unread(&self, release: &GardenRelease) -> bool {
        self.files.is_empty() && self.meshes.is_empty() && !release.far_shapes().is_empty()
    }

    pub(super) fn read_the_files(
        &mut self,
        release: &GardenRelease,
        graphics: StartupGraphics,
        server: &AssetServer,
    ) {
        for shape in release.far_shapes() {
            if !self.files.contains_key(&shape.file) {
                let file = if release.profile != StartupGraphics::Full {
                    server
                        .load_builder()
                        .with_settings(|settings: &mut GltfLoaderSettings| {
                            settings.load_meshes = RenderAssetUsages::MAIN_WORLD;
                        })
                        .load(path_of(shape))
                } else if graphics <= StartupGraphics::Compact {
                    server
                        .load_builder()
                        .with_settings(pack_far_groups)
                        .load(path_of(shape))
                } else {
                    server.load(path_of(shape))
                };
                self.files.insert(shape.file.clone(), file);
            }
        }
    }

    /// Whether each file that was asked for is in or cannot be had. A mesh of a file that cannot
    /// fails too, and the fit then refuses the gardens (`swap.rs`). But Bevy reads such a file again
    /// for each of its meshes and calls it loading from then on. So the answer stays once the meshes
    /// have been asked for.
    pub(super) fn files_have_answered(&self, server: &AssetServer) -> bool {
        !self.meshes.is_empty()
            || self.files.values().all(|file| {
                matches!(
                    server.load_state(file),
                    LoadState::Loaded | LoadState::Failed(_)
                )
            })
    }

    /// Asks for what `choice` draws of the shapes of `release`, whose files have answered: nothing
    /// at Low, whose plants are culled near and have but one mesh.
    pub(super) fn ask(
        &mut self,
        release: &GardenRelease,
        choice: GardenChoice,
        clock: &Handle<Image>,
        server: &AssetServer,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<GardenMaterial>,
    ) {
        if !choice.draws_far_shapes() {
            self.let_go();
            return;
        }
        let shapes = release.far_shapes();
        if self.meshes.is_empty() {
            self.meshes = shapes.iter().map(|shape| mesh_of(shape, server)).collect();
            if release.profile != StartupGraphics::Full {
                // Bevy publishes the labeled meshes before the file. A tracked edit
                // now lets extraction upload just these meshes. Failed labels still
                // take the usual refusal path when fitting the gardens.
                for handle in &self.meshes {
                    if let Some(mut mesh) = meshes.get_mut(handle) {
                        mesh.asset_usage.insert(RenderAssetUsages::RENDER_WORLD);
                    }
                }
            }
            // The glTF root would keep every other primitive in the file alive.
            self.files.clear();
        }
        self.leaf_light = if choice == GardenChoice::Ultra {
            release.far_leaf_light()
        } else {
            0.0
        };
        let paints: BTreeSet<FarPaint> = shapes.iter().map(FarPaint::of).collect();
        for paint in paints {
            let surface = surface(&paint, self.leaf_light);
            match self.paints.get(&paint) {
                Some(material) => {
                    if let Some(mut material) = materials.get_mut(material) {
                        material.base.diffuse_transmission = surface.diffuse_transmission;
                    }
                }
                None => {
                    let still = WindUniform::new(1.0, 0.0);
                    let material = garden_material(surface, still, clock.clone());
                    self.paints.insert(paint, materials.add(material));
                }
            }
        }
    }

    pub(super) fn let_go(&mut self) {
        self.files.clear();
        self.meshes.clear();
        self.paints.clear();
    }

    pub(super) fn is_empty(&self) -> bool {
        self.files.is_empty() && self.meshes.is_empty() && self.paints.is_empty()
    }

    pub(super) fn meshes(&self) -> impl Iterator<Item = &Handle<Mesh>> {
        self.meshes.iter()
    }

    /// Whether light passes through the shapes, which picks other render pipelines.
    pub(super) fn lets_light_through(&self) -> bool {
        self.leaf_light > 0.0
    }

    /// One shape's mesh for each material: all shapes have one vertex layout.
    pub(super) fn samples(
        &self,
    ) -> impl Iterator<Item = (&FarPaint, &Handle<Mesh>, &Handle<GardenMaterial>)> {
        let mesh = self.meshes.first();
        self.paints
            .iter()
            .filter_map(move |(paint, material)| Some((paint, mesh?, material)))
    }

    /// Gives the glowing shapes the `share` of their species' glow. A material is asked for
    /// mutably only when that changes it.
    pub(super) fn light_the_glow(
        &self,
        species: &GardenSpecies,
        share: f32,
        materials: &mut Assets<GardenMaterial>,
    ) {
        for (paint, handle) in &self.paints {
            let Some(glow) = paint
                .glow
                .as_ref()
                .and_then(|name| species.far_glow(name, share))
            else {
                continue;
            };
            if materials
                .get(handle)
                .is_some_and(|material| material.base.emissive != glow)
                && let Some(mut material) = materials.get_mut(handle)
            {
                material.base.emissive = glow;
            }
        }
    }

    /// Spawns the shapes of `release` under the gardens' `root`, if they have been asked for.
    pub(super) fn plant(&self, commands: &mut Commands, root: Entity, release: &GardenRelease) {
        let shades_backs = ULTRA_SHADES_LEAF_BACKS && self.lets_light_through();
        for ((number, shape), mesh) in release.far_shapes().iter().enumerate().zip(&self.meshes) {
            let Some(material) = self.paints.get(&FarPaint::of(shape)) else {
                continue;
            };
            let mut planted = commands.spawn(shape_bundle(number, shape, mesh, material));
            planted.insert(ChildOf(root));
            if shades_backs {
                planted.insert(TransmittedShadowReceiver);
            }
        }
    }
}

/// A full planting on a small card uploads every group. R13 stores their colours as
/// normalized u16. Packing positions within each distant group and encoding normals
/// gives a 20-byte vertex, so these buffers can leave without growing the city's
/// 40-byte vertex slab. Reduced layouts upload only their selected groups instead.
fn pack_far_groups(settings: &mut GltfLoaderSettings) {
    settings.mesh_compression = Some(MeshCompressionArgs {
        compress_indices: true,
        quantize_attributes: (&[(Mesh::ATTRIBUTE_COLOR.id, AttributeQuantization::Unorm16)]).into(),
        compress_attributes: MeshAttributeCompressionFlags::COMPRESS_POSITION
            | MeshAttributeCompressionFlags::COMPRESS_NORMAL,
    });
}

fn path_of(shape: &FarShape) -> AssetPath<'static> {
    AssetPath::from(shape.file.clone()).with_source(GARDENS_SOURCE)
}

fn mesh_of(shape: &FarShape, server: &AssetServer) -> Handle<Mesh> {
    server.load(
        GltfAssetLabel::Primitive {
            mesh: shape.mesh,
            primitive: 0,
        }
        .from_asset(path_of(shape)),
    )
}

/// White, as the shapes' colours are their points' own, and matte like the plants.
fn surface(paint: &FarPaint, leaf_light: f32) -> StandardMaterial {
    StandardMaterial {
        perceptual_roughness: ROUGHNESS,
        metallic: 0.0,
        reflectance: PLANT_REFLECTANCE,
        diffuse_transmission: leaf_light,
        double_sided: paint.two_sided,
        cull_mode: (!paint.two_sided).then_some(bevy::render::render_resource::Face::Back),
        ..default()
    }
}

/// On every far shape.
#[derive(Component)]
pub(super) struct FarGroup;

fn shape_bundle(
    _number: usize,
    shape: &FarShape,
    mesh: &Handle<Mesh>,
    material: &Handle<GardenMaterial>,
) -> impl Bundle + use<> {
    let half = Vec3::from(shape.half);
    (
        FarGroup,
        GardenDecoration(
            #[cfg(test)]
            format!("far {_number}"),
        ),
        HeldForFirstPicture,
        Mesh3d(mesh.clone()),
        MeshMaterial3d(material.clone()),
        Transform::from_translation(Vec3::from(shape.middle)),
        far_shape_range(shape.from_m),
        Aabb::from_min_max(-half, half),
        NoAutoAabb,
        NotShadowCaster,
        Pickable::IGNORE,
    )
}
