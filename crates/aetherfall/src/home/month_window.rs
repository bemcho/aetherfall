//! The window "The Month": the purse of every day so far over the calendar of the Month, and under
//! it the day book, a row a day. It reads the day book, the Docket and the Aim, and reckons nothing.
//!
//! The key, a click on the Docket's title or the hint line opens it. It opens on today. A day
//! that is pointed at or chosen says its words; a click on a day or the left and right arrows
//! choose one, and the list goes to it. While it is closed or put away none of it runs.

mod chart;
mod list;
#[cfg(test)]
mod tests;

use af_home::time::Day;
use bevy::{
    ecs::system::SystemParam,
    picking::events::{PointerClick, PointerOut, PointerOver},
    prelude::*,
    ui::UiScale,
    ui_widgets::Activate,
    window::PrimaryWindow,
};
use gt_hud::keys_on_world;
use gt_settings::{Actions, settings_closed};

pub(super) use self::{chart::DayCell, list::DayList};
use self::{
    chart::{
        AXIS_HEIGHT_PX, ChartLook, KEY_HEIGHT_PX, NUMBERS_HEIGHT_PX, spawn_key, spawn_picture,
    },
    list::{DayNumber, ListLook, ListScrollbar, ListedDay, spawn_list_frame, spawn_rows},
};
use super::{
    BELOW_TOP_ROW_PX, HomeMode, HomeScene, HomeSystems,
    driver::{HomeGame, HomeLook},
    escape::{ClosesOnEscape, EscapePressed},
    month_words::{date_words, day_words},
    next_step_line::HintRoom,
    text::HomeText,
    ui_toggle::{HomeWindows, OpenInFull, WindowButtonsSlot, WindowsInFull, home_ui_shown},
};
use crate::{
    Action, AppState,
    camera::a_card_picks_with_the_arrows,
    pause::pause_closed,
    ui_theme::{ACTION_HEIGHT_PX, CAPTION_PX, SURFACE_BORDER_PX, UiFont, UiTheme},
    widgets::{self, Draggable, PANEL_MARGIN_PX, WindowHeader, icon_button, ui_rect},
};

pub(super) const MONTH_WINDOW: Draggable = Draggable("month");
/// Over the Docket and the board, under every card.
const WINDOW_LAYER: i32 = 5;

const WIDTH_PX: f32 = 777.0;
const HEIGHT_PX: f32 = 475.0;
/// Clear of the buttons that hang beside the Docket.
const LEFT_PX: f32 = 272.0;
/// Under the date and the hint line.
const TOP_PX: f32 = 92.0;
const LOW_VIEW_TOP_PX: f32 = 88.0;
const FOOT_ROOM_PX: f32 = 7.0;
const INSET_PX: f32 = 14.0;
const HEAD_PAD_PX: f32 = 5.0;
const TITLE_PX: f32 = 15.0;
const RULE_ROOM_PX: f32 = 4.0;
const CHART_HEIGHT_PX: f32 = 150.0;
const LOW_VIEW_CHART_PX: f32 = 60.0;
const MIN_CHART_PX: f32 = 24.0;
/// A view lower than this has the small picture and the close rows.
const LOW_VIEW_PX: f32 = 600.0;
const ROW_PX: f32 = 24.0;
const LOW_VIEW_ROW_PX: f32 = 20.0;
/// The window keeps its picture and two rows even where that covers the date.
const MIN_HEIGHT_PX: f32 = 200.0;
const CLOSE_ICON_PX: f32 = 12.0;
const CLOSE_LINE_PX: f32 = 2.0;

/// Whether the window is open and which day it speaks of. A new or loaded Month closes it.
#[derive(Resource, Default, PartialEq, Debug)]
pub(super) struct MonthView {
    is_open: bool,
    chosen: Option<Day>,
    pointed: Option<Day>,
    /// The chosen day, until the list has gone to it.
    goes_to: Option<Day>,
}

impl MonthView {
    /// The day whose words stand over the axis.
    fn told_day(&self) -> Option<Day> {
        self.pointed.or(self.chosen)
    }

    /// The list goes to `day`, also where it was chosen before.
    fn choose(&mut self, day: Day) {
        self.chosen = Some(day);
        self.goes_to = Some(day);
    }
}

/// Asks for the window, in full.
#[derive(Event)]
pub(super) struct OpenTheMonth;

/// Asks whether the player sees the window whole. While they do, the arrows and, on foot, the
/// pointer are for it. F1 and the window's own Minimize and Hide put it out of view.
#[derive(SystemParam)]
pub(crate) struct MonthInView<'w, 's> {
    view: Option<Res<'w, MonthView>>,
    mode: Option<Res<'w, HomeMode>>,
    all: Option<Res<'w, HomeWindows>>,
    each: WindowsInFull<'w, 's>,
}

impl MonthInView<'_, '_> {
    pub(crate) fn is_in_view(&self) -> bool {
        self.view.as_ref().is_some_and(|view| view.is_open)
            && self
                .mode
                .as_ref()
                .is_none_or(|mode| **mode == HomeMode::Live)
            && self
                .all
                .as_ref()
                .is_none_or(|all| **all == HomeWindows::Shown)
            && self.each.shows(MONTH_WINDOW)
    }
}

fn month_in_view(month: MonthInView) -> bool {
    month.is_in_view()
}

#[derive(Component)]
struct MonthWindow;

#[derive(Component)]
struct MonthDate;

/// The picture's node, which `ChartLook` says what it shows.
#[derive(Component)]
struct Chart;

#[derive(Component)]
pub(super) struct CloseTheMonth;

/// The words of the day that is pointed at or chosen, over the axis.
#[derive(Component, PartialEq, Clone, Debug)]
struct DayChip {
    day: Day,
    words: String,
}

pub(super) fn add_month_window(app: &mut App) {
    app.init_resource::<MonthView>()
        .add_observer(open_the_month)
        .add_systems(OnExit(AppState::Home), close_the_month)
        .add_systems(
            Update,
            (
                toggle_on_the_key.run_if(keys_on_world()),
                choose_with_the_arrows
                    .run_if(keys_on_world())
                    .run_if(not(a_card_picks_with_the_arrows))
                    .run_if(month_in_view),
            )
                .in_set(HomeSystems::Input)
                .run_if(resource_exists::<HomeGame>)
                .run_if(pause_closed)
                .run_if(settings_closed())
                .run_if(home_ui_shown),
        )
        .add_systems(
            Update,
            (
                raise_or_drop_the_window,
                (
                    fit_the_window,
                    draw_the_month,
                    tell_the_day,
                    mark_the_day,
                    bring_the_chosen_day_into_view,
                    show_the_scrollbar_of_a_long_list,
                )
                    .chain()
                    .run_if(month_in_view),
            )
                .chain()
                .in_set(HomeSystems::Sync)
                .run_if(resource_exists::<HomeGame>),
        );
}

fn open_the_month(_ask: On<OpenTheMonth>, mut view: ResMut<MonthView>, mut commands: Commands) {
    if !view.is_open {
        *view = MonthView {
            is_open: true,
            ..default()
        };
        info!("Home: The Month is open");
    }
    commands.trigger(OpenInFull(MONTH_WINDOW));
}

fn close_the_month(mut view: ResMut<MonthView>) {
    view.set_if_neq(MonthView::default());
}

fn toggle_on_the_key(
    actions: Res<Actions<Action>>,
    in_full: WindowsInFull,
    mut view: ResMut<MonthView>,
    mut commands: Commands,
) {
    if !actions.just_pressed(Action::HomeMonth) {
        return;
    }
    if view.is_open && in_full.shows(MONTH_WINDOW) {
        *view = MonthView::default();
    } else {
        commands.trigger(OpenTheMonth);
    }
}

/// From today, or from the day that is chosen, one day back or on.
fn choose_with_the_arrows(
    keys: Res<ButtonInput<KeyCode>>,
    game: Res<HomeGame>,
    mut view: ResMut<MonthView>,
) {
    let by = if keys.just_pressed(KeyCode::ArrowLeft) {
        -1
    } else if keys.just_pressed(KeyCode::ArrowRight) {
        1
    } else {
        return;
    };
    let from = view.chosen.unwrap_or(game.sim.day());
    view.choose(day_beside(from, by, game.sim.data().clock.month_days));
    // The pointer still rests where it was; the key speaks last.
    view.pointed = None;
}

/// A Month at its close stands at the dawn after `last`.
fn day_beside(from: Day, by: i16, last: Day) -> Day {
    from.saturating_add_signed(by).clamp(1, last)
}

/// The view in UI pixels, from the primary window: the root of a window that is about to open has no
/// measured size yet.
#[derive(SystemParam)]
struct Screen<'w, 's> {
    windows: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    scale: Option<Res<'w, UiScale>>,
    hint: Option<Res<'w, HintRoom>>,
}

/// What a view leaves for the window.
#[derive(Clone, Copy, PartialEq, Debug)]
struct View {
    size: Vec2,
    /// The hint line, one line high or two, ends here.
    hint_foot_px: f32,
}

impl Screen<'_, '_> {
    fn view(&self) -> Option<View> {
        let window = self.windows.single().ok()?;
        let scale = self.scale.as_ref().map_or(1., |scale| scale.0);
        let hint = self.hint.as_ref().map_or(0., |room| room.below_top_row_px);
        Some(View {
            size: window.size() / scale,
            hint_foot_px: BELOW_TOP_ROW_PX + hint,
        })
    }
}

/// The window's own place and the sizes of its parts in a view.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Fit {
    left_px: f32,
    top_px: f32,
    width_px: f32,
    height_px: f32,
    chart_height_px: f32,
    row_px: f32,
}

impl Fit {
    fn in_view(
        View {
            size: view,
            hint_foot_px,
        }: View,
    ) -> Self {
        let is_low = view.y < LOW_VIEW_PX;
        let (top, chart, row_px) = if is_low {
            (LOW_VIEW_TOP_PX, LOW_VIEW_CHART_PX, LOW_VIEW_ROW_PX)
        } else {
            (TOP_PX, CHART_HEIGHT_PX, ROW_PX)
        };
        let width_px = WIDTH_PX.min(view.x - 2. * PANEL_MARGIN_PX);
        let right_limit = view.x - PANEL_MARGIN_PX - width_px;
        let left_px = ((view.x - width_px) / 2.)
            .floor()
            .max(LEFT_PX)
            .min(right_limit);
        let top_px = top
            .max(hint_foot_px)
            .min(view.y - FOOT_ROOM_PX - MIN_HEIGHT_PX)
            .max(0.);
        let height_px = HEIGHT_PX.min(view.y - FOOT_ROOM_PX - top_px);
        let room_for_chart =
            height_px - FIXED_HEIGHT_PX - 2. * row_px - crate::ui_theme::whole_rows::FADE_PX;
        Self {
            left_px,
            top_px,
            width_px,
            height_px,
            chart_height_px: chart.min(room_for_chart).max(MIN_CHART_PX),
            row_px,
        }
    }

    fn inner_width_px(self) -> f32 {
        self.width_px - 2. * (INSET_PX + SURFACE_BORDER_PX)
    }
}

/// Everything above the list but the picture.
const FIXED_HEIGHT_PX: f32 = HEAD_PAD_PX
    + ACTION_HEIGHT_PX
    + AXIS_HEIGHT_PX
    + NUMBERS_HEIGHT_PX
    + KEY_HEIGHT_PX
    + 2. * RULE_ROOM_PX
    + 2. * SURFACE_BORDER_PX;

fn raise_or_drop_the_window(
    view: Res<MonthView>,
    windows: Query<Entity, With<MonthWindow>>,
    screen: Screen,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
    mut commands: Commands,
) {
    match (view.is_open, windows.single()) {
        (true, Err(_)) => {
            if let Some(view) = screen.view() {
                spawn_window(&mut commands, Fit::in_view(view), &theme, &look.text);
            }
        }
        (false, Ok(window)) => commands.entity(window).despawn(),
        (true, Ok(_)) | (false, Err(_)) => {}
    }
}

fn spawn_window(commands: &mut Commands, fit: Fit, theme: &UiTheme, t: &HomeText) {
    let frame = Node {
        position_type: PositionType::Absolute,
        left: px(fit.left_px),
        top: px(fit.top_px),
        width: px(fit.width_px),
        height: px(fit.height_px),
        flex_direction: FlexDirection::Column,
        padding: UiRect {
            top: px(HEAD_PAD_PX),
            bottom: px(0),
            ..UiRect::all(px(INSET_PX))
        },
        ..default()
    };
    commands
        .spawn((
            MonthWindow,
            MONTH_WINDOW,
            HomeScene,
            ClosesOnEscape,
            GlobalZIndex(WINDOW_LAYER),
            widgets::dialog_at(frame),
        ))
        .observe(close_on_escape)
        .with_children(|window| {
            spawn_heading(window, theme, t);
            window
                .spawn((Chart, chart_node(fit), Pickable::IGNORE))
                .observe(point_at_a_day)
                .observe(leave_a_day)
                .observe(choose_a_day);
            spawn_key(window, theme, t);
            spawn_rule(window);
            spawn_list_frame(window);
        });
}

fn spawn_heading(window: &mut ChildSpawnerCommands, theme: &UiTheme, t: &HomeText) {
    let date = Node {
        min_width: px(0),
        overflow: Overflow::clip_x(),
        ..default()
    };
    let gap = Node {
        flex_grow: 1.,
        ..default()
    };
    window
        .spawn((WindowHeader, widgets::action_row()))
        .with_children(|bar| {
            bar.spawn(widgets::label(
                theme,
                t.line("month.title"),
                TITLE_PX,
                UiFont::Heading,
                UiTheme::PRIMARY_TEXT,
            ));
            bar.spawn((date, Pickable::IGNORE))
                .with_child((MonthDate, small_figure(theme, "", UiTheme::SECONDARY_TEXT)));
            bar.spawn((gap, WindowButtonsSlot, Pickable::IGNORE));
            bar.spawn(icon_button(CloseTheMonth, ACTION_HEIGHT_PX, close_icon()))
                .observe(close_on_the_button);
        });
}

/// Two bars across each other, in the style of the icons of Minimize and Hide.
fn close_icon() -> impl Bundle {
    let bar = |turn: f32| {
        (
            Node {
                position_type: PositionType::Absolute,
                top: px((CLOSE_ICON_PX - CLOSE_LINE_PX) / 2.),
                width: px(CLOSE_ICON_PX),
                height: px(CLOSE_LINE_PX),
                ..default()
            },
            BackgroundColor(UiTheme::PRIMARY_TEXT),
            UiTransform::from_rotation(Rot2::degrees(turn)),
            Pickable::IGNORE,
        )
    };
    (
        Node {
            width: px(CLOSE_ICON_PX),
            height: px(CLOSE_ICON_PX),
            ..default()
        },
        Pickable::IGNORE,
        children![bar(45.), bar(-45.)],
    )
}

fn chart_node(fit: Fit) -> Node {
    Node {
        height: px(fit.chart_height_px + AXIS_HEIGHT_PX + NUMBERS_HEIGHT_PX),
        flex_shrink: 0.,
        ..default()
    }
}

fn spawn_rule(window: &mut ChildSpawnerCommands) {
    window.spawn((
        Node {
            height: px(SURFACE_BORDER_PX),
            margin: UiRect::vertical(px(RULE_ROOM_PX)),
            flex_shrink: 0.,
            ..default()
        },
        BackgroundColor(UiTheme::PANEL_BORDER),
        Pickable::IGNORE,
    ));
}

fn small_figure(theme: &UiTheme, words: impl Into<String>, ink: Color) -> impl Bundle {
    widgets::label(theme, words, CAPTION_PX, UiFont::Mono, ink)
}

fn close_on_escape(_escape: On<EscapePressed>, view: ResMut<MonthView>) {
    close_the_month(view);
}

fn close_on_the_button(_activate: On<Activate>, view: ResMut<MonthView>) {
    close_the_month(view);
}

/// Another size of the screen puts the window back in its own place, unless the player has moved
/// it: `keep_moved_windows_in_place` holds that one.
fn fit_the_window(
    screen: Screen,
    mut last_fit: Local<Option<Fit>>,
    mut windows: Query<&mut Node, (With<MonthWindow>, Without<Chart>)>,
    mut charts: Query<&mut Node, With<Chart>>,
) {
    let fit = screen.view().map(Fit::in_view);
    if *last_fit == fit {
        return;
    }
    *last_fit = fit;
    let Some(fit) = fit else {
        return;
    };
    for mut node in &mut windows {
        node.left = px(fit.left_px);
        node.top = px(fit.top_px);
        node.width = px(fit.width_px);
        node.height = px(fit.height_px);
    }
    for mut chart in &mut charts {
        chart.set_if_neq(chart_node(fit));
    }
}

/// Reads the Month again after a step, a command or a load, or at another size, and draws the parts
/// whose look is another one.
fn draw_the_month(
    (game, look, theme): (Res<HomeGame>, Res<HomeLook>, Res<UiTheme>),
    screen: Screen,
    mut last_view: Local<Option<View>>,
    charts: Query<(Entity, Option<&ChartLook>), With<Chart>>,
    lists: Query<(Entity, Option<&ListLook>), With<DayList>>,
    mut dates: Query<&mut Text, With<MonthDate>>,
    mut commands: Commands,
) {
    let (Ok((chart, drawn)), Ok((list, written))) = (charts.single(), lists.single()) else {
        return;
    };
    let view = screen.view();
    let is_as_drawn = drawn.is_some() && *last_view == view;
    if is_as_drawn && !game.is_changed() && !look.is_changed() {
        return;
    }
    let Some(fit) = view.map(Fit::in_view) else {
        return;
    };
    *last_view = view;
    let t = &look.text;
    for mut date in &mut dates {
        date.set_if_neq(Text(date_words(&game.sim, t)));
    }
    let picture = ChartLook::of(&game.sim, fit);
    if drawn != Some(&picture) {
        commands
            .entity(chart)
            .despawn_children()
            .with_children(|chart| {
                spawn_picture(chart, &picture, &theme, t);
            })
            .insert(picture);
    }
    let rows = ListLook::of(&game.sim, t, fit);
    if written != Some(&rows) {
        commands
            .entity(list)
            .despawn_children()
            .with_children(|list| spawn_rows(list, &rows, &theme, t))
            .insert(rows);
    }
}

fn point_at_a_day(over: On<PointerOver>, cells: Query<&DayCell>, mut view: ResMut<MonthView>) {
    if let Ok(cell) = cells.get(over.original_event_target()) {
        view.pointed = Some(cell.0);
    }
}

fn leave_a_day(out: On<PointerOut>, cells: Query<&DayCell>, mut view: ResMut<MonthView>) {
    let left = cells.get(out.original_event_target()).map(|cell| cell.0);
    // The pointer may be on the next day before it has left this one.
    if left.is_ok() && view.pointed == left.ok() {
        view.pointed = None;
    }
}

fn choose_a_day(click: On<PointerClick>, cells: Query<&DayCell>, mut view: ResMut<MonthView>) {
    if click.button != PointerButton::Primary {
        return;
    }
    if let Ok(cell) = cells.get(click.original_event_target()) {
        view.choose(cell.0);
    }
}

/// Puts the words of the pointed or chosen day over the axis, on the side of the day where there is
/// more room. A picture that was drawn again has lost them.
fn tell_the_day(
    view: Res<MonthView>,
    (game, look, theme): (Res<HomeGame>, Res<HomeLook>, Res<UiTheme>),
    charts: Query<(Entity, &ChartLook)>,
    chips: Query<(Entity, &DayChip)>,
    mut commands: Commands,
) {
    let Ok((chart, picture)) = charts.single() else {
        return;
    };
    let told = view.told_day().and_then(|day| picture.day(day));
    let wanted = told.map(|day| DayChip {
        day: day.day,
        words: day_words(day, &game.sim, &look.text),
    });
    let shown = chips.single().ok();
    if shown.map(|(_, chip)| chip) == wanted.as_ref() {
        return;
    }
    if let Some((chip, _)) = shown {
        commands.entity(chip).despawn();
    }
    if let Some(chip) = wanted {
        let place = picture.place_beside(chip.day);
        let words = widgets::wrapped_label(
            &theme,
            &chip.words,
            UiTheme::HUD_SMALL_PX,
            UiFont::Body,
            UiTheme::PRIMARY_TEXT,
        );
        commands.spawn((
            chip,
            ChildOf(chart),
            ZIndex(1),
            widgets::chip_at(place, words),
        ));
    }
}

/// The number of the told day wears the accent in the list too.
fn mark_the_day(
    view: Res<MonthView>,
    days: Query<&ListedDay>,
    parents: Query<&ChildOf>,
    mut numbers: Query<(Entity, &mut TextColor), With<DayNumber>>,
) {
    let told = view.told_day();
    for (number, mut ink) in &mut numbers {
        let row = parents
            .iter_ancestors(number)
            .find_map(|row| days.get(row).ok());
        let is_told = row.zip(told).is_some_and(|(row, day)| row.holds(day));
        ink.set_if_neq(TextColor(if is_told {
            UiTheme::ACCENT
        } else {
            UiTheme::SECONDARY_TEXT
        }));
    }
}

/// Scrolls the list to the day that has just been chosen. A day to come has no row.
fn bring_the_chosen_day_into_view(
    mut view: ResMut<MonthView>,
    rows: Query<(&ListedDay, &ComputedNode, &UiGlobalTransform)>,
    mut lists: Query<(&ComputedNode, &UiGlobalTransform, &mut ScrollPosition), With<DayList>>,
) {
    let Some(day) = view.goes_to else {
        return;
    };
    view.goes_to = None;
    let row = rows.iter().find(|(row, ..)| row.holds(day));
    let (Some((_, row, row_centre)), Ok((list, list_centre, mut scroll))) =
        (row, lists.single_mut())
    else {
        return;
    };
    let below_the_top = ui_rect(row, row_centre).min.y - ui_rect(list, list_centre).min.y;
    scroll.y = (scroll.y + below_the_top).clamp(0., furthest_scroll(list));
}

/// How far the list can go: its rows beyond its own height.
fn furthest_scroll(list: &ComputedNode) -> f32 {
    let hidden = list.content_size().y - list.size().y;
    (hidden * list.inverse_scale_factor()).max(0.)
}

fn show_the_scrollbar_of_a_long_list(
    lists: Query<&ComputedNode, With<DayList>>,
    mut bars: Query<&mut Visibility, With<ListScrollbar>>,
) {
    let is_long = lists.iter().any(|list| furthest_scroll(list) > 0.);
    for mut bar in &mut bars {
        bar.set_if_neq(if is_long {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}
