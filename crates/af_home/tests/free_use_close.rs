//! The fixture `free_use_close` and the staged save `free_use_d46` (M14 Task 8, HA 5.2 and 5.3):
//! their layout-independent tests and the recorder that prints them.

use af_cards::{pack::builtin_slice, use_row::Area};
use af_home::{
    command::{HomeAction, HomeCommand, HomeEvent, Prompt},
    data::HomeData,
    ids::{BenchId, PlotId},
    jobs::JobChoice,
    ledger::Job,
    measures::BuildFrom,
    save::read_save,
    sim::HomeSim,
    testkit::{
        act_logged, act_nothing, at, build, carried, close, home, refusal, replay_events,
        run_to_close, run_to_dawn, run_to_tick, to_gate_logged,
    },
    time::dusk_of,
    trace::{HomeLog, home_hashes_text, run_log},
    weighing::WeighingReport,
};
use af_sim::{fixed::aether, ids::Faction, trace::print_recording};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn crate_path(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(relative)
}

fn read_log(relative: &str) -> HomeLog {
    let path = crate_path(relative);
    let text = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{}: {e}. Record it with record_free_use", path.display()));
    HomeLog::from_text(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn free_use_close_events_and_end_state() {
    let log = read_log("tests/fixtures/free_use_close.log");
    let (sim, events) = replay_events(&log, dusk_of(46)); // stops at the close
    assert!(sim.ledger().closed);
    // Readied on Bench 2 at the dusk of day 24: 4 bench-days under Season Tables, from the dusk
    // its nets round ended (day 20).
    assert!(events.iter().any(|(tick, event)| *tick == 5_700
        && matches!(
            event,
            HomeEvent::ProjectDone {
                job: Job::ReadyUse { .. },
                ..
            }
        )));
    let second_shelf_built = HomeEvent::ShelfBuilt { plot: PlotId(1) };
    assert!(at(&events, 4_560, &second_shelf_built)); // the dawn of day 20
    assert!(at(&events, 7_200, &HomeEvent::LampOut)); // the dawn of day 31: 15 rings
    let kept_covenant = HomeEvent::TrustMoved {
        faction: Faction::Ironcrown,
        delta: 1,
    };
    assert!(at(&events, 7_200, &kept_covenant));
    for use_id in ["PLA-2c.People", "PLA-2c.Planet"] {
        let built = HomeEvent::UseBuilt {
            use_id: use_id.into(),
            from: BuildFrom::Button,
        };
        assert!(at(&events, 7_201, &built), "{use_id}");
    }
    assert!(at(&events, 10_800, &HomeEvent::PromptOpened(Prompt::Close))); // the dawn of day 46
    assert!(at(&events, 10_801, &HomeEvent::MonthClosed));
    let s = sim.summary().unwrap();
    assert_eq!((s.end.hearth, s.end.guard, s.end.accord), (57, 61, 50));
    assert_eq!(s.aether, aether(1_030));
    assert_eq!(
        s.aims.iter().map(|a| a.met).collect::<Vec<_>>(),
        [false, true, true, false]
    );
    let trust = &sim.ledger().trust;
    assert_eq!((trust.tidewardens, trust.ironcrown), (51, 51));
}

#[test]
fn the_staged_save_free_use_d46_waits_at_the_close_with_one_free_and_one_paid_button() {
    let save = read_save(&crate_path("../../data/home/saves/free_use_d46.ron")).unwrap();
    let installed = builtin_slice().ok();
    let sim = HomeSim::from_save(HomeData::builtin().unwrap(), save, installed).unwrap();
    assert!(sim.blocked() && sim.day() == 46);
    assert_eq!(
        sim.buttons()
            .iter()
            .map(|b| (b.use_id.as_str(), b.price))
            .collect::<Vec<_>>(),
        [("PLA-2c.People", aether(0)), ("PLA-2c.Planet", aether(100))]
    );
    let ledger = sim.ledger();
    assert_eq!(
        (ledger.measures.hearth, ledger.measures.guard, ledger.aether),
        (57, 61, aether(1_065))
    );
}

/// The shared opening of both recordings: a Science Say recorded as `report` at the gate and
/// dismissed, both Garden shelves placed on day 16 and Bench 2 readying Season Board as soon as
/// its nets round ends at the dusk of day 20.
fn logged_to_the_readying(report: WeighingReport) -> (HomeSim, HomeLog) {
    let mut sim = home();
    let mut log = HomeLog::new(sim.data().hash(), None, sim.setup().clone());
    to_gate_logged(&mut sim, Area::Science, &mut log);
    for action in [
        HomeAction::RecordWeighing(report),
        HomeAction::Dismiss(Prompt::Say),
        HomeAction::PlaceShelf { plot: PlotId(0) },
        HomeAction::PlaceShelf { plot: PlotId(1) },
    ] {
        act_logged(&mut sim, &mut log, action);
    }
    run_to_tick(&mut sim, dusk_of(20) + 1);
    let ready_season_board = HomeAction::Assign {
        bench: BenchId(1),
        job: JobChoice::ReadyUse {
            use_id: "PLA-2c.People".into(),
        },
    };
    act_logged(&mut sim, &mut log, ready_season_board);
    (sim, log)
}

/// `free_use_close`'s play: Weighed close, Season Board (free) then Fallow Trim (100) built
/// after the dawn step of day 31, and the Month closed at the held tick of day 46.
fn free_use_close_log() -> HomeLog {
    let (mut sim, mut log) = logged_to_the_readying(close(Faction::Tidewardens));
    run_to_dawn(&mut sim, 31);
    act_nothing(&mut sim); // the dawn step of day 31: the lamp goes out
    assert_eq!(sim.tick(), 7_201, "Free Use did not open at tick 7,201");
    let both_uses = [build("PLA-2c.People"), build("PLA-2c.Planet")];
    act_together_logged(&mut sim, &mut log, both_uses);
    run_to_close(&mut sim);
    act_logged(&mut sim, &mut log, HomeAction::CloseMonth);
    assert!(sim.ledger().closed, "the Month did not close");
    log
}

/// Stamps every action with the current tick, steps them in one step, asserts none was refused
/// and pushes them on `log`. The clock runs while Free Use is open, so one command per step
/// would move the later actions to later ticks.
fn act_together_logged<const N: usize>(
    sim: &mut HomeSim,
    log: &mut HomeLog,
    actions: [HomeAction; N],
) {
    let tick = sim.tick();
    let commands = actions.map(|action| HomeCommand { tick, action });
    sim.step(&commands);
    let refused = refusal(sim.events());
    assert_eq!(refused, None, "{commands:?} was refused at tick {tick}");
    for command in commands {
        log.push(command);
    }
}

/// `free_use_d46`'s play: Carried, nothing built, the log ending blocked at the Close prompt.
fn free_use_d46_log() -> HomeLog {
    let (mut sim, log) = logged_to_the_readying(carried(Faction::Tidewardens));
    run_to_close(&mut sim);
    log
}

/// Prints `TRACE <tag> <line>` for every line of `text`.
fn print_text(tag: &str, text: &str) {
    let lines: Vec<String> = text.lines().map(String::from).collect();
    print_recording(tag, &lines);
}

/// Prints `free_use_close.log`, `free_use_close.hashes` and `free_use_d46.log`; the hashes run
/// to the dusk of day 46 and end at tick 10,800, the last step that moves the tick.
#[test]
#[ignore = "prints the free_use_close recording and the staged-save log free_use_d46"]
fn record_free_use() {
    let close_log = free_use_close_log();
    let hashes = run_log(HomeData::builtin().unwrap(), None, &close_log, dusk_of(46));
    print_text("free_use_close.log", &close_log.to_text());
    print_text("free_use_close.hashes", &home_hashes_text(&hashes));
    print_text("free_use_d46.log", &free_use_d46_log().to_text());
}
