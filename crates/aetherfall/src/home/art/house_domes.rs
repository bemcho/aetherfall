//! The domed lanterns on the houses' roofs. The part `house-domes` holds a node for each, in three
//! levels, inside a ring of arched panes.
//!
//! - **Its shapes.** Domes of another copper or another height are other meshes of the same names.
//! - **Its panes.** They are windows of their house (`windows.rs`), which gives them their rooms and
//!   their evenings.
//! - **`gt_*`.** None fits: the template has no levels by distance.

use super::levels::{Family, Level};

/// The middle level's parts lie up to 7.5 cm beside the near one's and the far one's up to 13 cm
/// beside those, each less than a drawn point from here on at 1440 lines and a render scale of 2.
pub(super) const FAMILY: Family = Family {
    prefix: "house-dome-",
    meshes: &[
        ("near", Level::Near),
        ("middle", Level::Middle),
        ("far", Level::Far),
        ("pane", Level::Every),
    ],
    middle_from_m: 260.0,
    far_from_m: 460.0,
};
