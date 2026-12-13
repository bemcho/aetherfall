use crate::{
    command::Prompt,
    ids::{BenchId, PerFaction, PlotId, ProjectId},
    measures::{CauseLine, Measures},
    time::{BenchDays, Day, HomeTick},
};
use af_sim::fixed::Aether60;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct HomeState {
    pub tick: HomeTick,
    pub ledger: Ledger,
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct Ledger {
    pub day: Day,
    pub fast_unlocked: bool,
    pub prompts: Vec<Prompt>,
    pub aether: Aether60,
    pub discoveries: BTreeMap<String, DiscoveryState>,
    pub benches: [Bench; 2],
    pub projects: BTreeMap<ProjectId, Project>,
    pub next_project: u32,
    pub shelves: Vec<Shelf>,
    pub readied: BTreeSet<String>,
    pub nets_rounds: u16,
    // M11. Hashed in this order, after the fields above.
    pub measures: Measures,
    pub start_measures: Measures,
    pub trust: PerFaction<i32>,
    pub causes: Vec<CauseLine>,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum DiscoveryState {
    Open,
    Running,
    Proved,
    Sealed,
    Docketed,
    Weighed,
    Covenanted,
    Free,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bench {
    pub id: BenchId,
    pub project: Option<ProjectId>,
    pub away: Option<Away>,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Away {
    pub back_on: Day,
    pub reason: AwayReason,
    pub pay_on_return: Aether60,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum AwayReason {
    Nursing,
    MendingTear,
    LanternNets,
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub id: ProjectId,
    pub job: Job,
    pub bench: Option<BenchId>,
    pub done: BenchDays,
    pub needed: BenchDays,
    pub trial_after: Option<BenchDays>,
    pub trial_fired: bool,
    pub aether_paid: Aether60,
    pub started_day: Day,
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Job {
    Research { discovery: String },
    MendingNets,
    ReadyUse { use_id: String },
    AskQuestion,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shelf {
    pub plot: PlotId,
    pub placed_day: Day,
    pub built: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        data::HomeData,
        sim::{HomeSetup, HomeSim},
    };
    use af_sim::fixed::aether;
    #[test]
    fn a_new_home_starts_with_400_aether_two_idle_benches_and_the_held_rows_free() {
        let sim = HomeSim::new(
            HomeData::builtin().unwrap(),
            &HomeSetup {
                age_seed: 1,
                fast_from_start: false,
            },
        )
        .unwrap();
        let l = sim.ledger();
        assert_eq!(l.aether, aether(400)); // V2 L1536
        let benches: Vec<_> = l
            .benches
            .iter()
            .map(|b| (b.id, b.project, b.away.is_none()))
            .collect();
        assert_eq!(
            benches,
            [(BenchId(0), None, true), (BenchId(1), None, true)]
        );
        for id in ["PLA-1a", "PLA-1b", "PLA-1c", "PLA-2a", "PLA-2b"] {
            assert_eq!(l.discoveries[id], DiscoveryState::Free);
        } // V2 L1668
        assert_eq!(l.discoveries["PLA-2c"], DiscoveryState::Open);
        assert_eq!(l.discoveries["PLA-2d"], DiscoveryState::Open);
        assert_eq!(
            (
                l.next_project,
                l.projects.len(),
                l.shelves.len(),
                l.readied.len(),
                l.nets_rounds
            ),
            (1, 0, 0, 0, 0)
        );
    }
}
