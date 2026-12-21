//! The gardens' material: Bevy's standard surface from each species file, with the planting study's
//! wind in the vertex stage (`assets/shaders/garden_motion.wesl`).
//!
//! The same vertex shader runs in the forward pass and in the prepass, which draws the depth, the
//! normals and the shadow maps, so a swaying plant's depth and shadow sway with it. The wind's time
//! is the weather's (`WeatherClock`): Pause, Settings and Reduce Motion hold it under the clock's
//! own rules. Low draws without wind. Contact with walkers is held until live walkers come: the
//! gain is 0 and the two bodies stand far outside the gardens.

use bevy::{
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::ShaderRef,
};

pub(super) const SHADER_PATH: &str = "shaders/garden_motion.wesl";

/// The study's default wind strength (its preview's slider, 0 to 2).
pub(super) const BREEZE: f32 = 1.0;
/// Contact with walkers is held: no live bodies brush the plants yet.
const CONTACT_GAIN: f32 = 0.0;
/// Where the held bodies stand: a hundred kilometres under the city, beyond every falloff.
const NO_BODY: Vec3 = Vec3::new(0.0, -100_000.0, 0.0);
/// The held bodies' heading; any unit vector does.
const NO_HEADING: Vec2 = Vec2::X;

/// A species surface with the wind.
pub(super) type GardenMaterial = ExtendedMaterial<StandardMaterial, GardenWind>;

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub(super) struct GardenWind {
    #[uniform(100)]
    pub(super) wind: WindUniform,
}

/// What `garden_motion.wesl` reads, in its field order.
#[derive(Clone, Copy, Debug, PartialEq, ShaderType)]
pub(super) struct WindUniform {
    pub(super) seconds: f32,
    pub(super) breeze: f32,
    pub(super) contact_gain: f32,
    /// The species mesh's height in its own units: the world matrix's Y scale makes it metres.
    pub(super) model_height: f32,
    pub(super) resident: Vec3,
    pub(super) dog: Vec3,
    pub(super) human_heading: Vec2,
    pub(super) dog_heading: Vec2,
}

impl WindUniform {
    /// The wind of a species whose mesh is `model_height` high, at `seconds` on the weather clock,
    /// blowing at `breeze` (0 holds the plants still).
    pub(super) fn new(model_height: f32, seconds: f32, breeze: f32) -> Self {
        Self {
            seconds,
            breeze,
            contact_gain: CONTACT_GAIN,
            model_height,
            resident: NO_BODY,
            dog: NO_BODY,
            human_heading: NO_HEADING,
            dog_heading: NO_HEADING,
        }
    }
}

impl MaterialExtension for GardenWind {
    fn vertex_shader() -> ShaderRef {
        SHADER_PATH.into()
    }

    fn prepass_vertex_shader() -> ShaderRef {
        SHADER_PATH.into()
    }

    fn deferred_vertex_shader() -> ShaderRef {
        SHADER_PATH.into()
    }
}

/// A species surface as its file gives it, with the wind on top.
pub(super) fn garden_material(surface: StandardMaterial, wind: WindUniform) -> GardenMaterial {
    ExtendedMaterial {
        base: surface,
        extension: GardenWind { wind },
    }
}

/// The furthest a plant point moves from where it stands, as a share of the plant's height: the
/// shader caps the push at `0.51 * h`, `h` the point's height over the root.
pub(super) const SWAY_SHARE: f32 = 0.51;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contact_is_held_with_both_bodies_far_outside() {
        let wind = WindUniform::new(0.99, 12.0, BREEZE);
        assert_eq!(wind.contact_gain, 0.0);
        for body in [wind.resident, wind.dog] {
            assert!(body.y < -10_000.0, "{body}");
        }
    }

    #[test]
    fn the_wind_reaches_the_vertex_stage_of_every_pass() {
        let path_of = |shader: ShaderRef| match shader {
            ShaderRef::Path(path) => Some(path.to_string()),
            ShaderRef::Default | ShaderRef::Handle(_) => None,
        };
        for shader in [
            GardenWind::vertex_shader(),
            GardenWind::prepass_vertex_shader(),
            GardenWind::deferred_vertex_shader(),
        ] {
            assert_eq!(path_of(shader).as_deref(), Some(SHADER_PATH));
        }
        assert!(matches!(GardenWind::fragment_shader(), ShaderRef::Default));
        assert!(GardenWind::enable_shadows() && GardenWind::enable_prepass());
    }
}
