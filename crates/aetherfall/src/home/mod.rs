//! Home entry and the Rock City preview.

mod art {
    mod active_eyes;
    mod arcade_bays;
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the typed kit handles and LODs are for the deferred pilot"
        )
    )]
    mod assets;
    pub(super) mod banners;
    pub(super) mod barrel_roofs;
    pub(super) mod city;
    mod flywheels;
    mod garden_stairs;
    pub(super) mod gardens;
    pub(super) mod glow;
    pub(crate) mod greenhouse;
    pub(super) mod hall_lights;
    mod house_domes;
    mod kerbs;
    pub(super) mod lamp_light;
    pub(super) mod lanterns;
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the validated catalogue, atlases and label offsets await presentation"
        )
    )]
    mod layout;
    pub(super) mod levels;
    pub(super) mod look;
    pub(super) mod metal;
    pub(super) mod motion;
    mod orbit_rails;
    pub(super) mod people_places;
    #[cfg(test)]
    #[expect(
        dead_code,
        reason = "pilot preparation and live LOD updates await the retained baseline"
    )]
    mod pilot;
    mod planets;
    pub(super) mod registration;
    pub(super) mod resident_cloth;
    pub(super) mod sky;
    #[path = "weather/storm.rs"]
    pub(super) mod storm;
    mod sun;
    pub(super) mod sun_record;
    pub(super) mod surface;
    pub(super) mod turning;
    mod vault_compass;
    pub(super) mod water;
    mod weigh_house_front;
    mod weigh_house_top;
    pub(super) mod windows;
}
#[cfg(test)]
pub(crate) use art::sky::hold_sky_painting;
mod alert_rows;
mod audio;
mod bench;
mod cache_file;
pub mod cards;
mod city_scale;
pub mod covenant_scene;
pub(crate) mod cover_map;
mod crowd;
mod districts;
pub mod ground;
pub mod layout;
mod light;
mod look_out;
mod pay_and_work;
mod people_shadow;
mod picture;
#[cfg(test)]
pub(crate) use art::city::NewCity;
pub(crate) use art::city::{CityWait, LoadingStep, ready as city_ready, stranded_pipelines};
pub(crate) use art::gardens::GardenLoading;
pub(crate) use picture::{picture_pending, picture_prepared};
mod preview;
mod preview_light;
mod save_folder;
mod save_on_disk;
pub mod save_slot;
mod saved_games;
pub(crate) use saved_games::{SaveOffer, SlotList, open_slot_window, saves_on_offer};
mod scene;
pub(crate) mod script;
mod sounds;
mod sun_shadows;
#[cfg(test)]
mod table_fixture;
pub mod text;
mod time_buttons;
pub(crate) mod tooltips;
pub(crate) mod travel;
mod views;

pub(crate) use self::art::glow::TableLight;
pub(crate) use self::art::greenhouse::{Extent, ShownHouse};
use art::city::LiveLabel;

mod browser;
pub mod driver;
mod escape;
mod event_cards;
mod finished_months;
mod game_tab;
mod hud;
#[cfg(test)]
pub(crate) use hud::StartCardPlaceholder;
mod hud_alerts;
mod hud_format;
mod hud_model;
mod input;
mod kite;
mod library;
mod month_window;
pub(crate) use month_window::{MonthInView, MonthWindow};
pub(crate) use window_order::WindowOrder;
mod month_words;
pub(crate) mod nature;
#[allow(
    dead_code,
    reason = "the news panel mounts the fetch and the view; some helpers wait for the walks"
)]
mod news;
mod news_fetch;
mod news_panel;
mod next_step_line;
mod next_step_words;

#[cfg(test)]
pub(crate) use news_panel::TestNewsCache;
pub(crate) use news_panel::no_news_panel;
pub(crate) mod on_foot;
mod pick;
#[allow(dead_code, reason = "a lead's word count is read by its tests only")]
mod reading;
mod refusal;
mod row_conditions;
mod tree_wall;
pub(crate) mod trial_card;
mod ui_toggle;
mod unread_days;
mod walkers;
mod watch;
mod window_order;

use bevy::{input::keyboard::KeyboardInput, input_focus::InputFocus, prelude::*};
use gt_camera::OrbitCamera;
use gt_settings::{Actions, Dialog, SettingsSystems, settings_closed};

use crate::{
    Action, AppState,
    args::{Flags, LaunchScene},
    camera,
    pause::pause_closed,
    scene::{IRONCROWN_PYLON, TIDEWARDEN_PYLON},
    ui_theme::{UiFont, UiTheme},
    widgets::{self, PANEL_MARGIN_PX, WorldAnchorExclusion},
};

use self::{
    driver::{HomeGame, HomeLook},
    scene::FactionMarks,
    text::HomeText,
    ui_toggle::RockCityView,
};

#[cfg(test)]
use crate::tests::Scratch;

// Four short lines, none wider than 252 px (Inter Medium 13 px): the hint's box then ends at x 293.
// It keeps the fanned names off itself (`WorldAnchorExclusion`). tools/test_city_hints.py measures it.
// `L Names` is on line 1: the F7 and F8 windows cover the lower lines of the hint when open.
const TO_BATTLE: &str = "F2 Districts · F4 Light · F6 Sky · L Names\nF7 Home · F8 Science Bench · F9 Battle\nRight drag to orbit · Wheel to zoom\nEsc Menu · F1 Hide UI";
// The Home clock owns the light in live Home play, so F4 is Rock City's alone.
const LIVE_TO_BATTLE: &str =
    "Esc Menu · F1 Hide UI · F2 Districts · F6 Sky · F7 Home · F8 Science Bench · F9 Battle";
// F3's hint, which only walks and tests see, is four lines too, none wider than 264 px: its box then
// ends at x 305, 31 px short of the Plot names. Two long lines of 108 characters hid them, three of 55
// left 11 px. `L Names` starts line 1, and F3 says "live Home" because F7 is the Home overview.
const PREVIEW_TO_HOME: &str = "L Names · F3 Back to live Home · F6 Sky\nF2 Districts · F4 Light · F7 Home · F9 Battle\nF8 Science Bench · Right drag to orbit\nWheel to zoom · F1 Hide UI";
const TO_ROCK_CITY: &str = "Esc Menu · F9 for Rock City";
// A Weighing is left by its card alone, so its hint offers no F9.
const IN_A_WEIGHING: &str = "Esc Menu";
pub(crate) const SHORT_VIEW_PX: f32 = 400.;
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

/// What Home shows. The launch sets it, and F3 switches a live game between `Live` and `Preview`.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HomeMode {
    /// The Rock City preview of a `--rock-city` launch, on its own seeded Month.
    RockCity,
    /// Live Home play on the player's Month.
    Live,
    /// Rock City shown over the live Month, whose clock stands still meanwhile.
    Preview,
}

impl HomeMode {
    /// A battle or a mock board never enters Home, so it mounts no live play.
    pub(crate) fn of(flags: &Flags) -> Self {
        match flags.scene() {
            LaunchScene::LiveHome => Self::Live,
            LaunchScene::RockCity | LaunchScene::Battle | LaunchScene::MockBoard => Self::RockCity,
        }
    }

    /// The view F3 goes to. A `--rock-city` launch has no live Home to go to.
    fn on_f3(self) -> Self {
        match self {
            Self::RockCity => Self::RockCity,
            Self::Live => Self::Preview,
            Self::Preview => Self::Live,
        }
    }

    fn view_name(self) -> &'static str {
        match self {
            Self::RockCity | Self::Preview => "Rock City",
            Self::Live => "live Home",
        }
    }
}

pub(crate) fn first_dawn_pending(mode: HomeMode, game: Option<&HomeGame>) -> bool {
    mode == HomeMode::Live
        && game.is_some_and(|game| {
            game.new_player_month && game.sim.tick() == 0 && game.speed != driver::HomeSpeed::Paused
        })
}

fn can_step(
    city: CityWait,
    covers: Query<(), With<crate::scene::HomeCover>>,
    mode: Res<HomeMode>,
    game: Option<Res<HomeGame>>,
) -> bool {
    !city.awaited() && (covers.is_empty() || first_dawn_pending(*mode, game.as_deref()))
}

/// Whether F3 shows Rock City over the live Month.
fn previewing(mode: Option<Res<HomeMode>>) -> bool {
    mode.is_some_and(|mode| *mode == HomeMode::Preview)
}

/// A scene root that despawns with its descendants when Home exits.
#[derive(Component)]
#[require(DespawnOnExit<AppState> = DespawnOnExit(AppState::Home))]
pub struct HomeScene;

/// Registers the Table scene, the sealed case, the hall labels, Trial kite state, the
/// Tender card, the event cards and the Echo line, the tree wall, the leads card, the Library, the
/// walkers, the F1 key that hides the windows, the F2 key that shows the district blocks and the
/// schedules used by Home systems. Live Home play also mounts the clock-driven daylight, the HUD,
/// the start card's Enter key and, where it writes its save, the player's save slots.
pub fn add_home(app: &mut App, flags: &Flags) -> bool {
    let mode = HomeMode::of(flags);
    if !driver::add_driver(app, flags) {
        return false;
    }
    escape::add_escape(app);
    ui_toggle::add_ui_toggle(app);
    districts::add_districts(app);
    art::registration::add(app, flags.data.as_deref());
    cards::add_cards(app);
    event_cards::add_event_cards(app);
    scene::add_sealed_case(app);
    views::add_hall_views(app);
    kite::add_kite(app);
    input::add_input(app);
    crate::ui_theme::whole_rows::add_bottom_fades(app);
    tree_wall::add_tree_wall(app);
    library::add_library(app, flags);
    trial_card::add_trial_card(app);
    watch::add_watch(app);
    app.init_resource::<city_scale::CityScale>();
    walkers::add_walkers(app);
    if flags.still_people {
        app.insert_resource(walkers::StillPeople);
    }
    people_shadow::add(app);
    script::add_home_script(app, flags);
    nature::add_nature(app, flags);
    on_foot::footsteps::add(app, flags.no_sound);
    if mode == HomeMode::Live {
        light::add_light(app);
        hud::add_hud(app);
        time_buttons::add_time_buttons(app);
        month_window::add_month_window(app);
        next_step_line::add_next_step_line(app);
        if flags.offers_walk() {
            on_foot::add(app);
        }
        audio::add_home_audio(app, flags);
        pay_and_work::add(app, flags);
        input::add_begin_key(app);
        if driver::writes_the_save(flags) {
            driver::add_save_writer(app);
            driver::register_slots(app, flags);
        }
    }
    next_step_line::add_row(app);
    picture::add(app, flags);
    app.insert_resource(mode)
        .add_systems(OnEnter(AppState::Home), spawn_home)
        .configure_sets(
            FixedUpdate,
            HomeSystems::Step
                .run_if(can_step)
                .run_if(in_state(AppState::Home))
                .run_if(not(previewing)),
        )
        .configure_sets(
            Update,
            (HomeSystems::Input, HomeSystems::Sync)
                .chain()
                .run_if(in_state(AppState::Home)),
        )
        .configure_sets(
            Update,
            HomeSystems::Input
                .run_if(art::city::can_interact)
                .run_if(not(any_with_component::<crate::scene::HomeCover>)),
        );
    if flags.agent_playtest {
        if mode == HomeMode::Live {
            input::add_city_walk(app, art::city::shows);
        } else if flags.scene() == LaunchScene::RockCity {
            preview::add_clock_key(app);
        }
        app.add_systems(
            Update,
            agent_quit_outside_match.run_if(
                in_state(AppState::Home)
                    .or_else(in_state(AppState::Menu))
                    .or_else(in_state(AppState::Results)),
            ),
        );
    }
    true
}

/// Registers the folder of the new Rock City as an asset source. It runs before `DefaultPlugins`,
/// which build the asset sources once.
pub fn register_city_source(app: &mut App) {
    art::city::register_source(app);
}

pub fn register_figure_source(app: &mut App) {
    on_foot::register_source(app);
}

pub(crate) fn add_preview(app: &mut App, flags: &Flags) {
    let text = app.world().resource::<HomeLook>().text.clone();
    add_news_settings(app, text);
    news_panel::add_news(app, flags);
    tooltips::add_tooltips(app, flags);
    app.add_systems(OnEnter(AppState::Home), spawn_hint)
        .add_systems(OnEnter(AppState::Match), spawn_hint)
        .add_systems(
            PreUpdate,
            toggle_preview
                .run_if(not(art::city::stopped))
                // A Weighing is left by its card, never by a key.
                .run_if(not(resource_exists::<travel::Weighing>))
                .after(SettingsSystems::Actions)
                .after(on_foot::WalkTakesItsKeys)
                .run_if(pause_closed)
                .run_if(settings_closed()),
        )
        .add_systems(
            OnEnter(AppState::Home),
            log_the_view.after(preview::seed_rock_city),
        );
    preview::add(app);
    preview_light::add(app);
    match HomeMode::of(flags) {
        HomeMode::RockCity => {
            app.add_systems(
                OnEnter(AppState::Home),
                preview::seed_rock_city.run_if(city_ready),
            );
        }
        HomeMode::Live | HomeMode::Preview => {
            if flags.agent_playtest {
                add_rock_city_key(app);
            }
        }
    }
    art::glow::add_glow(app);
    art::surface::add(app);
    art::city::add(app);
    art::city::add_names(app);
    art::gardens::add(app, flags.agent_playtest);
    art::greenhouse::add(app);
    art::look::add(app);
    cover_map::add(app);
    sun_shadows::add(app);
    art::sun_record::add(app);
    art::metal::add(app);
    art::hall_lights::add(app);
    art::lamp_light::add(app);
    art::turning::add(app);
    art::people_places::play::add(app);
    art::levels::add(app);
    art::windows::add(app);
    art::barrel_roofs::add(app);
    art::banners::add(app);
    art::resident_cloth::add(app);
}

/// F3, temporary and for `--agent-playtest` only (owner, 2026-12-22: obsolete for players). The
/// walks and tests still compare the Rock City preview with live Home. It goes away with the
/// preview.
fn add_rock_city_key(app: &mut App) {
    app.add_systems(
        PreUpdate,
        (
            show_the_other_view_on_f3
                .run_if(city_ready)
                .run_if(pause_closed)
                .run_if(settings_closed())
                .run_if(not(any_with_component::<Dialog>)),
            keep_the_alerts_key_from_the_preview.run_if(previewing),
        )
            .chain()
            .after(SettingsSystems::Actions)
            .after(on_foot::WalkTakesItsKeys)
            .run_if(in_state(AppState::Home)),
    );
}

/// Shares the loaded Home text, states the order of the Game tab's rows and registers the news
/// digest's two rows on startup, so they are in place before any Settings screen opens (M22 Task
/// 7). Every Home with a Settings row adds this.
pub(crate) fn add_news_settings(app: &mut App, text: HomeText) {
    game_tab::set_the_order(app);
    app.insert_resource(text).add_systems(
        Startup,
        (
            news::register_news_source_row.in_set(game_tab::GameTabRow::NewsSources),
            news::register_news_switch_row.in_set(game_tab::GameTabRow::NewsSwitch),
        ),
    );
}

fn spawn_home(
    mut commands: Commands,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    left_at: Option<Res<travel::HomeView>>,
) {
    let sun = DirectionalLight::default();
    // Back from the Cradle the camera stands where the player left it.
    let view = left_at.map_or_else(|| layout::table_orbit(&look.table), |left_at| left_at.0);
    commands.remove_resource::<travel::HomeView>();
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
        OrbitCamera(view),
        camera::controls(false),
        preview_light::PreviewLight::new(sun.illuminance, camera::SKY),
        camera::HomeEye::default(),
        people_shadow::seen_by_the_eye(),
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
    let [geometry, labels] = scene::spawn_table(
        &mut commands,
        &look.table,
        &look.text,
        &marks,
        &theme,
        &mut meshes,
        &mut materials,
    );
    commands.entity(geometry).insert(HomeScene);
    commands.entity(labels).insert((HomeScene, RockCityView));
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

    fn rock_city(words: &'static str) -> Self {
        let margin = Val::Px(PANEL_MARGIN_PX);
        Self::at_home(words, |node| (node.left, node.top) = (margin, margin))
    }

    /// Live Home play keeps the top left corner for the HUD's purse.
    fn live_home() -> Self {
        let margin = Val::Px(PANEL_MARGIN_PX);
        Self::at_home(LIVE_TO_BATTLE, |node| {
            (node.right, node.bottom) = (margin, margin);
        })
    }

    fn battle() -> Self {
        Self::in_the_battle(TO_ROCK_CITY)
    }

    fn weighing() -> Self {
        Self::in_the_battle(IN_A_WEIGHING)
    }

    fn in_the_battle(words: &'static str) -> Self {
        Self {
            words,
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

/// The key hint on screen at Home. F3 hangs the other view's in its place.
#[derive(Component)]
struct HomeHint;

#[derive(Component)]
struct LiveHint;

fn spawn_hint(
    mut commands: Commands,
    state: Res<State<AppState>>,
    mode: Res<HomeMode>,
    theme: Res<UiTheme>,
    weighing: Option<Res<travel::Weighing>>,
) {
    let state = *state.get();
    let hint = match (state, *mode) {
        (AppState::Home, HomeMode::RockCity) => KeyHint::rock_city(TO_BATTLE),
        (AppState::Home, HomeMode::Preview) => KeyHint::rock_city(PREVIEW_TO_HOME),
        (AppState::Home, HomeMode::Live) => KeyHint::live_home(),
        _ if weighing.is_some() => KeyHint::weighing(),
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
    if hint.words == LIVE_TO_BATTLE {
        chip.insert(LiveHint);
    }
    if state == AppState::Home {
        chip.insert((HomeScene, HomeHint, RockCityView));
    } else {
        chip.insert(DespawnOnExit(state));
    }
}

pub(crate) fn log_home_ready() {
    info!("Home ready");
}

/// The walks read from this line which view opened, and that the Month did not move under F3.
fn log_the_view(mode: Res<HomeMode>, game: Res<HomeGame>) {
    info!(
        "Home view: {} at tick {} hash {:016x}",
        mode.view_name(),
        game.sim.tick(),
        game.sim.state_hash()
    );
}

/// Only the view changes: the Month, its speed and its open windows wait as they are.
fn show_the_other_view_on_f3(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    actions: Res<Actions<Action>>,
    focus: Option<ResMut<InputFocus>>,
    hints: Query<Entity, With<HomeHint>>,
    mut mode: ResMut<HomeMode>,
) {
    if !keys.just_pressed(KeyCode::F3)
        || keys.just_pressed(KeyCode::F9)
        || actions.just_pressed(Action::Pause)
    {
        return;
    }
    *mode = mode.on_f3();
    // A focused button would still press itself on Enter while the preview hides it.
    if let Some(mut focus) = focus {
        focus.clear();
    }
    for hint in &hints {
        commands.entity(hint).despawn();
    }
    commands.run_system_cached(spawn_hint);
    commands.run_system_cached(preview_light::show_the_original_look);
    commands.run_system_cached(preview::swap_the_panels);
    commands.run_system_cached(log_the_view);
}

/// The alerts bar reads its key outside `HomeSystems::Input`.
fn keep_the_alerts_key_from_the_preview(mut actions: ResMut<Actions<Action>>) {
    actions.consume(Action::HomeAlerts);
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
    let mut flags = crate::args::parse(&["--new".to_owned()]).unwrap();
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

#[cfg(test)]
pub(crate) fn wait_for_failure<A: Asset>(app: &mut App, id: AssetId<A>) {
    use bevy::time::TimeUpdateStrategy;
    use std::time::{Duration, Instant};

    let server = app.world().resource::<AssetServer>().clone();
    let previous = std::mem::replace(
        &mut *app.world_mut().resource_mut::<TimeUpdateStrategy>(),
        TimeUpdateStrategy::ManualDuration(Duration::ZERO),
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        app.update();
        if server.load_state(id).is_failed() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {id:?} to fail"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    app.insert_resource(previous);
}

/// A live `--home --new` launch with its save in the test's scratch folder, entered once.
#[cfg(test)]
pub(crate) fn live_home_app(scratch: &Scratch, prepare: impl FnOnce(&mut App)) -> App {
    live_home_app_with(scratch, &[], prepare)
}

/// `live_home_app` started as a walk starts the game, the only start where F3 works.
#[cfg(test)]
pub(crate) fn live_home_playtest_app(scratch: &Scratch, prepare: impl FnOnce(&mut App)) -> App {
    live_home_app_with(scratch, &["--agent-playtest"], prepare)
}

#[cfg(test)]
fn live_home_app_with(scratch: &Scratch, extra: &[&str], prepare: impl FnOnce(&mut App)) -> App {
    let save = scratch.0.join("home-save.ron");
    let mut flags = vec!["--home", "--new", "--home-save", save.to_str().unwrap()];
    flags.extend_from_slice(extra);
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
