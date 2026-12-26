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
use gt_camera::OrbitView;
use serde::Deserialize;

use self::{
    climate::{air, solar_hour},
    perches::{Perches, Plant, Point},
    players::{Listening, View},
    singers::{Activity, Perch, Singer},
    timetable::Timetable,
};
use super::{
    HomeGame, HomeLook, HomeMode, HomeScene, HomeSystems, TableLight,
    art::{
        city,
        gardens::{GardenDecoration, InHouse},
        storm::Storm,
    },
    driver::{HomeEventMsg, HomeSpeed},
    light::daylight_pm,
};
use crate::{AppState, args::Flags, scene::HomeCover};

pub(crate) const NATURE: &str = "nature";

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
    reach_m: f32,
    volume_db: f32,
    perch: Perch,
    activity: Activity,
}

impl From<Entry> for Singer {
    fn from(entry: Entry) -> Self {
        let clips = entry
            .clips
            .into_iter()
            .flat_map(|(name, count)| (1..=count).map(move |n| format!("{name}-{n}")))
            .collect();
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
    cameras: Query<'w, 's, (&'static OrbitView, &'static Transform), With<HomeScene>>,
}

impl CityView<'_, '_> {
    fn current(self) -> Option<View> {
        let mode = *self.mode;
        if !self.covers.is_empty() || !city::shows(self.city, Some(self.mode)) {
            return None;
        }
        let game = self.game.as_deref()?;
        let (orbit, camera) = self.cameras.single().ok()?;
        let focus = Vec3::from(orbit.focus());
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
            distance: camera.translation.distance(focus),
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
    roots: Query<'w, 's, &'static Visibility>,
}

impl Gardens<'_, '_> {
    fn root(&self) -> Option<Entity> {
        let root = self
            .plants
            .iter()
            .find_map(|(_, _, _, cell)| self.cells.get(cell.parent()).ok().map(ChildOf::parent))?;
        (self.roots.get(root).ok()? != &Visibility::Hidden).then_some(root)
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
    mut planted: Local<Option<Entity>>,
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
    if root != *planted {
        *planted = root;
        listening.gardens = root.is_some();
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
        .join("release-2c4e6706-r12/gardens");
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
mod tests {
    use super::*;

    #[test]
    fn preview_lights_choose_noon_dawn_and_night() {
        for (light, tick) in [(60, 120), (30, 30), (200, 200)] {
            assert_eq!(preview_tick(daylight_pm(light)), tick);
        }
    }

    #[test]
    fn only_r12_uses_the_fixed_water_and_swallow_sites() {
        let r12 = singers_for("release-2c4e6706-r12/city").unwrap();
        let other = singers_for("another/city").unwrap();
        assert_eq!(other.len() + 3, r12.len());
        for singer in r12 {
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
