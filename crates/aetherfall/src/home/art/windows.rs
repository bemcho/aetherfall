//! The city's tall windows. The part `tall-windows` holds a node for each: the stone surround, the
//! bronze and the pane, near in three kinds of chipped stone.

use super::levels::{Family, Level};

mod evening;

/// The distances are a first choice: pictures decide both.
pub(super) const FAMILY: Family = Family {
    prefix: "tall-window-",
    meshes: &[
        ("near-a", Level::Near),
        ("near-b", Level::Near),
        ("near-c", Level::Near),
        ("middle", Level::Middle),
        ("far", Level::Far),
    ],
    middle_from_m: 45.0,
    far_from_m: 160.0,
};
