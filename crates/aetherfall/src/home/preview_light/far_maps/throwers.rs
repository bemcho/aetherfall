//! What throws shadows into a kept map, and with that whether it stands in this picture.

use bevy::{
    camera::visibility::{CascadesVisibleEntities, VisibilityRange},
    prelude::*,
};

use super::{
    FIRST_KEPT, FarMap, FarMaps, Redraw, Redraws, SunAndView,
    unrest::{Sign, Signs},
};
use crate::home::art::{
    city::{NewCity, ready},
    gardens::GardenDecoration,
};

/// A drawing at once needs at least so many plants come and gone together. With a few in a square,
/// the end of their shadows' reach can take all of them, and a slow look along a garden's edge
/// would draw the map in picture after picture. So few missing or left over wait for its turn.
const LEAST_PLANTS_CHANGED: usize = 8;

type Kinds<'w, 's> = Query<
    'w,
    's,
    (
        Ref<'static, GlobalTransform>,
        &'static Mesh3d,
        Has<VisibilityRange>,
        Has<GardenDecoration>,
    ),
>;

/// What throws shadows into a kept map, from Bevy's own list for its whole square, and what will
/// be taken off that list.
///
/// The camera changes that list all the time: plants come and go at the end of their shadows'
/// reach and change their models, and so do lanterns. So there are three kinds.
///
/// No drawing at once for what changes in its place: a thing that moves, another material, or another
/// mesh on the same entity. Nor for what was listed but not ready when the map was drawn: a material, a texture
/// or a pipeline still on its way. Nor does it tell plants that come or go while others stay from
/// a flight. All of that waits for the map's turn, at most eight pictures, and `unrest.rs` sees to it
/// that the turns go on until then.
#[derive(Default, PartialEq)]
pub(super) struct Throwers {
    /// Each of them counts.
    steady: Vec<Entity>,
    /// Where things with levels by distance stand. One level hands over to the next in its place,
    /// so the places stay the same while the camera moves.
    levelled_at: Vec<[u32; 3]>,
    /// Bevy lists them in order.
    plants: Vec<Entity>,
    /// Of all of them, in Bevy's order. Compared for the turns alone. Bevy's own mark of a changed
    /// mesh would not do: it also marks a mesh whose material was written, as the flowing water's
    /// is in every picture.
    meshes: Vec<AssetId<Mesh>>,
    /// Whether the recorded sun shadows are in use. Then the plants that they hold whole are taken
    /// off Bevy's lists after these are read.
    without_the_recorded: bool,
}

impl Throwers {
    fn differ_from(&self, drawn: &Self) -> bool {
        self.steady != drawn.steady
            || self.levelled_at != drawn.levelled_at
            || self.plants_are_others_than(drawn)
    }

    /// Whether all plants are others, and not only a few. A setting plants all of them anew in one
    /// step. A quick flight exchanges most of them in a few pictures, but keeps some of them for
    /// eight, until the map's next turn.
    fn plants_are_others_than(&self, drawn: &Self) -> bool {
        let shares_one = self
            .plants
            .iter()
            .any(|plant| drawn.plants.binary_search(plant).is_ok());
        !shares_one && self.plants.len() + drawn.plants.len() >= LEAST_PLANTS_CHANGED
    }
}

#[cfg(test)]
impl Throwers {
    pub(super) fn plants(&self) -> &[Entity] {
        &self.plants
    }

    pub(super) fn has(&self, building: Entity) -> bool {
        self.steady.contains(&building)
    }
}

impl FarMap {
    /// Why the map is drawn in this very picture, if so.
    fn drawn_at_once(&self, new_mesh: Option<Redraw>) -> Option<Redraw> {
        let throwers = &self.picture.throwers;
        let record_came_or_went = (throwers.without_the_recorded
            != self.thrown_by.without_the_recorded)
            .then_some(Redraw::Record);
        self.drawn_anew
            .or(record_came_or_went)
            .or(new_mesh)
            .or_else(|| {
                throwers
                    .differ_from(&self.thrown_by)
                    .then_some(Redraw::Throwers)
            })
    }
}

/// What a picture has for one kept map.
#[derive(Default)]
pub(super) struct ForAMap {
    throwers: Throwers,
    /// Which of them are at another place than in the last picture, and where.
    moved: Vec<(Entity, Vec3)>,
}

impl ForAMap {
    fn read(&mut self, casters: &[Entity], kinds: &Kinds, signs: &Signs) {
        let throwers = &mut self.throwers;
        throwers.without_the_recorded = signs.shadows_are_recorded();
        throwers.steady.clear();
        throwers.levelled_at.clear();
        throwers.plants.clear();
        throwers.meshes.clear();
        throwers.meshes.reserve(casters.len());
        self.moved.clear();
        let known = casters.iter().filter_map(|&caster| {
            let kind = kinds.get(caster).ok()?;
            Some((caster, kind))
        });
        for (caster, (stands, mesh, has_levels, is_plant)) in known {
            let place = stands.translation();
            if stands.is_changed() {
                self.moved.push((caster, place));
            }
            throwers.meshes.push(mesh.id());
            if is_plant {
                throwers.plants.push(caster);
            } else if has_levels {
                throwers
                    .levelled_at
                    .push(place.to_array().map(f32::to_bits));
            } else {
                throwers.steady.push(caster);
            }
        }
        throwers.levelled_at.sort_unstable();
        throwers.levelled_at.dedup();
    }
}

impl FarMaps {
    /// The first sign that a kept map may show something wrongly, if there is any.
    fn sign_of_change(&self, count: usize, signs: &Signs) -> Option<Sign> {
        let maps = || self.maps.iter().take(count);
        if self.calm.last_eye() != signs.eye() {
            Some(Sign::Eye)
        } else if self.city_is_arriving() {
            Some(Sign::CityArrives)
        } else if maps().any(|map| map.drawn_anew.is_some()) {
            Some(Sign::DrawnAtOnce)
        } else if maps().any(|map| map.picture.throwers != map.thrown_by) {
            Some(Sign::OtherThrowers)
        } else if maps().any(|map| signs.one_moves_in_sight(&map.picture.moved)) {
            Some(Sign::OneMoves)
        } else {
            signs.renderer_waited().then_some(Sign::RendererWaits)
        }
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
    signs: Signs,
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
    let far_lists = lists.iter().skip(FIRST_KEPT);
    let count = far_lists.len();
    for (map, list) in far.maps.iter_mut().zip(far_lists) {
        map.picture.read(&list.entities, &kinds, &signs);
        map.drawn_anew = map.drawn_at_once(new_mesh);
    }
    let sign = far.sign_of_change(count, &signs);
    far.calm
        .count_the_picture(sign, signs.eye(), signs.picture_took());
    let routine = far.routine();
    for (kept, map) in far.maps.iter_mut().take(count).enumerate() {
        let why = map.drawn_anew.or(routine[kept]);
        map.stands = why.is_none();
        if let Some(why) = why {
            redraws.count(kept, why);
            std::mem::swap(&mut map.thrown_by, &mut map.picture.throwers);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::{
            FIRST_PICTURES, PICTURES_A_ROUND, PICTURES_AT_REST,
            tests::{FAR_EAST, NOTHING, Scene, assert_both_are_kept_once_at_rest, both, eye_on},
        },
        *,
    };
    use crate::{
        AppState,
        home::art::sun_record::{
            fixtures::{Pictures, put},
            recorded_light::fixtures::full_size_index,
        },
    };

    #[test]
    fn redraws_reuse_the_previous_lists_without_keeping_removed_casters() {
        let mut scene = Scene::at_rest();
        let mut building = scene.stand(());
        assert_eq!(scene.picture(), both(Redraw::Throwers));
        let first = scene.far_maps().maps[0].thrown_by.steady.as_ptr();
        for turn in 1..=2 {
            scene.remove(building);
            building = scene.stand(());
            assert_eq!(scene.picture(), both(Redraw::Throwers));
            for map in &scene.far_maps().maps {
                assert_eq!(map.thrown_by.steady, [building]);
                assert_eq!(map.thrown_by.meshes.len(), 1);
            }
            let map = &scene.far_maps().maps[0];
            let reused = if turn == 1 {
                &map.picture.throwers
            } else {
                &map.thrown_by
            };
            assert_eq!(reused.steady.as_ptr(), first);
        }
        assert_eq!(scene.picture_but_turns(), NOTHING);
        for map in &scene.far_maps().maps {
            assert!(map.picture.moved.is_empty());
        }
    }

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

    /// No plant stands here: Bevy's lists stay the same, as they do in the game.
    #[test]
    fn recorded_shadows_that_come_or_go_draw_both_once() {
        let mut scene = Scene::at_rest();
        scene.app.insert_resource(full_size_index());
        put(scene.app.world_mut(), Pictures::Nowhere);
        assert_eq!(scene.picture(), NOTHING, "read, but not in use yet");
        for pictures in [Pictures::OnTheDecal, Pictures::Nowhere] {
            put(scene.app.world_mut(), pictures);
            assert_eq!(scene.picture(), both(Redraw::Record), "{pictures:?}");
            assert_eq!(scene.picture_but_turns(), NOTHING, "{pictures:?}");
        }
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

    /// The one of two that goes first leaves the other shared. The second is all that the maps were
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
    fn a_flight_that_exchanges_most_plants_but_not_all_waits_for_the_maps_turn() {
        let mut scene = Scene::at_rest();
        let mut plants: Vec<Entity> = (0..40).map(|_| scene.plant()).collect();
        assert_eq!(scene.picture(), both(Redraw::Throwers));
        for plant in &mut plants[1..] {
            scene.remove(*plant);
            *plant = scene.plant();
        }
        assert_eq!(scene.picture_but_turns(), NOTHING);
    }

    #[test]
    fn many_plants_that_come_where_none_were_draw_both_once() {
        let mut scene = Scene::at_rest();
        for _ in 0..40 {
            scene.plant();
        }
        assert_eq!(scene.picture(), both(Redraw::Throwers));
        for _ in 0..PICTURES_A_ROUND {
            assert_eq!(scene.picture_but_turns(), NOTHING);
        }
    }

    /// One plant goes along and so is shared: by the plants alone the maps would wait for their
    /// turn. The kept map that the jump leaves is drawn with the new plants all the same.
    #[test]
    fn after_a_jump_of_the_view_the_map_is_drawn_with_the_plants_of_the_new_place() {
        let mut scene = Scene::at_rest();
        let old: Vec<Entity> = (0..40).map(|_| scene.plant()).collect();
        assert_eq!(scene.picture(), both(Redraw::Throwers));

        let jumped_to = GlobalTransform::from_translation(FAR_EAST);
        scene.look_from(eye_on(FAR_EAST));
        let mut new: Vec<Entity> = (1..40).map(|_| scene.plant()).collect();
        new.push(old[0]);
        for &plant in &new {
            scene.give(plant, jumped_to);
        }
        for &plant in &old[1..] {
            scene.remove(plant);
        }
        new.sort_unstable();

        for _ in 0..PICTURES_AT_REST {
            assert_eq!(scene.picture_but_turns(), [(2, Redraw::OnTheMove)]);
        }
        assert_eq!(scene.picture_but_turns(), [(2, Redraw::View)]);
        assert_eq!(scene.far_maps().maps[0].thrown_by.plants, new);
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

    /// At first they are Bevy's own, then both are kept and still drawn.
    #[test]
    fn while_the_city_arrives_and_a_little_after_both_are_drawn_in_every_picture() {
        let mut scene = Scene::in_state(AppState::Home);
        scene.app.insert_resource(NewCity::awaiting());
        assert_both_are_kept_once_at_rest(&mut scene, Redraw::NothingStood);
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
