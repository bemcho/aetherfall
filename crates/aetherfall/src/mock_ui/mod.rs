//! Isolated UI host for the numbered mock boards.

use std::path::PathBuf;

use bevy::{
    asset::io::{AssetSourceBuilder, file::FileAssetReader},
    prelude::*,
    ui::{IsDefaultUiCamera, UiScale},
    window::{WindowMode, WindowResolution},
};
use gt_playtest::AgentPlaytestPlugin;
use gt_settings::{ReduceMotion, ScreenStyle};

pub mod views;

const WIDTH: u32 = 1600;
const HEIGHT: u32 = 900;

type BoardRenderer = fn(&mut App);

// Add an entry when its real board builder is available.
const BOARD_RENDERERS: &[(u8, BoardRenderer)] = &[];

/// A stable identifier for an actionable node on a mock board.
#[derive(Component)]
pub struct MockControl(pub &'static str);

#[derive(States, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum MockState {
    #[default]
    Active,
}

fn renderer(board: u8) -> Result<BoardRenderer, String> {
    BOARD_RENDERERS
        .iter()
        .find_map(|&(id, render)| (id == board).then_some(render))
        .ok_or_else(|| format!("--mock-board {board}: unavailable (board renderer is missing)"))
}

/// Check the requested renderer before opening a window or loading game settings.
pub fn window(board: u8) -> Result<Window, String> {
    renderer(board)?;
    Ok(fixed_window())
}

fn fixed_window() -> Window {
    Window {
        title: "Aetherfall".into(),
        mode: WindowMode::Windowed,
        resolution: WindowResolution::new(WIDTH, HEIGHT).with_scale_factor_override(1.0),
        resizable: false,
        ..default()
    }
}

/// Register the walker's private art as `mock-art://` before adding AssetPlugin.
pub fn register_assets(app: &mut App, root: PathBuf) {
    app.register_asset_source(
        "mock-art",
        AssetSourceBuilder::new(move || Box::new(FileAssetReader::new(&root))),
    );
}

pub fn add_mock_board(app: &mut App, board: u8) -> Result<(), String> {
    let render = renderer(board)?;
    add_host(app);
    render(app);
    Ok(())
}

fn add_host(app: &mut App) {
    app.insert_resource(UiScale(1.0))
        .init_resource::<ScreenStyle>()
        .init_resource::<ReduceMotion>()
        .add_systems(Startup, |mut commands: Commands| {
            commands.spawn((Camera2d, IsDefaultUiCamera));
        });
    crate::ui_theme::add_ui_theme(app);
    crate::widgets::add_widgets(app);
}

pub(crate) fn add_agent_quit(app: &mut App) {
    app.init_state::<MockState>()
        .add_plugins(AgentPlaytestPlugin {
            enabled: true,
            active_in: MockState::Active,
            ready_line: None,
        });
}

#[cfg(test)]
mod tests {
    use bevy::{
        asset::io::AssetSourceId, audio::AudioPlugin, input::InputPlugin, state::app::StatesPlugin,
        text::FontLoader, window::WindowEvent,
    };
    use gt_settings::Settings;

    use super::*;
    use crate::{
        AppState, GameFlags,
        driver::Match,
        tests::{Scratch, tap},
        ui_theme::UiTheme,
    };

    #[test]
    fn unavailable_mock_boards_fail_before_registration() {
        let mut app = App::new();
        for board in 1..=11 {
            let expected = format!("--mock-board {board}: unavailable (board renderer is missing)");
            assert_eq!(window(board).unwrap_err(), expected);
            assert_eq!(add_mock_board(&mut app, board).unwrap_err(), expected);
        }
        assert!(!app.world().contains_resource::<UiScale>());
        assert!(app.should_exit().is_none());
    }

    #[test]
    fn mock_boot_without_match() {
        let mut app = boot_host(false);
        let world = app.world_mut();
        assert!(world.contains_resource::<UiTheme>());
        assert!(!world.contains_resource::<Match>());
        assert!(!world.contains_resource::<GameFlags>());
        assert!(!world.contains_resource::<State<AppState>>());
        assert!(!world.contains_resource::<Settings>());
        assert!(
            world
                .query::<(&Camera2d, &IsDefaultUiCamera)>()
                .single(world)
                .is_ok()
        );
        assert!(world.query::<&Camera3d>().iter(world).next().is_none());
        assert!(!app.is_plugin_added::<AudioPlugin>());
    }

    fn boot_host(agent_playtest: bool) -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            InputPlugin,
            AssetPlugin::default(),
        ))
        .add_message::<WindowEvent>()
        .init_asset::<Font>()
        .init_asset_loader::<FontLoader>();
        // Exercise the common host directly while the production renderer table is empty.
        add_host(&mut app);
        if agent_playtest {
            add_agent_quit(&mut app);
        }
        app.update();
        app
    }

    #[test]
    fn mock_f12_quits_only_in_agent_playtest() {
        let mut ordinary = boot_host(false);
        tap(&mut ordinary, KeyCode::F12);
        assert_eq!(ordinary.should_exit(), None);

        let mut agent = boot_host(true);
        tap(&mut agent, KeyCode::F12);
        assert_eq!(agent.should_exit(), Some(AppExit::Success));
    }

    #[test]
    fn mock_ignores_saved_scale() {
        let mut window = fixed_window();
        window.resolution.set_scale_factor(2.0);
        assert_eq!(window.resolution.base_scale_factor(), 2.0);
        assert_eq!(window.resolution.scale_factor(), 1.0);
        assert_eq!(window.resolution.physical_size(), UVec2::new(1600, 900));
        assert_eq!((window.width(), window.height()), (1600.0, 900.0));
        assert_eq!(window.mode, WindowMode::Windowed);
        assert!(!window.resizable);
    }

    #[test]
    fn mock_art_source_is_read_only() {
        let scratch = Scratch::new("mock-art-source");
        std::fs::write(scratch.0.join("probe"), b"art").unwrap();
        let mut app = App::new();
        register_assets(&mut app, scratch.0.clone());
        app.add_plugins((MinimalPlugins, AssetPlugin::default()));
        let assets = app.world().resource::<AssetServer>();
        let source = assets.get_source(AssetSourceId::from("mock-art")).unwrap();
        assert!(source.writer().is_err());
        assert!(bevy::tasks::block_on(source.reader().read(std::path::Path::new("probe"))).is_ok());
    }
}
