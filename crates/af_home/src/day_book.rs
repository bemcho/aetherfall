//! What the Month has seen, a page a day: what happened, what the player chose, and the Aether each
//! of them cost or brought. A record for the player: no rule reads it and the state hash leaves it
//! out. The save keeps it, because a state does not tell the days that led to it (Gregory, "Game
//! Engine Architecture", 14.4.5).

pub use crate::save_fit::UnknownName;
use crate::{
    command::{HomeAction, HomeEvent},
    data::HomeData,
    events::Pending,
    ids::{BenchId, PlotId, ProjectId},
    ledger::{Bench, Job, Ledger, TrialManner},
    measures::{BuildFrom, Cause, CauseLine},
    save_fit::{self, Names},
    time::{BenchDays, Day},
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
#[serde(deny_unknown_fields)]
pub enum Fact {
    /// The day's income as it was banked at dusk, with what events made of it.
    Income {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        by_events: Vec<EventIncome>,
    },
    /// From this day on the event `id` changes the income no more.
    EventIncomeEnded {
        id: String,
    },
    /// The price of a job, apart from `WorkBegun`: it stays on the page when the job is stopped on
    /// the same day.
    JobPaid {
        job: Job,
    },
    /// By the player, or by itself as the fixed nets do.
    WorkBegun {
        bench: BenchId,
        job: Job,
    },
    /// A job begun and stopped on earlier days is at work again.
    WorkResumed {
        bench: BenchId,
        job: Job,
    },
    WorkStopped {
        bench: BenchId,
        job: Job,
    },
    WorkDone {
        bench: BenchId,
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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<ChoiceTarget>,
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

/// What an event adds to the day's income, less than 0 for what it takes.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventIncome {
    pub id: String,
    pub aether: Aether60,
}

/// What an event's choice was used on.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ChoiceTarget {
    /// The Bench it sent away.
    Bench(BenchId),
    /// The job that gained or lost bench-days.
    Job(Job),
}

/// Where Aether that a Say pays comes from.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum AetherSource {
    /// Carried home from the Weighing.
    Weighing,
    QuietSay,
}

/// What the book must know of the home as it was: the rest still stands in the Ledger afterwards.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Before {
    aether: Aether60,
    benches: [Bench; 2],
    bench_days_done: [BenchDays; 2],
    event_incomes: Vec<EventIncome>,
}

impl Before {
    pub fn of(ledger: &Ledger) -> Self {
        Self {
            aether: ledger.aether,
            benches: ledger.benches,
            bench_days_done: bench_days_done(ledger),
            event_incomes: event_incomes(ledger),
        }
    }
}

/// Of the job on each Bench; 0 on an idle one.
fn bench_days_done(ledger: &Ledger) -> [BenchDays; 2] {
    ledger.benches.map(|bench| {
        let job = bench.project.and_then(|id| ledger.projects.get(&id));
        job.map_or(0, |project| project.done)
    })
}

/// What the events still in effect make of each day's income.
fn event_incomes(ledger: &Ledger) -> Vec<EventIncome> {
    let pending = ledger.pending.iter();
    pending
        .filter_map(|effect| match effect {
            Pending::Income {
                id, aether_per_day, ..
            } => Some(EventIncome {
                id: id.clone(),
                aether: aether((*aether_per_day).into()),
            }),
            Pending::Measure { .. } => None,
        })
        .collect()
}

/// One command, or one step of the clock. Commands of the same tick are a moment each, so that
/// every price is the change of the purse and no rule is reckoned twice.
#[derive(Clone, Debug)]
pub struct Moment<'a> {
    pub before: Before,
    /// `None` for a step of the clock. A command that `events` refuse writes nothing.
    pub command: Option<&'a HomeAction>,
    pub events: &'a [HomeEvent],
    pub after: &'a Ledger,
    pub data: &'a HomeData,
}

/// Why a book is not that of the Month it was saved with.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum DayBookMisfit {
    NotOfTheMonth {
        day: Day,
        month_days: Day,
    },
    AfterToday {
        day: Day,
        today: Day,
    },
    OutOfOrder {
        day: Day,
        after: Day,
    },
    PurseNotTheLedgers {
        day: Day,
        book: Aether60,
        ledger: Aether60,
    },
    AetherBeyondCount(Entry),
    NamesTheUnknown {
        entry: Entry,
        name: UnknownName,
    },
}

/// A line of the book, for whoever looks for it in the file. The lines of a day count from 1.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Entry {
    pub day: Day,
    pub line: usize,
}

impl std::fmt::Display for Entry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {} of day {}", self.line, self.day)
    }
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
            Self::PurseNotTheLedgers { day, book, ledger } => write!(
                f,
                "the day book ends day {day} with {book} sixtieths of Aether in the purse, and the save has {ledger}"
            ),
            Self::AetherBeyondCount(entry) => write!(
                f,
                "the day book's Aether is more than can be counted at {entry}"
            ),
            Self::NamesTheUnknown { entry, name } => {
                write!(f, "the day book names, at {entry}, {name}")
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
        let page = self.turn_to_today(moment.after, moment.data);
        for line in moment.lines() {
            page.write(line);
        }
    }

    /// Today's page with the purse as it is, begun if the book has none yet.
    pub(crate) fn turn_to_today(&mut self, ledger: &Ledger, data: &HomeData) -> &mut Page {
        let page = self.page_of(page_day(ledger, data));
        page.purse = ledger.aether;
        page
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

    /// Whether this can be the book of a Month that stands at `ledger`. Every sum of a book that
    /// passes can be reckoned, and all that it names exists.
    ///
    /// # Errors
    /// The first page that such a Month cannot have.
    pub fn check(&self, ledger: &Ledger, data: &HomeData) -> Result<(), DayBookMisfit> {
        self.check_days(ledger.day, data.clock.month_days)?;
        self.check_order()?;
        self.check_purse(ledger.aether)?;
        self.check_sums()?;
        self.check_names(data)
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

    fn check_purse(&self, ledger: Aether60) -> Result<(), DayBookMisfit> {
        match self.pages.last() {
            Some(&Page {
                day, purse: book, ..
            }) if book != ledger => Err(DayBookMisfit::PurseNotTheLedgers { day, book, ledger }),
            _ => Ok(()),
        }
    }

    /// Adds up every amount without its sign: no sum of some of the lines is larger.
    fn check_sums(&self) -> Result<(), DayBookMisfit> {
        let mut total: Aether60 = 0;
        for (entry, line) in self.entries() {
            let sum = line.aether.checked_abs();
            total = sum
                .and_then(|amount| total.checked_add(amount))
                .ok_or(DayBookMisfit::AetherBeyondCount(entry))?;
        }
        Ok(())
    }

    /// By the check of the ledger's own names.
    fn check_names(&self, data: &HomeData) -> Result<(), DayBookMisfit> {
        for (entry, line) in self.entries() {
            let mut names = Names::default();
            line.fact.tell_names(&mut names);
            save_fit::check_names(&names, data)
                .map_err(|name| DayBookMisfit::NamesTheUnknown { entry, name })?;
        }
        Ok(())
    }

    fn entries(&self) -> impl Iterator<Item = (Entry, &Line)> {
        self.pages.iter().flat_map(|page| {
            let numbered = (1..).zip(&page.lines);
            numbered.map(|(line, content)| {
                (
                    Entry {
                        day: page.day,
                        line,
                    },
                    content,
                )
            })
        })
    }
}

/// The day whose page is written while the Month stands at `ledger`. That page is not finished.
pub(crate) fn page_day(ledger: &Ledger, data: &HomeData) -> Day {
    ledger.day.min(data.clock.month_days)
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

    /// Whether the day brought its income, untouched by any event, and nothing else.
    pub fn is_quiet(&self) -> bool {
        matches!(
            self.lines.as_slice(),
            [Line {
                fact: Fact::Income { by_events },
                ..
            }] if by_events.is_empty()
        )
    }

    /// Work can be begun and stopped without end while time stands, so a job keeps one such line
    /// for its Bench, the last, and none once it is where the day found it.
    fn write(&mut self, line: Line) {
        let Some(work) = line.fact.work_moved() else {
            self.lines.push(line);
            return;
        };
        let mut kept = self.lines.iter();
        let earlier = kept.position(|kept| kept.fact.work_moved() == Some(work));
        let earlier = earlier.map(|at| self.lines.remove(at));
        if !earlier.is_some_and(|earlier| line.fact.takes_back(&earlier.fact)) {
            self.lines.push(line);
        }
    }
}

impl Fact {
    /// The Bench and the job of work that was begun, resumed or stopped.
    fn work_moved(&self) -> Option<(BenchId, &Job)> {
        match self {
            Self::WorkBegun { bench, job }
            | Self::WorkResumed { bench, job }
            | Self::WorkStopped { bench, job } => Some((*bench, job)),
            _ => None,
        }
    }

    /// Whether this puts the same work back where it was before `earlier`.
    fn takes_back(&self, earlier: &Self) -> bool {
        matches!(
            (self, earlier),
            (Self::WorkResumed { .. }, Self::WorkStopped { .. })
                | (Self::WorkStopped { .. }, Self::WorkResumed { .. })
        )
    }

    /// Adds each id and index of this fact to `names`. Those of cards are left out, as in the
    /// ledger: the pack check answers for them.
    fn tell_names<'a>(&'a self, names: &mut Names<'a>) {
        match self {
            Self::Income { by_events } => by_events.iter().for_each(|held| names.event(&held.id)),
            Self::EventIncomeEnded { id } | Self::EventOpened { id } => names.event(id),
            Self::JobPaid { job } | Self::TrialHeld { job } => names.job(job),
            Self::WorkBegun { bench, job }
            | Self::WorkResumed { bench, job }
            | Self::WorkStopped { bench, job }
            | Self::WorkDone { bench, job } => {
                names.bench(*bench);
                names.job(job);
            }
            Self::BenchAway { bench, .. } | Self::BenchBack { bench } => names.bench(*bench),
            Self::TrialChosen { discovery, .. } => names.trial(discovery),
            Self::ShelfPlaced { plot } | Self::ShelfBuilt { plot } => names.plot(*plot),
            Self::QuietSayNamed { discovery, area } => names.use_in(discovery, *area),
            Self::UseBuilt { use_id, .. } => names.use_id(use_id),
            Self::MarkSet { mark } => names.mark(mark),
            Self::EventAnswered { id, choice, target } => {
                names.choice(id, choice);
                match target {
                    Some(ChoiceTarget::Bench(bench)) => names.bench(*bench),
                    Some(ChoiceTarget::Job(job)) => names.job(job),
                    None => {}
                }
            }
            Self::MeasureMoved { cause, .. } => names.cause(cause),
            Self::LeadsDrawn { .. } | Self::LeadPicked { .. } => {}
            Self::TenderFiled { .. }
            | Self::WentToWeighing
            | Self::Weighed { .. }
            | Self::SayRead { .. }
            | Self::AetherBanked { .. }
            | Self::LampOut
            | Self::EchoFired
            | Self::TrustMoved { .. }
            | Self::MonthClosed => {}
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
    fn lines(&self) -> Vec<Line> {
        if self.is_refused() {
            return vec![];
        }
        let chosen = self.command.map(|action| self.lines_of_choice(action));
        let told = self.events.iter().filter_map(|event| self.line_of(event));
        let mut lines = chosen.unwrap_or_default();
        lines.extend(told);
        lines.extend(self.lines_of_ended_incomes());
        lines.extend(self.lines_of_work_taken_up());
        lines
    }

    fn is_refused(&self) -> bool {
        let mut events = self.events.iter();
        events.any(|event| matches!(event, HomeEvent::Refused { .. }))
    }

    /// What the player chose, for the choices that no event tells or whose price no event names.
    fn lines_of_choice(&self, action: &HomeAction) -> Vec<Line> {
        match action {
            HomeAction::Assign { bench, .. } => self.lines_of_job_paid(*bench),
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
                    target: self.target_of_choice(),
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

    /// `lines_of_work_taken_up` tells that the work began.
    fn lines_of_job_paid(&self, bench: BenchId) -> Vec<Line> {
        match self.purse_change() {
            0 => vec![],
            paid => {
                let job = self.job_on(&self.after.benches, bench);
                vec![Fact::JobPaid { job }.with(paid)]
            }
        }
    }

    /// The Bench that the answered event sent away, or else the job whose bench-days it changed.
    fn target_of_choice(&self) -> Option<ChoiceTarget> {
        let sent_away = self.events.iter().find_map(|event| match event {
            HomeEvent::BenchAway { bench, .. } => Some(ChoiceTarget::Bench(*bench)),
            _ => None,
        });
        sent_away.or_else(|| self.job_with_other_bench_days().map(ChoiceTarget::Job))
    }

    fn job_with_other_bench_days(&self) -> Option<Job> {
        let after = bench_days_done(self.after);
        let mut days = self.before.bench_days_done.iter().zip(&after);
        let at = days.position(|(before, after)| before != after)?;
        self.after.benches[at].project.map(|id| self.job_of(id))
    }

    /// No event tells the dawn from which an event leaves the income alone again.
    fn lines_of_ended_incomes(&self) -> impl Iterator<Item = Line> {
        let still_held = event_incomes(self.after);
        let before = self.before.event_incomes.iter();
        before
            .filter(move |income| !still_held.contains(income))
            .map(|income| {
                let id = income.id.clone();
                Fact::EventIncomeEnded { id }.free()
            })
    }

    /// The work that a Bench has now and had not before, whoever began it.
    fn lines_of_work_taken_up(&self) -> impl Iterator<Item = Line> {
        let benches = self.before.benches.iter().zip(&self.after.benches);
        benches
            .filter(|(before, after)| before.project != after.project)
            .filter_map(|(_, bench)| Some(self.work_taken_up(bench.id, bench.project?).free()))
    }

    fn work_taken_up(&self, bench: BenchId, project: ProjectId) -> Fact {
        let project = &self.after.projects[&project];
        let job = project.job.clone();
        if project.started_day == self.after.day {
            Fact::WorkBegun { bench, job }
        } else {
            Fact::WorkResumed { bench, job }
        }
    }

    /// The line of an event that tells the player something their choice has not told already.
    fn line_of(&self, event: &HomeEvent) -> Option<Line> {
        let fact = match event {
            HomeEvent::Dusk { banked } => {
                let by_events = event_incomes(self.after);
                return Some(Fact::Income { by_events }.with(*banked));
            }
            HomeEvent::ProjectDone { project, job } => {
                let done = Fact::WorkDone {
                    bench: self.bench_that_had(*project),
                    job: job.clone(),
                };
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
            // A refusal is no moment to tell; a day is its page; a card is told by what opened it
            // or by its answer; a free Bench by the work that ended.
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
        match self.command {
            None => AetherSource::Weighing,
            Some(_) => AetherSource::QuietSay,
        }
    }

    fn bench_that_had(&self, project: ProjectId) -> BenchId {
        let mut benches = self.before.benches.iter();
        let bench = benches.find(|bench| bench.project == Some(project));
        bench.expect("work is finished on a Bench").id
    }

    fn job_on(&self, benches: &[Bench; 2], bench: BenchId) -> Job {
        let project = benches[usize::from(bench.0)].project;
        self.job_of(project.expect("work is paid for or stopped on a Bench that has it"))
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
