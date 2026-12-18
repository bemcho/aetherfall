use aetherfall::{AetherfallPlugin, GAME_ID, args, mock_ui};
use bevy::audio::AudioPlugin;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::settings::{MemoryHints, WgpuFeatures, WgpuSettings};
use bevy::tasks::{AsyncComputeTaskPool, ComputeTaskPool, IoTaskPool, available_parallelism};

fn main() -> AppExit {
    run(AetherfallPlugin::from_args(std::env::args())).unwrap_or_else(|error| {
        eprintln!("aetherfall cannot start: {error}");
        AppExit::error()
    })
}

fn task_pool_options(cores: usize) -> TaskPoolOptions {
    let mut options = TaskPoolOptions::default();
    // Bevy rounds both default quarter shares to nearest, then gives compute the rest.
    let quarter = ((cores + 2) / 4).clamp(1, 4);
    options.compute.min_threads = cores.saturating_sub(2 * quarter).max(1);
    options.async_compute.percent = 0.5;
    options.async_compute.max_threads = usize::MAX;
    options
}

fn upload_blocks_outside_bar_window() -> MemoryHints {
    // B125: Requesting 512 MiB device blocks makes wgpu request 256 MiB upload
    // blocks. They exceed this RTX 2060's shared 246 MiB BAR window and fall back
    // to main memory. Windows of 256 MiB or more can still take them. The cost
    // is allocating video memory in 256 MiB steps instead of starting at 128 MiB.
    const DEVICE_BLOCK_SIZE: u64 = 512 * 1024 * 1024;
    MemoryHints::Manual {
        suballocated_device_memory_block_size: DEVICE_BLOCK_SIZE..DEVICE_BLOCK_SIZE,
    }
}

fn run(plugin: AetherfallPlugin) -> Result<AppExit, String> {
    let flags = args::parse(&plugin.args)?;
    let render = RenderPlugin {
        render_creation: WgpuSettings {
            // The governor needs pass timings only.
            disabled_features: Some(WgpuFeatures::PIPELINE_STATISTICS_QUERY),
            memory_hints: upload_blocks_outside_bar_window(),
            ..default()
        }
        .into(),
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
    let pools = TaskPoolPlugin {
        task_pool_options: task_pool_options(available_parallelism()),
    };
    let mut plugins = DefaultPlugins.set(pools).set(render).set(window);
    if flags.mock_board.is_some() {
        if let Some(root) = std::env::var_os("AETHERFALL_MOCK_ASSET_DIR") {
            mock_ui::register_assets(&mut app, root.into());
        }
        plugins = plugins.disable::<AudioPlugin>();
    }
    app.add_plugins(plugins);
    info!(
        "Task pool threads: io {}, async compute {}, compute {}",
        IoTaskPool::get().thread_num(),
        AsyncComputeTaskPool::get().thread_num(),
        ComputeTaskPool::get().thread_num(),
    );
    Ok(app.add_plugins(plugin).run())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upload_blocks_are_at_least_as_large_as_the_bar_window() {
        let MemoryHints::Manual {
            suballocated_device_memory_block_size: device,
        } = upload_blocks_outside_bar_window()
        else {
            panic!("B125 requires manual block sizes");
        };
        for size in [device.start, device.end] {
            assert!(size / 2 >= 256 * 1024 * 1024);
        }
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
            assert_eq!(
                counts(task_pool_options(cores)),
                [io, background.max(cores.div_ceil(2)), compute],
                "{cores} cores"
            );
        }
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
