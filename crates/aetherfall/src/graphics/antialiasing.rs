//! Which antialiasing a camera with the look draws with (Rock City's, and live Home's while its
//! golden light is on): the stored `game.gfx_aa` choice, made in Settings, Graphics. SMAA works on
//! one finished picture. TAA, the default, averages several frames: edges crawl much less under a
//! moving camera, but the picture is a little softer and can leave trails.

use std::fmt;

use bevy::prelude::*;
use gt_settings::{GameChoice, GameRow, GameRows, Settings};

use crate::{home::text::HomeText, present::register_scale_row};

/// The choice's key: `game.gfx_aa` in the settings file.
pub(super) const ANTIALIASING_SETTING: &str = "gfx_aa";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Antialiasing {
    Smaa,
    #[default]
    Taa,
}

/// Puts the "Antialiasing" row on the Settings Graphics tab, under Render scale. Rows show in the
/// order they are registered, so the order of the two systems is stated.
pub(crate) fn add_antialiasing_row(app: &mut App) {
    app.add_systems(
        Startup,
        register_antialiasing_row
            .after(register_scale_row)
            .run_if(resource_exists::<GameRows>)
            .run_if(resource_exists::<HomeText>),
    );
}

fn register_antialiasing_row(text: Res<HomeText>, mut rows: ResMut<GameRows>) {
    rows.register_graphics_row(antialiasing_row(&text))
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
}

fn antialiasing_row(text: &HomeText) -> GameRow {
    let choice = |antialiasing: Antialiasing| GameChoice {
        value: antialiasing.setting().to_owned(),
        label: text
            .line(&format!("antialiasing.choice.{}", antialiasing.setting()))
            .to_owned(),
    };
    GameRow {
        key: ANTIALIASING_SETTING.to_owned(),
        label: text.line("antialiasing.label").to_owned(),
        choices: Antialiasing::ALL.map(choice).to_vec(),
        default: Antialiasing::default().setting().to_owned(),
    }
}

/// A stored `game.gfx_aa` value that names no antialiasing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct UnknownAntialiasing(String);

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
    const ALL: [Self; 2] = [Self::Smaa, Self::Taa];

    fn setting(self) -> &'static str {
        match self {
            Self::Smaa => "smaa",
            Self::Taa => "taa",
        }
    }

    /// The antialiasing a stored `game.gfx_aa` value names; a missing one is the default.
    fn from_setting(value: Option<&str>) -> Result<Self, UnknownAntialiasing> {
        let Some(value) = value else {
            return Ok(Self::default());
        };
        Self::ALL
            .into_iter()
            .find(|antialiasing| antialiasing.setting() == value)
            .ok_or_else(|| UnknownAntialiasing(value.to_owned()))
    }
}

/// Reads the choice for as long as the game runs, and reports a value it does not know only once.
#[derive(Default)]
pub(super) struct AntialiasingReader {
    has_warned: bool,
}

impl AntialiasingReader {
    /// The choice the settings ask for. An unknown value is an error the first time, for the
    /// caller to warn of, and counts as the default from then on.
    pub(super) fn read(
        &mut self,
        settings: Option<&Settings>,
    ) -> Result<Antialiasing, UnknownAntialiasing> {
        let value = settings.and_then(|settings| settings.game_value(ANTIALIASING_SETTING));
        Antialiasing::from_setting(value).or_else(|unknown| {
            if self.take_the_warning() {
                Err(unknown)
            } else {
                Ok(Antialiasing::default())
            }
        })
    }

    /// Uses up the one warning: true for the call that gets it.
    fn take_the_warning(&mut self) -> bool {
        !std::mem::replace(&mut self.has_warned, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{Scratch, launch_app_with};

    #[test]
    fn the_stored_values_name_smaa_and_taa_and_a_missing_one_is_taa() {
        let table = [
            (None, Antialiasing::Taa),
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
    fn reading_an_unknown_value_reports_it_once_and_gives_taa_after() {
        let scratch = Scratch::new("antialiasing-one-warning");
        let line = format!("game.{ANTIALIASING_SETTING} = fxaa\n");
        std::fs::write(scratch.0.join("settings.txt"), line).expect("a settings file");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        let settings = app.world().get_resource::<Settings>();
        let mut reader = AntialiasingReader::default();

        assert_eq!(
            reader.read(settings),
            Err(UnknownAntialiasing("fxaa".to_owned()))
        );
        for _ in 0..2 {
            assert_eq!(reader.read(settings), Ok(Antialiasing::Taa));
        }
    }
}
