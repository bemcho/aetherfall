//! Windows over one another in the live game as it is launched, with their real keys and drags.

use af_home::{
    sim::HomeSim,
    time::{Day, dusk_of},
};
use bevy::{
    prelude::*,
    ui::{ComputedStackIndex, InteractionDisabled},
};

use crate::{
    home::{
        cards::{BenchPanelCard, OpenBenchPanel, card_homes::staged_at},
        driver::{HomeGame, HomeSpeed},
        month_window::{MONTH_WINDOW, MonthView, OpenTheMonth},
        table_fixture::{settle, stand, table},
        text::Pick,
        tree_wall::{TREE_WALL_WINDOW, TreeWallOpen},
        trial_card::{ConfirmTrial, ShowTheTrial, TrialCard, trial_homes::trial_sim},
        ui_toggle::{
            OpenInFull,
            fixtures::{hide, press_the_chip_of},
        },
    },
    tests::{Scratch, tap},
    widgets::{
        Draggable,
        ui_fixtures::{SCREEN, drag, header_of, rect_on_screen, window_named},
    },
};

const MONTH: &str = MONTH_WINDOW.0;
const BENCH_CARD: &str = "bench_panel";

/// The night of day 12, when a Bench is idle and may be given work on the Bench card.
fn with_an_idle_bench() -> HomeSim {
    staged_at(dusk_of(12) + 1)
}

fn paused_in(app: &mut App, sim: HomeSim) {
    app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::Paused;
    stand(app, sim);
}

fn at_an_open_bench_card(scratch: &Scratch) -> (App, Entity) {
    let (mut app, screen) = table(scratch);
    paused_in(&mut app, with_an_idle_bench());
    open_the_bench_card(&mut app);
    (app, screen)
}

/// With a pick for both Benches, so that Enter can give the order.
fn open_the_bench_card(app: &mut App) {
    app.world_mut().trigger(OpenBenchPanel);
    settle(app);
    let world = app.world_mut();
    let mut cards = world.query::<&mut BenchPanelCard>();
    for pick in &mut cards.single_mut(world).expect("the card").picks {
        pick.get_or_insert(Pick::Idle);
    }
    settle(app);
}

/// As a click on its board does.
fn open_the_tree_wall(app: &mut App) {
    app.world_mut().resource_mut::<TreeWallOpen>().0 = true;
    app.world_mut().trigger(OpenInFull(TREE_WALL_WINDOW));
    settle(app);
}

fn press(app: &mut App, key: KeyCode) {
    tap(app, key);
    settle(app);
}

fn is_open(app: &mut App, name: &str) -> bool {
    let world = app.world_mut();
    let mut windows = world.query::<&Draggable>();
    windows.iter(world).any(|window| window.0 == name)
}

fn is_drawn_over(app: &App, upper: Entity, lower: Entity) -> bool {
    let drawn_at = |window| app.world().get::<ComputedStackIndex>(window).unwrap().0;
    drawn_at(upper) > drawn_at(lower)
}

fn stands_before(app: &mut App, upper: &str, lower: &str) -> bool {
    let [upper, lower] = [upper, lower].map(|name| window_named(app, name));
    is_drawn_over(app, upper, lower)
}

fn told_day(app: &App) -> Option<Day> {
    app.world().resource::<MonthView>().told_day()
}

fn the_trial_card(app: &mut App) -> Entity {
    let world = app.world_mut();
    let mut cards = world.query_filtered::<Entity, With<TrialCard>>();
    cards.single(world).expect("the Trial card")
}

/// Confirm waits for a pick.
fn a_manner_is_picked(app: &mut App) -> bool {
    let world = app.world_mut();
    let mut waiting =
        world.query_filtered::<(), (With<ConfirmTrial>, Without<InteractionDisabled>)>();
    waiting.iter(world).next().is_some()
}

/// Whether Enter gave the order of the Bench card, which then closes.
fn enter_assigns_the_benches(app: &mut App) -> bool {
    press(app, KeyCode::Enter);
    !is_open(app, BENCH_CARD)
}

#[test]
fn enter_gives_the_order_of_the_bench_card_in_front() {
    let scratch = Scratch::new("order-enter");
    let (mut app, _) = at_an_open_bench_card(&scratch);
    assert!(enter_assigns_the_benches(&mut app));
}

#[test]
fn m_opens_the_month_before_an_open_bench_card_and_escape_closes_it_first() {
    let scratch = Scratch::new("order-month-bench");
    let (mut app, _) = at_an_open_bench_card(&scratch);

    press(&mut app, KeyCode::KeyM);
    assert!(stands_before(&mut app, MONTH, BENCH_CARD));

    press(&mut app, KeyCode::Escape);
    assert!(!is_open(&mut app, MONTH) && is_open(&mut app, BENCH_CARD));
}

#[test]
fn m_opens_the_month_before_a_card_that_is_no_window_to_drag() {
    let scratch = Scratch::new("order-month-trial");
    let (mut app, _) = table(&scratch);
    paused_in(&mut app, trial_sim());

    press(&mut app, KeyCode::KeyM);

    let month = window_named(&mut app, MONTH);
    let card = the_trial_card(&mut app);
    assert!(is_drawn_over(&app, month, card));
}

/// Nobody can drag the card out from under the window, so asking for it has to bring it forward.
#[test]
fn asking_for_the_trial_card_under_the_month_brings_it_to_the_front() {
    let scratch = Scratch::new("order-trial-again");
    let (mut app, _) = table(&scratch);
    paused_in(&mut app, trial_sim());
    press(&mut app, KeyCode::KeyM);

    app.world_mut().trigger(ShowTheTrial);
    settle(&mut app);

    let month = window_named(&mut app, MONTH);
    let card = the_trial_card(&mut app);
    assert!(is_drawn_over(&app, card, month));
}

#[test]
fn the_arrows_choose_a_day_and_no_manner_on_the_trial_card_under_the_month() {
    let scratch = Scratch::new("order-arrows");
    let (mut app, _) = table(&scratch);
    paused_in(&mut app, trial_sim());
    press(&mut app, KeyCode::KeyM);
    let day_before = told_day(&app);

    press(&mut app, KeyCode::ArrowRight);
    assert_ne!(told_day(&app), day_before);
    assert!(!a_manner_is_picked(&mut app));

    press(&mut app, KeyCode::KeyM);
    press(&mut app, KeyCode::ArrowRight);
    assert!(a_manner_is_picked(&mut app));
}

#[test]
fn a_card_that_opens_later_stands_before_the_month() {
    let scratch = Scratch::new("order-card-later");
    let (mut app, _) = at_an_open_bench_card(&scratch);
    press(&mut app, KeyCode::KeyM);
    let card = window_named(&mut app, BENCH_CARD);
    app.world_mut().entity_mut(card).despawn();

    open_the_bench_card(&mut app);

    assert!(stands_before(&mut app, BENCH_CARD, MONTH));
    assert!(enter_assigns_the_benches(&mut app));
}

#[test]
fn a_window_that_comes_back_from_the_tray_stands_in_front_and_escape_closes_it_first() {
    let scratch = Scratch::new("order-tray");
    let (mut app, _) = table(&scratch);
    paused_in(&mut app, with_an_idle_bench());
    app.world_mut().trigger(OpenTheMonth);
    settle(&mut app);
    hide(&mut app, MONTH);
    open_the_bench_card(&mut app);

    press_the_chip_of(&mut app, MONTH);
    settle(&mut app);
    assert!(stands_before(&mut app, MONTH, BENCH_CARD));

    press(&mut app, KeyCode::Escape);
    assert!(!is_open(&mut app, MONTH) && is_open(&mut app, BENCH_CARD));
}

#[test]
fn enter_gives_no_order_on_a_card_under_the_month_and_works_once_it_is_closed() {
    let scratch = Scratch::new("order-enter-month");
    let (mut app, _) = at_an_open_bench_card(&scratch);
    press(&mut app, KeyCode::KeyM);

    assert!(!enter_assigns_the_benches(&mut app));

    press(&mut app, KeyCode::KeyM);
    assert!(enter_assigns_the_benches(&mut app));
}

#[test]
fn enter_gives_no_order_on_a_card_under_the_tree_wall_and_works_once_it_is_closed() {
    let scratch = Scratch::new("order-enter-tree-wall");
    let (mut app, _) = at_an_open_bench_card(&scratch);
    open_the_tree_wall(&mut app);
    assert!(stands_before(&mut app, TREE_WALL_WINDOW.0, BENCH_CARD));

    assert!(!enter_assigns_the_benches(&mut app));

    app.world_mut().resource_mut::<TreeWallOpen>().0 = false;
    settle(&mut app);
    assert!(enter_assigns_the_benches(&mut app));
}

#[test]
fn the_arrows_choose_no_day_in_the_month_under_the_tree_wall() {
    let scratch = Scratch::new("order-arrows-tree-wall");
    let (mut app, _) = table(&scratch);
    paused_in(&mut app, with_an_idle_bench());
    press(&mut app, KeyCode::KeyM);
    open_the_tree_wall(&mut app);
    let day_before = told_day(&app);

    press(&mut app, KeyCode::ArrowRight);
    assert_eq!(told_day(&app), day_before);

    press(&mut app, KeyCode::Escape);
    press(&mut app, KeyCode::ArrowRight);
    assert_ne!(told_day(&app), day_before);
}

#[test]
fn escape_closes_the_tree_wall_before_the_card_under_it() {
    let scratch = Scratch::new("order-escape-tree-wall");
    let (mut app, _) = at_an_open_bench_card(&scratch);
    open_the_tree_wall(&mut app);

    press(&mut app, KeyCode::Escape);
    assert!(!is_open(&mut app, TREE_WALL_WINDOW.0) && is_open(&mut app, BENCH_CARD));
    assert!(!app.world().resource::<TreeWallOpen>().0);

    press(&mut app, KeyCode::Escape);
    assert!(!is_open(&mut app, BENCH_CARD));
}

/// The board cannot be closed, so it must not take Enter for good.
#[test]
fn a_panel_dragged_over_a_card_takes_enter_until_it_is_dragged_off() {
    let scratch = Scratch::new("order-enter-board");
    let (mut app, screen) = at_an_open_bench_card(&scratch);
    let board = window_named(&mut app, "board");
    let header = header_of(&mut app, board);
    let start = rect_on_screen(&app, header).center();
    let onto_the_card = SCREEN.as_vec2() / 2. - start;

    drag(&mut app, screen, start, onto_the_card);
    settle(&mut app);
    assert!(!enter_assigns_the_benches(&mut app));

    let on_the_card = rect_on_screen(&app, header).center();
    drag(&mut app, screen, on_the_card, start - on_the_card);
    settle(&mut app);
    assert!(enter_assigns_the_benches(&mut app));
}

/// What the player asks for again stands in front again, though the window over it stays open.
#[test]
fn asking_for_the_bench_card_again_gives_it_enter_back() {
    let scratch = Scratch::new("order-enter-again");
    let (mut app, _) = at_an_open_bench_card(&scratch);
    press(&mut app, KeyCode::KeyM);

    open_the_bench_card(&mut app);

    assert!(stands_before(&mut app, BENCH_CARD, MONTH));
    assert!(enter_assigns_the_benches(&mut app));
    assert!(is_open(&mut app, MONTH));
}
