//! How large people are in the city: `data/home/city_scale.ron` declares how many city units a
//! real metre is. What is about people is written in real metres and goes through it.

use std::fmt;

use bevy::prelude::Resource;
use serde::Deserialize;

const CITY_SCALE_RON: &str = include_str!("../../../../data/home/city_scale.ron");

#[derive(Resource, Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CityScale {
    city_units_per_m: f32,
}

#[derive(Debug)]
pub enum CityScaleError {
    Syntax(ron::error::SpannedError),
    NotALength(f32),
}

impl fmt::Display for CityScaleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(error) => write!(f, "{error}"),
            Self::NotALength(units) => {
                write!(
                    f,
                    "a real metre must be more than 0 city units, not {units}"
                )
            }
        }
    }
}

impl std::error::Error for CityScaleError {}

impl Default for CityScale {
    /// The scale the game is built with.
    fn default() -> Self {
        Self::shipped()
    }
}

impl CityScale {
    pub fn parse(text: &str) -> Result<Self, CityScaleError> {
        let scale: Self = ron::from_str(text).map_err(CityScaleError::Syntax)?;
        let units = scale.city_units_per_m;
        if units.is_finite() && units > 0.0 {
            Ok(scale)
        } else {
            Err(CityScaleError::NotALength(units))
        }
    }

    /// The scale the game is built with. Its test reads it, so a fault never ships.
    pub fn shipped() -> Self {
        Self::parse(CITY_SCALE_RON).unwrap_or_else(|error| panic!("city_scale.ron: {error}"))
    }

    /// `real_m` real metres in city units. A speed in metres a second becomes city units a second.
    pub fn metres(self, real_m: f32) -> f32 {
        real_m * self.city_units_per_m
    }

    /// `units` city units in real metres.
    pub fn real(self, units: f32) -> f32 {
        units / self.city_units_per_m
    }

    #[cfg(test)]
    pub fn of(city_units_per_m: f32) -> Self {
        Self { city_units_per_m }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::{Path, PathBuf},
    };

    use super::*;

    const NAME: &str = "city_units_per_m";

    /// Whether `text` gives the number a value.
    fn states_the_number(text: &str) -> bool {
        text.match_indices(NAME).any(|(at, name)| {
            let after = text[at + name.len()..].trim_start();
            after.strip_prefix(':').is_some_and(|value| {
                value
                    .trim_start()
                    .starts_with(|first: char| first.is_ascii_digit())
            })
        })
    }

    fn files_stating_the_number(folder: &Path) -> Vec<PathBuf> {
        let entries = fs::read_dir(folder).unwrap_or_else(|error| panic!("{folder:?}: {error}"));
        entries
            .flat_map(|entry| {
                let path = entry.expect("a folder lists its entries").path();
                if path.is_dir() {
                    return files_stating_the_number(&path);
                }
                let bytes = fs::read(&path).unwrap_or_else(|error| panic!("{path:?}: {error}"));
                let is_stating = states_the_number(&String::from_utf8_lossy(&bytes));
                is_stating.then_some(path).into_iter().collect()
            })
            .collect()
    }

    #[test]
    fn the_number_stands_in_data_home_city_scale_ron_and_nowhere_else() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let stating: Vec<PathBuf> = ["data", "crates"]
            .iter()
            .flat_map(|folder| files_stating_the_number(&root.join(folder)))
            .collect();
        assert_eq!(stating, [root.join("data/home/city_scale.ron")]);
    }

    #[test]
    fn a_metre_is_the_declared_number_of_city_units() {
        let scale = CityScale::shipped();
        assert_eq!(scale.metres(1.0), scale.city_units_per_m);
        assert_eq!(scale.metres(2.0), scale.city_units_per_m * 2.0);
        assert_eq!(scale.metres(0.0), 0.0);
    }

    #[test]
    fn a_number_that_is_no_length_is_refused() {
        for units in ["0.0", "-1.0", "inf"] {
            let refused = CityScale::parse(&format!("({NAME}: {units})"));
            assert!(
                matches!(refused, Err(CityScaleError::NotALength(_))),
                "{units}: {refused:?}"
            );
        }
    }
}
