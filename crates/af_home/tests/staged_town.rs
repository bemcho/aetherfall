//! The staged evenings `night_hearth60`, `night_hearth50` and `events_fever_eve` (M17 Task 7): the
//! play behind them, the saves made from it and the recorder that prints their logs.

#[expect(
    dead_code,
    reason = "`Script` also plays events_every_choice, which picks Benches and stops work"
)]
mod common;

use af_cards::{pack::builtin_slice, use_row::Area};
use af_home::{
    command::{HomeAction, HomeCommand, HomeEvent, Prompt},
    data::HomeData,
    ids::PlotId,
    save::read_save,
    sim::HomeSim,
    testkit::{at, home_with, refusal, replay_events, set_measures},
    time::{DayPhase, HomeTick, dawn_of},
    trace::{HomeLog, replay_steps},
};
use af_sim::{fixed::aether, trace::print_recording};
use common::{Pick, Script};
use std::{
    fs,
    path::{Path, PathBuf},
};

const FEVER: &str = "fever-on-a-terrace";
/// The evening of day 20: tick 200 of the day, in its Night phase.
const NIGHT_OF_DAY_20: HomeTick = 4_760;
/// The last tick of day 23; the Fever card opens at the next dawn (V2 L1571).
const FEVER_EVE: HomeTick = 5_519;
/// Each staged save with the tick its log is played to, which its stage file names too.
const STAGED: [(&str, HomeTick); 3] = [
    ("night_hearth50", NIGHT_OF_DAY_20),
    ("night_hearth60", NIGHT_OF_DAY_20),
    ("events_fever_eve", FEVER_EVE),
];

/// A People Say on day 16, with Bench 1 readying Fallow Trim and no shelf placed yet.
fn on_day_16() -> Script {
    let mut script = Script::new();
    script.play_to_day16(Area::People, "PLA-2c.Planet");
    script
}

/// Places a shelf on each Plot at the current tick.
fn place_both_shelves(script: &mut Script) {
    let tick = script.sim.tick();
    let commands = [PlotId(0), PlotId(1)].map(|plot| HomeCommand {
        tick,
        action: HomeAction::PlaceShelf { plot },
    });
    script.sim.step(&commands);
    let refused = refusal(script.sim.events());
    assert_eq!(refused, None, "{commands:?} was refused");
    for command in commands {
        script.log.push(command);
    }
}

/// The play behind all three saves, up to `until`.
fn play_to(until: HomeTick) -> Script {
    let mut script = on_day_16();
    place_both_shelves(&mut script);
    script.answer("proof-hall-failure", "pay", Pick::Nothing);
    script.run_to(until);
    script
}

fn assert_evening_of_day_20(sim: &HomeSim, hearth: i32, lit: u8) {
    assert_eq!(
        (sim.tick(), sim.day(), sim.phase()),
        (NIGHT_OF_DAY_20, 20, DayPhase::Night)
    );
    assert_eq!(
        (sim.ledger().measures.hearth, sim.lit_boxes()),
        (hearth, lit)
    );
    assert!(!sim.blocked());
}

/// The first step ends day 23, and the second, the dawn of day 24, opens the card.
fn assert_the_fever_card_comes_at_the_next_dawn(mut sim: HomeSim) {
    assert_eq!((sim.tick(), sim.day()), (FEVER_EVE, 23));
    assert!(!sim.blocked());
    sim.step(&[]);
    assert_eq!((sim.tick(), sim.events()), (dawn_of(24), &[][..]));
    sim.step(&[]);
    let opened = HomeEvent::EventOpened { id: FEVER.into() };
    assert!(sim.events().contains(&opened), "{:?}", sim.events());
    assert_eq!(sim.ledger().prompts, [Prompt::Event { id: FEVER.into() }]);
}

#[test]
fn the_purse_of_day_16_pays_for_both_shelves() {
    let mut script = on_day_16();
    assert_eq!(script.sim.day(), 16);
    // 400 - 200 for Long Count + 15 dusks of 15 + 60 for the nets + 180 home from the match.
    assert_eq!(script.sim.ledger().aether, aether(665));
    place_both_shelves(&mut script);
    assert_eq!(script.sim.ledger().aether, aether(485)); // two shelves at 90 (V2 L1528)
}

#[test]
fn play_reaches_hearth_60_on_the_evening_of_day_20() {
    let script = play_to(NIGHT_OF_DAY_20);
    // 55 + 3 Season Board + 1 for each shelf (V2 L1537, L1546, L1528).
    assert_evening_of_day_20(&script.sim, 60, 32);
    let ledger = script.sim.ledger();
    assert_eq!(ledger.measures.guard, 59); // Season Board -1 (V2 L1546)
    // 485 + 5 dusks of 15 + 3 - 30 for the Proof Hall + 60 for the second nets round.
    assert_eq!(ledger.aether, aether(605));

    let (_, events) = replay_events(&script.log, NIGHT_OF_DAY_20);
    for plot in [PlotId(0), PlotId(1)] {
        assert!(at(&events, dawn_of(20), &HomeEvent::ShelfBuilt { plot }));
    }
}

#[test]
fn the_same_evening_at_hearth_50_lights_25_boxes() {
    let mut sim = play_to(NIGHT_OF_DAY_20).sim;
    let mut measures = sim.ledger().measures;
    measures.hearth = 50;
    set_measures(&mut sim, measures);
    assert_evening_of_day_20(&sim, 50, 25);
}

#[test]
fn the_play_to_day_23_ends_one_tick_before_the_day_of_the_fever_card() {
    assert_the_fever_card_comes_at_the_next_dawn(play_to(FEVER_EVE).sim);
}

/// `home-rerecord` stages a log on the installed pack, while `Script` plays without one.
#[test]
fn the_play_is_the_same_on_the_installed_pack() {
    let Script { sim, log, .. } = play_to(FEVER_EVE);
    let pack = builtin_slice().unwrap();
    let mut staged = home_with(HomeData::builtin().unwrap(), log.setup.clone(), Some(pack));
    replay_steps(&mut staged, &log, FEVER_EVE, |tick, sim| {
        assert_eq!(refusal(sim.events()), None, "tick {tick}");
    });
    assert_eq!(staged.tick(), sim.tick());
    let mut ledger = staged.ledger().clone();
    ledger.pack = None;
    assert_eq!(&ledger, sim.ledger());
}

fn staged_path(name: &str, extension: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../data/home/saves")
        .join(format!("{name}.{extension}"))
}

/// The staged save `name` on the pack it was made with.
fn load_staged(name: &str) -> HomeSim {
    let save = read_save(&staged_path(name, "ron")).unwrap_or_else(|e| panic!("{e}"));
    let installed = builtin_slice().unwrap();
    HomeSim::from_save(HomeData::builtin().unwrap(), save, Some(installed))
        .unwrap_or_else(|e| panic!("{name}: {e}"))
}

#[test]
fn the_night_saves_hold_hearth_50_and_60_on_the_evening_of_day_20() {
    let [dim, bright] = ["night_hearth50", "night_hearth60"].map(load_staged);
    assert_evening_of_day_20(&dim, 50, 25);
    assert_evening_of_day_20(&bright, 60, 32);
    let mut raised = dim.ledger().clone();
    raised.measures.hearth = 60;
    assert_eq!(&raised, bright.ledger());
}

#[test]
fn the_fever_eve_save_opens_the_fever_card_at_the_next_dawn() {
    assert_the_fever_card_comes_at_the_next_dawn(load_staged("events_fever_eve"));
}

#[test]
fn the_committed_staged_logs_hold_the_commands_of_the_play() {
    for (name, until) in STAGED {
        let path = staged_path(name, "log");
        let text = fs::read_to_string(&path).unwrap_or_else(|e| {
            panic!(
                "{}: {e}. Record it with record_staged_town_saves",
                path.display()
            )
        });
        let committed = HomeLog::from_text(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
        let played = play_to(until).log;
        assert_eq!(
            (committed.setup, committed.commands),
            (played.setup, played.commands),
            "{name}"
        );
    }
}

/// `af-headless home-rerecord --all` makes the saves from these logs and their stage files.
#[test]
#[ignore = "prints the logs of the three staged evenings"]
fn record_staged_town_saves() {
    for (name, until) in STAGED {
        let text = play_to(until).log.to_text();
        let lines: Vec<String> = text.lines().map(String::from).collect();
        print_recording(&format!("{name}.log"), &lines);
    }
}
