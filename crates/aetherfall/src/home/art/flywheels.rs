//! The levels of the toothed wheel in each engine hall. The hall's node that turns
//! (`turning.rs`) holds them as its children, so they turn with it.
//!
//! - **An older city.** Its wheel is one mesh of another name, which draws at every distance.
//! - **`gt_*`.** None fits: the template has no levels by distance.

use super::levels::{Family, Level};

/// Of the wheel, 12.9 m across: the middle level lies within 2.4 cm of the near one, and the far
/// one within 2.6 cm of the middle one, but for one part in a thousand. From 90 m on, the first is
/// less than a drawn point at 1440 lines and a render scale of 2. From 180 m on, both together are.
pub(super) const FAMILY: Family = Family {
    prefix: "flywheel-",
    meshes: &[
        ("near", Level::Near),
        ("middle", Level::Middle),
        ("far", Level::Far),
    ],
    middle_from_m: 90.0,
    far_from_m: 180.0,
};
