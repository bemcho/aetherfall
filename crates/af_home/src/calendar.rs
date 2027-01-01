//! The Month at a glance, for the window "The Month": a cell a day, the list under it and the range
//! of the purse curve. The past comes from the day book, what is to come from the Docket; nothing
//! here reckons a coming day itself.

use crate::{
    data::HomeData,
    day_book::{DayBook, Fact, Page, page_day},
    docket::{DocketDay, PegMark},
    ledger::{Job, Ledger},
    measures::{BuildFrom, Cause},
    time::{Day, HomeTick, tick_of_day},
};
use af_sim::fixed::{AETHER60_PER_AETHER, Aether60};
use std::{collections::BTreeSet, ops::RangeInclusive};

/// The curve's range begins and ends on a multiple of this many Aether.
const RANGE_STEP_AETHER: i64 = 50;

/// What a day's sign stands for. The order is the order they show in: where a day has several, its
/// sign is the first, the one that comes most seldom in a Month.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum DayKind {
    /// The Month closes.
    Close,
    /// The battle and every Say, with the Tenders before them, the lamp and the Echo after.
    Battle,
    Event,
    Bench,
    /// Aether paid for the city, or brought home by the nets.
    Aether,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DayTime {
    Past,
    Today,
    ToCome,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CalendarDay {
    pub day: Day,
    pub time: DayTime,
    /// At the day's end; `None` for a day that the book has no page of.
    pub purse: Option<Aether60>,
    pub kinds: BTreeSet<DayKind>,
    /// The Docket's pegs on today or a later day, those that stand on every day of a covenant left
    /// out.
    pub pegs: Vec<PegMark>,
}

impl CalendarDay {
    /// The one sign the day shows.
    pub fn sign(&self) -> Option<DayKind> {
        self.kinds.first().copied()
    }
}

/// A cell for each day of `docket`. A past day without a page stays empty: the book was not kept yet.
pub fn calendar(book: &DayBook, docket: &[DocketDay]) -> Vec<CalendarDay> {
    let mut days: Vec<_> = docket.iter().map(|entry| cell(book, entry)).collect();
    if let Some(last) = days.last_mut() {
        last.kinds.insert(DayKind::Close);
    }
    days
}

fn cell(book: &DayBook, entry: &DocketDay) -> CalendarDay {
    let page = book.page(entry.day);
    let time = time_of(entry);
    let pegs = match time {
        DayTime::Past => vec![],
        DayTime::Today | DayTime::ToCome => signed_pegs(entry).collect(),
    };
    let written = page.into_iter().flat_map(|page| &page.lines);
    let kinds = written
        .filter_map(|line| kind_of_fact(&line.fact))
        .chain(pegs.iter().filter_map(kind_of_peg))
        .collect();
    CalendarDay {
        day: entry.day,
        time,
        purse: page.map(|page| page.purse),
        kinds,
        pegs,
    }
}

fn time_of(entry: &DocketDay) -> DayTime {
    if entry.marks.contains(&PegMark::Today) {
        DayTime::Today
    } else if entry.marks.contains(&PegMark::Past) {
        DayTime::Past
    } else {
        DayTime::ToCome
    }
}

fn signed_pegs(entry: &DocketDay) -> impl Iterator<Item = PegMark> {
    let pegs = entry.marks.iter().copied();
    pegs.filter(|peg| kind_of_peg(peg).is_some())
}

fn kind_of_peg(peg: &PegMark) -> Option<DayKind> {
    match peg {
        PegMark::Weighing | PegMark::LampOut | PegMark::QuietSay => Some(DayKind::Battle),
        PegMark::JobDone { .. } | PegMark::Trial { .. } => Some(DayKind::Bench),
        PegMark::NetsPay { .. } | PegMark::ShelfReady { .. } => Some(DayKind::Aether),
        PegMark::Today | PegMark::Past | PegMark::Covenant => None,
    }
}

/// `None` for a fact that comes every day, or that follows from another one of the same day.
fn kind_of_fact(fact: &Fact) -> Option<DayKind> {
    match fact {
        Fact::MonthClosed => Some(DayKind::Close),
        Fact::TenderFiled { .. }
        | Fact::WentToWeighing
        | Fact::Weighed { .. }
        | Fact::SayRead { .. }
        | Fact::QuietSayNamed { .. }
        | Fact::UseBuilt {
            from: BuildFrom::Say,
            ..
        }
        | Fact::MarkSet { .. }
        | Fact::AetherBanked { .. }
        | Fact::LampOut
        | Fact::EchoFired => Some(DayKind::Battle),
        Fact::EventOpened { .. } | Fact::EventAnswered { .. } | Fact::EventIncomeEnded { .. } => {
            Some(DayKind::Event)
        }
        Fact::WorkDone {
            job: Job::MendingNets,
            ..
        }
        | Fact::ShelfPlaced { .. }
        | Fact::ShelfBuilt { .. }
        | Fact::UseBuilt {
            from: BuildFrom::Button,
            ..
        } => Some(DayKind::Aether),
        Fact::JobPaid { .. }
        | Fact::WorkBegun { .. }
        | Fact::WorkResumed { .. }
        | Fact::WorkStopped { .. }
        | Fact::WorkDone { .. }
        | Fact::BenchAway { .. }
        | Fact::BenchBack { .. }
        | Fact::TrialHeld { .. }
        | Fact::TrialChosen { .. }
        | Fact::LeadsDrawn { .. }
        | Fact::LeadPicked { .. } => Some(DayKind::Bench),
        Fact::MeasureMoved { cause, .. } => kind_of_cause(cause),
        Fact::Income { .. } | Fact::TrustMoved { .. } => None,
    }
}

/// An event moves a measure days after its card. Every other cause has a line of its own that day.
fn kind_of_cause(cause: &Cause) -> Option<DayKind> {
    match cause {
        Cause::Event { .. } | Cause::EventEnded { .. } => Some(DayKind::Event),
        Cause::Shelf { .. } | Cause::Use { .. } | Cause::Echo | Cause::Trust { .. } => None,
    }
}

/// The first day with a peg still ahead at `tick`, or else the Month's last. `None` on the last day
/// itself, once nothing on it is ahead.
pub fn next_marked_day(docket: &[DocketDay], tick: HomeTick) -> Option<Day> {
    let is_today = |entry: &DocketDay| time_of(entry) == DayTime::Today;
    let today = docket.iter().position(is_today)?;
    let mut todays = docket[today].marks.iter();
    if todays.any(|peg| is_ahead_today(peg, tick)) {
        return Some(docket[today].day);
    }
    let later = &docket[today + 1..];
    later
        .iter()
        .find(|entry| signed_pegs(entry).next().is_some())
        .or(later.last())
        .map(|entry| entry.day)
}

/// Whether `peg`, which stands on today, has not come true at `tick`. The step of the dawn tick
/// brings most of them, and they stay on the day after it.
pub fn is_ahead_today(peg: &PegMark, tick: HomeTick) -> bool {
    match peg {
        PegMark::JobDone { .. } | PegMark::NetsPay { .. } | PegMark::Weighing => true,
        PegMark::LampOut
        | PegMark::Trial { .. }
        | PegMark::ShelfReady { .. }
        | PegMark::QuietSay => tick_of_day(tick) == 0,
        PegMark::Today | PegMark::Past | PegMark::Covenant => false,
    }
}

/// One entry of the list under the calendar.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ListEntry<'a> {
    Day(&'a Page),
    /// Days in a row that brought their income and nothing else, and what they brought together.
    Quiet {
        first: Day,
        last: Day,
        aether: Aether60,
    },
}

/// Every page of `book`, newest first, its quiet days folded. The page that the Month at `ledger`
/// still writes is not over, so it is never folded.
pub fn day_list<'a>(book: &'a DayBook, ledger: &Ledger, data: &HomeData) -> Vec<ListEntry<'a>> {
    let unfinished = page_day(ledger, data);
    let mut entries = vec![];
    for page in book.pages().iter().rev() {
        let is_foldable =
            page.is_quiet() && page.day != unfinished && !book.may_lack_the_morning_of(page);
        if is_foldable {
            fold(&mut entries, page);
        } else {
            entries.push(ListEntry::Day(page));
        }
    }
    entries
}

/// Joins a quiet day to the quiet days after it, or begins a new entry with it.
fn fold(entries: &mut Vec<ListEntry>, page: &Page) {
    match entries.last_mut() {
        Some(ListEntry::Quiet { first, aether, .. }) if *first == page.day + 1 => {
            *first = page.day;
            *aether += page.aether();
        }
        _ => entries.push(ListEntry::Quiet {
            first: page.day,
            last: page.day,
            aether: page.aether(),
        }),
    }
}

/// The lowest and the highest whole Aether of the curve: every purse of `days` and `aim` lie within,
/// with room above.
pub fn purse_range(days: &[CalendarDay], aim: i64) -> RangeInclusive<i64> {
    let purses = days.iter().filter_map(|day| day.purse).map(whole_aether);
    let (lowest, highest) = purses.fold((aim, aim), |(lowest, highest), purse| {
        (lowest.min(purse), highest.max(purse))
    });
    step_below(lowest)..=step_below(highest) + RANGE_STEP_AETHER
}

fn whole_aether(purse: Aether60) -> i64 {
    purse.div_euclid(AETHER60_PER_AETHER)
}

fn step_below(aether: i64) -> i64 {
    aether.div_euclid(RANGE_STEP_AETHER) * RANGE_STEP_AETHER
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        command::HomeEvent,
        day_book::{Before, Moment},
        events::ScriptedEvent,
        ids::{BenchId, PlotId, ProjectId},
        sim::HomeSim,
        testkit::{Staged, home, staged},
        time::{dawn_of, dusk_of},
    };
    use af_sim::fixed::aether;

    const BENCH_1: BenchId = BenchId(0);

    fn dusk() -> HomeEvent {
        HomeEvent::Dusk { banked: aether(15) }
    }

    // Day 1 at work has the nets on Bench 2, begun first, and Long Count on Bench 1.
    fn nets_done() -> HomeEvent {
        HomeEvent::ProjectDone {
            project: ProjectId(1),
            job: Job::MendingNets,
        }
    }

    fn research_done() -> HomeEvent {
        HomeEvent::ProjectDone {
            project: ProjectId(2),
            job: Job::Research {
                discovery: "PLA-2c".into(),
            },
        }
    }

    fn event_opened() -> HomeEvent {
        HomeEvent::EventOpened { id: "fever".into() }
    }

    /// A book in which each of `days` raised its events at one step of the clock, the purse at 200.
    fn book_of(days: &[(Day, Vec<HomeEvent>)]) -> DayBook {
        let sim = staged(Staged::DayOneWork);
        let mut book = DayBook::default();
        for (day, events) in days {
            let after = Ledger {
                day: *day,
                ..sim.ledger().clone()
            };
            book.record(&Moment {
                before: Before::of(&after),
                command: None,
                events,
                after: &after,
                data: sim.data(),
            });
        }
        book
    }

    /// A Month of five days standing on day `today`, with `pegs` on their days.
    fn docket_of(today: Day, pegs: &[(Day, PegMark)]) -> Vec<DocketDay> {
        let marks_of = |day: Day| {
            let clock = match day.cmp(&today) {
                std::cmp::Ordering::Less => Some(PegMark::Past),
                std::cmp::Ordering::Equal => Some(PegMark::Today),
                std::cmp::Ordering::Greater => None,
            };
            let on_the_day = pegs.iter().filter(|(on, _)| *on == day);
            clock
                .into_iter()
                .chain(on_the_day.map(|(_, peg)| *peg))
                .collect()
        };
        (1..=5)
            .map(|day| DocketDay {
                day,
                marks: marks_of(day),
            })
            .collect()
    }

    fn signs(days: &[CalendarDay]) -> Vec<Option<DayKind>> {
        days.iter().map(CalendarDay::sign).collect()
    }

    #[test]
    fn the_past_comes_from_the_book_and_what_is_to_come_from_the_docket() {
        let book = book_of(&[
            (1, vec![event_opened(), dusk()]),
            (2, vec![dusk()]),
            (3, vec![nets_done()]),
        ]);
        let done = PegMark::JobDone { bench: BENCH_1 };
        let days = calendar(&book, &docket_of(3, &[(4, done)]));
        let times: Vec<_> = days.iter().map(|day| day.time).collect();
        use DayTime::{Past, ToCome, Today};
        assert_eq!(times, [Past, Past, Today, ToCome, ToCome]);
        assert_eq!(
            signs(&days),
            [
                Some(DayKind::Event),
                None,
                Some(DayKind::Aether),
                Some(DayKind::Bench),
                Some(DayKind::Close)
            ]
        );
        assert_eq!(days[3].pegs, [done]);
        assert!(days[..3].iter().all(|day| day.purse == Some(aether(200))));
        assert!(days[3..].iter().all(|day| day.purse.is_none()));
    }

    #[test]
    fn a_past_day_without_a_page_is_empty_whatever_the_docket_still_shows_on_it() {
        let book = book_of(&[(3, vec![])]);
        let days = calendar(&book, &docket_of(3, &[(2, PegMark::Weighing)]));
        assert_eq!((days[1].sign(), days[1].purse), (None, None));
        assert!(days[1].pegs.is_empty());
    }

    #[test]
    fn a_day_with_several_kinds_shows_the_close_then_battle_event_bench_and_aether() {
        let all = [
            (HomeEvent::MonthClosed, DayKind::Close),
            (HomeEvent::LampOut, DayKind::Battle),
            (event_opened(), DayKind::Event),
            (research_done(), DayKind::Bench),
            (nets_done(), DayKind::Aether),
        ];
        for first in 0..all.len() {
            let events = all[first..].iter().rev().map(|(event, _)| event.clone());
            let book = book_of(&[(1, events.collect())]);
            let days = calendar(&book, &docket_of(1, &[]));
            assert_eq!(days[0].sign(), Some(all[first].1));
            assert_eq!(days[0].kinds.len(), all.len() - first);
        }
    }

    #[test]
    fn a_burning_lamp_has_no_sign_and_the_day_it_goes_out_has_one() {
        let pegs = [
            (2, PegMark::Covenant),
            (3, PegMark::Covenant),
            (4, PegMark::LampOut),
        ];
        let days = calendar(&book_of(&[(1, vec![])]), &docket_of(1, &pegs));
        assert_eq!(signs(&days)[1..4], [None, None, Some(DayKind::Battle)]);
        assert!(days[1].pegs.is_empty());
    }

    #[test]
    fn a_measure_that_an_event_moves_later_gives_that_day_the_events_sign() {
        let mut sim = home();
        let feverish: &ScriptedEvent = &sim.data().events[1];
        let id = feverish.id.clone();
        let mut events = vec![];
        let data = sim.data().clone();
        crate::measures::change(
            sim.state_mut(),
            &data,
            &mut events,
            af_cards::use_row::Measure::Hearth,
            -1,
            Cause::EventEnded { id },
        );
        let days = calendar(&book_of(&[(1, events)]), &docket_of(1, &[]));
        assert_eq!(days[0].sign(), Some(DayKind::Event));
    }

    #[test]
    fn the_next_marked_day_is_the_first_with_a_peg_ahead_and_else_the_last() {
        let done = PegMark::JobDone { bench: BENCH_1 };
        let trial = PegMark::Trial { bench: BENCH_1 };
        let ready = PegMark::ShelfReady { plot: PlotId(0) };
        for (today, pegs, expected) in [
            (2, vec![(3, PegMark::Covenant), (4, trial)], Some(4)),
            (2, vec![(2, done), (4, trial)], Some(2)),
            // It has come true at this dawn.
            (2, vec![(2, ready)], Some(5)),
            (5, vec![], None),
        ] {
            let docket = docket_of(today, &pegs);
            let after_the_dawn = dawn_of(today) + 1;
            let marked = next_marked_day(&docket, after_the_dawn);
            assert_eq!(marked, expected, "{pegs:?}");
        }
    }

    #[test]
    fn a_peg_that_comes_at_dawn_is_ahead_until_the_dawn_has_been_stepped() {
        for peg in [
            PegMark::LampOut,
            PegMark::Trial { bench: BENCH_1 },
            PegMark::ShelfReady { plot: PlotId(0) },
            PegMark::QuietSay,
        ] {
            let docket = docket_of(2, &[(2, peg)]);
            assert_eq!(next_marked_day(&docket, dawn_of(2)), Some(2), "{peg:?}");
            assert_eq!(next_marked_day(&docket, dawn_of(2) + 1), Some(5));
            assert_eq!(next_marked_day(&docket, dusk_of(2)), Some(5));
        }
    }

    /// The list of `book` in a Month whose Ledger is on `day`.
    fn list_on(book: &DayBook, day: Day) -> Vec<ListEntry<'_>> {
        let sim = home();
        let ledger = Ledger {
            day,
            ..sim.ledger().clone()
        };
        day_list(book, &ledger, sim.data())
    }

    fn quiet(first: Day, last: Day, days: i64) -> ListEntry<'static> {
        ListEntry::Quiet {
            first,
            last,
            aether: aether(15) * days,
        }
    }

    #[test]
    fn quiet_days_in_a_row_are_one_entry_with_their_sum_newest_first() {
        let book = book_of(&[
            (1, vec![dusk()]),
            (2, vec![dusk()]),
            (3, vec![event_opened(), dusk()]),
            (4, vec![dusk()]),
            (5, vec![dusk()]),
        ]);
        let told = ListEntry::Day(book.page(3).unwrap());
        assert_eq!(list_on(&book, 6), [quiet(4, 5, 2), told, quiet(1, 2, 2)]);
    }

    #[test]
    fn today_is_never_folded() {
        let book = book_of(&[(1, vec![dusk()]), (2, vec![dusk()])]);
        let today = ListEntry::Day(book.page(2).unwrap());
        assert_eq!(list_on(&book, 2), [today, quiet(1, 1, 1)]);
    }

    #[test]
    fn the_last_day_is_not_folded_while_the_month_waits_at_its_close() {
        let days: Vec<_> = (1..=45).map(|day| (day, vec![dusk()])).collect();
        let book = book_of(&days);
        let last = ListEntry::Day(book.page(45).unwrap());
        assert_eq!(list_on(&book, 46), [last, quiet(1, 44, 44)]);
    }

    #[test]
    fn the_first_day_of_a_book_begun_later_is_not_called_quiet() {
        let book = book_of(&[(23, vec![dusk()]), (24, vec![dusk()])]);
        let first = ListEntry::Day(book.page(23).unwrap());
        assert_eq!(list_on(&book, 30), [quiet(24, 24, 1), first]);
    }

    #[test]
    fn a_missing_day_parts_two_quiet_entries() {
        let book = book_of(&[(1, vec![dusk()]), (3, vec![dusk()])]);
        assert_eq!(list_on(&book, 6), [quiet(3, 3, 1), quiet(1, 1, 1)]);
    }

    fn days_with(purses: &[Aether60]) -> Vec<CalendarDay> {
        let sim: HomeSim = home();
        let mut days = calendar(&DayBook::default(), &sim.docket());
        for (day, purse) in days.iter_mut().zip(purses) {
            day.purse = Some(*purse);
        }
        days
    }

    #[test]
    fn the_curves_range_holds_every_purse_and_the_aim() {
        for (purses, aim, expected) in [
            (vec![aether(310), aether(720)], 800, 300..=850),
            (vec![aether(400), aether(1210)], 800, 400..=1250),
            (vec![aether(900) + 59], 800, 800..=950),
            (vec![aether(0)], 0, 0..=50),
            (vec![], 800, 800..=850),
        ] {
            let range = purse_range(&days_with(&purses), aim);
            assert_eq!(range, expected, "{purses:?}");
            assert!(range.start() < range.end());
        }
    }
}
