//! Aetherfall's Bevy app.

mod camera;
mod pick;

use bevy::prelude::*;
use gt_gpu::DEFAULT_LADDER;
use gt_settings::{Binding, Defaults, DisplayMode, DisplaySettings, PixelSize, SettingsPlugin};

pub const GAME_ID: &str = "aetherfall";

#[derive(States, Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum AppState {
    #[default]
    Loading,
    Menu,
    Match,
    Results,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Action {
    Settings,
    Stop,
}

#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum MatchSystems {
    Input,
    Step,
    Sync,
}

#[cfg_attr(not(test), expect(dead_code, reason = "first used by Task 10"))]
pub(crate) fn settings_plugin(args: Vec<String>) -> SettingsPlugin<Action> {
    SettingsPlugin::from_args(args, GAME_ID)
        .action("settings", Action::Settings, Binding::Key(KeyCode::Escape))
        .label("settings", "Settings")
        .action("stop", Action::Stop, Binding::Key(KeyCode::KeyS))
        .label("stop", "Stop the selection")
        .graphics_presets(&DEFAULT_LADDER.map(|rung| rung.name))
        .defaults(Defaults {
            display: DisplaySettings {
                mode: DisplayMode::Windowed,
                size: PixelSize {
                    width: 1280,
                    height: 720,
                },
                vsync: true,
            },
            ..default()
        })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::{path::PathBuf, time::Duration};

    use bevy::input::keyboard::{Key, KeyboardInput};
    use bevy::input::mouse::MouseButtonInput;
    use bevy::input::{ButtonState, InputPlugin};
    use bevy::state::app::StatesPlugin;
    use bevy::time::TimeUpdateStrategy;
    use bevy::transform::TransformPlugin;
    use gt_camera::OrbitCameraPlugin;

    use super::*;

    /// A folder for the files one test writes, removed when the test ends.
    pub(crate) struct Scratch(pub PathBuf);

    impl Scratch {
        pub(crate) fn new(test: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("aetherfall-{}-{test}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("a scratch folder");
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    pub(crate) const FRAME: Duration = Duration::from_millis(50);

    pub(crate) fn base_app(scratch: &Scratch, args: &[&str]) -> App {
        let settings = scratch.0.join("settings.txt");
        let mut argv = vec![
            GAME_ID.to_owned(),
            "--settings".to_owned(),
            settings.to_str().expect("a UTF-8 settings path").to_owned(),
        ];
        argv.extend(args.iter().map(|arg| (*arg).to_owned()));

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, InputPlugin, TransformPlugin))
            .add_plugins((OrbitCameraPlugin::default(), settings_plugin(argv)))
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        app
    }

    pub(crate) fn key(app: &mut App, key_code: KeyCode, state: ButtonState) {
        app.world_mut().write_message(KeyboardInput {
            key_code,
            logical_key: Key::Dead(None),
            state,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
    }

    pub(crate) fn tap(app: &mut App, key_code: KeyCode) {
        key(app, key_code, ButtonState::Pressed);
        app.update();
        key(app, key_code, ButtonState::Released);
        app.update();
    }

    pub(crate) fn mouse(app: &mut App, button: MouseButton, state: ButtonState) {
        app.world_mut().write_message(MouseButtonInput {
            button,
            state,
            window: Entity::PLACEHOLDER,
        });
    }
}
