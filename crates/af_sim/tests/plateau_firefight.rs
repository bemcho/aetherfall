use std::{collections::BTreeMap, fs, path::Path, time::Instant};

use af_sim::{
    Action, Cell, Command, Cover, Dest, IslandId, Layer, LossCause, Order, Place, Refusal, Seat,
    Sim, SimEvent, SquadId, Target, Tick,
    data::GameData,
    hash::LAYOUT_VERSION,
    trace::{
        CommandLog, MatchSetup, Scenario, SquadSpawn, assert_lines_match, hashes_text,
        print_recording, read_fixture, run_log,
    },
};

const UNTIL: Tick = 3_600;
const PLATEAU_FIREFIGHT: &str = include_str!("../../../data/scenarios/plateau_firefight.ron");
const WEST_BULWARKS: [SquadId; 2] = [SquadId(2), SquadId(3)];
const EAST_SKIRMISHERS: [SquadId; 2] = [SquadId(6), SquadId(7)];

fn destination(col: u16, row: u16) -> Dest {
    Dest {
        island: IslandId(1),
        layer: Layer::Deck,
        cell: Cell { col, row },
    }
}

fn log() -> CommandLog {
    let scenario: Scenario = ron::from_str(PLATEAU_FIREFIGHT).unwrap();
    let mut log = CommandLog::new(GameData::builtin().hash(), MatchSetup { seed: 1, scenario });
    for (tick, seat, action) in [
        (
            20,
            Seat::West,
            Action::Move {
                squads: WEST_BULWARKS.to_vec(),
                to: destination(30, 37),
                attack: true,
            },
        ),
        (
            20,
            Seat::East,
            Action::Hold {
                squads: vec![SquadId(5)],
            },
        ),
        (
            60,
            Seat::East,
            Action::Move {
                squads: EAST_SKIRMISHERS.to_vec(),
                to: destination(44, 37),
                attack: true,
            },
        ),
        (
            400,
            Seat::West,
            Action::Move {
                squads: vec![SquadId(1)],
                to: destination(36, 30),
                attack: true,
            },
        ),
        (
            600,
            Seat::East,
            Action::Attack {
                squads: vec![SquadId(8)],
                target: Target::Squad(SquadId(999)),
            },
        ),
        (
            800,
            Seat::East,
            Action::Move {
                squads: vec![SquadId(5), SquadId(8)],
                to: destination(40, 37),
                attack: true,
            },
        ),
        (
            1_200,
            Seat::West,
            Action::Hold {
                squads: vec![SquadId(4)],
            },
        ),
    ] {
        log.push(Command { tick, seat, action });
    }
    log
}

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "{}: {error}. Record with `record_plateau_firefight --ignored --nocapture`",
            path.display()
        )
    })
}

fn text_lines(text: &str) -> Vec<String> {
    text.lines().map(str::to_owned).collect()
}

fn resting_cell_violation(sim: &Sim) -> Option<String> {
    let mut resting = BTreeMap::new();
    for squad in sim
        .squads()
        .filter(|squad| !sim.has_movement_route(squad.id))
    {
        let Place::Ground { island, layer, pos } = squad.place else {
            continue;
        };
        let grid = sim.grid(island, layer);
        let Some(cell) = grid.cell_at(pos) else {
            return Some(format!("resting squad {} has no cell", squad.id.0));
        };
        if grid.resting(cell) != Some(squad.id) {
            return Some(format!(
                "resting marker mismatch for squad {} at island {} {layer:?} ({}, {})",
                squad.id.0, island.0, cell.col, cell.row
            ));
        }
        if let Some(first) = resting.insert((island, layer, cell), squad.id) {
            return Some(format!(
                "resting squads {} and {} share island {} {layer:?} ({}, {})",
                first.0, squad.id.0, island.0, cell.col, cell.row
            ));
        }
    }
    None
}

#[test]
fn the_scenario_stages_what_the_plan_says() {
    let scenario: Scenario = ron::from_str(PLATEAU_FIREFIGHT).unwrap();
    let setup = MatchSetup { seed: 1, scenario };
    let mut sim = Sim::new(GameData::builtin(), &setup).unwrap();
    sim.step(&[]);

    assert_eq!(sim.squads().count(), 8);
    assert_eq!(
        [SquadId(1), SquadId(5)].map(|id| sim.cover(id)),
        [Cover::High; 2]
    );
    assert_eq!(
        [2, 3, 4, 6, 7, 8].map(|id| sim.cover(SquadId(id))),
        [Cover::None; 6]
    );
    assert_eq!(
        (5..=8)
            .map(|id| sim.sees(Seat::West, SquadId(id)))
            .collect::<Vec<_>>(),
        [false, true, true, false]
    );
    assert!((1..=4).all(|id| !sim.sees(Seat::East, SquadId(id))));
    assert_eq!(
        sim.squad(SquadId(4)).unwrap().target,
        Some(Target::Squad(SquadId(7)))
    );
}

#[test]
fn the_firefight_plays_out_identically_on_every_run() {
    let a = run_log(GameData::builtin(), &log(), UNTIL);
    let b = run_log(GameData::builtin(), &log(), UNTIL);
    assert_eq!(a, b);
    assert_eq!(a.len(), 90);
}

#[test]
fn the_firefight_matches_its_fixture() {
    let recorded_log = CommandLog::from_text(&fixture("plateau_firefight.log")).unwrap();
    let expected_log = log();
    assert_eq!(recorded_log.to_text(), expected_log.to_text());

    let (layout, expected) = read_fixture(&fixture("plateau_firefight.hashes")).unwrap();
    assert_eq!(
        layout, LAYOUT_VERSION,
        "state layout changed: run `af-headless rerecord --all` in its own commit"
    );
    assert_eq!(expected.len(), 90);
    assert_lines_match(
        &expected,
        &run_log(GameData::builtin(), &recorded_log, UNTIL),
    );
}

#[test]
fn the_firefight_exercises_the_rules() {
    let log = log();
    let mut sim = Sim::new(GameData::builtin(), &log.setup).unwrap();
    let mut events = Vec::new();
    let mut saw_pinned_squad = false;
    let mut resting_violation = None;
    while sim.tick() < UNTIL {
        let tick = sim.tick();
        sim.step(log.for_tick(tick));
        events.extend(sim.events().iter().copied().map(|event| (tick, event)));
        saw_pinned_squad |= sim
            .squads()
            .any(|squad| squad.pinned(&sim.data().balance.suppression));
        if resting_violation.is_none() {
            resting_violation = resting_cell_violation(&sim).map(|violation| (tick, violation));
        }
    }

    let (loss_index, loss_tick, lost_squad) = events
        .iter()
        .enumerate()
        .find_map(|(index, &(tick, event))| match event {
            SimEvent::SquadLost {
                squad,
                cause: LossCause::Combat,
                ..
            } => Some((index, tick, squad)),
            _ => None,
        })
        .expect("the firefight produces a combat loss");
    let survivors: Vec<_> = sim.squads().map(|squad| squad.id.0).collect();
    assert_eq!((loss_tick, lost_squad), (272, SquadId(7)));
    assert_eq!(sim.tick(), UNTIL);
    assert_eq!(survivors, [4]);

    let volleys_before_loss: Vec<_> = events[..loss_index]
        .iter()
        .filter_map(|&(tick, event)| match event {
            SimEvent::VolleyFired {
                squad,
                target: Target::Squad(target),
            } if target == lost_squad => Some((tick, squad)),
            _ => None,
        })
        .collect();
    assert_eq!(
        volleys_before_loss,
        [
            (138, SquadId(2)),
            (160, SquadId(2)),
            (182, SquadId(2)),
            (199, SquadId(4)),
            (204, SquadId(2)),
            (226, SquadId(2)),
            (249, SquadId(2)),
            (271, SquadId(2)),
        ],
        "volleys against {lost_squad:?} before its loss"
    );

    assert_eq!(
        events.iter().find_map(|&(tick, event)| matches!(
            event,
            SimEvent::VolleyFired {
                squad: SquadId(4),
                ..
            }
        )
        .then_some(tick)),
        Some(99)
    );
    let refusals: Vec<_> = events
        .iter()
        .copied()
        .filter(|(_, event)| matches!(event, SimEvent::Refused { .. }))
        .collect();
    assert_eq!(
        refusals,
        [(
            600,
            SimEvent::Refused {
                seat: Seat::East,
                reason: Refusal::UnknownId,
            },
        )]
    );
    assert!(saw_pinned_squad);
    if let Some((tick, violation)) = resting_violation {
        panic!("resting cell invariant failed at tick {tick}: {violation}");
    }
}

#[test]
fn attack_moving_squads_stay_stationary_during_sustained_firefight_halts() {
    struct Halt {
        at: Dest,
        target: Target,
        since: Tick,
        fired: bool,
    }

    let log = log();
    let mut sim = Sim::new(GameData::builtin(), &log.setup).unwrap();
    // The witness must span a targeting update and more than one step.
    let min_halt_ticks = sim.data().balance.combat.retarget_every_ticks.max(2);
    let mut halts = BTreeMap::<SquadId, Halt>::new();
    let mut saw_sustained_halt_with_fire = false;

    while sim.tick() < UNTIL {
        let tick = sim.tick();
        let commands = log.for_tick(tick);
        sim.step(commands);

        halts.retain(|&id, halt| {
            let Some(squad) = sim.squad(id) else {
                return false;
            };
            let new_order = commands.iter().any(|command| match &command.action {
                Action::Move { squads, .. }
                | Action::Attack { squads, .. }
                | Action::Hold { squads }
                | Action::Stop { squads } => squads.contains(&id),
                Action::Surrender => false,
            });
            let Dest {
                island,
                layer,
                cell,
            } = halt.at;
            let grid = sim.grid(island, layer);
            // A blocked halt cell can legitimately displace the squad.
            if new_order
                || squad.target != Some(halt.target)
                || !sim.damageable(&halt.target)
                || !grid.walkable(cell)
            {
                return false;
            }
            assert_eq!(
                squad.place,
                Place::Ground {
                    island,
                    layer,
                    pos: grid.centre(cell)
                },
                "{id:?} moved at tick {tick} during a halt facing {:?}",
                halt.target
            );
            halt.fired |= sim.events().contains(&SimEvent::VolleyFired {
                squad: id,
                target: halt.target,
            });
            saw_sustained_halt_with_fire |= halt.fired && sim.tick() - halt.since >= min_halt_ticks;
            true
        });

        for squad in sim.squads() {
            let (Order::AttackMove { .. }, Some(target), Place::Ground { island, layer, pos }) =
                (squad.order, squad.target, squad.place)
            else {
                continue;
            };
            let grid = sim.grid(island, layer);
            // A route still exists, but the squad has already settled at a cell centre.
            if sim.has_movement_route(squad.id)
                && sim.damageable(&target)
                && let Some(cell) = grid.cell_at(pos)
                && grid.walkable(cell)
                && pos == grid.centre(cell)
                && grid.resting(cell) == Some(squad.id)
            {
                halts.entry(squad.id).or_insert(Halt {
                    at: Dest {
                        island,
                        layer,
                        cell,
                    },
                    target,
                    since: sim.tick(),
                    fired: false,
                });
            }
        }
    }

    assert!(
        saw_sustained_halt_with_fire,
        "expected a halted attack-mover to fire and stay stationary for at least \
         {min_halt_ticks} consecutive steps against the same target"
    );
}

#[test]
#[ignore = "records the plateau_firefight fixture: run by name with --nocapture"]
fn record_plateau_firefight() {
    let log = log();
    print_recording("plateau_firefight.log", &text_lines(&log.to_text()));
    let hashes = run_log(GameData::builtin(), &log, UNTIL);
    print_recording(
        "plateau_firefight.hashes",
        &text_lines(&hashes_text(&hashes)),
    );
}

fn twenty_a_side_scenario() -> (Scenario, Vec<SquadId>, Vec<SquadId>) {
    let mut squads = Vec::with_capacity(40);
    let mut west = Vec::with_capacity(20);
    let mut east = Vec::with_capacity(20);
    for row in 30..40 {
        for col in [10, 11] {
            west.push(SquadId(u32::try_from(squads.len() + 1).unwrap()));
            squads.push(SquadSpawn {
                seat: Seat::West,
                unit: "Bulwark Squad".to_owned(),
                at: destination(col, row),
            });
        }
    }
    for row in 30..40 {
        for col in [63, 64] {
            east.push(SquadId(u32::try_from(squads.len() + 1).unwrap()));
            squads.push(SquadSpawn {
                seat: Seat::East,
                unit: "Tideline Skirmishers".to_owned(),
                at: destination(col, row),
            });
        }
    }
    (
        Scenario {
            squads,
            ..Scenario::default()
        },
        west,
        east,
    )
}

fn attack_move(squads: Vec<SquadId>, seat: Seat, to: Dest) -> Command {
    Command {
        tick: 1,
        seat,
        action: Action::Move {
            squads,
            to,
            attack: true,
        },
    }
}

#[test]
#[ignore = "timing: run by name with --release --nocapture"]
fn twenty_a_side_step_time() {
    let (scenario, west, east) = twenty_a_side_scenario();
    let setup = MatchSetup { seed: 1, scenario };
    let mut sim = Sim::new(GameData::builtin(), &setup).unwrap();
    sim.step(&[]);
    let commands = [
        attack_move(west, Seat::West, destination(64, 37)),
        attack_move(east, Seat::East, destination(10, 37)),
    ];

    let start_tick = sim.tick();
    let mut total_ns = 0;
    let mut max_ns = 0;
    let mut orders_ns = 0;
    let mut retarget_ns = 0;
    let mut retarget_steps = 0;
    let interval = sim.data().balance.combat.retarget_every_ticks;
    while sim.tick() < start_tick + 2_400 {
        let tick = sim.tick();
        let start = Instant::now();
        sim.step(if tick == 1 { &commands } else { &[] });
        let elapsed_ns = start.elapsed().as_nanos();
        total_ns += elapsed_ns;
        max_ns = max_ns.max(elapsed_ns);
        if tick == 1 {
            orders_ns = elapsed_ns;
        } else if tick.is_multiple_of(interval) {
            retarget_ns += elapsed_ns;
            retarget_steps += 1;
        }
    }

    // Round only after summing. The five-tick sample includes the entire step.
    let steps = u128::from(sim.tick() - start_tick);
    let mean_us = total_ns / steps / 1_000;
    let max_us = max_ns / 1_000;
    eprintln!(
        "twenty_a_side orders_ns {orders_ns} retarget_step_mean_ns {} total_ns {total_ns} hash {:016x}",
        retarget_ns / retarget_steps,
        sim.state_hash()
    );
    let lost = 40 - sim.squads().count();
    println!("TIMING twenty_a_side mean_us {mean_us} max_us {max_us} lost {lost}");
    assert!(mean_us < 1_000, "mean step was {mean_us} us");
}
