//! A tooltip on every button, value and sign of the city's interface and of the Pause menu
//! (owner, 23/12/2026). `describe` says which node has which words, `see_through` lets a node that
//! passes the pointer on still be pointed at, `keyboard` names the node the keys selected and
//! `setting` is the Settings row that switches the boxes off. The box itself, its delay and its
//! place are `gt_settings`'. The battle's signs get their words from `battle_tooltips`, which
//! shares all of this.

mod describe;
mod keyboard;
mod see_through;
mod setting;
mod words;

#[cfg(test)]
mod tests;

use bevy::prelude::*;
use gt_settings::TooltipPlugin;

pub(crate) use self::{
    describe::{Pen, fixed, fixed_pair, time_about, time_key},
    setting::TOOLTIPS_SETTING,
    words::Tip,
};

use self::words::TipWords;
use crate::args::Flags;

/// Adds the box, its words and its switch once. The city asks for them, and so does the battle,
/// which may also start without a city.
pub(crate) fn add_tooltips(app: &mut App, flags: &Flags) {
    if app.is_plugin_added::<TooltipPlugin>() {
        return;
    }
    let words = TipWords::load(flags.data.as_deref())
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
    setting::add(app, &words);
    app.insert_resource(words).add_plugins(TooltipPlugin);
    see_through::add(app);
    describe::add(app);
    keyboard::add(app);
}
