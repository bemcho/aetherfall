//! One read model for the HUD (M11 Task 7): every word and number the Home panels draw, read from
//! the sim, the text and the layout. Std only and integer only; the panels draw this and read
//! nothing else.

use super::{
    covenant_scene::board_lines,
    hud_format::{
        benches_line, headroom_line, income_line, purse_aether, signed, thousands, whole_aether,
    },
    layout::{Place, TableLayout},
    pick::HomeSelection,
    text::{
        HomeText, area_name, away_line, bench_title, board_proved_line, cause_line, days_left,
        due_line, faction_card_lines, faction_name, holders_line, measure_name, nets_detail,
        no_cause_line, peg_label, question_detail, research_detail, use_object_name,
    },
    views::shelf_line,
};
use af_cards::{
    tree::TreeEntry,
    use_row::{Area, Measure},
};
use af_home::{
    command::{HomeEvent, Prompt},
    data::{HomeData, ShelfRules},
    docket::{CovenantView, PegMark, projected_end},
    ids::{BenchId, PlotId, ProjectId},
    ledger::{Bench, DiscoveryState, HomeState, Job, Ledger, Project, TrialManner},
    measures::cause_of,
    sim::HomeSim,
    time::Day,
    trial::manner_of,
};
use af_sim::{
    fixed::{Aether60, PerMille},
    ids::Faction,
};
use std::cmp::Ordering;

/// The Table is the Tidewardens': the faction a Bench works for and the holder marked "(you)".
const PLAYER_FACTION: Faction = Faction::Tidewardens;
/// The two factions whose cards the Weigh House board shows.
pub(super) const CARD_FACTIONS: [Faction; 2] = [Faction::Tidewardens, Faction::Ironcrown];
const WHOLE_PM: PerMille = 1_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HudModel {
    pub purse: PurseView,
    pub board: [MeasureRow; 3],
    pub docket: Vec<PegRow>,
    pub stack: Option<StackRow>,
    pub lamp: LampView,
    pub selection: Option<SelectionView>,
    /// The lines under the board's three measures, from the set Marks (M13 Task 12).
    pub board_lines: Vec<String>,
    /// The line below them once the question is proved (M16 Task 12).
    pub proved: Option<ProvedLine>,
}

/// The board's line for the question's proved card; a click on it opens the Library on `card`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProvedLine {
    pub card: String,
    pub words: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PurseView {
    pub aether: String,
    pub income: String,
    pub headroom: String,
    pub benches: String,
}

/// Which way a measure last moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrow {
    Up,
    Down,
    Level,
}

/// One row of the board. `value` carries the arrow's ASCII mark: "56 ^".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeasureRow {
    pub measure: Measure,
    pub name: String,
    pub value: String,
    pub arrow: Arrow,
    pub cause: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PegKind {
    Past,
    Today,
    Key,
    Covenant,
    Plain,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PegRow {
    pub day: Day,
    pub label: String,
    pub kind: PegKind,
}

/// The covenant stack's row. `you` and `rider` are empty when they have nothing to say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StackRow {
    pub area: Area,
    pub area_name: String,
    pub name: String,
    pub days: String,
    pub lit_pm: PerMille,
    pub holders: String,
    pub you: String,
    pub rider: String,
    pub flashing: bool,
    pub lamp_place: Place,
    pub use_place: Place,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LampView {
    pub lit: u16,
    pub segments: u16,
    pub plate: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(
    clippy::large_enum_variant,
    reason = "the Weigh House board is built only while it is selected and read once a frame"
)]
pub enum SelectionView {
    Bench(BenchView),
    WeighHouse(WeighHouseBoard),
    Place { title: String, lines: Vec<String> },
}

/// What the selection panel says of a Bench. An idle Bench has only its title, faction and "Idle".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenchView {
    pub bench: BenchId,
    pub title: String,
    pub faction: String,
    pub job: String,
    pub detail: String,
    pub days: String,
    pub done_pm: PerMille,
    pub due: String,
    pub can_stop: bool,
}

/// A faction's card: field, method, blind spot, favours, wary of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FactionCard {
    pub name: String,
    pub lines: [String; 5],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeighHouseBoard {
    pub fixed: [String; 3],
    pub measures: [MeasureRow; 3],
    pub lines: Vec<String>,
    pub factions: [FactionCard; 2],
    pub discoveries: Vec<String>,
}

pub fn hud_model(
    sim: &HomeSim,
    text: &HomeText,
    layout: &TableLayout,
    selection: &HomeSelection,
) -> HudModel {
    let data = sim.data();
    let headroom_lp = data.board_fixed.headroom_lp;
    let covenant = sim.covenant_view();
    HudModel {
        purse: purse_view(sim.ledger(), data, headroom_lp, sim.income_per_day()),
        board: board_rows(sim, text),
        docket: peg_rows(sim, text),
        stack: covenant
            .as_ref()
            .map(|view| stack_row_of(view, data, text, layout)),
        lamp: lamp_view(covenant.as_ref(), data, text, layout),
        selection: selection_view(sim, text, selection),
        board_lines: board_lines(sim.ledger(), text),
        proved: proved_line(sim, text),
    }
}

/// The id of the card the question proved, from its project's last dusk on.
pub fn proved_card(ledger: &Ledger) -> Option<&str> {
    ledger
        .question
        .as_ref()
        .filter(|question| question.proved)?
        .pick
        .as_deref()
}

fn proved_line(sim: &HomeSim, text: &HomeText) -> Option<ProvedLine> {
    proved_card(sim.ledger()).map(|card| ProvedLine {
        card: card.to_owned(),
        words: board_proved_line(card, sim.pack(), text),
    })
}

pub fn busy_benches(ledger: &Ledger) -> usize {
    ledger
        .benches
        .iter()
        .filter(|bench| bench.project.is_some() || bench.away.is_some())
        .count()
}

pub fn purse_view(
    ledger: &Ledger,
    data: &HomeData,
    headroom_lp: i32,
    income_per_day: Aether60,
) -> PurseView {
    // Pausing research frees the bench while the discovery stays Running.
    let holding_lp = data
        .jobs
        .research
        .topics
        .iter()
        .find(|topic| ledger.discoveries.get(&topic.discovery) == Some(&DiscoveryState::Running))
        .and_then(|topic| data.entry(&topic.discovery))
        .and_then(|entry| entry.cost)
        .map(|cost| cost.headroom_lp);

    PurseView {
        aether: purse_aether(ledger.aether),
        income: income_line(income_per_day),
        headroom: headroom_line(headroom_lp, holding_lp),
        benches: benches_line(busy_benches(ledger), ledger.benches.len()),
    }
}

impl Arrow {
    fn of_change(delta: i32) -> Self {
        match delta.cmp(&0) {
            Ordering::Greater => Self::Up,
            Ordering::Less => Self::Down,
            Ordering::Equal => Self::Level,
        }
    }

    fn mark(self) -> char {
        match self {
            Self::Up => '^',
            Self::Down => 'v',
            Self::Level => '=',
        }
    }
}

fn board_rows(sim: &HomeSim, text: &HomeText) -> [MeasureRow; 3] {
    let measures = &sim.ledger().measures;
    [
        (Measure::Hearth, measures.hearth),
        (Measure::Guard, measures.guard),
        (Measure::Accord, measures.accord),
    ]
    .map(|(measure, value)| measure_row(measure, value, sim, text))
}

fn measure_row(measure: Measure, value: i32, sim: &HomeSim, text: &HomeText) -> MeasureRow {
    let last_change = cause_of(sim.ledger(), measure);
    let arrow = last_change.map_or(Arrow::Level, |line| Arrow::of_change(line.delta));
    let cause = match last_change {
        Some(line) => cause_line(line, text, sim.data()),
        None => no_cause_line(text),
    };
    MeasureRow {
        measure,
        name: measure_name(measure, text).to_owned(),
        value: format!("{value} {}", arrow.mark()),
        arrow,
        cause,
    }
}

fn peg_rows(sim: &HomeSim, text: &HomeText) -> Vec<PegRow> {
    sim.docket()
        .into_iter()
        .map(|day| PegRow {
            day: day.day,
            label: peg_label(&day.marks, text, sim.data()),
            kind: peg_kind(&day.marks),
        })
        .collect()
}

/// Today first, then a past day, then a covenant day, then any other mark.
fn peg_kind(marks: &[PegMark]) -> PegKind {
    if marks.contains(&PegMark::Today) {
        PegKind::Today
    } else if marks.contains(&PegMark::Past) {
        PegKind::Past
    } else if marks.contains(&PegMark::Covenant) {
        PegKind::Covenant
    } else if marks.is_empty() {
        PegKind::Plain
    } else {
        PegKind::Key
    }
}

/// The row for a covenant. No M11 state holds one, so this is tested directly.
pub(super) fn stack_row_of(
    view: &CovenantView,
    data: &HomeData,
    text: &HomeText,
    layout: &TableLayout,
) -> StackRow {
    let player = view.player_holds.then_some(PLAYER_FACTION);
    StackRow {
        area: view.area,
        area_name: area_name(view.area, text).to_owned(),
        name: covenant_name(view, data),
        days: days_left(view.rings_left, text),
        lit_pm: per_mille(view.rings_left, view.segments),
        holders: holders_line(&view.first_holders, player, text),
        you: you_words(view, text),
        rider: rider_words(view, text),
        flashing: view.rings_left <= layout.hud.stack_flash_days,
        lamp_place: Place::CovenantLamp,
        use_place: layout.use_place(&view.use_id),
    }
}

/// "Yours" when the player is a first holder, else empty (the slice always holds, R67).
fn you_words(view: &CovenantView, text: &HomeText) -> String {
    if view.player_holds {
        text.line("stack.you").to_owned()
    } else {
        String::new()
    }
}

fn rider_words(view: &CovenantView, text: &HomeText) -> String {
    if view.shorten {
        text.line("stack.shorten").to_owned()
    } else {
        String::new()
    }
}

/// "Long Count: Season Board": the discovery and the use it opened.
fn covenant_name(view: &CovenantView, data: &HomeData) -> String {
    let discovery = &tree_entry(data, &view.discovery).name;
    format!("{discovery}: {}", use_object_name(&view.use_id, data))
}

/// `part` of `whole` in thousandths, truncated; an empty whole has none of it.
fn per_mille(part: u16, whole: u16) -> PerMille {
    (i32::from(part) * WHOLE_PM)
        .checked_div(i32::from(whole))
        .unwrap_or_default()
}

/// With no covenant the lamp is unlit and reads the lamp's own name.
fn lamp_view(
    covenant: Option<&CovenantView>,
    data: &HomeData,
    text: &HomeText,
    layout: &TableLayout,
) -> LampView {
    match covenant {
        Some(view) => LampView {
            lit: view.rings_left,
            segments: view.segments,
            plate: lamp_plate(view, data, text),
        },
        None => LampView {
            lit: 0,
            segments: layout.lamp.segments,
            plate: text.line("places.covenant_lamp").to_owned(),
        },
    }
}

/// The plate under a lit lamp (V2 L1925), three lines: "PLA-2c Long Count, Science: Season
/// Tables", "Say: Ironcrown" and "First holders: Ironcrown, Tidewardens". The first holders' seals
/// are their names in words, never a colour alone (HA section 8).
fn lamp_plate(view: &CovenantView, data: &HomeData, text: &HomeText) -> String {
    let named = text
        .line("lamp_plate.discovery")
        .replace("{id}", &view.discovery)
        .replace("{discovery}", &tree_entry(data, &view.discovery).name)
        .replace("{area}", area_name(view.area, text))
        .replace("{use}", use_object_name(&view.use_id, data));
    let say = text
        .line("lamp_plate.say")
        .replace("{faction}", faction_name(view.say_holder, text));
    let holders = text
        .line("lamp_plate.holders")
        .replace("{factions}", &holders_line(&view.first_holders, None, text));
    [named, say, holders].join("\n")
}

/// A place decides the panel when one is selected; else the first Bench of a box selection.
fn selection_view(
    sim: &HomeSim,
    text: &HomeText,
    selection: &HomeSelection,
) -> Option<SelectionView> {
    match (selection.place, selection.benches.first()) {
        (Some(Place::BenchHall(bench)), _) => bench_selection(sim, text, bench),
        (Some(Place::WeighHouse), _) => Some(weigh_house_selection(sim, text)),
        (Some(place), _) => Some(place_selection(sim, text, place)),
        (None, Some(&bench)) => bench_selection(sim, text, bench),
        (None, None) => None,
    }
}

fn bench_selection(sim: &HomeSim, text: &HomeText, bench: BenchId) -> Option<SelectionView> {
    bench_view(sim, text, bench).map(SelectionView::Bench)
}

fn bench_view(sim: &HomeSim, text: &HomeText, id: BenchId) -> Option<BenchView> {
    let data = sim.data();
    let bench = sim.ledger().benches.iter().find(|bench| bench.id == id)?;
    let project = shown_project(sim.ledger(), data, bench);
    Some(BenchView {
        bench: id,
        title: bench_title(id, text),
        faction: faction_name(PLAYER_FACTION, text).to_owned(),
        job: project.map_or_else(
            || text.line("bench_view.idle").to_owned(),
            |project| job_name(&project.job, data, text),
        ),
        detail: project.map_or_else(String::new, |project| {
            job_detail(project, sim.ledger(), data, text)
        }),
        days: project.map_or_else(String::new, days_line),
        done_pm: project.map_or(0, |project| per_mille(project.done, project.needed)),
        due: due_words(sim, text, bench, project),
        can_stop: bench.project.is_some() && bench.away.is_none(),
    })
}

/// The project a Bench shows: the one at work on it, else, on the research Bench, the Research
/// that was paused there.
fn shown_project<'a>(ledger: &'a Ledger, data: &HomeData, bench: &Bench) -> Option<&'a Project> {
    if let Some(id) = bench.project {
        return ledger.projects.get(&id);
    }
    let research_bench = BenchId(data.jobs.research.bench);
    if bench.id != research_bench {
        return None;
    }
    ledger
        .projects
        .values()
        .find(|project| project.bench.is_none() && matches!(project.job, Job::Research { .. }))
}

/// A job's name: "Long Count", "Mending nets".
pub(super) fn job_name(job: &Job, data: &HomeData, text: &HomeText) -> String {
    match job {
        Job::Research { discovery } => tree_entry(data, discovery).name.clone(),
        Job::MendingNets => text.line("jobs.mending_nets").to_owned(),
        Job::ReadyUse { .. } => text.line("jobs.ready_use").to_owned(),
        Job::AskQuestion => text.line("jobs.ask_question").to_owned(),
    }
}

/// What a job costs, pays or readies; the question's tag is the ledger's, not its project's.
fn job_detail(project: &Project, ledger: &Ledger, data: &HomeData, text: &HomeText) -> String {
    match &project.job {
        Job::Research { discovery } => {
            let entry = tree_entry(data, discovery);
            research_detail(entry, whole_aether(project.aether_paid), text)
        }
        Job::MendingNets => nets_detail(text, data),
        Job::ReadyUse { use_id } => use_object_name(use_id, data).to_owned(),
        Job::AskQuestion => ledger
            .question
            .as_ref()
            .map_or_else(String::new, |question| {
                question_detail(&question.tag, whole_aether(project.aether_paid), text)
            }),
    }
}

fn days_line(project: &Project) -> String {
    format!("{} / {}", project.done, project.needed)
}

/// An away Bench says where it is and until when; else a paused project says so; else the day the
/// project ends.
fn due_words(sim: &HomeSim, text: &HomeText, bench: &Bench, project: Option<&Project>) -> String {
    match (&bench.away, project) {
        (Some(away), _) => away_line(away, text),
        (None, Some(project)) => project_due(sim, text, project),
        (None, None) => String::new(),
    }
}

fn project_due(sim: &HomeSim, text: &HomeText, project: &Project) -> String {
    if project.bench.is_none() {
        return text.line("bench_view.paused").to_owned();
    }
    projected_end(&docket_state(sim), sim.data(), project.id)
        .map(|day| due_line(&project.job, day, text))
        .unwrap_or_default()
}

/// The state `docket` reads, which `HomeSim` does not hand out: the ledger is cloned.
fn docket_state(sim: &HomeSim) -> HomeState {
    HomeState {
        tick: sim.tick(),
        ledger: sim.ledger().clone(),
    }
}

fn weigh_house_selection(sim: &HomeSim, text: &HomeText) -> SelectionView {
    let fixed = &sim.data().board_fixed;
    SelectionView::WeighHouse(WeighHouseBoard {
        fixed: [
            lp_line("board.lift", fixed.lift_lp, text),
            lp_line("board.load", fixed.load_lp, text),
            headroom_line(fixed.headroom_lp, None),
        ],
        measures: board_rows(sim, text),
        lines: board_lines(sim.ledger(), text),
        factions: CARD_FACTIONS.map(|faction| faction_card(faction, text)),
        discoveries: owned_list("starting_discoveries", text),
    })
}

/// A fixed board number with its thousands grouped: "Lift 144,000".
fn lp_line(key: &str, lp: i32, text: &HomeText) -> String {
    text.line(key).replace("{lp}", &thousands(i64::from(lp)))
}

fn faction_card(faction: Faction, text: &HomeText) -> FactionCard {
    FactionCard {
        name: faction_name(faction, text).to_owned(),
        lines: faction_card_lines(faction, text),
    }
}

/// The Tally Wall bears the Nine Falls, a Plot says what stands on it; every other place has one
/// line.
fn place_selection(sim: &HomeSim, text: &HomeText, place: Place) -> SelectionView {
    let lines = match place {
        Place::TallyWall => owned_list("nine_falls", text),
        Place::Plot(plot) => plot_lines(sim, text, plot),
        _ => vec![fixed_place_line(place, text)],
    };
    SelectionView::Place {
        title: text.line(&format!("places.{}", place.key())).to_owned(),
        lines,
    }
}

fn fixed_place_line(place: Place, text: &HomeText) -> String {
    text.line(&format!("place_lines.{}", place.key()))
        .to_owned()
}

fn plot_lines(sim: &HomeSim, text: &HomeText, plot: PlotId) -> Vec<String> {
    let rules = &sim.data().shelf;
    match sim.ledger().shelves.iter().find(|shelf| shelf.plot == plot) {
        None => vec![fixed_place_line(Place::Plot(plot), text)],
        Some(shelf) if shelf.built => {
            vec![shelf_line(shelf, rules, text), shelf_gift_line(rules, text)]
        }
        Some(shelf) => vec![shelf_line(shelf, rules, text)],
    }
}

fn shelf_gift_line(rules: &ShelfRules, text: &HomeText) -> String {
    text.line("shelf.gives")
        .replace("{hearth}", &signed(rules.hearth.into()))
}

fn owned_list(prefix: &str, text: &HomeText) -> Vec<String> {
    text.list(prefix).into_iter().map(str::to_owned).collect()
}

fn tree_entry<'a>(data: &'a HomeData, discovery: &str) -> &'a TreeEntry {
    data.entry(discovery)
        .unwrap_or_else(|| panic!("tree: {discovery}: no such discovery"))
}

/// How many alerts the bar keeps: a new one drops the oldest beyond this (look value).
pub const MAX_ALERTS: usize = 5;

/// What raised an alert. The log line names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlertKind {
    Prompt,
    ProjectDone,
    BenchFree,
    ShelfBuilt,
    Echo,
    OpenTrial,
}

impl AlertKind {
    /// The name the alert's log line gives it: `Home alert shelf_built: ...`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Prompt => "prompt",
            Self::ProjectDone => "project_done",
            Self::BenchFree => "bench_free",
            Self::ShelfBuilt => "shelf_built",
            Self::Echo => "echo",
            Self::OpenTrial => "open_trial",
        }
    }
}

/// One line of the alerts bar. `place` is where a Tab or a click flies; an alert with no place is
/// listed without flying anywhere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alert {
    pub kind: AlertKind,
    pub text: String,
    pub place: Option<Place>,
    pub day: Day,
}

/// "+2 more": the alerts that a line or the bar does not show.
pub(super) fn more_words(left_out: usize) -> String {
    format!("+{left_out} more")
}

/// The alerts the bar lists, newest first, and where Tab resumes.
#[derive(Default)]
pub struct Alerts {
    list: Vec<Alert>,
    cursor: usize,
}

impl Alerts {
    /// Show `alert` newest first; beyond `MAX_ALERTS` the oldest falls off.
    pub fn push(&mut self, alert: Alert) {
        self.list.insert(0, alert);
        self.list.truncate(MAX_ALERTS);
        self.cursor = 0;
    }

    pub(super) fn notification(&self) -> Option<String> {
        let current = self.list.get(self.cursor.saturating_sub(1))?;
        Some(if self.list.len() == 1 {
            current.text.clone()
        } else {
            format!("{}  {}", current.text, more_words(self.list.len() - 1))
        })
    }

    /// The alert Tab shows next, wrapping back to the newest after the oldest.
    pub fn next(&mut self) -> Option<&Alert> {
        let shown = self.list.len();
        if shown == 0 {
            return None;
        }
        let index = self.cursor % shown;
        self.cursor = index + 1;
        self.list.get(index)
    }

    /// Remove the alert a click landed on.
    pub fn take(&mut self, index: usize) -> Option<Alert> {
        if index >= self.list.len() {
            return None;
        }
        self.cursor = 0;
        Some(self.list.remove(index))
    }

    /// Remove every alert that `is_over`.
    pub(super) fn take_all(&mut self, is_over: impl Fn(&Alert) -> bool) {
        self.cursor = 0;
        self.list.retain(|alert| !is_over(alert));
    }

    /// Every alert on the bar, newest first; an empty bar is no alerts at all.
    pub fn list(&self) -> &[Alert] {
        &self.list
    }
}

/// The alert an event raises, or `None` for an event that raises none. `step` holds every event of
/// the same home step, in order: a finished job takes its Bench from the credit that came first.
pub fn alert_for(
    event: &HomeEvent,
    step: &[HomeEvent],
    day: Day,
    ledger: &Ledger,
    data: &HomeData,
    text: &HomeText,
    layout: &TableLayout,
) -> Option<Alert> {
    match event {
        HomeEvent::PromptOpened(prompt) => prompt_alert(prompt, day, ledger, text, layout),
        HomeEvent::ProjectDone { project, job } => Some(Alert {
            kind: AlertKind::ProjectDone,
            text: text
                .line("alerts.project_done")
                .replace("{job}", &job_name(job, data, text))
                .replace("{d}", &day.to_string()),
            place: completed_bench(step, *project).map(Place::BenchHall),
            day,
        }),
        HomeEvent::BenchFree { bench } => Some(Alert {
            kind: AlertKind::BenchFree,
            text: text
                .line("alerts.bench_free")
                .replace("{n}", &(u16::from(bench.0) + 1).to_string())
                .replace("{d}", &day.to_string()),
            place: Some(Place::BenchHall(*bench)),
            day,
        }),
        HomeEvent::ShelfBuilt { plot } => Some(Alert {
            kind: AlertKind::ShelfBuilt,
            text: text
                .line("alerts.shelf_built")
                .replace("{d}", &day.to_string()),
            place: Some(Place::Plot(*plot)),
            day,
        }),
        HomeEvent::EchoFired => Some(echo_alert(day, data, text)),
        HomeEvent::TrustMoved { faction, delta } if proves_an_open_trial(step, ledger) => {
            Some(open_trial_alert(*faction, *delta, day, text))
        }
        // Each milestone that appends a `HomeEvent` variant adds its arm here (HOME 3.14).
        HomeEvent::Refused { .. }
        | HomeEvent::DayBegan { .. }
        | HomeEvent::Dusk { .. }
        | HomeEvent::BenchDay { .. }
        | HomeEvent::TrialHeld { .. }
        | HomeEvent::ShelfPlaced { .. }
        | HomeEvent::MeasureMoved(_)
        | HomeEvent::TrustMoved { .. }
        | HomeEvent::TenderFiled { .. }
        | HomeEvent::Called
        | HomeEvent::WeighingRecorded { .. }
        | HomeEvent::SayRead { .. }
        | HomeEvent::UseBuilt { .. }
        | HomeEvent::MarkSet { .. }
        | HomeEvent::AetherBanked { .. }
        | HomeEvent::RingBurned { .. }
        | HomeEvent::LampOut
        | HomeEvent::MonthClosed
        | HomeEvent::LeadsDrawn { .. }
        | HomeEvent::LeadPicked { .. }
        // The card's alert comes from its `PromptOpened`.
        | HomeEvent::EventOpened { .. }
        | HomeEvent::EventAnswered { .. }
        | HomeEvent::BenchAway { .. }
        | HomeEvent::BenchBack { .. }
        // The card's alert comes from its `PromptOpened`.
        | HomeEvent::QuietSayNamed { .. }
        | HomeEvent::TrialChosen { .. } => None,
    }
}

/// The Echo's alert at the Weigh-house: the measure and change of `data.echo` (V2 L1548). It
/// stands for `Prompt::Echo` too, which opens only with it, so the Echo gives one alert.
fn echo_alert(day: Day, data: &HomeData, text: &HomeText) -> Alert {
    let echo = &data.echo;
    let words = text
        .line("alerts.echo")
        .replace("{measure}", measure_name(echo.measure, text))
        .replace("{delta}", &signed(echo.delta.into()))
        .replace("{d}", &day.to_string());
    Alert {
        kind: AlertKind::Echo,
        text: words,
        place: Some(Place::WeighHouse),
        day,
    }
}

/// The proof of a finding whose Trial was open is the one step that moves Trust with a proof.
fn proves_an_open_trial(step: &[HomeEvent], ledger: &Ledger) -> bool {
    step.iter().any(|event| match event {
        HomeEvent::ProjectDone {
            job: Job::Research { discovery },
            ..
        } => manner_of(ledger, discovery) == TrialManner::Open,
        _ => false,
    })
}

fn open_trial_alert(faction: Faction, delta: i32, day: Day, text: &HomeText) -> Alert {
    let words = text
        .line("alerts.open_trial")
        .replace("{faction}", faction_name(faction, text))
        .replace("{delta}", &signed(delta.into()))
        .replace("{d}", &day.to_string());
    Alert {
        kind: AlertKind::OpenTrial,
        text: words,
        place: None,
        day,
    }
}

/// A prompt's alert: the words of `alerts.prompt.<key>` and where it stands.
fn prompt_alert(
    prompt: &Prompt,
    day: Day,
    ledger: &Ledger,
    text: &HomeText,
    layout: &TableLayout,
) -> Option<Alert> {
    let (key, place, event) = prompt_parts(prompt, ledger, layout)?;
    let words = text.line(&format!("alerts.prompt.{key}"));
    let words = words.replace("{d}", &day.to_string());
    let words = match event {
        Some(id) => words.replace("{event}", text.line(&format!("events.{id}.title"))),
        None => words,
    };
    Some(Alert {
        kind: AlertKind::Prompt,
        text: words,
        place,
        day,
    })
}

/// A prompt's alert key, the place it stands at, and an `Event` prompt's id.
fn prompt_parts<'a>(
    prompt: &'a Prompt,
    ledger: &Ledger,
    layout: &TableLayout,
) -> Option<(&'static str, Option<Place>, Option<&'a str>)> {
    let parts = match prompt {
        // The card is on screen.
        Prompt::StartCard => return None,
        Prompt::Tender => ("tender", Some(Place::Vault), None),
        Prompt::Call => ("call", Some(Place::Cradle), None),
        Prompt::AwaitResult => ("await_result", Some(Place::Cradle), None),
        Prompt::Say => ("say", Some(Place::WeighHouse), None),
        // The Echo's own alert stands for its prompt (`echo_alert`).
        Prompt::Echo => return None,
        Prompt::Close => ("close", Some(Place::WeighHouse), None),
        Prompt::FreeUse => ("free_use", Some(Place::CovenantLamp), None),
        Prompt::Event { id } => ("event", Some(layout.event_place(id)), Some(id.as_str())),
        Prompt::Leads { project } => ("leads", project_hall(ledger, *project), None),
        Prompt::QuietSay { discovery } => {
            let key = match manner_of(ledger, discovery) {
                TrialManner::Open => "quiet_say_bid",
                TrialManner::Closed => "quiet_say",
            };
            (key, Some(Place::WeighHouse), None)
        }
        Prompt::Trial { discovery } => ("trial", research_hall(ledger, discovery), None),
    };
    Some(parts)
}

/// The hall of the Bench that works a project; a project with no Bench has no hall.
fn project_hall(ledger: &Ledger, project: ProjectId) -> Option<Place> {
    let worked = ledger
        .projects
        .get(&project)
        .unwrap_or_else(|| panic!("ledger: projects: missing {project:?}"));
    worked.bench.map(Place::BenchHall)
}

/// The hall of the Bench that works on `discovery`; none while its research is stopped.
pub(super) fn research_hall(ledger: &Ledger, discovery: &str) -> Option<Place> {
    let works_on_it =
        |job: &Job| matches!(job, Job::Research { discovery: worked } if worked == discovery);
    ledger
        .projects
        .values()
        .find(|project| works_on_it(&project.job))
        .and_then(|project| project.bench)
        .map(Place::BenchHall)
}

/// The Bench that earned a finished job: the step credits it just before it completes (HOME 3.6).
fn completed_bench(step: &[HomeEvent], project: ProjectId) -> Option<BenchId> {
    step.iter().find_map(|event| match event {
        HomeEvent::BenchDay {
            bench,
            project: worked,
        } if *worked == project => Some(*bench),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::{
        covenant_scene::say_homes::{after_the_say, at_the_say},
        layout::builtin_table,
        library::question_homes::{after_the_proof, ask, at_the_trial, day16},
        text::play_name,
    };
    use af_cards::testkit::test_pack;
    use af_home::{
        command::HomeAction,
        ids::{PlotId, ProjectId},
        ledger::{Away, AwayReason},
        measures::{Cause, CauseLine},
        sim::HomeSetup,
        testkit::{
            Staged, act, act_nothing, dismiss_start_card, home, home_with, refusal, run_to_tick,
            staged, start_day1,
        },
        time::dawn_of,
    };
    use af_sim::fixed::aether;

    fn view(sim: &HomeSim) -> PurseView {
        purse_view(sim.ledger(), sim.data(), 200, sim.income_per_day())
    }

    #[test]
    fn day_one_purse_reflects_starting_and_working_balances() {
        let mut sim = home();
        assert_eq!(
            view(&sim),
            PurseView {
                aether: "400".into(),
                income: "+15 a day".into(),
                headroom: "Headroom 200".into(),
                benches: "0 of 2".into(),
            }
        );

        start_day1(&mut sim);
        assert_eq!(
            view(&sim),
            PurseView {
                aether: "200".into(),
                income: "+15 a day".into(),
                headroom: "Headroom 200, holding 20 LP".into(),
                benches: "2 of 2".into(),
            }
        );
    }

    #[test]
    fn paused_research_holds_lp_and_frees_the_bench() {
        let mut sim = home();
        start_day1(&mut sim);
        let bench = BenchId(sim.data().jobs.research.bench);
        act(&mut sim, HomeAction::Stop { bench });

        let purse = purse_view(sim.ledger(), sim.data(), 250, sim.income_per_day());
        assert_eq!(purse.aether, "200");
        assert_eq!(purse.headroom, "Headroom 250, holding 20 LP");
        assert_eq!(purse.benches, "1 of 2");
    }

    #[test]
    fn proved_research_releases_the_lp() {
        let mut sim = home();
        start_day1(&mut sim);
        for _ in sim.tick()..=dawn_of(12) {
            sim.step(&[]);
        }

        let purse = view(&sim);
        assert_eq!(purse.aether, "425");
        assert_eq!(purse.headroom, "Headroom 200");
        assert_eq!(purse.benches, "1 of 2");
    }

    #[test]
    fn an_away_bench_counts_once_with_or_without_a_project() {
        let mut sim = home();
        let away = Some(Away {
            back_on: 3,
            reason: AwayReason::Nursing,
            pay_on_return: 0,
        });
        let mut ledger = sim.ledger().clone();
        ledger.benches[1].away = away;
        assert_eq!(busy_benches(&ledger), 1);

        sim.step(&[]);
        let mut ledger = sim.ledger().clone();
        assert!(ledger.benches[1].project.is_some());
        ledger.benches[1].away = away;
        assert_eq!(purse_view(&ledger, sim.data(), 200, 0).benches, "1 of 2");
    }

    #[test]
    fn purse_displays_signed_income_supplied_by_the_caller() {
        let sim = home();
        let mut ledger = sim.ledger().clone();
        ledger.aether = 0;
        let purse = purse_view(&ledger, sim.data(), 200, aether(-2));
        assert_eq!(purse.aether, "0");
        assert_eq!(purse.income, "-2 a day");
        assert_eq!(purse_view(&ledger, sim.data(), 200, 0).income, "0 a day");
    }

    fn model_of(sim: &HomeSim, selection: &HomeSelection) -> HudModel {
        let text = HomeText::builtin().unwrap();
        hud_model(sim, &text, &builtin_table(), selection)
    }

    fn model(which: Staged, selection: &HomeSelection) -> HudModel {
        model_of(&staged(which), selection)
    }

    /// What a click on a Bench's hall selects.
    fn bench(index: u8) -> HomeSelection {
        HomeSelection {
            benches: vec![BenchId(index)],
            place: Some(Place::BenchHall(BenchId(index))),
        }
    }

    fn at(place: Place) -> HomeSelection {
        HomeSelection {
            benches: vec![],
            place: Some(place),
        }
    }

    fn bench_panel(model: HudModel) -> BenchView {
        match model.selection {
            Some(SelectionView::Bench(view)) => view,
            other => panic!("expected a Bench panel, got {other:?}"),
        }
    }

    fn weigh_house_board(model: HudModel) -> WeighHouseBoard {
        match model.selection {
            Some(SelectionView::WeighHouse(board)) => board,
            other => panic!("expected the Weigh House board, got {other:?}"),
        }
    }

    fn read(row: &MeasureRow) -> (&str, Arrow, &str) {
        (row.value.as_str(), row.arrow, row.cause.as_str())
    }

    fn peg(model: &HudModel, day: Day) -> (PegKind, &str) {
        let row = &model.docket[usize::from(day) - 1];
        (row.kind, row.label.as_str())
    }

    #[test]
    fn day_one_reads_200_aether_and_holding_20_lp() {
        // R37, V2 L1192
        let m = model(Staged::DayOneWork, &bench(0));
        assert_eq!(
            m.purse,
            PurseView {
                aether: "200".into(),
                income: "+15 a day".into(),
                headroom: "Headroom 200, holding 20 LP".into(),
                benches: "2 of 2".into(),
            }
        );
        let panel = bench_panel(m);
        assert_eq!(panel.title, "Bench 1");
        assert_eq!(panel.faction, "Tidewardens");
        assert_eq!(panel.job, "Long Count");
        assert_eq!(
            panel.detail,
            "Planetary science, tier 2. 200 Aether, paid, holding 20 LP"
        );
        assert_eq!(panel.days, "0 / 10");
        assert_eq!(panel.done_pm, 0);
        assert_eq!(panel.due, "Proved at dusk, day 10");
        assert!(panel.can_stop);
    }

    #[test]
    fn the_board_has_three_rows_with_their_cause_lines() {
        // R15, R38, R41
        let m = model(Staged::ShelfDayEight, &HomeSelection::default());
        let measures = m.board.each_ref().map(|row| row.measure);
        let expected = [Measure::Hearth, Measure::Guard, Measure::Accord];
        assert_eq!(measures, expected);
        let hearth = read(&m.board[0]);
        assert_eq!(hearth, ("56 ^", Arrow::Up, "Garden shelf +1, day 5"));
        let guard = read(&m.board[1]);
        assert_eq!(guard, ("60 =", Arrow::Level, "No change this Month"));
        let accord = read(&m.board[2]);
        assert_eq!(accord, ("50 =", Arrow::Level, "No change this Month"));
        assert_eq!(m.selection, None);
    }

    #[test]
    fn holding_is_gone_once_long_count_is_proved() {
        let m = model(Staged::ProvedDayTwelve, &bench(0));
        assert_eq!(m.purse.aether, "425");
        assert_eq!(m.purse.headroom, "Headroom 200");
        assert_eq!(m.purse.benches, "1 of 2");
        let panel = bench_panel(m);
        assert_eq!(panel.job, "Idle");
        assert_eq!(panel.days, "");
        assert_eq!(panel.due, "");
        assert!(!panel.can_stop);
    }

    #[test]
    fn the_edited_board_reads_its_clamps_and_an_empty_purse() {
        // Review Focus 1, 2
        let m = model(Staged::EditedBoard, &HomeSelection::default());
        assert_eq!(m.purse.aether, "0");
        let values = m.board.each_ref().map(|row| row.value.as_str());
        assert_eq!(values, ["100 ^", "0 v", "49 v"]);
        let accord = &m.board[2];
        assert_eq!(accord.cause, "Ironcrown lost the Weighing -1, day 12");
    }

    #[test]
    fn an_away_bench_reads_away_and_cannot_be_stopped() {
        // Review Focus 3
        let m = model(Staged::EditedBoard, &bench(1));
        assert_eq!(m.purse.benches, "1 of 2");
        let panel = bench_panel(m);
        assert_eq!(panel.due, "Away (nursing) until day 14");
        assert!(!panel.can_stop);
        assert_eq!(panel.job, "Mending nets");
        assert_eq!(panel.detail, "Pays 60 Aether when done");
        assert_eq!(panel.days, "1 / 10");
    }

    #[test]
    fn a_paused_research_shows_its_progress_and_cannot_be_stopped() {
        // Review Focus 3
        let mut sim = staged(Staged::DayOneWork);
        let events = act(&mut sim, HomeAction::Stop { bench: BenchId(0) });
        assert_eq!(refusal(&events), None);
        let panel = bench_panel(model_of(&sim, &bench(0)));
        assert_eq!(panel.job, "Long Count");
        assert_eq!(panel.days, "0 / 10");
        assert_eq!(panel.due, "Paused");
        assert!(!panel.can_stop);
    }

    #[test]
    fn a_box_selection_of_both_benches_shows_bench_1() {
        let boxed = HomeSelection {
            benches: vec![BenchId(0), BenchId(1)],
            place: None,
        };
        let panel = bench_panel(model(Staged::DayOneWork, &boxed));
        assert_eq!(panel.bench, BenchId(0));
        assert_eq!(panel.title, "Bench 1");
    }

    #[test]
    fn a_place_wins_over_a_box_of_benches_and_no_selection_has_no_panel() {
        let both = HomeSelection {
            benches: vec![BenchId(1)],
            place: Some(Place::Vault),
        };
        let m = model(Staged::DayOneWork, &both);
        assert!(matches!(m.selection, Some(SelectionView::Place { .. })));
        let m = model(Staged::DayOneWork, &HomeSelection::default());
        assert_eq!(m.selection, None);
    }

    #[test]
    fn the_weigh_house_board_shows_the_fixed_numbers_cards_and_discoveries() {
        // R15, R16, R17
        let m = model(Staged::ShelfDayEight, &at(Place::WeighHouse));
        let on_the_board = m.board.clone();
        let board = weigh_house_board(m);
        let fixed = ["Lift 144,000", "Load 131,000", "Headroom 200"];
        assert_eq!(board.fixed, fixed);
        assert_eq!(board.measures, on_the_board);
        assert!(board.lines.is_empty());
        let [tidewardens, ironcrown] = &board.factions;
        assert_eq!(tidewardens.name, "Tidewardens");
        assert_eq!(tidewardens.lines[0], "Field: Planetary science");
        assert_eq!(
            tidewardens.lines[1],
            "Method: watch for years, predict, then go and look"
        );
        assert_eq!(ironcrown.name, "Ironcrown");
        assert_eq!(board.discoveries.len(), 12);
        assert_eq!(board.discoveries[0], "The Count");
        assert_eq!(board.discoveries[11], "The Link");
    }

    #[test]
    fn the_board_and_the_weigh_house_show_tide_tables_posted_after_a_people_say() {
        // R28, V2 L1547
        let posted = vec!["Tide tables: posted".to_owned()];
        let m = model_of(
            &after_the_say("say_people_tidewardens"),
            &at(Place::WeighHouse),
        );
        assert_eq!(m.board_lines, posted);
        assert_eq!(weigh_house_board(m).lines, posted);

        let m = model_of(
            &after_the_say("say_planet_tidewardens"),
            &at(Place::WeighHouse),
        );
        assert!(m.board_lines.is_empty());
        assert!(weigh_house_board(m).lines.is_empty());
    }

    #[test]
    fn the_board_names_the_card_once_the_question_is_proved() {
        let nothing = HomeSelection::default();
        let unproved = model_of(&at_the_trial(test_pack()), &nothing);
        assert_eq!(unproved.proved, None);

        let sim = after_the_proof(test_pack());
        let card = proved_card(sim.ledger()).expect("a proved card");
        let pack = test_pack();
        let name = play_name(card, Some(&pack));
        let line = ProvedLine {
            card: card.to_owned(),
            words: format!("Proved: {name}. Real science, shelved in the Library."),
        };
        let proved = model_of(&sim, &nothing);
        assert_eq!(proved.proved, Some(line));
        assert!(
            proved
                .board_lines
                .iter()
                .all(|line| !line.contains("Proved"))
        );
    }

    #[test]
    fn the_tally_wall_lists_the_nine_falls_in_order() {
        let m = model(Staged::DayOneWork, &at(Place::TallyWall));
        let Some(SelectionView::Place { title, lines }) = m.selection else {
            panic!("a place panel is selected");
        };
        assert_eq!(title, "Tally Wall");
        let names: Vec<&str> = lines.iter().map(String::as_str).collect();
        assert_eq!(
            names,
            [
                "Highforge",
                "Marrow Down",
                "Kelder Low",
                "Sistren Rock",
                "Old Cairn",
                "Twinholt",
                "Pell's Table",
                "Lanternwick",
                "Ember Shelf",
            ]
        );
    }

    const PLOTS: [PlotId; 2] = [PlotId(0), PlotId(1)];
    const FREE_PLOT: &str = "A free Plot: press B, then click it, to place a Garden shelf";

    fn plot_panel_lines(sim: &HomeSim, plot: PlotId) -> Vec<String> {
        match model_of(sim, &at(Place::Plot(plot))).selection {
            Some(SelectionView::Place { lines, .. }) => lines,
            other => panic!("expected a Plot panel, got {other:?}"),
        }
    }

    fn with_a_placed_shelf(mut sim: HomeSim, plot: PlotId) -> HomeSim {
        dismiss_start_card(&mut sim);
        act(&mut sim, HomeAction::PlaceShelf { plot });
        sim
    }

    fn with_a_built_shelf(sim: HomeSim, plot: PlotId) -> HomeSim {
        let mut sim = with_a_placed_shelf(sim, plot);
        run_to_tick(&mut sim, dawn_of(5));
        act_nothing(&mut sim);
        sim
    }

    #[test]
    fn a_plot_with_no_shelf_says_how_to_place_one() {
        for plot in PLOTS {
            assert_eq!(plot_panel_lines(&home(), plot), [FREE_PLOT]);
        }
    }

    #[test]
    fn a_plot_with_a_placed_shelf_names_the_day_it_is_ready() {
        for plot in PLOTS {
            let sim = with_a_placed_shelf(home(), plot);

            assert_eq!(
                plot_panel_lines(&sim, plot),
                ["Garden shelf: ready on day 5"]
            );
        }
    }

    #[test]
    fn a_plot_with_a_built_shelf_says_what_it_gives() {
        for plot in PLOTS {
            let sim = with_a_built_shelf(home(), plot);

            assert_eq!(
                plot_panel_lines(&sim, plot),
                ["Garden shelf", "Gives Hearth +1"]
            );
        }
    }

    #[test]
    fn what_a_built_shelf_gives_is_read_from_the_data() {
        let mut data = HomeData::builtin().unwrap();
        data.shelf.hearth = 3;
        let setup = HomeSetup::first_month(1);

        let sim = with_a_built_shelf(home_with(data, setup, None), PlotId(0));

        assert_eq!(plot_panel_lines(&sim, PlotId(0))[1], "Gives Hearth +3");
    }

    #[test]
    fn a_shelf_on_plot_1_leaves_plot_2_free() {
        for sim in [
            with_a_placed_shelf(home(), PlotId(0)),
            with_a_built_shelf(home(), PlotId(0)),
        ] {
            assert_eq!(plot_panel_lines(&sim, PlotId(1)), [FREE_PLOT]);
        }
    }

    #[test]
    fn any_other_place_reads_its_title_and_one_line() {
        let m = model(Staged::DayOneWork, &at(Place::Vault));
        assert_eq!(
            m.selection,
            Some(SelectionView::Place {
                title: "Vault".to_owned(),
                lines: vec!["Both Tender cards hang here".to_owned()],
            })
        );
    }

    fn covenant(rings_left: u16) -> CovenantView {
        CovenantView {
            discovery: "PLA-2c".to_owned(),
            use_id: "PLA-2c.People".to_owned(),
            area: Area::People,
            first_holders: vec![Faction::Tidewardens],
            player_holds: true,
            rings_left,
            segments: 30,
            shorten: false,
            say_holder: Faction::Tidewardens,
        }
    }

    fn stack_row(view: &CovenantView) -> StackRow {
        let data = HomeData::builtin().unwrap();
        let text = HomeText::builtin().unwrap();
        stack_row_of(view, &data, &text, &builtin_table())
    }

    #[test]
    fn a_stack_row_reads_its_columns_and_flashes_for_the_last_three_days() {
        // R36
        let row = stack_row(&covenant(24));
        assert_eq!(row.area, Area::People);
        assert_eq!(row.area_name, "People");
        assert_eq!(row.name, "Long Count: Season Board");
        assert_eq!(row.days, "24 days left");
        assert_eq!(row.lit_pm, 800);
        assert_eq!(row.holders, "Tidewardens (you)");
        assert_eq!(row.you, "Yours");
        assert_eq!(row.rider, "");
        assert!(!row.flashing);
        assert_eq!(
            (row.lamp_place, row.use_place),
            (Place::CovenantLamp, Place::WeighHouse)
        );

        assert!(!stack_row(&covenant(4)).flashing);
        assert!(stack_row(&covenant(3)).flashing);
        assert_eq!(stack_row(&covenant(1)).days, "1 day left");

        let shortened = CovenantView {
            shorten: true,
            ..covenant(15)
        };
        let row = stack_row(&shortened);
        assert_eq!(row.rider, "Shorten");
        assert_eq!(row.lit_pm, 500);
    }

    #[test]
    fn a_covenant_the_player_does_not_hold_has_no_you_and_no_mark() {
        let others = CovenantView {
            player_holds: false,
            first_holders: vec![Faction::Ironcrown],
            ..covenant(24)
        };
        let row = stack_row(&others);
        assert_eq!(row.holders, "Ironcrown");
        assert_eq!(row.you, "");
    }

    #[test]
    fn a_lit_lamp_reads_its_rings_and_plates_the_discovery_and_use() {
        let data = HomeData::builtin().unwrap();
        let text = HomeText::builtin().unwrap();
        let view = covenant(24);
        let lamp = lamp_view(Some(&view), &data, &text, &builtin_table());
        assert_eq!((lamp.lit, lamp.segments), (24, 30));
        assert_eq!(
            lamp.plate,
            "PLA-2c Long Count, People: Season Board\nSay: Tidewardens\nFirst holders: Tidewardens"
        );
    }

    #[test]
    fn the_lamp_plate_names_the_say_holder_and_the_first_holders() {
        // R23, V2 L1925: People named, Ironcrown carried it, so the use is Science's.
        let m = model_of(
            &at_the_say("say_people_ironcrown"),
            &HomeSelection::default(),
        );
        assert_eq!(
            m.lamp.plate,
            "PLA-2c Long Count, Science: Season Tables\nSay: Ironcrown\nFirst holders: Ironcrown, Tidewardens"
        );
    }

    #[test]
    fn no_covenant_means_no_row_and_an_unlit_lamp() {
        let m = model(Staged::DayOneWork, &HomeSelection::default());
        assert!(m.stack.is_none());
        assert_eq!((m.lamp.lit, m.lamp.segments), (0, 30)); // V2 L1526
        assert_eq!(m.lamp.plate, "Covenant lamp");
    }

    #[test]
    fn the_docket_has_a_peg_for_each_day_of_the_month() {
        // R34
        let m = model(Staged::ShelfDayEight, &HomeSelection::default());
        assert_eq!(m.docket.len(), 45);
        assert_eq!(peg(&m, 7), (PegKind::Past, ""));
        assert_eq!(peg(&m, 8), (PegKind::Today, "Today"));
        assert_eq!(peg(&m, 9), (PegKind::Plain, ""));
        assert_eq!(peg(&m, 10), (PegKind::Key, "Bench 1: job done"));
    }

    #[test]
    fn a_pegs_kind_is_today_then_past_then_covenant_then_key_then_plain() {
        let job_done = PegMark::JobDone { bench: BenchId(0) };
        assert_eq!(peg_kind(&[PegMark::Today, job_done]), PegKind::Today);
        assert_eq!(peg_kind(&[PegMark::Past]), PegKind::Past);
        assert_eq!(
            peg_kind(&[PegMark::Weighing, PegMark::Covenant]),
            PegKind::Covenant
        );
        assert_eq!(peg_kind(&[PegMark::LampOut]), PegKind::Key);
        assert_eq!(peg_kind(&[job_done]), PegKind::Key);
        assert_eq!(peg_kind(&[]), PegKind::Plain);
    }

    #[test]
    fn an_arrow_follows_the_sign_of_the_change_and_draws_as_an_ascii_mark() {
        assert_eq!(Arrow::of_change(3), Arrow::Up);
        assert_eq!(Arrow::of_change(-1), Arrow::Down);
        assert_eq!(Arrow::of_change(0), Arrow::Level);
        let marks = [Arrow::Up, Arrow::Down, Arrow::Level].map(Arrow::mark);
        assert_eq!(marks, ['^', 'v', '=']);
    }

    fn project_of(job: Job) -> Project {
        Project {
            id: ProjectId(9),
            job,
            bench: Some(BenchId(0)),
            done: 1,
            needed: 3,
            trial_after: None,
            trial_fired: false,
            aether_paid: 0,
            started_day: 1,
        }
    }

    #[test]
    fn ready_a_use_names_its_job_and_its_use() {
        let data = HomeData::builtin().unwrap();
        let text = HomeText::builtin().unwrap();
        let ready = project_of(Job::ReadyUse {
            use_id: "PLA-2c.Planet".to_owned(),
        });
        assert_eq!(job_name(&ready.job, &data, &text), "Ready a use");
        assert_eq!(
            job_detail(&ready, home().ledger(), &data, &text),
            "Fallow Trim"
        );
    }

    #[test]
    fn the_bench_view_of_a_question_names_its_tag_and_cost() {
        let mut sim = day16(Some(test_pack()));
        ask(&mut sim, "weather");
        let panel = bench_panel(model_of(&sim, &bench(0)));
        assert_eq!(panel.job, "Ask a question");
        assert_eq!(panel.detail, "weather. 200 Aether, paid");
        assert_eq!(panel.days, "0 / 10");
        assert!(panel.can_stop);
    }

    fn alert_words(words: &str) -> Alert {
        Alert {
            kind: AlertKind::Prompt,
            text: words.to_owned(),
            place: None,
            day: 1,
        }
    }

    #[test]
    fn tab_cycles_and_wraps_and_does_nothing_with_no_alerts() {
        // Review Focus 4
        let mut alerts = Alerts::default();
        assert!(alerts.next().is_none());
        alerts.push(alert_words("one"));
        alerts.push(alert_words("two"));
        assert_eq!(alerts.next().unwrap().text, "two");
        assert_eq!(alerts.notification().as_deref(), Some("two  +1 more"));
        assert_eq!(alerts.next().unwrap().text, "one");
        assert_eq!(alerts.notification().as_deref(), Some("one  +1 more"));
        assert_eq!(alerts.next().unwrap().text, "two");
    }

    #[test]
    fn a_sixth_alert_drops_the_oldest() {
        let mut alerts = Alerts::default();
        for words in ["one", "two", "three", "four", "five", "six"] {
            alerts.push(alert_words(words));
        }
        let shown: Vec<&str> = alerts
            .list()
            .iter()
            .map(|alert| alert.text.as_str())
            .collect();
        assert_eq!(shown.len(), MAX_ALERTS);
        assert_eq!(shown, ["six", "five", "four", "three", "two"]);

        assert_eq!(alerts.take(0).unwrap().text, "six");
        let past_the_end = alerts.list().len();
        assert!(alerts.take(past_the_end).is_none());
    }

    #[test]
    fn the_m10_and_m11_events_give_their_alerts() {
        let sim = staged(Staged::ShelfDayEight);
        let data = HomeData::builtin().unwrap();
        let text = HomeText::builtin().unwrap();
        let layout = builtin_table();
        let ledger = sim.ledger();
        let alert = |event: &HomeEvent, step: &[HomeEvent]| {
            alert_for(event, step, 8, ledger, &data, &text, &layout)
        };

        let built = HomeEvent::ShelfBuilt { plot: PlotId(0) };
        let shelf = alert(&built, &[]).expect("a built shelf tells the player");
        assert_eq!(shelf.kind, AlertKind::ShelfBuilt);
        let shelf_place = shelf.place.expect("a shelf stands in its Plot");
        assert_eq!(shelf_place, Place::Plot(PlotId(0)));
        assert_eq!(shelf_place.key(), "plot_1");

        let project = ledger.benches[0].project.expect("Bench 1 runs a project");
        let job = ledger.projects[&project].job.clone();
        let done = HomeEvent::ProjectDone { project, job };
        assert_eq!(alert(&done, &[]).unwrap().place, None);
        let credit = HomeEvent::BenchDay {
            bench: BenchId(0),
            project,
        };
        let finished = alert(&done, &[credit, done.clone()]).expect("a finished job tells");
        assert_eq!(finished.kind, AlertKind::ProjectDone);
        let hall = finished.place.expect("a finished job knows its hall");
        assert_eq!(hall, Place::BenchHall(BenchId(0)));
        assert_eq!(hall.key(), "bench_hall_1");

        let tender = HomeEvent::PromptOpened(Prompt::Tender);
        assert_eq!(alert(&tender, &[]).unwrap().place, Some(Place::Vault));
        let card = HomeEvent::PromptOpened(Prompt::StartCard);
        assert_eq!(alert(&card, &[]), None);
        let moved = HomeEvent::MeasureMoved(CauseLine {
            day: 8,
            measure: Measure::Hearth,
            delta: 1,
            cause: Cause::Shelf { plot: PlotId(0) },
        });
        assert_eq!(alert(&moved, &[]), None);
        assert_eq!(alert(&HomeEvent::DayBegan { day: 9 }, &[]), None);
        assert_eq!(alert(&HomeEvent::MonthClosed, &[]), None);
        let bench = BenchId(0);
        let away = HomeEvent::BenchAway { bench, back_on: 11 };
        assert_eq!(alert(&away, &[]), None);
        let back = HomeEvent::BenchBack { bench, paid: 0 };
        assert_eq!(alert(&back, &[]), None);
    }

    #[test]
    fn alert_texts_name_the_event_day() {
        let sim = staged(Staged::ShelfDayEight);
        let data = HomeData::builtin().unwrap();
        let text = HomeText::builtin().unwrap();
        let layout = builtin_table();
        let ledger = sim.ledger();
        let project = ledger.benches[1].project.expect("Bench 2 runs a project");
        let done = HomeEvent::ProjectDone {
            project,
            job: Job::MendingNets,
        };
        let alert = alert_for(&done, &[], 10, ledger, &data, &text, &layout).expect("an alert");
        assert_eq!(alert.day, 10);
        assert_eq!(alert.text, "Mending nets done, day 10");

        let later = alert_for(&done, &[], 11, ledger, &data, &text, &layout).expect("an alert");
        assert_eq!(later.text, "Mending nets done, day 11");
    }

    #[test]
    fn the_echo_gives_one_echo_alert_at_the_weigh_house() {
        // M14 Task 5: the step echo_at_dawn raises at the dawn of day 35.
        let sim = home();
        let data = HomeData::builtin().unwrap();
        let text = HomeText::builtin().unwrap();
        let layout = builtin_table();
        let ledger = sim.ledger();
        let opened = HomeEvent::PromptOpened(Prompt::Echo);
        let step = [
            HomeEvent::MeasureMoved(CauseLine {
                day: 35,
                measure: Measure::Hearth,
                delta: 1,
                cause: Cause::Echo,
            }),
            HomeEvent::EchoFired,
            opened.clone(),
        ];
        let alert = |event: &HomeEvent| alert_for(event, &step, 35, ledger, &data, &text, &layout);

        let echo = alert(&HomeEvent::EchoFired).expect("the Echo tells the player");
        assert_eq!(
            (echo.kind, echo.place, echo.day, echo.text.as_str()),
            (
                AlertKind::Echo,
                Some(Place::WeighHouse),
                35,
                "The Echo: Hearth +1, day 35"
            )
        );
        assert!(alert(&opened).is_none());
        assert_eq!(step.iter().filter_map(alert).count(), 1);
    }
}
