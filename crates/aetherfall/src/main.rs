use aetherfall::{AetherfallPlugin, GAME_ID, capture, home, mock_ui};
use bevy::audio::AudioPlugin;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::settings::{WgpuFeatures, WgpuSettings};
use bevy::tasks::{AsyncComputeTaskPool, ComputeTaskPool, IoTaskPool, available_parallelism};
use std::time::Duration;

/// How long the end of the game may wait, window closed, for background work: a pipeline inside
/// the driver, or a release check while loading.
const PIPELINE_BUILDS_LIMIT: Duration = Duration::from_secs(10);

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
