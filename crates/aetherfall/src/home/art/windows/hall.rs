//! The Weigh House's hall behind the glass of its three gates, drawn by `city_hall.wesl`.
//!
//! - **One hall.** The gates' glass lies in one plane, so all three show the same box. Two parts of
//!   the city hold it, whose heights differ: [`tag_of_node`] tells the shader which of them a pane
//!   belongs to.
//! - **Its hour.** A public hall: its lamps come on at dusk as one and burn until the morning. By
//!   day it has the daylight of the windows' rooms.
//! - **Without it.** A city that lists no drawings of the hall leaves the gates their glowing glass.

use bevy::{mesh::MeshTag, prelude::*};

use super::{
    LAMP_VECTORS, Lamps, daylight_in_rooms,
    evening::{Hour, Pace, Span},
};

/// The model's name for the glass of the gates.
pub(super) const GLASS: &str = "Weigh House | Hall glass";
pub(super) const LIT: &str = "modules/maps/weigh-house-hall-lit.ktx2";
pub(super) const DAY: &str = "modules/maps/weigh-house-hall-day.ktx2";
/// What makes `city_window.wesl` draw the hall in a room's stead.
pub(super) const SHADER_DEF: &str = "HALL";

/// The parts that hold the glass, in the order of `FLOOR_AT` in the shader. That table goes by the
/// parts' heights in the city: a city that moves one has to move its number there too.
pub(super) const PARTS: [&str; 2] = ["meridian-great-doors", "weigh-house"];

/// What a value of 1 in the drawings shines with, in cd/m²: a first choice, pictures decide both.
const LIT_CD_M2: f32 = 960.0;
const DAY_CD_M2: f32 = 312.0;

/// From early in the dusk until late in the dawn, past the end of the day: sooner out, the hall would
/// stand black before the daylight fills it.
const BURNING: Span = Span {
    on: 184.0,
    out: 280.0,
    pace: Pace {
        coming_up: 4.0,
        going_out: 8.0,
    },
};

/// The tag of a pane under the node of one of the [`PARTS`].
pub(super) fn tag_of_node(name: &str) -> Option<MeshTag> {
    let part = PARTS.iter().position(|&part| part == name)?;
    Some(MeshTag::new(u32::try_from(part).expect("one of two")))
}

/// The gates' glass with the hall behind it: neither its amber picture nor its own glow is seen.
pub(super) fn clear_glass(material: &StandardMaterial) -> StandardMaterial {
    StandardMaterial {
        base_color_texture: None,
        emissive: LinearRgba::BLACK,
        emissive_texture: None,
        ..material.clone()
    }
}

pub(super) fn lamps_at(hour: Hour) -> Lamps {
    Lamps {
        shares: [Vec4::splat(BURNING.share(hour)); LAMP_VECTORS],
        lit_cd_m2: LIT_CD_M2,
        day_cd_m2: DAY_CD_M2 * daylight_in_rooms(hour),
    }
}
