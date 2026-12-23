//! Whether the city's stone is weathered, and how strongly: the stored `game.gfx_city_stone`
//! choice, made in Settings, Game. Strong is the default.

use std::fmt;

use bevy::prelude::*;
use gt_settings::{GameChoice, GameRow, GameRows, Settings};
use gt_surface::SurfaceDetail;

use super::StoneStrength;
use crate::home::{game_tab::GameTabRow, text::HomeText};

/// The choice's key: `game.gfx_city_stone` in the settings file.
pub(super) const CITY_STONE_SETTING: &str = "gfx_city_stone";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum CityStone {
    Off,
    Medium,
    #[default]
    Strong,
}

/// A stored `game.gfx_city_stone` value that names no choice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct UnknownCityStone(String);

impl fmt::Display for UnknownCityStone {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(
            formatter,
            "the City stone value {:?} is not off, medium or strong",
            self.0
        )
    }
}

impl std::error::Error for UnknownCityStone {}

impl CityStone {
    const ALL: [Self; 3] = [Self::Off, Self::Medium, Self::Strong];

    fn setting(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Medium => "medium",
            Self::Strong => "strong",
        }
    }

    /// The choice a stored `game.gfx_city_stone` value names; a missing one is the default.
    fn from_setting(value: Option<&str>) -> Result<Self, UnknownCityStone> {
        let Some(value) = value else {
            return Ok(Self::default());
        };
        Self::ALL
            .into_iter()
            .find(|choice| choice.setting() == value)
            .ok_or_else(|| UnknownCityStone(value.to_owned()))
    }

    /// The stored values under which the city wears the weathered stone.
    pub(super) fn values_with_stone() -> Vec<String> {
        Self::ALL
            .into_iter()
            .filter(|choice| choice.look().0 != SurfaceDetail::Classic)
            .map(|choice| choice.setting().to_owned())
            .collect()
    }

    /// How the stone is drawn under this choice.
    pub(super) fn look(self) -> (SurfaceDetail, StoneStrength) {
        match self {
            Self::Off => (SurfaceDetail::Classic, StoneStrength::Medium),
            Self::Medium => (SurfaceDetail::Procedural, StoneStrength::Medium),
            Self::Strong => (SurfaceDetail::Procedural, StoneStrength::Strong),
        }
    }
}

/// The stored choice last put in force, and whether an unknown value has had its warning.
#[derive(Resource, Default)]
pub(super) struct StoredStone {
    choice: CityStone,
    has_warned: bool,
}

impl StoredStone {
    /// The choice the settings ask for. An unknown value counts as the default and is warned of
    /// only once.
    fn asked_for(&mut self, settings: Option<&Settings>) -> CityStone {
        let value = settings.and_then(|settings| settings.game_value(CITY_STONE_SETTING));
        CityStone::from_setting(value).unwrap_or_else(|unknown| {
            if !std::mem::replace(&mut self.has_warned, true) {
                warn!(
                    "City stone: {unknown}; it falls back to {}",
                    CityStone::default().setting()
                );
            }
            CityStone::default()
        })
    }
}

/// `tools/walk_city_stone.sh` reads this line to know what a launch started with.
fn announce(choice: CityStone) {
    info!("City stone: stored choice {}", choice.setting());
}

/// Puts the stored choice in force before anything of the city arrives, and adds the "City stone"
/// row to the Settings Game tab. The settings plugin must have loaded its file by now.
pub(super) fn add(app: &mut App) {
    let mut stored = StoredStone::default();
    stored.choice = stored.asked_for(app.world().get_resource::<Settings>());
    announce(stored.choice);
    let (detail, strength) = stored.choice.look();
    app.insert_resource(detail)
        .insert_resource(strength)
        .insert_resource(stored)
        .add_systems(
            Startup,
            register_city_stone_row
                .in_set(GameTabRow::CityStone)
                .run_if(resource_exists::<GameRows>)
                .run_if(resource_exists::<HomeText>),
        );
}

/// Puts a newly stored choice in force, in the frame Settings' Apply stores it. Until the stored
/// choice itself changes, a playtest key's step away from it holds.
pub(super) fn follow_the_stored_choice(
    settings: Res<Settings>,
    mut stored: ResMut<StoredStone>,
    mut detail: ResMut<SurfaceDetail>,
    mut strength: ResMut<StoneStrength>,
) {
    let choice = stored.asked_for(Some(&settings));
    if choice == stored.choice {
        return;
    }
    stored.choice = choice;
    announce(choice);
    let (wanted_detail, wanted_strength) = choice.look();
    detail.set_if_neq(wanted_detail);
    strength.set_if_neq(wanted_strength);
}

fn register_city_stone_row(text: Res<HomeText>, mut rows: ResMut<GameRows>) {
    rows.register_game_row(city_stone_row(&text))
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
}

fn city_stone_row(text: &HomeText) -> GameRow {
    let choice = |stone: CityStone| GameChoice {
        value: stone.setting().to_owned(),
        label: text
            .line(&format!("city_stone.choice.{}", stone.setting()))
            .to_owned(),
    };
    GameRow {
        key: CITY_STONE_SETTING.to_owned(),
        label: text.line("city_stone.label").to_owned(),
        choices: CityStone::ALL.map(choice).to_vec(),
        default: CityStone::default().setting().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use gt_settings::{OpenSettings, SetGameValue};

    use super::super::{
        STONE_KEY,
        tests::{log_on_this_thread, logged_by, plain_of, stone_of, weathered},
    };
    use super::*;
    use crate::{
        home::{live_home_app, row_conditions::fixtures::rest_on_row},
        tests::{Scratch, launch_app_with, tap},
        ui_feedback::fixtures::ui_tap,
    };

    fn store_settings(scratch: &Scratch, lines: &str) {
        std::fs::write(scratch.0.join("settings.txt"), lines).expect("a settings file");
    }

    fn stored_line(choice: &str) -> String {
        format!("game.{CITY_STONE_SETTING} = {choice}\n")
    }

    fn launch(scratch: &Scratch, flags: &[&str]) -> App {
        launch_app_with(scratch, flags, |_| {})
    }

    fn look_of(app: &App) -> (SurfaceDetail, StoneStrength) {
        (
            *app.world().resource::<SurfaceDetail>(),
            *app.world().resource::<StoneStrength>(),
        )
    }

    /// What the Settings screen's Apply sends for a row.
    fn apply(app: &mut App, key: &str, value: &str) {
        app.world_mut().write_message(SetGameValue {
            key: key.to_owned(),
            value: value.to_owned(),
        });
        app.update();
    }

    /// A mesh of a stone map, as a city model hands it over.
    fn wall(app: &mut App) -> (Entity, AssetId<StandardMaterial>) {
        let colour: Handle<Image> = app
            .world()
            .resource::<AssetServer>()
            .load("modules/maps/ashlar-colour.ktx2");
        let material = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial {
                base_color_texture: Some(colour),
                ..default()
            });
        let mesh = app
            .world_mut()
            .spawn((Mesh3d::default(), MeshMaterial3d(material.clone())))
            .id();
        (mesh, material.id())
    }

    #[test]
    fn the_stored_values_name_off_medium_and_strong_and_a_missing_one_is_strong() {
        let table = [
            (None, CityStone::Strong),
            (Some("off"), CityStone::Off),
            (Some("medium"), CityStone::Medium),
            (Some("strong"), CityStone::Strong),
        ];

        for (value, expected) in table {
            assert_eq!(CityStone::from_setting(value), Ok(expected), "{value:?}");
        }
    }

    #[test]
    fn an_unknown_value_is_refused_by_name() {
        assert_eq!(
            CityStone::from_setting(Some("heavy")),
            Err(UnknownCityStone("heavy".to_owned()))
        );
    }

    #[test]
    fn a_launch_has_the_stored_stone_before_its_first_frame() {
        use StoneStrength::{Medium, Strong};
        use SurfaceDetail::{Classic, Procedural};

        let table = [
            ("no-file", None, (Procedural, Strong)),
            ("off", Some("off"), (Classic, Medium)),
            ("medium", Some("medium"), (Procedural, Medium)),
            ("strong", Some("strong"), (Procedural, Strong)),
        ];
        for (name, stored, expected) in table {
            let scratch = Scratch::new(&format!("city-stone-launch-{name}"));
            if let Some(choice) = stored {
                store_settings(&scratch, &stored_line(choice));
            }

            let app = launch(&scratch, &["--rock-city"]);

            assert_eq!(look_of(&app), expected, "{name}");
        }
    }

    #[test]
    fn an_unknown_stored_value_gives_strong_with_one_warning() {
        let scratch = Scratch::new("city-stone-unknown");
        store_settings(&scratch, &stored_line("heavy"));
        let mut launched = None;

        let log = logged_by(&scratch, || {
            let mut app = launch(&scratch, &["--rock-city"]);
            log_on_this_thread(&mut app);
            app.update();
            // Another row's Apply changes the settings and reads the stored value again.
            apply(&mut app, "gfx_aa", "taa");
            apply(&mut app, "gfx_aa", "smaa");
            launched = Some(app);
        });

        let app = launched.expect("launched");
        assert_eq!(
            look_of(&app),
            (SurfaceDetail::Procedural, StoneStrength::Strong)
        );
        assert_eq!(log.matches("\"heavy\" is not").count(), 1, "{log}");
    }

    #[test]
    fn apply_changes_the_stone_in_the_same_frame_in_both_views() {
        let preview_scratch = Scratch::new("city-stone-apply-rock-city");
        let live_scratch = Scratch::new("city-stone-apply-live-home");
        let views = [
            ("Rock City", launch(&preview_scratch, &["--rock-city"])),
            ("live Home", live_home_app(&live_scratch, |_| {})),
        ];

        for (view, mut app) in views {
            let (mesh, plain) = wall(&mut app);
            app.update();
            assert!(stone_of(&app, mesh).is_some(), "{view}: strong at launch");

            apply(&mut app, CITY_STONE_SETTING, "off");
            assert_eq!(plain_of(&app, mesh), Some(plain), "{view}: off");

            apply(&mut app, CITY_STONE_SETTING, "medium");
            assert_eq!(
                weathered(&app, mesh).extension.strength,
                StoneStrength::Medium,
                "{view}"
            );

            apply(&mut app, CITY_STONE_SETTING, "strong");
            assert_eq!(
                weathered(&app, mesh).extension.strength,
                StoneStrength::Strong,
                "{view}"
            );
        }
    }

    #[test]
    fn a_playtest_key_holds_until_the_stored_choice_changes_and_is_not_written_back() {
        let scratch = Scratch::new("city-stone-key-holds");
        let mut app = launch(&scratch, &["--rock-city", "--agent-playtest"]);
        app.update();
        app.update();

        tap(&mut app, STONE_KEY);
        let off = (SurfaceDetail::Classic, StoneStrength::Medium);
        assert_eq!(look_of(&app), off, "from strong, the next step is off");

        apply(&mut app, "gfx_aa", "taa");
        apply(&mut app, CITY_STONE_SETTING, "strong");
        assert_eq!(look_of(&app), off, "the stored choice is still strong");
        let saved = std::fs::read_to_string(scratch.0.join("settings.txt")).expect("saved");
        assert!(!saved.contains(&stored_line("off")), "{saved}");

        apply(&mut app, CITY_STONE_SETTING, "medium");
        assert_eq!(
            look_of(&app),
            (SurfaceDetail::Procedural, StoneStrength::Medium)
        );
    }

    #[test]
    fn a_broken_shader_keeps_the_plain_city_whatever_apply_stores() {
        use super::super::{ShaderReport, ShaderWatch, Stone};

        let scratch = Scratch::new("city-stone-apply-broken");
        let mut app = launch(&scratch, &["--rock-city"]);
        let (mesh, plain) = wall(&mut app);
        app.update();
        app.world()
            .resource::<ShaderWatch<Stone>>()
            .publish(ShaderReport::Failed("boom".into()));
        app.update();

        for choice in ["off", "medium", "strong"] {
            apply(&mut app, CITY_STONE_SETTING, choice);
            assert_eq!(plain_of(&app, mesh), Some(plain), "{choice}");
            assert_eq!(stone_of(&app, mesh), None, "{choice}");
        }
    }

    fn shows(app: &mut App, line: &str) -> bool {
        let mut texts = app.world_mut().query::<&Text>();
        texts.iter(app.world()).any(|text| text.0 == line)
    }

    #[test]
    fn the_row_is_on_the_game_tab_with_strong_shown_and_apply_stores_off() {
        let scratch = Scratch::new("city-stone-row");
        let mut app = launch(&scratch, &["--rock-city"]);
        app.update();
        app.update();
        app.world_mut().write_message(OpenSettings);
        app.update();
        for _ in 0..8 {
            if shows(&mut app, "City stone") {
                break;
            }
            ui_tap(&mut app, KeyCode::Tab);
        }
        assert!(shows(&mut app, "Strong"), "the default is shown");

        // One step round to Off. Above the tab's first row the cursor wraps to Back, then Apply, so
        // a row that joins the tab further down changes nothing here.
        rest_on_row(&mut app, "City stone");
        ui_tap(&mut app, KeyCode::ArrowRight);
        rest_on_row(&mut app, "Golden light in Home");
        for code in [KeyCode::ArrowUp, KeyCode::ArrowUp, KeyCode::Enter] {
            ui_tap(&mut app, code);
        }

        let saved = std::fs::read_to_string(scratch.0.join("settings.txt")).expect("saved");
        assert!(saved.contains(&stored_line("off")), "{saved}");
        assert!(!saved.contains("game.gfx_aa"), "{saved}");
        assert!(!saved.contains("game.gfx_home_look"), "{saved}");
        assert_eq!(look_of(&app).0, SurfaceDetail::Classic);
    }
}
