//! How riders keep a piece moving and bring it to rest. A piece moves by itself; whoever sits on it
//! only shoves.

use super::{Equipment, Piece};

/// What a child on a swing adds as it passes the lowest place forward. With what the air takes, it
/// ends at about 40 degrees.
const SWING_KICK_RAD_S: f32 = 0.3;
/// What its feet take away each time it passes the ground.
const SWING_BRAKE_RAD_S: f32 = 0.4;
/// Whoever swings beside another begins so much later, so that the two do not go as one.
const NEXT_SWING_LATER_S: f32 = 0.7;
const SEESAW_PUSH_RAD_S: f32 = 0.9;
const SEESAW_EVERY_S: f32 = 1.4;
const ROUND_PUSH_RAD_S: f32 = 0.3;
const ROUND_EVERY_S: f32 = 1.2;
/// Children push a roundabout up to this speed: once round in about 5 seconds.
const ROUND_WANTED_RAD_S: f32 = 1.2;
/// A push that takes a roundabout a tenth of the way round.
const NUDGE_RAD_S: f32 = 0.3;
const NUDGE_EVERY_S: f32 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Swing,
    Seesaw,
    Roundabout,
}

/// The shoves of one ride on one piece.
#[derive(Debug)]
pub(super) struct Shoves {
    kind: Kind,
    piece: Piece,
    /// None before this.
    next_s: f32,
    /// The way of the next push of a seesaw: 1 lifts its seat 1.
    lifts: f32,
    swing: Pass,
}

impl Shoves {
    /// Those on the `number`th piece of a play, from `clock_s` on.
    pub fn on(kind: Kind, piece: Piece, number: u8, clock_s: f32) -> Self {
        Self {
            kind,
            piece,
            next_s: clock_s + NEXT_SWING_LATER_S * f32::from(number),
            lifts: 1.0,
            swing: Pass::default(),
        }
    }

    pub fn piece(&self) -> Piece {
        self.piece
    }

    /// What the riders do at `clock_s` to keep it moving.
    pub fn keep_up(&mut self, equipment: &mut impl Equipment, clock_s: f32) {
        let speed_rad_s = equipment.speed_rad_s(self.piece);
        let passes = self.swing.passes_the_ground(speed_rad_s);
        if clock_s < self.next_s {
            self.swing.is_due |= passes;
            return;
        }
        match self.kind {
            Kind::Swing if passes && speed_rad_s >= 0.0 => {
                equipment.shove(self.piece, SWING_KICK_RAD_S);
            }
            Kind::Swing => {}
            Kind::Seesaw => {
                equipment.shove(self.piece, SEESAW_PUSH_RAD_S * self.lifts);
                self.lifts = -self.lifts;
                self.next_s = clock_s + SEESAW_EVERY_S;
            }
            Kind::Roundabout => {
                if speed_rad_s < ROUND_WANTED_RAD_S {
                    equipment.shove(self.piece, ROUND_PUSH_RAD_S);
                }
                self.next_s = clock_s + ROUND_EVERY_S;
            }
        }
    }

    /// Slows it down at the end of a ride. A seesaw and a roundabout come to rest alone.
    pub fn slow_down(&mut self, equipment: &mut impl Equipment) {
        let speed_rad_s = equipment.speed_rad_s(self.piece);
        let passes = self.swing.passes_the_ground(speed_rad_s);
        if self.kind == Kind::Swing && passes {
            let braked = speed_rad_s.abs().min(SWING_BRAKE_RAD_S);
            equipment.shove(self.piece, -braked.copysign(speed_rad_s));
        }
    }

    /// Moves a roundabout on that has stopped where somebody has no room to step down.
    pub fn nudge(&mut self, equipment: &mut impl Equipment, clock_s: f32) {
        if clock_s >= self.next_s {
            equipment.shove(self.piece, NUDGE_RAD_S);
            self.next_s = clock_s + NUDGE_EVERY_S;
        }
    }
}

/// Finds the moment a swing passes its lowest place: there it is fastest. The angle is the
/// piece's own.
#[derive(Debug)]
struct Pass {
    last_rad_s: f32,
    /// Whether it has yet to pass on this way.
    is_due: bool,
}

impl Default for Pass {
    fn default() -> Self {
        Self {
            last_rad_s: 0.0,
            is_due: true,
        }
    }
}

impl Pass {
    /// Whether it has passed since the last picture. One that hangs still counts as passing.
    fn passes_the_ground(&mut self, speed_rad_s: f32) -> bool {
        let last_rad_s = std::mem::replace(&mut self.last_rad_s, speed_rad_s);
        self.is_due |= speed_rad_s == 0.0 || speed_rad_s * last_rad_s < 0.0;
        let hangs_still = speed_rad_s == 0.0 && last_rad_s == 0.0;
        let has_passed = self.is_due && (hangs_still || speed_rad_s.abs() < last_rad_s.abs());
        self.is_due &= !has_passed;
        has_passed
    }
}
