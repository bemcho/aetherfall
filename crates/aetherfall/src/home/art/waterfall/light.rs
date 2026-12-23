//! The light on the falling water: the sun, the sky by the hour of the day, and by night the quay's
//! lamps at the lip.

use af_home::time::tick_of_day;
use bevy::{ecs::system::SystemParam, prelude::*};

use super::{
    super::clear_sky::{ByHour, by_hour},
    HeldFall,
};
use crate::home::{
    HomeMode,
    art::{
        city::CityRoot,
        look::{HomeLookSetting, view_carries_the_look},
    },
    driver::HomeGame,
    light::{daylight_fraction, daylight_pm},
    preview_light::PreviewSun,
};

/// The sky's light above, level and below in cd/m²: the city's own environment by day, warmer from
/// above at dusk and dimmer at night, where white water would glow in it.
const ZENITH: ByHour = by_hour(
    [270.0, 510.0, 900.0],
    [360.0, 320.0, 400.0],
    [22.5, 39.0, 93.0],
);
const HORIZON: ByHour = by_hour(
    [840.0, 960.0, 1_050.0],
    [1_852.5, 1_072.5, 585.0],
    [50.0, 78.0, 138.0],
);
const NADIR: ByHour = by_hour(
    [570.0, 495.0, 405.0],
    [682.5, 487.5, 429.0],
    [25.0, 31.0, 50.0],
);
/// What the full storm takes of the sky's light. The sun dims by itself (`home/light.rs`).
const STORM_TAKES: f32 = 0.6;
/// How much of the sky's light above, level and below white mist in the open gives back.
const MIST_GIVES_BACK: Vec3 = Vec3::new(0.52, 0.24, 0.11);
/// How much an hour is dusk: nothing at noon and nothing at night.
const DUSK_SHARE: ByHour = by_hour([0.0; 3], [1.0; 3], [0.0; 3]);
/// How bright each linear channel looks.
const LUMINANCE: Vec3 = Vec3::new(0.2126, 0.7152, 0.0722);

/// The sky's light above, level and below, in cd/m².
#[derive(Clone, Copy, Debug)]
pub(super) struct SkyLight {
    pub(super) zenith: Vec3,
    pub(super) horizon: Vec3,
    pub(super) nadir: Vec3,
}

impl SkyLight {
    /// The fair sky's at `daylight`, from night (0) over dusk (0.5) to noon (1).
    fn at(daylight: f32) -> Self {
        Self {
            zenith: ZENITH.at(daylight),
            horizon: HORIZON.at(daylight),
            nadir: NADIR.at(daylight),
        }
    }

    /// This sky in a storm of `storm`, from none (0) to the full one (1).
    fn in_a_storm(self, storm: f32) -> Self {
        let kept = 1.0 - STORM_TAKES * storm;
        Self {
            zenith: self.zenith * kept,
            horizon: self.horizon * kept,
            nadir: self.nadir * kept,
        }
    }

    /// The light white mist in the open has from the sky: the waterfall's spray and the workshop
    /// steam both take their colour from it.
    pub(super) fn on_mist(&self) -> Vec3 {
        self.zenith * MIST_GIVES_BACK.x
            + self.horizon * MIST_GIVES_BACK.y
            + self.nadir * MIST_GIVES_BACK.z
    }
}

/// The colour the sky of an hour gives white mist, of luminance 1, and how much the hour is dusk.
/// The workshop steam keeps its own light and takes this colour as far as it is dusk.
pub(in crate::home::art) fn evening_light(daylight: f32) -> Vec4 {
    let mist = SkyLight::at(daylight).on_mist();
    (mist / mist.dot(LUMINANCE)).extend(DUSK_SHARE.at(daylight).x)
}

/// The light on the water, before the camera's exposure.
#[derive(Clone, Copy, Debug)]
pub(super) struct FallLight {
    pub(super) to_sun: Vec3,
    /// Colour times lux.
    pub(super) sun: Vec3,
    pub(super) sky: SkyLight,
    /// How far the lamps are lit, 0 by day and 1 at night.
    lamps_lit: f32,
}

impl FallLight {
    /// Each lamp's light a metre away, colour times candela.
    pub(super) fn lamp(&self) -> Vec3 {
        let candela = LAMP_LUMENS / (4.0 * std::f32::consts::PI);
        LAMP_RGB * candela * self.lamps_lit
    }
}

/// What the light on the water follows.
#[derive(SystemParam)]
pub(super) struct LightOnTheFall<'w, 's> {
    suns: Query<'w, 's, (&'static Transform, &'static DirectionalLight), With<PreviewSun>>,
    evening: Evening<'w>,
}

impl LightOnTheFall<'_, '_> {
    /// The light at `daylight`, from night (0) to noon (1), in a storm of `storm`.
    pub(super) fn at(&self, daylight: f32, storm: f32) -> FallLight {
        let (to_sun, sun) = self
            .suns
            .single()
            .map_or((Vec3::Y, Vec3::ZERO), |(at, sun)| {
                (
                    *at.back(),
                    sun.color.to_linear().to_vec3() * sun.illuminance,
                )
            });
        FallLight {
            to_sun,
            sun,
            sky: SkyLight::at(daylight).in_a_storm(storm),
            lamps_lit: self.evening.lit_share(),
        }
    }
}

// ---- The quay's lamps --------------------------------------------------------------------------

/// The quay's three lamps nearest the lip, from the city root (`LAMPS` in the shader).
const LAMPS: [Vec3; 3] = [
    Vec3::new(219.25, 4.41, 270.0),
    Vec3::new(244.84, 5.10, 268.0),
    Vec3::new(192.85, 5.10, 268.0),
];
const LAMP_RGB: Vec3 = Vec3::new(1.0, 0.46, 0.15);
/// One lamp's light at full night, in lumens, and its reach.
const LAMP_LUMENS: f32 = 1_800_000.0;
const LAMP_RANGE_M: f32 = 32.0;

/// The light of one of the quay's lamps, which the city's own lamps do not cast on stone.
#[derive(Component)]
pub(super) struct QuayLamp;

/// Three warm lights stand at the lip while the real waterfall does.
pub(super) fn hang_the_lamps(
    mut commands: Commands,
    held: Res<HeldFall>,
    roots: Query<Entity, With<CityRoot>>,
    lamps: Query<Entity, With<QuayLamp>>,
) {
    if !held.stands() {
        for lamp in &lamps {
            commands.entity(lamp).despawn();
        }
    } else if lamps.is_empty()
        && let Ok(root) = roots.single()
    {
        commands.entity(root).with_children(|root| {
            for place in LAMPS {
                root.spawn(quay_lamp(place));
            }
        });
    }
}

fn quay_lamp(place: Vec3) -> impl Bundle {
    (
        QuayLamp,
        PointLight {
            color: Color::linear_rgb(LAMP_RGB.x, LAMP_RGB.y, LAMP_RGB.z),
            intensity: 0.0,
            range: LAMP_RANGE_M,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_translation(place),
    )
}

pub(super) fn light_the_lamps(evening: Evening, mut lamps: Query<&mut PointLight, With<QuayLamp>>) {
    let lumens = LAMP_LUMENS * evening.lit_share();
    for mut lamp in &mut lamps {
        if lamp.intensity != lumens {
            lamp.intensity = lumens;
        }
    }
}

/// What the Home clock and the view say of the lamps, as for the halls' windows (`hall_lights.rs`).
#[derive(SystemParam)]
pub(super) struct Evening<'w> {
    mode: Option<Res<'w, HomeMode>>,
    golden: Option<Res<'w, HomeLookSetting>>,
    game: Option<Res<'w, HomeGame>>,
}

impl Evening<'_> {
    /// 0 by day and under the golden look's own light, 1 at full night.
    fn lit_share(&self) -> f32 {
        let (Some(mode), Some(golden), Some(game)) = (&self.mode, &self.golden, &self.game) else {
            return 0.0;
        };
        if view_carries_the_look(**mode, **golden) {
            return 0.0;
        }
        1.0 - daylight_fraction(daylight_pm(tick_of_day(game.sim.tick())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MARCH_SOURCE: &str = include_str!("../../../../../../assets/shaders/home_waterfall.wesl");

    #[test]
    fn the_evening_is_warm_and_noon_and_night_are_none() {
        let dusk = evening_light(0.5);
        assert!(dusk.x > dusk.y && dusk.y > dusk.z, "{dusk}");
        assert_eq!(dusk.w, 1.0);
        for daylight in [0.0, 1.0] {
            assert_eq!(evening_light(daylight).w, 0.0, "{daylight}");
        }
    }

    #[test]
    fn the_evening_comes_and_goes_without_a_jump() {
        const STEPS: u16 = 200;
        const LARGEST_STEP: f32 = 0.05;
        let hours: Vec<Vec4> = (0..=STEPS)
            .map(|step| evening_light(f32::from(step) / f32::from(STEPS)))
            .collect();
        for pair in hours.windows(2) {
            let step = (pair[1] - pair[0]).abs().max_element();
            assert!(step < LARGEST_STEP, "{} then {}", pair[0], pair[1]);
        }
    }

    #[test]
    fn the_evenings_colour_makes_nothing_brighter() {
        for daylight in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let brightness = evening_light(daylight).truncate().dot(LUMINANCE);
            assert!(
                (brightness - 1.0).abs() < 1.0e-5,
                "{daylight}: {brightness}"
            );
        }
    }

    #[test]
    fn a_storm_dims_the_spray_and_leaves_its_colour() {
        let fair = SkyLight::at(0.5);
        let storm = fair.in_a_storm(1.0);
        let left = storm.on_mist() / fair.on_mist();
        assert!(
            left.abs_diff_eq(Vec3::splat(1.0 - STORM_TAKES), 1.0e-5),
            "{left}"
        );
    }

    #[test]
    fn the_shader_keeps_the_lamps() {
        let reach = format!("const LAMP_RANGE_M: f32 = {LAMP_RANGE_M:?};");
        assert!(MARCH_SOURCE.contains(&reach), "the shader lost: {reach}");
        for lamp in LAMPS {
            let place = format!("vec3<f32>({:.2}, {:.2}, {:.1})", lamp.x, lamp.y, lamp.z);
            assert!(MARCH_SOURCE.contains(&place), "no lamp at {place}");
        }
    }

    /// Both read the one function: the spray through the uniform's `mist`, the steam through the
    /// weather's `evening`.
    #[test]
    fn the_spray_and_the_steam_take_the_same_sky() {
        assert!(MARCH_SOURCE.contains("let sky = fall.mist.rgb * "));
        for daylight in [0.0, 0.3, 0.5, 0.8, 1.0] {
            let spray = SkyLight::at(daylight).on_mist();
            let steam = evening_light(daylight).truncate();
            let apart = (spray.normalize() - steam.normalize()).length();
            assert!(apart < 1.0e-5, "{daylight}: {spray} and {steam}");
        }
    }
}
