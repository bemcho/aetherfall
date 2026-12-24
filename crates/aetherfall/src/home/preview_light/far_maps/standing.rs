//! The render world's step: a map that stands is taken off the view's list of maps to draw.

use bevy::{
    pbr::{LightEntity, ViewLightEntities, ViewShadowBindings},
    prelude::*,
    render::{Extract, render_resource::TextureId},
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

/// Bevy clears and draws the maps on this list. The queues of a map that is not on it go on being
/// kept, so its next drawing has every caster.
pub(super) fn leave_standing_maps_alone(
    standing: Res<Standing>,
    redraws: Res<Redraws>,
    mut last: Local<LastTexture>,
    mut views: Query<(&mut ViewLightEntities, &ViewShadowBindings)>,
    lights: Query<&LightEntity>,
) {
    // The maps are kept for one 3D view only.
    let Ok((mut view, bindings)) = views.single_mut() else {
        return;
    };
    let texture = bindings.directional_light_depth_texture.id();
    let standing = last.standing_in(texture, *standing, &redraws);
    view.lights.retain(|&view_light| {
        !lights
            .get(view_light)
            .is_ok_and(|light| is_left_standing(light, standing))
    });
}

#[cfg(test)]
mod tests {
    use super::{super::tests::BOTH, *};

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
