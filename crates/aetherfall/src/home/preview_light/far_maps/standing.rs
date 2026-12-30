//! The render world's step: a map that stands is taken off the view's list of maps to draw.

use bevy::{
    app::SubApp,
    pbr::{LightEntity, Shadow, ViewLightEntities, ViewShadowBindings},
    prelude::*,
    render::{
        Extract, Render, RenderSystems,
        render_phase::{BinnedRenderPhase, ViewBinnedRenderPhases},
        render_resource::TextureId,
        view::{ExtractedView, RetainedViewEntity},
    },
};

use super::{FIRST_KEPT, FarMaps, KEPT, Redraw, Redraws};

/// Which of the kept maps are left as they were drawn, for the render world.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Standing(pub(super) [bool; KEPT]);

impl Standing {
    pub(super) fn has(self, map: usize) -> bool {
        map.checked_sub(FIRST_KEPT)
            .and_then(|kept| self.0.get(kept))
            .is_some_and(|&stands| stands)
    }
}

/// The texture the last picture's maps were drawn into.
#[derive(Default)]
pub(super) struct LastTexture(Option<TextureId>);

impl LastTexture {
    /// The maps that stand in this picture's texture: none in another one than the last.
    fn standing_in(
        &mut self,
        texture: TextureId,
        standing: Standing,
        redraws: &Redraws,
    ) -> Standing {
        if self.0.replace(texture) == Some(texture) {
            return standing;
        }
        for (kept, _) in standing
            .0
            .into_iter()
            .enumerate()
            .filter(|&(_, stands)| stands)
        {
            redraws.count(kept, Redraw::Texture);
        }
        Standing::default()
    }
}

pub(super) fn take_over_which_maps_stand(
    far: Extract<Res<FarMaps>>,
    mut standing: ResMut<Standing>,
) {
    *standing = far.standing();
}

/// Whether this view of a light is a map that stands.
fn is_left_standing(light: &LightEntity, standing: Standing) -> bool {
    matches!(
        *light,
        LightEntity::Directional { cascade_index, .. } if standing.has(cascade_index)
    )
}

/// Only maps removed from the draw list in this frame can skip batch preparation.
#[derive(Resource, Default)]
pub(super) struct UnbatchedMaps(Vec<(RetainedViewEntity, Option<BinnedRenderPhase<Shadow>>)>);

/// Bevy clears and draws the maps on this list. Its batching systems visit every
/// shadow phase independently, so remember the exact views omitted here.
pub(super) fn leave_standing_maps_alone(
    standing: Res<Standing>,
    redraws: Res<Redraws>,
    mut last: Local<LastTexture>,
    mut views: Query<(&mut ViewLightEntities, &ViewShadowBindings)>,
    lights: Query<(&LightEntity, &ExtractedView)>,
    mut skipped: ResMut<UnbatchedMaps>,
) {
    // The maps are kept for one 3D view only.
    let Ok((mut view, bindings)) = views.single_mut() else {
        return;
    };
    let texture = bindings.directional_light_depth_texture.id();
    let standing = last.standing_in(texture, *standing, &redraws);
    view.lights.retain(|&view_light| {
        if let Ok((light, shadow_view)) = lights.get(view_light)
            && is_left_standing(light, standing)
        {
            skipped.0.push((shadow_view.retained_view_entity, None));
            return false;
        }
        true
    });
}

pub(super) fn add_shadow_batching(render: &mut SubApp) {
    render.init_resource::<UnbatchedMaps>().add_systems(
        Render,
        (
            set_aside
                .after(RenderSystems::Queue)
                .before(RenderSystems::PhaseSort),
            put_back
                .after(RenderSystems::PrepareResourcesBatchPhases)
                .before(RenderSystems::PrepareResourcesWritePhaseBuffers),
        ),
    );
}

/// Queue changes still reach the persistent bins, including additions and removals
/// since the last redraw. Only sorting and building this frame's batches are skipped.
fn set_aside(
    mut skipped: ResMut<UnbatchedMaps>,
    mut phases: ResMut<ViewBinnedRenderPhases<Shadow>>,
) {
    for (view, phase) in &mut skipped.0 {
        *phase = phases.remove(view);
    }
}

/// The buffer writer needs to see each phase with an empty batch list so it
/// clears the previous frame's GPU unpacking jobs for that view.
fn put_back(
    mut skipped: ResMut<UnbatchedMaps>,
    mut phases: ResMut<ViewBinnedRenderPhases<Shadow>>,
) {
    for (view, phase) in skipped.0.drain(..) {
        if let Some(phase) = phase {
            phases.insert(view, phase);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{super::tests::BOTH, *};
    use bevy::render::batching::gpu_preprocessing::GpuPreprocessingMode;

    #[test]
    fn a_standing_map_keeps_its_queue_and_resumes_batching_on_redraw() {
        type Phases = ViewBinnedRenderPhases<Shadow>;
        let map = |index| RetainedViewEntity::new(Entity::PLACEHOLDER.into(), None, index);
        let (near, far, missing) = (map(0), map(2), map(3));
        let mut render = SubApp::new();
        render.add_schedule(Render::base_schedule());
        add_shadow_batching(&mut render);
        let check_views = move |phases: Res<Phases>, mut second_frame: Local<bool>| {
            assert!(phases.contains_key(&near));
            assert_eq!(phases.contains_key(&far), *second_frame);
            *second_frame = true;
        };
        render.init_resource::<Phases>().add_systems(
            Render,
            (
                (move |mut phases: ResMut<Phases>| {
                    for view in [near, far] {
                        phases.prepare_for_new_frame(view, GpuPreprocessingMode::Culling);
                    }
                    // This allocation must survive a skipped draw.
                    phases.get_mut(&far).unwrap().batchable_meshes.reserve(16);
                })
                .in_set(RenderSystems::Queue),
                check_views.in_set(RenderSystems::PhaseSort),
                check_views.in_set(RenderSystems::PrepareResourcesBatchPhases),
                (move |phases: Res<Phases>| {
                    assert!(phases[&far].batchable_meshes.capacity() >= 16);
                    assert!(phases.contains_key(&near));
                    assert!(!phases.contains_key(&missing));
                })
                .in_set(RenderSystems::PrepareResourcesWritePhaseBuffers),
            ),
        );
        let world = render.world_mut();
        world
            .resource_mut::<UnbatchedMaps>()
            .0
            .extend([(far, None), (missing, None)]);
        world.run_schedule(Render);
        assert!(world.resource::<UnbatchedMaps>().0.is_empty());
        world.run_schedule(Render);
    }

    #[test]
    fn only_the_suns_standing_maps_come_off_the_list() {
        let standing = Standing([true, false]);
        let light_entity = Entity::PLACEHOLDER;
        let sun_map = |cascade_index| LightEntity::Directional {
            light_entity,
            cascade_index,
        };
        assert!(is_left_standing(&sun_map(2), standing));
        for drawn in [0, 1, 3] {
            assert!(!is_left_standing(&sun_map(drawn), standing), "map {drawn}");
        }
        let lamp = LightEntity::Point {
            light_entity,
            face_index: 2,
        };
        assert!(!is_left_standing(&lamp, standing));
        assert!(!is_left_standing(
            &LightEntity::Spot { light_entity },
            standing
        ));
    }

    #[test]
    fn another_shadow_texture_leaves_no_map_standing_for_that_picture() {
        let redraws = Redraws::default();
        let standing = Standing([true; KEPT]);
        let [first, second] = [TextureId::new(), TextureId::new()];
        let mut last = LastTexture(Some(first));
        assert_eq!(last.standing_in(first, standing, &redraws), standing);
        assert_eq!(
            last.standing_in(second, standing, &redraws),
            Standing::default()
        );
        assert_eq!(last.standing_in(second, standing, &redraws), standing);
        for map in BOTH {
            assert_eq!(redraws.of(map, Redraw::Texture), Some(1));
        }
    }
}
