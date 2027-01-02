//! Wildlife and flowing water in city metres. Only the view reads the Home clock.
mod climate;
pub(crate) mod credits;
mod perches;
mod players;
mod singers;
mod timetable;

use std::time::{SystemTime, UNIX_EPOCH};

use af_home::{command::HomeEvent, time::tick_of_day};
use bevy::{camera::primitives::Aabb, ecs::system::SystemParam, prelude::*};
use gt_camera::OrbitCamera;
use serde::Deserialize;

use self::{
    climate::{air, solar_hour},
    perches::{Perches, Plant, Point},
    players::View,
    singers::{Activity, Cut, Perch, Singer},
    timetable::Timetable,
};
use super::{
    HomeGame, HomeLook, HomeMode, HomeScene, HomeSystems, TableLight,
    art::{
        city,
        gardens::{GardenDecoration, GardenRoot, InHouse},
        storm::Storm,
    },
    driver::{HomeEventMsg, HomeSpeed},
    light::daylight_pm,
};
use crate::{AppState, args::Flags, scene::HomeCover};

pub(crate) const NATURE: &str = "nature";

pub(super) use players::{Hearer, Listening};

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct HeardView;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Recordings {
    water_release: String,
    singers: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    name: String,
    clips: Vec<(String, usize)>,
    #[serde(default)]
    fades: Vec<(usize, f32)>,
    reach_m: f32,
    volume_db: f32,
    perch: Perch,
    activity: Activity,
}

impl From<Entry> for Singer {
    fn from(entry: Entry) -> Self {
        let mut clips: Vec<_> = entry
            .clips
            .into_iter()
            .flat_map(|(name, count)| {
                (1..=count).map(move |n| Cut {
                    name: format!("{name}-{n}"),
                    fade_s: 0.,
                })
            })
            .collect();
        for (number, seconds) in entry.fades {
            clips[number - 1].fade_s = seconds;
        }
        Self {
            name: entry.name,
            clips,
            reach_m: entry.reach_m,
            volume: 10_f32.powf(entry.volume_db / 20.),
            perch: entry.perch,
            activity: entry.activity,
        }
    }
}

fn load_singers() -> Result<Vec<Singer>, ron::error::SpannedError> {
    singers_for(city::INSTALLED.folder_in_data)
}

fn singers_for(release: &str) -> Result<Vec<Singer>, ron::error::SpannedError> {
    let mut data: Recordings = ron::from_str(include_str!("../../../../../data/home/nature.ron"))?;
    if data.water_release != release {
        info!(
            "Nature: skipping water sites for {} in installed city {release}",
            data.water_release
        );
        data.singers
            .retain(|entry| !matches!(entry.perch, Perch::Water(_)));
    }
    Ok(data.singers.into_iter().map(Singer::from).collect())
}

pub(super) fn add_nature(app: &mut App, flags: &Flags) {
    if flags.no_sound || !app.world().contains_resource::<Assets<AudioSource>>() {
        return;
    }
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64;
    let singers = load_singers().expect("the embedded nature.ron");
    players::add(app, Timetable::new(seed).with_singers(singers));
    app.add_systems(
        Update,
        read_city
            .in_set(HeardView)
            .after(HomeSystems::Sync)
            .before(players::mix)
            .run_if(in_state(AppState::Home))
            .run_if(resource_exists::<HomeMode>),
    );
}

#[derive(SystemParam)]
struct CityView<'w, 's> {
    mode: Res<'w, HomeMode>,
    city: Option<Res<'w, city::NewCity>>,
    game: Option<Res<'w, HomeGame>>,
    look: Res<'w, HomeLook>,
    light: Option<Res<'w, TableLight>>,
    storm: Option<Res<'w, Storm>>,
    covers: Query<'w, 's, (), With<HomeCover>>,
    cameras: Query<'w, 's, (&'static OrbitCamera, &'static Transform), With<HomeScene>>,
}

impl CityView<'_, '_> {
    fn current(self) -> Option<View> {
        let mode = *self.mode;
        if !self.covers.is_empty() || !city::shows(self.city, Some(self.mode)) {
            return None;
        }
        let game = self.game.as_deref()?;
        let (orbit, camera) = self.cameras.single().ok()?;
        // `OrbitView` holds the focus as shown, which a walk leaves where it began. Home's camera eases
        // no focus, so above the city both are the same.
        let focus = Vec3::from(orbit.0.focus);
        let tick = if mode == HomeMode::Live {
            tick_of_day(game.sim.tick())
        } else {
            preview_tick(self.light.as_ref()?.daylight_pm)
        };
        let hour = solar_hour(tick);
        let clouds = if mode == HomeMode::Preview {
            0.
        } else {
            game.cloud_cover()
        };
        let storm = self.storm.as_ref().map_or(0., |s| s.share());
        let root = Vec3::Y * self.look.table.root_height_m();
        Some(View {
            root,
            focus,
            rotation: camera.rotation,
            eye: camera.translation,
            hour,
            air: air(hour, clouds, storm),
            running: mode == HomeMode::Live && game.speed != HomeSpeed::Paused,
        })
    }
}

fn preview_tick(daylight: u32) -> u32 {
    if daylight == daylight_pm(30) {
        30
    } else if daylight == daylight_pm(200) {
        200
    } else {
        120
    }
}

type GardenMesh = (
    &'static Mesh3d,
    &'static Aabb,
    &'static GlobalTransform,
    &'static ChildOf,
);

#[derive(SystemParam)]
struct Gardens<'w, 's> {
    plants: Query<'w, 's, GardenMesh, With<GardenDecoration>>,
    cells: Query<'w, 's, &'static ChildOf, Without<InHouse>>,
    roots: Query<'w, 's, (Entity, &'static Visibility), With<GardenRoot>>,
}

impl Gardens<'_, '_> {
    fn root(&self) -> Option<Entity> {
        let (root, visibility) = self.roots.single().ok()?;
        (*visibility != Visibility::Hidden).then_some(root)
    }

    fn perches(&self, root: Entity, origin: Vec3, singers: &[Singer]) -> Perches {
        let plants = self
            .plants
            .iter()
            .filter_map(|(mesh, bounds, placed, cell)| {
                if self.cells.get(cell.parent()).ok()?.parent() != root {
                    return None;
                }
                let path = mesh.0.path()?.path();
                // The distance tier is present at every quality. Ignore the other copies.
                if !path.starts_with("species/distance") {
                    return None;
                }
                Some(Plant {
                    species: path.file_stem()?.to_str()?,
                    foot: Point((placed.translation() - origin).to_array()),
                    height: 2. * bounds.half_extents.y * placed.scale().y,
                })
            });
        Perches::of(plants, singers)
    }
}

fn read_city(
    city: CityView,
    gardens: Gardens,
    time: Res<Time<Real>>,
    mut events: MessageReader<HomeEventMsg>,
    mut listening: ResMut<Listening>,
) {
    if *city.mode == HomeMode::Live
        && events
            .read()
            .any(|message| matches!(message.event, HomeEvent::DayBegan { .. }))
    {
        listening.leave_room_for_bell(time.elapsed_secs_f64());
    }
    let view = city.current();
    listening.visible = view.is_some();
    let Some(view) = view else { return };
    listening.view = Some(view);
    let root = gardens.root();
    if root != listening.garden {
        listening.garden = root;
        let table = &mut listening.table;
        table.perches = match root {
            Some(root) => gardens.perches(root, view.root, &table.singers),
            None => Perches::of([], &table.singers),
        };
    }
}

#[cfg(test)]
fn installed_perches(singers: &[Singer]) -> Option<Perches> {
    use crate::home::art::gardens::installed_plants;
    let folder = gt_settings::data_folder(crate::GAME_ID)
        .ok()?
        .join("release-2c4e6706-r28/gardens");
    if !folder.join("garden-layout.json").is_file() {
        return None;
    }
    let meshes = installed_plants(&folder);
    let plants = meshes.iter().filter_map(|plant| {
        let species = plant
            .mesh_file
            .strip_prefix("species/distance/")?
            .strip_suffix(".glb")?;
        Some(Plant {
            species,
            foot: Point(plant.placed.translation.to_array()),
            height: plant.height_m,
        })
    });
    Some(Perches::of(plants, singers))
}

#[cfg(test)]
pub(super) mod tests {
    use std::time::Duration;

    use bevy::{ecs::schedule::SingleThreadedExecutor, time::TimeUpdateStrategy};
    use gt_camera::Orbit;

    use super::*;
    use crate::{
        args,
        home::{driver::build_home, tests::stand_the_clock_at},
        tests::{Scratch, base_app},
    };

    fn plant_test_garden(world: &mut World) -> Entity {
        let height = world.resource::<HomeLook>().table.root_height_m();
        let city = world
            .spawn((Transform::from_xyz(0., height, 0.), Visibility::Visible))
            .id();
        let root = world
            .spawn((
                GardenRoot::fixture(),
                ChildOf(city),
                Transform::IDENTITY,
                Visibility::Hidden,
            ))
            .id();
        let cell = world
            .spawn((ChildOf(root), Transform::from_xyz(10., 0., 0.)))
            .id();
        // A path handle and bounds are enough. Put the distant shape first so an
        // arbitrary decoration's grandparent would be the city, not the garden.
        let tree = world
            .resource::<AssetServer>()
            .load("species/distance/cypress.glb#Mesh0/Primitive0");
        for (parent, name, mesh) in [(root, "far", Handle::default()), (cell, "sky-0", tree)] {
            world.spawn((
                ChildOf(parent),
                GardenDecoration(name.into()),
                Mesh3d(mesh),
                Aabb::from_min_max(Vec3::ZERO, Vec3::new(1., 10., 1.)),
                Transform::from_xyz(2., 1., 3.),
            ));
        }
        root
    }

    /// Live Home in the made-up city under its loading cover, seen from `orbit`.
    pub(in crate::home) fn covered_city(scratch: &Scratch, orbit: Orbit) -> App {
        let flags = args::parse(&[
            "--home".into(),
            "--new".into(),
            "--home-save".into(),
            scratch.0.join("month.ron").to_str().unwrap().into(),
        ])
        .unwrap();
        let mut app = base_app(scratch, &[]);
        app.insert_state(AppState::Home)
            .insert_resource(HomeMode::Live)
            .insert_resource(build_home(&flags).unwrap())
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                250,
            )))
            .add_message::<HomeEventMsg>()
            .init_asset::<AudioSource>()
            .init_asset::<Mesh>()
            .init_resource::<Assets<WorldAsset>>();
        city::stand_in::stream_into(&mut app, &scratch.0.join("city"));
        add_nature(&mut app, &flags);
        // Keep the stand-in city's log lines out of concurrent tests' captures.
        app.edit_schedule(Update, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });
        // The rig gives the camera its place.
        app.world_mut()
            .spawn((HomeScene, OrbitCamera(orbit), Transform::default()));
        app
    }

    pub(in crate::home) fn uncover(app: &mut App) {
        for _ in 0..12 {
            app.update();
        }
        assert!(app.world_mut().run_system_cached(city::ready).unwrap());
        assert!(!app.world().resource::<Listening>().visible);
        let world = app.world_mut();
        let cover = world
            .query_filtered::<Entity, With<HomeCover>>()
            .single(world)
            .unwrap();
        world.despawn(cover);
    }

    #[test]
    fn the_city_supplies_the_hour_and_only_the_shown_gardens_perches() {
        let scratch = Scratch::new("nature-city");
        let orbit = Orbit {
            focus: [0.; 3],
            distance: 40.,
            ..default()
        };
        let mut app = covered_city(&scratch, orbit);
        let root = plant_test_garden(app.world_mut());
        uncover(&mut app);
        stand_the_clock_at(&mut app, 30);
        let listening = app.world().resource::<Listening>();
        assert!(listening.visible);
        let view = listening.view.unwrap();
        assert_eq!(view.hour, solar_hour(30));
        assert!(!view.running);
        assert!((view.distance() - 40.).abs() < 0.01);
        assert!(listening.garden.is_none());

        app.world_mut()
            .entity_mut(root)
            .insert(Visibility::Inherited);
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;
        app.update();
        let listening = app.world().resource::<Listening>();
        assert!(listening.view.unwrap().running);
        assert_eq!(listening.garden, Some(root));
        let table = &listening.table;
        let kind = table
            .singers
            .iter()
            .position(|s| s.name == "blackbird")
            .unwrap();
        let trees: Vec<_> = table.perches.near(kind, Point::default(), 60.).collect();
        assert_eq!(trees, [Point([12., 9., 3.])]);

        app.insert_resource(HomeMode::Preview)
            .insert_resource(TableLight {
                daylight_pm: daylight_pm(200),
            });
        app.world_mut().despawn(root);
        app.update();
        let listening = app.world().resource::<Listening>();
        let view = listening.view.unwrap();
        assert_eq!(view.hour, solar_hour(200));
        assert!(!view.running);
        assert!(listening.garden.is_none());
        assert!(
            listening
                .table
                .perches
                .near(kind, Point::default(), 60.)
                .next()
                .is_none()
        );
    }

    #[test]
    fn preview_lights_choose_noon_dawn_and_night() {
        for (light, tick) in [(60, 120), (30, 30), (200, 200)] {
            assert_eq!(preview_tick(daylight_pm(light)), tick);
        }
    }

    #[test]
    fn only_the_installed_release_uses_the_fixed_water_and_swallow_sites() {
        let installed = singers_for("release-2c4e6706-r28/city").unwrap();
        let other = singers_for("another/city").unwrap();
        assert_eq!(other.len() + 3, installed.len());
        for singer in installed {
            let present = other.iter().any(|s| s.name == singer.name);
            assert_eq!(
                present,
                !matches!(singer.name.as_str(), "brook" | "waterfall" | "swallow")
            );
        }
    }

    #[test]
    fn a_cell_holds_only_one_site_of_a_kind() {
        let singers = load_singers().unwrap();
        let kind = singers.iter().position(|s| s.name == "blackbird").unwrap();
        let trees = [-1., 1., 9., 45.].map(|x| Plant {
            species: "cypress",
            foot: Point([x, 2., 0.]),
            height: 10.,
        });
        let perches = Perches::of(trees, &singers);
        assert_eq!(
            perches
                .near(kind, Point::default(), 30.)
                .collect::<Vec<_>>(),
            [Point([-1., 10., 0.]), Point([1., 10., 0.])]
        );
    }
}
