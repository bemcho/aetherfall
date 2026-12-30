//! Track the Trials of research topics and questions until the next dawn, independent of the
//! scene.

use af_home::{
    command::HomeEvent,
    data::HomeData,
    ledger::{Job, Ledger},
};
use bevy::prelude::*;

use super::{
    HomeSystems,
    driver::{HomeEventMsg, HomeGame},
};

pub(super) fn add_kite(app: &mut App) {
    app.init_resource::<KiteLifetime>().add_systems(
        Update,
        follow_the_trial
            .in_set(HomeSystems::Sync)
            .run_if(resource_exists::<HomeGame>),
    );
}

/// Several steps can land in one frame; their events apply in order. A project stays in
/// the ledger until its job ends, after its Trial, so a Trial still finds its job.
fn follow_the_trial(
    mut messages: MessageReader<HomeEventMsg>,
    game: Res<HomeGame>,
    mut lifetime: ResMut<KiteLifetime>,
) {
    let events: Vec<HomeEvent> = messages
        .read()
        .map(|message| message.event.clone())
        .collect();
    if !events.is_empty() {
        lifetime.apply(game.sim.ledger(), game.sim.data(), &events);
    }
}

#[derive(Resource, Default)]
pub struct KiteLifetime {
    visible: bool,
}

impl KiteLifetime {
    #[cfg(test)]
    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn reset(&mut self) {
        self.visible = false;
    }

    /// Apply events in emission order with the ledger from the same step. A
    /// Trial held at dawn stays visible because `DayBegan` comes first.
    pub fn apply(&mut self, ledger: &Ledger, data: &HomeData, events: &[HomeEvent]) {
        for event in events {
            match event {
                HomeEvent::DayBegan { .. } => self.reset(),
                HomeEvent::TrialHeld { project } => {
                    if let Some(project) = ledger.projects.get(project)
                        && flies_the_kite(&project.job, data)
                    {
                        self.visible = true;
                    }
                }
                _ => {}
            }
        }
    }
}

/// The kite is the Trial of a research topic and of a question.
fn flies_the_kite(job: &Job, data: &HomeData) -> bool {
    match job {
        Job::Research { discovery } => data.jobs.research.topic(discovery).is_some(),
        Job::AskQuestion => true,
        Job::MendingNets | Job::ReadyUse { .. } => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use af_cards::testkit::test_pack;
    use af_home::{
        ids::ProjectId,
        ledger::TrialManner,
        sim::HomeSim,
        testkit::{home, run_to_tick, start_day1},
        time::dawn_of,
        trace::{HomeLog, replay_steps},
    };

    use crate::home::{
        driver::HomeSpeed, home_app_mounting, library::question_homes::before_the_trial, reach_tick,
    };

    fn long_count_fixture() -> (HomeSim, HomeLog) {
        let log = HomeLog::from_text(include_str!(
            "../../../af_home/tests/fixtures/long_count_day10.log"
        ))
        .unwrap();
        let sim = HomeSim::new(HomeData::builtin().unwrap(), &log.setup, None).unwrap();
        (sim, log)
    }

    fn long_count_project(sim: &HomeSim) -> ProjectId {
        let bench = usize::from(sim.data().jobs.research.bench);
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
        // Every research topic flies the kite, so the job that flies none is not research.
        ledger.projects.get_mut(&nets).unwrap().job = Job::ReadyUse {
            use_id: "PLA-2c.Planet".into(),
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

    fn assert_trial_state(app: &mut App, active: bool) {
        let world = app.world_mut();
        assert_eq!(world.resource::<KiteLifetime>().is_visible(), active);
        // Only the Trial tracker is mounted here. Neither sail nor cord should exist.
        assert!(world.query::<&Mesh3d>().iter(world).next().is_none());
    }

    /// How Long Count's Trial was held, once that is settled.
    fn long_count_manner(app: &App) -> Option<TrialManner> {
        let ledger = app.world().resource::<HomeGame>().sim.ledger();
        ledger.trial_manners.get("PLA-2c").copied()
    }

    #[test]
    fn long_count_trial_tracks_until_dawn_without_meshes() {
        let mut sim = home();
        start_day1(&mut sim);
        run_to_tick(&mut sim, 960);
        let mut app = home_app_mounting(sim, add_kite);
        assert_trial_state(&mut app, false);
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;

        reach_tick(&mut app, 961);
        assert_trial_state(&mut app, true);

        // The Trial asks whether it is open to all, and pauses the clock for the answer (H3).
        assert_eq!(app.world().resource::<HomeGame>().speed, HomeSpeed::Paused);
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;
        reach_tick(&mut app, 1_200);
        assert_trial_state(&mut app, true);
        assert_eq!(long_count_manner(&app), None);
        reach_tick(&mut app, 1_201);
        assert_trial_state(&mut app, false);
        assert_eq!(long_count_manner(&app), Some(TrialManner::Closed));
    }

    #[test]
    fn question_trial_tracks_until_dawn_without_meshes() {
        let mut app = home_app_mounting(before_the_trial(test_pack()), add_kite);
        assert_trial_state(&mut app, false);
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;

        reach_tick(&mut app, dawn_of(20) + 1);
        assert_trial_state(&mut app, true);

        // The leads pause the clock at the Trial (H23).
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;
        reach_tick(&mut app, dawn_of(21));
        assert_trial_state(&mut app, true);
        reach_tick(&mut app, dawn_of(21) + 1);
        assert_trial_state(&mut app, false);
    }
}
