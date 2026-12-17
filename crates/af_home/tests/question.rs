//! Ask a question (HA 3.11, V3 11.2): when it is offered, what funding it does and what it costs.

use af_cards::{
    pack::{Pack, SlicePack},
    testkit::test_pack,
    use_row::{Area, Field},
};
use af_home::{
    command::{HomeAction, HomeEvent, HomeRefusal, Prompt},
    data::HomeData,
    ids::BenchId,
    jobs::JobChoice,
    ledger::{Job, Project},
    question::{QuestionJob, last_day_to_ask},
    save::{SaveFile, read_save, save_text, write_save},
    sim::{HomeSetup, HomeSetupError, HomeSim},
    testkit::{
        act, act_logged, act_nothing, answer_quietly, at, home_with, refusal, report,
        run_quietly_to_tick, run_quietly_to_tick_logged, run_to_tick, start_day1, to_covenant,
        to_gate_logged, with_purse,
    },
    time::{Day, HomeTick, dawn_of, dusk_of},
    trace::{HOME_LAYOUT_VERSION, HomeLog, home_hashes_text, pack_for_log, replay_steps, run_log},
    weighing::WeighingReport,
};
use af_sim::{
    fixed::aether,
    ids::Faction,
    outcome::EndReason,
    trace::{assert_lines_match, print_recording, read_fixture},
};
use std::{fs, path::Path};

const BENCH_1: BenchId = BenchId(0);
const BENCH_2: BenchId = BenchId(1);

fn new_home(data: HomeData, pack: Option<SlicePack>) -> HomeSim {
    let setup = HomeSetup {
        age_seed: 1,
        fast_from_start: false,
    };
    home_with(data, setup, pack)
}

fn carried_report() -> WeighingReport {
    report(
        Some(Faction::Tidewardens),
        EndReason::CommandCore,
        (600, 300),
        (2, 0),
        (0, 0),
        (300, 0),
    )
}

/// Day 16 after a Tidewarden Say for `area`: Bench 1 is free, Bench 2 is on its nets round (H6).
fn day16_with(data: HomeData, area: Area, pack: Option<SlicePack>) -> HomeSim {
    let mut sim = new_home(data, pack);
    to_covenant(&mut sim, area, carried_report());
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

/// Runs the dawn step of `day` as well, with the events answered quietly.
fn past_dawn(sim: &mut HomeSim, day: Day) {
    run_quietly_to_tick(sim, dawn_of(day) + 1);
}

/// `past_dawn`, pushing the quiet answers on `log`.
fn past_dawn_logged(sim: &mut HomeSim, log: &mut HomeLog, day: Day) {
    run_quietly_to_tick_logged(sim, log, dawn_of(day) + 1);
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

fn question(sim: &HomeSim) -> &QuestionJob {
    sim.ledger().question.as_ref().expect("a funded question")
}

fn question_project(sim: &HomeSim) -> &Project {
    &sim.ledger().projects[&question(sim).project]
}

/// A question on `tag` funded on day 16 under Season Tables: 8 bench-days, its Trial at the dawn
/// of day 19 after the dusks of days 16, 17 and 18.
fn asked(tag: &str) -> HomeSim {
    let mut sim = day16_science(Some(test_pack()));
    assert_accepted(&mut sim, ask(tag));
    sim
}

fn pick(card: &str) -> HomeAction {
    HomeAction::PickLead { card: card.into() }
}

fn leads_card(sim: &HomeSim) -> Prompt {
    Prompt::Leads {
        project: question(sim).project,
    }
}

/// The same home reloaded on the test pack's own stamp with `cards` in it.
fn with_cards(sim: &HomeSim, cards: SlicePack) -> HomeSim {
    HomeSim::from_save(sim.data().clone(), sim.save(), Some(cards)).unwrap()
}

/// `save` loaded on the builtin data with `pack` installed.
fn load(save: SaveFile, pack: Option<SlicePack>) -> Result<HomeSim, HomeSetupError> {
    HomeSim::from_save(HomeData::builtin().unwrap(), save, pack)
}

/// The message `save` is refused with when `pack` is installed.
fn load_refusal(save: SaveFile, pack: Option<SlicePack>) -> String {
    load(save, pack).err().expect("the save is refused").message
}

/// The save of `sim` after a write to disk and a read back. `test` names the scratch folder.
fn through_the_file(sim: &HomeSim, test: &str) -> SaveFile {
    let dir = std::env::temp_dir().join(format!("aetherfall-af_home-question-{test}"));
    let path = dir.join("save.ron");
    write_save(&path, &sim.save()).unwrap();
    let save = read_save(&path).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    save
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
    // Bench 2's hall asks no question and is busy with its nets: that the question is gone is
    // told first.
    let events = act(&mut sim, ask_on(BENCH_2, "climate"));
    assert_eq!(refusal(&events), Some(HomeRefusal::NotOffered));
}

#[test]
fn an_open_question_on_bench_2_is_refused_for_the_hall_not_for_its_running_job() {
    let mut sim = day16_science(Some(test_pack()));
    let events = act(&mut sim, ask_on(BENCH_2, "weather"));
    assert_eq!(refusal(&events), Some(HomeRefusal::WrongBench));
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

#[test]
fn under_season_tables_the_trial_on_bench_day_4_draws_the_seeds_leads() {
    let mut sim = asked("weather");
    run_to_tick(&mut sim, dawn_of(19));
    assert!(question(&sim).leads.is_empty());
    let events = act_nothing(&mut sim);
    let project = question(&sim).project;
    let leads = ["test:w2", "test:c1"]; // seed 1, weather, n 0: af_cards' own draw test
    assert_eq!(question(&sim).leads, leads);
    let trial = [
        HomeEvent::TrialHeld { project },
        HomeEvent::LeadsDrawn {
            project,
            leads: leads.map(String::from).to_vec(),
        },
        HomeEvent::PromptOpened(leads_card(&sim)),
    ];
    assert!(events.windows(3).any(|told| told == trial), "{events:?}");
    assert!(sim.ledger().prompts.contains(&leads_card(&sim)));
    answer_quietly(&mut sim); // the same dawn opened the Proof Hall's card
    assert!(!sim.blocked());
    assert_eq!(sim.ledger().draws[&(Field::PLA, 2)], 1);
    for lead in leads {
        assert!(sim.ledger().cards_met.contains(lead));
    }
}

#[test]
fn without_season_tables_the_trial_is_the_dawn_of_day_20_and_the_proof_the_dusk_of_day_25() {
    let mut sim = day16_people(Some(test_pack()));
    assert_accepted(&mut sim, ask("weather"));
    past_dawn(&mut sim, 19);
    assert!(question(&sim).leads.is_empty());
    past_dawn(&mut sim, 20);
    assert_eq!(question(&sim).leads.len(), 2);
    assert_accepted(&mut sim, pick("test:c1"));
    run_quietly_to_tick(&mut sim, dusk_of(25));
    assert!(!question(&sim).proved);
    run_quietly_to_tick(&mut sim, dusk_of(25) + 1);
    assert!(question(&sim).proved);
    assert_eq!(question(&sim).pick.as_deref(), Some("test:c1"));
    assert!(sim.ledger().cards_met.contains("test:c1"));
}

#[test]
fn a_pick_outside_the_leads_is_refused_and_a_second_pick_too() {
    let mut sim = asked("weather");
    past_dawn(&mut sim, 18);
    let too_early = act(&mut sim, pick("test:w2"));
    assert_eq!(refusal(&too_early), Some(HomeRefusal::NotOffered));
    past_dawn(&mut sim, 19);
    let unknown = act(&mut sim, pick("test:g1"));
    assert_eq!(refusal(&unknown), Some(HomeRefusal::UnknownLead));
    let picked = HomeEvent::LeadPicked {
        project: question(&sim).project,
        card: "test:w2".into(),
        by_default: false,
    };
    assert_eq!(act(&mut sim, pick("test:w2")), [picked]);
    let second = act(&mut sim, pick("test:c1"));
    assert_eq!(refusal(&second), Some(HomeRefusal::NotOffered));
    assert_eq!(question(&sim).pick.as_deref(), Some("test:w2"));
}

#[test]
fn the_leads_card_closes_only_after_a_pick() {
    let mut sim = asked("weather");
    past_dawn(&mut sim, 19);
    let leads = leads_card(&sim);
    let unpicked = act(&mut sim, HomeAction::Dismiss(leads.clone()));
    assert_eq!(refusal(&unpicked), Some(HomeRefusal::NotOffered));
    assert_accepted(&mut sim, pick("test:w2"));
    assert!(sim.ledger().prompts.contains(&leads)); // it shows the pick
    assert_accepted(&mut sim, HomeAction::Dismiss(leads.clone()));
    assert!(!sim.ledger().prompts.contains(&leads));
    let closed = act(&mut sim, HomeAction::Dismiss(leads));
    assert_eq!(refusal(&closed), Some(HomeRefusal::NotOffered));
}

#[test]
fn with_no_pick_by_the_next_dawn_the_first_lead_is_taken() {
    let mut sim = asked("weather");
    run_quietly_to_tick(&mut sim, dawn_of(20));
    assert_eq!(question(&sim).pick, None);
    let events = act_nothing(&mut sim);
    assert!(events.contains(&HomeEvent::LeadPicked {
        project: question(&sim).project,
        card: "test:w2".into(),
        by_default: true,
    }));
    assert_eq!(question(&sim).pick.as_deref(), Some("test:w2"));
    assert!(!sim.ledger().prompts.contains(&leads_card(&sim)));
}

#[test]
fn the_next_dawn_closes_the_leads_card_and_keeps_the_players_pick() {
    let mut sim = asked("weather");
    past_dawn(&mut sim, 19);
    assert_accepted(&mut sim, pick("test:c1"));
    past_dawn(&mut sim, 20);
    assert_eq!(question(&sim).pick.as_deref(), Some("test:c1"));
    assert!(!sim.ledger().prompts.contains(&leads_card(&sim)));
}

#[test]
fn a_job_that_ends_before_a_pick_proves_the_first_lead() {
    // The Trial on the last bench-day: drawn at the dawn of day 25, ended at its dusk.
    let mut data = HomeData::builtin().unwrap();
    data.jobs.question.trial_bench_day = data.jobs.question.bench_days;
    let mut sim = day16_with(data, Area::People, Some(test_pack()));
    assert_accepted(&mut sim, ask("weather"));
    run_quietly_to_tick(&mut sim, dusk_of(25));
    let project = question(&sim).project;
    let first = question(&sim).leads[0].clone();
    assert_eq!(question(&sim).pick, None);
    let events = act_nothing(&mut sim);
    let ending = [
        HomeEvent::LeadPicked {
            project,
            card: first.clone(),
            by_default: true,
        },
        HomeEvent::ProjectDone {
            project,
            job: Job::AskQuestion,
        },
        HomeEvent::BenchFree { bench: BENCH_1 },
    ];
    assert!(events.ends_with(&ending), "{events:?}");
    assert!(question(&sim).proved);
    assert_eq!(question(&sim).pick, Some(first));
}

#[test]
fn a_question_with_no_card_to_draw_waits_and_earns_no_bench_day() {
    // V3 L1525. The offer rule keeps a new question from this, so the cards go after the funding.
    let mut sim = asked("weather");
    past_dawn(&mut sim, 17);
    assert_eq!(question_project(&sim).done, 1);
    let no_cards = SlicePack {
        cards: vec![],
        ..test_pack()
    };
    let mut waiting = with_cards(&sim, no_cards);
    past_dawn(&mut waiting, 30);
    let project = question_project(&waiting);
    assert_eq!((project.done, project.trial_fired), (1, false));
    assert!(question(&waiting).leads.is_empty());

    let mut resumed = with_cards(&waiting, test_pack());
    past_dawn(&mut resumed, 32); // the dusks of days 30 and 31 bring it to 3 bench-days
    assert_eq!(question(&resumed).leads, ["test:w2", "test:c1"]);
}

#[test]
fn the_draw_does_not_read_the_date() {
    let mut early = asked("weather");
    let mut late = day16_science(Some(test_pack()));
    past_dawn(&mut late, 18);
    assert_accepted(&mut late, ask("weather"));
    past_dawn(&mut early, 19); // credits at the dusks of days 16, 17 and 18
    past_dawn(&mut late, 21); // credits at the dusks of days 18, 19 and 20
    assert_eq!(question(&early).leads.len(), 2);
    assert_eq!(question(&early).leads, question(&late).leads);
}

#[test]
fn the_question_job_never_moves_a_measure_the_lamp_the_docket_or_the_match() {
    // T11 (4)
    let mut with = asked("weather");
    let mut without = day16_science(Some(test_pack()));
    past_dawn(&mut with, 19);
    assert_accepted(&mut with, pick("test:w2"));
    past_dawn(&mut with, 30); // proved at the dusk of day 23 (8 bench-days)
    past_dawn(&mut without, 30);
    assert!(question(&with).proved);
    let (a, b) = (with.ledger(), without.ledger());
    assert_eq!(
        (&a.measures, &a.trust, &a.causes),
        (&b.measures, &b.trust, &b.causes)
    );
    assert_eq!(
        (&a.covenant, &a.weighing, &a.tenders, &a.built, &a.marks),
        (&b.covenant, &b.weighing, &b.tenders, &b.built, &b.marks)
    );
    assert_eq!(with.docket(), without.docket());
}

#[test]
fn a_reload_between_the_trial_and_the_pick_shows_the_same_leads() {
    // T11 (2)
    let mut sim = asked("weather");
    past_dawn(&mut sim, 19);
    assert_eq!(question(&sim).leads, ["test:w2", "test:c1"]);
    let mut loaded = load(through_the_file(&sim, "same_leads"), Some(test_pack())).unwrap();
    assert_eq!(loaded.state_hash(), sim.state_hash());
    assert_eq!(loaded.ledger().question, sim.ledger().question);
    past_dawn(&mut sim, 26);
    past_dawn(&mut loaded, 26);
    assert_eq!(loaded.state_hash(), sim.state_hash());
    assert_eq!(question(&loaded).pick.as_deref(), Some("test:w2"));
}

#[test]
fn a_save_with_the_leads_card_open_reloads_with_the_same_card() {
    let mut sim = asked("weather");
    past_dawn(&mut sim, 19);
    assert_accepted(&mut sim, pick("test:c1")); // picked, card not yet closed
    let loaded = load(sim.save(), Some(test_pack())).unwrap();
    assert!(loaded.ledger().prompts.contains(&leads_card(&sim)));
    assert_eq!(loaded.ledger().prompts, sim.ledger().prompts);
    assert_eq!(question(&loaded).pick.as_deref(), Some("test:c1"));
}

#[test]
fn a_log_on_a_pack_replays_the_same_across_a_reload_between_trial_and_pick() {
    let mut live = new_home(HomeData::builtin().unwrap(), Some(test_pack()));
    let pack_hash = live.pack().map(|p| p.pack.content_hash.clone());
    let mut log = HomeLog::new(live.data().hash(), pack_hash, live.setup().clone());
    to_gate_logged(&mut live, Area::Science, &mut log);
    for action in [
        HomeAction::RecordWeighing(carried_report()),
        HomeAction::Dismiss(Prompt::Say),
        ask("weather"),
    ] {
        act_logged(&mut live, &mut log, action);
    }
    past_dawn_logged(&mut live, &mut log, 19);
    let between = live.tick();
    act_logged(&mut live, &mut log, pick("test:c1"));
    past_dawn_logged(&mut live, &mut log, 26);

    let log = HomeLog::from_text(&log.to_text()).unwrap();
    assert_eq!(log.pack_hash, Some(test_pack().pack.content_hash));
    let mut replayed = new_home(HomeData::builtin().unwrap(), Some(test_pack()));
    replay_steps(&mut replayed, &log, between, |_, _| {});
    assert_eq!(question(&replayed).leads.len(), 2);
    assert_eq!(question(&replayed).pick, None);
    let mut reloaded = load(replayed.save(), Some(test_pack())).unwrap();
    replay_steps(&mut reloaded, &log, live.tick(), |_, _| {});
    assert_eq!(question(&reloaded).pick.as_deref(), Some("test:c1"));
    assert_eq!(
        (reloaded.tick(), reloaded.state_hash()),
        (live.tick(), live.state_hash())
    );
}

#[test]
fn a_save_from_another_pack_is_refused_naming_both_hashes() {
    let packed = asked("weather").save();
    let unpacked = day16_science(None).save();
    let other = SlicePack {
        pack: Pack {
            content_hash: "sha256:00".into(),
            ..test_pack().pack
        },
        ..test_pack()
    };
    let hash = test_pack().pack.content_hash;
    for (save, installed, made_with, has) in [
        (&packed, Some(other), hash.as_str(), "sha256:00"),
        (&packed, None, hash.as_str(), "none"),
        (&unpacked, Some(test_pack()), "none", hash.as_str()),
    ] {
        assert_eq!(
            load_refusal(save.clone(), installed),
            format!("save was made with pack {made_with}, the installed pack is {has}")
        );
    }
    assert!(load(unpacked, None).is_ok());
}

#[test]
fn with_purse_keeps_the_pack_and_the_stamp() {
    let sim = day16_science(Some(test_pack()));
    let other = with_purse(&sim, aether(200));
    assert_eq!(
        other.pack().map(SlicePack::stamp),
        Some(test_pack().stamp())
    );
    assert_eq!(other.ledger().pack, Some(test_pack().stamp()));
    assert_eq!(other.ledger().aether, aether(200));
}

#[test]
fn the_save_holds_the_v3_fields() {
    // R130 (V3 additions)
    let mut sim = asked("climate");
    past_dawn(&mut sim, 19);
    let text = save_text(&sim.save());
    for key in [
        "age_seed",
        "pack",
        "question",
        "leads",
        "pick",
        "draws",
        "cards_met",
    ] {
        assert!(text.contains(&format!("{key}:")), "save lacks {key}");
    }
    let project = question_project(&sim);
    assert_eq!(project.needed - project.done, 5); // 8 under Season Tables, 3 credited by day 18
}

/// The last tick `question_weather` hashes: the dawn after the question's proof.
const WEATHER_FIXTURE_DAY: Day = 26;

/// Read at run time, so this file compiles before the fixture is recorded.
fn weather_fixture(extension: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/question_weather")
        .with_extension(extension);
    fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "{}: {e}. Record it with record_question_weather",
            path.display()
        )
    })
}

fn weather_log() -> HomeLog {
    HomeLog::from_text(&weather_fixture("log")).unwrap()
}

/// `question_weather`'s play on seed 7: People filed and carried, a weather question funded at
/// the dawn of day 16, its second lead picked as soon as the Trial has drawn, and the events of
/// days 19 and 24 answered quietly.
fn question_weather_log() -> HomeLog {
    let setup = HomeSetup {
        age_seed: 7,
        fast_from_start: false,
    };
    let pack = test_pack();
    let pack_hash = pack.pack.content_hash.clone();
    let mut sim = home_with(HomeData::builtin().unwrap(), setup, Some(pack));
    let mut log = HomeLog::new(sim.data().hash(), Some(pack_hash), sim.setup().clone());
    to_gate_logged(&mut sim, Area::People, &mut log);
    for action in [
        HomeAction::RecordWeighing(carried_report()),
        HomeAction::Dismiss(Prompt::Say),
        ask("weather"),
    ] {
        act_logged(&mut sim, &mut log, action);
    }
    past_dawn_logged(&mut sim, &mut log, 20);
    let second_lead = question(&sim).leads[1].clone();
    let close_the_card = HomeAction::Dismiss(leads_card(&sim));
    act_logged(&mut sim, &mut log, pick(&second_lead));
    act_logged(&mut sim, &mut log, close_the_card);
    run_quietly_to_tick_logged(&mut sim, &mut log, dawn_of(WEATHER_FIXTURE_DAY));
    assert!(question(&sim).proved, "the question was not proved");
    log
}

fn is_question_command(action: &HomeAction) -> bool {
    matches!(
        action,
        HomeAction::Assign {
            job: JobChoice::AskQuestion { .. },
            ..
        } | HomeAction::PickLead { .. }
            | HomeAction::Dismiss(Prompt::Leads { .. })
    )
}

/// The same log without the three commands of the question.
fn without_the_question(log: &HomeLog) -> HomeLog {
    let mut rest = log.clone();
    rest.commands
        .retain(|command| !is_question_command(&command.action));
    assert_eq!(log.commands.len() - rest.commands.len(), 3);
    rest
}

/// `testkit::replay_events` runs on no pack; this replays `log` on the test pack to the
/// fixture's end.
fn replay_on_test_pack(log: &HomeLog) -> (HomeSim, Vec<(HomeTick, HomeEvent)>) {
    let mut sim = home_with(
        HomeData::builtin().unwrap(),
        log.setup.clone(),
        Some(test_pack()),
    );
    let mut events = vec![];
    replay_steps(&mut sim, log, dawn_of(WEATHER_FIXTURE_DAY), |tick, sim| {
        events.extend(sim.events().iter().map(|event| (tick, event.clone())));
    });
    (sim, events)
}

#[test]
fn question_weather_matches_its_hashes() {
    let log = weather_log();
    let (layout, expected) = read_fixture(&weather_fixture("hashes")).unwrap();
    assert_eq!(
        layout, HOME_LAYOUT_VERSION,
        "home layout changed: run `af-headless home-rerecord --all` in its own commit"
    );
    let pack = pack_for_log(&log, Some(test_pack()))
        .expect("the test pack changed: re-record question_weather");
    let actual = run_log(
        HomeData::builtin().unwrap(),
        pack,
        &log,
        dawn_of(WEATHER_FIXTURE_DAY),
    );
    assert_lines_match(&expected, &actual);
}

#[test]
fn question_weather_draws_at_day_20_and_proves_the_second_lead_at_the_dusk_of_day_25() {
    let log = weather_log();
    let (sim, events) = replay_on_test_pack(&log);
    let weather = question(&sim);
    let project = weather.project;
    assert_eq!(weather.leads.len(), 2);
    let drawn = HomeEvent::LeadsDrawn {
        project,
        leads: weather.leads.clone(),
    };
    assert!(at(&events, 4_560, &drawn)); // the dawn of day 20
    let picked = HomeEvent::LeadPicked {
        project,
        card: weather.leads[1].clone(),
        by_default: false,
    };
    assert!(at(&events, 4_561, &picked));
    let done = HomeEvent::ProjectDone {
        project,
        job: Job::AskQuestion,
    };
    assert!(at(&events, 5_940, &done)); // the dusk of day 25

    assert_eq!(sim.tick(), 6_000); // the dawn of day 26
    assert!(weather.proved);
    assert_eq!(weather.pick.as_ref(), Some(&weather.leads[1]));
    let ledger = sim.ledger();
    assert!(weather.leads.iter().all(|id| ledger.cards_met.contains(id)));

    let (unasked, _) = replay_on_test_pack(&without_the_question(&log));
    assert_eq!(unasked.tick(), sim.tick());
    let plain = unasked.ledger();
    assert_eq!(plain.question, None);
    assert_eq!(
        (&ledger.measures, &ledger.trust, &ledger.covenant),
        (&plain.measures, &plain.trust, &plain.covenant)
    );
    assert_eq!(sim.docket(), unasked.docket());
}

/// Prints `TRACE <tag> <line>` for every line of `text`.
fn print_text(tag: &str, text: &str) {
    let lines: Vec<String> = text.lines().map(String::from).collect();
    print_recording(tag, &lines);
}

/// Prints `question_weather.log` and `question_weather.hashes`; the hashes run to the dawn of
/// day 26, tick 6,000.
#[test]
#[ignore = "prints the question_weather recording"]
fn record_question_weather() {
    let log = question_weather_log();
    let hashes = run_log(
        HomeData::builtin().unwrap(),
        Some(test_pack()),
        &log,
        dawn_of(WEATHER_FIXTURE_DAY),
    );
    print_text("question_weather.log", &log.to_text());
    print_text("question_weather.hashes", &home_hashes_text(&hashes));
}
