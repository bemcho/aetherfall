//! The light on the falling water: the sky's by the hour of the day.

use bevy::prelude::*;

use super::super::clear_sky::{ByHour, by_hour};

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
/// How much of the sky's light above, level and below white mist in the open gives back.
const MIST_GIVES_BACK: Vec3 = Vec3::new(0.52, 0.24, 0.11);
/// How much an hour is dusk: nothing at noon and nothing at night.
const DUSK_SHARE: ByHour = by_hour([0.0; 3], [1.0; 3], [0.0; 3]);
/// How bright each linear channel looks.
const LUMINANCE: Vec3 = Vec3::new(0.2126, 0.7152, 0.0722);

/// The sky's light above, level and below, in cd/m².
#[derive(Clone, Copy, Debug)]
struct SkyLight {
    zenith: Vec3,
    horizon: Vec3,
    nadir: Vec3,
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

    /// The light white mist in the open has from the sky: the waterfall's spray and the workshop
    /// steam both take their colour from it.
    fn on_mist(&self) -> Vec3 {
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
