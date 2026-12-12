//! Player-facing Home copy and clock labels.

use af_home::{
    data::CalendarRules,
    rate::HomeSpeed,
    time::{Day, DayPhase},
};
use serde::Deserialize;
use std::{collections::BTreeMap, fs, path::Path};

const TEXT_RON: &str = include_str!("../../../../data/home/text.ron");

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextEntry {
    pub text: String,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub source: String,
}

#[derive(Debug)]
pub struct HomeText {
    entries: BTreeMap<String, TextEntry>,
}

impl HomeText {
    pub fn parse(text: &str) -> Result<Self, String> {
        let values: BTreeMap<String, ron::Value> =
            ron::from_str(text).map_err(|error| format!("text.ron: (parse): {error}"))?;
        let mut entries = BTreeMap::new();
        for (key, value) in values {
            let entry: TextEntry = value
                .into_rust()
                .map_err(|error| format!("text.ron: {key}: {error}"))?;
            if entry.text.is_empty() {
                return Err(format!("text.ron: {key}: empty text"));
            }
            entries.insert(key, entry);
        }
        Ok(Self { entries })
    }

    pub fn builtin() -> Result<Self, String> {
        Self::parse(TEXT_RON)
    }

    pub fn from_dir(dir: &Path) -> Result<Self, String> {
        let path = dir.join("home/text.ron");
        let text =
            fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        Self::parse(&text)
    }

    pub fn entry(&self, key: &str) -> &TextEntry {
        self.entries
            .get(key)
            .unwrap_or_else(|| panic!("text.ron: {key}: missing key"))
    }

    pub fn line(&self, key: &str) -> &str {
        &self.entry(key).text
    }

    pub fn list(&self, prefix: &str) -> Vec<&str> {
        (0..)
            .map_while(|index| self.entries.get(&format!("{prefix}.{index}")))
            .map(|entry| entry.text.as_str())
            .collect()
    }
}

pub fn date_line(cal: &CalendarRules, day: Day) -> String {
    let date = cal.date_of(day);
    format!("Year {}, Month {}, day {}", date.year, date.month, date.day)
}

pub fn phase_name(text: &HomeText, phase: DayPhase) -> &str {
    text.line(match phase {
        DayPhase::Dawn => "clock.dawn",
        DayPhase::Work => "clock.work",
        DayPhase::Commons => "clock.commons",
        DayPhase::Night => "clock.night",
    })
}

pub fn speed_label(text: &HomeText, speed: HomeSpeed) -> &str {
    text.line(match speed {
        HomeSpeed::Paused => "clock.paused",
        HomeSpeed::One => "clock.speed_1x",
        HomeSpeed::Three => "clock.speed_3x",
    })
}

pub fn clock_line(
    text: &HomeText,
    cal: &CalendarRules,
    day: Day,
    phase: DayPhase,
    speed: HomeSpeed,
) -> String {
    format!(
        "{}, {}, {}",
        date_line(cal, day),
        phase_name(text, phase),
        speed_label(text, speed)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use af_home::data::HomeData;

    #[test]
    fn the_date_line_follows_the_30_day_month() {
        let cal = HomeData::builtin().unwrap().calendar;
        assert_eq!(date_line(&cal, 1), "Year 340, Month 1, day 1");
        assert_eq!(date_line(&cal, 31), "Year 340, Month 2, day 1");
        assert_eq!(date_line(&cal, 45), "Year 340, Month 2, day 15");
    }

    #[test]
    fn the_clock_line_adds_the_phase_and_the_speed() {
        let cal = HomeData::builtin().unwrap().calendar;
        let text = HomeText::builtin().unwrap();
        assert_eq!(
            clock_line(&text, &cal, 1, DayPhase::Dawn, HomeSpeed::One),
            "Year 340, Month 1, day 1, Dawn, 1x"
        );
        assert_eq!(
            clock_line(&text, &cal, 9, DayPhase::Night, HomeSpeed::Three),
            "Year 340, Month 1, day 9, Night, 3x"
        );
        assert_eq!(speed_label(&text, HomeSpeed::Paused), "Paused");
    }

    #[test]
    fn numbered_entries_list_in_order_until_the_first_gap() {
        let text = HomeText::parse(
            r#"{
                "a.1": (text: "one"),
                "a.0": (text: "zero"),
                "a.10": (text: "ten"),
                "a.2": (text: "two"),
            }"#,
        )
        .unwrap();
        assert_eq!(text.list("a"), ["zero", "one", "two"]);
        assert!(text.list("missing").is_empty());
    }

    #[test]
    fn a_broken_text_entry_names_its_key() {
        for (source, message) in [
            (r#"{ "a.b": (draft: true) }"#, "text"),
            (r#"{ "a.b": (text: "") }"#, "empty text"),
            (r#"{ "a.b": (text: "x", colour: 1) }"#, "colour"),
        ] {
            let error = HomeText::parse(source).unwrap_err();
            let detail = error.strip_prefix("text.ron: a.b: ").unwrap();
            assert!(detail.contains(message), "{error}");
        }
        let syntax_error = HomeText::parse(r#"{ "a.b": ("#).unwrap_err();
        assert!(
            syntax_error.starts_with("text.ron: (parse):"),
            "{syntax_error}"
        );
    }

    #[test]
    #[should_panic(expected = "places.nowhere")]
    fn a_missing_text_key_panics_naming_it() {
        HomeText::builtin().unwrap().entry("places.nowhere");
    }

    #[test]
    fn the_placeholder_texts_are_drafts_with_sources() {
        let text = HomeText::builtin().unwrap();
        for key in ["placeholder.start_card", "placeholder.begin"] {
            let entry = text.entry(key);
            assert!(entry.draft);
            assert!(!entry.source.is_empty());
        }
        let label = text.entry("places.weigh_house");
        assert!(!label.draft);
        assert!(label.source.is_empty());
    }
}
