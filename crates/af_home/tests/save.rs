//! The one save file (M13 Task 7, HA 3.16): it reloads to the same hash, holds every V2 field,
//! is written whole, outlives a change of the rules' numbers, and refuses saves of another format,
//! game or pack and those that the loaded rules do not fit. A day book that does not fit costs only
//! the list of past days, never the Month.

use af_cards::{
    pack::{SlicePack, builtin_slice},
    testkit::test_pack,
    use_row::Area,
};
use af_home::{
    carried::CarriedOver,
    command::{HomeAction, HomeEvent, Prompt},
    data::HomeData,
    day_book::DayBook,
    events::ScriptedEvent,
    ids::{BenchId, PlotId, ProjectId},
    jobs::JobChoice,
    ledger::DiscoveryState,
    save::{SaveFile, read_save, save_text, write_save},
    sim::HomeSim,
    testkit,
    time::{Day, TICKS_PER_DAY, dawn_of, dusk_of},
    trace::{HomeLog, run_log, run_to_block},
};
use af_sim::{ids::Faction, trace::read_fixture};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

/// An empty scratch folder path for `test` under the system's temporary folder. The folder is
/// removed, not created, so the first write proves that saving creates it.
fn scratch(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("aetherfall-af_home-save-{test}"));
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    dir
}

fn reload(sim: &HomeSim, dir: &Path) -> HomeSim {
    let path = dir.join("save.ron");
    write_save(&path, &sim.save()).unwrap();
    HomeSim::from_save(
        HomeData::builtin().unwrap(),
        read_save(&path).unwrap(),
        None,
    )
    .unwrap()
}

/// The message `from_save` refuses `save` with.
fn refusal(data: HomeData, save: SaveFile) -> String {
    HomeSim::from_save(data, save, None)
        .err()
        .expect("the save is refused")
        .message
}

/// An independent copy of `sim`, standing at the same tick and state.
fn copy(sim: &HomeSim) -> HomeSim {
    testkit::from_state(
        sim.data().clone(),
        sim.setup().clone(),
        testkit::state_of(sim),
    )
}

fn act_accepted(sim: &mut HomeSim, action: HomeAction) {
    let events = testkit::act(sim, action);
    assert_eq!(testkit::refusal(&events), None);
}

/// A home at each open prompt: the Start card opened at tick 0, the Tender card the tick after
/// the dusk of day 10, the Call at the dawn of day 15, the gate's AwaitResult, and the Say
/// after the Weighing is recorded.
fn five_stops() -> Vec<HomeSim> {
    let mut start = testkit::home();
    start.step(&[]);
    assert_eq!(start.ledger().prompts, [Prompt::StartCard]);

    let mut sim = testkit::home();
    testkit::start_day1(&mut sim);
    testkit::run_to_tick(&mut sim, dusk_of(10) + 1);
    assert!(sim.ledger().prompts.contains(&Prompt::Tender));
    let tender = copy(&sim);

    act_accepted(&mut sim, HomeAction::FileTender { area: Area::People });
    run_to_block(&mut sim, TICKS_PER_DAY * 5);
    assert!(sim.ledger().prompts.contains(&Prompt::Call) && sim.blocked());
    let call = copy(&sim);

    act_accepted(&mut sim, HomeAction::GoToWeighing);
    run_to_block(&mut sim, TICKS_PER_DAY);
    assert_eq!(sim.ledger().prompts, [Prompt::AwaitResult]);
    let gate = copy(&sim);

    act_accepted(&mut sim, HomeAction::RecordWeighing(testkit::report_a()));
    assert!(sim.ledger().prompts.contains(&Prompt::Say) && sim.blocked());

    vec![start, tender, call, gate, sim]
}

#[test]
fn a_saved_and_loaded_home_has_the_same_hash() {
    let mut sim = testkit::home();
    testkit::start_day1(&mut sim);
    testkit::run_to_tick(&mut sim, dawn_of(3) + 77);
    let back = reload(&sim, &scratch("same_hash"));
    assert_eq!(
        (back.tick(), back.state_hash()),
        (sim.tick(), sim.state_hash())
    );
}

#[test]
fn a_save_at_each_open_prompt_reloads_to_the_same_hash_and_prompt() {
    for mut sim in five_stops() {
        let mut back = reload(&sim, &scratch("prompts"));
        assert_eq!(back.ledger().prompts, sim.ledger().prompts);
        assert_eq!(
            (back.blocked(), back.state_hash()),
            (sim.blocked(), sim.state_hash())
        );
        sim.step(&[]);
        back.step(&[]);
        assert_eq!(back.state_hash(), sim.state_hash());
    }
}

#[test]
fn the_save_holds_every_v2_field() {
    let mut sim = testkit::home();
    testkit::to_gate(&mut sim, Area::People);
    testkit::act(&mut sim, HomeAction::RecordWeighing(testkit::report_a()));
    let path = scratch("fields").join("s.ron");
    write_save(&path, &sim.save()).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    for key in [
        "discoveries",
        "projects",
        "tenders",
        "weighing",
        "covenant",
        "marks",
        "echo",
        "measures",
        "trust",
        "dissents",
        "notes",
        "day",
        "tally_line",
    ] {
        assert!(text.contains(&format!("{key}:")), "save lacks {key}");
    }
    let l = read_save(&path).unwrap().state.ledger;
    assert_eq!((l.discoveries.len(), l.tenders.len(), l.day), (7, 2, 16));
    assert!(
        l.weighing.is_some()
            && l.covenant.is_some()
            && l.tally_line.is_some()
            && l.marks.contains("Open Almanac")
    );
}

#[test]
fn a_save_of_another_format_or_game_is_refused() {
    let sim = testkit::home();
    let data = HomeData::builtin().unwrap();

    let mut other_format = sim.save();
    other_format.format = 2;
    let e = refusal(data.clone(), other_format);
    assert!(e.contains("save format 2"), "{e}");

    let mut other_game = sim.save();
    other_game.game = "other".into();
    let e = refusal(data, other_game);
    assert!(e.contains("other"), "{e}");
}

#[test]
fn writing_twice_replaces_the_file_whole_and_leaves_no_temporary_file() {
    let dir = scratch("twice");
    let path = dir.join("save.ron");
    let mut sim = testkit::home();
    write_save(&path, &sim.save()).unwrap();
    testkit::dismiss_start_card(&mut sim);
    testkit::act_nothing(&mut sim);
    write_save(&path, &sim.save()).unwrap();
    assert_eq!(read_save(&path).unwrap(), sim.save());
    let names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    // Neither save.ron.tmp nor save.tmp is left.
    assert_eq!(names, vec!["save.ron".to_string()]);
}

#[test]
fn the_save_text_is_the_same_for_the_same_state() {
    let mut sim = testkit::home();
    testkit::start_day1(&mut sim);
    testkit::run_to_tick(&mut sim, dawn_of(2) + 5);
    let text = save_text(&sim.save());
    assert_eq!(save_text(&sim.save()), text);
    let back = reload(&sim, &scratch("same_text"));
    assert_eq!(save_text(&back.save()), text);
}

#[test]
fn a_missing_or_truncated_save_names_its_path() {
    let dir = scratch("unreadable");
    let missing = dir.join("missing.ron");
    let e = read_save(&missing).unwrap_err();
    assert!(e.contains(&missing.display().to_string()), "{e}");

    let truncated = dir.join("truncated.ron");
    write_save(&truncated, &testkit::home().save()).unwrap();
    let text = std::fs::read(&truncated).unwrap();
    std::fs::write(&truncated, &text[..40]).unwrap();
    let e = read_save(&truncated).unwrap_err();
    assert!(e.contains(&truncated.display().to_string()), "{e}");
}

/// `data/home` copied to a scratch folder with `old` in `home.ron` replaced by `new`, and loaded.
fn scratch_rules(test: &str, old: &str, new: &str) -> HomeData {
    let shipped = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/home");
    let dir = scratch(test);
    let copy = dir.join("home");
    std::fs::create_dir_all(&copy).unwrap();
    for file in ["tree_pla.ron", "pattern_book.ron", "events.ron"] {
        std::fs::copy(shipped.join(file), copy.join(file)).unwrap();
    }
    let home = std::fs::read_to_string(shipped.join("home.ron")).unwrap();
    assert!(home.contains(old), "home.ron must contain {old:?}");
    std::fs::write(copy.join("home.ron"), home.replacen(old, new, 1)).unwrap();
    HomeData::from_dir(&dir).unwrap()
}

/// The builtin rules changed by `edit`.
fn rules_with(edit: impl FnOnce(&mut HomeData)) -> HomeData {
    let builtin = HomeData::builtin().unwrap();
    let mut rules = builtin.clone();
    edit(&mut rules);
    assert_ne!(rules, builtin, "the edit changed no rule");
    rules
}

fn event_of<'a>(rules: &'a mut HomeData, id: &str) -> &'a mut ScriptedEvent {
    let mut events = rules.events.iter_mut();
    events
        .find(|event| event.id == id)
        .expect("a shipped event")
}

fn rules_without_use(use_id: &str) -> HomeData {
    rules_with(|rules| {
        for entry in &mut rules.tree {
            entry.uses.retain(|row| row.id != use_id);
        }
    })
}

/// Moves event `id` of the first Month to `day`.
fn move_event(rules: &mut HomeData, id: &str, day: Day) {
    let first_month = rules.event_plan.written.get_mut(&1).unwrap();
    let mut events = first_month.iter_mut();
    let event = events.find(|event| event.id == id);
    event.expect("an event of the first Month").day = day;
}

fn rules_with_event_on(id: &str, day: Day) -> HomeData {
    rules_with(|rules| move_event(rules, id, day))
}

fn load(rules: HomeData, save: SaveFile) -> HomeSim {
    HomeSim::from_save(rules, save, None).unwrap_or_else(|e| panic!("{e}"))
}

fn ask_about_weather() -> HomeAction {
    HomeAction::Assign {
        bench: BenchId(0),
        job: JobChoice::AskQuestion {
            tag: "weather".into(),
        },
    }
}

fn rules_without_storm_salt() -> HomeData {
    rules_with(|rules| {
        rules.tree.retain(|entry| entry.id != "PLA-2d");
        let topics = &mut rules.jobs.research.topics;
        topics.retain(|topic| topic.discovery != "PLA-2d");
    })
}

/// Long Count proved and People filed at the dusk of day 10, before the rival answers.
fn filed_on_day_10() -> HomeSim {
    let mut sim = testkit::home();
    testkit::start_day1(&mut sim);
    testkit::run_to_tick(&mut sim, dusk_of(10) + 1);
    act_accepted(&mut sim, HomeAction::FileTender { area: Area::People });
    sim
}

/// Day 16 under a 30-day covenant for People, with Open Almanac set.
fn covenant_on_day_16() -> HomeSim {
    let mut sim = testkit::home();
    let won = testkit::carried(Faction::Tidewardens);
    testkit::to_covenant(&mut sim, Area::People, won);
    sim
}

/// The card of the event of day 19, the Proof Hall's, holds the clock.
fn proof_hall_card_open() -> HomeSim {
    let mut sim = covenant_on_day_16();
    testkit::run_to_tick(&mut sim, dawn_of(19) + 1);
    assert!(sim.blocked());
    sim
}

/// Day 20, the Proof Hall's card answered with "pay".
fn proof_hall_answered() -> HomeSim {
    let mut sim = proof_hall_card_open();
    testkit::run_quietly_to_tick(&mut sim, dawn_of(20) + 1);
    sim
}

/// Plays a Month that stands before the dusk of day 10 to its close, and closes it.
fn play_from_the_proof_to_the_close(sim: &mut HomeSim) {
    testkit::run_to_tick(sim, dusk_of(10) + 1);
    act_accepted(sim, HomeAction::FileTender { area: Area::People });
    run_to_block(sim, TICKS_PER_DAY * 5);
    act_accepted(sim, HomeAction::GoToWeighing);
    run_to_block(sim, TICKS_PER_DAY);
    let won = testkit::carried(Faction::Tidewardens);
    act_accepted(sim, HomeAction::RecordWeighing(won));
    act_accepted(sim, HomeAction::Dismiss(Prompt::Say));
    testkit::run_to_close(sim);
    act_accepted(sim, HomeAction::CloseMonth);
}

#[test]
fn a_save_made_with_other_numbers_loads_as_it_was_and_plays_to_its_close() {
    let mut sim = testkit::home();
    testkit::start_day1(&mut sim);
    act_accepted(&mut sim, HomeAction::PlaceShelf { plot: PlotId(0) });
    testkit::run_to_tick(&mut sim, dawn_of(8) + 77);
    let rules = scratch_rules("other_numbers", "pays_aether: 60", "pays_aether: 75");
    let mut back = load(rules, sim.save());
    assert_eq!(
        (back.tick(), back.state_hash()),
        (sim.tick(), sim.state_hash())
    );
    play_from_the_proof_to_the_close(&mut back);
    assert!(back.ledger().closed && back.summary().is_some());
}

#[test]
fn a_save_tells_whether_it_was_made_with_other_rules() {
    let save = testkit::home().save();
    let other = rules_with(|rules| rules.shelf.aether += 1);
    assert!(!save.made_with_other_rules(&HomeData::builtin().unwrap()));
    assert!(save.made_with_other_rules(&other));
    let saved_again = load(other.clone(), save).save();
    assert!(!saved_again.made_with_other_rules(&other));
}

#[test]
fn a_running_job_keeps_its_own_length_when_the_rules_shorten_it() {
    let mut sim = testkit::home();
    testkit::start_day1(&mut sim);
    testkit::run_to_tick(&mut sim, dawn_of(8));
    let shorter = rules_with(|rules| {
        rules.jobs.mending_nets.bench_days = 4;
        rules.jobs.mending_nets.tables_bench_days = 4;
    });
    let mut back = load(shorter, sim.save());
    let nets = back.ledger().projects[&ProjectId(1)].clone();
    assert_eq!((nets.done, nets.needed), (7, 10));
    testkit::run_to_tick(&mut back, dusk_of(10));
    assert_eq!(back.ledger().nets_rounds, 0);
    testkit::act_nothing(&mut back);
    assert_eq!(back.ledger().nets_rounds, 1);
}

#[test]
fn an_event_moved_to_a_day_already_past_is_not_held() {
    let mut sim = covenant_on_day_16();
    testkit::run_to_tick(&mut sim, dawn_of(18) + 1);
    let mut back = load(rules_with_event_on("proof-hall-failure", 17), sim.save());
    testkit::run_to_close(&mut back);
    let answered = back.ledger().events_done.iter();
    assert_eq!(
        answered.map(|(id, _)| id.as_str()).collect::<Vec<_>>(),
        [
            "fever-on-a-terrace",
            "mist-net-tear",
            "lantern-bloom",
            "old-script-found"
        ]
    );
}

#[test]
fn a_discovery_the_save_does_not_know_yet_starts_as_in_a_new_month() {
    let setup = testkit::home().setup().clone();
    let old = testkit::home_with(rules_without_storm_salt(), setup, None);
    assert!(!old.ledger().discoveries.contains_key("PLA-2d"));
    let back = load(HomeData::builtin().unwrap(), old.save());
    assert_eq!(back.ledger(), testkit::home().ledger());
}

#[test]
fn a_save_is_refused_naming_the_discovery_the_rules_lost() {
    assert_eq!(
        refusal(rules_without_storm_salt(), testkit::home().save()),
        "the save holds discovery PLA-2d, which this game does not have"
    );
}

#[test]
fn a_save_is_refused_naming_the_use_the_rules_lost() {
    let mut sim = covenant_on_day_16();
    let ready_fallow_trim = HomeAction::Assign {
        bench: BenchId(0),
        job: JobChoice::ReadyUse {
            use_id: "PLA-2c.Planet".into(),
        },
    };
    act_accepted(&mut sim, ready_fallow_trim);
    // Built by the Say, being readied on Bench 1, and named by the rival's Tender alone.
    for use_id in ["PLA-2c.People", "PLA-2c.Planet", "PLA-2c.Science"] {
        assert_eq!(
            refusal(rules_without_use(use_id), sim.save()),
            format!("the save holds use {use_id}, which this game does not have")
        );
    }
}

#[test]
fn a_save_is_refused_naming_the_event_the_rules_lost() {
    for sim in [proof_hall_card_open(), proof_hall_answered()] {
        let rules = rules_with(|rules| rules.events.retain(|e| e.id != "proof-hall-failure"));
        assert_eq!(
            refusal(rules, sim.save()),
            "the save holds event proof-hall-failure, which this game does not have"
        );
    }
}

#[test]
fn a_save_is_refused_naming_the_choice_the_rules_lost() {
    let rules = rules_with(|rules| {
        let choices = &mut event_of(rules, "proof-hall-failure").choices;
        choices.retain(|choice| choice.id != "pay");
    });
    assert_eq!(
        refusal(rules, proof_hall_answered().save()),
        "the save holds choice pay of event proof-hall-failure, which this game does not have"
    );
}

#[test]
fn a_save_is_refused_naming_the_mark_the_rules_lost() {
    let rules = rules_with(|rules| rules.mark.slice_marks.clear());
    assert_eq!(
        refusal(rules, covenant_on_day_16().save()),
        "the save holds Mark Open Almanac, which this game does not have"
    );
}

#[test]
fn a_save_is_refused_naming_the_question_tag_the_rules_lost() {
    let setup = testkit::home().setup().clone();
    let builtin = HomeData::builtin().unwrap();
    let mut sim = testkit::home_with(builtin, setup, Some(test_pack()));
    let won = testkit::carried(Faction::Tidewardens);
    testkit::to_covenant(&mut sim, Area::People, won);
    act_accepted(&mut sim, ask_about_weather());
    let rules = rules_with(|rules| rules.jobs.question.tags.retain(|tag| tag != "weather"));
    let error = HomeSim::from_save(rules, sim.save(), Some(test_pack())).err();
    assert_eq!(
        error.expect("the save is refused").message,
        "the save holds question tag weather, which this game does not have"
    );
}

#[test]
fn a_save_is_refused_naming_the_plot_beyond_the_rules() {
    let mut sim = testkit::home();
    testkit::dismiss_start_card(&mut sim);
    act_accepted(&mut sim, HomeAction::PlaceShelf { plot: PlotId(1) });
    assert_eq!(
        refusal(rules_with(|rules| rules.shelf.plots = 1), sim.save()),
        "the save holds Plot 2, which this game does not have"
    );
}

#[test]
fn a_save_is_refused_naming_the_bench_beyond_the_rules() {
    let mut sim = testkit::home();
    testkit::start_day1(&mut sim);
    let rules = rules_with(|rules| rules.jobs.hall_jobs.truncate(1));
    assert_eq!(
        refusal(rules, sim.save()),
        "the save holds Bench 2, which this game does not have"
    );
}

#[test]
fn a_save_is_refused_when_an_answered_event_would_come_again() {
    assert_eq!(
        refusal(
            rules_with_event_on("proof-hall-failure", 22),
            proof_hall_answered().save()
        ),
        "the save has answered event proof-hall-failure, and this game holds it again on day 22"
    );
}

#[test]
fn a_save_is_refused_when_its_open_event_has_another_day() {
    for day in [17, 22] {
        assert_eq!(
            refusal(
                rules_with_event_on("proof-hall-failure", day),
                proof_hall_card_open().save()
            ),
            format!(
                "the save has event proof-hall-failure open on day 19, and this game holds it on day {day}"
            )
        );
    }
}

fn card_of(event: &str) -> Prompt {
    Prompt::Event { id: event.into() }
}

#[test]
fn an_event_off_its_day_is_refused_under_the_saves_own_rules_too() {
    let builtin = || HomeData::builtin().unwrap();
    for (event, refused) in [
        ("lantern-bloom", "holds it on day 38"),
        ("cutter-race", "does not hold it this Month"),
    ] {
        let mut save = proof_hall_answered().save();
        save.state.ledger.prompts.push(card_of(event));
        assert_eq!(
            refusal(builtin(), save),
            format!("the save has event {event} open on day 20, and this game {refused}")
        );
    }

    let mut save = proof_hall_answered().save();
    let answered = ("lantern-bloom".to_owned(), "pass".to_owned());
    save.state.ledger.events_done.push(answered);
    assert_eq!(
        refusal(builtin(), save),
        "the save has answered event lantern-bloom, and this game holds it again on day 38"
    );
}

#[test]
fn a_save_is_refused_when_its_day_is_past_the_close() {
    let rules = rules_with(|rules| rules.clock.month_days = 19);
    assert_eq!(
        refusal(rules, proof_hall_answered().save()),
        "the save is on day 20, and this game's Month ends on day 19"
    );
}

#[test]
fn a_month_waiting_at_its_close_still_closes_when_the_rules_moved_its_days() {
    let mut sim = covenant_on_day_16();
    testkit::run_to_close(&mut sim);
    let rules = rules_with(|rules| {
        rules.clock.month_days = 60;
        move_event(rules, "old-script-found", 50);
    });
    let mut back = load(rules, sim.save());
    act_accepted(&mut back, HomeAction::CloseMonth);
    assert!(back.ledger().closed);
}

#[test]
fn a_save_is_refused_when_its_weighing_has_another_day() {
    let mut sim = filed_on_day_10();
    testkit::run_to_tick(&mut sim, dawn_of(12));
    let rules = rules_with(|rules| rules.tender.weighing_day = 18);
    assert_eq!(
        refusal(rules, sim.save()),
        "the save has its Weighing on day 15, and this game has it on day 18"
    );
}

#[test]
fn a_save_is_refused_when_its_tender_can_no_longer_be_weighed() {
    let rules = rules_with(|rules| rules.tender.weighing_day = 10);
    assert_eq!(
        refusal(rules, filed_on_day_10().save()),
        "the save has a Tender unanswered on day 10, too late for this game's Weighing on day 10"
    );
}

#[test]
fn a_save_is_refused_when_the_month_no_longer_researches_its_discovery() {
    let mut sim = testkit::home();
    testkit::start_day1(&mut sim);
    let rules = rules_with(|rules| {
        let topics = &mut rules.jobs.research.topics;
        topics.retain(|topic| topic.discovery != "PLA-2c");
    });
    assert_eq!(
        refusal(rules, sim.save()),
        "the save has worked on discovery PLA-2c, which this game's Month does not research"
    );
}

/// The real two-topic Month before layout 10 had neither Trial choices nor a bid on its second use.
#[test]
fn a_layout_9_save_keeps_the_second_use_and_does_not_invent_a_bid() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/saves_layout9/two_topics_test_pack.ron");
    let builtin = HomeData::builtin().unwrap();
    let save = read_save(&path).unwrap();
    assert!(save.made_with_other_rules(&builtin));
    let sim = HomeSim::from_save(builtin, save, Some(pack_of(&path)))
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let ledger = sim.ledger();
    for topic in ["PLA-2c", "PLA-2d"] {
        assert_eq!(
            af_home::trial::manner_of(ledger, topic),
            af_home::ledger::TrialManner::Closed
        );
    }
    let [say] = ledger.quiet_says.as_slice() else {
        panic!("layout 9 recorded one quiet use")
    };
    assert_eq!(say.discovery, "PLA-2d");
    assert_eq!((say.area, say.day), (Area::War, 21));
    assert_eq!(say.use_id, "PLA-2d.War");
    assert_eq!(say.bid, None);
    assert!(!say.refuses_the_bid());
}

/// The staged saves as layout 8 wrote them, copied before the rules of the second topic.
#[test]
fn a_layout_8_save_opens() {
    let saves = layout_8_folder();
    let builtin = HomeData::builtin().unwrap();
    let mut opened = 0;
    for file in std::fs::read_dir(saves).unwrap() {
        let path = file.unwrap().path();
        let save = read_save(&path).unwrap();
        assert!(save.made_with_other_rules(&builtin), "{}", path.display());
        let sim = HomeSim::from_save(builtin.clone(), save, Some(pack_of(&path)))
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(sim.ledger().quiet_says.is_empty(), "{}", path.display());
        opened += 1;
    }
    assert_eq!(opened, 9);
}

/// The days the rest of the Month opens its event cards on, each card answered quietly.
fn event_days_to_the_close(sim: &mut HomeSim) -> Vec<(Day, String)> {
    let mut opened = vec![];
    let close = dawn_of(sim.data().clock.month_days + 1);
    while sim.tick() <= close {
        testkit::act_nothing(sim);
        opened.extend(sim.events().iter().filter_map(|event| match event {
            HomeEvent::EventOpened { id } => Some((sim.ledger().day, id.clone())),
            _ => None,
        }));
        testkit::answer_quietly(sim);
    }
    opened
}

#[test]
fn a_save_from_before_the_next_month_opens_as_a_first_month_on_its_old_event_days() {
    let mut sim = opened_layout_8("events_fever_eve");
    assert_eq!(sim.setup().carried, CarriedOver::default());
    assert_eq!(
        event_days_to_the_close(&mut sim),
        [
            (24, "fever-on-a-terrace".to_owned()),
            (30, "mist-net-tear".to_owned()),
            (38, "lantern-bloom".to_owned()),
            (42, "old-script-found".to_owned()),
        ]
    );
}

#[test]
fn a_save_from_before_the_next_month_opens_with_its_event_card_open() {
    let name = "events_fever_eve";
    let mut sim = opened_layout_8(name);
    while !sim.blocked() {
        testkit::act_nothing(&mut sim);
    }
    let mut sim = reopened_as_layout_8(name, &sim);
    let fever = "fever-on-a-terrace".to_owned();
    assert_eq!(sim.ledger().prompts, [Prompt::Event { id: fever }]);
    testkit::answer_quietly(&mut sim).expect("the fever's card is open");
    let later = event_days_to_the_close(&mut sim);
    let later: Vec<Day> = later.into_iter().map(|(day, _)| day).collect();
    assert_eq!(later, [30, 38, 42]);
}

#[test]
fn a_closed_save_from_before_the_next_month_hands_on_what_it_proved_and_built() {
    let name = "free_use_d46";
    let mut sim = opened_layout_8(name);
    act_accepted(&mut sim, HomeAction::CloseMonth);
    let sim = reopened_as_layout_8(name, &sim);
    let carried = sim.carried_over().expect("a closed Month");
    assert_eq!(carried.month.get(), 2);
    assert_eq!(carried.findings, BTreeSet::from(["PLA-2c".to_owned()]));
    let built = sim.ledger().built.iter();
    let built: Vec<_> = built.map(|built| (&built.use_id, built.from)).collect();
    let uses = carried.uses.iter();
    let uses: Vec<_> = uses.map(|built| (&built.use_id, built.from)).collect();
    assert!(!uses.is_empty());
    assert_eq!(uses, built);
}

fn layout_8_folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/saves_layout8")
}

fn layout_8_file(name: &str) -> PathBuf {
    layout_8_folder().join(format!("{name}.ron"))
}

/// The staged save `name` of layout 8, opened under today's rules on its own pack.
fn opened_layout_8(name: &str) -> HomeSim {
    let path = layout_8_file(name);
    let builtin = HomeData::builtin().unwrap();
    let save = read_save(&path).unwrap();
    HomeSim::from_save(builtin, save, Some(pack_of(&path))).unwrap_or_else(|e| panic!("{e}"))
}

/// `sim`, played on from the layout 8 save `name`, saved under that layout's rules and opened
/// again, as a player's own layout 8 save would be.
fn reopened_as_layout_8(name: &str, sim: &HomeSim) -> HomeSim {
    let mut save = sim.save();
    save.data_hash = read_save(&layout_8_file(name)).unwrap().data_hash;
    let builtin = HomeData::builtin().unwrap();
    assert!(save.made_with_other_rules(&builtin));
    HomeSim::from_save(builtin, save, sim.pack().cloned()).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn a_layout_8_save_with_its_tender_card_open_files_and_goes_on() {
    let name = "board_day8";
    let mut sim = opened_layout_8(name);
    testkit::run_to_tick(&mut sim, dusk_of(10) + 1);
    let mut sim = reopened_as_layout_8(name, &sim);
    assert_eq!(sim.ledger().prompts, [Prompt::Tender]);
    act_accepted(
        &mut sim,
        HomeAction::FileTender {
            area: Area::Science,
        },
    );
    testkit::run_to_tick(&mut sim, dawn_of(14) + 1);
    let weighing = sim.ledger().weighing.as_ref().expect("the rival answered");
    assert_eq!(
        (
            weighing.day,
            weighing.tenders[0].area,
            weighing.tenders[1].area
        ),
        (15, Area::Science, Area::People)
    );
    assert_eq!(sim.ledger().discoveries["PLA-2c"], DiscoveryState::Docketed);
    assert!(sim.ledger().prompts.is_empty());
}

#[test]
fn a_layout_8_save_with_a_running_question_works_it_on() {
    let name = "say_people_win_test_pack";
    let mut sim = opened_layout_8(name);
    act_accepted(&mut sim, HomeAction::Dismiss(Prompt::Say));
    act_accepted(&mut sim, ask_about_weather());
    let mut sim = reopened_as_layout_8(name, &sim);
    testkit::run_quietly_to_tick(&mut sim, dawn_of(22) + 1);
    let ledger = sim.ledger();
    let question = ledger.question.as_ref().expect("the question was asked");
    assert!(!question.leads.is_empty() && !question.proved);
    assert_eq!(ledger.projects[&question.project].done, 6); // the dusks of days 16 to 21
    assert!(ledger.quiet_says.is_empty() && !sim.blocked());
}

#[test]
fn a_layout_8_save_with_a_finding_proved_after_day_15_is_settled_quietly() {
    let name = "board_day8";
    let mut sim = opened_layout_8(name);
    // Long Count stands three bench-days short of its proof.
    act_accepted(&mut sim, HomeAction::Stop { bench: BenchId(0) });
    testkit::run_to_tick(&mut sim, dawn_of(16) + 1);
    let resume = HomeAction::Assign {
        bench: BenchId(0),
        job: JobChoice::Research {
            discovery: "PLA-2c".into(),
        },
    };
    act_accepted(&mut sim, resume);
    testkit::run_to_tick(&mut sim, dusk_of(18) + 1);
    let mut sim = reopened_as_layout_8(name, &sim);
    assert_eq!(sim.ledger().discoveries["PLA-2c"], DiscoveryState::Proved);
    assert!(sim.ledger().prompts.is_empty());

    testkit::run_to_tick(&mut sim, dawn_of(19) + 1);
    let card = Prompt::QuietSay {
        discovery: "PLA-2c".into(),
    };
    assert!(sim.ledger().prompts.contains(&card));
    let name_the_people = HomeAction::NameQuietArea { area: Area::People };
    act_accepted(&mut sim, name_the_people);
    testkit::run_quietly_to_tick(&mut sim, dawn_of(22) + 1);
    let ledger = sim.ledger();
    assert_eq!(ledger.discoveries["PLA-2c"], DiscoveryState::Covenanted);
    assert_eq!(ledger.quiet_says.len(), 1);
    assert_eq!(ledger.quiet_says[0].day, 19);
    assert!(!sim.blocked());
}

/// The pack a staged save was made with, told by its name.
fn pack_of(save: &Path) -> SlicePack {
    let name = save.file_stem().and_then(|stem| stem.to_str()).unwrap();
    if name.ends_with("_test_pack") {
        test_pack()
    } else {
        builtin_slice().unwrap()
    }
}

#[test]
fn a_save_on_another_pack_is_refused_whatever_its_rules() {
    let rules = rules_with(|rules| rules.shelf.aether += 1);
    let error = HomeSim::from_save(rules, testkit::home().save(), Some(test_pack())).err();
    assert_eq!(
        error.expect("the save is refused").message,
        format!(
            "save was made with pack none, the installed pack is {}",
            test_pack().pack.content_hash
        )
    );
}

/// A log starts a new Month and never passes through `from_save`: other data still shows in its
/// header and in its hash lines.
#[test]
fn a_golden_log_on_other_data_still_differs_from_its_recording() {
    let fixture = |name: &str| {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        std::fs::read_to_string(fixtures.join(name)).unwrap()
    };
    let log = HomeLog::from_text(&fixture("home_clock_days.log")).unwrap();
    let (_, recorded) = read_fixture(&fixture("home_clock_days.hashes")).unwrap();
    let builtin = HomeData::builtin().unwrap();
    let other = rules_with(|rules| rules.start.aether += 1);
    assert_eq!(log.data_hash, builtin.hash());
    assert_ne!(log.data_hash, other.hash());
    assert_eq!(run_log(builtin, None, &log, 720), recorded);
    assert_ne!(run_log(other, None, &log, 720), recorded);
}

/// A home on day 8 with a page for each day it has lived.
fn day_8_with_its_book() -> HomeSim {
    let mut sim = testkit::home();
    testkit::start_day1(&mut sim);
    testkit::run_to_tick(&mut sim, dawn_of(8) + 1);
    assert_eq!(sim.day_book().pages().len(), 8);
    sim
}

/// The save of `sim` with the day book that `text` writes.
fn save_with_book(sim: &HomeSim, text: &str) -> SaveFile {
    SaveFile {
        day_book: ron::from_str(text).unwrap(),
        ..sim.save()
    }
}

/// A book of day 8 whose third line builds a use that the state of the save does not name.
fn save_that_names_a_use_in_its_book_alone(sim: &HomeSim) -> SaveFile {
    let purse = sim.ledger().aether;
    let built = r#"(fact:UseBuilt(use_id:"PLA-2c.People",from:Say))"#;
    let lines = format!("(fact:LampOut),(fact:EchoFired),{built}");
    save_with_book(
        sim,
        &format!("(pages:[(day:8,purse:{purse},lines:[{lines}])])"),
    )
}

/// `loaded` stands where `sim` does, and its book has no more than the page of day 8, still empty.
fn assert_only_the_book_is_new(loaded: &HomeSim, sim: &HomeSim) {
    assert_eq!(loaded.state_hash(), sim.state_hash());
    let pages = loaded.day_book().pages();
    assert_eq!(pages.len(), 1);
    assert_eq!((pages[0].day, pages[0].lines.len()), (8, 0));
    assert_eq!(pages[0].purse, sim.ledger().aether);
}

#[test]
fn a_save_keeps_the_day_book_and_loads_it_as_it_was() {
    let sim = day_8_with_its_book();
    let back = reload(&sim, &scratch("day_book"));
    assert_eq!(back.day_book(), sim.day_book());
    assert_eq!(back.refused_day_book(), None);
    assert_eq!(back.state_hash(), sim.state_hash());
}

#[test]
fn a_save_without_a_day_book_begins_one_today() {
    let sim = day_8_with_its_book();
    let old = SaveFile {
        day_book: DayBook::default(),
        ..sim.save()
    };
    let text = save_text(&old);
    assert!(!text.contains("day_book"), "{text}");
    let loaded = load(HomeData::builtin().unwrap(), ron::from_str(&text).unwrap());
    assert_only_the_book_is_new(&loaded, &sim);
    assert_eq!(loaded.refused_day_book(), None);
}

#[test]
fn a_day_book_that_does_not_fit_costs_the_list_of_past_days_and_not_the_month() {
    let sim = day_8_with_its_book();
    let purse = sim.ledger().aether;
    let another_purse = format!("(pages:[(day:8,purse:{},lines:[])])", purse + 1);
    let loaded = load(
        HomeData::builtin().unwrap(),
        save_with_book(&sim, &another_purse),
    );
    assert_only_the_book_is_new(&loaded, &sim);
    let refused = loaded.refused_day_book().expect("the book was refused");
    assert_eq!(
        refused.to_string(),
        format!(
            "the day book ends day 8 with {} sixtieths of Aether in the purse, and the save has {purse}",
            purse + 1
        )
    );
    // The next save holds a book that fits.
    let again = load(HomeData::builtin().unwrap(), loaded.save());
    assert_eq!(again.refused_day_book(), None);
    assert_eq!(again.day_book(), loaded.day_book());
}

#[test]
fn an_update_that_drops_a_name_of_the_day_book_alone_does_not_cost_the_month() {
    let sim = day_8_with_its_book();
    let save = save_that_names_a_use_in_its_book_alone(&sim);
    let before = load(HomeData::builtin().unwrap(), save.clone());
    assert_eq!(before.refused_day_book(), None);
    assert_eq!(before.day_book(), &save.day_book);

    let updated = load(rules_without_use("PLA-2c.People"), save);
    assert_only_the_book_is_new(&updated, &sim);
    let refused = updated.refused_day_book().expect("the book was refused");
    assert_eq!(
        refused.to_string(),
        "the day book names, at line 3 of day 8, use PLA-2c.People, which this game does not have"
    );
}

#[test]
fn a_month_that_does_not_fit_is_refused_whatever_its_day_book_is() {
    let sim = covenant_on_day_16();
    let misfit = save_with_book(&sim, "(pages:[(day:44,purse:0,lines:[])])");
    for save in [sim.save(), misfit] {
        assert_eq!(
            refusal(rules_without_use("PLA-2c.People"), save),
            "the save holds use PLA-2c.People, which this game does not have"
        );
    }
}

#[test]
fn a_save_whose_day_book_cannot_be_parsed_cannot_be_read() {
    let path = scratch("unparsed_day_book").join("save.ron");
    write_save(&path, &day_8_with_its_book().save()).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("fact: Income("), "{text}");
    std::fs::write(&path, text.replacen("fact: Income(", "fact: Incomes(", 1)).unwrap();
    let e = read_save(&path).unwrap_err();
    assert!(e.contains(&path.display().to_string()), "{e}");
}
