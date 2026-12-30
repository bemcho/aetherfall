//! The match report and verdict in Home's terms, the Call and the Weighing gate.

use crate::{
    command::{HomeEvent, HomeRefusal, Prompt},
    data::{HomeData, WeighRules},
    ids::PerFaction,
    ledger::{DiscoveryState, HomeState},
    time::dawn_of,
    trial,
};
use af_sim::{
    fixed::{Tick, seconds},
    ids::Faction,
    outcome::EndReason,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WeighingReport {
    pub winner: Option<Faction>,
    pub reason: EndReason,
    pub end_tick: Tick,
    pub standing: PerFaction<i32>,
    pub anchors_destroyed: PerFaction<u16>,
    pub hands_lost: PerFaction<u16>,
    pub aether_at_bell: PerFaction<i32>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum ResultName {
    Carried,
    SetDown,
    WeighedClose,
    Weighed,
    Unweighed,
}

/// Interpret the match outcome using Home's verdict table.
pub fn result_name(report: &WeighingReport, rules: &WeighRules) -> ResultName {
    let Some(winner) = report.winner else {
        return ResultName::Unweighed;
    };

    match report.reason {
        EndReason::CommandCore => ResultName::Carried,
        EndReason::Surrender => ResultName::SetDown,
        EndReason::Timeout => {
            let loser = loser_of(winner);
            let loser_standing = i64::from(report.standing.get(loser));
            let winner_standing = i64::from(report.standing.get(winner));
            if loser_standing * i64::from(rules.close_ratio_x) >= winner_standing {
                ResultName::WeighedClose
            } else {
                ResultName::Weighed
            }
        }
    }
}

/// The Aether the player carries home: the bell capped at the hold, then halved (rounding
/// down) when the player destroyed more anchors than the rules allow, win or lose (V2 L2052, R79).
pub fn aether_home(report: &WeighingReport, player: Faction, rules: &WeighRules) -> i32 {
    let held = report.aether_at_bell.get(player).min(rules.hold_cap_aether);
    if report.anchors_destroyed.get(player) > rules.halve_above_anchors {
        held / 2
    } else {
        held
    }
}

/// The side that takes the Dissent: the loser, but nobody on a draw or on a surrender before
/// the Dissent-free time has passed; a surrender at exactly that time pays one (V2 L1876, L1911, R76).
pub fn dissent_to(report: &WeighingReport, rules: &WeighRules) -> Option<Faction> {
    let winner = report.winner?;
    let surrendered_early = report.reason == EndReason::Surrender
        && report.end_tick < seconds(rules.dissent_free_surrender_s);
    (!surrendered_early).then_some(loser_of(winner))
}

fn loser_of(winner: Faction) -> Faction {
    match winner {
        Faction::Tidewardens => Faction::Ironcrown,
        Faction::Ironcrown => Faction::Tidewardens,
    }
}

/// Award participation Notes and the configured bonus to the winner.
///
/// # Panics
/// Panics if the winner's total Notes exceed `u16::MAX`.
pub fn notes_earned(report: &WeighingReport, player: Faction, rules: &WeighRules) -> u16 {
    if report.winner == Some(player) {
        rules
            .notes_taking_part
            .checked_add(rules.notes_win)
            .expect("participation and win Notes must fit in u16")
    } else {
        rules.notes_taking_part
    }
}

/// Display the player's storm losses and the Notes earned in their home field.
///
/// # Panics
/// Panics if the rules omit the player's home field or the earned Notes exceed `u16::MAX`.
pub fn result_lines(report: &WeighingReport, player: Faction, rules: &WeighRules) -> [String; 2] {
    let field = rules
        .home_fields
        .iter()
        .find_map(|&(faction, field)| (faction == player).then_some(field))
        .expect("validated weighing rules assign each faction a home field");
    let hands_lost = report.hands_lost.get(player);
    let notes = notes_earned(report, player, rules);
    [
        format!("Hands lost to the storm: {hands_lost}"),
        format!("Notes earned: {field:?} {notes}"),
    ]
}

/// Opens the Call at the dawn of the Weighing's day, after the rival has filed (V2 L1542, R66).
pub(crate) fn call_at_dawn(state: &mut HomeState, events: &mut Vec<HomeEvent>) {
    let today = state.ledger.day;
    let weighed_today = state
        .ledger
        .weighing
        .as_ref()
        .is_some_and(|weighing| weighing.day == today && weighing.report.is_none());
    if weighed_today {
        open(state, events, Prompt::Call);
    }
}

/// The player answers the Call: the Weighing starts and the rest of the day runs (R66). The gate
/// holds the next dawn until the battle is over, so a Trial put aside is settled here.
pub(crate) fn go_to(state: &mut HomeState, events: &mut Vec<HomeEvent>) {
    trial::close_all_unanswered(state, events);
    close(state, &Prompt::Call);
    count_start(state);
    events.push(HomeEvent::Called);
}

/// Every start of the Weighing is counted, including a restart at the gate (Addition A18).
pub(crate) fn count_start(state: &mut HomeState) {
    state.ledger.weighing_starts += 1;
}

/// Holds the dawn of the day after the Weighing until its report is recorded (Decision M12-2).
pub(crate) fn open_gate(state: &mut HomeState, events: &mut Vec<HomeEvent>) {
    let at_the_gate = state.ledger.weighing.as_ref().is_some_and(|weighing| {
        weighing.report.is_none() && state.tick == dawn_of(weighing.day + 1)
    });
    if at_the_gate && !state.ledger.prompts.contains(&Prompt::AwaitResult) {
        open(state, events, Prompt::AwaitResult);
    }
}

/// Records the match's report at the gate and weighs the discovery (V2 L474, R12).
pub(crate) fn record(
    state: &mut HomeState,
    data: &HomeData,
    events: &mut Vec<HomeEvent>,
    report: WeighingReport,
) -> Result<(), HomeRefusal> {
    if !state.ledger.prompts.contains(&Prompt::AwaitResult) {
        return Err(HomeRefusal::NoGate);
    }
    let weighing = state.ledger.weighing.as_mut().ok_or(HomeRefusal::NoGate)?;
    let result = result_name(&report, &data.weighing);
    weighing.report = Some(report);
    weighing.result = Some(result);
    let discovery = weighing.tenders[0].discovery.clone();
    state
        .ledger
        .discoveries
        .insert(discovery, DiscoveryState::Weighed);
    close(state, &Prompt::AwaitResult);
    events.push(HomeEvent::WeighingRecorded { result });
    Ok(())
}

fn open(state: &mut HomeState, events: &mut Vec<HomeEvent>, prompt: Prompt) {
    state.ledger.prompts.push(prompt.clone());
    events.push(HomeEvent::PromptOpened(prompt));
}

fn close(state: &mut HomeState, prompt: &Prompt) {
    state.ledger.prompts.retain(|open| open != prompt);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        command::HomeAction,
        data::HomeData,
        ids::PlotId,
        sim::HomeSim,
        testkit::{
            self, act, act_nothing, home, refusal, report, run_to_tick, start_day1, to_gate,
            weighing_report, weighing_report_with_storm_losses,
        },
        time::{TICKS_PER_DAY, dusk_of},
        trace::{hash_line_after, run_to_block},
    };
    use af_cards::use_row::{Area, Field};
    use af_sim::{
        fixed::aether,
        ids::Faction::{Ironcrown, Tidewardens},
        outcome::EndReason::{CommandCore, Surrender, Timeout},
    };

    fn rules() -> WeighRules {
        HomeData::builtin().unwrap().weighing
    }

    #[test]
    fn a_command_core_win_is_carried_and_a_surrender_is_set_down() {
        let rules = rules();
        let core_win = weighing_report(Some(Tidewardens), CommandCore, 600, 0);
        let surrender = weighing_report(Some(Ironcrown), Surrender, 600, 600);
        assert_eq!(result_name(&core_win, &rules), ResultName::Carried);
        assert_eq!(result_name(&surrender, &rules), ResultName::SetDown);
    }

    #[test]
    fn a_timeout_with_the_loser_under_half_is_weighed() {
        let rules = rules();
        for (winner_standing, loser_standing) in [(1050, 450), (900, 449)] {
            let report =
                weighing_report(Some(Tidewardens), Timeout, winner_standing, loser_standing);
            assert_eq!(result_name(&report, &rules), ResultName::Weighed);
        }
    }

    #[test]
    fn a_loser_at_exactly_half_is_weighed_close() {
        let mut rules = rules();
        let tidewardens_win = weighing_report(Some(Tidewardens), Timeout, 900, 450);
        let ironcrown_win = weighing_report(Some(Ironcrown), Timeout, 450, 900);
        assert_eq!(
            result_name(&tidewardens_win, &rules),
            ResultName::WeighedClose
        );
        assert_eq!(
            result_name(&ironcrown_win, &rules),
            ResultName::WeighedClose
        );

        let report = weighing_report(Some(Tidewardens), Timeout, i32::MAX, i32::MAX / 3 + 1);
        assert_eq!(result_name(&report, &rules), ResultName::Weighed);
        rules.close_ratio_x = 3;
        assert_eq!(result_name(&report, &rules), ResultName::WeighedClose);
    }

    #[test]
    fn a_draw_is_unweighed_whatever_its_reason() {
        let rules = rules();
        for reason in [Timeout, CommandCore, Surrender] {
            let report = weighing_report(None, reason, 600, 600);
            assert_eq!(result_name(&report, &rules), ResultName::Unweighed);
        }
    }

    #[test]
    fn notes_are_two_for_taking_part_and_one_more_for_a_win() {
        let mut rules = rules();
        let win = weighing_report(Some(Tidewardens), CommandCore, 600, 0);
        let loss = weighing_report(Some(Ironcrown), CommandCore, 0, 600);
        let draw = weighing_report(None, Timeout, 600, 600);
        assert_eq!(notes_earned(&win, Tidewardens, &rules), 3);
        assert_eq!(notes_earned(&loss, Tidewardens, &rules), 2);
        assert_eq!(notes_earned(&draw, Tidewardens, &rules), 2);

        rules.notes_taking_part = 4;
        rules.notes_win = 2;
        assert_eq!(notes_earned(&win, Tidewardens, &rules), 6);
        assert_eq!(notes_earned(&draw, Tidewardens, &rules), 4);
    }

    #[test]
    fn the_two_result_lines_read_as_v2_writes_them() {
        let mut rules = rules();
        let report = weighing_report_with_storm_losses();
        assert_eq!(
            result_lines(&report, Tidewardens, &rules),
            ["Hands lost to the storm: 2", "Notes earned: PLA 3"]
        );
        assert_eq!(
            result_lines(&report, Ironcrown, &rules),
            ["Hands lost to the storm: 3", "Notes earned: ENG 2"]
        );

        rules.home_fields = vec![(Ironcrown, Field::PLA), (Tidewardens, Field::ENG)];
        assert_eq!(
            result_lines(&report, Tidewardens, &rules),
            ["Hands lost to the storm: 2", "Notes earned: ENG 3"]
        );
    }

    /// Long Count proved at the dusk of day ten, with the Tender card open and nothing filed.
    fn proved() -> HomeSim {
        let mut s = home();
        start_day1(&mut s);
        run_to_tick(&mut s, dusk_of(10) + 1);
        s
    }

    /// `area` filed at the dusk of day ten and the clock held at the Call on day 15.
    fn at_call(area: Area) -> HomeSim {
        let mut s = proved();
        act(&mut s, HomeAction::FileTender { area });
        run_to_block(&mut s, 2 * TICKS_PER_DAY * 5);
        s
    }

    /// A Tidewarden timeout win with the loser under half: weighed (Frame 7).
    fn a_weighed_report() -> WeighingReport {
        report(
            Some(Tidewardens),
            Timeout,
            (1050, 450),
            (3, 2),
            (2, 3),
            (410, 280),
        )
    }

    /// A home whose Weighing has its report and whose dawn of day 16 has run.
    fn recorded() -> HomeSim {
        let mut s = home();
        to_gate(&mut s, Area::People);
        act(&mut s, HomeAction::RecordWeighing(a_weighed_report()));
        s
    }

    fn day_sixteen_begins(events: &[HomeEvent]) -> usize {
        events
            .iter()
            .filter(|e| matches!(e, HomeEvent::DayBegan { day: 16 }))
            .count()
    }

    #[test]
    fn the_call_opens_at_the_dawn_of_day_fifteen_and_holds_the_clock() {
        let mut s = at_call(Area::Planet);
        assert_eq!((s.tick(), s.blocked()), (dawn_of(15) + 1, true));
        assert!(s.ledger().prompts.contains(&Prompt::Call));
        for _ in 0..10 {
            s.step(&[]);
        }
        assert_eq!(s.tick(), dawn_of(15) + 1);
    }

    #[test]
    fn go_to_weighing_runs_the_rest_of_day_fifteen_and_stops_at_the_gate() {
        let mut s = at_call(Area::Planet);
        assert!(act(&mut s, HomeAction::GoToWeighing).contains(&HomeEvent::Called));
        run_to_block(&mut s, TICKS_PER_DAY);
        assert_eq!(
            (s.tick(), s.ledger().day, s.blocked()),
            (dawn_of(16), 15, true)
        ); // day 16 has not begun
        assert_eq!(s.day(), 16); // the clock's day (HA 3.2)
        assert_eq!(s.ledger().prompts, [Prompt::AwaitResult]);
        assert_eq!(s.ledger().weighing_starts, 1);
        // 400 - 200 + 15 x 15 dusks + 60 nets (dusk of day 10)
        assert_eq!(s.ledger().aether, aether(485));
    }

    #[test]
    fn go_to_weighing_twice_is_refused_the_second_time() {
        let mut s = at_call(Area::Planet);
        act(&mut s, HomeAction::GoToWeighing);
        assert_eq!(
            refusal(&act(&mut s, HomeAction::GoToWeighing)),
            Some(HomeRefusal::NotCalled)
        );
        let mut early = proved();
        assert_eq!(
            refusal(&act(&mut early, HomeAction::GoToWeighing)),
            Some(HomeRefusal::NotCalled)
        );
    }

    #[test]
    fn the_gate_holds_day_sixteen_until_the_report() {
        let mut s = home();
        to_gate(&mut s, Area::People);
        for _ in 0..10 {
            assert_eq!(day_sixteen_begins(&act_nothing(&mut s)), 0);
        }
        assert_eq!((s.tick(), s.ledger().day), (dawn_of(16), 15));
    }

    #[test]
    fn each_start_of_the_weighing_is_counted_and_the_gate_stays_open() {
        let mut s = home();
        to_gate(&mut s, Area::People);
        assert!(act(&mut s, HomeAction::StartWeighing).is_empty());
        assert_eq!((s.ledger().weighing_starts, s.tick()), (2, dawn_of(16)));
        assert_eq!(s.ledger().prompts, [Prompt::AwaitResult]);
        let mut early = at_call(Area::Planet);
        assert_eq!(
            refusal(&act(&mut early, HomeAction::StartWeighing)),
            Some(HomeRefusal::Blocked)
        ); // the Call is open and does not take it
    }

    #[test]
    fn recording_the_report_runs_the_dawn_of_day_sixteen_once() {
        let mut s = home();
        to_gate(&mut s, Area::People);
        let ev = act(&mut s, HomeAction::RecordWeighing(a_weighed_report()));
        assert!(ev.contains(&HomeEvent::WeighingRecorded {
            result: ResultName::Weighed
        }));
        assert_eq!(day_sixteen_begins(&ev), 1);
        assert_eq!((s.tick(), s.ledger().day), (dawn_of(16) + 1, 16));
        // M13: the Say follows the gate in the same dawn step and covenants the discovery.
        assert_eq!(s.ledger().discoveries["PLA-2c"], DiscoveryState::Covenanted);
        let weighing = s.ledger().weighing.as_ref().unwrap();
        assert_eq!(weighing.result, Some(ResultName::Weighed));
        assert_eq!(weighing.report, Some(a_weighed_report()));
    }

    #[test]
    fn a_second_report_is_refused_and_changes_nothing() {
        let mut twice = recorded();
        let mut once = recorded();
        let ev = act(&mut twice, HomeAction::RecordWeighing(a_weighed_report()));
        act_nothing(&mut once);
        // M13: the Say follows the gate, and its open card holds the clock (HA 3.15 item 2).
        assert_eq!(refusal(&ev), Some(HomeRefusal::Blocked));
        assert_eq!(
            (twice.tick(), twice.state_hash()),
            (once.tick(), once.state_hash())
        );
    }

    #[test]
    fn a_report_before_the_gate_is_refused() {
        let mut s = at_call(Area::Planet);
        let draw = report(None, Timeout, (600, 600), (0, 0), (0, 0), (0, 0));
        assert_eq!(
            refusal(&act(&mut s, HomeAction::RecordWeighing(draw))),
            Some(HomeRefusal::Blocked)
        );
    }

    #[test]
    fn while_the_gate_is_open_other_actions_are_blocked() {
        let mut s = home();
        to_gate(&mut s, Area::Science);
        assert_eq!(
            refusal(&act(&mut s, HomeAction::PlaceShelf { plot: PlotId(0) })),
            Some(HomeRefusal::Blocked)
        );
        assert_eq!(s.tick(), dawn_of(16));
    }

    #[test]
    fn a_report_in_the_first_step_at_the_gate_tick_is_recorded() {
        let mut a = at_call(Area::Planet);
        act(&mut a, HomeAction::GoToWeighing);
        run_to_tick(&mut a, dawn_of(16)); // tick 3,600, gate not yet open
        // As a replay applies the log.
        let ev = act(&mut a, HomeAction::RecordWeighing(a_weighed_report()));
        assert!(ev.contains(&HomeEvent::PromptOpened(Prompt::AwaitResult)));
        assert_eq!(refusal(&ev), None);
        assert_eq!(day_sixteen_begins(&ev), 1);
        let mut b = home();
        to_gate(&mut b, Area::Planet);
        act(&mut b, HomeAction::RecordWeighing(a_weighed_report())); // as the app applies it
        assert_eq!((a.tick(), a.state_hash()), (b.tick(), b.state_hash()));
    }

    #[test]
    fn a_held_step_at_the_gate_gives_no_hash_line() {
        let mut s = at_call(Area::People);
        act(&mut s, HomeAction::GoToWeighing);
        run_to_tick(&mut s, dawn_of(16) - 1);
        let before = s.tick();
        act_nothing(&mut s);
        assert!(hash_line_after(before, &s).is_some()); // 3,599 -> 3,600
        for _ in 0..3 {
            let before = s.tick();
            act_nothing(&mut s);
            assert_eq!((s.tick(), hash_line_after(before, &s)), (dawn_of(16), None));
        }
    }

    #[test]
    fn the_hold_is_capped_at_300() {
        // Report A rings the bell with 410 Aether.
        assert_eq!(
            aether_home(&testkit::report_a(), Tidewardens, &rules()),
            300
        );
    }

    #[test]
    fn exactly_300_and_exactly_4_anchors_bank_300() {
        let boundary = report(
            Some(Ironcrown),
            Timeout,
            (600, 1050),
            (4, 4),
            (1, 1),
            (300, 300),
        );
        assert_eq!(aether_home(&boundary, Tidewardens, &rules()), 300);
    }

    #[test]
    fn more_than_4_anchors_halves_after_the_cap_rounding_down() {
        let capped = report(
            Some(Tidewardens),
            CommandCore,
            (900, 300),
            (5, 1),
            (0, 0),
            (410, 0),
        );
        let under_cap = report(
            Some(Tidewardens),
            CommandCore,
            (900, 300),
            (5, 1),
            (0, 0),
            (299, 0),
        );
        assert_eq!(aether_home(&capped, Tidewardens, &rules()), 150);
        assert_eq!(aether_home(&under_cap, Tidewardens, &rules()), 149);
    }

    #[test]
    fn the_finder_banks_its_hold_when_it_loses() {
        // V2 L2052: "A finder, win or lose"
        let lost = report(
            Some(Ironcrown),
            CommandCore,
            (450, 1050),
            (3, 3),
            (4, 1),
            (250, 500),
        );
        assert_eq!(aether_home(&lost, Tidewardens, &rules()), 250);
    }

    #[test]
    fn the_loser_takes_the_dissent() {
        assert_eq!(dissent_to(&testkit::report_a(), &rules()), Some(Ironcrown));
        assert_eq!(
            dissent_to(&testkit::report_c(), &rules()),
            Some(Tidewardens)
        );
    }

    #[test]
    fn no_dissent_on_a_draw_or_a_surrender_inside_8_minutes() {
        assert_eq!(dissent_to(&testkit::report_d(), &rules()), None);
        let mut surrender = report(
            Some(Tidewardens),
            Surrender,
            (900, 600),
            (1, 0),
            (0, 0),
            (200, 200),
        );
        surrender.end_tick = 9_599;
        assert_eq!(dissent_to(&surrender, &rules()), None);
        surrender.end_tick = 9_600;
        assert_eq!(dissent_to(&surrender, &rules()), Some(Ironcrown));
    }
}
