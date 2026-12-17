//! Home entry and the Rock City preview.

mod art {
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the typed kit handles and LODs are for the deferred pilot"
        )
    )]
    mod assets;
    pub(super) mod glow;
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the validated catalogue, atlases and label offsets await presentation"
        )
    )]
    mod layout;
    pub(super) mod motion;
    #[cfg(test)]
    #[expect(
        dead_code,
        reason = "pilot preparation and live LOD updates await the retained baseline"
    )]
    mod pilot;
    pub(super) mod registration;
    pub(super) mod surface;
}
mod audio;
pub mod cards;
pub mod covenant_scene;
mod crowd;
pub mod layout;
mod light;
mod preview;
mod preview_light;
pub mod save_slot;
mod scene;
pub(crate) mod script;
mod sounds;
mod steam;
pub mod text;
mod views;

pub(crate) use self::{art::glow::TableLight, light::NIGHT_PM};

mod browser;
pub mod driver;
mod escape;
mod event_cards;
mod hud;
mod hud_alerts;
mod hud_format;
mod hud_model;
mod input;
mod kite;
mod library;
#[allow(
    dead_code,
    reason = "the news panel mounts the fetch and the view; some helpers wait for the walks"
)]
mod news;
mod news_fetch;
mod news_panel;

#[cfg(test)]
pub(crate) use news_panel::TestNewsCache;
pub(crate) use news_panel::no_news_panel;
mod pick;
#[allow(dead_code, reason = "a lead's word count is read by its tests only")]
mod reading;
mod refusal;
mod tree_wall;
mod ui_toggle;
mod walkers;
mod watch;

use bevy::{input::keyboard::KeyboardInput, prelude::*};
use gt_camera::OrbitCamera;
use gt_settings::{Actions, SettingsSystems, settings_closed};

use crate::{
    Action, AppState,
    args::Flags,
    camera,
    pause::pause_closed,
    scene::{IRONCROWN_PYLON, TIDEWARDEN_PYLON},
    ui_theme::{UiFont, UiTheme},
    widgets::{self, PANEL_MARGIN_PX, WorldAnchorExclusion},
};

use self::{driver::HomeLook, scene::FactionMarks, text::HomeText};

#[cfg(test)]
use crate::tests::Scratch;

const TO_BATTLE: &str = "F4 Light · F6 Sky · F7 Home · F8 Science Bench · F9 Battle\nRight drag to orbit · Wheel to zoom · F1 Hide UI";
// The Home clock owns the light in live Home play, so F4 is Rock City's alone.
const LIVE_TO_BATTLE: &str = "F1 Hide UI · F6 Sky · F7 Home · F8 Science Bench · F9 Battle";
const TO_ROCK_CITY: &str = "F9 for Rock City";
// Leave the top row to the battle clock and tide status, or to the Home date line.
const BELOW_TOP_ROW_PX: f32 = 52.0;

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HomeSystems {
    Input,
    Step,
    Sync,
}

/// Home's light writers run before this set in `PostUpdate`.
pub(crate) fn table_light_consumers() -> impl SystemSet {
    art::glow::UpdateGlow
}

/// What a launch shows at Home: the owner's Rock City preview, or live Home play started with
/// `--home`, `--new` or `--continue`.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HomeMode {
    RockCity,
    Live,
}

impl HomeMode {
    pub(crate) fn of(flags: &Flags) -> Self {
        if flags.home || flags.home_new || flags.home_continue {
            Self::Live
        } else {
            Self::RockCity
        }
    }
}

/// A scene root that despawns with its descendants when Home exits.
#[derive(Component)]
#[require(DespawnOnExit<AppState> = DespawnOnExit(AppState::Home))]
pub struct HomeScene;

/// Registers the Table scene, the sealed case, the hall rings and labels, the Trial kite, the
/// Tender card, the event cards and the Echo line, the tree wall, the leads card, the Library, the
/// walkers, the F1 key that hides the windows and the schedules used by Home systems. Live Home play
/// also mounts the clock-driven daylight, the HUD and the start card's Enter key.
pub fn add_home(app: &mut App, flags: &Flags) {
    let mode = HomeMode::of(flags);
    driver::add_driver(app, flags);
    escape::add_escape(app);
    ui_toggle::add_ui_toggle(app);
    art::registration::add(app, flags.data.as_deref());
    cards::add_cards(app);
    event_cards::add_event_cards(app);
    scene::add_sealed_case(app);
    views::add_hall_views(app);
    kite::add_kite(app);
    input::add_input(app);
    tree_wall::add_tree_wall(app);
    library::add_library(app, flags);
    watch::add_watch(app);
    walkers::add_walkers(app);
    script::add_home_script(app, flags);
    if mode == HomeMode::Live {
        light::add_light(app);
        hud::add_hud(app);
        audio::add_home_audio(app, flags);
        input::add_begin_key(app);
        if driver::writes_the_save(flags) {
            driver::add_save_writer(app);
        }
    }
    app.insert_resource(mode)
        .add_systems(OnEnter(AppState::Home), spawn_home)
        .configure_sets(
            FixedUpdate,
            HomeSystems::Step.run_if(in_state(AppState::Home)),
        )
        .configure_sets(
            Update,
            (HomeSystems::Input, HomeSystems::Sync)
                .chain()
                .run_if(in_state(AppState::Home)),
        );
    if flags.agent_playtest {
        app.add_systems(
            Update,
            agent_quit_outside_match.run_if(
                in_state(AppState::Home)
                    .or_else(in_state(AppState::Menu))
                    .or_else(in_state(AppState::Results)),
            ),
        );
    }
}

pub(crate) fn add_preview(app: &mut App, flags: &Flags) {
    let text = app.world().resource::<HomeLook>().text.clone();
    add_news_settings(app, text);
    news_panel::add_news(app, flags);
    app.add_systems(OnEnter(AppState::Home), spawn_hint)
        .add_systems(OnEnter(AppState::Match), spawn_hint)
        .add_systems(
            PreUpdate,
            toggle_preview
                .after(SettingsSystems::Actions)
                .run_if(pause_closed)
                .run_if(settings_closed()),
        );
    preview::add(app);
    preview_light::add(app);
    if HomeMode::of(flags) == HomeMode::RockCity {
        app.add_systems(OnEnter(AppState::Home), preview::seed_rock_city);
        preview_light::add_samples(app);
    }
    art::glow::add_glow(app);
    art::surface::add(app);
    steam::add(app);
}

/// Shares the loaded Home text and registers the news digest's Settings rows on startup, so the
/// rows are in place before any Settings screen opens (M22 Task 7).
pub(crate) fn add_news_settings(app: &mut App, text: HomeText) {
    app.insert_resource(text)
        .add_systems(Startup, news::register_news_settings);
}

fn spawn_home(
    mut commands: Commands,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let sun = DirectionalLight::default();
    commands.spawn((
        Camera3d::default(),
        Camera {
            clear_color: ClearColorConfig::Custom(camera::SKY),
            ..default()
        },
        Projection::Perspective(PerspectiveProjection {
            near: camera::STRATEGY_NEAR_M,
            far: camera::FAR_M,
            ..default()
        }),
        OrbitCamera(layout::table_orbit(&look.table)),
        camera::controls(false),
        preview_light::PreviewLight::new(sun.illuminance, camera::SKY),
        HomeScene,
    ));
    commands.spawn((
        sun,
        Transform::from_xyz(-3.0, 5.0, 2.0).looking_at(Vec3::ZERO, Vec3::Y),
        preview_light::PreviewSun,
        HomeScene,
    ));
    let marks = FactionMarks {
        ironcrown: IRONCROWN_PYLON,
        tidewardens: TIDEWARDEN_PYLON,
    };
    for root in scene::spawn_table(
        &mut commands,
        &look.table,
        &look.text,
        &marks,
        &theme,
        &mut meshes,
        &mut materials,
    ) {
        commands.entity(root).insert(HomeScene);
    }
    info!("Home ready");
}

/// The key hint chip of one scene: its words, their size and its corner.
struct KeyHint {
    words: &'static str,
    text_px: f32,
    node: Node,
}

impl KeyHint {
    fn at_home(words: &'static str, place: impl FnOnce(&mut Node)) -> Self {
        let mut node = Node {
            position_type: PositionType::Absolute,
            max_width: Val::Percent(90.0),
            overflow: Overflow::clip(),
            ..default()
        };
        place(&mut node);
        Self {
            words,
            text_px: widgets::SMALL_TEXT_PX,
            node,
        }
    }

    fn rock_city() -> Self {
        let margin = Val::Px(PANEL_MARGIN_PX);
        Self::at_home(TO_BATTLE, |node| (node.left, node.top) = (margin, margin))
    }

    /// Live Home play keeps the top left corner for the HUD's purse.
    fn live_home() -> Self {
        let margin = Val::Px(PANEL_MARGIN_PX);
        Self::at_home(LIVE_TO_BATTLE, |node| {
            (node.right, node.bottom) = (margin, margin);
        })
    }

    fn battle() -> Self {
        Self {
            words: TO_ROCK_CITY,
            text_px: widgets::TEXT_PX,
            node: Node {
                position_type: PositionType::Absolute,
                right: Val::Px(PANEL_MARGIN_PX),
                top: Val::Px(BELOW_TOP_ROW_PX),
                ..default()
            },
        }
    }
}

fn spawn_hint(
    mut commands: Commands,
    state: Res<State<AppState>>,
    mode: Res<HomeMode>,
    theme: Res<UiTheme>,
) {
    let state = *state.get();
    let hint = match (state, *mode) {
        (AppState::Home, HomeMode::RockCity) => KeyHint::rock_city(),
        (AppState::Home, HomeMode::Live) => KeyHint::live_home(),
        _ => KeyHint::battle(),
    };
    let mut chip = commands.spawn((
        widgets::chip_at(
            hint.node,
            widgets::label(
                &theme,
                hint.words,
                hint.text_px,
                UiFont::BodyMedium,
                UiTheme::PRIMARY_TEXT,
            ),
        ),
        WorldAnchorExclusion,
        GlobalZIndex(1),
    ));
    if state == AppState::Home {
        chip.insert(HomeScene);
    } else {
        chip.insert(DespawnOnExit(state));
    }
}

fn agent_quit_outside_match(
    mut keyboard: MessageReader<KeyboardInput>,
    mut exits: MessageWriter<AppExit>,
) {
    if keyboard
        .read()
        .any(|key| key.key_code == KeyCode::F12 && key.state.is_pressed() && !key.repeat)
    {
        exits.write(AppExit::Success);
    }
}

fn toggle_preview(
    keys: Res<ButtonInput<KeyCode>>,
    actions: Res<Actions<Action>>,
    state: Res<State<AppState>>,
    mut next: ResMut<NextState<AppState>>,
) {
    if keys.just_pressed(KeyCode::F9) && !actions.just_pressed(Action::Pause) {
        match state.get() {
            AppState::Home => next.set(AppState::Match),
            AppState::Match => next.set(AppState::Home),
            _ => {}
        }
    }
}

/// The Home HUD tests' app: `base_app` on the built-in Table and text, the driver's systems and
/// the HUD, with `sim` standing where the driver started it and the clock paused.
#[cfg(test)]
pub(crate) fn home_app_with(sim: af_home::sim::HomeSim) -> App {
    home_app_mounting(sim, hud::add_hud)
}

/// `home_app_with`, mounting `mount`'s systems in place of the HUD before Home is entered.
#[cfg(test)]
pub(crate) fn home_app_mounting(sim: af_home::sim::HomeSim, mount: impl FnOnce(&mut App)) -> App {
    use af_home::rate::{HomeRate, HomeSpeed};

    use crate::{tests::base_app, ui_theme::add_ui_theme};

    let scratch = Scratch::new(&format!(
        "home-app-{}",
        std::thread::current().name().unwrap_or("test")
    ));
    let mut flags = crate::args::parse(&[]).unwrap();
    flags.home_save = Some(scratch.0.join("home-save.ron"));
    let mut app = base_app(&scratch, &[]);
    app.insert_resource(Time::<Fixed>::from_hz(20.0))
        .insert_state(AppState::Loading)
        .insert_resource(pick::HomeSelection::default())
        .insert_resource(HomeScratch(scratch));
    add_ui_theme(&mut app);
    driver::add_driver(&mut app, &flags);
    escape::add_escape(&mut app);
    mount(&mut app);
    app.update();
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Home);
    app.update();

    let mut game = app.world_mut().resource_mut::<driver::HomeGame>();
    game.log = af_home::trace::HomeLog::new(sim.data().hash(), None, sim.setup().clone());
    game.rate = HomeRate::new(sim.data().clock.fast_multiplier);
    game.sim = sim;
    game.speed = HomeSpeed::Paused;
    game.outbox.clear();
    app
}

/// Updates the app until the Home clock reaches `target`, failing if it stops short.
#[cfg(test)]
pub(crate) fn reach_tick(app: &mut App, target: af_home::time::HomeTick) {
    use af_home::rate::FIXED_STEPS_PER_HOME_TICK;

    let tick = |app: &App| app.world().resource::<driver::HomeGame>().sim.tick();
    let remaining = target.saturating_sub(tick(app));
    for _ in 0..remaining * FIXED_STEPS_PER_HOME_TICK {
        if tick(app) >= target {
            break;
        }
        app.update();
    }
    assert_eq!(tick(app), target);
}

/// A live `--home --new` launch with its save in the test's scratch folder, entered once.
#[cfg(test)]
pub(crate) fn live_home_app(scratch: &Scratch, prepare: impl FnOnce(&mut App)) -> App {
    let save = scratch.0.join("home-save.ron");
    let flags = ["--home", "--new", "--home-save", save.to_str().unwrap()];
    let mut app = crate::tests::launch_app_with(scratch, &flags, prepare);
    app.update();
    app
}

/// The text of every node marked `C`, sorted.
#[cfg(test)]
pub(crate) fn texts<C: Component>(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let mut lines: Vec<String> = world
        .query_filtered::<&Text, With<C>>()
        .iter(world)
        .map(|text| text.0.clone())
        .collect();
    lines.sort();
    lines
}

/// Keeps the test's scratch folder until the app is dropped.
#[cfg(test)]
#[derive(Resource)]
struct HomeScratch(
    #[allow(dead_code, reason = "held only so its folder is removed with the app")] Scratch,
);

#[cfg(test)]
mod tests;
