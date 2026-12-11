use aetherfall::{AetherfallPlugin, GAME_ID};
use bevy::asset::AssetPlugin;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::settings::{WgpuFeatures, WgpuSettings};

fn main() {
    let render = RenderPlugin {
        render_creation: WgpuSettings {
            // The governor needs pass timings only.
            disabled_features: Some(WgpuFeatures::PIPELINE_STATISTICS_QUERY),
            ..default()
        }
        .into(),
        ..default()
    };
    let base = Window {
        title: "Aetherfall".into(),
        ..default()
    };
    let window = WindowPlugin {
        primary_window: Some(gt_settings::startup_window(GAME_ID, base)),
        ..default()
    };
    // The queue may keep the binary outside the checkout used to launch the game.
    let assets = AssetPlugin {
        file_path: std::path::absolute("assets")
            .expect("an absolute path to the checkout's assets")
            .to_string_lossy()
            .into_owned(),
        ..default()
    };
    App::new()
        .add_plugins(DefaultPlugins.set(render).set(window).set(assets))
        .add_plugins(AetherfallPlugin::from_args(std::env::args()))
        .run();
}
