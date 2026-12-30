//! The height map the Home eye keeps over: in every half metre the highest solid or glass face of
//! the city, or crown of a tall garden plant, with room over it, and a slope laid round every cell,
//! so that the eye rises before it reaches a wall.
//!
//! Where the gardens are shown, what they hid is left out, and what they put in its place and the
//! crowns of their tall plants are taken.
//!
//! Bevy's mesh ray casting cannot see the city, whose meshes `gt_stream` hands to the graphics card
//! and drops from the main world, and `gt_collision` holds pillars and solids on the ground plane,
//! not drawn faces. So the triangles are read, on a task, from the very files the standing parts
//! were loaded from.
//! Each part raises the same grid, then gives its triangle buffer to the next part. The
//! clearance and slope are applied once, after all the parts and tree crowns are in.
//!
//! A node that turns (`art/turning.rs`) is not taken in the pose its file holds it in but as the
//! round space it sweeps over a whole turn, so the map stands for every angle of it.
//!
//! Of the levels of one thing (`art/levels.rs`), which stand in one place, one alone is read.
//!
//! `ground.rs` keeps from the same reading where the island ends a look. `cache.rs` keeps
//! both grids together between launches, only for parts the asset loaders have checked.

mod cache;
mod ground;

use std::{cmp::Ordering, f32::consts::TAU, fmt, sync::Arc, time::Instant};

use bevy::{
    asset::AssetPath,
    camera::primitives::Aabb,
    ecs::system::SystemParam,
    gltf::gltf,
    math::Affine3A,
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, block_on, poll_once},
};

use super::{
    art::city::{HiddenByGardens, ModuleDigest},
    art::gardens::{GardenBed, GardenDecoration, InHouse, bending_tree_bounds, is_soil_sheet},
    art::levels::is_in_the_height_map,
    art::turning::TurningParts,
    city_ready,
};
use crate::{AppState, convert::mix};

pub(crate) use ground::{Ground, Way};

const CELL_M: f32 = 0.5;
/// The room kept over the highest face. Beside a tip as thin as a cell 0.22 m of it are left, and
/// the corner of a 32:9 picture reaches 0.18 m from the eye.
const ROOM_M: f32 = 1.3;
/// How much lower the eye may stand for every metre it is further from a high place.
const SLOPE: f32 = 2.0;
/// Triangles are sampled at points no further apart than this, so that nothing thin is missed.
const SAMPLE_M: f32 = 0.35;
/// How thick a slice of a swept space is at most along its axis: each is as wide as the farthest
/// point in it.
const SLICE_M: f32 = CELL_M;
/// The flat sides standing for the round of a swept space, outside it so that it is never too small.
const SIDES: u16 = 32;
/// The map goes this far past the outermost face. Past it nothing holds the eye: there the slope of
/// anything less than 100 m tall is down at its foot again.
const BEYOND_M: f32 = 50.0;
/// More cells than this would mean a broken file, not a city.
const MOST_CELLS: usize = 16_000_000;
/// An eye this far under the map still stands clear of the city, well within [`ROOM_M`] over it.
const CLEAR_WITHIN_M: f32 = 0.4;
/// Words in the last part of a material's name for what the eye passes through: water, steam,
/// shrubs, flowers and vines.
const PASSED_THROUGH: [&str; 20] = [
    "water",
    "spray",
    "steam",
    "condensation",
    "bloom",
    "flower",
    "wisteria",
    "lilac",
    "vine",
    "ivy",
    "moss",
    "sedge",
    "sorrel",
    "cushion",
    "broom",
    "flax",
    "heather",
    "sage",
    "buttercup",
    "henna",
];
/// Low plants named as trees or colours are: the planting module's flower beds (its cypresses are
/// `Houses | Gardens | ..`), the myrtle bushes of the promenade's flower troughs and the ivory
/// bushes of the rim.
const LOW_PLANTS: [&str; 4] = [
    "Houses | Myrtle",
    "Houses | Citron",
    "Promenade | Myrtle",
    "Rim | Ivory",
];
/// A garden plant of this height or more holds the eye. A lower one hides little of a picture.
const TALL_PLANT_M: f32 = 2.0;
/// The neighbours a sweep row by row has already passed, the knight's moves among them so that the
/// slope runs round.
const PASSED: [IVec2; 8] = [
    IVec2::new(-1, 0),
    IVec2::new(0, -1),
    IVec2::new(-1, -1),
    IVec2::new(1, -1),
    IVec2::new(-2, -1),
    IVec2::new(-1, -2),
    IVec2::new(1, -2),
    IVec2::new(2, -1),
];

type Triangle = [Vec3; 3];

/// The round space a tall plant fills: an egg on its end, as high and as wide as the plant.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
struct Crown {
    /// East, up and south, in the world.
    middle: [f32; 3],
    radius_m: f32,
    half_height_m: f32,
}

impl Crown {
    /// The crown in a plant's bounds, however the plant is turned.
    fn of(bounds: &Aabb, placed: Affine3A) -> Self {
        let half = Vec3::from(bounds.half_extents);
        let [east_m, up_m, south_m] = [Vec3::X * half.x, Vec3::Y * half.y, Vec3::Z * half.z]
            .map(|half| placed.transform_vector3(half).length());
        Self {
            middle: placed.transform_point3(bounds.center.into()).to_array(),
            radius_m: east_m.max(south_m),
            half_height_m: up_m,
        }
    }

    /// The low and the high corner of the box round it.
    fn corners(&self) -> [Vec3; 2] {
        let half = Vec3::new(self.radius_m, self.half_height_m, self.radius_m);
        [-half, half].map(|half| Vec3::from(self.middle) + half)
    }

    /// How high it reaches over the ground point `at`, none beside it.
    fn top_m(&self, at: Vec2) -> Option<f32> {
        let away = at.distance(Vec3::from(self.middle).xz()) / self.radius_m;
        (away <= 1.0).then(|| self.middle[1] + self.half_height_m * (1.0 - away * away).sqrt())
    }
}

/// Why the map could not be made.
#[derive(Debug)]
enum CoverError {
    Unreadable { file: String, reason: String },
    Malformed { file: String },
    Nothing,
    TooWide,
}

impl fmt::Display for CoverError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable { file, reason } => write!(out, "{file}: {reason}"),
            Self::Malformed { file } => write!(out, "{file} is not a GLB the camera can read"),
            Self::Nothing => write!(out, "the city's parts have no solid face"),
            Self::TooWide => write!(out, "the city's parts stand too far apart"),
        }
    }
}

/// The height the eye keeps over every cell of the ground, in the world: `size` cells from the
/// cell `first`, row by row.
#[derive(Default)]
pub(crate) struct HeightMap {
    first: IVec2,
    size: IVec2,
    heights: Vec<f32>,
}

impl HeightMap {
    #[cfg(test)]
    fn of(faces: &[Triangle], crowns: &[Crown]) -> Result<Self, CoverError> {
        let mut map = Self::default();
        map.add_part(faces)?;
        map.finish(crowns)
    }

    /// Keep a full margin around the points seen so far. The lowest corner of this
    /// part is also needed by the island, independently of any garden crowns.
    fn include(&mut self, mut points: impl Iterator<Item = Vec3>) -> Result<f32, CoverError> {
        let Some(start) = points.next() else {
            return Ok(f32::MAX);
        };
        let (low, high) = points.fold((start, start), |(low, high), point| {
            (low.min(point), high.max(point))
        });
        let mut first = cell_of(low - Vec3::splat(BEYOND_M));
        let mut last = cell_of(high + Vec3::splat(BEYOND_M));
        if !self.heights.is_empty() {
            first = first.min(self.first);
            last = last.max(self.first + (self.size - IVec2::ONE));
        }
        let size = last.as_i64vec2() - first.as_i64vec2() + 1;
        if size.min_element() <= 0 || size.x.saturating_mul(size.y) > MOST_CELLS as i64 {
            return Err(CoverError::TooWide);
        }
        let size = size.as_ivec2();
        if size != self.size {
            let mut heights = vec![f32::MIN; (size.x * size.y) as usize];
            if !self.heights.is_empty() {
                let offset = self.first - first;
                let start = (offset.y * size.x + offset.x) as usize;
                for (row, old) in self.heights.chunks_exact(self.size.x as usize).enumerate() {
                    let at = start + row * size.x as usize;
                    heights[at..at + old.len()].copy_from_slice(old);
                }
            }
            *self = Self {
                first,
                size,
                heights,
            };
        }
        Ok(low.y)
    }

    fn add_part(&mut self, faces: &[Triangle]) -> Result<f32, CoverError> {
        let foot = self.include(faces.iter().flatten().copied())?;
        for &face in faces {
            self.raise(face);
        }
        Ok(foot)
    }

    fn finish(mut self, crowns: &[Crown]) -> Result<Self, CoverError> {
        self.include(crowns.iter().flat_map(Crown::corners))?;
        if self.heights.is_empty() {
            return Err(CoverError::Nothing);
        }
        for crown in crowns {
            self.raise_over(crown);
        }
        for height in &mut self.heights {
            *height += ROOM_M;
        }
        self.lay_slope();
        Ok(self)
    }

    /// Raises the cells under the triangle to it, by points spread over it, its corners among
    /// them.
    fn raise(&mut self, [a, b, c]: Triangle) {
        let longest_m = a.distance(b).max(b.distance(c)).max(c.distance(a));
        let steps = (longest_m / SAMPLE_M).ceil().max(1.0) as u32;
        let pace = 1.0 / steps as f32;
        for i in 0..=steps {
            for j in 0..=steps - i {
                let point = a + (b - a) * (i as f32 * pace) + (c - a) * (j as f32 * pace);
                if let Some(index) = self.index(cell_of(point)) {
                    self.heights[index] = self.heights[index].max(point.y);
                }
            }
        }
    }

    /// Raises the cells under the crown to the highest it is over each: at the point of the cell
    /// nearest to its middle.
    fn raise_over(&mut self, crown: &Crown) {
        let [from, to] = crown.corners().map(cell_of);
        let middle = Vec3::from(crown.middle).xz();
        for (z, x) in (from.y..=to.y).flat_map(|z| (from.x..=to.x).map(move |x| (z, x))) {
            let cell = IVec2::new(x, z);
            let corner = cell.as_vec2() * CELL_M;
            let nearest = middle.clamp(corner, corner + Vec2::splat(CELL_M));
            if let (Some(top_m), Some(index)) = (crown.top_m(nearest), self.index(cell)) {
                self.heights[index] = self.heights[index].max(top_m);
            }
        }
    }

    /// Two sweeps, there and back, carry every height down the slope to every cell.
    fn lay_slope(&mut self) {
        let falls = PASSED.map(|step| step.as_vec2().length() * CELL_M * SLOPE);
        for sweep in [1, -1] {
            let offsets = PASSED.map(|step| (step.y * self.size.x + step.x) * sweep);
            for row in 0..self.size.y {
                for col in 0..self.size.x {
                    let index = (row * self.size.x + col) as usize;
                    let index = if sweep == 1 {
                        index
                    } else {
                        self.heights.len() - 1 - index
                    };
                    // The longest neighbour step is two cells in either direction.
                    // Only at an edge can an offset wrap to the next row or leave the map.
                    if row < 2 || col < 2 || col >= self.size.x - 2 {
                        self.lean_on_neighbours(index, sweep, &falls);
                        continue;
                    }
                    let mut height = self.heights[index];
                    for (&offset, &fall) in offsets.iter().zip(&falls) {
                        let neighbour = (index as i32 + offset) as usize;
                        height = height.max(self.heights[neighbour] - fall);
                    }
                    self.heights[index] = height;
                }
            }
        }
    }

    /// Raises a cell to what the slope leaves of the neighbours on the side `sweep` came from.
    fn lean_on_neighbours(&mut self, index: usize, sweep: i32, falls: &[f32; 8]) {
        let width = self.size.x as usize;
        let at = self.first + IVec2::new((index % width) as i32, (index / width) as i32);
        let height = PASSED
            .iter()
            .zip(falls)
            .filter_map(|(&step, &fall)| Some(self.heights[self.index(at + step * sweep)?] - fall))
            .fold(self.heights[index], f32::max);
        self.heights[index] = height;
    }

    fn index(&self, cell: IVec2) -> Option<usize> {
        let at = cell - self.first;
        (at.cmpge(IVec2::ZERO).all() && at.cmplt(self.size).all())
            .then(|| (at.y * self.size.x + at.x) as usize)
    }

    /// The height the eye keeps over at `at`, blended from the four cells round it; none past the
    /// map.
    pub(crate) fn height_m(&self, at: Vec3) -> Option<f32> {
        let from_centres = at.xz() / CELL_M - Vec2::splat(0.5);
        let share = from_centres - from_centres.floor();
        let cell = from_centres.floor().as_ivec2();
        let corner = |x, z| Some(self.heights[self.index(cell + IVec2::new(x, z))?]);
        let north = mix(corner(0, 0)?, corner(1, 0)?, share.x);
        let south = mix(corner(0, 1)?, corner(1, 1)?, share.x);
        Some(mix(north, south, share.y))
    }
}

/// The height the eye keeps `outside_m` before a wall whose top is at `top_m`: what the map would
/// hold there if it had read the wall.
pub(crate) fn height_beside_m(top_m: f32, outside_m: f32) -> f32 {
    top_m + ROOM_M - SLOPE * outside_m
}

fn cell_of(at: Vec3) -> IVec2 {
    (at.xz() / CELL_M).floor().as_ivec2()
}

/// What a map is made of: the standing parts of the city and the crowns of the shown tall garden
/// plants.
#[derive(Clone, Default, PartialEq)]
struct Scenery {
    parts: Vec<PartFile>,
    crowns: Vec<Crown>,
}

/// The height map as far as it has been read.
#[derive(Resource, Default)]
pub(crate) struct CoverMap {
    standing: Option<HeightMap>,
    /// Made with the map; none where the last reading failed or found no island.
    ground: Option<Ground>,
    reading: Option<Task<Result<Read, CoverError>>>,
    /// Only a change since the last request, including changes while a reading runs.
    pending: Option<Scenery>,
    /// The last request, shared with the worker. Compare the crowns only on scenery changes.
    read: Option<Arc<Scenery>>,
    /// Whether the gardens have spawned what they put in a part's place and not yet shown it.
    gardens_arriving: bool,
    /// Roots of city modules and their replacements. A removed root no longer has a path.
    modules: Vec<Entity>,
    /// The bed whose crowns are in the latest scenery. It can remain visible
    /// after losing GardenRoot while the next bed is being planted.
    shown_bed: Option<(Entity, GlobalTransform)>,
    /// Replacement modules whose visibility can change without a new bed.
    switches: Vec<Entity>,
    #[cfg(test)]
    crown_scans: usize,
}

impl CoverMap {
    pub(crate) fn standing(&self) -> Option<&HeightMap> {
        self.standing.as_ref()
    }

    /// Whether no reading runs or is due: the map stands, or has been given up.
    pub(crate) fn settled(&self) -> bool {
        self.reading.is_none() && self.read.is_some() && self.pending.is_none()
    }

    fn note(&mut self, now: Scenery) {
        self.pending = (self.read.as_deref() != Some(&now)).then_some(now);
    }

    /// The ground under an eye that is clear of the city. None while other parts stand than it was
    /// made of, and for an eye that may be inside something.
    pub(crate) fn ground_seen_from(&self, eye: Vec3) -> Option<&Ground> {
        let parts_were_read = self.read.as_ref().is_some_and(|read| {
            self.pending
                .as_ref()
                .is_none_or(|now| read.parts == now.parts)
        });
        let clear = self
            .standing()?
            .height_m(eye)
            .is_none_or(|height_m| eye.y >= height_m - CLEAR_WITHIN_M);
        self.ground
            .as_ref()
            .filter(|_| self.reading.is_none() && parts_were_read && clear)
    }
}

struct Read {
    map: HeightMap,
    ground: Option<Ground>,
    triangles: usize,
    seconds: f32,
}

/// The module a part's file draws in full detail: a module of the city, or what the gardens put in
/// its place.
fn detail_module<'a>(path: &'a AssetPath) -> Option<&'a str> {
    let folder = match path.source().as_str()? {
        "city" => "modules/detail/",
        "gardens" => "replacements/detail/",
        _ => return None,
    };
    path.path().to_str()?.strip_prefix(folder)
}

/// What the ground is read from: the opaque faces of the island and of its seams, a part of their
/// own that is cut out of it. Alone, either has gaps where the other lies.
#[derive(Default)]
struct Island {
    faces: Vec<ground::Face>,
    /// None until the island itself is read: its seams alone are no ground.
    origin_m: Option<f32>,
}

impl Island {
    /// Takes the part's faces if it is one of the two, in whichever order they come. None where the
    /// part cannot be read.
    fn take(
        &mut self,
        part: &AssetPath,
        glb: &PartModel<'_>,
        placed: Affine3A,
        turning: &TurningParts,
    ) -> Option<()> {
        match detail_module(part) {
            Some("island.glb") => self.origin_m = Some(placed.translation.y),
            Some("island-seams.glb") => {}
            _ => return Some(()),
        }
        self.gather(ground::island_faces(glb, placed, turning)?);
        Some(())
    }

    /// The fewer faces move in with the more: the island has millions, its seams a small share.
    fn gather(&mut self, mut faces: Vec<ground::Face>) {
        if self.faces.len() < faces.len() {
            std::mem::swap(&mut self.faces, &mut faces);
        }
        self.faces.reserve_exact(faces.len());
        self.faces.append(&mut faces);
    }

    fn ground(&self, city_foot_m: f32) -> Option<Ground> {
        Ground::of(&self.faces, self.origin_m?, city_foot_m)
    }
}

fn is_replacement(path: &AssetPath) -> bool {
    path.source().as_str() == Some("gardens") && detail_module(path).is_some()
}

/// Whether a part of this file goes into the map: the full-detail modules, less the understory's
/// shrubs and the plumes.
fn is_mapped_module(path: &AssetPath) -> bool {
    detail_module(path)
        .is_some_and(|name| !(name.starts_with("understory") || name.contains("plume")))
}

/// Whether faces of this material hold the eye: masonry, metal, glass and trees do.
fn holds_the_eye(material: &str) -> bool {
    let named = material.split('.').next().unwrap_or(material);
    let kind = named.rsplit(" | ").next().unwrap_or(named).to_lowercase();
    !LOW_PLANTS.contains(&named) && !PASSED_THROUGH.iter().any(|word| kind.contains(word))
}

/// Whether this is the mesh of a single plant, no cell's soil. The hanging ones and the vines of
/// the pillars count too: they keep the eye out of their leaves and hardly raise the map.
fn is_single_plant(path: &AssetPath) -> bool {
    path.source().as_str() == Some("gardens")
        && path.path().starts_with("species")
        && path
            .path()
            .file_stem()
            .and_then(|stem| stem.to_str())
            .is_some_and(|species| !is_soil_sheet(species))
}

/// The crown that holds the eye over the garden mesh of this file, if its plant is tall.
fn tall_crown(path: &AssetPath, bounds: &Aabb, placed: &GlobalTransform) -> Option<Crown> {
    let scale = placed.scale();
    let is_tall = 2.0 * bounds.half_extents.y * scale.y >= TALL_PLANT_M;
    (is_tall && is_single_plant(path))
        .then(|| Crown::of(&bending_tree_bounds(bounds, scale), placed.affine()))
}

/// A space round an axis cut into slices of one thickness from `low` up, each as wide as the
/// farthest of the faces in it.
struct Slices {
    low: f32,
    thickness: f32,
    radii: Vec<f32>,
}

impl Slices {
    fn of(triangles: &[Triangle], axis: Dir3) -> Option<Self> {
        let (low, high) = triangles
            .iter()
            .flatten()
            .map(|corner| corner.dot(*axis))
            .fold((f32::MAX, f32::MIN), |(low, high), along| {
                (low.min(along), high.max(along))
            });
        if low > high {
            return None;
        }
        let count = ((high - low) / SLICE_M).ceil().max(1.0);
        let mut slices = Self {
            low,
            thickness: (high - low) / count,
            radii: vec![0.0; count as usize],
        };
        for &[a, b, c] in triangles {
            for edge in [[a, b], [b, c], [c, a]] {
                slices.widen(edge, axis);
            }
        }
        Some(slices)
    }

    fn slice_of(&self, along: f32) -> usize {
        let from_low = ((along - self.low) / self.thickness).max(0.0);
        (from_low as usize).min(self.radii.len() - 1)
    }

    fn floor_of(&self, slice: usize) -> f32 {
        self.low + slice as f32 * self.thickness
    }

    /// Widens every slice the edge runs through to the farthest point of the edge inside it. The
    /// distance from the axis is convex, so no point of a face lies farther than its edges do.
    fn widen(&mut self, [from, to]: [Vec3; 2], axis: Dir3) {
        let (start, end) = (from.dot(*axis), to.dot(*axis));
        let (first, last) = (self.slice_of(start.min(end)), self.slice_of(start.max(end)));
        for slice in first..=last {
            let shares = if first == last {
                [0.0, 1.0]
            } else {
                [slice, slice + 1]
                    .map(|floor| ((self.floor_of(floor) - start) / (end - start)).clamp(0.0, 1.0))
            };
            for share in shares {
                let away = from.lerp(to, share).reject_from_normalized(*axis).length();
                self.radii[slice] = self.radii[slice].max(away);
            }
        }
    }

    /// The outline of the slices stacked on each other, as (distance from the axis, along it), from
    /// the axis round to the axis.
    fn outline(&self) -> Vec<Vec2> {
        let steps = self.radii.iter().enumerate().flat_map(|(slice, &radius)| {
            [slice, slice + 1].map(|floor| Vec2::new(radius, self.floor_of(floor)))
        });
        let top = self.floor_of(self.radii.len());
        std::iter::once(Vec2::new(0.0, self.low))
            .chain(steps)
            .chain(std::iter::once(Vec2::new(0.0, top)))
            .collect()
    }
}

/// The faces round the space the triangles sweep over a whole turn about `axis` through the origin:
/// never inside it, and no longer along the axis than they are.
fn swept_by_a_turn(triangles: &[Triangle], axis: Dir3) -> Vec<Triangle> {
    let Some(slices) = Slices::of(triangles, axis) else {
        return Vec::new();
    };
    let (right, up) = axis.any_orthonormal_pair();
    let step = TAU / f32::from(SIDES);
    let outward = (step / 2.0).cos().recip();
    let corner = |point: Vec2, side: u16| {
        let (sin, cos) = (f32::from(side % SIDES) * step).sin_cos();
        *axis * point.y + (right * cos + up * sin) * point.x * outward
    };
    slices
        .outline()
        .windows(2)
        .flat_map(|ends| {
            let (from, to) = (ends[0], ends[1]);
            (0..SIDES).flat_map(move |side| {
                let [a, b] = [corner(from, side), corner(from, side + 1)];
                let [c, d] = [corner(to, side + 1), corner(to, side)];
                [[a, b, c], [c, d, a]]
            })
        })
        .collect()
}

/// What a part's faces are read from.
struct Model<'a> {
    binary: &'a [u8],
    turning: &'a TurningParts,
}

impl Model<'_> {
    fn add_node(
        &self,
        node: &gltf::Node,
        parent: Affine3A,
        triangles: &mut Vec<Triangle>,
    ) -> Option<()> {
        match node.name().and_then(|name| self.turning.axis_of(name)) {
            Some(axis) => self.add_turning_node(node, axis, parent, triangles),
            None => {
                let local = Mat4::from_cols_array_2d(&node.transform().matrix());
                let standing = parent * Affine3A::from_mat4(local);
                self.add_faces_under(node, standing, triangles)
            }
        }
    }

    /// Adds what the node and its children draw, the node's own frame standing as `standing`.
    fn add_faces_under(
        &self,
        node: &gltf::Node,
        standing: Affine3A,
        triangles: &mut Vec<Triangle>,
    ) -> Option<()> {
        let mesh = node
            .mesh()
            .filter(|mesh| mesh.name().is_none_or(is_in_the_height_map));
        for primitive in mesh.into_iter().flat_map(|mesh| mesh.primitives()) {
            add_primitive(&primitive, self.binary, standing, triangles)?;
        }
        for child in node.children() {
            self.add_node(&child, standing, triangles)?;
        }
        Some(())
    }

    /// Adds the space the node sweeps about its origin. A turning node below it has swept its own
    /// by the time this one turns it. The game writes its turn over the node's own rotation, so the
    /// space takes the node in both ways: with that rotation and without.
    fn add_turning_node(
        &self,
        node: &gltf::Node,
        axis: Dir3,
        parent: Affine3A,
        triangles: &mut Vec<Triangle>,
    ) -> Option<()> {
        let mut drawn = Vec::new();
        self.add_faces_under(node, Affine3A::IDENTITY, &mut drawn)?;
        let (translation, rotation, scale) = node.transform().decomposed();
        let [translation, scale] = [translation, scale].map(Vec3::from);
        let own = Quat::from_array(rotation);
        let scaled = drawn.iter().map(|face| face.map(|corner| corner * scale));
        let mut posed: Vec<Triangle> = scaled.clone().collect();
        if own != Quat::IDENTITY {
            posed.extend(scaled.map(|face| face.map(|corner| own * corner)));
        }
        let origin = parent * Affine3A::from_translation(translation);
        triangles.extend(
            swept_by_a_turn(&posed, axis)
                .into_iter()
                .map(|face| face.map(|corner| origin.transform_point3(corner))),
        );
        Some(())
    }
}

/// Keep the large binary chunk in the file buffer while both grids read it.
/// Gltf::from_slice would copy that chunk into an owned Vec for each part.
struct PartModel<'a> {
    document: gltf::Document,
    binary: std::borrow::Cow<'a, [u8]>,
}

impl<'a> PartModel<'a> {
    fn parse(bytes: &'a [u8]) -> Option<Self> {
        let glb = gltf::Glb::from_slice(bytes).ok()?;
        let json = gltf::json::deserialize::from_slice(&glb.json).ok()?;
        Some(Self {
            document: gltf::Document::from_json(json).ok()?,
            binary: glb.bin?,
        })
    }

    fn scene(&self) -> Option<gltf::Scene<'_>> {
        self.document
            .default_scene()
            .or_else(|| self.document.scenes().next())
    }
}

/// Adds the faces that hold the eye, including the sweep of turning nodes.
fn add_faces<'a>(
    bytes: &'a [u8],
    placed: Affine3A,
    turning: &TurningParts,
    triangles: &mut Vec<Triangle>,
) -> Option<PartModel<'a>> {
    let glb = PartModel::parse(bytes)?;
    let model = Model {
        binary: &glb.binary,
        turning,
    };
    let scene = glb.scene()?;
    for node in scene.nodes() {
        model.add_node(&node, placed, triangles)?;
    }
    Some(glb)
}

fn add_primitive(
    primitive: &gltf::Primitive,
    binary: &[u8],
    placed: Affine3A,
    triangles: &mut Vec<Triangle>,
) -> Option<()> {
    let holds = primitive.material().name().is_none_or(holds_the_eye);
    if primitive.mode() != gltf::mesh::Mode::Triangles || !holds {
        return Some(());
    }
    append_faces(primitive, binary, placed, triangles, |face| face)
}

/// Transform each vertex once and append directly to the map or the island's faces.
fn append_faces<T>(
    primitive: &gltf::Primitive,
    binary: &[u8],
    placed: Affine3A,
    faces: &mut Vec<T>,
    face: impl Fn(Triangle) -> T,
) -> Option<()> {
    let reader = primitive.reader(|buffer| (buffer.index() == 0).then_some(binary));
    let points: Vec<_> = reader
        .read_positions()?
        .map(|point| placed.transform_point3(Vec3::from(point)))
        .collect();
    if let Some(indices) = primitive.indices() {
        let mut order = reader.read_indices()?.into_u32();
        faces.reserve(indices.count() / 3);
        for _ in 0..indices.count() / 3 {
            let mut next = || points.get(order.next()? as usize).copied();
            faces.push(face([next()?, next()?, next()?]));
        }
    } else {
        faces.extend(points.as_chunks::<3>().0.iter().copied().map(face));
    }
    Some(())
}

/// A standing part of the city: the file it was loaded from and where it stands.
#[derive(Clone, PartialEq)]
struct PartFile {
    path: AssetPath<'static>,
    placed: Affine3A,
    digest: Option<String>,
}

/// What a standing part is told by.
type Standing = (
    Entity,
    &'static WorldAssetRoot,
    &'static GlobalTransform,
    Option<&'static Visibility>,
    Has<HiddenByGardens>,
    Option<&'static ModuleDigest>,
);

/// The part as the map takes it: none where the gardens have hidden it, or have not yet shown what
/// they put in another's place.
fn part_file(
    root: &WorldAssetRoot,
    placed: &GlobalTransform,
    shown: Option<&Visibility>,
    hidden: bool,
    digest: Option<&ModuleDigest>,
) -> Option<PartFile> {
    let path = root.0.path().filter(|path| is_mapped_module(path))?;
    let waits = is_replacement(path) && shown == Some(&Visibility::Hidden);
    (!hidden && !waits).then(|| PartFile {
        path: path.without_label().into_owned(),
        placed: placed.affine(),
        digest: digest.map(|digest| digest.0.clone()),
    })
}

/// The standing parts in one order, however the world holds them.
fn standing_parts(standing: &Query<Standing>) -> Vec<PartFile> {
    let mut parts: Vec<PartFile> = standing
        .iter()
        .filter_map(|(_, root, placed, shown, hidden, digest)| {
            part_file(root, placed, shown, hidden, digest)
        })
        .collect();
    parts.sort_by_cached_key(|part| part.path.to_string());
    parts
}

/// The city shows at most one outdoor bed. Its cells are complete before
/// the swap, even when the previous bed is removed over several frames.
#[derive(SystemParam)]
struct Plants<'w, 's> {
    beds: Query<'w, 's, (Entity, &'static Visibility, &'static GlobalTransform), With<GardenBed>>,
    children: Query<'w, 's, &'static Children, Without<InHouse>>,
    meshes: Query<
        'w,
        's,
        (&'static Mesh3d, &'static Aabb, &'static GlobalTransform),
        With<GardenDecoration>,
    >,
    shown: Query<'w, 's, Ref<'static, Visibility>>,
}

impl Plants<'_, '_> {
    fn shown_bed(&self) -> Option<(Entity, GlobalTransform)> {
        self.beds.iter().find_map(|(bed, shown, transform)| {
            (*shown != Visibility::Hidden).then_some((bed, *transform))
        })
    }

    fn crowns(&self, bed: Entity) -> Vec<Crown> {
        let Ok(cells) = self.children.get(bed) else {
            return Vec::new();
        };
        let mut crowns = Vec::new();
        // Direct children without plants (distant shapes), greenhouse
        // cells and shadow-only meshes do not hold the camera up.
        for plants in self.children.iter_many(cells).flatten() {
            for (mesh, bounds, placed) in self.meshes.iter_many(plants).flatten() {
                if let Some(crown) = mesh
                    .0
                    .path()
                    .and_then(|path| tall_crown(path, bounds, placed))
                {
                    crowns.push(crown);
                }
            }
        }
        crowns.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
        crowns
    }

    fn any_shown_or_hidden(&self, roots: &[Entity]) -> bool {
        roots
            .iter()
            .any(|&root| self.shown.get(root).is_ok_and(|shown| shown.is_changed()))
    }
}

async fn read_file(server: &AssetServer, path: &AssetPath<'static>) -> Result<Vec<u8>, CoverError> {
    let unreadable = |reason: String| CoverError::Unreadable {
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

async fn read_map(
    server: AssetServer,
    scenery: Arc<Scenery>,
    turning: TurningParts,
    folder: Option<std::path::PathBuf>,
) -> Result<Read, CoverError> {
    // Timed here: a battle holds the system that takes the map, not this task.
    let started = Instant::now();
    let mut cache = folder.and_then(|folder| cache::Cache::new(folder, &scenery, &turning));
    if let Some(read) = cache
        .as_ref()
        .and_then(|entries| entries.finished.load(started))
    {
        info!("Home camera map cache: restored heights and ground");
        return Ok(read);
    }

    let before_crowns = cache
        .as_ref()
        .and_then(|entries| entries.before_crowns.as_ref());
    let mut read = if let Some(read) = before_crowns.and_then(|entry| entry.load(started)) {
        info!("Home camera map cache: restored parts and ground before applying crowns");
        read
    } else {
        let read = read_parts(&server, &scenery.parts, &turning, &mut cache).await?;
        if let Some(entry) = cache
            .as_ref()
            .and_then(|entries| entries.before_crowns.as_ref())
        {
            entry.save(&read);
        }
        read
    };
    read.map = read.map.finish(&scenery.crowns)?;
    if let Some(entries) = cache {
        entries.finished.save(&read);
    }
    read.seconds = started.elapsed().as_secs_f32();
    Ok(read)
}

/// Build the unsmoothed grid. A file that no longer matches its launch digest
/// disqualifies both entries, even if the remaining models are still valid.
async fn read_parts(
    server: &AssetServer,
    parts: &[PartFile],
    turning: &TurningParts,
    cache: &mut Option<cache::Cache>,
) -> Result<Read, CoverError> {
    let mut faces = Vec::new();
    let mut map = HeightMap::default();
    let mut city_foot_m = f32::MAX;
    let mut triangles = 0;
    let mut island = Island::default();
    for part in parts {
        faces.clear();
        let bytes = read_file(server, &part.path).await?;
        // A file replaced after the release check must never populate the old key.
        if cache.is_some() && !cache::matches_file(part, &bytes) {
            *cache = None;
        }
        let malformed = || CoverError::Malformed {
            file: part.path.to_string(),
        };
        let glb = add_faces(&bytes, part.placed, turning, &mut faces).ok_or_else(malformed)?;
        island
            .take(&part.path, &glb, part.placed, turning)
            .ok_or_else(malformed)?;
        triangles += faces.len();
        city_foot_m = city_foot_m.min(map.add_part(&faces)?);
    }
    info!(
        "Home camera map scratch: capacity for {} triangles across {triangles} total",
        faces.capacity()
    );
    drop(faces);
    let ground = island.ground(city_foot_m);
    Ok(Read {
        map,
        ground,
        triangles,
        seconds: 0.0,
    })
}

type ChangedModule = (
    With<ModuleDigest>,
    Or<(Changed<GlobalTransform>, Changed<ModuleDigest>)>,
);

/// What may change which parts stand and which tall plants are shown over them.
#[derive(SystemParam)]
struct Changes<'w, 's> {
    state: Option<Res<'w, State<AppState>>>,
    parts: Query<'w, 's, (Entity, &'static WorldAssetRoot), Changed<WorldAssetRoot>>,
    moved: Query<'w, 's, (), ChangedModule>,
    unpinned: RemovedComponents<'w, 's, ModuleDigest>,
    hidden: Query<'w, 's, (), Added<HiddenByGardens>>,
    parts_gone: RemovedComponents<'w, 's, WorldAssetRoot>,
    given_back: RemovedComponents<'w, 's, HiddenByGardens>,
}

impl Changes<'_, '_> {
    /// Whether anything did since this was last asked.
    fn any(&mut self, modules: &[Entity]) -> bool {
        // Residents gain and lose a scene as the eye moves. Only a city module coming,
        // going or changing its file warrants another look at the standing parts.
        let changed = self.parts.iter().any(|(entity, root)| {
            root.0.path().and_then(detail_module).is_some() || modules.contains(&entity)
        });
        // Every reader is drained, so that none tells its news a second time.
        let gone = self.unpinned.read().count()
            + self
                .parts_gone
                .read()
                .filter(|entity| modules.contains(entity))
                .count()
            + self.given_back.read().count();
        // A battle stops the systems here, its removals are forgotten, and Settings can still take
        // the gardens away there.
        let came_back = self.state.as_ref().is_some_and(|state| state.is_changed());
        gone > 0 || came_back || changed || !self.moved.is_empty() || !self.hidden.is_empty()
    }
}

/// Keeps what stands now and which tall plants are shown, for a map to take.
fn note_the_scenery(
    mut cover: ResMut<CoverMap>,
    mut changes: Changes,
    standing: Query<Standing>,
    plants: Plants,
) {
    let bed = plants.shown_bed();
    // Always drain removals, even on a swap. Hidden planting and teardown
    // must not rescan the old or the newly visible bed.
    if !changes.any(&cover.modules)
        && bed == cover.shown_bed
        && !plants.any_shown_or_hidden(&cover.switches)
    {
        return;
    }
    let crowns = match bed {
        None => Vec::new(),
        Some(_) if bed == cover.shown_bed => cover
            .pending
            .as_ref()
            .or(cover.read.as_deref())
            .map(|scenery| scenery.crowns.clone())
            .unwrap_or_default(),
        Some((root, _)) => {
            #[cfg(test)]
            {
                cover.crown_scans += 1;
            }
            let start = Instant::now();
            let crowns = plants.crowns(root);
            info!(
                "Home camera crowns: {} from the visible bed in {:.2} ms",
                crowns.len(),
                start.elapsed().as_secs_f64() * 1000.
            );
            crowns
        }
    };
    cover.shown_bed = bed;
    let mut switches = Vec::new();
    let mut arriving = false;
    cover.modules.clear();
    for (entity, root, _, shown, ..) in &standing {
        let Some(path) = root.0.path().filter(|path| detail_module(path).is_some()) else {
            continue;
        };
        cover.modules.push(entity);
        if is_replacement(path) {
            switches.push(entity);
            arriving |= shown == Some(&Visibility::Hidden);
        }
    }
    cover.gardens_arriving = arriving;
    cover.switches = switches;
    cover.note(Scenery {
        parts: standing_parts(&standing),
        crowns,
    });
}

/// Reads the city once it stands, and again when other parts or other tall plants do.
fn start_reading(
    mut cover: ResMut<CoverMap>,
    server: Option<Res<AssetServer>>,
    turning: Res<TurningParts>,
    city: super::CityWait,
) {
    // Switching layouts can temporarily expose the original modules before
    // replacements exist. Keep the last map until planting or refusal settles.
    let waits = cover.standing.is_some() && (cover.gardens_arriving || city.first_picture_held());
    if waits || cover.reading.is_some() || cover.settled() {
        return;
    }
    let Some(server) = server else {
        return;
    };
    let scenery = Arc::new(cover.pending.take().unwrap_or_default());
    cover.read = Some(scenery.clone());
    if scenery.parts.is_empty() {
        warn!("Home camera map: the roof boxes stay, no standing part of the city is solid");
        return;
    }
    info!(
        "Home camera map: reading {} parts; until it stands the roof boxes, or the last map, hold \
         the eye",
        scenery.parts.len()
    );
    let task = AsyncComputeTaskPool::get().spawn(read_map(
        server.clone(),
        scenery,
        turning.clone(),
        cache::folder(&server),
    ));
    cover.reading = Some(task);
}

fn finish_reading(mut cover: ResMut<CoverMap>) {
    // Polling alone changes no ground. Shadow visibility uses the map's change tick.
    let Some(reading) = &mut cover.bypass_change_detection().reading else {
        return;
    };
    let Some(read) = block_on(poll_once(reading)) else {
        return;
    };
    cover.reading = None;
    match read {
        Ok(Read {
            map,
            ground,
            triangles,
            seconds,
        }) => {
            info!(
                "Home camera map: {triangles} triangles, {} x {} cells, read and made in \
                 {seconds:.2} s",
                map.size.x, map.size.y
            );
            if ground.is_none() {
                warn!("Home camera map: no ground of the island, the sun's shadows cost more");
            }
            cover.standing = Some(map);
            cover.ground = ground;
        }
        Err(problem) => {
            warn!("Home camera map: not made, the eye is held as before: {problem}");
            cover.ground = None;
        }
    }
}

/// `camera::add_camera` sets up the `CoverMap` this fills.
pub(super) fn add(app: &mut App) {
    app.add_systems(
        Last,
        (
            note_the_scenery,
            start_reading.run_if(city_ready),
            finish_reading,
        )
            .chain()
            .run_if(in_state(AppState::Home)),
    );
}

/// Maps for the camera's tests.
#[cfg(test)]
mod made {
    use std::path::{Path, PathBuf};

    use serde::Deserialize;

    use super::*;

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

    fn box_faces(low: Vec3, high: Vec3) -> Vec<Triangle> {
        let middle = (low + high) / 2.0;
        Mesh::from(Cuboid::from_size(high - low))
            .triangles()
            .expect("a cuboid has triangles")
            .map(|triangle| triangle.vertices.map(|corner| corner + middle))
            .collect()
    }

    impl CoverMap {
        fn made_of(triangles: &[Triangle]) -> Self {
            Self {
                standing: Some(HeightMap::of(triangles, &[]).expect("faces make a map")),
                read: Some(Arc::default()),
                ..default()
            }
        }

        /// A city that is one island of these faces, with its origin at height 0. All are seen from
        /// both sides.
        pub(crate) fn of_island(faces: &[Triangle]) -> Self {
            let island: Vec<_> = faces.iter().copied().map(ground::made::face).collect();
            let ground = Ground::of(&island, 0.0, 0.0);
            assert!(ground.is_some(), "faces make a ground");
            Self {
                ground,
                ..Self::made_of(faces)
            }
        }

        /// A city whose map cannot be made.
        pub(crate) fn given_up() -> Self {
            Self {
                read: Some(Arc::default()),
                ..default()
            }
        }

        /// A city whose map is being read, and stays so.
        pub(crate) fn still_reading() -> Self {
            Self {
                reading: Some(AsyncComputeTaskPool::get().spawn(std::future::pending())),
                ..Self::given_up()
            }
        }

        /// A map already made of solid boxes, each from its low to its high corner.
        pub(crate) fn of_boxes(boxes: &[([f32; 3], [f32; 3])]) -> Self {
            let faces: Vec<Triangle> = boxes
                .iter()
                .flat_map(|&(low, high)| box_faces(Vec3::from(low), Vec3::from(high)))
                .collect();
            Self::made_of(&faces)
        }

        /// The map of the release installed at `city`, read as the game reads it, its parts
        /// standing `root_m` up as `home/art/city.rs` places them. The gardens are left out.
        pub(crate) fn of_installed_city(city: &Path, root_m: f32) -> Self {
            Self::made_of(&installed_faces(city, root_m))
        }
    }

    /// The faces the map takes of the release at `city`, its parts standing `root_m` up.
    pub(super) fn installed_faces(city: &Path, root_m: f32) -> Vec<Triangle> {
        let turning = TurningParts::shipped();
        let mut faces = Vec::new();
        for (file, placed) in installed_modules(city, root_m) {
            let bytes = std::fs::read(file).unwrap();
            add_faces(&bytes, placed, &turning, &mut faces).unwrap();
        }
        faces
    }

    /// The file of each part of the release at `city` that the map reads, and where it stands.
    pub(super) fn installed_modules(city: &Path, root_m: f32) -> Vec<(PathBuf, Affine3A)> {
        let placement = city.join("threshold");
        let listed = std::fs::read(placement.join("placement.json")).unwrap();
        let listed: Placement = serde_json::from_slice(&listed).unwrap();
        let mapped = listed.parts.into_iter().filter(|part| {
            let path = format!("city://{}", part.detail.file.trim_start_matches("../"));
            is_mapped_module(&AssetPath::parse(&path))
        });
        mapped
            .map(|part| {
                let at = Vec3::Y * root_m + Vec3::from(part.translation);
                let file = placement.join(part.detail.file);
                (file, Affine3A::from_translation(at))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::BTreeMap,
        path::{Path, PathBuf},
    };

    use bevy::{
        asset::io::{AssetSourceBuilder, memory::MemoryAssetReader},
        ecs::system::RunSystemOnce,
        world_serialization::WorldAsset,
    };

    use super::super::art::gardens::{InstalledPlant, installed_plants, swaying_tree_box};
    use super::{
        made::{installed_faces, installed_modules},
        *,
    };

    fn height_at(map: &CoverMap, x: f32, z: f32) -> f32 {
        let map = map.standing().expect("a made map stands");
        map.height_m(Vec3::new(x, 0.0, z)).expect("within the map")
    }

    #[test]
    fn a_thin_wall_across_the_cells_is_in_the_map_all_along_it() {
        let (start, end) = (Vec3::new(0.0, 0.0, 0.0), Vec3::new(20.0, 0.0, 13.0));
        let up = Vec3::Y * 10.0;
        let map = HeightMap::of(
            &[[start, end, end + up], [end + up, start + up, start]],
            &[],
        )
        .unwrap();
        for step in 0..=400_u16 {
            let on_the_wall = start.lerp(end, f32::from(step) / 400.0);
            let height_m = map.height_m(on_the_wall).unwrap();
            assert!(height_m >= 10.0, "{height_m} at {on_the_wall}");
        }
    }

    #[test]
    fn the_map_keeps_room_over_a_block_and_slopes_down_2_m_a_metre_round_it() {
        let map = CoverMap::of_boxes(&[([0.0, 0.0, 0.0], [4.0, 8.0, 4.0])]);
        let top_m = 8.0 + ROOM_M;
        assert!((height_at(&map, 2.0, 2.0) - top_m).abs() < 1e-3);
        for (x, z, away_m) in [(7.0, 2.0, 3.0_f32), (2.0, -3.0, 3.0), (7.0, 8.0, 5.0)] {
            let expected = top_m - SLOPE * away_m;
            let height_m = height_at(&map, x, z);
            assert!(
                (height_m - expected).abs() < 1.2,
                "{height_m} at ({x}, {z})"
            );
        }
    }

    #[test]
    fn past_the_map_there_is_no_height() {
        let map = CoverMap::of_boxes(&[([0.0, 0.0, 0.0], [4.0, 8.0, 4.0])]);
        let far = Vec3::X * (4.0 + BEYOND_M + 1.0);
        assert_eq!(map.standing().unwrap().height_m(far), None);
    }

    #[test]
    fn a_map_of_nothing_or_of_parts_far_apart_is_refused() {
        assert!(matches!(HeightMap::of(&[], &[]), Err(CoverError::Nothing)));
        let far_apart = [Vec3::ZERO, Vec3::X, Vec3::new(1e5, 0.0, 1e5)];
        assert!(matches!(
            HeightMap::of(&[far_apart], &[]),
            Err(CoverError::TooWide)
        ));
    }

    #[test]
    fn streamed_parts_and_crowns_match_a_single_grid_cell_for_cell() {
        let faces = [
            [Vec3::ZERO, Vec3::X, Vec3::Y * 4.0],
            [Vec3::new(-8., -3., 1.), Vec3::new(-6., 0., 2.), Vec3::Y],
            [Vec3::new(0., 5., -8.), Vec3::new(1., 5., -7.), Vec3::Y],
            [Vec3::new(6., 9., 7.), Vec3::new(7., 8., 7.), Vec3::Y],
        ];
        let crown = Crown {
            middle: [10., 4., -12.],
            radius_m: 2.,
            half_height_m: 9.,
        };
        let mut streamed = HeightMap::default();
        let mut foot = f32::MAX;
        for part in faces.chunks(1) {
            foot = foot.min(streamed.add_part(part).unwrap());
        }
        assert_eq!(streamed.add_part(&[]).unwrap(), f32::MAX);
        assert_eq!(foot, -3.0, "crowns do not lower the island");
        let actual = streamed.finish(&[crown]).unwrap();

        // The original algorithm allocated the entire extent before raising any cell,
        // and checked all eight neighbours even in the middle of the grid.
        let mut expected = HeightMap::default();
        expected
            .include(faces.iter().flatten().copied().chain(crown.corners()))
            .unwrap();
        for face in faces {
            expected.raise(face);
        }
        expected.raise_over(&crown);
        for height in &mut expected.heights {
            *height += ROOM_M;
        }
        let falls = PASSED.map(|step| step.as_vec2().length() * CELL_M * SLOPE);
        for index in 0..expected.heights.len() {
            expected.lean_on_neighbours(index, 1, &falls);
        }
        for index in (0..expected.heights.len()).rev() {
            expected.lean_on_neighbours(index, -1, &falls);
        }
        assert_eq!(actual.first, expected.first);
        assert_eq!(actual.size, expected.size);
        assert!(
            actual
                .heights
                .iter()
                .zip(expected.heights)
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
    }

    #[test]
    fn the_grid_limit_holds_across_individually_small_parts() {
        let mut map = HeightMap::default();
        map.add_part(&[[Vec3::ZERO; 3]]).unwrap();
        let distant = [Vec3::new(10_000., 0., 10_000.); 3];
        assert!(matches!(map.add_part(&[distant]), Err(CoverError::TooWide)));
    }

    #[test]
    fn masonry_glass_and_trees_hold_the_eye_and_water_shrubs_flowers_and_vines_do_not() {
        for material in [
            "Basalt",
            "Houses | Lime.015",
            "Houses | Amber glass.001",
            "Laboratory · lightly smoked glass",
            "Grove | Olive",
            "Canopy | Pine",
            "Gardens | Evergreen",
            "Houses | Gardens | Myrtle",
            "Garden",
        ] {
            assert!(holds_the_eye(material), "{material}");
        }
        for material in [
            "Canopy | Heather",
            "Houses | Myrtle.002",
            "Houses | Citron",
            "Houses | Ivory flower",
            "Gardens | Wisteria",
            "Grove | Lilac",
            "Canal | Sedge",
            "RC17 | vine",
            "Vapour | Condensation",
            "R8 | Rooted ivy",
            "Promenade | Myrtle",
            "Rim | Ivory",
            "Water",
        ] {
            assert!(!holds_the_eye(material), "{material}");
        }
    }

    #[test]
    fn the_full_detail_modules_are_mapped_but_for_the_understory_and_the_plumes() {
        let mapped = |path: &'static str| is_mapped_module(&AssetPath::parse(path));
        assert!(mapped("city://modules/detail/island.glb#Scene0"));
        assert!(mapped("city://modules/detail/grove-3-0.glb"));
        assert!(mapped("city://modules/detail/planting.glb"));
        assert!(mapped("gardens://replacements/detail/grove-0-0.glb"));
        for path in [
            "city://modules/distance/island.glb",
            "city://modules/detail/understory.glb",
            "city://modules/detail/rc-73-upper-workshop-plume.glb",
            "city://water/canal.glb",
            "gardens://modules/detail/island.glb",
            "gardens://replacements/distance/grove-0-0.glb",
            "gardens://replacements/detail/understory.glb",
        ] {
            assert!(!mapped(path), "{path}");
        }
    }

    #[test]
    fn only_the_gardens_species_but_their_soil_are_single_plants() {
        let is_plant = |path: &'static str| is_single_plant(&AssetPath::parse(path));
        assert!(is_plant(
            "gardens://species/detail/elder.glb#Mesh0/Primitive0"
        ));
        assert!(is_plant("gardens://species/distance/holm-oak.glb"));
        assert!(!is_plant(
            "gardens://species/detail/bed-earth-p0m2.glb#Mesh0/Primitive0"
        ));
        assert!(!is_plant("gardens://species/distance/bed-moss-m1p0.glb"));
        assert!(!is_plant("gardens://replacements/detail/cypress.glb"));
        assert!(!is_plant("city://species/detail/cypress.glb"));
    }

    #[test]
    fn a_crown_holds_the_eye_as_high_as_the_round_tree_is_under_it() {
        let bounds = Aabb::from_min_max(Vec3::new(-0.5, 0.0, -0.5), Vec3::new(0.5, 1.0, 0.5));
        let placed = Transform::from_xyz(10.0, 1_600.0, 20.0)
            .with_scale(Vec3::new(16.0, 6.0, 16.0))
            .compute_affine();
        let map = HeightMap::of(&[], &[Crown::of(&bounds, placed)]).unwrap();
        let kept_m = |east_m: f32| map.height_m(Vec3::new(10.0 + east_m, 0.0, 20.0)).unwrap();
        // 8 m of crown on each side and 6 m tall, so 4.8 m from the middle it is 5.4 m high.
        for (east_m, top_m) in [(0.0, 6.0), (4.8, 5.4), (-4.8, 5.4)] {
            let over_m = kept_m(east_m) - (1_600.0 + top_m + ROOM_M);
            assert!(
                (0.0..0.2).contains(&over_m),
                "{east_m} m: {over_m} m too high"
            );
        }
        assert!(kept_m(8.0) >= 1_603.0 + ROOM_M);
        assert!(kept_m(12.0) < 1_600.0);
    }

    /// The crowns the map takes of one plant of `species` with its foot at the origin, in the
    /// bounds the gardens give it. `scale` is its mesh's, one unit tall and 0.3 wide.
    fn crowns_of(species: &str, scale: Vec3) -> Vec<Crown> {
        crowns_under((), species, scale)
    }

    /// As `crowns_of`, with `held_by` on what holds the plant under the gardens' root.
    fn crowns_under(held_by: impl Bundle, species: &str, scale: Vec3) -> Vec<Crown> {
        let mut app = reading_app();
        app.init_asset::<Mesh>();
        let mesh = app.world().resource::<AssetServer>().load(format!(
            "gardens://species/detail/{species}.glb#Mesh0/Primitive0"
        ));
        let world = app.world_mut();
        let root = world.spawn(Visibility::Inherited).id();
        let cell = world
            .spawn((ChildOf(root), Visibility::Inherited, held_by))
            .id();
        world.spawn((
            ChildOf(cell),
            Mesh3d(mesh),
            GardenDecoration(species.to_owned()),
            swaying_tree_box(0.15, scale),
            GlobalTransform::from(Transform::from_scale(scale)),
        ));
        world
            .run_system_once(move |plants: Plants| plants.crowns(root))
            .unwrap()
    }

    #[test]
    fn the_soil_of_a_terraced_cell_holds_no_eye_however_high_its_box_is() {
        let sheet = crowns_of("bed-earth-p0m2", Vec3::new(500.0, 99.0, 500.0));
        assert_eq!(sheet, []);
    }

    /// The crowns the map takes of the gardens in `folder`, each no larger than the layout says
    /// its plant is, the wind's bending aside.
    fn installed_crowns(folder: &Path) -> Vec<Crown> {
        let crown_of = |plant: &InstalledPlant| {
            let file = format!("gardens://{}", plant.mesh_file);
            let crown = tall_crown(
                &AssetPath::parse(&file),
                &plant.bounds,
                &plant.placed.into(),
            )?;
            let height_m = 2.0 * crown.half_height_m;
            assert!(height_m < 1.1 * plant.height_m, "{file}: {crown:?}");
            let widest_m = 1.1 * plant.radius_m + 0.06 * height_m;
            assert!(crown.radius_m < widest_m, "{file}: {crown:?}");
            Some(crown)
        };
        installed_plants(folder)
            .iter()
            .filter_map(crown_of)
            .collect()
    }

    /// The map of the city alone and with the gardens.
    struct InstalledMaps {
        bare: HeightMap,
        planted: HeightMap,
    }

    impl InstalledMaps {
        fn heights_m(&self, east: f32, south: f32) -> (f32, f32) {
            let at = Vec3::new(east, 0.0, south);
            let height_m = |map: &HeightMap| map.height_m(at).unwrap();
            (height_m(&self.bare), height_m(&self.planted))
        }

        /// Prints both heights at each place of `AETHERFALL_EYE_PLACES`, a file of lines
        /// `east south`, if it is given.
        fn print_eye_places(&self) {
            let Some(file) = std::env::var_os("AETHERFALL_EYE_PLACES") else {
                return;
            };
            for place in std::fs::read_to_string(file).unwrap().lines() {
                let (east, south) = place.split_once(' ').unwrap();
                let heights_m = self.heights_m(east.parse().unwrap(), south.parse().unwrap());
                println!("eye {place}: {heights_m:?}");
            }
        }
    }

    /// The highest that the crowns may hold the eye at `at`. Their slopes start up to two cells
    /// beside them: one for the edge and one for the blending.
    fn highest_by_crowns(crowns: &[Crown], at: Vec2) -> f32 {
        let by_crown = |crown: &Crown| {
            let middle = Vec3::from(crown.middle);
            let beside_m = at.distance(middle.xz()) - crown.radius_m - 2.0 * CELL_M;
            middle.y + crown.half_height_m + ROOM_M - SLOPE * beside_m.max(0.0)
        };
        crowns.iter().map(by_crown).fold(f32::MIN, f32::max)
    }

    /// Of the release in `AETHERFALL_CITY_DIR` and the gardens beside it. It looks at the middles
    /// of cells: between them a wall's slope and a crown's are blended, higher than either.
    #[test]
    #[ignore = "slow: reads and maps an installed city release"]
    fn in_the_installed_city_a_tall_plant_lifts_the_eye_by_its_own_crown_alone() {
        let city = std::env::var_os("AETHERFALL_CITY_DIR").expect("AETHERFALL_CITY_DIR");
        let city = PathBuf::from(city);
        let crowns = installed_crowns(&city.with_file_name("gardens"));
        let faces = installed_faces(&city, 0.0);
        let maps = InstalledMaps {
            bare: HeightMap::of(&faces, &[]).unwrap(),
            planted: HeightMap::of(&faces, &crowns).unwrap(),
        };
        maps.print_eye_places();
        let (mut free, mut near) = (0, 0);
        for (east, south) in (-480_i16..480)
            .step_by(7)
            .flat_map(|east| (-370_i16..370).step_by(7).map(move |south| (east, south)))
        {
            let at = Vec2::new(east.into(), south.into()) + Vec2::splat(CELL_M / 2.0);
            let (bare_m, planted_m) = maps.heights_m(at.x, at.y);
            let highest_m = highest_by_crowns(&crowns, at);
            if highest_m <= bare_m {
                assert_eq!(planted_m, bare_m, "no tall plant near {at}");
                free += 1;
            } else {
                assert!(
                    (bare_m..=highest_m + 0.01).contains(&planted_m),
                    "{at}: {planted_m} m, not between {bare_m} and {highest_m}"
                );
                near += 1;
            }
        }
        println!(
            "{} crowns; {free} places free of them, {near} near one",
            crowns.len()
        );
        assert!(free > 1_000 && near > 1_000);
    }

    /// The map of one cypress 15 m tall with a crown 6 m wide.
    fn map_of_a_cypress() -> HeightMap {
        HeightMap::of(&[], &crowns_of("cypress", Vec3::new(20.0, 15.0, 20.0))).unwrap()
    }

    #[test]
    fn a_plant_of_any_kind_holds_the_eye_from_2_m_up() {
        for (height_m, taken) in [(1.9, 0), (2.0, 1), (6.0, 1)] {
            let crowns = crowns_of("elder", Vec3::new(8.0, height_m, 8.0));
            assert_eq!(crowns.len(), taken, "{height_m} m tall");
        }
    }

    #[test]
    fn a_tall_plant_in_a_house_leaves_the_map_as_it_is() {
        let crowns = crowns_under(InHouse(Vec3::ZERO), "elder", Vec3::new(8.0, 6.0, 8.0));
        assert_eq!(crowns, []);
    }

    #[test]
    fn a_narrow_tree_beside_the_eye_does_not_lift_it() {
        // As far as the grove stop's eye stands from its cypress, 4.5 m over the tree's foot.
        let floor_m = map_of_a_cypress().height_m(Vec3::new(11.4, 0.0, 7.7));
        assert!(floor_m.unwrap() < 4.5, "{floor_m:?}");
    }

    #[test]
    fn a_tree_under_the_eye_lifts_it_over_its_crown_as_far_as_the_wind_bends_it() {
        let map = map_of_a_cypress();
        let kept_m = |east_m: f32| map.height_m(Vec3::new(east_m, 0.0, 0.0)).unwrap();
        assert!((kept_m(0.0) - (15.0 + ROOM_M)).abs() < 0.1);
        // Its 3 m of crown and 0.8 m of bending: as high as the round tree, half its height at the
        // rim.
        for (east_m, top_m) in [(2.0, 13.8), (3.0, 12.0), (3.7, 9.0)] {
            let floor_m = kept_m(east_m);
            assert!(floor_m >= top_m + ROOM_M, "{east_m}: {floor_m}");
        }
    }

    /// One triangle drawn twice, as masonry and as a shrub, 10 m east of its root node.
    fn small_glb() -> Vec<u8> {
        glb_of(r#"[{"translation": [10, 0, 0], "children": [1]}, {"mesh": 0}]"#)
    }

    /// A GLB of these `nodes`, the first its root. Mesh 0 is one triangle with its corners at the
    /// origin, 1 m east and 1 m up, drawn twice: as masonry and as a shrub. Mesh 1 is the same
    /// triangle in glass.
    fn glb_of(nodes: &str) -> Vec<u8> {
        glb_with_mesh_named("wall", nodes)
    }

    fn glb_with_mesh_named(mesh_name: &str, nodes: &str) -> Vec<u8> {
        let mut json = r#"{
            "asset": {"version": "2.0"},
            "scene": 0, "scenes": [{"nodes": [0]}],
            "nodes": NODES,
            "meshes": [{"name": "MESH_NAME", "primitives": [
                {"attributes": {"POSITION": 0}, "indices": 1, "material": 0},
                {"attributes": {"POSITION": 0}, "indices": 1, "material": 1}
            ]}, {"name": "window", "primitives": [
                {"attributes": {"POSITION": 0}, "indices": 1, "material": 2}
            ]}],
            "materials": [
                {"name": "Basalt"}, {"name": "Canopy | Heather"},
                {"name": "Glass", "alphaMode": "BLEND"}
            ],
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
        .replace("NODES", nodes)
        .replace("MESH_NAME", mesh_name)
        .into_bytes();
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

    fn nothing_turns() -> TurningParts {
        TurningParts::about(&[])
    }

    fn assert_same_grids(expected: &Read, actual: &Read) {
        assert_eq!(expected.ground, actual.ground);
        assert_eq!(expected.triangles, actual.triangles);
        assert_eq!(expected.map.first, actual.map.first);
        assert_eq!(expected.map.size, actual.map.size);
        assert_eq!(expected.map.heights.len(), actual.map.heights.len());
        assert!(
            expected
                .map
                .heights
                .iter()
                .zip(&actual.map.heights)
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
    }

    /// An app whose city and gardens are the files put into the reader.
    fn city_in_memory() -> (App, MemoryAssetReader) {
        let files = MemoryAssetReader::default();
        let mut app = App::new();
        for name in ["city", "gardens"] {
            let source = files.clone();
            app.register_asset_source(
                name,
                AssetSourceBuilder::new(move || Box::new(source.clone())),
            );
        }
        app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()));
        (app, files)
    }

    #[test]
    fn a_checked_scene_can_reopen_both_grids_without_decoding_the_model_again() {
        use sha2::{Digest, Sha256};

        let scratch = crate::tests::Scratch::new("camera-cache");
        let glb = small_glb();
        let (app, files) = city_in_memory();
        let server = app.world().resource::<AssetServer>();
        let path = AssetPath::from("city://modules/detail/island.glb");
        let grove = AssetPath::from("gardens://replacements/detail/grove.glb");
        files.root.insert_asset(path.path(), glb.clone());
        files.root.insert_asset(grove.path(), glb.clone());
        let mut scenery = Scenery {
            parts: [path.clone(), grove.clone()]
                .into_iter()
                .map(|path| PartFile {
                    path,
                    placed: Affine3A::IDENTITY,
                    digest: Some(format!("{:x}", Sha256::digest(&glb))),
                })
                .collect(),
            crowns: crowns_of("cypress", Vec3::new(1.0, 15.0, 3.0)),
        };
        let read = |scene: &Scenery, turning| {
            block_on(read_map(
                server.clone(),
                Arc::new(scene.clone()),
                turning,
                Some(scratch.0.clone()),
            ))
        };
        let fresh = read(&scenery, nothing_turns()).unwrap();
        assert!(fresh.ground.is_some());
        assert_eq!(fresh.triangles, 2);
        assert_eq!(scenery.crowns.len(), 1);
        let mut changed = scenery.clone();
        // Move the tree beyond the old grid and lower it. Reusing the finished
        // map would retain both its old crown and the slope leading up to it.
        changed.crowns[0].middle[0] -= 80.0;
        changed.crowns[0].middle[1] -= 2.0;
        let reference = block_on(read_map(
            server.clone(),
            Arc::new(changed.clone()),
            nothing_turns(),
            None,
        ))
        .unwrap();
        assert_ne!(fresh.map.first, reference.map.first);
        files.root.remove_asset(path.path()).unwrap();
        files.root.remove_asset(grove.path()).unwrap();
        // A corrupt intermediate grid cannot spoil a finished hit or supply
        // a different planting when there are no models to rebuild it from.
        let parts = scratch.0.join("camera-garden-parts.bin");
        let saved = std::fs::read(&parts).unwrap();
        std::fs::write(&parts, b"interrupted").unwrap();
        assert_same_grids(&fresh, &read(&scenery, nothing_turns()).unwrap());
        assert!(read(&changed, nothing_turns()).is_err());
        std::fs::write(&parts, saved).unwrap();
        let replanted = read(&changed, nothing_turns()).expect("reuse the unchanged parts");
        assert_same_grids(&reference, &replanted);
        assert_same_grids(&fresh, &read(&scenery, nothing_turns()).unwrap());

        assert!(read(&scenery, TurningParts::about(&[("wheel", Vec3::Z)])).is_err());
        scenery.parts[0].placed.translation.x += 1.0;
        assert!(read(&scenery, nothing_turns()).is_err());
        scenery.parts[0].placed = Affine3A::IDENTITY;
        scenery.parts[0].digest = Some("0".repeat(64));
        assert!(read(&scenery, nothing_turns()).is_err());
        // If a file changes after the pin check we can use its geometry now, but
        // may never keep that geometry under the digest of the earlier file.
        files.root.insert_asset(path.path(), glb.clone());
        files.root.insert_asset(grove.path(), glb);
        assert!(read(&scenery, nothing_turns()).is_ok());
        files.root.remove_asset(path.path()).unwrap();
        assert!(read(&scenery, nothing_turns()).is_err());
        scenery.parts[0].digest = None;
        assert!(read(&scenery, nothing_turns()).is_err());
    }

    #[test]
    fn both_grids_read_the_binary_chunk_in_place() {
        let bytes = small_glb();
        let model = PartModel::parse(&bytes).unwrap();
        let original = gltf::Gltf::from_slice(&bytes).unwrap().blob.unwrap();
        assert_eq!(model.binary.as_ref(), original.as_slice());
        assert!(bytes.as_ptr_range().contains(&model.binary.as_ptr()));
    }

    #[test]
    fn a_part_with_an_invalid_mesh_reference_is_refused() {
        let bytes = glb_of(r#"[{"mesh": 9}]"#);
        assert!(PartModel::parse(&bytes).is_none());
    }

    #[test]
    fn a_parts_file_gives_its_masonry_where_the_part_stands() {
        let mut triangles = Vec::new();
        let placed = Affine3A::from_translation(Vec3::new(0.0, 1_600.0, 0.0));
        add_faces(&small_glb(), placed, &nothing_turns(), &mut triangles).unwrap();
        let expected = [
            [10.0, 1_600.0, 0.0],
            [11.0, 1_600.0, 0.0],
            [10.0, 1_601.0, 0.0],
        ];
        assert_eq!(triangles, [expected.map(Vec3::from)]);
    }

    #[test]
    fn of_a_lanterns_levels_the_far_one_alone_is_read() {
        let faces_of = |mesh_name: &str| {
            let glb = glb_with_mesh_named(mesh_name, r#"[{"mesh": 0}]"#);
            let mut faces = Vec::new();
            add_faces(&glb, Affine3A::IDENTITY, &nothing_turns(), &mut faces).unwrap();
            faces.len()
        };

        assert_eq!(faces_of("stair-lantern-near"), 0);
        assert_eq!(faces_of("stair-lantern-middle"), 0);
        assert_eq!(faces_of("stair-lantern-far"), 1);
    }

    #[test]
    fn a_file_cut_short_is_refused_rather_than_read_in_part() {
        let bytes = small_glb();
        for cut in [&bytes[..bytes.len() - 8], b"glTF".as_slice()] {
            let mut triangles = Vec::new();
            let read = add_faces(cut, Affine3A::IDENTITY, &nothing_turns(), &mut triangles);
            assert!(read.is_none());
        }
    }

    /// The degrees of a whole turn, `step_deg` apart.
    fn a_whole_turn(axis: Vec3, step_deg: u16) -> impl Iterator<Item = Quat> {
        (0..360)
            .step_by(usize::from(step_deg))
            .map(move |degrees: u16| {
                Quat::from_axis_angle(axis.normalize(), f32::from(degrees).to_radians())
            })
    }

    /// Points spread over a triangle, its corners among them.
    fn points_of([a, b, c]: Triangle) -> impl Iterator<Item = Vec3> {
        const STEPS: u8 = 2;
        (0..=STEPS).flat_map(move |i| {
            (0..=STEPS - i).map(move |j| {
                let share = |part: u8| f32::from(part) / f32::from(STEPS);
                a + (b - a) * share(i) + (c - a) * share(j)
            })
        })
    }

    /// A band 0.3 m wide inside the circle of `radius_m` in the plane of `right` and `up`.
    fn ring(radius_m: f32, right: Vec3, up: Vec3) -> Vec<Triangle> {
        const PIECES: u8 = 24;
        let at = |piece: u8, radius_m: f32| {
            let (sin, cos) = (f32::from(piece) / f32::from(PIECES) * TAU).sin_cos();
            (right * cos + up * sin) * radius_m
        };
        let inner_m = radius_m - 0.3;
        (0..PIECES)
            .flat_map(|piece| {
                let [a, b] = [at(piece, radius_m), at(piece + 1, radius_m)];
                let [c, d] = [at(piece + 1, inner_m), at(piece, inner_m)];
                [[a, b, c], [c, d, a]]
            })
            .collect()
    }

    fn upright_ring() -> Vec<Triangle> {
        ring(8.0, Vec3::X, Vec3::Y)
    }

    /// Lying, its far side 30 degrees up.
    fn tilted_ring() -> Vec<Triangle> {
        let tilt = Quat::from_rotation_x(30_f32.to_radians());
        ring(8.0, Vec3::X, tilt * Vec3::NEG_Z)
    }

    fn moved(triangles: &[Triangle], to: Vec3) -> Vec<Triangle> {
        triangles
            .iter()
            .map(|face| face.map(|corner| corner + to))
            .collect()
    }

    /// The highest of the faces straight over or under `at`.
    fn top_over(faces: &[Triangle], at: Vec3) -> Option<f32> {
        faces
            .iter()
            .filter_map(|&[a, b, c]| {
                let (ab, ac, ap) = (b.xz() - a.xz(), c.xz() - a.xz(), at.xz() - a.xz());
                let area = ab.perp_dot(ac);
                if area.abs() < 1e-6 {
                    return None;
                }
                let (u, v) = (ap.perp_dot(ac) / area, ab.perp_dot(ap) / area);
                let inside = u >= -1e-3 && v >= -1e-3 && u + v <= 1.0 + 1e-3;
                inside.then_some(a.y + (b.y - a.y) * u + (c.y - a.y) * v)
            })
            .reduce(f32::max)
    }

    /// No point of the faces, turned by any of `turns`, stands over the top of `swept`.
    fn assert_covers(swept: &[Triangle], faces: &[Triangle], turns: impl Iterator<Item = Quat>) {
        for turn in turns {
            for point in faces.iter().flat_map(|&face| points_of(face)) {
                let turned = turn * point;
                let top = top_over(swept, turned);
                assert!(
                    top.is_some_and(|top| top >= turned.y - 0.02),
                    "{turned} over {top:?}"
                );
            }
        }
    }

    fn highest(faces: &[Triangle]) -> f32 {
        faces
            .iter()
            .flatten()
            .fold(f32::MIN, |top, corner| top.max(corner.y))
    }

    #[test]
    fn an_upright_ring_sweeps_a_ball_that_covers_every_turn_of_it() {
        let ring = upright_ring();
        let swept = swept_by_a_turn(&ring, Dir3::Y);
        assert_covers(&swept, &ring, a_whole_turn(Vec3::Y, 9));
        assert!(highest(&swept) <= 8.0 + 1e-3, "{}", highest(&swept));
        let near_the_equator = top_over(&swept, Vec3::new(0.0, 0.0, 7.9)).unwrap();
        assert!(near_the_equator < 2.0, "{near_the_equator}");
    }

    #[test]
    fn a_tilted_ring_sweeps_a_slice_of_a_ball_and_not_the_flat_disc_of_one_pose() {
        let ring = tilted_ring();
        let swept = swept_by_a_turn(&ring, Dir3::Y);
        assert_covers(&swept, &ring, a_whole_turn(Vec3::Y, 9));
        let its_height_m = 8.0 * 30_f32.to_radians().sin();
        assert!((highest(&swept) - its_height_m).abs() < 1e-3);
        let low_side = top_over(&swept, Vec3::new(0.0, 0.0, 7.9)).unwrap();
        assert!(low_side > highest(&ring) * 0.2, "{low_side}");
    }

    #[test]
    fn a_wheel_in_a_wall_sweeps_no_further_out_of_the_wall_than_it_stands() {
        let wheel: Vec<Triangle> = [-0.2, 0.2]
            .into_iter()
            .flat_map(|south| moved(&ring(3.0, Vec3::X, Vec3::Y), Vec3::Z * south))
            .collect();
        let swept = swept_by_a_turn(&wheel, Dir3::Z);
        assert_covers(&swept, &wheel, a_whole_turn(Vec3::Z, 9));
        for corner in swept.iter().flatten() {
            assert!(corner.z.abs() <= 0.2 + 1e-4, "{corner}");
            assert!(corner.truncate().length() <= 3.0 * 1.01, "{corner}");
        }
    }

    /// The eyes of views 5 m from focuses on the ground round a ring 10 m up, each lifted over the
    /// map as the camera lifts an eye at rest.
    fn eyes_five_metres_from_their_focus(map: &HeightMap) -> Vec<Vec3> {
        let focuses = [
            Vec3::ZERO,
            Vec3::new(4.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, -7.0),
            Vec3::new(9.0, 0.0, 9.0),
            Vec3::new(-12.0, 0.0, 0.0),
        ];
        let views = focuses.into_iter().flat_map(|focus| {
            (0..360).step_by(30).flat_map(move |yaw_deg: u16| {
                [12.0_f32, 45.0, 86.0].map(|pitch_deg| {
                    let yaw = f32::from(yaw_deg).to_radians();
                    let pitch = pitch_deg.to_radians();
                    let back = Vec3::new(
                        pitch.cos() * yaw.sin(),
                        pitch.sin(),
                        pitch.cos() * yaw.cos(),
                    );
                    focus + back * 5.0
                })
            })
        });
        views
            .map(|eye| {
                let floor_m = map.height_m(eye).expect("within the map");
                eye.with_y(eye.y.max(floor_m))
            })
            .collect()
    }

    #[test]
    fn an_eye_5_m_from_its_focus_stays_outside_a_ring_at_every_angle_of_its_turn() {
        let centre = Vec3::Y * 10.0;
        for ring in [upright_ring(), tilted_ring()] {
            let swept = moved(&swept_by_a_turn(&ring, Dir3::Y), centre);
            let map = HeightMap::of(&swept, &[]).unwrap();
            let eyes = eyes_five_metres_from_their_focus(&map);
            for turn in a_whole_turn(Vec3::Y, 5) {
                for point in ring.iter().flat_map(|&face| points_of(face)) {
                    let turned = turn * point + centre;
                    for &eye in &eyes {
                        let beside = eye.xz().distance(turned.xz()) >= CELL_M;
                        assert!(beside || eye.y > turned.y, "eye {eye}, ring at {turned}");
                    }
                }
            }
        }
    }

    /// The faces a GLB of these `nodes` gives the map when the nodes `arm` and `wheel` turn.
    fn faces_with_arm_and_wheel(nodes: &str) -> Vec<Triangle> {
        let turning = TurningParts::about(&[("arm", Vec3::Y), ("wheel", Vec3::Z)]);
        let mut faces = Vec::new();
        add_faces(&glb_of(nodes), Affine3A::IDENTITY, &turning, &mut faces).unwrap();
        faces
    }

    /// The corners of mesh 0.
    const MESH: Triangle = [Vec3::ZERO, Vec3::X, Vec3::Y];

    #[test]
    fn a_node_inside_a_turning_node_is_swept_by_its_own_turn_and_then_by_its_parents() {
        let swept = faces_with_arm_and_wheel(
            r#"[{"name": "arm", "translation": [0, 5, 0], "children": [1]},
                {"name": "wheel", "translation": [4, 0, 0], "scale": [2, 2, 2], "mesh": 0}]"#,
        );
        for arm in a_whole_turn(Vec3::Y, 15) {
            let turned: Vec<Triangle> = a_whole_turn(Vec3::Z, 15)
                .map(|wheel| {
                    MESH.map(|corner| {
                        Vec3::Y * 5.0 + arm * (Vec3::X * 4.0 + wheel * (corner * 2.0))
                    })
                })
                .collect();
            assert_covers(&swept, &turned, std::iter::once(Quat::IDENTITY));
        }
        let top = highest(&swept);
        assert!((6.999..7.02).contains(&top), "{top}");
    }

    #[test]
    fn of_the_levels_under_a_turning_node_the_far_one_alone_is_swept() {
        let turning = TurningParts::about(&[("wheel", Vec3::Z)]);
        let swept = |mesh_name: &str, nodes: &str| {
            let glb = glb_with_mesh_named(mesh_name, nodes);
            let mut faces = Vec::new();
            add_faces(&glb, Affine3A::IDENTITY, &turning, &mut faces).unwrap();
            faces
        };
        let as_a_child = r#"[{"name": "wheel", "children": [1]}, {"mesh": 0}]"#;
        let as_its_own = swept("wheel", r#"[{"name": "wheel", "mesh": 0}]"#);

        assert!(!as_its_own.is_empty());
        assert_eq!(swept("flywheel-far", as_a_child), as_its_own);
        assert!(swept("flywheel-near", as_a_child).is_empty());
        assert!(swept("flywheel-middle", as_a_child).is_empty());
    }

    #[test]
    fn a_turning_nodes_own_rotation_and_the_game_writing_over_it_are_both_covered() {
        // Three times as tall, then a quarter turn about east that lays it flat towards the south.
        let swept = faces_with_arm_and_wheel(
            r#"[{"name": "arm", "scale": [1, 3, 1], "rotation": [0.70710677, 0, 0, 0.70710677],
                 "mesh": 0}]"#,
        );
        for own in [Quat::IDENTITY, Quat::from_rotation_x(TAU / 4.0)] {
            let posed = [MESH.map(|corner| own * (corner * Vec3::new(1.0, 3.0, 1.0)))];
            assert_covers(&swept, &posed, a_whole_turn(Vec3::Y, 15));
        }
    }

    #[test]
    fn a_model_without_a_listed_node_gives_the_faces_it_gives_when_nothing_turns() {
        let [mut listed, mut unlisted] = [Vec::new(), Vec::new()];
        for (turning, faces) in [
            (TurningParts::shipped(), &mut listed),
            (nothing_turns(), &mut unlisted),
        ] {
            add_faces(&small_glb(), Affine3A::IDENTITY, &turning, faces).unwrap();
        }
        assert_eq!(listed, unlisted);
    }

    fn reading_app() -> App {
        let mut app = App::new();
        app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
            .init_resource::<CoverMap>()
            .insert_resource(nothing_turns());
        app
    }

    #[test]
    fn a_city_with_no_solid_part_is_given_up_once_instead_of_waited_for() {
        let mut app = reading_app();
        app.world_mut().run_system_once(start_reading).unwrap();
        let cover = app.world().resource::<CoverMap>();
        assert!(cover.standing().is_none() && cover.reading.is_none());
        assert!(cover.read.as_deref() == Some(&Scenery::default()));
    }

    /// A city of an island and a grove, and the gardens ready to take the grove's place: their
    /// replacement, and a cypress under their root, both still hidden.
    struct Gardens {
        app: App,
        grove: Entity,
        replacement: Entity,
        planting: Entity,
    }

    impl Gardens {
        fn planted() -> Self {
            let mut app = reading_app();
            app.init_asset::<WorldAsset>()
                .init_asset::<Mesh>()
                .add_systems(Update, (note_the_scenery, start_reading).chain());
            let server = app.world().resource::<AssetServer>().clone();
            let part = |path: &'static str, shown: Visibility| {
                (
                    WorldAssetRoot(server.load(path)),
                    GlobalTransform::IDENTITY,
                    shown,
                )
            };
            let world = app.world_mut();
            world.spawn(part(
                "city://modules/detail/island.glb#Scene0",
                Visibility::Inherited,
            ));
            let grove = world
                .spawn(part(
                    "city://modules/detail/grove-0-0.glb#Scene0",
                    Visibility::Inherited,
                ))
                .id();
            let replacement = world
                .spawn(part(
                    "gardens://replacements/detail/grove-0-0.glb#Scene0",
                    Visibility::Hidden,
                ))
                .id();
            let planting = world
                .spawn((
                    GardenBed::fixture(),
                    Visibility::Hidden,
                    GlobalTransform::IDENTITY,
                ))
                .id();
            let cell = world.spawn((ChildOf(planting), Visibility::Inherited)).id();
            let cypress = server.load("gardens://species/detail/cypress.glb#Mesh0/Primitive0");
            world.spawn((
                ChildOf(cell),
                Mesh3d(cypress),
                GardenDecoration("cypress".to_owned()),
                Aabb::from_min_max(Vec3::NEG_ONE, Vec3::ONE),
                GlobalTransform::IDENTITY,
            ));
            Self {
                app,
                grove,
                replacement,
                planting,
            }
        }

        /// What the gardens do in one frame when they show themselves.
        fn show(&mut self) {
            let world = self.app.world_mut();
            for entity in [self.replacement, self.planting] {
                world.entity_mut(entity).insert(Visibility::Inherited);
            }
            world.entity_mut(self.grove).insert(HiddenByGardens {
                had: Visibility::Inherited,
            });
        }

        /// What Gardens Off does.
        fn uproot(&mut self) {
            let world = self.app.world_mut();
            for entity in [self.replacement, self.planting] {
                world.entity_mut(entity).despawn();
            }
            world.entity_mut(self.grove).remove::<HiddenByGardens>();
        }

        /// What a reading that starts this frame takes: its files and how many crowns.
        /// The reading is then finished.
        fn reading(&mut self) -> Option<(Vec<String>, usize)> {
            self.app.update();
            let cover = self.app.world().resource::<CoverMap>();
            cover.reading.as_ref()?;
            let read = cover.read.as_ref().expect("a reading takes something");
            let files = read
                .parts
                .iter()
                .map(|part| part.path.to_string())
                .collect();
            let taken = (files, read.crowns.len());
            while self.app.world().resource::<CoverMap>().reading.is_some() {
                self.app
                    .world_mut()
                    .run_system_once(finish_reading)
                    .unwrap();
                std::thread::yield_now();
            }
            Some(taken)
        }

        fn assert_reads(&mut self, files: [&str; 2], crowns_taken: usize) {
            let (read, crowns) = self.reading().expect("a change is read");
            assert_eq!(read, files);
            assert_eq!(crowns, crowns_taken);
            for _ in 0..3 {
                assert_eq!(self.reading(), None, "read twice");
            }
        }
    }

    const ORIGINALS: [&str; 2] = [
        "city://modules/detail/grove-0-0.glb",
        "city://modules/detail/island.glb",
    ];
    const REPLACED: [&str; 2] = [
        "city://modules/detail/island.glb",
        "gardens://replacements/detail/grove-0-0.glb",
    ];

    #[test]
    fn a_changed_pin_or_placement_invalidates_a_settled_map() {
        let mut gardens = Gardens::planted();
        gardens.assert_reads(ORIGINALS, 0);
        let entity = gardens.grove;
        gardens
            .app
            .world_mut()
            .entity_mut(entity)
            .insert(ModuleDigest("a".repeat(64)));
        gardens.assert_reads(ORIGINALS, 0);
        gardens
            .app
            .world_mut()
            .entity_mut(entity)
            .insert(GlobalTransform::from_xyz(0., 3., 0.));
        gardens.assert_reads(ORIGINALS, 0);
        gardens
            .app
            .world_mut()
            .entity_mut(entity)
            .remove::<ModuleDigest>();
        gardens.assert_reads(ORIGINALS, 0);
    }

    #[test]
    fn a_change_during_a_reading_is_kept_unless_the_original_scenery_returns() {
        let mut gardens = Gardens::planted();
        gardens.app.update();
        let pending_crowns = |app: &App| {
            let cover = app.world().resource::<CoverMap>();
            assert!(cover.reading.is_some());
            cover.pending.as_ref().map(|scenery| scenery.crowns.len())
        };
        assert_eq!(pending_crowns(&gardens.app), None);
        gardens.show();
        gardens.app.update();
        assert_eq!(pending_crowns(&gardens.app), Some(1));
        gardens.uproot();
        gardens.app.update();
        assert_eq!(pending_crowns(&gardens.app), None);
    }

    #[test]
    fn only_a_newly_shown_bed_scans_its_outdoor_plants() {
        let mut gardens = Gardens::planted();
        let scans = |app: &App| app.world().resource::<CoverMap>().crown_scans;
        gardens.assert_reads(ORIGINALS, 0);
        assert_eq!(scans(&gardens.app), 0);
        gardens.show();
        gardens.assert_reads(REPLACED, 1);
        let world = gardens.app.world_mut();
        let next = world
            .spawn((
                GardenBed::fixture(),
                Visibility::Hidden,
                GlobalTransform::IDENTITY,
            ))
            .id();
        let cell = world.spawn(ChildOf(next)).id();
        let mesh = world
            .resource::<AssetServer>()
            .load("gardens://species/detail/cypress.glb#Mesh0/Primitive0");
        for x in [2., 4.] {
            world.spawn((
                ChildOf(cell),
                Mesh3d(mesh.clone()),
                GardenDecoration("cypress".to_owned()),
                Aabb::from_min_max(Vec3::NEG_ONE, Vec3::ONE),
                GlobalTransform::from_xyz(x, 0., 0.),
            ));
        }
        // A module change while both beds exist still uses the old crowns.
        world
            .entity_mut(gardens.replacement)
            .insert(ModuleDigest("a".repeat(64)));
        gardens.assert_reads(REPLACED, 1);
        assert_eq!(scans(&gardens.app), 1);
        let world = gardens.app.world_mut();
        world
            .entity_mut(gardens.planting)
            .remove::<GardenBed>()
            .insert(Visibility::Hidden);
        world.entity_mut(next).insert(Visibility::Inherited);
        gardens.assert_reads(REPLACED, 2);
        gardens.app.world_mut().despawn(gardens.planting);
        assert_eq!(gardens.reading(), None);
        assert_eq!(scans(&gardens.app), 2);
        gardens
            .app
            .world_mut()
            .entity_mut(next)
            .insert(Visibility::Hidden);
        gardens.assert_reads(REPLACED, 0);
        assert_eq!(scans(&gardens.app), 2);
    }

    #[test]
    fn a_garden_root_leaving_without_a_building_change_removes_its_crowns() {
        let mut gardens = Gardens::planted();
        gardens.show();
        gardens.assert_reads(REPLACED, 1);
        gardens.app.world_mut().despawn(gardens.planting);
        gardens.assert_reads(REPLACED, 0);
    }

    #[test]
    fn a_residents_rig_coming_and_going_leaves_the_camera_map_untouched() {
        let mut gardens = Gardens::planted();
        gardens.show();
        gardens.assert_reads(REPLACED, 1);
        let changed = |app: &App| app.world().resource_ref::<CoverMap>().last_changed();
        let settled = changed(&gardens.app);
        let world = gardens.app.world_mut();
        let scene = world
            .resource::<AssetServer>()
            .load("models/residents/person.glb#Scene0");
        let rig = world
            .spawn((WorldAssetRoot(scene), GlobalTransform::IDENTITY))
            .id();
        gardens.app.update();
        assert_eq!(changed(&gardens.app), settled);
        gardens.app.world_mut().despawn(rig);
        gardens.app.update();
        assert_eq!(changed(&gardens.app), settled);
    }

    #[test]
    fn changing_a_modules_file_in_place_and_removing_it_both_update_the_map() {
        let mut gardens = Gardens::planted();
        gardens.show();
        gardens.assert_reads(REPLACED, 1);
        let world = gardens.app.world_mut();
        let server = world.resource::<AssetServer>().clone();
        let scene = server.load("models/residents/person.glb#Scene0");
        world
            .entity_mut(gardens.replacement)
            .insert(WorldAssetRoot(scene));
        let island = String::from("city://modules/detail/island.glb");
        assert_eq!(gardens.reading(), Some((vec![island.clone()], 1)));

        let scene = server.load("gardens://replacements/detail/grove-0-0.glb#Scene0");
        gardens
            .app
            .world_mut()
            .entity_mut(gardens.replacement)
            .insert(WorldAssetRoot(scene));
        gardens.assert_reads(REPLACED, 1);
        gardens.app.world_mut().despawn(gardens.replacement);
        assert_eq!(gardens.reading(), Some((vec![island], 1)));
    }

    #[test]
    fn with_the_gardens_on_what_they_hide_is_left_out_and_back_when_they_go() {
        let mut gardens = Gardens::planted();
        gardens.assert_reads(ORIGINALS, 0);
        gardens.show();
        gardens.assert_reads(REPLACED, 1);
        gardens.uproot();
        gardens.assert_reads(ORIGINALS, 0);
    }

    /// It comes and goes with the camera.
    #[test]
    fn what_only_throws_a_trees_shadow_starts_no_reading() {
        let mut gardens = Gardens::planted();
        gardens.show();
        gardens.assert_reads(REPLACED, 1);
        let world = gardens.app.world_mut();
        let cypress = "gardens://species/detail/cypress.glb#Mesh0/Primitive0";
        let cypress = world.resource::<AssetServer>().load::<Mesh>(cypress);
        let cell = world.get::<Children>(gardens.planting).unwrap()[0];
        let stand_in = world
            .spawn((
                ChildOf(cell),
                Mesh3d(cypress),
                Aabb::from_min_max(Vec3::NEG_ONE, Vec3::ONE),
                GlobalTransform::from_xyz(5.0, 0.0, 5.0),
            ))
            .id();
        assert_eq!(gardens.reading(), None, "read as it came");

        gardens.app.world_mut().despawn(stand_in);
        assert_eq!(gardens.reading(), None, "read as it went");
    }

    #[test]
    fn changing_plant_budgets_waits_for_the_new_layout_before_reading_the_city() {
        use crate::home::art::city::stand_in::hold_first_picture;

        let mut gardens = Gardens::planted();
        gardens.show();
        gardens.assert_reads(REPLACED, 1);
        gardens.app.world_mut().resource_mut::<CoverMap>().standing = small_island().standing;
        // Switching between Auto and Ultra briefly shows the original modules
        // before any replacement exists. The last fitted map can still hold the eye.
        hold_first_picture(&mut gardens.app, true);
        gardens.uproot();
        assert_eq!(gardens.reading(), None, "read the temporary city");
        assert_eq!(gardens.reading(), None);
        // Off or a refusal ends the hold and now the originals really are needed.
        hold_first_picture(&mut gardens.app, false);
        gardens.assert_reads(ORIGINALS, 0);
    }

    #[test]
    fn while_the_gardens_fit_the_last_map_holds_and_it_stays_until_the_next_one_stands() {
        let mut gardens = Gardens::planted();
        let last = CoverMap::of_boxes(&[([0.0, 0.0, 0.0], [4.0, 8.0, 4.0])]).standing;
        gardens.app.world_mut().resource_mut::<CoverMap>().standing = last;
        assert_eq!(gardens.reading(), None);
        gardens.show();
        gardens.assert_reads(REPLACED, 1);
        // That reading found no files, so the last map is still the one that stands.
        assert!(
            gardens
                .app
                .world()
                .resource::<CoverMap>()
                .standing()
                .is_some()
        );
    }

    /// An island 20 m square with its top at 8 m.
    fn small_island() -> CoverMap {
        let corner = |x: f32, z: f32| Vec3::new(x, 8.0, z);
        CoverMap::of_island(&[
            [corner(0.0, 0.0), corner(0.0, 20.0), corner(20.0, 20.0)],
            [corner(20.0, 20.0), corner(20.0, 0.0), corner(0.0, 0.0)],
        ])
    }

    #[test]
    fn only_an_eye_clear_of_the_city_sees_its_ground() {
        let cover = small_island();
        let kept_m = 8.0 + ROOM_M;
        for (eye, sees) in [
            (Vec3::new(10.0, kept_m, 10.0), true),
            (Vec3::new(10.0, kept_m - 0.3, 10.0), true),
            (Vec3::new(10.0, kept_m - 0.5, 10.0), false),
            (Vec3::new(10.0, -5.0, 10.0), false),
            (Vec3::new(10_000.0, -5.0, 10.0), true),
        ] {
            assert_eq!(cover.ground_seen_from(eye).is_some(), sees, "{eye}");
        }
        assert!(CoverMap::given_up().ground_seen_from(Vec3::Y).is_none());
    }

    #[test]
    fn the_ground_counts_only_for_the_parts_it_was_read_from() {
        let eye = Vec3::new(10.0, 50.0, 10.0);
        let mut cover = small_island();
        let mut scenery = Scenery {
            crowns: crowns_of("cypress", Vec3::new(20.0, 15.0, 20.0)),
            ..default()
        };
        cover.note(scenery.clone());
        assert!(
            cover.ground_seen_from(eye).is_some(),
            "plants are no ground"
        );

        scenery.parts.push(PartFile {
            path: AssetPath::from("city://modules/detail/island.glb"),
            placed: Affine3A::IDENTITY,
            digest: None,
        });
        cover.note(scenery);
        assert!(cover.ground_seen_from(eye).is_none(), "another part stands");
    }

    #[test]
    fn a_reading_that_fails_takes_the_ground_away_and_leaves_the_map() {
        let mut app = reading_app();
        let task = AsyncComputeTaskPool::get().spawn(async { Err(CoverError::Nothing) });
        app.insert_resource(CoverMap {
            reading: Some(task),
            ..small_island()
        });
        while app.world().resource::<CoverMap>().reading.is_some() {
            app.world_mut().run_system_once(finish_reading).unwrap();
            std::thread::yield_now();
        }
        let cover = app.world().resource::<CoverMap>();
        assert!(cover.standing().is_some() && cover.ground.is_none());
    }

    #[test]
    fn the_islands_opaque_faces_are_its_ground_and_what_turns_is_not() {
        let turning = TurningParts::about(&[("wheel", Vec3::Z)]);
        let count = |nodes: &str| {
            let bytes = glb_of(nodes);
            let glb = PartModel::parse(&bytes).unwrap();
            let faces = ground::island_faces(&glb, Affine3A::IDENTITY, &turning);
            faces.unwrap().len()
        };
        assert_eq!(count(r#"[{"mesh": 0}]"#), 2);
        assert_eq!(count(r#"[{"name": "wheel", "mesh": 0}]"#), 0);
        let with_glass = r#"[{"mesh": 0, "children": [1]}, {"mesh": 1}]"#;
        assert_eq!(count(with_glass), 2, "a look goes on through glass");
    }

    const ISLAND: &str = "city://modules/detail/island.glb";
    const SEAMS: &str = "city://modules/detail/island-seams.glb";
    // The strips of a plate of rock.
    const WEST: u8 = 0;
    const SEAM: u8 = 1;
    const EAST: u8 = 2;
    const PLATE: [u8; 3] = [WEST, SEAM, EAST];

    /// A GLB of these strips of the plate, each one cell of the ground wide and deep, with its top
    /// 12 m and its underside 4 m over the origin.
    fn plate_of(strips: &[u8]) -> Vec<u8> {
        let faces: Vec<String> = strips
            .iter()
            .flat_map(|&strip| strip_faces(strip))
            .collect();
        let children: Vec<usize> = (1..=faces.len()).collect();
        glb_of(&format!(
            r#"[{{"children": {children:?}}}, {}]"#,
            faces.join(", ")
        ))
    }

    /// The nodes that lay mesh 0's triangle down as the two halves of a strip's top and underside.
    fn strip_faces(strip: u8) -> [String; 4] {
        const WIDE_M: f32 = 8.0;
        let west = f32::from(strip) * WIDE_M;
        let near = |height_m| Vec3::new(west, height_m, 0.0);
        let far = |height_m| Vec3::new(west + WIDE_M, height_m, WIDE_M);
        let [east, south] = [Vec3::X * WIDE_M, Vec3::Z * WIDE_M];
        [
            (near(12.0), south, east),
            (far(12.0), -south, -east),
            (near(4.0), east, south),
            (far(4.0), -east, -south),
        ]
        .map(|(corner, first, second)| {
            let up = first.cross(second).normalize();
            let laid = Mat4::from_cols(
                first.extend(0.0),
                second.extend(0.0),
                up.extend(0.0),
                corner.extend(1.0),
            );
            format!(r#"{{"mesh": 0, "matrix": {:?}}}"#, laid.to_cols_array())
        })
    }

    /// What the game reads from a city of these parts, in this order, each at its own height.
    fn read_of(parts: &[(&'static str, f32, Vec<u8>)]) -> Read {
        let (app, files) = city_in_memory();
        let mut scenery = Scenery::default();
        for (path, height_m, glb) in parts {
            let path = AssetPath::from(*path);
            files.root.insert_asset(path.path(), glb.clone());
            scenery.parts.push(PartFile {
                path,
                placed: Affine3A::from_translation(Vec3::Y * *height_m),
                digest: None,
            });
        }
        let server = app.world().resource::<AssetServer>().clone();
        block_on(read_map(server, Arc::new(scenery), nothing_turns(), None)).unwrap()
    }

    /// Per cell of the ground, east and south, the heights where looks end in it: none where it is
    /// open, one where it is only covered, three where it is trusted as rock.
    fn cells_of(ground: &Ground) -> BTreeMap<(i32, i32), Vec<f32>> {
        let mut bytes = Vec::new();
        ground.encode(&mut bytes);
        let word = |at: usize| -> [u8; 4] { bytes[at..at + 4].try_into().unwrap() };
        let [east, south, wide, deep] = [0, 4, 8, 12].map(|at| i32::from_le_bytes(word(at)));
        let places = (south..south + deep).flat_map(|z| (east..east + wide).map(move |x| (x, z)));
        // The grid's highest and lowest height lie before the cells.
        let mut at = 24;
        places
            .map(|place| {
                let heights = [0, 1, 3][usize::from(bytes[at])];
                let first = at + 1;
                at = first + 4 * heights;
                let ends = (0..heights).map(|n| f32::from_le_bytes(word(first + 4 * n)));
                (place, ends.collect())
            })
            .collect()
    }

    #[test]
    fn an_island_with_its_seams_in_a_file_of_their_own_keeps_its_ground_cell_for_cell() {
        let whole = read_of(&[(ISLAND, 0.0, plate_of(&PLATE))]);
        let whole_ground = whole.ground.unwrap();
        let rock = vec![12.0, 4.0, 12.0];
        assert_eq!(cells_of(&whole_ground)[&(1, 0)], rock, "the seam's cell");

        let island = (ISLAND, 0.0, plate_of(&[WEST, EAST]));
        let seams = (SEAMS, 0.0, plate_of(&[SEAM]));
        for parts in [
            [seams.clone(), island.clone()],
            [island.clone(), seams.clone()],
        ] {
            let cut = read_of(&parts);
            assert_eq!(cut.triangles, whole.triangles, "{} first", parts[0].0);
            assert_eq!(
                cut.ground.as_ref(),
                Some(&whole_ground),
                "{} first",
                parts[0].0
            );
        }

        let alone = read_of(&[island]).ground.unwrap();
        assert!(cells_of(&alone)[&(1, 0)].is_empty(), "a gap at the seam");
        assert!(read_of(&[seams]).ground.is_none(), "seams are no island");
    }

    #[test]
    fn the_ground_takes_every_face_of_the_island_and_its_seams_and_no_other_part() {
        let count = |parts: &[(&'static str, &[u8])]| {
            let mut island = Island::default();
            for (path, strips) in parts {
                let bytes = plate_of(strips);
                let glb = PartModel::parse(&bytes).unwrap();
                island
                    .take(
                        &AssetPath::from(*path),
                        &glb,
                        Affine3A::IDENTITY,
                        &nothing_turns(),
                    )
                    .unwrap();
            }
            island.faces.len()
        };
        let whole = count(&[(ISLAND, &PLATE)]);
        assert!(whole > 0);
        assert_eq!(count(&[(SEAMS, &[SEAM]), (ISLAND, &[WEST, EAST])]), whole);
        assert_eq!(count(&[(ISLAND, &[WEST, EAST]), (SEAMS, &[SEAM])]), whole);
        assert_eq!(count(&[("city://modules/detail/cliff.glb", &PLATE)]), 0);
        assert_eq!(
            count(&[("city://modules/distance/island-seams.glb", &PLATE)]),
            0
        );
    }

    #[test]
    fn the_lowest_place_goes_by_the_islands_own_height_whichever_part_comes_first() {
        let island = (ISLAND, 1_000.0, plate_of(&[WEST, EAST]));
        let seams = (SEAMS, 2_000.0, plate_of(&[SEAM]));
        let alone = read_of(std::slice::from_ref(&island)).ground.unwrap();
        for parts in [[seams.clone(), island.clone()], [island, seams]] {
            let ground = read_of(&parts).ground.unwrap();
            assert_eq!(ground.lowest_m(), alone.lowest_m(), "{} first", parts[0].0);
        }
    }

    #[test]
    fn a_city_without_the_seams_part_keeps_the_ground_of_its_island_alone() {
        let bytes = plate_of(&PLATE);
        let faces = ground::island_faces(
            &PartModel::parse(&bytes).unwrap(),
            Affine3A::IDENTITY,
            &nothing_turns(),
        )
        .unwrap();
        let cliff = ("city://modules/detail/cliff.glb", -500.0, small_glb());
        let read = read_of(&[cliff, (ISLAND, 0.0, bytes)]);
        assert_eq!(read.ground, Ground::of(&faces, 0.0, -500.0));
    }

    /// What the ground of a city's detail folder is read from, and that ground.
    struct MeasuredIsland {
        faces: usize,
        /// Of all its faces that hold the eye.
        area_m2: f64,
        ground: Ground,
    }

    impl MeasuredIsland {
        fn in_folder(folder: &Path) -> Self {
            let mut island = Island::default();
            let mut triangles = Vec::new();
            for path in [ISLAND, SEAMS].map(AssetPath::from) {
                let file = folder.join(path.path().file_name().unwrap());
                if !file.is_file() {
                    println!("{} has no {path}", folder.display());
                    continue;
                }
                let bytes = std::fs::read(file).unwrap();
                let placed = Affine3A::IDENTITY;
                let turning = TurningParts::shipped();
                let glb = add_faces(&bytes, placed, &turning, &mut triangles).unwrap();
                island.take(&path, &glb, placed, &turning).unwrap();
            }
            let areas = triangles
                .iter()
                .map(|[a, b, c]| f64::from((b - a).cross(c - a).length()) / 2.0);
            Self {
                faces: island.faces.len(),
                area_m2: areas.sum(),
                ground: island.ground(0.0).expect("the folder holds an island"),
            }
        }
    }

    /// Run by hand with the `modules/detail` folders of a city before and after its seams became a
    /// part of their own, and the number of opaque triangles the city tool added on the way:
    /// `AETHERFALL_ISLAND_BEFORE`, `AETHERFALL_ISLAND_AFTER`, `AETHERFALL_ISLAND_ADDED`.
    #[test]
    #[ignore = "reads two real cities named by environment variables"]
    fn a_real_island_keeps_its_ground_when_its_seams_move_to_a_part_of_their_own() {
        // A cut triangle reaches less far down its slope, so a column's lowest height over it may
        // come out higher: by 0.175 at most in the city this was measured on, in 84 cells.
        const ENDS_WITHIN_M: f32 = 0.25;

        let given =
            |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"));
        let measured = |name: &str| MeasuredIsland::in_folder(Path::new(&given(name)));
        let before = measured("AETHERFALL_ISLAND_BEFORE");
        let after = measured("AETHERFALL_ISLAND_AFTER");
        let added: usize = given("AETHERFALL_ISLAND_ADDED").parse().unwrap();

        let [were, are] = [&before, &after].map(|island| cells_of(&island.ground));
        assert!(were.keys().eq(are.keys()), "another grid");
        let mut moved_too_far = 0;
        for ((place, was), is) in were.iter().zip(are.values()) {
            if was == is {
                continue;
            }
            println!("cell {place:?} ended looks at {was:?}, now at {is:?}");
            let near = |(was, is): (&f32, &f32)| (was - is).abs() <= ENDS_WITHIN_M;
            let same_kind = was.len() == is.len();
            moved_too_far += usize::from(!same_kind || !was.iter().zip(is).all(near));
        }
        println!(
            "{} faces before, {} after; {} m2 before, {} after",
            before.faces, after.faces, before.area_m2, after.area_m2
        );
        assert_eq!(moved_too_far, 0, "cells of another kind or end");
        assert_eq!(after.faces, before.faces + added);
        assert!((after.area_m2 / before.area_m2 - 1.0).abs() < 1e-4);
    }

    #[test]
    fn a_map_that_cannot_be_read_stands_nowhere() {
        let mut app = reading_app();
        let task = AsyncComputeTaskPool::get().spawn(async { Err(CoverError::Nothing) });
        app.world_mut().resource_mut::<CoverMap>().reading = Some(task);
        while app.world().resource::<CoverMap>().reading.is_some() {
            app.world_mut().run_system_once(finish_reading).unwrap();
            std::thread::yield_now();
        }
        assert!(app.world().resource::<CoverMap>().standing().is_none());
    }

    /// The turning nodes of a part's file, each as its axis, where its origin is and its faces
    /// round that origin.
    fn turning_nodes(
        bytes: &[u8],
        placed: Affine3A,
        turning: &TurningParts,
    ) -> Vec<(Dir3, Affine3A, Vec<Triangle>)> {
        let glb = gltf::Gltf::from_slice(bytes).unwrap();
        let model = Model {
            binary: glb.blob.as_deref().unwrap(),
            turning,
        };
        let scene = glb.default_scene().unwrap();
        scene
            .nodes()
            .filter_map(|node| {
                let axis = turning.axis_of(node.name()?)?;
                let (translation, _, scale) = node.transform().decomposed();
                let mut faces = Vec::new();
                let scaled = Affine3A::from_scale(Vec3::from(scale));
                model.add_faces_under(&node, scaled, &mut faces).unwrap();
                assert!(!faces.is_empty(), "{:?} draws nothing", node.name());
                let origin = placed * Affine3A::from_translation(Vec3::from(translation));
                Some((axis, origin, faces))
            })
            .collect()
    }

    #[test]
    #[ignore = "reads the installed city and builds both the streamed and single-buffer maps"]
    fn streamed_city_matches_every_height_of_the_full_mesh() {
        use sha2::{Digest, Sha256};

        let city = PathBuf::from(std::env::var_os("HOME").unwrap())
            .join(".local/share/aetherfall")
            .join(crate::home::art::city::INSTALLED.folder_in_data);
        let turning = TurningParts::shipped();
        let mut streamed = HeightMap::default();
        let mut all = Vec::new();
        let mut largest = 0;
        let mut scene = Scenery::default();
        let mut foot = f32::MAX;
        let mut island = Island::default();
        let mut modules = installed_modules(&city, 1600.0);
        modules.sort_by(|a, b| a.0.cmp(&b.0));
        for (file, placed) in &modules {
            let bytes = std::fs::read(file).unwrap();
            let path = AssetPath::from(format!(
                "city://modules/detail/{}",
                file.file_name().unwrap().to_str().unwrap()
            ));
            let start = all.len();
            let model = add_faces(&bytes, *placed, &turning, &mut all).unwrap();
            island.take(&path, &model, *placed, &turning).unwrap();
            scene.parts.push(PartFile {
                path,
                placed: *placed,
                digest: Some(format!("{:x}", Sha256::digest(&bytes))),
            });
            foot = foot.min(streamed.add_part(&all[start..]).unwrap());
            largest = largest.max(all.len() - start);
        }
        let streamed = streamed.finish(&[]).unwrap();
        let reference = HeightMap::of(&all, &[]).unwrap();
        let ground = island.ground(foot).unwrap();
        let scratch = crate::tests::Scratch::new("cover-cache-installed");
        let entry = cache::Cache::new(scratch.0.clone(), &scene, &turning)
            .unwrap()
            .finished;
        entry.store(&streamed, &ground, all.len()).unwrap();
        let cached = entry.load(Instant::now()).unwrap();
        assert_eq!(cached.triangles, all.len());
        assert_eq!(cached.ground.as_ref(), Some(&ground));
        assert_eq!(cached.map.first, reference.first);
        assert_eq!(cached.map.size, reference.size);
        assert_eq!(cached.map.heights.len(), reference.heights.len());
        assert!(
            cached
                .map
                .heights
                .iter()
                .zip(&reference.heights)
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
        assert_eq!(streamed.first, reference.first);
        assert_eq!(streamed.size, reference.size);
        assert!(
            streamed
                .heights
                .iter()
                .zip(&reference.heights)
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
        println!(
            "{} modules, {} triangles, largest part {largest}, {} identical cells, cached heights and island ground identical",
            modules.len(),
            all.len(),
            streamed.heights.len()
        );
    }

    #[test]
    fn the_installed_halls_and_sphere_stay_under_the_map_as_they_turn() {
        let home = std::env::var_os("HOME").unwrap_or_default();
        let city = std::path::Path::new(&home)
            .join(".local/share/aetherfall")
            .join(crate::home::art::city::INSTALLED.folder_in_data);
        // Written past the capture of the test harness, so that a passing run shows it too.
        let tell = |line: fmt::Arguments| {
            use std::io::Write;
            writeln!(std::io::stderr(), "installed city test: {line}").expect("stderr is open");
        };
        if !city.is_dir() {
            tell(format_args!(
                "NOT RUN, no sealed release at {}",
                city.display()
            ));
            return;
        }
        tell(format_args!("RUNNING on {}", city.display()));
        let turning = TurningParts::shipped();
        let mut faces = Vec::new();
        let mut nodes = Vec::new();
        let turning_modules = installed_modules(&city, 0.0)
            .into_iter()
            .filter(|(file, _)| {
                let module = file.file_stem().and_then(|stem| stem.to_str());
                module
                    .is_some_and(|name| ["north-works", "south-works", "armillary"].contains(&name))
            });
        for (file, placed) in turning_modules {
            let bytes = std::fs::read(file).unwrap();
            add_faces(&bytes, placed, &turning, &mut faces).unwrap();
            nodes.extend(turning_nodes(&bytes, placed, &turning));
        }
        // Both halls' 13 parts, the sphere's four rings, its sun and its cage. What rides on a ring
        // is read with it.
        assert_eq!(nodes.len(), 32, "turning nodes");
        let map = HeightMap::of(&faces, &[]).unwrap();
        for (axis, origin, faces) in nodes {
            for turn in a_whole_turn(*axis, 15) {
                for &corner in faces.iter().flatten() {
                    let turned = origin.transform_point3(turn * corner);
                    let top_m = map.height_m(turned).unwrap();
                    assert!(top_m >= turned.y, "{turned} over {top_m}");
                }
            }
        }
    }
}
