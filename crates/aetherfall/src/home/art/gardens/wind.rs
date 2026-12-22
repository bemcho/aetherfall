//! The gardens' material: Bevy's standard surface from each species file, with the planting study's
//! wind in the vertex stage (`assets/shaders/garden_motion.wesl`).
//!
//! The same vertex shader runs in the forward pass and in the prepass, which draws the depth, the
//! normals and the shadow maps, so a swaying plant's depth and shadow sway with it. The wind's time
//! is the weather's (`WeatherClock`): Pause, Settings and Reduce Motion hold it under the clock's
//! own rules. It reaches the shader through one buffer every garden material binds (`WindClock`).
//! The buffer holds two times (`WindTimes`): this frame's, which places the plants, and the one of
//! the frame drawn before, which places them as that frame saw them for the motion vectors the
//! temporal antialiasing reads. Low draws without wind. Contact with walkers is held until live
//! walkers come: the gain is 0 and the two bodies stand far outside the gardens.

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

/// The material's shader, kept so that `swap.rs` can see whether it has loaded, is still on its way
/// or is lost. An app without a renderer has none.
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
/// The longest step of the clock that still counts as one frame's motion, in seconds. A longer
/// step, like a backward one, is a leap of the clock: it is not one frame's motion, so the vectors
/// report none. At `--speed 1` `Time<Virtual>` counts at most 250 ms of a frame (its `max_delta`),
/// so even a long hitch stays well under this. `--speed` multiplies the step, and that cap with it
/// (`driver.rs`): from about 32 at 60 frames a second, and sooner at a lower rate, an ordinary
/// frame is a leap and the vectors report no sway.
const LEAP_S: f32 = 0.5;

/// A species surface with the wind.
pub(super) type GardenMaterial = ExtendedMaterial<StandardMaterial, GardenWind>;

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub(super) struct GardenWind {
    #[uniform(100)]
    pub(super) wind: WindUniform,
    /// `WindClock`'s buffer, the same one for every species.
    #[storage(101, read_only)]
    pub(super) times: Handle<ShaderBuffer>,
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
        extension: GardenWind { wind, times: clock },
    }
}

/// The two times the sway is drawn with, as the buffer holds them: `WindTimes` of the shader.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct WindTimes {
    /// The seconds of this frame: where the plants stand.
    pub(super) now: f32,
    /// The seconds of the frame drawn before: where they stood then.
    pub(super) before: f32,
}

impl WindTimes {
    /// Both times alike: no sway between the two frames.
    pub(super) fn still(seconds: f32) -> Self {
        Self {
            now: seconds,
            before: seconds,
        }
    }

    /// The buffer's words, in the shader struct's field order.
    pub(super) fn words(self) -> [f32; 2] {
        [self.now, self.before]
    }
}

/// The wind as one frame draws it.
#[derive(Clone, Copy, Debug)]
struct WindFrame {
    seconds: f32,
    /// Whether the frame shows plants that the wind moves.
    sways: bool,
}

/// What the frames drawn so far leave to the next one.
#[derive(Debug, Default)]
struct DrawnWind {
    /// The seconds of the frame drawn last, if it showed swaying plants.
    swayed_at: Option<f32>,
    /// The times the buffer was last given.
    held: Option<WindTimes>,
}

impl DrawnWind {
    /// Takes the frame about to be drawn and returns the times to write, if the buffer holds
    /// others. The frame before is honest only when it showed swaying plants and the clock has
    /// not leapt since: not on the first frame, nor when the gardens appear, come back from
    /// battle or into Home, or change their quality, as each follows a frame without them.
    fn next_frame(&mut self, frame: WindFrame) -> Option<WindTimes> {
        let before = self
            .swayed_at
            .filter(|then| frame.sways && (0.0..=LEAP_S).contains(&(frame.seconds - then)))
            .unwrap_or(frame.seconds);
        self.swayed_at = frame.sways.then_some(frame.seconds);
        let times = WindTimes {
            now: frame.seconds,
            before,
        };
        (self.held.replace(times) != Some(times)).then_some(times)
    }

    /// A frame drawn while the buffer was not on the GPU: no material that binds it could draw,
    /// so the next frame has none before it.
    fn miss_a_frame(&mut self) {
        *self = Self::default();
    }
}

/// The wind's time and the small buffer every garden material binds it from. A clock tick writes
/// that buffer in the render world and changes no material asset, which would mark every plant
/// as changed.
#[derive(Resource)]
pub(super) struct WindClock {
    pub(super) seconds: f32,
    /// Whether the frame about to be drawn shows plants that the wind moves.
    pub(super) sways: bool,
    pub(super) buffer: Handle<ShaderBuffer>,
}

impl FromWorld for WindClock {
    fn from_world(world: &mut World) -> Self {
        let seconds = 0.0_f32;
        let buffer = world
            .resource_mut::<Assets<ShaderBuffer>>()
            .add(ShaderBuffer::new(
                WindTimes::still(seconds).words().to_vec(),
                RenderAssetUsages::default(),
            ));
        Self {
            seconds,
            sways: false,
            buffer,
        }
    }
}

/// The frame the render world draws next, as the main world left the clock.
#[derive(Resource, Default)]
struct ExtractedWind(Option<(AssetId<ShaderBuffer>, WindFrame)>);

/// The shared clock and, with a renderer, the systems that write it to the GPU.
pub(super) fn add_wind_clock(app: &mut App) {
    if !app.world().contains_resource::<Assets<ShaderBuffer>>() {
        app.init_asset::<ShaderBuffer>();
    }
    app.init_resource::<WindClock>();
    if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
        render_app
            .init_resource::<ExtractedWind>()
            .add_systems(ExtractSchedule, extract_the_wind)
            .add_systems(
                Render,
                write_the_times.in_set(RenderSystems::PrepareResources),
            );
    }
}

/// Runs for every rendered frame, ticked or not: the frame after the last tick must be told.
fn extract_the_wind(clock: Extract<Res<WindClock>>, mut wind: ResMut<ExtractedWind>) {
    let frame = WindFrame {
        seconds: clock.seconds,
        sways: clock.sways,
    };
    wind.0 = Some((clock.buffer.id(), frame));
}

/// Writes the frame's two times into the uploaded buffer in place, so the materials' bind groups
/// stay valid. One extraction comes before each render, also with pipelined rendering, so the
/// frame this system saw last is the frame drawn before this one.
fn write_the_times(
    wind: Res<ExtractedWind>,
    mut drawn: Local<DrawnWind>,
    buffers: Res<RenderAssets<GpuShaderBuffer>>,
    queue: Res<RenderQueue>,
) {
    let Some((id, frame)) = wind.0 else {
        return;
    };
    let Some(gpu) = buffers.get(id) else {
        drawn.miss_a_frame();
        return;
    };
    if let Some(times) = drawn.next_frame(frame) {
        let words = times.words().map(f32::to_le_bytes);
        queue.write_buffer(&gpu.buffer, 0, words.as_flattened());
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

    /// One frame's worth of the clock, in seconds.
    const TICK: f32 = 0.016;

    fn swaying(seconds: f32) -> WindFrame {
        WindFrame {
            seconds,
            sways: true,
        }
    }

    fn times(now: f32, before: f32) -> WindTimes {
        WindTimes { now, before }
    }

    /// Frames of a running clock: the last one stands at `10.0 + TICK`.
    fn running_wind() -> DrawnWind {
        let mut drawn = DrawnWind::default();
        drawn.next_frame(swaying(10.0));
        drawn.next_frame(swaying(10.0 + TICK));
        drawn
    }

    #[test]
    fn a_running_clock_gives_each_frame_the_time_of_the_one_before() {
        let mut drawn = running_wind();
        let (second, third) = (10.0 + TICK, 10.0 + 2.0 * TICK);

        assert_eq!(drawn.next_frame(swaying(third)), Some(times(third, second)));
    }

    #[test]
    fn the_first_frame_has_no_sway_behind_it() {
        let mut drawn = DrawnWind::default();

        assert_eq!(
            drawn.next_frame(swaying(10.0)),
            Some(WindTimes::still(10.0))
        );
    }

    #[test]
    fn a_stopped_clock_writes_both_times_alike_once_and_then_nothing() {
        let mut drawn = running_wind();
        let last = 10.0 + TICK;

        assert_eq!(
            drawn.next_frame(swaying(last)),
            Some(WindTimes::still(last))
        );
        for _ in 0..3 {
            assert_eq!(drawn.next_frame(swaying(last)), None);
        }
    }

    #[test]
    fn a_clock_that_starts_again_sways_from_where_it_stood() {
        let mut drawn = running_wind();
        let (stood, next) = (10.0 + TICK, 10.0 + 2.0 * TICK);
        drawn.next_frame(swaying(stood));

        assert_eq!(drawn.next_frame(swaying(next)), Some(times(next, stood)));
    }

    #[test]
    fn a_step_is_a_frames_motion_up_to_the_leap_and_no_further() {
        for (now, before) in [
            (10.0 + LEAP_S, 10.0),
            (10.0 + 2.0 * LEAP_S, 10.0 + 2.0 * LEAP_S),
        ] {
            let mut drawn = DrawnWind::default();
            drawn.next_frame(swaying(10.0));

            assert_eq!(drawn.next_frame(swaying(now)), Some(times(now, before)));
        }
    }

    #[test]
    fn a_clock_that_goes_backwards_reports_no_sway() {
        let mut drawn = running_wind();

        assert_eq!(drawn.next_frame(swaying(9.9)), Some(WindTimes::still(9.9)));
    }

    #[test]
    fn a_buffer_uploaded_late_starts_with_both_times_alike() {
        let mut drawn = DrawnWind::default();
        drawn.miss_a_frame();
        drawn.miss_a_frame();

        assert_eq!(
            drawn.next_frame(swaying(10.0)),
            Some(WindTimes::still(10.0))
        );
    }

    #[test]
    fn a_lost_buffer_is_written_again_without_a_frame_before() {
        let mut drawn = running_wind();
        drawn.miss_a_frame();

        assert_eq!(
            drawn.next_frame(swaying(10.0 + 2.0 * TICK)),
            Some(WindTimes::still(10.0 + 2.0 * TICK))
        );
    }

    /// The gardens appearing, a return from battle or into Home and a changed quality all follow
    /// a frame without swaying plants.
    #[test]
    fn plants_that_were_not_swaying_in_the_frame_before_do_not_jump() {
        let mut drawn = running_wind();
        let (gone, back, on) = (10.0 + 2.0 * TICK, 10.0 + 3.0 * TICK, 10.0 + 4.0 * TICK);
        let without_plants = WindFrame {
            seconds: gone,
            sways: false,
        };

        assert_eq!(
            drawn.next_frame(without_plants),
            Some(WindTimes::still(gone))
        );
        assert_eq!(
            drawn.next_frame(swaying(back)),
            Some(WindTimes::still(back))
        );
        assert_eq!(drawn.next_frame(swaying(on)), Some(times(on, back)));
    }

    #[test]
    fn the_clocks_buffer_is_made_with_two_equal_times() {
        let mut world = World::new();
        world.init_resource::<Assets<ShaderBuffer>>();

        let clock = WindClock::from_world(&mut world);

        let buffer = world
            .resource::<Assets<ShaderBuffer>>()
            .get(&clock.buffer)
            .expect("the clock's buffer");
        let words = buffer.cast_slice::<f32>().expect("a buffer made with data");
        assert_eq!(words, WindTimes::still(clock.seconds).words());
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
