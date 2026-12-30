//! The Science Bench, F8's window in live Home (plan 24/12/2026, H6): what each Bench does, what
//! comes next, and the way to act on it. It gives no job itself: its buttons open the tree wall,
//! the Bench panel, the Trial, the Tender and the Library, and Stop sends the order that S sends.
//!
//! The window follows the ledger as the leads card does: it keeps its root, and is written again
//! when a word on it changes. It never holds the clock.

use af_home::{
    command::{HomeAction, HomeRefusal, Prompt},
    docket::projected_end,
    ids::BenchId,
    jobs::JobChoice,
    ledger::{Bench, HomeState, Job, Ledger, Project},
    sim::HomeSim,
};
use bevy::{ecs::system::SystemParam, prelude::*, ui::InteractionDisabled, ui_widgets::Activate};
use gt_settings::Tooltip;

use super::{
    HomeMode, HomeScene, HomeSystems,
    cards::{OpenBenchPanel, OpenTenderCard, action_section, card_body},
    driver::{HomeGame, HomeLook, HomeReplay},
    escape::{ClosesOnEscape, EscapePressed},
    hud_model::proved_card,
    layout::Place,
    library::OpenLibrary,
    pick::HomeSelection,
    preview::{
        PROGRESS_SCALE, Session, advance_hint, bench_progress_caption, header_row, progress_track,
    },
    refusal::home_refusal_line,
    scene::proved_findings,
    text::{HomeText, away_line, board_proved_line, date_line, discovery_name, due_line},
    tree_wall::{TREE_WALL_WINDOW, TreeWallOpen},
    trial_card::{ShowTheTrial, waiting_trial},
    ui_toggle::{HomeWindows, OpenInFull, WindowsInFull},
    views::{HallLine, hall_lines},
};
use crate::{
    ui_theme::{ACTION_GAP_PX, DIALOG_INSET_PX, FirstLine, TITLE_TEXT_GAP_PX, UiTheme},
    widgets::{self, Draggable, TextStyle, WindowHeader},
};

const SCIENCE_BENCH_WINDOW: Draggable = Draggable("science_bench");
const WINDOW_WIDTH_PX: f32 = 560.0;
const WINDOW_MAX_PERCENT: f32 = 96.0;
/// Two halls stand side by side from here on; a narrower window puts them under each other.
const HALL_MIN_WIDTH_PX: f32 = 220.0;
/// Under the tree wall and the cards, which its buttons open over it.
const WINDOW_LAYER: i32 = 2;

/// The window, with every word it shows.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
struct ScienceBench {
    date: String,
    advance: &'static str,
    halls: [Hall; 2],
    findings: Vec<Finding>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Hall {
    title: String,
    work: String,
    progress: Option<Progress>,
    next: String,
    step: Option<Step>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Progress {
    caption: String,
    filled: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Finding {
    words: String,
    step: Option<Step>,
}

/// A button on the window. A refused one is shown, but cannot be pressed.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Step {
    button: BenchButton,
    words: String,
    help: String,
    refused: Option<HomeRefusal>,
}

#[derive(Component, Clone, Debug, PartialEq, Eq)]
enum BenchButton {
    Stop(BenchId),
    OpenTreeWall,
    OpenBenchPanel,
    /// The hall of the question's Bench, which brings the leads back.
    SeeLeads(BenchId),
    SeeTrial,
    OpenTender,
    ReadFinding(String),
    Close,
}

/// Asks whether the player sees the window whole. While they do, the pointer is for its buttons,
/// also on foot. F1 and the window's own Minimize and Hide put it out of view.
#[derive(SystemParam)]
pub(super) struct BenchInView<'w, 's> {
    session: Option<Res<'w, Session>>,
    mode: Res<'w, HomeMode>,
    all: Option<Res<'w, HomeWindows>>,
    each: WindowsInFull<'w, 's>,
}

impl BenchInView<'_, '_> {
    pub(super) fn is_in_view(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|session| session.shows_the_live_bench(*self.mode))
            && self
                .all
                .as_ref()
                .is_none_or(|all| **all == HomeWindows::Shown)
            && self.each.shows(SCIENCE_BENCH_WINDOW)
    }
}

pub(super) fn add_science_bench(app: &mut App) {
    app.add_systems(
        Update,
        show_the_science_bench
            .in_set(HomeSystems::Sync)
            .run_if(resource_exists::<HomeGame>)
            .run_if(resource_exists::<Session>),
    );
}

fn show_the_science_bench(
    mut commands: Commands,
    session: Res<Session>,
    mode: Res<HomeMode>,
    windows: Query<(Entity, &ScienceBench)>,
    game: Res<HomeGame>,
    replay: Option<Res<HomeReplay>>,
    (look, theme): (Res<HomeLook>, Res<UiTheme>),
) {
    let wanted = session.shows_the_live_bench(*mode).then(|| {
        let bench = ScienceBench::of(&game.sim, &look.text, advance_hint(*mode, &game));
        if replay.is_some() {
            bench.without_orders()
        } else {
            bench
        }
    });
    let shown = windows.iter().next();
    if shown.map(|(_, bench)| bench) == wanted.as_ref() {
        return;
    }
    match (shown, wanted) {
        (Some((root, _)), Some(bench)) => {
            commands.entity(root).despawn_children();
            write_window(&mut commands, &theme, &look.text, root, bench);
        }
        (Some((root, _)), None) => commands.entity(root).despawn(),
        (None, Some(bench)) => {
            let root = spawn_window(&mut commands);
            write_window(&mut commands, &theme, &look.text, root, bench);
            commands.trigger(OpenInFull(SCIENCE_BENCH_WINDOW));
        }
        (None, None) => {}
    }
}

impl ScienceBench {
    fn of(sim: &HomeSim, text: &HomeText, advance: &'static str) -> Self {
        Self {
            date: date_line(&sim.data().calendar, sim.ledger().day),
            advance,
            halls: hall_lines(sim, text, PROGRESS_SCALE).map(|line| Hall::of(sim, &line, text)),
            findings: findings(sim, text),
        }
    }

    /// A replay takes no orders from the player.
    fn without_orders(mut self) -> Self {
        for hall in &mut self.halls {
            hall.step = None;
        }
        self
    }
}

impl Hall {
    fn of(sim: &HomeSim, line: &HallLine, text: &HomeText) -> Self {
        let bench = &sim.ledger().benches[usize::from(line.bench.0)];
        let step = hall_step(sim, bench, text);
        let refused = step.as_ref().and_then(|step| step.refused);
        let place = Place::BenchHall(line.bench);
        Self {
            title: text.line(&format!("places.{}", place.key())).to_owned(),
            work: line.status().to_owned(),
            progress: bench_progress_caption(sim, line.bench, line.ring_lit).map(|caption| {
                Progress {
                    caption,
                    filled: line.ring_lit,
                }
            }),
            next: refused.map_or_else(
                || next_words(sim, bench, text),
                |reason| home_refusal_line(reason).to_owned(),
            ),
            step,
        }
    }
}

/// Stop for a busy Bench, the way to a job for a free one. The nets that are fixed on their Bench
/// have no button, nor has a Bench that is away or is offered nothing.
fn hall_step(sim: &HomeSim, bench: &Bench, text: &HomeText) -> Option<Step> {
    if bench.project.is_some() {
        let refused = sim.check(&HomeAction::Stop { bench: bench.id }).err();
        return (!is_fixed_on_the_nets(sim, bench.id))
            .then(|| Step::of(BenchButton::Stop(bench.id), refused, text));
    }
    let offers = sim.offers(bench.id);
    if offers.is_empty() {
        return None;
    }
    let button = if nets_are_fixed(sim) {
        BenchButton::OpenTreeWall
    } else {
        BenchButton::OpenBenchPanel
    };
    Some(Step::of(
        button,
        refusal_of_all(sim, bench.id, offers),
        text,
    ))
}

/// Until the fixed nets end, the free Bench takes topics from the tree wall and nothing else.
fn nets_are_fixed(sim: &HomeSim) -> bool {
    sim.ledger().day <= sim.data().jobs.mending_nets.fixed_to_day
}

fn is_fixed_on_the_nets(sim: &HomeSim, bench: BenchId) -> bool {
    nets_are_fixed(sim) && bench.0 == sim.data().jobs.mending_nets.fixed_bench
}

/// Why `bench` can be given none of `offers`; `None` as soon as one of them can be given.
fn refusal_of_all(sim: &HomeSim, bench: BenchId, offers: Vec<JobChoice>) -> Option<HomeRefusal> {
    let mut first = None;
    for job in offers {
        let reason = sim.check(&HomeAction::Assign { bench, job }).err()?;
        first.get_or_insert(reason);
    }
    first
}

fn next_words(sim: &HomeSim, bench: &Bench, text: &HomeText) -> String {
    let ledger = sim.ledger();
    if let Some(away) = &bench.away {
        return away_line(away, text);
    }
    if let Some(id) = bench.project {
        let project = &ledger.projects[&id];
        if waits_for_a_pick(ledger, project) {
            return text.line("science_bench.pick_a_lead").to_owned();
        }
        if waits_for_its_choice(ledger, project) {
            return text.line("science_bench.answer_the_trial").to_owned();
        }
        return due_words(sim, project, text);
    }
    let key = if sim.offers(bench.id).is_empty() {
        "science_bench.no_job"
    } else if nets_are_fixed(sim) {
        "science_bench.choose_topic"
    } else {
        "science_bench.choose_job"
    };
    text.line(key).to_owned()
}

fn due_words(sim: &HomeSim, project: &Project, text: &HomeText) -> String {
    let state = HomeState {
        tick: sim.tick(),
        ledger: sim.ledger().clone(),
    };
    projected_end(&state, sim.data(), project.id)
        .map(|day| due_line(&project.job, day, text))
        .unwrap_or_default()
}

/// The Trial has drawn its leads and the player has picked none.
fn waits_for_a_pick(ledger: &Ledger, project: &Project) -> bool {
    let leads = Prompt::Leads {
        project: project.id,
    };
    ledger.prompts.contains(&leads)
        && ledger
            .question
            .as_ref()
            .is_some_and(|question| question.pick.is_none())
}

/// The topic's Trial asks whether it is open to all.
fn waits_for_its_choice(ledger: &Ledger, project: &Project) -> bool {
    let asking = waiting_trial(ledger);
    matches!(&project.job, Job::Research { discovery } if asking == Some(discovery.as_str()))
}

/// What waits for the player first, then what the Benches have proved.
fn findings(sim: &HomeSim, text: &HomeText) -> Vec<Finding> {
    let mut findings: Vec<Finding> = [
        waiting_choice(sim, text),
        waiting_leads(sim, text),
        waiting_tender(sim, text),
        proved_topics(sim, text),
        proved_question(sim, text),
    ]
    .into_iter()
    .flatten()
    .collect();
    if findings.is_empty() {
        findings.push(Finding {
            words: text.line("science_bench.no_finding").to_owned(),
            step: None,
        });
    }
    findings
}

fn waiting_choice(sim: &HomeSim, text: &HomeText) -> Option<Finding> {
    let topic = discovery_name(waiting_trial(sim.ledger())?, sim.data());
    Some(Finding {
        words: text
            .line("science_bench.trial_waits")
            .replace("{topic}", topic),
        step: Some(Step::of(BenchButton::SeeTrial, None, text)),
    })
}

fn waiting_leads(sim: &HomeSim, text: &HomeText) -> Option<Finding> {
    let ledger = sim.ledger();
    let project = ledger
        .projects
        .values()
        .find(|project| waits_for_a_pick(ledger, project))?;
    let hall = project
        .bench
        .unwrap_or(BenchId(sim.data().jobs.research.bench));
    Some(Finding {
        words: text.line("science_bench.leads_wait").to_owned(),
        step: Some(Step::of(BenchButton::SeeLeads(hall), None, text)),
    })
}

fn waiting_tender(sim: &HomeSim, text: &HomeText) -> Option<Finding> {
    let waits = sim.ledger().prompts.contains(&Prompt::Tender);
    waits.then(|| Finding {
        words: text.line("science_bench.tender_waits").to_owned(),
        step: Some(Step::of(BenchButton::OpenTender, None, text)),
    })
}

fn proved_topics(sim: &HomeSim, text: &HomeText) -> Option<Finding> {
    let names: Vec<&str> = proved_findings(sim.ledger(), sim.data())
        .map(|id| discovery_name(id, sim.data()))
        .collect();
    (!names.is_empty()).then(|| Finding {
        words: text
            .line("science_bench.proved")
            .replace("{names}", &names.join(", ")),
        step: None,
    })
}

fn proved_question(sim: &HomeSim, text: &HomeText) -> Option<Finding> {
    let card = proved_card(sim.ledger())?;
    let button = BenchButton::ReadFinding(card.to_owned());
    Some(Finding {
        words: board_proved_line(card, sim.pack(), text),
        step: Some(Step::of(button, None, text)),
    })
}

impl BenchButton {
    /// The keys of its words and of its tooltip.
    fn keys(&self) -> [&'static str; 2] {
        match self {
            Self::Stop(_) => ["science_bench.stop", "science_bench.stop_help"],
            Self::SeeTrial => ["science_bench.trial", "science_bench.trial_help"],
            Self::OpenTreeWall => ["science_bench.tree_wall", "science_bench.tree_wall_help"],
            Self::OpenBenchPanel => ["science_bench.assign", "science_bench.assign_help"],
            Self::SeeLeads(_) => ["science_bench.leads", "science_bench.leads_help"],
            Self::OpenTender => ["science_bench.tender", "science_bench.tender_help"],
            Self::ReadFinding(_) => ["science_bench.library", "science_bench.library_help"],
            Self::Close => ["science_bench.close", "science_bench.close_help"],
        }
    }
}

impl Step {
    fn of(button: BenchButton, refused: Option<HomeRefusal>, text: &HomeText) -> Self {
        let [words, help] = button.keys().map(|key| text.line(key).to_owned());
        Self {
            button,
            words,
            help,
            refused,
        }
    }
}

fn spawn_window(commands: &mut Commands) -> Entity {
    let node = Node {
        position_type: PositionType::Absolute,
        left: percent(50),
        top: percent(50),
        width: px(WINDOW_WIDTH_PX),
        max_width: percent(WINDOW_MAX_PERCENT),
        max_height: percent(WINDOW_MAX_PERCENT),
        padding: FirstLine::TITLE.padding(DIALOG_INSET_PX),
        ..widgets::action_column()
    };
    commands
        .spawn((
            HomeScene,
            ClosesOnEscape,
            FirstLine::TITLE,
            widgets::dialog_at(node),
            UiTransform::from_translation(Val2::percent(-50.0, -50.0)),
            GlobalZIndex(WINDOW_LAYER),
            SCIENCE_BENCH_WINDOW,
        ))
        .observe(close_on_escape)
        .id()
}

fn close_on_escape(_escape: On<EscapePressed>, mut session: ResMut<Session>) {
    session.close();
}

fn write_window(
    commands: &mut Commands,
    theme: &UiTheme,
    text: &HomeText,
    root: Entity,
    bench: ScienceBench,
) {
    commands.spawn((
        ChildOf(root),
        WindowHeader,
        widgets::styled_text(
            theme,
            text.line("science_bench.title"),
            TextStyle::WindowTitle,
        ),
    ));
    let body = card_body(commands, root, ACTION_GAP_PX);
    commands.entity(body).with_children(|body| {
        body.spawn(header_row()).with_children(|details| {
            details.spawn(widgets::styled_text(theme, &bench.date, TextStyle::Figure));
            details.spawn(widgets::styled_text(theme, bench.advance, TextStyle::Note));
        });
        body.spawn(hall_row()).with_children(|row| {
            for hall in &bench.halls {
                spawn_hall(row, theme, hall);
            }
        });
        body.spawn(widgets::styled_text(
            theme,
            text.line("science_bench.findings"),
            TextStyle::Section,
        ));
        for finding in &bench.findings {
            body.spawn(widgets::styled_text(theme, &finding.words, TextStyle::Body));
            if let Some(step) = &finding.step {
                spawn_step(body, theme, step);
            }
        }
    });
    let footer = action_section(commands, root);
    commands.entity(footer).with_children(|footer| {
        spawn_step(footer, theme, &Step::of(BenchButton::Close, None, text));
    });
    commands.entity(root).insert(bench);
}

fn hall_row() -> impl Bundle {
    (
        Node {
            flex_shrink: 0.,
            flex_wrap: FlexWrap::Wrap,
            column_gap: px(ACTION_GAP_PX),
            row_gap: px(ACTION_GAP_PX),
            ..default()
        },
        Pickable::IGNORE,
    )
}

fn spawn_hall(row: &mut ChildSpawnerCommands, theme: &UiTheme, hall: &Hall) {
    row.spawn(widgets::card_at(Node {
        flex_direction: FlexDirection::Column,
        flex_basis: px(HALL_MIN_WIDTH_PX),
        flex_grow: 1.,
        min_width: px(0),
        row_gap: px(TITLE_TEXT_GAP_PX),
        ..default()
    }))
    .with_children(|card| {
        card.spawn(widgets::styled_text(
            theme,
            &hall.title,
            TextStyle::CardTitle,
        ));
        card.spawn(widgets::styled_text(theme, &hall.work, TextStyle::Body));
        if let Some(progress) = &hall.progress {
            card.spawn(widgets::styled_text(
                theme,
                &progress.caption,
                TextStyle::Figure,
            ));
            card.spawn(progress_track(progress.filled, UiTheme::ACCENT));
        }
        card.spawn(widgets::styled_text(theme, &hall.next, TextStyle::Note));
        if let Some(step) = &hall.step {
            spawn_step(card, theme, step);
        }
    });
}

fn spawn_step(parent: &mut ChildSpawnerCommands, theme: &UiTheme, step: &Step) {
    parent
        .spawn((widgets::action_row(), Pickable::IGNORE))
        .with_children(|row| {
            let mut button = row.spawn((
                widgets::button(theme, &step.words, step.button.clone()),
                Tooltip::new(&step.help),
            ));
            button.observe(follow_the_button);
            if step.refused.is_some() {
                button.insert(InteractionDisabled);
            }
        });
}

fn follow_the_button(
    activate: On<Activate>,
    buttons: Query<&BenchButton>,
    mut commands: Commands,
    mut session: ResMut<Session>,
    mut game: ResMut<HomeGame>,
    mut tree_wall: ResMut<TreeWallOpen>,
    (mut selection, mut tenders): (ResMut<HomeSelection>, MessageWriter<OpenTenderCard>),
) {
    let Ok(button) = buttons.get(activate.entity) else {
        return;
    };
    match button {
        BenchButton::Stop(bench) => stop_once(&mut game, *bench),
        BenchButton::OpenTreeWall => {
            tree_wall.0 = true;
            commands.trigger(OpenInFull(TREE_WALL_WINDOW));
        }
        BenchButton::OpenBenchPanel => commands.trigger(OpenBenchPanel),
        BenchButton::SeeLeads(hall) => selection.select(Some(Place::BenchHall(*hall))),
        BenchButton::SeeTrial => commands.trigger(ShowTheTrial),
        BenchButton::OpenTender => {
            tenders.write(OpenTenderCard);
        }
        BenchButton::ReadFinding(card) => commands.trigger(OpenLibrary {
            card: Some(card.clone()),
        }),
        BenchButton::Close => session.close(),
    }
}

/// The Month may have moved on since the button was drawn, and a second click may come before the
/// first order is carried out.
fn stop_once(game: &mut HomeGame, bench: BenchId) {
    let stop = HomeAction::Stop { bench };
    if game.sim.check(&stop).is_ok() && !game.outbox.contains(&stop) {
        game.outbox.push(stop);
    }
}

#[cfg(test)]
mod tests;
