use af_cards::{testkit::test_pack, use_row::Area};
use af_home::{
    command::{HomeAction, HomeCommand, HomeEvent, HomeRefusal, Prompt},
    data::HomeData,
    ids::BenchId,
    jobs::JobChoice,
    ledger::{DiscoveryState, Job},
    sim::{HomeSetup, HomeSim},
    testkit::{act, carried, home_with, refusal, to_covenant},
    time::{HomeTick, dusk_of},
    trace::{HomeLog, replay_steps},
};
use af_sim::{fixed::aether, ids::Faction};

const BENCH_1: BenchId = BenchId(0);
const BENCH_2: BenchId = BenchId(1);
const LONG_COUNT: &str = "PLA-2c";

#[test]
fn research_refusals_preserve_both_benches_across_steps() {
    let mut sim = new_home();
    sim.step(&[]);
    sim.step(&[command(&sim, HomeAction::Dismiss(Prompt::StartCard))]);

    let nets = sim.ledger().benches[1].project.expect("fixed nets job");
    assert_eq!(sim.ledger().projects[&nets].job, Job::MendingNets);
    assert_refused(&mut sim, research(BENCH_2), HomeRefusal::WrongBench);

    let cost = sim.data().entry(LONG_COUNT).unwrap().cost.unwrap();
    let balance = sim.ledger().aether;
    let assign = research(BENCH_1);
    assert_eq!(sim.check(&assign), Ok(()));
    sim.step(&[command(&sim, assign)]);
    assert!(sim.events().is_empty());
    let project = sim.ledger().benches[0].project.expect("Long Count project");
    assert_eq!(sim.ledger().aether, balance - aether(cost.aether.into()));
    assert_eq!(
        sim.ledger().projects[&project].aether_paid,
        aether(cost.aether.into())
    );
    assert_eq!(
        sim.ledger().discoveries[LONG_COUNT],
        DiscoveryState::Running
    );

    advance_to(&mut sim, dusk_of(1) + 1);
    assert_eq!(sim.ledger().benches[1].project, Some(nets));
    assert_eq!(sim.ledger().projects[&nets].done, 1);
    assert_eq!(sim.ledger().projects[&project].done, 1);
    assert_refused(&mut sim, research(BENCH_1), HomeRefusal::BenchBusy);
    assert_refused(&mut sim, research(BENCH_2), HomeRefusal::WrongBench);
}

#[test]
fn the_question_and_the_nets_are_refused_in_the_other_hall_and_a_use_is_readied_in_both() {
    // Owner decision 2026-12-15 (R-HALL): on day 16, with both Benches idle.
    let setup = new_home().setup().clone();
    let mut sim = home_with(HomeData::builtin().unwrap(), setup, Some(test_pack()));
    to_covenant(&mut sim, Area::People, carried(Faction::Tidewardens));
    let stopped = act(&mut sim, HomeAction::Stop { bench: BENCH_2 });
    assert_eq!(refusal(&stopped), None);

    let assign = |bench, job: &JobChoice| HomeAction::Assign {
        bench,
        job: job.clone(),
    };
    let ask = JobChoice::AskQuestion {
        tag: "weather".into(),
    };
    for (job, own_hall, other_hall) in [
        (JobChoice::MendingNets, BENCH_2, BENCH_1),
        (ask, BENCH_1, BENCH_2),
    ] {
        assert_refused(&mut sim, assign(other_hall, &job), HomeRefusal::WrongBench);
        assert_eq!(sim.check(&assign(own_hall, &job)), Ok(()), "{job:?}");
    }

    let ready = JobChoice::ReadyUse {
        use_id: "PLA-2c.Planet".into(),
    };
    for hall in [BENCH_1, BENCH_2] {
        assert_eq!(sim.check(&assign(hall, &ready)), Ok(()), "{hall:?}");
    }
}

#[test]
fn held_research_commands_replay_through_stop_resume_and_proof() {
    let mut live = new_home();
    let mut log = HomeLog::new(live.data().hash(), None, live.setup().clone());
    let cost = live.data().entry(LONG_COUNT).unwrap().cost.unwrap();
    assert_eq!(cost.headroom_lp, 20);

    live.step(&[]);
    record_held(&mut live, &mut log, HomeAction::Dismiss(Prompt::StartCard));
    record_held(&mut live, &mut log, research(BENCH_1));
    let project = live.ledger().benches[0]
        .project
        .expect("Long Count project");

    let stopped_at = dusk_of(2);
    advance_to(&mut live, stopped_at);
    let paid = live.ledger().projects[&project].aether_paid;
    let balance = live.ledger().aether;
    record_held(&mut live, &mut log, HomeAction::Stop { bench: BENCH_1 });
    assert_eq!(live.events(), [HomeEvent::BenchFree { bench: BENCH_1 }]);
    assert_eq!(live.ledger().benches[0].project, None);
    assert_eq!(live.ledger().projects[&project].bench, None);
    assert_eq!(live.ledger().aether, balance);
    let paused = live.ledger().clone();
    record_held(&mut live, &mut log, research(BENCH_2));
    let wrong_bench = HomeEvent::Refused {
        reason: HomeRefusal::WrongBench,
    };
    assert_eq!(live.events(), std::slice::from_ref(&wrong_bench));
    assert_eq!(live.ledger(), &paused);

    live.step(&[]);
    assert_eq!(live.ledger().projects[&project].done, 1);
    // The purse uses the Running discovery and its data row for the LP hold, even while paused.
    assert_eq!(
        live.ledger().discoveries[LONG_COUNT],
        DiscoveryState::Running
    );
    let after_stopped_dusk = (live.tick(), live.state_hash());

    let balance = live.ledger().aether;
    record_held(&mut live, &mut log, research(BENCH_1));
    assert!(live.events().is_empty());
    assert_eq!(live.ledger().benches[0].project, Some(project));
    let resumed = &live.ledger().projects[&project];
    assert_eq!(
        (resumed.bench, resumed.done, resumed.aether_paid),
        (Some(BENCH_1), 1, paid)
    );
    assert_eq!(live.ledger().aether, balance);

    let proof_tick = dusk_of(cost.bench_days + 1);
    advance_to(&mut live, proof_tick);
    assert_eq!(live.ledger().projects[&project].done, cost.bench_days - 1);
    assert_eq!(
        live.ledger().discoveries[LONG_COUNT],
        DiscoveryState::Running
    );
    live.step(&[]);
    assert!(live.events().contains(&HomeEvent::ProjectDone {
        project,
        job: Job::Research {
            discovery: LONG_COUNT.into()
        },
    }));
    assert_eq!(
        live.ledger().discoveries[LONG_COUNT],
        DiscoveryState::Proved
    );
    assert!(!live.ledger().projects.contains_key(&project));
    assert_eq!(live.ledger().benches[0].project, None);

    let proved = live.ledger().clone();
    record_held(&mut live, &mut log, research(BENCH_1));
    let not_offered = HomeEvent::Refused {
        reason: HomeRefusal::NotOffered,
    };
    assert_eq!(live.events(), std::slice::from_ref(&not_offered));
    assert_eq!(live.ledger(), &proved);
    live.step(&[]);

    let log = HomeLog::from_text(&log.to_text()).unwrap();
    let mut replay = HomeSim::new(HomeData::builtin().unwrap(), &log.setup, None).unwrap();
    replay_steps(&mut replay, &log, live.tick(), |tick, replay| {
        if tick == stopped_at {
            assert!(
                replay
                    .events()
                    .starts_with(&[HomeEvent::BenchFree { bench: BENCH_1 }, wrong_bench.clone()])
            );
            assert_eq!((replay.tick(), replay.state_hash()), after_stopped_dusk);
        } else if tick == proof_tick + 1 {
            assert_eq!(replay.events(), std::slice::from_ref(&not_offered));
        }
    });
    assert_eq!(replay.tick(), live.tick());
    assert_eq!(replay.state_hash(), live.state_hash());
}

fn new_home() -> HomeSim {
    HomeSim::new(
        HomeData::builtin().unwrap(),
        &HomeSetup {
            age_seed: 1,
            fast_from_start: false,
        },
        None,
    )
    .unwrap()
}

fn research(bench: BenchId) -> HomeAction {
    HomeAction::Assign {
        bench,
        job: JobChoice::Research {
            discovery: LONG_COUNT.into(),
        },
    }
}

fn command(sim: &HomeSim, action: HomeAction) -> HomeCommand {
    HomeCommand {
        tick: sim.tick(),
        action,
    }
}

fn assert_refused(sim: &mut HomeSim, action: HomeAction, reason: HomeRefusal) {
    let before = sim.ledger().clone();
    assert_eq!(sim.check(&action), Err(reason));
    sim.step(&[command(sim, action)]);
    assert_eq!(sim.events(), [HomeEvent::Refused { reason }]);
    assert_eq!(sim.ledger(), &before);
}

fn record_held(sim: &mut HomeSim, log: &mut HomeLog, action: HomeAction) {
    let command = command(sim, action);
    sim.apply_held(std::slice::from_ref(&command));
    assert_eq!(sim.tick(), command.tick);
    log.push(command);
}

fn advance_to(sim: &mut HomeSim, tick: HomeTick) {
    while sim.tick() < tick {
        let before = sim.tick();
        sim.step(&[]);
        assert_eq!(sim.tick(), before + 1);
    }
    assert_eq!(sim.tick(), tick);
}
