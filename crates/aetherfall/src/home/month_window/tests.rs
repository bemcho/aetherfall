//! The Month in the live game as it is launched, with its real key, clicks and buttons.

use af_cards::use_row::Area;
use af_home::{
    sim::HomeSim,
    testkit::{carried, home, month_after, play_a_month, run_quietly_to_tick, to_covenant},
    time::{dawn_of, dusk_of},
};
use af_sim::ids::Faction;
use bevy::camera::visibility::InheritedVisibility;
use gt_camera::OrbitControls;
use gt_settings::{Binding, Bindings};

use super::{
    chart::{AimTag, DaySign, PurseTag},
    *,
};
use crate::{
    curve::Stretch,
    home::{
        cards::card_homes::staged_at,
        covenant_scene::say_homes::staged_save,
        hud::{DocketDays, DocketTitle},
        hud_alerts::one_line_px,
        hud_format::whole_aether,
        month_words::day_rows,
        table_fixture::{settle, stand, table},
        text::HomeText,
        tree_wall::NewsSlot,
        ui_toggle::fixtures::{Showing, hide, minimize, press_the_chip_of, showing},
    },
    tests::{Scratch, tap},
    ui_theme::{ACTION_GAP_PX, whole_rows::FADE_PX},
    widgets::ui_fixtures::{
        EDGE_TOLERANCE_PX, SCREEN, drag, point_at, press_at, rect_on_screen, release, resize_view,
    },
};

const MONTH: &str = "month";
const LOW_SCREEN: UVec2 = UVec2::new(720, 400);

/// Day 19 after a battle and a Say, with nothing that waits for the player.
fn a_played_month() -> HomeSim {
    let mut sim = home();
    to_covenant(&mut sim, Area::People, carried(Faction::Tidewardens));
    run_quietly_to_tick(&mut sim, dawn_of(19) + 1);
    assert!(!sim.blocked(), "{:?}", sim.ledger().prompts);
    sim
}

fn is_open(app: &mut App) -> bool {
    count::<MonthWindow>(app) == 1
}

fn count<M: Component>(app: &mut App) -> usize {
    let world = app.world_mut();
    world.query_filtered::<(), With<M>>().iter(world).count()
}

fn the_one<M: Component>(app: &mut App) -> Entity {
    let world = app.world_mut();
    world
        .query_filtered::<Entity, With<M>>()
        .single(world)
        .unwrap_or_else(|error| panic!("{}: {error}", std::any::type_name::<M>()))
}

fn open(app: &mut App) {
    app.world_mut().trigger(OpenTheMonth);
    settle(app);
    assert!(is_open(app));
}

/// The texts at any depth under `root`.
fn texts_under(app: &mut App, root: Entity) -> Vec<(Entity, String)> {
    let world = app.world();
    let below = |entity: &Entity| {
        world
            .get::<Children>(*entity)
            .into_iter()
            .flatten()
            .copied()
            .collect::<Vec<_>>()
    };
    let mut found = vec![];
    let mut open = vec![root];
    while let Some(entity) = open.pop() {
        if let Some(text) = world.get::<Text>(entity) {
            found.push((entity, text.0.clone()));
        }
        open.extend(below(&entity));
    }
    found
}

fn words_under(app: &mut App, root: Entity) -> Vec<String> {
    texts_under(app, root)
        .into_iter()
        .map(|(_, words)| words)
        .collect()
}

fn click(app: &mut App, screen: Entity, at: Vec2) {
    press_at(app, screen, at);
    release(app, screen);
    settle(app);
}

fn click_on<M: Component>(app: &mut App, screen: Entity) {
    let node = the_one::<M>(app);
    let middle = rect_on_screen(app, node).center();
    click(app, screen, middle);
}

fn middle_of_day(app: &mut App, day: Day) -> Vec2 {
    let world = app.world_mut();
    let cell = world
        .query::<(Entity, &DayCell)>()
        .iter(world)
        .find_map(|(entity, cell)| (cell.0 == day).then_some(entity))
        .expect("each day has its place on the axis");
    rect_on_screen(app, cell).center()
}

fn told(app: &mut App) -> Option<DayChip> {
    let world = app.world_mut();
    world.query::<&DayChip>().iter(world).next().cloned()
}

fn words() -> HomeText {
    HomeText::builtin().expect("the home text")
}

#[test]
fn the_key_opens_it_on_today_and_closes_it() {
    let scratch = Scratch::new("month-key");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_at(dusk_of(10) + 1));
    assert!(!is_open(&mut app));

    tap(&mut app, KeyCode::KeyM);
    settle(&mut app);

    let window = the_one::<MonthWindow>(&mut app);
    let said = words_under(&mut app, window);
    assert!(said.contains(&"The Month".to_owned()), "{said:?}");
    assert!(said.contains(&"Day 10 of 45".to_owned()), "{said:?}");

    tap(&mut app, KeyCode::KeyM);
    settle(&mut app);
    assert!(!is_open(&mut app));
}

#[test]
fn a_click_on_the_dockets_title_opens_it_and_one_beside_it_does_not() {
    let scratch = Scratch::new("month-docket-title");
    let (mut app, screen) = table(&scratch);
    stand(&mut app, staged_at(dusk_of(10) + 1));

    click_on::<DocketDays>(&mut app, screen);
    assert!(!is_open(&mut app), "the days are not the title");

    click_on::<DocketTitle>(&mut app, screen);
    assert!(is_open(&mut app));
}

#[test]
fn a_drag_of_the_docket_by_its_title_opens_nothing_and_the_next_click_does() {
    let scratch = Scratch::new("month-docket-drag");
    let (mut app, screen) = table(&scratch);
    stand(&mut app, staged_at(dusk_of(10) + 1));
    let title = the_one::<DocketTitle>(&mut app);
    let at = rect_on_screen(&app, title).center();

    drag(&mut app, screen, at, Vec2::new(60., 30.));
    settle(&mut app);
    assert!(!is_open(&mut app), "a drag is no click");
    assert_ne!(rect_on_screen(&app, title).center(), at, "it moved");

    click_on::<DocketTitle>(&mut app, screen);
    assert!(is_open(&mut app));
}

#[test]
fn its_button_and_escape_close_it() {
    let scratch = Scratch::new("month-close");
    let (mut app, screen) = table(&scratch);
    stand(&mut app, staged_at(dusk_of(10) + 1));

    open(&mut app);
    click_on::<CloseTheMonth>(&mut app, screen);
    assert!(!is_open(&mut app));

    open(&mut app);
    tap(&mut app, KeyCode::Escape);
    settle(&mut app);
    assert!(!is_open(&mut app));
}

#[test]
fn the_key_brings_a_window_that_was_put_away_back_in_full() {
    let scratch = Scratch::new("month-put-away");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_at(dusk_of(10) + 1));
    open(&mut app);

    for put_away in [minimize, hide] {
        put_away(&mut app, MONTH);
        assert_ne!(showing(&mut app, MONTH), Showing::InFull);
        tap(&mut app, KeyCode::KeyM);
        settle(&mut app);
        assert_eq!(showing(&mut app, MONTH), Showing::InFull);
    }

    hide(&mut app, MONTH);
    press_the_chip_of(&mut app, MONTH);
    assert_eq!(showing(&mut app, MONTH), Showing::InFull);
}

#[test]
fn the_days_of_a_played_month_stand_in_the_list_newest_first() {
    let scratch = Scratch::new("month-list");
    let (mut app, _) = table(&scratch);
    let sim = a_played_month();
    let rows = day_rows(&sim, &words());
    assert!(rows.len() > 5, "a played Month has days to tell");
    stand(&mut app, sim);
    open(&mut app);

    let world = app.world_mut();
    let list = world
        .query_filtered::<&Children, With<DayList>>()
        .single(world)
        .unwrap()
        .to_vec();
    let listed: Vec<Entity> = list
        .into_iter()
        .filter(|&row| app.world().get::<ListedDay>(row).is_some())
        .collect();
    assert_eq!(listed.len(), rows.len());
    for (&entity, row) in listed.iter().zip(&rows) {
        let said = words_under(&mut app, entity);
        for wanted in [&row.days(&words()), &row.told, &row.aether] {
            assert!(said.contains(wanted), "{wanted:?} in {said:?}");
        }
        for change in &row.changes {
            let is_said = said.iter().any(|line| line.starts_with(&change.words));
            assert!(is_said, "{change:?} in {said:?}");
        }
    }
    let newest_first = rows.windows(2).all(|pair| pair[0].first > pair[1].last);
    assert!(newest_first, "{rows:?}");
}

#[test]
fn the_curve_goes_through_the_purse_of_each_written_day_and_ends_today() {
    let scratch = Scratch::new("month-curve");
    let (mut app, _) = table(&scratch);
    let sim = a_played_month();
    let pages: Vec<(Day, i64)> = sim
        .day_book()
        .pages()
        .iter()
        .map(|page| (page.day, whole_aether(page.purse)))
        .collect();
    let (today, purse, aim) = (
        sim.day(),
        whole_aether(sim.ledger().aether),
        sim.purse_target(),
    );
    stand(&mut app, sim);
    open(&mut app);

    let world = app.world_mut();
    let look = world.query::<&ChartLook>().single(world).unwrap().clone();
    let points = look.purse_points();

    assert_eq!(points.len(), pages.len());
    assert_eq!(pages.last(), Some(&(today, purse)), "no point after today");
    for (point, (day, _)) in points.iter().zip(&pages) {
        assert_eq!(point.x, look.x_of(*day));
        assert!((0. ..=look.fit.chart_height_px).contains(&point.y));
    }
    for (pair, days) in points.windows(2).zip(pages.windows(2)) {
        let (lower, higher) = (pair[0].y > pair[1].y, days[0].1 < days[1].1);
        assert_eq!(lower, higher, "more Aether stands higher: {days:?}");
    }
    let dashes = count::<Stretch>(&mut app) - (points.len() - 1);
    assert!(dashes > 20, "the Aim is a dashed line");
    let tag = |app: &mut App, tag: Entity| words_under(app, tag).concat();
    let purse_tag = the_one::<PurseTag>(&mut app);
    assert_eq!(tag(&mut app, purse_tag), format!("Aether {purse}"));
    let aim_tag = the_one::<AimTag>(&mut app);
    assert_eq!(tag(&mut app, aim_tag), format!("Aim {aim}"));
}

#[test]
fn a_new_day_makes_the_curve_longer_and_a_step_within_a_day_leaves_it() {
    let scratch = Scratch::new("month-curve-again");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_at(dawn_of(5) + 1));
    open(&mut app);
    let stretches = |app: &mut App| {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<Stretch>>()
            .iter(world)
            .collect::<Vec<_>>()
    };
    let before = stretches(&mut app);

    stand(&mut app, staged_at(dawn_of(5) + 2));
    assert_eq!(stretches(&mut app), before, "nothing it shows has changed");

    stand(&mut app, staged_at(dawn_of(6) + 1));
    assert_ne!(stretches(&mut app), before);
}

#[test]
fn a_day_says_its_words_under_the_pointer_and_a_click_goes_to_it() {
    let scratch = Scratch::new("month-pointer");
    let (mut app, screen) = table(&scratch);
    stand(&mut app, a_played_month());
    open(&mut app);
    assert_eq!(told(&mut app), None);

    let day_1 = middle_of_day(&mut app, 1);
    point_at(&mut app, screen, day_1);
    settle(&mut app);
    let chip = told(&mut app).expect("the pointed day speaks");
    assert_eq!(chip.day, 1);
    assert!(chip.words.starts_with("Day 1"), "{chip:?}");

    point_at(&mut app, screen, Vec2::new(1270., 710.));
    settle(&mut app);
    assert_eq!(told(&mut app), None, "it is silent once the pointer left");

    click(&mut app, screen, day_1);
    point_at(&mut app, screen, Vec2::new(1270., 710.));
    settle(&mut app);
    assert_eq!(told(&mut app).map(|chip| chip.day), Some(1));
    assert!(
        is_whole_in_the_list(&mut app, 1),
        "the list went to the day"
    );
}

/// Whether the row of `day` lies in the list's viewport from its first to its last pixel.
fn is_whole_in_the_list(app: &mut App, day: Day) -> bool {
    let list = the_one::<DayList>(app);
    let viewport = rect_on_screen(app, list);
    let world = app.world_mut();
    let row = world
        .query::<(Entity, &ListedDay)>()
        .iter(world)
        .find_map(|(entity, row)| row.holds(day).then_some(entity))
        .expect("the day has a row");
    let row = rect_on_screen(app, row);
    row.min.y >= viewport.min.y - EDGE_TOLERANCE_PX
        && row.max.y <= viewport.max.y + EDGE_TOLERANCE_PX
}

#[test]
fn left_and_right_choose_a_day_and_leave_the_camera_alone() {
    let scratch = Scratch::new("month-arrows");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_at(dusk_of(10) + 1));
    let pans = |app: &mut App| {
        let world = app.world_mut();
        let mut cameras = world.query::<&OrbitControls>();
        cameras.iter(world).all(|camera| camera.pan_keys.is_some())
    };
    assert!(pans(&mut app));
    open(&mut app);
    assert!(!pans(&mut app));

    for (key, day) in [
        (KeyCode::ArrowLeft, 9),
        (KeyCode::ArrowLeft, 8),
        (KeyCode::ArrowRight, 9),
        (KeyCode::ArrowRight, 10),
        (KeyCode::ArrowRight, 11),
    ] {
        tap(&mut app, key);
        settle(&mut app);
        assert_eq!(told(&mut app).map(|chip| chip.day), Some(day), "{key:?}");
    }

    tap(&mut app, KeyCode::KeyM);
    settle(&mut app);
    assert!(pans(&mut app), "the arrows are the camera's again");
}

#[test]
fn the_arrows_stop_at_both_ends_of_the_month() {
    let scratch = Scratch::new("month-ends");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_at(dawn_of(2) + 1));
    open(&mut app);
    for _ in 0..3 {
        tap(&mut app, KeyCode::ArrowLeft);
    }
    settle(&mut app);
    assert_eq!(told(&mut app).map(|chip| chip.day), Some(1));
    for _ in 0..50 {
        tap(&mut app, KeyCode::ArrowRight);
    }
    settle(&mut app);
    assert_eq!(told(&mut app).map(|chip| chip.day), Some(45));
}

#[test]
fn a_save_from_before_the_day_book_says_from_which_day_on_it_is_written() {
    let scratch = Scratch::new("month-old-save");
    let (mut app, _) = table(&scratch);
    let sim = staged_save("board_day8");
    let from = sim.day_book().from_day().unwrap_or(sim.day());
    assert!(from > 1, "the staged save is older than the day book");
    stand(&mut app, sim);
    open(&mut app);

    let list = the_one::<DayList>(&mut app);
    let said = words_under(&mut app, list);
    assert!(
        said.contains(&format!("Written from day {from} on.")),
        "{said:?}"
    );
}

#[test]
fn a_new_month_begins_with_an_empty_page_and_says_so() {
    let scratch = Scratch::new("month-next");
    let (mut app, _) = table(&scratch);
    let mut closed = home();
    play_a_month(&mut closed, "PLA-2c", Area::People);
    let next = month_after(&closed);
    stand(&mut app, next);
    open(&mut app);

    let list = the_one::<DayList>(&mut app);
    let said = words_under(&mut app, list).join(" ");
    assert!(said.contains("The Month has just begun."), "{said:?}");
    let lines = day_rows(&app.world().resource::<HomeGame>().sim, &words());
    assert!(lines.len() <= 1, "nothing of the last Month: {lines:?}");
}

#[test]
fn every_day_of_the_month_has_its_place_and_no_more_than_one_sign() {
    let scratch = Scratch::new("month-signs");
    let (mut app, _) = table(&scratch);
    stand(&mut app, a_played_month());
    open(&mut app);
    assert_eq!(count::<DayCell>(&mut app), 45);
    let world = app.world_mut();
    let look = world.query::<&ChartLook>().single(world).unwrap();
    let marked = look.days.iter().filter(|day| day.sign().is_some()).count();
    let kinds_in_the_key = 5;
    assert!(marked > 3);
    assert_eq!(count::<DaySign>(&mut app), marked + kinds_in_the_key);
}

#[test]
fn it_costs_nothing_while_it_is_closed() {
    let scratch = Scratch::new("month-closed");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_at(dusk_of(10) + 1));
    open(&mut app);
    tap(&mut app, KeyCode::KeyM);
    stand(&mut app, staged_at(dusk_of(11) + 1));
    assert_eq!(
        (count::<DayCell>(&mut app), count::<ListedDay>(&mut app)),
        (0, 0)
    );
}

#[test]
fn the_news_row_steps_aside_for_it() {
    let scratch = Scratch::new("month-news");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_at(dusk_of(10) + 1));
    let display = |app: &mut App| {
        let slot = the_one::<NewsSlot>(app);
        app.world().get::<Node>(slot).unwrap().display
    };
    assert_eq!(display(&mut app), Display::Flex);
    open(&mut app);
    assert_eq!(display(&mut app), Display::None);
    tap(&mut app, KeyCode::KeyM);
    settle(&mut app);
    assert_eq!(display(&mut app), Display::Flex);
}

#[test]
fn an_old_settings_file_with_m_on_something_else_keeps_it() {
    let scratch = Scratch::new("month-old-keys");
    std::fs::write(
        scratch.0.join("settings.txt"),
        "version = 1\nkeys.follow = KeyM\nkeys.hold = KeyN\n",
    )
    .unwrap();
    let (app, _) = table(&scratch);
    let bindings = app.world().resource::<Bindings<Action>>();
    assert_eq!(
        bindings.binding(Action::Follow),
        Binding::Key(KeyCode::KeyM)
    );
    assert_eq!(bindings.binding(Action::Hold), Binding::Key(KeyCode::KeyN));
    for moved in [Action::HomeMonth, Action::HomeNextStep] {
        let own = bindings.binding(moved);
        for taken in [KeyCode::KeyM, KeyCode::KeyN] {
            assert_ne!(own, Binding::Key(taken), "{moved:?}");
        }
    }
}

/// Every text outside the list is whole in the window, and every row of the list in its width.
#[test]
fn nothing_leaves_the_window_and_no_word_is_cut_at_any_size() {
    let scratch = Scratch::new("month-sizes");
    let (mut app, screen) = table(&scratch);
    stand(&mut app, a_played_month());
    open(&mut app);
    for (size, scale) in [
        (LOW_SCREEN, 1.),
        (SCREEN, 1.),
        (UVec2::new(1440, 800), 2.),
        (UVec2::new(2560, 1440), 2.),
    ] {
        resize_view(&mut app, screen, size, scale);
        settle(&mut app);
        let view = Rect::from_corners(Vec2::ZERO, size.as_vec2() / scale);
        let window = the_one::<MonthWindow>(&mut app);
        let frame = rect_on_screen(&app, window);
        assert_inside(frame, view, &format!("the window at {size} x{scale}"));
        let list = the_one::<DayList>(&mut app);
        let listed: Vec<Entity> = texts_under(&mut app, list)
            .into_iter()
            .map(|(entity, _)| entity)
            .collect();
        let column = rect_on_screen(&app, list);
        for (text, words) in texts_under(&mut app, window) {
            let is_seen = app
                .world()
                .get::<InheritedVisibility>(text)
                .is_some_and(|seen| seen.get());
            if !is_seen || words.is_empty() {
                continue;
            }
            let mut rect = rect_on_screen(&app, text);
            let limit = if listed.contains(&text) {
                (rect.min.y, rect.max.y) = (column.min.y, column.max.y);
                column
            } else {
                frame
            };
            assert_inside(rect, limit, &format!("{words:?} at {size} x{scale}"));
        }
    }
}

fn assert_inside(rect: Rect, limit: Rect, what: &str) {
    let limit = limit.inflate(EDGE_TOLERANCE_PX);
    let is_inside = limit.contains(rect.min) && limit.contains(rect.max);
    assert!(is_inside, "{what}: {rect:?} leaves {limit:?}");
}

/// How far below the top of a row's words something of the row ends.
fn foot_below_the_words(app: &App, words: Entity, other: Entity) -> f32 {
    rect_on_screen(app, other).max.y - rect_on_screen(app, words).min.y
}

#[test]
fn the_day_and_its_aether_stand_beside_the_first_line_of_a_row() {
    let scratch = Scratch::new("month-first-line");
    let (mut app, screen) = table(&scratch);
    let sim = a_played_month();
    let rows = day_rows(&sim, &words());
    stand(&mut app, sim);
    open(&mut app);
    for size in [LOW_SCREEN, SCREEN] {
        resize_view(&mut app, screen, size, 1.);
        settle(&mut app);
        let world = app.world_mut();
        let mut listed = world.query_filtered::<Entity, With<ListedDay>>();
        let listed: Vec<Entity> = listed.iter(world).collect();
        assert_eq!(listed.len(), rows.len());
        let one_line = one_line_px(UiTheme::HUD_TEXT_PX).ceil();
        let mut long_rows = 0;
        for entity in listed {
            let texts = texts_under(&mut app, entity);
            let of = |words: &str| texts.iter().find(|(_, said)| said == words).unwrap().0;
            let day = app.world().get::<ListedDay>(entity).unwrap();
            let row = rows.iter().find(|row| day.holds(row.first)).unwrap();
            let told = of(&row.told);
            long_rows += usize::from(rect_on_screen(&app, told).height() > 1.5 * one_line);
            for figure in [row.days(&words()), row.aether.clone()] {
                let foot = foot_below_the_words(&app, told, of(&figure));
                assert!(
                    (one_line - 4. ..=one_line + 1.).contains(&foot),
                    "{figure:?} ends {foot} px below the top of {:?} at {size}",
                    row.told
                );
            }
        }
        assert!(long_rows > 0, "no row of several lines at {size}");
    }
}

#[test]
fn the_line_under_the_last_row_keeps_a_gap() {
    let scratch = Scratch::new("month-beginning-gap");
    let (mut app, _) = table(&scratch);
    let mut sim = staged_save("board_day8");
    let later = dawn_of(sim.day() + 3) + 1;
    run_quietly_to_tick(&mut sim, later);
    stand(&mut app, sim);
    open(&mut app);
    let list = the_one::<DayList>(&mut app);
    let parts = app.world().get::<Children>(list).unwrap().to_vec();
    let [.., last_row, beginning] = parts[..] else {
        panic!("rows and the line under them");
    };
    assert!(app.world().get::<ListedDay>(last_row).is_some());
    let gap = rect_on_screen(&app, beginning).min.y - rect_on_screen(&app, last_row).max.y;
    assert!((4. ..=ACTION_GAP_PX).contains(&gap), "{gap} px");
}

#[test]
fn five_lines_of_the_list_show_at_the_smallest_size() {
    let scratch = Scratch::new("month-five-lines");
    let (mut app, screen) = table(&scratch);
    stand(&mut app, a_played_month());
    open(&mut app);
    resize_view(&mut app, screen, LOW_SCREEN, 1.);
    settle(&mut app);
    let list = the_one::<DayList>(&mut app);
    let clear = rect_on_screen(&app, list).height() - FADE_PX;
    assert!(clear >= 5. * LOW_VIEW_ROW_PX, "{clear} px over the fade");
}

#[test]
fn a_day_that_is_chosen_again_is_gone_to_again() {
    let scratch = Scratch::new("month-again");
    let (mut app, screen) = table(&scratch);
    stand(&mut app, a_played_month());
    resize_view(&mut app, screen, LOW_SCREEN, 1.);
    open(&mut app);
    let day_1 = middle_of_day(&mut app, 1);
    click(&mut app, screen, day_1);
    assert!(is_whole_in_the_list(&mut app, 1));

    scroll_to_the_top(&mut app);
    assert!(!is_whole_in_the_list(&mut app, 1));
    click(&mut app, screen, day_1);
    assert!(is_whole_in_the_list(&mut app, 1), "a second click");

    scroll_to_the_top(&mut app);
    tap(&mut app, KeyCode::ArrowLeft);
    settle(&mut app);
    assert!(is_whole_in_the_list(&mut app, 1), "Left on the first day");
}

fn scroll_to_the_top(app: &mut App) {
    let list = the_one::<DayList>(app);
    app.world_mut()
        .get_mut::<ScrollPosition>(list)
        .expect("the list scrolls")
        .y = 0.;
    settle(app);
}

#[test]
fn an_arrow_goes_one_day_and_from_the_close_to_the_last() {
    let last = 45;
    for (from, by, wanted) in [
        (9, -1, 8),
        (9, 1, 10),
        (1, -1, 1),
        (45, 1, 45),
        (46, -1, 45),
        (46, 1, 45),
    ] {
        assert_eq!(day_beside(from, by, last), wanted, "{from} by {by}");
    }
}
