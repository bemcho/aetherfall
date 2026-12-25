//! For how long the kept maps go on having their turns after something has changed.
//!
//! A map drawn at once can still miss something: a pipeline or a material that was on its way leaves
//! a hole in it, a plant's shadow takes most of a second to come in, and a few plants that come or go
//! do not draw it at all. The turns put that right, so they go on for a while after every change and
//! for as long as the renderer waits for anything. Then the maps rest.
//!
//! It does not see an opaque or a masked material that is changed in its place, nor the wind: a
//! shadow in a kept map stands still while the maps rest.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use bevy::{
    ecs::system::SystemParam, pbr::PendingShadowQueues, prelude::*,
    render::render_resource::PipelineCache,
};

use super::PICTURES_A_ROUND;
use crate::home::art::turning::Turning;

/// The turns go on for so many pictures after a change, so that each map has two.
pub(super) const PICTURES_TO_SETTLE: u32 = 2 * PICTURES_A_ROUND;
/// And at least for so long: a plant's shadow takes 0.7 s to come in or to go
/// (`gardens/casting.rs`).
const TIME_TO_SETTLE: Duration = Duration::from_secs(1);
/// A part of the city that turns farther from the eye than this does not keep the maps from resting.
/// Nearer, its shadow is seen to turn.
const NEAR_A_TURNING_PART_M: f32 = 200.0;

/// Whether the last picture left out anything that was not ready, told by the render world.
#[derive(Resource, Clone, Default)]
pub(super) struct Backlog(Arc<AtomicBool>);

impl Backlog {
    pub(super) fn set(&self, waits: bool) {
        self.0.store(waits, Ordering::Relaxed);
    }

    fn waits(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Comes when the picture is drawn: what still waits then is missing in it.
pub(super) fn tell_of_the_backlog(
    backlog: Res<Backlog>,
    casters: Res<PendingShadowQueues>,
    pipelines: Res<PipelineCache>,
) {
    let casters_wait = casters
        .values()
        .any(|waiting| !waiting.current_frame.is_empty());
    backlog.set(casters_wait || pipelines.waiting_pipelines().next().is_some());
}

/// How long nothing has changed.
#[derive(Default)]
pub(super) struct Calm {
    pictures: u32,
    time: Duration,
    eye: Option<GlobalTransform>,
}

impl Calm {
    pub(super) fn count_the_picture(&mut self, changed: bool, took: Duration) {
        if changed {
            self.pictures = 0;
            self.time = Duration::ZERO;
        } else {
            self.pictures = self.pictures.saturating_add(1);
            self.time = self.time.saturating_add(took);
        }
    }

    pub(super) fn has_settled(&self) -> bool {
        self.pictures > PICTURES_TO_SETTLE && self.time > TIME_TO_SETTLE
    }

    /// Whether the eye is at another place or looks another way than when this was last asked.
    pub(super) fn eye_moved_to(&mut self, eye: Option<GlobalTransform>) -> bool {
        std::mem::replace(&mut self.eye, eye) != eye
    }
}

type ChangedInItsPlace = Or<(Changed<GlobalTransform>, Changed<Mesh3d>)>;

/// Where a picture shows that something changes though the casters are the same.
#[derive(SystemParam)]
pub(super) struct Signs<'w, 's> {
    time: Res<'w, Time<Real>>,
    backlog: Res<'w, Backlog>,
    eyes: Query<'w, 's, &'static GlobalTransform, With<Camera3d>>,
    changed: Query<'w, 's, &'static GlobalTransform, ChangedInItsPlace>,
    turning: Query<'w, 's, (), With<Turning>>,
    parents: Query<'w, 's, &'static ChildOf>,
}

impl Signs<'_, '_> {
    pub(super) fn picture_took(&self) -> Duration {
        self.time.delta()
    }

    pub(super) fn eye(&self) -> Option<GlobalTransform> {
        self.eyes.single().ok().copied()
    }

    pub(super) fn renderer_waits(&self) -> bool {
        self.backlog.waits()
    }

    /// Whether one of them has moved or has another mesh, but for what turns far from the eye.
    pub(super) fn one_changes_in_its_place(&self, casters: &[Entity]) -> bool {
        casters.iter().any(|&caster| {
            self.changed
                .get(caster)
                .is_ok_and(|stands| !(self.is_far_off(stands) && self.turns(caster)))
        })
    }

    fn is_far_off(&self, stands: &GlobalTransform) -> bool {
        self.eye().is_some_and(|eye| {
            eye.translation().distance(stands.translation()) > NEAR_A_TURNING_PART_M
        })
    }

    /// Whether it is a turning part of the city or hangs on one.
    fn turns(&self, caster: Entity) -> bool {
        std::iter::once(caster)
            .chain(self.parents.iter_ancestors(caster))
            .any(|part| self.turning.contains(part))
    }
}

#[cfg(test)]
mod tests {
    use bevy::camera::visibility::VisibilityRange;

    use super::{
        super::{
            Redraw,
            tests::{BOTH, MIDDLE, NOTHING, Scene, both, eye_on, eye_on_the_middle},
        },
        *,
    };

    fn assert_rests(scene: &mut Scene) {
        for picture in 0..3 * PICTURES_A_ROUND {
            assert_eq!(scene.picture(), NOTHING, "picture {picture}");
        }
    }

    /// How many turns each map has in so many pictures, in which it is not drawn for more.
    fn turns_in(scene: &mut Scene, pictures: u32) -> [usize; 2] {
        let mut drawn = Vec::new();
        for _ in 0..pictures {
            let picture = scene.picture();
            assert!(picture.len() <= 1, "never both: {picture:?}");
            drawn.extend(picture);
        }
        assert!(
            drawn.iter().all(|&(_, why)| why == Redraw::Turn),
            "{drawn:?}"
        );
        BOTH.map(|map| drawn.iter().filter(|&&(drawn, _)| drawn == map).count())
    }

    fn assert_each_has_turns_and_then_rests(scene: &mut Scene) {
        let turns = turns_in(scene, PICTURES_TO_SETTLE + PICTURES_A_ROUND);
        assert!(turns.iter().all(|&turns| turns >= 2), "{turns:?}");
        assert_rests(scene);
    }

    fn settled() -> Scene {
        let mut scene = Scene::at_rest();
        settle(&mut scene);
        scene
    }

    fn settle(scene: &mut Scene) {
        for _ in 0..PICTURES_TO_SETTLE + PICTURES_A_ROUND {
            scene.picture();
        }
        assert_rests(scene);
    }

    fn settled_with(caster: impl Bundle) -> (Scene, Entity) {
        let mut scene = Scene::at_rest();
        let caster = scene.stand(caster);
        assert_eq!(scene.picture(), both(Redraw::Throwers));
        settle(&mut scene);
        (scene, caster)
    }

    #[test]
    fn once_the_city_has_arrived_each_map_has_two_turns_and_then_rests() {
        let mut scene = Scene::at_rest();
        // The picture that showed the rest was the first of them.
        assert_eq!(turns_in(&mut scene, PICTURES_TO_SETTLE - 1), [2, 2]);
        assert_rests(&mut scene);
    }

    #[test]
    fn after_a_map_was_drawn_at_once_both_have_turns_again() {
        let mut scene = settled();
        scene.stand(());
        assert_eq!(scene.picture(), both(Redraw::Throwers));
        assert_each_has_turns_and_then_rests(&mut scene);
    }

    #[test]
    fn the_smallest_step_or_turn_of_the_eye_brings_the_turns_back() {
        let mut scene = settled();
        let mut eye = eye_on_the_middle();
        eye.translation.y += 0.001;
        scene.look_from(eye);
        assert_each_has_turns_and_then_rests(&mut scene);
        eye.rotate_y(0.000_1);
        scene.look_from(eye);
        assert_each_has_turns_and_then_rests(&mut scene);
    }

    #[test]
    fn a_few_plants_that_come_or_go_are_drawn_in_turn() {
        let mut scene = settled();
        let mut plants = [scene.plant(), scene.plant()];
        // Bevy lists them in the order of their numbers.
        plants.sort_unstable();
        assert_each_has_turns_and_then_rests(&mut scene);
        for map in &scene.far_maps().maps {
            assert_eq!(map.thrown_by.plants(), plants);
        }
        scene.remove(plants[0]);
        assert_each_has_turns_and_then_rests(&mut scene);
        for map in &scene.far_maps().maps {
            assert_eq!(map.thrown_by.plants(), [plants[1]]);
        }
    }

    #[test]
    fn a_thing_that_moves_or_has_another_mesh_brings_the_turns_back() {
        let (mut scene, building) = settled_with(());
        let aside = GlobalTransform::from_translation(MIDDLE + Vec3::X);
        scene.give(building, aside);
        assert_each_has_turns_and_then_rests(&mut scene);
        scene.give(building, Mesh3d(Handle::default()));
        assert_each_has_turns_and_then_rests(&mut scene);
    }

    #[test]
    fn a_level_that_moves_in_its_place_brings_the_turns_back() {
        let (mut scene, level) = settled_with(VisibilityRange::abrupt(0.0, 450.0));
        let turned = Transform::from_translation(MIDDLE).with_rotation(Quat::from_rotation_y(1.0));
        scene.give(level, GlobalTransform::from(turned));
        assert_each_has_turns_and_then_rests(&mut scene);
    }

    /// The turns of 80 pictures in which something at this place turns in each.
    fn turns_beside_a_wheel(at: Vec3, is_part_of_the_city: bool) -> [usize; 2] {
        let (mut scene, piece) = settled_with(());
        if is_part_of_the_city {
            // As in the city: the node turns and what is drawn hangs on it.
            let node = scene.app.world_mut().spawn(Turning::a_wheel()).id();
            scene.give(piece, ChildOf(node));
        }
        let mut place = Transform::from_translation(at);
        scene.give(piece, GlobalTransform::from(place));
        settle(&mut scene);
        let turns = (0..10).map(|_| {
            let mut turns = [0; 2];
            for _ in 0..PICTURES_A_ROUND {
                place.rotate_z(0.01);
                scene.give(piece, GlobalTransform::from(place));
                let [third, last] = turns_in(&mut scene, 1);
                turns = [turns[0] + third, turns[1] + last];
            }
            turns
        });
        let turns = turns.fold([0; 2], |all, turns| [all[0] + turns[0], all[1] + turns[1]]);
        // The last map holds the whole scene, so what is far off throws into it too.
        assert!(scene.far_maps().maps[1].thrown_by.has(piece));
        turns
    }

    #[test]
    fn a_wheel_near_the_eye_keeps_the_turns_and_one_far_off_does_not() {
        let far_off = MIDDLE + 300.0 * Vec3::X;
        assert_eq!(turns_beside_a_wheel(MIDDLE, true), [10, 10]);
        assert_eq!(turns_beside_a_wheel(far_off, true), [0, 0]);
        assert_eq!(turns_beside_a_wheel(far_off, false), [10, 10]);
    }

    #[test]
    fn while_the_renderer_waits_for_anything_the_turns_go_on() {
        let mut scene = settled();
        let backlog = scene.app.world().resource::<Backlog>().clone();
        backlog.set(true);
        assert_eq!(turns_in(&mut scene, 10 * PICTURES_A_ROUND), [10, 10]);
        backlog.set(false);
        assert_each_has_turns_and_then_rests(&mut scene);
    }

    /// A plant's shadow comes in by time and not by pictures.
    #[test]
    fn in_a_quick_game_the_turns_go_on_for_a_second() {
        let mut scene = settled();
        scene.each_picture_takes(Duration::from_millis(5));
        scene.look_from(eye_on(MIDDLE + 0.001 * Vec3::Y));
        assert_eq!(turns_in(&mut scene, 200), [25, 25]);
        turns_in(&mut scene, PICTURES_A_ROUND);
        assert_rests(&mut scene);
    }
}
