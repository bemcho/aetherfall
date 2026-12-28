//! The light of the Weigh House's great hall.
//!
//! - **The glass.** The panes of the house's models that are called opal and sky glow by the hour of
//!   the city's windows: by day while there is day in the rooms, by the lamps for the rest. No lamp
//!   of the city burns all night, so the lamps' share is what the day leaves.
//! - **The lights.** Glowing panes light nothing by themselves. Five soft lights without shadows
//!   stand before the ten opal windows, one for each neighbouring pair.
//! - **The light all round** is in `recorded_light`. While it hangs, the five burn lower.
//! - **The strengths** are in `data/home/great_hall_light.ron`. A changed copy of that file, in the
//!   player's data folder or named by a variable, is read when a walk begins.
//! - **`gt_*`.** None fits: the template has no glass that follows an hour.
//!
//! The colours of the glass and the lights are first values, to be judged in the game.

mod recorded_light;

use std::{
    collections::BTreeMap,
    ffi::OsString,
    fmt, fs, io,
    path::{Path, PathBuf},
};

use bevy::{gltf::GltfMaterialName, prelude::*};
use serde::Deserialize;

use self::recorded_light::{BoxTop, Recorded};
use super::{
    OnFoot, OnFootSystems,
    rooms::{House, HouseModel, belongs_to},
};
use crate::home::{HomeScene, art::windows::ShownHour, driver::HomeLook};

/// The glows below are the approved picture's, linear. Without an exposure weight Bevy puts an
/// emissive colour into the picture unexposed, as the picture's program does, so this is one.
const PICTURE_TO_GAME: f32 = 1.0;
const UNEXPOSED: f32 = 0.0;

const BUILT_IN_STRENGTHS: &str = include_str!("../../../../../data/home/great_hall_light.ron");
/// Names a changed file of strengths, instead of the one in the player's data folder.
const STRENGTHS_VARIABLE: &str = "AETHERFALL_HALL_LIGHT";
const STRENGTHS_IN_DATA: &str = "walk/great_hall_light.ron";

const LIGHT_COLOUR: ByDay = ByDay {
    day: LinearRgba::rgb(1.0, 0.90, 0.72),
    night: LinearRgba::rgb(1.0, 0.34, 0.075),
};

/// A colour by day, and in the evening and all night.
#[derive(Clone, Copy)]
struct ByDay {
    day: LinearRgba,
    night: LinearRgba,
}

impl ByDay {
    /// The colour when `day` of the day's light is left, from 0 to 1.
    fn at(self, day: f32) -> LinearRgba {
        self.night.mix(&self.day, day)
    }
}

#[derive(Clone, Copy)]
enum Pane {
    Opal,
    Sky,
}

impl Pane {
    fn of_material(name: &str) -> Option<Self> {
        match name {
            "Great Hall | Opal" => Some(Self::Opal),
            "Great Hall | Sky" => Some(Self::Sky),
            _ => None,
        }
    }

    /// The pane's own colour: dark, or the light on it washes its glow out.
    fn glass(self) -> LinearRgba {
        match self {
            Self::Opal => LinearRgba::rgb(0.01, 0.01, 0.01),
            Self::Sky => LinearRgba::rgb(0.008, 0.015, 0.05),
        }
    }

    fn glow(self) -> ByDay {
        match self {
            Self::Opal => ByDay {
                day: LinearRgba::rgb(4.4, 4.051, 3.379),
                night: LinearRgba::rgb(1.15, 0.456, 0.0957),
            },
            Self::Sky => ByDay {
                day: LinearRgba::rgb(3.78, 4.92, 6.0),
                night: LinearRgba::rgb(0.0185, 0.0462, 0.158),
            },
        }
    }
}

/// A strength by day, and in the evening and all night.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
struct DayNight {
    day: f32,
    night: f32,
}

impl DayNight {
    /// The strength when `day` of the day's light is left, from 0 to 1.
    fn at(self, day: f32) -> f32 {
        self.night.lerp(self.day, day)
    }
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
struct WindowStrengths {
    beside_the_record: DayNight,
    alone: DayNight,
    range: f32,
    radius: f32,
    /// How far a light stands from the wall.
    inward: f32,
}

/// How strong each light of the hall is, as `great_hall_light.ron` says.
#[derive(Resource, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct HallStrengths {
    recorded: DayNight,
    box_top: BoxTop,
    hall_takes: f32,
    windows: WindowStrengths,
    wall_lamps: f32,
}

/// Why a file of strengths cannot be used.
#[derive(Debug)]
enum StrengthsError {
    Unreadable(io::Error),
    Syntax(ron::error::SpannedError),
    NoStrength { name: &'static str, value: f32 },
    MoreThanAll(f32),
    NoWayDown(BoxTop),
    OutsideTheBox(f32),
}

impl fmt::Display for StrengthsError {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Unreadable(error) => write!(formatter, "{error}"),
            Self::Syntax(error) => write!(formatter, "{error}"),
            Self::NoStrength { name, value } => {
                write!(formatter, "{name} is {value}, not a number of 0 or more")
            }
            Self::MoreThanAll(share) => write!(formatter, "hall_takes is {share}, more than 1"),
            Self::NoWayDown(top) => write!(
                formatter,
                "box_top.whole_within_m is {}, not less than low_beyond_m, {}",
                top.whole_within_m, top.low_beyond_m
            ),
            Self::OutsideTheBox(low) => {
                write!(formatter, "box_top.low is {low}, not inside the box")
            }
        }
    }
}

impl std::error::Error for StrengthsError {}

impl HallStrengths {
    pub(super) fn built_in() -> Self {
        Self::parse(BUILT_IN_STRENGTHS).unwrap_or_else(|error| {
            panic!("aetherfall cannot start: great_hall_light.ron: {error}")
        })
    }

    /// The share of the light all round that the hall's own surfaces take, from 0 to 1.
    pub(super) fn hall_takes(&self) -> f32 {
        self.hall_takes
    }

    /// The lumens of each lamp on the hall's wall.
    pub(super) fn wall_lamps(&self) -> f32 {
        self.wall_lamps
    }

    fn parse(text: &str) -> Result<Self, StrengthsError> {
        let strengths: Self = ron::from_str(text).map_err(StrengthsError::Syntax)?;
        strengths.checked()
    }

    fn checked(self) -> Result<Self, StrengthsError> {
        let WindowStrengths {
            beside_the_record,
            alone,
            range,
            radius,
            inward,
        } = self.windows;
        let numbers = [
            ("recorded.day", self.recorded.day),
            ("recorded.night", self.recorded.night),
            ("box_top.low", self.box_top.low),
            ("box_top.whole_within_m", self.box_top.whole_within_m),
            ("box_top.low_beyond_m", self.box_top.low_beyond_m),
            ("hall_takes", self.hall_takes),
            ("windows.beside_the_record.day", beside_the_record.day),
            ("windows.beside_the_record.night", beside_the_record.night),
            ("windows.alone.day", alone.day),
            ("windows.alone.night", alone.night),
            ("windows.range", range),
            ("windows.radius", radius),
            ("windows.inward", inward),
            ("wall_lamps", self.wall_lamps),
        ];
        let is_a_strength = |value: f32| value.is_finite() && value >= 0.;
        if let Some(&(name, value)) = numbers.iter().find(|(_, value)| !is_a_strength(*value)) {
            return Err(StrengthsError::NoStrength { name, value });
        }
        if self.hall_takes > 1. {
            return Err(StrengthsError::MoreThanAll(self.hall_takes));
        }
        if self.box_top.whole_within_m >= self.box_top.low_beyond_m {
            return Err(StrengthsError::NoWayDown(self.box_top));
        }
        if !self.box_top.is_inside_the_box() {
            return Err(StrengthsError::OutsideTheBox(self.box_top.low));
        }
        Ok(self)
    }

    fn read(path: &Path) -> Result<Self, StrengthsError> {
        let text = fs::read_to_string(path).map_err(StrengthsError::Unreadable)?;
        Self::parse(&text)
    }
}

/// Where a changed file of strengths would be.
#[derive(Resource, Debug, PartialEq)]
enum ChangedStrengths {
    /// Named on purpose, so it has to be there.
    Named(PathBuf),
    /// In the player's data folder, which ordinarily holds none.
    InTheDataFolder(PathBuf),
    Nowhere,
}

impl ChangedStrengths {
    fn of_the_player() -> Self {
        Self::at(
            std::env::var_os(STRENGTHS_VARIABLE),
            gt_settings::data_folder(crate::GAME_ID).ok(),
        )
    }

    fn at(named: Option<OsString>, data_folder: Option<PathBuf>) -> Self {
        match (named, data_folder) {
            (Some(path), _) => Self::Named(path.into()),
            (None, Some(folder)) => Self::InTheDataFolder(folder.join(STRENGTHS_IN_DATA)),
            (None, None) => Self::Nowhere,
        }
    }

    /// The changed file's strengths, or none where no file was asked for and none is there.
    fn changed(&self) -> Result<Option<(&Path, HallStrengths)>, (&Path, StrengthsError)> {
        let (path, has_to_be_there) = match self {
            Self::Named(path) => (path, true),
            Self::InTheDataFolder(path) => (path, false),
            Self::Nowhere => return Ok(None),
        };
        match HallStrengths::read(path) {
            Ok(changed) => Ok(Some((path, changed))),
            Err(StrengthsError::Unreadable(error))
                if !has_to_be_there && error.kind() == io::ErrorKind::NotFound =>
            {
                Ok(None)
            }
            Err(error) => Err((path, error)),
        }
    }

    /// The changed file's strengths where there is a good one, else the built-in ones.
    fn strengths(&self) -> HallStrengths {
        match self.changed() {
            Ok(Some((path, changed))) => {
                info!(
                    "Walk on foot: the great hall's light as {} says",
                    path.display()
                );
                changed
            }
            Ok(None) => HallStrengths::built_in(),
            Err((path, error)) => {
                warn!(
                    "Walk on foot: the great hall keeps its built-in light, {}: {error}",
                    path.display()
                );
                HallStrengths::built_in()
            }
        }
    }
}

/// The hall's panes that have arrived, and the day they are lit for.
#[derive(Resource, Default)]
struct Glazing {
    panes: BTreeMap<AssetId<StandardMaterial>, Pane>,
    lit_for: Option<f32>,
}

/// The round hall and its opal windows: places in city units, bearings in degrees clockwise from
/// north.
#[derive(Resource, Deserialize)]
struct HallWindows {
    /// The middle of the floor.
    centre: Vec3,
    wall_radius: f32,
    /// The windows' middle over the floor.
    window_middle: f32,
    /// The bearings of the windows, two neighbours to a light.
    pairs: Vec<(f32, f32)>,
}

impl HallWindows {
    fn of_the_house() -> Self {
        ron::from_str(include_str!("great_hall.ron")).expect("built-in windows of the great hall")
    }

    fn at_bearing(&self, bearing_deg: f32, from_centre: f32) -> Vec3 {
        let (east, north) = bearing_deg.to_radians().sin_cos();
        let level = Vec3::new(east, 0., -north) * from_centre;
        self.centre + level + Vec3::Y * self.window_middle
    }

    fn light_places(&self, inward: f32) -> impl Iterator<Item = Vec3> {
        self.pairs.iter().map(move |&(first, second)| {
            let between = f32::midpoint(first, second);
            self.at_bearing(between, self.wall_radius - inward)
        })
    }
}

/// A light before a pair of the hall's windows.
#[derive(Component)]
struct HallLight;

pub(super) fn add(app: &mut App) {
    app.insert_resource(HallWindows::of_the_house())
        .insert_resource(HallStrengths::built_in())
        .insert_resource(ChangedStrengths::of_the_player())
        .init_resource::<Glazing>()
        .add_systems(
            Update,
            (
                // A step before the lamps are hung, so that they hang with these numbers.
                read_the_strengths
                    .run_if(resource_added::<OnFoot>)
                    .in_set(OnFootSystems::Step),
                (
                    hang.run_if(resource_added::<OnFoot>),
                    light_the_hall
                        .after(recorded_light::HangOrDrop)
                        .run_if(super::walking),
                    take_down.run_if(resource_removed::<OnFoot>),
                )
                    .in_set(OnFootSystems::Pose),
            ),
        );
    recorded_light::add(app);
    if app.world().contains_resource::<Assets<StandardMaterial>>() {
        app.add_systems(
            Update,
            (find_the_panes, light_the_glass)
                .chain()
                .in_set(OnFootSystems::Pose)
                .run_if(super::walking),
        );
    }
}

fn find_the_panes(
    arrived: Query<(Entity, &GltfMaterialName, &MeshMaterial3d<StandardMaterial>), Added<Mesh3d>>,
    parents: Query<&ChildOf>,
    models: Query<(), With<HouseModel>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut glazing: ResMut<Glazing>,
) {
    for (surface, GltfMaterialName(name), MeshMaterial3d(material)) in &arrived {
        let Some(pane) = Pane::of_material(name) else {
            continue;
        };
        if glazing.panes.contains_key(&material.id()) || !belongs_to(surface, &parents, &models) {
            continue;
        }
        let Some(mut glass) = materials.get_mut(material) else {
            warn_once!("Walk on foot: the great hall's '{name}' has no material to light");
            continue;
        };
        glass.base_color = pane.glass().into();
        glass.emissive_exposure_weight = UNEXPOSED;
        glazing.panes.insert(material.id(), pane);
        glazing.lit_for = None;
    }
}

fn light_the_glass(
    hour: Option<Res<ShownHour>>,
    mut glazing: ResMut<Glazing>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(day) = hour.and_then(|hour| hour.daylight_in_rooms()) else {
        return;
    };
    if glazing.lit_for == Some(day) {
        return;
    }
    for (&material, &pane) in &glazing.panes {
        if let Some(mut glass) = materials.get_mut(material) {
            glass.emissive = pane.glow().at(day) * PICTURE_TO_GAME;
        }
    }
    glazing.lit_for = Some(day);
}

fn read_the_strengths(changed: Res<ChangedStrengths>, mut strengths: ResMut<HallStrengths>) {
    *strengths = changed.strengths();
}

fn hang(
    mut commands: Commands,
    hall: Res<HallWindows>,
    strengths: Res<HallStrengths>,
    look: Res<HomeLook>,
) {
    let windows = strengths.windows;
    let root = Vec3::Y * look.table.root_height_m();
    for place in hall.light_places(windows.inward) {
        commands.spawn((
            HomeScene,
            HallLight,
            PointLight {
                intensity: 0.,
                range: windows.range,
                radius: windows.radius,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_translation(place + root),
            Visibility::Hidden,
        ));
    }
}

/// The one place that chooses between the windows' two strengths: the lower one while the recorded
/// light hangs, so that the two are never added.
fn window_lumens(windows: WindowStrengths, recorded: &Query<(), With<Recorded>>) -> DayNight {
    if recorded.is_empty() {
        windows.alone
    } else {
        windows.beside_the_record
    }
}

fn light_the_hall(
    house: Res<House>,
    hour: Option<Res<ShownHour>>,
    strengths: Res<HallStrengths>,
    recorded: Query<(), With<Recorded>>,
    mut lights: Query<(&mut PointLight, &mut Visibility), With<HallLight>>,
) {
    let Some(day) = hour.and_then(|hour| hour.daylight_in_rooms()) else {
        return;
    };
    let colour = Color::from(LIGHT_COLOUR.at(day));
    let lumens = window_lumens(strengths.windows, &recorded).at(day);
    for (mut light, mut seen) in &mut lights {
        if light.color != colour || light.intensity != lumens {
            light.color = colour;
            light.intensity = lumens;
        }
        seen.set_if_neq(if house.is_open() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// The models go with the walk, and their panes with them.
fn take_down(
    mut commands: Commands,
    mut glazing: ResMut<Glazing>,
    lights: Query<Entity, With<HallLight>>,
) {
    for light in &lights {
        commands.entity(light).try_despawn();
    }
    *glazing = Glazing::default();
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;
    use crate::{
        home::{layout::builtin_table, text::HomeText},
        tests::Scratch,
    };

    const MIDNIGHT: f32 = 0.;
    const NOON: f32 = 120.;

    fn glazed() -> App {
        let mut app = App::new();
        app.init_resource::<Assets<StandardMaterial>>()
            .init_resource::<Glazing>()
            .add_systems(Update, (find_the_panes, light_the_glass).chain());
        app
    }

    fn pane(app: &mut App, model: Entity, name: &str) -> Handle<StandardMaterial> {
        let material = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial::default());
        app.world_mut().spawn((
            Mesh3d::default(),
            GltfMaterialName(name.to_owned()),
            MeshMaterial3d(material.clone()),
            ChildOf(model),
        ));
        material
    }

    fn read<'a>(app: &'a App, material: &Handle<StandardMaterial>) -> &'a StandardMaterial {
        app.world()
            .resource::<Assets<StandardMaterial>>()
            .get(material)
            .expect("a material of the test")
    }

    fn assert_colour(seen: LinearRgba, wanted: LinearRgba) {
        assert!(
            seen.to_vec3().abs_diff_eq(wanted.to_vec3(), 1e-4),
            "{seen:?} is not {wanted:?}"
        );
    }

    #[test]
    fn only_the_halls_panes_of_the_house_are_darkened() {
        let mut app = glazed();
        let near = app.world_mut().spawn(HouseModel).id();
        let far = app.world_mut().spawn(HouseModel).id();
        let elsewhere = app.world_mut().spawn_empty().id();
        let opal = pane(&mut app, near, "Great Hall | Opal");
        let sky = pane(&mut app, far, "Great Hall | Sky");
        let lamp = pane(&mut app, near, "Glow | wall lamp");
        let stranger = pane(&mut app, elsewhere, "Great Hall | Opal");
        app.update();
        assert_eq!(read(&app, &opal).base_color, Pane::Opal.glass().into());
        assert_eq!(read(&app, &sky).base_color, Pane::Sky.glass().into());
        for untouched in [lamp, stranger] {
            assert_eq!(read(&app, &untouched).base_color, Color::WHITE);
        }
    }

    #[test]
    fn the_glass_is_ivory_and_cool_at_noon_and_amber_and_dark_at_midnight() {
        let mut app = glazed();
        let model = app.world_mut().spawn(HouseModel).id();
        let opal = pane(&mut app, model, "Great Hall | Opal");
        let sky = pane(&mut app, model, "Great Hall | Sky");
        app.insert_resource(ShownHour::at(NOON));
        app.update();
        assert_colour(read(&app, &opal).emissive, Pane::Opal.glow().day);
        assert_colour(read(&app, &sky).emissive, Pane::Sky.glow().day);
        app.insert_resource(ShownHour::at(MIDNIGHT));
        app.update();
        assert_colour(read(&app, &opal).emissive, Pane::Opal.glow().night);
        assert_colour(read(&app, &sky).emissive, Pane::Sky.glow().night);
    }

    #[test]
    fn a_still_hour_writes_no_material() {
        let mut app = glazed();
        let model = app.world_mut().spawn(HouseModel).id();
        let opal = pane(&mut app, model, "Great Hall | Opal");
        app.insert_resource(ShownHour::at(NOON));
        app.update();
        app.world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .get_mut(&opal)
            .expect("the opal")
            .emissive = LinearRgba::BLACK;
        app.update();
        assert_eq!(read(&app, &opal).emissive, LinearRgba::BLACK);
    }

    #[test]
    fn a_pane_that_arrives_late_is_lit_in_a_still_hour() {
        let mut app = glazed();
        let model = app.world_mut().spawn(HouseModel).id();
        app.insert_resource(ShownHour::at(NOON));
        app.update();
        let opal = pane(&mut app, model, "Great Hall | Opal");
        app.update();
        assert_colour(read(&app, &opal).emissive, Pane::Opal.glow().day);
    }

    #[test]
    fn five_lights_stand_in_the_hall_each_between_its_two_windows() {
        let hall = HallWindows::of_the_house();
        let windows: Vec<Vec3> = hall
            .pairs
            .iter()
            .flat_map(|&(first, second)| [first, second])
            .map(|bearing| hall.at_bearing(bearing, hall.wall_radius))
            .collect();
        let inward = HallStrengths::built_in().windows.inward;
        let lights: Vec<Vec3> = hall.light_places(inward).collect();
        assert_eq!((lights.len(), windows.len()), (5, 10));
        for (light, pair) in lights.iter().zip(windows.chunks(2)) {
            assert!((*light - hall.centre).xz().length() < hall.wall_radius);
            let way = light.distance(pair[0]);
            assert!((way - light.distance(pair[1])).abs() < 1e-3);
            let mut others = windows.iter().filter(|window| !pair.contains(window));
            assert!(others.all(|window| light.distance(*window) > way));
        }
    }

    fn hall_at_midnight() -> App {
        let mut app = App::new();
        app.insert_resource(HallWindows::of_the_house())
            .insert_resource(HallStrengths::built_in())
            .insert_resource(HomeLook {
                table: builtin_table(),
                text: HomeText::builtin().expect("Home's words"),
            })
            .insert_resource(House::default())
            .insert_resource(ShownHour::at(MIDNIGHT))
            .init_resource::<Glazing>();
        app.world_mut()
            .run_system_once(hang)
            .expect("the lights hang");
        app
    }

    fn assert_burning_at(app: &mut App, lumens: f32) {
        let world = app.world_mut();
        world
            .run_system_once(light_the_hall)
            .expect("the hall is lit");
        let mut lights = world.query_filtered::<&PointLight, With<HallLight>>();
        assert_eq!(lights.iter(world).count(), 5);
        for light in lights.iter(world) {
            assert!(
                (light.intensity - lumens).abs() < 1.,
                "{} is not {lumens}",
                light.intensity
            );
        }
    }

    #[test]
    fn the_lights_show_in_an_open_house_only_and_go_with_the_walk() {
        let mut app = hall_at_midnight();
        let world = app.world_mut();
        let mut lights = world.query::<(&PointLight, &Visibility)>();

        world.run_system_once(light_the_hall).expect("a shut house");
        assert_eq!(lights.iter(world).count(), 5);
        for (light, seen) in lights.iter(world) {
            assert_eq!(*seen, Visibility::Hidden);
            assert!(!light.shadow_maps_enabled);
        }

        world.insert_resource(House::seen_from_inside());
        world
            .run_system_once(light_the_hall)
            .expect("an open house");
        for (light, seen) in lights.iter(world) {
            assert_eq!(*seen, Visibility::Inherited);
            assert_colour(light.color.into(), LIGHT_COLOUR.night);
        }

        world.run_system_once(take_down).expect("the walk ends");
        assert_eq!(lights.iter(world).count(), 0);
    }

    /// Fails if the two pairs of strengths are swapped or added, or if the choice follows anything
    /// but the recorded light that hangs.
    #[test]
    fn the_windows_burn_alone_or_beside_the_record_never_both() {
        let mut app = hall_at_midnight();
        let windows = HallStrengths::built_in().windows;
        assert_burning_at(&mut app, windows.alone.night);
        let probe = app.world_mut().spawn(Recorded::Day).id();
        assert_burning_at(&mut app, windows.beside_the_record.night);
        app.insert_resource(ShownHour::at(NOON));
        assert_burning_at(&mut app, windows.beside_the_record.day);
        app.world_mut().despawn(probe);
        assert_burning_at(&mut app, windows.alone.day);
    }

    /// Fails if the windows learn of the probes only a frame after they come or go.
    #[test]
    fn the_windows_change_over_in_the_frame_the_probes_come_or_go() {
        #[derive(Resource)]
        struct Wanted(bool);
        fn hang_or_drop(
            mut commands: Commands,
            wanted: Res<Wanted>,
            probes: Query<Entity, With<Recorded>>,
        ) {
            if wanted.0 {
                commands.spawn(Recorded::Day);
            } else {
                for probe in &probes {
                    commands.entity(probe).despawn();
                }
            }
        }
        let mut app = hall_at_midnight();
        app.insert_resource(Wanted(true)).add_systems(
            Update,
            (
                hang_or_drop.in_set(recorded_light::HangOrDrop),
                light_the_hall.after(recorded_light::HangOrDrop),
            ),
        );
        let windows = HallStrengths::built_in().windows;
        for (wanted, lumens) in [
            (true, windows.beside_the_record.night),
            (false, windows.alone.night),
        ] {
            app.insert_resource(Wanted(wanted));
            app.update();
            let world = app.world_mut();
            let mut lights = world.query_filtered::<&PointLight, With<HallLight>>();
            assert!(
                lights
                    .iter(world)
                    .all(|light| (light.intensity - lumens).abs() < 1.)
            );
        }
    }

    /// Fails if the five lights lose their range, radius or distance from the wall to the file.
    #[test]
    fn the_window_lights_take_their_shape_from_the_file() {
        let mut app = hall_at_midnight();
        let hall = HallWindows::of_the_house();
        let root = app.world().resource::<HomeLook>().table.root_height_m();
        let world = app.world_mut();
        let mut lights = world.query_filtered::<(&PointLight, &Transform), With<HallLight>>();
        for (light, place) in lights.iter(world) {
            assert_eq!((light.range, light.radius), (60., 6.));
            let from_centre = (place.translation - Vec3::Y * root - hall.centre).xz();
            assert!((from_centre.length() - (hall.wall_radius - 14.)).abs() < 1e-3);
        }
    }

    /// Fails if a still hour writes the lights again, which would mark them changed.
    #[test]
    fn a_still_hour_writes_no_light() {
        let mut app = hall_at_midnight();
        app.add_systems(Update, light_the_hall);
        app.update();
        app.world_mut().clear_trackers();
        app.update();
        let world = app.world_mut();
        let mut written = world.query_filtered::<(), Changed<PointLight>>();
        assert_eq!(written.iter(world).count(), 0);
    }

    /// Fails if a number of the file that is built in changes without this test.
    #[test]
    fn the_built_in_strengths_are_the_ones_of_the_file() {
        let pair = |day, night| DayNight { day, night };
        assert_eq!(
            HallStrengths::built_in(),
            HallStrengths {
                recorded: pair(700., 800.),
                box_top: BoxTop {
                    low: 101.,
                    whole_within_m: 8.,
                    low_beyond_m: 11.,
                },
                hall_takes: 1.,
                windows: WindowStrengths {
                    beside_the_record: pair(300_000., 80_000.),
                    alone: pair(35_000_000., 10_000_000.),
                    range: 60.,
                    radius: 6.,
                    inward: 14.,
                },
                wall_lamps: 250_000.,
            }
        );
    }

    fn changed_file(scratch: &Scratch, text: &str) -> ChangedStrengths {
        let path = scratch.0.join("great_hall_light.ron");
        std::fs::write(&path, text).expect("a changed file");
        ChangedStrengths::Named(path)
    }

    /// Fails if a changed file is not taken, or not read anew at the next walk.
    #[test]
    fn a_changed_file_wins_and_is_read_anew_at_each_start() {
        let scratch = Scratch::new("hall-light-changed");
        let mut app = App::new();
        app.insert_resource(HallStrengths::built_in());
        for (number, lamps) in [("1234.0", 1234.), ("5678.0", 5678.)] {
            let text = BUILT_IN_STRENGTHS.replace("250000.0", number);
            app.insert_resource(changed_file(&scratch, &text));
            app.world_mut()
                .run_system_once(read_the_strengths)
                .expect("a walk begins");
            let strengths = app.world().resource::<HallStrengths>();
            assert_eq!(strengths.wall_lamps(), lamps);
        }
    }

    /// Fails if no file, or a bad one, gives anything but the built-in numbers.
    #[test]
    fn no_file_a_damaged_one_and_bad_numbers_leave_the_built_in_strengths() {
        let scratch = Scratch::new("hall-light-bad");
        let built_in = HallStrengths::built_in();
        assert_eq!(ChangedStrengths::Nowhere.strengths(), built_in);
        let folder = ChangedStrengths::Named(scratch.0.clone());
        assert_eq!(folder.strengths(), built_in);
        let with = |old: &str, new: &str| BUILT_IN_STRENGTHS.replacen(old, new, 1);
        for bad in [
            String::new(),
            "(recorded: (day: 1.0".to_owned(),
            with("wall_lamps: 250000.0,", ""),
            with("wall_lamps", "wall_lamp"),
            with("radius: 6.0,", "radius: 6.0, shadows: 1.0,"),
            with("night: 80000.0", "night: -1.0"),
            with("inward: 14.0", "inward: inf"),
            with("day: 700.0", "day: NaN"),
            with("hall_takes: 1.0", "hall_takes: 1.5"),
        ] {
            assert_ne!(bad, BUILT_IN_STRENGTHS);
            assert!(HallStrengths::parse(&bad).is_err(), "{bad}");
            assert_eq!(changed_file(&scratch, &bad).strengths(), built_in);
        }
    }

    /// Fails if a missing file that was named goes unreported, or the data folder's does not.
    #[test]
    fn only_the_data_folder_may_be_without_the_file_in_silence() {
        let scratch = Scratch::new("hall-light-missing");
        let missing = scratch.0.join("none.ron");
        let named = ChangedStrengths::Named(missing.clone());
        assert!(matches!(
            named.changed(),
            Err((path, StrengthsError::Unreadable(_))) if path == missing
        ));
        assert_eq!(named.strengths(), HallStrengths::built_in());
        let in_the_folder = ChangedStrengths::InTheDataFolder(missing);
        assert!(matches!(in_the_folder.changed(), Ok(None)));
        assert_eq!(in_the_folder.strengths(), HallStrengths::built_in());
        let damaged = scratch.0.join("damaged.ron");
        std::fs::write(&damaged, "(").expect("a damaged file");
        let damaged = ChangedStrengths::InTheDataFolder(damaged);
        assert!(matches!(
            damaged.changed(),
            Err((_, StrengthsError::Syntax(_)))
        ));
    }

    /// Fails if the variable no longer wins over the data folder, or names a file that may be missing.
    #[test]
    fn a_named_file_comes_before_the_data_folders() {
        let folder = PathBuf::from("data");
        let named = ChangedStrengths::at(Some("light.ron".into()), Some(folder.clone()));
        assert_eq!(named, ChangedStrengths::Named("light.ron".into()));
        assert_eq!(
            ChangedStrengths::at(None, Some(folder.clone())),
            ChangedStrengths::InTheDataFolder(folder.join(STRENGTHS_IN_DATA))
        );
        assert_eq!(ChangedStrengths::at(None, None), ChangedStrengths::Nowhere);
    }

    /// Fails if a top that has no way down, or lies outside the box, is let through.
    #[test]
    fn a_box_top_that_cannot_be_is_refused() {
        let parse = |old: &str, new: &str| {
            assert!(BUILT_IN_STRENGTHS.contains(old), "{old}");
            HallStrengths::parse(&BUILT_IN_STRENGTHS.replacen(old, new, 1))
        };
        for within in ["whole_within_m: 11.0", "whole_within_m: 12.0"] {
            assert!(matches!(
                parse("whole_within_m: 8.0", within),
                Err(StrengthsError::NoWayDown(_))
            ));
        }
        for low in ["low: 0.0", "low: 56.0", "low: 125.5"] {
            assert!(matches!(
                parse("low: 101.0", low),
                Err(StrengthsError::OutsideTheBox(_))
            ));
        }
        assert!(parse("low: 101.0", "low: 125.0").is_ok());
    }

    /// Fails if the error no longer says which number is wrong.
    #[test]
    fn a_refused_number_is_named() {
        let text = BUILT_IN_STRENGTHS.replace("radius: 6.0", "radius: -6.0");
        let error = HallStrengths::parse(&text).expect_err("a negative radius");
        assert_eq!(
            error.to_string(),
            "windows.radius is -6, not a number of 0 or more"
        );
    }
}
