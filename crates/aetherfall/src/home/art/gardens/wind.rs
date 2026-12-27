//! The gardens' material: Bevy's standard surface from each species file, with the planting study's
//! wind in the vertex stage (`assets/shaders/garden_motion.wesl`).
//!
//! The same vertex shader runs in the forward pass and in the prepass, which draws the depth, the
//! normals and the shadow maps, so a swaying plant's depth and shadow sway with it. The wind's time
//! is the weather's (`WeatherClock`): Pause, Settings and Reduce Motion hold it under the clock's
//! own rules. It reaches the shader through one tiny image every garden material binds
//! (`WindClock`). The image holds two times (`WindTimes`): this frame's, which places the plants,
//! and the one of the frame drawn before, which places them as that frame saw them for the motion
//! vectors the temporal antialiasing reads. Low draws without wind. Contact with walkers is held
//! until live walkers come: the gain is 0 and the two bodies stand far outside the gardens.
//!
//! A species that hangs below its origin (`SpeciesBounds::hangs`) moves below it too, by its
//! length down from the hold, with a strength of its own and never toward what it hangs before,
//! at its local -Z. The shader reads which it is from the sign of the species' height.
//!
//! A tree of [`CROWNS`] that throws no shadow is shaded by its own crown in the fragment stage.
//!
//! While a plant's shadow comes in or goes out it wears the twin of its material (`casting.rs`),
//! whose shadow maps fill, or empty, by the plant's tag while its painted shade is whole. A camera
//! draws the twin as it draws the plain material.
//!
//! The material is bindless like `StandardMaterial`, so that the plants share their bind groups:
//! Bevy works once for each group in each pass, and the gardens have a material for every species
//! and tier.

use super::layout::SpeciesBounds;
use crate::home::art::water::WatchedShader;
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
            AsBindGroup, Extent3d, FragmentState, RenderPipelineDescriptor, ShaderType,
            SpecializedMeshPipelineError, TexelCopyBufferLayout, TextureDimension, TextureFormat,
        },
        renderer::RenderQueue,
        texture::GpuImage,
    },
    shader::{Shader, ShaderRef},
};

pub(super) const SHADER_PATH: &str = "shaders/garden_motion.wesl";

/// The material's shader, kept so that `swap.rs` can see whether it has loaded, is still on its way
/// or is lost. An app without a renderer has none.
#[derive(Resource)]
pub(super) struct GardenShader(pub(super) Handle<Shader>);

/// The plants' shader, for the watch of its pipelines.
pub(super) struct Plants;

impl WatchedShader for Plants {
    const PATH: &'static str = SHADER_PATH;
}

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

/// Its numbers lie clear of `StandardMaterial`'s: the slots 0 to 30 of the bindless index table,
/// and the bindings 0 to 10. On a card without bindless resources the slots are the bindings.
///
/// It must be bindless on the same cards as `StandardMaterial`. Bevy decides that for each half of
/// an `ExtendedMaterial` alone, and halves that disagree make a bind group that does not fit its
/// layout, which ends the game. So what it asks of a card must turn it off where the surface is off:
/// - No more than the surface: an array of buffers is a feature the surface does without (DirectX 12
///   has none in wgpu 30), so the clock's times come in an image.
/// - Enough: Bevy wants room for a whole slab of samplers for each texture and each sampler.
///   DirectX 12 has room for one slab, too little for the surface and enough for an image alone, so
///   the image comes with a sampler. The shader never samples with it. A card with room for two to
///   eleven slabs would still part the halves; no desktop system is known to have a limit there.
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
#[data(50, WindUniform, binding_array(101))]
#[bindless(index_table(range(50..53), binding(100)))]
#[bind_group_data(ShadowMapStages)]
pub(super) struct GardenWind {
    pub(super) wind: WindUniform,
    /// `WindClock`'s image, the same one for every species.
    #[texture(51, visibility(vertex))]
    #[sampler(52, visibility(vertex))]
    pub(super) times: Handle<Image>,
    /// Picks the pipelines of the sun's shadow maps; nothing of it goes to the card.
    pub(super) in_shadow_maps: InShadowMaps,
    /// Whether two of the plant's meshes that crossfade in the picture crossfade in the sun's shadow
    /// maps too.
    blends_in_shadow_maps: bool,
}

/// How the sun's shadow maps draw a garden material.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) enum InShadowMaps {
    /// Every texel of the leaf.
    #[default]
    Whole,
    /// Thinned by the plant's tag: a twin's way.
    Thinned,
}

/// What a garden material adds to the pipelines of the sun's shadow maps: the materials that differ
/// here have pipelines of their own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) struct ShadowMapStages {
    drawn: InShadowMaps,
    blends: bool,
}

impl From<&GardenWind> for ShadowMapStages {
    fn from(material: &GardenWind) -> Self {
        Self {
            drawn: material.in_shadow_maps,
            blends: material.blends_in_shadow_maps,
        }
    }
}

impl From<&GardenWind> for WindUniform {
    fn from(material: &GardenWind) -> Self {
        material.wind
    }
}

/// What `garden_motion.wesl` reads, in its field order.
#[derive(Clone, Copy, Debug, PartialEq, ShaderType)]
pub(super) struct WindUniform {
    pub(super) breeze: f32,
    pub(super) contact_gain: f32,
    /// The species mesh's height in its own units: the world matrix's Y scale makes it metres.
    /// Below zero for a hanging species.
    pub(super) model_height: f32,
    /// 0 for a narrow edge of the sun's shadows on leaves, 1 for a wide one (`leaf_shadows.rs`).
    pub(super) leaf_shadow_softness: f32,
    pub(super) resident: Vec3,
    pub(super) dog: Vec3,
    pub(super) human_heading: Vec2,
    pub(super) dog_heading: Vec2,
    /// The species' [`Crown`]; all zero for one that does not shade itself.
    pub(super) crown_middle: Vec3,
    pub(super) sun_to: f32,
    pub(super) crown_radii: Vec3,
    pub(super) shade_from: f32,
}

/// A tree's crown as an ellipsoid in its model's own units, height 1. A tree that throws no shadow
/// is shaded by it (`casting.rs`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Crown {
    middle: Vec3,
    radii: Vec3,
    /// A leaf has the full sun as long as the ray's way to it through the crown is no longer.
    sun_to: f32,
    /// It has no sun from this way on.
    shade_from: f32,
}

/// Both shapes of the holm oak have one crown in their models' units: the city's stretching makes the
/// one upright and the other broad.
const HOLM_OAK: Crown = Crown {
    middle: Vec3::new(-0.047, 0.505, -0.077),
    radii: Vec3::new(0.696, 0.575, 0.796),
    sun_to: 0.138,
    shade_from: 0.716,
};

/// The trees whose dark side can be seen from where they throw no shadow. The numbers are fitted to
/// the shadow map's shade on the trees as the city stretches them.
const CROWNS: [(&str, Crown); 4] = [
    (
        "cypress",
        Crown {
            middle: Vec3::new(0.002, 0.485, 0.0),
            radii: Vec3::new(0.135, 0.553, 0.136),
            sun_to: 0.083,
            shade_from: 0.372,
        },
    ),
    ("holm-oak", HOLM_OAK),
    ("holm-oak-wide", HOLM_OAK),
    (
        "shrub-tall",
        Crown {
            middle: Vec3::new(0.049, 0.475, 0.014),
            radii: Vec3::new(0.650, 0.476, 0.596),
            sun_to: 0.198,
            shade_from: 0.547,
        },
    ),
];

impl WindUniform {
    /// The wind of a species mesh with `bounds`, blowing at `breeze`.
    pub(super) fn of_species(bounds: &SpeciesBounds, breeze: f32) -> Self {
        let model_height = if bounds.hangs() {
            -bounds.height
        } else {
            bounds.height
        };
        Self::new(model_height, breeze)
    }

    /// The wind of a species whose mesh is `model_height` high, below zero if it hangs, blowing
    /// at `breeze` (0 holds the plants still).
    pub(super) fn new(model_height: f32, breeze: f32) -> Self {
        Self {
            breeze,
            contact_gain: CONTACT_GAIN,
            model_height,
            leaf_shadow_softness: 0.0,
            resident: NO_BODY,
            dog: NO_BODY,
            human_heading: NO_HEADING,
            dog_heading: NO_HEADING,
            crown_middle: Vec3::ZERO,
            sun_to: 0.0,
            crown_radii: Vec3::ZERO,
            shade_from: 0.0,
        }
    }

    /// The same wind with the crown of `species`, if it is one of the trees that have one.
    pub(super) fn with_crown_of(self, species: &str) -> Self {
        let Some((_, crown)) = CROWNS.iter().find(|(name, _)| *name == species) else {
            return self;
        };
        Self {
            crown_middle: crown.middle,
            sun_to: crown.sun_to,
            crown_radii: crown.radii,
            shade_from: crown.shade_from,
            ..self
        }
    }
}

impl MaterialExtension for GardenWind {
    fn vertex_shader() -> ShaderRef {
        SHADER_PATH.into()
    }

    fn fragment_shader() -> ShaderRef {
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
        leave_the_depth_to_the_prepass(descriptor, key.mesh_key);
        add_the_gardens_stages(descriptor, key.mesh_key, key.bind_group_data);
        Ok(())
    }
}

/// The shader def under which `garden_motion.wesl` has the thinned shadow maps' fragment.
pub(super) const THINNED_SHADOW: &str = "THINNED_SHADOW";
/// The one under which it has the crossfading shadow maps' stages.
pub(super) const BLENDED_SHADOW: &str = "BLENDED_SHADOW";

/// Behind a depth prepass the light pass writes no depth again: the prepass has written all of it.
/// Both passes must discard the same points, or a leaf is drawn whose depth is missing. Bevy has the
/// light pass write it again, and a fragment that both discards and writes depth can keep the card
/// from refusing a hidden leaf before its light is reckoned: on an RTX 5060 Ti that took up to two
/// fifths of the picture's time.
fn leave_the_depth_to_the_prepass(
    descriptor: &mut RenderPipelineDescriptor,
    mesh_key: MeshPipelineKey,
) {
    if !defines(descriptor, "PREPASS_PIPELINE")
        && mesh_key.contains(MeshPipelineKey::DEPTH_PREPASS)
        && let Some(depth) = &mut descriptor.depth_stencil
    {
        depth.depth_write_enabled = Some(false);
    }
}

/// Whether the pipeline's vertex stage is built with the shader def `name`.
fn defines(descriptor: &RenderPipelineDescriptor, name: &'static str) -> bool {
    descriptor.vertex.shader_defs.contains(&name.into())
}

/// The fragment stages that the gardens add to Bevy's pipelines.
fn add_the_gardens_stages(
    descriptor: &mut RenderPipelineDescriptor,
    mesh_key: MeshPipelineKey,
    in_shadow_maps: ShadowMapStages,
) {
    dither_the_depth_prepass(descriptor, mesh_key);
    // Only a shadow map's key asks for unclipped depth: a camera's pipelines stay as they are.
    if !mesh_key.contains(MeshPipelineKey::UNCLIPPED_DEPTH_ORTHO) {
        return;
    }
    if in_shadow_maps.blends {
        crossfade_the_shadow_map(descriptor);
    }
    if in_shadow_maps.drawn == InShadowMaps::Thinned {
        thin_the_shadow_map(descriptor);
    }
}

/// Gives a crossfading depth-only prepass a fragment stage that discards the main pass's dithered
/// pixels. Bevy builds none for an opaque surface, and its fallback for a masked one does not
/// dither, so both tiers would write their whole depth; the main pass, which does dither, would
/// then fail its depth test wherever it discarded the nearer mesh: holes in the crossfade band.
/// With the normal or motion prepass Bevy's own fragment dithers (`PREPASS_FRAGMENT`).
fn dither_the_depth_prepass(descriptor: &mut RenderPipelineDescriptor, mesh_key: MeshPipelineKey) {
    if !mesh_key.contains(MeshPipelineKey::VISIBILITY_RANGE_DITHER)
        || !defines(descriptor, "PREPASS_PIPELINE")
        || defines(descriptor, "PREPASS_FRAGMENT")
    {
        return;
    }
    take_the_fragment_stage(descriptor);
}

/// Gives a shadow map's pipeline the crossfade of the picture, which Bevy leaves out there: while one
/// mesh gives way to the other, both would throw their whole shadow.
fn crossfade_the_shadow_map(descriptor: &mut RenderPipelineDescriptor) {
    let defs = ["VISIBILITY_RANGE_DITHER", BLENDED_SHADOW].map(Into::into);
    take_the_fragment_stage(descriptor)
        .shader_defs
        .extend(defs.clone());
    descriptor.vertex.shader_defs.extend(defs);
}

/// Gives a shadow map's pipeline the fragment stage that thins it.
fn thin_the_shadow_map(descriptor: &mut RenderPipelineDescriptor) {
    take_the_fragment_stage(descriptor)
        .shader_defs
        .push(THINNED_SHADOW.into());
}

/// The pipeline's fragment stage, run by the gardens' shader. Where Bevy built none, it gets one
/// with the vertex stage's defs.
fn take_the_fragment_stage(descriptor: &mut RenderPipelineDescriptor) -> &mut FragmentState {
    let vertex = &descriptor.vertex;
    let fragment = descriptor.fragment.get_or_insert_with(|| FragmentState {
        shader_defs: vertex.shader_defs.clone(),
        ..default()
    });
    fragment.shader = vertex.shader.clone();
    fragment
}

/// A species surface as its file gives it, with the wind on top, timed by `clock`.
pub(super) fn garden_material(
    surface: StandardMaterial,
    wind: WindUniform,
    clock: Handle<Image>,
) -> GardenMaterial {
    ExtendedMaterial {
        base: surface,
        extension: GardenWind {
            wind,
            times: clock,
            in_shadow_maps: InShadowMaps::Whole,
            blends_in_shadow_maps: false,
        },
    }
}

/// `material` for a plant whose meshes change in time: its shadow changes with the picture.
pub(super) fn blending_in_shadow_maps(mut material: GardenMaterial) -> GardenMaterial {
    material.extension.blends_in_shadow_maps = true;
    material
}

/// The twin of a plant's material: the same in every picture of a camera, and thinned in the sun's
/// shadow maps by the plant's tag.
pub(super) fn thinned_twin(plain: &GardenMaterial) -> GardenMaterial {
    let mut twin = plain.clone();
    twin.extension.in_shadow_maps = InShadowMaps::Thinned;
    twin
}

/// Whether `plain` is no longer as it was when `twin` was made from it, in what a new planting or
/// the hour writes: the wind, the light through the leaves and the glow.
pub(super) fn has_fallen_behind(twin: &GardenMaterial, plain: &GardenMaterial) -> bool {
    twin.extension.wind != plain.extension.wind
        || twin.base.diffuse_transmission != plain.base.diffuse_transmission
        || twin.base.emissive != plain.base.emissive
}

/// The two times the sway is drawn with. The clock's image holds each in a texel of its own, which
/// `garden_motion.wesl` finds by `WIND_NOW` and `WIND_BEFORE`.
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

    /// The image's texels: the bytes of each number, lowest in red. A card that filters no 32-bit
    /// floats can bind them, and the shader puts the number together again to the last bit.
    fn texels(self) -> [[u8; 4]; 2] {
        [self.now, self.before].map(f32::to_le_bytes)
    }

    fn image(self) -> Image {
        let texels = self.texels();
        let size = Extent3d {
            width: texels.len() as u32,
            height: 1,
            depth_or_array_layers: 1,
        };
        Image::new(
            size,
            TextureDimension::D2,
            texels.as_flattened().to_vec(),
            TextureFormat::Rgba8Unorm,
            RenderAssetUsages::default(),
        )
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
    /// The times the image was last given.
    held: Option<WindTimes>,
}

impl DrawnWind {
    /// Takes the frame about to be drawn and returns the times to write, if the image holds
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

    /// A frame drawn while the image was not on the GPU: no material that binds it could draw,
    /// so the next frame has none before it.
    fn miss_a_frame(&mut self) {
        *self = Self::default();
    }
}

/// The wind's time and the small image every garden material binds it from. A clock tick writes
/// that image in the render world and changes no asset: a changed material would mark its every
/// plant as changed.
#[derive(Resource)]
pub(super) struct WindClock {
    pub(super) seconds: f32,
    /// Whether the frame about to be drawn shows plants that the wind moves.
    pub(super) sways: bool,
    /// The image. Its name is older than the bindless material, which cannot take a buffer.
    pub(super) buffer: Handle<Image>,
}

impl FromWorld for WindClock {
    fn from_world(world: &mut World) -> Self {
        let seconds = 0.0_f32;
        let buffer = world
            .resource_mut::<Assets<Image>>()
            .add(WindTimes::still(seconds).image());
        Self {
            seconds,
            sways: false,
            buffer,
        }
    }
}

/// The frame the render world draws next, as the main world left the clock.
#[derive(Resource, Default)]
struct ExtractedWind(Option<(AssetId<Image>, WindFrame)>);

/// The shared clock and, with a renderer, the systems that write it to the GPU.
pub(super) fn add_wind_clock(app: &mut App) {
    if !app.world().contains_resource::<Assets<Image>>() {
        app.init_asset::<Image>();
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

/// Writes the frame's two times into the uploaded image in place, so the materials' bind groups
/// stay valid. One extraction comes before each render, also with pipelined rendering, so the
/// frame this system saw last is the frame drawn before this one.
fn write_the_times(
    wind: Res<ExtractedWind>,
    mut drawn: Local<DrawnWind>,
    images: Res<RenderAssets<GpuImage>>,
    queue: Res<RenderQueue>,
) {
    let Some((id, frame)) = wind.0 else {
        return;
    };
    let Some(gpu) = images.get(id) else {
        drawn.miss_a_frame();
        return;
    };
    if let Some(times) = drawn.next_frame(frame) {
        let texels = times.texels();
        let bytes = texels.as_flattened();
        queue.write_texture(
            gpu.texture.as_image_copy(),
            bytes,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes.len() as u32),
                rows_per_image: None,
            },
            gpu.texture_descriptor.size,
        );
    }
}

/// `GUST_AT_MOST` of `garden_motion.wesl`.
const GUST_AT_MOST: f32 = 2.41;
/// The shader's constants of the same names.
const HANGING_SWAY: f32 = 0.063;
const HANGING_SHORTEST_M: f32 = 0.25;

/// How far a unit of gust at a breeze of 1 bends a point of an upright plant `height_m` tall, as a
/// share of the point's height over the root.
fn upright_strength(height_m: f32) -> f32 {
    let t = ((height_m - 1.8) / (3.8 - 1.8)).clamp(0.0, 1.0);
    let tree = t * t * (3.0 - 2.0 * t);
    0.134 + (0.022 - 0.134) * tree
}

/// The same for a hanging plant `height_m` long, as a share of the point's distance from the hold.
fn hanging_strength(height_m: f32) -> f32 {
    HANGING_SWAY / height_m.max(HANGING_SHORTEST_M).sqrt()
}

fn strength(bounds: &SpeciesBounds, height_m: f32) -> f32 {
    if bounds.hangs() {
        hanging_strength(height_m)
    } else {
        upright_strength(height_m)
    }
}

/// The farthest a point of a mesh with `bounds`, drawn `height_m` tall, is bent, as a share of its
/// distance from the root: `capped` of `garden_motion.wesl`.
pub(super) fn farthest_bend_share(bounds: &SpeciesBounds, height_m: f32) -> f32 {
    GUST_AT_MOST * strength(bounds, height_m)
}

#[cfg(test)]
mod tests {
    use bevy::{
        asset::{AssetPath, uuid_handle},
        core_pipeline::core_3d::CORE_3D_DEPTH_FORMAT,
        render::render_resource::{
            BindlessDescriptor, BindlessIndex, BindlessResourceType, CompareFunction,
            DepthStencilState, VertexState,
            encase::internal::{WriteInto, Writer},
        },
    };

    use super::super::{
        casting::{MAP_STEPS, OWN_SHADE, PAINT_STEPS},
        layout::{Tier, discover_gardens_folder, read_release},
        planting::swaying_bounds,
    };
    use super::*;

    const GARDEN_STAGES: Handle<Shader> = uuid_handle!("0f6f5a52-3f57-4f0c-9a2e-6d3c1a7b9e01");
    const BEVY_FALLBACK: Handle<Shader> = uuid_handle!("0f6f5a52-3f57-4f0c-9a2e-6d3c1a7b9e02");

    /// `way_through_crown` of `garden_motion.wesl`.
    fn way_through_crown(in_crown: Vec3, radii: Vec3, to_sun: Vec3) -> f32 {
        let along = to_sun / radii;
        let a = along.dot(along);
        let b = in_crown.dot(along);
        let c = in_crown.dot(in_crown) - 1.0;
        let inside = b * b - a * c;
        if inside <= 0.0 {
            return 0.0;
        }
        let half_chord = inside.sqrt();
        let way = ((half_chord - b).max(0.0) - (-half_chord - b).max(0.0)) / a;
        way * to_sun.length()
    }

    /// The share of the sun that `own_shade` of `garden_motion.wesl` leaves at a place given from
    /// the crown's middle in its radii.
    fn sun_left(crown: &Crown, in_crown: Vec3, to_sun: Vec3) -> f32 {
        let way = way_through_crown(in_crown, crown.radii, to_sun);
        let t = ((way - crown.sun_to) / (crown.shade_from - crown.sun_to)).clamp(0.0, 1.0);
        1.0 - t * t * (3.0 - 2.0 * t)
    }

    /// `painted_share` of `garden_motion.wesl`.
    fn painted_share(tag: u32) -> f32 {
        tag.min(PAINT_STEPS) as f32 / PAINT_STEPS as f32
    }

    /// `own_shade` of `garden_motion.wesl` for a plant with `tag`, where the whole own shade leaves
    /// `under_the_whole` of the sun.
    fn sun_left_with(tag: u32, under_the_whole: f32) -> f32 {
        1.0 - painted_share(tag) * (1.0 - under_the_whole)
    }

    /// Bevy's `DITHER_THRESHOLD_MAP` (`pbr_functions.wesl`), which the shader takes from there.
    const DITHER_THRESHOLD_MAP: [u32; 4] = [0x0a02_0800, 0x060e_040c, 0x0901_0b03, 0x050d_070f];

    /// `empty_texels` of `garden_motion.wesl`.
    fn empty_texels(tag: u32) -> u32 {
        tag.max(PAINT_STEPS) - PAINT_STEPS
    }

    /// `is_thinned_away` of `garden_motion.wesl`.
    fn is_thinned_away(column: u32, row: u32, tag: u32) -> bool {
        let threshold = (DITHER_THRESHOLD_MAP[(row % 4) as usize] >> ((column % 4) * 8)) & 0xff;
        empty_texels(tag) + threshold >= MAP_STEPS
    }

    /// How many of each 4 by 4 texels of a thinned shadow map a plant with `tag` leaves empty.
    fn texels_left_empty(tag: u32) -> u32 {
        let empty = (0..MAP_STEPS).filter(|texel| is_thinned_away(texel % 4, texel / 4, tag));
        empty.count() as u32
    }

    /// The share of the sun that a thinned shadow map lets through to a leaf of a plant with `tag`,
    /// where the whole map lets through `under_the_whole`.
    fn map_lets_through(tag: u32, under_the_whole: f32) -> f32 {
        let filled = (MAP_STEPS - texels_left_empty(tag)) as f32 / MAP_STEPS as f32;
        1.0 - filled * (1.0 - under_the_whole)
    }

    #[test]
    fn the_crowns_shade_is_whole_while_the_map_fills_and_then_goes_with_the_tag() {
        for (tag, left) in [
            (OWN_SHADE, 0.2),
            (PAINT_STEPS, 0.2),
            (PAINT_STEPS / 2, 0.6),
            (0, 1.0),
        ] {
            assert!((sun_left_with(tag, 0.2) - left).abs() < 1e-6, "tag {tag}");
        }
    }

    #[test]
    fn a_thinned_map_leaves_a_texel_empty_for_each_step_of_the_tag_above_the_paints() {
        for tag in 0..=OWN_SHADE {
            assert_eq!(
                texels_left_empty(tag),
                tag.saturating_sub(PAINT_STEPS),
                "tag {tag}"
            );
        }
    }

    /// `sun_penumbra.wesl` multiplies the crown's painted shade by what the shadow map says, so a
    /// leaf that both darken must not have half of each at once.
    #[test]
    fn a_leaf_is_never_brighter_on_the_way_than_at_the_brighter_end() {
        const SHADES: [f32; 3] = [0.0, 0.5, 1.0];
        for (map_shade, paint_shade) in SHADES
            .into_iter()
            .flat_map(|map| SHADES.map(|paint| (map, paint)))
        {
            let sun = |tag| {
                sun_left_with(tag, 1.0 - paint_shade) * map_lets_through(tag, 1.0 - map_shade)
            };
            let (paint_alone, map_alone) = (1.0 - paint_shade, 1.0 - map_shade);
            let shades = format!("map {map_shade}, paint {paint_shade}");
            assert_eq!(sun(OWN_SHADE).to_bits(), paint_alone.to_bits(), "{shades}");
            assert_eq!(sun(0).to_bits(), map_alone.to_bits(), "{shades}");
            for tag in 0..=OWN_SHADE {
                let left = sun(tag);
                assert!(
                    left <= paint_alone.max(map_alone),
                    "{shades}, tag {tag}: {left}"
                );
            }
        }
    }

    /// The point of the crown's skin that the sun meets first.
    fn toward_the_sun(crown: &Crown, to_sun: Vec3) -> Vec3 {
        (to_sun / crown.radii).normalize()
    }

    #[test]
    fn a_crown_has_the_whole_sun_before_it_and_less_behind() {
        let suns = [Vec3::new(-3.0, 5.0, 2.0), Vec3::new(-3.0, 1.0, 2.0)].map(Vec3::normalize);
        for (species, crown) in &CROWNS {
            for to_sun in suns {
                let front = toward_the_sun(crown, to_sun);
                let left = [front, Vec3::ZERO, -front].map(|at| sun_left(crown, at, to_sun));
                assert_eq!(left[0].to_bits(), 1.0_f32.to_bits(), "{species}: {left:?}");
                assert!(left[1] >= left[2], "{species}: {left:?}");
                assert!(left[2] < 0.35, "{species}: {left:?}");
            }
        }
    }

    /// `in_model_units` of `garden_motion.wesl`.
    fn in_model_units(to_sun: Vec3, world_from_local: Mat4) -> Vec3 {
        let axes = [
            world_from_local.x_axis,
            world_from_local.y_axis,
            world_from_local.z_axis,
        ];
        let [x, y, z] = axes.map(Vec4::truncate);
        vec3(
            x.dot(to_sun) / x.dot(x),
            y.dot(to_sun) / y.dot(y),
            z.dot(to_sun) / z.dot(z),
        )
    }

    #[test]
    fn a_tree_turned_and_stretched_is_shaded_as_its_model_is() {
        let (_, crown) = &CROWNS[0];
        let to_sun = Vec3::new(-3.0, 5.0, 2.0).normalize();
        let at = -toward_the_sun(crown, to_sun) * 0.5;
        let model = way_through_crown(at, crown.radii, to_sun);
        for (turn, stretch) in [
            (0.0, Vec3::ONE),
            (0.7, Vec3::new(2.2, 1.0, 2.2)),
            (-2.4, Vec3::new(3.0, 7.0, 5.0)),
        ] {
            let stands = Mat4::from_scale_rotation_translation(
                stretch,
                Quat::from_rotation_y(turn),
                Vec3::new(40.0, 1600.0, -30.0),
            );
            // The sun that the tree has where the model has `to_sun`.
            let there = stands.transform_vector3(to_sun).normalize();
            let way = way_through_crown(at, crown.radii, in_model_units(there, stands));
            assert!(
                (way - model).abs() < 1e-5,
                "{turn} {stretch}: {way}, {model}"
            );
        }
    }

    #[test]
    fn both_shapes_of_the_holm_oak_are_shaded_by_one_crown() {
        let plain = WindUniform::new(1.0, BREEZE);
        let [upright, broad] =
            ["holm-oak", "holm-oak-wide"].map(|species| plain.with_crown_of(species));
        assert_eq!(upright, broad);
        assert_ne!(upright, plain);
    }

    #[test]
    fn a_species_with_a_crown_is_given_it_and_no_other_is() {
        let plain = WindUniform::new(1.0, BREEZE);
        for (species, crown) in &CROWNS {
            assert!(crown.radii.min_element() > 0.0, "{species}");
            assert!((0.0..crown.shade_from).contains(&crown.sun_to), "{species}");
            let shaded = plain.with_crown_of(species);
            assert_eq!(shaded.crown_middle, crown.middle, "{species}");
            assert_eq!(shaded.crown_radii, crown.radii, "{species}");
            assert_eq!(shaded.shade_from.to_bits(), crown.shade_from.to_bits());
        }
        assert_eq!(plain.with_crown_of("olive"), plain);
        assert_eq!(plain.shade_from.to_bits(), 0.0_f32.to_bits());
    }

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

    /// Whether a pipeline with `defs`, which Bevy built to write depth, still does so.
    fn writes_depth(defs: &[&'static str], mesh_key: MeshPipelineKey) -> bool {
        let mut descriptor = pipeline(defs);
        descriptor.depth_stencil = Some(DepthStencilState {
            format: CORE_3D_DEPTH_FORMAT,
            depth_write_enabled: Some(true),
            depth_compare: Some(CompareFunction::GreaterEqual),
            stencil: default(),
            bias: default(),
        });
        let as_bevy_built_it = descriptor.clone();

        leave_the_depth_to_the_prepass(&mut descriptor, mesh_key);

        let depth = descriptor.depth_stencil.as_mut().expect("still a depth");
        let writes = depth.depth_write_enabled == Some(true);
        depth.depth_write_enabled = Some(true);
        assert_eq!(descriptor, as_bevy_built_it, "nothing else changes");
        writes
    }

    #[test]
    fn the_light_pass_behind_a_depth_prepass_writes_no_depth_again() {
        let behind_a_prepass = MeshPipelineKey::DEPTH_PREPASS;
        for key in [
            behind_a_prepass,
            behind_a_prepass | MeshPipelineKey::MAY_DISCARD,
            behind_a_prepass | MeshPipelineKey::VISIBILITY_RANGE_DITHER,
        ] {
            assert!(!writes_depth(&["DEPTH_PREPASS"], key), "{key:?}");
        }
    }

    #[test]
    fn whatever_draws_the_first_depth_goes_on_writing_it() {
        for (name, defs, key) in [
            (
                "a light pass without a prepass",
                &[][..],
                MeshPipelineKey::MAY_DISCARD,
            ),
            (
                "the prepass itself",
                &["PREPASS_PIPELINE", "DEPTH_PREPASS"][..],
                MeshPipelineKey::DEPTH_PREPASS,
            ),
            (
                "a shadow map",
                &["PREPASS_PIPELINE", "DEPTH_PREPASS"][..],
                MeshPipelineKey::DEPTH_PREPASS | MeshPipelineKey::UNCLIPPED_DEPTH_ORTHO,
            ),
        ] {
            assert!(writes_depth(defs, key), "{name}");
        }
    }

    /// The stages of a pipeline with `defs` as the material leaves them.
    fn staged(
        defs: &[&'static str],
        mesh_key: MeshPipelineKey,
        in_shadow_maps: InShadowMaps,
    ) -> RenderPipelineDescriptor {
        let mut descriptor = pipeline(defs);
        let stages = ShadowMapStages {
            drawn: in_shadow_maps,
            blends: false,
        };
        add_the_gardens_stages(&mut descriptor, mesh_key, stages);
        descriptor
    }

    #[test]
    fn a_twin_is_its_plain_material_under_a_key_of_its_own() {
        let wind = WindUniform::new(2.0, BREEZE).with_crown_of("cypress");
        let plain = garden_material(StandardMaterial::default(), wind, Handle::default());

        let twin = thinned_twin(&plain);

        assert_eq!(plain.extension.in_shadow_maps, InShadowMaps::Whole);
        assert_eq!(twin.extension.in_shadow_maps, InShadowMaps::Thinned);
        assert_ne!(
            ShadowMapStages::from(&twin.extension),
            ShadowMapStages::from(&plain.extension)
        );
        assert_eq!(twin.extension.wind, plain.extension.wind);
        assert_eq!(twin.extension.times, plain.extension.times);
    }

    #[test]
    fn a_twins_shadow_map_gets_a_fragment_that_thins_it() {
        let descriptor = staged(
            &["PREPASS_PIPELINE"],
            MeshPipelineKey::UNCLIPPED_DEPTH_ORTHO,
            InShadowMaps::Thinned,
        );

        let fragment = descriptor.fragment.expect("a fragment stage to thin with");
        assert_eq!(fragment.shader, GARDEN_STAGES);
        assert_eq!(
            fragment.shader_defs,
            ["PREPASS_PIPELINE", THINNED_SHADOW].map(Into::into)
        );
        assert!(fragment.targets.is_empty(), "the output is depth alone");
        assert_eq!(
            descriptor.vertex,
            pipeline(&["PREPASS_PIPELINE"]).vertex,
            "the plant sways as ever"
        );
    }

    /// Bevy builds one for a masked leaf, and one on a card without unclipped depth.
    #[test]
    fn a_twins_map_fragment_takes_the_place_of_bevys_and_keeps_its_defs() {
        let mut descriptor = pipeline(&["PREPASS_PIPELINE"]);
        let defs = ["PREPASS_PIPELINE", "UNCLIPPED_DEPTH_ORTHO_EMULATION"];
        descriptor.fragment = Some(FragmentState {
            shader: BEVY_FALLBACK,
            shader_defs: defs.map(Into::into).to_vec(),
            ..default()
        });

        add_the_gardens_stages(
            &mut descriptor,
            MeshPipelineKey::UNCLIPPED_DEPTH_ORTHO,
            ShadowMapStages {
                drawn: InShadowMaps::Thinned,
                blends: false,
            },
        );

        let fragment = descriptor.fragment.expect("still a fragment stage");
        assert_eq!(fragment.shader, GARDEN_STAGES);
        assert_eq!(
            fragment.shader_defs,
            [defs[0], defs[1], THINNED_SHADOW].map(Into::into)
        );
    }

    #[test]
    fn a_camera_draws_a_twin_as_it_draws_the_plain_material() {
        let crossfading = MeshPipelineKey::VISIBILITY_RANGE_DITHER;
        for (name, defs, key) in [
            ("the main pass", &[][..], crossfading),
            (
                "a depth prepass",
                &["PREPASS_PIPELINE"][..],
                MeshPipelineKey::NONE,
            ),
            (
                "a crossfading one",
                &["PREPASS_PIPELINE", "VISIBILITY_RANGE_DITHER"][..],
                crossfading,
            ),
        ] {
            assert_eq!(
                staged(defs, key, InShadowMaps::Thinned),
                staged(defs, key, InShadowMaps::Whole),
                "{name}"
            );
        }
    }

    /// Both stages of the map need the defs: the vertex stage finds how far the plant's change has
    /// come, and the fragment stage leaves out that share of the texels.
    #[test]
    fn a_blending_materials_shadow_map_crossfades_whether_bevy_gave_it_a_fragment_or_not() {
        let bevys = FragmentState {
            shader: BEVY_FALLBACK,
            shader_defs: ["PREPASS_PIPELINE", "MAY_DISCARD"].map(Into::into).to_vec(),
            ..default()
        };
        let crossfade = ["VISIBILITY_RANGE_DITHER", BLENDED_SHADOW];
        for (drawn, thinned) in [
            (InShadowMaps::Whole, &[][..]),
            (InShadowMaps::Thinned, &[THINNED_SHADOW][..]),
        ] {
            for (given, own) in [
                (None, &["PREPASS_PIPELINE"][..]),
                (
                    Some(bevys.clone()),
                    &["PREPASS_PIPELINE", "MAY_DISCARD"][..],
                ),
            ] {
                let mut descriptor = pipeline(&["PREPASS_PIPELINE"]);
                descriptor.fragment = given;

                add_the_gardens_stages(
                    &mut descriptor,
                    MeshPipelineKey::UNCLIPPED_DEPTH_ORTHO,
                    ShadowMapStages {
                        drawn,
                        blends: true,
                    },
                );

                let vertex = pipeline(&["PREPASS_PIPELINE", crossfade[0], crossfade[1]]).vertex;
                assert_eq!(descriptor.vertex, vertex, "{drawn:?}");
                let fragment = descriptor.fragment.expect("a fragment stage to blend with");
                assert_eq!(fragment.shader, GARDEN_STAGES);
                let expected: Vec<_> = [own, &crossfade, thinned]
                    .concat()
                    .into_iter()
                    .map(Into::into)
                    .collect();
                assert_eq!(fragment.shader_defs, expected, "{drawn:?}");
            }
        }
    }

    #[test]
    fn a_camera_draws_a_blending_material_as_any_other() {
        for (defs, key) in [
            (&[][..], MeshPipelineKey::VISIBILITY_RANGE_DITHER),
            (&["PREPASS_PIPELINE"][..], MeshPipelineKey::NONE),
        ] {
            let mut blending = pipeline(defs);
            let stages = ShadowMapStages {
                drawn: InShadowMaps::Whole,
                blends: true,
            };
            add_the_gardens_stages(&mut blending, key, stages);
            assert_eq!(blending, staged(defs, key, InShadowMaps::Whole));
        }
    }

    #[test]
    fn the_twin_of_a_blending_material_blends_too() {
        let wind = WindUniform::new(2.0, BREEZE);
        let plain = garden_material(StandardMaterial::default(), wind, Handle::default());

        let twin = thinned_twin(&blending_in_shadow_maps(plain));

        assert_eq!(
            ShadowMapStages::from(&twin.extension),
            ShadowMapStages {
                drawn: InShadowMaps::Thinned,
                blends: true,
            }
        );
    }

    /// A stage in the maps would cost in every picture at rest.
    #[test]
    fn the_plain_materials_shadow_map_stays_as_bevy_built_it() {
        let descriptor = staged(
            &["PREPASS_PIPELINE"],
            MeshPipelineKey::UNCLIPPED_DEPTH_ORTHO,
            InShadowMaps::Whole,
        );

        assert_eq!(descriptor, pipeline(&["PREPASS_PIPELINE"]));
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
    fn an_image_uploaded_late_starts_with_both_times_alike() {
        let mut drawn = DrawnWind::default();
        drawn.miss_a_frame();
        drawn.miss_a_frame();

        assert_eq!(
            drawn.next_frame(swaying(10.0)),
            Some(WindTimes::still(10.0))
        );
    }

    #[test]
    fn a_lost_image_is_written_again_without_a_frame_before() {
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

    /// The number `wind_seconds` of the shader makes of a texel: each channel arrives as a share of
    /// 255, and `pack4x8unorm` rounds it back to its byte.
    fn as_the_shader_reads(texel: [u8; 4]) -> f32 {
        let channels = texel.map(|byte| f32::from(byte) / 255.0);
        f32::from_le_bytes(channels.map(|share| (0.5 + 255.0 * share).floor() as u8))
    }

    #[test]
    fn the_clocks_image_is_made_with_two_equal_times() {
        let mut world = World::new();
        world.init_resource::<Assets<Image>>();

        let clock = WindClock::from_world(&mut world);

        let image = world
            .resource::<Assets<Image>>()
            .get(&clock.buffer)
            .expect("the clock's image");
        let still = WindTimes::still(clock.seconds).texels();
        assert_eq!(image.data.as_deref(), Some(still.as_flattened()));
        assert_eq!(image.size(), UVec2::new(2, 1));
        assert_eq!(
            image.texture_descriptor.format,
            TextureFormat::Rgba8Unorm,
            "bytes as they are, not as colours"
        );
    }

    #[test]
    fn the_shader_gets_both_times_to_the_last_bit() {
        for now in [0.0, TICK, 1.0 / 3.0, 10.016, 4_321.987, 1.0e6 + 0.0625] {
            let before = now - 0.7 * TICK;

            let read = times(now, before).texels().map(as_the_shader_reads);

            assert_eq!(read.map(f32::to_bits), [now, before].map(f32::to_bits));
        }
    }

    fn bindless<M: AsBindGroup>() -> BindlessDescriptor {
        M::bindless_descriptor().expect("a bindless material")
    }

    #[test]
    fn the_winds_bindless_slots_and_bindings_lie_clear_of_the_standard_surfaces() {
        let (surface, wind) = (bindless::<StandardMaterial>(), bindless::<GardenWind>());

        let [surface_table] = &surface.index_tables[..] else {
            panic!("one index table for the surface");
        };
        let [wind_table] = &wind.index_tables[..] else {
            panic!("one index table for the wind");
        };
        assert!(surface_table.indices.end <= wind_table.indices.start);
        assert!(surface.resources.len() <= wind_table.indices.start.0 as usize);

        let bindings = |material: &BindlessDescriptor| -> Vec<u32> {
            let tables = material
                .index_tables
                .iter()
                .map(|table| table.binding_number.0);
            let buffers = material
                .buffers
                .iter()
                .map(|buffer| buffer.binding_number.0);
            tables.chain(buffers).collect()
        };
        let taken = bindings(&surface);
        assert_eq!(bindings(&wind), [100, 101]);
        assert!(!taken.contains(&100) && !taken.contains(&101), "{taken:?}");
    }

    #[test]
    fn a_garden_material_is_bindless_with_the_winds_values_and_times_in_its_own_slots() {
        let garden = bindless::<GardenMaterial>();

        let [_, wind_table] = &garden.index_tables[..] else {
            panic!("the surface's index table and the wind's");
        };
        assert_eq!(wind_table.indices, BindlessIndex(50)..BindlessIndex(53));
        assert_eq!(
            garden.resources[50..],
            [
                BindlessResourceType::DataBuffer,
                BindlessResourceType::Texture2d,
                BindlessResourceType::SamplerFiltering,
            ]
        );
    }

    /// See `GardenWind`: a card may have arrays of textures and none of buffers.
    #[test]
    fn the_wind_binds_only_what_a_card_that_binds_the_surface_can_bind() {
        let surface = bindless::<StandardMaterial>();

        for resource in bindless::<GardenWind>().resources.iter() {
            assert!(
                *resource == BindlessResourceType::None || surface.resources.contains(resource),
                "{resource:?}"
            );
        }
    }

    /// See `GardenWind`: on DirectX 12 the surface is not bindless, so the wind must not be either.
    /// Counted from the descriptor as Bevy's derive does, because `bindless_supported` needs a card.
    /// Apple's slabs are smaller.
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    #[test]
    fn directx_12_has_too_few_samplers_for_the_surface_and_for_the_wind() {
        /// `D3D12_MAX_SHADER_VISIBLE_SAMPLER_HEAP_SIZE`, the limit wgpu reports there.
        const DIRECTX_12_SAMPLERS: usize = 2048;

        fn samplers_needed<M: AsBindGroup>() -> usize {
            let slab = M::bindless_slot_count().expect("a bindless material");
            let arrays = bindless::<M>()
                .resources
                .iter()
                .filter(|resource| {
                    matches!(
                        resource,
                        BindlessResourceType::Texture2d | BindlessResourceType::SamplerFiltering
                    )
                })
                .count();
            arrays * slab.resolve() as usize
        }

        for (half, needed) in [
            ("the surface", samplers_needed::<StandardMaterial>()),
            ("the wind", samplers_needed::<GardenWind>()),
        ] {
            assert!(needed > DIRECTX_12_SAMPLERS, "{half} needs only {needed}");
        }
    }

    /// The bytes of one value in the array that the plants' materials share.
    const WIND_BYTES: usize = 96;

    /// The array as the card holds it for `materials`: Bevy's `#[data]` writes each material's
    /// values this way and sets them one behind the other.
    fn shared_array(materials: &[GardenWind]) -> Vec<u8> {
        let mut array = Vec::new();
        for material in materials {
            let values = WindUniform::from(material);
            let start = array.len();
            let mut writer = Writer::new(&values, &mut array, start).expect("a growing buffer");
            values.write_into(&mut writer);
        }
        array
    }

    /// Where the numbers of one value lie in its bytes: the breeze, the contact gain, the height,
    /// the edge of the shadows on leaves, the two bodies and their headings, then the crown's
    /// middle, `sun_to`, its radii and `shade_from` (`shader_check.rs` holds the places to the shader).
    const WIND_PLACES: [usize; 22] = [
        0, 4, 8, 12, 16, 20, 24, 32, 36, 40, 48, 52, 56, 60, 64, 68, 72, 76, 80, 84, 88, 92,
    ];

    fn numbers(held: &[u8]) -> [f32; 22] {
        WIND_PLACES.map(|at| f32::from_le_bytes(held[at..at + 4].try_into().expect("four bytes")))
    }

    /// The numbers the shader must find for a plant without a crown that no walker brushes, written
    /// out.
    fn written_out(breeze: f32, height: f32) -> [f32; 22] {
        let [x, y, z] = [0.0, -100_000.0, 0.0];
        let wind = [
            breeze, 0.0, height, 0.0, x, y, z, x, y, z, 1.0, 0.0, 1.0, 0.0,
        ];
        let mut numbers = [0.0; 22];
        numbers[..wind.len()].copy_from_slice(&wind);
        numbers
    }

    #[test]
    fn the_edge_of_shadows_on_leaves_has_its_own_place_in_the_shared_array() {
        let mut wind = WindUniform::new(2.0, 0.5);
        wind.leaf_shadow_softness = 1.0;
        let plant = GardenWind {
            wind,
            times: Handle::default(),
            in_shadow_maps: InShadowMaps::default(),
            blends_in_shadow_maps: false,
        };

        assert_eq!(numbers(&shared_array(&[plant]))[..4], [0.5, 0.0, 2.0, 1.0]);
    }

    #[test]
    fn a_tree_brings_its_crown_into_the_shared_array() {
        let (species, crown) = &CROWNS[1];
        let tree = GardenWind {
            wind: WindUniform::new(1.0, BREEZE).with_crown_of(species),
            times: Handle::default(),
            in_shadow_maps: InShadowMaps::default(),
            blends_in_shadow_maps: false,
        };

        let held = numbers(&shared_array(&[tree]));

        let ([mx, my, mz], [rx, ry, rz]) = (crown.middle.to_array(), crown.radii.to_array());
        assert_eq!(
            held[14..],
            [mx, my, mz, crown.sun_to, rx, ry, rz, crown.shade_from]
        );
    }

    /// A kind of plant, and the height the shader must find for it: below zero if it hangs.
    #[derive(Debug)]
    struct Kind {
        bounds: SpeciesBounds,
        height: f32,
    }

    /// Every one of `kinds` finds its own numbers in its slot of the shared array.
    fn assert_every_kind_keeps_its_wind(kinds: &[Kind]) {
        for breeze in [0.0, 1.0] {
            let materials: Vec<GardenWind> = kinds
                .iter()
                .map(|kind| {
                    let wind = WindUniform::of_species(&kind.bounds, breeze);
                    garden_material(StandardMaterial::default(), wind, Handle::default()).extension
                })
                .collect();

            let array = shared_array(&materials);

            assert_eq!(array.len(), kinds.len() * WIND_BYTES);
            for (slot, (kind, held)) in kinds.iter().zip(array.chunks(WIND_BYTES)).enumerate() {
                assert_eq!(
                    numbers(held),
                    written_out(breeze, kind.height),
                    "slot {slot}: {kind:?}"
                );
            }
        }
    }

    #[test]
    fn two_species_of_other_heights_one_of_them_hanging_keep_their_own_wind() {
        let shrub = SpeciesBounds {
            radius: 0.5,
            base: 0.0,
            height: 2.5,
        };
        let materials = [(shrub, BREEZE), (CURTAIN, 0.0)].map(|(bounds, breeze)| GardenWind {
            wind: WindUniform::of_species(&bounds, breeze),
            times: Handle::default(),
            in_shadow_maps: InShadowMaps::default(),
            blends_in_shadow_maps: false,
        });

        let array = shared_array(&materials);

        let held: Vec<_> = array.chunks(WIND_BYTES).map(numbers).collect();
        assert_eq!(held, [written_out(1.0, 2.5), written_out(0.0, -1.0)]);
    }

    #[test]
    fn many_made_kinds_keep_their_wind_in_the_shared_array() {
        // The share of its height below the origin, and the sign the shader must find: a kind with
        // more than a fifth below hangs.
        let dips = [
            (0.0, 1.0),
            (0.09, 1.0),
            (0.18, 1.0),
            (0.27, -1.0),
            (1.0, -1.0),
        ];
        let kinds: Vec<Kind> = (1..=408_u16)
            .zip(dips.into_iter().cycle())
            .map(|(kind, (dip, sign))| {
                let height = 0.037 * f32::from(kind);
                Kind {
                    bounds: SpeciesBounds {
                        radius: 0.3 * height,
                        base: -dip * height,
                        height,
                    },
                    height: sign * height,
                }
            })
            .collect();

        assert_every_kind_keeps_its_wind(&kinds);
    }

    #[test]
    #[ignore = "reads the installed gardens, or those beside AETHERFALL_CITY_DIR"]
    fn every_kind_of_the_installed_release_keeps_its_wind_in_the_shared_array() {
        let folder = discover_gardens_folder().expect("a gardens folder");
        let release = read_release(&folder).unwrap_or_else(|error| panic!("{error}"));
        let kinds: Vec<Kind> = release
            .species
            .values()
            .flat_map(|bounds| Tier::ALL.map(|tier| bounds.of(tier).copied()))
            .flatten()
            .map(|bounds| Kind {
                bounds,
                height: if bounds.base < -0.2 * bounds.height {
                    -bounds.height
                } else {
                    bounds.height
                },
            })
            .collect();
        assert!(!kinds.is_empty(), "no kinds in {}", folder.display());

        assert_every_kind_keeps_its_wind(&kinds);

        println!(
            "{} kinds with {} meshes keep their wind, {} meshes hang",
            release.species.len(),
            kinds.len(),
            kinds.iter().filter(|kind| kind.height < 0.0).count()
        );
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
    fn the_garden_shader_runs_in_the_vertex_stage_of_every_pass_and_lights_the_plants() {
        let path_of = |shader: ShaderRef| match shader {
            ShaderRef::Path(path) => Some(path.to_string()),
            ShaderRef::Default | ShaderRef::Handle(_) => None,
        };
        for shader in [
            GardenWind::vertex_shader(),
            GardenWind::prepass_vertex_shader(),
            GardenWind::deferred_vertex_shader(),
            GardenWind::fragment_shader(),
        ] {
            assert_eq!(path_of(shader).as_deref(), Some(SHADER_PATH));
        }
        assert!(GardenWind::enable_shadows() && GardenWind::enable_prepass());
    }

    #[test]
    fn the_watched_shader_is_the_one_the_plants_are_drawn_with() {
        let watched = AssetPath::from(Plants::PATH);

        assert!(matches!(
            GardenWind::vertex_shader(),
            ShaderRef::Path(path) if path == watched
        ));
    }

    /// `garden_motion.wesl`'s motion in Rust, for plants that no walker brushes.
    /// `the_shader_is_the_one_the_mirror_was_written_from` holds it to the shader.
    mod mirror {
        use bevy::prelude::*;

        use super::super::{GUST_AT_MOST, WindUniform, hanging_strength, upright_strength};

        pub(super) const HANGING_LAG_S_PER_M: f32 = 0.35;

        /// What holds a push to its farthest, given the plant's strength and the point's distance
        /// from the root.
        type Cap = fn(Vec2, f32, f32) -> Vec2;

        fn gust(p: Vec3, root: Vec3, weights: Vec2, seconds: f32) -> Vec2 {
            let u = seconds - root.xz().dot(Vec2::new(0.21, 0.11));
            let pulse = (0.64 * u).sin().max(0.0);
            let sway = 0.64 + 0.29 * (2.07 * u).sin() + 0.14 * (3.42 * u + root.z).sin();
            let air =
                Vec2::new(0.91, 0.34 + 0.3 * (0.46 * seconds).sin()) * (sway + 0.9 * pulse * pulse);
            let fine = (5.0 * seconds + p.dot(Vec3::new(3.2, 1.3, 1.8))).sin() * 0.15 * weights.y;
            air + Vec2::new(fine, -fine)
        }

        fn capped(push: Vec2, strength: f32, h: f32) -> Vec2 {
            push * (GUST_AT_MOST * strength * h / push.length().max(0.000001)).min(1.0)
        }

        fn upright(
            cap: Cap,
            p: Vec3,
            root: Vec3,
            plant_height: f32,
            weights: Vec2,
            breeze: f32,
            seconds: f32,
        ) -> Vec3 {
            let h = (p.y - root.y).max(0.0);
            let strength = upright_strength(plant_height);
            let drift =
                gust(p, root, weights, seconds) * breeze.clamp(0.0, 2.0) * strength * h * weights.x;
            let d = cap(drift, strength, h);
            p + Vec3::new(d.x, (h * h - d.dot(d)).max(0.0).sqrt() - h, d.y)
        }

        pub(super) fn off_the_rock(push: Vec2, outward: Vec2) -> Vec2 {
            let outward_part = push.dot(outward);
            let away = outward_part.max(0.0);
            let folded = away * away / push.length().max(0.000001);
            push + (folded - outward_part) * outward
        }

        fn hanging(
            cap: Cap,
            p: Vec3,
            world_from_local: Mat4,
            plant_height: f32,
            weights: Vec2,
            breeze: f32,
            seconds: f32,
        ) -> Vec3 {
            let root = world_from_local.w_axis.truncate();
            let across = world_from_local.x_axis.xz().normalize();
            let outward = world_from_local.z_axis.xz().normalize();
            let h = (p.y - root.y).abs();
            let lag = (p.xz() - root.xz()).dot(across) * HANGING_LAG_S_PER_M * weights.x;
            let strength = hanging_strength(plant_height);
            let drift = gust(p, root, weights, seconds - lag)
                * breeze.clamp(0.0, 2.0)
                * strength
                * h
                * weights.x;
            let d = cap(off_the_rock(drift, outward), strength, h);
            let kept = h - (h * h - d.dot(d)).max(0.0).sqrt();
            let lift = if p.y > root.y { -kept } else { kept };
            p + Vec3::new(d.x, lift, d.y)
        }

        /// The constant part of [`gust`].
        const MEAN_GUST: Vec2 = Vec2::new(0.64 * 0.91, 0.64 * 0.34);

        pub(super) fn in_the_mean_pose(
            world: Vec3,
            world_from_local: Mat4,
            wind: WindUniform,
            bend: f32,
        ) -> Vec3 {
            let up = world.y - world_from_local.w_axis.y;
            let plant_height =
                wind.model_height.abs() * world_from_local.y_axis.truncate().length();
            let gust_by_bend = MEAN_GUST * wind.breeze.clamp(0.0, 2.0) * bend;
            if wind.model_height < 0.0 {
                let h = up.abs();
                let strength = hanging_strength(plant_height);
                let outward = world_from_local.z_axis.xz().normalize();
                let push = off_the_rock(gust_by_bend * strength * h, outward);
                let d = capped(push, strength, h);
                let kept = h - (h * h - d.dot(d)).max(0.0).sqrt();
                return world + Vec3::new(d.x, -up.signum() * kept, d.y);
            }
            let h = up.max(0.0);
            let strength = upright_strength(plant_height);
            let d = capped(gust_by_bend * strength * h, strength, h);
            world + Vec3::new(d.x, (h * h - d.dot(d)).max(0.0).sqrt() - h, d.y)
        }

        pub(super) fn swayed(
            world: Vec3,
            world_from_local: Mat4,
            wind: WindUniform,
            weights: Vec2,
            seconds: f32,
        ) -> Vec3 {
            moved_through(capped, world, world_from_local, wind, weights, seconds)
        }

        /// The same with nothing to hold the push.
        pub(super) fn swayed_without_cap(
            world: Vec3,
            world_from_local: Mat4,
            wind: WindUniform,
            weights: Vec2,
            seconds: f32,
        ) -> Vec3 {
            let free: Cap = |push, _, _| push;
            moved_through(free, world, world_from_local, wind, weights, seconds)
        }

        fn moved_through(
            cap: Cap,
            world: Vec3,
            world_from_local: Mat4,
            wind: WindUniform,
            weights: Vec2,
            seconds: f32,
        ) -> Vec3 {
            let plant_height =
                wind.model_height.abs() * world_from_local.y_axis.truncate().length();
            if wind.model_height < 0.0 {
                return hanging(
                    cap,
                    world,
                    world_from_local,
                    plant_height,
                    weights,
                    wind.breeze,
                    seconds,
                );
            }
            let root = world_from_local.w_axis.truncate();
            upright(
                cap,
                world,
                root,
                plant_height,
                weights,
                wind.breeze,
                seconds,
            )
        }
    }

    /// A species mesh standing in the world.
    #[derive(Clone, Copy)]
    struct Standing {
        bounds: SpeciesBounds,
        scale: Vec3,
        world_from_local: Mat4,
        wind: WindUniform,
    }

    impl Standing {
        fn new(bounds: SpeciesBounds, scale: Vec3, yaw: f32, breeze: f32) -> Self {
            let root = Vec3::new(-346.0, 1_580.0, 212.0);
            Self {
                bounds,
                scale,
                world_from_local: Mat4::from_scale_rotation_translation(
                    scale,
                    Quat::from_rotation_y(yaw),
                    root,
                ),
                wind: WindUniform::of_species(&bounds, breeze),
            }
        }

        fn rest(&self, point: Vec3) -> Vec3 {
            self.world_from_local.transform_point3(point)
        }

        fn swayed(&self, point: Vec3, weights: Vec2, seconds: f32) -> Vec3 {
            mirror::swayed(
                self.rest(point),
                self.world_from_local,
                self.wind,
                weights,
                seconds,
            )
        }

        fn swayed_without_cap(&self, point: Vec3, weights: Vec2, seconds: f32) -> Vec3 {
            mirror::swayed_without_cap(
                self.rest(point),
                self.world_from_local,
                self.wind,
                weights,
                seconds,
            )
        }

        /// How far the wind has moved the mesh point, in metres.
        fn moved(&self, point: Vec3, weights: Vec2, seconds: f32) -> Vec3 {
            self.swayed(point, weights, seconds) - self.rest(point)
        }

        /// The ground direction of the mesh's +Z, away from what a hanging plant hangs before.
        fn outward(&self) -> Vec2 {
            self.world_from_local.z_axis.xz().normalize()
        }
    }

    /// An ivy curtain's bounds: mesh units, holding on at its origin and hanging one unit down.
    const CURTAIN: SpeciesBounds = SpeciesBounds {
        radius: 0.22,
        base: -1.0,
        height: 1.0,
    };
    /// Its free end, in the middle of its width.
    const FREE_END: Vec3 = Vec3::new(0.0, -1.0, 0.05);
    /// The wind weights of a free end without flutter: the whole bend.
    const WHOLE_BEND: Vec2 = Vec2::new(1.0, 0.0);
    /// A curtain 6 m long and about 7 m wide.
    const SIX_METRES: Vec3 = Vec3::new(18.0, 6.0, 18.0);
    /// A strand 1 m long.
    const ONE_METRE: Vec3 = Vec3::splat(1.0);

    fn curtain(yaw: f32, breeze: f32) -> Standing {
        Standing::new(CURTAIN, SIX_METRES, yaw, breeze)
    }

    /// Two minutes of the clock, a quarter second apart.
    fn two_minutes() -> impl Iterator<Item = f32> {
        (0..480).map(|step| step as f32 * 0.25)
    }

    fn every_quarter_of_the_compass() -> impl Iterator<Item = f32> {
        (0..8).map(|step| step as f32 * std::f32::consts::FRAC_PI_4)
    }

    /// The points of a hanging mesh, from a little above its hold to its free end, with the bend
    /// growing down the plant.
    fn curtain_points() -> impl Iterator<Item = (Vec3, Vec2)> {
        [0.05, 0.0, -0.1, -0.5, -1.0]
            .into_iter()
            .flat_map(|y| [-0.2, -0.05, 0.0, 0.11, 0.2].map(|x| Vec3::new(x, y, 0.08)))
            .flat_map(|point| {
                [0.0, 1.0].map(|flutter| (point, Vec2::new((-point.y).max(0.0), flutter)))
            })
    }

    /// The deformation as it was before plants could hang.
    fn before_plants_could_hang(p: Vec3, standing: &Standing, weights: Vec2, seconds: f32) -> Vec3 {
        let root = standing.world_from_local.w_axis.truncate();
        let plant_height =
            standing.bounds.height * standing.world_from_local.y_axis.truncate().length();
        let h = (p.y - root.y).max(0.0);
        let t = ((plant_height - 1.8) / (3.8 - 1.8)).clamp(0.0, 1.0);
        let tree = t * t * (3.0 - 2.0 * t);
        let u = seconds - root.xz().dot(Vec2::new(0.21, 0.11));
        let pulse = (0.64 * u).sin().max(0.0);
        let sway = 0.64 + 0.29 * (2.07 * u).sin() + 0.14 * (3.42 * u + root.z).sin();
        let air =
            Vec2::new(0.91, 0.34 + 0.3 * (0.46 * seconds).sin()) * (sway + 0.9 * pulse * pulse);
        let fine = (5.0 * seconds + p.dot(Vec3::new(3.2, 1.3, 1.8))).sin() * 0.15 * weights.y;
        let drift = (air + Vec2::new(fine, -fine))
            * standing.wind.breeze.clamp(0.0, 2.0)
            * (0.134 + (0.022 - 0.134) * tree)
            * h
            * weights.x;
        let d = drift * (0.51 * h / drift.length().max(0.0001)).min(1.0);
        p + Vec3::new(d.x, (h * h - d.dot(d)).max(0.0).sqrt() - h, d.y)
    }

    #[test]
    fn upright_plants_sway_bit_for_bit_as_they_did() {
        // A plant on its origin, and a strip with small parts below it.
        let on_the_ground = SpeciesBounds {
            radius: 0.5,
            base: 0.002,
            height: 1.0,
        };
        let dipping = SpeciesBounds {
            base: -0.08,
            ..on_the_ground
        };
        let points = [-0.08, -0.01, 0.0, 0.3, 1.0].map(|y| Vec3::new(0.3, y, -0.4));
        for (bounds, height_m, breeze, yaw) in [on_the_ground, dipping]
            .into_iter()
            .flat_map(|bounds| [0.6, 3.0, 12.0].map(|height| (bounds, height)))
            .flat_map(|(bounds, height)| [0.0, 0.5, BREEZE].map(|breeze| (bounds, height, breeze)))
            .flat_map(|(bounds, height, breeze)| {
                every_quarter_of_the_compass().map(move |yaw| (bounds, height, breeze, yaw))
            })
        {
            let standing = Standing::new(bounds, Vec3::splat(height_m), yaw, breeze);
            for (point, seconds) in points
                .into_iter()
                .flat_map(|point| two_minutes().step_by(7).map(move |at| (point, at)))
            {
                let weights = Vec2::new(0.8, 0.6);
                let now = standing.swayed(point, weights, seconds);
                let before =
                    before_plants_could_hang(standing.rest(point), &standing, weights, seconds);
                assert_eq!(
                    now.to_array().map(f32::to_bits),
                    before.to_array().map(f32::to_bits),
                    "{bounds:?} {height_m} m, breeze {breeze}, {point} at {seconds}"
                );
            }
        }
    }

    #[test]
    fn a_hanging_plants_hold_and_what_lies_on_the_rock_stand_still_while_its_end_moves() {
        let standing = curtain(0.7, BREEZE);
        let at_the_hold = Vec3::new(0.2, 0.0, 0.0);
        let on_the_rock = Vec3::new(-0.1, -0.6, 0.0);
        let mut furthest: f32 = 0.0;
        for seconds in two_minutes() {
            assert_eq!(
                standing.moved(at_the_hold, Vec2::new(0.0, 1.0), seconds),
                Vec3::ZERO
            );
            assert_eq!(
                standing.moved(on_the_rock, Vec2::new(0.0, 1.0), seconds),
                Vec3::ZERO
            );
            furthest = furthest.max(standing.moved(FREE_END, WHOLE_BEND, seconds).length());
        }
        assert!(furthest > 0.15, "the free end moved {furthest} m at most");
    }

    /// Points across the whole width of a curtain's free end, without and with leaf flutter.
    fn across_the_free_end() -> impl Iterator<Item = (Vec3, Vec2)> {
        [-1.0, -0.5, 0.0, 0.5, 1.0]
            .map(|side| Vec3::new(side * CURTAIN.radius, FREE_END.y, FREE_END.z))
            .into_iter()
            .flat_map(|point| [0.0, 1.0].map(|flutter| (point, Vec2::new(1.0, flutter))))
    }

    /// The moves of the free end of a curtain of `scale` at yaws 5 degrees apart, in the default
    /// breeze: fine enough to find the yaw that it swings furthest at.
    fn free_end_moves(scale: Vec3) -> Vec<Vec3> {
        (0..72)
            .map(|step| (step as f32 * 5.0).to_radians())
            .map(|yaw| Standing::new(CURTAIN, scale, yaw, BREEZE))
            .flat_map(|standing| {
                across_the_free_end().flat_map(move |(point, weights)| {
                    two_minutes().map(move |at| standing.moved(point, weights, at))
                })
            })
            .collect()
    }

    fn sideways(moves: &[Vec3]) -> Vec<f32> {
        let mut lengths: Vec<f32> = moves.iter().map(|moved| moved.xz().length()).collect();
        lengths.sort_by(f32::total_cmp);
        lengths
    }

    #[test]
    fn the_free_end_of_a_6_m_curtain_moves_at_most_0_35_m_and_a_shorter_one_less() {
        let long = free_end_moves(SIX_METRES);
        let short = sideways(&free_end_moves(ONE_METRE));

        assert!(
            long.iter().all(|moved| moved.y >= 0.0),
            "the hanging end is lifted, never lowered"
        );
        assert!(long.iter().any(|moved| moved.y > 0.003));
        let furthest = long.iter().map(|moved| moved.length()).fold(0.0, f32::max);
        assert!((0.25..=0.35).contains(&furthest), "at most {furthest} m");
        let long = sideways(&long);
        let usual = long[long.len() / 2];
        assert!((0.07..0.2).contains(&usual), "usually {usual} m");
        let short = short[short.len() - 1];
        assert!(short < 0.5 * furthest, "the short one moves {short} m");
    }

    #[test]
    fn a_push_into_the_rock_is_taken_away_and_one_out_of_it_or_along_it_stays() {
        let outward = Vec2::new(0.6, 0.8);
        let (out, along) = (0.3 * outward, 0.3 * outward.perp());
        let off_the_rock = |push| mirror::off_the_rock(push, outward);

        for (push, left, what) in [
            (-out, Vec2::ZERO, "straight in"),
            (out, out, "straight out"),
            (along, along, "along the rock"),
            (along - out, along, "in at an angle"),
        ] {
            let folded = off_the_rock(push);
            assert!(folded.abs_diff_eq(left, 1e-6), "{what}: {folded}");
        }
    }

    #[test]
    fn the_fold_off_the_rock_has_no_kink_where_a_push_turns_outward() {
        // The push's part out of the rock, for a push with `outward_part` toward there and a
        // steady part along it.
        let folded = |outward_part| mirror::off_the_rock(Vec2::new(0.2, outward_part), Vec2::Y).y;
        let step = 1e-3;

        let inward_slope = (folded(0.0) - folded(-step)) / step;
        let outward_slope = (folded(step) - folded(0.0)) / step;

        assert!(inward_slope.abs() < 0.01, "{inward_slope}");
        assert!(outward_slope.abs() < 0.01, "{outward_slope}");
    }

    #[test]
    fn a_curtain_that_the_wind_blows_into_the_rock_swings_along_it_and_not_out() {
        // Its local +Z looks west, against the wind.
        let standing = curtain(-std::f32::consts::FRAC_PI_2, BREEZE);
        let outward = standing.outward();
        let (mut lowest, mut highest) = (f32::MAX, f32::MIN);

        for seconds in two_minutes() {
            let moved = standing.moved(FREE_END, WHOLE_BEND, seconds).xz();
            assert!(moved.dot(outward) < 1e-3, "{seconds}: {moved}");
            let along = moved.dot(outward.perp());
            (lowest, highest) = (lowest.min(along), highest.max(along));
        }

        let swing = highest - lowest;
        assert!(swing > 0.12, "it swings {swing} m along the rock");
    }

    #[test]
    fn no_point_of_a_hanging_plant_goes_behind_its_place_toward_the_rock() {
        for standing in every_quarter_of_the_compass()
            .flat_map(|yaw| [BREEZE, 2.0].map(|breeze| curtain(yaw, breeze)))
        {
            for (point, weights) in curtain_points() {
                for seconds in two_minutes() {
                    let out = standing
                        .moved(point, weights, seconds)
                        .xz()
                        .dot(standing.outward());
                    assert!(out >= -1e-3, "{point} at {seconds}: {out} m");
                }
            }
        }
    }

    /// The furthest two mesh points come to moving differently.
    fn furthest_apart(standing: &Standing, points: [Vec3; 2], weights: Vec2) -> f32 {
        two_minutes()
            .map(|at| {
                let [one, other] = points.map(|point| standing.moved(point, weights, at));
                one.distance(other)
            })
            .fold(0.0, f32::max)
    }

    /// The furthest either of two mesh points moves.
    fn furthest_moved(standing: &Standing, points: [Vec3; 2], weights: Vec2) -> f32 {
        two_minutes()
            .flat_map(|at| points.map(|point| standing.moved(point, weights, at).length()))
            .fold(0.0, f32::max)
    }

    #[test]
    fn the_shoots_across_a_curtain_do_not_swing_as_one_board() {
        let standing = curtain(0.0, BREEZE);

        let at_the_ends = [-0.19, 0.19].map(|x| Vec3::new(x, -1.0, 0.05));
        let near_the_hold = [-0.19, 0.19].map(|x| Vec3::new(x, -0.05, 0.05));

        let swinging = furthest_apart(&standing, at_the_ends, WHOLE_BEND);
        assert!(swinging > 0.08, "{swinging} m apart");
        let held_weights = Vec2::new(0.05, 0.0);
        let held = furthest_apart(&standing, near_the_hold, held_weights);
        let moved = furthest_moved(&standing, near_the_hold, held_weights);
        assert!(
            held < 0.2 * moved,
            "{held} m apart where {moved} m is moved"
        );
    }

    /// A step of a fast screen's clock.
    const FAST_FRAME: f32 = 1.0 / 240.0;

    #[test]
    fn a_hanging_plant_moves_without_a_jump_in_time_or_across_its_width() {
        for yaw in every_quarter_of_the_compass() {
            let standing = curtain(yaw, 2.0);
            let mut before = standing.moved(FREE_END, WHOLE_BEND, 0.0);
            let mut travelled = 0.0;
            for frame in 1..4_800 {
                let now = standing.moved(FREE_END, WHOLE_BEND, frame as f32 * FAST_FRAME);
                let step = now.distance(before);
                assert!(step < 0.004, "yaw {yaw}, frame {frame}: {step} m");
                travelled += step;
                before = now;
            }
            assert!(travelled > 0.5, "yaw {yaw}: the end stood still");
            // A centimetre apart across the width.
            let neighbours = [0.1, 0.1 + 0.01 / SIX_METRES.x].map(|x| Vec3::new(x, -1.0, 0.05));
            let apart = furthest_apart(&standing, neighbours, WHOLE_BEND);
            assert!(apart < 0.005, "yaw {yaw}: neighbours {apart} m apart");
        }
    }

    /// Every one of the mesh's `points`, blown about for two minutes, stays in the box that the
    /// gardens cull the plant by. A mesh that starts over its root is bent down toward the root's
    /// height, so there the root counts as the box's floor.
    fn assert_the_box_holds(standing: &Standing, points: impl IntoIterator<Item = (Vec3, Vec2)>) {
        let bounds = swaying_bounds(&standing.bounds, standing.scale);
        let local_from_world = standing.world_from_local.inverse();
        let root = standing.world_from_local.w_axis.truncate();
        let mut lowest = Vec3::from(bounds.min());
        lowest.y = lowest.y.min(0.0);
        let (lowest, highest) = (lowest - 1e-3, Vec3::from(bounds.max()) + 1e-3);
        for (point, weights) in points {
            for seconds in two_minutes() {
                let from_the_root = standing.swayed(point, weights, seconds) - root;
                let swayed = local_from_world.transform_vector3(from_the_root);
                assert!(
                    swayed.cmpge(lowest).all() && swayed.cmple(highest).all(),
                    "{:?} scaled {}: {point} at {seconds} goes to {swayed}",
                    standing.bounds,
                    standing.scale
                );
            }
        }
    }

    #[test]
    fn the_swaying_bounds_hold_a_hanging_plant_in_a_storm() {
        for scale in [SIX_METRES, ONE_METRE, Vec3::splat(0.2)] {
            for yaw in every_quarter_of_the_compass() {
                let standing = Standing::new(CURTAIN, scale, yaw, 2.0);
                let points = [-CURTAIN.radius, CURTAIN.radius]
                    .into_iter()
                    .flat_map(|x| [-1.0, -0.5, 0.0].map(|y| Vec3::new(x, y, 0.0)))
                    .map(|point| (point, Vec2::new(-point.y, 1.0)));
                assert_the_box_holds(&standing, points);
            }
        }
    }

    /// A mesh a unit tall of each habit: on its root, dipping under it, starting well over it, a
    /// mat with bunches under it and a curtain.
    const HABITS: [SpeciesBounds; 5] = [
        SpeciesBounds {
            radius: 0.5,
            base: 0.002,
            height: 1.0,
        },
        SpeciesBounds {
            radius: 0.5,
            base: -0.08,
            height: 1.0,
        },
        SpeciesBounds {
            radius: 0.5,
            base: 0.45,
            height: 1.0,
        },
        SpeciesBounds {
            radius: 0.5,
            base: -0.6,
            height: 1.0,
        },
        CURTAIN,
    ];
    const HEIGHTS_M: [f32; 6] = [0.2, 0.6, 1.8, 2.8, 6.0, 20.0];

    /// Each habit at each height, turned every way, narrower than it is tall.
    fn every_plant(breeze: f32) -> impl Iterator<Item = Standing> {
        HABITS
            .into_iter()
            .flat_map(|bounds| HEIGHTS_M.map(|height_m| (bounds, height_m)))
            .flat_map(move |(bounds, height_m)| {
                let scale = Vec3::new(0.5 * height_m, height_m, 0.5 * height_m);
                every_quarter_of_the_compass()
                    .map(move |yaw| Standing::new(bounds, scale, yaw, breeze))
            })
    }

    /// Two far corners of the mesh's box at its foot, middle and top, with the whole bend and
    /// flutter.
    fn corners(bounds: SpeciesBounds) -> impl Iterator<Item = (Vec3, Vec2)> {
        [-bounds.radius, bounds.radius]
            .into_iter()
            .flat_map(move |side| {
                [0.0, 0.5, 1.0].map(|up| {
                    let point = Vec3::new(side, bounds.base + up * bounds.height, side);
                    (point, Vec2::ONE)
                })
            })
    }

    #[test]
    fn the_swaying_bounds_hold_every_plant_in_the_wind_and_in_twice_the_wind() {
        for standing in [BREEZE, 2.0].into_iter().flat_map(every_plant) {
            assert_the_box_holds(&standing, corners(standing.bounds));
        }
    }

    /// Whether the cap changes where any corner of the plant is at any time.
    fn the_cap_touches(standing: &Standing) -> bool {
        corners(standing.bounds).any(|(point, weights)| {
            two_minutes().any(|seconds| {
                let held = standing.swayed(point, weights, seconds);
                let free = standing.swayed_without_cap(point, weights, seconds);
                held.to_array().map(f32::to_bits) != free.to_array().map(f32::to_bits)
            })
        })
    }

    #[test]
    fn the_cap_never_touches_the_plain_wind_and_does_hold_a_stronger_one() {
        for standing in every_plant(BREEZE) {
            assert!(
                !the_cap_touches(&standing),
                "{:?} scaled {}",
                standing.bounds,
                standing.scale
            );
        }
        assert!(every_plant(2.0).any(|standing| the_cap_touches(&standing)));
    }

    /// What the steps of `sway` in `tools/sun_record/record.c` give for points right over or under the
    /// root, worked out line by line in a script and not by the recorder itself: the model's height
    /// (below 0 it hangs), its scale, its turn, how far up the point is, its bend, and how far it is
    /// moved.
    #[test]
    fn the_mean_pose_is_the_one_in_which_the_suns_shadows_are_recorded() {
        const RECORDED: [(f32, f32, f32, f32, f32, [f32; 3]); 7] = [
            (1.0, 0.5, 0.0, 0.5, 1.0, [0.03902, -0.00174, 0.01458]),
            (1.0, 2.8, 0.7, 2.0, 1.0, [0.09085, -0.00235, 0.03395]),
            (1.0, 12.0, -2.4, 9.0, 0.6, [0.06919, -0.00030, 0.02585]),
            (-1.0, 6.0, 0.0, -6.0, 1.0, [0.08987, 0.00068, 0.01175]),
            (-1.0, 6.0, 2.2, -6.0, 1.0, [0.07069, 0.00060, 0.04755]),
            (-1.0, 1.0, 1.3, -0.8, 0.5, [0.01462, 0.00015, 0.00547]),
            (-1.0, 1.0, 0.7, 0.1, 1.0, [0.00339, -0.00006, 0.00103]),
        ];
        // At the city's height a float steps by an eighth of a millimetre.
        const ROUNDING_M: f32 = 2.0e-4;
        let root = Vec3::new(-346.0, 1_580.0, 212.0);
        for (model_height, high, yaw, up, bend, moved) in RECORDED {
            let stands = Mat4::from_scale_rotation_translation(
                Vec3::splat(high),
                Quat::from_rotation_y(yaw),
                root,
            );
            let wind = WindUniform::new(model_height, BREEZE);
            let rest = root + Vec3::Y * up;

            let found = mirror::in_the_mean_pose(rest, stands, wind, bend) - rest;

            assert!(
                found.abs_diff_eq(Vec3::from_array(moved), ROUNDING_M),
                "{model_height} by {high}, {up} m up: {found}, recorded {moved:?}"
            );
        }
    }

    /// The table above was made with these steps of the recorder.
    #[test]
    fn the_recorder_stands_the_plants_as_it_did() {
        let recorder = include_str!("../../../../../../tools/sun_record/record.c");
        for step in [
            "float push = wind->sway * fminf(fmaxf(wind->breeze, 0), 2) * strength * h * bend;",
            "float outward_east = sinf(plant->yaw), outward_south = cosf(plant->yaw);",
            "float folded = away * away / fmaxf(1e-6f, hypotf(east, south));",
            "float left = sqrtf(fmaxf(0, h * h - east * east - south * south));",
            "point[1] += hangs && up < 0 ? h - left : left - h;",
        ] {
            assert!(recorder.contains(step), "the recorder changed: {step}");
        }
    }

    /// The box and the mirror share these two, so only written numbers can show a slip in them.
    #[test]
    fn a_plants_strength_falls_with_its_height_as_the_shader_has_it() {
        for (height_m, strength) in [(0.5, 0.134), (1.8, 0.134), (2.8, 0.078), (3.8, 0.022)] {
            assert!((upright_strength(height_m) - strength).abs() < 1e-6);
        }
        for (height_m, strength) in [(0.1, 0.126), (0.25, 0.126), (1.0, 0.063), (4.0, 0.0315)] {
            assert!((hanging_strength(height_m) - strength).abs() < 1e-6);
        }
    }

    /// The times above are samples; this is the most that the gust's numbers can add up to.
    #[test]
    fn the_cap_lies_just_over_the_strongest_gust() {
        let sway_at_most = 0.64 + 0.29 + 0.14 + 0.9;
        let air = Vec2::new(0.91, 0.34 + 0.3) * sway_at_most;
        let strongest = air.length() + Vec2::splat(0.15).length();

        assert!(
            (strongest..strongest + 0.01).contains(&GUST_AT_MOST),
            "{strongest}"
        );
    }

    #[test]
    fn a_hanging_species_tells_the_shader_by_the_sign_of_its_height() {
        let upright = SpeciesBounds {
            base: -0.08,
            ..CURTAIN
        };
        assert_eq!(WindUniform::of_species(&CURTAIN, BREEZE).model_height, -1.0);
        assert_eq!(WindUniform::of_species(&upright, BREEZE).model_height, 1.0);
    }

    /// The shader's functions that `mirror` and the crown's tests repeat, as they were when those
    /// were written. A change to one of them is made there too, and then here. The constants are checked by their
    /// values.
    const MIRRORED_FUNCTIONS: [&str; 12] = [
        r"fn painted_share(tag: u32) -> f32 {
    return f32(min(tag, PAINT_STEPS)) / f32(PAINT_STEPS);
}",
        r"fn empty_texels(tag: u32) -> u32 {
    return max(tag, PAINT_STEPS) - PAINT_STEPS;
}",
        r"fn is_thinned_away(texel: vec4<f32>, tag: u32) -> bool {
    let coords = vec2<u32>(floor(texel.xy)) % 4u;
    let threshold = (DITHER_THRESHOLD_MAP[coords.y] >> (coords.x * 8u)) & 0xffu;
    return empty_texels(tag) + threshold >= MAP_STEPS;
}",
        r"fn in_model_units(to_sun: vec3<f32>, instance: u32) -> vec3<f32> {
    let world_from_local = mesh_functions::get_world_from_local(instance);
    let x = world_from_local[0].xyz;
    let y = world_from_local[1].xyz;
    let z = world_from_local[2].xyz;
    return vec3<f32>(dot(x, to_sun) / dot(x, x), dot(y, to_sun) / dot(y, y),
                     dot(z, to_sun) / dot(z, z));
}",
        r"fn way_through_crown(in_crown: vec3<f32>, crown_radii: vec3<f32>, to_sun: vec3<f32>) -> f32 {
    let along = to_sun / crown_radii;
    let a = dot(along, along);
    let b = dot(in_crown, along);
    let c = dot(in_crown, in_crown) - 1.0;
    let inside = b * b - a * c;
    if inside <= 0.0 {
        return 0.0;
    }
    let half_chord = sqrt(inside);
    let way = (max(0.0, half_chord - b) - max(0.0, -half_chord - b)) / a;
    return way * length(to_sun);
}",
        r"fn gust(p: vec3<f32>, root: vec3<f32>, weights: vec2<f32>, seconds: f32) -> vec2<f32> {
    let u = seconds - dot(root.xz, vec2<f32>(0.21, 0.11));
    let pulse = max(0.0, sin(0.64 * u));
    let sway = 0.64 + 0.29 * sin(2.07 * u) + 0.14 * sin(3.42 * u + root.z);
    let air = vec2<f32>(0.91, 0.34 + 0.3 * sin(0.46 * seconds)) * (sway + 0.9 * pulse * pulse);
    let fine = sin(5.0 * seconds + dot(p, vec3<f32>(3.2, 1.3, 1.8))) * 0.15 * weights.y;
    return air + vec2<f32>(fine, -fine);
}",
        r"fn capped(push: vec2<f32>, strength: f32, h: f32) -> vec2<f32> {
    return push * min(1.0, GUST_AT_MOST * strength * h / max(0.000001, length(push)));
}",
        r"fn garden_position(wind: WindUniform, p: vec3<f32>, root: vec3<f32>, plant_height: f32,
                   weights: vec2<f32>, seconds: f32) -> vec3<f32> {
    let h = max(0.0, p.y - root.y);
    let tree = smoothstep(1.8, 3.8, plant_height);
    let strength = mix(0.134, 0.022, tree);
    let drift = gust(p, root, weights, seconds) * clamp(wind.breeze, 0.0, 2.0)
                * strength * h * weights.x;
    let d = capped(drift + contact_push(wind, p, h, tree, weights), strength, h);
    return p + vec3<f32>(d.x, sqrt(max(0.0, h * h - dot(d, d))) - h, d.y);
}",
        r"fn off_the_rock(push: vec2<f32>, outward: vec2<f32>) -> vec2<f32> {
    let outward_part = dot(push, outward);
    let away = max(0.0, outward_part);
    let folded = away * away / max(0.000001, length(push));
    return push + (folded - outward_part) * outward;
}",
        r"fn hanging_position(wind: WindUniform, p: vec3<f32>, root: vec3<f32>, plant_height: f32,
                    weights: vec2<f32>, seconds: f32, across: vec2<f32>,
                    outward: vec2<f32>) -> vec3<f32> {
    let h = abs(p.y - root.y);
    let tree = smoothstep(1.8, 3.8, plant_height);
    let lag = dot(p.xz - root.xz, across) * HANGING_LAG_S_PER_M * weights.x;
    let strength = HANGING_SWAY / sqrt(max(HANGING_SHORTEST_M, plant_height));
    let drift = gust(p, root, weights, seconds - lag) * clamp(wind.breeze, 0.0, 2.0)
                * strength * h * weights.x;
    let push = off_the_rock(drift + contact_push(wind, p, h, tree, weights), outward);
    let d = capped(push, strength, h);
    let kept = h - sqrt(max(0.0, h * h - dot(d, d)));
    return p + vec3<f32>(d.x, sign(root.y - p.y) * kept, d.y);
}",
        r"fn swayed(wind: WindUniform, world: vec3<f32>, world_from_local: mat4x4<f32>,
          weights: vec2<f32>, seconds: f32) -> vec3<f32> {
    let root = world_from_local[3].xyz;
    let plant_height = abs(wind.model_height) * length(world_from_local[1].xyz);
    if wind.model_height < 0.0 {
        return hanging_position(wind, world, root, plant_height, weights, seconds,
                                normalize(world_from_local[0].xz),
                                normalize(world_from_local[2].xz));
    }
    return garden_position(wind, world, root, plant_height, weights, seconds);
}",
        r"fn in_the_mean_pose(wind: WindUniform, world: vec3<f32>, world_from_local: mat4x4<f32>,
                    bend: f32) -> vec3<f32> {
    let up = world.y - world_from_local[3].y;
    let plant_height = abs(wind.model_height) * length(world_from_local[1].xyz);
    let gust_by_bend = MEAN_GUST * clamp(wind.breeze, 0.0, 2.0) * bend;
    if wind.model_height < 0.0 {
        let h = abs(up);
        let strength = HANGING_SWAY / sqrt(max(HANGING_SHORTEST_M, plant_height));
        let outward = normalize(world_from_local[2].xz);
        let d = capped(off_the_rock(gust_by_bend * strength * h, outward), strength, h);
        let kept = h - sqrt(max(0.0, h * h - dot(d, d)));
        return world + vec3<f32>(d.x, -sign(up) * kept, d.y);
    }
    let h = max(0.0, up);
    let strength = mix(0.134, 0.022, smoothstep(1.8, 3.8, plant_height));
    let d = capped(gust_by_bend * strength * h, strength, h);
    return world + vec3<f32>(d.x, sqrt(max(0.0, h * h - dot(d, d))) - h, d.y);
}",
    ];

    fn shader_text() -> String {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets")
            .join(SHADER_PATH);
        std::fs::read_to_string(path).expect("the garden shader")
    }

    /// The steps around `way_through_crown`: `sun_left`, the leaf's place in the crown, and the tag.
    #[test]
    fn the_shader_takes_the_crowns_steps_as_the_tests_do() {
        let shader = shader_text();
        for step in [
            format!("const PAINT_STEPS: u32 = {PAINT_STEPS}u;"),
            format!("const MAP_STEPS: u32 = {MAP_STEPS}u;"),
            "return 1.0 - in.own_shade_left * smoothstep(in.sun_way.x, in.sun_way.y, way);".into(),
            "out.in_crown = (resting - wind.crown_middle) / out.crown_radii;".into(),
            "let tag = mesh_functions::get_tag(vertex_in.instance_index) & SHADOW_BITS;".into(),
            "out.own_shade_left = painted_share(tag);".into(),
            "out.sun_way = select(vec2<f32>(0.0), vec2<f32>(wind.sun_to, wind.shade_from), tag > 0u);"
                .into(),
        ] {
            assert!(shader.contains(&step), "the shader changed: {step}");
        }
    }

    /// A card without unclipped depth has the depth written by the fragment, Bevy's or the
    /// gardens'.
    #[test]
    fn a_gardens_shadow_map_keeps_the_depth_and_the_alpha_cut_it_would_have_had() {
        let shader = shader_text();
        for step in [
            format!(
                "@if(PREPASS_PIPELINE && ({THINNED_SHADOW} || {BLENDED_SHADOW}) && !UNCLIPPED_DEPTH_ORTHO_EMULATION)"
            ),
            format!(
                "@if(PREPASS_PIPELINE && ({THINNED_SHADOW} || {BLENDED_SHADOW}) && UNCLIPPED_DEPTH_ORTHO_EMULATION)"
            ),
            "fn fragment(in: VertexOutput) -> @builtin(frag_depth) f32 {".into(),
            "return in.unclipped_depth;".into(),
            "let tag = mesh_functions::get_tag(in.instance_index) & SHADOW_BITS;".into(),
            "if is_thinned_away(in.position, tag) {".into(),
            "pbr_prepass_functions::prepass_sample_color_and_alpha_discard(in);".into(),
        ] {
            assert!(shader.contains(&step), "the shader changed: {step}");
        }
    }

    /// The stand-ins of `shadow_maps.rs` have no range, and Bevy's level for that is one at which
    /// nothing is drawn: they would throw no shadow.
    #[test]
    fn a_blended_shadow_map_draws_a_mesh_without_a_range_whole() {
        let shader = shader_text();
        let whole = [
            "@if(BLENDED_SHADOW) {",
            "if (mesh[vertex_in.instance_index].flags & 0xffffu) == 0xffffu {",
            "out.visibility_range_dither = 0;",
        ];
        let mut from = 0;
        for step in whole {
            let found = shader[from..].find(step);
            from += found.unwrap_or_else(|| panic!("the shader changed: {step}"));
        }
    }

    #[test]
    fn the_shader_is_the_one_the_mirror_was_written_from() {
        let shader = shader_text();
        for function in MIRRORED_FUNCTIONS {
            assert!(shader.contains(function), "the shader changed:\n{function}");
        }
        for (name, value) in [
            ("GUST_AT_MOST", GUST_AT_MOST),
            ("HANGING_SWAY", HANGING_SWAY),
            ("HANGING_SHORTEST_M", HANGING_SHORTEST_M),
            ("HANGING_LAG_S_PER_M", mirror::HANGING_LAG_S_PER_M),
        ] {
            let declared = format!("const {name}: f32 = {value};");
            assert!(shader.contains(&declared), "{declared}");
        }
        let mean = "const MEAN_GUST: vec2<f32> = 0.64 * vec2<f32>(0.91, 0.34);";
        assert!(shader.contains(mean), "{mean}");
    }
}
