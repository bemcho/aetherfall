//! The light of the Weigh House's great hall.
//!
//! - **The glass.** The panes of the house's models that are called opal and sky glow by the hour of
//!   the city's windows: by day while there is day in the rooms, by the lamps for the rest. No lamp
//!   of the city burns all night, so the lamps' share is what the day leaves.
//! - **The lights.** Glowing panes light nothing by themselves. Five soft lights without shadows
//!   stand before the ten opal windows, one for each neighbouring pair.
//! - **The light all round** is in `recorded_light`. While it hangs, the five burn lower, also on a
//!   graphics card without binding arrays, where Bevy shows no probe.
//! - **How strong** each light is, `strengths` reads from a file.
//! - **`gt_*`.** None fits: the template has no glass that follows an hour.
//!
//! The colours of the glass and the lights are first values, to be judged in the game.

mod recorded_light;
mod strengths;

use std::collections::BTreeMap;

use bevy::{gltf::GltfMaterialName, prelude::*};
use serde::Deserialize;

pub(super) use self::strengths::HallStrengths;
use self::{
    recorded_light::Recorded,
    strengths::{DayNight, WindowStrengths},
};
use super::{
    OnFoot, OnFootSystems,
    rooms::{House, HouseModel, belongs_to},
};
use crate::home::{HomeScene, art::windows::ShownHour, driver::HomeLook};

/// The glows below are the approved picture's, linear. Without an exposure weight Bevy puts an
/// emissive colour into the picture unexposed, as the picture's program does, so this is one.
const PICTURE_TO_GAME: f32 = 1.0;
const UNEXPOSED: f32 = 0.0;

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
        .init_resource::<Glazing>()
        .add_systems(
            Update,
            (
                (
                    hang.run_if(resource_added::<OnFoot>),
                    light_the_hall
                        .after(recorded_light::HangOrDrop)
                        .run_if(super::walking),
                )
                    .in_set(OnFootSystems::Pose),
                // Not in the walk's sets, which close when Home is left in the middle of a walk.
                // After them all the same: asked before `Read` has had its sync point, the condition
                // would still see a walk that ends in this frame, and its lights would stay for one
                // picture over the city's view.
                take_down
                    .run_if(resource_removed::<OnFoot>)
                    .after(OnFootSystems::Pose),
            ),
        );
    strengths::add(app);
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
    use crate::home::{layout::builtin_table, text::HomeText};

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
        #[derive(Resource, Default)]
        struct Written(usize);
        let mut app = hall_at_midnight();
        app.init_resource::<Written>()
            .add_systems(Update, light_the_hall)
            .add_systems(
                Last,
                |lights: Query<(), (With<HallLight>, Changed<PointLight>)>,
                 mut written: ResMut<Written>| written.0 += lights.iter().count(),
            );
        app.update();
        let written = app.world().resource::<Written>().0;
        app.update();
        assert_eq!(app.world().resource::<Written>().0, written);
        app.insert_resource(ShownHour::at(NOON));
        app.update();
        assert_eq!(app.world().resource::<Written>().0, written + 5);
    }
}
