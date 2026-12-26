//! Presentation time runs from 05:00 to the next 05:00 (hour 29).

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SolarHour(pub f32);

pub fn solar_hour(tick_of_day: u32) -> SolarHour {
    const HOURS: [(u32, f32); 8] = [
        (0, 5.),
        (30, 6.),
        (60, 9.),
        (120, 13.),
        (140, 15.),
        (180, 19.),
        (200, 21.),
        (240, 29.),
    ];
    for &[(start, low), (end, high)] in HOURS.array_windows() {
        if tick_of_day <= end {
            let part = (tick_of_day - start) as f32 / (end - start) as f32;
            return SolarHour(low + (high - low) * part);
        }
    }
    SolarHour(29.)
}

#[derive(Clone, Copy, Debug)]
pub struct Air {
    pub celsius: f32,
    pub clouds: f32,
    pub storm: f32,
    pub daylight: bool,
}

impl Air {
    pub fn rain(self) -> f32 {
        let t = ((self.storm - 0.45) / 0.55).clamp(0., 1.);
        t * t * (3. - 2. * t)
    }
}

pub fn air(SolarHour(hour): SolarHour, clouds: f32, storm: f32) -> Air {
    let warmth = if hour <= 15. {
        (hour - 5.) / 10.
    } else {
        (29. - hour) / 14.
    };
    let mut air = Air {
        celsius: 20. + (12. - 4. * clouds) * warmth,
        clouds,
        storm,
        daylight: (5.0..19.0).contains(&hour),
    };
    air.celsius -= 3. * air.rain();
    air
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daylight_tracks_the_home_fade_and_preview_samples() {
        for (tick, hour) in [
            (0, 5.),
            (30, 6.),
            (45, 7.5),
            (60, 9.),
            (120, 13.),
            (140, 15.),
            (180, 19.),
            (200, 21.),
            (220, 25.),
            (240, 29.),
        ] {
            assert_eq!(solar_hour(tick), SolarHour(hour));
            assert_eq!(air(solar_hour(tick), 0., 0.).daylight, tick < 180);
        }
    }

    #[test]
    fn july_air_follows_the_underlying_weather() {
        for (tick, clouds, storm, expected) in [
            (30, 0., 0., 21.2),
            (120, 0., 0., 29.6),
            (120, 1., 0., 26.4),
            (120, 1., 1., 23.4),
            (200, 0., 0., 26.9),
            (140, 0., 0., 32.),
            (0, 1., 0., 20.),
            (240, 0., 0., 20.),
        ] {
            let sample = air(solar_hour(tick), clouds, storm);
            assert!((sample.celsius - expected).abs() < 0.1, "{sample:?}");
            assert_eq!(sample.clouds, clouds);
        }
    }
}
