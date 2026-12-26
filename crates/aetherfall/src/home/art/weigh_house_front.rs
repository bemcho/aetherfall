//! The levels of the front of the Weigh House: its three gates, six columns and the cornice, each
//! level in one mesh.
//!
//! - **Its distance** is measured to the middle of the front, so the nearest piece of a level can
//!   be nearer by as much as [`REACH_M`].
//! - **The switches.** Each lies past the place where all but one part in a thousand of the plainer
//!   form are off the near one by less than a drawn point is wide, at 1440 lines and a render scale
//!   of 2. The shafts decide the first, the cornice the second.
//! - **`gt_*`.** None fits: the template has no levels by distance.

use super::levels::{Family, Level};

/// From the middle of the front to its farthest piece, the foot of an outer column.
const REACH_M: f32 = 66.0;
/// The middle form lies within 7.7 cm of the near one.
const MIDDLE_FROM_M: f32 = 270.0 + REACH_M;
/// The far form lies within 23.2 cm of the near one.
const FAR_FROM_M: f32 = 810.0 + REACH_M;

pub(super) const FAMILY: Family = Family {
    prefix: "house-front-",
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

    /// The foot of an outer column from the middle of the front, as measured on the model.
    const FARTHEST_PIECE_M: [f32; 3] = [61.02, -22.0, 4.22];

    #[test]
    fn no_plainer_form_is_off_by_a_drawn_point_where_it_begins() {
        let reach_m = Vec3::from(FARTHEST_PIECE_M).length();

        for (from_m, off_m) in [(FAMILY.middle_from_m, 0.077), (FAMILY.far_from_m, 0.232)] {
            let points = off_m * POINTS_A_METRE_AT_1_M / (from_m - reach_m);

            assert!(points < 1.0, "from {from_m} m: {points}");
        }
    }
}
