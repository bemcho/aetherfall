//! The one kit for rule tests (architecture 3.17). Plans add to it only under the names there.

use crate::{
    Cell, Dest, IslandId, Layer, Seat, Sim, SimEvent, Tick,
    data::GameData,
    trace::{MatchSetup, Scenario, SquadSpawn},
};

pub const STILLHOLD: IslandId = IslandId(0);
pub const BELLWETHER: IslandId = IslandId(1);
pub const VIGIL: IslandId = IslandId(2);
pub const TORCH: IslandId = IslandId(3);
pub const GALLOW: IslandId = IslandId(4);
pub const LOWBELL: IslandId = IslandId(5);
pub const THE_SINK: IslandId = IslandId(6);

/// The built-in data, seed 1.
pub fn sim(scenario: Scenario) -> Sim {
    sim_with(GameData::builtin(), scenario)
}

pub fn sim_with(data: GameData, scenario: Scenario) -> Sim {
    Sim::new(data, &MatchSetup { seed: 1, scenario }).unwrap_or_else(|error| panic!("{error}"))
}

/// Steps with no commands until `sim.tick() == tick`.
pub fn run_to(sim: &mut Sim, tick: Tick) {
    while sim.tick() < tick {
        sim.step(&[]);
    }
}

/// Runs to `tick`, steps once more and returns the events that step raised.
pub fn step_on(sim: &mut Sim, tick: Tick) -> Vec<SimEvent> {
    run_to(sim, tick);
    sim.step(&[]);
    sim.events().to_vec()
}

/// A squad on the deck.
pub fn spawn(seat: Seat, unit: &str, island: u8, col: u16, row: u16) -> SquadSpawn {
    SquadSpawn {
        seat,
        unit: unit.to_owned(),
        at: Dest {
            island: IslandId(island),
            layer: Layer::Deck,
            cell: Cell { col, row },
        },
    }
}
