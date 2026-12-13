//! Player-facing Home copy and clock labels.

use af_home::{
    data::CalendarRules,
    rate::HomeSpeed,
    time::{Day, DayPhase},
};
use serde::Deserialize;
use std::{collections::BTreeMap, fs, path::Path};

const TEXT_RON: &str = include_str!("../../../../data/home/text.ron");

// Required keys (M10 Tasks 10 to 12, M11 Task 6) and the fields their callers substitute.
const HUD_LINES: &[(&str, &[&str])] = &[
    ("measures.hearth", &[]),
    ("measures.guard", &[]),
    ("measures.accord", &[]),
    ("cause.shelf", &[]),
    ("cause.use_say", &["use"]),
    ("cause.use_button", &["use"]),
    ("cause.echo", &[]),
    ("cause.trust.area_favoured", &["faction"]),
    ("cause.trust.area_wary", &["faction"]),
    ("cause.trust.result_win", &["faction"]),
    ("cause.trust.result_loss", &["faction"]),
    ("cause.trust.set_down", &["faction"]),
    ("cause.trust.kept_covenant", &["faction"]),
    ("no_change", &[]),
    ("purse.aether", &[]),
    ("purse.benches", &[]),
    ("pegs.today", &[]),
    ("pegs.weighing", &[]),
    ("pegs.lamp_out", &[]),
    ("pegs.covenant", &[]),
    ("pegs.trial", &["n"]),
    ("pegs.job_done", &["n"]),
    ("pegs.nets_pay", &["aether"]),
    ("pegs.shelf_ready", &[]),
    ("stack.title", &[]),
    ("stack.you", &[]),
    ("stack.shorten", &[]),
    ("stack.days_left", &["n"]),
    ("stack.day_left", &[]),
    ("jobs.ask_question", &[]),
    ("jobs.mending_nets", &[]),
    ("jobs.ready_use", &[]),
    ("hall.working", &["bench", "job", "done", "needed"]),
    ("hall.paused", &["bench", "job", "done", "needed"]),
    ("hall.idle", &["bench"]),
    ("bench_view.idle", &[]),
    ("bench_view.paused", &[]),
    ("bench_view.proved_at", &["d"]),
    ("bench_view.done_at", &["d"]),
    ("bench_view.days_label", &[]),
    (
        "bench_view.research_detail",
        &["field", "tier", "aether", "lp"],
    ),
    ("bench_view.nets_detail", &["aether"]),
    ("bench_view.stop", &[]),
    ("bench_view.fly_to", &[]),
    ("away.nursing", &["d"]),
    ("away.mending_tear", &["d"]),
    ("away.lantern_nets", &["d"]),
    ("alerts.project_done", &["job", "d"]),
    ("alerts.bench_free", &["n", "d"]),
    ("alerts.shelf_built", &["d"]),
    ("alerts.prompt.tender", &["d"]),
    ("alerts.prompt.call", &["d"]),
    ("alerts.prompt.await_result", &["d"]),
    ("alerts.prompt.say", &["d"]),
    ("alerts.prompt.event", &["event", "d"]),
    ("alerts.prompt.leads", &["d"]),
    ("alerts.prompt.echo", &["d"]),
    ("alerts.prompt.free_use", &["d"]),
    ("alerts.prompt.close", &["d"]),
    ("faction_cards.tidewardens.name", &[]),
    ("faction_cards.tidewardens.field", &[]),
    ("faction_cards.tidewardens.method", &[]),
    ("faction_cards.tidewardens.blind_spot", &[]),
    ("faction_cards.tidewardens.favours", &[]),
    ("faction_cards.tidewardens.wary_of", &[]),
    ("faction_cards.ironcrown.name", &[]),
    ("faction_cards.ironcrown.field", &[]),
    ("faction_cards.ironcrown.method", &[]),
    ("faction_cards.ironcrown.blind_spot", &[]),
    ("faction_cards.ironcrown.favours", &[]),
    ("faction_cards.ironcrown.wary_of", &[]),
    ("faction_cards.labels.field", &[]),
    ("faction_cards.labels.method", &[]),
    ("faction_cards.labels.blind_spot", &[]),
    ("faction_cards.labels.favours", &[]),
    ("faction_cards.labels.wary_of", &[]),
    ("board.title", &[]),
    ("board.weigh_house", &[]),
    ("board.lift", &["lp"]),
    ("board.load", &["lp"]),
    ("board.discoveries", &[]),
    ("place_lines.weigh_house", &[]),
    ("place_lines.cradle", &[]),
    ("place_lines.tally_wall", &[]),
    ("place_lines.vault", &[]),
    ("place_lines.bench_hall_1", &[]),
    ("place_lines.bench_hall_2", &[]),
    ("place_lines.tree_wall", &[]),
    ("place_lines.covenant_lamp", &[]),
    ("place_lines.watch_stair", &[]),
    ("place_lines.plot_1", &[]),
    ("place_lines.plot_2", &[]),
    ("tree_wall.title", &[]),
    ("tree_wall.hint", &[]),
    ("tree_wall.pla_header", &[]),
    ("tree_wall.tier1", &[]),
    ("tree_wall.tier2", &["aether", "days"]),
    ("tree_wall.held", &[]),
    ("tree_wall.open", &[]),
    ("tree_wall.running", &["bench", "done", "needed"]),
    ("tree_wall.paused", &["done", "needed"]),
    ("tree_wall.proved", &[]),
    ("tree_wall.locked", &[]),
    ("tree_wall.no_areas", &[]),
    ("tree_wall.target", &["bench"]),
    ("tree_wall.close", &[]),
    ("shelf.placed", &["day"]),
    ("shelf.built", &[]),
];
const HUD_LISTS: &[(&str, usize)] = &[
    ("starting_discoveries", 12),
    ("nine_falls", 9),
    ("tree_wall.fields", 5),
];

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
    /// Parse a text map or a fragment of one.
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
        Self::parse_catalog(TEXT_RON)
    }

    pub fn from_dir(dir: &Path) -> Result<Self, String> {
        let path = dir.join("home/text.ron");
        let text =
            fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        Self::parse_catalog(&text)
    }

    fn parse_catalog(text: &str) -> Result<Self, String> {
        let catalog = Self::parse(text)?;
        for &(key, placeholders) in HUD_LINES {
            catalog.validate_line(key, placeholders)?;
        }
        for &(prefix, count) in HUD_LISTS {
            for index in 0..count {
                catalog.validate_line(&format!("{prefix}.{index}"), &[])?;
            }
        }
        Ok(catalog)
    }

    fn validate_line(&self, key: &str, placeholders: &[&str]) -> Result<(), String> {
        let entry = self
            .entries
            .get(key)
            .ok_or_else(|| format!("text.ron: {key}: missing key"))?;
        let text = &entry.text;
        let mut missing = placeholders.to_vec();
        let mut braces = text.match_indices(['{', '}']);
        while let Some((start, brace)) = braces.next() {
            let ("{", Some((end, "}"))) = (brace, braces.next()) else {
                return Err(format!("text.ron: {key}: malformed placeholder"));
            };
            let field = &text[start + 1..end];
            if !placeholders.contains(&field) {
                return Err(format!("text.ron: {key}: unexpected placeholder {field:?}"));
            }
            missing.retain(|&name| name != field);
        }
        if let Some(field) = missing.first() {
            return Err(format!("text.ron: {key}: missing placeholder {field:?}"));
        }
        Ok(())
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
    fn a_catalog_rejects_missing_hud_keys() {
        let scratch = crate::tests::Scratch::new("home-text-missing-keys");
        let home = scratch.0.join("home");
        fs::create_dir(&home).unwrap();
        let path = home.join("text.ron");
        for key in [
            "stack.you",
            "bench_view.research_detail",
            "starting_discoveries.5",
            "nine_falls.8",
            "place_lines.plot_2",
            "jobs.mending_nets",
            "hall.idle",
            "tree_wall.target",
            "tree_wall.fields.4",
            "shelf.placed",
        ] {
            let prefix = format!("{key:?}:");
            let incomplete: String = TEXT_RON
                .split_inclusive('\n')
                .filter(|line| !line.trim_start().starts_with(prefix.as_str()))
                .collect();
            fs::write(&path, incomplete).unwrap();
            let error = HomeText::from_dir(&scratch.0).unwrap_err();
            assert_eq!(error, format!("text.ron: {key}: missing key"));
        }
    }

    #[test]
    fn a_catalog_rejects_invalid_hud_placeholders() {
        for (original, edited, key, detail) in [
            (
                "holding {lp} LP",
                "holding 20 LP",
                "bench_view.research_detail",
                "missing placeholder \"lp\"",
            ),
            (
                "Lift {lp}",
                "Lift {load}",
                "board.lift",
                "unexpected placeholder \"load\"",
            ),
            (
                "Lift {lp}",
                "Lift {lp",
                "board.lift",
                "malformed placeholder",
            ),
            (
                "1 day left",
                "1 day left {n}",
                "stack.day_left",
                "unexpected placeholder \"n\"",
            ),
            (
                "Bench {bench}: idle",
                "Bench: idle",
                "hall.idle",
                "missing placeholder \"bench\"",
            ),
            (
                "{days} bench-days",
                "{day} bench-days",
                "tree_wall.tier2",
                "unexpected placeholder \"day\"",
            ),
            (
                "ready on day {day}",
                "ready on day {date}",
                "shelf.placed",
                "unexpected placeholder \"date\"",
            ),
        ] {
            let invalid = TEXT_RON.replacen(original, edited, 1);
            let error = HomeText::parse_catalog(&invalid).unwrap_err();
            assert_eq!(error, format!("text.ron: {key}: {detail}"));
        }
    }

    #[test]
    fn every_hud_string_is_ascii() {
        let text = HomeText::builtin().unwrap();
        for (key, entry) in &text.entries {
            assert!(
                entry.text.bytes().all(|byte| (b' '..=b'~').contains(&byte)),
                "{key}"
            );
        }
        for &(key, _) in HUD_LINES {
            assert!(!text.entry(key).source.is_empty(), "{key}");
        }
        for &(prefix, count) in HUD_LISTS {
            for index in 0..count {
                let key = format!("{prefix}.{index}");
                assert!(!text.entry(&key).source.is_empty(), "{key}");
            }
        }
        assert!(text.entry("cause.use_say").draft);
        assert!(text.entry("bench_view.research_detail").draft);
        assert!(!text.entry("bench_view.proved_at").draft);
        assert!(!text.entry("measures.hearth").draft);
    }

    #[test]
    fn the_faction_cards_twelve_discoveries_and_nine_falls_are_v2s() {
        let text = HomeText::builtin().unwrap();
        assert_eq!(
            text.line("faction_cards.tidewardens.method"),
            "watch for years, predict, then go and look"
        );
        assert_eq!(
            text.line("faction_cards.ironcrown.method"),
            "build it, load it until it fails, write down the number"
        );
        assert_eq!(
            text.list("starting_discoveries"),
            [
                "The Count",
                "Salvage Raising",
                "Storm Sealing",
                "Tide Harvest",
                "Storm Hold",
                "Hanging Gardens",
                "Graftwork",
                "Load Tables",
                "Counterweight Lifts",
                "Pale-stone Cutting",
                "Lift Reckoning",
                "The Link",
            ]
        );
        assert_eq!(
            text.list("nine_falls"),
            [
                "Highforge",
                "Marrow Down",
                "Kelder Low",
                "Sistren Rock",
                "Old Cairn",
                "Twinholt",
                "Pell's Table",
                "Lanternwick",
                "Ember Shelf",
            ]
        );
    }

    fn filled(text: &HomeText, key: &str, fields: &[(&str, &str)]) -> String {
        let mut line = text.line(key).to_owned();
        for (name, value) in fields {
            line = line.replace(&format!("{{{name}}}"), value);
        }
        line
    }

    #[test]
    fn the_hall_labels_fill_in_as_mock_main_writes_them() {
        let text = HomeText::builtin().unwrap();
        let hall = |key: &str, bench: &str, job: &str, done: &str| {
            let fields = [
                ("bench", bench),
                ("job", job),
                ("done", done),
                ("needed", "10"),
            ];
            filled(&text, key, &fields)
        };
        assert_eq!(
            hall("hall.working", "1", "Long Count", "3"),
            "Bench 1: Long Count 3 / 10"
        );
        assert_eq!(
            hall("hall.working", "2", text.line("jobs.mending_nets"), "6"),
            "Bench 2: Mending nets 6 / 10"
        );
        assert_eq!(
            hall("hall.paused", "1", "Long Count", "3"),
            "Bench 1: paused, Long Count 3 / 10"
        );
        assert_eq!(
            filled(&text, "hall.idle", &[("bench", "1")]),
            "Bench 1: idle"
        );
        assert_eq!(text.line("jobs.ready_use"), "Ready a use");
    }

    #[test]
    fn the_tree_wall_names_five_dim_fields_in_ring_order() {
        let text = HomeText::builtin().unwrap();
        assert_eq!(
            text.list("tree_wall.fields"),
            [
                "Engineering",
                "Materials",
                "Physics",
                "Computation",
                "Biology",
            ]
        );
    }

    #[test]
    fn the_tree_wall_lines_fill_in_with_long_counts_figures() {
        let text = HomeText::builtin().unwrap();
        let figures = [("aether", "200"), ("days", "10")];
        let progress = [("bench", "1"), ("done", "3"), ("needed", "10")];
        assert_eq!(
            filled(&text, "tree_wall.tier2", &figures),
            "Tier 2 - an open card costs 200 Aether, 10 bench-days"
        );
        assert_eq!(
            filled(&text, "tree_wall.running", &progress),
            "Running - Bench 1, 3 of 10"
        );
        assert_eq!(
            filled(&text, "tree_wall.paused", &progress),
            "Running - paused, 3 of 10"
        );
        assert_eq!(
            filled(&text, "tree_wall.target", &progress),
            "Bench 1 - Bench hall 1"
        );
    }

    #[test]
    fn the_shelf_lines_name_the_ready_day_and_the_built_shelf() {
        let text = HomeText::builtin().unwrap();
        assert_eq!(
            filled(&text, "shelf.placed", &[("day", "5")]),
            "Garden shelf: ready on day 5"
        );
        assert_eq!(text.line("shelf.built"), "Garden shelf");
    }

    #[test]
    fn m10_names_from_the_specs_are_final_and_mock_wording_is_draft() {
        let text = HomeText::builtin().unwrap();
        for key in [
            "jobs.mending_nets",
            "jobs.ready_use",
            "tree_wall.fields.0",
            "tree_wall.fields.4",
        ] {
            assert!(!text.entry(key).draft, "{key}");
        }
        for key in [
            "places.plot_1",
            "places.plot_2",
            "hall.working",
            "tree_wall.title",
            "tree_wall.target",
            "shelf.placed",
            "shelf.built",
        ] {
            assert!(text.entry(key).draft, "{key}");
        }
    }

    #[test]
    fn every_place_has_a_selection_line() {
        let text = HomeText::builtin().unwrap();
        for place in super::super::layout::builtin_table().places {
            let key = format!("place_lines.{}", place.place.key());
            assert!(text.entry(&key).draft, "{key}");
        }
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
