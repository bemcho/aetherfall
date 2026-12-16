//! The leads card at a question's Trial and the label pill it shares with the tree wall (M16 Task
//! 11; V3 L6055, MOCK TrialLeads), and the Library (M16 Task 12; V3 L6058, MOCK Library).
//!
//! The Library opens from its marker over the Tally Wall and from the board's proved line. Its list
//! holds the pack's classics and the proved card; its page is the chosen card's `card_page`.
//!
//! The leads card follows the ledger: it shows while the Leads prompt is open, after a load too,
//! with one column per drawn lead. "Pick" sends `PickLead`; then the buttons go, and Close dismisses
//! the prompt. Esc puts the card aside with no command, and a click on the question's Bench hall
//! brings it back.

use af_cards::card::Card;
use af_home::{
    command::{HomeAction, Prompt},
    ledger::{Ledger, Project},
    question::QuestionJob,
    sim::HomeSim,
};
use bevy::{
    picking::{
        hover::{HoverMap, Hovered},
        pointer::PointerId,
    },
    prelude::*,
    text::LineBreak,
    ui_widgets::{Activate, Button, ScrollArea},
};
use gt_camera::OrbitCameraMouse;

use super::{
    HomeScene, HomeSystems,
    browser::follow_link,
    driver::{HomeGame, HomeLook, HomePack},
    escape::{ClosesOnEscape, EscapePressed, despawn_on_escape},
    hud_model::proved_card,
    input::ShelfTool,
    layout::Place,
    pick::HomeSelection,
    reading::{LabelPillKind, LeadView, PageLine, card_page, lead_view},
    text::{HomeText, bench_title, play_name, question_label},
};
use crate::{
    AppState,
    args::Flags,
    ui_feedback::{Interactive, Skin},
    ui_theme::{ButtonLook, PILL_RADIUS, SURFACE_BORDER_PX, UiFont, UiTheme, card_spec, surface},
    widgets::{self, Draggable, WindowHeader},
};

// Look values from MOCK TrialLeads: the card's width, the gap between its columns and their
// padding, and the play name's size. The title is Board 11's dialog title.
const CARD_WIDTH_PX: f32 = 960.0;
const CARD_MAX_WIDTH_PERCENT: f32 = 96.0;
const CARD_PAD_PX: f32 = 20.0;
const CARD_GAP_PX: f32 = 12.0;
const COLUMN_GAP_PX: f32 = 20.0;
const COLUMN_PAD_PX: f32 = 16.0;
const COLUMN_ROW_GAP_PX: f32 = 8.0;
const TITLE_PX: f32 = 24.0;
const PLAY_NAME_PX: f32 = 20.0;
const LEAD_TEXT_PX: f32 = 15.0;
// The home cards' height in the stack, above the HUD panels and the key hint chip.
const CARD_Z: i32 = 10;

// Look values from MOCK Library, with the list wide enough for the classics' pill on one line. The
// Library covers the leads card when both are open.
const LIBRARY_WIDTH_PX: f32 = 1300.0;
const LIBRARY_HEIGHT_PERCENT: f32 = 86.0;
const LIBRARY_Z: i32 = CARD_Z + 1;
const SHELF_WIDTH_PX: f32 = 360.0;
const SHELF_CARD_PAD: UiRect = UiRect::axes(Val::Px(10.0), Val::Px(8.0));
const SHELF_LINE_GAP_PX: f32 = 4.0;
const RULE_PX: f32 = 2.0;

// The pill fits the tree wall's narrow cards, so it is tighter than the mockups' pill.
const PILL_PAD: UiRect = UiRect::axes(Val::Px(6.0), Val::Px(3.0));
const PILL_GAP_PX: f32 = 5.0;
const PILL_TEXT_PX: f32 = 12.0;
const ICON_PX: f32 = 14.0;
const STROKE_PX: f32 = 1.4;

/// The leads card, with every word it shows; it is written again when one changes.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct LeadsCard {
    subtitle: String,
    progress: String,
    leads: Vec<LeadWords>,
    /// The picked lead's play name.
    picked: Option<String>,
}

/// One lead's column; `view` is `None` when the pack does not hold its card.
#[derive(Clone, Debug, PartialEq, Eq)]
struct LeadWords {
    id: String,
    heading: String,
    name: String,
    view: Option<LeadView>,
}

/// "Pick <name>", by the lead's card id.
#[derive(Component)]
pub struct PickButton(pub String);

/// Close, once a lead is picked.
#[derive(Component)]
pub struct CloseLeads;

/// What the player did with the open leads card. It starts over when the prompt closes and when
/// Home is left.
#[derive(Resource, Default, PartialEq, Eq)]
struct LeadsView {
    /// Esc put the card aside.
    hidden: bool,
    /// The leads were logged.
    told: bool,
}

/// Registers the leads card and the Library.
pub(super) fn add_library(app: &mut App, flags: &Flags) {
    add_leads_card(app);
    add_library_panel(app, flags);
}

/// Registers the leads card. It reads the Table's selection and the shelf tool, which the input
/// registers in play.
fn add_leads_card(app: &mut App) {
    app.init_resource::<LeadsView>()
        .init_resource::<HomeSelection>()
        .init_resource::<ShelfTool>()
        .add_systems(OnExit(AppState::Home), forget_the_leads_view)
        .add_systems(
            Update,
            (show_the_leads_again_on_a_hall_click, show_the_leads)
                .chain()
                .in_set(HomeSystems::Sync)
                .run_if(resource_exists::<HomeGame>),
        );
}

fn forget_the_leads_view(mut view: ResMut<LeadsView>) {
    *view = LeadsView::default();
}

fn leads_prompt(question: &QuestionJob) -> Prompt {
    Prompt::Leads {
        project: question.project,
    }
}

/// The question whose leads wait on the card, with its project.
fn question_at_its_trial(ledger: &Ledger) -> Option<(&QuestionJob, &Project)> {
    let question = ledger
        .question
        .as_ref()
        .filter(|question| ledger.prompts.contains(&leads_prompt(question)))?;
    Some((question, ledger.projects.get(&question.project)?))
}

/// Esc hides the card, sending nothing.
fn put_the_leads_aside_on_escape(_escape: On<EscapePressed>, mut view: ResMut<LeadsView>) {
    view.hidden = true;
}

/// A click on the hall of the question's Bench, or on any hall while the question is stopped,
/// shows the card again. The click that places a shelf disarms the shelf tool; it selects nothing,
/// so it does not count.
fn show_the_leads_again_on_a_hall_click(
    selection: Res<HomeSelection>,
    tool: Res<ShelfTool>,
    game: Res<HomeGame>,
    mut view: ResMut<LeadsView>,
) {
    if !view.hidden || !selection.is_changed() || tool.is_changed() {
        return;
    }
    let Some(Place::BenchHall(clicked)) = selection.place else {
        return;
    };
    let at_its_hall = question_at_its_trial(game.sim.ledger())
        .is_some_and(|(_, project)| project.bench.is_none_or(|bench| bench == clicked));
    if at_its_hall {
        view.hidden = false;
    }
}

/// Keeps one card with the ledger's words while the prompt is open and the card is not put aside.
fn show_the_leads(
    mut commands: Commands,
    mut view: ResMut<LeadsView>,
    cards: Query<(Entity, &LeadsCard)>,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
) {
    let trial = question_at_its_trial(game.sim.ledger());
    match trial {
        Some((question, _)) if !view.told => {
            info!("{}", leads_line(question));
            view.told = true;
        }
        Some(_) => {}
        None => {
            view.set_if_neq(LeadsView::default());
        }
    }
    let wanted = trial
        .filter(|_| !view.hidden)
        .map(|(question, project)| LeadsCard::of(&game.sim, question, project, &look.text));
    let shown = cards.iter().next();
    if shown.map(|(_, card)| card) == wanted.as_ref() {
        return;
    }
    let look = CardLook {
        theme: &theme,
        text: &look.text,
    };
    match (shown, wanted) {
        (Some((root, _)), Some(card)) => rewrite_leads_card(&mut commands, &look, root, card),
        (Some((root, _)), None) => commands.entity(root).despawn(),
        (None, Some(card)) => spawn_leads_card(&mut commands, &look, card),
        (None, None) => {}
    }
}

/// The log line the walks read: "Home leads: <id> <id>".
fn leads_line(question: &QuestionJob) -> String {
    format!("Home leads: {}", question.leads.join(" "))
}

impl LeadsCard {
    fn of(sim: &HomeSim, question: &QuestionJob, project: &Project, text: &HomeText) -> Self {
        let leads = question
            .leads
            .iter()
            .zip(1..)
            .map(|(id, number)| LeadWords::of(sim, id, number, text))
            .collect();
        let picked = question.pick.as_deref();
        Self {
            subtitle: question_label(&question.tag, text),
            progress: progress_line(project, text),
            leads,
            picked: picked.map(|id| play_name(id, sim.pack()).to_owned()),
        }
    }
}

/// "Bench 1, bench-day 5 of 10": the Trial comes on the bench-day after those done before it.
fn progress_line(project: &Project, text: &HomeText) -> String {
    let bench = project.bench.map_or_else(
        || text.line("bench_view.paused").to_owned(),
        |bench| bench_title(bench, text),
    );
    let trial_day = project.trial_after.unwrap_or(project.done) + 1;
    text.line("leads_bench")
        .replace("{bench}", &bench)
        .replace("{day}", &trial_day.to_string())
        .replace("{needed}", &project.needed.to_string())
}

impl LeadWords {
    fn of(sim: &HomeSim, id: &str, number: usize, text: &HomeText) -> Self {
        let heading = if number == 1 {
            "leads_first"
        } else {
            "leads_next"
        };
        Self {
            id: id.to_owned(),
            heading: text.line(heading).replace("{n}", &number.to_string()),
            name: play_name(id, sim.pack()).to_owned(),
            view: sim
                .pack()
                .and_then(|pack| pack.card(id))
                .and_then(|card| lead_view(card, text)),
        }
    }
}

/// What the card's words are set in and read from.
struct CardLook<'a> {
    theme: &'a UiTheme,
    text: &'a HomeText,
}

impl CardLook<'_> {
    fn title(&self, words: &str, px: f32) -> impl Bundle {
        widgets::label(
            self.theme,
            words,
            px,
            UiFont::Heading,
            UiTheme::PRIMARY_TEXT,
        )
    }

    fn body(&self, words: &str) -> impl Bundle {
        widgets::label(
            self.theme,
            words,
            LEAD_TEXT_PX,
            UiFont::Body,
            UiTheme::PRIMARY_TEXT,
        )
    }

    fn quiet(&self, words: &str) -> impl Bundle {
        self.small(words, UiFont::Body, UiTheme::SECONDARY_TEXT)
    }

    fn heading(&self, words: &str) -> impl Bundle {
        self.small(words, UiFont::Heading, UiTheme::SECONDARY_TEXT)
    }

    fn metadata(&self, words: &str) -> impl Bundle {
        self.small(words, UiFont::Mono, UiTheme::SECONDARY_TEXT)
    }

    fn small(&self, words: &str, role: UiFont, ink: Color) -> impl Bundle {
        widgets::label(self.theme, words, widgets::SMALL_TEXT_PX, role, ink)
    }
}

/// The card takes the pointer, so a click on it never reaches the Table below.
fn spawn_leads_card(commands: &mut Commands, look: &CardLook, card: LeadsCard) {
    let root = Node {
        position_type: PositionType::Absolute,
        left: Val::Percent(50.0),
        top: Val::Percent(50.0),
        width: Val::Px(CARD_WIDTH_PX),
        max_width: Val::Percent(CARD_MAX_WIDTH_PERCENT),
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(CARD_GAP_PX),
        padding: UiRect::all(Val::Px(CARD_PAD_PX)),
        ..default()
    };
    let root = commands
        .spawn((
            HomeScene,
            ClosesOnEscape,
            widgets::panel_at(root),
            UiTransform::from_translation(Val2::percent(-50.0, -50.0)),
            GlobalZIndex(CARD_Z),
            Draggable("leads"),
        ))
        .insert(Pickable::default())
        .observe(put_the_leads_aside_on_escape)
        .id();
    write_leads_card(commands, look, root, card);
}

/// New words are no new opening: the card keeps its root, and with it its place in Escape's order.
fn rewrite_leads_card(commands: &mut Commands, look: &CardLook, root: Entity, card: LeadsCard) {
    commands.entity(root).despawn_children();
    write_leads_card(commands, look, root, card);
}

fn write_leads_card(commands: &mut Commands, look: &CardLook, root: Entity, card: LeadsCard) {
    commands
        .entity(root)
        .with_children(|face| {
            spawn_card_heading(face, look, &card);
            spawn_lead_columns(face, look, &card);
            spawn_card_footer(face, look, card.picked.as_deref());
        })
        .insert(card);
}

fn spawn_card_heading(face: &mut ChildSpawnerCommands, look: &CardLook, card: &LeadsCard) {
    face.spawn((
        WindowHeader,
        look.title(look.text.line("leads_title"), TITLE_PX),
    ));
    face.spawn(look.body(&card.subtitle));
    spawn_wrapped(face, look.quiet(look.text.line("leads_intro")));
    face.spawn(look.quiet(&card.progress));
}

fn spawn_lead_columns(face: &mut ChildSpawnerCommands, look: &CardLook, card: &LeadsCard) {
    let columns = Node {
        column_gap: Val::Px(COLUMN_GAP_PX),
        ..default()
    };
    face.spawn((columns, Pickable::IGNORE))
        .with_children(|columns| {
            for lead in &card.leads {
                spawn_lead(columns, look, card, lead);
            }
        });
}

/// One lead: its heading, the finding or the word that the pack lacks it, and "Pick" until the
/// card has its pick.
fn spawn_lead(
    columns: &mut ChildSpawnerCommands,
    look: &CardLook,
    card: &LeadsCard,
    lead: &LeadWords,
) {
    let mut node = Node {
        flex_direction: FlexDirection::Column,
        flex_grow: 1.0,
        flex_basis: Val::Px(0.0),
        min_width: Val::Px(0.0),
        row_gap: Val::Px(COLUMN_ROW_GAP_PX),
        padding: UiRect::all(Val::Px(COLUMN_PAD_PX)),
        ..default()
    };
    let raised = surface(&card_spec(false, false), &mut node);
    columns
        .spawn((node, raised, Pickable::IGNORE))
        .with_children(|column| {
            column.spawn(look.quiet(&lead.heading));
            match &lead.view {
                Some(view) => spawn_finding(column, look, view),
                None => spawn_missing_lead(column, look, &lead.id),
            }
            if card.picked.is_none() {
                let words = look.text.line("leads_pick").replace("{name}", &lead.name);
                column
                    .spawn(widgets::button(
                        look.theme,
                        words,
                        PickButton(lead.id.clone()),
                    ))
                    .observe(pick_the_lead);
            }
        });
}

/// The Real pill, the play name, the tags and the lead's text (V3 L6055).
fn spawn_finding(column: &mut ChildSpawnerCommands, look: &CardLook, view: &LeadView) {
    spawn_label_pill(column, look.theme, LabelPillKind::Real, &view.label);
    spawn_wrapped(column, look.title(&view.name, PLAY_NAME_PX));
    spawn_wrapped(column, look.quiet(&view.tags.join(", ")));
    spawn_wrapped(column, look.body(&view.text));
}

fn spawn_missing_lead(column: &mut ChildSpawnerCommands, look: &CardLook, id: &str) {
    spawn_wrapped(column, look.title(id, PLAY_NAME_PX));
    column.spawn(look.quiet(look.text.line("leads_missing")));
}

/// Before the pick, what happens without one; after it, the pick and Close.
fn spawn_card_footer(face: &mut ChildSpawnerCommands, look: &CardLook, picked: Option<&str>) {
    let Some(name) = picked else {
        spawn_wrapped(face, look.quiet(look.text.line("leads_default")));
        return;
    };
    let words = look.text.line("leads_picked").replace("{name}", name);
    spawn_wrapped(face, look.body(&words));
    face.spawn(widgets::button(
        look.theme,
        look.text.line("leads_close"),
        CloseLeads,
    ))
    .observe(close_the_leads);
}

/// Spawns a label whose long lines wrap at word boundaries; `widgets::label` keeps a line whole.
fn spawn_wrapped(parent: &mut ChildSpawnerCommands, label: impl Bundle) {
    parent
        .spawn(label)
        .insert(TextLayout::linebreak(LineBreak::WordBoundary));
}

/// Sends the pick once; the card shows it when the sim has taken it.
fn pick_the_lead(activate: On<Activate>, buttons: Query<&PickButton>, mut game: ResMut<HomeGame>) {
    let Ok(button) = buttons.get(activate.entity) else {
        return;
    };
    let picking = |action: &HomeAction| matches!(action, HomeAction::PickLead { .. });
    if !game.outbox.iter().any(picking) {
        game.outbox.push(HomeAction::PickLead {
            card: button.0.clone(),
        });
    }
}

/// Dismisses the prompt once; the card closes when the sim has closed it.
fn close_the_leads(_activate: On<Activate>, mut game: ResMut<HomeGame>) {
    let Some((question, _)) = question_at_its_trial(game.sim.ledger()) else {
        return;
    };
    let dismiss = HomeAction::Dismiss(leads_prompt(question));
    if !game.outbox.contains(&dismiss) {
        game.outbox.push(dismiss);
    }
}

/// Asks for the Library, open on `card` or, with none, on the pack's first classic.
#[derive(Event)]
pub struct OpenLibrary {
    pub card: Option<String>,
}

/// The "Library" label over the Tally Wall slab (H34).
#[derive(Component)]
pub struct LibraryMarker;

/// The open Library: the card it shows and whether that card's original abstract is unfolded.
#[derive(Component)]
pub struct LibraryPanel {
    card: Option<String>,
    abstract_open: bool,
}

impl LibraryPanel {
    fn opened_on(card: Option<String>) -> Self {
        Self {
            card,
            abstract_open: false,
        }
    }

    /// Another card starts with its abstract folded; the card already shown stays as it is.
    fn turn_to(&mut self, card: &str) {
        if self.card.as_deref() != Some(card) {
            *self = Self::opened_on(Some(card.to_owned()));
        }
    }
}

/// One card on the Library's list, by its id.
#[derive(Component)]
pub struct ShelfItem(pub String);

/// The button that unfolds and folds the original abstract, with the abstract's text.
#[derive(Component)]
pub struct AbstractToggle(String);

/// The unfolded abstract's text.
#[derive(Component)]
struct AbstractBody;

/// A card's source link, by its URL.
#[derive(Component)]
pub struct SourceLink(pub String);

/// Why the last click on the source link opened nothing.
#[derive(Component)]
struct LinkError;

#[derive(Component)]
pub struct CloseLibrary;

/// The Library's list, with the rows it shows.
#[derive(Component, Default)]
struct LibraryShelf(Vec<ShelfRow>);

/// The Library's page, with the id of the card it shows.
#[derive(Component, Default)]
struct LibraryPage(Option<String>);

/// Whether an agent plays, for whom a source link opens no browser.
#[derive(Resource)]
struct LibraryPlaytest(bool);

#[derive(Clone, Debug, PartialEq, Eq)]
enum ShelfRow {
    Heading(String),
    Note(String),
    Card(ShelfCard),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ShelfCard {
    id: String,
    label: String,
    name: String,
    /// "beside <Founding card name>", on a classic.
    beside: Option<String>,
}

fn add_library_panel(app: &mut App, flags: &Flags) {
    app.insert_resource(LibraryPlaytest(flags.agent_playtest))
        .add_observer(open_the_library)
        .add_systems(
            Update,
            (
                stock_the_shelf,
                mark_the_chosen_card,
                show_the_page,
                fold_the_abstract,
                light_the_hovered_link,
            )
                .chain()
                .in_set(HomeSystems::Sync)
                .run_if(any_with_component::<LibraryPanel>)
                .run_if(resource_exists::<HomeGame>),
        )
        // The camera reads the wheel whatever lies under the pointer, so the Library takes it here.
        .configure_sets(
            PostUpdate,
            OrbitCameraMouse.run_if(not(pointer_over_the_library)),
        );
}

fn pointer_over_the_library(
    hover: Option<Res<HoverMap>>,
    panels: Query<(), With<LibraryPanel>>,
    parents: Query<&ChildOf>,
) -> bool {
    hover
        .as_deref()
        .and_then(|hover| hover.get(&PointerId::Mouse))
        .is_some_and(|hits| {
            hits.keys().any(|&hit| {
                panels.contains(hit)
                    || parents
                        .iter_ancestors(hit)
                        .any(|parent| panels.contains(parent))
            })
        })
}

/// Opens the Library, in place of one already open.
fn open_the_library(
    open: On<OpenLibrary>,
    mut commands: Commands,
    panels: Query<Entity, With<LibraryPanel>>,
    pack: Res<HomePack>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
) {
    despawn_library(&mut commands, &panels);
    let card = open.card.clone().or_else(|| first_classic(&pack));
    let look = CardLook {
        theme: &theme,
        text: &look.text,
    };
    spawn_library(&mut commands, &look, LibraryPanel::opened_on(card));
}

fn first_classic(pack: &HomePack) -> Option<String> {
    let pack = pack.0.as_ref().ok()?;
    pack.primers().first().map(|card| card.id.clone())
}

fn despawn_library(commands: &mut Commands, panels: &Query<Entity, With<LibraryPanel>>) {
    for panel in panels {
        commands.entity(panel).despawn();
    }
}

fn close_the_library(
    _activate: On<Activate>,
    panels: Query<Entity, With<LibraryPanel>>,
    mut commands: Commands,
) {
    despawn_library(&mut commands, &panels);
}

/// The panel takes the pointer, so a click on it never reaches the Table below.
fn spawn_library(commands: &mut Commands, look: &CardLook, panel: LibraryPanel) {
    let root = Node {
        position_type: PositionType::Absolute,
        left: Val::Percent(50.0),
        top: Val::Percent(50.0),
        width: Val::Px(LIBRARY_WIDTH_PX),
        max_width: Val::Percent(CARD_MAX_WIDTH_PERCENT),
        height: Val::Percent(LIBRARY_HEIGHT_PERCENT),
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(CARD_GAP_PX),
        padding: UiRect::all(Val::Px(CARD_PAD_PX)),
        ..default()
    };
    commands
        .spawn((
            HomeScene,
            ClosesOnEscape,
            panel,
            widgets::panel_at(root),
            UiTransform::from_translation(Val2::percent(-50.0, -50.0)),
            GlobalZIndex(LIBRARY_Z),
            Draggable("library"),
        ))
        .insert(Pickable::default())
        .observe(despawn_on_escape)
        .with_children(|face| {
            spawn_library_heading(face, look);
            spawn_library_columns(face);
        });
}

fn spawn_library_heading(face: &mut ChildSpawnerCommands, look: &CardLook) {
    let bar = Node {
        align_items: AlignItems::Center,
        column_gap: Val::Px(CARD_GAP_PX),
        flex_shrink: 0.0,
        ..default()
    };
    let gap = Node {
        flex_grow: 1.0,
        ..default()
    };
    face.spawn((WindowHeader, bar)).with_children(|bar| {
        bar.spawn(look.title(look.text.line("library.title"), TITLE_PX));
        bar.spawn(look.quiet(look.text.line("library.place")));
        bar.spawn((gap, Pickable::IGNORE));
        let close = look.text.line("library.close");
        bar.spawn(widgets::button(look.theme, close, CloseLibrary))
            .observe(close_the_library);
    });
}

/// The list on the left and the chosen card's page on the right, each scrolling by itself. The
/// systems fill them.
fn spawn_library_columns(face: &mut ChildSpawnerCommands) {
    let columns = Node {
        flex_grow: 1.0,
        flex_basis: Val::Px(0.0),
        min_height: Val::Px(0.0),
        column_gap: Val::Px(COLUMN_GAP_PX),
        ..default()
    };
    let shelf = Node {
        width: Val::Px(SHELF_WIDTH_PX),
        flex_shrink: 0.0,
        border: UiRect::right(Val::Px(SURFACE_BORDER_PX)),
        padding: UiRect::right(Val::Px(COLUMN_PAD_PX)),
        ..scroll_column()
    };
    let page = Node {
        flex_grow: 1.0,
        flex_basis: Val::Px(0.0),
        min_width: Val::Px(0.0),
        ..scroll_column()
    };
    face.spawn((columns, Pickable::IGNORE))
        .with_children(|columns| {
            columns.spawn((
                LibraryShelf::default(),
                ScrollArea,
                shelf,
                BorderColor::all(UiTheme::PANEL_BORDER),
                Pickable::default(),
            ));
            columns.spawn((
                LibraryPage::default(),
                ScrollArea,
                page,
                Pickable::default(),
            ));
        });
}

fn scroll_column() -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(COLUMN_ROW_GAP_PX),
        overflow: Overflow::scroll_y(),
        ..default()
    }
}

/// Draws the list again when its rows change, as when the question is proved with the Library open.
fn stock_the_shelf(
    mut commands: Commands,
    mut shelves: Query<(Entity, &mut LibraryShelf)>,
    pack: Res<HomePack>,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
) {
    let look = CardLook {
        theme: &theme,
        text: &look.text,
    };
    let wanted = shelf_rows(&pack, &game.sim, look.text);
    for (entity, mut shelf) in &mut shelves {
        if shelf.0 == wanted {
            continue;
        }
        shelf.0.clone_from(&wanted);
        commands
            .entity(entity)
            .despawn_children()
            .with_children(|rows| {
                for row in &wanted {
                    spawn_shelf_row(rows, &look, row);
                }
            });
    }
}

/// The classics, then the proved card; a line in place of what is not there.
fn shelf_rows(pack: &HomePack, sim: &HomeSim, text: &HomeText) -> Vec<ShelfRow> {
    let line = |key| text.line(key).to_owned();
    let Ok(pack) = &pack.0 else {
        return vec![ShelfRow::Note(line("library.no_pack"))];
    };
    let shelved = |card: &Card| ShelfRow::Card(ShelfCard::of(card, sim, text));
    let classics = pack.primers();
    let mut rows = if classics.is_empty() {
        vec![ShelfRow::Note(line("library.no_classics"))]
    } else {
        vec![
            ShelfRow::Note(line("library.hint")),
            ShelfRow::Heading(line("library.classics")),
        ]
    };
    rows.extend(classics.into_iter().map(shelved));
    if let Some(card) = proved_card(sim.ledger()).and_then(|id| pack.card(id)) {
        rows.push(ShelfRow::Heading(line("library.proved")));
        rows.push(shelved(card));
    }
    rows
}

impl ShelfCard {
    fn of(card: &Card, sim: &HomeSim, text: &HomeText) -> Self {
        let founding = card
            .game
            .as_ref()
            .and_then(|game| game.primer_of.as_deref());
        let label = if founding.is_some() {
            "primer_label"
        } else {
            "real_science"
        };
        Self {
            id: card.id.clone(),
            label: text.line(label).to_owned(),
            name: card
                .game
                .as_ref()
                .map_or_else(|| card.id.clone(), |game| game.name.clone()),
            beside: founding.map(|id| beside_line(id, sim, text)),
        }
    }
}

fn beside_line(founding: &str, sim: &HomeSim, text: &HomeText) -> String {
    let name = sim
        .data()
        .entry(founding)
        .map_or(founding, |entry| entry.name.as_str());
    text.line("library.beside").replace("{name}", name)
}

fn spawn_shelf_row(shelf: &mut ChildSpawnerCommands, look: &CardLook, row: &ShelfRow) {
    match row {
        ShelfRow::Heading(words) => {
            shelf.spawn(look.heading(words));
        }
        ShelfRow::Note(words) => spawn_wrapped(shelf, look.quiet(words)),
        ShelfRow::Card(card) => spawn_shelf_card(shelf, look, card),
    }
}

fn spawn_shelf_card(shelf: &mut ChildSpawnerCommands, look: &CardLook, card: &ShelfCard) {
    let node = Node {
        row_gap: Val::Px(SHELF_LINE_GAP_PX),
        padding: SHELF_CARD_PAD,
        ..block()
    };
    shelf
        .spawn((
            Button,
            ShelfItem(card.id.clone()),
            Interactive,
            Skin::Card { chosen: false },
            node,
        ))
        .observe(choose_the_card)
        .with_children(|face| {
            spawn_label_pill(face, look.theme, LabelPillKind::Real, &card.label);
            spawn_wrapped(face, look.body(&card.name));
            if let Some(beside) = &card.beside {
                spawn_wrapped(face, look.quiet(beside));
            }
        });
}

fn choose_the_card(
    activate: On<Activate>,
    items: Query<&ShelfItem>,
    mut panels: Query<&mut LibraryPanel>,
) {
    let Ok(item) = items.get(activate.entity) else {
        return;
    };
    for mut panel in &mut panels {
        panel.turn_to(&item.0);
    }
}

/// The card on the page wears the brass rim on the list.
fn mark_the_chosen_card(panels: Query<&LibraryPanel>, mut items: Query<(&ShelfItem, &mut Skin)>) {
    let Ok(panel) = panels.single() else {
        return;
    };
    for (item, mut skin) in &mut items {
        skin.set_if_neq(Skin::Card {
            chosen: panel.card.as_ref() == Some(&item.0),
        });
    }
}

/// Draws the page again, from its top, when the panel turns to another card.
fn show_the_page(
    mut commands: Commands,
    panels: Query<&LibraryPanel>,
    mut pages: Query<(Entity, &mut LibraryPage, &mut ScrollPosition)>,
    pack: Res<HomePack>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
) {
    let Ok(panel) = panels.single() else {
        return;
    };
    for (entity, mut page, mut scroll) in &mut pages {
        if page.0 == panel.card {
            continue;
        }
        page.0.clone_from(&panel.card);
        *scroll = ScrollPosition::default();
        let mut column = commands.entity(entity);
        column.despawn_children();
        let Some(id) = &panel.card else {
            continue;
        };
        let Some(card) = real_card(&pack, id) else {
            warn!("Home library: the pack has no page for {id}");
            continue;
        };
        info!("{}", opened_line(id));
        let look = CardLook {
            theme: &theme,
            text: &look.text,
        };
        column.with_children(|column| spawn_page(column, &look, card));
    }
}

/// The card `id`, when the pack loaded and holds it with the real half its page is made of.
fn real_card<'a>(pack: &'a HomePack, id: &str) -> Option<&'a Card> {
    let card = pack.0.as_ref().ok()?.card(id)?;
    card.real.is_some().then_some(card)
}

/// The log line the walks read: "Home library: opened <card id>".
fn opened_line(card: &str) -> String {
    format!("Home library: opened {card}")
}

/// `card_page`'s lines in their order, with one heading over the terms and the uses side by side
/// (MOCK Library).
fn spawn_page(column: &mut ChildSpawnerCommands, look: &CardLook, card: &Card) {
    let page = card_page(card, look.text);
    let is_term = |line: &PageLine| matches!(line, PageLine::Term { .. });
    let is_use = |line: &PageLine| matches!(line, PageLine::Use { .. });
    let first_term = page.iter().position(is_term);
    let first_use = page.iter().position(is_use).unwrap_or(page.len());
    let (lines, uses) = page.split_at(first_use);
    for (index, line) in lines.iter().enumerate() {
        if Some(index) == first_term {
            column.spawn(look.heading(look.text.line("heading_terms")));
        }
        spawn_page_line(column, look, line);
    }
    if uses.is_empty() {
        return;
    }
    let row = Node {
        column_gap: Val::Px(CARD_GAP_PX),
        flex_shrink: 0.0,
        ..default()
    };
    column.spawn((row, Pickable::IGNORE)).with_children(|row| {
        for line in uses {
            spawn_page_line(row, look, line);
        }
    });
}

fn spawn_page_line(parent: &mut ChildSpawnerCommands, look: &CardLook, line: &PageLine) {
    match line {
        PageLine::Label { kind, text } => spawn_label_pill(parent, look.theme, *kind, text),
        PageLine::Title(words) => spawn_wrapped(parent, look.title(words, PLAY_NAME_PX)),
        PageLine::Byline(words) | PageLine::Status(words) => {
            spawn_wrapped(parent, look.metadata(words));
        }
        PageLine::Section { heading, body } => spawn_section(parent, look, heading, body),
        PageLine::FoldedAbstract { label, body } => {
            spawn_folded_abstract(parent, look, label, body);
        }
        PageLine::Term { word, meaning } => {
            spawn_wrapped(parent, look.body(&format!("{word}: {meaning}")));
        }
        PageLine::Note(words) | PageLine::Credit(words) => {
            spawn_wrapped(parent, look.quiet(words));
        }
        PageLine::Link(url) => spawn_source_link(parent, look, url),
        PageLine::Rule => spawn_rule(parent),
        PageLine::Bridge(words) => spawn_wrapped(parent, look.body(words)),
        PageLine::Use {
            heading,
            first_use,
            measures,
            weighed,
        } => spawn_use(parent, look, heading, first_use, measures, weighed),
    }
}

/// A column of a page or a list that keeps its height in the scrolling column around it.
fn block() -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        flex_shrink: 0.0,
        ..default()
    }
}

fn spawn_section(parent: &mut ChildSpawnerCommands, look: &CardLook, heading: &str, body: &str) {
    parent
        .spawn((block(), Pickable::IGNORE))
        .with_children(|section| {
            section.spawn(look.heading(heading));
            spawn_wrapped(section, look.body(body));
        });
}

/// The thick line between the real half and the invented one.
fn spawn_rule(parent: &mut ChildSpawnerCommands) {
    let line = Node {
        height: Val::Px(RULE_PX),
        flex_shrink: 0.0,
        ..default()
    };
    parent.spawn((
        line,
        BackgroundColor(UiTheme::SECONDARY_TEXT),
        Pickable::IGNORE,
    ));
}

fn spawn_use(
    row: &mut ChildSpawnerCommands,
    look: &CardLook,
    heading: &str,
    first_use: &str,
    measures: &str,
    weighed: &str,
) {
    let mut node = Node {
        flex_direction: FlexDirection::Column,
        flex_grow: 1.0,
        flex_basis: Val::Px(0.0),
        min_width: Val::Px(0.0),
        row_gap: Val::Px(SHELF_LINE_GAP_PX),
        padding: SHELF_CARD_PAD,
        ..default()
    };
    let raised = surface(&card_spec(false, false), &mut node);
    row.spawn((node, raised, Pickable::IGNORE))
        .with_children(|face| {
            spawn_wrapped(face, look.body(heading));
            spawn_wrapped(face, look.quiet(first_use));
            spawn_wrapped(face, look.metadata(measures));
            spawn_wrapped(face, look.small(weighed, UiFont::Body, UiTheme::ACCENT));
        });
}

/// The fold of the original abstract, closed: its button alone (owner decision 2026-12-11).
fn spawn_folded_abstract(
    parent: &mut ChildSpawnerCommands,
    look: &CardLook,
    label: &str,
    body: &str,
) {
    let fold = Node {
        row_gap: Val::Px(COLUMN_ROW_GAP_PX),
        ..block()
    };
    let button = Node {
        align_self: AlignSelf::FlexStart,
        align_items: AlignItems::Center,
        column_gap: Val::Px(PILL_GAP_PX),
        padding: SHELF_CARD_PAD,
        ..default()
    };
    parent
        .spawn((fold, Pickable::IGNORE))
        .with_children(|fold| {
            fold.spawn((
                Button,
                AbstractToggle(body.to_owned()),
                Interactive,
                Skin::Button(ButtonLook::Slate),
                button,
            ))
            .observe(toggle_the_abstract)
            .with_children(|face| spawn_toggle_face(face, look, &CHEVRON_RIGHT, label));
        });
}

fn spawn_toggle_face(
    face: &mut ChildSpawnerCommands,
    look: &CardLook,
    chevron: &[Segment],
    words: &str,
) {
    spawn_icon(face, StrokeIcon, chevron, UiTheme::PRIMARY_TEXT);
    face.spawn(look.small(words, UiFont::BodyMedium, UiTheme::PRIMARY_TEXT));
}

fn toggle_the_abstract(_activate: On<Activate>, mut panels: Query<&mut LibraryPanel>) {
    for mut panel in &mut panels {
        panel.abstract_open = !panel.abstract_open;
    }
}

/// Brings the fold in line with the panel. The button stays, so it keeps the keyboard focus, and so
/// does the rest of the page with its scroll position.
fn fold_the_abstract(
    mut commands: Commands,
    panels: Query<&LibraryPanel>,
    toggles: Query<(Entity, &AbstractToggle, &ChildOf)>,
    bodies: Query<Entity, With<AbstractBody>>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
) {
    let (Ok(panel), Ok((toggle, abstract_text, fold))) = (panels.single(), toggles.single()) else {
        return;
    };
    let shown = !bodies.is_empty();
    if shown == panel.abstract_open {
        return;
    }
    let look = CardLook {
        theme: &theme,
        text: &look.text,
    };
    let (chevron, key) = if panel.abstract_open {
        (&CHEVRON_DOWN, "hide_original_abstract")
    } else {
        (&CHEVRON_RIGHT, "show_original_abstract")
    };
    commands
        .entity(toggle)
        .despawn_children()
        .with_children(|face| spawn_toggle_face(face, &look, chevron, look.text.line(key)));
    for body in &bodies {
        commands.entity(body).despawn();
    }
    if panel.abstract_open {
        commands
            .spawn((
                ChildOf(fold.parent()),
                AbstractBody,
                look.body(&abstract_text.0),
            ))
            .insert(TextLayout::linebreak(LineBreak::WordBoundary));
    }
}

/// The URL in full as a link, over the word that it opens in the browser.
fn spawn_source_link(parent: &mut ChildSpawnerCommands, look: &CardLook, url: &str) {
    let link = Node {
        align_self: AlignSelf::FlexStart,
        align_items: AlignItems::Center,
        column_gap: Val::Px(PILL_GAP_PX),
        ..default()
    };
    parent
        .spawn((block(), Pickable::IGNORE))
        .with_children(|lines| {
            lines
                .spawn((Button, SourceLink(url.to_owned()), Interactive, link))
                .observe(follow_the_source_link)
                .with_children(|face| {
                    spawn_icon(face, StrokeIcon, &LINK_ARROW, UiTheme::ACCENT);
                    let words = look.small(url, UiFont::Mono, UiTheme::ACCENT);
                    face.spawn(words)
                        .insert(TextLayout::linebreak(LineBreak::WordOrCharacter));
                });
            lines.spawn(look.quiet(look.text.line("opens_in_browser")));
        });
}

/// Follows the link and shows under it why it did not open, in place of an earlier click's reason.
fn follow_the_source_link(
    activate: On<Activate>,
    links: Query<(&SourceLink, &ChildOf)>,
    earlier: Query<Entity, With<LinkError>>,
    playtest: Res<LibraryPlaytest>,
    theme: Res<UiTheme>,
    mut commands: Commands,
) {
    let Ok((link, lines)) = links.get(activate.entity) else {
        return;
    };
    for error in &earlier {
        commands.entity(error).despawn();
    }
    if let Err(error) = follow_link(&link.0, playtest.0) {
        commands
            .spawn((
                ChildOf(lines.parent()),
                LinkError,
                widgets::label(
                    &theme,
                    error,
                    widgets::SMALL_TEXT_PX,
                    UiFont::Body,
                    UiTheme::DANGER,
                ),
            ))
            .insert(TextLayout::linebreak(LineBreak::WordBoundary));
    }
}

/// The source links the pointer has just entered or left.
type NewlyHoveredLinks<'w, 's> =
    Query<'w, 's, (Entity, &'static Hovered), (With<SourceLink>, Changed<Hovered>)>;

/// The link's words and icon take the hover colour with the pointer on them.
fn light_the_hovered_link(
    links: NewlyHoveredLinks,
    children: Query<&Children>,
    mut words: Query<&mut TextColor>,
    mut bars: Query<&mut BackgroundColor, With<IconBar>>,
) {
    for (link, hovered) in &links {
        let ink = if hovered.get() {
            UiTheme::LINK_HOVER
        } else {
            UiTheme::ACCENT
        };
        for part in children.iter_descendants(link) {
            if let Ok(mut colour) = words.get_mut(part) {
                colour.0 = ink;
            }
            if let Ok(mut colour) = bars.get_mut(part) {
                colour.0 = ink;
            }
        }
    }
}

/// A pill saying whether the words beside it are real science or Aetherfall fiction (H51).
#[derive(Component)]
pub(super) struct LabelPill(pub LabelPillKind);

/// The pill's icon, drawn with line segments in the pill's ink.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PillStroke {
    Book,
    Spark,
}

struct PillPaint {
    background: Color,
    ink: Color,
    stroke: PillStroke,
}

impl LabelPill {
    fn paint(&self) -> PillPaint {
        match self.0 {
            LabelPillKind::Real => PillPaint {
                background: UiTheme::REAL_PILL_BG,
                ink: UiTheme::REAL_PILL_TEXT,
                stroke: PillStroke::Book,
            },
            LabelPillKind::Fiction => PillPaint {
                background: UiTheme::FICTION_PILL_BG,
                ink: UiTheme::FICTION_PILL_TEXT,
                stroke: PillStroke::Spark,
            },
        }
    }
}

/// A line from one point of the icon's box to another, in px from its top left corner.
type Segment = [Vec2; 2];

// MOCK TrialLeads' open book: the spine, then the left and the right page.
const BOOK: [Segment; 7] = [
    [Vec2::new(7.0, 3.5), Vec2::new(7.0, 11.8)],
    [Vec2::new(7.0, 3.5), Vec2::new(1.3, 2.6)],
    [Vec2::new(1.3, 2.6), Vec2::new(1.3, 10.9)],
    [Vec2::new(1.3, 10.9), Vec2::new(7.0, 11.8)],
    [Vec2::new(7.0, 3.5), Vec2::new(12.7, 2.6)],
    [Vec2::new(12.7, 2.6), Vec2::new(12.7, 10.9)],
    [Vec2::new(12.7, 10.9), Vec2::new(7.0, 11.8)],
];
// A four-pointed star, clockwise from its top point.
const SPARK: [Segment; 8] = [
    [Vec2::new(7.0, 1.0), Vec2::new(8.5, 5.5)],
    [Vec2::new(8.5, 5.5), Vec2::new(13.0, 7.0)],
    [Vec2::new(13.0, 7.0), Vec2::new(8.5, 8.5)],
    [Vec2::new(8.5, 8.5), Vec2::new(7.0, 13.0)],
    [Vec2::new(7.0, 13.0), Vec2::new(5.5, 8.5)],
    [Vec2::new(5.5, 8.5), Vec2::new(1.0, 7.0)],
    [Vec2::new(1.0, 7.0), Vec2::new(5.5, 5.5)],
    [Vec2::new(5.5, 5.5), Vec2::new(7.0, 1.0)],
];

const CHEVRON_RIGHT: [Segment; 2] = [
    [Vec2::new(5.0, 2.5), Vec2::new(9.5, 7.0)],
    [Vec2::new(9.5, 7.0), Vec2::new(5.0, 11.5)],
];
const CHEVRON_DOWN: [Segment; 2] = [
    [Vec2::new(2.5, 5.0), Vec2::new(7.0, 9.5)],
    [Vec2::new(7.0, 9.5), Vec2::new(11.5, 5.0)],
];
// An arrow leaving an open box: the arrow, then the box.
const LINK_ARROW: [Segment; 7] = [
    [Vec2::new(6.0, 8.0), Vec2::new(12.0, 2.0)],
    [Vec2::new(8.0, 2.0), Vec2::new(12.0, 2.0)],
    [Vec2::new(12.0, 2.0), Vec2::new(12.0, 6.0)],
    [Vec2::new(5.5, 3.5), Vec2::new(2.5, 3.5)],
    [Vec2::new(2.5, 3.5), Vec2::new(2.5, 11.5)],
    [Vec2::new(2.5, 11.5), Vec2::new(10.5, 11.5)],
    [Vec2::new(10.5, 11.5), Vec2::new(10.5, 8.5)],
];

/// A button's or a link's stroke icon.
#[derive(Component)]
struct StrokeIcon;

/// One bar of an icon, drawn in the icon's ink.
#[derive(Component)]
struct IconBar;

impl PillStroke {
    fn segments(self) -> &'static [Segment] {
        match self {
            Self::Book => &BOOK,
            Self::Spark => &SPARK,
        }
    }
}

/// Spawns the pill of `kind` with its icon and `text`. Only the kind chooses the icon and the
/// colours.
pub(super) fn spawn_label_pill(
    parent: &mut ChildSpawnerCommands,
    theme: &UiTheme,
    kind: LabelPillKind,
    text: &str,
) {
    let pill = LabelPill(kind);
    let paint = pill.paint();
    let node = Node {
        align_self: AlignSelf::FlexStart,
        align_items: AlignItems::Center,
        column_gap: Val::Px(PILL_GAP_PX),
        padding: PILL_PAD,
        border_radius: PILL_RADIUS,
        flex_shrink: 0.0,
        ..default()
    };
    parent
        .spawn((
            pill,
            node,
            BackgroundColor(paint.background),
            Pickable::IGNORE,
        ))
        .with_children(|face| {
            spawn_icon(face, paint.stroke, paint.stroke.segments(), paint.ink);
            face.spawn(widgets::label(
                theme,
                text,
                PILL_TEXT_PX,
                UiFont::BodyMedium,
                paint.ink,
            ));
        });
}

/// Spawns the icon that `marker` names, drawn with `segments` in `ink`.
fn spawn_icon(
    face: &mut ChildSpawnerCommands,
    marker: impl Component,
    segments: &[Segment],
    ink: Color,
) {
    let icon = Node {
        width: Val::Px(ICON_PX),
        height: Val::Px(ICON_PX),
        flex_shrink: 0.0,
        ..default()
    };
    face.spawn((marker, icon, Pickable::IGNORE))
        .with_children(|icon| {
            for &segment in segments {
                icon.spawn((
                    IconBar,
                    segment_line(segment),
                    BackgroundColor(ink),
                    Pickable::IGNORE,
                ));
            }
        });
}

/// A thin bar centred on the segment's middle and turned along it. A UI node turns about its own
/// centre, and both angles grow clockwise as y runs down the screen.
fn segment_line([from, to]: Segment) -> (Node, UiTransform) {
    let along = to - from;
    let length = along.length();
    let middle = from.midpoint(to);
    let node = Node {
        position_type: PositionType::Absolute,
        left: Val::Px(middle.x - length / 2.0),
        top: Val::Px(middle.y - STROKE_PX / 2.0),
        width: Val::Px(length),
        height: Val::Px(STROKE_PX),
        ..default()
    };
    let turn = Rot2::radians(along.y.atan2(along.x));
    (node, UiTransform::from_rotation(turn))
}

/// Homes of the question's tests, over `af_home::testkit`.
#[cfg(test)]
pub(crate) mod question_homes {
    use af_cards::{pack::SlicePack, use_row::Area};
    use af_home::{
        command::{HomeAction, Prompt},
        data::HomeData,
        ids::BenchId,
        jobs::JobChoice,
        sim::{HomeSetup, HomeSim},
        testkit::{act, carried, home_with, refusal, run_to_tick, to_covenant},
        time::{dawn_of, dusk_of},
    };
    use af_sim::ids::Faction;

    pub(crate) const SETUP: HomeSetup = HomeSetup {
        age_seed: 1,
        fast_from_start: false,
    };

    /// Day 16 on `pack` after the Say, Bench 1 free. The People covenant leaves the Bench jobs at
    /// their full length.
    pub(crate) fn day16(pack: Option<SlicePack>) -> HomeSim {
        let mut sim = home_with(HomeData::builtin().unwrap(), SETUP, pack);
        to_covenant(&mut sim, Area::People, carried(Faction::Tidewardens));
        sim
    }

    /// Asks about `tag` on Bench 1.
    pub(crate) fn ask(sim: &mut HomeSim, tag: &str) {
        let job = JobChoice::AskQuestion {
            tag: tag.to_owned(),
        };
        let bench = BenchId(0);
        let events = act(sim, HomeAction::Assign { bench, job });
        assert_eq!(refusal(&events), None);
    }

    /// Weather asked on day 16, one step before its Trial at the dawn of day 20.
    pub(crate) fn before_the_trial(pack: SlicePack) -> HomeSim {
        let mut sim = day16(Some(pack));
        ask(&mut sim, "weather");
        run_to_tick(&mut sim, dawn_of(20));
        assert!(!leads_open(&sim));
        sim
    }

    /// The Trial held and its two leads drawn, with their card open.
    pub(crate) fn at_the_trial(pack: SlicePack) -> HomeSim {
        let mut sim = before_the_trial(pack);
        run_to_tick(&mut sim, dawn_of(20) + 1);
        assert!(leads_open(&sim));
        sim
    }

    /// The first lead picked and proved at the dusk of day 25.
    pub(crate) fn after_the_proof(pack: SlicePack) -> HomeSim {
        let mut sim = at_the_trial(pack);
        let card = sim.ledger().question.as_ref().unwrap().leads[0].clone();
        let events = act(&mut sim, HomeAction::PickLead { card });
        assert_eq!(refusal(&events), None);
        run_to_tick(&mut sim, dusk_of(25) + 1);
        assert!(sim.ledger().question.as_ref().unwrap().proved);
        sim
    }

    fn leads_open(sim: &HomeSim) -> bool {
        let prompts = &sim.ledger().prompts;
        prompts
            .iter()
            .any(|prompt| matches!(prompt, Prompt::Leads { .. }))
    }
}

/// What the tests read from a spawned card or pill.
#[cfg(test)]
pub(crate) mod fixtures {
    use super::*;

    /// Registers the module as a launch without flags does.
    pub(crate) fn mount_library(app: &mut App) {
        add_library(app, &crate::args::parse(&[]).unwrap());
    }

    /// `root` and everything under it, depth first in child order.
    pub(crate) fn family(world: &World, root: Entity) -> Vec<Entity> {
        let mut found = vec![root];
        for child in world.get::<Children>(root).into_iter().flatten() {
            found.extend(family(world, *child));
        }
        found
    }

    /// The texts of `root` and everything under it, in the order they show.
    pub(crate) fn texts_below(world: &World, root: Entity) -> Vec<String> {
        family(world, root)
            .into_iter()
            .filter_map(|entity| world.get::<Text>(entity))
            .map(|text| text.0.clone())
            .collect()
    }

    /// `root` holds one pill, of `kind`, saying `words` beside the icon `stroke`, both in the ink
    /// of `(background, ink)`.
    pub(in crate::home) fn assert_pill(
        world: &World,
        root: Entity,
        kind: LabelPillKind,
        words: &str,
        (background, ink): (Color, Color),
        stroke: PillStroke,
    ) {
        let pills: Vec<Entity> = family(world, root)
            .into_iter()
            .filter(|&entity| world.get::<LabelPill>(entity).is_some())
            .collect();
        let [pill] = pills[..] else {
            panic!("expected one pill, found {}", pills.len());
        };
        assert_eq!(world.get::<LabelPill>(pill).unwrap().0, kind);
        assert_eq!(world.get::<BackgroundColor>(pill).unwrap().0, background);

        let parts = family(world, pill);
        let labels: Vec<(&str, Color)> = parts
            .iter()
            .filter_map(|&part| Some((world.get::<Text>(part)?, world.get::<TextColor>(part)?)))
            .map(|(text, colour)| (text.0.as_str(), colour.0))
            .collect();
        assert_eq!(labels, [(words, ink)]);

        let icons: Vec<(Entity, PillStroke)> = parts
            .iter()
            .filter_map(|&part| Some((part, *world.get::<PillStroke>(part)?)))
            .collect();
        let [(icon, shown)] = icons[..] else {
            panic!("expected one icon, found {}", icons.len());
        };
        assert_eq!(shown, stroke);
        assert_segments(world, icon, stroke, ink);
    }

    /// Every segment of the icon is a bar with a size, in the pill's ink.
    fn assert_segments(world: &World, icon: Entity, stroke: PillStroke, ink: Color) {
        let lines = world.get::<Children>(icon).expect("the icon's segments");
        assert_eq!(lines.len(), stroke.segments().len());
        for &line in lines {
            assert_eq!(world.get::<BackgroundColor>(line).unwrap().0, ink);
            let node = world.get::<Node>(line).unwrap();
            for side in [node.width, node.height] {
                assert!(matches!(side, Val::Px(px) if px > 0.0), "{side:?}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use af_cards::{pack::SlicePack, testkit::test_pack};
    use af_home::{ids::BenchId, testkit::act, time::dawn_of};
    use bevy::ecs::system::RunSystemOnce;

    use super::{
        fixtures::{assert_pill, family, mount_library, texts_below},
        question_homes::{at_the_trial, before_the_trial},
        *,
    };
    use crate::{
        home::{
            driver::{HomePack, HomeSpeed},
            home_app_mounting, reach_tick,
        },
        tests::tap,
        widgets::ui_fixtures::{header_of, window_named},
    };

    const DEFAULT_LINE: &str =
        "If neither is pressed by the next dawn, the first lead (Lead 1) is taken.";

    fn leads_app(sim: HomeSim) -> App {
        let mut app = home_app_mounting(sim, mount_library);
        app.insert_resource(HomePack(Ok(test_pack())));
        app.update();
        app
    }

    fn game(app: &App) -> &HomeGame {
        app.world().resource::<HomeGame>()
    }

    fn question(app: &App) -> &QuestionJob {
        game(app).sim.ledger().question.as_ref().unwrap()
    }

    fn cards(app: &mut App) -> Vec<Entity> {
        let world = app.world_mut();
        let mut cards = world.query_filtered::<Entity, With<LeadsCard>>();
        cards.iter(world).collect()
    }

    fn the_card(app: &mut App) -> Entity {
        let cards = cards(app);
        assert_eq!(cards.len(), 1, "one leads card");
        cards[0]
    }

    fn card_words(app: &mut App) -> Vec<String> {
        let card = the_card(app);
        texts_below(app.world(), card)
    }

    /// The Pick buttons in the order of their columns, with the lead each picks.
    fn pick_buttons(app: &mut App) -> Vec<(Entity, String)> {
        let card = the_card(app);
        let world = app.world();
        family(world, card)
            .into_iter()
            .filter_map(|entity| Some((entity, world.get::<PickButton>(entity)?.0.clone())))
            .collect()
    }

    fn close_button(app: &mut App) -> Option<Entity> {
        let world = app.world_mut();
        let mut buttons = world.query_filtered::<Entity, With<CloseLeads>>();
        buttons.iter(world).next()
    }

    fn activate(app: &mut App, entity: Entity) {
        app.world_mut().trigger(Activate { entity });
    }

    /// Enough frames for the held apply, at 20 Hz, and for the card to follow it.
    fn settle(app: &mut App) {
        for _ in 0..3 {
            app.update();
        }
    }

    fn click_hall(app: &mut App, bench: BenchId) {
        *app.world_mut().resource_mut::<HomeSelection>() = HomeSelection {
            benches: vec![bench],
            place: Some(Place::BenchHall(bench)),
        };
        app.update();
    }

    /// The test pack without the card `id`.
    fn pack_without(id: &str) -> SlicePack {
        let mut pack = test_pack();
        pack.cards.retain(|card| card.id != id);
        pack
    }

    #[test]
    fn the_leads_card_moves_by_its_title() {
        let mut app = leads_app(at_the_trial(test_pack()));
        let card = the_card(&mut app);
        assert_eq!(window_named(&mut app, "leads"), card);
        let header = header_of(&mut app, card);
        let title = app.world().resource::<HomeLook>().text.line("leads_title");
        assert_eq!(app.world().get::<Text>(header).unwrap().0, title);
    }

    #[test]
    fn the_leads_prompt_pauses_the_home_clock() {
        let mut app = leads_app(before_the_trial(test_pack()));
        assert!(cards(&mut app).is_empty());
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;

        reach_tick(&mut app, dawn_of(20) + 1);
        app.update();
        assert_eq!(game(&app).speed, HomeSpeed::Paused);
        the_card(&mut app);
    }

    #[test]
    fn the_leads_line_names_both_leads_in_drawn_order() {
        let sim = at_the_trial(test_pack());
        let question = sim.ledger().question.as_ref().unwrap();
        let [first, second] = &question.leads[..] else {
            panic!("two leads, not {:?}", question.leads);
        };
        assert_eq!(
            leads_line(question),
            format!("Home leads: {first} {second}")
        );
    }

    #[test]
    fn the_leads_card_shows_two_real_science_leads_with_pick_buttons() {
        let mut app = leads_app(at_the_trial(test_pack()));
        let words = card_words(&mut app);
        assert_eq!(
            words[..4],
            [
                "The Trial",
                "Ask a question: weather",
                "Your Bench turned up two real findings. Pick one to follow; it is proved when the job ends.",
                "Bench 1, bench-day 5 of 10",
            ]
        );
        assert_eq!(words.last().unwrap(), DEFAULT_LINE);
        assert!(close_button(&mut app).is_none());

        let leads = question(&app).leads.clone();
        let buttons = pick_buttons(&mut app);
        let picks: Vec<&String> = buttons.iter().map(|(_, id)| id).collect();
        assert_eq!(picks, leads.iter().collect::<Vec<_>>());
        for ((button, id), heading) in buttons.iter().zip(["Lead 1 (first drawn)", "Lead 2"]) {
            let column = app.world().get::<ChildOf>(*button).unwrap().parent();
            assert_pill(
                app.world(),
                column,
                LabelPillKind::Real,
                "Real science",
                (UiTheme::REAL_PILL_BG, UiTheme::REAL_PILL_TEXT),
                PillStroke::Book,
            );
            let pack = test_pack();
            let view = lead_view(pack.card(id).unwrap(), &HomeText::builtin().unwrap()).unwrap();
            let pick = format!("Pick {}", view.name);
            assert_eq!(
                texts_below(app.world(), column),
                [
                    heading,
                    "Real science",
                    &view.name,
                    &view.tags.join(", "),
                    &view.text,
                    &pick
                ]
            );
        }
    }

    #[test]
    fn after_the_pick_the_card_shows_the_pick_and_close_dismisses() {
        let mut app = leads_app(at_the_trial(test_pack()));
        let buttons = pick_buttons(&mut app);
        let (second, id) = buttons[1].clone();
        activate(&mut app, second);
        activate(&mut app, buttons[0].0);
        assert_eq!(
            game(&app).outbox,
            [HomeAction::PickLead { card: id.clone() }],
            "one pick is sent"
        );
        settle(&mut app);
        assert_eq!(question(&app).pick.as_ref(), Some(&id));
        assert!(pick_buttons(&mut app).is_empty());
        let words = card_words(&mut app);
        let picked = format!("Picked: {}", play_name(&id, Some(&test_pack())));
        assert!(words.contains(&picked), "{picked:?} in {words:?}");
        assert!(!words.iter().any(|line| line == DEFAULT_LINE));

        let close = close_button(&mut app).expect("Close after the pick");
        activate(&mut app, close);
        activate(&mut app, close);
        let project = question(&app).project;
        assert_eq!(
            game(&app).outbox,
            [HomeAction::Dismiss(Prompt::Leads { project })]
        );
        settle(&mut app);
        assert!(cards(&mut app).is_empty());
    }

    #[test]
    fn escape_puts_the_card_aside_and_a_click_on_its_hall_brings_it_back() {
        let mut app = leads_app(at_the_trial(test_pack()));
        tap(&mut app, KeyCode::Escape);
        assert!(cards(&mut app).is_empty());
        assert!(game(&app).outbox.is_empty());

        click_hall(&mut app, BenchId(1));
        assert!(cards(&mut app).is_empty(), "the question runs on Bench 1");
        click_hall(&mut app, BenchId(0));
        the_card(&mut app);
    }

    fn open_the_library_over(app: &mut App) {
        app.world_mut().trigger(OpenLibrary { card: None });
        app.update();
        assert!(library_is_open(app));
    }

    fn library_is_open(app: &mut App) -> bool {
        let world = app.world_mut();
        let mut panels = world.query_filtered::<(), With<LibraryPanel>>();
        panels.iter(world).next().is_some()
    }

    #[test]
    fn escape_puts_leads_brought_back_over_the_library_aside_first() {
        let mut app = leads_app(at_the_trial(test_pack()));
        tap(&mut app, KeyCode::Escape);
        open_the_library_over(&mut app);
        click_hall(&mut app, BenchId(0));
        the_card(&mut app);

        tap(&mut app, KeyCode::Escape);
        assert!(cards(&mut app).is_empty());
        assert!(library_is_open(&mut app));

        tap(&mut app, KeyCode::Escape);
        assert!(!library_is_open(&mut app));
    }

    #[test]
    fn leads_rewritten_under_the_library_stay_behind_it_for_escape() {
        let mut app = leads_app(at_the_trial(test_pack()));
        open_the_library_over(&mut app);
        let (pick, _) = pick_buttons(&mut app).remove(0);
        activate(&mut app, pick);
        settle(&mut app);
        assert!(close_button(&mut app).is_some(), "the card shows the pick");

        tap(&mut app, KeyCode::Escape);
        assert!(!library_is_open(&mut app));
        the_card(&mut app);

        tap(&mut app, KeyCode::Escape);
        assert!(cards(&mut app).is_empty());
    }

    #[test]
    fn any_hall_brings_the_card_of_a_stopped_question_back() {
        let mut sim = at_the_trial(test_pack());
        act(&mut sim, HomeAction::Stop { bench: BenchId(0) });
        let mut app = leads_app(sim);
        let progress = "Paused, bench-day 5 of 10";
        assert!(card_words(&mut app).iter().any(|line| line == progress));

        tap(&mut app, KeyCode::Escape);
        click_hall(&mut app, BenchId(1));
        the_card(&mut app);
    }

    #[test]
    fn a_lead_the_pack_lacks_shows_its_id_and_says_so() {
        let drawn = at_the_trial(test_pack());
        let question = drawn.ledger().question.as_ref().unwrap();
        let project = &drawn.ledger().projects[&question.project];
        let text = HomeText::builtin().unwrap();
        let missing = question.leads[0].clone();
        // The stamp check refuses such a home, so the card is made on another home's pack.
        let other = question_homes::day16(Some(pack_without(&missing)));
        let card = LeadsCard::of(&other, question, project, &text);
        assert!(card.leads[0].view.is_none());
        assert!(card.leads[1].view.is_some());

        let mut app = leads_app(question_homes::day16(Some(test_pack())));
        app.world_mut()
            .run_system_once(
                move |mut commands: Commands, theme: Res<UiTheme>, look: Res<HomeLook>| {
                    let look = CardLook {
                        theme: &theme,
                        text: &look.text,
                    };
                    spawn_leads_card(&mut commands, &look, card.clone());
                },
            )
            .unwrap();
        let (button, id) = pick_buttons(&mut app).remove(0);
        assert_eq!(id, missing);
        let column = app.world().get::<ChildOf>(button).unwrap().parent();
        assert_eq!(
            texts_below(app.world(), column),
            [
                "Lead 1 (first drawn)",
                &missing,
                "not in this pack",
                &format!("Pick {missing}")
            ]
        );
    }

    #[test]
    fn an_icons_segments_run_between_their_points() {
        let icons = [
            &BOOK[..],
            &SPARK,
            &CHEVRON_RIGHT,
            &CHEVRON_DOWN,
            &LINK_ARROW,
        ];
        for segment in &icons.concat() {
            let [from, to] = *segment;
            let (node, transform) = segment_line(*segment);
            let (Val::Px(left), Val::Px(top), Val::Px(width)) = (node.left, node.top, node.width)
            else {
                panic!("a segment is placed in px");
            };
            let middle = Vec2::new(left + width / 2.0, top + STROKE_PX / 2.0);
            let reach = transform.rotation * Vec2::new(width / 2.0, 0.0);
            assert!((middle - reach).distance(from) < 0.01, "{segment:?}");
            assert!((middle + reach).distance(to) < 0.01, "{segment:?}");
        }
    }
}

#[cfg(test)]
mod panel_tests {
    use af_cards::{pack::SlicePack, testkit::test_pack};
    use af_home::{data::HomeData, testkit::home_with};
    use bevy::{
        camera::NormalizedRenderTarget,
        input::{
            mouse::{MouseScrollUnit, MouseWheel},
            touch::TouchPhase,
        },
        picking::{
            backend::HitData,
            events::{Pointer, PointerScroll},
            pointer::Location,
        },
        ui_widgets::ScrollAreaPlugin,
        window::WindowRef,
    };
    use gt_camera::OrbitCamera;

    use super::{
        fixtures::{assert_pill, family, mount_library, texts_below},
        question_homes::{SETUP, after_the_proof, at_the_trial},
        *,
    };
    use crate::{
        home::{
            browser::launches,
            home_app_mounting,
            hud::{ProvedLineButton, add_hud},
            live_home_app,
        },
        tests::{Scratch, tap},
        widgets::ui_fixtures::{header_of, window_named},
    };

    const CLASSIC: &str = "Real science: a classic on a related question";
    const ABSTRACT: &str = "Fixture abstract $alpha$.";
    const SHOW: &str = "Show the original abstract";
    const HIDE: &str = "Hide the original abstract";
    const REAL_COLOURS: (Color, Color) = (UiTheme::REAL_PILL_BG, UiTheme::REAL_PILL_TEXT);

    fn day_one() -> HomeSim {
        home_with(HomeData::builtin().unwrap(), SETUP, Some(test_pack()))
    }

    fn library_app(sim: HomeSim) -> App {
        app_on_the_test_pack(sim, mount_library)
    }

    fn app_on_the_test_pack(sim: HomeSim, mount: impl FnOnce(&mut App)) -> App {
        let mut app = home_app_mounting(sim, mount);
        app.insert_resource(HomePack(Ok(test_pack())));
        app.update();
        app
    }

    fn proved_id(app: &App) -> String {
        let ledger = app.world().resource::<HomeGame>().sim.ledger();
        proved_card(ledger).expect("a proved card").to_owned()
    }

    fn open_on(app: &mut App, card: Option<&str>) {
        app.world_mut().trigger(OpenLibrary {
            card: card.map(str::to_owned),
        });
        app.world_mut().flush();
        app.update();
    }

    fn open_on_the_proved_card(app: &mut App) -> String {
        let id = proved_id(app);
        open_on(app, Some(&id));
        id
    }

    fn click(app: &mut App, entity: Entity) {
        app.world_mut().trigger(Activate { entity });
        app.world_mut().flush();
        app.update();
    }

    fn all<C: Component>(app: &mut App) -> Vec<Entity> {
        let world = app.world_mut();
        let mut found = world.query_filtered::<Entity, With<C>>();
        found.iter(world).collect()
    }

    fn only<C: Component>(app: &mut App) -> Entity {
        let found = all::<C>(app);
        let [entity] = found[..] else {
            panic!("expected one entity, found {}", found.len());
        };
        entity
    }

    fn words<C: Component>(app: &mut App) -> Vec<String> {
        let root = only::<C>(app);
        texts_below(app.world(), root)
    }

    /// The list's cards from the top, with their ids.
    fn shelf_items(app: &mut App) -> Vec<(Entity, String)> {
        let shelf = only::<LibraryShelf>(app);
        let world = app.world();
        family(world, shelf)
            .into_iter()
            .filter_map(|entity| Some((entity, world.get::<ShelfItem>(entity)?.0.clone())))
            .collect()
    }

    fn choose(app: &mut App, id: &str) {
        let items = shelf_items(app);
        let (item, _) = items.iter().find(|(_, shelved)| shelved == id).unwrap();
        click(app, *item);
    }

    fn click_the_toggle(app: &mut App) {
        let toggle = only::<AbstractToggle>(app);
        click(app, toggle);
    }

    fn shown_card(app: &mut App) -> Option<String> {
        let panel = only::<LibraryPanel>(app);
        let panel = app.world().get::<LibraryPanel>(panel).unwrap();
        panel.card.clone()
    }

    fn page_pills(app: &mut App) -> Vec<Entity> {
        let page = only::<LibraryPage>(app);
        let world = app.world();
        family(world, page)
            .into_iter()
            .filter(|&entity| world.get::<LabelPill>(entity).is_some())
            .collect()
    }

    /// The words of a page with its abstract folded. The test pack's cards have one term each.
    fn folded_page_words(pack: &SlicePack, id: &str) -> Vec<String> {
        let text = HomeText::builtin().unwrap();
        let page = card_page(pack.card(id).unwrap(), &text);
        page.into_iter().flat_map(line_words).collect()
    }

    fn line_words(line: PageLine) -> Vec<String> {
        match line {
            PageLine::Label { text: words, .. }
            | PageLine::FoldedAbstract { label: words, .. }
            | PageLine::Title(words)
            | PageLine::Byline(words)
            | PageLine::Status(words)
            | PageLine::Note(words)
            | PageLine::Credit(words)
            | PageLine::Bridge(words) => vec![words],
            PageLine::Section { heading, body } => vec![heading, body],
            PageLine::Term { word, meaning } => {
                vec!["Terms".to_owned(), format!("{word}: {meaning}")]
            }
            PageLine::Link(url) => vec![url, "opens in your browser".to_owned()],
            PageLine::Rule => Vec::new(),
            PageLine::Use {
                heading,
                first_use,
                measures,
                weighed,
            } => vec![heading, first_use, measures, weighed],
        }
    }

    #[test]
    fn the_library_lists_the_primers_from_the_first_minute() {
        let scratch = Scratch::new("library-first-minute");
        let mut app = live_home_app(&scratch, |_| {});
        app.insert_resource(HomePack(Ok(test_pack())));
        let marker = only::<LibraryMarker>(&mut app);
        assert_eq!(texts_below(app.world(), marker), ["Library"]);
        click(&mut app, marker);

        let pack = test_pack();
        assert_eq!(
            words::<LibraryShelf>(&mut app),
            [
                "Pick a card to read it on the right.",
                "Classics",
                CLASSIC,
                play_name("test:p1", Some(&pack)),
                "beside The Count",
                CLASSIC,
                play_name("test:p2", Some(&pack)),
                "beside Storm Hold",
            ]
        );
        let items = shelf_items(&mut app);
        assert_eq!(items.len(), 2);
        for (item, _) in items {
            assert_pill(
                app.world(),
                item,
                LabelPillKind::Real,
                CLASSIC,
                REAL_COLOURS,
                PillStroke::Book,
            );
        }
        assert_eq!(shown_card(&mut app).as_deref(), Some("test:p1"));
    }

    #[test]
    fn the_proved_card_is_shelved_and_its_page_runs_in_order() {
        let mut app = library_app(after_the_proof(test_pack()));
        let id = open_on_the_proved_card(&mut app);

        let pack = test_pack();
        let shelf = words::<LibraryShelf>(&mut app);
        let name = play_name(&id, Some(&pack));
        assert_eq!(shelf[shelf.len() - 3..], ["Proved", "Real science", name]);
        let (item, last) = shelf_items(&mut app).pop().unwrap();
        assert_eq!(last, id);
        assert_pill(
            app.world(),
            item,
            LabelPillKind::Real,
            "Real science",
            REAL_COLOURS,
            PillStroke::Book,
        );

        let page = words::<LibraryPage>(&mut app);
        assert_eq!(page, folded_page_words(&pack, &id));
        assert!(!page.iter().any(|line| line == ABSTRACT));
        let unweighed = page.iter().filter(|line| *line == "not yet weighed");
        assert_eq!(unweighed.count(), 3);
    }

    #[test]
    fn the_library_page_renders_typed_real_and_fiction_pills() {
        let mut app = library_app(after_the_proof(test_pack()));
        open_on_the_proved_card(&mut app);
        let [real, fiction] = page_pills(&mut app)[..] else {
            panic!("a Real and a Fiction pill");
        };
        assert_pill(
            app.world(),
            real,
            LabelPillKind::Real,
            "Real science",
            REAL_COLOURS,
            PillStroke::Book,
        );
        assert_pill(
            app.world(),
            fiction,
            LabelPillKind::Fiction,
            "In Aetherfall (invented)",
            (UiTheme::FICTION_PILL_BG, UiTheme::FICTION_PILL_TEXT),
            PillStroke::Spark,
        );
        let page = only::<LibraryPage>(&mut app);
        let world = app.world();
        let lines: Vec<Entity> = world.get::<Children>(page).unwrap().iter().collect();
        let rule = lines
            .iter()
            .position(|&line| world.get::<Node>(line).unwrap().height == Val::Px(RULE_PX))
            .expect("the rule");
        assert!(lines[..rule].contains(&real));
        assert!(lines[rule..].contains(&fiction));

        choose(&mut app, "test:p2");
        let [classic] = page_pills(&mut app)[..] else {
            panic!("a classic has one pill");
        };
        assert_pill(
            app.world(),
            classic,
            LabelPillKind::Real,
            CLASSIC,
            REAL_COLOURS,
            PillStroke::Book,
        );
    }

    #[test]
    fn original_abstract_is_folded_and_resets_on_card_change() {
        let mut app = library_app(after_the_proof(test_pack()));
        let id = open_on_the_proved_card(&mut app);
        let folded = words::<LibraryPage>(&mut app);
        let pack = test_pack();
        let card = pack.card(&id).unwrap();
        for line in [
            "What was known",
            "What was found",
            "Why it matters",
            SHOW,
            "arXiv ID",
            &card.prov.source_id,
            "Paper licence",
            card.prov.paper_licence_url.as_deref().unwrap(),
        ] {
            assert!(folded.iter().any(|shown| shown == line), "{line:?}");
        }
        assert!(!folded.iter().any(|line| line == ABSTRACT));

        let page = only::<LibraryPage>(&mut app);
        let read_to = ScrollPosition(Vec2::new(0.0, 40.0));
        app.world_mut().entity_mut(page).insert(read_to);
        click_the_toggle(&mut app);
        let mut unfolded = folded.clone();
        let toggle = folded.iter().position(|line| line == SHOW).unwrap();
        unfolded.splice(toggle..=toggle, [HIDE.to_owned(), ABSTRACT.to_owned()]);
        assert_eq!(words::<LibraryPage>(&mut app), unfolded);
        app.update();
        assert_eq!(
            words::<LibraryPage>(&mut app),
            unfolded,
            "no update folds it"
        );
        click_the_toggle(&mut app);
        assert_eq!(words::<LibraryPage>(&mut app), folded);
        let scroll = app.world().get::<ScrollPosition>(page).unwrap();
        assert_eq!(scroll.y, 40.0, "the fold leaves the scroll where it was");

        click_the_toggle(&mut app);
        choose(&mut app, "test:p1");
        assert!(all::<AbstractToggle>(&mut app).is_empty());
        let scroll = app.world().get::<ScrollPosition>(page).unwrap();
        assert_eq!(scroll.y, 0.0, "another card starts at its top");
        choose(&mut app, &id);
        assert_eq!(words::<LibraryPage>(&mut app), folded);

        click_the_toggle(&mut app);
        open_on(&mut app, Some(&id));
        assert_eq!(words::<LibraryPage>(&mut app), folded);
    }

    #[test]
    fn a_link_click_under_agent_playtest_opens_nothing() {
        let mut flags = crate::args::parse(&[]).unwrap();
        flags.agent_playtest = true;
        let mut app = app_on_the_test_pack(day_one(), |app| add_library(app, &flags));
        open_on(&mut app, None);
        let link = only::<SourceLink>(&mut app);
        let url = app.world().get::<SourceLink>(link).unwrap().0.clone();
        assert!(url.starts_with("https://arxiv.org/abs/"), "{url}");

        // No unit test reads the "Home link: <url>" log line; the walk
        // `tools/walk_home_question.sh` requires it.
        click(&mut app, link);
        assert!(launches().is_empty());
        assert!(all::<LinkError>(&mut app).is_empty());
    }

    #[test]
    fn a_link_the_browser_refuses_says_why_under_it_once() {
        let mut pack = test_pack();
        for card in &mut pack.cards {
            card.real.as_mut().unwrap().source_url = "http://example.org/1".to_owned();
        }
        let mut app = library_app(day_one());
        app.insert_resource(HomePack(Ok(pack)));
        open_on(&mut app, None);
        let link = only::<SourceLink>(&mut app);
        click(&mut app, link);
        click(&mut app, link);

        let error = only::<LinkError>(&mut app);
        let world = app.world();
        assert_eq!(
            world.get::<Text>(error).unwrap().0,
            "http://example.org/1: not an https link"
        );
        assert_eq!(
            world.get::<ChildOf>(error).unwrap().parent(),
            world.get::<ChildOf>(link).unwrap().parent()
        );
        assert!(launches().is_empty());
    }

    #[test]
    fn a_hovered_link_takes_the_hover_colour() {
        let mut app = library_app(day_one());
        open_on(&mut app, None);
        let link = only::<SourceLink>(&mut app);
        for (hovered, ink) in [(true, UiTheme::LINK_HOVER), (false, UiTheme::ACCENT)] {
            app.world_mut().entity_mut(link).insert(Hovered(hovered));
            app.update();
            let world = app.world();
            let parts = family(world, link);
            let bars = parts
                .iter()
                .filter(|&&part| world.get::<IconBar>(part).is_some());
            let mut inks: Vec<Color> = bars
                .map(|&bar| world.get::<BackgroundColor>(bar).unwrap().0)
                .collect();
            assert_eq!(inks.len(), LINK_ARROW.len());
            inks.extend(
                parts
                    .iter()
                    .filter_map(|&part| Some(world.get::<TextColor>(part)?.0)),
            );
            assert!(inks.iter().all(|&shown| shown == ink), "{inks:?}");
        }
    }

    #[test]
    fn the_board_shows_the_proved_line_and_opens_the_library_on_it() {
        let mount = |app: &mut App| {
            add_hud(app);
            mount_library(app);
        };
        let mut unproved = app_on_the_test_pack(at_the_trial(test_pack()), mount);
        assert!(all::<ProvedLineButton>(&mut unproved).is_empty());

        let mut app = app_on_the_test_pack(after_the_proof(test_pack()), mount);
        let id = proved_id(&app);
        let name = play_name(&id, Some(&test_pack())).to_owned();
        assert_eq!(
            words::<ProvedLineButton>(&mut app),
            [format!(
                "Proved: {name}. Real science, shelved in the Library."
            )]
        );
        let line = only::<ProvedLineButton>(&mut app);
        click(&mut app, line);
        assert_eq!(shown_card(&mut app), Some(id));
        assert!(words::<LibraryPage>(&mut app).contains(&"Real science".to_owned()));
    }

    #[test]
    fn a_library_with_no_pack_shows_the_empty_line() {
        let mut app = library_app(day_one());
        app.insert_resource(HomePack(Err("cards.ron: no such file".to_owned())));
        open_on(&mut app, None);
        assert_eq!(
            words::<LibraryShelf>(&mut app),
            ["The science pack did not load."]
        );
        assert!(all::<ShelfItem>(&mut app).is_empty());
        assert!(words::<LibraryPage>(&mut app).is_empty());
    }

    #[test]
    fn a_pack_with_no_classics_says_so() {
        let mut pack = test_pack();
        pack.cards
            .retain(|card| card.game.as_ref().unwrap().primer_of.is_none());
        let mut app = library_app(day_one());
        app.insert_resource(HomePack(Ok(pack)));
        open_on(&mut app, None);
        assert_eq!(
            words::<LibraryShelf>(&mut app),
            ["No classics in this pack."]
        );
        assert!(all::<ShelfItem>(&mut app).is_empty());
    }

    #[test]
    fn the_chosen_card_wears_the_rim_and_close_or_escape_closes_the_library_alone() {
        let mut app = library_app(at_the_trial(test_pack()));
        open_on(&mut app, None);
        choose(&mut app, "test:p2");
        assert_eq!(shown_card(&mut app).as_deref(), Some("test:p2"));
        for (item, id) in shelf_items(&mut app) {
            let chosen = id == "test:p2";
            let skin = app.world().get::<Skin>(item);
            assert!(skin == Some(&Skin::Card { chosen }), "{id}");
        }
        let close = only::<CloseLibrary>(&mut app);
        click(&mut app, close);
        assert!(all::<LibraryPanel>(&mut app).is_empty());

        open_on(&mut app, None);
        tap(&mut app, KeyCode::Escape);
        assert!(all::<LibraryPanel>(&mut app).is_empty());
        only::<LeadsCard>(&mut app);
    }

    #[test]
    fn the_opened_line_names_the_card() {
        assert_eq!(opened_line("test:p1"), "Home library: opened test:p1");
    }

    fn mouse_hit() -> HitData {
        HitData::new(Entity::PLACEHOLDER, 0.0, None, None)
    }

    /// The wheel as the app gets it: the camera's message and picking's event on `under`.
    fn wheel_over(app: &mut App, window: Entity, under: Entity, lines: f32) {
        app.world_mut().write_message(MouseWheel {
            unit: MouseScrollUnit::Line,
            x: 0.0,
            y: lines,
            window,
            phase: TouchPhase::Moved,
        });
        let mut hover = app.world_mut().resource_mut::<HoverMap>();
        hover.insert(
            PointerId::Mouse,
            [(under, mouse_hit())].into_iter().collect(),
        );
        let target = WindowRef::Entity(window).normalize(None).unwrap();
        let location = Location {
            target: NormalizedRenderTarget::Window(target),
            position: Vec2::ZERO,
        };
        app.world_mut().trigger(PointerScroll {
            entity: under,
            pointer: Pointer::new(PointerId::Mouse, location),
            unit: MouseScrollUnit::Line,
            x: 0.0,
            y: lines,
            hit: mouse_hit(),
            phase: TouchPhase::Moved,
        });
        app.update();
    }

    fn camera_distance(app: &mut App) -> f32 {
        let world = app.world_mut();
        let mut cameras = world.query::<&OrbitCamera>();
        cameras.single(world).unwrap().0.distance
    }

    #[test]
    fn the_library_moves_by_its_title_bar() {
        let mut app = library_app(day_one());
        open_on(&mut app, None);
        let panel = only::<LibraryPanel>(&mut app);
        assert_eq!(window_named(&mut app, "library"), panel);
        let close = only::<CloseLibrary>(&mut app);
        let header = header_of(&mut app, panel);
        assert_eq!(app.world().get::<ChildOf>(close).unwrap().parent(), header);
    }

    #[test]
    fn the_wheel_scrolls_the_page_and_not_the_camera() {
        let scratch = Scratch::new("library-wheel");
        let mut app = live_home_app(&scratch, |app| {
            app.add_plugins(ScrollAreaPlugin)
                .init_resource::<HoverMap>();
        });
        app.insert_resource(HomePack(Ok(test_pack())));
        // A pointer event that nothing stops bubbles up to its window and ends at the `Window`.
        let window = app.world_mut().spawn(Window::default()).id();
        open_on(&mut app, None);
        let page = only::<LibraryPage>(&mut app);
        // The headless app lays out no UI, so the page gets its size here.
        app.world_mut().entity_mut(page).insert(ComputedNode {
            size: Vec2::new(800.0, 500.0),
            content_size: Vec2::new(800.0, 900.0),
            inverse_scale_factor: 1.0,
            ..default()
        });
        let line = app.world().get::<Children>(page).unwrap()[0];

        let before = camera_distance(&mut app);
        wheel_over(&mut app, window, line, -1.0);
        assert!(app.world().get::<ScrollPosition>(page).unwrap().y > 0.0);
        assert_eq!(camera_distance(&mut app), before);

        wheel_over(&mut app, window, window, 1.0);
        assert!(
            camera_distance(&mut app) < before,
            "off the Library the wheel zooms as before"
        );
    }
}
