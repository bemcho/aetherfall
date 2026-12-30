//! Frame trace columns for Home and the match, and simulation event logging for the match.

mod frame_cost;

use af_sim::LEN_PER_DM;
use bevy::{
    ecs::{schedule::ScheduleConfigs, system::ScheduleSystem},
    prelude::*,
};
use gt_gpu::GpuFrameTime;
use gt_playtest::{FrameTracePlugin, FrameTraceSystems, TraceColumns};

use crate::{
    AppState,
    driver::{Driver, Match, SimEventMsg},
    home::driver::HomeGame,
};

pub(crate) const COLUMNS: &[&str] = &[
    "tick",
    "state_hash",
    "sim_ms",
    "gpu_ms",
    "squads",
    "tide_dm",
    "seen",
];

/// A battle trace needs an up-to-date hash even between recording checkpoints.
#[derive(Resource)]
pub(crate) struct BattleTrace;

/// Fills the trace in the requested state alone. A row empties the cells when it is written, so a value
/// set in any other state would wait there and land in the next recorded row.
pub(crate) fn add_show(app: &mut App) {
    app.add_systems(Update, log_events.run_if(in_state(AppState::Match)));
    // gt_playtest installs TraceColumns even when no file was requested.
    let Some(traced_state) = app
        .get_added_plugins::<FrameTracePlugin<AppState>>()
        .into_iter()
        .find(|plugin| plugin.path.is_some())
        .map(|plugin| plugin.active_in)
    else {
        return;
    };
    frame_cost::add(app, traced_state);
    let fill_trace: ScheduleConfigs<ScheduleSystem> = if traced_state == AppState::Home {
        fill_home_trace.into_configs()
    } else {
        app.insert_resource(BattleTrace);
        fill_battle_trace.into_configs()
    };
    app.add_systems(
        Last,
        (fill_trace, fill_gpu_time)
            .before(FrameTraceSystems)
            .run_if(in_state(traced_state)),
    );
}

fn fill_gpu_time(gpu: Res<GpuFrameTime>, mut columns: ResMut<TraceColumns>) {
    if let Some(ms) = gpu.ms {
        columns.set("gpu_ms", format_args!("{ms:.2}"));
    }
}

/// `state_hash` stays empty: Home keeps no hash of its last step, and the trace computes none.
fn fill_home_trace(game: Res<HomeGame>, mut columns: ResMut<TraceColumns>) {
    columns.set("tick", game.sim.tick());
}

fn fill_battle_trace(game: Res<Match>, driver: Res<Driver>, mut columns: ResMut<TraceColumns>) {
    columns.set("tick", game.sim.tick());
    columns.set("state_hash", format_args!("{:016x}", driver.last_hash));
    columns.set("sim_ms", format_args!("{:.2}", driver.sim_ms));
    columns.set("squads", game.sim.squads().count());
    columns.set("tide_dm", game.sim.tide_surface() / LEN_PER_DM);
    let seen = game
        .sim
        .squads()
        .filter(|squad| squad.seat != game.human && game.sim.sees(game.human, squad.id))
        .count();
    columns.set("seen", seen);
}

fn log_events(mut events: MessageReader<SimEventMsg>) {
    for SimEventMsg {
        tick,
        event,
        known_to_human,
    } in events.read()
    {
        if *known_to_human {
            info!("Sim {tick}: {event:?}");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{path::Path, time::Duration};

    use bevy::{diagnostic::FrameCount, time::TimeUpdateStrategy};

    use super::*;
    use crate::{
        home::reach_tick,
        scene::TidePlaneView,
        tests::{
            FRAME, SKELETON_SCENARIO, Scratch, app, game_app, launch_app_with, sight_scenario, tap,
        },
    };

    const HEADING: &str = "frame_index,elapsed_s,tick,state_hash,sim_ms,gpu_ms,squads,tide_dm,seen";

    /// A new live Home Month that traces to `trace`, entered once.
    fn traced_home_app(scratch: &Scratch, trace: &Path) -> App {
        let save = scratch.0.join("home-save.ron");
        let flags = [
            "--home",
            "--new",
            "--home-save",
            save.to_str().unwrap(),
            "--trace-frames",
            trace.to_str().unwrap(),
        ];
        let mut app = launch_app_with(scratch, &flags, |app| {
            app.init_asset::<AudioSource>();
        });
        app.update();
        app
    }

    fn scene(app: &App) -> AppState {
        *app.world().resource::<State<AppState>>().get()
    }

    fn set_gpu_ms(app: &mut App, ms: Option<f32>) {
        app.world_mut().resource_mut::<GpuFrameTime>().ms = ms;
    }

    /// The heading and the cells of each row.
    fn read_trace(path: &Path) -> (String, Vec<Vec<String>>) {
        let csv = std::fs::read_to_string(path).unwrap();
        let mut lines = csv.lines();
        let heading = lines.next().unwrap().to_owned();
        let rows = lines
            .map(|line| line.split(',').map(str::to_owned).collect())
            .collect();
        (heading, rows)
    }

    #[test]
    fn a_start_in_home_traces_the_home_tick_and_the_gpu_time() {
        let scratch = Scratch::new("home-trace");
        let path = scratch.0.join("frames.csv");
        let mut app = traced_home_app(&scratch, &path);
        reach_tick(&mut app, 1);
        set_gpu_ms(&mut app, Some(12.3456));
        app.update();
        let tick = app.world().resource::<HomeGame>().sim.tick();
        drop(app);

        let (heading, rows) = read_trace(&path);
        assert_eq!(heading, HEADING);
        assert_eq!(
            rows.last().unwrap()[2..],
            [tick.to_string().as_str(), "", "", "12.35", "", "", ""]
        );
    }

    #[test]
    fn a_battle_between_two_visits_home_leaves_nothing_in_the_home_rows() {
        let scratch = Scratch::new("home-trace-battle-trip");
        let path = scratch.0.join("frames.csv");
        let mut app = traced_home_app(&scratch, &path);

        tap(&mut app, KeyCode::F9);
        assert_eq!(scene(&app), AppState::Match);
        set_gpu_ms(&mut app, Some(99.0));
        let battle_frame = app.world().resource::<FrameCount>().0;
        app.update();
        set_gpu_ms(&mut app, None);

        tap(&mut app, KeyCode::F9);
        assert_eq!(scene(&app), AppState::Home);
        app.update();
        drop(app);

        let (_, rows) = read_trace(&path);
        let frame_of = |row: &Vec<String>| row[0].parse::<u32>().unwrap();
        assert!(rows.iter().any(|row| frame_of(row) < battle_frame));
        assert!(rows.iter().any(|row| frame_of(row) > battle_frame));
        for row in &rows {
            assert_ne!(frame_of(row), battle_frame);
            assert!(!row[2].is_empty());
            assert!(row[3..].iter().all(String::is_empty), "{row:?}");
        }
    }

    #[test]
    fn the_trace_has_the_columns_and_the_hash_of_the_last_step() {
        let scratch = Scratch::new("match-trace");
        let path = scratch.0.join("frames.csv");
        let mut app = app(
            &scratch,
            &[
                "--scenario",
                SKELETON_SCENARIO,
                "--trace-frames",
                path.to_str().unwrap(),
            ],
        );
        for _ in 0..3 {
            app.update();
        }
        app.world_mut().resource_mut::<GpuFrameTime>().ms = Some(12.3456);
        app.update();
        app.world_mut().resource_mut::<GpuFrameTime>().ms = None;
        app.update();
        let tick = app.world().resource::<Match>().sim.tick();
        let hash = app.world().resource::<Match>().sim.state_hash();
        drop(app);

        let csv = std::fs::read_to_string(path).unwrap();
        let mut lines = csv.lines();
        assert_eq!(lines.next().unwrap(), HEADING);
        let row: Vec<_> = lines.next_back().unwrap().split(',').collect();
        let previous: Vec<_> = lines.next_back().unwrap().split(',').collect();
        assert_eq!(row.len(), 9);
        assert_eq!(row[2], tick.to_string());
        assert_eq!(row[3], format!("{hash:016x}"));
        assert_eq!(row[4].split_once('.').unwrap().1.len(), 2);
        assert_eq!(&row[5..], ["", "1", "1200", "0"]);
        assert_eq!(previous[5], "12.35");
    }

    #[test]
    fn the_trace_has_a_seen_column_counting_only_visible_enemies() {
        let scratch = Scratch::new("seen-trace");
        let scenario = sight_scenario(&scratch);
        for (seat, seen) in [("west", "2"), ("east", "1")] {
            let path = scratch.0.join(format!("{seat}.csv"));
            let mut app = app(
                &scratch,
                &[
                    "--scenario",
                    scenario.to_str().unwrap(),
                    "--seat",
                    seat,
                    "--trace-frames",
                    path.to_str().unwrap(),
                ],
            );
            app.update();
            assert!(app.world().resource::<Match>().sim.tick() > 0);
            drop(app);
            let csv = std::fs::read_to_string(path).unwrap();
            let row: Vec<_> = csv.lines().last().unwrap().split(',').collect();
            assert_eq!(row[6], "5");
            assert_eq!(row[8], seen);
        }
    }

    #[test]
    fn the_tide_trace_records_the_tick_surface_between_fixed_updates() {
        let scratch = Scratch::new("rising-tide-trace");
        let scenario = scratch.0.join("rising-tide.ron");
        std::fs::write(&scenario, "(start_tick: 3599)").unwrap();
        let path = scratch.0.join("frames.csv");
        let mut app = game_app(
            &scratch,
            &[
                "--scenario",
                scenario.to_str().unwrap(),
                "--trace-frames",
                path.to_str().unwrap(),
            ],
        );
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.update();
        // A quarter tick puts the plane below 3599.5 dm, while the sim is at 3600 dm.
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME + FRAME / 4));
        app.update();
        let world = app.world_mut();
        assert_eq!(world.resource::<Time<Fixed>>().overstep(), FRAME / 4);
        let mut planes = world.query_filtered::<&Transform, With<TidePlaneView>>();
        let plane_y = planes.single(world).unwrap().translation.y;
        assert!((plane_y - 359.94).abs() < 1e-3, "{plane_y}");
        drop(app);

        let csv = std::fs::read_to_string(path).unwrap();
        let row: Vec<_> = csv.lines().next_back().unwrap().split(',').collect();
        assert_eq!(row[2], "3600");
        assert_eq!(row[7], "3600");
    }
}
