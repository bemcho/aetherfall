//! A jump: how it leaves the ground and goes through the air, and how the figure shows it.

use bevy::prelude::*;
use gt_collision::{Flown, RollDirection, StepLimits, Support};
use serde::Deserialize;

use super::{
    roll::{RollShow, Rolled},
    stone::Footing,
    walker::WalkRules,
};

/// How long the figure takes to come upright again from a jump on the spot.
const RISE_S: f32 = 0.6;

/// So long the round foot may roll off the rim of a drop. Whoever is in the air even longer hangs
/// there.
const OFF_A_RIM_S: f32 = 0.85;

/// In real metres and seconds, over level ground.
#[derive(Clone, Copy, Deserialize)]
pub(super) struct JumpRules {
    pub(super) height_m: f32,
    pub(super) seconds: f32,
    /// How fast the keys bend the way through the air.
    pub(super) bend_m_s2: f32,
    /// Whoever comes down deeper than this below the take-off is put back there.
    pub(super) deepest_fall_m: f32,
}

impl JumpRules {
    fn take_off_m_s(&self) -> f32 {
        4. * self.height_m / self.seconds
    }

    fn gravity_m_s2(&self) -> f32 {
        8. * self.height_m / (self.seconds * self.seconds)
    }

    /// How long a jump may take that ends as deep as it may: 2.1 s, where a free fall needs 1.23.
    fn longest_s(&self) -> f32 {
        let from_the_top_m = self.height_m + self.deepest_fall_m;
        let falls_s = (2. * from_the_top_m / self.gravity_m_s2()).sqrt();
        0.5 * self.seconds + falls_s + OFF_A_RIM_S
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Jump {
    pub(super) from: Vec3,
    rises_m_s: f32,
    /// The level velocity as the keys want it to go on, whatever a wall takes of it meanwhile: over
    /// the top of the wall it is there again.
    level_m_s: Vec2,
    /// Outward speed from rolling off a lip. Steering along the edge must not cancel it.
    pushed_m_s: Vec2,
    /// Steering takes nobody beyond this.
    fastest_m_s: f32,
    flown_s: f32,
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
            level_m_s: if is_held_up {
                heading * rules.walk_m_s
            } else {
                velocity_m_s
            },
            pushed_m_s: Vec2::ZERO,
            rises_m_s: rules.jump.take_off_m_s(),
            fastest_m_s: velocity_m_s.length().max(rules.walk_m_s),
            flown_s: 0.,
            then_rolls: None,
        }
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
        let (from, to) = if heading == Vec2::ZERO {
            self.pushed_m_s = Vec2::ZERO;
            (velocity_m_s, velocity_m_s)
        } else {
            let (wanted, most) = (heading * self.fastest_m_s, rules.jump.bend_m_s2 * seconds);
            (self.level_m_s, self.level_m_s.move_towards(wanted, most))
        };
        self.level_m_s = to;
        (
            to + self.pushed_m_s,
            (from.midpoint(to) + self.pushed_m_s) * seconds,
        )
    }

    /// Goes on from `feet` for `seconds`, covering `way` unless something stops it. Nothing if that
    /// leads too deep, as it does where there is no ground at all, or into a cleft between steep
    /// faces, where nobody can stand or walk, into deep water, or if it takes longer than any fall.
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
        let gravity = rules.scale.metres(rules.jump.gravity_m_s2());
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
        self.rises_m_s = rules.scale.real(flown.velocity.y);
        // A leaning wall can also turn a fall into sideways speed. Let the sweep resolve that
        // contact, then steer afresh instead of carrying the deflection past the wall or roof.
        if flown.met_wall || flown.met_roof {
            self.pushed_m_s = Vec2::ZERO;
        } else {
            self.pushed_m_s += push(level, flown.velocity.xz()) * rules.scale.real(1.);
        }
        self.flown_s += seconds - flown.seconds_left;
        let fallen_m = rules.scale.real(self.from.y - flown.feet.y);
        let can_go_on = match flown.support {
            Support::Air => self.flown_s <= rules.jump.longest_s(),
            Support::Floor { .. } => !solid.is_in_deep_water(flown.feet, rules.limits()),
            Support::Wedged => false,
        };
        (can_go_on && fallen_m <= rules.jump.deepest_fall_m).then_some(flown)
    }

    pub(super) fn flown_s(&self) -> f32 {
        self.flown_s
    }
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
