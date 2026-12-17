//! The height field of a Tally: plinth and steps, seats, tag pips, the maker's mark, the
//! back-tread text and, on a Braid, its two halves, seam, key, parents' glyphs and generation
//! seams (ADD 5.2, 5.3; M19 Tasks 5 and 8).
//!
//! Every length is a whole number of µm and every height a whole number of 10 µm. The floats of
//! `libm` stay inside `outline` and `crown`, which hand back rounded positions and heights; this
//! file holds one float of its own, the Braid's riser lean, rounded as soon as it is made.

use crate::crown::{self, CrownInput, CrownPoint};
use crate::data::{BraidRules, Glyph, Glyphs, KindGlyph, StepA, StepRules};
use crate::glyph::{
    LETTER_GRID, SYMBOL_GRID, SampleGrid, Slot, back_line, centre_offsets_um, corner_frame,
    letter_box_um, stamp_disc, stamp_seat_glyph, stamp_strokes,
};
use crate::outline::{self, Frame};
use crate::raster::{Half, HeightField, Region, settle};
use crate::seed::{Casting, IOTA_COUNT, Owner, cast};
use crate::spec::{BraidSpec, Parent, TallyKind, TallySpec};
use af_cards::use_row::{Area, Field};
use std::collections::BTreeSet;

const PER_MILLE: i32 = 1_000;
const HALF_TURN_MDEG: i32 = 180_000;
const FULL_TURN_MDEG: i32 = 2 * HALF_TURN_MDEG;
const QUARTER_TURN_MDEG: i32 = 90_000;
/// A Braid's own individual parameters (ADD L688): ι0 places the key, ι1 shapes it, ι2 leans the
/// risers back and ι3 scales the depth of both crowns.
const KEY_PLACE_IOTA: usize = 0;
const KEY_SHAPE_IOTA: usize = 1;
const LEAN_IOTA: usize = 2;
const DEPTH_SCALE_IOTA: usize = 3;
/// A key is drawn on 16 by 12 cells, along the seam and across it (`data.rs` checks every
/// drawing against that grid). Laid on the Tally the drawing is turned a quarter counter-clockwise:
/// its x runs along the seam toward the back, its y across the seam toward the left.
const KEY_CELLS_ALONG: i32 = 16;
const KEY_CELLS_ACROSS: i32 = 12;
/// A line along the tread reaches this far either side of the angle it is built round: far
/// enough for six pips on the narrowest outline.
const PIP_ROW_REACH_MDEG: i32 = 30_000;
/// The hue step is the eighth individual parameter (plan D12).
const HUE_STEP: usize = IOTA_COUNT - 1;
/// Only a Braid scales the depth of its relief (Task 8); every other Tally keeps it whole.
const WHOLE_DEPTH_PM: i32 = PER_MILLE;
/// Seen from the front, a glyph stands upright: along the viewer's right, up toward the back.
const UPRIGHT: Frame = Frame {
    origin_um: (0, 0),
    tangent_pm: (PER_MILLE, 0),
    normal_pm: (0, PER_MILLE),
};
/// The floor of a tier 3 crown in units of 10 µm, which the tests of the crown and of the
/// height field both read: 4 mm of tread and three risers of 2 mm.
#[cfg(test)]
pub(crate) const TIER_3_CROWN_FLOOR: i32 = 1_000;

/// What one half of the crown shows of its field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HalfInfo {
    pub field: Field,
    /// False where the primary tag's count did not fit and the smallest form stands instead.
    pub count_shown: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tally {
    pub raster: HeightField,
    pub kind: TallyKind,
    pub halves: Vec<HalfInfo>,
    pub hue_step: u8,
    pub serial: String,
}

/// Where the crown of a tier starts, and so riser `tier` stands: `0.70 − 0.09 (tier − 1)` of the
/// way out to the outline, in per-mille (ADD L662).
pub fn crown_s_pm(tier: u8, steps: &StepRules) -> i32 {
    steps.first_riser_pm - steps.riser_inset_pm * (i32::from(tier) - 1)
}

/// The raster of a Tally: plinth with its crown, items on it, then the opening and closing.
///
/// A Braid's parents are cast for `owner` where the player holds them (ADD L685).
pub fn build_tally(
    spec: &TallySpec,
    casting: &Casting,
    owner: &Owner,
    data: &StepA,
    glyphs: &Glyphs,
) -> Tally {
    let stage = Stage::new(spec, casting, owner, data, glyphs);
    let mut raster = stage.stamped();
    settle(&mut raster, &data.filters, data.size.raster_step_um);
    Tally {
        raster,
        kind: spec.kind,
        halves: stage.halves(),
        hue_step: casting.iota[HUE_STEP],
        serial: casting.serial.clone(),
    }
}

/// One thing stood on the plinth, ready to be stamped onto a raster.
type Stamp<'a> = Box<dyn Fn(&mut HeightField) + 'a>;

/// Everything `build_tally` is given, and what a Braid's parents make of it.
struct Stage<'a> {
    spec: &'a TallySpec,
    casting: &'a Casting,
    data: &'a StepA,
    glyphs: &'a Glyphs,
    crowns: Crowns<'a>,
    /// The share of the relief's depth that stands, per-mille.
    depth_scale_pm: i32,
    /// The radial run over which each riser climbs; 0 for a riser that stands upright.
    riser_run_um: i32,
}

/// The centre line of a stretch of tread, and how far along it the angle it is built round lies.
struct TreadLine {
    points: Vec<(i32, i32)>,
    at_arc_um: i32,
}

/// The card whose crown a stretch of crown shows, as it is cast.
struct CrownSource<'a> {
    spec: &'a TallySpec,
    casting: Casting,
}

impl<'a> CrownSource<'a> {
    /// The crown a parent gives its half of a Braid: its own as `owner` holds it, or its species
    /// with a neutral individual layer where the player holds none (ADD L685). A parent that is
    /// itself a Braid shows its stem's crown (ADD L689).
    fn of_parent(parent: &'a Parent, owner: &Owner, data: &StepA) -> CrownSource<'a> {
        let shown = crown_parent(parent);
        let casting = if shown.held {
            let id = &shown.spec.card_id;
            cast(owner, id, shown.day_known, &BTreeSet::new(), data)
        } else {
            Casting::neutral()
        };
        CrownSource {
            spec: &shown.spec,
            casting,
        }
    }
}

/// The parent whose crown `parent` shows: itself, or for a Braid the one its stem shows.
fn crown_parent(parent: &Parent) -> &Parent {
    match &parent.spec.braid {
        None => parent,
        Some(braid) => crown_parent(&braid.stem),
    }
}

/// The crowns of a Tally: one over the whole top step, or a Braid's two halves.
enum Crowns<'a> {
    Whole(CrownSource<'a>),
    Braid {
        stem: CrownSource<'a>,
        graft: CrownSource<'a>,
    },
}

impl<'a> Crowns<'a> {
    fn of(spec: &'a TallySpec, casting: &Casting, owner: &Owner, data: &StepA) -> Crowns<'a> {
        match &spec.braid {
            None => Crowns::Whole(CrownSource {
                spec,
                casting: casting.clone(),
            }),
            Some(braid) => Crowns::Braid {
                stem: CrownSource::of_parent(&braid.stem, owner, data),
                graft: CrownSource::of_parent(&braid.graft, owner, data),
            },
        }
    }

    /// The half a sample at `x_um` belongs to, and the crown that half shows: the stem's on the
    /// left (x < 0), the graft's on the right.
    fn at(&self, x_um: i32) -> (Half, &CrownSource<'a>) {
        match self {
            Crowns::Whole(source) => (Half::Whole, source),
            Crowns::Braid { stem, .. } if x_um < 0 => (Half::Left, stem),
            Crowns::Braid { graft, .. } => (Half::Right, graft),
        }
    }

    /// Left to right.
    fn sources(&self) -> Vec<&CrownSource<'a>> {
        match self {
            Crowns::Whole(source) => vec![source],
            Crowns::Braid { stem, graft } => vec![stem, graft],
        }
    }
}

/// A Braid scales the depth of both its crowns by 0.80 + 0.025 ι3 of its own casting (ADD L688).
fn depth_scale_pm(spec: &TallySpec, casting: &Casting, data: &StepA) -> i32 {
    let rules = &data.braid;
    match &spec.braid {
        None => WHOLE_DEPTH_PM,
        Some(_) => {
            rules.depth_scale_base_pm
                + rules.depth_scale_per_iota_pm * i32::from(casting.iota[DEPTH_SCALE_IOTA])
        }
    }
}

/// A Braid's risers lean back by 5° ι2 of its own casting: each climbs over a radial run of the
/// riser's height times the tangent of the lean (ADD L688). The one float of this file.
fn riser_run_um(spec: &TallySpec, casting: &Casting, data: &StepA) -> i32 {
    if spec.braid.is_none() {
        return 0;
    }
    let lean_mdeg = data.braid.bevel_per_iota_mdeg * i32::from(casting.iota[LEAN_IOTA]);
    let run_um = libm::tan(outline::rad(lean_mdeg)) * f64::from(data.steps.riser_um);
    libm::round(run_um) as i32
}

impl<'a> Stage<'a> {
    fn new(
        spec: &'a TallySpec,
        casting: &'a Casting,
        owner: &Owner,
        data: &'a StepA,
        glyphs: &'a Glyphs,
    ) -> Stage<'a> {
        Stage {
            spec,
            casting,
            data,
            glyphs,
            crowns: Crowns::of(spec, casting, owner, data),
            depth_scale_pm: depth_scale_pm(spec, casting, data),
            riser_run_um: riser_run_um(spec, casting, data),
        }
    }

    /// The raster before the filters: the plinth with everything stood on it.
    fn stamped(&self) -> HeightField {
        let mut raster = self.plinth();
        for stamp in self.items() {
            stamp(&mut raster);
        }
        raster
    }

    /// What each half of the crown shows, left to right.
    fn halves(&self) -> Vec<HalfInfo> {
        let half_of = |source: &CrownSource<'a>| HalfInfo {
            field: source.spec.field,
            count_shown: crown::count_shown(&self.crown_input(source), self.data),
        };
        self.crowns.sources().into_iter().map(half_of).collect()
    }

    /// ρ(θ): the field's outline, or the Braid's blend of its two parents'.
    fn rho_um(&self, theta_mdeg: i32) -> i32 {
        match &self.spec.braid {
            None => outline::rho_um(self.spec.field, theta_mdeg, &self.data.outline),
            Some(braid) => outline::braid_rho_um(
                braid.stem.spec.field,
                braid.graft.spec.field,
                theta_mdeg,
                self.data,
            ),
        }
    }

    /// Where the kind's edge cuts the outline at `theta_mdeg`, measured from the centre.
    fn edge_um(&self, theta_mdeg: i32, rho_um: i32) -> i32 {
        let cut_um = outline::edge_cut_um(self.spec.kind, theta_mdeg, rho_um, &self.data.kind_edge);
        rho_um - cut_um
    }

    /// What the crown of `source` is made from here: the source's field, tag and casting, but this
    /// Tally's tier, which sets the crown's size and the counts it can show.
    fn crown_input<'s>(&self, source: &'s CrownSource<'a>) -> CrownInput<'s> {
        CrownInput {
            tier: self.spec.tier,
            ..CrownInput::of(source.spec, &source.casting)
        }
    }

    // The plinth: tread, risers and the crown on the top step (steps 1 to 3 of the plan).

    fn plinth(&self) -> HeightField {
        let px = self.data.size.raster_px;
        let mut raster = HeightField::new(px, px);
        let grid = SampleGrid::of(&raster, self.data.size.raster_step_um);
        for row in 0..px {
            for col in 0..px {
                if let Some((z, region)) = self.plinth_at(grid.centre_um(col, row)) {
                    let at = raster.index(col, row);
                    raster.z[at] = z;
                    raster.region[at] = region;
                }
            }
        }
        raster
    }

    /// The height and region of the plinth at a point, or `None` beyond the cut outline.
    fn plinth_at(&self, (x_um, y_um): (i32, i32)) -> Option<(i32, Region)> {
        let (theta_mdeg, r_um) = outline::polar_um(x_um, y_um);
        if r_um > self.data.outline.max_radius_um {
            return None;
        }
        let rho_um = self.rho_um(theta_mdeg);
        let edge_um = self.edge_um(theta_mdeg, rho_um);
        (r_um <= edge_um)
            .then(|| self.plinth_level((x_um, y_um), (theta_mdeg, r_um), rho_um, edge_um))
    }

    /// The height and region at the point `at_um`, `r_um` from the centre where the outline is
    /// `rho_um` out and the kind's edge `edge_um`.
    fn plinth_level(
        &self,
        at_um: (i32, i32),
        (theta_mdeg, r_um): (i32, i32),
        rho_um: i32,
        edge_um: i32,
    ) -> (i32, Region) {
        let steps = &self.data.steps;
        let mut risers = 1..=self.spec.tier;
        let climbed = |riser: u8| self.climbed_pm(riser, r_um, rho_um);
        let risers_um: i32 = risers
            .clone()
            .map(|riser| steps.riser_um * climbed(riser) / PER_MILLE)
            .sum();
        let floor = z_units(steps.tread_z_um + risers_um, self.data);
        if climbed(self.spec.tier) == PER_MILLE {
            let (half, relief) = self.crown_relief(at_um, rho_um);
            let region = Region::Crown {
                half,
                high: relief.high,
            };
            return (floor + relief.height_10um, region);
        }
        let region = if risers.any(|riser| climbed(riser) > 0) {
            Region::Step
        } else if self.glows_at(theta_mdeg, r_um, rho_um, edge_um) {
            Region::EdgeGlow
        } else {
            Region::Tread
        };
        (floor, region)
    }

    /// The half of the crown holding `at_um` and what that half stands above its floor there,
    /// where the outline is `rho_um` out.
    fn crown_relief(&self, at_um: (i32, i32), rho_um: i32) -> (Half, crown::Relief) {
        let (half, source) = self.crowns.at(at_um.0);
        let input = self.crown_input(source);
        let crown_radius_um = rho_um * crown_s_pm(self.spec.tier, &self.data.steps) / PER_MILLE;
        let point = CrownPoint::new(at_um.0, at_um.1, crown_radius_um, &input, self.data);
        let relief = crown::relief(&input, &point, self.depth_scale_pm, self.data);
        (half, relief)
    }

    /// How much of riser `riser` a point `r_um` from the centre has climbed, in per-mille. The
    /// riser's foot lies `crown_s_pm(riser)` of the way out to the outline, `rho_um`; the riser
    /// climbs over `riser_run_um` inward from there, all at once when it has no run.
    fn climbed_pm(&self, riser: u8, r_um: i32, rho_um: i32) -> i32 {
        let foot = i64::from(crown_s_pm(riser, &self.data.steps)) * i64::from(rho_um);
        let inside = foot - i64::from(r_um) * i64::from(PER_MILLE);
        // Both are in µm per-mille; a run of 0 becomes 1, which reads any point inside as climbed.
        let run = (i64::from(self.riser_run_um) * i64::from(PER_MILLE)).max(1);
        (inside * i64::from(PER_MILLE) / run).clamp(0, i64::from(PER_MILLE)) as i32
    }

    /// The EdgeGlow band glows blue on Relic and carries black paint on Story.
    fn glows_at(&self, theta_mdeg: i32, r_um: i32, rho_um: i32, edge_um: i32) -> bool {
        let rules = &self.data.kind_edge;
        let reach_um = r_um + rules.glow_band_um;
        match self.spec.kind {
            TallyKind::Real | TallyKind::Braid => false,
            TallyKind::Relic => reach_um >= edge_um,
            TallyKind::Story => {
                reach_um >= edge_um
                    || (reach_um >= rho_um - rules.story_depth_um
                        && outline::in_front_notch_band(theta_mdeg, r_um, rules))
            }
        }
    }

    // The items on the plinth (steps 4 to 7 of the plan).

    fn items(&self) -> Vec<Stamp<'a>> {
        let groups = [
            self.seat_items(),
            self.pip_items(),
            self.bead_items(),
            vec![self.back_line_item()],
            self.braid_items(),
        ];
        groups.into_iter().flatten().collect()
    }

    /// The point `s_pm` of the way out along the ray at `theta_mdeg`.
    fn point_on_ray(&self, theta_mdeg: i32, s_pm: i32) -> (i32, i32) {
        outline::unit_um(theta_mdeg, self.rho_um(theta_mdeg) * s_pm / PER_MILLE)
    }

    /// The tread's centre line from `reach_mdeg` before `at_mdeg` to `reach_mdeg` after it,
    /// turning clockwise: left to right across the back.
    fn tread_line(&self, at_mdeg: i32, reach_mdeg: i32) -> TreadLine {
        let rho = |theta_mdeg| self.rho_um(theta_mdeg);
        let s_pm = self.data.steps.tread_centre_pm;
        let to_at = outline::centre_line(&rho, s_pm, at_mdeg + reach_mdeg, at_mdeg);
        TreadLine {
            at_arc_um: outline::arc_length_um(&to_at),
            points: outline::centre_line(&rho, s_pm, at_mdeg + reach_mdeg, at_mdeg - reach_mdeg),
        }
    }

    /// On the rosette, centre the seats on the three front peaks and the
    /// six-pip rows in the intervening valleys. Braids have a blended outline.
    fn front_angles(&self) -> ([i32; 3], [i32; 2]) {
        let placement = &self.data.placement;
        let outline = &self.data.outline;
        if self.spec.field == Field::BIO
            && self.spec.braid.is_none()
            && (1..=FULL_TURN_MDEG as u32).contains(&outline.bio_lobes)
        {
            let front = outline.bio_lobe_at_mdeg;
            let period = FULL_TURN_MDEG / outline.bio_lobes as i32;
            return (
                [front - period, front, front + period],
                [front - period / 2, front + period / 2],
            );
        }
        (
            placement.seats_mdeg,
            [placement.primary_tag_mdeg, placement.second_tag_mdeg],
        )
    }

    fn seat_items(&self) -> Vec<Stamp<'a>> {
        let Some(areas) = self.spec.areas else {
            return Vec::new();
        };
        let centre_pm = self.data.steps.tread_centre_pm;
        let (seats, _) = self.front_angles();
        seats
            .into_iter()
            .zip(areas)
            .map(|(theta_mdeg, area)| {
                let centre_um = self.point_on_ray(theta_mdeg, centre_pm);
                self.seat_item(centre_um, area)
            })
            .collect()
    }

    fn seat_item(&self, centre_um: (i32, i32), area: Area) -> Stamp<'a> {
        let (data, glyphs) = (self.data, self.glyphs);
        Box::new(move |raster| stamp_seat(raster, centre_um, area, data, glyphs))
    }

    fn pip_items(&self) -> Vec<Stamp<'a>> {
        let (_, [primary, second]) = self.front_angles();
        let tags = [
            (primary, Some(self.primary_tag_k())),
            (second, self.spec.second_k),
        ];
        tags.into_iter()
            .filter_map(|(theta_mdeg, k)| k.map(|k| self.pip_row(theta_mdeg, k)))
            .flatten()
            .collect()
    }

    /// The count of the tag shown on the left: the card's primary tag, or a Braid's, its stem's
    /// (ADD L690).
    fn primary_tag_k(&self) -> u8 {
        match &self.spec.braid {
            None => self.spec.primary_k,
            Some(braid) => braid.stem.spec.primary_k,
        }
    }

    /// `k` pips along the centre line, centred on `theta_mdeg` (plan D5).
    fn pip_row(&self, theta_mdeg: i32, k: u8) -> Vec<Stamp<'a>> {
        let line = self.tread_line(theta_mdeg, PIP_ROW_REACH_MDEG);
        let pitch_um = self.data.pips.pitch_um;
        let last = i32::from(k) - 1;
        (0..=last)
            .map(|index| {
                let offset_um = pitch_um * (2 * index - last) / 2;
                let frame = outline::frame_at(&line.points, line.at_arc_um + offset_um);
                self.pip_item(frame.origin_um)
            })
            .collect()
    }

    fn pip_item(&self, centre_um: (i32, i32)) -> Stamp<'a> {
        let data = self.data;
        Box::new(move |raster| {
            let pips = &data.pips;
            let raise = z_units(pips.raise_um, data);
            let step_um = data.size.raster_step_um;
            let region = Region::Tread;
            stamp_disc(
                raster,
                centre_um,
                pips.diameter_um,
                raise,
                false,
                region,
                step_um,
            );
        })
    }

    /// Keep each bit in order, drawing mirrored pairs towards the broad parts of
    /// the outline. The full bead disc needs more room than the centre alone.
    fn bead_angle_mdeg(&self, place: u32) -> i32 {
        let mark = &self.data.mark;
        let angle = mark.first_mdeg + mark.spacing_mdeg * place as i32;
        let field = match &self.spec.braid {
            None => self.spec.field,
            Some(braid) if (QUARTER_TURN_MDEG..3 * QUARTER_TURN_MDEG).contains(&angle) => {
                braid.stem.spec.field
            }
            Some(braid) => braid.graft.spec.field,
        };
        let outline = &self.data.outline;
        let (peak, period, limit) = match field {
            Field::BIO if (1..=FULL_TURN_MDEG as u32).contains(&outline.bio_lobes) => {
                let period = FULL_TURN_MDEG / outline.bio_lobes as i32;
                // Use the central quarter of each lobe, on either side of its peak.
                (outline.bio_lobe_at_mdeg, period, period / 8)
            }
            Field::PLA => (QUARTER_TURN_MDEG, HALF_TURN_MDEG, mark.spacing_mdeg),
            _ => return angle,
        };
        let offset = (angle - peak + period / 2).rem_euclid(period) - period / 2;
        (angle - offset + offset.clamp(-limit, limit)).rem_euclid(FULL_TURN_MDEG)
    }

    /// A bead at each set bit of the maker's mark (plan D6).
    fn bead_items(&self) -> Vec<Stamp<'a>> {
        let mark = &self.data.mark;
        let is_set = |place: &u32| (u32::from(self.casting.mark) >> place) & 1 == 1;
        (0..mark.places)
            .filter(is_set)
            .map(|place| {
                let theta_mdeg = self.bead_angle_mdeg(place);
                self.bead_item(self.point_on_ray(theta_mdeg, mark.on_tread_pm))
            })
            .collect()
    }

    fn bead_item(&self, centre_um: (i32, i32)) -> Stamp<'a> {
        let data = self.data;
        Box::new(move |raster| {
            let mark = &data.mark;
            let raise = z_units(mark.bead_raise_um, data);
            let step_um = data.size.raster_step_um;
            // The bead is part of the plinth, so it takes the plinth's colour even on the
            // crown's edge of a tier-1 Tally.
            let region = Region::Step;
            stamp_disc(
                raster,
                centre_um,
                mark.bead_um,
                raise,
                true,
                region,
                step_um,
            );
        })
    }

    /// The kind word, the kind glyph and the serial along the back half of the centre line.
    fn back_line_item(&self) -> Stamp<'a> {
        let placed = self.placed_slots();
        let (data, glyphs) = (self.data, self.glyphs);
        let bio = self.spec.braid.is_none() && self.spec.field == Field::BIO;
        Box::new(move |raster| {
            for (slot, frame) in &placed {
                // At these frames a 3.10 mm H and a 3.26 mm Pylon cross
                // the tread boundary. Keep the 0.9 mm stroke unchanged.
                let height_um = match (bio, slot) {
                    (true, Slot::Letter(_)) => 3_050,
                    (true, Slot::Kind(_)) => 3_250,
                    _ => data.text.letter_um,
                };
                stamp_slot(raster, slot, frame, height_um, data, glyphs);
            }
        })
    }

    /// Each slot of the back line with the frame at its centre.
    fn placed_slots(&self) -> Vec<(Slot, Frame)> {
        let line = self.tread_line(self.data.placement.back_centre_mdeg, QUARTER_TURN_MDEG);
        let length_um = outline::arc_length_um(&line.points);
        let text = &self.data.text;
        let kind = kind_glyph_of(self.spec.kind);
        let (slots, advance_um) = back_line(&self.casting.serial, kind, length_um, text);
        if self.spec.braid.is_none() && self.casting.serial.len() <= 8 {
            match self.spec.field {
                Field::BIO => return BIO_BACK.place(slots),
                Field::COM => return COM_BACK.place(slots),
                _ => {}
            }
        }
        let offsets = centre_offsets_um(&slots, advance_um, text);
        slots
            .into_iter()
            .zip(offsets)
            .map(|(slot, offset_um)| {
                (
                    slot,
                    outline::frame_at(&line.points, line.at_arc_um + offset_um),
                )
            })
            .collect()
    }

    // What only a Braid has (Task 8): the parents' glyphs, the generation seams, the seam and the
    // key. The seam and the key go on last, after both crowns and everything on the tread.

    fn braid_items(&self) -> Vec<Stamp<'a>> {
        let Some(braid) = &self.spec.braid else {
            return Vec::new();
        };
        let mut items = self.parent_glyph_items(braid);
        items.extend(self.generation_seam_items(braid));
        items.push(self.seam_item());
        items.push(self.key_item());
        items
    }

    /// Each parent's kind glyph, engraved on the tread: the stem's on the left, the graft's on
    /// the right (ADD L610, L690).
    fn parent_glyph_items(&self, braid: &BraidSpec) -> Vec<Stamp<'a>> {
        let angles = self.data.placement.parent_glyphs_mdeg;
        let parents = [&braid.stem, &braid.graft];
        let centre_pm = self.data.steps.tread_centre_pm;
        angles
            .into_iter()
            .zip(parents)
            .map(|(theta_mdeg, parent)| {
                let centre_um = self.point_on_ray(theta_mdeg, centre_pm);
                self.parent_glyph_item(centre_um, kind_glyph_of(parent.spec.kind))
            })
            .collect()
    }

    fn parent_glyph_item(&self, centre_um: (i32, i32), kind: KindGlyph) -> Stamp<'a> {
        let (data, glyphs) = (self.data, self.glyphs);
        Box::new(move |raster| {
            let size_um = data.text.parent_glyph_um;
            let upright = Frame {
                origin_um: centre_um,
                ..UPRIGHT
            };
            let glyph = &glyphs.kinds[&kind];
            engrave(
                raster,
                glyph,
                SYMBOL_GRID,
                (size_um, size_um),
                &upright,
                data,
            );
        })
    }

    /// One groove per generation of each parent, in from the edge of the parent's half, so that
    /// a player can count the seams to see the chain (ADD L689; plan D11).
    fn generation_seam_items(&self, braid: &BraidSpec) -> Vec<Stamp<'a>> {
        let back_mdeg = self.data.placement.back_centre_mdeg;
        let halves = [
            (&braid.stem, back_mdeg + QUARTER_TURN_MDEG),
            (&braid.graft, back_mdeg - QUARTER_TURN_MDEG),
        ];
        halves
            .into_iter()
            .flat_map(|(parent, middle_mdeg)| {
                self.generation_seams(middle_mdeg, parent.spec.generation())
            })
            .collect()
    }

    /// `count` grooves, one spacing apart and centred on `middle_mdeg`, each from the first riser
    /// out to the outline.
    fn generation_seams(&self, middle_mdeg: i32, count: u8) -> Vec<Stamp<'a>> {
        let spacing_mdeg = self.data.braid.gen_seam_spacing_mdeg;
        let first_riser_pm = self.data.steps.first_riser_pm;
        let last = i32::from(count) - 1;
        (0..=last)
            .map(|index| {
                let theta_mdeg = middle_mdeg + spacing_mdeg * (2 * index - last) / 2;
                let at_first_riser = self.point_on_ray(theta_mdeg, first_riser_pm);
                let at_outline = self.point_on_ray(theta_mdeg, PER_MILLE);
                self.groove_item(at_first_riser, at_outline)
            })
            .collect()
    }

    /// The seam: from the first riser at the front, through the steps and the crown, out to the
    /// back edge (ADD L687). It stops at the front riser, so the seats on the front tread are
    /// whole.
    fn seam_item(&self) -> Stamp<'a> {
        let back_mdeg = self.data.placement.back_centre_mdeg;
        let front_mdeg = back_mdeg + HALF_TURN_MDEG;
        let at_first_riser = self.point_on_ray(front_mdeg, self.data.steps.first_riser_pm);
        let at_back_edge = self.point_on_ray(back_mdeg, PER_MILLE);
        self.groove_item(at_first_riser, at_back_edge)
    }

    fn groove_item(&self, from_um: (i32, i32), to_um: (i32, i32)) -> Stamp<'a> {
        let data = self.data;
        Box::new(move |raster| stamp_groove(raster, (from_um, to_um), data))
    }

    fn key_item(&self) -> Stamp<'a> {
        let outline_um = self.key_outline_um();
        let data = self.data;
        Box::new(move |raster| stamp_key(raster, &outline_um, data))
    }

    /// The key as laid on the Tally: shape ι1 of the eight, at place ι0 along the seam (ADD L688).
    fn key_outline_um(&self) -> Vec<(i32, i32)> {
        let shape = &self.glyphs.keys[usize::from(self.casting.iota[KEY_SHAPE_IOTA])];
        let centre_um = (0, self.key_centre_y_um());
        let on_tally = |&corner| key_corner_um(centre_um, corner, &self.data.braid);
        shape.points.iter().map(on_tally).collect()
    }

    /// The middle of place ι0 of the key's places, which divide the crown's front-to-back extent
    /// on x = 0 evenly and are counted from the front: (ι0 + ½)/8 of the way back (plan D11).
    fn key_centre_y_um(&self) -> i32 {
        let back_mdeg = self.data.placement.back_centre_mdeg;
        let crown_pm = crown_s_pm(self.spec.tier, &self.data.steps);
        let reach_um = |theta_mdeg: i32| self.rho_um(theta_mdeg) * crown_pm / PER_MILLE;
        let front_um = -reach_um(back_mdeg + HALF_TURN_MDEG);
        let back_um = reach_um(back_mdeg);
        let places = self.data.braid.key_places as i32;
        let place = i32::from(self.casting.iota[KEY_PLACE_IOTA]);
        front_um + (back_um - front_um) * (2 * place + 1) / (2 * places)
    }
}

/// A corner of a key drawing, `(along, across)` cells from the drawing's origin, as a point on
/// the Tally with the drawing's centre on `centre_um`.
fn key_corner_um(
    centre_um: (i32, i32),
    (along, across): (u8, u8),
    rules: &BraidRules,
) -> (i32, i32) {
    let cell_along_um = rules.key_along_um / KEY_CELLS_ALONG;
    let cell_across_um = rules.key_across_um / KEY_CELLS_ACROSS;
    let along_um = (i32::from(along) - KEY_CELLS_ALONG / 2) * cell_along_um;
    let across_um = (i32::from(across) - KEY_CELLS_ACROSS / 2) * cell_across_um;
    (centre_um.0 - across_um, centre_um.1 + along_um)
}

/// The samples of the field, other than those outside the Tally, whose centres `covers` selects.
fn samples_covered(
    field: &HeightField,
    step_um: i32,
    covers: impl Fn((i32, i32)) -> bool,
) -> Vec<usize> {
    let grid = SampleGrid::of(field, step_um);
    let width = field.width as usize;
    let centre_um = |at: usize| grid.centre_um((at % width) as u32, (at / width) as u32);
    let on_the_tally = |&at: &usize| field.region[at] != Region::Outside;
    (0..field.z.len())
        .filter(on_the_tally)
        .filter(|&at| covers(centre_um(at)))
        .collect()
}

/// Cuts the seam's groove: every sample within half a groove width of the segment `ends`, and
/// between its ends, goes down by the seam's depth (ADD L687).
fn stamp_groove(field: &mut HeightField, ends: ((i32, i32), (i32, i32)), data: &StepA) {
    let rules = &data.braid;
    let in_the_groove = |centre_um| within_strip(centre_um, ends, rules.seam_width_um);
    let depth = z_units(rules.seam_depth_um, data);
    for at in samples_covered(field, data.size.raster_step_um, in_the_groove) {
        field.z[at] -= depth;
        field.region[at] = Region::Seam;
    }
}

/// Whether `point` lies between the ends of the segment and no farther than half of `width_um`
/// from it, the ends being flat. Exact in whole µm.
fn within_strip(point: (i32, i32), (from, to): ((i32, i32), (i32, i32)), width_um: i32) -> bool {
    let along = (i64::from(to.0 - from.0), i64::from(to.1 - from.1));
    let reach = (i64::from(point.0 - from.0), i64::from(point.1 - from.1));
    let length2 = along.0 * along.0 + along.1 * along.1;
    let projection = reach.0 * along.0 + reach.1 * along.1;
    let across = reach.0 * along.1 - reach.1 * along.0;
    let between_the_ends = (0..=length2).contains(&projection);
    let width2 = i64::from(width_um).pow(2);
    between_the_ends && 4 * across * across <= width2 * length2
}

/// Raises the key: every sample inside `outline_um` is set to its top, which stands the key's
/// height above the highest crown sample under it (ADD L688). The seam has been cut first, so
/// the crown under the key is what stands beside the groove.
fn stamp_key(field: &mut HeightField, outline_um: &[(i32, i32)], data: &StepA) {
    let under = samples_covered(field, data.size.raster_step_um, |centre_um| {
        inside_polygon(centre_um, outline_um)
    });
    let is_crown = |&at: &usize| matches!(field.region[at], Region::Crown { .. });
    let crown_heights = under.iter().copied().filter(is_crown).map(|at| field.z[at]);
    let highest = crown_heights
        .max()
        .expect("the key sits on the crown's centre line, wider than the seam");
    let top = highest + z_units(data.braid.key_raise_um, data);
    for at in under {
        field.z[at] = top;
        field.region[at] = Region::Key;
    }
}

/// Whether `point` lies inside the polygon, by the even-odd rule, in exact whole µm.
fn inside_polygon(point: (i32, i32), polygon: &[(i32, i32)]) -> bool {
    let (px, py) = (i64::from(point.0), i64::from(point.1));
    let next_corners = polygon.iter().cycle().skip(1);
    let edges = polygon.iter().zip(next_corners);
    let mut inside = false;
    for (&(ax, ay), &(bx, by)) in edges {
        let (ax, ay) = (i64::from(ax), i64::from(ay));
        let (bx, by) = (i64::from(bx), i64::from(by));
        let straddles_the_row = (ay > py) != (by > py);
        // Whether px lies left of where the edge crosses the row, compared without dividing.
        let rise = by - ay;
        let (left, right) = ((px - ax) * rise, (py - ay) * (bx - ax));
        let is_left_of_crossing = if rise > 0 { left < right } else { left > right };
        if straddles_the_row && is_left_of_crossing {
            inside = !inside;
        }
    }
    inside
}

/// Heights in the field's unit: whole multiples of the rounding step (10 µm).
fn z_units(length_um: i32, data: &StepA) -> i32 {
    length_um / data.filters.round_to_um
}

/// ADD L622 to L627: Real shows the open book, Relic and Story the Pylon, a Braid its own glyph.
fn kind_glyph_of(kind: TallyKind) -> KindGlyph {
    match kind {
        TallyKind::Real => KindGlyph::Book,
        TallyKind::Relic | TallyKind::Story => KindGlyph::Pylon,
        TallyKind::Braid => KindGlyph::Braid,
    }
}

/// A seat: the recess, then its area glyph standing at tread height inside it (plan D7). An
/// area with no drawing leaves the bare recess.
fn stamp_seat(
    raster: &mut HeightField,
    centre_um: (i32, i32),
    area: Area,
    data: &StepA,
    glyphs: &Glyphs,
) {
    let seats = &data.seats;
    let recess = z_units(seats.recess_um, data);
    let step_um = data.size.raster_step_um;
    stamp_disc(
        raster,
        centre_um,
        seats.diameter_um,
        -recess,
        false,
        Region::Seat,
        step_um,
    );
    if let Some(glyph) = glyphs.areas.get(&area) {
        let box_um = (seats.glyph_box_um, seats.glyph_box_um);
        let upright = Frame {
            origin_um: centre_um,
            ..UPRIGHT
        };
        let frame = corner_frame(&upright, box_um);
        stamp_seat_glyph(raster, glyph, &frame, seats, recess, step_um);
    }
}

/// V1 back-tread centres (x, y in µm) and clockwise reading tangent (degrees
/// counter-clockwise from +x). The kind sits left of the Story notch. The
/// serial uses the first eight stations going right, the word the last seven
/// mirrored to the left, starting with its last letter nearest the kind.
type BackStation = (i32, i32, i32);

struct BackFit {
    kind: BackStation,
    stations: &'static [BackStation],
}

// Keep the full stroke caps clear of the rosette valleys and all eight beads.
// The extra station lets FICTION reach the next lobe without crowding the Pylon.
const BIO_BACK: BackFit = BackFit {
    kind: (-3_450, 15_750, -25),
    stations: &[
        (3_450, 15_650, 25),
        (6_650, 16_850, 0),
        (9_450, 17_750, 0),
        (12_950, 17_450, -35),
        (14_050, 14_050, -75),
        (14_000, 10_950, -85),
        (13_750, 7_150, -90),
        (13_450, 4_350, -90),
        (16_750, 850, -45),
    ],
};

// Follow the flats and bridge the stair corner on its diagonal.
const COM_BACK: BackFit = BackFit {
    kind: (-2_200, 17_900, 0),
    stations: &[
        (3_000, 18_000, 0),
        (6_400, 18_000, 0),
        (9_800, 18_000, 0),
        (14_000, 14_000, -45),
        (17_800, 9_910, -90),
        (18_000, 6_610, -90),
        (18_000, 3_310, -90),
        (18_000, 0, -90),
    ],
};

impl BackFit {
    fn place(&self, slots: Vec<Slot>) -> Vec<(Slot, Frame)> {
        let kind = slots
            .iter()
            .position(|s| matches!(s, Slot::Kind(_)))
            .expect("back_line includes the kind glyph");
        let word = &self.stations[self.stations.len() - "FICTION".len()..];
        slots
            .into_iter()
            .enumerate()
            .filter_map(|(i, slot)| {
                // One space on either side of the kind, already in the spacing.
                let (x, y, angle) = match slot {
                    Slot::Space => return None,
                    Slot::Kind(_) => self.kind,
                    Slot::Letter(_) if i < kind => {
                        let (x, y, angle) = word[kind - i - 2];
                        (-x, y, -angle)
                    }
                    Slot::Letter(_) => self.stations[i - kind - 2],
                };
                let (tx, ty) = outline::unit_um(angle * 1_000, PER_MILLE);
                let frame = Frame {
                    origin_um: (x, y),
                    tangent_pm: (tx, ty),
                    normal_pm: (-ty, tx),
                };
                Some((slot, frame))
            })
            .collect()
    }
}

/// One slot of the back line, engraved on the tread (plan D8).
fn stamp_slot(
    raster: &mut HeightField,
    slot: &Slot,
    frame: &Frame,
    height_um: i32,
    data: &StepA,
    glyphs: &Glyphs,
) {
    let (glyph, grid, box_um) = match slot {
        Slot::Space => return,
        Slot::Letter(letter) => {
            let glyph = glyphs.letters.get(letter);
            let drawn = glyph.expect("every symbol of the serial alphabet is a drawn letter");
            (drawn, LETTER_GRID, letter_box_um(height_um))
        }
        Slot::Kind(kind) => (&glyphs.kinds[kind], SYMBOL_GRID, (height_um, height_um)),
    };
    engrave(raster, glyph, grid, box_um, frame, data);
}

/// A glyph engraved in the tread, centred on the frame's origin (plan D8).
fn engrave(
    raster: &mut HeightField,
    glyph: &Glyph,
    grid: (u8, u8),
    box_um: (i32, i32),
    frame: &Frame,
    data: &StepA,
) {
    let text = &data.text;
    let depth = -z_units(text.engrave_um, data);
    let step_um = data.size.raster_step_um;
    let frame = corner_frame(frame, box_um);
    let (stroke_um, region) = (text.stroke_um, Region::Inlay);
    stamp_strokes(
        raster, glyph, grid, &frame, box_um, stroke_um, depth, region, step_um,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seed::ProfileKey;
    use crate::testkit::{cast_for, index_at_um, owner};

    const FIELDS: [Field; 6] = [
        Field::ENG,
        Field::MAT,
        Field::PHY,
        Field::COM,
        Field::BIO,
        Field::PLA,
    ];
    const STEP_UM: i32 = 100;
    const TREAD: i32 = 400;
    /// The top of the first riser: the tread plus 2.0 mm.
    const FIRST_STEP: i32 = 600;
    /// ρ of the circle, whose points sit at plain multiples of 25 mm.
    const CIRCLE_UM: i32 = 25_000;

    fn plain(field: Field, tier: u8, kind: TallyKind) -> TallySpec {
        let name = format!("{field:?}").to_lowercase();
        TallySpec {
            card_id: format!("test:{name}-{tier}"),
            kind,
            field,
            tier,
            primary_k: 3,
            second_k: Some(2),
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

    fn z_at(tally: &Tally, at_um: (i32, i32)) -> i32 {
        tally.raster.z[index_at_um(&tally.raster, at_um, STEP_UM)]
    }

    /// A crown sample with no relief within 0.4 mm of it (the closing's reach), which the filters
    /// leave at the crown floor when there is no dome.
    fn bare_crown_sample(tally: &Tally, spec: &TallySpec, casting: &Casting) -> usize {
        let data = StepA::builtin();
        let input = CrownInput::of(spec, casting);
        let crown_edge_pm = crown_s_pm(spec.tier, &data.steps);
        let pattern_at = |x_um: i32, y_um: i32| {
            let (theta_mdeg, _) = outline::polar_um(x_um, y_um);
            let rho_um = outline::rho_um(spec.field, theta_mdeg, &data.outline);
            let radius_um = rho_um * crown_edge_pm / PER_MILLE;
            let point = CrownPoint::new(x_um, y_um, radius_um, &input, &data);
            crown::pattern(&input, &point, &data).f_pm
        };
        let raster = &tally.raster;
        let grid = SampleGrid::of(raster, STEP_UM);
        let width = raster.width as usize;
        let is_bare = |at: usize| {
            let (x_um, y_um) = grid.centre_um((at % width) as u32, (at / width) as u32);
            let window = -4..=4;
            window.clone().all(|dy| {
                let row_um = y_um + dy * STEP_UM;
                window
                    .clone()
                    .all(|dx| pattern_at(x_um + dx * STEP_UM, row_um) == 0)
            })
        };
        let in_crown = |&at: &usize| matches!(raster.region[at], Region::Crown { .. });
        (0..raster.z.len())
            .filter(in_crown)
            .find(|&at| is_bare(at))
            .expect("a crown sample with bare surroundings")
    }

    #[test]
    fn a_tier_3_real_tally_has_its_steps_at_the_addendum_heights() {
        let spec = plain(Field::PHY, 3, TallyKind::Real);
        let t = build(&spec, &cast_for("test:phy-3"));
        // Along the ray at 0°, clear of every stamp: the point at s per-mille is 25 · s µm out.
        let at_s_pm = |s_pm: i32| z_at(&t, (CIRCLE_UM / PER_MILLE * s_pm, 50));
        assert_eq!(at_s_pm(800), 400);
        assert_eq!(at_s_pm(650), 600);
        assert_eq!(at_s_pm(550), 800);
        let crown_heights = t.raster.z.iter().zip(&t.raster.region);
        let highest = crown_heights
            .filter(|(_, region)| matches!(region, Region::Crown { .. }))
            .map(|(&z, _)| z)
            .max();
        assert!(
            highest > Some(TIER_3_CROWN_FLOOR),
            "the relief stands on the floor"
        );

        // The floor reads 4 + 2 · 3 mm where the pattern is zero: three spokes, no dome.
        let spec = TallySpec {
            primary_k: 1,
            ..plain(Field::ENG, 3, TallyKind::Real)
        };
        let mut casting = cast_for("test:eng-3");
        casting.iota[5] = 0;
        let t = build(&spec, &casting);
        let bare = bare_crown_sample(&t, &spec, &casting);
        let low_crown = Region::Crown {
            half: Half::Whole,
            high: false,
        };
        let found = (t.raster.z[bare], t.raster.region[bare]);
        assert_eq!(found, (TIER_3_CROWN_FLOOR, low_crown));
    }

    #[test]
    fn the_tier_2_and_tier_5_crowns_start_where_the_addendum_says() {
        assert_eq!(crown_s_pm(2, &StepA::builtin().steps), 610);
        assert_eq!(crown_s_pm(5, &StepA::builtin().steps), 340);
    }

    #[test]
    fn only_the_rosette_moves_the_front_seats_and_tags() {
        let (data, glyphs) = (StepA::builtin(), Glyphs::builtin());
        let casting = cast_for("test:band");
        for field in FIELDS {
            let spec = plain(field, 3, TallyKind::Real);
            let stage = Stage::new(&spec, &casting, &owner(), &data, &glyphs);
            let expected = if field == Field::BIO {
                ([198_000, 270_000, 342_000], [234_000, 306_000])
            } else {
                ([248_000, 270_000, 292_000], [212_000, 328_000])
            };
            assert_eq!(stage.front_angles(), expected, "{field:?}");
        }
    }

    #[test]
    fn every_area_glyph_stays_inside_its_six_mm_recess() {
        let (data, glyphs) = (StepA::builtin(), Glyphs::builtin());
        assert_eq!(data.seats.diameter_um, 6_000);
        let centre = (0, 0);
        let mut bare = bare_tread(&data);
        stamp_disc(&mut bare, centre, 6_000, -60, false, Region::Seat, STEP_UM);
        for &area in glyphs.areas.keys() {
            let mut field = bare_tread(&data);
            stamp_seat(&mut field, centre, area, &data, &glyphs);
            assert!(field.region == bare.region, "{area:?} crosses the rim");
            assert_eq!(field.z.iter().max(), Some(&TREAD), "{area:?}");
            assert_ne!(field.z, bare.z, "{area:?} has no raised strokes");
        }
    }

    #[test]
    fn seats_are_recessed_only_when_the_card_has_areas() {
        // The open lens leaves the sample 1.1 mm beside the seat's centre bare.
        let (x_um, y_um) = outline::unit_um(248_000, CIRCLE_UM * 850 / PER_MILLE);
        let beside_the_glyph = (x_um + 1_100, y_um);
        let primer = TallySpec {
            areas: None,
            ..plain(Field::PHY, 3, TallyKind::Real)
        };
        let card = plain(Field::PHY, 3, TallyKind::Real);
        for (spec, expected) in [
            (card, (TREAD - 60, Region::Seat)),
            (primer, (TREAD, Region::Tread)),
        ] {
            let t = build(&spec, &cast_for("test:phy-3"));
            let at = index_at_um(&t.raster, beside_the_glyph, STEP_UM);
            assert_eq!((t.raster.z[at], t.raster.region[at]), expected);
        }
    }

    #[test]
    fn the_mark_has_a_bead_at_each_set_bit() {
        let data = StepA::builtin();
        let casting = Casting {
            mark: 173,
            ..cast_for("test:phy-2")
        };
        let t = build(&plain(Field::PHY, 2, TallyKind::Real), &casting);
        let mark = &data.mark;
        let bead_centre = |place: i32| {
            let theta_mdeg = mark.first_mdeg + mark.spacing_mdeg * place;
            outline::unit_um(theta_mdeg, CIRCLE_UM * mark.on_tread_pm / PER_MILLE)
        };
        let beads: Vec<i32> = (0..8)
            .filter(|&place| z_at(&t, bead_centre(place)) > FIRST_STEP)
            .collect();
        assert_eq!(beads, [0, 2, 3, 5, 7]);
    }

    #[test]
    fn the_primary_tag_shows_k_pips() {
        let spec = TallySpec {
            primary_k: 4,
            ..plain(Field::PHY, 2, TallyKind::Real)
        };
        let t = build(&spec, &cast_for("test:phy-2"));
        // Walk the centre line s = 0.85 from 200° to 224°, counting the raised runs.
        let centre_um = CIRCLE_UM * 850 / PER_MILLE;
        let raised: Vec<bool> = (200_000..=224_000)
            .step_by(100)
            .map(|theta_mdeg| z_at(&t, outline::unit_um(theta_mdeg, centre_um)) > TREAD)
            .collect();
        let starts = raised.windows(2).filter(|pair| !pair[0] && pair[1]).count();
        assert_eq!(starts + usize::from(raised[0]), 4);
        // The wider row can reach past the original sampling window. Check
        // bare tread beyond both end caps as well as the original run count.
        for angle in [198_000, 226_000] {
            assert_eq!(z_at(&t, outline::unit_um(angle, centre_um)), TREAD);
        }
    }

    /// A plateau of bare tread: whatever a stamp changes on it is the stamp's own.
    fn bare_tread(data: &StepA) -> HeightField {
        let mut field = HeightField::new(data.size.raster_px, data.size.raster_px);
        field.z.fill(TREAD);
        field.region.fill(Region::Tread);
        field
    }

    fn stamped_alone(stamp: &Stamp, data: &StepA) -> Vec<usize> {
        let mut field = bare_tread(data);
        stamp(&mut field);
        let changed = |(&z, &region): (&i32, &Region)| z != TREAD || region != Region::Tread;
        let samples = field.z.iter().zip(&field.region);
        samples
            .enumerate()
            .filter(|&(_, sample)| changed(sample))
            .map(|(at, _)| at)
            .collect()
    }

    /// The s (per-mille, truncated) of every sample of an item that lies outside `low_pm` to
    /// `high_pm` of the way out to the outline.
    fn outside_band(
        stage: &Stage,
        grid: &SampleGrid,
        item: &[usize],
        (low_pm, high_pm): (i32, i32),
    ) -> Vec<i32> {
        let width = stage.data.size.raster_px as usize;
        let per_mille = i64::from(PER_MILLE);
        item.iter()
            .filter_map(|&at| {
                let (x_um, y_um) = grid.centre_um((at % width) as u32, (at / width) as u32);
                let (theta_mdeg, r_um) = outline::polar_um(x_um, y_um);
                let rho_um = i64::from(stage.rho_um(theta_mdeg));
                let out_um = i64::from(r_um) * per_mille;
                let inside =
                    out_um >= i64::from(low_pm) * rho_um && out_um <= i64::from(high_pm) * rho_um;
                (!inside).then_some((out_um / rho_um) as i32)
            })
            .collect()
    }

    /// The pairs of items with a sample in common or side by side.
    fn touching(items: &[Vec<usize>], width: usize) -> Vec<(usize, usize)> {
        let mut claimed_by: Vec<Option<usize>> = vec![None; width * width];
        let mut pairs = Vec::new();
        for (number, item) in items.iter().enumerate() {
            for &at in item {
                if let Some(other) = claimed_by[at] {
                    pairs.push((other, number));
                }
                claimed_by[at] = Some(number);
            }
        }
        let w = width as isize;
        let neighbours = [-w - 1, -w, -w + 1, -1, 1, w - 1, w, w + 1];
        for (number, item) in items.iter().enumerate() {
            for &at in item {
                for step in neighbours {
                    let beside = at.checked_add_signed(step).and_then(|n| claimed_by.get(n));
                    if let Some(&Some(other)) = beside.filter(|&&c| c != Some(number)) {
                        pairs.push((other, number));
                    }
                }
            }
        }
        pairs
    }

    fn check_back_line(stage: &Stage, grid: &SampleGrid, footprint: &[usize]) {
        let text = &stage.data.text;
        let kind = kind_glyph_of(stage.spec.kind);
        let (slots, _) = back_line(&stage.casting.serial, kind, text.full_line_um, text);
        let placed = stage.placed_slots();
        assert!(
            placed
                .iter()
                .map(|&(slot, _)| slot)
                .eq(slots.into_iter().filter(|s| *s != Slot::Space))
        );
        for pair in placed.windows(2) {
            let (x, y) = pair[0].1.origin_um;
            let (u, v) = pair[1].1.origin_um;
            assert!(x * v < y * u, "back line must read clockwise");
            assert!((x - u).pow(2) + (y - v).pow(2) >= text.min_advance_um.pow(2));
        }

        // A bare tread retains samples which the production raster would
        // silently drop at a scallop or at the Story notch.
        let width = stage.data.size.raster_px;
        for &at in footprint {
            let (x, y) = grid.centre_um(at as u32 % width, at as u32 / width);
            let (theta, r) = outline::polar_um(x, y);
            let edge = stage.edge_um(theta, stage.rho_um(theta));
            assert!(
                r <= edge,
                "{:?} {:?} {} back sample ({x}, {y}) beyond cut edge {edge}",
                stage.spec.field,
                stage.spec.kind,
                stage.casting.serial
            );
        }
    }

    const MIN_NOTCH_CLEARANCE_UM: i32 = 400;

    fn story_item_counts(base: &Stage) -> Vec<Option<u8>> {
        let field = base.spec.field;
        let data = base.data;
        let mut occupied = vec![None; (data.size.raster_px as usize).pow(2)];
        for count in 1..=6 {
            let spec = TallySpec {
                primary_k: count,
                second_k: Some(count),
                ..plain(field, 3, TallyKind::Story)
            };
            let stage = Stage::new(&spec, base.casting, &owner(), data, base.glyphs);
            let mut items = stage.pip_items();
            assert_eq!(items.len(), 2 * usize::from(count));
            if count == 1 {
                items.extend(stage.seat_items());
                items.push(stage.back_line_item());
            }
            for stamp in items {
                let footprint = stamped_alone(&stamp, data);
                assert!(!footprint.is_empty(), "{field:?} {count} dots");
                for at in footprint {
                    // Any count that covers this sample witnesses the same clearance.
                    occupied[at] = Some(count);
                }
            }
        }
        occupied
    }

    fn front_notch_samples(stage: &Stage, raster: &HeightField) -> Vec<usize> {
        samples_covered(raster, STEP_UM, |(x, y)| {
            if y >= 0 {
                return false;
            }
            let (theta, r) = outline::polar_um(x, y);
            // Front cuts depend only on angle. Skip uncut rays before tracing the outline.
            let max_radius = stage.data.outline.max_radius_um;
            if stage.edge_um(theta, max_radius) == max_radius {
                return false;
            }
            let rho = stage.rho_um(theta);
            r <= rho && r > stage.edge_um(theta, rho)
        })
    }

    fn check_notch_clearance(
        field: Field,
        raster: &HeightField,
        occupied: &[Option<u8>],
        at: usize,
    ) {
        let grid = SampleGrid::of(raster, STEP_UM);
        let reach = (MIN_NOTCH_CLEARANCE_UM / STEP_UM) as u32;
        let nearby = |i: u32, size: u32| i.saturating_sub(reach)..=(i + reach).min(size - 1);
        let col = at as u32 % raster.width;
        let row = at as u32 / raster.width;
        let (x, y) = grid.centre_um(col, row);
        for item_row in nearby(row, raster.height) {
            for item_col in nearby(col, raster.width) {
                let Some(count) = occupied[raster.index(item_col, item_row)] else {
                    continue;
                };
                let (ix, iy) = grid.centre_um(item_col, item_row);
                let distance_squared = (ix - x).pow(2) + (iy - y).pow(2);
                assert!(
                    distance_squared >= MIN_NOTCH_CLEARANCE_UM.pow(2),
                    "{field:?} {count} dots: item ({ix}, {iy}), notch ({x}, {y}) µm"
                );
            }
        }
    }

    fn samples_near_front_notches(stage: &Stage, grid: &HeightField) -> BTreeSet<usize> {
        const RANGE_UM: i32 = 500;
        let reach = RANGE_UM / STEP_UM;
        let mut nearby = BTreeSet::new();
        for at in front_notch_samples(stage, grid) {
            let (x, y) = sample_um(grid, at);
            for dx in -reach..=reach {
                for dy in -reach..=reach {
                    let (dx, dy) = (dx * STEP_UM, dy * STEP_UM);
                    if dx * dx + dy * dy <= RANGE_UM.pow(2) {
                        nearby.insert(index_at_um(grid, (x + dx, y + dy), STEP_UM));
                    }
                }
            }
        }
        nearby
    }

    #[test]
    fn story_front_notches_have_a_continuous_black_band_on_every_field() {
        let (data, glyphs) = (StepA::builtin(), Glyphs::builtin());
        let casting = cast_for("test:band");
        let grid = bare_tread(&data);
        let rules = &data.kind_edge;
        for field in FIELDS {
            let spec = plain(field, 3, TallyKind::Story);
            let stage = Stage::new(&spec, &casting, &owner(), &data, &glyphs);
            let plinth = stage.plinth();
            let mut painted = 0;
            let mut beyond_band = 0;
            for at in samples_near_front_notches(&stage, &grid) {
                let region = plinth.region[at];
                if matches!(
                    region,
                    Region::Outside | Region::Step | Region::Crown { .. }
                ) {
                    continue;
                }
                let (x, y) = sample_um(&grid, at);
                let (theta, r) = outline::polar_um(x, y);
                // On steep COM and BIO rays a 500 µm move can cross more than
                // 600 µm of radial depth. Keep those samples on the tread.
                if stage.rho_um(theta) - r > rules.story_depth_um + rules.glow_band_um {
                    beyond_band += 1;
                    assert_eq!(region, Region::Tread, "{field:?} ({x}, {y})");
                } else {
                    painted += 1;
                    assert_eq!(region, Region::EdgeGlow, "{field:?} ({x}, {y})");
                }
            }
            assert!(painted > 0, "{field:?} missing front notch band");
            let expected = match field {
                Field::COM => 298,
                Field::BIO => 28,
                _ => 0,
            };
            assert_eq!(beyond_band, expected, "{field:?}");
        }
    }

    #[test]
    fn story_paints_only_the_band_beside_the_notch_and_between_notches() {
        let (data, glyphs) = (StepA::builtin(), Glyphs::builtin());
        let casting = cast_for("test:band");
        let spec = plain(Field::PHY, 3, TallyKind::Story);
        let stage = Stage::new(&spec, &casting, &owner(), &data, &glyphs);
        let sample = |angle, inset| stage.plinth_at(outline::unit_um(angle, CIRCLE_UM - inset));
        assert_eq!(sample(270_000, 4_000), Some((TREAD, Region::Tread)));
        assert_eq!(sample(270_000, 600), Some((TREAD, Region::EdgeGlow)));
        assert_eq!(sample(270_000, 601), Some((TREAD, Region::Tread)));
        // At 24 mm radius, 1.4° and 1.5° from the 216° side span 586 and 628 µm.
        assert_eq!(sample(217_400, 1_000), Some((TREAD, Region::EdgeGlow)));
        assert_eq!(sample(217_500, 1_000), Some((TREAD, Region::Tread)));
    }

    #[test]
    fn relic_keeps_its_radial_band_at_story_notch_angles() {
        let (data, glyphs) = (StepA::builtin(), Glyphs::builtin());
        let casting = cast_for("test:band");
        let spec = plain(Field::PHY, 3, TallyKind::Relic);
        let stage = Stage::new(&spec, &casting, &owner(), &data, &glyphs);
        for centre in data.kind_edge.story_centres_mdeg {
            for angle in [centre - 6_000, centre, centre + 6_000] {
                let point = outline::unit_um(angle, stage.edge_um(angle, CIRCLE_UM) - 700);
                assert_eq!(stage.plinth_at(point), Some((TREAD, Region::Tread)));
            }
        }
    }

    #[test]
    fn story_seats_pips_and_back_line_clear_the_front_notches_on_every_field() {
        let (data, glyphs) = (StepA::builtin(), Glyphs::builtin());
        let raster = bare_tread(&data);
        let casting = Casting {
            serial: "HHHHHHHH".to_owned(),
            ..cast_for("test:band")
        };
        for field in FIELDS {
            let spec = plain(field, 3, TallyKind::Story);
            let stage = Stage::new(&spec, &casting, &owner(), &data, &glyphs);
            let occupied = story_item_counts(&stage);
            let removed = front_notch_samples(&stage, &raster);
            assert!(!removed.is_empty(), "{field:?} missing front notches");
            for at in removed {
                check_notch_clearance(field, &raster, &occupied, at);
            }
        }
    }

    #[test]
    fn tread_items_stay_on_their_band_for_every_outline() {
        let (data, glyphs) = (StepA::builtin(), Glyphs::builtin());
        let steps = &data.steps;
        let tread_band = (steps.first_riser_pm, PER_MILLE);
        let bead_band = (
            steps.first_riser_pm - steps.riser_inset_pm,
            steps.first_riser_pm,
        );
        let grid = SampleGrid::of(&bare_tread(&data), STEP_UM);
        let mut failures = Vec::new();
        for field in FIELDS {
            let fitted = matches!(field, Field::BIO | Field::COM);
            let cases = [(TallyKind::Real, None), (TallyKind::Story, None)];
            let wide = fitted.then_some((TallyKind::Story, Some("HHHHHHHH")));
            for (kind, serial) in cases.into_iter().chain(wide) {
                let spec = TallySpec {
                    primary_k: 6,
                    second_k: Some(6),
                    ..plain(field, 3, kind)
                };
                let mut casting = Casting {
                    mark: 255,
                    ..cast_for("test:band")
                };
                if let Some(serial) = serial {
                    casting.serial = serial.to_owned();
                }
                let stage = Stage::new(&spec, &casting, &owner(), &data, &glyphs);
                let groups = [
                    ("seat", stage.seat_items(), tread_band),
                    ("pip", stage.pip_items(), tread_band),
                    ("back", vec![stage.back_line_item()], tread_band),
                    ("bead", stage.bead_items(), bead_band),
                ];
                let mut footprints = Vec::new();
                let mut names = Vec::new();
                for ((name, stamps, band), expected) in groups.into_iter().zip([3, 12, 1, 8]) {
                    assert_eq!(stamps.len(), expected, "{field:?} {kind:?} {name}");
                    for (index, stamp) in stamps.iter().enumerate() {
                        let label = format!("{name}[{index}]");
                        let footprint = stamped_alone(stamp, &data);
                        assert!(!footprint.is_empty(), "{field:?} {kind:?} {label}");
                        if fitted && name == "back" {
                            check_back_line(&stage, &grid, &footprint);
                        }
                        let strays = outside_band(&stage, &grid, &footprint, band);
                        if let (Some(low), Some(high)) = (strays.iter().min(), strays.iter().max())
                        {
                            failures.push(format!(
                                "{field:?} {kind:?} {label}: {} samples outside {band:?}, stray s {low}..={high} per mille",
                                strays.len()
                            ));
                        }
                        names.push(label);
                        footprints.push(footprint);
                    }
                }
                let width = data.size.raster_px as usize;
                let pairs: BTreeSet<_> = touching(&footprints, width)
                    .into_iter()
                    .map(|(a, b)| (a.min(b), a.max(b)))
                    .collect();
                for (a, b) in pairs {
                    failures.push(format!(
                        "{field:?} {kind:?}: {} touches {}",
                        names[a], names[b]
                    ));
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    // Braids (Task 8).

    /// The day `cast_for` casts on, which a held parent is cast on to match it.
    const DAY_KNOWN: u16 = 10;
    /// The shapes of `glyphs_v1.ron` by their place in ADD L688's order.
    const BOWTIE: u8 = 1;
    const SQUARE_PIN: u8 = 3;
    /// Beyond the seam (0.6 mm either side), the key (1.5 mm) and the filters' reach (0.6 mm).
    const SEAM_CLEARANCE_UM: i32 = 2_000;

    fn held(spec: TallySpec) -> Box<Parent> {
        Box::new(Parent {
            spec,
            held: true,
            day_known: DAY_KNOWN,
        })
    }

    fn unheld(spec: TallySpec) -> Box<Parent> {
        Box::new(Parent {
            spec,
            held: false,
            day_known: DAY_KNOWN,
        })
    }

    fn braid_of(stem: Box<Parent>, graft: Box<Parent>, tier: u8) -> TallySpec {
        TallySpec {
            card_id: "test:braid".to_string(),
            kind: TallyKind::Braid,
            field: stem.spec.field,
            tier,
            primary_k: stem.spec.primary_k,
            second_k: Some(2),
            areas: Some([Area::Science, Area::Planet, Area::People]),
            braid: Some(BraidSpec { stem, graft }),
        }
    }

    /// A Braid of one unheld MAT card on both halves, so that its crown is the same either side
    /// of the seam, with the gentle slopes of a neutral MAT (tan 18°).
    fn mat_card_braid(tier: u8) -> TallySpec {
        let card = plain(Field::MAT, 3, TallyKind::Real);
        braid_of(unheld(card.clone()), unheld(card), tier)
    }

    /// The Braid's own casting with its key at `place` in shape `shape`, upright risers and the
    /// depth scale 0.80.
    fn key_casting(place: u8, shape: u8) -> Casting {
        let mut casting = cast_for("test:braid");
        casting.iota[..4].copy_from_slice(&[place, shape, 0, 0]);
        casting
    }

    fn sample_um(raster: &HeightField, at: usize) -> (i32, i32) {
        let width = raster.width as usize;
        SampleGrid::of(raster, STEP_UM).centre_um((at % width) as u32, (at / width) as u32)
    }

    struct Crowned {
        z: i32,
        high: bool,
    }

    /// What a sample of `braid` at `at_um` stands at where it shows the crown of `parent` cast as
    /// `parent_casting`, worked out from the crown's own functions with the Braid's tier, depth
    /// scale and crown radius (ADD L688).
    fn expected_crown(
        braid: &TallySpec,
        parent: &TallySpec,
        parent_casting: &Casting,
        casting: &Casting,
        at_um: (i32, i32),
        data: &StepA,
    ) -> Crowned {
        let parents = braid.braid.as_ref().expect("a Braid");
        let (theta_mdeg, _) = outline::polar_um(at_um.0, at_um.1);
        let (stem, graft) = (parents.stem.spec.field, parents.graft.spec.field);
        let rho_um = outline::braid_rho_um(stem, graft, theta_mdeg, data);
        let crown_radius_um = rho_um * crown_s_pm(braid.tier, &data.steps) / PER_MILLE;
        let input = CrownInput {
            tier: braid.tier,
            ..CrownInput::of(parent, parent_casting)
        };
        let point = CrownPoint::new(at_um.0, at_um.1, crown_radius_um, &input, data);
        let rules = &data.braid;
        let scale_pm =
            rules.depth_scale_base_pm + rules.depth_scale_per_iota_pm * i32::from(casting.iota[3]);
        let relief = crown::relief(&input, &point, scale_pm, data);
        let floor_um = data.steps.tread_z_um + i32::from(braid.tier) * data.steps.riser_um;
        Crowned {
            z: floor_um / data.filters.round_to_um + relief.height_10um,
            high: relief.high,
        }
    }

    #[test]
    fn a_braid_half_shows_its_parents_crown_as_the_player_holds_it() {
        let (data, glyphs) = (StepA::builtin(), Glyphs::builtin());
        let stem = plain(Field::PHY, 3, TallyKind::Real);
        let graft = plain(Field::PLA, 3, TallyKind::Real);
        let braid = braid_of(held(stem.clone()), held(graft), 4);
        let casting = cast_for("test:braid");
        let plinth = Stage::new(&braid, &casting, &owner(), &data, &glyphs).plinth();
        let stem_casting = cast_for(&stem.card_id);
        let mut checked = 0;
        for (at, (&z, &region)) in plinth.z.iter().zip(&plinth.region).enumerate() {
            let at_um = sample_um(&plinth, at);
            let Region::Crown { half, high } = region else {
                continue;
            };
            assert_eq!(half == Half::Left, at_um.0 < 0, "the half at {at_um:?}");
            if half == Half::Left && at_um.0 < -SEAM_CLEARANCE_UM {
                let expected = expected_crown(&braid, &stem, &stem_casting, &casting, at_um, &data);
                assert_eq!((z, high), (expected.z, expected.high), "at {at_um:?}");
                checked += 1;
            }
        }
        assert!(checked > 5_000, "only {checked} samples were compared");

        let tally = build(&braid, &casting);
        let fields: Vec<Field> = tally.halves.iter().map(|half| half.field).collect();
        assert_eq!(fields, [Field::PHY, Field::PLA]);
    }

    #[test]
    fn an_unheld_parent_half_uses_species_and_a_neutral_individual_layer() {
        let (data, glyphs) = (StepA::builtin(), Glyphs::builtin());
        let graft = plain(Field::PLA, 3, TallyKind::Real);
        let stem = plain(Field::PHY, 3, TallyKind::Real);
        let braid = braid_of(held(stem), unheld(graft.clone()), 4);
        let casting = cast_for("test:braid");
        let strangers = Owner {
            profile: ProfileKey { high: 7, low: 11 },
            ..owner()
        };
        let plinth_for =
            |holder: &Owner| Stage::new(&braid, &casting, holder, &data, &glyphs).plinth();
        let (mine, theirs) = (plinth_for(&owner()), plinth_for(&strangers));
        let neutral = Casting::neutral();
        let mut checked = 0;
        for (at, &region) in mine.region.iter().enumerate() {
            let Region::Crown {
                half: Half::Right,
                high,
            } = region
            else {
                continue;
            };
            let at_um = sample_um(&mine, at);
            let expected = expected_crown(&braid, &graft, &neutral, &casting, at_um, &data);
            assert_eq!(
                (mine.z[at], high),
                (expected.z, expected.high),
                "at {at_um:?}"
            );
            assert_eq!((theirs.z[at], theirs.region[at]), (mine.z[at], region));
            checked += 1;
        }
        assert!(checked > 3_000, "only {checked} samples were compared");
        assert_ne!(mine.z, theirs.z, "the held stem is cast for its holder");
    }

    #[test]
    fn the_seam_runs_from_the_back_edge_to_the_first_riser_and_stops() {
        let stem = plain(Field::PHY, 3, TallyKind::Real);
        let graft = plain(Field::PLA, 3, TallyKind::Real);
        let t = build(
            &braid_of(held(stem), held(graft), 3),
            &key_casting(5, BOWTIE),
        );
        // Both outlines are 25 mm out at 270°, so the first riser's foot is 17.5 mm from the centre.
        let riser_um = CIRCLE_UM * 700 / PER_MILLE;
        // 0.85 mm in from the back rim, inside the knurl notch at 90°.
        let back_um = CIRCLE_UM - 850;
        let in_the_seam = |region| matches!(region, Region::Seam | Region::Key);
        for x_um in [-50, 50] {
            let region_at = |y_um| t.raster.region[index_at_um(&t.raster, (x_um, y_um), STEP_UM)];
            for y_um in (-riser_um + 50..=back_um).step_by(100) {
                let region = region_at(y_um);
                assert!(in_the_seam(region), "x {x_um}, y {y_um} is {region:?}");
            }
            for y_um in (-24_950..-riser_um).step_by(100) {
                let region = region_at(y_um);
                assert!(!in_the_seam(region), "x {x_um}, y {y_um} is {region:?}");
            }
        }
        for (at, &region) in t.raster.region.iter().enumerate() {
            let (x_um, y_um) = sample_um(&t.raster, at);
            assert!(
                region != Region::Seam || y_um >= -riser_um,
                "seam at {x_um}, {y_um}"
            );
        }

        // The seat at 270° stands at s = 0.85 and is 6 mm across.
        let seat_um = (0, -CIRCLE_UM * 850 / PER_MILLE);
        for (at, &region) in t.raster.region.iter().enumerate() {
            let (x_um, y_um) = sample_um(&t.raster, at);
            let reach2 = i64::from(x_um - seat_um.0).pow(2) + i64::from(y_um - seat_um.1).pow(2);
            if reach2 <= 2_900 * 2_900 {
                assert_eq!(region, Region::Seat, "at {x_um}, {y_um}");
            }
        }
    }

    #[test]
    fn the_key_sits_at_place_iota_0_and_stands_above_the_crown() {
        let (data, glyphs) = (StepA::builtin(), Glyphs::builtin());
        let braid = mat_card_braid(3);
        let casting = key_casting(5, BOWTIE);
        let raster = Stage::new(&braid, &casting, &owner(), &data, &glyphs).stamped();
        let positions_of = |wanted: fn(&Region) -> bool| -> Vec<usize> {
            let found = raster.region.iter().enumerate();
            found
                .filter(|&(_, region)| wanted(region))
                .map(|(at, _)| at)
                .collect()
        };
        let keys = positions_of(|region| *region == Region::Key);
        assert!(!keys.is_empty(), "the key is stamped");
        let key_ys: Vec<i32> = keys.iter().map(|&at| sample_um(&raster, at).1).collect();
        let key_middle_um = (key_ys.iter().min().unwrap() + key_ys.iter().max().unwrap()) / 2;

        // The crown's extent on x = 0, read on the sample column 0.75 mm to the left of it.
        let crown_or_key =
            positions_of(|region| matches!(region, Region::Crown { .. } | Region::Key));
        let column: Vec<i32> = crown_or_key
            .into_iter()
            .map(|at| sample_um(&raster, at))
            .filter(|&(x_um, _)| x_um == -750)
            .map(|(_, y_um)| y_um)
            .collect();
        let (front_um, back_um) = (column.iter().min().unwrap(), column.iter().max().unwrap());
        let place_5_um = front_um + (back_um - front_um) * 11 / 16;
        let off_um = (key_middle_um - place_5_um).abs();
        assert!(
            off_um <= 300,
            "key at {key_middle_um}, place 5 at {place_5_um}"
        );

        // Every crown sample within 1 mm (10 samples) of a key sample is below it.
        let (width, reach) = (raster.width as i32, 10);
        for &key in &keys {
            let (col, row) = (key as i32 % width, key as i32 / width);
            for near_row in row - reach..=row + reach {
                for near_col in col - reach..=col + reach {
                    let near = (near_row * width + near_col) as usize;
                    if matches!(raster.region[near], Region::Crown { .. }) {
                        assert!(
                            raster.z[near] < raster.z[key],
                            "crown ({near_col}, {near_row}) reaches the key ({col}, {row})"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_second_generation_braid_has_one_extra_groove_on_its_braid_half() {
        let card = |field| plain(field, 3, TallyKind::Real);
        let first = braid_of(held(card(Field::PHY)), held(card(Field::MAT)), 3);
        let second = braid_of(held(card(Field::PHY)), held(first), 3);
        assert_eq!(second.generation(), 2);
        let t = build(&second, &key_casting(2, SQUARE_PIN));
        let seam: Vec<(i32, i32)> = (0..t.raster.region.len())
            .filter(|&at| t.raster.region[at] == Region::Seam)
            .map(|at| sample_um(&t.raster, at))
            .collect();
        // The seam itself is 1.2 mm wide on x = 0; what lies beyond 0.7 mm either side is a groove.
        let beside_the_seam = seam.iter().copied().filter(|&(x_um, _)| x_um.abs() > 700);
        let (left, right): (Vec<_>, Vec<_>) = beside_the_seam.partition(|&(x_um, _)| x_um < 0);
        assert!(left.is_empty(), "the stem is a card: {left:?}");
        // One groove along 0°, 1.2 mm wide, from the first riser (17.5 mm out) to the rim.
        let riser_um = CIRCLE_UM * 700 / PER_MILLE;
        assert!(
            right
                .iter()
                .all(|&(x_um, y_um)| x_um >= riser_um && y_um.abs() <= 600)
        );
        assert!(right.iter().any(|&(x_um, _)| x_um < riser_um + 200));
        assert!(right.iter().any(|&(x_um, _)| x_um > CIRCLE_UM - 1_000));
    }

    #[test]
    fn a_braid_of_two_real_cards_never_has_the_real_rim_or_word() {
        let (data, glyphs) = (StepA::builtin(), Glyphs::builtin());
        let stem = plain(Field::PHY, 3, TallyKind::Real);
        let graft = plain(Field::PHY, 2, TallyKind::Real);
        let braid = braid_of(held(stem), held(graft), 3);
        let casting = cast_for("test:braid");
        let tally = build_tally(&braid, &casting, &owner(), &data, &glyphs);
        // 0.3 mm in from the circle's rim a Real edge is whole, and a knurl notch is not.
        let probe_um = CIRCLE_UM - 300;
        let is_cut_at = |degrees: i32| {
            let at_um = outline::unit_um(degrees * 1_000, probe_um);
            tally.raster.region[index_at_um(&tally.raster, at_um, STEP_UM)] == Region::Outside
        };
        let cut: Vec<bool> = (0..360).map(is_cut_at).collect();
        let runs = (0..360).filter(|&degrees| cut[degrees] && !cut[(degrees + 359) % 360]);
        assert_eq!(runs.count(), 36);

        let stage = Stage::new(&braid, &casting, &owner(), &data, &glyphs);
        let first_slot = stage.placed_slots().first().map(|(slot, _)| *slot);
        assert_eq!(first_slot, Some(Slot::Letter('B')));
    }

    #[test]
    fn a_braid_riser_climbs_over_two_mm_times_tan_of_5_degrees_iota_2() {
        let (data, glyphs) = (StepA::builtin(), Glyphs::builtin());
        let card = plain(Field::PHY, 2, TallyKind::Real);
        let braid = braid_of(held(card.clone()), held(card), 2);
        // 0.65 mm in from the first riser's foot at 17.5 mm, on the circle's ray at 0°.
        let on_the_ramp = (16_850, 50);
        let z_with_lean = |lean: u8| {
            let mut casting = key_casting(0, SQUARE_PIN);
            casting.iota[2] = lean;
            let plinth = Stage::new(&braid, &casting, &owner(), &data, &glyphs).plinth();
            plinth.z[index_at_um(&plinth, on_the_ramp, STEP_UM)]
        };
        assert_eq!(z_with_lean(0), FIRST_STEP);
        // 35° gives a run of 1.4 mm, so 0.65 / 1.4 of the 2 mm riser, 0.928 mm, has been climbed;
        // in units of 10 µm that is 92.
        assert_eq!(z_with_lean(7), TREAD + 92);
    }

    #[test]
    fn the_eight_key_shapes_are_drawn_and_none_is_still_the_placeholder_bar() {
        let keys = Glyphs::builtin().keys;
        for (at, key) in keys.iter().enumerate() {
            for other in &keys[at + 1..] {
                assert_ne!(key.points, other.points, "{} and {}", key.name, other.name);
            }
        }
    }
}
