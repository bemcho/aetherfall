//! On which days a Month has its events (H8). The plan of `events.ron` writes some Months out and
//! has every other drawn. A schedule follows from the setup and the data alone, so no save holds it.

use crate::{
    data::{EVENTS_FILE, HomeData, HomeDataError},
    events::{self, ScriptedEvent},
    sim::HomeSetup,
    time::Day,
};
use af_cards::hash::{HashValue, h};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// How the Months get their events.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventPlan {
    /// The events of a Month that is written out, by the Month's number.
    pub written: BTreeMap<u16, Vec<EventDay>>,
    /// How every other Month draws its own.
    pub drawn: DrawRules,
}

/// An event and the day whose dawn opens its card.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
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

/// The events of one Month, in the order of their days.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Schedule {
    events: Vec<EventDay>,
}

impl Schedule {
    /// `data` must be loaded rules, which always have an event left to draw.
    pub(crate) fn of_month(setup: &HomeSetup, data: &HomeData) -> Self {
        let written = data.event_plan.written.get(&setup.carried.month.get());
        let mut events = match written {
            Some(events) => events.clone(),
            None => Draw::new(setup, data).events(),
        };
        events.sort_by_key(|event| event.day);
        Self { events }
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

    /// One event for each window. The last window, which the fewest events fit, chooses first, so
    /// no choice is ever taken back.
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
            .expect("a checked plan leaves an event for each window");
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
    let mut ids = BTreeSet::new();
    if let Some(again) = events.iter().find(|event| !ids.insert(&event.id)) {
        return Err(again.error("id", "a written Month has the event twice"));
    }
    events
        .iter()
        .try_for_each(|placed| check_placed(placed, data))
}

fn check_placed(placed: &EventDay, data: &HomeData) -> Result<(), HomeDataError> {
    let (day, month_days) = (placed.day, data.clock.month_days);
    let event = events::event(data, &placed.id)
        .ok_or_else(|| placed.error("id", "expected an event of this file"))?;
    if !(1..=month_days).contains(&day) {
        return Err(placed.error("day", format!("{day} is outside days 1 to {month_days}")));
    }
    // No other event falls on the Echo's day (V2 L1574, L6201).
    if day == data.echo.day {
        return Err(placed.error("day", format!("{day} is the Echo's day")));
    }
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
            let message = format!("days {first} to {last} are out of order or outside the Month");
            return error("windows", message);
        }
        if window.contains(data.echo.day) {
            let message = format!("days {first} to {last} hold the Echo's day");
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
        let fits = |event: &&ScriptedEvent| window.fits(event, data.clock.month_days);
        let fitting = data.events.iter().filter(fits).count();
        let needed = most_last_month + taken_later + 1;
        if fitting < needed {
            let DayWindow { first, last } = window;
            return Err(HomeDataError::at(
                EVENTS_FILE,
                "plan.drawn.windows",
                format!("{fitting} events fit days {first} to {last}, expected at least {needed}"),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{carried::CarriedOver, testkit};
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
            schedules.push(Schedule::of_month(&setup, data));
        }
        schedules
    }

    #[test]
    fn the_first_month_has_its_five_events_on_their_days() {
        for age_seed in [1, 2, u64::MAX] {
            let schedule = Schedule::of_month(&HomeSetup::first_month(age_seed), &builtin());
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
            Schedule::of_month(&setup_of(age_seed, month, seen), &data)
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
        assert_eq!(
            Schedule::of_month(&setup, &data),
            Schedule::of_month(&setup, &reversed)
        );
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
