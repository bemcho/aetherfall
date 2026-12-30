//! What is known of the meshes that show more from close by, deep joints or the grain, taken from
//! their data while the main world still has it ([`KnownMeshes`]).
//!
//! - **Cells.** The cells of 8 m in which a mesh has triangles ([`Cells`]). A mesh of the city is
//!   one piece, however far it reaches, so its box is no measure of how near its stone is (`near`).
//! - **Corners.** Three corners laid out as the mesh is, to draw a sample of (`samples`). Meshes
//!   laid out alike share them.
//!
//! A mesh that nothing is known of keeps its joints and its grain at every distance.

use std::{fmt, time::Duration};

use bevy::{
    ecs::system::SystemParam,
    gltf::{Gltf, GltfMaterial, GltfMesh, GltfPrimitive},
    log::warn_once,
    mesh::{MeshAccessError, MeshVertexAttributeId, PrimitiveTopology},
    platform::{
        collections::{HashMap, HashSet},
        time::Instant,
    },
    prelude::*,
    render::render_resource::VertexFormat,
};

use super::{
    grain::{self, Grain},
    joints,
    near::ReachMaterials,
    stone_map_at,
};
use crate::home::art::{
    city::{self, NewCity},
    gardens::three_corners,
};

/// The side of a cell, in metres.
const CELL_M: f32 = 8.0;
/// Added around a triangle's box, so that rounding cannot lose a cell.
const MARGIN_M: f32 = 0.001;
/// No city reaches this far: a position beyond it is a broken file, and halving a triangle down to
/// the size of a cell would take for ever.
const FARTHEST_M: f32 = 100_000.0;

/// The cells of a mesh's own space in which it has triangles.
#[derive(Debug)]
pub(super) struct Cells(Vec<IVec3>);

/// Why nothing is known of a mesh.
#[derive(Debug)]
pub(super) enum UnknownMesh {
    NotATriangleList(PrimitiveTopology),
    Unreadable(MeshAccessError),
    PositionsAreNotThreeNumbers,
    NoSuchCorner(usize),
    PositionOutOfReach(Vec3),
    NoCornersToSample,
}

impl fmt::Display for UnknownMesh {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NotATriangleList(topology) => {
                write!(formatter, "it is no triangle list but {topology:?}")
            }
            Self::Unreadable(error) => write!(formatter, "its data cannot be read: {error}"),
            Self::PositionsAreNotThreeNumbers => {
                write!(formatter, "its positions are not three numbers each")
            }
            Self::NoSuchCorner(number) => {
                write!(formatter, "an index names the missing corner {number}")
            }
            Self::PositionOutOfReach(position) => {
                write!(
                    formatter,
                    "a corner is at {position}, which no city reaches"
                )
            }
            Self::NoCornersToSample => {
                write!(formatter, "no three corners can be cut out of it")
            }
        }
    }
}

impl std::error::Error for UnknownMesh {}

impl Cells {
    /// Every cell that a triangle of `mesh` touches, and maybe some beside them.
    pub(super) fn of(mesh: &Mesh) -> Result<Self, UnknownMesh> {
        let topology = mesh.primitive_topology();
        if topology != PrimitiveTopology::TriangleList {
            return Err(UnknownMesh::NotATriangleList(topology));
        }
        let positions = mesh
            .try_attribute(Mesh::ATTRIBUTE_POSITION)
            .map_err(UnknownMesh::Unreadable)?
            .as_float3()
            .ok_or(UnknownMesh::PositionsAreNotThreeNumbers)?;
        let corner = |number: usize| {
            let position = positions
                .get(number)
                .map(|&position| Vec3::from(position))
                .ok_or(UnknownMesh::NoSuchCorner(number))?;
            within_reach(position)
        };
        let mut numbers = corner_numbers(mesh)?;
        let mut found = HashSet::new();
        let mut pieces = Vec::new();
        while let (Some(a), Some(b), Some(c)) = (numbers.next(), numbers.next(), numbers.next()) {
            note_cells_of(
                [corner(a)?, corner(b)?, corner(c)?],
                &mut found,
                &mut pieces,
            );
        }
        Ok(Self(found.into_iter().collect()))
    }

    fn count(&self) -> usize {
        self.0.len()
    }

    /// How far `point`, in the mesh's space, is from the nearest cell: 0 inside one.
    pub(super) fn distance_to(&self, point: Vec3) -> f32 {
        let mut nearest_squared = f32::INFINITY;
        for cell in &self.0 {
            let low = cell.as_vec3() * CELL_M;
            let squared = point.distance_squared(point.clamp(low, low + CELL_M));
            if squared == 0.0 {
                return 0.0;
            }
            nearest_squared = nearest_squared.min(squared);
        }
        nearest_squared.sqrt()
    }

    #[cfg(test)]
    fn hold(&self, point: Vec3) -> bool {
        self.0.contains(&cell_of(point))
    }
}

/// The corners of the mesh's triangles, three after three.
fn corner_numbers(mesh: &Mesh) -> Result<Box<dyn Iterator<Item = usize> + '_>, UnknownMesh> {
    let indices = mesh.try_indices_option().map_err(UnknownMesh::Unreadable)?;
    Ok(match indices {
        Some(indices) => Box::new(indices.iter()),
        None => Box::new(0..mesh.count_vertices()),
    })
}

fn within_reach(position: Vec3) -> Result<Vec3, UnknownMesh> {
    if position.is_finite() && position.abs().max_element() <= FARTHEST_M {
        Ok(position)
    } else {
        Err(UnknownMesh::PositionOutOfReach(position))
    }
}

fn cell_of(point: Vec3) -> IVec3 {
    (point / CELL_M).floor().as_ivec3()
}

/// Takes every cell of the triangle's box, halving the triangle until each box spans at most two
/// cells along each axis: the box of a long slanted triangle holds far more cells than it touches.
fn note_cells_of(triangle: [Vec3; 3], found: &mut HashSet<IVec3>, pieces: &mut Vec<[Vec3; 3]>) {
    let mut next = Some(triangle);
    while let Some(piece @ [a, b, c]) = next.take().or_else(|| pieces.pop()) {
        let low = cell_of(a.min(b).min(c) - MARGIN_M);
        let high = cell_of(a.max(b).max(c) + MARGIN_M);
        if (high - low).max_element() <= 1 {
            found.extend(cells_between(low, high));
        } else {
            pieces.extend(halved(piece));
        }
    }
}

fn cells_between(low: IVec3, high: IVec3) -> impl Iterator<Item = IVec3> {
    (low.x..=high.x).flat_map(move |x| {
        (low.y..=high.y).flat_map(move |y| (low.z..=high.z).map(move |z| IVec3::new(x, y, z)))
    })
}

/// The two halves of a triangle, cut across its longest side.
fn halved([a, b, c]: [Vec3; 3]) -> [[Vec3; 3]; 2] {
    let length = |[from, to, _]: [Vec3; 3]| from.distance_squared(to);
    let [from, to, apex] = [[b, c, a], [c, a, b]]
        .into_iter()
        .fold([a, b, c], |longest, turned| {
            if length(turned) > length(longest) {
                turned
            } else {
                longest
            }
        });
    let middle = from.midpoint(to);
    [[from, middle, apex], [middle, to, apex]]
}

pub(super) fn distance_to_box(point: Vec3, low: Vec3, high: Vec3) -> f32 {
    point.distance(point.clamp(low, high))
}

/// What tells one vertex layout from another.
type VertexLayout = Vec<(MeshVertexAttributeId, VertexFormat)>;

fn layout_of(mesh: &Mesh) -> Result<VertexLayout, MeshAccessError> {
    let attributes = mesh.try_attributes()?;
    Ok(attributes
        .map(|(attribute, _)| (attribute.id, attribute.format))
        .collect())
}

/// What is known of one mesh.
#[derive(Debug)]
pub(super) struct KnownMesh {
    pub(super) cells: Cells,
    /// Three corners laid out as the mesh is, the same ones for every mesh of that layout.
    pub(super) corners: Handle<Mesh>,
}

/// What is known of the city's meshes that show more from close by.
#[derive(Resource, Default)]
pub(super) struct KnownMeshes {
    by_mesh: HashMap<AssetId<Mesh>, KnownMesh>,
    corners: HashMap<VertexLayout, Handle<Mesh>>,
    /// What taking it has cost so far.
    spent: Duration,
}

impl KnownMeshes {
    pub(super) fn of(&self, mesh: AssetId<Mesh>) -> Option<&KnownMesh> {
        self.by_mesh.get(&mesh)
    }

    /// Takes what is to be known of `mesh`, and says so where that cannot be.
    fn note(&mut self, id: AssetId<Mesh>, mesh: &Mesh, server: &AssetServer) {
        let started = Instant::now();
        match self.look_at(mesh, server) {
            Ok(known) => {
                self.by_mesh.insert(id, known);
            }
            Err(error) => {
                warn_once!(
                    "City stone: a mesh keeps its joints and its grain at every distance: {error}"
                );
            }
        }
        self.spent += started.elapsed();
    }

    fn look_at(&mut self, mesh: &Mesh, server: &AssetServer) -> Result<KnownMesh, UnknownMesh> {
        let cells = Cells::of(mesh)?;
        let layout = layout_of(mesh).map_err(UnknownMesh::Unreadable)?;
        let corners = if let Some(corners) = self.corners.get(&layout) {
            corners.clone()
        } else {
            let cut = three_corners(mesh).ok_or(UnknownMesh::NoCornersToSample)?;
            let corners = server.add(cut);
            self.corners.insert(layout, corners.clone());
            corners
        };
        Ok(KnownMesh { cells, corners })
    }
}

/// The assets of a loaded model that say which of its meshes show more from close by.
#[derive(SystemParam)]
struct Models<'w> {
    gltfs: Res<'w, Assets<Gltf>>,
    gltf_meshes: Res<'w, Assets<GltfMesh>>,
    materials: Res<'w, Assets<GltfMaterial>>,
    city: Option<Res<'w, NewCity>>,
}

impl Models<'_> {
    /// The meshes of `gltf` whose joints can be drawn deep or that wear the grain.
    fn detailed_meshes(&self, gltf: &Gltf) -> impl Iterator<Item = AssetId<Mesh>> {
        gltf.meshes
            .iter()
            .filter_map(|mesh| self.gltf_meshes.get(mesh))
            .flat_map(|mesh| &mesh.primitives)
            .filter(|primitive| self.shows_more_from_close_by(gltf, primitive))
            .map(|primitive| primitive.mesh.id())
    }

    fn shows_more_from_close_by(&self, gltf: &Gltf, primitive: &GltfPrimitive) -> bool {
        let Some((city, worn)) = self.city.as_deref().zip(primitive.material.as_ref()) else {
            return false;
        };
        let colour = self
            .materials
            .get(worn)
            .and_then(|material| material.base_color_texture.as_ref())
            .and_then(Handle::path);
        colour.is_some_and(|colour| {
            let name = name_in(gltf, worn);
            let wears_a_grain = || {
                stone_map_at(colour, name)
                    .is_some_and(|map| Grain::of_stone(map.family, name).is_some())
            };
            joints::has_a_relief(city, colour) || (grain::is_listed(city) && wears_a_grain())
        })
    }
}

/// The name of `material` in the release.
fn name_in<'a>(gltf: &'a Gltf, material: &Handle<GltfMaterial>) -> Option<&'a str> {
    let mut named = gltf.named_materials.iter();
    named
        .find(|(_, one)| *one == material)
        .map(|(name, _)| name.as_ref())
}

/// Looks at the meshes of each model as it finishes loading. `gt_stream` hands a mesh to the card
/// from then on, so this runs before it, on the message that it measures by.
fn note_loaded_models(
    mut loads: MessageReader<AssetEvent<Gltf>>,
    models: Models,
    meshes: Res<Assets<Mesh>>,
    server: Res<AssetServer>,
    mut known: ResMut<KnownMeshes>,
) {
    for event in loads.read() {
        let &AssetEvent::LoadedWithDependencies { id } = event else {
            continue;
        };
        // A model loaded for its scene alone is gone by now: `note_worn_meshes` sees to its meshes.
        let Some(gltf) = models.gltfs.get(id) else {
            continue;
        };
        for mesh in models.detailed_meshes(gltf) {
            if let Some(data) = meshes.get(mesh) {
                known.note(mesh, data, &server);
            }
        }
    }
}

/// A mesh that has just taken its materials, or another shape.
type NewlyWorn = (
    With<ReachMaterials>,
    Or<(Changed<ReachMaterials>, Changed<Mesh3d>)>,
);

/// Looks at the meshes that came another way than as a streamed model, as the gardens'
/// replacements do. Those stay in the main world.
pub(super) fn note_worn_meshes(
    worn: Query<&Mesh3d, NewlyWorn>,
    meshes: Res<Assets<Mesh>>,
    server: Res<AssetServer>,
    mut known: ResMut<KnownMeshes>,
) {
    for Mesh3d(mesh) in &worn {
        if known.of(mesh.id()).is_none()
            && let Some(data) = meshes.get(mesh)
        {
            known.note(mesh.id(), data, &server);
        }
    }
}

/// Drops what is known of a mesh that nothing holds any more. `Removed` is not asked: only `Unused`
/// says that no handle is left, and a mesh handed to the card writes neither.
fn forget_unused(mut gone: MessageReader<AssetEvent<Mesh>>, mut known: ResMut<KnownMeshes>) {
    for event in gone.read() {
        // An unrelated mesh leaving must not invalidate the camera's stone sample.
        if let &AssetEvent::Unused { id } = event
            && known.of(id).is_some()
        {
            known.by_mesh.remove(&id);
        }
    }
}

/// Tells once what the city itself cost: later additions are few.
fn report(known: Res<KnownMeshes>, mut has_told: Local<bool>) {
    if *has_told || known.by_mesh.is_empty() {
        return;
    }
    *has_told = true;
    let count: usize = known.by_mesh.values().map(|mesh| mesh.cells.count()).sum();
    info!(
        "City joints: cells of {} meshes, {count} cells, {} vertex layouts, made in {:.1} ms",
        known.by_mesh.len(),
        known.corners.len(),
        known.spent.as_secs_f64() * 1000.0
    );
}

/// Adds the looking at loaded models. An app without glTF models has none to look at.
pub(super) fn add(app: &mut App) {
    app.init_resource::<KnownMeshes>()
        .add_systems(
            Update,
            (
                forget_unused.run_if(resource_exists::<Messages<AssetEvent<Mesh>>>),
                note_loaded_models.before(gt_stream::StreamSystems).run_if(
                    resource_exists::<Assets<Gltf>>
                        .and_then(resource_exists::<Assets<GltfMesh>>)
                        .and_then(resource_exists::<Assets<GltfMaterial>>)
                        .and_then(resource_exists::<Assets<Mesh>>),
                ),
            ),
        )
        .add_systems(PostUpdate, report.run_if(city::drawn));
}

#[cfg(test)]
pub(super) mod tests {
    use bevy::{asset::RenderAssetUsages, mesh::Indices, state::app::StatesPlugin};
    use gt_stream::{StreamPlugin, StreamedModels};

    use super::super::near::tests::list_the_grain;
    use super::super::{
        joints::tests::list_reliefs,
        tests::{log_on_this_thread, logged_by},
    };
    use super::*;
    use crate::tests::Scratch;

    const FLAGS: &str = "city://modules/maps/flags-colour.ktx2";
    const ROCK: &str = "city://modules/maps/basalt-colour.ktx2";

    /// A flat triangle of 4 m with its corner at `x` on the x axis.
    pub(in super::super) fn patch(x: f32) -> [Vec3; 3] {
        [
            Vec3::new(x, 0.0, 0.0),
            Vec3::new(x + 4.0, 0.0, 0.0),
            Vec3::new(x, 0.0, 4.0),
        ]
    }

    pub(in super::super) fn mesh_of(triangles: &[[Vec3; 3]], usage: RenderAssetUsages) -> Mesh {
        let corners: Vec<[f32; 3]> = triangles
            .iter()
            .flatten()
            .map(|corner| corner.to_array())
            .collect();
        Mesh::new(PrimitiveTopology::TriangleList, usage)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, corners)
    }

    #[derive(States, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    struct Streaming;

    /// `gt_stream`'s own systems and the looking at models, in a city with one relief, in a headless app.
    fn streaming_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<Image>()
            .init_asset::<Gltf>()
            .init_asset::<GltfMesh>()
            .init_asset::<GltfMaterial>()
            .init_asset::<WorldAsset>()
            .init_state::<Streaming>()
            .add_plugins(StreamPlugin::new(Streaming))
            .add_systems(Last, hand_over);
        add(&mut app);
        list_reliefs(&mut app, &["flags"]);
        app
    }

    /// What the renderer does at the end of a frame: a render-only mesh loses its data.
    fn hand_over(mut meshes: ResMut<Assets<Mesh>>) {
        let released: Vec<_> = meshes
            .iter()
            .filter(|(_, mesh)| mesh.asset_usage == RenderAssetUsages::RENDER_WORLD)
            .map(|(id, _)| id)
            .collect();
        for id in released {
            if let Some(mesh) = meshes.get_mut_untracked(id) {
                mesh.take_gpu_data().ok();
            }
        }
    }

    /// What the material of a model's one mesh is called.
    const MATERIAL: &str = "RC17 | stone";

    /// A model of one primitive: `mesh` with the colour map at `map`.
    fn model_of(app: &mut App, mesh: Handle<Mesh>, map: &'static str) -> Gltf {
        let colour = app.world().resource::<AssetServer>().load(map);
        let material = app
            .world_mut()
            .resource_mut::<Assets<GltfMaterial>>()
            .add(GltfMaterial {
                base_color_texture: Some(colour),
                ..default()
            });
        let primitive = GltfPrimitive {
            index: 0,
            parent_mesh_index: 0,
            name: "floor".to_owned(),
            mesh,
            material: Some(material.clone()),
            extras: None,
            material_extras: None,
        };
        let gltf_mesh = app
            .world_mut()
            .resource_mut::<Assets<GltfMesh>>()
            .add(GltfMesh {
                index: 0,
                name: "floor".to_owned(),
                primitives: vec![primitive],
                extras: None,
            });
        Gltf {
            scenes: Vec::new(),
            named_scenes: default(),
            meshes: vec![gltf_mesh],
            named_meshes: default(),
            materials: vec![material.clone()],
            named_materials: HashMap::from_iter([(MATERIAL.into(), material)]),
            nodes: Vec::new(),
            named_nodes: default(),
            skins: Vec::new(),
            named_skins: default(),
            default_scene: Some(Handle::default()),
            animations: Vec::new(),
            named_animations: default(),
            source: None,
        }
    }

    /// Streams a model in whose one mesh wears the map at `map`, and returns that mesh once the
    /// frame in which the model loaded is over.
    fn streamed_mesh(app: &mut App, map: &'static str) -> Handle<Mesh> {
        app.update();
        let mut models = app.world_mut().resource_mut::<StreamedModels>();
        models.estimate("probe.glb", 1 << 10);
        models.pin("probe.glb");
        app.update();
        let loading: Handle<Gltf> = app
            .world()
            .resource::<AssetServer>()
            .get_handle("probe.glb")
            .expect("the stream asked for it");
        let data = mesh_of(&[patch(0.0)], RenderAssetUsages::MAIN_WORLD);
        let mesh = app.world_mut().resource_mut::<Assets<Mesh>>().add(data);
        let gltf = model_of(app, mesh.clone(), map);
        app.world_mut()
            .resource_mut::<Assets<Gltf>>()
            .insert(loading.id(), gltf)
            .expect("a loading handle");
        app.world_mut()
            .write_message(AssetEvent::<Gltf>::LoadedWithDependencies { id: loading.id() });
        app.update();
        mesh
    }

    #[test]
    fn the_cells_are_made_in_the_frame_in_which_the_stream_releases_the_mesh() {
        let mut app = streaming_app();

        let mesh = streamed_mesh(&mut app, FLAGS);

        let data = app.world().resource::<Assets<Mesh>>().get(&mesh);
        let data = data.expect("the asset stays");
        assert_eq!(data.asset_usage, RenderAssetUsages::RENDER_WORLD);
        assert!(data.try_attributes().is_err(), "its data has left");
        assert!(
            app.world()
                .resource::<KnownMeshes>()
                .of(mesh.id())
                .is_some()
        );
    }

    #[test]
    fn in_a_city_with_a_grain_every_stone_that_wears_it_is_looked_at_and_nothing_else_is() {
        for (map, wears_it) in [
            (FLAGS, true),
            (ROCK, true),
            ("city://modules/detail/understory.glb#Texture0", true),
            ("city://modules/maps/hall-stone-colour.ktx2", true),
            ("city://modules/maps/roof-colour.ktx2", false),
        ] {
            let mut app = streaming_app();
            list_the_grain(&mut app);

            let mesh = streamed_mesh(&mut app, map);

            let known = app.world().resource::<KnownMeshes>();
            assert_eq!(known.of(mesh.id()).is_some(), wears_it, "{map}");
        }
    }

    #[test]
    fn without_a_grain_only_a_mesh_whose_family_has_a_relief_in_the_city_is_looked_at() {
        for (map, reliefs) in [(ROCK, ["flags"]), (FLAGS, ["ashlar"])] {
            let mut app = streaming_app();
            list_reliefs(&mut app, &reliefs);

            let mesh = streamed_mesh(&mut app, map);

            let known = app.world().resource::<KnownMeshes>();
            assert!(known.of(mesh.id()).is_none(), "{map} beside {reliefs:?}");
        }
    }

    #[test]
    fn meshes_laid_out_alike_share_their_corners() {
        let mut app = streaming_app();
        let usage = RenderAssetUsages::default();
        let plain = [patch(0.0), patch(40.0)].map(|triangle| mesh_of(&[triangle], usage));
        let coloured = plain[0]
            .clone()
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1.0_f32; 4]; 3]);
        let server = app.world().resource::<AssetServer>().clone();
        let mut known = app.world_mut().resource_mut::<KnownMeshes>();

        let [first, second, coloured] = [&plain[0], &plain[1], &coloured]
            .map(|mesh| known.look_at(mesh, &server).expect("a mesh").corners.id());

        assert_eq!(first, second);
        assert_ne!(first, coloured);
    }

    /// The same sequence of numbers on every run.
    struct Sequence(u64);

    impl Sequence {
        /// A number from 0 to 1.
        fn unit(&mut self) -> f32 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 40) as f32 / (1_u64 << 24) as f32
        }

        /// A point at most `reach` from the middle along each axis.
        fn point(&mut self, reach: f32) -> Vec3 {
            (Vec3::new(self.unit(), self.unit(), self.unit()) - 0.5) * 2.0 * reach
        }
    }

    fn cells_of(triangles: &[[Vec3; 3]]) -> Cells {
        Cells::of(&mesh_of(triangles, RenderAssetUsages::default())).expect("cells")
    }

    fn sorted(cells: &Cells) -> Vec<[i32; 3]> {
        let mut found: Vec<_> = cells.0.iter().map(|cell| cell.to_array()).collect();
        found.sort_unstable();
        found
    }

    #[test]
    fn the_nearest_cell_matches_measuring_every_box_in_metres() {
        let mut random = Sequence(37);
        let cells = cells_of(&[
            patch(0.0),
            patch(300.0),
            [Vec3::NEG_ONE * 90., Vec3::X, Vec3::Y],
        ]);
        for point in (0..256)
            .map(|_| random.point(500.))
            .chain([Vec3::ZERO, Vec3::splat(CELL_M)])
        {
            let metres = cells
                .0
                .iter()
                .map(|cell| {
                    let low = cell.as_vec3() * CELL_M;
                    distance_to_box(point, low, low + CELL_M)
                })
                .fold(f32::INFINITY, f32::min);
            assert_eq!(cells.distance_to(point).to_bits(), metres.to_bits());
        }
    }

    #[test]
    fn the_cells_of_random_triangles_hold_every_sampled_point_of_them() {
        let mut random = Sequence(7);
        for _ in 0..400 {
            let triangle @ [a, b, c] = [0; 3].map(|_| random.point(100.0));
            let cells = cells_of(&[triangle]);

            for corner in triangle {
                assert!(cells.hold(corner), "{corner} of {triangle:?}");
            }
            for _ in 0..100 {
                let (mut along_b, mut along_c) = (random.unit(), random.unit());
                if along_b + along_c > 1.0 {
                    (along_b, along_c) = (1.0 - along_b, 1.0 - along_c);
                }
                let point = a + (b - a) * along_b + (c - a) * along_c;
                assert!(cells.hold(point), "{point} of {triangle:?}");
            }
        }
    }

    #[test]
    fn a_long_slanted_triangle_takes_only_the_cells_along_it() {
        let thin = [
            Vec3::ZERO,
            Vec3::new(400.0, 400.0, 400.0),
            Vec3::new(400.5, 400.0, 400.0),
        ];

        // Its box holds more than 100 000 cells.
        let count = cells_of(&[thin]).count();

        assert!(count < 1_000, "{count}");
    }

    #[test]
    fn indexed_triangles_have_the_cells_of_the_same_ones_written_out() {
        let written_out = cells_of(&[patch(0.0), patch(40.0)]);
        let turned_round = mesh_of(&[patch(40.0), patch(0.0)], RenderAssetUsages::default())
            .with_inserted_indices(Indices::U32(vec![3, 4, 5, 0, 1, 2]));

        let indexed = Cells::of(&turned_round).expect("cells");

        assert_eq!(sorted(&indexed), sorted(&written_out));
    }

    #[test]
    fn a_mesh_that_cannot_be_read_as_triangles_has_no_cells() {
        let usage = RenderAssetUsages::default();
        let lines = Mesh::new(PrimitiveTopology::LineList, usage);
        let empty = Mesh::new(PrimitiveTopology::TriangleList, usage);
        let torn = mesh_of(&[patch(0.0)], usage).with_inserted_indices(Indices::U16(vec![0, 1, 9]));
        let endless = mesh_of(&[patch(f32::INFINITY)], usage);

        assert!(matches!(
            Cells::of(&lines),
            Err(UnknownMesh::NotATriangleList(PrimitiveTopology::LineList))
        ));
        assert!(matches!(Cells::of(&empty), Err(UnknownMesh::Unreadable(_))));
        assert!(matches!(
            Cells::of(&torn),
            Err(UnknownMesh::NoSuchCorner(9))
        ));
        assert!(matches!(
            Cells::of(&endless),
            Err(UnknownMesh::PositionOutOfReach(_))
        ));
    }

    /// The events that meshes wrote.
    #[derive(Resource, Default)]
    struct MeshEvents(Vec<AssetEvent<Mesh>>);

    fn record(mut events: MessageReader<AssetEvent<Mesh>>, mut seen: ResMut<MeshEvents>) {
        seen.0.extend(events.read().copied());
    }

    /// A headless app with a mesh whose cells are made.
    fn app_with_cells() -> (App, Handle<Mesh>) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_resource::<MeshEvents>()
            .add_systems(Last, record);
        add(&mut app);
        let data = mesh_of(&[patch(0.0)], RenderAssetUsages::default());
        let server = app.world().resource::<AssetServer>().clone();
        let mesh = server.add(data.clone());
        let mut known = app.world_mut().resource_mut::<KnownMeshes>();
        known.note(mesh.id(), &data, &server);
        (app, mesh)
    }

    fn has_cells(app: &App, mesh: AssetId<Mesh>) -> bool {
        app.world().resource::<KnownMeshes>().of(mesh).is_some()
    }

    fn wrote(app: &App, event: AssetEvent<Mesh>) -> bool {
        app.world().resource::<MeshEvents>().0.contains(&event)
    }

    #[test]
    fn dropping_an_unrelated_mesh_leaves_the_stone_sample_current() {
        let (mut app, _stone) = app_with_cells();
        let other = app
            .world_mut()
            .resource_mut::<Assets<Mesh>>()
            .add(mesh_of(&[patch(80.)], RenderAssetUsages::default()));
        let id = other.id();
        app.update();
        let before = app.world().resource_ref::<KnownMeshes>().last_changed();
        drop(other);
        app.update();
        app.update();
        assert!(wrote(&app, AssetEvent::Unused { id }));
        assert_eq!(
            app.world().resource_ref::<KnownMeshes>().last_changed(),
            before
        );
    }

    #[test]
    fn cells_stay_while_a_mesh_goes_to_the_card_and_go_with_its_last_handle() {
        let (mut app, mesh) = app_with_cells();
        let id = mesh.id();
        app.update();

        // What the stream and then the renderer do with a mesh that leaves the main world.
        let mut meshes = app.world_mut().resource_mut::<Assets<Mesh>>();
        meshes.get_mut(id).expect("the mesh").asset_usage = RenderAssetUsages::RENDER_WORLD;
        let data = meshes.get_mut_untracked(id).expect("the mesh");
        data.take_gpu_data().expect("its data");
        app.update();
        app.update();

        assert!(wrote(&app, AssetEvent::Modified { id }));
        assert!(!wrote(&app, AssetEvent::Removed { id }));
        assert!(!wrote(&app, AssetEvent::Unused { id }));
        assert!(has_cells(&app, id));

        drop(mesh);
        app.update();
        app.update();

        assert!(wrote(&app, AssetEvent::Unused { id }));
        assert!(!has_cells(&app, id));
    }

    #[test]
    fn what_the_cells_cost_is_told_once() {
        let scratch = Scratch::new("city-joints-cells-told");
        let (mut app, _mesh) = app_with_cells();
        log_on_this_thread(&mut app);

        let log = logged_by(&scratch, || (0..3).for_each(|_| app.update()));

        let told = "City joints: cells of 1 meshes";
        assert_eq!(log.matches(told).count(), 1, "{log}");
    }
}
