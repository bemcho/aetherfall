//! What the Home camera's line of sight meets from close up: the city's solid geometry as it is
//! drawn.
//!
//! Bevy's mesh ray casting cannot see the city, whose meshes `gt_stream` hands to the graphics card
//! and drops from the main world. `gt_collision` holds pillars and solids on the ground plane and
//! `gt_camera` a floor; neither tries a line against drawn walls. So the solid triangles are read,
//! on a task, from the very files the standing parts were loaded from, the first time the camera
//! comes near enough to need them, and kept in a grid over the ground.

use std::{collections::BTreeMap, fmt, time::Instant};

use bevy::{
    asset::AssetPath,
    math::Affine3A,
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, block_on, poll_once},
};
use gt_camera::OrbitCamera;
use gt_settings::ReduceMotion;
use serde::Deserialize;

use super::city_ready;
use crate::AppState;

/// The camera coming this near its focus has the walls read, before it needs them at 40 m.
const READ_WITHIN_M: f32 = 60.0;
/// How fast walls just read take over from the roof boxes, per second.
const TAKE_OVER_RATE: f32 = 3.0;
/// The side of a cell over the ground, by which triangles are found.
const CELL_M: f32 = 2.0;
/// No face of the city stands higher than this over another.
const HIGHEST_M: f32 = 500.0;
/// More cells than this would mean a broken file, not a city.
const MOST_CELLS: usize = 4_000_000;
/// How far the eye stays from a face it would otherwise look through.
const MARGIN_M: f32 = 0.5;
/// The eye comes no nearer than this to where its line of sight starts, unless a face stands closer
/// still.
const NEAREST_M: f32 = 1.0;
/// A face crossed more on the slant than this holds the eye no further back.
const LEAST_SQUARENESS: f32 = 0.1;
/// A line is logged when it takes this much longer than the worst before it.
const WORSE_BY: f32 = 1.25;
/// Words in the names of materials a view passes through, whatever their family.
const SEE_THROUGH: [&str; 4] = ["glass", "water", "spray", "steam"];
/// Plants by the last part of a material's name, as the release names them.
const PLANTS: &[&str] = &[
    "Bark",
    "Bloom",
    "Bog moss",
    "Citron",
    "Crown",
    "Cushion",
    "Cypress",
    "Dogrose",
    "Elder",
    "Evergreen",
    "Foliage",
    "Garden",
    "Grove",
    "Heather",
    "Lilac",
    "Moss",
    "Myrtle",
    "Olive",
    "Pincushion",
    "Root",
    "Sage",
    "Sedge",
    "Shrub",
    "Sorrel",
    "Spleenwort",
    "Vetch",
    "Vine",
    "Wisteria",
    "Wormwood",
];

/// The city's walls as far as the Home camera knows them.
#[derive(Resource, Default)]
pub(crate) struct Sightline {
    walls: WallsState,
    in_force: f32,
    worst_ms: f32,
}

#[derive(Default)]
enum WallsState {
    #[default]
    Unread,
    Reading {
        task: Task<Result<Walls, SightError>>,
        started: Instant,
    },
    Standing(Walls),
    /// The roof boxes keep holding the eye.
    Unreadable,
}

impl Sightline {
    /// How much the walls count: 0 until they are read, then rising to 1.
    pub(crate) fn in_force(&self) -> f32 {
        self.in_force
    }

    /// How much of the way from `from` to `eye` the eye may stand at, 1 being the whole way.
    pub(crate) fn clear_share(&mut self, from: Vec3, eye: Vec3) -> f32 {
        let WallsState::Standing(walls) = &self.walls else {
            return 1.0;
        };
        let started = Instant::now();
        let share = walls.clear_share(from, eye);
        let spent_ms = started.elapsed().as_secs_f32() * 1_000.0;
        if spent_ms > self.worst_ms * WORSE_BY {
            self.worst_ms = spent_ms;
            info!("Home camera sight: worst line so far {spent_ms:.3} ms, eye at {eye}");
        }
        share
    }

    /// The height of the highest face over `at`, none where the sky is open or the walls are not
    /// read.
    pub(crate) fn top_above(&self, at: Vec3) -> Option<f32> {
        match &self.walls {
            WallsState::Standing(walls) => walls.top_above(at),
            _ => None,
        }
    }

    /// Walls already in force: boxes from their low to their high corner.
    #[cfg(test)]
    pub(crate) fn of_boxes(boxes: &[([f32; 3], [f32; 3])]) -> Self {
        let corners = boxes
            .iter()
            .flat_map(|&(low, high)| box_corners(Vec3::from(low), Vec3::from(high)))
            .collect();
        Self {
            walls: WallsState::Standing(Walls::new(corners).expect("test boxes make walls")),
            in_force: 1.0,
            worst_ms: 0.0,
        }
    }
}

#[cfg(test)]
fn box_corners(low: Vec3, high: Vec3) -> Vec<[Vec3; 3]> {
    let middle = (low + high) / 2.0;
    Mesh::from(Cuboid::from_size(high - low))
        .triangles()
        .expect("a cuboid has triangles")
        .map(|triangle| triangle.vertices.map(|corner| corner + middle))
        .collect()
}

/// Why the city's walls could not be read.
#[derive(Debug)]
enum SightError {
    Unreadable { file: String, reason: String },
    Malformed { file: String },
    TooWide,
}

impl fmt::Display for SightError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable { file, reason } => write!(out, "{file}: {reason}"),
            Self::Malformed { file } => write!(out, "{file} is not a GLB the camera can read"),
            Self::TooWide => write!(out, "the city's parts stand too far apart"),
        }
    }
}

/// The solid triangles of the city, in the world, by the ground cells they cover: cell `n` holds
/// `by_cell[starts[n]..starts[n + 1]]`.
struct Walls {
    corners: Vec<[Vec3; 3]>,
    first_cell: IVec2,
    cells: IVec2,
    starts: Vec<u32>,
    by_cell: Vec<u32>,
}

/// A face a segment crosses: how far along it, from 0 to 1, and how squarely, from 0 to 1.
#[derive(Clone, Copy)]
struct Crossing {
    share: f32,
    squareness: f32,
}

impl Walls {
    fn new(mut corners: Vec<[Vec3; 3]>) -> Result<Self, SightError> {
        corners.shrink_to_fit();
        let (low, high) = corners
            .iter()
            .flatten()
            .fold((Vec3::MAX, Vec3::MIN), |(low, high), &corner| {
                (low.min(corner), high.max(corner))
            });
        let (first_cell, cells) = if corners.is_empty() {
            (IVec2::ZERO, IVec2::ZERO)
        } else {
            (cell_of(low), cell_of(high) - cell_of(low) + IVec2::ONE)
        };
        let count = (cells.x as usize).saturating_mul(cells.y as usize);
        if count > MOST_CELLS {
            return Err(SightError::TooWide);
        }
        let mut walls = Self {
            corners,
            first_cell,
            cells,
            starts: vec![0; count + 1],
            by_cell: Vec::new(),
        };
        walls.sort_into_cells();
        Ok(walls)
    }

    /// Counts each cell's triangles, then lays their numbers out cell by cell.
    fn sort_into_cells(&mut self) {
        let mut starts = std::mem::take(&mut self.starts);
        for triangle in &self.corners {
            for cell in self.covered_by(triangle) {
                starts[cell + 1] += 1;
            }
        }
        for cell in 1..starts.len() {
            starts[cell] += starts[cell - 1];
        }
        let mut next = starts.clone();
        let mut by_cell = vec![0; starts.last().map_or(0, |&total| total as usize)];
        for (number, triangle) in (0..).zip(&self.corners) {
            for cell in self.covered_by(triangle) {
                by_cell[next[cell] as usize] = number;
                next[cell] += 1;
            }
        }
        self.starts = starts;
        self.by_cell = by_cell;
    }

    /// The cells under the triangle's bounds.
    fn covered_by(&self, &[a, b, c]: &[Vec3; 3]) -> impl Iterator<Item = usize> + use<> {
        let first = cell_of(a.min(b).min(c)) - self.first_cell;
        let last = cell_of(a.max(b).max(c)) - self.first_cell;
        let width = self.cells.x;
        (first.y..=last.y)
            .flat_map(move |z| (first.x..=last.x).map(move |x| (z * width + x) as usize))
    }

    fn in_cell(&self, cell: IVec2) -> &[u32] {
        let at = cell - self.first_cell;
        if at.cmplt(IVec2::ZERO).any() || at.cmpge(self.cells).any() {
            return &[];
        }
        let number = (at.y * self.cells.x + at.x) as usize;
        &self.by_cell[self.starts[number] as usize..self.starts[number + 1] as usize]
    }

    fn first_crossing(&self, from: Vec3, to: Vec3) -> Option<Crossing> {
        cells_crossed(in_cells(from), in_cells(to))
            .flat_map(|cell| self.in_cell(cell))
            .filter_map(|&number| crossing(from, to - from, self.corners[number as usize]))
            .min_by(|a, b| a.share.total_cmp(&b.share))
    }

    fn top_above(&self, at: Vec3) -> Option<f32> {
        let up = Vec3::Y * HIGHEST_M;
        self.in_cell(cell_of(at))
            .iter()
            .filter_map(|&number| crossing(at, up, self.corners[number as usize]))
            .map(|face| at.y + face.share * HIGHEST_M)
            .max_by(f32::total_cmp)
    }

    /// In front of the first face crossed, or passing just behind the eye, and `MARGIN_M` from it.
    fn clear_share(&self, from: Vec3, eye: Vec3) -> f32 {
        let reach_m = from.distance(eye);
        if reach_m <= NEAREST_M {
            return 1.0;
        }
        let beyond = from.lerp(eye, (reach_m + MARGIN_M) / reach_m);
        self.first_crossing(from, beyond).map_or(1.0, |face| {
            let back_off_m = MARGIN_M / face.squareness.max(LEAST_SQUARENESS);
            let face_m = face.share * (reach_m + MARGIN_M);
            let nearest_m = NEAREST_M.min(face_m / 2.0);
            (face_m - back_off_m).clamp(nearest_m, reach_m) / reach_m
        })
    }
}

fn in_cells(at: Vec3) -> Vec2 {
    Vec2::new(at.x, at.z) / CELL_M
}

fn cell_of(at: Vec3) -> IVec2 {
    in_cells(at).floor().as_ivec2()
}

/// The cells the segment from `start` to `end`, both measured in cells, passes over, in order.
fn cells_crossed(start: Vec2, end: Vec2) -> impl Iterator<Item = IVec2> {
    let mut cell = start.floor().as_ivec2();
    let mut left = (end.floor().as_ivec2() - cell).abs();
    let along = end - start;
    let step = along.signum().as_ivec2();
    let share_per_cell = along.recip().abs();
    let border = cell.as_vec2() + along.signum().max(Vec2::ZERO);
    let mut next_border = (border - start) / along;
    let first = std::iter::once(cell);
    first.chain(std::iter::from_fn(move || {
        if left == IVec2::ZERO {
            return None;
        }
        let axis = usize::from(left.x == 0 || (left.y > 0 && next_border.y < next_border.x));
        cell[axis] += step[axis];
        left[axis] -= 1;
        next_border[axis] += share_per_cell[axis];
        Some(cell)
    }))
}

/// Where the segment from `from` over `along` crosses the triangle, from either side: the city
/// draws both.
fn crossing(from: Vec3, along: Vec3, [a, b, c]: [Vec3; 3]) -> Option<Crossing> {
    let (ab, ac) = (b - a, c - a);
    let p = along.cross(ac);
    let determinant = ab.dot(p);
    if determinant.abs() <= f32::EPSILON {
        return None;
    }
    let offset = from - a;
    let u = offset.dot(p) / determinant;
    let q = offset.cross(ab);
    let v = along.dot(q) / determinant;
    let share = ac.dot(q) / determinant;
    let inside = u >= 0.0 && v >= 0.0 && u + v <= 1.0;
    (inside && (0.0..=1.0).contains(&share)).then(|| Crossing {
        share,
        squareness: ab.cross(ac).normalize().dot(along.normalize()).abs(),
    })
}

/// Whether a view passes through this material: glass, water, steam and plants. `Lime` is a tree
/// among the gardens and plaster on the houses.
fn is_passed_through(material: &str) -> bool {
    let lower = material.to_lowercase();
    let family = material.split(" | ").next().unwrap_or(material);
    let last = material.rsplit(" | ").next().unwrap_or(material);
    let kind = last.split('.').next().unwrap_or(last);
    let kind = kind.trim_end_matches(|c: char| c.is_ascii_digit());
    SEE_THROUGH.iter().any(|word| lower.contains(word))
        || family == "Canopy"
        || (family == "Gardens" && kind == "Lime")
        || PLANTS.iter().any(|plant| kind.eq_ignore_ascii_case(plant))
}

/// Whether a part of this file may stop a view: the city's full-detail modules, less those the
/// release leaves out of collision and the groves of trees.
fn is_solid_module(path: &AssetPath) -> bool {
    let module = path
        .path()
        .to_str()
        .and_then(|file| file.strip_prefix("modules/detail/"));
    path.source().as_str() == Some("city")
        && module.is_some_and(|name| {
            !(name.starts_with("understory")
                || name.starts_with("planting")
                || name.starts_with("grove-")
                || name.contains("plume"))
        })
}

/// What a GLB's JSON chunk says of its triangles.
#[derive(Deserialize)]
struct Document {
    #[serde(default)]
    scene: usize,
    scenes: Vec<SceneNodes>,
    nodes: Vec<Node>,
    meshes: Vec<GlbMesh>,
    #[serde(default)]
    materials: Vec<Material>,
    accessors: Vec<Accessor>,
    #[serde(rename = "bufferViews")]
    views: Vec<View>,
}

#[derive(Deserialize)]
struct SceneNodes {
    nodes: Vec<usize>,
}

#[derive(Deserialize)]
struct Node {
    mesh: Option<usize>,
    #[serde(default)]
    children: Vec<usize>,
    matrix: Option<[f32; 16]>,
    translation: Option<[f32; 3]>,
    rotation: Option<[f32; 4]>,
    scale: Option<[f32; 3]>,
}

impl Node {
    fn transform(&self) -> Affine3A {
        self.matrix.map_or_else(
            || {
                Affine3A::from_scale_rotation_translation(
                    self.scale.map_or(Vec3::ONE, Vec3::from),
                    self.rotation.map_or(Quat::IDENTITY, Quat::from_array),
                    self.translation.map_or(Vec3::ZERO, Vec3::from),
                )
            },
            |matrix| Affine3A::from_mat4(Mat4::from_cols_array(&matrix)),
        )
    }
}

#[derive(Deserialize)]
struct GlbMesh {
    primitives: Vec<Primitive>,
}

#[derive(Deserialize)]
struct Primitive {
    attributes: BTreeMap<String, usize>,
    indices: Option<usize>,
    material: Option<usize>,
    mode: Option<u32>,
}

#[derive(Deserialize)]
struct Material {
    name: Option<String>,
}

#[derive(Deserialize)]
struct Accessor {
    #[serde(rename = "bufferView")]
    view: usize,
    #[serde(default, rename = "byteOffset")]
    offset: usize,
    #[serde(rename = "componentType")]
    component: u32,
    count: usize,
}

#[derive(Deserialize)]
struct View {
    #[serde(default, rename = "byteOffset")]
    offset: usize,
    #[serde(rename = "byteStride")]
    stride: Option<usize>,
}

const TRIANGLE_LIST: u32 = 4;
const FLOAT: u32 = 5126;
const UNSIGNED_BYTE: u32 = 5121;
const UNSIGNED_SHORT: u32 = 5123;
const UNSIGNED_INT: u32 = 5125;

/// A GLB's two chunks, read.
struct Glb<'a> {
    document: Document,
    binary: &'a [u8],
}

impl<'a> Glb<'a> {
    fn parse(bytes: &'a [u8]) -> Option<Self> {
        if bytes.get(..4)? != b"glTF" || bytes.get(16..20)? != b"JSON" {
            return None;
        }
        let length = u32::from_le_bytes(bytes.get(12..16)?.try_into().ok()?) as usize;
        let end = 20_usize.checked_add(length)?;
        let document = serde_json::from_slice(bytes.get(20..end)?).ok()?;
        let binary = bytes.get(end.checked_add(8)?..)?;
        Some(Self { document, binary })
    }

    /// Adds the solid triangles of the shown scene, standing as `placed`.
    fn add_solid(&self, placed: Affine3A, corners: &mut Vec<[Vec3; 3]>) -> Option<()> {
        let scene = self.document.scenes.get(self.document.scene)?;
        let mut waiting: Vec<(usize, Affine3A)> =
            scene.nodes.iter().map(|&node| (node, placed)).collect();
        let mut visits = 0;
        while let Some((number, parent)) = waiting.pop() {
            visits += 1;
            if visits > self.document.nodes.len() {
                return None;
            }
            let node = self.document.nodes.get(number)?;
            let standing = parent * node.transform();
            waiting.extend(node.children.iter().map(|&child| (child, standing)));
            if let Some(mesh) = node.mesh {
                for primitive in &self.document.meshes.get(mesh)?.primitives {
                    self.add_primitive(primitive, standing, corners)?;
                }
            }
        }
        Some(())
    }

    fn add_primitive(
        &self,
        primitive: &Primitive,
        placed: Affine3A,
        corners: &mut Vec<[Vec3; 3]>,
    ) -> Option<()> {
        let material = match primitive.material {
            Some(number) => self.document.materials.get(number)?.name.as_deref(),
            None => None,
        };
        if primitive.mode.unwrap_or(TRIANGLE_LIST) != TRIANGLE_LIST
            || material.is_some_and(is_passed_through)
        {
            return Some(());
        }
        let points = self.positions(*primitive.attributes.get("POSITION")?)?;
        let order = match primitive.indices {
            Some(number) => self.indices(number)?,
            None => (0..points.len()).collect(),
        };
        for triangle in order.as_chunks::<3>().0 {
            let [a, b, c] = triangle.map(|index| points.get(index).copied());
            corners.push([a?, b?, c?].map(|point| placed.transform_point3(point)));
        }
        Some(())
    }

    /// The `N` bytes of each of an accessor's elements.
    fn elements<const N: usize>(&self, accessor: &Accessor) -> Option<Vec<[u8; N]>> {
        let view = self.document.views.get(accessor.view)?;
        let stride = view.stride.unwrap_or(N);
        let first = view.offset.checked_add(accessor.offset)?;
        (0..accessor.count)
            .map(|index| {
                let start = first.checked_add(index.checked_mul(stride)?)?;
                let bytes = self.binary.get(start..start.checked_add(N)?)?;
                bytes.try_into().ok()
            })
            .collect()
    }

    fn positions(&self, number: usize) -> Option<Vec<Vec3>> {
        let accessor = self.document.accessors.get(number)?;
        if accessor.component != FLOAT {
            return None;
        }
        let point = |bytes: [u8; 12]| {
            let [x, y, z] = [0, 4, 8].map(|at| {
                f32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
            });
            Vec3::new(x, y, z)
        };
        Some(self.elements(accessor)?.into_iter().map(point).collect())
    }

    fn indices(&self, number: usize) -> Option<Vec<usize>> {
        let accessor = self.document.accessors.get(number)?;
        Some(match accessor.component {
            UNSIGNED_BYTE => self
                .elements::<1>(accessor)?
                .into_iter()
                .map(|bytes| usize::from(bytes[0]))
                .collect(),
            UNSIGNED_SHORT => self
                .elements(accessor)?
                .into_iter()
                .map(|bytes| usize::from(u16::from_le_bytes(bytes)))
                .collect(),
            UNSIGNED_INT => self
                .elements(accessor)?
                .into_iter()
                .map(|bytes| u32::from_le_bytes(bytes) as usize)
                .collect(),
            _ => return None,
        })
    }
}

/// A standing part of the city: the file it was loaded from and where it stands.
struct PartFile {
    path: AssetPath<'static>,
    placed: Affine3A,
}

async fn read_file(server: &AssetServer, path: &AssetPath<'static>) -> Result<Vec<u8>, SightError> {
    let unreadable = |reason: String| SightError::Unreadable {
        file: path.to_string(),
        reason,
    };
    let source = server
        .get_source(path.source().clone())
        .map_err(|error| unreadable(error.to_string()))?;
    let mut reader = source
        .reader()
        .read(path.path())
        .await
        .map_err(|error| unreadable(error.to_string()))?;
    let mut bytes = Vec::new();
    reader
        .read_to_end(&mut bytes)
        .await
        .map_err(|error| unreadable(error.to_string()))?;
    Ok(bytes)
}

async fn read_walls(server: AssetServer, parts: Vec<PartFile>) -> Result<Walls, SightError> {
    let mut corners = Vec::new();
    for part in parts {
        let bytes = read_file(&server, &part.path).await?;
        Glb::parse(&bytes)
            .and_then(|glb| glb.add_solid(part.placed, &mut corners))
            .ok_or_else(|| SightError::Malformed {
                file: part.path.to_string(),
            })?;
    }
    Walls::new(corners)
}

fn start_reading(
    mut sight: ResMut<Sightline>,
    server: Option<Res<AssetServer>>,
    cameras: Query<&OrbitCamera>,
    standing: Query<(&WorldAssetRoot, &GlobalTransform)>,
) {
    let near = cameras
        .iter()
        .any(|camera| camera.0.distance < READ_WITHIN_M);
    let Some(server) = server else {
        return;
    };
    if !near || !matches!(sight.walls, WallsState::Unread) {
        return;
    }
    let parts: Vec<PartFile> = standing
        .iter()
        .filter_map(|(root, placed)| {
            let path = root.0.path().filter(|path| is_solid_module(path))?;
            Some(PartFile {
                path: path.without_label().into_owned(),
                placed: placed.affine(),
            })
        })
        .collect();
    if parts.is_empty() {
        return;
    }
    let server = server.clone();
    sight.walls = WallsState::Reading {
        task: AsyncComputeTaskPool::get().spawn(read_walls(server, parts)),
        started: Instant::now(),
    };
}

fn finish_reading(mut sight: ResMut<Sightline>) {
    let WallsState::Reading { task, started } = &mut sight.walls else {
        return;
    };
    let Some(read) = block_on(poll_once(task)) else {
        return;
    };
    let seconds = started.elapsed().as_secs_f32();
    sight.walls = match read {
        Ok(walls) => {
            info!(
                "Home camera sight: {} triangles, {} cell entries, read in {seconds:.2} s",
                walls.corners.len(),
                walls.by_cell.len(),
            );
            WallsState::Standing(walls)
        }
        Err(problem) => {
            warn!("Home camera sight: the roof boxes stay, {problem}");
            WallsState::Unreadable
        }
    };
}

fn take_over(mut sight: ResMut<Sightline>, time: Res<Time>, reduced: Option<Res<ReduceMotion>>) {
    if !matches!(sight.walls, WallsState::Standing(_)) || sight.in_force >= 1.0 {
        return;
    }
    let snap = reduced.is_some_and(|reduced| reduced.on());
    sight.in_force = if snap {
        1.0
    } else {
        (sight.in_force + TAKE_OVER_RATE * time.delta_secs()).min(1.0)
    };
}

pub(super) fn add(app: &mut App) {
    app.init_resource::<Sightline>().add_systems(
        Update,
        (start_reading.run_if(city_ready), finish_reading, take_over)
            .chain()
            .run_if(in_state(AppState::Home)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The share of the line from `from` to `eye` that is clear of these boxes.
    fn clear_of(boxes: &[([f32; 3], [f32; 3])], from: [f32; 3], eye: [f32; 3]) -> f32 {
        Sightline::of_boxes(boxes).clear_share(Vec3::from(from), Vec3::from(eye))
    }

    /// `clear_of` a wall across a 20 m line along x, its middle at `x_m`.
    fn clear_of_a_wall(x_m: f32, thickness_m: f32) -> f32 {
        let half = thickness_m / 2.0;
        let wall = ([x_m - half, -5.0, -5.0], [x_m + half, 15.0, 5.0]);
        clear_of(&[wall], [0.0, 1.0, 0.3], [20.0, 1.0, 0.3])
    }

    fn assert_share(share: f32, expected: f32) {
        assert!((share - expected).abs() < 1e-4, "{share}, not {expected}");
    }

    #[test]
    fn the_eye_stands_half_a_metre_in_front_of_a_wall_across_the_line() {
        assert_share(clear_of_a_wall(10.0, 0.2), 9.4 / 20.0);
    }

    #[test]
    fn a_line_starting_inside_a_wall_holds_the_eye_inside_its_far_face() {
        assert_share(clear_of_a_wall(0.0, 10.0), 4.5 / 20.0);
    }

    #[test]
    fn a_wall_just_behind_the_eye_keeps_it_half_a_metre_away() {
        assert_share(clear_of_a_wall(20.3, 0.2), 19.7 / 20.0);
    }

    #[test]
    fn a_wall_close_to_the_start_still_keeps_the_eye_on_this_side_of_it() {
        assert_share(clear_of_a_wall(0.7, 0.2), 0.3 / 20.0);
    }

    #[test]
    fn a_wall_crossed_on_the_slant_holds_the_eye_no_nearer_than_a_metre() {
        // A sheet 3 m away that the line meets at about 6 degrees.
        let sheet = [[
            Vec3::new(2.0, -5.0, -0.1),
            Vec3::new(8.0, -5.0, 0.5),
            Vec3::new(2.0, 9.0, -0.1),
        ]];
        let walls = Walls::new(sheet.to_vec()).unwrap();
        let share = walls.clear_share(Vec3::new(0.0, 1.0, 0.0), Vec3::new(20.0, 1.0, 0.0));
        assert_share(share, 1.0 / 20.0);
    }

    #[test]
    fn a_wall_out_of_reach_leaves_the_whole_line_clear() {
        assert_share(clear_of_a_wall(30.0, 0.2), 1.0);
    }

    #[test]
    fn an_empty_city_leaves_the_whole_line_clear() {
        assert_share(clear_of(&[], [0.0, 1.0, 0.0], [20.0, 1.0, 0.0]), 1.0);
    }

    #[test]
    fn a_line_along_a_cell_border_meets_the_faces_that_end_on_it() {
        // x = 4 is a border of the 2 m cells; the walls end on it from either side.
        for (low_x, high_x) in [(3.0, 4.0), (4.0, 5.0)] {
            let wall = ([low_x, 0.0, 10.0], [high_x, 5.0, 11.0]);
            let share = clear_of(&[wall], [4.0, 1.0, 0.0], [4.0, 1.0, 20.0]);
            assert_share(share, 9.5 / 20.0);
        }
    }

    #[test]
    fn a_slanting_line_is_looked_up_in_every_cell_it_passes_over() {
        let cells: Vec<IVec2> =
            cells_crossed(Vec2::new(0.25, 0.25), Vec2::new(3.25, 2.25)).collect();
        let expected = [[0, 0], [1, 0], [1, 1], [2, 1], [2, 2], [3, 2]].map(IVec2::from);
        assert_eq!(cells, expected);
    }

    #[test]
    fn a_line_walked_backwards_or_straight_passes_over_the_same_cells() {
        let back: Vec<IVec2> =
            cells_crossed(Vec2::new(3.25, 2.25), Vec2::new(0.25, 0.25)).collect();
        let expected = [[3, 2], [2, 2], [2, 1], [1, 1], [1, 0], [0, 0]].map(IVec2::from);
        assert_eq!(back, expected);
        let north: Vec<IVec2> = cells_crossed(Vec2::new(2.0, 1.5), Vec2::new(2.0, -0.5)).collect();
        assert_eq!(north, [[2, 1], [2, 0], [2, -1]].map(IVec2::from));
    }

    #[test]
    fn glass_water_and_plants_are_passed_through_and_masonry_is_not() {
        for material in [
            "Houses | Amber glass.001",
            "Laboratory · lightly smoked glass",
            "Gardens | Lime.004",
            "Grove | Olive",
            "Canopy | Ocher",
            "Canal | Grove3",
            "Garden",
        ] {
            assert!(is_passed_through(material), "{material}");
        }
        for material in [
            "Houses | Lime",
            "Houses | Lime.015",
            "Houses | Sunlit limestone",
            "Gardens | Travertine.008",
            "Gardens | Brass",
            "Warm paving",
            "Basalt",
        ] {
            assert!(!is_passed_through(material), "{material}");
        }
    }

    #[test]
    fn only_the_full_detail_modules_of_the_city_may_stop_a_view() {
        let solid = |path: &'static str| is_solid_module(&AssetPath::parse(path));
        assert!(solid("city://modules/detail/island.glb#Scene0"));
        for path in [
            "city://modules/distance/island.glb",
            "city://modules/detail/understory.glb",
            "city://modules/detail/grove-3-0.glb",
            "city://modules/detail/rc-73-upper-workshop-plume.glb",
            "city://water/canal.glb",
            "gardens://modules/detail/island.glb",
        ] {
            assert!(!solid(path), "{path}");
        }
    }

    #[test]
    fn the_highest_face_over_a_point_is_the_roof_over_it() {
        let floor = ([0.0, 0.0, 0.0], [10.0, 1.0, 10.0]);
        let roof = ([0.0, 8.0, 0.0], [10.0, 9.0, 10.0]);
        let sight = Sightline::of_boxes(&[floor, roof]);
        let top = sight.top_above(Vec3::new(3.0, 3.0, 4.0)).unwrap();
        assert!((top - 9.0).abs() < 1e-3, "{top}");
        assert_eq!(sight.top_above(Vec3::new(3.0, 10.0, 4.0)), None);
        assert_eq!(sight.top_above(Vec3::new(13.0, 3.0, 4.0)), None);
        assert_eq!(Sightline::default().top_above(Vec3::ZERO), None);
    }

    #[test]
    fn walls_just_read_take_over_by_degrees() {
        let mut app = App::new();
        app.insert_resource(Sightline {
            in_force: 0.0,
            ..Sightline::of_boxes(&[])
        })
        .init_resource::<Time>()
        .add_systems(Update, take_over);
        let frame = std::time::Duration::from_millis(100);
        app.world_mut().resource_mut::<Time>().advance_by(frame);
        app.update();
        assert_share(app.world().resource::<Sightline>().in_force(), 0.3);
    }

    /// One triangle drawn twice, as masonry and as a tree, 10 m east of its root node.
    fn small_glb() -> Vec<u8> {
        let mut json = r#"{
            "scene": 0, "scenes": [{"nodes": [0]}],
            "nodes": [{"translation": [10, 0, 0], "children": [1]}, {"mesh": 0}],
            "meshes": [{"primitives": [
                {"attributes": {"POSITION": 0}, "indices": 1, "material": 0},
                {"attributes": {"POSITION": 0}, "indices": 1, "material": 1}
            ]}],
            "materials": [{"name": "Basalt"}, {"name": "Grove | Olive"}],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 3},
                {"bufferView": 1, "componentType": 5123, "count": 3}
            ],
            "bufferViews": [{"byteOffset": 0}, {"byteOffset": 36}]
        }"#
        .as_bytes()
        .to_vec();
        json.resize(json.len().next_multiple_of(4), b' ');
        let positions = [0.0_f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let mut binary: Vec<u8> = positions.into_iter().flat_map(f32::to_le_bytes).collect();
        binary.extend([0_u16, 1, 2, 0].into_iter().flat_map(u16::to_le_bytes));
        let length = |bytes: &[u8]| u32::try_from(bytes.len()).unwrap().to_le_bytes();
        let mut glb = b"glTF".to_vec();
        glb.extend(2_u32.to_le_bytes());
        glb.extend(0_u32.to_le_bytes());
        glb.extend(length(&json));
        glb.extend(b"JSON");
        glb.extend(&json);
        glb.extend(length(&binary));
        glb.extend(b"BIN\0");
        glb.extend(&binary);
        glb
    }

    #[test]
    fn a_parts_file_gives_its_masonry_where_the_part_stands() {
        let bytes = small_glb();
        let mut corners = Vec::new();
        let placed = Affine3A::from_translation(Vec3::new(0.0, 1_600.0, 0.0));
        Glb::parse(&bytes)
            .unwrap()
            .add_solid(placed, &mut corners)
            .unwrap();
        let expected = [
            [10.0, 1_600.0, 0.0],
            [11.0, 1_600.0, 0.0],
            [10.0, 1_601.0, 0.0],
        ];
        assert_eq!(corners, [expected.map(Vec3::from)]);
    }

    #[test]
    fn a_file_cut_short_is_refused_rather_than_read_in_part() {
        let bytes = small_glb();
        let mut corners = Vec::new();
        let cut = Glb::parse(&bytes[..bytes.len() - 8]).unwrap();
        assert!(cut.add_solid(Affine3A::IDENTITY, &mut corners).is_none());
        assert!(Glb::parse(b"glTF").is_none());
    }

    #[derive(Deserialize)]
    struct Placement {
        parts: Vec<PlacedPart>,
    }

    #[derive(Deserialize)]
    struct PlacedPart {
        translation: [f32; 3],
        detail: DetailFile,
    }

    #[derive(Deserialize)]
    struct DetailFile {
        file: String,
    }

    /// The time the walls of an installed release take to read and the worst line takes to try.
    /// Run it optimised: `AETHERFALL_CITY_DIR=.. cargo test --release -p aetherfall
    /// sight_times -- --ignored --nocapture`.
    #[test]
    #[ignore = "reads an installed city release"]
    fn sight_times_on_the_installed_city() {
        let city = std::env::var("AETHERFALL_CITY_DIR").expect("AETHERFALL_CITY_DIR");
        let placement = std::path::Path::new(&city).join("threshold");
        let started = Instant::now();
        let listed = std::fs::read(placement.join("placement.json")).unwrap();
        let listed: Placement = serde_json::from_slice(&listed).unwrap();
        let mut corners = Vec::new();
        for part in listed.parts {
            let path = format!("city://{}", part.detail.file.trim_start_matches("../"));
            if !is_solid_module(&AssetPath::parse(&path)) {
                continue;
            }
            let bytes = std::fs::read(placement.join(&part.detail.file)).unwrap();
            let placed = Affine3A::from_translation(Vec3::from(part.translation));
            Glb::parse(&bytes)
                .unwrap()
                .add_solid(placed, &mut corners)
                .unwrap();
        }
        let walls = Walls::new(corners).unwrap();
        println!(
            "{} triangles, {} cell entries, {:.2} s",
            walls.corners.len(),
            walls.by_cell.len(),
            started.elapsed().as_secs_f32()
        );
        // From a metre over every thousandth face, 40 m out at the lowest and a middle pitch.
        let mut worst_ms = 0.0_f32;
        for &[a, b, c] in walls.corners.iter().step_by(1_000) {
            let from = (a + b + c) / 3.0 + Vec3::Y;
            for eighth in 0..8_u8 {
                let yaw = f32::from(eighth) * std::f32::consts::FRAC_PI_4;
                for pitch in [12.0_f32, 45.0].map(f32::to_radians) {
                    let back = Vec3::new(
                        pitch.cos() * yaw.sin(),
                        pitch.sin(),
                        pitch.cos() * yaw.cos(),
                    );
                    let line = Instant::now();
                    std::hint::black_box(walls.clear_share(from, from + 40.0 * back));
                    worst_ms = worst_ms.max(line.elapsed().as_secs_f32() * 1_000.0);
                }
            }
        }
        println!("worst line {worst_ms:.3} ms");
    }
}
