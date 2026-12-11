use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

use af_sim::{
    Action, AnchorId, AnchorPart, Cell, Command, Dest, IslandId, Layer, Order, Place, Seat,
    SectionId, Sim, SimEvent, SquadId, Tick, aether,
    data::GameData,
    hash::LAYOUT_VERSION,
    trace::{
        CommandLog, MatchSetup, Scenario, assert_lines_match, hashes_text, print_recording,
        read_fixture, run_log,
    },
};

const UNTIL: Tick = 400;
const SQUAD: SquadId = SquadId(1);
const FIRST: Cell = Cell { col: 90, row: 40 };
const SECOND: Cell = Cell { col: 20, row: 100 };

fn skeleton_walk_log() -> CommandLog {
    let scenario = ron::from_str(include_str!("../../../data/scenarios/skeleton.ron")).unwrap();
    let mut log = CommandLog::new(GameData::builtin().hash(), MatchSetup { seed: 1, scenario });
    for (tick, cell) in [(1, FIRST), (60, SECOND)] {
        log.push(Command {
            tick,
            seat: Seat::West,
            action: Action::Move {
                squads: vec![SQUAD],
                to: Dest {
                    island: IslandId(0),
                    layer: Layer::Deck,
                    cell,
                },
                attack: false,
            },
        });
    }
    log.push(Command {
        tick: 200,
        seat: Seat::West,
        action: Action::Stop {
            squads: vec![SQUAD],
        },
    });
    log
}

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "{}: {error}. Record with `cargo test -p af_sim -p af_bot -p af_headless --offline -- record_skeleton_walk --ignored --nocapture`",
            path.display()
        )
    })
}

#[test]
#[ignore = "prints the skeleton_walk recording"]
fn record_skeleton_walk() {
    let log = skeleton_walk_log();
    print_recording("skeleton_walk.log", &text_lines(&log.to_text()));
    let hashes = run_log(GameData::builtin(), &log, UNTIL);
    print_recording("skeleton_walk.hashes", &text_lines(&hashes_text(&hashes)));
}

#[test]
fn the_skeleton_walk_replays_to_its_recorded_hashes() {
    let log = CommandLog::from_text(&fixture("skeleton_walk.log")).unwrap();
    let skeleton = skeleton_walk_log();
    assert_eq!(log.setup, skeleton.setup);
    assert_eq!(log.commands, skeleton.commands);
    let (layout, recorded) = read_fixture(&fixture("skeleton_walk.hashes")).unwrap();
    assert_eq!(
        layout, LAYOUT_VERSION,
        "state layout changed: run `af-headless rerecord --all` in its own commit"
    );
    assert_eq!(recorded.len(), 10);
    assert_lines_match(&recorded, &run_log(GameData::builtin(), &log, UNTIL));
}

#[test]
#[ignore = "times the step (AC31)"]
fn the_mean_step_is_under_1_ms() {
    let log = CommandLog::from_text(&fixture("skeleton_walk.log")).unwrap();
    let mut sim = Sim::new(GameData::builtin(), &log.setup).unwrap();
    let first_tick = sim.tick();
    let mut total = Duration::ZERO;
    while sim.tick() < UNTIL {
        let commands = log.for_tick(sim.tick());
        let start = Instant::now();
        sim.step(commands);
        total += start.elapsed();
    }

    let steps = sim.tick() - first_tick;
    let mean = total / steps;
    println!(
        "mean step {}.{:03} us over {steps} steps",
        mean.as_micros(),
        mean.as_nanos() % 1_000
    );
    assert!(mean < Duration::from_millis(1), "mean step was {mean:?}");
}

#[test]
fn replaying_twice_in_one_process_gives_the_same_lines() {
    let log = skeleton_walk_log();
    assert_eq!(
        run_log(GameData::builtin(), &log, UNTIL),
        run_log(GameData::builtin(), &log, UNTIL)
    );
}

#[test]
fn the_skeleton_walk_ends_at_rest() {
    let log = skeleton_walk_log();
    let mut sim = Sim::new(GameData::builtin(), &log.setup).unwrap();
    while sim.tick() < UNTIL {
        sim.step(log.for_tick(sim.tick()));
    }

    let squad = sim.squad(SQUAD).unwrap();
    assert_eq!(squad.order, Order::Idle);
    let Place::Ground { island, layer, pos } = squad.place else {
        panic!("expected a squad on the ground");
    };
    let grid = sim.grid(island, layer);
    let cell = grid.cell_at(pos).unwrap();
    assert_eq!(grid.centre(cell), pos);
    assert_eq!(grid.resting(cell), Some(SQUAD));
    assert_ne!(cell, FIRST);
    assert_ne!(cell, SECOND);
    assert!(cell.col < FIRST.col && cell.row > FIRST.row, "{cell:?}");
}

fn text_lines(text: &str) -> Vec<String> {
    text.lines().map(str::to_owned).collect()
}

const SINK: &str = include_str!("../../../data/scenarios/sink_flood_and_fall.ron");
const SINK_UNTIL: Tick = 5_400;

fn events_until(sim: &mut Sim, until: Tick) -> Vec<(Tick, SimEvent)> {
    let mut all = vec![];
    while sim.tick() < until {
        let tick = sim.tick();
        sim.step(&[]);
        all.extend(sim.events().iter().copied().map(|e| (tick, e)));
    }
    all
}

fn sink_log() -> CommandLog {
    let scenario: Scenario = ron::from_str(SINK).unwrap();
    CommandLog::new(GameData::builtin().hash(), MatchSetup { seed: 1, scenario })
}

#[test] // the milestone's deliverable, headless; independent of the hash layout
fn the_sink_floods_at_2_47_its_south_section_falls_and_two_falls_are_refused() {
    let scenario: Scenario = ron::from_str(SINK).unwrap();
    let mut sim = Sim::new(GameData::builtin(), &MatchSetup { seed: 1, scenario }).unwrap();
    let events = events_until(&mut sim, SINK_UNTIL);
    use SimEvent::*;
    assert_eq!(
        events,
        [
            (
                900,
                AnchorOffline {
                    anchor: AnchorId(14),
                    part: AnchorPart::Core
                }
            ),
            (
                900,
                AnchorOffline {
                    anchor: AnchorId(15),
                    part: AnchorPart::Core
                }
            ),
            (
                900,
                FallRefused {
                    section: SectionId(12)
                }
            ),
            (
                900,
                CountdownStarted {
                    section: SectionId(13),
                    by: Some(Seat::West)
                }
            ),
            (
                1_199,
                SectionDetached {
                    section: SectionId(13)
                }
            ),
            (
                1_199,
                FallPaid {
                    seat: Seat::West,
                    aether: 37
                }
            ),
            (
                1_300,
                FallRefused {
                    section: SectionId(5)
                }
            ),
            (
                1_377,
                SectionGone {
                    section: SectionId(13)
                }
            ),
            (
                2_150,
                SealStarted {
                    island: IslandId(6)
                }
            ),
            (
                3_351,
                FloodStarted {
                    island: IslandId(6)
                }
            ),
            (
                4_450,
                FloodEnded {
                    island: IslandId(6)
                }
            ),
            (
                5_350,
                SealEnded {
                    island: IslandId(6)
                }
            ),
        ]
    );
    let hp: Vec<_> = sim.squads().map(|s| s.hp).collect();
    assert_eq!(hp, [150_500, 550_000]); // 549.5 HP lost; the Tidewardens none
    assert_eq!(sim.player(Seat::West).aether, aether(337));
    assert_eq!(sim.anchors()[14].pylon.hp, af_sim::fixed::hp(1200)); // the hit at 3,000 fell on a sealed deck
    assert_eq!(3_351 / 20 / 60 * 100 + 3_351 / 20 % 60, 247); // tick 3,351 is 2:47
}

#[test]
fn sink_flood_and_fall_replays_to_its_recorded_hashes() {
    let log = CommandLog::from_text(&fixture("sink_flood_and_fall.log")).unwrap();
    assert_eq!(log.setup, sink_log().setup);
    let (layout, recorded) = read_fixture(&fixture("sink_flood_and_fall.hashes")).unwrap();
    assert_eq!(
        layout, LAYOUT_VERSION,
        "state layout changed: run `af-headless rerecord --all` in its own commit"
    );
    let replayed = run_log(GameData::builtin(), &log, SINK_UNTIL);
    assert_eq!(replayed.len(), 135); // ticks 40, 80, ... 5,400; none for tick 0 (arch 3.12)
    assert_lines_match(&recorded, &replayed);
}

#[test]
#[ignore = "recorder: prints the sink_flood_and_fall fixture (arch 5.2)"]
fn record_sink_flood_and_fall() {
    let log = sink_log();
    print_recording("sink_flood_and_fall.log", &text_lines(&log.to_text()));
    let hashes = run_log(GameData::builtin(), &log, SINK_UNTIL);
    print_recording(
        "sink_flood_and_fall.hashes",
        &text_lines(&hashes_text(&hashes)),
    );
}
