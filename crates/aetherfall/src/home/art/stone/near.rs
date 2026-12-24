//! Which stone is near the camera: the cells of 8 m in which a mesh has triangles, made once from
//! its data. A mesh of the city is one piece, however far it reaches, so its box is no measure of
//! how near its stone is.

use std::{collections::BTreeMap, time::Duration};

use bevy::{
    ecs::system::SystemParam,
    gltf::{Gltf, GltfMaterial, GltfMesh, GltfPrimitive},
    log::warn_once,
    mesh::{MeshAccessError, PrimitiveTopology},
    platform::{collections::HashSet, time::Instant},
    prelude::*,
};

use super::joints;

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

/// Why a mesh has no cells.
#[derive(Debug)]
pub(super) enum CellsError {
    NotATriangleList(PrimitiveTopology),
    Unreadable(MeshAccessError),
    PositionsAreNotThreeNumbers,
    NoSuchCorner(usize),
    PositionOutOfReach(Vec3),
}

impl std::fmt::Display for CellsError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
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
        }
    }
}

impl std::error::Error for CellsError {}

impl Cells {
    /// Every cell that a triangle of `mesh` touches, and maybe some beside them.
    pub(super) fn of(mesh: &Mesh) -> Result<Self, CellsError> {
        let topology = mesh.primitive_topology();
        if topology != PrimitiveTopology::TriangleList {
            return Err(CellsError::NotATriangleList(topology));
        }
        let positions = mesh
            .try_attribute(Mesh::ATTRIBUTE_POSITION)
            .map_err(CellsError::Unreadable)?
            .as_float3()
            .ok_or(CellsError::PositionsAreNotThreeNumbers)?;
        let corner = |number: usize| {
            let position = positions
                .get(number)
                .map(|&position| Vec3::from(position))
                .ok_or(CellsError::NoSuchCorner(number))?;
            within_reach(position)
        };
        let mut numbers = corner_numbers(mesh)?;
        let mut found = HashSet::new();
        while let (Some(a), Some(b), Some(c)) = (numbers.next(), numbers.next(), numbers.next()) {
            note_cells_of([corner(a)?, corner(b)?, corner(c)?], &mut found);
        }
        Ok(Self(found.into_iter().collect()))
    }

    fn count(&self) -> usize {
        self.0.len()
    }

    #[cfg(test)]
    fn hold(&self, point: Vec3) -> bool {
        self.0.contains(&cell_of(point))
    }
}

/// The corners of the mesh's triangles, three after three.
fn corner_numbers(mesh: &Mesh) -> Result<Box<dyn Iterator<Item = usize> + '_>, CellsError> {
    let indices = mesh.try_indices_option().map_err(CellsError::Unreadable)?;
    Ok(match indices {
        Some(indices) => Box::new(indices.iter()),
        None => Box::new(0..mesh.count_vertices()),
    })
}

fn within_reach(position: Vec3) -> Result<Vec3, CellsError> {
    if position.is_finite() && position.abs().max_element() <= FARTHEST_M {
        Ok(position)
    } else {
        Err(CellsError::PositionOutOfReach(position))
    }
}

fn cell_of(point: Vec3) -> IVec3 {
    (point / CELL_M).floor().as_ivec3()
}

/// Takes every cell of the triangle's box, halving the triangle until each box spans at most two
/// cells along each axis: the box of a long slanted triangle holds far more cells than it touches.
fn note_cells_of(triangle: [Vec3; 3], found: &mut HashSet<IVec3>) {
    let mut pieces = Vec::new();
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

/// The cells of the city's meshes whose joints can be drawn deep.
#[derive(Resource, Default)]
pub(super) struct MeshCells {
    by_mesh: BTreeMap<AssetId<Mesh>, Cells>,
    /// What making them has cost so far.
    spent: Duration,
}

impl MeshCells {
    pub(super) fn of(&self, mesh: AssetId<Mesh>) -> Option<&Cells> {
        self.by_mesh.get(&mesh)
    }

    fn note(&mut self, id: AssetId<Mesh>, mesh: &Mesh) {
        match Cells::of(mesh) {
            Ok(cells) => {
                self.by_mesh.insert(id, cells);
            }
            Err(error) => {
                warn_once!("City joints: no cells for a mesh, its box is its measure: {error}");
            }
        }
    }
}

/// The assets of a loaded model that say which of its meshes need cells.
#[derive(SystemParam)]
struct Models<'w> {
    gltfs: Res<'w, Assets<Gltf>>,
    gltf_meshes: Res<'w, Assets<GltfMesh>>,
    materials: Res<'w, Assets<GltfMaterial>>,
    meshes: Res<'w, Assets<Mesh>>,
}

impl Models<'_> {
    /// The meshes of `gltf` whose joints can be drawn deep.
    fn jointed_meshes(&self, gltf: &Gltf) -> impl Iterator<Item = AssetId<Mesh>> {
        gltf.meshes
            .iter()
            .filter_map(|mesh| self.gltf_meshes.get(mesh))
            .flat_map(|mesh| &mesh.primitives)
            .filter(|primitive| self.wears_a_sheet(primitive))
            .map(|primitive| primitive.mesh.id())
    }

    fn wears_a_sheet(&self, primitive: &GltfPrimitive) -> bool {
        primitive
            .material
            .as_ref()
            .and_then(|material| self.materials.get(material))
            .and_then(|material| material.base_color_texture.as_ref())
            .and_then(Handle::path)
            .is_some_and(joints::has_a_sheet)
    }
}

/// Makes the cells of each model as it finishes loading. A mesh may leave the main world later in
/// the same frame, so this runs before `gt_stream`, on the message that `gt_stream` measures by.
fn make_cells(
    mut loads: MessageReader<AssetEvent<Gltf>>,
    models: Models,
    mut cells: ResMut<MeshCells>,
) {
    for event in loads.read() {
        let &AssetEvent::LoadedWithDependencies { id } = event else {
            continue;
        };
        let Some(gltf) = models.gltfs.get(id) else {
            continue;
        };
        let started = Instant::now();
        for mesh in models.jointed_meshes(gltf) {
            if let Some(data) = models.meshes.get(mesh) {
                cells.note(mesh, data);
            }
        }
        cells.spent += started.elapsed();
    }
}

/// Adds the making of the cells. An app without glTF models makes none.
pub(super) fn add(app: &mut App) {
    app.init_resource::<MeshCells>().add_systems(
        Update,
        make_cells.before(gt_stream::StreamSystems).run_if(
            resource_exists::<Assets<Gltf>>
                .and_then(resource_exists::<Assets<GltfMesh>>)
                .and_then(resource_exists::<Assets<GltfMaterial>>)
                .and_then(resource_exists::<Assets<Mesh>>),
        ),
    );
}

#[cfg(test)]
mod tests {
    use bevy::{asset::RenderAssetUsages, state::app::StatesPlugin};
    use gt_stream::{StreamPlugin, StreamedModels};

    use super::*;

    const FLAGS: &str = "city://modules/maps/flags-colour.ktx2";

    #[derive(States, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    struct Streaming;

    /// `gt_stream`'s own systems and the making of the cells, in a headless app.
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

    fn triangle_mesh(usage: RenderAssetUsages) -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, usage).with_inserted_attribute(
            Mesh::ATTRIBUTE_POSITION,
            vec![[0.0_f32, 0.0, 0.0], [4.0, 0.0, 0.0], [0.0, 0.0, 4.0]],
        )
    }

    /// A model of one primitive: `mesh` with the shared maps of the flags.
    fn model_of(app: &mut App, mesh: Handle<Mesh>) -> Gltf {
        let colour = app.world().resource::<AssetServer>().load(FLAGS);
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
            materials: vec![material],
            named_materials: default(),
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

    #[test]
    fn the_cells_are_made_in_the_frame_in_which_the_stream_releases_the_mesh() {
        let mut app = streaming_app();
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
        let mesh = app
            .world_mut()
            .resource_mut::<Assets<Mesh>>()
            .add(triangle_mesh(RenderAssetUsages::MAIN_WORLD));
        let gltf = model_of(&mut app, mesh.clone());
        app.world_mut()
            .resource_mut::<Assets<Gltf>>()
            .insert(loading.id(), gltf)
            .expect("a loading handle");
        app.world_mut()
            .write_message(AssetEvent::<Gltf>::LoadedWithDependencies { id: loading.id() });

        app.update();

        let data = app.world().resource::<Assets<Mesh>>().get(&mesh);
        let data = data.expect("the asset stays");
        assert_eq!(data.asset_usage, RenderAssetUsages::RENDER_WORLD);
        assert!(data.try_attributes().is_err(), "its data has left");
        assert!(app.world().resource::<MeshCells>().of(mesh.id()).is_some());
    }
}
