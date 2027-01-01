//! The Game tab's "Next step" row, which switches the hint line on and off.

use std::{error::Error, fmt};

use bevy::prelude::*;
use gt_settings::{GameChoice, GameRow, GameRows, Settings};

use crate::home::{game_tab::GameTabRow, text::HomeText};

/// The choice's key: `game.next_step` in the settings file.
pub(super) const NEXT_STEP_SETTING: &str = "next_step";

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum NextStepSwitch {
    #[default]
    On,
    Off,
}

/// A stored `game.next_step` value that is neither `on` nor `off`.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct UnknownNextStep(String);

impl fmt::Display for UnknownNextStep {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(
            formatter,
            "the Next step value {:?} is not on or off",
            self.0
        )
    }
}

impl Error for UnknownNextStep {}

impl NextStepSwitch {
    const ALL: [Self; 2] = [Self::On, Self::Off];

    /// The value the settings file stores.
    fn stored(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Off => "off",
        }
    }

    /// The switch a stored value names; a missing one is the default.
    pub(super) fn from_stored(value: Option<&str>) -> Result<Self, UnknownNextStep> {
        let Some(value) = value else {
            return Ok(Self::default());
        };
        Self::ALL
            .into_iter()
            .find(|switch| switch.stored() == value)
            .ok_or_else(|| UnknownNextStep(value.to_owned()))
    }
}

/// Keeps [`NextStepSwitch`] at the stored choice. An unknown value counts as the default and is
/// warned of once.
pub(super) fn read_the_setting(
    settings: Option<Res<Settings>>,
    mut switch: ResMut<NextStepSwitch>,
    mut has_warned: Local<bool>,
) {
    let stored = settings
        .as_ref()
        .and_then(|settings| settings.game_value(NEXT_STEP_SETTING));
    let chosen = NextStepSwitch::from_stored(stored).unwrap_or_else(|unknown| {
        let default = NextStepSwitch::default();
        if !std::mem::replace(&mut *has_warned, true) {
            warn!("{unknown}; it counts as {}", default.stored());
        }
        default
    });
    switch.set_if_neq(chosen);
}

/// Puts the row on the Game tab, in every view of Home: the Settings screen is the same in all.
pub(in crate::home) fn add_row(app: &mut App) {
    app.add_systems(
        Startup,
        register_the_row
            .in_set(GameTabRow::NextStep)
            .run_if(resource_exists::<GameRows>)
            .run_if(resource_exists::<HomeText>),
    );
}

fn register_the_row(text: Res<HomeText>, mut rows: ResMut<GameRows>) {
    let choice = |switch: NextStepSwitch| GameChoice {
        value: switch.stored().to_owned(),
        label: text
            .line(&format!("next_step.{}", switch.stored()))
            .to_owned(),
    };
    let row = GameRow {
        key: NEXT_STEP_SETTING.to_owned(),
        label: text.line("next_step.label").to_owned(),
        choices: NextStepSwitch::ALL.map(choice).to_vec(),
        default: NextStepSwitch::default().stored().to_owned(),
    };
    rows.register_game_row(row)
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
}
