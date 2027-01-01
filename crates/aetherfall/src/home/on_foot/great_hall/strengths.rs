//! How strong each light of the great hall is.
//!
//! The numbers are in `data/home/great_hall_light.ron`, which is built in. A changed copy of that
//! file, in the player's data folder or named by a variable, is read when a walk begins, so a wrong
//! brightness needs no new build.

use std::{
    ffi::OsString,
    fmt, fs, io,
    path::{Path, PathBuf},
};

use bevy::prelude::*;
use serde::Deserialize;

use super::recorded_light::BoxTop;
use crate::home::on_foot::{OnFoot, OnFootSystems};

pub(super) const BUILT_IN_STRENGTHS: &str =
    include_str!("../../../../../../data/home/great_hall_light.ron");
/// Names a changed file of strengths, instead of the one in the player's data folder.
const STRENGTHS_VARIABLE: &str = "AETHERFALL_HALL_LIGHT";
const STRENGTHS_IN_DATA: &str = "walk/great_hall_light.ron";

/// A strength by day, and in the evening and all night.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct DayNight {
    pub(super) day: f32,
    pub(super) night: f32,
}

impl DayNight {
    /// The strength when `day` of the day's light is left, from 0 to 1.
    pub(super) fn at(self, day: f32) -> f32 {
        self.night.lerp(self.day, day)
    }
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct WindowStrengths {
    pub(super) beside_the_record: DayNight,
    pub(super) alone: DayNight,
    pub(super) range: f32,
    pub(super) radius: f32,
    /// How far a light stands from the wall.
    pub(super) inward: f32,
}

/// How strong each light of the hall is, as `great_hall_light.ron` says.
#[derive(Resource, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub(in crate::home::on_foot) struct HallStrengths {
    pub(super) recorded: DayNight,
    pub(super) box_top: BoxTop,
    hall_takes: f32,
    pub(super) windows: WindowStrengths,
    wall_lamps: f32,
}

/// Why a file of strengths cannot be used.
#[derive(Debug)]
enum StrengthsError {
    Unreadable(io::Error),
    Syntax(ron::error::SpannedError),
    NoStrength { name: &'static str, value: f32 },
    MoreThanAll(f32),
    NoWayDown(BoxTop),
    OutsideTheBox(f32),
}

impl fmt::Display for StrengthsError {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Unreadable(error) => write!(formatter, "{error}"),
            Self::Syntax(error) => write!(formatter, "{error}"),
            Self::NoStrength { name, value } => {
                write!(formatter, "{name} is {value}, not a number of 0 or more")
            }
            Self::MoreThanAll(share) => write!(formatter, "hall_takes is {share}, more than 1"),
            Self::NoWayDown(top) => write!(
                formatter,
                "box_top.whole_within_m is {}, not less than low_beyond_m, {}",
                top.whole_within_m, top.low_beyond_m
            ),
            Self::OutsideTheBox(low) => {
                write!(formatter, "box_top.low is {low}, not inside the box")
            }
        }
    }
}

impl std::error::Error for StrengthsError {}

impl HallStrengths {
    pub(in crate::home::on_foot) fn built_in() -> Self {
        Self::parse(BUILT_IN_STRENGTHS).unwrap_or_else(|error| {
            panic!("aetherfall cannot start: great_hall_light.ron: {error}")
        })
    }

    /// The share of the light all round that the hall's own surfaces take, from 0 to 1.
    pub(in crate::home::on_foot) fn hall_takes(&self) -> f32 {
        self.hall_takes
    }

    /// The lumens of each lamp on the hall's wall.
    pub(in crate::home::on_foot) fn wall_lamps(&self) -> f32 {
        self.wall_lamps
    }

    fn parse(text: &str) -> Result<Self, StrengthsError> {
        let strengths: Self = ron::from_str(text).map_err(StrengthsError::Syntax)?;
        strengths.checked()
    }

    fn checked(self) -> Result<Self, StrengthsError> {
        let WindowStrengths {
            beside_the_record,
            alone,
            range,
            radius,
            inward,
        } = self.windows;
        let numbers = [
            ("recorded.day", self.recorded.day),
            ("recorded.night", self.recorded.night),
            ("box_top.low", self.box_top.low),
            ("box_top.whole_within_m", self.box_top.whole_within_m),
            ("box_top.low_beyond_m", self.box_top.low_beyond_m),
            ("hall_takes", self.hall_takes),
            ("windows.beside_the_record.day", beside_the_record.day),
            ("windows.beside_the_record.night", beside_the_record.night),
            ("windows.alone.day", alone.day),
            ("windows.alone.night", alone.night),
            ("windows.range", range),
            ("windows.radius", radius),
            ("windows.inward", inward),
            ("wall_lamps", self.wall_lamps),
        ];
        let is_a_strength = |value: f32| value.is_finite() && value >= 0.;
        if let Some(&(name, value)) = numbers.iter().find(|(_, value)| !is_a_strength(*value)) {
            return Err(StrengthsError::NoStrength { name, value });
        }
        if self.hall_takes > 1. {
            return Err(StrengthsError::MoreThanAll(self.hall_takes));
        }
        if self.box_top.whole_within_m >= self.box_top.low_beyond_m {
            return Err(StrengthsError::NoWayDown(self.box_top));
        }
        if !self.box_top.is_inside_the_box() {
            return Err(StrengthsError::OutsideTheBox(self.box_top.low));
        }
        Ok(self)
    }

    fn read(path: &Path) -> Result<Self, StrengthsError> {
        let text = fs::read_to_string(path).map_err(StrengthsError::Unreadable)?;
        Self::parse(&text)
    }
}

/// Where a changed file of strengths would be.
#[derive(Resource, Debug, PartialEq)]
pub(super) enum ChangedStrengths {
    /// Named on purpose, so it has to be there.
    Named(PathBuf),
    /// In the player's data folder, which ordinarily holds none.
    InTheDataFolder(PathBuf),
    Nowhere,
}

impl ChangedStrengths {
    fn of_the_player() -> Self {
        Self::at(
            std::env::var_os(STRENGTHS_VARIABLE),
            gt_settings::data_folder(crate::GAME_ID).ok(),
        )
    }

    fn at(named: Option<OsString>, data_folder: Option<PathBuf>) -> Self {
        match (named, data_folder) {
            (Some(path), _) => Self::Named(path.into()),
            (None, Some(folder)) => Self::InTheDataFolder(folder.join(STRENGTHS_IN_DATA)),
            (None, None) => Self::Nowhere,
        }
    }

    /// The changed file's strengths, or none where no file was asked for and none is there.
    fn changed(&self) -> Result<Option<(&Path, HallStrengths)>, (&Path, StrengthsError)> {
        let (path, has_to_be_there) = match self {
            Self::Named(path) => (path, true),
            Self::InTheDataFolder(path) => (path, false),
            Self::Nowhere => return Ok(None),
        };
        match HallStrengths::read(path) {
            Ok(changed) => Ok(Some((path, changed))),
            Err(StrengthsError::Unreadable(error))
                if !has_to_be_there && error.kind() == io::ErrorKind::NotFound =>
            {
                Ok(None)
            }
            Err(error) => Err((path, error)),
        }
    }

    /// The changed file's strengths where there is a good one, else the built-in ones.
    fn strengths(&self) -> HallStrengths {
        match self.changed() {
            Ok(Some((path, changed))) => {
                info!(
                    "Walk on foot: the great hall's light as {} says",
                    path.display()
                );
                changed
            }
            Ok(None) => HallStrengths::built_in(),
            Err((path, error)) => {
                warn!(
                    "Walk on foot: the great hall keeps its built-in light, {}: {error}",
                    path.display()
                );
                HallStrengths::built_in()
            }
        }
    }
}

pub(super) fn add(app: &mut App) {
    app.insert_resource(HallStrengths::built_in())
        .insert_resource(ChangedStrengths::of_the_player())
        .add_systems(
            Update,
            // A step before the lamps are hung, so that they hang with these numbers.
            read_the_strengths
                .run_if(resource_added::<OnFoot>)
                .in_set(OnFootSystems::Step),
        );
}

fn read_the_strengths(changed: Res<ChangedStrengths>, mut strengths: ResMut<HallStrengths>) {
    *strengths = changed.strengths();
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;
    use crate::tests::Scratch;

    /// Fails if a number of the file that is built in changes without this test.
    #[test]
    fn the_built_in_strengths_are_the_ones_of_the_file() {
        let pair = |day, night| DayNight { day, night };
        assert_eq!(
            HallStrengths::built_in(),
            HallStrengths {
                recorded: pair(700., 800.),
                box_top: BoxTop {
                    low: 101.,
                    whole_within_m: 8.,
                    low_beyond_m: 11.,
                },
                hall_takes: 1.,
                windows: WindowStrengths {
                    beside_the_record: pair(300_000., 80_000.),
                    alone: pair(35_000_000., 10_000_000.),
                    range: 60.,
                    radius: 6.,
                    inward: 14.,
                },
                wall_lamps: 250_000.,
            }
        );
    }

    fn changed_file(scratch: &Scratch, text: &str) -> ChangedStrengths {
        let path = scratch.0.join("great_hall_light.ron");
        std::fs::write(&path, text).expect("a changed file");
        ChangedStrengths::Named(path)
    }

    /// Fails if a changed file is not taken, or not read anew at the next walk.
    #[test]
    fn a_changed_file_wins_and_is_read_anew_at_each_start() {
        let scratch = Scratch::new("hall-light-changed");
        let mut app = App::new();
        app.insert_resource(HallStrengths::built_in());
        for (number, lamps) in [("1234.0", 1234.), ("5678.0", 5678.)] {
            let text = BUILT_IN_STRENGTHS.replace("250000.0", number);
            app.insert_resource(changed_file(&scratch, &text));
            app.world_mut()
                .run_system_once(read_the_strengths)
                .expect("a walk begins");
            let strengths = app.world().resource::<HallStrengths>();
            assert_eq!(strengths.wall_lamps(), lamps);
        }
    }

    /// Fails if no file, or a bad one, gives anything but the built-in numbers.
    #[test]
    fn no_file_a_damaged_one_and_bad_numbers_leave_the_built_in_strengths() {
        let scratch = Scratch::new("hall-light-bad");
        let built_in = HallStrengths::built_in();
        assert_eq!(ChangedStrengths::Nowhere.strengths(), built_in);
        let folder = ChangedStrengths::Named(scratch.0.clone());
        assert_eq!(folder.strengths(), built_in);
        let with = |old: &str, new: &str| BUILT_IN_STRENGTHS.replacen(old, new, 1);
        for bad in [
            String::new(),
            "(recorded: (day: 1.0".to_owned(),
            with("wall_lamps: 250000.0,", ""),
            with("wall_lamps", "wall_lamp"),
            with("radius: 6.0,", "radius: 6.0, shadows: 1.0,"),
            with("night: 80000.0", "night: -1.0"),
            with("inward: 14.0", "inward: inf"),
            with("day: 700.0", "day: NaN"),
            with("hall_takes: 1.0", "hall_takes: 1.5"),
        ] {
            assert_ne!(bad, BUILT_IN_STRENGTHS);
            assert!(HallStrengths::parse(&bad).is_err(), "{bad}");
            assert_eq!(changed_file(&scratch, &bad).strengths(), built_in);
        }
    }

    /// Fails if a missing file that was named goes unreported, or the data folder's does not.
    #[test]
    fn only_the_data_folder_may_be_without_the_file_in_silence() {
        let scratch = Scratch::new("hall-light-missing");
        let missing = scratch.0.join("none.ron");
        let named = ChangedStrengths::Named(missing.clone());
        assert!(matches!(
            named.changed(),
            Err((path, StrengthsError::Unreadable(_))) if path == missing
        ));
        assert_eq!(named.strengths(), HallStrengths::built_in());
        let in_the_folder = ChangedStrengths::InTheDataFolder(missing);
        assert!(matches!(in_the_folder.changed(), Ok(None)));
        assert_eq!(in_the_folder.strengths(), HallStrengths::built_in());
        let damaged = scratch.0.join("damaged.ron");
        std::fs::write(&damaged, "(").expect("a damaged file");
        let damaged = ChangedStrengths::InTheDataFolder(damaged);
        assert!(matches!(
            damaged.changed(),
            Err((_, StrengthsError::Syntax(_)))
        ));
    }

    /// Fails if the variable no longer wins over the data folder, or names a file that may be missing.
    #[test]
    fn a_named_file_comes_before_the_data_folders() {
        let folder = PathBuf::from("data");
        let named = ChangedStrengths::at(Some("light.ron".into()), Some(folder.clone()));
        assert_eq!(named, ChangedStrengths::Named("light.ron".into()));
        assert_eq!(
            ChangedStrengths::at(None, Some(folder.clone())),
            ChangedStrengths::InTheDataFolder(folder.join(STRENGTHS_IN_DATA))
        );
        assert_eq!(ChangedStrengths::at(None, None), ChangedStrengths::Nowhere);
    }

    /// Fails if a top that has no way down, or lies outside the box, is let through.
    #[test]
    fn a_box_top_that_cannot_be_is_refused() {
        let parse = |old: &str, new: &str| {
            assert!(BUILT_IN_STRENGTHS.contains(old), "{old}");
            HallStrengths::parse(&BUILT_IN_STRENGTHS.replacen(old, new, 1))
        };
        for within in ["whole_within_m: 11.0", "whole_within_m: 12.0"] {
            assert!(matches!(
                parse("whole_within_m: 8.0", within),
                Err(StrengthsError::NoWayDown(_))
            ));
        }
        for low in ["low: 0.0", "low: 56.0", "low: 125.5"] {
            assert!(matches!(
                parse("low: 101.0", low),
                Err(StrengthsError::OutsideTheBox(_))
            ));
        }
        assert!(parse("low: 101.0", "low: 125.0").is_ok());
    }

    /// Fails if the error no longer says which number is wrong.
    #[test]
    fn a_refused_number_is_named() {
        let text = BUILT_IN_STRENGTHS.replace("radius: 6.0", "radius: -6.0");
        let error = HallStrengths::parse(&text).expect_err("a negative radius");
        assert_eq!(
            error.to_string(),
            "windows.radius is -6, not a number of 0 or more"
        );
    }
}
