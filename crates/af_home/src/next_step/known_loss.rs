//! Whether work loses the purse Aim by all that the player can know on its day. Events to come are
//! not looked at.

use super::{
    PurseAim, Work, WorkEnd,
    forecast::{can_win_a_short_aim, purse_aim},
    project_on, state_of, work_on,
};
use crate::{
    covenant,
    docket::projected_end,
    ids::BenchId,
    jobs::{self, JobChoice},
    ledger::Job,
    sim::HomeSim,
    tender,
    time::Day,
};
use af_sim::fixed::{Aether60, aether};

/// A finding wins no Aim by itself: only its use can, where one is short. The question is an Aim,
/// and may cost another.
pub(super) fn loses_an_aim_for_nothing(sim: &HomeSim, work: &Work) -> bool {
    let JobChoice::Research { discovery } = &work.job else {
        return false;
    };
    loses_the_purse_aim_for_certain(sim, work)
        && !can_win_a_short_aim(&state_of(sim), sim.data(), discovery)
}

/// Until the Weighing the battle can still bring any purse to its Aim.
pub(super) fn loses_the_purse_aim_for_certain(sim: &HomeSim, work: &Work) -> bool {
    let battle_is_over = sim.ledger().day > sim.data().tender.weighing_day;
    if !battle_is_over || work.purse_aim == PurseAim::Kept {
        return false;
    }
    let by_the_nets = pay_of_nets_to_begin(sim);
    lack(purse_aim(&state_of(sim), sim.data())) <= by_the_nets
        && lack(work.purse_aim) > by_the_nets + most_a_finding_pays(sim, work)
}

fn lack(aim: PurseAim) -> Aether60 {
    match aim {
        PurseAim::Kept => 0,
        PurseAim::OutOfReach { lacks } => lacks,
    }
}

/// What the rounds of nets that are not begun yet, and can still end in the Month, pay.
fn pay_of_nets_to_begin(sim: &HomeSim) -> Aether60 {
    let (data, state) = (sim.data(), state_of(sim));
    let nets = &data.jobs.mending_nets;
    let round = jobs::needed(
        data,
        &Job::MendingNets,
        covenant::tables_in_effect(&state, data),
    );
    let rounds_behind = |day: Day| data.clock.month_days.saturating_sub(day) / round;
    let next_round = work_on(sim, BenchId(nets.fixed_bench), JobChoice::MendingNets);
    let rounds = match next_round.map(|work| work.end) {
        Some(WorkEnd::OnDay(end)) => 1 + rounds_behind(end),
        Some(WorkEnd::AfterTheMonth) => 0,
        None => rounds_behind(last_day_taken(sim, BenchId(nets.fixed_bench))),
    };
    aether(nets.pays_aether.into()) * i64::from(rounds)
}

/// The last day on which `bench` is at work or away.
fn last_day_taken(sim: &HomeSim, bench: BenchId) -> Day {
    let state = state_of(sim);
    let end_of_work =
        project_on(&state, bench).and_then(|project| projected_end(&state, sim.data(), project));
    let away = state.ledger.benches[usize::from(bench.0)].away.as_ref();
    end_of_work
        .or(away.map(|away| away.back_on - 1))
        .unwrap_or(state.ledger.day)
}

/// The most that the finding of a research can bring to the purse: its quiet dividend, and what its
/// best use gleans on each day left.
fn most_a_finding_pays(sim: &HomeSim, work: &Work) -> Aether60 {
    let (JobChoice::Research { discovery }, WorkEnd::OnDay(proof_day)) = (&work.job, work.end)
    else {
        return 0;
    };
    let data = sim.data();
    let uses = tender::options_of(data, discovery).into_iter();
    let gleaned = uses.map(|option| option.effect.glean_per_day.max(0)).max();
    let days_left = i64::from(data.clock.month_days - proof_day);
    aether(data.quiet_say.aether.into()) + aether(gleaned.unwrap_or(0).into()) * days_left
}
