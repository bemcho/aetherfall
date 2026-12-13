//! The crown: the relief that stands on the top step of a Tally (ADD 5.3; M19 Tasks 6 and 7).
//!
//! A family's pattern is a share `f` from 0 to 1,000 per-mille over the crown. Positions are whole
//! µm and angles whole millidegrees; floats come only from `libm`, and every float result is
//! rounded to an integer before it is stored or compared.

use crate::data::StepA;
use crate::height::crown_s_pm;
use crate::outline;
use crate::seed::{Casting, IOTA_COUNT, PARAMETER_MAX, TallySeed, species};
use crate::spec::TallySpec;
use af_cards::use_row::Field;
use std::f64::consts::PI;
use std::ops::Range;

const PER_MILLE: i32 = 1_000;
const FULL_TURN_MDEG: i32 = 360_000;
const HALF_TURN_MDEG: i32 = FULL_TURN_MDEG / 2;
const QUARTER_TURN_MDEG: i32 = FULL_TURN_MDEG / 4;
/// π in millionths: the integer stand-in for the rim's length (plan Task 6, step 3).
const PI_MILLIONTHS: i64 = 3_141_593;
const MILLION: i64 = 1_000_000;
const MILLIONTHS: f64 = 1_000_000.0;
const THOUSANDTHS: f64 = 1_000.0;
/// The individual parameters every family shares: ι4 sets the depth, ι5 the dome and ι6 the turn
/// (ADD L662, L668).
const DEPTH_IOTA: usize = 4;
const DOME_IOTA: usize = 5;
const TURN_IOTA: usize = 6;
/// A face's normal is a vector of this length in µm, so that its components keep six places.
const NORMAL_UM: i32 = 1_000_000;
/// COM's k picks the rule and not a count, so no count of it can fail to show (ADD L675).
const COM_COUNT_ALWAYS_SHOWN: bool = true;

/// A sample of the crown seen in the crown's own frame: the outline's frame turned back by the
/// crown's turn, ι6 · 45° (ADD L668). `u_pm` and `crown_radius_um` belong to the sample's place
/// on the outline and are not turned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CrownPoint {
    /// How far out the sample lies: 0 at the centre, 1,000 at the crown's edge, whatever the
    /// outline (ADD L666).
    pub u_pm: i32,
    pub phi_mdeg: i32,
    pub x_um: i32,
    pub y_um: i32,
    /// Where the crown's edge lies along the ray through the sample.
    pub crown_radius_um: i32,
}

impl CrownPoint {
    /// The sample at (`x_um`, `y_um`) of a crown whose edge lies `crown_radius_um` out that way.
    pub fn new(
        x_um: i32,
        y_um: i32,
        crown_radius_um: i32,
        input: &CrownInput,
        data: &StepA,
    ) -> CrownPoint {
        let turn_mdeg = turn_mdeg(input, data);
        let (theta_mdeg, r_um) = outline::polar_um(x_um, y_um);
        let (x_um, y_um) = turned_back_um((x_um, y_um), turn_mdeg);
        CrownPoint {
            u_pm: r_um * PER_MILLE / crown_radius_um,
            phi_mdeg: (theta_mdeg - turn_mdeg).rem_euclid(FULL_TURN_MDEG),
            x_um,
            y_um,
            crown_radius_um,
        }
    }
}

/// What a crown is made from: the card's field, its primary tag's count and its tier, the species
/// of the card and the individual parameters of the casting.
#[derive(Clone, Copy, Debug)]
pub struct CrownInput<'a> {
    pub field: Field,
    /// The tag's position in its field's row: 1 to 5 real, 6 the relic tag (ADD L668).
    pub k: u8,
    pub tier: u8,
    pub card_id: &'a str,
    pub iota: [u8; IOTA_COUNT],
    pub seed: &'a TallySeed,
}

impl<'a> CrownInput<'a> {
    /// The crown of the card `spec` describes, as `casting` casts it.
    pub fn of(spec: &'a TallySpec, casting: &'a Casting) -> CrownInput<'a> {
        CrownInput {
            field: spec.field,
            k: spec.primary_k,
            tier: spec.tier,
            card_id: &spec.card_id,
            iota: casting.iota,
            seed: &casting.seed,
        }
    }
}

/// The pattern at a sample: `f_pm` from 0 to 1,000, and whether the crown shows the primary tag's
/// count or its family's smallest form stands in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pattern {
    pub f_pm: i32,
    pub shown: bool,
}

/// What the crown stands above its floor at a sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Relief {
    pub height_10um: i32,
    /// The pattern is at least `relief.high_pm` here (plan D10).
    pub high: bool,
}

/// The most features at a 3 mm pitch that fit across the crown: ⌊50 mm · s_T / 3 mm⌋ (ADD L664).
pub fn readable_across(tier: u8, data: &StepA) -> u32 {
    readable_along(crown_diameter_um(tier, data), data)
}

/// The most that fit round the rim: ⌊π · 50 mm · s_T / 3 mm⌋ (ADD L664).
pub fn readable_around(tier: u8, data: &StepA) -> u32 {
    let rim_um = crown_diameter_um(tier, data) * PI_MILLIONTHS / MILLION;
    readable_along(rim_um, data)
}

/// The most features at a 3 mm pitch that fit along `length_um`.
fn readable_along(length_um: i64, data: &StepA) -> u32 {
    let pitch_um = i64::from(data.relief.count_pitch_um);
    (length_um / pitch_um) as u32
}

fn crown_diameter_um(tier: u8, data: &StepA) -> i64 {
    let reference_um = i64::from(data.size.reference_um);
    reference_um * i64::from(crown_s_pm(tier, &data.steps)) / i64::from(PER_MILLE)
}

/// `count` while it fits within `limit`, else the family's `smallest` form, which says so.
pub fn count_or_smallest(count: u32, smallest: u32, limit: u32) -> (u32, bool) {
    if count <= limit {
        (count, true)
    } else {
        (smallest, false)
    }
}

/// The family's pattern at `p`.
pub fn pattern(input: &CrownInput, p: &CrownPoint, data: &StepA) -> Pattern {
    match input.field {
        Field::PLA => pla_pattern(input, p, data),
        Field::ENG => eng_pattern(input, p, data),
        Field::PHY => phy_pattern(input, p, data),
        Field::MAT => mat_pattern(input, p, data),
        Field::COM => com_pattern(input, p, data),
        Field::BIO => bio_pattern(input, p, data),
    }
}

/// Whether the crown shows the primary tag's count; if not, the family's smallest form stands
/// and the tag glyph alone carries the tag (ADD L664).
pub fn count_shown(input: &CrownInput, data: &StepA) -> bool {
    match input.field {
        Field::PLA => pla_bands(input, &pla_extent(input, data), data).1,
        Field::ENG => eng_spokes(input, data).1,
        Field::PHY => phy_waves(input, data).shown,
        Field::MAT => mat_faces(input, data).1,
        Field::COM => COM_COUNT_ALWAYS_SHOWN,
        Field::BIO => bio_arms(input, data).1,
    }
}

/// The relief at `p`: depth, dome and pattern, scaled in depth by `depth_scale_pm` (the Braid's;
/// 1,000 for every other Tally).
pub fn relief(input: &CrownInput, p: &CrownPoint, depth_scale_pm: i32, data: &StepA) -> Relief {
    let f_pm = pattern(input, p, data).f_pm;
    Relief {
        height_10um: relief_10um(f_pm, p.u_pm, &input.iota, depth_scale_pm, data),
        high: f_pm >= data.relief.high_pm,
    }
}

/// `D · f` plus the dome, in units of 10 µm (ADD L662; plan D4). The depth is
/// D = 1.6 + 0.13 ι4 mm; the dome is the parabola `0.14 ι5 mm · (1 − u²)`.
pub fn relief_10um(
    f_pm: i32,
    u_pm: i32,
    iota: &[u8; IOTA_COUNT],
    depth_scale_pm: i32,
    data: &StepA,
) -> i32 {
    let depth_um = relief_depth_um(iota, data);
    let dome_um = data.relief.dome_per_iota_um * i32::from(iota[DOME_IOTA]);
    let u_pm = u_pm.clamp(0, PER_MILLE);
    let ridge = i64::from(depth_um) * i64::from(depth_scale_pm) * i64::from(f_pm);
    let dome = i64::from(dome_um) * i64::from(PER_MILLE * PER_MILLE - u_pm * u_pm);
    // Both products are in µm · 10^6.
    let unit = i64::from(data.filters.round_to_um) * MILLION;
    ((ridge + dome + unit / 2) / unit) as i32
}

/// The relief's depth D = 1.6 + 0.13 ι4 mm (ADD L662).
fn relief_depth_um(iota: &[u8; IOTA_COUNT], data: &StepA) -> i32 {
    let rules = &data.relief;
    rules.depth_base_um + rules.depth_per_iota_um * i32::from(iota[DEPTH_IOTA])
}

/// How far the crown is turned counter-clockwise: ι6 · 45° (ADD L668). The contact sheet's key
/// lists it for each casting.
pub fn turn_mdeg(input: &CrownInput, data: &StepA) -> i32 {
    iota_of(input, TURN_IOTA) * data.relief.turn_per_iota_mdeg
}

/// The point as the crown sees it once the crown is turned by `turn_mdeg` counter-clockwise.
fn turned_back_um((x_um, y_um): (i32, i32), turn_mdeg: i32) -> (i32, i32) {
    let angle = outline::rad(turn_mdeg);
    let (cos, sin) = (libm::cos(angle), libm::sin(angle));
    let (x, y) = (f64::from(x_um), f64::from(y_um));
    (rounded(x * cos + y * sin), rounded(y * cos - x * sin))
}

fn rounded(value: f64) -> i32 {
    libm::round(value) as i32
}

/// `value · numerator / denominator`, truncated, in 64 bits.
fn scaled(value: i32, numerator: i32, denominator: i32) -> i32 {
    (i64::from(value) * i64::from(numerator) / i64::from(denominator)) as i32
}

/// A count in the Step A rules as a number to calculate with.
fn count_of(rule: u32) -> i32 {
    i32::try_from(rule).expect("a count in the Step A rules is small")
}

/// Species parameter σ`index` of the card: the same for every player (ADD L668).
fn sigma(input: &CrownInput, index: u32) -> i32 {
    i32::from(species(input.card_id, index))
}

/// Individual parameter ι`index` of the casting (ADD L668).
fn iota_of(input: &CrownInput, index: usize) -> i32 {
    i32::from(input.iota[index])
}

/// `ridge(d)` of ADD L666 in per-mille: 1,000 within `width − 2e` of a centre line, falling to 0
/// over the next `2e` on either side, `e` being the ridge edge.
fn ridge_pm(distance_um: i32, width_um: i32, data: &StepA) -> i32 {
    let edge_um = i64::from(data.relief.ridge_edge_um);
    let reach_um = i64::from(width_um) / 2 + edge_um - i64::from(distance_um).abs();
    (reach_um * i64::from(PER_MILLE) / (2 * edge_um)).clamp(0, i64::from(PER_MILLE)) as i32
}

/// The length of the arc `angle_mdeg` wide at `radius_um` from the centre.
fn arc_um(radius_um: i32, angle_mdeg: i32) -> i32 {
    let turn = MILLION * i64::from(HALF_TURN_MDEG);
    (i64::from(radius_um) * i64::from(angle_mdeg) * PI_MILLIONTHS / turn) as i32
}

/// How far the sample lies from the crown's centre.
fn distance_from_centre_um(p: &CrownPoint) -> i32 {
    scaled(p.crown_radius_um, p.u_pm, PER_MILLE)
}

/// The signed distance of `angle_mdeg` from the nearest multiple of `period_mdeg`.
fn offset_from_multiple_mdeg(angle_mdeg: i32, period_mdeg: i32) -> i32 {
    (angle_mdeg + period_mdeg / 2).rem_euclid(period_mdeg) - period_mdeg / 2
}

fn length_um(dx_um: i64, dy_um: i64) -> i32 {
    (dx_um * dx_um + dy_um * dy_um).isqrt() as i32
}

/// The distance from `point` to the segment `start` to `end`.
fn distance_to_segment_um(point: (i32, i32), (start, end): ((i32, i32), (i32, i32))) -> i32 {
    let along = (i64::from(end.0 - start.0), i64::from(end.1 - start.1));
    let reach = (i64::from(point.0 - start.0), i64::from(point.1 - start.1));
    let span = along.0 * along.0 + along.1 * along.1;
    let at = (reach.0 * along.0 + reach.1 * along.1).clamp(0, span);
    let nearest = (along.0 * at / span.max(1), along.1 * at / span.max(1));
    length_um(reach.0 - nearest.0, reach.1 - nearest.1)
}

// Planetary science: the banded globe (ADD L677).

// ι0 sets the size of the wave in the band edges and ι1 where it starts; ι2 and ι3 place the
// vortex across and along the crown.
const WAVE_SIZE_IOTA: usize = 0;
const WAVE_START_IOTA: usize = 1;
const VORTEX_ACROSS_IOTA: usize = 2;
const VORTEX_ALONG_IOTA: usize = 3;

/// The crown's half-extents along the axes of its own frame: x′ (its width) and y′, the axis the
/// bands stack along, front to back.
struct Extent {
    half_width_um: i32,
    half_length_um: i32,
}

/// The crown's radius along `theta_mdeg` of the plain outline.
fn crown_radius_um(field: Field, theta_mdeg: i32, tier: u8, data: &StepA) -> i32 {
    let rho_um = outline::rho_um(field, theta_mdeg, &data.outline);
    rho_um * crown_s_pm(tier, &data.steps) / PER_MILLE
}

/// The crown's half-extents in its own frame, the outline's frame turned back by ι6 · 45°: its
/// x′ and y′ axes lie along the outline at 0° and 90° plus the turn, so the ellipse's long axis
/// lies along y′ only when the turn is a multiple of 180°. At a turn of 45° the radius along y′
/// falls a little short of the crown's reach in y′; the outer bands run on to the crown's edge.
fn pla_extent(input: &CrownInput, data: &StepA) -> Extent {
    let turn_mdeg = turn_mdeg(input, data);
    let radius =
        |axis_mdeg: i32| crown_radius_um(Field::PLA, axis_mdeg + turn_mdeg, input.tier, data);
    Extent {
        half_width_um: radius(0),
        half_length_um: radius(QUARTER_TURN_MDEG),
    }
}

/// The bands the crown shows (b = k + 2 along y′) and whether that is the tag's count.
///
/// The limit is how many fit along the crown's own extent in y′ (plan Task 6; Review Focus 1).
/// Where the crown is not turned that is `readable_across`; a turn that lays the ellipse's short
/// axis along y′ takes the limit down with it, so the bands never need squeezing below the 3 mm
/// pitch, and the crown shows what `count_shown` says.
fn pla_bands(input: &CrownInput, extent: &Extent, data: &StepA) -> (u32, bool) {
    let rules = &data.crowns.pla;
    let wanted = u32::from(input.k) + rules.bands_from_k;
    let limit = readable_along(2 * i64::from(extent.half_length_um), data);
    count_or_smallest(wanted, rules.smallest_bands, limit)
}

fn pla_pattern(input: &CrownInput, p: &CrownPoint, data: &StepA) -> Pattern {
    let extent = pla_extent(input, data);
    let (bands, shown) = pla_bands(input, &extent, data);
    let wave_um = band_wave_um(input, p.x_um, 2 * extent.half_width_um, data);
    let banded_pm = band_pm(bands, p.y_um - wave_um, extent.half_length_um, data);
    let vortex = Vortex::of(input, &extent, data);
    Pattern {
        f_pm: vortex.value_pm(p, banded_pm, data),
        shown,
    }
}

/// How far the band boundaries are displaced in y at `x_um`: 0.15 ι0 mm of one wave across the
/// crown's width, started at 45° ι1.
fn band_wave_um(input: &CrownInput, x_um: i32, width_um: i32, data: &StepA) -> i32 {
    let rules = &data.crowns.pla;
    let amplitude_um = rules.wave_per_iota_um * iota_of(input, WAVE_SIZE_IOTA);
    let start_mdeg = rules.wave_phase_per_iota_mdeg * iota_of(input, WAVE_START_IOTA);
    let turns_mdeg = i64::from(x_um) * i64::from(FULL_TURN_MDEG) / i64::from(width_um);
    let angle_mdeg = (turns_mdeg % i64::from(FULL_TURN_MDEG)) as i32 + start_mdeg;
    rounded(f64::from(amplitude_um) * libm::sin(outline::rad(angle_mdeg)))
}

/// The value of the band holding `y_um`: the front band is the lowest, then they alternate.
fn band_pm(bands: u32, y_um: i32, half_length_um: i32, data: &StepA) -> i32 {
    let rules = &data.crowns.pla;
    let from_front = i64::from(y_um + half_length_um) * i64::from(bands);
    let band = from_front.div_euclid(2 * i64::from(half_length_um));
    if band.clamp(0, i64::from(bands) - 1) % 2 == 0 {
        rules.band_low_pm
    } else {
        rules.band_high_pm
    }
}

/// The oval vortex with its ring and its spiral (plan D9). It is wider than it is high, like the
/// bands it sits in.
struct Vortex {
    centre_um: (i32, i32),
    half_width_um: i32,
    half_height_um: i32,
    turns: i32,
}

/// Where a point lies against a vortex.
struct VortexPlace {
    /// The distance from the centre.
    reach_um: i32,
    /// The distance from the centre once the oval is squeezed into a circle as wide as it is
    /// high: the outline lies at the half-height.
    ring_um: i32,
    /// The angle round the centre in that squeezed frame.
    angle_mdeg: i32,
}

impl Vortex {
    fn of(input: &CrownInput, extent: &Extent, data: &StepA) -> Vortex {
        let rules = &data.crowns.pla;
        let size_pm = rules.vortex_base_pm + rules.vortex_per_sigma_pm * sigma(input, 0);
        let half_height_um = scaled(extent.half_length_um, size_pm, PER_MILLE);
        let last_place = count_of(rules.vortex_places) - 1;
        // Place `index` of the 8: −0.5 to +0.5 of the half-axis in even steps.
        let place_pm = |index: i32| rules.vortex_span_pm * (2 * index - last_place) / last_place;
        Vortex {
            centre_um: (
                scaled(
                    extent.half_width_um,
                    place_pm(iota_of(input, VORTEX_ACROSS_IOTA)),
                    PER_MILLE,
                ),
                scaled(
                    extent.half_length_um,
                    place_pm(iota_of(input, VORTEX_ALONG_IOTA)),
                    PER_MILLE,
                ),
            ),
            half_width_um: scaled(half_height_um, rules.vortex_aspect_pm, PER_MILLE),
            half_height_um,
            turns: 1 + sigma(input, 1) % count_of(rules.spiral_turn_choices),
        }
    }

    fn place_of(&self, p: &CrownPoint) -> VortexPlace {
        let dx_um = p.x_um - self.centre_um.0;
        let dy_um = p.y_um - self.centre_um.1;
        let squeezed_um = scaled(dx_um, self.half_height_um, self.half_width_um);
        let (angle_mdeg, ring_um) = outline::polar_um(squeezed_um, dy_um);
        VortexPlace {
            reach_um: length_um(dx_um.into(), dy_um.into()),
            ring_um,
            angle_mdeg,
        }
    }

    /// The pattern at `p`, where the bands alone give `outside_pm`: inside the oval a flat value
    /// with the spiral on it, and a ridge along the outline either side.
    fn value_pm(&self, p: &CrownPoint, outside_pm: i32, data: &StepA) -> i32 {
        let place = self.place_of(p);
        let width_um = data.relief.ridge_width_um;
        let outline_pm = ridge_pm(self.distance_to_outline_um(&place), width_um, data);
        if place.ring_um > self.half_height_um {
            return outside_pm.max(outline_pm);
        }
        let inside_pm = data.crowns.pla.vortex_inside_pm;
        inside_pm
            .max(outline_pm)
            .max(self.spiral_pm(&place, width_um, data))
    }

    /// The distance along the ray from the centre to the outline, which stands `half_height_um`
    /// out in the squeezed frame.
    fn distance_to_outline_um(&self, place: &VortexPlace) -> i32 {
        if place.ring_um == 0 {
            return self.half_height_um;
        }
        let gap_um = (place.ring_um - self.half_height_um).abs();
        scaled(place.reach_um, gap_um, place.ring_um)
    }

    /// The Archimedean spiral of `turns` turns from the centre to the outline: its arms stand at
    /// `out · turns = angle / 360° + m`, `out` being how far out of the oval's radius a point is.
    fn spiral_pm(&self, place: &VortexPlace, width_um: i32, data: &StepA) -> i32 {
        let out_pm = scaled(PER_MILLE, place.ring_um, self.half_height_um);
        let angle_pm = scaled(PER_MILLE, place.angle_mdeg, FULL_TURN_MDEG);
        let phase_pm = out_pm * self.turns - angle_pm;
        let arm = (phase_pm + PER_MILLE / 2).div_euclid(PER_MILLE);
        let beside_pm = phase_pm - arm.clamp(0, self.turns - 1) * PER_MILLE;
        let distance_um = scaled(beside_pm, place.reach_um, out_pm.max(1) * self.turns);
        ridge_pm(distance_um, width_um, data)
    }
}

// Engineering: the truss wheel (ADD L672).

// ι0 sets the hub, ι1 the twist of the spokes, ι2 the rim and ι3 how much the spokes taper.
const HUB_IOTA: usize = 0;
const TWIST_IOTA: usize = 1;
const RIM_IOTA: usize = 2;
const TAPER_IOTA: usize = 3;

/// The spokes the crown shows (n = k + 2) and whether that is the tag's count.
fn eng_spokes(input: &CrownInput, data: &StepA) -> (u32, bool) {
    let rules = &data.crowns.eng;
    let wanted = u32::from(input.k) + rules.spokes_from_k;
    let limit = readable_around(input.tier, data);
    count_or_smallest(wanted, rules.smallest_spokes, limit)
}

fn eng_pattern(input: &CrownInput, p: &CrownPoint, data: &StepA) -> Pattern {
    let wheel = Wheel::of(input, data);
    let f_pm = wheel
        .hub_pm(p)
        .max(wheel.rim_pm(p))
        .max(wheel.spoke_pm(p))
        .max(wheel.chord_pm(p));
    Pattern {
        f_pm,
        shown: wheel.shown,
    }
}

/// A truss wheel: what one crown's parameters make of its hub, spokes, chords, rim and teeth.
struct Wheel<'a> {
    data: &'a StepA,
    tier: u8,
    turn_mdeg: i32,
    spokes: i32,
    shown: bool,
    hub_edge_pm: i32,
    rim_edge_pm: i32,
    /// How far a spoke has turned by the rim.
    rim_twist_mdeg: i32,
    /// How much wider a spoke is at the hub than at the rim.
    hub_taper_um: i32,
    teeth: i32,
    has_chords: bool,
}

impl<'a> Wheel<'a> {
    fn of(input: &CrownInput, data: &'a StepA) -> Wheel<'a> {
        let rules = &data.crowns.eng;
        let (spokes, shown) = eng_spokes(input, data);
        let per_spoke = rules.teeth_per_spoke[(sigma(input, 1) % 2) as usize];
        let limit = readable_around(input.tier, data);
        let (teeth, _) = count_or_smallest(spokes * per_spoke, 0, limit);
        let rim_width_pm = rules.rim_base_pm + rules.rim_per_iota_pm * iota_of(input, RIM_IOTA);
        Wheel {
            data,
            tier: input.tier,
            turn_mdeg: turn_mdeg(input, data),
            spokes: count_of(spokes),
            shown,
            hub_edge_pm: rules.hub_base_pm + rules.hub_per_iota_pm * iota_of(input, HUB_IOTA),
            rim_edge_pm: PER_MILLE - rim_width_pm,
            rim_twist_mdeg: rules.twist_per_iota_mdeg * iota_of(input, TWIST_IOTA),
            hub_taper_um: rules.taper_per_iota_um * iota_of(input, TAPER_IOTA),
            teeth: count_of(teeth),
            has_chords: sigma(input, 0) % 2 == 1,
        }
    }

    fn sector_mdeg(&self) -> i32 {
        FULL_TURN_MDEG / self.spokes
    }

    /// The twist of the spokes at `u_pm`: it grows outward.
    fn twist_mdeg(&self, u_pm: i32) -> i32 {
        scaled(self.rim_twist_mdeg, u_pm, PER_MILLE)
    }

    /// The angle of `p` as the spokes see it: a multiple of a sector on a spoke.
    fn untwisted_mdeg(&self, p: &CrownPoint) -> i32 {
        p.phi_mdeg - self.twist_mdeg(p.u_pm)
    }

    fn hub_pm(&self, p: &CrownPoint) -> i32 {
        if p.u_pm < self.hub_edge_pm {
            PER_MILLE
        } else {
            0
        }
    }

    fn rim_pm(&self, p: &CrownPoint) -> i32 {
        if p.u_pm <= self.rim_edge_pm {
            0
        } else if self.in_tooth_gap(p) {
            self.data.crowns.eng.tooth_low_pm
        } else {
            PER_MILLE
        }
    }

    /// Teeth and gaps each take half the tooth pitch, a tooth standing on each spoke.
    fn in_tooth_gap(&self, p: &CrownPoint) -> bool {
        if self.teeth == 0 {
            return false;
        }
        let pitch_mdeg = FULL_TURN_MDEG / self.teeth;
        let from_tooth_mdeg = offset_from_multiple_mdeg(self.untwisted_mdeg(p), pitch_mdeg);
        from_tooth_mdeg.abs() > pitch_mdeg / 4
    }

    /// The spokes: ridges 1.4 mm wide at the rim and wider toward the hub.
    fn spoke_pm(&self, p: &CrownPoint) -> i32 {
        let beside_mdeg = offset_from_multiple_mdeg(self.untwisted_mdeg(p), self.sector_mdeg());
        let beside_um = arc_um(distance_from_centre_um(p), beside_mdeg);
        let taper_um = scaled(self.hub_taper_um, PER_MILLE - p.u_pm, PER_MILLE);
        let width_um = self.data.relief.ridge_width_um + taper_um;
        ridge_pm(beside_um, width_um, self.data)
    }

    /// With σ0 odd, a ridge from each spoke at `chord_inner_pm` to the next spoke at the rim's
    /// inner edge.
    fn chord_pm(&self, p: &CrownPoint) -> i32 {
        if !self.has_chords {
            return 0;
        }
        let sector = self.untwisted_mdeg(p).rem_euclid(FULL_TURN_MDEG) / self.sector_mdeg();
        let at = (p.x_um, p.y_um);
        let nearest_um = (sector - 1..=sector + 1)
            .map(|from_spoke| distance_to_segment_um(at, self.chord_um(from_spoke)))
            .fold(i32::MAX, i32::min);
        ridge_pm(nearest_um, self.data.relief.ridge_width_um, self.data)
    }

    fn chord_um(&self, from_spoke: i32) -> ((i32, i32), (i32, i32)) {
        let inner_pm = self.data.crowns.eng.chord_inner_pm;
        (
            self.spoke_point_um(from_spoke, inner_pm),
            self.spoke_point_um(from_spoke + 1, self.rim_edge_pm),
        )
    }

    /// The centre line of spoke number `spoke` at `u_pm`, in the crown's frame.
    fn spoke_point_um(&self, spoke: i32, u_pm: i32) -> (i32, i32) {
        let phi_mdeg = spoke * self.sector_mdeg() + self.twist_mdeg(u_pm);
        let outline_mdeg = phi_mdeg + self.turn_mdeg;
        let radius_um = crown_radius_um(Field::ENG, outline_mdeg, self.tier, self.data);
        outline::unit_um(phi_mdeg, scaled(radius_um, u_pm, PER_MILLE))
    }
}

// Physics: the Chladni figure (ADD L674).

// ι0 sets the sign of the figure's second term, ι1 the zoom, ι2 the width of the ridge and ι3 how
// far the figure slides along x.
const SIGN_IOTA: usize = 0;
const ZOOM_IOTA: usize = 1;
const RIDGE_IOTA: usize = 2;
const SLIDE_IOTA: usize = 3;

/// The half waves of the figure, and whether they are the tag's.
struct Waves {
    n: u32,
    m: u32,
    shown: bool,
}

/// (n, m) = (k, k + 2 + σ0 mod 2), shown only while m half waves fit at 3 mm; else (1, 2).
fn phy_waves(input: &CrownInput, data: &StepA) -> Waves {
    let rules = &data.crowns.phy;
    let k = u32::from(input.k);
    let wanted = k + rules.m_from_k + (sigma(input, 0) % 2) as u32;
    let limit = readable_across(input.tier, data);
    let (m, shown) = count_or_smallest(wanted, rules.fallback.1, limit);
    let n = if shown { k } else { rules.fallback.0 };
    Waves { n, m, shown }
}

fn phy_pattern(input: &CrownInput, p: &CrownPoint, data: &StepA) -> Pattern {
    let rules = &data.crowns.phy;
    let waves = phy_waves(input, data);
    let plate = Plate {
        n: waves.n,
        m: waves.m,
        sign: if iota_of(input, SIGN_IOTA) % 2 == 0 {
            1
        } else {
            -1
        },
        zoom_pm: rules.zoom_base_pm + rules.zoom_per_iota_pm * iota_of(input, ZOOM_IOTA),
        shift_steps: iota_of(input, SLIDE_IOTA),
        phase_steps: count_of(rules.phase_steps),
        radius_um: p.crown_radius_um,
    };
    let width_um = rules.ridge_base_um + rules.ridge_per_iota_um * iota_of(input, RIDGE_IOTA);
    let distance_um = plate.distance_to_nodal_line_um(p.x_um, p.y_um);
    Pattern {
        f_pm: ridge_pm(distance_um, width_um, data),
        shown: waves.shown,
    }
}

/// The cosine and sine of one phase.
struct Wave {
    cos: f64,
    sin: f64,
}

impl Wave {
    fn at(phase_mdeg: i32) -> Wave {
        let angle = outline::rad(phase_mdeg);
        Wave {
            cos: libm::cos(angle),
            sin: libm::sin(angle),
        }
    }
}

/// The plate of one crown: where `g = cos(nπX)cos(mπY) − σ cos(mπX)cos(nπY)` vanishes, X and Y
/// being the crown's x and y over its radius, zoomed, and X slid by `shift_steps` of the
/// `phase_steps` in a half wave.
struct Plate {
    n: u32,
    m: u32,
    /// σ of ADD L674: +1 or −1.
    sign: i32,
    zoom_pm: i32,
    shift_steps: i32,
    phase_steps: i32,
    radius_um: i32,
}

impl Plate {
    /// The phase of `waves` half waves at `along_um` from the centre: π · waves · zoom · along
    /// over the radius.
    fn phase_mdeg(&self, waves: u32, along_um: i32) -> i32 {
        let half_turn = i64::from(HALF_TURN_MDEG);
        let scale = i64::from(PER_MILLE) * i64::from(self.radius_um);
        let phase = half_turn * i64::from(waves) * i64::from(along_um) * i64::from(self.zoom_pm);
        within_turn(phase / scale)
    }

    /// X slid by `shift_steps / phase_steps` of a half wave of the n waves, as a phase of
    /// `waves` half waves.
    fn slide_mdeg(&self, waves: u32) -> i32 {
        let half_turn = i64::from(HALF_TURN_MDEG);
        let slide = half_turn * i64::from(waves) * i64::from(self.shift_steps);
        within_turn(slide / (i64::from(self.phase_steps) * i64::from(self.n)))
    }

    fn wave_across(&self, waves: u32, x_um: i32) -> Wave {
        Wave::at(self.phase_mdeg(waves, x_um) + self.slide_mdeg(waves))
    }

    fn wave_along(&self, waves: u32, y_um: i32) -> Wave {
        Wave::at(self.phase_mdeg(waves, y_um))
    }

    /// `|g| / |∇g|`, the first-order distance to the nodal line, from the analytic gradient.
    fn distance_to_nodal_line_um(&self, x_um: i32, y_um: i32) -> i32 {
        let (nx, mx) = (
            self.wave_across(self.n, x_um),
            self.wave_across(self.m, x_um),
        );
        let (ny, my) = (self.wave_along(self.n, y_um), self.wave_along(self.m, y_um));
        let (n, m, sign) = (f64::from(self.n), f64::from(self.m), f64::from(self.sign));
        let height = nx.cos * my.cos - sign * mx.cos * ny.cos;
        let slope_x = PI * (sign * m * mx.sin * ny.cos - n * nx.sin * my.cos);
        let slope_y = PI * (sign * n * mx.cos * ny.sin - m * nx.cos * my.sin);
        let steepness = libm::sqrt(slope_x * slope_x + slope_y * slope_y);
        self.distance_um(
            rounded(height * MILLIONTHS),
            rounded(steepness * THOUSANDTHS),
        )
    }

    /// `|g| · radius / (steepness · zoom)` in µm, from g in millionths and the steepness (per
    /// unit of X) in thousandths. Where the gradient vanishes the first-order step has no
    /// direction: the sample is on the line when g vanishes with it (two nodal lines cross
    /// there), and far from it otherwise (a crest or a trough of g).
    fn distance_um(&self, height_micro: i32, steepness_milli: i32) -> i32 {
        if steepness_milli == 0 {
            let on_the_line = height_micro == 0;
            return if on_the_line { 0 } else { i32::MAX };
        }
        let height = i64::from(height_micro).abs() * i64::from(self.radius_um);
        let distance = height / (i64::from(steepness_milli) * i64::from(self.zoom_pm));
        i32::try_from(distance).unwrap_or(i32::MAX)
    }
}

fn within_turn(phase_mdeg: i64) -> i32 {
    (phase_mdeg % i64::from(FULL_TURN_MDEG)) as i32
}

// Materials: the crystal facets (ADD L673).

/// The faces the crown shows (m = 5 + k) and whether that is the tag's count.
fn mat_faces(input: &CrownInput, data: &StepA) -> (u32, bool) {
    let rules = &data.crowns.mat;
    let wanted = u32::from(input.k) + rules.faces_from_k;
    let limit = readable_around(input.tier, data);
    count_or_smallest(wanted, rules.smallest_faces, limit)
}

fn mat_pattern(input: &CrownInput, p: &CrownPoint, data: &StepA) -> Pattern {
    let (faces, shown) = mat_faces(input, data);
    Pattern {
        f_pm: Gem::of(input, faces, data).value_pm(p),
        shown,
    }
}

/// The azimuth of each face: an even share of the turn, moved by up to ±8° by the card's species
/// values from σ8 on, which are the same for every player (plan D9).
fn face_azimuths_mdeg(input: &CrownInput, faces: u32, data: &StepA) -> Vec<i32> {
    let even_mdeg = |face: u32| count_of(face) * FULL_TURN_MDEG / count_of(faces);
    (0..faces)
        .map(|face| even_mdeg(face) + face_jitter_mdeg(input, face, data))
        .collect()
}

/// The species value of the face, 0 to 7, spread evenly over −8° to +8°.
fn face_jitter_mdeg(input: &CrownInput, face: u32, data: &StepA) -> i32 {
    let rules = &data.crowns.mat;
    let value = sigma(input, rules.jitter_species_from + face);
    value * 2 * rules.jitter_max_mdeg / i32::from(PARAMETER_MAX) - rules.jitter_max_mdeg
}

/// A faceted gem: planes falling away from the apex round a flat table.
struct Gem {
    /// The horizontal unit normal of each face, in units of `NORMAL_UM`.
    normals: Vec<(i32, i32)>,
    apex_um: (i32, i32),
    /// The table's radius as a share of the crown's radius.
    table_pm: i32,
    /// The tangent of the tilt, in millionths.
    slope_micro: i64,
    depth_um: i32,
}

impl Gem {
    fn of(input: &CrownInput, faces: u32, data: &StepA) -> Gem {
        let rules = &data.crowns.mat;
        let tilt_mdeg = rules.tilt_base_mdeg + rules.tilt_per_iota_mdeg * iota_of(input, 0);
        let slope = libm::tan(outline::rad(tilt_mdeg));
        let normal_of = |azimuth_mdeg| outline::unit_um(azimuth_mdeg, NORMAL_UM);
        Gem {
            normals: face_azimuths_mdeg(input, faces, data)
                .into_iter()
                .map(normal_of)
                .collect(),
            apex_um: outline::unit_um(
                rules.apex_dir_per_iota_mdeg * iota_of(input, 2),
                rules.apex_shift_per_iota_um * iota_of(input, 3),
            ),
            table_pm: rules.table_base_pm + rules.table_per_iota_pm * iota_of(input, 1),
            slope_micro: i64::from(rounded(slope * MILLIONTHS)),
            depth_um: relief_depth_um(&input.iota, data),
        }
    }

    /// `min` over the faces of `D − tan(tilt) · max(0, (p − apex) · n − table)`, clamped at 0, as
    /// a share of D.
    fn value_pm(&self, p: &CrownPoint) -> i32 {
        let table_um = scaled(p.crown_radius_um, self.table_pm, PER_MILLE);
        let from_apex_um = (p.x_um - self.apex_um.0, p.y_um - self.apex_um.1);
        self.normals
            .iter()
            .map(|&normal| self.face_pm(reach_along_um(from_apex_um, normal) - table_um))
            .fold(PER_MILLE, i32::min)
    }

    /// How high a face stands `past_table_um` beyond the table's edge, as a share of D.
    fn face_pm(&self, past_table_um: i32) -> i32 {
        let fall_um = i64::from(past_table_um.max(0)) * self.slope_micro / MILLION;
        let left_um = i64::from(self.depth_um) - fall_um;
        let share_pm = left_um * i64::from(PER_MILLE) / i64::from(self.depth_um);
        share_pm.clamp(0, i64::from(PER_MILLE)) as i32
    }
}

/// How far the offset (`x_um`, `y_um`) reaches along the normal (`normal_x`, `normal_y`), which
/// is `NORMAL_UM` long.
fn reach_along_um((x_um, y_um): (i32, i32), (normal_x, normal_y): (i32, i32)) -> i32 {
    let reach = i64::from(x_um) * i64::from(normal_x) + i64::from(y_um) * i64::from(normal_y);
    (reach / i64::from(NORMAL_UM)) as i32
}

// Computation: the rule grid (ADD L675).

fn com_pattern(input: &CrownInput, p: &CrownPoint, data: &StepA) -> Pattern {
    Pattern {
        f_pm: RuleGrid::of(input, data).value_pm(p),
        shown: COM_COUNT_ALWAYS_SHOWN,
    }
}

/// One step of the elementary automaton `rule` on a row of `width` cells. Bit j of a row is cell
/// j counted from the left, and the cells beyond both edges are 0.
fn automaton_step(row: u32, rule: u8, width: u32) -> u32 {
    // Each cell's left neighbour sits in the bit below it, its right neighbour in the bit above.
    let (left, right) = (row << 1, row >> 1);
    // A neighbourhood is numbered by its three cells read as bits, the left cell the highest.
    let cells_in = |neighbourhood: u32| {
        [(left, 0b100), (row, 0b010), (right, 0b001)]
            .into_iter()
            .map(|(cells, weight)| {
                if neighbourhood & weight != 0 {
                    cells
                } else {
                    !cells
                }
            })
            .fold(u32::MAX, |both, cells| both & cells)
    };
    // The rule holds one bit for each of its neighbourhoods: whether the middle cell lives next.
    let live = (0..u8::BITS)
        .filter(|&neighbourhood| (rule >> neighbourhood) & 1 == 1)
        .fold(0, |cells, neighbourhood| cells | cells_in(neighbourhood));
    live & ((1 << width) - 1)
}

/// The rule grid of one crown: a square of cells, the first row at the front.
struct RuleGrid {
    /// Cells along each side.
    side: i32,
    /// Bit j of a row is its cell j from the left, before the grid is mirrored.
    rows: Vec<u32>,
    mirrored: bool,
    shift_um: i32,
    corner_um: i32,
    cell_um: i32,
    pitch_um: i32,
}

impl RuleGrid {
    fn of(input: &CrownInput, data: &StepA) -> RuleGrid {
        let rules = &data.crowns.com;
        let side = (crown_diameter_um(input.tier, data) / i64::from(rules.pitch_um)) as u32;
        let rule_at = (usize::from(input.k) + sigma(input, 0) as usize) % rules.rules.len();
        let rule = rules.rules[rule_at];
        let seed_bits = input.seed.lanes[1] & ((1 << side) - 1);
        let rows = std::iter::successors(Some(seed_bits as u32), |&row| {
            Some(automaton_step(row, rule, side))
        });
        RuleGrid {
            side: count_of(side),
            rows: rows.take(side as usize).collect(),
            mirrored: input.k.is_multiple_of(2),
            shift_um: scaled(
                rules.pitch_um,
                iota_of(input, 1),
                count_of(rules.offset_steps),
            ),
            corner_um: rules.corner_per_iota_um * iota_of(input, 0),
            cell_um: rules.cell_um,
            pitch_um: rules.pitch_um,
        }
    }

    /// f = 1 inside a live cell, 0 elsewhere.
    fn value_pm(&self, p: &CrownPoint) -> i32 {
        let (column, across_um) = self.nearest_cell(p.x_um - self.shift_um);
        let (row, along_um) = self.nearest_cell(p.y_um);
        if self.is_live(column, row) && self.in_cell(across_um, along_um) {
            PER_MILLE
        } else {
            0
        }
    }

    /// The cell of a row or column nearest `along_um`, and how far `along_um` lies past its centre.
    /// The cells are centred on the crown's centre, the first at the lowest position.
    fn nearest_cell(&self, along_um: i32) -> (i32, i32) {
        let pitch_um = i64::from(self.pitch_um);
        let gaps = i64::from(self.side) - 1;
        // Twice `along_um` from the first cell's centre: cell n stands at 2 n pitches.
        let twice_um = 2 * i64::from(along_um) + gaps * pitch_um;
        let index = (twice_um + pitch_um).div_euclid(2 * pitch_um);
        let centre_um = (2 * index - gaps) * pitch_um / 2;
        (index as i32, along_um - centre_um as i32)
    }

    fn is_live(&self, column: i32, row: i32) -> bool {
        let on_grid = |index: i32| (0..self.side).contains(&index);
        if !on_grid(column) || !on_grid(row) {
            return false;
        }
        let from_left = if self.mirrored {
            self.side - 1 - column
        } else {
            column
        };
        (self.rows[row as usize] >> from_left) & 1 == 1
    }

    /// Whether the offset from a cell's centre lies in the cell: a square with rounded corners.
    fn in_cell(&self, across_um: i32, along_um: i32) -> bool {
        let straight_um = self.cell_um / 2 - self.corner_um;
        let past_straight = |offset_um: i32| i64::from((offset_um.abs() - straight_um).max(0));
        length_um(past_straight(across_um), past_straight(along_um)) <= self.corner_um
    }
}

// Biology: phyllotaxis (ADD L676).

/// The arms raised (k + 1 of the 8) and whether that is the tag's count.
fn bio_arms(input: &CrownInput, data: &StepA) -> (u32, bool) {
    let rules = &data.crowns.bio;
    let wanted = u32::from(input.k) + rules.arms_from_k;
    count_or_smallest(wanted, rules.smallest_arms, rules.arms)
}

fn bio_pattern(input: &CrownInput, p: &CrownPoint, data: &StepA) -> Pattern {
    let (raised_arms, shown) = bio_arms(input, data);
    Pattern {
        f_pm: Rosette::of(input, raised_arms, data).value_pm(p),
        shown,
    }
}

/// How a dot falls from its peak to the floor at its edge: a parabola, or a cone.
#[derive(Clone, Copy)]
enum DotProfile {
    Domed,
    Conical,
}

impl DotProfile {
    /// How much of its peak a dot of `radius_um` stands `distance_um` from its centre.
    fn share_pm(self, distance_um: i32, radius_um: i32) -> i32 {
        if distance_um >= radius_um {
            return 0;
        }
        let (distance, radius) = (i64::from(distance_um), i64::from(radius_um));
        let whole = i64::from(PER_MILLE);
        let share = match self {
            DotProfile::Domed => whole - whole * distance * distance / (radius * radius),
            DotProfile::Conical => whole - whole * distance / radius,
        };
        share as i32
    }
}

/// The dots of one crown on the golden angle, with the centre boss.
struct Rosette<'a> {
    data: &'a StepA,
    /// N = ⌊π R² / s²⌋, the dots that fit the disc of radius `radius_um` at spacing s.
    dots: i32,
    /// The crown's radius along 90°, where the rosette outline is nearest the centre (plan D9).
    radius_um: i32,
    boss_um: i32,
    profile: DotProfile,
    first_arm: i32,
    raised_arms: i32,
}

impl<'a> Rosette<'a> {
    fn of(input: &CrownInput, raised_arms: u32, data: &'a StepA) -> Rosette<'a> {
        let rules = &data.crowns.bio;
        let spacing_um =
            i64::from(rules.spacing_base_um + rules.spacing_per_iota_um * iota_of(input, 1));
        let radius_um = crown_radius_um(Field::BIO, QUARTER_TURN_MDEG, input.tier, data);
        let disc_um2 = PI_MILLIONTHS * i64::from(radius_um).pow(2) / MILLION;
        Rosette {
            data,
            dots: (disc_um2 / spacing_um.pow(2)) as i32,
            radius_um,
            boss_um: rules.boss_base_um + rules.boss_per_iota_um * iota_of(input, 2),
            profile: if sigma(input, 0) % 2 == 0 {
                DotProfile::Domed
            } else {
                DotProfile::Conical
            },
            first_arm: iota_of(input, 0),
            raised_arms: count_of(raised_arms),
        }
    }

    fn dot_radius_um(&self) -> i32 {
        self.data.crowns.bio.dot_um / 2
    }

    /// f = 1 on the boss, else the highest dot over the sample.
    fn value_pm(&self, p: &CrownPoint) -> i32 {
        let reach_um = length_um(p.x_um.into(), p.y_um.into());
        if reach_um <= self.boss_um {
            return PER_MILLE;
        }
        self.dots_near(reach_um)
            .map(|dot| self.dot_pm(dot, p))
            .max()
            .unwrap_or(0)
    }

    /// The dots a sample `reach_um` from the centre can lie in. Dot j stands `R · √(j / N)` out,
    /// so those within a dot's radius of `reach_um` have an index within N · (reach ± radius)² /
    /// R², give or take the rounding of their places.
    fn dots_near(&self, reach_um: i32) -> Range<i32> {
        let index_at = |out_um: i32| {
            let dots = i64::from(self.dots);
            (dots * i64::from(out_um).pow(2) / i64::from(self.radius_um).pow(2)) as i32
        };
        let dot_radius_um = self.dot_radius_um();
        let first = index_at((reach_um - dot_radius_um).max(0)) - 1;
        let last = index_at(reach_um + dot_radius_um) + 2;
        first.max(0)..last.min(self.dots)
    }

    /// Dot j: at radius `R · √(j / N)` and angle `j · 137.508°`.
    fn dot_centre_um(&self, dot: i32) -> (i32, i32) {
        let radius_um = i64::from(self.radius_um).pow(2) * i64::from(dot) / i64::from(self.dots);
        let angle_mdeg = dot * self.data.crowns.bio.golden_mdeg % FULL_TURN_MDEG;
        outline::unit_um(angle_mdeg, radius_um.isqrt() as i32)
    }

    fn dot_pm(&self, dot: i32, p: &CrownPoint) -> i32 {
        let (x_um, y_um) = self.dot_centre_um(dot);
        let distance_um = length_um(i64::from(p.x_um - x_um), i64::from(p.y_um - y_um));
        let share_pm = self.profile.share_pm(distance_um, self.dot_radius_um());
        scaled(share_pm, self.peak_pm(dot), PER_MILLE)
    }

    fn peak_pm(&self, dot: i32) -> i32 {
        if self.is_raised(dot) {
            PER_MILLE
        } else {
            self.data.crowns.bio.low_dot_pm
        }
    }

    /// Dot j belongs to arm `j mod 8`; arm `(ι0 + 3 i) mod 8` is raised for each i below the count.
    fn is_raised(&self, dot: i32) -> bool {
        let rules = &self.data.crowns.bio;
        let (arms, stride) = (count_of(rules.arms), count_of(rules.arm_stride));
        (0..self.raised_arms).any(|step| (self.first_arm + stride * step) % arms == dot % arms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::Glyphs;
    use crate::height::{TIER_3_CROWN_FLOOR, Tally, build_tally};
    use crate::raster::{HeightField, Region};
    use crate::seed::{Casting, Owner, ProfileKey, cast};
    use crate::spec::{TallyKind, TallySpec};
    use crate::testkit::{cast_for, index_at_um, owner};
    use af_cards::use_row::Area;
    use std::collections::BTreeSet;

    const FIELDS: [Field; 6] = [
        Field::PLA,
        Field::ENG,
        Field::PHY,
        Field::MAT,
        Field::COM,
        Field::BIO,
    ];
    /// The day the testkit's castings are known.
    const DAY_KNOWN: u16 = 10;
    const STEP_UM: i32 = 100;
    /// A sample line a half step beside a crown axis, which no vortex of the banded globes
    /// below reaches.
    const BESIDE_AXIS_UM: i32 = -50;

    fn spec_of(card_id: &str, field: Field, tier: u8, k: u8) -> TallySpec {
        TallySpec {
            card_id: card_id.to_string(),
            kind: TallyKind::Real,
            field,
            tier,
            primary_k: k,
            second_k: None,
            areas: Some([Area::Science, Area::Planet, Area::People]),
            braid: None,
        }
    }

    fn build(spec: &TallySpec, casting: &Casting) -> Tally {
        build_tally(
            spec,
            casting,
            &owner(),
            &StepA::builtin(),
            &Glyphs::builtin(),
        )
    }

    /// The first card of a family whose species parameter σ`index` is `wanted`.
    fn card_with_sigma(family: &str, index: u32, wanted: u8) -> String {
        (0..)
            .map(|number| format!("test:{family}-{number}"))
            .find(|id| species(id, index) == wanted)
            .expect("some card id has every species value")
    }

    #[test]
    fn the_count_limits_per_tier() {
        let d = StepA::builtin();
        let across: Vec<u32> = (1..=5).map(|tier| readable_across(tier, &d)).collect();
        assert_eq!(across, [11, 10, 8, 7, 5]);
        let around: Vec<u32> = (2..=4).map(|tier| readable_around(tier, &d)).collect();
        assert_eq!(around, [31, 27, 22]);
    }

    #[test]
    fn a_count_above_the_tier_limit_falls_back_to_the_smallest_form() {
        // PLA, the relic tag (k 6) at tier 4: 8 bands against a limit of 7.
        assert_eq!(count_or_smallest(8, 3, 7), (3, false));
        // PLA k 3 at tier 3.
        assert_eq!(count_or_smallest(5, 3, 8), (5, true));
        let shown_by = |tier: u8, k: u8| {
            let spec = spec_of("test:pla-limit", Field::PLA, tier, k);
            build(&spec, &cast_for(&spec.card_id)).halves[0].count_shown
        };
        assert!(!shown_by(4, 6));
        assert!(shown_by(3, 3));
    }

    /// A tier 3 banded globe of the card whose σ0 is 0, with its crown turned by `turn` · 45°.
    ///
    /// σ0 = 0 makes the vortex smallest and ι2 = 7 puts its centre half a half-width to the
    /// right of the crown's front-to-back axis, so no band beside that axis is covered. No wave
    /// (ι0 = 0), depth 1.6 mm (ι4 = 0) and no dome (ι5 = 0) leave each band exactly 0.4 or 0.8 of
    /// 1.6 mm high.
    fn banded_globe(k: u8, turn: u8) -> Tally {
        let id = card_with_sigma("pla", 0, 0);
        let casting = Casting {
            iota: [0, 0, 7, 0, 0, 0, turn, 0],
            ..cast_for(&id)
        };
        build(&spec_of(&id, Field::PLA, 3, k), &casting)
    }

    /// The crown samples along the line `BESIDE_AXIS_UM` from the crown's own front-to-back
    /// axis, from the front of the pattern to its back, the crown turned by `turn` · 45°: each
    /// as (height above the floor, high).
    fn along_the_crown_axis(raster: &HeightField, turn: u8) -> Vec<(i32, bool)> {
        let turn_mdeg = i32::from(turn) * StepA::builtin().relief.turn_per_iota_mdeg;
        let sample_at = |y_um: i32| {
            let (theta_mdeg, r_um) = outline::polar_um(BESIDE_AXIS_UM, y_um);
            let at_um = outline::unit_um(theta_mdeg + turn_mdeg, r_um);
            index_at_um(raster, at_um, STEP_UM)
        };
        (-140..=140)
            .map(|step| sample_at(step * STEP_UM))
            .filter_map(|at| match raster.region[at] {
                Region::Crown { high, .. } => Some((raster.z[at] - TIER_3_CROWN_FLOOR, high)),
                _ => None,
            })
            .collect()
    }

    /// The samples make `bands` bands: the front one low, each next one the other way, and each
    /// exactly 0.4 or 0.8 of 1.6 mm high.
    fn assert_bands(samples: &[(i32, bool)], bands: usize) {
        let changes = samples.windows(2).filter(|pair| pair[0].1 != pair[1].1);
        assert_eq!(changes.count() + 1, bands);
        assert!(
            samples.first().is_some_and(|&(_, high)| !high),
            "the front band is low"
        );
        for &(height, high) in samples {
            assert_eq!(height, if high { 128 } else { 64 });
        }
    }

    #[test]
    fn pla_tier_3_k_3_shows_five_bands_after_filtering() {
        let raster = banded_globe(3, 0).raster;
        assert_bands(&along_the_crown_axis(&raster, 0), 5);
    }

    #[test]
    fn pla_counts_the_bands_its_turned_crown_can_hold() {
        // Tier 3: the crown is 26 mm along its long axis, 17.4 mm along its short one and
        // 20.4 mm along the axis of a turn of 45°, which hold 8, 5 and 6 bands at 3 mm.
        let data = StepA::builtin();
        let long = readable_across(3, &data);
        let holds = [
            (0, long),
            (1, 6),
            (2, 5),
            (3, 6),
            (4, long),
            (5, 6),
            (6, 5),
            (7, 6),
        ];
        for (turn, fits) in holds {
            for k in 1..=6 {
                let spec = spec_of("test:pla-turned", Field::PLA, 3, k);
                let mut casting = cast_for(&spec.card_id);
                casting.iota[TURN_IOTA] = turn;
                let shown = count_shown(&CrownInput::of(&spec, &casting), &data);
                let all_fit = u32::from(k) + 2 <= fits;
                assert_eq!(shown, all_fit, "k = {k}, turned {turn} · 45°");
            }
        }
    }

    #[test]
    fn a_turned_pla_crown_shows_the_bands_it_counts_or_falls_back_to_three() {
        // (k, turn, bands on the crown, count shown). A quarter turn lays the short axis along
        // the stack, which holds 5 bands: k 3 shows its 5, k 4 falls back to 3 where 6 would not
        // fit. A turn of 45° holds 6, and with no turn the long axis does.
        let cases = [
            (3, 2, 5, true),
            (4, 2, 3, false),
            (4, 1, 6, true),
            (4, 0, 6, true),
        ];
        for (k, turn, bands, shown) in cases {
            let tally = banded_globe(k, turn);
            assert_eq!(
                tally.halves[0].count_shown, shown,
                "k = {k}, turned {turn} · 45°"
            );
            assert_bands(&along_the_crown_axis(&tally.raster, turn), bands);
        }
    }

    /// Whether the crown sample at each half degree round the circle u = 0.6 is high.
    fn high_round_the_middle(tally: &Tally, tier: u8) -> Vec<bool> {
        let data = StepA::builtin();
        let s_pm = crown_s_pm(tier, &data.steps);
        (0..720)
            .map(|step| {
                let theta_mdeg = step * 500;
                let rho_um = outline::rho_um(Field::ENG, theta_mdeg, &data.outline);
                let radius_um = scaled(scaled(rho_um, s_pm, PER_MILLE), 600, PER_MILLE);
                let at_um = outline::unit_um(theta_mdeg, radius_um);
                let at = index_at_um(&tally.raster, at_um, STEP_UM);
                matches!(tally.raster.region[at], Region::Crown { high: true, .. })
            })
            .collect()
    }

    /// The runs of `true` going once round the circle.
    fn runs_round(high: &[bool]) -> usize {
        let count = high.len();
        (0..count)
            .filter(|&at| high[at] && !high[(at + count - 1) % count])
            .count()
    }

    #[test]
    fn eng_k_4_shows_six_spokes_around_the_middle_of_the_crown() {
        // With σ0 odd a chord also crosses the circle between two spokes (plan D9); those runs
        // are not spokes, so such a crown shows the six spokes among more runs.
        for sigma_0 in [0, 1] {
            let id = card_with_sigma("eng", 0, sigma_0);
            let casting = cast_for(&id);
            let t = build(&spec_of(&id, Field::ENG, 2, 4), &casting);
            let high = high_round_the_middle(&t, 2);
            // Spoke j at u = 0.6 stands at j · 60° + 3° ι1 (the twist) + 45° ι6 (the turn).
            let twist = usize::from(casting.iota[TWIST_IOTA]);
            let turn = usize::from(casting.iota[TURN_IOTA]);
            let spoke_step = |spoke: usize| (120 * spoke + 6 * twist + 90 * turn) % 720;
            assert!(
                (0..6).all(|spoke| high[spoke_step(spoke)]),
                "σ0 = {sigma_0}"
            );
            let runs = runs_round(&high);
            if sigma_0 == 0 {
                assert_eq!(runs, 6);
            } else {
                assert!(runs >= 6, "{runs} runs");
            }
        }
    }

    #[test]
    fn phy_falls_back_to_1_2_when_m_half_waves_do_not_fit() {
        let data = StepA::builtin();
        let spec = spec_of("test:phy-waves", Field::PHY, 5, 4);
        let casting = cast_for(&spec.card_id);
        let input = CrownInput::of(&spec, &casting);
        let waves = phy_waves(&input, &data); // m = 6 or 7 against readable_across(5) = 5
        assert_eq!((waves.n, waves.m, waves.shown), (1, 2, false));
        assert!(!count_shown(&input, &data));

        let spec = spec_of("test:phy-waves", Field::PHY, 2, 2);
        let input = CrownInput::of(&spec, &casting);
        let waves = phy_waves(&input, &data);
        assert_eq!(waves.n, 2);
        assert!([4, 5].contains(&waves.m), "m = {}", waves.m);
        assert!(waves.shown && count_shown(&input, &data));
    }

    #[test]
    fn the_crown_turns_by_iota_6() {
        // ι3 = 3 slides the figure along x, which breaks the quarter-turn symmetry that the
        // nodal lines of this family otherwise have, so that the turn can be seen.
        let spec = spec_of("test:phy-turn", Field::PHY, 3, 3);
        let casting_turned_by = |turn: u8| {
            let mut iota = cast_for(&spec.card_id).iota;
            (iota[SLIDE_IOTA], iota[TURN_IOTA]) = (3, turn);
            // No mark, so no beads: they stand on the tread, which the turn does not move, and
            // this test compares the crown alone.
            Casting {
                iota,
                mark: 0,
                ..cast_for(&spec.card_id)
            }
        };
        let upright = build(&spec, &casting_turned_by(0)).raster;
        let turned = build(&spec, &casting_turned_by(2)).raster;
        let last = turned.width - 1;
        let (mut crown, mut differing, mut unturned_differing) = (0, 0, 0);
        for row in 0..turned.height {
            for col in 0..turned.width {
                let at = turned.index(col, row);
                if !matches!(turned.region[at], Region::Crown { .. }) {
                    continue;
                }
                crown += 1;
                // A quarter turn counter-clockwise takes (last − row, col) to (col, row).
                let from = upright.index(last - row, col);
                differing += usize::from(upright.z[from] != turned.z[at]);
                unturned_differing += usize::from(upright.z[at] != turned.z[at]);
            }
        }
        assert!(crown > 0);
        assert!(differing * 50 <= crown, "{differing} of {crown} differ");
        assert!(unturned_differing * 50 > crown, "the turn changed nothing");
    }

    #[test]
    fn a_crown_point_is_seen_in_the_frame_turned_back_by_iota_6() {
        let spec = spec_of("test:phy-point", Field::PHY, 2, 3);
        let data = StepA::builtin();
        let mut casting = cast_for(&spec.card_id);
        let seen = |casting: &Casting| {
            let input = CrownInput::of(&spec, casting);
            let p = CrownPoint::new(0, -10_000, 20_000, &input, &data);
            (p.u_pm, p.phi_mdeg, p.x_um, p.y_um)
        };
        casting.iota[TURN_IOTA] = 0;
        assert_eq!(seen(&casting), (500, 270_000, 0, -10_000));
        // Turned a quarter, the front is the crown's left.
        casting.iota[TURN_IOTA] = 2;
        assert_eq!(seen(&casting), (500, 180_000, -10_000, 0));
    }

    #[test]
    fn a_ridge_is_full_on_its_top_and_half_at_its_edge() {
        let d = StepA::builtin();
        let width_um = d.relief.ridge_width_um;
        let edge_um = d.relief.ridge_edge_um;
        let ridge_at = |distance_um: i32| ridge_pm(distance_um, width_um, &d);
        assert_eq!(ridge_at(0), 1_000);
        assert_eq!(ridge_at(width_um / 2), 500);
        assert_eq!(ridge_at(-width_um / 2), 500);
        assert_eq!(ridge_at(width_um / 2 + edge_um), 0);
    }

    #[test]
    fn a_crossing_of_nodal_lines_is_on_the_line() {
        // With (n, m) = (1, 2) and σ = +1, g and ∇g both vanish at the centre of the plate.
        let plate = Plate {
            n: 1,
            m: 2,
            sign: 1,
            zoom_pm: 1_000,
            shift_steps: 0,
            phase_steps: 8,
            radius_um: 10_000,
        };
        assert_eq!(plate.distance_to_nodal_line_um(0, 0), 0);
    }

    #[test]
    fn relief_depth_and_dome_follow_iota_4_and_5() {
        let d = StepA::builtin();
        let relief_at = |u_pm: i32, iota: [u8; 8]| relief_10um(1_000, u_pm, &iota, 1_000, &d);
        // D = 1.6 mm, no dome at the edge.
        assert_eq!(relief_at(1_000, [0, 0, 0, 0, 0, 0, 0, 0]), 160);
        // D = 1.6 + 0.91 mm, dome 0.98 mm at the centre.
        assert_eq!(relief_at(0, [0, 0, 0, 0, 7, 7, 0, 0]), 251 + 98);
    }

    /// The casting of `card_id` with no turn, so that the crown's frame is the outline's.
    fn unturned(card_id: &str) -> Casting {
        let mut casting = cast_for(card_id);
        casting.iota[TURN_IOTA] = 0;
        casting
    }

    /// The pattern at a position of the crown's frame, which an unturned casting shares with the
    /// outline.
    fn pattern_at(input: &CrownInput, at_um: (i32, i32), data: &StepA) -> Pattern {
        let (theta_mdeg, _) = outline::polar_um(at_um.0, at_um.1);
        let radius_um = crown_radius_um(input.field, theta_mdeg, input.tier, data);
        let point = CrownPoint::new(at_um.0, at_um.1, radius_um, input, data);
        pattern(input, &point, data)
    }

    /// The live cells of each row of a tier 2 COM crown, from the front, read at the cells'
    /// centres: cell `index` of a side of 13 stands `(2 · index − 12) · pitch / 2` out.
    fn com_rows(card_id: &str, k: u8) -> Vec<Vec<bool>> {
        let data = StepA::builtin();
        let rules = &data.crowns.com;
        let spec = spec_of(card_id, Field::COM, 2, k);
        let casting = unturned(card_id);
        let input = CrownInput::of(&spec, &casting);
        let side = (crown_diameter_um(spec.tier, &data) / i64::from(rules.pitch_um)) as i32;
        let shift_um = i32::from(casting.iota[1]) * rules.pitch_um / count_of(rules.offset_steps);
        let centre_um = |index: i32| (2 * index - (side - 1)) * rules.pitch_um / 2;
        (0..side)
            .map(|row| {
                (0..side)
                    .map(|column| {
                        let at_um = (centre_um(column) + shift_um, centre_um(row));
                        pattern_at(&input, at_um, &data).f_pm == PER_MILLE
                    })
                    .collect()
            })
            .collect()
    }

    /// One step of the elementary automaton with rule number `rule`, worked cell by cell: the
    /// cell's left neighbour, itself and its right neighbour read as a number from 0 to 7 pick
    /// the bit of the rule that says whether it lives.
    fn automaton_row_after(row: &[bool], rule: u8) -> Vec<bool> {
        let alive_at = |at: isize| {
            let cell = usize::try_from(at).ok().and_then(|at| row.get(at));
            cell.copied().unwrap_or(false)
        };
        (0..row.len() as isize)
            .map(|at| {
                let neighbourhood = 4 * u8::from(alive_at(at - 1))
                    + 2 * u8::from(alive_at(at))
                    + u8::from(alive_at(at + 1));
                (rule >> neighbourhood) & 1 == 1
            })
            .collect()
    }

    #[test]
    fn com_first_row_is_the_seed_bits_and_mirrors_for_even_k() {
        // Tier 2 holds 13 columns: ⌊50 mm · 0.61 / 2.2 mm⌋.
        let casting = unturned("test:com-2");
        let seed_bits: Vec<bool> = (0..13)
            .map(|bit| ((casting.seed.lanes[1] >> bit) & 1) == 1)
            .collect();
        let mirrored: Vec<bool> = seed_bits.iter().rev().copied().collect();
        // A palindrome would pass the mirroring check with no mirroring at all.
        assert_ne!(seed_bits, mirrored, "the seeded first row is a palindrome");
        let front_row = |k: u8| com_rows("test:com-2", k).swap_remove(0);
        assert_eq!(front_row(3), seed_bits);
        assert_eq!(front_row(2), mirrored);
    }

    #[test]
    fn com_rows_follow_the_rule() {
        let data = StepA::builtin();
        let rules = &data.crowns.com.rules;
        for k in [3_u8, 4] {
            let mut rows = com_rows("test:com-2", k);
            if k.is_multiple_of(2) {
                // An even k shows the grid mirrored; the automaton runs on the unmirrored one.
                rows.iter_mut().for_each(|row| row.reverse());
            }
            let wanted = usize::from(k) + usize::from(species("test:com-2", 0));
            let rule = rules[wanted % rules.len()];
            for pair in rows.windows(2) {
                assert_eq!(
                    pair[1],
                    automaton_row_after(&pair[0], rule),
                    "k {k}, rule {rule}"
                );
            }
        }
    }

    #[test]
    fn bio_raises_k_plus_1_arms_chosen_by_iota_0() {
        let data = StepA::builtin();
        let spec = spec_of("test:bio-arms", Field::BIO, 3, 3);
        let mut casting = unturned(&spec.card_id);
        casting.iota[0] = 5;
        let input = CrownInput::of(&spec, &casting);
        let (raised_arms, _) = bio_arms(&input, &data);
        assert_eq!(raised_arms, 4);
        let rosette = Rosette::of(&input, raised_arms, &data);
        let (mut checked, raised) = (0, [5, 0, 3, 6]);
        for dot in 0..rosette.dots {
            let centre_um = rosette.dot_centre_um(dot);
            // The boss stands over the dots nearest the centre.
            if length_um(centre_um.0.into(), centre_um.1.into()) <= rosette.boss_um {
                continue;
            }
            let expected_pm = if raised.contains(&(dot % 8)) {
                1_000
            } else {
                600
            };
            assert_eq!(
                pattern_at(&input, centre_um, &data).f_pm,
                expected_pm,
                "dot {dot}"
            );
            checked += 1;
        }
        assert!(checked > 8, "only {checked} dots stand clear of the boss");
    }

    #[test]
    fn bio_arms_and_mat_faces_fall_back_above_the_limit() {
        let data = StepA::builtin();
        assert_eq!(count_or_smallest(7, 2, 8), (7, true)); // BIO relic tag: 7 arms of 8 shown
        let relic = spec_of("test:bio-limit", Field::BIO, 2, 6);
        let casting = cast_for(&relic.card_id);
        assert_eq!(
            bio_arms(&CrownInput::of(&relic, &casting), &data),
            (7, true)
        );
        // MAT k 6 at tier 5: 11 faces against readable_around(5) = 17, so shown.
        assert_eq!(readable_around(5, &data), 17);
        let gem = spec_of("test:mat-limit", Field::MAT, 5, 6);
        let casting = cast_for(&gem.card_id);
        assert_eq!(
            mat_faces(&CrownInput::of(&gem, &casting), &data),
            (11, true)
        );
        assert!(build(&gem, &casting).halves[0].count_shown);
        // The MAT fallback form when a limit is passed.
        assert_eq!(count_or_smallest(11, 6, 10), (6, false));
    }

    #[test]
    fn mat_face_jitter_is_the_same_for_every_player() {
        let data = StepA::builtin();
        let spec = spec_of("test:mat-3", Field::MAT, 3, 3);
        let ours = cast_for(&spec.card_id);
        let other_owner = Owner {
            profile: ProfileKey { high: 7, low: 11 },
            ..owner()
        };
        let theirs = cast(
            &other_owner,
            &spec.card_id,
            DAY_KNOWN,
            &BTreeSet::new(),
            &data,
        );
        assert_ne!(ours.seed, theirs.seed);
        let faces_of = |casting: &Casting| mat_faces(&CrownInput::of(&spec, casting), &data).0;
        let azimuths = |casting: &Casting| {
            let input = CrownInput::of(&spec, casting);
            face_azimuths_mdeg(&input, faces_of(casting), &data)
        };
        let azimuths_ours = azimuths(&ours);
        assert_eq!(azimuths_ours, azimuths(&theirs));
        // Eight faces, each within ±8° of its even share of the turn.
        assert_eq!(azimuths_ours.len(), 8);
        for (face, azimuth_mdeg) in azimuths_ours.iter().enumerate() {
            let even_mdeg = face as i32 * FULL_TURN_MDEG / 8;
            assert!((azimuth_mdeg - even_mdeg).abs() <= data.crowns.mat.jitter_max_mdeg);
        }
        // The apex moves with ι2 (its direction) and ι3 (its distance).
        let apex_with = |iota_2: u8, iota_3: u8| {
            let mut casting = ours.clone();
            (casting.iota[2], casting.iota[3]) = (iota_2, iota_3);
            Gem::of(&CrownInput::of(&spec, &casting), faces_of(&casting), &data).apex_um
        };
        assert_ne!(apex_with(1, 2), apex_with(3, 2));
        assert_ne!(apex_with(1, 2), apex_with(1, 5));
    }

    /// Whether a sample of the crown lies within `reach` samples of one that is not.
    fn near_the_crown_edge(raster: &HeightField, col: u32, row: u32, reach: i32) -> bool {
        (-reach..=reach).any(|down| {
            (-reach..=reach).any(|right| {
                let col = col.saturating_add_signed(right);
                let row = row.saturating_add_signed(down);
                !matches!(raster.region[raster.index(col, row)], Region::Crown { .. })
            })
        })
    }

    /// The floor of a crown and the most its relief can stand above it (the depth and the dome),
    /// in units of 10 µm.
    fn crown_range_10um(tier: u8, iota: &[u8; IOTA_COUNT], data: &StepA) -> (i32, i32) {
        let steps = &data.steps;
        let floor_um = steps.tread_z_um + i32::from(tier) * steps.riser_um;
        let dome_um = data.relief.dome_per_iota_um * i32::from(iota[DOME_IOTA]);
        let ceiling_um = floor_um + relief_depth_um(iota, data) + dome_um;
        let unit_um = data.filters.round_to_um;
        (floor_um / unit_um, ceiling_um / unit_um)
    }

    /// Asserts that every crown sample of `raster` stands within `(floor, ceiling)`. The opening
    /// rounds the crown's own convex corners, where its edge steps down 2 mm, so a sample may stand
    /// below the floor only within the opening's reach of that edge, and there no lower than the
    /// step below the crown.
    fn assert_crown_within(
        raster: &HeightField,
        (floor, ceiling): (i32, i32),
        name: &str,
        data: &StepA,
    ) {
        let reach = data.filters.opening_radius_um / data.size.raster_step_um;
        let step_below = floor - data.steps.riser_um / data.filters.round_to_um;
        for row in 0..raster.height {
            for col in 0..raster.width {
                let at = raster.index(col, row);
                if !matches!(raster.region[at], Region::Crown { .. }) {
                    continue;
                }
                let z = raster.z[at];
                assert!(z <= ceiling, "{name}: z {z} at ({col}, {row}) > {ceiling}");
                if z >= floor {
                    continue;
                }
                let near_edge = near_the_crown_edge(raster, col, row, reach);
                assert!(near_edge, "{name}: z {z} at ({col}, {row}) < {floor}");
                assert!(
                    z >= step_below,
                    "{name}: z {z} at ({col}, {row}) < {step_below}"
                );
            }
        }
    }

    #[test]
    fn every_family_stays_between_floor_and_floor_plus_depth_plus_dome() {
        let data = StepA::builtin();
        for field in FIELDS {
            for tier in 2..=4_u8 {
                for k in 1..=6_u8 {
                    let spec = spec_of(&format!("test:{field:?}-bounds"), field, tier, k);
                    let casting = cast_for(&spec.card_id);
                    let range = crown_range_10um(tier, &casting.iota, &data);
                    let name = format!("{field:?} tier {tier} k {k}");
                    assert_crown_within(&build(&spec, &casting).raster, range, &name, &data);
                }
            }
        }
    }
}
