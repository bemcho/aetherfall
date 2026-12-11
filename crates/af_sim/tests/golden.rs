use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

use af_sim::{
    Action, Cell, Command, Dest, IslandId, Layer, Order, Place, Seat, Sim, SquadId, Tick,
    data::GameData,
    hash::LAYOUT_VERSION,
    trace::{
        CommandLog, MatchSetup, assert_lines_match, hashes_text, print_recording, read_fixture,
        run_log,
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
