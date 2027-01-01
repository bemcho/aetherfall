//! A jump: how it leaves the ground and goes through the air, and how the figure shows it.

use bevy::prelude::*;
use gt_collision::{Flown, RollDirection, StepLimits, Support};
use serde::Deserialize;

#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
use super::walker::wanted_way;
use super::{
    roll::{RollShow, Rolled},
    stone::Footing,
    walker::WalkRules,
};

/// How long the figure takes to come upright again from a jump on the spot.
const RISE_S: f32 = 0.6;

/// Give a round foot time to slide off a lip before declaring it stuck.
const OFF_A_RIM_S: f32 = 0.85;

/// In real metres and seconds, over level ground.
#[derive(Clone, Copy, Deserialize)]
pub(super) struct JumpRules {
    pub(super) height_m: f32,
    pub(super) seconds: f32,
    /// How fast the keys bend the way through the air.
    pub(super) bend_m_s2: f32,
    /// Reference descent for the stuck timer and the maximum drop of a fitted climb.
    pub(super) deepest_fall_m: f32,
    pub(super) roll_from_m: f32,
    terminal_m_s: f32,
}

impl JumpRules {
    fn take_off_m_s(&self) -> f32 {
        4. * self.height_m / self.seconds
    }

    pub(super) fn gravity_m_s2(&self) -> f32 {
        8. * self.height_m / (self.seconds * self.seconds)
    }

    /// Earliest time to recover a body caught motionless between surfaces.
    fn stuck_after_s(&self) -> f32 {
        let from_the_top_m = self.height_m + self.deepest_fall_m;
        let falls_s = (2. * from_the_top_m / self.gravity_m_s2()).sqrt();
        0.5 * self.seconds + falls_s + OFF_A_RIM_S
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Jump {
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    pub(super) may_grab: bool,
    /// Dropping or kicking backwards keeps the body facing the wall.
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    pub(super) from_grip: bool,
    /// Where the player wanted to go at the take-off, or by the last key held since. A wall can
    /// take the speed that shows it.
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    wanted_way: Option<Vec2>,
    pub(super) from: Vec3,
    peak_y: f32,
    pub(super) rises_m_s: f32,
    /// The level velocity as the keys want it to go on, whatever a wall takes of it meanwhile: over
    /// the top of the wall it is there again.
    level_m_s: Vec2,
    /// Outward speed from rolling off a lip. Steering along the edge must not cancel it.
    pushed_m_s: Vec2,
    /// Steering takes nobody beyond this.
    fastest_m_s: f32,
    flown_s: f32,
    still_s: f32,
    /// A roll asked for in the air waits for the ground.
    pub(super) then_rolls: Option<RollDirection>,
}

impl Jump {
    /// From feet that stand at `from` and go on at `velocity_m_s`, or at a walk where the keys mean
    /// `heading` and something holds the feet up.
    pub(super) fn new(from: Vec3, velocity_m_s: Vec2, heading: Vec2, rules: &WalkRules) -> Self {
        let is_held_up = heading != Vec2::ZERO && velocity_m_s.length() < rules.walk_m_s;
        Self {
            from,
            peak_y: from.y,
            #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
            may_grab: true,
            #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
            from_grip: false,
            #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
            wanted_way: wanted_way(heading, velocity_m_s),
            level_m_s: if is_held_up {
                heading * rules.walk_m_s
            } else {
                velocity_m_s
            },
            pushed_m_s: Vec2::ZERO,
            rises_m_s: rules.jump.take_off_m_s(),
            fastest_m_s: velocity_m_s.length().max(rules.walk_m_s),
            flown_s: 0.,
            still_s: 0.,
            then_rolls: None,
        }
    }

    /// A step off a ledge keeps the walker’s momentum without a takeoff impulse.
    pub(super) fn fall(from: Vec3, velocity_m_s: Vec2, rules: &WalkRules) -> Self {
        Self {
            rises_m_s: 0.,
            #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
            may_grab: false,
            ..Self::new(from, velocity_m_s, Vec2::ZERO, rules)
        }
    }

    /// Where the player wants to go: as the keys lead now, or without one as they did last.
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    pub(super) fn wanted_way(&self, heading: Vec2) -> Option<Vec2> {
        if heading == Vec2::ZERO {
            self.wanted_way
        } else {
            Some(heading)
        }
    }

    /// The closed room around it, as the car of a lift, has gone by `way`. Its start and its height
    /// are places in that room, so the way of the room is no part of the jump.
    pub(super) fn goes_along(&mut self, way: Vec3) {
        self.from += way;
        self.peak_y += way.y;
    }

    /// The level velocity after `seconds` of keys that mean `heading`, and the way of that time, in
    /// real metres. Without keys it stays `velocity_m_s`.
    pub(super) fn steer(
        &mut self,
        velocity_m_s: Vec2,
        heading: Vec2,
        rules: &WalkRules,
        seconds: f32,
    ) -> (Vec2, Vec2) {
        // S was the release command. Only subsequent steering can add speed.
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        let heading = if self.from_grip && self.flown_s == 0. {
            Vec2::ZERO
        } else {
            heading
        };
        let (from, to) = if heading == Vec2::ZERO {
            self.pushed_m_s = Vec2::ZERO;
            (velocity_m_s, velocity_m_s)
        } else {
            #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
            {
                self.wanted_way = Some(heading);
            }
            let (wanted, most) = (heading * self.fastest_m_s, rules.jump.bend_m_s2 * seconds);
            (self.level_m_s, self.level_m_s.move_towards(wanted, most))
        };
        self.level_m_s = to;
        (
            to + self.pushed_m_s,
            (from.midpoint(to) + self.pushed_m_s) * seconds,
        )
    }

    /// Both jumps and walk-offs sweep the whole body. Only a failed sweep,
    /// deep water or an actual trap can require recovery at the starting point.
    pub(super) fn fly(
        &mut self,
        solid: &impl Footing,
        feet: Vec3,
        way: Vec2,
        rules: &WalkRules,
        seconds: f32,
    ) -> Option<Flown> {
        let level = way / seconds;
        let velocity = Vec3::new(level.x, rules.scale.metres(self.rises_m_s), level.y);
        // Bound the integration cost even when the island has no floor below.
        let gravity = rules.scale.metres(
            rules
                .jump
                .gravity_m_s2()
                .min((rules.jump.terminal_m_s + self.rises_m_s).max(0.) / seconds),
        );
        let (body, limits) = (rules.body(), rules.limits());
        let sweep = |limits| solid.step_in_air(feet, velocity, gravity, seconds, body, limits);
        let mut flown = sweep(limits)?;
        // The ball that bridges cracks can find floor just beyond a step down. If the walk
        // cannot stand on the lip, sweep the same time again with closer support. One radius
        // still reaches the floor under a round foot on the steepest walkable slope (45°).
        if matches!(flown.support, Support::Floor { .. })
            && solid.step(flown.feet, Vec2::ZERO, body, limits).blocked
        {
            flown = sweep(StepLimits {
                down_m: limits.down_m.min(body.radius_m),
                ..limits
            })?;
        }
        // Include the apex between pictures. A ceiling cancels the rest of the rise.
        let mut high = feet.y.max(flown.feet.y);
        if !flown.met_roof && velocity.y > 0. && flown.velocity.y <= 0. {
            high = high.max(feet.y + velocity.y * velocity.y / (2. * gravity));
        }
        self.peak_y = self.peak_y.max(high);
        self.rises_m_s = rules.scale.real(flown.velocity.y);
        // A leaning wall can also turn a fall into sideways speed. Let the sweep resolve that
        // contact, then steer afresh instead of carrying the deflection past the wall or roof.
        if flown.met_wall || flown.met_roof {
            self.pushed_m_s = Vec2::ZERO;
        } else {
            self.pushed_m_s += push(level, flown.velocity.xz()) * rules.scale.real(1.);
        }
        self.flown_s += seconds - flown.seconds_left;
        match flown.support {
            Support::Air => {
                if flown.feet.y < feet.y {
                    self.still_s = 0.;
                } else {
                    self.still_s += seconds;
                }
                if self.flown_s > rules.jump.stuck_after_s() && self.still_s >= OFF_A_RIM_S {
                    return None;
                }
            }
            Support::Floor { .. } | Support::Wedged => {
                if flown.support == Support::Wedged {
                    // A round foot can settle between two lips without the
                    // whole body fitting. Stand across them instead of
                    // sending the walker all the way back to takeoff.
                    flown.feet = across_slot(solid, flown.feet, rules)?;
                    flown.support = Support::Floor { normal: Vec3::Y };
                }
                if solid.is_in_deep_water(flown.feet, limits) {
                    return None;
                }
                // Round away submillimetre variation in the ground sweep.
                let drop_mm = (rules.scale.real(self.peak_y - flown.feet.y) * 1000.).round();
                if drop_mm >= rules.jump.roll_from_m * 1000. {
                    self.then_rolls = Some(RollDirection::Forward);
                }
            }
        }
        Some(flown)
    }

    pub(super) fn flown_s(&self) -> f32 {
        self.flown_s
    }

    pub(super) fn descent_m(&self, ground: Vec3, rules: &WalkRules) -> f32 {
        rules.scale.real(self.peak_y - ground.y)
    }
}

/// Only two walkable, level rims within the footprint can carry the body.
/// A deep crevice or a body pinned against a wall still needs recovery.
fn across_slot(solid: &impl Footing, feet: Vec3, rules: &WalkRules) -> Option<Vec3> {
    let body = rules.body();
    let radius = body.radius_m;
    let tolerance = rules.scale.metres(0.002);
    for axis in [Vec3::X, Vec3::Z, Vec3::X + Vec3::Z, Vec3::X - Vec3::Z] {
        let side = axis.normalize() * radius;
        let rim = |offset| solid.step(feet + offset, Vec2::ZERO, body, rules.limits());
        let (a, b) = (rim(side), rim(-side));
        if a.blocked || b.blocked || (a.feet.y - b.feet.y).abs() > tolerance {
            continue;
        }
        let top = feet.with_y(a.feet.y.max(b.feet.y));
        if (0. ..=radius + tolerance).contains(&(top.y - feet.y)) && solid.is_clear(top, body) {
            return Some(top);
        }
    }
    None
}

/// What a face gave to the level velocity `wanted` that became `got`: only speed away from it. A wall
/// that takes speed gives none.
fn push(wanted: Vec2, got: Vec2) -> Vec2 {
    let away = (got - wanted).normalize_or_zero();
    away * (got.dot(away) - wanted.dot(away).max(0.)).max(0.)
}

/// One thing for each of the clips that show a jump. In the first two the figure is in the air.
#[derive(Clone, Copy)]
pub(super) struct Jumped<T> {
    pub(super) air: T,
    /// The legs go on. In step with the run clip.
    pub(super) run: T,
    pub(super) land: T,
}

impl<T> Jumped<T> {
    pub(super) fn map<U>(self, mut change: impl FnMut(T) -> U) -> Jumped<U> {
        Jumped {
            air: change(self.air),
            run: change(self.run),
            land: change(self.land),
        }
    }
}

/// How a jump lies over the figure's other clips: as a roll does, being in the air in the place of
/// the tumble and landing in the place of getting up.
#[derive(Default)]
pub(super) struct JumpShow {
    show: RollShow,
    /// 0 the legs of a jump on the spot, 1 those of the running jump.
    running: f32,
}

impl JumpShow {
    /// `share` of the air's clip is over, and the legs run by `running`, which they come to within
    /// `blend_s` where the jump shows already.
    pub(super) fn fly(&mut self, share: f32, running: f32, blend_s: f32, seconds: f32) {
        let most = if self.show.leaves() == 1. {
            1.
        } else {
            seconds / blend_s
        };
        self.running += (running - self.running).clamp(-most, most);
        self.show.tumble_on(share, seconds);
    }

    /// For somebody who stands where they came down: the knees give way and straighten.
    pub(super) fn land(&mut self, seconds: f32) {
        self.show.get_up(RISE_S, seconds);
    }

    /// For somebody who goes on in any way: the legs take up the ground at once.
    pub(super) fn go_on(&mut self, seconds: f32) {
        self.show.melt_away(seconds);
    }

    /// How much of the figure the jump leaves to the other clips.
    pub(super) fn leaves(&self) -> f32 {
        self.show.leaves()
    }

    pub(super) fn weights(&self) -> Jumped<f32> {
        let Rolled { tumble, rise } = self.show.weights();
        Jumped {
            air: tumble * (1. - self.running),
            run: tumble * self.running,
            land: rise,
        }
    }

    /// Where the clips of the air on the spot and of the landing are held, in seconds.
    pub(super) fn moments(&self, lengths_s: Jumped<f32>) -> Rolled<f32> {
        let at_s = self.show.moments(Rolled {
            tumble: lengths_s.air,
            rise: RISE_S,
        });
        Rolled {
            rise: at_s.rise / RISE_S * lengths_s.land,
            ..at_s
        }
    }
}
