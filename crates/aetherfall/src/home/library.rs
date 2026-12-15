//! The leads card at a question's Trial and the label pill it shares with the tree wall (M16 Task
//! 11; V3 L6055, MOCK TrialLeads). The Library's page joins them in M16 Task 12.
//!
//! The card follows the ledger: it shows while the Leads prompt is open, after a load too, with one
//! column per drawn lead. "Pick" sends `PickLead`; then the buttons go, and Close dismisses the
//! prompt. Esc puts the card aside with no command, and a click on the question's Bench hall brings
//! it back.

use af_home::{
    command::{HomeAction, Prompt},
    ledger::{Ledger, Project},
    question::QuestionJob,
    sim::HomeSim,
};
use bevy::{input::InputSystems, prelude::*, text::LineBreak, ui_widgets::Activate};
use gt_settings::{SettingsSystems, settings_closed};

use super::{
    HomeScene, HomeSystems,
    driver::{HomeGame, HomeLook},
    input::ShelfTool,
    layout::Place,
    pick::HomeSelection,
    reading::{LabelPillKind, LeadView, lead_view},
    text::{HomeText, bench_title, play_name, question_label},
};
use crate::{
    AppState,
    pause::pause_closed,
    ui_theme::{PILL_RADIUS, UiFont, UiTheme, card_spec, surface},
    widgets,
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

// The pill fits the tree wall's narrow cards, so it is tighter than the mockups' pill.
const PILL_PAD: UiRect = UiRect::axes(Val::Px(6.0), Val::Px(3.0));
const PILL_GAP_PX: f32 = 5.0;
const PILL_TEXT_PX: f32 = 12.0;
const ICON_PX: f32 = 14.0;
const STROKE_PX: f32 = 1.4;

/// The leads card, with every word it shows; it is spawned again when one changes.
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

/// Registers the leads card. It reads the Table's selection and the shelf tool, which the input
/// registers in play.
pub(super) fn add_library(app: &mut App) {
    app.init_resource::<LeadsView>()
        .init_resource::<HomeSelection>()
        .init_resource::<ShelfTool>()
        .add_systems(OnExit(AppState::Home), forget_the_leads_view)
        .add_systems(
            PreUpdate,
            put_the_leads_aside_on_escape
                .after(InputSystems)
                .before(SettingsSystems::Actions)
                .run_if(in_state(AppState::Home))
                .run_if(pause_closed)
                .run_if(settings_closed())
                .run_if(any_with_component::<LeadsCard>),
        )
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

/// Esc hides the card, sending nothing, and is spent here, so it does not also open the pause menu.
fn put_the_leads_aside_on_escape(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut view: ResMut<LeadsView>,
) {
    if keys.clear_just_pressed(KeyCode::Escape) {
        view.hidden = true;
    }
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
    let shown = cards.iter().next().map(|(_, card)| card);
    if shown == wanted.as_ref() {
        return;
    }
    for (card, _) in &cards {
        commands.entity(card).despawn();
    }
    if let Some(card) = wanted {
        spawn_leads_card(&mut commands, &theme, &look.text, card);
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
        widgets::label(
            self.theme,
            words,
            widgets::SMALL_TEXT_PX,
            UiFont::Body,
            UiTheme::SECONDARY_TEXT,
        )
    }
}

/// The card takes the pointer, so a click on it never reaches the Table below.
fn spawn_leads_card(commands: &mut Commands, theme: &UiTheme, text: &HomeText, card: LeadsCard) {
    let look = CardLook { theme, text };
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
    commands
        .spawn((
            HomeScene,
            widgets::panel_at(root),
            UiTransform::from_translation(Val2::percent(-50.0, -50.0)),
            GlobalZIndex(CARD_Z),
        ))
        .insert(Pickable::default())
        .with_children(|face| {
            spawn_card_heading(face, &look, &card);
            spawn_lead_columns(face, &look, &card);
            spawn_card_footer(face, &look, card.picked.as_deref());
        })
        .insert(card);
}

fn spawn_card_heading(face: &mut ChildSpawnerCommands, look: &CardLook, card: &LeadsCard) {
    face.spawn(look.title(look.text.line("leads_title"), TITLE_PX));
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
            spawn_pill_stroke(face, paint.stroke, paint.ink);
            face.spawn(widgets::label(
                theme,
                text,
                PILL_TEXT_PX,
                UiFont::BodyMedium,
                paint.ink,
            ));
        });
}

fn spawn_pill_stroke(face: &mut ChildSpawnerCommands, stroke: PillStroke, ink: Color) {
    let icon = Node {
        width: Val::Px(ICON_PX),
        height: Val::Px(ICON_PX),
        flex_shrink: 0.0,
        ..default()
    };
    face.spawn((stroke, icon, Pickable::IGNORE))
        .with_children(|icon| {
            for &segment in stroke.segments() {
                icon.spawn((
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
        time::dawn_of,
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
        fixtures::{assert_pill, family, texts_below},
        question_homes::{at_the_trial, before_the_trial},
        *,
    };
    use crate::{
        home::{
            driver::{HomePack, HomeSpeed},
            home_app_mounting, reach_tick,
        },
        tests::tap,
    };

    const DEFAULT_LINE: &str =
        "If neither is pressed by the next dawn, the first lead (Lead 1) is taken.";

    fn leads_app(sim: HomeSim) -> App {
        let mut app = home_app_mounting(sim, add_library);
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
                    spawn_leads_card(&mut commands, &theme, &look.text, card.clone());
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
    fn a_pills_segments_run_between_their_points() {
        for segment in BOOK.iter().chain(&SPARK) {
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
