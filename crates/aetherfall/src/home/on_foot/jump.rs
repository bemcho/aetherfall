//! A jump: how it leaves the ground and goes through the air, and how the figure shows it.

use bevy::prelude::*;
use gt_collision::{Flown, RollDirection, SolidMesh};
use serde::Deserialize;

use super::{
    roll::{RollShow, Rolled},
    walker::WalkRules,
};

/// How long the figure takes to come upright again from a jump on the spot.
const RISE_S: f32 = 0.6;

/// In real metres and seconds, over level ground.
#[derive(Clone, Copy, Deserialize)]
pub(super) struct JumpRules {
    pub(super) height_m: f32,
    pub(super) seconds: f32,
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
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Jump {
    pub(super) from: Vec3,
    rises_m_s: f32,
    /// Steering takes nobody beyond this.
    fastest_m_s: f32,
    lasts_s: f32,
    /// A roll asked for in the air waits for the ground.
    pub(super) then_rolls: Option<RollDirection>,
}

impl Jump {
    /// From feet that stand at `from` and go on at `velocity_m_s`.
    pub(super) fn new(from: Vec3, velocity_m_s: Vec2, rules: &WalkRules) -> Self {
        Self {
            from,
            rises_m_s: rules.jump.take_off_m_s(),
            fastest_m_s: velocity_m_s.length().max(rules.walk_m_s),
            lasts_s: 0.,
            then_rolls: None,
        }
    }

    /// The level velocity after `seconds` of keys that mean `heading`. Without keys it stays.
    pub(super) fn steer(
        &self,
        velocity_m_s: Vec2,
        heading: Vec2,
        rules: &WalkRules,
        seconds: f32,
    ) -> Vec2 {
        if heading == Vec2::ZERO {
            return velocity_m_s;
        }
        velocity_m_s.move_towards(heading * self.fastest_m_s, rules.speed_up_m_s2 * seconds)
    }

    /// Goes on from `feet` for `seconds`, covering `way` unless something stops it. Nothing if that
    /// leads too deep, as it does where there is no ground at all.
    pub(super) fn fly(
        &mut self,
        solid: &SolidMesh,
        feet: Vec3,
        way: Vec2,
        rules: &WalkRules,
        seconds: f32,
    ) -> Option<Flown> {
        let level = way / seconds;
        let flown = solid.step_in_air(
            feet,
            Vec3::new(level.x, rules.scale.metres(self.rises_m_s), level.y),
            rules.scale.metres(rules.jump.gravity_m_s2()),
            seconds,
            rules.body(),
            rules.limits(),
        )?;
        self.rises_m_s = rules.scale.real(flown.velocity.y);
        self.lasts_s += seconds - flown.seconds_left;
        let fallen_m = rules.scale.real(self.from.y - flown.feet.y);
        (fallen_m <= rules.jump.deepest_fall_m).then_some(flown)
    }

    pub(super) fn lasts_s(&self) -> f32 {
        self.lasts_s
    }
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
        self.show.tumble(share, seconds);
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
