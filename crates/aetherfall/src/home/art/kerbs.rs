//! The levels of the kerbs between the alleys and the bare rock. The part `island` holds them in
//! cells of 32 m, each as two meshes round the cell's middle: its stones, and one flat strip.
//!
//! - **Its names.** They end in the number of the cell.
//! - **No switch yet.** Both meshes always draw. The strip's top lies about 9 cm lower than the
//!   stones, mostly under the paving, so alone it shows no kerb at all. Once a city holds a raised
//!   strip, the two can take turns at the distance below.
//! - **Its distance.** It is measured to the middle of the cell. No cell is scaled, so it is the
//!   same for all.
//! - **`gt_*`.** None fits: the template has no levels by distance.

use super::levels::{Family, Level};

/// Every stone nearer than this is drawn as a stone.
const STONES_TO_M: f32 = 40.0;
/// A stone can lie this much nearer than the middle of its cell: half the cell's diagonal and a
/// little for its height. In r9 the farthest lies 22.74 m from it.
const REACH_OF_A_CELL_M: f32 = 22.8;
const STRIP_FROM_M: f32 = STONES_TO_M + REACH_OF_A_CELL_M;

/// There is no middle level, so the near one would hand over to the far one.
pub(super) const FAMILY: Family = Family {
    prefix: "kerb-",
    meshes: &[("near", Level::Every), ("far", Level::Every)],
    middle_from_m: STRIP_FROM_M,
    far_from_m: STRIP_FROM_M,
};

#[cfg(test)]
mod tests {
    use super::*;

    const CELL_M: f32 = 32.0;

    #[test]
    fn the_strip_begins_where_the_whole_cell_is_past_the_stones_distance() {
        let farthest_middle_m = STONES_TO_M + CELL_M.hypot(CELL_M) / 2.0;
        let past_it_m = FAMILY.far_from_m - farthest_middle_m;

        assert!((0.0..0.5).contains(&past_it_m), "{past_it_m}");
    }
}
