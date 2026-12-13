use aetherfall::{AetherfallPlugin, GAME_ID, args, mock_ui};
use bevy::audio::AudioPlugin;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::settings::{WgpuFeatures, WgpuSettings};

fn main() -> AppExit {
    run(AetherfallPlugin::from_args(std::env::args())).unwrap_or_else(|error| {
        eprintln!("aetherfall cannot start: {error}");
        AppExit::error()
    })
}

fn run(plugin: AetherfallPlugin) -> Result<AppExit, String> {
    let flags = args::parse(&plugin.args)?;
    let render = RenderPlugin {
        render_creation: WgpuSettings {
            // The governor needs pass timings only.
            disabled_features: Some(WgpuFeatures::PIPELINE_STATISTICS_QUERY),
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
    let mut plugins = DefaultPlugins.set(render).set(window);
    if flags.mock_board.is_some() {
        if let Some(root) = std::env::var_os("AETHERFALL_MOCK_ASSET_DIR") {
            mock_ui::register_assets(&mut app, root.into());
        }
        plugins = plugins.disable::<AudioPlugin>();
    }
    Ok(app.add_plugins(plugins).add_plugins(plugin).run())
}

#[cfg(test)]
mod tests {
    use super::*;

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
