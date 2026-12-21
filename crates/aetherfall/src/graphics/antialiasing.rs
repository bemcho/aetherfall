//! Which antialiasing Rock City draws with: the stored `game.gfx_aa` choice. SMAA works on one
//! finished picture; TAA averages several frames, which stops edges crawling under a moving camera
//! but can leave trails, so it is a choice and not the default.

use std::fmt;

use bevy::log::warn;
use gt_settings::Settings;

/// The choice's key: `game.gfx_aa` in the settings file.
pub(super) const ANTIALIASING_SETTING: &str = "gfx_aa";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Antialiasing {
    #[default]
    Smaa,
    Taa,
}

/// A stored `game.gfx_aa` value that names no antialiasing.
#[derive(Clone, Debug, PartialEq, Eq)]
struct UnknownAntialiasing(String);

impl fmt::Display for UnknownAntialiasing {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(
            formatter,
            "the Antialiasing value {:?} is not smaa or taa",
            self.0
        )
    }
}

impl std::error::Error for UnknownAntialiasing {}

impl Antialiasing {
    /// The antialiasing a stored `game.gfx_aa` value names; a missing one is the default.
    fn from_setting(value: Option<&str>) -> Result<Self, UnknownAntialiasing> {
        match value {
            None => Ok(Self::default()),
            Some("smaa") => Ok(Self::Smaa),
            Some("taa") => Ok(Self::Taa),
            Some(other) => Err(UnknownAntialiasing(other.to_owned())),
        }
    }
}

/// Reads the choice for as long as the game runs, and warns once of a value it does not know.
#[derive(Default)]
pub(super) struct AntialiasingReader {
    has_warned: bool,
}

impl AntialiasingReader {
    /// The choice the settings ask for. An unknown value counts as the default.
    pub(super) fn read(&mut self, settings: Option<&Settings>) -> Antialiasing {
        let value = settings.and_then(|settings| settings.game_value(ANTIALIASING_SETTING));
        Antialiasing::from_setting(value).unwrap_or_else(|unknown| {
            if self.owes_a_warning() {
                warn!(
                    "Rock City graphics: {unknown}; it falls back to {:?}",
                    Antialiasing::default()
                );
            }
            Antialiasing::default()
        })
    }

    /// True the first time only.
    fn owes_a_warning(&mut self) -> bool {
        !std::mem::replace(&mut self.has_warned, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stored_values_name_smaa_and_taa_and_a_missing_one_is_smaa() {
        let table = [
            (None, Antialiasing::Smaa),
            (Some("smaa"), Antialiasing::Smaa),
            (Some("taa"), Antialiasing::Taa),
        ];

        for (value, expected) in table {
            assert_eq!(Antialiasing::from_setting(value), Ok(expected), "{value:?}");
        }
    }

    #[test]
    fn an_unknown_value_is_refused_by_name() {
        assert_eq!(
            Antialiasing::from_setting(Some("fxaa")),
            Err(UnknownAntialiasing("fxaa".to_owned()))
        );
    }

    #[test]
    fn an_unknown_value_owes_one_warning() {
        let mut reader = AntialiasingReader::default();

        assert!(reader.owes_a_warning());
        assert!(!reader.owes_a_warning());
    }
}
