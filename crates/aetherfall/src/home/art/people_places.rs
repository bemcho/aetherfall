//! The levels of the benches, tables, play pieces, gazebos and the two railings by the water, one
//! family for pieces that can switch at one distance.
//!
//! - **The switches.** Each lies past the place where all but one part in a thousand of the plainer
//!   form are off the finer one by less than a drawn point is wide, at 1440 lines and a render
//!   scale of 2. Measured on every piece, both ways. The numbers stand in the tests.
//! - **Its distance** is measured to the piece's own middle, so its reach is counted in.
//! - **`gt_*`.** None fits: the template has no levels by distance.

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the pieces' nodes and the walk take it up next")
)]
mod motion;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the walk and the city's children take it up next")
)]
mod seats;

use super::levels::{Family, Level};

/// Benches, tables, swings, roundabouts, seesaws and the two railings.
pub(super) const FURNITURE: Family = three_levels("place-furniture-", 85.0, 200.0);
/// The slide and the climbing rocks. The slide's far form is coarse, so it waits for the city view.
pub(super) const CLIMBING: Family = three_levels("place-climbing-", 185.0, 1050.0);
/// The two gazebos, whose fine ironwork stands against the sky.
pub(super) const GAZEBO: Family = three_levels("place-gazebo-", 445.0, 500.0);

const fn three_levels(prefix: &'static str, middle_from_m: f32, far_from_m: f32) -> Family {
    Family {
        prefix,
        meshes: &[
            ("near", Level::Near),
            ("middle", Level::Middle),
            ("far", Level::Far),
        ],
        middle_from_m,
        far_from_m,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::art::levels::POINTS_A_METRE_AT_1_M;

    /// A piece, how far its middle form is off its near one, its far one off its middle one, and
    /// its farthest corner from its own middle.
    const MEASURED: [(&str, &Family, f32, f32, f32); 11] = [
        ("bench", &FURNITURE, 0.022, 0.047, 4.2),
        ("table", &FURNITURE, 0.006, 0.026, 3.6),
        ("swing", &FURNITURE, 0.016, 0.043, 7.7),
        ("roundabout", &FURNITURE, 0.013, 0.043, 3.9),
        ("seesaw", &FURNITURE, 0.013, 0.055, 4.7),
        ("deck railing", &FURNITURE, 0.010, 0.035, 5.1),
        ("quay railing", &FURNITURE, 0.011, 0.037, 17.4),
        ("slide", &CLIMBING, 0.028, 0.298, 13.1),
        ("climbing rock", &CLIMBING, 0.051, 0.087, 4.5),
        ("small gazebo", &GAZEBO, 0.064, 0.048, 12.6),
        ("large gazebo", &GAZEBO, 0.124, 0.096, 13.1),
    ];

    #[test]
    fn no_plainer_form_is_off_by_a_drawn_point_where_it_begins() {
        for (piece, family, middle_off_m, far_off_m, reach_m) in MEASURED {
            for (from_m, off_m) in [
                (family.middle_from_m, middle_off_m),
                (family.far_from_m, far_off_m),
            ] {
                let points = off_m * POINTS_A_METRE_AT_1_M / (from_m - reach_m);

                assert!(points < 1.0, "{piece} from {from_m} m: {points}");
            }
        }
    }
}
