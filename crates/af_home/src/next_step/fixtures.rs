//! The homes and the hints that the tests of more than one file use.

use super::{
    HarmedAim, NextStep, OpenOrder, PurseAim, ShortAim, next_step,
    player::{BENCH_1, BENCH_2, assign, research},
};
use crate::{
    command::HomeAction,
    ids::PlotId,
    jobs::JobChoice,
    ledger::TrialManner,
    measures::Measures,
    sim::HomeSim,
    summary::Aim,
    testkit::{
        act_accepted, close, home, run_quietly_to_tick, start_day1, to_covenant, with_purse,
    },
    time::{Day, dawn_of, dusk_of},
};
use af_cards::use_row::Area;
use af_sim::{
    fixed::{Aether60, aether},
    ids::Faction,
};

/// Just after the dawn of `day` in a Month whose lamp, lit for Season Tables, goes out on
/// day 31. Bench 1 is idle from the start, Bench 2 once its fixed nets are done on day 20.
pub(super) fn covenant_month_at(mut sim: HomeSim, day: Day) -> HomeSim {
    to_covenant(&mut sim, Area::Science, close(Faction::Tidewardens));
    run_quietly_to_tick(&mut sim, dawn_of(day) + 1);
    sim
}

pub(super) fn choose_trial(discovery: &str, manner: TrialManner) -> HomeAction {
    HomeAction::ChooseTrial {
        discovery: discovery.into(),
        manner,
    }
}

/// The dawn of day 15 with the Call open, and beside it the Trial of Storm Salt, which was
/// begun on the evening Long Count was proved.
pub(super) fn trial_beside_the_call() -> HomeSim {
    let mut sim = home();
    start_day1(&mut sim);
    run_quietly_to_tick(&mut sim, dusk_of(10) + 1);
    let area = Area::Science;
    act_accepted(&mut sim, HomeAction::FileTender { area });
    act_accepted(&mut sim, assign(BENCH_1, research("PLA-2d")));
    run_quietly_to_tick(&mut sim, dawn_of(15) + 1);
    sim
}

pub(super) fn out_of_reach_by(lacks: Aether60) -> PurseAim {
    PurseAim::OutOfReach { lacks }
}

/// The dawn the lamp goes out, both Benches at work, `hearth`, `guard` and `purse` as given.
/// Fifteen dusks are left, and each brings 15 Aether.
pub(super) fn lamp_out_with(hearth: i32, guard: i32, purse: Aether60) -> HomeSim {
    let mut sim = with_purse(&covenant_month_at(home(), 31), aether(1_000));
    act_accepted(&mut sim, assign(BENCH_1, research("PLA-2d")));
    act_accepted(&mut sim, assign(BENCH_2, JobChoice::MendingNets));
    let ledger = &mut sim.state_mut().ledger;
    ledger.pending.clear();
    ledger.aether = purse;
    ledger.measures = Measures {
        hearth,
        guard,
        ..ledger.measures
    };
    sim
}

/// The use, for an Aim that lacks `lacks` and gains 1.
pub(super) fn build(use_id: &str, aim: Aim, lacks: i32) -> NextStep {
    build_with(use_id, aim, lacks, vec![])
}

/// `build`, for a use that puts another Aim, missed anyway, further off.
pub(super) fn build_that_harms(use_id: &str, aim: Aim, lacks: i32, harm: HarmedAim) -> NextStep {
    build_with(use_id, aim, lacks, vec![harm])
}

fn build_with(use_id: &str, aim: Aim, lacks: i32, harms: Vec<HarmedAim>) -> NextStep {
    NextStep::BuildUse {
        use_id: use_id.into(),
        price: aether(100),
        reason: ShortAim {
            aim,
            lacks,
            gains: 1,
        },
        harms,
    }
}

/// Storm Salt was begun on day 31, so its Trial, on its bench-day 5, is the next peg.
pub(super) fn run_until_the_trial(open: OpenOrder) -> NextStep {
    NextStep::LetTimeRun {
        until: Some(35),
        open: Some(open),
    }
}

pub(super) fn the_season_board(purse_aim: PurseAim) -> OpenOrder {
    OpenOrder::BuildUse {
        use_id: "PLA-2c.People".into(),
        price: aether(100),
        purse_aim,
        harms: vec![],
    }
}

pub(super) fn open_while_time_runs(sim: &HomeSim) -> Option<OpenOrder> {
    match next_step(sim) {
        NextStep::LetTimeRun { open, .. } => open,
        other => panic!("{other:?}"),
    }
}

pub(super) fn shelf_on_the_first_plot(purse_aim: PurseAim) -> OpenOrder {
    OpenOrder::PlaceShelf {
        plot: PlotId(0),
        price: aether(90),
        purse_aim,
    }
}
