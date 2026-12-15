//! R140, M19 T5: measure the Horizon baseline after the D3 opening and closing.

use af_cards::use_row::{Area, Field};
use af_tally::data::{Glyphs, StepA};
use af_tally::glyph::{SYMBOL_GRID, corner_frame};
use af_tally::height::build_tally;
use af_tally::outline::{Frame, rho_um, unit_um};
use af_tally::raster::{HeightField, Region};
use af_tally::seed::cast;
use af_tally::sheet::{PLAYER_KEY, builtin_sheet_cards};
use af_tally::spec::{TallyKind, TallySpec};
use std::collections::BTreeSet;

fn baseline_samples(data: &StepA, glyphs: &Glyphs, raster: &HeightField) -> Vec<usize> {
    // The first PHY seat is off the raster rows. The glyph stays upright on the tread.
    let angle = data.placement.seats_mdeg[0];
    let radius = rho_um(Field::PHY, angle, &data.outline) * data.steps.tread_centre_pm / 1000;
    let seat = Frame {
        origin_um: unit_um(angle, radius),
        tangent_pm: (1000, 0),
        normal_pm: (0, 1000),
    };
    let side = data.seats.glyph_box_um;
    let (left, bottom) = corner_frame(&seat, (side, side)).origin_um;
    let [arc, line] = glyphs.areas[&Area::Horizon].strokes.as_slice() else {
        panic!("expected Horizon's arc and baseline");
    };
    let &[(start, y), (end, other_y)] = line.as_slice() else {
        panic!("expected a single baseline segment");
    };
    assert_eq!(y, other_y);
    assert!(start < end && arc.iter().all(|&(_, ay)| ay > y));

    // Keep the middle half, clear of the end caps and the recess rim.
    let x = |gx| left + i32::from(gx) * side / i32::from(SYMBOL_GRID.0 - 1);
    let trim = (x(end) - x(start)) / 4;
    let span = x(start) + trim..=x(end) - trim;
    let baseline = bottom + i32::from(y) * side / i32::from(SYMBOL_GRID.1 - 1);

    // SampleGrid centres the raster on (0, 0), with row zero at the back.
    let step = data.size.raster_step_um;
    let extent = |n: u32| (n as i32 - 1) * step / 2;
    let row = (extent(raster.height) - baseline + step / 2) / step;
    (0..raster.width)
        .filter(|&col| span.contains(&(col as i32 * step - extent(raster.width))))
        .map(|col| raster.index(col, row as u32))
        .collect()
}

#[test]
fn r140_phy_horizon_baseline_survives_settling_at_1500_um() {
    let data = StepA::builtin();
    assert_eq!(data.seats.glyph_stroke_um, 1500);
    let mut historical = data.clone();
    historical.seats.glyph_stroke_um = 1200;
    let glyphs = Glyphs::builtin();
    let mut bare = glyphs.clone();
    assert!(bare.areas.remove(&Area::Horizon).is_some());

    let spec = TallySpec {
        card_id: "test:phy-3".into(),
        kind: TallyKind::Real,
        field: Field::PHY,
        tier: 3,
        primary_k: 3,
        second_k: Some(2),
        areas: Some([Area::Horizon, Area::Planet, Area::People]),
        braid: None,
    };
    let cards = builtin_sheet_cards();
    let owner = cards.owner(PLAYER_KEY);
    let casting = cast(
        &owner,
        &spec.card_id,
        cards.day_known,
        &BTreeSet::new(),
        &data,
    );
    let build = |rules, drawings| build_tally(&spec, &casting, &owner, rules, drawings).raster;
    let control = build(&data, &bare);
    let original = build(&historical, &glyphs);
    let production = build(&data, &glyphs);

    let samples = baseline_samples(&data, &glyphs, &control);
    assert_eq!(samples.len(), 22, "2.2 mm span at 100 µm pitch");
    let floor = (data.steps.tread_z_um - data.seats.recess_um) / data.filters.round_to_um;
    for &at in &samples {
        assert_eq!(control.region[at], Region::Seat);
        assert_eq!(control.z[at], floor, "bare recess at index {at}");
    }
    let raised = |field: &HeightField| {
        samples
            .iter()
            .filter(|&&at| field.z[at] > control.z[at])
            .count()
    };
    let old = raised(&original);
    let new = raised(&production);
    let report = format!(
        "settled PHY Horizon baseline, {} samples raised above recess: 1200 µm = {old}, 1500 µm = {new}",
        samples.len()
    );
    println!("{report}");
    assert_eq!(old, 0, "{report}");
    assert_eq!(new, samples.len(), "{report}");
}
