//! The solid stone of the whole city, in the cells of `tools/bake_walk_tiles.py`. The cells round
//! the walker are held and read off the main thread. Where a cell is not held, a body stops.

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

#[cfg(test)]
mod tests;

const INDEX: &str = "cells.json";
const FORMAT: &str = "AFCELL01";
const MAX_INDEX_BYTES: u64 = 4 << 20;
/// The bound of `tools/check_walk_tiles.py`.
const MAX_CELL_BYTES: u64 = 64 << 20;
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

/// What the index says of one cell's file.
#[derive(Clone)]
struct CellSource {
    cell: Cell,
    path: PathBuf,
    bytes: u64,
    sha256: String,
}

struct Coming {
    cell: Cell,
    read: Task<Result<SolidMesh, GroundError>>,
}

/// Why a body can or cannot walk at a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CellState {
    Held,
    /// Read as soon as the walker is near it.
    Coming,
    Failed,
    NotInCity,
}

#[derive(Resource)]
pub(super) struct Ground {
    register: String,
    root: f32,
    cell_units: f32,
    border_units: f32,
    cells: BTreeMap<Cell, CellSource>,
    held: BTreeMap<Cell, SolidMesh>,
    coming: Option<Coming>,
    failed: BTreeSet<Cell>,
}

impl Ground {
    /// Reads the index of the cells in `folder`, for the city that `register` names, whose root
    /// stands at the height `root`.
    pub(super) fn open(
        folder: PathBuf,
        register: String,
        root: f32,
    ) -> Task<Result<Self, GroundError>> {
        AsyncComputeTaskPool::get().spawn(async move { Self::from_index(&folder, register, root) })
    }

    fn from_index(folder: &Path, register: String, root: f32) -> Result<Self, GroundError> {
        let index = IndexFile::read(&folder.join(INDEX))?;
        if index.format != FORMAT {
            return Err(GroundError::UnknownFormat);
        }
        if index.register_sha256 != register {
            return Err(GroundError::WrongCity);
        }
        if index.steps_per_unit != Some(STEPS_PER_UNIT) {
            return Err(GroundError::OffTheGrid);
        }
        let is_length = |units: f32| units.is_finite() && units > 0.0;
        if !(is_length(index.cell_units) && is_length(index.border_units)) {
            return Err(GroundError::DamagedIndex);
        }
        Ok(Self {
            register,
            root,
            cell_units: index.cell_units,
            border_units: index.border_units,
            cells: sources(folder, index.cells)?,
            held: BTreeMap::new(),
            coming: None,
            failed: BTreeSet::new(),
        })
    }

    /// Called once a picture. Never waits: takes a read that has finished, lets go of the cells
    /// far from `feet` and starts the next read, one at a time.
    pub(super) fn hold_around(&mut self, feet: Vec3, heading: Vec2) {
        self.take_the_finished_read();
        let Some(under) = self.cell_of(feet) else {
            return;
        };
        // After the take, so that a cell that arrives too late is let go at once.
        self.release_the_far_cells(under);
        if self.coming.is_none() {
            self.coming = self
                .next_to_read(under, feet.xz(), heading)
                .map(|source| self.read_off_the_picture(source));
        }
    }

    /// As `SolidMesh::step`, over the cells: each piece of the way is asked of the cell under the
    /// feet, and is taken only if it ends on held ground, so that the feet never leave it.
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
        // A cell knows what stands within the border of it: a longer piece could pass a wall.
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

    /// As `SolidMesh::floor`, in the cell under `at`.
    pub(super) fn floor(&self, at: Vec3, up: f32, down: f32) -> Option<(f32, Vec3)> {
        self.mesh_under(at)?.floor(at, up, down)
    }

    /// As `SolidMesh::ball_way`, through all the held cells.
    pub(super) fn ball_way(&self, from: Vec3, to: Vec3, radius: f32) -> f32 {
        if !(from.is_finite() && to.is_finite() && radius.is_finite()) {
            return 0.0;
        }
        self.held
            .values()
            .map(|mesh| mesh.ball_way(from, to, radius))
            .fold(1.0, f32::min)
    }

    pub(super) fn state_at(&self, at: Vec3) -> CellState {
        match self.cell_of(at) {
            Some(cell) if self.held.contains_key(&cell) => CellState::Held,
            Some(cell) if self.failed.contains(&cell) => CellState::Failed,
            Some(cell) if self.cells.contains_key(&cell) => CellState::Coming,
            _ => CellState::NotInCity,
        }
    }

    fn cell_of(&self, at: Vec3) -> Option<Cell> {
        let number = |units: f32| (units / self.cell_units).floor() as i32;
        at.is_finite().then(|| Cell {
            east: number(at.x),
            south: number(at.z),
        })
    }

    fn mesh_under(&self, at: Vec3) -> Option<&SolidMesh> {
        self.held.get(&self.cell_of(at)?)
    }

    fn take_the_finished_read(&mut self) {
        let Some(coming) = &mut self.coming else {
            return;
        };
        let Some(outcome) = check_ready(&mut coming.read) else {
            return;
        };
        let cell = coming.cell;
        self.coming = None;
        match outcome {
            Ok(mesh) => {
                self.held.insert(cell, mesh);
            }
            Err(error) => {
                if let Some(source) = self.cells.get(&cell) {
                    error!("Walk on foot: {}: {error}", source.path.display());
                }
                self.failed.insert(cell);
            }
        }
    }

    fn release_the_far_cells(&mut self, under: Cell) {
        let far: BTreeMap<Cell, SolidMesh> = self
            .held
            .extract_if(.., |cell, _| cell.rings_from(under) > KEPT_RINGS)
            .collect();
        if !far.is_empty() {
            free_off_the_picture(far, None);
        }
    }

    /// The cell under the feet first, then those ahead, then the rest, each the nearest first.
    fn next_to_read(&self, under: Cell, feet: Vec2, heading: Vec2) -> Option<CellSource> {
        let heading = heading.normalize_or_zero();
        let urgency = |cell: Cell| {
            let rank: u8 = if cell == under {
                0
            } else if cell.direction_from(under).dot(heading) > AHEAD_COS {
                1
            } else {
                2
            };
            let low = Vec2::new(cell.east as f32, cell.south as f32) * self.cell_units;
            let nearest = feet.clamp(low, low + Vec2::splat(self.cell_units));
            (rank, feet.distance(nearest))
        };
        under
            .and_round_it(READ_RINGS)
            .filter(|cell| !self.held.contains_key(cell) && !self.failed.contains(cell))
            .filter_map(|cell| self.cells.get(&cell))
            .map(|source| (urgency(source.cell), source))
            .min_by(|(a, _), (b, _)| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)))
            .map(|(_, source)| source.clone())
    }

    fn read_off_the_picture(&self, source: CellSource) -> Coming {
        let (register, root) = (self.register.clone(), self.root);
        Coming {
            cell: source.cell,
            read: AsyncComputeTaskPool::get()
                .spawn(async move { read_cell(&source, &register, root) }),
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
fn free_off_the_picture(held: BTreeMap<Cell, SolidMesh>, coming: Option<Coming>) {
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
    cell_units: f32,
    border_units: f32,
    /// Cells made before there was one common grid do not name it.
    steps_per_unit: Option<f32>,
    cells: Vec<IndexEntry>,
}

#[derive(Deserialize)]
struct IndexEntry {
    file: String,
    east: i32,
    south: i32,
    bytes: u64,
    sha256: String,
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

fn sources(
    folder: &Path,
    entries: Vec<IndexEntry>,
) -> Result<BTreeMap<Cell, CellSource>, GroundError> {
    let mut cells = BTreeMap::new();
    for entry in entries {
        if !is_plain_name(&entry.file) {
            return Err(GroundError::OutsideFolder);
        }
        if !is_sum(&entry.sha256) {
            return Err(GroundError::DamagedIndex);
        }
        let cell = Cell {
            east: entry.east,
            south: entry.south,
        };
        let source = CellSource {
            cell,
            path: folder.join(entry.file),
            bytes: entry.bytes,
            sha256: entry.sha256,
        };
        if cells.insert(cell, source).is_some() {
            return Err(GroundError::DamagedIndex);
        }
    }
    Ok(cells)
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

fn read_cell(source: &CellSource, register: &str, root: f32) -> Result<SolidMesh, GroundError> {
    if source.bytes > MAX_CELL_BYTES {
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
    let faces = decode(&bytes, register, source.cell, root)?;
    SolidMesh::new(&faces).map_err(GroundError::Mesh)
}

/// What is left to read of a cell's header, little-endian.
struct Fields<'a>(&'a [u8]);

impl Fields<'_> {
    fn bytes<const N: usize>(&mut self) -> Result<[u8; N], GroundError> {
        let (head, rest) = self.0.split_first_chunk().ok_or(GroundError::DamagedCell)?;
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
            return Err(GroundError::DamagedCell);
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
        .ok_or(GroundError::DamagedCell)?;
    let width = if corners <= SHORT_CORNERS { 2 } else { 4 };
    if triangles.checked_mul(3 * width) != Some(numbers.len()) {
        return Err(GroundError::DamagedCell);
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
    DamagedCell,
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
            Self::WrongLength => f.write_str("A walking cell has the wrong size."),
            Self::WrongSum => f.write_str("A walking cell was changed after it was made."),
            Self::WrongPlace => f.write_str("A walking cell belongs to another place."),
            Self::DamagedCell => f.write_str("A walking cell is damaged."),
            Self::OffTheGrid => f.write_str("The walking cells do not fit together."),
            Self::CornerOutOfRange => {
                f.write_str("A walking cell names a corner that it does not have.")
            }
            Self::Mesh(error) => write!(f, "A walking cell is unusable ({error})."),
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
