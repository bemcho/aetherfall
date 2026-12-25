//! The levels of the two rails the outermost planet of the sphere on the Weigh House rolls on.
//!
//! - **Its distance.** Each level is one mesh round the sphere's axis, and the distance is measured
//!   to the sphere's middle, 9 m over the rails.
//! - **The switch.** It follows the same rule as the sun's (`sun.rs`).
//! - **`gt_*`.** None fits: the template has no levels by distance.

use super::levels::{Family, Level};

/// The plain form lies within 3.6 cm of the near one.
const PLAIN_FROM_M: f32 = 126.0;
/// The nearest piece of the rails is this much nearer than their axis.
const REACH_M: f32 = 34.4;
const PLAIN_FROM_THE_AXIS_M: f32 = PLAIN_FROM_M + REACH_M;

/// There is no middle level, so the near one hands over to the far one.
pub(super) const FAMILY: Family = Family {
    prefix: "orbit-rails-",
    meshes: &[("near", Level::Near), ("far", Level::Far)],
    middle_from_m: PLAIN_FROM_THE_AXIS_M,
    far_from_m: PLAIN_FROM_THE_AXIS_M,
};

#[cfg(test)]
mod tests {
    use super::*;

    /// How far the cross bars under the rails reach in the city's model.
    const BARS_END_M: f32 = 34.35;

    #[test]
    fn the_plain_rails_begin_where_the_nearest_piece_is_past_their_distance() {
        let nearest_piece_m = FAMILY.far_from_m - BARS_END_M;
        let past_it_m = nearest_piece_m - PLAIN_FROM_M;

        assert!((0.0..0.5).contains(&past_it_m), "{past_it_m}");
    }
}
