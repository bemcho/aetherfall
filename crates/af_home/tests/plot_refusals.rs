use af_home::{
    command::{HomeAction, HomeCommand, HomeEvent, HomeRefusal, Prompt},
    data::HomeData,
    ids::PlotId,
    sim::{HomeSetup, HomeSim},
};
use af_sim::fixed::aether;

#[test]
fn an_unknown_plot_is_refused_while_a_valid_plot_is_available() {
    let mut sim = open_home();
    let unknown = PlotId(sim.data().shelf.plots);

    assert_plot_refused(&mut sim, unknown, HomeRefusal::UnknownPlot);
    assert_plot_accepted(&mut sim, PlotId(0));
}

#[test]
fn an_occupied_plot_is_taken_until_garden_capacity_is_exhausted() {
    let mut sim = open_home();
    let unknown = PlotId(sim.data().shelf.plots);
    let occupied = PlotId(1);

    assert_plot_accepted(&mut sim, occupied);
    assert_plot_refused(&mut sim, occupied, HomeRefusal::PlotTaken);

    assert_plot_accepted(&mut sim, PlotId(0));
    assert_plot_refused(&mut sim, occupied, HomeRefusal::NoPlotLeft);
    assert_plot_refused(&mut sim, unknown, HomeRefusal::UnknownPlot);
}

fn open_home() -> HomeSim {
    let mut sim = HomeSim::new(
        HomeData::builtin().unwrap(),
        &HomeSetup {
            age_seed: 1,
            fast_from_start: false,
        },
        None,
    )
    .unwrap();
    sim.step(&[]);
    let tick = sim.tick();
    sim.step(&[HomeCommand {
        tick,
        action: HomeAction::Dismiss(Prompt::StartCard),
    }]);
    sim
}

fn assert_plot_refused(sim: &mut HomeSim, plot: PlotId, reason: HomeRefusal) {
    let balance = sim.ledger().aether;
    let shelves = sim.ledger().shelves.clone();
    let action = HomeAction::PlaceShelf { plot };
    assert_eq!(sim.check(&action), Err(reason), "plot {plot:?}");

    let tick = sim.tick();
    sim.step(&[HomeCommand { tick, action }]);
    assert_eq!(
        sim.events(),
        [HomeEvent::Refused { reason }],
        "plot {plot:?}"
    );
    assert_eq!(sim.ledger().aether, balance, "plot {plot:?}");
    assert_eq!(sim.ledger().shelves, shelves, "plot {plot:?}");
}

fn assert_plot_accepted(sim: &mut HomeSim, plot: PlotId) {
    let balance = sim.ledger().aether;
    let shelf_count = sim.ledger().shelves.len();
    let cost = aether(sim.data().shelf.aether.into());
    let action = HomeAction::PlaceShelf { plot };
    assert_eq!(sim.check(&action), Ok(()), "plot {plot:?}");

    let tick = sim.tick();
    sim.step(&[HomeCommand { tick, action }]);
    assert_eq!(sim.events(), [HomeEvent::ShelfPlaced { plot }]);
    assert_eq!(sim.ledger().aether, balance - cost, "plot {plot:?}");
    let shelves = &sim.ledger().shelves;
    assert_eq!(shelves.len(), shelf_count + 1);
    assert_eq!(shelves[shelf_count].plot, plot);
}
