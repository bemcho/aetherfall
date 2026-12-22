//! The Table's daylight curve. In live Home play the Home clock drives the Home sun's strength,
//! the fill in the shade, the Home camera's sky and [`TableLight`], which the Table glow follows;
//! the Rock City preview, F3's too, keeps F4's fixed samples. With the look, the hour also colours
//! the sun, the sky light and the haze, by the shares here (`art/look.rs`). It never turns the sun.
//!
//! Home spawns its own sun and camera and despawns them on exit, and the battle spawns its own,
//! so leaving Home needs no restore and the global `ClearColor` is never written.

use af_home::time::{DUSK_TICK, HomeTick, TICKS_PER_DAY, tick_of_day};
use bevy::prelude::*;

use super::{
    HomeMode,
    art::{
        glow::{GlowInsert, TableLight},
        look::HomeLookSetting,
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

/// Live Home play: the clock owns the Home sun's strength, the Home camera's sky and the
/// daylight.
pub(crate) fn add_light(app: &mut App) {
    // The preview's plugins read the two choices from the settings. Play mounted without them
    // lights the Table by their defaults.
    app.init_resource::<SunShadows>()
        .init_resource::<HomeLookSetting>()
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
    mut cameras: Query<(Entity, &mut Camera, &PreviewLight, Option<&AmbientLight>)>,
    mut suns: Query<&mut DirectionalLight, With<PreviewSun>>,
) {
    let Ok((entity, mut camera, original, carried_fill)) = cameras.single_mut() else {
        return;
    };
    let (full_sun_lux, full_sky) = original.original();
    let hour = tick_of_day(game.sim.tick());
    // This system runs in live Home only: F3's view has a light of its own.
    let view_light = ViewLight::of(HomeMode::Live, *golden_light, *setting);
    let light = sun_and_fill(hour, full_sun_lux, view_light);
    for mut sun in &mut suns {
        if sun.illuminance != light.sun_lux {
            sun.illuminance = light.sun_lux;
        }
    }
    let sky = daylight_sky(hour, full_sky);
    if !matches!(camera.clear_color, ClearColorConfig::Custom(current) if current == sky) {
        camera.clear_color = ClearColorConfig::Custom(sky);
    }
    fill_the_shade(&mut commands, entity, carried_fill, light.fill_cd_m2);
}

/// Gives the camera a white fill of `wanted` cd/m², or takes its fill off.
fn fill_the_shade(
    commands: &mut Commands,
    camera: Entity,
    carried: Option<&AmbientLight>,
    wanted: Option<f32>,
) {
    match wanted {
        Some(brightness) if carried.is_none_or(|fill| fill.brightness != brightness) => {
            commands.entity(camera).insert(AmbientLight {
                brightness,
                ..default()
            });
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
            live_home_app,
            tests::{add_headless_visibility, stand_the_clock_at, store_the_golden_light},
        },
        tests::Scratch,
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
}
