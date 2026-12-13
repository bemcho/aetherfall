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

mod observed;
mod readiness;
pub mod views;

const WIDTH: u32 = 1600;
const HEIGHT: u32 = 900;

type BoardRenderer = fn(&mut App);

// Add an entry when its real board builder is available.
const BOARD_RENDERERS: &[(u8, BoardRenderer)] = &[];

#[cfg(test)]
#[derive(Resource)]
struct TestBoardRenderers(&'static [(u8, BoardRenderer)]);

/// A stable identifier for an actionable node on a mock board.
#[derive(Component)]
pub struct MockControl(pub &'static str);

/// A stable identifier for a node measured in a mock capture.
#[derive(Component)]
pub struct MockRegion(pub &'static str);

/// The style role chosen by the board builder when applying a node's style.
#[derive(Component)]
pub struct MockStyleRole(pub &'static str);

/// The current capture variant, derived by the mock board from its UI state.
/// Boards without this resource report `default`.
#[derive(Resource)]
pub struct MockBoardVariant(pub &'static str);

#[derive(States, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum MockState {
    #[default]
    Active,
}

fn renderer(board: u8, renderers: &[(u8, BoardRenderer)]) -> Result<BoardRenderer, String> {
    renderers
        .iter()
        .find_map(|&(id, render)| (id == board).then_some(render))
        .ok_or_else(|| format!("--mock-board {board}: unavailable (board renderer is missing)"))
}

/// Check the requested renderer before opening a window or loading game settings.
pub fn window(board: u8) -> Result<Window, String> {
    renderer(board, BOARD_RENDERERS)?;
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
    let renderers = BOARD_RENDERERS;
    #[cfg(test)]
    let renderers = app
        .world()
        .get_resource::<TestBoardRenderers>()
        .map_or(renderers, |test| test.0);
    let render = renderer(board, renderers)?;

    app.insert_resource(UiScale(1.0))
        .init_resource::<ScreenStyle>()
        .init_resource::<ReduceMotion>()
        .add_systems(Startup, |mut commands: Commands| {
            commands.spawn((Camera2d, IsDefaultUiCamera));
        });
    crate::ui_theme::add_ui_theme(app);
    crate::widgets::add_widgets(app);
    render(app);
    readiness::add(app, board);
    Ok(())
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
        app::{HierarchyPropagatePlugin, PropagateSet},
        asset::io::AssetSourceId,
        audio::AudioPlugin,
        camera::RenderTargetInfo,
        image::TextureAtlasLayout,
        input::{ButtonState, InputPlugin},
        picking::hover::Hovered,
        state::app::StatesPlugin,
        text::{
            FontAtlasSet, FontCx, FontLoader, LayoutCx, ScaleCx, TextPipeline,
            detect_text_needs_rerender, load_font_assets_into_font_collection,
        },
        ui::{
            ComputedUiTargetCamera, Pressed, UiSystems, ui_layout_system,
            ui_surface::UiSurface,
            update::propagate_ui_target_cameras,
            widget::{measure_text_system, text_system},
        },
        window::{PrimaryWindow, WindowEvent},
    };
    use gt_settings::Settings;

    use super::*;
    use crate::{
        AetherfallPlugin, AppState, DisplayTrace, GAME_ID, GameFlags,
        driver::Match,
        tests::{Scratch, key, tap},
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
        assert!(!app.world().contains_resource::<readiness::MockReadiness>());
        assert!(app.should_exit().is_none());
    }

    #[test]
    fn mock_boot_without_match() {
        let scratch = Scratch::new("mock-boot");
        let mut app = boot_mock(&scratch, false);
        let world = app.world_mut();
        assert!(world.contains_resource::<ProbeBoardStarted>());
        assert!(world.contains_resource::<UiTheme>());
        assert_eq!(world.resource::<UiScale>().0, 1.0);
        assert!(!world.contains_resource::<Match>());
        assert!(!world.contains_resource::<GameFlags>());
        assert!(!world.contains_resource::<State<AppState>>());
        assert!(!world.contains_resource::<Settings>());
        assert!(!world.contains_resource::<DisplayTrace>());
        assert!(
            world
                .query::<(&Camera2d, &IsDefaultUiCamera)>()
                .single(world)
                .is_ok()
        );
        assert!(world.query::<&Camera3d>().iter(world).next().is_none());
        assert!(!app.is_plugin_added::<AudioPlugin>());
        assert!(std::fs::read_dir(&scratch.0).unwrap().next().is_none());
    }

    #[derive(Resource)]
    struct ProbeBoardStarted(Entity);

    fn register_probe_board(app: &mut App) {
        app.add_systems(Startup, |mut commands: Commands| {
            let panel = commands
                .spawn((
                    probe_node(0.0),
                    BackgroundColor(Color::WHITE),
                    MockControl("probe"),
                ))
                .id();
            commands.insert_resource(ProbeBoardStarted(panel));
        })
        .add_systems(Update, choose_probe_variant)
        .add_systems(
            PostStartup,
            |mut camera: Single<&mut Camera, With<IsDefaultUiCamera>>| {
                camera.computed.target_info = Some(RenderTargetInfo {
                    physical_size: UVec2::new(WIDTH, HEIGHT),
                    scale_factor: 1.0,
                });
            },
        )
        .init_resource::<UiSurface>()
        .init_resource::<FontCx>()
        .init_resource::<FontAtlasSet>()
        .init_resource::<LayoutCx>()
        .init_resource::<ScaleCx>()
        .init_resource::<TextPipeline>()
        .init_resource::<RemSize>()
        .add_plugins((
            HierarchyPropagatePlugin::<ComputedUiRenderTargetInfo>::new(PostUpdate),
            HierarchyPropagatePlugin::<ComputedUiTargetCamera>::new(PostUpdate),
        ))
        .configure_sets(
            PostUpdate,
            (
                UiSystems::Prepare,
                PropagateSet::<ComputedUiTargetCamera>::default(),
                PropagateSet::<ComputedUiRenderTargetInfo>::default(),
                UiSystems::Content,
                UiSystems::Layout,
                UiSystems::PostLayout,
            )
                .chain(),
        )
        .add_systems(
            PostUpdate,
            (
                propagate_ui_target_cameras.in_set(UiSystems::Prepare),
                (
                    load_font_assets_into_font_collection,
                    detect_text_needs_rerender,
                    measure_text_system,
                )
                    .chain()
                    .in_set(UiSystems::Content),
                ui_layout_system.in_set(UiSystems::Layout),
                text_system.in_set(UiSystems::PostLayout),
            ),
        );
    }

    fn choose_probe_variant(
        mut commands: Commands,
        keys: Res<ButtonInput<KeyCode>>,
        mut panel: Single<&mut BackgroundColor, With<MockControl>>,
    ) {
        let (variant, color) = if keys.just_pressed(KeyCode::Digit2) {
            ("day16", Color::srgb_u8(40, 50, 60))
        } else if keys.just_pressed(KeyCode::Digit1) {
            ("intermediate", Color::BLACK)
        } else {
            return;
        };
        panel.0 = color;
        commands.insert_resource(MockBoardVariant(variant));
    }

    fn probe_node(width: f32) -> (Node, InheritedVisibility) {
        (
            Node {
                width: Val::Px(width),
                height: Val::Px(40.0),
                ..default()
            },
            InheritedVisibility::VISIBLE,
        )
    }

    fn probe_width(app: &mut App, width: f32) {
        let panel = app.world().resource::<ProbeBoardStarted>().0;
        app.world_mut().get_mut::<Node>(panel).unwrap().width = Val::Px(width);
    }

    fn mock_ready(app: &App) -> bool {
        app.world()
            .resource::<readiness::MockReadiness>()
            .is_ready()
    }

    fn boot_mock(scratch: &Scratch, agent_playtest: bool) -> App {
        boot_probe(scratch, agent_playtest, None)
    }

    fn boot_probe(
        scratch: &Scratch,
        agent_playtest: bool,
        sidecar: Option<(PathBuf, &str)>,
    ) -> App {
        let settings = scratch.0.join("settings.txt");
        let mut args = [
            GAME_ID,
            "--settings",
            settings.to_str().unwrap(),
            "--continue",
            "--mock-board",
            "1",
        ]
        .map(str::to_owned)
        .to_vec();
        if agent_playtest {
            args.push("--agent-playtest".into());
        }
        let mut app = App::new();
        if let Some((path, requested)) = sidecar {
            app.insert_resource(observed::Observed::new(path, requested.into()));
        }
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            InputPlugin,
            AssetPlugin::default(),
        ))
        .add_message::<WindowEvent>()
        .init_asset::<Font>()
        .init_asset::<Image>()
        .init_asset::<TextureAtlasLayout>()
        .init_asset_loader::<FontLoader>()
        .insert_resource(TestBoardRenderers(&[(1, register_probe_board)]))
        .add_plugins(AetherfallPlugin::from_args(args));
        app.update();
        app
    }

    fn park_pointer(app: &mut App) {
        let mut window = fixed_window();
        window.set_cursor_position(Some(Vec2::new(1599.0, 899.0)));
        app.world_mut().spawn((window, PrimaryWindow));
    }

    #[test]
    fn mock_observation_uses_parked_stable_layout_and_rendered_text() {
        let scratch = Scratch::new("mock-observed");
        let sidecar = scratch.0.join("1-default.observed.json");
        let mut app = boot_probe(&scratch, false, Some((sidecar.clone(), "default")));
        let panel = app.world().resource::<ProbeBoardStarted>().0;
        let world = app.world_mut();
        let font = world.resource_mut::<Assets<Font>>().add(Font::from_bytes(
            include_bytes!("../../../../assets/fonts/Inter-Regular.ttf").into(),
        ));
        world
            .entity_mut(panel)
            .insert((
                Text::new("Probe "),
                TextFont::default().with_font(font.clone()),
                TextColor(Color::srgb_u8(11, 22, 33)),
                MockStyleRole("probe-label"),
            ))
            .with_child((
                TextSpan::new("\"live\""),
                TextFont::default().with_font(font),
                TextColor(Color::srgb_u8(11, 22, 33)),
            ));

        probe_width(&mut app, 120.0);
        for _ in 0..3 {
            app.update();
        }
        assert!(mock_ready(&app));
        assert!(!sidecar.exists());

        park_pointer(&mut app);
        app.world_mut().entity_mut(panel).insert(Hovered(true));
        for _ in 0..3 {
            app.update();
        }
        assert!(!sidecar.exists());

        app.world_mut()
            .entity_mut(panel)
            .insert((Hovered(false), Pressed));
        for _ in 0..3 {
            app.update();
        }
        assert!(!sidecar.exists());

        app.world_mut().entity_mut(panel).remove::<Pressed>();
        app.update();
        assert!(!sidecar.exists());
        probe_width(&mut app, 128.0);
        app.world_mut().get_mut::<Node>(panel).unwrap().left = Val::Px(-8.0);
        for _ in 0..2 {
            app.update();
            assert!(!sidecar.exists());
        }
        app.update();
        let json = std::fs::read_to_string(&sidecar).unwrap();
        assert!(json.contains(r#""board":1,"state":"default","viewport":[1600,900]"#));
        assert!(json.contains(
            r#""frame":{"bounds":[0,0,1600,900],"clipped":[0,0,1600,900],"semantics":{}}"#
        ));
        assert!(json.contains(r#""probe":{"bounds":[-8,0,128,40],"clipped":[0,0,120,40]"#));
        assert!(json.contains(r#""style_role":"probe-label","state":"default""#));
        assert!(json.contains(r#""text":"Probe \"live\"","line_boxes":[["#));
        assert!(
            json.contains(r#""font":{"family":"Inter","weight":400},"rgba":[11, 22, 33, 255]"#)
        );
        app.update();
        assert_eq!(std::fs::read_to_string(&sidecar).unwrap(), json);

        probe_width(&mut app, 140.0);
        app.update();
        assert!(!sidecar.exists());
        assert!(!app.world().resource::<observed::Observed>().active());
    }

    #[test]
    fn mock_observation_waits_for_a_stable_variant_selected_by_input() {
        let scratch = Scratch::new("mock-observed-variant");
        let sidecar = scratch.0.join("1-day16.observed.json");
        std::fs::write(&sidecar, r#"{"board":1,"state":"day16"}"#).unwrap();
        let mut app = boot_probe(&scratch, false, Some((sidecar.clone(), "day16")));
        assert!(!sidecar.exists());

        probe_width(&mut app, 120.0);
        for _ in 0..3 {
            app.update();
        }
        assert!(mock_ready(&app));
        assert!(!app.world().contains_resource::<MockBoardVariant>());
        park_pointer(&mut app);
        for _ in 0..3 {
            app.update();
            assert!(!sidecar.exists());
        }

        // The intermediate view can settle without supplying the requested capture.
        let mut windows = app
            .world_mut()
            .query_filtered::<&mut Window, With<PrimaryWindow>>();
        windows
            .single_mut(app.world_mut())
            .unwrap()
            .set_cursor_position(Some(Vec2::new(32.0, 20.0)));
        tap(&mut app, KeyCode::Digit1);
        assert_eq!(app.world().resource::<MockBoardVariant>().0, "intermediate");
        assert!(!sidecar.exists());

        key(&mut app, KeyCode::Digit2, ButtonState::Pressed);
        app.update();
        assert_eq!(app.world().resource::<MockBoardVariant>().0, "day16");
        assert!(!sidecar.exists());
        key(&mut app, KeyCode::Digit2, ButtonState::Released);
        tap(&mut app, KeyCode::Digit1);

        key(&mut app, KeyCode::Digit2, ButtonState::Pressed);
        app.update();
        assert!(!sidecar.exists());
        key(&mut app, KeyCode::Digit2, ButtonState::Released);
        app.update();
        let json = std::fs::read_to_string(&sidecar).unwrap();
        assert!(json.contains(r#""board":1,"state":"day16","viewport":[1600,900]"#));
        assert!(json.contains(r#""background_rgba":[40, 50, 60, 255]"#));
        app.update();
        assert_eq!(std::fs::read_to_string(&sidecar).unwrap(), json);

        tap(&mut app, KeyCode::Digit1);
        assert!(!sidecar.exists());
        assert!(!app.world().resource::<observed::Observed>().active());
        tap(&mut app, KeyCode::Digit2);
        assert!(!sidecar.exists());
    }

    #[test]
    fn mock_observation_rejects_duplicate_ids() {
        let scratch = Scratch::new("mock-observed-duplicate");
        let sidecar = scratch.0.join("1-default.observed.json");
        let mut app = boot_probe(&scratch, false, Some((sidecar.clone(), "default")));
        probe_width(&mut app, 120.0);
        app.world_mut()
            .spawn((probe_node(80.0), MockRegion("probe")));
        park_pointer(&mut app);
        for _ in 0..3 {
            app.update();
        }
        assert!(mock_ready(&app));
        assert!(!app.world().resource::<observed::Observed>().active());
        assert!(!sidecar.exists());
    }

    #[test]
    fn mock_observation_write_failure_leaves_no_temporary_sidecar() {
        let scratch = Scratch::new("mock-observed-failure");
        let sidecar = scratch.0.join("1-default.observed.json");
        let mut app = boot_probe(&scratch, false, Some((sidecar.clone(), "default")));
        std::fs::create_dir(&sidecar).unwrap();
        probe_width(&mut app, 120.0);
        park_pointer(&mut app);
        for _ in 0..4 {
            app.update();
        }
        assert!(mock_ready(&app));
        assert!(!app.world().resource::<observed::Observed>().active());
        assert!(sidecar.is_dir());
        assert_eq!(std::fs::read_dir(&scratch.0).unwrap().count(), 1);
    }

    #[test]
    fn mock_readiness_requires_nonempty_layout() {
        let scratch = Scratch::new("mock-ready-empty");
        let mut app = boot_mock(&scratch, false);
        for _ in 0..3 {
            app.update();
            assert!(!mock_ready(&app));
        }
    }

    #[test]
    fn mock_readiness_waits_for_font_and_art_assets() {
        let scratch = Scratch::new("mock-ready-assets");
        let mut app = boot_mock(&scratch, false);
        probe_width(&mut app, 120.0);
        app.update();
        assert!(!mock_ready(&app));

        let world = app.world_mut();
        let font = world.resource::<Assets<Font>>().reserve_handle();
        let art = world.resource::<Assets<Image>>().reserve_handle();
        // The text and art both have zero width, as can happen before intrinsic measurement.
        world.spawn((probe_node(0.0), Text::new(""))).with_child((
            TextSpan::new("Probe"),
            TextFont::default().with_font(font.clone()),
        ));
        for _ in 0..2 {
            app.update();
            assert!(!mock_ready(&app));
        }

        let world = app.world_mut();
        world.spawn((probe_node(0.0), ImageNode::new(art.clone())));
        world
            .resource_mut::<Assets<Font>>()
            .insert(
                font.id(),
                Font::from_bytes(
                    include_bytes!("../../../../assets/fonts/Inter-Regular.ttf").into(),
                ),
            )
            .unwrap();
        for _ in 0..2 {
            app.update();
            assert!(!mock_ready(&app));
        }

        app.world_mut()
            .resource_mut::<Assets<Image>>()
            .insert(art.id(), Image::default())
            .unwrap();
        app.update();
        assert!(!mock_ready(&app));
        app.update();
        assert!(mock_ready(&app));
    }

    #[test]
    fn mock_readiness_restarts_after_geometry_changes_and_latches() {
        let scratch = Scratch::new("mock-ready-layout");
        let mut app = boot_mock(&scratch, false);
        for width in [120.0, 130.0, 0.0, 130.0] {
            probe_width(&mut app, width);
            app.update();
            assert!(!mock_ready(&app));
        }
        let panel = app.world().resource::<ProbeBoardStarted>().0;
        app.world_mut().get_mut::<Node>(panel).unwrap().left = Val::Px(8.0);
        app.update();
        assert!(!mock_ready(&app));
        app.update();
        assert!(mock_ready(&app));

        for width in [0.0, 60.0, 60.0] {
            probe_width(&mut app, width);
            app.update();
            assert!(mock_ready(&app));
        }
    }

    #[test]
    fn mock_f12_quits_only_in_agent_playtest() {
        let scratch = Scratch::new("mock-f12");
        let mut ordinary = boot_mock(&scratch, false);
        tap(&mut ordinary, KeyCode::F12);
        assert_eq!(ordinary.should_exit(), None);

        let mut agent = boot_mock(&scratch, true);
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
