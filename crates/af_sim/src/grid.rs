//! Island-local cell geometry, walkability and resting squads.

use std::collections::{BTreeMap, BTreeSet};

use crate::{CELL_LEN, Cell, CellRect, Dir8, Len, Pos2, SquadId};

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

    #[cfg_attr(not(test), expect(dead_code, reason = "first used by M2"))]
    pub(crate) fn set_blocked(&mut self, rect: CellRect, blocked: bool) {
        self.set_flag(rect, BLOCKED, blocked);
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

    #[cfg_attr(not(test), expect(dead_code, reason = "first used by M2"))]
    fn set_flag(&mut self, rect: CellRect, mask: u8, enabled: bool) {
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
        if changed {
            self.revision += 1;
        }
    }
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

pub fn nearest_free(grid: &Grid, around: Cell) -> Option<Cell> {
    let mut best = None;
    for row in 0..grid.rows {
        for col in 0..grid.cols {
            let cell = Cell { col, row };
            if !grid.walkable(cell) || grid.resting(cell).is_some() {
                continue;
            }

            let dc = i64::from(col) - i64::from(around.col);
            let dr = i64::from(row) - i64::from(around.row);
            let key = (dc * dc + dr * dr, grid.index(cell));
            if best.is_none_or(|(best_key, _)| key < best_key) {
                best = Some((key, cell));
            }
        }
    }
    best.map(|(_, cell)| cell)
}

/// Returns the cells to enter through the goal, starting after the origin.
pub fn astar(grid: &Grid, from: Cell, to: Cell) -> Option<Vec<Cell>> {
    if !grid.contains(from) || !grid.walkable(to) {
        return None;
    }
    if from == to {
        return Some(Vec::new());
    }

    let start = grid.index(from);
    let goal = grid.index(to);
    let mut open = BTreeSet::from([(octile(from, to), start)]);
    let mut costs = vec![i64::MAX; grid.flags.len()];
    let mut parents = vec![0_u32; grid.flags.len()];
    costs[start as usize] = 0;

    while let Some((_, index)) = open.pop_first() {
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
            let Some((next, step)) = path_step(grid, cell, dir) else {
                continue;
            };
            let next_index = grid.index(next);
            let old = costs[next_index as usize];
            let cost = costs[index as usize] + step;
            if cost >= old {
                continue;
            }

            let estimate = octile(next, to);
            if old != i64::MAX {
                open.remove(&(old + estimate, next_index));
            }
            costs[next_index as usize] = cost;
            parents[next_index as usize] = index;
            open.insert((cost + estimate, next_index));
        }
    }
    None
}

fn octile(from: Cell, to: Cell) -> i64 {
    let dc = i64::from(from.col.abs_diff(to.col));
    let dr = i64::from(from.row.abs_diff(to.row));
    STRAIGHT_COST * dc.max(dr) + (DIAGONAL_COST - STRAIGHT_COST) * dc.min(dr)
}

fn path_step(grid: &Grid, cell: Cell, dir: Dir8) -> Option<(Cell, i64)> {
    let (dc, dr) = dir.offset();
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
    use super::*;
    use crate::{hash::Fnv64, metres};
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
