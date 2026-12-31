use crate::{
    command::HomeEvent,
    data::{ClampRules, HomeData, LitBoxRules},
    ids::{PerFaction, PlotId},
    ledger::{HomeState, Ledger},
    time::Day,
};
use af_cards::use_row::Measure;
use af_sim::ids::Faction;
use serde::{Deserialize, Serialize};
use std::iter;

/// The three board measures, whole points.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Measures {
    pub hearth: i32,
    pub guard: i32,
    pub accord: i32,
}

impl Measures {
    /// The number a measure stands at. Learning, Share and Ground are constants, not moving
    /// numbers (R41), so they have none.
    pub fn get(&self, measure: Measure) -> Option<i32> {
        match measure {
            Measure::Hearth => Some(self.hearth),
            Measure::Guard => Some(self.guard),
            Measure::Accord => Some(self.accord),
            Measure::Learning | Measure::Share | Measure::Ground => None,
        }
    }

    fn get_mut(&mut self, measure: Measure) -> Option<&mut i32> {
        match measure {
            Measure::Hearth => Some(&mut self.hearth),
            Measure::Guard => Some(&mut self.guard),
            Measure::Accord => Some(&mut self.accord),
            Measure::Learning | Measure::Share | Measure::Ground => None,
        }
    }

    /// These measures with `measure` moved by `delta`; one that has no number stays without.
    pub(crate) fn moved(mut self, measure: Measure, delta: i32) -> Self {
        if let Some(level) = self.get_mut(measure) {
            *level += delta;
        }
        self
    }

    pub(crate) fn held_within(self, clamp: &ClampRules) -> Self {
        Self {
            hearth: clamp.limit(self.hearth),
            guard: clamp.limit(self.guard),
            accord: clamp.limit(self.accord),
        }
    }
}

/// The change a measure last made, and what made it.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CauseLine {
    pub day: Day,
    pub measure: Measure,
    pub delta: i32,
    pub cause: Cause,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Cause {
    Shelf {
        plot: PlotId,
    },
    Use {
        use_id: String,
        from: BuildFrom,
    },
    Event {
        id: String,
        choice: String,
    },
    EventEnded {
        id: String,
    },
    Echo,
    Trust {
        faction: Faction,
        delta: i32,
        reason: TrustReason,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum TrustReason {
    AreaFavoured,
    AreaWary,
    ResultWin,
    ResultLoss,
    SetDown,
    KeptCovenant,
    OpenTrial,
}

/// How a Use came to be built; `Cause::Use` names it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum BuildFrom {
    Say,
    Button,
}

/// The Trust values Accord averages: the two tracked factions, then `others_count` copies of
/// `others`.
pub(crate) fn trust_values(trust: &PerFaction<i32>, others: i32, others_count: u8) -> Vec<i32> {
    let mut values = vec![trust.tidewardens, trust.ironcrown];
    values.extend(iter::repeat_n(others, usize::from(others_count)));
    values
}

/// The rounded average of the `lowest` smallest Trust values (V2 L504; owner call F11).
/// `lowest` must be at least 1 and at most the number of values; `HomeData` load refuses
/// anything else.
pub fn accord(trust: &PerFaction<i32>, others: i32, others_count: u8, lowest: u8) -> i32 {
    let mut values = trust_values(trust, others, others_count);
    values.sort_unstable();
    let sum: i32 = values.iter().take(usize::from(lowest)).sum();
    let lowest = i32::from(lowest);
    (sum + lowest / 2) / lowest
}

/// The window boxes lit at night at `hearth`, a partly lit one rounded down. `rules` must be
/// loaded ones; `HomeData` load refuses bands that overlap and counts out of order.
pub fn lit_boxes(hearth: i32, rules: &LitBoxRules) -> u8 {
    if hearth <= rules.low_top_hearth {
        return rules.low_lit;
    }
    if hearth >= rules.high_from_hearth {
        return rules.high_lit;
    }
    let band = rules.high_from_hearth - rules.low_top_hearth;
    let more_lit = i32::from(rules.high_lit - rules.low_lit);
    let lit_above_low = (hearth - rules.low_top_hearth) * more_lit / band;
    rules.low_lit + u8::try_from(lit_above_low).expect("part of the u8 high_lit - low_lit")
}

/// The change `measure` last made, if it has made one.
pub fn cause_of(ledger: &Ledger, measure: Measure) -> Option<&CauseLine> {
    ledger.causes.iter().find(|line| line.measure == measure)
}

/// Moves Hearth or Guard by `delta`, held within the clamp, and records the cause. Accord moves
/// only through `move_trust`, and Learning, Share and Ground are constants: asking `change` to
/// move any of them panics in debug builds and does nothing in release builds.
pub(crate) fn change(
    state: &mut HomeState,
    data: &HomeData,
    events: &mut Vec<HomeEvent>,
    measure: Measure,
    delta: i32,
    cause: Cause,
) {
    let moves_by_change = matches!(measure, Measure::Hearth | Measure::Guard);
    debug_assert!(moves_by_change, "{measure:?} does not move through change");
    if moves_by_change {
        move_measure(state, data, events, measure, delta, cause);
    }
}

/// Moves a faction's Trust by `delta`, held within the clamp, and lets Accord follow. A move
/// that changes nothing raises no event.
pub(crate) fn move_trust(
    state: &mut HomeState,
    data: &HomeData,
    events: &mut Vec<HomeEvent>,
    faction: Faction,
    delta: i32,
    reason: TrustReason,
) {
    let before = state.ledger.trust.get(faction);
    let applied = data.clamp.limit(before + delta) - before;
    if applied == 0 {
        return;
    }
    state.ledger.trust.set(faction, before + applied);
    events.push(HomeEvent::TrustMoved {
        faction,
        delta: applied,
    });
    let cause = Cause::Trust {
        faction,
        delta: applied,
        reason,
    };
    settle_accord(state, data, events, cause);
}

/// Accord is the rule's average of the Trust values, so it is brought to that average after
/// every Trust move.
fn settle_accord(
    state: &mut HomeState,
    data: &HomeData,
    events: &mut Vec<HomeEvent>,
    cause: Cause,
) {
    let settled = data.start.accord_of(&state.ledger.trust);
    let delta = settled - state.ledger.measures.accord;
    move_measure(state, data, events, Measure::Accord, delta, cause);
}

/// Moves a stored measure by `delta`, held within the clamp. A move that changes nothing
/// leaves no line and raises no event.
fn move_measure(
    state: &mut HomeState,
    data: &HomeData,
    events: &mut Vec<HomeEvent>,
    measure: Measure,
    delta: i32,
    cause: Cause,
) {
    let Some(value) = state.ledger.measures.get_mut(measure) else {
        return;
    };
    let applied = data.clamp.limit(*value + delta) - *value;
    if applied == 0 {
        return;
    }
    *value += applied;
    let line = CauseLine {
        day: state.ledger.day,
        measure,
        delta: applied,
        cause,
    };
    record_line(&mut state.ledger.causes, events, line);
}

/// Keeps only the newest line of each measure, in `Measure` order (Hearth, Guard, Accord), and
/// raises it.
fn record_line(causes: &mut Vec<CauseLine>, events: &mut Vec<HomeEvent>, line: CauseLine) {
    causes.retain(|kept| kept.measure != line.measure);
    let at = causes.partition_point(|kept| kept.measure < line.measure);
    causes.insert(at, line.clone());
    events.push(HomeEvent::MeasureMoved(line));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit;
    use Measure::{Accord, Guard, Hearth};

    /// A new home's state, with the move functions bound to it and the events they raise.
    struct Board {
        state: HomeState,
        data: HomeData,
        events: Vec<HomeEvent>,
    }
    impl Board {
        fn new() -> Self {
            let sim = testkit::home();
            Self {
                state: testkit::state_of(&sim),
                data: sim.data().clone(),
                events: vec![],
            }
        }
        fn change(&mut self, measure: Measure, delta: i32, cause: Cause) {
            change(
                &mut self.state,
                &self.data,
                &mut self.events,
                measure,
                delta,
                cause,
            );
        }
        fn move_trust(&mut self, faction: Faction, delta: i32, reason: TrustReason) {
            move_trust(
                &mut self.state,
                &self.data,
                &mut self.events,
                faction,
                delta,
                reason,
            );
        }
        fn ledger(&self) -> &Ledger {
            &self.state.ledger
        }
        fn delta_of(&self, measure: Measure) -> Option<i32> {
            cause_of(self.ledger(), measure).map(|line| line.delta)
        }
        /// The measure and delta of each line, in the order the ledger keeps them.
        fn lines(&self) -> Vec<(Measure, i32)> {
            self.ledger()
                .causes
                .iter()
                .map(|line| (line.measure, line.delta))
                .collect()
        }
    }
    fn board_after_trust_move(faction: Faction, delta: i32, reason: TrustReason) -> Board {
        let mut board = Board::new();
        board.move_trust(faction, delta, reason);
        board
    }
    fn people_use_by_say() -> Cause {
        Cause::Use {
            use_id: "PLA-2c.People".into(),
            from: BuildFrom::Say,
        }
    }
    fn cause_line(measure: Measure, delta: i32, cause: Cause) -> CauseLine {
        CauseLine {
            day: 1,
            measure,
            delta,
            cause,
        }
    }
    fn trust_moved(faction: Faction, delta: i32) -> HomeEvent {
        HomeEvent::TrustMoved { faction, delta }
    }

    #[test]
    fn accord_is_the_rounded_average_of_the_five_lowest_of_six() {
        // V2 L504, R42
        let t = |a, b| PerFaction {
            tidewardens: a,
            ironcrown: b,
        };
        assert_eq!(accord(&t(50, 50), 50, 4, 5), 50);
        assert_eq!(accord(&t(52, 50), 50, 4, 5), 50); // the highest is left out
        assert_eq!(accord(&t(52, 49), 50, 4, 5), 50); // 249 / 5 = 49.8
        assert_eq!(accord(&t(52, 48), 50, 4, 5), 50); // 248 / 5 = 49.6
        assert_eq!(accord(&t(52, 47), 50, 4, 5), 49); // 247 / 5 = 49.4
        assert_eq!(accord(&t(46, 47), 50, 4, 5), 49); // 243 / 5 = 48.6
        assert_eq!(accord(&t(0, 0), 50, 4, 5), 30);
    }

    fn shipped_lit_boxes(hearth: i32) -> u8 {
        lit_boxes(hearth, &HomeData::builtin().unwrap().lit_boxes)
    }

    #[test]
    fn hearth_50_and_60_light_25_and_32() {
        // H9, T8
        assert_eq!([50, 60].map(shipped_lit_boxes), [25, 32]);
    }

    #[test]
    fn lit_boxes_keep_the_three_bands_of_home_10() {
        // V2 L1377, H9
        assert_eq!(
            [0, 33, 34, 66, 67, 100].map(shipped_lit_boxes),
            [13, 13, 13, 36, 37, 37]
        );
    }

    #[test]
    fn a_higher_hearth_never_lights_fewer_boxes() {
        for hearth in 0..100 {
            assert!(
                shipped_lit_boxes(hearth) <= shipped_lit_boxes(hearth + 1),
                "Hearth {hearth}"
            );
        }
    }

    #[test]
    fn a_change_moves_the_measure_and_writes_its_cause_line() {
        let mut board = Board::new();
        board.change(Hearth, 3, people_use_by_say());
        let line = cause_line(Hearth, 3, people_use_by_say());
        assert_eq!(board.ledger().measures.hearth, 58);
        assert_eq!(board.ledger().causes, std::slice::from_ref(&line));
        assert_eq!(cause_of(board.ledger(), Hearth), Some(&line));
        assert_eq!(board.events, [HomeEvent::MeasureMoved(line)]);
    }

    #[test]
    fn the_newest_line_per_measure_is_kept_in_hearth_guard_accord_order() {
        let mut board = Board::new();
        board.change(Guard, -1, Cause::Echo);
        board.change(Hearth, 1, Cause::Echo);
        board.change(Hearth, 3, Cause::Echo);
        assert_eq!(board.lines(), [(Hearth, 3), (Guard, -1)]);
        board.move_trust(Faction::Ironcrown, -3, TrustReason::ResultLoss);
        assert_eq!(board.lines(), [(Hearth, 3), (Guard, -1), (Accord, -1)]);
        board.change(Guard, 2, Cause::Echo);
        assert_eq!(board.lines(), [(Hearth, 3), (Guard, 2), (Accord, -1)]);
    }

    #[test]
    fn a_change_at_the_clamp_writes_the_applied_delta_or_no_line() {
        // Review Focus 1
        let mut board = Board::new();
        board.change(Hearth, 44, Cause::Echo);
        board.change(Hearth, 3, Cause::Echo);
        assert_eq!(board.ledger().measures.hearth, 100);
        assert_eq!(board.delta_of(Hearth), Some(1));
        let raised = board.events.len();
        board.change(Hearth, 3, Cause::Echo);
        assert_eq!(board.ledger().measures.hearth, 100);
        assert_eq!(board.delta_of(Hearth), Some(1));
        assert_eq!(board.events.len(), raised);

        board.change(Guard, -70, Cause::Echo);
        assert_eq!(board.ledger().measures.guard, 0);
        assert_eq!(board.delta_of(Guard), Some(-60));
        let raised = board.events.len();
        board.change(Guard, -1, Cause::Echo);
        assert_eq!(board.ledger().measures.guard, 0);
        assert_eq!(board.delta_of(Guard), Some(-60));
        assert_eq!(board.events.len(), raised);
    }

    #[test]
    fn the_clamp_follows_the_data() {
        let mut board = Board::new();
        board.data.clamp.max = 70;
        board.change(Hearth, 30, Cause::Echo);
        assert_eq!(board.ledger().measures.hearth, 70);
        assert_eq!(board.delta_of(Hearth), Some(15));
    }

    #[test]
    fn learning_share_and_ground_are_not_moving_numbers() {
        // R41
        let m = Measures {
            hearth: 55,
            guard: 60,
            accord: 50,
        };
        assert_eq!(
            (
                m.get(Measure::Learning),
                m.get(Measure::Share),
                m.get(Measure::Ground)
            ),
            (None, None, None)
        );
        assert_eq!(
            (m.get(Hearth), m.get(Guard), m.get(Accord)),
            (Some(55), Some(60), Some(50))
        );
    }

    #[test]
    fn trust_moves_clamp_and_accord_follows_with_a_trust_cause() {
        // V2 L504, L506
        let lost = board_after_trust_move(Faction::Ironcrown, -3, TrustReason::ResultLoss);
        let cause = Cause::Trust {
            faction: Faction::Ironcrown,
            delta: -3,
            reason: TrustReason::ResultLoss,
        };
        let accord_line = cause_line(Accord, -1, cause);
        assert_eq!(lost.ledger().trust.ironcrown, 47);
        assert_eq!(lost.ledger().measures.accord, 49);
        assert_eq!(lost.ledger().causes.last(), Some(&accord_line));
        assert_eq!(
            lost.events,
            [
                trust_moved(Faction::Ironcrown, -3),
                HomeEvent::MeasureMoved(accord_line)
            ]
        );

        let favoured = board_after_trust_move(Faction::Tidewardens, 2, TrustReason::AreaFavoured);
        assert_eq!(favoured.ledger().trust.tidewardens, 52);
        assert_eq!(favoured.ledger().measures.accord, 50);
        assert!(favoured.ledger().causes.is_empty());
        assert_eq!(favoured.events, [trust_moved(Faction::Tidewardens, 2)]);

        let wary = board_after_trust_move(Faction::Tidewardens, -80, TrustReason::AreaWary);
        assert_eq!(wary.ledger().trust.tidewardens, 0);
        assert_eq!(wary.events[0], trust_moved(Faction::Tidewardens, -50));
        assert_eq!(wary.ledger().measures.accord, 40);
        assert_eq!(wary.delta_of(Accord), Some(-10));
    }

    #[test]
    fn a_trust_move_that_changes_nothing_raises_nothing() {
        let mut board = board_after_trust_move(Faction::Tidewardens, 50, TrustReason::ResultWin);
        assert_eq!(board.ledger().trust.tidewardens, 100);
        let raised = board.events.len();
        board.move_trust(Faction::Tidewardens, 1, TrustReason::ResultWin);
        assert_eq!(board.ledger().trust.tidewardens, 100);
        assert_eq!(board.events.len(), raised);
    }

    #[cfg(debug_assertions)]
    #[test]
    #[should_panic(expected = "does not move through change")]
    fn accord_moves_only_through_trust() {
        Board::new().change(Accord, 1, Cause::Echo);
    }
}
