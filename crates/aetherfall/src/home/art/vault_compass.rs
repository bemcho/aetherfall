//! The levels of the compass on the Compass Vault's roof: the whole wheel, each level in one mesh.
//!
//! - **Its distance** is measured to the wheel's middle, so the rim can be nearer by its radius,
//!   [`REACH_M`].
//! - **The switches.** Each lies past the place where all but one part in a thousand of the plainer
//!   form are off the near one by less than a drawn point is wide, at 1440 lines and a render scale
//!   of 2.
//! - **`gt_*`.** None fits: the template has no levels by distance.

use super::levels::{Family, Level};

/// From the wheel's middle to the foot of its stone rim.
const REACH_M: f32 = 26.3;
/// The middle form lies within 4.4 cm of the near one.
const MIDDLE_FROM_M: f32 = 154.0 + REACH_M;
/// The far form lies within 13.0 cm of it.
const FAR_FROM_M: f32 = 453.0 + REACH_M;

pub(super) const FAMILY: Family = Family {
    prefix: "vault-compass-",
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
    use bevy::math::Vec2;

    use super::*;

    /// Drawn points on a metre that is one metre away, at 1440 lines, a render scale of 2 and the
    /// Table's field of view of 45 degrees.
    const POINTS_A_METRE_AT_1_M: f32 = 3477.0;

    /// The foot of the rim from the wheel's middle, outwards and down, as measured on the model.
    const FARTHEST_PIECE_M: [f32; 2] = [26.2, -0.42];

    #[test]
    fn no_plainer_form_is_off_by_a_drawn_point_where_it_begins() {
        let reach_m = Vec2::from(FARTHEST_PIECE_M).length();

        for (from_m, off_m) in [(FAMILY.middle_from_m, 0.044), (FAMILY.far_from_m, 0.130)] {
            let points = off_m * POINTS_A_METRE_AT_1_M / (from_m - reach_m);

            assert!(points < 1.0, "from {from_m} m: {points}");
        }
    }
}
