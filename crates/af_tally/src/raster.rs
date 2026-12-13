//! The integer height field of a Tally and the filters that make its crown printable.
//!
//! Heights are in units of 0.01 mm and row 0 is the back of the Tally (plan D1). Everything here
//! is integer arithmetic, so a raster is the same on every machine and can be pinned by
//! [`raster_hash`]. The table the Tally stands on is z = 0 and surrounds the field: a sample
//! beyond the field counts as 0 in every filter.

use crate::data::FilterRules;
use af_sim::hash::Fnv64;
use std::hash::Hasher;
use std::iter::successors;
use std::ops::Range;

/// 2 + √2 in thousandths: an octagon of radius `r` has `b = round(r / (2 + √2))` diagonal steps
/// (plan D3).
const OCTAGON_RATIO_THOUSANDTHS: u32 = 3_414;

/// Which half of a Braid a crown sample belongs to; any other Tally is `Whole`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Half {
    Whole,
    Left,
    Right,
}

impl Half {
    fn code(self) -> u8 {
        match self {
            Half::Whole => 0,
            Half::Left => 1,
            Half::Right => 2,
        }
    }
}

/// What a sample of the raster is part of (plan D10). Labels only: the filters never move them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    Outside,
    Tread,
    Step,
    /// `high` is true where the crown's pattern value is at least one half.
    Crown {
        half: Half,
        high: bool,
    },
    Inlay,
    Seat,
    Seam,
    Key,
    EdgeGlow,
}

impl Region {
    /// The byte [`raster_hash`] folds in: Outside 0, Tread 1, Step 2,
    /// Crown 3 to 8 (`3 + 2 * half + high`, the halves numbered Whole, Left, Right), Inlay 9,
    /// Seat 10, Seam 11, Key 12, EdgeGlow 13. A pinned raster hash depends on every one of these numbers.
    fn code(self) -> u8 {
        match self {
            Region::Outside => 0,
            Region::Tread => 1,
            Region::Step => 2,
            Region::Crown { half, high } => 3 + 2 * half.code() + u8::from(high),
            Region::Inlay => 9,
            Region::Seat => 10,
            Region::Seam => 11,
            Region::Key => 12,
            Region::EdgeGlow => 13,
        }
    }
}

/// The samples of one raster, row by row: heights `z` in units of 10 µm and the `region` of each
/// sample. Row 0 is the back of the Tally (plan D1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeightField {
    pub width: u32,
    pub height: u32,
    pub z: Vec<i32>,
    pub region: Vec<Region>,
}

impl HeightField {
    /// A field of the table: every height 0, every region `Outside`.
    pub fn new(width: u32, height: u32) -> HeightField {
        let samples = width as usize * height as usize;
        HeightField {
            width,
            height,
            z: vec![0; samples],
            region: vec![Region::Outside; samples],
        }
    }

    /// Where the sample of column `col` and row `row` sits in `z` and `region`.
    pub fn index(&self, col: u32, row: u32) -> usize {
        debug_assert!(
            col < self.width && row < self.height,
            "sample ({col}, {row}) is off the raster"
        );
        row as usize * self.width as usize + col as usize
    }
}

/// The octagon of a filter radius as `(a, b)`: the square `[-a, a]²` dilated by `b` lattice
/// diagonal steps, that is `|x| <= a + 2b`, `|y| <= a + 2b` and `|x| + |y| <= 2a + 2b` (plan D3).
///
/// The four passes of a filter cover all of it when `a` is at least 1, which holds for every
/// radius but 0 and 2.
pub fn octagon(radius_px: u32) -> (u32, u32) {
    let rounding = OCTAGON_RATIO_THOUSANDTHS / 2;
    let diagonal_steps = (radius_px * 1_000 + rounding) / OCTAGON_RATIO_THOUSANDTHS;
    (radius_px - 2 * diagonal_steps, diagonal_steps)
}

/// Erosion, then dilation, with the octagon of `radius_px`: removes any ridge narrower than
/// `2 * radius_px + 1` samples.
pub fn opening(field: &mut HeightField, radius_px: u32) {
    morph_field(field, radius_px, &[Morph::Erosion, Morph::Dilation]);
}

/// Dilation, then erosion, with the octagon of `radius_px`: fills any groove narrower than
/// `2 * radius_px + 1` samples.
pub fn closing(field: &mut HeightField, radius_px: u32) {
    morph_field(field, radius_px, &[Morph::Dilation, Morph::Erosion]);
}

/// The opening, then the closing, with the radii of `filters` taken from µm to samples at
/// `step_um` per sample (ADD L679).
pub fn settle(field: &mut HeightField, filters: &FilterRules, step_um: i32) {
    opening(field, samples_in(filters.opening_radius_um, step_um));
    closing(field, samples_in(filters.closing_radius_um, step_um));
}

/// FNV-1a over the width and height (`u32`, little-endian), then every height (`i32`,
/// little-endian), then every region code (`u8`).
pub fn raster_hash(field: &HeightField) -> u64 {
    let mut hasher = Fnv64::default();
    hasher.write(&field.width.to_le_bytes());
    hasher.write(&field.height.to_le_bytes());
    for z in &field.z {
        hasher.write(&z.to_le_bytes());
    }
    for region in &field.region {
        hasher.write(&[region.code()]);
    }
    hasher.finish()
}

fn samples_in(length_um: i32, step_um: i32) -> u32 {
    u32::try_from(length_um / step_um).expect("a filter radius and the raster step are positive")
}

/// One morphological operation under the octagon: erosion takes the minimum, dilation the
/// maximum.
#[derive(Clone, Copy)]
enum Morph {
    Erosion,
    Dilation,
}

impl Morph {
    fn extremum(self, a: i32, b: i32) -> i32 {
        match self {
            Morph::Erosion => a.min(b),
            Morph::Dilation => a.max(b),
        }
    }
}

/// Runs the morphs in turn on a copy of the heights padded with the table, then writes the
/// heights back. Each morph reaches `radius_px` samples, so that padding lets every sample of
/// the field see the table around it, and what an earlier morph made of it, exactly as a direct
/// maximum or minimum over the octagon would.
fn morph_field(field: &mut HeightField, radius_px: u32, morphs: &[Morph]) {
    let margin = radius_px as usize * morphs.len();
    let mut plane = Plane::around(field, margin);
    for &morph in morphs {
        octagon_pass(&mut plane, radius_px, morph);
    }
    plane.write_window(field);
}

/// A copy of a field's heights with `margin` samples of table on every side.
struct Plane {
    margin: usize,
    width: usize,
    height: usize,
    z: Vec<i32>,
}

impl Plane {
    fn around(field: &HeightField, margin: usize) -> Plane {
        let columns = field.width as usize;
        let rows = field.height as usize;
        let width = columns + 2 * margin;
        let height = rows + 2 * margin;
        let mut plane = Plane {
            margin,
            width,
            height,
            z: vec![0; width * height],
        };
        for row in 0..rows {
            let window = plane.window_row(row);
            plane.z[window].copy_from_slice(&field.z[row * columns..][..columns]);
        }
        plane
    }

    fn write_window(&self, field: &mut HeightField) {
        let columns = field.width as usize;
        for row in 0..field.height as usize {
            let heights = &self.z[self.window_row(row)];
            field.z[row * columns..][..columns].copy_from_slice(heights);
        }
    }

    /// Where row `row` of the field sits among the samples of the plane.
    fn window_row(&self, row: usize) -> Range<usize> {
        let start = (row + self.margin) * self.width + self.margin;
        start..start + self.width - 2 * self.margin
    }
}

/// One lattice step along a line of the plane: (1, 0) runs right, (0, 1) down.
type Direction = (isize, isize);

/// One morph under the octagon `(a, b)` of `radius_px`: four 1-D passes, `a` each way along the
/// rows and the columns and `b` each way along the two diagonals.
fn octagon_pass(plane: &mut Plane, radius_px: u32, morph: Morph) {
    let (square_half, diagonal_steps) = octagon(radius_px);
    let (square_half, diagonal_steps) = (square_half as usize, diagonal_steps as usize);
    let passes = [
        ((1, 0), square_half),
        ((0, 1), square_half),
        ((1, 1), diagonal_steps),
        ((1, -1), diagonal_steps),
    ];
    for (direction, half_length) in passes {
        line_pass(plane, direction, half_length, morph);
    }
}

fn line_pass(plane: &mut Plane, direction: Direction, half_length: usize, morph: Morph) {
    for line in lines(plane.width, plane.height, direction) {
        let heights: Vec<i32> = line.iter().map(|&at| plane.z[at]).collect();
        let filtered = window_extremum(&heights, half_length, morph);
        for (&at, height) in line.iter().zip(filtered) {
            plane.z[at] = height;
        }
    }
}

/// Every line of a `width` by `height` plane along `direction`, each as the indices of its
/// samples in walking order.
fn lines(width: usize, height: usize, (dx, dy): Direction) -> Vec<Vec<usize>> {
    let (columns, rows) = (width as isize, height as isize);
    let inside = |(x, y): (isize, isize)| (0..columns).contains(&x) && (0..rows).contains(&y);
    let next = |(x, y): (isize, isize)| Some((x + dx, y + dy)).filter(|&at| inside(at));
    let is_start = |(x, y): (isize, isize)| !inside((x - dx, y - dy));
    let samples = (0..rows).flat_map(|y| (0..columns).map(move |x| (x, y)));
    samples
        .filter(|&at| is_start(at))
        .map(|start| {
            successors(Some(start), |&at| next(at))
                .map(|(x, y)| (y * columns + x) as usize)
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The extremum of every window of `2 * half_length + 1` samples centred on a sample of `line`,
/// by van Herk/Gil-Werman: running extrema from both ends of blocks as long as the window, then
/// one comparison per sample, so the cost per sample does not grow with the window. Samples
/// beyond either end of the line count as 0.
fn window_extremum(line: &[i32], half_length: usize, morph: Morph) -> Vec<i32> {
    let window = 2 * half_length + 1;
    let blocks = (line.len() + 2 * half_length).div_ceil(window);
    let mut padded = vec![0; blocks * window];
    padded[half_length..half_length + line.len()].copy_from_slice(line);
    let from_block_start = block_prefixes(&padded, window, morph);
    padded.reverse();
    let mut to_block_end = block_prefixes(&padded, window, morph);
    to_block_end.reverse();
    (0..line.len())
        .map(|first| morph.extremum(to_block_end[first], from_block_start[first + window - 1]))
        .collect()
}

/// The running extremum within each block of `block` samples, restarting at every block start.
fn block_prefixes(values: &[i32], block: usize, morph: Morph) -> Vec<i32> {
    let mut prefixes: Vec<i32> = Vec::with_capacity(values.len());
    for (at, &value) in values.iter().enumerate() {
        let running = match prefixes.last() {
            Some(&previous) if !at.is_multiple_of(block) => morph.extremum(previous, value),
            _ => value,
        };
        prefixes.push(running);
    }
    prefixes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::StepA;
    use af_cards::hash::{self, HashValue};
    use af_sim::hash::fnv1a;

    const BASE: i32 = 400;
    const RIDGE: i32 = 80;
    const GROOVE: i32 = 60;
    /// The samples at least 6 from the border of a 100 by 100 field. The table outside (z = 0)
    /// cuts a field's corners and rounds whatever runs into its border, so the ridge and groove
    /// tests look only here.
    const INTERIOR: Range<u32> = 6..94;

    fn plateau(size: u32, z: i32) -> HeightField {
        let mut field = HeightField::new(size, size);
        field.z.fill(z);
        field
    }

    /// Sample `i` holds `h([Int(i)]) % 1001`: heights 0 to 1000 with no pattern.
    fn random_field(size: u32) -> HeightField {
        let mut field = HeightField::new(size, size);
        for (i, z) in field.z.iter_mut().enumerate() {
            *z = (hash::h(&[HashValue::Int(i as u64)]) % 1_001) as i32;
        }
        field
    }

    fn shift_columns(field: &mut HeightField, columns: Range<u32>, by: i32) {
        for row in 0..field.height {
            for col in columns.clone() {
                let at = field.index(col, row);
                field.z[at] += by;
            }
        }
    }

    fn z_at(field: &HeightField, col: u32, row: u32) -> i32 {
        field.z[field.index(col, row)]
    }

    fn nowhere_above(lower: &[i32], upper: &[i32]) -> bool {
        lower.iter().zip(upper).all(|(low, high)| low <= high)
    }

    fn morphed(field: &HeightField, radius_px: u32, morph: Morph) -> Vec<i32> {
        let mut copy = field.clone();
        morph_field(&mut copy, radius_px, &[morph]);
        copy.z
    }

    /// The maximum or minimum of `field` under the octagon of `radius_px`, point by point from
    /// the octagon's own inequalities, with the table (z = 0) outside the field.
    fn brute_force(field: &HeightField, radius_px: u32, pick: fn(i32, i32) -> i32) -> Vec<i32> {
        let (square_half, diagonal_steps) = octagon(radius_px);
        let reach = (square_half + 2 * diagonal_steps) as i32;
        let corner_reach = (2 * square_half + 2 * diagonal_steps) as i32;
        let (columns, rows) = (field.width as i32, field.height as i32);
        let height_or_table = |col: i32, row: i32| {
            if (0..columns).contains(&col) && (0..rows).contains(&row) {
                z_at(field, col as u32, row as u32)
            } else {
                0
            }
        };
        let mut picked = Vec::new();
        for row in 0..rows {
            for col in 0..columns {
                let mut extremum = height_or_table(col, row);
                for dy in -reach..=reach {
                    for dx in -reach..=reach {
                        if dx.abs() + dy.abs() <= corner_reach {
                            extremum = pick(extremum, height_or_table(col + dx, row + dy));
                        }
                    }
                }
                picked.push(extremum);
            }
        }
        picked
    }

    #[test]
    fn the_octagons_for_the_two_filters() {
        assert_eq!(octagon(6), (2, 2));
        assert_eq!(octagon(4), (2, 1));
    }

    #[test]
    fn the_fast_passes_equal_a_brute_force_octagon() {
        let field = random_field(64);
        for radius in [6, 4] {
            let dilated = morphed(&field, radius, Morph::Dilation);
            let expected = brute_force(&field, radius, i32::max);
            assert_eq!(dilated, expected, "dilation, radius {radius}");
            let eroded = morphed(&field, radius, Morph::Erosion);
            let expected = brute_force(&field, radius, i32::min);
            assert_eq!(eroded, expected, "erosion, radius {radius}");
        }
    }

    #[test]
    fn the_opening_removes_a_1_2_mm_ridge_and_keeps_a_1_4_mm_ridge() {
        const THIN: Range<u32> = 20..32;
        const WIDE: Range<u32> = 60..74;
        let mut field = plateau(100, BASE);
        shift_columns(&mut field, THIN, RIDGE);
        shift_columns(&mut field, WIDE, RIDGE);
        opening(&mut field, 6);
        for row in INTERIOR {
            for col in INTERIOR {
                let expected = BASE + RIDGE * i32::from(WIDE.contains(&col));
                assert_eq!(z_at(&field, col, row), expected, "column {col}, row {row}");
            }
        }
    }

    #[test]
    fn the_closing_fills_a_0_8_mm_groove_and_keeps_a_0_9_mm_groove() {
        const NARROW: Range<u32> = 20..28;
        const WIDE: Range<u32> = 60..69;
        let mut field = plateau(100, BASE);
        shift_columns(&mut field, NARROW, -GROOVE);
        shift_columns(&mut field, WIDE, -GROOVE);
        closing(&mut field, 4);
        for row in INTERIOR {
            for col in INTERIOR {
                let expected = BASE - GROOVE * i32::from(WIDE.contains(&col));
                assert_eq!(z_at(&field, col, row), expected, "column {col}, row {row}");
            }
        }
    }

    #[test]
    fn the_hash_changes_with_one_unit_of_one_sample_or_one_region() {
        let mut field = HeightField::new(10, 10);
        let at = field.index(3, 4);
        field.region[at] = Region::Tread;
        let before = raster_hash(&field);
        assert_eq!(raster_hash(&field.clone()), before);

        let mut raised = field.clone();
        raised.z[at] += 1;
        assert_ne!(raster_hash(&raised), before);

        let mut relabelled = field.clone();
        relabelled.region[at] = Region::Step;
        assert_ne!(raster_hash(&relabelled), before);
    }

    #[test]
    fn the_hash_is_fnv1a_over_the_sizes_then_the_heights_then_the_region_codes() {
        let mut field = HeightField::new(2, 2);
        field.z = vec![1, -2, 300, 4];
        field.region = vec![
            Region::Outside,
            Region::Tread,
            Region::Crown {
                half: Half::Left,
                high: true,
            },
            Region::EdgeGlow,
        ];
        let mut bytes = Vec::new();
        bytes.extend(2_u32.to_le_bytes());
        bytes.extend(2_u32.to_le_bytes());
        for z in [1_i32, -2, 300, 4] {
            bytes.extend(z.to_le_bytes());
        }
        bytes.extend([0_u8, 1, 6, 13]);
        assert_eq!(raster_hash(&field), fnv1a(&bytes));
    }

    #[test]
    fn the_opening_never_raises_and_the_closing_never_lowers_a_height() {
        let field = random_field(64);
        let mut opened = field.clone();
        opening(&mut opened, 6);
        let mut closed = field.clone();
        closing(&mut closed, 4);
        assert!(
            nowhere_above(&opened.z, &field.z),
            "the opening raised a height"
        );
        assert!(
            nowhere_above(&field.z, &closed.z),
            "the closing lowered a height"
        );
    }

    #[test]
    fn settle_opens_by_6_samples_then_closes_by_4_at_the_data_radii() {
        let data = StepA::builtin();
        let mut settled = random_field(64);
        let mut by_hand = settled.clone();
        settle(&mut settled, &data.filters, data.size.raster_step_um);
        opening(&mut by_hand, 6);
        closing(&mut by_hand, 4);
        assert_eq!(settled, by_hand);
    }
}
