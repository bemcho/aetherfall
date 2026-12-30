use crate::{
    ids::{BenchId, PlotId, ProjectId},
    jobs::JobChoice,
    ledger::{Job, TrialManner},
    measures::{BuildFrom, CauseLine},
    time::{Day, HomeTick},
    weighing::{ResultName, WeighingReport},
};
use af_cards::use_row::Area;
use af_sim::ids::Faction;
use serde::{Deserialize, Serialize};
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HomeCommand {
    pub tick: HomeTick,
    pub action: HomeAction,
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum HomeAction {
    Dismiss(Prompt),
    Assign {
        bench: BenchId,
        job: JobChoice,
    },
    Stop {
        bench: BenchId,
    },
    PlaceShelf {
        plot: PlotId,
    },
    FileTender {
        area: Area,
    },
    GoToWeighing,
    RecordWeighing(WeighingReport),
    StartWeighing,
    BuildUse {
        use_id: String,
    },
    CloseMonth,
    PickLead {
        card: String,
    },
    /// `bench` and `project` are the picks a choice may need; one it does not need is ignored.
    AnswerEvent {
        id: String,
        choice: String,
        bench: Option<BenchId>,
        project: Option<ProjectId>,
    },
    /// The area the finding of the open quiet Say is first used for.
    NameQuietArea {
        area: Area,
    },
    /// How the Trial of `discovery` is held, while its card is open.
    ChooseTrial {
        discovery: String,
        manner: TrialManner,
    },
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Prompt {
    StartCard,
    Tender,
    Call,
    AwaitResult,
    Say,
    Event {
        id: String,
    },
    Leads {
        project: ProjectId,
    },
    Echo,
    FreeUse,
    Close,
    /// A finding the Weighing does not take asks what it is used for.
    QuietSay {
        discovery: String,
    },
    /// A research topic's Trial asks whether it is open to all. The clock runs on.
    Trial {
        discovery: String,
    },
}
impl Prompt {
    pub fn blocks(&self) -> bool {
        matches!(
            self,
            Self::StartCard
                | Self::Call
                | Self::AwaitResult
                | Self::Say
                | Self::Event { .. }
                | Self::Close
                | Self::QuietSay { .. }
        )
    }
}
pub fn answers(action: &HomeAction, prompt: &Prompt) -> bool {
    match action {
        HomeAction::PlaceShelf { .. }
        | HomeAction::Stop { .. }
        | HomeAction::Assign { .. }
        | HomeAction::FileTender { .. } => false,
        HomeAction::GoToWeighing => *prompt == Prompt::Call,
        HomeAction::RecordWeighing(_) | HomeAction::StartWeighing => *prompt == Prompt::AwaitResult,
        HomeAction::BuildUse { .. } => *prompt == Prompt::FreeUse,
        HomeAction::CloseMonth => *prompt == Prompt::Close,
        HomeAction::NameQuietArea { .. } => matches!(prompt, Prompt::QuietSay { .. }),
        HomeAction::PickLead { .. } => matches!(prompt, Prompt::Leads { .. }),
        HomeAction::ChooseTrial { discovery, .. } => {
            matches!(prompt, Prompt::Trial { discovery: open } if open == discovery)
        }
        HomeAction::AnswerEvent { id, .. } => {
            matches!(prompt, Prompt::Event { id: open } if open == id)
        }
        HomeAction::Dismiss(p) => {
            p == prompt
                && matches!(
                    p,
                    Prompt::StartCard | Prompt::Say | Prompt::Echo | Prompt::Leads { .. }
                )
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum HomeRefusal {
    Blocked,
    MonthClosed,
    NotEnoughAether,
    NotOffered,
    WrongBench,
    BenchAway,
    BenchBusy,
    UnknownProject,
    UnknownPlot,
    PlotTaken,
    NoPlotLeft,
    NotProved,
    TenderClosed,
    AlreadyFiled,
    NotCalled,
    NoGate,
    UnknownEvent,
    BadChoice,
    NeedsBench,
    NeedsProject,
    UnknownLead,
    NotBuildable,
    AlreadyBuilt,
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum HomeEvent {
    Refused {
        reason: HomeRefusal,
    },
    DayBegan {
        day: Day,
    },
    PromptOpened(Prompt),
    Dusk {
        banked: af_sim::fixed::Aether60,
    },
    BenchDay {
        bench: BenchId,
        project: ProjectId,
    },
    ProjectDone {
        project: ProjectId,
        job: Job,
    },
    BenchFree {
        bench: BenchId,
    },
    TrialHeld {
        project: ProjectId,
    },
    ShelfPlaced {
        plot: PlotId,
    },
    ShelfBuilt {
        plot: PlotId,
    },
    MeasureMoved(CauseLine),
    TrustMoved {
        faction: Faction,
        delta: i32,
    },
    TenderFiled {
        faction: Faction,
        area: Area,
        by_keepers: bool,
    },
    Called,
    WeighingRecorded {
        result: ResultName,
    },
    // M13: the Say (HA 3.14).
    SayRead {
        holder: Option<Faction>,
        area: Area,
    },
    UseBuilt {
        use_id: String,
        from: BuildFrom,
    },
    MarkSet {
        mark: String,
    },
    AetherBanked {
        aether: af_sim::fixed::Aether60,
    },
    RingBurned {
        left: u16,
    },
    LampOut,
    // M14: the Echo and the close (HA 3.14).
    EchoFired,
    MonthClosed,
    // M16: the question's leads (HA 3.14).
    LeadsDrawn {
        project: ProjectId,
        leads: Vec<String>,
    },
    LeadPicked {
        project: ProjectId,
        card: String,
        by_default: bool,
    },
    // M17: the scripted events (HA 3.14).
    EventOpened {
        id: String,
    },
    EventAnswered {
        id: String,
        choice: String,
    },
    BenchAway {
        bench: BenchId,
        back_on: Day,
    },
    BenchBack {
        bench: BenchId,
        paid: af_sim::fixed::Aether60,
    },
    // H2: the Quiet Say; its card opens with `PromptOpened`.
    QuietSayNamed {
        discovery: String,
        area: Area,
    },
    // H3: the choice at a topic's Trial; its card opens with `PromptOpened`.
    TrialChosen {
        discovery: String,
        manner: TrialManner,
        by_default: bool,
    },
}
