//! The Game tab's "Real waterfall" row, stored as `game.real_waterfall`, Off on 4 and 6 GB by default. The row is
//! offered only where the city has the maps of the real waterfall. Elsewhere the resource
//! [`RealWaterfall`] is absent, the city keeps the fall it has, and the log says why.

use std::fmt;

use bevy::{
    app::{RunFixedMainLoop, RunFixedMainLoopSystems},
    prelude::*,
};
use gt_settings::{
    GameChoice, GameRow, GameRows, RowHelp, RowHelps, RowId, Settings, SettingsSystems,
};

use super::maps;
use crate::{graphics::StartupGraphics, home::text::HomeText};

/// The choice's key: `game.real_waterfall` in the settings file.
const REAL_WATERFALL_SETTING: &str = "real_waterfall";

/// Whether the canal falls over the city's edge as real water, as the player chose.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum RealWaterfall {
    #[default]
    On,
    /// The fall the city has without it.
    Off,
}

/// A stored `game.real_waterfall` value that is neither `on` nor `off`.
#[derive(Debug, PartialEq, Eq)]
struct UnknownRealWaterfall(String);

impl fmt::Display for UnknownRealWaterfall {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(
            formatter,
            "the Real waterfall value {:?} is not on or off",
            self.0
        )
    }
}

impl std::error::Error for UnknownRealWaterfall {}

impl RealWaterfall {
    fn unchosen(graphics: Option<&StartupGraphics>) -> Self {
        if graphics.is_some_and(|g| *g <= StartupGraphics::Compact) {
            Self::Off
        } else {
            Self::On
        }
    }

    /// The value the settings file stores.
    fn stored(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Off => "off",
        }
    }

    /// The setting a stored value names; a missing one is the default.
    fn from_stored(value: Option<&str>, unchosen: Self) -> Result<Self, UnknownRealWaterfall> {
        match value {
            None => Ok(unchosen),
            Some("on") => Ok(Self::On),
            Some("off") => Ok(Self::Off),
            Some(other) => Err(UnknownRealWaterfall(other.to_owned())),
        }
    }
}

pub(super) fn add(app: &mut App) {
    app.add_systems(
        // After `PreUpdate`, where the last of the Game tab's other rows comes, so that no row a
        // walk clicks at a measured place moves, and before the first `Update`, where the start-up
        // report looks at the rows.
        RunFixedMainLoop,
        offer_the_row
            .in_set(RunFixedMainLoopSystems::BeforeFixedMainLoop)
            .run_if(
                resource_exists::<GameRows>
                    .and_then(resource_exists::<HomeText>)
                    .and_then(run_once),
            ),
    )
    .add_systems(
        PreUpdate,
        read_the_setting
            .after(SettingsSystems::Apply)
            .run_if(resource_exists::<RealWaterfall>),
    );
}

/// Offers the row where the city has the maps.
fn offer_the_row(
    mut commands: Commands,
    text: Res<HomeText>,
    mut rows: ResMut<GameRows>,
    mut helps: ResMut<RowHelps>,
    settings: Option<Res<Settings>>,
    graphics: Option<Res<StartupGraphics>>,
) {
    if let Err(reason) = maps::all_in_this_city() {
        info!("Home waterfall: today's fall, for the real one has no maps: {reason}");
        return;
    }
    let default = RealWaterfall::unchosen(graphics.as_deref());
    rows.register_game_row(row(&text, default))
        .and_then(|()| {
            helps.describe(
                RowId::GameRow(REAL_WATERFALL_SETTING.to_owned()),
                help(&text),
            )
        })
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
    let chosen = chosen_in(settings.as_deref(), default).unwrap_or_else(|unknown| {
        warn!("{unknown}; it counts as {}", default.stored());
        default
    });
    info!("Home real waterfall: {chosen:?}");
    commands.insert_resource(chosen);
}

fn chosen_in(
    settings: Option<&Settings>,
    default: RealWaterfall,
) -> Result<RealWaterfall, UnknownRealWaterfall> {
    RealWaterfall::from_stored(
        settings.and_then(|settings| settings.game_value(REAL_WATERFALL_SETTING)),
        default,
    )
}

/// Keeps [`RealWaterfall`] at the stored choice. The walks wait for the line it logs. An unknown
/// value, of which the start has warned, counts as the default.
pub(super) fn read_the_setting(
    settings: Option<Res<Settings>>,
    graphics: Option<Res<StartupGraphics>>,
    mut waterfall: ResMut<RealWaterfall>,
) {
    let default = RealWaterfall::unchosen(graphics.as_deref());
    let chosen = chosen_in(settings.as_deref(), default).unwrap_or(default);
    if waterfall.set_if_neq(chosen) {
        info!("Home real waterfall: {chosen:?}");
    }
}

/// The row shows the same default as the renderer.
fn row(text: &HomeText, default: RealWaterfall) -> GameRow {
    let choice = |setting: RealWaterfall| GameChoice {
        value: setting.stored().to_owned(),
        label: text
            .line(&format!("real_waterfall.{}", setting.stored()))
            .to_owned(),
    };
    GameRow {
        key: REAL_WATERFALL_SETTING.to_owned(),
        label: text.line("real_waterfall.label").to_owned(),
        choices: [RealWaterfall::On, RealWaterfall::Off].map(choice).to_vec(),
        default: default.stored().to_owned(),
    }
}

/// The row's tooltip. It is not in `settings_help.ron`, whose texts must each have a row in every
/// launch: this row comes with the city's maps.
fn help(text: &HomeText) -> RowHelp {
    let choice = |setting: RealWaterfall| {
        let value = setting.stored();
        let about = text.line(&format!("real_waterfall.about.{value}"));
        (value.to_owned(), about.to_owned())
    };
    RowHelp {
        about: text.line("real_waterfall.about").to_owned(),
        choices: [RealWaterfall::On, RealWaterfall::Off].map(choice).to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    fn text() -> HomeText {
        HomeText::builtin().expect("the home text")
    }

    #[test]
    fn the_real_waterfall_is_on_unless_the_player_chose_otherwise() {
        assert_eq!(
            RealWaterfall::from_stored(None, RealWaterfall::On),
            Ok(RealWaterfall::On)
        );
        for setting in [RealWaterfall::On, RealWaterfall::Off] {
            assert_eq!(
                RealWaterfall::from_stored(Some(setting.stored()), RealWaterfall::Off),
                Ok(setting)
            );
        }
        let unknown =
            RealWaterfall::from_stored(Some("wild"), RealWaterfall::On).expect_err("no such value");
        assert_eq!(
            unknown.to_string(),
            "the Real waterfall value \"wild\" is not on or off"
        );
    }

    #[test]
    fn the_row_offers_on_and_off_and_describes_both() {
        let row = row(&text(), RealWaterfall::On);
        assert_eq!(
            (row.key.as_str(), row.default.as_str()),
            ("real_waterfall", "on")
        );
        assert_eq!(row.label, "Real waterfall");
        let offered: Vec<(&str, &str)> = row
            .choices
            .iter()
            .map(|choice| (choice.value.as_str(), choice.label.as_str()))
            .collect();
        assert_eq!(offered, [("on", "On"), ("off", "Off")]);

        let help = help(&text());
        let described: Vec<&str> = help
            .choices
            .iter()
            .map(|(value, _)| value.as_str())
            .collect();
        assert_eq!(described, ["on", "off"]);
        let accepted =
            RowHelps::default().describe(RowId::GameRow(REAL_WATERFALL_SETTING.to_owned()), help);
        assert_eq!(accepted, Ok(()));
    }

    #[test]
    fn only_the_two_smallest_presets_start_with_the_city_waterfall() {
        use crate::graphics::StartupGraphics::*;
        for (profile, expected) in [
            (Minimum, RealWaterfall::Off),
            (Compact, RealWaterfall::Off),
            (Balanced, RealWaterfall::On),
            (High, RealWaterfall::On),
            (Full, RealWaterfall::On),
        ] {
            let mut world = World::new();
            world.insert_resource(profile);
            world.insert_resource(RealWaterfall::On);
            world.run_system_once(read_the_setting).unwrap();
            assert_eq!(*world.resource::<RealWaterfall>(), expected, "{profile:?}");
        }
    }

    #[test]
    fn a_changed_setting_counts_at_once_and_a_missing_one_is_on() {
        let mut world = World::new();
        world.insert_resource(RealWaterfall::Off);

        world
            .run_system_once(read_the_setting)
            .expect("the system runs");

        assert_eq!(*world.resource::<RealWaterfall>(), RealWaterfall::On);
    }
}
