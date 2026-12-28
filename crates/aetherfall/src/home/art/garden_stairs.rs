//! The levels of the three stairs in the banks of the west side: each stone, post and rail in one
//! mesh, and the joined body of a stair, which always draws.
//!
//! - **The switches.** Each lies past the place where all but one part in a thousand of the plainer
//!   form are off the finer one by less than a drawn point is wide, at 1440 lines and a render
//!   scale of 2. Measured on all three stairs; the largest gap stands here.
//! - **Its distance** is measured to each piece, so its nearest corner is nearer by [`REACH_M`].
//! - **`gt_*`.** None fits: the template has no levels by distance.

use super::levels::{Family, Level};

/// From a piece's middle to its farthest corner.
const REACH_M: f32 = 3.6;
/// The middle form lies within 2.5 cm of the near one.
const MIDDLE_FROM_M: f32 = 88.0 + REACH_M;
/// The far form lies within 3.5 cm of it.
const FAR_FROM_M: f32 = 123.0 + REACH_M;

pub(super) const FAMILY: Family = Family {
    prefix: "garden-stair-",
    meshes: &[
        ("near", Level::Near),
        ("middle", Level::Middle),
        ("far", Level::Far),
        ("body", Level::Every),
    ],
    middle_from_m: MIDDLE_FROM_M,
    far_from_m: FAR_FROM_M,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::art::levels::POINTS_A_METRE_AT_1_M;

    #[test]
    fn no_plainer_form_is_off_by_a_drawn_point_where_it_begins() {
        for (from_m, off_m) in [(FAMILY.middle_from_m, 0.025), (FAMILY.far_from_m, 0.035)] {
            let points = off_m * POINTS_A_METRE_AT_1_M / (from_m - REACH_M);

            assert!(points < 1.0, "from {from_m} m: {points}");
        }
    }
}
