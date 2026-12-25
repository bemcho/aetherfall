//! The levels of the sphere on the Weigh House: its sun, its planets, and the two rails the
//! outermost planet rolls on. `turning.rs` turns the nodes that hold them.
//!
//! - **One name for many.** The ivory planet, its moon, the ringed planet, its hoop and its wheels
//!   are all named `planet-LEVEL`: they are alike in size and in how closely their levels agree.
//! - **An older city.** Its sun and planets have other names, so they draw at every distance.
//! - **The switches.** Each lies where one part in a thousand of the simpler shape is as far off the
//!   finest one as a drawn point is wide, at 1440 lines and a render scale of 2.
//! - **`gt_*`.** None fits: the template has no levels by distance.

use super::levels::{Family, Level};

/// Of the sun, 12.3 m across: the middle level lies within 6.7 cm of the near one, the far one
/// within 10.3 cm of the middle one.
pub(super) const SUN: Family = Family {
    prefix: "sun-",
    meshes: &[
        ("near", Level::Near),
        ("middle", Level::Middle),
        ("far", Level::Far),
    ],
    middle_from_m: 240.0,
    far_from_m: 600.0,
};

/// Of the planets, up to 5.8 m across: the hoop's levels agree least, within 1.6 cm and 2.3 cm.
pub(super) const PLANETS: Family = Family {
    prefix: "planet-",
    meshes: &[
        ("near", Level::Near),
        ("middle", Level::Middle),
        ("far", Level::Far),
    ],
    middle_from_m: 55.0,
    far_from_m: 135.0,
};

/// The far form lies within 3.6 cm of the near one.
const PLAIN_RAILS_FROM_M: f32 = 126.0;
/// The rails are one mesh round the sphere's axis, which the distance is measured to; the nearest
/// piece of them is this much nearer.
const RAILS_REACH_M: f32 = 34.4;
const PLAIN_RAILS_FROM_THE_AXIS_M: f32 = PLAIN_RAILS_FROM_M + RAILS_REACH_M;

/// There is no middle level, so the near one hands over to the far one.
pub(super) const RAILS: Family = Family {
    prefix: "orbit-rails-",
    meshes: &[("near", Level::Near), ("far", Level::Far)],
    middle_from_m: PLAIN_RAILS_FROM_THE_AXIS_M,
    far_from_m: PLAIN_RAILS_FROM_THE_AXIS_M,
};
