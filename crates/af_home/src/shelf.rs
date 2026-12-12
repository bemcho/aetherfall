use crate::{
    command::{HomeEvent, HomeRefusal},
    data::HomeData,
    ids::PlotId,
    ledger::{HomeState, Shelf},
    purse,
    time::Day,
};
use af_sim::fixed::aether;
pub fn last_place_day(data: &HomeData) -> Day {
    data.clock.month_days - data.shelf.appears_after_days + 1
}
pub(crate) fn check_place(
    state: &HomeState,
    data: &HomeData,
    plot: PlotId,
) -> Result<(), HomeRefusal> {
    let l = &state.ledger;
    if plot.0 >= data.shelf.plots {
        return Err(HomeRefusal::UnknownPlot);
    }
    if l.shelves.len() >= usize::from(data.shelf.plots) {
        return Err(HomeRefusal::NoPlotLeft);
    }
    if l.shelves.iter().any(|s| s.plot == plot) {
        return Err(HomeRefusal::PlotTaken);
    }
    if l.day > last_place_day(data) {
        return Err(HomeRefusal::NotOffered);
    }
    if l.aether < aether(data.shelf.aether.into()) {
        return Err(HomeRefusal::NotEnoughAether);
    }
    Ok(())
}
pub(crate) fn place(
    state: &mut HomeState,
    data: &HomeData,
    events: &mut Vec<HomeEvent>,
    plot: PlotId,
) -> Result<(), HomeRefusal> {
    purse::pay(state, aether(data.shelf.aether.into()))?;
    state.ledger.shelves.push(Shelf {
        plot,
        placed_day: state.ledger.day,
        built: false,
    });
    events.push(HomeEvent::ShelfPlaced { plot });
    Ok(())
}
pub(crate) fn appear_at_dawn(state: &mut HomeState, data: &HomeData, events: &mut Vec<HomeEvent>) {
    for shelf in &mut state.ledger.shelves {
        if !shelf.built && state.ledger.day >= shelf.placed_day + data.shelf.appears_after_days {
            shelf.built = true;
            events.push(HomeEvent::ShelfBuilt { plot: shelf.plot });
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        command::HomeAction,
        testkit::{self, *},
        time::dawn_of,
    };
    fn place_action(id: u8) -> HomeAction {
        HomeAction::PlaceShelf { plot: PlotId(id) }
    }
    #[test]
    fn a_shelf_costs_90_and_appears_four_days_later() {
        // V2 L1528; R60
        let mut sim = testkit::home();
        testkit::dismiss_start_card(&mut sim); // tick 2, day 1
        let ev = testkit::act(&mut sim, HomeAction::PlaceShelf { plot: PlotId(0) });
        assert!(ev.contains(&HomeEvent::ShelfPlaced { plot: PlotId(0) }));
        assert_eq!(sim.ledger().aether, aether(310));
        testkit::run_to_tick(&mut sim, dawn_of(5));
        assert!(!sim.ledger().shelves[0].built);
        let ev = testkit::act_nothing(&mut sim); // dawn of day 5 = placed_day 1 + 4
        assert!(ev.contains(&HomeEvent::ShelfBuilt { plot: PlotId(0) }));
        assert!(sim.ledger().shelves[0].built);
    }

    #[test]
    fn two_plots_take_one_shelf_each() {
        let mut sim = home();
        dismiss_start_card(&mut sim);
        act(&mut sim, place_action(0));
        assert_eq!(
            refusal(&act(&mut sim, place_action(0))),
            Some(HomeRefusal::PlotTaken)
        );
        assert_eq!(refusal(&act(&mut sim, place_action(1))), None);
        assert_eq!(
            refusal(&act(&mut sim, place_action(0))),
            Some(HomeRefusal::NoPlotLeft)
        );
        assert_eq!(
            refusal(&act(&mut sim, place_action(2))),
            Some(HomeRefusal::UnknownPlot)
        );
        assert_eq!(sim.ledger().aether, aether(220));
        assert_eq!(sim.ledger().shelves.len(), 2);
    }
    #[test]
    fn a_shelf_needs_90_aether() {
        let mut sim = home();
        dismiss_start_card(&mut sim);
        sim.state_mut().ledger.aether = aether(90) - 1;
        assert_eq!(
            refusal(&act(&mut sim, place_action(0))),
            Some(HomeRefusal::NotEnoughAether)
        );
        assert!(sim.ledger().shelves.is_empty());
        assert_eq!(sim.ledger().aether, aether(90) - 1);
    }
    #[test]
    fn a_shelf_can_be_placed_until_day_42() {
        let mut sim = home();
        dismiss_start_card(&mut sim);
        assert_eq!(last_place_day(sim.data()), 42);
        sim.state_mut().ledger.day = 42;
        assert_eq!(sim.check(&place_action(0)), Ok(()));
        sim.state_mut().ledger.day = 43;
        assert_eq!(sim.check(&place_action(0)), Err(HomeRefusal::NotOffered));
    }
    #[test]
    fn the_shelf_rules_are_v2s() {
        let s = HomeData::builtin().unwrap().shelf;
        assert_eq!(
            (s.aether, s.appears_after_days, s.hearth, s.plots),
            (90, 4, 1, 2)
        );
    }
}
