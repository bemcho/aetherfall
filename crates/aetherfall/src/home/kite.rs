//! The Trial kite: up on its line off the rim from the Trial of Long Count (V2 L1538) or of a
//! question (V3 L6055) to the next dawn.

use std::f32::consts::TAU;

use af_home::{
    command::HomeEvent,
    data::HomeData,
    ledger::{Job, Ledger},
};
use bevy::prelude::*;

use super::{
    HomeScene, HomeSystems, OldCity,
    driver::{HomeEventMsg, HomeGame, HomeLook},
    layout::KiteLayout,
    scene::{map_point, mesh_box},
};
use crate::ui_feedback::ReduceMotion;

const KITE_CLOTH: Color = Color::srgb(0.72, 0.30, 0.22);
const KITE_CORD: Color = Color::srgb(0.85, 0.82, 0.74);
const KITE_SIZE_M: Vec3 = Vec3::new(8.0, 10.0, 1.0);
const CORD_THICKNESS_M: f32 = 0.4;
// The kite rides a few metres up and down on its line (V2 L1538).
const BOB_M: f32 = 2.0;
const BOB_PERIOD_S: f32 = 4.0;

/// The Trial kite's root: its sail and its cord despawn with it.
#[derive(Component)]
pub struct Kite;

/// The kite's sail, bobbing about where the cord holds it.
#[derive(Component)]
struct KiteSail {
    rest: Vec3,
}

/// Follows the Home events into `KiteLifetime` and keeps one kite up while it says so, in
/// `HomeSystems::Sync`.
pub(super) fn add_kite(app: &mut App) {
    app.init_resource::<KiteLifetime>().add_systems(
        Update,
        (follow_the_trial, fly_the_kite, bob_the_kite)
            .chain()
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

/// Spawns the kite when `KiteLifetime` shows it and none flies, and takes it down when not.
fn fly_the_kite(
    mut commands: Commands,
    lifetime: Res<KiteLifetime>,
    look: Res<HomeLook>,
    kites: Query<Entity, With<Kite>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if lifetime.is_visible() {
        if kites.is_empty() {
            let kite = &look.table.kite;
            let ground_alt_m = look
                .table
                .ground_height_m(kite.at_m.map(|metres| metres as f32));
            spawn_kite(
                &mut commands,
                kite,
                ground_alt_m,
                &mut meshes,
                &mut materials,
            );
        }
    } else {
        for kite in &kites {
            commands.entity(kite).despawn();
        }
    }
}

fn spawn_kite(
    commands: &mut Commands,
    kite: &KiteLayout,
    ground_alt_m: f32,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let (rim, sail) = kite_points(kite, ground_alt_m);
    let cube = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let cloth = materials.add(KITE_CLOTH);
    let cord = materials.add(KITE_CORD);
    commands.spawn((
        Kite,
        HomeScene,
        OldCity,
        Transform::IDENTITY,
        Visibility::Inherited,
        children![
            (
                KiteSail { rest: sail },
                mesh_box(
                    &cube,
                    &cloth,
                    Transform::from_translation(sail).with_scale(KITE_SIZE_M),
                ),
            ),
            mesh_box(&cube, &cord, cord_pose(rim, sail)),
        ],
    ));
}

/// Where the cord meets the rim at `kite.at_m`, and where the sail flies: `line_m` of cord
/// rising `height_m`, out past the south rim. A cord shorter than the height flies straight up.
fn kite_points(kite: &KiteLayout, ground_alt_m: f32) -> (Vec3, Vec3) {
    let rim = map_point(kite.at_m, ground_alt_m);
    let [height, line] = [kite.height_m, kite.line_m].map(|metres| metres as f32);
    let out = (line * line - height * height).max(0.0).sqrt();
    (rim, rim + Vec3::new(0.0, height, out))
}

/// A thin box from `from` to `to`.
fn cord_pose(from: Vec3, to: Vec3) -> Transform {
    let span = to - from;
    Transform::from_translation((from + to) * 0.5)
        .with_rotation(Quat::from_rotation_arc(Vec3::Y, span.normalize()))
        .with_scale(Vec3::new(CORD_THICKNESS_M, span.length(), CORD_THICKNESS_M))
}

/// Bobs the sail on a slow sine; Reduce Motion holds it still at rest.
fn bob_the_kite(
    time: Res<Time<Real>>,
    reduced: Option<Res<ReduceMotion>>,
    mut sails: Query<(&KiteSail, &mut Transform)>,
) {
    let still = reduced.is_some_and(|preference| preference.on());
    let rise = if still {
        0.0
    } else {
        BOB_M * (time.elapsed_secs() * TAU / BOB_PERIOD_S).sin()
    };
    for (sail, mut transform) in &mut sails {
        let at = sail.rest + Vec3::Y * rise;
        if transform.translation != at {
            transform.translation = at;
        }
    }
}

#[derive(Resource, Default)]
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

/// The kite is the Trial of Long Count and of a question.
fn flies_the_kite(job: &Job, data: &HomeData) -> bool {
    match job {
        Job::Research { discovery } => *discovery == data.jobs.long_count.discovery,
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
        sim::HomeSim,
        testkit::{home, run_to_tick, start_day1},
        time::dawn_of,
        trace::{HomeLog, replay_steps},
    };

    use crate::home::{
        driver::HomeSpeed, ground::StreetGrid, home_app_mounting,
        library::question_homes::before_the_trial, reach_tick,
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

    fn kites(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query_filtered::<(), With<Kite>>().iter(world).count()
    }

    #[test]
    fn the_kite_appears_on_the_trial_and_goes_at_the_next_dawn() {
        let mut sim = home();
        start_day1(&mut sim);
        run_to_tick(&mut sim, 960);
        let mut app = home_app_mounting(sim, add_kite);
        assert_eq!(kites(&mut app), 0);
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;

        reach_tick(&mut app, 961);
        assert_eq!(kites(&mut app), 1);
        reach_tick(&mut app, 1_200);
        assert_eq!(kites(&mut app), 1);
        reach_tick(&mut app, 1_201);
        assert_eq!(kites(&mut app), 0);
    }

    #[test]
    fn the_kite_flies_again_from_the_questions_trial_to_the_next_dawn() {
        let mut app = home_app_mounting(before_the_trial(test_pack()), add_kite);
        assert_eq!(kites(&mut app), 0);
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;

        reach_tick(&mut app, dawn_of(20) + 1);
        assert_eq!(kites(&mut app), 1);

        // The leads pause the clock at the Trial (H23).
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;
        reach_tick(&mut app, dawn_of(21));
        assert_eq!(kites(&mut app), 1);
        reach_tick(&mut app, dawn_of(21) + 1);
        assert_eq!(kites(&mut app), 0);
    }

    #[test]
    fn the_kite_rises_with_the_street_its_line_is_tied_to() {
        let mut app = home_app_mounting(home(), |app| {
            let mut look = app.world_mut().resource_mut::<HomeLook>();
            let street = StreetGrid::new(look.table.kite.at_m, 1, &[Some(10.0)]).unwrap();
            look.table.street_grid = Some(street);
            add_kite(app);
        });
        app.world_mut().resource_mut::<KiteLifetime>().visible = true;
        app.update();
        let world = app.world_mut();
        let sail = world.query::<&KiteSail>().single(world).unwrap();
        assert_eq!(sail.rest.y, 1_650.0);
    }

    #[test]
    fn the_kite_flies_its_line_out_past_the_south_rim() {
        let kite = KiteLayout {
            at_m: [260, 400],
            height_m: 40,
            line_m: 60,
        };
        let (rim, sail) = kite_points(&kite, 1_600.0);

        assert_eq!(rim, Vec3::new(260.0, 1_600.0, 400.0));
        assert_eq!(sail.y, 1_640.0);
        assert!(sail.z > rim.z);
        assert!((sail.distance(rim) - 60.0).abs() < 1e-3);
    }
}
