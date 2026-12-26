//! The levels of the north arcade's bays: each bay with the piers it owns, each level in one mesh.
//!
//! - **Its distance** is measured to the middle of the bay, so its nearest piece can be nearer by
//!   as much as [`REACH_M`]. Every bay switches by itself.
//! - **The switches.** Each lies past the place where all but one part in a thousand of the plainer
//!   form are off the near one by less than a drawn point is wide, at 1440 lines and a render
//!   scale of 2. Measured on the 10 m bay and on six fitted ones, the widest (16.2 m)
//!   and the one with the longest coping among them; the largest gap stands here.
//! - **`gt_*`.** None fits: the template has no levels by distance.

use super::levels::{Family, Level};

/// From a bay's middle to its farthest corner, where the coping of a row's outermost bay runs on to
/// the end of the deck.
const REACH_M: f32 = 41.0;
/// The middle form lies within 5.0 cm of the near one.
const MIDDLE_FROM_M: f32 = 176.0 + REACH_M;
/// The far form lies within 9.8 cm of it.
const FAR_FROM_M: f32 = 345.0 + REACH_M;

pub(super) const FAMILY: Family = Family {
    prefix: "arcade-bay-",
    meshes: &[
        ("near", Level::Near),
        ("middle", Level::Middle),
        ("far", Level::Far),
    ],
    middle_from_m: MIDDLE_FROM_M,
    far_from_m: FAR_FROM_M,
};

#[cfg(test)]
mod tests {
    use bevy::math::Vec3;

    use super::*;

    /// Drawn points on a metre that is one metre away, at 1440 lines, a render scale of 2 and the
    /// Table's field of view of 45 degrees.
    const POINTS_A_METRE_AT_1_M: f32 = 3477.0;

    /// From the middle of the bay whose coping runs on farthest to that coping's end, half of the
    /// tallest bay's height, and half of the deck with the coping.
    const FARTHEST_CORNER_M: [f32; 3] = [38.4, 11.6, 3.9];

    #[test]
    fn no_plainer_form_is_off_by_a_drawn_point_where_it_begins() {
        let reach_m = Vec3::from(FARTHEST_CORNER_M).length();

        for (from_m, off_m) in [(FAMILY.middle_from_m, 0.050), (FAMILY.far_from_m, 0.098)] {
            let points = off_m * POINTS_A_METRE_AT_1_M / (from_m - reach_m);

            assert!(points < 1.0, "from {from_m} m: {points}");
        }
    }
}
