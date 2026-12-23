//! The one kit for rule tests (architecture 3.17). Plans add to it only under the names there.

use crate::{
    Cell, Command, Dest, IslandId, Layer, Seat, Sim, SimEvent, SquadId, Target, Tick,
    data::GameData,
    trace::{MatchSetup, Scenario, ScriptedHit, SquadSpawn},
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

/// Steps with no commands until `sim.tick() == tick` or the match has ended.
pub fn run_to(sim: &mut Sim, tick: Tick) {
    while sim.tick() < tick && sim.outcome().is_none() {
        sim.step(&[]);
    }
}

/// Runs to `tick`, steps once more and returns the events that step raised.
pub fn step_on(sim: &mut Sim, tick: Tick) -> Vec<SimEvent> {
    run_to(sim, tick);
    sim.step(&[]);
    sim.events().to_vec()
}

/// One full pool of a capped body, and the gap that lets it drain before the next hit
/// (160 HP at 2 HP a tick).
const POOL_HP: i32 = 160;
const POOL_TICKS: Tick = 80;

/// Hits of 160 HP at `from`, `from + 80`, ... until their sum reaches `hp`; the last one is the
/// remainder. The cap drains 2 HP a tick, so a full pool lasts 80 ticks and the drain time is
/// `hp / 2` rounded up. The body reaches 0 on tick `from + ceil(hp / 2) - 1` (for 1 HP, on
/// `from` itself); phase 1 of tick `from + ceil(hp / 2)` sees it.
pub fn kill(target: Target, hp: i32, from: Tick, by: Seat) -> Vec<ScriptedHit> {
    (0..(hp + POOL_HP - 1) / POOL_HP)
        .map(|n| ScriptedHit {
            tick: from + POOL_TICKS * n.unsigned_abs(),
            target,
            hp: (hp - POOL_HP * n).min(POOL_HP),
            by,
        })
        .collect()
}

/// A scenario with just these hits.
pub fn hits(lists: &[Vec<ScriptedHit>]) -> Scenario {
    Scenario {
        hits: lists.concat(),
        ..Default::default()
    }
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

pub type Staged<'a> = (Seat, &'a str, IslandId, Layer, u16, u16); // seat, unit name, island, layer, col, row

pub fn staged(squads: &[Staged<'_>]) -> (Sim, Vec<SquadId>) {
    staged_with(GameData::builtin(), squads)
}

pub fn staged_with(data: GameData, squads: &[Staged<'_>]) -> (Sim, Vec<SquadId>) {
    let squads = squads
        .iter()
        .map(|&(seat, unit, island, layer, col, row)| SquadSpawn {
            seat,
            unit: unit.to_owned(),
            at: Dest {
                island,
                layer,
                cell: Cell { col, row },
            },
        })
        .collect();
    let sim = sim_with(
        data,
        Scenario {
            squads,
            ..Default::default()
        },
    );
    let ids = sim.squads().map(|s| s.id).collect();
    (sim, ids)
}

/// Step through the inclusive end tick, or the end of the match, and stamp events with the tick
/// that raised them.
pub fn run(sim: &mut Sim, commands: &[Command], through: Tick) -> Vec<(Tick, SimEvent)> {
    let mut events = Vec::new();
    for tick in sim.tick()..=through {
        if sim.outcome().is_some() {
            break;
        }
        let due: Vec<_> = commands
            .iter()
            .filter(|c| c.tick == tick)
            .cloned()
            .collect();
        sim.step(&due);
        events.extend(sim.events().iter().map(|&event| (tick, event)));
    }
    events
}

pub fn volleys(events: &[(Tick, SimEvent)], by: SquadId) -> Vec<Tick> {
    events
        .iter()
        .filter_map(|&(tick, event)| match event {
            SimEvent::VolleyFired { squad, .. } if squad == by => Some(tick),
            _ => None,
        })
        .collect()
}
