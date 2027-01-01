//! The selection panel (M11 T10, R35), whose Weigh House board is the Table's own board, and the
//! alerts bar that Tab cycles and a click flies from.
//!
//! The panel is built for the kind of selection it shows and rebuilt when that kind changes; its
//! lines are written from the model, one filtered query per marker. The bar is rebuilt whenever
//! the alert list changes, because `widgets::alert_button` writes an alert's words as its face.

use af_cards::use_row::Measure;
use af_home::{
    command::{HomeAction, HomeEvent, Prompt},
    sim::HomeSim,
    time::day_of,
};
use bevy::{prelude::*, text::LineHeight, ui_widgets::Activate};
use gt_settings::{Actions, settings_closed};

use super::{
    HomeLook,
    alert_rows::{BarFit, add_alert_rows, more_notices, notice_rows, turn_the_rows},
    driver::{HomeEventMsg, HomeGame, HomeSystems},
    hud::{
        BOARD_MEASURES, BoardCause, BoardValue, HomeHud, HudState, fly, sync_board, sync_text,
        update_hud_state, write_text,
    },
    hud_model::{Alert, AlertKind, Alerts, BenchView, CARD_FACTIONS, SelectionView, alert_for},
    layout::Place,
    text::{HomeText, faction_name, measure_name},
};
use crate::{
    Action, AppState,
    driver::LookAt,
    pause::pause_closed,
    ui_theme::{ACTION_GAP_PX, SURFACE_BORDER_PX, UiFont, UiTheme},
    widgets::{self, Corner, Draggable, WindowHeader},
};

// Look values, chosen here and not yet confirmed by the owner: the panel is wide enough for the
// research detail line without wrapping, and its row gap is tight because the Weigh House body is
// long.
const PANEL_WIDTH_PX: f32 = 420.0;
const PANEL_GAP_PX: f32 = 3.0;
const BENCH_BAR_PX: f32 = 160.0;

/// Its place, and whether the player put it away, outlast the panel of one selection.
pub(super) const SELECTION_WINDOW: Draggable = Draggable("selection");

/// The board's fixed numbers: lift, load and headroom (V2 L1520).
const BOARD_FIXED_LINES: u8 = 3;
/// The five lines of a faction's card: field, method, blind spot, favours, wary of.
const CARD_LINES: u8 = 5;

/// The alerts the bar lists, newest first: app state only, never saved (HOME A12).
#[derive(Resource, Default)]
pub struct HomeAlerts(pub Alerts);

/// One alert's click target; its index counts from the newest alert.
#[derive(Component)]
pub struct AlertButton(pub usize);

/// The words one alert's button shows.
#[derive(Component)]
pub struct AlertText;

/// The selection panel's title.
#[derive(Component)]
pub struct SelTitle;

/// The Bench a Bench selection shows.
#[derive(Component)]
pub struct SelFaction;

/// The job a Bench works.
#[derive(Component)]
pub struct SelJob;

/// What that job costs or pays.
#[derive(Component)]
pub struct SelDetail;

/// A Bench's bench-days: done of needed.
#[derive(Component)]
pub struct SelBenchDays;

/// When a Bench's job ends, or why it does not.
#[derive(Component)]
pub struct SelDue;

/// The selection panel's "Stop (S)".
#[derive(Component)]
pub struct StopButton;

/// The selection panel's "Fly to hall".
#[derive(Component)]
pub struct FlyToButton;

/// One of the board's three fixed numbers.
#[derive(Component)]
pub struct BoardFixedLine(pub u8);

/// One line of a faction's card, by card and line.
#[derive(Component)]
pub struct FactionCardText(pub u8, pub u8);

/// One of the Tidewardens' starting discoveries.
#[derive(Component)]
pub struct StartingDiscovery(pub u8);

/// One line of a selected place, or of the Weigh House's lines area.
#[derive(Component)]
pub struct PlaceLine(pub u8);

/// The body the panel was built for; a change of it rebuilds the panel.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum SelectionBody {
    Bench,
    WeighHouse,
    Place,
}

impl SelectionBody {
    fn of(view: &SelectionView) -> Self {
        match view {
            SelectionView::Bench(_) => Self::Bench,
            SelectionView::WeighHouse(_) => Self::WeighHouse,
            SelectionView::Place { .. } => Self::Place,
        }
    }
}

/// A Bench's progress bar; its fill is the bar's only child.
#[derive(Component)]
pub(super) struct BenchBar;

/// The alerts bar's surface.
#[derive(Component)]
pub(super) struct AlertsBar;

/// Drawn over the Table's names, so they keep off it.
#[derive(Component)]
#[require(widgets::KeepLabelsOff)]
pub(super) struct Notification;

#[derive(Component)]
struct NotificationText;

/// Register the selection panel, the alerts bar and the Tab key that cycles the alerts.
pub(crate) fn add(app: &mut App) {
    app.init_resource::<HomeAlerts>()
        .add_systems(
            PostUpdate,
            update_notification.before(bevy::ui::UiSystems::Layout),
        )
        .add_systems(
            Update,
            (
                (collect_alerts, take_the_notices_of_benches_at_work)
                    .chain()
                    .run_if(resource_exists::<HomeGame>),
                sync_alerts_bar.after(take_the_notices_of_benches_at_work),
                sync_selection_panel
                    .after(update_hud_state)
                    .before(sync_board),
                sync_sel_title.after(sync_selection_panel),
                sync_sel_faction.after(sync_selection_panel),
                sync_bench_lines.after(sync_selection_panel),
                sync_bench_bar.after(sync_selection_panel),
                sync_stop_button.after(sync_selection_panel),
                sync_board_lines.after(sync_selection_panel),
                sync_place_lines.after(sync_selection_panel),
            )
                .in_set(HomeSystems::Sync)
                .run_if(in_state(AppState::Home)),
        )
        .add_systems(
            Update,
            tab_alerts
                .run_if(in_state(AppState::Home))
                .run_if(pause_closed)
                .run_if(settings_closed()),
        );
    add_alert_rows(app);
}

/// Fill the alert list from the frame's events, one home step at a time: a step's events decide
/// where its alerts stand. An answered card takes the alert that asked for it.
fn collect_alerts(
    mut events: MessageReader<HomeEventMsg>,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    mut alerts: ResMut<HomeAlerts>,
    mut step: Local<Vec<HomeEvent>>,
) {
    let mut messages = events.read().peekable();
    while let Some(first) = messages.next() {
        let day = day_of(first.tick);
        step.push(first.event.clone());
        while let Some(next) = messages.next_if(|next| next.tick == first.tick) {
            step.push(next.event.clone());
        }
        for event in step.iter() {
            if let Some(prompt) = prompt_answered_by(event) {
                take_the_answered(&mut alerts.0, prompt, &game.sim, &look);
            }
            if let Some(alert) = alert_for(
                event,
                &step,
                day,
                game.sim.ledger(),
                game.sim.data(),
                &look.text,
                &look.table,
            ) {
                info!("Home alert {}: {}", alert.kind.name(), alert.text);
                alerts.0.push(alert);
            }
        }
        step.clear();
    }
}

/// The prompt that `event` answers, where the answer ends its alert.
fn prompt_answered_by(event: &HomeEvent) -> Option<Prompt> {
    match event {
        HomeEvent::QuietSayNamed { discovery, .. } => Some(Prompt::QuietSay {
            discovery: discovery.clone(),
        }),
        HomeEvent::TrialChosen { discovery, .. } => Some(Prompt::Trial {
            discovery: discovery.clone(),
        }),
        HomeEvent::EventAnswered { id, .. } => Some(Prompt::Event { id: id.clone() }),
        HomeEvent::LeadPicked { project, .. } => Some(Prompt::Leads { project: *project }),
        HomeEvent::TenderFiled { .. } => Some(Prompt::Tender),
        HomeEvent::Called => Some(Prompt::Call),
        HomeEvent::WeighingRecorded { .. } => Some(Prompt::AwaitResult),
        HomeEvent::MonthClosed => Some(Prompt::Close),
        _ => None,
    }
}

/// Takes the alert that asked for `prompt`'s answer off the list: the oldest one that says what the
/// prompt raises, as cards are answered in the order they asked. Its place may have moved since,
/// with the Bench of a stopped topic.
fn take_the_answered(alerts: &mut Alerts, prompt: Prompt, sim: &HomeSim, look: &HomeLook) {
    let asked = HomeEvent::PromptOpened(prompt);
    let raised_on = |day| {
        alert_for(
            &asked,
            &[],
            day,
            sim.ledger(),
            sim.data(),
            &look.text,
            &look.table,
        )
    };
    let answered = alerts
        .list()
        .iter()
        .rposition(|alert| raised_on(alert.day).is_some_and(|raised| raised.text == alert.text));
    if let Some(index) = answered {
        alerts.take(index);
    }
}

/// "Bench 1 is free" holds until the Bench has a job, whoever gave it. As the fixed nets end, both
/// Benches are called free while a last round may still run: the Bench card does not call that one
/// free, and neither does the bar.
fn take_the_notices_of_benches_at_work(game: Res<HomeGame>, mut alerts: ResMut<HomeAlerts>) {
    let benches = &game.sim.ledger().benches;
    let is_over = |alert: &Alert| match (alert.kind, alert.place) {
        (AlertKind::BenchFree, Some(Place::BenchHall(bench))) => {
            benches[usize::from(bench.0)].project.is_some()
        }
        _ => false,
    };
    // Asked first: a list that is written to is drawn again.
    if alerts.0.list().iter().any(is_over) {
        alerts.0.take_all(is_over);
    }
}

/// Tab shows the next alert and flies to it, leaving the alert in the list.
fn tab_alerts(
    actions: Res<Actions<Action>>,
    mut alerts: ResMut<HomeAlerts>,
    look: Res<HomeLook>,
    mut looks: MessageWriter<LookAt>,
) {
    if !actions.just_pressed(Action::HomeAlerts) {
        return;
    }
    let Some(place) = alerts.0.next().and_then(|alert| alert.place) else {
        return;
    };
    fly(&look.table, place, &mut looks);
}

/// A click takes its alert off the list and flies to it.
fn on_alert_click(
    activate: On<Activate>,
    buttons: Query<&AlertButton>,
    mut alerts: ResMut<HomeAlerts>,
    look: Res<HomeLook>,
    mut looks: MessageWriter<LookAt>,
) {
    let Ok(button) = buttons.get(activate.entity) else {
        return;
    };
    let Some(alert) = alerts.0.take(button.0) else {
        return;
    };
    if let Some(place) = alert.place {
        fly(&look.table, place, &mut looks);
    }
}

fn update_notification(
    alerts: Res<HomeAlerts>,
    mut labels: Query<&mut Text, With<NotificationText>>,
) {
    if alerts.is_changed()
        && let Some(line) = alerts.0.notification()
    {
        sync_text(&line, &mut labels);
    }
}

/// Spawn the bar with one button per alert, or drop it when no alert is left.
fn sync_alerts_bar(
    mut commands: Commands,
    theme: Res<UiTheme>,
    alerts: Res<HomeAlerts>,
    bars: Query<(Entity, &widgets::DragBounds), With<AlertsBar>>,
    notifications: Query<Entity, With<Notification>>,
    mut shown: Local<Vec<Alert>>,
) {
    // Keyed on the list, not the resource: Tab moves the cursor through `ResMut`, and a rebuild
    // then would drop the buttons' hover and focus.
    let list = alerts.0.list();
    let built = !bars.is_empty();
    let wanted = !list.is_empty();
    if built == wanted && shown.as_slice() == list {
        return;
    }
    shown.clear();
    shown.extend_from_slice(list);
    let old_bars = bars.iter().map(|(bar, _)| bar);
    for old in old_bars.chain(notifications.iter()) {
        commands.entity(old).despawn();
    }
    if !wanted {
        return;
    }
    commands.spawn((
        HomeHud,
        DespawnOnExit(AppState::Home),
        Notification,
        GlobalZIndex(widgets::MODAL_LAYER + 1),
        widgets::chip_at(
            Node {
                position_type: PositionType::Absolute,
                right: px(widgets::PANEL_MARGIN_PX),
                bottom: px(widgets::PANEL_MARGIN_PX),
                height: px(live_key_hint_height_px().ceil()),
                ..default()
            },
            (
                NotificationText,
                widgets::label(
                    &theme,
                    alerts.0.notification().unwrap(),
                    widgets::SMALL_TEXT_PX,
                    UiFont::BodyMedium,
                    UiTheme::PRIMARY_TEXT,
                ),
            ),
        ),
    ));
    // The letters keep their size, which goes by the room that the bar had.
    let bounds = bars.iter().next().map(|(_, bounds)| bounds.0);
    commands
        .spawn((
            HomeHud,
            DespawnOnExit(AppState::Home),
            AlertsBar,
            widgets::DragBounds(bounds.unwrap_or_default()),
            BarFit::default(),
            widgets::panel(Corner::AboveStrip),
            Draggable("alerts"),
            // The bar has no title, so the face around its buttons takes hold of it.
            WindowHeader,
        ))
        .observe(turn_the_rows)
        .with_children(|bar| {
            bar.spawn(notice_rows()).with_children(|rows| {
                for (index, alert) in list.iter().enumerate() {
                    rows.spawn((
                        HomeHud,
                        widgets::alert_button(&theme, &alert.text, AlertButton(index)),
                        AlertText,
                    ))
                    .observe(on_alert_click);
                }
            });
            for left_out in 1..list.len() {
                bar.spawn(more_notices(&theme, left_out));
            }
        });
}

/// Build the panel for the kind of selection on screen, and rebuild it when that kind changes.
fn sync_selection_panel(
    mut commands: Commands,
    theme: Res<UiTheme>,
    state: Res<HudState>,
    look: Res<HomeLook>,
    panels: Query<(Entity, &SelectionBody)>,
) {
    let wanted = state
        .0
        .as_ref()
        .and_then(|model| model.selection.as_ref())
        .map(SelectionBody::of);
    let built = panels.iter().next().map(|(_, body)| *body);
    if built == wanted {
        return;
    }
    for (panel, _) in &panels {
        commands.entity(panel).despawn();
    }
    let Some(body) = wanted else {
        return;
    };
    let root = commands
        .spawn((
            HomeHud,
            DespawnOnExit(AppState::Home),
            body,
            widgets::panel_at(panel_node()),
            SELECTION_WINDOW,
        ))
        .id();
    commands.entity(root).with_children(|panel| match body {
        SelectionBody::Bench => spawn_bench_body(panel, &theme, &look.text),
        SelectionBody::WeighHouse => spawn_weigh_house_body(panel, &theme, &look.text),
        SelectionBody::Place => spawn_place_body(panel, &theme, &look.text),
    });
}

/// The panel's place: the bottom right corner above the live key hint, growing upward, with its
/// own width and gap.
fn panel_node() -> Node {
    Node {
        position_type: PositionType::Absolute,
        right: Val::Px(widgets::PANEL_MARGIN_PX),
        bottom: Val::Px(panel_bottom_px()),
        width: Val::Px(PANEL_WIDTH_PX),
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(PANEL_GAP_PX),
        padding: UiRect::all(Val::Px(widgets::PANEL_PAD_PX)),
        ..default()
    }
}

/// The panel's bottom offset: the live key hint's own margin and height, then one more margin as
/// the gap, so the panel stands clear of the hint that shares its corner.
pub(super) fn panel_bottom_px() -> f32 {
    widgets::PANEL_MARGIN_PX + live_key_hint_height_px() + widgets::PANEL_MARGIN_PX
}

/// The live key hint chip's height: one small-text line at Bevy's default line height inside the
/// chip padding and surface border, top and bottom (13 × 1.2 + 4 + 4 + 1 + 1 = 25.6 px).
pub(super) fn live_key_hint_height_px() -> f32 {
    let padding = widgets::CHIP_PADDING;
    one_line_px(widgets::SMALL_TEXT_PX)
        + pixels(padding.top)
        + pixels(padding.bottom)
        + 2.0 * SURFACE_BORDER_PX
}

/// The height of one line of `text_px` text at Bevy's default line height.
pub(super) fn one_line_px(text_px: f32) -> f32 {
    match LineHeight::default() {
        LineHeight::RelativeToFont(scale) => text_px * scale,
        LineHeight::Px(px) => px,
    }
}

/// A widget length that is set in pixels.
fn pixels(length: Val) -> f32 {
    match length {
        Val::Px(px) => px,
        other => panic!("the chip padding is set in pixels, not {other:?}"),
    }
}

/// A line the sync writes: empty at spawn and marked, so only its own query touches it.
fn model_line<M: Component>(
    theme: &UiTheme,
    marker: M,
    px: f32,
    role: UiFont,
    ink: Color,
) -> impl Bundle {
    (HomeHud, marker, widgets::label(theme, "", px, role, ink))
}

/// A line whose words are settled at spawn.
fn fixed_line(theme: &UiTheme, words: impl Into<String>, role: UiFont, ink: Color) -> impl Bundle {
    (
        HomeHud,
        widgets::label(theme, words, widgets::SMALL_TEXT_PX, role, ink),
    )
}

fn spawn_sel_title(panel: &mut ChildSpawnerCommands, theme: &UiTheme) {
    let title = model_line(
        theme,
        SelTitle,
        widgets::TEXT_PX,
        UiFont::Heading,
        UiTheme::PRIMARY_TEXT,
    );
    panel.spawn((WindowHeader, title));
}

fn spawn_bench_body(panel: &mut ChildSpawnerCommands, theme: &UiTheme, text: &HomeText) {
    let secondary = UiTheme::SECONDARY_TEXT;
    spawn_sel_title(panel, theme);
    panel.spawn(model_line(
        theme,
        SelFaction,
        widgets::SMALL_TEXT_PX,
        UiFont::BodyMedium,
        secondary,
    ));
    panel.spawn(model_line(
        theme,
        SelJob,
        widgets::SMALL_TEXT_PX,
        UiFont::Body,
        UiTheme::PRIMARY_TEXT,
    ));
    panel.spawn(model_line(
        theme,
        SelDetail,
        widgets::SMALL_TEXT_PX,
        UiFont::Body,
        secondary,
    ));
    panel.spawn((
        HomeHud,
        widgets::row(),
        children![
            fixed_line(
                theme,
                text.line("bench_view.days_label"),
                UiFont::BodyMedium,
                secondary
            ),
            model_line(
                theme,
                SelBenchDays,
                widgets::SMALL_TEXT_PX,
                UiFont::Mono,
                UiTheme::PRIMARY_TEXT
            ),
        ],
    ));
    panel.spawn((
        HomeHud,
        BenchBar,
        widgets::bar(0, BENCH_BAR_PX, UiTheme::ACCENT),
    ));
    panel.spawn(model_line(
        theme,
        SelDue,
        widgets::SMALL_TEXT_PX,
        UiFont::Body,
        secondary,
    ));
    panel
        .spawn((
            HomeHud,
            Node {
                margin: UiRect::top(px(ACTION_GAP_PX - PANEL_GAP_PX)),
                ..widgets::action_row()
            },
            Pickable::IGNORE,
        ))
        .with_children(|buttons| {
            buttons
                .spawn((
                    HomeHud,
                    widgets::button(theme, text.line("bench_view.stop"), StopButton),
                ))
                .observe(on_stop);
            buttons
                .spawn((
                    HomeHud,
                    widgets::button(theme, text.line("bench_view.fly_to"), FlyToButton),
                ))
                .observe(on_fly_to_hall);
        });
}

fn spawn_weigh_house_body(panel: &mut ChildSpawnerCommands, theme: &UiTheme, text: &HomeText) {
    let secondary = UiTheme::SECONDARY_TEXT;
    spawn_sel_title(panel, theme);
    for line in 0..BOARD_FIXED_LINES {
        panel.spawn(model_line(
            theme,
            BoardFixedLine(line),
            widgets::SMALL_TEXT_PX,
            UiFont::Mono,
            UiTheme::PRIMARY_TEXT,
        ));
    }
    for measure in BOARD_MEASURES {
        spawn_board_row(panel, theme, text, measure);
    }
    panel
        .spawn((HomeHud, widgets::column()))
        .with_children(|lines| spawn_lines(lines, theme, text));
    for card in [0_u8, 1] {
        spawn_faction_card(panel, theme, text, card);
    }
    panel.spawn(fixed_line(
        theme,
        text.line("board.discoveries"),
        UiFont::BodyMedium,
        secondary,
    ));
    let discoveries = u8::try_from(text.list("starting_discoveries").len())
        .expect("the starting discoveries fit a u8");
    for index in 0..discoveries {
        panel.spawn(model_line(
            theme,
            StartingDiscovery(index),
            widgets::SMALL_TEXT_PX,
            UiFont::Body,
            secondary,
        ));
    }
}

/// One measure on the Weigh House board, filled by the board's own sync.
fn spawn_board_row(
    panel: &mut ChildSpawnerCommands,
    theme: &UiTheme,
    text: &HomeText,
    measure: Measure,
) {
    panel.spawn((
        HomeHud,
        widgets::column(),
        children![
            (
                HomeHud,
                widgets::row(),
                children![
                    fixed_line(
                        theme,
                        measure_name(measure, text),
                        UiFont::BodyMedium,
                        UiTheme::SECONDARY_TEXT
                    ),
                    model_line(
                        theme,
                        BoardValue(measure),
                        widgets::TEXT_PX,
                        UiFont::Mono,
                        UiTheme::PRIMARY_TEXT
                    ),
                ],
            ),
            model_line(
                theme,
                BoardCause(measure),
                widgets::SMALL_TEXT_PX,
                UiFont::Body,
                UiTheme::SECONDARY_TEXT
            ),
        ],
    ));
}

fn spawn_faction_card(
    panel: &mut ChildSpawnerCommands,
    theme: &UiTheme,
    text: &HomeText,
    card: u8,
) {
    let faction = CARD_FACTIONS[usize::from(card)];
    panel
        .spawn((HomeHud, widgets::column()))
        .with_children(|body| {
            body.spawn(fixed_line(
                theme,
                faction_name(faction, text),
                UiFont::BodyMedium,
                UiTheme::PRIMARY_TEXT,
            ));
            for line in 0..CARD_LINES {
                body.spawn(model_line(
                    theme,
                    FactionCardText(card, line),
                    widgets::SMALL_TEXT_PX,
                    UiFont::Body,
                    UiTheme::SECONDARY_TEXT,
                ));
            }
        });
}

fn spawn_place_body(panel: &mut ChildSpawnerCommands, theme: &UiTheme, text: &HomeText) {
    spawn_sel_title(panel, theme);
    panel
        .spawn((HomeHud, widgets::column()))
        .with_children(|lines| spawn_lines(lines, theme, text));
}

/// The lines area: the Tally Wall's Nine Falls, or a place's one line.
fn spawn_lines(lines: &mut ChildSpawnerCommands, theme: &UiTheme, text: &HomeText) {
    for index in 0..line_slots(text) {
        lines.spawn(model_line(
            theme,
            PlaceLine(index),
            widgets::SMALL_TEXT_PX,
            UiFont::Body,
            UiTheme::SECONDARY_TEXT,
        ));
    }
}

/// How many lines a lines area holds: the Tally Wall's Nine Falls is the longest (V2 L5558).
fn line_slots(text: &HomeText) -> u8 {
    u8::try_from(text.list("nine_falls").len()).expect("the Nine Falls fit a u8")
}

/// Stop the selected Bench's job.
fn on_stop(_activate: On<Activate>, state: Res<HudState>, mut game: ResMut<HomeGame>) {
    let Some(view) = bench_view(&state) else {
        return;
    };
    if view.can_stop {
        game.outbox.push(HomeAction::Stop { bench: view.bench });
    }
}

/// Fly to the selected Bench's hall.
fn on_fly_to_hall(
    _activate: On<Activate>,
    state: Res<HudState>,
    look: Res<HomeLook>,
    mut looks: MessageWriter<LookAt>,
) {
    let Some(view) = bench_view(&state) else {
        return;
    };
    fly(&look.table, Place::BenchHall(view.bench), &mut looks);
}

fn bench_view(state: &HudState) -> Option<&BenchView> {
    match state.0.as_ref()?.selection.as_ref()? {
        SelectionView::Bench(view) => Some(view),
        SelectionView::WeighHouse(_) | SelectionView::Place { .. } => None,
    }
}

fn sync_sel_title(
    state: Res<HudState>,
    look: Res<HomeLook>,
    mut titles: Query<&mut Text, With<SelTitle>>,
) {
    let words = match state.0.as_ref().and_then(|model| model.selection.as_ref()) {
        Some(SelectionView::Bench(view)) => view.title.as_str(),
        Some(SelectionView::WeighHouse(_)) => look.text.line("board.weigh_house"),
        Some(SelectionView::Place { title, .. }) => title.as_str(),
        None => "",
    };
    sync_text(words, &mut titles);
}

fn sync_sel_faction(state: Res<HudState>, mut factions: Query<&mut Text, With<SelFaction>>) {
    let words = match state.0.as_ref().and_then(|model| model.selection.as_ref()) {
        Some(SelectionView::Bench(view)) => view.faction.as_str(),
        Some(SelectionView::WeighHouse(_) | SelectionView::Place { .. }) | None => "",
    };
    sync_text(words, &mut factions);
}

/// The Bench panel's four lines, one filtered query each.
type BenchLines = (
    Query<'static, 'static, &'static mut Text, With<SelJob>>,
    Query<'static, 'static, &'static mut Text, With<SelDetail>>,
    Query<'static, 'static, &'static mut Text, With<SelBenchDays>>,
    Query<'static, 'static, &'static mut Text, With<SelDue>>,
);

fn sync_bench_lines(state: Res<HudState>, mut lines: ParamSet<BenchLines>) {
    let words = bench_view(&state).map_or(("", "", "", ""), |view| {
        (
            view.job.as_str(),
            view.detail.as_str(),
            view.days.as_str(),
            view.due.as_str(),
        )
    });
    sync_text(words.0, &mut lines.p0());
    sync_text(words.1, &mut lines.p1());
    sync_text(words.2, &mut lines.p2());
    sync_text(words.3, &mut lines.p3());
}

fn sync_bench_bar(
    state: Res<HudState>,
    tracks: Query<&Children, With<BenchBar>>,
    mut nodes: Query<&mut Node>,
) {
    let Some(view) = bench_view(&state) else {
        return;
    };
    let width = Val::Px(widgets::bar_width(view.done_pm, BENCH_BAR_PX));
    for children in &tracks {
        let Some(fill) = children.first().copied() else {
            continue;
        };
        if let Ok(mut node) = nodes.get_mut(fill)
            && node.width != width
        {
            node.width = width;
        }
    }
}

/// An away or paused Bench has no job to stop.
fn sync_stop_button(state: Res<HudState>, mut buttons: Query<&mut Visibility, With<StopButton>>) {
    let target = match bench_view(&state) {
        Some(view) if view.can_stop => Visibility::Inherited,
        _ => Visibility::Hidden,
    };
    for mut visibility in &mut buttons {
        if *visibility != target {
            *visibility = target;
        }
    }
}

/// The Weigh House board's fixed numbers, faction cards and discoveries, one query each.
type BoardLines = (
    Query<'static, 'static, (&'static BoardFixedLine, &'static mut Text)>,
    Query<'static, 'static, (&'static FactionCardText, &'static mut Text)>,
    Query<'static, 'static, (&'static StartingDiscovery, &'static mut Text)>,
);

fn sync_board_lines(state: Res<HudState>, mut lines: ParamSet<BoardLines>) {
    let Some(SelectionView::WeighHouse(board)) =
        state.0.as_ref().and_then(|model| model.selection.as_ref())
    else {
        return;
    };
    for (marked, mut text) in lines.p0().iter_mut() {
        if let Some(words) = board.fixed.get(usize::from(marked.0)) {
            write_text(&mut text, words);
        }
    }
    for (marked, mut text) in lines.p1().iter_mut() {
        let words = board
            .factions
            .get(usize::from(marked.0))
            .and_then(|card| card.lines.get(usize::from(marked.1)));
        if let Some(words) = words {
            write_text(&mut text, words);
        }
    }
    for (marked, mut text) in lines.p2().iter_mut() {
        if let Some(words) = board.discoveries.get(usize::from(marked.0)) {
            write_text(&mut text, words);
        }
    }
}

fn sync_place_lines(state: Res<HudState>, mut labels: Query<(&PlaceLine, &mut Text)>) {
    let Some(model) = state.0.as_ref() else {
        return;
    };
    let shown: &[String] = match model.selection.as_ref() {
        Some(SelectionView::WeighHouse(board)) => board.lines.as_slice(),
        Some(SelectionView::Place { lines, .. }) => lines.as_slice(),
        Some(SelectionView::Bench(_)) | None => &[],
    };
    for (marked, mut text) in &mut labels {
        let words = shown.get(usize::from(marked.0)).map_or("", String::as_str);
        write_text(&mut text, words);
    }
}

#[cfg(test)]
mod tests {
    use af_cards::use_row::Area;
    use af_home::{
        command::HomeEvent,
        ids::{BenchId, PlotId},
        ledger::TrialManner,
        testkit::{Staged, act_accepted, open_event, run_to_tick, staged},
        time::dusk_of,
        weighing::ResultName,
    };
    use af_sim::ids::Faction;
    use bevy::{ecs::message::MessageCursor, input::ButtonState};

    use super::*;
    use crate::{
        home::{
            KeyHint,
            cards::card_homes::{quiet_say_sim, staged_at},
            home_app_mounting,
            hud::{add_hud, fly_line, fly_to},
            input::isolate_walk_events,
            layout::builtin_table,
            pick::HomeSelection,
            texts,
            trial_card::trial_homes::{LONG_COUNT, bid_sim, trial_sim},
        },
        tests::key,
        widgets::ui_fixtures::{header_of, window_named},
    };

    fn at(index: u8) -> HomeSelection {
        HomeSelection {
            benches: vec![BenchId(index)],
            place: Some(Place::BenchHall(BenchId(index))),
        }
    }

    fn alert_app(which: Staged) -> App {
        alert_app_on(staged(which))
    }

    fn alert_app_on(sim: HomeSim) -> App {
        home_app_mounting(sim, |app| {
            isolate_walk_events(app);
            add_hud(app);
        })
    }

    fn selecting(which: Staged, selection: HomeSelection) -> App {
        let mut app = alert_app(which);
        *app.world_mut().resource_mut::<HomeSelection>() = selection;
        app.update();
        app.update();
        app
    }

    fn single<C: Component>(app: &mut App) -> Entity {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<C>>()
            .single(world)
            .unwrap_or_else(|_| panic!("the screen shows one {}", std::any::type_name::<C>()))
    }

    fn count<C: Component>(app: &mut App) -> usize {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<C>>()
            .iter(world)
            .count()
    }

    fn board_line(app: &mut App, index: u8) -> String {
        let world = app.world_mut();
        world
            .query::<(&BoardFixedLine, &Text)>()
            .iter(world)
            .find_map(|(line, text)| (line.0 == index).then(|| text.0.clone()))
            .unwrap_or_default()
    }

    fn card_line(app: &mut App, card: u8, line: u8) -> String {
        let world = app.world_mut();
        world
            .query::<(&FactionCardText, &Text)>()
            .iter(world)
            .find_map(|(marked, text)| {
                (marked.0 == card && marked.1 == line).then(|| text.0.clone())
            })
            .unwrap_or_default()
    }

    /// The looks sent since `cursor` was taken, in order.
    fn looks_since(app: &mut App, mut cursor: MessageCursor<LookAt>) -> Vec<LookAt> {
        cursor
            .read(app.world().resource::<Messages<LookAt>>())
            .copied()
            .collect()
    }

    fn new_cursor(app: &App) -> MessageCursor<LookAt> {
        app.world()
            .resource::<Messages<LookAt>>()
            .get_cursor_current()
    }

    const SCREEN: Vec2 = Vec2::new(1280.0, 720.0);

    /// A corner node's length, with a percentage taken of `base_px`.
    fn resolved(length: Val, base_px: f32) -> f32 {
        match length {
            Val::Px(px) => px,
            Val::Percent(percent) => base_px * percent / 100.0,
            other => panic!("the corner nodes are set in pixels or percent, not {other:?}"),
        }
    }

    /// The screen rectangle, y down, of a node anchored at the bottom right corner.
    fn bottom_right_rect(node: &Node, size: Vec2) -> Rect {
        let right = SCREEN.x - resolved(node.right, SCREEN.x);
        let bottom = SCREEN.y - resolved(node.bottom, SCREEN.y);
        Rect::new(right - size.x, bottom - size.y, right, bottom)
    }

    /// The node `bundle` spawns, with the padding and border its widget helper adds.
    fn spawned_node(bundle: impl Bundle) -> Node {
        let mut world = World::new();
        let entity = world.spawn(bundle).id();
        world
            .get::<Node>(entity)
            .cloned()
            .expect("a UI bundle has a Node")
    }

    fn expected_look(place: Place) -> [f32; 3] {
        as_meters(fly_to(&builtin_table(), place))
    }

    fn as_meters(look: LookAt) -> [f32; 3] {
        [look.x_m, look.y_m, look.distance_m]
    }

    #[test]
    fn the_notification_keeps_the_table_names_off() {
        let mut world = World::new();
        let chip = world.spawn(Notification).id();
        assert!(world.get::<widgets::KeepLabelsOff>(chip).is_some());
    }

    #[test]
    fn the_selection_panel_stands_clear_of_the_live_key_hint_at_1280_by_720() {
        let hint = KeyHint::live_home();
        let hint_node = spawned_node(widgets::chip_at(hint.node, ()));
        let hint_height = one_line_px(hint.text_px)
            + resolved(hint_node.padding.top, SCREEN.x)
            + resolved(hint_node.padding.bottom, SCREEN.x)
            + resolved(hint_node.border.top, SCREEN.x)
            + resolved(hint_node.border.bottom, SCREEN.x);
        let hint_width = resolved(hint_node.max_width, SCREEN.x);
        let hint_rect = bottom_right_rect(&hint_node, Vec2::new(hint_width, hint_height));

        let panel = spawned_node(widgets::panel_at(panel_node()));
        // The panel grows upward, so it may reach the top of the screen.
        let panel_height = SCREEN.y - resolved(panel.bottom, SCREEN.y);
        let panel_width = resolved(panel.width, SCREEN.x);
        let panel_rect = bottom_right_rect(&panel, Vec2::new(panel_width, panel_height));

        assert!(
            hint_rect.intersect(panel_rect).is_empty(),
            "the hint {hint_rect:?} and the panel {panel_rect:?} overlap"
        );
    }

    #[test]
    fn selecting_bench_one_shows_its_job_and_bench_days() {
        let mut app = selecting(Staged::ShelfDayEight, at(0));
        let window = window_named(&mut app, "selection");
        let header = header_of(&mut app, window);
        assert_eq!(header, single::<SelTitle>(&mut app));
        assert_eq!(texts::<SelTitle>(&mut app), ["Bench 1"]);
        assert_eq!(texts::<SelFaction>(&mut app), ["Tidewardens"]);
        assert_eq!(texts::<SelJob>(&mut app), ["Long Count"]);
        assert_eq!(texts::<SelBenchDays>(&mut app), ["7 / 10"]);
        assert_eq!(texts::<SelDue>(&mut app), ["Proved at dusk, day 10"]);
    }

    #[test]
    fn an_away_bench_hides_the_stop_button() {
        let mut app = selecting(Staged::EditedBoard, at(1));
        let stop = single::<StopButton>(&mut app);
        assert_eq!(
            app.world().get::<Visibility>(stop),
            Some(&Visibility::Hidden)
        );
    }

    #[test]
    fn stop_pushes_one_stop_action() {
        let mut app = selecting(Staged::ShelfDayEight, at(0));
        let stop = single::<StopButton>(&mut app);
        assert_eq!(
            app.world().get::<Visibility>(stop).copied(),
            Some(Visibility::Inherited)
        );

        app.world_mut().trigger(Activate { entity: stop });
        assert_eq!(
            app.world().resource::<HomeGame>().outbox,
            [HomeAction::Stop { bench: BenchId(0) }]
        );
    }

    #[test]
    fn fly_to_hall_sends_one_look_and_no_action() {
        let mut app = selecting(Staged::ShelfDayEight, at(0));
        let button = single::<FlyToButton>(&mut app);
        let cursor = new_cursor(&app);

        app.world_mut().trigger(Activate { entity: button });

        let place = Place::BenchHall(BenchId(0));
        assert_eq!(fly_line(place), "Home fly to bench_hall_1");
        let looks = looks_since(&mut app, cursor);
        assert_eq!(looks.len(), 1);
        assert_eq!(as_meters(looks[0]), expected_look(place));
        assert!(app.world().resource::<HomeGame>().outbox.is_empty());
    }

    #[test]
    fn the_weigh_house_selection_shows_the_board() {
        let mut app = selecting(
            Staged::ShelfDayEight,
            HomeSelection {
                benches: vec![],
                place: Some(Place::WeighHouse),
            },
        );
        assert_eq!(texts::<SelTitle>(&mut app), ["Weigh House board"]);
        let mut fixed = Vec::new();
        for index in 0..BOARD_FIXED_LINES {
            fixed.push(board_line(&mut app, index));
        }
        assert_eq!(fixed, ["Lift 144,000", "Load 131,000", "Headroom 200"]);
        assert_eq!(count::<StartingDiscovery>(&mut app), 12);
        assert_eq!(card_line(&mut app, 0, 0), "Field: Planetary science");
        assert_eq!(count::<StopButton>(&mut app), 0);
    }

    #[test]
    fn a_frame_with_two_days_of_alerts_keeps_their_days_and_newest_first_order() {
        let mut app = alert_app(Staged::ShelfDayEight);
        app.update();
        for (tick, plot) in [(0, 0), (0, 1), (af_home::time::TICKS_PER_DAY, 0)] {
            app.world_mut().write_message(HomeEventMsg {
                tick,
                event: HomeEvent::ShelfBuilt { plot: PlotId(plot) },
            });
        }
        app.update();
        app.update();
        let alerts = app.world().resource::<HomeAlerts>().0.list();
        let ordered: Vec<_> = alerts
            .iter()
            .map(|alert| (alert.day, alert.place))
            .collect();
        assert_eq!(
            ordered,
            [
                (2, Some(Place::Plot(PlotId(0)))),
                (1, Some(Place::Plot(PlotId(1)))),
                (1, Some(Place::Plot(PlotId(0)))),
            ]
        );
    }

    fn alert_words(app: &App) -> Vec<String> {
        let alerts = app.world().resource::<HomeAlerts>().0.list();
        alerts.iter().map(|alert| alert.text.clone()).collect()
    }

    /// The night of day 12, when Bench 1 is idle.
    fn with_a_free_bench_on_the_bar() -> App {
        let mut app = alert_app_on(staged_at(dusk_of(12) + 1));
        app.update();
        let sim = &app.world().resource::<HomeGame>().sim;
        assert!(sim.ledger().benches[0].project.is_none());
        let tick = sim.tick();
        for event in [
            HomeEvent::ShelfBuilt { plot: PlotId(0) },
            HomeEvent::BenchFree { bench: BenchId(0) },
        ] {
            app.world_mut().write_message(HomeEventMsg { tick, event });
        }
        app.update();
        app.update();
        assert_eq!(alert_words(&app)[0], "Bench 1 is free, day 12");
        app
    }

    #[test]
    fn a_bench_that_has_work_again_takes_its_notice_off_the_bar_and_leaves_the_others() {
        let mut app = with_a_free_bench_on_the_bar();
        let job = app.world().resource::<HomeGame>().sim.offers(BenchId(0))[0].clone();
        let bench = BenchId(0);
        app.world_mut()
            .resource_mut::<HomeGame>()
            .outbox
            .push(HomeAction::Assign { bench, job });
        for _ in 0..3 {
            app.update();
        }

        let sim = &app.world().resource::<HomeGame>().sim;
        assert!(sim.ledger().benches[0].project.is_some());
        let words = alert_words(&app);
        assert_eq!(words.len(), 1, "{words:?}");
        assert!(!words[0].contains("is free"), "{words:?}");
    }

    #[test]
    fn a_notice_of_a_free_bench_stays_while_the_bench_is_idle() {
        let mut app = with_a_free_bench_on_the_bar();
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(alert_words(&app)[0], "Bench 1 is free, day 12");
    }

    #[test]
    fn naming_the_use_takes_its_alert_off_the_bar_and_leaves_the_others() {
        let mut app = alert_app_on(quiet_say_sim());
        app.update();
        let sim = &app.world().resource::<HomeGame>().sim;
        let (tick, asked) = (sim.tick(), sim.ledger().prompts[0].clone());
        assert!(matches!(asked, Prompt::QuietSay { .. }));
        for event in [
            HomeEvent::ShelfBuilt { plot: PlotId(0) },
            HomeEvent::PromptOpened(asked),
        ] {
            app.world_mut().write_message(HomeEventMsg { tick, event });
        }
        app.update();
        app.update();
        let before = alert_words(&app);
        assert_eq!(before.len(), 2);
        assert_eq!(before[0], "A finding waits for its use, day 26");

        app.world_mut()
            .resource_mut::<HomeGame>()
            .outbox
            .push(HomeAction::NameQuietArea { area: Area::War });
        for _ in 0..3 {
            app.update();
        }

        let quiet_says = &app.world().resource::<HomeGame>().sim.ledger().quiet_says;
        assert_eq!(quiet_says.len(), 1, "the use is named");
        assert_eq!(alert_words(&app), before[1..]);
        assert_eq!(count::<AlertButton>(&mut app), 1);
        assert_eq!(texts::<NotificationText>(&mut app), before[1..]);
    }

    fn raise(app: &mut App, events: Vec<HomeEvent>) {
        let tick = app.world().resource::<HomeGame>().sim.tick();
        for event in events {
            app.world_mut().write_message(HomeEventMsg { tick, event });
        }
        app.update();
        app.update();
    }

    #[test]
    fn answering_the_trial_takes_its_alert_off_the_bar() {
        let mut app = alert_app_on(trial_sim());
        app.update();
        let discovery = LONG_COUNT.to_owned();
        let asked = Prompt::Trial {
            discovery: discovery.clone(),
        };
        raise(&mut app, vec![HomeEvent::PromptOpened(asked)]);
        assert_eq!(alert_words(&app), ["A Trial asks: open or closed, day 5"]);
        let alerts = app.world().resource::<HomeAlerts>().0.list();
        assert_eq!(alerts[0].place, Some(Place::BenchHall(BenchId(0))));

        let chosen = HomeEvent::TrialChosen {
            discovery,
            manner: TrialManner::Closed,
            by_default: true,
        };
        raise(&mut app, vec![chosen]);
        assert_eq!(alert_words(&app), Vec::<String>::new());
    }

    #[test]
    fn answering_an_event_takes_its_alert_off_the_bar() {
        const HARVEST: &str = "bumper-harvest";
        let mut sim = staged_at(dusk_of(12) + 1);
        open_event(&mut sim, HARVEST);
        let mut app = alert_app_on(sim);
        app.update();
        let asked = Prompt::Event { id: HARVEST.into() };
        raise(&mut app, vec![HomeEvent::PromptOpened(asked.clone())]);
        assert_eq!(alert_words(&app), ["Bumper harvest, day 12"]);

        let answer = HomeAction::AnswerEvent {
            id: HARVEST.into(),
            choice: "share".into(),
            bench: None,
            project: None,
        };
        let mut game = app.world_mut().resource_mut::<HomeGame>();
        game.outbox.push(answer);
        for _ in 0..3 {
            app.update();
        }

        let game = app.world().resource::<HomeGame>();
        assert!(
            !game.sim.ledger().prompts.contains(&asked),
            "it is answered"
        );
        assert_eq!(alert_words(&app), Vec::<String>::new());
    }

    #[test]
    fn each_answer_takes_the_alert_of_its_own_question() {
        let mut app = alert_app_on(trial_sim());
        app.update();
        let ledger = app.world().resource::<HomeGame>().sim.ledger();
        let project = *ledger.projects.keys().next().expect("a topic at work");
        let answers = [
            (
                Prompt::Leads { project },
                HomeEvent::LeadPicked {
                    project,
                    card: LONG_COUNT.into(),
                    by_default: true,
                },
            ),
            (
                Prompt::Tender,
                HomeEvent::TenderFiled {
                    faction: Faction::Tidewardens,
                    area: Area::People,
                    by_keepers: true,
                },
            ),
            (Prompt::Call, HomeEvent::Called),
            (
                Prompt::AwaitResult,
                HomeEvent::WeighingRecorded {
                    result: ResultName::Weighed,
                },
            ),
            (Prompt::Close, HomeEvent::MonthClosed),
        ];
        let questions = answers.iter().map(|(asked, _)| asked.clone());
        raise(&mut app, questions.map(HomeEvent::PromptOpened).collect());
        let mut left = alert_words(&app);
        assert_eq!(left.len(), answers.len());
        for (asked, answer) in answers {
            raise(&mut app, vec![answer]);
            left.pop();
            assert_eq!(alert_words(&app), left, "{asked:?} is answered");
        }
    }

    #[test]
    fn a_bid_has_words_of_its_own_and_goes_with_its_answer() {
        let mut app = alert_app_on(bid_sim());
        app.update();
        let asked = app.world().resource::<HomeGame>().sim.ledger().prompts[0].clone();
        raise(&mut app, vec![HomeEvent::PromptOpened(asked)]);
        assert_eq!(alert_words(&app), ["A rival bids for your finding, day 26"]);

        app.world_mut()
            .resource_mut::<HomeGame>()
            .outbox
            .push(HomeAction::NameQuietArea { area: Area::Planet });
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(alert_words(&app), Vec::<String>::new());
    }

    #[test]
    fn the_proof_after_an_open_trial_tells_of_the_trust_and_after_a_closed_one_does_not() {
        for (manner, told) in [(TrialManner::Open, 1), (TrialManner::Closed, 0)] {
            let mut sim = trial_sim();
            let discovery = LONG_COUNT.to_owned();
            act_accepted(&mut sim, HomeAction::ChooseTrial { discovery, manner });
            run_to_tick(&mut sim, dusk_of(10));
            sim.step(&[]);
            let proof = sim.events().to_vec();
            let mut app = alert_app_on(sim);
            app.update();
            raise(&mut app, proof);

            let line = "Ironcrown Trust +1 for the open Trial, day 10";
            let lines = alert_words(&app);
            let said = lines.iter().filter(|words| *words == line).count();
            assert_eq!(said, told, "{manner:?}: {lines:?}");
        }
    }

    #[test]
    fn tab_flies_to_the_newest_alert_and_a_click_removes_it() {
        let mut app = alert_app(Staged::ShelfDayEight);
        app.update();
        let tick = app.world().resource::<HomeGame>().sim.tick();
        app.world_mut().write_message(HomeEventMsg {
            tick,
            event: HomeEvent::ShelfBuilt { plot: PlotId(0) },
        });
        app.update();
        app.update();
        assert_eq!(app.world().resource::<HomeAlerts>().0.list().len(), 1);
        assert_eq!(count::<AlertButton>(&mut app), 1);

        let place = Place::Plot(PlotId(0));
        let cursor = new_cursor(&app);
        key(&mut app, KeyCode::Tab, ButtonState::Pressed);
        app.update();
        key(&mut app, KeyCode::Tab, ButtonState::Released);
        let looks = looks_since(&mut app, cursor);
        assert_eq!(looks.len(), 1);
        assert_eq!(as_meters(looks[0]), expected_look(place));
        assert_eq!(fly_line(place), "Home fly to plot_1");
        assert_eq!(app.world().resource::<HomeAlerts>().0.list().len(), 1);

        let button = single::<AlertButton>(&mut app);
        let cursor = new_cursor(&app);
        app.world_mut().trigger(Activate { entity: button });
        assert!(app.world().resource::<HomeAlerts>().0.list().is_empty());
        let looks = looks_since(&mut app, cursor);
        assert_eq!(looks.len(), 1);
        assert_eq!(as_meters(looks[0]), expected_look(place));

        app.update();
        assert_eq!(count::<AlertButton>(&mut app), 0);
    }
}
