//! The gardens' material: Bevy's standard surface from each species file, with the planting study's
//! wind in the vertex stage (`assets/shaders/garden_motion.wesl`).
//!
//! The same vertex shader runs in the forward pass and in the prepass, which draws the depth, the
//! normals and the shadow maps, so a swaying plant's depth and shadow sway with it. The wind's time
//! is the weather's (`WeatherClock`): Pause, Settings and Reduce Motion hold it under the clock's
//! own rules. Low draws without wind. Contact with walkers is held until live walkers come: the
//! gain is 0 and the two bodies stand far outside the gardens.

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
