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
    rate::HomeSpeed,
    sim::HomeSim,
    time::Day,
};
use bevy::{
    picking::events::PointerClick,
    prelude::*,
    ui_widgets::{Activate, Button},
};
use gt_hud::Notice;

use super::{
    HomeLook, HomeScene,
    driver::{HomeEventMsg, HomeGame, HomeSystems, replaying},
    hud_alerts,
    hud_model::{Arrow, HudModel, PegKind, hud_model},
    layout::{Place, TableLayout},
    pick::HomeSelection,
    refusal::home_refusal_line,
    text::{HomeText, clock_line, measure_name},
};
use crate::{
    AppState,
    driver::LookAt,
    ui_feedback::Interactive,
    ui_theme::{
        DISABLED_TEXT, FOCUS_RING_PX, RADIUS_BUTTON_PX, SURFACE_BORDER_PX, UiFont, UiTheme,
    },
    widgets::{self, Corner},
};

pub(super) const BOARD_MEASURES: [Measure; 3] = [Measure::Hearth, Measure::Guard, Measure::Accord];

// Placeholder spacing; M18's card replaces it.
const CARD_PAD_PX: f32 = 24.0;
const CARD_GAP_PX: f32 = 16.0;

// Look values (owner decision 2026-12-11): the Docket strip fits a 720 px window, and the stack
// sits under the board as in MOCK Main.dc.html.
const DOCKET_ROW_PX: f32 = 13.0;
const DOCKET_GAP_PX: f32 = 6.0;
const DOCKET_NUMBER_PX: f32 = 20.0;
const DOCKET_PEG_PX: f32 = 8.0;
const DOCKET_TEXT_PX: f32 = 11.0;
const STACK_TOP_PX: f32 = 248.0;
const STACK_WIDTH_PX: f32 = 320.0;
const STACK_GAP_PX: f32 = 6.0;
const STACK_PAD_PX: f32 = 6.0;
const STACK_SWATCH_PX: f32 = 10.0;
const STACK_BAR_PX: f32 = 120.0;

/// Time at the lamp before the view flies on to the use (V2 L1946; look value).
pub const FLY_HOLD_MS: u32 = 1_500;
/// How far out the view stands for a fly-to (look value).
pub const FLY_DISTANCE_M: f32 = 300.0;
/// How long each half of the last-days flash lasts (look value).
const FLASH_PERIOD_MS: u64 = 500;

/// The clock line at top centre.
#[derive(Component)]
pub struct DateText;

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

/// The Docket strip's `n days` header.
#[derive(Component)]
struct DocketDays;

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

/// One line under the board's measures, from a set Mark: "Tide tables: posted" (V2 L1547).
#[derive(Component)]
pub struct BoardLine;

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

/// Use the simulation's tick-derived day so the date turns at dawn.
pub fn clock_text(text: &HomeText, sim: &HomeSim, speed: HomeSpeed) -> String {
    clock_line(text, &sim.data().calendar, sim.day(), sim.phase(), speed)
}

/// One `DateText` at top centre: UiTheme::HUD_TEXT_PX, PRIMARY_TEXT, `UiFont::Mono`.
/// The caller adds the `HomeScene` root.
pub fn date_panel(theme: &UiTheme, line: impl Into<String>) -> impl Bundle {
    (
        HomeHud,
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
    prompts: &[Prompt],
    cards: &Query<Entity, With<StartCardPlaceholder>>,
    scene: impl Bundle,
) -> Option<Entity> {
    if prompts.contains(&Prompt::StartCard) {
        return cards
            .is_empty()
            .then(|| spawn_start_card(commands, theme, text, scene));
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
    scene: impl Bundle,
) -> Entity {
    let node = Node {
        position_type: PositionType::Absolute,
        left: Val::Percent(50.0),
        top: Val::Percent(50.0),
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        row_gap: Val::Px(CARD_GAP_PX),
        padding: UiRect::all(Val::Px(CARD_PAD_PX)),
        ..default()
    };
    let card = commands
        .spawn((
            scene,
            StartCardPlaceholder,
            widgets::panel_at(node),
            UiTransform::from_translation(Val2::percent(-50.0, -50.0)),
            children![widgets::label(
                theme,
                text.line("placeholder.start_card"),
                widgets::TEXT_PX,
                UiFont::Body,
                UiTheme::PRIMARY_TEXT
            )],
        ))
        .id();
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
    app.init_resource::<HudState>()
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
                spawn_docket_rows.after(update_hud_state),
                sync_docket_labels.after(spawn_docket_rows),
                sync_docket_inks.after(spawn_docket_rows),
                sync_docket_days.after(update_hud_state),
                sync_stack_lines.after(update_hud_state),
                sync_stack_bar.after(update_hud_state),
                sync_stack_swatch.after(update_hud_state),
                hide_stack_row.after(update_hud_state),
                flash_stack_row.after(update_hud_state),
                // A replay only shows what was recorded; its refusals stay in the log.
                show_refusals.run_if(not(replaying)),
                advance_fly_queue,
            )
                .in_set(HomeSystems::Sync)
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
    let line = clock_text(&look.text, &game.sim, game.speed);
    commands.spawn((HomeScene, date_panel(&theme, line)));
}

fn sync_date_line(
    look: Res<HomeLook>,
    game: Res<HomeGame>,
    mut dates: Query<&mut Text, With<DateText>>,
) {
    sync_date_text(&clock_text(&look.text, &game.sim, game.speed), &mut dates);
}

fn sync_start_card_panel(
    mut commands: Commands,
    theme: Res<UiTheme>,
    look: Res<HomeLook>,
    game: Res<HomeGame>,
    cards: Query<Entity, With<StartCardPlaceholder>>,
) {
    let prompts = &game.sim.ledger().prompts;
    if let Some(begin) = sync_start_card(
        &mut commands,
        &theme,
        &look.text,
        prompts,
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

/// Below the alerts bar, which stands 50 px up at bottom centre.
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
    for mut notice in &mut notices {
        notice.0 = line.to_owned();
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
        children![
            (
                HomeHud,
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
        ))
        .id();
    commands.spawn((
        HomeHud,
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
            DespawnOnExit(AppState::Home),
            widgets::panel(Corner::Left),
        ))
        .id();
    commands.entity(panel).with_children(|body| {
        body.spawn((
            HomeHud,
            widgets::row(),
            children![
                (
                    HomeHud,
                    widgets::label(
                        theme,
                        text.line("docket.title"),
                        widgets::TEXT_PX,
                        UiFont::Heading,
                        UiTheme::PRIMARY_TEXT
                    )
                ),
                (
                    HomeHud,
                    DocketDays,
                    widgets::label(
                        theme,
                        "",
                        widgets::SMALL_TEXT_PX,
                        UiFont::Mono,
                        UiTheme::SECONDARY_TEXT
                    )
                ),
            ],
        ));
        body.spawn((HomeHud, DocketRows, widgets::column()));
    });
}

fn spawn_stack(commands: &mut Commands, theme: &UiTheme, text: &HomeText) {
    let panel = commands
        .spawn((
            HomeHud,
            DespawnOnExit(AppState::Home),
            widgets::panel_at(stack_panel_node()),
        ))
        .id();
    commands.spawn((
        HomeHud,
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
    commands.entity(row).insert(ChildOf(panel));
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
        row_gap: Val::Px(STACK_GAP_PX),
        ..default()
    }
}

fn stack_row_bundle(theme: &UiTheme) -> impl Bundle {
    (
        HomeHud,
        StackRowButton,
        Button,
        Interactive,
        Visibility::Inherited,
        Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(STACK_GAP_PX),
            padding: UiRect::all(Val::Px(STACK_PAD_PX)),
            border: UiRect::all(Val::Px(SURFACE_BORDER_PX)),
            border_radius: BorderRadius::all(Val::Px(RADIUS_BUTTON_PX)),
            ..default()
        },
        BorderColor::all(UiTheme::PANEL_BORDER),
        BackgroundColor(UiTheme::PANEL_BG),
        children![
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
                StackName,
                widgets::label(
                    theme,
                    "",
                    widgets::SMALL_TEXT_PX,
                    UiFont::Body,
                    UiTheme::PRIMARY_TEXT
                )
            ),
            (
                HomeHud,
                widgets::row(),
                children![
                    (
                        HomeHud,
                        StackDays,
                        widgets::label(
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
                widgets::row(),
                children![
                    (
                        HomeHud,
                        StackHolders,
                        widgets::label(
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
                        widgets::label(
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
        ],
    )
}

pub(super) fn update_hud_state(
    game: Res<HomeGame>,
    selection: Res<HomeSelection>,
    look: Res<HomeLook>,
    mut state: ResMut<HudState>,
) {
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

fn hide_stack_row(state: Res<HudState>, mut rows: Query<&mut Visibility, With<StackRowButton>>) {
    let target = if state.0.as_ref().is_some_and(|model| model.stack.is_some()) {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut visibility in &mut rows {
        if *visibility != target {
            *visibility = target;
        }
    }
}

fn flash_stack_row(
    state: Res<HudState>,
    time: Res<Time<Real>>,
    mut rows: Query<&mut BackgroundColor, With<StackRowButton>>,
) {
    let Some(row) = state.0.as_ref().and_then(|model| model.stack.as_ref()) else {
        return;
    };
    let ink = if row.flashing && flash_is_lit(time.elapsed()) {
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
mod tests {
    use std::{mem, time::Duration};

    use af_home::{
        command::{HomeCommand, HomeEvent, HomeRefusal},
        data::HomeData,
        docket::CovenantView,
        rate::{FIXED_STEPS_PER_HOME_TICK, HomeRate},
        sim::HomeSetup,
        testkit::{Staged, act, refusal, run_to_tick, staged},
        time::{TICKS_PER_DAY, dawn_of, dusk_of},
    };
    use af_sim::ids::Faction;
    use bevy::{
        camera::NormalizedRenderTarget,
        input::ButtonState,
        picking::{
            backend::HitData,
            events::{Pointer, PointerClick},
            pointer::{Location, PointerButton, PointerId},
        },
        text::FontSize,
        time::TimeUpdateStrategy,
        ui_widgets::Activate,
    };

    use super::*;
    use crate::{
        home::{
            covenant_scene::say_homes::staged_save,
            driver::{HomeEventMsg, HomeReplay},
            home_app_with,
            hud_format::whole_aether,
            hud_model::stack_row_of,
            layout::builtin_table,
            live_home_app, texts,
        },
        tests::{FRAME, Scratch, base_app, key, launch_app_with},
        ui_theme::{CONTROL_LABEL_PADDING, add_ui_theme},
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
            let setup = HomeSetup {
                age_seed: 1,
                fast_from_start: false,
            };
            Self {
                sim: HomeSim::new(HomeData::builtin().unwrap(), &setup).unwrap(),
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
                if let Some(begin) = sync_start_card(
                    &mut commands,
                    &theme,
                    &text,
                    &home.sim.ledger().prompts,
                    &cards,
                    TestScene,
                ) {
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
            clock_text(&text, &home.sim, HomeSpeed::One),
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
            clock_text(&text, &home.sim, HomeSpeed::One),
            "Year 340, Month 1, day 1, Night, 1x"
        );
        home.step();
        assert_eq!(home.sim.tick(), 240);
        assert_eq!(
            clock_text(&text, &home.sim, HomeSpeed::One),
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
            clock_text(&text, &home.sim, HomeSpeed::Paused),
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
            text.line("placeholder.start_card")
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
    fn every_home_hud_node_is_marked_and_layout_nodes_ignore_the_pointer() {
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
                assert_eq!(
                    world.get::<Pickable>(entity),
                    Some(&Pickable::IGNORE),
                    "{entity:?} ignores the pointer"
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

    fn row_background(app: &mut App) -> Color {
        let row = row_entity(app);
        app.world().get::<BackgroundColor>(row).unwrap().0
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
            let before = row_background(&mut app);
            let frames = FLASH_PERIOD_MS / u64::try_from(FRAME.as_millis()).unwrap();
            for _ in 0..frames {
                app.update();
            }
            let after = row_background(&mut app);
            assert_eq!(after != before, flashes, "{rings_left} days left");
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
}
