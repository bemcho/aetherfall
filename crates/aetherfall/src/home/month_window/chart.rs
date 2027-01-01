//! The picture of the Month: the purse over an axis of its days, one sign a day, and the key that
//! names the signs. Light is past and amber is to come; the line at today says it without colour.

use af_home::{
    calendar::{CalendarDay, DayKind, DayTime, calendar, purse_range},
    sim::HomeSim,
    time::Day,
};
use bevy::prelude::*;

use super::{Fit, small_figure};
use crate::{
    curve::{spawn_curve, spawn_dashes},
    home::{hud_format::whole_aether, text::HomeText},
    ui_theme::{SURFACE_BORDER_PX, UiTheme},
};

/// The first and the last day stand this far inside the ends of the axis.
const AXIS_INSET_PX: f32 = 8.0;
pub(super) const AXIS_HEIGHT_PX: f32 = 21.0;
pub(super) const NUMBERS_HEIGHT_PX: f32 = 16.0;
pub(super) const KEY_HEIGHT_PX: f32 = 18.0;
const SIGN_PX: f32 = 9.0;
const TRIANGLE_PX: Vec2 = Vec2::new(11.0, 10.0);
const RING_LINE_PX: f32 = 2.0;
const DOT_PX: f32 = 2.0;
const PURSE_DOT_PX: f32 = 9.0;
const TODAY_LINE_PX: f32 = 1.5;
const TAG_GAP_PX: f32 = 8.0;
const LABEL_LINE_PX: f32 = 15.0;
/// Room for "Aether 1200" beside today's dot.
const TAG_WIDTH_PX: f32 = 90.0;
/// A number this near to "today" would run into it.
const TODAY_WORD_DAYS: Day = 2;

/// Everything the picture shows. It is drawn again only when this changes.
#[derive(Component, Clone, PartialEq, Debug)]
pub(super) struct ChartLook {
    pub(super) fit: Fit,
    pub(super) days: Vec<CalendarDay>,
    aim: i64,
}

impl ChartLook {
    pub(super) fn of(sim: &HomeSim, fit: Fit) -> Self {
        Self {
            fit,
            days: calendar(sim.day_book(), &sim.docket()),
            aim: sim.purse_target(),
        }
    }

    pub(super) fn day(&self, day: Day) -> Option<&CalendarDay> {
        self.days.iter().find(|entry| entry.day == day)
    }

    fn today(&self) -> Option<&CalendarDay> {
        self.days.iter().find(|day| day.time == DayTime::Today)
    }

    fn scale(&self) -> Scale {
        let range = purse_range(&self.days, self.aim);
        Scale {
            lowest: *range.start(),
            highest: *range.end(),
            height_px: self.fit.chart_height_px,
        }
    }

    fn width_px(&self) -> f32 {
        self.fit.inner_width_px()
    }

    fn day_step_px(&self) -> f32 {
        let steps = self.days.len().saturating_sub(1).max(1);
        (self.width_px() - 2. * AXIS_INSET_PX) / steps as f32
    }

    /// The middle of `day` on the axis.
    pub(super) fn x_of(&self, day: Day) -> f32 {
        AXIS_INSET_PX + f32::from(day.saturating_sub(1)) * self.day_step_px()
    }

    /// A place over the axis for words about `day`. It reaches from the day towards the middle, and
    /// is never wider than half the picture, so it stays inside.
    pub(super) fn place_beside(&self, day: Day) -> Node {
        let x = self.x_of(day);
        let half = self.width_px() / 2.;
        let (left, right) = if x < half {
            (px(x), Val::Auto)
        } else {
            (Val::Auto, px(self.width_px() - x))
        };
        Node {
            left,
            right,
            bottom: px(AXIS_HEIGHT_PX + NUMBERS_HEIGHT_PX + 1.),
            max_width: px(half),
            ..absolute()
        }
    }

    /// The end of each day that the book has written.
    pub(super) fn purse_points(&self) -> Vec<Vec2> {
        let scale = self.scale();
        let point = |day: &CalendarDay| {
            let purse = whole_aether(day.purse?);
            Some(Vec2::new(self.x_of(day.day), scale.y_of(purse)))
        };
        self.days.iter().filter_map(point).collect()
    }
}

/// Aether against height: the highest value stands at the top.
struct Scale {
    lowest: i64,
    highest: i64,
    height_px: f32,
}

impl Scale {
    fn y_of(&self, aether: i64) -> f32 {
        let above = (aether - self.lowest) as f32 / (self.highest - self.lowest) as f32;
        self.height_px * (1. - above)
    }
}

/// The strip of the axis that belongs to a day. The pointer finds the day by it.
#[derive(Component, Clone, Copy)]
pub(in crate::home) struct DayCell(pub(super) Day);

#[derive(Component)]
pub(super) struct DaySign;

/// The parts that a player and a test read by name.
#[derive(Component)]
pub(super) struct PurseTag;
#[derive(Component)]
pub(super) struct AimTag;

/// Fills `chart`, a node of the height of the picture, its axis and its numbers.
pub(super) fn spawn_picture(
    chart: &mut ChildSpawnerCommands,
    look: &ChartLook,
    theme: &UiTheme,
    t: &HomeText,
) {
    spawn_aim(chart, look, theme, t);
    spawn_scale_values(chart, look, theme);
    spawn_curve(chart, &look.purse_points(), UiTheme::PRIMARY_TEXT);
    spawn_today(chart, look, theme, t);
    spawn_axis(chart, look);
    spawn_numbers(chart, look, theme, t);
}

fn spawn_aim(chart: &mut ChildSpawnerCommands, look: &ChartLook, theme: &UiTheme, t: &HomeText) {
    let y = look.scale().y_of(look.aim);
    let start = Vec2::new(0., y);
    spawn_dashes(chart, start, look.width_px(), UiTheme::SECONDARY_TEXT);
    let has_room_below = y + LABEL_LINE_PX + TAG_GAP_PX <= look.fit.chart_height_px;
    let top = if has_room_below {
        y + TAG_GAP_PX / 2.
    } else {
        y - LABEL_LINE_PX - TAG_GAP_PX / 2.
    };
    let words = t.line("month.aim").replace("{n}", &look.aim.to_string());
    chart
        .spawn((AimTag, placed(px(TAG_GAP_PX / 2.), Val::Auto, top)))
        .with_child(small_figure(theme, words, UiTheme::ACCENT));
}

fn spawn_scale_values(chart: &mut ChildSpawnerCommands, look: &ChartLook, theme: &UiTheme) {
    let scale = look.scale();
    let foot = look.fit.chart_height_px - LABEL_LINE_PX;
    for (value, top) in [
        (scale.highest, -LABEL_LINE_PX / 2.),
        (scale.lowest, foot - 1.),
    ] {
        chart
            .spawn(placed(Val::Auto, px(0), top))
            .with_child(small_figure(
                theme,
                value.to_string(),
                UiTheme::SECONDARY_TEXT,
            ));
    }
}

/// The line at today from the top of the picture through the axis, and the purse as it is now.
fn spawn_today(chart: &mut ChildSpawnerCommands, look: &ChartLook, theme: &UiTheme, t: &HomeText) {
    let Some(today) = look.today() else {
        return;
    };
    let x = look.x_of(today.day);
    let height = look.fit.chart_height_px + AXIS_HEIGHT_PX;
    chart.spawn((
        Node {
            left: px(x - TODAY_LINE_PX / 2.),
            top: px(0),
            width: px(TODAY_LINE_PX),
            height: px(height),
            ..absolute()
        },
        BackgroundColor(UiTheme::PRIMARY_TEXT),
        Pickable::IGNORE,
    ));
    let Some(purse) = today.purse.map(whole_aether) else {
        return;
    };
    let y = look.scale().y_of(purse);
    chart.spawn((
        Node {
            border_radius: BorderRadius::MAX,
            ..square_at(Vec2::new(x, y), PURSE_DOT_PX)
        },
        BackgroundColor(UiTheme::ACCENT),
        Pickable::IGNORE,
    ));
    let words = t.line("month.purse").replace("{n}", &purse.to_string());
    let top = (y - LABEL_LINE_PX / 2.).min(look.fit.chart_height_px - LABEL_LINE_PX - 1.);
    let has_room_right = x + TAG_GAP_PX + TAG_WIDTH_PX <= look.width_px();
    let (left, right) = if has_room_right {
        (px(x + TAG_GAP_PX), Val::Auto)
    } else {
        (Val::Auto, px(look.width_px() - x + TAG_GAP_PX))
    };
    chart
        .spawn((PurseTag, placed(left, right, top)))
        .with_child(small_figure(theme, words, UiTheme::PRIMARY_TEXT));
}

fn spawn_axis(chart: &mut ChildSpawnerCommands, look: &ChartLook) {
    let top = look.fit.chart_height_px;
    chart.spawn((
        Node {
            left: px(0),
            top: px(top),
            width: percent(100),
            height: px(SURFACE_BORDER_PX),
            ..absolute()
        },
        BackgroundColor(UiTheme::PANEL_BORDER),
        Pickable::IGNORE,
    ));
    let step = look.day_step_px();
    for day in &look.days {
        chart
            .spawn((
                DayCell(day.day),
                Node {
                    left: px(look.x_of(day.day) - step / 2.),
                    top: px(top),
                    width: px(step),
                    height: px(AXIS_HEIGHT_PX + NUMBERS_HEIGHT_PX),
                    ..absolute()
                },
                Pickable::default(),
            ))
            .with_children(|cell| {
                let middle = Vec2::new(step / 2., AXIS_HEIGHT_PX / 2.);
                match day.sign() {
                    Some(kind) => spawn_sign(cell, kind, middle, ink_of(day.time)),
                    None => spawn_dot(cell, middle, day.time),
                }
            });
    }
}

fn ink_of(time: DayTime) -> Color {
    match time {
        DayTime::Past | DayTime::Today => UiTheme::PRIMARY_TEXT,
        DayTime::ToCome => UiTheme::ACCENT,
    }
}

/// A shape for each kind, so that no sign needs its colour.
fn spawn_sign(parent: &mut ChildSpawnerCommands, kind: DayKind, middle: Vec2, ink: Color) {
    let mut sign = parent.spawn((DaySign, Pickable::IGNORE));
    match kind {
        DayKind::Bench => sign.insert((square_at(middle, SIGN_PX), BackgroundColor(ink))),
        DayKind::Battle => sign.insert((
            square_at(middle, SIGN_PX),
            BackgroundColor(ink),
            UiTransform::from_rotation(Rot2::FRAC_PI_4),
        )),
        DayKind::Event => {
            sign.insert(Node {
                left: px(middle.x - TRIANGLE_PX.x / 2.),
                top: px(middle.y - TRIANGLE_PX.y / 2.),
                width: px(TRIANGLE_PX.x),
                height: px(TRIANGLE_PX.y),
                overflow: Overflow::clip(),
                ..absolute()
            });
            sign.with_children(|sign| spawn_triangle(sign, ink))
        }
        DayKind::Aether => sign.insert((
            Node {
                border: UiRect::all(px(RING_LINE_PX)),
                border_radius: BorderRadius::MAX,
                ..square_at(middle, SIGN_PX)
            },
            BorderColor::all(ink),
        )),
        DayKind::Close => sign.insert((
            Node {
                left: px(middle.x - SIGN_PX / 4.),
                top: px(middle.y - SIGN_PX * 0.7),
                width: px(SIGN_PX / 2.),
                height: px(SIGN_PX * 1.4),
                ..absolute()
            },
            BackgroundColor(ink),
        )),
    };
}

/// Fills a box of [`TRIANGLE_PX`]: of a diamond round the middle of its foot the box shows the upper
/// half. The diamond is a square turned on its corner, then stretched to the height of the box.
fn spawn_triangle(clip: &mut ChildSpawnerCommands, ink: Color) {
    let square = TRIANGLE_PX.x * std::f32::consts::FRAC_1_SQRT_2;
    let stretch = Vec2::new(1., 2. * TRIANGLE_PX.y / TRIANGLE_PX.x);
    clip.spawn((
        square_at(Vec2::new(TRIANGLE_PX.x / 2., TRIANGLE_PX.y), square),
        UiTransform::from_scale(stretch),
        Pickable::IGNORE,
        children![(
            Node {
                width: percent(100),
                height: percent(100),
                ..default()
            },
            UiTransform::from_rotation(Rot2::FRAC_PI_4),
            BackgroundColor(ink),
            Pickable::IGNORE,
        )],
    ));
}

fn spawn_dot(cell: &mut ChildSpawnerCommands, middle: Vec2, time: DayTime) {
    let ink = match time {
        DayTime::Past | DayTime::Today => UiTheme::PRIMARY_TEXT,
        DayTime::ToCome => UiTheme::SECONDARY_TEXT.with_alpha(0.6),
    };
    cell.spawn((
        square_at(middle, DOT_PX),
        BackgroundColor(ink),
        Pickable::IGNORE,
    ));
}

/// "today", the first and the last day, and every tenth that stands clear of it.
fn spawn_numbers(
    chart: &mut ChildSpawnerCommands,
    look: &ChartLook,
    theme: &UiTheme,
    t: &HomeText,
) {
    let today = look.today().map(|day| day.day);
    for (day, words) in numbers(look.days.len() as Day, today, t) {
        let ink = if Some(day) == today {
            UiTheme::PRIMARY_TEXT
        } else {
            UiTheme::SECONDARY_TEXT
        };
        let label = Node {
            left: px(look.x_of(day)),
            top: px(look.fit.chart_height_px + AXIS_HEIGHT_PX),
            ..absolute()
        };
        chart
            .spawn((
                label,
                UiTransform::from_translation(Val2::percent(-50., 0.)),
                Pickable::IGNORE,
            ))
            .with_child(small_figure(theme, words, ink));
    }
}

fn numbers(last: Day, today: Option<Day>, t: &HomeText) -> Vec<(Day, String)> {
    let is_clear = |day: &Day| today.is_none_or(|today| day.abs_diff(today) > TODAY_WORD_DAYS);
    let tens = (10..last.saturating_sub(TODAY_WORD_DAYS)).step_by(10);
    let plain = [1].into_iter().chain(tens).chain([last]);
    plain
        .filter(is_clear)
        .map(|day| (day, day.to_string()))
        .chain(today.map(|day| (day, t.line("month.today").to_owned())))
        .collect()
}

/// Which shape is which, under the axis.
pub(super) fn spawn_key(parent: &mut ChildSpawnerCommands, theme: &UiTheme, t: &HomeText) {
    let row = Node {
        height: px(KEY_HEIGHT_PX),
        align_items: AlignItems::Center,
        column_gap: px(SIGN_PX + 1.),
        flex_shrink: 0.,
        overflow: Overflow::clip(),
        ..default()
    };
    parent.spawn((row, Pickable::IGNORE)).with_children(|row| {
        for (kind, words) in [
            (DayKind::Bench, "month.key.bench"),
            (DayKind::Battle, "month.key.battle"),
            (DayKind::Event, "month.key.event"),
            (DayKind::Aether, "month.key.aether"),
            (DayKind::Close, "month.key.close"),
        ] {
            row.spawn((key_entry(), Pickable::IGNORE))
                .with_children(|entry| {
                    let middle = Vec2::new(SIGN_PX / 2. + 1., KEY_HEIGHT_PX / 2.);
                    spawn_sign(entry, kind, middle, UiTheme::SECONDARY_TEXT);
                    entry.spawn(small_figure(theme, t.line(words), UiTheme::SECONDARY_TEXT));
                });
        }
    });
}

/// The words stand beside a sign, which takes no room of its own.
fn key_entry() -> Node {
    Node {
        height: px(KEY_HEIGHT_PX),
        align_items: AlignItems::Center,
        padding: UiRect::left(px(SIGN_PX + 7.)),
        ..default()
    }
}

fn absolute() -> Node {
    Node {
        position_type: PositionType::Absolute,
        ..default()
    }
}

/// A label of the picture. The panel's own ground behind it keeps a line that crosses it readable.
fn placed(left: Val, right: Val, top: f32) -> impl Bundle {
    (
        Node {
            left,
            right,
            top: px(top),
            ..absolute()
        },
        BackgroundColor(UiTheme::PANEL_BG),
        Pickable::IGNORE,
    )
}

fn square_at(middle: Vec2, side_px: f32) -> Node {
    Node {
        left: px(middle.x - side_px / 2.),
        top: px(middle.y - side_px / 2.),
        width: px(side_px),
        height: px(side_px),
        ..absolute()
    }
}
