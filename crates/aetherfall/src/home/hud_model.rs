//! Read-only projection of the Home purse for the HUD.

use super::hud_format::{benches_line, headroom_line, income_line, purse_aether};
use af_home::{
    data::HomeData,
    ledger::{DiscoveryState, Ledger},
};
use af_sim::fixed::Aether60;

#[derive(Debug, PartialEq, Eq)]
pub struct PurseView {
    pub aether: String,
    pub income: String,
    pub headroom: String,
    pub benches: String,
}

pub fn busy_benches(ledger: &Ledger) -> usize {
    ledger
        .benches
        .iter()
        .filter(|bench| bench.project.is_some() || bench.away.is_some())
        .count()
}

pub fn purse_view(
    ledger: &Ledger,
    data: &HomeData,
    headroom_lp: i32,
    income_per_day: Aether60,
) -> PurseView {
    let discovery = &data.jobs.long_count.discovery;
    // Pausing research frees the bench while the discovery stays Running.
    let holding_lp = if ledger.discoveries.get(discovery) == Some(&DiscoveryState::Running) {
        data.entry(discovery)
            .and_then(|entry| entry.cost)
            .map(|cost| cost.headroom_lp)
    } else {
        None
    };

    PurseView {
        aether: purse_aether(ledger.aether),
        income: income_line(income_per_day),
        headroom: headroom_line(headroom_lp, holding_lp),
        benches: benches_line(busy_benches(ledger), ledger.benches.len()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use af_home::{
        command::{HomeAction, HomeCommand, Prompt},
        ids::BenchId,
        jobs::JobChoice,
        ledger::{Away, AwayReason},
        sim::{HomeSetup, HomeSim},
        time::dawn_of,
    };
    use af_sim::fixed::aether;

    fn home() -> HomeSim {
        HomeSim::new(
            HomeData::builtin().unwrap(),
            &HomeSetup {
                age_seed: 1,
                fast_from_start: false,
            },
        )
        .unwrap()
    }

    fn start_day_one_work(sim: &mut HomeSim) {
        sim.step(&[]);
        let tick = sim.tick();
        sim.step(&[
            HomeCommand {
                tick,
                action: HomeAction::Dismiss(Prompt::StartCard),
            },
            HomeCommand {
                tick,
                action: HomeAction::Assign {
                    bench: BenchId(sim.data().jobs.long_count.bench),
                    job: JobChoice::Research {
                        discovery: sim.data().jobs.long_count.discovery.clone(),
                    },
                },
            },
        ]);
    }

    fn view(sim: &HomeSim) -> PurseView {
        purse_view(sim.ledger(), sim.data(), 200, sim.income_per_day())
    }

    #[test]
    fn day_one_purse_reflects_starting_and_working_balances() {
        let mut sim = home();
        assert_eq!(
            view(&sim),
            PurseView {
                aether: "400".into(),
                income: "+15 a day".into(),
                headroom: "Headroom 200".into(),
                benches: "0 of 2".into(),
            }
        );

        start_day_one_work(&mut sim);
        assert_eq!(
            view(&sim),
            PurseView {
                aether: "200".into(),
                income: "+15 a day".into(),
                headroom: "Headroom 200, holding 20 LP".into(),
                benches: "2 of 2".into(),
            }
        );
    }

    #[test]
    fn paused_research_holds_lp_and_frees_the_bench() {
        let mut sim = home();
        start_day_one_work(&mut sim);
        sim.step(&[HomeCommand {
            tick: sim.tick(),
            action: HomeAction::Stop {
                bench: BenchId(sim.data().jobs.long_count.bench),
            },
        }]);

        let purse = purse_view(sim.ledger(), sim.data(), 250, sim.income_per_day());
        assert_eq!(purse.aether, "200");
        assert_eq!(purse.headroom, "Headroom 250, holding 20 LP");
        assert_eq!(purse.benches, "1 of 2");
    }

    #[test]
    fn proved_research_releases_the_lp() {
        let mut sim = home();
        start_day_one_work(&mut sim);
        for _ in sim.tick()..=dawn_of(12) {
            sim.step(&[]);
        }

        let purse = view(&sim);
        assert_eq!(purse.aether, "425");
        assert_eq!(purse.headroom, "Headroom 200");
        assert_eq!(purse.benches, "1 of 2");
    }

    #[test]
    fn an_away_bench_counts_once_with_or_without_a_project() {
        let mut sim = home();
        let away = Some(Away {
            back_on: 3,
            reason: AwayReason::Nursing,
            pay_on_return: 0,
        });
        let mut ledger = sim.ledger().clone();
        ledger.benches[1].away = away;
        assert_eq!(busy_benches(&ledger), 1);

        sim.step(&[]);
        let mut ledger = sim.ledger().clone();
        assert!(ledger.benches[1].project.is_some());
        ledger.benches[1].away = away;
        assert_eq!(purse_view(&ledger, sim.data(), 200, 0).benches, "1 of 2");
    }

    #[test]
    fn purse_displays_signed_income_supplied_by_the_caller() {
        let sim = home();
        let mut ledger = sim.ledger().clone();
        ledger.aether = 0;
        let purse = purse_view(&ledger, sim.data(), 200, aether(-2));
        assert_eq!(purse.aether, "0");
        assert_eq!(purse.income, "-2 a day");
        assert_eq!(purse_view(&ledger, sim.data(), 200, 0).income, "0 a day");
    }
}
