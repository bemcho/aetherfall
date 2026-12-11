//! Each seat's purse and tiers. M4 fills the rest of the file.

use crate::{Aether60, Faction, Seat};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Player {
    pub seat: Seat,
    pub faction: Faction,
    pub aether: Aether60,
    pub tier2: bool,
    pub reinforced_pylon: bool,
    pub surrendered: bool,
}
