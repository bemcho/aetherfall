//! The rows of the notices at the bottom of the screen: none is cut, and the bar says how many
//! notices it has no room for.

use bevy::{
    picking::Pickable,
    prelude::*,
    ui::{CalculatedClip, OverflowClipMargin, UiSystems},
    ui_widgets::ScrollArea,
};

use super::{hud::HomeHud, hud_alerts::AlertButton, hud_model::more_words};
use crate::{
    ui_theme::{
        ACTION_GAP_PX, ACTION_HEIGHT_PX, SURFACE_BORDER_PX, UiFont, UiTheme,
        whole_rows::fitting_height,
    },
    widgets,
};

#[cfg(test)]
mod tests;

const BAR_FRAME_PX: f32 = 2. * (ACTION_GAP_PX + SURFACE_BORDER_PX);
/// Room for "+4 more".
const MORE_WIDTH_PX: f32 = 56.;
const MORE_HEIGHT_PX: f32 = 16.;
/// A row this close to full is taken for too full, as its parts are rounded.
const ROUNDING_PX: f32 = 0.5;

/// The notices, as high as the whole rows that the bar has room for. The wheel brings the others.
#[derive(Component)]
pub(super) struct NoticeRows;

/// "+2 more": how many notices cannot be read now.
#[derive(Component)]
pub(super) struct MoreNotices;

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
pub(super) struct BarFit {
    /// The widest that the rows may be, and how high they are.
    rows: Vec2,
    more: MoreWords,
    shown: usize,
}

impl BarFit {
    /// `notices` are their sizes, in order. One that has not been laid out yet has none.
    pub(super) fn in_room(notices: &[Vec2], room: Vec2) -> Self {
        let inside = room - Vec2::splat(BAR_FRAME_PX);
        let unsaid = Self::saying(MoreWords::Nowhere, notices, inside);
        if unsaid.shown == notices.len() {
            return unsaid;
        }
        let beside_width = (inside - MoreWords::Beside.room()).x - ROUNDING_PX;
        let fits_beside = notices.iter().all(|notice| notice.x <= beside_width);
        let fits_below = inside.y >= ACTION_HEIGHT_PX + MoreWords::Below.room().y;
        let more = match (fits_beside, fits_below) {
            (true, _) => MoreWords::Beside,
            (false, true) => MoreWords::Below,
            (false, false) => return unsaid,
        };
        Self::saying(more, notices, inside)
    }

    fn saying(more: MoreWords, notices: &[Vec2], inside: Vec2) -> Self {
        let room = (inside - more.room()).max(Vec2::ZERO);
        let rows = rows_of(notices, room.x);
        let height = fitting_height(rows.iter().map(|row| row.height), ACTION_GAP_PX, room.y);
        let mut foot = -ACTION_GAP_PX;
        let whole_rows = rows.iter().take_while(|row| {
            foot += ACTION_GAP_PX + row.height;
            foot <= height
        });
        Self {
            shown: whole_rows.map(|row| row.notices).sum(),
            rows: Vec2::new(room.x, height),
            more,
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
    /// that the whole width shows.
    pub(super) fn in_space(notices: &[Vec2], space: Rect, screen_middle_px: f32) -> Self {
        let standing_at = |centre_px: f32| {
            let width_px = 2. * (space.max.x - centre_px).min(centre_px - space.min.x);
            Self {
                centre_px,
                width_px,
                fit: BarFit::in_room(notices, Vec2::new(width_px, space.height())),
            }
        };
        let in_the_middle = standing_at(screen_middle_px);
        let in_the_space = standing_at(space.center().x);
        if in_the_middle.width_px >= in_the_space.width_px * 0.8
            && in_the_middle.fit.shown >= in_the_space.fit.shown
        {
            in_the_middle
        } else {
            in_the_space
        }
    }
}

pub(super) type Notices<'w, 's> = Query<'w, 's, (&'static AlertButton, &'static ComputedNode)>;

/// The size of each notice, newest first.
pub(super) fn notice_sizes(notices: &Notices) -> Vec<Vec2> {
    let mut notices: Vec<_> = notices.iter().collect();
    notices.sort_unstable_by_key(|(notice, _)| notice.0);
    let size = |node: &ComputedNode| node.unrounded_size() * node.inverse_scale_factor();
    notices.into_iter().map(|(_, node)| size(node)).collect()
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
            Some(row) if row.width + ACTION_GAP_PX + notice.x <= width - ROUNDING_PX => {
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

pub(super) fn add_alert_rows(app: &mut App) {
    app.add_systems(
        PostUpdate,
        (
            fit_the_rows
                .after(super::hud::fit_alerts)
                .before(UiSystems::Layout),
            say_how_many_more.after(UiSystems::PostLayout),
        ),
    );
}

/// The part of the bar that holds the notices.
pub(super) fn notice_rows() -> impl Bundle {
    (
        HomeHud,
        NoticeRows,
        ScrollArea,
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
        // The wheel turns the rows, and a press between two notices takes hold of the bar.
        Pickable {
            should_block_lower: false,
            is_hoverable: true,
        },
    )
}

pub(super) fn more_notices(theme: &UiTheme) -> impl Bundle {
    (
        HomeHud,
        MoreNotices,
        widgets::label(
            theme,
            "",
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

fn fit_the_rows(
    bars: Query<&BarFit, Changed<BarFit>>,
    mut rows: Query<&mut Node, (With<NoticeRows>, Without<MoreNotices>)>,
    mut words: Query<&mut Node, With<MoreNotices>>,
) {
    let Ok(fit) = bars.single() else {
        return;
    };
    for mut node in &mut rows {
        node.max_width = px(fit.rows.x);
        // The layout takes wrapped rows inside a bar for a single one.
        node.height = px(fit.rows.y);
    }
    for mut node in &mut words {
        node.display = match fit.more {
            MoreWords::Nowhere => Display::None,
            MoreWords::Beside | MoreWords::Below => Display::Flex,
        };
    }
}

fn say_how_many_more(
    notices: Query<(&ComputedNode, &UiGlobalTransform, Option<&CalculatedClip>), With<AlertButton>>,
    mut words: Query<&mut Text, With<MoreNotices>>,
) {
    let left_out = notices
        .iter()
        .filter(|(node, centre, clip)| !is_seen_whole(node, centre, *clip))
        .count();
    let said = match left_out {
        0 => String::new(),
        _ => more_words(left_out),
    };
    for mut text in &mut words {
        text.set_if_neq(Text(said.clone()));
    }
}

fn is_seen_whole(
    node: &ComputedNode,
    centre: &UiGlobalTransform,
    clip: Option<&CalculatedClip>,
) -> bool {
    // The layout rounds to whole pixels, so the outermost one proves nothing.
    let to_the_end = Vec2::new(0., node.size().y / 2. - 1.);
    let ends = [
        centre.translation - to_the_end,
        centre.translation + to_the_end,
    ];
    clip.is_none_or(|clip| ends.into_iter().all(|end| clip.contains_point(end)))
}
