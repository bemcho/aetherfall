//! The altitude of the Table's ground. Whatever stands in the city asks for the ground height;
//! whatever hangs from the city's root asks for the root height.

use std::{error::Error, fmt};

use super::layout::TableLayout;

impl TableLayout {
    /// The altitude of the city's root, which the sky, the Fallow islands, their ring and the
    /// flagships hang from.
    pub fn root_height_m(&self) -> f32 {
        self.deck.top_alt_m as f32
    }

    /// The altitude of the ground at a map point (east, south): the street's on a street, the
    /// nearest street's elsewhere in the street grid, and the root's outside it or without one.
    pub fn ground_height_m(&self, at_m: [f32; 2]) -> f32 {
        let above_root_m = self
            .street_grid
            .as_ref()
            .and_then(|streets| streets.height_m(at_m));
        self.root_height_m() + above_root_m.unwrap_or(0.0)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum StreetGridError {
    /// The cells do not fill whole rows of `columns`.
    UnevenRows {
        columns: usize,
        cells: usize,
    },
    NotFinite {
        cell: usize,
    },
    NoStreet,
}

impl fmt::Display for StreetGridError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnevenRows { columns, cells } => {
                write!(
                    formatter,
                    "{cells} street cells do not fill rows of {columns}"
                )
            }
            Self::NotFinite { cell } => {
                write!(formatter, "street cell {cell}: the height must be finite")
            }
            Self::NoStreet => write!(formatter, "the street grid has no street cell"),
        }
    }
}

impl Error for StreetGridError {}

/// Heights over the city's root on cells of 1 m. A cell off the streets has the height of the
/// nearest street cell.
#[derive(Debug)]
pub struct StreetGrid {
    north_west_m: [i32; 2],
    columns: usize,
    is_street: Vec<bool>,
    heights_m: Vec<f32>,
}

impl StreetGrid {
    /// `street_heights_m` holds rows of `columns` cells from the north-west corner, west to east
    /// and north to south, with `None` off the streets.
    pub fn new(
        north_west_m: [i32; 2],
        columns: usize,
        street_heights_m: &[Option<f32>],
    ) -> Result<Self, StreetGridError> {
        let cells = street_heights_m.len();
        if columns == 0 || !cells.is_multiple_of(columns) {
            return Err(StreetGridError::UnevenRows { columns, cells });
        }
        if let Some(cell) = street_heights_m
            .iter()
            .position(|height_m| height_m.is_some_and(|height_m| !height_m.is_finite()))
        {
            return Err(StreetGridError::NotFinite { cell });
        }
        let is_street = street_heights_m.iter().map(Option::is_some).collect();
        let street_rows = nearest_street_rows(street_heights_m, columns);
        let heights_m = (0..cells)
            .map(|cell| {
                nearest_street(&street_rows, columns, cell)
                    .and_then(|street| street_heights_m[street])
            })
            .collect::<Option<Vec<f32>>>()
            .filter(|heights_m| !heights_m.is_empty())
            .ok_or(StreetGridError::NoStreet)?;
        Ok(Self {
            north_west_m,
            columns,
            is_street,
            heights_m,
        })
    }

    /// Street height in metres above the root, or `None` off the streets or outside the grid.
    pub fn street_height_m(&self, at_m: [f32; 2]) -> Option<f32> {
        let cell = self.cell_index(at_m)?;
        self.is_street[cell].then_some(self.heights_m[cell])
    }

    /// The ground's height over the root at a map point (east, south), or `None` outside the grid.
    fn height_m(&self, at_m: [f32; 2]) -> Option<f32> {
        self.cell_index(at_m).map(|cell| self.heights_m[cell])
    }

    fn cell_index(&self, at_m: [f32; 2]) -> Option<usize> {
        let [east_m, south_m] = [0, 1].map(|axis| at_m[axis] - self.north_west_m[axis] as f32);
        let column = cell_along(east_m, self.columns)?;
        let row = cell_along(south_m, self.heights_m.len() / self.columns)?;
        Some(row * self.columns + column)
    }
}

fn cell_along(offset_m: f32, cells: usize) -> Option<usize> {
    (0.0..cells as f32)
        .contains(&offset_m)
        .then_some(offset_m as usize)
}

/// For each cell, the row of the nearest street cell in its own column, the northern one on a tie.
fn nearest_street_rows(street_heights_m: &[Option<f32>], columns: usize) -> Vec<Option<usize>> {
    let rows = street_heights_m.len() / columns;
    let mut nearest = vec![None; street_heights_m.len()];
    for column in 0..columns {
        let cell_in = |row: usize| row * columns + column;
        let mut north = None;
        for row in 0..rows {
            if street_heights_m[cell_in(row)].is_some() {
                north = Some(row);
            }
            nearest[cell_in(row)] = north;
        }
        let mut south = None;
        for row in (0..rows).rev() {
            if street_heights_m[cell_in(row)].is_some() {
                south = Some(row);
            }
            let known = &mut nearest[cell_in(row)];
            if south.is_some_and(|south| known.is_none_or(|north| south - row < row - north)) {
                *known = south;
            }
        }
    }
    nearest
}

/// The street cell nearest to `cell`; on a tie the northernmost, then the westernmost of them.
/// Columns are searched outwards until none of them can hold a nearer street.
fn nearest_street(street_rows: &[Option<usize>], columns: usize, cell: usize) -> Option<usize> {
    let (row, column) = (cell / columns, cell % columns);
    let mut best: Option<(usize, usize, usize)> = None;
    for aside in 0..columns {
        if best.is_some_and(|(squared, _, _)| aside * aside > squared) {
            break;
        }
        let west = column.checked_sub(aside);
        let east = Some(column + aside).filter(|&east| east < columns);
        for street_column in [west, east].into_iter().flatten() {
            if let Some(street_row) = street_rows[row * columns + street_column] {
                let squared = aside.pow(2) + row.abs_diff(street_row).pow(2);
                let found = (squared, street_row, street_column);
                best = Some(best.map_or(found, |best| best.min(found)));
            }
        }
    }
    best.map(|(_, street_row, street_column)| street_row * columns + street_column)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::layout::builtin_table;

    const ROOT_M: f32 = 1_600.0;

    /// A city of 5 by 3 m whose north-west corner is at 2 m west and 1 m north.
    fn small_city() -> TableLayout {
        let mut table = builtin_table();
        let streets = [
            [Some(1.0), None, None, None, Some(9.0)],
            [None, None, None, None, None],
            [None, None, Some(-1.5), None, None],
        ];
        table.street_grid = Some(StreetGrid::new([-2, -1], 5, streets.as_flattened()).unwrap());
        table
    }

    #[test]
    fn a_filled_hole_has_ground_but_no_street() {
        let city = small_city();
        let grid = city.street_grid.as_ref().unwrap();
        let hole = [1.5, 1.5];
        assert_eq!(grid.street_height_m(hole), None);
        assert_eq!(city.ground_height_m(hole), ROOT_M - 1.5);
    }

    #[test]
    fn both_bridge_seams_keep_raw_support_separate_from_water_and_gaps() {
        let mut table = builtin_table();
        let west = Some(2.0);
        let deck = Some(2.25);
        let east = Some(2.125);
        // A continuous crossing, a missing plank on its south edge and open water beyond.
        // Neither the water sheet nor the hole contributes a raw street height.
        let streets = [
            [west, west, deck, deck, deck, east, east],
            [west, west, deck, None, deck, east, east],
            [west, west, None, None, None, east, east],
        ];
        table.street_grid = Some(StreetGrid::new([-3, 0], 7, streets.as_flattened()).unwrap());
        let grid = table.street_grid.as_ref().unwrap();
        let crossing = [
            (-1.01, 2.0),
            (-1.0, 2.25),
            (-0.99, 2.25),
            (0.5, 2.25),
            (1.99, 2.25),
            (2.0, 2.125),
            (2.01, 2.125),
        ];
        for (x, rise) in crossing.into_iter().chain(crossing.into_iter().rev()) {
            let at = [x, 0.5];
            assert_eq!(grid.street_height_m(at), Some(rise), "at {at:?}");
            assert_eq!(table.ground_height_m(at), ROOT_M + rise, "at {at:?}");
        }
        for at in [[0.5, 1.5], [-0.5, 2.5], [0.5, 2.5], [1.5, 2.5]] {
            assert_eq!(grid.street_height_m(at), None, "at {at:?}");
            assert_eq!(table.ground_height_m(at), ROOT_M + 2.25, "at {at:?}");
        }
    }

    #[test]
    fn street_cells_include_their_north_and_west_edges_only() {
        let streets = [Some(0.0), Some(-2.5), None, Some(3.0)];
        let grid = StreetGrid::new([-3, 5], 2, &streets).unwrap();
        assert_eq!(grid.street_height_m([-3.0, 5.0]), Some(0.0));
        assert_eq!(grid.street_height_m([-2.01, 5.99]), Some(0.0));
        assert_eq!(grid.street_height_m([-2.0, 5.5]), Some(-2.5));
        assert_eq!(grid.street_height_m([-2.0, 6.0]), Some(3.0));
        assert_eq!(grid.street_height_m([-1.01, 6.99]), Some(3.0));
        for outside in [[-3.01, 5.0], [-3.0, 4.99], [-1.0, 6.0], [-2.0, 7.0]] {
            assert_eq!(grid.street_height_m(outside), None, "at {outside:?}");
        }
    }

    #[test]
    fn the_ground_on_a_street_is_the_streets() {
        let city = small_city();
        assert_eq!(city.ground_height_m([-1.5, -0.5]), ROOT_M + 1.0);
        assert_eq!(city.ground_height_m([0.0, 1.0]), ROOT_M - 1.5);
    }

    #[test]
    fn the_ground_off_the_streets_is_the_nearest_streets() {
        let city = small_city();
        assert_eq!(city.ground_height_m([-1.5, 0.5]), ROOT_M + 1.0);
        assert_eq!(city.ground_height_m([1.5, -0.5]), ROOT_M + 9.0);
        assert_eq!(city.ground_height_m([1.5, 1.5]), ROOT_M - 1.5);
    }

    #[test]
    fn a_tie_goes_to_the_northern_street_and_then_to_the_western() {
        let streets = [Some(2.0), None, Some(7.0)];
        let north_to_south = StreetGrid::new([0, 0], 1, &streets).unwrap();
        assert_eq!(north_to_south.height_m([0.5, 1.5]), Some(2.0));
        let west_to_east = StreetGrid::new([0, 0], 3, &streets).unwrap();
        assert_eq!(west_to_east.height_m([1.5, 0.5]), Some(2.0));
        // The southern street lies west of the northern one here, and as far away.
        let slanted = [
            None,
            None,
            Some(7.0),
            None,
            None,
            None,
            Some(2.0),
            None,
            None,
        ];
        let slanted = StreetGrid::new([0, 0], 3, &slanted).unwrap();
        assert_eq!(slanted.height_m([1.5, 1.5]), Some(7.0));
    }

    #[test]
    fn the_ground_outside_the_grid_is_the_root() {
        let city = small_city();
        for outside in [[-2.1, 0.0], [3.0, 0.0], [0.0, -1.1], [0.0, 2.0]] {
            assert_eq!(city.ground_height_m(outside), ROOT_M, "at {outside:?}");
        }
    }

    #[test]
    fn the_ground_without_a_grid_is_the_root_everywhere() {
        let table = builtin_table();
        assert_eq!(table.root_height_m(), ROOT_M);
        for at_m in [[0.0, 0.0], [40.0, -60.0], [1_500.0, -250.0]] {
            assert_eq!(table.ground_height_m(at_m), ROOT_M, "at {at_m:?}");
        }
    }

    #[test]
    fn every_cell_has_the_street_that_a_search_of_all_streets_finds() {
        const COLUMNS: usize = 13;
        let streets: Vec<_> = (0..COLUMNS * 11)
            .map(|cell| (cell * cell % 17 == 4).then_some(cell as f32))
            .collect();
        let grid = StreetGrid::new([0, 0], COLUMNS, &streets).unwrap();
        for (cell, &height_m) in grid.heights_m.iter().enumerate() {
            let (row, column) = (cell / COLUMNS, cell % COLUMNS);
            let centre = [column as f32 + 0.5, row as f32 + 0.5];
            assert_eq!(grid.street_height_m(centre), streets[cell], "cell {cell}");
            let nearest = (0..streets.len())
                .filter(|&street| streets[street].is_some())
                .min_by_key(|street| {
                    let (street_row, street_column) = (street / COLUMNS, street % COLUMNS);
                    let squared =
                        row.abs_diff(street_row).pow(2) + column.abs_diff(street_column).pow(2);
                    (squared, street_row, street_column)
                })
                .unwrap();
            assert_eq!(height_m, nearest as f32, "cell {cell}");
        }
    }

    #[test]
    fn a_grid_that_cannot_answer_is_refused() {
        let refused = |columns, heights_m: &[Option<f32>]| {
            StreetGrid::new([0, 0], columns, heights_m).unwrap_err()
        };
        assert_eq!(
            refused(2, &[Some(1.0); 3]),
            StreetGridError::UnevenRows {
                columns: 2,
                cells: 3
            }
        );
        assert_eq!(
            refused(0, &[Some(1.0)]),
            StreetGridError::UnevenRows {
                columns: 0,
                cells: 1
            }
        );
        assert_eq!(
            refused(2, &[Some(1.0), Some(f32::NAN)]),
            StreetGridError::NotFinite { cell: 1 }
        );
        assert_eq!(refused(2, &[None; 4]), StreetGridError::NoStreet);
        assert_eq!(refused(2, &[]), StreetGridError::NoStreet);
    }
}
