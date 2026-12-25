//! The Game tab's "Lantern light" row.

use std::fmt;

use bevy::prelude::*;
use gt_settings::{GameChoice, GameRow, GameRows, RowCondition, RowConditions, Settings};

use crate::home::{game_tab::GameTabRow, text::HomeText};

/// The choice's key: `game.gfx_lantern_light` in the settings file.
const LANTERN_LIGHT_SETTING: &str = "gfx_lantern_light";

/// The Game tab's "Lantern light" row, as the player chose.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum LanternLight {
    #[default]
    On,
    Off,
}

/// A stored `game.gfx_lantern_light` value that is neither `on` nor `off`.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct UnknownLanternLight(pub(super) String);

impl fmt::Display for UnknownLanternLight {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(
            formatter,
            "the Lantern light value {:?} is not on or off",
            self.0
        )
    }
}

impl std::error::Error for UnknownLanternLight {}

impl LanternLight {
    const ALL: [Self; 2] = [Self::On, Self::Off];

    /// The value the settings file stores.
    fn stored(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Off => "off",
        }
    }

    /// The setting a stored value names; a missing one is the default.
    pub(super) fn from_stored(value: Option<&str>) -> Result<Self, UnknownLanternLight> {
        let Some(value) = value else {
            return Ok(Self::default());
        };
        Self::ALL
            .into_iter()
            .find(|setting| setting.stored() == value)
            .ok_or_else(|| UnknownLanternLight(value.to_owned()))
    }
}

/// Keeps [`LanternLight`] at the stored choice. An unknown value counts as the default and is
/// warned of once.
pub(super) fn read_the_setting(
    settings: Res<Settings>,
    mut row: ResMut<LanternLight>,
    mut has_warned: Local<bool>,
) {
    let stored = settings.game_value(LANTERN_LIGHT_SETTING);
    let chosen = LanternLight::from_stored(stored).unwrap_or_else(|unknown| {
        let default = LanternLight::default();
        if !std::mem::replace(&mut *has_warned, true) {
            warn!("{unknown}; it counts as {}", default.stored());
        }
        default
    });
    row.set_if_neq(chosen);
}

fn lantern_light_row(text: &HomeText) -> GameRow {
    let choice = |setting: LanternLight| GameChoice {
        value: setting.stored().to_owned(),
        label: text
            .line(&format!("lantern_light.{}", setting.stored()))
            .to_owned(),
    };
    GameRow {
        key: LANTERN_LIGHT_SETTING.to_owned(),
        label: text.line("lantern_light.label").to_owned(),
        choices: LanternLight::ALL.map(choice).to_vec(),
        default: LanternLight::default().stored().to_owned(),
    }
}

/// Adds the row on the Game tab. `needs_stone` says
/// when it counts, for the stone's shader draws the light.
pub(in crate::home) fn add_row(app: &mut App, needs_stone: fn(&HomeText) -> RowCondition) {
    let register_the_row = move |text: Res<HomeText>,
                                 mut rows: ResMut<GameRows>,
                                 mut conditions: ResMut<RowConditions>| {
        rows.register_game_row(lantern_light_row(&text))
            .and_then(|()| conditions.enable_when(LANTERN_LIGHT_SETTING, needs_stone(&text)))
            .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
    };
    app.add_systems(
        Startup,
        register_the_row
            .in_set(GameTabRow::LanternLight)
            .run_if(resource_exists::<GameRows>)
            .run_if(resource_exists::<HomeText>),
    );
}
