//! Aetherfall's Bevy app.

mod ambience;
pub mod args;
mod battle_tooltips;
mod camera;
pub mod capture;
mod convert;
mod curve;
pub mod driver;
mod engine_shader;
mod fog;
mod frame_rate;
mod graphics;
pub mod home;
mod hud;
mod input;
mod label_fan;
pub mod mock_ui;
mod order_marks;
mod pause;
mod pick;
mod present;
mod readout;
mod scene;
pub mod script;
mod select;
mod settings_help;
mod shadow_size;
mod show;
mod slow_spots;
mod splash;
mod sync;
mod text;
mod time_buttons;
pub mod ui_feedback;
pub mod ui_theme;
pub mod widgets;

#[cfg(test)]
#[path = "soldiers/animation.rs"]
mod soldier_animation;
#[cfg(test)]
#[path = "soldiers/assets.rs"]
mod soldier_assets;
#[cfg(test)]
#[path = "soldiers/burst.rs"]
mod soldier_burst;
#[path = "soldiers/events.rs"]
mod soldier_events;
#[path = "soldiers/figures.rs"]
mod soldier_figures;
#[cfg(test)]
#[path = "soldiers/formation.rs"]
mod soldier_formation;
#[cfg(test)]
#[path = "soldiers/lod.rs"]
mod soldier_lod;
#[cfg(test)]
#[path = "soldier_probe/clock.rs"]
mod soldier_probe_clock;
#[cfg(test)]
#[path = "soldier_probe/config.rs"]
mod soldier_probe_config;
#[cfg(test)]
#[path = "soldier_probe/trace.rs"]
mod soldier_probe_trace;
#[path = "soldiers/proxy.rs"]
mod soldier_proxy;
#[cfg(test)]
#[path = "soldiers/retirement.rs"]
mod soldier_retirement;
#[cfg(test)]
#[path = "soldiers/surfaces.rs"]
mod soldier_surfaces;

use bevy::prelude::*;
use gt_camera::OrbitCameraPlugin;
use gt_gpu::{DEFAULT_LADDER, GovernorSystems, GpuCheckPlugin, QualityCeiling};
use gt_playtest::{AgentPlaytestPlugin, FrameTracePlugin};
use gt_settings::{
    Binding, Defaults, DisplayMode, DisplaySettings, PixelSize, PresetChanged, Settings,
    SettingsPlugin,
};

use args::{Flags, LaunchScene};
use camera::DeckRects;
use driver::{Match, add_driver, build_match};
use show::COLUMNS;

pub const GAME_ID: &str = "aetherfall";

#[derive(States, Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum AppState {
    #[default]
    Loading,
    Menu,
    Home,
    Match,
    Results,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Action {
    Pause,
    Stop,
    AttackMove,
    Hold,
    Follow,
    GroupModifier,
    Group1,
    Group2,
    Group3,
    Group4,
    Group5,
    Group6,
    Group7,
    Group8,
    Group9,
    HomeAlerts,
    HomePause,
    HomeNormal,
    HomeDouble,
    HomeTriple,
    WatchStair,
    HomeMonth,
    HomeNextStep,
    FootJump,
    FootCrouch,
    FootCrawl,
    FootRollAhead,
    FootRollBack,
    FootRollLeft,
    FootRollRight,
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    FootFall,
}

impl Action {
    /// All but the walk's own. They may hold every key that the city reads by itself, as a player
    /// may have stored one of them long ago.
    const BESIDE_THE_WALK: [Self; 23] = [
        Self::Pause,
        Self::Stop,
        Self::AttackMove,
        Self::Hold,
        Self::Follow,
        Self::GroupModifier,
        Self::Group1,
        Self::Group2,
        Self::Group3,
        Self::Group4,
        Self::Group5,
        Self::Group6,
        Self::Group7,
        Self::Group8,
        Self::Group9,
        Self::HomeAlerts,
        Self::HomePause,
        Self::HomeNormal,
        Self::HomeDouble,
        Self::HomeTriple,
        Self::WatchStair,
        Self::HomeMonth,
        Self::HomeNextStep,
    ];
}

#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum MatchSystems {
    Input,
    Step,
    Sync,
}

#[derive(Resource)]
pub struct GameFlags(pub Flags);

pub struct AetherfallPlugin {
    pub args: Vec<String>,
}

impl AetherfallPlugin {
    /// Validate startup before the executable creates a window or initializes audio.
    pub fn launch_flags(&self) -> Result<Flags, String> {
        args::check_sky_flashes_env(std::env::var_os("AETHERFALL_SKY_FLASHES").as_deref())?;
        args::parse(&self.args)
    }

    pub fn from_args(args: impl IntoIterator<Item = String>) -> Self {
        Self {
            args: args.into_iter().collect(),
        }
    }
}

impl Plugin for AetherfallPlugin {
    fn build(&self, app: &mut App) {
        let args = &self.args;
        let flags = self
            .launch_flags()
            .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
        if flags.walk_trial {
            info!("--walk-trial changes nothing: walking on foot is always there in live Home");
        }
        if let Some(board) = flags.mock_board {
            mock_ui::add_mock_board(app, board)
                .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
            if flags.agent_playtest {
                mock_ui::add_agent_quit(app);
            }
            return;
        }
        let game =
            build_match(&flags).unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
        app.init_state::<AppState>()
            .insert_resource(DisplayTrace::from_args(args))
            .add_plugins((
                AgentPlaytestPlugin::from_args(args.clone(), AppState::Match),
                frame_trace(args.clone(), &flags),
                GpuCheckPlugin::from_args(args.clone()),
                OrbitCameraPlugin::default(),
                settings_plugin(args.clone()),
            ))
            .add_systems(Update, apply_preset.before(GovernorSystems))
            .add_systems(Update, log_display_settings);
        shadow_size::add_governor(app, args.clone());
        add_game(app, flags, game);
    }
}

/// The state the launch enters after loading.
fn first_state(flags: &Flags) -> AppState {
    if flags.scene() == LaunchScene::Battle {
        AppState::Match
    } else {
        AppState::Home
    }
}

/// `--trace-frames FILE` records the frames of the state the launch opens and of no other: a run
/// that starts in Home has no rows for a battle fought in between.
fn frame_trace(args: Vec<String>, flags: &Flags) -> FrameTracePlugin<AppState> {
    FrameTracePlugin::from_args(args, first_state(flags), COLUMNS.to_vec())
}

#[derive(Resource)]
struct DisplayTrace {
    settings_path: String,
    last_sizes: Option<(PixelSize, PixelSize)>,
}

impl DisplayTrace {
    fn from_args(args: &[String]) -> Self {
        let settings_path = args
            .iter()
            .position(|arg| arg == "--settings")
            .and_then(|index| args.get(index + 1))
            .filter(|value| !value.starts_with("--"))
            .map_or_else(
                || {
                    gt_settings::data_folder(GAME_ID)
                        .map(|folder| folder.join("settings.txt"))
                        .map(|path| path.display().to_string())
                        .unwrap_or_else(|error| format!("unavailable ({error})"))
                },
                |path| path.clone(),
            );
        Self {
            settings_path,
            last_sizes: None,
        }
    }
}

fn log_display_settings(
    settings: Res<Settings>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut trace: ResMut<DisplayTrace>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let configured = settings.display();
    let window_size = PixelSize {
        width: window.resolution.physical_width(),
        height: window.resolution.physical_height(),
    };
    let sizes = (configured.size, window_size);
    if trace.last_sizes == Some(sizes) {
        return;
    }
    info!(
        "Display settings: file={} mode={} size={} window={}",
        trace.settings_path, configured.mode, configured.size, window_size
    );
    trace.last_sizes = Some(sizes);
}

/// The decks the battle camera moves over, with the flagship of the player's seat.
pub(crate) fn deck_rects(game: &Match) -> DeckRects {
    let islands = game.sim.islands();
    let home = islands
        .iter()
        .find(|island| island.home_of == Some(game.human))
        .expect("the map has a flagship for each seat")
        .id;
    DeckRects {
        all: islands.iter().map(pick::deck_rect).collect(),
        home,
    }
}

pub(crate) fn add_game(app: &mut App, flags: Flags, game: Match) {
    graphics::add_startup_graphics(app);
    let decks = deck_rects(&game);
    let no_edge_pan = flags.no_edge_pan;
    capture::add_capture(app);
    if !home::add_home(app, &flags) {
        // A refused installation has only the recovery screen and quit shortcut.
        return;
    }
    let first_state = first_state(&flags);
    if first_state == AppState::Home {
        splash::add_splash(app, &flags);
        home::add_preview(app, &flags);
        home::travel::add_travel(app, &flags);
        AetherfallPlugin::add_home_sky(app, &flags);
        AetherfallPlugin::add_city_flow(app);
        AetherfallPlugin::add_city_stone(app, &flags);
    }
    settings_help::add(app, &flags);
    slow_spots::add_slow_spots(app, &flags);
    app.insert_resource(game).insert_resource(decks);
    add_driver(app, &flags);
    ui_feedback::add_ui_feedback(app, &flags);
    ambience::add_ambience(app, &flags);
    frame_rate::add_frame_rate(app, &flags);
    battle_tooltips::add(app, &flags);
    app.insert_resource(GameFlags(flags));
    ui_theme::add_ui_theme(app);
    widgets::add_widgets(app);
    pause::add_pause(app);
    camera::add_camera(app, no_edge_pan);
    present::add_present(app);
    scene::add_scene(app);
    input::add_input(app);
    sync::add_sync(app);
    order_marks::add_order_marks(app);
    hud::add_hud(app);
    show::add_show(app);
    app.add_systems(
        PreUpdate,
        (move |mut next: ResMut<NextState<AppState>>| next.set(first_state))
            .run_if(in_state(AppState::Loading))
            .run_if(home::city_ready),
    );
}

fn apply_preset(
    mut changed: MessageReader<PresetChanged>,
    mut ceiling: ResMut<QualityCeiling>,
    graphics: Res<graphics::StartupGraphics>,
) {
    for &PresetChanged(preset) in changed.read() {
        let rung = preset
            .checked_sub(1)
            .unwrap_or_else(|| graphics.auto_ceiling());
        *ceiling = QualityCeiling(rung);
    }
}

pub(crate) fn settings_plugin(args: Vec<String>) -> SettingsPlugin<Action> {
    let settings = home::on_foot::taken_keys()
        .fold(SettingsPlugin::from_args(args, GAME_ID), |settings, key| {
            settings.reserve_except(key, &Action::BESIDE_THE_WALK)
        })
        .reduce_motion_row(true)
        .reserve(&[Binding::Key(home::on_foot::WALK_KEY)])
        // Keep the saved binding for the old direct Settings shortcut.
        .action("settings", Action::Pause, Binding::Key(KeyCode::Escape))
        .label("settings", text::PAUSE_CONTROL)
        .action("stop", Action::Stop, Binding::Key(KeyCode::KeyS))
        .label("stop", "Stop the selection")
        .action(
            "attack_move",
            Action::AttackMove,
            Binding::Key(KeyCode::KeyA),
        )
        .label("attack_move", "Attack-move")
        .action("hold", Action::Hold, Binding::Key(KeyCode::KeyH))
        .label("hold", "Hold position")
        .action("follow", Action::Follow, Binding::Key(KeyCode::KeyF))
        .label("follow", "Focus and follow the selected squad")
        .action(
            "group_modifier",
            Action::GroupModifier,
            Binding::Key(KeyCode::ControlLeft),
        )
        .label("group_modifier", "Group modifier")
        .action("group_1", Action::Group1, Binding::Key(KeyCode::Digit1))
        .label("group_1", "Group 1")
        .action("group_2", Action::Group2, Binding::Key(KeyCode::Digit2))
        .label("group_2", "Group 2")
        .action("group_3", Action::Group3, Binding::Key(KeyCode::Digit3))
        .label("group_3", "Group 3")
        .action("group_4", Action::Group4, Binding::Key(KeyCode::Digit4))
        .label("group_4", "Group 4")
        .action("group_5", Action::Group5, Binding::Key(KeyCode::Digit5))
        .label("group_5", "Group 5")
        .action("group_6", Action::Group6, Binding::Key(KeyCode::Digit6))
        .label("group_6", "Group 6")
        .action("group_7", Action::Group7, Binding::Key(KeyCode::Digit7))
        .label("group_7", "Group 7")
        .action("group_8", Action::Group8, Binding::Key(KeyCode::Digit8))
        .label("group_8", "Group 8")
        .action("group_9", Action::Group9, Binding::Key(KeyCode::Digit9))
        .label("group_9", "Group 9")
        .action(
            "home_alerts",
            Action::HomeAlerts,
            Binding::Key(KeyCode::Tab),
        )
        .label("home_alerts", "Next alert")
        .action(
            "home_pause",
            Action::HomePause,
            Binding::Key(KeyCode::Space),
        )
        .label("home_pause", "Pause or play")
        .action(
            "home_normal",
            Action::HomeNormal,
            Binding::Key(KeyCode::Digit0),
        )
        .label("home_normal", "Normal speed")
        // Settings files hold this name with the player's own key. Under another name 2x would lose it.
        .action(
            "home_slower",
            Action::HomeDouble,
            Binding::Key(KeyCode::Minus),
        )
        .label("home_slower", "2x speed")
        .action(
            "home_faster",
            Action::HomeTriple,
            Binding::Key(KeyCode::Equal),
        )
        .label("home_faster", "3x speed")
        .action(
            "watch_stair",
            Action::WatchStair,
            Binding::Key(KeyCode::KeyV),
        )
        .label("watch_stair", "Hold to look from the Watch Stair")
        .action("home_month", Action::HomeMonth, Binding::Key(KeyCode::KeyM))
        .label("home_month", "Open or close The Month")
        .action(
            "home_next_step",
            Action::HomeNextStep,
            Binding::Key(KeyCode::KeyN),
        )
        .label("home_next_step", "Go to the next step")
        // A group of its own: a new key here cannot clash with one the player has stored elsewhere.
        // In a walk it takes the key of Pause or play from the city.
        .action_in(
            "On foot",
            "foot_jump",
            Action::FootJump,
            Binding::Key(KeyCode::Space),
        )
        .label("foot_jump", "Jump")
        .action_in(
            "On foot",
            "foot_crouch",
            Action::FootCrouch,
            Binding::Key(KeyCode::KeyC),
        )
        .label("foot_crouch", "Hold to crouch")
        .action_in(
            "On foot",
            "foot_crawl",
            Action::FootCrawl,
            Binding::Key(KeyCode::ControlLeft),
        )
        .label("foot_crawl", "Hold to crawl")
        .action_in(
            "On foot",
            "foot_roll_ahead",
            Action::FootRollAhead,
            Binding::Key(KeyCode::Digit2),
        )
        .label("foot_roll_ahead", "Roll ahead")
        .action_in(
            "On foot",
            "foot_roll_back",
            Action::FootRollBack,
            Binding::Key(KeyCode::Digit3),
        )
        .label("foot_roll_back", "Roll back")
        .action_in(
            "On foot",
            "foot_roll_left",
            Action::FootRollLeft,
            Binding::Key(KeyCode::KeyQ),
        )
        .label("foot_roll_left", "Roll left")
        .action_in(
            "On foot",
            "foot_roll_right",
            Action::FootRollRight,
            Binding::Key(KeyCode::KeyE),
        )
        .label("foot_roll_right", "Roll right");
    #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    let settings = settings
        .action_in(
            "On foot",
            "foot_fall",
            Action::FootFall,
            Binding::Key(KeyCode::KeyZ),
        )
        .label("foot_fall", "Lose balance (hold to stay down)");
    settings
        .graphics_presets(&DEFAULT_LADDER.map(|rung| rung.name))
        .volume_channel(ui_feedback::UI, "UI")
        .volume_channel(ambience::AMBIENCE, "Ambience")
        .volume_channel(home::nature::NATURE, "Nature")
        .volume_channel(home::on_foot::footsteps::FOOTSTEPS, "Footsteps")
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
    use std::{
        path::{Path, PathBuf},
        time::Duration,
    };

    use bevy::app::OnAppExitSystems;
    use bevy::asset::{
        AssetPlugin,
        io::{AssetReaderError, AssetSourceId, file::FileAssetReader},
    };
    use bevy::input::keyboard::{Key, KeyboardInput};
    use bevy::input::mouse::MouseButtonInput;
    use bevy::input::{ButtonState, InputPlugin};
    use bevy::log::tracing_subscriber::{self, util::SubscriberInitExt};
    use bevy::state::app::StatesPlugin;
    use bevy::text::FontLoader;
    use bevy::time::TimeUpdateStrategy;
    use bevy::transform::TransformPlugin;
    use bevy::window::ExitSystems;
    use gt_camera::OrbitCamera;
    use gt_gpu::GpuFrameTime;

    use super::*;

    mod pause;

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
    pub(crate) const SKELETON_SCENARIO: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/scenarios/skeleton.ron"
    );

    pub(crate) fn sight_scenario(scratch: &Scratch) -> PathBuf {
        let path = scratch.0.join("sight.ron");
        std::fs::write(
            &path,
            r#"(
                squads: [
                    (seat: West, unit: "Bulwark Squad", at: (island: 1, layer: Deck, cell: (col: 10, row: 37))),
                    (seat: East, unit: "Tideline Skirmishers", at: (island: 1, layer: Deck, cell: (col: 30, row: 37))),
                    (seat: East, unit: "Tideline Skirmishers", at: (island: 1, layer: Deck, cell: (col: 28, row: 37))),
                    (seat: East, unit: "Tideline Skirmishers", at: (island: 1, layer: Deck, cell: (col: 31, row: 43))),
                    (seat: West, unit: "Bulwark Squad", at: (island: 1, layer: Underside, cell: (col: 31, row: 43))),
                ],
            )"#,
        )
        .unwrap();
        path
    }

    pub(crate) fn base_app(scratch: &Scratch, args: &[&str]) -> App {
        base_app_on(App::new(), scratch, args)
    }

    /// `base_app` built on `app`, which may bring asset sources of its own: those have to be
    /// registered before `AssetPlugin`.
    pub(crate) fn base_app_on(mut app: App, scratch: &Scratch, args: &[&str]) -> App {
        let settings = scratch.0.join("settings.txt");
        let mut argv = vec![
            GAME_ID.to_owned(),
            "--settings".to_owned(),
            settings.to_str().expect("a UTF-8 settings path").to_owned(),
        ];
        argv.extend(args.iter().map(|arg| (*arg).to_owned()));

        app.add_plugins((MinimalPlugins, StatesPlugin, InputPlugin, TransformPlugin))
            .add_message::<bevy::window::WindowEvent>()
            .add_plugins(AssetPlugin::default())
            .init_asset::<Font>()
            .init_asset_loader::<FontLoader>()
            .add_plugins((OrbitCameraPlugin::default(), settings_plugin(argv)))
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_asset::<Image>()
            .insert_resource(splash::SplashFolder(scratch.0.clone()))
            .insert_resource(home::TestNewsCache(scratch.0.join("news-cache.ron")))
            .insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        app
    }

    pub(crate) fn mock_renderer(app: &mut App) {
        app.init_asset::<bevy::audio::AudioSource>()
            .init_resource::<UiScale>();
        app.insert_sub_app(bevy::render::RenderApp, bevy::app::SubApp::new());
    }

    pub(crate) fn game_app(scratch: &Scratch, flags: &[&str]) -> App {
        game_app_with(scratch, flags, |_| {})
    }

    pub(crate) fn game_app_with(
        scratch: &Scratch,
        flags: &[&str],
        prepare: impl FnOnce(&mut App),
    ) -> App {
        let battle: Vec<_> = std::iter::once("--skip-menu")
            .chain(flags.iter().copied())
            .collect();
        launch_app_with(scratch, &battle, prepare)
    }

    pub(crate) fn launch_app_with(
        scratch: &Scratch,
        flags: &[&str],
        prepare: impl FnOnce(&mut App),
    ) -> App {
        let argv = std::iter::once(GAME_ID)
            .chain(flags.iter().copied())
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let mut app = base_app(scratch, flags);
        let flags = args::parse(&argv).unwrap();
        app.add_plugins((
            AgentPlaytestPlugin::from_args(argv.clone(), AppState::Match),
            frame_trace(argv, &flags),
        ))
        .insert_resource(GpuFrameTime::default())
        .init_state::<AppState>();
        prepare(&mut app);
        let game = build_match(&flags).unwrap();
        add_game(&mut app, flags, game);
        app
    }

    pub(crate) fn app(scratch: &Scratch, flags: &[&str]) -> App {
        let mut app = game_app(scratch, flags);
        app.update();
        app.update();
        app
    }

    pub(crate) fn key(app: &mut App, key_code: KeyCode, state: ButtonState) {
        let event = KeyboardInput {
            key_code,
            logical_key: Key::Dead(None),
            state,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        };
        app.world_mut()
            .write_message(bevy::window::WindowEvent::KeyboardInput(event.clone()));
        app.world_mut().write_message(event);
    }

    /// What `run` logs on the calling thread.
    pub(crate) fn logged_by(scratch: &Scratch, run: impl FnOnce()) -> String {
        let path = scratch.0.join("captured.txt");
        // With a single subscriber, tracing lets whichever thread logs a line first decide whether
        // it is on, so a parallel test could turn it off here. A second one makes it ask them all.
        let _second_subscriber = tracing_subscriber::registry().set_default();
        let _capture = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(std::fs::File::create(&path).expect("a log file"))
            .set_default();
        run();
        std::fs::read_to_string(&path).expect("the log")
    }

    /// Sends `AppExit` where `bevy_window` sends a closed window's: in `Last`'s `ExitSystems`,
    /// which `WindowPlugin` orders before `OnAppExitSystems`. A test app has no window plugin,
    /// so the order is configured here as `WindowPlugin` does.
    pub(crate) fn close_the_window_in_last(app: &mut App) {
        app.configure_sets(Last, OnAppExitSystems.after(ExitSystems))
            .add_systems(
                Last,
                (|mut exits: MessageWriter<AppExit>| {
                    exits.write(AppExit::Success);
                })
                .in_set(ExitSystems),
            );
    }

    pub(crate) fn tap(app: &mut App, key_code: KeyCode) {
        key(app, key_code, ButtonState::Pressed);
        app.update();
        key(app, key_code, ButtonState::Released);
        app.update();
    }

    pub(crate) fn shift_right_drag(app: &mut App, delta: Vec2) {
        key(app, KeyCode::ShiftLeft, ButtonState::Pressed);
        mouse(app, MouseButton::Right, ButtonState::Pressed);
        app.update();
        app.world_mut()
            .write_message(bevy::input::mouse::MouseMotion { delta });
        app.update();
        mouse(app, MouseButton::Right, ButtonState::Released);
        key(app, KeyCode::ShiftLeft, ButtonState::Released);
        app.update();
    }

    pub(crate) fn mouse(app: &mut App, button: MouseButton, state: ButtonState) {
        let event = MouseButtonInput {
            button,
            state,
            window: Entity::PLACEHOLDER,
        };
        app.world_mut()
            .write_message(bevy::window::WindowEvent::MouseButtonInput(event));
        app.world_mut().write_message(event);
    }

    #[test]
    fn headless_assets_use_the_runtime_asset_folder() {
        let scratch = Scratch::new("asset-folder");
        let app = base_app(&scratch, &[]);
        let assets = app.world().resource::<AssetServer>();
        let source = assets.get_source(AssetSourceId::Default).unwrap();
        let runtime_reader = FileAssetReader::new(AssetPlugin::default().file_path);
        let probe = Path::new("aetherfall-asset-root-probe-missing");

        // Bevy reports the resolved file path when the default reader cannot find an asset.
        let result = bevy::tasks::block_on(source.reader().read(probe));
        let Err(AssetReaderError::NotFound(path)) = result else {
            panic!("expected a missing asset path");
        };
        assert_eq!(path, runtime_reader.root_path().join(probe));
    }

    #[test]
    fn the_app_goes_from_loading_to_the_match() {
        let scratch = Scratch::new("loading-to-match");
        let mut app = game_app(&scratch, &[]);
        assert_eq!(
            *app.world().resource::<State<AppState>>().get(),
            AppState::Loading
        );
        app.update();
        assert_eq!(
            *app.world().resource::<State<AppState>>().get(),
            AppState::Match
        );
        app.update();
        assert_eq!(
            *app.world().resource::<State<AppState>>().get(),
            AppState::Match
        );
        assert!(app.world().contains_resource::<GameFlags>());
    }

    #[test]
    fn the_view_starts_over_the_humans_flagship() {
        for (seat, focus) in [
            ("west", [-600.0, 460.0, 0.0]),
            ("east", [600.0, 400.0, 0.0]),
        ] {
            let scratch = Scratch::new(seat);
            let mut app = app(&scratch, &["--seat", seat]);
            let world = app.world_mut();
            let camera = world.query::<&OrbitCamera>().single(world).unwrap();
            assert_eq!(camera.0.focus, focus);
        }
    }
}
