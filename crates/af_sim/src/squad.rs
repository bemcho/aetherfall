//! Squad state and island-local orders.

use serde::{Deserialize, Serialize};

use crate::{
    BridgeId, Cell, IslandId, Layer, Len, LipId, MilliHp, Pos2, Seat, SquadId, UnitTypeId,
    data::UnitDef, hp,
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

impl Squad {
    pub fn living(&self, unit: &UnitDef) -> u8 {
        let soldier_hp = hp(i64::from(unit.soldier_hp));
        let pool = self.hp.max(0);
        // Divide the shared pool by one soldier's HP, rounding up (L2832).
        (pool / soldier_hp + i64::from(pool % soldier_hp != 0)) as u8
    }
}
