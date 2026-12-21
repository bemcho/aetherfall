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

use std::{collections::BTreeMap, fmt};

use bevy::{
    asset::AssetPath,
    camera::{
        primitives::Aabb,
        visibility::{NoAutoAabb, VisibilityRange},
    },
    gltf::GltfAssetLabel,
    prelude::*,
    render::storage::ShaderBuffer,
};

use super::{
    GardenQuality,
    layout::{GARDENS_FOLDER, GardenRelease, PerTier, Plant, SpeciesBounds, Tier, species_file},
    tiers::{SizeClass, projected_size, tier_ranges},
    wind::{GardenMaterial, SWAY_SHARE, WindUniform, garden_material},
};

/// The side of a chunk's square cell, in metres.
const CELL_M: f32 = 64.0;
/// The asset source rooted at the city folder (`city.rs` registers it before the plugins build).
// TODO(stage 3): share `city.rs`'s `SOURCE` instead of repeating its name here.
const CITY_SOURCE: &str = "city";

/// The gardens under the city root, planted at one quality.
#[derive(Component, Debug)]
pub(super) struct GardenRoot {
    pub(super) quality: GardenQuality,
}

/// The plants of one cell, under an entity at the cell's middle, and how far from that middle its
/// farthest plant still draws.
#[derive(Component, Debug)]
pub(super) struct GardenChunk {
    pub(super) reach_m: f32,
}

/// Every garden plant carries this: decoration that routes, picking and label occlusion ignore.
#[derive(Component, Debug)]
pub(in crate::home) struct GardenDecoration;

/// The shared handles of one species in one tier.
pub(super) struct SpeciesMeshes {
    pub(super) mesh: Handle<Mesh>,
    /// The file's own surface, copied into `material` once it has loaded.
    pub(super) surface: Handle<StandardMaterial>,
    pub(super) material: Handle<GardenMaterial>,
    adopted: bool,
}

/// Every species mesh the gardens have asked for, by tier and species.
#[derive(Resource, Default)]
pub(super) struct GardenSpecies(pub(super) BTreeMap<(Tier, String), SpeciesMeshes>);

impl GardenSpecies {
    /// Every species of the tiers `quality` draws wears its file's surface.
    pub(super) fn dressed_for(&self, quality: GardenQuality) -> bool {
        let tiers = quality.tiers();
        self.0
            .iter()
            .filter(|((tier, _), _)| tiers.contains(tier))
            .all(|(_, meshes)| meshes.adopted)
    }

    /// The species files that did not load, once no load is still under way: `None` while one
    /// is, and when none failed.
    pub(super) fn lost(&self, server: &AssetServer) -> Option<LostSpecies> {
        let mut lost = Vec::new();
        for ((tier, name), meshes) in self.0.iter().filter(|(_, meshes)| !meshes.adopted) {
            if !failed(server, &meshes.mesh, &meshes.surface) {
                return None;
            }
            lost.push(species_file(*tier, name));
        }
        let count = lost.len();
        let first = lost.into_iter().next()?;
        Some(LostSpecies { first, count })
    }
}

/// The species files that did not load: the first by tier and name, and how many.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct LostSpecies {
    pub(super) first: String,
    pub(super) count: usize,
}

impl fmt::Display for LostSpecies {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(
            formatter,
            "{} does not load (species files lost: {})",
            self.first, self.count
        )
    }
}

/// Asks for the species meshes of the tiers `quality` draws and sets their wind, timed by
/// `clock`.
pub(super) fn request_species(
    release: &GardenRelease,
    quality: GardenQuality,
    clock: &Handle<ShaderBuffer>,
    server: &AssetServer,
    materials: &mut Assets<GardenMaterial>,
    species: &mut GardenSpecies,
) {
    for &tier in quality.tiers() {
        for (name, bounds) in &release.species {
            let wind = WindUniform::new(bounds.of(tier).height, quality.breeze());
            let meshes = species.0.entry((tier, name.clone())).or_insert_with(|| {
                species_meshes(tier, name, wind, clock.clone(), server, materials)
            });
            if let Some(mut material) = materials.get_mut(&meshes.material) {
                material.extension.wind = wind;
            }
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
        adopted: false,
    }
}

/// A species file as the city's asset source names it.
pub(super) fn species_asset(tier: Tier, species: &str) -> AssetPath<'static> {
    AssetPath::from(format!(
        "{CITY_SOURCE}://{GARDENS_FOLDER}/{}",
        species_file(tier, species)
    ))
}

/// The label Bevy's glTF loader gives a file's first material as a `StandardMaterial`.
fn surface_label() -> String {
    let material = GltfAssetLabel::Material {
        index: 0,
        is_scale_inverted: false,
    };
    format!("{material}/std")
}

/// Copies each loaded species surface into its garden material; the plants of a species that
/// has none stay hidden.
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
            meshes.adopted = true;
        }
    }
}

fn failed(server: &AssetServer, mesh: &Handle<Mesh>, surface: &Handle<StandardMaterial>) -> bool {
    let failed = |id| {
        server
            .get_load_state(id)
            .is_some_and(|state| state.is_failed())
    };
    failed(mesh.id().untyped()) || failed(surface.id().untyped())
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
            let transform = plant_transform(plant, tier, middle);
            reach_m = reach_m.max(transform.translation.length() + range.end_margin.end);
            meshes.push(PlantedMesh {
                name: format!("{} {}", plant.id, tier.name()),
                tier,
                species: &plant.species,
                aabb: swaying_bounds(bounds.of(tier), plant, tier),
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
/// tier's scale, horizontal on X and Z and vertical on Y.
pub(super) fn plant_transform(plant: &Plant, tier: Tier, middle: Vec3) -> Transform {
    let [horizontal, vertical] = *plant.scale.of(tier);
    Transform {
        translation: Vec3::new(plant.east, *plant.elevation.of(tier), plant.south) - middle,
        rotation: Quat::from_rotation_y(plant.yaw),
        scale: Vec3::new(horizontal, vertical, horizontal),
    }
}

/// The mesh's bounds widened by the farthest the wind can push its top: `SWAY_SHARE` of the
/// plant's height in metres, in the mesh's horizontal units. The wind never lifts a point and
/// never lowers one under the root, so the height stays.
pub(super) fn swaying_bounds(bounds: &SpeciesBounds, plant: &Plant, tier: Tier) -> Aabb {
    let [horizontal, vertical] = *plant.scale.of(tier);
    let sway = SWAY_SHARE * bounds.height * vertical / horizontal;
    let half_width = bounds.radius + sway;
    Aabb::from_min_max(
        Vec3::new(-half_width, bounds.base, -half_width),
        Vec3::new(half_width, bounds.base + bounds.height, half_width),
    )
}

/// Spawns `release` at `quality` under the city root `city`. The species of its tiers must have
/// been requested.
pub(super) fn plant(
    commands: &mut Commands,
    city: Entity,
    release: &GardenRelease,
    quality: GardenQuality,
    species: &GardenSpecies,
) {
    let root = commands
        .spawn((
            Name::new("Gardens"),
            GardenRoot { quality },
            ChildOf(city),
            Transform::IDENTITY,
            // Shown once every species wears its own surface (`show_the_gardens`).
            Visibility::Hidden,
        ))
        .id();
    for chunk in chunk_plans(release, quality) {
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
        let plants: Vec<PlantBundle> = chunk
            .meshes
            .into_iter()
            .filter_map(|planted| plant_bundle(chunk_entity, planted, species))
            .collect();
        commands.spawn_batch(plants);
    }
}

/// What one plant mesh spawns with.
type PlantBundle = (
    Name,
    GardenDecoration,
    ChildOf,
    Mesh3d,
    MeshMaterial3d<GardenMaterial>,
    Transform,
    VisibilityRange,
    Aabb,
    NoAutoAabb,
    Pickable,
);

fn plant_bundle(
    chunk: Entity,
    planted: PlantedMesh<'_>,
    species: &GardenSpecies,
) -> Option<PlantBundle> {
    let meshes = species.0.get(&(planted.tier, planted.species.to_owned()))?;
    Some((
        Name::new(planted.name),
        GardenDecoration,
        ChildOf(chunk),
        Mesh3d(meshes.mesh.clone()),
        MeshMaterial3d(meshes.material.clone()),
        planted.transform,
        planted.range,
        planted.aabb,
        NoAutoAabb,
        Pickable::IGNORE,
    ))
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
    use super::*;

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
                detail: 3.0,
                distance: 3.1,
            },
            scale: PerTier {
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

    #[test]
    fn a_plant_stands_at_its_root_with_its_yaw_and_tier_scale() {
        let plant = plant_at(10.0, 20.0);
        let transform = plant_transform(&plant, Tier::Distance, Vec3::new(32.0, 0.0, 32.0));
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
        let aabb = swaying_bounds(&bounds, &plant_at(0.0, 0.0), Tier::Detail);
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
    fn the_species_file_loads_from_the_city_source() {
        assert_eq!(
            species_asset(Tier::Detail, "holm-oak").to_string(),
            "city://gardens/species/detail/holm-oak.glb"
        );
        assert_eq!(surface_label(), "Material0/std");
    }
}
