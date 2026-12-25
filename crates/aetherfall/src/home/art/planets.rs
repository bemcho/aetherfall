//! The levels of the planets of the sphere on the Weigh House. `turning.rs` turns the nodes that
//! hold them.
//!
//! - **One name for many.** The ivory planet, its moon, the ringed planet with its hoop, and the
//!   wheels under it are all named `planet-LEVEL`: their levels agree about equally closely.
//! - **An older city.** Its planets are pieces of their rings' meshes, so they draw at every
//!   distance.
//! - **The switches.** They follow the same rule as the sun's (`sun.rs`).
//! - **`gt_*`.** None fits: the template has no levels by distance.

use super::levels::{Family, Level};

/// The hoop's levels agree least, within 1.6 cm and 2.3 cm.
pub(super) const FAMILY: Family = Family {
    prefix: "planet-",
    meshes: &[
        ("near", Level::Near),
        ("middle", Level::Middle),
        ("far", Level::Far),
    ],
    middle_from_m: 55.0,
    far_from_m: 135.0,
};
