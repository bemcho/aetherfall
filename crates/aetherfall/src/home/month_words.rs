//! The words of the window "The Month": what the day book wrote, a row for each day or run of quiet
//! days, and what a day of the calendar says when it is pointed at. Nothing here reckons.

use af_home::{
    calendar::{CalendarDay, DayTime, ListEntry, day_list, is_ahead_today},
    day_book::{AetherSource, ChoiceTarget, EventIncome, Fact, Line, Page},
    docket::PegMark,
    ids::{BenchId, PlotId},
    ledger::{Job, TrialManner},
    measures::Cause,
    sim::HomeSim,
    time::Day,
};
use af_sim::{fixed::Aether60, ids::Faction};

use super::{
    hud_format::{signed, whole_aether},
    hud_model::job_name,
    text::{
        HomeText, area_name, bench_title, cause_words, choice_words, discovery_name,
        event_cause_words, event_title, event_words, faction_name, measure_word, play_name,
        result_name_text, unpicked_label, use_object_name,
    },
};

/// One row of the list: a day, or quiet days in a row.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct DayRow {
    pub(super) first: Day,
    pub(super) last: Day,
    pub(super) told: String,
    /// The sum, and its parts where it has several: "-25 Aether  (income 15, courier -40)".
    pub(super) aether: String,
    pub(super) changes: Vec<Change>,
}

impl DayRow {
    /// "24", or "25 to 26".
    pub(super) fn days(&self, t: &HomeText) -> String {
        if self.first == self.last {
            return self.first.to_string();
        }
        t.line("month.days")
            .replace("{first}", &self.first.to_string())
            .replace("{last}", &self.last.to_string())
    }
}

/// A measure or a Trust that moved: "Hearth +2".
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct Change {
    pub(super) words: String,
    pub(super) is_gain: bool,
}

impl Change {
    fn of(name: &str, delta: i32) -> Self {
        Self {
            words: format!("{name} {}", signed(delta.into())),
            is_gain: delta > 0,
        }
    }
}

/// Today as [`words_of_day`] names it. A Month at its close stands at the dawn after its last day.
pub(super) fn date_words(sim: &HomeSim, t: &HomeText) -> String {
    words_of_day(sim.day().min(sim.data().clock.month_days), sim, t)
}

/// "Day 27 of 45", by the days of the played Month, as the Docket and the list count them. Only the
/// clock and the Tally lines have the city's own date, whose months are shorter.
pub(super) fn words_of_day(day: Day, sim: &HomeSim, t: &HomeText) -> String {
    t.line("month.date")
        .replace("{d}", &day.to_string())
        .replace("{days}", &sim.data().clock.month_days.to_string())
}

/// The sentence at the foot of a list that holds no more than today, or that begins late: the save
/// is older than the day book.
pub(super) fn beginning_words(sim: &HomeSim, t: &HomeText) -> Option<String> {
    let first_day = sim.day_book().from_day().unwrap_or(sim.day());
    if first_day > 1 {
        let words = t.line("month.written_from");
        return Some(words.replace("{d}", &first_day.to_string()));
    }
    (sim.day() == 1).then(|| t.line("month.just_begun").to_owned())
}

/// The rows of the list, newest first.
pub(super) fn day_rows(sim: &HomeSim, t: &HomeText) -> Vec<DayRow> {
    let words = Words { sim, t };
    day_list(sim.day_book(), sim.ledger(), sim.data())
        .iter()
        .map(|entry| words.row(entry))
        .collect()
}

/// What `day` says when it is pointed at or chosen: "Day 33. Bench 2: job done."
pub(super) fn day_words(day: &CalendarDay, sim: &HomeSim, t: &HomeText) -> String {
    Words { sim, t }.about(day)
}

struct Words<'a> {
    sim: &'a HomeSim,
    t: &'a HomeText,
}

impl Words<'_> {
    fn row(&self, entry: &ListEntry) -> DayRow {
        match *entry {
            ListEntry::Quiet {
                first,
                last,
                aether,
            } => DayRow {
                first,
                last,
                told: self.quiet_words(first, last),
                aether: self.aether_words(aether),
                changes: vec![],
            },
            ListEntry::Day(page) => DayRow {
                first: page.day,
                last: page.day,
                told: self.told(page),
                aether: self.sum_and_parts(page),
                changes: self.changes(page),
            },
        }
    }

    fn quiet_words(&self, first: Day, last: Day) -> String {
        let key = if first == last {
            "month.quiet_day"
        } else {
            "month.quiet_days"
        };
        self.t.line(key).to_owned()
    }

    /// The day's sentences, or that it was quiet. Two facts of one event can say the same.
    fn told(&self, page: &Page) -> String {
        let mut sentences: Vec<String> = vec![];
        for sentence in page.lines.iter().flat_map(|line| self.told_by(line, page)) {
            if !sentences.contains(&sentence) {
                sentences.push(sentence);
            }
        }
        if sentences.is_empty() {
            return self.words_of_a_day_without_a_sentence(page);
        }
        sentences.join(" ")
    }

    fn words_of_a_day_without_a_sentence(&self, page: &Page) -> String {
        let is_over = page.day < self.sim.day();
        let key = if is_over {
            "month.quiet_day"
        } else {
            "month.quiet_so_far"
        };
        self.t.line(key).to_owned()
    }

    /// What the line tells beside its Aether. A line whose Aether or change says it all tells
    /// nothing here.
    fn told_by(&self, line: &Line, page: &Page) -> Vec<String> {
        let t = self.t;
        let sentence = match &line.fact {
            Fact::Income { by_events } => return self.incomes_by_events(by_events),
            Fact::EventIncomeEnded { id } => {
                as_a_sentence(&event_cause_words(id, t.line("events.over"), t))
            }
            Fact::WorkBegun { bench, job } => self.of_work("month.work_begun", *bench, job),
            Fact::WorkResumed { bench, job } => self.of_work("month.work_resumed", *bench, job),
            Fact::WorkStopped { bench, job } => self.of_work("month.work_stopped", *bench, job),
            Fact::WorkDone { bench, job } => self.of_work("month.work_done", *bench, job),
            Fact::BenchAway { bench, back_on } => self
                .of_bench("month.bench_away", *bench)
                .replace("{d}", &back_on.to_string()),
            Fact::BenchBack { bench } => self.of_bench("month.bench_back", *bench),
            Fact::TrialHeld { job } => t
                .line("month.trial_held")
                .replace("{job}", &job_name(job, self.sim.data(), t)),
            Fact::TrialChosen {
                discovery,
                manner,
                by_default,
            } => self.of_topic(trial_key(*manner, *by_default), discovery),
            Fact::LeadsDrawn { leads } => {
                let names: Vec<&str> = leads.iter().map(|lead| self.card_name(lead)).collect();
                t.line("month.leads_drawn")
                    .replace("{names}", &names.join(", "))
            }
            Fact::LeadPicked { card, by_default } => t
                .line(lead_key(*by_default))
                .replace("{name}", self.card_name(card)),
            Fact::ShelfPlaced { plot } => self.of_plot("month.shelf_placed", *plot),
            Fact::ShelfBuilt { plot } => self.of_plot("month.shelf_built", *plot),
            Fact::TenderFiled {
                faction,
                area,
                by_keepers,
            } => t
                .line(tender_key(*by_keepers))
                .replace("{faction}", faction_name(*faction, t))
                .replace("{area}", area_name(*area, t)),
            Fact::WentToWeighing => t.line("month.went_to_weighing").to_owned(),
            Fact::Weighed { result } => t
                .line("month.weighed")
                .replace("{result}", result_name_text(*result)),
            Fact::SayRead { holder, area } => t
                .line(say_key(*holder))
                .replace("{discovery}", self.weighed_discovery())
                .replace("{area}", area_name(*area, t)),
            Fact::QuietSayNamed { discovery, area } => t
                .line("month.quiet_say")
                .replace("{area}", area_name(*area, t))
                .replace("{discovery}", discovery_name(discovery, self.sim.data())),
            Fact::UseBuilt { use_id, .. } => t
                .line("month.use_built")
                .replace("{use}", use_object_name(use_id, self.sim.data())),
            Fact::MarkSet { mark } => t.line("month.mark_set").replace("{mark}", mark),
            Fact::LampOut => t.line("month.lamp_out").to_owned(),
            Fact::EchoFired => as_a_sentence(t.line("cause.echo")),
            Fact::EventOpened { id } => as_a_sentence(event_title(id, t)),
            Fact::EventAnswered { id, choice, target } => {
                self.answer_words(id, choice, target.as_ref(), page)
            }
            Fact::MeasureMoved { cause, .. } => return self.moved_by_an_event(cause, page),
            Fact::MonthClosed => t.line("month.closed").to_owned(),
            Fact::JobPaid { .. } | Fact::AetherBanked { .. } | Fact::TrustMoved { .. } => {
                return vec![];
            }
        };
        vec![sentence]
    }

    fn incomes_by_events(&self, incomes: &[EventIncome]) -> Vec<String> {
        let words = |income: &EventIncome| {
            self.t
                .line("month.income_by_event")
                .replace("{event}", event_title(&income.id, self.t))
                .replace("{aether}", &signed(whole_aether(income.aether)))
        };
        incomes.iter().map(words).collect()
    }

    /// An event moves a measure days after its answer. On the day of the answer, that says it.
    fn moved_by_an_event(&self, cause: &Cause, page: &Page) -> Vec<String> {
        let is_told_already = match cause {
            Cause::Event { id, .. } => answers(page, id),
            Cause::EventEnded { .. } => false,
            Cause::Shelf { .. } | Cause::Use { .. } | Cause::Echo | Cause::Trust { .. } => true,
        };
        if is_told_already {
            return vec![];
        }
        vec![as_a_sentence(&cause_words(cause, self.t, self.sim.data()))]
    }

    /// "You chose: Send the courier to the Bower.", after the event's name where the page lacks it.
    fn answer_words(
        &self,
        event: &str,
        choice: &str,
        target: Option<&ChoiceTarget>,
        page: &Page,
    ) -> String {
        let chosen = self
            .t
            .line("month.event_answered")
            .replace("{choice}", &self.chosen_label(event, choice, target));
        if opens(page, event) {
            return chosen;
        }
        format!("{} {chosen}", as_a_sentence(event_title(event, self.t)))
    }

    /// The choice as its button named it. A job is offered only while one runs: with none, the
    /// button had words of its own.
    fn chosen_label(&self, event: &str, choice: &str, target: Option<&ChoiceTarget>) -> String {
        let t = self.t;
        let label = choice_words(event, choice, t);
        match target {
            Some(ChoiceTarget::Bench(bench)) => label.replace("{bench}", &bench_title(*bench, t)),
            Some(ChoiceTarget::Job(job)) => label
                .replace("{job}", &job_name(job, self.sim.data(), t))
                .replace("{bench}", t.line("month.its_bench")),
            None if label.contains("{job}") => t.line("events.file").to_owned(),
            None => unpicked_label(event, choice, t),
        }
    }

    fn of_work(&self, key: &str, bench: BenchId, job: &Job) -> String {
        self.of_bench(key, bench)
            .replace("{job}", &self.job_words(job))
    }

    fn of_bench(&self, key: &str, bench: BenchId) -> String {
        self.t
            .line(key)
            .replace("{bench}", &bench_title(bench, self.t))
    }

    fn of_topic(&self, key: &str, discovery: &str) -> String {
        let topic = discovery_name(discovery, self.sim.data());
        self.t.line(key).replace("{topic}", topic)
    }

    fn of_plot(&self, key: &str, plot: PlotId) -> String {
        self.t.line(key).replace("{plot}", plot_name(plot, self.t))
    }

    /// The job as a Bench does it: "Long Count", "readying Fallow Trim".
    fn job_words(&self, job: &Job) -> String {
        match job {
            Job::Research { .. } | Job::MendingNets => job_name(job, self.sim.data(), self.t),
            Job::ReadyUse { use_id } => self
                .t
                .line("month.job.ready_use")
                .replace("{use}", use_object_name(use_id, self.sim.data())),
            Job::AskQuestion => self.t.line("month.job.ask_question").to_owned(),
        }
    }

    fn card_name<'a>(&'a self, card: &'a str) -> &'a str {
        play_name(card, self.sim.pack())
    }

    /// The Say reads the one Weighing of the Month, and makes a covenant of its discovery.
    fn weighed_discovery(&self) -> &str {
        let covenant = self.sim.ledger().covenant.as_ref();
        covenant.map_or("", |covenant| {
            discovery_name(&covenant.discovery, self.sim.data())
        })
    }

    /// The day's income stands first among the parts, whenever it was banked.
    fn sum_and_parts(&self, page: &Page) -> String {
        let sum = self.aether_words(page.aether());
        let is_income = |line: &&Line| matches!(line.fact, Fact::Income { .. });
        let (income, others): (Vec<&Line>, Vec<&Line>) = page.parts().partition(is_income);
        let parts: Vec<String> = income
            .iter()
            .chain(&others)
            .map(|line| self.part(line))
            .collect();
        if parts.len() < 2 {
            return sum;
        }
        let parts = self
            .t
            .line("month.parts")
            .replace("{parts}", &parts.join(", "));
        format!("{sum}  {parts}")
    }

    fn aether_words(&self, aether: Aether60) -> String {
        self.t
            .line("month.aether")
            .replace("{n}", &signed(whole_aether(aether)))
    }

    fn part(&self, line: &Line) -> String {
        format!("{} {}", self.source(&line.fact), whole_aether(line.aether))
    }

    /// The short name of what cost or brought Aether.
    fn source(&self, fact: &Fact) -> String {
        let t = self.t;
        let data = self.sim.data();
        match fact {
            Fact::Income { .. } => t.line("month.part.income").to_owned(),
            Fact::JobPaid { job } | Fact::WorkDone { job, .. } => match job {
                Job::Research { .. } => job_name(job, data, t),
                Job::MendingNets => t.line("month.part.nets").to_owned(),
                Job::ReadyUse { use_id } => use_object_name(use_id, data).to_owned(),
                Job::AskQuestion => t.line("month.part.question").to_owned(),
            },
            Fact::BenchBack { bench } => self.of_bench("month.part.trip", *bench),
            Fact::ShelfPlaced { .. } => t.line("month.part.shelf").to_owned(),
            Fact::UseBuilt { use_id, .. } => use_object_name(use_id, data).to_owned(),
            Fact::EventAnswered { id, .. } => t
                .optional_line(&format!("month.part.event.{id}"))
                .unwrap_or_else(|| event_title(id, t))
                .to_owned(),
            Fact::AetherBanked { from } => t
                .line(match from {
                    AetherSource::Weighing => "month.part.weighing",
                    AetherSource::QuietSay => "month.part.quiet_say",
                })
                .to_owned(),
            // The book never writes Aether beside these, but a save's could.
            Fact::EventIncomeEnded { .. }
            | Fact::WorkBegun { .. }
            | Fact::WorkResumed { .. }
            | Fact::WorkStopped { .. }
            | Fact::BenchAway { .. }
            | Fact::TrialHeld { .. }
            | Fact::TrialChosen { .. }
            | Fact::LeadsDrawn { .. }
            | Fact::LeadPicked { .. }
            | Fact::ShelfBuilt { .. }
            | Fact::TenderFiled { .. }
            | Fact::WentToWeighing
            | Fact::Weighed { .. }
            | Fact::SayRead { .. }
            | Fact::QuietSayNamed { .. }
            | Fact::MarkSet { .. }
            | Fact::LampOut
            | Fact::EchoFired
            | Fact::EventOpened { .. }
            | Fact::MeasureMoved { .. }
            | Fact::TrustMoved { .. }
            | Fact::MonthClosed => t.line("month.part.other").to_owned(),
        }
    }

    fn changes(&self, page: &Page) -> Vec<Change> {
        let change = |line: &Line| match &line.fact {
            Fact::MeasureMoved { measure, delta, .. } => {
                Some(Change::of(measure_word(*measure, self.t), *delta))
            }
            Fact::TrustMoved { faction, delta } => {
                let name = self
                    .t
                    .line("month.trust")
                    .replace("{faction}", faction_name(*faction, self.t));
                Some(Change::of(&name, *delta))
            }
            Fact::Income { .. }
            | Fact::EventIncomeEnded { .. }
            | Fact::JobPaid { .. }
            | Fact::WorkBegun { .. }
            | Fact::WorkResumed { .. }
            | Fact::WorkStopped { .. }
            | Fact::WorkDone { .. }
            | Fact::BenchAway { .. }
            | Fact::BenchBack { .. }
            | Fact::TrialHeld { .. }
            | Fact::TrialChosen { .. }
            | Fact::LeadsDrawn { .. }
            | Fact::LeadPicked { .. }
            | Fact::ShelfPlaced { .. }
            | Fact::ShelfBuilt { .. }
            | Fact::TenderFiled { .. }
            | Fact::WentToWeighing
            | Fact::Weighed { .. }
            | Fact::SayRead { .. }
            | Fact::QuietSayNamed { .. }
            | Fact::UseBuilt { .. }
            | Fact::MarkSet { .. }
            | Fact::AetherBanked { .. }
            | Fact::LampOut
            | Fact::EchoFired
            | Fact::EventOpened { .. }
            | Fact::EventAnswered { .. }
            | Fact::MonthClosed => None,
        };
        page.lines.iter().filter_map(change).collect()
    }

    fn about(&self, day: &CalendarDay) -> String {
        let told = match day.time {
            DayTime::Past => self.told_on(day.day),
            DayTime::Today => self.told_and_to_come(day),
            DayTime::ToCome => self.to_come(day),
        };
        self.frame_of(day)
            .replace("{d}", &day.day.to_string())
            .replace("{told}", &told)
    }

    /// What stands round the day's sentences: which day it is, and its purse where the book has it.
    fn frame_of(&self, day: &CalendarDay) -> String {
        let Some(purse) = day.purse else {
            return self.t.line("month.at").to_owned();
        };
        let key = match day.time {
            DayTime::Past | DayTime::ToCome => "month.at_past",
            DayTime::Today => "month.at_today",
        };
        let purse = whole_aether(purse).to_string();
        self.t.line(key).replace("{n}", &purse)
    }

    fn told_on(&self, day: Day) -> String {
        match self.sim.day_book().page(day) {
            Some(page) => self.told(page),
            None => self.t.line("month.not_written").to_owned(),
        }
    }

    fn told_and_to_come(&self, today: &CalendarDay) -> String {
        let told = self.told_on(today.day);
        let tick = self.sim.tick();
        let ahead = today.pegs.iter().filter(|peg| is_ahead_today(peg, tick));
        let to_come = self.peg_words(ahead);
        if to_come.is_empty() {
            return told;
        }
        format!("{told} {to_come}")
    }

    fn to_come(&self, day: &CalendarDay) -> String {
        let closes = day.day == self.sim.data().clock.month_days;
        let words: Vec<String> = [
            (!day.pegs.is_empty()).then(|| self.peg_words(day.pegs.iter())),
            closes.then(|| self.t.line("month.closes").to_owned()),
        ]
        .into_iter()
        .flatten()
        .collect();
        if words.is_empty() {
            return self.t.line("month.nothing_planned").to_owned();
        }
        words.join(" ")
    }

    fn peg_words<'p>(&self, pegs: impl Iterator<Item = &'p PegMark>) -> String {
        let words: Vec<String> = pegs
            .filter_map(|&peg| event_words(peg, self.t, self.sim.data()))
            .map(|words| as_a_sentence(&words))
            .collect();
        words.join(" ")
    }
}

/// "Plot 1".
pub(super) fn plot_name(plot: PlotId, t: &HomeText) -> &str {
    t.line(&format!("places.plot_{}", plot.0 + 1))
}

fn as_a_sentence(words: &str) -> String {
    format!("{words}.")
}

fn trial_key(manner: TrialManner, by_default: bool) -> &'static str {
    match (manner, by_default) {
        (TrialManner::Open, _) => "month.trial_open",
        (TrialManner::Closed, false) => "month.trial_closed",
        (TrialManner::Closed, true) => "month.trial_unanswered",
    }
}

fn lead_key(by_default: bool) -> &'static str {
    if by_default {
        "month.lead_unanswered"
    } else {
        "month.lead_picked"
    }
}

fn tender_key(by_keepers: bool) -> &'static str {
    if by_keepers {
        "month.tender_by_keepers"
    } else {
        "month.tender_filed"
    }
}

fn say_key(holder: Option<Faction>) -> &'static str {
    match holder {
        Some(_) => "month.say",
        None => "month.say_unheld",
    }
}

fn answers(page: &Page, event: &str) -> bool {
    let mut facts = page.lines.iter().map(|line| &line.fact);
    facts.any(|fact| matches!(fact, Fact::EventAnswered { id, .. } if id == event))
}

fn opens(page: &Page, event: &str) -> bool {
    let mut facts = page.lines.iter().map(|line| &line.fact);
    facts.any(|fact| matches!(fact, Fact::EventOpened { id } if id == event))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::{
        cards::card_homes::quiet_say_sim, covenant_scene::say_homes::staged_save,
        table_fixture::after_a_close_weighing,
    };
    use af_cards::use_row::Area;
    use af_home::{
        calendar::calendar,
        command::HomeAction,
        events::EventEffect,
        testkit::{
            act_accepted, dismiss_start_card, home, month_after, open_event, play_a_month,
            run_quietly_to_tick, start_day1,
        },
        time::{dawn_of, dusk_of},
    };

    fn text() -> HomeText {
        HomeText::builtin().unwrap()
    }

    /// A Month played with every event answered at no cost, once `day` has begun.
    fn played_to(day: Day) -> HomeSim {
        let mut sim = home();
        start_day1(&mut sim);
        run_quietly_to_tick(&mut sim, dawn_of(day) + 1);
        sim
    }

    fn row_of(sim: &HomeSim, day: Day) -> DayRow {
        let rows = day_rows(sim, &text());
        rows.into_iter()
            .find(|row| (row.first..=row.last).contains(&day))
            .unwrap_or_else(|| panic!("no row holds day {day}"))
    }

    fn calendar_of(sim: &HomeSim) -> Vec<CalendarDay> {
        calendar(sim.day_book(), &sim.docket())
    }

    fn words_on(sim: &HomeSim, day: Day) -> String {
        let days = calendar_of(sim);
        let found = days.iter().find(|entry| entry.day == day);
        day_words(found.expect("the Month has the day"), sim, &text())
    }

    #[test]
    fn the_first_day_tells_the_work_that_began_and_its_price() {
        let sim = played_to(3);
        let row = row_of(&sim, 1);
        assert_eq!(row.days(&text()), "1");
        assert!(row.told.contains("Bench 1 began Long Count."), "{row:?}");
        assert!(row.told.contains("Bench 2 began Mending nets."), "{row:?}");
        assert!(
            row.aether.contains("(income 15, Long Count -200)"),
            "{row:?}"
        );
    }

    #[test]
    fn quiet_days_are_one_row_with_their_sum() {
        let sim = played_to(5);
        let row = row_of(&sim, 3);
        assert_eq!(row.days(&text()), "2 to 4");
        assert_eq!(row.told, "Quiet days.");
        assert_eq!(row.aether, "+45 Aether");
    }

    #[test]
    fn the_newest_day_stands_first() {
        let sim = played_to(12);
        let days: Vec<Day> = day_rows(&sim, &text())
            .iter()
            .map(|row| row.first)
            .collect();
        assert!(days.is_sorted_by(|newer, older| newer > older), "{days:?}");
    }

    #[test]
    fn an_answer_stands_after_its_event_with_its_price_as_a_part() {
        let mut sim = played_to(5);
        open_event(&mut sim, "fever-on-a-terrace");
        act_accepted(
            &mut sim,
            HomeAction::AnswerEvent {
                id: "fever-on-a-terrace".into(),
                choice: "courier".into(),
                bench: None,
                project: None,
            },
        );
        run_quietly_to_tick(&mut sim, dusk_of(5) + 1);
        let row = row_of(&sim, 5);
        assert!(
            row.told
                .ends_with("You chose: Send the courier to the Bower."),
            "{row:?}"
        );
        assert!(row.told.contains("Fever on a terrace."), "{row:?}");
        assert_eq!(row.aether, "-25 Aether  (income 15, courier -40)");
    }

    #[test]
    fn every_choice_that_costs_aether_has_a_short_name() {
        let sim = home();
        let t = text();
        for event in &sim.data().events {
            let pays = |effect: &EventEffect| matches!(effect, EventEffect::PayAether(_));
            let costs = event
                .choices
                .iter()
                .any(|choice| choice.effects.iter().any(pays));
            let key = format!("month.part.event.{}", event.id);
            assert_eq!(t.optional_line(&key).is_some(), costs, "{}", event.id);
        }
    }

    #[test]
    fn a_change_says_its_measure_and_whether_it_is_a_gain() {
        assert_eq!(
            [Change::of("Hearth", 2), Change::of("Guard", -1)],
            [
                Change {
                    words: "Hearth +2".into(),
                    is_gain: true
                },
                Change {
                    words: "Guard -1".into(),
                    is_gain: false
                }
            ]
        );
    }

    #[test]
    fn a_new_month_says_that_it_has_just_begun() {
        let words = beginning_words(&played_to(1), &text());
        assert_eq!(
            words.as_deref(),
            Some("The Month has just begun. Each day writes its line here.")
        );
        assert_eq!(beginning_words(&played_to(2), &text()), None);
    }

    #[test]
    fn a_save_older_than_the_day_book_says_from_which_day_it_is_written() {
        let sim = staged_save("board_day8");
        let words = beginning_words(&sim, &text());
        assert_eq!(words, Some(format!("Written from day {} on.", sim.day())));
        assert_eq!(words_on(&sim, 3), "Day 3. The day book was not kept yet.");
    }

    #[test]
    fn a_day_to_come_says_what_is_planned() {
        let sim = played_to(5);
        assert_eq!(words_on(&sim, 45), "Day 45. The Month closes.");
        assert_eq!(words_on(&sim, 44), "Day 44. Nothing planned yet.");
        let nets_done = calendar_of(&sim)
            .into_iter()
            .find(|day| day.time == DayTime::ToCome && !day.pegs.is_empty())
            .expect("the nets are at work");
        let words = words_on(&sim, nets_done.day);
        assert!(
            words.starts_with(&format!("Day {}. ", nets_done.day)),
            "{words}"
        );
    }

    #[test]
    fn what_has_come_true_today_is_told_once() {
        let mut named = quiet_say_sim();
        let area = Area::War;
        act_accepted(&mut named, HomeAction::NameQuietArea { area });
        let today = words_on(&named, named.day());
        assert!(today.contains("You named War for Storm Salt."), "{today}");
        assert!(!today.contains("Quiet Say"), "{today}");

        let lamp_out = after_a_close_weighing(31);
        let today = words_on(&lamp_out, 31);
        assert!(today.contains("The covenant lamp is out."), "{today}");
        assert!(!today.contains("Lamp out"), "{today}");
    }

    #[test]
    fn what_is_still_ahead_today_is_told_too() {
        let today = words_on(&played_to(10), 10);
        assert!(today.contains("Bench 1: job done."), "{today}");
    }

    #[test]
    fn the_say_names_every_area_in_good_english() {
        let t = text();
        for key in ["month.say", "month.say_unheld"] {
            for area in [Area::War, Area::Science, Area::People] {
                let words = t.line(key).replace("{area}", area_name(area, &t));
                assert!(!words.contains("to the"), "{words}");
            }
        }
    }

    #[test]
    fn a_past_day_says_its_purse_and_what_happened() {
        let sim = played_to(5);
        let purse = whole_aether(sim.day_book().page(3).unwrap().purse);
        assert_eq!(
            words_on(&sim, 3),
            format!("Day 3, Aether {purse}. Quiet day.")
        );
    }

    /// `sim`, not begun yet, once `day` has begun in a Month without research.
    fn idle_to(mut sim: HomeSim, day: Day) -> HomeSim {
        dismiss_start_card(&mut sim);
        run_quietly_to_tick(&mut sim, dawn_of(day) + 1);
        assert_eq!(sim.day(), day);
        sim
    }

    fn a_closed_month() -> HomeSim {
        let mut sim = home();
        play_a_month(&mut sim, "PLA-2c", Area::People);
        sim
    }

    /// The story's months have 30 days, so day 31 of the first Month and day 16 of the second are
    /// each the first of a story month.
    #[test]
    fn the_title_counts_the_days_of_the_played_month() {
        let closed = a_closed_month();
        for day in [1, 16, 31, 45] {
            for (name, begins) in [("first", home()), ("second", month_after(&closed))] {
                let words = date_words(&idle_to(begins, day), &text());
                assert_eq!(words, format!("Day {day} of 45"), "the {name} Month");
            }
        }
    }

    #[test]
    fn a_closed_month_stays_on_its_last_day() {
        assert_eq!(date_words(&a_closed_month(), &text()), "Day 45 of 45");
    }
}
