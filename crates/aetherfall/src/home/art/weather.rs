//! The Home weather (FX-06): the 3d_assets cliff-weather study's clouds and fog around Rock City,
//! drawn as a pass of its own at a reduced resolution.
//!
//! - **What shows.** The study's five layers (`assets/shaders/home_weather.wesl`): the low bank
//!   under the cliff with its walkway veil, the far-cliff mist, the rim cumulus ring and the
//!   upper shell, with the study's winds. Positions are the study's metres from the city root.
//! - **When.** In Home only, on the one active perspective camera, while the sky shows (F6 hides
//!   both) and the Settings row "Clouds" is Low or High. Off is the default until the budget
//!   walk (`tools/walk_home_weather.sh`) measures the pass; leaving Home takes it off.
//! - **The pass.** Two render systems in Bevy's `Core3d` schedule, after the main pass (opaque
//!   and transparent) and before early post-processing, so before tonemapping. The march reads
//!   the camera's depth prepass (the sky supplies one) and writes a quarter- or half-resolution
//!   pair: radiance and transmittance, and the view depth it marched to. The upsample blends the
//!   four nearest texels by depth into the linear HDR target: scene * transmittance + radiance.
//! - **HDR.** The composite needs a linear target, so the camera carries `Hdr` while the weather
//!   shows. [`WeatherHdr`] marks an `Hdr` the weather added; only that one comes off again, and
//!   not while bloom (the Rock City look) still needs it. The tonemapper is never changed.
//! - **Clock and light.** The clouds drift on the presentation clock, held by pause, Settings and
//!   Reduce Motion. F4's daylight dims the sun and the ambient light and tints them blue at night.
//! - **The region guard.** The study assumes a camera in the clear centre: inside the rim, above
//!   the bank and under the shell. Outside it, [`orderable_layers`] drops each layer the march
//!   cannot order, and the first drop of a visit is logged once.
//! - **`gt_*`.** None fits: `gt_atmos`'s fog pass is a full-resolution ground fog with a fixed
//!   six-entry bind group and its own clock, and is not a dependency here; the template has no
//!   other render-pass helper. Bevy's volumetric fog and FXAA are the patterns followed.

use std::{fmt, time::Duration};

use bevy::{
    asset::{AssetLoader, LoadContext, RenderAssetUsages, io::Reader},
    camera::Hdr,
    core_pipeline::{
        FullscreenShader,
        prepass::ViewPrepassTextures,
        schedule::{Core3d, Core3dSystems},
    },
    ecs::query::QueryItem,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    pbr::PbrPlugin,
    post_process::bloom::Bloom,
    prelude::*,
    render::{
        GpuResourceAppExt, Render, RenderApp, RenderStartup, RenderSystems,
        camera::ExtractedCamera,
        diagnostic::RecordDiagnostics,
        extract_component::{ExtractComponent, ExtractComponentPlugin},
        render_asset::RenderAssets,
        render_resource::{
            BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent,
            BlendFactor, BlendOperation, BlendState, CachedRenderPipelineId, ColorTargetState,
            ColorWrites, DynamicUniformBuffer, Extent3d, FragmentState, LoadOp, Operations,
            PipelineCache, RenderPassColorAttachment, RenderPassDescriptor,
            RenderPipelineDescriptor, SamplerBindingType, ShaderStages, ShaderType,
            SpecializedRenderPipeline, SpecializedRenderPipelines, StoreOp, TextureDescriptor,
            TextureDimension, TextureFormat, TextureSampleType, TextureUsages, TextureView,
            binding_types::{
                sampler, texture_2d, texture_3d, texture_depth_2d, texture_depth_2d_multisampled,
                uniform_buffer,
            },
        },
        renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery},
        sync_component::SyncComponent,
        texture::{CachedTexture, GpuImage, TextureCache},
        view::{ExtractedView, Msaa, ViewTarget},
    },
    shader::Shader,
    transform::TransformSystems,
};
use gt_settings::{GameChoice, GameRow, GameRows, ReduceMotion, Settings, settings_closed};

use super::{SkyDeckAltitude, SkyRoot};
use crate::{
    AppState,
    home::{TableLight, light::daylight_fraction, table_light_consumers, text::HomeText},
    pause::pause_closed,
};

const MARCH_SHADER: &str = "shaders/home_weather.wesl";
const UPSAMPLE_SHADER: &str = "shaders/home_weather_upsample.wesl";
const BILLOWS: &str = "art/home/billows.rgba8";

/// The Settings row's key: `game.clouds` in the settings file.
const CLOUDS_SETTING: &str = "clouds";

/// The billows volume: 128 texels a side, four bytes each (`assets/art/home/SOURCES.md`).
const BILLOWS_SIDE: u32 = 128;
const BILLOWS_BYTES: usize = (BILLOWS_SIDE * BILLOWS_SIDE * BILLOWS_SIDE * 4) as usize;

/// The region the study's layers are ordered for, in its metres from the city root: the bank's
/// top, the rim of the cumulus ring and the inner sphere of the upper shell around its centre.
const BANK_TOP_M: f32 = -78.0;
const RIM_RADIUS_M: f32 = 790.0;
const SHELL_CENTRE: Vec3 = Vec3::new(0.0, -1_950.0, 0.0);
const SHELL_INNER_RADIUS_M: f32 = 2_400.0;

/// What is left of the sun and the ambient light at F4's night (daylight 0), so the clouds stay
/// faintly readable against the night sky. A first guess, to judge on the walk's night pictures.
const NIGHT_SUN_SHARE: f32 = 0.08;
const NIGHT_AMBIENT_SHARE: f32 = 0.35;

/// The march's pair of low-resolution targets: linear radiance with transmittance, and the view
/// depth of the surface each texel marched to (the upsample's edge test).
const RADIANCE_FORMAT: TextureFormat = TextureFormat::Rgba16Float;
const MARCH_DEPTH_FORMAT: TextureFormat = TextureFormat::R32Float;
/// Bevy's HDR main texture. Without it the composite would not be linear, so nothing is drawn.
const HDR_FORMAT: TextureFormat = TextureFormat::Rgba16Float;

/// Scene times transmittance plus radiance: the upsample's colour is (radiance, transmittance).
const COMPOSITE: BlendState = BlendState {
    color: BlendComponent {
        src_factor: BlendFactor::One,
        dst_factor: BlendFactor::SrcAlpha,
        operation: BlendOperation::Add,
    },
    alpha: BlendComponent {
        src_factor: BlendFactor::Zero,
        dst_factor: BlendFactor::One,
        operation: BlendOperation::Add,
    },
};

/// The Clouds row's choices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CloudQuality {
    Off,
    Low,
    High,
}

impl CloudQuality {
    /// Off until the pass has a measured GPU cost: the live Home look must not change for the
    /// other walks before the budget walk passes.
    const DEFAULT: Self = Self::Off;

    /// The quality a stored `game.clouds` value names; a missing or unknown one is the default.
    fn from_setting(value: Option<&str>) -> Self {
        match value {
            Some("low") => Self::Low,
            Some("high") => Self::High,
            Some("off") => Self::Off,
            _ => Self::DEFAULT,
        }
    }

    fn budget(self) -> Option<MarchBudget> {
        match self {
            Self::Off => None,
            Self::Low => Some(MarchBudget {
                downscale: 4,
                sun_steps: 4,
                bank_steps: 24,
                mist_steps: 16,
                ring_steps: 32,
                shell_steps: 24,
            }),
            Self::High => Some(MarchBudget {
                downscale: 2,
                sun_steps: 6,
                bank_steps: 40,
                mist_steps: 24,
                ring_steps: 48,
                shell_steps: 32,
            }),
        }
    }
}

/// How much one weather frame marches: the target's divisor of the window on each axis, the
/// sun steps of each shadow march, and the primary steps of each layer. The study marched
/// several hundred steps a layer offline; these are first guesses for the budget walk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MarchBudget {
    downscale: u32,
    sun_steps: u32,
    bank_steps: u32,
    mist_steps: u32,
    ring_steps: u32,
    shell_steps: u32,
}

/// The study's layers as the shader's bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Layers(u32);

impl Layers {
    const BANK: Self = Self(1);
    const VEIL: Self = Self(2);
    const MIST: Self = Self(4);
    const RING: Self = Self(8);
    const SHELL: Self = Self(16);
    const ALL: Self = Self(31);

    fn contains(self, layers: Self) -> bool {
        self.0 & layers.0 == layers.0
    }

    fn without(self, layers: Self) -> Self {
        Self(self.0 & !layers.0)
    }

    fn missing_names(self) -> Vec<&'static str> {
        [
            (Self::BANK, "bank"),
            (Self::VEIL, "veil"),
            (Self::MIST, "mist"),
            (Self::RING, "ring"),
            (Self::SHELL, "shell"),
        ]
        .into_iter()
        .filter(|(layer, _)| !self.contains(*layer))
        .map(|(_, name)| name)
        .collect()
    }
}

impl std::ops::BitOr for Layers {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// The layers the study's march can order from `eye`, in its metres from the city root. Inside
/// or under the bank the bank and its veil need intersections it lacks; outside the rim the
/// ring's march starts from the wrong side; at or past the shell's inner sphere the shell is
/// entered from within. The mist is measured from the viewer, so it always stays.
fn orderable_layers(eye: Vec3) -> Layers {
    let mut layers = Layers::ALL;
    if eye.y <= BANK_TOP_M {
        layers = layers.without(Layers::BANK | Layers::VEIL);
    }
    if eye.xz().length() >= RIM_RADIUS_M {
        layers = layers.without(Layers::RING);
    }
    if eye.distance(SHELL_CENTRE) >= SHELL_INNER_RADIUS_M {
        layers = layers.without(Layers::SHELL);
    }
    layers
}

/// The weather on the Home camera: what one frame of the pass needs from the main world.
#[derive(Component, Clone, Debug)]
struct HomeWeather {
    budget: MarchBudget,
    /// Presentation time the clouds have drifted for.
    clock: Duration,
    /// F4's way from night (0) to day (1).
    daylight: f32,
    layers: Layers,
    /// The city root in world space: the study's origin.
    origin: Vec3,
    /// Held while the weather shows, so the volume leaves the GPU with it.
    billows: Option<Handle<Image>>,
    /// Whether this visit has logged the region guard's first drop.
    guard_logged: bool,
}

#[cfg(test)]
impl HomeWeather {
    fn budget(&self) -> MarchBudget {
        self.budget
    }

    fn layers(&self) -> Layers {
        self.layers
    }

    fn origin(&self) -> Vec3 {
        self.origin
    }
}

impl HomeWeather {
    fn time_s(&self) -> f32 {
        self.clock.as_secs_f32()
    }

    /// The light uniform: the sun's share, the ambient share and how far into the night.
    fn light(&self) -> Vec4 {
        Vec4::new(
            share_by_daylight(NIGHT_SUN_SHARE, self.daylight),
            share_by_daylight(NIGHT_AMBIENT_SHARE, self.daylight),
            1.0 - self.daylight,
            0.0,
        )
    }

    fn extracted(&self) -> ExtractedWeather {
        ExtractedWeather {
            budget: self.budget,
            time_s: self.time_s(),
            light: self.light(),
            layers: self.layers,
            origin: self.origin,
            billows: self.billows.as_ref().map(Handle::id),
        }
    }
}

/// A light's share at `daylight`: `night` at 0, all of it at 1.
fn share_by_daylight(night: f32, daylight: f32) -> f32 {
    night + (1.0 - night) * daylight
}

/// Marks a camera whose `Hdr` the weather added, so leaving takes off only that one.
#[derive(Component)]
struct WeatherHdr;

pub(super) fn add(app: &mut App) {
    app.add_systems(
        Startup,
        register_clouds_setting
            .run_if(resource_exists::<GameRows>)
            .run_if(resource_exists::<HomeText>),
    )
    .add_systems(
        Update,
        advance_the_clock
            .run_if(in_state(AppState::Home))
            .run_if(pause_closed)
            .run_if(settings_closed()),
    )
    .add_systems(
        PostUpdate,
        (ride_the_home_camera, follow_the_camera)
            .chain()
            .after(TransformSystems::Propagate)
            .run_if(in_state(AppState::Home)),
    )
    // F4 writes the light in PostUpdate: read it in the same frame, like the sky.
    .add_systems(
        PostUpdate,
        follow_the_daylight
            .in_set(table_light_consumers())
            .after(ride_the_home_camera)
            .run_if(in_state(AppState::Home)),
    )
    .add_systems(OnExit(AppState::Home), leave_every_camera);
    if app.world().contains_resource::<Assets<Image>>() {
        app.init_asset_loader::<BillowsLoader>();
    }
    if app.is_plugin_added::<PbrPlugin>() {
        add_render(app);
    }
}

fn register_clouds_setting(text: Res<HomeText>, mut rows: ResMut<GameRows>) {
    rows.register_game_row(clouds_row(&text))
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
}

/// The Game tab's "Clouds" row: Off, Low and High, Off by default.
fn clouds_row(text: &HomeText) -> GameRow {
    let choice = |value: &str| GameChoice {
        value: value.to_owned(),
        label: text.line(&format!("weather.clouds.{value}")).to_owned(),
    };
    GameRow {
        key: CLOUDS_SETTING.to_owned(),
        label: text.line("weather.clouds_label").to_owned(),
        choices: ["off", "low", "high"].map(choice).to_vec(),
        default: "off".to_owned(),
    }
}

/// The clouds drift with the presentation clock; Reduce Motion holds them where they are.
fn advance_the_clock(
    time: Res<Time<Virtual>>,
    reduced: Option<Res<ReduceMotion>>,
    mut weathers: Query<&mut HomeWeather>,
) {
    if reduced.is_some_and(|reduced| reduced.on()) {
        return;
    }
    for mut weather in &mut weathers {
        weather.clock += time.delta();
    }
}

/// What a Home camera carries, as [`ride_the_home_camera`] reads it.
type HomeCameras<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Camera,
        &'static Projection,
        Has<HomeWeather>,
        Has<Hdr>,
        Has<WeatherHdr>,
        Has<Bloom>,
    ),
    With<Camera3d>,
>;

/// The billows the weather holds while it shows. A headless app without images holds none.
#[derive(bevy::ecs::system::SystemParam)]
struct BillowsSource<'w> {
    server: Res<'w, AssetServer>,
    images: Option<Res<'w, Assets<Image>>>,
}

impl BillowsSource<'_> {
    fn load(&self) -> Option<Handle<Image>> {
        self.images.as_ref().map(|_| self.server.load(BILLOWS))
    }
}

/// The weather's budget while the sky shows and the Clouds row asks for it.
fn wanted_budget(settings: Option<&Settings>, sky_shows: bool) -> Option<MarchBudget> {
    let quality = CloudQuality::from_setting(settings.and_then(|s| s.game_value(CLOUDS_SETTING)));
    quality.budget().filter(|_| sky_shows)
}

/// The one active perspective camera, as the sky frames it; none when there are several.
fn the_home_camera(cameras: &HomeCameras) -> Option<Entity> {
    let mut active = cameras.iter().filter(|(_, camera, projection, ..)| {
        camera.is_active && matches!(projection, Projection::Perspective(_))
    });
    match (active.next(), active.next()) {
        (Some((entity, ..)), None) => Some(entity),
        _ => None,
    }
}

/// Puts the weather on the Home camera, keeps its budget and `Hdr` current, and takes it off
/// every other camera.
fn ride_the_home_camera(
    mut commands: Commands,
    settings: Option<Res<Settings>>,
    sky: Query<(), With<SkyRoot>>,
    deck: Res<SkyDeckAltitude>,
    billows: BillowsSource,
    cameras: HomeCameras,
    mut weathers: Query<&mut HomeWeather>,
) {
    let budget = wanted_budget(settings.as_deref(), !sky.is_empty());
    let rider = budget.and(the_home_camera(&cameras));
    for (entity, _, _, carries, has_hdr, owns_hdr, has_bloom) in &cameras {
        if Some(entity) != rider {
            if carries {
                take_the_weather_off(&mut commands, entity, owns_hdr, has_bloom);
            }
            continue;
        }
        let Some(budget) = budget else { continue };
        if let Ok(mut weather) = weathers.get_mut(entity) {
            if weather.budget != budget {
                weather.budget = budget;
            }
        } else {
            let origin = Vec3::Y * deck.0;
            commands.entity(entity).insert(HomeWeather {
                budget,
                clock: Duration::ZERO,
                daylight: 1.0,
                layers: Layers::ALL,
                origin,
                billows: billows.load(),
                guard_logged: false,
            });
        }
        // The look takes its Hdr off when it goes; the weather still needs one.
        if !has_hdr {
            commands.entity(entity).insert((Hdr, WeatherHdr));
        }
    }
}

/// Back to what the camera had: no weather, and no `Hdr` unless someone else needs it.
fn take_the_weather_off(commands: &mut Commands, camera: Entity, owns_hdr: bool, has_bloom: bool) {
    let mut entity = commands.entity(camera);
    entity.remove::<HomeWeather>();
    if owns_hdr {
        entity.remove::<WeatherHdr>();
        // Bloom requires the HDR target: the look owns it now.
        if !has_bloom {
            entity.remove::<Hdr>();
        }
    }
}

type RiddenCameras<'w, 's> =
    Query<'w, 's, (Entity, Has<WeatherHdr>, Has<Bloom>), Or<(With<HomeWeather>, With<WeatherHdr>)>>;

fn leave_every_camera(mut commands: Commands, cameras: RiddenCameras) {
    for (camera, owns_hdr, has_bloom) in &cameras {
        take_the_weather_off(&mut commands, camera, owns_hdr, has_bloom);
    }
}

/// The region guard: the layers the march can order from where the camera stands now.
fn follow_the_camera(mut weathers: Query<(&GlobalTransform, &mut HomeWeather)>) {
    for (transform, mut weather) in &mut weathers {
        let layers = orderable_layers(transform.translation() - weather.origin);
        if weather.layers != layers {
            weather.layers = layers;
        }
        if layers != Layers::ALL && !weather.guard_logged {
            weather.guard_logged = true;
            info!(
                "Home weather: the camera left the clear centre; dropped {}",
                layers.missing_names().join(", ")
            );
        }
    }
}

/// F4's dawn and night dim the weather's light with the sky's daylight.
fn follow_the_daylight(light: Option<Res<TableLight>>, mut weathers: Query<&mut HomeWeather>) {
    let daylight = light.map_or(1.0, |light| daylight_fraction(light.daylight_pm));
    for mut weather in &mut weathers {
        if weather.daylight != daylight {
            weather.daylight = daylight;
        }
    }
}

/// A `billows.rgba8` file of another size, or one that cannot be read.
#[derive(Debug)]
enum BillowsError {
    Size { bytes: usize },
    Read(std::io::Error),
}

impl fmt::Display for BillowsError {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Size { bytes } => write!(
                formatter,
                "the billows volume has {bytes} bytes, expected {BILLOWS_BYTES} (an LFS pointer?)"
            ),
            Self::Read(error) => write!(formatter, "the billows volume cannot be read: {error}"),
        }
    }
}

impl std::error::Error for BillowsError {}

/// The billows as a repeating, trilinearly filtered 3D image of linear texels.
fn billows_image(bytes: Vec<u8>) -> Result<Image, BillowsError> {
    if bytes.len() != BILLOWS_BYTES {
        return Err(BillowsError::Size { bytes: bytes.len() });
    }
    let mut image = Image::new(
        Extent3d {
            width: BILLOWS_SIDE,
            height: BILLOWS_SIDE,
            depth_or_array_layers: BILLOWS_SIDE,
        },
        TextureDimension::D3,
        bytes,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        address_mode_w: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    Ok(image)
}

/// Loads `.rgba8` volumes: raw texels, no header.
#[derive(Default, TypePath)]
struct BillowsLoader;

impl AssetLoader for BillowsLoader {
    type Asset = Image;
    type Settings = ();
    type Error = BillowsError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &Self::Settings,
        _load_context: &mut LoadContext<'_>,
    ) -> Result<Image, BillowsError> {
        let mut bytes = Vec::new();
        reader
            .read_to_end(&mut bytes)
            .await
            .map_err(BillowsError::Read)?;
        billows_image(bytes)
    }

    fn extensions(&self) -> &[&str] {
        &["rgba8"]
    }
}

// ---- The render world ------------------------------------------------------------------------

/// One frame of the weather on a view, extracted from [`HomeWeather`].
#[derive(Component, Clone)]
struct ExtractedWeather {
    budget: MarchBudget,
    time_s: f32,
    light: Vec4,
    layers: Layers,
    origin: Vec3,
    billows: Option<AssetId<Image>>,
}

/// The view's two pipelines, and whether its depth prepass is multisampled.
#[derive(Component)]
struct ViewWeatherPipelines {
    march: CachedRenderPipelineId,
    upsample: CachedRenderPipelineId,
    multisampled: bool,
}

/// The view's low-resolution targets, from Bevy's texture cache, which frees them a few frames
/// after the weather stops asking.
#[derive(Component)]
struct ViewWeatherTargets {
    radiance: CachedTexture,
    depth: CachedTexture,
}

/// Where the view's uniform sits in [`WeatherUniformBuffer`].
#[derive(Component)]
struct ViewWeatherUniform {
    offset: u32,
}

impl SyncComponent<RenderApp> for HomeWeather {
    // Removing the weather removes everything the render world prepared for the view.
    type Target = (
        ExtractedWeather,
        ViewWeatherPipelines,
        ViewWeatherTargets,
        ViewWeatherUniform,
    );
}

impl ExtractComponent<RenderApp> for HomeWeather {
    type QueryData = &'static Self;
    type QueryFilter = With<Camera>;
    type Out = ExtractedWeather;

    fn extract_component(weather: QueryItem<'_, '_, Self::QueryData>) -> Option<ExtractedWeather> {
        Some(weather.extracted())
    }
}

/// The GPU form of one view's weather. Keep in step with `struct Weather` in both shaders.
#[derive(ShaderType)]
struct WeatherUniform {
    view_from_clip: Mat4,
    world_from_view: Mat4,
    /// The city root in world space, and the presentation time in seconds.
    origin_time: Vec4,
    /// Sun share, ambient share, night share, unused.
    light: Vec4,
    /// Low-resolution width and height, the downscale, and 1 for an orthographic camera.
    low_res: Vec4,
    /// Primary steps of the bank, the mist, the ring and the shell.
    steps: UVec4,
    /// Sun steps, the layer bits, unused, unused.
    sun_layers: UVec4,
}

impl WeatherUniform {
    #[cfg(test)]
    const FIELDS: [&'static str; 7] = [
        "view_from_clip",
        "world_from_view",
        "origin_time",
        "light",
        "low_res",
        "steps",
        "sun_layers",
    ];

    fn new(view: &ExtractedView, weather: &ExtractedWeather, low_res: UVec2) -> Self {
        let budget = weather.budget;
        // Bevy's rule: an orthographic projection has 1 in its last cell.
        let orthographic = view.clip_from_view.w_axis.w == 1.0;
        Self {
            view_from_clip: view.clip_from_view.inverse(),
            world_from_view: view.world_from_view.to_matrix(),
            origin_time: weather.origin.extend(weather.time_s),
            light: weather.light,
            low_res: Vec4::new(
                low_res.x as f32,
                low_res.y as f32,
                budget.downscale as f32,
                f32::from(u8::from(orthographic)),
            ),
            steps: UVec4::new(
                budget.bank_steps,
                budget.mist_steps,
                budget.ring_steps,
                budget.shell_steps,
            ),
            sun_layers: UVec4::new(budget.sun_steps, weather.layers.0, 0, 0),
        }
    }
}

#[derive(Resource, Default, Deref, DerefMut)]
struct WeatherUniformBuffer(DynamicUniformBuffer<WeatherUniform>);

/// The low-resolution target's size for a window of `full` pixels, rounded up.
fn low_res_size(full: UVec2, downscale: u32) -> UVec2 {
    ((full + UVec2::splat(downscale - 1)) / downscale).max(UVec2::ONE)
}

/// Bind group layouts for one kind of depth prepass.
struct WeatherLayouts {
    march: BindGroupLayoutDescriptor,
    upsample: BindGroupLayoutDescriptor,
}

impl WeatherLayouts {
    fn new(multisampled: bool) -> Self {
        let depth = if multisampled {
            texture_depth_2d_multisampled()
        } else {
            texture_depth_2d()
        };
        let uniform = uniform_buffer::<WeatherUniform>(true);
        let march = BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                uniform,
                depth,
                texture_3d(TextureSampleType::Float { filterable: true }),
                sampler(SamplerBindingType::Filtering),
            ),
        );
        let upsample = BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                uniform,
                depth,
                texture_2d(TextureSampleType::Float { filterable: false }),
                texture_2d(TextureSampleType::Float { filterable: false }),
            ),
        );
        Self {
            march: BindGroupLayoutDescriptor::new("home_weather_march", &march),
            upsample: BindGroupLayoutDescriptor::new("home_weather_upsample", &upsample),
        }
    }
}

#[derive(Resource)]
struct WeatherPipelines {
    single: WeatherLayouts,
    multisampled: WeatherLayouts,
    fullscreen: FullscreenShader,
    march_shader: Handle<Shader>,
    upsample_shader: Handle<Shader>,
}

impl WeatherPipelines {
    fn layouts(&self, multisampled: bool) -> &WeatherLayouts {
        if multisampled {
            &self.multisampled
        } else {
            &self.single
        }
    }

    fn fragment(
        &self,
        shader: &Handle<Shader>,
        entry: &'static str,
        multisampled: bool,
    ) -> FragmentState {
        FragmentState {
            shader: shader.clone(),
            shader_defs: if multisampled {
                vec!["MULTISAMPLED".into()]
            } else {
                Vec::new()
            },
            entry_point: Some(entry.into()),
            ..default()
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum WeatherPipelineKey {
    March {
        multisampled: bool,
    },
    Upsample {
        multisampled: bool,
        target_format: TextureFormat,
    },
}

impl SpecializedRenderPipeline for WeatherPipelines {
    type Key = WeatherPipelineKey;

    fn specialize(&self, key: Self::Key) -> RenderPipelineDescriptor {
        let (label, layout, fragment) = match key {
            WeatherPipelineKey::March { multisampled } => (
                "home_weather_march",
                self.layouts(multisampled).march.clone(),
                FragmentState {
                    targets: vec![
                        Some(ColorTargetState {
                            format: RADIANCE_FORMAT,
                            blend: None,
                            write_mask: ColorWrites::ALL,
                        }),
                        Some(ColorTargetState {
                            format: MARCH_DEPTH_FORMAT,
                            blend: None,
                            write_mask: ColorWrites::ALL,
                        }),
                    ],
                    ..self.fragment(&self.march_shader, "march", multisampled)
                },
            ),
            WeatherPipelineKey::Upsample {
                multisampled,
                target_format,
            } => (
                "home_weather_upsample",
                self.layouts(multisampled).upsample.clone(),
                FragmentState {
                    targets: vec![Some(ColorTargetState {
                        format: target_format,
                        blend: Some(COMPOSITE),
                        write_mask: ColorWrites::ALL,
                    })],
                    ..self.fragment(&self.upsample_shader, "upsample", multisampled)
                },
            ),
        };
        RenderPipelineDescriptor {
            label: Some(label.into()),
            layout: vec![layout],
            vertex: self.fullscreen.to_vertex_state(),
            fragment: Some(fragment),
            ..default()
        }
    }
}

fn add_render(app: &mut App) {
    app.add_plugins(ExtractComponentPlugin::<HomeWeather>::default());
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render_app
        .init_gpu_resource::<SpecializedRenderPipelines<WeatherPipelines>>()
        .init_gpu_resource::<WeatherUniformBuffer>()
        .add_systems(RenderStartup, init_weather_pipelines)
        .add_systems(
            Render,
            (
                prepare_weather_pipelines.in_set(RenderSystems::Prepare),
                prepare_weather_uniforms.in_set(RenderSystems::Prepare),
                prepare_weather_targets.in_set(RenderSystems::PrepareResources),
            ),
        )
        .add_systems(
            Core3d,
            draw_home_weather
                .after(Core3dSystems::MainPass)
                .before(Core3dSystems::EarlyPostProcess),
        );
}

fn init_weather_pipelines(
    mut commands: Commands,
    fullscreen: Res<FullscreenShader>,
    server: Res<AssetServer>,
) {
    commands.insert_resource(WeatherPipelines {
        single: WeatherLayouts::new(false),
        multisampled: WeatherLayouts::new(true),
        fullscreen: fullscreen.clone(),
        march_shader: server.load(MARCH_SHADER),
        upsample_shader: server.load(UPSAMPLE_SHADER),
    });
}

fn prepare_weather_pipelines(
    mut commands: Commands,
    cache: Res<PipelineCache>,
    mut specialized: ResMut<SpecializedRenderPipelines<WeatherPipelines>>,
    pipelines: Res<WeatherPipelines>,
    views: Query<(Entity, &ExtractedView, &Msaa), With<ExtractedWeather>>,
) {
    for (entity, view, msaa) in &views {
        let multisampled = msaa.samples() > 1;
        let march = specialized.specialize(
            &cache,
            &pipelines,
            WeatherPipelineKey::March { multisampled },
        );
        let upsample = specialized.specialize(
            &cache,
            &pipelines,
            WeatherPipelineKey::Upsample {
                multisampled,
                target_format: view.target_format,
            },
        );
        commands.entity(entity).insert(ViewWeatherPipelines {
            march,
            upsample,
            multisampled,
        });
    }
}

type WeatherViews<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static ExtractedView,
        &'static ExtractedCamera,
        &'static ExtractedWeather,
    ),
>;

fn prepare_weather_uniforms(
    mut commands: Commands,
    mut buffer: ResMut<WeatherUniformBuffer>,
    views: WeatherViews,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    let Some(mut writer) = buffer.get_writer(views.iter().len(), &device, &queue) else {
        return;
    };
    for (entity, view, camera, weather) in &views {
        let Some(full) = camera.physical_viewport_size else {
            continue;
        };
        let low_res = low_res_size(full, weather.budget.downscale);
        let offset = writer.write(&WeatherUniform::new(view, weather, low_res));
        commands
            .entity(entity)
            .insert(ViewWeatherUniform { offset });
    }
}

fn low_res_target(
    label: &'static str,
    size: UVec2,
    format: TextureFormat,
) -> TextureDescriptor<'static> {
    TextureDescriptor {
        label: Some(label),
        size: Extent3d {
            width: size.x,
            height: size.y,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    }
}

fn prepare_weather_targets(
    mut commands: Commands,
    mut textures: ResMut<TextureCache>,
    device: Res<RenderDevice>,
    views: Query<(Entity, &ExtractedCamera, &ExtractedWeather)>,
) {
    for (entity, camera, weather) in &views {
        let Some(full) = camera.physical_viewport_size else {
            continue;
        };
        let size = low_res_size(full, weather.budget.downscale);
        let radiance = low_res_target("home_weather_radiance", size, RADIANCE_FORMAT);
        let depth = low_res_target("home_weather_depth", size, MARCH_DEPTH_FORMAT);
        commands.entity(entity).insert(ViewWeatherTargets {
            radiance: textures.get(&device, radiance),
            depth: textures.get(&device, depth),
        });
    }
}

/// A low-resolution target the march fills completely.
fn cleared_attachment(view: &TextureView) -> Option<RenderPassColorAttachment<'_>> {
    Some(RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: Operations {
            load: LoadOp::Clear(Default::default()),
            store: StoreOp::Store,
        },
    })
}

/// The scene the upsample blends over.
fn loaded_attachment(view: &TextureView) -> Option<RenderPassColorAttachment<'_>> {
    Some(RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: Operations {
            load: LoadOp::Load,
            store: StoreOp::Store,
        },
    })
}

type WeatherView<'w, 's> = ViewQuery<
    'w,
    's,
    (
        &'static ViewTarget,
        &'static ViewPrepassTextures,
        &'static ExtractedWeather,
        &'static ViewWeatherPipelines,
        &'static ViewWeatherTargets,
        &'static ViewWeatherUniform,
    ),
>;

/// The march into the low-resolution pair, then the depth-aware upsample into the HDR target.
fn draw_home_weather(
    view: WeatherView,
    cache: Res<PipelineCache>,
    pipelines: Res<WeatherPipelines>,
    uniforms: Res<WeatherUniformBuffer>,
    images: Res<RenderAssets<GpuImage>>,
    mut ctx: RenderContext,
) {
    let (target, prepass, weather, view_pipelines, targets, uniform) = view.into_inner();
    if target.main_texture_format() != HDR_FORMAT {
        return;
    }
    let (Some(march), Some(upsample), Some(depth), Some(binding), Some(billows)) = (
        cache.get_render_pipeline(view_pipelines.march),
        cache.get_render_pipeline(view_pipelines.upsample),
        prepass.depth_only_view(),
        uniforms.binding(),
        weather.billows.and_then(|id| images.get(id)),
    ) else {
        return;
    };
    let layouts = pipelines.layouts(view_pipelines.multisampled);
    let device = ctx.render_device();
    let march_group = device.create_bind_group(
        "home_weather_march",
        &cache.get_bind_group_layout(&layouts.march),
        &BindGroupEntries::sequential((
            binding.clone(),
            depth,
            &billows.texture_view,
            &billows.sampler,
        )),
    );
    let upsample_group = device.create_bind_group(
        "home_weather_upsample",
        &cache.get_bind_group_layout(&layouts.upsample),
        &BindGroupEntries::sequential((
            binding,
            depth,
            &targets.radiance.default_view,
            &targets.depth.default_view,
        )),
    );

    let diagnostics = ctx.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    let time_span = diagnostics.time_span(ctx.command_encoder(), "home_weather");
    {
        let mut pass = ctx
            .command_encoder()
            .begin_render_pass(&RenderPassDescriptor {
                label: Some("home_weather_march"),
                color_attachments: &[
                    cleared_attachment(&targets.radiance.default_view),
                    cleared_attachment(&targets.depth.default_view),
                ],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        pass.set_pipeline(march);
        pass.set_bind_group(0, &march_group, &[uniform.offset]);
        pass.draw(0..3, 0..1);
    }
    {
        let mut pass = ctx
            .command_encoder()
            .begin_render_pass(&RenderPassDescriptor {
                label: Some("home_weather_upsample"),
                color_attachments: &[loaded_attachment(target.main_texture_view())],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        pass.set_pipeline(upsample);
        pass.set_bind_group(0, &upsample_group, &[uniform.offset]);
        pass.draw(0..3, 0..1);
    }
    time_span.end(ctx.command_encoder());
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use bevy::{
        camera::Hdr, core_pipeline::tonemapping::Tonemapping, input::ButtonState,
        post_process::bloom::Bloom,
    };
    use gt_camera::OrbitCamera;
    use gt_settings::{GameRows, SetGameValue, SetReduceMotion};
    use sha2::{Digest, Sha256};

    use super::*;
    use crate::{
        home::live_home_app,
        tests::{Scratch, key, launch_app_with, tap},
    };

    /// The study's file (`cliff-weather/SHA256SUMS`): 128³ RGBA8 texels.
    const BILLOWS_BYTES: u64 = 128 * 128 * 128 * 4;
    const BILLOWS_SHA256: &str = "a13f7153fbb244a1de61bf06e7322422eb389e124276890be9823934cbd101a5";

    fn asset(path: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets")
            .join(path)
    }

    /// A test's Settings file with the Clouds row set to `choice`, or without the row.
    fn clouds_settings(scratch: &Scratch, choice: Option<&str>) {
        let lines = choice.map_or_else(String::new, |choice| format!("game.clouds = {choice}\n"));
        std::fs::write(scratch.0.join("settings.txt"), lines).expect("a settings file");
    }

    /// The Rock City preview (the look's bloom brings its own `Hdr`) with the Clouds row set.
    fn rock_city_app(scratch: &Scratch, choice: Option<&str>) -> App {
        clouds_settings(scratch, choice);
        let mut app = launch_app_with(scratch, &["--rock-city"], |_| {});
        app.update();
        app.update();
        app
    }

    /// Live Home (no look, so no `Hdr` of its own) with the Clouds row set.
    fn live_app(scratch: &Scratch, choice: &str) -> App {
        clouds_settings(scratch, Some(choice));
        let mut app = live_home_app(scratch, |_| {});
        app.update();
        app
    }

    fn choose_clouds(app: &mut App, choice: &str) {
        app.world_mut().write_message(SetGameValue {
            key: CLOUDS_SETTING.into(),
            value: choice.into(),
        });
        app.update();
        app.update();
    }

    fn weather_cameras(app: &mut App) -> Vec<Entity> {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<HomeWeather>>()
            .iter(world)
            .collect()
    }

    fn the_weather(app: &mut App) -> HomeWeather {
        let world = app.world_mut();
        world
            .query::<&HomeWeather>()
            .single(world)
            .expect("one camera carries the weather")
            .clone()
    }

    fn active_perspective_camera(app: &mut App) -> Entity {
        let world = app.world_mut();
        let cameras: Vec<Entity> = world
            .query_filtered::<(Entity, &Camera, &Projection), With<Camera3d>>()
            .iter(world)
            .filter(|(_, camera, projection)| {
                camera.is_active && matches!(projection, Projection::Perspective(_))
            })
            .map(|(entity, _, _)| entity)
            .collect();
        let [camera] = cameras.as_slice() else {
            panic!("expected one active perspective camera, found {cameras:?}");
        };
        *camera
    }

    fn state(app: &App) -> AppState {
        *app.world().resource::<State<AppState>>().get()
    }

    #[test]
    fn the_quality_row_maps_off_low_and_high_to_their_budgets() {
        assert_eq!(CloudQuality::from_setting(Some("off")).budget(), None);
        let low = CloudQuality::from_setting(Some("low")).budget().unwrap();
        assert_eq!(
            (low.downscale, low.sun_steps),
            (4, 4),
            "quarter-res, 4 sun steps"
        );
        let high = CloudQuality::from_setting(Some("high")).budget().unwrap();
        assert_eq!(
            (high.downscale, high.sun_steps),
            (2, 6),
            "half-res, 6 sun steps"
        );
        for primary in [
            |budget: MarchBudget| budget.bank_steps,
            |budget: MarchBudget| budget.mist_steps,
            |budget: MarchBudget| budget.ring_steps,
            |budget: MarchBudget| budget.shell_steps,
        ] {
            assert!(primary(low) > 0 && primary(low) < primary(high));
        }
    }

    #[test]
    fn the_clouds_default_is_off_until_the_budget_walk_measures_them() {
        assert_eq!(CloudQuality::DEFAULT, CloudQuality::Off);
        assert_eq!(CloudQuality::from_setting(None), CloudQuality::Off);
        assert_eq!(
            CloudQuality::from_setting(Some("bright")),
            CloudQuality::Off
        );

        let scratch = Scratch::new("weather-default-off");
        let mut app = rock_city_app(&scratch, None);
        assert!(weather_cameras(&mut app).is_empty());
        let world = app.world_mut();
        assert_eq!(world.query::<&WeatherHdr>().iter(world).count(), 0);
    }

    #[test]
    fn the_clouds_row_offers_off_low_and_high_from_the_home_text() {
        let scratch = Scratch::new("weather-row");
        let mut app = rock_city_app(&scratch, None);
        let text = app.world().resource::<HomeText>().clone();
        let row = clouds_row(&text);
        // GameRows has no reader: a second row with the key is refused once the first is in.
        let refusal = app
            .world_mut()
            .resource_mut::<GameRows>()
            .register_game_row(row.clone())
            .expect_err("the Clouds row is registered on startup");
        assert!(refusal.contains("already registered"), "{refusal}");

        assert_eq!(row.key, CLOUDS_SETTING);
        assert_eq!(row.label, text.line("weather.clouds_label"));
        assert_eq!(row.default, "off");
        let choices: Vec<_> = row
            .choices
            .iter()
            .map(|choice| (choice.value.as_str(), choice.label.as_str()))
            .collect();
        assert_eq!(
            choices,
            [
                ("off", text.line("weather.clouds.off")),
                ("low", text.line("weather.clouds.low")),
                ("high", text.line("weather.clouds.high")),
            ]
        );
    }

    #[test]
    fn the_clouds_choice_persists_like_the_news_rows() {
        let scratch = Scratch::new("weather-persists");
        let mut app = rock_city_app(&scratch, None);
        choose_clouds(&mut app, "low");

        let file = std::fs::read_to_string(scratch.0.join("settings.txt")).unwrap();
        assert!(
            file.lines().any(|line| line.trim() == "game.clouds = low"),
            "{file}"
        );
        assert_eq!(
            Some(the_weather(&mut app).budget()),
            CloudQuality::Low.budget()
        );
    }

    #[test]
    fn the_weather_rides_only_the_active_home_camera_and_leaves_with_home() {
        let scratch = Scratch::new("weather-home-only");
        let mut app = rock_city_app(&scratch, Some("high"));
        let idle = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                Camera {
                    is_active: false,
                    ..default()
                },
            ))
            .id();
        app.update();
        let camera = active_perspective_camera(&mut app);
        assert_eq!(weather_cameras(&mut app), [camera]);
        assert!(!app.world().entity(idle).contains::<HomeWeather>());

        for _ in 0..2 {
            tap(&mut app, KeyCode::F9);
            assert_eq!(state(&app), AppState::Match);
            assert!(
                weather_cameras(&mut app).is_empty(),
                "the battle has no weather"
            );
            let world = app.world_mut();
            assert_eq!(world.query::<&WeatherHdr>().iter(world).count(), 0);

            tap(&mut app, KeyCode::F9);
            app.update();
            assert_eq!(state(&app), AppState::Home);
            let camera = active_perspective_camera(&mut app);
            assert_eq!(weather_cameras(&mut app), [camera]);
        }
    }

    #[test]
    fn f6_hides_the_weather_with_the_sky_and_brings_it_back() {
        let scratch = Scratch::new("weather-f6");
        let mut app = rock_city_app(&scratch, Some("high"));
        assert_eq!(weather_cameras(&mut app).len(), 1);
        for _ in 0..2 {
            tap(&mut app, KeyCode::F6);
            assert!(weather_cameras(&mut app).is_empty());
            tap(&mut app, KeyCode::F6);
            assert_eq!(weather_cameras(&mut app).len(), 1);
        }
    }

    #[test]
    fn reduce_motion_holds_the_weather_clock() {
        let scratch = Scratch::new("weather-reduce-motion");
        let mut app = rock_city_app(&scratch, Some("high"));
        let before = the_weather(&mut app).time_s();
        app.update();
        let moving = the_weather(&mut app).time_s();
        assert!(moving > before, "the clouds drift: {before} then {moving}");

        app.world_mut().write_message(SetReduceMotion(true));
        app.update();
        let held = the_weather(&mut app).time_s();
        for _ in 0..3 {
            app.update();
            assert_eq!(the_weather(&mut app).time_s().to_bits(), held.to_bits());
        }

        app.world_mut().write_message(SetReduceMotion(false));
        app.update();
        app.update();
        assert!(the_weather(&mut app).time_s() > held);
    }

    #[test]
    fn f4_changes_the_weather_light_with_the_sky() {
        let scratch = Scratch::new("weather-f4");
        let mut app = rock_city_app(&scratch, Some("high"));
        let mut lights = vec![the_weather(&mut app).light()];
        // F4 cycles Original, Dawn, Night and back to Original (sky.rs).
        for _ in 0..3 {
            key(&mut app, KeyCode::F4, ButtonState::Pressed);
            app.update();
            lights.push(the_weather(&mut app).light());
            key(&mut app, KeyCode::F4, ButtonState::Released);
            app.update();
        }
        let [original, dawn, night, again] = lights.as_slice() else {
            unreachable!()
        };
        assert_ne!(original, dawn);
        assert_ne!(dawn, night);
        assert_eq!(original, again);
        assert!(
            night.x < dawn.x && dawn.x < original.x,
            "the sun share dims"
        );
        assert!(night.y < original.y, "the ambient share dims");
    }

    #[test]
    fn the_weather_adds_hdr_to_live_home_and_restores_the_camera() {
        let scratch = Scratch::new("weather-hdr-live");
        clouds_settings(&scratch, Some("off"));
        let mut app = live_home_app(&scratch, |_| {});
        app.update();
        let camera = active_perspective_camera(&mut app);
        let tonemapping = *app.world().get::<Tonemapping>(camera).unwrap();
        assert!(!app.world().entity(camera).contains::<Hdr>());

        for _ in 0..2 {
            choose_clouds(&mut app, "high");
            let entity = app.world().entity(camera);
            assert!(entity.contains::<HomeWeather>());
            assert!(entity.contains::<Hdr>() && entity.contains::<WeatherHdr>());
            assert_eq!(entity.get::<Tonemapping>(), Some(&tonemapping));

            choose_clouds(&mut app, "off");
            let entity = app.world().entity(camera);
            assert!(!entity.contains::<HomeWeather>());
            assert!(!entity.contains::<Hdr>() && !entity.contains::<WeatherHdr>());
            assert_eq!(entity.get::<Tonemapping>(), Some(&tonemapping));
        }
    }

    #[test]
    fn the_weather_never_removes_the_hdr_the_look_owns() {
        let scratch = Scratch::new("weather-hdr-look");
        let mut app = rock_city_app(&scratch, Some("high"));
        let camera = active_perspective_camera(&mut app);
        let entity = app.world().entity(camera);
        assert!(entity.contains::<Hdr>() && entity.contains::<Bloom>());
        assert!(
            !entity.contains::<WeatherHdr>(),
            "the look's Hdr is not the weather's"
        );

        choose_clouds(&mut app, "off");
        assert!(app.world().entity(camera).contains::<Hdr>());

        // Live Home: the weather's own Hdr, then the look's bloom arrives over it.
        let scratch = Scratch::new("weather-hdr-shared");
        let mut app = live_app(&scratch, "high");
        let camera = active_perspective_camera(&mut app);
        assert!(app.world().entity(camera).contains::<WeatherHdr>());
        app.world_mut().entity_mut(camera).insert(Bloom::NATURAL);
        choose_clouds(&mut app, "off");
        let entity = app.world().entity(camera);
        assert!(entity.contains::<Hdr>(), "bloom still needs the HDR target");
        assert!(!entity.contains::<WeatherHdr>());
    }

    #[test]
    fn the_weather_takes_hdr_back_when_the_look_leaves_with_it() {
        let scratch = Scratch::new("weather-hdr-return");
        let mut app = live_app(&scratch, "high");
        let camera = active_perspective_camera(&mut app);
        // What look.rs does on F3 back to live Home: Hdr goes with the bloom.
        app.world_mut().entity_mut(camera).remove::<Hdr>();
        app.update();
        let entity = app.world().entity(camera);
        assert!(entity.contains::<Hdr>() && entity.contains::<WeatherHdr>());
    }

    #[test]
    fn the_region_guard_drops_the_layers_it_cannot_order() {
        let clear = Vec3::new(0.0, 100.0, 0.0);
        assert_eq!(orderable_layers(clear), Layers::ALL);

        let past_the_rim = orderable_layers(Vec3::new(900.0, 100.0, 0.0));
        assert!(!past_the_rim.contains(Layers::RING));
        assert!(past_the_rim.contains(Layers::BANK | Layers::MIST | Layers::SHELL));

        let in_the_bank = orderable_layers(Vec3::new(0.0, -100.0, 0.0));
        assert!(!in_the_bank.contains(Layers::BANK) && !in_the_bank.contains(Layers::VEIL));
        assert!(in_the_bank.contains(Layers::RING | Layers::MIST | Layers::SHELL));

        let in_the_shell = orderable_layers(Vec3::new(0.0, 600.0, 0.0));
        assert!(!in_the_shell.contains(Layers::SHELL));
        assert!(in_the_shell.contains(Layers::BANK | Layers::RING | Layers::MIST));
    }

    #[test]
    fn the_weather_follows_the_guard_as_the_camera_zooms_out() {
        let scratch = Scratch::new("weather-guard");
        let mut app = rock_city_app(&scratch, Some("high"));
        let camera = active_perspective_camera(&mut app);
        app.world_mut()
            .get_mut::<OrbitCamera>(camera)
            .unwrap()
            .0
            .distance = 2_400.0;
        app.update();
        app.update();
        let eye = app
            .world()
            .get::<GlobalTransform>(camera)
            .unwrap()
            .translation();
        let weather = the_weather(&mut app);
        assert_eq!(weather.layers(), orderable_layers(eye - weather.origin()));
        assert_ne!(
            weather.layers(),
            Layers::ALL,
            "2,400 m leaves the clear region"
        );
    }

    #[test]
    fn the_uniform_matches_both_shaders() {
        for shader in [MARCH_SHADER, UPSAMPLE_SHADER] {
            let source = std::fs::read_to_string(asset(shader)).unwrap();
            assert_eq!(
                shader_check::struct_fields(&source, "Weather"),
                WeatherUniform::FIELDS,
                "{shader}"
            );
        }
    }

    #[test]
    fn both_shaders_validate_on_the_desktop_def_set() {
        for shader in [MARCH_SHADER, UPSAMPLE_SHADER] {
            let source = std::fs::read_to_string(asset(shader)).unwrap();
            for multisampled in [false, true] {
                if let Err(error) = shader_check::validate(shader, &source, multisampled) {
                    panic!("{shader} (multisampled {multisampled}): {error}");
                }
            }
        }
    }

    #[test]
    fn a_broken_shader_fails_the_check() {
        let source = std::fs::read_to_string(asset(MARCH_SHADER)).unwrap();
        let broken = source.replace("fn cloud_bank(", "fn cloud_banks(");
        assert_ne!(broken, source, "the function to rename is gone");
        assert!(shader_check::validate(MARCH_SHADER, &broken, false).is_err());
    }

    #[test]
    fn the_billows_come_through_git_lfs_byte_for_byte() {
        let attributes = std::fs::read_to_string(asset("art/home/.gitattributes")).unwrap();
        assert!(
            attributes
                .lines()
                .any(|line| line.trim() == "*.rgba8 filter=lfs diff=lfs merge=lfs -text"),
            "{attributes}"
        );
        assert!(BILLOWS.ends_with(".rgba8"), "the LFS rule covers {BILLOWS}");

        let bytes = std::fs::read(asset(BILLOWS)).unwrap();
        assert_eq!(
            bytes.len() as u64,
            BILLOWS_BYTES,
            "an LFS pointer is not the noise"
        );
        assert_eq!(format!("{:x}", Sha256::digest(&bytes)), BILLOWS_SHA256);

        let sources = std::fs::read_to_string(asset("art/home/SOURCES.md")).unwrap();
        assert!(
            sources.contains(BILLOWS_SHA256),
            "SOURCES.md names the sha256"
        );
    }

    #[test]
    fn the_billows_load_as_a_repeating_volume() {
        let bytes = vec![0_u8; BILLOWS_BYTES as usize];
        let image = billows_image(bytes).unwrap();
        assert_eq!(image.texture_descriptor.size.width, 128);
        assert_eq!(image.texture_descriptor.size.depth_or_array_layers, 128);
        assert_eq!(
            image.texture_descriptor.dimension,
            bevy::render::render_resource::TextureDimension::D3
        );
        let bevy::image::ImageSampler::Descriptor(sampler) = &image.sampler else {
            panic!("the billows need their own repeating sampler");
        };
        assert_eq!(
            sampler.address_mode_w,
            bevy::image::ImageAddressMode::Repeat
        );

        assert!(
            billows_image(vec![0_u8; 16]).is_err(),
            "a pointer file is refused"
        );
    }

    /// The two weather shaders compiled offline the way Bevy's shader cache compiles a `.wesl`
    /// asset: conditional translation with the pipeline's shader defs as feature flags, then
    /// naga's validator. The shaders import nothing, so one virtual module is the whole source.
    /// It proves that they build, not that they look right or that the GPU accepts them.
    mod shader_check {
        use std::borrow::Cow;

        use wesl::{
            CompileOptions,
            resolver::VirtualResolver,
            syntax::{ModulePath, PathOrigin},
        };

        /// The defs Bevy's pipeline cache adds for a desktop device (see `water.rs`): the
        /// storage-buffer flags. The weather reads no storage buffer, so they only have to pass.
        const DESKTOP_DEVICE: &[&str] = &[
            "AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_3",
            "AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_6",
        ];

        /// The module path Bevy gives a `.wesl` asset: its asset path without the extension.
        fn asset_module(path: &str) -> ModulePath {
            let (stem, _) = path.rsplit_once('.').expect("an extension");
            ModulePath {
                origin: PathOrigin::Absolute,
                components: stem.split('/').map(str::to_owned).collect(),
            }
        }

        /// Compiles `source` (the asset at `path`) with or without a multisampled depth
        /// prepass, validates it and returns the WGSL.
        pub(super) fn validate(
            path: &str,
            source: &str,
            multisampled: bool,
        ) -> Result<String, String> {
            let mut options = CompileOptions {
                imports: true,
                condcomp: true,
                visibility: false,
                ..Default::default()
            };
            for flag in DESKTOP_DEVICE {
                options.features.flags.insert((*flag).into(), true.into());
            }
            options
                .features
                .flags
                .insert("MULTISAMPLED".into(), multisampled.into());
            let root = asset_module(path);
            let mut resolver = VirtualResolver::new();
            resolver.add_module(root.clone(), Cow::Borrowed(source));

            let wgsl = wesl::compile(&root, &options, &resolver)
                .map_err(|error| format!("WESL: {}", error.diagnostic().render_plain()))?
                .to_string();
            let module = naga::front::wgsl::parse_str(&wgsl)
                .map_err(|error| format!("WGSL: {}", error.emit_to_string(&wgsl)))?;
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .map_err(|error| format!("naga: {}", error.emit_to_string(&wgsl)))?;
            Ok(wgsl)
        }

        /// The field names of `struct name { ... }` in a shader, in order.
        pub(super) fn struct_fields(source: &str, name: &str) -> Vec<String> {
            let header = format!("struct {name} {{");
            let body = source
                .split_once(&header)
                .and_then(|(_, rest)| rest.split_once('}'))
                .map_or("", |(body, _)| body);
            body.lines()
                .filter_map(|line| line.trim().split_once(':'))
                .map(|(field, _)| field.trim().to_owned())
                .filter(|field| !field.starts_with("//"))
                .collect()
        }
    }
}
