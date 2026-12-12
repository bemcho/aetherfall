use crate::time::Day;
use serde::{Deserialize, Serialize};
use std::{fmt, fs, path::Path};
const HOME_RON: &str = include_str!("../../../data/home/home.ron");
const MONTHS_PER_YEAR: u16 = 12; // V2 L470

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HomeData {
    pub clock: ClockRules,
    pub calendar: CalendarRules,
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClockRules {
    pub month_days: Day,
    pub fast_from_day: Day,
    pub fast_multiplier: u32,
    pub hash_every_ticks: u32,
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CalendarRules {
    pub year: u16,
    pub month: u16,
    pub days_per_month: Day,
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CalendarDate {
    pub year: u16,
    pub month: u16,
    pub day: Day,
}
impl CalendarRules {
    pub fn date_of(&self, day: Day) -> CalendarDate {
        let offset = day - 1;
        CalendarDate {
            year: self.year,
            month: self.month + offset / self.days_per_month,
            day: offset % self.days_per_month + 1,
        }
    }
    fn validate(&self, days: Day) -> Result<(), HomeDataError> {
        if self.days_per_month == 0 {
            return Err(HomeDataError::new(
                "calendar.days_per_month",
                "must be positive",
            ));
        }
        if !(1..=MONTHS_PER_YEAR).contains(&self.month)
            || days / self.days_per_month > MONTHS_PER_YEAR - self.month
        {
            return Err(HomeDataError::new(
                "calendar.month",
                "start and close must fall within the same year",
            ));
        }
        Ok(())
    }
}
impl ClockRules {
    fn validate(&self) -> Result<(), HomeDataError> {
        if self.month_days == 0 || self.month_days == Day::MAX {
            return Err(HomeDataError::new(
                "clock.month_days",
                "must allow at least one day and a closing dawn",
            ));
        }
        if !(1..=self.month_days + 1).contains(&self.fast_from_day) {
            return Err(HomeDataError::new(
                "clock.fast_from_day",
                "must fall between day 1 and the close",
            ));
        }
        if self.fast_multiplier == 0 {
            return Err(HomeDataError::new(
                "clock.fast_multiplier",
                "must be positive",
            ));
        }
        if self.hash_every_ticks == 0 {
            return Err(HomeDataError::new(
                "clock.hash_every_ticks",
                "must be positive",
            ));
        }
        Ok(())
    }
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HomeDataError {
    pub file: String,
    pub field: String,
    pub message: String,
}
impl HomeDataError {
    fn new(field: &str, message: impl ToString) -> Self {
        Self {
            file: "home.ron".into(),
            field: field.into(),
            message: message.to_string(),
        }
    }
}
impl fmt::Display for HomeDataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}: {}", self.file, self.field, self.message)
    }
}
impl std::error::Error for HomeDataError {}
impl HomeData {
    pub fn builtin() -> Result<Self, HomeDataError> {
        Self::parse(HOME_RON)
    }
    pub fn from_dir(dir: &Path) -> Result<Self, HomeDataError> {
        let path = dir.join("home/home.ron");
        let text = fs::read_to_string(&path)
            .map_err(|e| HomeDataError::new("(read)", format!("{}: {e}", path.display())))?;
        Self::parse(&text)
    }
    pub fn parse(home_ron: &str) -> Result<Self, HomeDataError> {
        let data: Self = ron::from_str(home_ron).map_err(|e| HomeDataError::new("(parse)", e))?;
        data.clock.validate()?;
        data.calendar.validate(data.clock.month_days)?;
        Ok(data)
    }
    pub fn hash(&self) -> u64 {
        let text = ron::to_string(self).expect("serializable home rules");
        af_sim::hash::fnv1a(text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_builtin_home_data_loads_with_the_spec_values() {
        let data = HomeData::builtin().unwrap();
        assert_eq!(
            data.clock,
            ClockRules {
                month_days: 45,
                fast_from_day: 16,
                fast_multiplier: 3,
                hash_every_ticks: 60
            }
        );
        assert_eq!(
            data.calendar,
            CalendarRules {
                year: 340,
                month: 1,
                days_per_month: 30
            }
        );
    }
    #[test]
    fn the_calendar_has_30_day_months() {
        let calendar = HomeData::builtin().unwrap().calendar;
        for (slice, month, day) in [(1, 1, 1), (30, 1, 30), (31, 2, 1), (45, 2, 15), (46, 2, 16)] {
            assert_eq!(
                calendar.date_of(slice),
                CalendarDate {
                    year: 340,
                    month,
                    day
                }
            );
        }
    }
    #[test]
    fn a_broken_home_file_names_the_file_and_the_field() {
        for (old, new, field) in [
            ("month_days: 45", "month_days: 0", "clock.month_days"),
            ("month_days: 45", "month_days: 65535", "clock.month_days"),
            (
                "fast_from_day: 16",
                "fast_from_day: 47",
                "clock.fast_from_day",
            ),
            (
                "fast_multiplier: 3",
                "fast_multiplier: 0",
                "clock.fast_multiplier",
            ),
            (
                "hash_every_ticks: 60",
                "hash_every_ticks: 0",
                "clock.hash_every_ticks",
            ),
            ("month: 1", "month: 13", "calendar.month"),
            ("month: 1", "month: 12", "calendar.month"),
            (
                "days_per_month: 30",
                "days_per_month: 0",
                "calendar.days_per_month",
            ),
        ] {
            let text = HOME_RON.replace(old, new);
            let error = HomeData::parse(&text).unwrap_err();
            assert_eq!(error.file, "home.ron");
            assert_eq!(error.field, field);
        }
        for (text, detail) in [
            (HOME_RON.replace("clock: (", "clock: (speed: 2,"), "speed"),
            ("(clock: (".to_owned(), "1:"),
        ] {
            let err = HomeData::parse(&text).unwrap_err();
            assert_eq!(err.field, "(parse)");
            assert!(err.to_string().contains("home.ron"));
            assert!(err.message.contains(detail), "{err}");
        }
    }
    #[test]
    fn from_dir_reads_home_ron_under_home() {
        let dir = std::env::temp_dir().join(format!("af-home-data-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("home")).unwrap();
        std::fs::write(dir.join("home/home.ron"), HOME_RON).unwrap();
        let loaded = HomeData::from_dir(&dir);
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(loaded.unwrap(), HomeData::builtin().unwrap());
    }
    #[test]
    fn the_data_hash_follows_the_values_not_the_text() {
        let hash = HomeData::builtin().unwrap().hash();
        let spaced = HOME_RON.replace("//", " // note ").replace('\n', "\r\n");
        assert_eq!(HomeData::parse(&spaced).unwrap().hash(), hash);
        assert_ne!(
            HomeData::parse(&HOME_RON.replace("fast_from_day: 16", "fast_from_day: 17"))
                .unwrap()
                .hash(),
            hash
        );
    }
}
