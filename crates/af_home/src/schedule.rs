//! On which days a Month has its events (H8). The plan of `events.ron` writes some Months out and
//! has every other drawn, once, as the Month begins: its setup keeps the days it drew, so a load
//! draws nothing and no later change of the data moves them.

use crate::{
    data::{EVENTS_FILE, HomeData, HomeDataError},
    events::{self, ScriptedEvent},
    sim::{HomeSetup, HomeSetupError},
    time::Day,
};
use af_cards::hash::{HashValue, h};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    num::NonZeroU16,
};

/// How the Months get their events.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventPlan {
    /// The events of a Month that is written out, by the Month's number.
    pub written: BTreeMap<u16, Vec<EventDay>>,
    /// How every other Month draws its own.
    pub drawn: DrawRules,
}

impl EventPlan {
    fn written_for(&self, month: NonZeroU16) -> Option<&Vec<EventDay>> {
        self.written.get(&month.get())
    }
}

/// An event and the day whose dawn opens its card.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventDay {
    pub id: String,
    pub day: Day,
}

impl EventDay {
    fn error(&self, field: &str, message: impl ToString) -> HomeDataError {
        HomeDataError::at(EVENTS_FILE, &format!("{}.{field}", self.id), message)
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrawRules {
    /// Each takes one event, on one of its days.
    pub windows: Vec<DayWindow>,
    /// How many of the events drawn did not come in the Month before.
    pub unseen_last_month: usize,
}

/// The days from `first` to `last`, both of them in it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DayWindow {
    pub first: Day,
    pub last: Day,
}

impl fmt::Display for DayWindow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "days {} to {}", self.first, self.last)
    }
}

/// Why an event cannot come on the day given for it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum DayFault {
    UnknownEvent,
    ComesTwice,
    OutsideTheMonth { month_days: Day },
    OnTheEchosDay,
}

impl DayFault {
    /// The part of the event's row in the data that is at fault.
    fn field(&self) -> &'static str {
        match self {
            Self::UnknownEvent | Self::ComesTwice => "id",
            Self::OutsideTheMonth { .. } | Self::OnTheEchosDay => "day",
        }
    }
}

impl fmt::Display for DayFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownEvent => f.write_str("this game does not have the event"),
            Self::ComesTwice => f.write_str("the Month has the event twice"),
            Self::OutsideTheMonth { month_days } => {
                write!(f, "the day is outside days 1 to {month_days}")
            }
            Self::OnTheEchosDay => f.write_str("that is the Echo's day"),
        }
    }
}

/// Why a Month has no days for its events.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ScheduleError {
    /// The Month is not written out, and its setup holds no drawn days.
    NotDrawn(NonZeroU16),
    /// The Month before had so many events that none might be left for a window.
    NoEventLeft(DayWindow),
    Misplaced(EventDay, DayFault),
}

impl fmt::Display for ScheduleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotDrawn(month) => write!(f, "Month {month} holds no days for its events"),
            Self::NoEventLeft(window) => write!(
                f,
                "the events of the last Month leave none for {window} of the new one"
            ),
            Self::Misplaced(EventDay { id, day }, fault) => {
                write!(f, "the Month holds event {id} on day {day}: {fault}")
            }
        }
    }
}

impl std::error::Error for ScheduleError {}

impl From<ScheduleError> for HomeSetupError {
    fn from(error: ScheduleError) -> Self {
        Self {
            message: error.to_string(),
        }
    }
}

fn checked_days(kept: &[EventDay], data: &HomeData) -> Result<Vec<EventDay>, ScheduleError> {
    check_days(kept, data)
        .map_err(|(misplaced, fault)| ScheduleError::Misplaced(misplaced, fault))?;
    Ok(kept.to_vec())
}

/// The days a Month that begins with `setup` keeps in it: those it has, or a draw; `None` where the
/// data writes the Month out.
pub(crate) fn days_to_keep(
    setup: &HomeSetup,
    data: &HomeData,
) -> Result<Option<Vec<EventDay>>, ScheduleError> {
    let is_written = data.event_plan.written_for(setup.carried.month).is_some();
    if setup.event_days.is_some() || is_written {
        return Ok(setup.event_days.clone());
    }
    check_events_are_left(&setup.carried.last_events, data)?;
    Ok(Some(Draw::new(setup, data).events()))
}

/// The events of one Month, in the order of their days.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Schedule {
    events: Vec<EventDay>,
}

impl Schedule {
    /// The days `setup` keeps, once checked, else those the data writes out for its Month.
    pub(crate) fn of_month(setup: &HomeSetup, data: &HomeData) -> Result<Self, ScheduleError> {
        let month = setup.carried.month;
        let mut events = match &setup.event_days {
            Some(kept) => checked_days(kept, data)?,
            None => data
                .event_plan
                .written_for(month)
                .ok_or(ScheduleError::NotDrawn(month))?
                .clone(),
        };
        events.sort_by_key(|event| event.day);
        Ok(Self { events })
    }

    pub fn events(&self) -> &[EventDay] {
        &self.events
    }

    /// The day of event `id`; `None` in a Month without it.
    pub fn day_of(&self, id: &str) -> Option<Day> {
        let event = self.events.iter().find(|event| event.id == id)?;
        Some(event.day)
    }

    pub(crate) fn ids_on(&self, day: Day) -> impl Iterator<Item = &str> {
        let today = self.events.iter().filter(move |event| event.day == day);
        today.map(|event| event.id.as_str())
    }
}

/// The draw of one Month's events. Of the options for each choice the one that hashes lowest wins,
/// so a draw needs no stored random state and no order of its options.
struct Draw<'a> {
    age_seed: u64,
    month: u16,
    last_events: &'a [String],
    rules: &'a DrawRules,
    month_days: Day,
    undrawn: Vec<&'a ScriptedEvent>,
}

impl<'a> Draw<'a> {
    fn new(setup: &'a HomeSetup, data: &'a HomeData) -> Self {
        Self {
            age_seed: setup.age_seed,
            month: setup.carried.month.get(),
            last_events: &setup.carried.last_events,
            rules: &data.event_plan.drawn,
            month_days: data.clock.month_days,
            undrawn: data.events.iter().collect(),
        }
    }

    /// One event for each window, in the order of their days. The last window, which the fewest
    /// events fit, chooses first, so no choice is ever taken back.
    fn events(mut self) -> Vec<EventDay> {
        let open_to_all = self.windows_open_to_all();
        let mut events = vec![];
        for window in self.rules.windows.iter().rev() {
            let barred = if open_to_all.contains(window) {
                &[]
            } else {
                self.last_events
            };
            events.push(EventDay {
                id: self.take_event(window, barred),
                day: self.day_in(window),
            });
        }
        events.reverse();
        events
    }

    /// The windows that may take an event of the Month before; the others take none.
    fn windows_open_to_all(&self) -> Vec<DayWindow> {
        let mut windows = self.rules.windows.clone();
        windows.sort_by_key(|window| {
            self.hash("EVENT_WINDOW", window, HashValue::Int(window.last.into()))
        });
        windows.split_off(self.rules.unseen_last_month)
    }

    fn take_event(&mut self, window: &DayWindow, barred: &[String]) -> String {
        let fitting = self
            .undrawn
            .iter()
            .filter(|event| !barred.contains(&event.id) && window.fits(event, self.month_days));
        let drawn = fitting
            .min_by_key(|event| self.hash("EVENT", window, HashValue::Str(&event.id)))
            .expect("`check_events_are_left` found an event for each window");
        let id = drawn.id.clone();
        self.undrawn.retain(|event| event.id != id);
        id
    }

    fn day_in(&self, window: &DayWindow) -> Day {
        (window.first..=window.last)
            .min_by_key(|day| self.hash("EVENT_DAY", window, HashValue::Int((*day).into())))
            .expect("a checked window has a day")
    }

    fn hash(&self, word: &str, window: &DayWindow, option: HashValue) -> u64 {
        h(&[
            HashValue::Int(self.age_seed),
            HashValue::Str(word),
            HashValue::Int(self.month.into()),
            HashValue::Int(window.first.into()),
            option,
        ])
    }
}

impl DayWindow {
    fn contains(&self, day: Day) -> bool {
        (self.first..=self.last).contains(&day)
    }

    /// Whether all that `event` does is over by the Month's last day, on whichever day it falls.
    fn fits(&self, event: &ScriptedEvent, month_days: Day) -> bool {
        self.last.saturating_add(event.longest_effect_days()) <= month_days
    }

    fn fitting<'a>(&self, data: &'a HomeData) -> impl Iterator<Item = &'a ScriptedEvent> {
        let (window, month_days) = (*self, data.clock.month_days);
        let events = data.events.iter();
        events.filter(move |event| window.fits(event, month_days))
    }
}

/// Refuses a plan that a Month could not be played by: an event nobody wrote, a day outside the
/// Month or on the Echo's, an effect that outlasts the Month, or a window with no event left for it.
pub(crate) fn validate_plan(data: &HomeData) -> Result<(), HomeDataError> {
    let mut written = data.event_plan.written.values();
    written.try_for_each(|month| check_written(month, data))?;
    check_windows(data)?;
    check_enough_events(data)
}

fn check_written(events: &[EventDay], data: &HomeData) -> Result<(), HomeDataError> {
    check_days(events, data)
        .map_err(|(misplaced, fault)| misplaced.error(fault.field(), &fault))?;
    events
        .iter()
        .try_for_each(|placed| check_effect_ends(placed, data))
}

/// Refuses the first event that cannot come on its day, with the reason.
fn check_days(events: &[EventDay], data: &HomeData) -> Result<(), (EventDay, DayFault)> {
    let mut ids = BTreeSet::new();
    if let Some(again) = events.iter().find(|event| !ids.insert(&event.id)) {
        return Err((again.clone(), DayFault::ComesTwice));
    }
    let mut faults = events
        .iter()
        .filter_map(|placed| Some((placed.clone(), day_fault(placed, data)?)));
    faults.next().map_or(Ok(()), Err)
}

fn day_fault(placed: &EventDay, data: &HomeData) -> Option<DayFault> {
    let month_days = data.clock.month_days;
    if events::event(data, &placed.id).is_none() {
        Some(DayFault::UnknownEvent)
    } else if !(1..=month_days).contains(&placed.day) {
        Some(DayFault::OutsideTheMonth { month_days })
    } else if placed.day == data.echo.day {
        // No other event falls on the Echo's day (V2 L1574, L6201).
        Some(DayFault::OnTheEchosDay)
    } else {
        None
    }
}

fn check_effect_ends(placed: &EventDay, data: &HomeData) -> Result<(), HomeDataError> {
    let (day, month_days) = (placed.day, data.clock.month_days);
    let event = events::event(data, &placed.id).expect("a checked day names an event");
    let longest = event.longest_effect_days();
    if day.saturating_add(longest) > month_days {
        let message = format!("{longest} days from day {day} end after day {month_days}");
        return Err(placed.error("days", message));
    }
    Ok(())
}

fn check_windows(data: &HomeData) -> Result<(), HomeDataError> {
    let rules = &data.event_plan.drawn;
    let error = |field: &str, message: String| {
        let field = format!("plan.drawn.{field}");
        Err(HomeDataError::at(EVENTS_FILE, &field, message))
    };
    let mut day_before = 0;
    for window in &rules.windows {
        let DayWindow { first, last } = *window;
        if first <= day_before || last < first || last > data.clock.month_days {
            let message = format!("{window} are out of order or outside the Month");
            return error("windows", message);
        }
        if window.contains(data.echo.day) {
            let message = format!("{window} hold the Echo's day");
            return error("windows", message);
        }
        day_before = last;
    }
    if rules.unseen_last_month > rules.windows.len() {
        return error("unseen_last_month", "expected at most one a window".into());
    }
    Ok(())
}

/// Every window finds an event that fits it, whatever the later windows took and whichever events
/// the Month before had.
fn check_enough_events(data: &HomeData) -> Result<(), HomeDataError> {
    let plan = &data.event_plan;
    let windows = &plan.drawn.windows;
    let in_a_written_month = plan.written.values().map(Vec::len).max().unwrap_or(0);
    let most_last_month = in_a_written_month.max(windows.len());
    for (taken_later, window) in windows.iter().rev().enumerate() {
        let fitting = window.fitting(data).count();
        let needed = most_last_month + taken_later + 1;
        if fitting < needed {
            return Err(HomeDataError::at(
                EVENTS_FILE,
                "plan.drawn.windows",
                format!("{fitting} events fit {window}, expected at least {needed}"),
            ));
        }
    }
    Ok(())
}

/// Every window finds an event that fits it and is none of `last_events`, whatever the later
/// windows took. The rules of the Month before made sure of that; a changed file, or later rules
/// with fewer events a Month, can leave too few.
fn check_events_are_left(last_events: &[String], data: &HomeData) -> Result<(), ScheduleError> {
    let windows = &data.event_plan.drawn.windows;
    for (taken_later, window) in windows.iter().rev().enumerate() {
        let unseen = window.fitting(data);
        let unseen = unseen.filter(|event| !last_events.contains(&event.id));
        if unseen.count() <= taken_later {
            return Err(ScheduleError::NoEventLeft(*window));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        carried::CarriedOver,
        events::{EventChoice, EventEffect},
        testkit,
    };
    use std::num::NonZeroU16;

    const ECHO_DAY: Day = 35;
    const MONTH_DAYS: Day = 45;

    fn builtin() -> HomeData {
        HomeData::builtin().unwrap()
    }

    fn setup_of(age_seed: u64, month: u16, last_events: Vec<String>) -> HomeSetup {
        HomeSetup {
            carried: CarriedOver {
                month: NonZeroU16::new(month).unwrap(),
                last_events,
                ..CarriedOver::default()
            },
            ..HomeSetup::first_month(age_seed)
        }
    }

    /// The schedule of a Month that begins with `setup`.
    fn begun(setup: &HomeSetup, data: &HomeData) -> Schedule {
        let setup = HomeSetup {
            event_days: days_to_keep(setup, data).unwrap(),
            ..setup.clone()
        };
        Schedule::of_month(&setup, data).unwrap()
    }

    fn placed(id: &str, day: Day) -> EventDay {
        EventDay { id: id.into(), day }
    }

    /// A second Month that keeps `days`.
    fn setup_keeping(days: Vec<EventDay>) -> HomeSetup {
        HomeSetup {
            event_days: Some(days),
            ..setup_of(1, 2, vec![])
        }
    }

    fn ids(schedule: &Schedule) -> Vec<String> {
        let events = schedule.events().iter();
        events.map(|event| event.id.clone()).collect()
    }

    fn days(schedule: &Schedule) -> Vec<(&str, Day)> {
        let events = schedule.events().iter();
        events.map(|event| (event.id.as_str(), event.day)).collect()
    }

    /// The schedules of the Months of a home from its first to `months`, each with the events of
    /// the one before it.
    fn months_of(age_seed: u64, months: u16, data: &HomeData) -> Vec<Schedule> {
        let mut schedules: Vec<Schedule> = vec![];
        for month in 1..=months {
            let last_events = schedules.last().map(ids).unwrap_or_default();
            let setup = setup_of(age_seed, month, last_events);
            schedules.push(begun(&setup, data));
        }
        schedules
    }

    #[test]
    fn the_first_month_has_its_five_events_on_their_days() {
        for age_seed in [1, 2, u64::MAX] {
            let schedule = begun(&HomeSetup::first_month(age_seed), &builtin());
            assert_eq!(
                days(&schedule),
                [
                    ("proof-hall-failure", 19),
                    ("fever-on-a-terrace", 24),
                    ("mist-net-tear", 30),
                    ("lantern-bloom", 38),
                    ("old-script-found", 42),
                ]
            ); // V2 L1570 to L1576
        }
    }

    #[test]
    fn every_later_month_draws_six_events_one_in_each_window() {
        let data = builtin();
        for age_seed in 0..200 {
            for schedule in &months_of(age_seed, 12, &data)[1..] {
                let events = schedule.events();
                assert_eq!(events.len(), 6);
                assert_eq!(BTreeSet::from_iter(ids(schedule)).len(), 6, "{events:?}");
                for (event, (first, last)) in
                    events
                        .iter()
                        .zip([(6, 9), (17, 20), (22, 25), (27, 30), (32, 34), (37, 41)])
                {
                    assert!((first..=last).contains(&event.day), "{events:?}");
                    assert_ne!(event.day, ECHO_DAY);
                }
            }
        }
    }

    #[test]
    fn every_effect_of_a_drawn_event_ends_within_the_month() {
        let data = builtin();
        for age_seed in 0..200 {
            for schedule in &months_of(age_seed, 12, &data)[1..] {
                for placed in schedule.events() {
                    let event = events::event(&data, &placed.id).unwrap();
                    let over_by = placed.day + event.longest_effect_days();
                    assert!(over_by <= MONTH_DAYS, "{placed:?} is over on {over_by}");
                }
            }
        }
    }

    #[test]
    fn four_of_the_six_events_did_not_come_last_month() {
        let data = builtin();
        for age_seed in 0..200 {
            let months = months_of(age_seed, 12, &data);
            for pair in months.windows(2) {
                let last = ids(&pair[0]);
                let unseen = ids(&pair[1]).iter().filter(|id| !last.contains(id)).count();
                assert!(unseen >= 4, "{pair:?}");
            }
        }
    }

    #[test]
    fn every_event_and_every_day_of_a_window_comes_up_in_some_month() {
        let data = builtin();
        let mut drawn_ids = BTreeSet::new();
        let mut drawn_days = BTreeSet::new();
        for age_seed in 0..200 {
            for schedule in &months_of(age_seed, 4, &data)[1..] {
                drawn_ids.extend(ids(schedule));
                drawn_days.extend(schedule.events().iter().map(|event| event.day));
            }
        }
        assert_eq!(drawn_ids.len(), data.events.len());
        let windows = &data.event_plan.drawn.windows;
        let all_days = windows.iter().flat_map(|w| w.first..=w.last);
        assert_eq!(drawn_days, all_days.collect());
    }

    #[test]
    fn the_same_seed_and_month_give_the_same_schedule_and_another_gives_another() {
        let data = builtin();
        let schedule = |age_seed, month| {
            let seen = vec!["lantern-bloom".to_owned()];
            begun(&setup_of(age_seed, month, seen), &data)
        };
        assert_eq!(schedule(1, 2), schedule(1, 2));
        assert_ne!(schedule(1, 2), schedule(2, 2));
        assert_ne!(schedule(1, 2), schedule(1, 3));
    }

    #[test]
    fn the_order_of_the_file_does_not_change_a_draw() {
        let data = builtin();
        let mut reversed = data.clone();
        reversed.events.reverse();
        let setup = setup_of(1, 2, vec![]);
        assert_eq!(begun(&setup, &data), begun(&setup, &reversed));
    }

    #[test]
    fn a_month_keeps_the_days_it_drew_whatever_the_data_says_later() {
        let days = vec![placed("lantern-bloom", 8), placed("cutter-race", 12)];
        let setup = setup_keeping(days.clone());
        let mut data = builtin();
        data.event_plan
            .written
            .insert(2, vec![placed("mist-net-tear", 30)]);
        assert_eq!(days_to_keep(&setup, &data), Ok(Some(days.clone())));
        assert_eq!(Schedule::of_month(&setup, &data).unwrap().events(), days);
    }

    #[test]
    fn a_written_month_keeps_no_days_and_an_undrawn_one_has_none() {
        let data = builtin();
        assert_eq!(days_to_keep(&HomeSetup::first_month(1), &data), Ok(None));
        let undrawn = Schedule::of_month(&setup_of(1, 2, vec![]), &data).unwrap_err();
        assert_eq!(undrawn.to_string(), "Month 2 holds no days for its events");
    }

    #[test]
    fn kept_days_no_month_can_have_are_refused_by_the_events_name() {
        for (days, refused) in [
            (
                vec![placed("flood", 8)],
                "event flood on day 8: this game does not have the event",
            ),
            (
                vec![placed("cutter-race", 8), placed("cutter-race", 18)],
                "event cutter-race on day 18: the Month has the event twice",
            ),
            (
                vec![placed("cutter-race", 0)],
                "event cutter-race on day 0: the day is outside days 1 to 45",
            ),
            (
                vec![placed("cutter-race", 46)],
                "event cutter-race on day 46: the day is outside days 1 to 45",
            ),
            (
                vec![placed("cutter-race", ECHO_DAY)],
                "event cutter-race on day 35: that is the Echo's day",
            ),
        ] {
            let error = Schedule::of_month(&setup_keeping(days), &builtin()).unwrap_err();
            assert_eq!(error.to_string(), format!("the Month holds {refused}"));
        }
    }

    #[test]
    fn a_month_that_had_every_event_leaves_none_to_draw() {
        let data = builtin();
        let every_event = data.events.iter().map(|event| event.id.clone()).collect();
        let error = days_to_keep(&setup_of(1, 2, every_event), &data).unwrap_err();
        assert_eq!(
            error.to_string(),
            "the events of the last Month leave none for days 37 to 41 of the new one"
        );
    }

    /// What the dearest drawn Month may cost a player who lets neither Hearth nor Guard fall, in
    /// whole Aether: the purse aim of 800 stays within reach.
    const DEAREST_MONTH: i64 = 191;
    /// Mending the nets pays 60 Aether for 10 bench-days.
    const AETHER_PER_BENCH_DAY: i64 = 6;

    /// What a choice leaves behind at the close: points of Hearth and Guard, then Aether. Tuples of
    /// it compare as that player does.
    fn worth(choice: &EventChoice) -> (i32, i64) {
        let (mut points, mut aether, mut bench_days) = (0, 0, 0);
        for effect in &choice.effects {
            match *effect {
                EventEffect::PayAether(paid) => aether -= i64::from(paid),
                EventEffect::BenchAway {
                    days,
                    pay_on_return_aether,
                    ..
                } => {
                    bench_days -= i64::from(days);
                    aether += i64::from(pay_on_return_aether);
                }
                EventEffect::IncomeFor {
                    aether_per_day,
                    days,
                } => aether += i64::from(aether_per_day) * i64::from(days),
                EventEffect::LoseBenchDaysMostProgress(days) => bench_days -= i64::from(days),
                EventEffect::AddBenchDays(days) => bench_days += i64::from(days),
                EventEffect::MeasureAfter { delta, .. } => points += delta,
                EventEffect::MeasureFor { .. } | EventEffect::Nothing => {}
            }
        }
        (points, aether + bench_days * AETHER_PER_BENCH_DAY)
    }

    fn cost_when_guarded(event: &ScriptedEvent) -> i64 {
        let best = event.choices.iter().map(worth).max();
        -best.expect("an event has a choice").1
    }

    /// The most the events of `undrawn` can cost with one in each of `windows`.
    fn dearest(windows: &[DayWindow], undrawn: &[&ScriptedEvent], month_days: Day) -> i64 {
        let Some((window, earlier)) = windows.split_last() else {
            return 0;
        };
        let fitting = undrawn
            .iter()
            .filter(|event| window.fits(event, month_days));
        let costs = fitting.map(|drawn| {
            let left = undrawn.iter().filter(|event| event.id != drawn.id);
            let left: Vec<&ScriptedEvent> = left.copied().collect();
            cost_when_guarded(drawn) + dearest(earlier, &left, month_days)
        });
        costs.max().expect("an event for each window")
    }

    fn dearest_month(data: &HomeData) -> i64 {
        let events: Vec<&ScriptedEvent> = data.events.iter().collect();
        let windows = &data.event_plan.drawn.windows;
        dearest(windows, &events, data.clock.month_days)
    }

    #[test]
    fn the_dearest_events_a_month_can_draw_leave_the_purse_aim_within_reach() {
        let dearest = dearest_month(&builtin());
        assert!(dearest <= DEAREST_MONTH, "{dearest} Aether");
    }

    #[test]
    fn one_aether_more_on_a_dear_event_is_over_what_a_month_may_cost() {
        let mut data = builtin();
        let mut events = data.events.iter_mut();
        let arcade = events.find(|event| event.id == "cracked-arcade").unwrap();
        arcade.choices[0].effects.push(EventEffect::PayAether(1));
        assert_eq!(dearest_month(&data), DEAREST_MONTH + 1);
    }

    #[test]
    fn a_home_knows_the_day_of_each_event_of_its_month() {
        let sim = testkit::home();
        assert_eq!(sim.schedule().day_of("mist-net-tear"), Some(30));
        assert_eq!(sim.schedule().day_of("cutter-race"), None);
    }

    /// The field the builtin plan is refused with once `break_rule` has changed the data.
    fn refused_field(break_rule: impl FnOnce(&mut HomeData)) -> String {
        let mut data = builtin();
        break_rule(&mut data);
        let error = validate_plan(&data).unwrap_err();
        assert_eq!(error.file, "events.ron");
        error.field
    }

    fn first_month(data: &mut HomeData) -> &mut Vec<EventDay> {
        data.event_plan.written.get_mut(&1).unwrap()
    }

    #[test]
    fn a_written_day_outside_the_month_or_on_the_echos_is_refused() {
        for day in [0, 46, ECHO_DAY] {
            let field = refused_field(|data| first_month(data)[0].day = day);
            assert_eq!(field, "proof-hall-failure.day", "{day}");
        }
    }

    #[test]
    fn a_written_event_whose_effect_outlasts_the_month_is_refused() {
        let field = refused_field(|data| first_month(data)[1].day = 41);
        assert_eq!(field, "fever-on-a-terrace.days");
    }

    #[test]
    fn a_written_event_that_is_unknown_or_comes_twice_is_refused() {
        let unknown = refused_field(|data| first_month(data)[0].id = "flood".into());
        assert_eq!(unknown, "flood.id");
        let twice = refused_field(|data| first_month(data)[0].id = "lantern-bloom".into());
        assert_eq!(twice, "lantern-bloom.id");
    }

    #[test]
    fn the_playtest_remedy_days_load() {
        let mut data = builtin();
        for (event, day) in first_month(&mut data).iter_mut().zip([18, 21, 25, 29, 33]) {
            event.day = day;
        } // V2 L1612
        assert_eq!(validate_plan(&data), Ok(()));
    }

    #[test]
    fn windows_out_of_order_past_the_month_or_on_the_echos_day_are_refused() {
        for (index, first, last) in [(1, 9, 20), (0, 9, 6), (5, 37, 46), (4, 32, 35)] {
            let field = refused_field(|data| {
                data.event_plan.drawn.windows[index] = DayWindow { first, last };
            });
            assert_eq!(field, "plan.drawn.windows", "{first} to {last}");
        }
    }

    #[test]
    fn a_plan_with_too_few_events_for_a_window_is_refused() {
        let too_few = refused_field(|data| data.events.truncate(11));
        assert_eq!(too_few, "plan.drawn.windows");
        let too_many_unseen = refused_field(|data| data.event_plan.drawn.unseen_last_month = 7);
        assert_eq!(too_many_unseen, "plan.drawn.unseen_last_month");
    }
}
