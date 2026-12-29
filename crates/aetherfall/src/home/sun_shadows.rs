//! Soft sun shadows in live Home's own light: the Game tab's "Sun shadows" row, stored as
//! `game.gfx_sun_shadows`, Live by default except on 4 GB. With Live and
//! with Recorded the sun casts shadows (`preview_light.rs`) and the shade gets a stronger fill
//! (`light.rs`); the sun, the sky and the haze stay. Recorded also brings the shadows recorded for
//! the city on their way (`art/sun_record.rs`). Golden light in Home and Rock City bring shadows
//! of their own, so the row does nothing there. While golden light is on, the Settings screen
//! shows the row grey.

use std::fmt;

use bevy::prelude::*;
use gt_settings::{GameChoice, GameRow, GameRows, RowConditions, Settings, SettingsSystems};

use super::{
    HomeMode,
    art::look::{HOME_LOOK_SETTING, HomeLookSetting, view_carries_the_look},
    game_tab::GameTabRow,
    row_conditions::RowNeed,
    text::HomeText,
};
use crate::graphics::StartupGraphics;

/// The choice's key: `game.gfx_sun_shadows` in the settings file.
pub(in crate::home) const SUN_SHADOWS_SETTING: &str = "gfx_sun_shadows";

/// Golden light has shadows of its own, so the row is grey while it is on.
const SHADOWS_NEED_THE_PLAIN_LIGHT: RowNeed = RowNeed {
    row: SUN_SHADOWS_SETTING,
    other_row: HOME_LOOK_SETTING,
    other_value: "off",
    reason_key: "sun_shadows.needs_golden_light_off",
};

/// Whether the sun casts shadows in live Home's own light, as the player chose.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::home) enum SunShadows {
    /// As `On`, and where there is a record of the city's shadows, by the record's far finer ones.
    Recorded,
    /// Shadows drawn as the game runs; the row calls it Live.
    #[default]
    On,
    Off,
}

/// A stored `game.gfx_sun_shadows` value that names no choice.
#[derive(Debug, PartialEq, Eq)]
struct UnknownSunShadows(String);

impl fmt::Display for UnknownSunShadows {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(
            formatter,
            "the Sun shadows value {:?} is not recorded, on or off",
            self.0
        )
    }
}

impl std::error::Error for UnknownSunShadows {}

/// The light of the view Home shows. The sun's shadows and the fill in the shade both follow it,
/// so that neither comes without the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::home) enum ViewLight {
    /// The look's light, with shadows and a sky light of its own: Rock City, and golden light in
    /// Home.
    Look,
    /// Today's light with the sun's shadows, and a fill of its own in the shade they leave.
    TodaysShaded,
    /// Today's light as Home spawns it.
    Todays,
}

impl ViewLight {
    pub(in crate::home) fn of(
        mode: HomeMode,
        golden_light: HomeLookSetting,
        shadows: SunShadows,
    ) -> Self {
        if view_carries_the_look(mode, golden_light) {
            return Self::Look;
        }
        match shadows {
            SunShadows::Recorded | SunShadows::On => Self::TodaysShaded,
            SunShadows::Off => Self::Todays,
        }
    }
}

impl SunShadows {
    fn unchosen(graphics: Option<&StartupGraphics>) -> Self {
        if graphics == Some(&StartupGraphics::Minimum) {
            Self::Off
        } else {
            Self::On
        }
    }

    /// The row's order.
    const ALL: [Self; 3] = [Self::Recorded, Self::On, Self::Off];

    /// The value the settings file stores.
    pub(in crate::home) fn stored(self) -> &'static str {
        match self {
            Self::Recorded => "recorded",
            Self::On => "on",
            Self::Off => "off",
        }
    }

    /// The setting a stored value names; a missing one is the default.
    fn from_stored(value: Option<&str>, unchosen: Self) -> Result<Self, UnknownSunShadows> {
        let Some(value) = value else {
            return Ok(unchosen);
        };
        Self::ALL
            .into_iter()
            .find(|choice| choice.stored() == value)
            .ok_or_else(|| UnknownSunShadows(value.to_owned()))
    }
}

pub(super) fn add(app: &mut App) {
    app.init_resource::<SunShadows>()
        .add_systems(
            PreUpdate,
            read_the_sun_shadows_setting.after(SettingsSystems::Apply),
        )
        .add_systems(
            Startup,
            register_sun_shadows_row
                .in_set(GameTabRow::SunShadows)
                .run_if(resource_exists::<GameRows>)
                .run_if(resource_exists::<HomeText>),
        );
}

/// Keeps [`SunShadows`] at the stored choice. An unknown value counts as the default and is warned
/// of once. The walks wait for the line it logs.
fn read_the_sun_shadows_setting(
    graphics: Option<Res<StartupGraphics>>,
    settings: Option<Res<Settings>>,
    mut shadows: ResMut<SunShadows>,
    mut has_warned: Local<bool>,
) {
    let stored = settings
        .as_deref()
        .and_then(|settings| settings.game_value(SUN_SHADOWS_SETTING));
    let default = SunShadows::unchosen(graphics.as_deref());
    let chosen = SunShadows::from_stored(stored, default).unwrap_or_else(|unknown| {
        if !std::mem::replace(&mut *has_warned, true) {
            warn!("{unknown}; it counts as {}", default.stored());
        }
        default
    });
    let first_read = shadows.is_added();
    if shadows.set_if_neq(chosen) || first_read {
        info!("Home sun shadows: {chosen:?}");
    }
}

fn register_sun_shadows_row(
    graphics: Option<Res<StartupGraphics>>,
    text: Res<HomeText>,
    mut rows: ResMut<GameRows>,
    mut conditions: ResMut<RowConditions>,
) {
    rows.register_game_row(sun_shadows_row(
        &text,
        SunShadows::unchosen(graphics.as_deref()),
    ))
    .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
    SHADOWS_NEED_THE_PLAIN_LIGHT.register(&text, &mut conditions);
}

/// The Game tab's "Sun shadows" row: Recorded, Live and Off.
fn sun_shadows_row(text: &HomeText, default: SunShadows) -> GameRow {
    let choice = |setting: SunShadows| GameChoice {
        value: setting.stored().to_owned(),
        label: text
            .line(&format!("sun_shadows.{}", setting.stored()))
            .to_owned(),
    };
    GameRow {
        key: SUN_SHADOWS_SETTING.to_owned(),
        label: text.line("sun_shadows.label").to_owned(),
        choices: SunShadows::ALL.map(choice).to_vec(),
        default: default.stored().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use af_home::time::{DUSK_TICK, HomeTick, TICKS_PER_DAY, tick_of_day};
    use bevy::{
        ecs::schedule::SingleThreadedExecutor, input::ButtonState, light::CascadeShadowConfig,
    };
    use gt_settings::{OpenSettings, SetGameValue};

    use super::*;
    use crate::{
        camera,
        home::{
            driver::HomeGame,
            light::{DUSK_FADE_TICKS, daylight_look, sun_and_fill},
            live_home_app, live_home_playtest_app,
            preview_light::{PreviewLight, PreviewSun},
            row_conditions::fixtures::{
                choice_value, rest_on_row, row_holding, row_is_grey, row_shows,
            },
            tests::{add_headless_visibility, stand_the_clock_at},
        },
        tests::{Scratch, key, launch_app_with, logged_by, tap},
        ui_feedback::fixtures::ui_tap,
    };

    const NOON: HomeTick = TICKS_PER_DAY / 2;
    const DUSK: HomeTick = DUSK_TICK + DUSK_FADE_TICKS / 2;
    const NIGHT: HomeTick = DUSK_TICK + DUSK_FADE_TICKS;
    /// The tabs of the Settings screen: Display, Audio, Graphics, Controls, then Game.
    const SETTINGS_TAB_COUNT: usize = 5;

    /// All of Home's light that the row, golden light, F3 or F4 could touch.
    #[derive(Debug, PartialEq)]
    struct Light {
        place: Transform,
        color: Color,
        lux: u32,
        casts_shadows: bool,
        cascade_bounds: Vec<f32>,
        sky: Color,
        /// The camera's own ambient light: colour, brightness and the lightmap switch.
        fill: Option<(Color, u32, bool)>,
    }

    fn the_sun(app: &mut App) -> Entity {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<PreviewSun>>()
            .single(world)
            .unwrap()
    }

    fn the_light(app: &mut App) -> Light {
        let sun = the_sun(app);
        let world = app.world_mut();
        let (camera, fill) = world
            .query_filtered::<(&Camera, Option<&AmbientLight>), With<PreviewLight>>()
            .single(world)
            .unwrap();
        let ClearColorConfig::Custom(sky) = camera.clear_color else {
            panic!("expected a custom sky");
        };
        let fill = fill.map(|fill| {
            (
                fill.color,
                fill.brightness.to_bits(),
                fill.affects_lightmapped_meshes,
            )
        });
        let light = world.get::<DirectionalLight>(sun).unwrap();
        Light {
            place: *world.get::<Transform>(sun).unwrap(),
            color: light.color,
            lux: light.illuminance.to_bits(),
            casts_shadows: light.shadow_maps_enabled,
            cascade_bounds: world
                .get::<CascadeShadowConfig>(sun)
                .unwrap()
                .bounds
                .clone(),
            sky,
            fill,
        }
    }

    fn white_fill(cd_m2: f32) -> Option<(Color, u32, bool)> {
        Some((Color::WHITE, cd_m2.to_bits(), true))
    }

    /// Today's light at a tick of the day: the sun Home spawns, without shadows or a fill.
    fn todays_light(tick: HomeTick) -> Light {
        let spawned = DirectionalLight::default();
        let (lux, sky) = daylight_look(tick_of_day(tick), spawned.illuminance, camera::SKY);
        Light {
            place: Transform::from_xyz(-3.0, 5.0, 2.0).looking_at(Vec3::ZERO, Vec3::Y),
            color: spawned.color,
            lux: lux.to_bits(),
            casts_shadows: false,
            cascade_bounds: CascadeShadowConfig::default().bounds,
            sky,
            fill: None,
        }
    }

    fn store(scratch: &Scratch, golden_light: &str, sun_shadows: &str) {
        let lines = format!(
            "game.{HOME_LOOK_SETTING} = {golden_light}\ngame.{SUN_SHADOWS_SETTING} = {sun_shadows}\n"
        );
        std::fs::write(scratch.0.join("settings.txt"), lines).expect("a settings file");
    }

    fn live_home(scratch: &Scratch, golden_light: &str, sun_shadows: &str) -> App {
        store(scratch, golden_light, sun_shadows);
        live_home_app(scratch, add_headless_visibility)
    }

    fn rock_city(scratch: &Scratch, sun_shadows: &str) -> App {
        store(scratch, "off", sun_shadows);
        let mut app = launch_app_with(scratch, &["--rock-city"], add_headless_visibility);
        app.update();
        app.update();
        app
    }

    /// Changes a choice in the running game, as the Settings screen does.
    fn choose(app: &mut App, key: &str, value: &str) {
        app.world_mut().write_message(SetGameValue {
            key: key.to_owned(),
            value: value.to_owned(),
        });
        app.update();
    }

    /// A live Home that has not had its first frame, logging from this thread.
    fn unstarted_live_home(scratch: &Scratch) -> App {
        let save = scratch.0.join("home-save.ron");
        let flags = ["--home", "--new", "--home-save", save.to_str().unwrap()];
        let mut app = launch_app_with(scratch, &flags, add_headless_visibility);
        app.edit_schedule(PreUpdate, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });
        app
    }

    #[test]
    fn minimum_starts_with_no_sun_shadows_and_keeps_a_manual_choice() {
        let scratch = Scratch::new("sun-shadows-minimum");
        let mut app = unstarted_live_home(&scratch);
        app.insert_resource(crate::graphics::StartupGraphics::Minimum);
        app.update();
        assert_eq!(*app.world().resource::<SunShadows>(), SunShadows::Off);
        choose(&mut app, SUN_SHADOWS_SETTING, "on");
        assert_eq!(*app.world().resource::<SunShadows>(), SunShadows::On);
    }

    #[test]
    fn sun_shadows_are_on_by_default() {
        let table = [
            (None, Ok(SunShadows::On)),
            (Some("on"), Ok(SunShadows::On)),
            (Some("off"), Ok(SunShadows::Off)),
            (Some("recorded"), Ok(SunShadows::Recorded)),
            (Some("soft"), Err(UnknownSunShadows("soft".to_owned()))),
        ];
        for (stored, expected) in table {
            assert_eq!(
                SunShadows::from_stored(stored, SunShadows::On),
                expected,
                "{stored:?}"
            );
        }
        let row = sun_shadows_row(&HomeText::builtin().expect("the home text"), SunShadows::On);
        let choices: Vec<_> = row
            .choices
            .iter()
            .map(|choice| (choice.value.as_str(), choice.label.as_str()))
            .collect();
        assert_eq!(
            choices,
            [("recorded", "Recorded"), ("on", "Live"), ("off", "Off")]
        );
        assert_eq!(row.default, "on");

        let scratch = Scratch::new("sun-shadows-default");
        let mut app = live_home_app(&scratch, add_headless_visibility);
        stand_the_clock_at(&mut app, NOON);

        assert_eq!(*app.world().resource::<SunShadows>(), SunShadows::On);
        let light = the_light(&mut app);
        assert!(light.casts_shadows);
        assert_eq!(light.fill, white_fill(400.0));
    }

    #[test]
    fn only_live_homes_own_light_follows_the_row() {
        use HomeLookSetting::{Off, On};
        let table = [
            (HomeMode::Live, Off, SunShadows::On, ViewLight::TodaysShaded),
            (HomeMode::Live, Off, SunShadows::Off, ViewLight::Todays),
            (
                HomeMode::Live,
                Off,
                SunShadows::Recorded,
                ViewLight::TodaysShaded,
            ),
            (HomeMode::Live, On, SunShadows::Recorded, ViewLight::Look),
            (HomeMode::Live, On, SunShadows::On, ViewLight::Look),
            (HomeMode::Live, On, SunShadows::Off, ViewLight::Look),
            (HomeMode::Preview, Off, SunShadows::On, ViewLight::Look),
            (HomeMode::RockCity, Off, SunShadows::Off, ViewLight::Look),
        ];
        for (mode, golden_light, shadows, expected) in table {
            assert_eq!(
                ViewLight::of(mode, golden_light, shadows),
                expected,
                "{mode:?}, golden light {golden_light:?}, shadows {shadows:?}"
            );
        }
    }

    #[test]
    fn without_a_record_recorded_is_lit_as_live() {
        let scratch = Scratch::new("sun-shadows-recorded");
        store(&scratch, "off", "recorded");
        let mut app = unstarted_live_home(&scratch);
        // The missing-folder message is emitted in PostUpdate. Keep it
        // in this test's log even while another fixture uses the task pool.
        app.edit_schedule(PostUpdate, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });
        let logged = logged_by(&scratch, || app.update());
        let reason = "recorded shadows unused: AETHERFALL_SUN_RECORD_DIR is not set";
        assert_eq!(logged.matches(reason).count(), 1, "{logged}");

        stand_the_clock_at(&mut app, NOON);

        assert_eq!(*app.world().resource::<SunShadows>(), SunShadows::Recorded);
        let light = the_light(&mut app);
        assert!(light.casts_shadows);
        assert_eq!(light.fill, white_fill(400.0));
    }

    #[test]
    fn shadows_and_fill_stand_in_the_very_first_frame() {
        let scratch = Scratch::new("sun-shadows-first-frame");

        let mut app = live_home(&scratch, "off", "on");

        // A new Month opens in the night.
        assert_eq!(app.world().resource::<HomeGame>().sim.tick(), 0);
        let light = the_light(&mut app);
        assert!(light.casts_shadows);
        assert_eq!(light.fill, white_fill(128.0));
    }

    #[test]
    fn f9_to_battle_and_back_has_shadows_and_fill_in_the_first_frame_of_home() {
        let scratch = Scratch::new("sun-shadows-f9");
        store(&scratch, "off", "on");
        let mut app = live_home_app(&scratch, |_| {});
        stand_the_clock_at(&mut app, NOON);
        let before = the_light(&mut app);
        assert!(before.casts_shadows);
        assert_eq!(before.fill, white_fill(400.0));
        let first_sun = the_sun(&mut app);

        tap(&mut app, KeyCode::F9);
        key(&mut app, KeyCode::F9, ButtonState::Pressed);
        app.update();

        assert_ne!(the_sun(&mut app), first_sun, "Home is spawned anew");
        assert_eq!(the_light(&mut app), before);
    }

    fn live_playtest_home(scratch: &Scratch, golden_light: &str, sun_shadows: &str) -> App {
        store(scratch, golden_light, sun_shadows);
        live_home_playtest_app(scratch, add_headless_visibility)
    }

    #[test]
    fn a_choice_made_in_f3s_view_shows_on_the_way_back() {
        let scratch = Scratch::new("sun-shadows-choice-in-f3");
        let mut app = live_playtest_home(&scratch, "off", "off");
        stand_the_clock_at(&mut app, NOON);
        let without = the_light(&mut app);

        tap(&mut app, KeyCode::F3);
        let rock_city = the_light(&mut app);
        choose(&mut app, SUN_SHADOWS_SETTING, "on");
        assert_eq!(the_light(&mut app), rock_city, "F3's view ignores the row");
        tap(&mut app, KeyCode::F3);
        let with = the_light(&mut app);
        assert!(with.casts_shadows);
        assert_eq!(with.fill, white_fill(400.0));

        tap(&mut app, KeyCode::F3);
        choose(&mut app, SUN_SHADOWS_SETTING, "off");
        tap(&mut app, KeyCode::F3);
        assert_eq!(the_light(&mut app), without);
    }

    #[test]
    fn an_unknown_choice_counts_as_on_and_is_warned_of_once() {
        let scratch = Scratch::new("sun-shadows-unknown");
        store(&scratch, "off", "soft");
        let mut app = unstarted_live_home(&scratch);

        let log = logged_by(&scratch, || {
            for _ in 0..3 {
                app.update();
            }
        });

        let warning = "is not recorded, on or off; it counts as on";
        assert_eq!(log.matches(warning).count(), 1, "{log}");
        assert!(the_light(&mut app).casts_shadows);
    }

    #[test]
    fn the_choice_is_logged_at_the_first_read_and_at_each_change() {
        let scratch = Scratch::new("sun-shadows-log");
        store(&scratch, "off", "on");
        let mut app = unstarted_live_home(&scratch);

        let log = logged_by(&scratch, || {
            app.update();
            app.update();
            choose(&mut app, SUN_SHADOWS_SETTING, "off");
            app.update();
        });

        assert_eq!(log.matches("Home sun shadows: On").count(), 1, "{log}");
        assert_eq!(log.matches("Home sun shadows: Off").count(), 1, "{log}");
    }

    #[test]
    fn off_is_todays_light() {
        for tick in [NOON, DUSK, NIGHT] {
            let scratch = Scratch::new(&format!("sun-shadows-off-{tick}"));
            let mut app = live_home(&scratch, "off", "off");

            stand_the_clock_at(&mut app, tick);

            assert_eq!(the_light(&mut app), todays_light(tick), "tick {tick}");
        }
    }

    #[test]
    fn on_changes_only_shadows_and_fill() {
        let scratch_on = Scratch::new("sun-shadows-day-on");
        let scratch_off = Scratch::new("sun-shadows-day-off");
        let mut on = live_home(&scratch_on, "off", "on");
        let mut off = live_home(&scratch_off, "off", "off");
        // Ticks 0 and 1 hold the start card; `light.rs` tests the fill at every tick.
        let first = 2;
        stand_the_clock_at(&mut on, first);
        stand_the_clock_at(&mut off, first);

        for tick in first..TICKS_PER_DAY {
            for app in [&mut on, &mut off] {
                let mut game = app.world_mut().resource_mut::<HomeGame>();
                af_home::testkit::run_to_tick(&mut game.sim, tick);
                app.update();
            }
            let (with, without) = (the_light(&mut on), the_light(&mut off));

            assert_eq!(
                (with.place, with.color, with.lux, with.sky),
                (without.place, without.color, without.lux, without.sky),
                "tick {tick}"
            );
            assert!(with.casts_shadows && !without.casts_shadows, "tick {tick}");
            let full_sun = DirectionalLight::default().illuminance;
            let fill = sun_and_fill(tick, full_sun, ViewLight::TodaysShaded)
                .fill_cd_m2
                .expect("a fill beside the shadows");
            assert_eq!(with.fill, white_fill(fill), "tick {tick}");
            assert_eq!(without.fill, None, "tick {tick}");
        }
    }

    #[test]
    fn on_takes_four_cascades_with_a_near_first_one() {
        let scratch = Scratch::new("sun-shadows-cascades");
        let mut app = live_home(&scratch, "off", "on");

        let bounds = the_light(&mut app).cascade_bounds;

        assert_eq!(bounds.len(), 4);
        assert_eq!(bounds[0], 90.0);
        assert!((bounds[3] - 3_900.0).abs() < 0.5, "{bounds:?}");
    }

    #[test]
    fn a_running_home_switches_both_ways_on_the_same_sun() {
        #[derive(Component, Debug, PartialEq)]
        struct OnTheSun;

        let scratch = Scratch::new("sun-shadows-switch");
        let mut app = live_home(&scratch, "off", "off");
        stand_the_clock_at(&mut app, NOON);
        let sun = the_sun(&mut app);
        app.world_mut().entity_mut(sun).insert(OnTheSun);
        let without = the_light(&mut app);

        for _ in 0..2 {
            choose(&mut app, SUN_SHADOWS_SETTING, "on");
            let with = the_light(&mut app);
            assert!(with.casts_shadows);
            assert_eq!(with.fill, white_fill(400.0));

            choose(&mut app, HOME_LOOK_SETTING, "on");
            assert_eq!(the_light(&mut app).fill, None);
            choose(&mut app, HOME_LOOK_SETTING, "off");
            assert_eq!(the_light(&mut app), with);

            choose(&mut app, SUN_SHADOWS_SETTING, "off");
            assert_eq!(the_light(&mut app), without);
        }
        assert_eq!(the_sun(&mut app), sun);
        assert_eq!(app.world().get::<OnTheSun>(sun), Some(&OnTheSun));
    }

    #[test]
    fn golden_light_is_untouched_by_the_row() {
        for tick in [NOON, DUSK, NIGHT] {
            let scratch_on = Scratch::new(&format!("sun-shadows-golden-on-{tick}"));
            let scratch_off = Scratch::new(&format!("sun-shadows-golden-off-{tick}"));
            let mut on = live_home(&scratch_on, "on", "on");
            let mut off = live_home(&scratch_off, "on", "off");

            stand_the_clock_at(&mut on, tick);
            stand_the_clock_at(&mut off, tick);

            let light = the_light(&mut on);
            assert_eq!(light, the_light(&mut off), "tick {tick}");
            assert_eq!(light.fill, None);
            assert!(light.casts_shadows);
            assert_eq!(light.cascade_bounds.len(), 2);
        }
    }

    /// Taps `key` in both games and asserts that they stand in one light afterwards.
    fn tap_both_into_one_light(on: &mut App, off: &mut App, key: KeyCode) -> Light {
        tap(on, key);
        tap(off, key);
        let light = the_light(on);
        assert_eq!(light, the_light(off), "after {key:?}");
        light
    }

    #[test]
    fn rock_city_and_its_samples_are_untouched() {
        let scratch_on = Scratch::new("sun-shadows-f3-on");
        let scratch_off = Scratch::new("sun-shadows-f3-off");
        let mut on = live_playtest_home(&scratch_on, "off", "on");
        let mut off = live_playtest_home(&scratch_off, "off", "off");
        stand_the_clock_at(&mut on, NIGHT);
        stand_the_clock_at(&mut off, NIGHT);
        let home_with = the_light(&mut on);
        let home_without = the_light(&mut off);

        for _ in 0..2 {
            let rock = tap_both_into_one_light(&mut on, &mut off, KeyCode::F3);
            assert_eq!(rock.fill, None, "live Home's fill stays behind");
            assert_eq!(rock.cascade_bounds.len(), 2);
            // Dawn, Night and the original again, then Dawn to leave from.
            for _ in 0..4 {
                tap_both_into_one_light(&mut on, &mut off, KeyCode::F4);
            }
            tap(&mut on, KeyCode::F3);
            tap(&mut off, KeyCode::F3);
            assert_eq!(the_light(&mut on), home_with);
            assert_eq!(the_light(&mut off), home_without);
        }
    }

    #[test]
    fn a_rock_city_launch_is_untouched_by_the_row() {
        let scratch_on = Scratch::new("sun-shadows-rock-on");
        let scratch_off = Scratch::new("sun-shadows-rock-off");
        let mut on = rock_city(&scratch_on, "on");
        let mut off = rock_city(&scratch_off, "off");
        assert_eq!(the_light(&mut on), the_light(&mut off));

        for _ in 0..3 {
            tap_both_into_one_light(&mut on, &mut off, KeyCode::F4);
        }
    }

    fn has_text(app: &mut App, line: &str) -> bool {
        let world = app.world_mut();
        world
            .query::<&Text>()
            .iter(world)
            .any(|text| text.0 == line)
    }

    /// Taps the tabs of the open Settings screen until the row labelled `row_label` shows.
    fn show_the_tab_with(app: &mut App, row_label: &str) {
        for _ in 0..=SETTINGS_TAB_COUNT {
            if has_text(app, row_label) {
                return;
            }
            ui_tap(app, KeyCode::Tab);
        }
        panic!("no tab showed {row_label:?}");
    }

    fn open_the_settings_tab(app: &mut App, row_label: &str) {
        app.world_mut().write_message(OpenSettings);
        app.update();
        show_the_tab_with(app, row_label);
    }

    /// The line the grey row shows, as the Home text words it.
    const GREY_REASON: &str = "Only with Golden light off";

    fn value_of(app: &mut App, row_label: &str) -> String {
        let row = row_holding(app, row_label);
        choice_value(app.world(), row)
    }

    #[test]
    fn the_row_is_grey_with_the_reason_while_golden_light_is_on() {
        let scratch = Scratch::new("sun-shadows-grey");
        let mut app = live_home(&scratch, "on", "off");
        let text = app.world().resource::<HomeText>().clone();
        let label = text.line("sun_shadows.label");

        open_the_settings_tab(&mut app, label);

        assert!(row_is_grey(&mut app, label));
        assert!(row_shows(&mut app, label, GREY_REASON));
        rest_on_row(&mut app, label);
        for key in [KeyCode::ArrowRight, KeyCode::ArrowLeft, KeyCode::Enter] {
            ui_tap(&mut app, key);
            assert_eq!(value_of(&mut app, label), text.line("sun_shadows.off"));
        }
    }

    #[test]
    fn the_row_follows_golden_light_stepped_on_the_same_tab_before_apply() {
        let scratch = Scratch::new("sun-shadows-grey-follows");
        let mut app = live_home(&scratch, "off", "on");
        let text = app.world().resource::<HomeText>().clone();
        let label = text.line("sun_shadows.label");
        let golden_light = text.line("home_look.golden_light_label");

        open_the_settings_tab(&mut app, label);
        assert!(!row_is_grey(&mut app, label));
        rest_on_row(&mut app, golden_light);
        ui_tap(&mut app, KeyCode::ArrowRight);
        assert_eq!(
            value_of(&mut app, golden_light),
            text.line("home_look.golden_light.on")
        );
        assert!(row_is_grey(&mut app, label));
        assert!(row_shows(&mut app, label, GREY_REASON));

        ui_tap(&mut app, KeyCode::ArrowRight);

        assert!(!row_is_grey(&mut app, label));
        assert!(!row_shows(&mut app, label, GREY_REASON));
        rest_on_row(&mut app, label);
        ui_tap(&mut app, KeyCode::ArrowRight);
        assert_eq!(value_of(&mut app, label), text.line("sun_shadows.off"));
    }
}
