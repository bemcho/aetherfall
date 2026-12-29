//! The startup splash and the renderer's cover both hold Home's clock and input.
//! Skip reads presses before Home discards them. Once the renderer releases Home,
//! ordinary starts finish the splash and playtests release input before the next press.

use std::{path::PathBuf, time::Duration};

use bevy::{
    prelude::*,
    render::{
        RenderApp, RenderStartup, init_gpu_resource,
        render_resource::{PipelineCache, SpecializedRenderPipelines, TextureFormat},
    },
    ui::FocusPolicy,
    ui_render::{UiPipeline, UiPipelineKey, init_ui_pipeline},
    window::PrimaryWindow,
};
use gt_settings::ReduceMotion;
use gt_splash::{Splash, SplashClosed, SplashPlugin, SplashReady, SplashSystems};

mod loading;

use crate::{
    AppState, GAME_ID,
    args::Flags,
    camera::SKY,
    graphics::{DetectedPreset, StartupGraphics},
    scene::{Cover, HomeCover},
    text,
    ui_theme::{UiFont, UiTheme},
};

mod turn {
    use std::{fmt, fs, io, path::Path};

    pub(super) const NAMES: [&str; 3] = ["rock-city", "oriel-lakes", "undercliff"];

    #[derive(Debug)]
    pub(super) enum Error {
        Read(io::Error),
        Invalid,
        Write(io::Error),
    }

    impl fmt::Display for Error {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match self {
                Self::Read(err) => write!(f, "cannot read splash.txt: {err}"),
                Self::Invalid => f.write_str("invalid picture number in splash.txt"),
                Self::Write(err) => write!(f, "cannot save splash.txt: {err}"),
            }
        }
    }

    impl std::error::Error for Error {}

    fn read(path: &Path) -> Result<usize, Error> {
        match fs::read_to_string(path) {
            Ok(number) => number
                .trim()
                .parse()
                .ok()
                .filter(|&n| n < NAMES.len())
                .ok_or(Error::Invalid),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(0),
            Err(err) => Err(Error::Read(err)),
        }
    }

    pub(super) fn next(folder: &Path, mut warn: impl FnMut(Error)) -> &'static str {
        let path = folder.join("splash.txt");
        let index = read(&path).unwrap_or_else(|err| {
            warn(err);
            0
        });
        let next = (index + 1) % NAMES.len();
        if let Err(err) =
            fs::create_dir_all(folder).and_then(|()| fs::write(path, next.to_string()))
        {
            warn(Error::Write(err));
        }
        NAMES[index]
    }
}

#[derive(Resource)]
pub(crate) struct SplashFolder(pub PathBuf);

#[derive(Resource)]
struct PictureName(&'static str);

#[derive(Component)]
struct Loading;

#[derive(Component)]
struct Caption;

// The loading camera draws the splash in 8 bits. Home can change the window's
// UI to 16 bits, including on the presenter used above native render scale.
// Bevy keys the pictures, plain fills and letters by this same pair.
const HOME_UI: UiPipelineKey = UiPipelineKey {
    target_format: TextureFormat::Rgba16Float,
    anti_alias: true,
};

/// Queue the second format while the city still waits for shaders. Otherwise
/// the first Home frame can draw the panel gradients without the splash or text.
fn prepare_home_ui(
    cache: Res<PipelineCache>,
    ui: Res<UiPipeline>,
    mut pipelines: ResMut<SpecializedRenderPipelines<UiPipeline>>,
) {
    pipelines.specialize(&cache, &ui, HOME_UI);
}

pub(crate) fn add_splash(app: &mut App, flags: &Flags) {
    // A film starts on the first picture of the scene, and leaves `splash.txt` alone.
    if flags.capture.is_some() {
        return;
    }
    let Some(render) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render.add_systems(
        RenderStartup,
        prepare_home_ui
            .after(init_ui_pipeline)
            .after(init_gpu_resource::<SpecializedRenderPipelines<UiPipeline>>),
    );
    app.add_plugins(SplashPlugin)
        .add_systems(Startup, spawn)
        .add_systems(Update, place_caption.run_if(any_with_component::<Caption>))
        .add_systems(
            Update,
            loading::update.run_if(any_with_component::<Loading>),
        );
    if flags.short_splash {
        // Extraction can release Home after Last. The next First already belongs to the walker.
        app.add_systems(
            First,
            dismiss.run_if(home_ready).before(SplashSystems::Skip),
        )
        .add_systems(
            PostUpdate,
            dismiss.run_if(home_ready).before(SplashSystems::Advance),
        );
    } else {
        app.add_systems(
            PostUpdate,
            home_ready
                .pipe(ready)
                .run_if(any_with_component::<Splash>)
                .before(SplashSystems::Advance),
        )
        .add_systems(
            First,
            log_picture
                .after(bevy::time::TimeSystems)
                .run_if(any_with_component::<Splash>),
        )
        .add_systems(Last, (log_fade, log_closed));
    }
}

fn home_ready(
    state: Res<State<AppState>>,
    covers: Query<(), (With<Cover>, With<HomeCover>)>,
) -> bool {
    *state.get() == AppState::Home && covers.is_empty()
}

fn dismiss(mut commands: Commands, roots: Query<Entity, With<Splash>>) {
    for root in &roots {
        commands.entity(root).despawn();
    }
}

fn ready(
    In(home_ready): In<bool>,
    time: Res<Time<Real>>,
    mut first: Local<Option<Duration>>,
    mut commands: Commands,
    motion: Res<ReduceMotion>,
    mut roots: Query<(Entity, &mut Splash), Without<SplashReady>>,
    labels: Query<Entity, With<Loading>>,
) {
    // Start on the same first PostUpdate as gt_splash, even while Home loads.
    let start = *first.get_or_insert(time.elapsed());
    if !home_ready {
        return;
    }
    for (root, mut splash) in &mut roots {
        if motion.on() {
            splash.fade = Duration::ZERO;
        }
        commands.entity(root).insert(SplashReady);
        debug!(
            "Splash ready after {} ms",
            (time.elapsed() - start).as_millis()
        );
        for label in &labels {
            commands.entity(label).despawn();
        }
    }
}

// Wait until the frame with the new picture has passed through extraction.
fn log_picture(
    time: Res<Time<Real>>,
    mut first: Local<Option<Duration>>,
    name: Res<PictureName>,
    roots: Query<&Splash>,
    pictures: Query<(&ChildOf, &ImageNode), Added<ImageNode>>,
) {
    // gt_splash measures from its first PostUpdate. Added images belong to the previous frame.
    let start = *first.get_or_insert(time.elapsed());
    for (parent, image) in &pictures {
        if roots
            .get(parent.parent())
            .is_ok_and(|splash| splash.picture == image.image)
        {
            let shown = time.elapsed() - time.delta() - start;
            debug!(
                "Splash picture shown after {} ms: {}",
                shown.as_millis(),
                name.0
            );
        }
    }
}

fn log_fade(roots: Query<&BackgroundColor, With<Splash>>) {
    if roots.iter().any(|color| color.0.alpha() < 1.) {
        debug_once!("Splash fading");
    }
}

fn log_closed(name: Res<PictureName>, mut closed: MessageReader<SplashClosed>) {
    for event in closed.read() {
        info!(
            "Splash closed after {} ms: {}",
            event.visible.as_millis(),
            name.0
        );
    }
}

fn choose(folder: Option<&SplashFolder>) -> &'static str {
    let path = folder.map_or_else(
        || gt_settings::data_folder(GAME_ID),
        |folder| Ok(folder.0.clone()),
    );
    match path {
        Ok(folder) => turn::next(&folder, |err| {
            warn!("Splash in {}: {err}", folder.display())
        }),
        Err(err) => {
            warn!("Cannot locate splash.txt: {err}");
            turn::NAMES[0]
        }
    }
}

fn spawn(
    mut commands: Commands,
    assets: Res<AssetServer>,
    theme: Res<UiTheme>,
    folder: Option<Res<SplashFolder>>,
    detected: Res<DetectedPreset>,
    active: Res<StartupGraphics>,
) {
    let name = choose(folder.as_deref());
    commands.insert_resource(PictureName(name));
    commands
        .spawn((
            Splash {
                picture: assets.load(format!("art/splash/{name}.png")),
                background: SKY,
                hold: Duration::from_millis(2600),
                fade: Duration::from_millis(400),
            },
            HomeCover,
            DespawnOnExit(AppState::Home),
            GlobalZIndex(i32::MAX),
            Pickable::IGNORE,
            FocusPolicy::Pass,
        ))
        .with_children(|root| {
            root.spawn(shade());
            let preset = format!("GPU preset · Detected {} · Active {}", detected.0, *active);
            caption(root, &theme, preset);
        });
}

fn shade() -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            bottom: px(0),
            width: px(680),
            height: px(330),
            ..default()
        },
        BackgroundGradient::from(RadialGradient::new(
            UiPosition::BOTTOM_LEFT,
            RadialGradientShape::Ellipse(percent(100), percent(100)),
            vec![
                ColorStop::percent(SKY.with_alpha(0.9), 0.),
                ColorStop::percent(SKY.with_alpha(0.72), 48.),
                ColorStop::percent(SKY.with_alpha(0.), 100.),
            ],
        )),
        Pickable::IGNORE,
    )
}

fn caption(root: &mut ChildSpawnerCommands, theme: &UiTheme, preset: String) {
    root.spawn((
        Caption,
        Node {
            position_type: PositionType::Absolute,
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Start,
            row_gap: px(4),
            height: px(140),
            width: px(410),
            max_width: vw(82),
            ..default()
        },
        Pickable::IGNORE,
    ))
    .with_children(|caption| {
        caption.spawn((
            Text::new(text::SPLASH_TITLE),
            theme.font(UiFont::Heading, 48.),
            TextColor(UiTheme::PRIMARY_TEXT),
            Pickable::IGNORE,
        ));
        loading::spawn(caption, theme, preset);
    });
}

fn place_caption(
    windows: Query<&Window, With<PrimaryWindow>>,
    scale: Res<UiScale>,
    mut captions: Query<&mut Node, With<Caption>>,
) {
    let inset = if windows.single().is_ok_and(|w| w.width() / scale.0 < 800.) {
        px(24)
    } else {
        px(48)
    };
    for mut node in &mut captions {
        if node.left != inset {
            node.left = inset;
            node.bottom = inset;
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        home::{
            self,
            driver::{HomeGame, HomeSpeed},
        },
        pause::MatchPhase,
        tests::{Scratch, game_app_with, key, launch_app_with, mock_renderer, mouse, tap},
        widgets::ui_fixtures::{add_ui_layout, load_theme_fonts, open_the_screen},
    };
    use bevy::{input::ButtonState, time::TimeUpdateStrategy, ui::UiGlobalTransform};
    use std::fs;

    #[test]
    fn a_film_shows_no_splash_and_takes_no_turn() {
        let argv = [
            "aetherfall",
            "--rock-city",
            "--capture",
            "shot.ron",
            "--capture-out",
            "/films/one",
        ];
        let flags = crate::args::parse(&argv.map(str::to_owned)).unwrap();
        let mut app = App::new();
        app.insert_sub_app(RenderApp, bevy::app::SubApp::new());
        add_splash(&mut app, &flags);
        assert!(!app.is_plugin_added::<SplashPlugin>());
        assert!(!queues_ui_after_both_resources(&app));
    }

    // The device creates both resources afresh, also after a device loss.
    // A request before either exists can be lost when Home takes over.
    fn queues_ui_after_both_resources(app: &App) -> bool {
        use bevy::ecs::schedule::{IntoSystemSet, NodeId};
        let Some(startup) = app.sub_app(RenderApp).get_schedule(RenderStartup) else {
            return false;
        };
        let graph = startup.graph();
        let [Some(ui), Some(store), Some(request)] = [
            init_ui_pipeline.into_system_set().intern(),
            init_gpu_resource::<SpecializedRenderPipelines<UiPipeline>>
                .into_system_set()
                .intern(),
            prepare_home_ui.into_system_set().intern(),
        ]
        .map(|set| graph.system_sets.get_key(set).map(NodeId::Set)) else {
            return false;
        };
        let order = graph.dependency().graph();
        graph.hierarchy().graph().neighbors(request).any(|node| {
            node.is_system() && order.contains_edge(ui, node) && order.contains_edge(store, node)
        })
    }

    #[test]
    fn the_splash_prepares_the_home_ui_before_the_camera_changes() {
        use crate::graphics::renderer;
        use bevy::{ecs::system::RunSystemOnce, ui::DefaultUiCamera, window::WindowResolution};

        for scale in ["2", "1"] {
            let scratch = Scratch::new(&format!("splash-camera-{scale}"));
            let settings = format!(
                "game.gfx_scale = {scale}\ngame.gfx_aa = taa\ngame.gfx_home_look = on\ngame.clouds = ultra\n"
            );
            fs::write(scratch.0.join("settings.txt"), settings).unwrap();
            let mut app = home::live_home_app(&scratch, |app| {
                renderer_with_picture(app);
                app.world_mut().spawn((
                    Window {
                        resolution: WindowResolution::new(1920, 1080),
                        ..default()
                    },
                    PrimaryWindow,
                ));
            });
            let prepared = queues_ui_after_both_resources(&app);
            assert!(has::<Splash>(&mut app));
            assert!(!has::<SplashReady>(&mut app));

            // Read the actual UI target, including the second camera at 2×,
            // without a window or device. The mock render app has no extractor.
            app.remove_sub_app(RenderApp);
            renderer::attach_to_built(&mut app);
            let camera = app
                .world_mut()
                .run_system_once(|cameras: DefaultUiCamera| cameras.get())
                .unwrap()
                .expect("the camera showing the splash");
            assert_eq!(app.world().get::<Camera2d>(camera).is_some(), scale == "2");
            let first_home = renderer::draw_a_frame_of(&mut app, camera);
            assert_eq!(first_home.ui, TextureFormat::Rgba16Float);
            let smooth_ui = !matches!(
                app.world().get::<bevy::ui_render::UiAntiAlias>(camera),
                Some(bevy::ui_render::UiAntiAlias::Off)
            );
            assert!(
                prepared
                    && HOME_UI.target_format == first_home.ui
                    && HOME_UI.anti_alias == smooth_ui,
                "no UI pipeline requested for {:?} at {scale}× before the handoff",
                first_home.ui,
            );
        }
    }

    #[test]
    fn the_three_pictures_take_turns() {
        let scratch = Scratch::new("splash-turn");
        let folder = scratch.0.join("data");
        for name in ["rock-city", "oriel-lakes", "undercliff", "rock-city"] {
            assert_eq!(turn::next(&folder, |err| panic!("{err}")), name);
        }
    }

    #[test]
    fn a_bad_turn_file_starts_with_the_first() {
        let scratch = Scratch::new("splash-bad");
        let path = scratch.0.join("splash.txt");
        for bad in ["", "seven", "99", "3", "-1"] {
            fs::write(&path, bad).unwrap();
            let mut errors = Vec::new();
            assert_eq!(turn::next(&scratch.0, |e| errors.push(e)), "rock-city");
            assert!(matches!(errors.as_slice(), [turn::Error::Invalid]));
            assert_eq!(fs::read_to_string(&path).unwrap().trim(), "1");
        }
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        let mut errors = Vec::new();
        assert_eq!(turn::next(&scratch.0, |e| errors.push(e)), "rock-city");
        assert!(matches!(
            errors.as_slice(),
            [turn::Error::Read(_), turn::Error::Write(_)]
        ));
        let mut app = home::live_home_app(&scratch, mock_renderer);
        assert!(has::<Splash>(&mut app));
    }

    pub(crate) fn has<T: Component>(app: &mut App) -> bool {
        let world = app.world_mut();
        world
            .query_filtered::<(), With<T>>()
            .iter(world)
            .next()
            .is_some()
    }

    fn splash(app: &mut App) -> Entity {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<Splash>>()
            .single(world)
            .unwrap()
    }

    pub(crate) fn renderer_with_picture(app: &mut App) {
        fn supply_picture(mut roots: Query<&mut Splash>, mut images: ResMut<Assets<Image>>) {
            roots.single_mut().unwrap().picture = images.add(Image::default());
        }
        mock_renderer(app);
        app.add_systems(Startup, supply_picture.after(spawn));
    }

    pub(crate) fn loaded_home(scratch: &Scratch) -> App {
        home::live_home_app(scratch, renderer_with_picture)
    }

    pub(crate) fn uncover(app: &mut App) {
        let world = app.world_mut();
        let cover = world
            .query_filtered::<Entity, With<Cover>>()
            .single(world)
            .unwrap();
        assert_eq!(world.get::<GlobalZIndex>(cover).unwrap().0, i32::MAX - 1);
        world.despawn(cover);
    }

    pub(crate) fn advance(app: &mut App, ms: u64) {
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            ms,
        )));
        app.update();
    }

    #[test]
    fn only_the_chosen_picture_is_loaded() {
        let scratch = Scratch::new("splash-choice");
        fs::write(scratch.0.join("splash.txt"), "1").unwrap();
        let mut app = home::live_home_app(&scratch, mock_renderer);
        let root = splash(&mut app);
        let world = app.world();
        assert_eq!(world.get::<GlobalZIndex>(root).unwrap().0, i32::MAX);
        assert!(world.get::<HomeCover>(root).is_some());
        let server = world.resource::<AssetServer>();
        for name in turn::NAMES {
            assert_eq!(
                server
                    .get_handle::<Image>(format!("art/splash/{name}.png"))
                    .is_some(),
                name == "oriel-lakes"
            );
        }
    }

    #[test]
    fn the_splash_goes_after_the_home_cover() {
        for slow in [false, true] {
            let scratch = Scratch::new("splash-cover");
            let mut app = loaded_home(&scratch);
            assert!(has::<Loading>(&mut app));
            assert!(!has::<SplashReady>(&mut app));
            if slow {
                advance(&mut app, 90_000);
                assert!(has::<Cover>(&mut app));
                assert!(has::<Loading>(&mut app));
                assert!(!has::<SplashReady>(&mut app));
            }
            uncover(&mut app);
            assert!(!has::<Cover>(&mut app));
            advance(&mut app, 0);
            assert!(has::<SplashReady>(&mut app));
            assert!(!has::<Loading>(&mut app));
            if !slow {
                advance(&mut app, 2600);
            }
            advance(&mut app, 200);
            let root = splash(&mut app);
            let color = app.world().get::<BackgroundColor>(root).unwrap();
            assert!((color.0.alpha() - 0.5).abs() < 0.001);
            advance(&mut app, 199);
            assert!(has::<Splash>(&mut app));
            advance(&mut app, 1);
            assert!(!has::<Splash>(&mut app));
        }
    }

    #[test]
    fn escape_during_the_splash_alone_skips_without_pausing() {
        let scratch = Scratch::new("splash-escape");
        let mut app = loaded_home(&scratch);
        uncover(&mut app);
        advance(&mut app, 0);
        assert!(has::<SplashReady>(&mut app));
        assert!(!has::<Cover>(&mut app));

        key(&mut app, KeyCode::Escape, ButtonState::Pressed);
        advance(&mut app, 0);
        assert!(
            app.world()
                .resource::<Messages<bevy::input::keyboard::KeyboardInput>>()
                .is_empty()
        );
        key(&mut app, KeyCode::Escape, ButtonState::Released);
        advance(&mut app, 400);
        assert!(!has::<Splash>(&mut app));
        assert_eq!(
            *app.world().resource::<State<MatchPhase>>().get(),
            MatchPhase::Running
        );
    }

    #[test]
    fn the_key_that_skips_does_nothing_else() {
        use bevy::window::WindowEvent;

        for button in [false, true] {
            let scratch = Scratch::new("splash-input");
            let mut app = loaded_home(&scratch);
            if button {
                uncover(&mut app);
                mouse(&mut app, MouseButton::Left, ButtonState::Pressed);
            } else {
                key(&mut app, KeyCode::Escape, ButtonState::Pressed);
            }
            app.update();
            let events = app.world().resource::<Messages<WindowEvent>>();
            assert!(!events.get_cursor().read(events).any(|event| matches!(
                event,
                WindowEvent::MouseButtonInput(_) | WindowEvent::KeyboardInput(_)
            )));
            assert!(
                !app.world()
                    .resource::<ButtonInput<MouseButton>>()
                    .pressed(MouseButton::Left)
            );
            assert!(app.world().resource::<HomeGame>().outbox.is_empty());
            mouse(&mut app, MouseButton::Left, ButtonState::Released);
            key(&mut app, KeyCode::Escape, ButtonState::Released);
            if !button {
                // A key pressed during loading must still skip once Home is ready.
                uncover(&mut app);
                app.update();
            }
            advance(&mut app, 400);
            assert!(!has::<Splash>(&mut app));
            assert_eq!(
                *app.world().resource::<State<MatchPhase>>().get(),
                MatchPhase::Running
            );
            tap(&mut app, KeyCode::Escape);
            assert_eq!(
                *app.world().resource::<State<MatchPhase>>().get(),
                MatchPhase::PauseMenu
            );
        }
    }

    #[test]
    fn the_home_clock_waits_for_the_splash() {
        let scratch = Scratch::new("splash-clock");
        let mut app = loaded_home(&scratch);
        uncover(&mut app);
        let mut sim = af_home::testkit::home();
        af_home::testkit::start_day1(&mut sim);
        let tick = sim.tick();
        let mut game = app.world_mut().resource_mut::<HomeGame>();
        game.sim = sim;
        game.speed = HomeSpeed::One;
        advance(&mut app, 250);
        advance(&mut app, 2750);
        assert!(!has::<Splash>(&mut app));
        assert_eq!(app.world().resource::<HomeGame>().sim.tick(), tick);
        advance(&mut app, 250);
        assert_eq!(app.world().resource::<HomeGame>().sim.tick(), tick + 1);
    }

    #[test]
    fn a_battle_start_and_a_return_from_battle_have_no_splash() {
        let scratch = Scratch::new("splash-start");
        let mut battle = game_app_with(&scratch, &[], mock_renderer);
        battle.update();
        assert!(!has::<Splash>(&mut battle));
        let mut headless = home::live_home_app(&scratch, |_| {});
        assert!(!has::<Splash>(&mut headless));
        assert!(!scratch.0.join("splash.txt").exists());
        let mut app = home::live_home_app(&scratch, mock_renderer);
        for state in [AppState::Match, AppState::Home] {
            app.world_mut()
                .resource_mut::<NextState<AppState>>()
                .set(state);
            app.update();
            assert_eq!(*app.world().resource::<State<AppState>>().get(), state);
            assert!(!has::<Splash>(&mut app));
        }
    }

    #[test]
    fn ordinary_and_playtest_launches_keep_the_splash_hold() {
        for flags in [&["--rock-city"][..], &["--rock-city", "--agent-playtest"]] {
            let scratch = Scratch::new("splash-hold");
            let mut app = launch_app_with(&scratch, flags, renderer_with_picture);
            app.update();
            uncover(&mut app);
            advance(&mut app, 2599);
            assert!(has::<Splash>(&mut app));
        }
    }

    #[test]
    fn short_splash_does_not_wait() {
        fn pending_picture(mut roots: Query<&mut Splash>, images: Res<Assets<Image>>) {
            roots.single_mut().unwrap().picture = images.reserve_handle();
        }
        let scratch = Scratch::new("splash-agent");
        let mut app = launch_app_with(&scratch, &["--rock-city", "--short-splash"], |app| {
            mock_renderer(app);
            app.add_systems(Startup, pending_picture.after(spawn));
        });
        app.update();
        assert!(has::<Splash>(&mut app));
        uncover(&mut app);
        key(&mut app, KeyCode::Escape, ButtonState::Pressed);
        app.update();
        assert!(!has::<Splash>(&mut app));
        assert_eq!(
            *app.world().resource::<State<MatchPhase>>().get(),
            MatchPhase::PauseMenu
        );
    }

    #[test]
    fn reduce_motion_keeps_the_hold_but_omits_the_fade() {
        for forced in [false, true] {
            let scratch = Scratch::new("splash-motion");
            let mut app = loaded_home(&scratch);
            let mut motion = app.world_mut().resource_mut::<ReduceMotion>();
            motion.setting = !forced;
            motion.forced = forced;
            uncover(&mut app);
            advance(&mut app, 2599);
            assert!(has::<Splash>(&mut app));
            advance(&mut app, 1);
            assert!(!has::<Splash>(&mut app));
        }
    }

    #[test]
    fn the_splash_distinguishes_the_detected_tier_from_the_active_preset() {
        let scratch = Scratch::new("splash-preset");
        fs::write(scratch.0.join("settings.txt"), "game.gfx_memory = 4\n").unwrap();
        let mut app = launch_app_with(&scratch, &["--rock-city"], |app| {
            mock_renderer(app);
            app.insert_resource(crate::graphics::StartupGraphics::Compact);
        });
        app.update();
        let world = app.world_mut();
        assert!(
            world
                .query::<&Text>()
                .iter(world)
                .any(|line| { line.0 == "GPU preset · Detected 6 GB · Active 4 GB" })
        );
    }

    #[test]
    fn the_words_stay_inside_small_windows() {
        let scratch = Scratch::new("splash-layout");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |app| {
            add_ui_layout(app);
            app.add_plugins(bevy::ui_widgets::ButtonPlugin);
            mock_renderer(app);
        });
        let screen = open_the_screen(&mut app);
        app.update();
        load_theme_fonts(&mut app);
        for (width, height, inset) in [(720., 400., 24.), (1920., 1080., 48.)] {
            app.world_mut()
                .get_mut::<Window>(screen)
                .unwrap()
                .resolution
                .set(width, height);
            app.world_mut().write_message(bevy::window::WindowResized {
                window: screen,
                width,
                height,
            });
            app.update();
            app.update();
            let world = app.world_mut();
            let (node, transform) = world
                .query_filtered::<(&ComputedNode, &UiGlobalTransform), With<Caption>>()
                .single(world)
                .unwrap();
            let caption = Rect::from_center_size(transform.translation, node.size());
            assert!((height - caption.max.y - inset).abs() <= 1.);
            let track = world
                .query_filtered::<&ChildOf, With<loading::Fill>>()
                .single(world)
                .unwrap()
                .parent();
            let track_size = world.get::<ComputedNode>(track).unwrap().size();
            let position = world.get::<UiGlobalTransform>(track).unwrap().translation;
            let bar = Rect::from_center_size(position, track_size);
            assert!(track_size.x >= 300. && track_size.y >= 4.);
            assert!(bar.min.x >= inset - 1. && bar.max.x <= width - inset + 1.);
            assert!(bar.max.y <= height - inset + 1.);
            let mut seen = 0;
            for (text, node, transform) in world
                .query::<(&Text, &ComputedNode, &UiGlobalTransform)>()
                .iter(world)
            {
                let preset = text.0 == "GPU preset · Detected 16 GB · Active 16 GB";
                if !preset && !matches!(text.0.as_str(), "AETHERFALL" | "Loading…") {
                    continue;
                }
                let rect = Rect::from_center_size(transform.translation, node.size());
                if preset {
                    assert!(rect.min.y >= bar.max.y && node.size().y < 30.);
                }
                assert!(node.size().min_element() > 0. && rect.min.y >= 0. && rect.max.x <= width);
                assert!((rect.min.x - inset).abs() <= 1.);
                assert!(rect.max.y <= height - inset + 1.);
                seen += 1;
            }
            assert_eq!(seen, 3);
        }
    }
}
