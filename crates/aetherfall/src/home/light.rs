//! The Table's daylight curve and projection onto a lighting baseline.

use af_home::time::{DUSK_TICK, HomeTick, TICKS_PER_DAY};
use bevy::prelude::*;

pub const NIGHT_PM: u32 = 150;
pub const DUSK_FADE_TICKS: HomeTick = 20;

const DAY_PM: u32 = 1_000;
pub(super) const DAWN_TICKS: HomeTick = TICKS_PER_DAY / 4;
const NIGHT_SKY: Color = Color::srgb(0.025, 0.035, 0.065);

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
    let fraction = daylight_pm(tick_of_day) as f32 / DAY_PM as f32;
    (illuminance * fraction, NIGHT_SKY.mix(&sky, fraction))
}

#[cfg(test)]
#[derive(Resource)]
pub(crate) struct BattleLook {
    light: Entity,
    illuminance: f32,
    clear: Color,
}

/// Capture the baseline once the shared directional light is available.
///
/// An existing snapshot is kept, so a repeated run cannot adopt an already
/// dimmed light or sky as the baseline.
#[cfg(test)]
pub(crate) fn save_battle_look(
    mut commands: Commands,
    saved: Option<Res<BattleLook>>,
    lights: Query<(Entity, &DirectionalLight)>,
    clear: Res<ClearColor>,
) {
    if saved.is_some() {
        return;
    }
    if let Ok((entity, light)) = lights.single() {
        commands.insert_resource(BattleLook {
            light: entity,
            illuminance: light.illuminance,
            clear: clear.0,
        });
    }
}

/// Project the current simulation tick onto the saved illuminance and sky.
#[cfg(test)]
pub(crate) fn apply_daylight(
    In(tick): In<HomeTick>,
    look: Option<Res<BattleLook>>,
    mut lights: Query<&mut DirectionalLight>,
    mut clear: ResMut<ClearColor>,
) {
    let Some(look) = look else { return };
    let Ok(mut light) = lights.get_mut(look.light) else {
        return;
    };
    (light.illuminance, clear.0) = daylight_look(
        af_home::time::tick_of_day(tick),
        look.illuminance,
        look.clear,
    );
}

/// Restore the captured values and discard the snapshot.
#[cfg(test)]
pub(crate) fn restore_battle_look(
    mut commands: Commands,
    look: Option<Res<BattleLook>>,
    mut lights: Query<&mut DirectionalLight>,
    mut clear: ResMut<ClearColor>,
) {
    let Some(look) = look else { return };
    if let Ok(mut light) = lights.get_mut(look.light) {
        light.illuminance = look.illuminance;
    }
    clear.0 = look.clear;
    commands.remove_resource::<BattleLook>();
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    const BATTLE_ILLUMINANCE: f32 = 12_000.0;
    const BATTLE_SKY: Color = Color::linear_rgba(0.2, 0.3, 0.4, 0.8);

    fn shared_look() -> (World, Entity) {
        let mut world = World::new();
        world.insert_resource(ClearColor(BATTLE_SKY));
        let light = world
            .spawn(DirectionalLight {
                illuminance: BATTLE_ILLUMINANCE,
                ..default()
            })
            .id();
        world.run_system_once(save_battle_look).unwrap();
        (world, light)
    }

    fn lighting(world: &World, light: Entity) -> (f32, Color) {
        (
            world.get::<DirectionalLight>(light).unwrap().illuminance,
            world.resource::<ClearColor>().0,
        )
    }

    #[test]
    fn daylight_rises_through_dawn_holds_and_falls_at_dusk() {
        assert_eq!(
            [0, 30, 59, 60, 179, 180, 190, 200, 239].map(daylight_pm),
            [150, 575, 985, 1_000, 1_000, 1_000, 575, 150, 150],
        );
    }

    #[test]
    fn the_light_and_sky_fade_at_dusk_and_brighten_at_the_next_dawn() {
        let (mut world, light) = shared_look();
        for (tick, fraction) in [
            (DUSK_TICK - 1, 1.0),
            (DUSK_TICK, 1.0),
            (DUSK_TICK + DUSK_FADE_TICKS / 2, 0.575),
            (DUSK_TICK + DUSK_FADE_TICKS, 0.15),
            (TICKS_PER_DAY - 1, 0.15),
            (TICKS_PER_DAY, 0.15),
            (TICKS_PER_DAY + 30, 0.575),
            (TICKS_PER_DAY + 60, 1.0),
        ] {
            world.run_system_once_with(apply_daylight, tick).unwrap();
            assert_eq!(
                lighting(&world, light),
                (
                    BATTLE_ILLUMINANCE * fraction,
                    NIGHT_SKY.mix(&BATTLE_SKY, fraction),
                ),
            );
        }
    }

    #[test]
    fn applying_the_same_tick_reuses_the_saved_light_and_sky() {
        let (mut world, light) = shared_look();
        for _ in 0..3 {
            world
                .run_system_once_with(apply_daylight, DUSK_TICK + DUSK_FADE_TICKS)
                .unwrap();
            assert_eq!(
                lighting(&world, light),
                (BATTLE_ILLUMINANCE * 0.15, NIGHT_SKY.mix(&BATTLE_SKY, 0.15)),
            );
        }
    }

    #[test]
    fn saving_again_keeps_the_original_battle_light_and_sky() {
        let (mut world, light) = shared_look();
        world.run_system_once_with(apply_daylight, 0).unwrap();
        world.run_system_once(save_battle_look).unwrap();
        world.run_system_once_with(apply_daylight, 0).unwrap();
        assert_eq!(
            lighting(&world, light),
            (BATTLE_ILLUMINANCE * 0.15, NIGHT_SKY.mix(&BATTLE_SKY, 0.15)),
        );

        world.run_system_once(restore_battle_look).unwrap();
        let (illuminance, sky) = lighting(&world, light);
        assert_eq!(illuminance.to_bits(), BATTLE_ILLUMINANCE.to_bits());
        assert_eq!(sky, BATTLE_SKY);
    }

    #[test]
    fn restoring_recovers_the_exact_battle_light_and_sky() {
        let (mut world, light) = shared_look();
        world.run_system_once_with(apply_daylight, 0).unwrap();
        let (illuminance, sky) = lighting(&world, light);
        assert!(illuminance < BATTLE_ILLUMINANCE);
        assert_ne!(sky, BATTLE_SKY);

        world.run_system_once(restore_battle_look).unwrap();
        let (illuminance, sky) = lighting(&world, light);
        assert_eq!(illuminance.to_bits(), BATTLE_ILLUMINANCE.to_bits());
        assert_eq!(sky, BATTLE_SKY);
        assert!(!world.contains_resource::<BattleLook>());
    }
}
