use crate::{
    ids::{BenchId, PlotId, ProjectId},
    jobs::JobChoice,
    ledger::Job,
    time::{Day, HomeTick},
};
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
    PlaceShelf { plot: PlotId },
    Stop { bench: BenchId },
    Assign { bench: BenchId, job: JobChoice },
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Prompt {
    StartCard,
    Tender,
    Call,
    AwaitResult,
    Say,
    Event { id: String },
    Leads { project: ProjectId },
    Echo,
    FreeUse,
    Close,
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
        )
    }
}
pub fn answers(action: &HomeAction, prompt: &Prompt) -> bool {
    match action {
        HomeAction::PlaceShelf { .. } | HomeAction::Stop { .. } | HomeAction::Assign { .. } => {
            false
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
    ShelfPlaced { plot: PlotId },
    ShelfBuilt { plot: PlotId },
    TrialHeld { project: ProjectId },
    BenchDay { bench: BenchId, project: ProjectId },
    ProjectDone { project: ProjectId, job: Job },
    BenchFree { bench: BenchId },
    Refused { reason: HomeRefusal },
    DayBegan { day: Day },
    PromptOpened(Prompt),
    Dusk { banked: af_sim::fixed::Aether60 },
}
