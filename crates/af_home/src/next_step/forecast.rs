//! What the purse and the measures come to by the Month's end, with all that is certain to come.

use crate::{
    command::Prompt,
    covenant,
    data::HomeData,
    docket::projected_end,
    events::Pending,
    jobs,
    ledger::{Bench, EchoState, HomeState, Job, Project},
    purse,
    summary::{Aim, purse_target},
    tender::{self, TenderOption},
    time::{Day, dusk_of},
};
use af_cards::use_row::Measure;
use af_sim::fixed::{Aether60, aether};
use std::iter;

/// Whether the purse comes to its Aim by the Month's end with what is certain to come.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PurseAim {
    Kept,
    /// Only a battle, an event or work not yet begun could still bring what it `lacks`.
    OutOfReach {
        lacks: Aether60,
    },
}

/// The Aim that a use brings nearer: the points it lacks at the Month's end without the use, and
/// the points the use gives.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ShortAim {
    pub aim: Aim,
    pub lacks: i32,
    pub gains: i32,
}

/// An Aim that an order loses, or leaves further off than it is: its measure at the Month's end
/// without the order and with it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct HarmedAim {
    pub aim: Aim,
    pub from: i32,
    pub to: i32,
}

/// Where a measure with an Aim stands at the Month's end, `without` a use and `with` it.
pub(super) struct Outlook {
    aim: Aim,
    target: i32,
    without: i32,
    with: i32,
}

impl Outlook {
    pub(super) fn is_helped(&self) -> bool {
        self.without < self.target && self.without < self.with
    }

    /// Whether the use loses the Aim, or leaves it further off than it is.
    fn is_harmed(&self) -> bool {
        self.with < self.target && self.with < self.without
    }

    pub(super) fn short_aim(&self) -> ShortAim {
        ShortAim {
            aim: self.aim,
            lacks: self.target - self.without,
            gains: self.with - self.without,
        }
    }

    fn harmed_aim(&self) -> HarmedAim {
        HarmedAim {
            aim: self.aim,
            from: self.without,
            to: self.with,
        }
    }
}

/// The Aims that a use puts further off, once it is `built` in the home as it is `now`.
pub(super) fn harmed_aims(now: &HomeState, built: &HomeState, data: &HomeData) -> Vec<HarmedAim> {
    let outlooks = outlooks(now, built, data);
    let harmed = outlooks.iter().filter(|outlook| outlook.is_harmed());
    harmed.map(Outlook::harmed_aim).collect()
}

fn measures_with_an_aim(data: &HomeData) -> [(Aim, Measure, i32); 2] {
    [
        (Aim::Hearth, Measure::Hearth, data.aims.hearth),
        (Aim::Guard, Measure::Guard, data.aims.guard),
    ]
}

/// How the measures with an Aim end in the home as it is `now`, and once a use is `built`.
pub(super) fn outlooks(now: &HomeState, built: &HomeState, data: &HomeData) -> [Outlook; 2] {
    measures_with_an_aim(data).map(|(aim, measure, target)| Outlook {
        aim,
        target,
        without: measure_at_the_close(now, data, measure),
        with: measure_at_the_close(built, data, measure),
    })
}

/// The first Aim that is short in the home as it is `now` and nearer once the use is `built`.
pub(super) fn short_aim_helped(
    now: &HomeState,
    built: &HomeState,
    data: &HomeData,
) -> Option<ShortAim> {
    let outlooks = outlooks(now, built, data);
    let mut outlooks = outlooks.iter();
    outlooks
        .find(|outlook| outlook.is_helped())
        .map(Outlook::short_aim)
}

/// Whether an Aim that is met in the home as it is `now` is missed once the use is `built`. An Aim
/// that is missed either way is not lost by the use.
pub(super) fn loses_an_aim(now: &HomeState, built: &HomeState, data: &HomeData) -> bool {
    let without = aims_met_at_the_close(now, data);
    let with = aims_met_at_the_close(built, data);
    without
        .iter()
        .zip(with)
        .any(|(met, still_met)| *met && !still_met)
}

/// Whether Hearth, Guard and the purse each come to their Aim.
fn aims_met_at_the_close(state: &HomeState, data: &HomeData) -> [bool; 3] {
    let [hearth, guard] = measures_with_an_aim(data)
        .map(|(_, measure, target)| measure_at_the_close(state, data, measure) >= target);
    [hearth, guard, purse_aim(state, data) == PurseAim::Kept]
}

/// The points by which the best use of `discovery`, built at a Say, brings Hearth and Guard nearer
/// to the Aims they are short of.
pub(super) fn most_points_for_short_aims(
    state: &HomeState,
    data: &HomeData,
    discovery: &str,
) -> i32 {
    let lacks = lacks_for_aims(state, data);
    let points_of = |option: TenderOption| -> i32 {
        let points = lacks.map(|(measure, lack)| gain_of(&option, measure).clamp(0, lack));
        points.iter().sum()
    };
    let options = tender::options_of(data, discovery).into_iter();
    options.map(points_of).max().unwrap_or(0)
}

/// Whether a use of `discovery`, built at a Say, brings Hearth or Guard to an Aim it is short of.
pub(super) fn can_win_a_short_aim(state: &HomeState, data: &HomeData, discovery: &str) -> bool {
    let lacks = lacks_for_aims(state, data);
    let mut options = tender::options_of(data, discovery).into_iter();
    options.any(|option| {
        let mut lacks = lacks.iter();
        lacks.any(|(measure, lack)| *lack > 0 && gain_of(&option, *measure) >= *lack)
    })
}

/// The points that Hearth and Guard each lack for their Aim at the Month's end; 0 where it is met.
fn lacks_for_aims(state: &HomeState, data: &HomeData) -> [(Measure, i32); 2] {
    measures_with_an_aim(data).map(|(_, measure, target)| {
        let lack = target - measure_at_the_close(state, data, measure);
        (measure, lack.max(0))
    })
}

fn gain_of(option: &TenderOption, measure: Measure) -> i32 {
    let moves = option.effect.measures.iter();
    let moves = moves.filter(|(moved, _)| *moved == measure);
    moves.map(|(_, by)| by).sum()
}

/// What `measure` comes to by the changes that the ledger already holds: those of events, of a
/// queued Echo and of shelves not up yet.
pub(super) fn measure_at_the_close(state: &HomeState, data: &HomeData, measure: Measure) -> i32 {
    let ledger = &state.ledger;
    let today = ledger.measures.get(measure);
    let today = today.expect("Hearth and Guard are moving measures");
    let by_events = ledger.pending.iter().filter_map(|effect| match effect {
        Pending::Measure {
            day,
            measure,
            delta,
            ..
        } => Some((*day, *measure, *delta)),
        Pending::Income { .. } => None,
    });
    let by_the_echo = match ledger.echo {
        EchoState::Queued { day } => Some((day, data.echo.measure, data.echo.delta)),
        EchoState::NotQueued | EchoState::Fired => None,
    };
    let waiting_shelves = ledger.shelves.iter().filter(|shelf| !shelf.built);
    let by_shelves = waiting_shelves.map(|shelf| {
        let up_on = shelf.placed_day + data.shelf.appears_after_days;
        (up_on, Measure::Hearth, data.shelf.hearth)
    });
    let to_come: i32 = by_events
        .chain(by_the_echo)
        .chain(by_shelves)
        .filter(|(day, moved, _)| *day <= last_dawn(data) && *moved == measure)
        .map(|(_, _, delta)| delta)
        .sum();
    data.clamp.limit(today + to_come)
}

/// The dawn that closes the Month: it still brings what is due that day.
fn last_dawn(data: &HomeData) -> Day {
    data.clock.month_days + 1
}

pub(super) fn purse_aim(state: &HomeState, data: &HomeData) -> PurseAim {
    let lacks = aether(purse_target(data)) - purse_at_the_close(state, data);
    if lacks > 0 {
        PurseAim::OutOfReach { lacks }
    } else {
        PurseAim::Kept
    }
}

/// What the purse holds and what is certain to come into it. What a battle, an event or work not
/// yet begun may bring is not.
fn purse_at_the_close(state: &HomeState, data: &HomeData) -> Aether60 {
    state.ledger.aether
        + income_to_come(state, data)
        + nets_pay_to_come(state, data)
        + pay_of_returning_benches(state, data)
        + quiet_dividends_to_come(state, data)
}

/// The income of every dusk left; an event's share ends before the dusk of its `until_day`.
fn income_to_come(state: &HomeState, data: &HomeData) -> Aether60 {
    let ended_by = |dusk: Day| -> Aether60 {
        let pending = state.ledger.pending.iter();
        let ended = pending.filter_map(|effect| match effect {
            Pending::Income {
                until_day,
                aether_per_day,
                ..
            } if *until_day <= dusk => Some(aether((*aether_per_day).into())),
            Pending::Income { .. } | Pending::Measure { .. } => None,
        });
        ended.sum()
    };
    let today = purse::income_per_day(state, data);
    (1..=data.clock.month_days)
        .filter(|day| dusk_of(*day) >= state.tick)
        .map(|day| today - ended_by(day))
        .sum()
}

fn nets_pay_to_come(state: &HomeState, data: &HomeData) -> Aether60 {
    let benches = state.ledger.benches.iter();
    let ends = benches.flat_map(|bench| ends_of_nets(state, data, bench));
    ends.map(|_| aether(data.jobs.mending_nets.pays_aether.into()))
        .sum()
}

/// The days within the Month on which the nets on `bench` are mended: those at work now, and the
/// fixed rounds that follow by themselves.
fn ends_of_nets(state: &HomeState, data: &HomeData, bench: &Bench) -> impl Iterator<Item = Day> {
    let nets = &data.jobs.mending_nets;
    let is_fixed = bench.id.0 == nets.fixed_bench;
    let round = jobs::needed(
        data,
        &Job::MendingNets,
        covenant::tables_in_effect(state, data),
    );
    let first = project_on(state, bench)
        .filter(|project| project.job == Job::MendingNets)
        .and_then(|project| projected_end(state, data, project.id));
    let next = move |end: &Day| (is_fixed && *end <= nets.fixed_to_day).then_some(end + round);
    iter::successors(first, next).take_while(|end| *end <= data.clock.month_days)
}

fn project_on<'a>(state: &'a HomeState, bench: &Bench) -> Option<&'a Project> {
    state.ledger.projects.get(&bench.project?)
}

fn pay_of_returning_benches(state: &HomeState, data: &HomeData) -> Aether60 {
    let away = state.ledger.benches.iter().filter_map(|bench| bench.away);
    away.filter(|away| away.back_on <= last_dawn(data))
        .map(|away| away.pay_on_return)
        .sum()
}

/// A finding that no Weighing takes pays its dividend for whatever use the player names, unless a
/// rival bids for it. So the dividend is certain once its Trial is settled without a bid.
fn quiet_dividends_to_come(state: &HomeState, data: &HomeData) -> Aether60 {
    let proved = covenant::quiet_findings(state, data);
    let on_benches = state.ledger.benches.iter();
    let coming = on_benches.filter_map(|bench| quiet_finding_to_come(state, data, bench));
    proved
        .chain(coming)
        .filter(|finding| covenant::quiet_bid(&state.ledger, data, finding).is_none())
        .map(|_| aether(data.quiet_say.aether.into()))
        .sum()
}

/// The finding that `bench` proves within the Month, its Trial settled, for no Weighing to take.
fn quiet_finding_to_come<'a>(
    state: &'a HomeState,
    data: &HomeData,
    bench: &Bench,
) -> Option<&'a str> {
    let project = project_on(state, bench)?;
    let Job::Research { discovery } = &project.job else {
        return None;
    };
    let card = Prompt::Trial {
        discovery: discovery.clone(),
    };
    let is_settled = project.trial_fired && !state.ledger.prompts.contains(&card);
    let end = projected_end(state, data, project.id)?;
    let is_quiet = end <= data.clock.month_days && !tender::weighing_takes(state, data, end);
    (is_settled && is_quiet).then_some(discovery.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        command::HomeAction,
        ids::PlotId,
        ledger::{Shelf, TrialManner},
        measures::Cause,
        next_step::{
            fixtures::{
                build, build_that_harms, choose_trial, covenant_month_at, lamp_out_with,
                run_until_the_trial, shelf_on_the_first_plot, the_season_board,
                trial_beside_the_call,
            },
            next_step,
            player::BENCH_2,
            state_of,
        },
        sim::HomeSim,
        testkit::{
            act_accepted, dismiss_start_card, home, open_event, run_quietly_to_tick, run_to_close,
        },
        time::dawn_of,
    };

    fn purse_at_the_close_of(sim: &HomeSim) -> Aether60 {
        purse_at_the_close(&state_of(sim), sim.data())
    }

    #[test]
    fn what_is_certain_to_come_is_what_a_month_left_alone_brings() {
        let mut sim = home();
        dismiss_start_card(&mut sim);
        // 45 dusks, and the fixed nets on day 10 and day 20.
        let without_events = aether(400 + 45 * 15 + 2 * 60);
        assert_eq!(purse_at_the_close_of(&sim), without_events);
        run_quietly_to_tick(&mut sim, dawn_of(31) + 1);
        // The quiet answers cost 30 and 40, and the torn net 5 at each of 10 dusks.
        let with_events = without_events - aether(30 + 40 + 50);
        assert_eq!(purse_at_the_close_of(&sim), with_events);
        run_to_close(&mut sim);
        assert_eq!(sim.ledger().aether, with_events);
    }

    #[test]
    fn the_pay_of_a_bench_sent_out_is_certain() {
        let mut sim = covenant_month_at(home(), 36);
        let before = purse_at_the_close_of(&sim);
        open_event(&mut sim, "lantern-bloom");
        let send_out = HomeAction::AnswerEvent {
            id: "lantern-bloom".into(),
            choice: "nets".into(),
            bench: Some(BENCH_2),
            project: None,
        };
        act_accepted(&mut sim, send_out);
        assert_eq!(purse_at_the_close_of(&sim), before + aether(45));
    }

    #[test]
    fn a_quiet_dividend_is_certain_only_once_its_trial_is_closed() {
        for (manner, certain) in [(TrialManner::Closed, aether(100)), (TrialManner::Open, 0)] {
            let mut sim = trial_beside_the_call();
            let unanswered = purse_at_the_close_of(&sim);
            act_accepted(&mut sim, choose_trial("PLA-2d", manner));
            assert_eq!(purse_at_the_close_of(&sim), unanswered + certain);
        }
    }

    fn hearth_moves_on(day: Day, delta: i32) -> Pending {
        measure_moves_on(day, Measure::Hearth, delta)
    }

    fn measure_moves_on(day: Day, measure: Measure, delta: i32) -> Pending {
        let cause = Cause::EventEnded {
            id: "mist-net-tear".into(),
        };
        Pending::Measure {
            day,
            measure,
            delta,
            cause,
        }
    }

    #[test]
    fn a_fall_that_is_still_to_come_counts_against_an_aim() {
        // The Season Board gives 1 Hearth and takes 1 Guard. With 61 it would lose the Guard Aim,
        // with 60 the fall loses it anyway.
        let guard_falls = HarmedAim {
            aim: Aim::Guard,
            from: 59,
            to: 58,
        };
        let board = build_that_harms("PLA-2c.People", Aim::Hearth, 1, guard_falls);
        let shelf = run_until_the_trial(shelf_on_the_first_plot(PurseAim::Kept));
        for (guard, expected) in [(60, board), (61, shelf)] {
            let mut sim = lamp_out_with(57, guard, aether(800));
            let falls = measure_moves_on(41, Measure::Guard, -1);
            sim.state_mut().ledger.pending.push(falls);
            assert_eq!(next_step(&sim), expected, "Guard {guard}");
        }
    }

    #[test]
    fn a_rise_that_is_still_to_come_leaves_nothing_to_help() {
        let mut by_an_event = lamp_out_with(57, 61, aether(800));
        let rises = hearth_moves_on(40, 1);
        by_an_event.state_mut().ledger.pending.push(rises);
        let time_runs = run_until_the_trial(the_season_board(PurseAim::Kept));
        assert_eq!(next_step(&by_an_event), time_runs);

        let mut by_a_shelf = lamp_out_with(57, 61, aether(800));
        by_a_shelf.state_mut().ledger.shelves.push(Shelf {
            plot: PlotId(0),
            placed_day: 31,
            built: false,
        });
        assert_eq!(next_step(&by_a_shelf), time_runs);
    }

    #[test]
    fn a_change_after_the_month_does_not_count() {
        let mut sim = lamp_out_with(57, 61, aether(800));
        let too_late = hearth_moves_on(47, 1);
        sim.state_mut().ledger.pending.push(too_late);
        let expected = build("PLA-2c.People", Aim::Hearth, 1);
        assert_eq!(next_step(&sim), expected);
    }

    #[test]
    fn a_queued_echo_pays_for_what_a_use_takes_from_hearth() {
        // Fallow Trim gives 1 Guard and takes 1 Hearth.
        let mut sim = lamp_out_with(58, 59, aether(800));
        let shelf = shelf_on_the_first_plot(PurseAim::Kept);
        assert_eq!(next_step(&sim), run_until_the_trial(shelf));
        sim.state_mut().ledger.echo = EchoState::Queued { day: 35 };
        let expected = build("PLA-2c.Planet", Aim::Guard, 1);
        assert_eq!(next_step(&sim), expected);
    }
}
