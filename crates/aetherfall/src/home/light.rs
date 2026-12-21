//! The Table's daylight curve. In live Home play the Home clock drives the Home sun's strength,
//! the Home camera's sky and [`TableLight`], which the Table glow, the sky light and the haze
//! follow; the Rock City preview, F3's too, keeps F4's fixed samples. The hour never turns or
//! tints the sun.
//!
//! Home spawns its own sun and camera and despawns them on exit, and the battle spawns its own,
//! so leaving Home needs no restore and the global `ClearColor` is never written.

use af_home::time::{DUSK_TICK, HomeTick, TICKS_PER_DAY, tick_of_day};
use bevy::prelude::*;

use super::{
    art::glow::{GlowInsert, TableLight},
    driver::{HomeGame, HomeSystems},
    preview_light::{PreviewLight, PreviewSun},
    previewing,
};

pub const NIGHT_PM: u32 = 150;
pub const DUSK_FADE_TICKS: HomeTick = 20;

const DAY_PM: u32 = 1_000;
pub(super) const DAWN_TICKS: HomeTick = TICKS_PER_DAY / 4;
const NIGHT_SKY: Color = Color::srgb(0.025, 0.035, 0.065);

/// The daylight as a share of full daylight, from `NIGHT_PM / DAY_PM` at night up to 1 by day:
/// what scales the sun, the sky colour, the sky light and the haze.
pub(super) fn daylight_share(daylight_pm: u32) -> f32 {
    daylight_pm.clamp(NIGHT_PM, DAY_PM) as f32 / DAY_PM as f32
}

/// The daylight as the way from night (0) to day (1): what the sky palette and the glow blend by.
pub(super) fn daylight_fraction(daylight_pm: u32) -> f32 {
    let daylight_pm = daylight_pm.clamp(NIGHT_PM, DAY_PM);
    (daylight_pm - NIGHT_PM) as f32 / (DAY_PM - NIGHT_PM) as f32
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

pub(super) fn daylight_look(tick_of_day: HomeTick, illuminance: f32, sky: Color) -> (f32, Color) {
    let fraction = daylight_share(daylight_pm(tick_of_day));
    (illuminance * fraction, NIGHT_SKY.mix(&sky, fraction))
}

/// Live Home play: the clock owns the Home sun's strength, the Home camera's sky and the
/// daylight.
pub(crate) fn add_light(app: &mut App) {
    app.add_systems(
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
    game: Res<HomeGame>,
    mut cameras: Query<(&mut Camera, &PreviewLight)>,
    mut suns: Query<&mut DirectionalLight, With<PreviewSun>>,
) {
    let Ok((mut camera, original)) = cameras.single_mut() else {
        return;
    };
    let (illuminance, sky) = original.original();
    let (illuminance, sky) = daylight_look(tick_of_day(game.sim.tick()), illuminance, sky);
    for mut sun in &mut suns {
        if sun.illuminance != illuminance {
            sun.illuminance = illuminance;
        }
    }
    if !matches!(camera.clear_color, ClearColorConfig::Custom(current) if current == sky) {
        camera.clear_color = ClearColorConfig::Custom(sky);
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
pub(super) mod tests {
    use af_home::testkit;
    use bevy::light::GeneratedEnvironmentMapLight;

    use super::*;
    use crate::{
        home::{driver::HomeSpeed, live_home_app, tests::add_headless_visibility},
        tests::Scratch,
    };

    /// Stands the Home clock, paused, at `tick` of a Month begun on day 1, and draws the frame.
    pub(in crate::home) fn stand_the_clock_at(app: &mut App, tick: HomeTick) {
        let mut sim = testkit::home();
        testkit::start_day1(&mut sim);
        testkit::run_to_tick(&mut sim, tick);
        let mut game = app.world_mut().resource_mut::<HomeGame>();
        game.sim = sim;
        game.speed = HomeSpeed::Paused;
        app.update();
    }

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() <= expected * 1e-5,
            "{actual} is not {expected}"
        );
    }

    /// The sun, the sky light and the haze at full daylight times `share`. Returns the sun's place
    /// and tint, which the hour must not move.
    fn assert_the_daylight(app: &mut App, share: f32) -> (Transform, Color) {
        let world = app.world_mut();
        let sun = world
            .query_filtered::<Entity, With<PreviewSun>>()
            .single(world)
            .unwrap();
        let camera = world
            .query_filtered::<Entity, With<PreviewLight>>()
            .single(world)
            .unwrap();
        let light = world.get::<DirectionalLight>(sun).unwrap();
        let sky_light = world.get::<GeneratedEnvironmentMapLight>(camera).unwrap();
        let haze = world.get::<DistanceFog>(camera).unwrap().color.to_linear();
        let full_haze = Color::srgb(0.58, 0.45, 0.38).to_linear();

        assert_close(light.illuminance, 10_000.0 * share);
        assert_close(sky_light.intensity, 1_200.0 * share);
        assert_close(haze.red, full_haze.red * share);
        assert_close(haze.green, full_haze.green * share);
        assert_close(haze.blue, full_haze.blue * share);
        (*world.get::<Transform>(sun).unwrap(), light.color)
    }

    #[test]
    fn live_homes_sun_sky_light_and_fog_follow_the_clock_under_a_sun_that_stands_still() {
        let scratch = Scratch::new("light-follows-the-clock");
        let mut app = live_home_app(&scratch, add_headless_visibility);
        let noon = TICKS_PER_DAY / 2;
        let dusk = DUSK_TICK + DUSK_FADE_TICKS / 2;
        let night = DUSK_TICK + DUSK_FADE_TICKS;

        stand_the_clock_at(&mut app, noon);
        let sun = assert_the_daylight(&mut app, 1.0);
        stand_the_clock_at(&mut app, dusk);
        assert_eq!(assert_the_daylight(&mut app, 0.575), sun);
        stand_the_clock_at(&mut app, night);
        assert_eq!(assert_the_daylight(&mut app, 0.15), sun);
    }

    #[test]
    fn the_daylight_rises_through_dawn_holds_and_falls_at_dusk() {
        assert_eq!(
            [0, 30, 59, 60, 179, 180, 190, 200, 239].map(daylight_pm),
            [150, 575, 985, 1_000, 1_000, 1_000, 575, 150, 150],
        );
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
}
