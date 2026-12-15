//! The day-16 Say in V2 14.2's order (M13 Task 5). Every report here is an explicit testkit
//! report (todo-new.md, "M12 deferred battle scope").

use af_cards::use_row::{Area, Field};
use af_home::{
    command::{HomeAction, HomeEvent, HomeRefusal, Prompt},
    data::HomeData,
    ledger::{DiscoveryState, EchoState, Rider},
    sim::{HomeSetup, HomeSim},
    testkit,
    time::{dawn_of, dusk_of},
    weighing::{ResultName, WeighingReport},
};
use af_sim::{
    fixed::aether,
    ids::Faction::{Ironcrown as Ir, Tidewardens as Tw},
    outcome::EndReason,
};

/// A home that filed `area`, reached the gate and recorded `report`: the Say has run.
fn say(area: Area, report: WeighingReport) -> HomeSim {
    let mut sim = testkit::home();
    testkit::to_gate(&mut sim, area);
    testkit::act(&mut sim, HomeAction::RecordWeighing(report));
    sim
}

/// The event's variant name: its Debug text up to the first space, `(` or `{`.
fn kind(event: &HomeEvent) -> String {
    let text = format!("{event:?}");
    let end = text.find([' ', '(', '{']).unwrap_or(text.len());
    text[..end].to_owned()
}

#[test]
fn the_say_follows_v2_14_2s_order() {
    let mut sim = testkit::home();
    testkit::to_gate(&mut sim, Area::People);
    let ev = testkit::act(&mut sim, HomeAction::RecordWeighing(testkit::report_a()));
    let say: Vec<String> = ev
        .iter()
        .map(kind)
        .skip_while(|k| *k != "SayRead")
        .collect();
    assert_eq!(
        say,
        [
            "SayRead",
            "UseBuilt",
            "MeasureMoved",
            "MeasureMoved",
            "MarkSet",
            "TrustMoved",
            "TrustMoved",
            "AetherBanked",
            "BenchFree",
            "BenchFree",
            "PromptOpened"
        ]
    );
}

#[test]
fn people_named_and_won_sets_open_almanac_and_queues_the_echo_for_day_35() {
    let sim = say(Area::People, testkit::report_a());
    assert!(sim.ledger().marks.contains("Open Almanac"));
    assert_eq!(sim.ledger().echo, EchoState::Queued { day: 35 });
}

#[test]
fn planet_and_science_set_no_mark() {
    for area in [Area::Planet, Area::Science] {
        let sim = say(area, testkit::report_a());
        assert!(sim.ledger().marks.is_empty());
        assert_eq!(sim.ledger().echo, EchoState::NotQueued);
    }
}

#[test]
fn a_weighed_close_lights_15_rings_whichever_side_lost() {
    // V2 L1544, L1569
    let tw_lost = say(Area::Planet, testkit::report_c());
    let close_ir_loss = testkit::report(
        Some(Tw),
        EndReason::Timeout,
        (1050, 525), // 525 x 2 = 1050: close
        (4, 2),
        (0, 0),
        (200, 100),
    );
    let ir_lost = say(Area::People, close_ir_loss);
    for sim in [tw_lost, ir_lost] {
        let c = sim.ledger().covenant.clone().unwrap();
        assert_eq!(
            (c.rider, c.length_days, c.rings_left, c.weighed),
            (Some(Rider::Shorten), 15, 15, true)
        );
    }
}

#[test]
fn a_default_shorten_shortens_a_carried_covenant() {
    // V2 L1612: the T14 remedy, a change of data only (HA 3.9, 4.4)
    let mut data = HomeData::builtin().unwrap();
    data.covenant.default_rider = Some(Rider::Shorten);
    let mut sim = testkit::home_with(
        data,
        HomeSetup {
            age_seed: 1,
            fast_from_start: false,
        },
        None,
    );
    testkit::to_gate(&mut sim, Area::People);
    let ev = testkit::act(&mut sim, HomeAction::RecordWeighing(testkit::report_a()));
    assert_eq!(
        sim.ledger().weighing.as_ref().unwrap().result,
        Some(ResultName::Carried)
    );
    let c = sim.ledger().covenant.clone().unwrap();
    assert_eq!(
        (c.rider, c.length_days, c.rings_left, c.weighed),
        (Some(Rider::Shorten), 15, 15, true)
    );
    // loser_with_rider 0 is left out
    assert!(
        !ev.iter()
            .any(|e| matches!(e, HomeEvent::TrustMoved { faction: Ir, .. }))
    );
}

#[test]
fn a_draw_adopts_the_players_tender_with_shorten() {
    // V2 L1543, R75
    let sim = say(Area::Planet, testkit::report_d());
    let c = sim.ledger().covenant.clone().unwrap();
    assert_eq!(
        (c.area, c.say_holder, c.rider, c.rings_left, c.weighed),
        (Area::Planet, Tw, Some(Rider::Shorten), 15, false)
    );
    let dissents = sim.ledger().dissents;
    assert_eq!((dissents.tidewardens, dissents.ironcrown), (0, 0));
    assert_eq!(sim.ledger().tally_line.clone().unwrap().say_holder, None);
}

#[test]
fn if_ironcrown_holds_the_say_the_tidewardens_are_first_holders() {
    // V2 L1545, R67
    let sim = say(Area::People, testkit::report_b());
    let c = sim.ledger().covenant.clone().unwrap();
    assert_eq!(
        (c.say_holder, c.area, c.use_id.as_str()),
        (Ir, Area::Science, "PLA-2c.Science")
    );
    assert_eq!(c.first_holders, vec![Ir, Tw]);
}

#[test]
fn the_say_banks_the_hold_frees_both_benches_and_unlocks_3x() {
    let mut sim = testkit::home();
    testkit::to_gate(&mut sim, Area::People);
    let before = sim.ledger().aether;
    assert!(!sim.fast_allowed());
    testkit::act(&mut sim, HomeAction::RecordWeighing(testkit::report_a()));
    assert_eq!(sim.ledger().aether - before, aether(300));
    assert!(sim.fast_allowed());
    assert_eq!(
        sim.ledger().discoveries["PLA-2c"],
        DiscoveryState::Covenanted
    );
}

#[test]
fn the_say_records_the_dissent_the_notes_and_the_tally_line() {
    let sim = say(Area::People, testkit::report_a());
    let l = sim.ledger();
    assert_eq!((l.dissents.tidewardens, l.dissents.ironcrown), (0, 1));
    assert_eq!(
        (l.notes[&(Tw, Field::PLA)], l.notes[&(Ir, Field::ENG)]),
        (3, 2)
    );
    let t = l.tally_line.clone().unwrap();
    assert_eq!(
        (
            t.day,
            t.result,
            t.say_holder,
            t.tenders[0].area,
            t.tenders[1].area
        ),
        (
            15,
            ResultName::Carried,
            Some(Tw),
            Area::People,
            Area::Science
        )
    );
    assert_eq!((t.standing.tidewardens, t.standing.ironcrown), (1050, 450));
}

#[test]
fn the_say_runs_once_even_if_the_report_comes_twice() {
    let mut sim = say(Area::People, testkit::report_a());
    let hash = sim.state_hash();
    // The Say card holds the clock, and it does not take a report (HA 3.15 item 2).
    let ev = testkit::act(&mut sim, HomeAction::RecordWeighing(testkit::report_a()));
    assert_eq!(testkit::refusal(&ev), Some(HomeRefusal::Blocked));
    assert_eq!(sim.state_hash(), hash);
    testkit::act(&mut sim, HomeAction::Dismiss(Prompt::Say));
    // With no card open the gate is gone.
    let ev = testkit::act(&mut sim, HomeAction::RecordWeighing(testkit::report_a()));
    assert_eq!(testkit::refusal(&ev), Some(HomeRefusal::NoGate));
    testkit::run_to_dawn(&mut sim, 17);
    assert_eq!(sim.ledger().built.len(), 1);
}

#[test]
fn the_dusk_of_day_16_banks_the_covenant_income() {
    let mut sim = say(Area::People, testkit::report_a());
    testkit::act(&mut sim, HomeAction::Dismiss(Prompt::Say));
    testkit::run_to_tick(&mut sim, dusk_of(16));
    let before = sim.ledger().aether;
    testkit::run_to_tick(&mut sim, dusk_of(16) + 1);
    // 15 a day and People's 3 (V2 L1536, L3393)
    assert_eq!(sim.ledger().aether - before, aether(18));
}

#[test]
fn one_ring_burns_at_each_dawn_from_day_17() {
    // C7; HA 3.15, dawn item 5
    let mut sim = say(Area::People, testkit::report_a());
    testkit::act(&mut sim, HomeAction::Dismiss(Prompt::Say));
    testkit::run_to_tick(&mut sim, dawn_of(17) + 1);
    assert_eq!(sim.ledger().covenant.as_ref().unwrap().rings_left, 29);
    testkit::run_to_tick(&mut sim, dawn_of(18) + 1);
    assert_eq!(sim.ledger().covenant.as_ref().unwrap().rings_left, 28);
}
