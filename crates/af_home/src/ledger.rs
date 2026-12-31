use crate::{
    command::Prompt,
    events::Pending,
    ids::{BenchId, PerFaction, PlotId, ProjectId},
    measures::{BuildFrom, CauseLine, Measures},
    question::QuestionJob,
    time::{BenchDays, Day, HomeTick},
    weighing::{ResultName, WeighingReport},
};
use af_cards::{
    pack::PackStamp,
    use_row::{Area, Field},
};
use af_sim::{fixed::Aether60, ids::Faction};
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
    // M12. The finder's Tender precedes the rival's.
    pub tenders: Vec<Tender>,
    pub weighing: Option<Weighing>,
    pub weighing_starts: u16,
    // M13. Set by the Say on day 16 and the lamp's dawns after it.
    pub covenant: Option<Covenant>,
    /// The covenant use and every button build, in build order.
    pub built: Vec<BuiltUse>,
    /// "Open Almanac" is the save's one Mark bit (V2 L1547).
    pub marks: BTreeSet<String>,
    pub echo: EchoState,
    pub dissents: PerFaction<u16>,
    /// Notes by faction and field (V2 L2195).
    pub notes: BTreeMap<(Faction, Field), u16>,
    pub tally_line: Option<TallyLine>,
    // M14. "Close the Month" pressed.
    pub closed: bool,
    // M16. The seed and the installed pack are fixed when the home is created.
    pub age_seed: u64,
    pub pack: Option<PackStamp>,
    /// One question a Month in the slice (HA 3.4).
    pub question: Option<QuestionJob>,
    /// Trials drawn in this Month and those before it, by field and tier.
    pub draws: BTreeMap<(Field, u8), u32>,
    /// Card ids shown as leads or proved.
    pub cards_met: BTreeSet<String>,
    // M17. Timed event effects still to come or to end.
    pub pending: Vec<Pending>,
    /// (event id, choice id), in answer order.
    pub events_done: Vec<(String, String)>,
    // H2, layout 9. A save of layout 8 has none.
    /// The findings settled by a Quiet Say, in the order they were.
    #[serde(default)]
    pub quiet_says: Vec<QuietSay>,
    // H3, layout 10. An older save has none, and its Trials count as closed.
    /// How each research topic's Trial was held, by discovery; read through `trial::manner_of`.
    #[serde(default)]
    pub trial_manners: BTreeMap<String, TrialManner>,
}
/// How a research topic's Trial is held (V2 L1725-1735).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum TrialManner {
    /// The other factions are invited.
    Open,
    Closed,
}
/// A finding the Weighing did not take, and the use it was given (V2 L402).
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuietSay {
    pub discovery: String,
    pub area: Area,
    pub use_id: String,
    pub day: Day,
    /// The area the rival bid for, where the finding's Trial was open; none in an older save.
    #[serde(default)]
    pub bid: Option<Area>,
}

impl QuietSay {
    /// The rival bid for this finding and the player named another use.
    pub fn refuses_the_bid(&self) -> bool {
        self.bid.is_some_and(|area| area != self.area)
    }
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

impl DiscoveryState {
    /// A bench proof stands, whether or not a Tender has been filed for it since:
    /// `Proved`, `Sealed`, `Docketed`, `Weighed` or `Covenanted` (HA 7.1 H-path).
    /// `Free` is left out because the held rows start `Free` without a proof (V2 L1668).
    pub fn is_proved_before_free(self) -> bool {
        matches!(
            self,
            Self::Proved | Self::Sealed | Self::Docketed | Self::Weighed | Self::Covenanted
        )
    }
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
    Racing,
    ShutteringNets,
    ClearingQueue,
    FetchingChime,
    MendingArcade,
    AtMarket,
    TendingLamps,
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

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tender {
    pub discovery: String,
    pub faction: Faction,
    pub area: Area,
    pub day_filed: Day,
    pub by_keepers: bool,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Weighing {
    pub kind: WeighingKind,
    pub lane: Lane,
    pub tenders: [Tender; 2],
    pub day: Day,
    pub ground: String,
    pub arena: Arena,
    pub report: Option<WeighingReport>,
    pub result: Option<ResultName>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum WeighingKind {
    Discovery,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum Lane {
    Player,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum Arena {
    BareGround,
}

/// The covenant the Say makes (V2 L2226).
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Covenant {
    pub discovery: String,
    pub area: Area,
    pub use_id: String,
    pub say_holder: Faction,
    pub first_holders: Vec<Faction>,
    pub day_begun: Day,
    pub length_days: u16,
    pub rider: Option<Rider>,
    pub breached: bool,
    pub weighed: bool,
    /// The full length, or the shortened one; one ring burns at each dawn from `burn_from_day`.
    pub rings_left: u16,
    pub out: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum Rider {
    Shorten,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuiltUse {
    pub use_id: String,
    pub from: BuildFrom,
    pub day: Day,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum EchoState {
    #[default]
    NotQueued,
    Queued {
        day: Day,
    },
    Fired,
}

/// The Tally Wall's line for the Weighing; `say_holder` is `None` on a draw.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TallyLine {
    pub day: Day,
    pub discovery: String,
    pub tenders: [Tender; 2],
    pub result: ResultName,
    pub standing: PerFaction<i32>,
    pub say_holder: Option<Faction>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        command::HomeAction,
        data::HomeData,
        sim::{HomeSetup, HomeSim},
        testkit,
    };
    use af_sim::{fixed::aether, outcome::EndReason};

    #[test]
    fn a_proof_stands_from_proved_through_covenanted_but_not_free() {
        use DiscoveryState::*;
        let states = [
            Open, Running, Proved, Sealed, Docketed, Weighed, Covenanted, Free,
        ];
        assert_eq!(
            states.map(DiscoveryState::is_proved_before_free),
            [false, false, true, true, true, true, true, false]
        );
    }

    #[test]
    fn a_new_home_has_no_covenant_no_mark_and_no_tally_line() {
        let sim = testkit::home();
        let l = sim.ledger();
        assert!(
            l.covenant.is_none()
                && l.built.is_empty()
                && l.marks.is_empty()
                && l.tally_line.is_none()
                && l.notes.is_empty()
        );
        assert_eq!(l.echo, EchoState::NotQueued);
        assert_eq!((l.dissents.tidewardens, l.dissents.ironcrown), (0, 0));
    }

    #[test]
    fn a_fresh_home_has_no_tender_and_no_weighing() {
        let sim = testkit::home();
        assert!(sim.ledger().tenders.is_empty());
        assert!(sim.ledger().weighing.is_none());
        assert_eq!(sim.ledger().weighing_starts, 0);
    }

    #[test]
    fn a_weighing_report_reads_back_from_one_line_of_ron() {
        let action = HomeAction::RecordWeighing(testkit_report());
        let line = ron::to_string(&action).unwrap();
        assert!(!line.contains('\n'));
        assert_eq!(ron::from_str::<HomeAction>(&line).unwrap(), action);
    }

    fn testkit_report() -> WeighingReport {
        WeighingReport {
            winner: Some(Faction::Tidewardens),
            reason: EndReason::Timeout,
            end_tick: 10,
            standing: PerFaction {
                tidewardens: 1050,
                ironcrown: 450,
            },
            anchors_destroyed: PerFaction {
                tidewardens: 3,
                ironcrown: 2,
            },
            hands_lost: PerFaction {
                tidewardens: 2,
                ironcrown: 3,
            },
            aether_at_bell: PerFaction {
                tidewardens: 410,
                ironcrown: 280,
            },
        }
    }

    #[test]
    fn a_new_home_records_the_age_seed_and_the_pack_stamp() {
        let pack = af_cards::pack::builtin_slice().unwrap();
        let setup = HomeSetup::first_month(0x0A37_F0E5_D00D_2026);
        let sim = HomeSim::new(HomeData::builtin().unwrap(), &setup, Some(pack.clone())).unwrap();
        let ledger = sim.ledger();
        assert_eq!(ledger.age_seed, 0x0A37_F0E5_D00D_2026);
        assert_eq!(ledger.pack, Some(pack.stamp()));
        assert_eq!(sim.pack().map(|p| p.stamp()), Some(pack.stamp()));
        assert_eq!(ledger.question, None);
        assert!(ledger.draws.is_empty() && ledger.cards_met.is_empty());
    }

    #[test]
    fn a_new_home_without_a_pack_has_no_stamp() {
        let sim = testkit::home();
        assert_eq!(sim.ledger().pack, None);
        assert!(sim.pack().is_none());
    }

    #[test]
    fn a_new_home_starts_with_400_aether_two_idle_benches_and_the_held_rows_free() {
        let sim = HomeSim::new(
            HomeData::builtin().unwrap(),
            &HomeSetup::first_month(1),
            None,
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
