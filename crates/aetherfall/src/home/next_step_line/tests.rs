//! The hint line in the live game as it is launched: when it asks, what it shows and where it goes.

mod every_hint;

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use af_cards::use_row::Area;
use af_home::{
    command::{HomeAction, Prompt},
    ids::{BenchId, PlotId, ProjectId},
    jobs::JobChoice,
    next_step::{OpenOrder, PurseAim, Work, WorkEnd, WorkReason, WorkStart},
    testkit::{home, play_a_month, with_purse},
    time::{dawn_of, dusk_of},
};
use af_sim::fixed::aether;
use bevy::input_focus::InputFocus;
use gt_settings::SetGameValue;

use super::{place::StepPlace, setting::NEXT_STEP_SETTING, *};
use crate::home::{
    cards::{
        BenchPanelCard, NewMonthButton, TenderCard,
        card_homes::{close_sim, free_use_sim, staged_at},
    },
    covenant_scene::say_homes::staged_save,
    driver::HomeSpeed,
    month_window::{DayCell, MONTH_WINDOW, MonthInView, OpenTheMonth},
    table_fixture::{after_a_close_weighing, settle, stand, table, with_the_nets_begun},
    tree_wall::{NewsSlot, TreeWallOpen},
    trial_card::{TrialCard, trial_homes::trial_sim},
};
use crate::{
    tests::{Scratch, tap},
    widgets::{
        Draggable,
        ui_fixtures::{EDGE_TOLERANCE_PX, SCREEN, press_at, rect_on_screen, release, resize_view},
    },
};

const LOW_SCREEN: UVec2 = UVec2::new(720, 400);

/// Counts every question to the rules from now on.
fn count_the_questions(app: &mut App) -> Arc<AtomicUsize> {
    let asked = Arc::new(AtomicUsize::new(0));
    let counter = asked.clone();
    app.insert_resource(Adviser(Box::new(move |sim| {
        counter.fetch_add(1, Ordering::Relaxed);
        next_step(sim)
    })));
    asked
}

fn since_last_asked(asked: &AtomicUsize) -> usize {
    asked.swap(0, Ordering::Relaxed)
}

/// Makes the rules answer `step` whatever the Month is.
fn always_answer(app: &mut App, step: NextStep) {
    app.insert_resource(Adviser(Box::new(move |_| step.clone())));
    app.world_mut().insert_resource(Hint::default());
    settle(app);
}

fn line(app: &mut App) -> Option<(Entity, HintWords)> {
    let world = app.world_mut();
    let mut lines = world.query::<(Entity, &NextStepLine)>();
    lines
        .iter(world)
        .next()
        .map(|(entity, line)| (entity, line.0.clone()))
}

fn switch(app: &mut App, value: &str) {
    app.world_mut().write_message(SetGameValue {
        key: NEXT_STEP_SETTING.to_owned(),
        value: value.to_owned(),
    });
    settle(app);
}

fn game(app: &App) -> &HomeGame {
    app.world().resource::<HomeGame>()
}

fn set_speed(app: &mut App, speed: HomeSpeed) {
    app.world_mut().resource_mut::<HomeGame>().speed = speed;
}

fn count<M: Component>(app: &mut App) -> usize {
    let world = app.world_mut();
    world.query_filtered::<(), With<M>>().iter(world).count()
}

fn storm_salt() -> Work {
    Work {
        bench: BenchId(0),
        job: JobChoice::Research {
            discovery: "PLA-2d".into(),
        },
        start: WorkStart::Begin,
        price: aether(200),
        end: WorkEnd::OnDay(12),
        purse_aim: PurseAim::Kept,
    }
}

fn put_to_work(work: Work) -> NextStep {
    NextStep::PutToWork {
        work,
        reason: WorkReason::NewFinding,
    }
}

#[test]
fn it_says_what_the_rules_answer() {
    let scratch = Scratch::new("hint-words");
    let (mut app, _) = table(&scratch);
    let t = HomeText::builtin().unwrap();
    for sim in [
        staged_save("board_day8"),
        staged_at(dawn_of(11) + 1),
        free_use_sim(),
    ] {
        let wanted = hint_words(&next_step(&sim), &sim, &t);
        stand(&mut app, sim);
        assert_eq!(line(&mut app).unwrap().1, wanted);
    }
}

#[test]
fn it_asks_only_after_a_step_and_once_for_many() {
    let scratch = Scratch::new("hint-asks-steps");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_save("board_day8"));
    set_speed(&mut app, HomeSpeed::Paused);
    settle(&mut app);
    let asked = count_the_questions(&mut app);

    settle(&mut app);
    assert_eq!(since_last_asked(&asked), 0, "nothing happened");

    set_speed(&mut app, HomeSpeed::Three);
    let mut frames_with_a_step = 0;
    for _ in 0..60 {
        let before = game(&app).sim.tick();
        app.update();
        frames_with_a_step += usize::from(game(&app).sim.tick() != before);
    }
    assert!(frames_with_a_step > 3);
    assert_eq!(since_last_asked(&asked), frames_with_a_step);
}

#[test]
fn a_day_that_passes_in_one_frame_is_one_question() {
    let scratch = Scratch::new("hint-asks-f5");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_save("board_day8"));
    // F5 passes a day only beside an open overview.
    tap(&mut app, KeyCode::F7);
    set_speed(&mut app, HomeSpeed::One);
    app.update();
    let asked = count_the_questions(&mut app);
    let before = game(&app).sim.tick();

    crate::tests::key(&mut app, KeyCode::F5, bevy::input::ButtonState::Pressed);
    app.update();

    let steps = game(&app).sim.tick() - before;
    assert!(steps > 100, "F5 took {steps} steps");
    assert_eq!(since_last_asked(&asked), 1);
}

#[test]
fn an_order_at_a_held_clock_is_a_question_too() {
    let scratch = Scratch::new("hint-asks-order");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_save("board_day8"));
    set_speed(&mut app, HomeSpeed::Paused);
    settle(&mut app);
    let asked = count_the_questions(&mut app);
    let (tick, commands) = (game(&app).sim.tick(), game(&app).log.commands.len());
    let busy = game(&app)
        .sim
        .ledger()
        .benches
        .iter()
        .find(|bench| bench.project.is_some())
        .expect("a Bench at work")
        .id;

    let stop = HomeAction::Stop { bench: busy };
    app.world_mut().resource_mut::<HomeGame>().outbox.push(stop);
    settle(&mut app);

    assert_eq!(game(&app).sim.tick(), tick, "the clock stood");
    assert_eq!(game(&app).log.commands.len(), commands + 1);
    assert_eq!(since_last_asked(&asked), 1);
}

#[test]
fn off_it_is_gone_and_asks_nothing_and_on_it_is_back() {
    let scratch = Scratch::new("hint-off");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_save("board_day8"));
    let asked = count_the_questions(&mut app);
    assert!(line(&mut app).is_some(), "it is on by default");

    switch(&mut app, "off");
    assert_eq!(line(&mut app), None);
    since_last_asked(&asked);
    set_speed(&mut app, HomeSpeed::Three);
    for _ in 0..30 {
        app.update();
    }
    assert_eq!(since_last_asked(&asked), 0);

    set_speed(&mut app, HomeSpeed::Paused);
    switch(&mut app, "on");
    assert!(line(&mut app).is_some());
    assert_eq!(since_last_asked(&asked), 1);
}

#[test]
fn out_of_sight_it_asks_nothing() {
    let scratch = Scratch::new("hint-hidden");
    let (mut app, _) = table(&scratch);
    stand(&mut app, staged_save("board_day8"));
    let asked = count_the_questions(&mut app);
    tap(&mut app, KeyCode::F1);
    since_last_asked(&asked);
    set_speed(&mut app, HomeSpeed::Three);
    for _ in 0..30 {
        app.update();
    }
    assert_eq!(since_last_asked(&asked), 0);

    set_speed(&mut app, HomeSpeed::Paused);
    tap(&mut app, KeyCode::F1);
    assert_eq!(since_last_asked(&asked), 1, "it is up to date again");
}

#[test]
fn a_new_month_has_a_hint_of_its_own() {
    let scratch = Scratch::new("hint-new-month");
    let (mut app, _) = table(&scratch);
    let mut closed = home();
    play_a_month(&mut closed, "PLA-2c", Area::People);
    stand(&mut app, closed);
    assert_eq!(line(&mut app).unwrap().1.what, "Begin the next Month.");

    let world = app.world_mut();
    let button = world
        .query_filtered::<Entity, With<NewMonthButton>>()
        .single(world)
        .expect("the summary has its button");
    world.trigger(Activate { entity: button });
    settle(&mut app);
    assert_eq!(game(&app).sim.tick(), 0);

    let mut frames = 0;
    while game(&app).sim.tick() == 0 {
        assert_eq!(line(&mut app), None, "before the Month began");
        app.update();
        frames += 1;
        assert!(frames < 100, "the new Month stands still");
    }
    settle(&mut app);
    assert_eq!(line(&mut app).unwrap().1.what, "Begin the Month.");
}

/// Clicks the line. The click may open something, and changes nothing in the Month.
fn follow(app: &mut App, screen: Entity) {
    let before = game(app).sim.state_hash();
    let (entity, _) = line(app).expect("a line to click");
    let middle = rect_on_screen(app, entity).center();
    press_at(app, screen, middle);
    release(app, screen);
    assert!(game(app).outbox.is_empty(), "it gives no order");
    settle(app);
    assert_eq!(game(app).sim.state_hash(), before, "it does nothing itself");
}

fn paused_in(app: &mut App, sim: HomeSim) {
    set_speed(app, HomeSpeed::Paused);
    stand(app, sim);
}

#[test]
fn a_click_opens_the_tree_wall_while_the_nets_are_fixed_and_the_bench_panel_after() {
    let scratch = Scratch::new("hint-to-work");
    let (mut app, screen) = table(&scratch);
    paused_in(&mut app, staged_save("board_day8"));
    let fixed_to = game(&app).sim.data().jobs.mending_nets.fixed_to_day;

    for sim in [staged_at(2), staged_at(dusk_of(12) + 1)] {
        let is_fixed = sim.day() <= fixed_to;
        app.world_mut().resource_mut::<TreeWallOpen>().0 = false;
        paused_in(&mut app, sim);
        always_answer(&mut app, put_to_work(storm_salt()));
        follow(&mut app, screen);
        assert_eq!(app.world().resource::<TreeWallOpen>().0, is_fixed);
        assert_eq!(count::<BenchPanelCard>(&mut app), usize::from(!is_fixed));
    }
}

#[test]
fn a_click_opens_the_tender_card() {
    let scratch = Scratch::new("hint-to-tender");
    let (mut app, screen) = table(&scratch);
    paused_in(&mut app, staged_at(dusk_of(10) + 1));
    assert_eq!(line(&mut app).unwrap().1.what, "Look at the Tender card.");
    assert_eq!(count::<TenderCard>(&mut app), 0);

    follow(&mut app, screen);

    assert_eq!(count::<TenderCard>(&mut app), 1);
}

#[test]
fn the_key_goes_where_the_click_goes() {
    let scratch = Scratch::new("hint-key");
    let (mut app, _) = table(&scratch);
    paused_in(&mut app, staged_at(dusk_of(10) + 1));

    tap(&mut app, KeyCode::KeyN);
    settle(&mut app);

    assert_eq!(count::<TenderCard>(&mut app), 1);
    assert!(game(&app).outbox.is_empty());
}

#[test]
fn with_nothing_to_do_it_opens_the_month() {
    let scratch = Scratch::new("hint-to-month");
    let (mut app, screen) = table(&scratch);
    paused_in(&mut app, staged_save("board_day8"));
    let run = NextStep::LetTimeRun {
        until: Some(10),
        open: None,
    };
    always_answer(&mut app, run);
    follow(&mut app, screen);
    let is_in_view = app
        .world_mut()
        .run_system_cached(|month: MonthInView| month.is_in_view())
        .unwrap();
    assert!(is_in_view);
}

#[test]
fn the_way_to_a_plot_takes_the_month_off_it() {
    let scratch = Scratch::new("hint-to-plot");
    let (mut app, _) = table(&scratch);
    paused_in(&mut app, staged_save("board_day8"));
    app.world_mut().trigger(OpenTheMonth);
    settle(&mut app);
    assert!(is_open(&mut app, MONTH_WINDOW));
    let place_a_shelf = NextStep::LetTimeRun {
        until: None,
        open: Some(OpenOrder::PlaceShelf {
            plot: PlotId(1),
            price: aether(90),
            purse_aim: PurseAim::Kept,
        }),
    };
    always_answer(&mut app, place_a_shelf);

    tap(&mut app, KeyCode::KeyN);
    settle(&mut app);

    assert!(!is_open(&mut app, MONTH_WINDOW));
}

#[test]
fn each_step_has_the_place_where_it_can_be_done() {
    let sim = staged_save("board_day8");
    let look_at = |card| NextStep::LookAt {
        card,
        settled_on: 9,
    };
    let open = |order| NextStep::LetTimeRun {
        until: None,
        open: Some(order),
    };
    let trial = Prompt::Trial {
        discovery: "PLA-2c".into(),
    };
    let shelf = OpenOrder::PlaceShelf {
        plot: PlotId(1),
        price: aether(90),
        purse_aim: PurseAim::Kept,
    };
    let board = OpenOrder::BuildUse {
        use_id: "PLA-2c.People".into(),
        price: 0,
        purse_aim: PurseAim::Kept,
        harms: vec![],
    };
    let research_bench = BenchId(sim.data().jobs.research.bench);
    let nobodys_leads = Prompt::Leads {
        project: ProjectId(999),
    };
    for (step, place) in [
        (NextStep::BeginNextMonth, StepPlace::CardsThatHoldTheClock),
        (
            NextStep::Answer(Prompt::Say),
            StepPlace::CardsThatHoldTheClock,
        ),
        (look_at(Prompt::Tender), StepPlace::TenderCard),
        (look_at(trial), StepPlace::TrialCard),
        (look_at(nobodys_leads), StepPlace::Hall(research_bench)),
        (open(shelf), StepPlace::Plot(PlotId(1))),
        (open(board.clone()), StepPlace::Lamp),
    ] {
        assert_eq!(place_of(&step, &sim), place, "{step:?}");
    }
    let at_the_close = close_sim();
    assert_eq!(
        place_of(&open(board), &at_the_close),
        StepPlace::CardsThatHoldTheClock,
        "the closing card carries the uses"
    );
}

#[test]
fn a_trial_that_was_put_aside_comes_back() {
    let scratch = Scratch::new("hint-to-trial");
    let (mut app, screen) = table(&scratch);
    paused_in(&mut app, trial_sim());
    let cards = count::<TrialCard>;
    assert_eq!(cards(&mut app), 1);
    tap(&mut app, KeyCode::Escape);
    settle(&mut app);
    assert_eq!(cards(&mut app), 0);

    follow(&mut app, screen);

    assert_eq!(cards(&mut app), 1);
}

#[test]
fn the_news_row_stands_under_it_and_moves_up_when_it_is_off() {
    let scratch = Scratch::new("hint-news");
    let (mut app, _) = table(&scratch);
    paused_in(&mut app, staged_save("board_day8"));
    let news = |app: &mut App| {
        let world = app.world_mut();
        let slot = world
            .query_filtered::<Entity, With<NewsSlot>>()
            .single(world)
            .unwrap();
        rect_on_screen(app, slot)
    };
    let (entity, _) = line(&mut app).unwrap();
    let hint = rect_on_screen(&app, entity);
    assert!(news(&mut app).min.y >= hint.max.y);

    switch(&mut app, "off");
    assert_eq!(news(&mut app).min.y, BELOW_TOP_ROW_PX);
}

fn window_rect(app: &mut App, name: Draggable) -> Rect {
    let world = app.world_mut();
    let mut windows = world.query::<(Entity, &Draggable)>();
    let (window, _) = windows
        .iter(world)
        .find(|&(_, &window)| window == name)
        .expect("the window stands");
    rect_on_screen(app, window)
}

fn clock_rect(app: &mut App) -> Rect {
    let world = app.world_mut();
    let clock = world
        .query_filtered::<Entity, With<ClockPanel>>()
        .single(world)
        .unwrap();
    rect_on_screen(app, clock)
}

const EDGE_PANELS: [Draggable; 3] = [Draggable("aether"), Draggable("board"), Draggable("docket")];

#[test]
fn in_a_compact_view_it_stands_right_under_the_clock_and_covers_no_panel() {
    let scratch = Scratch::new("hint-compact");
    let (mut app, screen) = table(&scratch);
    paused_in(&mut app, staged_save("board_day8"));
    resize_view(&mut app, screen, LOW_SCREEN, 1.);
    settle(&mut app);

    let (entity, _) = line(&mut app).unwrap();
    let hint = rect_on_screen(&app, entity);
    let clock = clock_rect(&mut app);
    assert!(
        (0. ..=3.).contains(&(hint.min.y - clock.max.y)),
        "{hint:?} {clock:?}"
    );
    let with_it = EDGE_PANELS.map(|name| window_rect(&mut app, name));
    for (name, panel) in EDGE_PANELS.iter().zip(&with_it) {
        assert!(
            hint.intersect(*panel).is_empty(),
            "{name:?} {panel:?} {hint:?}"
        );
    }

    switch(&mut app, "off");
    for (name, lower) in EDGE_PANELS.into_iter().zip(with_it) {
        let without_it = window_rect(&mut app, name);
        assert_eq!(lower.min.y - without_it.min.y, hint.height() + GAP_PX);
    }
}

#[test]
fn in_a_wide_view_the_panels_at_the_edges_keep_their_places() {
    let scratch = Scratch::new("hint-wide");
    let (mut app, _) = table(&scratch);
    paused_in(&mut app, staged_save("board_day8"));
    let with_it = EDGE_PANELS.map(|name| window_rect(&mut app, name));

    switch(&mut app, "off");

    assert_eq!(EDGE_PANELS.map(|name| window_rect(&mut app, name)), with_it);
}

/// The longest work with its warning, in one line of the smallest window.
#[test]
fn the_longest_work_fits_one_line_at_the_smallest_size_and_nothing_is_cut() {
    let scratch = Scratch::new("hint-sizes");
    let (mut app, screen) = table(&scratch);
    paused_in(&mut app, staged_save("board_day8"));
    let costly = Work {
        purse_aim: PurseAim::OutOfReach { lacks: aether(200) },
        ..storm_salt()
    };
    for (size, scale) in [
        (LOW_SCREEN, 1.),
        (SCREEN, 1.),
        (UVec2::new(1440, 800), 2.),
        (UVec2::new(2560, 1440), 2.),
    ] {
        resize_view(&mut app, screen, size, scale);
        for step in [put_to_work(storm_salt()), put_to_work(costly.clone())] {
            always_answer(&mut app, step);
            let (entity, words) = line(&mut app).unwrap();
            let rect = rect_on_screen(&app, entity);
            let view = Rect::from_corners(Vec2::ZERO, size.as_vec2() / scale);
            assert!(
                view.contains(rect.min) && view.contains(rect.max),
                "{rect:?}"
            );
            assert!(
                rect.height() < 34.,
                "one line at {size}: {words:?} {rect:?}"
            );
            let children = app.world().get::<Children>(entity).unwrap().to_vec();
            for text in children {
                let part = rect_on_screen(&app, text);
                let inside = rect.inflate(EDGE_TOLERANCE_PX);
                assert!(inside.contains(part.min) && inside.contains(part.max));
            }
        }
    }
}

#[test]
fn a_stored_value_names_its_choice_and_an_unknown_one_is_an_error() {
    for (stored, wanted) in [
        (None, NextStepSwitch::On),
        (Some("on"), NextStepSwitch::On),
        (Some("off"), NextStepSwitch::Off),
    ] {
        assert_eq!(NextStepSwitch::from_stored(stored), Ok(wanted));
    }
    let unknown = NextStepSwitch::from_stored(Some("maybe")).unwrap_err();
    assert_eq!(
        unknown.to_string(),
        "the Next step value \"maybe\" is not on or off"
    );
}

/// Opens The Month over `sim` beside a hint of one line, and then shows the real hint.
fn assert_a_hint_of_two_lines_leaves_the_open_month(name: &str, sim: HomeSim, size: UVec2) {
    let scratch = Scratch::new(name);
    let (mut app, screen) = table(&scratch);
    resize_view(&mut app, screen, size, 1.);
    let real_hint = next_step(&sim);
    paused_in(&mut app, sim);
    let let_time_run = NextStep::LetTimeRun {
        until: None,
        open: None,
    };
    always_answer(&mut app, let_time_run);
    app.world_mut().trigger(OpenTheMonth);
    settle(&mut app);
    assert!(!stands_in_two_lines(&mut app));
    let one_line = hint_rect(&mut app);
    let month = (window_rect(&mut app, MONTH_WINDOW), day_cells(&mut app));

    always_answer(&mut app, real_hint);

    let (words, two_lines) = (line(&mut app).unwrap().1, hint_rect(&mut app));
    println!(
        "{one_line:?}\n{two_lines:?} {words:?}\nThe Month at {:?}",
        month.0
    );
    assert!(stands_in_two_lines(&mut app), "{words:?}");
    let month_now = (window_rect(&mut app, MONTH_WINDOW), day_cells(&mut app));
    assert_eq!(month_now, month);
    assert!(two_lines.max.y <= month.0.min.y, "{two_lines:?} {month:?}");
}

#[test]
fn a_hint_of_two_lines_leaves_the_open_month_as_it_is() {
    let sim = with_the_nets_begun(after_a_close_weighing(21), 0);
    assert_a_hint_of_two_lines_leaves_the_open_month("hint-two-lines", sim, SCREEN);
}

#[test]
fn a_hint_of_work_that_ends_too_late_leaves_the_open_month_as_it_is() {
    for (name, size) in [("hint-late", SCREEN), ("hint-late-low", LOW_SCREEN)] {
        let sim = with_purse(&after_a_close_weighing(45), 0);
        assert_a_hint_of_two_lines_leaves_the_open_month(name, sim, size);
    }
}

fn hint_rect(app: &mut App) -> Rect {
    let (entity, _) = line(app).expect("a hint");
    rect_on_screen(app, entity)
}

/// Whether the last words stand under the first.
fn stands_in_two_lines(app: &mut App) -> bool {
    let (entity, _) = line(app).expect("a hint");
    let words = app.world().get::<Children>(entity).unwrap();
    let [first, .., last] = words[..] else {
        panic!("a label, a thing to do and a reason");
    };
    rect_on_screen(app, last).min.y > rect_on_screen(app, first).center().y
}

/// They are others once the picture is drawn again.
fn day_cells(app: &mut App) -> Vec<Entity> {
    let world = app.world_mut();
    let mut cells: Vec<Entity> = world
        .query_filtered::<Entity, With<DayCell>>()
        .iter(world)
        .collect();
    cells.sort_unstable();
    cells
}

fn is_open(app: &mut App, name: Draggable) -> bool {
    let world = app.world_mut();
    let mut windows = world.query::<&Draggable>();
    windows.iter(world).any(|&window| window == name)
}

#[test]
fn while_another_field_has_the_keys_m_and_n_are_letters() {
    let scratch = Scratch::new("hint-typing");
    let (mut app, _) = table(&scratch);
    paused_in(&mut app, staged_at(dusk_of(10) + 1));
    let field = app.world_mut().spawn(Node::default()).id();
    app.insert_resource(InputFocus::from_entity(field));

    for letter in [KeyCode::KeyM, KeyCode::KeyN] {
        tap(&mut app, letter);
    }
    settle(&mut app);

    assert!(!is_open(&mut app, MONTH_WINDOW));
    assert_eq!(count::<TenderCard>(&mut app), 0);
}

#[test]
fn over_a_card_m_opens_the_month_and_n_answers_nothing() {
    let scratch = Scratch::new("hint-over-a-card");
    let (mut app, _) = table(&scratch);
    paused_in(&mut app, trial_sim());
    let before = game(&app).sim.state_hash();

    for action_key in [KeyCode::KeyM, KeyCode::KeyN] {
        tap(&mut app, action_key);
        settle(&mut app);
    }

    assert!(is_open(&mut app, MONTH_WINDOW));
    assert_eq!(count::<TrialCard>(&mut app), 1);
    assert_eq!(game(&app).sim.state_hash(), before);
}
