//! Deck-cell opacity from the viewing seat's sight circles.

use af_sim::{CELL_LEN, LEN_PER_M};

pub struct Viewer {
    pub at: [f32; 3],
    pub sight: f32,
}

pub const FOG_ALPHA: u8 = 115; // Look value: unseen deck is 45% darker.

pub fn mask(
    cols: u16,
    rows: u16,
    north_west: [f32; 3],
    viewers: &[Viewer],
    gone: &[[u16; 4]],
) -> Vec<u8> {
    const CELL_M: f32 = (CELL_LEN / LEN_PER_M) as f32;
    let [west, alt, north] = north_west;
    let width = usize::from(cols);
    let mut alpha = vec![FOG_ALPHA; width * usize::from(rows)];
    for row in 0..rows {
        for col in 0..cols {
            let x = west + (f32::from(col) + 0.5) * CELL_M;
            let z = north + (f32::from(row) + 0.5) * CELL_M;
            if viewers.iter().any(|viewer| {
                let [vx, vy, vz] = viewer.at;
                let (dx, dy, dz) = (x - vx, alt - vy, z - vz);
                dx * dx + dy * dy + dz * dz <= viewer.sight * viewer.sight
            }) {
                alpha[usize::from(row) * width + usize::from(col)] = 0;
            }
        }
    }
    for &[col, row, cols, rows] in gone {
        let start = usize::from(col);
        let end = start + usize::from(cols);
        for row in usize::from(row)..usize::from(row) + usize::from(rows) {
            let offset = row * width;
            alpha[offset + start..offset + end].fill(0);
        }
    }
    alpha
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_within_a_viewers_sight_are_clear() {
        let nw = [-75.0, 420.0, -75.0];
        let viewers = [Viewer {
            at: [0.0, 420.0, 0.0],
            sight: 40.0,
        }];
        let alpha = mask(75, 75, nw, &viewers, &[]);
        let at = |col: usize, row: usize| alpha[row * 75 + col];
        assert_eq!(at(37, 37), 0);
        assert_eq!(at(57, 37), 0);
        assert_eq!(at(58, 37), FOG_ALPHA);
        assert_eq!(mask(75, 75, nw, &[], &[]), vec![FOG_ALPHA; 75 * 75]);
    }

    #[test]
    fn a_viewer_on_a_higher_deck_clears_by_3d_distance() {
        for (sight, expected) in [(45.0, FOG_ALPHA), (50.0, 0)] {
            let viewers = [Viewer {
                at: [-30.0, 460.0, 0.0],
                sight,
            }];
            assert_eq!(mask(1, 1, [-1.0, 420.0, -1.0], &viewers, &[]), [expected]);
        }
    }

    #[test]
    fn a_fallen_section_is_not_shaded() {
        let alpha = mask(75, 75, [-75.0, 420.0, -75.0], &[], &[[0, 38, 75, 37]]);
        assert_eq!(&alpha[..38 * 75], vec![FOG_ALPHA; 38 * 75]);
        assert_eq!(&alpha[38 * 75..], vec![0; 37 * 75]);
    }
}
