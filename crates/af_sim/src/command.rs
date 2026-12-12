//! Tick-stamped player actions and their refusal reasons.

use serde::{Deserialize, Serialize};

use crate::{Seat, SquadId, Target, Tick, squad::Dest};

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct Command {
    pub tick: Tick,
    pub seat: Seat,
    pub action: Action,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Action {
    Move {
        squads: Vec<SquadId>,
        to: Dest,
        attack: bool,
    },
    Attack {
        squads: Vec<SquadId>,
        target: Target,
    },
    Hold {
        squads: Vec<SquadId>,
    },
    Stop {
        squads: Vec<SquadId>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Refusal {
    MatchOver,
    UnknownId,
    NotYours,
    InTransfer,
    Pinned,
    Unreachable,
    NotOwner,
    NotEnoughAether,
    OverBuildCap,
    OverSupply,
    QueueFull,
    TierLocked,
    WrongFaction,
    CellsBlocked,
    SquadInTheWay,
    StraddlesBreakLine,
    NotOnVein,
    VeinTaken,
    TooNearSocketOrLip,
    CutsRoute,
    SocketTaken,
    OutOfBridgeLimits,
    NoSquadNear,
    SectionNotStanding,
    EnemyNear,
    Sealed,
    AlreadyResearched,
    FriendlyTarget,
}
