//! What the Home camera meets from close up: the city's solid geometry as it is drawn, in its line
//! of sight, in its eye's way and beside it.
//!
//! Bevy's mesh ray casting cannot see the city, whose meshes `gt_stream` hands to the graphics card
//! and drops from the main world. `gt_collision` holds pillars and solids on the ground plane and
//! `gt_camera` a floor; neither tries a line or a distance against drawn walls. So the solid
//! triangles are read, on a task, from the very files the standing parts were loaded from, the
//! first time the camera comes near enough to need them, and kept in a grid over the ground.

use std::{fmt, time::Instant};

use bevy::{
    asset::AssetPath,
    gltf::gltf,
    math::Affine3A,
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, block_on, poll_once},
};
use gt_camera::OrbitCamera;

use super::city_ready;
use crate::AppState;

/// The camera coming this near its focus has the walls read, before it needs them at 40 m.
const READ_WITHIN_M: f32 = 60.0;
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
    pub(crate) fn is_read(&self) -> bool {
        matches!(self.walls, WallsState::Standing(_))
    }

    fn standing(&self) -> Option<&Walls> {
        match &self.walls {
            WallsState::Standing(walls) => Some(walls),
            _ => None,
        }
    }

    /// How much of the way from `from` to `eye` the eye may stand at, 1 being the whole way.
    pub(crate) fn clear_share(&self, from: Vec3, eye: Vec3) -> f32 {
        self.standing()
            .map_or(1.0, |walls| walls.clear_share(from, eye))
    }

    /// Whether the straight way from `from` to `to` passes through a face.
    pub(crate) fn crosses(&self, from: Vec3, to: Vec3) -> bool {
        self.standing()
            .is_some_and(|walls| walls.first_crossing(from, to).is_some())
    }

    /// The point of a face nearest `at`, none nearer than `reach_m` or the walls not read.
    pub(crate) fn nearest_face(&self, at: Vec3, reach_m: f32) -> Option<Vec3> {
        self.standing()?.nearest_face(at, reach_m)
    }

    /// How far the nearest face is from `at`, up to `reach_m`.
    pub(crate) fn clearance(&self, at: Vec3, reach_m: f32) -> f32 {
        self.nearest_face(at, reach_m)
            .map_or(reach_m, |face| at.distance(face))
    }

    /// The height of the highest face over `at`, none where the sky is open or the walls are not
    /// read.
    pub(crate) fn top_above(&self, at: Vec3) -> Option<f32> {
        self.standing()?.top_above(at)
    }

    /// The height of the highest face at or under `at`, the ground under an eye there.
    pub(crate) fn ground_under(&self, at: Vec3) -> Option<f32> {
        self.standing()?.ground_under(at)
    }

    /// Walls already read: boxes from their low to their high corner.
    #[cfg(test)]
    pub(crate) fn of_boxes(boxes: &[([f32; 3], [f32; 3])]) -> Self {
        let corners = boxes
            .iter()
            .flat_map(|&(low, high)| box_corners(Vec3::from(low), Vec3::from(high)))
            .collect();
        Self {
            walls: WallsState::Standing(Walls::new(corners).expect("test boxes make walls")),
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

    fn nearest_face(&self, at: Vec3, reach_m: f32) -> Option<Vec3> {
        let reach = Vec3::splat(reach_m);
        let (first, last) = (cell_of(at - reach), cell_of(at + reach));
        (first.y..=last.y)
            .flat_map(|z| (first.x..=last.x).map(move |x| IVec2::new(x, z)))
            .flat_map(|cell| self.in_cell(cell))
            .map(|&number| self.corners[number as usize])
            .filter(|&triangle| bounds_within(triangle, at, reach_m))
            .map(|triangle| closest_on(at, triangle))
            .filter(|point| at.distance_squared(*point) < reach_m * reach_m)
            .min_by(|a, b| at.distance_squared(*a).total_cmp(&at.distance_squared(*b)))
    }

    fn top_above(&self, at: Vec3) -> Option<f32> {
        let up = Vec3::Y * HIGHEST_M;
        self.in_cell(cell_of(at))
            .iter()
            .filter_map(|&number| crossing(at, up, self.corners[number as usize]))
            .map(|face| at.y + face.share * HIGHEST_M)
            .max_by(f32::total_cmp)
    }

    fn ground_under(&self, at: Vec3) -> Option<f32> {
        let down = Vec3::NEG_Y * HIGHEST_M;
        self.in_cell(cell_of(at))
            .iter()
            .filter_map(|&number| crossing(at, down, self.corners[number as usize]))
            .map(|face| at.y - face.share * HIGHEST_M)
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

/// Whether the box round the triangle comes within `reach_m` of `at`: a cheap first test.
fn bounds_within([a, b, c]: [Vec3; 3], at: Vec3, reach_m: f32) -> bool {
    let reach = Vec3::splat(reach_m);
    a.min(b).min(c).cmple(at + reach).all() && a.max(b).max(c).cmpge(at - reach).all()
}

/// The point of the triangle nearest `at` (Ericson, Real-Time Collision Detection, 5.1.5): a
/// corner, a point of an edge or `at` dropped onto the face, by where `at` lies.
fn closest_on(at: Vec3, [a, b, c]: [Vec3; 3]) -> Vec3 {
    let (ab, ac, ap) = (b - a, c - a, at - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = at - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = at - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let inside = va + vb + vc;
    a + ab * (vb / inside) + ac * (vc / inside)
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

/// Adds the solid triangles of a part's GLB, standing as `placed`; none where it cannot be read.
fn add_solid(bytes: &[u8], placed: Affine3A, corners: &mut Vec<[Vec3; 3]>) -> Option<()> {
    let glb = gltf::Gltf::from_slice(bytes).ok()?;
    let binary = glb.blob.as_deref()?;
    let scene = glb.default_scene().or_else(|| glb.scenes().next())?;
    let mut waiting: Vec<_> = scene.nodes().map(|node| (node, placed)).collect();
    while let Some((node, parent)) = waiting.pop() {
        let local = Mat4::from_cols_array_2d(&node.transform().matrix());
        let standing = parent * Affine3A::from_mat4(local);
        waiting.extend(node.children().map(|child| (child, standing)));
        for primitive in node.mesh().into_iter().flat_map(|mesh| mesh.primitives()) {
            add_primitive(&primitive, binary, standing, corners)?;
        }
    }
    Some(())
}

fn add_primitive(
    primitive: &gltf::Primitive,
    binary: &[u8],
    placed: Affine3A,
    corners: &mut Vec<[Vec3; 3]>,
) -> Option<()> {
    let material = primitive.material().name();
    if primitive.mode() != gltf::mesh::Mode::Triangles || material.is_some_and(is_passed_through) {
        return Some(());
    }
    let reader = primitive.reader(|buffer| (buffer.index() == 0).then_some(binary));
    let points: Vec<Vec3> = reader.read_positions()?.map(Vec3::from).collect();
    let order: Vec<u32> = match primitive.indices() {
        Some(_) => reader.read_indices()?.into_u32().collect(),
        None => (0..u32::try_from(points.len()).ok()?).collect(),
    };
    for triangle in order.as_chunks::<3>().0 {
        let [a, b, c] = triangle.map(|index| points.get(index as usize).copied());
        corners.push([a?, b?, c?].map(|point| placed.transform_point3(point)));
    }
    Some(())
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
        add_solid(&bytes, part.placed, &mut corners).ok_or_else(|| SightError::Malformed {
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
        warn!("Home camera sight: the roof boxes stay, no standing part of the city is solid");
        sight.walls = WallsState::Unreadable;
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

pub(super) fn add(app: &mut App) {
    app.init_resource::<Sightline>().add_systems(
        Update,
        (start_reading.run_if(city_ready), finish_reading)
            .chain()
            .run_if(in_state(AppState::Home)),
    );
}

#[cfg(test)]
mod tests {
    use std::{
        f32::consts::{FRAC_PI_2, PI},
        path::{Path, PathBuf},
        time::Duration,
    };

    use bevy::{ecs::system::RunSystemOnce, time::TimeUpdateStrategy};
    use gt_camera::Orbit;
    use serde::Deserialize;

    use super::*;
    use crate::{
        camera::{CameraBounds, tests::home_app},
        home::{
            driver::HomeLook,
            held_eye::{
                ROOFS_ONLY_ZOOM_M, is_indoors,
                testing::{View, cut_to, step},
            },
            layout::{TableLayout, load_city_table},
        },
        tests::Scratch,
    };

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
    fn the_ground_under_a_point_is_the_highest_face_at_or_below_it() {
        let floor = ([0.0, 0.0, 0.0], [10.0, 1.0, 10.0]);
        let awning = ([0.0, 8.0, 0.0], [10.0, 9.0, 10.0]);
        let sight = Sightline::of_boxes(&[floor, awning]);
        for (height, ground) in [(5.0, Some(1.0)), (12.0, Some(9.0)), (-1.0, None)] {
            let found = sight.ground_under(Vec3::new(3.0, height, 4.0));
            assert_eq!(found.map(f32::round), ground, "under {height}");
        }
        assert_eq!(Sightline::default().ground_under(Vec3::ZERO), None);
    }

    #[test]
    fn the_nearest_face_is_met_over_it_beside_an_edge_and_past_a_corner() {
        let sight = Sightline::of_boxes(&[([0.0, 0.0, 0.0], [4.0, 1.0, 4.0])]);
        for (at, nearest) in [
            ([2.0, 1.2, 2.0], [2.0, 1.0, 2.0]),
            ([4.3, 0.5, 1.0], [4.0, 0.5, 1.0]),
            ([4.2, 1.2, 1.0], [4.0, 1.0, 1.0]),
            ([4.2, 1.2, 4.2], [4.0, 1.0, 4.0]),
        ] {
            let face = sight.nearest_face(Vec3::from(at), 0.5).unwrap();
            assert!(face.distance(Vec3::from(nearest)) < 1e-4, "{at:?}: {face}");
        }
        assert_eq!(sight.nearest_face(Vec3::new(2.0, 1.6, 2.0), 0.5), None);
        assert_share(sight.clearance(Vec3::new(2.0, 1.2, 2.0), 0.5), 0.2);
        assert_share(sight.clearance(Vec3::new(9.0, 1.2, 2.0), 0.5), 0.5);
        assert_share(Sightline::default().clearance(Vec3::ZERO, 0.5), 0.5);
    }

    #[test]
    fn a_way_through_a_face_crosses_it_and_one_past_it_does_not() {
        let sight = Sightline::of_boxes(&[([1.0, 0.0, 0.0], [2.0, 3.0, 4.0])]);
        let from = Vec3::new(0.0, 1.0, 2.0);
        assert!(sight.crosses(from, Vec3::new(3.0, 1.0, 2.0)));
        assert!(!sight.crosses(from, Vec3::new(3.0, 4.0, -9.0)));
        assert!(!sight.crosses(from, from));
    }

    #[test]
    fn a_city_with_no_solid_part_is_given_up_once_instead_of_waited_for() {
        let mut app = App::new();
        app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
            .init_resource::<Sightline>();
        app.world_mut().spawn(OrbitCamera(Orbit {
            distance: 5.0,
            ..default()
        }));
        app.world_mut().run_system_once(start_reading).unwrap();
        let sight = app.world().resource::<Sightline>();
        assert!(matches!(sight.walls, WallsState::Unreadable));
    }

    /// One triangle drawn twice, as masonry and as a tree, 10 m east of its root node.
    fn small_glb() -> Vec<u8> {
        let mut json = r#"{
            "asset": {"version": "2.0"},
            "scene": 0, "scenes": [{"nodes": [0]}],
            "nodes": [{"translation": [10, 0, 0], "children": [1]}, {"mesh": 0}],
            "meshes": [{"primitives": [
                {"attributes": {"POSITION": 0}, "indices": 1, "material": 0},
                {"attributes": {"POSITION": 0}, "indices": 1, "material": 1}
            ]}],
            "materials": [{"name": "Basalt"}, {"name": "Grove | Olive"}],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3",
                 "min": [0, 0, 0], "max": [1, 1, 0]},
                {"bufferView": 1, "componentType": 5123, "count": 3, "type": "SCALAR"}
            ],
            "bufferViews": [
                {"buffer": 0, "byteLength": 36},
                {"buffer": 0, "byteOffset": 36, "byteLength": 6}
            ],
            "buffers": [{"byteLength": 44}]
        }"#
        .as_bytes()
        .to_vec();
        json.resize(json.len().next_multiple_of(4), b' ');
        let positions = [0.0_f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let mut binary: Vec<u8> = positions.into_iter().flat_map(f32::to_le_bytes).collect();
        binary.extend([0_u16, 1, 2, 0].into_iter().flat_map(u16::to_le_bytes));
        let length = |bytes: usize| u32::try_from(bytes).unwrap().to_le_bytes();
        let mut glb = b"glTF".to_vec();
        glb.extend(2_u32.to_le_bytes());
        glb.extend(length(12 + 8 + json.len() + 8 + binary.len()));
        glb.extend(length(json.len()));
        glb.extend(b"JSON");
        glb.extend(&json);
        glb.extend(length(binary.len()));
        glb.extend(b"BIN\0");
        glb.extend(&binary);
        glb
    }

    #[test]
    fn a_parts_file_gives_its_masonry_where_the_part_stands() {
        let mut corners = Vec::new();
        let placed = Affine3A::from_translation(Vec3::new(0.0, 1_600.0, 0.0));
        add_solid(&small_glb(), placed, &mut corners).unwrap();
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
        for cut in [&bytes[..bytes.len() - 8], b"glTF".as_slice()] {
            let mut corners = Vec::new();
            assert!(add_solid(cut, Affine3A::IDENTITY, &mut corners).is_none());
        }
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

    /// The walls of the release installed at `city`, read as the game reads them, its parts
    /// standing `root_m` up as `home/art/city.rs` places them.
    fn read_installed(city: &Path, root_m: f32) -> Walls {
        let placement = city.join("threshold");
        let listed = std::fs::read(placement.join("placement.json")).unwrap();
        let listed: Placement = serde_json::from_slice(&listed).unwrap();
        let mut corners = Vec::new();
        for part in listed.parts {
            let path = format!("city://{}", part.detail.file.trim_start_matches("../"));
            if !is_solid_module(&AssetPath::parse(&path)) {
                continue;
            }
            let bytes = std::fs::read(placement.join(&part.detail.file)).unwrap();
            let at = Vec3::Y * root_m + Vec3::from(part.translation);
            let placed = Affine3A::from_translation(at);
            add_solid(&bytes, placed, &mut corners).unwrap();
        }
        Walls::new(corners).unwrap()
    }

    fn installed_city() -> PathBuf {
        std::env::var_os("AETHERFALL_CITY_DIR")
            .expect("AETHERFALL_CITY_DIR")
            .into()
    }

    /// The time the walls of an installed release take to read and the worst line takes to try.
    /// Run it optimised: `AETHERFALL_CITY_DIR=.. cargo test --release -p aetherfall
    /// sight_times -- --ignored --nocapture`.
    #[test]
    #[ignore = "reads an installed city release"]
    fn sight_times_on_the_installed_city() {
        let started = Instant::now();
        // Where the parts stand does not matter to the time.
        let walls = read_installed(&installed_city(), 0.0);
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

    const FRAME_S: f32 = 1.0 / 60.0;

    /// The live camera systems over an installed city, at 60 frames a second.
    struct Tour {
        app: App,
    }

    /// What went wrong on the tour, and how many of its pans passed through a drawn face.
    #[derive(Default)]
    struct Faults {
        indoors: Vec<String>,
        jumps: Vec<String>,
        swings: Vec<String>,
        cut_pictures: Vec<String>,
        pans: usize,
        through: usize,
    }

    impl Faults {
        fn assert_none(&self, place: &str) {
            println!(
                "{place}, pans through a face: {} of {}",
                self.through, self.pans
            );
            let found = [
                ("indoor eyes", &self.indoors),
                ("jumps", &self.jumps),
                ("turns over the limit", &self.swings),
                ("faces through the near plane", &self.cut_pictures),
            ];
            for (name, lines) in found {
                println!("{place}, {name}: {}", lines.len());
                for line in lines.iter().take(20) {
                    println!("  {line}");
                }
            }
            let counts = found.map(|(_, lines)| lines.len());
            assert_eq!(counts, [0; 4], "{place}");
        }
    }

    impl Tour {
        fn of_the_installed_city(scratch: &Scratch) -> Self {
            let city = installed_city();
            let layout =
                std::env::var_os("AETHERFALL_CITY_LAYOUT_DIR").map_or(city.clone(), PathBuf::from);
            let table = load_city_table(&layout).unwrap();
            let mut app = home_app(scratch);
            app.insert_resource(CameraBounds::table(&table))
                .insert_resource(Sightline {
                    walls: WallsState::Standing(read_installed(&city, table.root_height_m())),
                })
                .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
                    FRAME_S,
                )));
            app.world_mut().resource_mut::<HomeLook>().table = table;
            let tour = Self { app };
            tour.assert_the_city_stands();
            tour
        }

        /// The walls stand where the table's streets and houses are, or the tour would prove
        /// nothing.
        fn assert_the_city_stands(&self) {
            let (table, sight) = (self.table(), self.sight());
            for (name, at_m) in STREETS_M {
                let street_m = table.ground_height_m(at_m.to_array());
                let drawn_m = sight.ground_under(Vec3::new(at_m.x, street_m + 1.0, at_m.y));
                assert!(
                    drawn_m.is_some_and(|drawn_m| (drawn_m - street_m).abs() < 1.0),
                    "{name}: street at {street_m}, drawn ground at {drawn_m:?}"
                );
            }
            let (name, at_m) = HOUSE_M;
            let floor_m = table.ground_height_m(at_m.to_array());
            let inside = Vec3::new(at_m.x, floor_m + 1.5, at_m.y);
            assert!(is_indoors(table, sight, inside), "{name} has no roof");
        }

        fn table(&self) -> &TableLayout {
            &self.app.world().resource::<HomeLook>().table
        }

        fn sight(&self) -> &Sightline {
            self.app.world().resource::<Sightline>()
        }

        /// The middle of a street cell picked at random within the focus bounds.
        fn street(&self, random: &mut Random) -> Vec2 {
            let table = self.table();
            let [low, high] = table.camera.focus_corners().map(Vec2::from);
            let streets = table.street_grid.as_ref().expect("a city has streets");
            loop {
                let share = Vec2::new(random.share(), random.share());
                let at = (low + (high - low) * share).floor() + Vec2::splat(0.5);
                if streets.street_height_m(at.to_array()).is_some() {
                    return at;
                }
            }
        }

        /// Cuts to `view`, the focus on the ground, and gives the settled eye.
        fn settle(&mut self, view: View) -> Vec3 {
            let ground_m = self.table().ground_height_m(view.at_m);
            let world = self.app.world_mut();
            let mut cameras = world.query::<&mut OrbitCamera>();
            let mut camera = cameras.single_mut(world).unwrap();
            camera.0.focus[1] = ground_m;
            cut_to(&mut self.app, view)
        }

        /// Whether a face cuts the near plane of a 16:9 picture taken from `eye`.
        fn near_plane_is_cut(&mut self, eye: Vec3) -> bool {
            let world = self.app.world_mut();
            let mut cameras =
                world.query_filtered::<(&Transform, &Projection), With<OrbitCamera>>();
            let (&facing, projection) = cameras.single(world).unwrap();
            let Projection::Perspective(lens) = projection else {
                panic!("Home looks in perspective");
            };
            let half_up_m = lens.near * (0.5 * lens.fov).tan();
            let middle = eye + facing.forward() * lens.near;
            let right = facing.right() * (half_up_m * 16.0 / 9.0);
            let up = facing.up() * half_up_m;
            let sight = world.resource::<Sightline>();
            [Vec3::ZERO, right + up, right - up, up - right, -right - up]
                .into_iter()
                .any(|corner| sight.crosses(eye, middle + corner))
        }

        fn check_indoors(&self, eye: Vec3, view: View, faults: &mut Faults) {
            if is_indoors(self.table(), self.sight(), eye) {
                faults.indoors.push(format!("{eye} at {view:?}"));
            }
        }

        /// Settles at `at_m` from every side, tilt and distance.
        fn settle_around(&mut self, at_m: Vec2, faults: &mut Faults) {
            for yaw in YAWS {
                for pitch_deg in PITCHES_DEG {
                    for distance_m in DISTANCES_M {
                        let view = View {
                            at_m: at_m.to_array(),
                            distance_m,
                            yaw,
                            pitch_deg,
                        };
                        let eye = self.settle(view);
                        self.check_indoors(eye, view, faults);
                        if distance_m < ROOFS_ONLY_ZOOM_M && self.near_plane_is_cut(eye) {
                            faults.cut_pictures.push(format!("{eye} at {view:?}"));
                        }
                    }
                }
            }
        }

        /// Pans over `at_m` in every direction, seen from every side and tilt.
        fn pan_across(&mut self, at_m: Vec2, faults: &mut Faults) {
            for along in WAYS {
                for yaw in YAWS {
                    for pitch_deg in PITCHES_DEG {
                        let start = View {
                            at_m: (at_m - along * RUN_UP_M).to_array(),
                            distance_m: 5.0,
                            yaw,
                            pitch_deg,
                        };
                        self.pan(start, along, faults);
                    }
                }
            }
        }

        /// Pans 15 m at 5 m/s along `along`, checking every frame.
        fn pan(&mut self, start: View, along: Vec2, faults: &mut Faults) {
            self.settle(start);
            let mut view = start;
            let mut through = false;
            for _ in 0..180 {
                view.at_m = (Vec2::from(view.at_m) + along * 5.0 * FRAME_S).to_array();
                let stepped = step(&mut self.app, view);
                faults.jumps.extend(stepped.jump());
                faults.swings.extend(stepped.swing());
                through |= self.sight().crosses(stepped.from, stepped.eye);
                self.check_indoors(stepped.eye, view, faults);
            }
            faults.pans += 1;
            faults.through += usize::from(through);
        }
    }

    /// The same numbers on every run (xorshift).
    struct Random(u32);

    impl Random {
        fn word(&mut self) -> u32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            self.0
        }

        /// From 0 up to 1.
        fn share(&mut self) -> f32 {
            (self.word() >> 8) as f32 / (1_u32 << 24) as f32
        }

        fn one_of<T: Copy, const N: usize>(&mut self, choices: [T; N]) -> T {
            choices[self.word() as usize % N]
        }
    }

    const YAWS: [f32; 4] = [0.0, FRAC_PI_2, PI, -FRAC_PI_2];
    const PITCHES_DEG: [f32; 2] = [35.0, 60.0];
    const DISTANCES_M: [f32; 7] = [41.1, 36.0, 33.3, 31.0, 27.0, 10.0, 5.0];
    const WAYS: [Vec2; 4] = [Vec2::X, Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y];
    /// How far before its place a listed pan starts.
    const RUN_UP_M: f32 = 5.0;

    /// Both ends of the main stair, and a house, where the tour looks for its city.
    const STREETS_M: [(&str, Vec2); 2] = [
        ("main stair foot", Vec2::new(3.0, 340.0)),
        ("main stair top", Vec2::new(3.0, 146.0)),
    ];
    const HOUSE_M: (&str, Vec2) = ("Weigh House", Vec2::new(-91.0, -77.0));

    /// Where the first review of the 5 m zoom found a settled eye indoors or far off its view.
    const LISTED_VIEWS_M: [(&str, Vec2); 4] = [
        ("northwest arcade", Vec2::new(-277.5, -321.5)),
        ("Weigh House", Vec2::new(30.5, -222.5)),
        ("lifted by a far street", Vec2::new(29.5, 30.5)),
        (
            "east edge house, through its opening",
            Vec2::new(410.5, -1.5),
        ),
    ];
    /// Where it found the eye jumping during a pan.
    const LISTED_PANS_M: [(&str, Vec2); 3] = [
        ("street under a high street", Vec2::new(-56.5, -219.6)),
        ("into a roof box from its side", Vec2::new(-153.5, -257.6)),
        ("up a terrace edge", Vec2::new(-164.5, 218.5)),
    ];

    /// The reviewer's samples on an installed release: settled views from random street cells,
    /// and street pans. No eye may be indoors, no frame may move or turn it past the limits, no
    /// settled view under 40 m may have a face through its near plane, and at most one pan in five
    /// may take the eye through a drawn face.
    /// Run it optimised: `AETHERFALL_CITY_DIR=.. cargo test --release -p aetherfall
    /// eye_samples -- --ignored --nocapture`.
    #[test]
    #[ignore = "reads an installed city release"]
    fn eye_samples_on_the_installed_city() {
        let scratch = Scratch::new("camera-installed-city");
        let mut tour = Tour::of_the_installed_city(&scratch);
        let mut random = Random(0x9E37_79B9);
        let mut faults = Faults::default();
        for _ in 0..300 {
            let at_m = tour.street(&mut random);
            tour.settle_around(at_m, &mut faults);
        }
        for _ in 0..600 {
            let start = View {
                at_m: tour.street(&mut random).to_array(),
                distance_m: 5.0,
                yaw: random.one_of(YAWS),
                pitch_deg: random.one_of(PITCHES_DEG),
            };
            let along = random.one_of(WAYS);
            tour.pan(start, along, &mut faults);
        }
        faults.assert_none("random streets");
        assert!(faults.through * 5 <= faults.pans, "{}", faults.through);
    }

    /// The places the first review named, on an installed release. Run it like the samples above,
    /// with the filter `listed_places`.
    #[test]
    #[ignore = "reads an installed city release"]
    fn listed_places_on_the_installed_city() {
        let scratch = Scratch::new("camera-listed-places");
        let mut tour = Tour::of_the_installed_city(&scratch);
        for (name, at_m) in LISTED_VIEWS_M {
            let mut faults = Faults::default();
            tour.settle_around(at_m, &mut faults);
            faults.assert_none(name);
        }
        for (name, at_m) in LISTED_PANS_M {
            let mut faults = Faults::default();
            tour.pan_across(at_m, &mut faults);
            faults.assert_none(name);
        }
    }
}
