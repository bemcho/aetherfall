//! The pinned raster hashes of the golden set and of the sheet's cells (ADD L722; A9, A12), and
//! the check that the filters have settled on every golden Tally (ADD 5.6 check 5, L754).

use af_tally::GENERATOR_VERSION;
use af_tally::data::{Glyphs, StepA};
use af_tally::raster::{raster_hash, settle};
use af_tally::sheet::{Cell, PLAYER_KEY, builtin_sheet_cards, cast_card, cast_sheet, golden_set};

/// The 64 golden Tallies, all cast with the sheet's player key.
fn golden_cells() -> Vec<Cell> {
    let (cards, data, glyphs) = (builtin_sheet_cards(), StepA::builtin(), Glyphs::builtin());
    let owner = cards.owner(PLAYER_KEY);
    golden_set()
        .iter()
        .map(|card| cast_card(card, &owner, cards.day_known, &data, &glyphs))
        .collect()
}

/// `<name> <16 hex digits>` for the golden set, then for the sheet's cells.
fn golden_lines() -> Vec<String> {
    let sheet = cast_sheet(
        &builtin_sheet_cards(),
        &StepA::builtin(),
        &Glyphs::builtin(),
    );
    golden_cells()
        .iter()
        .chain(&sheet)
        .map(|cell| format!("{} {:016x}", cell.name, raster_hash(&cell.tally.raster)))
        .collect()
}

#[test]
fn golden_rasters_match_their_pins() {
    let (generator, expected) =
        af_sim::trace::read_fixture(include_str!("fixtures/rasters_v1.hashes")).unwrap();
    assert_eq!(
        generator, GENERATOR_VERSION,
        "generator changed: re-pin under A9 in its own commit"
    );
    af_sim::trace::assert_lines_match(&expected, &golden_lines());
}

#[test]
fn a_second_filter_pass_moves_no_height_more_than_two_units() {
    let data = StepA::builtin();
    let tolerance = data.filters.settle_tolerance_um / data.filters.round_to_um;
    for cell in golden_cells() {
        let mut again = cell.tally.raster.clone();
        settle(&mut again, &data.filters, data.size.raster_step_um);
        let moved = cell
            .tally
            .raster
            .z
            .iter()
            .zip(&again.z)
            .map(|(before, after)| (before - after).abs())
            .max()
            .expect("a raster has samples");
        assert!(
            moved <= tolerance,
            "{}: a second filter pass moved a height by {moved} units",
            cell.name
        );
    }
}

#[test]
#[ignore]
fn record_rasters_v1() {
    af_sim::trace::print_recording("rasters_v1.hashes", &golden_lines());
}
