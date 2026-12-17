//! The Step A rules and the drawn glyphs, read from `data/tally/`.
//!
//! Names carry their unit: `_um` micrometres, `_mdeg` millidegrees counter-clockwise from the
//! viewer's right, `_pm` per-mille. Every value is cited in the data file, not here.

use crate::GENERATOR_VERSION;
use af_cards::use_row::Area;
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

const STEP_A_FILE: &str = "data/tally/step_a_v1.ron";
const STEP_A_RON: &str = include_str!("../../../data/tally/step_a_v1.ron");
const GLYPHS_FILE: &str = "data/tally/glyphs_v1.ron";
const GLYPHS_RON: &str = include_str!("../../../data/tally/glyphs_v1.ron");

// What glyphs_v1.ron may hold: ADD L658, and M19 plan D11 for the key grid (0.25 mm in 4 x 3 mm).
const LETTERS: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DRAWN_AREAS: [Area; 5] = [
    Area::War,
    Area::Science,
    Area::Planet,
    Area::People,
    Area::Horizon,
];
const KIND_GLYPHS: [KindGlyph; 3] = [KindGlyph::Book, KindGlyph::Pylon, KindGlyph::Braid];
const KEY_SHAPES: usize = 8;
const MAX_STROKES: usize = 4;
const MIN_KEY_CORNERS: usize = 3;
const LETTER_GRID: Grid = Grid {
    columns: 4,
    rows: 6,
};
const SYMBOL_GRID: Grid = Grid {
    columns: 5,
    rows: 5,
};
const KEY_GRID: Grid = Grid {
    columns: 17,
    rows: 13,
};

pub type Rgb = (u8, u8, u8);

/// Everything a Step A Tally needs besides its seed: `data/tally/step_a_v1.ron`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StepA {
    pub version: u32,
    pub size: SizeRules,
    pub outline: OutlineRules,
    pub kind_edge: KindEdgeRules,
    pub steps: StepRules,
    pub relief: ReliefRules,
    pub placement: PlacementRules,
    pub seats: SeatRules,
    pub pips: PipRules,
    pub text: TextRules,
    pub mark: MarkRules,
    pub serial: SerialRules,
    pub braid: BraidRules,
    pub crowns: CrownRules,
    pub filters: FilterRules,
    pub materials: MaterialRules,
    pub view: ViewRules,
    pub sheet: SheetRules,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SizeRules {
    pub reference_um: i32,
    pub raster_step_um: i32,
    pub raster_px: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutlineRules {
    pub max_radius_um: i32,
    pub eng_half_width_um: i32,
    pub eng_chamfer_um: i32,
    pub mat_flat_side_at_mdeg: i32,
    pub com_cell_um: i32,
    pub com_reach_um: i32,
    pub bio_base_pm: i32,
    pub bio_lobe_pm: i32,
    pub bio_lobes: u32,
    pub bio_lobe_at_mdeg: i32,
    pub pla_half_x_um: i32,
    pub pla_half_y_um: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KindEdgeRules {
    pub scallops: u32,
    pub scallop_depth_um: i32,
    pub notch_width_um: i32,
    pub notch_depth_um: i32,
    pub notch_at_mdeg: i32,
    pub story_centres_mdeg: [i32; 4],
    pub story_width_mdeg: i32,
    pub story_depth_um: i32,
    pub knurl_notches: u32,
    pub knurl_width_um: i32,
    pub knurl_depth_um: i32,
    pub glow_band_um: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StepRules {
    pub tread_z_um: i32,
    pub riser_um: i32,
    pub first_riser_pm: i32,
    pub riser_inset_pm: i32,
    pub tread_centre_pm: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReliefRules {
    pub depth_base_um: i32,
    pub depth_per_iota_um: i32,
    pub dome_per_iota_um: i32,
    pub count_pitch_um: i32,
    pub ridge_width_um: i32,
    pub ridge_edge_um: i32,
    pub turn_per_iota_mdeg: i32,
    pub high_pm: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlacementRules {
    pub primary_tag_mdeg: i32,
    pub seats_mdeg: [i32; 3],
    pub second_tag_mdeg: i32,
    pub parent_glyphs_mdeg: [i32; 2],
    pub back_centre_mdeg: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeatRules {
    pub diameter_um: i32,
    pub recess_um: i32,
    pub glyph_box_um: i32,
    pub glyph_stroke_um: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PipRules {
    pub diameter_um: i32,
    pub raise_um: i32,
    pub pitch_um: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextRules {
    pub letter_um: i32,
    pub stroke_um: i32,
    pub advance_um: i32,
    pub min_advance_um: i32,
    pub full_line_um: i32,
    pub engrave_um: i32,
    pub kind_glyph_advances: u32,
    pub parent_glyph_um: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarkRules {
    pub places: u32,
    pub spacing_mdeg: i32,
    pub first_mdeg: i32,
    pub on_tread_pm: i32,
    pub bead_um: i32,
    pub bead_raise_um: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SerialRules {
    pub shift: u32,
    pub chars: u32,
    pub alphabet: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BraidRules {
    pub blend_mdeg: i32,
    pub seam_width_um: i32,
    pub seam_depth_um: i32,
    pub key_along_um: i32,
    pub key_across_um: i32,
    pub key_raise_um: i32,
    pub key_places: u32,
    pub bevel_per_iota_mdeg: i32,
    pub depth_scale_base_pm: i32,
    pub depth_scale_per_iota_pm: i32,
    pub gen_seam_spacing_mdeg: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CrownRules {
    pub pla: PlaCrown,
    pub eng: EngCrown,
    pub phy: PhyCrown,
    pub mat: MatCrown,
    pub com: ComCrown,
    pub bio: BioCrown,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlaCrown {
    pub bands_from_k: u32,
    pub smallest_bands: u32,
    pub band_low_pm: i32,
    pub band_high_pm: i32,
    pub vortex_base_pm: i32,
    pub vortex_per_sigma_pm: i32,
    pub vortex_aspect_pm: i32,
    pub vortex_inside_pm: i32,
    pub vortex_places: u32,
    pub vortex_span_pm: i32,
    pub spiral_turn_choices: u32,
    pub wave_per_iota_um: i32,
    pub wave_phase_per_iota_mdeg: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngCrown {
    pub spokes_from_k: u32,
    pub smallest_spokes: u32,
    pub hub_base_pm: i32,
    pub hub_per_iota_pm: i32,
    pub twist_per_iota_mdeg: i32,
    pub rim_base_pm: i32,
    pub rim_per_iota_pm: i32,
    pub taper_per_iota_um: i32,
    pub teeth_per_spoke: [u32; 2],
    pub tooth_low_pm: i32,
    pub chord_inner_pm: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhyCrown {
    pub m_from_k: u32,
    pub fallback: (u32, u32),
    pub zoom_base_pm: i32,
    pub zoom_per_iota_pm: i32,
    pub ridge_base_um: i32,
    pub ridge_per_iota_um: i32,
    pub phase_steps: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MatCrown {
    pub faces_from_k: u32,
    pub smallest_faces: u32,
    pub jitter_max_mdeg: i32,
    pub jitter_species_from: u32,
    pub tilt_base_mdeg: i32,
    pub tilt_per_iota_mdeg: i32,
    pub table_base_pm: i32,
    pub table_per_iota_pm: i32,
    pub apex_dir_per_iota_mdeg: i32,
    pub apex_shift_per_iota_um: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComCrown {
    pub cell_um: i32,
    pub pitch_um: i32,
    pub rules: [u8; 8],
    pub corner_per_iota_um: i32,
    pub offset_steps: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BioCrown {
    pub golden_mdeg: i32,
    pub dot_um: i32,
    pub spacing_base_um: i32,
    pub spacing_per_iota_um: i32,
    pub arms: u32,
    pub arms_from_k: u32,
    pub smallest_arms: u32,
    pub arm_stride: u32,
    pub low_dot_pm: i32,
    pub boss_base_um: i32,
    pub boss_per_iota_um: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilterRules {
    pub opening_radius_um: i32,
    pub closing_radius_um: i32,
    pub round_to_um: i32,
    pub settle_tolerance_um: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialRules {
    pub plinth: PlinthMaterials,
    pub inlay: InlayColours,
    pub crown: CrownMaterials,
    pub print: Surface,
    pub hue_max_mdeg: i32,
    pub hue_steps: u32,
}

/// One material as ADD 5.7 states it; `metallic_pm` is 0 where ADD names no metallic value.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Surface {
    pub rgb: Rgb,
    #[serde(default)]
    pub metallic_pm: i32,
    pub roughness_pm: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlinthMaterials {
    pub real: Surface,
    pub relic: Surface,
    pub story: Surface,
    pub story_step: Surface,
    pub edge_glow: Rgb,
    pub braid: Surface,
    pub braid_seam_key: Surface,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InlayColours {
    pub real_braid: Rgb,
    pub relic: Rgb,
    pub story: Rgb,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CrownMaterials {
    pub eng: Surface,
    pub mat: Surface,
    pub phy: Surface,
    pub com: SurfaceWithLitGaps,
    pub bio: Surface,
    pub pla: BandedSurface,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfaceWithLitGaps {
    pub surface: Surface,
    pub gap_emissive: Rgb,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BandedSurface {
    pub tones: [Rgb; 2],
    pub roughness_pm: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewRules {
    pub elevation_mdeg: i32,
    pub key_azimuth_mdeg: i32,
    pub key_elevation_mdeg: i32,
    pub fill_azimuth_mdeg: i32,
    pub fill_elevation_mdeg: i32,
    pub background: Rgb,
    pub margin_um: i32,
    pub ambient_pm: i32,
    pub key_pm: i32,
    pub fill_pm: i32,
    pub shininess: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SheetRules {
    pub sizes_px: [u32; 3],
    pub grid_columns: u32,
}

impl StepA {
    /// The rules this build ships. A broken shipped file is a build bug, so it panics.
    pub fn builtin() -> StepA {
        shipped(STEP_A_FILE, Self::from_text(STEP_A_RON))
    }

    pub fn from_text(text: &str) -> Result<StepA, String> {
        Self::parse(text).map_err(|error| error.to_string())
    }

    fn parse(text: &str) -> Result<StepA, DataError> {
        let rules: StepA = ron::from_str(text).map_err(DataError::unreadable)?;
        if rules.version != GENERATOR_VERSION {
            return Err(DataError::WrongVersion {
                found: rules.version,
            });
        }
        rules.serial.check()?;
        Ok(rules)
    }
}

impl SerialRules {
    /// The bits each serial symbol stands for: log2 of the alphabet length.
    pub fn bits_per_symbol(&self) -> u32 {
        self.alphabet.chars().count().ilog2()
    }

    /// A serial reads `chars` groups of `bits_per_symbol` bits from the shifted lane.
    fn check(&self) -> Result<(), DataError> {
        self.check_alphabet()?;
        self.check_width()
    }

    /// Every group must name a symbol and every symbol must be told apart: 2^n distinct, n >= 1.
    fn check_alphabet(&self) -> Result<(), DataError> {
        let symbols: Vec<char> = self.alphabet.chars().collect();
        let distinct = symbols.iter().collect::<BTreeSet<_>>().len();
        let count = symbols.len();
        if count < 2 || !count.is_power_of_two() || distinct != count {
            return Err(DataError::SerialAlphabet { count, distinct });
        }
        Ok(())
    }

    /// At least one symbol, and every group inside the 64-bit lane after the shift.
    fn check_width(&self) -> Result<(), DataError> {
        let bits =
            u64::from(self.shift) + u64::from(self.chars) * u64::from(self.bits_per_symbol());
        if self.chars == 0 || bits > u64::from(u64::BITS) {
            return Err(DataError::SerialWidth {
                chars: self.chars,
                bits,
            });
        }
        Ok(())
    }
}

/// A point on a glyph's grid.
pub type Point = (u8, u8);
/// Grid points joined by segments that are horizontal, vertical or diagonal.
pub type Stroke = Vec<Point>;

/// At most four strokes (ADD L658).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Glyph {
    pub strokes: Vec<Stroke>,
}

/// A seam key's outline: a polygon on a 0.25 mm grid in a 4 x 3 mm box.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeyShape {
    pub name: String,
    pub points: Vec<Point>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
pub enum KindGlyph {
    Book,
    Pylon,
    Braid,
}

/// The drawn content: `data/tally/glyphs_v1.ron`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Glyphs {
    pub letters: BTreeMap<char, Glyph>,
    pub kinds: BTreeMap<KindGlyph, Glyph>,
    pub areas: BTreeMap<Area, Glyph>,
    pub keys: Vec<KeyShape>,
}

impl Glyphs {
    /// The glyphs this build ships. A broken shipped file is a build bug, so it panics.
    pub fn builtin() -> Glyphs {
        shipped(GLYPHS_FILE, Self::from_text(GLYPHS_RON))
    }

    pub fn from_text(text: &str) -> Result<Glyphs, String> {
        Self::parse(text).map_err(|error| error.to_string())
    }

    fn parse(text: &str) -> Result<Glyphs, DataError> {
        let glyphs: Glyphs = ron::from_str(text).map_err(DataError::unreadable)?;
        glyphs.check_letters()?;
        glyphs.check_kinds()?;
        glyphs.check_areas()?;
        glyphs.check_key_count()?;
        glyphs.check_drawings()?;
        Ok(glyphs)
    }

    fn check_letters(&self) -> Result<(), DataError> {
        let missing = LETTERS
            .chars()
            .find(|letter| !self.letters.contains_key(letter));
        refuse_any(missing, DataError::MissingLetter)?;
        let unknown = self
            .letters
            .keys()
            .copied()
            .find(|&letter| !LETTERS.contains(letter));
        refuse_any(unknown, DataError::UnknownLetter)
    }

    fn check_kinds(&self) -> Result<(), DataError> {
        let missing = KIND_GLYPHS
            .into_iter()
            .find(|kind| !self.kinds.contains_key(kind));
        refuse_any(missing, DataError::MissingKind)
    }

    fn check_areas(&self) -> Result<(), DataError> {
        let missing = DRAWN_AREAS
            .into_iter()
            .find(|&area| !self.areas.contains_key(&area));
        refuse_any(missing, DataError::MissingArea)?;
        let unknown = self
            .areas
            .keys()
            .copied()
            .find(|area| !DRAWN_AREAS.contains(area));
        refuse_any(unknown, DataError::UnknownArea)
    }

    fn check_key_count(&self) -> Result<(), DataError> {
        match self.keys.len() {
            KEY_SHAPES => Ok(()),
            found => Err(DataError::KeyCount { found }),
        }
    }

    fn check_drawings(&self) -> Result<(), DataError> {
        for (letter, glyph) in &self.letters {
            check_strokes(glyph, LETTER_GRID)
                .map_err(refuse_drawing(format!("letter {letter:?}")))?;
        }
        for (kind, glyph) in &self.kinds {
            check_strokes(glyph, SYMBOL_GRID)
                .map_err(refuse_drawing(format!("kind glyph {kind:?}")))?;
        }
        for (area, glyph) in &self.areas {
            check_strokes(glyph, SYMBOL_GRID)
                .map_err(refuse_drawing(format!("area glyph {area:?}")))?;
        }
        for key in &self.keys {
            check_polygon(&key.points, KEY_GRID)
                .map_err(refuse_drawing(format!("key {:?}", key.name)))?;
        }
        Ok(())
    }
}

fn shipped<T>(file: &str, parsed: Result<T, String>) -> T {
    parsed.unwrap_or_else(|error| panic!("{file}: {error}"))
}

#[derive(Clone, Copy)]
struct Grid {
    columns: u8,
    rows: u8,
}

impl Grid {
    fn holds(self, (x, y): Point) -> bool {
        x < self.columns && y < self.rows
    }
}

fn check_strokes(glyph: &Glyph, grid: Grid) -> Result<(), DrawingFault> {
    let count = glyph.strokes.len();
    if count > MAX_STROKES {
        return Err(DrawingFault::TooManyStrokes { count });
    }
    for (index, stroke) in glyph.strokes.iter().enumerate() {
        check_stroke(index + 1, stroke, grid)?;
    }
    Ok(())
}

fn check_stroke(number: usize, stroke: &[Point], grid: Grid) -> Result<(), DrawingFault> {
    if stroke.len() < 2 {
        return Err(DrawingFault::ShortStroke { number });
    }
    check_on_grid(stroke, grid)?;
    for pair in stroke.windows(2) {
        check_segment(pair[0], pair[1])?;
    }
    Ok(())
}

fn check_polygon(points: &[Point], grid: Grid) -> Result<(), DrawingFault> {
    let count = points.len();
    if count < MIN_KEY_CORNERS {
        return Err(DrawingFault::ShortPolygon { count });
    }
    check_on_grid(points, grid)
}

fn check_on_grid(points: &[Point], grid: Grid) -> Result<(), DrawingFault> {
    match points.iter().find(|&&point| !grid.holds(point)) {
        Some(&point) => Err(DrawingFault::OffGrid { point }),
        None => Ok(()),
    }
}

fn check_segment(from: Point, to: Point) -> Result<(), DrawingFault> {
    let dx = from.0.abs_diff(to.0);
    let dy = from.1.abs_diff(to.1);
    if dx == 0 || dy == 0 || dx == dy {
        Ok(())
    } else {
        Err(DrawingFault::BentSegment { from, to })
    }
}

fn refuse_any<T>(offender: Option<T>, refusal: fn(T) -> DataError) -> Result<(), DataError> {
    match offender {
        Some(found) => Err(refusal(found)),
        None => Ok(()),
    }
}

fn refuse_drawing(glyph: String) -> impl FnOnce(DrawingFault) -> DataError {
    move |fault| DataError::Drawing { glyph, fault }
}

#[derive(Debug)]
enum DataError {
    Unreadable(String),
    WrongVersion { found: u32 },
    MissingLetter(char),
    UnknownLetter(char),
    MissingKind(KindGlyph),
    MissingArea(Area),
    UnknownArea(Area),
    KeyCount { found: usize },
    SerialAlphabet { count: usize, distinct: usize },
    SerialWidth { chars: u32, bits: u64 },
    Drawing { glyph: String, fault: DrawingFault },
}

impl DataError {
    fn unreadable(error: impl ToString) -> Self {
        Self::Unreadable(error.to_string())
    }
}

impl fmt::Display for DataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable(message) => f.write_str(message),
            Self::WrongVersion { found } => {
                write!(f, "version {found}, expected {GENERATOR_VERSION}")
            }
            Self::MissingLetter(letter) => write!(f, "letter {letter:?} is missing"),
            Self::UnknownLetter(letter) => write!(f, "letter {letter:?} is not 0-9 or A-Z"),
            Self::MissingKind(kind) => write!(f, "kind glyph {kind:?} is missing"),
            Self::MissingArea(area) => write!(f, "area glyph {area:?} is missing"),
            Self::UnknownArea(area) => write!(f, "area glyph {area:?} is not drawn"),
            Self::KeyCount { found } => write!(f, "{found} key shapes, expected {KEY_SHAPES}"),
            Self::SerialAlphabet { count, distinct } => write!(
                f,
                "serial alphabet has {count} symbols ({distinct} distinct); need 2, 4, 8..."
            ),
            Self::SerialWidth { chars, bits } => write!(
                f,
                "serial of {chars} symbols needs {bits} bits; need 1 or more within 64"
            ),
            Self::Drawing { glyph, fault } => write!(f, "{glyph}: {fault}"),
        }
    }
}

#[derive(Debug)]
enum DrawingFault {
    TooManyStrokes { count: usize },
    ShortStroke { number: usize },
    ShortPolygon { count: usize },
    OffGrid { point: Point },
    BentSegment { from: Point, to: Point },
}

impl fmt::Display for DrawingFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyStrokes { count } => write!(f, "{count} strokes; at most {MAX_STROKES}"),
            Self::ShortStroke { number } => write!(f, "stroke {number} is too short"),
            Self::ShortPolygon { count } => write!(f, "{count} corners, too few"),
            Self::OffGrid { point: (x, y) } => write!(f, "point ({x}, {y}) is off its grid"),
            Self::BentSegment { from, to } => write!(f, "segment {from:?} to {to:?} is bent"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BAR_GLYPH: &str = "(strokes: [[(0, 0), (0, 4)]])";
    const BAR_POLYGON: &str = "[(7, 0), (9, 0), (9, 12), (7, 12)]";

    fn comma_list(items: impl IntoIterator<Item = String>) -> String {
        items.into_iter().collect::<Vec<_>>().join(", ")
    }

    fn bar_entries<const N: usize>(names: [&str; N]) -> String {
        comma_list(names.map(|name| format!("{name}: {BAR_GLYPH}")))
    }

    /// The smallest text `Glyphs::from_text` accepts: 36 one-stroke letters, three kinds, five
    /// areas and eight keys.
    fn minimal_glyphs_text() -> String {
        let letters = comma_list(LETTERS.chars().map(|c| format!("'{c}': {BAR_GLYPH}")));
        let kinds = bar_entries(["Book", "Pylon", "Braid"]);
        let areas = bar_entries(["War", "Science", "Planet", "People", "Horizon"]);
        let keys = comma_list((1..=KEY_SHAPES).map(key_entry));
        format!(
            "(letters: {{{letters}}}, kinds: {{{kinds}}}, areas: {{{areas}}}, \
             keys: [{keys}])"
        )
    }

    fn key_entry(number: usize) -> String {
        format!("(name: \"key {number}\", points: {BAR_POLYGON})")
    }

    fn glyphs_text_with_letter(letter: &str, strokes: &str) -> String {
        let bar = format!("'{letter}': {BAR_GLYPH}");
        let drawn = format!("'{letter}': (strokes: {strokes})");
        minimal_glyphs_text().replacen(&bar, &drawn, 1)
    }

    #[test]
    fn the_builtin_step_a_has_the_addendum_numbers() {
        let d = StepA::builtin();
        assert_eq!((d.version, GENERATOR_VERSION), (1, 1));
        let size = &d.size;
        assert_eq!((size.reference_um, size.raster_step_um), (50_000, 100));
        assert_eq!(size.raster_px, 500);
        let steps = &d.steps;
        assert_eq!((steps.tread_z_um, steps.riser_um), (4_000, 2_000));
        assert_eq!((steps.first_riser_pm, steps.riser_inset_pm), (700, 90));
        let relief = &d.relief;
        assert_eq!(relief.depth_base_um, 1_600);
        assert_eq!(relief.depth_per_iota_um, 130);
        assert_eq!(relief.dome_per_iota_um, 140);
        assert_eq!(d.placement.seats_mdeg, [248_000, 270_000, 292_000]);
        let edge = &d.kind_edge;
        assert_eq!((edge.scallops, edge.knurl_notches), (24, 36));
        let filters = &d.filters;
        assert_eq!(filters.opening_radius_um, 600);
        assert_eq!(filters.closing_radius_um, 400);
        assert_eq!(d.serial.alphabet, "0123456789ABCDEFGHJKMNPQRSTVWXYZ");
    }

    #[test]
    fn the_relic_inlay_is_the_edge_glow_blue() {
        let materials = StepA::builtin().materials;
        assert_eq!(materials.inlay.relic, materials.plinth.edge_glow);
    }

    #[test]
    fn an_unknown_key_is_refused_naming_it() {
        let text = STEP_A_RON.replacen("riser_um", "riser_mm", 1);
        let err = StepA::from_text(&text).unwrap_err();
        assert!(err.contains("riser_mm"), "{err}");
    }

    #[test]
    fn a_serial_alphabet_that_is_not_a_power_of_two_is_refused() {
        let text = STEP_A_RON.replacen("WXYZ\"", "WXYZU\"", 1);
        let err = StepA::from_text(&text).unwrap_err();
        assert!(err.contains("serial alphabet has 33 symbols"), "{err}");
    }

    #[test]
    fn a_serial_alphabet_with_a_repeated_symbol_is_refused() {
        let text = STEP_A_RON.replacen("WXYZ\"", "WXYY\"", 1);
        let err = StepA::from_text(&text).unwrap_err();
        assert!(err.contains("(31 distinct)"), "{err}");
    }

    #[test]
    fn a_serial_wider_than_the_lane_is_refused() {
        let text = STEP_A_RON.replacen("chars: 8,", "chars: 9,", 1);
        let err = StepA::from_text(&text).unwrap_err();
        assert!(err.contains("serial of 9 symbols needs 69 bits"), "{err}");
    }

    #[test]
    fn a_serial_without_symbols_is_refused() {
        let text = STEP_A_RON.replacen("chars: 8,", "chars: 0,", 1);
        let err = StepA::from_text(&text).unwrap_err();
        assert!(err.contains("serial of 0 symbols"), "{err}");
    }

    #[test]
    fn a_one_symbol_serial_alphabet_is_refused() {
        let text = STEP_A_RON.replacen("\"0123456789ABCDEFGHJKMNPQRSTVWXYZ\"", "\"0\"", 1);
        let err = StepA::from_text(&text).unwrap_err();
        assert!(err.contains("serial alphabet has 1 symbols"), "{err}");
    }

    #[test]
    fn a_step_a_of_another_generator_version_is_refused() {
        let text = STEP_A_RON.replacen("version: 1,", "version: 2,", 1);
        let err = StepA::from_text(&text).unwrap_err();
        assert!(err.contains("version 2"), "{err}");
    }

    #[test]
    fn the_builtin_glyphs_hold_every_letter_kind_area_and_key() {
        let glyphs = Glyphs::builtin();
        assert_eq!(glyphs.letters.len(), LETTERS.len());
        assert_eq!(glyphs.kinds.len(), KIND_GLYPHS.len());
        assert_eq!(glyphs.areas.len(), DRAWN_AREAS.len());
        assert_eq!(glyphs.keys.len(), KEY_SHAPES);
    }

    #[test]
    fn the_minimal_glyph_text_is_accepted() {
        assert!(Glyphs::from_text(&minimal_glyphs_text()).is_ok());
    }

    #[test]
    fn a_glyph_with_a_bent_segment_or_five_strokes_is_refused() {
        // (0,0) to (1,2) is neither straight nor diagonal; five strokes break ADD L658.
        let bent = glyphs_text_with_letter("A", "[[(0, 0), (1, 2)]]");
        assert!(Glyphs::from_text(&bent).unwrap_err().contains("A"));
        let stroke = "[(0, 0), (0, 1)]";
        let strokes = format!("[{stroke}, {stroke}, {stroke}, {stroke}, {stroke}]");
        let five = glyphs_text_with_letter("A", &strokes);
        assert!(Glyphs::from_text(&five).unwrap_err().contains("A"));
    }

    #[test]
    fn a_point_off_its_grid_is_refused() {
        // Letters are 4 x 6 points, so y runs 0 to 5.
        let text = glyphs_text_with_letter("A", "[[(0, 0), (0, 6)]]");
        let error = Glyphs::from_text(&text).unwrap_err();
        assert!(error.contains("off its grid"), "{error}");
    }

    #[test]
    fn a_stroke_of_one_point_is_refused() {
        let text = glyphs_text_with_letter("A", "[[(0, 0)]]");
        let error = Glyphs::from_text(&text).unwrap_err();
        assert!(error.contains("too short"), "{error}");
    }

    #[test]
    fn a_missing_letter_is_refused_naming_it() {
        let entry = format!("'Q': {BAR_GLYPH}, ");
        let text = minimal_glyphs_text().replacen(&entry, "", 1);
        let error = Glyphs::from_text(&text).unwrap_err();
        assert!(error.contains("'Q'"), "{error}");
    }

    #[test]
    fn a_key_count_other_than_eight_is_refused() {
        let entry = format!(", {}", key_entry(KEY_SHAPES));
        let text = minimal_glyphs_text().replacen(&entry, "", 1);
        let error = Glyphs::from_text(&text).unwrap_err();
        assert!(error.contains("key shapes"), "{error}");
    }
}
