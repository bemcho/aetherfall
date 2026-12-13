//! Helpers the unit tests share: one owner, castings by card id, samples by position.

use crate::data::StepA;
use crate::glyph::SampleGrid;
use crate::raster::HeightField;
use crate::seed::{Casting, LedgerId, Owner, ProfileKey, cast};
use af_sim::ids::Faction;
use std::collections::BTreeSet;

const DAY_KNOWN: u16 = 10;

/// The owner of the sheet's fixture and of the seed tests.
pub fn owner() -> Owner {
    Owner {
        profile: ProfileKey {
            high: 0x0123_4567_89AB_CDEF,
            low: 0xFEDC_BA98_7654_3210,
        },
        ledger: LedgerId(42),
        faction: Faction::Tidewardens,
    }
}

/// The casting of `card_id` for [`owner`], the first of its serials.
pub fn cast_for(card_id: &str) -> Casting {
    cast(
        &owner(),
        card_id,
        DAY_KNOWN,
        &BTreeSet::new(),
        &StepA::builtin(),
    )
}

/// The index of the sample nearest to a position in µm.
pub fn index_at_um(field: &HeightField, (x_um, y_um): (i32, i32), step_um: i32) -> usize {
    let grid = SampleGrid::of(field, step_um);
    let col = (x_um - grid.x0_um + step_um / 2).div_euclid(step_um);
    let row = (grid.y0_um - y_um + step_um / 2).div_euclid(step_um);
    field.index(col as u32, row as u32)
}
