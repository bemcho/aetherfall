//! The real waterfall in the render world: its passes, their pipelines and what they keep on the GPU.
//!
//! - **Order.** The wet stone comes right after the main pass, then the weather, then the fall. The
//!   march weighs in the clouds and the steam before the fall by itself: a cloud before the fall hides
//!   it, and the fall hides the clouds behind it, at every value of the Clouds row.
//! - **TAA** reads the copies of the depth and of the motion vectors that the prepass made. The fall
//!   writes its own into both wherever it covers more than half of a pixel.
//! - **Whole or not at all.** Nothing is drawn before every pipeline is there that any setting of
//!   Home can ask for, so that a changed setting leaves no gap. Each frame tells the main world what
//!   became of the fall ([`FallFate`]), and that one keeps the city's own fall where this one is not.
//! - **Nothing out of sight.** The fall paints in two boxes, the water's and the shaded stone's
//!   ([`sight_of`]). A view that can show none of a box records no pass that paints there, and the
//!   light grid is filled while it can show either. Nothing of the fall is kept from frame to
//!   frame, so the first frame that can show a part draws it whole. Each paint keeps to the
//!   rectangle of its box. From an eye in the house that can show nothing of the outside
//!   ([`LookOut`]) both boxes are out of view.

use std::iter;

use bevy::{
    core_pipeline::{
        FullscreenShader,
        core_3d::CORE_3D_DEPTH_FORMAT,
        prepass::{
            MOTION_VECTOR_PREPASS_FORMAT, MotionVectorPrepass, PreviousViewData,
            ViewPrepassTextures,
        },
        schedule::{Core3d, Core3dSystems},
    },
    ecs::{
        query::{QueryData, QueryItem},
        system::SystemParam,
    },
    pbr::{
        GpuLights, LightMeta, MAX_CASCADES_PER_LIGHT, MAX_DIRECTIONAL_LIGHTS, MAX_RECT_LIGHTS,
        ShadowSamplers, ViewLightsUniformOffset, ViewShadowBindings,
    },
    prelude::*,
    render::{
        ExtractSchedule, GpuResourceAppExt, MainWorld, Render, RenderApp, RenderStartup,
        RenderSystems,
        camera::{ExtractedCamera, TemporalJitter},
        diagnostic::RecordDiagnostics,
        extract_component::{ExtractComponent, ExtractComponentPlugin},
        render_asset::RenderAssets,
        render_resource::{
            AddressMode, BindGroup, BindGroupEntries, BindGroupLayoutDescriptor,
            BindGroupLayoutEntries, BlendComponent, BlendFactor, BlendOperation, BlendState,
            CachedComputePipelineId, CachedPipelineState, CachedRenderPipelineId, ColorTargetState,
            ColorWrites, CompareFunction, ComputePassDescriptor, ComputePipeline,
            ComputePipelineDescriptor, DepthBiasState, DepthStencilState, DynamicBindGroupEntries,
            DynamicBindGroupLayoutEntries, Extent3d, FilterMode, FragmentState, LoadOp,
            MipmapFilterMode, Operations, PipelineCache, RenderPassColorAttachment,
            RenderPassDepthStencilAttachment, RenderPassDescriptor, RenderPipeline,
            RenderPipelineDescriptor, Sampler, SamplerBindingType, SamplerDescriptor, ShaderStages,
            ShaderType, SpecializedRenderPipeline, SpecializedRenderPipelines, StencilState,
            StorageBuffer, StorageTextureAccess, StoreOp, TextureDescriptor, TextureDimension,
            TextureFormat, TextureSampleType, TextureUsages, TextureView, TextureViewDescriptor,
            UniformBuffer, VertexState,
            binding_types::{
                sampler, storage_buffer_read_only_sized, texture_2d, texture_2d_array, texture_3d,
                texture_depth_2d, texture_storage_3d, uniform_buffer,
            },
        },
        renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery},
        sync_component::SyncComponent,
        texture::{CachedTexture, GpuImage, TextureCache},
        view::{ExtractedView, Msaa, ViewTarget},
    },
    shader::{Shader, ShaderDefVal},
};

use crate::home::look_out::{LookOut, unjittered_clip_from_root};

use super::{
    super::{
        COMPOSITE, CloudWorld, CompositeTarget, DepthSamples, ExtractedWeather, HDR_FORMAT,
        MARCH_DEPTH_FORMAT, RADIANCE_FORMAT, ViewPicture, ViewWeatherUniform, WeatherUniform,
        WeatherUniformBuffer, cleared_attachment, draw_home_weather, has_failed_for_good,
        loaded_attachment, low_res_size, low_res_target, prepare_weather_pipelines,
        sea::{self, SeaBindGroup},
    },
    FallFate, HeldFall, HomeFall, golden_share,
    path::{FallSight, LIP, PathRow, Sight, path_table, sight_of},
    wrapped_seconds,
};

/// The owner's two numbers. 1.0 is as built; 0.0 has none; 2.0 twice as much.
const AMOUNT_OF_MIST: f32 = 1.0;
const AMOUNT_OF_WHITE_WATER: f32 = 1.0;

const MARCH_SHADER: &str = "shaders/home_waterfall.wesl";
const SCREEN_SHADER: &str = "shaders/home_waterfall_upsample.wesl";

/// The march's target is the picture's size over this.
const DOWNSCALE: u32 = 2;
/// How many texels past those under a painted pixel `read_texels` in the screen shader reads.
const TEXELS_READ_AROUND: u32 = 2;
const DROPS: u32 = 90_000;
const DROP_CORNERS: u32 = 6;
/// How near the lip the eye must be for drops to be drawn.
const DROPS_WITHIN_M: f32 = 120.0;
/// The light grid's cells and its shaders' workgroup (`GRID_CELLS` in the shader).
const GRID_CELLS: UVec3 = UVec3::new(116, 172, 54);
const GRID_WORKGROUP: u32 = 4;

impl SyncComponent<RenderApp> for HomeFall {
    // Removing the waterfall removes everything the render world prepared for it.
    type Target = (Self, ViewFallPipelines, ViewFallTargets);
}

impl ExtractComponent<RenderApp> for HomeFall {
    type QueryData = &'static Self;
    type QueryFilter = With<Camera>;
    type Out = Self;

    fn extract_component(fall: QueryItem<'_, '_, Self::QueryData>) -> Option<Self> {
        Some(fall.clone())
    }
}

pub(super) fn add(app: &mut App) {
    app.add_plugins(ExtractComponentPlugin::<HomeFall>::default());
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render_app
        .init_gpu_resource::<SpecializedRenderPipelines<FallPipelines>>()
        .init_gpu_resource::<FallUniformBuffer>()
        .init_gpu_resource::<FallGpu>()
        .init_resource::<FallInFrame>()
        .add_systems(ExtractSchedule, report_the_fall)
        .add_systems(RenderStartup, init_fall_pipelines)
        .add_systems(
            Render,
            (
                // After the weather has said whose clouds are in this frame.
                choose_fall_pipelines.after(prepare_weather_pipelines),
                prepare_fall_targets,
                prepare_fall_uniform,
                prepare_fall_gpu,
            )
                .in_set(RenderSystems::PrepareResources),
        )
        .add_systems(
            Core3d,
            (
                soak_the_stone
                    .after(Core3dSystems::MainPass)
                    .before(draw_home_weather),
                draw_the_fall
                    .after(draw_home_weather)
                    .before(Core3dSystems::EarlyPostProcess),
            ),
        );
}

/// What becomes of the waterfall in the frame under way in the render world.
#[derive(Resource, Default)]
struct FallInFrame(FallFate);

fn report_the_fall(mut main: ResMut<MainWorld>, mut in_frame: ResMut<FallInFrame>) {
    let fate = std::mem::take(&mut in_frame.0);
    main.resource_mut::<HeldFall>().hear_of(fate);
}

/// Keep in step with `struct Fall` in `home_waterfall.wesl`, which says what each field holds.
#[derive(ShaderType, Clone, Copy, Debug, Default)]
struct FallUniform {
    clip_from_world: Mat4,
    world_from_clip: Mat4,
    clip_now: Mat4,
    clip_before: Mat4,
    eye_time: Vec4,
    origin_dt: Vec4,
    to_sun: Vec4,
    sun: Vec4,
    zenith: Vec4,
    horizon: Vec4,
    nadir: Vec4,
    mist: Vec4,
    lamps: Vec4,
    amounts: Vec4,
    picture: Vec4,
    pick: Vec4,
    forward: Vec4,
}

impl FallUniform {
    #[cfg(test)]
    const FIELDS: [&'static str; 17] = [
        "clip_from_world",
        "world_from_clip",
        "clip_now",
        "clip_before",
        "eye_time",
        "origin_dt",
        "to_sun",
        "sun",
        "zenith",
        "horizon",
        "nadir",
        "mist",
        "lamps",
        "amounts",
        "picture",
        "pick",
        "forward",
    ];

    fn new(camera: &FallCameraItem, full: UVec2) -> Self {
        let FallCameraItem {
            camera,
            view,
            fall,
            jitter,
            before,
        } = camera;
        let full = full.as_vec2();
        let view_from_world = view.world_from_view.to_matrix().inverse();
        let clip_now = unjittered_clip_from_world(view);
        let mut jittered = view.clip_from_view;
        if let Some(jitter) = jitter {
            jitter.jitter_projection(&mut jittered, full);
        }
        let clip_from_world = jittered * view_from_world;
        let exposed = |light: Vec3| (light * camera.exposure).extend(0.0);
        let light = &fall.light;
        let picture = ViewPicture::of(view.target_format, camera);
        let shows_as_it_is = CompositeTarget::of(picture) == Some(CompositeTarget::Display);
        Self {
            clip_from_world,
            world_from_clip: clip_from_world.inverse(),
            clip_now,
            clip_before: before.map_or(clip_now, |before| before.unjittered_clip_from_world),
            eye_time: (view.world_from_view.translation() - fall.root)
                .extend(wrapped_seconds(fall.clock)),
            origin_dt: fall.root.extend(fall.clock_step.as_secs_f32()),
            to_sun: light
                .to_sun
                .extend(jitter.map_or(0.0, |_| golden_share(fall.frame))),
            sun: exposed(light.sun),
            zenith: exposed(light.sky.zenith),
            horizon: exposed(light.sky.horizon),
            nadir: exposed(light.sky.nadir),
            mist: exposed(light.sky.on_mist()),
            lamps: exposed(light.lamp()),
            amounts: Vec4::new(
                AMOUNT_OF_MIST,
                AMOUNT_OF_WHITE_WATER,
                f32::from(u8::from(shows_as_it_is)),
                fall.wind_gain,
            ),
            picture: Vec4::new(
                full.x,
                full.y,
                DOWNSCALE as f32,
                2.0 / (view.clip_from_view.y_axis.y * full.y),
            ),
            pick: picked_pixel(jitter.map(|_| fall.frame))
                .extend(0.0)
                .extend(0.0),
            forward: view.world_from_view.forward().extend(0.0),
        }
    }
}

/// The view's camera without TAA's jitter.
fn unjittered_clip_from_world(view: &ExtractedView) -> Mat4 {
    view.clip_from_view * view.world_from_view.to_matrix().inverse()
}

/// Which pixel of its block a texel marches: another one each `gathered` frame of TAA, so that the
/// whole picture is marched in four, and always the same one without TAA.
fn picked_pixel(gathered: Option<u32>) -> Vec2 {
    const TURN: [Vec2; 4] = [
        Vec2::new(0.0, 0.0),
        Vec2::new(1.0, 1.0),
        Vec2::new(1.0, 0.0),
        Vec2::new(0.0, 1.0),
    ];
    gathered.map_or(Vec2::ONE, |frame| TURN[(frame % 4) as usize])
}

#[derive(Resource, Default)]
struct FallUniformBuffer(UniformBuffer<FallUniform>);

/// What the waterfall alone keeps on the GPU beside its maps.
#[derive(Resource, Default)]
struct FallGpu(Option<FallBuffers>);

struct FallBuffers {
    path: StorageBuffer<Vec<PathRow>>,
    wind_gain: f32,
    /// How much water stands in each cell, and how much of it lies between the cell and the sun.
    matter: TextureView,
    light: TextureView,
    tiles: Sampler,
    clamped: Sampler,
}

impl FallBuffers {
    fn new(device: &RenderDevice, queue: &RenderQueue, wind_gain: f32) -> Self {
        Self {
            path: path_buffer(device, queue, wind_gain),
            wind_gain,
            matter: grid_texture(device, "home_waterfall_matter"),
            light: grid_texture(device, "home_waterfall_light"),
            tiles: linear_sampler(device, AddressMode::Repeat),
            clamped: linear_sampler(device, AddressMode::ClampToEdge),
        }
    }
}

fn path_buffer(
    device: &RenderDevice,
    queue: &RenderQueue,
    wind_gain: f32,
) -> StorageBuffer<Vec<PathRow>> {
    let mut path = StorageBuffer::from(path_table(wind_gain));
    path.set_label(Some("home_waterfall_path"));
    path.write_buffer(device, queue);
    path
}

fn grid_texture(device: &RenderDevice, label: &'static str) -> TextureView {
    device
        .create_texture(&TextureDescriptor {
            label: Some(label),
            size: Extent3d {
                width: GRID_CELLS.x,
                height: GRID_CELLS.y,
                depth_or_array_layers: GRID_CELLS.z,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D3,
            format: RADIANCE_FORMAT,
            usage: TextureUsages::STORAGE_BINDING | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&TextureViewDescriptor::default())
}

fn linear_sampler(device: &RenderDevice, edge: AddressMode) -> Sampler {
    device.create_sampler(&SamplerDescriptor {
        label: Some("home_waterfall"),
        address_mode_u: edge,
        address_mode_v: edge,
        address_mode_w: edge,
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        mipmap_filter: MipmapFilterMode::Linear,
        ..default()
    })
}

// ---- Pipelines ---------------------------------------------------------------------------------

struct FallLayouts {
    /// The two passes of the light grid.
    matter: BindGroupLayoutDescriptor,
    light: BindGroupLayoutDescriptor,
    march: BindGroupLayoutDescriptor,
    /// The march's, and what it drew.
    screen: BindGroupLayoutDescriptor,
    depth: BindGroupLayoutDescriptor,
}

impl FallLayouts {
    fn new() -> Self {
        let filtered = || texture_3d(TextureSampleType::Float { filterable: true });
        let marched = || texture_2d(TextureSampleType::Float { filterable: false });
        let filtering = || sampler(SamplerBindingType::Filtering);
        let stored = || texture_storage_3d(RADIANCE_FORMAT, StorageTextureAccess::WriteOnly);
        let path = || storage_buffer_read_only_sized(false, None);
        let fall = || uniform_buffer::<FallUniform>(false);
        let matter = BindGroupLayoutEntries::with_indices(
            ShaderStages::COMPUTE,
            (
                (2, filtered()),
                (3, filtering()),
                (10, fall()),
                (11, path()),
                (12, filtered()),
                (13, filtered()),
                (15, filtered()),
                (17, filtering()),
                (18, filtering()),
                (27, stored()),
            ),
        );
        let light = BindGroupLayoutEntries::with_indices(
            ShaderStages::COMPUTE,
            (
                (10, fall()),
                (18, filtering()),
                (26, filtered()),
                (28, stored()),
            ),
        );
        let shade = || {
            DynamicBindGroupLayoutEntries::new_with_indices(
                // The drops read their path and the lamps in the vertex stage.
                ShaderStages::VERTEX_FRAGMENT,
                (
                    (0, uniform_buffer::<WeatherUniform>(true)),
                    (1, texture_depth_2d()),
                    (2, filtered()),
                    (3, filtering()),
                    (10, fall()),
                    (11, path()),
                    (12, filtered()),
                    (13, filtered()),
                    (14, filtered()),
                    (15, filtered()),
                    (16, filtered()),
                    (17, filtering()),
                    (18, filtering()),
                    (19, uniform_buffer::<GpuLights>(true)),
                    (20, texture_2d_array(TextureSampleType::Depth)),
                    (21, sampler(SamplerBindingType::Comparison)),
                    (22, filtered()),
                ),
            )
        };
        let screen =
            shade().extend_with_indices(((23, marched()), (24, marched()), (25, marched())));
        let depth = BindGroupLayoutEntries::with_indices(
            ShaderStages::FRAGMENT,
            ((10, fall()), (23, marched()), (24, marched())),
        );
        Self {
            matter: BindGroupLayoutDescriptor::new("home_waterfall_matter", &matter),
            light: BindGroupLayoutDescriptor::new("home_waterfall_light", &light),
            march: BindGroupLayoutDescriptor::new("home_waterfall_march", &shade()),
            screen: BindGroupLayoutDescriptor::new("home_waterfall_screen", &screen),
            depth: BindGroupLayoutDescriptor::new("home_waterfall_depth", &depth),
        }
    }
}

#[derive(Resource)]
struct FallPipelines {
    layouts: FallLayouts,
    fullscreen: FullscreenShader,
    march_shader: Handle<Shader>,
    screen_shader: Handle<Shader>,
    /// Group 1 of the march at Ultra.
    sea: BindGroupLayoutDescriptor,
    /// None until a view first asks for the fall, so that a city without it compiles nothing.
    grid: Option<GridPipelines>,
}

/// The two compute pipelines that fill the light grid.
#[derive(Clone, Copy)]
struct GridPipelines {
    matter: CachedComputePipelineId,
    light: CachedComputePipelineId,
}

fn init_fall_pipelines(
    mut commands: Commands,
    fullscreen: Res<FullscreenShader>,
    server: Res<AssetServer>,
) {
    commands.insert_resource(FallPipelines {
        layouts: FallLayouts::new(),
        fullscreen: fullscreen.clone(),
        march_shader: server.load(MARCH_SHADER),
        screen_shader: server.load(SCREEN_SHADER),
        sea: sea::bind_group_layout(),
        grid: None,
    });
}

/// The sizes of Bevy's `Lights`, which its mesh pipeline gives its own shaders alone.
fn light_defs() -> Vec<ShaderDefVal> {
    vec![
        ShaderDefVal::UInt(
            "MAX_DIRECTIONAL_LIGHTS".into(),
            MAX_DIRECTIONAL_LIGHTS as u32,
        ),
        ShaderDefVal::UInt(
            "MAX_CASCADES_PER_LIGHT".into(),
            MAX_CASCADES_PER_LIGHT as u32,
        ),
        ShaderDefVal::UInt("MAX_RECT_LIGHTS".into(), MAX_RECT_LIGHTS as u32),
    ]
}

/// Whether the view has motion vectors, which TAA reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Motion {
    Unread,
    Read,
}

impl Motion {
    fn shader_defs(self) -> Vec<ShaderDefVal> {
        match self {
            Self::Unread => Vec::new(),
            Self::Read => vec!["MOTION".into()],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum FallPipelineKey {
    March {
        world: CloudWorld,
    },
    Soak {
        picture: TextureFormat,
        motion: Motion,
    },
    Upsample {
        picture: TextureFormat,
        motion: Motion,
    },
    Drops {
        picture: TextureFormat,
    },
    HoldDepth,
}

/// A motion vector takes the picture's own place where the shader's alpha is 1.
const TAKE_OVER: BlendState = BlendState {
    color: BlendComponent {
        src_factor: BlendFactor::SrcAlpha,
        dst_factor: BlendFactor::OneMinusSrcAlpha,
        operation: BlendOperation::Add,
    },
    alpha: BlendComponent::REPLACE,
};

fn colour_target(format: TextureFormat, blend: Option<BlendState>) -> Option<ColorTargetState> {
    Some(ColorTargetState {
        format,
        blend,
        write_mask: ColorWrites::ALL,
    })
}

impl FallPipelines {
    /// The light grid's pipelines, which the first call queues.
    fn queue_grid(&mut self, cache: &PipelineCache) -> GridPipelines {
        let Self {
            layouts,
            march_shader,
            grid,
            ..
        } = self;
        let queue = |layout: &BindGroupLayoutDescriptor, entry: &'static str| {
            cache.queue_compute_pipeline(ComputePipelineDescriptor {
                label: Some(entry.into()),
                layout: vec![layout.clone()],
                immediate_size: 0,
                shader: march_shader.clone(),
                shader_defs: light_defs(),
                entry_point: Some(entry.into()),
                zero_initialize_workgroup_memory: false,
                constants: Vec::new(),
            })
        };
        *grid.get_or_insert_with(|| GridPipelines {
            matter: queue(&layouts.matter, "fill_matter"),
            light: queue(&layouts.light, "fill_light"),
        })
    }

    /// A pass of the screen shader that paints over the picture, and over its motion vectors.
    fn paints(
        &self,
        entry: &'static str,
        picture: TextureFormat,
        motion: Motion,
    ) -> RenderPipelineDescriptor {
        let mut targets = vec![colour_target(picture, Some(COMPOSITE))];
        if motion == Motion::Read {
            targets.push(colour_target(MOTION_VECTOR_PREPASS_FORMAT, Some(TAKE_OVER)));
        }
        RenderPipelineDescriptor {
            label: Some(entry.into()),
            layout: vec![self.layouts.screen.clone()],
            vertex: self.fullscreen.to_vertex_state(),
            fragment: Some(FragmentState {
                shader: self.screen_shader.clone(),
                shader_defs: [light_defs(), motion.shader_defs()].concat(),
                entry_point: Some(entry.into()),
                targets,
                ..default()
            }),
            ..default()
        }
    }

    fn march(&self, world: CloudWorld) -> RenderPipelineDescriptor {
        let mut layout = vec![self.layouts.march.clone()];
        if world == CloudWorld::Sea {
            layout.push(self.sea.clone());
        }
        RenderPipelineDescriptor {
            label: Some("march_fall".into()),
            layout,
            vertex: self.fullscreen.to_vertex_state(),
            fragment: Some(FragmentState {
                shader: self.march_shader.clone(),
                shader_defs: [light_defs(), world.shader_defs()].concat(),
                entry_point: Some("march_fall".into()),
                targets: vec![
                    colour_target(RADIANCE_FORMAT, None),
                    colour_target(RADIANCE_FORMAT, None),
                    colour_target(MARCH_DEPTH_FORMAT, None),
                ],
                ..default()
            }),
            ..default()
        }
    }

    fn drops(&self, picture: TextureFormat) -> RenderPipelineDescriptor {
        RenderPipelineDescriptor {
            vertex: VertexState {
                shader: self.screen_shader.clone(),
                shader_defs: light_defs(),
                entry_point: Some("drop_corner".into()),
                ..default()
            },
            ..self.paints("drop_light", picture, Motion::Unread)
        }
    }

    fn hold_depth(&self) -> RenderPipelineDescriptor {
        RenderPipelineDescriptor {
            label: Some("hold_depth".into()),
            layout: vec![self.layouts.depth.clone()],
            vertex: self.fullscreen.to_vertex_state(),
            depth_stencil: Some(DepthStencilState {
                format: CORE_3D_DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                // Nearer is greater.
                depth_compare: Some(CompareFunction::GreaterEqual),
                stencil: StencilState::default(),
                bias: DepthBiasState::default(),
            }),
            fragment: Some(FragmentState {
                shader: self.screen_shader.clone(),
                shader_defs: light_defs(),
                entry_point: Some("hold_depth".into()),
                ..default()
            }),
            ..default()
        }
    }
}

impl SpecializedRenderPipeline for FallPipelines {
    type Key = FallPipelineKey;

    fn specialize(&self, key: Self::Key) -> RenderPipelineDescriptor {
        match key {
            FallPipelineKey::March { world } => self.march(world),
            FallPipelineKey::Soak { picture, motion } => self.paints("soak", picture, motion),
            FallPipelineKey::Upsample { picture, motion } => {
                self.paints("upsample", picture, motion)
            }
            FallPipelineKey::Drops { picture } => self.drops(picture),
            FallPipelineKey::HoldDepth => self.hold_depth(),
        }
    }
}

/// The pictures Home's camera draws into: the plain one, and the 16 bits of the weather's and the
/// golden light's HDR and of TAA.
const HOME_PICTURES: [TextureFormat; 2] = [TextureFormat::Rgba8UnormSrgb, HDR_FORMAT];

/// Every pipeline a view can ask for whose picture is `picture` now, or one of Home's after a change
/// of Clouds, antialiasing or golden light.
fn every_key(picture: TextureFormat) -> Vec<FallPipelineKey> {
    let march = [CloudWorld::Layers, CloudWorld::Sea].map(|world| FallPipelineKey::March { world });
    let other_pictures = HOME_PICTURES.into_iter().filter(|other| *other != picture);
    let paints = iter::once(picture)
        .chain(other_pictures)
        .flat_map(|picture| {
            let moving = [Motion::Unread, Motion::Read]
                .into_iter()
                .flat_map(move |motion| {
                    [
                        FallPipelineKey::Soak { picture, motion },
                        FallPipelineKey::Upsample { picture, motion },
                    ]
                });
            moving.chain([FallPipelineKey::Drops { picture }])
        });
    march
        .into_iter()
        .chain(paints)
        .chain([FallPipelineKey::HoldDepth])
        .collect()
}

/// How far a set of pipelines is.
enum Readiness {
    Compiling,
    Ready,
    /// One of them can never be made, for this reason.
    Failed(String),
}

impl Readiness {
    fn of<'a>(states: impl IntoIterator<Item = &'a CachedPipelineState>) -> Self {
        let mut readiness = Self::Ready;
        for state in states {
            match state {
                CachedPipelineState::Ok(_) => {}
                CachedPipelineState::Err(error) if has_failed_for_good(state) => {
                    return Self::Failed(error.to_string());
                }
                _ => readiness = Self::Compiling,
            }
        }
        readiness
    }
}

/// The view's pipelines, all of them compiled.
#[derive(Component)]
pub(in super::super) struct ViewFallPipelines {
    march: CachedRenderPipelineId,
    soak: CachedRenderPipelineId,
    upsample: CachedRenderPipelineId,
    drops: CachedRenderPipelineId,
    hold_depth: CachedRenderPipelineId,
    motion: Motion,
    world: CloudWorld,
}

type FallsToSpecialize<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static ExtractedView,
        &'static Msaa,
        &'static ExtractedWeather,
        Has<MotionVectorPrepass>,
    ),
    With<HomeFall>,
>;

/// Finds the waterfall's pipelines in Bevy's cache, and queues those that are not in it.
#[derive(SystemParam)]
struct FallPipelineCache<'w> {
    cache: Res<'w, PipelineCache>,
    specialized: ResMut<'w, SpecializedRenderPipelines<FallPipelines>>,
    fall: ResMut<'w, FallPipelines>,
}

impl FallPipelineCache<'_> {
    fn id(&mut self, key: FallPipelineKey) -> CachedRenderPipelineId {
        self.specialized.specialize(&self.cache, &self.fall, key)
    }

    /// How far everything is that a view with this picture can ask for.
    fn readiness(&mut self, picture: TextureFormat) -> Readiness {
        let drawing: Vec<CachedRenderPipelineId> = every_key(picture)
            .into_iter()
            .map(|key| self.id(key))
            .collect();
        let grid = self.fall.queue_grid(&self.cache);
        let filling = [grid.matter, grid.light];
        let drawing = drawing
            .into_iter()
            .map(|id| self.cache.get_render_pipeline_state(id));
        let filling = filling
            .into_iter()
            .map(|id| self.cache.get_compute_pipeline_state(id));
        Readiness::of(drawing.chain(filling))
    }

    fn of_view(
        &mut self,
        picture: TextureFormat,
        world: CloudWorld,
        motion: Motion,
    ) -> ViewFallPipelines {
        ViewFallPipelines {
            march: self.id(FallPipelineKey::March { world }),
            soak: self.id(FallPipelineKey::Soak { picture, motion }),
            upsample: self.id(FallPipelineKey::Upsample { picture, motion }),
            drops: self.id(FallPipelineKey::Drops { picture }),
            hold_depth: self.id(FallPipelineKey::HoldDepth),
            motion,
            world,
        }
    }
}

/// Gives each view its pipelines once every one is compiled, and says so when one can never be made.
/// Until [`draw_the_fall`] finds the fall ready, the frame counts as one that misses the waterfall.
/// A view with several samples a pixel, which Home has none of, is left to today's fall.
fn choose_fall_pipelines(
    mut commands: Commands,
    mut pipelines: FallPipelineCache,
    mut in_frame: ResMut<FallInFrame>,
    views: FallsToSpecialize,
) {
    for (entity, view, msaa, weather, has_motion) in &views {
        in_frame.0 = FallFate::Missing;
        let mut view_commands = commands.entity(entity);
        if DepthSamples::of(msaa) == DepthSamples::Multi {
            warn_once!("Home waterfall: today's fall, for the view has several samples a pixel");
            view_commands.remove::<ViewFallPipelines>();
            continue;
        }
        let picture = view.target_format;
        match pipelines.readiness(picture) {
            Readiness::Ready => {
                let motion = if has_motion {
                    Motion::Read
                } else {
                    Motion::Unread
                };
                let world = CloudWorld::of(weather);
                view_commands.insert(pipelines.of_view(picture, world, motion));
            }
            Readiness::Compiling => {
                view_commands.remove::<ViewFallPipelines>();
            }
            Readiness::Failed(reason) => {
                view_commands.remove::<ViewFallPipelines>();
                in_frame.0 = FallFate::Failed(reason);
            }
        }
    }
}

/// What the march draws, at the reduced size.
#[derive(Component)]
pub(in super::super) struct ViewFallTargets {
    light: CachedTexture,
    motion: CachedTexture,
    surface: CachedTexture,
}

fn prepare_fall_targets(
    mut commands: Commands,
    mut textures: ResMut<TextureCache>,
    device: Res<RenderDevice>,
    views: Query<(Entity, &ExtractedCamera), With<HomeFall>>,
) {
    for (entity, camera) in &views {
        let Some(full) = camera.physical_viewport_size else {
            continue;
        };
        let size = low_res_size(full, DOWNSCALE);
        let mut target = |label, format| textures.get(&device, low_res_target(label, size, format));
        commands.entity(entity).insert(ViewFallTargets {
            light: target("home_waterfall_radiance", RADIANCE_FORMAT),
            motion: target("home_waterfall_motion", RADIANCE_FORMAT),
            surface: target("home_waterfall_surface", MARCH_DEPTH_FORMAT),
        });
    }
}

/// The camera a frame of the waterfall is drawn with.
#[derive(QueryData)]
struct FallCamera {
    camera: &'static ExtractedCamera,
    view: &'static ExtractedView,
    fall: &'static HomeFall,
    jitter: Option<&'static TemporalJitter>,
    before: Option<&'static PreviousViewData>,
}

fn prepare_fall_uniform(
    cameras: Query<FallCamera>,
    mut buffer: ResMut<FallUniformBuffer>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    // Home has one camera.
    for camera in cameras.iter().take(1) {
        if let Some(full) = camera.camera.physical_viewport_size {
            buffer.0.set(FallUniform::new(&camera, full));
            buffer.0.write_buffer(&device, &queue);
        }
    }
}

/// Keeps the path table and the light grid while a view has the waterfall.
fn prepare_fall_gpu(
    falls: Query<&HomeFall>,
    mut gpu: ResMut<FallGpu>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    let Some(fall) = falls.iter().next() else {
        gpu.0 = None;
        return;
    };
    let buffers = gpu
        .0
        .get_or_insert_with(|| FallBuffers::new(&device, &queue, fall.wind_gain));
    if buffers.wind_gain != fall.wind_gain {
        buffers.path = path_buffer(&device, &queue, fall.wind_gain);
        buffers.wind_gain = fall.wind_gain;
    }
}

// ---- Drawing -----------------------------------------------------------------------------------

/// A view the waterfall is drawn on.
#[derive(QueryData)]
struct FallView {
    target: &'static ViewTarget,
    prepass: &'static ViewPrepassTextures,
    view: &'static ExtractedView,
    fall: &'static HomeFall,
    weather: &'static ExtractedWeather,
    pipelines: &'static ViewFallPipelines,
    targets: &'static ViewFallTargets,
    weather_uniform: &'static ViewWeatherUniform,
    lights: &'static ViewLightsUniformOffset,
    shadows: &'static ViewShadowBindings,
    sea: Option<&'static SeaBindGroup>,
}

impl FallViewItem<'_, '_> {
    /// The offsets of the weather's and of the lights' uniforms.
    fn offsets(&self) -> [u32; 2] {
        [self.weather_uniform.offset, self.lights.offset]
    }

    fn is_near_the_lip(&self) -> bool {
        let eye = self.view.world_from_view.translation() - self.fall.root;
        eye.distance(LIP) < DROPS_WITHIN_M
    }

    fn sight(&self, look_out: LookOut) -> FallSight {
        let clip_from_root = unjittered_clip_from_root(self.view, self.fall.root);
        sight_looking_out(look_out, clip_from_root, self.view.viewport.zw())
    }
}

/// What a view sees of the fall, which is all outside: nothing where it can see none of that.
fn sight_looking_out(look_out: LookOut, clip_from_root: Mat4, picture: UVec2) -> FallSight {
    if look_out.shows_the_outside(clip_from_root, picture) {
        sight_of(clip_from_root, picture)
    } else {
        FallSight::NOTHING
    }
}

/// Everything of the render world that a frame of the waterfall binds.
#[derive(SystemParam)]
struct FallResources<'w> {
    cache: Res<'w, PipelineCache>,
    pipelines: Res<'w, FallPipelines>,
    weather: Res<'w, WeatherUniformBuffer>,
    uniform: Res<'w, FallUniformBuffer>,
    lights: Res<'w, LightMeta>,
    shadows: Res<'w, ShadowSamplers>,
    images: Res<'w, RenderAssets<GpuImage>>,
    gpu: Res<'w, FallGpu>,
    device: Res<'w, RenderDevice>,
}

/// One frame's pipelines and bind groups. There is none until every one of them can be made, so the
/// waterfall is drawn whole or not at all.
struct FallFrame<'a> {
    fill_matter: &'a ComputePipeline,
    fill_light: &'a ComputePipeline,
    soak: &'a RenderPipeline,
    march: &'a RenderPipeline,
    upsample: &'a RenderPipeline,
    drops: &'a RenderPipeline,
    hold_depth: &'a RenderPipeline,
    shade: BindGroup,
    screen: BindGroup,
    depth: BindGroup,
    offsets: [u32; 2],
    /// Only for [`CloudWorld::Sea`].
    sea: Option<&'a BindGroup>,
}

impl FallResources<'_> {
    fn frame<'a>(&'a self, view: &'a FallViewItem<'_, '_>) -> Option<FallFrame<'a>> {
        let drawing = |id| self.cache.get_render_pipeline(id);
        let filling = |id| self.cache.get_compute_pipeline(id);
        if !view.fall.maps.are_on_the_gpu(&self.images) {
            return None;
        }
        let targets = view.targets;
        let grid = self.pipelines.grid?;
        let screen = self.shade(view)?.extend_with_indices((
            (23, &targets.light.default_view),
            (24, &targets.motion.default_view),
            (25, &targets.surface.default_view),
        ));
        Some(FallFrame {
            fill_matter: filling(grid.matter)?,
            fill_light: filling(grid.light)?,
            soak: drawing(view.pipelines.soak)?,
            march: drawing(view.pipelines.march)?,
            upsample: drawing(view.pipelines.upsample)?,
            drops: drawing(view.pipelines.drops)?,
            hold_depth: drawing(view.pipelines.hold_depth)?,
            shade: self.group(&self.pipelines.layouts.march, &self.shade(view)?),
            screen: self.group(&self.pipelines.layouts.screen, &screen),
            depth: self.depth_group(targets)?,
            offsets: view.offsets(),
            sea: match view.pipelines.world {
                CloudWorld::Layers => None,
                CloudWorld::Sea => Some(&view.sea?.0),
            },
        })
    }

    fn group(
        &self,
        layout: &BindGroupLayoutDescriptor,
        entries: &DynamicBindGroupEntries,
    ) -> BindGroup {
        self.device.create_bind_group(
            "home_waterfall",
            &self.cache.get_bind_group_layout(layout),
            entries,
        )
    }

    fn map(&self, handle: &Handle<Image>) -> Option<&TextureView> {
        self.images.get(handle).map(|map| &map.texture_view)
    }

    /// What the march, the wet stone and the drops read.
    fn shade<'a>(&'a self, view: &'a FallViewItem<'_, '_>) -> Option<DynamicBindGroupEntries<'a>> {
        let gpu = self.gpu.0.as_ref()?;
        let maps = &view.fall.maps;
        let billows = self.images.get(view.weather.billows?)?;
        Some(DynamicBindGroupEntries::new_with_indices((
            (0, self.weather.binding()?),
            (1, view.prepass.depth_only_view()?),
            (2, &billows.texture_view),
            (3, &billows.sampler),
            (10, self.uniform.0.binding()?),
            (11, gpu.path.binding()?),
            (12, self.map(&maps.plumes)?),
            (13, self.map(&maps.shreds)?),
            (14, self.map(&maps.web)?),
            (15, self.map(&maps.stone_distance)?),
            (16, self.map(&maps.lamp_reach)?),
            (17, &gpu.tiles),
            (18, &gpu.clamped),
            (19, self.lights.view_gpu_lights.binding()?),
            (20, &view.shadows.directional_light_depth_texture_view),
            (21, &self.shadows.directional_light_comparison_sampler),
            (22, &gpu.light),
        )))
    }

    fn matter_group(&self, view: &FallViewItem) -> Option<BindGroup> {
        let gpu = self.gpu.0.as_ref()?;
        let maps = &view.fall.maps;
        let billows = self.images.get(view.weather.billows?)?;
        Some(
            self.device.create_bind_group(
                "home_waterfall_matter",
                &self
                    .cache
                    .get_bind_group_layout(&self.pipelines.layouts.matter),
                &BindGroupEntries::with_indices((
                    (2, &billows.texture_view),
                    (3, &billows.sampler),
                    (10, self.uniform.0.binding()?),
                    (11, gpu.path.binding()?),
                    (12, self.map(&maps.plumes)?),
                    (13, self.map(&maps.shreds)?),
                    (15, self.map(&maps.stone_distance)?),
                    (17, &gpu.tiles),
                    (18, &gpu.clamped),
                    (27, &gpu.matter),
                )),
            ),
        )
    }

    fn light_group(&self) -> Option<BindGroup> {
        let gpu = self.gpu.0.as_ref()?;
        Some(
            self.device.create_bind_group(
                "home_waterfall_light",
                &self
                    .cache
                    .get_bind_group_layout(&self.pipelines.layouts.light),
                &BindGroupEntries::with_indices((
                    (10, self.uniform.0.binding()?),
                    (18, &gpu.clamped),
                    (26, &gpu.matter),
                    (28, &gpu.light),
                )),
            ),
        )
    }

    fn depth_group(&self, targets: &ViewFallTargets) -> Option<BindGroup> {
        Some(
            self.device.create_bind_group(
                "home_waterfall_depth",
                &self
                    .cache
                    .get_bind_group_layout(&self.pipelines.layouts.depth),
                &BindGroupEntries::with_indices((
                    (10, self.uniform.0.binding()?),
                    (23, &targets.light.default_view),
                    (24, &targets.motion.default_view),
                )),
            ),
        )
    }
}

/// Fills the light grid for itself and for the march, and wets the stone before the weather covers
/// it.
fn soak_the_stone(
    view: ViewQuery<FallView>,
    resources: FallResources,
    look_out: Res<LookOut>,
    mut ctx: RenderContext,
) {
    let view = view.into_inner();
    let Some(frame) = resources.frame(&view) else {
        return;
    };
    let (Some(matter), Some(light)) = (resources.matter_group(&view), resources.light_group())
    else {
        return;
    };
    let sight = view.sight(*look_out);
    if !sight.reads_the_light_grid() {
        return;
    }
    let diagnostics = ctx.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    let time_span = diagnostics.time_span(ctx.command_encoder(), "home_waterfall_stone");
    fill_grid(&mut ctx, frame.fill_matter, &matter);
    fill_grid(&mut ctx, frame.fill_light, &light);
    if let Sight::InView(within) = sight.stone {
        paint(&mut ctx, &view, &frame, frame.soak, within);
    }
    time_span.end(ctx.command_encoder());
}

/// Paints the fall where the view can see it, once everything it needs is there.
fn draw_the_fall(
    view: ViewQuery<FallView>,
    resources: FallResources,
    look_out: Res<LookOut>,
    mut in_frame: ResMut<FallInFrame>,
    mut ctx: RenderContext,
) {
    let view = view.into_inner();
    let Some(frame) = resources.frame(&view) else {
        return;
    };
    in_frame.0 = show_the_fall(view.sight(*look_out).water, |within| {
        paint_the_fall(&mut ctx, &view, &frame, within);
    });
}

/// A ready fall stands, in the picture or not: a view that looks away must not bring the city's own
/// fall back, and the loading cover must not wait for a fall nobody looks at.
fn show_the_fall(sight: Sight, paint: impl FnOnce(URect)) -> FallFate {
    if let Sight::InView(within) = sight {
        paint(within);
    }
    FallFate::Drawn
}

/// The water over everything drawn so far, the drops, and what TAA has to know of both.
fn paint_the_fall(ctx: &mut RenderContext, view: &FallViewItem, frame: &FallFrame, within: URect) {
    let diagnostics = ctx.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    let time_span = diagnostics.time_span(ctx.command_encoder(), "home_waterfall");
    march_the_fall(ctx, view.targets, frame, within);
    paint(ctx, view, frame, frame.upsample, within);
    if view.is_near_the_lip() {
        scatter_the_drops(ctx, view, frame);
    }
    if view.pipelines.motion == Motion::Read {
        hold_the_depth(ctx, view.prepass, frame);
    }
    time_span.end(ctx.command_encoder());
}

fn fill_grid(ctx: &mut RenderContext, pipeline: &ComputePipeline, group: &BindGroup) {
    let groups = UVec3::new(
        GRID_CELLS.x.div_ceil(GRID_WORKGROUP),
        GRID_CELLS.y.div_ceil(GRID_WORKGROUP),
        GRID_CELLS.z.div_ceil(GRID_WORKGROUP),
    );
    let mut pass = ctx
        .command_encoder()
        .begin_compute_pass(&ComputePassDescriptor {
            label: Some("home_waterfall_grid"),
            timestamp_writes: None,
        });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, group, &[]);
    pass.dispatch_workgroups(groups.x, groups.y, groups.z);
}

/// The march's texels that painting the pixels `painted` reads, of a target of `size` texels.
fn texels_under(painted: URect, size: UVec2) -> URect {
    let around = UVec2::splat(TEXELS_READ_AROUND);
    URect {
        min: (painted.min / DOWNSCALE).saturating_sub(around),
        max: (low_res_size(painted.max, DOWNSCALE) + around).min(size),
    }
}

/// Cleared to no water (`CLEAR` in `home_weather.wesl`): no light, and all of the picture stays.
fn no_water_attachment(view: &TextureView) -> Option<RenderPassColorAttachment<'_>> {
    let mut attachment = cleared_attachment(view)?;
    attachment.ops.load = LoadOp::Clear(LinearRgba::BLACK.into());
    Some(attachment)
}

/// The march into its own targets, in the texels that painting `painted` reads.
fn march_the_fall(
    ctx: &mut RenderContext,
    targets: &ViewFallTargets,
    frame: &FallFrame,
    painted: URect,
) {
    let size = targets.light.texture.size();
    let texels = texels_under(painted, UVec2::new(size.width, size.height));
    let mut pass = ctx
        .command_encoder()
        .begin_render_pass(&RenderPassDescriptor {
            label: Some("home_waterfall_march"),
            color_attachments: &[
                no_water_attachment(&targets.light.default_view),
                cleared_attachment(&targets.motion.default_view),
                cleared_attachment(&targets.surface.default_view),
            ],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
    pass.set_scissor_rect(texels.min.x, texels.min.y, texels.width(), texels.height());
    pass.set_pipeline(frame.march);
    pass.set_bind_group(0, &frame.shade, &frame.offsets);
    if let Some(sea) = frame.sea {
        pass.set_bind_group(1, sea, &[]);
    }
    pass.draw(0..3, 0..1);
}

/// A pass of the screen shader over the pixels `within` of the picture, and of the motion vectors
/// where TAA reads them.
fn paint(
    ctx: &mut RenderContext,
    view: &FallViewItem,
    frame: &FallFrame,
    pipeline: &RenderPipeline,
    within: URect,
) {
    let mut attachments: Vec<Option<RenderPassColorAttachment>> =
        vec![loaded_attachment(view.target.main_texture_view())];
    if view.pipelines.motion == Motion::Read
        && let Some(motion) = view.prepass.motion_vectors_view()
    {
        attachments.push(loaded_attachment(motion));
    }
    let mut pass = ctx
        .command_encoder()
        .begin_render_pass(&RenderPassDescriptor {
            label: Some("home_waterfall_paint"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
    pass.set_scissor_rect(within.min.x, within.min.y, within.width(), within.height());
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &frame.screen, &frame.offsets);
    pass.draw(0..3, 0..1);
}

fn scatter_the_drops(ctx: &mut RenderContext, view: &FallViewItem, frame: &FallFrame) {
    let mut pass = ctx
        .command_encoder()
        .begin_render_pass(&RenderPassDescriptor {
            label: Some("home_waterfall_drops"),
            color_attachments: &[loaded_attachment(view.target.main_texture_view())],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
    pass.set_pipeline(frame.drops);
    pass.set_bind_group(0, &frame.screen, &frame.offsets);
    pass.draw(0..DROP_CORNERS, 0..DROPS);
}

/// The water's depth into the prepass's copy, so that TAA takes the water's motion for the water.
fn hold_the_depth(ctx: &mut RenderContext, prepass: &ViewPrepassTextures, frame: &FallFrame) {
    let Some(depth) = &prepass.depth else {
        return;
    };
    let mut pass = ctx
        .command_encoder()
        .begin_render_pass(&RenderPassDescriptor {
            label: Some("home_waterfall_depth"),
            color_attachments: &[],
            depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                view: depth.depth_stencil_views().attachment_view(),
                depth_ops: Some(Operations {
                    load: LoadOp::Load,
                    store: StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
    pass.set_pipeline(frame.hold_depth);
    pass.set_bind_group(0, &frame.depth, &[]);
    pass.draw(0..3, 0..1);
}

#[cfg(test)]
mod tests {
    use bevy::{
        camera::CameraProjection, platform::collections::HashSet, shader::ShaderCacheError,
    };

    use crate::home::look_out::RootBox;

    use super::{
        super::{FallMaps, FallStage},
        *,
    };

    const MARCH_SOURCE: &str = include_str!("../../../../../../assets/shaders/home_waterfall.wesl");

    #[test]
    fn the_shader_keeps_the_light_grid() {
        let UVec3 { x, y, z } = GRID_CELLS;
        let cells = format!("const GRID_CELLS: vec3<i32> = vec3<i32>({x}, {y}, {z});");
        assert!(MARCH_SOURCE.contains(&cells), "the shader lost: {cells}");
        let side = GRID_WORKGROUP;
        let group = format!("@compute @workgroup_size({side}, {side}, {side})");
        assert_eq!(MARCH_SOURCE.matches(&group).count(), 2, "{group}");
    }

    #[test]
    fn the_shader_reads_the_uniform_field_by_field() {
        let (_, rest) = MARCH_SOURCE
            .split_once("struct Fall {")
            .expect("the shader has the uniform");
        let (body, _) = rest.split_once('}').expect("the struct closes");
        let fields: Vec<&str> = body
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with("//"))
            .filter_map(|line| line.split_once(':').map(|(name, _)| name))
            .collect();
        assert_eq!(fields, FallUniform::FIELDS);
    }

    /// Fails if the fall does not ask where the eye can look out.
    #[test]
    fn an_eye_closed_in_away_from_its_opening_sees_nothing_of_the_fall() {
        let picture = UVec2::new(2560, 1440);
        let camera = Transform::from_xyz(222.0, 60.0, 150.0).looking_at(LIP, Vec3::Y);
        let clip_from_root =
            PerspectiveProjection::default().get_clip_from_view() * camera.to_matrix().inverse();
        // Behind the eye, which looks south at the lip.
        let opening = RootBox {
            low: Vec3::new(221.0, 59.0, 49.0),
            high: Vec3::new(223.0, 61.0, 51.0),
        };
        let sight = |look_out| sight_looking_out(look_out, clip_from_root, picture);
        assert_ne!(sight(LookOut::Everywhere).water, Sight::OutOfView);
        assert_eq!(sight(LookOut::OnlyThrough(opening)), FallSight::NOTHING);
    }

    #[test]
    fn a_fall_out_of_sight_is_not_painted_and_still_stands() {
        let mut held = HeldFall::Held {
            maps: FallMaps::blank(),
            stage: FallStage::Awaited,
        };
        held.hear_of(show_the_fall(Sight::OutOfView, |_| panic!("painted")));
        assert!(held.stands());
    }

    /// `read_texels` blends the three by three texels round the one nearest a pixel, and the
    /// march picks either pixel of a block.
    #[test]
    fn the_march_covers_every_texel_the_painted_pixels_read() {
        let size = UVec2::new(1280, 720);
        for (low, high) in [(0, 2560), (1, 2), (101, 778), (102, 779), (1439, 1440)] {
            let painted = URect::new(low, low, high, high);
            let texels = texels_under(painted, size);
            for pixel in [painted.min, painted.max - UVec2::ONE] {
                for pick in [Vec2::ZERO, Vec2::ONE] {
                    let at = (pixel.as_vec2() - pick) / DOWNSCALE as f32;
                    let middle = at.round().as_ivec2();
                    for beside in [-IVec2::ONE, IVec2::ONE] {
                        let held = (middle + beside)
                            .clamp(IVec2::ZERO, size.as_ivec2() - 1)
                            .as_uvec2();
                        assert!(held.cmpge(texels.min).all(), "{painted:?}: {held}");
                        assert!(held.cmplt(texels.max).all(), "{painted:?}: {held}");
                    }
                }
            }
        }
    }

    #[test]
    fn four_frames_of_taa_march_every_pixel_of_a_block() {
        let mut picked: Vec<[u32; 2]> = (0..4)
            .map(|frame| picked_pixel(Some(frame)).as_uvec2().to_array())
            .collect();
        picked.sort_unstable();
        assert_eq!(picked, [[0, 0], [0, 1], [1, 0], [1, 1]]);
        assert_eq!(picked_pixel(None), Vec2::ONE);
    }

    /// So that Clouds, antialiasing and golden light change without a frame that lacks the fall.
    #[test]
    fn whatever_the_player_switches_to_is_compiled_before_the_fall_stands() {
        for now in HOME_PICTURES {
            let keys = every_key(now);
            let compiled: HashSet<FallPipelineKey> = keys.iter().copied().collect();
            assert_eq!(compiled.len(), keys.len(), "{now:?}: a pipeline twice");
            for picture in HOME_PICTURES {
                for motion in [Motion::Unread, Motion::Read] {
                    assert!(compiled.contains(&FallPipelineKey::Soak { picture, motion }));
                    assert!(compiled.contains(&FallPipelineKey::Upsample { picture, motion }));
                }
                assert!(compiled.contains(&FallPipelineKey::Drops { picture }));
            }
            for world in [CloudWorld::Layers, CloudWorld::Sea] {
                assert!(compiled.contains(&FallPipelineKey::March { world }));
            }
        }
    }

    #[test]
    fn a_picture_home_does_not_know_is_compiled_as_well() {
        let picture = TextureFormat::Bgra8UnormSrgb;
        assert!(every_key(picture).contains(&FallPipelineKey::Drops { picture }));
    }

    #[test]
    fn a_shader_still_to_load_is_waited_for_and_a_broken_one_is_not() {
        let queued = CachedPipelineState::Queued;
        let loading = CachedPipelineState::Err(ShaderCacheError::ShaderImportNotYetAvailable);
        let broken =
            CachedPipelineState::Err(ShaderCacheError::ProcessShaderError("no `;`".into()));
        assert!(matches!(
            Readiness::of([&queued, &loading]),
            Readiness::Compiling
        ));
        assert!(matches!(
            Readiness::of([&queued, &broken]),
            Readiness::Failed(reason) if reason.contains("no `;`")
        ));
    }
}
