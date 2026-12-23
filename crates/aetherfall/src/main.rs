use aetherfall::{AetherfallPlugin, GAME_ID, capture, home, mock_ui};
use bevy::audio::AudioPlugin;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::settings::{WgpuFeatures, WgpuSettings};
use bevy::tasks::{
    AsyncComputeTaskPool, ComputeTaskPool, IoTaskPool, TaskPoolBuilder, available_parallelism,
};
use std::time::Duration;

/// How long the end of the game may wait, window closed, for background work: a pipeline inside
/// the driver, or a release check while loading.
const PIPELINE_BUILDS_LIMIT: Duration = Duration::from_secs(10);

/// The most glTF loads the game can queue at once, with city release `2c4e6706-r8b` and the gardens
/// on Ultra: 191 city parts, 16 garden modules, the water, 3 residents, 60 table models, a battle's
/// 2 soldiers, and 136 plants in three tiers, each loaded for its mesh and again for its material.
const GLTF_LOADS_AT_ONCE: usize = 191 + 16 + 1 + 3 + 60 + 2 + 136 * 3 * 2;

/// The stack one glTF load takes: 109 of them, one inside the other, filled a stack of 2 MiB.
const GLTF_LOAD_STACK_BYTES: usize = (2 << 20) / 109;

/// Room for larger city releases, and for frames that another compiler or profile makes larger.
const IO_STACK_MARGIN: usize = 3;

/// While Bevy's glTF loader waits for a file's images, its thread starts the next queued load on
/// the same stack. So one IO thread must hold every load at once, however many threads there are.
/// The system reserves this much address space a thread and gives memory only to pages in use.
const IO_STACK_BYTES: usize =
    (GLTF_LOADS_AT_ONCE * GLTF_LOAD_STACK_BYTES * IO_STACK_MARGIN).next_multiple_of(1 << 20);

fn main() -> AppExit {
    run(AetherfallPlugin::from_args(std::env::args())).unwrap_or_else(|error| {
        eprintln!("aetherfall cannot start: {error}");
        AppExit::error()
    })
}

/// Bevy's default share of the IO pool and of the background pool, rounded to nearest.
fn quarter_share(cores: usize) -> usize {
    ((cores + 2) / 4).clamp(1, 4)
}

fn task_pool_options(cores: usize) -> TaskPoolOptions {
    let mut options = TaskPoolOptions::default();
    // Bevy gives compute what both default quarter shares leave.
    options.compute.min_threads = cores.saturating_sub(2 * quarter_share(cores)).max(1);
    options.async_compute.percent = 0.5;
    options.async_compute.max_threads = usize::MAX;
    options
}

/// Makes the IO pool, whose stack size `TaskPoolOptions` cannot set, and returns the plugin that
/// makes the other two. The plugin keeps a pool that exists and still counts its threads.
fn prepare_task_pools(cores: usize) -> TaskPoolPlugin {
    IoTaskPool::get_or_init(|| {
        TaskPoolBuilder::new()
            .num_threads(quarter_share(cores))
            .stack_size(IO_STACK_BYTES)
            .thread_name("IO Task Pool".to_owned())
            .build()
    });
    TaskPoolPlugin {
        task_pool_options: task_pool_options(cores),
    }
}

/// With `MULTI_DRAW_INDIRECT_COUNT`, Bevy 0.20.1 lets GPU threads race for each batch's place in
/// the draw list, so a depth tie can change a pixel of a still picture.
fn render_settings() -> WgpuSettings {
    let template = gt_gpu::recommended_wgpu_settings();
    let disabled = template.disabled_features.unwrap_or_default();
    WgpuSettings {
        disabled_features: Some(disabled | WgpuFeatures::MULTI_DRAW_INDIRECT_COUNT),
        ..template
    }
}

fn run(plugin: AetherfallPlugin) -> Result<AppExit, String> {
    let flags = plugin.launch_flags()?;
    // A film that cannot be made is refused before a window opens.
    let film = capture::prepare(&flags).map_err(|error| error.to_string())?;
    let render = RenderPlugin {
        render_creation: render_settings().into(),
        // No picture of a film may miss what a pipeline still compiles.
        synchronous_pipeline_compilation: film.is_some(),
        ..default()
    };
    let primary_window = if let Some(board) = flags.mock_board {
        mock_ui::window(board)?
    } else {
        gt_settings::startup_window(
            GAME_ID,
            Window {
                title: "Aetherfall".into(),
                ..default()
            },
        )
    };
    let window = WindowPlugin {
        primary_window: Some(primary_window),
        ..default()
    };
    let mut app = App::new();
    let pools = prepare_task_pools(available_parallelism());
    let mut plugins = DefaultPlugins.set(pools).set(render).set(window);
    if flags.mock_board.is_some() {
        if let Some(root) = std::env::var_os("AETHERFALL_MOCK_ASSET_DIR") {
            mock_ui::register_assets(&mut app, root.into());
        }
        plugins = plugins.disable::<AudioPlugin>();
    }
    // The new Rock City's files are an asset source of their own, built with `DefaultPlugins`.
    home::register_city_source(&mut app);
    app.add_plugins(plugins);
    if let Some(film) = film {
        app.insert_resource(film);
    }
    info!(
        "Task pool threads: io {}, async compute {}, compute {}",
        IoTaskPool::get().thread_num(),
        AsyncComputeTaskPool::get().thread_num(),
        ComputeTaskPool::get().thread_num(),
    );
    let exit = app.add_plugins(plugin).run();
    gt_gpu::finish_pipeline_builds(PIPELINE_BUILDS_LIMIT);
    Ok(exit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::tasks::block_on;
    use std::hint::black_box;

    /// Holds the stack of one glTF load while the next runs inside it, as Bevy's loader does, and
    /// counts the loads.
    fn nest_gltf_loads(loads: usize) -> usize {
        let frame = [1_u8; GLTF_LOAD_STACK_BYTES];
        black_box(&frame);
        let inside: usize = if loads > 1 {
            IoTaskPool::get()
                .scope(|scope| scope.spawn(async move { nest_gltf_loads(loads - 1) }))
                .into_iter()
                .sum()
        } else {
            0
        };
        black_box(&frame);
        inside + 1
    }

    /// A stack too small aborts the whole test run with "IO Task Pool (0) has overflowed its
    /// stack". The margin keeps this depth well inside it.
    #[test]
    fn one_io_thread_holds_every_gltf_load_at_once() {
        let four_cores = 4;
        App::new().add_plugins(prepare_task_pools(four_cores));
        let pool = IoTaskPool::get();
        assert_eq!(
            pool.thread_num(),
            1,
            "a second thread would share the depth"
        );
        let nested = pool.spawn(async { nest_gltf_loads(GLTF_LOADS_AT_ONCE) });
        assert_eq!(block_on(nested), GLTF_LOADS_AT_ONCE);
    }

    #[test]
    fn pipelines_get_half_the_cores_without_shrinking_io_or_compute() {
        for cores in [1_usize, 2, 4, 12, 32] {
            // TaskPoolThreadAssignmentPolicy::get_number_of_threads is private.
            let counts = |options: TaskPoolOptions| {
                let mut remaining = cores;
                [options.io, options.async_compute, options.compute].map(|policy| {
                    let desired = (cores as f32 * policy.percent).round() as usize;
                    let threads = desired
                        .min(remaining)
                        .clamp(policy.min_threads, policy.max_threads);
                    remaining = remaining.saturating_sub(threads);
                    threads
                })
            };
            let [io, background, compute] = counts(TaskPoolOptions::default());
            assert_eq!(quarter_share(cores), io, "{cores} cores");
            assert_eq!(
                counts(task_pool_options(cores)),
                [io, background.max(cores.div_ceil(2)), compute],
                "{cores} cores"
            );
        }
    }

    #[test]
    fn render_settings_disable_counted_draws_and_keep_the_templates_settings() {
        let template = gt_gpu::recommended_wgpu_settings();
        let settings = render_settings();
        let disabled = settings.disabled_features.unwrap_or_default();
        assert!(disabled.contains(WgpuFeatures::MULTI_DRAW_INDIRECT_COUNT));
        assert!(disabled.contains(template.disabled_features.unwrap_or_default()));
        // `MemoryHints` has no `PartialEq`.
        assert_eq!(
            format!("{:?}", settings.memory_hints),
            format!("{:?}", template.memory_hints)
        );
    }

    #[test]
    fn unavailable_mock_exits_before_startup() {
        let plugin = AetherfallPlugin::from_args(
            [
                GAME_ID,
                "--continue",
                "--agent-playtest",
                "--mock-board",
                "1",
            ]
            .map(str::to_owned),
        );
        let error = run(plugin).unwrap_err();
        assert_eq!(
            error,
            "--mock-board 1: unavailable (board renderer is missing)"
        );
    }
}
