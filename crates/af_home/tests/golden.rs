use af_home::{
    command::{HomeAction, HomeCommand, HomeEvent, Prompt},
    data::HomeData,
    ids::{BenchId, ProjectId},
    sim::{HomeSetup, HomeSim},
    time::{DayPhase, HomeTick},
    trace::{HOME_LAYOUT_VERSION, HomeLog, home_hashes_text, run_log},
};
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
    fs::read_to_string(&path).unwrap_or_else(|e|panic!("{}: {e}. Run cargo test -p af_home --test golden record_home_clock_days -- --ignored --nocapture",path.display()))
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
