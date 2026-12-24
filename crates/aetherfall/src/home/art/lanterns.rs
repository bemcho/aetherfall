//! The meshes of the city's lanterns. The part `stair-lanterns` holds three for a lantern and a
//! bracket; the upper part of a lantern also stands alone, on an old post.

use super::levels::{Family, Level};

pub(in crate::home) use super::levels::is_in_the_height_map;

/// The distances are a first choice: pictures decide both.
pub(super) const FAMILY: Family = Family {
    prefix: "stair-lantern-",
    meshes: &[
        ("near", Level::Near),
        ("middle", Level::Middle),
        ("far", Level::Far),
        ("head-near", Level::Near),
        ("head-middle", Level::Middle),
        ("head-far", Level::Far),
        ("bracket", Level::Every),
    ],
    middle_from_m: 45.0,
    far_from_m: 160.0,
};
