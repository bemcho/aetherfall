//! The five scripted events of the Month (HA 3.10, V2 Home 14.2): their types and the checks
//! `events.ron` must pass.

use crate::{
    data::{EVENTS_FILE, HomeData, HomeDataError},
    ledger::AwayReason,
    measures::Cause,
    time::Day,
};
use af_cards::use_row::Measure;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScriptedEvent {
    pub id: String,
    pub day: Day,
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
    /// A change at the dawn of `day`.
    MeasureOn {
        measure: Measure,
        delta: i32,
        day: Day,
    },
    /// From now to the dusk before `until_day`.
    IncomeUntil {
        aether_per_day: i32,
        until_day: Day,
    },
    /// A change made now and given back at the dawn of `until_day` (H12).
    MeasureUntil {
        measure: Measure,
        delta: i32,
        until_day: Day,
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

pub fn event<'a>(data: &'a HomeData, id: &str) -> Option<&'a ScriptedEvent> {
    data.events.iter().find(|event| event.id == id)
}

/// Refuses the first rule broken, each rule read over every event before the next rule.
pub fn validate_events(
    events: &[ScriptedEvent],
    month_days: Day,
    echo_day: Day,
) -> Result<(), HomeDataError> {
    check_event_ids(events)?;
    events.iter().try_for_each(check_choice_ids)?;
    events
        .iter()
        .try_for_each(|event| check_day_in_month(event, month_days))?;
    events
        .iter()
        .try_for_each(|event| check_not_echo_day(event, echo_day))?;
    events.iter().try_for_each(check_has_choices)?;
    events.iter().try_for_each(check_choices_have_effects)?;
    events.iter().try_for_each(check_free_choice)?;
    events.iter().try_for_each(check_measure_moves)?;
    events
        .iter()
        .try_for_each(|event| check_effect_days(event, month_days))?;
    events.iter().try_for_each(check_needs)
}

impl ScriptedEvent {
    fn error(&self, field: &str, message: impl ToString) -> HomeDataError {
        HomeDataError::at(EVENTS_FILE, &format!("{}.{field}", self.id), message)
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
}

impl EventEffect {
    fn measure_move(&self) -> Option<(Measure, i32)> {
        match *self {
            Self::MeasureOn { measure, delta, .. } | Self::MeasureUntil { measure, delta, .. } => {
                Some((measure, delta))
            }
            _ => None,
        }
    }

    /// The day a timed effect comes or ends, with the name of its field.
    fn timed_day(&self) -> Option<(&'static str, Day)> {
        match *self {
            Self::MeasureOn { day, .. } => Some(("day", day)),
            Self::IncomeUntil { until_day, .. } | Self::MeasureUntil { until_day, .. } => {
                Some(("until_day", until_day))
            }
            _ => None,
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

fn check_day_in_month(event: &ScriptedEvent, month_days: Day) -> Result<(), HomeDataError> {
    if !(1..=month_days).contains(&event.day) {
        return Err(event.error(
            "day",
            format!("{} is outside days 1 to {month_days}", event.day),
        ));
    }
    Ok(())
}

/// No other event falls on the Echo's day (V2 L1574, L6201).
fn check_not_echo_day(event: &ScriptedEvent, echo_day: Day) -> Result<(), HomeDataError> {
    if event.day == echo_day {
        return Err(event.error("day", format!("{echo_day} is the Echo's day")));
    }
    Ok(())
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

fn check_effect_days(event: &ScriptedEvent, month_days: Day) -> Result<(), HomeDataError> {
    for (choice, effect) in event.effects() {
        let Some((field, day)) = effect.timed_day() else {
            continue;
        };
        if day <= event.day || day > month_days {
            let message = format!(
                "{day} in choice {:?} is not after day {} and within day {month_days}",
                choice.id, event.day
            );
            return Err(event.error(field, message));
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
    use crate::testkit;

    const MONTH_DAYS: Day = 45;
    const ECHO_DAY: Day = 35;

    fn builtin_events() -> Vec<ScriptedEvent> {
        HomeData::builtin().unwrap().events
    }

    /// The error the builtin events are refused with once `break_rule` has changed them.
    fn refusal(break_rule: impl FnOnce(&mut Vec<ScriptedEvent>)) -> HomeDataError {
        let mut events = builtin_events();
        break_rule(&mut events);
        validate_events(&events, MONTH_DAYS, ECHO_DAY).unwrap_err()
    }

    fn refused_field(break_rule: impl FnOnce(&mut Vec<ScriptedEvent>)) -> String {
        let error = refusal(break_rule);
        assert_eq!(error.file, "events.ron");
        error.field
    }

    fn hearth_on(delta: i32, day: Day) -> EventEffect {
        EventEffect::MeasureOn {
            measure: Measure::Hearth,
            delta,
            day,
        }
    }

    #[test]
    fn builtin_data_holds_the_five_scripted_events_on_their_days() {
        let events = builtin_events();
        let days: Vec<(&str, Day)> = events.iter().map(|e| (e.id.as_str(), e.day)).collect();
        assert_eq!(
            days,
            [
                ("proof-hall-failure", 19),
                ("fever-on-a-terrace", 24),
                ("mist-net-tear", 30),
                ("lantern-bloom", 38),
                ("old-script-found", 42),
            ]
        ); // V2 L1570 to L1576
    }

    #[test]
    fn the_event_numbers_are_v2_14_2s() {
        let data = HomeData::builtin().unwrap();
        let effects = |event_id: &str, choice_id: &str| {
            let choices = &event(&data, event_id).unwrap().choices;
            let choice = choices.iter().find(|choice| choice.id == choice_id);
            choice.unwrap().effects.clone()
        };
        let away = |days, reason, pay_on_return_aether| EventEffect::BenchAway {
            days,
            reason,
            pay_on_return_aether,
        };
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
            [hearth_on(-1, 29)]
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
                EventEffect::IncomeUntil {
                    aether_per_day: -5,
                    until_day: 40
                },
                EventEffect::MeasureUntil {
                    measure: Measure::Hearth,
                    delta: -1,
                    until_day: 40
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
    fn an_event_moving_a_measure_by_two_is_refused() {
        let field = refused_field(|events| events[1].choices[2].effects = vec![hearth_on(-2, 29)]);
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
        let accord = EventEffect::MeasureUntil {
            measure: Measure::Accord,
            delta: 1,
            until_day: 40,
        };
        let field = refused_field(|events| events[2].choices[1].effects = vec![accord]);
        assert_eq!(field, "mist-net-tear.measure");
    }

    #[test]
    fn an_effect_day_must_follow_the_event_within_the_month() {
        for day in [24, 46] {
            let field =
                refused_field(|events| events[1].choices[2].effects = vec![hearth_on(-1, day)]);
            assert_eq!(field, "fever-on-a-terrace.day");
        }
        let income = EventEffect::IncomeUntil {
            aether_per_day: -5,
            until_day: 30,
        };
        let field = refused_field(|events| events[2].choices[1].effects = vec![income]);
        assert_eq!(field, "mist-net-tear.until_day");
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
            events[0].choices.clear();
            events[4].day = ECHO_DAY;
        });
        assert_eq!(field, "old-script-found.day");
    }

    #[test]
    fn the_playtest_remedy_days_load() {
        let mut events = builtin_events();
        for (event, day) in events.iter_mut().zip([18, 21, 25, 29, 33]) {
            event.day = day;
        } // V2 L1612
        assert_eq!(validate_events(&events, MONTH_DAYS, ECHO_DAY), Ok(()));
    }

    #[test]
    fn a_new_home_has_no_pending_effect_and_no_event_answered() {
        let sim = testkit::home();
        assert!(sim.ledger().pending.is_empty() && sim.ledger().events_done.is_empty());
    }
}
