//! Whether Home's camera leaves out what stands wholly behind houses and rock (Bevy's occlusion
//! culling): the Game tab's "Skip hidden things" row, stored as `game.gfx_skip_hidden`, On by
//! default. The graphics card does the leaving out, so a card that cannot draws everything. Bevy sees
//! to that by itself, and nothing here knows of it: the log names the choice, not what is left out.

use std::fmt;

use bevy::prelude::*;
use gt_settings::{GameChoice, GameRow, GameRows, Settings, SettingsSystems};

use super::antialiasing::{ChoiceReader, StoredChoice};
use crate::home::text::HomeText;

/// The choice's key: `game.gfx_skip_hidden` in the settings file.
pub(super) const SKIP_HIDDEN_SETTING: &str = "gfx_skip_hidden";

/// The system that registers the row. The Game tab gives it its place.
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) struct RegisterSkipHiddenRow;

/// Whether hidden things are left out, as the player chose.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum SkipHidden {
    #[default]
    On,
    Off,
}

/// A stored `game.gfx_skip_hidden` value that is neither `on` nor `off`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct UnknownSkipHidden(String);

impl fmt::Display for UnknownSkipHidden {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(
            formatter,
            "the Skip hidden things value {:?} is not on or off",
            self.0
        )
    }
}

impl std::error::Error for UnknownSkipHidden {}

impl SkipHidden {
    const ALL: [Self; 2] = [Self::On, Self::Off];

    /// The value the settings file stores.
    fn stored(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Off => "off",
        }
    }
}

impl StoredChoice for SkipHidden {
    const KEY: &'static str = SKIP_HIDDEN_SETTING;
    type Unknown = UnknownSkipHidden;

    fn from_setting(value: Option<&str>) -> Result<Self, UnknownSkipHidden> {
        let Some(value) = value else {
            return Ok(Self::default());
        };
        Self::ALL
            .into_iter()
            .find(|setting| setting.stored() == value)
            .ok_or_else(|| UnknownSkipHidden(value.to_owned()))
    }
}

pub(super) fn add(app: &mut App) {
    app.init_resource::<SkipHidden>()
        // Ahead of the camera's plan in `Update`, so a choice reaches the camera in its frame.
        .add_systems(
            PreUpdate,
            read_the_skip_hidden_setting.after(SettingsSystems::Apply),
        )
        .add_systems(
            Startup,
            register_skip_hidden_row
                .in_set(RegisterSkipHiddenRow)
                .run_if(resource_exists::<GameRows>)
                .run_if(resource_exists::<HomeText>),
        );
}

/// Keeps [`SkipHidden`] at the stored choice, and logs it at the first read and at each change.
fn read_the_skip_hidden_setting(
    settings: Option<Res<Settings>>,
    mut skip_hidden: ResMut<SkipHidden>,
    mut reader: Local<ChoiceReader<SkipHidden>>,
) {
    let chosen = reader.read(settings.as_deref()).unwrap_or_else(|unknown| {
        let default = SkipHidden::default();
        warn!("{unknown}; it counts as {}", default.stored());
        default
    });
    let first_read = skip_hidden.is_added();
    if skip_hidden.set_if_neq(chosen) || first_read {
        info!("Skip hidden things, as chosen: {chosen:?}");
    }
}

fn register_skip_hidden_row(text: Res<HomeText>, mut rows: ResMut<GameRows>) {
    rows.register_game_row(skip_hidden_row(&text))
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
}

/// The Game tab's "Skip hidden things" row: On and Off, On by default.
fn skip_hidden_row(text: &HomeText) -> GameRow {
    let choice = |setting: SkipHidden| GameChoice {
        value: setting.stored().to_owned(),
        label: text
            .line(&format!("skip_hidden.{}", setting.stored()))
            .to_owned(),
    };
    GameRow {
        key: SKIP_HIDDEN_SETTING.to_owned(),
        label: text.line("skip_hidden.label").to_owned(),
        choices: SkipHidden::ALL.map(choice).to_vec(),
        default: SkipHidden::default().stored().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::schedule::SingleThreadedExecutor;
    use gt_settings::SetGameValue;

    use super::*;
    use crate::{
        home::live_home_app,
        tests::{Scratch, logged_by},
    };

    #[test]
    fn the_stored_values_name_on_and_off_and_a_missing_one_is_on() {
        let table = [
            (None, Ok(SkipHidden::On)),
            (Some("on"), Ok(SkipHidden::On)),
            (Some("off"), Ok(SkipHidden::Off)),
            (Some("maybe"), Err(UnknownSkipHidden("maybe".to_owned()))),
        ];
        for (stored, expected) in table {
            assert_eq!(SkipHidden::from_setting(stored), expected, "{stored:?}");
        }
    }

    /// Live Home with `settings` in its file, logging its choice on the test's own thread, where
    /// `logged_by` listens.
    fn live_home_logging_here(scratch: &Scratch, settings: &str) -> App {
        std::fs::write(scratch.0.join("settings.txt"), settings).expect("a settings file");
        live_home_app(scratch, |app| {
            app.edit_schedule(PreUpdate, |schedule| {
                schedule.set_executor(SingleThreadedExecutor::new());
            });
        })
    }

    fn choose(app: &mut App, value: &str) {
        app.world_mut().write_message(SetGameValue {
            key: SKIP_HIDDEN_SETTING.to_owned(),
            value: value.to_owned(),
        });
        app.update();
    }

    #[test]
    fn an_unknown_value_counts_as_on_and_is_warned_of_once() {
        let scratch = Scratch::new("skip-hidden-unknown");
        let mut chosen = None;

        let log = logged_by(&scratch, || {
            let line = format!("game.{SKIP_HIDDEN_SETTING} = maybe\n");
            let mut app = live_home_logging_here(&scratch, &line);
            app.update();
            app.update();
            chosen = Some(*app.world().resource::<SkipHidden>());
        });

        let warning = "is not on or off; it counts as on";
        assert_eq!(log.matches(warning).count(), 1, "{log}");
        assert_eq!(chosen, Some(SkipHidden::On));
    }

    #[test]
    fn the_choice_is_logged_at_the_first_read_and_at_each_change() {
        let scratch = Scratch::new("skip-hidden-log");

        let log = logged_by(&scratch, || {
            let mut app = live_home_logging_here(&scratch, "");
            app.update();
            choose(&mut app, "off");
            app.update();
            choose(&mut app, "on");
            app.update();
        });

        let on = log.matches("Skip hidden things, as chosen: On").count();
        let off = log.matches("Skip hidden things, as chosen: Off").count();
        assert_eq!((on, off), (2, 1), "{log}");
    }
}
