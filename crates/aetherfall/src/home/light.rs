//! The Table's daylight curve. In live Home play the Home clock drives the Home sun's strength,
//! the fill in the shade, the Home camera's sky and [`TableLight`], which the Table glow follows;
//! the Rock City preview, F3's too, keeps F4's fixed samples. With the look, the hour also colours
//! the sun, the sky light and the haze, by the shares here (`art/look.rs`). It never turns the sun.
//! While the cloud sea of Clouds Ultra is on the screen, its storm darkens the sun and the fill, and
//! by night the clouds over the city take a share of the moon.
//!
//! Home spawns its own sun and camera and despawns them on exit, and the battle spawns its own,
//! so leaving Home needs no restore and the global `ClearColor` is never written.

use af_home::time::{DUSK_TICK, HomeTick, TICKS_PER_DAY, tick_of_day};
use bevy::{ecs::system::SystemParam, prelude::*};

use super::{
    HomeMode,
    art::{
        glow::{GlowInsert, TableLight},
        look::HomeLookSetting,
        storm::{SeaDrawn, Storm},
    },
    driver::{HomeGame, HomeSystems},
    preview_light::{PreviewLight, PreviewSun},
    previewing,
    sun_shadows::{SunShadows, ViewLight},
};

pub const NIGHT_PM: u32 = 150;
pub const DUSK_FADE_TICKS: HomeTick = 20;

const DAY_PM: u32 = 1_000;
pub(super) const DAWN_TICKS: HomeTick = TICKS_PER_DAY / 4;
/// How long the sunset's gold takes to clear to noon's light after the dawn, and to come back
/// before the dusk.
const GOLDEN_HOUR_TICKS: HomeTick = 30;
const NIGHT_SKY: Color = Color::srgb(0.025, 0.035, 0.065);
/// The fill in the shade while the sun casts shadows, in cd/m², chosen on pictures (22/12/2026).
/// By night Bevy's own 80 left black holes beside the stairs, 400 lay like fog over the city, and
/// 128 keeps the brightness Home had without shadows.
const NIGHT_FILL_CD_M2: f32 = 128.0;
const DAY_FILL_CD_M2: f32 = 400.0;
/// The daylight fraction from which the fill is the day's: the judged dusk, tick 190 of the day,
/// has all of it, and only below that does it fall to the night's.
const DAY_FILL_FROM_FRACTION: f32 = 0.5;

/// What the full storm takes of the sun and of the fill, and what its clouds give back from all
/// round as a share of the fair light on level ground. In the opening picture the city then stands
/// at 0.46 of its fair brightness at noon (storm B, the owner's choice of 22/12/2026), by a
/// calculation from the trial's pictures, whose 0.70 and 0.195 gave 0.54.
const STORM_TAKES: f32 = 0.755;
const STORM_SPREADS: f32 = 0.16;
/// The colour of what the clouds give back: slate, with a mean of 1.
const STORM_LIGHT_RGB: Vec3 = Vec3::new(0.80, 0.96, 1.24);
/// The least light on level ground in the full storm, in cd/m²: about half of a fair night's. By
/// day the storm stays far above it. By night the streets can still be told apart at it.
const LEAST_STORM_LIGHT_CD_M2: f32 = 260.0;

/// The daylight as a share of full daylight, from `NIGHT_PM / DAY_PM` at night up to 1 by day:
/// what scales the sun and the sky colour, and in Rock City the sky light and the haze.
pub(super) fn daylight_share(daylight_pm: u32) -> f32 {
    daylight_pm.clamp(NIGHT_PM, DAY_PM) as f32 / DAY_PM as f32
}

/// The daylight as the way from night (0) to day (1): what the sky palette and the glow blend by.
pub(super) fn daylight_fraction(daylight_pm: u32) -> f32 {
    let daylight_pm = daylight_pm.clamp(NIGHT_PM, DAY_PM);
    (daylight_pm - NIGHT_PM) as f32 / (DAY_PM - NIGHT_PM) as f32
}

/// 0 by day and 1 at night, by the Home clock.
pub(super) fn darkness(game: &HomeGame) -> f32 {
    1.0 - daylight_fraction(daylight_pm(tick_of_day(game.sim.tick())))
}

/// Per-mille daylight for a tick within one day, as returned by `tick_of_day`.
pub fn daylight_pm(tick_of_day: HomeTick) -> u32 {
    if tick_of_day < DAWN_TICKS {
        NIGHT_PM + (DAY_PM - NIGHT_PM) * tick_of_day / DAWN_TICKS
    } else if tick_of_day < DUSK_TICK {
        DAY_PM
    } else {
        let elapsed = (tick_of_day - DUSK_TICK).min(DUSK_FADE_TICKS);
        DAY_PM - (DAY_PM - NIGHT_PM) * elapsed / DUSK_FADE_TICKS
    }
}

/// How far the light has gone from the night's to the sunset's gold (0 to 1) at a tick of the
/// day: the way of the daylight, eased, so that the change neither starts nor stops with a jolt.
pub(super) fn gold_share(tick_of_day: HomeTick) -> f32 {
    eased(daylight_fraction(daylight_pm(tick_of_day)))
}

/// Smoothstep: 0 and 1 stay where they are, and the change is flat at both.
fn eased(share: f32) -> f32 {
    share * share * (3.0 - 2.0 * share)
}

/// How far the gold has cleared to noon's light (0 to 1) at a tick of the day. The morning mirrors
/// the evening.
pub(super) fn noon_share(tick_of_day: HomeTick) -> f32 {
    let after_the_dawn = tick_of_day.saturating_sub(DAWN_TICKS);
    let before_the_dusk = DUSK_TICK.saturating_sub(tick_of_day);
    let from_the_low_sun = after_the_dawn.min(before_the_dusk).min(GOLDEN_HOUR_TICKS);
    from_the_low_sun as f32 / GOLDEN_HOUR_TICKS as f32
}

pub(super) fn daylight_look(tick_of_day: HomeTick, illuminance: f32, sky: Color) -> (f32, Color) {
    (
        sun_lux(tick_of_day, illuminance),
        daylight_sky(tick_of_day, sky),
    )
}

fn daylight_sky(tick_of_day: HomeTick, sky: Color) -> Color {
    NIGHT_SKY.mix(&sky, daylight_share(daylight_pm(tick_of_day)))
}

fn sun_lux(tick_of_day: HomeTick, full_sun_lux: f32) -> f32 {
    full_sun_lux * daylight_share(daylight_pm(tick_of_day))
}

/// What lights live Home at one hour: the sun, which a cloud may dim, and the fill in the shade,
/// which it may not.
pub(in crate::home) struct SunAndFill {
    pub sun_lux: f32,
    /// The camera's own fill. `None` leaves the shade to Bevy's global ambient light in today's
    /// light, and to the sky light under the look.
    pub fill_cd_m2: Option<f32>,
}

/// Live Home's sun and fill at a tick of the day, in the light its view stands in.
pub(in crate::home) fn sun_and_fill(
    tick_of_day: HomeTick,
    full_sun_lux: f32,
    view_light: ViewLight,
) -> SunAndFill {
    SunAndFill {
        sun_lux: sun_lux(tick_of_day, full_sun_lux),
        fill_cd_m2: match view_light {
            ViewLight::TodaysShaded => Some(fill_beside_shadows(tick_of_day)),
            ViewLight::Look | ViewLight::Todays => None,
        },
    }
}

fn fill_beside_shadows(tick_of_day: HomeTick) -> f32 {
    let fraction = daylight_fraction(daylight_pm(tick_of_day));
    let way_to_day = (fraction / DAY_FILL_FROM_FRACTION).min(1.0);
    NIGHT_FILL_CD_M2 + (DAY_FILL_CD_M2 - NIGHT_FILL_CD_M2) * way_to_day
}

/// The sun and the camera's own fill as the weather leaves them.
struct WeatheredLight {
    sun_lux: f32,
    fill: Option<AmbientLight>,
}

impl WeatheredLight {
    fn fair(light: &SunAndFill) -> Self {
        Self {
            sun_lux: light.sun_lux,
            fill: light.fill_cd_m2.map(|brightness| AmbientLight {
                brightness,
                ..default()
            }),
        }
    }

    /// The light of `fair` weather, `storm` of the way (0 to 1) into the full storm. The camera
    /// needs a fill of its own for the clouds' colour, and `global_fill_cd_m2` is what it had in
    /// the shade without one. `sun_height` is the sine of the sun's elevation.
    fn in_storm(fair: &SunAndFill, global_fill_cd_m2: f32, sun_height: f32, storm: f32) -> Self {
        if storm <= 0.0 {
            return Self::fair(fair);
        }
        let own_fill = fair.fill_cd_m2.unwrap_or(global_fill_cd_m2);
        let level = own_fill + fair.sun_lux * sun_height.max(0.0) / std::f32::consts::PI;
        let left = 1.0 - STORM_TAKES;
        let from_the_clouds = (level * STORM_SPREADS).max(LEAST_STORM_LIGHT_CD_M2 - level * left);
        let kept = 1.0 - STORM_TAKES * storm;
        let fill = own_fill * kept + STORM_LIGHT_RGB * from_the_clouds * storm;
        let brightness = fill.max_element();
        Self {
            sun_lux: fair.sun_lux * kept,
            fill: Some(AmbientLight {
                color: Color::linear_rgb(
                    fill.x / brightness,
                    fill.y / brightness,
                    fill.z / brightness,
                ),
                brightness,
                ..default()
            }),
        }
    }
}

/// The share of the moon's light that comes through the clouds over the city, 1 by day
/// and on a clear night (`art/weather/cloud_shade.rs`).
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub(in crate::home) struct Moonlight(pub(in crate::home) f32);

impl Default for Moonlight {
    fn default() -> Self {
        Self(1.0)
    }
}

/// The weather that lights the city.
#[derive(SystemParam)]
struct Weather<'w> {
    storm: Res<'w, Storm>,
    sea: Res<'w, SeaDrawn>,
    moonlight: Res<'w, Moonlight>,
    global_fill: Res<'w, GlobalAmbientLight>,
}

impl Weather<'_> {
    /// How far the storm has come (0 to 1) in the sky the player sees. Only the cloud sea has one.
    fn storm_in_sight(&self) -> f32 {
        if self.sea.0 { self.storm.share() } else { 0.0 }
    }

    fn on(&self, fair: &SunAndFill, sun_height: f32) -> WeatheredLight {
        let under_the_clouds = SunAndFill {
            sun_lux: fair.sun_lux * self.moonlight.0,
            ..*fair
        };
        WeatheredLight::in_storm(
            &under_the_clouds,
            self.global_fill.brightness,
            sun_height,
            self.storm_in_sight(),
        )
    }
}

/// Live Home play: the clock owns the Home sun's strength, the Home camera's sky and the
/// daylight.
pub(crate) fn add_light(app: &mut App) {
    // The preview's plugins read the two choices from the settings. Play mounted without them
    // lights the Table by their defaults.
    app.init_resource::<SunShadows>()
        .init_resource::<HomeLookSetting>()
        .init_resource::<Storm>()
        .init_resource::<SeaDrawn>()
        .init_resource::<Moonlight>()
        .init_resource::<GlobalAmbientLight>()
        .add_systems(
            Update,
            (
                light_the_table,
                show_the_glow,
                dim_the_glow.run_if(resource_exists::<TableLight>),
            )
                .in_set(HomeSystems::Sync)
                .run_if(not(previewing)),
        );
}

fn light_the_table(
    mut commands: Commands,
    game: Res<HomeGame>,
    setting: Res<SunShadows>,
    golden_light: Res<HomeLookSetting>,
    weather: Weather,
    mut cameras: Query<(Entity, &mut Camera, &PreviewLight, Option<&AmbientLight>)>,
    mut suns: Query<(&mut DirectionalLight, &Transform), With<PreviewSun>>,
) {
    let Ok((entity, mut camera, original, carried_fill)) = cameras.single_mut() else {
        return;
    };
    let (full_sun_lux, full_sky) = original.original();
    let hour = tick_of_day(game.sim.tick());
    // This system runs in live Home only: F3's view has a light of its own.
    let view_light = ViewLight::of(HomeMode::Live, *golden_light, *setting);
    let fair = sun_and_fill(hour, full_sun_lux, view_light);
    let sun_height = suns
        .iter()
        .next()
        .map_or(1.0, |(_, place)| -place.forward().y);
    let light = weather.on(&fair, sun_height);
    for (mut sun, _) in &mut suns {
        if sun.illuminance != light.sun_lux {
            sun.illuminance = light.sun_lux;
        }
    }
    let sky = daylight_sky(hour, full_sky);
    if !matches!(camera.clear_color, ClearColorConfig::Custom(current) if current == sky) {
        camera.clear_color = ClearColorConfig::Custom(sky);
    }
    fill_the_shade(&mut commands, entity, carried_fill, light.fill);
}

/// Gives the camera the `wanted` fill, or takes its fill off.
fn fill_the_shade(
    commands: &mut Commands,
    camera: Entity,
    carried: Option<&AmbientLight>,
    wanted: Option<AmbientLight>,
) {
    let is_carried = |wanted: &AmbientLight| {
        carried
            .is_some_and(|fill| fill.brightness == wanted.brightness && fill.color == wanted.color)
    };
    match wanted {
        Some(wanted) if !is_carried(&wanted) => {
            commands.entity(camera).insert(wanted);
        }
        None if carried.is_some() => {
            commands.entity(camera).remove::<AmbientLight>();
        }
        _ => {}
    }
}

/// The window and lamp inserts glow in live play; Rock City shows them only for F4's samples.
fn show_the_glow(mut inserts: Query<&mut Visibility, With<GlowInsert>>) {
    for mut insert in &mut inserts {
        insert.set_if_neq(Visibility::Inherited);
    }
}

fn dim_the_glow(game: Res<HomeGame>, mut table_light: ResMut<TableLight>) {
    let daylight = daylight_pm(tick_of_day(game.sim.tick()));
    if table_light.daylight_pm != daylight {
        table_light.daylight_pm = daylight;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        home::{
            live_home_app, live_home_playtest_app,
            tests::{add_headless_visibility, stand_the_clock_at, store_the_golden_light},
        },
        tests::{Scratch, tap},
    };

    const NIGHT_TICK: HomeTick = DUSK_TICK + DUSK_FADE_TICKS;

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() <= expected * 1e-5,
            "{actual} is not {expected}"
        );
    }

    /// The sun's place and strength.
    fn the_sun(app: &mut App) -> (Transform, f32) {
        let world = app.world_mut();
        let (place, light) = world
            .query_filtered::<(&Transform, &DirectionalLight), With<PreviewSun>>()
            .single(world)
            .unwrap();
        (*place, light.illuminance)
    }

    fn assert_the_sun_weakens_and_never_turns(golden_light: &str) {
        let scratch = Scratch::new(&format!("light-follows-the-clock-{golden_light}"));
        store_the_golden_light(&scratch, golden_light);
        let mut app = live_home_app(&scratch, add_headless_visibility);
        let noon = TICKS_PER_DAY / 2;
        let dusk = DUSK_TICK + DUSK_FADE_TICKS / 2;
        let night = DUSK_TICK + DUSK_FADE_TICKS;

        stand_the_clock_at(&mut app, noon);
        let (place, at_noon) = the_sun(&mut app);
        assert_close(at_noon, 10_000.0);
        for (tick, share) in [(dusk, 0.575), (night, 0.15)] {
            stand_the_clock_at(&mut app, tick);
            let (moved, strength) = the_sun(&mut app);
            assert_eq!(moved, place);
            assert_close(strength, 10_000.0 * share);
        }
    }

    #[test]
    fn live_homes_sun_weakens_with_the_clock_and_never_turns() {
        for golden_light in ["on", "off"] {
            assert_the_sun_weakens_and_never_turns(golden_light);
        }
    }

    #[test]
    fn the_gold_follows_the_daylight_and_clears_to_noon_between_the_golden_hours() {
        assert_eq!(gold_share(NIGHT_TICK), 0.0);
        assert_eq!(gold_share(DAWN_TICKS), 1.0);
        assert_eq!(gold_share(DUSK_TICK), 1.0);
        assert!((gold_share(DUSK_TICK + DUSK_FADE_TICKS / 2) - 0.5).abs() < 0.01);
        assert_eq!(noon_share(DAWN_TICKS), 0.0);
        assert_eq!(noon_share(DUSK_TICK), 0.0);
        assert_eq!(noon_share(NIGHT_TICK), 0.0);
        assert_eq!(noon_share(TICKS_PER_DAY / 2), 1.0);
        for after_dawn in 0..=GOLDEN_HOUR_TICKS {
            assert_eq!(
                noon_share(DAWN_TICKS + after_dawn),
                noon_share(DUSK_TICK - after_dawn),
                "the morning mirrors the evening"
            );
        }
    }

    #[test]
    fn the_dusks_change_ends_as_gently_as_it_begins() {
        let change_after = |tick| gold_share(tick) - gold_share(tick + 1);
        let even_tick = 1.0 / DUSK_FADE_TICKS as f32;

        assert!(change_after(DUSK_TICK) < even_tick / 5.0);
        assert!(change_after(NIGHT_TICK - 1) < even_tick / 5.0);
        for elapsed in 0..=DUSK_FADE_TICKS {
            let both = gold_share(DUSK_TICK + elapsed) + gold_share(NIGHT_TICK - elapsed);
            assert!(
                (both - 1.0).abs() < 0.005,
                "{elapsed} ticks from an end: {both}"
            );
        }
    }

    #[test]
    fn the_daylight_rises_through_dawn_holds_and_falls_at_dusk() {
        assert_eq!(
            [0, 30, 59, 60, 179, 180, 190, 200, 239].map(daylight_pm),
            [150, 575, 985, 1_000, 1_000, 1_000, 575, 150, 150],
        );
    }

    fn fill_at(tick: HomeTick) -> f32 {
        sun_and_fill(tick, 10_000.0, ViewLight::TodaysShaded)
            .fill_cd_m2
            .expect("a fill beside the shadows")
    }

    #[test]
    fn the_fill_is_400_by_day_and_at_the_judged_dusk_and_128_at_night() {
        let noon = TICKS_PER_DAY / 2;
        assert_eq!(fill_at(noon), 400.0);
        assert_eq!(fill_at(DUSK_TICK), 400.0);
        assert_eq!(fill_at(190), 400.0);
        assert_eq!(fill_at(NIGHT_TICK), 128.0);
        assert_eq!(fill_at(0), 128.0);
        assert!((128.0..400.0).contains(&fill_at(195)));
    }

    #[test]
    fn the_fill_never_jumps_by_more_than_one_tick_of_its_line() {
        let span = DAY_FILL_CD_M2 - NIGHT_FILL_CD_M2;
        // The line's steepest tick is one of the dusk's, and the daylight is whole per mille.
        let one_tick = span / DAY_FILL_FROM_FRACTION / DUSK_FADE_TICKS as f32;
        let one_per_mille = span / DAY_FILL_FROM_FRACTION / (DAY_PM - NIGHT_PM) as f32;
        for tick in 0..TICKS_PER_DAY {
            let jump = (fill_at((tick + 1) % TICKS_PER_DAY) - fill_at(tick)).abs();
            assert!(jump <= one_tick + one_per_mille, "tick {tick}: {jump}");
        }
    }

    #[test]
    fn the_shadows_change_the_fill_and_never_the_sun() {
        for tick in 0..TICKS_PER_DAY {
            let shaded = sun_and_fill(tick, 10_000.0, ViewLight::TodaysShaded);
            for view_light in [ViewLight::Todays, ViewLight::Look] {
                let without = sun_and_fill(tick, 10_000.0, view_light);
                assert_eq!(shaded.sun_lux, without.sun_lux, "tick {tick}");
                assert_eq!(without.fill_cd_m2, None, "tick {tick}");
            }
        }
    }

    #[test]
    fn the_look_mixes_the_night_sky_into_the_original_by_the_daylight() {
        const ILLUMINANCE: f32 = 12_000.0;
        const SKY: Color = Color::linear_rgba(0.2, 0.3, 0.4, 0.8);
        for (tick, fraction) in [
            (DUSK_TICK - 1, 1.0),
            (DUSK_TICK + DUSK_FADE_TICKS / 2, 0.575),
            (DUSK_TICK + DUSK_FADE_TICKS, 0.15),
            (TICKS_PER_DAY - 1, 0.15),
            (30, 0.575),
        ] {
            assert_eq!(
                daylight_look(tick, ILLUMINANCE, SKY),
                (ILLUMINANCE * fraction, NIGHT_SKY.mix(&SKY, fraction)),
            );
        }
    }

    /// The sine of the elevation of the sun Home spawns.
    const SUN_HEIGHT: f32 = 0.811;
    const GLOBAL_FILL_CD_M2: f32 = 80.0;
    const VIEW_LIGHTS: [ViewLight; 3] =
        [ViewLight::TodaysShaded, ViewLight::Todays, ViewLight::Look];

    fn weathered(tick: HomeTick, view_light: ViewLight, storm: f32) -> WeatheredLight {
        let fair = sun_and_fill(tick, 10_000.0, view_light);
        WeatheredLight::in_storm(&fair, GLOBAL_FILL_CD_M2, SUN_HEIGHT, storm)
    }

    fn fill_rgb(light: &WeatheredLight) -> Vec3 {
        light
            .fill
            .as_ref()
            .map_or(Vec3::splat(GLOBAL_FILL_CD_M2), |fill| {
                fill.color.to_linear().to_vec3() * fill.brightness
            })
    }

    /// The mean of the three colours of the light on level ground, in cd/m².
    fn on_the_ground(light: &WeatheredLight) -> f32 {
        fill_rgb(light).element_sum() / 3.0 + light.sun_lux * SUN_HEIGHT / std::f32::consts::PI
    }

    #[test]
    fn fair_weather_leaves_every_bit_of_the_light() {
        for tick in 0..TICKS_PER_DAY {
            for view_light in VIEW_LIGHTS {
                let fair = sun_and_fill(tick, 10_000.0, view_light);
                let light = weathered(tick, view_light, 0.0);
                assert_eq!(light.sun_lux.to_bits(), fair.sun_lux.to_bits());
                assert_eq!(
                    light
                        .fill
                        .map(|fill| (fill.brightness.to_bits(), fill.color)),
                    fair.fill_cd_m2.map(|fill| (fill.to_bits(), Color::WHITE)),
                    "tick {tick}"
                );
            }
        }
    }

    #[test]
    fn the_city_only_darkens_as_the_storm_comes_and_never_jumps() {
        const STEPS: u16 = 200;
        for tick in [TICKS_PER_DAY / 2, 190, 195, NIGHT_TICK] {
            for view_light in VIEW_LIGHTS {
                let fair = on_the_ground(&weathered(tick, view_light, 0.0));
                let mut before = fair;
                for step in 1..=STEPS {
                    let storm = f32::from(step) / f32::from(STEPS);
                    let now = on_the_ground(&weathered(tick, view_light, storm));
                    assert!(now < before, "tick {tick}, storm {storm}");
                    assert!(before - now < fair * 0.01, "tick {tick}, storm {storm}");
                    before = now;
                }
            }
        }
    }

    #[test]
    fn the_full_storm_leaves_the_days_share_and_the_nights_least_light() {
        let at_noon = |storm| {
            on_the_ground(&weathered(
                TICKS_PER_DAY / 2,
                ViewLight::TodaysShaded,
                storm,
            ))
        };
        let left = 1.0 - STORM_TAKES + STORM_SPREADS;
        assert_close(at_noon(1.0), at_noon(0.0) * left);
        for tick in 0..TICKS_PER_DAY {
            let light = weathered(tick, ViewLight::TodaysShaded, 1.0);
            assert!(
                on_the_ground(&light) >= LEAST_STORM_LIGHT_CD_M2 * 0.999,
                "tick {tick}"
            );
        }
    }

    #[test]
    fn the_storms_shade_is_cool() {
        let shade = fill_rgb(&weathered(TICKS_PER_DAY / 2, ViewLight::TodaysShaded, 1.0));
        assert!(shade.x < shade.y && shade.y < shade.z, "{shade}");
    }

    /// The storm by hand, and for one frame whether the sky of the cloud sea stands, which takes a
    /// render world to come true.
    fn set_the_weather(app: &mut App, storm: f32, is_sea_drawn: bool) {
        app.insert_resource(Storm::at(storm));
        app.insert_resource(SeaDrawn(is_sea_drawn));
        app.update();
    }

    type LightInPlay = (u32, Option<(u32, Color)>);

    /// The sun's strength, and the brightness and colour of the camera's own fill.
    fn light_in_play(app: &mut App) -> LightInPlay {
        let (_, sun_lux) = the_sun(app);
        let world = app.world_mut();
        let fill = world
            .query_filtered::<Option<&AmbientLight>, With<PreviewLight>>()
            .single(world)
            .unwrap()
            .map(|fill| (fill.brightness.to_bits(), fill.color));
        (sun_lux.to_bits(), fill)
    }

    #[test]
    fn the_storm_darkens_live_home_only_under_the_cloud_sea_and_gives_the_light_back() {
        for golden_light in ["on", "off"] {
            let scratch = Scratch::new(&format!("light-in-the-storm-{golden_light}"));
            store_the_golden_light(&scratch, golden_light);
            let mut app = live_home_app(&scratch, add_headless_visibility);
            for tick in [TICKS_PER_DAY / 2, NIGHT_TICK] {
                stand_the_clock_at(&mut app, tick);
                let fair = light_in_play(&mut app);

                // Clouds Off, Low and High, and Ultra before its maps are there.
                set_the_weather(&mut app, 1.0, false);
                assert_eq!(light_in_play(&mut app), fair, "tick {tick}, no sea");

                set_the_weather(&mut app, 1.0, true);
                let (stormy_sun, stormy_fill) = light_in_play(&mut app);
                assert_close(
                    f32::from_bits(stormy_sun),
                    f32::from_bits(fair.0) * (1.0 - STORM_TAKES),
                );
                assert!(stormy_fill.is_some_and(|(_, color)| color != Color::WHITE));

                set_the_weather(&mut app, 0.0, true);
                assert_eq!(light_in_play(&mut app), fair, "tick {tick}, fair again");
            }
        }
    }

    #[test]
    fn the_preview_and_the_way_back_to_home_carry_no_storm_too_many() {
        let scratch = Scratch::new("light-in-the-storm-f3");
        let mut app = live_home_playtest_app(&scratch, add_headless_visibility);
        stand_the_clock_at(&mut app, TICKS_PER_DAY / 2);
        app.add_systems(PreUpdate, |mut sea: ResMut<SeaDrawn>| sea.0 = true);
        set_the_weather(&mut app, 1.0, true);
        let stormy = light_in_play(&mut app);

        tap(&mut app, KeyCode::F3);
        let (sun_lux, fill) = light_in_play(&mut app);
        assert_eq!((f32::from_bits(sun_lux), fill), (10_000.0, None));

        tap(&mut app, KeyCode::F3);
        app.update();
        assert_eq!(light_in_play(&mut app), stormy);
    }
}
