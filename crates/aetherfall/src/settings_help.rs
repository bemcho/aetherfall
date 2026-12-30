//! What the Settings screen's tooltips say (`gt_settings`, Tooltips): the texts of
//! `data/home/settings_help.ron`, registered for the rows this launch offers. The rows' own
//! modules know nothing of them; the tests here fail for a setting that has no text.
//!
//! `gt_settings` draws the box and checks each description; this module only reads the file.
//!
//! A module may have one choice of a game row open its box with a line of the moment
//! ([`OpeningLines`]): `gt_settings` takes a row's words once, and gives none back.
//!
//! The same report names a condition of a grey row (`RowConditions`, registered by the rows' own
//! modules) that wants a row or value the screen does not offer.
//!
//! The start-up report looks at the rows there are at the first `Update`, and the tests at those
//! of an app they have just built. Neither sees a row or choice registered later without a
//! text.

use std::{
    collections::BTreeMap,
    error::Error,
    fmt, fs, io,
    path::{Path, PathBuf},
};

use bevy::{prelude::*, ui::UiSystems};
use gt_settings::{RowConditions, RowHelp, RowHelps, RowId, rows_without_help};
use serde::Deserialize;

use crate::{
    Action,
    args::{Flags, LaunchScene},
};

const BUILTIN: &str = include_str!("../../../data/home/settings_help.ron");
/// The file's place under a `--data` folder.
const FILE: &str = "home/settings_help.ron";

#[derive(Debug)]
pub(crate) enum SettingsHelpError {
    Read {
        path: PathBuf,
        source: io::Error,
    },
    Parse(ron::error::SpannedError),
    /// `gt_settings` refused a description; its reason names the row.
    Refused(String),
}

impl fmt::Display for SettingsHelpError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { path, source } => write!(formatter, "{}: {source}", path.display()),
            Self::Parse(source) => write!(formatter, "settings_help.ron: (parse): {source}"),
            Self::Refused(reason) => write!(formatter, "settings_help.ron: {reason}"),
        }
    }
}

impl Error for SettingsHelpError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Read { source, .. } => Some(source),
            Self::Parse(source) => Some(source),
            Self::Refused(_) => None,
        }
    }
}

/// A row as the file names it.
#[derive(Clone, Debug, Deserialize)]
enum Row {
    Mode,
    Resolution,
    VSync,
    ReduceMotion,
    Master,
    Preset,
    Volume(String),
    Game(String),
    Action(String),
}

impl From<Row> for RowId {
    fn from(row: Row) -> Self {
        match row {
            Row::Mode => Self::Mode,
            Row::Resolution => Self::Resolution,
            Row::VSync => Self::VSync,
            Row::ReduceMotion => Self::ReduceMotion,
            Row::Master => Self::Master,
            Row::Preset => Self::Preset,
            Row::Volume(name) => Self::Volume(name),
            Row::Game(key) => Self::GameRow(key),
            Row::Action(name) => Self::Action(name),
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    row: Row,
    /// A missing text reads as a blank one, which is refused with the row's name.
    #[serde(default)]
    about: String,
    #[serde(default)]
    choices: Vec<(String, String)>,
}

impl Entry {
    /// Only Home registers the game rows here. All launches share the same bindings,
    /// including the optional fall control on builds that have it.
    fn offered(&self, has_home: bool, offers_walk: bool) -> bool {
        match &self.row {
            Row::Game(key) if key == "climbing" => {
                offers_walk && cfg!(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))
            }
            Row::Game(_) => has_home,
            Row::Action(key) if key == "foot_fall" => {
                cfg!(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))
            }
            _ => true,
        }
    }
}

/// The entries this launch described.
#[derive(Resource)]
struct DescribedEntries(Vec<Entry>);

impl DescribedEntries {
    /// What is said of the choice `value` of the game row `row`.
    fn said_of(&self, row: &str, value: &str) -> Option<&str> {
        let entry = self
            .0
            .iter()
            .find(|entry| matches!(&entry.row, Row::Game(key) if key == row))?;
        entry
            .choices
            .iter()
            .find_map(|(known, said)| (known == value).then_some(said.as_str()))
    }
}

/// The lines that open what is said of single choices of game rows, for as long as they hold.
#[derive(Resource, Default)]
pub(crate) struct OpeningLines(BTreeMap<(String, String), String>);

impl OpeningLines {
    /// Sets the line before what is said of the choice `value` of the game row `row`, or with
    /// `None` clears it. An open box follows at once.
    pub(crate) fn set(&mut self, row: &str, value: &str, line: Option<&str>) {
        let choice = (row.to_owned(), value.to_owned());
        match line {
            Some(line) => self.0.insert(choice, line.to_owned()),
            None => self.0.remove(&choice),
        };
    }

    #[cfg(test)]
    pub(crate) fn line_of(&self, row: &str, value: &str) -> Option<&str> {
        self.0
            .get(&(row.to_owned(), value.to_owned()))
            .map(String::as_str)
    }
}

/// Describes the rows of the Settings screen. A battle launch loads no Home and so offers none of
/// its rows; describing one there would name a row the screen does not have.
pub(crate) fn add(app: &mut App, flags: &Flags) {
    let has_home = flags.scene() != LaunchScene::Battle;
    let mut helps = app.world_mut().resource_mut::<RowHelps>();
    let described = load(flags.data.as_deref())
        .and_then(|entries| {
            let offered: Vec<Entry> = entries
                .into_iter()
                .filter(|entry| entry.offered(has_home, flags.offers_walk()))
                .collect();
            describe(&mut helps, offered.clone())?;
            Ok(offered)
        })
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
    app.insert_resource(DescribedEntries(described))
        .init_resource::<OpeningLines>()
        // Every row is registered by the first frame's `Update`.
        .add_systems(Update, report_row_problems.run_if(run_once))
        .add_systems(
            PostUpdate,
            open_the_boxes_with_their_lines.before(UiSystems::Content),
        );
}

/// `gt_settings` writes an open box's words anew each frame in `Update`, so the line goes into
/// them after that and before they are laid out.
fn open_the_boxes_with_their_lines(
    lines: Res<OpeningLines>,
    described: Res<DescribedEntries>,
    mut texts: Query<&mut Text>,
) {
    for ((row, value), line) in &lines.0 {
        let Some(said) = described.said_of(row, value) else {
            continue;
        };
        for mut text in &mut texts {
            if let Some(opened) = opened_with(&text.0, said, line) {
                text.0 = opened;
            }
        }
    }
}

/// `shown` with `line` before `said`, if it is the box's line about that choice, which
/// `gt_settings` words as `"<shown choice>: <text>"`.
fn opened_with(shown: &str, said: &str, line: &str) -> Option<String> {
    let head = shown.strip_suffix(said)?;
    head.ends_with(": ").then(|| format!("{head}{line} {said}"))
}

fn load(data: Option<&Path>) -> Result<Vec<Entry>, SettingsHelpError> {
    let Some(folder) = data else {
        return parse(BUILTIN);
    };
    let path = folder.join(FILE);
    let text =
        fs::read_to_string(&path).map_err(|source| SettingsHelpError::Read { path, source })?;
    parse(&text)
}

fn parse(text: &str) -> Result<Vec<Entry>, SettingsHelpError> {
    ron::from_str(text).map_err(SettingsHelpError::Parse)
}

fn describe(
    helps: &mut RowHelps,
    entries: impl IntoIterator<Item = Entry>,
) -> Result<(), SettingsHelpError> {
    for entry in entries {
        let help = RowHelp {
            about: entry.about,
            choices: entry.choices,
        };
        helps
            .describe(entry.row.into(), help)
            .map_err(SettingsHelpError::Refused)?;
    }
    Ok(())
}

/// One line for each row or choice without a text, for each text without a row or choice, and for
/// each row or value of a grey row's condition that the screen does not offer.
fn row_problems(world: &World) -> Vec<String> {
    let missing = rows_without_help::<Action>(world)
        .into_iter()
        .map(|missing| format!("no text for {missing:?}"));
    missing
        .chain(RowHelps::problems::<Action>(world))
        .chain(RowConditions::problems::<Action>(world))
        .collect()
}

fn report_row_problems(world: &World) {
    for line in row_problems(world) {
        error!("Settings help: {line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        home::live_home_app,
        tests::{Scratch, app, launch_app_with, logged_by},
    };
    use gt_settings::RowCondition;

    fn rock_city_app(scratch: &Scratch) -> App {
        let mut app = launch_app_with(scratch, &["--rock-city"], |_| {});
        app.update();
        app
    }

    fn assert_complete(app: &App) {
        assert_eq!(row_problems(app.world()), Vec::<String>::new());
    }

    fn refusal(text: &str) -> String {
        parse(text)
            .and_then(|entries| describe(&mut RowHelps::default(), entries))
            .expect_err("refused")
            .to_string()
    }

    fn shipped() -> Vec<Entry> {
        parse(BUILTIN).expect("the shipped texts")
    }

    #[test]
    fn the_fall_help_follows_the_optional_binding_in_every_launch() {
        let rows = shipped();
        let entry = rows
            .iter()
            .find(|entry| matches!(&entry.row, Row::Action(name) if name == "foot_fall"))
            .unwrap();
        assert!(entry.about.contains("Shift") && entry.about.contains("get up"));
        let scratch = Scratch::new("settings-fall");
        let app = app(&scratch, &[]);
        let enabled = app
            .world()
            .resource::<gt_settings::Bindings<Action>>()
            .iter()
            .any(|action| action.name == "foot_fall");
        assert_eq!(entry.offered(false, false), enabled);
        assert_eq!(entry.offered(true, true), enabled);
    }

    #[test]
    fn climbing_help_is_only_offered_with_the_ledge_controls() {
        let entry = shipped()
            .into_iter()
            .find(|entry| matches!(&entry.row, Row::Game(key) if key == "climbing"))
            .unwrap();
        assert!(!entry.offered(true, false));
        assert!(!entry.offered(false, false));
        assert_eq!(
            entry.offered(true, true),
            cfg!(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))
        );
    }

    #[test]
    fn movement_sounds_have_their_own_volume_and_explain_the_crowd() {
        let entries = shipped();
        let about = |channel: &str| {
            entries
                .iter()
                .find(|entry| matches!(&entry.row, Row::Volume(name) if name == channel))
                .map(|entry| entry.about.as_str())
                .unwrap_or_default()
        };
        assert!(about("footsteps").contains("landing"));
        assert!(about("footsteps").contains("people"));
        assert!(about("ambience").contains("conversation"));
    }

    #[test]
    fn nature_has_its_own_volume_help() {
        let entries = shipped();
        let nature = entries.iter().find(|entry| {
            matches!(&entry.row, Row::Volume(name) if name == crate::home::nature::NATURE)
        }).expect("Nature volume");
        assert!(nature.about.contains("Birds") && nature.about.contains("water"));
    }

    #[test]
    fn every_row_and_choice_of_live_home_has_a_text_and_every_text_a_row() {
        let scratch = Scratch::new("settings-help-live-home");

        assert_complete(&live_home_app(&scratch, |_| {}));
    }

    #[test]
    fn a_line_goes_between_the_shown_choice_and_its_text_and_only_once() {
        let said = "The full weathering.";
        let opened = opened_with("Strong: The full weathering.", said, "Not now.");

        assert_eq!(
            opened.as_deref(),
            Some("Strong: Not now. The full weathering.")
        );
        let opened = opened.expect("opened");
        assert_eq!(opened_with(&opened, said, "Not now."), None);
        assert_eq!(opened_with(said, said, "Not now."), None);
    }

    #[test]
    fn a_line_is_set_and_cleared_for_one_choice_alone() {
        let mut lines = OpeningLines::default();

        lines.set("clouds", "ultra", Some("First."));
        lines.set("clouds", "ultra", Some("Second."));

        assert_eq!(lines.line_of("clouds", "ultra"), Some("Second."));
        assert_eq!(lines.line_of("clouds", "off"), None);
        lines.set("clouds", "ultra", None);
        assert_eq!(lines.line_of("clouds", "ultra"), None);
    }

    #[test]
    fn a_line_for_a_row_a_battle_does_not_have_is_left_alone() {
        let scratch = Scratch::new("settings-help-battle-line");
        let mut app = app(&scratch, &[]);
        app.world_mut()
            .resource_mut::<OpeningLines>()
            .set("clouds", "ultra", Some("Not now."));

        app.update();

        assert_complete(&app);
    }

    #[test]
    fn every_row_of_the_rock_city_view_has_a_text() {
        let scratch = Scratch::new("settings-help-rock-city");

        assert_complete(&rock_city_app(&scratch));
    }

    #[test]
    fn a_battle_launch_describes_its_rows_and_none_of_home() {
        let scratch = Scratch::new("settings-help-battle");

        assert_complete(&app(&scratch, &[]));
    }

    #[test]
    fn a_row_without_a_text_is_reported_by_name() {
        let scratch = Scratch::new("settings-help-missing");
        let mut app = rock_city_app(&scratch);
        let mut helps = RowHelps::default();
        let without_clouds = shipped()
            .into_iter()
            .filter(|entry| !matches!(&entry.row, Row::Game(key) if key == "clouds"));
        describe(&mut helps, without_clouds).expect("good texts");
        app.insert_resource(helps);

        let report = logged_by(&scratch, || {
            app.world_mut()
                .run_system_cached(report_row_problems)
                .expect("the report runs");
        });

        assert!(report.contains("Settings help: no text for"), "{report}");
        assert!(report.contains("clouds"), "{report}");
    }

    #[test]
    fn a_text_for_a_row_or_choice_that_does_not_exist_is_a_problem() {
        let scratch = Scratch::new("settings-help-unknown");
        let mut app = rock_city_app(&scratch);
        let unknown = parse(r#"[(row: Game("rain"), about: "Rain.")]"#).expect("good RON");
        describe(&mut app.world_mut().resource_mut::<RowHelps>(), unknown).expect("accepted");

        let report = row_problems(app.world()).join("\n");

        assert!(report.contains("rain"), "{report}");
    }

    #[test]
    fn a_condition_that_names_a_missing_row_or_value_is_reported_with_the_texts() {
        // Only a row on which no other depends can have a condition.
        const ROW_WITHOUT_FOLLOWERS: &str = "gfx_skip_hidden";
        let scratch = Scratch::new("settings-help-condition");
        let cases = [("rain", "on", "rain"), ("news_from_web", "maybe", "maybe")];
        for (other_row, other_value, named) in cases {
            let mut app = rock_city_app(&scratch);
            let condition = RowCondition {
                row: RowId::GameRow(other_row.to_owned()),
                values: vec![other_value.to_owned()],
                reason: "Only sometimes".to_owned(),
            };
            app.world_mut()
                .resource_mut::<RowConditions>()
                .enable_when(ROW_WITHOUT_FOLLOWERS, condition)
                .expect("accepted");

            let report = logged_by(&scratch, || {
                app.world_mut()
                    .run_system_cached(report_row_problems)
                    .expect("the report runs");
            });

            assert!(report.contains("Settings help: "), "{report}");
            assert!(report.contains(ROW_WITHOUT_FOLLOWERS), "{report}");
            assert!(report.contains(named), "{report}");
        }
    }

    #[test]
    fn bad_ron_is_refused_with_its_place() {
        let message = refusal("[(row: Mode, about: ");

        assert!(
            message.starts_with("settings_help.ron: (parse): "),
            "{message}"
        );
    }

    #[test]
    fn an_unknown_kind_of_row_is_refused_by_name() {
        let message = refusal(r#"[(row: Brightness, about: "Light.")]"#);

        assert!(message.contains("Brightness"), "{message}");
    }

    #[test]
    fn a_blank_or_missing_text_is_refused_with_its_row() {
        let texts = [
            r#"[(row: Game("clouds"), about: "  ")]"#,
            r#"[(row: Game("clouds"))]"#,
            r#"[(row: Game("clouds"), about: "Clouds.", choices: [("off", "")])]"#,
        ];
        for text in texts {
            let message = refusal(text);

            assert!(message.contains("clouds"), "{message}");
            assert!(message.contains("blank"), "{message}");
        }
    }

    #[test]
    fn a_row_or_choice_described_twice_is_refused_with_its_row() {
        let row = r#"[(row: Preset, about: "a"), (row: Preset, about: "b")]"#;
        let choice = r#"[(row: Preset, about: "a", choices: [("Low", "x"), ("Low", "y")])]"#;

        for text in [row, choice] {
            let message = refusal(text);

            assert!(message.contains("Preset"), "{message}");
        }
    }

    #[test]
    fn a_missing_file_in_a_data_folder_is_refused_with_its_path() {
        let scratch = Scratch::new("settings-help-no-file");

        let message = load(Some(&scratch.0)).expect_err("no file").to_string();

        assert!(message.contains(FILE), "{message}");
    }

    #[test]
    fn the_shipped_texts_are_one_to_three_sentences_of_printable_ascii() {
        for entry in shipped() {
            let choices = entry.choices.iter().map(|(_, text)| text);
            for text in std::iter::once(&entry.about).chain(choices) {
                assert!(
                    text.bytes().all(|byte| (b' '..=b'~').contains(&byte)),
                    "{text}"
                );
                let sentences = text.matches(". ").count() + usize::from(text.ends_with('.'));
                assert!((1..=3).contains(&sentences), "{text}");
            }
        }
    }
}
