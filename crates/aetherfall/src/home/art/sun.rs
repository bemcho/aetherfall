//! The levels of the sun in the sphere on the Weigh House. `turning.rs` turns the node that holds
//! them.
//!
//! - **An older city.** Its sun is a piece of the armillary's mesh, so it draws at every distance.
//! - **The switches.** Each lies where one part in a thousand of the simpler shape is as far off the
//!   finest one as a drawn point is wide, at 1440 lines and a render scale of 2.
//! - **`gt_*`.** None fits: the template has no levels by distance.

use super::levels::{Family, Level};

/// The sun is 12.3 m across. Its middle level lies within 6.7 cm of the near one, its far one within
/// 10.3 cm of the middle one.
pub(super) const FAMILY: Family = Family {
    prefix: "sun-",
    meshes: &[
        ("near", Level::Near),
        ("middle", Level::Middle),
        ("far", Level::Far),
    ],
    middle_from_m: 240.0,
    far_from_m: 600.0,
};
