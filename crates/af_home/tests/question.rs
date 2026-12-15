//! Ask a question (HA 3.11, V3 11.2): when it is offered, what funding it does and what it costs.

use af_cards::{pack::SlicePack, testkit::test_pack, use_row::Area};
use af_home::{
    command::{HomeAction, HomeRefusal},
    data::HomeData,
    ids::BenchId,
    jobs::JobChoice,
    ledger::Project,
    question::last_day_to_ask,
    sim::{HomeSetup, HomeSim},
    testkit::{act, home_with, refusal, report, run_to_tick, start_day1, to_covenant, with_purse},
    time::{Day, dawn_of},
};
use af_sim::{fixed::aether, ids::Faction, outcome::EndReason};

const BENCH_1: BenchId = BenchId(0);
const BENCH_2: BenchId = BenchId(1);

fn new_home(data: HomeData, pack: Option<SlicePack>) -> HomeSim {
    let setup = HomeSetup {
        age_seed: 1,
        fast_from_start: false,
    };
    home_with(data, setup, pack)
}

/// Day 16 after a Tidewarden Say for `area`: Bench 1 is free, Bench 2 is on its nets round (H6).
fn day16_with(data: HomeData, area: Area, pack: Option<SlicePack>) -> HomeSim {
    let mut sim = new_home(data, pack);
    let carried = report(
        Some(Faction::Tidewardens),
        EndReason::CommandCore,
        (600, 300),
        (2, 0),
        (0, 0),
        (300, 0),
    );
    to_covenant(&mut sim, area, carried);
    sim
}

/// Season Tables is the covenant use, so it is in effect.
fn day16_science(pack: Option<SlicePack>) -> HomeSim {
    day16_with(HomeData::builtin().unwrap(), Area::Science, pack)
}

/// Season Board is the covenant use: no Bench job is cut.
fn day16_people(pack: Option<SlicePack>) -> HomeSim {
    day16_with(HomeData::builtin().unwrap(), Area::People, pack)
}

/// Runs the dawn step of `day` as well.
fn past_dawn(sim: &mut HomeSim, day: Day) {
    run_to_tick(sim, dawn_of(day) + 1);
}

fn ask_on(bench: BenchId, tag: &str) -> HomeAction {
    HomeAction::Assign {
        bench,
        job: JobChoice::AskQuestion { tag: tag.into() },
    }
}

fn ask(tag: &str) -> HomeAction {
    ask_on(BENCH_1, tag)
}

fn assert_accepted(sim: &mut HomeSim, action: HomeAction) {
    let refused = refusal(&act(sim, action.clone()));
    assert_eq!(refused, None, "{action:?} at tick {}", sim.tick());
}

fn offered_tags(sim: &HomeSim, bench: BenchId) -> Vec<String> {
    sim.offers(bench)
        .into_iter()
        .filter_map(|choice| match choice {
            JobChoice::AskQuestion { tag } => Some(tag),
            _ => None,
        })
        .collect()
}

fn question_project(sim: &HomeSim) -> &Project {
    let question = sim.ledger().question.as_ref().expect("a funded question");
    &sim.ledger().projects[&question.project]
}

#[test]
fn the_question_is_not_offered_before_day_16() {
    let mut sim = new_home(HomeData::builtin().unwrap(), Some(test_pack()));
    start_day1(&mut sim);
    past_dawn(&mut sim, 12); // Bench 1 idle since Long Count's proof (H6)
    assert!(offered_tags(&sim, BENCH_1).is_empty());
}

#[test]
fn from_day_16_a_free_bench_is_offered_the_three_tags() {
    let sim = day16_science(Some(test_pack()));
    assert_eq!(
        offered_tags(&sim, BENCH_1),
        ["weather", "climate", "giant-planets"]
    );
    assert!(offered_tags(&sim, BENCH_2).is_empty()); // busy with its nets
}

#[test]
fn funding_pays_200_and_starts_a_10_day_job_with_its_trial_after_4() {
    let mut sim = day16_people(Some(test_pack()));
    assert!(!sim.tables_in_effect());
    assert_eq!(sim.last_day_to_ask(), 36);
    let before = sim.ledger().aether;
    assert_accepted(&mut sim, ask("weather"));
    assert_eq!(before - sim.ledger().aether, aether(200));
    let project = question_project(&sim);
    assert_eq!(
        (project.needed, project.trial_after, project.bench),
        (10, Some(4), Some(BENCH_1))
    );
    assert_eq!(project.aether_paid, aether(200));
    let question = sim.ledger().question.as_ref().unwrap();
    assert_eq!(question.tag, "weather");
    assert!(question.leads.is_empty());
    assert_eq!((&question.pick, question.proved), (&None, false));
}

#[test]
fn under_season_tables_the_job_is_8_days_with_its_trial_after_3() {
    let mut sim = day16_science(Some(test_pack()));
    assert!(sim.tables_in_effect());
    assert_eq!(sim.last_day_to_ask(), 38);
    assert_accepted(&mut sim, ask("climate"));
    let project = question_project(&sim);
    assert_eq!((project.needed, project.trial_after), (8, Some(3)));
}

#[test]
fn the_question_is_asked_once_per_save() {
    let mut sim = day16_science(Some(test_pack()));
    assert_accepted(&mut sim, ask("weather"));
    assert!(offered_tags(&sim, BENCH_2).is_empty());
    // Bench 2 is busy with its nets too: that the question is gone is told first.
    let events = act(&mut sim, ask_on(BENCH_2, "climate"));
    assert_eq!(refusal(&events), Some(HomeRefusal::NotOffered));
}

#[test]
fn an_open_question_on_a_busy_bench_is_refused_for_the_bench() {
    let mut sim = day16_science(Some(test_pack()));
    let events = act(&mut sim, ask_on(BENCH_2, "weather"));
    assert_eq!(refusal(&events), Some(HomeRefusal::BenchBusy));
}

#[test]
fn a_finished_question_frees_its_bench_and_is_not_offered_again() {
    let mut sim = day16_science(Some(test_pack()));
    assert_accepted(&mut sim, ask("weather"));
    let id = question_project(&sim).id;
    past_dawn(&mut sim, 24); // 8 bench-days: the dusks of days 16 to 23
    assert!(!sim.ledger().projects.contains_key(&id));
    assert_eq!(sim.ledger().benches[0].project, None);
    assert!(offered_tags(&sim, BENCH_1).is_empty());
}

#[test]
fn a_stopped_question_is_offered_under_its_own_tag_and_resumes_free() {
    // HA 3.6: a Bench given a paused project's job resumes it.
    let mut sim = day16_science(Some(test_pack()));
    assert_accepted(&mut sim, ask("climate"));
    let id = question_project(&sim).id;
    past_dawn(&mut sim, 17);
    assert_accepted(&mut sim, HomeAction::Stop { bench: BENCH_1 });
    assert_eq!(offered_tags(&sim, BENCH_1), ["climate"]);
    let events = act(&mut sim, ask("weather"));
    assert_eq!(refusal(&events), Some(HomeRefusal::NotOffered));

    let paused = sim.ledger().clone();
    assert_accepted(&mut sim, ask("climate"));
    let project = question_project(&sim);
    assert_eq!(
        (project.id, project.bench, project.done),
        (id, Some(BENCH_1), 1)
    );
    assert_eq!(sim.ledger().aether, paused.aether);
    assert_eq!(sim.ledger().question, paused.question);
}

#[test]
fn an_unknown_tag_is_refused() {
    let mut sim = day16_science(Some(test_pack()));
    let events = act(&mut sim, ask("deep-survey"));
    assert_eq!(refusal(&events), Some(HomeRefusal::NotOffered));
    assert_eq!(sim.ledger().question, None);
}

#[test]
fn a_pack_without_a_card_to_lead_with_hides_the_question() {
    let empty = SlicePack {
        cards: vec![],
        ..test_pack()
    };
    let mut other_tier = test_pack();
    other_tier.cards.retain(|card| card.id == "test:x3"); // the pack's tier-3 card
    assert_eq!(other_tier.pool().len(), 1);
    let mut primers = test_pack();
    primers.cards.retain(|card| card.id.starts_with("test:p"));
    assert_eq!(primers.primers().len(), 2);
    for pack in [None, Some(empty), Some(other_tier), Some(primers)] {
        let mut sim = day16_science(pack);
        assert!(offered_tags(&sim, BENCH_1).is_empty());
        let events = act(&mut sim, ask("weather"));
        assert_eq!(refusal(&events), Some(HomeRefusal::NotOffered));
    }
}

#[test]
fn offers_0_hides_the_question() {
    // The stop-rule switch (V3 L6106).
    let mut data = HomeData::builtin().unwrap();
    data.jobs.question.offers = 0;
    let sim = day16_with(data, Area::Science, Some(test_pack()));
    assert!(offered_tags(&sim, BENCH_1).is_empty());
}

#[test]
fn exactly_200_aether_funds_the_question_and_a_sixtieth_less_does_not() {
    let day16 = day16_science(Some(test_pack()));
    for (purse, refused) in [
        (aether(200), None),
        (aether(200) - 1, Some(HomeRefusal::NotEnoughAether)),
    ] {
        let mut sim = with_purse(&day16, purse);
        assert_eq!(refusal(&act(&mut sim, ask("weather"))), refused);
        assert_eq!(sim.ledger().question.is_some(), refused.is_none());
    }
}

#[test]
fn the_last_day_to_ask_is_36_or_38_under_season_tables() {
    let data = HomeData::builtin().unwrap();
    assert_eq!(
        (last_day_to_ask(&data, false), last_day_to_ask(&data, true)),
        (36, 38)
    );
}

#[test]
fn the_purse_aim_drops_to_200_once_the_question_is_funded() {
    let mut sim = day16_science(Some(test_pack()));
    assert_eq!(sim.purse_target(), 300);
    assert_accepted(&mut sim, ask("weather"));
    assert_eq!(sim.purse_target(), 200);
}

#[test]
fn the_question_puts_no_peg_on_the_docket() {
    let mut with = day16_science(Some(test_pack()));
    let without = day16_science(Some(test_pack()));
    assert_accepted(&mut with, ask("weather"));
    assert_eq!(with.docket(), without.docket());
}
