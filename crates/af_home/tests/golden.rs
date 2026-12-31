use af_cards::{pack::SlicePack, testkit::test_pack, use_row::Area};
use af_home::{
    command::{HomeAction, HomeCommand, HomeEvent, HomeRefusal, Prompt},
    data::HomeData,
    ids::{BenchId, PlotId, ProjectId},
    jobs::JobChoice,
    ledger::{DiscoveryState, Job},
    sim::{HomeSetup, HomeSim},
    testkit::{SAY_FIXTURE_UNTIL, report},
    time::{Day, DayPhase, HomeTick, TICKS_PER_DAY, dawn_of, dusk_of},
    trace::{
        HOME_LAYOUT_VERSION, HomeLog, home_hashes_text, pack_for_log, replay_steps, run_log,
        run_to_block,
    },
    weighing::WeighingReport,
};
use af_sim::fixed::{Aether60, aether};
use af_sim::ids::Faction;
use af_sim::outcome::EndReason;
use af_sim::trace::{assert_lines_match, print_recording, read_fixture};
use std::{fs, path::Path};

const UNTIL: HomeTick = 720;
fn home_clock_days_log() -> HomeLog {
    let mut log = HomeLog::new(
        HomeData::builtin().unwrap().hash(),
        None,
        HomeSetup::first_month(1),
    );
    log.push(HomeCommand {
        tick: 1,
        action: HomeAction::Dismiss(Prompt::StartCard),
    });
    log
}
fn replay(log: &HomeLog) -> Vec<String> {
    run_log(HomeData::builtin().unwrap(), None, log, UNTIL)
}
fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "{}: {e}. Record the home fixtures with the ignored recording tests",
            path.display()
        )
    })
}
#[test]
#[ignore = "prints the home_clock_days recording"]
fn record_home_clock_days() {
    let log = home_clock_days_log();
    print_fixture("home_clock_days", &log, &replay(&log));
}
fn print_fixture(name: &str, log: &HomeLog, lines: &[String]) {
    for (ext, text) in [("log", log.to_text()), ("hashes", home_hashes_text(lines))] {
        print_recording(
            &format!("{name}.{ext}"),
            &text.lines().map(String::from).collect::<Vec<_>>(),
        );
    }
}
#[test]
fn home_clock_days_replays_to_its_recorded_hashes() {
    let log = HomeLog::from_text(&fixture("home_clock_days.log")).unwrap();
    assert_eq!(log, home_clock_days_log());
    let (layout, lines) = read_fixture(&fixture("home_clock_days.hashes")).unwrap();
    assert_eq!(
        layout, HOME_LAYOUT_VERSION,
        "home state layout changed: run `af-headless home-rerecord --all` in its own commit"
    );
    assert_eq!(lines.len(), 12);
    assert_lines_match(&lines, &replay(&log));
}
#[test]
fn replaying_home_clock_days_twice_gives_the_same_lines() {
    let log = home_clock_days_log();
    assert_eq!(replay(&log), replay(&log));
}
#[test]
fn home_clock_days_begins_three_days_at_ticks_0_240_480() {
    use HomeEvent::{DayBegan, PromptOpened};
    let log = home_clock_days_log();
    let mut sim = HomeSim::new(HomeData::builtin().unwrap(), &log.setup, None).unwrap();
    let mut events = vec![];
    for tick in 0..UNTIL {
        assert_eq!(sim.tick(), tick);
        sim.step(log.for_tick(tick));
        events.extend(sim.events().iter().cloned().map(|e| (tick, e)));
    }
    assert_eq!(
        events,
        [
            (0, DayBegan { day: 1 }),
            (0, PromptOpened(Prompt::StartCard)),
            (
                180,
                HomeEvent::Dusk {
                    banked: af_sim::fixed::aether(15)
                }
            ),
            (
                180,
                HomeEvent::BenchDay {
                    bench: BenchId(1),
                    project: ProjectId(1)
                }
            ),
            (240, DayBegan { day: 2 }),
            (
                420,
                HomeEvent::Dusk {
                    banked: af_sim::fixed::aether(15)
                }
            ),
            (
                420,
                HomeEvent::BenchDay {
                    bench: BenchId(1),
                    project: ProjectId(1)
                }
            ),
            (480, DayBegan { day: 3 }),
            (
                660,
                HomeEvent::Dusk {
                    banked: af_sim::fixed::aether(15)
                }
            ),
            (
                660,
                HomeEvent::BenchDay {
                    bench: BenchId(1),
                    project: ProjectId(1)
                }
            )
        ]
    );
    assert_eq!(
        (sim.tick(), sim.day(), sim.ledger().day, sim.phase()),
        (720, 4, 3, DayPhase::Dawn)
    );
    assert!(sim.ledger().prompts.is_empty());
}

#[test]
fn long_count_day10_proves_at_tick_2340_with_the_nets() {
    let (sim, events) = workbench_events(&long_count_day10_log());
    assert_eq!(
        events,
        [
            (
                960,
                HomeEvent::TrialHeld {
                    project: ProjectId(2)
                }
            ),
            (
                2340,
                HomeEvent::ProjectDone {
                    project: ProjectId(1),
                    job: Job::MendingNets
                }
            ),
            (
                2340,
                HomeEvent::ProjectDone {
                    project: ProjectId(2),
                    job: Job::Research {
                        discovery: "PLA-2c".into()
                    }
                }
            ),
        ]
    );
    let l = sim.ledger();
    assert_eq!(l.aether, aether(410));
    assert_eq!(l.discoveries["PLA-2c"], DiscoveryState::Proved);
    assert_eq!(l.nets_rounds, 1);
    assert_eq!(l.benches[1].project, Some(ProjectId(3)));
    assert_eq!(l.projects[&ProjectId(3)].done, 0);
}
#[test]
fn shelves_and_nets_build_both_shelves_and_pay_the_nets() {
    let (sim, events) = workbench_events(&shelves_and_nets_log());
    assert_eq!(
        events,
        [
            (1, HomeEvent::ShelfPlaced { plot: PlotId(0) }),
            (960, HomeEvent::ShelfBuilt { plot: PlotId(0) }),
            (1300, HomeEvent::ShelfPlaced { plot: PlotId(1) }),
            // Both plots are now occupied. NoPlotLeft precedes PlotTaken.
            (
                1300,
                HomeEvent::Refused {
                    reason: HomeRefusal::NoPlotLeft
                }
            ),
            (2160, HomeEvent::ShelfBuilt { plot: PlotId(1) }),
            (
                2340,
                HomeEvent::ProjectDone {
                    project: ProjectId(1),
                    job: Job::MendingNets
                }
            ),
        ]
    );
    let l = sim.ledger();
    assert_eq!(l.aether, aether(430));
    assert_eq!(l.discoveries["PLA-2c"], DiscoveryState::Open);
    assert_eq!(l.shelves.len(), 2);
    assert!(l.shelves.iter().all(|s| s.built));
}
#[test]
fn long_count_day10_matches_its_hashes() {
    check_workbench_fixture("long_count_day10", long_count_day10_log());
}
#[test]
fn shelves_and_nets_matches_its_hashes() {
    check_workbench_fixture("shelves_and_nets", shelves_and_nets_log());
}

const WORKBENCH_UNTIL: HomeTick = 2400;
fn long_count_day10_log() -> HomeLog {
    let mut log = home_clock_days_log();
    log.push(HomeCommand {
        tick: 1,
        action: assign_long_count(),
    });
    log
}
fn assign_long_count() -> HomeAction {
    HomeAction::Assign {
        bench: BenchId(0),
        job: JobChoice::Research {
            discovery: "PLA-2c".into(),
        },
    }
}
fn shelves_and_nets_log() -> HomeLog {
    let mut log = home_clock_days_log();
    for (tick, id) in [(1, 0), (1300, 1), (1300, 1)] {
        log.push(HomeCommand {
            tick,
            action: HomeAction::PlaceShelf { plot: PlotId(id) },
        });
    }
    log
}
fn workbench_events(log: &HomeLog) -> (HomeSim, Vec<(HomeTick, HomeEvent)>) {
    let mut sim = HomeSim::new(HomeData::builtin().unwrap(), &log.setup, None).unwrap();
    let mut events = vec![];
    replay_steps(&mut sim, log, WORKBENCH_UNTIL, |tick, sim| {
        for event in sim.events() {
            if matches!(
                event,
                HomeEvent::TrialHeld { .. }
                    | HomeEvent::ProjectDone { .. }
                    | HomeEvent::ShelfPlaced { .. }
                    | HomeEvent::ShelfBuilt { .. }
                    | HomeEvent::Refused { .. }
            ) {
                events.push((tick, event.clone()));
            }
        }
    });
    assert_eq!(sim.tick(), WORKBENCH_UNTIL);
    (sim, events)
}
fn check_workbench_fixture(name: &str, expected: HomeLog) {
    let log = HomeLog::from_text(&fixture(&format!("{name}.log"))).unwrap();
    assert_eq!(log, expected);
    let (layout, lines) = read_fixture(&fixture(&format!("{name}.hashes"))).unwrap();
    assert_eq!(layout, HOME_LAYOUT_VERSION);
    assert_eq!(lines.len(), 40);
    assert_lines_match(
        &lines,
        &run_log(HomeData::builtin().unwrap(), None, &log, WORKBENCH_UNTIL),
    );
}
#[test]
#[ignore = "prints the two workbench recordings"]
fn record_m10_fixtures() {
    for (name, log) in [
        ("long_count_day10", long_count_day10_log()),
        ("shelves_and_nets", shelves_and_nets_log()),
    ] {
        let lines = run_log(HomeData::builtin().unwrap(), None, &log, WORKBENCH_UNTIL);
        assert_eq!(lines.len(), 40);
        print_fixture(name, &log, &lines);
    }
}

const TENDER_AREAS: [Area; 3] = [Area::People, Area::Planet, Area::Science];
const TENDER_HASH_LINES: usize = 60;
/// The dawn of day 16, where the Weighing gate holds the clock.
fn gate_tick() -> HomeTick {
    dawn_of(16)
}
fn tender_fixture(area: Area) -> String {
    let area = match area {
        Area::People => "people",
        Area::Planet => "planet",
        Area::Science => "science",
        other => panic!("{other:?} is not a Tender area of the slice"),
    };
    format!("tender_each_area_{area}")
}
fn tender_fixture_log(area: Area) -> HomeLog {
    HomeLog::from_text(&fixture(&format!("{}.log", tender_fixture(area)))).unwrap()
}

/// A home played by commands, each one kept in the log at the tick it was played.
struct Recorder {
    sim: HomeSim,
    log: HomeLog,
    /// The purse at each day it was noted.
    purses: Vec<(Day, Aether60)>,
}
impl Recorder {
    fn new() -> Self {
        Self::on(None)
    }
    fn on(pack: Option<SlicePack>) -> Self {
        let data = HomeData::builtin().unwrap();
        let setup = HomeSetup::first_month(1);
        let pack_hash = pack.as_ref().map(|pack| pack.pack.content_hash.clone());
        let log = HomeLog::new(data.hash(), pack_hash, setup);
        let sim = HomeSim::new(data, &log.setup, pack).unwrap();
        Self {
            sim,
            log,
            purses: vec![],
        }
    }
    /// Plays `actions` at the current tick and keeps them; none may be refused.
    fn act(&mut self, actions: &[HomeAction]) {
        let tick = self.sim.tick();
        let commands: Vec<HomeCommand> = actions
            .iter()
            .map(|action| HomeCommand {
                tick,
                action: action.clone(),
            })
            .collect();
        self.sim.step(&commands);
        let refused = self
            .sim
            .events()
            .iter()
            .find(|event| matches!(event, HomeEvent::Refused { .. }));
        assert_eq!(refused, None, "{actions:?} at tick {tick}");
        for command in commands {
            self.log.push(command);
        }
    }
    fn run_to_tick(&mut self, tick: HomeTick) {
        while self.sim.tick() < tick {
            assert!(!self.sim.blocked(), "blocked at tick {}", self.sim.tick());
            self.sim.step(&[]);
        }
    }
    fn note_purse(&mut self) {
        self.purses.push((self.sim.day(), self.sim.ledger().aether));
    }
    /// Runs the dawn step of `day`, plays `actions` then and notes the purse.
    fn at_dawn(&mut self, day: Day, actions: &[HomeAction]) {
        self.run_to_tick(dawn_of(day) + 1);
        self.act(actions);
        self.note_purse();
    }
}

/// The commands of `testkit::to_gate`: Long Count proved and `area` filed at the dusk of
/// day 10, the Call answered on day 15 and the clock held at the gate on the dawn of day 16.
fn tender_log(area: Area) -> HomeLog {
    let mut home = Recorder::new();
    home.run_to_tick(1);
    home.act(&[HomeAction::Dismiss(Prompt::StartCard), assign_long_count()]);
    home.run_to_tick(dusk_of(10) + 1);
    home.act(&[HomeAction::FileTender { area }]);
    run_to_block(&mut home.sim, TICKS_PER_DAY * 5);
    home.act(&[HomeAction::GoToWeighing]);
    run_to_block(&mut home.sim, TICKS_PER_DAY);
    assert_eq!(
        home.sim.ledger().prompts,
        [Prompt::AwaitResult],
        "not at the gate"
    );
    home.log
}
/// Each step's events with the tick it started from, through the held step at the gate.
fn tender_events(log: &HomeLog) -> (HomeSim, Vec<(HomeTick, HomeEvent)>) {
    let mut sim = HomeSim::new(HomeData::builtin().unwrap(), &log.setup, None).unwrap();
    let mut events = vec![];
    replay_steps(&mut sim, log, dawn_of(17), |tick, sim| {
        events.extend(sim.events().iter().cloned().map(|event| (tick, event)));
    });
    (sim, events)
}
#[test]
fn tender_each_area_reaches_the_gate_with_its_tenders() {
    use HomeEvent::{Called, PromptOpened, TenderFiled};
    let rivals = [
        (Area::People, Area::Science),
        (Area::Planet, Area::People),
        (Area::Science, Area::People),
    ];
    for (area, rival) in rivals {
        let (sim, events) = tender_events(&tender_fixture_log(area));
        let expected = [
            (
                2_341,
                TenderFiled {
                    faction: Faction::Tidewardens,
                    area,
                    by_keepers: false,
                },
            ),
            (
                2_400,
                TenderFiled {
                    faction: Faction::Ironcrown,
                    area: rival,
                    by_keepers: false,
                },
            ),
            (3_360, PromptOpened(Prompt::Call)),
            (3_361, Called),
            (3_600, PromptOpened(Prompt::AwaitResult)),
        ];
        for event in expected {
            assert!(events.contains(&event), "{area:?}: no {event:?}");
        }
        let l = sim.ledger();
        assert_eq!((sim.tick(), l.day, l.weighing_starts), (3_600, 15, 1));
        assert_eq!(l.discoveries["PLA-2c"], DiscoveryState::Docketed);
        // 400 - 200 + 15 x 15 dusks + 60 nets (dusk of day 10)
        assert_eq!(l.aether, aether(485));
        assert_eq!(l.prompts, [Prompt::AwaitResult]);
    }
}
#[test]
fn the_committed_tender_logs_are_what_tender_log_records() {
    for area in TENDER_AREAS {
        let committed = fixture(&format!("{}.log", tender_fixture(area)));
        assert_eq!(committed, tender_log(area).to_text(), "{area:?}");
    }
}
/// Replays the fixture `name` to `until` and compares it with its `hash_lines` hashes.
fn assert_golden(name: &str, until: HomeTick, hash_lines: usize) {
    let log = HomeLog::from_text(&fixture(&format!("{name}.log"))).unwrap();
    let (layout, lines) = read_fixture(&fixture(&format!("{name}.hashes"))).unwrap();
    assert_eq!(
        layout, HOME_LAYOUT_VERSION,
        "home state layout changed: run `af-headless home-rerecord --all` in its own commit"
    );
    assert_eq!(lines.len(), hash_lines, "{name}");
    let pack = pack_for_log(&log, Some(test_pack())).unwrap();
    assert_lines_match(
        &lines,
        &run_log(HomeData::builtin().unwrap(), pack, &log, until),
    );
}
fn recorded_months() -> Vec<String> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let files = fs::read_dir(folder).unwrap();
    let names = files.map(|file| file.unwrap().file_name().into_string().unwrap());
    names
        .filter_map(|name| Some(name.strip_suffix(".log")?.to_owned()))
        .collect()
}

/// The hash lines are of the state alone. So this holds for new data that changes nothing in the
/// first Month, before its hash stands in the headers.
#[test]
fn every_recorded_month_plays_to_its_hashes_under_the_loaded_data() {
    let names = recorded_months();
    assert_eq!(names.len(), 21);
    for name in names {
        let log = HomeLog::from_text(&fixture(&format!("{name}.log"))).unwrap();
        let (_, recorded) = read_fixture(&fixture(&format!("{name}.hashes"))).unwrap();
        let (last_tick, _) = recorded.last().unwrap().split_once(' ').unwrap();
        let pack = pack_for_log(&log, Some(test_pack())).unwrap();
        let until = last_tick.parse().unwrap();
        let played = run_log(HomeData::builtin().unwrap(), pack, &log, until);
        assert_eq!(played, recorded, "{name}");
    }
}

fn golden(area: Area) {
    assert_golden(&tender_fixture(area), gate_tick(), TENDER_HASH_LINES);
}
#[test]
fn golden_tender_each_area_people() {
    golden(Area::People);
}
#[test]
fn golden_tender_each_area_planet() {
    golden(Area::Planet);
}
#[test]
fn golden_tender_each_area_science() {
    golden(Area::Science);
}
#[test]
#[ignore = "prints the three tender_each_area recordings"]
fn record_tender_each_area() {
    for area in TENDER_AREAS {
        let log = tender_log(area);
        let lines = run_log(HomeData::builtin().unwrap(), None, &log, gate_tick());
        assert_eq!(lines.len(), TENDER_HASH_LINES);
        print_fixture(&tender_fixture(area), &log, &lines);
    }
}

/// One hash line every 60 ticks up to `SAY_FIXTURE_UNTIL` (4,140 / 60).
const SAY_HASH_LINES: usize = 69;
/// Replays a `say_*` fixture of the M13 matrix (recorded by `say_matrix::record_say_fixtures`)
/// to `SAY_FIXTURE_UNTIL` and compares it with its hashes.
fn golden_say(name: &str) {
    assert_golden(name, SAY_FIXTURE_UNTIL, SAY_HASH_LINES);
}
#[test]
fn golden_say_people_tidewardens() {
    golden_say("say_people_tidewardens");
}
#[test]
fn golden_say_people_ironcrown() {
    golden_say("say_people_ironcrown");
}
#[test]
fn golden_say_planet_tidewardens() {
    golden_say("say_planet_tidewardens");
}
#[test]
fn golden_say_planet_ironcrown() {
    golden_say("say_planet_ironcrown");
}
#[test]
fn golden_say_science_tidewardens() {
    golden_say("say_science_tidewardens");
}
#[test]
fn golden_say_science_ironcrown() {
    golden_say("say_science_ironcrown");
}
#[test]
fn golden_say_close_shorten() {
    golden_say("say_close_shorten");
}
#[test]
fn golden_say_draw() {
    golden_say("say_draw");
}
/// One hash line every 60 ticks up to the close on day 46 (10,800 / 60).
const WHOLE_MONTH_HASH_LINES: usize = 180;
/// Replays `free_use_close` (recorded by `free_use_close::record_free_use`) to the Month's close.
#[test]
fn golden_free_use_close() {
    assert_golden("free_use_close", dusk_of(46), WHOLE_MONTH_HASH_LINES);
}
/// One hash line every 60 ticks up to the dawn of day 43 (10,080 / 60).
const EVENTS_HASH_LINES: usize = 168;
/// Replays a Month recorded by `events_every_choice::record_events_every_choice`.
fn golden_events(name: &str) {
    assert_golden(name, dawn_of(43), EVENTS_HASH_LINES);
}
#[test]
fn golden_events_every_choice_a() {
    golden_events("events_every_choice_a");
}
#[test]
fn golden_events_every_choice_b() {
    golden_events("events_every_choice_b");
}
#[test]
fn golden_events_every_choice_c() {
    golden_events("events_every_choice_c");
}

/// A Month with both topics: `first` goes to the Weighing, `second` to a Quiet Say.
struct TwoTopics {
    fixture: &'static str,
    first: (&'static str, Area),
    second: (&'static str, Area),
    /// Whole Aether after the actions of each day on which the purse is read.
    purses: [(Day, i64); 14],
}

const LONG_COUNT: &str = "PLA-2c";
const STORM_SALT: &str = "PLA-2d";

/// The purses are those of `reports/two-topics/months.py`, with 150 Aether from the battle.
const TWO_TOPICS_FOUR_AIMS: TwoTopics = TwoTopics {
    fixture: "two_topics_four_aims",
    first: (LONG_COUNT, Area::People),
    second: (STORM_SALT, Area::War),
    purses: [
        (1, 200),
        (10, 410),
        (11, 210),
        (15, 270),
        (16, 435),
        (16, 435),
        (19, 459),
        (21, 365),
        (24, 379),
        (30, 467),
        (33, 581),
        (38, 671),
        (42, 788),
        (46, 920),
    ],
};

/// Weighed Salt, said at the Weighing, makes the question cost 180 instead of 200.
const STORM_SALT_FIRST: TwoTopics = TwoTopics {
    fixture: "storm_salt_first",
    first: (STORM_SALT, Area::Science),
    second: (LONG_COUNT, Area::People),
    purses: [
        (1, 200),
        (10, 410),
        (11, 210),
        (15, 270),
        (16, 435),
        (16, 435),
        (19, 450),
        (21, 370),
        (24, 384),
        (30, 472),
        (33, 586),
        (38, 676),
        (42, 793),
        (46, 925),
    ],
};

const BENCH_1: BenchId = BenchId(0);
const BENCH_2: BenchId = BenchId(1);

fn research(discovery: &str) -> HomeAction {
    HomeAction::Assign {
        bench: BENCH_1,
        job: JobChoice::Research {
            discovery: discovery.into(),
        },
    }
}

fn mend_the_nets() -> HomeAction {
    HomeAction::Assign {
        bench: BENCH_2,
        job: JobChoice::MendingNets,
    }
}

fn answer(id: &str, choice: &str) -> HomeAction {
    HomeAction::AnswerEvent {
        id: id.into(),
        choice: choice.into(),
        bench: None,
        project: None,
    }
}

/// The answer that sends Bench 2's crew.
fn send_the_crew(id: &str, choice: &str) -> HomeAction {
    HomeAction::AnswerEvent {
        id: id.into(),
        choice: choice.into(),
        bench: Some(BENCH_2),
        project: None,
    }
}

/// Carried by the Tidewardens with 150 Aether to carry home.
fn loot_report() -> WeighingReport {
    report(
        Some(Faction::Tidewardens),
        EndReason::CommandCore,
        (1050, 450),
        (3, 2),
        (2, 3),
        (150, 300),
    )
}

/// Days 1 to 11: the first topic proved and filed, the second on Bench 1.
fn research_both(home: &mut Recorder, month: &TwoTopics) {
    home.run_to_tick(1);
    home.act(&[
        HomeAction::Dismiss(Prompt::StartCard),
        research(month.first.0),
    ]);
    home.note_purse();
    home.run_to_tick(dusk_of(10) + 1);
    home.act(&[HomeAction::FileTender {
        area: month.first.1,
    }]);
    home.note_purse();
    home.at_dawn(11, &[research(month.second.0)]);
}

/// The Call of day 15 and the Weighing of day 16.
fn weigh_the_first(home: &mut Recorder) {
    run_to_block(&mut home.sim, TICKS_PER_DAY * 5);
    home.act(&[HomeAction::GoToWeighing]);
    home.note_purse();
    run_to_block(&mut home.sim, TICKS_PER_DAY);
    home.act(&[HomeAction::RecordWeighing(loot_report())]);
    home.note_purse();
    home.act(&[HomeAction::Dismiss(Prompt::Say)]);
    home.note_purse();
}

/// Days 19 and 21: the second topic settled, the question funded and one greenhouse placed.
fn settle_the_second(home: &mut Recorder, month: &TwoTopics) {
    home.at_dawn(19, &[answer("proof-hall-failure", "pay")]);
    let question = HomeAction::Assign {
        bench: BENCH_1,
        job: JobChoice::AskQuestion {
            tag: "weather".into(),
        },
    };
    let actions = [
        HomeAction::NameQuietArea {
            area: month.second.1,
        },
        question,
        HomeAction::PlaceShelf { plot: PlotId(0) },
        mend_the_nets(),
    ];
    home.at_dawn(21, &actions);
}

/// Days 24 to 46: the events paid or crewed, the nets kept busy and the Month closed.
fn see_the_month_out(home: &mut Recorder) {
    home.at_dawn(24, &[answer("fever-on-a-terrace", "courier")]);
    home.at_dawn(30, &[send_the_crew("mist-net-tear", "mend")]);
    home.at_dawn(33, &[mend_the_nets()]);
    home.at_dawn(38, &[send_the_crew("lantern-bloom", "nets")]);
    home.run_to_tick(dawn_of(42) + 1);
    let give_the_nets_two_days = HomeAction::AnswerEvent {
        id: "old-script-found".into(),
        choice: "give".into(),
        bench: None,
        project: home.sim.ledger().benches[1].project,
    };
    home.at_dawn(42, &[give_the_nets_two_days]);
    run_to_block(&mut home.sim, TICKS_PER_DAY * 5);
    home.act(&[HomeAction::CloseMonth]);
    home.note_purse();
}

fn play_two_topics(month: &TwoTopics) -> Recorder {
    let mut home = Recorder::on(Some(test_pack()));
    research_both(&mut home, month);
    weigh_the_first(&mut home);
    settle_the_second(&mut home, month);
    see_the_month_out(&mut home);
    home
}

/// The end Hearth, the end Guard and which of the four aims the closed Month met.
fn board_and_aims(home: &Recorder) -> (i32, i32, Vec<bool>) {
    let summary = home.sim.summary().expect("the Month is closed");
    let met = summary.aims.iter().map(|aim| aim.met).collect();
    (summary.end.hearth, summary.end.guard, met)
}

fn assert_purses(home: &Recorder, month: &TwoTopics) {
    let expected = month.purses.map(|(day, whole)| (day, aether(whole)));
    assert_eq!(home.purses, expected, "{}", month.fixture);
}

#[test]
fn two_topics_four_aims_meets_all_four_with_the_purses_of_the_table() {
    let home = play_two_topics(&TWO_TOPICS_FOUR_AIMS);
    assert_purses(&home, &TWO_TOPICS_FOUR_AIMS);
    assert_eq!(board_and_aims(&home), (60, 61, vec![true; 4]));
}

#[test]
fn storm_salt_first_reaches_the_purses_of_the_table_and_misses_guard() {
    let home = play_two_topics(&STORM_SALT_FIRST);
    assert_purses(&home, &STORM_SALT_FIRST);
    assert_eq!(
        board_and_aims(&home),
        (60, 59, vec![true, false, true, true])
    );
}

fn golden_two_topics(month: &TwoTopics) {
    let committed = fixture(&format!("{}.log", month.fixture));
    assert_eq!(committed, play_two_topics(month).log.to_text());
    assert_golden(month.fixture, dusk_of(46), WHOLE_MONTH_HASH_LINES);
}

#[test]
fn golden_two_topics_four_aims() {
    golden_two_topics(&TWO_TOPICS_FOUR_AIMS);
}

#[test]
fn golden_storm_salt_first() {
    golden_two_topics(&STORM_SALT_FIRST);
}

#[test]
#[ignore = "prints the two recordings with both topics"]
fn record_two_topics() {
    for month in [TWO_TOPICS_FOUR_AIMS, STORM_SALT_FIRST] {
        let log = play_two_topics(&month).log;
        let data = HomeData::builtin().unwrap();
        let lines = run_log(data, Some(test_pack()), &log, dusk_of(46));
        assert_eq!(lines.len(), WHOLE_MONTH_HASH_LINES);
        print_fixture(month.fixture, &log, &lines);
    }
}
