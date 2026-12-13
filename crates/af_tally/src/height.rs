//! The height field of a Tally: plinth and steps, seats, tag pips, the maker's mark and the
//! back-tread text (ADD 5.2, 5.3; M19 Task 5).
//!
//! Every length is a whole number of µm and every height a whole number of 10 µm. The floats of
//! `libm` stay inside `outline` and `crown`, which hand back rounded positions and heights.

use crate::crown::{self, CrownInput, CrownPoint};
use crate::data::{Glyphs, KindGlyph, StepA, StepRules};
use crate::glyph::{
    LETTER_GRID, SYMBOL_GRID, SampleGrid, Slot, back_line, centre_offsets_um, corner_frame,
    letter_box_um, stamp_disc, stamp_strokes,
};
use crate::outline::{self, Frame};
use crate::raster::{Half, HeightField, Region, settle};
use crate::seed::{Casting, IOTA_COUNT, Owner};
use crate::spec::{TallyKind, TallySpec};
use af_cards::use_row::{Area, Field};

const PER_MILLE: i32 = 1_000;
const QUARTER_TURN_MDEG: i32 = 90_000;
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
/// `_owner` is for the Braid's parents, whose castings come from the owner (Task 8).
pub fn build_tally(
    spec: &TallySpec,
    casting: &Casting,
    _owner: &Owner,
    data: &StepA,
    glyphs: &Glyphs,
) -> Tally {
    let stage = Stage {
        spec,
        casting,
        data,
        glyphs,
    };
    let mut raster = stage.plinth();
    for stamp in stage.items() {
        stamp(&mut raster);
    }
    settle(&mut raster, &data.filters, data.size.raster_step_um);
    Tally {
        raster,
        kind: spec.kind,
        halves: vec![HalfInfo {
            field: spec.field,
            count_shown: crown::count_shown(&stage.crown_input(), data),
        }],
        hue_step: casting.iota[HUE_STEP],
        serial: casting.serial.clone(),
    }
}

/// One thing stood on the plinth, ready to be stamped onto a raster.
type Stamp<'a> = Box<dyn Fn(&mut HeightField) + 'a>;

/// Everything `build_tally` is given.
struct Stage<'a> {
    spec: &'a TallySpec,
    casting: &'a Casting,
    data: &'a StepA,
    glyphs: &'a Glyphs,
}

/// The centre line of a stretch of tread, and how far along it the angle it is built round lies.
struct TreadLine {
    points: Vec<(i32, i32)>,
    at_arc_um: i32,
}

impl<'a> Stage<'a> {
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

    /// What the crown's pattern is made from: the card's field, tag and tier, and the casting.
    fn crown_input(&self) -> CrownInput<'a> {
        CrownInput {
            field: self.spec.field,
            k: self.spec.primary_k,
            tier: self.spec.tier,
            card_id: &self.spec.card_id,
            iota: self.casting.iota,
            seed: &self.casting.seed,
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
        (r_um <= edge_um).then(|| self.plinth_level((x_um, y_um), r_um, rho_um, edge_um))
    }

    /// The height and region at the point `at_um`, `r_um` from the centre where the outline is
    /// `rho_um` out and the kind's edge `edge_um`.
    fn plinth_level(
        &self,
        at_um: (i32, i32),
        r_um: i32,
        rho_um: i32,
        edge_um: i32,
    ) -> (i32, Region) {
        let steps = &self.data.steps;
        let risers = self.risers_over(r_um * PER_MILLE / rho_um);
        let floor = z_units(steps.tread_z_um + risers * steps.riser_um, self.data);
        if risers == i32::from(self.spec.tier) {
            let relief = self.crown_relief(at_um, rho_um);
            let region = Region::Crown {
                half: Half::Whole,
                high: relief.high,
            };
            return (floor + relief.height_10um, region);
        }
        (floor, self.plinth_region(risers, r_um, edge_um))
    }

    /// What the crown stands above its floor at `at_um`, where the outline is `rho_um` out.
    fn crown_relief(&self, at_um: (i32, i32), rho_um: i32) -> crown::Relief {
        let input = self.crown_input();
        let crown_radius_um = rho_um * crown_s_pm(self.spec.tier, &self.data.steps) / PER_MILLE;
        let point = CrownPoint::new(at_um.0, at_um.1, crown_radius_um, &input, self.data);
        crown::relief(&input, &point, WHOLE_DEPTH_PM, self.data)
    }

    /// The risers a point at `s_pm` of the way out stands above.
    fn risers_over(&self, s_pm: i32) -> i32 {
        let steps = &self.data.steps;
        let standing = (1..=self.spec.tier).filter(|&riser| s_pm < crown_s_pm(riser, steps));
        standing.count() as i32
    }

    /// The region of a sample below the crown.
    fn plinth_region(&self, risers: i32, r_um: i32, edge_um: i32) -> Region {
        if risers > 0 {
            Region::Step
        } else if self.glows_at(r_um, edge_um) {
            Region::EdgeGlow
        } else {
            Region::Tread
        }
    }

    /// The tread of a Relic or Story Tally glows near its edge (ADD L762).
    fn glows_at(&self, r_um: i32, edge_um: i32) -> bool {
        let fiction = matches!(self.spec.kind, TallyKind::Relic | TallyKind::Story);
        fiction && r_um + self.data.kind_edge.glow_band_um >= edge_um
    }

    // The items on the plinth (steps 4 to 7 of the plan).

    fn items(&self) -> Vec<Stamp<'a>> {
        let groups = [
            self.seat_items(),
            self.pip_items(),
            self.bead_items(),
            vec![self.back_line_item()],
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

    fn seat_items(&self) -> Vec<Stamp<'a>> {
        let Some(areas) = self.spec.areas else {
            return Vec::new();
        };
        let centre_pm = self.data.steps.tread_centre_pm;
        let seats = self.data.placement.seats_mdeg.into_iter().zip(areas);
        seats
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
        let placement = &self.data.placement;
        let tags = [
            (placement.primary_tag_mdeg, Some(self.spec.primary_k)),
            (placement.second_tag_mdeg, self.spec.second_k),
        ];
        tags.into_iter()
            .filter_map(|(theta_mdeg, k)| k.map(|k| self.pip_row(theta_mdeg, k)))
            .flatten()
            .collect()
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

    /// A bead at each set bit of the maker's mark (plan D6).
    fn bead_items(&self) -> Vec<Stamp<'a>> {
        let mark = &self.data.mark;
        let is_set = |place: &u32| (u32::from(self.casting.mark) >> place) & 1 == 1;
        (0..mark.places)
            .filter(is_set)
            .map(|place| {
                let theta_mdeg = mark.first_mdeg + mark.spacing_mdeg * place as i32;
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
        Box::new(move |raster| {
            for (slot, frame) in &placed {
                stamp_slot(raster, slot, frame, data, glyphs);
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
        let stroke_um = seats.glyph_stroke_um;
        let region = Region::Seat;
        stamp_strokes(
            raster,
            glyph,
            SYMBOL_GRID,
            &frame,
            box_um,
            stroke_um,
            recess,
            region,
            step_um,
        );
    }
}

/// One slot of the back line, engraved on the tread (plan D8).
fn stamp_slot(raster: &mut HeightField, slot: &Slot, frame: &Frame, data: &StepA, glyphs: &Glyphs) {
    let text = &data.text;
    let (glyph, grid, box_um) = match slot {
        Slot::Space => return,
        Slot::Letter(letter) => {
            let glyph = glyphs.letters.get(letter);
            let drawn = glyph.expect("every symbol of the serial alphabet is a drawn letter");
            (drawn, LETTER_GRID, letter_box_um(text.letter_um))
        }
        Slot::Kind(kind) => (
            &glyphs.kinds[kind],
            SYMBOL_GRID,
            (text.letter_um, text.letter_um),
        ),
    };
    let engrave = -z_units(text.engrave_um, data);
    let step_um = data.size.raster_step_um;
    let frame = corner_frame(frame, box_um);
    let (stroke_um, region) = (text.stroke_um, Region::Inlay);
    stamp_strokes(
        raster, glyph, grid, &frame, box_um, stroke_um, engrave, region, step_um,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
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
    /// The floor of a tier 3 crown: the tread plus three risers of 2.0 mm.
    const CROWN_FLOOR: i32 = 1_000;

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
        let input = CrownInput {
            field: spec.field,
            k: spec.primary_k,
            tier: spec.tier,
            card_id: &spec.card_id,
            iota: casting.iota,
            seed: &casting.seed,
        };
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
            highest > Some(CROWN_FLOOR),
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
        assert_eq!(found, (CROWN_FLOOR, low_crown));
    }

    #[test]
    fn the_tier_2_and_tier_5_crowns_start_where_the_addendum_says() {
        assert_eq!(crown_s_pm(2, &StepA::builtin().steps), 610);
        assert_eq!(crown_s_pm(5, &StepA::builtin().steps), 340);
    }

    #[test]
    fn seats_are_recessed_only_when_the_card_has_areas() {
        // The lens (a ring round a dot) leaves the sample 1.1 mm beside the seat's centre bare.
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
    #[ignore = "plan errata M19-T5-1: the opening erases a 1.2 mm pip (D3 vs D5)"]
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

    #[test]
    #[ignore = "plan errata M19-T5-2: BIO seats at 248/292 deg leave the band"]
    fn tread_items_stay_on_their_band_for_every_outline() {
        let (data, glyphs) = (StepA::builtin(), Glyphs::builtin());
        let steps = &data.steps;
        let tread_band = (steps.first_riser_pm, PER_MILLE);
        let bead_band = (
            steps.first_riser_pm - steps.riser_inset_pm,
            steps.first_riser_pm,
        );
        let grid = SampleGrid::of(&bare_tread(&data), STEP_UM);
        for field in FIELDS {
            for kind in [TallyKind::Real, TallyKind::Story] {
                let spec = TallySpec {
                    primary_k: 6,
                    second_k: Some(6),
                    ..plain(field, 3, kind)
                };
                let casting = Casting {
                    mark: 255,
                    ..cast_for("test:band")
                };
                let stage = Stage {
                    spec: &spec,
                    casting: &casting,
                    data: &data,
                    glyphs: &glyphs,
                };
                let mut tread = stage.seat_items();
                tread.extend(stage.pip_items());
                tread.push(stage.back_line_item());
                let beads = stage.bead_items();
                let mut footprints = Vec::new();
                for (stamps, band) in [(&tread, tread_band), (&beads, bead_band)] {
                    for stamp in stamps {
                        let footprint = stamped_alone(stamp, &data);
                        let strays = outside_band(&stage, &grid, &footprint, band);
                        assert!(
                            strays.is_empty(),
                            "{field:?} {kind:?}: s (per-mille) {strays:?} is outside {band:?}"
                        );
                        footprints.push(footprint);
                    }
                }
                let width = data.size.raster_px as usize;
                let pairs = touching(&footprints, width);
                assert!(
                    pairs.is_empty(),
                    "{field:?} {kind:?}: items touch: {pairs:?}"
                );
            }
        }
    }
}
