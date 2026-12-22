//! Clouds Ultra: one great sea of clouds round Rock City, with the towers of a ring far out and an
//! upper cloud that closes in the storm (`assets/shaders/home_cloud_sea.wesl`). It takes the place
//! of every layer of `home_weather.wesl` and rides in the same pass (`weather.rs`): this file has
//! what is the sea's own.
//!
//! - **What the sea needs each frame** is one uniform, [`SeaUniform`], and seven maps
//!   ([`SeaMaps`], baked by `tools/bake_cloud_sea.py`), which only a camera with the sea holds.
//! - **One sun.** The light comes from Home's own sun, wherever it stands, with the colours of the
//!   hour ([`SeaLight`]). The storm ([`Storm`]) takes it away and closes the clouds ([`Weather`]).
//! - **Wind.** The drift and the ring's turn are added up over time ([`SeaMotion`]), so a wind that
//!   freshens never moves what has drifted already. Pause, Settings and Reduce Motion hold them.
//! - **The outline map** belongs to one city release. With another city the sea is drawn without
//!   the wisps at the cliff, the mist at the waterfall and the island's shadow, and a warning says
//!   so once.
//! - **By hand**, with `--agent-playtest`: [`STORM_KEY`] steps the storm, [`RESOLUTION_KEY`]
//!   switches between full and half resolution.

use std::f64::consts::TAU;

use bevy::{
    anti_alias::taa::TemporalAntiAliasing,
    asset::RenderAssetUsages,
    diagnostic::FrameCount,
    ecs::{query::QueryItem, system::SystemParam},
    image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor},
    math::DVec2,
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        extract_component::{ExtractComponent, ExtractComponentPlugin},
        render_asset::RenderAssets,
        render_resource::{
            BindGroup, BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries,
            PipelineCache, SamplerBindingType, ShaderStages, ShaderType, TextureSampleType,
            UniformBuffer,
            binding_types::{sampler, texture_2d, texture_3d, uniform_buffer},
        },
        renderer::{RenderDevice, RenderQueue},
        sync_component::SyncComponent,
        texture::GpuImage,
    },
};
use gt_settings::{ReduceMotion, settings_closed};

use super::{
    BILLOWS, CloudQuality, HomeWeather, MarchBudget, WeatherClock, follow_the_daylight, smoothstep,
};
use crate::{
    AppState, GameFlags,
    home::{
        art::{city::INSTALLED, storm::Storm},
        preview_light::PreviewSun,
        table_light_consumers,
    },
    pause::pause_closed,
};

pub(super) const SEA_SHADER: &str = "shaders/home_cloud_sea.wesl";

/// With `--agent-playtest`, steps the storm from fair to full by quarters and back to fair.
const STORM_KEY: KeyCode = KeyCode::Numpad3;
const STORM_STEP: f32 = 0.25;
/// With `--agent-playtest`, switches between full and half resolution.
const RESOLUTION_KEY: KeyCode = KeyCode::Numpad4;

/// The SHA-256 of `heights.bin` in the city release that `outline.ktx2` was baked from. The bake
/// prints it.
const OUTLINE_CITY_PIN: &str = "9c9e82f7c53e113a714d51e49fbf792aacc246042755d293ee56c1644c67f6a6";

/// How finely the sea is marched. Full stands until the owner has judged both in the game; the
/// other goes before the merge.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum SeaResolution {
    #[default]
    Full,
    Half,
}

impl SeaResolution {
    /// The march's budget: the sea keeps its steps in its shader.
    pub(super) fn budget(self) -> MarchBudget {
        MarchBudget {
            downscale: match self {
                Self::Full => 1,
                Self::Half => 2,
            },
            ..default()
        }
    }

    fn other(self) -> Self {
        match self {
            Self::Full => Self::Half,
            Self::Half => Self::Full,
        }
    }
}

pub(super) fn add(app: &mut App) {
    app.init_resource::<Storm>()
        .init_resource::<SeaResolution>()
        .init_resource::<SeaMotion>()
        .add_systems(
            Update,
            (
                blow.before(change_by_hand),
                change_by_hand.run_if(is_agent_playtest),
            )
                .run_if(in_state(AppState::Home))
                .run_if(pause_closed)
                .run_if(settings_closed()),
        )
        .add_systems(
            PostUpdate,
            carry_the_sea
                .in_set(table_light_consumers())
                .after(follow_the_daylight)
                .run_if(in_state(AppState::Home)),
        );
}

pub(super) fn add_render(app: &mut App) {
    app.add_plugins(ExtractComponentPlugin::<CloudSea>::default());
    if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
        render_app.add_systems(
            Render,
            bind_the_sea.in_set(RenderSystems::PrepareBindGroups),
        );
    }
}

fn is_agent_playtest(flags: Option<Res<GameFlags>>) -> bool {
    flags.is_some_and(|flags| flags.0.agent_playtest)
}

fn change_by_hand(
    keys: Res<ButtonInput<KeyCode>>,
    mut storm: ResMut<Storm>,
    mut resolution: ResMut<SeaResolution>,
) {
    if keys.just_pressed(STORM_KEY) {
        *storm = stepped(*storm);
        info!("Home weather: storm {:.2}", storm.share());
    }
    if keys.just_pressed(RESOLUTION_KEY) {
        *resolution = resolution.other();
        info!("Home weather: cloud sea resolution {:?}", *resolution);
    }
}

fn stepped(storm: Storm) -> Storm {
    if storm.share() < 1.0 {
        Storm::at(storm.share() + STORM_STEP)
    } else {
        Storm::default()
    }
}

// ---- Wind ------------------------------------------------------------------------------------

/// The fair wind over the sea in metres a second, east and south.
const WIND_MPS: DVec2 = DVec2::new(3.5, -1.3);
/// The ring's fair turn in radians a second: 1.6 m/s at the nearest great towers.
const TURN_RADPS: f64 = 1.6 / 4_000.0;

/// How far the wind has carried the sea, and the ring has turned, since the game started.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
struct SeaMotion {
    drift_m: DVec2,
    turn: f64,
}

impl SeaMotion {
    /// Moves everything on by `elapsed_s` seconds of `wind` times the fair wind.
    fn advance(&mut self, elapsed_s: f64, wind: f64) {
        self.drift_m += WIND_MPS * wind * elapsed_s;
        self.turn = (self.turn + TURN_RADPS * wind * elapsed_s) % TAU;
    }
}

fn blow(
    time: Res<Time<Virtual>>,
    reduced: Option<Res<ReduceMotion>>,
    storm: Res<Storm>,
    mut motion: ResMut<SeaMotion>,
) {
    if reduced.is_some_and(|reduced| reduced.on()) {
        return;
    }
    let wind = Weather::at(*storm).wind;
    motion.advance(time.delta_secs_f64(), f64::from(wind));
}

// ---- From fair weather to the storm ----------------------------------------------------------

/// What the storm makes of the clouds: every number that shapes them.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Weather {
    storm: f32,
    /// Times the fair wind.
    wind: f32,
    /// Metres added to the sea's tops, so that narrow gaps close, and how much taller they stand.
    cover_m: f32,
    tall: f32,
    /// How closed the upper cloud is.
    closed: f32,
    /// Extinction per metre in a core of the sea and of the upper cloud, and in the thickest rain.
    sea_extinction: f32,
    deck_extinction: f32,
    rain_extinction: f32,
    /// Metres in which the air takes 63 percent of a colour.
    haze_m: f32,
}

impl Weather {
    fn at(storm: Storm) -> Self {
        let s = storm.share();
        let closed = smoothstep(0.1, 1.0, s);
        Self {
            storm: s,
            wind: 1.0 + 1.4 * s,
            cover_m: 30.0 + 95.0 * smoothstep(0.0, 1.0, s),
            tall: 1.0 + 0.45 * s,
            closed,
            sea_extinction: 0.12 + 0.05 * s,
            deck_extinction: 0.030 + 0.040 * closed,
            rain_extinction: 0.006 * smoothstep(0.45, 1.0, s),
            haze_m: 7_600.0 + 11_000.0 * closed,
        }
    }

    /// The weights of the ring maps' four storm values, 0 to 1 by thirds: neighbours blended.
    fn ring_keys(&self) -> Vec4 {
        let at = self.storm * 3.0;
        Vec4::from_array(std::array::from_fn(|key| {
            (1.0 - (at - key as f32).abs()).max(0.0)
        }))
    }
}

// ---- Light -----------------------------------------------------------------------------------

/// One colour at noon, at dusk and at night, in linear light before tonemapping.
struct ByHour([Vec3; 3]);

impl ByHour {
    /// The colour at `daylight`, from night (0) over dusk (0.5) to noon (1).
    fn at(&self, daylight: f32) -> Vec3 {
        let day = smoothstep(0.5, 1.0, daylight);
        // Held back near night, where a little of the bright dusk shows at once.
        let night = 1.0 - smoothstep(0.0, 0.5, daylight).powf(1.7);
        let [at_noon, at_dusk, at_night] = self.0;
        at_noon * day + at_dusk * (1.0 - day - night) + at_night * night
    }
}

const fn by_hour(noon: [f32; 3], dusk: [f32; 3], night: [f32; 3]) -> ByHour {
    ByHour([
        Vec3::from_array(noon),
        Vec3::from_array(dusk),
        Vec3::from_array(night),
    ])
}

/// A sunlit top, the sky on a high top, what is left in the valleys, and the dark behind the gaps.
const SUN: ByHour = by_hour([5.3, 5.0, 4.8], [2.7, 1.12, 0.42], [0.36, 0.52, 0.92]);
const SKY: ByHour = by_hour(
    [0.35, 0.42, 0.55],
    [0.150, 0.125, 0.165],
    [0.020, 0.032, 0.070],
);
const LOW: ByHour = by_hour(
    [0.105, 0.130, 0.195],
    [0.026, 0.026, 0.044],
    [0.0036, 0.0062, 0.016],
);
const DEEP: ByHour = by_hour(
    [0.012, 0.026, 0.060],
    [0.008, 0.012, 0.022],
    [0.0016, 0.0028, 0.0070],
);
const STORM_DEEP: ByHour = by_hour(
    [0.0050, 0.0110, 0.0270],
    [0.0030, 0.0056, 0.0130],
    [0.0012, 0.0024, 0.0062],
);

/// The clouds' own shades in the storm at noon: slate on a high top, blue-black in the valleys, and
/// under the closed upper cloud.
const SLATE_SKY: Vec3 = Vec3::new(0.042, 0.056, 0.085);
const SLATE_LOW: Vec3 = Vec3::new(0.004, 0.007, 0.015);
const SLATE_UNDER: Vec3 = Vec3::new(0.044, 0.064, 0.105);
/// Of the sky's light, what is left under the thin upper cloud of fair weather.
const FAIR_UNDER_SHARE: f32 = 0.75;

/// The approved sky at the horizon, in the middle and overhead, away from the sun and on its side.
const HORIZON_AWAY: ByHour = by_hour(
    [0.6352, 1.0543, 1.4219],
    [0.6940, 0.3439, 0.3166],
    [0.0311, 0.0519, 0.1115],
);
const HORIZON_SUNWARD: ByHour = by_hour(
    [1.2314, 1.6046, 1.7680],
    [2.0481, 0.7890, 0.2331],
    [0.0545, 0.0856, 0.1611],
);
const MIDDLE_AWAY: ByHour = by_hour(
    [0.1383, 0.3921, 0.7382],
    [0.2042, 0.1861, 0.3930],
    [0.0093, 0.0168, 0.0489],
);
const MIDDLE_SUNWARD: ByHour = by_hour(
    [0.2196, 0.5335, 0.8915],
    [0.6618, 0.2600, 0.2476],
    [0.0146, 0.0273, 0.0719],
);
const ZENITH_AWAY: ByHour = by_hour(
    [0.0346, 0.1438, 0.3603],
    [0.0266, 0.0443, 0.1305],
    [0.0026, 0.0045, 0.0143],
);
const ZENITH_SUNWARD: ByHour = by_hour(
    [0.0417, 0.1656, 0.4027],
    [0.0553, 0.0733, 0.1942],
    [0.0032, 0.0057, 0.0175],
);
/// The storm's overcast at the horizon, on both sides, and overhead.
const STORM_AWAY: ByHour = by_hour(
    [0.3664, 0.4510, 0.5367],
    [0.1108, 0.1214, 0.1604],
    [0.0081, 0.0137, 0.0291],
);
const STORM_SUNWARD: ByHour = by_hour(
    [0.4374, 0.5179, 0.5955],
    [0.3123, 0.1728, 0.1306],
    [0.0098, 0.0168, 0.0350],
);
const STORM_ABOVE: ByHour = by_hour(
    [0.0537, 0.0758, 0.1047],
    [0.0194, 0.0251, 0.0418],
    [0.0020, 0.0032, 0.0071],
);

/// The light of an hour in a storm of some strength.
#[derive(Clone, Copy, Debug, PartialEq)]
struct SeaLight {
    sun: Vec3,
    sky: Vec3,
    low: Vec3,
    under: Vec3,
    deep: Vec3,
    haze: HazeUniform,
    /// How much of the storm's haze stands in the clear sky's place.
    storm_haze: f32,
}

impl SeaLight {
    fn at(daylight: f32, storm: Storm) -> Self {
        let s = storm.share();
        let slate = smoothstep(0.0, 0.9, s);
        let fair_sky = SKY.at(daylight);
        // At night the slate is as dark as the hour.
        let hour = fair_sky.element_sum() / SKY.at(1.0).element_sum();
        let sky = fair_sky.lerp(SLATE_SKY * hour, slate);
        Self {
            sun: storm_sun(SUN.at(daylight), s),
            sky,
            low: LOW.at(daylight).lerp(SLATE_LOW * hour, slate),
            under: (sky * FAIR_UNDER_SHARE).lerp(SLATE_UNDER * hour, smoothstep(0.1, 0.9, s)),
            deep: DEEP.at(daylight).lerp(STORM_DEEP.at(daylight), slate),
            haze: HazeUniform::at(daylight),
            storm_haze: smoothstep(0.05, 0.85, s),
        }
    }
}

/// What the storm `s` leaves of the sun's light on the clouds: 9.5 percent at last, and greyer.
fn storm_sun(fair: Vec3, s: f32) -> Vec3 {
    let grey = fair.element_sum() / 3.0 * Vec3::new(0.98, 1.0, 1.06);
    let greyed = fair.lerp(grey, 0.6 * smoothstep(0.0, 0.9, s));
    greyed * (1.0 - 0.905 * smoothstep(0.0, 0.95, s))
}

// ---- The uniform -----------------------------------------------------------------------------

/// Keep in step with `struct Haze` in `home_cloud_sea.wesl`.
#[derive(ShaderType, Clone, Copy, Debug, PartialEq)]
struct HazeUniform {
    horizon_away: Vec4,
    horizon_sunward: Vec4,
    middle_away: Vec4,
    middle_sunward: Vec4,
    zenith_away: Vec4,
    zenith_sunward: Vec4,
    storm_away: Vec4,
    storm_sunward: Vec4,
    storm_above: Vec4,
}

impl HazeUniform {
    fn at(daylight: f32) -> Self {
        let colour = |by_hour: &ByHour| by_hour.at(daylight).extend(0.0);
        Self {
            horizon_away: colour(&HORIZON_AWAY),
            horizon_sunward: colour(&HORIZON_SUNWARD),
            middle_away: colour(&MIDDLE_AWAY),
            middle_sunward: colour(&MIDDLE_SUNWARD),
            zenith_away: colour(&ZENITH_AWAY),
            zenith_sunward: colour(&ZENITH_SUNWARD),
            storm_away: colour(&STORM_AWAY),
            storm_sunward: colour(&STORM_SUNWARD),
            storm_above: colour(&STORM_ABOVE),
        }
    }
}

/// Keep in step with `struct Sea` in `home_cloud_sea.wesl`, which says what each field holds.
#[derive(ShaderType, Clone, Copy, Debug, PartialEq)]
struct SeaUniform {
    sun: Vec4,
    sun_rgb: Vec4,
    sky_rgb: Vec4,
    low_rgb: Vec4,
    under_rgb: Vec4,
    deep_rgb: Vec4,
    haze: HazeUniform,
    drift_turn: Vec4,
    storm_keys: Vec4,
    time_growth: Vec4,
    density: Vec4,
    air: Vec4,
}

/// What one frame of the sea is made from.
#[derive(Clone, Copy, Debug)]
struct SeaFrame {
    to_sun: Vec3,
    daylight: f32,
    storm: Storm,
    motion: SeaMotion,
    clock_s: f32,
    /// What this frame adds to the march's jitter.
    jitter: f32,
    knows_the_island: bool,
}

impl SeaFrame {
    fn uniform(&self) -> SeaUniform {
        let light = SeaLight::at(self.daylight, self.storm);
        let weather = Weather::at(self.storm);
        let drift = self.motion.drift_m.as_vec2();
        let (turn_sin, turn_cos) = self.motion.turn.sin_cos();
        SeaUniform {
            sun: self.to_sun.extend(light.storm_haze),
            sun_rgb: light.sun.extend(0.0),
            sky_rgb: light.sky.extend(0.0),
            low_rgb: light.low.extend(0.0),
            under_rgb: light.under.extend(0.0),
            deep_rgb: light.deep.extend(0.0),
            haze: light.haze,
            drift_turn: Vec4::new(drift.x, drift.y, turn_cos as f32, turn_sin as f32),
            storm_keys: weather.ring_keys(),
            time_growth: Vec4::new(self.clock_s, weather.cover_m, weather.tall, weather.storm),
            density: Vec4::new(
                weather.sea_extinction,
                weather.deck_extinction,
                weather.rain_extinction,
                weather.closed,
            ),
            air: Vec4::new(
                weather.haze_m,
                self.jitter,
                f32::from(u8::from(self.knows_the_island)),
                0.0,
            ),
        }
    }
}

/// What frame number `frame` adds to the jitter. TAA gathers the frames, so each takes other
/// places along the ray, spread by the golden ratio. Without TAA the pattern stands still.
fn frame_jitter(frame: u32, gathers_frames: bool) -> f32 {
    const GOLDEN: f64 = 0.618_033_988_75;
    if gathers_frames {
        (f64::from(frame) * GOLDEN).fract() as f32
    } else {
        0.0
    }
}

// ---- The maps --------------------------------------------------------------------------------

/// The maps of the march, in the order of their bindings.
#[derive(Clone, Debug)]
struct SeaMaps {
    heads: Handle<Image>,
    billows: Handle<Image>,
    cloud_map: Handle<Image>,
    tops: Handle<Image>,
    deck: Handle<Image>,
    extra: Handle<Image>,
    outline: Handle<Image>,
}

impl SeaMaps {
    fn load(server: &AssetServer) -> Self {
        let map = |name, edge| load_map(server, name, edge);
        Self {
            heads: map("heads", ImageAddressMode::Repeat),
            billows: server.load(BILLOWS),
            cloud_map: map("cloud_map", ImageAddressMode::Repeat),
            tops: map("tops", ImageAddressMode::ClampToEdge),
            deck: map("deck", ImageAddressMode::ClampToEdge),
            extra: map("extra", ImageAddressMode::ClampToEdge),
            outline: map("outline", ImageAddressMode::ClampToEdge),
        }
    }
}

/// A map of linear values with its mips blended, which stays on the GPU alone.
fn load_map(server: &AssetServer, name: &str, edge: ImageAddressMode) -> Handle<Image> {
    server
        .load_builder()
        .with_settings(move |settings: &mut ImageLoaderSettings| {
            settings.is_srgb = false;
            settings.asset_usage = RenderAssetUsages::RENDER_WORLD;
            settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                address_mode_u: edge,
                address_mode_v: edge,
                address_mode_w: edge,
                ..ImageSamplerDescriptor::linear()
            });
        })
        .load(format!("art/home/cloud_sea/{name}.ktx2"))
}

/// Whether the outline map was baked from the city with this `heights.bin`.
fn outline_belongs_to(heights_pin: &str) -> bool {
    heights_pin == OUTLINE_CITY_PIN
}

// ---- The main world --------------------------------------------------------------------------

/// The cloud sea on the Home camera: what one frame of it needs from the main world.
#[derive(Component, Clone, Debug)]
pub(super) struct CloudSea {
    uniform: SeaUniform,
    /// None in a headless app without images.
    maps: Option<SeaMaps>,
}

/// What the sea reads of the world each frame.
#[derive(SystemParam)]
struct SeaWorld<'w, 's> {
    storm: Res<'w, Storm>,
    motion: Res<'w, SeaMotion>,
    clock: Res<'w, WeatherClock>,
    frame: Option<Res<'w, FrameCount>>,
    suns: Query<'w, 's, &'static Transform, With<PreviewSun>>,
}

impl SeaWorld<'_, '_> {
    fn frame(&self, daylight: f32, gathers_frames: bool) -> SeaFrame {
        let frame = self.frame.as_ref().map_or(0, |frame| frame.0);
        SeaFrame {
            // Home spawns its sun with its camera. Without one the light falls from above.
            to_sun: self.suns.single().map_or(Vec3::Y, |sun| *sun.back()),
            daylight,
            storm: *self.storm,
            motion: *self.motion,
            clock_s: self.clock.seconds(),
            jitter: frame_jitter(frame, gathers_frames),
            knows_the_island: outline_belongs_to(INSTALLED.heights_pin),
        }
    }
}

type WeatherCameras<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        Option<&'static HomeWeather>,
        Option<&'static mut CloudSea>,
        Has<TemporalAntiAliasing>,
    ),
    Or<(With<HomeWeather>, With<CloudSea>)>,
>;

/// Puts the sea on the camera whose weather is Ultra, renews it every frame, and takes it off every
/// other camera, so that its maps leave the GPU with it.
fn carry_the_sea(
    mut commands: Commands,
    world: SeaWorld,
    server: Res<AssetServer>,
    images: Option<Res<Assets<Image>>>,
    mut cameras: WeatherCameras,
) {
    for (camera, weather, sea, gathers_frames) in &mut cameras {
        let Some(weather) = weather.filter(|weather| shows_the_sea(weather)) else {
            if sea.is_some() {
                commands.entity(camera).remove::<CloudSea>();
            }
            continue;
        };
        let uniform = world.frame(weather.daylight, gathers_frames).uniform();
        if let Some(mut sea) = sea {
            sea.uniform = uniform;
            continue;
        }
        if !outline_belongs_to(INSTALLED.heights_pin) {
            warn_once!(
                "Home weather: the cloud sea's outline map belongs to another city release; no \
                 wisps at the cliff, no mist at the waterfall and no island shadow on the clouds"
            );
        }
        let maps = images.as_ref().map(|_| SeaMaps::load(&server));
        commands.entity(camera).insert(CloudSea { uniform, maps });
    }
}

fn shows_the_sea(weather: &HomeWeather) -> bool {
    matches!(weather.clouds, Some((CloudQuality::Ultra, _)))
}

// ---- The render world ------------------------------------------------------------------------

/// The sea's bind group on a view, group 1 of the march and of the composite. A view has it once
/// every map is on the GPU.
#[derive(Component)]
pub(super) struct SeaBindGroup(pub(super) BindGroup);

impl SyncComponent<RenderApp> for CloudSea {
    // Removing the sea removes everything the render world prepared for it.
    type Target = (Self, SeaBindGroup);
}

impl ExtractComponent<RenderApp> for CloudSea {
    type QueryData = &'static Self;
    type QueryFilter = With<Camera>;
    type Out = Self;

    fn extract_component(sea: QueryItem<'_, '_, Self::QueryData>) -> Option<Self> {
        Some(sea.clone())
    }
}

pub(super) fn bind_group_layout() -> BindGroupLayoutDescriptor {
    let filterable = TextureSampleType::Float { filterable: true };
    let entries = BindGroupLayoutEntries::sequential(
        ShaderStages::FRAGMENT,
        (
            uniform_buffer::<SeaUniform>(false),
            texture_3d(filterable),
            texture_3d(filterable),
            sampler(SamplerBindingType::Filtering),
            texture_2d(filterable),
            texture_2d(filterable),
            texture_2d(filterable),
            texture_2d(filterable),
            texture_2d(filterable),
            sampler(SamplerBindingType::Filtering),
        ),
    );
    BindGroupLayoutDescriptor::new("home_cloud_sea", &entries)
}

fn bind_the_sea(
    mut commands: Commands,
    seas: Query<(Entity, &CloudSea)>,
    images: Res<RenderAssets<GpuImage>>,
    cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    mut uniform: Local<Option<UniformBuffer<SeaUniform>>>,
) {
    for (view, sea) in &seas {
        let buffer = uniform.get_or_insert_with(|| UniformBuffer::from(sea.uniform));
        buffer.set(sea.uniform);
        buffer.write_buffer(&device, &queue);
        let group = sea
            .maps
            .as_ref()
            .and_then(|maps| sea_bind_group(buffer, maps, &images, &cache, &device));
        if let Some(group) = group {
            commands.entity(view).insert(SeaBindGroup(group));
        }
    }
}

/// None while a map is still on its way to the GPU.
fn sea_bind_group(
    uniform: &UniformBuffer<SeaUniform>,
    maps: &SeaMaps,
    images: &RenderAssets<GpuImage>,
    cache: &PipelineCache,
    device: &RenderDevice,
) -> Option<BindGroup> {
    let heads = images.get(&maps.heads)?;
    let tops = images.get(&maps.tops)?;
    Some(device.create_bind_group(
        "home_cloud_sea",
        &cache.get_bind_group_layout(&bind_group_layout()),
        &BindGroupEntries::sequential((
            uniform.binding()?,
            &heads.texture_view,
            &images.get(&maps.billows)?.texture_view,
            // The first of the maps that repeat, and of those that end, lends its sampler.
            &heads.sampler,
            &images.get(&maps.cloud_map)?.texture_view,
            &tops.texture_view,
            &images.get(&maps.deck)?.texture_view,
            &images.get(&maps.extra)?.texture_view,
            &images.get(&maps.outline)?.texture_view,
            &tops.sampler,
        )),
    ))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use gt_settings::OpenSettings;
    use sha2::{Digest, Sha256};

    use super::*;
    use crate::{
        home::layout::{builtin_table, table_orbit},
        tests::{Scratch, launch_app_with, tap},
    };

    const NOON: f32 = 1.0;

    fn asset(path: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets")
            .join(path)
    }

    fn shader() -> String {
        std::fs::read_to_string(asset(SEA_SHADER)).expect("the shader file")
    }

    /// The fields of `struct name` in the shader, in order.
    fn shader_fields(name: &str) -> Vec<String> {
        let source = shader();
        let (_, rest) = source
            .split_once(&format!("struct {name} {{"))
            .expect("the struct");
        let (body, _) = rest.split_once('}').expect("its end");
        body.lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .filter_map(|line| line.trim().split_once(':'))
            .map(|(field, _)| field.to_owned())
            .collect()
    }

    /// The field names of a value, in order, as `Debug` writes them.
    fn rust_fields(value: &impl std::fmt::Debug) -> Vec<String> {
        format!("{value:#?}")
            .lines()
            .filter_map(|line| line.strip_prefix("    "))
            .filter(|line| !line.starts_with([' ', '}', ')', ']']))
            .filter_map(|line| line.split_once(':'))
            .map(|(field, _)| field.to_owned())
            .collect()
    }

    fn frame(daylight: f32, storm: Storm) -> SeaFrame {
        SeaFrame {
            to_sun: Vec3::Y,
            daylight,
            storm,
            motion: SeaMotion::default(),
            clock_s: 0.0,
            jitter: 0.0,
            knows_the_island: true,
        }
    }

    fn assert_rgb(found: Vec3, expected: [f32; 3], what: &str) {
        let expected = Vec3::from_array(expected);
        assert!(
            found.abs_diff_eq(expected, 2.0e-5 + 1.0e-4 * expected.max_element()),
            "{what}: {found} is not {expected}"
        );
    }

    #[test]
    fn the_uniform_has_the_shaders_fields_in_the_shaders_order() {
        let uniform = frame(NOON, Storm::default()).uniform();
        assert_eq!(rust_fields(&uniform), shader_fields("Sea"));
        assert_eq!(rust_fields(&uniform.haze), shader_fields("Haze"));
    }

    #[test]
    fn the_light_is_that_of_the_approved_pictures() {
        // Printed by the study's own code at noon, in half a storm at dusk and in a full one at night.
        for (daylight, storm, [sun, sky, low, under, deep]) in [
            (
                1.0,
                0.0,
                [
                    [5.3, 5.0, 4.8],
                    [0.35, 0.42, 0.55],
                    [0.105, 0.13, 0.195],
                    [0.2625, 0.315, 0.4125],
                    [0.012, 0.026, 0.06],
                ],
            ),
            (
                0.5,
                0.5,
                [
                    [1.14648, 0.62574, 0.40798],
                    [0.07071, 0.06301, 0.08532],
                    [0.01162, 0.0122, 0.02126],
                    [0.03385, 0.03429, 0.0495],
                    [0.00509, 0.00827, 0.01675],
                ],
            ),
            (
                0.0,
                1.0,
                [
                    [0.0472, 0.05396, 0.07121],
                    [0.00388, 0.00518, 0.00786],
                    [0.00037, 0.00065, 0.00139],
                    [0.00407, 0.00592, 0.0097],
                    [0.0012, 0.0024, 0.0062],
                ],
            ),
        ] {
            let light = SeaLight::at(daylight, Storm::at(storm));
            assert_rgb(light.sun, sun, "sun");
            assert_rgb(light.sky, sky, "sky");
            assert_rgb(light.low, low, "low");
            assert_rgb(light.under, under, "under");
            assert_rgb(light.deep, deep, "deep");
        }
    }

    #[test]
    fn the_weather_is_that_of_the_approved_pictures() {
        let fair = frame(NOON, Storm::default()).uniform();
        assert_eq!(fair.storm_keys, Vec4::X);
        assert_eq!(fair.time_growth, Vec4::new(0.0, 30.0, 1.0, 0.0));
        assert_eq!(fair.density, Vec4::new(0.12, 0.03, 0.0, 0.0));
        assert_eq!(fair.air, Vec4::new(7_600.0, 0.0, 1.0, 0.0));

        let full = frame(1.0, Storm::at(1.0)).uniform();
        assert_eq!(full.storm_keys, Vec4::W);
        assert!(
            full.time_growth
                .abs_diff_eq(Vec4::new(0.0, 125.0, 1.45, 1.0), 1.0e-4)
        );
        assert!(
            full.density
                .abs_diff_eq(Vec4::new(0.17, 0.07, 0.006, 1.0), 1.0e-6)
        );
        assert_eq!(full.air.x, 18_600.0);
    }

    #[test]
    fn nothing_jumps_from_fair_to_full_and_from_night_to_day() {
        const STEPS: u16 = 200;
        let at = |step: u16| f32::from(step) / f32::from(STEPS);
        for fixed in [0.0, 0.3, 0.5, 1.0] {
            for step in 1..=STEPS {
                let by_storm = [at(step - 1), at(step)].map(|s| SeaLight::at(fixed, Storm::at(s)));
                let by_hour = [at(step - 1), at(step)].map(|d| SeaLight::at(d, Storm::at(fixed)));
                for [before, after] in [by_storm, by_hour] {
                    let moved = (after.sun - before.sun).abs().max_element();
                    assert!(moved < 0.12, "the sun's light jumps by {moved}");
                    let moved = (after.sky - before.sky).abs().max_element();
                    assert!(moved < 0.012, "the sky's light jumps by {moved}");
                }
                let [before, after] =
                    [at(step - 1), at(step)].map(|s| Weather::at(Storm::at(s)).ring_keys());
                assert!((after.element_sum() - 1.0).abs() < 1.0e-5, "{after}");
                assert!((after - before).abs().max_element() < 0.02, "{after}");
            }
        }
    }

    #[test]
    fn far_haze_is_never_black() {
        for storm in [0.0, 0.5, 1.0] {
            for daylight in [0.0, 0.1, 0.25, 0.5, 0.75, 1.0] {
                let haze = SeaLight::at(daylight, Storm::at(storm)).haze;
                for colour in [
                    haze.horizon_away,
                    haze.horizon_sunward,
                    haze.storm_away,
                    haze.storm_sunward,
                    haze.storm_above,
                ] {
                    let least = colour.truncate().min_element();
                    assert!(least > 0.0015, "{colour} at daylight {daylight}");
                }
            }
        }
        // The march hands the haze over as a share, and the ray gives it its colour.
        assert!(shader().contains("seen.light + haze_colour(ray.direction) * seen.haze"));
    }

    #[test]
    fn a_fresher_wind_moves_only_what_is_still_to_come() {
        let mut motion = SeaMotion::default();
        motion.advance(3_600.0, 1.0);
        let after_an_hour = motion;
        assert!(motion.drift_m.abs_diff_eq(WIND_MPS * 3_600.0, 1.0e-6));

        motion.advance(0.0, 2.4);
        assert_eq!(motion, after_an_hour, "a storm alone moves nothing");
        motion.advance(1.0, 2.4);
        assert!(
            (motion.drift_m - after_an_hour.drift_m).abs_diff_eq(WIND_MPS * 2.4, 1.0e-6),
            "one second is one second's way"
        );
    }

    #[test]
    fn the_ring_turns_on_without_losing_its_place() {
        let mut motion = SeaMotion::default();
        for _ in 0..10_000 {
            motion.advance(60.0, 1.0);
            assert!((0.0..TAU).contains(&motion.turn));
        }
        let expected = (TURN_RADPS * 600_000.0) % TAU;
        assert!((motion.turn - expected).abs() < 1.0e-6);
    }

    #[test]
    fn the_air_stands_still_with_reduce_motion() {
        let mut app = App::new();
        app.init_resource::<Time<Virtual>>()
            .init_resource::<Storm>()
            .init_resource::<SeaMotion>();
        app.world_mut()
            .resource_mut::<Time<Virtual>>()
            .advance_by(std::time::Duration::from_secs(5));
        app.world_mut().run_system_cached(blow).expect("a system");
        let moved = *app.world().resource::<SeaMotion>();
        assert_ne!(moved, SeaMotion::default());

        app.insert_resource(ReduceMotion {
            setting: true,
            forced: false,
        });
        app.world_mut().run_system_cached(blow).expect("a system");
        assert_eq!(*app.world().resource::<SeaMotion>(), moved);
    }

    #[test]
    fn the_jitter_moves_only_while_taa_gathers_the_frames() {
        assert_eq!([1, 2, 99].map(|frame| frame_jitter(frame, false)), [0.0; 3]);
        let mut moved: Vec<f32> = (0..8).map(|frame| frame_jitter(frame, true)).collect();
        moved.sort_by(f32::total_cmp);
        assert!(moved.iter().all(|share| (0.0..1.0).contains(share)));
        for pair in moved.windows(2) {
            assert!(pair[1] - pair[0] > 0.04, "two frames look at one place");
        }
    }

    #[test]
    fn the_storm_key_goes_up_by_quarters_and_back_to_fair() {
        let mut storm = Storm::default();
        let steps: [f32; 6] = std::array::from_fn(|_| {
            storm = stepped(storm);
            storm.share()
        });
        assert_eq!(steps, [0.25, 0.5, 0.75, 1.0, 0.0, 0.25]);
    }

    /// The whole game on the Rock City preview, which is a Home, started with `flags`.
    fn launched(scratch: &Scratch, flags: &[&str]) -> App {
        let mut app = launch_app_with(scratch, flags, |_| {});
        app.update();
        app.update();
        app
    }

    fn set_by_hand(app: &App) -> (Storm, SeaResolution) {
        let world = app.world();
        (*world.resource(), *world.resource())
    }

    fn drifted(app: &App) -> SeaMotion {
        *app.world().resource()
    }

    #[test]
    fn the_hand_keys_work_only_with_agent_playtest() {
        let scratch = Scratch::new("cloud-sea-keys");
        let untouched = (Storm::default(), SeaResolution::Full);
        let stepped_once = (Storm::at(STORM_STEP), SeaResolution::Half);
        for (flags, expected) in [
            (&["--rock-city"][..], untouched),
            (&["--rock-city", "--agent-playtest"], stepped_once),
        ] {
            let mut app = launched(&scratch, flags);
            tap(&mut app, STORM_KEY);
            tap(&mut app, RESOLUTION_KEY);
            assert_eq!(set_by_hand(&app), expected, "{flags:?}");
        }
    }

    fn assert_the_clouds_drift(app: &mut App, when: &str) {
        let before = drifted(app);
        app.update();
        app.update();
        assert_ne!(drifted(app), before, "{when}: the clouds stood");
    }

    /// Neither the wind nor the hand keys reach the clouds.
    fn assert_the_clouds_hold(app: &mut App, when: &str) {
        app.update();
        let held = (drifted(app), set_by_hand(app));
        tap(app, STORM_KEY);
        tap(app, RESOLUTION_KEY);
        assert_eq!((drifted(app), set_by_hand(app)), held, "{when}");
    }

    #[test]
    fn pause_and_open_settings_hold_the_clouds() {
        let scratch = Scratch::new("cloud-sea-hold");
        let mut app = launched(&scratch, &["--rock-city", "--agent-playtest"]);
        assert_the_clouds_drift(&mut app, "in play");

        tap(&mut app, KeyCode::Escape);
        assert_the_clouds_hold(&mut app, "Pause");
        tap(&mut app, KeyCode::Escape);
        assert_the_clouds_drift(&mut app, "after Pause");

        app.world_mut().write_message(OpenSettings);
        app.update();
        assert_the_clouds_hold(&mut app, "Settings");
        tap(&mut app, KeyCode::Escape);
        assert_the_clouds_drift(&mut app, "after Settings");
    }

    #[test]
    fn full_and_half_resolution_change_places() {
        assert_eq!(SeaResolution::default(), SeaResolution::Full);
        assert_eq!(SeaResolution::Full.budget().downscale, 1);
        assert_eq!(SeaResolution::Full.other().budget().downscale, 2);
        assert_eq!(SeaResolution::Full.other().other(), SeaResolution::Full);
    }

    /// The shader keeps the sea below the lowest line of sight, so its camera must be Home's.
    #[test]
    fn the_shader_knows_how_low_homes_camera_looks_and_where() {
        let table = builtin_table();
        let [low, high] = table.camera.bounds_m;
        let [east, south] = [0, 1].map(|axis| low[axis].abs().max(high[axis].abs()));
        let source = shader();
        let place = format!("SIGHT_BOX_M: vec2<f32> = vec2<f32>({east}.0, {south}.0);");
        assert!(source.contains(&place), "{place}");

        let lowest: f32 = source
            .split_once("const LOWEST_SIGHT: f32 = ")
            .and_then(|(_, rest)| rest.split_once(';'))
            .and_then(|(value, _)| value.parse().ok())
            .expect("the slope");
        let slope = table_orbit(&table).min_pitch.tan();
        assert!(
            (slope - 0.001..=slope).contains(&lowest),
            "{lowest} against {slope}"
        );
    }

    #[test]
    fn the_outline_belongs_to_one_city_alone() {
        assert!(outline_belongs_to(OUTLINE_CITY_PIN));
        assert!(!outline_belongs_to("another city"));
    }

    #[test]
    fn every_map_is_the_one_its_sources_name() {
        let sources = std::fs::read_to_string(asset("art/home/SOURCES.md")).expect("the sources");
        for name in ["heads", "cloud_map", "tops", "deck", "extra", "outline"] {
            let bytes = std::fs::read(asset(&format!("art/home/cloud_sea/{name}.ktx2")))
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            let digest = format!("{:x}", Sha256::digest(&bytes));
            assert!(sources.contains(&digest), "{name} is {digest}");
        }
    }
}
