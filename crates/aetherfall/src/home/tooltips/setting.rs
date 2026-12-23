//! Settings > Game, "Tooltips": whether the boxes of the city and of the Pause menu show. The
//! Settings screen keeps its own boxes either way, so a player can still read what the row does.

use std::{error::Error, fmt};

use bevy::prelude::*;
use gt_settings::{
    GameChoice, GameRow, GameRows, RowHelp, RowHelps, RowId, Settings, SettingsSystems,
    TooltipsEnabled,
};

use super::words::{Tip, TipWords};
use crate::home::game_tab::GameTabRow;

/// The choice's key: `game.tooltips` in the settings file.
pub(super) const TOOLTIPS_SETTING: &str = "tooltips";
const ON: &str = "on";
const OFF: &str = "off";

/// A stored `game.tooltips` value that is neither `on` nor `off`.
#[derive(Debug, PartialEq, Eq)]
struct UnknownChoice(String);

impl fmt::Display for UnknownChoice {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(
            formatter,
            "the Tooltips value {:?} is not on or off",
            self.0
        )
    }
}

impl Error for UnknownChoice {}

pub(super) fn add(app: &mut App, words: &TipWords) {
    describe_the_row(app, words);
    app.add_systems(PreUpdate, follow_the_setting.after(SettingsSystems::Apply))
        .add_systems(
            Startup,
            register_row
                .in_set(GameTabRow::Tooltips)
                .run_if(resource_exists::<GameRows>),
        );
}

/// The row's own box on the Settings screen. `settings_help.ron` describes the other rows.
fn describe_the_row(app: &mut App, words: &TipWords) {
    let choice = |value: &str, about: Tip| (value.to_owned(), words.line(about).to_owned());
    let help = RowHelp {
        about: words.line(Tip::RowAbout).to_owned(),
        choices: vec![choice(ON, Tip::RowAboutOn), choice(OFF, Tip::RowAboutOff)],
    };
    app.world_mut()
        .resource_mut::<RowHelps>()
        .describe(RowId::GameRow(TOOLTIPS_SETTING.to_owned()), help)
        .unwrap_or_else(|reason| panic!("aetherfall cannot start: {reason}"));
}

fn register_row(words: Res<TipWords>, mut rows: ResMut<GameRows>) {
    let choice = |value: &str, label: Tip| GameChoice {
        value: value.to_owned(),
        label: words.line(label).to_owned(),
    };
    let row = GameRow {
        key: TOOLTIPS_SETTING.to_owned(),
        label: words.line(Tip::RowLabel).to_owned(),
        choices: vec![choice(ON, Tip::RowOn), choice(OFF, Tip::RowOff)],
        default: ON.to_owned(),
    };
    rows.register_game_row(row)
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
}

/// Whether the boxes show under a stored choice; a missing one means they do.
fn boxes_show(stored: Option<&str>) -> Result<bool, UnknownChoice> {
    match stored {
        None | Some(ON) => Ok(true),
        Some(OFF) => Ok(false),
        Some(other) => Err(UnknownChoice(other.to_owned())),
    }
}

/// Keeps the template's switch at the stored choice. An unknown value counts as On and is warned
/// of once.
fn follow_the_setting(
    settings: Option<Res<Settings>>,
    mut enabled: ResMut<TooltipsEnabled>,
    mut has_warned: Local<bool>,
) {
    let stored = settings
        .as_deref()
        .and_then(|settings| settings.game_value(TOOLTIPS_SETTING));
    let show = boxes_show(stored).unwrap_or_else(|unknown| {
        if !std::mem::replace(&mut *has_warned, true) {
            warn!("{unknown}; the tooltips show");
        }
        true
    });
    if enabled.set_if_neq(TooltipsEnabled(show)) {
        info!("Tooltips: {}", if show { "On" } else { "Off" });
    }
}
