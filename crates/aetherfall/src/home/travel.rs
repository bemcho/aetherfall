//! Fade timing between the Table and a match.

use std::time::Duration;

pub const FADE_LEG_MS: u32 = 1_500;
const FADE_LEG: Duration = Duration::from_millis(FADE_LEG_MS as u64);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Direction {
    ToMatch,
    ToHome,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Leg {
    OutOfHome,
    IntoMatch,
    OutOfResults,
    IntoHome,
}

#[derive(Default)]
pub struct Travel {
    leg: Option<Leg>,
    elapsed: Duration,
}

impl Travel {
    /// Starts a trip if both legs of any previous trip have finished.
    pub fn request(&mut self, direction: Direction) -> bool {
        if self.leg.is_some() {
            return false;
        }
        self.leg = Some(match direction {
            Direction::ToMatch => Leg::OutOfHome,
            Direction::ToHome => Leg::OutOfResults,
        });
        true
    }

    pub fn leg(&self) -> Option<Leg> {
        self.leg
    }

    pub fn alpha(&self) -> f32 {
        self.leg
            .map_or(0.0, |leg| fade_alpha(leg, self.elapsed.as_millis() as u32))
    }

    /// Advances by a virtual frame delta. Returns the direction once, when
    /// crossing the midpoint, even if the same frame finishes the trip.
    pub fn advance(&mut self, delta: Duration) -> Option<Direction> {
        let leg = self.leg?;
        self.elapsed = self.elapsed.saturating_add(delta);
        if self.elapsed < FADE_LEG {
            return None;
        }

        let (incoming, direction) = match leg {
            Leg::OutOfHome => (Leg::IntoMatch, Direction::ToMatch),
            Leg::OutOfResults => (Leg::IntoHome, Direction::ToHome),
            Leg::IntoMatch | Leg::IntoHome => {
                *self = Self::default();
                return None;
            }
        };

        self.elapsed -= FADE_LEG;
        if self.elapsed < FADE_LEG {
            self.leg = Some(incoming);
        } else {
            *self = Self::default();
        }
        Some(direction)
    }
}

pub fn fade_alpha(leg: Leg, elapsed_ms: u32) -> f32 {
    let progress = elapsed_ms.min(FADE_LEG_MS) as f32 / FADE_LEG_MS as f32;
    match leg {
        Leg::OutOfHome | Leg::OutOfResults => progress,
        Leg::IntoMatch | Leg::IntoHome => 1.0 - progress,
    }
}
