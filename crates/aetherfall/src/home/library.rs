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

mod abstract_display;

use af_cards::card::Card;
use af_home::{
    command::{HomeAction, Prompt},
    data::HomeData,
    ledger::{Ledger, Project},
    question::QuestionJob,
    sim::HomeSim,
};
use bevy::{
    picking::hover::Hovered,
    prelude::*,
    ui_widgets::{Activate, Button, ScrollArea},
};

use super::{
    HomeScene, HomeSystems,
    browser::follow_link,
    cards::{action_section, card_body},
    driver::{HomeGame, HomeLook, HomePack},
    escape::{ClosesOnEscape, EscapePressed, despawn_on_escape},
    hud_model::proved_card,
    input::ShelfTool,
    layout::Place,
    pick::HomeSelection,
    reading::{LabelPillKind, LeadView, PageLine, card_page, lead_view},
    text::{HomeText, bench_title, play_name, question_label},
    ui_toggle::{HoldsTheClock, OpenInFull, WindowButtonsSlot},
};
use crate::{
    AppState,
    args::Flags,
    ui_feedback::{Interactive, Skin},
    ui_theme::{
        ACTION_GAP_PX, BADGE_ICON_PX as ICON_PX, CARD_INSET_PX, DIALOG_INSET_PX, FirstLine,
        SECTION_GAP_PX, SURFACE_BORDER_PX, TITLE_TEXT_GAP_PX, UiTheme, whole_rows,
    },
    widgets::{self, BadgeForm, Draggable, TextStyle, WindowHeader},
};

const LEADS_WINDOW: Draggable = Draggable("leads");
const LIBRARY_WINDOW: Draggable = Draggable("library");

// The Trial dialog and the gap between its two leads.
const CARD_WIDTH_PX: f32 = 960.0;
const DIALOG_MAX_PERCENT: f32 = 96.0;
const COLUMN_GAP_PX: f32 = 20.0;
// The home cards' height in the stack, above the HUD panels and the key hint chip.
const CARD_Z: i32 = 10;

// Look values from MOCK Library, with the list wide enough for the classics' pill on one line. The
// Library covers the leads card when both are open.
const LIBRARY_WIDTH_PX: f32 = 1300.0;
const LIBRARY_HEIGHT_PERCENT: f32 = 86.0;
const LIBRARY_Z: i32 = CARD_Z + 1;
const SHELF_WIDTH_PX: f32 = 360.0;
const RULE_PX: f32 = 2.0;

const PILL_GAP_PX: f32 = 5.0;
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
/// shows the card again, in full. The click that places a shelf disarms the shelf tool; it selects nothing,
/// so it does not count.
fn show_the_leads_again_on_a_hall_click(
    selection: Res<HomeSelection>,
    tool: Res<ShelfTool>,
    game: Res<HomeGame>,
    mut view: ResMut<LeadsView>,
    mut commands: Commands,
) {
    if !selection.is_changed() || tool.is_changed() {
        return;
    }
    let Some(Place::BenchHall(clicked)) = selection.place else {
        return;
    };
    let at_its_hall = question_at_its_trial(game.sim.ledger())
        .is_some_and(|(_, project)| project.bench.is_none_or(|bench| bench == clicked));
    if at_its_hall {
        view.hidden = false;
        commands.trigger(OpenInFull(LEADS_WINDOW));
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
    fn title(&self, words: &str) -> impl Bundle {
        widgets::styled_text(self.theme, words, TextStyle::CardTitle)
    }

    fn body(&self, words: &str) -> impl Bundle {
        widgets::styled_text(self.theme, words, TextStyle::Body)
    }

    fn quiet(&self, words: &str) -> impl Bundle {
        widgets::styled_text(self.theme, words, TextStyle::Note)
    }

    fn heading(&self, words: &str) -> impl Bundle {
        widgets::styled_text(self.theme, words, TextStyle::Section)
    }

    fn metadata(&self, words: &str) -> impl Bundle {
        widgets::styled_text(self.theme, words, TextStyle::Figure)
    }
}

/// The card takes the pointer, so a click on it never reaches the Table below.
fn spawn_leads_card(commands: &mut Commands, look: &CardLook, card: LeadsCard) {
    let root = Node {
        position_type: PositionType::Absolute,
        left: Val::Percent(50.0),
        top: Val::Percent(50.0),
        width: Val::Px(CARD_WIDTH_PX),
        max_height: percent(DIALOG_MAX_PERCENT),
        max_width: Val::Percent(DIALOG_MAX_PERCENT),
        padding: FirstLine::TITLE.padding(DIALOG_INSET_PX),
        ..widgets::action_column()
    };
    let root = commands
        .spawn((
            HomeScene,
            ClosesOnEscape,
            FirstLine::TITLE,
            widgets::dialog_at(root),
            UiTransform::from_translation(Val2::percent(-50.0, -50.0)),
            GlobalZIndex(CARD_Z),
            LEADS_WINDOW,
            HoldsTheClock,
        ))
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
    commands.spawn((
        ChildOf(root),
        WindowHeader,
        widgets::styled_text(
            look.theme,
            look.text.line("leads_title"),
            TextStyle::WindowTitle,
        ),
    ));
    let body = card_body(commands, root, ACTION_GAP_PX);
    commands.entity(body).with_children(|body| {
        body.spawn(look.body(&card.subtitle));
        body.spawn(look.quiet(look.text.line("leads_intro")));
        body.spawn(look.quiet(&card.progress));
        spawn_lead_columns(body, look, &card);
        if let Some(name) = &card.picked {
            let words = look.text.line("leads_picked").replace("{name}", name);
            body.spawn(look.body(&words));
        } else {
            body.spawn(look.quiet(look.text.line("leads_default")));
        }
    });
    if card.picked.is_some() {
        let footer = action_section(commands, root);
        commands
            .spawn((
                ChildOf(footer),
                widgets::button(look.theme, look.text.line("leads_close"), CloseLeads),
            ))
            .observe(close_the_leads);
    }
    commands.entity(root).insert(card);
}

fn spawn_lead_columns(face: &mut ChildSpawnerCommands, look: &CardLook, card: &LeadsCard) {
    let columns = Node {
        column_gap: Val::Px(COLUMN_GAP_PX),
        align_items: AlignItems::Stretch,
        ..widgets::action_row()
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
    let node = Node {
        flex_grow: 1.0,
        flex_basis: px(0),
        min_width: px(0),
        ..widgets::action_column()
    };
    columns
        .spawn(widgets::card_at(node))
        .with_children(|column| {
            // Keep the names aligned and absorb spare height above the description.
            let details = Node {
                flex_grow: 1.0,
                ..block()
            };
            column
                .spawn((details, Pickable::IGNORE))
                .with_children(|group| {
                    group.spawn(look.quiet(&lead.heading));
                    if let Some(view) = &lead.view {
                        spawn_label_pill(
                            group,
                            look.theme,
                            LabelPillKind::Real,
                            &view.label,
                            BadgeForm::Wrapping,
                        );
                        group.spawn(look.title(&view.name));
                        group.spawn(look.quiet(&view.tags.join(", ")));
                    } else {
                        group.spawn(look.title(&lead.id));
                    }
                });
            if let Some(view) = &lead.view {
                column.spawn(look.body(&view.text));
            } else {
                column.spawn(look.quiet(look.text.line("leads_missing")));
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

/// What the unfolded fold adds under its button: the abstract's text and, where it holds maths marks,
/// the switch between its two readings.
#[derive(Component)]
struct OpenedAbstract;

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
        );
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
    commands.trigger(OpenInFull(LIBRARY_WINDOW));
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
        max_width: Val::Percent(DIALOG_MAX_PERCENT),
        height: Val::Percent(LIBRARY_HEIGHT_PERCENT),
        padding: UiRect::all(px(DIALOG_INSET_PX)),
        ..widgets::action_column()
    };
    commands
        .spawn((
            HomeScene,
            ClosesOnEscape,
            panel,
            widgets::dialog_at(root),
            UiTransform::from_translation(Val2::percent(-50.0, -50.0)),
            GlobalZIndex(LIBRARY_Z),
            LIBRARY_WINDOW,
        ))
        .observe(despawn_on_escape)
        .with_children(|face| {
            spawn_library_heading(face, look);
            spawn_library_columns(face);
        });
}

fn spawn_library_heading(face: &mut ChildSpawnerCommands, look: &CardLook) {
    let bar = widgets::action_row();
    let gap = Node {
        flex_grow: 1.0,
        ..default()
    };
    face.spawn((WindowHeader, bar)).with_children(|bar| {
        bar.spawn(widgets::styled_text(
            look.theme,
            look.text.line("library.title"),
            TextStyle::WindowTitle,
        ));
        bar.spawn(look.quiet(look.text.line("library.place")));
        bar.spawn((gap, WindowButtonsSlot, Pickable::IGNORE));
        let close = look.text.line("library.close");
        bar.spawn(widgets::secondary_button(look.theme, close, CloseLibrary))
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
        // Leave room for the classic pill on both sides at 720 px.
        max_width: percent(52),
        flex_shrink: 0.0,
        border: UiRect::right(Val::Px(SURFACE_BORDER_PX)),
        ..default()
    };
    let page = Node {
        flex_grow: 1.0,
        flex_basis: Val::Px(0.0),
        min_width: Val::Px(0.0),
        ..default()
    };
    face.spawn((columns, Pickable::IGNORE))
        .with_children(|columns| {
            columns
                .spawn((
                    shelf,
                    BorderColor::all(UiTheme::PANEL_BORDER),
                    Pickable::IGNORE,
                ))
                .with_children(|frame| {
                    spawn_scroll_column(frame, LibraryShelf::default(), CARD_INSET_PX);
                });
            columns
                .spawn((page, Pickable::IGNORE))
                .with_children(|frame| {
                    spawn_scroll_column(frame, LibraryPage::default(), 0.0);
                });
        });
}

fn spawn_scroll_column(frame: &mut ChildSpawnerCommands, column: impl Component, inset: f32) {
    let body = Node {
        width: percent(100),
        min_width: px(0),
        padding: UiRect::right(px(inset)),
        ..scroll_column()
    };
    let viewport = frame
        .spawn((column, ScrollArea, body, Pickable::default()))
        .id();
    frame.spawn(whole_rows::bottom_fade(viewport, 0.0, 0.0));
}

fn scroll_column() -> Node {
    Node {
        min_height: px(0),
        overflow: Overflow::scroll_y(),
        ..widgets::action_column()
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

/// The classics, then the cards proved in this Month and the ones before; a line in place of what is
/// not there.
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
    let carried = sim.setup().carried.cards.iter().map(String::as_str);
    let proved = carried.chain(proved_card(sim.ledger()));
    let mut proved = proved
        .filter_map(|id| pack.card(id))
        .map(shelved)
        .peekable();
    if proved.peek().is_some() {
        rows.push(ShelfRow::Heading(line("library.proved")));
    }
    rows.extend(proved);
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
            spawn_heading(shelf, look, words);
        }
        ShelfRow::Note(words) => {
            shelf.spawn(look.quiet(words));
        }
        ShelfRow::Card(card) => spawn_shelf_card(shelf, look, card),
    }
}

fn spawn_shelf_card(shelf: &mut ChildSpawnerCommands, look: &CardLook, card: &ShelfCard) {
    shelf
        .spawn((
            Button,
            ShelfItem(card.id.clone()),
            Interactive,
            Skin::Card { chosen: false },
            widgets::card_at(block()),
        ))
        .insert(Pickable::default())
        .observe(choose_the_card)
        .with_children(|face| {
            spawn_label_pill(
                face,
                look.theme,
                LabelPillKind::Real,
                &card.label,
                BadgeForm::Wrapping,
            );
            face.spawn(look.title(&card.name));
            if let Some(beside) = &card.beside {
                face.spawn(look.body(beside));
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
    (pack, game): (Res<HomePack>, Res<HomeGame>),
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
        column.with_children(|column| spawn_page(column, &look, card, game.sim.data()));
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
fn spawn_page(column: &mut ChildSpawnerCommands, look: &CardLook, card: &Card, data: &HomeData) {
    let page = card_page(card, look.text, data);
    let first_use = page
        .iter()
        .position(|line| matches!(line, PageLine::Use { .. }))
        .unwrap_or(page.len());
    let (lines, uses) = page.split_at(first_use);
    for group in lines.chunk_by(same_text_group) {
        let terms = matches!(group[0], PageLine::Term { .. });
        if group.len() == 1 && !terms {
            spawn_page_line(column, look, &group[0]);
            continue;
        }
        column
            .spawn((block(), Pickable::IGNORE))
            .with_children(|parent| {
                if terms {
                    spawn_heading(parent, look, look.text.line("heading_terms"));
                }
                for line in group {
                    spawn_page_line(parent, look, line);
                }
            });
    }
    if uses.is_empty() {
        return;
    }
    let row = Node {
        flex_wrap: FlexWrap::Wrap,
        align_items: AlignItems::Stretch,
        row_gap: px(SECTION_GAP_PX),
        ..widgets::action_row()
    };
    column.spawn((row, Pickable::IGNORE)).with_children(|row| {
        for line in uses {
            spawn_page_line(row, look, line);
        }
    });
}

fn same_text_group(above: &PageLine, below: &PageLine) -> bool {
    use PageLine::*;
    matches!(
        (above, below),
        (Title(_), Byline(_))
            | (Byline(_), Status(_))
            | (Term { .. }, Term { .. })
            | (Note(_), Credit(_))
    )
}

fn spawn_page_line(parent: &mut ChildSpawnerCommands, look: &CardLook, line: &PageLine) {
    match line {
        PageLine::Label { kind, text } => {
            spawn_label_pill(parent, look.theme, *kind, text, BadgeForm::Wrapping)
        }
        PageLine::Title(words) => {
            parent.spawn(look.title(words));
        }
        PageLine::Byline(words) | PageLine::Status(words) => {
            parent
                .spawn(look.metadata(words))
                .insert(TextColor(UiTheme::SECONDARY_TEXT));
        }
        PageLine::Section { heading, body } => spawn_section(parent, look, heading, body),
        PageLine::FoldedAbstract { label, body } => {
            spawn_folded_abstract(parent, look, label, body);
        }
        PageLine::Term { word, meaning } => {
            parent.spawn(look.body(&format!("{word}: {meaning}")));
        }
        PageLine::Note(words) | PageLine::Credit(words) => {
            parent.spawn(look.quiet(words));
        }
        PageLine::Link(url) => spawn_source_link(parent, look, url),
        PageLine::Rule => spawn_rule(parent),
        PageLine::Bridge(words) => {
            parent.spawn(look.body(words));
        }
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
        row_gap: px(TITLE_TEXT_GAP_PX),
        ..default()
    }
}

fn spawn_heading(parent: &mut ChildSpawnerCommands, look: &CardLook, words: &str) {
    parent.spawn(look.heading(words));
}

fn spawn_section(parent: &mut ChildSpawnerCommands, look: &CardLook, heading: &str, body: &str) {
    parent
        .spawn((block(), Pickable::IGNORE))
        .with_children(|section| {
            spawn_heading(section, look, heading);
            section.spawn(look.body(body));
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
    let node = Node {
        flex_grow: 1.0,
        // Stack uses when a third of the page would be too narrow to read.
        flex_basis: px(200),
        min_width: px(0),
        ..block()
    };
    row.spawn(widgets::card_at(node)).with_children(|face| {
        spawn_heading(face, look, heading);
        face.spawn(look.body(first_use));
        face.spawn(look.metadata(measures));
        face.spawn(look.quiet(weighed))
            .insert(TextColor(UiTheme::ACCENT));
    });
}

fn action_group() -> Node {
    Node {
        flex_shrink: 0.0,
        ..widgets::action_column()
    }
}

/// The fold of the original abstract, closed: its button alone (owner decision 2026-12-11).
fn spawn_folded_abstract(
    parent: &mut ChildSpawnerCommands,
    look: &CardLook,
    label: &str,
    body: &str,
) {
    parent
        .spawn((action_group(), Pickable::IGNORE))
        .with_children(|fold| {
            fold.spawn(widgets::secondary_button(
                look.theme,
                label,
                AbstractToggle(body.to_owned()),
            ))
            .observe(toggle_the_abstract);
        });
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
    toggles: Query<(&Children, Ref<AbstractToggle>, &ChildOf)>,
    children: Query<&Children>,
    opened: Query<Entity, With<OpenedAbstract>>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
) {
    let (Ok(panel), Ok((toggle, abstract_text, fold))) = (panels.single(), toggles.single()) else {
        return;
    };
    let shown = !opened.is_empty();
    if shown == panel.abstract_open && !abstract_text.is_added() {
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
    // Keep the shared button's moving face and label. Prepend the disclosure icon.
    let face = toggle[0];
    let parts = children.get(face).expect("the abstract button's label");
    if let [icon, _] = &parts[..] {
        commands.entity(*icon).despawn();
    }
    let label = *parts.last().unwrap();
    commands
        .entity(label)
        .insert(Text::new(look.text.line(key)));
    let icon = commands
        .spawn((
            Node {
                margin: UiRect::right(px(TITLE_TEXT_GAP_PX)),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|icon| spawn_icon(icon, StrokeIcon, chevron, UiTheme::PRIMARY_TEXT))
        .id();
    commands.entity(face).insert_child(0, icon);
    for part in &opened {
        commands.entity(part).despawn();
    }
    if panel.abstract_open {
        abstract_display::spawn_opened(&mut commands, &look, fold.parent(), &abstract_text.0);
    }
}

/// The URL in full as a link, over the word that it opens in the browser.
fn spawn_source_link(parent: &mut ChildSpawnerCommands, look: &CardLook, url: &str) {
    let link = Node {
        align_self: AlignSelf::FlexStart,
        max_width: percent(100),
        align_items: AlignItems::Center,
        column_gap: Val::Px(PILL_GAP_PX),
        ..default()
    };
    parent
        .spawn((action_group(), Pickable::IGNORE))
        .with_children(|lines| {
            lines
                .spawn((Button, SourceLink(url.to_owned()), Interactive, link))
                .observe(follow_the_source_link)
                .with_children(|face| {
                    spawn_icon(face, StrokeIcon, &LINK_ARROW, UiTheme::ACCENT);
                    face.spawn(look.metadata(url));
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
                widgets::styled_text(&theme, error, TextStyle::Note),
            ))
            .insert(TextColor(UiTheme::DANGER));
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
    form: BadgeForm,
) {
    let pill = LabelPill(kind);
    let paint = pill.paint();
    let (face, words) = widgets::research_badge(theme, text, paint.background, paint.ink, form);
    parent.spawn((pill, face)).with_children(|face| {
        spawn_icon(face, paint.stroke, paint.stroke.segments(), paint.ink);
        face.spawn(words);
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
        testkit::{
            act, carried, home_with, refusal, run_quietly_to_tick, run_to_tick, to_covenant,
        },
        time::{dawn_of, dusk_of},
    };
    use af_sim::ids::Faction;

    pub(crate) const SETUP: HomeSetup = HomeSetup::first_month(1);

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

    /// Weather asked on day 16, one step before its Trial at the dawn of day 20. The Proof Hall's
    /// card of day 19 is answered quietly.
    pub(crate) fn before_the_trial(pack: SlicePack) -> HomeSim {
        let mut sim = day16(Some(pack));
        ask(&mut sim, "weather");
        run_quietly_to_tick(&mut sim, dawn_of(20));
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

    /// The first lead picked and proved at the dusk of day 25. The Fever's card of day 24 is
    /// answered quietly.
    pub(crate) fn after_the_proof(pack: SlicePack) -> HomeSim {
        let mut sim = at_the_trial(pack);
        let card = sim.ledger().question.as_ref().unwrap().leads[0].clone();
        let events = act(&mut sim, HomeAction::PickLead { card });
        assert_eq!(refusal(&events), None);
        run_quietly_to_tick(&mut sim, dusk_of(25) + 1);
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

        widgets::assert_research_badge(world, pill, background);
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
            ui_toggle::{
                add_ui_toggle,
                fixtures::{Showing, put_away, showing},
            },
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
    fn a_hall_click_shows_a_put_away_leads_card_in_full() {
        let mut app = leads_app(at_the_trial(test_pack()));
        add_ui_toggle(&mut app);
        app.update();
        for away in [Showing::Minimized, Showing::Hidden] {
            put_away(&mut app, "leads", away);
            click_hall(&mut app, BenchId(0));
            app.update();
            assert_eq!(showing(&mut app, "leads"), Showing::InFull);
        }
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
    use crate::camera::wheel_tests::{camera_distance, wheel_over};
    use af_cards::{pack::SlicePack, testkit::test_pack};
    use af_home::{
        data::HomeData,
        testkit::{
            act_accepted, dismiss_start_card, home_with, month_after, run_quietly_to_tick,
            run_to_close,
        },
        time::dawn_of,
    };
    use bevy::{
        input::mouse::MouseScrollUnit, picking::hover::HoverMap, ui_widgets::ScrollAreaPlugin,
    };

    use super::{
        fixtures::{assert_pill, family, mount_library, texts_below},
        question_homes::{SETUP, after_the_proof, ask, at_the_trial},
        *,
    };
    use crate::{
        home::{
            browser::launches,
            home_app_mounting,
            hud::{ProvedLineButton, add_hud},
            live_home_app,
            ui_toggle::{
                add_ui_toggle,
                fixtures::{Showing, put_away, showing},
            },
        },
        tests::{Scratch, tap},
        ui_theme::{ACTION_HEIGHT_PX, UiFont},
        widgets::ui_fixtures::{
            EDGE_TOLERANCE_PX, add_ui_layout, header_of, load_theme_fonts, open_the_screen,
            rect_on_screen, window_named,
        },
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
        let page = card_page(pack.card(id).unwrap(), &text, &HomeData::builtin().unwrap());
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
            PageLine::Section { heading, body } => vec![heading.to_uppercase(), body],
            PageLine::Term { word, meaning } => {
                vec!["TERMS".to_owned(), format!("{word}: {meaning}")]
            }
            PageLine::Link(url) => vec![url, "opens in your browser".to_owned()],
            PageLine::Rule => Vec::new(),
            PageLine::Use {
                heading,
                first_use,
                measures,
                weighed,
            } => vec![heading.to_uppercase(), first_use, measures, weighed],
        }
    }

    fn layout_app(sim: HomeSim, pack: SlicePack, size: UVec2) -> App {
        let mut app = home_app_mounting(sim, |app| {
            add_ui_layout(app);
            whole_rows::add_bottom_fades(app);
            app.add_plugins(ScrollAreaPlugin);
            mount_library(app);
        });
        app.insert_resource(HomePack(Ok(pack)));
        let screen = open_the_screen(&mut app);
        app.update();
        app.world_mut()
            .get_mut::<Window>(screen)
            .unwrap()
            .resolution
            .set_physical_resolution(size.x, size.y);
        app.world_mut().write_message(bevy::window::WindowResized {
            window: screen,
            width: size.x as f32,
            height: size.y as f32,
        });
        load_theme_fonts(&mut app);
        app.update();
        app.update();
        assert_eq!(
            app.world().get::<Window>(screen).unwrap().physical_size(),
            size
        );
        app
    }

    fn children_of(app: &App, parent: Entity) -> Vec<Entity> {
        app.world()
            .get::<Children>(parent)
            .unwrap()
            .iter()
            .collect()
    }

    fn parent_of(app: &App, child: Entity) -> Entity {
        app.world().get::<ChildOf>(child).unwrap().parent()
    }

    fn near(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() <= EDGE_TOLERANCE_PX,
            "{actual} vs {expected}"
        );
    }

    fn check_font(app: &App, entity: Entity, role: UiFont, size: f32) {
        let actual = app.world().get::<TextFont>(entity).unwrap();
        let expected = app.world().resource::<UiTheme>().font(role, size);
        assert_eq!(actual.font, expected.font);
        assert_eq!(actual.font_size, expected.font_size);
    }

    fn inside(outer: Rect, inner: Rect) {
        assert!(
            outer.contains(inner.min) && outer.contains(inner.max),
            "{inner:?} outside {outer:?}"
        );
    }

    fn check_gaps(app: &App, group: Entity, gap: f32) {
        for pair in children_of(app, group).windows(2) {
            let above = rect_on_screen(app, pair[0]);
            let below = rect_on_screen(app, pair[1]);
            near(below.min.y - above.max.y, gap);
        }
    }

    #[test]
    fn trial_wheel_follows_the_rewritten_body() {
        let pack = test_pack();
        let mut app = layout_app(at_the_trial(pack.clone()), pack, UVec2::new(720, 400));
        let window = only::<bevy::window::PrimaryWindow>(&mut app);
        let panel = only::<LeadsCard>(&mut app);
        let title = header_of(&mut app, panel);
        let old_body = only::<ScrollArea>(&mut app);
        for picked in [false, true] {
            let body = only::<ScrollArea>(&mut app);
            assert!(check_fade_strip(&app, body).is_some());
            let over = if picked {
                assert_eq!(only::<LeadsCard>(&mut app), panel);
                assert!(app.world().get_entity(old_body).is_err());
                only::<CloseLeads>(&mut app)
            } else {
                title
            };
            wheel_over(&mut app, window, over, MouseScrollUnit::Pixel, -8.);
            assert_eq!(app.world().get::<ScrollPosition>(body).unwrap().y, 8.);
            wheel_over(&mut app, window, panel, MouseScrollUnit::Pixel, -2000.);
            assert!(check_fade_strip(&app, body).is_none());
            if !picked {
                let pick = all::<PickButton>(&mut app)[0];
                click(&mut app, pick);
                app.update();
            }
        }
    }

    #[test]
    fn trial_and_library_insets() {
        use crate::widgets::ui_fixtures::{WINDOW_VIEWS, WindowCase, WindowInsets, face, parts};
        for (size, scale) in WINDOW_VIEWS {
            let pack = test_pack();
            let mut app = layout_app(at_the_trial(pack.clone()), pack, size);
            app.insert_resource(bevy::ui::UiScale(scale));
            app.update();
            app.update();
            let panel = only::<LeadsCard>(&mut app);
            let scroll = only::<ScrollArea>(&mut app);
            let pick = all::<PickButton>(&mut app)
                .into_iter()
                .max_by_key(|&id| rect_on_screen(&app, id).center().x as i32)
                .unwrap();
            if size == crate::widgets::ui_fixtures::SCREEN {
                assert!(rect_on_screen(&app, pick).contains(Vec2::new(873., 500.)));
            }
            WindowCase {
                name: "Trial",
                panel,
                first: parts(&app, panel)[0],
                content: parts(&app, parent_of(&app, pick))[1],
                actions: face(&app, pick),
                last: *parts(&app, scroll).last().unwrap(),
            }
            .check(&mut app, &[scroll], DIALOG_INSET_PX)
            .check_action_gap(&app, ACTION_GAP_PX);

            click(&mut app, pick);
            app.update();
            let scroll = only::<ScrollArea>(&mut app);
            let close = only::<CloseLeads>(&mut app);
            let button = face(&app, close);
            WindowCase {
                name: "Trial after picking",
                panel,
                first: parts(&app, panel)[0],
                content: *parts(&app, scroll).last().unwrap(),
                actions: button,
                last: button,
            }
            .check(&mut app, &[scroll], DIALOG_INSET_PX)
            .check_action_gap(&app, ACTION_HEIGHT_PX);
            if size == crate::widgets::ui_fixtures::SCREEN {
                assert!(rect_on_screen(&app, close).contains(Vec2::new(640., 560.)));
            }

            let mut app = layout_app(after_the_proof(test_pack()), test_pack(), size);
            app.insert_resource(bevy::ui::UiScale(scale));
            open_on_the_proved_card(&mut app);
            app.update();
            let panel = only::<LibraryPanel>(&mut app);
            let close = only::<CloseLibrary>(&mut app);
            let shelf = only::<LibraryShelf>(&mut app);
            let page = only::<LibraryPage>(&mut app);
            WindowInsets::header(&app, "Library", panel, close).check(&mut app, &[shelf, page]);
        }
    }

    #[test]
    fn the_library_and_tree_card_labels_use_the_shared_badge() {
        let mut app = layout_app(day_one(), test_pack(), UVec2::new(1280, 720));
        let [shelf, tree] = app
            .world_mut()
            .resource_scope(|world, theme: Mut<UiTheme>| {
                let mut commands = world.commands();
                let mut card = |width: f32, kind, words: &str, form| {
                    commands
                        .spawn(widgets::card_at(Node {
                            width: px(width),
                            ..block()
                        }))
                        .with_children(|parent| {
                            spawn_label_pill(parent, &theme, kind, words, form);
                        })
                        .id()
                };
                [
                    card(360.0, LabelPillKind::Real, CLASSIC, BadgeForm::Wrapping),
                    card(
                        150.0,
                        LabelPillKind::Fiction,
                        "Aetherfall fiction",
                        BadgeForm::TreeCard,
                    ),
                ]
            });
        app.update();
        app.update();
        for (parent, width, height, words) in [
            (shelf, 360.0, 25.0, CLASSIC),
            (tree, 150.0, 21.0, "Aetherfall fiction"),
        ] {
            let card = rect_on_screen(&app, parent);
            assert_eq!(card.width(), width);
            let pill = children_of(&app, parent)[0];
            let background = app
                .world()
                .get::<LabelPill>(pill)
                .unwrap()
                .paint()
                .background;
            widgets::assert_research_badge(app.world(), pill, background);
            let face = rect_on_screen(&app, pill);
            let [icon, label] = children_of(&app, pill)[..] else {
                panic!("expected an icon and label")
            };
            let image = rect_on_screen(&app, icon);
            let text = rect_on_screen(&app, label);
            inside(card, face);
            inside(face, image);
            inside(face, text);
            assert_eq!(app.world().get::<Text>(label).unwrap().0, words);
            check_font(&app, label, UiFont::BodyMedium, 12.0);
            let layout = app
                .world()
                .get::<bevy::text::TextLayoutInfo>(label)
                .unwrap();
            assert!(!layout.glyphs.is_empty());
            assert!(layout.size.x <= text.width() * layout.scale_factor);
            assert_eq!(text.height(), 15.0);
            assert_eq!(face.height(), height);
            assert_eq!(text.min.x - image.max.x, 6.0);
            if parent == tree {
                assert_eq!(
                    app.world().get::<TextLayout>(label).unwrap().linebreak,
                    bevy::text::LineBreak::NoWrap
                );
                // Before the bevel: 6x3 padding, a 14 px icon and a 5 px gap.
                assert!(face.width() <= text.width() + 14.0 + 5.0 + 12.0);
                assert!(face.height() <= text.height() + 6.0);
            } else {
                assert_eq!(face.width(), text.width() + 14.0 + 6.0 + 22.0);
            }
        }
    }

    fn check_standard_badge(app: &App, pill: Entity, lines: u32) {
        let [icon, label] = children_of(app, pill)[..] else {
            panic!("expected an icon and label")
        };
        let face = rect_on_screen(app, pill);
        let image = rect_on_screen(app, icon);
        let text = rect_on_screen(app, label);
        inside(face, image);
        inside(face, text);
        assert_eq!(image.size(), Vec2::splat(ICON_PX));
        assert_eq!(text.min.x - image.max.x, 6.0);
        let layout = app
            .world()
            .get::<bevy::text::TextLayoutInfo>(label)
            .unwrap();
        assert_eq!(
            layout.glyphs.iter().map(|glyph| glyph.line_index).max(),
            Some(lines - 1)
        );
        assert!(layout.size.x <= text.width() * layout.scale_factor);
        assert!(layout.size.y <= text.height() * layout.scale_factor);
        assert_eq!(face.height(), text.height() + 10.0);
        if lines == 1 {
            assert_eq!(text.height(), 15.0);
            assert_eq!(face.height(), 25.0);
        } else {
            assert!(text.height() > 15.0);
        }
    }

    #[test]
    fn classic_badges_fit_the_shelf_card_and_visible_page() {
        for size in [
            UVec2::new(720, 400),
            UVec2::new(1280, 720),
            UVec2::new(1920, 1080),
        ] {
            let mut app = layout_app(day_one(), test_pack(), size);
            open_on(&mut app, Some("test:p1"));
            app.update();
            let page = only::<LibraryPage>(&mut app);
            let shelf = only::<LibraryShelf>(&mut app);
            let (card, _) = shelf_items(&mut app)
                .into_iter()
                .find(|(_, id)| id == "test:p1")
                .unwrap();
            let inset = CARD_INSET_PX + SURFACE_BORDER_PX;
            let content = rect_on_screen(&app, card).inflate(-inset);
            let list = rect_on_screen(&app, shelf);
            let visible = rect_on_screen(&app, page);
            inside(Rect::from_corners(Vec2::ZERO, size.as_vec2()), visible);
            for (parent, bounds) in [(page, visible), (card, content.intersect(list))] {
                let parts = children_of(&app, parent);
                let pill = parts[0];
                assert_eq!(texts_below(app.world(), pill), [CLASSIC]);
                let face = rect_on_screen(&app, pill);
                inside(bounds, face);
                check_standard_badge(&app, pill, if size.x == 720 { 2 } else { 1 });
                let title = if parent == page {
                    children_of(&app, parts[1])[0]
                } else {
                    parts[1]
                };
                assert!(rect_on_screen(&app, title).min.y > face.max.y);
            }
        }
    }

    #[test]
    fn the_tender_badge_stays_on_one_line() {
        use crate::home::cards::{OpenTenderCard, TenderCard, add_cards, card_homes::staged_at};

        for (size, scale) in [
            (UVec2::new(1280, 720), 1.0),
            (UVec2::new(720, 400), 1.0),
            (UVec2::new(1280, 720), 1.25),
        ] {
            let sim = staged_at(af_home::time::dusk_of(10) + 1);
            let mut app = layout_app(sim, test_pack(), size);
            app.insert_resource(bevy::ui::UiScale(scale));
            add_cards(&mut app);
            app.world_mut().write_message(OpenTenderCard);
            app.update();
            app.update();
            let card = only::<TenderCard>(&mut app);
            let label = family(app.world(), card)
                .into_iter()
                .find(|&part| {
                    app.world()
                        .get::<Text>(part)
                        .is_some_and(|text| text.0 == "Aetherfall fiction")
                })
                .unwrap();
            let pill = parent_of(&app, label);
            if scale == 1.0 {
                check_standard_badge(&app, pill, 1);
            } else {
                // Fractional scaling rounds the gap and padding to physical pixels.
                let text = physical_rect(&app, label);
                inside(physical_rect(&app, pill), text);
                let layout = app
                    .world()
                    .get::<bevy::text::TextLayoutInfo>(label)
                    .unwrap();
                assert_eq!(layout.scale_factor, scale);
                assert_eq!(
                    layout.glyphs.iter().map(|glyph| glyph.line_index).max(),
                    Some(0)
                );
                assert!(layout.size.x <= text.width());
                assert!(layout.size.y <= text.height());
            }
        }
    }

    #[test]
    fn the_trial_card_shows_both_picks_with_twelve_px_around_them() {
        for size in [UVec2::new(1280, 720), UVec2::new(720, 400)] {
            let mut pack = test_pack();
            for card in &mut pack.cards {
                if card.id == "test:w2" {
                    card.real.as_mut().unwrap().known = "Winds vary.".into();
                }
            }
            let mut app = layout_app(at_the_trial(pack.clone()), pack, size);
            let screen = Rect::from_corners(Vec2::ZERO, size.as_vec2());
            let root = only::<LeadsCard>(&mut app);
            let title = header_of(&mut app, root);
            near(rect_on_screen(&app, title).height(), 30.0);
            inside(screen, rect_on_screen(&app, root));
            let pills = all::<LabelPill>(&mut app);
            assert_eq!(pills.len(), 2);
            for pill in pills {
                check_standard_badge(&app, pill, 1);
            }
            let scroll = only::<ScrollArea>(&mut app);
            let viewport = rect_on_screen(&app, scroll);
            if size.y == 400 {
                app.world_mut().get_mut::<ScrollPosition>(scroll).unwrap().y = 1000.0;
                app.update();
            }
            let picks = all::<PickButton>(&mut app);
            assert_eq!(picks.len(), 2);
            let first = rect_on_screen(&app, picks[0]);
            for &pick in &picks {
                let button = rect_on_screen(&app, pick);
                inside(viewport, button);
                near(button.height(), 44.0);
                near(button.min.y, first.min.y);
                let column = parent_of(&app, pick);
                let parts = children_of(&app, column);
                let name = children_of(&app, parts[0])[2];
                near(rect_on_screen(&app, name).height(), 21.0);
                check_font(&app, name, UiFont::Heading, 17.0);
                check_font(&app, parts[1], UiFont::Body, 13.0);
                let description = rect_on_screen(&app, parts[1]);
                near(button.min.y - description.max.y, 12.0);
                near(rect_on_screen(&app, column).max.y - button.max.y, 17.0);
            }
            if size.y == 720 {
                for part in children_of(&app, scroll) {
                    inside(viewport, rect_on_screen(&app, part));
                }
            }
            click(&mut app, picks[0]);
            app.update();
            let close = only::<CloseLeads>(&mut app);
            inside(screen, rect_on_screen(&app, close));
            let title = header_of(&mut app, root);
            inside(screen, rect_on_screen(&app, title));
            let body = only::<ScrollArea>(&mut app);
            let body = rect_on_screen(&app, body);
            near(body.min.y - rect_on_screen(&app, title).max.y, 12.);
            near(rect_on_screen(&app, close).min.y - body.max.y, 44.);
        }
    }

    fn physical_rect(app: &App, part: Entity) -> Rect {
        let node = app.world().get::<ComputedNode>(part).unwrap();
        let at = app
            .world()
            .get::<bevy::ui::UiGlobalTransform>(part)
            .unwrap();
        Rect::from_center_size(at.translation, node.size())
    }

    fn text_lines(app: &App, body: Entity) -> Vec<(Entity, Rect)> {
        let mut lines = Vec::new();
        for part in family(app.world(), body) {
            if let Some(layout) = app.world().get::<bevy::text::TextLayoutInfo>(part) {
                let origin = physical_rect(app, part).min;
                for run in &layout.run_geometry {
                    lines.push((part, run.bounds.translate(origin)));
                }
            }
        }
        assert!(!lines.is_empty());
        lines
    }

    fn check_fade_strip(app: &App, body: Entity) -> Option<Rect> {
        let frame = parent_of(app, body);
        let parts = children_of(app, frame);
        assert_eq!(parts.len(), 2);
        let fade = parts[1];
        assert!(app.world().get::<whole_rows::BottomFade>(fade).is_some());
        let sign = children_of(app, fade)[0];
        assert!(app.world().get::<whole_rows::MoreBelow>(sign).is_some());
        for part in family(app.world(), fade) {
            assert_eq!(app.world().get::<Pickable>(part), Some(&Pickable::IGNORE));
        }
        let view = app.world().get::<ComputedNode>(body).unwrap();
        let more = view.content_size().y > view.size().y + view.scroll_position.y + 1.;
        let expected = if more {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        assert_eq!(app.world().get::<Visibility>(fade), Some(&expected));
        more.then(|| {
            let strip = physical_rect(app, fade);
            let viewport = physical_rect(app, body);
            assert_eq!(strip.max, viewport.max);
            assert_eq!(strip.min.x, viewport.min.x);
            near(rect_on_screen(app, fade).height(), 28.);
            assert!(
                physical_rect(app, sign).center().distance(strip.center()) <= EDGE_TOLERANCE_PX
            );
            strip
        })
    }

    fn check_fade(app: &App, body: Entity) -> bool {
        let Some(strip) = check_fade_strip(app, body) else {
            return false;
        };
        let viewport = physical_rect(app, body);
        let lines = text_lines(app, body);
        for &(part, line) in &lines {
            let clip = app.world().get::<CalculatedClip>(part).unwrap();
            let shows = |y| clip.contains_point(Vec2::new(line.center().x, y));
            if line.max.y > strip.min.y && line.min.y < strip.max.y {
                // The line above may overlap this one and stays whole.
                let start = lines
                    .iter()
                    .filter(|(text, above)| *text == part && above.center().y < line.min.y)
                    .map(|(_, above)| above.max.y)
                    .fold(line.min.y, f32::max);
                assert!(!shows(start + 0.5), "{line:?} in {strip:?}");
                for point in [line.center(), line.intersect(strip).center()] {
                    assert!(!clip.contains_point(point), "{line:?} in {strip:?}");
                }
            } else if line.min.y >= viewport.min.y && line.max.y <= strip.min.y {
                let ink = line.intersect(physical_rect(app, part));
                assert!(shows(ink.min.y + 0.5), "{line:?} above {strip:?}");
                assert!(shows(ink.max.y - 0.5), "{line:?} above {strip:?}");
            }
        }
        true
    }

    fn check_column_positions(app: &App, shelf: Entity, page: Entity) {
        let frame = parent_of(app, shelf);
        let columns = rect_on_screen(app, parent_of(app, frame));
        let list = rect_on_screen(app, frame);
        let right = rect_on_screen(app, page);
        let panel = rect_on_screen(app, parent_of(app, parent_of(app, frame)));
        near(columns.max.y, panel.max.y - 25.);
        for full_height in [list, rect_on_screen(app, shelf), right] {
            near(full_height.min.y, columns.min.y);
            near(full_height.max.y, columns.max.y);
        }
        near(list.min.x, columns.min.x);
        near(list.width(), 360_f32.min(columns.width() * 0.52));
        near(right.min.x - list.max.x, 20.);
        near(right.max.x, columns.max.x);
        let rule = app.world().get::<Node>(frame).unwrap();
        assert_eq!(rule.border.right, px(1));
        assert_eq!(
            app.world().get::<BorderColor>(frame),
            Some(&BorderColor::all(UiTheme::PANEL_BORDER))
        );
        let rows = children_of(app, shelf);
        near(rect_on_screen(app, rows[0]).min.y, columns.min.y);
        near(rect_on_screen(app, rows[1]).min.x, columns.min.x);
        for row in rows {
            if app.world().get::<ShelfItem>(row).is_some() {
                let card = rect_on_screen(app, row);
                near(card.min.x, list.min.x);
                near(list.max.x - card.max.x, 17.);
            }
        }
        let lines = children_of(app, page);
        near(rect_on_screen(app, lines[0]).min.y, columns.min.y);
        for block in [lines[1], lines[2]] {
            let heading = children_of(app, block)[0];
            near(rect_on_screen(app, heading).min.x, right.min.x);
        }
        check_gaps(app, shelf, 12.);
        check_gaps(app, page, 12.);
    }

    fn check_last_line(app: &App, page: Entity) {
        let (part, last) = text_lines(app, page)
            .into_iter()
            .max_by(|(_, a), (_, b)| a.max.y.total_cmp(&b.max.y))
            .unwrap();
        let line = last.intersect(physical_rect(app, part));
        assert!(!line.is_empty());
        inside(physical_rect(app, page), line);
        let clip = app.world().get::<CalculatedClip>(part).unwrap();
        assert!(clip.contains_point(line.min) && clip.contains_point(line.max));
    }

    fn scroll_through_a_line(app: &mut App, body: Entity) {
        let view = app.world().get::<ComputedNode>(body).unwrap();
        let bottom = physical_rect(app, body).max.y;
        let (part, line) = text_lines(app, body)
            .into_iter()
            .find(|(_, line)| line.min.y > bottom)
            .unwrap();
        let offset = (line.center().y - bottom) * view.inverse_scale_factor + 14.;
        app.world_mut().get_mut::<ScrollPosition>(body).unwrap().y = offset;
        app.update();
        assert!(check_fade(app, body));
        let clip = app.world().get::<CalculatedClip>(part).unwrap();
        let fade = children_of(app, parent_of(app, body))[1];
        let point = Vec2::new(line.center().x, physical_rect(app, fade).center().y);
        assert!(!clip.contains_point(point));
    }

    fn scroll_to_end(app: &mut App, body: Entity) {
        app.world_mut().get_mut::<ScrollPosition>(body).unwrap().y = 100_000.;
        app.update();
        assert!(!check_fade(app, body));
    }

    #[test]
    fn library_columns_keep_their_positions_and_signal_more_independently() {
        for (width, height) in [(1920, 1080), (1280, 720), (720, 400)] {
            for scale in [1., 1.25] {
                let size = UVec2::new(width, height);
                let mut app = layout_app(after_the_proof(test_pack()), test_pack(), size);
                app.insert_resource(bevy::ui::UiScale(scale));
                open_on_the_proved_card(&mut app);
                let shelf = only::<LibraryShelf>(&mut app);
                let page = only::<LibraryPage>(&mut app);
                check_column_positions(&app, shelf, page);
                let shelf_more = check_fade(&app, shelf);
                let more = check_fade(&app, page);
                if width == 1920 {
                    assert!(!shelf_more);
                } else {
                    assert!(more);
                }
                if scale == 1. {
                    assert_eq!(shelf_more, height == 400);
                    assert_eq!(more, height < 1080);
                }

                let mut pack = test_pack();
                for n in 0..8 {
                    let mut extra = pack.card("test:p1").unwrap().clone();
                    extra.id = format!("test:extra{n}");
                    pack.cards.push(extra);
                }
                app.insert_resource(HomePack(Ok(pack)));
                app.update();
                assert!(check_fade(&app, shelf));
                scroll_through_a_line(&mut app, shelf);
                assert_eq!(check_fade(&app, page), more);
                if width == 1280 {
                    scroll_through_a_line(&mut app, page);
                }
                scroll_to_end(&mut app, page);
                assert!(check_fade(&app, shelf));
                check_last_line(&app, page);
                scroll_to_end(&mut app, shelf);
                assert!(!check_fade(&app, page));
            }
        }
    }

    #[test]
    fn the_page_fade_follows_the_abstract_and_a_new_card_on_the_first_layout() {
        let sim = after_the_proof(test_pack());
        let mut pack = test_pack();
        let long = "Wind observations from the coast. ".repeat(300);
        for card in &mut pack.cards {
            let real = card.real.as_mut().unwrap();
            if real.abstract_text.is_some() {
                real.abstract_text = Some(long.clone());
            }
            if card.id == "test:p2" {
                real.known = long.clone();
            }
        }
        let mut app = layout_app(sim, pack, UVec2::new(1920, 1600));
        let proved = open_on_the_proved_card(&mut app);
        let page = only::<LibraryPage>(&mut app);
        assert!(!check_fade(&app, page));
        click_the_toggle(&mut app);
        assert!(check_fade(&app, page));
        click_the_toggle(&mut app);
        assert!(!check_fade(&app, page));
        click_the_toggle(&mut app);
        scroll_to_end(&mut app, page);
        click_the_toggle(&mut app);
        assert!(!check_fade(&app, page));
        let folded = app.world().get::<ComputedNode>(page).unwrap();
        assert_eq!(folded.scroll_position.y, 0.);
        choose(&mut app, "test:p2");
        assert!(check_fade(&app, page));
        choose(&mut app, &proved);
        assert!(!check_fade(&app, page));
    }

    #[test]
    fn the_library_page_and_shelf_use_the_mock_11_text_and_gaps() {
        for size in [UVec2::new(1280, 720), UVec2::new(720, 400)] {
            let mut pack = test_pack();
            let longest = "Wind observations across the highest mountains of the northern coast";
            for card in &mut pack.cards {
                if card.id == "test:p2" {
                    card.game.as_mut().unwrap().name = longest.into();
                }
            }
            let mut app = layout_app(after_the_proof(test_pack()), pack, size);
            open_on_the_proved_card(&mut app);
            app.update();
            let panel = only::<LibraryPanel>(&mut app);
            let header = header_of(&mut app, panel);
            let title = children_of(&app, header)[0];
            near(rect_on_screen(&app, title).height(), 30.0);
            let close = only::<CloseLibrary>(&mut app);
            let dialog = rect_on_screen(&app, panel);
            inside(Rect::from_corners(Vec2::ZERO, size.as_vec2()), dialog);
            inside(dialog, rect_on_screen(&app, close));
            let shelf = only::<LibraryShelf>(&mut app);
            let page = only::<LibraryPage>(&mut app);
            inside(dialog, rect_on_screen(&app, page));
            inside(dialog, rect_on_screen(&app, shelf));
            check_gaps(&app, shelf, 12.0);
            assert!(texts_below(app.world(), shelf).iter().any(|s| s == longest));
            for (item, _) in shelf_items(&mut app) {
                check_gaps(&app, item, 6.0);
                let card = rect_on_screen(&app, item);
                let name = children_of(&app, item)[1];
                check_font(&app, name, UiFont::Heading, 17.0);
                if app.world().get::<Text>(name).unwrap().0 == longest {
                    assert!(rect_on_screen(&app, name).height() >= 40.0);
                }
                for part in family(app.world(), item) {
                    inside(card, rect_on_screen(&app, part));
                }
            }
            for pill in all::<LabelPill>(&mut app) {
                let classic = texts_below(app.world(), pill) == [CLASSIC];
                let lines = if size.x == 720 && classic { 2 } else { 1 };
                check_standard_badge(&app, pill, lines);
            }
            for open in [false, true] {
                if open {
                    click_the_toggle(&mut app);
                    app.update();
                }
                check_gaps(&app, page, 12.0);
                let toggle = only::<AbstractToggle>(&mut app);
                near(rect_on_screen(&app, toggle).height(), 44.0);
                let fold = parent_of(&app, toggle);
                assert_eq!(children_of(&app, fold).len(), if open { 2 } else { 1 });
                check_gaps(&app, fold, 12.0);
                let link = only::<SourceLink>(&mut app);
                check_gaps(&app, parent_of(&app, link), 12.0);
                let lines = children_of(&app, page);
                check_gaps(&app, lines[1], 6.0);
                check_gaps(&app, lines[2], 6.0);
                let heading = children_of(&app, lines[1]);
                near(rect_on_screen(&app, heading[0]).height(), 21.0);
                check_font(&app, heading[0], UiFont::Heading, 17.0);
                for line in [heading[1], heading[2]] {
                    check_font(&app, line, UiFont::Mono, 13.0);
                    assert_eq!(
                        app.world().get::<TextColor>(line).unwrap().0,
                        UiTheme::SECONDARY_TEXT
                    );
                }
                let section = children_of(&app, lines[2]);
                assert_eq!(
                    app.world().get::<Text>(section[0]).unwrap().0,
                    "WHAT WAS KNOWN"
                );
                check_font(&app, section[0], UiFont::Body, 12.0);
                check_font(&app, section[1], UiFont::Body, 13.0);
                let source = children_of(&app, parent_of(&app, link));
                near(rect_on_screen(&app, source[1]).height(), 18.0);
                let uses = *lines.last().unwrap();
                for card in children_of(&app, uses) {
                    check_gaps(&app, card, 6.0);
                    for part in children_of(&app, card) {
                        inside(rect_on_screen(&app, card), rect_on_screen(&app, part));
                    }
                }
                let bounds = rect_on_screen(&app, page);
                for part in family(app.world(), page) {
                    // A bar's layout box ignores its turn; its icon's box is checked instead.
                    if app.world().get::<IconBar>(part).is_some() {
                        continue;
                    }
                    let rect = rect_on_screen(&app, part);
                    assert!(
                        rect.min.x >= bounds.min.x && rect.max.x <= bounds.max.x,
                        "{rect:?} outside {bounds:?}"
                    );
                }
            }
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
                "CLASSICS",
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
    fn a_page_names_storm_salts_pattern_from_the_months_data() {
        let sim = day_one();
        let war = sim.data().use_row("PLA-2d.War").unwrap().clone();
        let mut pack = test_pack();
        let card = pack.cards.iter_mut().find(|card| card.id == "test:w1");
        card.unwrap().game.as_mut().unwrap().uses = vec![war];
        let mut app = library_app(sim);
        app.insert_resource(HomePack(Ok(pack)));

        open_on(&mut app, Some("test:w1"));

        let page = words::<LibraryPage>(&mut app);
        assert!(
            page.iter()
                .any(|line| line == "WAR: PATTERN SALT-PACKED SEALS"),
            "{page:?}"
        );
        assert!(!page.iter().any(|line| line.contains("P-PLA-2D")));
    }

    #[test]
    fn the_proved_card_is_shelved_and_its_page_runs_in_order() {
        let mut app = library_app(after_the_proof(test_pack()));
        let id = open_on_the_proved_card(&mut app);

        let pack = test_pack();
        let shelf = words::<LibraryShelf>(&mut app);
        let name = play_name(&id, Some(&pack));
        assert_eq!(shelf[shelf.len() - 3..], ["PROVED", "Real science", name]);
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
    fn a_card_of_an_earlier_month_stays_on_the_shelf_with_this_months() {
        let mut first = after_the_proof(test_pack());
        run_to_close(&mut first);
        act_accepted(&mut first, HomeAction::CloseMonth);
        let kept = proved_card(first.ledger()).unwrap().to_owned();

        let mut app = library_app(month_after(&first));
        open_on(&mut app, None);
        assert_eq!(shelf_items(&mut app).pop().unwrap().1, kept);
        let shelf = words::<LibraryShelf>(&mut app);
        let name = play_name(&kept, first.pack());
        assert_eq!(shelf[shelf.len() - 3..], ["PROVED", "Real science", name]);

        let mut second = month_after(&first);
        dismiss_start_card(&mut second);
        run_quietly_to_tick(&mut second, dawn_of(16) + 1);
        ask(&mut second, "weather");
        run_to_close(&mut second);
        let new = proved_card(second.ledger()).unwrap().to_owned();
        let mut app = library_app(second);
        open_on(&mut app, None);
        let shelved = shelf_items(&mut app);
        let ids: Vec<&String> = shelved.iter().map(|(_, id)| id).collect();
        assert_eq!(ids[ids.len() - 2..], [&kept, &new]);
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
            "WHAT WAS KNOWN",
            "WHAT WAS FOUND",
            "WHY IT MATTERS",
            SHOW,
            "ARXIV ID",
            &card.prov.source_id,
            "PAPER LICENCE",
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

    const MARKED: &str = r"H$_2$S and NH$_4$SH poleward of $40^\circ$N, where $\alpha$ holds.";
    const LEGIBLE: &str = r"H₂S and NH₄SH poleward of 40°N, where $\alpha$ holds.";
    const READ_LEGIBLE: &str = "Read with legible symbols";
    const READ_EXACT: &str = "Read the exact text";

    /// The Library on the proved card, whose stored abstract holds maths marks.
    fn library_with_a_marked_abstract() -> (App, String) {
        let mut app = library_app(after_the_proof(test_pack()));
        let id = proved_id(&app);
        let mut pack = test_pack();
        let card = pack.cards.iter_mut().find(|card| card.id == id).unwrap();
        card.real.as_mut().unwrap().abstract_text = Some(MARKED.to_owned());
        app.insert_resource(HomePack(Ok(pack)));
        open_on(&mut app, Some(&id));
        (app, id)
    }

    fn click_the_switch(app: &mut App) {
        let switch = only::<abstract_display::SymbolSwitch>(app);
        click(app, switch);
    }

    /// The fold's words: its button, then what it has unfolded.
    fn fold_words(app: &mut App) -> Vec<String> {
        let toggle = only::<AbstractToggle>(app);
        let fold = parent_of(app, toggle);
        texts_below(app.world(), fold)
    }

    #[test]
    fn an_opened_abstract_shows_the_exact_text_first() {
        let (mut app, _) = library_with_a_marked_abstract();
        assert_eq!(fold_words(&mut app), [SHOW]);

        click_the_toggle(&mut app);

        assert_eq!(fold_words(&mut app), [HIDE, READ_LEGIBLE, MARKED]);
    }

    #[test]
    fn the_switch_reads_legible_symbols_and_back_in_place() {
        let (mut app, _) = library_with_a_marked_abstract();
        click_the_toggle(&mut app);
        let page = only::<LibraryPage>(&mut app);
        let read_to = ScrollPosition(Vec2::new(0.0, 40.0));
        app.world_mut().entity_mut(page).insert(read_to);
        let switch = only::<abstract_display::SymbolSwitch>(&mut app);

        click_the_switch(&mut app);
        assert_eq!(fold_words(&mut app), [HIDE, READ_EXACT, LEGIBLE]);
        click_the_switch(&mut app);
        assert_eq!(fold_words(&mut app), [HIDE, READ_LEGIBLE, MARKED]);

        assert_eq!(only::<abstract_display::SymbolSwitch>(&mut app), switch);
        assert_eq!(app.world().get::<ScrollPosition>(page).unwrap().y, 40.0);
    }

    #[test]
    fn reading_legible_symbols_leaves_the_stored_abstract_as_it_was() {
        let (mut app, id) = library_with_a_marked_abstract();
        click_the_toggle(&mut app);

        click_the_switch(&mut app);

        let toggle = only::<AbstractToggle>(&mut app);
        let kept = app.world().get::<AbstractToggle>(toggle).unwrap();
        assert_eq!(kept.0.as_bytes(), MARKED.as_bytes());
        let card = real_card(app.world().resource::<HomePack>(), &id).unwrap();
        let real = card.real.as_ref().unwrap();
        assert_eq!(real.abstract_text.as_deref(), Some(MARKED));
    }

    #[test]
    fn a_reopened_or_turned_to_abstract_starts_from_the_exact_text() {
        let (mut app, id) = library_with_a_marked_abstract();
        click_the_toggle(&mut app);
        click_the_switch(&mut app);

        click_the_toggle(&mut app);
        assert_eq!(fold_words(&mut app), [SHOW]);
        click_the_toggle(&mut app);
        assert_eq!(fold_words(&mut app), [HIDE, READ_LEGIBLE, MARKED]);

        click_the_switch(&mut app);
        choose(&mut app, "test:p1");
        choose(&mut app, &id);
        click_the_toggle(&mut app);
        assert_eq!(fold_words(&mut app), [HIDE, READ_LEGIBLE, MARKED]);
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
    fn the_library_the_player_opens_again_shows_in_full() {
        let mut app = library_app(day_one());
        add_ui_toggle(&mut app);
        open_on(&mut app, None);
        for away in [Showing::Minimized, Showing::Hidden] {
            put_away(&mut app, "library", away);
            open_on(&mut app, None);
            assert_eq!(showing(&mut app, "library"), Showing::InFull);
        }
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
        wheel_over(&mut app, window, line, MouseScrollUnit::Line, -1.0);
        assert!(app.world().get::<ScrollPosition>(page).unwrap().y > 0.0);
        assert_eq!(camera_distance(&mut app), before);

        wheel_over(&mut app, window, window, MouseScrollUnit::Line, 1.0);
        assert!(
            camera_distance(&mut app) < before,
            "off the Library the wheel zooms as before"
        );
    }
}
