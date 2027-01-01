//! Whether the hinted work loses the purse Aim by all that the player can know on its day.
//!
//! Only the purse can be lost for certain. Work moves no measure, a use that loses an Aim is not
//! hinted, and a question that other work shuts out goes before that work.

use crate::{
    covenant,
    data::HomeData,
    docket::projected_end,
    jobs::{self, JobChoice},
    ledger::{HomeState, Job},
    next_step::{
        NextStep, PurseAim, Work, WorkEnd,
        forecast::purse_aim,
        player::{BENCH_2, after, assign},
        project_on, state_of, work_on,
    },
    sim::HomeSim,
    tender,
    time::Day,
};
use af_sim::fixed::{Aether60, aether};

/// Until the Weighing the battle can still bring any purse to its Aim.
pub(super) fn loses_the_purse_aim_for_certain(sim: &HomeSim, hint: &NextStep) -> bool {
    let NextStep::PutToWork { work, .. } = hint else {
        return false;
    };
    let battle_is_over = sim.ledger().day > sim.data().tender.weighing_day;
    let at_work = after(sim, assign(work.bench, work.job.clone()));
    battle_is_over
        && lack_after_the_nets(sim) <= 0
        && lack_after_the_nets(&at_work) > most_a_finding_brings(sim.data(), work)
}

/// What the purse lacks for its Aim at the Month's end with all the nets that can still be mended,
/// and nothing where it comes to the Aim.
fn lack_after_the_nets(sim: &HomeSim) -> Aether60 {
    match purse_aim(&state_of(sim), sim.data()) {
        PurseAim::Kept => 0,
        PurseAim::OutOfReach { lacks } => {
            let pay = aether(sim.data().jobs.mending_nets.pays_aether.into());
            lacks - pay * i64::from(rounds_of_nets_to_begin(sim))
        }
    }
}

/// The rounds of nets that are not begun and still end in the Month.
fn rounds_of_nets_to_begin(sim: &HomeSim) -> Day {
    let (data, state) = (sim.data(), state_of(sim));
    let round = jobs::needed(
        data,
        &Job::MendingNets,
        covenant::tables_in_effect(&state, data),
    );
    let last_day = data.clock.month_days;
    let rounds_behind = |day: Day| last_day.saturating_sub(day) / round;
    match work_on(sim, BENCH_2, JobChoice::MendingNets).map(|nets| nets.end) {
        Some(WorkEnd::OnDay(end)) => 1 + rounds_behind(end),
        Some(WorkEnd::AfterTheMonth) => 0,
        None => rounds_behind(day_bench_2_is_free(&state, data)),
    }
}

fn day_bench_2_is_free(state: &HomeState, data: &HomeData) -> Day {
    let bench = &state.ledger.benches[usize::from(BENCH_2.0)];
    let end_of_work = project_on(state, BENCH_2).and_then(|work| projected_end(state, data, work));
    let last_day_away = bench.away.as_ref().map(|away| away.back_on - 1);
    end_of_work
        .into_iter()
        .chain(last_day_away)
        .max()
        .unwrap_or(state.ledger.day)
}

/// The most that the finding of `work` can bring to the purse: its quiet dividend, and what its best
/// use gleans on each day left.
fn most_a_finding_brings(data: &HomeData, work: &Work) -> Aether60 {
    let (JobChoice::Research { discovery }, WorkEnd::OnDay(proof_day)) = (&work.job, work.end)
    else {
        return 0;
    };
    let uses = tender::options_of(data, discovery).into_iter();
    let gleaned = uses.map(|option| option.effect.glean_per_day).max();
    let days_left = i64::from(data.clock.month_days - proof_day);
    aether(data.quiet_say.aether.into()) + aether(gleaned.unwrap_or(0).max(0).into()) * days_left
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        data::JobKind,
        next_step::{fixtures::covenant_month_at, next_step, player::home_with_the_pack},
        testkit::{act_accepted, with_purse},
    };

    /// Whether the hint of day 21, with the nets at work, loses the Aim of `purse` for certain.
    fn is_lost_for_certain(purse: i64) -> bool {
        let month = covenant_month_at(home_with_the_pack(), 21);
        let mut sim = with_purse(&month, aether(purse));
        act_accepted(&mut sim, assign(BENCH_2, JobChoice::MendingNets));
        let hint = next_step(&sim);
        let NextStep::PutToWork { work, .. } = &hint else {
            panic!("{hint:?}");
        };
        assert_eq!(work.job.kind(), JobKind::Research);
        loses_the_purse_aim_for_certain(&sim, &hint)
    }

    #[test]
    fn a_loss_is_certain_where_neither_nets_nor_the_finding_can_pay_for_it() {
        // 25 dusks of 15, the nets of day 28 and two rounds behind them bring 555, Storm Salt 100,
        // and its price is 200. So 345 in the purse come to 800.
        assert!(!is_lost_for_certain(345));
        assert!(is_lost_for_certain(344));
        // Without the research 245 come to 800 by the nets alone.
        assert!(is_lost_for_certain(245));
        assert!(!is_lost_for_certain(244));
    }
}
