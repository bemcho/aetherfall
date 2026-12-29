//! The gardens as entities: one per plant and tier, sharing one mesh and one material per species
//! and tier, so Bevy's GPU preprocessing batches each species into a few draws.
//!
//! The garden root hangs from the city root, which carries the city altitude, so the release's
//! deck-relative metres are applied once and the gardens hide whenever the city does. Under the
//! root the plants are grouped in chunks of 64 m: a chunk beyond the reach of its farthest drawn
//! plant is hidden whole. That saves only the culling after the range check: Bevy still measures
//! every plant against its visibility range each frame, hidden or not. The plants are
//! decoration: not pickable, without colliders, and marked [`GardenDecoration`] so the city's
//! routes and label occlusion can leave them out.
//!
//! At Ultra from a release with a close tier a species whose close mesh can be had is planted with
//! it, and with its middle form where it has one, and every range follows the lines of the picture
//! drawn (`tiers.rs`). Each plant keeps what its range was made from, so that another picture
//! rewrites the ranges and nothing else. A plant whose release knows how far its shadow goes gives
//! each of its meshes that length (`shadow_maps.rs`).
//!
//! A bed goes in a portion of chunks a picture ([`BedBeingPlanted`]), hidden, and becomes a
//! [`GardenRoot`] when it is whole.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    time::{Duration, Instant},
};

use bevy::{
    asset::AssetPath,
    camera::{
        primitives::Aabb,
        visibility::{NoAutoAabb, VisibilityRange},
    },
    ecs::bundle::NoBundleEffect,
    gltf::{GltfAssetLabel, GltfLoaderSettings},
    light::TransmittedShadowReceiver,
    math::{FloatOrd, Vec3A},
    mesh::{AttributeQuantization, MeshAttributeCompressionFlags, MeshCompressionArgs},
    platform::collections::HashMap,
    prelude::*,
};

use super::{
    GardenChoice, Portion, StartupGraphics,
    casting::ThrowsNoShadow,
    changing::{ChangesInTime, Part, change_in_time},
    far::FarGreen,
    layout::{GardenRelease, Plant, SpeciesBounds, Tier, species_file},
    shadow_maps::{StandInForm, TracedShadow},
    tiers::{
        Finest, NearForms, SizeClass, ViewLines, ended_by, gone_to_its_far_shape, projected_size,
        tier_ranges,
    },
    wind::{
        BREEZE, GardenMaterial, WindUniform, blending_in_shadow_maps, farthest_bend_share,
        garden_material,
    },
};
use crate::home::art::city::{GARDENS_SOURCE, HeldForFirstPicture};

/// The side of a chunk's square cell, in metres.
pub(super) const CELL_M: f32 = 64.0;
/// Ultra shades the back of a leaf that lets light through by the sun's shadows, in every tier, so
/// that a switch changes no light. The owner judges it from pictures.
pub(super) const ULTRA_SHADES_LEAF_BACKS: bool = true;
/// The kinds whose detail mesh looks different from their close mesh over 80 pixels, or has not been
/// shown to look the same (judged from pictures of release r8b, 23/12/2026). A release that mends a
/// kind's detail mesh takes it off this list, as r8e1 did with the olive.
const DETAIL_MESH_LOOKS_DIFFERENT: [&str; 8] = [
    "dandelion-broom",
    "dogrose-lilac-purple",
    "drygrass",
    "glowweed",
    "juniper",
    "vine-mat",
    "wisteria-mat",
    "wormwood",
];
/// The kinds whose close mesh is made for near views alone: the cypress of cut-out sprays, beyond
/// which the owner keeps the lean cypress (25/12/2026).
const CLOSE_MESH_FOR_NEAR_VIEWS: [&str; 1] = ["cypress"];
/// What starts the name of each of the beds' sheets of soil and moss, one kind for each cell.
const SOIL_SHEET: &str = "bed-";
/// The reflectance of every garden plant, in place of its file's 0.4 to 0.5, at which the ambient
/// and sun gloss lies on the leaves as a grey veil.
pub(super) const PLANT_REFLECTANCE: f32 = 0.2;

/// The gardens under the city root, planted whole for one choice of the row.
#[derive(Component, Debug)]
pub(in crate::home) struct GardenRoot {
    pub(super) choice: GardenChoice,
    /// The species whose plants have a close mesh.
    pub(super) close: BTreeSet<String>,
}

#[cfg(test)]
impl GardenRoot {
    pub(in crate::home) fn fixture() -> Self {
        Self {
            choice: GardenChoice::High,
            close: BTreeSet::new(),
        }
    }
}

/// The choice whose ranges the plants under a bed have ([`Ranging`]), from its first chunk on.
#[derive(Component, Clone, Copy, Debug)]
pub(super) struct BedRanging(GardenChoice);

/// What every plant's ranges are made from besides its own size.
#[derive(Clone, Copy)]
pub(super) struct Ranging<'a> {
    /// The choice whose ranges apply.
    choice: GardenChoice,
    lines: ViewLines,
    /// The species whose plants have a close mesh.
    close: &'a BTreeSet<String>,
}

impl<'a> Ranging<'a> {
    /// How `release` is ranged at `choice`: a release without a close tier is planted at Ultra
    /// exactly as at High, whatever the screen.
    pub(super) fn new(
        release: &GardenRelease,
        choice: GardenChoice,
        lines: ViewLines,
        close: &'a BTreeSet<String>,
    ) -> Self {
        let without_close_tier = choice == GardenChoice::Ultra && !release.has_close_tier();
        Self {
            choice: if without_close_tier {
                GardenChoice::High
            } else {
                choice
            },
            lines,
            close,
        }
    }

    fn finest_of(&self, species: &str) -> Finest {
        if !self.close.contains(species) {
            Finest::Detail
        } else if DETAIL_MESH_LOOKS_DIFFERENT.contains(&species) {
            Finest::CloseForLonger
        } else if CLOSE_MESH_FOR_NEAR_VIEWS.contains(&species) {
            Finest::CloseOnlyNear
        } else {
            Finest::Close
        }
    }
}

/// Whether `species` is the soil or the moss of one cell's beds. It lies on the terraces, so its box
/// is as high as they are, and no plant stands up in it.
pub(in crate::home) fn is_soil_sheet(species: &str) -> bool {
    species.starts_with(SOIL_SHEET)
}

fn is_close_bed(tier: Tier, species: &str) -> bool {
    tier == Tier::Close && (species.starts_with("bed-earth-") || species.starts_with("bed-moss-"))
}

/// What a planted mesh's range is made from, besides its root's choice and the picture's lines.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub(super) struct Ranged {
    pub(super) tier: Tier,
    reach: PlantReach,
}

/// What of a plant decides how far each of its meshes shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct PlantReach {
    finest: Finest,
    middle_until_m: Option<FloatOrd>,
    class: SizeClass,
    /// Start and end of the fade to the far shape, after the usual radius rounding.
    far_shape: Option<[FloatOrd; 2]>,
}

fn far_transition(from_m: f32, radius_m: f32) -> [FloatOrd; 2] {
    let gone = gone_to_its_far_shape(from_m, radius_m);
    [FloatOrd(gone.start), FloatOrd(gone.end)]
}

impl PlantReach {
    fn of(plant: &Plant, release: &GardenRelease, ranging: Ranging<'_>) -> Self {
        Self {
            finest: match release.base_tiers(&plant.species) {
                [Tier::Detail] => Finest::DetailOnly,
                [Tier::Distance] => Finest::Distance,
                _ => ranging.finest_of(&plant.species),
            },
            middle_until_m: release.middle_until_m(&plant.species).map(FloatOrd),
            class: SizeClass::of(projected_size(plant.radius, plant.height)),
            far_shape: release
                .far_shape_of(plant)
                .map(|shape| far_transition(shape.from_m, shape.radius_m())),
        }
    }

    /// The meshes `choice` draws in a picture `lines` high, nearest first.
    fn levels(self, choice: GardenChoice, lines: ViewLines) -> Vec<Level> {
        let near = NearForms {
            finest: self.finest,
            middle_until_m: self.middle_until_m.map(|until| until.0),
        };
        let ranges = tier_ranges(choice, lines, near, self.class);
        let mut ranges = match self.far_shape {
            Some([FloatOrd(start), FloatOrd(end)]) if choice.draws_far_shapes() => {
                ended_by(&(start..end), ranges)
            }
            _ => ranges,
        };
        let parts = self
            .changes_in_time(choice)
            .then(|| change_in_time(&mut ranges))
            .flatten()
            .unwrap_or_else(|| vec![None; ranges.len()]);
        ranges
            .into_iter()
            .zip(parts)
            .map(|((tier, range), part)| Level { tier, range, part })
            .collect()
    }

    /// Whether the plant's close mesh gives way in time, wherever `choice` draws one.
    fn changes_in_time(self, choice: GardenChoice) -> bool {
        choice == GardenChoice::Ultra && self.finest == Finest::CloseOnlyNear
    }
}

/// One mesh of a plant as it shows.
#[derive(Clone, PartialEq)]
struct Level {
    tier: Tier,
    range: VisibilityRange,
    /// Its part in a change that takes time and not way.
    part: Option<Part>,
}

/// Share ranges across all chunks of one planting or resize. The next pass may have
/// another height or quality. Each mesh keeps its own progress through a timed change.
struct LevelPlans {
    choice: GardenChoice,
    lines: ViewLines,
    by_reach: HashMap<PlantReach, Vec<Level>>,
}

impl LevelPlans {
    fn new(choice: GardenChoice, lines: ViewLines) -> Self {
        Self {
            choice,
            lines,
            by_reach: default(),
        }
    }

    fn for_plant(&mut self, reach: PlantReach) -> &[Level] {
        self.by_reach
            .entry(reach)
            .or_insert_with(|| reach.levels(self.choice, self.lines))
    }
}

/// The plants of one cell, under an entity at the cell's middle, and how far from that middle its
/// farthest plant still draws.
#[derive(Component, Debug)]
pub(super) struct GardenChunk {
    pub(super) reach_m: f32,
    /// Roots of all tiers, in chunk space. The wind moves the leaves, never these points.
    pub(super) roots: Aabb,
}

/// Every garden plant carries this: decoration that routes, picking and label occlusion ignore.
/// Only tests need a label for each tier. Keep the marker zero-sized in the game.
#[derive(Component, Debug)]
pub(in crate::home) struct GardenDecoration(#[cfg(test)] pub(in crate::home) String);

/// The shared handles of one species in one tier.
pub(super) struct SpeciesMeshes {
    pub(super) mesh: Handle<Mesh>,
    /// Either label can start a fresh read when an old bed still holds just its mesh.
    compression: Option<MeshCompressionArgs>,
    /// The file's own surface, copied into `material` once it has loaded.
    pub(super) surface: Option<Handle<StandardMaterial>>,
    pub(super) material: Handle<GardenMaterial>,
    /// The share of light through the leaves the material is to have.
    leaf_light: f32,
    /// The glow the file's surface gives the plant in full; black until adopted.
    full_glow: LinearRgba,
    adopted: bool,
}

impl SpeciesMeshes {
    /// Whether light passes through the leaves, which picks other render pipelines.
    pub(super) fn lets_light_through(&self) -> bool {
        self.leaf_light > 0.0
    }

    /// The `share` of the file's glow. Its alpha, which is no colour, stays the file's.
    fn glow_at(&self, share: f32) -> LinearRgba {
        LinearRgba {
            alpha: self.full_glow.alpha,
            ..self.full_glow * share
        }
    }
}

/// Every species mesh the gardens have asked for, by tier and species.
#[derive(Resource, Default)]
pub(super) struct GardenSpecies(pub(super) BTreeMap<(Tier, String), SpeciesMeshes>);

impl GardenSpecies {
    /// The species meshes `choice` holds.
    pub(super) fn held_at(
        &self,
        choice: GardenChoice,
    ) -> impl Iterator<Item = (&(Tier, String), &SpeciesMeshes)> {
        let tiers = choice.held_tiers();
        self.0
            .iter()
            .filter(move |((tier, _), _)| tiers.contains(tier))
    }

    /// Every species mesh `choice` holds wears its file's surface.
    pub(super) fn dressed_for(&self, choice: GardenChoice) -> bool {
        self.held_at(choice).all(|(_, meshes)| meshes.adopted)
    }

    pub(super) fn surface_progress(&self, choice: GardenChoice) -> (usize, usize) {
        self.held_at(choice)
            .fold((0, 0), |(ready, total), (_, meshes)| {
                (ready + usize::from(meshes.adopted), total + 1)
            })
    }

    /// Low and High check this every frame to release the Ultra meshes when leaving Ultra.
    pub(super) fn has_close_meshes(&self) -> bool {
        self.close_species().next().is_some()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Moves the mesh of `species` in `tier`, if it has been asked for, to `other`, handles and all.
    pub(super) fn hand_over(&mut self, tier: Tier, species: &str, other: &mut Self) {
        let key = (tier, species.to_owned());
        if let Some(meshes) = self.0.remove(&key) {
            other.0.insert(key, meshes);
        }
    }

    /// Takes every mesh of `other`, handles and all.
    pub(super) fn take_all(&mut self, other: &mut Self) {
        self.0.append(&mut other.0);
    }

    /// How many species it has a mesh of.
    pub(super) fn species_count(&self) -> usize {
        let names: BTreeSet<&String> = self.0.keys().map(|(_, species)| species).collect();
        names.len()
    }

    /// Lets go of the meshes Ultra alone draws.
    pub(super) fn drop_close(&mut self) {
        self.0.retain(|(tier, _), _| !tier.is_ultras_alone());
    }

    /// The species whose close mesh has been asked for, in name order within the tier.
    fn close_species(&self) -> impl Iterator<Item = &String> {
        self.0
            .range((Tier::Close, String::new())..)
            .take_while(|((tier, _), _)| *tier == Tier::Close)
            .map(|((_, species), _)| species)
    }

    /// A handle can arrive well before decoding finishes. Keep the bed empty
    /// until the optional geometry is here or fitting has dropped a failed form.
    pub(super) fn ultra_meshes_ready(
        &self,
        release: &GardenRelease,
        meshes: &Assets<Mesh>,
    ) -> bool {
        // Both maps are ordered, so this needs no temporary owned names.
        let requested = release
            .species
            .keys()
            .filter(|species| release.has_usable_close(species))
            .eq(self.close_species());
        requested
            && self
                .0
                .iter()
                .all(|((tier, _), model)| !tier.is_ultras_alone() || meshes.contains(&model.mesh))
    }

    /// The close mesh of `species`, if it has been asked for.
    pub(super) fn close_of(&self, species: &str) -> Option<&SpeciesMeshes> {
        self.0.get(&(Tier::Close, species.to_owned()))
    }

    /// Lets go of the close mesh of `species`, and of its middle form, which shows only beside it.
    pub(super) fn drop_close_of(&mut self, species: &str) {
        for tier in [Tier::Close, Tier::Middle] {
            self.0.remove(&(tier, species.to_owned()));
        }
    }

    /// The `share` of the glow that `species` has from afar, once its surface is adopted.
    pub(super) fn far_glow(&self, species: &str, share: f32) -> Option<LinearRgba> {
        self.0
            .get(&(Tier::Distance, species.to_owned()))
            .filter(|meshes| meshes.adopted)
            .map(|meshes| meshes.glow_at(share))
    }

    /// Borrow the keys once per planting instead of allocating a species name per mesh.
    pub(super) fn for_planting(&self) -> PlantingMeshes<'_> {
        PlantingMeshes(
            self.0
                .iter()
                .map(|((tier, name), meshes)| ((*tier, name.as_str()), meshes))
                .collect(),
        )
    }
}

pub(super) struct PlantingMeshes<'a>(BTreeMap<(Tier, &'a str), &'a SpeciesMeshes>);

impl PlantingMeshes<'_> {
    /// What stands in for `planted` in the coarser shadow maps: the detail mesh, for a close mesh
    /// or a middle form.
    fn stand_in_form(&self, planted: &PlantedMesh<'_>) -> Option<StandInForm> {
        let (transform, aabb) = planted.detail?;
        let meshes = self.0.get(&(Tier::Detail, planted.species))?;
        Some(StandInForm {
            mesh: meshes.mesh.clone(),
            material: meshes.material.clone(),
            transform,
            aabb,
        })
    }
}

/// What asking for species meshes takes: the release, the choice that holds them, and the wind's
/// clock.
pub(super) struct MeshRequests<'a> {
    pub(super) release: &'a GardenRelease,
    pub(super) choice: GardenChoice,
    pub(super) clock: &'a Handle<Image>,
    pub(super) server: &'a AssetServer,
    pub(super) materials: &'a mut Assets<GardenMaterial>,
    pub(super) species: &'a mut GardenSpecies,
}

impl MeshRequests<'_> {
    /// Asks for the meshes every species has, in the tiers the choice holds. Those Ultra alone
    /// draws are asked for species by species, as their close files pass (`swap.rs`).
    pub(super) fn every_species_meshes(&mut self) {
        let release = self.release;
        for &tier in self.choice.held_tiers() {
            if tier.is_ultras_alone() {
                continue;
            }
            for name in release.species.keys() {
                if release.base_tiers(name).contains(&tier) {
                    self.mesh(tier, name, None);
                }
            }
        }
    }

    /// Asks for the mesh of one species in one tier, if it has that tier, and sets its wind and
    /// the light through its leaves.
    pub(super) fn mesh(
        &mut self,
        tier: Tier,
        name: &str,
        compression: Option<MeshCompressionArgs>,
    ) {
        let Some(bounds) = self.release.bounds_of(name, tier) else {
            return;
        };
        let mut wind = WindUniform::of_species(bounds, self.choice.breeze()).with_crown_of(name);
        // A compact bed can omit its all-zero TEXCOORD_1. Without weights
        // the shader defaults to full bend, including for recorded sunlight.
        if is_close_bed(tier, name) {
            wind.breeze = 0.0;
            wind.contact_gain = 0.0;
        }
        let meshes = self
            .species
            .0
            .entry((tier, name.to_owned()))
            .or_insert_with(|| {
                let clock = self.clock.clone();
                let path = GltfAssetLabel::Primitive {
                    mesh: 0,
                    primitive: 0,
                }
                .from_asset(species_asset(tier, name));
                SpeciesMeshes {
                    mesh: load_species_label(self.server, path, compression.clone()),
                    compression,
                    surface: None,
                    material: self.materials.add(species_material(name, wind, clock)),
                    leaf_light: 0.0,
                    full_glow: LinearRgba::BLACK,
                    adopted: false,
                }
            });
        meshes.leaf_light = self.choice.leaf_light(self.release, name);
        if let Some(mut material) = self.materials.get_mut(&meshes.material) {
            material.extension.wind = wind;
            material.base.diffuse_transmission = meshes.leaf_light;
        }
    }
}

/// The material of `species` before its surface is adopted. A kind whose close mesh gives way in time
/// changes its shadow with it.
fn species_material(species: &str, wind: WindUniform, clock: Handle<Image>) -> GardenMaterial {
    let material = garden_material(StandardMaterial::default(), wind, clock);
    if CLOSE_MESH_FOR_NEAR_VIEWS.contains(&species) {
        blending_in_shadow_maps(material)
    } else {
        material
    }
}

/// Close bed sheets are static on every preset, so their zero wind weights fit in
/// half precision. Small cards and Balanced Auto keep full wind weights on other plants.
/// Preserve positions, tiled UVs and the range of colours brighter than white.
pub(super) fn species_compression(
    tier: Tier,
    species: &str,
    graphics: StartupGraphics,
    profile: StartupGraphics,
) -> Option<MeshCompressionArgs> {
    let quantize_attributes = if is_close_bed(tier, species) {
        (&[
            (Mesh::ATTRIBUTE_COLOR.id, AttributeQuantization::Float16),
            (Mesh::ATTRIBUTE_UV_1.id, AttributeQuantization::Float16),
        ])
            .into()
    } else if tier == Tier::Close
        && (graphics <= StartupGraphics::Compact || profile == StartupGraphics::Balanced)
    {
        (&[(Mesh::ATTRIBUTE_COLOR.id, AttributeQuantization::Float16)]).into()
    } else {
        return None;
    };
    Some(MeshCompressionArgs {
        compress_indices: true,
        compress_attributes: MeshAttributeCompressionFlags::COMPRESS_NORMAL
            | MeshAttributeCompressionFlags::COMPRESS_TANGENT,
        quantize_attributes,
    })
}

/// Either label may be the one that causes Bevy to decode the entire GLB.
/// A surviving primitive must keep its vertex format if its material is reloaded.
fn load_species_label<A: Asset>(
    server: &AssetServer,
    path: AssetPath<'static>,
    compression: Option<MeshCompressionArgs>,
) -> Handle<A> {
    match compression {
        Some(args) => server
            .load_builder()
            .with_settings(move |settings: &mut GltfLoaderSettings| {
                settings.mesh_compression = Some(args.clone());
            })
            .load(path),
        None => server.load(path),
    }
}

/// A species file as the gardens' asset source names it.
pub(super) fn species_asset(tier: Tier, species: &str) -> AssetPath<'static> {
    AssetPath::from(species_file(tier, species)).with_source(GARDENS_SOURCE)
}

/// The label Bevy's glTF loader gives a file's first material as a `StandardMaterial`.
pub(super) fn surface_label() -> String {
    let material = GltfAssetLabel::Material {
        index: 0,
        is_scale_inverted: false,
    };
    format!("{material}/std")
}

/// Retain the material when its mesh arrives, before Bevy drops the scene.
/// This shares one read on a fresh load, even if a different quality is already visible.
pub(super) fn retain_species_surfaces(
    server: Res<AssetServer>,
    meshes: Res<Assets<Mesh>>,
    mut species: ResMut<GardenSpecies>,
    mut late: ResMut<super::LateSpecies>,
    mut waiting: Local<bool>,
) {
    if !species.is_changed() && !late.is_changed() && !*waiting {
        return;
    }
    let ready = |plant: &SpeciesMeshes| plant.surface.is_none() && meshes.contains(&plant.mesh);
    let retain = |requests: &mut GardenSpecies| {
        for ((tier, name), plant) in &mut requests.0 {
            if ready(plant) {
                let path = species_asset(*tier, name).with_label(surface_label());
                // Reuse the original request, including the static bed's packed UVs.
                plant.surface = Some(load_species_label(&server, path, plant.compression.clone()));
            }
        }
    };
    // Touch a resource only for an arrival, so idle plants keep their change ticks.
    if species.0.values().any(ready) {
        retain(&mut species);
    }
    if late.0.0.values().any(ready) {
        retain(&mut late.0);
    }
    *waiting = species
        .0
        .values()
        .chain(late.0.0.values())
        .any(|plant| plant.surface.is_none());
}

/// Copies each loaded species surface into its garden material, made matte and with the light
/// through its leaves; the plants of a species that has none stay hidden.
pub(super) fn adopt_surfaces(
    species: &mut GardenSpecies,
    surfaces: &Assets<StandardMaterial>,
    materials: &mut Assets<GardenMaterial>,
) {
    for meshes in species.0.values_mut().filter(|meshes| !meshes.adopted) {
        if let Some(surface) = meshes
            .surface
            .as_ref()
            .and_then(|handle| surfaces.get(handle))
            && let Some(mut material) = materials.get_mut(&meshes.material)
        {
            material.base = surface.clone();
            material.base.reflectance = PLANT_REFLECTANCE;
            material.base.diffuse_transmission = meshes.leaf_light;
            // Both sides of a leaf lie at one place, where one look at the sun does for both.
            material.base.thickness = 0.0;
            // Bevy leaves a surface that one sees through out of the depth prepass, and behind that
            // the light pass writes no depth (`wind.rs`): such a plant would have none.
            material.base.specular_transmission = 0.0;
            meshes.full_glow = surface.emissive;
            meshes.adopted = true;
        }
    }
}

/// Gives every garden material the `share` of its file's glow. A material is asked for mutably only
/// when that changes it: a modified material marks its every plant.
pub(super) fn light_the_glow(
    species: &GardenSpecies,
    share: f32,
    materials: &mut Assets<GardenMaterial>,
) {
    for meshes in species.0.values() {
        let glow = meshes.glow_at(share);
        if materials
            .get(&meshes.material)
            .is_some_and(|material| material.base.emissive != glow)
            && let Some(mut material) = materials.get_mut(&meshes.material)
        {
            material.base.emissive = glow;
        }
    }
}

/// One mesh of one plant, ready to spawn in its chunk.
#[derive(Clone, PartialEq)]
pub(super) struct PlantedMesh<'a> {
    #[cfg(test)]
    pub(super) name: String,
    pub(super) ranged: Ranged,
    pub(super) species: &'a str,
    /// Relative to the chunk's middle.
    pub(super) transform: Transform,
    pub(super) range: VisibilityRange,
    pub(super) aabb: Aabb,
    /// How far the plant's shadow goes, where the release knows it.
    pub(super) traced: Option<TracedShadow>,
    /// Where the plant of a mesh that Ultra alone draws has its detail mesh, and that mesh's
    /// bounds.
    detail: Option<(Transform, Aabb)>,
    /// Of a plant that changes its form in time.
    change: Option<ChangesInTime>,
}

/// The meshes of one cell.
#[derive(Clone, PartialEq)]
pub(super) struct ChunkPlan<'a> {
    /// The cell's middle on the deck.
    pub(super) middle: Vec3,
    pub(super) reach_m: f32,
    pub(super) meshes: Vec<PlantedMesh<'a>>,
}

/// The chunks of `release` as `ranging` draws them, ordered by cell.
#[cfg(test)]
pub(super) fn chunk_plans<'r>(
    release: &'r GardenRelease,
    ranging: Ranging<'_>,
) -> Vec<ChunkPlan<'r>> {
    let mut chunks = Vec::new();
    for_each_chunk(&release.plants, release, ranging, |chunk| {
        chunks.push(chunk)
    });
    chunks
}

/// Finish one cell before planning the next. Only the small references and shared
/// ranges need to span the whole planting, not every tier's transform and bounds.
pub(super) fn for_each_chunk<'p>(
    plants: impl IntoIterator<Item = &'p Plant>,
    release: &GardenRelease,
    ranging: Ranging<'_>,
    mut visit: impl FnMut(ChunkPlan<'p>),
) {
    let cells = by_cell(plants.into_iter().map(|plant| (plant, plant)));
    let mut plans = LevelPlans::new(ranging.choice, ranging.lines);
    let mut planned = PlannedMeshes::default();
    for ((x, y), plants) in cells {
        let chunk = chunk_plan(IVec2::new(x, y), &plants, release, ranging, &mut plans);
        planned.count(&chunk);
        visit(chunk);
    }
    planned.log(&plans);
}

/// What stands for each plant, grouped by the plant's cell and ordered by it.
fn by_cell<'p, T>(plants: impl Iterator<Item = (&'p Plant, T)>) -> BTreeMap<(i32, i32), Vec<T>> {
    let mut cells: BTreeMap<(i32, i32), Vec<T>> = BTreeMap::new();
    for (plant, stands_for_it) in plants {
        let cell = cell_of(plant);
        cells
            .entry((cell.x, cell.y))
            .or_default()
            .push(stands_for_it);
    }
    cells
}

/// How many meshes a planting has planned, and how many its largest chunk holds.
#[derive(Default)]
struct PlannedMeshes {
    all: usize,
    largest: usize,
}

impl PlannedMeshes {
    fn count(&mut self, chunk: &ChunkPlan<'_>) {
        self.all += chunk.meshes.len();
        self.largest = self.largest.max(chunk.meshes.len());
    }

    fn log(&self, plans: &LevelPlans) {
        info!(
            "Home garden ranges: planting {} meshes with {} range plans at {} lines",
            self.all,
            plans.by_reach.len(),
            plans.lines.count(),
        );
        debug!(
            "Home garden ranges: largest chunk planned {} meshes",
            self.largest
        );
    }
}

pub(super) fn cell_of(plant: &Plant) -> IVec2 {
    IVec2::new(
        (plant.east / CELL_M).floor() as i32,
        (plant.south / CELL_M).floor() as i32,
    )
}

fn chunk_plan<'a>(
    cell: IVec2,
    plants: &[&'a Plant],
    release: &GardenRelease,
    ranging: Ranging<'_>,
    plans: &mut LevelPlans,
) -> ChunkPlan<'a> {
    let middle = Vec3::new(
        (cell.x as f32 + 0.5) * CELL_M,
        0.0,
        (cell.y as f32 + 0.5) * CELL_M,
    );
    let mut reach_m: f32 = 0.0;
    let mut meshes = Vec::new();
    for &plant in plants {
        let reach = PlantReach::of(plant, release, ranging);
        let traced = release
            .traced_shadow(plant)
            .map(|(length_m, to_sun)| TracedShadow {
                length_m,
                to_sun: to_sun.into(),
            });
        // The release check gives every planted tier its place and bounds.
        let placed = |tier| {
            let transform = plant_transform(plant, tier, middle)?;
            let aabb = swaying_bounds(release.bounds_of(&plant.species, tier)?, transform.scale);
            Some((transform, aabb))
        };
        // Levels are nearest first. Both forms of a timed change count from the close root.
        let mut changes_at = None;
        // The close and middle meshes use the same detail mesh for their shadow stand-ins.
        let detail = std::cell::LazyCell::new(|| placed(Tier::Detail));
        for Level { tier, range, part } in plans.for_plant(reach).iter().cloned() {
            let placement = if tier == Tier::Detail {
                *detail
            } else {
                placed(tier)
            };
            let Some((transform, aabb)) = placement else {
                continue;
            };
            if tier == Tier::Close && reach.changes_in_time(ranging.choice) {
                changes_at = Some(transform.translation);
            }
            reach_m = reach_m.max(transform.translation.length() + range.end_margin.end);
            meshes.push(PlantedMesh {
                #[cfg(test)]
                name: format!("{} {}", plant.id, tier.name()),
                ranged: Ranged { tier, reach },
                species: &plant.species,
                aabb,
                transform,
                range,
                traced,
                detail: if tier.is_ultras_alone() {
                    *detail
                } else {
                    None
                },
                change: changes_at.map(|root| ChangesInTime::new(root, part)),
            });
        }
    }
    ChunkPlan {
        middle,
        reach_m,
        meshes,
    }
}

/// The plant's mesh of `tier` placed relative to `middle`: its root, its yaw about +Y and its
/// tier's scale, horizontal on X and Z and vertical on Y. `None` for a close mesh the plant has
/// not got.
pub(super) fn plant_transform(plant: &Plant, tier: Tier, middle: Vec3) -> Option<Transform> {
    let [horizontal, vertical] = *plant.scale.of(tier)?;
    Some(Transform {
        translation: Vec3::new(plant.east, *plant.elevation.of(tier)?, plant.south) - middle,
        rotation: Quat::from_rotation_y(plant.yaw),
        scale: Vec3::new(horizontal, vertical, horizontal),
    })
}

/// The farthest the wind can push a point of the mesh aside, in the mesh's horizontal units:
/// its bend share at the plant's height in metres, of the end of the mesh farthest from the root.
/// `scale` is the plant's mesh scale.
fn farthest_sway(bounds: &SpeciesBounds, scale: Vec3) -> f32 {
    let farthest_from_root = bounds.base.abs().max((bounds.base + bounds.height).abs());
    let share = farthest_bend_share(bounds, bounds.height * scale.y);
    share * farthest_from_root * scale.y / scale.x
}

/// The mesh's bounds widened by that sway, for culling. The wind bends a point toward the height of
/// the root and never past it, so the height stays, for a mesh that does not end below its root
/// (the layout checker refuses one). One that starts above its root may dip under its box, by
/// about 6 mm in release r8b. Each tier has the box of its own mesh, as the shader bends each by
/// its own height.
pub(super) fn swaying_bounds(bounds: &SpeciesBounds, scale: Vec3) -> Aabb {
    let half_width = bounds.radius + farthest_sway(bounds, scale);
    Aabb::from_min_max(
        Vec3::new(-half_width, bounds.base, -half_width),
        Vec3::new(half_width, bounds.base + bounds.height, half_width),
    )
}

/// The bounds of the mesh that `swaying_bounds` made `swaying` for, at the same `scale`.
fn mesh_bounds_of(swaying: &Aabb, scale: Vec3) -> SpeciesBounds {
    let mut bounds = SpeciesBounds {
        radius: 0.0,
        base: swaying.center.y - swaying.half_extents.y,
        height: 2.0 * swaying.half_extents.y,
    };
    bounds.radius = swaying.half_extents.x - farthest_sway(&bounds, scale);
    bounds
}

/// The farthest a tree bends in the wind the gardens stand in, as a share of its height:
/// `garden_motion.wesl`'s strongest gust, 2.4, times its 0.022 for plants of 3.8 m or more. A lower
/// one bends up to about half a metre further, within the room the camera keeps over every crown.
const TREE_BEND_SHARE: f32 = 2.4 * 0.022 * BREEZE;

/// A tree's crown for the camera: its mesh as far as such a tree bends in that wind. `swaying` is
/// what `swaying_bounds` made for a mesh of this `scale`, no other box: it holds the farthest any
/// plant is pushed, right for culling, but up to a third of a low plant's height to each side.
pub(in crate::home) fn bending_tree_bounds(swaying: &Aabb, scale: Vec3) -> Aabb {
    let mesh = mesh_bounds_of(swaying, scale);
    debug_assert!(
        mesh.radius > 0.0,
        "not a box of swaying_bounds: {swaying:?}"
    );
    let half_width = mesh.radius + TREE_BEND_SHARE * mesh.height * scale.y / scale.x;
    Aabb {
        half_extents: Vec3A::new(half_width, swaying.half_extents.y, half_width),
        ..*swaying
    }
}

/// The box the gardens give a tree's mesh of this `radius`, one unit tall.
#[cfg(test)]
pub(in crate::home) fn swaying_tree_box(radius: f32, scale: Vec3) -> Aabb {
    let bounds = SpeciesBounds {
        radius,
        base: 0.0,
        height: 1.0,
    };
    swaying_bounds(&bounds, scale)
}

/// One mesh of a plant of an installed release, in the bounds and the place it has in the game.
#[cfg(test)]
pub(in crate::home) struct InstalledPlant {
    pub(in crate::home) mesh_file: String,
    pub(in crate::home) bounds: Aabb,
    pub(in crate::home) placed: Transform,
    /// The plant's size as the layout gives it.
    pub(in crate::home) height_m: f32,
    pub(in crate::home) radius_m: f32,
}

/// Every mesh of the plants of the release in `folder`, the city's origin at the world's.
#[cfg(test)]
pub(in crate::home) fn installed_plants(folder: &std::path::Path) -> Vec<InstalledPlant> {
    let release = super::layout::read_release(folder).unwrap();
    let installed = |(plant, tier): (&Plant, Tier)| {
        let placed = plant_transform(plant, tier, Vec3::ZERO)?;
        let bounds = release.bounds_of(&plant.species, tier)?;
        Some(InstalledPlant {
            mesh_file: species_file(tier, &plant.species),
            bounds: swaying_bounds(bounds, placed.scale),
            placed,
            height_m: plant.height,
            radius_m: plant.radius,
        })
    };
    let meshes = |plant| Tier::EVERY_FORM.map(|tier| (plant, tier));
    release
        .plants
        .iter()
        .flat_map(meshes)
        .filter_map(installed)
        .collect()
}

/// What a picture's planting draws from.
pub(super) struct Stock<'a> {
    pub(super) release: &'a GardenRelease,
    pub(super) lines: ViewLines,
    pub(super) species: &'a GardenSpecies,
    pub(super) far: &'a FarGreen,
}

/// On a bed that is being planted a portion a picture: what is left of it, and what it has cost.
#[derive(Component)]
pub(super) struct BedBeingPlanted {
    choice: GardenChoice,
    /// The species whose plants have a close mesh.
    close: BTreeSet<String>,
    /// The cells yet to plant, in cell order, each with the places of its plants in the release.
    cells: VecDeque<((i32, i32), Vec<usize>)>,
    /// The far shapes go in after the last cell.
    far_shapes_planted: bool,
    /// The ranges the cells share, made for the picture's height of the last portion.
    plans: LevelPlans,
    planned: PlannedMeshes,
    pictures: usize,
    planning: Duration,
    spawning: Duration,
}

impl BedBeingPlanted {
    /// Nothing of `release` planted yet. The close meshes are those of `species` now.
    pub(super) fn new(
        release: &GardenRelease,
        choice: GardenChoice,
        species: &GardenSpecies,
    ) -> Self {
        let planning = Instant::now();
        let close = species.close_species().cloned().collect();
        let lines = ViewLines::default();
        let ranged_as = Ranging::new(release, choice, lines, &close).choice;
        let cells = by_cell(release.plants.iter().zip(0_usize..));
        Self {
            choice,
            close,
            cells: cells.into_iter().collect(),
            far_shapes_planted: false,
            plans: LevelPlans::new(ranged_as, lines),
            planned: PlannedMeshes::default(),
            pictures: 0,
            planning: planning.elapsed(),
            spawning: Duration::ZERO,
        }
    }

    /// Plants under `bed` the chunks that `portion` still holds, and after the last chunk the far
    /// shapes. A mesh not requested is left out. A plant whose leaves let light through takes the
    /// sun's shadows on their backs too, where [`ULTRA_SHADES_LEAF_BACKS`].
    /// [`close_the_portion`] is to follow.
    pub(super) fn plant_a_portion(
        &mut self,
        commands: &mut Commands,
        bed: Entity,
        stock: &Stock<'_>,
        portion: &mut Portion,
    ) {
        let planning = Instant::now();
        let taken_before = portion.taken();
        commands.queue(start_the_spawning_clock);
        self.plant_chunks(commands, bed, stock, portion);
        self.plant_far_shapes(commands, bed, stock, portion);
        if portion.taken() > taken_before {
            self.pictures += 1;
        }
        self.planning += planning.elapsed();
    }

    fn plant_chunks(
        &mut self,
        commands: &mut Commands,
        bed: Entity,
        stock: &Stock<'_>,
        portion: &mut Portion,
    ) {
        if self.plans.lines != stock.lines {
            self.plans = LevelPlans::new(self.plans.choice, stock.lines);
        }
        let ranging = Ranging::new(stock.release, self.choice, stock.lines, &self.close);
        let meshes = stock.species.for_planting();
        while let Some(&((x, y), ref places)) = self.cells.front() {
            let plants: Vec<&Plant> = places
                .iter()
                .map(|&place| &stock.release.plants[place])
                .collect();
            let meshes_in_cell = plants
                .iter()
                .map(|plant| {
                    let reach = PlantReach::of(plant, stock.release, ranging);
                    self.plans.for_plant(reach).len()
                })
                .sum();
            if !portion.take(meshes_in_cell) {
                return;
            }
            let cell = IVec2::new(x, y);
            let chunk = chunk_plan(cell, &plants, stock.release, ranging, &mut self.plans);
            self.planned.count(&chunk);
            spawn_chunk(commands, bed, chunk, &meshes);
            self.cells.pop_front();
        }
    }

    fn plant_far_shapes(
        &mut self,
        commands: &mut Commands,
        bed: Entity,
        stock: &Stock<'_>,
        portion: &mut Portion,
    ) {
        if self.cells.is_empty()
            && !self.far_shapes_planted
            && portion.take(stock.far.meshes().count())
        {
            stock.far.plant(commands, bed, stock.release);
            self.far_shapes_planted = true;
        }
    }

    fn is_whole(&self) -> bool {
        self.cells.is_empty() && self.far_shapes_planted
    }

    /// Makes `bed`, which is whole, the gardens' root, and logs what it cost.
    fn stand(self, mut bed: EntityWorldMut) {
        self.planned.log(&self.plans);
        info!(
            "Home gardens: planted in {} pictures, {:.1} ms to plan and {:.1} ms to spawn",
            self.pictures,
            self.planning.as_secs_f64() * 1e3,
            self.spawning.as_secs_f64() * 1e3
        );
        bed.insert(GardenRoot {
            choice: self.choice,
            close: self.close,
        });
    }
}

/// Makes `bed` ready to be planted: hidden until the gardens are fitted into the city (`swap.rs`).
pub(super) fn begin(commands: &mut Commands, bed: Entity, planting: BedBeingPlanted) {
    commands.entity(bed).insert((
        Name::new("Gardens"),
        BedRanging(planting.plans.choice),
        planting,
        Transform::IDENTITY,
        Visibility::Hidden,
    ));
}

/// When the commands of a picture's planting began to be applied.
#[derive(Resource)]
struct SpawningSince(Instant);

fn start_the_spawning_clock(world: &mut World) {
    world.insert_resource(SpawningSince(Instant::now()));
}

/// Once the commands queued before are applied, and so the portion is spawned: adds what that took
/// to the bed's cost, and has a bed that is whole stand.
pub(super) fn close_the_portion(commands: &mut Commands, bed: Entity) {
    commands.queue(move |world: &mut World| {
        let spawned = world
            .remove_resource::<SpawningSince>()
            .map_or(Duration::ZERO, |SpawningSince(since)| since.elapsed());
        // A bed that went with its city in the meantime has nothing left to end.
        let Ok(mut bed) = world.get_entity_mut(bed) else {
            return;
        };
        let Some(mut planting) = bed.get_mut::<BedBeingPlanted>() else {
            return;
        };
        planting.spawning += spawned;
        if planting.is_whole()
            && let Some(whole) = bed.take::<BedBeingPlanted>()
        {
            whole.stand(bed);
        }
    });
}

/// Plants the whole of `release` on `root` at once.
#[cfg(test)]
pub(super) fn plant(
    commands: &mut Commands,
    root: Entity,
    release: &GardenRelease,
    choice: GardenChoice,
    lines: ViewLines,
    species: &GardenSpecies,
    far: &FarGreen,
) {
    let mut planting = BedBeingPlanted::new(release, choice, species);
    let stock = Stock {
        release,
        lines,
        species,
        far,
    };
    let mut portion = Portion::default();
    portion.open_for_a_picture(usize::MAX);
    planting.plant_a_portion(commands, root, &stock, &mut portion);
    begin(commands, root, planting);
    close_the_portion(commands, root);
}

/// Spawns the plants of `chunk` under the gardens' `root`, and says which entity holds them. A mesh
/// not requested is left out.
pub(super) fn spawn_chunk(
    commands: &mut Commands,
    root: Entity,
    chunk: ChunkPlan<'_>,
    species: &PlantingMeshes<'_>,
) -> Entity {
    let roots = Aabb::enclosing(chunk.meshes.iter().map(|mesh| mesh.transform.translation))
        .unwrap_or_default();
    let chunk_entity = commands
        .spawn((
            GardenChunk {
                reach_m: chunk.reach_m,
                roots,
            },
            ChildOf(root),
            Transform::from_translation(chunk.middle),
            Visibility::Inherited,
        ))
        .id();
    let mut close = PlantBatches::new();
    let mut others = PlantBatches::new();
    for planted in chunk.meshes {
        let Some(meshes) = species.0.get(&(planted.ranged.tier, planted.species)) else {
            continue;
        };
        let form = species.stand_in_form(&planted);
        let lit = ULTRA_SHADES_LEAF_BACKS && meshes.lets_light_through();
        let change = planted.change;
        let traced = planted.traced;
        let bundle = plant_bundle(chunk_entity, planted, meshes);
        match form {
            Some(form) => close.push((bundle, form), change, traced, lit),
            None => others.push(bundle, change, traced, lit),
        }
    }
    close.spawn(commands);
    others.spawn(commands);
    chunk_entity
}

/// Each combination is a different Bevy bundle. Put a mesh directly into
/// its final batch without copying all the meshes through successive partitions.
struct PlantBatches<B> {
    changing_traced: LeafBatches<((B, ChangesInTime), TracedShadow)>,
    changing: LeafBatches<(B, ChangesInTime)>,
    traced: LeafBatches<(B, TracedShadow)>,
    plain: LeafBatches<B>,
}

impl<B: Bundle<Effect: NoBundleEffect>> PlantBatches<B> {
    fn new() -> Self {
        Self {
            changing_traced: LeafBatches::new(),
            changing: LeafBatches::new(),
            traced: LeafBatches::new(),
            plain: LeafBatches::new(),
        }
    }

    fn push(
        &mut self,
        mesh: B,
        change: Option<ChangesInTime>,
        trace: Option<TracedShadow>,
        lit: bool,
    ) {
        match (change, trace) {
            (Some(change), Some(trace)) => self.changing_traced.push(((mesh, change), trace), lit),
            (Some(change), None) => self.changing.push((mesh, change), lit),
            (None, Some(trace)) => self.traced.push((mesh, trace), lit),
            (None, None) => self.plain.push(mesh, lit),
        }
    }

    fn spawn(self, commands: &mut Commands) {
        // Preserve the original ordering both between and within batches.
        self.changing_traced.spawn(commands);
        self.changing.spawn(commands);
        self.traced.spawn(commands);
        self.plain.spawn(commands);
    }
}

/// Some leaves take the sun's shadows on their backs as well.
struct LeafBatches<B> {
    lit: Vec<(B, TransmittedShadowReceiver)>,
    opaque: Vec<B>,
}

impl<B: Bundle<Effect: NoBundleEffect>> LeafBatches<B> {
    fn new() -> Self {
        Self {
            lit: Vec::new(),
            opaque: Vec::new(),
        }
    }

    fn push(&mut self, mesh: B, lit: bool) {
        if lit {
            self.lit.push((mesh, TransmittedShadowReceiver));
        } else {
            self.opaque.push(mesh);
        }
    }

    fn spawn(self, commands: &mut Commands) {
        if !self.lit.is_empty() {
            commands.spawn_batch(self.lit);
        }
        if !self.opaque.is_empty() {
            commands.spawn_batch(self.opaque);
        }
    }
}

/// What one plant mesh spawns with.
type PlantBundle = (
    GardenDecoration,
    HeldForFirstPicture,
    ChildOf,
    Mesh3d,
    MeshMaterial3d<GardenMaterial>,
    Transform,
    VisibilityRange,
    Ranged,
    Aabb,
    NoAutoAabb,
    ThrowsNoShadow,
    Pickable,
);

fn plant_bundle(chunk: Entity, planted: PlantedMesh<'_>, meshes: &SpeciesMeshes) -> PlantBundle {
    (
        GardenDecoration(
            #[cfg(test)]
            planted.name,
        ),
        HeldForFirstPicture,
        ChildOf(chunk),
        Mesh3d(meshes.mesh.clone()),
        MeshMaterial3d(meshes.material.clone()),
        planted.transform,
        planted.range,
        planted.ranged,
        planted.aabb,
        NoAutoAabb,
        // Until the camera is near (`casting.rs`).
        ThrowsNoShadow::default(),
        Pickable::IGNORE,
    )
}

type RangedPlant = (
    &'static Ranged,
    &'static Transform,
    &'static mut VisibilityRange,
    Option<&'static mut ChangesInTime>,
);

/// Gives every standing plant the range it has in a picture as high as `lines` says, and every chunk
/// the reach that goes with it. Nothing else changes, and what stays is not written.
pub(super) fn range_the_plants_anew(
    lines: Res<ViewLines>,
    roots: Query<(&BedRanging, &Children)>,
    mut chunks: Query<(&mut GardenChunk, &Children)>,
    mut plants: Query<RangedPlant>,
) {
    for (&BedRanging(ranged_as), root_chunks) in &roots {
        // Low, High and the Ultra fallback for releases without close meshes use fixed ranges.
        if ranged_as != GardenChoice::Ultra {
            continue;
        }
        let mut plans = LevelPlans::new(ranged_as, *lines);
        let mut ranged_meshes = 0;
        for &chunk in root_chunks {
            let Ok((mut chunk, chunk_plants)) = chunks.get_mut(chunk) else {
                continue;
            };
            let mut reach_m: f32 = 0.0;
            for &plant in chunk_plants {
                let Ok((ranged, transform, mut range, change)) = plants.get_mut(plant) else {
                    continue;
                };
                if let Some(level) = plans
                    .for_plant(ranged.reach)
                    .iter()
                    .find(|level| level.tier == ranged.tier)
                {
                    ranged_meshes += 1;
                    range.set_if_neq(level.range.clone());
                    if let Some(mut change) = change
                        && !change.has_the_part(level.part)
                    {
                        change.take_the_part(level.part);
                    }
                }
                reach_m = reach_m.max(transform.translation.length() + range.end_margin.end);
            }
            if chunk.reach_m.to_bits() != reach_m.to_bits() {
                chunk.reach_m = reach_m;
            }
        }
        info!(
            "Home garden ranges: resized {ranged_meshes} meshes with {} range plans at {} lines",
            plans.by_reach.len(),
            lines.count(),
        );
    }
}

/// Whether a chunk whose middle stands at `middle` and whose plants draw to `reach_m` from it is
/// within the reach of any of the `cameras`.
pub(super) fn chunk_in_reach(middle: Vec3, reach_m: f32, cameras: &[Vec3]) -> bool {
    cameras
        .iter()
        .any(|camera| camera.distance_squared(middle) <= reach_m * reach_m)
}

#[cfg(test)]
mod tests {
    use super::super::{
        changing::change_the_forms,
        layout::{GardenError, PerTier, fixtures, read_release},
        wind::ShadowMapStages,
    };
    use super::*;
    use crate::tests::Scratch;

    #[test]
    fn no_plant_wears_a_surface_that_one_sees_through() {
        let mut surfaces = Assets::<StandardMaterial>::default();
        let mut materials = Assets::<GardenMaterial>::default();
        let wind = WindUniform::new(1.0, GardenChoice::Ultra.breeze());
        let glass = StandardMaterial {
            specular_transmission: 0.8,
            ..default()
        };
        let meshes = SpeciesMeshes {
            compression: None,
            mesh: Handle::default(),
            surface: Some(surfaces.add(glass)),
            material: materials.add(species_material("olive", wind, Handle::default())),
            leaf_light: 0.0,
            full_glow: LinearRgba::BLACK,
            adopted: false,
        };
        let plant = meshes.material.clone();
        let mut species = GardenSpecies(BTreeMap::from([(
            (Tier::Close, "olive".to_owned()),
            meshes,
        )]));

        adopt_surfaces(&mut species, &surfaces, &mut materials);

        assert!(species.0.values().all(|meshes| meshes.adopted));
        let worn = &materials.get(&plant).expect("the plant's material").base;
        assert_eq!(worn.specular_transmission.to_bits(), 0.0_f32.to_bits());
    }

    #[test]
    fn planting_keeps_the_component_sets_and_child_order_of_every_batch() {
        #[derive(Component)]
        struct Number(u8);

        let mut world = World::new();
        let chunk = world.spawn_empty().id();
        let mut batches = PlantBatches::new();
        for id in 0..16 {
            let change = (id & 4 != 0).then(|| ChangesInTime::new(Vec3::ZERO, None));
            let trace = (id & 2 != 0).then_some(TracedShadow {
                length_m: 10.0,
                to_sun: Vec3A::Y,
            });
            batches.push((Number(id), ChildOf(chunk)), change, trace, id & 1 != 0);
        }
        batches.spawn(&mut world.commands());
        world.flush();
        let children = world.get::<Children>(chunk).unwrap();
        let mut numbers = Vec::new();
        for child in children.iter() {
            let entity = world.entity(child);
            let id = entity.get::<Number>().unwrap().0;
            assert_eq!(entity.contains::<ChangesInTime>(), id & 4 != 0);
            assert_eq!(entity.contains::<TracedShadow>(), id & 2 != 0);
            assert_eq!(entity.contains::<TransmittedShadowReceiver>(), id & 1 != 0);
            numbers.push(id);
        }
        assert_eq!(
            numbers,
            [7, 15, 6, 14, 5, 13, 4, 12, 3, 11, 2, 10, 1, 9, 0, 8]
        );
    }

    #[test]
    fn a_plant_is_ranged_with_a_close_mesh_only_where_its_species_has_one() {
        let close: BTreeSet<String> = ["boxwood".to_owned()].into();
        let ranging = Ranging {
            choice: GardenChoice::Ultra,
            lines: ViewLines::default(),
            close: &close,
        };
        assert_eq!(ranging.finest_of("boxwood"), Finest::Close);
        assert_eq!(ranging.finest_of("holm-oak"), Finest::Detail);
        assert_eq!(ranging.finest_of("olive"), Finest::Detail);
    }

    #[test]
    fn a_plant_whose_detail_mesh_looks_different_keeps_its_close_mesh_for_longer() {
        let kinds = ["glowweed", "wormwood", "wormwood-green", "bed-moss-p1m2"];
        let close: BTreeSet<String> = kinds.map(str::to_owned).into();
        let ranging = Ranging {
            choice: GardenChoice::Ultra,
            lines: ViewLines::default(),
            close: &close,
        };
        assert_eq!(
            kinds.map(|species| ranging.finest_of(species)),
            [
                Finest::CloseForLonger,
                Finest::CloseForLonger,
                Finest::Close,
                Finest::Close
            ]
        );
    }

    #[test]
    fn the_cypress_has_a_close_mesh_for_near_views_and_the_other_trees_have_not() {
        let close: BTreeSet<String> = ["cypress", "holm-oak", "olive"].map(str::to_owned).into();
        let ranging = Ranging {
            choice: GardenChoice::Ultra,
            lines: ViewLines::default(),
            close: &close,
        };
        assert_eq!(ranging.finest_of("cypress"), Finest::CloseOnlyNear);
        assert_eq!(ranging.finest_of("holm-oak"), Finest::Close);
        assert_eq!(ranging.finest_of("olive"), Finest::Close);
    }

    #[test]
    fn the_cypress_alone_changes_its_shadow_with_its_meshes() {
        let wind = WindUniform::new(2.0, BREEZE);
        let plain = garden_material(StandardMaterial::default(), wind, Handle::default());
        let blending = blending_in_shadow_maps(plain.clone());
        for (species, expected) in [
            ("cypress", &blending),
            ("holm-oak", &plain),
            ("olive", &plain),
            ("wormwood", &plain),
        ] {
            let material = species_material(species, wind, Handle::default());
            assert_eq!(
                ShadowMapStages::from(&material.extension),
                ShadowMapStages::from(&expected.extension),
                "{species}"
            );
        }
    }

    fn plant_at(east: f32, south: f32) -> Plant {
        Plant {
            id: "p".to_owned(),
            species: "cypress".to_owned(),
            east,
            south,
            yaw: std::f32::consts::FRAC_PI_2,
            height: 10.0,
            radius: 2.0,
            elevation: PerTier {
                close: None,
                detail: 3.0,
                distance: 3.1,
            },
            scale: PerTier {
                close: None,
                detail: [4.0, 10.0],
                distance: [4.2, 10.5],
            },
            far: None,
            shadow_m: None,
        }
    }

    #[test]
    fn a_plant_falls_in_the_64_m_cell_that_holds_its_root() {
        assert_eq!(cell_of(&plant_at(0.0, 0.0)), IVec2::new(0, 0));
        assert_eq!(cell_of(&plant_at(63.9, 64.0)), IVec2::new(0, 1));
        assert_eq!(cell_of(&plant_at(-0.1, -64.1)), IVec2::new(-1, -2));
    }

    /// The species of `release` whose close mesh can be had.
    fn usable_close(release: &GardenRelease) -> BTreeSet<String> {
        release
            .species
            .keys()
            .filter(|species| release.has_usable_close(species))
            .cloned()
            .collect()
    }

    /// A tier that is ranged and not planted leaves a hole at its distances.
    #[test]
    fn every_tier_a_choice_ranges_is_held_and_planted_for_every_plant() {
        let scratch = Scratch::new("gardens-plan-every-tier");
        fixtures::write_middle_release(&scratch.0);
        let whole = read_release(&scratch.0).expect("the middle fixture");
        let mut without_close = whole.clone();
        without_close.lose_close(
            fixtures::CLOSE_SPECIES,
            GardenError::MissingFile(species_file(Tier::Close, fixtures::CLOSE_SPECIES)),
        );
        for (release, choice) in [&whole, &without_close]
            .into_iter()
            .flat_map(|release| GardenChoice::ALL.map(|choice| (release, choice)))
        {
            let close = usable_close(release);
            let ranging = Ranging::new(release, choice, ViewLines::L1440, &close);
            let mut ranged = Vec::new();
            for plant in &release.plants {
                let class = SizeClass::of(projected_size(plant.radius, plant.height));
                let near = NearForms {
                    finest: ranging.finest_of(&plant.species),
                    middle_until_m: release.middle_until_m(&plant.species),
                };
                for (tier, _) in tier_ranges(ranging.choice, ranging.lines, near, class) {
                    assert!(choice.held_tiers().contains(&tier), "{choice:?}: {tier:?}");
                    ranged.push(format!("{} {}", plant.id, tier.name()));
                }
            }
            let mut planted: Vec<String> = chunk_plans(release, ranging)
                .into_iter()
                .flat_map(|chunk| chunk.meshes)
                .map(|mesh| mesh.name)
                .collect();
            ranged.sort();
            planted.sort();
            assert_eq!(planted, ranged, "{choice:?}, close meshes of {close:?}");
        }
    }

    #[test]
    fn a_close_mesh_and_a_middle_form_alone_know_where_their_plant_has_the_detail_mesh() {
        let scratch = Scratch::new("gardens-plan-detail-places");
        fixtures::write_middle_release(&scratch.0);
        let release = read_release(&scratch.0).expect("the middle fixture");
        let close = usable_close(&release);
        let ranging = Ranging::new(&release, GardenChoice::Ultra, ViewLines::L1440, &close);
        let meshes: Vec<_> = chunk_plans(&release, ranging)
            .into_iter()
            .flat_map(|chunk| chunk.meshes)
            .collect();
        let plant_of = |mesh: &PlantedMesh<'_>| mesh.name.rsplit_once(' ').unwrap().0.to_owned();
        let mut with_a_stand_in = BTreeSet::new();
        for mesh in &meshes {
            if matches!(mesh.ranged.tier, Tier::Detail | Tier::Distance) {
                assert!(mesh.detail.is_none(), "{}", mesh.name);
                continue;
            }
            with_a_stand_in.insert(mesh.ranged.tier);
            let detail = meshes
                .iter()
                .find(|other| {
                    other.ranged.tier == Tier::Detail && plant_of(other) == plant_of(mesh)
                })
                .expect("its detail mesh");
            assert_eq!(mesh.detail, Some((detail.transform, detail.aabb)));
            if mesh.ranged.tier == Tier::Middle {
                assert_eq!(mesh.transform, detail.transform, "{}", mesh.name);
            }
        }
        assert_eq!(with_a_stand_in, BTreeSet::from([Tier::Close, Tier::Middle]));
    }

    #[test]
    fn shared_ranges_keep_distinct_sizes_forms_and_far_transitions() {
        let usual = PlantReach {
            finest: Finest::Close,
            middle_until_m: None,
            class: SizeClass::of(11.3),
            far_shape: None,
        };
        let reaches = [
            usual,
            PlantReach {
                class: SizeClass::of(20.0),
                ..usual
            },
            PlantReach {
                finest: Finest::CloseOnlyNear,
                ..usual
            },
            PlantReach {
                middle_until_m: Some(FloatOrd(140.0)),
                ..usual
            },
            PlantReach {
                far_shape: Some(far_transition(400.0, 1.0)),
                ..usual
            },
            PlantReach {
                far_shape: Some(far_transition(400.0, 3.9)),
                ..usual
            },
            PlantReach {
                far_shape: Some(far_transition(400.0, 4.1)),
                ..usual
            },
            PlantReach {
                far_shape: Some(far_transition(410.0, 1.0)),
                ..usual
            },
        ];
        for lines in [
            ViewLines::L720,
            ViewLines::L1080,
            ViewLines::L1440,
            ViewLines::L2160,
        ] {
            let mut plans = LevelPlans::new(GardenChoice::Ultra, lines);
            for reach in reaches.into_iter().chain(reaches.into_iter().rev()) {
                let expected = reach.levels(GardenChoice::Ultra, lines);
                assert!(plans.for_plant(reach) == expected, "{reach:?} at {lines:?}");
            }
            // Only 1.0 and 3.9 m share the same four-metre radius step.
            assert_eq!(plans.by_reach.len(), reaches.len() - 1);
        }
    }

    /// A plant of 11.3 m has room for its middle form in 1080 lines and none in 720, while the
    /// place of its change stays. Whatever form it stood in, the camera at rest there sees one.
    #[test]
    fn a_plant_whose_next_form_becomes_another_one_still_shows_one_form() {
        let reach = PlantReach {
            finest: Finest::CloseOnlyNear,
            middle_until_m: Some(FloatOrd(140.0)),
            class: SizeClass::of(11.3),
            far_shape: None,
        };
        let next_form = |lines| {
            let levels = reach.levels(GardenChoice::Ultra, lines);
            let mut forms = levels.iter().filter(|level| level.part.is_some());
            forms.nth(1).expect("a next form").tier
        };
        assert_eq!(next_form(ViewLines::L720), Tier::Detail);
        assert_eq!(next_form(ViewLines::L1080), Tier::Middle);

        for (came_from_m, rests_at_m) in [(5.0, 41.0), (80.0, 41.0), (5.0, 37.0), (80.0, 32.0)] {
            let mut app = App::new();
            app.init_resource::<Time<Real>>()
                .insert_resource(ViewLines::L720)
                .add_systems(Update, (range_the_plants_anew, change_the_forms).chain());
            let world = app.world_mut();
            let root = world.spawn(BedRanging(GardenChoice::Ultra)).id();
            let chunk = (
                GardenChunk {
                    reach_m: 0.0,
                    roots: Aabb::default(),
                },
                GlobalTransform::IDENTITY,
                ChildOf(root),
            );
            let chunk = world.spawn(chunk).id();
            for level in reach.levels(GardenChoice::Ultra, ViewLines::L720) {
                let tier = level.tier;
                world.spawn((
                    ChildOf(chunk),
                    Transform::IDENTITY,
                    Ranged { tier, reach },
                    level.range,
                    ChangesInTime::new(Vec3::ZERO, level.part),
                ));
            }
            let camera = world.spawn(Camera3d::default()).id();
            let mut picture = |distance_m: f32, lines| {
                let world = app.world_mut();
                let at = GlobalTransform::from_translation(Vec3::X * distance_m);
                world.entity_mut(camera).insert(at);
                world.insert_resource(lines);
                app.update();
                let world = app.world_mut();
                let mut meshes = world.query::<(&VisibilityRange, &Visibility)>();
                meshes
                    .iter(world)
                    .filter(|(range, visibility)| {
                        let whole = range.start_margin.end..=range.end_margin.start;
                        whole.contains(&distance_m) && **visibility != Visibility::Hidden
                    })
                    .count()
            };
            assert_eq!(picture(came_from_m, ViewLines::L720), 1);
            for lines in [ViewLines::L720, ViewLines::L1080, ViewLines::L720] {
                let shown = picture(rests_at_m, lines);
                assert_eq!(shown, 1, "from {came_from_m} to {rests_at_m} m, {lines:?}");
            }
        }
    }

    #[test]
    fn a_release_without_a_close_tier_is_ranged_at_ultra_as_at_high() {
        let scratch = Scratch::new("gardens-plan-two-tiers");
        fixtures::write_release(&scratch.0);
        let release = read_release(&scratch.0).expect("the fixture");
        let none = BTreeSet::new();
        let plans =
            |choice, lines| chunk_plans(&release, Ranging::new(&release, choice, lines, &none));
        for lines in [ViewLines::L720, ViewLines::L2160] {
            assert!(
                plans(GardenChoice::Ultra, lines) == plans(GardenChoice::High, ViewLines::L720),
                "{lines:?}"
            );
        }
    }

    #[test]
    fn a_plant_stands_at_its_root_with_its_yaw_and_tier_scale() {
        let plant = plant_at(10.0, 20.0);
        let middle = Vec3::new(32.0, 0.0, 32.0);
        assert_eq!(plant_transform(&plant, Tier::Close, middle), None);
        let transform =
            plant_transform(&plant, Tier::Distance, middle).expect("every plant has a distance");
        assert_eq!(transform.translation, Vec3::new(-22.0, 3.1, -12.0));
        assert_eq!(transform.scale, Vec3::new(4.2, 10.5, 4.2));
        // +X turns to -Z under a quarter turn about +Y, as glTF's rotation [0, sin, 0, cos] does.
        assert!(
            transform
                .rotation
                .mul_vec3(Vec3::X)
                .abs_diff_eq(Vec3::NEG_Z, 1e-6)
        );
    }

    #[test]
    fn the_bounds_widen_by_the_sway_and_keep_the_height() {
        let bounds = SpeciesBounds {
            radius: 0.5,
            base: 0.002,
            height: 1.0,
        };
        let aabb = swaying_bounds(&bounds, Vec3::new(4.0, 10.0, 4.0));
        // The top, 10.02 m over the root, sways up to 0.053 of that; the mesh is 4x wider than a
        // metre unit.
        let half_width = 0.5 + 2.41 * 0.022 * 10.02 / 4.0;
        assert!((aabb.half_extents.x - half_width).abs() < 1e-5, "{aabb:?}");
        assert!((aabb.half_extents.z - half_width).abs() < 1e-5);
        assert!((aabb.min().y - 0.002).abs() < 1e-6 && (aabb.max().y - 1.002).abs() < 1e-6);
    }

    #[test]
    fn a_bending_tree_is_its_crown_and_a_twentieth_of_its_height_wide_on_each_side() {
        let bounds = SpeciesBounds {
            radius: 0.15,
            base: 0.002,
            height: 1.0,
        };
        let scale = Vec3::new(20.0, 15.0, 20.0);
        let swaying = swaying_bounds(&bounds, scale);
        let bending = bending_tree_bounds(&swaying, scale);
        let half_width_m = 20.0 * bending.half_extents.x;
        // 3 m of crown, and 0.0528 of 15 m.
        assert!((half_width_m - 3.792).abs() < 1e-3, "{half_width_m}");
        assert_eq!(bending.half_extents.x, bending.half_extents.z);
        assert_eq!(bending.half_extents.y, swaying.half_extents.y);
        assert_eq!(bending.center, swaying.center);
    }

    #[test]
    fn the_box_of_a_10_m_tree_of_radius_1_5_m_is_at_most_2_1_m_to_a_side() {
        let bounds = SpeciesBounds {
            radius: 0.15,
            base: 0.002,
            height: 1.0,
        };
        let aabb = swaying_bounds(&bounds, Vec3::splat(10.0));
        let half_width_m = 10.0 * aabb.half_extents.x;
        assert!((1.5..=2.1).contains(&half_width_m), "{half_width_m}");
    }

    #[test]
    fn a_point_farther_from_the_root_than_the_mesh_is_high_widens_the_box() {
        let on_the_root = SpeciesBounds {
            radius: 0.5,
            base: 0.0,
            height: 1.0,
        };
        let raised = SpeciesBounds {
            base: 0.5,
            ..on_the_root
        };
        let sway_of =
            |bounds| swaying_bounds(&bounds, Vec3::splat(10.0)).half_extents.x - bounds.radius;
        assert!((sway_of(raised) - 1.5 * sway_of(on_the_root)).abs() < 1e-5);
    }

    /// A low, a middle and a tall plant, one that dips under its root, and a long hanging one whose
    /// box is narrower than its crown.
    #[test]
    fn the_cameras_crown_is_the_mesh_and_a_trees_bend_whatever_the_plant() {
        for (base, height_m) in [
            (0.002, 0.5),
            (0.002, 2.8),
            (0.002, 15.0),
            (-0.08, 15.0),
            (0.45, 3.0),
            (-1.0, 12.0),
        ] {
            let bounds = SpeciesBounds {
                radius: 0.15,
                base,
                height: 1.0,
            };
            let scale = Vec3::new(20.0, height_m, 20.0);

            let crown = bending_tree_bounds(&swaying_bounds(&bounds, scale), scale);

            let half_width_m = 20.0 * crown.half_extents.x;
            let expected_m = 20.0 * 0.15 + 0.0528 * height_m;
            assert!(
                (half_width_m - expected_m).abs() < 1e-4,
                "base {base}, {height_m} m: {half_width_m}, not {expected_m}"
            );
        }
    }

    #[test]
    fn a_chunk_is_culled_whole_beyond_its_reach_of_every_camera() {
        let middle = Vec3::new(32.0, 0.0, 32.0);
        assert!(chunk_in_reach(
            middle,
            100.0,
            &[Vec3::new(32.0, 99.0, 32.0)]
        ));
        assert!(!chunk_in_reach(
            middle,
            100.0,
            &[Vec3::new(32.0, 101.0, 32.0)]
        ));
        assert!(chunk_in_reach(
            middle,
            100.0,
            &[Vec3::splat(10_000.0), Vec3::new(40.0, 10.0, 40.0)]
        ));
        assert!(!chunk_in_reach(middle, 100.0, &[]));
    }

    #[test]
    fn the_species_file_loads_from_the_gardens_source() {
        assert_eq!(
            species_asset(Tier::Detail, "holm-oak").to_string(),
            "gardens://species/detail/holm-oak.glb"
        );
        assert_eq!(surface_label(), "Material0/std");
    }
}
