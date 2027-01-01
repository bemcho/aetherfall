//! The Month after a closed one (H8): what it begins with, what it plays like, and that a save and
//! a log of it hold.

use af_cards::{
    draw::draw_leads,
    testkit::test_pack,
    use_row::{Area, Measure},
};
use af_home::{
    carried::{CarriedOver, CarriedUse},
    command::{HomeAction, HomeCommand, HomeEvent, Prompt},
    data::HomeData,
    events::{self, EventChoice, EventEffect, running_projects},
    ids::BenchId,
    jobs::JobChoice,
    ledger::{DiscoveryState, EchoState},
    measures::{BuildFrom, Measures},
    question::QuestionJob,
    save::{SaveFile, save_text},
    schedule::{DayWindow, EventDay},
    sim::{HomeSetup, HomeSim},
    testkit::{
        act_accepted, act_nothing, answer_quietly, build, dismiss_start_card, home, home_with,
        month_after, quiet_answer, research_on_day_one, run_quietly_to_dawn, run_quietly_to_tick,
        run_to_close, run_to_close_logged, weigh_the_finding,
    },
    time::{Day, dawn_of},
    trace::{HomeLog, run_log},
};
use af_sim::{fixed::aether, trace::hash_line};
use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroU16,
};

const LONG_COUNT: &str = "PLA-2c";
const STORM_SALT: &str = "PLA-2d";
const BENCH_1: BenchId = BenchId(0);
const BENCH_2: BenchId = BenchId(1);
/// The dawn that opens "Close the Month".
const CLOSE_DAY: Day = 46;

fn builtin() -> HomeData {
    HomeData::builtin().unwrap()
}

/// Long Count used first for the People, and Season Tables built from its button at the close.
fn first_month() -> HomeSim {
    let mut sim = home();
    research_on_day_one(&mut sim, LONG_COUNT);
    weigh_the_finding(&mut sim, Area::People);
    run_to_close(&mut sim);
    act_accepted(&mut sim, build("PLA-2c.Science"));
    act_accepted(&mut sim, HomeAction::CloseMonth);
    sim
}

/// Storm Salt used first for Science, and Salt-packed Seals built from its button at the close.
fn second_month() -> HomeSim {
    let mut sim = month_after(&first_month());
    research_on_day_one(&mut sim, STORM_SALT);
    weigh_the_finding(&mut sim, Area::Science);
    run_to_close(&mut sim);
    act_accepted(&mut sim, build("PLA-2d.War"));
    act_accepted(&mut sim, HomeAction::CloseMonth);
    sim
}

fn hearth_and_guard(measures: Measures) -> (i32, i32) {
    (measures.hearth, measures.guard)
}

/// What a home starts a Month with: Hearth, Guard, the whole Aether it gleans a day and the whole
/// Aether a research of Long Count costs.
fn start_numbers(sim: &HomeSim) -> (i32, i32, i64, i64) {
    assert_eq!(sim.tick(), 0);
    assert_eq!(sim.ledger().measures, sim.ledger().start_measures);
    let (hearth, guard) = hearth_and_guard(sim.ledger().measures);
    let whole = |amount| amount / aether(1);
    let income = whole(sim.income_per_day());
    let price = whole(sim.research_price(LONG_COUNT));
    (hearth, guard, income, price)
}

#[test]
fn three_months_in_a_row_begin_with_the_data_and_what_each_use_gives_once() {
    let first = first_month();
    assert_eq!(start_numbers(&home()), (55, 60, 15, 200));
    // Season Board gives Hearth +3, Guard -1 and 3 Aether a day (V2 L1546). The button halves
    // Season Tables' Guard +1 to nothing (F6).
    let second_start = month_after(&first);
    assert_eq!(start_numbers(&second_start), (58, 59, 18, 200));
    assert!(second_start.tables_in_effect());
    // The Echo raised the last Month's end, and nothing of that end is built upon.
    assert_eq!(first.ledger().measures.hearth, 59);

    // Weighed Salt takes a tenth off research; the button halves the Seals' Guard +2 (V2 L3396).
    let second = second_month();
    assert_eq!(start_numbers(&month_after(&second)), (58, 60, 18, 180));
}

#[test]
fn a_month_begins_with_its_own_purse_benches_and_trust() {
    let new_home = home();
    let second = month_after(&first_month());
    let (fresh, ledger) = (new_home.ledger(), second.ledger());
    assert_eq!(ledger.aether, fresh.aether);
    assert_eq!(ledger.benches, fresh.benches);
    assert_eq!(ledger.trust, fresh.trust);
    assert_eq!(ledger.measures.accord, fresh.measures.accord);
    assert!(ledger.events_done.is_empty() && ledger.causes.is_empty());
    assert!(ledger.covenant.is_none() && ledger.shelves.is_empty());
}

#[test]
fn a_closed_month_hands_on_its_findings_uses_mark_events_and_speed() {
    let used_from = |use_id: &str, from| CarriedUse {
        from,
        ..used(use_id)
    };
    let carried = second_month().carried_over().expect("a closed Month");
    assert_eq!(carried.month.get(), 3);
    assert!(carried.fast_unlocked);
    let findings = [LONG_COUNT, STORM_SALT].map(String::from);
    assert_eq!(carried.findings, BTreeSet::from(findings));
    assert_eq!(
        carried.uses,
        [
            used_from("PLA-2c.People", BuildFrom::Say),
            used_from("PLA-2c.Science", BuildFrom::Button),
            used_from("PLA-2d.Science", BuildFrom::Say),
            used_from("PLA-2d.War", BuildFrom::Button),
        ]
    );
    assert_eq!(carried.marks, BTreeSet::from(["Open Almanac".to_owned()]));
    assert_eq!(carried.last_events.len(), 6);
    assert!(carried.cards.is_empty() && carried.plots.is_empty());
}

#[test]
fn a_month_hands_nothing_on_before_it_is_closed() {
    let mut sim = home();
    dismiss_start_card(&mut sim);
    run_to_close(&mut sim);
    assert_eq!(sim.carried_over(), None);
    act_accepted(&mut sim, HomeAction::CloseMonth);
    assert!(sim.carried_over().is_some());
}

#[test]
fn a_topic_without_a_proof_starts_open_again() {
    let mut sim = home();
    dismiss_start_card(&mut sim);
    let research = |discovery: &str| HomeAction::Assign {
        bench: BENCH_1,
        job: JobChoice::Research {
            discovery: discovery.into(),
        },
    };
    act_accepted(&mut sim, research(LONG_COUNT));
    run_quietly_to_dawn(&mut sim, 4);
    act_accepted(&mut sim, HomeAction::Stop { bench: BENCH_1 });
    run_to_close(&mut sim);
    act_accepted(&mut sim, HomeAction::CloseMonth);

    let second = month_after(&sim);
    assert!(second.setup().carried.findings.is_empty());
    assert_eq!(second.ledger().discoveries, home().ledger().discoveries);
}

#[test]
fn a_carried_finding_is_free_and_only_the_other_topic_is_offered() {
    let mut second = month_after(&first_month());
    assert_eq!(
        second.ledger().discoveries[LONG_COUNT],
        DiscoveryState::Free
    );
    assert!(second.fast_allowed());
    dismiss_start_card(&mut second);
    let storm_salt = JobChoice::Research {
        discovery: STORM_SALT.into(),
    };
    assert_eq!(second.offers(BENCH_1), [storm_salt]);

    let mut third = month_after(&second_month());
    dismiss_start_card(&mut third);
    assert_eq!(third.offers(BENCH_1), []);
}

#[test]
fn the_echo_of_a_carried_mark_does_not_come_again() {
    let mut second = month_after(&first_month());
    assert!(second.ledger().marks.contains("Open Almanac"));
    dismiss_start_card(&mut second);
    run_to_close(&mut second);
    assert_eq!(second.ledger().echo, EchoState::NotQueued);
}

#[test]
fn a_closing_summary_names_a_mark_only_in_the_month_that_set_it() {
    let mark_told = |sim: HomeSim| sim.summary().expect("a closed Month").mark;
    assert_eq!(mark_told(first_month()).as_deref(), Some("Open Almanac"));
    assert_eq!(mark_told(second_month()), None);
}

/// A Month on the test pack that begins with `cards` proved, at the dawn of day 16.
fn day_16_with_proved_cards(cards: &[&str]) -> HomeSim {
    let setup = HomeSetup {
        carried: CarriedOver {
            month: NonZeroU16::new(2).unwrap(),
            cards: cards.iter().map(|card| (*card).to_owned()).collect(),
            ..CarriedOver::default()
        },
        ..HomeSetup::first_month(1)
    };
    let mut sim = home_with(builtin(), setup, Some(test_pack()));
    begin_day_16(&mut sim);
    sim
}

fn begin_day_16(sim: &mut HomeSim) {
    dismiss_start_card(sim);
    run_quietly_to_dawn(sim, 16);
    act_nothing(sim);
}

fn ask_and_close(sim: &mut HomeSim) {
    let (bench, job) = (BENCH_1, ask_about_weather());
    act_accepted(sim, HomeAction::Assign { bench, job });
    run_to_close(sim);
    act_accepted(sim, HomeAction::CloseMonth);
}

fn ask_about_weather() -> JobChoice {
    JobChoice::AskQuestion {
        tag: "weather".into(),
    }
}

#[test]
fn a_new_question_draws_no_card_that_is_already_proved() {
    let proved = ["test:w1", "test:w2", "test:c2"];
    let mut sim = day_16_with_proved_cards(&proved);
    let (bench, job) = (BENCH_1, ask_about_weather());
    act_accepted(&mut sim, HomeAction::Assign { bench, job });
    run_to_close(&mut sim);
    let question = sim.ledger().question.as_ref().expect("a question asked");
    assert_eq!(question.leads.len(), 2);
    assert!(
        question
            .leads
            .iter()
            .all(|lead| !proved.contains(&lead.as_str()))
    );

    act_accepted(&mut sim, HomeAction::CloseMonth);
    let mut cards: Vec<String> = proved.map(String::from).to_vec();
    cards.extend(sim.ledger().question.as_ref().unwrap().pick.clone());
    assert_eq!(cards.len(), 4);
    assert_eq!(sim.carried_over().unwrap().cards, cards);
}

#[test]
fn the_same_question_in_the_next_month_draws_by_the_next_number() {
    let mut first = day_16_with_proved_cards(&[]);
    ask_and_close(&mut first);
    let mut second = month_after(&first);
    let unproved = second.unproved_cards().expect("a pack").clone();
    begin_day_16(&mut second);
    ask_and_close(&mut second);

    let (rules, ledger) = (&second.data().jobs.question, second.ledger());
    let kind = (rules.field, rules.tier);
    assert_eq!(first.ledger().draws, BTreeMap::from([(kind, 1)]));
    assert_eq!(ledger.draws, BTreeMap::from([(kind, 2)]));
    let second_draw = draw_leads(
        &unproved.pool(),
        first.setup().age_seed,
        rules.field,
        rules.tier,
        1,
        "weather",
        &rules.draw_weights,
    );
    assert_eq!(ledger.question.as_ref().unwrap().leads, second_draw);
}

#[test]
fn no_question_is_offered_once_every_card_is_proved() {
    assert!(
        day_16_with_proved_cards(&[])
            .offers(BENCH_1)
            .contains(&ask_about_weather())
    );
    let every_card = [
        "test:w1", "test:w2", "test:c1", "test:c2", "test:g1", "test:g2",
    ];
    let sim = day_16_with_proved_cards(&every_card);
    assert!(!sim.offers(BENCH_1).contains(&ask_about_weather()));
}

/// The events each dawn of the rest of the Month opens, each card answered quietly.
fn opened_to_the_close(sim: &mut HomeSim) -> Vec<(Day, String)> {
    let mut opened = vec![];
    while sim.tick() <= dawn_of(CLOSE_DAY) {
        act_nothing(sim);
        opened.extend(sim.events().iter().filter_map(|event| match event {
            HomeEvent::EventOpened { id } => Some((sim.day(), id.clone())),
            _ => None,
        }));
        answer_quietly(sim);
    }
    opened
}

fn scheduled(sim: &HomeSim) -> Vec<(Day, String)> {
    let events = sim.schedule().events().iter();
    events.map(|event| (event.day, event.id.clone())).collect()
}

#[test]
fn a_later_month_opens_each_of_its_six_events_once_on_its_day() {
    let mut sim = month_after(&first_month());
    let scheduled = scheduled(&sim);
    assert_eq!(scheduled.len(), 6);
    dismiss_start_card(&mut sim);
    assert_eq!(opened_to_the_close(&mut sim), scheduled);
}

fn reloaded(sim: &HomeSim) -> HomeSim {
    reloaded_under(sim.data().clone(), sim)
}

fn reloaded_under(data: HomeData, sim: &HomeSim) -> HomeSim {
    let save: SaveFile = ron::from_str(&save_text(&sim.save())).unwrap();
    HomeSim::from_save(data, save, sim.pack().cloned()).unwrap_or_else(|e| panic!("{e}"))
}

fn refusal(data: HomeData, save: SaveFile) -> String {
    let loaded = HomeSim::from_save(data, save, None);
    loaded.err().expect("the save is refused").message
}

/// Both homes go on to the close with the same answers, and never differ.
fn assert_plays_on_alike(mut sim: HomeSim, mut again: HomeSim) {
    assert_eq!(sim.state_hash(), again.state_hash());
    assert_eq!(sim.schedule(), again.schedule());
    while sim.tick() <= dawn_of(CLOSE_DAY) {
        for home in [&mut sim, &mut again] {
            answer_quietly(home);
            act_nothing(home);
        }
        assert_eq!(sim.state_hash(), again.state_hash(), "tick {}", sim.tick());
    }
}

/// The second Month at the card of its first event, the first research day long past.
fn second_month_at_its_first_card() -> HomeSim {
    let mut sim = month_after(&first_month());
    dismiss_start_card(&mut sim);
    while !sim.blocked() {
        act_nothing(&mut sim);
    }
    assert!(quiet_answer(&sim).is_some());
    sim
}

#[test]
fn a_save_with_an_event_card_open_in_a_later_month_plays_on_alike() {
    let sim = second_month_at_its_first_card();
    let again = reloaded(&sim);
    assert_plays_on_alike(sim, again);
}

#[test]
fn an_answered_event_does_not_open_again_after_a_load_on_its_day() {
    let mut sim = second_month_at_its_first_card();
    answer_quietly(&mut sim);
    let later = scheduled(&sim)[1..].to_vec();
    assert_eq!(opened_to_the_close(&mut reloaded(&sim)), later);
}

/// Rules with another first window and one event more, under which each Month draws other days.
fn later_rules() -> HomeData {
    let mut data = builtin();
    data.event_plan.drawn.windows[0] = DayWindow {
        first: 10,
        last: 13,
    };
    let mut added = data.events[0].clone();
    added.id = "ferry-late".into();
    data.events.push(added);
    data
}

#[test]
fn a_later_month_keeps_its_drawn_days_when_the_rules_change() {
    let at_the_card = second_month_at_its_first_card();
    let mut answered = second_month_at_its_first_card();
    answer_quietly(&mut answered);
    let drawn = scheduled(&answered);
    let undrawn = HomeSetup {
        event_days: None,
        ..answered.setup().clone()
    };
    assert_ne!(
        scheduled(&home_with(later_rules(), undrawn, None)),
        drawn,
        "the later rules draw other days"
    );

    for saved in [at_the_card, answered] {
        let mut sim = reloaded_under(later_rules(), &saved);
        assert_eq!(scheduled(&sim), drawn);
        answer_quietly(&mut sim);
        assert_eq!(opened_to_the_close(&mut sim), drawn[1..]);
        act_accepted(&mut sim, HomeAction::CloseMonth);
    }
}

/// Rules by which only events of `last_events` are over in time for the last window, so that no
/// Month after them can be drawn.
fn rules_that_leave_no_event_after(last_events: &[String]) -> HomeData {
    let mut data = builtin();
    let others = data.events.iter_mut();
    for event in others.filter(|event| !last_events.contains(&event.id)) {
        event.choices[0].effects.push(EventEffect::IncomeFor {
            aether_per_day: 0,
            days: 9,
        });
    }
    data
}

#[test]
fn a_month_loads_again_and_again_under_rules_that_could_not_have_drawn_it() {
    let sim = month_after(&second_month());
    let later_rules = rules_that_leave_no_event_after(&sim.setup().carried.last_events);
    let undrawn = HomeSetup {
        event_days: None,
        ..sim.setup().clone()
    };
    assert!(HomeSim::new(later_rules.clone(), &undrawn, None).is_err());

    // The first load is from a save of the older rules, the second from one of the later rules.
    let once = reloaded_under(later_rules.clone(), &sim);
    let twice = reloaded_under(later_rules, &once);
    assert_eq!(scheduled(&twice), scheduled(&sim));
    assert_eq!(twice.state_hash(), sim.state_hash());
}

#[test]
fn a_later_month_is_refused_by_name_when_its_event_is_gone() {
    let sim = month_after(&first_month());
    let last_events = &sim.setup().carried.last_events;
    let mut drawn = sim.schedule().events().iter();
    let gone = drawn.find(|event| !last_events.contains(&event.id));
    let EventDay { id, day } = gone.expect("an event new to this Month");
    let mut data = builtin();
    data.events.retain(|event| event.id != *id);
    assert_eq!(
        refusal(data, sim.save()),
        format!("the Month holds event {id} on day {day}: this game does not have the event")
    );
}

#[test]
fn a_later_month_without_its_drawn_days_is_refused() {
    let mut save = month_after(&first_month()).save();
    save.setup.event_days = None;
    assert_eq!(
        refusal(builtin(), save),
        "Month 2 holds no days for its events"
    );
}

#[test]
fn every_state_a_later_month_comes_to_can_be_saved_and_opened() {
    let mut sim = month_after(&first_month());
    dismiss_start_card(&mut sim);
    let mut reloads = 0;
    while sim.tick() <= dawn_of(CLOSE_DAY) {
        act_nothing(&mut sim);
        if !sim.events().is_empty() {
            assert_eq!(reloaded(&sim).state_hash(), sim.state_hash());
            reloads += 1;
        }
        answer_quietly(&mut sim);
    }
    assert!(reloads > 6, "{reloads} reloads");
}

/// The second Month whose first event is `id`, by the first Age seed that draws it so.
fn second_month_that_begins_with(id: &str) -> HomeSim {
    let carried = first_month().carried_over().unwrap();
    let setups = (0..).map(|age_seed| HomeSetup {
        carried: carried.clone(),
        ..HomeSetup::first_month(age_seed)
    });
    let mut months = setups.map(|setup| home_with(builtin(), setup, None));
    months
        .find(|sim| sim.schedule().events()[0].id == id)
        .expect("some seed draws the event first")
}

fn send_away(sim: &mut HomeSim, id: &str, choice: &str, bench: BenchId) {
    while !sim.blocked() {
        act_nothing(sim);
    }
    let answer = HomeAction::AnswerEvent {
        id: id.into(),
        choice: choice.into(),
        bench: Some(bench),
        project: None,
    };
    act_accepted(sim, answer);
    assert!(sim.ledger().benches[usize::from(bench.0)].away.is_some());
}

#[test]
fn a_save_with_a_bench_away_in_a_later_month_plays_on_alike() {
    let mut sim = second_month_that_begins_with("bumper-harvest");
    dismiss_start_card(&mut sim);
    send_away(&mut sim, "bumper-harvest", "sell", BENCH_2);
    let again = reloaded(&sim);
    assert_plays_on_alike(sim, again);
}

/// The longest an early event keeps the research back is 4 days, and the finding is still weighed
/// on day 15.
#[test]
fn research_kept_back_by_an_early_event_is_proved_before_the_weighing() {
    for (id, choice) in [("cracked-arcade", "mend"), ("the-long-night", "lamps")] {
        let mut sim = second_month_that_begins_with(id);
        research_on_day_one(&mut sim, STORM_SALT);
        send_away(&mut sim, id, choice, BENCH_1);
        weigh_the_finding(&mut sim, Area::War);
        assert_eq!(sim.day(), 16, "{id}");
        let covenant = sim.ledger().covenant.as_ref().expect("a covenant");
        assert_eq!(covenant.discovery, STORM_SALT);
    }
}

#[test]
fn a_log_of_a_later_month_replays_to_the_same_hashes() {
    let mut sim = month_after(&first_month());
    let mut log = HomeLog::new(sim.data().hash(), None, sim.setup().clone());
    act_nothing(&mut sim);
    let start = HomeCommand {
        tick: sim.tick(),
        action: HomeAction::Dismiss(Prompt::StartCard),
    };
    sim.step(std::slice::from_ref(&start));
    log.push(start);
    run_to_close_logged(&mut sim, &mut log);

    let read_back = HomeLog::from_text(&log.to_text()).unwrap();
    assert_eq!(read_back, log);
    let replay = || run_log(builtin(), None, &read_back, dawn_of(CLOSE_DAY) + 1);
    let hashes = replay();
    assert_eq!(hashes, replay());

    let mut again = month_after(&first_month());
    dismiss_start_card(&mut again);
    run_quietly_to_dawn(&mut again, CLOSE_DAY);
    let played = hash_line(again.tick(), again.state_hash());
    assert_eq!(hashes.last(), Some(&played));
}

/// What a choice moves by the close, in whole Aether, Hearth and Guard. What it gives back within
/// the Month moves nothing.
fn moves_by_the_close(choice: &EventChoice) -> (i64, i32, i32) {
    let (mut purse, mut hearth, mut guard) = (0, 0, 0);
    for effect in &choice.effects {
        match *effect {
            EventEffect::PayAether(amount) => purse -= i64::from(amount),
            EventEffect::BenchAway {
                pay_on_return_aether,
                ..
            } => purse += i64::from(pay_on_return_aether),
            EventEffect::IncomeFor {
                aether_per_day,
                days,
            } => purse += i64::from(aether_per_day) * i64::from(days),
            EventEffect::MeasureAfter { measure, delta, .. } => match measure {
                Measure::Hearth => hearth += delta,
                Measure::Guard => guard += delta,
                _ => panic!("an event moves Hearth or Guard"),
            },
            EventEffect::LoseBenchDaysMostProgress(_)
            | EventEffect::MeasureFor { .. }
            | EventEffect::AddBenchDays(_)
            | EventEffect::Nothing => {}
        }
    }
    (purse, hearth, guard)
}

/// Every (event, choice) the data offers.
fn every_choice() -> BTreeSet<(String, String)> {
    let events = builtin().events;
    let choices = events.iter().flat_map(|event| {
        let choices = event.choices.iter();
        choices.map(|choice| (event.id.clone(), choice.id.clone()))
    });
    choices.collect()
}

/// Plays a Month without research to its close, taking on each card a choice of `untaken` if it
/// has one, and checks that the choices moved the purse, Hearth and Guard by what they say.
fn play_choices(sim: &mut HomeSim, untaken: &mut BTreeSet<(String, String)>) {
    let (mut purse, mut hearth, mut guard) = (0, 0, 0);
    dismiss_start_card(sim);
    while sim.tick() <= dawn_of(CLOSE_DAY) {
        act_nothing(sim);
        let Some(Prompt::Event { id }) = sim.ledger().prompts.last().cloned() else {
            continue;
        };
        let choices = &events::event(sim.data(), &id).unwrap().choices;
        let is_untaken = |choice: &&EventChoice| untaken.contains(&(id.clone(), choice.id.clone()));
        let choice = choices.iter().find(is_untaken).unwrap_or(&choices[0]);
        let moves = moves_by_the_close(choice);
        (purse, hearth, guard) = (purse + moves.0, hearth + moves.1, guard + moves.2);
        let answer = HomeAction::AnswerEvent {
            id: id.clone(),
            choice: choice.id.clone(),
            bench: Some(BENCH_1),
            project: running_projects(sim.ledger()).first().copied(),
        };
        untaken.remove(&(id, choice.id.clone()));
        act_accepted(sim, answer);
    }
    let (start, ledger) = (sim.data().start.measures(), sim.ledger());
    let events_done = &ledger.events_done;
    assert_eq!(
        ledger.measures.hearth - start.hearth,
        hearth,
        "{events_done:?}"
    );
    assert_eq!(
        ledger.measures.guard - start.guard,
        guard,
        "{events_done:?}"
    );
    let gleaned = 45 * sim.income_per_day();
    let nets = i64::from(ledger.nets_rounds) * aether(60);
    let moved = ledger.aether - aether(400) - gleaned - nets;
    assert_eq!(moved, purse * aether(1), "{events_done:?}");
}

#[test]
fn every_choice_of_every_event_does_what_it_says_in_some_month() {
    let mut untaken = every_choice();
    let mut sim = home();
    for _ in 0..12 {
        play_choices(&mut sim, &mut untaken);
        act_accepted(&mut sim, HomeAction::CloseMonth);
        sim = month_after(&sim);
    }
    assert_eq!(untaken, BTreeSet::new());
}

#[test]
fn a_first_month_is_saved_and_logged_as_before() {
    let sim = home();
    let saved = save_text(&sim.save());
    assert!(!saved.contains("carried") && !saved.contains("event_days"));
    let log = HomeLog::new(sim.data().hash(), None, sim.setup().clone());
    let text = log.to_text();
    assert!(text.ends_with("\n(age_seed:1,fast_from_start:false)\n"));
}

/// Both a new Month and a save that begin with `carried` are refused with `message`.
fn assert_refused(carried: CarriedOver, message: &str) {
    assert_not_begun(carried.clone(), message);
    let loaded = HomeSim::from_save(builtin(), save_begun_with(carried), Some(test_pack()));
    assert_eq!(loaded.err().expect("refused").message, message);
}

fn assert_not_begun(carried: CarriedOver, message: &str) {
    let setup = HomeSetup {
        carried,
        ..HomeSetup::first_month(1)
    };
    let new_month = HomeSim::new(builtin(), &setup, Some(test_pack()));
    assert_eq!(new_month.err().expect("refused").message, message);
}

/// The save of a drawn second Month, changed to have begun with `carried`.
fn save_begun_with(carried: CarriedOver) -> SaveFile {
    let mut save = month_after(&day_46_closed_on_the_test_pack()).save();
    save.setup.carried = carried;
    save
}

fn day_46_closed_on_the_test_pack() -> HomeSim {
    let mut sim = home_with(builtin(), HomeSetup::first_month(1), Some(test_pack()));
    dismiss_start_card(&mut sim);
    run_to_close(&mut sim);
    act_accepted(&mut sim, HomeAction::CloseMonth);
    sim
}

/// What a second Month begins with when the first handed on nothing.
fn only_month_2() -> CarriedOver {
    CarriedOver {
        month: NonZeroU16::new(2).unwrap(),
        ..CarriedOver::default()
    }
}

fn used(use_id: &str) -> CarriedUse {
    CarriedUse {
        use_id: use_id.into(),
        from: BuildFrom::Say,
    }
}

fn named<Ids: FromIterator<String>>(ids: &[&str]) -> Ids {
    ids.iter().map(|id| (*id).to_owned()).collect()
}

#[test]
fn an_unknown_id_is_refused_by_name_in_a_new_month_and_in_a_save() {
    let nothing = only_month_2;
    for (carried, refused) in [
        (
            CarriedOver {
                findings: named(&["PLA-9z"]),
                ..nothing()
            },
            "discovery PLA-9z",
        ),
        (
            CarriedOver {
                uses: vec![used("PLA-2c.Horizon")],
                ..nothing()
            },
            "use PLA-2c.Horizon",
        ),
        (
            CarriedOver {
                cards: named(&["test:none"]),
                ..nothing()
            },
            "card test:none",
        ),
        (
            CarriedOver {
                marks: named(&["Lost Mark"]),
                ..nothing()
            },
            "Mark Lost Mark",
        ),
        (
            CarriedOver {
                last_events: named(&["flood"]),
                ..nothing()
            },
            "event flood",
        ),
    ] {
        let message = format!("the last Month handed on {refused}, which this game does not have");
        assert_refused(carried, &message);
    }
}

#[test]
fn a_use_or_a_card_handed_on_twice_is_refused() {
    let twice = CarriedOver {
        uses: vec![used("PLA-2c.People"), used("PLA-2c.People")],
        ..only_month_2()
    };
    assert_refused(twice, "the last Month handed on use PLA-2c.People twice");
    let twice = CarriedOver {
        cards: named(&["test:w1", "test:c1", "test:w1"]),
        ..only_month_2()
    };
    assert_refused(twice, "the last Month handed on card test:w1 twice");
}

#[test]
fn a_save_whose_question_may_prove_a_proved_card_again_is_refused() {
    let mut sim = day_16_with_proved_cards(&["test:w1"]);
    let (bench, job) = (BENCH_1, ask_about_weather());
    act_accepted(&mut sim, HomeAction::Assign { bench, job });
    run_to_close(&mut sim);
    let holds_it: [fn(&mut QuestionJob); 2] = [
        |question| question.pick = Some("test:w1".into()),
        |question| question.leads[0] = "test:w1".into(),
    ];
    for hold in holds_it {
        let mut save = sim.save();
        hold(save.state.ledger.question.as_mut().expect("a question"));
        let loaded = HomeSim::from_save(builtin(), save, Some(test_pack()));
        assert_eq!(
            loaded.err().expect("refused").message,
            "the save holds card test:w1 more than once"
        );
    }
}

fn question_of(sim: &HomeSim) -> &QuestionJob {
    sim.ledger().question.as_ref().expect("a question asked")
}

fn run_quietly_until(sim: &mut HomeSim, reached: fn(&QuestionJob) -> bool) {
    while !reached(question_of(sim)) {
        let next = sim.tick() + 1;
        run_quietly_to_tick(sim, next);
    }
}

/// The save of `sim`, whose question holds no card proved before, is not refused.
fn assert_loads_as_it_is(sim: &HomeSim) {
    assert_eq!(reloaded(sim).state_hash(), sim.state_hash());
}

#[test]
fn a_later_month_with_a_question_loads_after_the_trial_the_proof_and_the_close() {
    let mut sim = day_16_with_proved_cards(&["test:w1"]);
    let (bench, job) = (BENCH_1, ask_about_weather());
    act_accepted(&mut sim, HomeAction::Assign { bench, job });

    run_quietly_until(&mut sim, |question| !question.leads.is_empty());
    assert!(!question_of(&sim).proved);
    assert_loads_as_it_is(&sim);

    run_quietly_until(&mut sim, |question| question.proved);
    let proved_here = question_of(&sim).pick.clone().expect("a card proved");
    assert_loads_as_it_is(&sim);

    run_to_close(&mut sim);
    act_accepted(&mut sim, HomeAction::CloseMonth);
    assert_loads_as_it_is(&sim);
    let next = month_after(&reloaded(&sim));
    let handed_on: Vec<String> = named(&["test:w1", &proved_here]);
    assert_eq!(next.setup().carried.cards, handed_on);
}

#[test]
fn no_month_begins_after_one_that_leaves_no_event_to_draw() {
    let events = builtin().events;
    let had_every_event = CarriedOver {
        last_events: events.into_iter().map(|event| event.id).collect(),
        ..only_month_2()
    };
    assert_not_begun(
        had_every_event,
        "the events of the last Month leave none for days 37 to 41 of the new one",
    );
}
