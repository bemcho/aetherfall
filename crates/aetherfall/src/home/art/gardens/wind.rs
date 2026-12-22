//! The gardens' material: Bevy's standard surface from each species file, with the planting study's
//! wind in the vertex stage (`assets/shaders/garden_motion.wesl`).
//!
//! The same vertex shader runs in the forward pass and in the prepass, which draws the depth, the
//! normals and the shadow maps, so a swaying plant's depth and shadow sway with it. The wind's time
//! is the weather's (`WeatherClock`): Pause, Settings and Reduce Motion hold it under the clock's
//! own rules. It reaches the shader through one buffer every garden material binds (`WindClock`).
//! Low draws without wind. Contact with walkers is held until live walkers come: the gain is 0 and
//! the two bodies stand far outside the gardens.

use bevy::{
    asset::RenderAssetUsages,
    mesh::MeshVertexBufferLayoutRef,
    pbr::{
        ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
        MeshPipelineKey,
    },
    prelude::*,
    render::{
        Extract, ExtractSchedule, Render, RenderApp, RenderSystems,
        render_asset::RenderAssets,
        render_resource::{
            AsBindGroup, FragmentState, RenderPipelineDescriptor, ShaderType,
            SpecializedMeshPipelineError,
        },
        renderer::RenderQueue,
        storage::{GpuShaderBuffer, ShaderBuffer},
    },
    shader::{Shader, ShaderRef},
};

pub(super) const SHADER_PATH: &str = "shaders/garden_motion.wesl";

/// The material's shader, held from startup so that nothing asks for a pipeline of it before it is
/// there (`shader_arrival.rs`). An app without a renderer has none.
#[derive(Resource)]
pub(super) struct GardenShader(pub(super) Handle<Shader>);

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
    /// `WindClock`'s buffer, the same one for every species.
    #[storage(101, read_only)]
    pub(super) seconds: Handle<ShaderBuffer>,
}

/// What `garden_motion.wesl` reads, in its field order.
#[derive(Clone, Copy, Debug, PartialEq, ShaderType)]
pub(super) struct WindUniform {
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
    /// The wind of a species whose mesh is `model_height` high, blowing at `breeze` (0 holds the
    /// plants still).
    pub(super) fn new(model_height: f32, breeze: f32) -> Self {
        Self {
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

    fn specialize(
        _: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        dither_the_depth_prepass(descriptor, key.mesh_key);
        Ok(())
    }
}

/// Gives a crossfading depth-only prepass a fragment stage that discards the main pass's dithered
/// pixels. Bevy builds none for an opaque surface, and its fallback for a masked one does not
/// dither, so both tiers would write their whole depth; the main pass, which does dither, would
/// then fail its depth test wherever it discarded the nearer mesh: holes in the crossfade band.
/// With the normal or motion prepass Bevy's own fragment dithers (`PREPASS_FRAGMENT`).
fn dither_the_depth_prepass(descriptor: &mut RenderPipelineDescriptor, mesh_key: MeshPipelineKey) {
    let vertex = &descriptor.vertex;
    let defines = |name: &'static str| vertex.shader_defs.contains(&name.into());
    if !mesh_key.contains(MeshPipelineKey::VISIBILITY_RANGE_DITHER)
        || !defines("PREPASS_PIPELINE")
        || defines("PREPASS_FRAGMENT")
    {
        return;
    }
    let fragment = descriptor.fragment.get_or_insert_with(|| FragmentState {
        shader_defs: vertex.shader_defs.clone(),
        ..default()
    });
    fragment.shader = vertex.shader.clone();
}

/// A species surface as its file gives it, with the wind on top, timed by `clock`.
pub(super) fn garden_material(
    surface: StandardMaterial,
    wind: WindUniform,
    clock: Handle<ShaderBuffer>,
) -> GardenMaterial {
    ExtendedMaterial {
        base: surface,
        extension: GardenWind {
            wind,
            seconds: clock,
        },
    }
}

/// The wind's time and the small buffer every garden material binds it from. A clock tick writes
/// that buffer in the render world and changes no material asset, which would mark every plant
/// as changed.
#[derive(Resource)]
pub(super) struct WindClock {
    pub(super) seconds: f32,
    pub(super) buffer: Handle<ShaderBuffer>,
}

impl FromWorld for WindClock {
    fn from_world(world: &mut World) -> Self {
        let seconds = 0.0_f32;
        let buffer = world
            .resource_mut::<Assets<ShaderBuffer>>()
            .add(ShaderBuffer::new(
                vec![seconds],
                RenderAssetUsages::default(),
            ));
        Self { seconds, buffer }
    }
}

/// The seconds the GPU buffer has yet to be given.
#[derive(Resource, Default)]
struct UnwrittenSeconds(Option<(AssetId<ShaderBuffer>, f32)>);

/// The shared clock and, with a renderer, the systems that write it to the GPU.
pub(super) fn add_wind_clock(app: &mut App) {
    if !app.world().contains_resource::<Assets<ShaderBuffer>>() {
        app.init_asset::<ShaderBuffer>();
    }
    app.init_resource::<WindClock>();
    if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
        render_app
            .init_resource::<UnwrittenSeconds>()
            .add_systems(ExtractSchedule, extract_the_seconds)
            .add_systems(
                Render,
                write_the_seconds.in_set(RenderSystems::PrepareResources),
            );
    }
}

fn extract_the_seconds(clock: Extract<Res<WindClock>>, mut unwritten: ResMut<UnwrittenSeconds>) {
    if clock.is_changed() {
        unwritten.0 = Some((clock.buffer.id(), clock.seconds));
    }
}

/// Writes the seconds into the uploaded buffer in place, so the materials' bind groups stay valid;
/// until the buffer is uploaded they wait.
fn write_the_seconds(
    mut unwritten: ResMut<UnwrittenSeconds>,
    buffers: Res<RenderAssets<GpuShaderBuffer>>,
    queue: Res<RenderQueue>,
) {
    let Some((id, seconds)) = unwritten.0 else {
        return;
    };
    if let Some(gpu) = buffers.get(id) {
        queue.write_buffer(&gpu.buffer, 0, &seconds.to_le_bytes());
        unwritten.0 = None;
    }
}

/// The furthest a plant point moves from where it stands, as a share of the plant's height: the
/// shader caps the push at `0.51 * h`, `h` the point's height over the root.
pub(super) const SWAY_SHARE: f32 = 0.51;

#[cfg(test)]
mod tests {
    use bevy::{asset::uuid_handle, render::render_resource::VertexState};

    use super::*;

    const GARDEN_STAGES: Handle<Shader> = uuid_handle!("0f6f5a52-3f57-4f0c-9a2e-6d3c1a7b9e01");
    const BEVY_FALLBACK: Handle<Shader> = uuid_handle!("0f6f5a52-3f57-4f0c-9a2e-6d3c1a7b9e02");

    /// A pipeline as Bevy hands it to the material: the gardens' vertex stage under `defs`, and
    /// no fragment stage.
    fn pipeline(defs: &[&'static str]) -> RenderPipelineDescriptor {
        RenderPipelineDescriptor {
            vertex: VertexState {
                shader: GARDEN_STAGES,
                shader_defs: defs.iter().map(|&def| def.into()).collect(),
                ..default()
            },
            ..default()
        }
    }

    #[test]
    fn a_crossfading_depth_only_prepass_gets_the_gardens_fragment() {
        let mut descriptor = pipeline(&["PREPASS_PIPELINE", "VISIBILITY_RANGE_DITHER"]);

        dither_the_depth_prepass(&mut descriptor, MeshPipelineKey::VISIBILITY_RANGE_DITHER);

        let fragment = descriptor
            .fragment
            .expect("a fragment stage to discard with");
        assert_eq!(fragment.shader, GARDEN_STAGES);
        assert_eq!(fragment.shader_defs, descriptor.vertex.shader_defs);
        assert!(fragment.targets.is_empty(), "the output is depth alone");
    }

    #[test]
    fn a_masked_surfaces_fallback_fragment_is_replaced_and_keeps_its_defs() {
        let mut descriptor = pipeline(&["PREPASS_PIPELINE"]);
        let defs: Vec<_> = ["PREPASS_PIPELINE", "MAY_DISCARD"].map(Into::into).to_vec();
        descriptor.fragment = Some(FragmentState {
            shader: BEVY_FALLBACK,
            shader_defs: defs.clone(),
            ..default()
        });

        dither_the_depth_prepass(&mut descriptor, MeshPipelineKey::VISIBILITY_RANGE_DITHER);

        let fragment = descriptor.fragment.expect("still a fragment stage");
        assert_eq!(
            fragment.shader, GARDEN_STAGES,
            "Bevy's fallback does not dither"
        );
        assert_eq!(fragment.shader_defs, defs);
    }

    #[test]
    fn every_other_pipeline_stays_as_bevy_built_it() {
        let crossfading = MeshPipelineKey::VISIBILITY_RANGE_DITHER;
        for (name, defs, key) in [
            ("the main pass", &[][..], crossfading),
            (
                "a prepass whose Bevy fragment already dithers",
                &["PREPASS_PIPELINE", "PREPASS_FRAGMENT"][..],
                crossfading,
            ),
            (
                "a shadow or a plant outside any crossfade",
                &["PREPASS_PIPELINE"][..],
                MeshPipelineKey::NONE,
            ),
        ] {
            let mut descriptor = pipeline(defs);
            dither_the_depth_prepass(&mut descriptor, key);
            assert_eq!(descriptor, pipeline(defs), "{name}");
        }
    }

    #[test]
    fn contact_is_held_with_both_bodies_far_outside() {
        let wind = WindUniform::new(0.99, BREEZE);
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
