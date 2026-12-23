//! The far shapes: from its distance on, one simple mesh stands for all plants of a small cell.
//!
//! The release says which plant belongs to which shape and from where each shape shows
//! (`layout.rs`). A plant fades out only where its shape, measured to its own middle, is already
//! there whole, however the camera stands: `tiers.rs` ends the plant's ranges there. So nothing
//! has to watch the camera, and a release without shapes is planted as if there were none.
//!
//! A shape wears the gardens' own material without wind, texture or weights: one material for all
//! plain shapes, and one for each glowing species, lit by the night like its plants. It throws no
//! shadow.

use std::collections::{BTreeMap, BTreeSet};

use bevy::{
    asset::AssetPath,
    camera::{
        primitives::Aabb,
        visibility::{NoAutoAabb, VisibilityRange},
    },
    gltf::GltfAssetLabel,
    light::{NotShadowCaster, TransmittedShadowReceiver},
    prelude::*,
};

use super::{
    GardenChoice,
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

/// The meshes of the far shapes, in the release's order, and their materials.
#[derive(Resource, Default)]
pub(super) struct FarGreen {
    meshes: Vec<Handle<Mesh>>,
    paints: BTreeMap<FarPaint, Handle<GardenMaterial>>,
    leaf_light: f32,
}

impl FarGreen {
    /// Asks for what `choice` draws of the shapes of `release`: nothing at Low, whose plants are
    /// culled near and have but one mesh.
    pub(super) fn ask(
        &mut self,
        release: &GardenRelease,
        choice: GardenChoice,
        clock: &Handle<Image>,
        server: &AssetServer,
        materials: &mut Assets<GardenMaterial>,
    ) {
        if !choice.draws_far_shapes() {
            self.let_go();
            return;
        }
        let far = release.far();
        if self.meshes.is_empty() {
            self.meshes = far.shapes.iter().map(|shape| load(shape, server)).collect();
        }
        self.leaf_light = if choice == GardenChoice::Ultra {
            far.leaf_light
        } else {
            0.0
        };
        let paints: BTreeSet<FarPaint> = far.shapes.iter().map(FarPaint::of).collect();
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
        self.meshes.clear();
        self.paints.clear();
    }

    pub(super) fn is_empty(&self) -> bool {
        self.meshes.is_empty() && self.paints.is_empty()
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
        for ((number, shape), mesh) in release.far().shapes.iter().enumerate().zip(&self.meshes) {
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

fn load(shape: &FarShape, server: &AssetServer) -> Handle<Mesh> {
    let file = AssetPath::from(shape.file.clone()).with_source(GARDENS_SOURCE);
    server.load(
        GltfAssetLabel::Primitive {
            mesh: shape.mesh,
            primitive: 0,
        }
        .from_asset(file),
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
    number: usize,
    shape: &FarShape,
    mesh: &Handle<Mesh>,
    material: &Handle<GardenMaterial>,
) -> impl Bundle + use<> {
    let half = Vec3::from(shape.half);
    (
        FarGroup,
        GardenDecoration(format!("far {number}")),
        HeldForFirstPicture,
        Mesh3d(mesh.clone()),
        MeshMaterial3d(material.clone()),
        Transform::from_translation(Vec3::from(shape.middle)),
        range_of(shape),
        Aabb::from_min_max(-half, half),
        NoAutoAabb,
        NotShadowCaster,
        Pickable::IGNORE,
    )
}

fn range_of(shape: &FarShape) -> VisibilityRange {
    far_shape_range(shape.from_m)
}
