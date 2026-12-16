//! Stamping drawn glyphs, dots and the back line onto a height field.
//!
//! Integer only. A stamp changes every sample it covers once, however many strokes cross there,
//! and never touches the table: a sample that is `Outside` the outline stays so.

use crate::data::{Glyph, KindGlyph, SeatRules, TextRules};
use crate::outline::Frame;
use crate::raster::{HeightField, Region};
use std::ops::Range;

const PER_MILLE: i64 = 1_000;

/// Letters are drawn on 4 x 6 grid points, every other glyph on 5 x 5 (ADD L658). `data.rs`
/// checks the drawings against the same grids; y runs up from the baseline.
pub const LETTER_GRID: (u8, u8) = (4, 6);
pub const SYMBOL_GRID: (u8, u8) = (5, 5);

type Point = (i32, i32);
type Segment = (Point, Point);

/// One place of the back line: a letter, the kind glyph (several advances wide) or a gap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Letter(char),
    Kind(KindGlyph),
    Space,
}

/// Where the samples of a field sit (plan D1): the field centred on the origin, column 0 at the
/// left and row 0 at the back.
pub(crate) struct SampleGrid {
    pub(crate) x0_um: i32,
    pub(crate) y0_um: i32,
    pub(crate) step_um: i32,
    width: u32,
    height: u32,
}

impl SampleGrid {
    pub(crate) fn of(field: &HeightField, step_um: i32) -> SampleGrid {
        let extent_um = |samples: u32| (samples as i32 - 1) * step_um / 2;
        SampleGrid {
            x0_um: -extent_um(field.width),
            y0_um: extent_um(field.height),
            step_um,
            width: field.width,
            height: field.height,
        }
    }

    pub(crate) fn centre_um(&self, col: u32, row: u32) -> Point {
        (
            self.x0_um + col as i32 * self.step_um,
            self.y0_um - row as i32 * self.step_um,
        )
    }

    /// The samples that may lie in the rectangle `min` to `max`, as (index in the field, centre).
    /// A sample or so beyond the rectangle can come with them; none inside it is missing.
    fn covering(&self, min: Point, max: Point) -> impl Iterator<Item = (usize, Point)> + '_ {
        let columns = span(self.x0_um, self.step_um, self.width, min.0, max.0);
        let rows = span(-self.y0_um, self.step_um, self.height, -max.1, -min.1);
        rows.flat_map(move |row| {
            columns.clone().map(move |col| {
                let index = row as usize * self.width as usize + col as usize;
                (index, self.centre_um(col, row))
            })
        })
    }
}

/// The indices whose coordinate `origin + index * step` is at most `hi`, from the one at or just
/// below `lo`, held inside `0..count`.
fn span(origin: i32, step: i32, count: u32, lo: i32, hi: i32) -> Range<u32> {
    let held = |index: i32| index.clamp(0, count as i32) as u32;
    held((lo - origin).div_euclid(step))..held((hi - origin).div_euclid(step) + 1)
}

fn apply(field: &mut HeightField, marks: impl IntoIterator<Item = (usize, i32)>, region: Region) {
    for (at, dz) in marks {
        if field.region[at] != Region::Outside {
            field.z[at] += dz;
            field.region[at] = region;
        }
    }
}

/// Raises (`dz > 0`) or engraves (`dz < 0`) every sample within `stroke_um / 2` of a stroke of
/// `glyph`. Grid point (gx, gy) stands at `frame.origin + gx · cell · tangent + gy · cell ·
/// normal`, the cells being `box_um / (grid - 1)` (see [`corner_frame`] to centre a box).
#[allow(
    clippy::too_many_arguments,
    reason = "the interface of plan Task 5 is binding"
)]
pub fn stamp_strokes(
    field: &mut HeightField,
    glyph: &Glyph,
    grid: (u8, u8),
    frame: &Frame,
    box_um: (i32, i32),
    stroke_um: i32,
    dz: i32,
    region: Region,
    step_um: i32,
) {
    let sampling = SampleGrid::of(field, step_um);
    let marked = stroke_samples(&sampling, glyph, grid, frame, box_um, stroke_um);
    apply(field, marked.into_iter().map(|at| (at, dz)), region);
}

/// Restore the tread height only inside the stamped recess. Round stroke
/// caps near the corners of the drawing can extend past the circular rim.
pub(crate) fn stamp_seat_glyph(
    field: &mut HeightField,
    glyph: &Glyph,
    frame: &Frame,
    seats: &SeatRules,
    recess: i32,
    step_um: i32,
) {
    let sampling = SampleGrid::of(field, step_um);
    let side = seats.glyph_box_um;
    let marked = stroke_samples(
        &sampling,
        glyph,
        SYMBOL_GRID,
        frame,
        (side, side),
        seats.glyph_stroke_um,
    );
    for at in marked {
        if field.region[at] == Region::Seat {
            field.z[at] += recess;
        }
    }
}

fn stroke_samples(
    sampling: &SampleGrid,
    glyph: &Glyph,
    grid: (u8, u8),
    frame: &Frame,
    box_um: (i32, i32),
    stroke_um: i32,
) -> Vec<usize> {
    let placement = Placement {
        grid,
        frame,
        box_um,
    };
    let mut marked: Vec<usize> = glyph
        .strokes
        .iter()
        .flat_map(|stroke| stroke.windows(2))
        .map(|pair| (placement.point(pair[0]), placement.point(pair[1])))
        .flat_map(|segment| samples_near(sampling, segment, stroke_um))
        .collect();
    marked.sort_unstable();
    marked.dedup();
    marked
}

/// Raises or engraves a disc by `dz`; a dome falls from `dz` at its centre to 0 at its rim as
/// `dz · (1 − d² / R²)`, truncated toward zero.
pub fn stamp_disc(
    field: &mut HeightField,
    centre_um: (i32, i32),
    diameter_um: i32,
    dz: i32,
    dome: bool,
    region: Region,
    step_um: i32,
) {
    let reach_um = (diameter_um + 1) / 2;
    let (min, max) = (shifted(centre_um, -reach_um), shifted(centre_um, reach_um));
    let marks: Vec<(usize, i32)> = SampleGrid::of(field, step_um)
        .covering(min, max)
        .filter_map(|(at, point)| {
            let distance2 = distance_squared(point, centre_um);
            disc_raise(distance2, diameter_um, dz, dome).map(|raise| (at, raise))
        })
        .collect();
    apply(field, marks, region);
}

/// The raise at a sample `distance2` (µm²) from a disc's centre; `None` beyond its rim.
fn disc_raise(distance2: i64, diameter_um: i32, dz: i32, dome: bool) -> Option<i32> {
    let across2 = i64::from(diameter_um).pow(2);
    let beyond_rim = 4 * distance2 > across2;
    if beyond_rim {
        None
    } else if dome {
        Some((i64::from(dz) * (across2 - 4 * distance2) / across2) as i32)
    } else {
        Some(dz)
    }
}

fn shifted((x, y): Point, by_um: i32) -> Point {
    (x + by_um, y + by_um)
}

/// The glyph's grid laid on a frame.
struct Placement<'a> {
    grid: (u8, u8),
    frame: &'a Frame,
    box_um: (i32, i32),
}

impl Placement<'_> {
    fn point(&self, (gx, gy): (u8, u8)) -> Point {
        let along_um = grid_offset_um(gx, self.box_um.0, self.grid.0);
        let up_um = grid_offset_um(gy, self.box_um.1, self.grid.1);
        offset_um(self.frame, along_um, up_um)
    }
}

/// Grid point `index` of `points` across a box of `extent_um`.
fn grid_offset_um(index: u8, extent_um: i32, points: u8) -> i64 {
    i64::from(index) * i64::from(extent_um) / i64::from(points - 1)
}

/// `frame.origin` moved `along_um` along its tangent and `up_um` along its normal.
fn offset_um(frame: &Frame, along_um: i64, up_um: i64) -> Point {
    let moved = |tangent_pm: i32, normal_pm: i32| {
        let um = along_um * i64::from(tangent_pm) + up_um * i64::from(normal_pm);
        (um / PER_MILLE) as i32
    };
    (
        frame.origin_um.0 + moved(frame.tangent_pm.0, frame.normal_pm.0),
        frame.origin_um.1 + moved(frame.tangent_pm.1, frame.normal_pm.1),
    )
}

/// The frame whose origin is the lower-left corner of a box centred on `centre`, so that a glyph
/// stamped with it stands centred on `centre`.
pub fn corner_frame(centre: &Frame, box_um: (i32, i32)) -> Frame {
    let half_um = |extent_um: i32| -i64::from(extent_um / 2);
    Frame {
        origin_um: offset_um(centre, half_um(box_um.0), half_um(box_um.1)),
        ..*centre
    }
}

fn samples_near(grid: &SampleGrid, segment: Segment, stroke_um: i32) -> Vec<usize> {
    let ((ax, ay), (bx, by)) = segment;
    let reach_um = (stroke_um + 1) / 2;
    let min = (ax.min(bx) - reach_um, ay.min(by) - reach_um);
    let max = (ax.max(bx) + reach_um, ay.max(by) + reach_um);
    let width2 = i64::from(stroke_um).pow(2);
    grid.covering(min, max)
        .filter(|&(_, point)| 4 * distance_squared_to_segment(point, segment) <= width2)
        .map(|(at, _)| at)
        .collect()
}

fn distance_squared(a: Point, b: Point) -> i64 {
    let (dx, dy) = (i64::from(a.0 - b.0), i64::from(a.1 - b.1));
    dx * dx + dy * dy
}

/// A segment's squared distance to a point, in whole µm²: exact, whatever the segment's slope.
fn distance_squared_to_segment(point: Point, (from, to): Segment) -> i64 {
    let along = (i64::from(to.0 - from.0), i64::from(to.1 - from.1));
    let reach = (i64::from(point.0 - from.0), i64::from(point.1 - from.1));
    let length2 = along.0 * along.0 + along.1 * along.1;
    let projection = along.0 * reach.0 + along.1 * reach.1;
    if projection <= 0 || length2 == 0 {
        distance_squared(point, from)
    } else if projection >= length2 {
        distance_squared(point, to)
    } else {
        let across = along.0 * reach.1 - along.1 * reach.0;
        across * across / length2
    }
}

/// The kind word of the back line (ADD L616).
fn kind_word(kind: KindGlyph) -> &'static str {
    match kind {
        KindGlyph::Book => "REAL",
        KindGlyph::Pylon => "FICTION",
        KindGlyph::Braid => "BRAID",
    }
}

/// The back line: the kind word, a space, the kind glyph, a space, the serial; and the advance
/// to lay it out with on a centre line `line_um` long. A short line shrinks the advance in
/// proportion, never below the minimum (ADD L656).
pub fn back_line(
    serial: &str,
    kind: KindGlyph,
    line_um: i32,
    rules: &TextRules,
) -> (Vec<Slot>, i32) {
    let mut slots: Vec<Slot> = kind_word(kind).chars().map(Slot::Letter).collect();
    slots.extend([Slot::Space, Slot::Kind(kind), Slot::Space]);
    slots.extend(serial.chars().map(Slot::Letter));
    (slots, fitted_advance_um(line_um, rules))
}

fn fitted_advance_um(line_um: i32, rules: &TextRules) -> i32 {
    if line_um >= rules.full_line_um {
        return rules.advance_um;
    }
    let fitted = i64::from(rules.advance_um) * i64::from(line_um) / i64::from(rules.full_line_um);
    (fitted as i32).max(rules.min_advance_um)
}

fn advances_of(slot: &Slot, rules: &TextRules) -> i32 {
    match slot {
        Slot::Kind(_) => rules.kind_glyph_advances as i32,
        Slot::Letter(_) | Slot::Space => 1,
    }
}

/// Where each slot's centre lies, in µm along the line from the middle of the whole text.
pub fn centre_offsets_um(slots: &[Slot], advance_um: i32, rules: &TextRules) -> Vec<i32> {
    let widths: Vec<i32> = slots.iter().map(|slot| advances_of(slot, rules)).collect();
    let total: i32 = widths.iter().sum();
    widths
        .iter()
        .scan(0, |before, &width| {
            let centre = advance_um * (2 * *before + width - total) / 2;
            *before += width;
            Some(centre)
        })
        .collect()
}

/// A letter's box: as high as `letter_um`, as wide as the letter grid's proportions make it
/// (2.4 x 4.0 mm for the 4 x 6 grid).
pub fn letter_box_um(letter_um: i32) -> (i32, i32) {
    let (columns, rows) = LETTER_GRID;
    let width_um = letter_um * i32::from(columns - 1) / i32::from(rows - 1);
    (width_um, letter_um)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::StepA;

    const STEP_UM: i32 = 100;
    const TREAD: i32 = 400;
    const UPRIGHT: Frame = Frame {
        origin_um: (-500, -500),
        tangent_pm: (1_000, 0),
        normal_pm: (0, 1_000),
    };

    fn tread_plateau(size: u32) -> HeightField {
        let mut field = HeightField::new(size, size);
        field.z.fill(TREAD);
        field.region.fill(Region::Tread);
        field
    }

    fn highest_raise(field: &HeightField) -> i32 {
        field.z.iter().map(|z| z - TREAD).max().unwrap()
    }

    #[test]
    fn the_back_line_reads_kind_word_glyph_and_serial() {
        let rules = &StepA::builtin().text;
        let (slots, advance) = back_line("9VAQCK5Q", KindGlyph::Book, 66_000, rules);
        assert_eq!(advance, 2_800);
        // "REAL", space, book, space, serial: 16 advances with the glyph's two.
        assert_eq!(slots.first(), Some(&Slot::Letter('R')));
        assert_eq!(slots.len(), 15);
        let advances: i32 = slots.iter().map(|slot| advances_of(slot, rules)).sum();
        assert_eq!(advances, 16);
    }

    #[test]
    fn the_back_text_shrinks_its_advance_on_the_rosette_and_never_below_2_5_mm() {
        let t = &StepA::builtin().text;
        // 2.8 · 50 / 56 = 2.5
        assert_eq!(back_line("ABCDEFGH", KindGlyph::Book, 50_000, t).1, 2_500);
        // floored
        assert_eq!(back_line("ABCDEFGH", KindGlyph::Book, 40_000, t).1, 2_500);
    }

    #[test]
    fn the_back_text_is_centred_on_the_middle_of_its_line() {
        let rules = &StepA::builtin().text;
        let (slots, advance) = back_line("ABCDEFGH", KindGlyph::Pylon, 66_000, rules);
        let offsets = centre_offsets_um(&slots, advance, rules);
        let (first, last) = (offsets[0], offsets[offsets.len() - 1]);
        assert_eq!(first, -last);
        assert_eq!(last - first, 18 * advance); // 19 advances: centre to centre is 18
    }

    #[test]
    fn a_letter_box_follows_the_proportions_of_its_grid() {
        assert_eq!(letter_box_um(4_000), (2_400, 4_000));
    }

    #[test]
    fn a_sample_under_two_strokes_is_raised_once() {
        let glyph = Glyph {
            strokes: vec![vec![(0, 0), (0, 2)], vec![(0, 0), (2, 2)]],
        };
        let mut field = tread_plateau(20);
        let (box_um, stroke_um, dz) = ((600, 600), 400, 60);
        let (grid, region) = ((3, 3), Region::Seat);
        let frame = &UPRIGHT;
        stamp_strokes(
            &mut field, &glyph, grid, frame, box_um, stroke_um, dz, region, STEP_UM,
        );
        assert_eq!(highest_raise(&field), dz);
        assert!(field.region.contains(&Region::Seat));
    }

    #[test]
    fn a_dome_peaks_at_its_centre_and_a_flat_disc_stays_flat() {
        let centre = (-50, 50); // the centre of sample (9, 9) of a 20 x 20 field
        let mut dome = tread_plateau(20);
        stamp_disc(&mut dome, centre, 1_600, 80, true, Region::Step, STEP_UM);
        assert_eq!(dome.z[9 * 20 + 9], TREAD + 80);
        // 0.5 mm out: 80 · (1 − 500² / 800²) = 48.75, truncated.
        assert_eq!(dome.z[9 * 20 + 14], TREAD + 48);
        let mut flat = tread_plateau(20);
        stamp_disc(&mut flat, centre, 1_200, 80, false, Region::Tread, STEP_UM);
        let raised: Vec<i32> = flat.z.iter().copied().filter(|&z| z != TREAD).collect();
        assert!(raised.iter().all(|&z| z == TREAD + 80));
        assert_eq!(raised.len(), 113); // the integer points within a radius of 6 samples
    }

    #[test]
    fn a_stamp_never_raises_the_table() {
        let mut table = HeightField::new(20, 20);
        stamp_disc(&mut table, (0, 0), 1_600, 80, false, Region::Tread, STEP_UM);
        assert_eq!(table, HeightField::new(20, 20));
    }
}
