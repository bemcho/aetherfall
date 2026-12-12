use af_home::{
    command::HomeRefusal,
    ids::PlotId,
    jobs::JobChoice,
    ledger::{DiscoveryState, Job},
    trace::replay_steps,
};
use af_home::{
    command::{HomeAction, HomeCommand, HomeEvent, Prompt},
    data::HomeData,
    ids::{BenchId, ProjectId},
    sim::{HomeSetup, HomeSim},
    time::{DayPhase, HomeTick},
    trace::{HOME_LAYOUT_VERSION, HomeLog, home_hashes_text, run_log},
};
use af_sim::fixed::aether;
use af_sim::trace::{assert_lines_match, print_recording, read_fixture};
use std::{fs, path::Path};

const UNTIL: HomeTick = 720;
fn home_clock_days_log() -> HomeLog {
    let mut log = HomeLog::new(
        HomeData::builtin().unwrap().hash(),
        None,
        HomeSetup {
            age_seed: 1,
            fast_from_start: false,
        },
    );
    log.push(HomeCommand {
        tick: 1,
        action: HomeAction::Dismiss(Prompt::StartCard),
    });
    log
}
fn replay(log: &HomeLog) -> Vec<String> {
    run_log(HomeData::builtin().unwrap(), log, UNTIL)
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
    for (tag, text) in [
        ("home_clock_days.log", log.to_text()),
        ("home_clock_days.hashes", home_hashes_text(&replay(&log))),
    ] {
        print_recording(tag, &text.lines().map(String::from).collect::<Vec<_>>());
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
    let mut sim = HomeSim::new(HomeData::builtin().unwrap(), &log.setup).unwrap();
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
        action: HomeAction::Assign {
            bench: BenchId(0),
            job: JobChoice::Research {
                discovery: "PLA-2c".into(),
            },
        },
    });
    log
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
    let mut sim = HomeSim::new(HomeData::builtin().unwrap(), &log.setup).unwrap();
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
        &run_log(HomeData::builtin().unwrap(), &log, WORKBENCH_UNTIL),
    );
}
#[test]
#[ignore = "prints the two workbench recordings"]
fn record_m10_fixtures() {
    for (name, log) in [
        ("long_count_day10", long_count_day10_log()),
        ("shelves_and_nets", shelves_and_nets_log()),
    ] {
        let lines = run_log(HomeData::builtin().unwrap(), &log, WORKBENCH_UNTIL);
        assert_eq!(lines.len(), 40);
        for (ext, text) in [("log", log.to_text()), ("hashes", home_hashes_text(&lines))] {
            print_recording(
                &format!("{name}.{ext}"),
                &text.lines().map(String::from).collect::<Vec<_>>(),
            );
        }
    }
}
