//! The domed lanterns on the houses' roofs. The part `house-domes` holds a node for each, in three
//! levels, inside a ring of arched panes.
//!
//! - **Its shapes.** Domes of another copper or another height are other meshes of the same names.
//! - **Its panes.** They are windows of their house (`windows.rs`), which gives them their rooms and
//!   their evenings.
//! - **`gt_*`.** None fits: the template has no levels by distance.

use super::levels::{Family, Level};

/// Of the full-size dome, 7.7 m from its middle to its rim, low or steep: the middle level's parts lie
/// within 8.5 cm of the near one's, and the far one's within 13.5 cm of those, but for one part in a
/// thousand. That is less than a drawn point from here on at 1440 lines and a render scale of 2.
pub(super) const FAMILY: Family = Family {
    prefix: "house-dome-",
    meshes: &[
        ("near", Level::Near),
        ("middle", Level::Middle),
        ("far", Level::Far),
        ("pane", Level::Every),
    ],
    middle_from_m: 300.0,
    far_from_m: 480.0,
};
