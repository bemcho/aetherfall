//! The rows of the notices at the bottom of the screen: none is cut but one that is higher than the
//! bar, and the bar says how many notices it has no room for.

use bevy::{
    ecs::system::SystemParam,
    input::mouse::MouseScrollUnit,
    picking::{Pickable, events::PointerScroll},
    prelude::*,
    ui::{OverflowClipMargin, UiSystems},
};

use super::{
    hud::HomeHud,
    hud_alerts::{AlertButton, one_line_px},
    hud_model::more_words,
};
use crate::{
    ui_theme::{
        ACTION_GAP_PX, ACTION_HEIGHT_PX, ACTION_TEXT_PX, SURFACE_BORDER_PX, UiFont, UiTheme,
        whole_rows::{WholeRows, whole_rows},
    },
    widgets,
};

#[cfg(test)]
mod tests;

/// What the bar itself takes of its room, on both sides together.
pub(super) const BAR_FRAME_PX: f32 = 2. * (ACTION_GAP_PX + SURFACE_BORDER_PX);
/// Room for "+4 more".
const MORE_WIDTH_PX: f32 = 56.;
const MORE_HEIGHT_PX: f32 = 16.;
/// A notice this close to the width of the rows has been squeezed into them.
const SQUEEZED_PX: f32 = 0.5;
const ROW_STEP_PX: f32 = ACTION_HEIGHT_PX + ACTION_GAP_PX;

/// The notices, as high as the rows that the bar has room for. The wheel brings the others.
#[derive(Component)]
pub(super) struct NoticeRows;

/// "+2 more": one for each number of notices that can be left out. Only the right one is shown, as a
/// text that is written after the notices are measured would come a frame late.
#[derive(Component)]
pub(super) struct MoreNotices(usize);

/// How many stops the wheel has turned the bar on. The small steps of a touchpad add up here, and
/// the bar stands at the nearest [`Stop`].
#[derive(Component, Default)]
pub(super) struct WheelTravel(f32);

impl WheelTravel {
    pub(super) fn stop(&self) -> usize {
        self.0.round() as usize
    }

    fn turn(&mut self, stops: f32, last_stop: usize) {
        let end = last_stop as f32;
        self.0 = (self.0.min(end) + stops).clamp(0., end);
    }
}

/// Where the bar says how many notices are left out.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
enum MoreWords {
    /// Every notice is there, or the bar is too small for it: the line in the corner of the screen
    /// says it too.
    #[default]
    Nowhere,
    Beside,
    Below,
}

impl MoreWords {
    fn room(self) -> Vec2 {
        match self {
            Self::Nowhere => Vec2::ZERO,
            Self::Beside => Vec2::new(ACTION_GAP_PX + MORE_WIDTH_PX, 0.),
            Self::Below => Vec2::new(0., ACTION_GAP_PX + MORE_HEIGHT_PX),
        }
    }
}

/// How the bar stands in the room it has.
#[derive(Component, Clone, Copy, Default, PartialEq, Debug)]
#[require(WheelTravel)]
pub(super) struct BarFit {
    /// The widest that the rows may be, and how high the shown ones are.
    rows: Vec2,
    /// How much of the rows the wheel has turned away.
    turned_px: f32,
    /// Here the end of the last row shows.
    last_stop: usize,
    more: MoreWords,
    left_out: usize,
}

impl BarFit {
    /// `notices` are their sizes, in order. The bar stands at `stop`, or at the last one there is.
    fn in_room(notices: &[Vec2], room: Vec2, stop: usize) -> Self {
        let inside = room - Vec2::splat(BAR_FRAME_PX);
        let saying = |more| Self::saying(more, notices, inside, stop);
        let unsaid = saying(MoreWords::Nowhere);
        if unsaid.left_out == 0 {
            return unsaid;
        }
        let beside_width = (inside - MoreWords::Beside.room()).x - SQUEEZED_PX;
        let fits_beside = notices.iter().all(|notice| notice.x <= beside_width);
        let highest = notices.iter().map(|notice| notice.y).fold(0., f32::max);
        let fits_below = inside.y >= highest + MoreWords::Below.room().y;
        match (fits_beside, fits_below) {
            (true, _) => saying(MoreWords::Beside),
            (false, true) => saying(MoreWords::Below),
            (false, false) => unsaid,
        }
    }

    fn saying(more: MoreWords, notices: &[Vec2], inside: Vec2, stop: usize) -> Self {
        let room = (inside - more.room()).max(Vec2::ZERO);
        let rows = rows_of(notices, room.x);
        let heights = rows.iter().map(|row| row.height);
        let last_page = page_of(heights.clone().rev(), room.y);
        let last_start = rows.len() - last_page.count;
        let stops = stops_of(heights.clone().take(last_start + 1), room.y);
        let last_stop = stops.len().saturating_sub(1);
        let at = stops.get(stop.min(last_stop)).copied().unwrap_or_default();
        let page = page_of(heights.clone().skip(at.row), room.y);
        let on_the_page = rows.iter().skip(at.row).take(page.count);
        let shown: usize = on_the_page.map(|row| row.notices).sum();
        Self {
            rows: Vec2::new(room.x, page.height),
            turned_px: at.turned_px,
            last_stop,
            more,
            left_out: notices.len() - shown,
        }
    }

    pub(super) fn direction(&self) -> FlexDirection {
        match self.more {
            MoreWords::Nowhere | MoreWords::Beside => FlexDirection::Row,
            MoreWords::Below => FlexDirection::Column,
        }
    }
}

/// Where the bar stands in the space between the windows.
pub(super) struct BarPlace {
    pub(super) centre_px: f32,
    pub(super) width_px: f32,
    pub(super) fit: BarFit,
}

impl BarPlace {
    /// In the middle of the screen, if that keeps at least four fifths of the width and every notice
    /// that the whole width shows. The wheel does not move the bar: its first page decides.
    pub(super) fn in_space(
        notices: &[Vec2],
        space: Rect,
        screen_middle_px: f32,
        stop: usize,
    ) -> Self {
        let standing_at = |centre_px: f32, stop: usize| {
            let width_px = 2. * (space.max.x - centre_px).min(centre_px - space.min.x);
            let room = Vec2::new(width_px, space.height());
            Self {
                centre_px,
                width_px,
                fit: BarFit::in_room(notices, room, stop),
            }
        };
        let in_the_middle = standing_at(screen_middle_px, 0);
        let in_the_space = standing_at(space.center().x, 0);
        let keeps_to_the_middle = in_the_middle.width_px >= in_the_space.width_px * 0.8
            && in_the_middle.fit.left_out <= in_the_space.fit.left_out;
        let centre_px = if keeps_to_the_middle {
            in_the_middle.centre_px
        } else {
            in_the_space.centre_px
        };
        standing_at(centre_px, stop)
    }
}

#[derive(SystemParam)]
pub(super) struct Notices<'w, 's> {
    buttons: Query<'w, 's, (Entity, &'static AlertButton, &'static ComputedNode)>,
    faces: widgets::AlertFaces<'w, 's>,
}

impl Notices<'_, '_> {
    /// The size of each notice, newest first. A new one goes by its words until it is laid out.
    pub(super) fn sizes(&self) -> Vec<Vec2> {
        let mut notices: Vec<_> = self.buttons.iter().collect();
        notices.sort_unstable_by_key(|(_, notice, _)| notice.0);
        let size = |(button, _, node): (Entity, &AlertButton, &ComputedNode)| {
            if node.is_empty() {
                self.faces.size_on_one_line(button).unwrap_or_default()
            } else {
                node.unrounded_size() * node.inverse_scale_factor()
            }
        };
        notices.into_iter().map(size).collect()
    }
}

struct Row {
    notices: usize,
    width: f32,
    height: f32,
}

/// The rows that the layout wraps `notices` into.
fn rows_of(notices: &[Vec2], width: f32) -> Vec<Row> {
    let mut rows: Vec<Row> = vec![];
    for notice in notices {
        match rows.last_mut() {
            Some(row) if row.width + ACTION_GAP_PX + notice.x <= width => {
                row.notices += 1;
                row.width += ACTION_GAP_PX + notice.x;
                row.height = row.height.max(notice.y);
            }
            _ => rows.push(Row {
                notices: 1,
                width: notice.x,
                height: notice.y,
            }),
        }
    }
    rows
}

/// The whole rows at the start of `heights`, or as much as `room_px` holds of a first row that is
/// higher.
fn page_of(mut heights: impl Iterator<Item = f32> + Clone, room_px: f32) -> WholeRows {
    let whole = whole_rows(heights.clone(), ACTION_GAP_PX, room_px);
    if whole.count == 0 && heights.next().is_some() {
        return WholeRows {
            count: 1,
            height: room_px,
        };
    }
    whole
}

/// Where the wheel can bring the bar to stand: at the start of a row, and further on in a row that
/// is higher than the bar.
#[derive(Clone, Copy, Default)]
struct Stop {
    row: usize,
    turned_px: f32,
}

fn stops_of(heights: impl Iterator<Item = f32>, room_px: f32) -> Vec<Stop> {
    let mut stops = vec![];
    let mut row_start_px = 0.;
    for (row, height) in heights.enumerate() {
        stops.extend(offsets_in(height, room_px).map(|offset_px| Stop {
            row,
            turned_px: row_start_px + offset_px,
        }));
        row_start_px += height + ACTION_GAP_PX;
    }
    stops
}

/// Equal steps from the start of a row to its end. Each keeps a line of the one before, so every
/// line shows whole somewhere.
fn offsets_in(height: f32, room_px: f32) -> impl Iterator<Item = f32> {
    let line_px = one_line_px(ACTION_TEXT_PX);
    let hidden_px = (height - room_px).max(0.);
    let steps = (hidden_px / (room_px - line_px).max(line_px)).ceil();
    (0..=steps as usize).map(move |step| hidden_px * step as f32 / steps.max(1.))
}

pub(super) fn add_alert_rows(app: &mut App) {
    app.add_systems(
        PostUpdate,
        fit_the_rows
            .after(super::hud::fit_alerts)
            .before(UiSystems::Layout),
    );
}

/// The part of the bar that holds the notices.
pub(super) fn notice_rows() -> impl Bundle {
    (
        HomeHud,
        NoticeRows,
        Node {
            flex_wrap: FlexWrap::Wrap,
            align_items: AlignItems::Center,
            align_content: AlignContent::Start,
            justify_content: JustifyContent::Center,
            column_gap: px(ACTION_GAP_PX),
            row_gap: px(ACTION_GAP_PX),
            overflow: Overflow::scroll_y(),
            // A lifted notice and its focus ring show, and nothing of the next row.
            overflow_clip_margin: OverflowClipMargin::padding_box().with_margin(ACTION_GAP_PX / 2.),
            ..default()
        },
        // The bar behind takes the wheel, and a press between two notices takes hold of it.
        Pickable::IGNORE,
    )
}

pub(super) fn more_notices(theme: &UiTheme, left_out: usize) -> impl Bundle {
    (
        HomeHud,
        MoreNotices(left_out),
        widgets::label(
            theme,
            more_words(left_out),
            widgets::SMALL_TEXT_PX,
            UiFont::BodyMedium,
            UiTheme::PRIMARY_TEXT,
        ),
        Node {
            display: Display::None,
            flex_shrink: 0.,
            ..default()
        },
    )
}

/// Turns the bar under the pointer from stop to stop, wherever on it the pointer is.
pub(super) fn turn_the_rows(
    mut wheel: On<PointerScroll>,
    mut bars: Query<(&BarFit, &mut WheelTravel)>,
) {
    let Ok((fit, mut travel)) = bars.get_mut(wheel.entity) else {
        return;
    };
    wheel.propagate(false);
    let stops_back = match wheel.unit {
        MouseScrollUnit::Line => wheel.y,
        MouseScrollUnit::Pixel => wheel.y / ROW_STEP_PX,
    };
    travel.turn(-stops_back, fit.last_stop);
}

type TurnedNode = (&'static mut Node, &'static mut ScrollPosition);
type RowsOfTheBar = (With<NoticeRows>, Without<MoreNotices>);

fn fit_the_rows(
    bars: Query<&BarFit, Changed<BarFit>>,
    mut rows: Query<TurnedNode, RowsOfTheBar>,
    mut counts: Query<(&MoreNotices, &mut Node)>,
) {
    let Ok(fit) = bars.single() else {
        return;
    };
    for (mut node, mut scroll) in &mut rows {
        node.max_width = px(fit.rows.x);
        // The layout takes wrapped rows inside a bar for a single one.
        node.height = px(fit.rows.y);
        scroll.y = fit.turned_px;
    }
    for (count, mut node) in &mut counts {
        let is_said = fit.more != MoreWords::Nowhere && count.0 == fit.left_out;
        node.display = if is_said {
            Display::Flex
        } else {
            Display::None
        };
    }
}
