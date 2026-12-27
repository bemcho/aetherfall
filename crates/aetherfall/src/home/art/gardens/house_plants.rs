//! The plants inside a built greenhouse: the gardens' own meshes, materials and wind, at the places
//! that the house lists.
//!
//! - **When.** While the house itself stands and the gardens do. With the gardens Off, or the grey
//!   box in the house's place, there are none.
//! - **Where.** They hang under the gardens' root as chunks of their own, so distance forms, culling
//!   and shadows near the camera are the gardens'. A root planted anew takes them along, and they are
//!   planted again under the next.
//! - **All or none.** A house with a plant that the gardens lack stands without plants. Each time it
//!   would be planted, one line in the log names every missing kind.
//! - **The release is only read.** None of its plants, counts or sums changes. A house's plant has no
//!   far shape and no traced shadow, which belong to the release's own plants.
//! - **`gt_*`.** None fits, as for the gardens (`gardens.rs`).

use std::collections::BTreeSet;

use bevy::{ecs::system::SystemParam, prelude::*};

use super::{
    GardenState, ReleaseCheck,
    layout::{GardenRelease, PerTier, Plant, SpeciesBounds},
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
pub(in crate::home) struct InHouse(pub(in crate::home) Vec3);

/// On the gardens' root: the places of the houses whose plants were set under it, or refused.
#[derive(Component)]
struct HousesSeen(Vec<Vec3>);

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
    roots: Query<'w, 's, (Entity, &'static GardenRoot, Option<&'static HousesSeen>)>,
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
    let (ReleaseCheck::Ready(release), Ok((root, garden, seen)), Ok(city)) = (
        &gardens.state.release,
        gardens.roots.single(),
        gardens.cities.single(),
    ) else {
        return;
    };
    let seen = seen.map_or(&[][..], |seen| seen.0.as_slice());
    if houses.iter().map(|house| house.0).eq(seen.iter().copied()) {
        return;
    }
    let now = HousesSeen(houses.iter().map(|house| house.0).collect());
    let ranging = Ranging::new(release, garden.choice, *gardens.lines, &garden.close);
    let meshes = std::cell::LazyCell::new(|| gardens.species.for_planting());
    for plot in now.0.iter().filter(|plot| !seen.contains(plot)) {
        let plants = match plants_at(plot - city.translation, &list.0, release) {
            Ok(plants) => plants,
            Err(MissingSpecies(names)) => {
                warn!(
                    "Home: the greenhouse stands without its plants: the gardens have no {}",
                    names.join(", ")
                );
                continue;
            }
        };
        for chunk in chunk_plans_of(&plants, release, ranging) {
            let chunk = spawn_chunk(&mut commands, root, chunk, &meshes);
            commands.entity(chunk).insert(InHouse(*plot));
        }
    }
    commands.entity(root).insert(now);
}

/// The listed species that the gardens lack, each once.
#[derive(Debug, PartialEq)]
struct MissingSpecies(Vec<String>);

/// The plants of a house on the Plot whose middle is `plot`, in the gardens' metres.
fn plants_at(
    plot: Vec3,
    list: &[HousePlant],
    release: &GardenRelease,
) -> Result<Vec<Plant>, MissingSpecies> {
    let mut plants = Vec::with_capacity(list.len());
    let mut missing = BTreeSet::new();
    for (number, listed) in list.iter().enumerate() {
        match release.species.get(&listed.species) {
            Some(forms) => plants.push(plant_at(plot, number, listed, forms)),
            None => {
                missing.insert(listed.species.clone());
            }
        }
    }
    if missing.is_empty() {
        Ok(plants)
    } else {
        Err(MissingSpecies(missing.into_iter().collect()))
    }
}

/// The plant as high as it is listed and as wide as its detail form is at that height. Each of its
/// `forms` has a scale of its own, so that the plant keeps its size where they change.
fn plant_at(
    plot: Vec3,
    number: usize,
    listed: &HousePlant,
    forms: &PerTier<SpeciesBounds>,
) -> Plant {
    let radius = forms.detail.radius * listed.height_m / forms.detail.height;
    let scale = |form: SpeciesBounds| [radius / form.radius, listed.height_m / form.height];
    let root = plot + Vec3::new(listed.east_m, listed.up_m, listed.south_m);
    Plant {
        id: format!("house-{number}"),
        species: listed.species.clone(),
        east: root.x,
        south: root.z,
        yaw: listed.yaw,
        height: listed.height_m,
        radius,
        elevation: in_every_tier(forms, |_| root.y),
        scale: in_every_tier(forms, scale),
        far: None,
        shadow_m: None,
    }
}

/// `value` of each of the `forms` that the species has.
fn in_every_tier<T>(
    forms: &PerTier<SpeciesBounds>,
    value: impl Fn(SpeciesBounds) -> T,
) -> PerTier<T> {
    PerTier {
        close: forms.close.map(&value),
        detail: value(forms.detail),
        distance: value(forms.distance),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::{
            GardenChoice,
            layout::{Tier, fixtures},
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

    /// The fitted gardens of a made-up city, in which every house has one cypress. The reader serves
    /// their files for as long as it is held.
    fn city_whose_houses_have_a_cypress(scratch: &Scratch) -> (App, HeldReader) {
        let folder = release_with_models(scratch, &[INFILL_COVER]);
        let (mut app, reader) = city_with_gardens(&folder, Source::default());
        add(&mut app);
        fit(&mut app);
        app.insert_resource(HousePlants(vec![a_plant_of("cypress")]));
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
        let last_plan = |app: &mut App| {
            let world = app.world_mut();
            world
                .query::<Ref<HousesSeen>>()
                .single(world)
                .unwrap()
                .last_changed()
        };
        let written = last_plan(&mut app);
        app.update();
        assert_eq!(last_plan(&mut app), written);
        assert_eq!(planted_in_houses(&mut app), BOTH_FORMS, "planted once");

        app.world_mut().entity_mut(house).despawn();
        app.update();
        assert_eq!(count::<InHouse>(&mut app), 0);
        assert_eq!(count::<GardenDecoration>(&mut app), of_the_gardens);
    }

    #[test]
    fn a_house_that_leaves_and_stands_again_under_the_same_gardens_has_its_plants_again() {
        let scratch = Scratch::new("house-plants-return");
        let (mut app, _reader) = city_whose_houses_have_a_cypress(&scratch);
        let house = stand_a_house(&mut app, PLOT);
        app.world_mut().entity_mut(house).despawn();
        app.update();
        assert_eq!(planted_in_houses(&mut app), Vec::<String>::new());

        stand_a_house(&mut app, PLOT);
        assert_eq!(planted_in_houses(&mut app), BOTH_FORMS);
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

        choose(&mut app, GardenChoice::High);
        run_until(&mut app, "the planting at High", |app| {
            planted_in_houses(app) == BOTH_FORMS
        });
    }

    #[test]
    fn a_house_with_plants_the_gardens_lack_has_none_and_each_missing_kind_is_named_once() {
        let scratch = Scratch::new("house-plants-lacking");
        let (mut app, _reader) = city_whose_houses_have_a_cypress(&scratch);
        let list = ["triffid", "cypress", "mandrake", "triffid"].map(a_plant_of);
        let ReleaseCheck::Ready(release) = &app.world().resource::<GardenState>().release else {
            panic!("the gardens are fitted");
        };
        assert_eq!(
            plants_at(PLOT, &list, release),
            Err(MissingSpecies(vec!["mandrake".into(), "triffid".into()]))
        );

        app.insert_resource(HousePlants(list.to_vec()));
        stand_a_house(&mut app, PLOT);
        assert_eq!(planted_in_houses(&mut app), Vec::<String>::new());
        let mut roots = app.world_mut().query::<&HousesSeen>();
        let seen = roots.single(app.world()).expect("the gardens' root");
        assert_eq!(seen.0, [PLOT], "and it is not planned again");
    }

    #[test]
    fn a_plant_keeps_its_size_in_every_form() {
        let bounds = |radius, height| SpeciesBounds {
            radius,
            base: 0.0,
            height,
        };
        let forms = PerTier {
            close: Some(bounds(0.4, 1.0)),
            detail: bounds(0.5, 1.0),
            distance: bounds(0.6, 0.8),
        };
        let plant = plant_at(PLOT, 0, &a_plant_of("cypress"), &forms);
        for tier in Tier::ALL {
            let form = forms.of(tier).expect("a form");
            let [across, up] = *plant.scale.of(tier).expect("a scale");
            assert!((form.height * up - 2.0).abs() < 1e-5, "{tier:?}");
            assert!((form.radius * across - 1.0).abs() < 1e-5, "{tier:?}");
        }
        assert_eq!(plant.radius, 1.0);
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
