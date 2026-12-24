//! Which stone is near the camera, and what it wears for that.
//!
//! - **Cells.** The cells of 8 m in which a mesh has triangles, made once from its data
//!   ([`Cells`]). A mesh of the city is one piece, however far it reaches, so its box is no
//!   measure of how near its stone is.
//! - **Reach.** A mesh with two materials ([`NearAndFar`]) wears the near one while a camera is
//!   near one of its cells ([`Band`]).
//! - **Warm-up.** Bevy leaves a mesh out while its pipeline is built. So every such mesh wears the
//!   near material first, until the pipelines are quiet, and only then the one of its reach. Home's
//!   cover waits until the pipelines of those are built too ([`Phase`]).

use std::{collections::BTreeMap, fmt, time::Duration};

use bevy::{
    asset::AssetEventSystems,
    camera::primitives::Aabb,
    ecs::system::SystemParam,
    gltf::{Gltf, GltfMaterial, GltfMesh, GltfPrimitive},
    log::warn_once,
    mesh::{MeshAccessError, PrimitiveTopology},
    platform::{collections::HashSet, time::Instant},
    prelude::*,
    transform::TransformSystems,
};
use gt_gpu::{PipelineBacklog, WarmUp, WarmUpRules};
use gt_settings::Settings;

use super::{
    Arrivals, Look, QUIET_STEP_S, ShaderState, StoneMaterial, StoneUnavailable, joints,
    swap_in_stone,
};
use crate::home::art::city::{self, NewCity, StrandedPipelines};

/// The side of a cell, in metres.
const CELL_M: f32 = 8.0;
/// How long the pipelines stay quiet before they count as built, and the longest that is waited for.
const WARM_UP: WarmUpRules = WarmUpRules {
    settle_s: 0.2,
    max_s: 12.0,
};
/// The frames after a change of materials whose count of pipelines may still be from before it: the
/// render world draws a frame behind and publishes its count at the end.
const FRAMES_UNTIL_COUNTED: u8 = 3;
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

impl fmt::Display for CellsError {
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

    /// How far `point`, in the mesh's space, is from the nearest cell: 0 inside one.
    fn distance_to(&self, point: Vec3) -> f32 {
        self.0
            .iter()
            .map(|cell| {
                let low = cell.as_vec3() * CELL_M;
                distance_to_box(point, low, low + CELL_M)
            })
            .fold(f32::INFINITY, f32::min)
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

fn distance_to_box(point: Vec3, low: Vec3, high: Vec3) -> f32 {
    point.distance(point.clamp(low, high))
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

/// Drops the cells of a mesh that nothing holds any more. `Removed` is not asked: only `Unused`
/// says that no handle is left, and a mesh handed to the card writes neither.
fn forget_unused(mut gone: MessageReader<AssetEvent<Mesh>>, mut cells: ResMut<MeshCells>) {
    for event in gone.read() {
        if let &AssetEvent::Unused { id } = event {
            cells.by_mesh.remove(&id);
        }
    }
}

fn report_cells(cells: Res<MeshCells>, mut has_told: Local<bool>) {
    if *has_told || cells.by_mesh.is_empty() {
        return;
    }
    *has_told = true;
    let count: usize = cells.by_mesh.values().map(Cells::count).sum();
    info!(
        "City joints: cells of {} meshes, {count} cells, made in {:.1} ms",
        cells.by_mesh.len(),
        cells.spent.as_secs_f64() * 1000.0
    );
}

/// Adds the making of the cells. An app without glTF models makes none.
pub(super) fn add_cells(app: &mut App) {
    app.init_resource::<MeshCells>()
        .add_systems(
            Update,
            (
                forget_unused.run_if(resource_exists::<Messages<AssetEvent<Mesh>>>),
                make_cells.before(gt_stream::StreamSystems).run_if(
                    resource_exists::<Assets<Gltf>>
                        .and_then(resource_exists::<Assets<GltfMesh>>)
                        .and_then(resource_exists::<Assets<GltfMaterial>>)
                        .and_then(resource_exists::<Assets<Mesh>>),
                ),
            ),
        )
        .add_systems(PostUpdate, report_cells.run_if(city::drawn));
}

// ---- The reach -------------------------------------------------------------------------------

/// Whether a mesh is near a camera.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reach {
    Near,
    Far,
}

/// Near at `near_m` or less, far from `far_m` on, and in between as before, so that a camera that
/// hovers at one distance changes nothing back and forth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Band {
    pub(super) near_m: f32,
    pub(super) far_m: f32,
}

impl Band {
    pub(super) fn reach(self, distance_m: f32, before: Reach) -> Reach {
        if distance_m <= self.near_m {
            Reach::Near
        } else if distance_m >= self.far_m {
            Reach::Far
        } else {
            before
        }
    }
}

/// Where a mesh stands and what is known of its shape.
struct Shape<'a> {
    placed: &'a GlobalTransform,
    bounds: Option<&'a Aabb>,
    cells: Option<&'a Cells>,
}

impl Shape<'_> {
    /// How far `eye` is from the mesh, and never more than from its nearest triangle, as its box
    /// and its cells each hold all of it. From `enough_m` on the box alone says so. `None` where
    /// neither is known.
    fn distance_m(&self, eye: Vec3, enough_m: f32) -> Option<f32> {
        let scale = self.placed.scale().abs().min_element();
        if !scale.is_normal() {
            warn_once!("City joints: a mesh has no usable scale ({scale}), its joints stay deep");
            return None;
        }
        let point = self.placed.affine().inverse().transform_point3(eye);
        let to_box = self
            .bounds
            .map(|bounds| distance_to_box(point, bounds.min().into(), bounds.max().into()) * scale);
        if to_box.is_some_and(|metres| metres >= enough_m) {
            return to_box;
        }
        let to_cells = self.cells.map(|cells| cells.distance_to(point) * scale);
        to_box.into_iter().chain(to_cells).reduce(f32::max)
    }

    fn tell_what_is_unknown(&self) {
        match (self.cells, self.bounds) {
            (Some(_), _) => {}
            (None, Some(_)) => {
                warn_once!("City joints: a mesh has no cells, it is measured by its box");
            }
            (None, None) => {
                warn_once!("City joints: a mesh has neither cells nor box, its joints stay deep");
            }
        }
    }
}

/// The two materials of a mesh whose source has two.
#[derive(Component, Clone, Debug)]
pub(super) struct NearAndFar {
    pub(super) near: Handle<StoneMaterial>,
    pub(super) far: Handle<StoneMaterial>,
}

impl NearAndFar {
    fn of(&self, reach: Reach) -> &Handle<StoneMaterial> {
        match reach {
            Reach::Near => &self.near,
            Reach::Far => &self.far,
        }
    }

    fn reach_of(&self, worn: &Handle<StoneMaterial>) -> Reach {
        if *worn == self.near {
            Reach::Near
        } else {
            Reach::Far
        }
    }
}

// ---- The warm-up -----------------------------------------------------------------------------

/// What the meshes with two materials wear.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Phase {
    /// Nothing is warmed: the joints are not drawn, or no mesh of a drawn city has two materials.
    #[default]
    Cold,
    /// Every mesh wears its near material, until the pipelines of those are built.
    Warming(Building),
    /// Each mesh wears the material of its reach, and the pipelines of the far ones are built.
    Settling(Building),
    /// Each mesh wears the material of its reach.
    Following,
}

/// The wait for the pipelines of the materials that the meshes have just taken.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Building {
    warm_up: WarmUp,
    uncounted_frames: u8,
}

impl Default for Building {
    fn default() -> Self {
        Self {
            warm_up: WarmUp::default(),
            uncounted_frames: FRAMES_UNTIL_COUNTED,
        }
    }
}

/// Whether Home's cover still has to wait for the pipelines of the near or the far materials.
pub(super) fn is_warming(world: &World) -> bool {
    matches!(
        world.get_resource::<Phase>(),
        Some(Phase::Warming(_) | Phase::Settling(_))
    )
}

/// What a frame of the warm-up is judged by.
#[derive(SystemParam)]
struct Readings<'w> {
    shader: ShaderState<'w>,
    arrivals: Res<'w, Arrivals>,
    backlog: Option<Res<'w, PipelineBacklog>>,
    stranded: Option<Res<'w, StrandedPipelines>>,
    time: Res<'w, Time<Real>>,
}

impl Readings<'_> {
    fn is_busy(&self) -> bool {
        let waiting = self.backlog.as_deref().map_or(0, PipelineBacklog::pending);
        let stranded = self.stranded.as_deref().copied().unwrap_or_default();
        !self.arrivals.0.is_empty()
            || self.shader.not_loaded_yet()
            || stranded.still_compiling(waiting) > 0
    }

    /// One more frame of the wait: `None` once it is over.
    fn wait_on(&self, mut building: Building) -> Option<Building> {
        let is_busy = building.uncounted_frames > 0 || self.is_busy();
        building.uncounted_frames = building.uncounted_frames.saturating_sub(1);
        let quiet_s = self.time.delta_secs().min(QUIET_STEP_S);
        if !building.warm_up.step(quiet_s, is_busy, WARM_UP) {
            return Some(building);
        }
        if building.warm_up.settled() < WARM_UP.settle_s {
            warn!(
                "City joints: the pipelines were not quiet within {} s, they are waited for no \
                 longer",
                WARM_UP.max_s
            );
        }
        None
    }
}

fn advance_the_phase(
    look: Look,
    settings: Option<Res<Settings>>,
    city: Option<Res<NewCity>>,
    meshes: Query<(), With<NearAndFar>>,
    readings: Readings,
    mut phase: ResMut<Phase>,
) {
    let is_drawn = look.joints_are_drawn();
    // An Apply can change every pipeline, as another antialiasing does.
    if !is_drawn || settings.is_some_and(|settings| settings.is_changed()) {
        phase.set_if_neq(Phase::Cold);
    }
    let can_warm = is_drawn && !meshes.is_empty() && city::drawn(city);
    match *phase {
        Phase::Cold if can_warm => *phase = Phase::Warming(Building::default()),
        Phase::Warming(building) => {
            *phase = readings
                .wait_on(building)
                .map_or_else(|| Phase::Settling(Building::default()), Phase::Warming);
        }
        Phase::Settling(building) => {
            *phase = readings
                .wait_on(building)
                .map_or(Phase::Following, Phase::Settling);
        }
        Phase::Cold | Phase::Following => {}
    }
}

// ---- Wearing ---------------------------------------------------------------------------------

/// Where the active 3D cameras stood when the meshes were last measured.
#[derive(SystemParam)]
struct Eyes<'w, 's> {
    cameras: Query<'w, 's, (&'static Camera, &'static GlobalTransform), With<Camera3d>>,
    seen: Local<'s, Vec<Vec3>>,
}

impl Eyes<'_, '_> {
    /// Looks again, and says whether any eye came, went or moved.
    fn have_moved(&mut self) -> bool {
        let now: Vec<Vec3> = self
            .cameras
            .iter()
            .filter(|(camera, _)| camera.is_active)
            .map(|(_, placed)| placed.translation())
            .collect();
        let has_moved = *self.seen != now;
        if has_moved {
            *self.seen = now;
        }
        has_moved
    }

    /// The reach of a mesh from the nearest eye: none without an eye, and near where the mesh
    /// cannot be measured.
    fn reach_of(&self, shape: &Shape, before: Reach) -> Option<Reach> {
        if self.seen.is_empty() {
            return None;
        }
        shape.tell_what_is_unknown();
        let band = joints::DEEP_WITHIN;
        let nearest = self
            .seen
            .iter()
            .filter_map(|&eye| shape.distance_m(eye, band.far_m))
            .reduce(f32::min);
        Some(nearest.map_or(Reach::Near, |metres| band.reach(metres, before)))
    }
}

/// The meshes with two materials. A plain material that other code put on one wins.
type Wearers<'w, 's> = Query<
    'w,
    's,
    (
        &'static NearAndFar,
        &'static mut MeshMaterial3d<StoneMaterial>,
        &'static Mesh3d,
        &'static GlobalTransform,
        Option<&'static Aabb>,
    ),
    Without<MeshMaterial3d<StandardMaterial>>,
>;

/// A mesh that took stone, or whose place or shape changed.
type Restless = (
    With<NearAndFar>,
    Or<(
        Changed<NearAndFar>,
        Changed<GlobalTransform>,
        Changed<Aabb>,
        Changed<Mesh3d>,
    )>,
);

/// Gives each mesh with two materials the one that the phase and its reach ask for, and writes only
/// to those that change.
fn wear_by_nearness(
    phase: Res<Phase>,
    look: Look,
    cells: Res<MeshCells>,
    restless: Query<(), Restless>,
    mut eyes: Eyes,
    mut wearers: Wearers,
) {
    let have_moved = eyes.have_moved();
    if !(have_moved || phase.is_changed() || look.joints_switched() || !restless.is_empty()) {
        return;
    }
    let is_drawn = look.joints_are_drawn();
    // Until the pipelines are built each measure counts from far: the near material that a mesh
    // between the two reaches wore was only the warm-up's.
    let was_warmed = phase.is_changed();
    for (both, mut worn, mesh, placed, bounds) in &mut wearers {
        let before = both.reach_of(&worn.0);
        let wanted = match (is_drawn, *phase) {
            (false, _) => Some(Reach::Far),
            (true, Phase::Cold | Phase::Warming(_)) => Some(Reach::Near),
            (true, Phase::Settling(_) | Phase::Following) => {
                let shape = Shape {
                    placed,
                    bounds,
                    cells: cells.of(mesh.0.id()),
                };
                let counted_from = if was_warmed { Reach::Far } else { before };
                eyes.reach_of(&shape, counted_from)
            }
        };
        if let Some(reach) = wanted.filter(|&reach| reach != before) {
            worn.0 = both.of(reach).clone();
        }
    }
}

/// Adds what gives each mesh with two materials the one it is to wear, once its place is known and
/// before the change is told of.
pub(super) fn add_following(app: &mut App) {
    app.init_resource::<Phase>().add_systems(
        PostUpdate,
        (advance_the_phase, wear_by_nearness)
            .chain()
            .after(swap_in_stone)
            .after(TransformSystems::Propagate)
            .before(AssetEventSystems)
            .run_if(not(resource_exists::<StoneUnavailable>)),
    );
}

#[cfg(test)]
mod tests {
    use bevy::{
        asset::RenderAssetUsages, camera::primitives::MeshAabb, mesh::Indices,
        state::app::StatesPlugin, time::TimeUpdateStrategy,
    };
    use gt_settings::SetGameValue;
    use gt_stream::{StreamPlugin, StreamedModels};
    use gt_surface::SurfaceDetail;

    use super::super::joints::tests::{city_app, list_reliefs, wall};
    use super::super::tests::{
        log_on_this_thread, logged_by, plain_of, source, stone_of, switch, weathered,
    };
    use super::super::{ShaderReport, ShaderWatch, Stone, StoneKey, StoneUniform, border_pending};
    use super::*;
    use crate::tests::{Scratch, launch_app_with};

    const FLAGS: &str = "city://modules/maps/flags-colour.ktx2";
    const ROCK: &str = "city://modules/maps/basalt-colour.ktx2";
    const FRAME: Duration = Duration::from_millis(100);

    /// A flat triangle of 4 m with its corner at `x` on the x axis.
    fn patch(x: f32) -> [Vec3; 3] {
        [
            Vec3::new(x, 0.0, 0.0),
            Vec3::new(x + 4.0, 0.0, 0.0),
            Vec3::new(x, 0.0, 4.0),
        ]
    }

    fn mesh_of(triangles: &[[Vec3; 3]], usage: RenderAssetUsages) -> Mesh {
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
        add_cells(&mut app);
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

    /// A model of one primitive: `mesh` with the shared colour map at `map`.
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
        assert!(app.world().resource::<MeshCells>().of(mesh.id()).is_some());
    }

    #[test]
    fn only_a_mesh_of_a_family_with_a_sheet_gets_cells() {
        let mut app = streaming_app();

        let mesh = streamed_mesh(&mut app, ROCK);

        assert!(app.world().resource::<MeshCells>().of(mesh.id()).is_none());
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
            Err(CellsError::NotATriangleList(PrimitiveTopology::LineList))
        ));
        assert!(matches!(Cells::of(&empty), Err(CellsError::Unreadable(_))));
        assert!(matches!(Cells::of(&torn), Err(CellsError::NoSuchCorner(9))));
        assert!(matches!(
            Cells::of(&endless),
            Err(CellsError::PositionOutOfReach(_))
        ));
    }

    #[test]
    fn a_placed_mesh_is_measured_where_it_stands() {
        let cells = cells_of(&[patch(0.0)]);
        let placed = GlobalTransform::from(
            Transform::from_xyz(100.0, 0.0, 0.0).with_scale(Vec3::splat(2.0)),
        );
        let shape = Shape {
            placed: &placed,
            bounds: None,
            cells: Some(&cells),
        };

        // The cells of the patch begin 8 m before its corner, 16 m once it is doubled.
        let metres = shape.distance_m(Vec3::new(60.0, 1.0, 1.0), 25.0);

        let metres = metres.expect("it has cells");
        assert!((metres - 24.0).abs() < 0.001, "{metres}");
    }

    #[test]
    fn a_mesh_is_near_at_20_far_from_25_and_in_between_as_before() {
        use Reach::{Far, Near};

        let table = [
            (19.9, Far, Near),
            (20.0, Far, Near),
            (20.1, Far, Far),
            (22.0, Near, Near),
            (22.0, Far, Far),
            (24.9, Near, Near),
            (25.0, Near, Far),
        ];

        for (metres, before, after) in table {
            let reach = joints::DEEP_WITHIN.reach(metres, before);
            assert_eq!(reach, after, "{metres} m after {before:?}");
        }
    }

    /// The stone pieces and their meshes, the stone off.
    fn near_app() -> App {
        let mut app = city_app();
        app.init_asset::<Mesh>();
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        app
    }

    /// A piece of the flags whose mesh is `triangles`, its cells made.
    fn piece(app: &mut App, triangles: &[[Vec3; 3]]) -> Entity {
        let data = mesh_of(triangles, RenderAssetUsages::default());
        let cells = Cells::of(&data).expect("cells");
        let bounds = data.get_aabb().expect("positions");
        let mesh = app.world_mut().resource_mut::<Assets<Mesh>>().add(data);
        let mut made = app.world_mut().resource_mut::<MeshCells>();
        made.by_mesh.insert(mesh.id(), cells);
        let piece = wall(app, "flags");
        app.world_mut()
            .entity_mut(piece)
            .insert((Mesh3d(mesh), bounds));
        piece
    }

    /// A piece of the flags known by its box alone, around `middle`.
    fn boxed_piece(app: &mut App, middle: Vec3) -> Entity {
        let piece = wall(app, "flags");
        let bounds = Aabb::from_min_max(middle - 2.0, middle + 2.0);
        app.world_mut().entity_mut(piece).insert(bounds);
        piece
    }

    fn camera_at(app: &mut App, eye: Vec3) -> Entity {
        app.world_mut()
            .spawn((Camera3d::default(), GlobalTransform::from_translation(eye)))
            .id()
    }

    fn move_camera(app: &mut App, camera: Entity, eye: Vec3) {
        app.world_mut()
            .entity_mut(camera)
            .insert(GlobalTransform::from_translation(eye));
        app.update();
    }

    fn set_active(app: &mut App, camera: Entity, is_active: bool) {
        let mut camera = app.world_mut().get_mut::<Camera>(camera);
        camera.as_mut().expect("a camera").is_active = is_active;
        app.update();
    }

    fn phase(app: &App) -> Phase {
        *app.world().resource::<Phase>()
    }

    /// Runs frames until the warm-up is over.
    fn follow(app: &mut App) {
        for _ in 0..400 {
            app.update();
            if phase(app) == Phase::Following {
                return;
            }
        }
        panic!("the warm-up did not end: {:?}", phase(app));
    }

    /// The stone on, a piece of `triangles`, a camera at `eye` and the warm-up over.
    fn scene(triangles: &[[Vec3; 3]], eye: Vec3) -> (App, Entity, Entity) {
        let mut app = near_app();
        let piece = piece(&mut app, triangles);
        let camera = camera_at(&mut app, eye);
        switch(&mut app, SurfaceDetail::Procedural);
        follow(&mut app);
        (app, piece, camera)
    }

    fn is_deep(app: &App, mesh: Entity) -> bool {
        let key = StoneKey::from(&weathered(app, mesh).extension);
        key.joint_sheet.is_some()
    }

    fn set_joints(app: &mut App, joints: joints::DeepJoints) {
        app.insert_resource(joints);
        app.update();
    }

    #[test]
    fn a_long_floor_is_deep_by_its_near_corner_though_its_middle_is_far() {
        let [start, end] = [Vec3::ZERO, Vec3::new(400.0, 0.0, 10.0)];
        let floor = [
            [start, Vec3::new(400.0, 0.0, 0.0), end],
            [start, end, Vec3::new(0.0, 0.0, 10.0)],
        ];

        let (app, floor, _) = scene(&floor, Vec3::new(-10.0, 0.0, 0.0));

        assert!(is_deep(&app, floor));
    }

    #[test]
    fn a_floor_whose_box_is_near_but_whose_triangles_are_far_is_flat() {
        let ends = [patch(-54.0), patch(50.0)];

        let (app, floor, _) = scene(&ends, Vec3::new(0.0, 2.0, 2.0));

        assert!(!is_deep(&app, floor));
    }

    #[test]
    fn a_mesh_goes_deep_at_20_metres_and_flat_again_only_from_25() {
        // Its triangle begins at x = 10, so from (x, 2, 3) it is 10 - x metres away.
        let triangle = [
            Vec3::new(10.0, 2.0, 2.0),
            Vec3::new(12.0, 2.0, 2.0),
            Vec3::new(10.0, 2.0, 4.0),
        ];
        let from = |x: f32| Vec3::new(x, 2.0, 3.0);
        let (mut app, piece, camera) = scene(&[triangle], from(-20.0));
        assert!(!is_deep(&app, piece), "30 m");

        for (x, deep, why) in [
            (-12.0, false, "22 m on the way in"),
            (-9.0, true, "19 m"),
            (-12.0, true, "22 m on the way out"),
            (-16.0, false, "26 m"),
        ] {
            move_camera(&mut app, camera, from(x));

            assert_eq!(is_deep(&app, piece), deep, "{why}");
        }
    }

    #[test]
    fn far_off_no_mesh_has_deep_joints_and_near_only_those_in_reach() {
        let mut app = near_app();
        let pieces = [0.0, 100.0, 200.0].map(|x| piece(&mut app, &[patch(x)]));
        let camera = camera_at(&mut app, Vec3::new(-1000.0, 0.0, 0.0));
        switch(&mut app, SurfaceDetail::Procedural);
        follow(&mut app);
        assert_eq!(pieces.map(|piece| is_deep(&app, piece)), [false; 3]);

        move_camera(&mut app, camera, Vec3::new(101.0, 2.0, 1.0));

        assert_eq!(
            pieces.map(|piece| is_deep(&app, piece)),
            [false, true, false]
        );
    }

    /// The two materials of `piece`.
    fn materials_of(app: &App, piece: Entity) -> [&StoneMaterial; 2] {
        let both = app.world().get::<NearAndFar>(piece).expect("two materials");
        let made = app.world().resource::<Assets<StoneMaterial>>();
        [&both.near, &both.far].map(|handle| made.get(handle).expect("the material"))
    }

    #[test]
    fn the_far_material_is_the_one_made_with_the_row_off() {
        let mut app = near_app();
        let piece = piece(&mut app, &[patch(0.0)]);
        app.insert_resource(joints::DeepJoints::Off);
        switch(&mut app, SurfaceDetail::Procedural);

        let [made_off, far] = materials_of(&app, piece);
        assert_eq!(
            StoneKey::from(&far.extension),
            StoneKey::from(&made_off.extension)
        );
        assert_eq!(
            StoneUniform::from(&far.extension),
            StoneUniform::from(&made_off.extension)
        );
        assert_eq!(far.base.emissive_texture, None);
        assert_eq!(made_off.base.emissive_texture, None);
        assert_eq!(
            far.base.base_color_texture,
            made_off.base.base_color_texture
        );

        set_joints(&mut app, joints::DeepJoints::On);

        let [near, far] = materials_of(&app, piece);
        assert!(near.base.emissive_texture.is_some(), "the relief");
        assert_eq!(far.base.emissive_texture, None);
        assert_eq!(StoneKey::from(&far.extension).joint_sheet, None);
    }

    #[test]
    fn with_the_row_off_every_mesh_is_flat_and_nothing_warms() {
        let (mut app, piece, _) = scene(&[patch(0.0)], Vec3::new(1.0, 1.0, 1.0));
        assert!(is_deep(&app, piece));

        set_joints(&mut app, joints::DeepJoints::Off);

        assert!(!is_deep(&app, piece));
        assert_eq!(phase(&app), Phase::Cold);
        assert!(!border_pending(app.world()));

        set_joints(&mut app, joints::DeepJoints::On);
        assert!(matches!(phase(&app), Phase::Warming(_)));
        follow(&mut app);
        assert!(is_deep(&app, piece));
    }

    #[test]
    fn with_the_stone_off_a_mesh_has_one_plain_material_and_nothing_warms() {
        let (mut app, piece, _) = scene(&[patch(0.0)], Vec3::new(1.0, 1.0, 1.0));

        switch(&mut app, SurfaceDetail::Classic);

        assert!(plain_of(&app, piece).is_some());
        assert_eq!(stone_of(&app, piece), None);
        assert!(app.world().get::<NearAndFar>(piece).is_none());
        assert_eq!(phase(&app), Phase::Cold);
        assert!(!border_pending(app.world()));

        switch(&mut app, SurfaceDetail::Procedural);
        follow(&mut app);
        assert!(is_deep(&app, piece));
    }

    #[test]
    fn warming_wears_every_mesh_deep_and_begins_again_after_new_settings() {
        let scratch = Scratch::new("city-joints-warm-again");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        list_reliefs(&mut app, &["flags"]);
        let far_off = boxed_piece(&mut app, Vec3::splat(10_000.0));
        camera_at(&mut app, Vec3::ZERO);
        app.update();

        for round in ["at the start", "after an Apply"] {
            assert!(matches!(phase(&app), Phase::Warming(_)), "{round}");
            assert!(is_deep(&app, far_off), "{round}");
            follow(&mut app);
            assert!(!is_deep(&app, far_off), "{round}");

            app.world_mut().write_message(SetGameValue {
                key: "gfx_aa".to_owned(),
                value: "taa".to_owned(),
            });
            app.update();
        }
    }

    #[test]
    fn the_cover_waits_for_the_warm_up_and_no_longer() {
        let mut app = near_app();
        let piece = piece(&mut app, &[patch(0.0)]);
        assert!(!border_pending(app.world()), "the stone is off");

        switch(&mut app, SurfaceDetail::Procedural);

        assert!(border_pending(app.world()));
        assert!(is_deep(&app, piece));
        follow(&mut app);
        assert!(!border_pending(app.world()));
    }

    #[test]
    fn the_cover_waits_for_the_far_materials_pipelines_however_long_they_take() {
        let mut app = near_app();
        let backlog = PipelineBacklog::default();
        app.insert_resource(backlog.clone());
        let piece = piece(&mut app, &[patch(0.0)]);
        camera_at(&mut app, Vec3::new(500.0, 0.0, 0.0));
        switch(&mut app, SurfaceDetail::Procedural);
        while matches!(phase(&app), Phase::Warming(_)) {
            app.update();
        }
        assert!(!is_deep(&app, piece), "it has taken its far material");

        backlog.publish(1);
        // Far longer than the city's own quiet time.
        let long_wait = 5.0 * WarmUpRules::default().settle_s;
        let mut waited_s = 0.0;
        while waited_s < long_wait {
            waited_s += FRAME.as_secs_f32();
            app.update();
            assert!(border_pending(app.world()));
        }

        backlog.publish(0);
        follow(&mut app);
        assert!(!border_pending(app.world()));
    }

    #[test]
    fn the_cover_is_not_held_once_the_row_is_switched_off_in_the_warm_up() {
        let mut app = near_app();
        piece(&mut app, &[patch(0.0)]);
        switch(&mut app, SurfaceDetail::Procedural);
        assert!(border_pending(app.world()));

        set_joints(&mut app, joints::DeepJoints::Off);

        assert!(!border_pending(app.world()));
    }

    #[test]
    fn a_city_that_lists_no_relief_warms_nothing() {
        let mut app = near_app();
        list_reliefs(&mut app, &[]);
        let piece = piece(&mut app, &[patch(0.0)]);

        switch(&mut app, SurfaceDetail::Procedural);

        assert!(stone_of(&app, piece).is_some());
        assert_eq!(phase(&app), Phase::Cold);
        assert!(!border_pending(app.world()));
    }

    #[test]
    fn a_shader_given_up_on_in_the_warm_up_holds_the_cover_no_longer() {
        let mut app = near_app();
        let piece = piece(&mut app, &[patch(0.0)]);
        switch(&mut app, SurfaceDetail::Procedural);
        assert!(border_pending(app.world()));

        app.world()
            .resource::<ShaderWatch<Stone>>()
            .publish(ShaderReport::Failed("boom".into()));
        app.update();

        assert!(!border_pending(app.world()));
        assert!(plain_of(&app, piece).is_some());
        assert!(app.world().get::<NearAndFar>(piece).is_none());
    }

    #[test]
    fn pipelines_that_never_quieten_hold_the_cover_only_up_to_the_cap() {
        let scratch = Scratch::new("city-joints-warm-cap");
        let mut app = near_app();
        log_on_this_thread(&mut app);
        let backlog = PipelineBacklog::default();
        backlog.publish(1);
        app.insert_resource(backlog);
        piece(&mut app, &[patch(0.0)]);
        switch(&mut app, SurfaceDetail::Procedural);

        let log = logged_by(&scratch, || follow(&mut app));

        let told = log.matches("were not quiet within").count();
        assert_eq!(told, 2, "the near and the far materials' wait: {log}");
        assert!(!border_pending(app.world()));
    }

    #[test]
    fn a_despawned_mesh_is_let_go() {
        let (mut app, piece, camera) = scene(&[patch(0.0)], Vec3::new(1.0, 1.0, 1.0));

        app.world_mut().despawn(piece);
        move_camera(&mut app, camera, Vec3::new(500.0, 0.0, 0.0));

        assert_eq!(phase(&app), Phase::Following);
    }

    #[test]
    fn a_plain_material_that_other_code_puts_on_stays_wherever_the_camera_goes() {
        let (mut app, piece, camera) = scene(&[patch(0.0)], Vec3::new(1.0, 1.0, 1.0));
        let garden = source(&mut app, "modules/maps/garden-colour.ktx2");

        app.world_mut()
            .entity_mut(piece)
            .insert(MeshMaterial3d(garden.clone()));
        app.update();
        move_camera(&mut app, camera, Vec3::new(500.0, 0.0, 0.0));
        move_camera(&mut app, camera, Vec3::new(1.0, 1.0, 1.0));

        assert_eq!(plain_of(&app, piece), Some(garden.id()));
        assert_eq!(stone_of(&app, piece), None);
        assert!(app.world().get::<NearAndFar>(piece).is_none());
    }

    #[test]
    fn only_an_active_camera_counts() {
        let beside = Vec3::new(1.0, 1.0, 1.0);
        let away = Vec3::new(500.0, 0.0, 0.0);
        let (mut app, piece, far_camera) = scene(&[patch(0.0)], away);
        let near_camera = camera_at(&mut app, beside);
        set_active(&mut app, near_camera, false);
        assert!(!is_deep(&app, piece));

        set_active(&mut app, near_camera, true);
        assert!(is_deep(&app, piece), "the nearest of the two");

        set_active(&mut app, near_camera, false);
        assert!(!is_deep(&app, piece));

        set_active(&mut app, near_camera, true);
        set_active(&mut app, near_camera, false);
        set_active(&mut app, far_camera, false);
        move_camera(&mut app, far_camera, beside);
        assert!(!is_deep(&app, piece), "with no eye nothing changes");
    }

    #[test]
    fn a_mesh_without_cells_is_measured_by_its_box_and_without_that_stays_deep() {
        let mut app = near_app();
        let boxed = boxed_piece(&mut app, Vec3::splat(500.0));
        let unknown = wall(&mut app, "flags");
        camera_at(&mut app, Vec3::ZERO);
        switch(&mut app, SurfaceDetail::Procedural);
        follow(&mut app);

        assert!(!is_deep(&app, boxed));
        assert!(is_deep(&app, unknown));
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
        add_cells(&mut app);
        let data = mesh_of(&[patch(0.0)], RenderAssetUsages::default());
        let cells = Cells::of(&data).expect("cells");
        let mesh = app.world_mut().resource_mut::<Assets<Mesh>>().add(data);
        let mut made = app.world_mut().resource_mut::<MeshCells>();
        made.by_mesh.insert(mesh.id(), cells);
        (app, mesh)
    }

    fn has_cells(app: &App, mesh: AssetId<Mesh>) -> bool {
        app.world().resource::<MeshCells>().of(mesh).is_some()
    }

    fn wrote(app: &App, event: AssetEvent<Mesh>) -> bool {
        app.world().resource::<MeshEvents>().0.contains(&event)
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
