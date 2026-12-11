//! Serializable match setup.

use serde::{Deserialize, Serialize};

use crate::{Seat, Tick, squad::Dest};

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct MatchSetup {
    pub seed: u64,
    pub scenario: Scenario,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Scenario {
    pub start_tick: Tick,
    pub aether: Option<[i32; 2]>,
    pub squads: Vec<SquadSpawn>,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct SquadSpawn {
    pub seat: Seat,
    pub unit: String,
    pub at: Dest,
}
