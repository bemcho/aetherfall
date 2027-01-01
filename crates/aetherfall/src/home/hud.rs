//! The Home clock line, the start-card placeholder (M9 T10, R011), the purse and board (M11 T8),
//! and the Docket strip and Covenant stack (M11 T9). When the lamp goes out (M14 T9) the stack
//! loses its row and the lamp reads "Out". A refused order shows its line in the bottom-centre
//! notice (M10 T12).
//!
//! The driver supplies the simulation, speed and action outbox; `add_hud` mounts the whole HUD
//! for live Home play.

use std::{collections::VecDeque, time::Duration};

use af_cards::use_row::{Area, Measure};
use af_home::{
    command::{HomeAction, HomeEvent, Prompt},
    ledger::Ledger,
    sim::HomeSim,
    time::Day,
};
use bevy::{
    picking::events::PointerClick,
    prelude::*,
    text::{LineBreak, detect_text_needs_rerender},
    ui::{ComputedUiRenderTargetInfo, UiSystems},
    ui_widgets::{Activate, Button},
};
use gt_hud::Notice;

use super::{
    HomeLook, HomeScene,
    alert_rows::{BAR_FRAME_PX, BarFit, BarPlace, Notices, WheelTravel},
    driver::{HomeEventMsg, HomeGame, HomeSystems, replaying},
    hud_alerts,
    hud_model::{Arrow, HudModel, PegKind, ProvedLine, hud_model},
    layout::{Place, TableLayout},
    library::OpenLibrary,
    month_window::OpenTheMonth,
    next_step_line::HintRoom,
    pick::HomeSelection,
    refusal::home_refusal_line,
    text::{HomeText, clock_line, measure_name, month_begins_lines},
    time_buttons,
    tree_wall::NewsSlot,
};
use crate::{
    AppState,
    driver::LookAt,
    time_buttons::BESIDE_PX,
    ui_feedback::{Interactive, Lift, LiftVisual, Skin, UiFeedbackSystems},
    ui_theme::{
        ACTION_GAP_PX, ACTION_HEIGHT_PX, DIALOG_INSET_PX, DISABLED_TEXT, FOCUS_RING_PX, FirstLine,
        RADIUS_BUTTON_PX, UiFont, UiTheme, card_spec, surface,
    },
    widgets::{self, Corner, Draggable, Dragged, MODAL_LAYER, WindowHeader, ui_rect},
};

pub(super) const BOARD_MEASURES: [Measure; 3] = [Measure::Hearth, Measure::Guard, Measure::Accord];

// Look values (owner decision 2026-12-11): the Docket strip fits a 720 px window, and the stack
// sits under the board as in MOCK Main.dc.html.
const DOCKET_ROW_PX: f32 = 13.0;
const DOCKET_GAP_PX: f32 = 6.0;
const DOCKET_NUMBER_PX: f32 = 20.0;
const DOCKET_PEG_PX: f32 = 8.0;
const DOCKET_TEXT_PX: f32 = 11.0;
const STACK_TOP_PX: f32 = 248.0;
// Narrow enough to leave the Fallow's rightmost island in view from the Watch Stair at 1280x720.
const STACK_WIDTH_PX: f32 = 280.0;
const STACK_GAP_PX: f32 = 6.0;
const STACK_PAD_PX: f32 = 6.0;
fn stack_hit_radius() -> BorderRadius {
    BorderRadius::all(Val::Px(RADIUS_BUTTON_PX))
}
const STACK_SWATCH_PX: f32 = 10.0;
const STACK_BAR_PX: f32 = 120.0;
const STACK_COLUMN_GAP_PX: f32 = 8.0;

// The board's proved line wraps here, so a long finding's name does not widen the board.
const PROVED_LINE_WIDTH_PX: f32 = 288.0;

// A long list of names on the start card wraps here, inside the smallest window.
const START_CARD_WORDS_PX: f32 = 560.0;

/// Time at the lamp before the view flies on to the use (V2 L1946; look value).
pub const FLY_HOLD_MS: u32 = 1_500;
/// How far out the view stands for a fly-to (look value).
pub const FLY_DISTANCE_M: f32 = 300.0;
/// How long each half of the last-days flash lasts (look value).
const FLASH_PERIOD_MS: u64 = 500;

// The time buttons make the clock panel taller, so it stands closer to the screen's edge. Its
// bottom stays above the News row, and in a compact view above the purse and the board.
const BUTTON_CLOCK_TOP_PX: f32 = 6.0;
const BUTTON_CLOCK_PADDING: UiRect = UiRect::axes(Val::Px(10.0), Val::Px(1.0));
const COMPACT_BUTTON_CLOCK_PADDING: UiRect = UiRect::axes(Val::Px(10.0), Val::ZERO);

/// Where the clock panel with the date alone stands, and the room it leaves around its line.
fn date_frame(compact: bool) -> (f32, UiRect) {
    if compact {
        (
            widgets::COMPACT_CLOCK_TOP_PX,
            widgets::COMPACT_CLOCK_PADDING,
        )
    } else {
        (widgets::PANEL_MARGIN_PX, widgets::CLOCK_PADDING)
    }
}

/// `date_frame` of a panel that carries the time buttons too.
fn date_and_buttons_frame(compact: bool) -> (f32, UiRect) {
    if compact {
        (widgets::COMPACT_CLOCK_TOP_PX, COMPACT_BUTTON_CLOCK_PADDING)
    } else {
        (BUTTON_CLOCK_TOP_PX, BUTTON_CLOCK_PADDING)
    }
}

/// The clock line at top centre.
#[derive(Component)]
pub struct DateText;

#[derive(Component)]
#[require(widgets::KeepLabelsOff)]
pub(super) struct ClockPanel;

/// The room the time buttons take on the clock panel that carries them.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum ClockButtons {
    #[default]
    Full,
    /// Narrower, so that a window that had room for the date alone keeps its layout.
    Slim,
    /// Low, above the windows' top row. All of Home is compact then.
    Compact,
}

/// The time buttons' own row on the clock panel.
#[derive(Component)]
pub(super) struct ClockButtonRow;

/// The size of the clock's buttons, and how far right of the middle its panel stands.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ClockPlace {
    buttons: ClockButtons,
    shift_px: f32,
}

/// The widest buttons that leave the clock panel its place between the purse and the board.
/// With `beside_px` more after the time buttons the panel grows to the right, as far as there is
/// room, so that the date and those buttons keep their places. `row_px` is the width that the
/// buttons take in `clock` now, where there are any.
fn clock_place_for(
    view: Vec2,
    clock: Option<Rect>,
    row_px: Option<f32>,
    beside_px: f32,
) -> ClockPlace {
    // A low window has the frame rate at the clock's right, so there the row ends where it ended
    // and the rest moves left.
    let compact = ClockPlace {
        buttons: ClockButtons::Compact,
        shift_px: -beside_px / 2.,
    };
    if view.y <= super::SHORT_VIEW_PX {
        return compact;
    }
    let Some(clock) = clock else {
        return ClockPlace {
            buttons: ClockButtons::Full,
            shift_px: beside_px / 2.,
        };
    };
    let board =
        PROVED_LINE_WIDTH_PX + 2. * (widgets::PANEL_PAD_PX + crate::ui_theme::SURFACE_BORDER_PX);
    let date = clock.width() - row_px.unwrap_or(0.);
    let free_px = |buttons: f32| {
        view.x - date - buttons - beside_px - 2. * (board + widgets::PANEL_MARGIN_PX)
    };
    let (full, slim) = match row_px {
        Some(_) => (time_buttons::FULL_ROW_PX, time_buttons::SLIM_ROW_PX),
        None => (0., 0.),
    };
    [(ClockButtons::Full, full), (ClockButtons::Slim, slim)]
        .into_iter()
        .map(|(buttons, row_px)| (buttons, free_px(row_px)))
        .find(|&(_, free_px)| free_px >= 0.)
        .map_or(compact, |(buttons, free_px)| ClockPlace {
            buttons,
            shift_px: beside_px.min(free_px) / 2.,
        })
}

#[derive(Component)]
pub(super) struct NoticeRow;

/// The system that places the windows and the clock panel, before the layout.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct FitWindows;

/// Marks every node of the Home HUD.
#[derive(Component)]
pub struct HomeHud;

/// The HUD's read model, rebuilt from the simulation each frame.
#[derive(Resource, Default)]
pub struct HudState(pub Option<HudModel>);

/// One day's number on the Docket strip.
#[derive(Component)]
pub struct DocketDayNumber;

/// One day's peg colour on the Docket strip.
#[derive(Component)]
pub struct DocketPeg(pub Day);

/// One day's mark in words on the Docket strip.
#[derive(Component)]
pub struct DocketLabel(pub Day);

/// The Covenant stack's panel, shown only while a covenant burns.
#[derive(Component)]
struct StackPanel;

/// The Covenant stack's row: its click flies to the lamp, then to the use.
#[derive(Component)]
pub struct StackRowButton;

/// The covenant's name on the stack row.
#[derive(Component)]
pub struct StackName;

/// The days left on the stack row.
#[derive(Component)]
pub struct StackDays;

/// The first holders on the stack row.
#[derive(Component)]
pub struct StackHolders;

/// The player's own mark on the stack row.
#[derive(Component)]
pub struct StackYou;

/// The stack row's rider mark.
#[derive(Component)]
pub struct StackRider;

/// The stack row's area name and swatch.
#[derive(Component)]
struct StackArea;

#[derive(Component)]
struct StackSwatch;

/// The stack row's lit-segments bar; its fill is the bar's only child.
#[derive(Component)]
struct StackBar;

/// The Docket strip's panel.
#[derive(Component)]
struct DocketPanel;

/// The Docket's name, which opens The Month.
#[derive(Component)]
pub(super) struct DocketTitle;

/// The Docket strip's `n days` header.
#[derive(Component)]
pub(super) struct DocketDays;

/// The Docket strip's column of day rows.
#[derive(Component)]
struct DocketRows;

/// The stops a covenant click flies through, with the wait before the next one.
#[derive(Resource, Default)]
pub struct FlyQueue {
    pub stops: VecDeque<Place>,
    pub next_in_ms: u32,
}

/// Where the view flies for `place`: its box centre from `FLY_DISTANCE_M` out.
pub fn fly_to(layout: &TableLayout, place: Place) -> LookAt {
    let [x_m, y_m] = layout.place_box(place).centre_m.map(|metres| metres as f32);
    LookAt {
        x_m,
        y_m,
        distance_m: FLY_DISTANCE_M,
    }
}

/// The log line for one fly-to stop: `Home fly to covenant_lamp`.
pub fn fly_line(place: Place) -> String {
    format!("Home fly to {}", place.key())
}

/// Send the view to `place` and log the stop: every fly-to says where it went.
pub(super) fn fly(layout: &TableLayout, place: Place, looks: &mut MessageWriter<LookAt>) {
    info!("{}", fly_line(place));
    looks.write(fly_to(layout, place));
}

/// The Aether in the purse.
#[derive(Component)]
pub struct PurseAether;

/// The purse's daily income.
#[derive(Component)]
pub struct PurseIncome;

/// The purse's Headroom line.
#[derive(Component)]
pub struct PurseHeadroom;

/// The busy Benches against the total.
#[derive(Component)]
pub struct PurseBenches;

/// One measure's value and arrow mark on the board.
#[derive(Component)]
pub struct BoardValue(pub Measure);

/// One measure's cause line on the board.
#[derive(Component)]
pub struct BoardCause(pub Measure);

/// The column of lines under the board's three measures (M13 Task 12).
#[derive(Component)]
struct BoardLines;

#[derive(Component)]
struct BoardPanel;

/// One line under the board's measures, from a set Mark: "Tide tables: posted" (V2 L1547).
#[derive(Component)]
pub struct BoardLine;

/// Where the board's proved line goes, under its other lines.
#[derive(Component)]
struct ProvedSlot;

/// The board's line for the proved card; a click on it opens the Library on that card.
#[derive(Component)]
pub struct ProvedLineButton(pub ProvedLine);

/// The centred start-card panel.
#[derive(Component)]
pub struct StartCardPlaceholder;

/// The one text line at bottom centre that shows the latest refused Home order. The template's
/// `Notice` holds it 3 s, slides it in and fades it, following Reduce Motion through `NoticeStyle`.
#[derive(Component)]
pub struct HomeNotice;

/// The Begin button's hit target. The caller attaches the click observer here.
#[derive(Component)]
pub struct PlaceholderBegin;

/// One `DateText` at top centre: UiTheme::HUD_TEXT_PX, PRIMARY_TEXT, `UiFont::Mono`.
/// The caller adds the `HomeScene` root.
pub fn date_panel(theme: &UiTheme, line: impl Into<String>) -> impl Bundle {
    (
        HomeHud,
        ClockPanel,
        widgets::panel(Corner::TopCentre),
        children![(
            HomeHud,
            DateText,
            widgets::label(
                theme,
                line,
                UiTheme::HUD_TEXT_PX,
                UiFont::Mono,
                UiTheme::PRIMARY_TEXT
            )
        )],
    )
}

/// Write the clock line, touching the text only when it changed.
pub fn sync_date_text(line: &str, dates: &mut Query<&mut Text, With<DateText>>) {
    sync_text(line, dates);
}

/// Call from `HomeSystems::Sync` with the current ledger prompts and the
/// `HomeScene` marker. On spawn, returns Begin so the caller can attach its
/// `PointerClick` observer and pass live prompts and the outbox to the guard.
pub fn sync_start_card(
    commands: &mut Commands,
    theme: &UiTheme,
    text: &HomeText,
    sim: &HomeSim,
    cards: &Query<Entity, With<StartCardPlaceholder>>,
    scene: impl Bundle,
) -> Option<Entity> {
    if sim.ledger().prompts.contains(&Prompt::StartCard) {
        return cards
            .is_empty()
            .then(|| spawn_start_card(commands, theme, text, sim, scene));
    }
    for card in cards.iter() {
        commands.entity(card).despawn();
    }
    None
}

fn spawn_start_card(
    commands: &mut Commands,
    theme: &UiTheme,
    text: &HomeText,
    sim: &HomeSim,
    scene: impl Bundle,
) -> Entity {
    let first = FirstLine::label_body(widgets::TEXT_PX);
    let node = Node {
        position_type: PositionType::Absolute,
        left: Val::Percent(50.0),
        top: Val::Percent(50.0),
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        row_gap: px(ACTION_HEIGHT_PX),
        padding: first.padding(DIALOG_INSET_PX),
        ..default()
    };
    let card = commands
        .spawn((
            scene,
            StartCardPlaceholder,
            first,
            widgets::panel_at(node),
            UiTransform::from_translation(Val2::percent(-50.0, -50.0)),
            GlobalZIndex(MODAL_LAYER),
        ))
        .id();
    commands
        .spawn((
            Node {
                max_width: px(START_CARD_WORDS_PX),
                ..default()
            },
            widgets::label(
                theme,
                month_begins_lines(sim, text).join("\n"),
                widgets::TEXT_PX,
                UiFont::Body,
                UiTheme::PRIMARY_TEXT,
            ),
            ChildOf(card),
        ))
        .insert(TextLayout::linebreak(LineBreak::WordOrCharacter));
    commands
        .spawn((
            widgets::button(theme, text.line("placeholder.begin"), PlaceholderBegin),
            ChildOf(card),
        ))
        .id()
}

/// Queue one dismissal for a live prompt. The outbox can hold it until the next
/// Home tick, and the panel can linger until Sync after the driver applies it.
pub fn dismiss_start_card(prompts: &[Prompt], outbox: &mut Vec<HomeAction>) -> bool {
    let dismiss = HomeAction::Dismiss(Prompt::StartCard);
    if !prompts.contains(&Prompt::StartCard) || outbox.contains(&dismiss) {
        return false;
    }
    outbox.push(dismiss);
    true
}

/// Handle the card's default button in `HomeSystems::Input`.
pub fn enter_begins(
    keys: &ButtonInput<KeyCode>,
    prompts: &[Prompt],
    outbox: &mut Vec<HomeAction>,
) -> bool {
    keys.just_pressed(KeyCode::Enter) && dismiss_start_card(prompts, outbox)
}

/// Register the date line and the start-card placeholder, the HUD's model, its purse, board,
/// Docket and stack panels, the refusal notice, the fly-to queue, and the selection panel and
/// alerts bar that `hud_alerts` draws.
pub(crate) fn add_hud(app: &mut App) {
    app.init_resource::<widgets::HudEdges>()
        .init_resource::<HudState>()
        .init_resource::<FlyQueue>()
        .init_resource::<HomeSelection>()
        .add_message::<LookAt>()
        .add_systems(
            OnEnter(AppState::Home),
            (
                spawn_date_line.run_if(resource_exists::<HomeGame>),
                spawn_hud,
            ),
        )
        .add_systems(
            Update,
            (
                (sync_date_line, sync_start_card_panel).run_if(resource_exists::<HomeGame>),
                update_hud_state.run_if(resource_exists::<HomeGame>),
                sync_purse.after(update_hud_state),
                sync_board.after(update_hud_state),
                sync_board_lines.after(update_hud_state),
                sync_proved_line.after(update_hud_state),
                spawn_docket_rows.after(update_hud_state),
                sync_docket_labels.after(spawn_docket_rows),
                sync_docket_inks.after(spawn_docket_rows),
                sync_docket_days.after(update_hud_state),
                sync_stack_lines.after(update_hud_state),
                sync_stack_bar.after(update_hud_state),
                sync_stack_swatch.after(update_hud_state),
                (hide_stack_panel, hide_stack_row).after(update_hud_state),
                flash_stack_row.after(update_hud_state),
                // A replay only shows what was recorded; its refusals stay in the log.
                show_refusals.run_if(not(replaying)),
                advance_fly_queue,
            )
                .in_set(HomeSystems::Sync)
                .run_if(in_state(AppState::Home)),
        )
        .add_systems(
            Update,
            keep_stack_hit_radius
                .after(UiFeedbackSystems::Animate)
                .run_if(in_state(AppState::Home)),
        )
        .add_systems(
            PostUpdate,
            (
                reserve_edges.after(UiSystems::Propagate).before(fit_alerts),
                fit_windows
                    .in_set(FitWindows)
                    .after(reserve_edges)
                    .after(UiSystems::Content)
                    .before(widgets::keep_moved_windows_in_place),
                widgets::fit_alert_labels.before(detect_text_needs_rerender),
                // A new notice has no size before its words are measured.
                fit_alerts
                    .after(UiSystems::Content)
                    .before(widgets::keep_moved_windows_in_place),
                place_stack_below_board.after(reserve_edges),
            )
                .before(UiSystems::Layout)
                .run_if(in_state(AppState::Home)),
        );
    hud_alerts::add(app);
}

fn spawn_date_line(
    mut commands: Commands,
    theme: Res<UiTheme>,
    look: Res<HomeLook>,
    game: Res<HomeGame>,
) {
    let line = clock_line(&look.text, &game.sim, game.speed);
    commands.spawn((HomeScene, date_panel(&theme, line)));
}

fn sync_date_line(
    look: Res<HomeLook>,
    game: Res<HomeGame>,
    mut dates: Query<&mut Text, With<DateText>>,
) {
    sync_date_text(&clock_line(&look.text, &game.sim, game.speed), &mut dates);
}

fn sync_start_card_panel(
    mut commands: Commands,
    theme: Res<UiTheme>,
    look: Res<HomeLook>,
    game: Res<HomeGame>,
    cards: Query<Entity, With<StartCardPlaceholder>>,
) {
    if let Some(begin) = sync_start_card(
        &mut commands,
        &theme,
        &look.text,
        &game.sim,
        &cards,
        HomeScene,
    ) {
        commands.entity(begin).observe(begin_on_click);
    }
}

/// The click shares Enter's guard on the live prompts and the outbox.
fn begin_on_click(_click: On<PointerClick>, mut game: ResMut<HomeGame>) {
    let game = &mut *game;
    dismiss_start_card(&game.sim.ledger().prompts, &mut game.outbox);
}

fn spawn_hud(mut commands: Commands, theme: Res<UiTheme>, look: Res<HomeLook>) {
    spawn_purse(&mut commands, &theme, &look.text);
    spawn_board(&mut commands, &theme, &look.text);
    spawn_stack(&mut commands, &theme, &look.text);
    spawn_docket(&mut commands, &theme, &look.text);
    spawn_notice(&mut commands, &theme);
}

/// A click-through full-width row at the bottom that centres the notice. The row, not the notice,
/// does the centring, so the notice's slide moves only its own offset.
fn spawn_notice(commands: &mut Commands, theme: &UiTheme) {
    commands.spawn((
        HomeHud,
        DespawnOnExit(AppState::Home),
        NoticeRow,
        GlobalZIndex(MODAL_LAYER + 1),
        notice_row(),
        Pickable::IGNORE,
        children![(
            HomeHud,
            HomeNotice,
            Notice::default(),
            Node {
                padding: widgets::CHIP_PADDING,
                ..default()
            },
            theme.font(UiFont::Body, widgets::TEXT_PX),
            TextLayout::no_wrap(),
        )],
    ));
}

/// The shared bottom reservation positions this below the alerts bar.
fn notice_row() -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: Val::Px(0.0),
        right: Val::Px(0.0),
        bottom: Val::Px(widgets::PANEL_MARGIN_PX),
        justify_content: JustifyContent::Center,
        ..default()
    }
}

/// Shows the frame's last refusal in the notice, replacing the line before; each write restarts
/// the notice's hold. The driver logs every refusal as its event line.
fn show_refusals(
    mut events: MessageReader<HomeEventMsg>,
    mut notices: Query<&mut Text, With<HomeNotice>>,
) {
    let Some(line) = events.read().filter_map(refusal_line).last() else {
        return;
    };
    show_in_notice(&mut notices, line);
}

/// Puts `words` in the bottom notice, which restarts its hold also for the same words again.
pub(super) fn show_in_notice(notices: &mut Query<&mut Text, With<HomeNotice>>, words: &str) {
    for mut notice in notices {
        notice.0 = words.to_owned();
    }
}

fn refusal_line(message: &HomeEventMsg) -> Option<&'static str> {
    match message.event {
        HomeEvent::Refused { reason } => Some(home_refusal_line(reason)),
        _ => None,
    }
}

fn spawn_purse(commands: &mut Commands, theme: &UiTheme, text: &HomeText) {
    commands.spawn((
        HomeHud,
        DespawnOnExit(AppState::Home),
        widgets::panel(Corner::TopLeft),
        Draggable("aether"),
        widgets::RoomBeside::EXTERNAL,
        children![
            (
                HomeHud,
                WindowHeader,
                widgets::row(),
                children![
                    (
                        HomeHud,
                        widgets::label(
                            theme,
                            text.line("purse.aether"),
                            widgets::SMALL_TEXT_PX,
                            UiFont::BodyMedium,
                            UiTheme::SECONDARY_TEXT
                        )
                    ),
                    (
                        HomeHud,
                        PurseAether,
                        widgets::label(
                            theme,
                            "",
                            widgets::TEXT_PX,
                            UiFont::Mono,
                            UiTheme::PRIMARY_TEXT
                        )
                    ),
                    (
                        HomeHud,
                        PurseIncome,
                        widgets::label(
                            theme,
                            "",
                            widgets::SMALL_TEXT_PX,
                            UiFont::BodyMedium,
                            UiTheme::SECONDARY_TEXT
                        )
                    ),
                ],
            ),
            (
                HomeHud,
                widgets::row(),
                children![
                    (
                        HomeHud,
                        widgets::label(
                            theme,
                            text.line("purse.benches"),
                            widgets::SMALL_TEXT_PX,
                            UiFont::BodyMedium,
                            UiTheme::SECONDARY_TEXT
                        )
                    ),
                    (
                        HomeHud,
                        PurseBenches,
                        widgets::label(
                            theme,
                            "",
                            widgets::SMALL_TEXT_PX,
                            UiFont::BodyMedium,
                            UiTheme::PRIMARY_TEXT
                        )
                    ),
                ],
            ),
            (
                HomeHud,
                PurseHeadroom,
                widgets::label(
                    theme,
                    "",
                    widgets::SMALL_TEXT_PX,
                    UiFont::BodyMedium,
                    UiTheme::SECONDARY_TEXT
                )
            ),
        ],
    ));
}

fn spawn_board(commands: &mut Commands, theme: &UiTheme, text: &HomeText) {
    let board = commands
        .spawn((
            HomeHud,
            DespawnOnExit(AppState::Home),
            widgets::panel(Corner::TopRight),
            Draggable("board"),
            BoardPanel,
        ))
        .id();
    commands.spawn((
        HomeHud,
        WindowHeader,
        widgets::label(
            theme,
            text.line("board.title"),
            widgets::TEXT_PX,
            UiFont::Heading,
            UiTheme::PRIMARY_TEXT,
        ),
        ChildOf(board),
    ));
    for measure in BOARD_MEASURES {
        spawn_measure_row(commands, theme, text, board, measure);
    }
    commands.spawn((HomeHud, BoardLines, widgets::column(), ChildOf(board)));
    commands.spawn((HomeHud, ProvedSlot, widgets::column(), ChildOf(board)));
}

fn spawn_measure_row(
    commands: &mut Commands,
    theme: &UiTheme,
    text: &HomeText,
    board: Entity,
    measure: Measure,
) {
    commands.spawn((
        HomeHud,
        widgets::column(),
        ChildOf(board),
        children![
            (
                HomeHud,
                widgets::row(),
                children![
                    (
                        HomeHud,
                        widgets::label(
                            theme,
                            measure_name(measure, text),
                            widgets::SMALL_TEXT_PX,
                            UiFont::BodyMedium,
                            UiTheme::SECONDARY_TEXT
                        )
                    ),
                    (
                        HomeHud,
                        BoardValue(measure),
                        widgets::label(
                            theme,
                            "",
                            widgets::TEXT_PX,
                            UiFont::Mono,
                            UiTheme::PRIMARY_TEXT
                        )
                    ),
                ],
            ),
            (
                HomeHud,
                BoardCause(measure),
                widgets::label(
                    theme,
                    "",
                    widgets::SMALL_TEXT_PX,
                    UiFont::Body,
                    UiTheme::SECONDARY_TEXT
                )
            ),
        ],
    ));
}

fn spawn_docket(commands: &mut Commands, theme: &UiTheme, text: &HomeText) {
    let panel = commands
        .spawn((
            HomeHud,
            DocketPanel,
            DespawnOnExit(AppState::Home),
            widgets::panel(Corner::Left),
            Draggable("docket"),
            widgets::RoomBeside::EXTERNAL,
        ))
        .id();
    commands.entity(panel).with_children(|body| {
        body.spawn((HomeHud, WindowHeader, widgets::row()))
            .observe(open_the_month_on_a_click_on_the_title)
            .with_children(|header| {
                header.spawn((
                    HomeHud,
                    DocketTitle,
                    widgets::label(
                        theme,
                        text.line("docket.title"),
                        widgets::TEXT_PX,
                        UiFont::Heading,
                        UiTheme::PRIMARY_TEXT,
                    ),
                ));
                header.spawn((
                    HomeHud,
                    DocketDays,
                    widgets::label(
                        theme,
                        "",
                        widgets::SMALL_TEXT_PX,
                        UiFont::Mono,
                        UiTheme::SECONDARY_TEXT,
                    ),
                ));
            });
        body.spawn((HomeHud, DocketRows, widgets::column()));
    });
}

/// The header takes the click, as it takes the press that drags the Docket: its title lets the
/// pointer through. The click that ends a drag opens nothing.
fn open_the_month_on_a_click_on_the_title(
    click: On<PointerClick>,
    title: Single<(&ComputedNode, &UiGlobalTransform), With<DocketTitle>>,
    dragged: Query<(), With<Dragged>>,
    mut commands: Commands,
) {
    let (node, centre) = *title;
    let is_on_the_title = ui_rect(node, centre).contains(click.pointer.position);
    if click.button == PointerButton::Primary && is_on_the_title && dragged.is_empty() {
        commands.trigger(OpenTheMonth);
    }
}

fn spawn_stack(commands: &mut Commands, theme: &UiTheme, text: &HomeText) {
    let panel = commands
        .spawn((
            HomeHud,
            StackPanel,
            DespawnOnExit(AppState::Home),
            widgets::panel_at(stack_panel_node()),
            Draggable("covenants"),
        ))
        .id();
    commands.spawn((
        HomeHud,
        WindowHeader,
        widgets::label(
            theme,
            text.line("stack.title"),
            widgets::TEXT_PX,
            UiFont::Heading,
            UiTheme::PRIMARY_TEXT,
        ),
        ChildOf(panel),
    ));
    let row = commands.spawn(stack_row_bundle(theme)).id();
    let (frame, body) = super::cards::scroll_frame(commands, panel, ACTION_GAP_PX);
    commands.entity(frame).insert(HomeHud);
    commands.entity(body).insert(HomeHud);
    commands.entity(row).insert(ChildOf(body));
    commands.entity(row).observe(fly_on_row_activate);
}

fn stack_panel_node() -> Node {
    Node {
        position_type: PositionType::Absolute,
        right: Val::Px(widgets::PANEL_MARGIN_PX),
        top: Val::Px(STACK_TOP_PX),
        width: Val::Px(STACK_WIDTH_PX),
        flex_direction: FlexDirection::Column,
        padding: UiRect::all(Val::Px(widgets::PANEL_PAD_PX)),
        row_gap: px(ACTION_GAP_PX),
        ..default()
    }
}

/// Two holders, the player's mark and the rider are wider together than the panel, so they wrap.
fn stack_holders_row() -> Node {
    Node {
        flex_wrap: FlexWrap::Wrap,
        align_items: AlignItems::Center,
        column_gap: Val::Px(STACK_COLUMN_GAP_PX),
        ..default()
    }
}

#[derive(Component)]
struct StackFlash;

fn stack_row_bundle(theme: &UiTheme) -> impl Bundle {
    (
        HomeHud,
        StackRowButton,
        Button,
        Interactive,
        Lift::card(),
        Skin::Card { chosen: false },
        Visibility::Inherited,
        Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Column,
            flex_shrink: 0.,
            border_radius: stack_hit_radius(),
            ..default()
        },
        children![stack_row_face(theme)],
    )
}

#[derive(Component)]
struct StackPeriod;

fn stack_row_face(theme: &UiTheme) -> impl Bundle {
    let mut face = Node {
        width: Val::Percent(100.0),
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(STACK_GAP_PX),
        padding: UiRect::all(Val::Px(STACK_PAD_PX)),
        ..default()
    };
    let skin = surface(&card_spec(false, false), &mut face);
    // Paint the warning above the card gradient but below the labels, outside flex layout.
    let flash = Node {
        position_type: PositionType::Absolute,
        left: px(0),
        right: px(0),
        top: px(0),
        bottom: px(0),
        border_radius: face.border_radius,
        ..default()
    };
    (
        HomeHud,
        LiftVisual,
        face,
        skin,
        children![
            (
                HomeHud,
                StackFlash,
                flash,
                BackgroundColor(Color::NONE),
                Pickable::IGNORE
            ),
            (
                HomeHud,
                widgets::row(),
                children![
                    (
                        HomeHud,
                        StackSwatch,
                        Node {
                            width: Val::Px(STACK_SWATCH_PX),
                            height: Val::Px(STACK_SWATCH_PX),
                            flex_shrink: 0.0,
                            border_radius: BorderRadius::MAX,
                            ..default()
                        },
                        BackgroundColor(UiTheme::NEUTRAL),
                        Pickable::IGNORE,
                    ),
                    (
                        HomeHud,
                        StackArea,
                        widgets::wrapped_label(
                            theme,
                            "",
                            widgets::SMALL_TEXT_PX,
                            UiFont::BodyMedium,
                            UiTheme::SECONDARY_TEXT
                        )
                    ),
                ],
            ),
            (
                HomeHud,
                StackName,
                widgets::wrapped_label(
                    theme,
                    "",
                    widgets::SMALL_TEXT_PX,
                    UiFont::Body,
                    UiTheme::PRIMARY_TEXT
                )
            ),
            (
                HomeHud,
                StackPeriod,
                widgets::row(),
                children![
                    (
                        HomeHud,
                        StackDays,
                        widgets::wrapped_label(
                            theme,
                            "",
                            widgets::SMALL_TEXT_PX,
                            UiFont::Mono,
                            UiTheme::PRIMARY_TEXT
                        )
                    ),
                    (
                        HomeHud,
                        StackBar,
                        widgets::bar(0, STACK_BAR_PX, UiTheme::NEUTRAL)
                    ),
                ],
            ),
            (
                HomeHud,
                stack_holders_row(),
                Pickable::IGNORE,
                children![
                    (
                        HomeHud,
                        StackHolders,
                        widgets::wrapped_label(
                            theme,
                            "",
                            widgets::SMALL_TEXT_PX,
                            UiFont::Body,
                            UiTheme::SECONDARY_TEXT
                        )
                    ),
                    (
                        HomeHud,
                        StackYou,
                        widgets::wrapped_label(
                            theme,
                            "",
                            widgets::SMALL_TEXT_PX,
                            UiFont::BodyMedium,
                            UiTheme::ACCENT
                        )
                    ),
                    (
                        HomeHud,
                        StackRider,
                        widgets::wrapped_label(
                            theme,
                            "",
                            widgets::SMALL_TEXT_PX,
                            UiFont::BodyMedium,
                            UiTheme::SECONDARY_TEXT
                        )
                    ),
                ],
            ),
        ],
    )
}

pub(super) fn update_hud_state(
    game: Res<HomeGame>,
    selection: Res<HomeSelection>,
    look: Res<HomeLook>,
    mut state: ResMut<HudState>,
) {
    // A held action or a loaded Month can change the ledger without advancing the tick.
    if state.0.is_some() && !game.is_changed() && !look.is_changed() && !selection.is_changed() {
        return;
    }
    let mut model = hud_model(&game.sim, &look.text, &look.table, &selection);
    if lamp_is_out(game.sim.ledger()) {
        show_the_lamp_out(&mut model, &look.text);
    }
    state.0 = Some(model);
}

/// Whether the Say's covenant has ended (V2 L1578). The ledger records it, so a reload shows it.
fn lamp_is_out(ledger: &Ledger) -> bool {
    ledger
        .covenant
        .as_ref()
        .is_some_and(|covenant| covenant.out)
}

/// An out lamp lights no segment and its plate reads "Out". The stack lists running covenants
/// only, so it loses the covenant's row.
fn show_the_lamp_out(model: &mut HudModel, text: &HomeText) {
    model.stack = None;
    model.lamp.lit = 0;
    model.lamp.plate = text.line("lamp_out_plate").to_owned();
}

/// The purse's four text lines, one query each.
type PurseLines = (
    Query<'static, 'static, &'static mut Text, With<PurseAether>>,
    Query<'static, 'static, &'static mut Text, With<PurseIncome>>,
    Query<'static, 'static, &'static mut Text, With<PurseHeadroom>>,
    Query<'static, 'static, &'static mut Text, With<PurseBenches>>,
);

/// The board's value texts with their ink, and its cause lines.
type BoardRows = (
    Query<
        'static,
        'static,
        (
            &'static BoardValue,
            &'static mut Text,
            &'static mut TextColor,
        ),
    >,
    Query<'static, 'static, (&'static BoardCause, &'static mut Text)>,
);

fn sync_purse(state: Res<HudState>, mut lines: ParamSet<PurseLines>) {
    let Some(model) = state.0.as_ref() else {
        return;
    };
    let purse = &model.purse;
    sync_text(&purse.aether, &mut lines.p0());
    sync_text(&purse.income, &mut lines.p1());
    sync_text(&purse.headroom, &mut lines.p2());
    sync_text(&purse.benches, &mut lines.p3());
}

pub(super) fn sync_board(state: Res<HudState>, mut rows: ParamSet<BoardRows>) {
    let Some(model) = state.0.as_ref() else {
        return;
    };
    for row in &model.board {
        for (marked, mut text, mut colour) in rows.p0().iter_mut() {
            if marked.0 == row.measure {
                write_text(&mut text, &row.value);
                let ink = arrow_colour(row.arrow);
                if colour.0 != ink {
                    colour.0 = ink;
                }
            }
        }
    }
    for row in &model.board {
        for (marked, mut text) in rows.p1().iter_mut() {
            if marked.0 == row.measure {
                write_text(&mut text, &row.cause);
            }
        }
    }
}

/// Draws the model's board lines under the three measures, respawning them only when they change.
fn sync_board_lines(
    mut commands: Commands,
    state: Res<HudState>,
    theme: Res<UiTheme>,
    columns: Query<(Entity, Option<&Children>), With<BoardLines>>,
    shown_lines: Query<&Text, With<BoardLine>>,
) {
    let Some(model) = state.0.as_ref() else {
        return;
    };
    for (column, children) in &columns {
        let shown = children
            .into_iter()
            .flat_map(|children| children.iter())
            .filter_map(|line| shown_lines.get(line).ok())
            .map(|text| text.0.as_str());
        if shown.eq(model.board_lines.iter().map(String::as_str)) {
            continue;
        }
        commands
            .entity(column)
            .despawn_children()
            .with_children(|rows| {
                for line in &model.board_lines {
                    rows.spawn((
                        HomeHud,
                        BoardLine,
                        widgets::label(
                            &theme,
                            line,
                            widgets::SMALL_TEXT_PX,
                            UiFont::BodyMedium,
                            UiTheme::PRIMARY_TEXT,
                        ),
                    ));
                }
            });
    }
}

/// Draws the model's proved line as a button, respawning it only when it changes.
fn sync_proved_line(
    mut commands: Commands,
    state: Res<HudState>,
    theme: Res<UiTheme>,
    slots: Query<Entity, With<ProvedSlot>>,
    shown: Query<&ProvedLineButton>,
) {
    let Some(model) = state.0.as_ref() else {
        return;
    };
    if shown.iter().next().map(|button| &button.0) == model.proved.as_ref() {
        return;
    }
    for slot in &slots {
        commands
            .entity(slot)
            .despawn_children()
            .with_children(|slot| {
                if let Some(line) = &model.proved {
                    spawn_proved_line(slot, &theme, line);
                }
            });
    }
}

fn spawn_proved_line(slot: &mut ChildSpawnerCommands, theme: &UiTheme, line: &ProvedLine) {
    let node = Node {
        max_width: Val::Px(PROVED_LINE_WIDTH_PX),
        min_height: px(ACTION_HEIGHT_PX),
        margin: UiRect::top(px(ACTION_GAP_PX)),
        align_items: AlignItems::Center,
        ..default()
    };
    slot.spawn((
        HomeHud,
        ProvedLineButton(line.clone()),
        Button,
        Interactive,
        node,
    ))
    .observe(open_the_library_on_the_proved_card)
    .with_children(|button| {
        button
            .spawn((
                HomeHud,
                widgets::label(
                    theme,
                    line.words.as_str(),
                    widgets::SMALL_TEXT_PX,
                    UiFont::BodyMedium,
                    UiTheme::ACCENT,
                ),
            ))
            .insert((
                bevy::text::Underline,
                TextLayout::linebreak(LineBreak::WordBoundary),
            ));
    });
}

fn open_the_library_on_the_proved_card(
    activate: On<Activate>,
    lines: Query<&ProvedLineButton>,
    mut commands: Commands,
) {
    if let Ok(line) = lines.get(activate.entity) {
        commands.trigger(OpenLibrary {
            card: Some(line.0.card.clone()),
        });
    }
}

fn arrow_colour(arrow: Arrow) -> Color {
    match arrow {
        Arrow::Up => UiTheme::SUCCESS,
        Arrow::Down => UiTheme::DANGER,
        Arrow::Level => UiTheme::NEUTRAL,
    }
}

/// Spawn the Docket's rows once the model first has them; the strip is 45 rows for the month.
fn spawn_docket_rows(
    mut commands: Commands,
    theme: Res<UiTheme>,
    state: Res<HudState>,
    rows: Query<Entity, With<DocketRows>>,
    existing: Query<(), With<DocketDayNumber>>,
) {
    let Some(model) = state.0.as_ref() else {
        return;
    };
    if !existing.is_empty() {
        return;
    }
    let Ok(rows) = rows.single() else {
        return;
    };
    commands.entity(rows).with_children(|column| {
        for peg in &model.docket {
            spawn_docket_row(column, &theme, peg.day);
        }
    });
}

fn spawn_docket_row(column: &mut ChildSpawnerCommands, theme: &UiTheme, day: Day) {
    column.spawn((
        HomeHud,
        Node {
            height: Val::Px(DOCKET_ROW_PX),
            align_items: AlignItems::Center,
            column_gap: Val::Px(DOCKET_GAP_PX),
            ..default()
        },
        Pickable::IGNORE,
        children![
            (
                HomeHud,
                Node {
                    width: Val::Px(DOCKET_NUMBER_PX),
                    ..default()
                },
                Pickable::IGNORE,
                children![(
                    HomeHud,
                    DocketDayNumber,
                    widgets::label(
                        theme,
                        day.to_string(),
                        DOCKET_TEXT_PX,
                        UiFont::Mono,
                        UiTheme::SECONDARY_TEXT
                    )
                )],
            ),
            (
                HomeHud,
                DocketPeg(day),
                Node {
                    width: Val::Px(DOCKET_PEG_PX),
                    height: Val::Px(DOCKET_PEG_PX),
                    flex_shrink: 0.0,
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                BackgroundColor(UiTheme::PANEL_BORDER),
                Pickable::IGNORE,
            ),
            (
                HomeHud,
                DocketLabel(day),
                widgets::label(
                    theme,
                    "",
                    DOCKET_TEXT_PX,
                    UiFont::BodyMedium,
                    UiTheme::SECONDARY_TEXT
                )
            ),
        ],
    ));
}

fn sync_docket_labels(state: Res<HudState>, mut labels: Query<(&DocketLabel, &mut Text)>) {
    let Some(model) = state.0.as_ref() else {
        return;
    };
    for (label, mut text) in &mut labels {
        if let Some(row) = model.docket.get(day_index(label.0)) {
            write_text(&mut text, &row.label);
        }
    }
}

fn sync_docket_inks(
    mut commands: Commands,
    state: Res<HudState>,
    mut pegs: Query<(Entity, &DocketPeg, &mut BackgroundColor, Option<&Outline>)>,
) {
    let Some(model) = state.0.as_ref() else {
        return;
    };
    let area = model.stack.as_ref().map(|row| row.area);
    for (entity, peg, mut background, outline) in &mut pegs {
        let kind = model
            .docket
            .get(day_index(peg.0))
            .map_or(PegKind::Plain, |row| row.kind);
        let ink = peg_ink(kind, area);
        if background.0 != ink {
            background.0 = ink;
        }
        if kind == PegKind::Today && outline.is_none() {
            commands.entity(entity).insert(Outline::new(
                Val::Px(FOCUS_RING_PX),
                Val::ZERO,
                UiTheme::ACCENT,
            ));
        } else if kind != PegKind::Today && outline.is_some() {
            commands.entity(entity).remove::<Outline>();
        }
    }
}

/// Today is brass and a covenant day takes its area's ink. `PegKind` does not keep a weighing, a
/// lamp-out or a trial apart from a done job, so any other marked day takes the planet ink.
fn peg_ink(kind: PegKind, area: Option<Area>) -> Color {
    match kind {
        PegKind::Today => UiTheme::ACCENT,
        PegKind::Past => DISABLED_TEXT,
        PegKind::Covenant => area.map_or(UiTheme::SECONDARY_TEXT, area_ink),
        PegKind::Key => UiTheme::PLANET,
        PegKind::Plain => UiTheme::SECONDARY_TEXT,
    }
}

fn day_index(day: Day) -> usize {
    usize::from(day).saturating_sub(1)
}

fn sync_docket_days(
    state: Res<HudState>,
    look: Res<HomeLook>,
    mut days: Query<&mut Text, With<DocketDays>>,
) {
    let Some(model) = state.0.as_ref() else {
        return;
    };
    let words = look
        .text
        .line("docket.days")
        .replace("{n}", &model.docket.len().to_string());
    for mut text in &mut days {
        write_text(&mut text, &words);
    }
}

type BottomRows<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Node,
        &'static ComputedNode,
        Has<NoticeRow>,
        Has<super::LiveHint>,
    ),
    Or<(
        With<NoticeRow>,
        With<super::LiveHint>,
        With<hud_alerts::Notification>,
    )>,
>;

pub(super) fn height_px(node: &ComputedNode) -> f32 {
    (node.size().y * node.inverse_scale_factor()).ceil()
}

/// Stack from the screen edge inwards. Reserve the first line even before its first layout.
pub(super) fn reserve_edges(
    mut edges: ResMut<widgets::HudEdges>,
    clock: Query<(&ComputedNode, &UiGlobalTransform), With<ClockPanel>>,
    trays: Query<(&ComputedNode, &UiGlobalTransform), With<AlertTray>>,
    alerts: Res<hud_alerts::HomeAlerts>,
    notices: Query<(&Text, &Visibility), With<HomeNotice>>,
    mut rows: BottomRows,
) {
    edges.clock = clock
        .single()
        .ok()
        .filter(|(node, _)| !node.is_empty())
        .map(|(node, centre)| widgets::ui_rect(node, centre));
    edges.tray = trays
        .single()
        .ok()
        .filter(|(node, _)| !node.is_empty())
        .map(|(node, centre)| widgets::ui_rect(node, centre));
    let mut bottom = widgets::PANEL_MARGIN_PX;
    if let Some(tray) = edges.tray {
        bottom += tray.height().ceil() + ACTION_GAP_PX;
    }
    let alert = !alerts.0.list().is_empty();
    let mut line = 0_f32;
    for (mut node, size, notice, hint) in &mut rows {
        if notice {
            continue;
        }
        let visible = !hint || !alert;
        let display = if visible {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
        if node.bottom != px(bottom) {
            node.bottom = px(bottom);
        }
        if visible {
            line = line
                .max(height_px(size))
                .max(hud_alerts::live_key_hint_height_px().ceil());
        }
    }
    if line > 0. {
        bottom += line + ACTION_GAP_PX;
    }
    let refusal = notices
        .iter()
        .any(|(words, visibility)| !words.is_empty() && *visibility != Visibility::Hidden);
    for (mut node, size, notice, _) in &mut rows {
        if notice {
            if node.bottom != px(bottom) {
                node.bottom = px(bottom);
            }
            if refusal {
                bottom += height_px(size) + ACTION_GAP_PX;
            }
        }
    }
    edges.bottom = bottom;
}

#[derive(Component)]
struct CentredCap(Val);

type FittedWindows<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static ComputedUiRenderTargetInfo,
        &'static ComputedNode,
        &'static mut Node,
        Option<&'static Draggable>,
        Option<&'static CentredCap>,
        Has<ClockPanel>,
        Has<super::cards::TenderCard>,
        Option<&'static mut ClockButtons>,
    ),
    Or<(
        With<Draggable>,
        With<ClockPanel>,
        With<super::cards::HomeCard>,
    )>,
>;

fn fit_centred(node: &mut Node, original: Val, view: Vec2, height: f32, top: f32, bottom: f32) {
    // Keep both edges on whole pixels after the half-height translation.
    let available = ((view.y - bottom - top).max(0.) / 2.).floor() * 2.;
    let limit = match original {
        Val::Percent(p) => view.y * p / 100.,
        Val::Px(h) => h,
        _ => view.y,
    };
    node.max_height = px(limit.min(available));
    if node.left == percent(50) {
        let half = height.min(available) / 2.;
        let centre = (view.y / 2.)
            .min((view.y - bottom - half).floor())
            .max((top + half).ceil());
        node.top = if centre == view.y / 2. {
            percent(50)
        } else {
            px(centre)
        };
    }
}

/// Where the purse, the board or the Docket stands, unless the player has moved it.
fn own_top(window: &Draggable, node: &Node, purse_top: f32) -> Option<f32> {
    let is_at_the_left = node.left == px(widgets::PANEL_MARGIN_PX);
    match window.0 {
        "aether" if is_at_the_left => Some(purse_top),
        "docket" if is_at_the_left => Some(widgets::DOCKET_TOP_PX),
        "board" if node.right != Val::Auto => Some(crate::frame_rate::BELOW_READOUT_PX),
        _ => None,
    }
}

fn fit_windows(
    mut commands: Commands,
    edges: Res<widgets::HudEdges>,
    button_rows: Query<&ComputedNode, With<ClockButtonRow>>,
    beside: Query<(), With<time_buttons::BesideTheTimeButtons>>,
    hint: Option<Res<HintRoom>>,
    mut windows: FittedWindows,
) {
    let hint_px = hint.map_or(0., |room| room.above_panels_px);
    let row_px = button_rows
        .single()
        .ok()
        .map(|row| row.size().x * row.inverse_scale_factor());
    let beside_px = beside.iter().count() as f32 * BESIDE_PX;
    let clock_bottom = edges.clock.map_or(0., |r| r.max.y.ceil());
    for (entity, target, size, mut node, window, cap, clock, tender, buttons) in &mut windows {
        let view = target.logical_size();
        let place = clock_place_for(view, edges.clock, row_px, beside_px);
        let compact = place.buttons == ClockButtons::Compact;
        let purse_top = if compact {
            crate::frame_rate::BELOW_READOUT_PX
        } else {
            widgets::PANEL_MARGIN_PX
        };
        let mut fitted = node.clone();
        if clock {
            let frame = if buttons.is_some() {
                date_and_buttons_frame
            } else {
                date_frame
            };
            let (top, padding) = frame(compact);
            fitted.top = px(top);
            fitted.padding = padding;
            if let Some(mut buttons) = buttons {
                buttons.set_if_neq(place.buttons);
                fitted.margin.left = px(place.shift_px);
            }
        } else if let Some(top) = window.and_then(|window| own_top(window, &node, purse_top)) {
            fitted.top = px(top + hint_px);
        } else if window == Some(&hud_alerts::SELECTION_WINDOW) && node.bottom != Val::Auto {
            let bottom = edges.bottom.max(hud_alerts::panel_bottom_px());
            fitted.bottom = px(bottom.min((view.y - clock_bottom - height_px(size)).max(0.)));
        } else if window == Some(&Draggable("news")) {
            if node.bottom != Val::Auto {
                fitted.bottom = px(edges.bottom);
            }
            let available = (view.y - edges.bottom - clock_bottom).max(0.);
            for bound in [&mut fitted.min_height, &mut fitted.max_height] {
                if let Val::Px(height) = bound {
                    *height = height.min(available);
                }
            }
        } else if cap.is_some() || node.top == percent(50) {
            let original = cap.map_or(node.max_height, |cap| cap.0);
            if cap.is_none() {
                commands.entity(entity).insert(CentredCap(original));
            }
            let (limit, top) = if tender {
                (
                    super::cards::tender_limit(view.y),
                    super::BELOW_TOP_ROW_PX.max(clock_bottom),
                )
            } else {
                (original, clock_bottom)
            };
            fit_centred(&mut fitted, limit, view, height_px(size), top, edges.bottom);
        }
        node.set_if_neq(fitted);
    }
}

type StackBelowBoard<'w, 's> = Query<
    'w,
    's,
    (
        &'static ComputedUiRenderTargetInfo,
        &'static mut Node,
        &'static ComputedNode,
        &'static Children,
    ),
    (With<StackPanel>, Without<BoardPanel>),
>;

type StackPeriods<'w, 's> =
    Query<'w, 's, &'static mut Node, (With<StackPeriod>, Without<StackPanel>, Without<BoardPanel>)>;

/// Leave the Proved link clear until the player places either window by hand.
fn place_stack_below_board(
    edges: Res<widgets::HudEdges>,
    board: Query<(&Node, &ComputedNode), With<BoardPanel>>,
    hint: Option<Res<HintRoom>>,
    mut stack: StackBelowBoard,
    sizes: Query<&ComputedNode>,
    mut periods: StackPeriods,
) {
    let (Ok((board, size)), Ok((screen, mut stack, frame, children))) =
        (board.single(), stack.single_mut())
    else {
        return;
    };
    let view = screen.logical_size();
    let floor = view.y - edges.bottom;
    if stack.right == Val::Auto {
        stack.max_height = px((floor - super::BELOW_TOP_ROW_PX).max(0.));
        return;
    }
    let mut top = if board.right == Val::Auto {
        STACK_TOP_PX
    } else {
        let bottom = crate::frame_rate::BELOW_READOUT_PX
            + hint.map_or(0., |room| room.above_panels_px)
            + size.size().y * size.inverse_scale_factor();
        STACK_TOP_PX.max(bottom + ACTION_GAP_PX)
    };
    // When the tray fills the space under the Board, use the other column.
    let Ok(title) = sizes.get(children[0]) else {
        return;
    };
    let inset = frame.content_inset();
    let header = height_px(title)
        + ACTION_GAP_PX
        + (inset.min_inset.y + inset.max_inset.y) * frame.inverse_scale_factor();
    let mut width = STACK_WIDTH_PX;
    let mut right = widgets::PANEL_MARGIN_PX;
    let mut bottom = floor;
    let minimum = header + crate::ui_theme::whole_rows::FADE_PX;
    if floor - top < minimum {
        if edges.bottom <= widgets::PANEL_MARGIN_PX {
            bottom = view.y;
        } else {
            // Use the free space beside a wrapped tray, below the notification.
            if let Some(tray) = edges.tray {
                width = (tray.min.x - widgets::PANEL_MARGIN_PX - ACTION_GAP_PX).min(width);
                if view.y - tray.min.y + ACTION_GAP_PX >= minimum {
                    bottom = view.y;
                }
            }
            right = (view.x - width - widgets::PANEL_MARGIN_PX).max(0.);
            top = (bottom - header - ACTION_HEIGHT_PX).max(super::BELOW_TOP_ROW_PX);
        }
    }
    for mut period in &mut periods {
        let narrow = width < STACK_WIDTH_PX;
        let fitted = Node {
            flex_direction: if narrow {
                FlexDirection::ColumnReverse
            } else {
                FlexDirection::Row
            },
            align_items: if narrow {
                AlignItems::FlexStart
            } else {
                AlignItems::Center
            },
            row_gap: px(STACK_COLUMN_GAP_PX),
            ..period.clone()
        };
        period.set_if_neq(fitted);
    }
    let fitted = Node {
        width: px(width),
        right: px(right),
        top: px(top),
        max_height: px((bottom - top).max(0.)),
        ..stack.clone()
    };
    stack.set_if_neq(fitted);
}

#[derive(Component)]
pub(super) struct AlertTray;

// Discount tall slots too narrow to fit the labels without extra wrapping.
fn alert_capacity(rect: Rect) -> f32 {
    rect.width() * rect.height().min(rect.width())
}

/// Sweep from the tray up to each possible top edge. A window that ends above
/// that edge no longer restricts the row (notably the Docket's controls).
fn alert_space(view: Vec2, bottom: f32, obstacles: &[Rect]) -> Option<Rect> {
    let edge = widgets::PANEL_MARGIN_PX;
    let minimum = ACTION_HEIGHT_PX + BAR_FRAME_PX;
    let mut best = None;
    let mut area = 0.;
    let floor = super::BELOW_TOP_ROW_PX;
    let tops = std::iter::once(floor).chain(obstacles.iter().map(|r| r.max.y.max(floor)));
    for top in tops {
        if bottom - top < minimum {
            continue;
        }
        let mut left = edge;
        let right = view.x - edge;
        let walls = obstacles
            .iter()
            .filter(|r| r.min.y < bottom && r.max.y > top)
            .map(|r| (r.min.x.min(right), r.max.x));
        for (end, next) in walls.chain(std::iter::once((right, right))) {
            let width = end - left;
            let slot = Rect::new(left, top, end, bottom);
            let available = alert_capacity(slot);
            if width >= minimum && available > area {
                best = Some(slot);
                area = available;
            }
            left = left.max(next);
        }
    }
    best
}

type AlertNeighbours<'w, 's> = Query<
    'w,
    's,
    (
        &'static ComputedNode,
        &'static UiGlobalTransform,
        Option<&'static widgets::RoomBeside>,
        &'static Visibility,
        &'static Draggable,
    ),
    Without<hud_alerts::AlertsBar>,
>;

pub(super) fn fit_alerts(
    state: super::ui_toggle::WindowsInFull,
    windows: AlertNeighbours,
    news: Query<(&ComputedNode, &UiGlobalTransform), With<NewsSlot>>,
    edges: Res<widgets::HudEdges>,
    notices: Notices,
    mut bars: Query<(
        &ComputedUiRenderTargetInfo,
        &mut widgets::DragBounds,
        &WheelTravel,
        &mut BarFit,
        &mut Node,
    )>,
) {
    let Ok((target, mut bounds, travel, mut fit, mut bar)) = bars.single_mut() else {
        return;
    };
    let view = target.logical_size();
    let bottom = edges.bottom.max(widgets::PANEL_MARGIN_PX);
    let news = news.iter().filter(|(node, _)| !node.is_empty());
    let news = news.map(|(node, transform)| widgets::ui_rect(node, transform));
    let mut obstacles: Vec<_> = edges.clock.into_iter().chain(news).collect();
    for (node, transform, room, visibility, window) in &windows {
        if state.hidden(*window) || *visibility == Visibility::Hidden || node.is_empty() {
            continue;
        }
        let frame = widgets::ui_rect(node, transform);
        obstacles.push(frame);
        if let Some(room) = room.filter(|r| r.0 > 0.) {
            let start = Vec2::new(frame.max.x, frame.min.y);
            obstacles.push(Rect::from_corners(start, start + room.extent()));
        }
    }
    obstacles.sort_by(|a, b| a.min.x.total_cmp(&b.min.x));
    // A row above a window can fit more text than a narrow slot beside it.
    let floor = view.y - bottom;
    let space = obstacles
        .iter()
        .map(|r| r.min.y)
        .filter(|&y| y < floor)
        .chain(std::iter::once(floor))
        .filter_map(|y| alert_space(view, y, &obstacles))
        .max_by(|a, b| alert_capacity(*a).total_cmp(&alert_capacity(*b)));
    let Some(space) = space else {
        // A full-screen window can leave no clickable space. The notification stays visible.
        if bar.display != Display::None {
            bar.display = Display::None;
        }
        return;
    };
    bounds.0 = space;
    let place = BarPlace::in_space(&notices.sizes(), space, view.x / 2., travel.stop());
    fit.set_if_neq(place.fit);
    let mut fitted = Node {
        display: Display::Flex,
        max_width: px(place.width_px),
        max_height: px(space.height()),
        flex_direction: place.fit.direction(),
        ..bar.clone()
    };
    if bar.bottom != Val::Auto {
        fitted.left = px(place.centre_px);
        fitted.bottom = px(view.y - space.max.y);
    }
    bar.set_if_neq(fitted);
}

/// The stack row's six labels; each carries exactly one of the column markers.
/// The stack row's six text columns, one filtered query each, so no other text is touched.
type StackLines = (
    Query<'static, 'static, &'static mut Text, With<StackArea>>,
    Query<'static, 'static, &'static mut Text, With<StackName>>,
    Query<'static, 'static, &'static mut Text, With<StackDays>>,
    Query<'static, 'static, &'static mut Text, With<StackHolders>>,
    Query<'static, 'static, &'static mut Text, With<StackYou>>,
    Query<'static, 'static, &'static mut Text, With<StackRider>>,
);

fn sync_stack_lines(state: Res<HudState>, mut lines: ParamSet<StackLines>) {
    let row = state.0.as_ref().and_then(|model| model.stack.as_ref());
    let (area, name, days, holders, you, rider) = row.map_or(("", "", "", "", "", ""), |row| {
        (
            row.area_name.as_str(),
            row.name.as_str(),
            row.days.as_str(),
            row.holders.as_str(),
            row.you.as_str(),
            row.rider.as_str(),
        )
    });
    sync_text(area, &mut lines.p0());
    sync_text(name, &mut lines.p1());
    sync_text(days, &mut lines.p2());
    sync_text(holders, &mut lines.p3());
    sync_text(you, &mut lines.p4());
    sync_text(rider, &mut lines.p5());
}

fn sync_stack_bar(
    state: Res<HudState>,
    tracks: Query<(&StackBar, &Children)>,
    mut nodes: Query<&mut Node>,
    mut fills: Query<&mut BackgroundColor>,
) {
    let Some(row) = state.0.as_ref().and_then(|model| model.stack.as_ref()) else {
        return;
    };
    let width = widgets::bar_width(row.lit_pm, STACK_BAR_PX);
    let ink = area_ink(row.area);
    for (_, children) in &tracks {
        let Some(fill) = children.first().copied() else {
            continue;
        };
        if let Ok(mut node) = nodes.get_mut(fill)
            && node.width != Val::Px(width)
        {
            node.width = Val::Px(width);
        }
        if let Ok(mut background) = fills.get_mut(fill)
            && background.0 != ink
        {
            background.0 = ink;
        }
    }
}

fn sync_stack_swatch(
    state: Res<HudState>,
    mut swatches: Query<&mut BackgroundColor, With<StackSwatch>>,
) {
    let Some(row) = state.0.as_ref().and_then(|model| model.stack.as_ref()) else {
        return;
    };
    let ink = area_ink(row.area);
    for mut background in &mut swatches {
        if background.0 != ink {
            background.0 = ink;
        }
    }
}

/// An empty stack is no panel at all: its title alone would head an empty box.
fn hide_stack_panel(state: Res<HudState>, mut panels: Query<&mut Visibility, With<StackPanel>>) {
    let target = stack_visibility(&state);
    for mut visibility in &mut panels {
        visibility.set_if_neq(target);
    }
}

fn hide_stack_row(state: Res<HudState>, mut rows: Query<&mut Visibility, With<StackRowButton>>) {
    let target = stack_visibility(&state);
    for mut visibility in &mut rows {
        visibility.set_if_neq(target);
    }
}

fn keep_stack_hit_radius(mut rows: Query<&mut Node, (With<StackRowButton>, Changed<Node>)>) {
    // Applying a skin copies the face's radius to its hit target. The stack keeps its
    // original rounded click area while the card face uses the shared panel radius.
    for mut row in &mut rows {
        if row.border_radius != stack_hit_radius() {
            row.border_radius = stack_hit_radius();
        }
    }
}

fn stack_visibility(state: &HudState) -> Visibility {
    if state.0.as_ref().is_some_and(|model| model.stack.is_some()) {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    }
}

fn flash_stack_row(
    state: Res<HudState>,
    time: Res<Time<Real>>,
    mut rows: Query<&mut BackgroundColor, With<StackFlash>>,
) {
    let Some(row) = state.0.as_ref().and_then(|model| model.stack.as_ref()) else {
        return;
    };
    let ink = if !row.flashing {
        Color::NONE
    } else if flash_is_lit(time.elapsed()) {
        area_ink(row.area)
    } else {
        UiTheme::PANEL_BG
    };
    for mut background in &mut rows {
        if background.0 != ink {
            background.0 = ink;
        }
    }
}

/// The lit half of the flash alternates every `FLASH_PERIOD_MS` of real time.
fn flash_is_lit(elapsed: Duration) -> bool {
    !(elapsed.as_millis() / u128::from(FLASH_PERIOD_MS)).is_multiple_of(2)
}

fn fly_on_row_activate(_activate: On<Activate>, state: Res<HudState>, mut queue: ResMut<FlyQueue>) {
    let Some(row) = state.0.as_ref().and_then(|model| model.stack.as_ref()) else {
        return;
    };
    queue.stops.clear();
    queue.stops.push_back(row.lamp_place);
    queue.stops.push_back(row.use_place);
    queue.next_in_ms = 0;
}

fn advance_fly_queue(
    time: Res<Time<Real>>,
    look: Res<HomeLook>,
    mut queue: ResMut<FlyQueue>,
    mut looks: MessageWriter<LookAt>,
) {
    let Some(&stop) = queue.stops.front() else {
        return;
    };
    if queue.next_in_ms > 0 {
        queue.next_in_ms = queue.next_in_ms.saturating_sub(frame_ms(time.delta()));
        if queue.next_in_ms > 0 {
            return;
        }
    }
    queue.stops.pop_front();
    queue.next_in_ms = if queue.stops.is_empty() {
        0
    } else {
        FLY_HOLD_MS
    };
    fly(&look.table, stop, &mut looks);
}

fn frame_ms(delta: Duration) -> u32 {
    u32::try_from(delta.as_millis()).unwrap_or(u32::MAX)
}

/// An area's UiTheme colour (owner call V2 16.1 #5): the stack row's swatch and the use
/// prop's ribbon.
pub(super) fn area_ink(area: Area) -> Color {
    match area {
        Area::War => UiTheme::WAR,
        Area::Science => UiTheme::SCIENCE,
        Area::Planet => UiTheme::PLANET,
        Area::People => UiTheme::PEOPLE,
        Area::Horizon => UiTheme::HORIZON,
        Area::Common => UiTheme::NEUTRAL,
    }
}

pub(super) fn sync_text<C: Component>(line: &str, labels: &mut Query<&mut Text, With<C>>) {
    for mut label in labels.iter_mut() {
        write_text(&mut label, line);
    }
}

/// Compares through `Deref` and writes only on a difference, so an unchanged label is not
/// flagged `Changed<Text>` and re-measured every frame.
pub(super) fn write_text(text: &mut Mut<Text>, line: &str) {
    if text.0 != line {
        line.clone_into(&mut text.0);
    }
}

#[cfg(test)]
/// The alerts of the Weighing gate on day 16, newest first (`home-call-gate.png`).
pub(super) const GATE_ALERTS: [&str; super::hud_model::MAX_ALERTS] = [
    "The Weighing waits for its result, day 16",
    "The Weighing is called, day 15",
    "Bench 1 is free, day 10",
    "Tender card open at the Vault, day 10",
    "Long Count done, day 10",
];

#[cfg(test)]
mod tests {
    use std::{mem, time::Duration};

    use af_home::{
        command::{HomeCommand, HomeEvent, HomeRefusal},
        data::HomeData,
        docket::{CovenantView, projected_end, trial_day},
        ids::{BenchId, PlotId},
        ledger::{Bench, DiscoveryState, Job, Project},
        measures::cause_of,
        rate::{FIXED_STEPS_PER_HOME_TICK, HomeRate, HomeSpeed},
        sim::HomeSetup,
        testkit::{Staged, act, month_after, play_a_month, refusal, run_to_tick, staged, state_of},
        time::{TICKS_PER_DAY, dawn_of, dusk_of},
    };
    use af_sim::{fixed::AETHER60_PER_AETHER, ids::Faction};
    use bevy::{
        camera::{CameraProjection, NormalizedRenderTarget, RenderTarget},
        input::ButtonState,
        picking::{
            backend::HitData,
            events::{Pointer, PointerClick},
            hover::Hovered,
            pointer::{Location, PointerButton, PointerId},
        },
        text::FontSize,
        time::TimeUpdateStrategy,
        ui::IsDefaultUiCamera,
        ui_widgets::Activate,
    };

    use super::*;
    use crate::{
        home::{
            covenant_scene::say_homes::{after_the_say, staged_save},
            driver::{HomeEventMsg, HomeReplay},
            home_app_mounting, home_app_with,
            hud_alerts::{
                AlertButton, AlertText, BoardFixedLine, HomeAlerts, SelBenchDays, SelDetail,
                SelDue, SelTitle,
            },
            hud_format::{signed, thousands, whole_aether},
            hud_model::{Alert, AlertKind, Alerts, MAX_ALERTS, stack_row_of},
            layout::{builtin_table, table_orbit},
            live_home_app,
            scene::{LampPlate, add_sealed_case, box_size, grounded_box, map_point},
            text::{away_line, field_name, use_object_name},
            texts,
        },
        tests::{FRAME, Scratch, base_app, key, launch_app_with},
        ui_theme::{CONTROL_LABEL_PADDING, add_ui_theme},
        widgets::{
            add_widgets,
            ui_fixtures::{
                SCREEN, add_ui_layout, drag, header_of, load_theme_fonts, open_the_screen,
                point_at, rect_on_screen, resize_view, window_named,
            },
        },
    };

    #[derive(Component)]
    struct TestScene;

    #[derive(Resource)]
    struct TestHome {
        sim: HomeSim,
        outbox: Vec<HomeAction>,
    }

    impl TestHome {
        fn new() -> Self {
            let setup = HomeSetup::first_month(1);
            Self {
                sim: HomeSim::new(HomeData::builtin().unwrap(), &setup, None).unwrap(),
                outbox: Vec::new(),
            }
        }

        fn step(&mut self) -> Vec<HomeCommand> {
            let tick = self.sim.tick();
            let commands: Vec<_> = mem::take(&mut self.outbox)
                .into_iter()
                .map(|action| HomeCommand { tick, action })
                .collect();
            self.sim.step(&commands);
            assert!(
                self.sim
                    .events()
                    .iter()
                    .all(|event| !matches!(event, HomeEvent::Refused { .. }))
            );
            commands
        }
    }

    fn theme(test: &str) -> UiTheme {
        let scratch = Scratch::new(test);
        let mut app = base_app(&scratch, &[]);
        add_ui_theme(&mut app);
        app.update();
        app.world_mut().remove_resource::<UiTheme>().unwrap()
    }

    fn card_app(test: &str) -> App {
        let mut app = App::new();
        app.insert_resource(theme(test))
            .insert_resource(TestHome::new());
        let text = HomeText::builtin().unwrap();
        app.add_systems(
            Update,
            move |mut commands: Commands,
                  theme: Res<UiTheme>,
                  home: Res<TestHome>,
                  cards: Query<Entity, With<StartCardPlaceholder>>| {
                if let Some(begin) =
                    sync_start_card(&mut commands, &theme, &text, &home.sim, &cards, TestScene)
                {
                    commands.entity(begin).observe(
                        |_: On<PointerClick>, mut home: ResMut<TestHome>| {
                            let home = &mut *home;
                            dismiss_start_card(&home.sim.ledger().prompts, &mut home.outbox);
                        },
                    );
                }
            },
        );
        app
    }

    fn click(app: &mut App, entity: Entity) {
        app.world_mut().trigger(PointerClick {
            entity,
            pointer: Pointer::new(
                PointerId::Mouse,
                Location {
                    target: NormalizedRenderTarget::None {
                        width: 0,
                        height: 0,
                    },
                    position: Vec2::ZERO,
                },
            ),
            button: PointerButton::Primary,
            hit: HitData::new(Entity::PLACEHOLDER, 0.0, None, None),
            duration: Duration::ZERO,
            count: 1,
        });
    }

    fn press_enter(app: &mut App) -> bool {
        let mut keys = ButtonInput::default();
        keys.press(KeyCode::Enter);
        let home = &mut *app.world_mut().resource_mut::<TestHome>();
        enter_begins(&keys, &home.sim.ledger().prompts, &mut home.outbox)
    }

    #[test]
    fn begin_queues_once_before_the_step_and_ignores_stale_input_after_it() {
        let dismiss = HomeAction::Dismiss(Prompt::StartCard);
        for (enter_first, name) in [(true, "home-hud-enter"), (false, "home-hud-click")] {
            let mut app = card_app(name);
            app.update();
            assert!(!press_enter(&mut app));
            let world = app.world_mut();
            let mut cards = world.query_filtered::<Entity, With<StartCardPlaceholder>>();
            assert_eq!(cards.iter(world).count(), 0);

            world.resource_mut::<TestHome>().step();
            app.update();
            let world = app.world_mut();
            let mut buttons = world.query_filtered::<Entity, With<PlaceholderBegin>>();
            let begin = buttons.single(world).unwrap();

            if enter_first {
                assert!(press_enter(&mut app));
            }
            click(&mut app, begin);
            assert!(!press_enter(&mut app));
            app.update();
            click(&mut app, begin);
            assert!(!press_enter(&mut app));
            assert_eq!(
                app.world().resource::<TestHome>().outbox.as_slice(),
                std::slice::from_ref(&dismiss)
            );
            assert_eq!(cards.iter(app.world()).count(), 1);
            assert_eq!(buttons.single(app.world()).unwrap(), begin);

            // The driver applies the dismiss before the HUD syncs.
            let mut home = app.world_mut().resource_mut::<TestHome>();
            assert_eq!(
                home.step(),
                [HomeCommand {
                    tick: 1,
                    action: dismiss.clone(),
                }]
            );
            assert!(home.sim.ledger().prompts.is_empty());
            assert_eq!(home.sim.tick(), 2);

            assert_eq!(buttons.single(app.world()).unwrap(), begin);
            click(&mut app, begin);
            assert!(!press_enter(&mut app));
            assert!(app.world().resource::<TestHome>().outbox.is_empty());

            app.update();
            assert_eq!(cards.iter(app.world()).count(), 0);
            assert_eq!(buttons.iter(app.world()).count(), 0);
        }
    }

    #[test]
    fn the_clock_turns_to_day_2_after_240_home_ticks_and_reads_paused_when_paused() {
        let text = HomeText::builtin().unwrap();
        let mut home = TestHome::new();
        assert_eq!(
            clock_line(&text, &home.sim, HomeSpeed::One),
            "Year 340, Month 1, day 1, Dawn, 1x"
        );

        home.step();
        assert!(dismiss_start_card(
            &home.sim.ledger().prompts,
            &mut home.outbox
        ));
        for _ in 1..239 {
            home.step();
        }
        assert_eq!(home.sim.tick(), 239);
        assert_eq!(
            clock_line(&text, &home.sim, HomeSpeed::One),
            "Year 340, Month 1, day 1, Night, 1x"
        );
        home.step();
        assert_eq!(home.sim.tick(), 240);
        assert_eq!(
            clock_line(&text, &home.sim, HomeSpeed::One),
            "Year 340, Month 1, day 2, Dawn, 1x"
        );

        let mut rate = HomeRate::new(home.sim.data().clock.fast_multiplier);
        for _ in 0..FIXED_STEPS_PER_HOME_TICK {
            for _ in 0..rate.advance(HomeSpeed::Paused) {
                home.step();
            }
        }
        assert_eq!(home.sim.tick(), 240);
        assert_eq!(
            clock_line(&text, &home.sim, HomeSpeed::Paused),
            "Year 340, Month 1, day 2, Dawn, Paused"
        );
    }

    #[test]
    fn the_date_panel_updates_one_primary_mono_label_at_top_centre() {
        let theme = theme("home-hud-date");
        let mut app = App::new();
        let world = app.world_mut();
        let initial_line = "Year 340, Month 1, day 1, Dawn, 1x";
        let panel = world.spawn(date_panel(&theme, initial_line)).id();
        let node = world.get::<Node>(panel).unwrap();
        assert_eq!(node.position_type, PositionType::Absolute);
        assert_eq!(node.left, Val::Percent(50.0));
        assert_eq!(node.top, Val::Px(widgets::PANEL_MARGIN_PX));
        assert_eq!(
            world.get::<UiTransform>(panel).unwrap().translation.x,
            Val::Percent(-50.0)
        );

        let date = world
            .query_filtered::<Entity, With<DateText>>()
            .single(world)
            .unwrap();
        assert!(world.get::<HomeHud>(panel).is_some());
        assert!(world.get::<HomeHud>(date).is_some());
        assert_eq!(world.get::<ChildOf>(date).unwrap().parent(), panel);
        assert_eq!(world.get::<Text>(date).unwrap().0, initial_line);
        assert_eq!(
            world.get::<TextColor>(date).unwrap().0,
            UiTheme::PRIMARY_TEXT
        );
        let font = world.get::<TextFont>(date).unwrap();
        assert_eq!(
            font.font,
            theme.font(UiFont::Mono, UiTheme::HUD_TEXT_PX).font
        );
        assert_eq!(font.font_size, FontSize::Px(UiTheme::HUD_TEXT_PX));

        let paused_line = "Year 340, Month 1, day 2, Dawn, Paused";
        app.add_systems(
            Update,
            move |mut dates: Query<&mut Text, With<DateText>>| {
                sync_date_text(paused_line, &mut dates);
            },
        );
        app.update();
        assert_eq!(app.world().get::<Text>(date).unwrap().0, paused_line);
    }

    #[test]
    fn the_start_card_has_an_elevated_centred_panel_and_a_padded_begin() {
        let text = HomeText::builtin().unwrap();
        let mut app = card_app("home-hud-card");
        app.world_mut().resource_mut::<TestHome>().step();
        app.update();
        let world = app.world_mut();
        let card = world
            .query_filtered::<Entity, With<StartCardPlaceholder>>()
            .single(world)
            .unwrap();
        assert!(world.get::<TestScene>(card).is_some());
        let node = world.get::<Node>(card).unwrap();
        assert_eq!(node.position_type, PositionType::Absolute);
        assert_eq!(
            (node.left, node.top),
            (Val::Percent(50.0), Val::Percent(50.0))
        );
        let shift = world.get::<UiTransform>(card).unwrap().translation;
        assert_eq!(
            (shift.x, shift.y),
            (Val::Percent(-50.0), Val::Percent(-50.0))
        );
        assert!(world.get::<BoxShadow>(card).is_some());

        let children = world.get::<Children>(card).unwrap();
        assert_eq!(children.len(), 2);
        let (words, begin) = (children[0], children[1]);
        assert_eq!(
            world.get::<Text>(words).unwrap().0,
            "A new Month begins at the Table."
        );
        assert!(world.get::<PlaceholderBegin>(begin).is_some());
        assert!(world.get::<Button>(begin).is_some());
        assert_ne!(world.get::<Pickable>(begin), Some(&Pickable::IGNORE));
        let face = world.get::<Children>(begin).unwrap()[0];
        assert_eq!(
            world.get::<Node>(face).unwrap().padding,
            CONTROL_LABEL_PADDING
        );
        let label = world.get::<Children>(face).unwrap()[0];
        assert_eq!(
            world.get::<Text>(label).unwrap().0,
            text.line("placeholder.begin")
        );
    }

    #[test]
    fn the_purse_and_board_show_the_shelf_day_eight_numbers() {
        let mut app = home_app_with(staged(Staged::ShelfDayEight));
        app.update();
        app.update();
        assert_eq!(texts::<PurseAether>(&mut app), ["215"]);
        assert_eq!(
            texts::<PurseHeadroom>(&mut app),
            ["Headroom 200, holding 20 LP"]
        );
        assert_eq!(texts::<BoardValue>(&mut app).len(), 3); // R41: three measures only
        assert!(texts::<BoardCause>(&mut app).contains(&"Garden shelf +1, day 5".to_string()));
    }

    #[test]
    fn the_board_has_no_line_under_its_measures_before_a_mark() {
        let mut app = home_app_with(staged(Staged::ShelfDayEight));
        app.update();
        assert!(texts::<BoardLine>(&mut app).is_empty());
    }

    #[test]
    fn the_board_draws_tide_tables_posted_under_its_measures_after_a_people_say() {
        let mut app = home_app_with(staged(Staged::SayPeople));
        app.update();
        assert_eq!(texts::<BoardLine>(&mut app), ["Tide tables: posted"]);
        assert_eq!(texts::<BoardValue>(&mut app).len(), 3);
    }

    #[test]
    fn the_stack_row_and_lamp_follow_the_ledger_each_dawn() {
        // R23, R36: People's Say won, dismissed, then one ring burns at the dawn of day 17.
        let mut sim = staged_save("say_people_win");
        assert_eq!(
            refusal(&act(&mut sim, HomeAction::Dismiss(Prompt::Say))),
            None
        );
        let mut app = home_app_with(sim);
        app.update();
        assert_eq!(texts::<StackDays>(&mut app), ["30 days left"]);
        assert_eq!(lamp_lit(&app), 30);

        run_to_tick(
            &mut app.world_mut().resource_mut::<HomeGame>().sim,
            dawn_of(17) + 1,
        );
        app.update();
        assert_eq!(texts::<StackDays>(&mut app), ["29 days left"]);
        assert_eq!(lamp_lit(&app), 29);
    }

    /// The lamp's lit segments as the HUD model hands them to the lamp.
    fn lamp_lit(app: &App) -> u16 {
        let model = app.world().resource::<HudState>().0.as_ref();
        model.expect("Home has a HUD model").lamp.lit
    }

    #[test]
    fn the_purse_follows_the_sim_after_a_dusk() {
        let mut app = home_app_with(staged(Staged::DayOneWork));
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;
        *app.world_mut().resource_mut::<TimeUpdateStrategy>() =
            TimeUpdateStrategy::ManualDuration(Duration::from_millis(250));
        let dusk = dusk_of(1);
        for _ in 0..=TICKS_PER_DAY {
            if app.world().resource::<HomeGame>().sim.tick() > dusk {
                break;
            }
            app.update();
        }

        let tick = app.world().resource::<HomeGame>().sim.tick();
        let aether = whole_aether(app.world().resource::<HomeGame>().sim.ledger().aether);
        assert!(tick > dusk);
        assert_eq!(aether, 215); // V2 L1536: 200 at dawn plus the day's 15
        assert_eq!(texts::<PurseAether>(&mut app), [aether.to_string()]);
    }

    #[test]
    fn every_home_hud_node_is_marked_and_only_headers_and_buttons_take_the_pointer() {
        let mut app = home_app_with(staged(Staged::DayOneWork));
        app.update();
        let world = app.world_mut();
        let marked: Vec<Entity> = world
            .query_filtered::<Entity, With<HomeHud>>()
            .iter(world)
            .collect();
        assert!(marked.len() > 5, "the five surfaces have nodes");

        let mut roots: Vec<Entity> = marked
            .iter()
            .copied()
            .filter(|entity| world.get::<ChildOf>(*entity).is_none())
            .collect();
        roots.sort_unstable();
        assert_eq!(
            roots.len(),
            6,
            "the date line, the purse, the board, the Docket, the stack and the refusal notice"
        );

        let mut stack = roots;
        let mut seen = 0;
        while let Some(entity) = stack.pop() {
            seen += 1;
            assert!(
                world.get::<HomeHud>(entity).is_some(),
                "{entity:?} is marked"
            );
            if world.get::<Button>(entity).is_none() {
                let wanted = if world.get::<WindowHeader>(entity).is_some()
                    || world.get::<bevy::ui_widgets::ScrollArea>(entity).is_some()
                {
                    Pickable::default()
                } else {
                    Pickable::IGNORE
                };
                assert_eq!(
                    world.get::<Pickable>(entity),
                    Some(&wanted),
                    "only a window's header takes the pointer, not {entity:?}"
                );
            }
            if let Some(children) = world.get::<Children>(entity) {
                // A shared widget's own nodes (the bar's fill, a button's face) are not the HUD's.
                stack.extend(
                    children
                        .iter()
                        .filter(|child| world.get::<HomeHud>(*child).is_some()),
                );
            }
        }
        assert_eq!(
            seen,
            marked.len(),
            "every HUD node hangs under the five surfaces"
        );
    }

    fn label_of(app: &mut App, day: Day) -> String {
        let world = app.world_mut();
        let mut labels = world.query::<(&DocketLabel, &Text)>();
        labels
            .iter(world)
            .find(|(label, _)| label.0 == day)
            .map(|(_, text)| text.0.clone())
            .unwrap_or_default()
    }

    fn peg_is_outlined(app: &mut App, day: Day) -> bool {
        let world = app.world_mut();
        let mut pegs = world.query::<(&DocketPeg, &Outline)>();
        pegs.iter(world).any(|(peg, _)| peg.0 == day)
    }

    #[test]
    fn the_strip_has_45_pegs_and_marks_today() {
        let mut app = home_app_with(staged(Staged::DayOneWork));
        app.update();
        app.update();
        assert_eq!(texts::<DocketDayNumber>(&mut app).len(), 45);
        assert_eq!(texts::<DocketDays>(&mut app), ["45 days"]);
        assert_eq!(label_of(&mut app, 5), "Trial: Bench 1");
        assert_eq!(label_of(&mut app, 10), "Bench 1: job done");
        assert!(peg_is_outlined(&mut app, 1));
        assert!(!peg_is_outlined(&mut app, 2));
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

    /// The HUD alone, with no driver: the stack row reads the model the test hands `HudState`.
    fn stack_app(scratch: &Scratch, rings_left: u16) -> App {
        let mut app = base_app(scratch, &[]);
        crate::home::input::isolate_walk_events(&mut app);
        add_ui_theme(&mut app);
        let layout = builtin_table();
        let text = HomeText::builtin().unwrap();
        let data = HomeData::builtin().unwrap();
        let mut model = hud_model(
            &staged(Staged::DayOneWork),
            &text,
            &layout,
            &HomeSelection::default(),
        );
        model.stack = Some(stack_row_of(&covenant(rings_left), &data, &text, &layout));
        app.insert_state(AppState::Loading)
            .insert_resource(HomeLook {
                table: layout,
                text,
            })
            .insert_resource(HudState(Some(model)));
        // `show_refusals` reads it; the driver registers it in the game.
        app.add_message::<HomeEventMsg>();
        add_hud(&mut app);
        app.update();
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Home);
        app.update();
        app
    }

    fn row_entity(app: &mut App) -> Entity {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<StackRowButton>>()
            .single(world)
            .unwrap()
    }

    fn flash_color(app: &mut App) -> Color {
        let flash = sole::<StackFlash>(app);
        app.world().get::<BackgroundColor>(flash).unwrap().0
    }

    #[test]
    fn only_the_stack_face_lifts_and_reduced_motion_snaps_to_the_same_height() {
        use crate::ui_feedback::{
            ReduceMotion,
            fixtures::{rest_on, step, ui_app},
        };

        let scratch = Scratch::new("home-stack-lift");
        let mut app = ui_app(&scratch, &[], false);
        let row = app
            .world_mut()
            .resource_scope(|world, theme: Mut<UiTheme>| {
                world.spawn(stack_row_bundle(&theme)).id()
            });
        step(&mut app, 0);
        let world = app.world();
        let children = world.get::<Children>(row).unwrap();
        assert_eq!(children.len(), 1);
        let face = children[0];
        assert!(world.get::<LiftVisual>(face).is_some());
        assert!(world.get::<Button>(row).is_some());
        assert_ne!(world.get::<Pickable>(row), Some(&Pickable::IGNORE));
        for entity in subtree(world, face) {
            assert_eq!(world.get::<Pickable>(entity), Some(&Pickable::IGNORE));
        }
        let check = |app: &App, y| {
            let world = app.world();
            assert_eq!(world.get::<UiTransform>(row), Some(&UiTransform::IDENTITY));
            assert_eq!(world.get::<UiTransform>(face).unwrap().translation.y, px(y));
        };
        check(&app, 0);
        rest_on(&mut app, Some(row));
        check(&app, 0);
        step(&mut app, 120);
        check(&app, -3);
        let hover = surface(&card_spec(true, false), &mut Node::default());
        assert_eq!(app.world().get::<BoxShadow>(face), Some(&hover.shadow));

        app.world_mut().resource_mut::<ReduceMotion>().setting = true;
        rest_on(&mut app, None);
        check(&app, 0);
        rest_on(&mut app, Some(row));
        check(&app, -3);
    }

    #[test]
    fn the_stack_hit_corner_survives_the_rest_and_hover_skins() {
        let mut app = home_app_mounting(staged_save("say_people_win"), |app| {
            add_ui_layout(app);
            add_hud(app);
            crate::ui_feedback::add_ui_feedback(app, &crate::args::parse(&[]).unwrap());
        });
        let screen = open_the_screen(&mut app);
        load_theme_fonts(&mut app);
        settle_layout(&mut app);

        let row = row_entity(&mut app);
        let face = app.world().get::<Children>(row).unwrap()[0];
        let bounds = screen_rect(app.world(), row);
        // This lies inside the original 7 px curve and outside the face's 8 px curve.
        let corner = bounds.min + Vec2::new(1.0, 4.0);
        let check_corner = |app: &App| {
            let world = app.world();
            let hit_node = world.get::<ComputedNode>(row).unwrap();
            let hit_transform = *world.get::<UiGlobalTransform>(row).unwrap();
            let face_node = world.get::<ComputedNode>(face).unwrap();
            assert_eq!(hit_node.border_radius().top_left, Vec2::splat(7.0));
            assert_eq!(face_node.border_radius().top_left, Vec2::splat(8.0));
            assert!(hit_node.contains_point(hit_transform, corner));
            assert_eq!(screen_rect(world, row), bounds);
        };
        check_corner(&app);
        point_at(&mut app, screen, corner);
        settle_layout(&mut app);
        assert!(app.world().get::<Hovered>(row).unwrap().get());
        let hover = surface(&card_spec(true, false), &mut Node::default());
        assert_eq!(app.world().get::<BoxShadow>(face), Some(&hover.shadow));
        check_corner(&app);
    }

    #[test]
    fn stack_updates_reuse_the_face_labels_swatch_and_bar() {
        let scratch = Scratch::new("home-stack-update");
        let mut app = stack_app(&scratch, 24);
        let row = row_entity(&mut app);
        let original = subtree(app.world(), row);
        let mut state = app.world_mut().resource_mut::<HudState>();
        let model = state.0.as_mut().unwrap().stack.as_mut().unwrap();
        model.area = Area::Science;
        model.area_name = "Science".into();
        model.days = "15 days left".into();
        model.lit_pm = 500;
        app.update();
        app.update();

        assert_eq!(row_entity(&mut app), row);
        assert_eq!(subtree(app.world(), row), original);
        assert_eq!(texts::<StackArea>(&mut app), ["Science"]);
        assert_eq!(texts::<StackDays>(&mut app), ["15 days left"]);
        let swatch = sole::<StackSwatch>(&mut app);
        let bar = sole::<StackBar>(&mut app);
        let world = app.world();
        let fill = world.get::<Children>(bar).unwrap()[0];
        assert_eq!(
            world.get::<Node>(fill).unwrap().width,
            px(STACK_BAR_PX / 2.0)
        );
        for entity in [swatch, fill] {
            assert_eq!(
                world.get::<BackgroundColor>(entity).unwrap().0,
                UiTheme::SCIENCE
            );
        }
    }

    #[test]
    fn a_stack_row_shows_its_columns_and_a_click_flies_to_the_lamp_then_the_use() {
        let scratch = Scratch::new("home-hud-stack");
        let mut app = stack_app(&scratch, 24);
        assert_eq!(texts::<StackName>(&mut app), ["Long Count: Season Board"]);
        assert_eq!(texts::<StackArea>(&mut app), ["People"]);
        assert_eq!(texts::<StackDays>(&mut app), ["24 days left"]);
        assert_eq!(texts::<StackHolders>(&mut app), ["Tidewardens (you)"]);
        assert_eq!(texts::<StackYou>(&mut app), ["Yours"]);
        assert_eq!(texts::<StackRider>(&mut app), [""]);

        let row = row_entity(&mut app);
        assert_eq!(
            app.world().get::<Visibility>(row),
            Some(&Visibility::Inherited)
        );
        let layout = builtin_table();
        app.world_mut().trigger(Activate { entity: row });
        let mut cursor = app.world().resource::<Messages<LookAt>>().get_cursor();
        app.update();
        let lamp = fly_to(&layout, Place::CovenantLamp);
        let mut looks = cursor.read(app.world().resource::<Messages<LookAt>>());
        let first = looks.next().expect("the first stop flies at once");
        assert_eq!(
            [first.x_m, first.y_m, first.distance_m],
            [lamp.x_m, lamp.y_m, lamp.distance_m]
        );
        assert!(looks.next().is_none());
        assert_eq!(fly_line(Place::CovenantLamp), "Home fly to covenant_lamp");

        let hold = FLY_HOLD_MS / u32::try_from(FRAME.as_millis()).unwrap();
        for _ in 0..hold - 1 {
            app.update();
            assert_eq!(
                cursor
                    .read(app.world().resource::<Messages<LookAt>>())
                    .count(),
                0
            );
        }
        app.update();
        let use_place = fly_to(&layout, Place::WeighHouse);
        let mut looks = cursor.read(app.world().resource::<Messages<LookAt>>());
        let second = looks.next().expect("the use follows the lamp");
        assert_eq!(
            [second.x_m, second.y_m, second.distance_m],
            [use_place.x_m, use_place.y_m, use_place.distance_m]
        );
        assert!(looks.next().is_none());
        assert_eq!(fly_line(Place::WeighHouse), "Home fly to weigh_house");
    }

    #[test]
    fn a_3_day_row_flashes_and_a_4_day_row_does_not() {
        let scratch = Scratch::new("home-hud-flash");
        for (rings_left, flashes) in [(3, true), (4, false)] {
            let mut app = stack_app(&scratch, rings_left);
            let before = flash_color(&mut app);
            let frames = FLASH_PERIOD_MS / u64::try_from(FRAME.as_millis()).unwrap();
            for _ in 0..frames {
                app.update();
            }
            let after = flash_color(&mut app);
            if flashes {
                assert_eq!([before, after], [UiTheme::PANEL_BG, UiTheme::PEOPLE]);
            } else {
                assert_eq!([before, after], [Color::NONE; 2]);
            }
        }
    }

    #[test]
    fn with_no_covenant_the_row_is_hidden() {
        let mut app = home_app_with(staged(Staged::DayOneWork));
        app.update();
        app.update();
        let row = row_entity(&mut app);
        assert_eq!(
            app.world().get::<Visibility>(row),
            Some(&Visibility::Hidden)
        );
        let world = app.world_mut();
        let mut all = world.query::<&Text>();
        assert!(all.iter(world).any(|text| text.0 == "Covenants"));
    }

    fn sole<C: Component>(app: &mut App) -> Entity {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<C>>()
            .single(world)
            .unwrap()
    }

    #[test]
    fn the_covenants_panel_shows_only_while_a_covenant_burns() {
        let mut before_the_say = home_app_with(staged(Staged::DayOneWork));
        before_the_say.update();
        let panel = sole::<StackPanel>(&mut before_the_say);
        assert_eq!(
            before_the_say.world().get::<Visibility>(panel),
            Some(&Visibility::Hidden),
            "no empty panel before any covenant"
        );

        let scratch = Scratch::new("home-hud-stack-panel");
        let mut app = stack_app(&scratch, 24);
        let panel = sole::<StackPanel>(&mut app);
        assert_eq!(
            app.world().get::<Visibility>(panel),
            Some(&Visibility::Inherited)
        );
        let mut state = app.world_mut().resource_mut::<HudState>();
        state.0.as_mut().unwrap().stack = None;
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(panel),
            Some(&Visibility::Hidden),
            "no empty panel once the lamp is out"
        );
    }

    /// The HUD over `sim`, laid out by Bevy's UI at `SCREEN` with the theme's own fonts.
    fn laid_out_hud(sim: HomeSim) -> App {
        let mut app = home_app_mounting(sim, |app| {
            add_ui_layout(app);
            add_hud(app);
        });
        app.world_mut().spawn((
            Camera2d,
            RenderTarget::None { size: SCREEN },
            IsDefaultUiCamera,
        ));
        load_theme_fonts(&mut app);
        settle_layout(&mut app);
        app
    }

    /// The alerts bar uses the previous layout of its neighbours.
    fn settle_layout(app: &mut App) {
        for _ in 0..3 {
            app.update();
        }
    }

    fn screen_rect(world: &World, entity: Entity) -> Rect {
        let size = world.get::<ComputedNode>(entity).unwrap().size();
        assert!(size.cmpgt(Vec2::ZERO).all(), "{entity} is laid out");
        let centre = world.get::<UiGlobalTransform>(entity).unwrap().translation;
        Rect::from_center_size(centre, size)
    }

    /// Where each Fallow island stands on the screen while V holds the Watch Stair view.
    fn fallow_islands_on_screen(table: &TableLayout) -> Vec<Rect> {
        let fallow = &table.fallow;
        let [spot_x, spot_south] = fallow.spot_m;
        let deck_alt = table.deck.top_alt_m as f32;
        let mut orbit = table_orbit(table);
        orbit.focus = map_point(fallow.spot_m, deck_alt).to_array();
        orbit.distance = fallow.view_distance_m as f32;
        let eye =
            Transform::from_translation(orbit.eye().into()).looking_at(orbit.focus.into(), Vec3::Y);
        let screen = SCREEN.as_vec2();
        let mut lens = PerspectiveProjection::default();
        lens.update(screen.x, screen.y);
        let clip_from_world = lens.get_clip_from_view() * eye.to_matrix().inverse();
        let on_screen = |point: Vec3| {
            let ndc = clip_from_world.project_point3(point);
            Vec2::new(1.0 + ndc.x, 1.0 - ndc.y) * 0.5 * screen
        };
        fallow
            .island_offsets_m
            .iter()
            .map(|&[east, south]| {
                let foot = map_point([spot_x + east, spot_south + south], deck_alt);
                let island = grounded_box(foot, box_size(fallow.island_size_m));
                unit_box_corners()
                    .map(|corner| on_screen(island.transform_point(corner)))
                    .fold(Rect::EMPTY, |rect, corner| rect.union_point(corner))
            })
            .collect()
    }

    fn unit_box_corners() -> impl Iterator<Item = Vec3> {
        let sides = [-0.5, 0.5];
        sides.into_iter().flat_map(move |x| {
            sides
                .into_iter()
                .flat_map(move |y| sides.map(|z| Vec3::new(x, y, z)))
        })
    }

    #[test]
    fn the_filled_covenants_panel_leaves_every_fallow_island_in_view() {
        let mut app = laid_out_hud(staged_save("say_people_win"));
        let panel = sole::<StackPanel>(&mut app);
        assert_eq!(
            app.world().get::<Visibility>(panel),
            Some(&Visibility::Inherited),
            "the covenant burns"
        );
        let panel = screen_rect(app.world(), panel);
        let islands = fallow_islands_on_screen(&builtin_table());
        assert_eq!(islands.len(), 7);
        for island in islands {
            assert!(
                panel.intersect(island).is_empty(),
                "the panel {panel:?} covers the island {island:?}"
            );
        }
    }

    #[test]
    fn the_widest_covenant_row_stays_inside_its_panel() {
        // Ironcrown holds the Say under Shorten, so the row names both holders, the player's mark
        // and the rider.
        let mut app = laid_out_hud(after_the_say("say_close_shorten"));
        assert_eq!(
            texts::<StackHolders>(&mut app),
            ["Ironcrown, Tidewardens (you)"]
        );
        assert_eq!(texts::<StackRider>(&mut app), ["Shorten"]);
        let panel = sole::<StackPanel>(&mut app);
        let row = row_entity(&mut app);
        let face = app.world().get::<Children>(row).unwrap()[0];
        assert_eq!(
            screen_rect(app.world(), row),
            screen_rect(app.world(), face)
        );
        assert_eq!(
            app.world().get::<Node>(face).unwrap().row_gap,
            px(STACK_GAP_PX)
        );
        let world = app.world();
        let bounds = screen_rect(world, panel);
        for node in subtree(world, panel) {
            if world.get::<Text>(node).is_none_or(|text| text.0.is_empty()) {
                continue;
            }
            let text = screen_rect(world, node);
            assert!(
                bounds.contains(text.min) && bounds.contains(text.max),
                "the text {text:?} leaves the panel {bounds:?}"
            );
        }
    }

    /// Lists alerts with these words, given newest first as the bar shows them.
    fn raise_alerts(app: &mut App, newest_first: &[&str]) {
        let mut alerts = app.world_mut().resource_mut::<HomeAlerts>();
        for &words in newest_first.iter().rev() {
            alerts.0.push(Alert {
                kind: AlertKind::Prompt,
                text: words.to_owned(),
                place: None,
                day: 16,
            });
        }
    }

    /// Each alert's button on the screen, newest first.
    fn alert_rects(app: &mut App) -> Vec<Rect> {
        let world = app.world_mut();
        let mut buttons: Vec<(usize, Entity)> = world
            .query::<(Entity, &AlertButton)>()
            .iter(world)
            .map(|(entity, button)| (button.0, entity))
            .collect();
        buttons.sort_unstable();
        let world: &World = world;
        buttons
            .into_iter()
            .map(|(_, entity)| screen_rect(world, entity))
            .collect()
    }

    #[test]
    fn day_25_covenants_scroll_inside_the_screen_below_the_board() {
        use crate::home::library::question_homes::after_the_proof;
        let (mut app, screen) = hud_on_screen(after_the_proof(af_cards::testkit::test_pack()));
        let panel = sole::<StackPanel>(&mut app);
        let row = row_entity(&mut app);
        let body = app.world().get::<ChildOf>(row).unwrap().parent();
        assert!(
            app.world()
                .get::<bevy::ui_widgets::ScrollArea>(body)
                .is_some()
        );
        for size in [SCREEN, UVec2::new(720, 400)] {
            resize_view(&mut app, screen, size, 1.);
            settle_layout(&mut app);
            let view = Rect::from_corners(Vec2::ZERO, size.as_vec2());
            let frame = rect_on_screen(&app, panel);
            let viewport = rect_on_screen(&app, body);
            assert!(view.contains(frame.min) && view.contains(frame.max));
            assert!(frame.contains(viewport.min) && frame.contains(viewport.max));
            assert!(!viewport.is_empty());
            if size != SCREEN {
                assert!(rect_on_screen(&app, row).height() > viewport.height());
                app.world_mut().get_mut::<ScrollPosition>(body).unwrap().y = 10000.;
                settle_layout(&mut app);
                assert!(rect_on_screen(&app, row).max.y <= viewport.max.y + 1.);
            }
        }
    }

    #[test]
    fn narrow_covenant_stacks_the_bar_and_date_inside_the_card() {
        let (mut app, screen) = hud_on_screen(after_the_say("say_close_shorten"));
        resize_view(&mut app, screen, UVec2::new(720, 400), 1.);
        app.world_mut().spawn((
            AlertTray,
            Node {
                position_type: PositionType::Absolute,
                left: px(220),
                bottom: px(widgets::PANEL_MARGIN_PX),
                width: px(480),
                height: px(2. * ACTION_HEIGHT_PX + ACTION_GAP_PX),
                ..default()
            },
        ));
        raise_alerts(&mut app, &["Alert"]);
        settle_layout(&mut app);
        let panel = sole::<StackPanel>(&mut app);
        assert_eq!(rect_on_screen(&app, panel).width(), 192.);
        let row = row_entity(&mut app);
        let card = rect_on_screen(&app, row);
        let [bar, days, holders] = [
            sole::<StackBar>(&mut app),
            sole::<StackDays>(&mut app),
            sole::<StackHolders>(&mut app),
        ]
        .map(|part| rect_on_screen(&app, part));
        for part in [bar, days, holders] {
            assert!(
                !part.is_empty() && card.contains(part.min) && card.contains(part.max),
                "{part:?} outside {card:?}"
            );
        }
        assert_eq!(bar.width(), STACK_BAR_PX);
        assert!(bar.max.y < days.min.y);
    }

    #[test]
    fn hud_actions_stand_clear_of_their_neighbours() {
        use crate::home::library::question_homes::after_the_proof;
        let (mut board, board_screen) =
            hud_on_screen(after_the_proof(af_cards::testkit::test_pack()));
        crate::home::ui_toggle::add_ui_toggle(&mut board);
        settle_layout(&mut board);
        let link = sole::<ProvedLineButton>(&mut board);
        let lines = sole::<BoardLines>(&mut board);
        let board_panel = sole::<BoardPanel>(&mut board);
        let stack = sole::<StackPanel>(&mut board);
        let words = board.world().get::<Children>(link).unwrap()[0];
        assert!(board.world().get::<bevy::text::Underline>(words).is_some());

        let (mut app, screen) = hud_on_screen(staged_save("say_people_win"));
        *app.world_mut().resource_mut::<HomeSelection>() = Picked::Bench(BenchId(0)).selection();
        settle_layout(&mut app);
        let panel = sole::<StackPanel>(&mut app);
        let title = header_of(&mut app, panel);
        let row = row_entity(&mut app);
        let due = sole::<SelDue>(&mut app);
        let stop = sole::<hud_alerts::StopButton>(&mut app);
        let fly = sole::<hud_alerts::FlyToButton>(&mut app);
        for size in [SCREEN, UVec2::new(720, 400)] {
            resize_view(&mut board, board_screen, size, 1.);
            settle_layout(&mut board);
            let hit = rect_on_screen(&board, link);
            if size == SCREEN {
                assert!(hit.contains(Vec2::new(1100., 222.)), "{hit:?}");
            }
            assert!(
                rect_on_screen(&board, stack).min.y - rect_on_screen(&board, board_panel).max.y
                    >= ACTION_GAP_PX
            );
            assert_eq!(
                hit.min.y - rect_on_screen(&board, lines).max.y,
                ACTION_GAP_PX
            );
            assert!(hit.height() >= ACTION_HEIGHT_PX);
            let text = rect_on_screen(&board, words);
            assert!(hit.contains(text.min) && hit.contains(text.max));

            resize_view(&mut app, screen, size, 1.);
            let rect = |entity| rect_on_screen(&app, entity);
            assert_eq!(rect(row).min.y - rect(title).max.y, ACTION_GAP_PX);
            assert_eq!(rect(stop).min.y - rect(due).max.y, ACTION_GAP_PX);
            assert_eq!(rect(fly).min.x - rect(stop).max.x, ACTION_GAP_PX);
            for button in [stop, fly] {
                assert_eq!(rect(button).height(), ACTION_HEIGHT_PX);
            }
        }
    }

    #[test]
    fn wrapped_alerts_keep_the_same_gap_on_both_axes() {
        let (mut app, screen) = hud_on_screen(staged_save("gate_planet"));
        raise_alerts(
            &mut app,
            &["One", "Two", GATE_ALERTS[0], GATE_ALERTS[1], GATE_ALERTS[3]],
        );
        for size in [SCREEN, UVec2::new(720, 400)] {
            resize_view(&mut app, screen, size, 1.);
            settle_layout(&mut app);
            let buttons = alert_rects(&mut app);
            assert_eq!(buttons.len(), MAX_ALERTS);
            assert_eq!(buttons[1].min.x - buttons[0].max.x, ACTION_GAP_PX);
            assert!(buttons.last().unwrap().min.y > buttons[0].max.y);
            for pair in buttons.windows(2) {
                let gap = pair[1].min - pair[0].max;
                assert_eq!(gap.max_element(), ACTION_GAP_PX);
            }
            assert!(buttons.iter().all(|hit| hit.height() == ACTION_HEIGHT_PX));
        }
    }

    #[test]
    fn a_full_alerts_bar_stays_in_the_window_and_clear_of_the_docket() {
        let mut app = laid_out_hud(staged_save("gate_planet"));
        raise_alerts(&mut app, &GATE_ALERTS);
        settle_layout(&mut app);

        let docket = sole::<DocketPanel>(&mut app);
        let docket = screen_rect(app.world(), docket);
        let window = Rect::from_corners(Vec2::ZERO, SCREEN.as_vec2());
        let alerts = alert_rects(&mut app);
        assert_eq!(alerts.len(), MAX_ALERTS);
        for alert in &alerts {
            assert!(
                window.contains(alert.min) && window.contains(alert.max),
                "the alert {alert:?} leaves the window"
            );
            assert!(
                alert.min.x > docket.max.x,
                "the alert {alert:?} covers the Docket {docket:?}"
            );
        }
        let newest = alerts[0];
        assert!(
            alerts[1..]
                .iter()
                .all(|older| older.min.y > newest.min.y || older.min.x > newest.min.x),
            "the newest alert leads the top row: {alerts:?}"
        );
    }

    #[test]
    fn a_short_alerts_bar_keeps_its_one_centred_row() {
        let mut app = laid_out_hud(staged_save("gate_planet"));
        raise_alerts(&mut app, &GATE_ALERTS[..1]);
        settle_layout(&mut app);
        let alerts = alert_rects(&mut app);
        assert_eq!(alerts.len(), 1);
        let middle = SCREEN.as_vec2().x / 2.0;
        assert!((alerts[0].center().x - middle).abs() <= 1.0, "{alerts:?}");
    }

    /// The HUD over `sim` on a screen with a pointer.
    fn hud_on_screen(sim: HomeSim) -> (App, Entity) {
        let mut app = home_app_mounting(sim, |app| {
            add_ui_layout(app);
            add_widgets(app);
            add_hud(app);
        });
        let screen = open_the_screen(&mut app);
        load_theme_fonts(&mut app);
        settle_layout(&mut app);
        (app, screen)
    }

    #[test]
    fn start_card_insets() {
        use crate::widgets::ui_fixtures::{WINDOW_VIEWS, WindowCase, face, parts};
        for (size, scale) in WINDOW_VIEWS {
            let mut home = TestHome::new();
            home.step();
            let (mut app, screen) = hud_on_screen(home.sim);
            resize_view(&mut app, screen, size, scale);
            let panel = sole::<StartCardPlaceholder>(&mut app);
            let title = parts(&app, panel)[0];
            let begin = face(&app, parts(&app, panel)[1]);
            WindowCase {
                name: "Start",
                panel,
                first: title,
                content: title,
                actions: begin,
                last: begin,
            }
            .check(&mut app, &[], DIALOG_INSET_PX)
            .check_action_gap(&app, ACTION_HEIGHT_PX);
            if size == crate::widgets::ui_fixtures::SCREEN {
                assert!(rect_on_screen(&app, begin).contains(Vec2::new(640., 374.)));
            }
        }
    }

    /// The start of a Month with nothing left to research, whose card says the most.
    fn a_month_without_a_topic() -> HomeSim {
        let mut first = TestHome::new().sim;
        play_a_month(&mut first, "PLA-2c", Area::People);
        let mut second = month_after(&first);
        play_a_month(&mut second, "PLA-2d", Area::War);
        let mut third = month_after(&second);
        third.step(&[]);
        third
    }

    #[test]
    fn the_longest_start_card_fits_every_window() {
        use crate::widgets::ui_fixtures::{WINDOW_VIEWS, WindowCase, face, parts};
        let (mut app, screen) = hud_on_screen(a_month_without_a_topic());
        for (size, scale) in WINDOW_VIEWS {
            resize_view(&mut app, screen, size, scale);
            let panel = sole::<StartCardPlaceholder>(&mut app);
            let [words, begin] = parts(&app, panel)[..] else {
                panic!("the words and Begin");
            };
            let begin = face(&app, begin);
            WindowCase {
                name: "Start of a later Month",
                panel,
                first: words,
                content: words,
                actions: begin,
                last: begin,
            }
            .check(&mut app, &[], DIALOG_INSET_PX);
            let view = Rect::from_corners(Vec2::ZERO, size.as_vec2() / scale);
            let card = rect_on_screen(&app, panel);
            assert!(
                view.contains(card.min) && view.contains(card.max),
                "{card:?} leaves {view:?}"
            );
        }
    }

    fn header_point(app: &mut App, window: Entity) -> Vec2 {
        let header = header_of(app, window);
        rect_on_screen(app, header).center()
    }

    fn assert_moved(app: &App, window: Entity, before: Rect, by: Vec2) {
        let now = rect_on_screen(app, window);
        assert!(
            (now.min - before.min - by).abs().max_element() <= 1.0,
            "{before:?} moved by {by} is not {now:?}"
        );
    }

    #[test]
    fn each_hud_panel_follows_a_drag_of_its_header() {
        let (mut app, screen) = hud_on_screen(staged_save("say_people_win"));
        for (name, by) in [
            ("aether", Vec2::new(200.0, 100.0)),
            ("docket", Vec2::new(300.0, 50.0)),
            ("board", Vec2::new(-200.0, 100.0)),
            ("covenants", Vec2::new(-100.0, 150.0)),
        ] {
            let window = window_named(&mut app, name);
            let before = rect_on_screen(&app, window);
            let from = header_point(&mut app, window);
            drag(&mut app, screen, from, by);
            assert_moved(&app, window, before, by);
        }
    }

    #[test]
    fn the_alerts_bar_moves_by_its_face_and_stays_there_when_it_is_built_again() {
        let (mut app, screen) = hud_on_screen(staged_save("gate_planet"));
        raise_alerts(&mut app, &GATE_ALERTS[..1]);
        settle_layout(&mut app);
        let bar = window_named(&mut app, "alerts");
        let before = rect_on_screen(&app, bar);
        let left_of_the_button = Vec2::new(before.min.x + 5.0, before.center().y);
        let by = Vec2::new(0.0, -120.0);
        drag(&mut app, screen, left_of_the_button, by);
        assert_moved(&app, bar, before, by);

        raise_alerts(&mut app, &GATE_ALERTS[..1]);
        settle_layout(&mut app);
        let again = window_named(&mut app, "alerts");
        assert_ne!(again, bar, "a new alert builds the bar again");
        assert_moved(&app, again, before, by);
    }

    #[test]
    fn home_entered_again_shows_its_windows_at_their_own_places() {
        let (mut app, screen) = hud_on_screen(staged(Staged::DayOneWork));
        let window = window_named(&mut app, "aether");
        let own_place = rect_on_screen(&app, window);
        let from = header_point(&mut app, window);
        let by = Vec2::new(200.0, 100.0);
        drag(&mut app, screen, from, by);
        assert_moved(&app, window, own_place, by);

        for state in [AppState::Menu, AppState::Home] {
            app.world_mut()
                .resource_mut::<NextState<AppState>>()
                .set(state);
            app.update();
        }
        settle_layout(&mut app);
        let window = window_named(&mut app, "aether");
        assert_eq!(rect_on_screen(&app, window), own_place);
    }

    #[test]
    fn a_drag_leaves_the_home_clock_and_its_hash_alone() {
        let after_a_drag_of = |by: Vec2| {
            let (mut app, screen) = hud_on_screen(staged(Staged::DayOneWork));
            app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;
            let before = live_game(&app).sim.tick();
            let window = window_named(&mut app, "aether");
            let from = header_point(&mut app, window);
            drag(&mut app, screen, from, by);
            for _ in 0..40 {
                app.update();
            }
            let sim = &live_game(&app).sim;
            assert!(sim.tick() > before, "the clock runs");
            (sim.tick(), sim.state_hash())
        };
        assert_eq!(
            after_a_drag_of(Vec2::new(200.0, 100.0)),
            after_a_drag_of(Vec2::ZERO)
        );
    }

    fn live_game(app: &App) -> &HomeGame {
        app.world().resource::<HomeGame>()
    }

    fn update_until(app: &mut App, reached: impl Fn(&HomeGame) -> bool) {
        for _ in 0..200 {
            if reached(live_game(app)) {
                return;
            }
            app.update();
        }
        panic!(
            "the Home clock stopped at tick {}",
            live_game(app).sim.tick()
        );
    }

    fn count<C: Component>(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query_filtered::<(), With<C>>().iter(world).count()
    }

    fn begin_button(app: &mut App) -> Entity {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<PlaceholderBegin>>()
            .single(world)
            .unwrap()
    }

    fn press_enter_once(app: &mut App) {
        key(app, KeyCode::Enter, ButtonState::Released);
        key(app, KeyCode::Enter, ButtonState::Pressed);
        app.update();
    }

    /// Every event the driver sent, gathered each frame so none age out between the test's reads.
    #[derive(Resource, Default)]
    struct SentEvents(Vec<HomeEvent>);

    fn gather_sent_events(mut sent: MessageReader<HomeEventMsg>, mut gathered: ResMut<SentEvents>) {
        gathered
            .0
            .extend(sent.read().map(|message| message.event.clone()));
    }

    fn dismissed_at_tick_1() -> [HomeCommand; 1] {
        [HomeCommand {
            tick: 1,
            action: HomeAction::Dismiss(Prompt::StartCard),
        }]
    }

    #[test]
    fn a_paused_hud_reuses_its_model_until_the_selection_changes() {
        let scratch = Scratch::new("home-hud-still");
        let mut app = live_home_app(&scratch, |_| {});
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::Paused;
        app.update();
        let updated = |app: &App| app.world().resource_ref::<HudState>().last_changed();
        let paused = updated(&app);
        for _ in 0..5 {
            app.update();
            assert_eq!(updated(&app), paused);
        }
        app.world_mut()
            .resource_mut::<HomeSelection>()
            .set_changed();
        app.update();
        assert_ne!(updated(&app), paused);
    }

    #[test]
    fn the_clock_reads_year_340_month_1_day_1_dawn_1x_at_the_start() {
        let scratch = Scratch::new("home-hud-live-clock");
        let mut app = live_home_app(&scratch, |_| {});
        app.update();
        assert_eq!(
            texts::<DateText>(&mut app),
            ["Year 340, Month 1, day 1, Dawn, 1x"]
        );
    }

    #[test]
    fn the_start_card_placeholder_shows_on_day_1_and_begin_dismisses_it() {
        let scratch = Scratch::new("home-hud-live-card");
        let mut app = live_home_app(&scratch, |_| {});
        assert_eq!(count::<StartCardPlaceholder>(&mut app), 0);
        update_until(&mut app, |game| game.sim.tick() == 1);
        app.update();
        assert_eq!(count::<StartCardPlaceholder>(&mut app), 1);

        let begin = begin_button(&mut app);
        click(&mut app, begin);
        update_until(&mut app, |game| game.sim.tick() > 1);
        app.update();
        assert_eq!(count::<StartCardPlaceholder>(&mut app), 0);
        assert_eq!(live_game(&app).log.commands, dismissed_at_tick_1());
    }

    #[test]
    fn enter_presses_begin_once() {
        let dismiss = HomeAction::Dismiss(Prompt::StartCard);
        let scratch = Scratch::new("home-hud-live-enter");
        let mut app = live_home_app(&scratch, |_| {});
        app.init_resource::<SentEvents>()
            .add_systems(Last, gather_sent_events);
        update_until(&mut app, |game| game.sim.tick() == 1);
        app.update();
        let begin = begin_button(&mut app);

        press_enter_once(&mut app);
        assert_eq!(
            live_game(&app).outbox.as_slice(),
            std::slice::from_ref(&dismiss)
        );
        click(&mut app, begin);
        assert_eq!(
            live_game(&app).outbox.as_slice(),
            std::slice::from_ref(&dismiss)
        );
        press_enter_once(&mut app);

        update_until(&mut app, |game| game.sim.tick() > 1);
        press_enter_once(&mut app);
        app.update();
        assert!(live_game(&app).outbox.is_empty());
        assert_eq!(live_game(&app).log.commands, dismissed_at_tick_1());
        assert!(live_game(&app).sim.ledger().prompts.is_empty());
        assert!(
            app.world()
                .resource::<SentEvents>()
                .0
                .iter()
                .all(|event| !matches!(event, HomeEvent::Refused { .. }))
        );
    }

    const LONG_COUNT_LOG: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../af_home/tests/fixtures/long_count_day10.log"
    );

    /// The notice's line and whether it shows; fails unless Home has exactly one notice.
    fn notice(app: &mut App) -> (String, Visibility) {
        let world = app.world_mut();
        let (text, visibility) = world
            .query_filtered::<(&Text, &Visibility), With<HomeNotice>>()
            .single(world)
            .expect("one Home notice");
        (text.0.clone(), *visibility)
    }

    /// Sends `reason` as the driver sends a refusal, at the current Home tick, and runs a frame.
    fn refuse(app: &mut App, reason: HomeRefusal) {
        let tick = app.world().resource::<HomeGame>().sim.tick();
        app.world_mut().write_message(HomeEventMsg {
            tick,
            event: HomeEvent::Refused { reason },
        });
        app.update();
    }

    #[test]
    fn a_refusal_shows_its_line_in_the_notice() {
        let scratch = Scratch::new("home-hud-refusal-notice");
        let mut app = live_home_app(&scratch, |_| {});
        app.update();
        assert_eq!(
            notice(&mut app),
            (String::new(), Visibility::Hidden),
            "the notice waits, hidden, for a refusal"
        );

        refuse(&mut app, HomeRefusal::NotEnoughAether);
        assert_eq!(
            notice(&mut app),
            ("Not enough Aether".to_owned(), Visibility::Inherited)
        );

        refuse(&mut app, HomeRefusal::PlotTaken);
        assert_eq!(
            notice(&mut app),
            (
                "That Plot already has a shelf".to_owned(),
                Visibility::Inherited
            ),
            "the next refusal replaces the line"
        );
    }

    #[test]
    fn a_replay_shows_no_refusal_in_the_notice() {
        let scratch = Scratch::new("home-hud-replay-notice");
        let mut app = launch_app_with(&scratch, &["--home-replay", LONG_COUNT_LOG], |_| {});
        app.update();
        app.update();
        assert!(app.world().contains_resource::<HomeReplay>());
        assert_eq!(notice(&mut app), (String::new(), Visibility::Hidden));

        refuse(&mut app, HomeRefusal::NotEnoughAether);
        assert_eq!(
            notice(&mut app),
            (String::new(), Visibility::Hidden),
            "a replay's refusals stay in the log"
        );
    }

    // T4 (M11 Task 12, V2 L1603): every number on the Home HUD is read back against the ledger,
    // the data and the Docket's own projections, never against `hud_model`, so the HUD is not
    // checked against itself.

    /// What the player has selected while the HUD is read.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Picked {
        Nothing,
        Bench(BenchId),
        WeighHouse,
    }

    impl Picked {
        const ALL: [Self; 4] = [
            Self::Nothing,
            Self::Bench(BenchId(0)),
            Self::Bench(BenchId(1)),
            Self::WeighHouse,
        ];

        fn selection(self) -> HomeSelection {
            match self {
                Self::Nothing => HomeSelection::default(),
                Self::Bench(bench) => HomeSelection {
                    benches: vec![bench],
                    place: Some(Place::BenchHall(bench)),
                },
                Self::WeighHouse => HomeSelection {
                    benches: Vec::new(),
                    place: Some(Place::WeighHouse),
                },
            }
        }
    }

    /// Whether the node `entity` carries one marker; the checked markers below are these.
    type HasMarker = fn(&World, Entity) -> bool;

    fn has<C: Component>(world: &World, entity: Entity) -> bool {
        world.get::<C>(entity).is_some()
    }

    /// Every marker whose text `every_number_on_the_home_hud_matches_the_ledger` checks. A HUD
    /// text with a digit must sit at or under one of them, or no test reads its number.
    const CHECKED_MARKERS: &[(&str, HasMarker)] = &[
        ("DateText", has::<DateText>),
        ("PurseAether", has::<PurseAether>),
        ("PurseIncome", has::<PurseIncome>),
        ("PurseHeadroom", has::<PurseHeadroom>),
        ("PurseBenches", has::<PurseBenches>),
        ("BoardValue", has::<BoardValue>),
        ("BoardCause", has::<BoardCause>),
        ("DocketDays", has::<DocketDays>),
        ("DocketDayNumber", has::<DocketDayNumber>),
        ("DocketLabel", has::<DocketLabel>),
        ("StackDays", has::<StackDays>),
        ("LampPlate", has::<LampPlate>),
        ("SelTitle", has::<SelTitle>),
        ("SelDetail", has::<SelDetail>),
        ("SelBenchDays", has::<SelBenchDays>),
        ("SelDue", has::<SelDue>),
        ("BoardFixedLine", has::<BoardFixedLine>),
        ("AlertText", has::<AlertText>),
        ("Notification", has::<hud_alerts::Notification>),
        ("HomeNotice", has::<HomeNotice>),
    ];

    /// Home standing in a staged state with the HUD and the lamp plate mounted and `picked`
    /// selected. Two of the driver's messages are sent at the staged tick, so the alerts bar and
    /// the notice carry words too: the shelf's `ShelfBuilt` alert and the `WrongBench` refusal.
    fn staged_hud_app(sim: HomeSim, picked: Picked) -> App {
        let tick = sim.tick();
        let mut app = home_app_mounting(sim, |app| {
            add_hud(app);
            add_sealed_case(app);
        });
        app.world_mut().resource_mut::<HomeAlerts>().0 = Alerts::default();
        app.insert_resource(picked.selection());
        let events = [
            HomeEvent::ShelfBuilt { plot: PlotId(0) },
            HomeEvent::Refused {
                reason: HomeRefusal::WrongBench,
            },
        ];
        for event in events {
            app.world_mut().write_message(HomeEventMsg { tick, event });
        }
        app.update();
        app.update();
        app
    }

    #[test]
    fn every_number_on_the_home_hud_matches_the_ledger() {
        for which in Staged::ALL {
            for picked in Picked::ALL {
                let context = format!("{which:?}, {picked:?}");
                let sim = staged(which);
                let mut app = staged_hud_app(staged(which), picked);
                assert_eq!(
                    app.world().resource::<HomeGame>().sim.ledger(),
                    sim.ledger(),
                    "{context}: the HUD reads the staged Home"
                );
                let text = app.world().resource::<HomeLook>().text.clone();
                assert_purse_reads_the_ledger(&mut app, &sim, &context);
                assert_board_reads_the_ledger(&mut app, &sim, picked, &text, &context);
                assert_docket_reads_the_ledger(&mut app, &sim, &text, &context);
                assert_covenant_reads_the_ledger(&mut app, &sim, &text, &context);
                assert_plate_reads_the_ledger(&mut app, &sim, &text, &context);
                assert_selection_reads_the_ledger(&mut app, &sim, picked, &text, &context);
                assert_clock_alert_and_notice_read_the_ledger(&mut app, &sim, &text, &context);
            }
        }
    }

    #[test]
    fn every_hud_text_with_a_digit_is_checked() {
        for which in Staged::ALL {
            for picked in Picked::ALL {
                let mut app = staged_hud_app(staged(which), picked);
                let found = hud_digit_texts(&mut app);
                let unchecked: Vec<&str> = found
                    .iter()
                    .filter(|(_, marker)| marker.is_none())
                    .map(|(line, _)| line.as_str())
                    .collect();
                assert!(
                    unchecked.is_empty(),
                    "{which:?}, {picked:?}: numbers no test reads: {unchecked:?}"
                );
                // The sweep reaches a node's own text and a button's label.
                for swept in ["DateText", "DocketDayNumber", "AlertText", "Notification"] {
                    assert!(
                        found.iter().any(|(_, marker)| *marker == Some(swept)),
                        "{which:?}, {picked:?}: the sweep found no {swept} text"
                    );
                }
            }
        }
    }

    fn assert_purse_reads_the_ledger(app: &mut App, sim: &HomeSim, context: &str) {
        let ledger = sim.ledger();
        let busy = ledger
            .benches
            .iter()
            .filter(|bench| bench.project.is_some() || bench.away.is_some())
            .count();
        let income = signed(sim.income_per_day() / AETHER60_PER_AETHER);
        assert_eq!(
            texts::<PurseAether>(app),
            [(ledger.aether / AETHER60_PER_AETHER).to_string()],
            "{context}"
        );
        assert_eq!(
            texts::<PurseIncome>(app),
            [format!("{income} a day")],
            "{context}"
        );
        assert_eq!(
            texts::<PurseHeadroom>(app),
            [held_headroom(ledger, sim.data())],
            "{context}"
        );
        assert_eq!(
            texts::<PurseBenches>(app),
            [format!("{busy} of {}", ledger.benches.len())],
            "{context}"
        );
    }

    /// The purse's Headroom: the board's, holding Long Count's LP while its research runs.
    fn held_headroom(ledger: &Ledger, data: &HomeData) -> String {
        let headroom = format!("Headroom {}", data.board_fixed.headroom_lp);
        let running = data.jobs.research.topics.iter().find(|topic| {
            ledger.discoveries.get(&topic.discovery) == Some(&DiscoveryState::Running)
        });
        let Some(topic) = running else {
            return headroom;
        };
        let cost = data
            .entry(&topic.discovery)
            .and_then(|entry| entry.cost)
            .expect("a research topic has a cost");
        format!("{headroom}, holding {} LP", cost.headroom_lp)
    }

    fn assert_board_reads_the_ledger(
        app: &mut App,
        sim: &HomeSim,
        picked: Picked,
        text: &HomeText,
        context: &str,
    ) {
        let ledger = sim.ledger();
        // The Weigh House panel draws a second board under the same markers.
        let boards = if picked == Picked::WeighHouse { 2 } else { 1 };
        let values = keyed_texts(app, |value: &BoardValue| value.0);
        let causes = keyed_texts(app, |cause: &BoardCause| cause.0);
        for measure in BOARD_MEASURES {
            let rows = |shown: &[(Measure, String)]| {
                shown.iter().filter(|(row, _)| *row == measure).count()
            };
            assert_eq!(rows(&values), boards, "{context}: {measure:?} values");
            assert_eq!(rows(&causes), boards, "{context}: {measure:?} causes");
        }
        for (measure, shown) in &values {
            assert_eq!(
                *shown,
                value_with_arrow(ledger, *measure),
                "{context}: {measure:?}"
            );
        }
        for (measure, shown) in &causes {
            assert_cause_reads_the_ledger(shown, ledger, *measure, text, context);
        }
    }

    /// "<value> <mark>": a board measure's value and the ASCII arrow of its last change's sign.
    fn value_with_arrow(ledger: &Ledger, measure: Measure) -> String {
        let value = ledger
            .measures
            .get(measure)
            .expect("a board measure has a value");
        let arrow = match cause_of(ledger, measure).map(|line| line.delta.signum()) {
            Some(1) => '^',
            Some(-1) => 'v',
            _ => '=',
        };
        format!("{value} {arrow}")
    }

    /// A moved measure's cause ends with its signed change and its day; an unmoved one says so.
    fn assert_cause_reads_the_ledger(
        shown: &str,
        ledger: &Ledger,
        measure: Measure,
        text: &HomeText,
        context: &str,
    ) {
        match cause_of(ledger, measure) {
            Some(line) => {
                let numbers = format!(" {:+}, day {}", line.delta, line.day);
                assert!(
                    shown.ends_with(&numbers),
                    "{context}: {measure:?} cause {shown:?} lacks {numbers:?}"
                );
            }
            None => assert_eq!(shown, text.line("no_change"), "{context}: {measure:?}"),
        }
    }

    fn assert_docket_reads_the_ledger(
        app: &mut App,
        sim: &HomeSim,
        text: &HomeText,
        context: &str,
    ) {
        let month = sim.data().clock.month_days;
        let mut day_numbers: Vec<String> = (1..=month).map(|day| day.to_string()).collect();
        day_numbers.sort();
        assert_eq!(texts::<DocketDayNumber>(app), day_numbers, "{context}");
        assert_eq!(
            texts::<DocketDays>(app),
            [text.line("docket.days").replace("{n}", &month.to_string())],
            "{context}"
        );
        assert_eq!(
            outlined_pegs(app),
            [sim.ledger().day],
            "{context}: Today's peg"
        );
        let pegs = projected_job_pegs(sim, text);
        for (day, label) in keyed_texts(app, |label: &DocketLabel| label.0) {
            let pegged: Vec<&str> = pegs
                .iter()
                .filter(|(peg_day, _)| *peg_day == day)
                .map(|(_, words)| words.as_str())
                .collect();
            if shows_a_digit(&label) || !pegged.is_empty() {
                assert!(
                    pegged.contains(&label.as_str()),
                    "{context}: day {day} reads {label:?}, the projects peg {pegged:?}"
                );
            }
        }
    }

    fn outlined_pegs(app: &mut App) -> Vec<Day> {
        let world = app.world_mut();
        world
            .query_filtered::<&DocketPeg, With<Outline>>()
            .iter(world)
            .map(|peg| peg.0)
            .collect()
    }

    /// The Docket's job pegs from its own projections of the ledger's projects: each job's end on
    /// `projected_end` and its Trial on `trial_day` (HOME 3.13).
    fn projected_job_pegs(sim: &HomeSim, text: &HomeText) -> Vec<(Day, String)> {
        let (state, data) = (state_of(sim), sim.data());
        let mut pegs = Vec::new();
        for project in state.ledger.projects.values() {
            let Some(bench) = project.bench else {
                continue;
            };
            if let Some(end) = projected_end(&state, data, project.id) {
                pegs.push((end, end_words(project, bench, data, text)));
            }
            if let Some(trial) = trial_day(&state, data, project.id) {
                pegs.push((trial, bench_words("pegs.trial", bench, text)));
            }
        }
        pegs
    }

    /// Mending nets ends paying its Aether; any other job ends done on its Bench.
    fn end_words(project: &Project, bench: BenchId, data: &HomeData, text: &HomeText) -> String {
        if matches!(project.job, Job::MendingNets) {
            let pay = data.jobs.mending_nets.pays_aether.to_string();
            text.line("pegs.nets_pay").replace("{aether}", &pay)
        } else {
            bench_words("pegs.job_done", bench, text)
        }
    }

    /// A line naming a Bench by its number from 1: "Trial: Bench 1".
    fn bench_words(key: &str, bench: BenchId, text: &HomeText) -> String {
        let number = u16::from(bench.0) + 1;
        text.line(key).replace("{n}", &number.to_string())
    }

    /// The covenant the stack row and the lamp show: the ledger's, while its lamp burns.
    fn burning_covenant(sim: &HomeSim) -> Option<CovenantView> {
        let burning = sim
            .ledger()
            .covenant
            .as_ref()
            .is_some_and(|covenant| !covenant.out);
        sim.covenant_view().filter(|_| burning)
    }

    fn assert_covenant_reads_the_ledger(
        app: &mut App,
        sim: &HomeSim,
        text: &HomeText,
        context: &str,
    ) {
        let covenant = burning_covenant(sim);
        let days_left = covenant
            .as_ref()
            .map_or_else(String::new, |view| rings_left_words(view.rings_left, text));
        assert_eq!(texts::<StackDays>(app), [days_left], "{context}");
        let row = row_entity(app);
        let shown = if covenant.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        assert_eq!(
            app.world().get::<Visibility>(row),
            Some(&shown),
            "{context}: the stack row"
        );
        assert_eq!(
            lamp_lit(app),
            covenant.as_ref().map_or(0, |view| view.rings_left),
            "{context}: the lamp's lit segments"
        );
    }

    fn rings_left_words(rings_left: u16, text: &HomeText) -> String {
        if rings_left == 1 {
            text.line("stack.day_left").to_owned()
        } else {
            text.line("stack.days_left")
                .replace("{n}", &rings_left.to_string())
        }
    }

    /// The plate names a burning covenant's discovery by its id and name; an out lamp reads "Out"
    /// and an unlit one its own name.
    fn assert_plate_reads_the_ledger(app: &mut App, sim: &HomeSim, text: &HomeText, context: &str) {
        let plate = texts_under::<LampPlate>(app);
        match burning_covenant(sim) {
            Some(view) => {
                let entry = sim
                    .data()
                    .entry(&view.discovery)
                    .expect("a covenant's discovery is in the tree");
                let head = format!("{} {}, ", view.discovery, entry.name);
                assert!(
                    plate.len() == 1 && plate[0].starts_with(&head),
                    "{context}: the plate {plate:?} lacks {head:?}"
                );
            }
            None if sim.covenant_view().is_some() => {
                assert_eq!(plate, [text.line("lamp_out_plate")], "{context}");
            }
            None => assert_eq!(plate, [text.line("places.covenant_lamp")], "{context}"),
        }
    }

    fn assert_selection_reads_the_ledger(
        app: &mut App,
        sim: &HomeSim,
        picked: Picked,
        text: &HomeText,
        context: &str,
    ) {
        match picked {
            Picked::Nothing => assert!(texts::<SelTitle>(app).is_empty(), "{context}: no panel"),
            Picked::Bench(bench) => {
                assert_bench_panel_reads_the_ledger(app, sim, bench, text, context);
            }
            Picked::WeighHouse => {
                let shown: Vec<String> = keyed_texts(app, |line: &BoardFixedLine| line.0)
                    .into_iter()
                    .map(|(_, words)| words)
                    .collect();
                assert_eq!(shown, fixed_board_words(sim.data(), text), "{context}");
            }
        }
    }

    /// The Weigh House board's lift and load with their thousands grouped, then its Headroom
    /// (V2 L1520).
    fn fixed_board_words(data: &HomeData, text: &HomeText) -> [String; 3] {
        let fixed = &data.board_fixed;
        let grouped = |key: &str, lp: i32| text.line(key).replace("{lp}", &thousands(lp.into()));
        [
            grouped("board.lift", fixed.lift_lp),
            grouped("board.load", fixed.load_lp),
            format!("Headroom {}", fixed.headroom_lp),
        ]
    }

    fn assert_bench_panel_reads_the_ledger(
        app: &mut App,
        sim: &HomeSim,
        bench: BenchId,
        text: &HomeText,
        context: &str,
    ) {
        let (ledger, data) = (sim.ledger(), sim.data());
        let shown_bench = ledger
            .benches
            .iter()
            .find(|shown| shown.id == bench)
            .expect("the staged Home has this Bench");
        let project = project_on_show(ledger, data, shown_bench);
        let bench_days = project.map_or_else(String::new, |project| {
            format!("{} / {}", project.done, project.needed)
        });
        let detail = project.map_or_else(String::new, |project| detail_words(project, data, text));
        assert_eq!(
            texts::<SelTitle>(app),
            [bench_words("bench_view.title", bench, text)],
            "{context}"
        );
        assert_eq!(texts::<SelBenchDays>(app), [bench_days], "{context}");
        assert_eq!(texts::<SelDetail>(app), [detail], "{context}");
        assert_eq!(
            texts::<SelDue>(app),
            [due_words(sim, shown_bench, project, text)],
            "{context}"
        );
    }

    /// The project a Bench's panel speaks of: the one at work there, else, on Long Count's Bench,
    /// the Research paused there.
    fn project_on_show<'a>(
        ledger: &'a Ledger,
        data: &HomeData,
        bench: &Bench,
    ) -> Option<&'a Project> {
        if let Some(id) = bench.project {
            return ledger.projects.get(&id);
        }
        if bench.id != BenchId(data.jobs.research.bench) {
            return None;
        }
        ledger
            .projects
            .values()
            .find(|project| project.bench.is_none() && matches!(project.job, Job::Research { .. }))
    }

    /// What a job costs or pays: a Research's tier and held LP from the tree and the Aether its
    /// project paid; Mending nets' pay from the data.
    fn detail_words(project: &Project, data: &HomeData, text: &HomeText) -> String {
        match &project.job {
            Job::Research { discovery } => {
                let entry = data
                    .entry(discovery)
                    .expect("a researched discovery is in the tree");
                let cost = entry.cost.expect("a researched discovery has a cost");
                text.line("bench_view.research_detail")
                    .replace("{field}", field_name(entry.field, text))
                    .replace("{tier}", &entry.tier.to_string())
                    .replace(
                        "{aether}",
                        &(project.aether_paid / AETHER60_PER_AETHER).to_string(),
                    )
                    .replace("{lp}", &cost.headroom_lp.to_string())
            }
            Job::MendingNets => {
                let pay = data.jobs.mending_nets.pays_aether.to_string();
                text.line("bench_view.nets_detail")
                    .replace("{aether}", &pay)
            }
            Job::ReadyUse { use_id } => use_object_name(use_id, data).to_owned(),
            Job::AskQuestion => String::new(),
        }
    }

    /// When a Bench's job ends: an away Bench's day back, "Paused" for a paused project, else
    /// the dusk `projected_end` gives.
    fn due_words(
        sim: &HomeSim,
        bench: &Bench,
        project: Option<&Project>,
        text: &HomeText,
    ) -> String {
        if let Some(away) = &bench.away {
            return away_line(away, text);
        }
        let Some(project) = project else {
            return String::new();
        };
        if project.bench.is_none() {
            return text.line("bench_view.paused").to_owned();
        }
        let key = if matches!(project.job, Job::Research { .. }) {
            "bench_view.proved_at"
        } else {
            "bench_view.done_at"
        };
        projected_end(&state_of(sim), sim.data(), project.id).map_or_else(String::new, |day| {
            text.line(key).replace("{d}", &day.to_string())
        })
    }

    /// The clock reads the ledger's date; the shelf's alert its day; the notice the refusal's line.
    fn assert_clock_alert_and_notice_read_the_ledger(
        app: &mut App,
        sim: &HomeSim,
        text: &HomeText,
        context: &str,
    ) {
        let ledger = sim.ledger();
        let date = sim.date_of(ledger.day);
        let date_words = format!(
            "Year {}, Month {}, day {}, ",
            date.year, date.month, date.day
        );
        let clock = texts::<DateText>(app);
        assert!(
            clock.len() == 1
                && clock[0].starts_with(&date_words)
                && clock[0].ends_with(text.line("clock.paused")),
            "{context}: the clock {clock:?} lacks {date_words:?}"
        );
        assert_eq!(
            texts_under::<hud_alerts::Notification>(app),
            texts_under::<AlertText>(app),
            "{context}"
        );
        assert_eq!(
            texts_under::<AlertText>(app),
            [text
                .line("alerts.shelf_built")
                .replace("{d}", &ledger.day.to_string())],
            "{context}"
        );
        assert_eq!(
            texts::<HomeNotice>(app),
            [home_refusal_line(HomeRefusal::WrongBench)],
            "{context}"
        );
    }

    /// Each `C`'s text keyed by what its marker names, in key order.
    fn keyed_texts<C: Component, K: Ord>(app: &mut App, key: impl Fn(&C) -> K) -> Vec<(K, String)> {
        let world = app.world_mut();
        let mut lines: Vec<(K, String)> = world
            .query::<(&C, &Text)>()
            .iter(world)
            .map(|(marker, line)| (key(marker), line.0.clone()))
            .collect();
        lines.sort();
        lines
    }

    /// Every text at or under the nodes marked `C`, sorted: a button's or a chip's label sits
    /// below its marker.
    fn texts_under<C: Component>(app: &mut App) -> Vec<String> {
        let world = app.world_mut();
        let roots: Vec<Entity> = world
            .query_filtered::<Entity, With<C>>()
            .iter(world)
            .collect();
        let world: &World = world;
        let mut lines: Vec<String> = roots
            .into_iter()
            .flat_map(|root| subtree(world, root))
            .filter_map(|node| world.get::<Text>(node))
            .map(|line| line.0.clone())
            .collect();
        lines.sort();
        lines
    }

    /// `root` and every node under it, parents first.
    fn subtree(world: &World, root: Entity) -> Vec<Entity> {
        let mut nodes = vec![root];
        let mut next = 0;
        while let Some(&node) = nodes.get(next) {
            if let Some(children) = world.get::<Children>(node) {
                nodes.extend(children.iter());
            }
            next += 1;
        }
        nodes
    }

    /// `node` and every node above it, up to its root.
    fn up_from(world: &World, node: Entity) -> Vec<Entity> {
        let mut chain = vec![node];
        let mut current = node;
        while let Some(parent) = world.get::<ChildOf>(current) {
            current = parent.parent();
            chain.push(current);
        }
        chain
    }

    fn shows_a_digit(line: &str) -> bool {
        line.bytes().any(|byte| byte.is_ascii_digit())
    }

    /// Every HUD text that shows a digit, with the checked marker at or above it, if any. The HUD
    /// is every node under a `HomeHud` root, and the lamp plate, which shows the HUD model's
    /// words on the Table.
    fn hud_digit_texts(app: &mut App) -> Vec<(String, Option<&'static str>)> {
        let world = app.world_mut();
        let shown: Vec<(Entity, String)> = world
            .query::<(Entity, &Text)>()
            .iter(world)
            .filter(|(_, line)| shows_a_digit(&line.0))
            .map(|(node, line)| (node, line.0.clone()))
            .collect();
        let world: &World = world;
        shown
            .into_iter()
            .filter(|(node, _)| is_on_the_hud(world, *node))
            .map(|(node, line)| (line, checked_marker(world, node)))
            .collect()
    }

    fn is_on_the_hud(world: &World, node: Entity) -> bool {
        up_from(world, node)
            .into_iter()
            .any(|above| has::<HomeHud>(world, above) || has::<LampPlate>(world, above))
    }

    /// The name of the checked marker at or nearest above `node`.
    fn checked_marker(world: &World, node: Entity) -> Option<&'static str> {
        up_from(world, node).into_iter().find_map(|above| {
            CHECKED_MARKERS
                .iter()
                .find(|(_, marks)| marks(world, above))
                .map(|(name, _)| *name)
        })
    }
}
