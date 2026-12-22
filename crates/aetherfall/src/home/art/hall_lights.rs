//! The windows of the two engine halls as the day ends: their panes glow brighter than the model
//! gives them, and a warm light lies on the paving before each south window.
//!
//! - **Which panes.** A mesh whose model named its material as one of [`PANE_MATERIALS`].
//! - **Which halls.** A node of the table with such a pane drawn below it. The node's name alone
//!   proves nothing: a release can have the node and no panes, and then it gets no light.
//! - **Where.** `data/home/hall_lights.ron`, in the hall's own axes. The lights are children of the
//!   hall's node, so they follow it, are hidden with it and leave with the city. They carry no
//!   `Name`: `turning.rs` warns of names in a turning module that its table lacks.
//! - **When.** By the Home clock alone, so a paused Home stays as it is. A view with the golden look
//!   has a light of its own: there the panes keep the model's glow and the windows light nothing.
//! - **What it says.** One line for each shown city with panes, and a warning that names the halls
//!   of the table left dark. A city without a pane says nothing.
//! - **`gt_*`.** None fits: the template sets no model's glow and no place's light by the hour.
//!   `gt_vfx`'s point lights are the flashes of a blast.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use af_home::time::tick_of_day;
use bevy::{
    asset::AssetEventSystems, ecs::system::SystemParam, gltf::GltfMaterialName, prelude::*,
    transform::TransformSystems,
};
use serde::Deserialize;

use super::{
    city,
    look::{HomeLookSetting, view_carries_the_look},
};
use crate::{
    AppState,
    home::{
        HomeMode,
        driver::HomeGame,
        light::{daylight_fraction, daylight_pm},
    },
};

const HALL_LIGHTS_RON: &str = include_str!("../../../../../data/home/hall_lights.ron");

/// The names the halls' models give their lit panes. Their plain glass (`Works | Glass`) and their
/// cool lamps (`Works | L0` to `Works | L4`) are no panes.
const PANE_MATERIALS: [&str; 7] = [
    "Works | Room0",
    "Works | Room1",
    "Works | Room2",
    "Works | Room3",
    "Works | W2",
    "Works | W3",
    "Works | W6",
];

/// How many times the model's own glow a pane shows at full night.
const NIGHT_PANE_GAIN: f32 = 3.2;
/// The warm colour of the light that falls from a window.
const WINDOW_LIGHT_COLOUR: Color = Color::srgb(1.0, 0.72, 0.45);
/// The light of one window at full night, in lumens. It falls to nothing by day.
const NIGHT_WINDOW_LUMENS: f32 = 6_000_000.0;
/// How far a window's light reaches, in metres.
const WINDOW_LIGHT_RANGE_M: f32 = 34.0;
/// The size of a window's light, in metres, which widens the highlights it leaves.
const WINDOW_LIGHT_RADIUS_M: f32 = 1.5;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HallLightsFile {
    halls: Vec<String>,
    windows: Vec<(f32, f32, f32)>,
}

/// Why the table of the halls' lights cannot be used.
#[derive(Debug)]
enum HallLightsError {
    Syntax(ron::error::SpannedError),
    NoHalls,
    UnnamedHall,
    DoubledHall(String),
    NoWindows,
    NotFinite(Vec3),
    DoubledWindow(Vec3),
}

impl fmt::Display for HallLightsError {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("hall_lights.ron: ")?;
        match self {
            Self::Syntax(error) => write!(formatter, "{error}"),
            Self::NoHalls => formatter.write_str("no hall is named"),
            Self::UnnamedHall => formatter.write_str("a hall has an empty name"),
            Self::DoubledHall(hall) => write!(formatter, "{hall:?} is named twice"),
            Self::NoWindows => formatter.write_str("no window has a place"),
            Self::NotFinite(place) => write!(formatter, "the place {place} is not finite"),
            Self::DoubledWindow(place) => write!(formatter, "two windows stand at {place}"),
        }
    }
}

impl std::error::Error for HallLightsError {}

/// The table: the halls' nodes, and where the lights stand below each.
#[derive(Resource, Debug)]
struct HallLights {
    halls: Vec<String>,
    windows: Vec<Vec3>,
}

impl HallLights {
    fn parse(text: &str) -> Result<Self, HallLightsError> {
        let file: HallLightsFile = ron::from_str(text).map_err(HallLightsError::Syntax)?;
        Ok(Self {
            halls: checked_halls(file.halls)?,
            windows: checked_windows(file.windows)?,
        })
    }

    fn is_hall(&self, node: &str) -> bool {
        self.halls.iter().any(|hall| hall == node)
    }
}

fn checked_halls(halls: Vec<String>) -> Result<Vec<String>, HallLightsError> {
    if halls.is_empty() {
        return Err(HallLightsError::NoHalls);
    }
    for (index, hall) in halls.iter().enumerate() {
        if hall.is_empty() {
            return Err(HallLightsError::UnnamedHall);
        }
        if halls[..index].contains(hall) {
            return Err(HallLightsError::DoubledHall(hall.clone()));
        }
    }
    Ok(halls)
}

fn checked_windows(rows: Vec<(f32, f32, f32)>) -> Result<Vec<Vec3>, HallLightsError> {
    if rows.is_empty() {
        return Err(HallLightsError::NoWindows);
    }
    let windows: Vec<Vec3> = rows.into_iter().map(Vec3::from).collect();
    for (index, place) in windows.iter().enumerate() {
        if !place.is_finite() {
            return Err(HallLightsError::NotFinite(*place));
        }
        if windows[..index].contains(place) {
            return Err(HallLightsError::DoubledWindow(*place));
        }
    }
    Ok(windows)
}

/// A mesh that draws a pane.
#[derive(Component)]
struct Pane;

/// The light of one window.
#[derive(Component)]
struct WindowLight;

/// Each pane material's glow as the model gave it, taken before the hour first changes it. It is
/// kept as long as the material, so a hall that comes back is never measured from a night's glow.
#[derive(Resource, Default)]
struct ModelGlow(BTreeMap<AssetId<StandardMaterial>, LinearRgba>);

pub(in crate::home) fn add(app: &mut App) {
    let table = HallLights::parse(HALL_LIGHTS_RON)
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
    app.insert_resource(table)
        .init_resource::<ModelGlow>()
        .add_systems(
            PostUpdate,
            (
                note_panes,
                match_lights_to_panes,
                // The moment `metal.rs` and `turning.rs` report: Home with its city shown.
                report_windows.run_if(city::ready),
                remember_the_models_glow,
                glow_the_panes,
                light_the_windows,
            )
                .chain()
                // New lights are placed, and changed materials published, in this frame.
                .before(TransformSystems::Propagate)
                .before(AssetEventSystems)
                .run_if(in_state(AppState::Home))
                .run_if(resource_exists::<HomeGame>),
        );
}

fn is_pane(material_name: &str) -> bool {
    PANE_MATERIALS.contains(&material_name)
}

fn note_panes(
    mut commands: Commands,
    arrived: Query<(Entity, &GltfMaterialName), Added<GltfMaterialName>>,
) {
    for (mesh, name) in &arrived {
        if is_pane(&name.0) {
            commands.entity(mesh).insert(Pane);
        }
    }
}

/// The halls' nodes that have a pane drawn below them.
#[derive(SystemParam)]
struct GlazedHalls<'w, 's> {
    table: Res<'w, HallLights>,
    panes: Query<'w, 's, Entity, (With<Pane>, With<Mesh3d>)>,
    parents: Query<'w, 's, &'static ChildOf>,
    nodes: Query<'w, 's, &'static Name>,
}

impl GlazedHalls<'_, '_> {
    fn find(&self) -> BTreeSet<Entity> {
        let is_hall = |node: Entity| {
            self.nodes
                .get(node)
                .is_ok_and(|name| self.table.is_hall(name))
        };
        self.panes
            .iter()
            .filter_map(|pane| {
                self.parents
                    .iter_ancestors(pane)
                    .find(|&node| is_hall(node))
            })
            .collect()
    }

    fn report(&self) {
        let lit: BTreeSet<&str> = self
            .find()
            .into_iter()
            .filter_map(|hall| self.nodes.get(hall).ok())
            .map(Name::as_str)
            .collect();
        info!(
            "City hall windows: {} panes, {} halls lit",
            self.panes.iter().count(),
            lit.len()
        );
        let dark: Vec<&String> = self
            .table
            .halls
            .iter()
            .filter(|hall| !lit.contains(hall.as_str()))
            .collect();
        if !dark.is_empty() {
            warn!("City hall windows: no pane below {dark:?}");
        }
    }
}

/// Reports once while the city has panes, so a city that left is reported again when it is back.
fn report_windows(glazed: GlazedHalls, mut reported: Local<bool>) {
    let is_glazed = !glazed.panes.is_empty();
    if is_glazed && !*reported {
        glazed.report();
    }
    *reported = is_glazed;
}

/// Puts the lights up in each hall that has a pane, once, and takes them from one that has none.
fn match_lights_to_panes(
    mut commands: Commands,
    glazed: GlazedHalls,
    lights: Query<(Entity, &ChildOf), With<WindowLight>>,
) {
    let halls = glazed.find();
    let mut lit = BTreeSet::new();
    for (light, child_of) in &lights {
        if halls.contains(&child_of.parent()) {
            lit.insert(child_of.parent());
        } else {
            commands.entity(light).despawn();
        }
    }
    for &hall in halls.difference(&lit) {
        commands.entity(hall).with_children(|hall| {
            for &place in &glazed.table.windows {
                hall.spawn(window_light(place));
            }
        });
    }
}

/// A window's light, dark until the hour is known.
fn window_light(place: Vec3) -> impl Bundle {
    (
        WindowLight,
        PointLight {
            color: WINDOW_LIGHT_COLOUR,
            intensity: 0.0,
            range: WINDOW_LIGHT_RANGE_M,
            radius: WINDOW_LIGHT_RADIUS_M,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_translation(place),
    )
}

fn remember_the_models_glow(
    panes: Query<&MeshMaterial3d<StandardMaterial>, With<Pane>>,
    materials: Res<Assets<StandardMaterial>>,
    mut model_glow: ResMut<ModelGlow>,
) {
    model_glow
        .0
        .retain(|material, _| materials.contains(*material));
    for MeshMaterial3d(material) in &panes {
        if let Some(as_loaded) = materials.get(material) {
            model_glow
                .0
                .entry(material.id())
                .or_insert(as_loaded.emissive);
        }
    }
}

/// What the Home clock and the view say of the windows.
#[derive(SystemParam)]
struct Evening<'w> {
    mode: Res<'w, HomeMode>,
    golden: Res<'w, HomeLookSetting>,
    game: Res<'w, HomeGame>,
}

impl Evening<'_> {
    /// How far the windows are lit: 0 by day and under the golden look's own light, 1 at full
    /// night.
    fn lit_share(&self) -> f32 {
        if view_carries_the_look(*self.mode, *self.golden) {
            0.0
        } else {
            darkness(&self.game)
        }
    }
}

/// 0 by day and 1 at night, by the Home clock.
fn darkness(game: &HomeGame) -> f32 {
    1.0 - daylight_fraction(daylight_pm(tick_of_day(game.sim.tick())))
}

/// A material is written only when its glow changes, so a still hour prepares nothing again.
fn glow_the_panes(
    evening: Evening,
    model_glow: Res<ModelGlow>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let gain = 1.0 + (NIGHT_PANE_GAIN - 1.0) * evening.lit_share();
    for (&id, &own) in &model_glow.0 {
        let glow = own * gain;
        let is_stale = materials
            .get(id)
            .is_some_and(|material| material.emissive != glow);
        if is_stale && let Some(mut material) = materials.get_mut(id) {
            material.emissive = glow;
        }
    }
}

fn light_the_windows(evening: Evening, mut lights: Query<&mut PointLight, With<WindowLight>>) {
    let lumens = NIGHT_WINDOW_LUMENS * evening.lit_share();
    for mut light in &mut lights {
        if light.intensity != lumens {
            light.intensity = lumens;
        }
    }
}

#[cfg(test)]
mod tests {
    use af_home::time::{DUSK_TICK, HomeTick};
    use bevy::ecs::{change_detection::Tick, schedule::SingleThreadedExecutor};
    use gt_settings::SetGameValue;

    use super::{super::look::HOME_LOOK_SETTING, *};
    use crate::{
        home::{
            NewCity,
            light::DUSK_FADE_TICKS,
            live_home_app,
            tests::{add_headless_visibility, stand_the_clock_at, store_the_golden_light},
        },
        tests::{Scratch, logged_by},
    };

    const NOON: HomeTick = 100;
    const NIGHT: HomeTick = DUSK_TICK + DUSK_FADE_TICKS;
    const MODEL_GLOW: LinearRgba = LinearRgba::rgb(0.6248, 0.22365, 0.04686);
    const WINDOW_PLACES: [Vec3; 4] = [
        Vec3::new(-16.0, 19.5, 24.6),
        Vec3::new(-3.7, 19.5, 24.6),
        Vec3::new(8.6, 19.5, 24.6),
        Vec3::new(20.9, 19.5, 24.6),
    ];

    fn home_at(scratch: &Scratch, tick: HomeTick) -> App {
        prepared_home_at(scratch, tick, add_headless_visibility)
    }

    /// `home_at` with the engine's own material registration, which publishes each change.
    fn home_with_material_events_at(scratch: &Scratch, tick: HomeTick) -> App {
        prepared_home_at(scratch, tick, |app| {
            add_headless_visibility(app);
            app.init_asset::<StandardMaterial>();
        })
    }

    fn prepared_home_at(scratch: &Scratch, tick: HomeTick, prepare: impl FnOnce(&mut App)) -> App {
        let mut app = live_home_app(scratch, prepare);
        // `logged_by` listens on this thread only, and a thread waiting on the shared pool runs
        // other apps' systems: every app here logs from its own thread.
        app.edit_schedule(PostUpdate, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });
        stand_the_clock_at(&mut app, tick);
        app
    }

    fn glowing_material(app: &mut App) -> Handle<StandardMaterial> {
        app.world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial {
                emissive: MODEL_GLOW,
                ..default()
            })
    }

    fn node(app: &mut App, name: &str) -> Entity {
        app.world_mut()
            .spawn((
                Name::new(name.to_owned()),
                Transform::default(),
                Visibility::default(),
            ))
            .id()
    }

    /// A drawn piece of `node`, whose model named its material `name`.
    fn piece(
        app: &mut App,
        node: Entity,
        material: &Handle<StandardMaterial>,
        name: &str,
    ) -> Entity {
        app.world_mut()
            .spawn((
                Mesh3d::default(),
                MeshMaterial3d(material.clone()),
                GltfMaterialName(name.to_owned()),
                ChildOf(node),
            ))
            .id()
    }

    /// A hall's model as it streams in, with one pane, a frame ago.
    fn hall(app: &mut App, name: &str, material: &Handle<StandardMaterial>) -> Entity {
        let hall = node(app, name);
        piece(app, hall, material, "Works | Room1");
        app.update();
        hall
    }

    /// A hall's model with all its panes, not yet seen by a frame.
    fn fully_glazed_hall(app: &mut App, name: &str, material: &Handle<StandardMaterial>) -> Entity {
        let hall = node(app, name);
        for pane in PANE_MATERIALS {
            piece(app, hall, material, pane);
        }
        hall
    }

    /// The lines about the halls' windows that some frames log.
    fn window_lines(scratch: &Scratch, app: &mut App) -> Vec<String> {
        logged_by(scratch, || {
            for _ in 0..3 {
                app.update();
            }
        })
        .lines()
        .filter(|line| line.contains("City hall windows:"))
        .map(str::to_owned)
        .collect()
    }

    fn assert_line(line: &str, level: &str, end: &str) {
        assert!(line.contains(level) && line.ends_with(end), "{line}");
    }

    fn glow_of(app: &App, material: &Handle<StandardMaterial>) -> LinearRgba {
        app.world()
            .resource::<Assets<StandardMaterial>>()
            .get(material)
            .expect("the material")
            .emissive
    }

    fn lights(app: &mut App) -> Vec<Entity> {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<PointLight>>()
            .iter(world)
            .collect()
    }

    fn lumens(app: &mut App) -> Vec<f32> {
        let world = app.world_mut();
        world
            .query::<&PointLight>()
            .iter(world)
            .map(|light| light.intensity)
            .collect()
    }

    fn assert_night_glow(app: &App, material: &Handle<StandardMaterial>) {
        let glow = glow_of(app, material).to_vec3();
        let expected = MODEL_GLOW.to_vec3() * 3.2;
        assert!(glow.abs_diff_eq(expected, 1e-5), "{glow} for {expected}");
    }

    fn assert_as_the_model_gives_it(app: &mut App, material: &Handle<StandardMaterial>) {
        assert_eq!(glow_of(app, material), MODEL_GLOW);
        assert_eq!(lumens(app), [0.0; 4]);
    }

    fn assert_lit_for_the_night(app: &mut App, material: &Handle<StandardMaterial>) {
        assert_night_glow(app, material);
        assert_eq!(lumens(app), [6_000_000.0; 4]);
    }

    #[test]
    fn only_the_seven_named_materials_are_panes() {
        for name in [
            "Works | Room0",
            "Works | Room1",
            "Works | Room2",
            "Works | Room3",
            "Works | W2",
            "Works | W3",
            "Works | W6",
        ] {
            assert!(is_pane(name), "{name}");
        }
        for name in [
            "Works | Glass",
            "Works | L0",
            "Works | L2",
            "Works | L4",
            "Works | W1",
            "Works | Room4",
            "Works | Room0.001",
            "Houses | Amber glass",
        ] {
            assert!(!is_pane(name), "{name}");
        }
    }

    #[test]
    fn a_hall_node_without_panes_gets_no_light() {
        let scratch = Scratch::new("hall-lights-no-panes");
        let mut app = home_at(&scratch, NIGHT);
        let material = glowing_material(&mut app);
        let north = node(&mut app, "north-works");
        for name in ["Works | Glass", "Works | L2", "Works | W1"] {
            piece(&mut app, north, &material, name);
        }

        app.update();

        assert!(lights(&mut app).is_empty());
        assert_eq!(glow_of(&app, &material), MODEL_GLOW);
    }

    #[test]
    fn a_pane_below_no_hall_gets_no_light() {
        let scratch = Scratch::new("hall-lights-other-node");
        let mut app = home_at(&scratch, NIGHT);
        let material = glowing_material(&mut app);

        hall(&mut app, "weigh-house", &material);

        assert!(lights(&mut app).is_empty());
    }

    #[test]
    fn a_hall_with_panes_gets_four_lights_at_the_tables_places() {
        let scratch = Scratch::new("hall-lights-places");
        let mut app = home_at(&scratch, NIGHT);
        let material = glowing_material(&mut app);
        let north = hall(&mut app, "north-works", &material);
        piece(&mut app, north, &material, "Works | W6");
        app.update();
        app.update();

        let found = lights(&mut app);
        assert_eq!(found.len(), 4);
        let mut places = Vec::new();
        for light in found {
            let entity = app.world().entity(light);
            assert_eq!(entity.get::<ChildOf>().map(ChildOf::parent), Some(north));
            assert!(!entity.contains::<Name>());
            let point = entity.get::<PointLight>().expect("a point light");
            assert_eq!(point.color, Color::srgb(1.0, 0.72, 0.45));
            assert_eq!((point.range, point.radius), (34.0, 1.5));
            assert!(!point.shadow_maps_enabled);
            places.push(entity.get::<Transform>().expect("a place").translation);
        }
        places.sort_by(|one, other| one.x.total_cmp(&other.x));
        assert_eq!(places, WINDOW_PLACES);
    }

    #[test]
    fn both_halls_with_one_material_get_four_lights_each() {
        let scratch = Scratch::new("hall-lights-both");
        let mut app = home_at(&scratch, NIGHT);
        let material = glowing_material(&mut app);
        let north = fully_glazed_hall(&mut app, "north-works", &material);
        let south = fully_glazed_hall(&mut app, "south-works", &material);

        app.update();

        let found = lights(&mut app);
        assert_eq!(found.len(), 8);
        for hall in [north, south] {
            let below = found
                .iter()
                .filter(|&&light| {
                    app.world().get::<ChildOf>(light).map(ChildOf::parent) == Some(hall)
                })
                .count();
            assert_eq!(below, 4);
        }
        assert_night_glow(&app, &material);
        assert_eq!(lumens(&mut app), [6_000_000.0; 8]);
    }

    #[test]
    fn a_city_with_panes_is_reported_once_with_its_counts() {
        let scratch = Scratch::new("hall-lights-report");
        let mut app = home_at(&scratch, NOON);
        let material = glowing_material(&mut app);
        fully_glazed_hall(&mut app, "north-works", &material);
        fully_glazed_hall(&mut app, "south-works", &material);

        let lines = window_lines(&scratch, &mut app);

        assert_eq!(lines.len(), 1, "{lines:?}");
        assert_line(
            &lines[0],
            "INFO",
            "City hall windows: 14 panes, 2 halls lit",
        );
    }

    #[test]
    fn a_hall_left_dark_beside_drawn_panes_is_warned_of_once_by_name() {
        let scratch = Scratch::new("hall-lights-dark-hall");
        let mut app = home_at(&scratch, NOON);
        let material = glowing_material(&mut app);
        fully_glazed_hall(&mut app, "north-works", &material);
        let south = node(&mut app, "south-works");
        piece(&mut app, south, &material, "Works | Glass");

        let lines = window_lines(&scratch, &mut app);

        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_line(&lines[0], "INFO", "City hall windows: 7 panes, 1 halls lit");
        assert_line(
            &lines[1],
            "WARN",
            r#"City hall windows: no pane below ["south-works"]"#,
        );
    }

    #[test]
    fn a_city_without_a_pane_is_not_reported() {
        let scratch = Scratch::new("hall-lights-silent");
        let mut app = home_at(&scratch, NIGHT);
        let material = glowing_material(&mut app);
        for name in ["north-works", "south-works"] {
            let hall = node(&mut app, name);
            piece(&mut app, hall, &material, "Works | Glass");
        }

        let lines = window_lines(&scratch, &mut app);

        assert!(lines.is_empty(), "{lines:?}");
    }

    #[test]
    fn the_report_waits_for_the_city_to_be_shown() {
        let scratch = Scratch::new("hall-lights-report-waits");
        let mut app = home_at(&scratch, NOON);
        let material = glowing_material(&mut app);
        app.insert_resource(NewCity::awaiting());
        fully_glazed_hall(&mut app, "north-works", &material);
        fully_glazed_hall(&mut app, "south-works", &material);
        assert!(window_lines(&scratch, &mut app).is_empty());

        app.insert_resource(NewCity::showing());

        assert_eq!(window_lines(&scratch, &mut app).len(), 1);
    }

    #[test]
    fn a_city_that_leaves_and_comes_back_is_reported_again() {
        let scratch = Scratch::new("hall-lights-report-again");
        let mut app = home_at(&scratch, NOON);
        let material = glowing_material(&mut app);
        let halls = ["north-works", "south-works"];
        let first = halls.map(|name| fully_glazed_hall(&mut app, name, &material));
        assert_eq!(window_lines(&scratch, &mut app).len(), 1);

        for hall in first {
            app.world_mut().despawn(hall);
        }
        assert!(window_lines(&scratch, &mut app).is_empty());
        for name in halls {
            fully_glazed_hall(&mut app, name, &material);
        }

        assert_eq!(window_lines(&scratch, &mut app).len(), 1);
    }

    #[test]
    fn the_lights_are_hidden_with_their_hall() {
        let scratch = Scratch::new("hall-lights-hidden");
        let mut app = home_at(&scratch, NIGHT);
        let material = glowing_material(&mut app);
        let south = hall(&mut app, "south-works", &material);

        app.world_mut().entity_mut(south).insert(Visibility::Hidden);
        app.update();
        app.update();

        let found = lights(&mut app);
        assert_eq!(found.len(), 4);
        for light in found {
            let inherited = app.world().get::<InheritedVisibility>(light);
            assert_eq!(inherited, Some(&InheritedVisibility::HIDDEN));
        }
    }

    #[test]
    fn a_hall_whose_last_pane_goes_loses_its_lights() {
        let scratch = Scratch::new("hall-lights-pane-gone");
        let mut app = home_at(&scratch, NIGHT);
        let material = glowing_material(&mut app);
        let south = node(&mut app, "south-works");
        let pane = piece(&mut app, south, &material, "Works | W2");
        app.update();
        assert_eq!(lights(&mut app).len(), 4);

        app.world_mut().despawn(pane);
        app.update();

        assert!(lights(&mut app).is_empty());
    }

    #[test]
    fn a_hall_that_leaves_and_loads_again_has_four_lights_and_the_models_glow() {
        let scratch = Scratch::new("hall-lights-reload");
        let mut app = home_at(&scratch, NIGHT);
        let first = glowing_material(&mut app);
        let south = hall(&mut app, "south-works", &first);

        app.world_mut().despawn(south);
        app.world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .remove(&first);
        app.update();
        assert!(lights(&mut app).is_empty());
        assert!(app.world().resource::<ModelGlow>().0.is_empty());

        let second = glowing_material(&mut app);
        hall(&mut app, "south-works", &second);
        assert_eq!(lights(&mut app).len(), 4);
        assert_lit_for_the_night(&mut app, &second);
        stand_the_clock_at(&mut app, NOON);
        assert_as_the_model_gives_it(&mut app, &second);
    }

    #[test]
    fn a_material_that_outlives_its_hall_is_not_measured_from_its_night_glow() {
        let scratch = Scratch::new("hall-lights-kept-material");
        let mut app = home_at(&scratch, NIGHT);
        let material = glowing_material(&mut app);
        let south = hall(&mut app, "south-works", &material);

        app.world_mut().despawn(south);
        app.update();
        hall(&mut app, "south-works", &material);

        assert_lit_for_the_night(&mut app, &material);
        stand_the_clock_at(&mut app, NOON);
        assert_as_the_model_gives_it(&mut app, &material);
    }

    #[test]
    fn noon_keeps_the_models_glow_and_full_night_shows_the_named_values() {
        let scratch = Scratch::new("hall-lights-noon-and-night");
        let mut app = home_at(&scratch, NOON);
        let material = glowing_material(&mut app);
        hall(&mut app, "north-works", &material);
        assert_as_the_model_gives_it(&mut app, &material);

        stand_the_clock_at(&mut app, NIGHT);

        assert_lit_for_the_night(&mut app, &material);
    }

    #[test]
    fn the_windows_rise_through_the_dusk() {
        let scratch = Scratch::new("hall-lights-dusk");
        let mut app = home_at(&scratch, DUSK_TICK);
        let material = glowing_material(&mut app);
        hall(&mut app, "north-works", &material);
        let mut seen = Vec::new();

        for quarter in 0..=4 {
            stand_the_clock_at(&mut app, DUSK_TICK + quarter * DUSK_FADE_TICKS / 4);
            seen.push((lumens(&mut app)[0], glow_of(&app, &material).red));
        }

        assert_eq!(seen[0], (0.0, MODEL_GLOW.red));
        assert!(
            seen.windows(2)
                .all(|pair| pair[0].0 < pair[1].0 && pair[0].1 < pair[1].1),
            "{seen:?}"
        );
        assert_eq!(seen[4].0, 6_000_000.0);
    }

    #[test]
    fn after_several_nights_the_day_glow_is_exactly_the_models() {
        let scratch = Scratch::new("hall-lights-several-nights");
        let mut app = home_at(&scratch, NOON);
        let material = glowing_material(&mut app);
        hall(&mut app, "north-works", &material);

        for _ in 0..3 {
            stand_the_clock_at(&mut app, NIGHT);
            assert_lit_for_the_night(&mut app, &material);
            stand_the_clock_at(&mut app, NOON);
            assert_as_the_model_gives_it(&mut app, &material);
        }
    }

    #[test]
    fn an_unchanged_hour_changes_neither_materials_nor_lights() {
        let scratch = Scratch::new("hall-lights-still-hour");
        let mut app = home_with_material_events_at(&scratch, DUSK_TICK + DUSK_FADE_TICKS / 2);
        let material = glowing_material(&mut app);
        hall(&mut app, "north-works", &material);
        app.update();
        let mut cursor = app
            .world()
            .resource::<Messages<AssetEvent<StandardMaterial>>>()
            .get_cursor_current();
        let mut material_writes = |app: &mut App| {
            app.update();
            let events = app
                .world()
                .resource::<Messages<AssetEvent<StandardMaterial>>>();
            cursor
                .read(events)
                .filter(|event| event.is_modified(&material))
                .count()
        };
        let light_writes = |app: &mut App| -> Vec<Tick> {
            let world = app.world_mut();
            world
                .query::<Ref<PointLight>>()
                .iter(world)
                .map(|light| light.last_changed())
                .collect()
        };
        let before = light_writes(&mut app);

        let still: usize = (0..5).map(|_| material_writes(&mut app)).sum();

        assert_eq!(still, 0);
        assert_eq!(light_writes(&mut app), before);
        stand_the_clock_at(&mut app, NIGHT);
        assert!(material_writes(&mut app) > 0, "a new hour is written");
        assert_ne!(light_writes(&mut app), before);
    }

    #[test]
    fn a_view_with_the_golden_look_keeps_the_models_glow_and_lights_nothing() {
        let scratch = Scratch::new("hall-lights-golden");
        store_the_golden_light(&scratch, "off");
        let mut app = home_at(&scratch, NIGHT);
        let material = glowing_material(&mut app);
        hall(&mut app, "north-works", &material);
        assert_lit_for_the_night(&mut app, &material);
        let choose = |app: &mut App, value: &str| {
            app.world_mut().write_message(SetGameValue {
                key: HOME_LOOK_SETTING.to_owned(),
                value: value.to_owned(),
            });
            app.update();
        };

        choose(&mut app, "on");
        assert_as_the_model_gives_it(&mut app, &material);
        choose(&mut app, "off");
        assert_lit_for_the_night(&mut app, &material);
    }

    #[test]
    fn rock_city_over_the_live_month_lights_nothing_and_the_way_back_lights_again() {
        let scratch = Scratch::new("hall-lights-preview");
        let mut app = home_at(&scratch, NIGHT);
        let material = glowing_material(&mut app);
        hall(&mut app, "north-works", &material);

        app.insert_resource(HomeMode::Preview);
        app.update();
        assert_as_the_model_gives_it(&mut app, &material);

        app.insert_resource(HomeMode::Live);
        app.update();
        assert_lit_for_the_night(&mut app, &material);
    }

    #[test]
    fn the_shipped_table_places_four_south_windows_in_both_halls() {
        let shipped = HallLights::parse(HALL_LIGHTS_RON).unwrap();

        assert_eq!(shipped.halls, ["north-works", "south-works"]);
        assert_eq!(shipped.windows, WINDOW_PLACES);
    }

    fn refusal(halls: &str, windows: &str) -> HallLightsError {
        HallLights::parse(&format!("(halls: [{halls}], windows: [{windows}])")).unwrap_err()
    }

    #[test]
    fn each_fault_of_the_table_is_refused() {
        use HallLightsError as Fault;
        let hall = r#""north-works""#;
        let window = "(1.0, 2.0, 3.0)";

        assert!(matches!(refusal("", window), Fault::NoHalls));
        assert!(matches!(refusal(r#""""#, window), Fault::UnnamedHall));
        assert!(matches!(
            refusal(&format!("{hall}, {hall}"), window),
            Fault::DoubledHall(name) if name == "north-works"
        ));
        assert!(matches!(refusal(hall, ""), Fault::NoWindows));
        for place in ["(inf, 2.0, 3.0)", "(1.0, NaN, 3.0)", "(1.0, 2.0, -inf)"] {
            assert!(matches!(refusal(hall, place), Fault::NotFinite(_)));
        }
        assert!(matches!(
            refusal(hall, &format!("{window}, {window}")),
            Fault::DoubledWindow(_)
        ));
        for text in [
            "(halls: [], windows: [], colour: 1)",
            r#"(halls: ["north-works"])"#,
        ] {
            assert!(matches!(HallLights::parse(text), Err(Fault::Syntax(_))));
        }
        assert_eq!(
            refusal("", window).to_string(),
            "hall_lights.ron: no hall is named"
        );
    }
}
