use crate::{
    command::{HomeAction, HomeCommand, HomeEvent, HomeRefusal, Prompt},
    data::HomeData,
    ledger::HomeState,
    sim::{HomeSetup, HomeSim},
    time::{Day, HomeTick, dawn_of},
};

pub fn home() -> HomeSim {
    home_with(
        HomeData::builtin().unwrap(),
        HomeSetup {
            age_seed: 1,
            fast_from_start: false,
        },
    )
}
pub fn home_with(data: HomeData, setup: HomeSetup) -> HomeSim {
    HomeSim::new(data, &setup).unwrap()
}
pub fn from_state(data: HomeData, setup: HomeSetup, state: HomeState) -> HomeSim {
    HomeSim::from_state(data, setup, state)
}
pub fn state_of(sim: &HomeSim) -> HomeState {
    HomeState {
        tick: sim.tick(),
        ledger: sim.ledger().clone(),
    }
}
pub fn act(sim: &mut HomeSim, action: HomeAction) -> Vec<HomeEvent> {
    sim.step(&[HomeCommand {
        tick: sim.tick(),
        action,
    }]);
    sim.events().to_vec()
}
pub fn act_nothing(sim: &mut HomeSim) -> Vec<HomeEvent> {
    sim.step(&[]);
    sim.events().to_vec()
}
pub fn dismiss_start_card(sim: &mut HomeSim) {
    sim.step(&[]);
    act(sim, HomeAction::Dismiss(Prompt::StartCard));
    assert_eq!(sim.tick(), 2);
}
pub fn run_to_tick(sim: &mut HomeSim, tick: HomeTick) {
    while sim.tick() < tick {
        assert!(
            !sim.blocked(),
            "home blocked at tick {}: {:?}",
            sim.tick(),
            sim.ledger().prompts
        );
        sim.step(&[]);
    }
}
pub fn run_to_dawn(sim: &mut HomeSim, day: Day) {
    run_to_tick(sim, dawn_of(day));
}
pub fn refusal(events: &[HomeEvent]) -> Option<HomeRefusal> {
    events.iter().find_map(|e| match e {
        HomeEvent::Refused { reason } => Some(*reason),
        _ => None,
    })
}
pub fn start_day1(sim: &mut HomeSim) {
    sim.step(&[]);
    sim.step(&[
        HomeCommand {
            tick: 1,
            action: HomeAction::Dismiss(Prompt::StartCard),
        },
        HomeCommand {
            tick: 1,
            action: HomeAction::Assign {
                bench: crate::ids::BenchId(0),
                job: crate::jobs::JobChoice::Research {
                    discovery: "PLA-2c".into(),
                },
            },
        },
    ]);
    assert_eq!(sim.tick(), 2);
    assert_eq!(refusal(sim.events()), None);
}
