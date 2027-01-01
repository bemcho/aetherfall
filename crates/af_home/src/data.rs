use crate::{
    events::{self, ScriptedEvent},
    ids::{BenchId, PerFaction},
    ledger::Rider,
    measures::{self, Measures},
    schedule::{self, EventPlan},
    time::{BenchDays, Day},
};
use af_cards::{
    draw::DrawWeights,
    pattern::{PatternKind, PatternRow, parse_patterns},
    tree::{TreeEntry, parse_tree},
    use_row::{Area, Field, Measure, Use},
};
use af_sim::{LossCause, fixed::PerMille, ids::Faction};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fmt, fs, num::NonZeroU16, path::Path};

const HOME_RON: &str = include_str!("../../../data/home/home.ron");
const TREE_FILE: &str = "tree_pla.ron";
const TREE_RON: &str = include_str!("../../../data/home/tree_pla.ron");
const PATTERNS_FILE: &str = "pattern_book.ron";
const PATTERNS_RON: &str = include_str!("../../../data/home/pattern_book.ron");
pub(crate) const EVENTS_FILE: &str = "events.ron";
const EVENTS_RON: &str = include_str!("../../../data/home/events.ron");
const MONTHS_PER_YEAR: u32 = 12; // V2 L470
const BENCH_HALLS: usize = 2;

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PatternCheckRules {
    pub kit_vp_limit_pm: PerMille,
    pub targets: Vec<PatternTarget>,
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PatternTarget {
    pub target: String,
    pub units: Vec<String>,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HomeData {
    pub clock: ClockRules,
    pub calendar: CalendarRules,
    pub start: StartRules,
    pub clamp: ClampRules,
    pub income: IncomeRules,
    pub jobs: JobRules,
    pub quiet_say: QuietSayRules,
    pub shelf: ShelfRules,
    pub board_fixed: BoardFixedRules,
    pub pattern_check: PatternCheckRules,
    pub tender: TenderRules,
    pub weighing: WeighRules,
    pub free_use: FreeUseRules,
    pub mark: MarkRules,
    pub trust: TrustRules,
    pub covenant: CovenantRules,
    pub echo: EchoRules,
    pub aims: AimRules,
    pub lit_boxes: LitBoxRules,
    #[serde(default)]
    pub tree: Vec<TreeEntry>,
    #[serde(default)]
    pub patterns: Vec<PatternRow>,
    #[serde(default)]
    pub events: Vec<ScriptedEvent>,
    /// The days the Months have them on.
    #[serde(default)]
    pub event_plan: EventPlan,
}
/// `events.ron`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EventsFile {
    plan: EventPlan,
    events: Vec<ScriptedEvent>,
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClockRules {
    pub month_days: Day,
    pub fast_from_day: Day,
    pub fast_multiplier: u32,
    pub hash_every_ticks: u32,
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CalendarRules {
    pub year: u16,
    pub month: u16,
    pub days_per_month: Day,
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CalendarDate {
    pub year: u16,
    pub month: u16,
    pub day: Day,
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartRules {
    pub aether: i32,
    pub hearth: i32,
    pub guard: i32,
    pub accord: i32,
    pub trust_tidewardens: i32,
    pub trust_ironcrown: i32,
    pub trust_others: i32,
    pub others_count: u8,
    pub accord_lowest: u8,
}
/// The inclusive range every measure and every Trust value stays in.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClampRules {
    pub min: i32,
    pub max: i32,
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoardFixedRules {
    pub lift_lp: i32,
    pub load_lp: i32,
    pub headroom_lp: i32,
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IncomeRules {
    pub glean_per_day_aether: i32,
}
impl StartRules {
    pub fn measures(&self) -> Measures {
        Measures {
            hearth: self.hearth,
            guard: self.guard,
            accord: self.accord,
        }
    }
    pub fn trust(&self) -> PerFaction<i32> {
        PerFaction {
            tidewardens: self.trust_tidewardens,
            ironcrown: self.trust_ironcrown,
        }
    }
    fn validate(&self) -> Result<(), HomeDataError> {
        self.check_accord_lowest()?;
        self.check_accord()
    }
    fn check_accord_lowest(&self) -> Result<(), HomeDataError> {
        let values = measures::trust_values(&self.trust(), self.trust_others, self.others_count);
        let count = values.len();
        if !(1..=count).contains(&usize::from(self.accord_lowest)) {
            return Err(HomeDataError::new(
                "start.accord_lowest",
                format!("expected 1 to {count}, the Trust values Accord averages"),
            ));
        }
        Ok(())
    }
    /// The Accord the rule gives `trust`; the other factions stay at `trust_others`.
    pub fn accord_of(&self, trust: &PerFaction<i32>) -> i32 {
        measures::accord(
            trust,
            self.trust_others,
            self.others_count,
            self.accord_lowest,
        )
    }
    /// The Accord on day 1 is the rule's Accord, not a second copy of it.
    fn check_accord(&self) -> Result<(), HomeDataError> {
        let rule = self.accord_of(&self.trust());
        if self.accord != rule {
            return Err(HomeDataError::new(
                "start.accord",
                format!(
                    "{} is not the Accord {rule} of the {} lowest Trust values",
                    self.accord, self.accord_lowest
                ),
            ));
        }
        Ok(())
    }
}
impl ClampRules {
    /// `value` held within `min..=max`.
    pub fn limit(&self, value: i32) -> i32 {
        value.clamp(self.min, self.max)
    }
    fn validate(&self) -> Result<(), HomeDataError> {
        if self.min > self.max {
            return Err(HomeDataError::new("clamp.min", "must not exceed max"));
        }
        Ok(())
    }
}
impl CalendarRules {
    /// The date `days` after the first day of play; the year turns over after its last month.
    fn date_after(&self, days: u32) -> CalendarDate {
        let per_month = u32::from(self.days_per_month);
        let months = u32::from(self.month - 1) + days / per_month;
        let part = |count: u32| u16::try_from(count).expect("no Month number reaches so far");
        CalendarDate {
            year: self.year + part(months / MONTHS_PER_YEAR),
            month: part(months % MONTHS_PER_YEAR + 1),
            day: part(days % per_month + 1),
        }
    }
    fn validate(&self) -> Result<(), HomeDataError> {
        if self.days_per_month == 0 {
            return Err(HomeDataError::new(
                "calendar.days_per_month",
                "must be positive",
            ));
        }
        if !(1..=MONTHS_PER_YEAR).contains(&self.month.into()) {
            return Err(HomeDataError::new(
                "calendar.month",
                format!("expected 1 to {MONTHS_PER_YEAR}"),
            ));
        }
        Ok(())
    }
}
impl ClockRules {
    fn validate(&self) -> Result<(), HomeDataError> {
        if self.month_days == 0 || self.month_days == Day::MAX {
            return Err(HomeDataError::new(
                "clock.month_days",
                "must allow at least one day and a closing dawn",
            ));
        }
        if !(1..=self.month_days + 1).contains(&self.fast_from_day) {
            return Err(HomeDataError::new(
                "clock.fast_from_day",
                "must fall between day 1 and the close",
            ));
        }
        if self.fast_multiplier == 0 {
            return Err(HomeDataError::new(
                "clock.fast_multiplier",
                "must be positive",
            ));
        }
        if self.hash_every_ticks == 0 {
            return Err(HomeDataError::new(
                "clock.hash_every_ticks",
                "must be positive",
            ));
        }
        Ok(())
    }
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HomeDataError {
    pub file: String,
    pub field: String,
    pub message: String,
}
impl HomeDataError {
    pub(crate) fn at(file: &str, field: &str, message: impl ToString) -> Self {
        Self {
            file: file.into(),
            ..Self::new(field, message)
        }
    }
    fn new(field: &str, message: impl ToString) -> Self {
        Self {
            file: "home.ron".into(),
            field: field.into(),
            message: message.to_string(),
        }
    }
}
impl fmt::Display for HomeDataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}: {}", self.file, self.field, self.message)
    }
}
impl std::error::Error for HomeDataError {}
impl HomeData {
    pub fn builtin() -> Result<Self, HomeDataError> {
        Self::parse(HOME_RON)
    }
    pub fn from_dir(dir: &Path) -> Result<Self, HomeDataError> {
        let read = |file: &str| {
            let path = dir.join("home").join(file);
            fs::read_to_string(&path)
                .map_err(|e| HomeDataError::at(file, "(read)", format!("{}: {e}", path.display())))
        };
        Self::load(
            &read("home.ron")?,
            &read(TREE_FILE)?,
            &read(PATTERNS_FILE)?,
            &read(EVENTS_FILE)?,
        )
    }
    pub fn parse(home_ron: &str) -> Result<Self, HomeDataError> {
        Self::load(home_ron, TREE_RON, PATTERNS_RON, EVENTS_RON)
    }
    fn load(
        home_ron: &str,
        tree: &str,
        patterns: &str,
        events: &str,
    ) -> Result<Self, HomeDataError> {
        let mut data: Self =
            ron::from_str(home_ron).map_err(|e| HomeDataError::new("(parse)", e))?;
        data.clock.validate()?;
        data.calendar.validate()?;
        data.start.validate()?;
        data.clamp.validate()?;
        data.tender.validate(data.clock.month_days)?;
        data.weighing.validate(&data.tender)?;
        data.free_use.validate()?;
        data.covenant.validate()?;
        data.quiet_say.validate()?;
        data.trust.open_trial.validate()?;
        data.echo.validate(&data.mark)?;
        data.lit_boxes.validate()?;
        data.tree = parse_tree(tree).map_err(|e| HomeDataError::at(TREE_FILE, "(parse)", e))?;
        data.validate_tree()?;
        data.validate_research()?;
        data.validate_jobs()?;
        if data.shelf.aether < 0 {
            return Err(HomeDataError::new(
                "shelf.aether",
                "expected a nonnegative price",
            ));
        }
        if !(1..=data.clock.month_days).contains(&data.shelf.appears_after_days) {
            return Err(HomeDataError::new(
                "shelf.appears_after_days",
                "expected a delay within the month",
            ));
        }
        data.patterns =
            parse_patterns(patterns).map_err(|e| HomeDataError::at(PATTERNS_FILE, "(parse)", e))?;
        data.validate_patterns()?;
        let events: EventsFile =
            ron::from_str(events).map_err(|e| HomeDataError::at(EVENTS_FILE, "(parse)", e))?;
        data.events = events.events;
        data.event_plan = events.plan;
        events::validate_events(&data.events)?;
        schedule::validate_plan(&data)?;
        Ok(data)
    }
    fn validate_patterns(&self) -> Result<(), HomeDataError> {
        let mut ids = BTreeSet::new();
        for row in &self.patterns {
            let error = |field: &str, message: &str| {
                HomeDataError::at(PATTERNS_FILE, &format!("{}.{field}", row.id), message)
            };
            if !ids.insert(&row.id) {
                return Err(error("id", "duplicate pattern"));
            }
            if self.entry(&row.discovery).is_none() {
                return Err(error("discovery", "unknown discovery"));
            }
            if row.kind == PatternKind::Kit
                && !self
                    .pattern_check
                    .targets
                    .iter()
                    .any(|t| t.target == row.target)
            {
                return Err(error("target", "unknown Kit target"));
            }
        }
        Ok(())
    }
    fn validate_tree(&self) -> Result<(), HomeDataError> {
        let mut ids = BTreeSet::new();
        let mut uses = BTreeSet::new();
        for entry in &self.tree {
            if !ids.insert(&entry.id) {
                return Err(HomeDataError::at(
                    TREE_FILE,
                    &format!("{}.id", entry.id),
                    "duplicate discovery",
                ));
            }
            for row in entry.rows() {
                let error = |field: &str, message: &str| {
                    HomeDataError::at(TREE_FILE, &format!("{}.{field}", row.id), message)
                };
                if row.discovery != entry.id {
                    return Err(error("discovery", "must name its entry"));
                }
                if row.id != format!("{}.{:?}", entry.id, row.area) || !uses.insert(&row.id) {
                    return Err(error("id", "expected a unique discovery.area"));
                }
            }
            if entry.common_use.area != Area::Common {
                return Err(HomeDataError::at(
                    TREE_FILE,
                    &format!("{}.area", entry.common_use.id),
                    "expected Common",
                ));
            }
        }
        Ok(())
    }
    /// The date of `day` in the Month of play `month`: each Month begins on the day after the last
    /// day of the one before it.
    pub fn date_of(&self, month: NonZeroU16, day: Day) -> CalendarDate {
        let months_before = u32::from(month.get() - 1);
        let days_before = months_before * u32::from(self.clock.month_days) + u32::from(day - 1);
        self.calendar.date_after(days_before)
    }
    pub fn entry(&self, id: &str) -> Option<&TreeEntry> {
        self.tree.iter().find(|e| e.id == id)
    }
    pub fn use_row(&self, use_id: &str) -> Option<&Use> {
        self.tree
            .iter()
            .flat_map(TreeEntry::rows)
            .find(|u| u.id == use_id)
    }
    /// The use that `discovery` has for `area`, if its row has one.
    pub fn area_use(&self, discovery: &str, area: Area) -> Option<&Use> {
        self.entry(discovery)?
            .uses
            .iter()
            .find(|row| row.area == area)
    }
    /// Every use a Month can build: those of each research topic, the topics in the data's order
    /// and each row's uses in its own.
    pub fn topic_uses(&self) -> impl Iterator<Item = &Use> {
        self.jobs
            .research
            .topics
            .iter()
            .filter_map(|topic| self.entry(&topic.discovery))
            .flat_map(|entry| &entry.uses)
    }
    pub fn hash(&self) -> u64 {
        let text = ron::to_string(self).expect("serializable home rules");
        af_sim::hash::fnv1a(text.as_bytes())
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobRules {
    pub research: ResearchRules,
    pub mending_nets: NetsRules,
    pub ready_use: ReadyRules,
    pub question: QuestionRules,
    /// The kinds of job each Bench's hall does, indexed by `BenchId`.
    pub hall_jobs: Vec<Vec<JobKind>>,
}
/// A kind of Bench job, whatever it works on.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum JobKind {
    Research,
    MendingNets,
    ReadyUse,
    AskQuestion,
}
impl JobRules {
    /// Whether `bench`'s hall does jobs of `kind`; a Bench that does not exist does none.
    pub fn hall_does(&self, bench: BenchId, kind: JobKind) -> bool {
        self.hall_jobs
            .get(usize::from(bench.0))
            .is_some_and(|kinds| kinds.contains(&kind))
    }
    fn validate_halls(&self) -> Result<(), HomeDataError> {
        let error = |message: &str| Err(HomeDataError::new("jobs.hall_jobs", message));
        if self.hall_jobs.len() != BENCH_HALLS || self.hall_jobs.iter().any(Vec::is_empty) {
            return error("expected one list of jobs for each Bench");
        }
        if !self.hall_does(BenchId(self.research.bench), JobKind::Research) {
            return error("expected Research in the hall of jobs.research.bench");
        }
        if !self.hall_does(BenchId(self.mending_nets.fixed_bench), JobKind::MendingNets) {
            return error("expected MendingNets in the hall of jobs.mending_nets.fixed_bench");
        }
        Ok(())
    }
}
/// The findings a Month can research, all on one Bench.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResearchRules {
    /// In the order the Bench offers them.
    pub topics: Vec<TopicRules>,
    pub bench: u8,
    pub trial_bench_day: BenchDays,
    /// Every topic's length when it starts under Season Tables.
    pub tables_bench_days: BenchDays,
}
/// One discovery to research and the areas the rival names when it goes to the Weighing.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TopicRules {
    pub discovery: String,
    pub rival_names: Area,
    /// Named instead when the finder's Tender already names `rival_names`.
    pub rival_if_named: Area,
}
impl ResearchRules {
    pub fn topic(&self, discovery: &str) -> Option<&TopicRules> {
        self.topics
            .iter()
            .find(|topic| topic.discovery == discovery)
    }
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetsRules {
    pub bench_days: u16,
    pub tables_bench_days: u16,
    pub pays_aether: i32,
    pub fixed_bench: u8,
    pub fixed_to_day: Day,
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadyRules {
    pub bench_days: u16,
    pub tables_bench_days: u16,
    pub from_day: Day,
}
/// Ask a question: its price, its lengths, when it is offered and what its Trial draws from
/// (HA 3.11).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuestionRules {
    pub aether: i32,
    pub bench_days: BenchDays,
    pub tables_bench_days: BenchDays,
    pub trial_bench_day: BenchDays,
    pub tables_trial_bench_day: BenchDays,
    pub from_day: Day,
    /// How often a save may ask; 0 hides the job.
    pub offers: u8,
    pub field: Field,
    pub tier: u8,
    pub tags: Vec<String>,
    pub draw_weights: DrawWeights,
}
impl QuestionRules {
    fn validate(&self) -> Result<(), HomeDataError> {
        if self.aether < 0 {
            return Err(HomeDataError::new(
                "jobs.question.aether",
                "expected a nonnegative price",
            ));
        }
        self.validate_trial_days()?;
        self.validate_tags()
    }
    fn validate_trial_days(&self) -> Result<(), HomeDataError> {
        for (field, trial, length) in [
            ("trial_bench_day", self.trial_bench_day, self.bench_days),
            (
                "tables_trial_bench_day",
                self.tables_trial_bench_day,
                self.tables_bench_days,
            ),
        ] {
            if !(1..=length).contains(&trial) {
                return Err(HomeDataError::new(
                    &format!("jobs.question.{field}"),
                    "outside the project",
                ));
            }
        }
        Ok(())
    }
    fn validate_tags(&self) -> Result<(), HomeDataError> {
        let distinct: BTreeSet<_> = self.tags.iter().collect();
        if self.tags.is_empty() || distinct.len() != self.tags.len() {
            return Err(HomeDataError::new(
                "jobs.question.tags",
                "expected one or more distinct tags",
            ));
        }
        Ok(())
    }
}
impl HomeData {
    fn validate_research(&self) -> Result<(), HomeDataError> {
        let research = &self.jobs.research;
        if research.bench > 1 {
            return Err(HomeDataError::new(
                "jobs.research.bench",
                "expected Bench 0 or 1",
            ));
        }
        if research.topics.is_empty() {
            return Err(HomeDataError::new(
                "jobs.research.topics",
                "expected one or more topics",
            ));
        }
        let mut listed = BTreeSet::new();
        let mut lengths = Vec::new();
        for topic in &research.topics {
            if !listed.insert(&topic.discovery) {
                return Err(HomeDataError::new(
                    "jobs.research.topics",
                    format!("{} is listed twice", topic.discovery),
                ));
            }
            lengths.push(self.validate_topic(topic)?);
        }
        self.check_one_proof_before_the_weighing(lengths)
    }

    /// A researchable entry that the Trial falls inside, whose row has every area the rival and
    /// the Keepers may name. Returns its bench-days.
    fn validate_topic(&self, topic: &TopicRules) -> Result<BenchDays, HomeDataError> {
        let error = |field: &str, message: String| {
            let field = format!("jobs.research.topics.{}.{field}", topic.discovery);
            HomeDataError::new(&field, message)
        };
        let unresearchable = || {
            let message = "expected a researchable entry with a valid cost";
            error("discovery", message.into())
        };
        let entry = self
            .entry(&topic.discovery)
            .filter(|e| e.first_playable == af_cards::tree::Playable::Researchable)
            .ok_or_else(unresearchable)?;
        let cost = entry
            .cost
            .filter(|c| c.aether >= 0 && c.bench_days > 0)
            .ok_or_else(unresearchable)?;
        if !(1..=cost.bench_days).contains(&self.jobs.research.trial_bench_day) {
            return Err(HomeDataError::new(
                "jobs.research.trial_bench_day",
                format!("outside the project of {}", topic.discovery),
            ));
        }
        self.check_research_under_tables(&topic.discovery, cost.bench_days)?;
        let has_use = |area| entry.uses.iter().any(|row| row.area == area);
        for (field, area) in [
            ("rival_names", topic.rival_names),
            ("rival_if_named", topic.rival_if_named),
        ] {
            if !has_use(area) {
                return Err(error(field, format!("no use for {area:?} in its row")));
            }
        }
        if topic.rival_names == topic.rival_if_named {
            return Err(error(
                "rival_if_named",
                "must differ from rival_names".into(),
            ));
        }
        if !has_use(self.tender.keepers_area) {
            return Err(HomeDataError::new(
                "tender.keepers_area",
                format!("{} has no use for it", topic.discovery),
            ));
        }
        Ok(cost.bench_days)
    }

    /// Season Tables never lengthens a research, and its Trial still falls inside it.
    fn check_research_under_tables(
        &self,
        discovery: &str,
        full: BenchDays,
    ) -> Result<(), HomeDataError> {
        let research = &self.jobs.research;
        if (research.trial_bench_day..=full).contains(&research.tables_bench_days) {
            return Ok(());
        }
        Err(HomeDataError::new(
            "jobs.research.tables_bench_days",
            format!("expected days from the Trial's to the length of {discovery}"),
        ))
    }

    /// One Bench proves the topics in turn, so no two proofs can both fall before the Weighing,
    /// and the Tender card is open for one proved topic at most.
    fn check_one_proof_before_the_weighing(
        &self,
        mut lengths: Vec<BenchDays>,
    ) -> Result<(), HomeDataError> {
        lengths.sort_unstable();
        let two_shortest: u32 = lengths.iter().take(2).map(|&days| u32::from(days)).sum();
        if lengths.len() > 1 && two_shortest < u32::from(self.tender.weighing_day) {
            return Err(HomeDataError::new(
                "jobs.research.topics",
                "two topics must take tender.weighing_day bench-days or more together",
            ));
        }
        Ok(())
    }

    fn validate_jobs(&self) -> Result<(), HomeDataError> {
        let research_bench = self.jobs.research.bench;
        let nets = &self.jobs.mending_nets;
        let ready = &self.jobs.ready_use;
        let question = &self.jobs.question;
        if nets.fixed_bench > 1 || nets.fixed_bench == research_bench {
            return Err(HomeDataError::new(
                "jobs.mending_nets.fixed_bench",
                "expected the other Bench",
            ));
        }
        self.jobs.validate_halls()?;
        for (name, base, tables) in [
            ("mending_nets", nets.bench_days, nets.tables_bench_days),
            ("ready_use", ready.bench_days, ready.tables_bench_days),
            ("question", question.bench_days, question.tables_bench_days),
        ] {
            if !(1..=base).contains(&tables) {
                return Err(HomeDataError::new(
                    &format!("jobs.{name}.tables_bench_days"),
                    "expected positive days within the base length",
                ));
            }
        }
        question.validate()
    }
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShelfRules {
    pub aether: i32,
    pub appears_after_days: u16,
    pub hearth: i32,
    pub plots: u8,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TenderRules {
    pub finder: Faction,
    pub rival: Faction,
    pub keepers_by_day: Day,
    pub keepers_area: Area,
    pub rival_day: Day,
    pub weighing_day: Day,
    pub impostors_from_day: Day,
}

impl TenderRules {
    fn validate(&self, month_days: Day) -> Result<(), HomeDataError> {
        if !(1..month_days).contains(&self.weighing_day) {
            return Err(HomeDataError::new(
                "tender.weighing_day",
                "must be positive and before clock.month_days",
            ));
        }
        for (field, day) in [
            ("tender.keepers_by_day", self.keepers_by_day),
            ("tender.rival_day", self.rival_day),
            ("tender.impostors_from_day", self.impostors_from_day),
        ] {
            if !(1..=self.weighing_day).contains(&day) {
                return Err(HomeDataError::new(
                    field,
                    "must fall between day 1 and tender.weighing_day inclusive",
                ));
            }
        }
        if self.finder == self.rival {
            return Err(HomeDataError::new(
                "tender.rival",
                "must differ from tender.finder",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WeighRules {
    pub match_seed: u64,
    pub ground: String,
    pub hands_lost_causes: Vec<String>,
    pub notes_taking_part: u16,
    pub notes_win: u16,
    pub close_ratio_x: i32,
    pub home_fields: Vec<(Faction, Field)>,
    pub hold_cap_aether: i32,
    pub halve_above_anchors: u16,
    pub dissent_free_surrender_s: u32,
}

/// The cause of a lost squad that the data calls `name`.
pub(crate) fn loss_cause(name: &str) -> Option<LossCause> {
    match name {
        "Combat" => Some(LossCause::Combat),
        "Flood" => Some(LossCause::Flood),
        "Fall" => Some(LossCause::Fall),
        "Swallow" => Some(LossCause::Swallow),
        "SpanLost" => Some(LossCause::SpanLost),
        _ => None,
    }
}

impl WeighRules {
    fn validate(&self, tender: &TenderRules) -> Result<(), HomeDataError> {
        if let Some(cause) = self
            .hands_lost_causes
            .iter()
            .find(|cause| loss_cause(cause).is_none())
        {
            return Err(HomeDataError::new(
                "weighing.hands_lost_causes",
                format!("unknown cause {cause:?}"),
            ));
        }
        if self.close_ratio_x < 1 {
            return Err(HomeDataError::new(
                "weighing.close_ratio_x",
                "must be positive",
            ));
        }
        if self.home_fields.len() != 2
            || ![tender.finder, tender.rival].into_iter().all(|faction| {
                self.home_fields
                    .iter()
                    .any(|&(listed, _)| listed == faction)
            })
        {
            return Err(HomeDataError::new(
                "weighing.home_fields",
                "expected one field for tender.finder and one for tender.rival",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FreeUseRules {
    pub button_aether: i32,
    pub later_gain_divisor: i32,
}

impl FreeUseRules {
    fn validate(&self) -> Result<(), HomeDataError> {
        if self.later_gain_divisor < 1 {
            return Err(HomeDataError::new(
                "free_use.later_gain_divisor",
                "must be positive",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarkRules {
    pub slice_marks: Vec<String>,
}

/// The Trust moves of the Say (V2 Research 2.10, 2.11).
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrustRules {
    pub area_favoured: i32,
    pub area_wary: i32,
    pub winner: i32,
    pub loser: i32,
    pub loser_with_rider: i32,
    pub set_down_both: i32,
    pub favours: Vec<(Faction, Area)>,
    pub wary: Vec<(Faction, Area)>,
    /// Paid at lamp-out to each faction that did not hold the use first (V2 L1975).
    pub kept_covenant: i32,
    pub open_trial: OpenTrialRules,
}

/// The Trust an open Trial earns at its topic's proof, and with whom.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenTrialRules {
    pub faction: Faction,
    pub trust: i32,
}

impl OpenTrialRules {
    fn validate(&self) -> Result<(), HomeDataError> {
        if self.trust < 0 {
            return Err(HomeDataError::new(
                "trust.open_trial.trust",
                "expected a nonnegative Trust",
            ));
        }
        Ok(())
    }
}

/// A finding that no Weighing takes is settled with no battle: a Quiet Say (V2 L402).
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuietSayRules {
    /// The dividend the Keepers pay at the reading (V2 L2055).
    pub aether: i32,
}

impl QuietSayRules {
    fn validate(&self) -> Result<(), HomeDataError> {
        if self.aether < 0 {
            return Err(HomeDataError::new(
                "quiet_say.aether",
                "expected a nonnegative dividend",
            ));
        }
        Ok(())
    }
}

/// The covenant lamp: its length, the Shorten rider's length and the dawn its rings start burning.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CovenantRules {
    pub length_days: u16,
    pub shorten_days: u16,
    pub segments: u16,
    pub burn_from_day: Day,
    /// `None` as shipped; `Some(Shorten)` is the T14 remedy (V2 L1612).
    pub default_rider: Option<Rider>,
}

impl CovenantRules {
    fn validate(&self) -> Result<(), HomeDataError> {
        if !(1..=self.length_days).contains(&self.shorten_days) {
            return Err(HomeDataError::new(
                "covenant.shorten_days",
                "expected positive days within covenant.length_days",
            ));
        }
        Ok(())
    }
}

/// The queued Echo of a Mark: on `day` it moves `measure` by `delta` (V2 L1548).
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EchoRules {
    pub mark: String,
    pub day: Day,
    pub measure: Measure,
    pub delta: i32,
}

impl EchoRules {
    fn validate(&self, marks: &MarkRules) -> Result<(), HomeDataError> {
        if !marks.slice_marks.contains(&self.mark) {
            return Err(HomeDataError::new(
                "echo.mark",
                "expected one of mark.slice_marks",
            ));
        }
        Ok(())
    }
}

/// The three Aims of the Month's summary: the end values to reach (V2 L1552).
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AimRules {
    pub hearth: i32,
    pub guard: i32,
    pub purse_aether: i32,
}

/// How many of the Table's window boxes Hearth lights at night: a fixed number in its Low and in
/// its High band, and a straight line between them (V2 L1377, L1415; H9).
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LitBoxRules {
    pub boxes: u8,
    pub low_lit: u8,
    pub high_lit: u8,
    /// The Low band's last Hearth.
    pub low_top_hearth: i32,
    /// The High band's first Hearth.
    pub high_from_hearth: i32,
}

impl LitBoxRules {
    fn validate(&self) -> Result<(), HomeDataError> {
        let error = |key: &str, message: &str| {
            Err(HomeDataError::new(&format!("lit_boxes.{key}"), message))
        };
        if self.boxes == 0 {
            return error("boxes", "expected at least one window box");
        }
        if self.high_lit > self.boxes {
            return error("high_lit", "must not exceed lit_boxes.boxes");
        }
        if self.low_lit > self.high_lit {
            return error("low_lit", "must not exceed lit_boxes.high_lit");
        }
        if self.high_from_hearth <= self.low_top_hearth {
            return error("high_from_hearth", "must exceed lit_boxes.low_top_hearth");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data_with(file: &str, old: &str, new: &str) -> Result<HomeData, HomeDataError> {
        let replace = |text: &str| {
            assert!(text.contains(old), "{file} must contain {old:?}");
            text.replacen(old, new, 1)
        };
        match file {
            "home.ron" => HomeData::parse(&replace(HOME_RON)),
            TREE_FILE => HomeData::load(HOME_RON, &replace(TREE_RON), PATTERNS_RON, EVENTS_RON),
            PATTERNS_FILE => HomeData::load(HOME_RON, TREE_RON, &replace(PATTERNS_RON), EVENTS_RON),
            EVENTS_FILE => HomeData::load(HOME_RON, TREE_RON, PATTERNS_RON, &replace(EVENTS_RON)),
            _ => panic!("unknown Home data file: {file}"),
        }
    }

    #[test]
    fn invalid_pattern_references_name_the_row() {
        for (old, new, field) in [
            ("PLA-2d\", kind", "unknown\", kind", "discovery"),
            ("Engineer", "unknown", "target"),
        ] {
            let err = data_with(PATTERNS_FILE, old, new).unwrap_err();
            assert_eq!(err.file, "pattern_book.ron");
            assert_eq!(err.field, format!("P-PLA-2d.{field}"));
        }
    }
    #[test]
    fn an_event_outside_the_month_is_refused_naming_file_and_field() {
        let err = data_with(EVENTS_FILE, "day: 19", "day: 50").unwrap_err();
        let text = err.to_string();
        assert!(
            text.starts_with("events.ron: proof-hall-failure.day:"),
            "{text}"
        );
    }
    #[test]
    fn an_event_on_the_echo_day_is_refused() {
        let err = data_with(EVENTS_FILE, "day: 19", "day: 35").unwrap_err();
        assert_eq!(err.file, "events.ron");
        assert!(err.field.ends_with(".day"), "{err}");
    }
    #[test]
    fn an_events_file_that_does_not_parse_names_the_file_and_the_position() {
        let err = data_with(EVENTS_FILE, "PayAether(30)", "PayGold(30)").unwrap_err();
        assert_eq!(
            (err.file.as_str(), err.field.as_str()),
            ("events.ron", "(parse)")
        );
        assert!(err.message.contains("35:"), "{err}");
    }
    #[test]
    fn builtin_data_holds_the_seven_rows_and_the_start_purse() {
        let d = HomeData::builtin().unwrap();
        assert_eq!(d.tree.len(), 7);
        assert_eq!(d.start.aether, 400); // V2 L1536
        assert_eq!(
            d.use_row("PLA-2c.People").unwrap().mark.as_deref(),
            Some("Open Almanac")
        );
        assert_eq!(d.entry("PLA-2c").unwrap().name, "Long Count");
    }
    #[test]
    fn the_board_fixed_numbers_are_v2s() {
        let d = HomeData::builtin().unwrap();
        assert_eq!(
            (
                d.board_fixed.lift_lp,
                d.board_fixed.load_lp,
                d.board_fixed.headroom_lp
            ),
            (144_000, 131_000, 200)
        );
    }
    #[test]
    fn the_clamp_is_v2s_zero_to_one_hundred() {
        let d = HomeData::builtin().unwrap();
        assert_eq!((d.clamp.min, d.clamp.max), (0, 100)); // V2 L495, L506
    }
    #[test]
    fn a_clamp_whose_min_exceeds_its_max_is_refused() {
        let text = HOME_RON.replace("clamp: (min: 0, max: 100)", "clamp: (min: 101, max: 100)");
        let e = HomeData::parse(&text).unwrap_err();
        assert_eq!(e.file, "home.ron");
        assert_eq!(e.field, "clamp.min");
    }
    #[test]
    fn a_start_accord_that_is_not_the_rules_accord_is_refused() {
        let text = HOME_RON.replace("accord: 50,", "accord: 51,");
        let e = HomeData::parse(&text).unwrap_err();
        assert_eq!(e.file, "home.ron");
        assert_eq!(e.field, "start.accord");
        assert!(e.message.contains("51") && e.message.contains("50"));
    }
    #[test]
    fn an_accord_lowest_beyond_the_tracked_trust_values_is_refused() {
        for bad in ["accord_lowest: 0,", "accord_lowest: 7,"] {
            let text = HOME_RON.replace("accord_lowest: 5,", bad);
            let e = HomeData::parse(&text).unwrap_err();
            assert_eq!(e.file, "home.ron");
            assert_eq!(e.field, "start.accord_lowest");
        }
    }
    /// Loads a scratch copy of `data/home` holding `home` and `tree` through `from_dir`.
    fn load_scratch(home: &str, tree: &str) -> Result<HomeData, HomeDataError> {
        let dir = std::env::temp_dir().join(format!(
            "af-tree-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir_all(dir.join("home")).unwrap();
        fs::write(dir.join("home/home.ron"), home).unwrap();
        fs::write(dir.join("home/pattern_book.ron"), PATTERNS_RON).unwrap();
        fs::write(dir.join("home/tree_pla.ron"), tree).unwrap();
        fs::write(dir.join("home/events.ron"), EVENTS_RON).unwrap();
        let result = HomeData::from_dir(&dir);
        fs::remove_dir_all(dir).unwrap();
        result
    }
    fn load_tree(text: &str) -> Result<HomeData, HomeDataError> {
        load_scratch(HOME_RON, text)
    }
    #[test]
    fn a_use_whose_discovery_differs_from_its_row_is_refused_naming_file_and_field() {
        let err = load_tree(&TREE_RON.replace(
            r#""PLA-2c.People", discovery: "PLA-2c""#,
            r#""PLA-2c.People", discovery: "PLA-2d""#,
        ))
        .unwrap_err();
        assert_eq!(err.file, "tree_pla.ron");
        assert_eq!(err.field, "PLA-2c.People.discovery");
    }
    #[test]
    fn a_use_id_that_is_not_discovery_dot_area_is_refused() {
        let err = load_tree(&TREE_RON.replace("PLA-2c.People", "PLA-2c.Peeple")).unwrap_err();
        assert_eq!(err.file, "tree_pla.ron");
        assert_eq!(err.field, "PLA-2c.Peeple.id");
    }
    #[test]
    fn the_data_hash_ignores_comments_and_follows_values() {
        let hash = HomeData::builtin().unwrap().hash();
        assert_eq!(
            load_tree(&TREE_RON.replace("// V2", "// citation"))
                .unwrap()
                .hash(),
            hash
        );
        assert_ne!(
            load_tree(&TREE_RON.replacen("aether: 200", "aether: 201", 1))
                .unwrap()
                .hash(),
            hash
        );
    }

    #[test]
    fn the_builtin_home_data_loads_with_the_spec_values() {
        let data = HomeData::builtin().unwrap();
        assert_eq!(
            data.clock,
            ClockRules {
                month_days: 45,
                fast_from_day: 16,
                fast_multiplier: 3,
                hash_every_ticks: 60
            }
        );
        assert_eq!(
            data.calendar,
            CalendarRules {
                year: 340,
                month: 1,
                days_per_month: 30
            }
        );
    }

    #[test]
    fn the_m12_blocks_load_with_the_spec_values() {
        let data = HomeData::builtin().unwrap();
        assert_eq!(
            data.tender,
            TenderRules {
                finder: Faction::Tidewardens,
                rival: Faction::Ironcrown,
                keepers_by_day: 11,
                keepers_area: Area::Planet,
                rival_day: 11,
                weighing_day: 15,
                impostors_from_day: 11,
            }
        );
        assert_eq!(
            (data.weighing.match_seed, data.weighing.ground.as_str()),
            (1, "Cinder Strait")
        );
        assert_eq!(
            data.weighing.hands_lost_causes,
            ["Flood", "Fall", "Swallow", "SpanLost"]
        );
        assert_eq!(
            (
                data.weighing.notes_taking_part,
                data.weighing.notes_win,
                data.weighing.close_ratio_x
            ),
            (2, 1, 2)
        );
        assert_eq!(
            data.weighing.home_fields,
            [
                (Faction::Tidewardens, Field::PLA),
                (Faction::Ironcrown, Field::ENG)
            ]
        );
        assert_eq!(data.mark.slice_marks, ["Open Almanac"]);
        assert_eq!(
            (
                data.free_use.button_aether,
                data.free_use.later_gain_divisor
            ),
            (100, 2)
        );
    }

    #[test]
    fn the_m13_rule_blocks_load_with_the_spec_values() {
        let d = HomeData::builtin().unwrap();
        assert_eq!(
            (
                d.trust.area_favoured,
                d.trust.area_wary,
                d.trust.winner,
                d.trust.loser,
                d.trust.loser_with_rider
            ),
            (2, -2, 1, -1, 0)
        );
        assert_eq!(d.trust.set_down_both, 1);
        assert_eq!(
            d.trust.favours,
            [
                (Faction::Tidewardens, Area::Planet),
                (Faction::Ironcrown, Area::War)
            ]
        );
        assert_eq!(
            d.trust.wary,
            [
                (Faction::Tidewardens, Area::Horizon),
                (Faction::Ironcrown, Area::Horizon)
            ]
        );
        assert_eq!(
            (
                d.covenant.length_days,
                d.covenant.shorten_days,
                d.covenant.segments,
                d.covenant.burn_from_day
            ),
            (30, 15, 30, 17)
        );
        assert_eq!(d.covenant.default_rider, None);
        assert_eq!(
            (
                d.echo.mark.as_str(),
                d.echo.day,
                d.echo.measure,
                d.echo.delta
            ),
            ("Open Almanac", 35, Measure::Hearth, 1)
        );
        assert_eq!(
            (
                d.weighing.hold_cap_aether,
                d.weighing.halve_above_anchors,
                d.weighing.dissent_free_surrender_s
            ),
            (300, 4, 480)
        );
    }

    #[test]
    fn home_data_holds_the_aims_and_the_kept_covenant_trust() {
        let d = HomeData::builtin().unwrap();
        assert_eq!(d.trust.kept_covenant, 1); // V2 L1975, owner call F2
        assert_eq!(
            (d.trust.open_trial.faction, d.trust.open_trial.trust),
            (Faction::Ironcrown, 1)
        ); // owner 30/12/2026
        assert_eq!(
            (d.aims.hearth, d.aims.guard, d.aims.purse_aether),
            (58, 60, 800)
        ); // V2 L1552; the purse aim is the owner's of 24/12/2026
    }

    #[test]
    fn home_data_holds_both_research_topics_and_the_quiet_dividend() {
        let d = HomeData::builtin().unwrap();
        let topics = d.jobs.research.topics.iter().map(|topic| {
            let discovery = topic.discovery.as_str();
            (discovery, topic.rival_names, topic.rival_if_named)
        });
        assert_eq!(
            topics.collect::<Vec<_>>(),
            [
                ("PLA-2c", Area::People, Area::Science),
                ("PLA-2d", Area::War, Area::Science),
            ]
        );
        assert_eq!(
            (d.jobs.research.bench, d.jobs.research.trial_bench_day),
            (0, 5)
        );
        assert_eq!(d.quiet_say.aether, 100); // V2 L402, L2055
    }

    #[test]
    fn broken_research_rules_name_the_field() {
        const SALT_ROW: &str = "(discovery: \"PLA-2d\", rival_names: War, rival_if_named: Science)";
        let salt = |row: &str| (SALT_ROW, row.to_owned());
        for ((old, new), field) in [
            (
                salt("(discovery: \"PLA-2d\", rival_names: People, rival_if_named: Science)"),
                "jobs.research.topics.PLA-2d.rival_names",
            ),
            (
                salt("(discovery: \"PLA-2d\", rival_names: War, rival_if_named: Horizon)"),
                "jobs.research.topics.PLA-2d.rival_if_named",
            ),
            (
                salt("(discovery: \"PLA-2d\", rival_names: War, rival_if_named: War)"),
                "jobs.research.topics.PLA-2d.rival_if_named",
            ),
            (
                salt("(discovery: \"PLA-2c\", rival_names: People, rival_if_named: Science)"),
                "jobs.research.topics",
            ),
            (
                salt("(discovery: \"PLA-1a\", rival_names: War, rival_if_named: Science)"),
                "jobs.research.topics.PLA-1a.discovery",
            ),
            (
                (
                    "trial_bench_day: 5,  //",
                    "trial_bench_day: 11,  //".to_owned(),
                ),
                "jobs.research.trial_bench_day",
            ),
            // Shorter than the Trial's bench-day, and longer than the research itself.
            (
                ("tables_bench_days: 8", "tables_bench_days: 4".to_owned()),
                "jobs.research.tables_bench_days",
            ),
            (
                ("tables_bench_days: 8", "tables_bench_days: 11".to_owned()),
                "jobs.research.tables_bench_days",
            ),
            (
                ("weighing_day: 15", "weighing_day: 21".to_owned()),
                "jobs.research.topics",
            ),
            (
                ("keepers_area: Planet", "keepers_area: People".to_owned()),
                "tender.keepers_area",
            ),
        ] {
            let err = data_with("home.ron", old, &new).unwrap_err();
            assert_eq!((err.file.as_str(), err.field.as_str()), ("home.ron", field));
        }
    }

    #[test]
    fn a_month_with_no_topic_is_refused() {
        let mut data = HomeData::builtin().unwrap();
        data.jobs.research.topics.clear();
        let error = data.validate_research().unwrap_err();
        assert_eq!(error.field, "jobs.research.topics");
    }

    #[test]
    fn the_question_block_loads_with_the_spec_values() {
        let question = HomeData::builtin().unwrap().jobs.question;
        assert_eq!(
            question,
            QuestionRules {
                aether: 200,
                bench_days: 10,
                tables_bench_days: 8,
                trial_bench_day: 5,
                tables_trial_bench_day: 4,
                from_day: 16,
                offers: 1,
                field: Field::PLA,
                tier: 2,
                tags: ["weather", "climate", "giant-planets"]
                    .map(str::to_owned)
                    .to_vec(),
                draw_weights: DrawWeights {
                    primary: 8,
                    second: 4,
                    other: 1,
                },
            }
        ); // V3 L6054 to L6056
    }

    #[test]
    fn a_trial_day_past_the_job_length_names_the_file_and_field() {
        let home = HOME_RON.replace("tables_trial_bench_day: 4", "tables_trial_bench_day: 9");
        let error = load_scratch(&home, TREE_RON).unwrap_err();
        assert_eq!(error.file, "home.ron");
        assert_eq!(error.field, "jobs.question.tables_trial_bench_day");
    }

    /// The field the builtin question rules are refused for once `break_rule` has changed them.
    fn refused_question_field(break_rule: impl FnOnce(&mut HomeData)) -> String {
        let mut data = HomeData::builtin().unwrap();
        break_rule(&mut data);
        let error = data.validate_jobs().unwrap_err();
        assert_eq!(error.file, "home.ron");
        error.field
    }

    #[test]
    fn broken_question_rules_name_the_field() {
        assert_eq!(
            refused_question_field(|d| d.jobs.question.aether = -1),
            "jobs.question.aether"
        );
        assert_eq!(
            refused_question_field(|d| d.jobs.question.tables_bench_days = 11),
            "jobs.question.tables_bench_days"
        );
        for outside in [0, 11] {
            assert_eq!(
                refused_question_field(|d| d.jobs.question.trial_bench_day = outside),
                "jobs.question.trial_bench_day"
            );
        }
        assert_eq!(
            refused_question_field(|d| d.jobs.question.tags.clear()),
            "jobs.question.tags"
        );
        assert_eq!(
            refused_question_field(|d| d.jobs.question.tags[1] = "weather".into()),
            "jobs.question.tags"
        );
    }

    #[test]
    fn a_trust_block_without_area_favoured_names_the_file_and_the_key() {
        let home = HOME_RON.replacen("area_favoured: 2,", "", 1);
        assert_ne!(home, HOME_RON, "home.ron must hold area_favoured: 2,");
        let error = load_scratch(&home, TREE_RON).unwrap_err().to_string();
        assert!(
            error.contains("home.ron") && error.contains("area_favoured"),
            "{error}"
        );
    }

    #[test]
    fn broken_covenant_and_echo_blocks_name_the_field() {
        for (old, new, field) in [
            (
                "shorten_days: 15",
                "shorten_days: 31",
                "covenant.shorten_days",
            ),
            (
                "shorten_days: 15",
                "shorten_days: 0",
                "covenant.shorten_days",
            ),
            (
                "mark: \"Open Almanac\", day: 35",
                "mark: \"Closed Almanac\", day: 35",
                "echo.mark",
            ),
        ] {
            let err = data_with("home.ron", old, new).unwrap_err();
            assert_eq!(err.file, "home.ron");
            assert_eq!(err.field, field);
        }
    }

    #[test]
    fn the_lit_boxes_block_loads_with_the_spec_values() {
        assert_eq!(
            HomeData::builtin().unwrap().lit_boxes,
            LitBoxRules {
                boxes: 40,
                low_lit: 13,
                high_lit: 37,
                low_top_hearth: 33,
                high_from_hearth: 67,
            }
        ); // V2 L1377, L1415, L1519; H9
    }

    #[test]
    fn broken_lit_box_rules_name_the_field() {
        for (old, new, field) in [
            ("boxes: 40", "boxes: 0", "lit_boxes.boxes"),
            ("boxes: 40", "boxes: 36", "lit_boxes.high_lit"),
            ("low_lit: 13", "low_lit: 38", "lit_boxes.low_lit"),
            (
                "high_from_hearth: 67",
                "high_from_hearth: 33",
                "lit_boxes.high_from_hearth",
            ),
        ] {
            let err = data_with("home.ron", old, new).unwrap_err();
            assert_eq!(err.file, "home.ron");
            assert_eq!(err.field, field);
        }
    }

    #[test]
    fn a_lit_boxes_block_without_low_lit_names_the_file_and_the_key() {
        let error = data_with("home.ron", "low_lit: 13,", "")
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("home.ron") && error.contains("low_lit"),
            "{error}"
        );
    }

    #[test]
    fn an_unknown_hands_lost_cause_is_refused_naming_the_field() {
        let err = data_with("home.ron", "\"SpanLost\"", "\"Drowned\"").unwrap_err();
        assert_eq!(err.file, "home.ron");
        assert_eq!(err.field, "weighing.hands_lost_causes");
    }

    #[test]
    fn a_weighing_day_after_the_month_is_refused_naming_the_field() {
        let err = data_with("home.ron", "weighing_day: 15", "weighing_day: 46").unwrap_err();
        assert_eq!(err.file, "home.ron");
        assert_eq!(err.field, "tender.weighing_day");
    }

    #[test]
    fn a_home_field_missing_for_the_rival_is_refused_naming_the_field() {
        let err = data_with("home.ron", ", (Ironcrown, ENG)", "").unwrap_err();
        assert_eq!(err.file, "home.ron");
        assert_eq!(err.field, "weighing.home_fields");
    }

    #[test]
    fn the_calendar_has_30_day_months() {
        let data = HomeData::builtin().unwrap();
        for (slice, month, day) in [(1, 1, 1), (30, 1, 30), (31, 2, 1), (45, 2, 15), (46, 2, 16)] {
            assert_eq!(
                data.date_of(NonZeroU16::MIN, slice),
                CalendarDate {
                    year: 340,
                    month,
                    day
                }
            );
        }
    }
    #[test]
    fn the_date_runs_on_from_month_to_month_and_the_year_turns_over() {
        let data = HomeData::builtin().unwrap();
        for (month_of_play, day_of_play, (year, month, day)) in [
            (2, 1, (340, 2, 16)),
            (2, 45, (340, 3, 30)),
            (3, 1, (340, 4, 1)),
            (8, 45, (340, 12, 30)),
            (9, 1, (341, 1, 1)),
            (17, 1, (342, 1, 1)),
        ] {
            let month_of_play = NonZeroU16::new(month_of_play).unwrap();
            assert_eq!(
                data.date_of(month_of_play, day_of_play),
                CalendarDate { year, month, day }
            );
        }
    }
    #[test]
    fn a_broken_home_file_names_the_file_and_the_field() {
        for (old, new, field) in [
            ("month_days: 45", "month_days: 0", "clock.month_days"),
            ("month_days: 45", "month_days: 65535", "clock.month_days"),
            (
                "fast_from_day: 16",
                "fast_from_day: 47",
                "clock.fast_from_day",
            ),
            (
                "fast_multiplier: 3",
                "fast_multiplier: 0",
                "clock.fast_multiplier",
            ),
            (
                "hash_every_ticks: 60",
                "hash_every_ticks: 0",
                "clock.hash_every_ticks",
            ),
            ("month: 1", "month: 13", "calendar.month"),
            (
                "days_per_month: 30",
                "days_per_month: 0",
                "calendar.days_per_month",
            ),
        ] {
            let text = HOME_RON.replace(old, new);
            let error = HomeData::parse(&text).unwrap_err();
            assert_eq!(error.file, "home.ron");
            assert_eq!(error.field, field);
        }
        for (text, detail) in [
            (HOME_RON.replace("clock: (", "clock: (speed: 2,"), "speed"),
            ("(clock: (".to_owned(), "1:"),
        ] {
            let err = HomeData::parse(&text).unwrap_err();
            assert_eq!(err.field, "(parse)");
            assert!(err.to_string().contains("home.ron"));
            assert!(err.message.contains(detail), "{err}");
        }
    }
    #[test]
    fn from_dir_reads_home_ron_under_home() {
        assert_eq!(load_tree(TREE_RON).unwrap(), HomeData::builtin().unwrap());
    }
    #[test]
    fn the_data_hash_follows_the_values_not_the_text() {
        let hash = HomeData::builtin().unwrap().hash();
        let spaced = HOME_RON.replace("//", " // note ").replace('\n', "\r\n");
        assert_eq!(HomeData::parse(&spaced).unwrap().hash(), hash);
        assert_ne!(
            HomeData::parse(&HOME_RON.replace("fast_from_day: 16", "fast_from_day: 17"))
                .unwrap()
                .hash(),
            hash
        );
    }
}
