//! The solid stone of the whole city, in the cells of `tools/bake_walk_tiles.py` and its one file
//! of the Weigh House's rooms. The stone round the walker is held and read off the main thread. Where
//! it is not held, a body stops.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    fs::File,
    io::{self, Read},
    mem,
    path::{Path, PathBuf},
};

use bevy::{
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use gt_collision::{BodySize, SolidMesh, SolidMeshError, StepLimits, Stepped};
use serde::Deserialize;
use sha2::{Digest, Sha256};

mod greenhouse;
mod rooms;
#[cfg(test)]
pub(super) mod tests;

use super::super::art::city;
use greenhouse::{Built, Greenhouse, GreenhouseEntry};
use rooms::{Rooms, RoomsEntry};

pub(super) const INDEX: &str = "cells.json";
const FORMAT: &str = "AFCELL01";
const MAX_INDEX_BYTES: u64 = 4 << 20;
/// The bound of `tools/check_walk_tiles.py`, for a cell's file and the rooms' alike.
const MAX_TILE_BYTES: u64 = 64 << 20;
/// One grid for all cells: a cell on a grid of its own would hold a body fast at its border.
const STEPS_PER_UNIT: f32 = 128.0;
const GRID_STEP: f32 = 1.0 / STEPS_PER_UNIT;
/// A corner is three 16-bit numbers.
const CORNER_BYTES: usize = 6;
/// A cell with more corners names them with 32 bits.
const SHORT_CORNERS: usize = 1 << 16;
/// The cells read ahead lie this many cells round the feet: 3 x 3.
const READ_RINGS: i32 = 1;
/// A held cell is kept up to this far, 5 x 5, so that a walk along a border reads nothing twice.
const KEPT_RINGS: u32 = 2;
/// So many tiles at most are read along one line of sight, as many as a walker keeps. A flatter
/// view over more stone finds no place to start.
const TILES_IN_SIGHT: usize = 25;
/// A neighbour is ahead if it lies within 60 degrees of the heading.
const AHEAD_COS: f32 = 0.5;
/// `SolidMesh::step` looks a little past the capsule: its slide's cast and its tread probes. A step
/// down beside a leaning wall may push the body aside by more, up to what it comes down.
const BEYOND_THE_BODY: f32 = 0.1;
/// Shorter pieces would make one picture's way endless work.
const SHORTEST_PIECE: f32 = 0.1;
/// Up to here a corner on the common grid is exact in 32 bits.
const FARTHEST_CORNER: f32 = 65_536.0;
/// A SHA-256 as the index writes it.
const SUM_DIGITS: usize = 64;
/// Stands in the header of a file that belongs to no cell, the rooms' or the greenhouse's.
const NO_CELL: Cell = Cell {
    east: i32::MIN,
    south: i32::MIN,
};

#[cfg(test)]
thread_local! {
    /// The cells this thread gave to `free_off_the_picture`: a test cannot see where memory is
    /// freed.
    static FREED_OFF_THE_PICTURE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A cell's number east and south.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Cell {
    east: i32,
    south: i32,
}

impl Cell {
    fn and_round_it(self, rings: i32) -> impl Iterator<Item = Self> {
        (-rings..=rings).flat_map(move |south| {
            (-rings..=rings).map(move |east| Self {
                east: self.east.saturating_add(east),
                south: self.south.saturating_add(south),
            })
        })
    }

    fn rings_from(self, other: Self) -> u32 {
        self.east
            .abs_diff(other.east)
            .max(self.south.abs_diff(other.south))
    }

    fn direction_from(self, other: Self) -> Vec2 {
        Vec2::new(
            self.east.saturating_sub(other.east) as f32,
            self.south.saturating_sub(other.south) as f32,
        )
        .normalize_or_zero()
    }
}

/// What answers for a place: a cell of the city, or the Weigh House's rooms.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Tile {
    Cell(Cell),
    Rooms,
}

/// The order of reading: the first of these first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    RoomsRoundTheFeet,
    UnderTheFeet,
    Ahead,
    RoomsNearBy,
    Beside,
}

/// What the index says of one file.
#[derive(Clone)]
struct Source {
    /// The cell that its header names.
    place: Cell,
    path: PathBuf,
    bytes: u64,
    sha256: String,
}

/// The stone of a tile, and the Plots of the greenhouses in it.
struct Held {
    mesh: SolidMesh,
    houses: Vec<Vec3>,
}

struct Coming {
    tile: Tile,
    houses: Vec<Vec3>,
    read: Task<Result<SolidMesh, GroundError>>,
}

/// Why a body can or cannot walk at a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GroundState {
    Held,
    /// Read as soon as the walker is near it.
    Coming,
    Failed,
    NotInCity,
}

/// What the index must say of the city for its cells to be walked.
#[derive(Clone)]
pub(super) struct CityPins {
    /// The SHA-256 of its part register.
    pub(super) register: String,
    /// The SHA-256 of its flowing water, which is not in the register.
    pub(super) flow: String,
}

impl CityPins {
    pub(super) fn installed() -> Self {
        Self {
            register: city::installed_register_digest().to_owned(),
            flow: city::installed_flow_digest().to_owned(),
        }
    }
}

pub(super) struct Ground {
    register: String,
    root: f32,
    cell_units: f32,
    border_units: f32,
    /// None where the city was baked without them.
    rooms: Option<Rooms>,
    /// None where the city was baked without one.
    greenhouse: Option<Greenhouse>,
    /// The Plots on which the picture shows a greenhouse.
    built_plots: Vec<Vec3>,
    sources: BTreeMap<Tile, Source>,
    held: BTreeMap<Tile, Held>,
    coming: Option<Coming>,
    failed: BTreeSet<Tile>,
}

impl Ground {
    /// Reads the index of the cells in `folder`, for the city of `pins`, whose root stands at the
    /// height `root`.
    pub(super) fn open(
        folder: PathBuf,
        pins: CityPins,
        root: f32,
    ) -> Task<Result<Self, GroundError>> {
        AsyncComputeTaskPool::get().spawn(async move { Self::from_index(&folder, pins, root) })
    }

    fn from_index(folder: &Path, pins: CityPins, root: f32) -> Result<Self, GroundError> {
        let index = IndexFile::read(&folder.join(INDEX))?;
        if index.format != FORMAT {
            return Err(GroundError::UnknownFormat);
        }
        if index.register_sha256 != pins.register || index.flow_sha256 != pins.flow {
            return Err(GroundError::WrongCity);
        }
        if index.steps_per_unit != Some(STEPS_PER_UNIT) {
            return Err(GroundError::OffTheGrid);
        }
        let is_length = |units: f32| units.is_finite() && units > 0.0;
        if !(is_length(index.cell_units) && is_length(index.border_units)) {
            return Err(GroundError::DamagedIndex);
        }
        let mut sources = cell_sources(folder, index.cells)?;
        let rooms = match index.rooms {
            Some(entry) => {
                let rooms = Rooms::checked(&entry, root)?;
                sources.insert(Tile::Rooms, entry.file.source(folder, NO_CELL)?);
                Some(rooms)
            }
            None => None,
        };
        let greenhouse = index
            .greenhouse
            .map(|entry| Greenhouse::checked(entry, folder))
            .transpose()?;
        Ok(Self {
            register: pins.register,
            root,
            cell_units: index.cell_units,
            border_units: index.border_units,
            rooms,
            greenhouse,
            built_plots: Vec::new(),
            sources,
            held: BTreeMap::new(),
            coming: None,
            failed: BTreeSet::new(),
        })
    }

    /// Takes the middles of the Plots, in the world, on which a greenhouse stands now. The tiles
    /// they reach are read again, and answer as before until then.
    pub(super) fn build_on(&mut self, plots: Vec<Vec3>) {
        self.built_plots = plots;
    }

    /// Called once a picture. Never waits: takes a read that has finished, lets go of the stone
    /// far from `feet` and starts the next read, one at a time.
    pub(super) fn hold_around(&mut self, feet: Vec3, heading: Vec2) {
        self.take_the_finished_read();
        let Some(under) = self.cell_of(feet) else {
            return;
        };
        // After the take, so that what arrives too late is let go at once.
        self.keep_near(feet, under, &[]);
        if self.coming.is_none() {
            self.coming = self
                .next_to_read(under, feet, heading, Some(feet))
                .map(|tile| self.read_off_the_picture(tile, Some(feet)));
        }
    }

    /// As `hold_around`, for a line of sight that ends at the first of `places`: its tiles are read
    /// in that order, then those round its end, where a walk may begin.
    pub(super) fn hold_in_sight(&mut self, places: &[Vec3]) {
        self.take_the_finished_read();
        let Some((&end, under)) = places
            .first()
            .and_then(|end| Some((end, self.cell_of(*end)?)))
        else {
            return;
        };
        let wanted: Vec<Tile> = self.tiles_at(places).take(TILES_IN_SIGHT).collect();
        self.keep_near(end, under, &wanted);
        if self.coming.is_none() {
            self.coming = wanted
                .into_iter()
                .find(|&tile| self.is_to_be_read(tile, None))
                .or_else(|| self.next_to_read(under, end, Vec2::ZERO, None))
                .map(|tile| self.read_off_the_picture(tile, None));
        }
    }

    /// Whether all the stone that could stand at `places` is held, as the picture shows it.
    pub(super) fn is_held_at(&self, places: &[Vec3]) -> bool {
        self.tiles_at(places)
            .all(|tile| self.is_held_as_built(tile, None) || !self.sources.contains_key(&tile))
    }

    fn is_held_as_built(&self, tile: Tile, walker: Option<Vec3>) -> bool {
        self.held
            .get(&tile)
            .is_some_and(|held| held.houses == self.houses_in(tile, walker))
    }

    fn is_to_be_read(&self, tile: Tile, walker: Option<Vec3>) -> bool {
        self.sources.contains_key(&tile)
            && !self.failed.contains(&tile)
            && !self.is_held_as_built(tile, walker)
    }

    /// The Plots of the greenhouses that belong into `tile`. A house that is built round the walker
    /// waits until they are out of it, or its walls would hold them fast.
    fn houses_in(&self, tile: Tile, walker: Option<Vec3>) -> Vec<Vec3> {
        let (Some(greenhouse), Tile::Cell(cell)) = (&self.greenhouse, tile) else {
            return Vec::new();
        };
        let waits = |plot: Vec3| {
            walker.is_some_and(|feet| greenhouse.would_catch(plot, feet, self.border_units))
                && !self.held.values().any(|held| held.houses.contains(&plot))
        };
        self.built_plots
            .iter()
            .copied()
            .filter(|&plot| greenhouse.reaches(plot, cell, self.cell_units, self.border_units))
            .filter(|&plot| !waits(plot))
            .collect()
    }

    /// The tiles that answer at `places`, each run of the same one once.
    fn tiles_at(&self, places: &[Vec3]) -> impl Iterator<Item = Tile> {
        let mut last = None;
        places
            .iter()
            .filter_map(|&place| self.tile_of(place))
            .filter(move |&tile| last.replace(tile) != Some(tile))
    }

    /// As `SolidMesh::step`, over the ground: each piece of the way is asked of what answers at
    /// the feet, and is taken only if it ends on held ground, so that the feet never leave it.
    pub(super) fn step(
        &self,
        feet: Vec3,
        along: Vec2,
        body: BodySize,
        limits: StepLimits,
    ) -> Stepped {
        let mut result = Stepped {
            feet,
            ground_normal: self
                .floor(feet, limits.up_m, limits.down_m)
                .map_or(Vec3::Y, |(_, normal)| normal),
            blocked: false,
        };
        // A file knows what stands within the border of where it is asked: a longer piece could
        // pass a wall.
        let longest = self.border_units - body.radius_m - BEYOND_THE_BODY;
        let pieces = (along.length() / longest).ceil();
        // Also false where the number of pieces is not finite or a `u32` cannot count it.
        if !(longest >= SHORTEST_PIECE && pieces < u32::MAX as f32) {
            result.blocked = true;
            return result;
        }
        let pieces = (pieces as u32).max(1);
        let motion = along / pieces as f32;
        for _ in 0..pieces {
            let Some(piece) = self.piece(result.feet, motion, body, limits) else {
                result.blocked = true;
                break;
            };
            result.blocked |= piece.blocked;
            result.ground_normal = piece.ground_normal;
            if piece.blocked && piece.feet == result.feet {
                break;
            }
            result.feet = piece.feet;
        }
        result
    }

    fn piece(
        &self,
        feet: Vec3,
        motion: Vec2,
        body: BodySize,
        limits: StepLimits,
    ) -> Option<Stepped> {
        let stepped = self.mesh_under(feet)?.step(feet, motion, body, limits);
        self.mesh_under(stepped.feet).map(|_| stepped)
    }

    /// Whether the body fits here. Nobody fits where the ground is not held, nor a body that
    /// reaches past what the cell knows.
    pub(super) fn is_clear(&self, feet: Vec3, body: BodySize) -> bool {
        body.radius_m <= self.border_units
            && self
                .mesh_under(feet)
                .is_some_and(|mesh| mesh.is_clear(feet, body))
    }

    /// As `SolidMesh::floor`, in what answers at `at`.
    pub(super) fn floor(&self, at: Vec3, up: f32, down: f32) -> Option<(f32, Vec3)> {
        self.mesh_under(at)?.floor(at, up, down)
    }

    /// As `SolidMesh::ball_way`: the part of the way in the rooms' box is asked of the rooms, the
    /// parts before and behind it of the cells. While the rooms are not held the city's stone, the
    /// front of the house in it, answers for the whole way.
    pub(super) fn ball_way(&self, from: Vec3, to: Vec3, radius: f32) -> f32 {
        if !(from.is_finite() && to.is_finite() && radius.is_finite()) {
            return 0.0;
        }
        let part = self
            .rooms
            .as_ref()
            .and_then(|rooms| rooms.part_of_way(from, to));
        let rooms = self.held.get(&Tile::Rooms).map(|held| &held.mesh);
        let Some((in_the_box, (enter, leave))) = rooms.zip(part) else {
            return self.way_among_cells(from, to, radius);
        };
        for (start, end, rooms) in [
            (0.0, enter, None),
            (enter, leave, Some(in_the_box)),
            (leave, 1.0, None),
        ] {
            // A ball that does not move could still touch stone that does not count here.
            if start >= end {
                continue;
            }
            let (from, to) = (from.lerp(to, start), from.lerp(to, end));
            let way = match rooms {
                Some(rooms) => rooms.ball_way(from, to, radius),
                None => self.way_among_cells(from, to, radius),
            };
            if way < 1.0 {
                return start.lerp(end, way);
            }
        }
        1.0
    }

    fn way_among_cells(&self, from: Vec3, to: Vec3, radius: f32) -> f32 {
        self.held
            .iter()
            .filter(|&(&tile, _)| tile != Tile::Rooms)
            .map(|(_, held)| held.mesh.ball_way(from, to, radius))
            .fold(1.0, f32::min)
    }

    pub(super) fn state_at(&self, at: Vec3) -> GroundState {
        match self.tile_of(at) {
            Some(tile) if self.held.contains_key(&tile) => GroundState::Held,
            Some(tile) if self.failed.contains(&tile) => GroundState::Failed,
            Some(tile) if self.sources.contains_key(&tile) => GroundState::Coming,
            _ => GroundState::NotInCity,
        }
    }

    pub(super) fn has_rooms(&self) -> bool {
        self.rooms.is_some()
    }

    /// Whether `at` is in the house, behind the glass of its front.
    pub(super) fn is_indoors(&self, at: Vec3) -> bool {
        self.rooms
            .as_ref()
            .is_some_and(|rooms| rooms.is_indoors(at))
    }

    /// Whether the straight way from one place to the other leads through the house's rooms.
    pub(super) fn leads_indoors(&self, from: Vec3, to: Vec3) -> bool {
        self.rooms
            .as_ref()
            .is_some_and(|rooms| rooms.leads_indoors(from, to))
    }

    /// The eye's farthest distance from a person at `at`, in real metres, where a room limits it.
    pub(super) fn reach_m(&self, at: Vec3) -> Option<f32> {
        self.rooms.as_ref()?.reach_m(at)
    }

    fn cell_of(&self, at: Vec3) -> Option<Cell> {
        let number = |units: f32| (units / self.cell_units).floor() as i32;
        at.is_finite().then(|| Cell {
            east: number(at.x),
            south: number(at.z),
        })
    }

    /// Where the rooms answer, only they do; anywhere else only the cell.
    fn tile_of(&self, at: Vec3) -> Option<Tile> {
        let cell = self.cell_of(at)?;
        let in_the_rooms = self
            .rooms
            .as_ref()
            .is_some_and(|rooms| rooms.answers_at(at));
        Some(if in_the_rooms {
            Tile::Rooms
        } else {
            Tile::Cell(cell)
        })
    }

    fn mesh_under(&self, at: Vec3) -> Option<&SolidMesh> {
        Some(&self.held.get(&self.tile_of(at)?)?.mesh)
    }

    fn take_the_finished_read(&mut self) {
        let Some(coming) = &mut self.coming else {
            return;
        };
        let Some(outcome) = check_ready(&mut coming.read) else {
            return;
        };
        let (tile, houses) = (coming.tile, mem::take(&mut coming.houses));
        self.coming = None;
        match outcome {
            Ok(mesh) => {
                let before = self.held.insert(tile, Held { mesh, houses });
                if let Some(before) = before {
                    free_off_the_picture(BTreeMap::from([(tile, before)]), None);
                }
            }
            Err(error) => {
                if let Some(source) = self.sources.get(&tile) {
                    error!("Walk on foot: {}: {error}", source.path.display());
                }
                self.failed.insert(tile);
            }
        }
    }

    /// Lets go of what is far from `feet` and not among `wanted`.
    fn keep_near(&mut self, feet: Vec3, under: Cell, wanted: &[Tile]) {
        let rooms = self.rooms.as_ref();
        let kept_units = KEPT_RINGS as f32 * self.cell_units;
        let far: BTreeMap<Tile, Held> = self
            .held
            .extract_if(.., |&tile, _| {
                let is_far = match tile {
                    Tile::Cell(cell) => cell.rings_from(under) > KEPT_RINGS,
                    Tile::Rooms => rooms.is_some_and(|rooms| rooms.distance(feet) > kept_units),
                };
                is_far && !wanted.contains(&tile)
            })
            .collect();
        if !far.is_empty() {
            free_off_the_picture(far, None);
        }
    }

    /// The lowest rank first, within a rank the nearest.
    fn next_to_read(
        &self,
        under: Cell,
        feet: Vec3,
        heading: Vec2,
        walker: Option<Vec3>,
    ) -> Option<Tile> {
        let heading = heading.normalize_or_zero();
        let cells = under.and_round_it(READ_RINGS).map(|cell| {
            let rank = if cell == under {
                Rank::UnderTheFeet
            } else if cell.direction_from(under).dot(heading) > AHEAD_COS {
                Rank::Ahead
            } else {
                Rank::Beside
            };
            (rank, self.plan_distance(feet.xz(), cell), Tile::Cell(cell))
        });
        let rooms = self
            .rank_of_the_rooms(feet)
            .map(|rank| (rank, 0.0, Tile::Rooms));
        cells
            .chain(rooms)
            .filter(|&(.., tile)| self.is_to_be_read(tile, walker))
            .min_by(|(a, near, _), (b, far, _)| a.cmp(b).then(near.total_cmp(far)))
            .map(|(.., tile)| tile)
    }

    fn plan_distance(&self, from: Vec2, cell: Cell) -> f32 {
        let low = Vec2::new(cell.east as f32, cell.south as f32) * self.cell_units;
        from.distance(from.clamp(low, low + Vec2::splat(self.cell_units)))
    }

    /// None where the rooms are not wanted: farther from their box than the cells are read ahead.
    fn rank_of_the_rooms(&self, feet: Vec3) -> Option<Rank> {
        let rooms = self.rooms.as_ref()?;
        if rooms.answers_at(feet) {
            return Some(Rank::RoomsRoundTheFeet);
        }
        let wanted_units = READ_RINGS as f32 * self.cell_units;
        (rooms.distance(feet) <= wanted_units).then_some(Rank::RoomsNearBy)
    }

    /// `tile` is one of the sources.
    fn read_off_the_picture(&self, tile: Tile, walker: Option<Vec3>) -> Coming {
        let (source, register, root) = (
            self.sources[&tile].clone(),
            self.register.clone(),
            self.root,
        );
        let houses = self.houses_in(tile, walker);
        let built = self
            .greenhouse
            .as_ref()
            .filter(|_| !houses.is_empty())
            .map(|greenhouse| greenhouse.on(houses.clone()));
        Coming {
            tile,
            houses,
            read: AsyncComputeTaskPool::get()
                .spawn(async move { read_tile(&source, &register, root, built.as_ref()) }),
        }
    }
}

impl Drop for Ground {
    /// Leaving the walk. Dropping a read cancels it, or frees the mesh it has finished.
    fn drop(&mut self) {
        free_off_the_picture(mem::take(&mut self.held), self.coming.take());
    }
}

/// A big mesh takes long to free.
fn free_off_the_picture(held: BTreeMap<Tile, Held>, coming: Option<Coming>) {
    #[cfg(test)]
    FREED_OFF_THE_PICTURE
        .set(FREED_OFF_THE_PICTURE.get() + held.len() + usize::from(coming.is_some()));
    AsyncComputeTaskPool::get()
        .spawn(async move { drop((held, coming)) })
        .detach();
}

#[derive(Deserialize)]
struct IndexFile {
    format: String,
    register_sha256: String,
    flow_sha256: String,
    cell_units: f32,
    border_units: f32,
    /// Cells made before there was one common grid do not name it.
    steps_per_unit: Option<f32>,
    cells: Vec<IndexEntry>,
    rooms: Option<RoomsEntry>,
    greenhouse: Option<GreenhouseEntry>,
}

#[derive(Deserialize)]
struct IndexEntry {
    east: i32,
    south: i32,
    #[serde(flatten)]
    file: FileEntry,
}

/// What the index says of a file.
#[derive(Deserialize)]
struct FileEntry {
    file: String,
    bytes: u64,
    sha256: String,
}

impl FileEntry {
    fn source(self, folder: &Path, place: Cell) -> Result<Source, GroundError> {
        if !is_plain_name(&self.file) {
            return Err(GroundError::OutsideFolder);
        }
        if !is_sum(&self.sha256) {
            return Err(GroundError::DamagedIndex);
        }
        Ok(Source {
            place,
            path: folder.join(self.file),
            bytes: self.bytes,
            sha256: self.sha256,
        })
    }
}

impl IndexFile {
    fn read(path: &Path) -> Result<Self, GroundError> {
        let bytes = read_at_most(path, MAX_INDEX_BYTES + 1)?;
        if bytes.len() as u64 > MAX_INDEX_BYTES {
            return Err(GroundError::DamagedIndex);
        }
        serde_json::from_slice(&bytes).map_err(|_| GroundError::DamagedIndex)
    }
}

fn cell_sources(
    folder: &Path,
    entries: Vec<IndexEntry>,
) -> Result<BTreeMap<Tile, Source>, GroundError> {
    let mut sources = BTreeMap::new();
    for IndexEntry { east, south, file } in entries {
        let cell = Cell { east, south };
        let source = file.source(folder, cell)?;
        if sources.insert(Tile::Cell(cell), source).is_some() {
            return Err(GroundError::DamagedIndex);
        }
    }
    Ok(sources)
}

fn is_plain_name(file: &str) -> bool {
    Path::new(file)
        .file_name()
        .is_some_and(|name| name == std::ffi::OsStr::new(file))
}

fn is_sum(text: &str) -> bool {
    text.len() == SUM_DIGITS && text.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

fn read_at_most(path: &Path, limit: u64) -> Result<Vec<u8>, GroundError> {
    let unreadable = |error: io::Error| GroundError::Unreadable(path.into(), error.kind());
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(unreadable)?
        .take(limit)
        .read_to_end(&mut bytes)
        .map_err(unreadable)?;
    Ok(bytes)
}

/// The stone of a tile, with that of the greenhouses `built` in it.
fn read_tile(
    source: &Source,
    register: &str,
    root: f32,
    built: Option<&Built>,
) -> Result<SolidMesh, GroundError> {
    let mut faces = read_faces(source, register, root)?;
    if let Some(built) = built {
        faces.extend(built.faces(register)?);
    }
    SolidMesh::new(&faces).map_err(GroundError::Mesh)
}

fn read_faces(source: &Source, register: &str, root: f32) -> Result<Vec<[Vec3; 3]>, GroundError> {
    if source.bytes > MAX_TILE_BYTES {
        return Err(GroundError::DamagedIndex);
    }
    // One byte more, to see a file that has grown.
    let bytes = read_at_most(&source.path, source.bytes + 1)?;
    if bytes.len() as u64 != source.bytes {
        return Err(GroundError::WrongLength);
    }
    if format!("{:x}", Sha256::digest(&bytes)) != source.sha256 {
        return Err(GroundError::WrongSum);
    }
    decode(&bytes, register, source.place, root)
}

/// What is left to read of a cell's header, little-endian.
struct Fields<'a>(&'a [u8]);

impl Fields<'_> {
    fn bytes<const N: usize>(&mut self) -> Result<[u8; N], GroundError> {
        let (head, rest) = self.0.split_first_chunk().ok_or(GroundError::DamagedTile)?;
        self.0 = rest;
        Ok(*head)
    }

    fn whole(&mut self) -> Result<i32, GroundError> {
        self.bytes().map(i32::from_le_bytes)
    }

    fn count(&mut self) -> Result<usize, GroundError> {
        self.bytes().map(|word| u32::from_le_bytes(word) as usize)
    }

    fn real(&mut self) -> Result<f32, GroundError> {
        self.bytes().map(f32::from_le_bytes)
    }

    fn vector(&mut self) -> Result<Vec3, GroundError> {
        Ok(Vec3::new(self.real()?, self.real()?, self.real()?))
    }
}

/// What a cell's header says of the corners and triangles behind it.
struct Header {
    corners: usize,
    triangles: usize,
    low: Vec3,
    step: Vec3,
}

impl Header {
    /// Refuses the file of another city or place, and one that is not on the common grid.
    fn read(fields: &mut Fields, register: &str, cell: Cell) -> Result<Self, GroundError> {
        if fields.bytes::<8>()? != *FORMAT.as_bytes() {
            return Err(GroundError::UnknownFormat);
        }
        let city: String = fields
            .bytes::<32>()?
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if city != register {
            return Err(GroundError::WrongCity);
        }
        let place = Cell {
            east: fields.whole()?,
            south: fields.whole()?,
        };
        if place != cell {
            return Err(GroundError::WrongPlace);
        }
        let header = Self {
            corners: fields.count()?,
            triangles: fields.count()?,
            low: fields.vector()?,
            step: fields.vector()?,
        };
        if !(header.low.is_finite() && header.step.is_finite()) {
            return Err(GroundError::DamagedTile);
        }
        if !header.is_on_the_common_grid() {
            return Err(GroundError::OffTheGrid);
        }
        Ok(header)
    }

    fn is_on_the_common_grid(&self) -> bool {
        self.step == Vec3::splat(GRID_STEP)
            && (self.low / GRID_STEP).fract() == Vec3::ZERO
            && self.low.abs().max_element() <= FARTHEST_CORNER
    }
}

/// The triangles of the file of `cell`, raised by `root`.
fn decode(
    bytes: &[u8],
    register: &str,
    cell: Cell,
    root: f32,
) -> Result<Vec<[Vec3; 3]>, GroundError> {
    let mut fields = Fields(bytes);
    let Header {
        corners,
        triangles,
        low,
        step,
    } = Header::read(&mut fields, register, cell)?;
    let (grid, numbers) = corners
        .checked_mul(CORNER_BYTES)
        .and_then(|length| fields.0.split_at_checked(length))
        .ok_or(GroundError::DamagedTile)?;
    let width = if corners <= SHORT_CORNERS { 2 } else { 4 };
    if triangles.checked_mul(3 * width) != Some(numbers.len()) {
        return Err(GroundError::DamagedTile);
    }
    let corners: Vec<Vec3> = grid
        .as_chunks::<CORNER_BYTES>()
        .0
        .iter()
        .map(|&[a, b, c, d, e, f]| {
            let steps = |first, second| f32::from(u16::from_le_bytes([first, second]));
            let grid = Vec3::new(steps(a, b), steps(c, d), steps(e, f));
            // The root comes last: the sum before it is exact, the same in every cell.
            low + grid * step + Vec3::Y * root
        })
        .collect();
    // The count is checked against the length of the file above.
    let mut faces = Vec::with_capacity(triangles);
    for triangle in numbers.chunks_exact(3 * width) {
        faces.push(face(triangle, width, &corners)?);
    }
    Ok(faces)
}

fn face(numbers: &[u8], width: usize, corners: &[Vec3]) -> Result<[Vec3; 3], GroundError> {
    let mut face = [Vec3::ZERO; 3];
    for (corner, number) in face.iter_mut().zip(numbers.chunks_exact(width)) {
        let number = number
            .iter()
            .rev()
            .fold(0_usize, |sum, &byte| (sum << 8) | usize::from(byte));
        *corner = *corners.get(number).ok_or(GroundError::CornerOutOfRange)?;
    }
    Ok(face)
}

#[derive(Debug)]
pub(super) enum GroundError {
    Unreadable(PathBuf, io::ErrorKind),
    DamagedIndex,
    OutsideFolder,
    UnknownFormat,
    WrongCity,
    WrongLength,
    WrongSum,
    WrongPlace,
    DamagedTile,
    OffTheGrid,
    CornerOutOfRange,
    Mesh(SolidMeshError),
}

impl fmt::Display for GroundError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable(path, kind) => {
                write!(
                    f,
                    "A walking file cannot be read ({kind}): {}",
                    path.display()
                )
            }
            Self::DamagedIndex => f.write_str("The list of walking cells is damaged."),
            Self::OutsideFolder => {
                f.write_str("The list of walking cells names a file outside its folder.")
            }
            Self::UnknownFormat => {
                f.write_str("The walking cells are of a kind this game does not know.")
            }
            Self::WrongCity => f.write_str("The walking cells belong to another city."),
            Self::WrongLength => f.write_str("A walking file has the wrong size."),
            Self::WrongSum => f.write_str("A walking file was changed after it was made."),
            Self::WrongPlace => f.write_str("A walking file belongs to another place."),
            Self::DamagedTile => f.write_str("A walking file is damaged."),
            Self::OffTheGrid => f.write_str("The walking cells do not fit together."),
            Self::CornerOutOfRange => {
                f.write_str("A walking file names a corner that it does not have.")
            }
            Self::Mesh(error) => write!(f, "A walking file is unusable ({error})."),
        }
    }
}

impl std::error::Error for GroundError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Mesh(error) => Some(error),
            _ => None,
        }
    }
}
