//! The question at the close of the Month (HA 3.12, V3 L6060 and L6061): the fourth Aim, the purse
//! Aim's target, the sealed card and the Age seed.

use af_cards::{testkit::test_pack, use_row::Area};
use af_home::{
    command::HomeAction,
    data::HomeData,
    ids::BenchId,
    jobs::JobChoice,
    sim::{HomeSetup, HomeSim},
    summary::{Aim, Summary, summary_lines},
    testkit::{act, carried, home_with, refusal, run_quietly_to_tick, run_to_close, to_covenant},
    time::{Day, dawn_of},
};
use af_sim::ids::Faction;

/// Day 16 on the test pack and seed 1, after a Tidewarden Say for `area`: Bench 1 is free.
fn day16(area: Area) -> HomeSim {
    let setup = HomeSetup {
        age_seed: 1,
        fast_from_start: false,
    };
    let mut sim = home_with(HomeData::builtin().unwrap(), setup, Some(test_pack()));
    to_covenant(&mut sim, area, carried(Faction::Tidewardens));
    sim
}

/// Runs the dawn step of `day` as well, with the events answered quietly.
fn past_dawn(sim: &mut HomeSim, day: Day) {
    run_quietly_to_tick(sim, dawn_of(day) + 1);
}

fn assert_accepted(sim: &mut HomeSim, action: HomeAction) {
    let refused = refusal(&act(sim, action.clone()));
    assert_eq!(refused, None, "{action:?} at tick {}", sim.tick());
}

fn ask_about_weather(sim: &mut HomeSim) {
    let ask = HomeAction::Assign {
        bench: BenchId(0),
        job: JobChoice::AskQuestion {
            tag: "weather".into(),
        },
    };
    assert_accepted(sim, ask);
}

/// A weather question funded on day 16 under Season Tables: proved at the dusk of day 23.
fn asked() -> HomeSim {
    let mut sim = day16(Area::Science);
    ask_about_weather(&mut sim);
    sim
}

fn closed_summary(mut sim: HomeSim) -> Summary {
    run_to_close(&mut sim);
    assert_accepted(&mut sim, HomeAction::CloseMonth);
    sim.summary().expect("a closed Month has its summary")
}

#[test]
fn an_answered_question_meets_the_fourth_aim_and_seals_its_card() {
    // T11 (6)
    let s = closed_summary(asked());
    assert_eq!(
        s.aims.iter().map(|a| a.aim).collect::<Vec<_>>(),
        [Aim::Hearth, Aim::Guard, Aim::Purse, Aim::Question]
    );
    assert_eq!((s.aims[2].target, s.aims[3].met), (200, true));
    assert_eq!(s.sealed.as_deref(), Some("test:w2")); // the first lead, taken by default
    assert_eq!(s.age_seed, 1);
}

#[test]
fn a_month_with_no_question_keeps_the_purse_at_300_and_misses_the_fourth_aim() {
    let s = closed_summary(day16(Area::Science));
    assert_eq!(
        (s.aims[2].target, s.aims[3].met, s.sealed),
        (300, false, None)
    );
}

#[test]
fn a_question_funded_too_late_lowers_the_purse_aim_and_leaves_the_fourth_unticked() {
    let mut sim = day16(Area::People); // no Season Tables: the last day to ask is 36
    past_dawn(&mut sim, 37);
    // The older job takes the 2 bench-days of day 42's Old script (V2 L1576).
    let mend_the_nets = HomeAction::Assign {
        bench: BenchId(1),
        job: JobChoice::MendingNets,
    };
    assert_accepted(&mut sim, mend_the_nets);
    ask_about_weather(&mut sim);
    let s = closed_summary(sim);
    assert_eq!((s.aims[2].target, s.aims[3].met), (200, false)); // H21
    assert_eq!(s.sealed, None); // a lead is picked by default, but never proved
}

#[test]
fn the_summary_lines_end_with_the_question_the_sealed_card_and_the_seed() {
    let lines = summary_lines(&closed_summary(asked()));
    assert_eq!(
        lines[lines.len() - 3..],
        [
            "aim question 1 of 1 met",
            "sealed test:w2",
            "age_seed 0x0000000000000001"
        ]
    );
    let question_lines = lines.iter().filter(|l| l.starts_with("aim question"));
    assert_eq!(question_lines.count(), 1);
}
