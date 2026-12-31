//! Whether a saved Month goes on under the loaded rules (HA 3.16). Its clock must stand within the
//! Month, all it names must exist, no use may be built twice and no card proved twice, and no event
//! it has had may come again. Under rules other than its own, its research and its Weighing must
//! still be to come. The first misfit refuses the save; nothing in it is dropped or replaced.

use crate::{
    carried::CarriedOver,
    command::Prompt,
    data::HomeData,
    events::{self, Pending},
    ids::{BenchId, PlotId},
    ledger::{DiscoveryState, HomeState, Job, Ledger, Tender},
    measures::Cause,
    schedule::Schedule,
    sim::starting_discoveries,
    time::dawn_of,
};
use af_cards::use_row::Area;
use std::{borrow::Cow, collections::BTreeSet, fmt};

/// `state` is one that a Month can stand at, whatever rules it was saved under. A damaged save file
/// may hold any other.
///
/// # Errors
/// When its clock stands beyond the Month, it names what neither `data` nor the save has, or it has
/// built a use twice.
pub(crate) fn check_state(state: &HomeState, data: &HomeData) -> Result<(), String> {
    check_clock(state, data)?;
    check_names(&names_in(&state.ledger), data)
        .map_err(|unknown| format!("the save holds {unknown}"))?;
    check_each_use_is_built_once(&state.ledger)?;
    check_each_trial_is_held_once(&state.ledger)?;
    check_the_projects_at_work(&state.ledger)
}

fn check_clock(state: &HomeState, data: &HomeData) -> Result<(), String> {
    check_the_tick_is_of_its_day(state)?;
    if clock_runs_on(&state.ledger) {
        check_the_close_is_to_come(&state.ledger, data)?;
    }
    Ok(())
}

/// The next dawn begins a new day, so no tick after it belongs to the last day begun.
fn check_the_tick_is_of_its_day(state: &HomeState) -> Result<(), String> {
    let (tick, day) = (state.tick, state.ledger.day);
    let next_dawn = day.checked_add(1).map(dawn_of);
    if next_dawn.is_none_or(|dawn| tick > dawn) {
        return Err(format!("the save is at tick {tick}, beyond its day {day}"));
    }
    Ok(())
}

/// Each open card is of an event `schedule` has today, and none answered is still to come.
///
/// # Errors
/// The first event that does not fit its day.
pub(crate) fn check_events_are_of_the_month(
    ledger: &Ledger,
    schedule: &Schedule,
) -> Result<(), String> {
    if !clock_runs_on(ledger) {
        return Ok(());
    }
    check_open_cards_are_todays(ledger, schedule)?;
    check_no_event_comes_again(ledger, schedule)
}

/// A checked `state` as it goes on under `data`: unchanged, but for the discoveries its own rules
/// did not have yet, which start as they do in a new Month.
///
/// # Errors
/// The first thing in `state` that `data` does not fit.
pub(crate) fn fit_to_rules(mut state: HomeState, data: &HomeData) -> Result<HomeState, String> {
    if clock_runs_on(&state.ledger) {
        check_course(&state.ledger, data)?;
    }
    for (id, start) in starting_discoveries(data) {
        state.ledger.discoveries.entry(id).or_insert(start);
    }
    Ok(state)
}

/// The ids and indexes in a part of a save, each to be one the rules have. Card ids are left to the
/// pack check.
#[derive(Default)]
pub(crate) struct Names<'a> {
    discoveries: Vec<&'a str>,
    uses: Vec<Cow<'a, str>>,
    events: Vec<&'a str>,
    /// Each with its event.
    choices: Vec<(&'a str, &'a str)>,
    marks: Vec<&'a str>,
    question_tags: Vec<&'a str>,
    benches: Vec<BenchId>,
    plots: Vec<PlotId>,
    trials: Vec<&'a str>,
}

impl<'a> Names<'a> {
    pub(crate) fn discovery(&mut self, id: &'a str) {
        self.discoveries.push(id);
    }

    pub(crate) fn use_id(&mut self, id: &'a str) {
        self.uses.push(Cow::Borrowed(id));
    }

    /// The use of `discovery` in `area`, by the id the tree file must give it
    /// (`HomeData::validate_tree`).
    pub(crate) fn use_in(&mut self, discovery: &'a str, area: Area) {
        self.discovery(discovery);
        self.uses.push(Cow::Owned(format!("{discovery}.{area:?}")));
    }

    pub(crate) fn event(&mut self, id: &'a str) {
        self.events.push(id);
    }

    pub(crate) fn choice(&mut self, event: &'a str, choice: &'a str) {
        self.event(event);
        self.choices.push((event, choice));
    }

    pub(crate) fn mark(&mut self, mark: &'a str) {
        self.marks.push(mark);
    }

    pub(crate) fn bench(&mut self, id: BenchId) {
        self.benches.push(id);
    }

    pub(crate) fn plot(&mut self, id: PlotId) {
        self.plots.push(id);
    }

    /// Only a research topic's Trial asks how it is held.
    pub(crate) fn trial(&mut self, discovery: &'a str) {
        self.discovery(discovery);
        self.trials.push(discovery);
    }

    pub(crate) fn job(&mut self, job: &'a Job) {
        match job {
            Job::Research { discovery } => self.discovery(discovery),
            Job::ReadyUse { use_id } => self.use_id(use_id),
            Job::MendingNets | Job::AskQuestion => {}
        }
    }

    pub(crate) fn cause(&mut self, cause: &'a Cause) {
        match cause {
            Cause::Shelf { plot } => self.plot(*plot),
            Cause::Use { use_id, .. } => self.use_id(use_id),
            Cause::Event { id, choice } => self.choice(id, choice),
            Cause::EventEnded { id } => self.event(id),
            Cause::Echo | Cause::Trust { .. } => {}
        }
    }
}

/// An id or index that a save holds and the rules do not know.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum UnknownName {
    NotInTheGame { kind: &'static str, name: String },
    TrialNotResearched { discovery: String },
}

impl fmt::Display for UnknownName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotInTheGame { kind, name } => {
                write!(f, "{kind} {name}, which this game does not have")
            }
            Self::TrialNotResearched { discovery } => write!(
                f,
                "a Trial of discovery {discovery}, which this game's Month does not research"
            ),
        }
    }
}

/// # Errors
/// The first of `names` that `data` does not have.
pub(crate) fn check_names(names: &Names, data: &HomeData) -> Result<(), UnknownName> {
    let mut discoveries = names.discoveries.iter();
    refuse_missing("discovery", discoveries.find(|id| data.entry(id).is_none()))?;
    let mut uses = names.uses.iter();
    refuse_missing("use", uses.find(|id| data.use_row(id).is_none()))?;
    let mut events = names.events.iter();
    refuse_missing("event", events.find(|id| events::event(data, id).is_none()))?;
    let mut choices = names.choices.iter();
    let choice = choices.find(|(event, choice)| !has_choice(data, event, choice));
    refuse_missing(
        "choice",
        choice.map(|(event, choice)| format!("{choice} of event {event}")),
    )?;
    let mut marks = names.marks.iter();
    let has = |known: &[String], name: &str| known.iter().any(|known| known == name);
    refuse_missing(
        "Mark",
        marks.find(|mark| !has(&data.mark.slice_marks, mark)),
    )?;
    let mut tags = names.question_tags.iter();
    refuse_missing(
        "question tag",
        tags.find(|tag| !has(&data.jobs.question.tags, tag)),
    )?;
    let mut benches = names.benches.iter();
    let bench = benches.find(|id| usize::from(id.0) >= data.jobs.hall_jobs.len());
    refuse_missing("Bench", bench.map(|id| shown_number(id.0)))?;
    let mut plots = names.plots.iter();
    let plot = plots.find(|id| id.0 >= data.shelf.plots);
    refuse_missing("Plot", plot.map(|id| shown_number(id.0)))?;
    let mut trials = names.trials.iter();
    match trials.find(|discovery| data.jobs.research.topic(discovery).is_none()) {
        Some(discovery) => Err(UnknownName::TrialNotResearched {
            discovery: (*discovery).to_owned(),
        }),
        None => Ok(()),
    }
}

/// A Trial is asked or answered, never both.
fn check_each_trial_is_held_once(ledger: &Ledger) -> Result<(), String> {
    let mut seen = BTreeSet::new();
    let mut held = trials_held(ledger);
    match held.find(|discovery| !seen.insert(*discovery)) {
        Some(discovery) => Err(format!(
            "the save holds the Trial of discovery {discovery} more than once"
        )),
        None => Ok(()),
    }
}

fn trials_held(ledger: &Ledger) -> impl Iterator<Item = &String> {
    trials_asked(ledger).chain(ledger.trial_manners.keys())
}

fn trials_asked(ledger: &Ledger) -> impl Iterator<Item = &String> {
    ledger.prompts.iter().filter_map(|prompt| match prompt {
        Prompt::Trial { discovery } => Some(discovery),
        _ => None,
    })
}

/// A Bench is at work on a project of the save's own.
fn check_the_projects_at_work(ledger: &Ledger) -> Result<(), String> {
    let mut at_work = ledger
        .benches
        .iter()
        .filter_map(|bench| Some((bench.id, bench.project?)));
    match at_work.find(|(_, project)| !ledger.projects.contains_key(project)) {
        Some((bench, project)) => Err(format!(
            "the save has Bench {} at work on project {}, which it does not hold",
            shown_number(bench.0),
            project.0
        )),
        None => Ok(()),
    }
}

/// A use gives what it gives once, and the next Month takes each only once.
fn check_each_use_is_built_once(ledger: &Ledger) -> Result<(), String> {
    let mut seen = BTreeSet::new();
    let mut built = ledger.built.iter().map(|built| &built.use_id);
    refuse_repeated("use", built.find(|id| !seen.insert(*id)))
}

/// The question's leads, one of which it proves, are cards that no Month before has proved.
///
/// # Errors
/// The first card that would be proved twice.
pub(crate) fn check_no_card_is_proved_again(
    ledger: &Ledger,
    carried: &CarriedOver,
) -> Result<(), String> {
    let questions = ledger.question.iter();
    let mut cards = questions.flat_map(|question| question.leads.iter().chain(&question.pick));
    refuse_repeated("card", cards.find(|card| carried.cards.contains(card)))
}

fn refuse_repeated(kind: &str, repeated: Option<&String>) -> Result<(), String> {
    repeated.map_or(Ok(()), |id| {
        Err(format!("the save holds {kind} {id} more than once"))
    })
}

fn refuse_missing(
    kind: &'static str,
    missing: Option<impl fmt::Display>,
) -> Result<(), UnknownName> {
    missing.map_or(Ok(()), |name| {
        Err(UnknownName::NotInTheGame {
            kind,
            name: name.to_string(),
        })
    })
}

/// The player counts Benches and Plots from 1.
fn shown_number(index: u8) -> u16 {
    u16::from(index) + 1
}

/// Every id and index in `ledger`.
fn names_in(ledger: &Ledger) -> Names<'_> {
    let mut names = Names::default();
    for discovery in ledger.discoveries.keys() {
        names.discovery(discovery);
    }
    for project in ledger.projects.values() {
        names.job(&project.job);
        project.bench.into_iter().for_each(|id| names.bench(id));
    }
    if let Some(covenant) = &ledger.covenant {
        names.discovery(&covenant.discovery);
        names.use_id(&covenant.use_id);
    }
    for quiet in &ledger.quiet_says {
        names.discovery(&quiet.discovery);
        names.use_id(&quiet.use_id);
    }
    for tender in tenders(ledger) {
        names.use_in(&tender.discovery, tender.area);
    }
    for use_id in &ledger.readied {
        names.use_id(use_id);
    }
    for built in &ledger.built {
        names.use_id(&built.use_id);
    }
    for (event, choice) in &ledger.events_done {
        names.choice(event, choice);
    }
    for effect in &ledger.pending {
        match effect {
            Pending::Measure { cause, .. } => names.cause(cause),
            Pending::Income { id, .. } => names.event(id),
        }
    }
    for line in &ledger.causes {
        names.cause(&line.cause);
    }
    for prompt in &ledger.prompts {
        match prompt {
            Prompt::QuietSay { discovery } => names.discovery(discovery),
            Prompt::Event { id } => names.event(id),
            // `trials_held` has the Trials, and the other cards name nothing.
            _ => {}
        }
    }
    for discovery in trials_held(ledger) {
        names.trial(discovery);
    }
    for mark in &ledger.marks {
        names.mark(mark);
    }
    if let Some(question) = &ledger.question {
        names.question_tags.push(&question.tag);
    }
    for bench in &ledger.benches {
        names.bench(bench.id);
    }
    for shelf in &ledger.shelves {
        names.plot(shelf.plot);
    }
    names
}

/// The Tenders filed, weighed and cut in the Tally Wall.
fn tenders(ledger: &Ledger) -> impl Iterator<Item = &Tender> {
    let weighed = ledger.weighing.iter().flat_map(|w| &w.tenders);
    let in_the_tally = ledger.tally_line.iter().flat_map(|line| &line.tenders);
    ledger.tenders.iter().chain(weighed).chain(in_the_tally)
}

fn open_cards(ledger: &Ledger) -> impl Iterator<Item = &String> {
    ledger.prompts.iter().filter_map(|prompt| match prompt {
        Prompt::Event { id } => Some(id),
        _ => None,
    })
}

fn answered_events(ledger: &Ledger) -> impl Iterator<Item = &String> {
    ledger.events_done.iter().map(|(event, _)| event)
}

fn has_choice(data: &HomeData, event: &str, choice: &str) -> bool {
    events::event(data, event).is_some_and(|event| event.choices.iter().any(|c| c.id == choice))
}

/// Whether another dawn can come: from "Close the Month" on, the clock stands for good.
fn clock_runs_on(ledger: &Ledger) -> bool {
    !ledger.closed && !ledger.prompts.contains(&Prompt::Close)
}

/// The Month can be played on to its close. `ledger.day` is the last day begun, so the next dawn
/// is the day after it.
fn check_course(ledger: &Ledger, data: &HomeData) -> Result<(), String> {
    check_research(ledger, data)?;
    check_the_weighing_is_to_come(ledger, data)
}

fn check_the_close_is_to_come(ledger: &Ledger, data: &HomeData) -> Result<(), String> {
    let month_days = data.clock.month_days;
    if ledger.day > month_days {
        return Err(format!(
            "the save is on day {}, and this game's Month ends on day {month_days}",
            ledger.day
        ));
    }
    Ok(())
}

/// The rules put each effect of an event after the event's own day. On another day an answer
/// could wait for a dawn already past, and a card moved to a later day would open twice.
fn check_open_cards_are_todays(ledger: &Ledger, schedule: &Schedule) -> Result<(), String> {
    let today = ledger.day;
    for id in open_cards(ledger) {
        let held = match schedule.day_of(id) {
            Some(day) if day == today => continue,
            Some(day) => format!("holds it on day {day}"),
            None => "does not hold it this Month".to_owned(),
        };
        return Err(format!(
            "the save has event {id} open on day {today}, and this game {held}"
        ));
    }
    Ok(())
}

fn check_no_event_comes_again(ledger: &Ledger, schedule: &Schedule) -> Result<(), String> {
    let mut answered = answered_events(ledger).filter_map(|id| Some((id, schedule.day_of(id)?)));
    match answered.find(|(_, day)| *day > ledger.day) {
        Some((id, day)) => Err(format!(
            "the save has answered event {id}, and this game holds it again on day {day}"
        )),
        None => Ok(()),
    }
}

/// Only the proof of a research topic leads to a Say; work on another discovery is lost.
fn check_research(ledger: &Ledger, data: &HomeData) -> Result<(), String> {
    let mut discoveries = ledger.discoveries.iter();
    let is_no_topic = |id: &str| data.jobs.research.topic(id).is_none();
    match discoveries.find(|(id, state)| is_worked_on(**state) && is_no_topic(id)) {
        Some((id, _)) => Err(format!(
            "the save has worked on discovery {id}, which this game's Month does not research"
        )),
        None => Ok(()),
    }
}

fn is_worked_on(state: DiscoveryState) -> bool {
    state == DiscoveryState::Running || state.is_proved_before_free()
}

/// The save's Weighing keeps its own day, but the Say comes only on the day after the rules' one,
/// and the rival answers a Tender only up to that day.
fn check_the_weighing_is_to_come(ledger: &Ledger, data: &HomeData) -> Result<(), String> {
    if ledger.covenant.is_some() {
        return Ok(());
    }
    let weighing_day = data.tender.weighing_day;
    match &ledger.weighing {
        Some(weighing) if weighing.day != weighing_day => Err(format!(
            "the save has its Weighing on day {}, and this game has it on day {weighing_day}",
            weighing.day
        )),
        None if has_a_tender_to_weigh(ledger) && ledger.day >= weighing_day => Err(format!(
            "the save has a Tender unanswered on day {}, too late for this game's Weighing on day {weighing_day}",
            ledger.day
        )),
        _ => Ok(()),
    }
}

fn has_a_tender_to_weigh(ledger: &Ledger) -> bool {
    !ledger.tenders.is_empty() || ledger.prompts.contains(&Prompt::Tender)
}

#[cfg(test)]
mod tests {
    use super::{check_events_are_of_the_month, check_state};
    use crate::{
        command::Prompt,
        data::HomeData,
        ids::{BenchId, PlotId, ProjectId},
        ledger::{BuiltUse, Ledger, QuietSay, Shelf, TrialManner},
        measures::BuildFrom,
        save::SaveFile,
        sim::{HomeSetupError, HomeSim},
        testkit,
        time::{Day, HomeTick, TICKS_PER_DAY, dawn_of},
        trace::{HomeLog, pack_for_log, replay_steps},
    };
    use af_cards::{testkit::test_pack, use_row::Area};
    use std::{
        fs,
        path::{Path, PathBuf},
    };

    fn load(save: SaveFile) -> Result<HomeSim, HomeSetupError> {
        HomeSim::from_save(HomeData::builtin().unwrap(), save, None)
    }

    fn refusal(save: SaveFile) -> String {
        load(save).err().expect("the save is refused").message
    }

    fn save_at(day: Day, tick: HomeTick) -> SaveFile {
        let mut save = testkit::home().save();
        save.state.ledger.day = day;
        save.state.tick = tick;
        save
    }

    #[test]
    fn a_save_loads_up_to_the_dawn_after_its_day() {
        assert_eq!(load(save_at(1, dawn_of(2))).unwrap().day(), 2);
    }

    #[test]
    fn a_save_whose_tick_lies_beyond_its_day_is_refused() {
        for tick in [dawn_of(2) + 1, HomeTick::MAX] {
            let refused = format!("the save is at tick {tick}, beyond its day 1");
            let mut save = save_at(1, tick);
            assert_eq!(refusal(save.clone()), refused);
            save.data_hash ^= 1;
            assert_eq!(refusal(save), refused, "under earlier rules");
        }
    }

    #[test]
    fn a_save_on_a_day_beyond_the_month_is_refused() {
        assert_eq!(
            refusal(save_at(46, dawn_of(46))),
            "the save is on day 46, and this game's Month ends on day 45"
        );
    }

    #[test]
    fn a_closed_save_on_a_day_with_no_next_dawn_is_refused() {
        let mut save = save_at(Day::MAX, dawn_of(Day::MAX) + TICKS_PER_DAY);
        save.state.ledger.closed = true;
        assert!(refusal(save).ends_with("beyond its day 65535"));
    }

    #[test]
    fn a_save_naming_what_does_not_exist_is_refused_under_any_rules() {
        type Damage = fn(&mut Ledger);
        let damages: [(Damage, &str); 7] = [
            (
                |ledger| ledger.benches[1].project = Some(ProjectId(99)),
                "the save has Bench 2 at work on project 99, which it does not hold",
            ),
            (
                |ledger| ledger.benches[0].id = BenchId(7),
                "the save holds Bench 8, which this game does not have",
            ),
            (
                |ledger| {
                    ledger.shelves.push(Shelf {
                        plot: PlotId(7),
                        placed_day: 1,
                        built: false,
                    });
                },
                "the save holds Plot 8, which this game does not have",
            ),
            (
                |ledger| {
                    ledger.prompts.push(Prompt::QuietSay {
                        discovery: "PLA-9z".into(),
                    });
                },
                "the save holds discovery PLA-9z, which this game does not have",
            ),
            (
                |ledger| {
                    ledger.quiet_says.push(QuietSay {
                        discovery: "PLA-2d".into(),
                        area: Area::War,
                        use_id: "PLA-2d.Horizon".into(),
                        day: 1,
                        bid: None,
                    });
                },
                "the save holds use PLA-2d.Horizon, which this game does not have",
            ),
            (
                |ledger| {
                    ledger.prompts.push(Prompt::Trial {
                        discovery: "PLA-9z".into(),
                    });
                },
                "the save holds discovery PLA-9z, which this game does not have",
            ),
            (
                |ledger| {
                    ledger
                        .trial_manners
                        .insert("PLA-9z".into(), TrialManner::Open);
                },
                "the save holds discovery PLA-9z, which this game does not have",
            ),
        ];
        for (damage, refused) in damages {
            let mut save = testkit::home().save();
            damage(&mut save.state.ledger);
            assert_eq!(refusal(save.clone()), refused);
            save.data_hash ^= 1;
            assert_eq!(refusal(save), refused, "under earlier rules");
        }
    }

    fn ask_the_trial_of(ledger: &mut Ledger, discovery: &str) {
        let discovery = discovery.to_owned();
        ledger.prompts.push(Prompt::Trial { discovery });
    }

    fn answer_the_trial_of(ledger: &mut Ledger, discovery: &str) {
        let manners = &mut ledger.trial_manners;
        manners.insert(discovery.to_owned(), TrialManner::Open);
    }

    #[test]
    fn a_trial_of_a_discovery_that_is_no_research_topic_is_refused() {
        for hold in [ask_the_trial_of, answer_the_trial_of] {
            let mut save = testkit::home().save();
            hold(&mut save.state.ledger, "PLA-2b");
            let refused = "the save holds a Trial of discovery PLA-2b, which this game's Month does not research";
            assert_eq!(refusal(save.clone()), refused);
            save.data_hash ^= 1;
            assert_eq!(refusal(save), refused, "under earlier rules");
        }
    }

    #[test]
    fn a_trial_held_twice_is_refused() {
        for again in [ask_the_trial_of, answer_the_trial_of] {
            let mut save = testkit::home().save();
            ask_the_trial_of(&mut save.state.ledger, "PLA-2c");
            again(&mut save.state.ledger, "PLA-2c");
            assert_eq!(
                refusal(save),
                "the save holds the Trial of discovery PLA-2c more than once"
            );
        }
    }

    #[test]
    fn a_topics_trial_loads_asked_or_answered_and_so_do_two_topics_at_once() {
        for hold in [ask_the_trial_of, answer_the_trial_of] {
            let mut save = testkit::home().save();
            hold(&mut save.state.ledger, "PLA-2c");
            ask_the_trial_of(&mut save.state.ledger, "PLA-2d");
            let kept = save.state.ledger.clone();
            assert_eq!(load(save).unwrap().ledger(), &kept);
        }
    }

    #[test]
    fn a_use_built_twice_is_refused_in_a_running_and_in_a_closed_month() {
        for closed in [false, true] {
            let mut save = testkit::home().save();
            save.state.ledger.closed = closed;
            for (from, day) in [(BuildFrom::Say, 16), (BuildFrom::Button, 46)] {
                save.state.ledger.built.push(BuiltUse {
                    use_id: "PLA-2c.People".into(),
                    from,
                    day,
                });
            }
            assert_eq!(
                refusal(save),
                "the save holds use PLA-2c.People more than once"
            );
        }
    }

    fn golden_logs() -> Vec<PathBuf> {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let files = fs::read_dir(fixtures).unwrap();
        files
            .map(|file| file.unwrap().path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "log"))
            .collect()
    }

    /// The golden Months name all there is to name: they take every choice of their events, file each
    /// area, build and ready uses, place shelves and ask a question.
    #[test]
    fn no_state_of_a_golden_month_is_refused() {
        let logs = golden_logs();
        assert!(!logs.is_empty());
        for path in logs {
            let log = HomeLog::from_text(&fs::read_to_string(&path).unwrap()).unwrap();
            let pack = pack_for_log(&log, Some(test_pack())).unwrap();
            let mut sim = testkit::home_with(HomeData::builtin().unwrap(), log.setup.clone(), pack);
            replay_steps(&mut sim, &log, dawn_of(47), |tick, sim| {
                // What a silent step writes still stands at the next one that tells of something.
                if !sim.events().is_empty() {
                    let checked = check_state(&testkit::state_of(sim), sim.data())
                        .and_then(|()| check_events_are_of_the_month(sim.ledger(), sim.schedule()));
                    assert_eq!(checked, Ok(()), "{} at tick {tick}", path.display());
                }
            });
        }
    }
}
