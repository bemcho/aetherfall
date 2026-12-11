//! Squad state and island-local orders.

use serde::{Deserialize, Serialize};

use crate::{
    AnchorId, BridgeId, BuildingId, Cell, IslandId, Layer, Len, LipId, MilliHp, PillarId, Pos2,
    Seat, SquadId, UnitTypeId,
    data::UnitDef,
    event::{LossCause, SimEvent},
    hp,
    sim::MatchState,
};

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Squad {
    pub id: SquadId,
    pub seat: Seat,
    pub unit: UnitTypeId,
    pub hp: MilliHp,
    pub place: Place,
    pub order: Order,
    pub step_carry: Len,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Place {
    Ground {
        island: IslandId,
        layer: Layer,
        pos: Pos2,
    },
    Span {
        bridge: BridgeId,
        along: Len,
    },
    Transfer {
        island: IslandId,
        lip: LipId,
        to: Layer,
        ticks_left: u16,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Order {
    Idle,
    Move { to: Dest },
    AttackMove { to: Dest },
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct Dest {
    pub island: IslandId,
    pub layer: Layer,
    pub cell: Cell,
}

/// What a hit lands on (architecture 3.8).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Target {
    Squad(SquadId),
    Building(BuildingId),
    Pylon(AnchorId),
    Core(AnchorId),
    Pillar(PillarId),
    BridgeHead(BridgeId, BridgeEnd),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum BridgeEnd {
    A,
    B,
}

/// The one way a squad leaves the match: it frees its resting cell and its route, and raises
/// `SquadLost`. A squad that is already gone is skipped.
pub(crate) fn remove_squad(
    state: &mut MatchState,
    events: &mut Vec<SimEvent>,
    id: SquadId,
    cause: LossCause,
) {
    let Some(squad) = state.squads.remove(&id) else {
        return;
    };
    state.routes.remove(&id);
    if let Place::Ground { island, layer, pos } = squad.place {
        let grid = &mut state.grids[usize::from(island.0)][layer as usize];
        if let Some(cell) = grid.cell_at(pos)
            && grid.resting(cell) == Some(id)
        {
            grid.set_resting(cell, None);
        }
    }
    events.push(SimEvent::SquadLost {
        squad: id,
        seat: squad.seat,
        cause,
    });
}

impl Squad {
    pub fn living(&self, unit: &UnitDef) -> u8 {
        let soldier_hp = hp(i64::from(unit.soldier_hp));
        let pool = self.hp.max(0);
        // Divide the shared pool by one soldier's HP, rounding up (L2832).
        (pool / soldier_hp + i64::from(pool % soldier_hp != 0)) as u8
    }
}
