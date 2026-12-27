//! For how long the kept maps go on having their turns after something has changed.
//!
//! A map drawn at once can still miss something: a pipeline or a material that was on its way leaves
//! a hole in it, a plant's shadow takes most of a second to come in, and a few plants that come or go
//! do not draw it at all. The turns put that right, so they go on for a while after every change and
//! for as long as the renderer waits for anything. Then the maps rest.
//!
//! It does not see a material that is changed in its place, such as the flowing water's, nor the
//! wind: a shadow in a kept map stands still while the maps rest.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use bevy::{ecs::system::SystemParam, pbr::PendingShadowQueues, prelude::*};
use gt_gpu::PipelineBacklog;

use super::PICTURES_A_ROUND;
use crate::home::art::{sun_record::RecordInUse, turning::Turning};

/// The turns go on for so many pictures after a change, so that each map has two.
pub(super) const PICTURES_TO_SETTLE: u32 = 2 * PICTURES_A_ROUND;
/// And at least for so long: a plant's shadow takes 0.7 s to come in or to go
/// (`gardens/casting.rs`).
const TIME_TO_SETTLE: Duration = Duration::from_secs(1);
/// A part of the city that turns farther from the eye than this does not keep the maps from resting.
/// Nearer, its shadow is seen to turn.
const NEAR_A_TURNING_PART_M: f32 = 200.0;

/// Whether a picture left out a caster whose mesh or material was not ready, told by the render
/// world. The pipelines on their way are [`PipelineBacklog`]'s.
#[derive(Resource, Clone, Default)]
pub(super) struct WaitingCasters(Arc<AtomicBool>);

impl WaitingCasters {
    fn tell(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// Whether any waited since this was last asked. The render world may be a picture further, so
    /// what it told stands until it is read.
    fn take(&self) -> bool {
        self.0.swap(false, Ordering::Relaxed)
    }
}

/// Comes when the picture is drawn: what still waits then is missing in it.
pub(super) fn tell_of_waiting_casters(
    told: Res<WaitingCasters>,
    casters: Res<PendingShadowQueues>,
) {
    let one_waits = casters
        .values()
        .any(|waiting| !waiting.current_frame.is_empty());
    if one_waits {
        told.tell();
    }
}

/// What showed that a kept map may be wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Sign {
    /// It is at another place or looks another way.
    Eye,
    CityArrives,
    DrawnAtOnce,
    /// Casters or their meshes are others than those that were drawn.
    OtherThrowers,
    OneMoves,
    RendererWaits,
}

/// How long nothing has changed.
#[derive(Default)]
pub(super) struct Calm {
    pictures: u32,
    time: Duration,
    eye: Option<GlobalTransform>,
}

impl Calm {
    pub(super) fn count_the_picture(
        &mut self,
        sign: Option<Sign>,
        eye: Option<GlobalTransform>,
        took: Duration,
    ) {
        let had_settled = self.has_settled();
        if sign.is_some() {
            self.pictures = 0;
            self.time = Duration::ZERO;
        } else {
            self.pictures = self.pictures.saturating_add(1);
            self.time = self.time.saturating_add(took);
        }
        self.eye = eye;
        match sign {
            Some(sign) if had_settled => debug!("The far shadow maps wake: {sign:?}"),
            None if !had_settled && self.has_settled() => debug!("The far shadow maps rest"),
            _ => {}
        }
    }

    pub(super) fn has_settled(&self) -> bool {
        self.pictures > PICTURES_TO_SETTLE && self.time > TIME_TO_SETTLE
    }

    /// Where the eye was in the last picture.
    pub(super) fn last_eye(&self) -> Option<GlobalTransform> {
        self.eye
    }
}

/// Where a picture shows that something changes though the casters are the same.
#[derive(SystemParam)]
pub(super) struct Signs<'w, 's> {
    time: Res<'w, Time<Real>>,
    waiting_casters: Res<'w, WaitingCasters>,
    pipelines: Option<Res<'w, PipelineBacklog>>,
    eyes: Query<'w, 's, &'static GlobalTransform, With<Camera3d>>,
    turning: Query<'w, 's, (), With<Turning>>,
    parents: Query<'w, 's, &'static ChildOf>,
    record: RecordInUse<'w>,
}

impl Signs<'_, '_> {
    pub(super) fn picture_took(&self) -> Duration {
        self.time.delta()
    }

    pub(super) fn eye(&self) -> Option<GlobalTransform> {
        self.eyes.single().ok().copied()
    }

    pub(super) fn shadows_are_recorded(&self) -> bool {
        self.record.index().is_some()
    }

    /// Whether the renderer has waited for a caster or a pipeline since this was last asked.
    pub(super) fn renderer_waited(&self) -> bool {
        let caster_waited = self.waiting_casters.take();
        caster_waited
            || self
                .pipelines
                .as_ref()
                .is_some_and(|pipelines| pipelines.pending() > 0)
    }

    /// Whether any of those that moved is more than a part of the city that turns far from the eye.
    pub(super) fn one_moves_in_sight(&self, moved: &[(Entity, Vec3)]) -> bool {
        moved
            .iter()
            .any(|&(caster, place)| !(self.is_far_off(place) && self.turns(caster)))
    }

    fn is_far_off(&self, place: Vec3) -> bool {
        self.eye()
            .is_some_and(|eye| eye.translation().distance(place) > NEAR_A_TURNING_PART_M)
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
    use bevy::{
        app::SubApp,
        asset::{AssetMut, uuid_handle},
        camera::visibility::VisibilityRange,
        ecs::error::{FallbackErrorHandler, ignore},
        pbr::MaterialPlugin,
        render::{Render, RenderApp, view::RetainedViewEntity},
        shader::Shader,
    };

    use super::{
        super::{
            Redraw,
            tests::{BOTH, MIDDLE, NOTHING, Scene, both, eye_on, eye_on_the_middle},
        },
        *,
    };
    use crate::AppState;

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
        let other_mesh = uuid_handle!("7c1f3f0e-52a4-4c55-9d0e-0c5d6a4b1e01");
        scene.give(building, Mesh3d(other_mesh));
        assert_each_has_turns_and_then_rests(&mut scene);
    }

    /// Bevy marks the mesh as changed too, and the flowing water writes its material in every picture.
    #[test]
    fn a_material_that_is_written_in_every_picture_does_not_keep_the_maps_awake() {
        let mut scene = Scene::in_state(AppState::Home);
        scene
            .app
            .init_asset::<Shader>()
            .add_plugins(MaterialPlugin::<StandardMaterial>::default());
        let mut materials = scene.app.world_mut().resource_mut::<Assets<_>>();
        let material: Handle<StandardMaterial> = materials.add(StandardMaterial::default());
        let water = scene.stand(MeshMaterial3d(material.clone()));
        let seen = Arc::new(AtomicBool::new(false));
        let mesh_is_marked = seen.clone();
        scene
            .app
            .add_systems(Last, move |marked: Query<(), Changed<Mesh3d>>| {
                mesh_is_marked.store(marked.contains(water), Ordering::Relaxed);
            });
        let mut picture = || {
            let mut materials = scene.app.world_mut().resource_mut::<Assets<_>>();
            let mut material: AssetMut<StandardMaterial> =
                materials.get_mut(&material).expect("it was added");
            material.perceptual_roughness = 0.5;
            drop(material);
            scene.picture()
        };
        for _ in 0..4 * PICTURES_A_ROUND + PICTURES_TO_SETTLE {
            picture();
        }
        for _ in 0..3 * PICTURES_A_ROUND {
            assert_eq!(picture(), NOTHING);
            assert!(seen.load(Ordering::Relaxed), "Bevy marks the mesh");
        }
        assert!(scene.far_maps().maps[1].thrown_by.has(water));
    }

    #[test]
    fn a_level_that_moves_in_its_place_brings_the_turns_back() {
        let (mut scene, level) = settled_with(VisibilityRange::abrupt(0.0, 450.0));
        let turned = Transform::from_translation(MIDDLE).with_rotation(Quat::from_rotation_y(1.0));
        scene.give(level, GlobalTransform::from(turned));
        assert_each_has_turns_and_then_rests(&mut scene);
    }

    /// The turns of 80 pictures in which this piece turns in each.
    fn turns_while_it_turns(scene: &mut Scene, piece: Entity, at: Vec3) -> [usize; 2] {
        let mut place = Transform::from_translation(at);
        scene.give(piece, GlobalTransform::from(place));
        settle(scene);
        let mut all = [0; 2];
        for _ in 0..10 * PICTURES_A_ROUND {
            place.rotate_z(0.01);
            scene.give(piece, GlobalTransform::from(place));
            let [third, last] = turns_in(scene, 1);
            all = [all[0] + third, all[1] + last];
        }
        // The last map holds the whole scene, so what is far off throws into it too.
        assert!(scene.far_maps().maps[1].thrown_by.has(piece));
        all
    }

    fn turns_beside_a_wheel(at: Vec3) -> [usize; 2] {
        // As in the city: the node turns and what is drawn hangs on it.
        let (mut scene, rim) = settled_with(());
        let wheel = scene.app.world_mut().spawn(Turning::a_wheel()).id();
        scene.give(rim, ChildOf(wheel));
        turns_while_it_turns(&mut scene, rim, at)
    }

    const FAR_OFF: Vec3 = Vec3::new(300.0, MIDDLE.y, 0.0);

    #[test]
    fn a_wheel_near_the_eye_keeps_the_turns_and_one_far_off_does_not() {
        assert_eq!(turns_beside_a_wheel(MIDDLE), [10, 10]);
        assert_eq!(turns_beside_a_wheel(FAR_OFF), [0, 0]);
    }

    #[test]
    fn whatever_else_moves_far_off_keeps_the_turns() {
        let (mut scene, piece) = settled_with(());
        assert_eq!(turns_while_it_turns(&mut scene, piece, FAR_OFF), [10, 10]);
    }

    /// As the game has it: the render world's own step, for a queue of casters.
    #[test]
    fn a_caster_that_is_not_ready_is_told_of_until_it_is_drawn() {
        let mut app = App::new();
        app.insert_sub_app(RenderApp, SubApp::new());
        super::super::add(&mut app);
        let told = app.world().resource::<WaitingCasters>().clone();
        let world = app.sub_app_mut(RenderApp).world_mut();
        // Here is no renderer for the other steps, so they are left out.
        world.insert_resource(FallbackErrorHandler(ignore));
        world.init_resource::<PendingShadowQueues>();
        world.run_schedule(Render);
        assert!(!told.take());

        let caster = Entity::PLACEHOLDER;
        let map = RetainedViewEntity::new(caster.into(), None, 3);
        let mut queues = world.resource_mut::<PendingShadowQueues>();
        let waiting = &mut queues.0.0.entry(map).or_default().current_frame;
        waiting.insert((caster, caster.into()));
        world.run_schedule(Render);
        assert!(told.take());
        assert!(!told.take(), "told once");

        world.resource_mut::<PendingShadowQueues>().0.0.clear();
        world.run_schedule(Render);
        assert!(!told.take());
    }

    #[test]
    fn while_the_renderer_waits_for_a_caster_or_a_pipeline_the_turns_go_on() {
        let mut scene = settled();
        let casters = scene.app.world().resource::<WaitingCasters>().clone();
        let mut turns = [0; 2];
        for _ in 0..10 * PICTURES_A_ROUND {
            casters.tell();
            let [third, last] = turns_in(&mut scene, 1);
            turns = [turns[0] + third, turns[1] + last];
        }
        assert_eq!(turns, [10, 10]);
        assert_each_has_turns_and_then_rests(&mut scene);

        let pipelines = PipelineBacklog::default();
        scene.app.insert_resource(pipelines.clone());
        pipelines.publish(1);
        assert_eq!(turns_in(&mut scene, 10 * PICTURES_A_ROUND), [10, 10]);
        pipelines.publish(0);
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
