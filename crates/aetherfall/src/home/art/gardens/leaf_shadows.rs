//! How the sun's shadows end on leaves: the Game tab's "Leaf shadows" row, stored as
//! `game.gfx_leaf_shadows`, Fast by default (owner, 23/12/2026). Fast takes Bevy's own narrow edge
//! there, Soft the wide one of `preview_light/sun_penumbra.wesl` that stone, ground and people
//! always have. A leaf can be told from a bed's earth only where light passes through it, which is
//! at Ultra, so the row is grey at every other quality.

use std::fmt;

use bevy::prelude::*;
use gt_settings::{GameChoice, GameRow, GameRows, RowConditions, Settings, SettingsSystems};

use super::{GARDENS_SETTING, GardenChoice, wind::GardenMaterial};
use crate::home::{game_tab::GameTabRow, row_conditions::RowNeed, text::HomeText};

/// The choice's key: `game.gfx_leaf_shadows` in the settings file.
const LEAF_SHADOWS_SETTING: &str = "gfx_leaf_shadows";

const LEAVES_NEED_ULTRA: RowNeed = RowNeed {
    row: LEAF_SHADOWS_SETTING,
    other_row: GARDENS_SETTING,
    other_value: GardenChoice::Ultra.word(),
    reason_key: "leaf_shadows.needs_ultra",
};

/// The edge of a shadow on a leaf, as the player chose.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
enum LeafShadows {
    #[default]
    Fast,
    Soft,
}

/// A stored `game.gfx_leaf_shadows` value that is neither `fast` nor `soft`.
#[derive(Debug, PartialEq, Eq)]
struct UnknownLeafShadows(String);

impl fmt::Display for UnknownLeafShadows {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(
            formatter,
            "the Leaf shadows value {:?} is not fast or soft",
            self.0
        )
    }
}

impl std::error::Error for UnknownLeafShadows {}

impl LeafShadows {
    const ALL: [Self; 2] = [Self::Fast, Self::Soft];

    /// The value the settings file stores.
    fn stored(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Soft => "soft",
        }
    }

    /// The setting a stored value names; a missing one is the default.
    fn from_stored(value: Option<&str>) -> Result<Self, UnknownLeafShadows> {
        let Some(value) = value else {
            return Ok(Self::default());
        };
        Self::ALL
            .into_iter()
            .find(|setting| setting.stored() == value)
            .ok_or_else(|| UnknownLeafShadows(value.to_owned()))
    }

    /// The number the plants' shader reads.
    fn softness(self) -> f32 {
        match self {
            Self::Fast => 0.0,
            Self::Soft => 1.0,
        }
    }
}

pub(super) fn add(app: &mut App) {
    app.init_resource::<LeafShadows>()
        .add_systems(
            PreUpdate,
            read_the_leaf_shadows_setting.after(SettingsSystems::Apply),
        )
        .add_systems(
            Startup,
            register_leaf_shadows_row
                .in_set(GameTabRow::LeafShadows)
                .run_if(resource_exists::<GameRows>)
                .run_if(resource_exists::<HomeText>),
        )
        // After every adoption in `Update`, before this frame's material changes are published.
        .add_systems(
            PostUpdate,
            give_the_leaves_their_edge.before(AssetEventSystems).run_if(
                resource_changed::<LeafShadows>.or(resource_changed::<Assets<GardenMaterial>>),
            ),
        );
}

/// Keeps [`LeafShadows`] at the stored choice. An unknown value counts as the default and is warned
/// of once.
fn read_the_leaf_shadows_setting(
    settings: Option<Res<Settings>>,
    mut shadows: ResMut<LeafShadows>,
    mut has_warned: Local<bool>,
) {
    let stored = settings
        .as_deref()
        .and_then(|settings| settings.game_value(LEAF_SHADOWS_SETTING));
    let chosen = LeafShadows::from_stored(stored).unwrap_or_else(|unknown| {
        let default = LeafShadows::default();
        if !std::mem::replace(&mut *has_warned, true) {
            warn!("{unknown}; it counts as {}", default.stored());
        }
        default
    });
    let first_read = shadows.is_added();
    if shadows.set_if_neq(chosen) || first_read {
        info!("Home leaf shadows: {chosen:?}");
    }
}

/// Only a material that has another edge is written, for each one written goes to the card again.
fn give_the_leaves_their_edge(
    shadows: Res<LeafShadows>,
    mut materials: ResMut<Assets<GardenMaterial>>,
) {
    let softness = shadows.softness();
    let to_change: Vec<_> = materials
        .iter()
        .filter(|(_, material)| material.extension.wind.leaf_shadow_softness != softness)
        .map(|(id, _)| id)
        .collect();
    for id in to_change {
        if let Some(mut material) = materials.get_mut(id) {
            material.extension.wind.leaf_shadow_softness = softness;
        }
    }
}

fn register_leaf_shadows_row(
    text: Res<HomeText>,
    mut rows: ResMut<GameRows>,
    mut conditions: ResMut<RowConditions>,
) {
    rows.register_game_row(leaf_shadows_row(&text))
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
    LEAVES_NEED_ULTRA.register(&text, &mut conditions);
}

/// The Game tab's "Leaf shadows" row: Fast and Soft, Fast by default.
fn leaf_shadows_row(text: &HomeText) -> GameRow {
    let choice = |setting: LeafShadows| GameChoice {
        value: setting.stored().to_owned(),
        label: text
            .line(&format!("leaf_shadows.{}", setting.stored()))
            .to_owned(),
    };
    GameRow {
        key: LEAF_SHADOWS_SETTING.to_owned(),
        label: text.line("leaf_shadows.label").to_owned(),
        choices: LeafShadows::ALL.map(choice).to_vec(),
        default: LeafShadows::default().stored().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;
    use gt_settings::{OpenSettings, SetGameValue};

    use super::{
        super::wind::{BREEZE, WindUniform, garden_material},
        *,
    };
    use crate::{
        home::{
            live_home_app,
            row_conditions::fixtures::{choice_value, row_holding, row_is_grey, row_shows},
            tests::add_headless_visibility,
        },
        tests::Scratch,
        ui_feedback::fixtures::ui_tap,
    };

    const LABEL: &str = "Leaf shadows";
    const GREY_REASON: &str = "Only with Gardens on Ultra";
    /// The tabs of the Settings screen: Display, Audio, Graphics, Controls, then Game.
    const SETTINGS_TAB_COUNT: usize = 5;

    #[test]
    fn leaf_shadows_are_fast_unless_the_file_says_soft() {
        let table = [
            (None, Ok(LeafShadows::Fast)),
            (Some("fast"), Ok(LeafShadows::Fast)),
            (Some("soft"), Ok(LeafShadows::Soft)),
            (Some("off"), Err(UnknownLeafShadows("off".to_owned()))),
        ];
        for (stored, expected) in table {
            assert_eq!(LeafShadows::from_stored(stored), expected, "{stored:?}");
        }
    }

    fn live_home(scratch: &Scratch, settings: &str) -> App {
        std::fs::write(scratch.0.join("settings.txt"), settings).expect("a settings file");
        live_home_app(scratch, add_headless_visibility)
    }

    #[test]
    fn a_choice_in_the_running_game_counts_from_the_same_frame() {
        let scratch = Scratch::new("leaf-shadows-choice");
        let mut app = live_home(&scratch, "game.gardens = off\n");
        assert_eq!(*app.world().resource::<LeafShadows>(), LeafShadows::Fast);

        app.world_mut().write_message(SetGameValue {
            key: LEAF_SHADOWS_SETTING.to_owned(),
            value: "soft".to_owned(),
        });
        app.update();

        assert_eq!(*app.world().resource::<LeafShadows>(), LeafShadows::Soft);
    }

    /// Opens Settings and taps the tabs until the row shows.
    fn show_the_row(app: &mut App) {
        app.world_mut().write_message(OpenSettings);
        app.update();
        for _ in 0..=SETTINGS_TAB_COUNT {
            let world = app.world_mut();
            let mut texts = world.query::<&Text>();
            if texts.iter(world).any(|text| text.0 == LABEL) {
                return;
            }
            ui_tap(app, KeyCode::Tab);
        }
        panic!("no tab showed {LABEL:?}");
    }

    #[test]
    fn the_row_can_be_changed_only_with_gardens_on_ultra() {
        for (gardens, grey) in [
            ("ultra", false),
            ("high", true),
            ("low", true),
            ("off", true),
        ] {
            let scratch = Scratch::new(&format!("leaf-shadows-row-{gardens}"));
            let mut app = live_home(&scratch, &format!("game.gardens = {gardens}\n"));
            show_the_row(&mut app);
            assert_eq!(row_is_grey(&mut app, LABEL), grey, "Gardens {gardens}");
            assert_eq!(
                row_shows(&mut app, LABEL, GREY_REASON),
                grey,
                "Gardens {gardens}"
            );
            let row = row_holding(&mut app, LABEL);
            assert_eq!(choice_value(app.world(), row), "Fast");
        }
    }

    #[test]
    fn every_plant_gets_the_chosen_edge_and_is_written_only_when_it_has_another() {
        let mut app = App::new();
        app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
            .init_asset::<GardenMaterial>()
            .insert_resource(LeafShadows::Soft);
        let mut materials = app.world_mut().resource_mut::<Assets<GardenMaterial>>();
        let plants = [1.0, 2.0].map(|height| {
            let wind = WindUniform::new(height, BREEZE);
            materials.add(garden_material(default(), wind, Handle::default()))
        });

        let give = |app: &mut App| {
            app.world_mut()
                .run_system_once(give_the_leaves_their_edge)
                .unwrap();
            app.update();
            let mut events = app
                .world_mut()
                .resource_mut::<Messages<AssetEvent<GardenMaterial>>>();
            let written = events
                .drain()
                .filter(|event| matches!(event, AssetEvent::Modified { .. }))
                .count();
            let materials = app.world().resource::<Assets<GardenMaterial>>();
            let edges = plants.each_ref().map(|plant| {
                materials
                    .get(plant)
                    .unwrap()
                    .extension
                    .wind
                    .leaf_shadow_softness
            });
            (edges, written)
        };

        assert_eq!(give(&mut app), ([1.0, 1.0], 2));
        assert_eq!(give(&mut app), ([1.0, 1.0], 0), "nothing to change");
        app.insert_resource(LeafShadows::Fast);
        assert_eq!(give(&mut app), ([0.0, 0.0], 2));
    }
}
