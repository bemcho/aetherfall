//! The scripted events (HA 3.10, V2 Home 14.2; H8): their types, the checks `events.ron` must
//! pass, and the answer to an open event card. `schedule` says on which days a Month has them.

use crate::{
    command::{HomeEvent, HomeRefusal, Prompt},
    data::{EVENTS_FILE, HomeData, HomeDataError},
    ids::{BenchId, ProjectId},
    ledger::{Away, AwayReason, HomeState, Ledger, Project},
    measures::{self, Cause},
    purse,
    schedule::Schedule,
    time::{BenchDays, Day},
};
use af_cards::use_row::Measure;
use af_sim::fixed::{Aether60, aether};
use serde::{Deserialize, Serialize};
use std::{cmp::Reverse, collections::BTreeSet};

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScriptedEvent {
    pub id: String,
    pub choices: Vec<EventChoice>,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventChoice {
    pub id: String,
    pub needs: ChoiceNeeds,
    pub effects: Vec<EventEffect>,
}

/// What the player must pick together with a choice.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum ChoiceNeeds {
    Nothing,
    Bench,
    RunningProject,
}

/// What a choice does. Every `days` counts from the day the event is answered.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum EventEffect {
    /// Whole Aether, paid at once.
    PayAether(i32),
    /// Taken from the running project with the most bench-days done; ties go to Bench 1 (H12).
    LoseBenchDaysMostProgress(u16),
    /// The picked Bench goes away; it is paid at the dawn it returns.
    BenchAway {
        days: u16,
        reason: AwayReason,
        pay_on_return_aether: i32,
    },
    /// A change at the dawn `days` later.
    MeasureAfter {
        measure: Measure,
        delta: i32,
        days: u16,
    },
    /// At the next `days` dusks, today's the first.
    IncomeFor {
        aether_per_day: i32,
        days: u16,
    },
    /// A change made now and given back at the dawn `days` later (H12).
    MeasureFor {
        measure: Measure,
        delta: i32,
        days: u16,
    },
    /// Added to the picked running project.
    AddBenchDays(u16),
    Nothing,
}

/// An answered event's effect that is still to come, or still to end.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Pending {
    Measure {
        day: Day,
        measure: Measure,
        delta: i32,
        cause: Cause,
    },
    Income {
        until_day: Day,
        aether_per_day: i32,
        id: String,
    },
}

impl Pending {
    fn is_due(&self, today: Day) -> bool {
        match *self {
            Self::Measure { day, .. } => day == today,
            Self::Income { until_day, .. } => until_day <= today,
        }
    }
}

pub fn event<'a>(data: &'a HomeData, id: &str) -> Option<&'a ScriptedEvent> {
    data.events.iter().find(|event| event.id == id)
}

/// The projects that hold a Bench, away or not, Bench 1's first.
pub fn running_projects(ledger: &Ledger) -> Vec<ProjectId> {
    let benches = ledger.benches.iter();
    benches.filter_map(|bench| bench.project).collect()
}

/// The running project with the most bench-days done; a tie goes to Bench 1 (H12).
pub fn most_progress(ledger: &Ledger) -> Option<ProjectId> {
    // `min_by_key` keeps the first of equals, and Bench 1's project comes first.
    running_projects(ledger)
        .into_iter()
        .min_by_key(|project| Reverse(ledger.projects[project].done))
}

/// Whether the open card of event `id` takes `choice` with these picks; the first failure wins
/// (HA 3.10). A pick the choice does not need is ignored.
pub fn check_answer(
    state: &HomeState,
    data: &HomeData,
    id: &str,
    choice: &str,
    bench: Option<BenchId>,
    project: Option<ProjectId>,
) -> Result<(), HomeRefusal> {
    let ledger = &state.ledger;
    let choice = open_choice(ledger, data, id, choice)?;
    match choice.needs {
        ChoiceNeeds::Nothing => {}
        ChoiceNeeds::Bench => check_bench_pick(ledger, bench)?,
        ChoiceNeeds::RunningProject => check_project_pick(ledger, project)?,
    }
    if choice.price() > ledger.aether {
        return Err(HomeRefusal::NotEnoughAether);
    }
    Ok(())
}

/// The choice `choice` of event `id`, while that event's card is open.
fn open_choice<'a>(
    ledger: &Ledger,
    data: &'a HomeData,
    id: &str,
    choice: &str,
) -> Result<&'a EventChoice, HomeRefusal> {
    if !ledger.prompts.contains(&card(id)) {
        return Err(HomeRefusal::UnknownEvent);
    }
    let choices = &event(data, id).ok_or(HomeRefusal::UnknownEvent)?.choices;
    choices
        .iter()
        .find(|offered| offered.id == choice)
        .ok_or(HomeRefusal::BadChoice)
}

fn card(id: &str) -> Prompt {
    Prompt::Event { id: id.to_owned() }
}

fn check_bench_pick(ledger: &Ledger, pick: Option<BenchId>) -> Result<(), HomeRefusal> {
    let pick = pick.ok_or(HomeRefusal::NeedsBench)?;
    let bench = ledger
        .benches
        .get(usize::from(pick.0))
        .ok_or(HomeRefusal::WrongBench)?;
    if bench.away.is_some() {
        return Err(HomeRefusal::BenchAway);
    }
    Ok(())
}

/// With no project running there is none to pick, and the choice is taken without one (H12).
fn check_project_pick(ledger: &Ledger, pick: Option<ProjectId>) -> Result<(), HomeRefusal> {
    let running = running_projects(ledger);
    match pick {
        Some(project) if running.contains(&project) => Ok(()),
        Some(_) => Err(HomeRefusal::UnknownProject),
        None if running.is_empty() => Ok(()),
        None => Err(HomeRefusal::NeedsProject),
    }
}

/// Opens the card of every event the Month has today, in its schedule's order (HA 3.10).
pub(crate) fn open_at_dawn(
    state: &mut HomeState,
    data: &HomeData,
    events: &mut Vec<HomeEvent>,
    schedule: &Schedule,
) {
    for id in schedule.ids_on(state.ledger.day) {
        open(state, data, events, id);
    }
}

/// Opens the card of event `id`, which holds the clock until it is answered.
pub(crate) fn open(state: &mut HomeState, data: &HomeData, events: &mut Vec<HomeEvent>, id: &str) {
    assert!(event(data, id).is_some(), "events.ron: no event {id:?}");
    state.ledger.prompts.push(card(id));
    events.push(HomeEvent::EventOpened { id: id.to_owned() });
    events.push(HomeEvent::PromptOpened(card(id)));
}

/// The choice taken on the card of event `id`, with the player's picks.
struct Answer<'a> {
    id: &'a str,
    choice: &'a str,
    bench: Option<BenchId>,
    project: Option<ProjectId>,
}

impl Answer<'_> {
    fn cause(&self) -> Cause {
        Cause::Event {
            id: self.id.to_owned(),
            choice: self.choice.to_owned(),
        }
    }

    fn ended(&self) -> Cause {
        Cause::EventEnded {
            id: self.id.to_owned(),
        }
    }
}

/// Takes `choice` on the open card of event `id`: all of its effects, or a refusal and none.
pub(crate) fn answer(
    state: &mut HomeState,
    data: &HomeData,
    events: &mut Vec<HomeEvent>,
    id: &str,
    choice: &str,
    bench: Option<BenchId>,
    project: Option<ProjectId>,
) -> Result<(), HomeRefusal> {
    check_answer(state, data, id, choice, bench, project)?;
    let answer = Answer {
        id,
        choice,
        bench,
        project,
    };
    for effect in &open_choice(&state.ledger, data, id, choice)?.effects {
        apply_effect(state, data, events, effect, &answer)?;
    }
    let ledger = &mut state.ledger;
    ledger.prompts.retain(|prompt| *prompt != card(id));
    ledger.events_done.push((id.to_owned(), choice.to_owned()));
    events.push(HomeEvent::EventAnswered {
        id: id.to_owned(),
        choice: choice.to_owned(),
    });
    Ok(())
}

fn apply_effect(
    state: &mut HomeState,
    data: &HomeData,
    events: &mut Vec<HomeEvent>,
    effect: &EventEffect,
    answer: &Answer,
) -> Result<(), HomeRefusal> {
    let today = state.ledger.day;
    match *effect {
        EventEffect::PayAether(amount) => purse::pay(state, aether(amount.into()))?,
        EventEffect::LoseBenchDaysMostProgress(days) => lose_bench_days(&mut state.ledger, days),
        EventEffect::AddBenchDays(days) => {
            add_bench_days(&mut state.ledger, answer.project, days);
        }
        EventEffect::Nothing => {}
        EventEffect::BenchAway {
            days,
            reason,
            pay_on_return_aether,
        } => {
            let bench = answer
                .bench
                .expect("a checked answer that sends a Bench away names it");
            let pay_on_return = aether(pay_on_return_aether.into());
            send_away(state, events, bench, days, reason, pay_on_return);
        }
        EventEffect::MeasureAfter {
            measure,
            delta,
            days,
        } => state.ledger.pending.push(Pending::Measure {
            day: today + days,
            measure,
            delta,
            cause: answer.cause(),
        }),
        EventEffect::IncomeFor {
            aether_per_day,
            days,
        } => state.ledger.pending.push(Pending::Income {
            until_day: today + days,
            aether_per_day,
            id: answer.id.to_owned(),
        }),
        EventEffect::MeasureFor {
            measure,
            delta,
            days,
        } => {
            let applied = move_measure(state, data, events, measure, delta, answer.cause());
            if applied != 0 {
                state.ledger.pending.push(Pending::Measure {
                    day: today + days,
                    measure,
                    delta: -applied,
                    cause: answer.ended(),
                });
            }
        }
    }
    Ok(())
}

/// Moves `measure` now and returns the change the clamp let through.
fn move_measure(
    state: &mut HomeState,
    data: &HomeData,
    events: &mut Vec<HomeEvent>,
    measure: Measure,
    delta: i32,
    cause: Cause,
) -> i32 {
    let before = level(&state.ledger, measure);
    measures::change(state, data, events, measure, delta, cause);
    level(&state.ledger, measure) - before
}

fn level(ledger: &Ledger, measure: Measure) -> i32 {
    let level = ledger.measures.get(measure);
    level.expect("a checked event moves Hearth or Guard")
}

/// Takes out every effect due today: a measure moves, and an income ends before today's dusk.
pub(crate) fn pending_at_dawn(state: &mut HomeState, data: &HomeData, events: &mut Vec<HomeEvent>) {
    let today = state.ledger.day;
    let pending = &mut state.ledger.pending;
    let due: Vec<Pending> = pending
        .extract_if(.., |effect| effect.is_due(today))
        .collect();
    for effect in due {
        if let Pending::Measure {
            measure,
            delta,
            cause,
            ..
        } = effect
        {
            measures::change(state, data, events, measure, delta, cause);
        }
    }
}

/// `bench` keeps its project and misses `days` dusks, today's the first (HA 3.4).
pub(crate) fn send_away(
    state: &mut HomeState,
    events: &mut Vec<HomeEvent>,
    bench: BenchId,
    days: u16,
    reason: AwayReason,
    pay_on_return: Aether60,
) {
    let back_on = state.ledger.day + days;
    state.ledger.benches[usize::from(bench.0)].away = Some(Away {
        back_on,
        reason,
        pay_on_return,
    });
    events.push(HomeEvent::BenchAway { bench, back_on });
}

/// Each Bench due today is back and is paid for its time away, Bench 1 first.
pub(crate) fn benches_back_at_dawn(state: &mut HomeState, events: &mut Vec<HomeEvent>) {
    let ledger = &mut state.ledger;
    let today = ledger.day;
    for bench in &mut ledger.benches {
        if let Some(away) = bench.away.take_if(|away| away.back_on == today) {
            ledger.aether += away.pay_on_return;
            events.push(HomeEvent::BenchBack {
                bench: bench.id,
                paid: away.pay_on_return,
            });
        }
    }
}

/// The project with the most progress loses up to `days`; with none running, nothing is lost.
fn lose_bench_days(ledger: &mut Ledger, days: BenchDays) {
    if let Some(leading) = most_progress(ledger) {
        let project = running_project(ledger, leading);
        project.done = project.done.saturating_sub(days);
    }
}

/// The picked project gains `days`; no pick means that none runs, and nothing is gained.
fn add_bench_days(ledger: &mut Ledger, picked: Option<ProjectId>, days: BenchDays) {
    if let Some(picked) = picked {
        running_project(ledger, picked).done += days;
    }
}

fn running_project(ledger: &mut Ledger, id: ProjectId) -> &mut Project {
    ledger
        .projects
        .get_mut(&id)
        .expect("a Bench's project is in the ledger")
}

/// Refuses the first rule broken, each rule read over every event before the next rule.
/// `schedule::validate_plan` checks the days the events come on.
pub fn validate_events(events: &[ScriptedEvent]) -> Result<(), HomeDataError> {
    check_event_ids(events)?;
    events.iter().try_for_each(check_choice_ids)?;
    events.iter().try_for_each(check_has_choices)?;
    events.iter().try_for_each(check_choices_have_effects)?;
    events.iter().try_for_each(check_free_choice)?;
    events.iter().try_for_each(check_measure_moves)?;
    events.iter().try_for_each(check_lasts_a_day)?;
    events.iter().try_for_each(check_needs)
}

impl ScriptedEvent {
    pub(crate) fn error(&self, field: &str, message: impl ToString) -> HomeDataError {
        HomeDataError::at(EVENTS_FILE, &format!("{}.{field}", self.id), message)
    }

    /// The most days any choice keeps something to come after the event's own day.
    pub(crate) fn longest_effect_days(&self) -> u16 {
        let days = self.effects().filter_map(|(_, effect)| effect.days());
        days.max().unwrap_or(0)
    }

    /// Every effect of the event beside the choice it belongs to.
    fn effects(&self) -> impl Iterator<Item = (&EventChoice, &EventEffect)> {
        self.choices
            .iter()
            .flat_map(|choice| choice.effects.iter().map(move |effect| (choice, effect)))
    }
}

impl EventChoice {
    fn costs_aether(&self) -> bool {
        self.effects
            .iter()
            .any(|effect| matches!(effect, EventEffect::PayAether(_)))
    }

    /// The Aether the choice takes from the purse at once.
    fn price(&self) -> Aether60 {
        self.effects
            .iter()
            .map(|effect| match *effect {
                EventEffect::PayAether(amount) => aether(amount.into()),
                _ => 0,
            })
            .sum()
    }
}

impl EventEffect {
    fn measure_move(&self) -> Option<(Measure, i32)> {
        match *self {
            Self::MeasureAfter { measure, delta, .. } | Self::MeasureFor { measure, delta, .. } => {
                Some((measure, delta))
            }
            _ => None,
        }
    }

    /// The days until a timed effect has come or ended; none for one that is over at once.
    fn days(&self) -> Option<u16> {
        match *self {
            Self::BenchAway { days, .. }
            | Self::MeasureAfter { days, .. }
            | Self::IncomeFor { days, .. }
            | Self::MeasureFor { days, .. } => Some(days),
            Self::PayAether(_)
            | Self::LoseBenchDaysMostProgress(_)
            | Self::AddBenchDays(_)
            | Self::Nothing => None,
        }
    }

    /// The pick an effect cannot work without.
    fn required_pick(&self) -> Option<ChoiceNeeds> {
        match self {
            Self::BenchAway { .. } => Some(ChoiceNeeds::Bench),
            Self::AddBenchDays(_) => Some(ChoiceNeeds::RunningProject),
            _ => None,
        }
    }
}

fn check_event_ids(events: &[ScriptedEvent]) -> Result<(), HomeDataError> {
    let mut ids = BTreeSet::new();
    match events.iter().find(|event| !ids.insert(&event.id)) {
        Some(event) => Err(event.error("id", "duplicate event")),
        None => Ok(()),
    }
}

fn check_choice_ids(event: &ScriptedEvent) -> Result<(), HomeDataError> {
    let mut ids = BTreeSet::new();
    match event.choices.iter().find(|choice| !ids.insert(&choice.id)) {
        Some(choice) => Err(event.error("choices", format!("duplicate choice {:?}", choice.id))),
        None => Ok(()),
    }
}

fn check_has_choices(event: &ScriptedEvent) -> Result<(), HomeDataError> {
    if event.choices.is_empty() {
        return Err(event.error("choices", "expected at least one choice"));
    }
    Ok(())
}

fn check_choices_have_effects(event: &ScriptedEvent) -> Result<(), HomeDataError> {
    match event
        .choices
        .iter()
        .find(|choice| choice.effects.is_empty())
    {
        Some(choice) => {
            Err(event.error("effects", format!("choice {:?} has no effect", choice.id)))
        }
        None => Ok(()),
    }
}

/// An empty purse can still answer every event (H11).
fn check_free_choice(event: &ScriptedEvent) -> Result<(), HomeDataError> {
    if event.choices.iter().all(EventChoice::costs_aether) {
        return Err(event.error("choices", "expected a choice that costs no Aether"));
    }
    Ok(())
}

/// An event moves Hearth or Guard, by at most 1 (V2 L1233).
fn check_measure_moves(event: &ScriptedEvent) -> Result<(), HomeDataError> {
    for (choice, effect) in event.effects() {
        let Some((measure, delta)) = effect.measure_move() else {
            continue;
        };
        if !(-1..=1).contains(&delta) {
            let message = format!("choice {:?} moves {measure:?} by {delta}", choice.id);
            return Err(event.error("delta", format!("{message}, expected -1 to 1")));
        }
        if !matches!(measure, Measure::Hearth | Measure::Guard) {
            let message = format!("choice {:?} moves {measure:?}", choice.id);
            return Err(event.error("measure", format!("{message}, expected Hearth or Guard")));
        }
    }
    Ok(())
}

/// An effect due after 0 days would wait for a dawn already past: it would never come or end, and
/// a Bench never come back.
fn check_lasts_a_day(event: &ScriptedEvent) -> Result<(), HomeDataError> {
    for (choice, effect) in event.effects() {
        if effect.days() == Some(0) {
            let message = format!("choice {:?} has an effect of 0 days", choice.id);
            return Err(event.error("days", format!("{message}, expected at least 1")));
        }
    }
    Ok(())
}

fn check_needs(event: &ScriptedEvent) -> Result<(), HomeDataError> {
    for (choice, effect) in event.effects() {
        let Some(pick) = effect.required_pick() else {
            continue;
        };
        if choice.needs != pick {
            let message = format!("choice {:?} has an effect that needs {pick:?}", choice.id);
            return Err(event.error("needs", message));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        command::{HomeAction, HomeCommand},
        docket,
        jobs::JobChoice,
        ledger::{Bench, EchoState},
        measures::{CauseLine, Measures},
        save::save_text,
        schedule::EventDay,
        sim::HomeSim,
        testkit::{
            self, act, act_accepted, act_nothing, answer_quietly, run_quietly_to_dawn,
            run_quietly_to_tick, run_to_dawn, run_to_tick,
        },
        time::{HomeTick, dawn_of, dusk_of},
        trace::run_to_block,
    };
    use af_cards::use_row::Area;
    use af_sim::{ids::Faction, outcome::EndReason};

    const MONTH_DAYS: Day = 45;
    const ECHO_DAY: Day = 35;
    const BENCH_1: BenchId = BenchId(0);
    const BENCH_2: BenchId = BenchId(1);

    fn builtin_events() -> Vec<ScriptedEvent> {
        HomeData::builtin().unwrap().events
    }

    /// The error the builtin events are refused with once `break_rule` has changed them.
    fn refusal(break_rule: impl FnOnce(&mut Vec<ScriptedEvent>)) -> HomeDataError {
        let mut events = builtin_events();
        break_rule(&mut events);
        validate_events(&events).unwrap_err()
    }

    fn refused_field(break_rule: impl FnOnce(&mut Vec<ScriptedEvent>)) -> String {
        let error = refusal(break_rule);
        assert_eq!(error.file, "events.ron");
        error.field
    }

    fn measure_after(measure: Measure, delta: i32, days: u16) -> EventEffect {
        EventEffect::MeasureAfter {
            measure,
            delta,
            days,
        }
    }

    fn hearth_after(delta: i32, days: u16) -> EventEffect {
        measure_after(Measure::Hearth, delta, days)
    }

    fn income_for(aether_per_day: i32, days: u16) -> EventEffect {
        EventEffect::IncomeFor {
            aether_per_day,
            days,
        }
    }

    fn away(days: u16, reason: AwayReason, pay_on_return_aether: i32) -> EventEffect {
        EventEffect::BenchAway {
            days,
            reason,
            pay_on_return_aether,
        }
    }

    /// What `choice_id` of `event_id` does in the builtin data.
    fn effects(event_id: &str, choice_id: &str) -> Vec<EventEffect> {
        let data = HomeData::builtin().unwrap();
        let choices = &event(&data, event_id).unwrap().choices;
        let choice = choices.iter().find(|choice| choice.id == choice_id);
        choice.unwrap().effects.clone()
    }

    #[test]
    fn the_event_numbers_are_v2_14_2s() {
        assert_eq!(
            effects("proof-hall-failure", "pay"),
            [EventEffect::PayAether(30)]
        );
        assert_eq!(
            effects("proof-hall-failure", "lose-days"),
            [EventEffect::LoseBenchDaysMostProgress(2)]
        );
        assert_eq!(
            effects("fever-on-a-terrace", "courier"),
            [EventEffect::PayAether(40)]
        );
        assert_eq!(
            effects("fever-on-a-terrace", "nurse"),
            [away(3, AwayReason::Nursing, 0)]
        );
        assert_eq!(
            effects("fever-on-a-terrace", "nothing"),
            [hearth_after(-1, 5)]
        );
        assert_eq!(
            effects("mist-net-tear", "mend"),
            [
                EventEffect::PayAether(20),
                away(2, AwayReason::MendingTear, 0)
            ]
        );
        assert_eq!(
            effects("mist-net-tear", "leave"),
            [
                income_for(-5, 10),
                EventEffect::MeasureFor {
                    measure: Measure::Hearth,
                    delta: -1,
                    days: 10
                },
            ]
        );
        assert_eq!(
            effects("lantern-bloom", "nets"),
            [away(3, AwayReason::LanternNets, 45)]
        );
        assert_eq!(effects("lantern-bloom", "pass"), [EventEffect::Nothing]);
        assert_eq!(
            effects("old-script-found", "give"),
            [EventEffect::AddBenchDays(2)]
        );
    }

    #[test]
    fn the_seven_later_events_do_what_the_owner_ordered() {
        use AwayReason::*;
        use EventEffect::{LoseBenchDaysMostProgress, Nothing, PayAether};
        for (event, choice, ordered) in [
            (
                "cutter-race",
                "enter",
                vec![PayAether(5), away(1, Racing, 0), hearth_after(1, 1)],
            ),
            ("cutter-race", "watch", vec![Nothing]),
            (
                "high-storm",
                "shutter",
                vec![away(1, ShutteringNets, 0), income_for(-15, 1)],
            ),
            ("high-storm", "wait", vec![income_for(-15, 2)]),
            ("crowded-lift", "clear", vec![away(1, ClearingQueue, 0)]),
            ("crowded-lift", "queue", vec![LoseBenchDaysMostProgress(2)]),
            ("chime-adrift", "fetch", vec![away(1, FetchingChime, 0)]),
            ("chime-adrift", "leave", vec![income_for(-5, 3)]),
            (
                "cracked-arcade",
                "mend",
                vec![PayAether(60), away(4, MendingArcade, 0)],
            ),
            (
                "cracked-arcade",
                "leave",
                vec![measure_after(Measure::Guard, -1, 10)],
            ),
            ("bumper-harvest", "share", vec![hearth_after(1, 1)]),
            ("bumper-harvest", "sell", vec![away(1, AtMarket, 40)]),
            ("the-long-night", "oil", vec![PayAether(80)]),
            ("the-long-night", "lamps", vec![away(4, TendingLamps, 0)]),
            ("the-long-night", "wait", vec![hearth_after(-1, 5)]),
        ] {
            assert_eq!(effects(event, choice), ordered, "{event}/{choice}");
        }
    }

    #[test]
    fn an_event_moving_a_measure_by_two_is_refused() {
        let field =
            refused_field(|events| events[1].choices[2].effects = vec![hearth_after(-2, 5)]);
        assert_eq!(field, "fever-on-a-terrace.delta");
    }

    #[test]
    fn an_event_with_no_free_choice_is_refused() {
        let field = refused_field(|events| events[0].choices.truncate(1));
        assert_eq!(field, "proof-hall-failure.choices");
    }

    #[test]
    fn repeated_ids_are_refused() {
        let event_id = refused_field(|events| events[1].id = "proof-hall-failure".into());
        assert_eq!(event_id, "proof-hall-failure.id");
        let choice_id = refused_field(|events| events[0].choices[1].id = "pay".into());
        assert_eq!(choice_id, "proof-hall-failure.choices");
    }

    #[test]
    fn an_event_without_choices_or_a_choice_without_effects_is_refused() {
        let no_choices = refusal(|events| events[0].choices.clear());
        assert_eq!(no_choices.field, "proof-hall-failure.choices");
        assert_eq!(no_choices.message, "expected at least one choice");
        let no_effects = refused_field(|events| events[0].choices[1].effects.clear());
        assert_eq!(no_effects, "proof-hall-failure.effects");
    }

    #[test]
    fn an_event_moving_accord_is_refused() {
        let accord = EventEffect::MeasureFor {
            measure: Measure::Accord,
            delta: 1,
            days: 10,
        };
        let field = refused_field(|events| events[2].choices[1].effects = vec![accord]);
        assert_eq!(field, "mist-net-tear.measure");
    }

    #[test]
    fn an_effect_of_0_days_is_refused() {
        for effect in [
            hearth_after(-1, 0),
            income_for(-5, 0),
            away(0, AwayReason::Nursing, 0),
        ] {
            let field = refused_field(|events| events[1].choices[1].effects = vec![effect]);
            assert_eq!(field, "fever-on-a-terrace.days");
        }
    }

    #[test]
    fn an_event_lasts_as_long_as_its_longest_choice() {
        let data = HomeData::builtin().unwrap();
        for (id, days) in [
            ("proof-hall-failure", 0),
            ("fever-on-a-terrace", 5),
            ("mist-net-tear", 10),
            ("lantern-bloom", 3),
            ("cracked-arcade", 10),
        ] {
            assert_eq!(event(&data, id).unwrap().longest_effect_days(), days);
        }
    }

    #[test]
    fn an_effect_on_a_pick_the_choice_does_not_ask_for_is_refused() {
        let bench = refused_field(|events| events[1].choices[1].needs = ChoiceNeeds::Nothing);
        assert_eq!(bench, "fever-on-a-terrace.needs");
        let project = refused_field(|events| events[4].choices[0].needs = ChoiceNeeds::Bench);
        assert_eq!(project, "old-script-found.needs");
    }

    #[test]
    fn the_first_broken_rule_is_named_before_the_first_broken_event() {
        let field = refused_field(|events| {
            events[0].choices.truncate(1);
            events[4].choices.clear();
        });
        assert_eq!(field, "old-script-found.choices");
    }

    #[test]
    fn a_new_home_has_no_pending_effect_and_no_event_answered() {
        let sim = testkit::home();
        assert!(sim.ledger().pending.is_empty() && sim.ledger().events_done.is_empty());
    }

    /// Day 16 after a Carried Weighing for `say`: Bench 1 readies the first locked use and
    /// Bench 2 keeps its Mending nets round (H6).
    fn covenant_day16(say: Area) -> HomeSim {
        let mut sim = testkit::home();
        let carried = testkit::report(
            Some(Faction::Tidewardens),
            EndReason::CommandCore,
            (600, 300),
            (0, 2),
            (1, 3),
            (180, 120),
        );
        testkit::to_covenant(&mut sim, say, carried);
        put_to_work(&mut sim, BENCH_1);
        sim
    }

    /// Puts `bench`, when it is free, on the first job its hall offers, the second topic left
    /// alone.
    fn put_to_work(sim: &mut HomeSim, bench: BenchId) {
        if sim.ledger().benches[usize::from(bench.0)].project.is_some() {
            return;
        }
        let mut offers = sim.offers(bench).into_iter();
        let job = offers.find(|job| !matches!(job, JobChoice::Research { .. }));
        let job = job.expect("the hall offers a free Bench a job");
        act_accepted(sim, HomeAction::Assign { bench, job });
    }

    /// The eve of event `id` with both Benches at work. Bench 1's hall mends no nets (R-HALL) and
    /// has two uses to ready in all, so it takes the second only now.
    fn on_the_eve_of(say: Area, id: &str) -> HomeSim {
        let mut sim = covenant_day16(say);
        work_to_the_eve_of(&mut sim, id);
        sim
    }

    fn day_of(sim: &HomeSim, id: &str) -> Day {
        sim.schedule().day_of(id).expect("an event of this Month")
    }

    fn work_to_the_eve_of(sim: &mut HomeSim, id: &str) {
        let event_day = day_of(sim, id);
        for day in 17..event_day {
            run_quietly_to_tick(sim, dawn_of(day) + 1);
            put_to_work(sim, BENCH_2);
        }
        put_to_work(sim, BENCH_1);
    }

    /// Runs from the eve of event `id` to the card that its own dawn opens.
    fn meet_the_card(sim: &mut HomeSim, id: &str) {
        let event_day = day_of(sim, id);
        run_to_dawn(sim, event_day);
        run_to_block(sim, 1);
        assert_eq!(sim.ledger().prompts.last(), Some(&card(id)));
    }

    fn at_event(say: Area, id: &str) -> HomeSim {
        let mut sim = on_the_eve_of(say, id);
        meet_the_card(&mut sim, id);
        sim
    }

    fn at_event_with_no_job(say: Area, id: &str) -> HomeSim {
        let mut sim = on_the_eve_of(say, id);
        for bench in [BENCH_1, BENCH_2] {
            act_accepted(&mut sim, HomeAction::Stop { bench });
        }
        meet_the_card(&mut sim, id);
        sim
    }

    /// What every step before tick `until` raises, each with the tick of its step. The event cards
    /// get their quiet answer between the steps.
    fn raised_until(sim: &mut HomeSim, until: HomeTick) -> Vec<(HomeTick, HomeEvent)> {
        let mut raised = vec![];
        while sim.tick() < until {
            let tick = sim.tick();
            raised.extend(act_nothing(sim).into_iter().map(|event| (tick, event)));
            answer_quietly(sim);
        }
        raised
    }

    /// The events the dawns open before tick `until`, each with the tick of its dawn step.
    fn opened_ticks_until(sim: &mut HomeSim, until: HomeTick) -> Vec<(HomeTick, String)> {
        let raised = raised_until(sim, until).into_iter();
        let opened = raised.filter_map(|(tick, event)| match event {
            HomeEvent::EventOpened { id } => Some((tick, id)),
            _ => None,
        });
        opened.collect()
    }

    fn opened_at(openings: &[(HomeTick, &str)]) -> Vec<(HomeTick, String)> {
        let openings = openings.iter();
        openings.map(|&(tick, id)| (tick, id.to_owned())).collect()
    }

    /// The same home, on the same day, with its data changed by `edit`.
    fn with_data(sim: &HomeSim, edit: impl FnOnce(&mut HomeData)) -> HomeSim {
        let mut data = sim.data().clone();
        edit(&mut data);
        testkit::from_state(data, sim.setup().clone(), testkit::state_of(sim))
    }

    /// The same home, on the same day, with each event moved to its day in `days`.
    fn with_event_days(sim: &HomeSim, days: [Day; 5]) -> HomeSim {
        with_data(sim, |data| {
            let written = data.event_plan.written.get_mut(&1).unwrap();
            for (event, day) in written.iter_mut().zip(days) {
                event.day = day;
            }
        })
    }

    #[test]
    fn the_five_events_open_at_the_dawns_of_days_19_24_30_38_and_42() {
        let mut sim = covenant_day16(Area::People);
        let opened = opened_ticks_until(&mut sim, dawn_of(43));
        assert_eq!(
            opened,
            opened_at(&[
                (dawn_of(19), "proof-hall-failure"),
                (dawn_of(24), "fever-on-a-terrace"),
                (dawn_of(30), "mist-net-tear"),
                (dawn_of(38), "lantern-bloom"),
                (dawn_of(42), "old-script-found"),
            ])
        ); // V2 L1570 to L1576
    }

    #[test]
    fn with_the_playtest_remedy_days_the_events_open_on_18_21_25_29_and_33() {
        let mut sim = with_event_days(&covenant_day16(Area::People), [18, 21, 25, 29, 33]);
        let opened = opened_ticks_until(&mut sim, dawn_of(43));
        assert_eq!(
            opened,
            opened_at(&[
                (dawn_of(18), "proof-hall-failure"),
                (dawn_of(21), "fever-on-a-terrace"),
                (dawn_of(25), "mist-net-tear"),
                (dawn_of(29), "lantern-bloom"),
                (dawn_of(33), "old-script-found"),
            ])
        ); // V2 L1612
    }

    #[test]
    fn an_open_event_holds_the_clock() {
        let mut sim = at_event(Area::People, "proof-hall-failure");
        assert!(sim.blocked());
        assert_eq!(sim.tick(), dawn_of(19) + 1);
        let held = sim.state_hash();
        for _ in 0..10 {
            assert_eq!(act_nothing(&mut sim), []);
        }
        assert_eq!((sim.tick(), sim.state_hash()), (dawn_of(19) + 1, held));

        let pay = answer_action("proof-hall-failure", "pay", None, None);
        act_accepted(&mut sim, pay);
        assert_eq!(sim.tick(), dawn_of(19) + 2);
    }

    #[test]
    fn run_to_close_answers_the_event_cards_quietly() {
        let mut sim = covenant_day16(Area::People);
        testkit::run_to_close(&mut sim);
        assert!(sim.ledger().prompts.contains(&Prompt::Close));
        let quiet = [
            ("proof-hall-failure", "pay"),
            ("fever-on-a-terrace", "courier"),
            ("mist-net-tear", "leave"),
            ("lantern-bloom", "pass"),
            ("old-script-found", "give"),
        ];
        let quiet = quiet.map(|(id, choice)| (id.to_owned(), choice.to_owned()));
        assert_eq!(sim.ledger().events_done, quiet);
    }

    #[test]
    #[should_panic(expected = "proof-hall-failure")]
    fn a_refused_quiet_answer_names_its_event() {
        let mut sim = at_event(Area::People, "proof-hall-failure");
        sim.state_mut().ledger.aether = 0;
        run_quietly_to_dawn(&mut sim, 20);
    }

    /// `events.ron` may put no event on the Echo's day, so only changed data shows this order.
    #[test]
    fn an_event_opens_before_the_echo_of_the_same_dawn() {
        let event_days = [ECHO_DAY, 24, 30, 38, 42];
        let mut sim = with_event_days(&covenant_day16(Area::People), event_days);
        run_quietly_to_dawn(&mut sim, ECHO_DAY);
        let events = act_nothing(&mut sim);
        let place = |wanted| events.iter().position(|event| *event == wanted);
        let id = "proof-hall-failure".to_owned();
        let event_at = place(HomeEvent::EventOpened { id });
        let echo_at = place(HomeEvent::EchoFired);
        assert!(event_at.is_some() && event_at < echo_at, "{events:?}");
    }

    fn answer_action(
        id: &str,
        choice: &str,
        bench: Option<BenchId>,
        project: Option<ProjectId>,
    ) -> HomeAction {
        HomeAction::AnswerEvent {
            id: id.into(),
            choice: choice.into(),
            bench,
            project,
        }
    }

    /// What `action` is refused with at the current tick; the clock stays, so the state hash
    /// moves only if the action changed something.
    fn refusal_held(sim: &mut HomeSim, action: HomeAction) -> Option<HomeRefusal> {
        let tick = sim.tick();
        sim.apply_held(&[HomeCommand { tick, action }]);
        testkit::refusal(sim.events())
    }

    fn assert_refused_unchanged(sim: &mut HomeSim, action: HomeAction, reason: HomeRefusal) {
        let hash_before = sim.state_hash();
        assert_eq!(refusal_held(sim, action), Some(reason));
        assert_eq!(sim.state_hash(), hash_before);
    }

    fn project_on(sim: &HomeSim, bench: BenchId) -> ProjectId {
        let project = sim.ledger().benches[usize::from(bench.0)].project;
        project.expect("a Bench at work")
    }

    fn done(sim: &HomeSim, project: ProjectId) -> BenchDays {
        sim.ledger().projects[&project].done
    }

    #[test]
    fn paying_for_the_proof_hall_costs_30_aether() {
        let mut sim = at_event(Area::People, "proof-hall-failure");
        let before = sim.ledger().aether;
        act_accepted(
            &mut sim,
            answer_action("proof-hall-failure", "pay", None, None),
        );
        assert_eq!(before - sim.ledger().aether, aether(30)); // V2 L1570
    }

    #[test]
    fn losing_days_takes_2_bench_days_from_the_job_with_most_progress() {
        let mut sim = at_event(Area::People, "proof-hall-failure");
        let leading = most_progress(sim.ledger()).unwrap();
        let before = done(&sim, leading);
        act_accepted(
            &mut sim,
            answer_action("proof-hall-failure", "lose-days", None, None),
        );
        assert_eq!(done(&sim, leading), before - 2); // V2 L1570
    }

    #[test]
    fn the_courier_costs_40_aether() {
        let mut sim = at_event(Area::People, "fever-on-a-terrace");
        let before = sim.ledger().aether;
        act_accepted(
            &mut sim,
            answer_action("fever-on-a-terrace", "courier", None, None),
        );
        assert_eq!(before - sim.ledger().aether, aether(40)); // V2 L1571
    }

    #[test]
    fn the_old_script_gives_2_bench_days_to_the_picked_job() {
        let mut sim = at_event(Area::People, "old-script-found");
        let (other, picked) = (project_on(&sim, BENCH_1), project_on(&sim, BENCH_2));
        let (other_before, picked_before) = (done(&sim, other), done(&sim, picked));
        act_accepted(
            &mut sim,
            answer_action("old-script-found", "give", None, Some(picked)),
        );
        assert_eq!(done(&sim, picked), picked_before + 2); // V2 L1576
        assert_eq!(done(&sim, other), other_before);
    }

    /// Day 16 with Bench 1's job, Ready `PLA-2c.Planet`, given its last 2 bench-days by the old
    /// script and then stopped.
    fn stopped_with_all_its_days() -> (HomeSim, ProjectId) {
        let mut sim = covenant_day16(Area::People);
        let given = project_on(&sim, BENCH_1);
        let project = running_project(&mut sim.state_mut().ledger, given);
        project.done = project.needed - 2;
        testkit::open_event(&mut sim, "old-script-found");
        act_accepted(
            &mut sim,
            answer_action("old-script-found", "give", None, Some(given)),
        );
        act_accepted(&mut sim, HomeAction::Stop { bench: BENCH_1 });
        assert_paused_with_all_its_days(&sim, given);
        (sim, given)
    }

    fn assert_paused_with_all_its_days(sim: &HomeSim, project: ProjectId) {
        let project = &sim.ledger().projects[&project];
        assert_eq!((project.bench, project.done), (None, project.needed));
    }

    fn ready_on_bench_1(sim: &mut HomeSim, use_id: &str) {
        let job = JobChoice::ReadyUse {
            use_id: use_id.into(),
        };
        let bench = BENCH_1;
        act_accepted(sim, HomeAction::Assign { bench, job });
    }

    /// How often `project` is done in the dusk step of `day`.
    fn times_done_at_dusk(sim: &mut HomeSim, day: Day, project: ProjectId) -> usize {
        run_to_tick(sim, dusk_of(day));
        let events = act_nothing(sim);
        let finished = events.iter().filter_map(|event| match event {
            HomeEvent::ProjectDone { project, .. } => Some(*project),
            _ => None,
        });
        finished.filter(|id| *id == project).count()
    }

    #[test]
    fn a_stopped_job_given_all_its_days_stays_paused_at_dusk() {
        let (mut sim, given) = stopped_with_all_its_days();
        assert_eq!(times_done_at_dusk(&mut sim, 16, given), 0);
        assert_paused_with_all_its_days(&sim, given);
    }

    #[test]
    fn a_stopped_job_given_all_its_days_finishes_once_when_it_is_back_on_a_bench() {
        let (mut sim, given) = stopped_with_all_its_days();
        assert_eq!(times_done_at_dusk(&mut sim, 16, given), 0);
        ready_on_bench_1(&mut sim, "PLA-2c.Planet");
        assert_eq!(project_on(&sim, BENCH_1), given);
        assert_eq!(times_done_at_dusk(&mut sim, 17, given), 1);
        assert!(
            sim.events()
                .contains(&HomeEvent::BenchFree { bench: BENCH_1 })
        );
        assert_eq!(sim.ledger().benches[0].project, None);
        assert!(sim.ledger().readied.contains("PLA-2c.Planet"));
        assert_eq!(times_done_at_dusk(&mut sim, 18, given), 0);
    }

    #[test]
    fn a_job_given_all_its_days_waits_while_its_bench_does_another() {
        let (mut sim, given) = stopped_with_all_its_days();
        ready_on_bench_1(&mut sim, "PLA-2c.Science");
        let other = project_on(&sim, BENCH_1);
        assert_eq!(times_done_at_dusk(&mut sim, 16, given), 0);
        assert_eq!(done(&sim, other), 1);
        assert_paused_with_all_its_days(&sim, given);
    }

    #[test]
    fn with_no_job_running_losing_days_costs_nothing() {
        let mut sim = at_event_with_no_job(Area::People, "proof-hall-failure");
        let before = sim.ledger().projects.clone();
        act_accepted(
            &mut sim,
            answer_action("proof-hall-failure", "lose-days", None, None),
        );
        assert_eq!(sim.ledger().projects, before);
    }

    #[test]
    fn old_script_with_no_job_running_is_filed_in_the_roots() {
        let mut sim = at_event_with_no_job(Area::People, "old-script-found");
        let before = sim.ledger().projects.clone();
        act_accepted(
            &mut sim,
            answer_action("old-script-found", "give", None, None),
        );
        let answered = HomeEvent::EventAnswered {
            id: "old-script-found".into(),
            choice: "give".into(),
        };
        assert_eq!(sim.events(), [answered]);
        let filed = ("old-script-found".to_owned(), "give".to_owned());
        assert_eq!(sim.ledger().events_done.last(), Some(&filed));
        assert_eq!(sim.ledger().projects, before);
    }

    #[test]
    fn the_tie_for_most_progress_goes_to_bench_1() {
        let mut sim = at_event(Area::People, "proof-hall-failure");
        let (first, second) = (project_on(&sim, BENCH_1), project_on(&sim, BENCH_2));
        assert!(first > second, "the lower ProjectId must not decide");
        let ledger = &mut sim.state_mut().ledger;
        running_project(ledger, first).done = 4;
        running_project(ledger, second).done = 4;
        assert_eq!(most_progress(sim.ledger()), Some(first));
    }

    #[test]
    fn a_choice_the_purse_cannot_pay_is_refused_and_changes_nothing() {
        let funded = at_event(Area::People, "proof-hall-failure");
        let mut sim = testkit::with_purse(&funded, aether(20));
        assert_refused_unchanged(
            &mut sim,
            answer_action("proof-hall-failure", "pay", None, None),
            HomeRefusal::NotEnoughAether,
        );
        act_accepted(
            &mut sim,
            answer_action("proof-hall-failure", "lose-days", None, None),
        );
    }

    #[test]
    fn answering_a_closed_event_is_refused_unknown_event() {
        let mut sim = at_event(Area::People, "proof-hall-failure");
        let lose_days = answer_action("proof-hall-failure", "lose-days", None, None);
        assert_eq!(refusal_held(&mut sim, lose_days.clone()), None);
        assert!(!sim.blocked());
        assert_refused_unchanged(&mut sim, lose_days, HomeRefusal::UnknownEvent);
    }

    #[test]
    fn a_bad_choice_is_refused() {
        let mut sim = at_event(Area::People, "proof-hall-failure");
        assert_refused_unchanged(
            &mut sim,
            answer_action("proof-hall-failure", "fly", None, None),
            HomeRefusal::BadChoice,
        );
    }

    #[test]
    fn old_script_with_a_job_running_needs_a_project() {
        let mut sim = on_the_eve_of(Area::People, "old-script-found");
        let paused = project_on(&sim, BENCH_1);
        act_accepted(&mut sim, HomeAction::Stop { bench: BENCH_1 });
        meet_the_card(&mut sim, "old-script-found");
        let give = |project| answer_action("old-script-found", "give", None, project);
        assert_refused_unchanged(&mut sim, give(None), HomeRefusal::NeedsProject);
        assert_refused_unchanged(&mut sim, give(Some(paused)), HomeRefusal::UnknownProject);
    }

    #[test]
    fn an_open_event_card_refuses_other_actions_as_blocked() {
        let mut sim = at_event(Area::People, "proof-hall-failure");
        let (tick, hash) = (sim.tick(), sim.state_hash());
        let assign = HomeAction::Assign {
            bench: BENCH_2,
            job: JobChoice::MendingNets,
        };
        let events = act(&mut sim, assign);
        assert_eq!(testkit::refusal(&events), Some(HomeRefusal::Blocked));
        assert_eq!((sim.tick(), sim.state_hash()), (tick, hash));
    }

    #[test]
    fn answering_an_event_while_another_prompt_blocks_is_refused_as_blocked() {
        let mut sim = testkit::home();
        act_nothing(&mut sim);
        assert_eq!(sim.ledger().prompts, [Prompt::StartCard]);
        assert_refused_unchanged(
            &mut sim,
            answer_action("proof-hall-failure", "pay", None, None),
            HomeRefusal::Blocked,
        );
    }

    /// Nursing: 3 days away, unpaid (V2 L1571).
    fn nurse(bench: BenchId) -> HomeAction {
        answer_action("fever-on-a-terrace", "nurse", Some(bench), None)
    }

    /// The lantern nets: 3 days away, paid 45 Aether on return (V2 L1575).
    fn lantern_nets(bench: BenchId) -> HomeAction {
        answer_action("lantern-bloom", "nets", Some(bench), None)
    }

    /// The Benches that `events` bring back, with what each is paid.
    fn benches_back(events: &[HomeEvent]) -> Vec<(BenchId, Aether60)> {
        let returns = events.iter().filter_map(|event| match event {
            HomeEvent::BenchBack { bench, paid } => Some((*bench, *paid)),
            _ => None,
        });
        returns.collect()
    }

    fn banked_at_dusk(events: &[HomeEvent]) -> Aether60 {
        let banked = events.iter().filter_map(|event| match event {
            HomeEvent::Dusk { banked } => Some(*banked),
            _ => None,
        });
        banked.sum()
    }

    fn projected_end(sim: &HomeSim, project: ProjectId) -> Option<Day> {
        docket::projected_end(&testkit::state_of(sim), sim.data(), project)
    }

    #[test]
    fn nursing_sends_the_picked_bench_away_for_3_days_and_its_job_loses_3_bench_days() {
        let mut sim = at_event(Area::People, "fever-on-a-terrace");
        let job = project_on(&sim, BENCH_2);
        let before = done(&sim, job);
        act_accepted(&mut sim, nurse(BENCH_2));
        let sent = HomeEvent::BenchAway {
            bench: BENCH_2,
            back_on: 27,
        };
        assert!(sim.events().contains(&sent));
        run_to_dawn(&mut sim, 27);
        assert_eq!(done(&sim, job), before); // dusks 24, 25 and 26 give nothing (V2 L1571)
        assert_eq!(benches_back(&act_nothing(&mut sim)), [(BENCH_2, 0)]);
        assert_eq!(project_on(&sim, BENCH_2), job);
        run_to_dawn(&mut sim, 28);
        assert_eq!(done(&sim, job), before + 1);
    }

    #[test]
    fn mending_the_net_costs_20_aether_and_2_bench_days() {
        let mut sim = at_event(Area::People, "mist-net-tear");
        let job = project_on(&sim, BENCH_2);
        let (days_before, purse_before) = (done(&sim, job), sim.ledger().aether);
        act_accepted(
            &mut sim,
            answer_action("mist-net-tear", "mend", Some(BENCH_2), None),
        );
        assert_eq!(purse_before - sim.ledger().aether, aether(20)); // V2 L1572
        run_to_dawn(&mut sim, 32);
        assert_eq!(done(&sim, job), days_before);
        assert_eq!(benches_back(&act_nothing(&mut sim)), [(BENCH_2, 0)]);
    }

    #[test]
    fn the_lantern_nets_cost_3_bench_days_and_pay_45_aether_on_the_dawn_the_bench_returns() {
        let mut sim = at_event(Area::People, "lantern-bloom");
        let job = project_on(&sim, BENCH_2);
        let days_before = done(&sim, job);
        act_accepted(&mut sim, lantern_nets(BENCH_2));
        run_to_dawn(&mut sim, 41);
        assert_eq!(done(&sim, job), days_before);
        let purse_before = sim.ledger().aether;
        act_nothing(&mut sim);
        assert_eq!(sim.ledger().aether - purse_before, aether(45)); // V2 L1575, H12
    }

    #[test]
    fn letting_the_bloom_pass_changes_nothing() {
        let mut sim = at_event(Area::People, "lantern-bloom");
        let mut expected = sim.ledger().clone();
        expected.prompts.retain(|p| *p != card("lantern-bloom"));
        let answered = ("lantern-bloom".to_owned(), "pass".to_owned());
        expected.events_done.push(answered);
        act_accepted(&mut sim, answer_action("lantern-bloom", "pass", None, None));
        assert_eq!(*sim.ledger(), expected);
    }

    #[test]
    fn an_away_bench_cannot_be_assigned() {
        let mut sim = at_event(Area::People, "fever-on-a-terrace");
        act_accepted(&mut sim, nurse(BENCH_2));
        let assign = HomeAction::Assign {
            bench: BENCH_2,
            job: JobChoice::MendingNets,
        };
        assert_refused_unchanged(&mut sim, assign, HomeRefusal::BenchAway);
    }

    #[test]
    fn an_away_bench_cannot_be_sent_again() {
        let mut sim = at_event(Area::People, "fever-on-a-terrace");
        act_accepted(&mut sim, nurse(BENCH_2));
        run_to_dawn(&mut sim, 25);
        act_nothing(&mut sim);
        testkit::open_event(&mut sim, "lantern-bloom");
        assert_refused_unchanged(&mut sim, lantern_nets(BENCH_2), HomeRefusal::BenchAway);
    }

    #[test]
    fn a_job_on_an_away_bench_does_not_finish_while_away() {
        let mut sim = at_event(Area::People, "fever-on-a-terrace");
        let job = project_on(&sim, BENCH_2);
        let project = running_project(&mut sim.state_mut().ledger, job);
        project.done = project.needed - 1;
        act_accepted(&mut sim, nurse(BENCH_2));
        for day in 24..=26 {
            assert_eq!(times_done_at_dusk(&mut sim, day, job), 0, "day {day}");
        }
        assert_eq!(times_done_at_dusk(&mut sim, 27, job), 1);
    }

    #[test]
    fn a_job_given_its_last_days_on_an_away_bench_finishes_at_the_dusk_of_the_return_day() {
        let mut sim = at_event(Area::People, "fever-on-a-terrace");
        let job = project_on(&sim, BENCH_2);
        let project = running_project(&mut sim.state_mut().ledger, job);
        project.done = project.needed - 2;
        act_accepted(&mut sim, nurse(BENCH_2));
        testkit::open_event(&mut sim, "old-script-found");
        act_accepted(
            &mut sim,
            answer_action("old-script-found", "give", None, Some(job)),
        );
        assert_eq!(done(&sim, job), sim.ledger().projects[&job].needed);
        for day in 24..=26 {
            assert_eq!(projected_end(&sim, job), Some(27), "day {day}");
            assert_eq!(times_done_at_dusk(&mut sim, day, job), 0, "day {day}");
        }
        assert_eq!(projected_end(&sim, job), Some(27));
        assert_eq!(times_done_at_dusk(&mut sim, 27, job), 1);
    }

    /// The same home read back from the text of its save file.
    fn reloaded(sim: &HomeSim) -> HomeSim {
        let save = ron::from_str(&save_text(&sim.save())).unwrap();
        HomeSim::from_save(sim.data().clone(), save, sim.pack().cloned()).unwrap()
    }

    #[test]
    fn a_save_at_an_open_event_card_reloads_to_the_same_hash_and_card() {
        let sim = at_event(Area::People, "fever-on-a-terrace");
        let mut again = reloaded(&sim);
        assert_eq!(again.state_hash(), sim.state_hash());
        assert_eq!(again.ledger().prompts, [card("fever-on-a-terrace")]);
        act_nothing(&mut again);
        assert_eq!(
            (again.tick(), again.state_hash()),
            (sim.tick(), sim.state_hash()),
            "the card holds the clock"
        );
    }

    #[test]
    fn a_bench_away_over_a_reload_returns_and_is_paid_once() {
        let mut sim = at_event(Area::People, "lantern-bloom");
        act_accepted(&mut sim, lantern_nets(BENCH_2));
        run_to_dawn(&mut sim, 39);
        act_nothing(&mut sim);
        let mut sim = reloaded(&sim);
        let purse_before = sim.ledger().aether;
        let (mut returns, mut banked) = (vec![], 0);
        while sim.tick() < dawn_of(42) {
            let events = act_nothing(&mut sim);
            returns.extend(benches_back(&events));
            banked += banked_at_dusk(&events);
        }
        assert_eq!(returns, [(BENCH_2, aether(45))]);
        assert_eq!(sim.ledger().aether - purse_before, banked + aether(45));
    }

    /// Runs to the dawn of day 41, which brings Bench 2 back from the lantern nets of day 38 with
    /// its pay and no job.
    fn assert_bench_2_comes_back_idle_and_paid(sim: &mut HomeSim) {
        run_to_dawn(sim, 41);
        let purse_before = sim.ledger().aether;
        assert_eq!(benches_back(&act_nothing(sim)), [(BENCH_2, aether(45))]);
        assert_eq!(sim.ledger().aether - purse_before, aether(45));
        let idle = Bench {
            id: BENCH_2,
            project: None,
            away: None,
        };
        assert_eq!(sim.ledger().benches[1], idle);
        assert!(!sim.offers(BENCH_2).is_empty());
    }

    #[test]
    fn stopping_the_job_of_an_away_bench_pauses_it_and_the_bench_still_comes_back() {
        let mut sim = at_event(Area::People, "lantern-bloom");
        let job = project_on(&sim, BENCH_2);
        let days_before = done(&sim, job);
        act_accepted(&mut sim, lantern_nets(BENCH_2));
        act_accepted(&mut sim, HomeAction::Stop { bench: BENCH_2 });
        assert_bench_2_comes_back_idle_and_paid(&mut sim);
        let paused = &sim.ledger().projects[&job];
        assert_eq!((paused.bench, paused.done), (None, days_before));
    }

    #[test]
    fn a_bench_sent_away_with_no_job_comes_back_idle_and_is_paid() {
        let mut sim = at_event_with_no_job(Area::People, "lantern-bloom");
        act_accepted(&mut sim, lantern_nets(BENCH_2));
        assert_bench_2_comes_back_idle_and_paid(&mut sim);
    }

    #[test]
    fn two_benches_due_on_the_same_dawn_both_come_back_bench_1_first() {
        let mut sim = at_event(Area::People, "fever-on-a-terrace");
        act_accepted(&mut sim, nurse(BENCH_2));
        testkit::open_event(&mut sim, "lantern-bloom");
        act_accepted(&mut sim, lantern_nets(BENCH_1));
        run_to_dawn(&mut sim, 27);
        assert_eq!(
            benches_back(&act_nothing(&mut sim)),
            [(BENCH_1, aether(45)), (BENCH_2, 0)]
        );
    }

    #[test]
    fn a_bench_comes_back_before_the_echo() {
        let mut sim = covenant_day16(Area::People);
        run_quietly_to_dawn(&mut sim, ECHO_DAY - 3);
        act_nothing(&mut sim);
        testkit::open_event(&mut sim, "fever-on-a-terrace");
        act_accepted(&mut sim, nurse(BENCH_2));
        run_to_dawn(&mut sim, ECHO_DAY);
        let events = act_nothing(&mut sim);
        let back = HomeEvent::BenchBack {
            bench: BENCH_2,
            paid: 0,
        };
        let back_at = events.iter().position(|event| *event == back);
        let echo_at = events
            .iter()
            .position(|event| *event == HomeEvent::EchoFired);
        assert!(back_at.is_some() && back_at < echo_at, "{events:?}");
    }

    fn leave_the_net() -> HomeAction {
        answer_action("mist-net-tear", "leave", None, None)
    }

    /// Day 30 with the mist-net left torn. After a Science Say no Echo moves Hearth.
    fn net_left_torn() -> HomeSim {
        let mut sim = at_event(Area::Science, "mist-net-tear");
        act_accepted(&mut sim, leave_the_net());
        sim
    }

    fn answered(id: &str, choice: &str) -> Cause {
        Cause::Event {
            id: id.into(),
            choice: choice.into(),
        }
    }

    fn hearth_moved(day: Day, delta: i32, cause: Cause) -> CauseLine {
        CauseLine {
            day,
            measure: Measure::Hearth,
            delta,
            cause,
        }
    }

    /// Hearth given back at the dawn of day 40 (V2 L1572, H12).
    fn hearth_given_back() -> CauseLine {
        let id = "mist-net-tear".into();
        hearth_moved(40, 1, Cause::EventEnded { id })
    }

    fn measure_moves(events: &[HomeEvent]) -> Vec<CauseLine> {
        let moves = events.iter().filter_map(|event| match event {
            HomeEvent::MeasureMoved(line) => Some(line.clone()),
            _ => None,
        });
        moves.collect()
    }

    fn purse_rise_at_dusk(sim: &mut HomeSim, day: Day) -> Aether60 {
        run_quietly_to_tick(sim, dusk_of(day));
        let before = sim.ledger().aether;
        act_nothing(sim);
        sim.ledger().aether - before
    }

    #[test]
    fn doing_nothing_about_the_fever_costs_1_hearth_on_day_29() {
        let mut sim = at_event(Area::People, "fever-on-a-terrace");
        act_accepted(
            &mut sim,
            answer_action("fever-on-a-terrace", "nothing", None, None),
        );
        let hearth = sim.ledger().measures.hearth;
        run_to_dawn(&mut sim, 29);
        assert_eq!(sim.ledger().measures.hearth, hearth);
        let moves = measure_moves(&act_nothing(&mut sim));
        let cause = answered("fever-on-a-terrace", "nothing");
        assert_eq!(moves, [hearth_moved(29, -1, cause)]); // V2 L1571
        assert_eq!(sim.ledger().measures.hearth, hearth - 1);
        assert_eq!(sim.ledger().pending, []);
    }

    #[test]
    fn leaving_the_net_costs_1_hearth_until_day_40_and_5_aether_a_day_until_then() {
        let mut sim = at_event(Area::Science, "mist-net-tear");
        let (hearth, income) = (sim.ledger().measures.hearth, sim.income_per_day());
        let hearth_and_income =
            |sim: &HomeSim| (sim.ledger().measures.hearth, sim.income_per_day());
        let torn = (hearth - 1, income - aether(5)); // V2 L1572, H12
        act_accepted(&mut sim, leave_the_net());
        let cause = answered("mist-net-tear", "leave");
        assert_eq!(measure_moves(sim.events()), [hearth_moved(30, -1, cause)]);
        assert_eq!(hearth_and_income(&sim), torn);
        assert_eq!(purse_rise_at_dusk(&mut sim, 35), income - aether(5));
        run_quietly_to_dawn(&mut sim, 40);
        assert_eq!(hearth_and_income(&sim), torn);
        let moves = measure_moves(&act_nothing(&mut sim));
        assert_eq!(moves, [hearth_given_back()]);
        assert_eq!(hearth_and_income(&sim), (hearth, income));
        assert_eq!(sim.ledger().pending, []);
    }

    #[test]
    fn the_last_dusk_without_the_5_aether_is_day_39s() {
        let mut sim = net_left_torn();
        let purse_39 = purse_rise_at_dusk(&mut sim, 39);
        let income_39 = sim.income_per_day();
        let purse_40 = purse_rise_at_dusk(&mut sim, 40);
        let income_40 = sim.income_per_day();
        assert_eq!((purse_39, purse_40), (income_39, income_40));
        assert_eq!(income_40 - income_39, aether(5));
    }

    #[test]
    fn the_hearth_given_back_is_what_was_taken() {
        let mut sim = at_event(Area::Science, "mist-net-tear");
        let no_hearth = Measures {
            hearth: 0,
            ..sim.ledger().measures
        };
        testkit::set_measures(&mut sim, no_hearth);
        act_accepted(&mut sim, leave_the_net());
        assert_eq!(measure_moves(sim.events()), []);
        let income_only = Pending::Income {
            until_day: 40,
            aether_per_day: -5,
            id: "mist-net-tear".into(),
        };
        assert_eq!(sim.ledger().pending, [income_only]);
        run_quietly_to_dawn(&mut sim, 40);
        assert_eq!(measure_moves(&act_nothing(&mut sim)), []);
        assert_eq!(sim.ledger().measures, no_hearth);
    }

    #[test]
    fn pending_effects_survive_a_save_and_reload() {
        let mut sim = net_left_torn();
        run_to_dawn(&mut sim, 33);
        act_nothing(&mut sim);
        let saved = sim.ledger().pending.clone();
        assert_eq!(saved.len(), 2);
        let mut sim = reloaded(&sim);
        assert_eq!(sim.ledger().pending, saved);
        let torn_income = sim.income_per_day();
        let mut moves = vec![];
        while sim.tick() < dawn_of(42) {
            moves.extend(measure_moves(&act_nothing(&mut sim)));
            answer_quietly(&mut sim);
        }
        assert_eq!(moves, [hearth_given_back()]);
        assert_eq!(sim.income_per_day(), torn_income + aether(5));
    }

    /// The same home where letting the bloom pass costs 3 Aether on day 38 alone.
    fn with_a_costly_bloom(sim: &HomeSim) -> HomeSim {
        with_data(sim, |data| {
            let bloom = data.events.iter_mut().find(|e| e.id == "lantern-bloom");
            let choices = &mut bloom.unwrap().choices;
            let pass = choices.iter_mut().find(|choice| choice.id == "pass");
            pass.unwrap().effects = vec![income_for(-3, 1)];
            assert_eq!(validate_events(&data.events), Ok(()));
        })
    }

    #[test]
    fn two_events_hold_income_at_once_and_each_ends_on_its_own_day() {
        let before = at_event(Area::Science, "mist-net-tear");
        let mut sim = with_a_costly_bloom(&before);
        let income = sim.income_per_day();
        act_accepted(&mut sim, leave_the_net());
        run_to_dawn(&mut sim, 38);
        act_nothing(&mut sim);
        act_accepted(&mut sim, answer_action("lantern-bloom", "pass", None, None));
        for (day, held) in [(38, 8), (39, 5), (40, 0)] {
            let rise = purse_rise_at_dusk(&mut sim, day);
            assert_eq!(rise, income - aether(held), "day {day}");
            assert_eq!(sim.income_per_day(), rise, "day {day}");
        }
    }

    #[test]
    fn a_pending_effect_comes_before_a_bench_comes_back() {
        let mut sim = at_event(Area::People, "fever-on-a-terrace");
        act_accepted(
            &mut sim,
            answer_action("fever-on-a-terrace", "nothing", None, None),
        );
        run_to_dawn(&mut sim, 26);
        act_nothing(&mut sim);
        testkit::open_event(&mut sim, "fever-on-a-terrace");
        act_accepted(&mut sim, nurse(BENCH_2));
        run_to_dawn(&mut sim, 29);
        let events = act_nothing(&mut sim);
        let moved_at = events
            .iter()
            .position(|event| matches!(event, HomeEvent::MeasureMoved(_)));
        let back_at = events
            .iter()
            .position(|event| matches!(event, HomeEvent::BenchBack { .. }));
        assert!(moved_at.is_some() && moved_at < back_at, "{events:?}");
    }

    /// Day 16 after a People Say the Tidewardens win close: Open Almanac queues the Echo, and
    /// Shorten puts the lamp out on day 31, before it.
    fn shortened_people_covenant() -> HomeSim {
        let mut sim = testkit::home();
        let won_close = testkit::close(Faction::Tidewardens);
        testkit::to_covenant(&mut sim, Area::People, won_close);
        sim
    }

    /// The shortened covenant at the dawn of day 35, the cards of the days before it answered.
    fn before_the_echo() -> HomeSim {
        let mut sim = shortened_people_covenant();
        run_quietly_to_dawn(&mut sim, ECHO_DAY);
        sim
    }

    fn answered_ids(sim: &HomeSim) -> Vec<&str> {
        let answered = sim.ledger().events_done.iter();
        answered.map(|(id, _)| id.as_str()).collect()
    }

    #[test]
    fn the_echo_fires_on_day_35_after_a_shortened_covenant_with_the_events_answered() {
        let mut sim = before_the_echo();
        assert_eq!(
            answered_ids(&sim),
            ["proof-hall-failure", "fever-on-a-terrace", "mist-net-tear"]
        );
        let hearth = sim.ledger().measures.hearth;
        let events = act_nothing(&mut sim);
        assert!(events.contains(&HomeEvent::EchoFired));
        assert_eq!(sim.ledger().measures.hearth, hearth + 1); // V2 L1548, L1574
        assert_eq!(sim.ledger().echo, EchoState::Fired);
        assert_eq!(sim.ledger().prompts, [Prompt::FreeUse, Prompt::Echo]);
        assert!(!sim.blocked());
    }

    #[test]
    fn the_echo_fires_once_in_a_month_with_every_card_answered() {
        let mut sim = shortened_people_covenant();
        let raised = raised_until(&mut sim, dawn_of(MONTH_DAYS + 1) + 1);
        assert!(sim.ledger().prompts.contains(&Prompt::Close));
        let scheduled = sim.schedule().events().iter();
        let scheduled: Vec<&str> = scheduled.map(|event| event.id.as_str()).collect();
        assert_eq!(answered_ids(&sim), scheduled);
        let echoes = raised
            .iter()
            .filter(|(_, event)| *event == HomeEvent::EchoFired);
        let echo_ticks: Vec<HomeTick> = echoes.map(|(tick, _)| *tick).collect();
        assert_eq!(echo_ticks, [dawn_of(ECHO_DAY)]);
    }

    #[test]
    fn dismissing_the_echo_line_closes_it_and_leaves_no_event_card_open() {
        let mut sim = before_the_echo();
        act_nothing(&mut sim);
        act_accepted(&mut sim, HomeAction::Dismiss(Prompt::Echo));
        assert_eq!(sim.ledger().prompts, [Prompt::FreeUse]);
    }

    /// One choice of one event played alone: what was read at the open card, and after every step
    /// from the answer to the last night of the Month.
    struct ChoiceReadings<T> {
        choice: String,
        at_the_card: T,
        after: Vec<T>,
    }

    /// Reads the ledger through every choice `events.ron` offers.
    fn readings_of_every_choice<T>(read: impl Fn(&Ledger) -> T) -> Vec<ChoiceReadings<T>> {
        let mut readings = vec![];
        for event in builtin_events() {
            for choice in &event.choices {
                readings.push(readings_of(&event, &choice.id, &read));
            }
        }
        readings
    }

    fn readings_of<T>(
        event: &ScriptedEvent,
        choice: &str,
        read: impl Fn(&Ledger) -> T,
    ) -> ChoiceReadings<T> {
        let mut sim = at_lone_event(event);
        let at_the_card = read(sim.ledger());
        let answer = answer_with_both_picks(&sim, &event.id, choice);
        act_accepted(&mut sim, answer);
        let mut after = vec![read(sim.ledger())];
        while sim.tick() < dawn_of(MONTH_DAYS + 1) {
            act_nothing(&mut sim);
            after.push(read(sim.ledger()));
        }
        ChoiceReadings {
            choice: format!("{}/{choice}", event.id),
            at_the_card,
            after,
        }
    }

    /// The open card of `event`, on a day by which every effect can end, in a Month that has no
    /// other. After a Science Say no Echo comes,
    /// and a full lamp burns to the close, so nothing but the event moves Trust or a measure.
    fn at_lone_event(event: &ScriptedEvent) -> HomeSim {
        let alone = EventDay {
            id: event.id.clone(),
            day: 30,
        };
        let mut sim = with_data(&covenant_day16(Area::Science), |data| {
            data.event_plan.written.insert(1, vec![alone]);
        });
        work_to_the_eve_of(&mut sim, &event.id);
        meet_the_card(&mut sim, &event.id);
        sim
    }

    /// A choice ignores the pick it does not need, so Bench 2 and its job suit every choice.
    fn answer_with_both_picks(sim: &HomeSim, id: &str, choice: &str) -> HomeAction {
        answer_action(id, choice, Some(BENCH_2), Some(project_on(sim, BENCH_2)))
    }

    #[test]
    fn no_choice_of_any_event_moves_trust() {
        for trust in readings_of_every_choice(|ledger| ledger.trust) {
            let kept = trust.after.iter().all(|now| *now == trust.at_the_card);
            assert!(kept, "{}", trust.choice); // V2 L1233
        }
    }

    #[test]
    fn no_choice_of_any_event_moves_a_measure_by_more_than_one() {
        for measures in readings_of_every_choice(|ledger| ledger.measures) {
            let at_the_card = measures.at_the_card;
            let kept = measures
                .after
                .iter()
                .all(|now| furthest_move(at_the_card, *now) <= 1);
            assert!(kept, "{}", measures.choice); // V2 L1233
        }
    }

    /// How far the measure that moved most is from where it was.
    fn furthest_move(before: Measures, now: Measures) -> u32 {
        let hearth = now.hearth.abs_diff(before.hearth);
        let guard = now.guard.abs_diff(before.guard);
        let accord = now.accord.abs_diff(before.accord);
        hearth.max(guard).max(accord)
    }
}
