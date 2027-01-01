//! The notices in the live game as it is launched, with The Month over the city.

use af_home::time::dusk_of;

use super::*;
use crate::{
    home::{
        cards::card_homes::staged_at,
        hud::GATE_ALERTS,
        hud_alerts::{AlertButton, AlertsBar, HomeAlerts, Notification},
        hud_model::{Alert, AlertKind},
        month_window::OpenTheMonth,
        table_fixture::{settle, stand, table},
    },
    tests::Scratch,
    widgets::ui_fixtures::{EDGE_TOLERANCE_PX, SCREEN, rect_on_screen, resize_view},
};

const LOW_SCREEN: UVec2 = UVec2::new(720, 400);

/// The notices of the play that showed the fault, newest first.
const FOUR_NOTICES: [&str; 4] = [
    "A Trial asks: open or closed, day 20",
    "Bumper harvest, day 20",
    "Bench 2 is free, day 16",
    "Mending nets done, day 16",
];

fn home_with_notices(scratch: &Scratch, newest_first: &[&str]) -> (App, Entity) {
    let (mut app, screen) = table(scratch);
    stand(&mut app, staged_at(dusk_of(10) + 1));
    let mut notices = HomeAlerts::default();
    for &words in newest_first.iter().rev() {
        notices.0.push(Alert {
            kind: AlertKind::Prompt,
            text: words.to_owned(),
            place: None,
            day: 16,
        });
    }
    app.insert_resource(notices);
    settle(&mut app);
    (app, screen)
}

fn open_the_month(app: &mut App) {
    app.world_mut().trigger(OpenTheMonth);
    settle(app);
}

fn see_at(app: &mut App, screen: Entity, size: UVec2) {
    resize_view(app, screen, size, 1.);
    settle(app);
}

fn all_with<C: Component>(app: &mut App) -> Vec<Entity> {
    let world = app.world_mut();
    world
        .query_filtered::<Entity, With<C>>()
        .iter(world)
        .collect()
}

fn the_bar(app: &mut App) -> Entity {
    let bars = all_with::<AlertsBar>(app);
    assert_eq!(bars.len(), 1, "one bar of notices");
    bars[0]
}

/// The texts under `root` and where they stand.
fn lines_under(app: &App, root: Entity) -> Vec<(String, Rect)> {
    let world = app.world();
    let mut open = vec![root];
    let mut lines = vec![];
    while let Some(entity) = open.pop() {
        if let Some(text) = world.get::<Text>(entity) {
            lines.push((text.0.clone(), rect_on_screen(app, entity)));
        }
        open.extend(world.get::<Children>(entity).into_iter().flatten());
    }
    lines
}

fn holds(outer: Rect, inner: Rect) -> bool {
    let outer = outer.inflate(EDGE_TOLERANCE_PX);
    !inner.is_empty() && outer.contains(inner.min) && outer.contains(inner.max)
}

/// How many notices can be read whole in the bar. Panics at one that is cut.
fn whole_notices(app: &mut App) -> usize {
    all_with::<AlertButton>(app)
        .into_iter()
        .filter(|&button| is_whole(app, button))
        .count()
}

fn is_whole(app: &App, notice: Entity) -> bool {
    let at = rect_on_screen(app, notice);
    if at.is_empty() {
        return false;
    }
    let clip = app.world().get::<CalculatedClip>(notice);
    let is_seen = |y: f32| clip.is_none_or(|clip| clip.contains_point(vec2(at.center().x, y)));
    let inner = at.inflate(-EDGE_TOLERANCE_PX);
    let seen = [inner.min.y, at.center().y, inner.max.y].map(is_seen);
    assert!(
        seen == [true; 3] || seen == [false; 3],
        "the notice {at:?} is cut: {clip:?}"
    );
    seen[0]
}

/// Each notice is whole, or the bar says how many more there are, clear of the whole ones. Only on the
/// low screen may the bar have no room for the words: there the line in the corner says how many there
/// are beside its own.
fn assert_nothing_is_lost(app: &mut App, notices: usize, size: UVec2) {
    let left_out = notices - whole_notices(app);
    let bar = the_bar(app);
    let said = lines_under(app, bar)
        .into_iter()
        .find(|(words, at)| words.ends_with(" more") && !at.is_empty());
    println!("{size}: {left_out} of {notices} notices left out, the bar says {said:?}");
    match said {
        Some((words, at)) => {
            assert_eq!(words, more_words(left_out));
            assert_ne!(left_out, 0);
            assert_stands_clear_in_the_bar(app, at);
        }
        None if left_out == 0 => {}
        None => {
            assert_eq!(size, LOW_SCREEN, "{left_out} notices are missing");
            assert_the_corner_tells_of(app, notices);
        }
    }
}

fn assert_stands_clear_in_the_bar(app: &mut App, words: Rect) {
    let bar = the_bar(app);
    let frame = rect_on_screen(app, bar);
    assert!(holds(frame, words), "{words:?} in {frame:?}");
    for button in all_with::<AlertButton>(app) {
        let over = rect_on_screen(app, button).intersect(words);
        assert!(
            over.is_empty() || !is_whole(app, button),
            "{words:?} is covered"
        );
    }
}

fn assert_the_corner_tells_of(app: &mut App, notices: usize) {
    let corner = all_with::<Notification>(app)[0];
    let (words, at) = lines_under(app, corner).remove(0);
    assert!(!at.is_empty());
    if notices > 1 {
        assert!(words.ends_with(&more_words(notices - 1)), "{words}");
    }
}

#[test]
fn four_notices_under_the_month_are_all_readable_at_1280_by_720() {
    let scratch = Scratch::new("notices-under-the-month");
    let (mut app, screen) = home_with_notices(&scratch, &FOUR_NOTICES);
    see_at(&mut app, screen, SCREEN);
    open_the_month(&mut app);
    assert_eq!(whole_notices(&mut app), FOUR_NOTICES.len());
}

#[test]
fn every_notice_shows_at_1280_by_720_with_no_window_open() {
    let scratch = Scratch::new("notices-over-the-city");
    let (mut app, screen) = home_with_notices(&scratch, &GATE_ALERTS);
    see_at(&mut app, screen, SCREEN);
    assert_eq!(whole_notices(&mut app), GATE_ALERTS.len());
}

#[test]
fn no_notice_is_cut_and_the_bar_says_how_many_more_there_are() {
    for notices in [&FOUR_NOTICES[..1], &FOUR_NOTICES, &GATE_ALERTS] {
        let scratch = Scratch::new("notices-never-cut");
        let (mut app, screen) = home_with_notices(&scratch, notices);
        for size in [SCREEN, LOW_SCREEN] {
            see_at(&mut app, screen, size);
            assert_nothing_is_lost(&mut app, notices.len(), size);
        }
        open_the_month(&mut app);
        for size in [LOW_SCREEN, SCREEN] {
            see_at(&mut app, screen, size);
            assert_nothing_is_lost(&mut app, notices.len(), size);
        }
    }
}

/// Notices of one line, as wide as the long ones of the game.
fn notices_of(widths: &[f32]) -> Vec<Vec2> {
    let notice = |&width| Vec2::new(width, ACTION_HEIGHT_PX);
    widths.iter().map(notice).collect()
}

fn rows_px(rows: f32) -> f32 {
    rows * ACTION_HEIGHT_PX + (rows - 1.) * ACTION_GAP_PX
}

#[test]
fn a_room_for_one_row_and_a_half_gets_one_row_and_the_count_beside_it() {
    let room = Vec2::new(926., 99.);
    let fit = BarFit::in_room(&notices_of(&[296., 213., 206., 235.]), room);
    assert_eq!((fit.shown, fit.more), (3, MoreWords::Beside));
    assert_eq!(fit.rows.y, rows_px(1.));
}

#[test]
fn a_narrow_room_says_the_count_below_and_does_not_squeeze_the_notices() {
    let room = Vec2::new(220., 180.);
    let fit = BarFit::in_room(&notices_of(&[190., 170., 180., 150.]), room);
    assert_eq!((fit.shown, fit.more), (2, MoreWords::Below));
    assert_eq!(fit.rows, Vec2::new(220. - BAR_FRAME_PX, rows_px(2.)));
}

#[test]
fn a_narrow_and_low_room_keeps_its_one_row_and_leaves_the_count_to_the_corner() {
    let room = Vec2::new(220., 90.);
    let fit = BarFit::in_room(&notices_of(&[190., 170., 180.]), room);
    assert_eq!((fit.shown, fit.more), (1, MoreWords::Nowhere));
    assert_eq!(fit.rows.y, rows_px(1.));
}

#[test]
fn a_room_for_every_notice_says_no_count() {
    let room = Vec2::new(1000., 400.);
    let fit = BarFit::in_room(&notices_of(&[500., 500., 500.]), room);
    assert_eq!((fit.shown, fit.more), (3, MoreWords::Nowhere));
    assert_eq!(fit.rows.y, rows_px(3.));
}
