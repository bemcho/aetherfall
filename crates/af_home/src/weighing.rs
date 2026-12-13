//! The match report and verdict in Home's terms.

use crate::ids::PerFaction;
use af_sim::{fixed::Tick, ids::Faction, outcome::EndReason};
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WeighingReport {
    pub winner: Option<Faction>,
    pub reason: EndReason,
    pub end_tick: Tick,
    pub standing: PerFaction<i32>,
    pub anchors_destroyed: PerFaction<u16>,
    pub hands_lost: PerFaction<u16>,
    pub aether_at_bell: PerFaction<i32>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum ResultName {
    Carried,
    SetDown,
    WeighedClose,
    Weighed,
    Unweighed,
}
