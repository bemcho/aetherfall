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
}

fn log_events(mut events: MessageReader<SimEventMsg>) {
    for SimEventMsg { tick, event } in events.read() {
        info!("Sim {tick}: {event:?}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{SKELETON_SCENARIO, Scratch, app};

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
            "frame_index,elapsed_s,tick,state_hash,sim_ms,gpu_ms,squads,tide_dm"
        );
        let row: Vec<_> = lines.next_back().unwrap().split(',').collect();
        let previous: Vec<_> = lines.next_back().unwrap().split(',').collect();
        assert_eq!(row.len(), 8);
        assert_eq!(row[2], tick.to_string());
        assert_eq!(row[3], format!("{hash:016x}"));
        assert_eq!(row[4].split_once('.').unwrap().1.len(), 2);
        assert_eq!(&row[5..], ["", "1", "1200"]);
        assert_eq!(previous[5], "12.35");
    }
}
