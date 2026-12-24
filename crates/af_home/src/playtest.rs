//! The playtest's record of a finished Month: one CSV row, and how much of the covenant was
//! played at 3x (HA 5.5, V2 L1612 and L1613). Reading and judging the rows is `af-headless`'s.

use crate::{
    ids::PerFaction,
    ledger::{Covenant, QuietSay, Rider, Weighing},
    question::QuestionJob,
    sim::HomeSim,
    summary::{Summary, format_seed},
    time::{Day, HomeTick, TICKS_PER_DAY, day_of},
    weighing::ResultName,
};
use af_cards::use_row::Area;
use af_sim::{fixed::AETHER60_PER_AETHER, ids::Faction};
use std::{
    fs::{File, OpenOptions},
    io::{BufRead, BufReader, Error, ErrorKind, Write},
    path::Path,
};

/// The columns of a row. `MonthRow::to_csv` writes its values in this order.
pub const MONTH_HEADER: &str = "source,age_seed,winner,result,say_holder,say_area,shorten,covenant_ticks,covenant_full_ticks,covenant_ticks_3x,end_aether,hearth_start,hearth_end,guard_start,guard_end,accord_end,aims_met,aims_total,question,dissents_tidewardens,dissents_ironcrown,hands_lost,weighing_starts,quiet_says";

/// The word for a winner, a result, a Say or a question the Month did not have.
const NONE: &str = "none";

/// The covenant's ticks that were stepped, and those of them stepped at 3x. It is not saved, so
/// a restart during the covenant leaves it short of the covenant's full ticks (A18-2).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct CovenantSpeed {
    pub ticks: u32,
    pub ticks_fast: u32,
}

impl CovenantSpeed {
    /// Counts the tick `before` that the last step of `sim` left, `fast` when it ran at 3x.
    /// A held tick counts as nothing, and so does one outside the covenant's own days.
    pub fn observe(&mut self, before: HomeTick, sim: &HomeSim, fast: bool) {
        let clock_moved = sim.tick() > before;
        let covenant = sim.ledger().covenant.as_ref();
        if clock_moved && covenant.is_some_and(|covenant| is_covenant_tick(covenant, before)) {
            self.ticks += 1;
            self.ticks_fast += u32::from(fast);
        }
    }
}

fn is_covenant_tick(covenant: &Covenant, tick: HomeTick) -> bool {
    let day_after = covenant.day_begun + covenant.length_days;
    (covenant.day_begun..day_after).contains(&day_of(tick))
}

/// How far the Month's one question came.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum QuestionState {
    None,
    Funded,
    Answered,
}

/// A finished Month as the playtest records it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct MonthRow {
    /// "app" or "headless".
    pub source: String,
    pub age_seed: u64,
    /// `None` on a draw and without a Weighing.
    pub winner: Option<Faction>,
    /// `None` without a Weighing.
    pub result: Option<ResultName>,
    /// The Say's holder and area; `None` without a covenant.
    pub say: Option<(Faction, Area)>,
    pub shorten: bool,
    pub covenant_ticks: u32,
    pub covenant_full_ticks: u32,
    pub covenant_ticks_3x: u32,
    /// Whole Aether.
    pub end_aether: i32,
    /// At the start and at the end, as in `guard`.
    pub hearth: (i32, i32),
    pub guard: (i32, i32),
    pub accord_end: i32,
    pub aims_met: u8,
    pub aims_total: u8,
    pub question: QuestionState,
    pub dissents: PerFaction<u16>,
    /// The player's, the Tidewardens'.
    pub hands_lost: u16,
    /// More than 1 when the Weighing was played again from the gate's save.
    pub weighing_starts: u16,
    /// The findings settled by a Quiet Say, the second finding's measure.
    pub quiet_says: Vec<QuietRow>,
}

/// One Quiet Say as a row records it, written `use_id@day`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct QuietRow {
    pub use_id: String,
    pub day: Day,
}

impl MonthRow {
    /// The row of a closed Month; `None` until "Close the Month" is pressed.
    ///
    /// # Panics
    /// Panics if `source` would break the CSV line, or if the purse exceeds `i32::MAX` Aether.
    pub fn from_sim(source: &str, sim: &HomeSim, speed: &CovenantSpeed) -> Option<MonthRow> {
        assert!(
            !source.contains([',', '\n', '\r']),
            "a row's source is one word, not {source:?}"
        );
        let summary = sim.summary()?;
        let ledger = sim.ledger();
        let covenant = ledger.covenant.as_ref();
        Some(MonthRow {
            source: source.to_owned(),
            age_seed: summary.age_seed,
            winner: ledger.weighing.as_ref().and_then(winner_of),
            result: summary.result,
            say: summary
                .say
                .as_ref()
                .map(|(holder, area, _)| (*holder, *area)),
            shorten: covenant.is_some_and(|covenant| covenant.rider == Some(Rider::Shorten)),
            covenant_ticks: speed.ticks,
            covenant_full_ticks: covenant.map_or(0, full_ticks),
            covenant_ticks_3x: speed.ticks_fast,
            end_aether: whole_aether(&summary),
            hearth: (summary.start.hearth, summary.end.hearth),
            guard: (summary.start.guard, summary.end.guard),
            accord_end: summary.end.accord,
            aims_met: aim_count(summary.aims.iter().filter(|aim| aim.met).count()),
            aims_total: aim_count(summary.aims.len()),
            question: question_state(ledger.question.as_ref()),
            dissents: summary.dissents,
            hands_lost: summary.hands_lost.tidewardens,
            weighing_starts: ledger.weighing_starts,
            quiet_says: summary.quiet_says.iter().map(quiet_row).collect(),
        })
    }

    /// The row as one CSV line without its line end, in `MONTH_HEADER`'s order.
    pub fn to_csv(&self) -> String {
        let values: Vec<String> = MONTH_HEADER
            .split(',')
            .map(|column| self.value(column))
            .collect();
        values.join(",")
    }

    /// Every value is made of fixed words, ids and numbers, so none needs quoting.
    fn value(&self, column: &str) -> String {
        match column {
            "source" => self.source.clone(),
            "age_seed" => format_seed(self.age_seed),
            "winner" => self.winner.map_or(NONE, faction_word).into(),
            "result" => self.result.map_or(NONE, result_word).into(),
            "say_holder" => self
                .say
                .map_or(NONE, |(holder, _)| faction_word(holder))
                .into(),
            "say_area" => self.say.map_or(NONE, |(_, area)| area_word(area)).into(),
            "shorten" => u8::from(self.shorten).to_string(),
            "covenant_ticks" => self.covenant_ticks.to_string(),
            "covenant_full_ticks" => self.covenant_full_ticks.to_string(),
            "covenant_ticks_3x" => self.covenant_ticks_3x.to_string(),
            "end_aether" => self.end_aether.to_string(),
            "hearth_start" => self.hearth.0.to_string(),
            "hearth_end" => self.hearth.1.to_string(),
            "guard_start" => self.guard.0.to_string(),
            "guard_end" => self.guard.1.to_string(),
            "accord_end" => self.accord_end.to_string(),
            "aims_met" => self.aims_met.to_string(),
            "aims_total" => self.aims_total.to_string(),
            "question" => question_word(self.question).into(),
            "dissents_tidewardens" => self.dissents.tidewardens.to_string(),
            "dissents_ironcrown" => self.dissents.ironcrown.to_string(),
            "hands_lost" => self.hands_lost.to_string(),
            "weighing_starts" => self.weighing_starts.to_string(),
            "quiet_says" => quiet_word(&self.quiet_says),
            _ => unreachable!("MONTH_HEADER names a column without a value: {column}"),
        }
    }
}

fn quiet_row(quiet: &QuietSay) -> QuietRow {
    QuietRow {
        use_id: quiet.use_id.clone(),
        day: quiet.day,
    }
}

/// `none`, or every Quiet Say as `use_id@day`, `;` between them.
fn quiet_word(quiet_says: &[QuietRow]) -> String {
    if quiet_says.is_empty() {
        return NONE.into();
    }
    let words = quiet_says
        .iter()
        .map(|quiet| format!("{}@{}", quiet.use_id, quiet.day));
    words.collect::<Vec<_>>().join(";")
}

fn winner_of(weighing: &Weighing) -> Option<Faction> {
    weighing.report.as_ref()?.winner
}

fn full_ticks(covenant: &Covenant) -> u32 {
    u32::from(covenant.length_days) * TICKS_PER_DAY
}

fn whole_aether(summary: &Summary) -> i32 {
    i32::try_from(summary.aether / AETHER60_PER_AETHER).expect("a Month's purse fits in i32")
}

fn aim_count(aims: usize) -> u8 {
    u8::try_from(aims).expect("a Month's Aims fit in u8")
}

fn question_state(question: Option<&QuestionJob>) -> QuestionState {
    match question {
        None => QuestionState::None,
        Some(question) if question.proved => QuestionState::Answered,
        Some(_) => QuestionState::Funded,
    }
}

fn faction_word(faction: Faction) -> &'static str {
    match faction {
        Faction::Tidewardens => "tidewardens",
        Faction::Ironcrown => "ironcrown",
    }
}

fn result_word(result: ResultName) -> &'static str {
    match result {
        ResultName::Carried => "carried",
        ResultName::SetDown => "set_down",
        ResultName::WeighedClose => "weighed_close",
        ResultName::Weighed => "weighed",
        ResultName::Unweighed => "unweighed",
    }
}

fn area_word(area: Area) -> &'static str {
    match area {
        Area::War => "war",
        Area::Science => "science",
        Area::Planet => "planet",
        Area::People => "people",
        Area::Horizon => "horizon",
        Area::Common => "common",
    }
}

fn question_word(question: QuestionState) -> &'static str {
    match question {
        QuestionState::None => NONE,
        QuestionState::Funded => "funded",
        QuestionState::Answered => "answered",
    }
}

/// Adds `row` to the CSV file at `path`, after `MONTH_HEADER` when the file is missing or empty.
/// The folder must exist.
///
/// # Errors
/// `InvalidData` for a file that starts with another header, such as one an earlier version wrote:
/// it is left as it was.
pub fn append(path: &Path, row: &MonthRow) -> std::io::Result<()> {
    let mut file = OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(path)?;
    let mut text = row.to_csv() + "\n";
    if file.metadata()?.len() == 0 {
        text = format!("{MONTH_HEADER}\n{text}");
    } else {
        check_header(&file)?;
    }
    file.write_all(text.as_bytes())
}

/// A row under another header would leave a file that no reader takes.
fn check_header(file: &File) -> std::io::Result<()> {
    let mut first_line = String::new();
    BufReader::new(file).read_line(&mut first_line)?;
    if first_line.trim_end_matches(['\r', '\n']) == MONTH_HEADER {
        return Ok(());
    }
    Err(Error::new(
        ErrorKind::InvalidData,
        "its first line is not this version's header, so no row was added; name a new file",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        command::{HomeAction, HomeCommand, Prompt},
        ids::ProjectId,
        testkit::{
            act_accepted, carried, close, dismiss_start_card, home, quiet_answer, refusal,
            report_d, run_to_close, run_to_dawn, to_covenant, to_gate,
        },
        weighing::WeighingReport,
    };
    use std::{fs, io::ErrorKind, path::PathBuf};

    /// The plan's Appendix A, "The two CSV rows".
    const WIN_LINE: &str = "app,0x0000000000000007,tidewardens,carried,tidewardens,people,0,7200,7200,0,1040,55,60,60,60,50,4,4,answered,0,1,2,1,none";
    const LOSS_LINE: &str = "app,0x0000000000000007,ironcrown,weighed_close,ironcrown,science,1,3600,3600,0,1080,55,57,60,60,50,2,4,none,1,0,3,1,none";

    fn win_row() -> MonthRow {
        MonthRow {
            source: "app".into(),
            age_seed: 7,
            winner: Some(Faction::Tidewardens),
            result: Some(ResultName::Carried),
            say: Some((Faction::Tidewardens, Area::People)),
            shorten: false,
            covenant_ticks: 7_200,
            covenant_full_ticks: 7_200,
            covenant_ticks_3x: 0,
            end_aether: 1_040,
            hearth: (55, 60),
            guard: (60, 60),
            accord_end: 50,
            aims_met: 4,
            aims_total: 4,
            question: QuestionState::Answered,
            dissents: PerFaction {
                tidewardens: 0,
                ironcrown: 1,
            },
            hands_lost: 2,
            weighing_starts: 1,
            quiet_says: vec![],
        }
    }

    fn loss_row() -> MonthRow {
        MonthRow {
            winner: Some(Faction::Ironcrown),
            result: Some(ResultName::WeighedClose),
            say: Some((Faction::Ironcrown, Area::Science)),
            shorten: true,
            covenant_ticks: 3_600,
            covenant_full_ticks: 3_600,
            end_aether: 1_080,
            hearth: (55, 57),
            aims_met: 2,
            question: QuestionState::None,
            dissents: PerFaction {
                tidewardens: 1,
                ironcrown: 0,
            },
            hands_lost: 3,
            ..win_row()
        }
    }

    /// A folder of its own under the system's temporary directory, removed when the test ends.
    struct ScratchFolder(PathBuf);

    impl ScratchFolder {
        fn new(test: &str) -> Self {
            let name = format!("aetherfall-af_home-playtest-{}-{test}", std::process::id());
            let folder = std::env::temp_dir().join(name);
            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        fn file(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for ScratchFolder {
        fn drop(&mut self) {
            // Best effort: a panic here would hide the failure of the test itself.
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn lines_of(path: &Path) -> Vec<String> {
        let text = fs::read_to_string(path).unwrap();
        text.lines().map(String::from).collect()
    }

    /// Steps `actions` at the current tick, asserts none was refused and observes the step.
    fn step_observed(
        sim: &mut HomeSim,
        speed: &mut CovenantSpeed,
        actions: &[HomeAction],
        fast: bool,
    ) {
        let before = sim.tick();
        let commands: Vec<HomeCommand> = actions
            .iter()
            .map(|action| HomeCommand {
                tick: before,
                action: action.clone(),
            })
            .collect();
        sim.step(&commands);
        assert_eq!(refusal(sim.events()), None, "{actions:?} at tick {before}");
        speed.observe(before, sim, fast);
    }

    /// Observes every step to the Close prompt, at 3x from the dawn of day `fast_from` on. The step
    /// that answers an event card quietly moves the clock, so it is observed like any other.
    fn run_to_close_observed(sim: &mut HomeSim, speed: &mut CovenantSpeed, fast_from: Day) {
        while sim.ledger().prompts.last() != Some(&Prompt::Close) {
            let answer = quiet_answer(sim);
            let goes_on = answer.is_some() || !sim.blocked();
            assert!(goes_on, "held before the close: {:?}", sim.ledger().prompts);
            let fast = sim.day() >= fast_from;
            step_observed(sim, speed, answer.as_slice(), fast);
        }
    }

    /// The speed of the covenant that `report` makes, observed from its first tick on: the step
    /// that records the match is already one of day 16.
    fn covenant_speed(report: WeighingReport, fast_from: Day) -> CovenantSpeed {
        let mut sim = home();
        to_gate(&mut sim, Area::People);
        let mut speed = CovenantSpeed::default();
        for action in [
            HomeAction::RecordWeighing(report),
            HomeAction::Dismiss(Prompt::Say),
        ] {
            step_observed(&mut sim, &mut speed, &[action], false);
        }
        run_to_close_observed(&mut sim, &mut speed, fast_from);
        speed
    }

    /// A Month closed after `report` settled a Science Tender.
    fn closed_month(report: WeighingReport) -> HomeSim {
        let mut sim = home();
        to_covenant(&mut sim, Area::Science, report);
        run_to_close(&mut sim);
        act_accepted(&mut sim, HomeAction::CloseMonth);
        sim
    }

    fn drawn_month_row() -> MonthRow {
        let sim = closed_month(report_d());
        MonthRow::from_sim("headless", &sim, &CovenantSpeed::default()).unwrap()
    }

    #[test]
    fn the_win_row_is_the_appendix_line() {
        assert_eq!(win_row().to_csv(), WIN_LINE);
    }

    #[test]
    fn the_loss_row_is_the_appendix_line() {
        assert_eq!(loss_row().to_csv(), LOSS_LINE);
    }

    #[test]
    fn a_quiet_say_is_written_as_its_use_and_its_day() {
        let quiet = |use_id: &str, day| QuietRow {
            use_id: use_id.into(),
            day,
        };
        let row = MonthRow {
            quiet_says: vec![quiet("PLA-2d.War", 21), quiet("PLA-2c.People", 46)],
            ..win_row()
        };
        assert!(row.to_csv().ends_with(",1,PLA-2d.War@21;PLA-2c.People@46"));
    }

    #[test]
    fn a_row_has_as_many_columns_as_the_header() {
        let columns = MONTH_HEADER.split(',').count();
        for row in [win_row(), loss_row(), drawn_month_row()] {
            assert_eq!(row.to_csv().split(',').count(), columns, "{row:?}");
        }
    }

    #[test]
    fn each_result_has_its_word() {
        use ResultName::*;
        assert_eq!(
            [Carried, SetDown, WeighedClose, Weighed, Unweighed].map(result_word),
            [
                "carried",
                "set_down",
                "weighed_close",
                "weighed",
                "unweighed"
            ]
        );
    }

    #[test]
    fn each_faction_area_and_question_state_has_its_word() {
        assert_eq!(
            [Faction::Tidewardens, Faction::Ironcrown].map(faction_word),
            ["tidewardens", "ironcrown"]
        );
        assert_eq!(
            [Area::War, Area::People, Area::Planet, Area::Science].map(area_word),
            ["war", "people", "planet", "science"]
        );
        use QuestionState::*;
        assert_eq!(
            [None, Funded, Answered].map(question_word),
            ["none", "funded", "answered"]
        );
    }

    #[test]
    fn append_writes_the_header_once() {
        let scratch = ScratchFolder::new("header-once");
        let path = scratch.file("home.csv");
        append(&path, &win_row()).unwrap();
        append(&path, &loss_row()).unwrap();
        assert_eq!(lines_of(&path), [MONTH_HEADER, WIN_LINE, LOSS_LINE]);
    }

    #[test]
    fn append_writes_the_header_into_an_empty_file() {
        let scratch = ScratchFolder::new("empty-file");
        let path = scratch.file("home.csv");
        fs::write(&path, "").unwrap();
        append(&path, &win_row()).unwrap();
        assert_eq!(lines_of(&path), [MONTH_HEADER, WIN_LINE]);
    }

    #[test]
    fn append_refuses_a_file_of_an_earlier_header_and_leaves_it_as_it_was() {
        let scratch = ScratchFolder::new("earlier-header");
        let path = scratch.file("home.csv");
        let header = MONTH_HEADER.strip_suffix(",quiet_says").unwrap();
        let row = WIN_LINE.strip_suffix(",none").unwrap();
        let earlier = format!("{header}\n{row}\n");
        fs::write(&path, &earlier).unwrap();
        let error = append(&path, &win_row()).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData);
        assert!(error.to_string().contains("header"), "{error}");
        assert_eq!(fs::read_to_string(&path).unwrap(), earlier);
    }

    #[test]
    fn append_to_a_missing_folder_is_an_error() {
        let scratch = ScratchFolder::new("missing-folder");
        let path = scratch.file("missing/home.csv");
        let error = append(&path, &win_row()).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::NotFound);
    }

    #[test]
    fn the_covenant_counter_counts_only_covenant_ticks_and_only_fast_ones_as_fast() {
        let speed = covenant_speed(carried(Faction::Tidewardens), 20);
        assert_eq!(
            speed,
            CovenantSpeed {
                ticks: 30 * 240,
                ticks_fast: 26 * 240, // days 20 to 45
            }
        );
    }

    #[test]
    fn the_covenant_counter_stops_at_3600_ticks_with_shorten() {
        // The lamp goes out at the dawn of day 31; the Month runs on at 3x to day 46.
        let speed = covenant_speed(close(Faction::Tidewardens), 20);
        assert_eq!(
            speed,
            CovenantSpeed {
                ticks: 15 * 240,
                ticks_fast: 11 * 240, // days 20 to 30
            }
        );
    }

    #[test]
    fn a_held_tick_is_not_counted() {
        let mut sim = home();
        to_covenant(&mut sim, Area::People, carried(Faction::Tidewardens));
        run_to_dawn(&mut sim, 19);
        let mut speed = CovenantSpeed::default();
        step_observed(&mut sim, &mut speed, &[], true); // opens the card of day 19
        assert!(sim.blocked());
        let one_fast_tick = CovenantSpeed {
            ticks: 1,
            ticks_fast: 1,
        };
        assert_eq!(speed, one_fast_tick);

        for fast in [true, false] {
            step_observed(&mut sim, &mut speed, &[], fast);
        }
        assert_eq!(speed, one_fast_tick);
    }

    #[test]
    fn a_month_without_a_weighing_writes_none_and_zero() {
        // Long Count never assigned: no Tender, so no Weighing and no covenant.
        let mut sim = home();
        dismiss_start_card(&mut sim);
        let mut speed = CovenantSpeed::default();
        run_to_close_observed(&mut sim, &mut speed, 1);
        act_accepted(&mut sim, HomeAction::CloseMonth);
        let row = MonthRow::from_sim("headless", &sim, &speed).unwrap();
        assert_eq!((row.winner, row.result, row.say), (None, None, None));
        assert_eq!(
            (
                row.covenant_ticks,
                row.covenant_full_ticks,
                row.covenant_ticks_3x
            ),
            (0, 0, 0)
        );
        assert_eq!((row.shorten, row.weighing_starts), (false, 0));
        let csv = row.to_csv();
        let values: Vec<&str> = csv.split(',').collect();
        assert_eq!(values[2..6], ["none"; 4]);
    }

    #[test]
    fn no_row_before_the_close() {
        let mut sim = home();
        to_covenant(&mut sim, Area::People, carried(Faction::Tidewardens));
        let speed = CovenantSpeed::default();
        assert_eq!(MonthRow::from_sim("app", &sim, &speed), None);
        run_to_close(&mut sim);
        assert_eq!(MonthRow::from_sim("app", &sim, &speed), None);
    }

    #[test]
    fn a_closed_month_fills_its_row() {
        let sim = closed_month(close(Faction::Tidewardens));
        let speed = CovenantSpeed {
            ticks: 3_000,
            ticks_fast: 1_000,
        };
        let summary = sim.summary().unwrap();
        let met = summary.aims.iter().filter(|aim| aim.met).count();
        assert_eq!(
            MonthRow::from_sim("headless", &sim, &speed),
            Some(MonthRow {
                source: "headless".into(),
                age_seed: 1,
                winner: Some(Faction::Tidewardens),
                result: Some(ResultName::WeighedClose),
                say: Some((Faction::Tidewardens, Area::Science)),
                shorten: true,
                covenant_ticks: 3_000,
                covenant_full_ticks: 3_600,
                covenant_ticks_3x: 1_000,
                end_aether: i32::try_from(summary.aether / AETHER60_PER_AETHER).unwrap(),
                hearth: (55, summary.end.hearth),
                guard: (60, summary.end.guard),
                accord_end: summary.end.accord,
                aims_met: u8::try_from(met).unwrap(),
                aims_total: 4,
                question: QuestionState::None,
                dissents: PerFaction {
                    tidewardens: 0,
                    ironcrown: 1,
                },
                hands_lost: 2,
                weighing_starts: 1,
                quiet_says: vec![],
            })
        );
    }

    #[test]
    fn a_draw_has_a_say_but_no_winner() {
        // The finder's Tender is adopted on a draw (R75).
        let row = drawn_month_row();
        assert_eq!(row.winner, None);
        assert_eq!(row.result, Some(ResultName::Unweighed));
        assert_eq!(row.say, Some((Faction::Tidewardens, Area::Science)));
    }

    #[test]
    fn a_question_is_funded_until_it_is_proved() {
        assert_eq!(question_state(None), QuestionState::None);
        let mut question = QuestionJob::funded(ProjectId(1), "weather".into());
        assert_eq!(question_state(Some(&question)), QuestionState::Funded);
        question.proved = true;
        assert_eq!(question_state(Some(&question)), QuestionState::Answered);
    }

    #[test]
    #[should_panic(expected = "a row's source is one word")]
    fn a_source_with_a_comma_is_refused() {
        MonthRow::from_sim("app,headless", &home(), &CovenantSpeed::default());
    }
}
