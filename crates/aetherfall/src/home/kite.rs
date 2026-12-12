//! Visibility of the Long Count Trial kite.

use af_home::{
    command::HomeEvent,
    data::HomeData,
    ledger::{Job, Ledger},
};

#[derive(Default)]
pub struct KiteLifetime {
    visible: bool,
}

impl KiteLifetime {
    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn reset(&mut self) {
        self.visible = false;
    }

    /// Apply events in emission order with the ledger from the same step. A
    /// Long Count Trial at dawn stays visible because `DayBegan` comes first.
    pub fn apply(&mut self, ledger: &Ledger, data: &HomeData, events: &[HomeEvent]) {
        for event in events {
            match event {
                HomeEvent::DayBegan { .. } => self.reset(),
                HomeEvent::TrialHeld { project } => {
                    if let Some(project) = ledger.projects.get(project)
                        && let Job::Research { discovery } = &project.job
                        && discovery == &data.jobs.long_count.discovery
                    {
                        self.visible = true;
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use af_home::{
        ids::ProjectId,
        sim::HomeSim,
        trace::{HomeLog, replay_steps},
    };

    fn long_count_fixture() -> (HomeSim, HomeLog) {
        let log = HomeLog::from_text(include_str!(
            "../../../af_home/tests/fixtures/long_count_day10.log"
        ))
        .unwrap();
        let sim = HomeSim::new(HomeData::builtin().unwrap(), &log.setup).unwrap();
        (sim, log)
    }

    fn long_count_project(sim: &HomeSim) -> ProjectId {
        let bench = usize::from(sim.data().jobs.long_count.bench);
        sim.ledger().benches[bench].project.unwrap()
    }

    fn started_long_count() -> (HomeSim, HomeEvent) {
        let (mut sim, log) = long_count_fixture();
        replay_steps(&mut sim, &log, 2, |_, _| {});
        assert_eq!(sim.tick(), 2);
        let project = long_count_project(&sim);
        (sim, HomeEvent::TrialHeld { project })
    }

    #[test]
    fn kite_follows_event_order_at_dawn() {
        let (sim, trial) = started_long_count();
        let mut kite = KiteLifetime::default();

        kite.apply(
            sim.ledger(),
            sim.data(),
            &[HomeEvent::DayBegan { day: 5 }, trial.clone()],
        );
        assert!(kite.is_visible());

        kite.apply(
            sim.ledger(),
            sim.data(),
            &[trial, HomeEvent::DayBegan { day: 6 }],
        );
        assert!(!kite.is_visible());
    }

    #[test]
    fn kite_ignores_trials_for_unrelated_projects() {
        let (sim, trial) = started_long_count();
        let bench = usize::from(sim.data().jobs.mending_nets.fixed_bench);
        let nets = sim.ledger().benches[bench].project.unwrap();
        let unrelated = [
            HomeEvent::TrialHeld { project: nets },
            HomeEvent::TrialHeld {
                project: ProjectId(sim.ledger().next_project),
            },
        ];
        let mut kite = KiteLifetime::default();

        kite.apply(sim.ledger(), sim.data(), &unrelated);
        assert!(!kite.is_visible());

        let mut ledger = sim.ledger().clone();
        ledger.projects.get_mut(&nets).unwrap().job = Job::Research {
            discovery: "PLA-2d".into(),
        };
        kite.apply(&ledger, sim.data(), &unrelated);
        assert!(!kite.is_visible());

        kite.apply(&ledger, sim.data(), &[trial]);
        kite.apply(&ledger, sim.data(), &unrelated);
        assert!(kite.is_visible());
    }

    #[test]
    fn kite_reset_clears_visibility_without_dawn() {
        let (sim, trial) = started_long_count();
        let mut kite = KiteLifetime::default();
        assert!(!kite.is_visible());

        kite.apply(sim.ledger(), sim.data(), &[trial]);
        assert!(kite.is_visible());
        kite.reset();
        assert!(!kite.is_visible());
    }

    #[test]
    fn kite_is_visible_from_fixture_trial_until_next_dawn() {
        let (mut sim, log) = long_count_fixture();
        let mut kite = KiteLifetime::default();

        replay_steps(&mut sim, &log, 1202, |tick, sim| {
            match tick {
                960 => {
                    assert!(sim.events().contains(&HomeEvent::DayBegan { day: 5 }));
                    assert!(sim.events().contains(&HomeEvent::TrialHeld {
                        project: long_count_project(sim),
                    }));
                }
                1200 => assert!(sim.events().contains(&HomeEvent::DayBegan { day: 6 })),
                _ => {}
            }
            kite.apply(sim.ledger(), sim.data(), sim.events());
            assert_eq!(
                kite.is_visible(),
                (960..1200).contains(&tick),
                "tick {tick}"
            );
        });
        assert_eq!(sim.tick(), 1202);
    }
}
