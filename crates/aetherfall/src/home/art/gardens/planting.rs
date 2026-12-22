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

use std::collections::BTreeMap;

use bevy::{
    asset::AssetPath,
    camera::{
        primitives::Aabb,
        visibility::{NoAutoAabb, VisibilityRange},
    },
    gltf::GltfAssetLabel,
    light::TransmittedShadowReceiver,
    prelude::*,
    render::storage::ShaderBuffer,
};

use super::{
    GardenChoice, GardenQuality,
    layout::{GardenRelease, PerTier, Plant, SpeciesBounds, Tier, species_file},
    tiers::{SizeClass, projected_size, tier_ranges},
    wind::{GardenMaterial, SWAY_SHARE, WindUniform, garden_material},
};
use crate::home::art::city::{GARDENS_SOURCE, HeldForFirstPicture};

/// The side of a chunk's square cell, in metres.
const CELL_M: f32 = 64.0;
/// The gardens under the city root, planted for one choice of the row.
#[derive(Component, Debug)]
pub(super) struct GardenRoot {
    pub(super) choice: GardenChoice,
}

/// The plants of one cell, under an entity at the cell's middle, and how far from that middle its
/// farthest plant still draws.
#[derive(Component, Debug)]
pub(super) struct GardenChunk {
    pub(super) reach_m: f32,
}

/// Every garden plant carries this: decoration that routes, picking and label occlusion ignore.
/// It holds the plant's id and tier (`<id> <tier>`) in place of a `Name`, which every query for
/// newly named entities would have to look at, plant by plant.
#[derive(Component, Debug)]
pub(in crate::home) struct GardenDecoration(
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "only tests and a debugger tell one plant from another"
        )
    )]
    pub(super) String,
);

/// The shared handles of one species in one tier.
pub(super) struct SpeciesMeshes {
    pub(super) mesh: Handle<Mesh>,
    /// The file's own surface, copied into `material` once it has loaded.
    pub(super) surface: Handle<StandardMaterial>,
    pub(super) material: Handle<GardenMaterial>,
    /// The share of light through the leaves the material is to have.
    leaf_light: f32,
    adopted: bool,
}

impl SpeciesMeshes {
    /// Whether light passes through the leaves, which picks other render pipelines.
    pub(super) fn lets_light_through(&self) -> bool {
        self.leaf_light > 0.0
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

    /// How many species have their close mesh asked for.
    pub(super) fn close_count(&self) -> usize {
        self.0
            .keys()
            .filter(|(tier, _)| *tier == Tier::Close)
            .count()
    }

    pub(super) fn drop_close(&mut self) {
        self.0.retain(|(tier, _), _| *tier != Tier::Close);
    }

    /// The close mesh of `species`, if it has been asked for.
    pub(super) fn close_of(&self, species: &str) -> Option<&SpeciesMeshes> {
        self.0.get(&(Tier::Close, species.to_owned()))
    }

    pub(super) fn drop_close_of(&mut self, species: &str) {
        self.0.remove(&(Tier::Close, species.to_owned()));
    }

    /// The meshes `planted` is drawn from, if they have been asked for.
    fn drawing(&self, planted: &PlantedMesh<'_>) -> Option<&SpeciesMeshes> {
        self.0.get(&(planted.tier, planted.species.to_owned()))
    }
}

/// What asking for species meshes takes: the release, the choice that holds them, and the wind's
/// clock.
pub(super) struct MeshRequests<'a> {
    pub(super) release: &'a GardenRelease,
    pub(super) choice: GardenChoice,
    pub(super) clock: &'a Handle<ShaderBuffer>,
    pub(super) server: &'a AssetServer,
    pub(super) materials: &'a mut Assets<GardenMaterial>,
    pub(super) species: &'a mut GardenSpecies,
}

impl MeshRequests<'_> {
    /// Asks for the meshes every species has, in the tiers the choice holds. The close meshes are
    /// asked for one by one, as their files pass (`swap.rs`).
    pub(super) fn every_species_meshes(&mut self) {
        let release = self.release;
        for &tier in self.choice.held_tiers() {
            if tier == Tier::Close {
                continue;
            }
            for name in release.species.keys() {
                self.mesh(tier, name);
            }
        }
    }

    /// Asks for the mesh of one species in one tier, if it has that tier, and sets its wind and
    /// the light through its leaves.
    pub(super) fn mesh(&mut self, tier: Tier, name: &str) {
        let Some(bounds) = self
            .release
            .species
            .get(name)
            .and_then(|bounds| bounds.of(tier))
        else {
            return;
        };
        let wind = WindUniform::new(bounds.height, self.choice.breeze());
        let meshes = self
            .species
            .0
            .entry((tier, name.to_owned()))
            .or_insert_with(|| {
                let clock = self.clock.clone();
                species_meshes(tier, name, wind, clock, self.server, self.materials)
            });
        meshes.leaf_light = self.choice.leaf_light(self.release, name);
        if let Some(mut material) = self.materials.get_mut(&meshes.material) {
            material.extension.wind = wind;
            material.base.diffuse_transmission = meshes.leaf_light;
        }
    }
}

fn species_meshes(
    tier: Tier,
    species: &str,
    wind: WindUniform,
    clock: Handle<ShaderBuffer>,
    server: &AssetServer,
    materials: &mut Assets<GardenMaterial>,
) -> SpeciesMeshes {
    let file = species_asset(tier, species);
    SpeciesMeshes {
        mesh: server.load(
            GltfAssetLabel::Primitive {
                mesh: 0,
                primitive: 0,
            }
            .from_asset(file.clone()),
        ),
        surface: server.load(file.with_label(surface_label())),
        material: materials.add(garden_material(StandardMaterial::default(), wind, clock)),
        leaf_light: 0.0,
        adopted: false,
    }
}

/// A species file as the gardens' asset source names it.
pub(super) fn species_asset(tier: Tier, species: &str) -> AssetPath<'static> {
    AssetPath::from(species_file(tier, species)).with_source(GARDENS_SOURCE)
}

/// The label Bevy's glTF loader gives a file's first material as a `StandardMaterial`.
fn surface_label() -> String {
    let material = GltfAssetLabel::Material {
        index: 0,
        is_scale_inverted: false,
    };
    format!("{material}/std")
}

/// Copies each loaded species surface into its garden material, with the light through its leaves;
/// the plants of a species that has none stay hidden.
pub(super) fn adopt_surfaces(
    species: &mut GardenSpecies,
    surfaces: &Assets<StandardMaterial>,
    materials: &mut Assets<GardenMaterial>,
) {
    for meshes in species.0.values_mut().filter(|meshes| !meshes.adopted) {
        if let Some(surface) = surfaces.get(&meshes.surface)
            && let Some(mut material) = materials.get_mut(&meshes.material)
        {
            material.base = surface.clone();
            material.base.diffuse_transmission = meshes.leaf_light;
            meshes.adopted = true;
        }
    }
}

/// One mesh of one plant, ready to spawn in its chunk.
#[derive(Clone, PartialEq)]
pub(super) struct PlantedMesh<'a> {
    pub(super) name: String,
    pub(super) tier: Tier,
    pub(super) species: &'a str,
    /// Relative to the chunk's middle.
    pub(super) transform: Transform,
    pub(super) range: VisibilityRange,
    pub(super) aabb: Aabb,
}

/// The meshes of one cell.
#[derive(Clone, PartialEq)]
pub(super) struct ChunkPlan<'a> {
    /// The cell's middle on the deck.
    pub(super) middle: Vec3,
    pub(super) reach_m: f32,
    pub(super) meshes: Vec<PlantedMesh<'a>>,
}

/// The chunks `quality` draws of `release`, ordered by cell.
pub(super) fn chunk_plans(release: &GardenRelease, quality: GardenQuality) -> Vec<ChunkPlan<'_>> {
    let mut cells: BTreeMap<(i32, i32), Vec<&Plant>> = BTreeMap::new();
    for plant in &release.plants {
        let cell = cell_of(plant);
        cells.entry((cell.x, cell.y)).or_default().push(plant);
    }
    cells
        .into_iter()
        .map(|((x, y), plants)| chunk_plan(IVec2::new(x, y), &plants, &release.species, quality))
        .collect()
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
    species: &BTreeMap<String, PerTier<SpeciesBounds>>,
    quality: GardenQuality,
) -> ChunkPlan<'a> {
    let middle = Vec3::new(
        (cell.x as f32 + 0.5) * CELL_M,
        0.0,
        (cell.y as f32 + 0.5) * CELL_M,
    );
    let mut reach_m: f32 = 0.0;
    let mut meshes = Vec::new();
    // The release check holds every plant's species to the species list.
    for (plant, bounds) in plants
        .iter()
        .filter_map(|plant| Some((*plant, species.get(&plant.species)?)))
    {
        let class = SizeClass::of(projected_size(plant.radius, plant.height));
        for (tier, range) in tier_ranges(quality, class) {
            // The release check gives every planted tier its place and bounds.
            let (Some(transform), Some(bounds)) =
                (plant_transform(plant, tier, middle), bounds.of(tier))
            else {
                continue;
            };
            reach_m = reach_m.max(transform.translation.length() + range.end_margin.end);
            meshes.push(PlantedMesh {
                name: format!("{} {}", plant.id, tier.name()),
                tier,
                species: &plant.species,
                aabb: swaying_bounds(bounds, transform.scale),
                transform,
                range,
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

/// The mesh's bounds widened by the farthest the wind can push its top: `SWAY_SHARE` of the
/// plant's height in metres, in the mesh's horizontal units. The wind never lifts a point and
/// never lowers one under the root, so the height stays. `scale` is the plant's mesh scale.
pub(super) fn swaying_bounds(bounds: &SpeciesBounds, scale: Vec3) -> Aabb {
    let sway = SWAY_SHARE * bounds.height * scale.y / scale.x;
    let half_width = bounds.radius + sway;
    Aabb::from_min_max(
        Vec3::new(-half_width, bounds.base, -half_width),
        Vec3::new(half_width, bounds.base + bounds.height, half_width),
    )
}

/// Spawns `release` as `choice` asks under the city root `city`. The species it holds must have
/// been requested. A plant whose leaves let light through takes the sun's shadows on their backs
/// too.
pub(super) fn plant(
    commands: &mut Commands,
    city: Entity,
    release: &GardenRelease,
    choice: GardenChoice,
    species: &GardenSpecies,
) {
    let root = commands
        .spawn((
            Name::new("Gardens"),
            GardenRoot { choice },
            ChildOf(city),
            Transform::IDENTITY,
            // Shown once the gardens are fitted into the city (`swap.rs`).
            Visibility::Hidden,
        ))
        .id();
    for chunk in chunk_plans(release, choice.quality()) {
        let chunk_entity = commands
            .spawn((
                GardenChunk {
                    reach_m: chunk.reach_m,
                },
                ChildOf(root),
                Transform::from_translation(chunk.middle),
                Visibility::Inherited,
            ))
            .id();
        let (lit_through, opaque): (Vec<_>, Vec<_>) = chunk
            .meshes
            .into_iter()
            .filter_map(|planted| species.drawing(&planted).map(|meshes| (planted, meshes)))
            .partition(|(_, meshes)| meshes.lets_light_through());
        let bundles = |drawn: Vec<(PlantedMesh<'_>, &SpeciesMeshes)>| -> Vec<PlantBundle> {
            drawn
                .into_iter()
                .map(|(planted, meshes)| plant_bundle(chunk_entity, planted, meshes))
                .collect()
        };
        commands.spawn_batch(bundles(opaque));
        let shaded: Vec<_> = bundles(lit_through)
            .into_iter()
            .map(|bundle| (bundle, TransmittedShadowReceiver))
            .collect();
        commands.spawn_batch(shaded);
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
    Aabb,
    NoAutoAabb,
    Pickable,
);

fn plant_bundle(chunk: Entity, planted: PlantedMesh<'_>, meshes: &SpeciesMeshes) -> PlantBundle {
    (
        GardenDecoration(planted.name),
        HeldForFirstPicture,
        ChildOf(chunk),
        Mesh3d(meshes.mesh.clone()),
        MeshMaterial3d(meshes.material.clone()),
        planted.transform,
        planted.range,
        planted.aabb,
        NoAutoAabb,
        Pickable::IGNORE,
    )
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
    use super::super::layout::{fixtures, read_release};
    use super::*;
    use crate::tests::Scratch;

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
        }
    }

    #[test]
    fn a_plant_falls_in_the_64_m_cell_that_holds_its_root() {
        assert_eq!(cell_of(&plant_at(0.0, 0.0)), IVec2::new(0, 0));
        assert_eq!(cell_of(&plant_at(63.9, 64.0)), IVec2::new(0, 1));
        assert_eq!(cell_of(&plant_at(-0.1, -64.1)), IVec2::new(-1, -2));
    }

    /// A tier that is ranged and not planted leaves a hole at its distances.
    #[test]
    fn every_tier_a_choice_ranges_is_held_and_planted_for_every_plant() {
        let scratch = Scratch::new("gardens-plan-every-tier");
        fixtures::write_close_release(&scratch.0);
        let release = read_release(&scratch.0).expect("the close fixture");
        for choice in GardenChoice::ALL {
            let mut ranged = Vec::new();
            for plant in &release.plants {
                let class = SizeClass::of(projected_size(plant.radius, plant.height));
                for (tier, _) in tier_ranges(choice.quality(), class) {
                    assert!(choice.held_tiers().contains(&tier), "{choice:?}: {tier:?}");
                    ranged.push(format!("{} {}", plant.id, tier.name()));
                }
            }
            let mut planted: Vec<String> = chunk_plans(&release, choice.quality())
                .into_iter()
                .flat_map(|chunk| chunk.meshes)
                .map(|mesh| mesh.name)
                .collect();
            ranged.sort();
            planted.sort();
            assert_eq!(planted, ranged, "{choice:?}");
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
        // A 10 m plant sways up to 5.1 m at its top; the mesh is 4x wider than a metre unit.
        let half_width = 0.5 + 5.1 / 4.0;
        assert!((aabb.half_extents.x - half_width).abs() < 1e-5, "{aabb:?}");
        assert!((aabb.half_extents.z - half_width).abs() < 1e-5);
        assert!((aabb.min().y - 0.002).abs() < 1e-6 && (aabb.max().y - 1.002).abs() < 1e-6);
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
