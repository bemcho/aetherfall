//! The list under the picture: a row a day, newest first, quiet days in one, and what changed below
//! the day's words in its colour.

use af_home::{sim::HomeSim, time::Day};
use bevy::{
    prelude::*,
    ui_widgets::{ControlOrientation, ScrollArea, Scrollbar, ScrollbarThumb},
};

use super::{Fit, small_figure};
use crate::{
    home::{
        hud_alerts::one_line_px,
        month_words::{Change, DayRow, beginning_words, day_rows},
        text::HomeText,
    },
    ui_theme::{ACTION_GAP_PX, UiFont, UiTheme, whole_rows},
    widgets,
};

/// As wide as "25 to 26" and a gap.
const DAYS_WIDTH_PX: f32 = 66.0;
const SCROLLBAR_PX: f32 = 5.0;
const SCROLLBAR_ROOM_PX: f32 = 14.0;
const SCROLLBAR_MIN_PX: f32 = 24.0;

/// Everything the list shows. It is written again only when this changes.
#[derive(Component, Clone, PartialEq, Debug)]
pub(super) struct ListLook {
    rows: Vec<DayRow>,
    beginning: Option<String>,
    row_px: f32,
}

impl ListLook {
    pub(super) fn of(sim: &HomeSim, t: &HomeText, fit: Fit) -> Self {
        Self {
            rows: day_rows(sim, t),
            beginning: beginning_words(sim, t),
            row_px: fit.row_px,
        }
    }
}

/// The part of the list that scrolls. It stays while its rows are written again, and so does its
/// scroll.
#[derive(Component)]
pub(in crate::home) struct DayList;

/// The rows and nothing else, so that they can be written again.
#[derive(Component)]
pub(super) struct ListedDay {
    first: Day,
    last: Day,
}

impl ListedDay {
    pub(super) fn holds(&self, day: Day) -> bool {
        (self.first..=self.last).contains(&day)
    }
}

/// The number of a listed day, which marks the day that is pointed at or chosen.
#[derive(Component)]
pub(super) struct DayNumber;

#[derive(Component)]
pub(super) struct ListScrollbar;

/// The list's place, empty: its viewport, the fade at its foot and the bar beside it.
pub(super) fn spawn_list_frame(window: &mut ChildSpawnerCommands) {
    let frame = Node {
        flex_grow: 1.,
        flex_basis: px(0),
        min_height: px(0),
        ..default()
    };
    window
        .spawn((frame, Pickable::IGNORE))
        .with_children(|frame| {
            let viewport = Node {
                width: percent(100),
                flex_direction: FlexDirection::Column,
                overflow: Overflow::scroll_y(),
                padding: UiRect::right(px(SCROLLBAR_ROOM_PX)),
                ..default()
            };
            let list = frame
                .spawn((DayList, ScrollArea, viewport, Pickable::default()))
                .id();
            frame.spawn(whole_rows::bottom_fade(list, 0., 0.));
            spawn_scrollbar(frame, list);
        });
}

fn spawn_scrollbar(frame: &mut ChildSpawnerCommands, list: Entity) {
    let track = Node {
        position_type: PositionType::Absolute,
        right: px(0),
        top: px(ACTION_GAP_PX / 2.),
        bottom: px(whole_rows::FADE_PX),
        width: px(SCROLLBAR_PX),
        ..default()
    };
    frame.spawn((
        ListScrollbar,
        Scrollbar::new(list, ControlOrientation::Vertical, SCROLLBAR_MIN_PX),
        track,
        children![(
            ScrollbarThumb {
                border_radius: BorderRadius::MAX,
                ..default()
            },
            BackgroundColor(UiTheme::SECONDARY_TEXT),
        )],
    ));
}

pub(super) fn spawn_rows(
    list: &mut ChildSpawnerCommands,
    look: &ListLook,
    theme: &UiTheme,
    t: &HomeText,
) {
    for row in &look.rows {
        spawn_row(list, row, look.row_px, theme, t);
    }
    if let Some(words) = &look.beginning {
        let below_the_rows = Node {
            margin: UiRect::top(px(ACTION_GAP_PX / 2.)),
            flex_shrink: 0.,
            ..default()
        };
        list.spawn((below_the_rows, Pickable::IGNORE))
            .with_child(widgets::wrapped_label(
                theme,
                words,
                UiTheme::HUD_SMALL_PX,
                UiFont::Body,
                UiTheme::SECONDARY_TEXT,
            ));
    }
}

fn spawn_row(
    list: &mut ChildSpawnerCommands,
    row: &DayRow,
    row_px: f32,
    theme: &UiTheme,
    t: &HomeText,
) {
    let line = Node {
        min_height: px(row_px),
        align_items: AlignItems::FlexStart,
        column_gap: px(ACTION_GAP_PX),
        flex_shrink: 0.,
        ..default()
    };
    let day = ListedDay {
        first: row.first,
        last: row.last,
    };
    list.spawn((day, line, Pickable::IGNORE))
        .with_children(|line| {
            let days_width = px(DAYS_WIDTH_PX - ACTION_GAP_PX);
            line.spawn((beside_the_first_line(days_width), Pickable::IGNORE))
                .with_children(|cell| {
                    let days = row.days(t);
                    cell.spawn((
                        DayNumber,
                        small_figure(theme, days, UiTheme::SECONDARY_TEXT),
                    ));
                });
            line.spawn((words_column(), Pickable::IGNORE))
                .with_children(|column| {
                    column.spawn(widgets::wrapped_label(
                        theme,
                        &row.told,
                        UiTheme::HUD_TEXT_PX,
                        UiFont::Body,
                        UiTheme::PRIMARY_TEXT,
                    ));
                    spawn_changes(column, &row.changes, theme);
                });
            line.spawn((beside_the_first_line(auto()), Pickable::IGNORE))
                .with_child(small_figure(theme, &row.aether, UiTheme::PRIMARY_TEXT));
        });
}

/// As high as the first line of the row's words, whose letters are larger: a figure stands at its
/// foot. `AlignItems::Baseline` would set it beside the last line: to the layout, the baseline of a
/// text is its foot.
fn beside_the_first_line(width: Val) -> Node {
    Node {
        width,
        height: px(one_line_px(UiTheme::HUD_TEXT_PX)),
        align_items: AlignItems::FlexEnd,
        flex_shrink: 0.,
        ..default()
    }
}

fn words_column() -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        flex_grow: 1.,
        flex_basis: px(0),
        min_width: px(0),
        ..default()
    }
}

fn spawn_changes(column: &mut ChildSpawnerCommands, changes: &[Change], theme: &UiTheme) {
    let Some(last) = changes.len().checked_sub(1) else {
        return;
    };
    let line = Node {
        flex_wrap: FlexWrap::Wrap,
        column_gap: px(ACTION_GAP_PX),
        ..default()
    };
    column
        .spawn((line, Pickable::IGNORE))
        .with_children(|line| {
            for (index, change) in changes.iter().enumerate() {
                let comma = if index < last { "," } else { "" };
                let words = format!("{}{comma}", change.words);
                line.spawn(small_figure(theme, words, ink_of(change)));
            }
        });
}

fn ink_of(change: &Change) -> Color {
    if change.is_gain {
        UiTheme::SUCCESS
    } else {
        UiTheme::DANGER
    }
}
