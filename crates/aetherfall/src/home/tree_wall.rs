//! The tree wall: its panel of Planetary cards, a card dragged onto a Bench hall in the world or
//! onto one of the panel's hall targets, and a secondary click with one Bench selected (M10 Task
//! 11, MOCK TreeWall). Also the node the news digest fills on its title row (M22 Task 8).
//!
//! Beside the cards hangs the "Ask a question" tile (M16 Task 11; V3 L6054, L6060): a pressed tag
//! makes it a job to drag or right-click onto a Bench, exactly as a card's research.

use af_cards::{
    tags::{builtin_tags, tag as tag_row},
    use_row::Area,
};
use af_home::{
    command::HomeAction, ids::BenchId, jobs::JobChoice, ledger::Bench, question::last_day_to_ask,
    sim::HomeSim,
};
use bevy::{
    ecs::system::SystemParam,
    input::mouse::MouseScrollPixelsPerLine,
    picking::{hover::HoverMap, pointer::PointerId},
    prelude::*,
    text::{LineBreak, LineHeight},
    ui::{ComputedUiRenderTargetInfo, UiScale, UiSystems},
    ui_widgets::Activate,
};

use super::{
    BELOW_TOP_ROW_PX, HomeScene,
    driver::{HomeGame, HomeLook, HomeReplay, HomeSystems},
    escape::{ClosesOnEscape, EscapePressed},
    hud::area_ink,
    hud_format::whole_aether,
    input::{ClickSolids, place_under},
    layout::Place,
    library::spawn_label_pill,
    pick::HomeSelection,
    reading::LabelPillKind,
    text::{HomeText, area_name, offered_job_words},
    ui_toggle::HeaderIsFull,
    views::{CardView, can_pick_up, hall_lines, is_locked, target_name, tier2_header, tree_cards},
};
use crate::{
    AppState,
    ui_feedback::{Interactive, Lift, Skin},
    ui_theme::{
        ACTION_HEIGHT_PX, CAPTION_LINE_PX, CARD_INSET_PX, DISABLED_TEXT, Elevation, SECTION_GAP_PX,
        SURFACE_BORDER_PX, TITLE_TEXT_GAP_PX, UiFont, UiTheme, whole_rows,
    },
    widgets::{
        self, Draggable, PANEL_MARGIN_PX, SMALL_TEXT_PX, TEXT_PX, TextStyle, WindowHeader,
        styled_text,
    },
};

pub(super) const TREE_WALL_WINDOW: Draggable = Draggable("tree_wall");

/// The panel stands below the news digest's title row, which keeps the row under the date line.
const PANEL_TOP_PX: f32 = BELOW_TOP_ROW_PX + ACTION_HEIGHT_PX + PANEL_MARGIN_PX;
const KEY_LINE_ROOM_PX: f32 = 50.0;
const MIN_VIEWPORT_PX: f32 = 160.;
const SCROLL_LINE_PX: f32 = 40.;
const PANEL_MAX_WIDTH_PERCENT: f32 = 96.0;
const TIER_1_CARD_WIDTH_PX: f32 = 150.0;
/// A card a Bench can research says what each area gets, so it takes the room its held neighbours
/// can spare: the row is as wide as four equal cards.
const TOPIC_CARD_WIDTH_PX: f32 = 192.0;
const HELD_CARD_WIDTH_PX: f32 = 108.0;
const FIELD_WIDTH_PX: f32 = 120.0;
/// Leave two lines for the hint between Close and the first target.
const TARGET_WIDTH_PX: f32 = 284.0;
/// Wrap the targets before the hint gets squeezed into a narrow strip.
const HINT_WIDTH_PX: f32 = 240.0;
/// The centred panel leaves 61 px on either side at 1280, including room for
/// the window controls that hang beyond its right edge.
const TILE_WIDTH_PX: f32 = 336.0;
const TARGET_HEIGHT_PX: f32 = 52.0;
const TAG_HEIGHT_PX: f32 = 32.0;
const GAP_PX: f32 = 8.0;
const COLUMN_GAP_PX: f32 = CARD_INSET_PX;
/// Tier 2, the wider of the two tiers: two held cards and two topics.
const PLANETARY_WIDTH_PX: f32 =
    2.0 * HELD_CARD_WIDTH_PX + 2.0 * TOPIC_CARD_WIDTH_PX + 3.0 * SECTION_GAP_PX;
const CARDS_AND_TILE_WIDTH_PX: f32 = PLANETARY_WIDTH_PX + COLUMN_GAP_PX + TILE_WIDTH_PX;
/// The three columns side by side, inside the panel's padding and border.
const PANEL_WIDTH_PX: f32 = CARDS_AND_TILE_WIDTH_PX
    + FIELD_WIDTH_PX
    + COLUMN_GAP_PX
    + (CARD_INSET_PX + SURFACE_BORDER_PX) * 2.0;
/// The dragged card's ghost rides above every window and below the modals.
const GHOST_LAYER: i32 = widgets::FRONT_LAYER + 1;
/// The ghost hangs this far right of and below the pointer, so the drop place stays visible.
const GHOST_OFFSET_PX: Vec2 = Vec2::new(12.0, 12.0);
/// The five ring fields with no cards in the slice, in ring order (V2 L597, L1525).
const FIELD_KEYS: [&str; 5] = [
    "tree_wall.fields.0",
    "tree_wall.fields.1",
    "tree_wall.fields.2",
    "tree_wall.fields.3",
    "tree_wall.fields.4",
];

/// What picking hits of the UI: nodes, and text spans, which have no `Node`. The same rule as
/// `gt_hud`'s private `IsUi` (`crates/gt_hud/src/plugin.rs:91`).
type IsUi = Or<(With<Node>, With<TextSpan>)>;

/// The node on the tree wall's title row that the digest's button and switch fill (M22 Task 8).
#[derive(Component)]
pub struct NewsSlot;

/// Whether the tree wall's panel is open: a click on the board toggles it, Close shuts it.
#[derive(Resource, Default)]
pub struct TreeWallOpen(pub bool);

/// A card on the panel, by its discovery id.
#[derive(Component)]
pub struct TreeCard(pub String);

/// The "Ask a question" tile, with the tag pressed on it. It stands on the panel only in a home
/// that can ask.
#[derive(Component, Default)]
pub struct QuestionTile {
    pressed: Option<String>,
}

/// One of the tile's tag buttons, by its tag.
#[derive(Component)]
pub struct TagButton(pub String);

/// What the question tile says now; the tile is drawn again when it changes.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
enum QuestionStage {
    /// Before the day the question opens.
    Closed,
    /// Not asked yet: the tags can be pressed.
    Open,
    Asked {
        tag: String,
        paused: bool,
    },
}

impl QuestionStage {
    /// The question's stage, or `None` in a home that can never ask: its data offers none, or it
    /// runs on no pack with a card to lead with. A refused pack leaves the home with none
    /// (`HomePack`).
    fn of(sim: &HomeSim) -> Option<Self> {
        let ledger = sim.ledger();
        if let Some(question) = &ledger.question {
            let project = ledger.projects.get(&question.project);
            return Some(Self::Asked {
                tag: question.tag.clone(),
                paused: project.is_some_and(|project| project.bench.is_none()),
            });
        }
        if !can_ever_ask(sim) {
            return None;
        }
        Some(if ledger.day < sim.data().jobs.question.from_day {
            Self::Closed
        } else {
            Self::Open
        })
    }

    /// The tag a drop of the tile asks about: the pressed one while the question is open, and a
    /// paused question's own, which resumes it (HA 3.6).
    fn tag_to_ask(&self, pressed: Option<&str>) -> Option<String> {
        match self {
            Self::Open => pressed.map(str::to_owned),
            Self::Asked { tag, paused: true } => Some(tag.clone()),
            Self::Closed | Self::Asked { paused: false, .. } => None,
        }
    }
}

/// Whether this Month has a question to ask, today or later.
pub(super) fn can_ever_ask(sim: &HomeSim) -> bool {
    let rules = &sim.data().jobs.question;
    let has_a_lead = sim.unproved_cards().is_some_and(|pack| {
        pack.pool()
            .into_iter()
            .filter_map(|card| card.game.as_ref())
            .any(|game| game.field == rules.field && game.tier == rules.tier)
    });
    rules.offers > 0 && has_a_lead
}

/// One of the panel's two drop targets, standing for a Bench hall.
#[derive(Component)]
pub struct HallTarget(pub BenchId);

/// One of the five dim ring-field columns, by its `text.ron` key.
#[derive(Component)]
pub struct FieldColumn(pub &'static str);

/// The panel's root node.
#[derive(Component)]
struct TreeWallPanel {
    stacked_header: f32,
}

/// A card's state line, kept to the ledger.
#[derive(Component)]
struct CardStateLine(String);

/// A drop target's hall line, kept to the ledger.
#[derive(Component)]
struct TargetLine(BenchId);

/// The copy of a dragged card that follows the pointer; picking never sees it.
#[derive(Component)]
struct TreeGhost;

/// The panel's Close button.
#[derive(Component)]
pub(super) struct CloseTreeWall;

/// A pending drag of a card's or the tile's job, shared by the panel drop and the world drag-end
/// paths.
#[derive(Resource, Default)]
pub struct TreeDrag(Option<JobChoice>);

impl TreeDrag {
    /// Begin a primary drag of a job that can be picked up.
    /// Returns true when the caller should create the drag ghost.
    pub fn begin_primary(&mut self, job: &JobChoice, can_pick_up: bool) -> bool {
        if !can_pick_up || self.0.is_some() {
            return false;
        }
        self.0 = Some(job.clone());
        true
    }

    /// Clear the pending drag on a secondary press.
    pub fn cancel(&mut self) {
        self.0 = None;
    }

    /// Cancel any drag and assign a job that can be picked up to the sole selected Bench.
    /// Pickability comes from offers across all Benches. The sim checks the chosen Bench.
    pub fn click_secondary(
        &mut self,
        job: &JobChoice,
        can_pick_up: bool,
        selected_benches: &[BenchId],
    ) -> Option<HomeAction> {
        self.cancel();
        let [bench] = selected_benches else {
            return None;
        };
        can_pick_up.then(|| assign_job(*bench, job.clone()))
    }

    /// Resolve a primary drop on a panel target using the dragged job.
    /// Picking dispatches this before drag end, which finds the drag already consumed.
    pub fn drop_on_panel(
        &mut self,
        job: &JobChoice,
        target: BenchId,
        benches: &[Bench],
    ) -> Option<HomeAction> {
        self.finish(job, Some(target), benches)
    }

    /// End a primary drag. Pass a hall only for a world hit in the release frame.
    /// An outside release, a UI hit, or any other place ends the drag with no action.
    pub fn end_primary(
        &mut self,
        job: &JobChoice,
        world_hall: Option<BenchId>,
        benches: &[Bench],
    ) -> Option<HomeAction> {
        self.finish(job, world_hall, benches)
    }

    fn finish(
        &mut self,
        job: &JobChoice,
        target: Option<BenchId>,
        benches: &[Bench],
    ) -> Option<HomeAction> {
        if self.0.as_ref() != Some(job) {
            return None;
        }
        let job = self.0.take()?;
        let bench = target.filter(|id| benches.iter().any(|bench| bench.id == *id))?;
        Some(assign_job(bench, job))
    }
}

fn assign_job(bench: BenchId, job: JobChoice) -> HomeAction {
    // The driver stamps the action. The sim handles refusals such as WrongBench.
    HomeAction::Assign { bench, job }
}

/// Mounts the tree wall's panel and its pointer observers; the panel opens and closes with
/// `TreeWallOpen`, and its lines follow the ledger while it is open.
pub fn add_tree_wall(app: &mut App) {
    app.init_resource::<TreeWallOpen>()
        .init_resource::<TreeDrag>()
        .add_systems(OnExit(AppState::Home), close_on_leaving_home)
        .add_systems(
            PostUpdate,
            fit_wall
                .before(widgets::fit_full_headers)
                .after(super::hud::reserve_edges)
                .after(UiSystems::Propagate)
                .before(UiSystems::Layout),
        )
        .add_systems(
            Update,
            (
                mount_panel.run_if(resource_changed::<TreeWallOpen>),
                (show_panel_lines, show_question_tile)
                    .run_if(resource_exists_and_changed::<HomeGame>),
                show_the_pressed_tag,
            )
                .chain()
                .in_set(HomeSystems::Sync),
        );
}

/// The panel's scene nodes despawn with Home; the panel and any drag start fresh on return.
fn close_on_leaving_home(mut open: ResMut<TreeWallOpen>, mut drag: ResMut<TreeDrag>) {
    open.0 = false;
    drag.cancel();
}

fn mount_panel(
    open: Res<TreeWallOpen>,
    panels: Query<Entity, With<TreeWallPanel>>,
    ghosts: Query<Entity, With<TreeGhost>>,
    mut drag: ResMut<TreeDrag>,
    game: Res<HomeGame>,
    (look, theme): (Res<HomeLook>, Res<UiTheme>),
    mut commands: Commands,
) {
    if !open.0 {
        for panel in &panels {
            commands.entity(panel).despawn();
        }
        // Nothing is left that would hear the release of a dragged card.
        for ghost in &ghosts {
            commands.entity(ghost).despawn();
        }
        drag.cancel();
    } else if panels.is_empty() {
        let wall = WallLook {
            theme: &theme,
            text: &look.text,
            sim: &game.sim,
            ring_segments: look.table.ring.segments,
        };
        spawn_panel(&mut commands, wall);
    }
}

/// Rewrites each card's state line and each target's hall line only when it changes.
fn show_panel_lines(
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    mut states: Query<(&CardStateLine, &mut Text, &mut TextColor), Without<TargetLine>>,
    mut targets: Query<(&TargetLine, &mut Text), Without<CardStateLine>>,
) {
    if states.is_empty() && targets.is_empty() {
        return;
    }
    let cards = tree_cards(&game.sim, &look.text);
    for (line, mut text, mut ink) in &mut states {
        if let Some(card) = cards.iter().find(|card| card.id == line.0) {
            set_text(&mut text, &card.state_line);
            let wanted = state_ink(card);
            if ink.0 != wanted {
                ink.0 = wanted;
            }
        }
    }
    let halls = hall_lines(&game.sim, &look.text, look.table.ring.segments);
    for (line, mut text) in &mut targets {
        if let Some(hall) = halls.iter().find(|hall| hall.bench == line.0) {
            set_text(&mut text, &hall.line);
        }
    }
}

/// Draws the question tile again when its stage changes: on the day the question opens, and once it
/// is asked, stopped or resumed.
fn show_question_tile(
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
    tiles: Query<(Entity, &QuestionTile, &QuestionStage)>,
    mut commands: Commands,
) {
    for (entity, tile, shown) in &tiles {
        let Some(stage) = QuestionStage::of(&game.sim).filter(|stage| stage != shown) else {
            continue;
        };
        let wall = WallLook {
            theme: &theme,
            text: &look.text,
            sim: &game.sim,
            ring_segments: look.table.ring.segments,
        };
        commands
            .entity(entity)
            .despawn_children()
            .with_children(|face| spawn_question_lines(face, wall, &stage, tile))
            .insert(stage);
    }
}

/// The pressed tag wears the brass rim.
fn show_the_pressed_tag(
    tiles: Query<&QuestionTile, Changed<QuestionTile>>,
    mut buttons: Query<(&TagButton, &mut Skin)>,
) {
    let Ok(tile) = tiles.single() else {
        return;
    };
    for (button, mut skin) in &mut buttons {
        skin.set_if_neq(tag_skin(tile, &button.0));
    }
}

fn tag_skin(tile: &QuestionTile, tag: &str) -> Skin {
    Skin::Card {
        chosen: tile.pressed.as_deref() == Some(tag),
    }
}

fn set_text(text: &mut Text, line: &str) {
    if text.0 != line {
        text.0 = line.to_owned();
    }
}

/// The theme, the text and the Home game the panel is drawn from.
#[derive(Clone, Copy)]
struct WallLook<'a> {
    theme: &'a UiTheme,
    text: &'a HomeText,
    sim: &'a HomeSim,
    ring_segments: u16,
}

/// The header row, always in view, over the columns that scroll: the Planetary cards beside the
/// question tile and the five dim fields (MOCK TreeWall).
fn spawn_panel(commands: &mut Commands, wall: WallLook) {
    let cards = tree_cards(wall.sim, wall.text);
    commands
        .spawn((
            TreeWallPanel { stacked_header: 0. },
            HomeScene,
            TREE_WALL_WINDOW,
            HeaderIsFull,
            ClosesOnEscape,
            widgets::panel_at(panel_node()),
            UiTransform::from_translation(Val2::percent(-50.0, 0.0)),
        ))
        // The panel takes the pointer, so a release over it is never a release over the world.
        .insert(Pickable::default())
        .observe(close_on_escape)
        .with_children(|panel| {
            spawn_header_row(panel, wall);
            let mut scroll = panel.spawn(scrolling_columns());
            scroll.observe(scroll_columns);
            scroll.with_children(|columns| {
                let question = QuestionStage::of(wall.sim);
                let has_question = question.is_some();
                if let Some(stage) = question {
                    // Wrap the fields below both columns before the question wraps below the cards.
                    let pair = Node {
                        width: px(CARDS_AND_TILE_WIDTH_PX),
                        max_width: percent(100),
                        min_width: px(0),
                        ..column_row()
                    };
                    columns
                        .spawn((pair, Pickable::IGNORE))
                        .with_children(|pair| {
                            spawn_planetary_column(pair, wall, &cards);
                            spawn_question_tile(pair, wall, stage);
                        });
                } else {
                    spawn_planetary_column(columns, wall, &cards);
                }
                spawn_field_columns(columns, wall, has_question);
            });
            let viewport = scroll.id();
            panel.spawn(whole_rows::bottom_fade(
                viewport,
                CARD_INSET_PX,
                SECTION_GAP_PX,
            ));
        });
}

type WallPanels<'w, 's> = Query<
    'w,
    's,
    (
        &'static ComputedUiRenderTargetInfo,
        &'static ComputedNode,
        &'static Children,
        &'static mut TreeWallPanel,
        &'static mut Node,
    ),
>;

// Preserve the measured height of the top header while its contents wrap in the side column.
fn fit_wall(
    edges: Option<Res<widgets::HudEdges>>,
    mut panels: WallPanels,
    sizes: Query<&ComputedNode>,
    children: Query<&Children>,
    mut parts: Query<&mut Node, Without<TreeWallPanel>>,
) {
    let Ok((screen, frame, roots, mut wall, mut panel)) = panels.single_mut() else {
        return;
    };
    let height = screen.logical_size().y;
    let bottom = height
        - edges
            .as_ref()
            .map_or(KEY_LINE_ROOM_PX, |e| e.bottom.max(KEY_LINE_ROOM_PX));
    let top = if height <= super::SHORT_VIEW_PX {
        crate::frame_rate::BELOW_READOUT_PX
    } else {
        PANEL_TOP_PX
    };
    if panel.left == percent(50)
        && [px(PANEL_TOP_PX), px(crate::frame_rate::BELOW_READOUT_PX)].contains(&panel.top)
        && panel.top != px(top)
    {
        panel.top = px(top);
    }
    let available = (bottom - top).max(0.);
    let header = roots[0];
    let Ok(size) = sizes.get(header) else {
        return;
    };
    if panel.flex_direction == FlexDirection::Column {
        wall.stacked_header = (size.size().y * size.inverse_scale_factor()).ceil();
    }
    let inset = frame.content_inset();
    let insets = (inset.min_inset.y + inset.max_inset.y) * frame.inverse_scale_factor();
    let viewport = available - insets - wall.stacked_header - SECTION_GAP_PX;
    let beside = viewport < MIN_VIEWPORT_PX && panel.width == px(PANEL_WIDTH_PX);
    let fitted = Node {
        max_height: px(available),
        height: if beside { px(available) } else { Val::Auto },
        flex_direction: if beside {
            FlexDirection::RowReverse
        } else {
            FlexDirection::Column
        },
        ..panel.clone()
    };
    panel.set_if_neq(fitted);

    // Two 216 px Bench targets leave room for a full card in the adjacent viewport.
    const SIDE_PX: f32 = 2. * 216. + SECTION_GAP_PX;
    let Ok(row) = children.get(header) else {
        return;
    };
    let width = if beside { px(SIDE_PX) } else { Val::Auto };
    let Ok(mut title) = parts.get_mut(header) else {
        return;
    };
    if title.width == width {
        return;
    }
    title.width = width;
    title.align_content = AlignContent::FlexStart;
    // Only the first line in the side column shares space with the control strip.
    if let Ok(mut close) = parts.get_mut(row[1]) {
        close.margin.right = if beside {
            px(widgets::RoomBeside::EXTERNAL.extent().x)
        } else {
            px(0)
        };
    }
    if let Ok(mut fade) = parts.get_mut(roots[2]) {
        fade.right = px(CARD_INSET_PX + if beside { SIDE_PX + SECTION_GAP_PX } else { 0. });
    }
}

fn panel_node() -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: Val::Percent(50.0),
        top: Val::Px(PANEL_TOP_PX),
        width: Val::Px(PANEL_WIDTH_PX),
        max_width: percent(PANEL_MAX_WIDTH_PERCENT),
        flex_direction: FlexDirection::Column,
        padding: UiRect::axes(px(CARD_INSET_PX), px(SECTION_GAP_PX)),
        row_gap: px(SECTION_GAP_PX),
        column_gap: px(SECTION_GAP_PX),
        overflow: Overflow::clip(),
        ..default()
    }
}

fn column_row() -> Node {
    Node {
        flex_wrap: FlexWrap::Wrap,
        align_items: AlignItems::FlexStart,
        column_gap: px(COLUMN_GAP_PX),
        row_gap: px(SECTION_GAP_PX),
        ..default()
    }
}

/// The columns' row. It takes the pointer, so the wheel scrolls it between the cards too.
fn scrolling_columns() -> impl Bundle {
    (
        Node {
            min_height: px(MIN_VIEWPORT_PX),
            min_width: px(0),
            flex_grow: 1.,
            overflow: Overflow::scroll_y(),
            ..column_row()
        },
        Pickable::default(),
    )
}

/// Overlap successive clear views by a card title line, even on a short screen.
fn scroll_columns(
    mut event: On<PointerScroll>,
    conversion: Res<MouseScrollPixelsPerLine>,
    mut views: Query<(&ComputedNode, &mut ScrollPosition)>,
) {
    const LINE_PX: f32 = 22.;
    let Ok((view, mut scroll)) = views.get_mut(event.entity) else {
        return;
    };
    event.propagate(false);
    let height = view.size().y * view.inverse_scale_factor;
    let step = (height - whole_rows::FADE_PX - LINE_PX).max(SCROLL_LINE_PX);
    let end = (view.content_size().y * view.inverse_scale_factor - height).max(0.);
    // All wheel events before the next layout share one step.
    let offset = view.scroll_position.y * view.inverse_scale_factor;
    let mut delta = event.to_pixels(&conversion).y;
    if event.unit == bevy::input::mouse::MouseScrollUnit::Line && delta != 0. {
        delta = delta.signum() * delta.abs().max(SCROLL_LINE_PX);
    }
    let next = scroll.y.min(end) - delta;
    scroll.y = next.clamp(offset - step, offset + step).clamp(0., end);
}

/// The title, Close, the hint and the two hall targets, which stay in view however far the columns
/// are scrolled.
fn spawn_header_row(panel: &mut ChildSpawnerCommands, wall: WallLook) {
    let header = (WindowHeader, wrapping_row());
    panel.spawn(header).with_children(|row| {
        row.spawn(styled_text(
            wall.theme,
            wall.text.line("tree_wall.title"),
            TextStyle::WindowTitle,
        ))
        .insert(TextLayout::no_wrap());
        row.spawn(widgets::secondary_button(
            wall.theme,
            wall.text.line("tree_wall.close"),
            CloseTreeWall,
        ))
        .observe(close_panel);
        spawn_hint(row, wall);
        row.spawn((
            Node {
                width: px(2. * TARGET_WIDTH_PX + SECTION_GAP_PX),
                max_width: percent(100),
                min_width: px(0),
                ..widgets::action_row()
            },
            Pickable::IGNORE,
        ))
        .with_children(|targets| {
            for hall in hall_lines(wall.sim, wall.text, wall.ring_segments) {
                spawn_target(targets, wall, hall.bench, &hall.line);
            }
        });
    });
}

fn wrapping_row() -> Node {
    Node {
        flex_wrap: FlexWrap::Wrap,
        row_gap: px(SECTION_GAP_PX),
        ..widgets::action_row()
    }
}

/// The hint wraps in the width the rest of the header row leaves.
fn spawn_hint(row: &mut ChildSpawnerCommands, wall: WallLook) {
    let rest_of_the_row = Node {
        flex_grow: 1.0,
        flex_basis: px(HINT_WIDTH_PX),
        min_width: Val::Px(0.0),
        ..default()
    };
    row.spawn((rest_of_the_row, Pickable::IGNORE))
        .with_child(styled_text(
            wall.theme,
            wall.text.line("tree_wall.hint"),
            TextStyle::Note,
        ));
}

fn close_panel(_activate: On<Activate>, mut open: ResMut<TreeWallOpen>) {
    open.0 = false;
}

fn close_on_escape(_escape: On<EscapePressed>, mut open: ResMut<TreeWallOpen>) {
    open.0 = false;
}

/// Tier 2 shares the Planetary heading so its open card is in reach before scrolling.
fn spawn_planetary_column(columns: &mut ChildSpawnerCommands, wall: WallLook, cards: &[CardView]) {
    let column = Node {
        width: px(PLANETARY_WIDTH_PX),
        max_width: percent(100),
        min_width: px(0),
        ..widgets::action_column()
    };
    columns
        .spawn((column, Pickable::IGNORE))
        .with_children(|planetary| {
            let heading = Node {
                justify_content: JustifyContent::SpaceBetween,
                ..wrapping_row()
            };
            planetary
                .spawn((heading, Pickable::IGNORE))
                .with_children(|row| {
                    row.spawn(styled_text(
                        wall.theme,
                        wall.text.line("tree_wall.pla_header"),
                        TextStyle::Section,
                    ));
                    row.spawn(styled_text(
                        wall.theme,
                        tier2_header(wall.sim, wall.text),
                        TextStyle::Note,
                    ));
                });
            for tier in [2, 1] {
                if tier == 1 {
                    planetary.spawn(styled_text(
                        wall.theme,
                        wall.text.line("tree_wall.tier1"),
                        TextStyle::Note,
                    ));
                }
                planetary.spawn(cards_row()).with_children(|row| {
                    for card in cards.iter().filter(|card| card.tier == tier) {
                        spawn_card(row, wall, card);
                    }
                });
            }
        });
}

fn cards_row() -> impl Bundle {
    (
        Node {
            align_items: AlignItems::Stretch,
            ..wrapping_row()
        },
        Pickable::IGNORE,
    )
}

fn card_width_px(card: &CardView, is_topic: bool) -> f32 {
    match (card.tier, is_topic) {
        (_, true) => TOPIC_CARD_WIDTH_PX,
        (2, false) => HELD_CARD_WIDTH_PX,
        _ => TIER_1_CARD_WIDTH_PX,
    }
}

/// The card's id and its name, on one line where both fit.
fn spawn_card_heading(face: &mut ChildSpawnerCommands, wall: WallLook, card: &CardView) {
    let row = Node {
        flex_wrap: FlexWrap::Wrap,
        align_items: AlignItems::Center,
        column_gap: px(TITLE_TEXT_GAP_PX),
        row_gap: px(TITLE_TEXT_GAP_PX),
        ..default()
    };
    face.spawn((row, Pickable::IGNORE)).with_children(|row| {
        row.spawn(styled_text(wall.theme, card.id.clone(), TextStyle::Figure))
            .insert((TextLayout::no_wrap(), LineHeight::Px(CAPTION_LINE_PX)));
        let mut name = row.spawn(styled_text(
            wall.theme,
            card.name.clone(),
            TextStyle::CardTitle,
        ));
        name.insert(TextLayout::linebreak(LineBreak::WordBoundary));
        if is_locked(wall.sim.data(), &card.id) {
            name.insert(TextColor(DISABLED_TEXT));
        }
    });
}

/// One card: id, name, a research topic's fiction label (R114), state, the common use's text and
/// what each area gets or the areas in words. Only the card node takes the pointer, so a drag that
/// begins anywhere on it drags the card.
fn spawn_card(row: &mut ChildSpawnerCommands, wall: WallLook, card: &CardView) {
    let is_topic = wall.sim.data().jobs.research.topic(&card.id).is_some();
    let node = Node {
        width: px(card_width_px(card, is_topic)),
        flex_shrink: 0.0,
        flex_direction: FlexDirection::Column,
        row_gap: px(TITLE_TEXT_GAP_PX),
        ..default()
    };
    row.spawn((TreeCard(card.id.clone()), widgets::card_at(node)))
        .insert(Pickable::default())
        .observe(pick_up_card)
        .observe(move_ghost)
        .observe(release_card)
        .observe(assign_on_secondary_click)
        .with_children(|face| {
            spawn_card_heading(face, wall, card);
            if is_topic {
                let words = wall.text.line("fiction_label");
                spawn_label_pill(
                    face,
                    wall.theme,
                    LabelPillKind::Fiction,
                    words,
                    widgets::BadgeForm::TreeCard,
                );
            }
            face.spawn((
                CardStateLine(card.id.clone()),
                styled_text(wall.theme, card.state_line.clone(), TextStyle::Body),
            ))
            .insert(TextColor(state_ink(card)));
            face.spawn(styled_text(wall.theme, card.body.clone(), TextStyle::Body));
            spawn_areas(face, wall, card);
        });
}

/// The areas in words, each in its area's colour as a second cue; a held card names none. A card
/// that can be picked up says what each area gets, a line each.
fn spawn_areas(face: &mut ChildSpawnerCommands, wall: WallLook, card: &CardView) {
    if !card.brings.is_empty() {
        spawn_area_brings(face, wall, &card.brings);
        return;
    }
    if card.areas.is_empty() {
        face.spawn(styled_text(
            wall.theme,
            wall.text.line("tree_wall.no_areas"),
            TextStyle::Body,
        ));
        return;
    }
    let row = Node {
        flex_wrap: FlexWrap::Wrap,
        column_gap: px(TITLE_TEXT_GAP_PX),
        ..default()
    };
    face.spawn((row, Pickable::IGNORE)).with_children(|areas| {
        for &area in &card.areas {
            areas
                .spawn(styled_text(
                    wall.theme,
                    area_name(area, wall.text),
                    TextStyle::Body,
                ))
                .insert(TextColor(area_ink(area)));
        }
    });
}

fn spawn_area_brings(face: &mut ChildSpawnerCommands, wall: WallLook, brings: &[(Area, String)]) {
    for (area, line) in brings {
        face.spawn(styled_text(wall.theme, line.clone(), TextStyle::Body))
            .insert((
                TextColor(area_ink(*area)),
                TextLayout::linebreak(LineBreak::WordBoundary),
            ));
    }
}

/// A card that can be picked up reads in brass; the words say which.
fn state_ink(card: &CardView) -> Color {
    if card.can_pick_up {
        UiTheme::ACCENT
    } else {
        UiTheme::SECONDARY_TEXT
    }
}

/// The question tile, raised as the cards beside it and dragged as they are.
fn spawn_question_tile(columns: &mut ChildSpawnerCommands, wall: WallLook, stage: QuestionStage) {
    let node = Node {
        width: px(TILE_WIDTH_PX),
        max_width: percent(100),
        flex_shrink: 0.0,
        ..widgets::action_column()
    };
    let tile = QuestionTile::default();
    let mut spawned = columns.spawn(widgets::card_at(node));
    // The third button must clear the bottom of the scroll viewport at 720p.
    spawned.entry::<Node>().and_modify(|mut node| {
        node.padding = UiRect::all(px(SECTION_GAP_PX));
    });
    spawned.insert(Pickable::default());
    spawned
        .observe(pick_up_card)
        .observe(move_ghost)
        .observe(release_card)
        .observe(assign_on_secondary_click)
        .with_children(|face| spawn_question_lines(face, wall, &stage, &tile))
        .insert((tile, stage));
}

/// The tile's title over what its stage says.
fn spawn_question_lines(
    face: &mut ChildSpawnerCommands,
    wall: WallLook,
    stage: &QuestionStage,
    tile: &QuestionTile,
) {
    let question = &wall.sim.data().jobs.question;
    face.spawn(styled_text(
        wall.theme,
        wall.text.line("jobs.ask_question"),
        TextStyle::CardTitle,
    ));
    if matches!(stage, QuestionStage::Open) {
        spawn_question_tags(face, wall, tile);
    }
    let subtitle = wall
        .text
        .line("tile_subtitle")
        .replace("{tier}", &question.tier.to_string());
    spawn_tile_line(face, wall, subtitle);
    match stage {
        QuestionStage::Closed => {
            let opens = wall.text.line("tile_opens");
            let opens = opens.replace("{day}", &question.from_day.to_string());
            spawn_tile_line(face, wall, opens);
        }
        QuestionStage::Open => {
            let terms = std::iter::once(question_terms(wall));
            for line in terms.chain(question_costs(wall)) {
                spawn_tile_line(face, wall, line);
            }
        }
        QuestionStage::Asked { tag, paused } => {
            let asked = wall.text.line("tile_asked").replace("{tag}", tag);
            spawn_tile_line(face, wall, asked);
            if *paused {
                spawn_tile_line(face, wall, wall.text.line("tile_paused").to_owned());
            }
        }
    }
}

/// Keep all three tags ahead of the scrolling terms (V3 L6054, L6060).
fn spawn_question_tags(face: &mut ChildSpawnerCommands, wall: WallLook, tile: &QuestionTile) {
    face.spawn((widgets::action_column(), Pickable::IGNORE))
        .with_children(|tags| {
            let rows = builtin_tags();
            for id in &wall.sim.data().jobs.question.tags {
                let areas = tag_row(&rows, id).map_or_else(String::new, |row| {
                    row.areas.map(|area| area_name(area, wall.text)).join(", ")
                });
                spawn_tag_button(tags, wall, tile, id, areas);
            }
        });
}

/// The last day to ask without and with Season Tables.
fn question_terms(wall: WallLook) -> String {
    let data = wall.sim.data();
    wall.text
        .line("tile_last_day")
        .replace("{day}", &last_day_to_ask(data, false).to_string())
        .replace("{tables_day}", &last_day_to_ask(data, true).to_string())
}

/// What asking costs, its length under Season Tables, and how to fund it.
fn question_costs(wall: WallLook) -> [String; 3] {
    let question = &wall.sim.data().jobs.question;
    // The price does not hang on the tag.
    let price = wall
        .sim
        .price(&JobChoice::AskQuestion { tag: String::new() });
    [
        wall.text
            .line("tile_cost")
            .replace("{aether}", &whole_aether(price).to_string())
            .replace("{days}", &question.bench_days.to_string()),
        wall.text
            .line("tile_tables")
            .replace("{days}", &question.tables_bench_days.to_string()),
        wall.text.line("tile_hint").to_owned(),
    ]
}

fn spawn_tile_line(face: &mut ChildSpawnerCommands, wall: WallLook, line: String) {
    face.spawn(styled_text(wall.theme, line, TextStyle::Body));
}

/// A tag beside its three areas in words. A drag that begins on it belongs to the button, whose
/// widget also keeps the drag's end from the tile.
fn spawn_tag_button(
    tags: &mut ChildSpawnerCommands,
    wall: WallLook,
    tile: &QuestionTile,
    tag: &str,
    areas: String,
) {
    let node = Node {
        min_height: px(TAG_HEIGHT_PX),
        padding: widgets::CHIP_PADDING,
        ..widgets::action_row()
    };
    tags.spawn((
        bevy::ui_widgets::Button,
        TagButton(tag.to_owned()),
        Interactive,
        Lift::card(),
        tag_skin(tile, tag),
        node,
    ))
    .observe(press_tag)
    .observe(|mut start: On<PointerDragStart>| start.propagate(false))
    .with_children(|face| {
        face.spawn(widgets::label(
            wall.theme,
            tag,
            SMALL_TEXT_PX,
            UiFont::BodyMedium,
            UiTheme::PRIMARY_TEXT,
        ));
        face.spawn(widgets::wrapped_label(
            wall.theme,
            areas,
            SMALL_TEXT_PX,
            UiFont::Body,
            UiTheme::SECONDARY_TEXT,
        ));
    });
}

/// A pressed tag stays pressed until another is.
fn press_tag(
    activate: On<Activate>,
    buttons: Query<&TagButton>,
    mut tiles: Query<&mut QuestionTile>,
) {
    let Ok(button) = buttons.get(activate.entity) else {
        return;
    };
    for mut tile in &mut tiles {
        tile.pressed = Some(button.0.clone());
    }
}

/// The five ring fields, dim and empty in the slice (V2 L1525).
fn spawn_field_columns(columns: &mut ChildSpawnerCommands, wall: WallLook, has_question: bool) {
    // At full width only one field fits per line. Below the question all five fit
    // across, leaving the last question line visible at the end of the scroll.
    let fields = Node {
        width: px(FIELD_WIDTH_PX),
        flex_grow: if has_question { 1.0 } else { 0.0 },
        flex_wrap: FlexWrap::Wrap,
        column_gap: px(GAP_PX),
        row_gap: px(GAP_PX),
        ..default()
    };
    columns
        .spawn((fields, Pickable::IGNORE))
        .with_children(|fields| {
            for key in FIELD_KEYS {
                spawn_field_column(fields, wall, FieldColumn(key));
            }
        });
}

fn spawn_field_column(fields: &mut ChildSpawnerCommands, wall: WallLook, field: FieldColumn) {
    let mut node = Node {
        width: Val::Px(FIELD_WIDTH_PX),
        padding: UiRect::all(Val::Px(GAP_PX)),
        ..default()
    };
    let well = Elevation::Flush.components(&mut node);
    let name = wall.text.line(field.0);
    fields
        .spawn((field, node, well, Pickable::IGNORE))
        .with_child(widgets::label(
            wall.theme,
            name,
            SMALL_TEXT_PX,
            UiFont::Body,
            DISABLED_TEXT,
        ));
}

/// A drop target: the hall's name over its live hall line. A drop anywhere on it reaches its
/// observer, since the drop propagates from its child nodes.
fn spawn_target(targets: &mut ChildSpawnerCommands, wall: WallLook, bench: BenchId, line: &str) {
    let node = Node {
        width: px(TARGET_WIDTH_PX),
        min_height: px(TARGET_HEIGHT_PX),
        min_width: px(0),
        flex_direction: FlexDirection::Column,
        justify_content: JustifyContent::Center,
        ..default()
    };
    let mut target = targets.spawn((HallTarget(bench), widgets::card_at(node)));
    // Keep the side inset and centre the two lines in the compact header.
    target.entry::<Node>().and_modify(|mut node| {
        node.padding = UiRect::horizontal(px(CARD_INSET_PX));
    });
    target
        .insert(Pickable::default())
        .observe(drop_on_target)
        .with_children(|target| {
            target.spawn(styled_text(
                wall.theme,
                target_name(bench, wall.text),
                TextStyle::CardTitle,
            ));
            target.spawn((
                TargetLine(bench),
                styled_text(wall.theme, line, TextStyle::Body),
            ));
        });
}

/// The jobs the panel hands out: a card's research, and the question on the tile's tag.
#[derive(SystemParam)]
struct WallJobs<'w, 's> {
    cards: Query<'w, 's, &'static TreeCard>,
    tiles: Query<'w, 's, (&'static QuestionTile, &'static QuestionStage)>,
    parents: Query<'w, 's, &'static ChildOf>,
}

impl WallJobs<'_, '_> {
    /// The job of the card or the tile `entity`; the tile has one only with a tag to ask about.
    fn of(&self, entity: Entity) -> Option<JobChoice> {
        if let Ok(card) = self.cards.get(entity) {
            return Some(JobChoice::Research {
                discovery: card.0.clone(),
            });
        }
        let (tile, stage) = self.tiles.get(entity).ok()?;
        let tag = stage.tag_to_ask(tile.pressed.as_deref())?;
        Some(JobChoice::AskQuestion { tag })
    }

    /// The job of `entity` or of its nearest ancestor with one.
    fn around(&self, entity: Entity) -> Option<JobChoice> {
        std::iter::once(entity)
            .chain(self.parents.iter_ancestors(entity))
            .find_map(|entity| self.of(entity))
    }
}

/// The orders the tree wall gives: the drag, the outbox and the replay guard.
#[derive(SystemParam)]
struct TreeOrders<'w> {
    drag: ResMut<'w, TreeDrag>,
    game: ResMut<'w, HomeGame>,
    replay: Option<Res<'w, HomeReplay>>,
}

impl TreeOrders<'_> {
    fn can_pick_up(&self, job: &JobChoice) -> bool {
        match job {
            JobChoice::Research { discovery } => can_pick_up(&self.game.sim, discovery),
            // The tile has a job only while the question can be asked. The sim refuses a busy
            // Bench.
            JobChoice::AskQuestion { .. } => true,
            JobChoice::MendingNets | JobChoice::ReadyUse { .. } => false,
        }
    }

    fn benches(&self) -> [Bench; 2] {
        self.game.sim.ledger().benches
    }

    /// Pushes the order once; a replay plays its log's orders only, so it pushes none.
    fn push(&mut self, action: Option<HomeAction>) {
        let Some(action) = action else {
            return;
        };
        if self.replay.is_some() {
            info!("Home replay: the tree wall gives no order ({action:?})");
            return;
        }
        self.game.outbox.push(action);
    }
}

/// A primary drag of a card that can be picked up, or of the tile with a tag pressed, takes its job
/// and spawns its ghost; any other drag does nothing (R22).
fn pick_up_card(
    start: On<PointerDragStart>,
    jobs: WallJobs,
    mut orders: TreeOrders,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
    scale: Option<Res<UiScale>>,
    mut commands: Commands,
) {
    if start.button != PointerButton::Primary {
        return;
    }
    let Some(job) = jobs.of(start.entity) else {
        return;
    };
    let can_pick_up = orders.can_pick_up(&job);
    if orders.drag.begin_primary(&job, can_pick_up) {
        let name = offered_job_words(&orders.game.sim, &job, &look.text).label;
        let at = ghost_at(start.pointer.position, scale.as_deref());
        commands.spawn(ghost(&theme, &name, at));
    }
}

/// The ghost: a chip with the job's name that follows the pointer and ignores picking.
fn ghost(theme: &UiTheme, name: &str, at: Vec2) -> impl Bundle {
    let node = Node {
        position_type: PositionType::Absolute,
        left: Val::Px(at.x),
        top: Val::Px(at.y),
        ..default()
    };
    (
        TreeGhost,
        HomeScene,
        GlobalZIndex(GHOST_LAYER),
        widgets::chip_at(
            node,
            widgets::label(
                theme,
                name,
                TEXT_PX,
                UiFont::BodyMedium,
                UiTheme::PRIMARY_TEXT,
            ),
        ),
    )
}

/// Where the ghost's corner stands for a pointer position, in UI pixels.
fn ghost_at(pointer: Vec2, scale: Option<&UiScale>) -> Vec2 {
    let scale = scale.map_or(1.0, |scale| scale.0);
    (pointer + GHOST_OFFSET_PX) / scale
}

fn move_ghost(
    drag: On<PointerDrag>,
    scale: Option<Res<UiScale>>,
    mut ghosts: Query<&mut Node, With<TreeGhost>>,
) {
    if drag.button != PointerButton::Primary {
        return;
    }
    let at = ghost_at(drag.pointer.position, scale.as_deref());
    for mut node in &mut ghosts {
        node.left = Val::Px(at.x);
        node.top = Val::Px(at.y);
    }
}

/// A drop on a hall target assigns the dragged card's or tile's job to its Bench. Picking sends the
/// drop before the drag end, so the drag is spent here and the drag end gives nothing more.
fn drop_on_target(
    drop: On<PointerDragDrop>,
    targets: Query<&HallTarget>,
    jobs: WallJobs,
    mut orders: TreeOrders,
) {
    if drop.button != PointerButton::Primary {
        return;
    }
    let (Ok(target), Some(job)) = (targets.get(drop.entity), jobs.around(drop.dropped)) else {
        return;
    };
    let benches = orders.benches();
    let action = orders.drag.drop_on_panel(&job, target.0, &benches);
    orders.push(action);
}

/// The primary release ends the drag: the ghost goes, and a drag no target took assigns the
/// Bench whose hall lies under a release over the world. Anything else gives no order, and neither
/// does a tile whose question was asked or closed during the drag.
fn release_card(
    end: On<PointerDragEnd>,
    jobs: WallJobs,
    ghosts: Query<Entity, With<TreeGhost>>,
    world: WorldUnderPointer,
    mut orders: TreeOrders,
    mut commands: Commands,
) {
    if end.button != PointerButton::Primary {
        return;
    }
    for ghost in &ghosts {
        commands.entity(ghost).despawn();
    }
    let Some(job) = jobs.of(end.entity) else {
        orders.drag.cancel();
        return;
    };
    let hall = world.hall_under(end.pointer.id, end.pointer.position);
    let benches = orders.benches();
    let action = orders.drag.end_primary(&job, hall, &benches);
    orders.push(action);
}

/// A secondary click on a card that can be picked up, or on the tile with a tag pressed, assigns
/// its job to the one selected Bench (H29). Any secondary click ends a drag.
fn assign_on_secondary_click(
    click: On<PointerClick>,
    jobs: WallJobs,
    selection: Res<HomeSelection>,
    mut orders: TreeOrders,
) {
    if click.button != PointerButton::Secondary {
        return;
    }
    let Some(job) = jobs.of(click.entity) else {
        orders.drag.cancel();
        return;
    };
    let can_pick_up = orders.can_pick_up(&job);
    let action = orders
        .drag
        .click_secondary(&job, can_pick_up, &selection.benches);
    orders.push(action);
}

/// This frame's picking hover and the home camera: what a release lands on in the world.
#[derive(SystemParam)]
struct WorldUnderPointer<'w, 's> {
    hover: Option<Res<'w, HoverMap>>,
    ui: Query<'w, 's, (), IsUi>,
    cameras: Query<'w, 's, (&'static Camera, &'static GlobalTransform), With<Camera3d>>,
    solids: ClickSolids<'w, 's>,
}

impl WorldUnderPointer<'_, '_> {
    /// The Bench whose hall lies under `position`, for a release over the world only.
    fn hall_under(&self, pointer: PointerId, position: Vec2) -> Option<BenchId> {
        if !self.over_the_world(pointer) {
            return None;
        }
        let (camera, eye) = self.cameras.single().ok()?;
        match place_under(camera, eye, position, self.solids.now())? {
            Place::BenchHall(bench) => Some(bench),
            _ => None,
        }
    }

    /// Over the world: this frame's hover holds a hit and none on the UI. `HoverMap` is filled
    /// earlier in the same picking chain that sends the drag end, so it is current; `gt_hud`'s
    /// `WorldInput.pointer` is not (it keeps a press where it began, and it is read after
    /// picking). Without a hover map, as with picking off, nothing is over the world.
    fn over_the_world(&self, pointer: PointerId) -> bool {
        self.hover
            .as_deref()
            .and_then(|hover| hover.get(&pointer))
            .is_some_and(|hits| !hits.is_empty() && !hits.keys().any(|hit| self.ui.contains(*hit)))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use crate::camera::wheel_tests::camera_distance;
    use af_cards::{pack::SlicePack, testkit::test_pack};
    use af_home::{
        command::HomeRefusal,
        data::HomeData,
        testkit::{home, home_with, run_to_tick, start_day1},
        time::dawn_of,
    };
    use bevy::{
        camera::NormalizedRenderTarget,
        ecs::system::RunSystemOnce,
        input::{
            mouse::{MouseScrollUnit, MouseWheel},
            touch::TouchPhase,
        },
        input_focus::InputFocusPlugin,
        picking::{
            backend::HitData,
            events::{Pointer, PointerState},
            pointer::Location,
        },
        ui::UiGlobalTransform,
        ui_widgets::MenuPlugin,
        window::WindowRef,
    };
    use gt_hud::WorldInput;

    use super::*;
    use crate::{
        home::{
            cards::card_homes::weighed_salt_sim,
            driver::HomePack,
            home_app_mounting,
            hud::{HomeNotice, add_hud},
            input::test_view,
            library::{
                PillStroke,
                fixtures::{assert_pill, texts_below},
                question_homes::{SETUP, ask, day16},
            },
            live_home_app,
            refusal::home_refusal_line,
            texts,
        },
        tests::Scratch,
        widgets::ui_fixtures::{
            add_ui_layout, header_of, load_theme_fonts, open_the_screen, point_at, window_named,
        },
    };

    const LONG_COUNT: &str = "PLA-2c";
    const BENCH_1: BenchId = BenchId(0);
    const BENCH_2: BenchId = BenchId(1);
    const BENCHES: [Bench; 2] = [
        Bench {
            id: BENCH_1,
            project: None,
            away: None,
        },
        Bench {
            id: BENCH_2,
            project: None,
            away: None,
        },
    ];

    fn research(discovery: &str) -> JobChoice {
        JobChoice::Research {
            discovery: discovery.to_owned(),
        }
    }

    fn dragging_long_count() -> TreeDrag {
        let mut drag = TreeDrag::default();
        assert!(drag.begin_primary(&research(LONG_COUNT), true));
        drag
    }

    fn assign(bench: BenchId) -> HomeAction {
        assign_job(bench, research(LONG_COUNT))
    }

    #[test]
    fn panel_drop_assigns_once_even_if_drop_bubbles_and_drag_end_follows() {
        let mut drag = dragging_long_count();
        assert_eq!(
            drag.drop_on_panel(&research(LONG_COUNT), BENCH_1, &BENCHES),
            Some(assign(BENCH_1))
        );
        assert_eq!(
            drag.drop_on_panel(&research(LONG_COUNT), BENCH_1, &BENCHES),
            None
        );
        assert_eq!(
            drag.end_primary(&research(LONG_COUNT), Some(BENCH_2), &BENCHES),
            None
        );
    }

    #[test]
    fn hall_release_assigns_once_and_leaves_bench_eligibility_to_the_sim() {
        for bench in [BENCH_1, BENCH_2] {
            let mut drag = dragging_long_count();
            assert_eq!(
                drag.end_primary(&research(LONG_COUNT), Some(bench), &BENCHES),
                Some(assign(bench))
            );
            assert_eq!(
                drag.end_primary(&research(LONG_COUNT), Some(bench), &BENCHES),
                None
            );
        }
    }

    #[test]
    fn release_outside_clears_the_drag() {
        let mut drag = dragging_long_count();
        assert_eq!(
            drag.end_primary(&research(LONG_COUNT), None, &BENCHES),
            None
        );
        assert_eq!(
            drag.end_primary(&research(LONG_COUNT), Some(BENCH_1), &BENCHES),
            None
        );
    }

    #[test]
    fn right_button_cancellation_ignores_the_later_primary_release() {
        let mut drag = dragging_long_count();
        drag.cancel();
        assert_eq!(
            drag.drop_on_panel(&research(LONG_COUNT), BENCH_1, &BENCHES),
            None
        );
        assert_eq!(
            drag.end_primary(&research(LONG_COUNT), Some(BENCH_1), &BENCHES),
            None
        );
        assert!(drag.begin_primary(&research(LONG_COUNT), true));
    }

    #[test]
    fn secondary_click_assigns_to_the_sole_selected_bench_including_bench_2() {
        let mut drag = TreeDrag::default();
        for bench in [BENCH_1, BENCH_2] {
            assert_eq!(
                drag.click_secondary(&research(LONG_COUNT), true, &[bench]),
                Some(assign(bench))
            );
        }
    }

    #[test]
    fn secondary_click_with_zero_or_multiple_selected_benches_only_cancels() {
        for selected in [&[][..], &[BENCH_1, BENCH_2][..]] {
            let mut drag = dragging_long_count();
            assert_eq!(
                drag.click_secondary(&research(LONG_COUNT), true, selected),
                None
            );
            assert_eq!(
                drag.end_primary(&research(LONG_COUNT), Some(BENCH_1), &BENCHES),
                None
            );
        }
    }

    #[test]
    fn secondary_click_on_a_locked_card_only_cancels() {
        let mut drag = dragging_long_count();
        assert_eq!(
            drag.click_secondary(&research("PLA-2d"), false, &[BENCH_1]),
            None
        );
        assert_eq!(
            drag.end_primary(&research(LONG_COUNT), Some(BENCH_1), &BENCHES),
            None
        );
    }

    #[test]
    fn secondary_assignment_cancels_the_drag_and_ignores_its_release() {
        let mut drag = dragging_long_count();
        assert_eq!(
            drag.click_secondary(&research(LONG_COUNT), true, &[BENCH_1]),
            Some(assign(BENCH_1))
        );
        assert_eq!(
            drag.drop_on_panel(&research(LONG_COUNT), BENCH_1, &BENCHES),
            None
        );
        assert_eq!(
            drag.end_primary(&research(LONG_COUNT), Some(BENCH_2), &BENCHES),
            None
        );
        assert!(drag.begin_primary(&research(LONG_COUNT), true));
    }

    #[test]
    fn unknown_bench_targets_consume_the_release_without_assigning() {
        let unknown = BenchId(2);
        let mut drag = dragging_long_count();
        assert_eq!(
            drag.drop_on_panel(&research(LONG_COUNT), unknown, &BENCHES),
            None
        );
        assert_eq!(
            drag.end_primary(&research(LONG_COUNT), Some(BENCH_1), &BENCHES),
            None
        );

        assert!(drag.begin_primary(&research(LONG_COUNT), true));
        assert_eq!(
            drag.end_primary(&research(LONG_COUNT), Some(unknown), &BENCHES),
            None
        );
        assert_eq!(
            drag.end_primary(&research(LONG_COUNT), Some(BENCH_1), &BENCHES),
            None
        );
    }

    #[test]
    fn an_unoffered_or_unrelated_card_cannot_assign() {
        let mut drag = TreeDrag::default();
        assert!(!drag.begin_primary(&research("PLA-2d"), false));
        assert_eq!(
            drag.drop_on_panel(&research("PLA-2d"), BENCH_1, &BENCHES),
            None
        );

        assert!(drag.begin_primary(&research(LONG_COUNT), true));
        assert_eq!(
            drag.drop_on_panel(&research("PLA-2d"), BENCH_1, &BENCHES),
            None
        );
        assert_eq!(
            drag.end_primary(&research("PLA-2d"), Some(BENCH_1), &BENCHES),
            None
        );
        assert_eq!(
            drag.end_primary(&research(LONG_COUNT), Some(BENCH_1), &BENCHES),
            Some(assign(BENCH_1))
        );
    }

    // The panel's app tests. Home is built by `add_home` as the game builds it, with `gt_hud`'s
    // plugin; the hover map and the pointer presses are initialised as `gt_hud`'s own tests do,
    // and no test sets `WorldInput` by hand. Pointer events are triggered on the panel's entities.

    const STORM_SALT: &str = "PLA-2d";
    /// A card the Month holds from its start: never picked up.
    const HELD: &str = "PLA-1a";
    // A deck point between the two halls that is no place's footprint (input.rs's tests).
    const TABLE_GAP_M: [i32; 2] = [45, 270];

    /// Live Home with the tree wall's panel open and a test view; returns the window.
    fn wall_app(scratch: &Scratch) -> (App, Entity) {
        let mut app = live_home_app(scratch, |app| {
            app.init_resource::<HoverMap>()
                .init_resource::<PointerState>();
        });
        app.update();
        app.world_mut().resource_mut::<TreeWallOpen>().0 = true;
        app.update();
        let window = test_view(&mut app);
        let sim = &app.world().resource::<HomeGame>().sim;
        assert!(can_pick_up(sim, LONG_COUNT), "Long Count starts open");
        assert!(can_pick_up(sim, STORM_SALT), "Storm Salt starts open");
        (app, window)
    }

    fn hit() -> HitData {
        HitData::new(Entity::PLACEHOLDER, 0.0, None, None)
    }

    fn pointer(window: Entity, position: Vec2) -> Pointer {
        let target = WindowRef::Entity(window).normalize(None).unwrap();
        Pointer::new(
            PointerId::Mouse,
            Location {
                target: NormalizedRenderTarget::Window(target),
                position,
            },
        )
    }

    fn card_entity(app: &mut App, discovery: &str) -> Entity {
        let world = app.world_mut();
        let mut cards = world.query::<(Entity, &TreeCard)>();
        cards
            .iter(world)
            .find(|(_, card)| card.0 == discovery)
            .map(|(entity, _)| entity)
            .expect("the card hangs on the panel")
    }

    fn target_entity(app: &mut App, bench: BenchId) -> Entity {
        let world = app.world_mut();
        let mut targets = world.query::<(Entity, &HallTarget)>();
        targets
            .iter(world)
            .find(|(_, target)| target.0 == bench)
            .map(|(entity, _)| entity)
            .expect("the hall target is on the panel")
    }

    fn panel_entity(app: &mut App) -> Entity {
        let world = app.world_mut();
        let mut panels = world.query_filtered::<Entity, With<TreeWallPanel>>();
        panels.single(world).expect("one tree wall panel")
    }

    /// Applies what the observers queued (the ghost), as the end of a frame would.
    fn apply_observer_commands(app: &mut App) {
        app.world_mut().flush();
    }

    fn drag_start(app: &mut App, window: Entity, card: Entity) {
        let event = PointerDragStart {
            entity: card,
            pointer: pointer(window, Vec2::ZERO),
            button: PointerButton::Primary,
            hit: hit(),
        };
        app.world_mut().trigger(event);
        apply_observer_commands(app);
    }

    fn drop_on(app: &mut App, window: Entity, target: Entity, card: Entity) {
        let event = PointerDragDrop {
            entity: target,
            pointer: pointer(window, Vec2::ZERO),
            button: PointerButton::Primary,
            dropped: card,
            hit: hit(),
        };
        app.world_mut().trigger(event);
        apply_observer_commands(app);
    }

    fn drag_end(app: &mut App, window: Entity, card: Entity, at: Vec2) {
        let event = PointerDragEnd {
            entity: card,
            pointer: pointer(window, at),
            button: PointerButton::Primary,
            distance: Vec2::ZERO,
        };
        app.world_mut().trigger(event);
        apply_observer_commands(app);
    }

    fn secondary_click(app: &mut App, window: Entity, card: Entity) {
        let event = PointerClick {
            entity: card,
            pointer: pointer(window, Vec2::ZERO),
            button: PointerButton::Secondary,
            hit: hit(),
            duration: Duration::ZERO,
            count: 1,
        };
        app.world_mut().trigger(event);
        apply_observer_commands(app);
    }

    /// This frame's hits under the mouse, as picking's hover would leave them.
    fn hover(app: &mut App, entities: &[Entity]) {
        let hits = entities.iter().map(|&entity| (entity, hit())).collect();
        app.world_mut()
            .resource_mut::<HoverMap>()
            .insert(PointerId::Mouse, hits);
    }

    /// A primary press held on `entity`, as picking records one that began there.
    fn press_on(app: &mut App, window: Entity, entity: Entity) {
        let location = Location {
            target: pointer(window, Vec2::ZERO).target,
            position: Vec2::ZERO,
        };
        let pressed = (location, bevy::platform::time::Instant::now(), hit());
        app.world_mut()
            .resource_mut::<PointerState>()
            .get_mut(PointerId::Mouse, PointerButton::Primary)
            .pressing
            .insert(entity, pressed);
    }

    /// The screen point of a Table point (east, south) on the deck top.
    fn screen_point(app: &mut App, [east, south]: [i32; 2]) -> Vec2 {
        let deck_top = app.world().resource::<HomeLook>().table.deck.top_alt_m;
        let world = app.world_mut();
        let mut cameras = world
            .query_filtered::<(&Camera, &GlobalTransform), (With<Camera3d>, With<HomeScene>)>();
        let (camera, eye) = cameras.single(world).expect("one home camera");
        let point = Vec3::new(east as f32, deck_top as f32, south as f32);
        camera
            .world_to_viewport(eye, point)
            .expect("the point is on screen")
    }

    fn hall_screen_point(app: &mut App, bench: BenchId) -> Vec2 {
        let table = &app.world().resource::<HomeLook>().table;
        let centre = table.place_box(Place::BenchHall(bench)).centre_m;
        screen_point(app, centre)
    }

    fn turn_the_wheel(app: &mut App, window: Entity) {
        app.world_mut().write_message(MouseWheel {
            unit: MouseScrollUnit::Line,
            x: 0.0,
            y: 1.0,
            window,
            phase: TouchPhase::Moved,
        });
        app.update();
    }

    fn outbox(app: &App) -> Vec<HomeAction> {
        app.world().resource::<HomeGame>().outbox.clone()
    }

    fn clear_outbox(app: &mut App) {
        app.world_mut().resource_mut::<HomeGame>().outbox.clear();
    }

    fn drag_is_idle(app: &App) -> bool {
        app.world().resource::<TreeDrag>().0.is_none()
    }

    fn ghosts(app: &mut App) -> usize {
        let world = app.world_mut();
        let mut ghosts = world.query_filtered::<(), With<TreeGhost>>();
        ghosts.iter(world).count()
    }

    fn select_one_bench(app: &mut App, bench: BenchId) {
        *app.world_mut().resource_mut::<HomeSelection>() = HomeSelection {
            benches: vec![bench],
            place: Some(Place::BenchHall(bench)),
        };
    }

    /// Drags Long Count and drops it on `bench`'s target; the drag end that follows the drop on
    /// the same release lands on the target's node.
    fn drop_long_count_on_target(app: &mut App, window: Entity, bench: BenchId) {
        let card = card_entity(app, LONG_COUNT);
        let target = target_entity(app, bench);
        drag_start(app, window, card);
        assert_eq!(ghosts(app), 1, "the drag shows its ghost");
        drop_on(app, window, target, card);
        hover(app, &[target]);
        drag_end(app, window, card, Vec2::ZERO);
    }

    #[test]
    fn the_panel_moves_by_its_header_row() {
        let scratch = Scratch::new("tree-wall-header");
        let (mut app, _) = wall_app(&scratch);
        let panel = panel_entity(&mut app);
        assert_eq!(window_named(&mut app, "tree_wall"), panel);
        let header = header_of(&mut app, panel);
        assert!(
            texts_below(app.world(), header).contains(
                &app.world()
                    .resource::<HomeLook>()
                    .text
                    .line("tree_wall.title")
                    .to_owned()
            )
        );
    }

    #[test]
    fn the_panel_shows_seven_cards_and_five_dim_fields() {
        let scratch = Scratch::new("tree-wall-panel");
        let (mut app, _) = wall_app(&scratch);
        let world = app.world_mut();
        assert_eq!(world.query::<&TreeCard>().iter(world).count(), 7);
        let mut targets: Vec<BenchId> = world
            .query::<&HallTarget>()
            .iter(world)
            .map(|target| target.0)
            .collect();
        targets.sort_unstable();
        assert_eq!(targets, [BENCH_1, BENCH_2]);

        let parent = world
            .query::<(&FieldColumn, &ChildOf)>()
            .iter(world)
            .next()
            .expect("the field columns")
            .1
            .parent();
        let columns = world.get::<Children>(parent).unwrap().to_vec();
        let text = &world.resource::<HomeLook>().text;
        let names: Vec<&str> = columns
            .into_iter()
            .filter_map(|column| world.get::<FieldColumn>(column))
            .map(|field| text.line(field.0))
            .collect();
        assert_eq!(names, text.list("tree_wall.fields"));
        assert_eq!(names.len(), 5);
    }

    #[test]
    fn a_drop_on_bench_1s_target_pushes_one_assign() {
        let scratch = Scratch::new("tree-wall-drop-bench-1");
        let (mut app, window) = wall_app(&scratch);
        clear_outbox(&mut app);
        drop_long_count_on_target(&mut app, window, BENCH_1);
        assert_eq!(outbox(&app), [assign(BENCH_1)]);
        assert_eq!(ghosts(&mut app), 0);
        assert!(drag_is_idle(&app));
    }

    #[test]
    fn a_drop_on_bench_2s_target_pushes_one_assign_for_the_sim_to_refuse() {
        let scratch = Scratch::new("tree-wall-drop-bench-2");
        let (mut app, window) = wall_app(&scratch);
        clear_outbox(&mut app);
        drop_long_count_on_target(&mut app, window, BENCH_2);
        assert_eq!(outbox(&app), [assign(BENCH_2)]);
        assert_eq!(ghosts(&mut app), 0);
        assert!(drag_is_idle(&app));
    }

    #[test]
    fn releasing_long_count_over_bench_1s_hall_box_pushes_assign() {
        let scratch = Scratch::new("tree-wall-release-hall-1");
        let (mut app, window) = wall_app(&scratch);
        let card = card_entity(&mut app, LONG_COUNT);
        press_on(&mut app, window, card);
        app.update();
        assert!(
            !app.world().resource::<WorldInput>().pointer,
            "a press held on a card is the UI's for the whole drag"
        );

        let hall = hall_screen_point(&mut app, BENCH_1);
        clear_outbox(&mut app);
        drag_start(&mut app, window, card);
        hover(&mut app, &[window]);
        drag_end(&mut app, window, card, hall);
        assert_eq!(outbox(&app), [assign(BENCH_1)]);
        assert_eq!(ghosts(&mut app), 0);
        assert!(drag_is_idle(&app));
    }

    #[test]
    fn releasing_long_count_over_bench_2s_hall_box_pushes_its_assign() {
        let scratch = Scratch::new("tree-wall-release-hall-2");
        let (mut app, window) = wall_app(&scratch);
        let card = card_entity(&mut app, LONG_COUNT);
        let hall = hall_screen_point(&mut app, BENCH_2);
        clear_outbox(&mut app);
        drag_start(&mut app, window, card);
        hover(&mut app, &[window]);
        drag_end(&mut app, window, card, hall);
        assert_eq!(outbox(&app), [assign(BENCH_2)]);
        assert!(drag_is_idle(&app));
    }

    #[test]
    fn releasing_storm_salt_over_bench_1s_hall_box_pushes_its_assign() {
        let scratch = Scratch::new("tree-wall-storm-salt");
        let (mut app, window) = wall_app(&scratch);
        let card = card_entity(&mut app, STORM_SALT);
        let hall = hall_screen_point(&mut app, BENCH_1);
        clear_outbox(&mut app);

        drag_start(&mut app, window, card);
        hover(&mut app, &[window]);
        drag_end(&mut app, window, card, hall);
        let storm_salt = assign_job(BENCH_1, research(STORM_SALT));
        assert_eq!(outbox(&app), [storm_salt]);
    }

    /// As Escape does with the button still down.
    #[test]
    fn a_wall_that_closes_during_a_drag_ends_the_drag() {
        let scratch = Scratch::new("tree-wall-close-in-drag");
        let (mut app, window) = wall_app(&scratch);
        let long_count = card_entity(&mut app, LONG_COUNT);
        drag_start(&mut app, window, long_count);
        assert_eq!(ghosts(&mut app), 1);

        app.world_mut().resource_mut::<TreeWallOpen>().0 = false;
        app.update();
        assert_eq!(ghosts(&mut app), 0);
        assert!(drag_is_idle(&app));

        app.world_mut().resource_mut::<TreeWallOpen>().0 = true;
        app.update();
        let storm_salt = card_entity(&mut app, STORM_SALT);
        drag_start(&mut app, window, storm_salt);
        assert_eq!(ghosts(&mut app), 1, "the next card can be dragged");
    }

    #[test]
    fn a_drag_of_a_held_card_spawns_nothing_and_pushes_nothing() {
        let scratch = Scratch::new("tree-wall-held");
        let (mut app, window) = wall_app(&scratch);
        let card = card_entity(&mut app, HELD);
        let target = target_entity(&mut app, BENCH_1);
        let hall = hall_screen_point(&mut app, BENCH_1);
        clear_outbox(&mut app);

        drag_start(&mut app, window, card);
        assert_eq!(ghosts(&mut app), 0);
        assert!(drag_is_idle(&app));
        drop_on(&mut app, window, target, card);
        hover(&mut app, &[window]);
        drag_end(&mut app, window, card, hall);
        assert!(outbox(&app).is_empty());
    }

    #[test]
    fn a_right_click_on_long_count_with_bench_1_selected_assigns() {
        let scratch = Scratch::new("tree-wall-right-click");
        let (mut app, window) = wall_app(&scratch);
        let card = card_entity(&mut app, LONG_COUNT);
        select_one_bench(&mut app, BENCH_1);
        clear_outbox(&mut app);

        secondary_click(&mut app, window, card);
        assert_eq!(outbox(&app), [assign(BENCH_1)]);
    }

    #[test]
    fn a_right_click_on_long_count_with_bench_2_selected_pushes_its_assign() {
        let scratch = Scratch::new("tree-wall-right-click-2");
        let (mut app, window) = wall_app(&scratch);
        let card = card_entity(&mut app, LONG_COUNT);
        select_one_bench(&mut app, BENCH_2);
        clear_outbox(&mut app);

        secondary_click(&mut app, window, card);
        assert_eq!(outbox(&app), [assign(BENCH_2)]);
    }

    #[test]
    fn a_right_click_with_no_bench_selected_or_on_a_held_card_pushes_nothing() {
        let scratch = Scratch::new("tree-wall-right-click-none");
        let (mut app, window) = wall_app(&scratch);
        let long_count = card_entity(&mut app, LONG_COUNT);
        let held = card_entity(&mut app, HELD);
        clear_outbox(&mut app);

        secondary_click(&mut app, window, long_count);
        select_one_bench(&mut app, BENCH_1);
        secondary_click(&mut app, window, held);
        assert!(outbox(&app).is_empty());
    }

    #[test]
    fn a_drag_released_off_the_targets_and_the_halls_pushes_nothing() {
        let scratch = Scratch::new("tree-wall-release-off");
        let (mut app, window) = wall_app(&scratch);
        let card = card_entity(&mut app, LONG_COUNT);
        let panel = panel_entity(&mut app);
        let hall = hall_screen_point(&mut app, BENCH_1);
        let gap = screen_point(&mut app, TABLE_GAP_M);
        clear_outbox(&mut app);

        // (a) Over Bench 1's hall box on screen, but the panel's node is on top: the hover
        // decides, not the place under the point.
        drag_start(&mut app, window, card);
        hover(&mut app, &[panel, window]);
        drag_end(&mut app, window, card, hall);
        assert!(drag_is_idle(&app));
        // (b) Over the world, on the Table between the halls.
        drag_start(&mut app, window, card);
        hover(&mut app, &[window]);
        drag_end(&mut app, window, card, gap);
        assert!(drag_is_idle(&app));
        // (c) Outside the window: no hover entry for the pointer.
        drag_start(&mut app, window, card);
        app.world_mut()
            .resource_mut::<HoverMap>()
            .remove(&PointerId::Mouse);
        drag_end(&mut app, window, card, hall);
        assert!(drag_is_idle(&app));

        assert!(outbox(&app).is_empty());
        assert_eq!(ghosts(&mut app), 0);
    }

    #[test]
    fn a_replay_takes_no_order_from_either_target_the_hall_or_a_right_click() {
        let scratch = Scratch::new("tree-wall-replay");
        let (mut app, window) = wall_app(&scratch);
        let card = card_entity(&mut app, LONG_COUNT);
        let hall = hall_screen_point(&mut app, BENCH_1);
        app.insert_resource(HomeReplay { until: None });
        select_one_bench(&mut app, BENCH_1);
        clear_outbox(&mut app);

        drop_long_count_on_target(&mut app, window, BENCH_1);
        drop_long_count_on_target(&mut app, window, BENCH_2);
        assert!(outbox(&app).is_empty(), "no order from either target");
        drag_start(&mut app, window, card);
        hover(&mut app, &[window]);
        drag_end(&mut app, window, card, hall);
        assert!(outbox(&app).is_empty(), "no order from the hall");
        secondary_click(&mut app, window, card);
        assert!(outbox(&app).is_empty(), "no order from a right click");
        assert!(drag_is_idle(&app));
    }

    #[test]
    fn closing_the_panel_despawns_it_and_reopening_spawns_one() {
        let scratch = Scratch::new("tree-wall-close");
        let (mut app, _) = wall_app(&scratch);
        let panels = |app: &mut App| {
            let world = app.world_mut();
            let mut panels = world.query_filtered::<(), With<TreeWallPanel>>();
            panels.iter(world).count()
        };
        assert_eq!(panels(&mut app), 1);
        app.world_mut().resource_mut::<TreeWallOpen>().0 = false;
        app.update();
        assert_eq!(panels(&mut app), 0);
        app.world_mut().resource_mut::<TreeWallOpen>().0 = true;
        app.update();
        assert_eq!(panels(&mut app), 1);
    }

    #[test]
    fn the_wheel_over_the_panel_does_not_zoom_the_camera() {
        let scratch = Scratch::new("tree-wall-wheel");
        let (mut app, window) = wall_app(&scratch);
        let card = card_entity(&mut app, LONG_COUNT);
        let before = camera_distance(&mut app);

        hover(&mut app, &[card]);
        turn_the_wheel(&mut app, window);
        assert_eq!(camera_distance(&mut app), before);

        hover(&mut app, &[window]);
        turn_the_wheel(&mut app, window);
        assert!(
            camera_distance(&mut app) < before,
            "off the panel the wheel zooms as before"
        );
    }

    // The question tile's tests. The sim runs on `test_pack()`, which has leads to draw.

    /// The tree wall open over `sim`, the clock paused, and a window for pointer events.
    fn question_wall(sim: HomeSim) -> (App, Entity) {
        let mut app = home_app_mounting(sim, add_tree_wall);
        let window = open_question_wall(&mut app);
        (app, window)
    }

    /// Opens the wall on the test pack and returns the window its pointer events bubble to.
    fn open_question_wall(app: &mut App) -> Entity {
        app.insert_resource(HomePack(Ok(test_pack())));
        app.world_mut().resource_mut::<TreeWallOpen>().0 = true;
        app.update();
        // A pointer event bubbles from the root to its window and stops at the `Window` component;
        // without one it would be sent to this entity forever.
        app.world_mut().spawn(Window::default()).id()
    }

    /// Long Count under way on the test pack, at the dawn of day 10.
    fn day_10() -> HomeSim {
        let data = HomeData::builtin().unwrap();
        let mut sim = home_with(data, SETUP, Some(test_pack()));
        start_day1(&mut sim);
        run_to_tick(&mut sim, dawn_of(10));
        sim
    }

    fn tiles(app: &mut App) -> Vec<Entity> {
        let world = app.world_mut();
        let mut tiles = world.query_filtered::<Entity, With<QuestionTile>>();
        tiles.iter(world).collect()
    }

    fn the_tile(app: &mut App) -> Entity {
        let tiles = tiles(app);
        assert_eq!(tiles.len(), 1, "one question tile");
        tiles[0]
    }

    fn tile_words(app: &mut App) -> Vec<String> {
        let tile = the_tile(app);
        texts_below(app.world(), tile)
    }

    fn tag_buttons(app: &mut App) -> Vec<(Entity, String)> {
        let world = app.world_mut();
        let mut buttons = world.query::<(Entity, &TagButton)>();
        buttons
            .iter(world)
            .map(|(entity, button)| (entity, button.0.clone()))
            .collect()
    }

    fn press(app: &mut App, tag: &str) {
        let (entity, _) = tag_buttons(app)
            .into_iter()
            .find(|(_, shown)| shown == tag)
            .expect("the tag's button");
        app.world_mut().trigger(Activate { entity });
        app.update();
    }

    fn chosen_tags(app: &mut App) -> Vec<String> {
        let world = app.world_mut();
        let mut buttons = world.query::<(&TagButton, &Skin)>();
        buttons
            .iter(world)
            .filter(|(_, skin)| **skin == Skin::Card { chosen: true })
            .map(|(button, _)| button.0.clone())
            .collect()
    }

    fn assign_question(bench: BenchId, tag: &str) -> HomeAction {
        let tag = tag.to_owned();
        assign_job(bench, JobChoice::AskQuestion { tag })
    }

    /// Drags the tile onto `bench`'s target and releases it there.
    fn drop_the_tile(app: &mut App, window: Entity, bench: BenchId) {
        let tile = the_tile(app);
        let target = target_entity(app, bench);
        drag_start(app, window, tile);
        drop_on(app, window, target, tile);
        drag_end(app, window, tile, Vec2::ZERO);
    }

    #[test]
    fn the_question_tile_is_closed_before_day_16() {
        let (mut app, _) = question_wall(day_10());
        assert_eq!(
            tile_words(&mut app),
            [
                "Ask a question",
                "One tier-2 Planetary line",
                "Opens on day 16 for a free Bench. Once a Month."
            ]
        );
        assert!(tag_buttons(&mut app).is_empty());
    }

    #[test]
    fn the_tile_says_180_under_weighed_salt() {
        let (mut app, _) = question_wall(weighed_salt_sim());
        let words = tile_words(&mut app);
        let cost = "180 Aether, 10 bench-days, one Bench".to_owned();
        assert!(words.contains(&cost), "{words:?}");
    }

    #[test]
    fn the_tile_shows_the_last_day_and_the_costs() {
        let (mut app, _) = question_wall(day16(Some(test_pack())));
        let words = tile_words(&mut app);
        for part in [
            "day 36 (day 38 under Season Tables). (slice only)",
            "200 Aether, 10 bench-days, one Bench",
            "8 bench-days under Season Tables",
        ] {
            assert!(
                words.iter().any(|line| line.contains(part)),
                "{part:?} in {words:?}"
            );
        }
        let shown: Vec<(String, Vec<String>)> = tag_buttons(&mut app)
            .into_iter()
            .map(|(entity, tag)| (tag, texts_below(app.world(), entity)))
            .collect();
        assert_eq!(shown.len(), 3);
        for (tag, areas) in [
            ("weather", "Science, People, Planet"),
            ("climate", "Science, Planet, People"),
            ("giant-planets", "Science, Planet, Horizon"),
        ] {
            let expected = (tag.to_owned(), vec![tag.to_owned(), areas.to_owned()]);
            assert!(shown.contains(&expected), "{expected:?} in {shown:?}");
        }
    }

    #[test]
    fn pressing_weather_and_dropping_on_bench_1_pushes_the_assign() {
        let (mut app, window) = question_wall(day16(Some(test_pack())));
        drop_the_tile(&mut app, window, BENCH_1);
        assert!(outbox(&app).is_empty(), "no tag is pressed");
        assert_eq!(ghosts(&mut app), 0);

        press(&mut app, "climate");
        press(&mut app, "weather");
        assert_eq!(chosen_tags(&mut app), ["weather"]);
        drop_the_tile(&mut app, window, BENCH_1);
        assert_eq!(outbox(&app), [assign_question(BENCH_1, "weather")]);
        assert_eq!(ghosts(&mut app), 0);
        assert!(drag_is_idle(&app));
    }

    #[test]
    fn a_drop_on_the_wrong_hall_shows_the_wrong_bench_notice() {
        // Owner decision 2026-12-15 (R-HALL): Bench 2's hall asks no question.
        let sim = day16(Some(test_pack()));
        let before = sim.ledger().clone();
        let mut app = home_app_mounting(sim, |app| {
            add_hud(app);
            add_tree_wall(app);
        });
        let window = open_question_wall(&mut app);
        press(&mut app, "weather");
        drop_the_tile(&mut app, window, BENCH_2);
        assert_eq!(outbox(&app), [assign_question(BENCH_2, "weather")]);
        for _ in 0..2 {
            app.update();
        }
        assert!(outbox(&app).is_empty(), "the held apply took the order");
        assert_eq!(app.world().resource::<HomeGame>().sim.ledger(), &before);
        assert_eq!(
            texts::<HomeNotice>(&mut app),
            [home_refusal_line(HomeRefusal::WrongBench)]
        );
    }

    #[test]
    fn a_drag_that_begins_on_a_tag_button_does_not_take_the_tile() {
        let (mut app, window) = question_wall(day16(Some(test_pack())));
        press(&mut app, "weather");
        let (button, _) = tag_buttons(&mut app).remove(0);
        drag_start(&mut app, window, button);
        assert!(drag_is_idle(&app));
        assert_eq!(ghosts(&mut app), 0);
    }

    #[test]
    fn a_right_click_on_the_tile_assigns_the_pressed_tag_to_the_selected_bench() {
        let (mut app, window) = question_wall(day16(Some(test_pack())));
        let tile = the_tile(&mut app);
        select_one_bench(&mut app, BENCH_1);
        secondary_click(&mut app, window, tile);
        assert!(outbox(&app).is_empty(), "no tag is pressed");

        press(&mut app, "climate");
        secondary_click(&mut app, window, tile);
        assert_eq!(outbox(&app), [assign_question(BENCH_1, "climate")]);
    }

    #[test]
    fn a_funded_question_reads_asked_and_cannot_be_dragged() {
        let (mut app, window) = question_wall(day16(Some(test_pack())));
        press(&mut app, "weather");
        drop_the_tile(&mut app, window, BENCH_1);
        for _ in 0..2 {
            app.update();
        }
        assert!(outbox(&app).is_empty(), "the held apply took the order");
        assert_eq!(
            tile_words(&mut app),
            [
                "Ask a question",
                "One tier-2 Planetary line",
                "Asked: weather"
            ]
        );
        assert!(tag_buttons(&mut app).is_empty());

        drop_the_tile(&mut app, window, BENCH_2);
        assert!(outbox(&app).is_empty());
        assert!(drag_is_idle(&app));
    }

    #[test]
    fn a_paused_question_resumes_by_its_tile() {
        let mut sim = day16(Some(test_pack()));
        ask(&mut sim, "weather");
        af_home::testkit::act(&mut sim, HomeAction::Stop { bench: BENCH_1 });
        let (mut app, window) = question_wall(sim);
        let paused = "Paused. Drop the tile on Bench 1's hall to go on.";
        assert!(tile_words(&mut app).iter().any(|line| line == paused));

        drop_the_tile(&mut app, window, BENCH_1);
        assert_eq!(outbox(&app), [assign_question(BENCH_1, "weather")]);
    }

    #[test]
    fn the_tile_hides_in_a_home_that_can_never_ask() {
        let home_on = |offers: u8, pack: Option<SlicePack>| {
            let mut data = HomeData::builtin().unwrap();
            data.jobs.question.offers = offers;
            home_with(data, SETUP, pack)
        };
        for sim in [home_on(1, None), home_on(0, Some(test_pack()))] {
            let (mut app, _) = question_wall(sim);
            assert!(tiles(&mut app).is_empty());
        }
    }

    #[test]
    fn the_long_count_card_uses_the_fiction_pill() {
        let (mut app, _) = question_wall(day16(Some(test_pack())));
        let long_count = card_entity(&mut app, LONG_COUNT);
        assert_pill(
            app.world(),
            long_count,
            LabelPillKind::Fiction,
            "Aetherfall fiction",
            (UiTheme::FICTION_PILL_BG, UiTheme::FICTION_PILL_TEXT),
            PillStroke::Spark,
        );
    }

    // The panel's layout tests. Bevy's own UI layout measures the panel with the game's fonts.

    /// The view of `test_view` and of the walks.
    const VIEW: UVec2 = UVec2::new(1_280, 720);

    /// The tree wall open over `sim` and laid out in `VIEW`.
    fn laid_out_wall(sim: HomeSim) -> App {
        laid_out_wall_at(sim, VIEW)
    }

    fn laid_out_wall_at(sim: HomeSim, size: UVec2) -> App {
        let mut app = home_app_mounting(sim, |app| {
            add_ui_layout(app);
            widgets::add_header_layout(app);
            app.init_resource::<widgets::HudEdges>()
                .init_resource::<crate::home::hud_alerts::HomeAlerts>()
                .insert_resource(crate::home::HomeMode::Live)
                .add_systems(OnEnter(AppState::Home), crate::home::spawn_hint)
                .add_systems(
                    PostUpdate,
                    crate::home::hud::reserve_edges
                        .after(UiSystems::Propagate)
                        .before(UiSystems::Layout),
                );
            whole_rows::add_bottom_fades(app);
            // The game's menus fix the order of visibility and the last layout step.
            app.add_plugins((InputFocusPlugin, MenuPlugin));
            add_tree_wall(app);
        });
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
        app.world_mut().resource_mut::<TreeWallOpen>().0 = true;
        for _ in 0..2 {
            app.update();
        }
        assert_eq!(
            app.world().get::<Window>(screen).unwrap().physical_size(),
            size
        );
        app
    }

    fn bounds(app: &App, entity: Entity) -> Rect {
        let size = app.world().get::<ComputedNode>(entity).unwrap().size();
        assert!(size.cmpgt(Vec2::ZERO).all(), "{entity} has no size");
        let centre = app.world().get::<UiGlobalTransform>(entity).unwrap();
        Rect::from_center_size(centre.translation, size)
    }

    fn children(app: &App, parent: Entity) -> &[Entity] {
        app.world().get::<Children>(parent).unwrap()
    }

    fn assert_inside(inner: Rect, outer: Rect) {
        assert!(
            outer.contains(inner.min) && outer.contains(inner.max),
            "{inner:?} outside {outer:?}"
        );
    }

    fn scroll_range(app: &App, scroll: Entity) -> f32 {
        let node = app.world().get::<ComputedNode>(scroll).unwrap();
        node.content_size().y - node.size().y
    }

    fn scroll_to(app: &mut App, scroll: Entity, offset: f32) {
        app.world_mut().get_mut::<ScrollPosition>(scroll).unwrap().y = offset;
        app.update();
    }

    fn primary_window(app: &mut App) -> Entity {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<bevy::window::PrimaryWindow>>()
            .single(world)
            .unwrap()
    }

    fn release_over_wall(app: &mut App, source: Entity, point: Vec2) {
        let screen = primary_window(app);
        point_at(app, screen, point);
        let hits = &app.world().resource::<HoverMap>()[&PointerId::Mouse];
        assert!(hits.keys().any(|id| app.world().get::<Node>(*id).is_some()));
        assert!(
            hits.keys()
                .all(|id| app.world().get::<HallTarget>(*id).is_none())
        );
        drag_start(app, screen, source);
        assert!(!drag_is_idle(app));
        drag_end(app, screen, source, point);
        assert!(drag_is_idle(app));
        assert!(outbox(app).is_empty());
        assert_eq!(ghosts(app), 0);
    }

    fn day_one_wall() -> App {
        let mut sim = home_with(HomeData::builtin().unwrap(), SETUP, Some(test_pack()));
        af_home::testkit::dismiss_start_card(&mut sim);
        laid_out_wall(sim)
    }

    #[test]
    fn only_the_uncovered_hall_takes_the_card() {
        let mut app = day_one_wall();
        app.world_mut()
            .run_system_once(crate::home::spawn_home)
            .unwrap();
        app.update();
        let card = card_entity(&mut app, LONG_COUNT);
        let wall = panel_entity(&mut app);
        let screen = primary_window(&mut app);
        let hall = hall_screen_point(&mut app, BENCH_1);
        app.world_mut().get_mut::<Node>(wall).unwrap().top = px(hall.y + 10.);
        app.update();
        assert!(!bounds(&app, wall).contains(hall));
        point_at(&mut app, screen, hall);
        drag_start(&mut app, screen, card);
        drag_end(&mut app, screen, card, hall);
        assert_eq!(outbox(&app), [assign(BENCH_1)]);
        clear_outbox(&mut app);

        app.world_mut().get_mut::<Node>(wall).unwrap().top = px(PANEL_TOP_PX);
        app.update();
        assert!(bounds(&app, wall).contains(hall));
        assert_eq!(hall_screen_point(&mut app, BENCH_1), hall);
        release_over_wall(&mut app, card, hall);
    }

    #[test]
    fn the_wall_fade_and_header_beside_the_targets_take_no_job() {
        let mut app = day_one_wall();
        let card = card_entity(&mut app, LONG_COUNT);
        let wall = panel_entity(&mut app);
        let fade = bounds(&app, children(&app, wall)[2]);
        let header = header_of(&mut app, wall);
        let hint = bounds(&app, children(&app, header)[2]);
        for point in [fade.center(), hint.center()] {
            release_over_wall(&mut app, card, point);
        }

        let mut app = laid_out_wall(day16(Some(test_pack())));
        press(&mut app, "weather");
        let tile = the_tile(&mut app);
        let wall = panel_entity(&mut app);
        let body = bounds(&app, children(&app, wall)[1]);
        release_over_wall(&mut app, tile, body.center());
    }

    #[test]
    fn tree_wall_insets() {
        use crate::widgets::ui_fixtures::{WINDOW_VIEWS, WindowInsets, physical};
        for (size, scale) in WINDOW_VIEWS {
            let mut app = laid_out_wall_at(day16(Some(test_pack())), size);
            app.insert_resource(bevy::ui::UiScale(scale));
            app.update();
            app.update();
            let panel = panel_entity(&mut app);
            let scroll = children(&app, panel)[1];
            let header = children(&app, panel)[0];
            let row = children(&app, header);
            assert!(app.world().get::<CloseTreeWall>(row[1]).is_some());
            // The 52 px hall targets centre Close 4 px lower unless they wrap.
            let first = row
                .iter()
                .copied()
                .min_by_key(|&part| physical(&app, part).min.y as i32)
                .unwrap();
            WindowInsets::header_row(&app, "Tree wall", panel, first, SECTION_GAP_PX)
                .check(&mut app, &[scroll]);
        }
    }

    #[test]
    fn both_desktops_show_all_three_columns_without_scrolling() {
        for size in [UVec2::new(1920, 1080), UVec2::new(3200, 1800)] {
            let mut app = laid_out_wall_at(day16(Some(test_pack())), size);
            let wall = panel_entity(&mut app);
            let scroll = children(&app, wall)[1];
            let fade = children(&app, wall)[2];
            let panel = bounds(&app, wall);
            let viewport = bounds(&app, scroll);
            assert_eq!(panel.width(), PANEL_WIDTH_PX);
            assert_eq!(panel.min.y, 112.);
            assert_eq!(panel.max.y, viewport.max.y + 13.);
            assert_eq!(scroll_range(&app, scroll), 0.);
            assert_eq!(
                app.world().get::<Visibility>(fade),
                Some(&Visibility::Hidden)
            );
            let tile = the_tile(&mut app);
            let fields = children(&app, scroll)[1];
            for column in [tile, fields] {
                assert_inside(bounds(&app, column), viewport);
                for &part in children(&app, column) {
                    assert_inside(bounds(&app, part), viewport);
                }
            }
            let world = app.world_mut();
            let cards: Vec<_> = world
                .query_filtered::<Entity, With<TreeCard>>()
                .iter(world)
                .collect();
            assert_eq!(cards.len(), 7);
            for card in cards {
                assert_inside(bounds(&app, card), viewport);
            }
            let first = card_entity(&mut app, "PLA-1a");
            assert_eq!(bounds(&app, first).max.y, viewport.max.y);
        }
    }

    fn assert_fade_clear_of_ink(app: &mut App, scroll: Entity, fade: Entity) -> (Entity, Rect) {
        let strip = bounds(app, fade);
        let sign = children(app, fade)[0];
        assert!(app.world().get::<whole_rows::MoreBelow>(sign).is_some());
        assert!(bounds(app, sign).center().distance(strip.center()) <= 1.);
        assert_eq!(strip.height(), 28.);
        assert_eq!(strip.max.y, bounds(app, scroll).max.y);
        assert_eq!(
            app.world().get::<Visibility>(fade),
            Some(&Visibility::Inherited)
        );
        for part in [fade, sign]
            .into_iter()
            .chain(children(app, sign).iter().copied())
        {
            assert_eq!(
                *app.world().get::<Pickable>(part).unwrap(),
                Pickable::IGNORE
            );
        }
        let world = app.world_mut();
        let mut hierarchy = world.query::<&Children>();
        let mut hidden = None;
        let parts: Vec<_> = hierarchy.query(world).iter_descendants(scroll).collect();
        for entity in parts {
            let Some(layout) = app.world().get::<bevy::text::TextLayoutInfo>(entity) else {
                continue;
            };
            let rect = bounds(app, entity);
            let clip = app.world().get::<CalculatedClip>(entity).unwrap();
            for run in &layout.run_geometry {
                let line = run.bounds.translate(rect.min);
                if line.max.y > strip.min.y && line.min.y < strip.max.y {
                    hidden = Some((entity, run.bounds));
                    // Lines overlap by 2 px, above the ink of the lower one.
                    let start = Vec2::new(line.center().x, line.min.y + 2.5);
                    assert!(!clip.contains_point(start), "{line:?} in {strip:?}");
                }
            }
        }
        hidden.expect("the fade hides at least one line")
    }

    fn card_and_field_lines(app: &mut App) -> Vec<(Entity, Rect)> {
        let world = app.world_mut();
        let mut roots = world.query_filtered::<Entity, Or<(With<TreeCard>, With<FieldColumn>)>>();
        let mut hierarchy = world.query::<&Children>();
        let hierarchy = hierarchy.query(world);
        let mut lines = Vec::new();
        assert_eq!(roots.iter(world).count(), 7 + 5);
        for root in roots.iter(world) {
            let before = lines.len();
            for part in hierarchy.iter_descendants(root) {
                if let Some(layout) = world.get::<bevy::text::TextLayoutInfo>(part) {
                    assert!(!layout.run_geometry.is_empty());
                    lines.extend(layout.run_geometry.iter().map(|run| (part, run.bounds)));
                }
            }
            assert!(lines.len() > before);
        }
        lines
    }

    fn line_end(app: &App, (part, local): (Entity, Rect)) -> f32 {
        bounds(app, part).min.y + local.max.y
    }

    fn whole_line(app: &App, clear: Rect, (part, local): (Entity, Rect)) -> bool {
        let part_box = bounds(app, part);
        // A line may hang past the text's box without ink: the space where it wraps, a title's top.
        let line = local.translate(part_box.min).intersect(part_box);
        let clip = app.world().get::<CalculatedClip>(part).unwrap();
        !line.is_empty()
            && clear.contains(line.min)
            && clear.contains(line.max)
            && clip.contains_point(line.min)
            && clip.contains_point(line.max)
    }

    fn queue_wheel(app: &mut App, unit: MouseScrollUnit, y: f32) {
        let window = primary_window(app);
        app.world_mut()
            .write_message(bevy::window::WindowEvent::MouseWheel(MouseWheel {
                unit,
                x: 0.,
                y,
                window,
                phase: TouchPhase::Moved,
            }));
    }

    fn laid_out_offset(app: &App, scroll: Entity) -> f32 {
        let view = app.world().get::<ComputedNode>(scroll).unwrap();
        view.scroll_position.y * view.inverse_scale_factor
    }

    fn read_to(app: &mut App, scroll: Entity, fade: Entity, destination: f32) {
        let mut unread = card_and_field_lines(app);
        let viewport = bounds(app, scroll);
        let strip = bounds(app, fade);
        let step = viewport.height() - strip.height() - 22.;
        let end = scroll_range(app, scroll);
        let mut offset = laid_out_offset(app, scroll);
        let mut double = false;
        loop {
            let mut clear = viewport;
            let hidden = app.world().get::<Visibility>(fade) == Some(&Visibility::Hidden);
            assert_eq!(hidden, offset == end);
            if !hidden {
                clear.max.y = strip.min.y;
            }
            unread.retain(|&line| !whole_line(app, clear, line));
            if offset == destination {
                break;
            }
            let direction = (offset - destination).signum();
            queue_wheel(app, MouseScrollUnit::Line, direction);
            if double {
                queue_wheel(app, MouseScrollUnit::Line, direction);
            }
            double = !double;
            app.update();
            let next = laid_out_offset(app, scroll);
            assert!((next - destination).abs() < (offset - destination).abs());
            assert!((next - offset).abs() <= step);
            assert!((next - offset).abs() >= SCROLL_LINE_PX.min((destination - offset).abs()));
            offset = next;
        }
        assert!(
            unread.is_empty(),
            "skipped lines on the way to {destination}: {unread:?}"
        );
    }

    #[test]
    fn wheel_notches_show_every_card_and_field_line_in_both_directions() {
        for size in [UVec2::new(720, 400), UVec2::new(1280, 720)] {
            let mut app = laid_out_wall_at(day16(Some(test_pack())), size);
            let wall = panel_entity(&mut app);
            let scroll = children(&app, wall)[1];
            let fade = children(&app, wall)[2];
            let screen = primary_window(&mut app);
            let centre = bounds(&app, scroll).center();
            point_at(&mut app, screen, centre);
            assert_fade_clear_of_ink(&mut app, scroll, fade);
            let end = scroll_range(&app, scroll);
            assert_eq!(laid_out_offset(&app, scroll), 0.);
            read_to(&mut app, scroll, fade, end);
            read_to(&mut app, scroll, fade, 0.);
            queue_wheel(&mut app, MouseScrollUnit::Pixel, -7.);
            app.update();
            assert_eq!(app.world().get::<ScrollPosition>(scroll).unwrap().y, 7.);
        }
    }

    #[test]
    fn on_day_1_both_topics_are_read_whole_before_any_scrolling() {
        let mut app = laid_out_wall(home());
        let wall = panel_entity(&mut app);
        let mut clear = bounds(&app, children(&app, wall)[1]);
        clear.max.y = bounds(&app, children(&app, wall)[2]).min.y;
        for id in ["PLA-2c", "PLA-2d"] {
            let card = card_entity(&mut app, id);
            assert_inside(bounds(&app, card), clear);
        }
    }

    #[test]
    fn the_first_layout_at_the_end_restores_the_line_hidden_by_the_fade() {
        let mut app = laid_out_wall(day16(Some(test_pack())));
        let wall = panel_entity(&mut app);
        let scroll = children(&app, wall)[1];
        let fade = children(&app, wall)[2];
        let hidden = assert_fade_clear_of_ink(&mut app, scroll, fade);
        let viewport = bounds(&app, scroll);
        let mut clear = viewport;
        clear.max.y = bounds(&app, fade).min.y;
        for id in ["PLA-2a", "PLA-2b", "PLA-2c", "PLA-2d"] {
            let card = card_entity(&mut app, id);
            assert_inside(bounds(&app, card), clear);
        }
        let end = scroll_range(&app, scroll);
        scroll_to(&mut app, scroll, end);
        assert_eq!(
            app.world().get::<Visibility>(fade),
            Some(&Visibility::Hidden)
        );
        assert!(whole_line(&app, viewport, hidden));
        for id in ["PLA-1a", "PLA-1b", "PLA-1c"] {
            let card = card_entity(&mut app, id);
            assert_inside(bounds(&app, card), viewport);
        }
        let first = card_entity(&mut app, "PLA-1a");
        for &part in children(&app, first) {
            assert_inside(bounds(&app, part), viewport);
        }
        for bench in [BENCH_1, BENCH_2] {
            let target = target_entity(&mut app, bench);
            assert!(bounds(&app, target).max.y <= viewport.min.y);
        }
        let screen = primary_window(&mut app);
        point_at(&mut app, screen, viewport.center());
        queue_wheel(&mut app, MouseScrollUnit::Line, 1.);
        app.update();
        assert_eq!(
            app.world().get::<ScrollPosition>(scroll).unwrap().y,
            end - 100.
        );
    }

    #[test]
    fn the_fade_is_gone_at_the_end_at_fractional_ui_scales() {
        for scale in [1.1, 1.25, 1.5, 1.75] {
            let mut app = laid_out_wall(day16(Some(test_pack())));
            app.insert_resource(UiScale(scale));
            app.update();
            app.update();
            let wall = panel_entity(&mut app);
            let scroll = children(&app, wall)[1];
            let fade = children(&app, wall)[2];
            let shown = |app: &App| app.world().get(fade) != Some(&Visibility::Hidden);
            assert!(shown(&app), "{scale}: more lies below");
            let screen = primary_window(&mut app);
            let centre = bounds(&app, scroll).center();
            point_at(&mut app, screen, centre);
            for _ in 0..40 {
                queue_wheel(&mut app, MouseScrollUnit::Line, -1.);
                app.update();
            }
            assert!(!shown(&app), "{scale}: the end");
            let lowest = card_and_field_lines(&mut app)
                .into_iter()
                .max_by(|a, b| line_end(&app, *a).total_cmp(&line_end(&app, *b)))
                .unwrap();
            assert!(whole_line(&app, bounds(&app, scroll), lowest), "{scale}");
        }
    }

    #[test]
    fn the_tree_wall_fits_a_small_window() {
        let size = UVec2::new(720, 400);
        let mut app = laid_out_wall_at(day16(Some(test_pack())), size);
        let wall = panel_entity(&mut app);
        let panel = bounds(&app, wall);
        assert_inside(panel, Rect::from_corners(Vec2::ZERO, size.as_vec2()));
        assert!(panel.width() <= 0.96 * size.x as f32);
        let hint = app
            .world_mut()
            .query_filtered::<Entity, With<crate::home::LiveHint>>()
            .single(app.world())
            .unwrap();
        assert_eq!(panel.min.y, 25.);
        assert_eq!(panel.max.y, bounds(&app, hint).min.y - SECTION_GAP_PX);

        let header = header_of(&mut app, wall);
        let targets = [BENCH_1, BENCH_2].map(|bench| target_entity(&mut app, bench));
        let row = children(&app, header);
        let parts = [
            row[0],
            row[1],
            children(&app, row[2])[0],
            targets[0],
            targets[1],
        ]
        .map(|part| bounds(&app, part));
        for (i, &part) in parts.iter().enumerate() {
            assert_inside(part, panel);
            for &other in &parts[..i] {
                assert!(
                    part.intersect(other).is_empty(),
                    "{part:?} overlaps {other:?}"
                );
            }
        }
        assert_eq!(parts[3].min.y - parts[1].max.y, 12.0);
        assert_eq!(parts[4].min.y, parts[3].min.y);
        assert_eq!(parts[4].min.x - parts[3].max.x, 12.0);

        let scroll = children(&app, wall)[1];
        let viewport = bounds(&app, scroll);
        assert_inside(viewport, panel);
        assert!(viewport.height() >= MIN_VIEWPORT_PX);
        let tile = the_tile(&mut app);
        let fields = *children(&app, scroll).last().unwrap();
        let question = bounds(&app, tile);
        let field_row = bounds(&app, fields);
        assert!(field_row.min.y >= question.max.y);
        let world = app.world_mut();
        let cards: Vec<_> = world
            .query_filtered::<Entity, With<TreeCard>>()
            .iter(world)
            .collect();
        assert_eq!(cards.len(), 7);
        for card in cards {
            let rect = bounds(&app, card);
            assert!(rect.max.y <= question.min.y);
            assert!(rect.min.x >= viewport.min.x && rect.max.x <= viewport.max.x);
        }
        for rect in [question, field_row] {
            assert!(rect.min.x >= viewport.min.x && rect.max.x <= viewport.max.x);
        }

        let end = scroll_range(&app, scroll);
        assert!(end > 0.0);
        scroll_to(&mut app, scroll, end);
        let last_line = *children(&app, tile).last().unwrap();
        assert_inside(bounds(&app, last_line), viewport);
        assert_inside(bounds(&app, fields), viewport);
        for &field in children(&app, fields) {
            assert_inside(bounds(&app, field), viewport);
        }
    }

    #[test]
    fn the_card_id_is_one_line() {
        let mut app = laid_out_wall(day16(Some(test_pack())));
        let wall = panel_entity(&mut app);
        let scroll = children(&app, wall)[1];
        let viewport = bounds(&app, scroll);
        let columns = children(&app, scroll);
        let planetary = children(&app, columns[0])[0];
        let fields = bounds(&app, columns[1]);
        assert_eq!(fields.min.y, viewport.min.y);
        assert_eq!(fields.max.x, viewport.max.x);
        assert_eq!(fields.width(), 120.0);
        let heading = children(&app, children(&app, planetary)[0]);
        let title = bounds(&app, heading[0]);
        let tier = bounds(&app, heading[1]);
        assert!(tier.min.x - title.max.x >= 12.0);
        assert!((title.center().y - tier.center().y).abs() <= 1.0);
        for id in [
            "PLA-1a", "PLA-1b", "PLA-1c", "PLA-2a", "PLA-2b", "PLA-2c", "PLA-2d",
        ] {
            let card = card_entity(&mut app, id);
            let face = children(&app, card);
            let shown_id = children(&app, face[0])[0];
            assert_eq!(app.world().get::<Text>(shown_id).unwrap().0, id);
            assert_eq!(bounds(&app, shown_id).height(), 18.0);
            if id == "PLA-2a" {
                let body = bounds(&app, face[2]);
                let two_lines = 2.0 * crate::ui_theme::CARD_BODY_LINE_PX;
                assert!(body.height() >= two_lines);
                assert_inside(
                    Rect::from_corners(body.min, Vec2::new(body.max.x, body.min.y + two_lines)),
                    viewport,
                );
            }
        }
    }

    #[test]
    fn the_question_buttons_stand_twelve_px_apart() {
        let mut app = laid_out_wall(day16(Some(test_pack())));
        let tile = the_tile(&mut app);
        let title = bounds(&app, children(&app, tile)[0]);
        assert!((20.0..=21.0).contains(&title.height()));
        let mut tags = tag_buttons(&mut app);
        assert_eq!(tags.len(), 3);
        tags.sort_by_key(|(entity, _)| bounds(&app, *entity).min.y as i32);
        assert!(title.contains(Vec2::new(898.0, 268.0)), "{title:?}");
        let mut bottom = title.max.y;
        for (entity, tag) in tags {
            let button = bounds(&app, entity);
            if tag == "weather" {
                assert!(button.contains(Vec2::new(898.0, 307.0)), "{button:?}");
            }
            assert_eq!(button.min.y - bottom, 12.0);
            assert_eq!(button.height(), 32.0);
            for &label in children(&app, entity) {
                let line = bounds(&app, label);
                assert!((15.0..=16.0).contains(&line.height()));
                assert_inside(line, button);
            }
            bottom = button.max.y;
        }
        let subtitle = bounds(&app, children(&app, tile)[2]);
        assert_eq!(subtitle.min.y - bottom, 12.0);
    }

    #[test]
    fn the_tree_wall_uses_the_mock_11_text_and_gaps() {
        let mut app = laid_out_wall(day16(Some(test_pack())));
        let wall = panel_entity(&mut app);
        let panel = bounds(&app, wall);
        let room = app.world().get::<widgets::RoomBeside>(wall).unwrap();
        assert!(panel.min.x >= 16.0 && panel.max.x + room.0 <= 1264.0);
        assert_eq!(panel.min.y, 112.0);
        assert_eq!(
            panel.max.y,
            720. - app.world().resource::<widgets::HudEdges>().bottom
        );
        assert!(bounds(&app, children(&app, wall)[1]).height() >= MIN_VIEWPORT_PX);
        let header = header_of(&mut app, wall);
        let row = children(&app, header);
        let title = bounds(&app, row[0]);
        let close = bounds(&app, row[1]);
        assert!(close.contains(Vec2::new(280., 147.)), "{close:?}");
        let hint = bounds(&app, row[2]);
        assert_eq!(title.height(), 30.0);
        assert_eq!(title.min.x - panel.min.x, 17.0);
        assert_eq!(close.height(), 44.0);
        assert_eq!(close.min.x - title.max.x, 12.0);
        assert_eq!(hint.min.x - close.max.x, 12.0);
        let words = bounds(&app, children(&app, row[2])[0]);
        assert_eq!(words.height(), crate::ui_theme::CAPTION_LINE_PX);
        assert_inside(words, hint);
        // Narrower, it wraps into whole lines without leaving its box or the panel.
        let mut small = laid_out_wall_at(day16(Some(test_pack())), UVec2::new(720, 400));
        let small_wall = panel_entity(&mut small);
        let small_header = header_of(&mut small, small_wall);
        let small_hint = children(&small, small_header)[2];
        let box_ = bounds(&small, small_hint);
        let words = bounds(&small, children(&small, small_hint)[0]);
        let lines = words.height() / crate::ui_theme::CAPTION_LINE_PX;
        assert!(
            lines >= 1. && (lines - lines.round()).abs() < 0.01,
            "{lines} lines"
        );
        assert_inside(words, box_);
        assert_inside(box_, bounds(&small, small_wall));
        let targets = children(&app, row[3]);
        assert_eq!(targets.len(), 2);
        for &target in targets {
            let outer = bounds(&app, target);
            assert_eq!(outer.height(), 52.0);
            let lines = children(&app, target);
            assert_eq!(lines.len(), 2);
            let name = bounds(&app, lines[0]);
            let status = bounds(&app, lines[1]);
            assert_inside(name, outer);
            assert_inside(status, outer);
            assert_eq!(name.max.y, status.min.y);
            let above = name.min.y - outer.min.y;
            let below = outer.max.y - status.max.y;
            assert!((above - below).abs() <= 1.0);
        }

        for first in ["PLA-2a", "PLA-1a"] {
            let card = card_entity(&mut app, first);
            let parent = app.world().get::<ChildOf>(card).unwrap().parent();
            let mut right = None;
            for &entity in children(&app, parent) {
                let outer = bounds(&app, entity);
                let id = &app.world().get::<TreeCard>(entity).unwrap().0;
                let width = match id.as_str() {
                    "PLA-2a" | "PLA-2b" => 108.0,
                    "PLA-2c" | "PLA-2d" => 192.0,
                    _ => 150.0,
                };
                assert_eq!(outer.width(), width);
                if let Some(edge) = right {
                    assert_eq!(outer.min.x - edge, 12.0);
                }
                right = Some(outer.max.x);
                let face = children(&app, entity);
                let shown_name = children(&app, face[0])[1];
                let name = bounds(&app, shown_name);
                assert!(matches!(name.height() as u32, 20..=21 | 40..=42));
                let layout = app.world().get::<TextLayout>(shown_name).unwrap();
                assert_eq!(layout.linebreak, LineBreak::WordBoundary);
                assert_eq!(bounds(&app, face[1]).min.y - name.max.y, 6.0);
                for &child in face {
                    assert_inside(bounds(&app, child), outer);
                    if let Some(parts) = app.world().get::<Children>(child) {
                        for part in parts.iter() {
                            assert_inside(bounds(&app, part), outer);
                        }
                    }
                }
            }
        }
        let count = card_entity(&mut app, LONG_COUNT);
        let badge = bounds(&app, children(&app, count)[1]);
        assert!((20.0..=21.0).contains(&badge.height()));
    }

    #[test]
    fn the_header_targets_and_tags_stay_in_view_above_the_covered_hall() {
        let scratch = Scratch::new("tree-wall-over-hall");
        let (mut table, _) = wall_app(&scratch);
        let mut app = laid_out_wall(day16(Some(test_pack())));
        let wall = panel_entity(&mut app);
        let panel = bounds(&app, wall);
        assert!(panel.contains(hall_screen_point(&mut table, BENCH_1)));
        let target = target_entity(&mut app, BENCH_1);
        assert!(bounds(&app, target).contains(Vec2::new(220., 207.)));

        let rounding = 1.0;
        let in_view = panel.inflate(rounding - SECTION_GAP_PX - SURFACE_BORDER_PX);
        let targets = [BENCH_1, BENCH_2].map(|bench| target_entity(&mut app, bench));
        let tags = tag_buttons(&mut app).into_iter().map(|(entity, _)| entity);
        for entity in targets.into_iter().chain(tags) {
            let node = bounds(&app, entity);
            assert!(
                in_view.contains(node.min) && in_view.contains(node.max),
                "{entity} at {node:?} is clipped by the panel {panel:?}"
            );
        }
    }
}
