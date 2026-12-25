//! The levels of the top of the Weigh House: the posts round its floor, the starred belt round the
//! sphere and the wall of its drum. Each is a near form and a plain one.
//!
//! - **Its distance.** Each level is one mesh round the sphere's axis, and the distance is measured
//!   to a place on that axis, so the nearest piece of a level is nearer by its reach.
//! - **The switches.** Each lies past the place where all but one part in a thousand of the plain
//!   form are off the near one by less than a drawn point is wide, at 1440 lines and a render scale
//!   of 2.
//! - **`gt_*`.** None fits: the template has no levels by distance.

use super::levels::{Family, Level};

/// The plain posts lie within 2.9 cm of the near ones, the plain belt within 2.9 cm.
const PLAIN_POSTS_AND_BELT_FROM_M: f32 = 150.0;
/// The plain wall lies within 5.9 cm of the near one.
const PLAIN_WALL_FROM_M: f32 = 280.0;

/// The twelve posts of the rail.
pub(super) const POSTS: Family = two_levels("top-post-", PLAIN_POSTS_AND_BELT_FROM_M);
/// The belt that turns with the arches.
pub(super) const BELT: Family = two_levels("starred-belt-", PLAIN_POSTS_AND_BELT_FROM_M);
/// The twenty bays of the drum and the cornice over them.
pub(super) const WALL: Family = two_levels("drum-wall-", PLAIN_WALL_FROM_M);

/// There is no middle level, so the near one hands over to the far one.
const fn two_levels(prefix: &'static str, plain_from_m: f32) -> Family {
    Family {
        prefix,
        meshes: &[("near", Level::Near), ("far", Level::Far)],
        middle_from_m: plain_from_m,
        far_from_m: plain_from_m,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Drawn points on a metre that is one metre away, at 1440 lines, a render scale of 2 and the
    /// Table's field of view of 45 degrees.
    const POINTS_A_METRE_AT_1_M: f32 = 3477.0;

    #[test]
    fn no_plain_form_is_off_by_a_drawn_point_where_it_begins() {
        // The family, how far its plain form is off, and how much nearer than the place on the axis
        // its nearest piece can be.
        for (family, off_m, reach_m) in [
            (POSTS, 0.029, 34.0),
            (BELT, 0.029, 31.0),
            (WALL, 0.059, 46.0),
        ] {
            let nearest_piece_m = family.far_from_m - reach_m;
            let points = off_m * POINTS_A_METRE_AT_1_M / nearest_piece_m;

            assert!(points < 1.0, "{}: {points}", family.prefix);
        }
    }
}
