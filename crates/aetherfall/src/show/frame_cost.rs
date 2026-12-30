//! Optional CPU-side elapsed times for --trace-frames with RUST_LOG=frame_cost=debug.
//! Render work overlaps the next main update. Carry the original frame number
//! through extraction instead of attributing the result to the next trace row.
use bevy::{
    diagnostic::FrameCount,
    platform::time::Instant,
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        renderer::{RenderGraph, RenderGraphSystems},
        view::prepare_windows,
    },
    time::TimeSystems,
};
use gt_playtest::FrameTraceSystems;

use crate::AppState;

#[derive(Resource, Clone, Copy, Default)]
struct Clock {
    frame: Option<u32>,
    last: Option<Instant>,
    update: u128,
    post: u128,
    handoff: u128,
    extract: u128,
    prepare: u128,
    window: u128,
    queue: u128,
    graph: u128,
    submit: u128,
}

impl Clock {
    fn mark(&mut self) -> u128 {
        let now = Instant::now();
        self.last
            .replace(now)
            .map_or(0, |last| (now - last).as_nanos())
    }
}

fn begin(mut clock: ResMut<Clock>) {
    *clock = Clock {
        last: Some(Instant::now()),
        ..default()
    };
}

fn trace_row(mut clock: ResMut<Clock>, frame: Res<FrameCount>) {
    clock.post = clock.mark();
    clock.frame = Some(frame.0);
}

fn report(mut clock: ResMut<Clock>) {
    let Some(frame) = clock.frame.take() else {
        return;
    };
    // This tail also includes the final readback submit and screenshot collection.
    let tail = clock.mark();
    debug!(target: "frame_cost",
        "Frame {frame} ns: update={} post={} handoff={} extract={} prepare={} window={} queue={} graph={} submit={} tail={tail}",
        clock.update, clock.post, clock.handoff, clock.extract, clock.prepare, clock.window,
        clock.queue, clock.graph, clock.submit);
}

pub(super) fn add(app: &mut App, active: AppState) {
    if bevy::log::tracing::enabled!(target: "frame_cost", bevy::log::Level::DEBUG) {
        install(app, active);
    }
}

fn install(app: &mut App, active: AppState) {
    let Some(render) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    let Some(mut extract) = render.take_extract() else {
        return;
    };
    // Bevy hands back the render world before extracting. No new channel,
    // synchronization point or request to wait for the GPU is needed.
    render
        .init_resource::<Clock>()
        .set_extract(move |main, render| {
            let mut clock = *main.resource::<Clock>();
            clock.handoff = clock.mark();
            extract(main, render);
            clock.extract = clock.mark();
            *render.resource_mut::<Clock>() = clock;
        });
    render.add_systems(
        Render,
        (
            (|mut c: ResMut<Clock>| c.prepare = c.mark())
                .in_set(RenderSystems::PrepareViews)
                .before(prepare_windows),
            (|mut c: ResMut<Clock>| c.window = c.mark())
                .in_set(RenderSystems::PrepareViews)
                .after(prepare_windows),
            report
                .after(RenderSystems::Render)
                .before(RenderSystems::Cleanup),
        ),
    );
    render.add_systems(
        RenderGraph,
        (
            (|mut c: ResMut<Clock>| c.queue = c.mark()).before(RenderGraphSystems::Begin),
            (|mut c: ResMut<Clock>| c.graph = c.mark())
                .after(RenderGraphSystems::Render)
                .before(RenderGraphSystems::Submit),
            (|mut c: ResMut<Clock>| c.submit = c.mark()).after(RenderGraphSystems::Finish),
        ),
    );
    app.init_resource::<Clock>()
        .add_systems(First, begin.before(TimeSystems))
        .add_systems(
            PostUpdate,
            (|mut c: ResMut<Clock>| c.update = c.mark()).before(TransformSystems::Propagate),
        )
        .add_systems(
            Last,
            trace_row.before(FrameTraceSystems).run_if(in_state(active)),
        );
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::app::SubApp;

    #[test]
    fn headless_traces_do_not_need_render_timing_resources() {
        let mut app = App::new();
        install(&mut app, AppState::Home);
        assert!(!app.world().contains_resource::<Clock>());
    }

    #[test]
    fn the_render_sample_keeps_its_source_frame_and_skips_untraced_states() {
        let mut app = App::new();
        let mut render = SubApp::new();
        render.set_extract(|main, render| {
            render.insert_resource(*main.resource::<FrameCount>());
        });
        app.insert_sub_app(RenderApp, render);
        install(&mut app, AppState::Home);

        for (frame, state, expected) in [
            (10, AppState::Home, Some(10)),
            (11, AppState::Match, None),
            (12, AppState::Home, Some(12)),
        ] {
            app.insert_resource(FrameCount(frame))
                .insert_resource(State::new(state));
            app.update();
            let render = app.sub_app(RenderApp).world();
            assert_eq!(render.resource::<Clock>().frame, expected);
            // The original extractor still runs, even outside the trace.
            assert_eq!(render.resource::<FrameCount>().0, frame);
        }
    }
}
