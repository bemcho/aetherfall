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
pub mod layout;
mod light;
mod preview;
mod preview_light;
mod scene;
mod steam;
pub mod text;
mod views;

#[allow(
    dead_code,
    reason = "the Library clicks links in M16 Task 12; the news panel clicks them in M22 Task 8"
)]
mod browser;
pub mod driver;
#[cfg(test)]
#[allow(dead_code, reason = "the live Home HUD mounts in M9 Task 10")]
mod hud;
#[cfg(test)]
#[allow(dead_code, reason = "unmounted until R007; compiled for test evidence")]
mod hud_alerts;
#[cfg(test)]
#[allow(dead_code, reason = "unmounted until R007; compiled for test evidence")]
mod hud_format;
#[cfg(test)]
#[allow(dead_code, reason = "unmounted until R007; compiled for test evidence")]
mod hud_model;
mod input;
#[cfg(test)]
#[allow(dead_code, reason = "unmounted until R007; compiled for test evidence")]
mod kite;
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
#[cfg(test)]
#[allow(
    dead_code,
    reason = "the Home pick systems wait for interactive place views"
)]
mod pick;
#[cfg(test)]
#[allow(
    dead_code,
    reason = "the Library and the leads card mount these in M16 Tasks 11 and 12; compiled for test evidence"
)]
mod reading;
#[cfg(test)]
#[allow(dead_code, reason = "unmounted until R007; compiled for test evidence")]
mod refusal;
#[allow(
    dead_code,
    reason = "the drag rules wait for the M10 app work; the news slot node ships with M22 Task 8"
)]
mod tree_wall;
#[cfg(test)]
#[allow(dead_code, reason = "unmounted until R007; compiled for test evidence")]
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

const TO_BATTLE: &str = "F4 Light · F6 Sky · F7 Home · F8 Science Bench · F9 Battle";
const TO_ROCK_CITY: &str = "F9 for Rock City";
// Leave the top row to the battle clock and tide status.
const BATTLE_HINT_TOP_PX: f32 = 52.0;

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HomeSystems {
    Input,
    Step,
    Sync,
}

/// A scene root that despawns with its descendants when Home exits.
#[derive(Component)]
#[require(DespawnOnExit<AppState> = DespawnOnExit(AppState::Home))]
pub struct HomeScene;

/// Registers the Table scene and the schedules used by Home systems.
pub fn add_home(app: &mut App, flags: &Flags) {
    driver::add_driver(app, flags);
    art::registration::add(app, flags.data.as_deref());
    input::add_input(app);
    app.add_systems(OnEnter(AppState::Home), spawn_home)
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
    if !flags.home && !flags.home_new && !flags.home_continue {
        app.add_systems(OnEnter(AppState::Home), preview::seed_rock_city);
    }
    preview_light::add(app);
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

fn spawn_hint(mut commands: Commands, state: Res<State<AppState>>, theme: Res<UiTheme>) {
    let state = *state.get();
    let margin = Val::Px(PANEL_MARGIN_PX);
    let mut node = Node {
        position_type: PositionType::Absolute,
        ..default()
    };
    let hint = if state == AppState::Home {
        node.left = margin;
        node.top = margin;
        node.max_width = Val::Percent(90.0);
        node.overflow = Overflow::clip();
        TO_BATTLE
    } else {
        node.right = margin;
        node.top = Val::Px(BATTLE_HINT_TOP_PX);
        TO_ROCK_CITY
    };
    let mut hint = commands.spawn((
        widgets::chip_at(
            node,
            widgets::label(
                &theme,
                hint,
                if state == AppState::Home {
                    widgets::SMALL_TEXT_PX
                } else {
                    widgets::TEXT_PX
                },
                UiFont::BodyMedium,
                UiTheme::PRIMARY_TEXT,
            ),
        ),
        WorldAnchorExclusion,
        GlobalZIndex(1),
    ));
    if state == AppState::Home {
        hint.insert(HomeScene);
    } else {
        hint.insert(DespawnOnExit(state));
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
    hud::add_hud(&mut app);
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
