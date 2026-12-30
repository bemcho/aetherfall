//! Island-local cell geometry, walkability and resting squads.

use std::{
    cmp::{Ordering, Reverse},
    collections::{BTreeMap, BinaryHeap},
};

use crate::{CELL_LEN, Cell, CellRect, Dir8, Len, Pos2, Pos3, SquadId, map::Island};

const BLOCKED: u8 = 1 << 0;
const SLOW: u8 = 1 << 1;
const REMOVED: u8 = 1 << 2; // set by M2's set_removed

pub(crate) const STRAIGHT_COST: i64 = 1_000; // L2835
pub(crate) const DIAGONAL_COST: i64 = 1_414; // L2835

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Grid {
    cols: u16,
    rows: u16,
    flags: Vec<u8>,
    resting: BTreeMap<u32, SquadId>,
    revision: u32,
}

impl Grid {
    pub(crate) fn new(cols: u16, rows: u16) -> Grid {
        Grid {
            cols,
            rows,
            flags: vec![0; usize::from(cols) * usize::from(rows)],
            resting: BTreeMap::new(),
            revision: 0,
        }
    }

    pub fn cols(&self) -> u16 {
        self.cols
    }

    pub fn rows(&self) -> u16 {
        self.rows
    }

    pub fn walkable(&self, cell: Cell) -> bool {
        self.flags_at(cell)
            .is_some_and(|flags| flags & (BLOCKED | REMOVED) == 0)
    }

    pub fn slow(&self, cell: Cell) -> bool {
        self.flags_at(cell).is_some_and(|flags| flags & SLOW != 0)
    }

    pub fn resting(&self, cell: Cell) -> Option<SquadId> {
        if !self.contains(cell) {
            return None;
        }
        self.resting.get(&self.index(cell)).copied()
    }

    pub fn centre(&self, cell: Cell) -> Pos2 {
        let centre = |index, count| (Len::from(index) * CELL_LEN) - half_span(count) + CELL_LEN / 2;
        Pos2 {
            x: centre(cell.col, self.cols),
            y: centre(cell.row, self.rows),
        }
    }

    /// North-west and south-east edges in island-local coordinates.
    pub fn rect_bounds(&self, rect: CellRect) -> (Pos2, Pos2) {
        let centre = self.centre(rect.min);
        let min = Pos2 {
            x: centre.x - CELL_LEN / 2,
            y: centre.y - CELL_LEN / 2,
        };
        let max = Pos2 {
            x: min.x + Len::from(rect.cols) * CELL_LEN,
            y: min.y + Len::from(rect.rows) * CELL_LEN,
        };
        (min, max)
    }

    pub fn cell_at(&self, pos: Pos2) -> Option<Cell> {
        Some(Cell {
            col: cell_on_axis(pos.x, self.cols)?,
            row: cell_on_axis(pos.y, self.rows)?,
        })
    }

    pub fn revision(&self) -> u32 {
        self.revision
    }

    pub(crate) fn index(&self, cell: Cell) -> u32 {
        u32::from(cell.row) * u32::from(self.cols) + u32::from(cell.col)
    }

    fn cell_from_index(&self, index: u32) -> Cell {
        let cols = u32::from(self.cols);
        Cell {
            col: (index % cols) as u16,
            row: (index / cols) as u16,
        }
    }

    #[cfg(test)]
    pub(crate) fn resting_cells(&self) -> impl Iterator<Item = (Cell, SquadId)> + '_ {
        self.resting
            .iter()
            .map(|(&index, &id)| (self.cell_from_index(index), id))
    }

    pub(crate) fn set_blocked(&mut self, rect: CellRect, blocked: bool) {
        self.set_flag(rect, BLOCKED, blocked);
    }

    /// Removed cells are not walkable and never come back (a section has fallen). Every call
    /// adds 1 to the revision, also when the cells were already removed (M2 Task 7b).
    pub(crate) fn set_removed(&mut self, rect: CellRect) {
        self.write_flag(rect, REMOVED, true);
        self.revision += 1;
    }

    #[cfg_attr(not(test), expect(dead_code, reason = "first used by M4"))]
    pub(crate) fn set_slow(&mut self, rect: CellRect, slow: bool) {
        self.set_flag(rect, SLOW, slow);
    }

    pub(crate) fn set_resting(&mut self, cell: Cell, squad: Option<SquadId>) {
        if !self.contains(cell) {
            return;
        }
        let index = self.index(cell);
        match squad {
            Some(squad) => self.resting.insert(index, squad),
            None => self.resting.remove(&index),
        };
    }

    fn contains(&self, cell: Cell) -> bool {
        cell.col < self.cols && cell.row < self.rows
    }

    fn flags_at(&self, cell: Cell) -> Option<u8> {
        self.contains(cell)
            .then(|| self.flags[self.index(cell) as usize])
    }

    /// Sets or clears the flag and adds 1 to the revision if any cell changed.
    fn set_flag(&mut self, rect: CellRect, mask: u8, enabled: bool) {
        if self.write_flag(rect, mask, enabled) {
            self.revision += 1;
        }
    }

    /// Writes the flag on the cells of `rect` that are on the grid. Tells whether any changed.
    fn write_flag(&mut self, rect: CellRect, mask: u8, enabled: bool) -> bool {
        let end_col = rect.min.col.saturating_add(rect.cols).min(self.cols);
        let end_row = rect.min.row.saturating_add(rect.rows).min(self.rows);
        let mut changed = false;
        for row in rect.min.row..end_row {
            for col in rect.min.col..end_col {
                let index = self.index(Cell { col, row }) as usize;
                let flags = &mut self.flags[index];
                let next = if enabled {
                    *flags | mask
                } else {
                    *flags & !mask
                };
                changed |= *flags != next;
                *flags = next;
            }
        }
        changed
    }
}

pub fn dist2_to_rect(p: Pos2, min: Pos2, max: Pos2) -> i64 {
    p.dist2(Pos2 {
        x: p.x.clamp(min.x, max.x),
        y: p.y.clamp(min.y, max.y),
    })
}

/// Distance squared from a world point to the nearest point of a flat footprint.
pub fn footprint_dist2(from: Pos3, island: &Island, grid: &Grid, rect: CellRect, alt: Len) -> i64 {
    let (min, max) = grid.rect_bounds(rect);
    let local = Pos2 {
        x: from.x - island.centre.x,
        y: from.y - island.centre.y,
    };
    dist2_to_rect(local, min, max) + (from.alt - alt).pow(2)
}

fn half_span(count: u16) -> Len {
    Len::from(count) * CELL_LEN / 2
}

fn cell_on_axis(pos: Len, count: u16) -> Option<u16> {
    let half = half_span(count);
    if count == 0 || !(-half..=half).contains(&pos) {
        return None;
    }

    let offset = pos + half;
    let mut index = offset / CELL_LEN;
    // At a boundary, positive coordinates (and zero) choose the lower index.
    if pos >= 0 && offset % CELL_LEN == 0 {
        index -= 1;
    }
    Some(index as u16)
}

/// The cells of a `cols` x `rows` footprint placed at `at` (AC10, L3991). Per axis, an even
/// count is centred on the nearest cell corner and an odd count on the nearest cell centre;
/// ties go toward the island centre, then to the lower coordinate.
///
/// A footprint that hangs off the grid is clamped to its north-west edge. Use `snap_inside`
/// to tell whether one does.
pub fn snap_rect(grid: &Grid, at: Pos2, cols: u16, rows: u16) -> CellRect {
    let clamp = |start: i64| u16::try_from(start.max(0)).unwrap_or(u16::MAX);
    CellRect {
        min: Cell {
            col: clamp(snap_start(grid.cols, at.x, cols)),
            row: clamp(snap_start(grid.rows, at.y, rows)),
        },
        cols,
        rows,
    }
}

/// `snap_rect`, or `None` when part of the footprint falls outside the grid.
pub(crate) fn snap_inside(grid: &Grid, at: Pos2, cols: u16, rows: u16) -> Option<CellRect> {
    let fits =
        |start: i64, size: u16, count: u16| start >= 0 && start + i64::from(size) <= count.into();
    let (col, row) = (
        snap_start(grid.cols, at.x, cols),
        snap_start(grid.rows, at.y, rows),
    );
    (fits(col, cols, grid.cols) && fits(row, rows, grid.rows))
        .then(|| snap_rect(grid, at, cols, rows))
}

/// The first cell index of a `size`-cell footprint centred near `pos` on an axis of `count`
/// cells. It is negative or too large when the footprint hangs off the axis.
fn snap_start(count: u16, pos: Len, size: u16) -> i64 {
    let offset = pos + half_span(count);
    // Candidate centres sit on cell corners for an even size and on cell centres for an odd one.
    let shift = if size.is_multiple_of(2) {
        0
    } else {
        CELL_LEN / 2
    };
    let below = (offset - shift).div_euclid(CELL_LEN);
    let (low, high) = (below * CELL_LEN + shift, (below + 1) * CELL_LEN + shift);
    let nearest = match (offset - low).cmp(&(high - offset)) {
        Ordering::Less => below,
        Ordering::Greater => below + 1,
        // Equidistant: take the candidate nearer the island centre, the lower one at the centre.
        Ordering::Equal if offset < half_span(count) => below + 1,
        Ordering::Equal => below,
    };
    nearest - i64::from(size / 2)
}

pub fn nearest_free(grid: &Grid, around: Cell) -> Option<Cell> {
    nearest_cell(grid, around, grid.centre(around), |cell| {
        grid.resting(cell).is_none()
    })
}

/// The cell under a point on the grid, or the nearest walkable alternative.
/// Resting squads do not affect this terrain-only query.
pub fn nearest_walkable(grid: &Grid, at: Pos2) -> Option<Cell> {
    nearest_cell(grid, grid.cell_at(at)?, at, |_| true)
}

/// Search progressively wider squares. Beyond a square of radius r the nearest
/// cell centre is at least r + 1/2 cells away, even if `at` is on a cell edge.
/// A corner of the current square can be farther than the next square's side.
fn nearest_cell(
    grid: &Grid,
    under: Cell,
    at: Pos2,
    mut allowed: impl FnMut(Cell) -> bool,
) -> Option<Cell> {
    let last_col = grid.cols.checked_sub(1)?;
    let last_row = grid.rows.checked_sub(1)?;
    let col = under.col.min(last_col);
    let row = under.row.min(last_row);
    let centre = Cell { col, row };
    if grid.walkable(centre) && allowed(centre) {
        return Some(centre);
    }

    let mut best = None;
    for radius in 1..=last_col.max(last_row) {
        let sides = |mid: u16, last: u16| {
            let low = mid.checked_sub(radius);
            let high = mid.checked_add(radius).filter(|&value| value <= last);
            low.into_iter().chain(high)
        };
        // The horizontal edges own the corners. Only visit a side if it lies on the grid.
        let columns = col.saturating_sub(radius)..=col.saturating_add(radius).min(last_col);
        let rows = row.saturating_sub(radius - 1)..=row.saturating_add(radius - 1).min(last_row);
        let horizontal =
            sides(row, last_row).flat_map(|row| columns.clone().map(move |col| Cell { col, row }));
        let vertical =
            sides(col, last_col).flat_map(|col| rows.clone().map(move |row| Cell { col, row }));
        for cell in horizontal.chain(vertical) {
            if grid.walkable(cell) && allowed(cell) {
                let key = (grid.centre(cell).dist2(at), grid.index(cell));
                if best.is_none_or(|(held, _)| key < held) {
                    best = Some((key, cell));
                }
            }
        }
        let outside = Len::from(radius) * CELL_LEN + CELL_LEN / 2;
        if best.is_some_and(|((d2, _), _)| d2 < outside * outside) {
            break;
        }
    }
    best.map(|(_, cell)| cell)
}

/// Validation only needs to know whether a route exists. Try a walk of cardinal
/// steps towards the goal without building a path. A detour still asks A*.
/// Actual movement always uses A* with its costs and cell-index tie breaks.
pub(crate) fn reachable(grid: &Grid, from: Cell, to: Cell) -> bool {
    if !grid.contains(from) || !grid.walkable(to) {
        return false;
    }
    let mut cell = from;
    while cell != to {
        if cell.col != to.col {
            let col = if cell.col < to.col {
                cell.col + 1
            } else {
                cell.col - 1
            };
            if grid.walkable(Cell { col, ..cell }) {
                cell.col = col;
                continue;
            }
        }
        if cell.row != to.row {
            let row = if cell.row < to.row {
                cell.row + 1
            } else {
                cell.row - 1
            };
            if grid.walkable(Cell { row, ..cell }) {
                cell.row = row;
                continue;
            }
        }
        return astar(grid, from, to).is_some();
    }
    true
}

/// Returns the cells to enter through the goal, starting after the origin.
pub fn astar(grid: &Grid, from: Cell, to: Cell) -> Option<Vec<Cell>> {
    if !grid.contains(from) || !grid.walkable(to) {
        return None;
    }
    if from == to {
        return Some(Vec::new());
    }

    direct_path(grid, from, to).or_else(|| search_path(grid, from, to))
}

/// An unobstructed octile path consists of diagonal and straight steps. All
/// permutations have the same cost. A* breaks ties by row, then column, so
/// take the lower-index step first until it runs out. If any preferred step
/// is blocked or slow, leave the entire choice to the weighted search.
fn direct_path(grid: &Grid, from: Cell, to: Cell) -> Option<Vec<Cell>> {
    let dc = i32::from(to.col) - i32::from(from.col);
    let dr = i32::from(to.row) - i32::from(from.row);
    let cols = from.col.abs_diff(to.col);
    let rows = from.row.abs_diff(to.row);
    let diagonal = (dc.signum(), dr.signum());
    let straight = if cols > rows {
        (dc.signum(), 0)
    } else {
        (0, dr.signum())
    };
    let mut legs = [(diagonal, cols.min(rows)), (straight, cols.abs_diff(rows))];
    legs.sort_unstable_by_key(|&((x, y), _)| (y, x));

    let mut path = Vec::with_capacity(usize::from(cols.max(rows)));
    let mut cell = from;
    for (offset, count) in legs {
        for _ in 0..count {
            let (next, _) = path_step(grid, cell, offset)?;
            if grid.slow(next) {
                return None;
            }
            path.push(next);
            cell = next;
        }
    }
    Some(path)
}

fn search_path(grid: &Grid, from: Cell, to: Cell) -> Option<Vec<Cell>> {
    let start = grid.index(from);
    let goal = grid.index(to);
    let mut open = BinaryHeap::from([Reverse((octile(from, to), start, 0))]);
    let mut costs = vec![i64::MAX; grid.flags.len()];
    let mut parents = vec![0_u32; grid.flags.len()];
    costs[start as usize] = 0;

    // Keep the lowest estimate and then the lowest cell index at the top.
    // A cheaper route supersedes its earlier entry without a tree removal.
    while let Some(Reverse((_, index, current_cost))) = open.pop() {
        if current_cost != costs[index as usize] {
            continue;
        }
        if index == goal {
            let mut path = Vec::new();
            let mut current = goal;
            while current != start {
                path.push(grid.cell_from_index(current));
                current = parents[current as usize];
            }
            path.reverse();
            return Some(path);
        }

        let cell = grid.cell_from_index(index);
        for dir in Dir8::ALL {
            let Some((next, step)) = path_step(grid, cell, dir.offset()) else {
                continue;
            };
            let next_index = grid.index(next);
            let old = costs[next_index as usize];
            let cost = current_cost + step;
            if cost >= old {
                continue;
            }

            let estimate = octile(next, to);
            costs[next_index as usize] = cost;
            parents[next_index as usize] = index;
            open.push(Reverse((cost + estimate, next_index, cost)));
        }
    }
    None
}

fn octile(from: Cell, to: Cell) -> i64 {
    let dc = i64::from(from.col.abs_diff(to.col));
    let dr = i64::from(from.row.abs_diff(to.row));
    STRAIGHT_COST * dc.max(dr) + (DIAGONAL_COST - STRAIGHT_COST) * dc.min(dr)
}

fn path_step(grid: &Grid, cell: Cell, (dc, dr): (i32, i32)) -> Option<(Cell, i64)> {
    let next = Cell {
        col: u16::try_from(i32::from(cell.col) + dc).ok()?,
        row: u16::try_from(i32::from(cell.row) + dr).ok()?,
    };
    if !grid.walkable(next) {
        return None;
    }

    let step = if dc != 0 && dr != 0 {
        if !grid.walkable(Cell {
            col: next.col,
            row: cell.row,
        }) || !grid.walkable(Cell {
            col: cell.col,
            row: next.row,
        }) {
            return None;
        }
        DIAGONAL_COST
    } else {
        STRAIGHT_COST
    };
    Some((next, if grid.slow(next) { step * 2 } else { step }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn distance_to_a_rectangle_is_to_its_nearest_point() {
        let (min, max) = (
            Pos2 {
                x: metres(0),
                y: metres(0),
            },
            Pos2 {
                x: metres(4),
                y: metres(10),
            },
        );
        assert_eq!(
            dist2_to_rect(
                Pos2 {
                    x: metres(2),
                    y: metres(5)
                },
                min,
                max
            ),
            0
        );
        assert_eq!(
            dist2_to_rect(
                Pos2 {
                    x: metres(7),
                    y: metres(5)
                },
                min,
                max
            ),
            metres(3) * metres(3)
        );
        assert_eq!(
            dist2_to_rect(
                Pos2 {
                    x: metres(7),
                    y: metres(14)
                },
                min,
                max
            ),
            metres(3) * metres(3) + metres(4) * metres(4)
        );
    }
    #[test]
    fn a_footprint_on_a_lower_deck_is_measured_in_three_dimensions() {
        use crate::{
            Layer,
            testkit::{BELLWETHER, staged},
        };
        let sim = staged(&[]).0;
        let island = &sim.islands()[usize::from(BELLWETHER.0)];
        let grid = sim.grid(BELLWETHER, Layer::Deck);
        let cells = rect(0, 0, 2, 5);
        let (min, max) = grid.rect_bounds(cells);
        assert_eq!(
            min,
            Pos2 {
                x: metres(-75),
                y: metres(-75)
            }
        );
        assert_eq!(
            max,
            Pos2 {
                x: metres(-71),
                y: metres(-65)
            }
        );
        let from = Pos3 {
            x: island.centre.x + max.x + metres(30),
            y: island.centre.y + min.y,
            alt: island.deck_alt + metres(40),
        };
        assert_eq!(
            footprint_dist2(from, island, grid, cells, island.deck_alt),
            metres(50).pow(2)
        );
    }
    use super::*;
    use crate::{decimetres, hash::Fnv64, metres};
    use std::hash::{Hash, Hasher};

    const fn c(col: u16, row: u16) -> Cell {
        Cell { col, row }
    }

    const fn rect(col: u16, row: u16, cols: u16, rows: u16) -> CellRect {
        CellRect {
            min: c(col, row),
            cols,
            rows,
        }
    }

    #[test]
    fn cells_count_from_the_north_west_corner() {
        let flagship = Grid::new(130, 130);
        let plateau = Grid::new(75, 75);
        assert_eq!(
            flagship.centre(c(0, 0)),
            Pos2 {
                x: metres(-129),
                y: metres(-129)
            }
        );
        assert_eq!(
            flagship.centre(c(64, 64)),
            Pos2 {
                x: metres(-1),
                y: metres(-1)
            }
        );
        assert_eq!(plateau.centre(c(37, 37)), Pos2 { x: 0, y: 0 });
        assert_eq!(flagship.index(c(3, 2)), 263);
        assert_eq!((flagship.cols(), flagship.rows()), (130, 130));
    }

    #[test]
    fn a_point_maps_to_its_cell() {
        let flagship = Grid::new(130, 130);
        for (x, y, expected) in [
            (metres(-1), metres(-1), Some(c(64, 64))),
            (0, 0, Some(c(64, 64))),
            (metres(-2), 5, Some(c(64, 65))),
            (metres(2), 0, Some(c(65, 64))),
            (metres(-130), metres(130), Some(c(0, 129))),
            (metres(130) + 1, 0, None),
        ] {
            assert_eq!(flagship.cell_at(Pos2 { x, y }), expected);
        }
        let plateau = Grid::new(75, 75);
        assert_eq!(plateau.cell_at(Pos2::default()), Some(c(37, 37)));
        assert_eq!(Grid::new(0, 0).cell_at(Pos2::default()), None);
    }

    #[test] // Req 33, L3991: +-65 on a flagship snaps to +-64, +-37.5 on a Plateau to +-37
    fn a_2_by_2_blocker_snaps_to_the_nearest_cell_corner_with_ties_toward_the_centre() {
        let flagship = Grid::new(130, 130);
        let at = |x_m, y_m| Pos2 {
            x: metres(x_m),
            y: metres(y_m),
        };
        assert_eq!(snap_rect(&flagship, at(65, -65), 2, 2), rect(96, 32, 2, 2));
        assert_eq!(snap_rect(&flagship, at(-65, 65), 2, 2), rect(32, 96, 2, 2));
        let plateau = Grid::new(75, 75);
        let pylon = Pos2 {
            x: 0,
            y: -decimetres(375),
        };
        assert_eq!(snap_rect(&plateau, pylon, 2, 2), rect(36, 18, 2, 2));
    }

    #[test] // AC10: an odd count centres on the nearest cell centre
    fn an_odd_footprint_snaps_to_a_cell_centre() {
        let flagship = Grid::new(130, 130);
        // (118, -15) m: x is a corner (even count), y is a cell centre (odd count)
        let outcrop = Pos2 {
            x: metres(118),
            y: metres(-15),
        };
        assert_eq!(snap_rect(&flagship, outcrop, 2, 5), rect(123, 55, 2, 5));
    }

    #[test]
    fn a_footprint_that_hangs_off_the_grid_is_not_inside() {
        let plateau = Grid::new(75, 75);
        let at = |x_m| Pos2 {
            x: metres(x_m),
            y: 0,
        };
        assert!(snap_inside(&plateau, at(0), 2, 2).is_some());
        assert!(snap_inside(&plateau, at(74), 2, 2).is_some());
        assert!(snap_inside(&plateau, at(75), 2, 2).is_none());
        assert!(snap_inside(&plateau, at(-75), 2, 2).is_none());
        assert!(snap_inside(&plateau, at(-74), 2, 2).is_some());
    }

    #[test]
    fn one_squad_rests_per_cell() {
        let mut grid = Grid::new(3, 3);
        let cell = c(0, 1);
        grid.set_resting(cell, Some(SquadId(1)));
        assert_eq!(grid.resting(cell), Some(SquadId(1)));
        assert_eq!(grid.resting(c(3, 0)), None);
        grid.set_resting(c(3, 0), Some(SquadId(2)));
        assert_eq!(grid.resting(cell), Some(SquadId(1)));
        grid.set_resting(cell, None);
        assert_eq!(grid.resting(cell), None);
    }

    #[test]
    fn blocked_and_outside_cells_are_not_walkable() {
        let mut grid = Grid::new(130, 130);
        grid.set_blocked(rect(10, 10, 2, 2), true);
        for cell in [
            c(10, 10),
            c(11, 10),
            c(10, 11),
            c(11, 11),
            c(130, 0),
            c(0, 130),
        ] {
            assert!(!grid.walkable(cell), "{cell:?}");
        }
        assert!(grid.walkable(c(12, 10)));
    }

    #[test]
    fn only_walkability_changes_bump_the_revision() {
        let mut grid = Grid::new(4, 4);
        let area = rect(1, 1, 2, 2);
        assert_eq!(grid.revision(), 0);
        grid.set_blocked(area, true);
        assert_eq!(grid.revision(), 1);
        grid.set_slow(area, true);
        assert_eq!(grid.revision(), 2);
        grid.set_blocked(area, false);
        assert_eq!(grid.revision(), 3);
        grid.set_blocked(area, false);
        grid.set_slow(area, true);
        grid.set_slow(rect(4, 0, 1, 1), true);
        grid.set_resting(c(2, 2), Some(SquadId(1)));
        assert_eq!(grid.revision(), 3);
        assert!(grid.walkable(c(1, 1)));
        assert!(grid.slow(c(1, 1)));
        assert!(!grid.slow(c(4, 0)));
    }

    #[test] // arch 3.11: removed cells never come back
    fn removed_cells_are_not_walkable_and_stay_removed() {
        let mut grid = Grid::new(4, 4);
        let area = rect(1, 1, 2, 2);
        grid.set_removed(area);
        assert_eq!(grid.revision(), 1);
        assert!(!grid.walkable(c(1, 1)) && !grid.walkable(c(2, 2)));
        assert!(grid.walkable(c(0, 0)));
        grid.set_blocked(area, false);
        assert!(!grid.walkable(c(1, 1)));
        assert_eq!(grid.revision(), 1);
        grid.set_removed(area); // changes nothing, but every call adds 1 (M2 Task 7b)
        assert!(!grid.walkable(c(1, 1)));
        assert_eq!(grid.revision(), 2);
    }

    #[test]
    fn the_nearest_free_cell_breaks_ties_by_index() {
        let mut grid = Grid::new(21, 21);
        let around = c(10, 10);
        assert_eq!(nearest_free(&grid, around), Some(around));
        grid.set_resting(around, Some(SquadId(1)));
        assert_eq!(nearest_free(&grid, around), Some(c(10, 9)));

        grid.set_blocked(rect(10, 9, 1, 1), true);
        grid.set_blocked(rect(9, 10, 1, 1), true);
        grid.set_resting(c(11, 10), Some(SquadId(2)));
        grid.set_resting(c(10, 11), Some(SquadId(3)));
        assert_eq!(nearest_free(&grid, around), Some(c(9, 9)));

        let mut full = Grid::new(1, 1);
        full.set_resting(c(0, 0), Some(SquadId(1)));
        assert_eq!(nearest_free(&full, c(0, 0)), None);
    }

    #[test]
    fn route_validation_matches_astar_for_every_three_by_three_blocking_pattern() {
        let cells = (0..3).flat_map(|row| (0..3).map(move |col| c(col, row)));
        for mask in 0..512_u16 {
            let mut grid = Grid::new(3, 3);
            for (index, cell) in cells.clone().enumerate() {
                let area = rect(cell.col, cell.row, 1, 1);
                grid.set_blocked(area, mask & (1 << index) != 0);
                grid.set_slow(area, index % 2 == 0);
            }
            for from in cells.clone() {
                for to in cells.clone() {
                    assert_eq!(
                        reachable(&grid, from, to),
                        astar(&grid, from, to).is_some(),
                        "mask {mask}, {from:?} to {to:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn expanding_squares_match_full_scans_for_free_and_walkable_cells() {
        let mut grid = Grid::new(13, 9);
        grid.set_blocked(rect(2, 1, 8, 7), true);
        grid.set_removed(rect(10, 4, 3, 3));
        grid.set_resting(c(1, 3), Some(SquadId(1)));
        grid.set_resting(c(6, 8), Some(SquadId(2)));
        let nearest = |point: Pos2, free: bool| {
            (0..grid.rows())
                .flat_map(|row| (0..grid.cols()).map(move |col| c(col, row)))
                .filter(|&cell| grid.walkable(cell) && (!free || grid.resting(cell).is_none()))
                .min_by_key(|&cell| (grid.centre(cell).dist2(point), grid.index(cell)))
        };
        for row in 0..=grid.rows() {
            for col in 0..=grid.cols() {
                let cell = c(col, row);
                let centre = grid.centre(cell);
                assert_eq!(nearest_free(&grid, cell), nearest(centre, true));
                for dx in [-CELL_LEN / 2, -1, 0, CELL_LEN / 2] {
                    for dy in [-CELL_LEN / 2, 0, 1, CELL_LEN / 2] {
                        let at = Pos2 {
                            x: centre.x + dx,
                            y: centre.y + dy,
                        };
                        let expected = grid.cell_at(at).and_then(|under| {
                            grid.walkable(under)
                                .then_some(under)
                                .or_else(|| nearest(at, false))
                        });
                        assert_eq!(nearest_walkable(&grid, at), expected, "{at:?}");
                    }
                }
            }
        }
        let outside = c(u16::MAX, u16::MAX);
        assert_eq!(
            nearest_free(&grid, outside),
            nearest(grid.centre(outside), true)
        );
        assert_eq!(nearest_free(&Grid::new(0, 0), c(0, 0)), None);
    }

    #[test]
    fn a_single_occupied_cell_only_checks_the_neighbourhood() {
        let grid = Grid::new(130, 130);
        let under = c(64, 64);
        let calls = std::cell::Cell::new(0);
        let found = nearest_cell(&grid, under, grid.centre(under), |cell| {
            calls.set(calls.get() + 1);
            cell != under
        });
        assert_eq!(found, Some(c(64, 63)));
        assert_eq!(calls.get(), 9);
    }

    #[test]
    fn a_search_without_a_free_cell_visits_each_cell_once() {
        for (cols, rows) in [(130, 130), (1, 13), (31, 1), (6, 9)] {
            let grid = Grid::new(cols, rows);
            let under = c(cols / 2, rows / 2);
            let mut visits = vec![0; grid.flags.len()];
            let found = nearest_cell(&grid, under, grid.centre(under), |cell| {
                visits[grid.index(cell) as usize] += 1;
                false
            });
            assert_eq!(found, None);
            assert!(visits.into_iter().all(|count| count == 1));
        }
    }

    #[test]
    fn grids_with_the_same_cells_hash_the_same() {
        fn prepared() -> Grid {
            let mut grid = Grid::new(3, 3);
            grid.set_slow(rect(0, 0, 2, 1), true);
            grid.set_blocked(rect(2, 2, 1, 1), true);
            grid.set_resting(c(1, 0), Some(SquadId(1)));
            grid
        }
        fn hash(grid: &Grid) -> u64 {
            let mut hasher = Fnv64::default();
            grid.hash(&mut hasher);
            hasher.finish()
        }

        let first = prepared();
        let mut second = prepared();
        assert_eq!(hash(&first), hash(&second));
        second.set_resting(c(0, 2), Some(SquadId(2)));
        assert_ne!(hash(&first), hash(&second));
    }

    mod astar_tests {
        use super::*;

        #[test]
        fn direct_paths_match_the_full_search_in_every_direction() {
            let grid = Grid::new(9, 7);
            let cells =
                (0..grid.rows()).flat_map(|row| (0..grid.cols()).map(move |col| c(col, row)));
            for from in cells.clone() {
                for to in cells.clone() {
                    assert_eq!(
                        direct_path(&grid, from, to),
                        search_path(&grid, from, to),
                        "{from:?} to {to:?}"
                    );
                }
            }
        }

        #[test]
        fn direct_paths_defer_to_search_on_slow_steps_and_blocked_corners() {
            let mut grid = Grid::new(6, 4);
            let (from, to) = (c(0, 0), c(5, 3));
            grid.set_slow(rect(1, 0, 1, 1), true);
            assert_eq!(direct_path(&grid, from, to), None);
            assert_eq!(astar(&grid, from, to), search_path(&grid, from, to));
            grid.set_slow(rect(1, 0, 1, 1), false);
            grid.set_blocked(rect(2, 1, 1, 1), true);
            assert_eq!(direct_path(&grid, from, to), None);
            assert_eq!(astar(&grid, from, to), search_path(&grid, from, to));
        }

        #[test]
        fn a_straight_path_is_straight() {
            let grid = Grid::new(10, 10);
            assert_eq!(
                astar(&grid, c(0, 0), c(3, 0)),
                Some(vec![c(1, 0), c(2, 0), c(3, 0)])
            );
        }

        #[test]
        fn a_diagonal_path_is_diagonal() {
            let grid = Grid::new(10, 10);
            assert_eq!(astar(&grid, c(0, 0), c(2, 2)), Some(vec![c(1, 1), c(2, 2)]));
        }

        #[test]
        fn equal_paths_are_decided_by_cell_index() {
            let grid = Grid::new(10, 10);
            assert_eq!(
                astar(&grid, c(0, 0), c(3, 1)),
                Some(vec![c(1, 0), c(2, 0), c(3, 1)])
            );
        }

        #[test]
        fn no_diagonal_passes_a_blocked_corner() {
            let mut grid = Grid::new(3, 3);
            grid.set_blocked(rect(1, 0, 1, 1), true);
            assert_eq!(astar(&grid, c(0, 0), c(1, 1)), Some(vec![c(0, 1), c(1, 1)]));
            grid.set_blocked(rect(0, 1, 1, 1), true);
            assert_eq!(astar(&grid, c(0, 0), c(1, 1)), None);
        }

        #[test]
        fn a_step_into_a_slow_cell_costs_double() {
            let mut grid = Grid::new(3, 2);
            grid.set_slow(rect(1, 0, 1, 1), true);
            assert_eq!(astar(&grid, c(0, 0), c(2, 0)), Some(vec![c(1, 1), c(2, 0)]));
        }

        #[test]
        fn a_slow_cell_is_crossed_when_there_is_no_other_way() {
            let mut grid = Grid::new(3, 1);
            grid.set_slow(rect(1, 0, 1, 1), true);
            assert_eq!(astar(&grid, c(0, 0), c(2, 0)), Some(vec![c(1, 0), c(2, 0)]));
        }

        #[test]
        fn a_walled_off_goal_has_no_path() {
            let mut grid = Grid::new(10, 10);
            grid.set_blocked(rect(5, 0, 1, 10), true);
            assert_eq!(astar(&grid, c(0, 0), c(9, 9)), None);
        }

        #[test]
        fn a_blocked_goal_has_no_path_and_the_start_is_its_own_goal() {
            let mut grid = Grid::new(3, 3);
            grid.set_blocked(rect(1, 1, 1, 1), true);
            assert_eq!(astar(&grid, c(0, 0), c(1, 1)), None);
            assert_eq!(astar(&grid, c(0, 0), c(0, 0)), Some(vec![]));
            assert_eq!(astar(&grid, c(1, 1), c(1, 1)), None);
            assert_eq!(astar(&grid, c(3, 0), c(2, 1)), None);
            assert_eq!(astar(&grid, c(2, 1), c(3, 0)), None);
        }

        #[test]
        fn a_flagship_deck_is_crossed_corner_to_corner() {
            let grid = Grid::new(130, 130);
            let expected: Vec<_> = (1..130).map(|i| c(i, i)).collect();
            assert_eq!(astar(&grid, c(0, 0), c(129, 129)), Some(expected));
        }
    }
}
