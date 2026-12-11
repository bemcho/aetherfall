//! Conversions from simulation units to Bevy's world axes.

use af_sim::{LEN_PER_M, Len, Pos3};
use bevy::math::Vec3;

pub fn to_world(pos: Pos3) -> Vec3 {
    Vec3::new(metres(pos.x), metres(pos.alt), metres(pos.y))
}

pub fn lerp_world(prev: Pos3, now: Pos3, t: f32) -> Vec3 {
    to_world(prev).lerp(to_world(now), t)
}

pub fn metres(len: Len) -> f32 {
    len as f32 / LEN_PER_M as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn south_is_plus_z_and_altitude_is_up() {
        assert_eq!(
            to_world(Pos3 {
                x: -6_010_000,
                y: 10_000,
                alt: 4_600_000,
            }),
            Vec3::new(-601.0, 460.0, 1.0)
        );
    }

    #[test]
    fn a_view_is_placed_between_two_ticks() {
        let prev = Pos3 {
            x: -6_010_000,
            y: -10_000,
            alt: 4_600_000,
        };
        let now = Pos3 {
            x: -5_990_000,
            y: 10_000,
            alt: 4_620_000,
        };
        assert_eq!(lerp_world(prev, now, 0.0), to_world(prev));
        assert_eq!(lerp_world(prev, now, 1.0), to_world(now));
        assert_eq!(lerp_world(prev, now, 0.5), Vec3::new(-600.0, 461.0, 0.0));
    }
}
