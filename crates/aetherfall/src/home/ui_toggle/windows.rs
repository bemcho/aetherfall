//! Minimize and Hide on each Home window's header, and the tray that brings a hidden window back
//! (owner decision 2026-12-16).
//!
//! Every [`Draggable`] window with a header of its own gets the buttons here, however it is built.
//! What the player did with a window belongs to its name, as its place does: a window the game
//! opens again comes back minimized or hidden, until Home is left. One the player opens shows in
//! full ([`OpenInFull`]). Nothing here reaches the Home simulation.

use std::{collections::BTreeMap, iter};

use af_home::rate::HomeSpeed;
use bevy::{
    ecs::system::SystemParam,
    prelude::*,
    ui::{ComputedUiRenderTargetInfo, OverrideClip, UiSystems},
    ui_widgets::Activate,
};

use crate::{
    AppState,
    home::{HomeScene, driver::HomeGame},
    ui_theme::{ACTION_GAP_PX, ACTION_HEIGHT_PX, ButtonLook, UiTheme},
    widgets::{
        Draggable, KeepLabelsOff, MODAL_LAYER, PANEL_MARGIN_PX, RoomBeside, TrayChip, WindowAction,
        WindowHeader, WindowPlaces, button_with_look, icon_button, ui_rect,
    },
};

const ICON_LINE_PX: f32 = 2.0;

// The tray's row at 1280x720: right of the Docket, left of the live key hint, under the alerts bar.
const TRAY_LEFT_PX: f32 = 220.0;
const TRAY_MAX_WIDTH_PX: f32 = 636.0;

/// The player opened this window, so it shows in full and in front, whatever they did with it
/// before.
#[derive(Event)]
pub(crate) struct OpenInFull(pub Draggable);

pub(crate) use crate::widgets::HeaderIsFull;

/// The Library supplies its own slot before Close.
#[derive(Component)]
#[component(on_add = size_slot)]
pub(crate) struct WindowButtonsSlot;

fn size_slot(
    mut world: bevy::ecs::world::DeferredWorld,
    context: bevy::ecs::lifecycle::HookContext,
) {
    world
        .commands()
        .entity(context.entity)
        .entry::<Node>()
        .and_modify(|mut slot| {
            slot.min_width = px(RoomBeside::STRIP_LENGTH);
            slot.min_height = px(ACTION_HEIGHT_PX);
        });
}

/// The Home clock waits for the player's answer in this window.
#[derive(Component)]
pub(crate) struct HoldsTheClock;

#[derive(Clone, Copy, Debug, PartialEq)]
enum PutAway {
    Minimized { width_px: f32 },
    Hidden,
}

/// The windows the player minimized or hid, by name.
#[derive(Resource, Default)]
pub(super) struct PutAwayWindows(BTreeMap<&'static str, PutAway>);

impl PutAwayWindows {
    pub(super) fn hides_any(&self) -> bool {
        self.0.values().any(|state| *state == PutAway::Hidden)
    }

    pub(super) fn hides(&self, window: Draggable) -> bool {
        self.0.get(window.0) == Some(&PutAway::Hidden)
    }

    fn minimized_width_px(&self, window: Draggable) -> Option<f32> {
        match self.0.get(window.0)? {
            PutAway::Minimized { width_px } => Some(*width_px),
            PutAway::Hidden => None,
        }
    }
}

/// Tells keys and clicks which windows the player sees whole. F1 is `home_ui_shown`'s question.
#[derive(SystemParam)]
pub(crate) struct WindowsInFull<'w, 's> {
    put_away: Option<Res<'w, PutAwayWindows>>,
    windows: Query<'w, 's, &'static Draggable>,
}

impl WindowsInFull<'_, '_> {
    /// A panel that is no window, such as a modal, always shows in full.
    pub(crate) fn shows_panel(&self, panel: Entity) -> bool {
        self.windows
            .get(panel)
            .map_or(true, |window| self.shows(*window))
    }

    pub(crate) fn hidden(&self, window: Draggable) -> bool {
        self.put_away
            .as_ref()
            .is_some_and(|away| away.hides(window))
    }

    pub(crate) fn shows(&self, window: Draggable) -> bool {
        self.put_away
            .as_ref()
            .is_none_or(|put_away| !put_away.0.contains_key(window.0))
    }
}

/// The strip of buttons on one window.
#[derive(Component)]
struct WindowButtons;

#[derive(Component)]
struct WindowButton {
    window: Entity,
    action: WindowAction,
}

/// What a minimized window looked like in full.
#[derive(Component)]
struct Folded {
    node: Node,
    transform: UiTransform,
}

/// A part of a minimized window's body, with the display it had.
#[derive(Component)]
struct FoldedPart(Display);

/// The title's own ink, while it wears the accent.
#[derive(Component)]
struct OwnInk(Color);

/// The row of hidden windows' titles, drawn from these chips.
#[derive(Component)]
struct Tray(Vec<Chip>);

#[derive(Debug, PartialEq)]
struct Chip {
    window: Draggable,
    title: String,
    time_waits_on_it: bool,
}

#[derive(Component)]
struct ChipButton(Draggable);

type FoldedWindows<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Draggable,
        &'static Children,
        &'static Folded,
        &'static mut Node,
        &'static mut UiTransform,
    ),
>;

type FoldingWindows<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Draggable,
        &'static Children,
        &'static UiTransform,
        Has<Folded>,
        &'static mut Node,
    ),
>;

type BodyParts<'w, 's> = Query<
    'w,
    's,
    &'static mut Node,
    (
        Without<Draggable>,
        Without<WindowHeader>,
        Without<WindowButtons>,
    ),
>;

pub(super) fn add_window_buttons(app: &mut App) {
    add_tray_layout(app);
    app.add_systems(
        PostUpdate,
        fit_full_strips
            .after(crate::widgets::fit_full_headers)
            .before(UiSystems::Layout),
    );
    app.init_resource::<PutAwayWindows>()
        .init_resource::<WindowPlaces>()
        .add_observer(press_a_window_button)
        .add_observer(press_a_chip)
        .add_observer(bring_back_in_full)
        .add_systems(OnExit(AppState::Home), forget_put_away_windows)
        .add_systems(
            PostUpdate,
            (
                give_new_windows_their_buttons,
                fold_minimized_windows,
                unfold_restored_windows,
                offer_minimize_or_restore,
                mark_the_headers_time_waits_on,
                keep_the_tray,
            )
                .chain()
                .before(UiSystems::Propagate)
                .run_if(in_state(AppState::Home)),
        );
}

fn forget_put_away_windows(mut put_away: ResMut<PutAwayWindows>) {
    *put_away = PutAwayWindows::default();
}

fn add_tray_layout(app: &mut App) {
    app.add_systems(
        PostUpdate,
        fit_tray
            .after(UiSystems::Propagate)
            .before(UiSystems::Layout),
    );
}

fn fit_tray(mut trays: Query<(&ComputedUiRenderTargetInfo, &mut Node), With<Tray>>) {
    for (target, mut node) in &mut trays {
        let limit =
            px((target.logical_size().x - TRAY_LEFT_PX - PANEL_MARGIN_PX)
                .clamp(0., TRAY_MAX_WIDTH_PX));
        if node.max_width != limit {
            node.max_width = limit;
        }
    }
}

/// A modal has no header, and the alerts bar is its own header, so neither gets buttons.
fn give_new_windows_their_buttons(
    headers: Query<(Entity, &ChildOf), Added<WindowHeader>>,
    windows: Query<Option<&RoomBeside>, With<Draggable>>,
    children: Query<&Children>,
    slots: Query<(), With<WindowButtonsSlot>>,
    words: Query<(), With<Text>>,
    mut commands: Commands,
) {
    for (header, parent) in &headers {
        let window = parent.parent();
        let Ok(room) = windows.get(window) else {
            continue;
        };
        // Hide needs a title for the tray chip that brings the window back.
        if !iter::once(header)
            .chain(children.iter_descendants(header))
            .any(|part| words.contains(part))
        {
            continue;
        }
        let slot = children
            .iter_descendants(header)
            .find(|&part| slots.contains(part));
        let strip = match (slot, room) {
            (Some(slot), _) => commands.spawn((strip_in_a_slot(), ChildOf(slot))),
            (None, Some(room)) if room.0 > 0. => {
                commands.spawn((strip_beside_the_frame(), OverrideClip, ChildOf(window)))
            }
            (None, _) => commands.spawn((strip_at_the_header_end(), OverrideClip, ChildOf(window))),
        }
        .insert((WindowButtons, KeepLabelsOff, ZIndex(1), Pickable::IGNORE))
        .id();
        for action in [
            WindowAction::Minimize,
            WindowAction::Restore,
            WindowAction::Hide,
        ] {
            let button = WindowButton { window, action };
            commands.spawn((
                icon_button(button, ACTION_HEIGHT_PX, icon(action)),
                action,
                ChildOf(strip),
            ));
        }
    }
}

type FullHeaderWindows<'w, 's> = Query<
    'w,
    's,
    (&'static RoomBeside, &'static Node),
    (With<HeaderIsFull>, Without<WindowButtons>),
>;

fn fit_full_strips(
    windows: FullHeaderWindows,
    mut strips: Query<(&ChildOf, &mut Node), With<WindowButtons>>,
) {
    for (parent, mut strip) in &mut strips {
        if let Ok((room, frame)) = windows.get(parent.parent()) {
            strip.set_if_neq(if room.0 > 0. {
                strip_beside_the_frame()
            } else {
                Node {
                    top: frame.padding.top,
                    right: if frame.flex_direction == FlexDirection::RowReverse {
                        frame.padding.right
                    } else {
                        Val::Auto
                    },
                    ..strip_at_the_header_end()
                }
            });
        }
    }
}

/// An absolute node takes no room, so nothing else in the window moves.
fn strip() -> Node {
    Node {
        position_type: PositionType::Absolute,
        column_gap: px(ACTION_GAP_PX),
        ..default()
    }
}

fn strip_at_the_header_end() -> Node {
    Node {
        align_self: AlignSelf::FlexEnd,
        ..strip()
    }
}

fn strip_in_a_slot() -> Node {
    Node {
        right: px(0),
        align_self: AlignSelf::Center,
        ..strip()
    }
}

fn strip_beside_the_frame() -> Node {
    Node {
        left: percent(100),
        top: px(0),
        margin: UiRect::left(px(ACTION_GAP_PX)),
        ..strip()
    }
}

/// A low bar, an empty window, or a chevron that points down to the tray.
fn icon(action: WindowAction) -> impl Bundle {
    let line = px(ICON_LINE_PX);
    let (node, fill, turn) = match action {
        WindowAction::Minimize => (
            Node {
                width: px(10),
                height: line,
                margin: UiRect::top(px(6)),
                ..default()
            },
            UiTheme::PRIMARY_TEXT,
            Rot2::IDENTITY,
        ),
        WindowAction::Restore => (
            Node {
                width: px(10),
                height: px(8),
                border: UiRect {
                    top: line,
                    ..UiRect::all(px(1))
                },
                ..default()
            },
            Color::NONE,
            Rot2::IDENTITY,
        ),
        WindowAction::Hide => (
            Node {
                width: px(7),
                height: px(7),
                border: UiRect {
                    right: line,
                    bottom: line,
                    ..default()
                },
                margin: UiRect::bottom(px(3)),
                ..default()
            },
            Color::NONE,
            Rot2::degrees(45.0),
        ),
    };
    (
        node,
        BackgroundColor(fill),
        BorderColor::all(UiTheme::PRIMARY_TEXT),
        UiTransform::from_rotation(turn),
        Pickable::IGNORE,
    )
}

fn press_a_window_button(
    press: On<Activate>,
    buttons: Query<&WindowButton>,
    windows: Query<(&Draggable, &ComputedNode, &UiGlobalTransform)>,
    mut put_away: ResMut<PutAwayWindows>,
    mut places: ResMut<WindowPlaces>,
    mut commands: Commands,
) {
    let Ok(button) = buttons.get(press.entity) else {
        return;
    };
    let Ok((&window, measured, centre)) = windows.get(button.window) else {
        return;
    };
    match button.action {
        WindowAction::Minimize => {
            let face = ui_rect(measured, centre);
            let width_px = face.width();
            // The header stays under the pointer, even in a window that is centred on its height.
            places.pin(window, face.min);
            put_away.0.insert(window.0, PutAway::Minimized { width_px });
            info!("Home window {} minimized", window.0);
        }
        WindowAction::Restore => commands.trigger(OpenInFull(window)),
        WindowAction::Hide => {
            places.unpin(window);
            put_away.0.insert(window.0, PutAway::Hidden);
            info!("Home window {} hidden", window.0);
        }
    }
}

fn press_a_chip(press: On<Activate>, chips: Query<&ChipButton>, mut commands: Commands) {
    if let Ok(chip) = chips.get(press.entity) {
        commands.trigger(OpenInFull(chip.0));
    }
}

fn bring_back_in_full(
    opened: On<OpenInFull>,
    mut put_away: ResMut<PutAwayWindows>,
    mut places: ResMut<WindowPlaces>,
) {
    let window = opened.event().0;
    places.unpin(window);
    places.bring_to_front(window);
    match put_away.0.remove(window.0) {
        Some(PutAway::Minimized { .. }) => info!("Home window {} restored", window.0),
        Some(PutAway::Hidden) => info!("Home window {} shown", window.0),
        None => {}
    }
}

/// Runs each frame, so a window that opens again and a body that is built again fold too. A part
/// without a display takes no pointer or wheel, and keeps its scroll.
fn fold_minimized_windows(
    put_away: Res<PutAwayWindows>,
    mut windows: FoldingWindows,
    mut parts: BodyParts,
    mut commands: Commands,
) {
    for (entity, window, children, transform, folded, mut node) in &mut windows {
        let Some(width_px) = put_away.minimized_width_px(*window) else {
            continue;
        };
        if !folded {
            commands.entity(entity).insert(Folded {
                node: node.clone(),
                transform: *transform,
            });
            node.width = px(width_px);
            node.height = Val::Auto;
        }
        for &child in children {
            if let Ok(mut part) = parts.get_mut(child)
                && part.display != Display::None
            {
                commands.entity(child).insert(FoldedPart(part.display));
                part.display = Display::None;
            }
        }
    }
}

fn unfold_restored_windows(
    put_away: Res<PutAwayWindows>,
    mut windows: FoldedWindows,
    mut parts: Query<(&FoldedPart, &mut Node), Without<Draggable>>,
    mut commands: Commands,
) {
    for (entity, window, children, folded, mut node, mut transform) in &mut windows {
        if put_away.minimized_width_px(*window).is_some() {
            continue;
        }
        node.clone_from(&folded.node);
        *transform = folded.transform;
        commands.entity(entity).remove::<Folded>();
        for &child in children {
            if let Ok((shown_as, mut part)) = parts.get_mut(child) {
                part.display = shown_as.0;
                commands.entity(child).remove::<FoldedPart>();
            }
        }
    }
}

/// Restore stands in Minimize's place on a minimized window.
fn offer_minimize_or_restore(
    put_away: Res<PutAwayWindows>,
    windows: Query<&Draggable>,
    mut buttons: Query<(&WindowButton, &mut Node)>,
) {
    for (button, mut node) in &mut buttons {
        let Ok(window) = windows.get(button.window) else {
            continue;
        };
        let minimized = put_away.minimized_width_px(*window).is_some();
        let offered = match button.action {
            WindowAction::Minimize => !minimized,
            WindowAction::Restore => minimized,
            WindowAction::Hide => true,
        };
        let display = if offered {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
}

#[derive(SystemParam)]
struct WindowTitles<'w, 's> {
    headers: Query<'w, 's, (), With<WindowHeader>>,
    children: Query<'w, 's, &'static Children>,
    words: Query<'w, 's, &'static Text>,
}

impl WindowTitles<'_, '_> {
    /// The first words of the window's header.
    fn title_of(&self, window: Entity) -> Option<Entity> {
        let parts = self.children.get(window).ok()?;
        let header = parts.iter().find(|&part| self.headers.contains(part))?;
        iter::once(header)
            .chain(self.children.iter_descendants(header))
            .find(|&part| self.words.contains(part))
    }

    fn words_of(&self, window: Entity) -> Option<String> {
        let title = self.words.get(self.title_of(window)?).ok()?;
        Some(title.0.clone())
    }
}

fn time_is_stopped(game: Option<&HomeGame>) -> bool {
    game.is_some_and(|game| game.speed == HomeSpeed::Paused)
}

/// A minimized window's title wears the accent while the clock waits on the window.
fn mark_the_headers_time_waits_on(
    game: Option<Res<HomeGame>>,
    put_away: Res<PutAwayWindows>,
    windows: Query<(Entity, &Draggable), With<HoldsTheClock>>,
    titles: WindowTitles,
    mut inks: Query<(&mut TextColor, Option<&OwnInk>)>,
    mut commands: Commands,
) {
    let stopped = time_is_stopped(game.as_deref());
    for (entity, window) in &windows {
        let Some(title) = titles.title_of(entity) else {
            continue;
        };
        let Ok((mut ink, own_ink)) = inks.get_mut(title) else {
            continue;
        };
        let time_waits_on_it = stopped && put_away.minimized_width_px(*window).is_some();
        match own_ink {
            None if time_waits_on_it => {
                commands.entity(title).insert(OwnInk(ink.0));
                ink.0 = UiTheme::ACCENT;
            }
            Some(own) if !time_waits_on_it => {
                ink.0 = own.0;
                commands.entity(title).remove::<OwnInk>();
            }
            _ => {}
        }
    }
}

/// Draws the tray again when its chips change, and takes it away with the last one. A window that
/// has nothing to show, such as the covenants without one, gets no chip.
fn keep_the_tray(
    game: Option<Res<HomeGame>>,
    theme: Res<UiTheme>,
    put_away: Res<PutAwayWindows>,
    windows: Query<(Entity, &Draggable, &Visibility, Has<HoldsTheClock>)>,
    titles: WindowTitles,
    trays: Query<(Entity, &Tray)>,
    mut commands: Commands,
) {
    let stopped = time_is_stopped(game.as_deref());
    let mut chips: Vec<Chip> = windows
        .iter()
        .filter(|(_, window, shown_as, _)| {
            put_away.hides(**window) && **shown_as != Visibility::Hidden
        })
        .filter_map(|(entity, window, _, holds_the_clock)| {
            Some(Chip {
                window: *window,
                title: titles.words_of(entity)?,
                time_waits_on_it: stopped && holds_the_clock,
            })
        })
        .collect();
    chips.sort_unstable_by_key(|chip| chip.window.0);

    let drawn = trays.iter().next();
    let drawn_chips = drawn.map_or(&[][..], |(_, tray)| tray.0.as_slice());
    if drawn_chips == chips {
        return;
    }
    if let Some((tray, _)) = drawn {
        commands.entity(tray).despawn();
    }
    if !chips.is_empty() {
        spawn_tray(&mut commands, &theme, chips);
    }
}

/// The tray stands over every window the player can drag, and under the modals.
fn spawn_tray(commands: &mut Commands, theme: &UiTheme, chips: Vec<Chip>) {
    let tray = commands
        .spawn((
            HomeScene,
            crate::home::hud::AlertTray,
            Node {
                position_type: PositionType::Absolute,
                left: px(TRAY_LEFT_PX),
                bottom: px(PANEL_MARGIN_PX),
                max_width: px(TRAY_MAX_WIDTH_PX),
                flex_wrap: FlexWrap::WrapReverse,
                column_gap: px(ACTION_GAP_PX),
                row_gap: px(ACTION_GAP_PX),
                ..default()
            },
            GlobalZIndex(MODAL_LAYER - 1),
            ZIndex(i32::MAX),
            Pickable::IGNORE,
        ))
        .id();
    for chip in &chips {
        let look = if chip.time_waits_on_it {
            ButtonLook::Brass
        } else {
            ButtonLook::Slate
        };
        commands.spawn((
            button_with_look(theme, &chip.title, ChipButton(chip.window), look),
            KeepLabelsOff,
            TrayChip,
            ChildOf(tray),
        ));
    }
    commands.entity(tray).insert(Tray(chips));
}

/// Presses the window buttons as the pointer does, for every module whose windows have them.
#[cfg(test)]
pub(crate) mod fixtures {
    use super::*;
    use crate::widgets::ui_fixtures::window_named;

    /// What the player sees of a window.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum Showing {
        InFull,
        Minimized,
        Hidden,
    }

    pub(crate) fn showing(app: &mut App, name: &str) -> Showing {
        let window = window_named(app, name);
        let window = app.world().entity(window);
        if window.get::<Visibility>() == Some(&Visibility::Hidden) {
            Showing::Hidden
        } else if window.contains::<Folded>() {
            Showing::Minimized
        } else {
            Showing::InFull
        }
    }

    pub(crate) fn minimize(app: &mut App, name: &str) {
        press(app, name, WindowAction::Minimize);
    }

    /// The button that a minimized window has in its header. A hidden one has a chip in the tray.
    pub(crate) fn restore(app: &mut App, name: &str) {
        press(app, name, WindowAction::Restore);
    }

    pub(crate) fn hide(app: &mut App, name: &str) {
        press(app, name, WindowAction::Hide);
    }

    pub(crate) fn put_away(app: &mut App, name: &str, away: Showing) {
        match away {
            Showing::InFull => panic!("{name} in full is not put away"),
            Showing::Minimized => minimize(app, name),
            Showing::Hidden => hide(app, name),
        }
        assert_eq!(showing(app, name), away);
    }

    pub(crate) fn press_the_chip_of(app: &mut App, name: &str) {
        let world = app.world_mut();
        let entity = world
            .query::<(Entity, &ChipButton)>()
            .iter(world)
            .find_map(|(entity, chip)| (chip.0.0 == name).then_some(entity))
            .unwrap_or_else(|| panic!("the tray has no chip for {name}"));
        activate(app, entity);
    }

    pub(super) fn press(app: &mut App, name: &str, action: WindowAction) {
        let window = window_named(app, name);
        let entity = button_on(app, window, action);
        activate(app, entity);
    }

    pub(super) fn button_on(app: &mut App, window: Entity, action: WindowAction) -> Entity {
        let world = app.world_mut();
        world
            .query::<(Entity, &WindowButton)>()
            .iter(world)
            .find_map(|(entity, button)| {
                (button.window == window && button.action == action).then_some(entity)
            })
            .unwrap_or_else(|| panic!("{window} has no button to {action:?}"))
    }

    fn activate(app: &mut App, entity: Entity) {
        app.world_mut().trigger(Activate { entity });
        app.update();
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::BTreeSet,
        fs,
        path::{Path, PathBuf},
    };

    use af_cards::testkit::test_pack;
    use af_home::{ids::BenchId, sim::HomeSim, testkit::home, time::dusk_of};
    use af_news::date::day_of;
    use bevy::{input::mouse::MouseScrollUnit, picking::hover::HoverMap, ui_widgets::ButtonPlugin};

    use super::{
        fixtures::{
            Showing, button_on, hide, minimize, press, press_the_chip_of, put_away, showing,
        },
        *,
    };
    use crate::{
        home::{
            HomeMode,
            alert_rows::{BarFit, NoticeRows},
            cards::{
                OpenTenderCard, add_cards,
                card_homes::{free_use_sim, staged_at},
            },
            covenant_scene::say_homes::staged_save,
            home_app_mounting,
            hud::add_hud,
            hud_alerts::HomeAlerts,
            hud_model::{Alert, AlertKind},
            layout::Place,
            library::{OpenLibrary, fixtures::mount_library, question_homes::at_the_trial},
            month_window::{OpenTheMonth, add_month_window},
            news::{
                self,
                fixtures::{WORLD_FIXTURE_IDS, staged_cache},
            },
            news_panel::{TestNewsCache, add_news},
            pick::HomeSelection,
            preview,
            text::HomeText,
            tree_wall::{TreeWallOpen, add_tree_wall},
            ui_toggle::add_ui_toggle as install_controls,
        },
        tests::tap,
        ui_feedback::{FrameModal, Skin},
        widgets::{
            add_widgets,
            ui_fixtures::{
                EDGE_TOLERANCE_PX, SCREEN, add_ui_layout, drag, header_of, load_theme_fonts,
                open_the_screen, point_at, press_at, rect_on_screen, release, resize_view,
                wheel_at, window_named,
            },
        },
    };

    /// The alerts bar has no title, so it is moved and hidden with the rest but not by itself.
    const UNTITLED_BAR: &str = "alerts";

    /// Mounts what stands on the windows, or nothing.
    type Controls = fn(&mut App);

    fn add_ui_toggle(app: &mut App) {
        crate::widgets::add_header_layout(app);
        install_controls(app);
    }

    /// Homes that open every window between them.
    const HOMES: [fn(Controls) -> App; 6] = [
        after_the_say,
        at_the_tender,
        with_the_leads,
        with_the_free_use,
        at_the_science_bench,
        with_the_month,
    ];

    fn after_the_say(controls: Controls) -> App {
        let mut app = at_the_say(controls);
        tap(&mut app, KeyCode::Enter);
        let bench = BenchId(0);
        *app.world_mut().resource_mut::<HomeSelection>() = HomeSelection {
            benches: vec![bench],
            place: Some(Place::BenchHall(bench)),
        };
        app.world_mut().resource_mut::<TreeWallOpen>().0 = true;
        app.world_mut().trigger(OpenLibrary { card: None });
        app.world_mut().resource_mut::<HomeAlerts>().0.push(Alert {
            kind: AlertKind::Prompt,
            text: "An alert".to_owned(),
            place: None,
            day: 16,
        });
        settle(&mut app);
        app
    }

    fn at_the_say(controls: Controls) -> App {
        home_on_screen(staged_save("say_people_win"), controls).0
    }

    fn at_the_tender(controls: Controls) -> App {
        let (mut app, _) = home_on_screen(staged_at(dusk_of(10) + 1), controls);
        app.world_mut().write_message(OpenTenderCard);
        settle(&mut app);
        app
    }

    fn with_the_leads(controls: Controls) -> App {
        home_on_screen(at_the_trial(test_pack()), controls).0
    }

    fn with_the_free_use(controls: Controls) -> App {
        home_on_screen(free_use_sim(), controls).0
    }

    fn with_the_month(controls: Controls) -> App {
        let (mut app, _) = home_on_screen(staged_at(dusk_of(10) + 1), |app| {
            add_month_window(app);
            controls(app);
        });
        app.world_mut().trigger(OpenTheMonth);
        settle(&mut app);
        app
    }

    /// Live Home with the Science Bench that F8 opens.
    fn at_the_science_bench(controls: Controls) -> App {
        let (mut app, _) = home_on_screen(staged_at(dusk_of(10) + 1), |app| {
            app.insert_resource(HomeMode::Live)
                .init_resource::<FrameModal>();
            preview::add(app);
            controls(app);
        });
        tap(&mut app, KeyCode::F8);
        settle(&mut app);
        app
    }

    /// Home over `sim` with every panel mounted, laid out on a screen with a pointer.
    fn home_on_screen(sim: HomeSim, controls: impl FnOnce(&mut App)) -> (App, Entity) {
        let mut app = home_app_mounting(sim, |app| {
            app.insert_resource(HomeText::builtin().expect("the home text"));
            stage_the_news(app);
            add_ui_layout(app);
            app.add_plugins(ButtonPlugin);
            crate::widgets::add_widget_behaviour(app);
            add_hud(app);
            add_cards(app);
            mount_library(app);
            add_tree_wall(app);
            add_news(app, &crate::args::parse(&[]).unwrap());
            controls(app);
        });
        let screen = open_the_screen(&mut app);
        load_theme_fonts(&mut app);
        settle(&mut app);
        (app, screen)
    }

    fn stage_the_news(app: &App) {
        let config = af_news::builtin_config().expect("the news feeds");
        let cache = staged_cache(&WORLD_FIXTURE_IDS, day_of(news::now_s()), &config);
        let path = &app.world().resource::<TestNewsCache>().0;
        af_news::cache::write(path, &cache).expect("the staged news");
    }

    /// A new panel is filled, laid out and placed over a few frames.
    fn settle(app: &mut App) {
        for _ in 0..4 {
            app.update();
        }
    }

    fn windows(app: &mut App) -> BTreeMap<&'static str, Entity> {
        let world = app.world_mut();
        world
            .query::<(Entity, &Draggable)>()
            .iter(world)
            .map(|(entity, window)| (window.0, entity))
            .collect()
    }

    /// The windows with a title, shown or not.
    fn titled_windows(app: &mut App) -> BTreeMap<&'static str, Entity> {
        let mut windows = windows(app);
        windows.remove(UNTITLED_BAR);
        windows
    }

    fn offered_on(app: &mut App, window: Entity) -> Vec<WindowAction> {
        let world = app.world_mut();
        world
            .query::<(&WindowButton, &Node)>()
            .iter(world)
            .filter(|(button, node)| button.window == window && node.display != Display::None)
            .map(|(button, _)| button.action)
            .collect()
    }

    /// The names Home's own code gives its windows.
    fn window_names_in_the_source() -> BTreeSet<String> {
        let home = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/home");
        rust_files_under(&home)
            .into_iter()
            .flat_map(|file| {
                let source = fs::read_to_string(file).unwrap();
                let code = source.split("#[cfg(test)]\nmod tests {").next().unwrap();
                code.split("Draggable(\"")
                    .skip(1)
                    .map(|rest| rest.split('"').next().unwrap().to_owned())
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    fn rust_files_under(folder: &Path) -> Vec<PathBuf> {
        let mut files = Vec::new();
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                files.extend(rust_files_under(&path));
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                files.push(path);
            }
        }
        files
    }

    #[test]
    fn every_window_has_minimize_and_hide_but_the_alerts_bar() {
        let mut found = BTreeSet::new();
        for open in HOMES {
            let mut app = open(add_ui_toggle);
            for (name, window) in windows(&mut app) {
                let offered = offered_on(&mut app, window);
                if name == UNTITLED_BAR {
                    assert!(offered.is_empty(), "{offered:?} on {name}");
                } else {
                    assert_eq!(offered.len(), 2, "{offered:?} on {name}");
                    assert!(offered.contains(&WindowAction::Minimize), "{name}");
                    assert!(offered.contains(&WindowAction::Hide), "{name}");
                }
                found.insert(name.to_owned());
            }
        }
        assert_eq!(
            found,
            window_names_in_the_source(),
            "HOMES must open every window the code names"
        );
    }

    #[test]
    fn no_modal_has_a_window_button() {
        let mut app = at_the_say(add_ui_toggle);
        let world = app.world_mut();
        let modals: Vec<Entity> = world
            .query::<(Entity, &GlobalZIndex)>()
            .iter(world)
            .filter(|(_, layer)| layer.0 == MODAL_LAYER)
            .map(|(modal, _)| modal)
            .collect();
        assert!(!modals.is_empty(), "the Say card is open");
        for modal in modals {
            let offered = offered_on(&mut app, modal);
            assert!(offered.is_empty(), "{offered:?} on {modal}");
        }
    }

    /// `root` and everything under it but the window buttons, depth first in child order.
    fn family(world: &World, root: Entity) -> Vec<Entity> {
        let mut found = vec![root];
        for &child in world.get::<Children>(root).into_iter().flatten() {
            if world.get::<WindowButtons>(child).is_none() {
                found.extend(family(world, child));
            }
        }
        found
    }

    fn rects_by_window(app: &mut App) -> BTreeMap<&'static str, Vec<Rect>> {
        windows(app)
            .into_iter()
            .map(|(name, window)| {
                let parts = family(app.world(), window);
                let rects = parts.iter().map(|&part| rect_on_screen(app, part));
                (name, rects.collect())
            })
            .collect()
    }

    #[test]
    fn the_buttons_move_and_resize_nothing_in_an_open_window() {
        for open in HOMES {
            let raw = rects_by_window(&mut open(|_| {}));
            let without_buttons = rects_by_window(&mut open(crate::widgets::add_header_layout));
            assert_ne!(raw["board"], without_buttons["board"]);
            for name in ["aether", "docket"] {
                assert_eq!(
                    raw[name], without_buttons[name],
                    "{name} uses external controls"
                );
            }
            let with_buttons = rects_by_window(&mut open(add_ui_toggle));
            assert_eq!(with_buttons, without_buttons);
        }
    }

    #[test]
    fn every_button_is_on_the_screen() {
        let screen = Rect::from_corners(Vec2::ZERO, SCREEN.as_vec2());
        for open in HOMES {
            let mut app = open(add_ui_toggle);
            for (name, window) in titled_windows(&mut app) {
                for action in [WindowAction::Minimize, WindowAction::Hide] {
                    let button = button_on(&mut app, window, action);
                    let face = rect_on_screen(&app, button);
                    assert_eq!(
                        face.size(),
                        Vec2::splat(ACTION_HEIGHT_PX),
                        "{action:?} on {name}"
                    );
                    assert!(
                        screen.contains(face.min) && screen.contains(face.max),
                        "{action:?} on {name} at {face:?}"
                    );
                }
            }
        }
    }

    fn check_strip(app: &mut App, window: Entity, action: WindowAction) {
        let header = header_of(app, window);
        let first = button_on(app, window, action);
        let hide = button_on(app, window, WindowAction::Hide);
        let start = rect_on_screen(app, first);
        let end = rect_on_screen(app, hide);
        for button in [start, end] {
            assert_eq!(button.size(), Vec2::splat(ACTION_HEIGHT_PX));
        }
        assert_eq!(end.min.x - start.max.x, ACTION_GAP_PX);
        assert_eq!(end.min.y, start.min.y);
        let strip = start.union(end);
        for part in family(app.world(), header) {
            if app.world().get::<Text>(part).is_some() {
                let text = rect_on_screen(app, part);
                let clear = (strip.min.x - text.max.x).max(text.min.x - strip.max.x);
                assert!(
                    clear + EDGE_TOLERANCE_PX >= ACTION_GAP_PX,
                    "{text:?} beside {strip:?}"
                );
            }
        }
    }

    #[test]
    fn header_controls_keep_their_hit_areas_clear_of_each_title() {
        for open in HOMES {
            let mut app = open(add_ui_toggle);
            let world = app.world_mut();
            let screen = world
                .query_filtered::<Entity, With<bevy::window::PrimaryWindow>>()
                .single(world)
                .unwrap();
            for size in [SCREEN, UVec2::new(720, 400)] {
                resize_view(&mut app, screen, size, 1.);
                settle(&mut app);
                for window in titled_windows(&mut app).into_values() {
                    check_strip(&mut app, window, WindowAction::Minimize);
                    let viewport = Rect::from_corners(Vec2::ZERO, size.as_vec2());
                    for action in [WindowAction::Minimize, WindowAction::Hide] {
                        let button = button_on(&mut app, window, action);
                        let rect = rect_on_screen(&app, button);
                        assert!(
                            viewport.contains(rect.min) && viewport.contains(rect.max),
                            "{window:?} {rect:?} on {size:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn dragging_to_each_edge_keeps_the_whole_title_and_controls() {
        for size in [SCREEN, UVec2::new(720, 400)] {
            let (mut app, screen) = home_on_screen(free_use_sim(), add_ui_toggle);
            resize_view(&mut app, screen, size, 1.);
            settle(&mut app);
            let panel = window_named(&mut app, "free_use");
            let title = header_of(&mut app, panel);
            let view = Rect::from_corners(Vec2::ZERO, size.as_vec2());
            for edge in [Vec2::NEG_X, Vec2::X, Vec2::NEG_Y, Vec2::Y] {
                let from = centre_of(&app, title);
                drag(&mut app, screen, from, edge * size.as_vec2());
                settle(&mut app);
                let frame = rect_on_screen(&app, panel);
                let text = rect_on_screen(&app, title);
                let header = Rect::new(
                    frame.min.x,
                    frame.min.y,
                    frame.max.x,
                    text.max.y + ACTION_HEIGHT_PX - crate::ui_theme::DIALOG_TITLE_LINE_PX,
                );
                assert!(
                    view.contains(header.min) && view.contains(header.max),
                    "{header:?}"
                );
                let edges = app.world().resource::<crate::widgets::HudEdges>();
                let clock = edges.clock.unwrap();
                assert!(frame.intersect(clock).is_empty());
                let top = if crate::widgets::overlaps_columns(header, clock) {
                    clock.max.y.ceil()
                } else {
                    0.
                };
                let distance = (view.max - Vec2::Y * edges.bottom - header.max)
                    .dot(edge.max(Vec2::ZERO))
                    + (header.min - Vec2::Y * top).dot((-edge).max(Vec2::ZERO));
                assert!(distance.abs() <= EDGE_TOLERANCE_PX, "{edge:?} {header:?}");
                check_strip(&mut app, panel, WindowAction::Minimize);
                for action in [WindowAction::Minimize, WindowAction::Hide] {
                    let hit = button_on(&mut app, panel, action);
                    let rect = rect_on_screen(&app, hit);
                    assert!(
                        view.contains(rect.min) && view.contains(rect.max),
                        "{rect:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn board_walk_clicks_the_dragged_purse_and_its_tray_button() {
        use af_home::testkit::{Staged, staged};
        let (mut app, screen) = home_on_screen(staged(Staged::ShelfDayEight), add_ui_toggle);
        let purse = window_named(&mut app, "aether");
        drag(&mut app, screen, Vec2::new(80., 35.), Vec2::new(200., 100.));
        for (action, x) in [
            (WindowAction::Minimize, 469.),
            (WindowAction::Restore, 469.),
            (WindowAction::Hide, 525.),
        ] {
            let button = button_on(&mut app, purse, action);
            let point = Vec2::new(x, 139.);
            assert!(rect_on_screen(&app, button).contains(point));
            click(&mut app, screen, point);
            settle(&mut app);
        }
        let tray = the_tray(&mut app);
        let chip = app.world().get::<Children>(tray).unwrap()[0];
        assert!(rect_on_screen(&app, chip).contains(Vec2::new(255., 682.)));
    }

    fn fill_tray(app: &mut App, count: usize) {
        use bevy::ecs::system::RunSystemOnce;
        app.world_mut()
            .run_system_once(move |mut commands: Commands, theme: Res<UiTheme>| {
                let chips = (0..count)
                    .map(|_| Chip {
                        window: Draggable("aether"),
                        title: "Aether purse".to_owned(),
                        time_waits_on_it: false,
                    })
                    .collect();
                spawn_tray(&mut commands, &theme, chips);
            })
            .unwrap();
    }

    #[test]
    fn tray_buttons_wrap_with_the_same_space_on_both_axes() {
        let (mut app, screen) = home_on_screen(home(), add_tray_layout);
        fill_tray(&mut app, 10);
        for size in [SCREEN, UVec2::new(720, 400)] {
            resize_view(&mut app, screen, size, 1.);
            settle(&mut app);
            let tray = the_tray(&mut app);
            let buttons = app.world().get::<Children>(tray).unwrap();
            let mut wrapped = false;
            for pair in buttons.windows(2) {
                let a = rect_on_screen(&app, pair[0]);
                let b = rect_on_screen(&app, pair[1]);
                assert_eq!(a.height(), ACTION_HEIGHT_PX);
                assert_eq!(b.height(), ACTION_HEIGHT_PX);
                assert!(a.max.x <= size.x as f32 - PANEL_MARGIN_PX);
                if a.min.y == b.min.y {
                    assert_eq!(b.min.x - a.max.x, ACTION_GAP_PX);
                } else {
                    assert_eq!(a.min.y - b.max.y, ACTION_GAP_PX);
                    wrapped = true;
                }
            }
            assert!(wrapped);
        }
    }

    fn alert_hud() -> (App, Entity, Entity, Entity) {
        use crate::home::{hud::ProvedLineButton, library::question_homes::after_the_proof};
        // Keep the real controls and tray layout, supplying the chip list ourselves.
        let mut app = home_app_mounting(after_the_proof(test_pack()), |app| {
            add_ui_layout(app);
            add_widgets(app);
            add_hud(app);
            add_fixture_controls(app);
        });
        let screen = open_the_screen(&mut app);
        load_theme_fonts(&mut app);
        settle(&mut app);
        let readout = app
            .world_mut()
            .spawn((
                gt_hud::FrameRateReadout,
                Node {
                    position_type: PositionType::Absolute,
                    top: px(8),
                    right: px(8),
                    width: px(108),
                    height: px(13),
                    ..default()
                },
            ))
            .id();
        let world = app.world_mut();
        let link = world
            .query_filtered::<Entity, With<ProvedLineButton>>()
            .single(world)
            .unwrap();
        world.insert_resource(HomeAlerts::default());
        for words in &crate::home::hud::GATE_ALERTS[..4] {
            world.resource_mut::<HomeAlerts>().0.push(Alert {
                kind: AlertKind::Prompt,
                text: (*words).to_owned(),
                day: 16,
                place: None,
            });
        }
        (app, screen, link, readout)
    }

    fn single_part<C: Component>(app: &mut App) -> Entity {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<C>>()
            .single(world)
            .unwrap()
    }

    fn check_notification(app: &mut App, size: UVec2, panel: Entity, expected: &str) {
        let line = single_part::<crate::home::hud_alerts::Notification>(app);
        let text = app.world().get::<Children>(line).unwrap()[0];
        let label = rect_on_screen(app, text);
        let chip = rect_on_screen(app, line);
        let view = Rect::from_corners(Vec2::ZERO, size.as_vec2());
        assert_eq!(app.world().get::<Text>(text).unwrap().0, expected);
        assert!(is_seen(app, text) && !label.is_empty());
        assert!(view.contains(chip.min) && view.contains(chip.max));
        assert!(chip.contains(label.min) && chip.contains(label.max));
        assert!(rect_on_screen(app, panel).max.y + ACTION_GAP_PX <= chip.min.y);
    }

    #[test]
    fn locationless_alerts_remain_readable_over_library_and_tree_wall() {
        for name in ["library", "tree_wall"] {
            let (mut app, screen) = home_on_screen(staged_save("say_people_win"), add_ui_toggle);
            tap(&mut app, KeyCode::Enter);
            if name == "library" {
                app.world_mut().trigger(OpenLibrary { card: None });
            } else {
                app.world_mut().resource_mut::<TreeWallOpen>().0 = true;
            }
            settle(&mut app);
            let panel = window_named(&mut app, name);
            for size in [SCREEN, UVec2::new(720, 400)] {
                resize_view(&mut app, screen, size, 1.);
                app.insert_resource(HomeAlerts::default());
                settle(&mut app);
                for words in ["First", "Newest"] {
                    app.world_mut().resource_mut::<HomeAlerts>().0.push(Alert {
                        kind: AlertKind::Prompt,
                        text: words.to_owned(),
                        day: 16,
                        place: None,
                    });
                }
                settle(&mut app);
                check_notification(&mut app, size, panel, "Newest  +1 more");
                tap(&mut app, KeyCode::Tab);
                tap(&mut app, KeyCode::Tab);
                check_notification(&mut app, size, panel, "First  +1 more");
            }
        }
    }

    fn check_clock(app: &mut App, panel: Entity) {
        let clock = single_part::<crate::home::hud::ClockPanel>(app);
        let date = rect_on_screen(app, clock);
        assert!(!date.is_empty());
        for part in [
            panel,
            button_on(app, panel, WindowAction::Minimize),
            button_on(app, panel, WindowAction::Hide),
        ] {
            let face = rect_on_screen(app, part);
            assert!(
                !face.is_empty() && date.intersect(face).is_empty(),
                "{date:?} {face:?}"
            );
        }
    }

    #[test]
    fn clock_clears_default_and_moved_windows_and_controls() {
        for size in [SCREEN, UVec2::new(720, 400)] {
            let (mut app, screen) = home_on_screen(staged_at(dusk_of(10) + 1), add_ui_toggle);
            app.world_mut().write_message(OpenTenderCard);
            resize_view(&mut app, screen, size, 1.);
            settle(&mut app);
            let clock = single_part::<crate::home::hud::ClockPanel>(&mut app);
            assert_eq!(
                rect_on_screen(&app, clock).min.y,
                if size == SCREEN { 16. } else { 2. }
            );
            for name in ["aether", "board", "docket", "tender"] {
                let panel = window_named(&mut app, name);
                check_clock(&mut app, panel);
                let corner = Vec2::new(size.x as f32 / 2., 0.);
                app.world_mut()
                    .resource_mut::<WindowPlaces>()
                    .pin(Draggable(name), corner);
                settle(&mut app);
                check_clock(&mut app, panel);
            }
        }
    }

    fn add_fixture_controls(app: &mut App) {
        add_tray_layout(app);
        app.init_resource::<PutAwayWindows>().add_systems(
            PostUpdate,
            (give_new_windows_their_buttons, offer_minimize_or_restore)
                .chain()
                .before(UiSystems::Propagate),
        );
        app.add_systems(
            PostUpdate,
            fit_full_strips
                .after(crate::widgets::fit_full_headers)
                .before(UiSystems::Layout),
        );
    }

    fn add_live_tray(app: &mut App) {
        crate::widgets::add_header_layout(app);
        add_fixture_controls(app);
        app.insert_resource(crate::home::HomeMode::Live)
            .add_systems(OnEnter(AppState::Home), crate::home::spawn_hint);
    }

    #[test]
    fn news_walk_targets_follow_the_live_hint() {
        use crate::home::news_panel::{
            NewsButton, NewsClose, NewsOpen, NewsPanel, NewsSwitchButton,
        };
        let (mut app, _) = home_on_screen(home(), add_live_tray);
        let panel = single_part::<NewsPanel>(&mut app);
        let column = app.world().get::<Children>(panel).unwrap()[1];
        for (entity, point) in [
            (single_part::<NewsButton>(&mut app), Vec2::new(501., 75.)),
            (
                single_part::<NewsSwitchButton>(&mut app),
                Vec2::new(739., 75.),
            ),
            (single_part::<NewsClose>(&mut app), Vec2::new(934., 425.)),
            (column, Vec2::new(640., 552.)),
        ] {
            let rect = rect_on_screen(&app, entity);
            assert!(rect.contains(point), "{point:?} outside {rect:?}");
        }
        app.world_mut().get_mut::<ScrollPosition>(column).unwrap().y = 160.;
        settle(&mut app);
        let world = app.world_mut();
        let open = world
            .query::<(Entity, &NewsOpen)>()
            .iter(world)
            .find_map(|(entity, link)| {
                (link.0 == "https://phys.org/news/2026-12-fixture-18.html").then_some(entity)
            })
            .unwrap();
        let target = rect_on_screen(&app, open);
        assert!(target.contains(Vec2::new(918., 568.)), "{target:?}");
    }

    fn assert_unclipped(app: &App, entity: Entity, bounds: Rect) {
        let clip = app.world().get::<bevy::ui::CalculatedClip>(entity).unwrap();
        assert!(
            clip.contains_point(bounds.min) && clip.contains_point(bounds.max),
            "{bounds:?} outside {clip:?}"
        );
    }

    fn show_notification(app: &mut App) {
        app.world_mut().resource_mut::<HomeAlerts>().0.push(Alert {
            kind: AlertKind::Prompt,
            text: "Newest".into(),
            day: 16,
            place: None,
        });
        settle(app);
    }

    fn check_wall_contents(app: &mut App, panel: Entity) {
        let frame = rect_on_screen(app, panel);
        let roots = app.world().get::<Children>(panel).unwrap();
        let (header, scroll) = (roots[0], roots[1]);
        let viewport = rect_on_screen(app, scroll);
        let visible = viewport.intersect(frame);
        assert_eq!(visible, viewport);
        assert_unclipped(app, scroll, viewport);
        assert!(visible.height() >= 160., "{visible:?}");
        let parts = app.world().get::<Children>(header).unwrap();
        let targets = app.world().get::<Children>(parts[3]).unwrap();
        let mut items = vec![parts[0], parts[1], parts[2], targets[0], targets[1]];
        items.push(button_on(app, panel, WindowAction::Minimize));
        items.push(button_on(app, panel, WindowAction::Hide));
        let mut occupied = vec![viewport];
        for entity in items {
            let rect = rect_on_screen(app, entity);
            assert!(
                !rect.is_empty() && frame.contains(rect.min) && frame.contains(rect.max),
                "{rect:?} outside {frame:?}"
            );
            for other in &occupied {
                assert!(
                    rect.intersect(*other).is_empty(),
                    "{rect:?} overlaps {other:?}"
                );
            }
            occupied.push(rect);
        }
        let fields = *app.world().get::<Children>(scroll).unwrap().last().unwrap();
        let last = *app.world().get::<Children>(fields).unwrap().last().unwrap();
        let node = app.world().get::<ComputedNode>(scroll).unwrap();
        let end = node.content_size().y - node.size().y;
        assert!(end > 0.);
        app.world_mut().get_mut::<ScrollPosition>(scroll).unwrap().y = end;
        settle(app);
        let final_row = rect_on_screen(app, last);
        assert_unclipped(app, last, final_row);
        assert!(
            !final_row.is_empty()
                && visible.contains(final_row.min)
                && visible.contains(final_row.max),
            "{final_row:?} outside {visible:?}"
        );
    }

    #[test]
    fn compact_wall_keeps_the_last_row_reachable_above_live_bottom_rows() {
        use crate::home::{
            LiveHint,
            news_panel::{NewsButton, NewsPanel, NewsSwitchButton},
        };
        for count in [0, 1, 5] {
            let (mut app, screen) = home_on_screen(staged_save("say_people_win"), add_live_tray);
            tap(&mut app, KeyCode::Enter);
            let digest = single_part::<NewsPanel>(&mut app);
            app.world_mut().entity_mut(digest).despawn();
            if count > 0 {
                fill_tray(&mut app, count);
            }
            for size in [SCREEN, UVec2::new(720, 400)] {
                resize_view(&mut app, screen, size, 1.);
                app.insert_resource(HomeAlerts::default());
                app.world_mut().resource_mut::<TreeWallOpen>().0 = true;
                settle(&mut app);
                let panel = window_named(&mut app, "tree_wall");
                let controls = [
                    single_part::<NewsButton>(&mut app),
                    single_part::<NewsSwitchButton>(&mut app),
                ];
                for button in controls {
                    assert_eq!(
                        app.world().get::<Visibility>(button),
                        Some(&Visibility::Hidden)
                    );
                    assert!(!is_seen(&app, button) && rect_on_screen(&app, button).is_empty());
                }
                let hint = single_part::<LiveHint>(&mut app);
                let line = rect_on_screen(&app, hint);
                assert!(
                    !line.is_empty()
                        && rect_on_screen(&app, panel).max.y + ACTION_GAP_PX <= line.min.y
                );
                if count > 0 {
                    let tray = the_tray(&mut app);
                    let chips = rect_on_screen(&app, tray);
                    assert_eq!(
                        chips.height(),
                        if count == 1 {
                            ACTION_HEIGHT_PX
                        } else {
                            2. * ACTION_HEIGHT_PX + ACTION_GAP_PX
                        }
                    );
                    assert_eq!(chips.min.y - line.max.y, ACTION_GAP_PX);
                }
                if size != SCREEN {
                    check_wall_contents(&mut app, panel);
                }
                show_notification(&mut app);
                check_notification(&mut app, size, panel, "Newest");
                if size != SCREEN {
                    check_wall_contents(&mut app, panel);
                }
                app.world_mut().resource_mut::<TreeWallOpen>().0 = false;
                settle(&mut app);
                for button in controls {
                    assert!(is_seen(&app, button) && !rect_on_screen(&app, button).is_empty());
                }
            }
        }
    }

    fn check_footer<C: Component>(app: &mut App, screen: Entity) {
        fill_tray(app, 5);
        let hint = single_part::<crate::home::LiveHint>(app);
        for size in [SCREEN, UVec2::new(720, 400)] {
            app.insert_resource(HomeAlerts::default());
            resize_view(app, screen, size, 1.);
            settle(app);
            let panel = single_part::<C>(app);
            let tray = the_tray(app);
            let chips = rect_on_screen(app, tray);
            assert_eq!(chips.height(), ACTION_HEIGHT_PX * 2. + ACTION_GAP_PX);
            let footer = app
                .world()
                .get::<Children>(panel)
                .unwrap()
                .iter()
                .rev()
                .find(|&part| app.world().get::<WindowButtons>(part).is_none())
                .unwrap();
            let frame = rect_on_screen(app, panel);
            let actions = rect_on_screen(app, footer);
            assert!(actions.height() >= ACTION_HEIGHT_PX);
            assert!(frame.contains(actions.min) && frame.contains(actions.max));
            assert!(frame.min.y >= 0. && frame.max.y + ACTION_GAP_PX <= chips.min.y);
            let line = rect_on_screen(app, hint);
            assert!(!line.is_empty() && frame.max.y + ACTION_GAP_PX <= line.min.y);
            show_notification(app);
            check_notification(app, size, panel, "Newest");
            let frame = rect_on_screen(app, panel);
            let actions = rect_on_screen(app, footer);
            assert!(actions.height() >= ACTION_HEIGHT_PX);
            assert!(frame.contains(actions.min) && frame.contains(actions.max));
        }
        let panel = single_part::<C>(app);
        if let Some(window) = app.world().get::<Draggable>(panel).copied() {
            for size in [UVec2::new(720, 400), SCREEN] {
                resize_view(app, screen, size, 1.);
                settle(app);
                app.world_mut()
                    .resource_mut::<WindowPlaces>()
                    .pin(window, size.as_vec2());
                settle(app);
                let tray = the_tray(app);
                let frame = rect_on_screen(app, panel);
                assert!(frame.max.y + ACTION_GAP_PX <= rect_on_screen(app, tray).min.y);
            }
        }
    }

    #[test]
    fn wrapped_tray_leaves_bench_tender_and_month_actions_reachable() {
        use crate::home::cards::{BenchPanelCard, CloseDialog, TenderCard, card_homes::close_sim};
        let (mut app, screen) = home_on_screen(staged_save("say_people_win"), add_live_tray);
        tap(&mut app, KeyCode::Enter);
        check_footer::<BenchPanelCard>(&mut app, screen);
        let (mut app, screen) = home_on_screen(staged_at(dusk_of(10) + 1), add_live_tray);
        app.world_mut().write_message(OpenTenderCard);
        check_footer::<TenderCard>(&mut app, screen);
        let (mut app, screen) = home_on_screen(close_sim(), add_live_tray);
        check_footer::<CloseDialog>(&mut app, screen);
    }

    #[test]
    fn alerts_replace_the_live_hint_above_the_tray() {
        use crate::home::{HomeMode, LiveHint, spawn_hint};
        use bevy::ecs::system::RunSystemOnce;
        let (mut app, screen, _, _) = alert_hud();
        let alerts = app.world_mut().remove_resource::<HomeAlerts>().unwrap();
        app.insert_resource(HomeAlerts::default());
        app.insert_resource(HomeMode::Live);
        app.world_mut().run_system_once(spawn_hint).unwrap();
        fill_tray(&mut app, 5);
        let hint = single_part::<LiveHint>(&mut app);
        for size in [SCREEN, UVec2::new(720, 400)] {
            resize_view(&mut app, screen, size, 1.);
            settle(&mut app);
            let tray = the_tray(&mut app);
            let line = rect_on_screen(&app, hint);
            assert!(!line.is_empty());
            assert_eq!(rect_on_screen(&app, tray).min.y - line.max.y, ACTION_GAP_PX);
        }
        app.insert_resource(alerts);
        settle(&mut app);
        assert!(rect_on_screen(&app, hint).is_empty());
        let line = single_part::<crate::home::hud_alerts::Notification>(&mut app);
        assert!(!rect_on_screen(&app, line).is_empty());
    }

    #[test]
    fn refusal_stands_between_alerts_and_the_notification_above_a_wrapped_tray() {
        let (mut app, screen, _, _) = alert_hud();
        fill_tray(&mut app, 5);
        let notice = single_part::<crate::home::hud::HomeNotice>(&mut app);
        app.world_mut().get_mut::<Text>(notice).unwrap().0 = "Refused".into();
        app.world_mut()
            .entity_mut(notice)
            .insert(Visibility::Inherited);
        for size in [SCREEN, UVec2::new(720, 400)] {
            resize_view(&mut app, screen, size, 1.);
            settle(&mut app);
            let rows = [
                window_named(&mut app, UNTITLED_BAR),
                notice,
                single_part::<crate::home::hud_alerts::Notification>(&mut app),
                the_tray(&mut app),
            ];
            for pair in rows.windows(2) {
                let above = rect_on_screen(&app, pair[0]);
                let below = rect_on_screen(&app, pair[1]);
                assert!(
                    above.max.y + ACTION_GAP_PX <= below.min.y,
                    "{above:?} {below:?}"
                );
            }
        }
    }

    fn check_alert_neighbours(
        app: &mut App,
        size: UVec2,
        link: Entity,
        readout: Entity,
        count: usize,
    ) {
        let bar = window_named(app, UNTITLED_BAR);
        let frame = rect_on_screen(app, bar);
        let screen = Rect::from_corners(Vec2::ZERO, size.as_vec2());
        assert!(screen.contains(frame.min) && screen.contains(frame.max));
        assert!(frame.height() >= ACTION_HEIGHT_PX + 2. * ACTION_GAP_PX);
        let line = single_part::<crate::home::hud_alerts::Notification>(app);
        let clock = single_part::<crate::home::hud::ClockPanel>(app);
        assert!(
            rect_on_screen(app, clock)
                .intersect(rect_on_screen(app, link))
                .is_empty()
        );
        let mut obstacles = vec![link, readout, line, clock];
        for window in titled_windows(app).into_values() {
            obstacles.push(window);
            check_strip(app, window, WindowAction::Minimize);
            for action in [WindowAction::Minimize, WindowAction::Hide] {
                obstacles.push(button_on(app, window, action));
            }
        }
        if count > 0 {
            let tray = the_tray(app);
            let row = rect_on_screen(app, tray);
            assert_eq!(row.height() > ACTION_HEIGHT_PX, count > 1);
            let notification = rect_on_screen(app, line);
            assert_eq!(row.min.y - notification.max.y, ACTION_GAP_PX);
            assert_eq!(notification.min.y - frame.max.y, ACTION_GAP_PX);
            obstacles.push(tray);
        }
        for obstacle in obstacles {
            let other = rect_on_screen(app, obstacle);
            assert!(
                frame.intersect(other).is_empty(),
                "{frame:?} covers {other:?}"
            );
        }
    }

    fn check_alert_scroll(app: &mut App, screen: Entity) {
        let bar = window_named(app, UNTITLED_BAR);
        let frame = rect_on_screen(app, bar);
        let rows = single_part::<NoticeRows>(app);
        let buttons = app.world().get::<Children>(rows).unwrap();
        assert_eq!(buttons.len(), 4);
        let first = rect_on_screen(app, buttons[0]);
        let last = buttons[3];
        assert!(
            frame.contains(first.min) && frame.contains(first.max),
            "{first:?} leaves {frame:?}, {:?}",
            app.world().get::<BarFit>(bar)
        );
        assert!(first.min.y - frame.min.y >= ACTION_GAP_PX);
        assert!(rect_on_screen(app, last).min.y > first.max.y);
        for &hit in buttons {
            let rect = rect_on_screen(app, hit);
            assert_eq!(rect.height(), ACTION_HEIGHT_PX);
            assert!(rect.min.x - frame.min.x >= ACTION_GAP_PX);
            assert!(frame.max.x - rect.max.x >= ACTION_GAP_PX);
        }
        let wheel = |app: &mut App, lines| {
            wheel_at(app, screen, frame.center(), MouseScrollUnit::Line, lines);
            settle(app);
        };
        wheel(app, -10.);
        let end = rect_on_screen(app, last);
        assert!(
            frame.contains(end.min) && frame.contains(end.max),
            "{frame:?} {end:?}"
        );
        assert!(frame.max.y - end.max.y >= ACTION_GAP_PX);
        wheel(app, 10.);
    }

    #[test]
    fn four_alerts_fit_between_the_hud_and_every_tray_row() {
        let (mut app, screen, link, readout) = alert_hud();
        for count in [0, 1, 5] {
            if count > 0 {
                fill_tray(&mut app, count);
            }
            for size in [SCREEN, UVec2::new(720, 400)] {
                resize_view(&mut app, screen, size, 1.);
                settle(&mut app);
                check_alert_neighbours(&mut app, size, link, readout, count);
                check_alert_scroll(&mut app, screen);
            }
            if count > 0 {
                let tray = the_tray(&mut app);
                app.world_mut().despawn(tray);
            }
        }
    }

    fn assert_close(now: Vec2, before: Vec2, what: &str) {
        assert!(
            (now - before).abs().max_element() <= EDGE_TOLERANCE_PX,
            "{what}: {now} was {before}"
        );
    }

    /// Scrolls each scrolling part of the window and returns those parts.
    fn scroll_the_body(app: &mut App, window: Entity, to: Vec2) -> Vec<Entity> {
        let scrolling: Vec<Entity> = family(app.world(), window)
            .into_iter()
            .filter(|&part| {
                // A scrollbar's thumb has no `Node`.
                let node = app.world().get::<Node>(part);
                node.is_some_and(|node| node.overflow.y == OverflowAxis::Scroll)
            })
            .collect();
        for &part in &scrolling {
            app.world_mut().entity_mut(part).insert(ScrollPosition(to));
        }
        scrolling
    }

    #[test]
    fn minimize_leaves_only_the_header_and_restore_brings_back_the_size_and_scroll() {
        let read_to = Vec2::new(0.0, 12.0);
        for open in HOMES {
            let mut app = open(add_ui_toggle);
            for (name, window) in titled_windows(&mut app) {
                let scrolled = scroll_the_body(&mut app, window, read_to);
                settle(&mut app);
                let header = header_of(&mut app, window);
                let window_before = rect_on_screen(&app, window);
                let header_before = rect_on_screen(&app, header);

                press(&mut app, name, WindowAction::Minimize);
                settle(&mut app);
                let offered = offered_on(&mut app, window);
                check_strip(&mut app, window, WindowAction::Restore);
                assert!(offered.contains(&WindowAction::Restore), "{name}");
                assert!(!offered.contains(&WindowAction::Minimize), "{name}");
                assert_close(rect_on_screen(&app, header).min, header_before.min, name);
                let minimized = rect_on_screen(&app, window);
                assert_close(
                    Vec2::new(minimized.width(), 0.0),
                    Vec2::new(window_before.width(), 0.0),
                    name,
                );
                assert!(minimized.height() < window_before.height(), "{name}");
                for &part in app.world().get::<Children>(window).unwrap() {
                    let in_the_header =
                        part == header || app.world().get::<WindowButtons>(part).is_some();
                    let size = rect_on_screen(&app, part).size();
                    assert_eq!(size != Vec2::ZERO, in_the_header, "{part} of {name}");
                }

                press(&mut app, name, WindowAction::Restore);
                settle(&mut app);
                let restored = rect_on_screen(&app, window);
                assert_close(restored.min, window_before.min, name);
                assert_close(restored.size(), window_before.size(), name);
                for part in scrolled {
                    let scroll = app.world().get::<ScrollPosition>(part).unwrap();
                    assert_eq!(scroll.0, read_to, "{part} of {name}");
                }
            }
        }
    }

    /// The titles in the tray, or `None` without a tray.
    fn tray_titles(app: &mut App) -> Option<Vec<String>> {
        let world = app.world_mut();
        let mut trays = world.query::<&Tray>();
        let tray = trays.iter(world).next()?;
        Some(tray.0.iter().map(|chip| chip.title.clone()).collect())
    }

    fn the_tray(app: &mut App) -> Entity {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<Tray>>()
            .single(world)
            .expect("one tray")
    }

    fn is_seen(app: &App, node: Entity) -> bool {
        app.world().get::<InheritedVisibility>(node).unwrap().get()
    }

    fn centre_of(app: &App, node: Entity) -> Vec2 {
        rect_on_screen(app, node).center()
    }

    #[test]
    fn hide_moves_the_title_to_the_tray_and_the_chip_brings_the_window_back_in_its_place() {
        let (mut app, screen) = home_on_screen(home(), add_ui_toggle);
        let aether = window_named(&mut app, "aether");
        let header = header_of(&mut app, aether);
        let on_the_header = centre_of(&app, header);
        drag(&mut app, screen, on_the_header, Vec2::new(200.0, 100.0));
        let place = rect_on_screen(&app, aether);
        assert_eq!(tray_titles(&mut app), None);

        hide(&mut app, "aether");
        hide(&mut app, "board");
        assert!(!is_seen(&app, aether));
        let text = HomeText::builtin().unwrap();
        let titles = ["purse.aether", "board.title"].map(|key| text.line(key).to_owned());
        assert_eq!(tray_titles(&mut app), Some(titles.to_vec()));

        press_the_chip_of(&mut app, "aether");
        assert!(is_seen(&app, aether));
        assert_eq!(rect_on_screen(&app, aether), place);
        assert_eq!(tray_titles(&mut app), Some(vec![titles[1].clone()]));

        press_the_chip_of(&mut app, "board");
        assert_eq!(tray_titles(&mut app), None);
    }

    #[test]
    fn a_window_with_nothing_to_show_gets_no_chip() {
        let (mut app, _) = home_on_screen(home(), add_ui_toggle);
        let covenants = window_named(&mut app, "covenants");
        assert!(!is_seen(&app, covenants), "no covenant is sealed on day 1");
        hide(&mut app, "covenants");
        assert_eq!(tray_titles(&mut app), None);
    }

    #[test]
    fn the_tray_stands_clear_of_the_hud() {
        let mut app = after_the_say(add_ui_toggle);
        hide(&mut app, "library");
        settle(&mut app);
        let tray = the_tray(&mut app);
        let row = rect_on_screen(&app, tray);
        assert!(row.size().cmpgt(Vec2::ZERO).all());
        let open = windows(&mut app);
        for name in [
            "aether",
            "board",
            "docket",
            "covenants",
            "selection",
            "alerts",
        ] {
            let panel = rect_on_screen(&app, open[name]);
            assert!(
                row.intersect(panel).is_empty(),
                "the tray {row:?} covers {name} at {panel:?}"
            );
        }
    }

    #[test]
    fn two_f1_presses_leave_each_window_as_it_was() {
        let mut app = at_the_say(add_ui_toggle);
        minimize(&mut app, "aether");
        hide(&mut app, "board");
        let tray = the_tray(&mut app);

        tap(&mut app, KeyCode::F1);
        for name in ["aether", "board", "docket"] {
            assert_eq!(showing(&mut app, name), Showing::Hidden, "{name}");
        }
        assert!(!is_seen(&app, tray));

        tap(&mut app, KeyCode::F1);
        assert_eq!(showing(&mut app, "aether"), Showing::Minimized);
        assert_eq!(showing(&mut app, "board"), Showing::Hidden);
        assert_eq!(showing(&mut app, "docket"), Showing::InFull);
        assert_eq!(the_tray(&mut app), tray);
        assert!(is_seen(&app, tray));
    }

    #[test]
    fn a_drag_that_starts_on_a_button_moves_and_presses_nothing() {
        let (mut app, screen) = home_on_screen(home(), add_ui_toggle);
        for name in ["aether", "board"] {
            let window = window_named(&mut app, name);
            let place = rect_on_screen(&app, window);
            for action in [WindowAction::Minimize, WindowAction::Hide] {
                let button = button_on(&mut app, window, action);
                let on_the_button = centre_of(&app, button);
                drag(&mut app, screen, on_the_button, Vec2::new(-60.0, 80.0));
                assert_eq!(rect_on_screen(&app, window), place, "{action:?} on {name}");
                assert_eq!(showing(&mut app, name), Showing::InFull);
            }
        }
    }

    fn click(app: &mut App, screen: Entity, at: Vec2) {
        press_at(app, screen, at);
        release(app, screen);
    }

    #[test]
    fn a_click_minimizes_a_window_whose_header_still_drags() {
        let (mut app, screen) = home_on_screen(home(), add_ui_toggle);
        for name in ["aether", "board"] {
            let window = window_named(&mut app, name);
            let header = header_of(&mut app, window);
            let button = button_on(&mut app, window, WindowAction::Minimize);
            let place = centre_of(&app, header);
            let on_the_button = centre_of(&app, button);
            click(&mut app, screen, on_the_button);
            settle(&mut app);
            assert_eq!(showing(&mut app, name), Showing::Minimized);
            assert_close(centre_of(&app, header), place, name);

            let by = Vec2::new(-10.0, 60.0);
            drag(&mut app, screen, place, by);
            assert_close(centre_of(&app, header), place + by, name);
            let restore = button_on(&mut app, window, WindowAction::Restore);
            let on_the_button = centre_of(&app, restore);
            click(&mut app, screen, on_the_button);
            settle(&mut app);
            assert_eq!(showing(&mut app, name), Showing::InFull);
            assert_close(centre_of(&app, header), place + by, name);
        }
    }

    fn pointer_is_over(app: &App, window: Entity) -> bool {
        let family = family(app.world(), window);
        let hovered = app.world().resource::<HoverMap>();
        hovered
            .values()
            .flat_map(|hits| hits.keys())
            .any(|node| family.contains(node))
    }

    #[test]
    fn the_pointer_and_the_wheel_pass_through_a_put_away_window() {
        let (mut app, screen) = home_on_screen(home(), add_ui_toggle);
        let news = window_named(&mut app, "news");
        let face = rect_on_screen(&app, news);
        let low_in_the_body = Vec2::new(face.center().x, face.max.y - 20.0);
        point_at(&mut app, screen, low_in_the_body);
        app.update();
        assert!(pointer_is_over(&app, news));

        for away in [Showing::Minimized, Showing::Hidden] {
            put_away(&mut app, "news", away);
            settle(&mut app);
            assert!(!pointer_is_over(&app, news), "{away:?}");
        }
    }

    fn title_ink(app: &mut App, name: &str) -> Color {
        let window = window_named(app, name);
        let title = header_of(app, window);
        app.world().get::<TextColor>(title).unwrap().0
    }

    fn chip_look(app: &mut App, name: &str) -> ButtonLook {
        let world = app.world_mut();
        world
            .query::<(&ChipButton, &Skin)>()
            .iter(world)
            .find_map(|(chip, skin)| match skin {
                Skin::Button(look) if chip.0.0 == name => Some(*look),
                _ => None,
            })
            .expect("a chip")
    }

    #[test]
    fn the_window_time_waits_on_wears_the_accent_while_it_is_put_away() {
        let mut app = at_the_say(add_ui_toggle);
        tap(&mut app, KeyCode::Enter);
        settle(&mut app);
        assert_eq!(title_ink(&mut app, "bench_panel"), UiTheme::PRIMARY_TEXT);

        minimize(&mut app, "bench_panel");
        minimize(&mut app, "board");
        assert_eq!(title_ink(&mut app, "bench_panel"), UiTheme::ACCENT);
        assert_eq!(title_ink(&mut app, "board"), UiTheme::PRIMARY_TEXT);

        hide(&mut app, "bench_panel");
        hide(&mut app, "board");
        assert_eq!(chip_look(&mut app, "bench_panel"), ButtonLook::Brass);
        assert_eq!(chip_look(&mut app, "board"), ButtonLook::Slate);

        press_the_chip_of(&mut app, "bench_panel");
        assert_eq!(title_ink(&mut app, "bench_panel"), UiTheme::PRIMARY_TEXT);
    }

    #[test]
    fn leaving_home_forgets_what_was_put_away() {
        let mut app = at_the_say(add_ui_toggle);
        minimize(&mut app, "aether");
        hide(&mut app, "board");
        for state in [AppState::Menu, AppState::Home] {
            app.world_mut()
                .resource_mut::<NextState<AppState>>()
                .set(state);
            app.update();
        }
        settle(&mut app);
        for name in ["aether", "board"] {
            assert_eq!(showing(&mut app, name), Showing::InFull, "{name}");
        }
        assert_eq!(tray_titles(&mut app), None);
    }
}
