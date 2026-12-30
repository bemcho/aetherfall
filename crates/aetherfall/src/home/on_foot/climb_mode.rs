//! A held jump is climb intent, never a stream of ordinary jumps.
//! Keep a second tap through the catch, even if it came just before contact.
use bevy::prelude::*;
use gt_settings::{GameChoice, GameRow, GameRows, Settings};

use crate::home::{game_tab::GameTabRow, text::HomeText};

const KEY: &str = "climbing";

pub(super) fn automatic(settings: Option<&Settings>) -> bool {
    settings.and_then(|s| s.game_value(KEY)) != Some("manual")
}

pub(super) fn add(app: &mut App) {
    app.add_systems(
        Startup,
        register
            .after(GameTabRow::LanternLight)
            .run_if(resource_exists::<GameRows>)
            .run_if(resource_exists::<HomeText>),
    );
}

fn register(text: Res<HomeText>, mut rows: ResMut<GameRows>) {
    let choice = |value: &str| GameChoice {
        value: value.to_owned(),
        label: text.line(&format!("climbing.{value}")).to_owned(),
    };
    rows.register_game_row(GameRow {
        key: KEY.to_owned(),
        label: text.line("climbing.label").to_owned(),
        choices: vec![choice("automatic"), choice("manual")],
        default: "automatic".to_owned(),
    })
    .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct ClimbInput {
    automatic: bool,
    held: bool,
    queued: bool,
}

impl ClimbInput {
    pub(super) fn read(&mut self, automatic: bool, pressed: bool, down: bool) {
        self.automatic = automatic;
        // A press used in a menu cannot arm a climb on returning to the walk.
        self.held = automatic && down && (pressed || self.held);
        self.queued &= automatic;
    }

    pub(super) fn held(self) -> bool {
        self.held
    }

    pub(super) fn automatic(self) -> bool {
        self.automatic
    }

    pub(super) fn pull(&mut self, catching: bool, pressed: bool, forward: bool) -> bool {
        self.queued = self.automatic && catching && (self.queued || pressed);
        self.automatic && (forward || self.held || self.queued)
    }
}
