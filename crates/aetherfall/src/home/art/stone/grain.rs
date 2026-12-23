//! The fine grain of the city's stone from close by: the slopes, pores, spots and roughness of a
//! scanned rock, and patches that feet have polished (`near_stone.wesl`). It is laid over the
//! finished stone by the world's position, so it needs no map of its own for each stone.
//!
//! The scan's two maps come with the city's release. They go into two texture slots of the standard
//! material that no stone of the city fills, so the grain adds no binding. A release without them
//! shows its stone as before.

use bevy::{asset::uuid_handle, prelude::*, shader::Shader};

/// The shader module of the grain, compiled into the game: `city_stone.wesl` imports it.
const SHADER: Handle<Shader> = uuid_handle!("3b8e52c7-6a1d-4c0e-9f64-d27a90e1b5c3");
const SHADER_PATH: &str = "embedded://aetherfall/near_stone.wesl";
const SOURCE: &str = include_str!("../../../../../../assets/shaders/near_stone.wesl");

/// Set for a stone that wears the grain.
pub(super) const GRAIN_DEF: &str = "STONE_GRAIN";

/// The slopes and the height, bright high, with red 1 everywhere.
const RELIEF: &str = "modules/maps/near-stone-relief.ktx2";
/// Grey, warmth, roughness and openness, each around 0.5.
const SURFACE: &str = "modules/maps/near-stone-surface.ktx2";

/// The scan's two maps, which every stone shares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct GrainMaps {
    relief: Handle<Image>,
    surface: Handle<Image>,
}

impl GrainMaps {
    /// The maps of a release, from `shared_map`, which knows its maps by their path. A release
    /// with only one of them has no grain.
    pub(super) fn of_release(shared_map: impl Fn(&str) -> Option<Handle<Image>>) -> Option<Self> {
        Some(Self {
            relief: shared_map(RELIEF)?,
            surface: shared_map(SURFACE)?,
        })
    }

    /// Lays the grain on a stone and says whether it could: both slots have to be free.
    ///
    /// Bevy reads the occlusion slot itself and finds 1. It would march through the depth slot, so
    /// that march is turned off.
    pub(super) fn lay_on(&self, stone: &mut StandardMaterial) -> bool {
        if stone.occlusion_texture.is_some() || stone.depth_map.is_some() {
            return false;
        }
        stone.occlusion_texture = Some(self.relief.clone());
        stone.depth_map = Some(self.surface.clone());
        stone.max_parallax_layer_count = 0.0;
        true
    }
}

/// Registers the shader module, whether or not any stone wears the grain.
pub(super) fn add_shader(shaders: &mut Assets<Shader>) {
    shaders
        .insert(SHADER.id(), Shader::from_wesl(SOURCE, SHADER_PATH))
        .expect("a fixed id takes any asset");
}

#[cfg(test)]
mod tests {
    use super::*;

    const RELIEF_MAP: Handle<Image> = uuid_handle!("7c1d3c52-93a8-4a9e-8b1e-54f0b7d2c6a9");
    const SURFACE_MAP: Handle<Image> = uuid_handle!("1f0a6a5e-6d0b-4c12-8d27-0c4b9a1e7f31");
    const OTHER_MAP: Handle<Image> = uuid_handle!("c2f4b7a0-58de-4e93-a1c6-0b9d3e6f7a18");

    fn grain() -> GrainMaps {
        GrainMaps {
            relief: RELIEF_MAP,
            surface: SURFACE_MAP,
        }
    }

    #[test]
    fn a_release_has_the_grain_only_with_both_maps() {
        let relief = |path: &str| (path == RELIEF).then_some(RELIEF_MAP);
        let surface = |path: &str| (path == SURFACE).then_some(SURFACE_MAP);

        assert_eq!(GrainMaps::of_release(|_| None), None);
        assert_eq!(GrainMaps::of_release(relief), None);
        assert_eq!(GrainMaps::of_release(surface), None);
        let both = GrainMaps::of_release(|path| relief(path).or_else(|| surface(path)));
        assert_eq!(both, Some(grain()));
    }

    #[test]
    fn the_grain_takes_two_free_slots_and_turns_the_march_off() {
        let mut stone = StandardMaterial::default();

        assert!(grain().lay_on(&mut stone));

        assert_eq!(stone.occlusion_texture, Some(RELIEF_MAP));
        assert_eq!(stone.depth_map, Some(SURFACE_MAP));
        assert_eq!(stone.max_parallax_layer_count, 0.0);
    }

    #[test]
    fn a_stone_with_either_slot_taken_stays_as_it_is() {
        for (occlusion, depth) in [(Some(OTHER_MAP), None), (None, Some(OTHER_MAP))] {
            let mut stone = StandardMaterial {
                occlusion_texture: occlusion.clone(),
                depth_map: depth.clone(),
                ..default()
            };
            let layers = stone.max_parallax_layer_count;

            assert!(!grain().lay_on(&mut stone));

            assert_eq!(
                (&stone.occlusion_texture, &stone.depth_map),
                (&occlusion, &depth)
            );
            assert_eq!(stone.max_parallax_layer_count, layers);
        }
    }
}
