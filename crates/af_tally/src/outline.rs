//! The six field outlines, the kind edges, the Braid blend and the tread frames.
//!
//! Angles are millidegrees counter-clockwise from the viewer's right (the front at 270,000),
//! lengths are micrometres and shares are per-mille. Floats come only from `libm` and IEEE basic
//! operations, which give the same bits on every machine, and every value that leaves this
//! module is rounded to an integer.

use crate::data::{KindEdgeRules, OutlineRules, StepA};
use crate::spec::TallyKind;
use af_cards::use_row::Field;
use std::collections::BTreeSet;
use std::f64::consts::{PI, SQRT_2};

const FULL_TURN_MDEG: i32 = 360_000;
const HALF_TURN_MDEG: i32 = FULL_TURN_MDEG / 2;
const QUARTER_TURN_MDEG: i32 = FULL_TURN_MDEG / 4;
const EIGHTH_TURN_MDEG: i32 = FULL_TURN_MDEG / 8;
const HEXAGON_SIDES: i32 = 6;
const HEXAGON_STEP_MDEG: i32 = FULL_TURN_MDEG / HEXAGON_SIDES;
const PER_MILLE: i32 = 1_000;
const RAD_PER_MDEG: f64 = PI / 180_000.0;
/// A centre line holds a point every 100 mdeg.
const CENTRE_LINE_STEP_MDEG: i32 = 100;
/// A tangent is read across this many segments either side of the one it belongs to.
const TANGENT_REACH_SEGMENTS: usize = 4;

type Point = (i32, i32);

/// The one place angles become radians.
pub fn rad(theta_mdeg: i32) -> f64 {
    f64::from(theta_mdeg) * RAD_PER_MDEG
}

/// `libm::round` (half away from zero) into whole units.
fn rounded(value: f64) -> i32 {
    libm::round(value) as i32
}

/// A point as (θ in 0..360,000 mdeg, r in µm); the origin is (0, 0).
pub fn polar_um(x_um: i32, y_um: i32) -> (i32, i32) {
    let (x, y) = (f64::from(x_um), f64::from(y_um));
    let theta_mdeg = rounded(libm::atan2(y, x) / RAD_PER_MDEG);
    let r_um = rounded(libm::sqrt(x * x + y * y));
    (theta_mdeg.rem_euclid(FULL_TURN_MDEG), r_um)
}

/// The position `len_um` from the origin at `theta_mdeg`, in whole µm.
pub fn unit_um(theta_mdeg: i32, len_um: i32) -> (i32, i32) {
    let angle = rad(theta_mdeg);
    let len = f64::from(len_um);
    (
        rounded(len * libm::cos(angle)),
        rounded(len * libm::sin(angle)),
    )
}

fn count_of(rule: u32) -> i32 {
    i32::try_from(rule).expect("a count in the Step A rules is small")
}

fn norm_squared(x: i32, y: i32) -> i64 {
    let (x, y) = (i64::from(x), i64::from(y));
    x * x + y * y
}

/// The signed distance of `angle_mdeg` from the nearest multiple of `period_mdeg`.
fn nearest_offset_mdeg(angle_mdeg: i32, period_mdeg: i32) -> i32 {
    (angle_mdeg + period_mdeg / 2).rem_euclid(period_mdeg) - period_mdeg / 2
}

/// A field's outline in its own units: the radius along one ray, and the largest radius of the
/// whole shape, to which `rho_um` scales it.
struct Shape {
    radius: f64,
    peak: f64,
}

impl Shape {
    fn scaled_to(&self, max_radius_um: i32) -> i32 {
        rounded(self.radius * f64::from(max_radius_um) / self.peak)
    }
}

/// The plain outline, normalised so that its largest radius is `max_radius_um` (ADD L631).
pub fn rho_um(field: Field, theta_mdeg: i32, rules: &OutlineRules) -> i32 {
    let theta_mdeg = theta_mdeg.rem_euclid(FULL_TURN_MDEG);
    let shape = match field {
        Field::ENG => eng_shape(theta_mdeg, rules),
        Field::MAT => mat_shape(theta_mdeg, rules),
        Field::PHY => circle_shape(rules),
        Field::COM => com_shape(theta_mdeg, rules),
        Field::BIO => bio_shape(theta_mdeg, rules),
        Field::PLA => pla_shape(theta_mdeg, rules),
    };
    shape.scaled_to(rules.max_radius_um)
}

/// Where the ray at `theta_mdeg` leaves the convex polygon bounded by the half-planes
/// `(direction of the normal in mdeg, distance from the centre in µm)`.
fn polygon_radius(theta_mdeg: i32, sides: impl Iterator<Item = (i32, f64)>) -> f64 {
    sides
        .filter_map(|(normal_mdeg, distance_um)| {
            let facing = libm::cos(rad((theta_mdeg - normal_mdeg).rem_euclid(FULL_TURN_MDEG)));
            if facing > 0.0 {
                Some(distance_um / facing)
            } else {
                None
            }
        })
        .fold(f64::INFINITY, f64::min)
}

fn eng_shape(theta_mdeg: i32, rules: &OutlineRules) -> Shape {
    let side_um = f64::from(rules.eng_half_width_um);
    let corner_um = side_um - f64::from(rules.eng_chamfer_um);
    let chamfer_um = (side_um + corner_um) / SQRT_2;
    let sides = (0..4).map(|quarter| (quarter * QUARTER_TURN_MDEG, side_um));
    let chamfers =
        (0..4).map(|quarter| (EIGHTH_TURN_MDEG + quarter * QUARTER_TURN_MDEG, chamfer_um));
    Shape {
        radius: polygon_radius(theta_mdeg, sides.chain(chamfers)),
        peak: libm::sqrt(side_um * side_um + corner_um * corner_um),
    }
}

fn mat_shape(theta_mdeg: i32, rules: &OutlineRules) -> Shape {
    let circumradius_um = f64::from(rules.max_radius_um);
    let apothem_um = circumradius_um * libm::cos(rad(HEXAGON_STEP_MDEG / 2));
    let first_normal_mdeg = rules.mat_flat_side_at_mdeg;
    let sides =
        (0..HEXAGON_SIDES).map(|side| (first_normal_mdeg + side * HEXAGON_STEP_MDEG, apothem_um));
    Shape {
        radius: polygon_radius(theta_mdeg, sides),
        peak: circumradius_um,
    }
}

fn circle_shape(rules: &OutlineRules) -> Shape {
    let radius_um = f64::from(rules.max_radius_um);
    Shape {
        radius: radius_um,
        peak: radius_um,
    }
}

fn bio_shape(theta_mdeg: i32, rules: &OutlineRules) -> Shape {
    let lobe_angle_mdeg = (theta_mdeg - rules.bio_lobe_at_mdeg) * count_of(rules.bio_lobes);
    let lobe = libm::cos(rad(lobe_angle_mdeg.rem_euclid(FULL_TURN_MDEG)));
    let (base_pm, lobe_pm) = (f64::from(rules.bio_base_pm), f64::from(rules.bio_lobe_pm));
    Shape {
        radius: base_pm + lobe_pm * lobe,
        peak: base_pm + lobe_pm,
    }
}

fn pla_shape(theta_mdeg: i32, rules: &OutlineRules) -> Shape {
    let (half_x_um, half_y_um) = (
        f64::from(rules.pla_half_x_um),
        f64::from(rules.pla_half_y_um),
    );
    let angle = rad(theta_mdeg);
    let (along_x, along_y) = (half_y_um * libm::cos(angle), half_x_um * libm::sin(angle));
    Shape {
        radius: half_x_um * half_y_um / libm::sqrt(along_x * along_x + along_y * along_y),
        peak: half_x_um.max(half_y_um),
    }
}

/// The centres of the grid squares: the lattice points within `com_reach_um` of the origin.
fn com_centres(rules: &OutlineRules) -> BTreeSet<Point> {
    let reach_um = i64::from(rules.com_reach_um);
    let cell_um = rules.com_cell_um;
    let span = rules.com_reach_um / cell_um;
    (-span..=span)
        .flat_map(|column| (-span..=span).map(move |row| (column * cell_um, row * cell_um)))
        .filter(|&(x, y)| norm_squared(x, y) <= reach_um * reach_um)
        .collect()
}

fn com_shape(theta_mdeg: i32, rules: &OutlineRules) -> Shape {
    let half_um = rules.com_cell_um / 2;
    let centres = com_centres(rules);
    let angle = rad(theta_mdeg);
    let direction = (libm::cos(angle), libm::sin(angle));
    let farthest_exit = centres
        .iter()
        .filter_map(|&centre| square_exit(centre, half_um, direction))
        .fold(0.0, f64::max);
    let farthest_corner = centres
        .iter()
        .map(|&(x, y)| norm_squared(x.abs() + half_um, y.abs() + half_um))
        .max()
        .unwrap_or(0);
    Shape {
        radius: farthest_exit,
        peak: libm::sqrt(farthest_corner as f64),
    }
}

/// Where the ray from the origin along `direction` leaves the square, if it crosses it.
fn square_exit(centre: Point, half_um: i32, direction: (f64, f64)) -> Option<f64> {
    let (x_enter, x_exit) = slab(centre.0 - half_um, centre.0 + half_um, direction.0)?;
    let (y_enter, y_exit) = slab(centre.1 - half_um, centre.1 + half_um, direction.1)?;
    let (enter, exit) = (x_enter.max(y_enter), x_exit.min(y_exit));
    if exit > enter && exit > 0.0 {
        Some(exit)
    } else {
        None
    }
}

/// The ray parameters between which one coordinate lies in `[low_um, high_um]`, if it ever does.
fn slab(low_um: i32, high_um: i32, direction: f64) -> Option<(f64, f64)> {
    if direction == 0.0 {
        let straddles_the_ray = (low_um..=high_um).contains(&0);
        return straddles_the_ray.then_some((f64::NEG_INFINITY, f64::INFINITY));
    }
    let (at_low, at_high) = (
        f64::from(low_um) / direction,
        f64::from(high_um) / direction,
    );
    Some((at_low.min(at_high), at_low.max(at_high)))
}

/// How deep the kind's edge cuts into the outline at `theta_mdeg`, where the outline is
/// `rho_um` from the centre (ADD L608; M19 D2).
pub fn edge_cut_um(kind: TallyKind, theta_mdeg: i32, rho_um: i32, rules: &KindEdgeRules) -> i32 {
    match kind {
        TallyKind::Real => 0,
        TallyKind::Relic => scallop_cut_um(theta_mdeg, rules),
        TallyKind::Story if in_front_notch(theta_mdeg, 0, rules) => rules.story_depth_um,
        TallyKind::Story => back_notch_cut_um(theta_mdeg, rho_um, rules),
        TallyKind::Braid => knurl_cut_um(theta_mdeg, rho_um, rules),
    }
}

fn in_front_notch(theta_mdeg: i32, margin_mdeg: i32, rules: &KindEdgeRules) -> bool {
    rules.story_centres_mdeg.iter().any(|&centre| {
        nearest_offset_mdeg(theta_mdeg - centre, FULL_TURN_MDEG).abs()
            <= rules.story_width_mdeg / 2 + margin_mdeg
    })
}

/// Extend each side by one band width along the sample's own arc.
pub(crate) fn in_front_notch_band(theta_mdeg: i32, r_um: i32, rules: &KindEdgeRules) -> bool {
    let margin_mdeg = rounded(f64::from(rules.glow_band_um) / f64::from(r_um) / RAD_PER_MDEG);
    in_front_notch(theta_mdeg, margin_mdeg, rules)
}

/// `depth · (1 − |sin(12θ)|)`: rounded lobes meeting in cusps. The pattern repeats every 180,000
/// mdeg of 12θ, where the sine stays above zero.
fn scallop_cut_um(theta_mdeg: i32, rules: &KindEdgeRules) -> i32 {
    let lobes_per_half_turn = count_of(rules.scallops) / 2;
    let lobe_angle_mdeg = (theta_mdeg * lobes_per_half_turn).rem_euclid(HALF_TURN_MDEG);
    let crest = libm::sin(rad(lobe_angle_mdeg));
    rounded(f64::from(rules.scallop_depth_um) * (1.0 - crest))
}

fn back_notch_cut_um(theta_mdeg: i32, rho_um: i32, rules: &KindEdgeRules) -> i32 {
    let offset_mdeg = nearest_offset_mdeg(theta_mdeg - rules.notch_at_mdeg, FULL_TURN_MDEG);
    v_cut_um(
        offset_mdeg,
        rho_um,
        rules.notch_width_um,
        rules.notch_depth_um,
    )
}

fn knurl_cut_um(theta_mdeg: i32, rho_um: i32, rules: &KindEdgeRules) -> i32 {
    let spacing_mdeg = FULL_TURN_MDEG / count_of(rules.knurl_notches);
    let offset_mdeg = nearest_offset_mdeg(theta_mdeg, spacing_mdeg);
    v_cut_um(
        offset_mdeg,
        rho_um,
        rules.knurl_width_um,
        rules.knurl_depth_um,
    )
}

/// A V: full depth at its centre, none half a width away, the width measured along the arc at
/// `rho_um`.
fn v_cut_um(offset_mdeg: i32, rho_um: i32, width_um: i32, depth_um: i32) -> i32 {
    let arc_um = f64::from(rho_um) * rad(offset_mdeg.abs());
    let half_width_um = f64::from(width_um) / 2.0;
    if arc_um >= half_width_um {
        0
    } else {
        rounded(f64::from(depth_um) * (1.0 - arc_um / half_width_um))
    }
}

/// The Braid's outline: the stem's on the left half (90° to 270°), the graft's on the right,
/// blended over `blend_mdeg` either side of each seam (ADD L683).
pub fn braid_rho_um(stem: Field, graft: Field, theta_mdeg: i32, data: &StepA) -> i32 {
    let theta_mdeg = theta_mdeg.rem_euclid(FULL_TURN_MDEG);
    let stem_um = rho_um(stem, theta_mdeg, &data.outline);
    let graft_um = rho_um(graft, theta_mdeg, &data.outline);
    let graft_pm = graft_share_pm(theta_mdeg, data);
    (stem_um * (PER_MILLE - graft_pm) + graft_um * graft_pm) / PER_MILLE
}

/// The graft's per-mille share of the outline at `theta_mdeg`, 0 on the stem's side of a seam
/// and 1,000 on the graft's.
fn graft_share_pm(theta_mdeg: i32, data: &StepA) -> i32 {
    let back_mdeg = data.placement.back_centre_mdeg;
    let front_mdeg = back_mdeg + HALF_TURN_MDEG;
    let blend_mdeg = data.braid.blend_mdeg;
    let from_back_mdeg = nearest_offset_mdeg(theta_mdeg - back_mdeg, FULL_TURN_MDEG);
    if from_back_mdeg.abs() < QUARTER_TURN_MDEG {
        PER_MILLE - smoothstep_pm(from_back_mdeg, blend_mdeg)
    } else {
        let from_front_mdeg = nearest_offset_mdeg(theta_mdeg - front_mdeg, FULL_TURN_MDEG);
        smoothstep_pm(from_front_mdeg, blend_mdeg)
    }
}

/// `3t² − 2t³` in per-mille, t being the position of `offset_mdeg` across the band from
/// `−half_band_mdeg` (0) to `half_band_mdeg` (1,000), clamped at both ends.
fn smoothstep_pm(offset_mdeg: i32, half_band_mdeg: i32) -> i32 {
    let one = i64::from(PER_MILLE);
    let across = i64::from(offset_mdeg + half_band_mdeg) * one / i64::from(2 * half_band_mdeg);
    let t = across.clamp(0, one);
    (t * t * (3 * one - 2 * t) / (one * one)) as i32
}

/// The angles of the outline's corners, sorted, so that a polar grid can put a sector edge on
/// each (ADD L727). The circle, the rosette and the ellipse have none.
pub fn corner_angles_mdeg(field: Field, rules: &OutlineRules) -> Vec<i32> {
    let corners = match field {
        Field::ENG => eng_corners_mdeg(rules),
        Field::MAT => mat_corners_mdeg(rules),
        Field::COM => com_corners_mdeg(rules),
        Field::PHY | Field::BIO | Field::PLA => BTreeSet::new(),
    };
    corners.into_iter().collect()
}

fn eng_corners_mdeg(rules: &OutlineRules) -> BTreeSet<i32> {
    let long_um = rules.eng_half_width_um;
    let short_um = long_um - rules.eng_chamfer_um;
    [(long_um, short_um), (short_um, long_um)]
        .into_iter()
        .flat_map(quadrant_mirrors)
        .map(|(x, y)| polar_um(x, y).0)
        .collect()
}

fn quadrant_mirrors((x, y): Point) -> [Point; 4] {
    [(x, y), (-x, y), (-x, -y), (x, -y)]
}

fn mat_corners_mdeg(rules: &OutlineRules) -> BTreeSet<i32> {
    let first_corner_mdeg = rules.mat_flat_side_at_mdeg + HEXAGON_STEP_MDEG / 2;
    (0..HEXAGON_SIDES)
        .map(|side| (first_corner_mdeg + side * HEXAGON_STEP_MDEG).rem_euclid(FULL_TURN_MDEG))
        .collect()
}

fn com_corners_mdeg(rules: &OutlineRules) -> BTreeSet<i32> {
    let half_um = rules.com_cell_um / 2;
    let centres = com_centres(rules);
    centres
        .iter()
        .flat_map(|&centre| square_corners(centre, half_um))
        .filter(|&corner| is_outline_vertex(corner, &centres, half_um))
        .map(|(x, y)| polar_um(x, y).0)
        .collect()
}

fn square_corners((x, y): Point, half_um: i32) -> [Point; 4] {
    [
        (x - half_um, y - half_um),
        (x + half_um, y - half_um),
        (x + half_um, y + half_um),
        (x - half_um, y + half_um),
    ]
}

/// A corner of a grid square is a vertex of the union's outline unless the four squares around
/// it are all in, all out, or two neighbouring pairs (a straight edge).
fn is_outline_vertex((x, y): Point, centres: &BTreeSet<Point>, half_um: i32) -> bool {
    let holds = |right: i32, up: i32| centres.contains(&(x + right * half_um, y + up * half_um));
    let (north_east, north_west) = (holds(1, 1), holds(-1, 1));
    let (south_west, south_east) = (holds(-1, -1), holds(1, -1));
    let straight = (north_east == north_west && south_west == south_east)
        || (north_east == south_east && north_west == south_west);
    !straight
}

/// A point, the unit tangent along the line and the unit normal pointing away from the centre,
/// in per-mille.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub origin_um: (i32, i32),
    pub tangent_pm: (i32, i32),
    pub normal_pm: (i32, i32),
}

/// The line `s_pm` of the way out to the outline, a point every 100 mdeg from `from_mdeg` to
/// `to_mdeg` (either direction), ending exactly on `to_mdeg`.
pub fn centre_line(
    rho: &dyn Fn(i32) -> i32,
    s_pm: i32,
    from_mdeg: i32,
    to_mdeg: i32,
) -> Vec<(i32, i32)> {
    sweep_mdeg(from_mdeg, to_mdeg)
        .into_iter()
        .map(|theta_mdeg| unit_um(theta_mdeg, rho(theta_mdeg) * s_pm / PER_MILLE))
        .collect()
}

fn sweep_mdeg(from_mdeg: i32, to_mdeg: i32) -> Vec<i32> {
    let direction = (to_mdeg - from_mdeg).signum();
    let whole_steps = (to_mdeg - from_mdeg).abs() / CENTRE_LINE_STEP_MDEG;
    let mut angles: Vec<i32> = (0..=whole_steps)
        .map(|step| from_mdeg + direction * step * CENTRE_LINE_STEP_MDEG)
        .collect();
    if angles.last() != Some(&to_mdeg) {
        angles.push(to_mdeg);
    }
    angles
}

fn distance_um(from: Point, to: Point) -> f64 {
    let (dx, dy) = (f64::from(to.0 - from.0), f64::from(to.1 - from.1));
    libm::sqrt(dx * dx + dy * dy)
}

fn segment_lengths_um(line: &[Point]) -> impl Iterator<Item = f64> + '_ {
    line.windows(2).map(|pair| distance_um(pair[0], pair[1]))
}

/// The length of the line through its points, rounded once at the end.
pub fn arc_length_um(line: &[(i32, i32)]) -> i32 {
    rounded(segment_lengths_um(line).sum::<f64>())
}

/// The frame at `arc_um` along the line; an arc beyond either end gives that end. The tangent is
/// the chord across a few segments either side, so that rounding the points to whole µm does not
/// tilt it.
pub fn frame_at(line: &[(i32, i32)], arc_um: i32) -> Frame {
    assert!(line.len() >= 2, "a centre line has at least two points");
    let (segment, fraction) = locate(line, arc_um);
    let (from, to) = (line[segment], line[segment + 1]);
    let origin_um = (
        lerp_um(from.0, to.0, fraction),
        lerp_um(from.1, to.1, fraction),
    );
    let tangent_pm = chord_tangent_pm(line, segment);
    Frame {
        origin_um,
        tangent_pm,
        normal_pm: outward_normal_pm(tangent_pm, origin_um),
    }
}

/// The segment holding `arc_um`, and how far along it (0 to 1).
fn locate(line: &[Point], arc_um: i32) -> (usize, f64) {
    let ends: Vec<f64> = segment_lengths_um(line)
        .scan(0.0, |end, length| {
            *end += length;
            Some(*end)
        })
        .collect();
    let arc = f64::from(arc_um);
    let segment = ends.partition_point(|&end| end <= arc).min(ends.len() - 1);
    let start = segment.checked_sub(1).map_or(0.0, |before| ends[before]);
    assert!(
        ends[segment] > start,
        "a centre line has no zero-length segment"
    );
    let fraction = (arc - start) / (ends[segment] - start);
    (segment, fraction.clamp(0.0, 1.0))
}

fn lerp_um(from_um: i32, to_um: i32, fraction: f64) -> i32 {
    rounded(f64::from(from_um) + f64::from(to_um - from_um) * fraction)
}

fn chord_tangent_pm(line: &[Point], segment: usize) -> Point {
    let first = segment.saturating_sub(TANGENT_REACH_SEGMENTS);
    let last = (segment + 1 + TANGENT_REACH_SEGMENTS).min(line.len() - 1);
    let (from, to) = (line[first], line[last]);
    let length_um = distance_um(from, to);
    assert!(length_um > 0.0, "a tangent chord joins two distinct points");
    let along = |delta_um: i32| rounded(f64::from(delta_um) * f64::from(PER_MILLE) / length_um);
    (along(to.0 - from.0), along(to.1 - from.1))
}

/// The tangent turned a quarter, to the side that faces away from the origin.
fn outward_normal_pm((tangent_x, tangent_y): Point, (x_um, y_um): Point) -> Point {
    let left = (-tangent_y, tangent_x);
    if left.0 * x_um + left.1 * y_um >= 0 {
        left
    } else {
        (tangent_y, -tangent_x)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIELDS: [Field; 6] = [
        Field::ENG,
        Field::MAT,
        Field::PHY,
        Field::COM,
        Field::BIO,
        Field::PLA,
    ];

    /// The polar grid of ADD L727: the 100 mdeg steps plus the outline's corner angles. A COM
    /// corner (29,055 mdeg) falls between two steps, so the steps alone peak 13 um short.
    fn peak_um(field: Field, rules: &OutlineRules) -> i32 {
        (0..FULL_TURN_MDEG / CENTRE_LINE_STEP_MDEG)
            .map(|step| step * CENTRE_LINE_STEP_MDEG)
            .chain(corner_angles_mdeg(field, rules))
            .map(|theta| rho_um(field, theta, rules))
            .max()
            .unwrap()
    }

    #[test]
    fn every_outline_peaks_at_25_mm() {
        let rules = &StepA::builtin().outline;
        for field in FIELDS {
            let peak = peak_um(field, rules);
            assert!((peak - 25_000).abs() <= 1, "{field:?} peaks at {peak}");
        }
    }

    #[test]
    fn outline_radii_at_the_axes() {
        let r = &StepA::builtin().outline;
        assert_eq!(rho_um(Field::PLA, 0, r), 16_700);
        assert_eq!(rho_um(Field::PLA, 90_000, r), 25_000);
        assert_eq!(rho_um(Field::PHY, 123_456, r), 25_000);
        assert_eq!(rho_um(Field::MAT, 0, r), 25_000);
        assert_eq!(rho_um(Field::MAT, 270_000, r), 21_651); // the flat front
        assert_eq!(rho_um(Field::ENG, 0, r), 20_801); // 21 mm scaled by 25 / √637
        assert_eq!(rho_um(Field::COM, 0, r), 21_854); // 22.5 mm scaled by 25 / √662.5
        assert_eq!(rho_um(Field::BIO, 270_000, r), 25_000);
        assert_eq!(rho_um(Field::BIO, 90_000, r), 17_000);
    }

    #[test]
    fn the_kind_edges_cut_as_drawn() {
        let e = &StepA::builtin().kind_edge;
        assert_eq!(edge_cut_um(TallyKind::Real, 7_500, 25_000, e), 0);
        assert_eq!(edge_cut_um(TallyKind::Relic, 0, 25_000, e), 1_200); // a scallop cusp
        assert_eq!(edge_cut_um(TallyKind::Relic, 7_500, 25_000, e), 0); // a scallop's crest
        assert_eq!(edge_cut_um(TallyKind::Story, 90_000, 25_000, e), 2_000); // the back notch (D2)
        assert_eq!(edge_cut_um(TallyKind::Braid, 10_000, 25_000, e), 800); // a knurl notch's tip
        assert_eq!(edge_cut_um(TallyKind::Braid, 15_000, 25_000, e), 0); // between notches
    }

    #[test]
    fn story_has_four_square_front_notches_on_an_otherwise_smooth_front() {
        let rules = &StepA::builtin().kind_edge;
        let cut = |angle| edge_cut_um(TallyKind::Story, angle, 25_000, rules);
        for centre in [211_000, 232_500, 307_500, 329_000] {
            assert_eq!(cut(centre), 1_200);
            for side in [-1, 1] {
                assert_eq!(cut(centre + side * 5_000), 1_200);
                assert_eq!(cut(centre + side * 5_001), 0);
            }
        }
        assert_eq!(cut(225_000), 0);
        assert_eq!(cut(270_000), 0);
        for angle in 180_000..=270_000 {
            assert_eq!(cut(angle), cut(540_000 - angle), "{angle} mdeg");
        }
    }

    #[test]
    fn a_braid_outline_is_the_stem_left_and_the_graft_right() {
        let d = StepA::builtin();
        // Right: the graft's ellipse.
        assert_eq!(braid_rho_um(Field::PHY, Field::PLA, 0, &d), 16_700);
        assert_eq!(braid_rho_um(Field::PHY, Field::PLA, 180_000, &d), 25_000);
        // The blend starts all stem.
        let stem_um = rho_um(Field::ENG, 262_000, &d.outline);
        assert_eq!(braid_rho_um(Field::ENG, Field::PHY, 262_000, &d), stem_um);
        // Weight 500: 20,801 + (25,000 − 20,801) / 2.
        assert_eq!(braid_rho_um(Field::ENG, Field::PHY, 270_000, &d), 22_900);
        // The blend ends all graft.
        assert_eq!(braid_rho_um(Field::ENG, Field::PHY, 278_000, &d), 25_000);
    }

    #[test]
    fn the_centre_line_of_the_circle_at_s_0_85_is_its_circumference() {
        let rules = &StepA::builtin().outline;
        let circle = |theta_mdeg| rho_um(Field::PHY, theta_mdeg, rules);
        let line = centre_line(&circle, 850, 0, 360_000);
        let circumference_um = 2.0 * PI * 21_250.0;
        let measured_um = f64::from(arc_length_um(&line));
        assert!((measured_um - circumference_um).abs() < circumference_um / 1_000.0);
    }

    #[test]
    fn polar_and_unit_round_to_whole_units() {
        assert_eq!(polar_um(0, 25_000), (90_000, 25_000));
        assert_eq!(polar_um(-24_950, 24_950), (135_000, 35_285));
        assert_eq!(polar_um(21_250, -150), (359_596, 21_251)); // a negative angle wraps
        assert_eq!(polar_um(0, 0), (0, 0));
        assert_eq!(unit_um(270_000, 21_250), (0, -21_250)); // cos 270° is −1.84e-16 in f64
        assert_eq!(unit_um(212_000, 21_250), (-18_021, -11_261));
    }

    #[test]
    fn libm_results_hold_their_v1_bits() {
        // libm is pinned at =0.2.16 (A14). If an upgrade moves one last bit, this fails before a
        // pinned raster moves. The values were computed with libm 0.2.16 while writing the plan.
        let sin: [(i32, u64); 5] = [
            (1, 0x3ef2_4d15_2115_36db),
            (7_500, 0x3fc0_b515_0f6d_a2d1),
            (45_000, 0x3fe6_a09e_667f_3bcd),
            (137_508, 0x3fe5_9d97_7415_2c6f),
            (262_000, 0xbfef_b046_a930_947a),
        ];
        let cos: [(i32, u64); 5] = [
            (100, 0x3fef_fffc_ce4c_8e64),
            (22_500, 0x3fed_906b_cf32_8d46),
            (90_000, 0xbca7_2cec_e675_d1fd),
            (212_000, 0xbfeb_2335_c2cd_a944),
            (328_000, 0x3feb_2335_c2cd_a944),
        ];
        let tan: [(i32, u64); 4] = [
            (5_000, 0x3fb6_65a8_349d_55e2),
            (35_000, 0x3fe6_6819_a3a0_bf7b),
            (18_000, 0x3fd4_cb7b_fb49_61ae),
            (35_500, 0x3fe6_d34b_fbe2_98c0),
        ];
        let atan2: [((i32, i32), u64); 4] = [
            ((1, 1), 0x3fe9_21fb_5444_2d18),
            ((24_950, -24_950), 0x4002_d97c_7f33_21d2),
            ((-150, 21_250), 0xbf7c_e997_0ae2_4f4a),
            ((-24_950, 50), 0xbff9_19c5_fa2e_4b8b),
        ];
        let sqrt: [(f64, u64); 2] = [
            (637.0, 0x4039_3d25_dbd5_2eb5),
            (662.5, 0x4039_bd34_0ad4_20aa),
        ];
        for (m, bits) in sin {
            assert_eq!(libm::sin(rad(m)).to_bits(), bits, "sin {m}");
        }
        for (m, bits) in cos {
            assert_eq!(libm::cos(rad(m)).to_bits(), bits, "cos {m}");
        }
        for (m, bits) in tan {
            assert_eq!(libm::tan(rad(m)).to_bits(), bits, "tan {m}");
        }
        for ((y, x), bits) in atan2 {
            let angle = libm::atan2(f64::from(y), f64::from(x));
            assert_eq!(angle.to_bits(), bits, "atan2 {y} {x}");
        }
        for (v, bits) in sqrt {
            assert_eq!(libm::sqrt(v).to_bits(), bits, "sqrt {v}");
        }
    }
}
