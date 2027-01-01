//! A pair of inward-opening leaves. The same hinge positions drive the
//! artwork and the moving solids used by the walker, camera and ragdoll.
use bevy::prelude::*;

use super::MovingBox;

// The measured open passages put each panel square to its frame.
const OPEN: f32 = std::f32::consts::FRAC_PI_2;
const SWING_S: f32 = 0.6;
const WAIT_S: f32 = 2.;
const HALF_DEPTH: f32 = 0.11;
const APPROACH: f32 = 12.;
const LEAVE: f32 = 15.;

#[derive(Clone, Copy, Debug)]
pub(in crate::home) struct Doorway {
    /// Midpoint at floor height in world coordinates, in city units.
    pub sill: Vec3,
    /// Horizontal unit vector pointing into the room.
    pub inward: Vec3,
    /// Distance between pivots and height above the floor, in city units.
    pub width: f32,
    pub height: f32,
}

impl Doorway {
    fn across(self) -> Vec3 {
        Vec3::Y.cross(self.inward)
    }

    fn distance(self, feet: Vec3) -> f32 {
        let delta = feet - self.sill;
        // A person on the stair above or on another storey cannot call it.
        if delta.y >= self.height || delta.y < -4. {
            return f32::INFINITY;
        }
        let past = (delta.dot(self.across()).abs() - self.width * 0.5).max(0.);
        past.hypot(delta.dot(self.inward))
    }

    /// Closest approach during this opening arc, including between frames.
    /// From the pivot the closest segment points at the person, clamped
    /// to the arc. Always let a leaf move away from somebody touching it.
    fn in_swing(self, feet: Vec3, from: f32, to: f32) -> bool {
        if self.distance(feet) > self.width * 0.5 + 2. {
            return false;
        }
        let delta = feet - self.sill;
        let inside = delta.dot(self.inward);
        let length = self.width * 0.5;
        [-1., 1.].into_iter().any(|sign| {
            let across = length - sign * delta.dot(self.across());
            let closest = inside.atan2(across).clamp(from, to);
            let arm = Vec2::from_angle(closest);
            let point = Vec2::new(across, inside);
            let on_leaf = arm * point.dot(arm).clamp(0., length);
            closest > from && point.distance(on_leaf) < 1.05 + HALF_DEPTH
        })
    }
}

#[derive(Default)]
pub(in crate::home) struct HingedDoor {
    progress: f32,
    away_s: f32,
    opening: bool,
    spin: f32,
}

impl HingedDoor {
    /// A resident can call from a waiting place beyond the sweep of the leaves.
    pub fn request_open(&mut self) {
        self.opening = true;
        self.away_s = 0.;
    }

    pub fn is_open(&self) -> bool {
        self.progress >= 1.
    }

    pub fn is_shut(&self) -> bool {
        self.progress <= 0.
    }

    pub fn angular_speed(&self) -> f32 {
        self.spin
    }

    pub fn angle_rad(&self) -> f32 {
        let t = self.progress;
        OPEN * t * t * (3. - 2. * t)
    }

    /// True when the boxes need publishing, including the frame that
    /// brings their velocities to zero. A stopped clock never moves a door.
    pub fn step(&mut self, door: Doorway, feet: &[Vec3], dt: f32) -> bool {
        let previous_spin = self.spin;
        self.spin = 0.;
        if dt <= 0. {
            return previous_spin != 0.;
        }
        let distance = feet
            .iter()
            .map(|&at| door.distance(at))
            .fold(f32::INFINITY, f32::min);
        // Long leaves need room for their tips as well as the approach.
        let reach = door.width * 0.5;
        if distance <= APPROACH + reach {
            self.request_open();
        }
        if distance > LEAVE + reach {
            self.away_s += dt;
            self.opening &= self.away_s < WAIT_S;
        } else {
            self.away_s = 0.;
        }

        let old = self.progress;
        let before = self.angle_rad();
        let delta = dt / SWING_S;
        self.progress = (old + if self.opening { delta } else { -delta }).clamp(0., 1.);
        let after = self.angle_rad();
        if after > before && feet.iter().any(|&at| door.in_swing(at, before, after)) {
            self.progress = old;
        } else {
            self.spin = (after - before) / dt;
        }
        self.progress != old || previous_spin != self.spin
    }

    /// Local X runs along a panel, local Z through its thickness. The
    /// negative jamb comes first along Y cross inward, then the positive.
    pub fn leaves(&self, door: Doorway) -> [MovingBox; 2] {
        let half = Vec3::new(door.width * 0.25, door.height * 0.5, HALF_DEPTH);
        let yaw = door.inward.x.atan2(door.inward.z);
        [-1., 1.].map(|sign| {
            let pivot = door.sill + Vec3::Y * half.y + door.across() * (sign * door.width * 0.5);
            let rotation = Quat::from_rotation_y(yaw + sign * self.angle_rad());
            let arm = rotation * Vec3::X * (-sign * half.x);
            let spin_rad_s = sign * self.spin;
            MovingBox {
                placed: Transform::from_translation(pivot + arm).with_rotation(rotation),
                half,
                velocity: Vec3::Y.cross(arm) * spin_rad_s,
                spin_rad_s,
                carries: false,
            }
        })
    }
}
