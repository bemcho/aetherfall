//! Three scripted first Months that together take every choice of every event they have (HA 5.2,
//! M17 Task 6). `next_month.rs` takes the choices of the events that come later.
//! `record_events_every_choice` prints their fixtures, which `golden.rs` replays.

mod common;

use af_cards::use_row::Area;
use af_home::{
    command::{HomeAction, HomeEvent},
    data::HomeData,
    events,
    ids::BenchId,
    ledger::{Job, Ledger},
    testkit::{home, replay_events},
    time::{Day, HomeTick, dawn_of, dusk_of},
    trace::{home_hashes_text, run_log},
};
use af_sim::{fixed::aether, trace::print_recording};
use common::{Pick, Script};
use std::{collections::BTreeSet, fs, path::Path};

const BENCH_1: BenchId = BenchId(0);
const BENCH_2: BenchId = BenchId(1);
/// The dawns the five cards open on (V2 L1570 to L1576), in the order of `Month::answers`.
const EVENT_DAYS: [Day; 5] = [19, 24, 30, 38, 42];

/// The dawn after the last event, where every log ends.
fn log_end() -> HomeTick {
    dawn_of(43)
}

/// One Month as played, and what must come of it.
struct Month {
    fixture: &'static str,
    /// The area of the Say, whose use is built on day 16.
    say: Area,
    /// The use Bench 1 readies from day 16; it readies the other one next.
    ready: &'static str,
    /// Event id, choice id and pick, in day order.
    answers: [(&'static str, &'static str, Pick); 5],
    stops_work_on: Option<Day>,
    echo_day: Option<Day>,
    /// The Bench, the day it is back and the whole Aether it is paid.
    benches_back: &'static [(BenchId, Day, i64)],
    /// The days at whose dusk a nets round is done.
    nets_done: &'static [Day],
    /// The days at whose dusk a use is readied.
    uses_readied: &'static [Day],
    hearth: i32,
    guard: i32,
}

// Hearth starts at 55 and Guard at 60 (V2 L1537). A nets round takes 10 bench-days and a use 5,
// or 8 and 4 when started under Season Tables (V2 L1539, L1546); the first nets round is done at
// the dusk of day 10 and the second starts there.
const MONTHS: [Month; 3] = [
    Month {
        fixture: "events_every_choice_a",
        say: Area::People,
        ready: "PLA-2c.Planet",
        answers: [
            ("proof-hall-failure", "pay", Pick::Nothing),
            ("fever-on-a-terrace", "courier", Pick::Nothing),
            ("mist-net-tear", "mend", Pick::Bench(BENCH_1)),
            ("lantern-bloom", "nets", Pick::Bench(BENCH_2)),
            ("old-script-found", "give", Pick::FirstRunning),
        ],
        stops_work_on: None,
        echo_day: Some(35), // People sets Open Almanac (V2 L1547, L1548)
        benches_back: &[
            (BENCH_1, 32, 0),  // 2 days from day 30 (V2 L1572)
            (BENCH_2, 41, 45), // 3 days from day 38, for 45 Aether (V2 L1575)
        ],
        // The round of day 31 has 7 bench-days by day 37 and 8 at the dusk of day 41: Old
        // script's 2 finish it on day 42, where it would have run to day 43.
        nets_done: &[10, 20, 30, 42],
        uses_readied: &[20, 25],
        hearth: 59, // Season Board +3 (V2 L1546), the Echo +1 (V2 L1548)
        guard: 59,  // Season Board -1 (V2 L1546)
    },
    Month {
        fixture: "events_every_choice_b",
        say: Area::Science,
        ready: "PLA-2c.People",
        answers: [
            ("proof-hall-failure", "lose-days", Pick::Nothing),
            ("fever-on-a-terrace", "nurse", Pick::Bench(BENCH_2)),
            ("mist-net-tear", "leave", Pick::Nothing),
            ("lantern-bloom", "pass", Pick::Nothing),
            ("old-script-found", "give", Pick::FirstRunning),
        ],
        stops_work_on: None,
        echo_day: None,
        benches_back: &[(BENCH_2, 27, 0)], // 3 days from day 24 (V2 L1571)
        // The second round leads with 8 bench-days on day 19, so it loses the 2 and ends on day
        // 22, not 20. The third starts on day 23 and nursing takes the dusks of days 24 to 26.
        nets_done: &[10, 22, 33, 41],
        uses_readied: &[19, 23],
        hearth: 55, // the torn net's -1 of day 30 is given back on day 40 (V2 L1572)
        guard: 61,  // Season Tables +1 (V2 L1546)
    },
    Month {
        fixture: "events_every_choice_c",
        say: Area::Planet,
        ready: "PLA-2c.Science",
        answers: [
            ("proof-hall-failure", "pay", Pick::Nothing),
            ("fever-on-a-terrace", "nothing", Pick::Nothing),
            ("mist-net-tear", "mend", Pick::Bench(BENCH_2)),
            ("lantern-bloom", "pass", Pick::Nothing),
            ("old-script-found", "give", Pick::Nothing), // no job runs to pick (H12)
        ],
        stops_work_on: Some(41),
        echo_day: None,
        benches_back: &[(BENCH_2, 32, 0)], // 2 days from day 30 (V2 L1572)
        // The third round lacks one bench-day when Bench 2 goes away; the fourth, of day 33, is
        // stopped on day 41 with 8.
        nets_done: &[10, 20, 32],
        uses_readied: &[20, 25],
        hearth: 53, // Fallow Trim -1 (V2 L1546), the fever's -1 on day 29 (V2 L1571)
        guard: 62,  // Fallow Trim +2 (V2 L1546)
    },
];

fn play(month: &Month) -> Script {
    let mut script = Script::new();
    script.play_to_day16(month.say, month.ready);
    let [earlier @ .., (id, choice, pick)] = month.answers;
    for (id, choice, pick) in earlier {
        script.answer(id, choice, pick);
    }
    if let Some(day) = month.stops_work_on {
        script.run_to(dawn_of(day) + 1);
        script.stop_work();
    }
    script.answer(id, choice, pick);
    script.run_to(log_end());
    script
}

#[test]
fn every_choice_of_a_first_months_events_is_taken_in_one_of_the_months() {
    let first_month = home();
    let mut offered = BTreeSet::new();
    for placed in first_month.schedule().events() {
        let event = events::event(first_month.data(), &placed.id).unwrap();
        for choice in &event.choices {
            offered.insert((event.id.clone(), choice.id.clone()));
        }
    }
    let logs = MONTHS.each_ref().map(|month| play(month).log);
    let taken: BTreeSet<_> = logs
        .iter()
        .flat_map(|log| &log.commands)
        .filter_map(|command| match &command.action {
            HomeAction::AnswerEvent { id, choice, .. } => Some((id.clone(), choice.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(taken, offered);
}

#[test]
fn events_every_choice_keeps_its_key_events_and_numbers() {
    for month in &MONTHS {
        let script = play(month);
        let (sim, events) = replay_events(&script.log, log_end());
        let name = month.fixture;
        assert_eq!(sim.state_hash(), script.sim.state_hash(), "{name}");
        assert_cards(month, &events);
        assert_echo(month, &events);
        assert_benches_back(month, &events);
        assert_jobs_done(month, &events);
        let measures = sim.ledger().measures;
        assert_eq!(
            (measures.hearth, measures.guard),
            (month.hearth, month.guard),
            "{name}"
        );
        let (after_the_say, _) = replay_events(&script.log, dawn_of(17));
        assert_eq!(trust(sim.ledger()), trust(after_the_say.ledger()), "{name}"); // V2 L1233
    }
}

type Events = [(HomeTick, HomeEvent)];

/// What `read` finds in the events, each with the tick of the step that raised it.
fn found<T>(events: &Events, read: impl Fn(&HomeEvent) -> Option<T>) -> Vec<(HomeTick, T)> {
    events
        .iter()
        .filter_map(|(tick, event)| Some((*tick, read(event)?)))
        .collect()
}

/// Each card opens at its dawn and is answered one tick later, and no other opens.
fn assert_cards(month: &Month, events: &Events) {
    let opened = found(events, |event| match event {
        HomeEvent::EventOpened { id } => Some(id.clone()),
        _ => None,
    });
    let answered = found(events, |event| match event {
        HomeEvent::EventAnswered { id, choice } => Some((id.clone(), choice.clone())),
        _ => None,
    });
    let days = EVENT_DAYS.into_iter().zip(month.answers);
    let (opens, answers): (Vec<_>, Vec<_>) = days
        .map(|(day, (id, choice, _))| {
            let dawn = dawn_of(day);
            let answer = (id.to_owned(), choice.to_owned());
            ((dawn, id.to_owned()), (dawn + 1, answer))
        })
        .unzip();
    assert_eq!(opened, opens, "{}", month.fixture);
    assert_eq!(answered, answers, "{}", month.fixture);
}

fn assert_echo(month: &Month, events: &Events) {
    let fired = found(events, |event| {
        matches!(event, HomeEvent::EchoFired).then_some(())
    });
    let expected: Vec<_> = month
        .echo_day
        .map(|day| (dawn_of(day), ()))
        .into_iter()
        .collect();
    assert_eq!(fired, expected, "{}", month.fixture);
}

fn assert_benches_back(month: &Month, events: &Events) {
    let back = found(events, |event| match *event {
        HomeEvent::BenchBack { bench, paid } => Some((bench, paid)),
        _ => None,
    });
    let expected: Vec<_> = month
        .benches_back
        .iter()
        .map(|&(bench, day, paid)| (dawn_of(day), (bench, aether(paid))))
        .collect();
    assert_eq!(back, expected, "{}", month.fixture);
}

/// The days away, lost and given show in the dusks at which the jobs are done.
fn assert_jobs_done(month: &Month, events: &Events) {
    let done_at = |is_counted: fn(&Job) -> bool| -> Vec<HomeTick> {
        let done = found(events, |event| match event {
            HomeEvent::ProjectDone { job, .. } => is_counted(job).then_some(()),
            _ => None,
        });
        done.into_iter().map(|(tick, ())| tick).collect()
    };
    let nets = done_at(|job| *job == Job::MendingNets);
    let readied = done_at(|job| matches!(job, Job::ReadyUse { .. }));
    assert_eq!(nets, dusks(month.nets_done), "{}", month.fixture);
    assert_eq!(readied, dusks(month.uses_readied), "{}", month.fixture);
}

fn dusks(days: &[Day]) -> Vec<HomeTick> {
    days.iter().map(|&day| dusk_of(day)).collect()
}

fn trust(ledger: &Ledger) -> (i32, i32) {
    (ledger.trust.tidewardens, ledger.trust.ironcrown)
}

#[test]
fn the_committed_event_logs_are_what_the_months_play() {
    for month in &MONTHS {
        let committed = read_log(month.fixture);
        assert_eq!(committed, play(month).log.to_text(), "{}", month.fixture);
    }
}

fn read_log(fixture: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(format!("{fixture}.log"));
    fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "{}: {e}. Record it with record_events_every_choice",
            path.display()
        )
    })
}

#[test]
#[ignore = "prints the three events_every_choice recordings"]
fn record_events_every_choice() {
    for month in &MONTHS {
        let log = play(month).log;
        let hashes = run_log(HomeData::builtin().unwrap(), None, &log, log_end());
        print_text(&format!("{}.log", month.fixture), &log.to_text());
        print_text(
            &format!("{}.hashes", month.fixture),
            &home_hashes_text(&hashes),
        );
    }
}

/// Prints `TRACE <tag> <line>` for every line of `text`.
fn print_text(tag: &str, text: &str) {
    let lines: Vec<String> = text.lines().map(String::from).collect();
    print_recording(tag, &lines);
}
