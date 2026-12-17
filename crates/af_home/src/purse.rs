use crate::{
    command::{HomeEvent, HomeRefusal},
    covenant,
    data::HomeData,
    events::Pending,
    ledger::{HomeState, Ledger},
};
use af_sim::fixed::{Aether60, aether};

/// The base glean, every built use's glean and every income an event still holds; they add up
/// (V2 L1546, H28).
pub fn income_per_day(state: &HomeState, data: &HomeData) -> Aether60 {
    let base = aether(data.income.glean_per_day_aether.into());
    let gleaned_by_uses: Aether60 = covenant::built_effects(state, data)
        .map(|effect| aether(effect.glean_per_day.into()))
        .sum();
    base + gleaned_by_uses + held_by_events(&state.ledger)
}

fn held_by_events(ledger: &Ledger) -> Aether60 {
    let held = ledger.pending.iter().map(|effect| match *effect {
        Pending::Income { aether_per_day, .. } => aether(aether_per_day.into()),
        Pending::Measure { .. } => 0,
    });
    held.sum()
}

pub(crate) fn bank_at_dusk(state: &mut HomeState, data: &HomeData, events: &mut Vec<HomeEvent>) {
    let before = state.ledger.aether;
    state.ledger.aether = (before + income_per_day(state, data)).max(0);
    events.push(HomeEvent::Dusk {
        banked: state.ledger.aether - before,
    });
}

pub(crate) fn pay(state: &mut HomeState, cost: Aether60) -> Result<(), HomeRefusal> {
    if cost > state.ledger.aether {
        return Err(HomeRefusal::NotEnoughAether);
    }
    state.ledger.aether -= cost;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{covenant::state_with_built, measures::BuildFrom, testkit};
    #[test]
    fn the_purse_starts_at_400_and_banks_15_at_each_dusk() {
        // V2 L1536; R39, R4
        let mut sim = testkit::home();
        testkit::dismiss_start_card(&mut sim);
        testkit::run_to_tick(&mut sim, 180);
        assert_eq!(sim.ledger().aether, aether(400));
        let events = testkit::act_nothing(&mut sim); // the step for tick 180
        assert!(events.contains(&HomeEvent::Dusk { banked: aether(15) }));
        assert_eq!(sim.ledger().aether, aether(415));
        assert_eq!(sim.income_per_day(), aether(15));
    }

    #[test]
    fn nothing_is_banked_at_any_other_tick_of_the_day() {
        let mut sim = testkit::home();
        testkit::dismiss_start_card(&mut sim);
        testkit::run_to_tick(&mut sim, 181);
        while sim.tick() < 420 {
            testkit::act_nothing(&mut sim);
            assert_eq!(sim.ledger().aether, aether(415));
        }
        testkit::act_nothing(&mut sim);
        assert_eq!(sim.ledger().aether, aether(430));
    }
    #[test]
    fn pay_takes_the_exact_price_and_refuses_one_sixtieth_less() {
        let mut sim = testkit::home();
        let state = sim.state_mut();
        state.ledger.aether = aether(90);
        assert_eq!(pay(state, aether(90)), Ok(()));
        assert_eq!(state.ledger.aether, 0);
        state.ledger.aether = aether(90) - 1;
        assert_eq!(pay(state, aether(90)), Err(HomeRefusal::NotEnoughAether));
        assert_eq!(state.ledger.aether, aether(90) - 1);
    }
    #[test]
    fn dusk_reports_only_the_actual_loss_when_the_purse_runs_out() {
        let mut sim = testkit::home();
        let mut data = sim.data().clone();
        data.income.glean_per_day_aether = -10;
        sim.state_mut().ledger.aether = 1;
        let mut events = vec![];
        bank_at_dusk(sim.state_mut(), &data, &mut events);
        assert_eq!(events, [HomeEvent::Dusk { banked: -1 }]);
        assert_eq!(sim.ledger().aether, 0);
    }

    #[test]
    fn income_is_15_18_or_13_a_day_by_the_covenant_use() {
        // V2 L1546
        let d = HomeData::builtin().unwrap();
        let income = |built: &[(&str, BuildFrom)]| income_per_day(&state_with_built(built), &d);
        assert_eq!(income(&[]), aether(15));
        assert_eq!(income(&[("PLA-2c.People", BuildFrom::Say)]), aether(18));
        assert_eq!(income(&[("PLA-2c.Planet", BuildFrom::Say)]), aether(13));
        // H28: they add; Aether effects stay whole from a button
        assert_eq!(
            income(&[
                ("PLA-2c.People", BuildFrom::Say),
                ("PLA-2c.Planet", BuildFrom::Button)
            ]),
            aether(16)
        );
    }
}
