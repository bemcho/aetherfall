//! The playtest verdict of T14 (V2 L1612 and L1613): reads the Month rows that
//! `af_home::playtest` wrote back from their CSV files, and judges them together.

use super::usage_of;
use af_cards::use_row::Area;
use af_home::{
    ids::PerFaction,
    playtest::{MONTH_HEADER, MonthRow, QuestionState, QuietRow},
    summary::format_seed,
    time::Day,
    weighing::ResultName,
};
use af_sim::ids::Faction;
use ron::error::SpannedError;
use serde::Deserialize;
use std::{
    cmp::Ordering,
    collections::BTreeMap,
    fmt, fs, io,
    path::{Path, PathBuf},
    str::FromStr,
};

const RULES_RON: &str = include_str!("../../../data/home/playtest.ron");

/// The word for a winner, a result or a Say the Month did not have.
const NONE: &str = "none";

/// Why `home-summary` gave no verdict; each exits 2.
#[derive(Debug)]
pub enum SummaryError {
    /// No file was named, or an option was.
    Usage,
    Read(ReadError),
    /// The built-in `playtest.ron` does not parse.
    Rules(SpannedError),
}

impl fmt::Display for SummaryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage => f.write_str(&usage_of("home-summary")),
            Self::Read(error) => error.fmt(f),
            Self::Rules(error) => write!(f, "data/home/playtest.ron: {error}"),
        }
    }
}

/// `home-summary FILE...`: the verdict of all the files' rows together.
pub fn home_summary(args: &[String]) -> Result<String, SummaryError> {
    if args.is_empty() || args.iter().any(|arg| arg.starts_with("--")) {
        return Err(SummaryError::Usage);
    }
    let mut rows = Vec::new();
    for path in args {
        rows.extend(read(Path::new(path)).map_err(SummaryError::Read)?);
    }
    let rules = HomePlaytestRules::builtin().map_err(SummaryError::Rules)?;
    Ok(verdict_text(&verdict(&rows, &rules), &rules))
}

/// Why a file's rows could not be read.
#[derive(Debug)]
pub enum ReadError {
    File {
        path: PathBuf,
        error: io::Error,
    },
    /// The line `line`, counted from 1, is damaged.
    Line {
        path: PathBuf,
        line: usize,
        error: RowError,
    },
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File { path, error } => write!(f, "{}: {error}", path.display()),
            Self::Line { path, line, error } => write!(f, "{}:{line}: {error}", path.display()),
        }
    }
}

/// The rows of the CSV file at `path`, which starts with `MONTH_HEADER`.
pub fn read(path: &Path) -> Result<Vec<MonthRow>, ReadError> {
    let text = fs::read_to_string(path).map_err(|error| ReadError::File {
        path: path.to_owned(),
        error,
    })?;
    let damaged = |line, error| ReadError::Line {
        path: path.to_owned(),
        line,
        error,
    };
    let mut lines = text.lines();
    check_header(lines.next().unwrap_or_default()).map_err(|error| damaged(1, error))?;
    (2..)
        .zip(lines)
        .map(|(number, line)| from_csv(line).map_err(|error| damaged(number, error)))
        .collect()
}

/// Why a line is not `MONTH_HEADER` or not a Month row.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum RowError {
    /// The header names another column in this one's place.
    WrongHeader { column: &'static str, found: String },
    /// The line ends before this column.
    MissingColumn(&'static str),
    /// The line goes on after the last column, with this value.
    ExtraColumn(String),
    /// A word or number that `MonthRow::to_csv` never writes in this column.
    BadValue { column: &'static str, value: String },
    /// A Say has both a holder and an area, or neither.
    HalfSay,
}

impl fmt::Display for RowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongHeader { column, found } => {
                write!(f, "the header has {found:?} in place of {column}")
            }
            Self::MissingColumn(column) => write!(f, "the line ends before column {column}"),
            Self::ExtraColumn(value) => {
                write!(f, "extra value {value:?} after the last column, ")?;
                f.write_str(last_column())
            }
            Self::BadValue { column, value } => write!(f, "column {column} cannot be {value:?}"),
            Self::HalfSay => {
                f.write_str("say_holder and say_area must both be none, or neither of them")
            }
        }
    }
}

fn last_column() -> &'static str {
    MONTH_HEADER
        .rsplit(',')
        .next()
        .expect("a split has at least one part")
}

fn check_header(line: &str) -> Result<(), RowError> {
    let misnamed = MONTH_HEADER
        .split(',')
        .zip(line.split(','))
        .find(|(column, found)| column != found);
    match misnamed {
        Some((column, found)) => Err(RowError::WrongHeader {
            column,
            found: found.to_owned(),
        }),
        None => Columns::of(line).map(drop),
    }
}

/// The values of one line by the name of their column.
struct Columns<'a>(BTreeMap<&'static str, &'a str>);

impl<'a> Columns<'a> {
    fn of(line: &'a str) -> Result<Self, RowError> {
        let mut values = line.split(',');
        let columns = MONTH_HEADER
            .split(',')
            .map(|column| match values.next() {
                Some(value) => Ok((column, value)),
                None => Err(RowError::MissingColumn(column)),
            })
            .collect::<Result<_, _>>()?;
        match values.next() {
            Some(value) => Err(RowError::ExtraColumn(value.to_owned())),
            None => Ok(Self(columns)),
        }
    }

    fn text(&self, column: &'static str) -> &'a str {
        self.0[column]
    }

    /// The column's value as `parse` reads it; `None` from `parse` refuses it.
    fn value<T>(
        &self,
        column: &'static str,
        parse: impl FnOnce(&str) -> Option<T>,
    ) -> Result<T, RowError> {
        let value = self.text(column);
        parse(value).ok_or_else(|| RowError::BadValue {
            column,
            value: value.to_owned(),
        })
    }

    fn number<T: FromStr + ToString>(&self, column: &'static str) -> Result<T, RowError> {
        self.value(column, number)
    }

    fn say(&self) -> Result<Option<(Faction, Area)>, RowError> {
        let holder = self.value("say_holder", |text| or_none(text, faction))?;
        let area = self.value("say_area", |text| or_none(text, area))?;
        if holder.is_some() != area.is_some() {
            return Err(RowError::HalfSay);
        }
        Ok(holder.zip(area))
    }
}

/// The inverse of `MonthRow::to_csv`: accepts what it writes and nothing else.
pub fn from_csv(line: &str) -> Result<MonthRow, RowError> {
    let columns = Columns::of(line)?;
    Ok(MonthRow {
        source: columns.text("source").to_owned(),
        age_seed: columns.value("age_seed", age_seed)?,
        winner: columns.value("winner", |text| or_none(text, faction))?,
        result: columns.value("result", |text| or_none(text, result_name))?,
        say: columns.say()?,
        shorten: columns.value("shorten", flag)?,
        covenant_ticks: columns.number("covenant_ticks")?,
        covenant_full_ticks: columns.number("covenant_full_ticks")?,
        covenant_ticks_3x: columns.number("covenant_ticks_3x")?,
        end_aether: columns.number("end_aether")?,
        hearth: (
            columns.number("hearth_start")?,
            columns.number("hearth_end")?,
        ),
        guard: (columns.number("guard_start")?, columns.number("guard_end")?),
        accord_end: columns.number("accord_end")?,
        aims_met: columns.number("aims_met")?,
        aims_total: columns.number("aims_total")?,
        question: columns.value("question", question_state)?,
        dissents: PerFaction {
            tidewardens: columns.number("dissents_tidewardens")?,
            ironcrown: columns.number("dissents_ironcrown")?,
        },
        hands_lost: columns.number("hands_lost")?,
        weighing_starts: columns.number("weighing_starts")?,
        quiet_says: columns.value("quiet_says", quiet_rows)?,
    })
}

/// A number in the one way it is written: "+7" and "007" are refused.
fn number<T: FromStr + ToString>(text: &str) -> Option<T> {
    let number: T = text.parse().ok()?;
    (number.to_string() == text).then_some(number)
}

/// `none`, or `use_id@day` for each Quiet Say, `;` between them.
fn quiet_rows(text: &str) -> Option<Vec<QuietRow>> {
    if text == NONE {
        return Some(Vec::new());
    }
    text.split(';').map(quiet_row).collect()
}

fn quiet_row(text: &str) -> Option<QuietRow> {
    let (use_id, day) = text.split_once('@')?;
    if use_id.is_empty() {
        return None;
    }
    Some(QuietRow {
        use_id: use_id.to_owned(),
        day: number(day)?,
    })
}

fn age_seed(text: &str) -> Option<u64> {
    let seed = u64::from_str_radix(text.strip_prefix("0x")?, 16).ok()?;
    (format_seed(seed) == text).then_some(seed)
}

fn flag(text: &str) -> Option<bool> {
    match text {
        "0" => Some(false),
        "1" => Some(true),
        _ => None,
    }
}

/// `Some(None)` for the word "none", else what `word` reads.
fn or_none<T>(text: &str, word: impl FnOnce(&str) -> Option<T>) -> Option<Option<T>> {
    if text == NONE {
        Some(None)
    } else {
        word(text).map(Some)
    }
}

fn faction(text: &str) -> Option<Faction> {
    match text {
        "tidewardens" => Some(Faction::Tidewardens),
        "ironcrown" => Some(Faction::Ironcrown),
        _ => None,
    }
}

fn result_name(text: &str) -> Option<ResultName> {
    match text {
        "carried" => Some(ResultName::Carried),
        "set_down" => Some(ResultName::SetDown),
        "weighed_close" => Some(ResultName::WeighedClose),
        "weighed" => Some(ResultName::Weighed),
        "unweighed" => Some(ResultName::Unweighed),
        _ => None,
    }
}

fn area(text: &str) -> Option<Area> {
    match text {
        "war" => Some(Area::War),
        "science" => Some(Area::Science),
        "planet" => Some(Area::Planet),
        "people" => Some(Area::People),
        "horizon" => Some(Area::Horizon),
        "common" => Some(Area::Common),
        _ => None,
    }
}

fn question_state(text: &str) -> Option<QuestionState> {
    match text {
        "none" => Some(QuestionState::None),
        "funded" => Some(QuestionState::Funded),
        "answered" => Some(QuestionState::Answered),
        _ => None,
    }
}

/// The T14 thresholds and the remedy's event days, `data/home/playtest.ron`.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct HomePlaytestRules {
    /// A player is fast above this share of the covenant at 3x.
    pub fast_share_over_pm: i32,
    /// The share of the players that both measures are held against.
    pub players_share_pm: i32,
    /// A player is rich above this much whole Aether at the close.
    pub aether_above: i32,
    /// Where the five events move when too many players are fast.
    pub remedy_event_days: Vec<Day>,
}

impl HomePlaytestRules {
    pub fn builtin() -> Result<HomePlaytestRules, SpannedError> {
        ron::from_str(RULES_RON)
    }
}

/// What the playtest has seen of T10: either side's win, and a Say in each area.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Coverage {
    pub win: bool,
    pub loss: bool,
    pub people: bool,
    pub planet: bool,
    pub science: bool,
}

impl Coverage {
    fn of(rows: &[MonthRow]) -> Self {
        let won_by = |faction| rows.iter().any(|row| row.winner == Some(faction));
        let said = |area| {
            rows.iter()
                .any(|row| row.say.is_some_and(|(_, said)| said == area))
        };
        Self {
            win: won_by(Faction::Tidewardens),
            loss: won_by(Faction::Ironcrown),
            people: said(Area::People),
            planet: said(Area::Planet),
            science: said(Area::Science),
        }
    }
}

/// T14 judged over every row (A18-2, A18-3).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct HomeVerdict {
    pub months: u32,
    /// The rows whose whole covenant was observed; only these count for the 3x measure.
    pub complete: u32,
    pub coverage: Coverage,
    pub fast_players: u32,
    /// The mean share of the covenant at 3x, over the complete rows.
    pub mean_fast_pm: i32,
    /// More than the players' share is fast: the 3x measure fails.
    pub fast_flag: bool,
    pub rich_players: u32,
    /// Fewer than the players' share is rich.
    pub aether_pass: bool,
}

/// Whether every tick of the covenant was observed; a restart during it loses the count.
pub fn complete(row: &MonthRow) -> bool {
    row.covenant_ticks == row.covenant_full_ticks
}

/// The share of the covenant played at 3x: 0 without a covenant, and at most `i32::MAX`, which
/// only an impossible row reaches.
pub fn fast_pm(row: &MonthRow) -> i32 {
    let fast = u64::from(row.covenant_ticks_3x) * 1000;
    let share = fast
        .checked_div(u64::from(row.covenant_full_ticks))
        .unwrap_or(0);
    i32::try_from(share).unwrap_or(i32::MAX)
}

pub fn verdict(rows: &[MonthRow], rules: &HomePlaytestRules) -> HomeVerdict {
    let speeds: Vec<i32> = rows
        .iter()
        .filter(|row| complete(row))
        .map(fast_pm)
        .collect();
    let is_fast = |speed: &&i32| **speed > rules.fast_share_over_pm;
    let is_rich = |row: &&MonthRow| row.end_aether > rules.aether_above;
    let (months, complete) = (count(rows.iter()), count(speeds.iter()));
    let fast_players = count(speeds.iter().filter(is_fast));
    let rich_players = count(rows.iter().filter(is_rich));
    HomeVerdict {
        months,
        complete,
        coverage: Coverage::of(rows),
        fast_players,
        mean_fast_pm: mean(&speeds),
        fast_flag: compare_share(fast_players, complete, rules.players_share_pm).is_gt(),
        rich_players,
        aether_pass: compare_share(rich_players, months, rules.players_share_pm).is_lt(),
    }
}

fn count(rows: impl Iterator) -> u32 {
    u32::try_from(rows.count()).expect("rows held in memory are fewer than u32::MAX")
}

/// 0 of no values.
fn mean(values: &[i32]) -> i32 {
    let sum: i64 = values.iter().copied().map(i64::from).sum();
    let mean = sum.checked_div(i64::from(count(values.iter())));
    i32::try_from(mean.unwrap_or(0)).expect("a mean of i32 values is an i32")
}

/// `part` of `whole` against `share_pm` thousandths; `Equal` when there is no one to share.
fn compare_share(part: u32, whole: u32, share_pm: i32) -> Ordering {
    (i64::from(part) * 1000).cmp(&(i64::from(share_pm) * i64::from(whole)))
}

/// The four lines `home-summary` prints. A measure that nobody was measured for has no verdict.
pub fn verdict_text(v: &HomeVerdict, rules: &HomePlaytestRules) -> String {
    [
        format!(
            "Months: {} ({} with the whole covenant observed)\n",
            v.months, v.complete
        ),
        coverage_line(v.coverage),
        speed_line(v, rules),
        aether_line(v, rules),
    ]
    .concat()
}

fn coverage_line(coverage: Coverage) -> String {
    let yes_no = |seen| if seen { "yes" } else { "no" };
    format!(
        "Coverage: win {}, loss {}, People {}, Planet {}, Science {}\n",
        yes_no(coverage.win),
        yes_no(coverage.loss),
        yes_no(coverage.people),
        yes_no(coverage.planet),
        yes_no(coverage.science)
    )
}

fn speed_line(v: &HomeVerdict, rules: &HomePlaytestRules) -> String {
    let outcome = if v.complete == 0 {
        "no verdict (no Month with the whole covenant observed)".to_owned()
    } else if v.fast_flag {
        format!(
            "FAIL (move the events to days {} in events.ron and set covenant.default_rider to Some(Shorten) in home.ron)",
            list_days(&rules.remedy_event_days)
        )
    } else {
        "PASS".to_owned()
    };
    format!(
        "3x speed: {} of {} players used 3x for more than half the covenant (mean {}.{}%); need not more than half: {outcome}\n",
        v.fast_players,
        v.complete,
        v.mean_fast_pm / 10,
        v.mean_fast_pm % 10
    )
}

fn aether_line(v: &HomeVerdict, rules: &HomePlaytestRules) -> String {
    let outcome = if v.months == 0 {
        "no verdict (no Month)"
    } else if v.aether_pass {
        "PASS"
    } else {
        "FAIL (the five event costs are too low)"
    };
    format!(
        "Aether: {} of {} players ended above {} Aether; need fewer than half: {outcome}\n",
        v.rich_players, v.months, rules.aether_above
    )
}

/// "18, 21 and 25".
fn list_days(days: &[Day]) -> String {
    let days: Vec<String> = days.iter().map(Day::to_string).collect();
    match days.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The plan's Appendix A, "The two CSV rows".
    const WIN_LINE: &str = "app,0x0000000000000007,tidewardens,carried,tidewardens,people,0,7200,7200,0,1040,55,60,60,60,50,4,4,answered,0,1,2,1,none";
    const LOSS_LINE: &str = "app,0x0000000000000007,ironcrown,weighed_close,ironcrown,science,1,3600,3600,0,1080,55,57,60,60,50,2,4,none,1,0,3,1,none";

    fn win_row() -> MonthRow {
        from_csv(WIN_LINE).unwrap()
    }

    fn loss_row() -> MonthRow {
        from_csv(LOSS_LINE).unwrap()
    }

    /// A row with its whole covenant of 1,000 ticks observed, `fast_pm` of them at 3x.
    fn row_at_speed(fast_pm: u32) -> MonthRow {
        MonthRow {
            covenant_ticks: 1_000,
            covenant_full_ticks: 1_000,
            covenant_ticks_3x: fast_pm,
            ..win_row()
        }
    }

    fn row_with_aether(end_aether: i32) -> MonthRow {
        MonthRow {
            end_aether,
            ..win_row()
        }
    }

    fn rules() -> HomePlaytestRules {
        HomePlaytestRules::builtin().unwrap()
    }

    fn judge(rows: &[MonthRow]) -> HomeVerdict {
        verdict(rows, &rules())
    }

    fn judged_text(rows: &[MonthRow]) -> String {
        verdict_text(&judge(rows), &rules())
    }

    fn judge_speeds(speeds: [u32; 4]) -> HomeVerdict {
        judge(&speeds.map(row_at_speed))
    }

    fn judge_aether(aether: [i32; 4]) -> HomeVerdict {
        judge(&aether.map(row_with_aether))
    }

    fn assert_round_trip(row: MonthRow) {
        assert_eq!(from_csv(&row.to_csv()), Ok(row));
    }

    /// `WIN_LINE` with another value in `column`.
    fn win_line_with(column: &str, value: &str) -> String {
        let values: Vec<&str> = MONTH_HEADER
            .split(',')
            .zip(WIN_LINE.split(','))
            .map(|(name, old)| if name == column { value } else { old })
            .collect();
        values.join(",")
    }

    fn without_last_column(line: &str) -> &str {
        line.rsplit_once(',').unwrap().0
    }

    /// A fresh folder under the system's temporary directory, removed when dropped.
    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "af-headless-playtest-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    /// `read` of a file holding `text`, with its error as text.
    fn read_text(text: &str) -> Result<Vec<MonthRow>, String> {
        let scratch = Scratch::new();
        let path = scratch.0.join("home.csv");
        fs::write(&path, text).unwrap();
        read(&path).map_err(|error| error.to_string())
    }

    #[test]
    fn a_row_round_trips_through_csv() {
        for line in [WIN_LINE, LOSS_LINE] {
            assert_eq!(from_csv(line).unwrap().to_csv(), line);
        }
    }

    #[test]
    fn every_winner_and_result_round_trips() {
        use ResultName::*;
        for winner in [None, Some(Faction::Tidewardens), Some(Faction::Ironcrown)] {
            assert_round_trip(MonthRow {
                winner,
                ..win_row()
            });
        }
        let results = [Carried, SetDown, WeighedClose, Weighed, Unweighed].map(Some);
        for result in results.into_iter().chain([None]) {
            assert_round_trip(MonthRow {
                result,
                ..win_row()
            });
        }
    }

    #[test]
    fn every_say_round_trips() {
        use Area::*;
        assert_round_trip(MonthRow {
            say: None,
            ..win_row()
        });
        for holder in [Faction::Tidewardens, Faction::Ironcrown] {
            for area in [War, Science, Planet, People, Horizon, Common] {
                assert_round_trip(MonthRow {
                    say: Some((holder, area)),
                    ..win_row()
                });
            }
        }
    }

    #[test]
    fn every_question_and_shorten_round_trips() {
        use QuestionState::*;
        for question in [None, Funded, Answered] {
            for shorten in [false, true] {
                assert_round_trip(MonthRow {
                    question,
                    shorten,
                    ..win_row()
                });
            }
        }
    }

    #[test]
    fn quiet_says_round_trip() {
        let quiet = |use_id: &str, day| QuietRow {
            use_id: use_id.into(),
            day,
        };
        assert_round_trip(MonthRow {
            quiet_says: vec![quiet("PLA-2d.War", 21), quiet("PLA-2c.People", u16::MAX)],
            ..win_row()
        });
    }

    #[test]
    fn a_quiet_say_without_its_use_or_its_day_is_refused() {
        for value in ["@21", "PLA-2d.War@", "PLA-2d.War@021", "PLA-2d.War@21;"] {
            assert_eq!(
                from_csv(&win_line_with("quiet_says", value)),
                Err(RowError::BadValue {
                    column: "quiet_says",
                    value: value.to_owned()
                })
            );
        }
    }

    #[test]
    fn the_largest_and_smallest_numbers_round_trip() {
        assert_round_trip(MonthRow {
            source: "headless".into(),
            age_seed: u64::MAX,
            covenant_ticks: u32::MAX,
            covenant_full_ticks: u32::MAX,
            covenant_ticks_3x: u32::MAX,
            end_aether: i32::MIN,
            hearth: (i32::MIN, i32::MAX),
            guard: (i32::MAX, i32::MIN),
            accord_end: i32::MIN,
            aims_met: u8::MAX,
            aims_total: u8::MAX,
            dissents: PerFaction {
                tidewardens: u16::MAX,
                ironcrown: u16::MAX,
            },
            hands_lost: u16::MAX,
            weighing_starts: u16::MAX,
            ..win_row()
        });
    }

    #[test]
    fn a_value_to_csv_never_writes_is_refused_with_its_column() {
        for column in MONTH_HEADER.split(',').skip(1) {
            for value in ["", "Carried", "+7", "007", " 1", "0x7", "99999999999"] {
                assert_eq!(
                    from_csv(&win_line_with(column, value)),
                    Err(RowError::BadValue {
                        column,
                        value: value.to_owned()
                    })
                );
            }
        }
    }

    #[test]
    fn a_say_with_only_a_holder_or_only_an_area_is_refused() {
        for column in ["say_holder", "say_area"] {
            let half = from_csv(&win_line_with(column, "none"));
            assert_eq!(half, Err(RowError::HalfSay));
        }
        let message = RowError::HalfSay.to_string();
        assert!(message.contains("say_holder") && message.contains("say_area"));
    }

    #[test]
    fn a_file_with_its_header_and_rows_is_read_in_order() {
        let text = format!("{MONTH_HEADER}\n{WIN_LINE}\n{LOSS_LINE}\n");
        assert_eq!(read_text(&text), Ok(vec![win_row(), loss_row()]));
        assert_eq!(read_text(MONTH_HEADER), Ok(vec![]));
    }

    #[test]
    fn a_row_with_a_missing_column_is_refused_with_its_line_number() {
        let short = without_last_column(LOSS_LINE);
        let error = read_text(&format!("{MONTH_HEADER}\n{WIN_LINE}\n{short}\n")).unwrap_err();
        assert!(
            error.ends_with("home.csv:3: the line ends before column quiet_says"),
            "{error}"
        );
    }

    #[test]
    fn a_row_with_an_extra_column_is_refused() {
        let error = read_text(&format!("{MONTH_HEADER}\n{WIN_LINE},9\n")).unwrap_err();
        assert!(
            error.ends_with(":2: extra value \"9\" after the last column, quiet_says"),
            "{error}"
        );
    }

    #[test]
    fn a_wrong_header_is_refused_with_the_column_it_gets_wrong() {
        let renamed = MONTH_HEADER.replace("winner", "victor");
        let short = without_last_column(MONTH_HEADER);
        let long = format!("{MONTH_HEADER},notes");
        for (header, reason) in [
            (
                renamed.as_str(),
                "the header has \"victor\" in place of winner",
            ),
            (short, "the line ends before column quiet_says"),
            (
                long.as_str(),
                "extra value \"notes\" after the last column, quiet_says",
            ),
            (WIN_LINE, "the header has \"app\" in place of source"),
            ("", "the header has \"\" in place of source"),
        ] {
            let error = read_text(&format!("{header}\n{WIN_LINE}\n")).unwrap_err();
            assert!(error.ends_with(&format!(":1: {reason}")), "{error}");
        }
    }

    #[test]
    fn a_missing_file_is_an_error_naming_it() {
        let scratch = Scratch::new();
        let path = scratch.0.join("absent.csv");
        let error = read(&path).unwrap_err().to_string();
        assert!(
            error.starts_with(&format!("{}: ", path.display())),
            "{error}"
        );
    }

    #[test]
    fn exactly_half_the_players_at_3x_does_not_flag_and_one_more_does() {
        let half = judge_speeds([501, 501, 500, 0]);
        assert_eq!((half.fast_players, half.fast_flag), (2, false));
        let more = judge_speeds([501, 501, 501, 0]);
        assert_eq!((more.fast_players, more.fast_flag), (3, true));
    }

    #[test]
    fn the_mean_is_taken_over_the_complete_rows() {
        let v = judge_speeds([501, 501, 501, 0]);
        assert_eq!(v.mean_fast_pm, 375);
        assert!(verdict_text(&v, &rules()).contains("(mean 37.5%)"));
    }

    #[test]
    fn exactly_half_the_players_above_600_fails_the_aether_measure() {
        let half = judge_aether([601, 601, 600, 200]);
        assert_eq!((half.rich_players, half.aether_pass), (2, false));
        let fewer = judge_aether([601, 600, 600, 200]);
        assert_eq!((fewer.rich_players, fewer.aether_pass), (1, true));
    }

    #[test]
    fn an_incomplete_row_counts_for_aether_and_coverage_but_not_for_speed() {
        let restarted = MonthRow {
            covenant_ticks: 3_599,
            covenant_ticks_3x: 3_599,
            ..loss_row()
        };
        let v = judge(&[restarted]);
        assert_eq!((v.months, v.rich_players), (1, 1));
        assert!(v.coverage.loss && v.coverage.science);
        assert_eq!((v.complete, v.fast_players, v.mean_fast_pm), (0, 0, 0));
        assert!(!v.fast_flag);
    }

    #[test]
    fn a_draw_is_neither_a_win_nor_a_loss_but_covers_its_area() {
        let draw = MonthRow {
            winner: None,
            say: Some((Faction::Tidewardens, Area::Planet)),
            ..win_row()
        };
        let planet_only = Coverage {
            planet: true,
            ..Coverage::default()
        };
        assert_eq!(judge(&[draw]).coverage, planet_only);
    }

    #[test]
    fn a_month_without_a_covenant_has_no_speed() {
        let row = MonthRow {
            covenant_ticks: 0,
            covenant_full_ticks: 0,
            ..win_row()
        };
        assert_eq!(fast_pm(&row), 0);
    }

    #[test]
    fn the_largest_counts_do_not_overflow() {
        let row = MonthRow {
            covenant_ticks: 1,
            covenant_full_ticks: 1,
            covenant_ticks_3x: u32::MAX,
            end_aether: i32::MAX,
            ..win_row()
        };
        assert_eq!(fast_pm(&row), i32::MAX);
        let v = judge(&[row.clone(), row]);
        assert_eq!((v.mean_fast_pm, v.fast_flag), (i32::MAX, true));
        assert!(compare_share(u32::MAX, u32::MAX, i32::MAX).is_lt());
        assert!(compare_share(u32::MAX, u32::MAX, i32::MIN).is_gt());
    }

    #[test]
    fn the_verdict_text_is_four_lines_in_this_wording() {
        assert_eq!(
            judged_text(&[win_row(), loss_row()]),
            "Months: 2 (2 with the whole covenant observed)\n\
             Coverage: win yes, loss yes, People yes, Planet no, Science yes\n\
             3x speed: 0 of 2 players used 3x for more than half the covenant (mean 0.0%); need not more than half: PASS\n\
             Aether: 2 of 2 players ended above 600 Aether; need fewer than half: FAIL (the five event costs are too low)\n"
        );
    }

    #[test]
    fn the_3x_fail_hint_names_both_remedy_keys() {
        let text = judged_text(&[row_at_speed(501)]);
        let speed = text.lines().nth(2).unwrap();
        assert!(
            speed.ends_with(
                "FAIL (move the events to days 18, 21, 25, 29 and 33 in events.ron and set covenant.default_rider to Some(Shorten) in home.ron)"
            ),
            "{speed}"
        );
    }

    #[test]
    fn no_rows_give_no_pass() {
        let v = judge(&[]);
        assert_eq!((v.months, v.complete), (0, 0));
        assert_eq!(v.coverage, Coverage::default());
        assert!(!v.fast_flag && !v.aether_pass);
        let text = judged_text(&[]);
        assert_eq!(text.lines().count(), 4);
        assert!(!text.contains("PASS") && !text.contains("FAIL"), "{text}");
    }
}
