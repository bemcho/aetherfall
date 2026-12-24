//! What throws shadows into a kept map, and with that whether it stands in this picture.

use bevy::{
    camera::visibility::{CascadesVisibleEntities, VisibilityRange},
    prelude::*,
};

use super::{FIRST_KEPT, FarMaps, Redraw, Redraws, SunAndView};
use crate::home::art::{
    city::{NewCity, ready},
    gardens::GardenDecoration,
};

/// A drawing at once needs at least so many plants come and gone together. With a few in a square,
/// one at the end of its shadow's reach is already most of them, and a slow look along a garden's
/// edge would draw the map in picture after picture. So few missing or left over wait for its turn.
const LEAST_PLANTS_CHANGED: usize = 8;

type Kinds<'w, 's> = Query<
    'w,
    's,
    (
        &'static GlobalTransform,
        Has<VisibilityRange>,
        Has<GardenDecoration>,
    ),
>;

/// What throws shadows into a kept map, from Bevy's own list for its whole square.
///
/// The camera changes that list all the time: plants come and go at the end of their shadows'
/// reach and change their models, and so do lanterns. So there are three kinds.
///
/// It cannot see what changes in its place: a thing that moves, another material, or another mesh on
/// the same entity. Nor what was listed but not ready when the map was drawn: a material, a texture
/// or a pipeline still on its way. Nor does it tell a few plants that come or go from a flight. All
/// of that waits for the map's turn, at most eight pictures.
#[derive(Default)]
pub(super) struct Throwers {
    /// Each of them counts.
    steady: Vec<Entity>,
    /// Where things with levels by distance stand. One level hands over to the next in its place,
    /// so the places stay the same while the camera moves.
    levelled_at: Vec<[u32; 3]>,
    /// Bevy lists them in order.
    plants: Vec<Entity>,
}

impl Throwers {
    fn of(casters: &[Entity], kinds: &Kinds) -> Self {
        let mut throwers = Self::default();
        for &caster in casters {
            match kinds.get(caster) {
                Ok((.., true)) => throwers.plants.push(caster),
                Ok((stands, true, false)) => {
                    let place = stands.translation().to_array().map(f32::to_bits);
                    throwers.levelled_at.push(place);
                }
                _ => throwers.steady.push(caster),
            }
        }
        throwers.levelled_at.sort_unstable();
        throwers.levelled_at.dedup();
        throwers
    }

    fn differ_from(&self, drawn: &Self) -> bool {
        self.steady != drawn.steady
            || self.levelled_at != drawn.levelled_at
            || self.plants_are_others_than(drawn)
    }

    /// Whether most plants are others, and not only a few. A setting plants all of them anew in one
    /// step, while a flight changes a few in each picture and never most before the map's next turn.
    fn plants_are_others_than(&self, drawn: &Self) -> bool {
        let shared = self
            .plants
            .iter()
            .filter(|plant| drawn.plants.binary_search(plant).is_ok())
            .count();
        let changed = self.plants.len() + drawn.plants.len() - 2 * shared;
        changed >= LEAST_PLANTS_CHANGED && 2 * shared < self.plants.len().max(drawn.plants.len())
    }
}

/// Comes before anyone changes Bevy's lists for the picture. Only a test's app has no meshes: this is
/// skipped there, and no map stands.
pub(super) fn decide_which_maps_stand(
    city: Option<Res<NewCity>>,
    redraws: Res<Redraws>,
    mut far: ResMut<FarMaps>,
    suns: Query<&CascadesVisibleEntities>,
    kinds: Kinds,
    If(mut meshes): If<MessageReader<AssetEvent<Mesh>>>,
) {
    far.count_the_picture(ready(city));
    let new_mesh = meshes
        .read()
        .any(|event| {
            matches!(
                event,
                AssetEvent::Added { .. } | AssetEvent::Modified { .. }
            )
        })
        .then_some(Redraw::Mesh);
    meshes.clear();

    // Bevy has no list for a sun that is hidden, and draws no map for it.
    let lists = far.drawn_for.and_then(|SunAndView { sun, view }| {
        let lists = suns.get(sun).ok()?;
        lists.entities.get(&view)
    });
    let Some(lists) = lists else {
        far.let_go();
        return;
    };
    let routine = far.routine();
    let far_lists = lists.iter().skip(FIRST_KEPT);
    for (kept, (map, list)) in far.maps.iter_mut().zip(far_lists).enumerate() {
        let throwers = Throwers::of(&list.entities, &kinds);
        let others_throw = throwers
            .differ_from(&map.thrown_by)
            .then_some(Redraw::Throwers);
        let why = map
            .laid_anew
            .or(new_mesh)
            .or(others_throw)
            .or(routine[kept]);
        map.stands = why.is_none();
        if let Some(why) = why {
            redraws.count(kept, why);
            map.thrown_by = throwers;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::{
            FIRST_PICTURES, PICTURES_A_ROUND,
            tests::{BOTH, NOTHING, Scene, both},
        },
        *,
    };
    use crate::AppState;

    #[test]
    fn a_building_that_comes_goes_or_is_hidden_draws_both() {
        let mut scene = Scene::at_rest();
        let first = scene.stand(());
        let second = scene.stand(());
        assert_eq!(scene.picture(), both(Redraw::Throwers));
        scene.give(first, InheritedVisibility::HIDDEN);
        assert_eq!(scene.picture(), both(Redraw::Throwers));
        scene.remove(second);
        assert_eq!(scene.picture(), both(Redraw::Throwers));
    }

    #[test]
    fn a_mesh_that_finishes_loading_draws_both() {
        let mut scene = Scene::at_rest();
        let mut meshes = scene.app.world_mut().resource_mut::<Assets<Mesh>>();
        let _loaded = meshes.add(Cuboid::default());
        assert_eq!(scene.picture(), both(Redraw::Mesh));
        assert_eq!(scene.picture(), NOTHING);
    }

    #[test]
    fn plants_that_a_setting_plants_anew_or_takes_away_draw_both() {
        let mut scene = Scene::at_rest();
        let mut plants: Vec<Entity> = (0..40).map(|_| scene.plant()).collect();
        assert_eq!(scene.picture(), both(Redraw::Throwers));
        for plant in &mut plants {
            scene.remove(*plant);
            *plant = scene.plant();
        }
        assert_eq!(scene.picture(), both(Redraw::Throwers));
        for plant in plants {
            scene.remove(plant);
        }
        assert_eq!(scene.picture(), both(Redraw::Throwers));
    }

    /// The one of two that goes first is not most of them. The second is all that the maps were
    /// drawn with, and still too few.
    #[test]
    fn one_plant_of_two_that_goes_waits_for_the_maps_turn() {
        let mut scene = Scene::at_rest();
        let plants = [scene.plant(), scene.plant()];
        // Both maps have their turn, and with it the two plants.
        for _ in 0..PICTURES_A_ROUND {
            scene.picture();
        }
        for plant in plants {
            scene.remove(plant);
            assert!(scene.picture().iter().all(|&(_, why)| why == Redraw::Turn));
        }
    }

    #[test]
    fn as_many_plants_as_the_least_that_come_or_go_draw_both() {
        let mut scene = Scene::at_rest();
        let plants: Vec<Entity> = (0..LEAST_PLANTS_CHANGED).map(|_| scene.plant()).collect();
        assert_eq!(scene.picture(), both(Redraw::Throwers));
        for plant in plants {
            scene.remove(plant);
        }
        assert_eq!(scene.picture(), both(Redraw::Throwers));
    }

    #[test]
    fn plants_that_change_their_model_in_a_flight_wait_for_the_maps_turn() {
        let mut scene = Scene::at_rest();
        let plants: Vec<Entity> = (0..40).map(|_| scene.plant()).collect();
        scene.picture();
        for plant in plants {
            scene.remove(plant);
            scene.plant();
            assert!(scene.picture().iter().all(|&(_, why)| why == Redraw::Turn));
        }
    }

    #[test]
    fn a_lantern_that_changes_its_level_draws_nothing_and_one_that_goes_draws_both() {
        let mut scene = Scene::at_rest();
        let near = scene.stand(VisibilityRange::abrupt(0.0, 45.0));
        assert_eq!(scene.picture(), both(Redraw::Throwers));
        scene.remove(near);
        // This level is made of two meshes.
        let far = [(); 2].map(|()| scene.stand(VisibilityRange::abrupt(45.0, f32::MAX)));
        assert_eq!(scene.picture(), NOTHING);
        far.into_iter().for_each(|mesh| scene.remove(mesh));
        assert_eq!(scene.picture(), both(Redraw::Throwers));
    }

    #[test]
    fn over_eighty_still_pictures_each_map_is_drawn_ten_times_and_never_both() {
        let mut scene = Scene::at_rest();
        let mut drawn = Vec::new();
        for _ in 0..80 {
            let picture = scene.picture();
            assert!(picture.len() <= 1, "{picture:?}");
            drawn.extend(picture);
        }
        for map in BOTH {
            let turns = drawn.iter().filter(|&&turn| turn == (map, Redraw::Turn));
            assert_eq!(turns.count(), 10, "map {map}");
        }
        assert_eq!(drawn.len(), 20);
    }

    #[test]
    fn while_the_city_arrives_and_a_little_after_both_are_drawn_in_every_picture() {
        let mut scene = Scene::in_state(AppState::Home);
        scene.app.insert_resource(NewCity::awaiting());
        assert_eq!(scene.picture(), both(Redraw::NothingStood));
        for _ in 0..3 * PICTURES_A_ROUND {
            assert_eq!(scene.picture(), both(Redraw::Arriving));
        }
        scene.app.insert_resource(NewCity::showing());
        for _ in 0..FIRST_PICTURES {
            assert_eq!(scene.picture(), both(Redraw::Arriving));
        }
        assert_eq!(scene.picture(), NOTHING);
    }

    /// Without an order the lists may still be read at the right time by chance, so the schedule
    /// itself is asked.
    #[test]
    fn the_lists_are_read_after_bevy_has_made_them() {
        let scene = Scene::at_rest();
        let world = scene.app.world();
        let lists = world
            .component_id::<CascadesVisibleEntities>()
            .expect("the lists are registered");
        let unordered = world
            .resource::<Schedules>()
            .get(PostUpdate)
            .expect("the schedule")
            .graph()
            .conflicting_systems()
            .iter()
            .any(|(.., over)| over.contains(&lists));
        assert!(!unordered, "nothing orders two systems that use the lists");
    }
}
