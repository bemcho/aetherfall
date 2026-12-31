//! What the Month has seen, a page a day: what happened, what the player chose, and the Aether each
//! of them cost or brought. A record for the player: no rule reads it and the state hash leaves it
//! out. The save keeps it, because a state does not tell the days that led to it (Gregory, "Game
//! Engine Architecture", 14.4.5).

use crate::{
    command::{HomeAction, HomeEvent},
    data::HomeData,
    ids::{BenchId, PlotId, ProjectId},
    ledger::{Bench, Job, Ledger, TrialManner},
    measures::{BuildFrom, Cause, CauseLine},
    time::Day,
    weighing::ResultName,
};
use af_cards::use_row::{Area, Measure};
use af_sim::{
    fixed::{Aether60, aether},
    ids::Faction,
};
use serde::{Deserialize, Serialize};

/// The pages of one Month, oldest first. Days before the first page were not written down.
#[derive(Clone, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DayBook {
    pages: Vec<Page>,
}

/// One day by the Ledger's count. The dawn that closes the Month belongs to its last day.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub day: Day,
    /// At the end of the day, or now while it lasts.
    pub purse: Aether60,
    pub lines: Vec<Line>,
}

/// One fact and what it did to the purse, less than 0 for a cost.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Line {
    pub fact: Fact,
    #[serde(default, skip_serializing_if = "is_nothing")]
    pub aether: Aether60,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Fact {
    /// The day's income, banked at dusk.
    Income,
    /// The price of a job, apart from `WorkBegun`: it stays on the page when the Bench is given
    /// something else on the same day.
    JobPaid {
        job: Job,
    },
    WorkBegun {
        bench: BenchId,
        job: Job,
    },
    WorkStopped {
        bench: BenchId,
        job: Job,
    },
    WorkDone {
        job: Job,
    },
    BenchAway {
        bench: BenchId,
        back_on: Day,
    },
    BenchBack {
        bench: BenchId,
    },
    TrialHeld {
        job: Job,
    },
    TrialChosen {
        discovery: String,
        manner: TrialManner,
        by_default: bool,
    },
    LeadsDrawn {
        leads: Vec<String>,
    },
    LeadPicked {
        card: String,
        by_default: bool,
    },
    ShelfPlaced {
        plot: PlotId,
    },
    ShelfBuilt {
        plot: PlotId,
    },
    TenderFiled {
        faction: Faction,
        area: Area,
        by_keepers: bool,
    },
    WentToWeighing,
    Weighed {
        result: ResultName,
    },
    SayRead {
        holder: Option<Faction>,
        area: Area,
    },
    QuietSayNamed {
        discovery: String,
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
        from: AetherSource,
    },
    LampOut,
    EchoFired,
    EventOpened {
        id: String,
    },
    EventAnswered {
        id: String,
        choice: String,
    },
    MeasureMoved {
        measure: Measure,
        delta: i32,
        cause: Cause,
    },
    TrustMoved {
        faction: Faction,
        delta: i32,
    },
    MonthClosed,
}

/// Where Aether that a Say pays comes from.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum AetherSource {
    /// Carried home from the Weighing.
    Weighing,
    QuietSay,
}

/// What the book must know of the home as it was: the rest still stands in the Ledger afterwards.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Before {
    aether: Aether60,
    benches: [Bench; 2],
}

impl Before {
    pub fn of(ledger: &Ledger) -> Self {
        Self {
            aether: ledger.aether,
            benches: ledger.benches,
        }
    }
}

/// One accepted command, or one step of the clock. Commands of the same tick are a moment each, so
/// that every price is the change of the purse and no rule is reckoned twice.
#[derive(Clone, Copy, Debug)]
pub struct Moment<'a> {
    pub before: Before,
    /// `None` for a step of the clock.
    pub accepted: Option<&'a HomeAction>,
    pub events: &'a [HomeEvent],
    pub after: &'a Ledger,
    pub data: &'a HomeData,
}

/// Why a book is not that of the Month it was saved with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DayBookMisfit {
    NotOfTheMonth { day: Day, month_days: Day },
    AfterToday { day: Day, today: Day },
    OutOfOrder { day: Day, after: Day },
}

impl std::fmt::Display for DayBookMisfit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotOfTheMonth { day, month_days } => write!(
                f,
                "the day book has a page for day {day}, and the Month has days 1 to {month_days}"
            ),
            Self::AfterToday { day, today } => write!(
                f,
                "the day book has a page for day {day}, and the save is on day {today}"
            ),
            Self::OutOfOrder { day, after } => {
                write!(f, "the day book has day {day} after day {after}")
            }
        }
    }
}
impl std::error::Error for DayBookMisfit {}

impl DayBook {
    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }

    pub fn pages(&self) -> &[Page] {
        &self.pages
    }

    pub fn page(&self, day: Day) -> Option<&Page> {
        self.pages.iter().find(|page| page.day == day)
    }

    /// The day the book is written from; `None` before its first moment.
    pub fn from_day(&self) -> Option<Day> {
        self.pages.first().map(|page| page.day)
    }

    /// Whether the book may have missed the first part of `page`: one that did not begin with the
    /// Month began within a day.
    pub fn may_lack_the_morning_of(&self, page: &Page) -> bool {
        page.day > 1 && self.from_day() == Some(page.day)
    }

    /// Writes down what `moment` did.
    pub fn record(&mut self, moment: &Moment) {
        let day = moment.after.day.min(moment.data.clock.month_days);
        let page = self.page_of(day);
        let chosen = moment.accepted.map(|action| moment.lines_of_choice(action));
        for line in chosen.into_iter().flatten() {
            page.write(line);
        }
        for line in moment
            .events
            .iter()
            .filter_map(|event| moment.line_of(event))
        {
            page.write(line);
        }
        page.purse = moment.after.aether;
    }

    fn page_of(&mut self, day: Day) -> &mut Page {
        if self.pages.last().is_none_or(|page| page.day < day) {
            self.pages.push(Page {
                day,
                purse: 0,
                lines: vec![],
            });
        }
        self.pages.last_mut().expect("a page has just been begun")
    }

    /// Whether this can be the book of a Month that stands at `ledger`.
    ///
    /// # Errors
    /// The first page that such a Month cannot have.
    pub fn check(&self, ledger: &Ledger, data: &HomeData) -> Result<(), DayBookMisfit> {
        self.check_days(ledger.day, data.clock.month_days)?;
        self.check_order()
    }

    fn check_days(&self, today: Day, month_days: Day) -> Result<(), DayBookMisfit> {
        for &Page { day, .. } in &self.pages {
            if !(1..=month_days).contains(&day) {
                return Err(DayBookMisfit::NotOfTheMonth { day, month_days });
            }
            if day > today {
                return Err(DayBookMisfit::AfterToday { day, today });
            }
        }
        Ok(())
    }

    fn check_order(&self) -> Result<(), DayBookMisfit> {
        let mut neighbours = self.pages.windows(2).map(|pair| (pair[0].day, pair[1].day));
        match neighbours.find(|(after, day)| day <= after) {
            Some((after, day)) => Err(DayBookMisfit::OutOfOrder { day, after }),
            None => Ok(()),
        }
    }
}

impl Page {
    /// What the day did to the purse: the sum of its `parts`.
    pub fn aether(&self) -> Aether60 {
        self.parts().map(|line| line.aether).sum()
    }

    /// The lines that cost or brought Aether, each with its fact as the source.
    pub fn parts(&self) -> impl Iterator<Item = &Line> {
        self.lines.iter().filter(|line| line.aether != 0)
    }

    /// Whether the day brought its income and nothing else.
    pub fn is_quiet(&self) -> bool {
        matches!(
            self.lines.as_slice(),
            [Line {
                fact: Fact::Income,
                ..
            }]
        )
    }

    /// Work can be begun and stopped without end while time stands, so only the last such line of a
    /// Bench stays.
    fn write(&mut self, line: Line) {
        if let Some(bench) = line.fact.bench_begun_or_stopped() {
            self.lines
                .retain(|kept| kept.fact.bench_begun_or_stopped() != Some(bench));
        }
        self.lines.push(line);
    }
}

impl Fact {
    fn bench_begun_or_stopped(&self) -> Option<BenchId> {
        match self {
            Self::WorkBegun { bench, .. } | Self::WorkStopped { bench, .. } => Some(*bench),
            _ => None,
        }
    }

    /// A line that leaves the purse alone.
    fn free(self) -> Line {
        self.with(0)
    }

    fn with(self, aether: Aether60) -> Line {
        Line { fact: self, aether }
    }
}

impl Moment<'_> {
    /// What the player chose, for the choices that no event tells or whose price no event names.
    fn lines_of_choice(&self, action: &HomeAction) -> Vec<Line> {
        match action {
            HomeAction::Assign { bench, .. } => self.lines_of_work_begun(*bench),
            HomeAction::Stop { bench } => {
                let job = self.job_on(&self.before.benches, *bench);
                vec![Fact::WorkStopped { bench: *bench, job }.free()]
            }
            HomeAction::PlaceShelf { plot } => {
                vec![Fact::ShelfPlaced { plot: *plot }.with(self.purse_change())]
            }
            HomeAction::BuildUse { use_id } => {
                let built = Fact::UseBuilt {
                    use_id: use_id.clone(),
                    from: BuildFrom::Button,
                };
                vec![built.with(self.purse_change())]
            }
            HomeAction::AnswerEvent { id, choice, .. } => {
                let answered = Fact::EventAnswered {
                    id: id.clone(),
                    choice: choice.clone(),
                };
                vec![answered.with(self.purse_change())]
            }
            // The event each of them raises tells it.
            HomeAction::FileTender { .. }
            | HomeAction::GoToWeighing
            | HomeAction::RecordWeighing(_)
            | HomeAction::CloseMonth
            | HomeAction::PickLead { .. }
            | HomeAction::NameQuietArea { .. }
            | HomeAction::ChooseTrial { .. } => vec![],
            // Putting a card away changes nothing, and a battle can be started again without end.
            HomeAction::Dismiss(_) | HomeAction::StartWeighing => vec![],
        }
    }

    fn lines_of_work_begun(&self, bench: BenchId) -> Vec<Line> {
        let job = self.job_on(&self.after.benches, bench);
        let begun = Fact::WorkBegun {
            bench,
            job: job.clone(),
        };
        match self.purse_change() {
            0 => vec![begun.free()],
            paid => vec![Fact::JobPaid { job }.with(paid), begun.free()],
        }
    }

    /// The line of an event that tells the player something their choice has not told already.
    fn line_of(&self, event: &HomeEvent) -> Option<Line> {
        let fact = match event {
            HomeEvent::Dusk { banked } => return Some(Fact::Income.with(*banked)),
            HomeEvent::ProjectDone { job, .. } => {
                let done = Fact::WorkDone { job: job.clone() };
                return Some(done.with(self.pay_of(job)));
            }
            HomeEvent::BenchBack { bench, paid } => {
                return Some(Fact::BenchBack { bench: *bench }.with(*paid));
            }
            HomeEvent::AetherBanked { aether } => {
                let from = self.source_of_the_banked();
                return Some(Fact::AetherBanked { from }.with(*aether));
            }
            HomeEvent::TrialHeld { project } => Fact::TrialHeld {
                job: self.job_of(*project),
            },
            HomeEvent::ShelfBuilt { plot } => Fact::ShelfBuilt { plot: *plot },
            HomeEvent::MeasureMoved(line) => measure_moved(line),
            HomeEvent::TrustMoved { faction, delta } => Fact::TrustMoved {
                faction: *faction,
                delta: *delta,
            },
            HomeEvent::TenderFiled {
                faction,
                area,
                by_keepers,
            } => Fact::TenderFiled {
                faction: *faction,
                area: *area,
                by_keepers: *by_keepers,
            },
            HomeEvent::Called => Fact::WentToWeighing,
            HomeEvent::WeighingRecorded { result } => Fact::Weighed { result: *result },
            HomeEvent::SayRead { holder, area } => Fact::SayRead {
                holder: *holder,
                area: *area,
            },
            HomeEvent::UseBuilt {
                use_id,
                from: from @ BuildFrom::Say,
            } => Fact::UseBuilt {
                use_id: use_id.clone(),
                from: *from,
            },
            HomeEvent::MarkSet { mark } => Fact::MarkSet { mark: mark.clone() },
            HomeEvent::LampOut => Fact::LampOut,
            HomeEvent::EchoFired => Fact::EchoFired,
            HomeEvent::MonthClosed => Fact::MonthClosed,
            HomeEvent::LeadsDrawn { leads, .. } => Fact::LeadsDrawn {
                leads: leads.clone(),
            },
            HomeEvent::LeadPicked {
                card, by_default, ..
            } => Fact::LeadPicked {
                card: card.clone(),
                by_default: *by_default,
            },
            HomeEvent::EventOpened { id } => Fact::EventOpened { id: id.clone() },
            HomeEvent::BenchAway { bench, back_on } => Fact::BenchAway {
                bench: *bench,
                back_on: *back_on,
            },
            HomeEvent::QuietSayNamed { discovery, area } => Fact::QuietSayNamed {
                discovery: discovery.clone(),
                area: *area,
            },
            HomeEvent::TrialChosen {
                discovery,
                manner,
                by_default,
            } => Fact::TrialChosen {
                discovery: discovery.clone(),
                manner: *manner,
                by_default: *by_default,
            },
            // The player's choice has told these, with their price.
            HomeEvent::ShelfPlaced { .. }
            | HomeEvent::UseBuilt {
                from: BuildFrom::Button,
                ..
            }
            | HomeEvent::EventAnswered { .. } => return None,
            // A refusal did nothing; a day is its page; a card is told by what opened it or by its
            // answer; a free Bench by the work that ended.
            HomeEvent::Refused { .. }
            | HomeEvent::DayBegan { .. }
            | HomeEvent::PromptOpened(_)
            | HomeEvent::BenchFree { .. } => return None,
            // These come every day while a Bench works or a lamp burns.
            HomeEvent::BenchDay { .. } | HomeEvent::RingBurned { .. } => return None,
        };
        Some(fact.free())
    }

    fn purse_change(&self) -> Aether60 {
        self.after.aether - self.before.aether
    }

    /// What a finished job pays: no event names the nets' pay.
    fn pay_of(&self, job: &Job) -> Aether60 {
        match job {
            Job::MendingNets => aether(self.data.jobs.mending_nets.pays_aether.into()),
            Job::Research { .. } | Job::ReadyUse { .. } | Job::AskQuestion => 0,
        }
    }

    /// The clock reads the Say, and the player's choice settles a quiet one.
    fn source_of_the_banked(&self) -> AetherSource {
        match self.accepted {
            None => AetherSource::Weighing,
            Some(_) => AetherSource::QuietSay,
        }
    }

    fn job_on(&self, benches: &[Bench; 2], bench: BenchId) -> Job {
        let project = benches[usize::from(bench.0)].project;
        self.job_of(project.expect("work is begun or stopped on a Bench that has it"))
    }

    fn job_of(&self, project: ProjectId) -> Job {
        self.after.projects[&project].job.clone()
    }
}

fn measure_moved(line: &CauseLine) -> Fact {
    Fact::MeasureMoved {
        measure: line.measure,
        delta: line.delta,
        cause: line.cause.clone(),
    }
}

fn is_nothing(aether: &Aether60) -> bool {
    *aether == 0
}
