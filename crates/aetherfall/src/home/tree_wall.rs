//! The tree wall: its panel of Planetary cards, a card dragged onto a Bench hall in the world or
//! onto one of the panel's hall targets, and a secondary click with one Bench selected (M10 Task
//! 11, MOCK TreeWall). Also the node the news digest fills on its title row (M22 Task 8).

use af_home::{command::HomeAction, ids::BenchId, jobs::JobChoice, ledger::Bench, sim::HomeSim};
use bevy::{
    ecs::system::SystemParam,
    picking::{hover::HoverMap, pointer::PointerId},
    prelude::*,
    text::LineBreak,
    ui::UiScale,
    ui_widgets::Activate,
};

use super::{
    BELOW_TOP_ROW_PX, HomeScene,
    driver::{HomeGame, HomeLook, HomeReplay, HomeSystems},
    hud::area_ink,
    input::place_under,
    layout::Place,
    pick::HomeSelection,
    text::{HomeText, area_name, discovery_name},
    views::{CardView, can_pick_up, hall_lines, is_locked, target_name, tier2_header, tree_cards},
};
use crate::{
    AppState,
    ui_theme::{ACTION_HEIGHT_PX, Elevation, UiFont, UiTheme, card_spec, surface},
    widgets::{self, PANEL_MARGIN_PX, PANEL_PAD_PX, SMALL_TEXT_PX, TEXT_PX},
};

/// The panel stands below the news digest's title row, which keeps the row under the date line.
const PANEL_TOP_PX: f32 = BELOW_TOP_ROW_PX + ACTION_HEIGHT_PX + PANEL_MARGIN_PX;
/// At most this share of the window, so the Bench halls near the bottom stay in view as drop
/// places (M10 Task 11).
const PANEL_MAX_HEIGHT_PERCENT: f32 = 60.0;
const CARD_WIDTH_PX: f32 = 150.0;
const FIELD_WIDTH_PX: f32 = 120.0;
const TARGET_WIDTH_PX: f32 = 300.0;
const GAP_PX: f32 = 8.0;
const CARD_LINE_GAP_PX: f32 = 2.0;
/// The panel sits above the home hint (z 1) and the preview panels (z 2), below the news digest
/// (z 4 and 5); the dragged card's ghost rides above all of them and below the template dialogs.
const PANEL_LAYER: i32 = 3;
const GHOST_LAYER: i32 = 6;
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

/// One of the panel's two drop targets, standing for a Bench hall.
#[derive(Component)]
pub struct HallTarget(pub BenchId);

/// One of the five dim ring-field columns, by its `text.ron` key.
#[derive(Component)]
pub struct FieldColumn(pub &'static str);

/// The panel's root node.
#[derive(Component)]
struct TreeWallPanel;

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
struct CloseTreeWall;

/// A pending research drag shared by the panel drop and the world drag-end paths.
#[derive(Resource, Default)]
pub struct TreeDrag(Option<String>);

impl TreeDrag {
    /// Begin a primary drag for a card whose research is offered by a Bench.
    /// Returns true when the caller should create the drag ghost.
    pub fn begin_primary(&mut self, discovery: &str, can_pick_up: bool) -> bool {
        if !can_pick_up || self.0.is_some() {
            return false;
        }
        self.0 = Some(discovery.to_owned());
        true
    }

    /// Clear the pending drag on a secondary press.
    pub fn cancel(&mut self) {
        self.0 = None;
    }

    /// Cancel any drag and assign a pickable card to the sole selected Bench.
    /// Pickability comes from offers across all Benches. The sim checks the chosen Bench.
    pub fn click_secondary(
        &mut self,
        discovery: &str,
        can_pick_up: bool,
        selected_benches: &[BenchId],
    ) -> Option<HomeAction> {
        self.cancel();
        let [bench] = selected_benches else {
            return None;
        };
        can_pick_up.then(|| assign_research(*bench, discovery.to_owned()))
    }

    /// Resolve a primary drop on a panel target using the dragged card's discovery.
    /// Picking dispatches this before drag end, which finds the drag already consumed.
    pub fn drop_on_panel(
        &mut self,
        discovery: &str,
        target: BenchId,
        benches: &[Bench],
    ) -> Option<HomeAction> {
        self.finish(discovery, Some(target), benches)
    }

    /// End a primary drag. Pass a hall only for a world hit in the release frame.
    /// An outside release, a UI hit, or any other place ends the drag with no action.
    pub fn end_primary(
        &mut self,
        discovery: &str,
        world_hall: Option<BenchId>,
        benches: &[Bench],
    ) -> Option<HomeAction> {
        self.finish(discovery, world_hall, benches)
    }

    fn finish(
        &mut self,
        discovery: &str,
        target: Option<BenchId>,
        benches: &[Bench],
    ) -> Option<HomeAction> {
        if self.0.as_deref() != Some(discovery) {
            return None;
        }
        let discovery = self.0.take()?;
        let bench = target.filter(|id| benches.iter().any(|bench| bench.id == *id))?;
        Some(assign_research(bench, discovery))
    }
}

fn assign_research(bench: BenchId, discovery: String) -> HomeAction {
    // The driver stamps the action. The sim handles refusals such as WrongBench.
    HomeAction::Assign {
        bench,
        job: JobChoice::Research { discovery },
    }
}

/// Mounts the tree wall's panel and its pointer observers; the panel opens and closes with
/// `TreeWallOpen`, and its lines follow the ledger while it is open.
pub fn add_tree_wall(app: &mut App) {
    app.init_resource::<TreeWallOpen>()
        .init_resource::<TreeDrag>()
        .add_systems(OnExit(AppState::Home), close_on_leaving_home)
        .add_systems(
            Update,
            (
                mount_panel.run_if(resource_changed::<TreeWallOpen>),
                show_panel_lines.run_if(resource_exists_and_changed::<HomeGame>),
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
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
    mut commands: Commands,
) {
    if !open.0 {
        for panel in &panels {
            commands.entity(panel).despawn();
        }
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

/// Top to bottom: the title and Close, the hint, the Planetary column beside the five dim
/// fields, and the two hall targets (MOCK TreeWall).
fn spawn_panel(commands: &mut Commands, wall: WallLook) {
    let cards = tree_cards(wall.sim, wall.text);
    commands
        .spawn((
            TreeWallPanel,
            HomeScene,
            GlobalZIndex(PANEL_LAYER),
            widgets::panel_at(panel_node()),
            UiTransform::from_translation(Val2::percent(-50.0, 0.0)),
        ))
        // The panel takes the pointer, so a release over it is never a release over the world.
        .insert(Pickable::default())
        .with_children(|panel| {
            spawn_title_row(panel, wall);
            spawn_wrapped(
                panel,
                widgets::label(
                    wall.theme,
                    wall.text.line("tree_wall.hint"),
                    SMALL_TEXT_PX,
                    UiFont::Body,
                    UiTheme::SECONDARY_TEXT,
                ),
            );
            panel.spawn(columns_row()).with_children(|columns| {
                spawn_planetary_column(columns, wall, &cards);
                spawn_field_columns(columns, wall);
            });
            panel.spawn(widgets::row()).with_children(|targets| {
                for hall in hall_lines(wall.sim, wall.text, wall.ring_segments) {
                    spawn_target(targets, wall, hall.bench, &hall.line);
                }
            });
        });
}

fn panel_node() -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: Val::Percent(50.0),
        top: Val::Px(PANEL_TOP_PX),
        max_height: Val::Percent(PANEL_MAX_HEIGHT_PERCENT),
        flex_direction: FlexDirection::Column,
        padding: UiRect::all(Val::Px(PANEL_PAD_PX)),
        row_gap: Val::Px(GAP_PX),
        overflow: Overflow::clip(),
        ..default()
    }
}

fn columns_row() -> impl Bundle {
    (
        Node {
            align_items: AlignItems::FlexStart,
            column_gap: Val::Px(GAP_PX * 2.0),
            ..default()
        },
        Pickable::IGNORE,
    )
}

fn spawn_title_row(panel: &mut ChildSpawnerCommands, wall: WallLook) {
    panel.spawn(widgets::row()).with_children(|row| {
        row.spawn(widgets::label(
            wall.theme,
            wall.text.line("tree_wall.title"),
            TEXT_PX,
            UiFont::Heading,
            UiTheme::PRIMARY_TEXT,
        ));
        row.spawn(widgets::button(
            wall.theme,
            wall.text.line("tree_wall.close"),
            CloseTreeWall,
        ))
        .observe(close_panel);
    });
}

fn close_panel(_activate: On<Activate>, mut open: ResMut<TreeWallOpen>) {
    open.0 = false;
}

/// The Planetary column: its header, then each tier's header over its row of cards.
fn spawn_planetary_column(columns: &mut ChildSpawnerCommands, wall: WallLook, cards: &[CardView]) {
    let tiers = [
        (1, wall.text.line("tree_wall.tier1").to_owned()),
        (2, tier2_header(wall.sim.data(), wall.text)),
    ];
    columns.spawn(column(GAP_PX)).with_children(|planetary| {
        planetary.spawn(widgets::label(
            wall.theme,
            wall.text.line("tree_wall.pla_header"),
            TEXT_PX,
            UiFont::BodyMedium,
            UiTheme::PRIMARY_TEXT,
        ));
        for (tier, header) in tiers {
            planetary.spawn(widgets::label(
                wall.theme,
                header,
                SMALL_TEXT_PX,
                UiFont::Body,
                UiTheme::SECONDARY_TEXT,
            ));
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
            column_gap: Val::Px(GAP_PX),
            ..default()
        },
        Pickable::IGNORE,
    )
}

/// One card: id and tier, name, state, the common use's text and the areas in words. Only the
/// card node takes the pointer, so a drag that begins anywhere on it drags the card.
fn spawn_card(row: &mut ChildSpawnerCommands, wall: WallLook, card: &CardView) {
    let mut node = Node {
        width: Val::Px(CARD_WIDTH_PX),
        flex_direction: FlexDirection::Column,
        padding: UiRect::all(Val::Px(GAP_PX)),
        row_gap: Val::Px(CARD_LINE_GAP_PX),
        ..default()
    };
    let card_surface = surface(&card_spec(false, false), &mut node);
    let name_ink = if is_locked(wall.sim.data(), &card.id) {
        UiTheme::DISABLED_TEXT
    } else {
        UiTheme::PRIMARY_TEXT
    };
    row.spawn((TreeCard(card.id.clone()), node, card_surface))
        .observe(pick_up_card)
        .observe(move_ghost)
        .observe(release_card)
        .observe(assign_on_secondary_click)
        .with_children(|face| {
            let small = |words: String, role, ink| {
                widgets::label(wall.theme, words, SMALL_TEXT_PX, role, ink)
            };
            let tier_line = format!("{} - Tier {}", card.id, card.tier);
            face.spawn(small(tier_line, UiFont::Mono, UiTheme::SECONDARY_TEXT));
            spawn_wrapped(face, small(card.name.clone(), UiFont::BodyMedium, name_ink));
            face.spawn((
                CardStateLine(card.id.clone()),
                small(card.state_line.clone(), UiFont::Body, state_ink(card)),
            ));
            spawn_wrapped(
                face,
                small(card.body.clone(), UiFont::Body, UiTheme::SECONDARY_TEXT),
            );
            spawn_areas(face, wall, card);
        });
}

/// The areas in words, each in its area's colour as a second cue; a held card names none.
fn spawn_areas(face: &mut ChildSpawnerCommands, wall: WallLook, card: &CardView) {
    if card.areas.is_empty() {
        spawn_wrapped(
            face,
            widgets::label(
                wall.theme,
                wall.text.line("tree_wall.no_areas"),
                SMALL_TEXT_PX,
                UiFont::Body,
                UiTheme::SECONDARY_TEXT,
            ),
        );
        return;
    }
    face.spawn(widgets::row()).with_children(|areas| {
        for &area in &card.areas {
            areas.spawn(widgets::label(
                wall.theme,
                area_name(area, wall.text),
                SMALL_TEXT_PX,
                UiFont::BodyMedium,
                area_ink(area),
            ));
        }
    });
}

/// A card that can be picked up reads in brass; a locked one is dim; the words say which.
fn state_ink(card: &CardView) -> Color {
    if card.can_pick_up {
        UiTheme::ACCENT
    } else {
        UiTheme::SECONDARY_TEXT
    }
}

/// The five ring fields, dim and empty in the slice (V2 L1525).
fn spawn_field_columns(columns: &mut ChildSpawnerCommands, wall: WallLook) {
    columns.spawn(column(GAP_PX)).with_children(|fields| {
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
            UiTheme::DISABLED_TEXT,
        ));
}

/// A drop target: the hall's name over its live hall line. A drop anywhere on it reaches its
/// observer, since the drop propagates from its child nodes.
fn spawn_target(targets: &mut ChildSpawnerCommands, wall: WallLook, bench: BenchId, line: &str) {
    let mut node = Node {
        width: Val::Px(TARGET_WIDTH_PX),
        flex_direction: FlexDirection::Column,
        padding: UiRect::all(Val::Px(GAP_PX)),
        row_gap: Val::Px(CARD_LINE_GAP_PX),
        ..default()
    };
    let well = Elevation::Flush.components(&mut node);
    targets
        .spawn((HallTarget(bench), node, well))
        .observe(drop_on_target)
        .with_children(|target| {
            target.spawn(widgets::label(
                wall.theme,
                target_name(bench, wall.text),
                SMALL_TEXT_PX,
                UiFont::BodyMedium,
                UiTheme::PRIMARY_TEXT,
            ));
            target.spawn((
                TargetLine(bench),
                widgets::label(
                    wall.theme,
                    line,
                    SMALL_TEXT_PX,
                    UiFont::Body,
                    UiTheme::SECONDARY_TEXT,
                ),
            ));
        });
}

fn column(gap_px: f32) -> impl Bundle {
    (
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(gap_px),
            ..default()
        },
        Pickable::IGNORE,
    )
}

/// Spawns a label whose long lines wrap at word boundaries; `widgets::label` keeps a line whole.
fn spawn_wrapped(parent: &mut ChildSpawnerCommands, label: impl Bundle) {
    parent
        .spawn(label)
        .insert(TextLayout::linebreak(LineBreak::WordBoundary));
}

/// The orders the tree wall gives: the drag, the outbox and the replay guard.
#[derive(SystemParam)]
struct TreeOrders<'w> {
    drag: ResMut<'w, TreeDrag>,
    game: ResMut<'w, HomeGame>,
    replay: Option<Res<'w, HomeReplay>>,
}

impl TreeOrders<'_> {
    fn can_pick_up(&self, discovery: &str) -> bool {
        can_pick_up(&self.game.sim, discovery)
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

/// A primary drag of a card that can be picked up takes the card and spawns its ghost; any other
/// drag does nothing (R22).
fn pick_up_card(
    start: On<PointerDragStart>,
    cards: Query<&TreeCard>,
    mut orders: TreeOrders,
    theme: Res<UiTheme>,
    scale: Option<Res<UiScale>>,
    mut commands: Commands,
) {
    if start.button != PointerButton::Primary {
        return;
    }
    let Ok(card) = cards.get(start.entity) else {
        return;
    };
    let can_pick_up = orders.can_pick_up(&card.0);
    if orders.drag.begin_primary(&card.0, can_pick_up) {
        let name = discovery_name(&card.0, orders.game.sim.data());
        let at = ghost_at(start.pointer.position, scale.as_deref());
        commands.spawn(ghost(&theme, name, at));
    }
}

/// The ghost: a chip with the card's name that follows the pointer and ignores picking.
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

/// A drop on a hall target assigns the dragged card's research to its Bench. Picking sends the
/// drop before the drag end, so the drag is spent here and the drag end gives nothing more.
fn drop_on_target(
    drop: On<PointerDragDrop>,
    targets: Query<&HallTarget>,
    cards: Query<&TreeCard>,
    parents: Query<&ChildOf>,
    mut orders: TreeOrders,
) {
    if drop.button != PointerButton::Primary {
        return;
    }
    let (Ok(target), Some(card)) = (
        targets.get(drop.entity),
        card_of(drop.dropped, &cards, &parents),
    ) else {
        return;
    };
    let benches = orders.benches();
    let action = orders.drag.drop_on_panel(&card.0, target.0, &benches);
    orders.push(action);
}

/// The card an entity belongs to: itself or its nearest card ancestor.
fn card_of<'a>(
    entity: Entity,
    cards: &'a Query<&TreeCard>,
    parents: &Query<&ChildOf>,
) -> Option<&'a TreeCard> {
    std::iter::once(entity)
        .chain(parents.iter_ancestors(entity))
        .find_map(|entity| cards.get(entity).ok())
}

/// The primary release ends the drag: the ghost goes, and a drag no target took assigns the
/// Bench whose hall lies under a release over the world. Anything else gives no order.
fn release_card(
    end: On<PointerDragEnd>,
    cards: Query<&TreeCard>,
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
    let Ok(card) = cards.get(end.entity) else {
        return;
    };
    let hall = world.hall_under(end.pointer.id, end.pointer.position);
    let benches = orders.benches();
    let action = orders.drag.end_primary(&card.0, hall, &benches);
    orders.push(action);
}

/// A secondary click on a card that can be picked up, with exactly one Bench selected, assigns
/// it to that Bench (H29). Any secondary click ends a drag.
fn assign_on_secondary_click(
    click: On<PointerClick>,
    cards: Query<&TreeCard>,
    selection: Res<HomeSelection>,
    mut orders: TreeOrders,
) {
    if click.button != PointerButton::Secondary {
        return;
    }
    let Ok(card) = cards.get(click.entity) else {
        return;
    };
    let can_pick_up = orders.can_pick_up(&card.0);
    let action = orders
        .drag
        .click_secondary(&card.0, can_pick_up, &selection.benches);
    orders.push(action);
}

/// This frame's picking hover and the home camera: what a release lands on in the world.
#[derive(SystemParam)]
struct WorldUnderPointer<'w, 's> {
    hover: Option<Res<'w, HoverMap>>,
    ui: Query<'w, 's, (), IsUi>,
    cameras: Query<'w, 's, (&'static Camera, &'static GlobalTransform), With<Camera3d>>,
    look: Res<'w, HomeLook>,
}

impl WorldUnderPointer<'_, '_> {
    /// The Bench whose hall lies under `position`, for a release over the world only.
    fn hall_under(&self, pointer: PointerId, position: Vec2) -> Option<BenchId> {
        if !self.over_the_world(pointer) {
            return None;
        }
        let (camera, eye) = self.cameras.single().ok()?;
        match place_under(camera, eye, position, &self.look.table)? {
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

    use bevy::{
        camera::NormalizedRenderTarget,
        picking::{
            backend::HitData,
            events::{Pointer, PointerState},
            pointer::Location,
        },
        window::WindowRef,
    };
    use gt_hud::WorldInput;

    use super::*;
    use crate::{
        home::{input::test_view, live_home_app},
        tests::Scratch,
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

    fn dragging_long_count() -> TreeDrag {
        let mut drag = TreeDrag::default();
        assert!(drag.begin_primary(LONG_COUNT, true));
        drag
    }

    fn assign(bench: BenchId) -> HomeAction {
        HomeAction::Assign {
            bench,
            job: JobChoice::Research {
                discovery: LONG_COUNT.to_owned(),
            },
        }
    }

    #[test]
    fn panel_drop_assigns_once_even_if_drop_bubbles_and_drag_end_follows() {
        let mut drag = dragging_long_count();
        assert_eq!(
            drag.drop_on_panel(LONG_COUNT, BENCH_1, &BENCHES),
            Some(assign(BENCH_1))
        );
        assert_eq!(drag.drop_on_panel(LONG_COUNT, BENCH_1, &BENCHES), None);
        assert_eq!(drag.end_primary(LONG_COUNT, Some(BENCH_2), &BENCHES), None);
    }

    #[test]
    fn hall_release_assigns_once_and_leaves_bench_eligibility_to_the_sim() {
        for bench in [BENCH_1, BENCH_2] {
            let mut drag = dragging_long_count();
            assert_eq!(
                drag.end_primary(LONG_COUNT, Some(bench), &BENCHES),
                Some(assign(bench))
            );
            assert_eq!(drag.end_primary(LONG_COUNT, Some(bench), &BENCHES), None);
        }
    }

    #[test]
    fn release_outside_clears_the_drag() {
        let mut drag = dragging_long_count();
        assert_eq!(drag.end_primary(LONG_COUNT, None, &BENCHES), None);
        assert_eq!(drag.end_primary(LONG_COUNT, Some(BENCH_1), &BENCHES), None);
    }

    #[test]
    fn right_button_cancellation_ignores_the_later_primary_release() {
        let mut drag = dragging_long_count();
        drag.cancel();
        assert_eq!(drag.drop_on_panel(LONG_COUNT, BENCH_1, &BENCHES), None);
        assert_eq!(drag.end_primary(LONG_COUNT, Some(BENCH_1), &BENCHES), None);
        assert!(drag.begin_primary(LONG_COUNT, true));
    }

    #[test]
    fn secondary_click_assigns_to_the_sole_selected_bench_including_bench_2() {
        let mut drag = TreeDrag::default();
        for bench in [BENCH_1, BENCH_2] {
            assert_eq!(
                drag.click_secondary(LONG_COUNT, true, &[bench]),
                Some(assign(bench))
            );
        }
    }

    #[test]
    fn secondary_click_with_zero_or_multiple_selected_benches_only_cancels() {
        for selected in [&[][..], &[BENCH_1, BENCH_2][..]] {
            let mut drag = dragging_long_count();
            assert_eq!(drag.click_secondary(LONG_COUNT, true, selected), None);
            assert_eq!(drag.end_primary(LONG_COUNT, Some(BENCH_1), &BENCHES), None);
        }
    }

    #[test]
    fn secondary_click_on_a_locked_card_only_cancels() {
        let mut drag = dragging_long_count();
        assert_eq!(drag.click_secondary("PLA-2d", false, &[BENCH_1]), None);
        assert_eq!(drag.end_primary(LONG_COUNT, Some(BENCH_1), &BENCHES), None);
    }

    #[test]
    fn secondary_assignment_cancels_the_drag_and_ignores_its_release() {
        let mut drag = dragging_long_count();
        assert_eq!(
            drag.click_secondary(LONG_COUNT, true, &[BENCH_1]),
            Some(assign(BENCH_1))
        );
        assert_eq!(drag.drop_on_panel(LONG_COUNT, BENCH_1, &BENCHES), None);
        assert_eq!(drag.end_primary(LONG_COUNT, Some(BENCH_2), &BENCHES), None);
        assert!(drag.begin_primary(LONG_COUNT, true));
    }

    #[test]
    fn unknown_bench_targets_consume_the_release_without_assigning() {
        let unknown = BenchId(2);
        let mut drag = dragging_long_count();
        assert_eq!(drag.drop_on_panel(LONG_COUNT, unknown, &BENCHES), None);
        assert_eq!(drag.end_primary(LONG_COUNT, Some(BENCH_1), &BENCHES), None);

        assert!(drag.begin_primary(LONG_COUNT, true));
        assert_eq!(drag.end_primary(LONG_COUNT, Some(unknown), &BENCHES), None);
        assert_eq!(drag.end_primary(LONG_COUNT, Some(BENCH_1), &BENCHES), None);
    }

    #[test]
    fn an_unoffered_or_unrelated_card_cannot_assign() {
        let mut drag = TreeDrag::default();
        assert!(!drag.begin_primary("PLA-2d", false));
        assert_eq!(drag.drop_on_panel("PLA-2d", BENCH_1, &BENCHES), None);

        assert!(drag.begin_primary(LONG_COUNT, true));
        assert_eq!(drag.drop_on_panel("PLA-2d", BENCH_1, &BENCHES), None);
        assert_eq!(drag.end_primary("PLA-2d", Some(BENCH_1), &BENCHES), None);
        assert_eq!(
            drag.end_primary(LONG_COUNT, Some(BENCH_1), &BENCHES),
            Some(assign(BENCH_1))
        );
    }

    // The panel's app tests. Home is built by `add_home` as the game builds it, with `gt_hud`'s
    // plugin; the hover map and the pointer presses are initialised as `gt_hud`'s own tests do,
    // and no test sets `WorldInput` by hand. Pointer events are triggered on the panel's entities.

    const STORM_SALT: &str = "PLA-2d";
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
        assert!(!can_pick_up(sim, STORM_SALT), "Storm Salt starts locked");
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
        let deck_top = app.world().resource::<HomeLook>().table.deck.top_alt_m as f32;
        let world = app.world_mut();
        let mut cameras = world
            .query_filtered::<(&Camera, &GlobalTransform), (With<Camera3d>, With<HomeScene>)>();
        let (camera, eye) = cameras.single(world).expect("one home camera");
        let point = Vec3::new(east as f32, deck_top, south as f32);
        camera
            .world_to_viewport(eye, point)
            .expect("the point is on screen")
    }

    fn hall_screen_point(app: &mut App, bench: BenchId) -> Vec2 {
        let table = &app.world().resource::<HomeLook>().table;
        let centre = table.place_box(Place::BenchHall(bench)).centre_m;
        screen_point(app, centre)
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
    fn a_drag_of_storm_salt_spawns_nothing_and_pushes_nothing() {
        let scratch = Scratch::new("tree-wall-storm-salt");
        let (mut app, window) = wall_app(&scratch);
        let card = card_entity(&mut app, STORM_SALT);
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
    fn a_right_click_with_no_bench_selected_or_on_storm_salt_pushes_nothing() {
        let scratch = Scratch::new("tree-wall-right-click-none");
        let (mut app, window) = wall_app(&scratch);
        let long_count = card_entity(&mut app, LONG_COUNT);
        let storm_salt = card_entity(&mut app, STORM_SALT);
        clear_outbox(&mut app);

        secondary_click(&mut app, window, long_count);
        select_one_bench(&mut app, BENCH_1);
        secondary_click(&mut app, window, storm_salt);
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
}
