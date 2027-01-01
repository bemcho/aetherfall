//! The notices in the live game as it is launched, with The Month over the city.

use std::{collections::BTreeSet, path::Path};

use af_home::{ids::BenchId, time::dusk_of};
use bevy::{
    input::{ButtonState, mouse::MouseScrollUnit},
    text::FontSize,
    ui::{CalculatedClip, UiScale},
    ui_widgets::ScrollAreaPlugin,
};

use super::*;
use crate::{
    camera::wheel_tests::camera_distance,
    home::{
        cards::{OpenBenchPanel, card_homes::staged_at},
        hud::GATE_ALERTS,
        hud_alerts::{AlertButton, AlertsBar, HomeAlerts, Notification},
        hud_model::{Alert, AlertKind},
        layout::Place,
        month_window::OpenTheMonth,
        pick::HomeSelection,
        table_fixture::{settle, stand, table},
        text::{HomeText, set_aside_line},
        tree_wall::NewsSlot,
    },
    tests::Scratch,
    widgets::ui_fixtures::{
        EDGE_TOLERANCE_PX, SCREEN, drag, press_at, queue_button, rect_on_screen, resize_view,
        wheel_at,
    },
};

/// The size of the window and the UI scale.
type View = (UVec2, f32);

const USUAL: View = (SCREEN, 1.);
const LOW: View = (UVec2::new(720, 400), 1.);
/// As much room as in `LOW`.
const LOW_SCALED: View = (UVec2::new(1080, 600), 1.5);
const LARGE: View = (UVec2::new(2560, 1440), 1.);
/// The bar has small letters here.
const NARROW: View = (UVec2::new(300, 900), 1.);
/// Here the bar can be too small for the count.
const TIGHT: [View; 3] = [LOW, LOW_SCALED, NARROW];

/// The notices of the play that showed the fault, newest first.
const FOUR_NOTICES: [&str; 4] = [
    "A Trial asks: open or closed, day 20",
    "Bumper harvest, day 20",
    "Bench 2 is free, day 16",
    "Mending nets done, day 16",
];

fn home_with_notices(scratch: &Scratch, newest_first: &[&str]) -> (App, Entity) {
    let (mut app, screen) = table(scratch);
    // As in the game, where it takes the wheel over every other list.
    app.add_plugins(ScrollAreaPlugin);
    stand(&mut app, staged_at(dusk_of(10) + 1));
    let mut notices = HomeAlerts::default();
    for &words in newest_first.iter().rev() {
        notices.0.push(notice(words));
    }
    app.insert_resource(notices);
    settle(&mut app);
    (app, screen)
}

fn notice(words: &str) -> Alert {
    Alert {
        kind: AlertKind::Prompt,
        text: words.to_owned(),
        place: None,
        day: 16,
    }
}

fn open_the_month(app: &mut App) {
    app.world_mut().trigger(OpenTheMonth);
    settle(app);
}

fn see_at(app: &mut App, screen: Entity, (size, scale): View) {
    resize_view(app, screen, size, scale);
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

fn whole_notices(app: &mut App) -> usize {
    whole_buttons(app).len()
}

/// The notices that can be read whole, newest first, with their places in the list. Panics at one
/// that is cut.
fn whole_buttons(app: &mut App) -> Vec<(usize, Entity)> {
    let buttons = all_with::<AlertButton>(app);
    let whole = buttons.into_iter().filter(|&button| is_whole(app, button));
    let place_of = |button| app.world().get::<AlertButton>(button).unwrap().0;
    let mut whole: Vec<_> = whole.map(|button| (place_of(button), button)).collect();
    whole.sort_unstable();
    whole
}

fn seen_notices(app: &mut App) -> Vec<usize> {
    let whole = whole_buttons(app);
    whole.into_iter().map(|(place, _)| place).collect()
}

fn is_whole(app: &App, notice: Entity) -> bool {
    let at = rect_on_screen(app, notice);
    if at.is_empty() {
        return false;
    }
    let clip = app.world().get::<CalculatedClip>(notice);
    let is_seen = |y: f32| {
        let point = on_the_window(app, vec2(at.center().x, y));
        clip.is_none_or(|clip| clip.contains_point(point))
    };
    let inner = at.inflate(-EDGE_TOLERANCE_PX);
    let seen = [inner.min.y, at.center().y, inner.max.y].map(is_seen);
    assert!(
        seen == [true; 3] || seen == [false; 3],
        "the notice {at:?} is cut: {clip:?}"
    );
    seen[0]
}

/// Each notice is whole, or the bar says how many more there are, clear of the whole ones. Only in a
/// tight view may the bar have no room for the words: there the line in the corner says how many
/// there are beside its own.
fn assert_nothing_is_lost(app: &mut App, notices: usize, view: View) {
    let left_out = notices - whole_notices(app);
    let said = said_count(app);
    println!("{view:?}: {left_out} of {notices} notices left out, the bar says {said:?}");
    match said {
        Some((words, at)) => {
            assert_eq!(words, more_words(left_out));
            assert_ne!(left_out, 0);
            assert_stands_clear_in_the_bar(app, at);
        }
        None if left_out == 0 => {}
        None => {
            assert!(TIGHT.contains(&view), "{left_out} notices are missing");
            assert_the_corner_tells_of(app, notices);
        }
    }
}

/// "+2 more" and where it stands, if the bar says so.
fn said_count(app: &mut App) -> Option<(String, Rect)> {
    let bar = the_bar(app);
    lines_under(app, bar)
        .into_iter()
        .find(|(words, at)| words.ends_with(" more") && !at.is_empty())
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
    see_at(&mut app, screen, USUAL);
    open_the_month(&mut app);
    assert_eq!(whole_notices(&mut app), FOUR_NOTICES.len());
}

#[test]
fn every_notice_shows_at_1280_by_720_with_no_window_open() {
    let scratch = Scratch::new("notices-over-the-city");
    let (mut app, screen) = home_with_notices(&scratch, &GATE_ALERTS);
    see_at(&mut app, screen, USUAL);
    assert_eq!(whole_notices(&mut app), GATE_ALERTS.len());
}

/// The news row and the bar both show in the middle, above an open window of a Bench.
#[test]
fn the_notices_keep_clear_of_the_news_row_while_a_bench_is_open() {
    let scratch = Scratch::new("notices-and-news");
    let (mut app, screen) = home_with_notices(&scratch, &FOUR_NOTICES);
    app.insert_resource(HomeSelection {
        benches: vec![BenchId(0)],
        place: None,
    });
    for is_job_panel_open in [false, true] {
        if is_job_panel_open {
            app.world_mut().trigger(OpenBenchPanel);
        }
        for view in [USUAL, LOW, LOW_SCALED] {
            see_at(&mut app, screen, view);
            let news = all_with::<NewsSlot>(&mut app)[0];
            let news = rect_on_screen(&app, news);
            let bar = seen(&mut app).frame;
            println!("{view:?}, job panel {is_job_panel_open}: news {news:?}, bar {bar:?}");
            assert!(!news.is_empty());
            assert!(news.intersect(bar).is_empty(), "{news:?} over {bar:?}");
            assert_nothing_is_lost(&mut app, FOUR_NOTICES.len(), view);
            let has_room = !is_job_panel_open || view == USUAL;
            assert_eq!(whole_notices(&mut app) > 0, has_room, "{view:?}");
        }
    }
}

#[test]
fn no_notice_is_cut_and_the_bar_says_how_many_more_there_are() {
    for notices in [&FOUR_NOTICES[..1], &FOUR_NOTICES, &GATE_ALERTS] {
        let scratch = Scratch::new("notices-never-cut");
        let (mut app, screen) = home_with_notices(&scratch, notices);
        for view in [USUAL, LOW, LOW_SCALED, LARGE] {
            see_at(&mut app, screen, view);
            assert_nothing_is_lost(&mut app, notices.len(), view);
        }
        open_the_month(&mut app);
        for view in [LARGE, LOW_SCALED, LOW, USUAL] {
            see_at(&mut app, screen, view);
            assert_nothing_is_lost(&mut app, notices.len(), view);
        }
    }
}

/// What the player sees of the bar: its frame, the whole notices with their places, and the count.
#[derive(PartialEq, Debug)]
struct Seen {
    frame: Rect,
    notices: Vec<Rect>,
    count: Option<(String, Rect)>,
}

fn seen(app: &mut App) -> Seen {
    let bar = the_bar(app);
    let whole = whole_buttons(app);
    let places = whole.iter().map(|&(_, button)| rect_on_screen(app, button));
    Seen {
        frame: rect_on_screen(app, bar),
        notices: places.collect(),
        count: said_count(app),
    }
}

/// One update after the list has changed.
fn assert_the_bar_is_right_at_once(app: &mut App, notices: usize, view: View) {
    let at_once = seen(app);
    assert_nothing_is_lost(app, notices, view);
    settle(app);
    assert_eq!(at_once, seen(app), "{notices} notices at {view:?}");
}

fn click_the_first_notice(app: &mut App, screen: Entity) {
    let first = seen(app).notices[0].center();
    let at = on_the_window(app, first);
    press_at(app, screen, at);
    queue_button(app, screen, ButtonState::Released);
    app.update();
}

/// Where the pointer is for a place in UI pixels.
fn on_the_window(app: &App, place: Vec2) -> Vec2 {
    place * app.world().resource::<UiScale>().0
}

#[test]
fn the_bar_is_right_in_the_first_frame_after_a_notice_comes_or_goes() {
    for (view, is_month_open) in [
        (USUAL, false),
        (USUAL, true),
        (LOW, false),
        (LOW_SCALED, false),
    ] {
        let scratch = Scratch::new("notices-at-once");
        let (mut app, screen) = home_with_notices(&scratch, &[]);
        see_at(&mut app, screen, view);
        if is_month_open {
            open_the_month(&mut app);
        }
        for (before, words) in GATE_ALERTS.iter().rev().enumerate() {
            let mut alerts = app.world_mut().resource_mut::<HomeAlerts>();
            alerts.0.push(notice(words));
            app.update();
            assert_the_bar_is_right_at_once(&mut app, before + 1, view);
        }
        for left in (1..GATE_ALERTS.len()).rev() {
            click_the_first_notice(&mut app, screen);
            let listed = app.world().resource::<HomeAlerts>().0.list().len();
            assert_eq!(listed, left, "one click takes one notice");
            assert_the_bar_is_right_at_once(&mut app, left, view);
        }
    }
}

#[test]
fn a_narrow_bar_keeps_its_small_letters_when_a_notice_comes() {
    let scratch = Scratch::new("notices-narrow");
    let (mut app, screen) = home_with_notices(&scratch, &FOUR_NOTICES[1..]);
    see_at(&mut app, screen, NARROW);
    let bar = the_bar(&mut app);
    let bounds = app.world().get::<widgets::DragBounds>(bar).unwrap().0;
    assert!((1. ..300.).contains(&bounds.width()), "{bounds:?}");
    let mut alerts = app.world_mut().resource_mut::<HomeAlerts>();
    alerts.0.push(notice(FOUR_NOTICES[0]));
    app.update();
    assert_the_bar_is_right_at_once(&mut app, FOUR_NOTICES.len(), NARROW);
}

/// Five notices of which each has a row of its own, and the bar has room for one row.
fn one_notice_at_a_time(scratch: &Scratch, view: View) -> (App, Entity) {
    let (mut app, screen) = home_with_notices(scratch, &GATE_ALERTS);
    see_at(&mut app, screen, view);
    assert_eq!(seen_notices(&mut app), [0]);
    (app, screen)
}

fn turn_over_the_bar(app: &mut App, screen: Entity, unit: MouseScrollUnit, y: f32) {
    let bar = the_bar(app);
    let at = on_the_window(app, rect_on_screen(app, bar).center());
    wheel_at(app, screen, at, unit, y);
}

#[test]
fn each_notch_of_the_wheel_brings_the_next_whole_row_and_the_ends_hold() {
    for view in [LOW, LOW_SCALED] {
        let scratch = Scratch::new("notices-wheel");
        let (mut app, screen) = one_notice_at_a_time(&scratch, view);
        let down = [1, 2, 3, 4, 4, 4].map(|row| (-1., row));
        let up = [3, 2, 1, 0, 0].map(|row| (1., row));
        for (lines, row) in down.into_iter().chain(up) {
            turn_over_the_bar(&mut app, screen, MouseScrollUnit::Line, lines);
            assert_eq!(seen_notices(&mut app), [row], "{view:?}");
            assert_nothing_is_lost(&mut app, GATE_ALERTS.len(), view);
        }
    }
}

#[test]
fn the_small_steps_of_a_touchpad_add_up_to_whole_rows() {
    const STEP_PX: f32 = 7.;
    let scratch = Scratch::new("notices-touchpad");
    let (mut app, screen) = one_notice_at_a_time(&scratch, LOW);
    let steps_to_the_end = (rows_px(5.) / STEP_PX) as usize;
    for (pixels, end) in [(-STEP_PX, 4), (STEP_PX, 0)] {
        let mut shown = seen_notices(&mut app)[0];
        for _ in 0..steps_to_the_end {
            turn_over_the_bar(&mut app, screen, MouseScrollUnit::Pixel, pixels);
            assert_nothing_is_lost(&mut app, GATE_ALERTS.len(), LOW);
            let [now] = seen_notices(&mut app)[..] else {
                panic!("one row shows at a time");
            };
            assert!(now.abs_diff(shown) <= 1, "{shown} to {now}");
            shown = now;
        }
        assert_eq!(shown, end);
    }
}

#[test]
fn the_wheel_turns_one_row_wherever_it_is_over_the_bar_and_not_the_city() {
    let scratch = Scratch::new("notices-wheel-anywhere");
    let (mut app, screen) = one_notice_at_a_time(&scratch, LOW);
    let bar = the_bar(&mut app);
    let frame = rect_on_screen(&app, bar);
    let notice = seen(&mut app).notices[0].center();
    let (_, count) = said_count(&mut app).expect("the bar says how many more");
    let edge = vec2(frame.min.x + SURFACE_BORDER_PX + 2., frame.center().y);
    let height = camera_distance(&mut app);
    for at in [count.center(), edge, notice] {
        wheel_at(&mut app, screen, at, MouseScrollUnit::Line, -1.);
        assert_eq!(seen_notices(&mut app), [1], "down over {at}");
        wheel_at(&mut app, screen, at, MouseScrollUnit::Line, 1.);
        assert_eq!(seen_notices(&mut app), [0], "up over {at}");
    }
    assert_eq!(camera_distance(&mut app), height);
}

#[test]
fn a_press_between_two_notices_drags_the_bar() {
    let scratch = Scratch::new("notices-drag");
    let (mut app, screen) = home_with_notices(&scratch, &GATE_ALERTS);
    see_at(&mut app, screen, USUAL);
    let before = seen(&mut app);
    let [first, second] = [before.notices[0], before.notices[1]];
    assert_eq!(first.center().y, second.center().y);
    let gap = vec2((first.max.x + second.min.x) / 2., first.center().y);
    drag(&mut app, screen, gap, vec2(0., -40.));
    settle(&mut app);
    let after = seen(&mut app);
    assert_eq!(after.frame.min.y, before.frame.min.y - 40.);
    assert_eq!(after.notices.len(), before.notices.len());
}

/// A save in a deep folder: its notice is higher than the room at `LOW`.
const DEEP_SAVE: &str = "/run/media/player/A large disk for games and pictures/\
    Everything from the old computer in the room upstairs/Copies of the last winter/Games/Strategy/\
    Aetherfall/The games of the winter holidays/Played together with the family/\
    A second try with the other Bench first/aetherfall/home/save.bad.ron";

struct TallNotice {
    button: Entity,
    /// What is seen of the notices, with the margin for a lifted one.
    seen: Rect,
    lines: Vec<Rect>,
}

fn tall_notice(app: &mut App) -> TallNotice {
    let buttons = all_with::<AlertButton>(app);
    let is_newest = |button: &Entity| app.world().get::<AlertButton>(*button).unwrap().0 == 0;
    let button = buttons.into_iter().find(is_newest).expect("a notice");
    let rows = all_with::<NoticeRows>(app)[0];
    let inner = |entity| app.world().get::<Children>(entity).unwrap()[0];
    let words = inner(inner(button));
    let FontSize::Px(letters_px) = app.world().get::<TextFont>(words).unwrap().font_size else {
        panic!("the letters have their size in pixels");
    };
    let line_px = one_line_px(letters_px);
    let words = rect_on_screen(app, words);
    let count = (words.height() / line_px).round() as usize;
    let line = |n: usize| {
        let top = words.min + Vec2::Y * line_px * n as f32;
        Rect::from_corners(top, top + vec2(words.width(), line_px))
    };
    TallNotice {
        button,
        seen: rect_on_screen(app, rows).inflate(ACTION_GAP_PX / 2.),
        lines: (0..count).map(line).collect(),
    }
}

/// Turns the wheel one notch at a time until the last line of the newest notice shows, and gives the
/// lines that could be read whole on the way.
fn read_to_the_last_line(app: &mut App, screen: Entity) -> BTreeSet<usize> {
    let mut read = BTreeSet::new();
    let lines = tall_notice(app).lines.len();
    for _ in 0..lines {
        let notice = tall_notice(app);
        let is_read = |&n: &usize| holds(notice.seen, notice.lines[n]);
        read.extend((0..lines).filter(is_read));
        if read.contains(&(lines - 1)) {
            break;
        }
        turn_over_the_bar(app, screen, MouseScrollUnit::Line, -1.);
    }
    read
}

fn listed_words(app: &App) -> Vec<String> {
    let alerts = app.world().resource::<HomeAlerts>().0.list();
    alerts.iter().map(|alert| alert.text.clone()).collect()
}

fn deep_save_notice() -> String {
    set_aside_line(Path::new(DEEP_SAVE), &HomeText::builtin().unwrap())
}

fn space_of_the_bar(app: &mut App) -> Rect {
    let bar = the_bar(app);
    app.world().get::<widgets::DragBounds>(bar).unwrap().0
}

/// As a click in the city does, which opens the panel of the place.
fn select(app: &mut App, place: Option<Place>) {
    app.insert_resource(HomeSelection {
        benches: vec![],
        place,
    });
    settle(app);
}

fn assert_read_counted_and_clicked_away(notices: &[&str], selected: Option<Place>) {
    let scratch = Scratch::new("notices-tall");
    let (mut app, screen) = home_with_notices(&scratch, notices);
    see_at(&mut app, screen, LOW);
    select(&mut app, selected);
    let space = space_of_the_bar(&mut app);
    let notice = tall_notice(&mut app);
    let height = rect_on_screen(&app, notice.button).height();
    println!(
        "{selected:?} selected: the first of {} is {height} px high in {space:?}",
        notices.len()
    );
    assert!(height > space.height() - BAR_FRAME_PX, "it fits");

    let read = read_to_the_last_line(&mut app, screen);
    assert_eq!(read, (0..notice.lines.len()).collect());
    let others = &notices[1..];
    match said_count(&mut app) {
        Some((words, _)) => assert_eq!(words, more_words(others.len())),
        None => assert_the_corner_tells_of(&mut app, notices.len()),
    }

    let on_the_notice = tall_notice(&mut app).seen.center();
    press_at(&mut app, screen, on_the_notice);
    queue_button(&mut app, screen, ButtonState::Released);
    app.update();
    assert_eq!(listed_words(&app), others);
}

#[test]
fn a_notice_higher_than_the_room_is_read_by_the_wheel_counted_and_clicked_away() {
    let tall = deep_save_notice();
    for selected in [None, Some(Place::WeighHouse)] {
        for others in [&[][..], &GATE_ALERTS[..4]] {
            let notices = [&[tall.as_str()], others].concat();
            assert_read_counted_and_clicked_away(&notices, selected);
        }
    }
}

#[test]
fn the_wheel_goes_on_from_a_tall_notice_to_the_next_and_back() {
    let tall = deep_save_notice();
    let scratch = Scratch::new("notices-tall-wheel");
    let (mut app, screen) = home_with_notices(&scratch, &[&tall, GATE_ALERTS[0]]);
    see_at(&mut app, screen, LOW);
    read_to_the_last_line(&mut app, screen);
    turn_over_the_bar(&mut app, screen, MouseScrollUnit::Line, -1.);
    assert_eq!(seen_notices(&mut app), [1]);
    turn_over_the_bar(&mut app, screen, MouseScrollUnit::Line, 20.);
    let notice = tall_notice(&mut app);
    assert!(holds(notice.seen, notice.lines[0]));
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
    let fit = BarFit::in_room(&notices_of(&[296., 213., 206., 235.]), room, 0);
    assert_eq!((fit.left_out, fit.more), (1, MoreWords::Beside));
    assert_eq!(fit.rows.y, rows_px(1.));
}

#[test]
fn a_narrow_room_says_the_count_below_and_does_not_squeeze_the_notices() {
    let room = Vec2::new(220., 180.);
    let fit = BarFit::in_room(&notices_of(&[190., 170., 180., 150.]), room, 0);
    assert_eq!((fit.left_out, fit.more), (2, MoreWords::Below));
    assert_eq!(fit.rows, Vec2::new(220. - BAR_FRAME_PX, rows_px(2.)));
}

#[test]
fn a_narrow_and_low_room_keeps_its_one_row_and_leaves_the_count_to_the_corner() {
    let room = Vec2::new(220., 90.);
    let fit = BarFit::in_room(&notices_of(&[190., 170., 180.]), room, 0);
    assert_eq!((fit.left_out, fit.more), (2, MoreWords::Nowhere));
    assert_eq!(fit.rows.y, rows_px(1.));
}

#[test]
fn a_room_for_every_notice_says_no_count() {
    let room = Vec2::new(1000., 400.);
    let fit = BarFit::in_room(&notices_of(&[500., 500., 500.]), room, 0);
    assert_eq!((fit.left_out, fit.more), (0, MoreWords::Nowhere));
    assert_eq!(fit.rows.y, rows_px(3.));
}

/// A notice of three lines stands between two of one line.
#[test]
fn rows_of_different_heights_stay_whole_on_every_page() {
    const LOW_PX: f32 = ACTION_HEIGHT_PX;
    const HIGH_PX: f32 = 62.;
    const TO_THE_HIGH_ONE_PX: f32 = LOW_PX + ACTION_GAP_PX;
    const TO_THE_LAST_PX: f32 = TO_THE_HIGH_ONE_PX + HIGH_PX + ACTION_GAP_PX;
    let mut notices = notices_of(&[190., 190., 190.]);
    notices[1].y = HIGH_PX;
    let room = Vec2::new(300., BAR_FRAME_PX + HIGH_PX);
    for (stop, height, turned_px) in [
        (0, LOW_PX, 0.),
        (1, HIGH_PX, TO_THE_HIGH_ONE_PX),
        (2, LOW_PX, TO_THE_LAST_PX),
        (9, LOW_PX, TO_THE_LAST_PX),
    ] {
        let fit = BarFit::in_room(&notices, room, stop);
        assert_eq!((fit.rows.y, fit.turned_px), (height, turned_px));
        assert_eq!((fit.left_out, fit.last_stop), (2, 2));
    }
}

/// A notice of three lines in the lowest room that the bar takes, alone and before four others.
#[test]
fn a_notice_higher_than_the_room_has_a_stop_for_each_part_of_it() {
    const HIGH_PX: f32 = 62.;
    const LOW_PX: f32 = ACTION_HEIGHT_PX;
    let room = Vec2::new(300., BAR_FRAME_PX + LOW_PX);
    for others in [0, 4] {
        let mut notices = notices_of(&[270.; 5][..=others]);
        notices[0].y = HIGH_PX;
        for (stop, turned_px) in [(0, 0.), (1, HIGH_PX - LOW_PX)] {
            let fit = BarFit::in_room(&notices, room, stop);
            assert_eq!((fit.rows.y, fit.turned_px), (LOW_PX, turned_px));
            assert_eq!(fit.left_out, others);
        }
        let end = BarFit::in_room(&notices, room, 9);
        let to_the_others = if others == 0 { -LOW_PX } else { ACTION_GAP_PX };
        let before_the_last = others.saturating_sub(1) as f32 * ROW_STEP_PX;
        assert_eq!(end.turned_px, HIGH_PX + to_the_others + before_the_last);
    }
}

#[test]
fn a_tall_notice_is_passed_part_by_part_wherever_it_stands() {
    const TALL_PX: f32 = 200.;
    const LOW_PX: f32 = ACTION_HEIGHT_PX;
    const ROOM_PX: f32 = 100.;
    const TO_THE_TALL_ONE_PX: f32 = LOW_PX + ACTION_GAP_PX;
    const PAST_A_TALL_ONE_PX: f32 = TALL_PX + ACTION_GAP_PX;
    let parts_from = |start: f32| [0., 50., 100.].map(|part| (ROOM_PX, start + part));
    let in_the_middle = [
        &[(LOW_PX, 0.)][..],
        &parts_from(TO_THE_TALL_ONE_PX),
        &[(LOW_PX, TO_THE_TALL_ONE_PX + PAST_A_TALL_ONE_PX)],
    ];
    let two_tall = [&parts_from(0.)[..], &parts_from(PAST_A_TALL_ONE_PX)];
    let room = Vec2::new(300., BAR_FRAME_PX + ROOM_PX);
    for (heights, stops) in [
        (&[LOW_PX, TALL_PX, LOW_PX][..], in_the_middle.concat()),
        (&[TALL_PX, TALL_PX], two_tall.concat()),
    ] {
        let notices: Vec<_> = heights.iter().map(|&high| Vec2::new(270., high)).collect();
        for (stop, &expected) in stops.iter().enumerate() {
            let fit = BarFit::in_room(&notices, room, stop);
            assert_eq!((fit.rows.y, fit.turned_px), expected, "{heights:?} {stop}");
            assert_eq!(fit.left_out, heights.len() - 1);
            assert_eq!(fit.last_stop, stops.len() - 1);
        }
    }
}

#[test]
fn the_count_takes_no_room_that_a_high_notice_needs() {
    const HIGH_PX: f32 = 62.;
    let mut notices = notices_of(&[190., 190.]);
    notices[0].y = HIGH_PX;
    let room = Vec2::new(220., BAR_FRAME_PX + HIGH_PX + ACTION_GAP_PX);
    let fit = BarFit::in_room(&notices, room, 0);
    assert_eq!((fit.rows.y, fit.more), (HIGH_PX, MoreWords::Nowhere));
    assert_eq!(fit.left_out, 1);
}
