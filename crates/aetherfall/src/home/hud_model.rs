//! One read model for the HUD (M11 Task 7): every word and number the Home panels draw, read from
//! the sim, the text and the layout. Std only and integer only; the panels draw this and read
//! nothing else.

use super::{
    hud_format::{benches_line, headroom_line, income_line, purse_aether, thousands, whole_aether},
    layout::{Place, TableLayout},
    pick::HomeSelection,
    text::{
        HomeText, area_name, away_line, bench_title, cause_line, days_left, due_line,
        faction_card_lines, faction_name, holders_line, measure_name, nets_detail, no_cause_line,
        peg_label, research_detail, use_object_name,
    },
};
use af_cards::{
    tree::TreeEntry,
    use_row::{Area, Measure},
};
use af_home::{
    data::HomeData,
    docket::{CovenantView, PegMark, projected_end},
    ids::BenchId,
    ledger::{Bench, DiscoveryState, HomeState, Job, Ledger, Project},
    measures::cause_of,
    sim::HomeSim,
    time::Day,
};
use af_sim::{
    fixed::{Aether60, PerMille},
    ids::Faction,
};
use std::cmp::Ordering;

/// The Table is the Tidewardens': the faction a Bench works for and the holder marked "(you)".
const PLAYER_FACTION: Faction = Faction::Tidewardens;
/// The two factions whose cards the Weigh House board shows.
const CARD_FACTIONS: [Faction; 2] = [Faction::Tidewardens, Faction::Ironcrown];
const WHOLE_PM: PerMille = 1_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HudModel {
    pub purse: PurseView,
    pub board: [MeasureRow; 3],
    pub docket: Vec<PegRow>,
    pub stack: Option<StackRow>,
    pub lamp: LampView,
    pub selection: Option<SelectionView>,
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
    }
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
    let discovery = &data.jobs.long_count.discovery;
    // Pausing research frees the bench while the discovery stays Running.
    let holding_lp = if ledger.discoveries.get(discovery) == Some(&DiscoveryState::Running) {
        data.entry(discovery)
            .and_then(|entry| entry.cost)
            .map(|cost| cost.headroom_lp)
    } else {
        None
    };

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
        use_place: use_place(&view.use_id, layout),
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

fn use_place(use_id: &str, layout: &TableLayout) -> Place {
    let place = layout.use_props.get(use_id);
    *place.unwrap_or_else(|| panic!("table.ron: use_props: missing {use_id}"))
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
            plate: covenant_name(view, data),
        },
        None => LampView {
            lit: 0,
            segments: layout.lamp.segments,
            plate: text.line("places.covenant_lamp").to_owned(),
        },
    }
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
        (Some(place), _) => Some(place_selection(place, text)),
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
        detail: project.map_or_else(String::new, |project| job_detail(project, data, text)),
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
    let research_bench = BenchId(data.jobs.long_count.bench);
    if bench.id != research_bench {
        return None;
    }
    ledger
        .projects
        .values()
        .find(|project| project.bench.is_none() && matches!(project.job, Job::Research { .. }))
}

fn job_name(job: &Job, data: &HomeData, text: &HomeText) -> String {
    match job {
        Job::Research { discovery } => tree_entry(data, discovery).name.clone(),
        Job::MendingNets => text.line("jobs.mending_nets").to_owned(),
        Job::ReadyUse { .. } => text.line("jobs.ready_use").to_owned(),
        Job::AskQuestion => text.line("jobs.ask_question").to_owned(),
    }
}

/// An Ask a question detail is empty: M16 fills it with its cost.
fn job_detail(project: &Project, data: &HomeData, text: &HomeText) -> String {
    match &project.job {
        Job::Research { discovery } => {
            let entry = tree_entry(data, discovery);
            research_detail(entry, whole_aether(project.aether_paid), text)
        }
        Job::MendingNets => nets_detail(text, data),
        Job::ReadyUse { use_id } => use_object_name(use_id, data).to_owned(),
        Job::AskQuestion => String::new(),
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
        lines: Vec::new(),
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

/// The Tally Wall bears the Nine Falls; every other place has one line.
fn place_selection(place: Place, text: &HomeText) -> SelectionView {
    let key = place.key();
    let lines = if place == Place::TallyWall {
        owned_list("nine_falls", text)
    } else {
        vec![text.line(&format!("place_lines.{key}")).to_owned()]
    };
    SelectionView::Place {
        title: text.line(&format!("places.{key}")).to_owned(),
        lines,
    }
}

fn owned_list(prefix: &str, text: &HomeText) -> Vec<String> {
    text.list(prefix).into_iter().map(str::to_owned).collect()
}

fn tree_entry<'a>(data: &'a HomeData, discovery: &str) -> &'a TreeEntry {
    data.entry(discovery)
        .unwrap_or_else(|| panic!("tree: {discovery}: no such discovery"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::layout::builtin_table;
    use af_home::{
        command::HomeAction,
        ids::ProjectId,
        ledger::{Away, AwayReason},
        testkit::{Staged, act, home, refusal, staged, start_day1},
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
        let bench = BenchId(sim.data().jobs.long_count.bench);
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
        assert_eq!(lamp.plate, "Long Count: Season Board");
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
    fn ready_a_use_and_ask_a_question_name_their_jobs_and_details() {
        let data = HomeData::builtin().unwrap();
        let text = HomeText::builtin().unwrap();
        let ready = project_of(Job::ReadyUse {
            use_id: "PLA-2c.Planet".to_owned(),
        });
        assert_eq!(job_name(&ready.job, &data, &text), "Ready a use");
        assert_eq!(job_detail(&ready, &data, &text), "Fallow Trim");
        let ask = project_of(Job::AskQuestion);
        assert_eq!(job_name(&ask.job, &data, &text), "Ask a question");
        assert_eq!(job_detail(&ask, &data, &text), "");
    }
}
