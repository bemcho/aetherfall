//! The choice at a research topic's Trial (plan 24/12/2026, H3): asked once, closed when nobody
//! answers, and paid in Trust at the proof of a topic whose Trial was open.

use af_cards::{testkit::test_pack, use_row::Area};
use af_home::{
    command::{HomeAction, HomeEvent, HomeRefusal, Prompt},
    covenant::{QuietBid, quiet_bid},
    data::HomeData,
    ids::{BenchId, PlotId},
    jobs::JobChoice,
    ledger::{Away, AwayReason, DiscoveryState, TrialManner},
    save::{SaveFile, save_text},
    sim::HomeSim,
    testkit::{
        self, act, act_accepted, act_logged, carried, home, home_with, refusal, replay_events,
        run_quietly_to_tick, run_to_tick, start_day1, to_covenant,
    },
    time::{Day, TICKS_PER_DAY, dawn_of, dusk_of},
    trace::{HomeLog, run_log, run_to_block},
    trial::manner_of,
};
use af_sim::{fixed::aether, ids::Faction};
use std::collections::BTreeMap;

const BENCH_1: BenchId = BenchId(0);
const BENCH_2: BenchId = BenchId(1);
const LONG_COUNT: &str = "PLA-2c";
const STORM_SALT: &str = "PLA-2d";
const TOPICS: [&str; 2] = [LONG_COUNT, STORM_SALT];
const MANNERS: [TrialManner; 2] = [TrialManner::Open, TrialManner::Closed];

fn research(discovery: &str) -> HomeAction {
    HomeAction::Assign {
        bench: BENCH_1,
        job: JobChoice::Research {
            discovery: discovery.into(),
        },
    }
}

fn card(discovery: &str) -> Prompt {
    Prompt::Trial {
        discovery: discovery.into(),
    }
}

fn choose(discovery: &str, manner: TrialManner) -> HomeAction {
    HomeAction::ChooseTrial {
        discovery: discovery.into(),
        manner,
    }
}

fn chosen(discovery: &str, manner: TrialManner, by_default: bool) -> HomeEvent {
    HomeEvent::TrialChosen {
        discovery: discovery.into(),
        manner,
        by_default,
    }
}

/// A new home with `discovery` on Bench 1 from day 1, so its Trial is held at the dawn of day 5
/// and it is proved at the dusk of day 10.
fn begun_on_day_1(discovery: &str) -> HomeSim {
    let mut sim = home();
    testkit::dismiss_start_card(&mut sim);
    act_accepted(&mut sim, research(discovery));
    sim
}

fn at_the_trial(discovery: &str) -> HomeSim {
    let mut sim = begun_on_day_1(discovery);
    run_to_tick(&mut sim, dawn_of(5) + 1);
    assert!(is_asked(&sim, discovery));
    sim
}

/// Long Count filed for the People, and Storm Salt on Bench 1 from the dawn of day 11: its Trial
/// falls on the morning of the Call.
fn at_the_trial_on_the_morning_of_the_call() -> HomeSim {
    let mut sim = home();
    start_day1(&mut sim);
    run_to_tick(&mut sim, dusk_of(10) + 1);
    act_accepted(&mut sim, HomeAction::FileTender { area: Area::People });
    run_to_tick(&mut sim, dawn_of(11) + 1);
    act_accepted(&mut sim, research(STORM_SALT));
    run_to_block(&mut sim, TICKS_PER_DAY * 5);
    sim
}

fn fight_the_weighing(sim: &mut HomeSim) {
    act_accepted(sim, HomeAction::GoToWeighing);
    run_to_block(sim, TICKS_PER_DAY);
    let report = carried(Faction::Tidewardens);
    act_accepted(sim, HomeAction::RecordWeighing(report));
    act_accepted(sim, HomeAction::Dismiss(Prompt::Say));
}

fn is_asked(sim: &HomeSim, discovery: &str) -> bool {
    sim.ledger().prompts.contains(&card(discovery))
}

fn is_trial_card(event: &HomeEvent) -> bool {
    matches!(event, HomeEvent::PromptOpened(Prompt::Trial { .. }))
}

fn trust(sim: &HomeSim) -> (i32, i32) {
    let trust = sim.ledger().trust;
    (trust.tidewardens, trust.ironcrown)
}

/// Steps to `tick`, answering event cards quietly, and gives every event on the way.
fn events_until(sim: &mut HomeSim, tick: u32) -> Vec<HomeEvent> {
    let mut events = vec![];
    while sim.tick() < tick {
        run_quietly_to_tick(sim, sim.tick() + 1);
        events.extend_from_slice(sim.events());
    }
    events
}

fn reloaded(sim: &HomeSim) -> HomeSim {
    let save: SaveFile = ron::from_str(&save_text(&sim.save())).unwrap();
    HomeSim::from_save(sim.data().clone(), save, sim.pack().cloned())
        .unwrap_or_else(|error| panic!("{error}"))
}

fn assert_refused(sim: &mut HomeSim, action: HomeAction, reason: HomeRefusal) {
    let kept = sim.ledger().trial_manners.clone();
    assert_eq!(sim.check(&action), Err(reason), "{action:?}");
    assert_eq!(refusal(&act(sim, action.clone())), Some(reason));
    assert_eq!(sim.ledger().trial_manners, kept, "{action:?}");
}

#[test]
fn each_topic_asks_at_its_trial_and_the_clock_runs_on() {
    for topic in TOPICS {
        let mut sim = begun_on_day_1(topic);
        run_to_tick(&mut sim, dawn_of(5));
        assert!(!is_asked(&sim, topic));

        sim.step(&[]);

        assert_eq!(sim.ledger().prompts, [card(topic)]);
        assert!(!sim.blocked());
        run_to_tick(&mut sim, dusk_of(5));
        assert!(is_asked(&sim, topic));
    }
}

#[test]
fn only_an_open_trial_pays_ironcrown_one_trust_and_only_at_the_proof() {
    for topic in TOPICS {
        for manner in MANNERS {
            let mut sim = at_the_trial(topic);
            let before = trust(&sim);

            let answered = act(&mut sim, choose(topic, manner));

            assert_eq!(answered, [chosen(topic, manner, false)]);
            assert!(!is_asked(&sim, topic));
            assert_eq!(manner_of(sim.ledger(), topic), manner);
            run_to_tick(&mut sim, dusk_of(10));
            assert_eq!(trust(&sim), before, "{topic} {manner:?}: before the proof");

            sim.step(&[]);

            assert_eq!(sim.ledger().discoveries[topic], DiscoveryState::Proved);
            let paid = i32::from(manner == TrialManner::Open);
            let after = (before.0, before.1 + paid);
            assert_eq!(trust(&sim), after, "{topic} {manner:?}: at the proof");
            run_to_tick(&mut sim, dawn_of(12));
            assert_eq!(trust(&sim), after, "{topic} {manner:?}: once");
        }
    }
}

#[test]
fn the_amount_and_the_faction_come_from_the_rules() {
    let mut data = HomeData::builtin().unwrap();
    data.trust.open_trial.faction = Faction::Tidewardens;
    data.trust.open_trial.trust = 3;
    let mut sim = home_with(data, home().setup().clone(), None);
    start_day1(&mut sim);
    run_to_tick(&mut sim, dawn_of(5) + 1);
    let before = trust(&sim);

    act_accepted(&mut sim, choose(LONG_COUNT, TrialManner::Open));
    run_to_tick(&mut sim, dusk_of(10) + 1);

    assert_eq!(trust(&sim), (before.0 + 3, before.1));
}

#[test]
fn a_trial_nobody_answers_is_closed_at_the_next_dawn() {
    let mut sim = at_the_trial(LONG_COUNT);
    let before = trust(&sim);
    run_to_tick(&mut sim, dawn_of(6));
    assert!(is_asked(&sim, LONG_COUNT));

    sim.step(&[]);

    let by_default = chosen(LONG_COUNT, TrialManner::Closed, true);
    assert!(sim.events().contains(&by_default));
    assert!(!is_asked(&sim, LONG_COUNT));
    assert_eq!(manner_of(sim.ledger(), LONG_COUNT), TrialManner::Closed);
    run_to_tick(&mut sim, dusk_of(10) + 1);
    assert_eq!(trust(&sim), before);
}

#[test]
fn the_choice_is_refused_early_twice_for_another_topic_and_after_the_default() {
    let refused = HomeRefusal::NotOffered;
    let mut sim = begun_on_day_1(LONG_COUNT);
    assert_refused(&mut sim, choose(LONG_COUNT, TrialManner::Open), refused);

    run_to_tick(&mut sim, dawn_of(5) + 1);
    assert_refused(&mut sim, choose(STORM_SALT, TrialManner::Open), refused);
    assert_refused(&mut sim, choose("PLA-9z", TrialManner::Open), refused);
    act_accepted(&mut sim, choose(LONG_COUNT, TrialManner::Closed));
    assert_refused(&mut sim, choose(LONG_COUNT, TrialManner::Open), refused);

    let mut late = at_the_trial(LONG_COUNT);
    run_to_tick(&mut late, dawn_of(6) + 1);
    assert_refused(&mut late, choose(LONG_COUNT, TrialManner::Open), refused);
}

#[test]
fn a_trial_card_cannot_be_dismissed() {
    let mut sim = at_the_trial(LONG_COUNT);

    let dismissed = act(&mut sim, HomeAction::Dismiss(card(LONG_COUNT)));

    assert!(refusal(&dismissed).is_some());
    assert!(is_asked(&sim, LONG_COUNT));
}

#[test]
fn a_stopped_topic_keeps_its_choice_and_is_asked_only_once() {
    let mut sim = at_the_trial(LONG_COUNT);
    let before = trust(&sim);
    act_accepted(&mut sim, HomeAction::Stop { bench: BENCH_1 });
    act_accepted(&mut sim, choose(LONG_COUNT, TrialManner::Open));
    run_to_tick(&mut sim, dawn_of(7) + 1);
    act_accepted(&mut sim, research(LONG_COUNT));

    let events = events_until(&mut sim, dusk_of(12) + 1);

    assert_eq!(sim.ledger().discoveries[LONG_COUNT], DiscoveryState::Proved);
    assert!(!events.iter().any(is_trial_card));
    assert_eq!(trust(&sim), (before.0, before.1 + 1));
}

#[test]
fn a_topic_stopped_with_its_card_open_is_closed_at_the_next_dawn() {
    let mut sim = at_the_trial(LONG_COUNT);
    act_accepted(&mut sim, HomeAction::Stop { bench: BENCH_1 });

    run_to_tick(&mut sim, dawn_of(6) + 1);

    assert!(!is_asked(&sim, LONG_COUNT));
    assert_eq!(manner_of(sim.ledger(), LONG_COUNT), TrialManner::Closed);
}

#[test]
fn a_bench_away_at_the_trial_still_asks() {
    let mut sim = begun_on_day_1(LONG_COUNT);
    run_to_tick(&mut sim, dawn_of(5));
    let mut state = testkit::state_of(&sim);
    state.ledger.benches[0].away = Some(Away {
        back_on: 8,
        reason: AwayReason::Nursing,
        pay_on_return: 0,
    });
    let mut away = testkit::from_state(sim.data().clone(), sim.setup().clone(), state);

    away.step(&[]);

    assert!(is_asked(&away, LONG_COUNT));
}

#[test]
fn a_topic_of_eight_days_under_the_tables_has_its_trial_on_the_same_bench_day() {
    let mut sim = home();
    to_covenant(&mut sim, Area::People, carried(Faction::Ironcrown));
    assert!(sim.tables_in_effect());
    act_accepted(&mut sim, research(STORM_SALT));

    run_quietly_to_tick(&mut sim, dawn_of(20));
    assert!(!is_asked(&sim, STORM_SALT));
    run_quietly_to_tick(&mut sim, dawn_of(20) + 1);
    assert!(is_asked(&sim, STORM_SALT));

    let before = trust(&sim);
    act_accepted(&mut sim, choose(STORM_SALT, TrialManner::Open));
    run_quietly_to_tick(&mut sim, dusk_of(23) + 1);
    assert_eq!(sim.ledger().discoveries[STORM_SALT], DiscoveryState::Proved);
    assert_eq!(trust(&sim), (before.0, before.1 + 1));
}

#[test]
fn on_the_morning_of_the_call_the_trial_can_be_answered_while_the_call_waits() {
    let mut sim = at_the_trial_on_the_morning_of_the_call();
    assert_eq!(sim.tick(), dawn_of(15) + 1);
    assert_eq!(sim.ledger().prompts, [card(STORM_SALT), Prompt::Call]);

    act_accepted(&mut sim, choose(STORM_SALT, TrialManner::Open));

    assert_eq!(
        sim.tick(),
        dawn_of(15) + 1,
        "the Call still holds the clock"
    );
    assert_eq!(sim.ledger().prompts, [Prompt::Call]);
    fight_the_weighing(&mut sim);
    let before = trust(&sim);
    run_quietly_to_tick(&mut sim, dusk_of(20) + 1);
    assert_eq!(sim.ledger().discoveries[STORM_SALT], DiscoveryState::Proved);
    assert_eq!(trust(&sim), (before.0, before.1 + 1));
}

#[test]
fn going_to_the_weighing_closes_an_unanswered_trial_once_and_for_good() {
    let mut sim = at_the_trial_on_the_morning_of_the_call();
    let by_default = chosen(STORM_SALT, TrialManner::Closed, true);

    act_accepted(&mut sim, HomeAction::GoToWeighing);

    assert!(sim.events().contains(&by_default));
    run_to_block(&mut sim, TICKS_PER_DAY);
    let mut reopened = reloaded(&sim);
    for gate in [&mut sim, &mut reopened] {
        assert_eq!(gate.ledger().day, 15, "day 16 has not begun");
        assert_eq!(gate.ledger().prompts, [Prompt::AwaitResult]);
        let kept = gate.ledger().trial_manners.get(STORM_SALT);
        assert_eq!(kept, Some(&TrialManner::Closed));
        let late = choose(STORM_SALT, TrialManner::Open);
        // The gate holds the clock, and that is said before anything else.
        assert_refused(gate, late.clone(), HomeRefusal::Blocked);

        let report = carried(Faction::Tidewardens);
        act_accepted(gate, HomeAction::RecordWeighing(report));
        assert_eq!(gate.ledger().day, 16);
        assert!(!gate.events().contains(&by_default), "closed once");
        act_accepted(gate, HomeAction::Dismiss(Prompt::Say));
        assert_refused(gate, late, HomeRefusal::NotOffered);
    }
    assert_eq!(reopened.state_hash(), sim.state_hash());
}

#[test]
fn going_to_the_weighing_keeps_the_choice_that_was_made() {
    for manner in MANNERS {
        let mut sim = at_the_trial_on_the_morning_of_the_call();
        act_accepted(&mut sim, choose(STORM_SALT, manner));

        act_accepted(&mut sim, HomeAction::GoToWeighing);

        let settled = |event: &HomeEvent| matches!(event, HomeEvent::TrialChosen { .. });
        assert!(!sim.events().iter().any(settled));
        assert_eq!(manner_of(sim.ledger(), STORM_SALT), manner);
    }
}

#[test]
fn a_trial_left_open_for_the_battle_is_closed_on_the_dawn_after_it() {
    let mut sim = at_the_trial_on_the_morning_of_the_call();

    fight_the_weighing(&mut sim);
    run_to_tick(&mut sim, dawn_of(16) + 1);

    assert!(!is_asked(&sim, STORM_SALT));
    assert_eq!(manner_of(sim.ledger(), STORM_SALT), TrialManner::Closed);
}

#[test]
fn the_nets_a_ready_use_and_the_question_never_ask() {
    let data = HomeData::builtin().unwrap();
    let mut sim = home_with(data, home().setup().clone(), Some(test_pack()));
    to_covenant(&mut sim, Area::People, carried(Faction::Tidewardens));
    act_accepted(
        &mut sim,
        HomeAction::Assign {
            bench: BENCH_1,
            job: JobChoice::AskQuestion {
                tag: "weather".into(),
            },
        },
    );
    act_accepted(&mut sim, HomeAction::Stop { bench: BENCH_2 });
    act_accepted(
        &mut sim,
        HomeAction::Assign {
            bench: BENCH_2,
            job: JobChoice::ReadyUse {
                use_id: "PLA-2c.Planet".into(),
            },
        },
    );

    let events = events_until(&mut sim, dawn_of(28));

    let leads = |event: &HomeEvent| matches!(event, HomeEvent::PromptOpened(Prompt::Leads { .. }));
    assert!(events.iter().any(leads), "the question held its Trial");
    assert!(!events.iter().any(is_trial_card));
}

/// Storm Salt begun so late that its Trial falls on the dawn of `trial_day`. The nets run on Bench 2
/// from before it: the old script of day 42 goes to the oldest project, and its two bench-days would
/// bring the Trial forward.
fn storm_salt_with_its_trial_on(trial_day: Day) -> HomeSim {
    let mut sim = home();
    to_covenant(&mut sim, Area::People, carried(Faction::Tidewardens));
    run_quietly_to_tick(&mut sim, dawn_of(trial_day - 4) + 1);
    let nets = HomeAction::Assign {
        bench: BENCH_2,
        job: JobChoice::MendingNets,
    };
    act_accepted(&mut sim, nets);
    act_accepted(&mut sim, research(STORM_SALT));
    run_quietly_to_tick(&mut sim, dawn_of(trial_day) + 1);
    let is_held = |event: &HomeEvent| matches!(event, HomeEvent::TrialHeld { .. });
    assert!(sim.events().iter().any(is_held), "no Trial on {trial_day}");
    sim
}

#[test]
fn a_trial_on_the_months_last_day_asks_and_one_on_the_closing_dawn_does_not() {
    let last_day = home().data().clock.month_days;

    let asked = storm_salt_with_its_trial_on(last_day);
    let closing = storm_salt_with_its_trial_on(last_day + 1);

    assert!(is_asked(&asked, STORM_SALT));
    assert!(!is_asked(&closing, STORM_SALT));
    assert!(closing.ledger().prompts.contains(&Prompt::Close));
}

#[test]
fn a_saved_trial_reloads_with_its_card_its_choice_and_no_second_payment() {
    let open_card = at_the_trial(LONG_COUNT);
    let mut answered = at_the_trial(LONG_COUNT);
    act_accepted(&mut answered, choose(LONG_COUNT, TrialManner::Open));
    let mut proved = reloaded(&answered);
    run_to_tick(&mut proved, dusk_of(10) + 1);

    for mut sim in [open_card, answered, proved] {
        let mut again = reloaded(&sim);
        assert_eq!(again.state_hash(), sim.state_hash());
        assert_eq!(again.ledger().prompts, sim.ledger().prompts);
        run_to_tick(&mut sim, dawn_of(12));
        run_to_tick(&mut again, dawn_of(12));
        assert_eq!(again.state_hash(), sim.state_hash());
        assert_eq!(trust(&again), trust(&sim));
    }
}

#[test]
fn a_save_from_before_the_choice_opens_and_its_past_trial_counts_as_closed() {
    let mut sim = at_the_trial(LONG_COUNT);
    run_to_tick(&mut sim, dawn_of(6) + 1);
    let mut save = sim.save();
    save.state.ledger.trial_manners = BTreeMap::new();
    let older = save_text(&save).replace("trial_manners: {},", "");
    assert!(!older.contains("trial_manners"));
    let before = trust(&sim);

    let save = ron::from_str(&older).unwrap();
    let mut opened = HomeSim::from_save(sim.data().clone(), save, None).unwrap();

    assert_eq!(manner_of(opened.ledger(), LONG_COUNT), TrialManner::Closed);
    let events = events_until(&mut opened, dusk_of(10) + 1);
    assert!(!events.iter().any(is_trial_card));
    assert_eq!(trust(&opened), before);
}

#[test]
fn a_month_with_an_open_and_a_closed_trial_replays_the_same_twice() {
    let mut sim = home();
    let mut log = HomeLog::new(sim.data().hash(), None, sim.setup().clone());
    sim.step(&[]);
    act_logged(&mut sim, &mut log, HomeAction::Dismiss(Prompt::StartCard));
    act_logged(&mut sim, &mut log, research(LONG_COUNT));
    run_to_tick(&mut sim, dawn_of(5) + 1);
    act_logged(&mut sim, &mut log, choose(LONG_COUNT, TrialManner::Open));
    run_to_tick(&mut sim, dusk_of(10) + 1);
    let file = HomeAction::FileTender { area: Area::People };
    act_logged(&mut sim, &mut log, file);
    act_logged(&mut sim, &mut log, research(STORM_SALT));
    run_to_block(&mut sim, TICKS_PER_DAY * 5);
    act_logged(&mut sim, &mut log, choose(STORM_SALT, TrialManner::Closed));
    // The Call holds the choice's tick, and a replay ends before the commands of its last tick.
    act_logged(&mut sim, &mut log, HomeAction::GoToWeighing);
    run_to_tick(&mut sim, dusk_of(15) + 1);
    let until = sim.tick();

    let (replayed, events) = replay_events(&log, until);

    assert_eq!(replayed.state_hash(), sim.state_hash());
    let refused = events
        .iter()
        .find(|(_, event)| matches!(event, HomeEvent::Refused { .. }));
    assert_eq!(refused, None);
    let kept = [
        (LONG_COUNT.to_owned(), TrialManner::Open),
        (STORM_SALT.to_owned(), TrialManner::Closed),
    ];
    assert_eq!(replayed.ledger().trial_manners, BTreeMap::from(kept));
    let lines = || run_log(HomeData::builtin().unwrap(), None, &log, until);
    assert_eq!(lines(), lines());
}

/// The first topic is weighed. The second goes on Bench 1 on day 16, its Trial on day 20 is
/// answered with `manner`, and its card waits at the dawn of day 26.
fn second_topic_settled_quietly(first: &str, second: &str, manner: TrialManner) -> HomeSim {
    let mut sim = begun_on_day_1(first);
    run_to_tick(&mut sim, dusk_of(10) + 1);
    act_accepted(&mut sim, HomeAction::FileTender { area: Area::Planet });
    run_to_block(&mut sim, TICKS_PER_DAY * 5);
    fight_the_weighing(&mut sim);
    act_accepted(&mut sim, research(second));
    run_quietly_to_tick(&mut sim, dawn_of(20) + 1);
    act_accepted(&mut sim, choose(second, manner));
    run_quietly_to_tick(&mut sim, dawn_of(26) + 1);
    assert_eq!(sim.ledger().prompts, [quiet_card(second)]);
    sim
}

/// `discovery` begun on day 6 and proved at the dusk of day 15, too late for the Weighing.
fn first_topic_too_late(discovery: &str, manner: TrialManner) -> HomeSim {
    let mut sim = home();
    testkit::dismiss_start_card(&mut sim);
    run_to_tick(&mut sim, dawn_of(6));
    act_accepted(&mut sim, research(discovery));
    run_to_tick(&mut sim, dawn_of(10) + 1);
    act_accepted(&mut sim, choose(discovery, manner));
    run_quietly_to_tick(&mut sim, dawn_of(16) + 1);
    assert_eq!(sim.ledger().prompts, [quiet_card(discovery)]);
    sim
}

fn quiet_card(discovery: &str) -> Prompt {
    Prompt::QuietSay {
        discovery: discovery.into(),
    }
}

/// Every way a finding ends with no Weighing: second after either topic, and first but too late.
fn quiet_months(manner: TrialManner) -> [(&'static str, HomeSim); 4] {
    let second = |first, second| (second, second_topic_settled_quietly(first, second, manner));
    let late = |topic| (topic, first_topic_too_late(topic, manner));
    [
        second(LONG_COUNT, STORM_SALT),
        second(STORM_SALT, LONG_COUNT),
        late(LONG_COUNT),
        late(STORM_SALT),
    ]
}

fn areas_of(sim: &HomeSim, discovery: &str) -> Vec<Area> {
    let areas = [Area::War, Area::Science, Area::Planet, Area::People];
    areas
        .into_iter()
        .filter(|&area| sim.data().area_use(discovery, area).is_some())
        .collect()
}

/// What naming `area` brings to the purse and to the measures.
fn gains_of_naming(asked: &HomeSim, area: Area) -> (i64, (i32, i32)) {
    let mut sim = reloaded(asked);
    let (purse, measures) = (sim.ledger().aether, sim.ledger().measures);
    act_accepted(&mut sim, HomeAction::NameQuietArea { area });
    let after = sim.ledger().measures;
    let moved = (after.hearth - measures.hearth, after.guard - measures.guard);
    (sim.ledger().aether - purse, moved)
}

#[test]
fn only_the_rivals_use_is_paid_after_an_open_trial_and_every_use_keeps_its_gains() {
    let paid = aether(100);
    let bids = [(LONG_COUNT, Area::People), (STORM_SALT, Area::War)];
    for ((topic, open), (_, closed)) in quiet_months(TrialManner::Open)
        .into_iter()
        .zip(quiet_months(TrialManner::Closed))
    {
        let (_, wanted) = bids.into_iter().find(|(id, _)| *id == topic).unwrap();
        for area in areas_of(&open, topic) {
            let (open_purse, open_gains) = gains_of_naming(&open, area);
            let (closed_purse, closed_gains) = gains_of_naming(&closed, area);
            let expected = if area == wanted { paid } else { 0 };
            assert_eq!(open_purse, expected, "{topic} {area:?} after an open Trial");
            assert_eq!(closed_purse, paid, "{topic} {area:?} after a closed Trial");
            assert_eq!(open_gains, closed_gains, "{topic} {area:?}");
        }
    }
}

#[test]
fn a_bid_is_on_record_whichever_use_is_named_and_a_closed_trial_draws_none() {
    let bid = |sim: &HomeSim, topic: &str| quiet_bid(sim.ledger(), sim.data(), topic);
    for (topic, sim) in quiet_months(TrialManner::Closed) {
        assert_eq!(bid(&sim, topic), None);
    }
    for (topic, asked) in quiet_months(TrialManner::Open) {
        let drawn = bid(&asked, topic).expect("an open Trial draws a bid");
        for area in areas_of(&asked, topic) {
            let mut sim = reloaded(&asked);
            act_accepted(&mut sim, HomeAction::NameQuietArea { area });
            let settled = sim.ledger().quiet_says.last().unwrap();
            assert_eq!(settled.bid, Some(drawn.area));
            assert_eq!(settled.refuses_the_bid(), area != drawn.area);
        }
    }
}

#[test]
fn the_bid_comes_from_the_rules() {
    let mut data = HomeData::builtin().unwrap();
    data.quiet_say.aether = 70;
    let topics = &mut data.jobs.research.topics;
    let salt = topics
        .iter_mut()
        .find(|topic| topic.discovery == STORM_SALT);
    salt.unwrap().rival_names = Area::Planet;
    let mut ledger = home().ledger().clone();
    ledger
        .trial_manners
        .insert(STORM_SALT.into(), TrialManner::Open);

    let expected = QuietBid {
        faction: Faction::Ironcrown,
        area: Area::Planet,
        aether: 70,
    };
    assert_eq!(quiet_bid(&ledger, &data, STORM_SALT), Some(expected));
}

#[test]
fn a_bid_moves_no_trust_opens_no_battle_and_is_paid_once_after_a_reload() {
    let asked = second_topic_settled_quietly(LONG_COUNT, STORM_SALT, TrialManner::Open);
    let mut sim = reloaded(&asked);
    assert_eq!(sim.state_hash(), asked.state_hash());
    let (before, weighing) = (trust(&sim), sim.ledger().weighing.clone());
    act_accepted(&mut sim, HomeAction::NameQuietArea { area: Area::War });
    let mut sim = reloaded(&sim);

    assert_refused(
        &mut sim,
        HomeAction::NameQuietArea { area: Area::War },
        HomeRefusal::NotOffered,
    );
    let events = events_until(&mut sim, dawn_of(30));

    assert_eq!(trust(&sim), before);
    assert_eq!(sim.ledger().weighing, weighing);
    assert_eq!(sim.ledger().weighing_starts, 1);
    assert!(!events.contains(&HomeEvent::Called));
    assert_eq!(sim.ledger().quiet_says.len(), 1);
}

#[test]
fn the_first_battle_keeps_its_rules_after_an_open_trial() {
    let at_the_call = |manner| {
        let mut sim = at_the_trial(LONG_COUNT);
        act_accepted(&mut sim, choose(LONG_COUNT, manner));
        run_to_tick(&mut sim, dusk_of(10) + 1);
        act_accepted(&mut sim, HomeAction::FileTender { area: Area::Planet });
        run_to_block(&mut sim, TICKS_PER_DAY * 5);
        sim
    };
    let [open, closed] = MANNERS.map(at_the_call);

    assert_eq!(open.ledger().tenders, closed.ledger().tenders);
    assert_eq!(open.ledger().weighing, closed.ledger().weighing);
    assert_eq!(open.ledger().aether, closed.ledger().aether);
}

/// The Plot is the test's only other command, so a choice shares its tick with ordinary work.
#[test]
fn the_choice_and_ordinary_work_pass_in_one_step() {
    let mut sim = at_the_trial(LONG_COUNT);
    let tick = sim.tick();
    let commands = [
        choose(LONG_COUNT, TrialManner::Open),
        HomeAction::PlaceShelf { plot: PlotId(0) },
    ]
    .map(|action| af_home::command::HomeCommand { tick, action });

    sim.step(&commands);

    assert_eq!(refusal(sim.events()), None);
    assert_eq!(manner_of(sim.ledger(), LONG_COUNT), TrialManner::Open);
}
