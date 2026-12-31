use std::time::Duration;

use af_cards::{testkit::test_pack, use_row::Area};
use af_home::{
    ledger::TrialManner,
    testkit::{
        act_accepted, dismiss_start_card, from_state, home, month_after, research_on_day_one,
        run_quietly_to_tick, run_to_close, state_of, weigh_the_finding,
    },
    time::{dawn_of, dusk_of},
};
use bevy::{
    input::ButtonState, time::TimeUpdateStrategy, ui::UiGlobalTransform, window::PrimaryWindow,
};

use super::*;
use crate::{
    home::{
        cards::{AssignButton, BenchPanelCard, TenderCard, card_homes::staged_at},
        covenant_scene::say_homes::staged_save,
        library::{
            LeadsCard, LibraryPanel,
            question_homes::{after_the_proof, at_the_trial, day16},
        },
        live_home_app, live_home_playtest_app,
        trial_card::{TrialCard, trial_homes::trial_sim},
    },
    tests::{Scratch, key, tap},
    widgets::ui_fixtures::{
        WINDOW_VIEWS, add_ui_layout, load_theme_fonts, open_the_screen, resize_view,
    },
};

fn shown_for(sim: &HomeSim) -> ScienceBench {
    ScienceBench::of(sim, &HomeText::builtin().unwrap(), "")
}

fn button_of(hall: &Hall) -> Option<(&BenchButton, Option<HomeRefusal>)> {
    hall.step.as_ref().map(|step| (&step.button, step.refused))
}

fn finding_buttons(bench: &ScienceBench) -> Vec<&BenchButton> {
    bench
        .findings
        .iter()
        .filter_map(|finding| finding.step.as_ref())
        .map(|step| &step.button)
        .collect()
}

/// The first morning after the start card: Bench 1 is free, the nets are fixed on Bench 2.
fn first_morning() -> HomeSim {
    let mut sim = home();
    dismiss_start_card(&mut sim);
    sim
}

#[test]
fn the_window_of_a_later_month_names_its_date() {
    let mut first = first_morning();
    run_to_close(&mut first);
    act_accepted(&mut first, HomeAction::CloseMonth);
    let second = month_after(&first);
    assert_eq!(shown_for(&second).date, "Year 340, Month 2, day 16");
}

#[test]
fn a_month_that_begins_with_a_finding_says_none_was_proved_in_it_yet() {
    let mut first = home();
    research_on_day_one(&mut first, "PLA-2c");
    weigh_the_finding(&mut first, Area::People);
    run_to_close(&mut first);
    act_accepted(&mut first, HomeAction::CloseMonth);
    let second = month_after(&first);
    assert_eq!(second.setup().carried.findings.len(), 1);

    let findings = shown_for(&second).findings;
    let words: Vec<&str> = findings.iter().map(|f| f.words.as_str()).collect();
    assert_eq!(
        words,
        ["No finding this Month yet. What your Benches prove shows here."]
    );
}

#[test]
fn a_free_bench_leads_to_the_tree_wall_and_the_fixed_nets_have_no_button() {
    let bench = shown_for(&first_morning());

    let [first, nets] = &bench.halls;
    assert_eq!(button_of(first), Some((&BenchButton::OpenTreeWall, None)));
    assert_eq!(first.next, "Next: choose a topic on the tree wall.");
    assert_eq!(first.progress, None);
    assert_eq!(button_of(nets), None);
    assert_eq!(nets.work, "Mending nets 0 / 10");
    assert!(nets.next.starts_with("Done at dusk, day "), "{}", nets.next);
    assert_eq!(finding_buttons(&bench), Vec::<&BenchButton>::new());
    assert_eq!(bench.findings.len(), 1, "one line says there is none yet");
}

#[test]
fn a_topic_the_purse_cannot_pay_for_names_the_reason() {
    let sim = first_morning();
    let mut state = state_of(&sim);
    state.ledger.aether = 0;
    let poor = from_state(sim.data().clone(), sim.setup().clone(), state);

    let hall = &shown_for(&poor).halls[0];

    let refused = Some(HomeRefusal::NotEnoughAether);
    assert_eq!(button_of(hall), Some((&BenchButton::OpenTreeWall, refused)));
    assert_eq!(hall.next, "Not enough Aether");
}

#[test]
fn an_open_card_holds_the_buttons_back() {
    let mut sim = home();
    sim.step(&[]);
    assert!(sim.blocked());

    let [first, nets] = &shown_for(&sim).halls;

    let refused = Some(HomeRefusal::Blocked);
    assert_eq!(
        button_of(first),
        Some((&BenchButton::OpenTreeWall, refused))
    );
    assert_eq!(first.next, "Answer the open card first");
    assert_eq!(button_of(nets), None, "fixed nets never offer Stop");
}

#[test]
fn a_busy_bench_shows_its_progress_its_end_and_stop() {
    let hall = &shown_for(&staged_save("board_day8")).halls[0];

    assert_eq!(
        button_of(hall),
        Some((&BenchButton::Stop(BenchId(0)), None))
    );
    assert!(hall.work.starts_with("Long Count "), "{}", hall.work);
    assert!(hall.progress.as_ref().unwrap().filled > 0);
    assert!(
        hall.next.starts_with("Proved at dusk, day "),
        "{}",
        hall.next
    );
}

#[test]
fn from_day_16_a_free_bench_leads_to_the_bench_panel() {
    for pack in [None, Some(test_pack())] {
        let hall = &shown_for(&day16(pack)).halls[0];
        assert_eq!(button_of(hall), Some((&BenchButton::OpenBenchPanel, None)));
        assert_eq!(hall.next, "Next: choose a job for this Bench.");
    }
}

#[test]
fn the_trial_leads_to_its_leads_until_one_is_picked() {
    let mut sim = at_the_trial(test_pack());
    let bench = shown_for(&sim);
    assert_eq!(bench.halls[0].next, "Next: pick a lead at the Trial.");
    assert!(finding_buttons(&bench).contains(&&BenchButton::SeeLeads(BenchId(0))));

    let card = sim.ledger().question.as_ref().unwrap().leads[0].clone();
    act_accepted(&mut sim, HomeAction::PickLead { card });

    let bench = shown_for(&sim);
    assert!(!finding_buttons(&bench).contains(&&BenchButton::SeeLeads(BenchId(0))));
    assert!(bench.halls[0].next.starts_with("Done at dusk, day "));
}

#[test]
fn the_choice_at_a_trial_is_named_until_it_is_made() {
    let mut sim = trial_sim();
    let bench = shown_for(&sim);
    assert_eq!(bench.halls[0].next, "Next: open or closed Trial.");
    assert_eq!(finding_buttons(&bench), [&BenchButton::SeeTrial]);
    assert_eq!(
        bench.findings[0].words,
        "Long Count's Trial waits for your choice."
    );

    let choice = HomeAction::ChooseTrial {
        discovery: "PLA-2c".to_owned(),
        manner: TrialManner::Open,
    };
    act_accepted(&mut sim, choice);

    let bench = shown_for(&sim);
    assert_eq!(finding_buttons(&bench), Vec::<&BenchButton>::new());
    assert!(bench.halls[0].next.starts_with("Proved at dusk, day "));
}

#[test]
fn the_window_brings_a_trial_back_that_was_put_aside() {
    let scratch = Scratch::new("science-bench-trial");
    let mut app = open_at(&scratch, trial_sim());
    tap(&mut app, KeyCode::F8);
    app.update();
    tap(&mut app, KeyCode::Escape);
    app.update();
    assert_eq!(count::<TrialCard>(&mut app), 0, "Escape put it aside");
    tap(&mut app, KeyCode::F8);
    app.update();

    press(&mut app, &BenchButton::SeeTrial);

    assert_eq!(count::<TrialCard>(&mut app), 1);
}

#[test]
fn a_proved_question_leads_to_its_card_in_the_library() {
    let sim = after_the_proof(test_pack());
    let card = proved_card(sim.ledger()).unwrap().to_owned();

    assert!(finding_buttons(&shown_for(&sim)).contains(&&BenchButton::ReadFinding(card)));
}

#[test]
fn a_finding_that_waits_for_its_seal_leads_to_the_tender() {
    let bench = shown_for(&staged_at(dawn_of(11)));

    assert_eq!(finding_buttons(&bench), [&BenchButton::OpenTender]);
    assert_eq!(bench.findings[1].words, "Proved: Long Count.");
}

#[test]
fn a_replay_offers_no_orders() {
    let bench = shown_for(&staged_save("board_day8")).without_orders();

    assert!(bench.halls.iter().all(|hall| hall.step.is_none()));
}

/// Live Home at `sim` with the window open. No time passes, so an order stays in the outbox.
fn open_at(scratch: &Scratch, sim: HomeSim) -> App {
    let mut app = live_home_app(scratch, |_| {});
    stand_at(&mut app, sim);
    tap(&mut app, KeyCode::F8);
    app.update();
    app
}

fn stand_at(app: &mut App, sim: HomeSim) {
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
    app.world_mut().resource_mut::<HomeGame>().sim = sim;
    app.update();
}

fn count<C: Component>(app: &mut App) -> usize {
    let world = app.world_mut();
    world.query_filtered::<(), With<C>>().iter(world).count()
}

fn press(app: &mut App, wanted: &BenchButton) {
    let world = app.world_mut();
    let entity = world
        .query::<(Entity, &BenchButton)>()
        .iter(world)
        .find_map(|(entity, button)| (button == wanted).then_some(entity))
        .unwrap_or_else(|| panic!("no button {wanted:?}"));
    world.trigger(Activate { entity });
    app.update();
    app.update();
}

#[test]
fn f8_escape_and_close_each_shut_the_window_and_leave_the_month_alone() {
    let scratch = Scratch::new("science-bench-open");
    let mut app = open_at(&scratch, staged_save("board_day8"));
    let before = app.world().resource::<HomeGame>().sim.state_hash();
    let shut: [fn(&mut App); 3] = [
        |app| tap(app, KeyCode::F8),
        |app| tap(app, KeyCode::Escape),
        |app| press(app, &BenchButton::Close),
    ];
    for shut in shut {
        assert_eq!(count::<ScienceBench>(&mut app), 1);
        shut(&mut app);
        app.update();
        assert_eq!(count::<ScienceBench>(&mut app), 0);
        tap(&mut app, KeyCode::F8);
        app.update();
    }
    let game = app.world().resource::<HomeGame>();
    assert_eq!(game.sim.state_hash(), before);
    assert!(game.outbox.is_empty());
}

#[test]
fn f7_takes_the_place_of_the_window() {
    let scratch = Scratch::new("science-bench-f7");
    let mut app = open_at(&scratch, staged_save("board_day8"));

    tap(&mut app, KeyCode::F7);
    app.update();
    assert_eq!(count::<ScienceBench>(&mut app), 0);

    tap(&mut app, KeyCode::F8);
    app.update();
    assert_eq!(count::<ScienceBench>(&mut app), 1);
}

#[test]
fn f3_puts_the_window_away_and_brings_it_back() {
    let scratch = Scratch::new("science-bench-f3");
    let mut app = live_home_playtest_app(&scratch, |_| {});
    stand_at(&mut app, staged_save("board_day8"));
    tap(&mut app, KeyCode::F8);
    app.update();
    assert_eq!(count::<ScienceBench>(&mut app), 1);

    tap(&mut app, KeyCode::F3);
    app.update();
    assert_eq!(count::<ScienceBench>(&mut app), 0);

    tap(&mut app, KeyCode::F3);
    app.update();
    assert_eq!(count::<ScienceBench>(&mut app), 1);
}

#[test]
fn stop_is_sent_once() {
    let scratch = Scratch::new("science-bench-stop");
    let mut app = open_at(&scratch, staged_save("board_day8"));
    let stop = BenchButton::Stop(BenchId(0));

    press(&mut app, &stop);
    press(&mut app, &stop);

    let outbox = &app.world().resource::<HomeGame>().outbox;
    assert_eq!(*outbox, [HomeAction::Stop { bench: BenchId(0) }]);
}

/// Day 16 past its dusk, with Fallow Trim on Bench 1 and nets, no longer fixed, on Bench 2.
fn both_benches_busy() -> HomeSim {
    let mut sim = day16(None);
    run_quietly_to_tick(&mut sim, dusk_of(16) + 1);
    let use_id = "PLA-2c.Planet".to_owned();
    for (bench, job) in [
        (BenchId(0), JobChoice::ReadyUse { use_id }),
        (BenchId(1), JobChoice::MendingNets),
    ] {
        if sim.ledger().benches[usize::from(bench.0)].project.is_none() {
            act_accepted(&mut sim, HomeAction::Assign { bench, job });
        }
    }
    sim
}

fn bench_2_free() -> HomeSim {
    let mut sim = both_benches_busy();
    act_accepted(&mut sim, HomeAction::Stop { bench: BenchId(1) });
    sim
}

#[test]
fn stop_on_bench_2_leaves_bench_1_at_its_job() {
    let scratch = Scratch::new("science-bench-stop-2");
    let mut sim = both_benches_busy();
    let first_job = sim.ledger().benches[0].project;
    assert!(first_job.is_some());
    let mut app = open_at(&scratch, both_benches_busy());

    press(&mut app, &BenchButton::Stop(BenchId(1)));

    let sent = app.world().resource::<HomeGame>().outbox.clone();
    assert_eq!(sent, [HomeAction::Stop { bench: BenchId(1) }]);
    for action in sent {
        act_accepted(&mut sim, action);
    }
    assert_eq!(sim.ledger().benches[0].project, first_job);
    assert_eq!(sim.ledger().benches[1].project, None);
}

/// The whole way: F8, the Bench panel's own default for the free Bench, Assign.
#[test]
fn a_job_for_bench_2_leaves_bench_1_at_its_job() {
    let scratch = Scratch::new("science-bench-assign-2");
    let mut sim = bench_2_free();
    let first_job = sim.ledger().benches[0].project;
    let mut app = open_at(&scratch, bench_2_free());

    press(&mut app, &BenchButton::OpenBenchPanel);
    let world = app.world_mut();
    let assign = world
        .query_filtered::<Entity, With<AssignButton>>()
        .single(world)
        .unwrap();
    world.trigger(Activate { entity: assign });
    app.update();

    let sent = app.world().resource::<HomeGame>().outbox.clone();
    assert!(
        matches!(
            &sent[..],
            [HomeAction::Assign {
                bench: BenchId(1),
                ..
            }]
        ),
        "{sent:?}"
    );
    for action in sent {
        act_accepted(&mut sim, action);
    }
    assert_eq!(sim.ledger().benches[0].project, first_job);
    assert!(sim.ledger().benches[1].project.is_some());
}

#[test]
fn the_ways_to_a_job_open_the_tree_wall_and_the_bench_panel_and_order_nothing() {
    let scratch = Scratch::new("science-bench-ways");
    let mut app = open_at(&scratch, first_morning());
    press(&mut app, &BenchButton::OpenTreeWall);
    assert!(app.world().resource::<TreeWallOpen>().0);

    stand_at(&mut app, day16(None));
    app.update();
    press(&mut app, &BenchButton::OpenBenchPanel);
    press(&mut app, &BenchButton::OpenBenchPanel);

    assert_eq!(count::<BenchPanelCard>(&mut app), 1);
    assert!(app.world().resource::<HomeGame>().outbox.is_empty());
}

/// `0` starts the clock in the very frame in which F5 asks for a day.
#[test]
fn normal_speed_and_f5_together_advance_nothing_under_the_bench_panel() {
    let scratch = Scratch::new("science-bench-held-day");
    let mut app = open_at(&scratch, day16(None));
    press(&mut app, &BenchButton::OpenBenchPanel);
    assert_eq!(count::<BenchPanelCard>(&mut app), 1);
    let tick = |app: &App| app.world().resource::<HomeGame>().sim.tick();
    let before = tick(&app);
    let normal_speed_and_f5 = |app: &mut App| {
        for state in [ButtonState::Pressed, ButtonState::Released] {
            key(app, KeyCode::Digit0, state);
            key(app, KeyCode::F5, state);
            app.update();
        }
    };

    normal_speed_and_f5(&mut app);
    assert_eq!(tick(&app), before);

    tap(&mut app, KeyCode::Escape);
    app.update();
    assert_eq!(count::<BenchPanelCard>(&mut app), 0);
    normal_speed_and_f5(&mut app);
    assert!(tick(&app) > before, "with the panel closed F5 advances");
}

#[test]
fn the_tender_the_leads_and_the_finding_open() {
    let scratch = Scratch::new("science-bench-findings");
    let mut app = open_at(&scratch, staged_at(dawn_of(11)));
    press(&mut app, &BenchButton::OpenTender);
    assert_eq!(count::<TenderCard>(&mut app), 1);

    stand_at(&mut app, at_the_trial(test_pack()));
    app.update();
    assert_eq!(count::<LeadsCard>(&mut app), 1);
    tap(&mut app, KeyCode::Escape);
    app.update();
    assert_eq!(
        count::<LeadsCard>(&mut app),
        0,
        "Escape put the leads aside"
    );
    press(&mut app, &BenchButton::SeeLeads(BenchId(0)));
    assert_eq!(count::<LeadsCard>(&mut app), 1);

    let sim = after_the_proof(test_pack());
    let card = proved_card(sim.ledger()).unwrap().to_owned();
    stand_at(&mut app, sim);
    app.update();
    press(&mut app, &BenchButton::ReadFinding(card));
    assert_eq!(count::<LibraryPanel>(&mut app), 1);
}

#[test]
fn every_button_has_a_tooltip_and_a_refused_one_is_disabled() {
    let scratch = Scratch::new("science-bench-refused");
    let mut held = home();
    held.step(&[]);
    let mut app = open_at(&scratch, held);

    let world = app.world_mut();
    let buttons: Vec<(BenchButton, bool, bool)> = world
        .query::<(&BenchButton, Has<InteractionDisabled>, &Tooltip)>()
        .iter(world)
        .map(|(button, disabled, tip)| (button.clone(), disabled, !tip.about.is_empty()))
        .collect();

    assert_eq!(buttons.len(), count::<BenchButton>(&mut app));
    assert!(buttons.contains(&(BenchButton::OpenTreeWall, true, true)));
    assert!(buttons.contains(&(BenchButton::Close, false, true)));
}

#[test]
fn the_window_and_its_close_button_fit_every_view() {
    let scratch = Scratch::new("science-bench-layout");
    let mut app = live_home_app(&scratch, |app| {
        add_ui_layout(app);
        open_the_screen(app);
    });
    load_theme_fonts(&mut app);
    stand_at(&mut app, at_the_trial(test_pack()));
    tap(&mut app, KeyCode::F8);
    let world = app.world_mut();
    let screen = world
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(world)
        .unwrap();
    for (size, scale) in WINDOW_VIEWS {
        resize_view(&mut app, screen, size, scale);
        for _ in 0..4 {
            app.update();
        }
        let view = Rect::from_corners(Vec2::ZERO, size.as_vec2());
        let world = app.world_mut();
        let window = world
            .query_filtered::<Entity, With<ScienceBench>>()
            .single(world)
            .unwrap();
        let close = world
            .query::<(Entity, &BenchButton)>()
            .iter(world)
            .find_map(|(entity, button)| (*button == BenchButton::Close).then_some(entity))
            .unwrap();
        for part in [window, close] {
            let node = world.get::<ComputedNode>(part).unwrap();
            let centre = world.get::<UiGlobalTransform>(part).unwrap().translation;
            let rect = Rect::from_center_size(centre, node.size());
            assert!(rect.width() > 0. && rect.height() > 0.);
            assert!(
                view.contains(rect.min) && view.contains(rect.max),
                "{size} at {scale}: {rect:?}"
            );
        }
    }
}
