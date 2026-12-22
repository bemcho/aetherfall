//! How far Home's weather has gone from fair (0) to the storm (1): one number for everything that
//! follows it. The cloud sea draws it (`sea.rs`), and nothing of the sky is needed to read it.
//! It is 0 in play. `--agent-playtest` moves it by hand.

use bevy::prelude::*;

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::home) struct Storm(f32);

impl Storm {
    /// The storm at `share`, held between fair (0) and full (1).
    pub(in crate::home) fn at(share: f32) -> Self {
        Self(share.clamp(0.0, 1.0))
    }

    pub(in crate::home) fn share(self) -> f32 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_weather_starts_fair_and_stays_between_fair_and_full() {
        assert_eq!(Storm::default().share(), 0.0);
        assert_eq!(Storm::at(0.4).share(), 0.4);
        assert_eq!(Storm::at(-1.0).share(), 0.0);
        assert_eq!(Storm::at(7.0).share(), 1.0);
    }
}
