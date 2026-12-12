//! Frame trace columns and simulation event logging for the match.

use af_sim::LEN_PER_DM;
use bevy::prelude::*;
use gt_gpu::GpuFrameTime;
use gt_playtest::{FrameTraceSystems, TraceColumns};

use crate::{
    AppState,
    driver::{Driver, Match, SimEventMsg},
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

pub(crate) fn add_show(app: &mut App) {
    app.add_systems(
        Last,
        fill_trace
            .before(FrameTraceSystems)
            .run_if(in_state(AppState::Match)),
    )
    .add_systems(Update, log_events.run_if(in_state(AppState::Match)));
}

fn fill_trace(
    game: Res<Match>,
    driver: Res<Driver>,
    gpu: Res<GpuFrameTime>,
    mut columns: ResMut<TraceColumns>,
) {
    columns.set("tick", game.sim.tick());
    columns.set("state_hash", format_args!("{:016x}", driver.last_hash));
    columns.set("sim_ms", format_args!("{:.2}", driver.sim_ms));
    if let Some(ms) = gpu.ms {
        columns.set("gpu_ms", format_args!("{ms:.2}"));
    }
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
    use std::time::Duration;

    use bevy::time::TimeUpdateStrategy;

    use super::*;
    use crate::{
        scene::TidePlaneView,
        tests::{FRAME, SKELETON_SCENARIO, Scratch, app, game_app, sight_scenario},
    };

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
        let hash = app.world().resource::<Driver>().last_hash;
        drop(app);

        let csv = std::fs::read_to_string(path).unwrap();
        let mut lines = csv.lines();
        assert_eq!(
            lines.next().unwrap(),
            "frame_index,elapsed_s,tick,state_hash,sim_ms,gpu_ms,squads,tide_dm,seen"
        );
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
