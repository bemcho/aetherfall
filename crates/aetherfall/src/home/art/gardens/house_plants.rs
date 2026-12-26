//! The plants inside a built greenhouse: the gardens' own meshes, materials and wind, at the places
//! that the house lists.
//!
//! - **When.** While the house itself stands and the gardens do. With the gardens Off, or the grey
//!   box in the house's place, there are none.
//! - **Where.** They hang under the gardens' root as chunks of their own, so distance forms, culling
//!   and shadows near the camera are the gardens'. A root planted anew takes them along, and they are
//!   planted again under the next.
//! - **The release is only read.** None of its plants, counts or sums changes. A house's plant has no
//!   far shape and no traced shadow, which belong to the release's own plants.
//! - **`gt_*`.** None fits, as for the gardens (`gardens.rs`).

use bevy::{ecs::system::SystemParam, prelude::*};

use super::{
    GardenState, ReleaseCheck,
    layout::{GardenRelease, PerTier, Plant},
    plant_the_gardens,
    planting::{GardenRoot, GardenSpecies, Ranging, chunk_plans_of, spawn_chunk},
    tiers::ViewLines,
};
use crate::{
    AppState,
    home::{
        HomeSystems,
        art::{
            city::CityRoot,
            greenhouse::{HousePlant, HousePlants, StandingHouse},
        },
    },
};

/// On a chunk of a house's plants: the place of that house.
#[derive(Component)]
struct InHouse(Vec3);

pub(super) fn add(app: &mut App) {
    app.init_resource::<HousePlants>().add_systems(
        Update,
        plant_the_houses
            .after(plant_the_gardens)
            // In the frame in which a house comes or goes, its plants do.
            .after(HomeSystems::Sync)
            .run_if(in_state(AppState::Home)),
    );
}

/// The gardens that the houses' plants join.
#[derive(SystemParam)]
struct Gardens<'w, 's> {
    state: Res<'w, GardenState>,
    species: Res<'w, GardenSpecies>,
    lines: Res<'w, ViewLines>,
    roots: Query<'w, 's, (Entity, &'static GardenRoot)>,
    /// The city's root has no parent, so this is its place in the world, from its first frame on.
    cities: Query<'w, 's, &'static Transform, With<CityRoot>>,
}

fn plant_the_houses(
    mut commands: Commands,
    list: Res<HousePlants>,
    houses: Query<&StandingHouse>,
    chunks: Query<(Entity, &InHouse)>,
    gardens: Gardens,
) {
    for (chunk, inside) in &chunks {
        if !houses.iter().any(|house| house.0 == inside.0) {
            commands.entity(chunk).despawn();
        }
    }
    let (ReleaseCheck::Ready(release), Ok((root, garden)), Ok(city)) = (
        &gardens.state.release,
        gardens.roots.single(),
        gardens.cities.single(),
    ) else {
        return;
    };
    let ranging = Ranging::new(release, garden.choice, *gardens.lines, &garden.close);
    for house in &houses {
        if chunks.iter().any(|(_, inside)| inside.0 == house.0) {
            continue;
        }
        let plants = plants_at(house.0 - city.translation, &list.0, release);
        for chunk in chunk_plans_of(&plants, release, ranging) {
            let chunk = spawn_chunk(&mut commands, root, chunk, &gardens.species);
            commands.entity(chunk).insert(InHouse(house.0));
        }
    }
}

/// The plants of a house on the Plot whose middle is `plot`, in the gardens' metres. A species that
/// the gardens lack is left out.
fn plants_at(plot: Vec3, list: &[HousePlant], release: &GardenRelease) -> Vec<Plant> {
    list.iter()
        .enumerate()
        .filter_map(|(number, listed)| {
            let plant = plant_at(plot, number, listed, release);
            if plant.is_none() {
                warn_once!(
                    "Home: the gardens have no {} for the greenhouse, which stands without",
                    listed.species
                );
            }
            plant
        })
        .collect()
}

fn plant_at(
    plot: Vec3,
    number: usize,
    listed: &HousePlant,
    release: &GardenRelease,
) -> Option<Plant> {
    let mesh = &release.species.get(&listed.species)?.detail;
    let scale = listed.height_m / mesh.height;
    let root = plot + Vec3::new(listed.east_m, listed.up_m, listed.south_m);
    Some(Plant {
        id: format!("house-{number}"),
        species: listed.species.clone(),
        east: root.x,
        south: root.z,
        yaw: listed.yaw,
        height: listed.height_m,
        radius: mesh.radius * scale,
        elevation: in_every_tier(root.y),
        scale: in_every_tier([scale; 2]),
        far: None,
        shadow_m: None,
    })
}

fn in_every_tier<T: Copy>(value: T) -> PerTier<T> {
    PerTier {
        close: Some(value),
        detail: value,
        distance: value,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{
        super::{
            GardenChoice,
            layout::fixtures,
            planting::GardenDecoration,
            swap_tests::{
                HeldReader, Source, choose, city_with_gardens, fit, release_with_models, run_until,
            },
            tests::{INFILL_COVER, count},
        },
        *,
    };
    use crate::tests::Scratch;

    const PLOT: Vec3 = Vec3::new(100.0, 30.0, 40.0);

    fn a_plant_of(species: &str) -> HousePlant {
        HousePlant {
            species: species.to_owned(),
            east_m: 3.0,
            up_m: 0.5,
            south_m: -2.0,
            height_m: 2.0,
            yaw: 1.5,
        }
    }

    /// The fitted gardens of a made-up city, in which every house has one cypress and one plant
    /// that the gardens lack. The reader serves their files for as long as it is held.
    fn city_whose_houses_have_a_cypress(scratch: &Scratch) -> (App, HeldReader) {
        let folder = release_with_models(scratch, &[INFILL_COVER]);
        let (mut app, reader) = city_with_gardens(&folder, Source::default());
        add(&mut app);
        fit(&mut app);
        app.insert_resource(HousePlants(vec![
            a_plant_of("cypress"),
            a_plant_of("triffid"),
        ]));
        (app, reader)
    }

    fn stand_a_house(app: &mut App, plot: Vec3) -> Entity {
        let house = app.world_mut().spawn(StandingHouse(plot)).id();
        app.update();
        house
    }

    /// The names of the meshes of the plants in houses.
    fn planted_in_houses(app: &mut App) -> Vec<String> {
        let world = app.world_mut();
        let chunks: BTreeSet<Entity> = world
            .query_filtered::<Entity, With<InHouse>>()
            .iter(world)
            .collect();
        let mut names: Vec<String> = world
            .query::<(&GardenDecoration, &ChildOf)>()
            .iter(world)
            .filter(|(_, chunk)| chunks.contains(&chunk.parent()))
            .map(|(plant, _)| plant.0.clone())
            .collect();
        names.sort();
        names
    }

    const BOTH_FORMS: [&str; 2] = ["house-0 detail", "house-0 distance"];

    #[test]
    fn a_house_has_its_plants_while_it_stands_and_the_gardens_keep_theirs() {
        let scratch = Scratch::new("house-plants-stand");
        let (mut app, _reader) = city_whose_houses_have_a_cypress(&scratch);
        let of_the_gardens = count::<GardenDecoration>(&mut app);

        let house = stand_a_house(&mut app, PLOT);
        assert_eq!(planted_in_houses(&mut app), BOTH_FORMS);
        app.update();
        assert_eq!(planted_in_houses(&mut app), BOTH_FORMS, "planted once");

        app.world_mut().entity_mut(house).despawn();
        app.update();
        assert_eq!(count::<InHouse>(&mut app), 0);
        assert_eq!(count::<GardenDecoration>(&mut app), of_the_gardens);
    }

    #[test]
    fn a_plant_stands_at_its_place_in_the_house_and_as_high_as_it_is_listed() {
        let scratch = Scratch::new("house-plants-place");
        let (mut app, _reader) = city_whose_houses_have_a_cypress(&scratch);
        stand_a_house(&mut app, PLOT);

        let world = app.world_mut();
        let (stands, chunk) = world
            .query::<(&GardenDecoration, &Transform, &ChildOf)>()
            .iter(world)
            .find(|(plant, ..)| plant.0 == BOTH_FORMS[0])
            .map(|(_, stands, chunk)| (*stands, chunk.parent()))
            .expect("the cypress of the house");
        let city = world
            .query_filtered::<&Transform, With<CityRoot>>()
            .single(world)
            .expect("the city's root")
            .translation;
        let middle = world.get::<Transform>(chunk).expect("a place").translation;
        let root = city + middle + stands.translation;
        let listed = PLOT + Vec3::new(3.0, 0.5, -2.0);
        assert!(root.abs_diff_eq(listed, 1e-3), "{root}");
        let height = stands.scale.y * fixtures::MESH_HEIGHT;
        assert!((height - 2.0).abs() < 1e-3, "{height}");
    }

    #[test]
    fn gardens_planted_anew_have_the_houses_plants_again_and_gardens_off_none() {
        let scratch = Scratch::new("house-plants-anew");
        let (mut app, _reader) = city_whose_houses_have_a_cypress(&scratch);
        stand_a_house(&mut app, PLOT);

        choose(&mut app, GardenChoice::Low);
        run_until(&mut app, "the planting at Low", |app| {
            planted_in_houses(app) == ["house-0 distance"]
        });

        choose(&mut app, GardenChoice::Off);
        run_until(&mut app, "the end of the gardens", |app| {
            count::<GardenRoot>(app) == 0
        });
        assert_eq!(planted_in_houses(&mut app), Vec::<String>::new());
    }

    #[test]
    fn each_house_has_plants_of_its_own() {
        let scratch = Scratch::new("house-plants-two");
        let (mut app, _reader) = city_whose_houses_have_a_cypress(&scratch);
        stand_a_house(&mut app, PLOT);
        stand_a_house(&mut app, PLOT + Vec3::X * 60.0);
        assert_eq!(planted_in_houses(&mut app).len(), 2 * BOTH_FORMS.len());
        assert_eq!(count::<InHouse>(&mut app), 2);
    }
}
