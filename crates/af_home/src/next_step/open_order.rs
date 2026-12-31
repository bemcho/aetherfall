//! The order that is told while time runs, of all that the player could give.

use super::{
    Work, WorkEnd,
    forecast::{HarmedAim, Outlook, PurseAim, outlooks, purse_aim},
    home_after, home_after_building, state_of,
};
use crate::{command::HomeAction, ids::PlotId, ledger::HomeState, shelf, sim::HomeSim};
use af_sim::fixed::{Aether60, aether};

/// An order that the player could give now. No rule recommends it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum OpenOrder {
    PutToWork(Work),
    BuildUse {
        use_id: String,
        price: Aether60,
        /// Where the purse Aim stands once the use is built.
        purse_aim: PurseAim,
        /// The Aims that the use puts further off.
        harms: Vec<HarmedAim>,
    },
    PlaceShelf {
        plot: PlotId,
        price: Aether60,
        /// Where the purse Aim stands once the shelf is placed.
        purse_aim: PurseAim,
    },
}

impl OpenOrder {
    fn purse_aim(&self) -> PurseAim {
        match self {
            Self::PutToWork(Work { purse_aim, .. })
            | Self::BuildUse { purse_aim, .. }
            | Self::PlaceShelf { purse_aim, .. } => *purse_aim,
        }
    }

    fn harms_an_aim(&self) -> bool {
        matches!(self, Self::BuildUse { harms, .. } if !harms.is_empty())
    }

    fn is_too_late_for_the_month(&self) -> bool {
        matches!(self, Self::PutToWork(work) if work.end == WorkEnd::AfterTheMonth)
    }

    fn is_paid_in_vain(&self) -> bool {
        matches!(self, Self::PutToWork(work) if work.price > 0) && self.is_too_late_for_the_month()
    }
}

/// The one that is told of all the orders open now:
/// 1. An order that harms an Aim is told only where every open order does.
/// 2. Work that ends after the Month brings nothing in it, and goes behind the rest. Of such work,
///    what is free goes first.
/// 3. An order that keeps the purse Aim goes before one that costs it.
/// 4. Then work goes first, for an idle Bench loses a bench-day at each dusk. A use goes next: it
///    can bring Aether each day, or cost it. A shelf loses nothing by waiting for its last day.
///
/// Every action that is no order here answers a card, which has a rule above, or stops a job.
pub(super) fn open_order(sim: &HomeSim, work: Vec<Work>) -> Option<OpenOrder> {
    let work = work.into_iter().map(OpenOrder::PutToWork);
    let orders = work.chain(open_uses(sim)).chain(open_plots(sim));
    orders.min_by_key(|order| {
        let costs_the_aim = order.purse_aim() != PurseAim::Kept;
        (
            order.harms_an_aim(),
            order.is_too_late_for_the_month(),
            order.is_paid_in_vain(),
            costs_the_aim,
        )
    })
}

fn open_uses(sim: &HomeSim) -> impl Iterator<Item = OpenOrder> {
    let now = state_of(sim);
    sim.buttons().into_iter().filter_map(move |button| {
        let built = home_after_building(sim, &button)?;
        let outlooks = outlooks(&now, &built, sim.data());
        let harmed = outlooks.iter().filter(|outlook| outlook.is_harmed());
        Some(OpenOrder::BuildUse {
            use_id: button.use_id,
            price: button.price,
            purse_aim: purse_aim(&built, sim.data()),
            harms: harmed.map(Outlook::harmed_aim).collect(),
        })
    })
}

fn open_plots(sim: &HomeSim) -> impl Iterator<Item = OpenOrder> {
    let rules = &sim.data().shelf;
    (0..rules.plots).map(PlotId).filter_map(move |plot| {
        let placed = home_after_placing(sim, plot)?;
        Some(OpenOrder::PlaceShelf {
            plot,
            price: aether(rules.aether.into()),
            purse_aim: purse_aim(&placed, sim.data()),
        })
    })
}

fn home_after_placing(sim: &HomeSim, plot: PlotId) -> Option<HomeState> {
    home_after(sim, &HomeAction::PlaceShelf { plot }, |state| {
        shelf::place(state, sim.data(), &mut vec![], plot)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        jobs::JobChoice,
        ledger::Shelf,
        next_step::{
            WorkStart,
            fixtures::{
                covenant_month_at, lamp_out_with, open_while_time_runs, out_of_reach_by,
                run_until_the_trial, shelf_on_the_first_plot,
            },
            next_step,
            player::{BENCH_1, BENCH_2, assign, build_use, research},
            work_on,
        },
        summary::Aim,
        testkit::{
            act_accepted, carried, dismiss_start_card, home, run_quietly_to_tick, to_covenant,
            with_purse,
        },
        time::dawn_of,
    };
    use af_cards::use_row::Area;
    use af_sim::ids::Faction;

    fn ready_use(use_id: &str) -> JobChoice {
        JobChoice::ReadyUse {
            use_id: use_id.into(),
        }
    }

    fn ready_the_season_board(end: WorkEnd, lacks: Aether60) -> OpenOrder {
        OpenOrder::PutToWork(Work {
            bench: BENCH_1,
            job: ready_use("PLA-2c.People"),
            start: WorkStart::Begin,
            price: 0,
            end,
            purse_aim: out_of_reach_by(lacks),
        })
    }

    #[test]
    fn a_use_to_ready_is_open_on_a_bench_that_no_rule_puts_to_work() {
        let mut sim = with_purse(&covenant_month_at(home(), 21), 0);
        act_accepted(&mut sim, assign(BENCH_2, JobChoice::MendingNets));
        // 25 dusks of 15 bring 375, the nets 60.
        let ready = ready_the_season_board(WorkEnd::OnDay(24), aether(365));
        assert_eq!(open_while_time_runs(&sim), Some(ready));
    }

    #[test]
    fn work_that_ends_after_the_month_is_told_as_such() {
        let sim = with_purse(&covenant_month_at(home(), 45), 0);
        let ready = ready_the_season_board(WorkEnd::AfterTheMonth, aether(785));
        assert_eq!(open_while_time_runs(&sim), Some(ready));
    }

    #[test]
    fn a_shelf_is_told_before_work_that_ends_after_the_month() {
        let mut sim = home();
        dismiss_start_card(&mut sim);
        run_quietly_to_tick(&mut sim, dawn_of(40) + 1);
        assert!(sim.offers(BENCH_2).contains(&JobChoice::MendingNets));
        let shelf = shelf_on_the_first_plot(PurseAim::Kept);
        assert_eq!(open_while_time_runs(&sim), Some(shelf));
    }

    #[test]
    fn an_order_that_keeps_the_purse_aim_is_told_before_one_that_costs_it() {
        let mut sim = lamp_out_with(60, 62, aether(1_000));
        act_accepted(&mut sim, build_use("PLA-2c.People"));
        assert_eq!(sim.buttons().len(), 1);
        // 15 dusks of 18 and the nets bring 330: the shelf leaves 800, a use for 100 cannot.
        let sim = with_purse(&sim, aether(560));
        let shelf = shelf_on_the_first_plot(PurseAim::Kept);
        assert_eq!(open_while_time_runs(&sim), Some(shelf));
    }

    #[test]
    fn an_order_that_harms_an_aim_is_told_where_no_other_is_open_and_names_the_harm() {
        let mut sim = lamp_out_with(57, 60, aether(800));
        let shelves = [PlotId(0), PlotId(1)].map(|plot| Shelf {
            plot,
            placed_day: 1,
            built: true,
        });
        sim.state_mut().ledger.shelves = shelves.to_vec();
        let guard_falls = HarmedAim {
            aim: Aim::Guard,
            from: 60,
            to: 59,
        };
        let board = OpenOrder::BuildUse {
            use_id: "PLA-2c.People".into(),
            price: aether(100),
            purse_aim: PurseAim::Kept,
            harms: vec![guard_falls],
        };
        assert_eq!(next_step(&sim), run_until_the_trial(board));
    }

    #[test]
    fn of_work_that_ends_after_the_month_the_free_is_told_before_the_paid() {
        let mut sim = home();
        to_covenant(&mut sim, Area::Science, carried(Faction::Tidewardens));
        run_quietly_to_tick(&mut sim, dawn_of(43) + 1);
        let sim = with_purse(&sim, aether(1_000));
        let storm_salt = work_on(&sim, BENCH_1, research("PLA-2d")).unwrap();
        let in_vain = (storm_salt.price, storm_salt.end);
        assert_eq!(in_vain, (aether(200), WorkEnd::AfterTheMonth));
        let ready = OpenOrder::PutToWork(Work {
            bench: BENCH_1,
            job: ready_use("PLA-2c.People"),
            start: WorkStart::Begin,
            price: 0,
            end: WorkEnd::AfterTheMonth,
            purse_aim: PurseAim::Kept,
        });
        assert_eq!(open_while_time_runs(&sim), Some(ready));
    }

    #[test]
    fn a_readying_stopped_on_one_bench_goes_on_on_the_other() {
        let mut sim = with_purse(&covenant_month_at(home(), 39), aether(1_000));
        // Both far above their Aims, so that no use is worth building.
        let measures = &mut sim.state_mut().ledger.measures;
        (measures.hearth, measures.guard) = (65, 65);
        act_accepted(&mut sim, assign(BENCH_1, ready_use("PLA-2c.Planet")));
        run_quietly_to_tick(&mut sim, dawn_of(40) + 1);
        act_accepted(&mut sim, HomeAction::Stop { bench: BENCH_1 });
        act_accepted(&mut sim, assign(BENCH_1, research("PLA-2d")));
        // 1 of its 4 bench-days is done. The Season Board, not begun, stands before it in the hall.
        let goes_on = OpenOrder::PutToWork(Work {
            bench: BENCH_2,
            job: ready_use("PLA-2c.Planet"),
            start: WorkStart::GoOn,
            price: 0,
            end: WorkEnd::OnDay(42),
            purse_aim: PurseAim::Kept,
        });
        assert_eq!(open_while_time_runs(&sim), Some(goes_on));
    }

    #[test]
    fn a_job_that_could_be_stopped_is_not_told_as_open() {
        let mut sim = covenant_month_at(home(), 21);
        act_accepted(&mut sim, assign(BENCH_1, research("PLA-2d")));
        act_accepted(&mut sim, assign(BENCH_2, JobChoice::MendingNets));
        let sim = with_purse(&sim, 0);
        for bench in [BENCH_1, BENCH_2] {
            assert_eq!(sim.check(&HomeAction::Stop { bench }), Ok(()));
        }
        assert_eq!(open_while_time_runs(&sim), None);
    }

    #[test]
    fn nothing_is_open_with_both_benches_at_work_and_a_purse_too_small_for_a_shelf() {
        let mut sim = covenant_month_at(home(), 21);
        act_accepted(&mut sim, assign(BENCH_1, research("PLA-2d")));
        act_accepted(&mut sim, assign(BENCH_2, JobChoice::MendingNets));
        let too_poor = with_purse(&sim, aether(90) - 1);
        assert_eq!(open_while_time_runs(&too_poor), None);
        let shelf = shelf_on_the_first_plot(out_of_reach_by(aether(365)));
        let just_enough = with_purse(&sim, aether(90));
        assert_eq!(open_while_time_runs(&just_enough), Some(shelf));
    }
}
