//! T6 (HA 5.3, M13 Task 8): three named areas by two winners, a Weighed close and a draw, each
//! read on the sim at the Say and again on the sim reloaded from its save. Also the eight
//! `say_*` fixtures and the three staged-save logs: `record_say_fixtures` prints them, and
//! `say_fixtures_reach_their_key_events` replays them. Every report is an explicit testkit
//! report (todo-new.md, "M12 deferred battle scope").

use af_cards::use_row::{Area, Field};
use af_home::{
    command::{HomeAction, HomeEvent, Prompt},
    data::HomeData,
    ledger::{DiscoveryState, EchoState},
    save::{read_save, write_save},
    sim::HomeSim,
    testkit::{self, SAY_FIXTURE_UNTIL},
    time::{HomeTick, dawn_of},
    trace::{HomeLog, home_hashes_text, replay_steps, run_log},
    weighing::{ResultName, WeighingReport},
};
use af_sim::{
    fixed::aether,
    ids::Faction::{self, Ironcrown as Ir, Tidewardens as Tw},
    trace::print_recording,
};
use std::{collections::BTreeSet, fs, path::Path};

/// The purse at the gate in every row: 400 at the start, -200 for Long Count, +15 at each dusk
/// of days 1 to 15 and +60 from the first nets round at the dusk of day 10.
const GATE_PURSE: i64 = 485;
/// The Say runs in the dawn step of day 16 (V2 14.2).
const SAY_TICK: HomeTick = 3_600;
const OPEN_ALMANAC: &str = "Open Almanac";

/// One row of the T6 table: what the player names, the report, and the board after the Say.
struct Row {
    fixture: &'static str,
    named: Area,
    report: fn() -> WeighingReport,
    result: ResultName,
    say_holder: Faction,
    say_area: Area,
    /// On a draw the player's Tender is adopted: the Tally Wall names no Say-holder.
    adopted: bool,
    hearth: i32,
    guard: i32,
    accord: i32,
    trust: (i32, i32),
    rings: u16,
    open_almanac: bool,
    income: i64,
    banked: i64,
    purse: i64,
    dissents: (u16, u16),
    /// Notes in (Tidewardens, PLA) and (Ironcrown, ENG).
    notes: (u16, u16),
    first_holders: &'static [Faction],
}

const MATRIX: [Row; 8] = [
    Row {
        fixture: "say_people_tidewardens",
        named: Area::People,
        report: testkit::report_a,
        result: ResultName::Carried,
        say_holder: Tw,
        say_area: Area::People,
        adopted: false,
        hearth: 58,
        guard: 59,
        accord: 50,
        trust: (51, 49),
        rings: 30,
        open_almanac: true,
        income: 18,
        banked: 300,
        purse: 785,
        dissents: (0, 1),
        notes: (3, 2),
        first_holders: &[Tw],
    },
    Row {
        fixture: "say_people_ironcrown",
        named: Area::People,
        report: testkit::report_b,
        result: ResultName::Carried,
        say_holder: Ir,
        say_area: Area::Science,
        adopted: false,
        hearth: 55,
        guard: 61,
        accord: 50,
        trust: (49, 51),
        rings: 30,
        open_almanac: false,
        income: 15,
        banked: 125,
        purse: 610,
        dissents: (1, 0),
        notes: (2, 3),
        first_holders: &[Ir, Tw],
    },
    Row {
        fixture: "say_planet_tidewardens",
        named: Area::Planet,
        report: testkit::report_a,
        result: ResultName::Carried,
        say_holder: Tw,
        say_area: Area::Planet,
        adopted: false,
        hearth: 54,
        guard: 62,
        accord: 50,
        trust: (53, 49),
        rings: 30,
        open_almanac: false,
        income: 13,
        banked: 300,
        purse: 785,
        dissents: (0, 1),
        notes: (3, 2),
        first_holders: &[Tw],
    },
    Row {
        fixture: "say_planet_ironcrown",
        named: Area::Planet,
        report: testkit::report_b,
        result: ResultName::Carried,
        say_holder: Ir,
        say_area: Area::People,
        adopted: false,
        hearth: 58,
        guard: 59,
        accord: 50,
        trust: (49, 51),
        rings: 30,
        open_almanac: true,
        income: 18,
        banked: 125,
        purse: 610,
        dissents: (1, 0),
        notes: (2, 3),
        first_holders: &[Ir, Tw],
    },
    Row {
        fixture: "say_science_tidewardens",
        named: Area::Science,
        report: testkit::report_a,
        result: ResultName::Carried,
        say_holder: Tw,
        say_area: Area::Science,
        adopted: false,
        hearth: 55,
        guard: 61,
        accord: 50,
        trust: (51, 49),
        rings: 30,
        open_almanac: false,
        income: 15,
        banked: 300,
        purse: 785,
        dissents: (0, 1),
        notes: (3, 2),
        first_holders: &[Tw],
    },
    Row {
        fixture: "say_science_ironcrown",
        named: Area::Science,
        report: testkit::report_b,
        result: ResultName::Carried,
        say_holder: Ir,
        say_area: Area::People,
        adopted: false,
        hearth: 58,
        guard: 59,
        accord: 50,
        trust: (49, 51),
        rings: 30,
        open_almanac: true,
        income: 18,
        banked: 125,
        purse: 610,
        dissents: (1, 0),
        notes: (2, 3),
        first_holders: &[Ir, Tw],
    },
    Row {
        fixture: "say_close_shorten",
        named: Area::Planet,
        report: testkit::report_c,
        result: ResultName::WeighedClose,
        say_holder: Ir,
        say_area: Area::People,
        adopted: false,
        hearth: 58,
        guard: 59,
        accord: 50,
        trust: (50, 51),
        rings: 15,
        open_almanac: true,
        income: 18,
        banked: 300,
        purse: 785,
        dissents: (1, 0),
        notes: (2, 3),
        first_holders: &[Ir, Tw],
    },
    Row {
        fixture: "say_draw",
        named: Area::Planet,
        report: testkit::report_d,
        result: ResultName::Unweighed,
        say_holder: Tw,
        say_area: Area::Planet,
        adopted: true,
        hearth: 54,
        guard: 62,
        accord: 50,
        trust: (52, 50),
        rings: 15,
        open_almanac: false,
        income: 13,
        banked: 120,
        purse: 605,
        dissents: (0, 0),
        notes: (2, 2),
        first_holders: &[Tw],
    },
];

/// Asserts the board, the covenant and the records the Say left, from state alone, so the same
/// check holds on a sim reloaded from its save (which has no events).
fn check(row: &Row, sim: &HomeSim) {
    let name = row.fixture;
    let l = sim.ledger();
    let m = &l.measures;
    assert_eq!(
        (m.hearth, m.guard, m.accord),
        (row.hearth, row.guard, row.accord),
        "{name}: measures"
    );
    assert_eq!(
        (l.trust.tidewardens, l.trust.ironcrown),
        row.trust,
        "{name}: trust"
    );
    check_covenant(row, sim);
    check_purse(row, sim);
    check_records(row, sim);
    assert!(sim.fast_allowed(), "{name}: 3x from day 16");
    assert_eq!(
        l.discoveries["PLA-2c"],
        DiscoveryState::Covenanted,
        "{name}: Long Count"
    );
}

fn check_covenant(row: &Row, sim: &HomeSim) {
    let name = row.fixture;
    let l = sim.ledger();
    let c = l.covenant.as_ref().expect("the Say made a covenant");
    assert_eq!(
        (c.say_holder, c.area),
        (row.say_holder, row.say_area),
        "{name}: the Say"
    );
    assert_eq!(
        (c.length_days, c.rings_left),
        (row.rings, row.rings),
        "{name}: rings"
    );
    assert_eq!(c.first_holders, row.first_holders, "{name}: first holders");
    assert!(c.first_holders.contains(&Tw), "{name}: R67");
    let (marks, echo) = if row.open_almanac {
        (
            BTreeSet::from([OPEN_ALMANAC.to_owned()]),
            EchoState::Queued { day: 35 },
        )
    } else {
        (BTreeSet::new(), EchoState::NotQueued)
    };
    assert_eq!((&l.marks, l.echo), (&marks, echo), "{name}: Mark and Echo");
}

fn check_purse(row: &Row, sim: &HomeSim) {
    let name = row.fixture;
    let purse = sim.ledger().aether;
    assert_eq!(sim.income_per_day(), aether(row.income), "{name}: income");
    assert_eq!(
        purse - aether(GATE_PURSE),
        aether(row.banked),
        "{name}: banked"
    );
    assert_eq!(purse, aether(row.purse), "{name}: purse");
}

fn check_records(row: &Row, sim: &HomeSim) {
    let name = row.fixture;
    let l = sim.ledger();
    let weighed = l.weighing.as_ref().and_then(|w| w.result);
    assert_eq!(weighed, Some(row.result), "{name}: result");
    let tally = l.tally_line.as_ref().expect("the Say wrote the Tally line");
    let tally_holder = (!row.adopted).then_some(row.say_holder);
    assert_eq!(
        (tally.result, tally.say_holder),
        (row.result, tally_holder),
        "{name}: Tally line"
    );
    assert_eq!(
        (l.dissents.tidewardens, l.dissents.ironcrown),
        row.dissents,
        "{name}: dissents"
    );
    let notes = |key: (Faction, Field)| l.notes.get(&key).copied().unwrap_or(0);
    assert_eq!(
        (notes((Tw, Field::PLA)), notes((Ir, Field::ENG))),
        row.notes,
        "{name}: notes"
    );
}

/// A new home and its log, played to the gate with `area` filed.
fn at_gate(area: Area) -> (HomeSim, HomeLog) {
    let mut sim = testkit::home();
    let mut log = HomeLog::new(sim.data().hash(), None, sim.setup().clone());
    testkit::to_gate_logged(&mut sim, area, &mut log);
    (sim, log)
}

/// The row's home with its Weighing recorded: the Say has run and its card is open.
fn said(row: &Row) -> (HomeSim, HomeLog) {
    let (mut sim, mut log) = at_gate(row.named);
    testkit::act_logged(
        &mut sim,
        &mut log,
        HomeAction::RecordWeighing((row.report)()),
    );
    (sim, log)
}

/// `sim` written to a save file and loaded back.
fn reload(sim: &HomeSim, name: &str) -> HomeSim {
    let path = std::env::temp_dir().join(format!(
        "aetherfall-af_home-say-matrix-{}-{name}.ron",
        std::process::id()
    ));
    write_save(&path, &sim.save()).unwrap();
    let save = read_save(&path).unwrap();
    fs::remove_file(&path).unwrap();
    HomeSim::from_save(HomeData::builtin().unwrap(), save).unwrap()
}

fn dismiss_say_and_burn_two_rings(sim: &mut HomeSim) {
    testkit::act(sim, HomeAction::Dismiss(Prompt::Say));
    testkit::run_to_tick(sim, dawn_of(18) + 1);
}

#[test]
fn say_matrix_gives_v2s_board_numbers_after_a_reload() {
    for row in &MATRIX {
        let (mut sim, _) = said(row);
        assert_eq!(
            (sim.tick(), sim.ledger().prompts.as_slice()),
            (SAY_TICK + 1, [Prompt::Say].as_slice()),
            "{}: the Say card",
            row.fixture
        );
        check(row, &sim);
        let mut back = reload(&sim, row.fixture);
        assert_eq!(
            back.state_hash(),
            sim.state_hash(),
            "{}: reload",
            row.fixture
        );
        check(row, &back);
        dismiss_say_and_burn_two_rings(&mut sim);
        dismiss_say_and_burn_two_rings(&mut back);
        assert_eq!(
            back.state_hash(),
            sim.state_hash(),
            "{}: day 18 after the reload",
            row.fixture
        );
    }
}

fn print_text(tag: &str, text: &str) {
    let lines: Vec<String> = text.lines().map(String::from).collect();
    print_recording(tag, &lines);
}

/// Prints `TRACE <name>.log <line>` for every line of the log.
fn print_log(name: &str, log: &HomeLog) {
    print_text(&format!("{name}.log"), &log.to_text());
}

/// Prints the eight `say_*` fixtures (`TRACE <name>.log <line>` and
/// `TRACE <name>.hashes <line>`) and the three staged-save logs (`TRACE <name>.log <line>`).
#[test]
#[ignore = "prints the say_* fixtures and the staged-save logs"]
fn record_say_fixtures() {
    for row in &MATRIX {
        let (mut sim, mut log) = said(row);
        testkit::act_logged(&mut sim, &mut log, HomeAction::Dismiss(Prompt::Say));
        let hashes = run_log(sim.data().clone(), &log, SAY_FIXTURE_UNTIL);
        print_log(row.fixture, &log);
        print_text(
            &format!("{}.hashes", row.fixture),
            &home_hashes_text(&hashes),
        );
    }
    let (_, say_people_win) = said(&MATRIX[0]);
    print_log("say_people_win", &say_people_win);
    let (_, mut gate_planet) = at_gate(Area::Planet);
    print_log("gate_planet", &gate_planet);
    let go_to_weighing = gate_planet.commands.pop().map(|command| command.action);
    assert_eq!(go_to_weighing, Some(HomeAction::GoToWeighing));
    print_log("call_planet", &gate_planet);
}

fn fixture_log(name: &str) -> HomeLog {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(format!("{name}.log"));
    let text = fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "{}: {e}. Record the say_* fixtures with record_say_fixtures",
            path.display()
        )
    });
    HomeLog::from_text(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Replays `log` to `SAY_FIXTURE_UNTIL`, keeping each event with the tick of its step.
fn replay_events(log: &HomeLog) -> (HomeSim, Vec<(HomeTick, HomeEvent)>) {
    let mut sim = HomeSim::new(HomeData::builtin().unwrap(), &log.setup).unwrap();
    let mut events = vec![];
    replay_steps(&mut sim, log, SAY_FIXTURE_UNTIL, |before, sim| {
        events.extend(sim.events().iter().map(|event| (before, event.clone())));
    });
    (sim, events)
}

fn ticks_of(
    events: &[(HomeTick, HomeEvent)],
    wanted: impl Fn(&HomeEvent) -> bool,
) -> Vec<HomeTick> {
    events
        .iter()
        .filter(|(_, event)| wanted(event))
        .map(|(tick, _)| *tick)
        .collect()
}

#[test]
#[ignore = "R074b records the say_* fixtures"]
fn say_fixtures_reach_their_key_events() {
    for row in &MATRIX {
        let name = row.fixture;
        let (sim, events) = replay_events(&fixture_log(name));
        assert_eq!(sim.tick(), SAY_FIXTURE_UNTIL, "{name}: replay end");
        let recorded = ticks_of(&events, |e| matches!(e, HomeEvent::WeighingRecorded { .. }));
        let read = ticks_of(&events, |e| matches!(e, HomeEvent::SayRead { .. }));
        assert_eq!((recorded, read), (vec![SAY_TICK], vec![SAY_TICK]), "{name}");
        let burned = ticks_of(&events, |e| matches!(e, HomeEvent::RingBurned { .. }));
        assert_eq!(burned, [dawn_of(17), dawn_of(18)], "{name}: burns");
        for (tick, left) in [(dawn_of(17), row.rings - 1), (dawn_of(18), row.rings - 2)] {
            let burn = (tick, HomeEvent::RingBurned { left });
            assert!(events.contains(&burn), "{name}: {burn:?}");
        }
        let m = &sim.ledger().measures;
        assert_eq!((m.hearth, m.guard), (row.hearth, row.guard), "{name}: end");
    }
}
