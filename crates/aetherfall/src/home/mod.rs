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
    pub(super) mod city;
    pub(super) mod gardens;
    pub(super) mod glow;
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the validated catalogue, atlases and label offsets await presentation"
        )
    )]
    mod layout;
    pub(super) mod look;
    pub(super) mod motion;
    #[cfg(test)]
    #[expect(
        dead_code,
        reason = "pilot preparation and live LOD updates await the retained baseline"
    )]
    mod pilot;
    pub(super) mod registration;
    pub(super) mod sky;
    pub(super) mod surface;
    pub(super) mod water;
}
#[cfg(test)]
pub(crate) use art::sky::hold_sky_painting;
mod audio;
pub mod cards;
pub mod covenant_scene;
mod crowd;
mod districts;
pub mod ground;
pub mod layout;
mod light;
mod picture;
#[cfg(test)]
pub(crate) use art::city::NewCity;
pub(crate) use art::city::{CityWait, ready as city_ready};
pub(crate) use picture::{picture_pending, picture_prepared};
mod preview;
mod preview_light;
pub mod save_slot;
mod saved_games;
pub(crate) use saved_games::{SaveOffer, SlotList, open_slot_window, saves_on_offer};
mod scene;
pub(crate) mod script;
mod sounds;
pub mod text;
mod views;

pub(crate) use self::art::glow::TableLight;
use art::city::LiveLabel;

mod browser;
pub mod driver;
mod escape;
mod event_cards;
mod hud;
#[cfg(test)]
pub(crate) use hud::StartCardPlaceholder;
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
const TO_BATTLE: &str = "F2 Districts · F4 Light · F6 Sky · L Names\nF7 Home · F8 Science Bench · F9 Battle\nRight drag to orbit · Wheel to zoom\nF1 Hide UI";
// The Home clock owns the light in live Home play, so F4 is Rock City's alone.
const LIVE_TO_BATTLE: &str =
    "F1 Hide UI · F2 Districts · F3 Rock City · F6 Sky · F7 Home · F8 Science Bench · F9 Battle";
// F3's hint is four lines too, none wider than 264 px: its box then ends at x 305, 31 px short of
// the Plot names. Two long lines of 108 characters hid them, three of 55 left 11 px. `L Names` starts
// line 1, and F3 says "live Home" because F7 is the Home overview.
const PREVIEW_TO_HOME: &str = "L Names · F3 Back to live Home · F6 Sky\nF2 Districts · F4 Light · F7 Home · F9 Battle\nF8 Science Bench · Right drag to orbit\nWheel to zoom · F1 Hide UI";
const TO_ROCK_CITY: &str = "F9 for Rock City";
const SHORT_VIEW_PX: f32 = 400.;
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

/// Only the common walker parent carries this marker. Keep it hidden even
/// during loading and recovery, independent of the city and label systems.
#[derive(Component)]
struct OldCity;

fn conceal_walkers(mut roots: Query<&mut Visibility, With<OldCity>>) {
    for mut visibility in &mut roots {
        visibility.set_if_neq(Visibility::Hidden);
    }
}

/// Registers the Table scene, the sealed case, the hall labels, Trial kite state, the
/// Tender card, the event cards and the Echo line, the tree wall, the leads card, the Library, the
/// walkers, the F1 key that hides the windows, the F2 key that hides the district blocks and the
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
    watch::add_watch(app);
    walkers::add_walkers(app);
    app.add_systems(
        PostUpdate,
        conceal_walkers.before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
    );
    script::add_home_script(app, flags);
    if mode == HomeMode::Live {
        light::add_light(app);
        hud::add_hud(app);
        audio::add_home_audio(app, flags);
        input::add_begin_key(app);
        if driver::writes_the_save(flags) {
            driver::add_save_writer(app);
            driver::register_slots(app, flags);
        }
    }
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

pub(crate) fn add_preview(app: &mut App, flags: &Flags) {
    let text = app.world().resource::<HomeLook>().text.clone();
    add_news_settings(app, text);
    news_panel::add_news(app, flags);
    app.add_systems(OnEnter(AppState::Home), spawn_hint)
        .add_systems(OnEnter(AppState::Match), spawn_hint)
        .add_systems(
            PreUpdate,
            toggle_preview
                .run_if(not(art::city::stopped))
                .after(SettingsSystems::Actions)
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
        HomeMode::Live | HomeMode::Preview => add_rock_city_key(app),
    }
    art::glow::add_glow(app);
    art::surface::add(app);
    art::city::add(app);
    art::city::add_names(app);
    art::gardens::add(app);
    art::look::add(app);
    sightline::add(app);
}

/// F3, temporary: the owner asked on 2026-12-17 for a key that shows the Rock City preview in a
/// playtest, since a plain launch opens live Home. It goes away with the preview.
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
            .run_if(in_state(AppState::Home)),
    );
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
) {
    let state = *state.get();
    let hint = match (state, *mode) {
        (AppState::Home, HomeMode::RockCity) => KeyHint::rock_city(TO_BATTLE),
        (AppState::Home, HomeMode::Preview) => KeyHint::rock_city(PREVIEW_TO_HOME),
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

/// What the Home camera's line of sight meets from close up: the city's solid geometry as it is
/// drawn. Bevy's mesh ray casting cannot see the city, whose meshes the streaming hands to the
/// graphics card and drops from the main world, so a copy is taken while each is still there.
/// `gt_collision` holds pillars and solids on the ground plane and `gt_camera` a floor; neither
/// tries a line against drawn walls.
pub(crate) mod sightline {
    use std::sync::Arc;

    use bevy::{
        asset::AssetPath, ecs::system::SystemParam, gltf::GltfMaterialName, math::Affine3A,
        platform::collections::HashMap, prelude::*,
    };

    /// The side of a cell over the ground, by which a mesh's triangles are found.
    const CELL_M: f32 = 2.0;
    /// How far the eye stays from a face it would otherwise look through.
    const MARGIN_M: f32 = 0.5;
    /// The eye comes no nearer than this to where its line of sight starts, unless a face stands
    /// closer still.
    const NEAREST_M: f32 = 1.0;
    /// A face crossed more on the slant than this holds the eye no further back.
    const LEAST_SQUARENESS: f32 = 0.1;
    /// Words in the names of materials a view passes through, whatever their family.
    const SEE_THROUGH: [&str; 4] = ["glass", "water", "spray", "steam"];
    /// Plants by the last part of a material's name, as the release names them.
    const PLANTS: &[&str] = &[
        "Bark",
        "Bloom",
        "Bog moss",
        "Citron",
        "Crown",
        "Cushion",
        "Cypress",
        "Dogrose",
        "Elder",
        "Evergreen",
        "Foliage",
        "Garden",
        "Grove",
        "Heather",
        "Lilac",
        "Moss",
        "Myrtle",
        "Olive",
        "Pincushion",
        "Root",
        "Sage",
        "Sedge",
        "Shrub",
        "Sorrel",
        "Spleenwort",
        "Vetch",
        "Vine",
        "Wisteria",
        "Wormwood",
    ];

    /// What of a drawn entity stops a view: its mesh's triangles, in the mesh's own space.
    #[derive(Component, Clone)]
    pub(crate) struct Solid(Arc<Triangles>);

    impl Solid {
        /// None for a mesh whose triangles cannot be read.
        pub(crate) fn of(mesh: &Mesh) -> Option<Self> {
            let corners = mesh
                .triangles()
                .ok()?
                .map(|triangle| triangle.vertices)
                .collect();
            Some(Self(Arc::new(Triangles::new(corners))))
        }
    }

    /// One mesh's triangles, found by the ground cells they cover.
    struct Triangles {
        corners: Vec<[Vec3; 3]>,
        by_cell: HashMap<IVec2, Vec<u32>>,
        low: Vec3,
        high: Vec3,
    }

    /// A face a segment crosses: how far along it, from 0 to 1, and how squarely, from 0 to 1.
    #[derive(Clone, Copy)]
    struct Crossing {
        share: f32,
        squareness: f32,
    }

    impl Triangles {
        fn new(corners: Vec<[Vec3; 3]>) -> Self {
            let mut by_cell: HashMap<IVec2, Vec<u32>> = HashMap::default();
            let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
            for (index, &[a, b, c]) in (0..).zip(&corners) {
                let (min, max) = (a.min(b).min(c), a.max(b).max(c));
                (low, high) = (low.min(min), high.max(max));
                let (first, last) = (cell_of(min), cell_of(max));
                for x in first.x..=last.x {
                    for z in first.y..=last.y {
                        by_cell.entry(IVec2::new(x, z)).or_default().push(index);
                    }
                }
            }
            Self {
                corners,
                by_cell,
                low,
                high,
            }
        }

        fn first_crossing(&self, from: Vec3, to: Vec3) -> Option<Crossing> {
            if from.min(to).cmpgt(self.high).any() || from.max(to).cmplt(self.low).any() {
                return None;
            }
            cells_crossed(from, to)
                .iter()
                .filter_map(|cell| self.by_cell.get(cell))
                .flatten()
                .filter_map(|&index| crossing(from, to - from, self.corners[index as usize]))
                .min_by(|a, b| a.share.total_cmp(&b.share))
        }
    }

    fn cell_of(at: Vec3) -> IVec2 {
        (Vec2::new(at.x, at.z) / CELL_M).floor().as_ivec2()
    }

    /// The ground cells the segment from `from` to `to` passes over.
    fn cells_crossed(from: Vec3, to: Vec3) -> Vec<IVec2> {
        let start = Vec2::new(from.x, from.z) / CELL_M;
        let end = Vec2::new(to.x, to.z) / CELL_M;
        let mut cuts = vec![0.0, 1.0];
        for axis in [0, 1] {
            let mut line = start[axis].min(end[axis]).floor() + 1.0;
            while line < start[axis].max(end[axis]) {
                cuts.push((line - start[axis]) / (end[axis] - start[axis]));
                line += 1.0;
            }
        }
        cuts.sort_by(f32::total_cmp);
        cuts.windows(2)
            .map(|cut| start.lerp(end, (cut[0] + cut[1]) / 2.0).floor().as_ivec2())
            .collect()
    }

    /// Where the segment from `from` over `along` crosses the triangle, from either side: the city
    /// draws both.
    fn crossing(from: Vec3, along: Vec3, [a, b, c]: [Vec3; 3]) -> Option<Crossing> {
        let (ab, ac) = (b - a, c - a);
        let p = along.cross(ac);
        let determinant = ab.dot(p);
        if determinant.abs() <= f32::EPSILON {
            return None;
        }
        let offset = from - a;
        let u = offset.dot(p) / determinant;
        let q = offset.cross(ab);
        let v = along.dot(q) / determinant;
        let share = ac.dot(q) / determinant;
        let inside = u >= 0.0 && v >= 0.0 && u + v <= 1.0;
        (inside && (0.0..=1.0).contains(&share)).then(|| Crossing {
            share,
            squareness: ab.cross(ac).normalize().dot(along.normalize()).abs(),
        })
    }

    /// How much of the way from `from` to `eye` the eye may stand at: in front of the first face
    /// crossed, or passing just behind the eye, and `MARGIN_M` from it. 1 is the whole way.
    fn clear_share<'a>(
        standing: impl Iterator<Item = (&'a Solid, Affine3A)>,
        from: Vec3,
        eye: Vec3,
    ) -> f32 {
        let reach_m = from.distance(eye);
        if reach_m <= NEAREST_M {
            return 1.0;
        }
        let beyond = from.lerp(eye, (reach_m + MARGIN_M) / reach_m);
        let first = standing
            .filter_map(|(solid, placed)| {
                let local = placed.inverse();
                solid
                    .0
                    .first_crossing(local.transform_point3(from), local.transform_point3(beyond))
            })
            .min_by(|a, b| a.share.total_cmp(&b.share));
        first.map_or(1.0, |face| {
            let back_off_m = MARGIN_M / face.squareness.max(LEAST_SQUARENESS);
            let face_m = face.share * (reach_m + MARGIN_M);
            let nearest_m = NEAREST_M.min(face_m / 2.0);
            (face_m - back_off_m).clamp(nearest_m, reach_m) / reach_m
        })
    }

    /// The solid city as it stands now.
    #[derive(SystemParam)]
    pub(crate) struct SolidCity<'w, 's> {
        standing: Query<'w, 's, (&'static Solid, &'static GlobalTransform)>,
    }

    impl SolidCity<'_, '_> {
        pub(crate) fn clear_share(&self, from: Vec3, eye: Vec3) -> f32 {
            let standing = self.standing.iter();
            clear_share(
                standing.map(|(solid, placed)| (solid, placed.affine())),
                from,
                eye,
            )
        }
    }

    /// Whether a view passes through this material: glass, water, steam and plants. `Lime` is a
    /// tree among the gardens and plaster on the houses.
    fn is_passed_through(material: &str) -> bool {
        let lower = material.to_lowercase();
        let family = material.split(" | ").next().unwrap_or(material);
        let last = material.rsplit(" | ").next().unwrap_or(material);
        let kind = last.split('.').next().unwrap_or(last);
        let kind = kind.trim_end_matches(|c: char| c.is_ascii_digit());
        SEE_THROUGH.iter().any(|word| lower.contains(word))
            || family == "Canopy"
            || (family == "Gardens" && kind == "Lime")
            || PLANTS.iter().any(|plant| kind.eq_ignore_ascii_case(plant))
    }

    /// Whether a mesh of this file may stop a view: the city's full-detail modules, less those the
    /// release leaves out of collision and the groves of trees.
    fn is_solid_module(path: &AssetPath) -> bool {
        let module = path
            .path()
            .to_str()
            .and_then(|file| file.strip_prefix("modules/detail/"));
        path.source().as_str() == Some("city")
            && module.is_some_and(|name| {
                !(name.starts_with("understory")
                    || name.starts_with("planting")
                    || name.starts_with("grove-")
                    || name.contains("plume"))
            })
    }

    /// The copies of the city's meshes, ready for the entities that will draw them.
    #[derive(Resource, Default)]
    struct MeshCopies(HashMap<AssetId<Mesh>, Solid>);

    /// Copies each city mesh that may stop a view as soon as it is loaded: it leaves the main world
    /// at the end of the frame in which the streaming releases it.
    fn copy_city_meshes(
        mut events: MessageReader<AssetEvent<Mesh>>,
        meshes: Res<Assets<Mesh>>,
        server: Res<AssetServer>,
        mut copies: ResMut<MeshCopies>,
    ) {
        for event in events.read() {
            let &AssetEvent::Added { id } = event else {
                continue;
            };
            let Some(path) = server.get_path(id).filter(is_solid_module) else {
                continue;
            };
            match meshes.get(id).and_then(Solid::of) {
                Some(copy) => {
                    copies.0.insert(id, copy);
                }
                None => warn!("Home camera: the eye may pass through {path}, which it cannot read"),
            }
        }
    }

    fn stand_the_walls(
        mut commands: Commands,
        copies: Res<MeshCopies>,
        drawn: Query<(Entity, &Mesh3d, &GltfMaterialName), Added<Mesh3d>>,
    ) {
        for (entity, mesh, material) in &drawn {
            if let Some(copy) = copies.0.get(&mesh.0.id())
                && !is_passed_through(&material.0)
            {
                commands.entity(entity).insert(copy.clone());
            }
        }
    }

    pub(super) fn add(app: &mut App) {
        app.init_resource::<MeshCopies>()
            .add_systems(PostUpdate, stand_the_walls)
            .add_systems(
                Last,
                copy_city_meshes.run_if(
                    resource_exists::<Messages<AssetEvent<Mesh>>>
                        .and_then(resource_exists::<AssetServer>),
                ),
            );
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// The share of a 20 m line along x, 1 m up, that is clear of a wall of `thickness_m`,
        /// 20 m high and 10 m long, standing as `placed`.
        fn clear_of(thickness_m: f32, placed: Affine3A) -> f32 {
            let wall = Solid::of(&Mesh::from(Cuboid::new(thickness_m, 20.0, 10.0))).unwrap();
            let from = Vec3::new(0.0, 1.0, 0.0);
            let eye = Vec3::new(20.0, 1.0, 0.0);
            clear_share([(&wall, placed)].into_iter(), from, eye)
        }

        /// `clear_of` a wall across the line, its middle at `x_m`.
        fn clear_of_a_wall(x_m: f32, thickness_m: f32) -> f32 {
            let placed = Affine3A::from_translation(Vec3::new(x_m, 5.0, 0.0));
            clear_of(thickness_m, placed)
        }

        fn assert_share(share: f32, expected: f32) {
            assert!((share - expected).abs() < 1e-4, "{share}, not {expected}");
        }

        #[test]
        fn the_eye_stands_half_a_metre_in_front_of_a_wall_across_the_line() {
            assert_share(clear_of_a_wall(10.0, 0.2), 9.4 / 20.0);
        }

        #[test]
        fn a_line_is_stopped_from_inside_a_box_as_from_outside() {
            assert_share(clear_of_a_wall(0.0, 10.0), 4.5 / 20.0);
        }

        #[test]
        fn a_wall_just_behind_the_eye_keeps_it_half_a_metre_away() {
            assert_share(clear_of_a_wall(20.3, 0.2), 19.7 / 20.0);
        }

        #[test]
        fn a_wall_crossed_on_the_slant_holds_the_eye_no_nearer_than_a_metre() {
            let turn = Quat::from_rotation_y(87.0_f32.to_radians());
            let placed = Affine3A::from_rotation_translation(turn, Vec3::new(5.0, 5.0, 0.0));
            assert_share(clear_of(0.2, placed), 1.0 / 20.0);
        }

        #[test]
        fn a_wall_closer_than_that_still_keeps_the_eye_on_this_side_of_it() {
            assert_share(clear_of_a_wall(0.7, 0.2), 0.3 / 20.0);
        }

        #[test]
        fn a_wall_out_of_reach_leaves_the_whole_line_clear() {
            assert_share(clear_of_a_wall(30.0, 0.2), 1.0);
        }

        #[test]
        fn a_slanting_line_is_looked_up_in_every_cell_it_passes_over() {
            let cells = cells_crossed(Vec3::new(0.5, 0.0, 0.5), Vec3::new(6.5, 0.0, 4.5));
            let expected = [[0, 0], [1, 0], [1, 1], [2, 1], [2, 2], [3, 2]].map(IVec2::from);
            assert_eq!(cells, expected);
        }

        #[test]
        fn glass_water_and_plants_are_passed_through_and_masonry_is_not() {
            for material in [
                "Houses | Amber glass.001",
                "Laboratory · lightly smoked glass",
                "Gardens | Lime.004",
                "Grove | Olive",
                "Canopy | Ocher",
                "Canal | Grove3",
                "Garden",
            ] {
                assert!(is_passed_through(material), "{material}");
            }
            for material in [
                "Houses | Lime",
                "Houses | Lime.015",
                "Houses | Sunlit limestone",
                "Gardens | Travertine.008",
                "Gardens | Brass",
                "Warm paving",
                "Basalt",
            ] {
                assert!(!is_passed_through(material), "{material}");
            }
        }

        #[test]
        fn only_the_full_detail_modules_of_the_city_may_stop_a_view() {
            let solid = |path: &'static str| is_solid_module(&AssetPath::parse(path));
            assert!(solid("city://modules/detail/island.glb#Mesh0/Primitive0"));
            for path in [
                "city://modules/distance/island.glb",
                "city://modules/detail/understory.glb",
                "city://modules/detail/grove-3-0.glb",
                "city://modules/detail/rc-73-upper-workshop-plume.glb",
                "city://water/canal.glb",
                "gardens://modules/detail/island.glb",
            ] {
                assert!(!solid(path), "{path}");
            }
        }

        #[test]
        fn a_drawn_wall_stands_in_the_way_and_a_drawn_tree_does_not() {
            let mut meshes = Assets::<Mesh>::default();
            let mesh = Mesh::from(Cuboid::default());
            let copy = Solid::of(&mesh).unwrap();
            let handle = meshes.add(mesh);
            let mut app = App::new();
            app.insert_resource(MeshCopies([(handle.id(), copy)].into_iter().collect()))
                .add_systems(Update, stand_the_walls);
            let mut draw = |material: &str| {
                app.world_mut()
                    .spawn((
                        Mesh3d(handle.clone()),
                        GltfMaterialName(material.to_owned()),
                    ))
                    .id()
            };
            let [wall, tree] = ["Basalt", "Grove | Olive"].map(&mut draw);
            app.update();
            assert!(app.world().get::<Solid>(wall).is_some());
            assert!(app.world().get::<Solid>(tree).is_none());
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
