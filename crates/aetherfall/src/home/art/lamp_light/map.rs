//! The lamps' map: its layout, as `lamp_light.wesl` has it too, and what stands in it.

use std::ops::Range;

use bevy::prelude::*;

use super::{LampPixels, lamps::Flame, table::LampTable};

// The head's points, as `lamp_light.wesl` has them.
pub(super) const SHARE_AT: usize = 0;
pub(super) const GRID_AT: usize = 1;
pub(super) const KINDS_AT: usize = 2;
pub(super) const KIND_POINTS: usize = 2;

/// What the map covers at least, in metres from the city's root: east, then south.
pub(super) const WEST_M: i16 = -492;
pub(super) const EAST_M: i16 = 493;
pub(super) const NORTH_M: i16 = -380;
pub(super) const SOUTH_M: i16 = 381;
pub(super) const CELL_M: f32 = 2.0;
pub(super) const CELL_COLUMNS: usize = cells_between(WEST_M, EAST_M);
pub(super) const CELL_ROWS: usize = cells_between(NORTH_M, SOUTH_M);
/// As many as reach any one cell of the city; [`overfull`] counts the cells where more do.
pub(super) const LAMPS_PER_CELL: usize = 4;
/// The cells stand side by side once for each of their lamps, below the head's row.
pub(super) const MAP_WIDTH: usize = LAMPS_PER_CELL * CELL_COLUMNS;
pub(super) const MAP_HEIGHT: usize = 1 + CELL_ROWS;
/// Four half floats.
pub(super) const TEXEL_BYTES: usize = 8;

const fn cells_between(from_m: i16, to_m: i16) -> usize {
    (to_m - from_m).unsigned_abs().div_ceil(CELL_M as u16) as usize
}

/// Where the map lies in the world: the west and north edge of its cells, and the height that the
/// lamps' heights are counted from. All are whole metres, so that a half float holds them.
#[derive(Clone, Copy, Debug)]
pub(super) struct Grid {
    pub(super) west: f32,
    pub(super) north: f32,
    pub(super) base: f32,
}

impl Grid {
    pub(super) fn of_root(root: Vec3) -> Self {
        Self {
            west: (root.x + f32::from(WEST_M)).round(),
            north: (root.z + f32::from(NORTH_M)).round(),
            base: root.y.round(),
        }
    }

    fn corner(self) -> Vec2 {
        Vec2::new(self.west, self.north)
    }

    pub(super) fn middle(self, column: usize, row: usize) -> Vec2 {
        self.corner() + (Vec2::new(column as f32, row as f32) + 0.5) * CELL_M
    }

    /// Whether the circle of `reach` about `place` lies inside the map.
    pub(super) fn holds(self, place: Vec2, reach: f32) -> bool {
        let from_corner = place - self.corner();
        let size = Vec2::new(CELL_COLUMNS as f32, CELL_ROWS as f32) * CELL_M;
        from_corner.cmpge(Vec2::splat(reach)).all() && (from_corner + reach).cmple(size).all()
    }

    /// The cells with a point nearer to `place` than `reach`, as column and row.
    fn cells_within(self, place: Vec2, reach: f32) -> impl Iterator<Item = (usize, usize)> {
        let from_corner = place - self.corner();
        let columns = cells_about(from_corner.x, reach, CELL_COLUMNS);
        let rows = cells_about(from_corner.y, reach, CELL_ROWS);
        rows.flat_map(move |row| columns.clone().map(move |column| (column, row)))
            .filter(move |&(column, row)| {
                let past_the_cell = (place - self.middle(column, row)).abs() - CELL_M / 2.0;
                past_the_cell.max(Vec2::ZERO).length_squared() < reach * reach
            })
    }
}

/// The cells along one axis that lie within `reach` of a place `from_edge` metres along it.
fn cells_about(from_edge: f32, reach: f32, count: usize) -> Range<usize> {
    let cell_of = |metres: f32| (metres / CELL_M).floor().clamp(0.0, count as f32) as usize;
    cell_of(from_edge - reach)..(cell_of(from_edge + reach) + 1).min(count)
}

/// A cell's nearest lamps with their squared distances from its middle, the nearest first.
#[derive(Clone, Copy, Default)]
pub(super) struct Nearest<'a> {
    kept: [Option<(f32, &'a Flame)>; LAMPS_PER_CELL],
    /// Whether a lamp that reaches the cell found no place.
    has_dropped: bool,
}

impl<'a> Nearest<'a> {
    fn offer(&mut self, distance: f32, flame: &'a Flame) {
        let mut offered = (distance, flame);
        for place in &mut self.kept {
            if place.is_none_or(|(held, _)| offered.0 < held) {
                match place.replace(offered) {
                    Some(farther) => offered = farther,
                    None => return,
                }
            }
        }
        self.has_dropped = true;
    }
}

/// Every cell's nearest lamps among those that reach it, row by row.
pub(super) fn nearest_by_cell<'a>(
    table: &LampTable,
    grid: Grid,
    flames: &'a [Flame],
) -> Vec<Nearest<'a>> {
    let mut cells = vec![Nearest::default(); CELL_COLUMNS * CELL_ROWS];
    for flame in flames {
        let place = flame.at.xz();
        for (column, row) in grid.cells_within(place, table.kinds[flame.kind].reach_m) {
            let distance = grid.middle(column, row).distance_squared(place);
            cells[row * CELL_COLUMNS + column].offer(distance, flame);
        }
    }
    cells
}

/// How many cells more lamps reach than they hold: there the light can end in a straight line.
pub(super) fn overfull(cells: &[Nearest<'_>]) -> usize {
    cells.iter().filter(|cell| cell.has_dropped).count()
}

/// The map's texels, row by row.
pub(super) struct Texels(Vec<u8>);

impl Texels {
    fn blank() -> Self {
        Self(vec![0; MAP_WIDTH * MAP_HEIGHT * TEXEL_BYTES])
    }

    fn set(&mut self, column: usize, row: usize, point: [f32; 4]) {
        let start = (row * MAP_WIDTH + column) * TEXEL_BYTES;
        self.0[start..start + TEXEL_BYTES].copy_from_slice(&texel(point));
    }

    pub(super) fn into_bytes(self) -> LampPixels {
        self.0.into()
    }
}

/// The whole map, but for the hour's point.
pub(super) fn make_map(table: &LampTable, grid: Grid, cells: &[Nearest<'_>]) -> Texels {
    let mut texels = Texels::blank();
    write_head(&mut texels, table, grid);
    write_cells(&mut texels, grid, cells);
    texels
}

fn write_head(texels: &mut Texels, table: &LampTable, grid: Grid) {
    texels.set(GRID_AT, 0, [grid.west, grid.north, CELL_M, grid.base]);
    for (index, kind) in table.kinds.iter().enumerate() {
        let first = KINDS_AT + index * KIND_POINTS;
        texels.set(first, 0, kind.light.extend(kind.reach_m).into());
        texels.set(first + 1, 0, [kind.above_m, 0.0, 0.0, 0.0]);
    }
}

fn write_cells(texels: &mut Texels, grid: Grid, cells: &[Nearest<'_>]) {
    for (index, cell) in cells.iter().enumerate() {
        if cell.kept[0].is_none() {
            continue;
        }
        let (column, row) = (index % CELL_COLUMNS, index / CELL_COLUMNS);
        let middle = grid.middle(column, row);
        let middle = Vec3::new(middle.x, grid.base, middle.y);
        for (place, (_, flame)) in cell.kept.iter().flatten().enumerate() {
            // The kind is counted from 1: 0 is no lamp.
            let entry = (flame.at - middle).extend((flame.kind + 1) as f32);
            texels.set(place * CELL_COLUMNS + column, 1 + row, entry.into());
        }
    }
}

pub(super) fn texel(point: [f32; 4]) -> [u8; TEXEL_BYTES] {
    let halves = point.map(|value| half_bits(value).to_le_bytes());
    std::array::from_fn(|byte| halves[byte / 2][byte % 2])
}

/// The half float nearest to `value`, as its bits. Less than a half's smallest normal number is 0.
pub(super) fn half_bits(value: f32) -> u16 {
    const SMALLEST: u32 = 0x3880_0000; // 2^-14
    const TOO_LARGE: u32 = 0x4780_0000; // 2^16
    const HALF_A_STEP: u32 = 0x0000_1000;
    const EXPONENT_REBIAS: u32 = 0x3800_0000;
    const INFINITY: u16 = 0x7c00;
    let bits = value.to_bits();
    let sign = (bits >> 16) as u16 & 0x8000;
    let rounded = (bits & 0x7fff_ffff).saturating_add(HALF_A_STEP);
    if rounded < SMALLEST {
        sign
    } else if rounded >= TOO_LARGE {
        sign | INFINITY
    } else {
        sign | ((rounded - EXPONENT_REBIAS) >> 13) as u16
    }
}
