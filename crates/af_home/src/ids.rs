use af_sim::ids::Faction;
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BenchId(pub u8);
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProjectId(pub u32);
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PlotId(pub u8);
#[derive(Default, Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct PerFaction<T> {
    pub tidewardens: T,
    pub ironcrown: T,
}
impl<T: Copy> PerFaction<T> {
    pub fn get(&self, f: Faction) -> T {
        match f {
            Faction::Tidewardens => self.tidewardens,
            Faction::Ironcrown => self.ironcrown,
        }
    }
    pub fn set(&mut self, f: Faction, value: T) {
        match f {
            Faction::Tidewardens => self.tidewardens = value,
            Faction::Ironcrown => self.ironcrown = value,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn per_faction_gets_and_sets_by_faction() {
        let mut values = PerFaction::default();
        values.set(Faction::Ironcrown, 7);
        assert_eq!(values.get(Faction::Ironcrown), 7);
        assert_eq!(values.get(Faction::Tidewardens), 0);
    }
}
