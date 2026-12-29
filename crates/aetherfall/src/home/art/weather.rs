//! The Home weather (FX-06): the 3d_assets cliff-weather study's clouds and fog around Rock City,
//! drawn as a pass of its own at a reduced resolution.
//!
//! - **What shows.** The study's layers (`assets/shaders/home_weather.wesl`): the low bank under
//!   the cliff with its walkway veil, the far-cliff mist, the rim cumulus ring and the upper
//!   shell, with the study's winds. Positions are the study's metres from the city root.
//! - **Distances from the scene.** The study measured its fades, march caps and colour ramps from
//!   a camera at walkway height. The shader measures each layer's from where the ray comes down
//!   to that layer's ceiling, so Home's orbit camera, a kilometre up, sees each layer as a camera
//!   at walkway height would, and a camera at walkway height sees the study's own distances and
//!   colours.
//! - **When.** In Home only, on the one active perspective camera, while [`PassRequest`] asks:
//!   for the clouds while the sky shows (F6 hides both) and the Settings row "Clouds" is Low, High
//!   or Ultra, for the workshop steam while its own row is on and the city shows. The steam's row
//!   is High by default. A new player's Clouds follow [`StartupGraphics`]. They are Off on
//!   the 4 GB preset, High at 6 GB and Ultra at 8 GB or more. A
//!   stored choice is never changed. With Low or High the days are brighter than with Off. Leaving
//!   Home takes the pass off.
//! - **Ultra** draws one sea of clouds in place of all those layers (`sea.rs`,
//!   `assets/shaders/home_cloud_sea.wesl`), in this pass and with its steam and targets. The
//!   layers' guard and light shares have no part in it. Until its maps are on the GPU and its
//!   pipelines compiled, or when a map is missing or a pipeline cannot be made, the pass draws the
//!   steam alone. Its maps stay on the GPU through a battle and F6, until the row leaves Ultra.
//! - **Cost.** Not proven, and nothing judges it: `tools/speed/clouds.sh`, which runs only when the
//!   owner asks, reports the `gpu_ms` over Off at 2560x1440 (owner, 22/12/2026), and calls a line
//!   an estimate when it cannot vouch for it, as when the card's clock, which follows the load,
//!   differs between the runs. Earlier walks read High 1.20 to 1.48 ms and Low 0.15 ms over Off at
//!   1280x720, but recorded no clock and ran before the clouds' tile filter, which reads more
//!   texels in the composite.
//! - **The pass.** Two render systems in Bevy's `Core3d` schedule, after the main pass (opaque
//!   and transparent) and before early post-processing, so before tonemapping. The march reads
//!   the camera's depth prepass, which the graphics owner (`graphics.rs`) gives Home's camera in
//!   today's light and in the look's, and writes a set of targets at a half to a quarter of its size:
//!   radiance and transmittance, and the view depth it marched to. The upsample blends texels by
//!   depth into the view's target: scene * transmittance + radiance. The clouds start their steps
//!   in a 2x2 tile of four and are blended over exactly one tile, two or three texels a side, so
//!   their edges are smooth; beside the cloud sea a pixel whose surface none of them shares asks
//!   texels a little farther off. The steam keeps its own jitter and four texels. Where both are drawn
//!   the march writes the steam into a third target of its own ([`SteamTexels`]).
//!   With the camera at rest the cloud sea marches only a part of its texels in each picture and
//!   keeps the others ([`by_turns`]); a pass between the two then marches all the steam beside them.
//! - **HDR.** The composite blends in linear light. The clouds need the HDR target, so the camera
//!   carries `Hdr` while they show, with [`WeatherNeedsHdr`] to tell the graphics owner, which
//!   then keeps the `Hdr` when the look that shares it leaves. Both come off together, the `Hdr`
//!   not while bloom (the look) still needs it. The tonemapper is never changed. The steam alone
//!   adds no `Hdr`, which would have Bevy tonemap the sky's materials too: it blends into the
//!   view's picture as it is ([`CompositeTarget`]), the sRGB one or TAA's of 16 bits a colour,
//!   where no tonemapping follows, so the shader gives it display colour. It is `hdr` of the
//!   camera that says whether tonemapping follows, never the picture's format.
//! - **Clouds over the city** at Ultra: most days they shade the city (`cloud_shade.rs`), by an order
//!   that the Home's seed gives the Month (`spells.rs`).
//! - **Indoors.** While the eye is in the house and the view can show nothing of the outside
//!   ([`LookOut`]), no march and no composite are recorded, for the clouds or the steam. The camera
//!   keeps the weather, its `Hdr`, its prepass and its targets, and the sea counts as drawn.
//! - **The workshop steam** (FX-07, `steam.rs`) is the pass's second subject. It needs its
//!   Settings row, "Workshop steam", and a shown city, nothing else, so it shows with Clouds Off
//!   and with F6 off. With only the steam wanted no layer is marched. [`PassRequest`] is the one
//!   rule for whether the pass is needed: the rider and the `Hdr` follow it.
//! - **The real waterfall** (`waterfall.rs`) is the third subject, with a pass of its own. It rides
//!   with this one for the clouds, the steam, the clock and the light it shares with them.
//! - **Clock and light.** The clouds, the steam and the gardens' wind move on [`WeatherClock`],
//!   which runs while Home runs and keeps its time across F6, Clouds Off and On, the battle and
//!   leaving Home. Pause, Settings and Reduce Motion hold it. The daylight (the Home clock's, or
//!   F4's) takes the sun and the ambient light from their night shares to their day shares, and
//!   night tints them blue. The workshop steam keeps the study's day, and toward dusk it takes the
//!   colour of the evening sky, the one the waterfall's spray takes ([`evening_light`]).
//! - **The region guard.** The study assumes a camera in the clear centre: inside the rim, above
//!   the bank and under the shell. [`guard_weights`] fades each layer the march cannot order out
//!   over the last tenth of the way to its region's edge, and the first fade of a visit is
//!   logged.
//! - **No silent failure.** When the Clouds row asks for weather that cannot draw (no single
//!   camera, no depth prepass, no `Hdr` for the clouds, no billows or sea maps, a pipeline of the
//!   sea that cannot be made) or holds an unknown value, a warning says so once a Home visit. The
//!   render world gives what is still loading three seconds after the loading cover is gone, and
//!   logs the first frame it draws in each visit.
//! - **`gt_*`.** None fits: `gt_atmos`'s fog pass is a full-resolution ground fog with a fixed
//!   six-entry bind group and its own clock, and is not a dependency here; the template has no
//!   other render-pass helper. Bevy's volumetric fog and FXAA are the patterns followed.

use std::{
    fmt,
    time::{Duration, Instant},
};

use bevy::{
    asset::{AssetLoader, LoadContext, RenderAssetUsages, io::Reader},
    camera::Hdr,
    core_pipeline::{
        FullscreenShader,
        prepass::{DepthPrepass, ViewPrepassTextures},
        schedule::{Core3d, Core3dSystems},
    },
    diagnostic::FrameCount,
    ecs::{
        query::{QueryData, QueryItem},
        system::SystemParam,
    },
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    pbr::PbrPlugin,
    post_process::bloom::Bloom,
    prelude::*,
    render::{
        ExtractSchedule, GpuResourceAppExt, MainWorld, Render, RenderApp, RenderStartup,
        RenderSystems,
        camera::ExtractedCamera,
        diagnostic::RecordDiagnostics,
        extract_component::{ExtractComponent, ExtractComponentPlugin},
        extract_resource::ExtractResourcePlugin,
        render_asset::RenderAssets,
        render_resource::{
            BindGroup, BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries,
            BindingResource, BlendComponent, BlendFactor, BlendOperation, BlendState,
            CachedPipelineState, CachedRenderPipelineId, ColorTargetState, ColorWrites,
            DynamicBindGroupEntries, DynamicUniformBuffer, Extent3d, FragmentState, LoadOp,
            Operations, PipelineCache, RenderPassColorAttachment, RenderPassDescriptor,
            RenderPipeline, RenderPipelineDescriptor, SamplerBindingType, ShaderStages, ShaderType,
            SpecializedRenderPipeline, SpecializedRenderPipelines, StoreOp, TextureDescriptor,
            TextureDimension, TextureFormat, TextureSampleType, TextureUsages, TextureView,
            TextureViewDescriptor,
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
    shader::{Shader, ShaderCacheError, ShaderDefVal},
    transform::TransformSystems,
};
use gt_settings::{GameChoice, GameRow, GameRows, ReduceMotion, Settings, settings_closed};

#[path = "weather/by_turns.rs"]
mod by_turns;
#[path = "weather/clear_sky.rs"]
mod clear_sky;
#[path = "weather/cloud_shade.rs"]
mod cloud_shade;
#[path = "weather/lightning.rs"]
mod lightning;
#[path = "weather/outlying.rs"]
mod outlying;
#[path = "weather/sea.rs"]
mod sea;
#[path = "weather/spells.rs"]
mod spells;
#[path = "waterfall.rs"]
mod waterfall;

use self::by_turns::{Picture, Renewed, Round, block_size};
pub(super) use self::clear_sky::{ClearSkyUniform, clear_sky_pending};
pub(in crate::home) use self::outlying::LandMaterial;
use self::sea::{CloudSea, HeldSea, SEA_SHADER, SeaBindGroup, SeaFate};
pub(super) use self::waterfall::evening_light;
pub(in crate::home) use self::waterfall::waterfall_pending;
use self::waterfall::{FallStage, HeldFall, HomeFall};
use super::{
    SkyDeckAltitude, SkyRoot,
    steam::{
        self, STEAM_SETTING, ShownCity, SteamMarch, SteamQuality, SteamUniform, SteamVents,
        UnknownSteam,
    },
};
use crate::{
    AppState,
    graphics::{StartupGraphics, WeatherNeedsHdr},
    home::{
        TableLight,
        game_tab::GameTabRow,
        light::daylight_fraction,
        look_out::{LookOut, unjittered_clip_from_root},
        table_light_consumers,
        text::HomeText,
    },
    pause::pause_closed,
    present::WantedSize,
    scene::HomeCover,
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
/// The shader keeps the same values (`the_shaders_keep_the_rust_constants`).
const BANK_TOP_M: f32 = -78.0;
const RIM_RADIUS_M: f32 = 790.0;
const SHELL_CENTRE_Y_M: f32 = -1_950.0;
const SHELL_CENTRE: Vec3 = Vec3::new(0.0, SHELL_CENTRE_Y_M, 0.0);
const SHELL_INNER_RADIUS_M: f32 = 2_400.0;
/// The share of a region's limit over which its layer fades out as the camera nears the edge,
/// so zooming or tilting past it does not pop the layer.
const GUARD_MARGIN: f32 = 0.1;

/// What is left of the sun and the ambient light at F4's night (daylight 0), so the clouds stay
/// faintly readable against the night sky. A first guess, to judge on the walk's night pictures.
const NIGHT_SUN_SHARE: f32 = 0.08;
const NIGHT_AMBIENT_SHARE: f32 = 0.35;
/// The sun and the ambient light by day (daylight 1). 1.0 is the owner's study, which reads much
/// darker than the sky around a sunlit city, so these light the billows more: the owner chose the
/// brighter days (22/12/2026). Every daylight above 0 is brighter for it, the start card and
/// F4's dawn too. The bank's ambient term, `(0.64 + 0.58 * sun) * ambient` in the shader, takes
/// both shares, so in full sun it is 4.4 times the study's.
const DAY_SUN_SHARE: f32 = 2.0;
const DAY_AMBIENT_SHARE: f32 = 3.0;
/// Both shares by day as the study has them.
const STUDY_DAY_SHARE: f32 = 1.0;

/// How long, in real time, the render world lets a blocked pass wait before it warns. Loading the
/// billows (an 8 MB read and a 3D upload) and the frame after the look takes its `Hdr` away hold
/// the pass briefly on every visit. Counted in time, not frames, so an uncapped frame rate does
/// not shorten it.
const GRACE: Duration = Duration::from_secs(3);

/// The march's low-resolution targets: linear radiance with transmittance, and the view depth of
/// the surface each texel marched to (the upsample's edge test). The steam's own, beside the
/// clouds, is a second of the first format.
const RADIANCE_FORMAT: TextureFormat = TextureFormat::Rgba16Float;
const MARCH_DEPTH_FORMAT: TextureFormat = TextureFormat::R32Float;
/// Bevy's HDR main texture.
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
    /// One sea of clouds in place of the layers (`sea.rs`).
    Ultra,
}

/// A stored `game.clouds` value that names no quality.
#[derive(Clone, Debug, PartialEq, Eq)]
struct UnknownClouds(String);

impl fmt::Display for UnknownClouds {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(
            formatter,
            "the Clouds value {:?} is not off, low, high or ultra",
            self.0
        )
    }
}

impl std::error::Error for UnknownClouds {}

impl CloudQuality {
    /// Full weather where the graphics budget allows.
    const DEFAULT: Self = Self::Ultra;

    /// The quality a stored `game.clouds` value names; without one it is `unchosen`.
    fn from_setting(value: Option<&str>, unchosen: Self) -> Result<Self, UnknownClouds> {
        match value {
            None => Ok(unchosen),
            Some("off") => Ok(Self::Off),
            Some("low") => Ok(Self::Low),
            Some("high") => Ok(Self::High),
            Some("ultra") => Ok(Self::Ultra),
            Some(other) => Err(UnknownClouds(other.to_owned())),
        }
    }

    /// The value the settings file holds for the quality.
    const fn word(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Low => "low",
            Self::High => "high",
            Self::Ultra => "ultra",
        }
    }

    /// What one frame marches in a picture of `picture_scale` pixels per window pixel.
    fn budget(self, picture_scale: f32) -> Option<MarchBudget> {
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
            Self::Ultra => Some(sea::budget(picture_scale)),
        }
    }
}

impl StartupGraphics {
    fn unchosen_clouds(self) -> CloudQuality {
        match self {
            Self::Minimum => CloudQuality::Off,
            Self::Compact => CloudQuality::Low,
            Self::Balanced => CloudQuality::High,
            _ => CloudQuality::DEFAULT,
        }
    }
}

/// For painted sky tests without a Settings file.
#[cfg(test)]
pub(super) fn keep_todays_sky(app: &mut App) {
    app.insert_resource(StartupGraphics::Minimum);
}

/// The Clouds row as it is in force: the stored choice, or without one what the card allows.
#[derive(SystemParam)]
struct CloudsRow<'w> {
    settings: Option<Res<'w, Settings>>,
    card: Option<Res<'w, StartupGraphics>>,
}

impl CloudsRow<'_> {
    fn stored(&self) -> Option<&str> {
        self.settings
            .as_deref()
            .and_then(|settings| settings.game_value(CLOUDS_SETTING))
    }

    fn profile(&self) -> StartupGraphics {
        self.card.as_deref().copied().unwrap_or_default()
    }

    /// The quality in force, and the stored value it stands in for when that one names none.
    fn in_force(&self) -> (CloudQuality, Option<UnknownClouds>) {
        let unchosen = self.profile().unchosen_clouds();
        or_default(
            CloudQuality::from_setting(self.stored(), unchosen),
            unchosen,
        )
    }

    /// Whether the pass is to draw Ultra's sea.
    fn asks_for_the_sea(&self) -> bool {
        self.in_force().0 == CloudQuality::Ultra
    }
}

/// How much one weather frame marches: the target's divisor of the drawn picture on each axis, the
/// sun steps of each shadow march, and the primary steps of each layer. The study marched
/// several hundred steps a layer offline; these counts are far fewer, and their cost in the game
/// is not proven.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct MarchBudget {
    downscale: u32,
    sun_steps: u32,
    bank_steps: u32,
    mist_steps: u32,
    ring_steps: u32,
    shell_steps: u32,
}

/// How much of each layer the march draws, from 0 (dropped) to 1. The veil goes with the bank.
#[derive(Clone, Copy, Debug, PartialEq)]
struct LayerWeights {
    bank: f32,
    mist: f32,
    ring: f32,
    shell: f32,
}

impl LayerWeights {
    const FULL: Self = Self {
        bank: 1.0,
        mist: 1.0,
        ring: 1.0,
        shell: 1.0,
    };
    /// Nothing to march: only the steam is wanted.
    const NONE: Self = Self {
        bank: 0.0,
        mist: 0.0,
        ring: 0.0,
        shell: 0.0,
    };

    /// The bank, the mist, the ring and the shell, in the shader's order.
    fn as_vec4(self) -> Vec4 {
        Vec4::new(self.bank, self.mist, self.ring, self.shell)
    }

    /// The layers the guard is fading or has dropped.
    fn faded_names(self) -> Vec<&'static str> {
        [
            ("bank", self.bank),
            ("mist", self.mist),
            ("ring", self.ring),
            ("shell", self.shell),
        ]
        .into_iter()
        .filter(|(_, weight)| *weight < 1.0)
        .map(|(name, _)| name)
        .collect()
    }
}

/// The region guard, from `eye` in the study's metres from the city root. In or under the bank
/// the bank and its veil need intersections the march lacks; outside the rim the ring's march
/// starts from the wrong side; past the shell's inner sphere the shell is entered from within.
/// Each fades out over the last tenth of the way to its edge. The mist is ordered from anywhere.
fn guard_weights(eye: Vec3) -> LayerWeights {
    LayerWeights {
        bank: inside_by(eye.y - BANK_TOP_M, BANK_TOP_M.abs()),
        mist: 1.0,
        ring: inside_by(RIM_RADIUS_M - eye.xz().length(), RIM_RADIUS_M),
        shell: inside_by(
            SHELL_INNER_RADIUS_M - eye.distance(SHELL_CENTRE),
            SHELL_INNER_RADIUS_M,
        ),
    }
}

/// A layer's weight with `room` metres left to its region's edge: 0 at the edge, 1 once the room
/// is a tenth of the region's `limit`, smooth between.
fn inside_by(room: f32, limit: f32) -> f32 {
    smoothstep(0.0, GUARD_MARGIN * limit, room)
}

/// WGSL's `smoothstep`: 0 at `low`, 1 at `high`, a smooth cubic between.
pub(super) fn smoothstep(low: f32, high: f32, x: f32) -> f32 {
    let t = ((x - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The weather on the Home camera: what one frame of the pass needs from the main world.
#[derive(Component, Clone, Debug)]
struct HomeWeather {
    /// The clouds to march; none while only the steam is wanted.
    clouds: Option<(CloudQuality, MarchBudget)>,
    /// The workshop steam to march; none while its row or the city asks for none.
    steam: Option<SteamMarch>,
    /// The real waterfall; none while its row, its maps or the city ask for none.
    fall: Option<FallStage>,
    /// The [`WeatherClock`]'s time: how long the clouds have drifted.
    clock: Duration,
    /// F4's way from night (0) to day (1).
    daylight: f32,
    weights: LayerWeights,
    /// The city root in world space: the study's origin.
    origin: Vec3,
    /// Held while the weather shows, so the volume leaves the GPU with it.
    billows: Option<Handle<Image>>,
    /// The Home visit it shows in, so the render world reports once a visit.
    visit: u32,
    /// Whether the loading cover hides it, under which nothing it lacks is late yet.
    covered: bool,
}

#[cfg(test)]
impl HomeWeather {
    fn quality(&self) -> CloudQuality {
        self.clouds
            .map_or(CloudQuality::Off, |(quality, _)| quality)
    }

    fn budget(&self) -> MarchBudget {
        self.clouds.expect("the weather marches clouds").1
    }

    fn weights(&self) -> LayerWeights {
        self.weights
    }

    fn origin(&self) -> Vec3 {
        self.origin
    }
}

impl HomeWeather {
    fn time_s(&self) -> f32 {
        self.clock.as_secs_f32()
    }

    /// The clouds' light uniform: the sun's share, the ambient share and how far into the night.
    fn light(&self) -> Vec4 {
        self.light_to(DAY_SUN_SHARE, DAY_AMBIENT_SHARE)
    }

    /// The workshop steam's light: its day stays the study's, so the clouds' brighter days leave
    /// the approved steam as it was.
    fn steam_light(&self) -> Vec4 {
        self.light_to(STUDY_DAY_SHARE, STUDY_DAY_SHARE)
    }

    /// The light whose sun and ambient shares rise from the night's to the given day's.
    fn light_to(&self, day_sun: f32, day_ambient: f32) -> Vec4 {
        Vec4::new(
            share_by_daylight(NIGHT_SUN_SHARE, day_sun, self.daylight),
            share_by_daylight(NIGHT_AMBIENT_SHARE, day_ambient, self.daylight),
            1.0 - self.daylight,
            0.0,
        )
    }

    /// The low-resolution target's divisor: the finer of what the clouds and the steam ask for. The
    /// cloud sea has its own way: the steam beside it is marched at half the window too.
    fn downscale(&self) -> u32 {
        if let Some((CloudQuality::Ultra, sea)) = self.clouds {
            return sea.downscale;
        }
        let clouds = self.clouds.map(|(_, budget)| budget.downscale);
        let steam = self.steam.map(|march| march.downscale);
        clouds.into_iter().chain(steam).min().unwrap_or(1)
    }

    fn extracted(&self) -> ExtractedWeather {
        ExtractedWeather {
            clouds: self.clouds,
            steam: self.steam,
            downscale: self.downscale(),
            time_s: self.time_s(),
            light: self.light(),
            steam_light: self.steam_light(),
            evening: evening_light(self.daylight),
            weights: self.weights,
            origin: self.origin,
            billows: self.billows.as_ref().map(Handle::id),
            visit: self.visit,
            covered: self.covered,
            sea_waits: false,
        }
    }
}

/// A light's share at `daylight`: `night` at 0, `day` at 1, linear between.
fn share_by_daylight(night: f32, day: f32, daylight: f32) -> f32 {
    night * (1.0 - daylight) + day * daylight
}

/// The presentation time of Home's moving air. It runs while Home runs, whether or not the pass
/// is on a camera, and keeps its time across the battle and leaving Home.
#[derive(Resource, Default)]
pub(in crate::home::art) struct WeatherClock(Duration);

impl WeatherClock {
    /// The clock's time in seconds, which the gardens' wind shares.
    pub(in crate::home::art) fn seconds(&self) -> f32 {
        self.0.as_secs_f32()
    }

    /// The clock's exact time, for what must not grow coarse over a long game.
    pub(in crate::home::art) fn elapsed(&self) -> Duration {
        self.0
    }
}

/// The current Home visit, and what it has logged, so each line comes once a visit.
#[derive(Resource, Default)]
struct WeatherVisit {
    number: u32,
    logged: Vec<VisitLine>,
}

/// A line the main world logs at most once a Home visit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VisitLine {
    Fading,
    UnknownClouds,
    UnknownSteam,
    NoDraw(NoDraw),
}

impl WeatherVisit {
    fn begin(&mut self) {
        self.number += 1;
        self.logged.clear();
    }

    /// Whether `line` is new this visit; from now on it counts as logged.
    fn first_time(&mut self, line: VisitLine) -> bool {
        if self.logged.contains(&line) {
            return false;
        }
        self.logged.push(line);
        true
    }
}

/// Why what the pass is asked for cannot draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NoDraw {
    NoSingleCamera,
    NoDepthPrepass,
    NotHdr,
    NoLinearTarget,
    BillowsNotResident,
    SeaPipelineFailed,
    SeaNotResident,
}

impl NoDraw {
    /// Whether it keeps the cloud sea alone from drawing: the steam needs nothing of the sea's.
    fn is_the_seas_own(self) -> bool {
        matches!(self, Self::SeaPipelineFailed | Self::SeaNotResident)
    }
}

impl fmt::Display for NoDraw {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str(match self {
            Self::NoSingleCamera => "Home has no single active perspective camera",
            Self::NoDepthPrepass => "the Home camera has no depth prepass",
            Self::NotHdr => "the Home camera has no Hdr, so nothing would tonemap the clouds",
            Self::NoLinearTarget => "the Home camera's target does not blend in linear light",
            Self::BillowsNotResident => "the billows volume is not on the GPU",
            Self::SeaPipelineFailed => "a pipeline of the cloud sea cannot be made",
            Self::SeaNotResident => "the cloud sea's maps are not on the GPU",
        })
    }
}

/// What puts the weather's needs on the Home camera, `Hdr` among them. A `PostUpdate` system
/// that needs to see it in the same frame runs after this set.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(in crate::home::art) struct HomeCameraRiding;

pub(super) fn add(app: &mut App) {
    add_clouds_setting(app);
    steam::add(app);
    sea::add(app);
    lightning::add(app);
    cloud_shade::add(app);
    clear_sky::add(app);
    outlying::add(app);
    app.init_resource::<WeatherClock>()
        .init_resource::<WeatherVisit>()
        .add_systems(OnEnter(AppState::Home), begin_a_visit)
        .add_systems(
            Update,
            advance_the_clock
                .run_if(in_state(AppState::Home))
                .run_if(pause_closed)
                .run_if(settings_closed()),
        )
        .add_systems(
            PostUpdate,
            (
                ride_the_home_camera
                    .in_set(HomeCameraRiding)
                    // The sky puts its depth prepass on the camera first: the rider needs to see it.
                    .after(super::SkyPrepasses),
                (follow_the_camera, follow_the_cover).after(TransformSystems::Propagate),
            )
                .chain()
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
        waterfall::add(app);
    }
}

/// Registers the Game tab's Clouds row in its place, once the card's size is known.
fn add_clouds_setting(app: &mut App) {
    app.init_resource::<StartupGraphics>().add_systems(
        Startup,
        register_clouds_setting
            .in_set(GameTabRow::Clouds)
            .run_if(resource_exists::<GameRows>)
            .run_if(resource_exists::<HomeText>),
    );
}

/// The row's default is the quality a player with no stored choice gets on this card, so that
/// Settings shows what is in force.
fn register_clouds_setting(text: Res<HomeText>, clouds: CloudsRow, mut rows: ResMut<GameRows>) {
    if let Some(report) = small_card_report(clouds.stored(), clouds.profile()) {
        warn!("{report}");
    }
    rows.register_game_row(clouds_row(&text, clouds.profile().unchosen_clouds()))
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
}

/// What the log says once, at the start, where `card` keeps a player with no stored choice from the
/// default.
fn small_card_report(stored: Option<&str>, card: StartupGraphics) -> Option<String> {
    let unchosen = card.unchosen_clouds();
    (stored.is_none() && unchosen != CloudQuality::DEFAULT)
        .then(|| format!("Home weather: limited graphics memory, so Clouds starts {unchosen:?}"))
}

/// The Game tab's "Clouds" row: Off, Low, High and Ultra, at `unchosen` while none is stored.
fn clouds_row(text: &HomeText, unchosen: CloudQuality) -> GameRow {
    let choice = |value: &str| GameChoice {
        value: value.to_owned(),
        label: text.line(&format!("weather.clouds.{value}")).to_owned(),
    };
    GameRow {
        key: CLOUDS_SETTING.to_owned(),
        label: text.line("weather.clouds_label").to_owned(),
        choices: ["off", "low", "high", "ultra"].map(choice).to_vec(),
        default: unchosen.word().to_owned(),
    }
}

fn begin_a_visit(mut visit: ResMut<WeatherVisit>) {
    visit.begin();
}

/// The air moves while Home runs; Pause, Settings and Reduce Motion hold it where it is.
fn advance_the_clock(
    time: Res<Time<Virtual>>,
    reduced: Option<Res<ReduceMotion>>,
    mut clock: ResMut<WeatherClock>,
    mut weathers: Query<&mut HomeWeather>,
) {
    if reduced.is_some_and(|reduced| reduced.on()) {
        return;
    }
    clock.0 += time.delta();
    for mut weather in &mut weathers {
        weather.clock = clock.0;
    }
}

/// What a Home camera carries, as [`ride_the_home_camera`] reads it.
#[derive(QueryData)]
struct HomeCamera {
    entity: Entity,
    camera: &'static Camera,
    projection: &'static Projection,
    depth_prepass: Has<DepthPrepass>,
    carries_weather: Has<HomeWeather>,
    hdr: Has<Hdr>,
    needs_hdr: Has<WeatherNeedsHdr>,
    bloom: Has<Bloom>,
}

type HomeCameras<'w, 's> = Query<'w, 's, HomeCamera, With<Camera3d>>;

/// What decides whether a camera can carry the weather.
#[derive(Clone, Copy, Debug)]
struct CameraFacts {
    entity: Entity,
    active_perspective: bool,
    depth_prepass: bool,
}

/// The one active perspective camera, which must have the depth prepass the march reads.
fn home_camera(candidates: impl IntoIterator<Item = CameraFacts>) -> Result<Entity, NoDraw> {
    let mut drawable = candidates
        .into_iter()
        .filter(|camera| camera.active_perspective);
    match (drawable.next(), drawable.next()) {
        (Some(camera), None) if camera.depth_prepass => Ok(camera.entity),
        (Some(_), None) => Err(NoDraw::NoDepthPrepass),
        _ => Err(NoDraw::NoSingleCamera),
    }
}

fn camera_facts(cameras: &HomeCameras) -> Vec<CameraFacts> {
    cameras
        .iter()
        .map(|home| CameraFacts {
            entity: home.entity,
            active_perspective: home.camera.is_active
                && matches!(home.projection, Projection::Perspective(_)),
            depth_prepass: home.depth_prepass,
        })
        .collect()
}

/// Who holds a camera's `Hdr`: the weather's stated need, and the look's bloom, which needs the
/// HDR target too.
#[derive(Clone, Copy)]
struct HdrHolders {
    weather: bool,
    bloom: bool,
}

/// What a fresh weather takes from the world when it first rides a camera.
#[derive(SystemParam)]
struct FreshWeather<'w> {
    deck: Res<'w, SkyDeckAltitude>,
    clock: Res<'w, WeatherClock>,
    server: Res<'w, AssetServer>,
    images: Option<Res<'w, Assets<Image>>>,
}

impl FreshWeather<'_> {
    /// The weather `wanted` at the clock's time. A headless app without images holds no billows;
    /// the guard's weights follow in the same frame.
    fn weather(&self, wanted: &Wanted, visit: u32) -> HomeWeather {
        HomeWeather {
            clouds: wanted.clouds,
            steam: wanted.steam,
            fall: wanted.fall,
            clock: self.clock.0,
            daylight: 1.0,
            weights: LayerWeights::FULL,
            origin: Vec3::Y * self.deck.0,
            billows: self.images.as_ref().map(|_| self.server.load(BILLOWS)),
            visit,
            covered: false,
        }
    }
}

/// What the Settings rows and the world ask the pass to draw: the clouds need the Clouds row and
/// the sky, the steam its row and a shown city. One rule, read by the rider (and so the `Hdr`)
/// and by the sky's depth prepass.
#[derive(SystemParam)]
pub(super) struct PassRequest<'w, 's> {
    settings: Option<Res<'w, Settings>>,
    clouds: CloudsRow<'w>,
    sky: Query<'w, 's, (), With<SkyRoot>>,
    city: ShownCity<'w, 's>,
    vents: Option<Res<'w, SteamVents>>,
    /// None in a headless app.
    picture: Option<Res<'w, WantedSize>>,
    /// None in a headless app.
    fall: Option<Res<'w, HeldFall>>,
}

/// What the pass is to draw, and the stored row values it could not read.
struct Wanted {
    clouds: Option<(CloudQuality, MarchBudget)>,
    steam: Option<SteamMarch>,
    fall: Option<FallStage>,
    unknown_clouds: Option<UnknownClouds>,
    unknown_steam: Option<UnknownSteam>,
}

impl Wanted {
    fn is_nothing(&self) -> bool {
        self.clouds.is_none() && self.steam.is_none() && self.fall.is_none()
    }

    /// The clouds' light is above what a display shows: they need the tonemapped HDR target.
    fn needs_hdr(&self) -> bool {
        self.clouds.is_some()
    }

    /// The rows that ask for the pass, for a warning.
    fn rows_on(&self) -> &'static str {
        match (self.clouds.is_some(), self.steam.is_some()) {
            (true, true) => "the Clouds and Workshop steam rows are",
            (false, true) => "the Workshop steam row is",
            (true, false) => "the Clouds row is",
            (false, false) => "the Real waterfall row is",
        }
    }
}

/// A stored value's quality, or `default` with the reason it could not be read.
fn or_default<Quality, Unknown>(
    parsed: Result<Quality, Unknown>,
    default: Quality,
) -> (Quality, Option<Unknown>) {
    match parsed {
        Ok(quality) => (quality, None),
        Err(unknown) => (default, Some(unknown)),
    }
}

impl PassRequest<'_, '_> {
    pub(super) fn sky_shows(&self) -> bool {
        !self.sky.is_empty()
    }

    pub(super) fn needs_the_pass(&self) -> bool {
        !self.wanted().is_nothing()
    }

    fn stored(&self, key: &str) -> Option<&str> {
        self.settings
            .as_deref()
            .and_then(|settings| settings.game_value(key))
    }

    fn wanted(&self) -> Wanted {
        let (clouds, unknown_clouds) = self.clouds.in_force();
        let (steam, unknown_steam) = or_default(
            SteamQuality::from_setting(self.stored(STEAM_SETTING)),
            SteamQuality::DEFAULT,
        );
        let picture_scale = self.picture.as_deref().map_or(1.0, WantedSize::factor);
        Wanted {
            clouds: clouds
                .budget(picture_scale)
                .map(|budget| (clouds, budget))
                .filter(|_| self.sky_shows()),
            steam: self
                .vents
                .as_deref()
                .and_then(|vents| vents.march(steam))
                .filter(|_| self.city.shows()),
            fall: self
                .fall
                .as_deref()
                .and_then(HeldFall::stage)
                .filter(|_| self.city.shows()),
            unknown_clouds,
            unknown_steam,
        }
    }
}

/// Puts the weather on the Home camera while [`PassRequest`] asks for it, and takes it off every
/// other camera.
fn ride_the_home_camera(
    mut commands: Commands,
    request: PassRequest,
    mut visit: ResMut<WeatherVisit>,
    cameras: HomeCameras,
    mut weathers: Query<&mut HomeWeather>,
    fresh: FreshWeather,
) {
    let wanted = request.wanted();
    report_unknown_values(&wanted, request.clouds.profile(), &mut visit);
    let rider = if wanted.is_nothing() {
        None
    } else {
        rider_camera(&cameras, &wanted, &mut visit)
    };
    strip_other_cameras(&mut commands, &cameras, rider);
    let Some(camera) = rider else {
        return;
    };
    settle_hdr(&mut commands, &cameras, camera, &wanted);
    if let Ok(mut weather) = weathers.get_mut(camera) {
        take_up(&mut weather, &wanted);
    } else {
        commands
            .entity(camera)
            .insert(fresh.weather(&wanted, visit.number));
    }
}

/// An unknown row value is the default, and is reported once a visit.
fn report_unknown_values(wanted: &Wanted, card: StartupGraphics, visit: &mut WeatherVisit) {
    if let Some(unknown) = &wanted.unknown_clouds
        && visit.first_time(VisitLine::UnknownClouds)
    {
        warn!(
            "Home weather: {unknown}; Clouds falls back to {:?}",
            card.unchosen_clouds()
        );
    }
    if let Some(unknown) = &wanted.unknown_steam
        && visit.first_time(VisitLine::UnknownSteam)
    {
        warn!(
            "Home weather: {unknown}; Workshop steam falls back to {:?}",
            SteamQuality::DEFAULT
        );
    }
}

/// Changes what a riding weather draws, marking it changed only when it differs.
fn take_up(weather: &mut Mut<HomeWeather>, wanted: &Wanted) {
    if weather.clouds != wanted.clouds {
        weather.clouds = wanted.clouds;
    }
    if weather.steam != wanted.steam {
        weather.steam = wanted.steam;
    }
    if weather.fall != wanted.fall {
        weather.fall = wanted.fall;
    }
}

/// The camera the weather can draw on. Without one the weather stays off, and the reason is
/// reported once a visit.
fn rider_camera(
    cameras: &HomeCameras,
    wanted: &Wanted,
    visit: &mut WeatherVisit,
) -> Option<Entity> {
    match home_camera(camera_facts(cameras)) {
        Ok(camera) => Some(camera),
        Err(reason) => {
            if visit.first_time(VisitLine::NoDraw(reason)) {
                warn!(
                    "Home weather: {} on but nothing can draw: {reason}",
                    wanted.rows_on()
                );
            }
            None
        }
    }
}

/// Takes the weather off every camera but `rider`.
fn strip_other_cameras(commands: &mut Commands, cameras: &HomeCameras, rider: Option<Entity>) {
    for home in cameras.iter() {
        if home.carries_weather && Some(home.entity) != rider {
            let holders = HdrHolders {
                weather: home.needs_hdr,
                bloom: home.bloom,
            };
            take_the_weather_off(commands, home.entity, holders);
        }
    }
}

/// Brings `Hdr` where `wanted` needs it and the camera has none (the look takes its own off when
/// it goes), and states that need even where the look's `Hdr` is already there. Takes both back
/// where it no longer does.
fn settle_hdr(commands: &mut Commands, cameras: &HomeCameras, camera: Entity, wanted: &Wanted) {
    let Ok(home) = cameras.get(camera) else {
        return;
    };
    if !wanted.needs_hdr() {
        if home.needs_hdr {
            give_back_hdr(commands, camera, home.bloom);
        }
        return;
    }
    if !home.hdr {
        commands.entity(camera).insert(Hdr);
    }
    if !home.needs_hdr {
        commands.entity(camera).insert(WeatherNeedsHdr);
    }
}

/// Takes off the weather's need and the `Hdr` with it, unless bloom holds it: it requires the HDR
/// target, so the look owns it now.
fn give_back_hdr(commands: &mut Commands, camera: Entity, bloom: bool) {
    let mut entity = commands.entity(camera);
    entity.remove::<WeatherNeedsHdr>();
    if !bloom {
        entity.remove::<Hdr>();
    }
}

/// Back to what the camera had: no weather, no cloud sea, no waterfall, and no `Hdr` unless someone
/// else needs it.
fn take_the_weather_off(commands: &mut Commands, camera: Entity, holders: HdrHolders) {
    commands
        .entity(camera)
        .remove::<(HomeWeather, CloudSea, HomeFall)>();
    if holders.weather {
        give_back_hdr(commands, camera, holders.bloom);
    }
}

type RiddenCameras<'w, 's> = Query<
    'w,
    's,
    (Entity, Has<WeatherNeedsHdr>, Has<Bloom>),
    Or<(With<HomeWeather>, With<WeatherNeedsHdr>)>,
>;

fn leave_every_camera(mut commands: Commands, cameras: RiddenCameras) {
    for (camera, needs_hdr, has_bloom) in &cameras {
        let holders = HdrHolders {
            weather: needs_hdr,
            bloom: has_bloom,
        };
        take_the_weather_off(&mut commands, camera, holders);
    }
}

/// The region guard: how much of each layer the march draws from where the camera stands now. The
/// cloud sea is drawn from anywhere.
fn follow_the_camera(
    mut visit: ResMut<WeatherVisit>,
    mut weathers: Query<(&GlobalTransform, &mut HomeWeather)>,
) {
    for (transform, mut weather) in &mut weathers {
        let weights = match weather.clouds {
            None => LayerWeights::NONE,
            Some((CloudQuality::Ultra, _)) => LayerWeights::FULL,
            Some(_) => guard_weights(transform.translation() - weather.origin),
        };
        if weather.weights != weights {
            weather.weights = weights;
        }
        if weather.clouds.is_some()
            && weights != LayerWeights::FULL
            && visit.first_time(VisitLine::Fading)
        {
            info!(
                "Home weather: the camera left the clear centre; fading {}",
                weights.faded_names().join(", ")
            );
        }
    }
}

/// Gives the weather the Table's daylight. Night and dawn light it less than full day, though
/// with the day shares above 1 dawn is still brighter than the owner's study.
fn follow_the_daylight(light: Option<Res<TableLight>>, mut weathers: Query<&mut HomeWeather>) {
    let daylight = light.map_or(1.0, |light| daylight_fraction(light.daylight_pm));
    for mut weather in &mut weathers {
        if weather.daylight != daylight {
            weather.daylight = daylight;
        }
    }
}

/// Tells the weather whether the loading cover hides it.
fn follow_the_cover(covers: Query<(), With<HomeCover>>, mut weathers: Query<&mut HomeWeather>) {
    let covered = !covers.is_empty();
    for mut weather in &mut weathers {
        if weather.covered != covered {
            weather.covered = covered;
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
    clouds: Option<(CloudQuality, MarchBudget)>,
    steam: Option<SteamMarch>,
    downscale: u32,
    time_s: f32,
    light: Vec4,
    steam_light: Vec4,
    evening: Vec4,
    weights: LayerWeights,
    origin: Vec3,
    billows: Option<AssetId<Image>>,
    visit: u32,
    covered: bool,
    /// Whether Ultra's sea is asked for and left out of this frame ([`Self::leave_the_sea_out`]).
    sea_waits: bool,
}

impl ExtractedWeather {
    /// Takes Ultra's sea out of this frame, for its maps or its pipelines are not there, and leaves
    /// the steam as it is with Clouds Off.
    fn leave_the_sea_out(&mut self) {
        self.clouds = None;
        self.weights = LayerWeights::NONE;
        self.downscale = self.steam.map_or(1, |march| march.downscale);
        self.sea_waits = true;
    }

    fn draws_nothing(&self) -> bool {
        self.clouds.is_none() && self.steam.is_none()
    }

    /// What `reason` keeps from drawing, for the log: "Clouds High and Workshop steam Low".
    fn kept_back_by(&self, reason: NoDraw) -> String {
        let waiting = self.sea_waits.then_some(CloudQuality::Ultra);
        let clouds = self
            .clouds
            .map(|(quality, _)| quality)
            .or(waiting)
            .map(|quality| format!("Clouds {quality:?}"));
        let steam = self
            .steam
            .filter(|_| !reason.is_the_seas_own())
            .map(|march| format!("Workshop steam {:?}", march.quality));
        let kept_back: Vec<String> = clouds.into_iter().chain(steam).collect();
        kept_back.join(" and ")
    }
}

/// Whether the depth prepass the passes read has one sample a pixel or several (MSAA).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum DepthSamples {
    Single,
    Multi,
}

impl DepthSamples {
    fn of(msaa: &Msaa) -> Self {
        if msaa.samples() > 1 {
            Self::Multi
        } else {
            Self::Single
        }
    }

    /// The shaders bind a multisampled depth texture under `MULTISAMPLED`.
    fn shader_defs(self) -> Vec<ShaderDefVal> {
        match self {
            Self::Single => Vec::new(),
            Self::Multi => vec!["MULTISAMPLED".into()],
        }
    }
}

/// Where the march writes the steam. Beside the clouds it has texels of its own, since the
/// composite filters the two differently; otherwise the first target holds whichever is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum SteamTexels {
    Shared,
    Apart,
}

impl SteamTexels {
    fn of(weather: &ExtractedWeather) -> Self {
        if weather.clouds.is_some() && weather.steam.is_some() {
            Self::Apart
        } else {
            Self::Shared
        }
    }

    /// The shaders add the steam's target and its binding under `STEAM_APART`.
    fn shader_defs(self) -> Vec<ShaderDefVal> {
        match self {
            Self::Shared => Vec::new(),
            Self::Apart => vec!["STEAM_APART".into()],
        }
    }
}

/// Whose clouds the pass draws: the study's layers, or Ultra's one sea, which has a march of its
/// own and a second bind group in both passes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum CloudWorld {
    Layers,
    Sea,
}

impl CloudWorld {
    fn of(weather: &ExtractedWeather) -> Self {
        match weather.clouds {
            Some((CloudQuality::Ultra, _)) => Self::Sea,
            _ => Self::Layers,
        }
    }

    /// The upsample marches the sea for the pixels no texel stands for under `CLOUD_SEA`. The sea's
    /// texels lie by place ([`by_turns`]), under [`BY_PLACE`].
    fn shader_defs(self) -> Vec<ShaderDefVal> {
        match self {
            Self::Layers => Vec::new(),
            Self::Sea => vec!["CLOUD_SEA".into(), BY_PLACE.into()],
        }
    }
}

/// The shaders lay the marched texels as four blocks, one for each place in a tile, and find them there.
const BY_PLACE: &str = "BY_PLACE";

/// The view's pipelines, and the kind of depth prepass they read.
#[derive(Component)]
struct ViewWeatherPipelines {
    march: CachedRenderPipelineId,
    /// The steam by itself, for a picture that renews only some of the clouds.
    steam_alone: Option<CachedRenderPipelineId>,
    upsample: CachedRenderPipelineId,
    samples: DepthSamples,
}

impl ViewWeatherPipelines {
    fn are_compiled(&self, cache: &PipelineCache) -> bool {
        [self.march, self.upsample]
            .into_iter()
            .chain(self.steam_alone)
            .all(|id| cache.get_render_pipeline(id).is_some())
    }

    fn cannot_be_made(&self, cache: &PipelineCache) -> bool {
        [self.march, self.upsample]
            .into_iter()
            .chain(self.steam_alone)
            .any(|id| has_failed_for_good(cache.get_render_pipeline_state(id)))
    }
}

/// Whether Bevy has given the pipeline up. It tries again while a shader or an import is still to
/// come.
fn has_failed_for_good(state: &CachedPipelineState) -> bool {
    matches!(
        state,
        CachedPipelineState::Err(
            ShaderCacheError::ProcessShaderError(_) | ShaderCacheError::CreateShaderModule(_)
        )
    )
}

/// The view's low-resolution targets: the sea's are its own ([`KeptTargets`]), all others come from
/// Bevy's texture cache, which frees them a few frames after the weather stops asking.
#[derive(Component, Clone)]
struct ViewWeatherTargets {
    radiance: CachedTexture,
    depth: CachedTexture,
    /// Only for [`SteamTexels::Apart`].
    steam: Option<CachedTexture>,
    /// How far the steam alone was marched, beside kept clouds, whose `depth` may be older.
    steam_depth: Option<CachedTexture>,
}

/// Targets that stay the view's own from picture to picture, for the sea, which keeps rays in them.
#[derive(Component, Clone)]
struct KeptTargets {
    size: UVec2,
    steam_texels: SteamTexels,
    targets: ViewWeatherTargets,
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
        KeptTargets,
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

/// The GPU form of one view's weather. Keep in step with `struct Weather` in
/// `home_weather.wesl`, which the upsample imports.
#[derive(ShaderType)]
struct WeatherUniform {
    view_from_clip: Mat4,
    world_from_view: Mat4,
    /// The city root in world space, and the presentation time in seconds.
    origin_time: Vec4,
    /// Sun share, ambient share, and night share; the fourth is unused.
    light: Vec4,
    /// As `light`, for the workshop steam.
    steam_light: Vec4,
    /// The colour the sky gives white mist, of luminance 1, and how much the hour is dusk.
    evening: Vec4,
    /// Low-resolution width and height, the downscale, and 1 for an orthographic camera.
    low_res: Vec4,
    /// Primary steps of the bank, the mist, the ring and the shell.
    steps: UVec4,
    /// Sun steps of each shadow march; the rest unused.
    sun_steps: UVec4,
    /// The guard's weights of the bank, the mist, the ring and the shell.
    layer_weights: Vec4,
    /// The workshop vents; none while the steam is not wanted.
    steam: SteamUniform,
}

impl WeatherUniform {
    #[cfg(test)]
    const FIELDS: [&'static str; 11] = [
        "view_from_clip",
        "world_from_view",
        "origin_time",
        "light",
        "steam_light",
        "evening",
        "low_res",
        "steps",
        "sun_steps",
        "layer_weights",
        "steam",
    ];

    fn new(
        view: &ExtractedView,
        camera: &ExtractedCamera,
        weather: &ExtractedWeather,
        low_res: UVec2,
    ) -> Self {
        let budget = weather.clouds.map(|(_, budget)| budget).unwrap_or_default();
        // Bevy's rule: an orthographic projection has 1 in its last cell.
        let orthographic = view.clip_from_view.w_axis.w == 1.0;
        Self {
            view_from_clip: view.clip_from_view.inverse(),
            world_from_view: view.world_from_view.to_matrix(),
            origin_time: weather.origin.extend(weather.time_s),
            light: weather.light,
            steam_light: weather.steam_light,
            evening: weather.evening,
            low_res: Vec4::new(
                low_res.x as f32,
                low_res.y as f32,
                weather.downscale as f32,
                f32::from(u8::from(orthographic)),
            ),
            steps: UVec4::new(
                budget.bank_steps,
                budget.mist_steps,
                budget.ring_steps,
                budget.shell_steps,
            ),
            sun_steps: UVec4::new(budget.sun_steps, 0, 0, 0),
            layer_weights: weather.weights.as_vec4(),
            steam: steam_for(
                weather.steam,
                ViewPicture::of(view.target_format, camera),
                *view.world_from_view.forward(),
            ),
        }
    }
}

/// The vents the march reads for a view that draws into `picture` and looks along `forward`: none
/// while the steam is not wanted.
fn steam_for(march: Option<SteamMarch>, picture: ViewPicture, forward: Vec3) -> SteamUniform {
    // A view that cannot blend linearly is refused its draw, so either target serves it.
    let target = CompositeTarget::of(picture).unwrap_or(CompositeTarget::Hdr);
    march
        .map(|march| march.uniform.for_view(forward, target))
        .unwrap_or_default()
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
    /// The upsample's with the steam's own target.
    upsample_apart: BindGroupLayoutDescriptor,
}

impl WeatherLayouts {
    fn new(samples: DepthSamples) -> Self {
        let depth = match samples {
            DepthSamples::Single => texture_depth_2d(),
            DepthSamples::Multi => texture_depth_2d_multisampled(),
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
        let marched = || texture_2d(TextureSampleType::Float { filterable: false });
        let upsample = BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (uniform, depth, marched(), marched()),
        );
        let upsample_apart = BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (uniform, depth, marched(), marched(), marched(), marched()),
        );
        Self {
            march: BindGroupLayoutDescriptor::new("home_weather_march", &march),
            upsample: BindGroupLayoutDescriptor::new("home_weather_upsample", &upsample),
            upsample_apart: BindGroupLayoutDescriptor::new(
                "home_weather_upsample_apart",
                &upsample_apart,
            ),
        }
    }

    fn upsample(&self, steam: SteamTexels) -> &BindGroupLayoutDescriptor {
        match steam {
            SteamTexels::Shared => &self.upsample,
            SteamTexels::Apart => &self.upsample_apart,
        }
    }
}

#[derive(Resource)]
struct WeatherPipelines {
    single: WeatherLayouts,
    multi: WeatherLayouts,
    fullscreen: FullscreenShader,
    march_shader: Handle<Shader>,
    sea_shader: Handle<Shader>,
    upsample_shader: Handle<Shader>,
    /// Group 1 of both passes at Ultra.
    sea: BindGroupLayoutDescriptor,
}

impl WeatherPipelines {
    fn layouts(&self, samples: DepthSamples) -> &WeatherLayouts {
        match samples {
            DepthSamples::Single => &self.single,
            DepthSamples::Multi => &self.multi,
        }
    }

    fn fragment(
        &self,
        shader: &Handle<Shader>,
        entry: &'static str,
        samples: DepthSamples,
        steam: SteamTexels,
        world: CloudWorld,
    ) -> FragmentState {
        FragmentState {
            shader: shader.clone(),
            shader_defs: [
                samples.shader_defs(),
                steam.shader_defs(),
                world.shader_defs(),
            ]
            .concat(),
            entry_point: Some(entry.into()),
            ..default()
        }
    }

    /// The shader that marches `world`, and its entry point.
    fn march(&self, world: CloudWorld) -> (&Handle<Shader>, &'static str) {
        match world {
            CloudWorld::Layers => (&self.march_shader, "march"),
            CloudWorld::Sea => (&self.sea_shader, "march_sea"),
        }
    }

    /// The bind groups of a pass whose own is `pass`.
    fn groups(
        &self,
        pass: &BindGroupLayoutDescriptor,
        world: CloudWorld,
    ) -> Vec<BindGroupLayoutDescriptor> {
        match world {
            CloudWorld::Layers => vec![pass.clone()],
            CloudWorld::Sea => vec![pass.clone(), self.sea.clone()],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum WeatherPipelineKey {
    March {
        samples: DepthSamples,
        steam: SteamTexels,
        world: CloudWorld,
    },
    /// All the steam into targets of its own, beside clouds of which some are kept.
    SteamAlone { samples: DepthSamples },
    Upsample {
        samples: DepthSamples,
        steam: SteamTexels,
        world: CloudWorld,
        target_format: TextureFormat,
    },
}

/// A march target of `format`: every texel that is marched replaces what stood there.
fn march_target(format: TextureFormat) -> Option<ColorTargetState> {
    Some(ColorTargetState {
        format,
        blend: None,
        write_mask: ColorWrites::ALL,
    })
}

impl SpecializedRenderPipeline for WeatherPipelines {
    type Key = WeatherPipelineKey;

    fn specialize(&self, key: Self::Key) -> RenderPipelineDescriptor {
        let (label, layout, fragment) = match key {
            WeatherPipelineKey::March {
                samples,
                steam,
                world,
            } => {
                let mut targets = vec![
                    march_target(RADIANCE_FORMAT),
                    march_target(MARCH_DEPTH_FORMAT),
                ];
                if steam == SteamTexels::Apart {
                    targets.push(march_target(RADIANCE_FORMAT));
                }
                let (shader, entry) = self.march(world);
                (
                    "home_weather_march",
                    self.groups(&self.layouts(samples).march, world),
                    FragmentState {
                        targets,
                        ..self.fragment(shader, entry, samples, steam, world)
                    },
                )
            }
            WeatherPipelineKey::SteamAlone { samples } => {
                let world = CloudWorld::Layers;
                let mut fragment = self.fragment(
                    &self.march_shader,
                    "march_steam_alone",
                    samples,
                    SteamTexels::Apart,
                    world,
                );
                fragment.shader_defs.push(BY_PLACE.into());
                fragment.targets = vec![
                    march_target(RADIANCE_FORMAT),
                    march_target(MARCH_DEPTH_FORMAT),
                ];
                (
                    "home_weather_steam_alone",
                    self.groups(&self.layouts(samples).march, world),
                    fragment,
                )
            }
            WeatherPipelineKey::Upsample {
                samples,
                steam,
                world,
                target_format,
            } => (
                "home_weather_upsample",
                self.groups(self.layouts(samples).upsample(steam), world),
                FragmentState {
                    targets: vec![Some(ColorTargetState {
                        format: target_format,
                        blend: Some(COMPOSITE),
                        write_mask: ColorWrites::ALL,
                    })],
                    ..self.fragment(&self.upsample_shader, "upsample", samples, steam, world)
                },
            ),
        };
        RenderPipelineDescriptor {
            label: Some(label.into()),
            layout,
            vertex: self.fullscreen.to_vertex_state(),
            fragment: Some(fragment),
            ..default()
        }
    }
}

fn add_render(app: &mut App) {
    app.add_plugins(ExtractComponentPlugin::<HomeWeather>::default());
    sea::add_render(app);
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render_app
        // The walk makes the main world's. A start that offers no walk (`Flags::offers_walk`, as
        // `--rock-city`) hands none over, and the draws ask for it in every picture.
        .init_resource::<LookOut>()
        .init_gpu_resource::<SpecializedRenderPipelines<WeatherPipelines>>()
        .init_gpu_resource::<WeatherUniformBuffer>()
        .init_resource::<SeaInFrame>()
        .add_systems(ExtractSchedule, report_the_sea)
        .add_systems(RenderStartup, init_weather_pipelines)
        .add_systems(
            Render,
            (
                // The first decides whether the sea is in the frame that the others prepare.
                (
                    prepare_weather_pipelines,
                    (prepare_weather_uniforms, prepare_weather_targets),
                )
                    .chain()
                    .in_set(RenderSystems::PrepareResources),
                watch_the_weather.in_set(RenderSystems::PrepareBindGroups),
            ),
        )
        .add_systems(
            Core3d,
            draw_home_weather
                .after(Core3dSystems::MainPass)
                .before(Core3dSystems::EarlyPostProcess),
        );
    app.add_plugins(ExtractResourcePlugin::<LookOut>::default());
}

/// What becomes of the cloud sea in the frame under way in the render world.
#[derive(Resource, Default)]
struct SeaInFrame(SeaFate);

/// Tells the main world what became of the cloud sea in the last frame, now finished, and starts
/// anew: the next one may have no view that draws at all.
fn report_the_sea(mut main: ResMut<MainWorld>, mut in_frame: ResMut<SeaInFrame>) {
    let fate = std::mem::take(&mut in_frame.0);
    main.resource_mut::<HeldSea>().hear_of(fate);
}

fn init_weather_pipelines(
    mut commands: Commands,
    fullscreen: Res<FullscreenShader>,
    server: Res<AssetServer>,
) {
    commands.insert_resource(WeatherPipelines {
        single: WeatherLayouts::new(DepthSamples::Single),
        multi: WeatherLayouts::new(DepthSamples::Multi),
        fullscreen: fullscreen.clone(),
        march_shader: server.load(MARCH_SHADER),
        sea_shader: server.load(SEA_SHADER),
        upsample_shader: server.load(UPSAMPLE_SHADER),
        sea: sea::bind_group_layout(),
    });
}

type WeatherToSpecialize<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static ExtractedView,
        &'static Msaa,
        &'static mut ExtractedWeather,
        Option<&'static CloudSea>,
    ),
>;

/// Finds each view's pipelines. A sea that cannot draw yet leaves the frame to the steam: its own
/// pipelines are asked for all the same, so that they compile while the maps load.
fn prepare_weather_pipelines(
    mut commands: Commands,
    cache: Res<PipelineCache>,
    mut specialized: ResMut<SpecializedRenderPipelines<WeatherPipelines>>,
    pipelines: Res<WeatherPipelines>,
    images: Res<RenderAssets<GpuImage>>,
    mut in_frame: ResMut<SeaInFrame>,
    mut views: WeatherToSpecialize,
) {
    for (entity, view, msaa, mut weather, sea) in &mut views {
        let samples = DepthSamples::of(msaa);
        let mut pipelines_of = |weather: &ExtractedWeather| {
            let steam = SteamTexels::of(weather);
            let world = CloudWorld::of(weather);
            let march = WeatherPipelineKey::March {
                samples,
                steam,
                world,
            };
            let steam_alone = (world == CloudWorld::Sea && steam == SteamTexels::Apart)
                .then_some(WeatherPipelineKey::SteamAlone { samples });
            let upsample = WeatherPipelineKey::Upsample {
                samples,
                steam,
                world,
                target_format: view.target_format,
            };
            ViewWeatherPipelines {
                march: specialized.specialize(&cache, &pipelines, march),
                steam_alone: steam_alone.map(|key| specialized.specialize(&cache, &pipelines, key)),
                upsample: specialized.specialize(&cache, &pipelines, upsample),
                samples,
            }
        };
        let mut chosen = pipelines_of(&weather);
        if CloudWorld::of(&weather) == CloudWorld::Sea {
            if chosen.cannot_be_made(&cache) {
                in_frame.0 = SeaFate::Failed;
            }
            let sea_is_ready =
                sea.is_some_and(|sea| sea.is_on_the_gpu(&images)) && chosen.are_compiled(&cache);
            if !sea_is_ready {
                weather.leave_the_sea_out();
                chosen = pipelines_of(&weather);
            }
        }
        commands.entity(entity).insert(chosen);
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
        let low_res = low_res_size(full, weather.downscale);
        let offset = writer.write(&WeatherUniform::new(view, camera, weather, low_res));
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

type ViewsToFill<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static ExtractedCamera,
        &'static ExtractedWeather,
        Option<&'static KeptTargets>,
    ),
>;

/// A view's own targets, which Bevy's cache could hand to another.
fn kept_targets(device: &RenderDevice, size: UVec2, steam: SteamTexels) -> ViewWeatherTargets {
    let own = |label, format| {
        let texture = device.create_texture(&low_res_target(label, size, format));
        let default_view = texture.create_view(&TextureViewDescriptor::default());
        CachedTexture {
            texture,
            default_view,
        }
    };
    ViewWeatherTargets {
        radiance: own("home_weather_kept_radiance", RADIANCE_FORMAT),
        depth: own("home_weather_kept_depth", MARCH_DEPTH_FORMAT),
        steam: (steam == SteamTexels::Apart)
            .then(|| own("home_weather_kept_steam", RADIANCE_FORMAT)),
        steam_depth: (steam == SteamTexels::Apart)
            .then(|| own("home_weather_kept_steam_depth", MARCH_DEPTH_FORMAT)),
    }
}

fn prepare_weather_targets(
    mut commands: Commands,
    mut textures: ResMut<TextureCache>,
    device: Res<RenderDevice>,
    views: ViewsToFill,
) {
    for (entity, camera, weather, kept) in &views {
        let Some(full) = camera.physical_viewport_size else {
            continue;
        };
        if weather.draws_nothing() {
            commands
                .entity(entity)
                .remove::<(ViewWeatherTargets, KeptTargets)>();
            continue;
        }
        let size = low_res_size(full, weather.downscale);
        if CloudWorld::of(weather) == CloudWorld::Sea {
            let steam_texels = SteamTexels::of(weather);
            let kept = kept
                .filter(|kept| kept.size == size && kept.steam_texels == steam_texels)
                .cloned()
                .unwrap_or_else(|| KeptTargets {
                    size,
                    steam_texels,
                    targets: kept_targets(&device, 2 * block_size(size), steam_texels),
                });
            commands.entity(entity).insert((kept.targets.clone(), kept));
            continue;
        }
        let radiance = low_res_target("home_weather_radiance", size, RADIANCE_FORMAT);
        let depth = low_res_target("home_weather_depth", size, MARCH_DEPTH_FORMAT);
        let steam = (SteamTexels::of(weather) == SteamTexels::Apart).then(|| {
            let descriptor = low_res_target("home_weather_steam", size, RADIANCE_FORMAT);
            textures.get(&device, descriptor)
        });
        commands
            .entity(entity)
            .remove::<KeptTargets>()
            .insert(ViewWeatherTargets {
                radiance: textures.get(&device, radiance),
                depth: textures.get(&device, depth),
                steam,
                steam_depth: None,
            });
    }
}

/// What a view draws into. The two are apart: TAA's picture has 16 bits a colour and may still
/// not be tonemapped.
#[derive(Clone, Copy, Debug)]
struct ViewPicture {
    format: TextureFormat,
    /// Whether Bevy tonemaps the finished picture, which the camera's `hdr` says.
    tonemapped_afterwards: bool,
}

impl ViewPicture {
    fn of(format: TextureFormat, camera: &ExtractedCamera) -> Self {
        Self {
            format,
            tonemapped_afterwards: camera.hdr,
        }
    }
}

/// What the composite blends into. Both blend in linear light.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CompositeTarget {
    /// The picture of a camera with `Hdr`, tonemapped afterwards.
    Hdr,
    /// A picture nothing tonemaps, so it takes display colour: the sRGB one, or TAA's 16 bits.
    Display,
}

impl CompositeTarget {
    /// The kind of `picture`; none where blending would not be linear.
    fn of(picture: ViewPicture) -> Option<Self> {
        let linear = picture.format == HDR_FORMAT || picture.format.is_srgb();
        linear.then_some(if picture.tonemapped_afterwards {
            Self::Hdr
        } else {
            Self::Display
        })
    }

    /// Why a view that draws into `picture` cannot take the composite, with or without the
    /// clouds in it.
    fn refusal(picture: ViewPicture, clouds: bool) -> Option<NoDraw> {
        match Self::of(picture) {
            None => Some(NoDraw::NoLinearTarget),
            Some(Self::Display) if clouds => Some(NoDraw::NotHdr),
            Some(Self::Display | Self::Hdr) => None,
        }
    }
}

/// What a view needs before the pass can draw on it.
#[derive(Clone, Copy, Debug)]
struct ViewReadiness {
    picture: ViewPicture,
    clouds: bool,
    depth_prepass: bool,
    billows_resident: bool,
    /// A pipeline of Ultra's sea cannot be made. That keeps its clouds alone from drawing.
    sea_failed: bool,
    /// Ultra waits for its maps. That keeps its clouds alone from drawing.
    sea_missing: bool,
    /// The loading cover hides the view.
    covered: bool,
}

impl ViewReadiness {
    /// What keeps the pass, or its sea, from drawing, in the order the draw checks it; none when
    /// everything draws, or under the loading cover, where whatever is missing may still come.
    fn blocker(self) -> Option<NoDraw> {
        if self.covered {
            None
        } else if let Some(refusal) = CompositeTarget::refusal(self.picture, self.clouds) {
            Some(refusal)
        } else if !self.depth_prepass {
            Some(NoDraw::NoDepthPrepass)
        } else if !self.billows_resident {
            Some(NoDraw::BillowsNotResident)
        } else if self.sea_failed {
            Some(NoDraw::SeaPipelineFailed)
        } else if self.sea_missing {
            Some(NoDraw::SeaNotResident)
        } else {
            None
        }
    }
}

/// The render world's watch over one visit: since when the pass has been blocked, and what it
/// has warned about.
#[derive(Default)]
struct DrawWatch {
    visit: u32,
    blocked_since: Option<Instant>,
    warned: Vec<NoDraw>,
}

impl DrawWatch {
    /// The blocker of the frame at `now`. Returns the reason to warn about once the pass has been
    /// blocked for [`GRACE`] without a drawn frame, at most once a visit for each reason.
    fn observe(&mut self, visit: u32, blocker: Option<NoDraw>, now: Instant) -> Option<NoDraw> {
        if visit != self.visit {
            *self = Self {
                visit,
                ..Self::default()
            };
        }
        let Some(reason) = blocker else {
            self.blocked_since = None;
            return None;
        };
        let since = *self.blocked_since.get_or_insert(now);
        if now.duration_since(since) < GRACE || self.warned.contains(&reason) {
            return None;
        }
        self.warned.push(reason);
        Some(reason)
    }
}

/// The last visit whose first drawn frame the render world logged.
#[derive(Default)]
struct FirstDrawn {
    visit: Option<u32>,
}

impl FirstDrawn {
    /// Whether this is the first drawn frame of `visit`.
    fn first_of(&mut self, visit: u32) -> bool {
        let first = self.visit != Some(visit);
        self.visit = Some(visit);
        first
    }
}

type WatchedViews<'w, 's> = Query<
    'w,
    's,
    (
        &'static ExtractedView,
        &'static ExtractedCamera,
        &'static ExtractedWeather,
        Option<&'static ViewPrepassTextures>,
        Has<SeaBindGroup>,
    ),
>;

/// Warns once a visit when a view asks for the weather but the pass, or its sea of clouds, cannot
/// draw on it: the draw itself sees no view without a prepass, and returns quietly on the others.
fn watch_the_weather(
    views: WatchedViews,
    images: Res<RenderAssets<GpuImage>>,
    in_frame: Res<SeaInFrame>,
    mut watch: Local<DrawWatch>,
) {
    for (view, camera, weather, prepass, has_sea) in &views {
        // The waterfall says itself what it lacks.
        if weather.draws_nothing() && !weather.sea_waits {
            continue;
        }
        let readiness = ViewReadiness {
            picture: ViewPicture::of(view.target_format, camera),
            clouds: weather.clouds.is_some(),
            depth_prepass: prepass.is_some_and(|prepass| prepass.depth_only_view().is_some()),
            billows_resident: weather.billows.is_some_and(|id| images.get(id).is_some()),
            sea_failed: in_frame.0 == SeaFate::Failed,
            sea_missing: weather.sea_waits && !has_sea,
            covered: weather.covered,
        };
        if let Some(reason) = watch.observe(weather.visit, readiness.blocker(), Instant::now()) {
            let kept_back = weather.kept_back_by(reason);
            warn!("Home weather: {kept_back} cannot draw: {reason}");
        }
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

/// The scene the upsample blends over, or a target the march renews in part.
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
        &'static ExtractedCamera,
        &'static ViewTarget,
        &'static ViewPrepassTextures,
        &'static ExtractedWeather,
        &'static ViewWeatherPipelines,
        &'static ViewWeatherTargets,
        &'static ViewWeatherUniform,
        Option<(&'static CloudSea, &'static SeaBindGroup)>,
        &'static ExtractedView,
    ),
>;

/// What the passes of one view's frame bind.
struct WeatherFrame<'a> {
    cache: &'a PipelineCache,
    layouts: &'a WeatherLayouts,
    uniform: BindingResource<'a>,
    uniform_offset: u32,
    depth: &'a TextureView,
    targets: &'a ViewWeatherTargets,
    /// Only for [`CloudWorld::Sea`].
    sea: Option<&'a BindGroup>,
}

/// The march into the low-resolution targets, beside kept clouds the steam alone, then the depth-aware upsample into the view's target.
/// A frame that cannot draw returns here; [`watch_the_weather`] reports one that stays so.
fn draw_home_weather(
    view: WeatherView,
    cache: Res<PipelineCache>,
    pipelines: Res<WeatherPipelines>,
    uniforms: Res<WeatherUniformBuffer>,
    images: Res<RenderAssets<GpuImage>>,
    mut frames: DrawnFrames,
    mut ctx: RenderContext,
) {
    let (camera, target, prepass, weather, view_pipelines, targets, uniform, sea, view) =
        view.into_inner();
    if weather.draws_nothing() {
        return;
    }
    let clouds = weather.clouds.is_some();
    let picture = ViewPicture::of(target.main_texture_format(), camera);
    if CompositeTarget::refusal(picture, clouds).is_some() {
        return;
    }
    let parts = || {
        Some((
            cache.get_render_pipeline(view_pipelines.march)?,
            cache.get_render_pipeline(view_pipelines.upsample)?,
            prepass.depth_only_view()?,
            uniforms.binding()?,
            weather.billows.and_then(|id| images.get(id))?,
            match CloudWorld::of(weather) {
                CloudWorld::Layers => None,
                CloudWorld::Sea => Some(sea?),
            },
            match view_pipelines.steam_alone {
                None => None,
                Some(id) => Some(cache.get_render_pipeline(id)?),
            },
        ))
    };
    let of_the_sea = match (CloudWorld::of(weather), sea, camera.physical_viewport_size) {
        (CloudWorld::Sea, Some((sea, _)), Some(full)) => Some(Picture {
            number: frames.count(),
            kept_in: targets.radiance.texture.id(),
            full,
            world_from_view: view.world_from_view.to_matrix(),
            clip_from_view: view.clip_from_view,
            moment: sea.moment(),
        }),
        _ => None,
    };
    let clip_from_root = unjittered_clip_from_root(view, weather.origin);
    let size = view.viewport.zw();
    let Some(((march, upsample, depth, binding, billows, sea, steam_alone), renewed)) = frames
        .plan_the_march_or_let_the_sea_stand(parts(), weather, clip_from_root, size, of_the_sea)
    else {
        return;
    };
    let frame = WeatherFrame {
        cache: &cache,
        layouts: pipelines.layouts(view_pipelines.samples),
        uniform: binding,
        uniform_offset: uniform.offset,
        depth,
        targets,
        sea: sea.map(|(_, group)| &group.0),
    };

    let diagnostics = ctx.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    let time_span = diagnostics.time_span(ctx.command_encoder(), "home_weather");
    record_march(&mut ctx, &frame, march, billows, renewed);
    if let (Renewed::Places(_), Some(pipeline)) = (renewed, steam_alone) {
        record_steam_alone(&mut ctx, &frame, pipeline, billows);
    }
    record_upsample(&mut ctx, &frame, upsample, target, renewed);
    time_span.end(ctx.command_encoder());

    frames.note(weather);
}

/// Which pictures the draw records, and what it says of them: whether the cloud sea stands in this
/// one, and in the log each visit's first with clouds and first with steam.
#[derive(SystemParam)]
struct DrawnFrames<'w, 's> {
    sea: ResMut<'w, SeaInFrame>,
    look_out: Res<'w, LookOut>,
    first_clouds: Local<'s, FirstDrawn>,
    first_steam: Local<'s, FirstDrawn>,
    round: Local<'s, Round>,
    count: Option<Res<'w, FrameCount>>,
}

impl DrawnFrames<'_, '_> {
    /// The game's number of this picture. Without a count every picture is the first, and is renewed whole.
    fn count(&self) -> u32 {
        self.count.as_ref().map_or(0, |count| count.0)
    }

    /// What to record of a picture: its `parts` and which rays the march renews in it. Nothing
    /// while a part is missing, and nothing for a view that can show nothing of the outside. Such a
    /// picture is left out on purpose and the sea still stands in it, or the painted sky would come
    /// back behind clouds that are only not looked at.
    ///
    /// `of_the_sea` is the picture as the round knows it. The round is turned last, so only by a
    /// picture that is marched: the first after some left out does not follow the last it saw.
    fn plan_the_march_or_let_the_sea_stand<Parts>(
        &mut self,
        parts: Option<Parts>,
        weather: &ExtractedWeather,
        clip_from_root: Mat4,
        size: UVec2,
        of_the_sea: Option<Picture>,
    ) -> Option<(Parts, Renewed)> {
        let parts = parts?;
        if !self.look_out.shows_the_outside(clip_from_root, size) {
            self.let_the_sea_stand(weather);
            return None;
        }
        let renewed = of_the_sea.map_or(Renewed::All, |picture| self.round.turn(picture));
        Some((parts, renewed))
    }

    fn let_the_sea_stand(&mut self, weather: &ExtractedWeather) {
        if CloudWorld::of(weather) == CloudWorld::Sea {
            self.sea.0 = SeaFate::Drawn;
        }
    }

    fn note(&mut self, weather: &ExtractedWeather) {
        self.let_the_sea_stand(weather);
        // The walks read the clock from these lines: a later visit must start later on it.
        if let Some((quality, _)) = weather.clouds
            && self.first_clouds.first_of(weather.visit)
        {
            info!(
                "Home weather: first frame drawn quality={quality:?} clock={:.2}s",
                weather.time_s
            );
        }
        let Some(march) = weather.steam else {
            return;
        };
        if self.first_steam.first_of(weather.visit) {
            info!(
                "Home steam: on quality={:?} vents={} clock={:.2}s",
                march.quality,
                march.vent_count(),
                weather.time_s
            );
        }
    }
}

fn march_group(ctx: &RenderContext, frame: &WeatherFrame, billows: &GpuImage) -> BindGroup {
    ctx.render_device().create_bind_group(
        "home_weather_march",
        &frame.cache.get_bind_group_layout(&frame.layouts.march),
        &BindGroupEntries::sequential((
            frame.uniform.clone(),
            frame.depth,
            &billows.texture_view,
            &billows.sampler,
        )),
    )
}

/// The march, from the depth prepass and the billows: every texel of the low-resolution targets,
/// or only the blocks of the `renewed` places, which leave the others as they are.
fn record_march(
    ctx: &mut RenderContext,
    frame: &WeatherFrame,
    pipeline: &RenderPipeline,
    billows: &GpuImage,
    renewed: Renewed,
) {
    let group = march_group(ctx, frame, billows);
    let attachment = match renewed {
        Renewed::All => cleared_attachment,
        Renewed::Places(_) => loaded_attachment,
    };
    let mut attachments = vec![
        attachment(&frame.targets.radiance.default_view),
        attachment(&frame.targets.depth.default_view),
    ];
    if let Some(steam) = &frame.targets.steam {
        attachments.push(attachment(&steam.default_view));
    }
    let mut pass = ctx
        .command_encoder()
        .begin_render_pass(&RenderPassDescriptor {
            label: Some("home_weather_march"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &group, &[frame.uniform_offset]);
    if let Some(sea) = frame.sea {
        pass.set_bind_group(1, sea, &[]);
    }
    let Renewed::Places(places) = renewed else {
        pass.draw(0..3, 0..1);
        return;
    };
    let atlas = &frame.targets.radiance.texture;
    let block = UVec2::new(atlas.width(), atlas.height()) / 2;
    for &place in places {
        let first = place * block;
        pass.set_scissor_rect(first.x, first.y, block.x, block.y);
        pass.draw(0..3, 0..1);
    }
}

/// All the steam, for it rises too fast to be kept.
fn record_steam_alone(
    ctx: &mut RenderContext,
    frame: &WeatherFrame,
    pipeline: &RenderPipeline,
    billows: &GpuImage,
) {
    let (Some(steam), Some(depth)) = (&frame.targets.steam, &frame.targets.steam_depth) else {
        error_once!("Home weather: the steam beside kept clouds has no targets; it stands still");
        return;
    };
    let group = march_group(ctx, frame, billows);
    let mut pass = ctx
        .command_encoder()
        .begin_render_pass(&RenderPassDescriptor {
            label: Some("home_weather_steam_alone"),
            color_attachments: &[
                cleared_attachment(&steam.default_view),
                cleared_attachment(&depth.default_view),
            ],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &group, &[frame.uniform_offset]);
    pass.draw(0..3, 0..1);
}

/// The upsample: every full-resolution pixel of the view, blended over the scene.
fn record_upsample(
    ctx: &mut RenderContext,
    frame: &WeatherFrame,
    pipeline: &RenderPipeline,
    target: &ViewTarget,
    renewed: Renewed,
) {
    let entries = DynamicBindGroupEntries::sequential((
        frame.uniform.clone(),
        frame.depth,
        &frame.targets.radiance.default_view,
        &frame.targets.depth.default_view,
    ));
    // A whole march has written the steam and the clouds to one depth.
    let steam_depth = match (renewed, &frame.targets.steam_depth) {
        (Renewed::Places(_), Some(own)) => own,
        _ => &frame.targets.depth,
    };
    let (steam, entries) = match &frame.targets.steam {
        None => (SteamTexels::Shared, entries),
        Some(steam) => (
            SteamTexels::Apart,
            entries.extend_sequential((&steam.default_view, &steam_depth.default_view)),
        ),
    };
    let group = ctx.render_device().create_bind_group(
        "home_weather_upsample",
        &frame
            .cache
            .get_bind_group_layout(frame.layouts.upsample(steam)),
        &entries,
    );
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
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &group, &[frame.uniform_offset]);
    if let Some(sea) = frame.sea {
        pass.set_bind_group(1, sea, &[]);
    }
    pass.draw(0..3, 0..1);
}

/// The shaders' reach, distance colour and upsample rules in Rust, for the tests. Each function
/// mirrors the WESL function of the same name (`home_weather.wesl`, `home_weather_upsample.wesl`),
/// and `the_shaders_keep_the_rust_constants` keeps the constants equal both ways. A change on one
/// side belongs on the other.
#[cfg(test)]
mod shader_mirror {
    use std::ops::Range;

    use bevy::prelude::*;

    use super::{
        BANK_TOP_M, LayerWeights, RIM_RADIUS_M, SHELL_CENTRE, SHELL_CENTRE_Y_M,
        SHELL_INNER_RADIUS_M, smoothstep,
    };

    pub(super) const NO_SURFACE: f32 = 1.0e7;
    pub(super) const WALKWAY_TOP_M: f32 = 45.0;
    pub(super) const BANK_FLOOR_M: f32 = -198.0;
    const BANK_FADE_START_M: f32 = 800.0;
    const BANK_REACH_M: f32 = 1_500.0;
    const BANK_WARM_LEAST: f32 = 0.055;
    const BANK_WARM_SPAN: f32 = 0.84;
    const BANK_WARM_START_M: f32 = 205.0;
    const BANK_WARM_END_M: f32 = 790.0;
    const BANK_AERIAL_START_M: f32 = 575.0;
    const BANK_AERIAL_END_M: f32 = 1_750.0;
    pub(super) const MIST_TOP_M: f32 = 285.0;
    const MIST_FADE_START_M: f32 = 312.0;
    const MIST_FADE_END_M: f32 = 560.0;
    const MIST_REACH_M: f32 = 770.0;
    const RING_FLOOR_M: f32 = -195.0;
    pub(super) const RING_TOP_M: f32 = 395.0;
    const RING_FADE_START_M: f32 = 2_130.0;
    const RING_REACH_M: f32 = 2_600.0;
    pub(super) const RING_AERIAL_MOST: f32 = 0.38;
    pub(super) const RING_AERIAL_START_M: f32 = 520.0;
    pub(super) const RING_AERIAL_END_M: f32 = 2_480.0;
    const SHELL_OUTER_RADIUS_M: f32 = 2_820.0;
    const SHELL_HORIZON_LOW: f32 = -0.15;
    const SHELL_HORIZON_HIGH: f32 = 0.025;
    const MIN_FALL: f32 = 0.00001;
    const MIN_SLOPE: f32 = 0.001;
    // The shadow marches' reach and growth. The mirror marches no shadows; they are listed so the
    // guard pins every constant of the march.
    const BANK_SHADOW_REACH_M: f32 = 88.5;
    const RING_SHADOW_REACH_M: f32 = 414.9;
    const SHELL_SHADOW_REACH_M: f32 = 432.6;
    const SHADOW_GROWTH: f32 = 1.65;
    const SHELL_SHADOW_GROWTH: f32 = 1.68;
    const DEPTH_SHARPNESS: f32 = 24.0;
    const LEAST_WEIGHT: f32 = 1.0e-4;
    const FRONT_GAP_BOUND: f32 = 0.1;
    const FARTHER_LEAST_WEIGHT: f32 = 2.0;

    /// Every `const NAME: f32` of the march shader, with its Rust value.
    pub(super) const MARCH_CONSTANTS: [(&str, f32); 36] = [
        ("NO_SURFACE", NO_SURFACE),
        ("WALKWAY_TOP_M", WALKWAY_TOP_M),
        ("BANK_TOP_M", BANK_TOP_M),
        ("BANK_FLOOR_M", BANK_FLOOR_M),
        ("BANK_FADE_START_M", BANK_FADE_START_M),
        ("BANK_REACH_M", BANK_REACH_M),
        ("BANK_WARM_LEAST", BANK_WARM_LEAST),
        ("BANK_WARM_SPAN", BANK_WARM_SPAN),
        ("BANK_WARM_START_M", BANK_WARM_START_M),
        ("BANK_WARM_END_M", BANK_WARM_END_M),
        ("BANK_AERIAL_START_M", BANK_AERIAL_START_M),
        ("BANK_AERIAL_END_M", BANK_AERIAL_END_M),
        ("MIST_TOP_M", MIST_TOP_M),
        ("MIST_FADE_START_M", MIST_FADE_START_M),
        ("MIST_FADE_END_M", MIST_FADE_END_M),
        ("MIST_REACH_M", MIST_REACH_M),
        ("RIM_RADIUS_M", RIM_RADIUS_M),
        ("RING_FLOOR_M", RING_FLOOR_M),
        ("RING_TOP_M", RING_TOP_M),
        ("RING_FADE_START_M", RING_FADE_START_M),
        ("RING_REACH_M", RING_REACH_M),
        ("RING_AERIAL_MOST", RING_AERIAL_MOST),
        ("RING_AERIAL_START_M", RING_AERIAL_START_M),
        ("RING_AERIAL_END_M", RING_AERIAL_END_M),
        ("SHELL_CENTRE_Y_M", SHELL_CENTRE_Y_M),
        ("SHELL_INNER_RADIUS_M", SHELL_INNER_RADIUS_M),
        ("SHELL_OUTER_RADIUS_M", SHELL_OUTER_RADIUS_M),
        ("SHELL_HORIZON_LOW", SHELL_HORIZON_LOW),
        ("SHELL_HORIZON_HIGH", SHELL_HORIZON_HIGH),
        ("MIN_FALL", MIN_FALL),
        ("MIN_SLOPE", MIN_SLOPE),
        ("BANK_SHADOW_REACH_M", BANK_SHADOW_REACH_M),
        ("RING_SHADOW_REACH_M", RING_SHADOW_REACH_M),
        ("SHELL_SHADOW_REACH_M", SHELL_SHADOW_REACH_M),
        ("SHADOW_GROWTH", SHADOW_GROWTH),
        ("SHELL_SHADOW_GROWTH", SHELL_SHADOW_GROWTH),
    ];

    /// Every `const NAME: f32` of the upsample shader, with its Rust value.
    pub(super) const UPSAMPLE_CONSTANTS: [(&str, f32); 4] = [
        ("DEPTH_SHARPNESS", DEPTH_SHARPNESS),
        ("LEAST_WEIGHT", LEAST_WEIGHT),
        ("FRONT_GAP_BOUND", FRONT_GAP_BOUND),
        ("FARTHER_LEAST_WEIGHT", FARTHER_LEAST_WEIGHT),
    ];

    /// The stretch of a ray, in metres from the eye, from `first` to `last` where a layer can
    /// add weather; none when it is empty (the shader's `spans`).
    fn span(first: f32, last: f32) -> Option<Range<f32>> {
        (first < last).then_some(first..last)
    }

    /// `scene_entry`: how far the ray runs above `ceiling` before it comes down to it. A layer's
    /// fades and reach count from there. None when the ray stays above it (the shader's
    /// `NO_SURFACE`).
    pub(super) fn scene_entry(eye_y: f32, direction_y: f32, ceiling: f32) -> Option<f32> {
        if eye_y <= ceiling {
            return Some(0.0);
        }
        if direction_y >= 0.0 {
            return None;
        }
        Some((eye_y - ceiling) / -direction_y)
    }

    /// `bank_reach`.
    fn bank_reach(eye: Vec3, direction: Vec3, end: f32) -> Option<Range<f32>> {
        if direction.y >= 0.0 {
            return None;
        }
        let fall = (-direction.y).max(MIN_FALL);
        let entry = scene_entry(eye.y, direction.y, WALKWAY_TOP_M)?;
        let first = ((eye.y - BANK_TOP_M) / fall).max(0.0);
        let last = end.min(((eye.y - BANK_FLOOR_M) / fall).min(entry + BANK_REACH_M));
        span(first, last)
    }

    /// `bank_colour_by_distance`: the warm factor (x) and the aerial mix (y).
    pub(super) fn bank_colour_by_distance(t: f32, entry: f32) -> Vec2 {
        let past = t - entry;
        Vec2::new(
            BANK_WARM_LEAST + BANK_WARM_SPAN * smoothstep(BANK_WARM_START_M, BANK_WARM_END_M, past),
            smoothstep(BANK_AERIAL_START_M, BANK_AERIAL_END_M, past),
        )
    }

    /// `ring_aerial_mix`.
    pub(super) fn ring_aerial_mix(t: f32, entry: f32) -> f32 {
        RING_AERIAL_MOST * smoothstep(RING_AERIAL_START_M, RING_AERIAL_END_M, t - entry)
    }

    /// `mist_reach`.
    fn mist_reach(eye: Vec3, direction: Vec3, end: f32) -> Option<Range<f32>> {
        let entry = scene_entry(eye.y, direction.y, MIST_TOP_M)?;
        span(entry + MIST_FADE_START_M, end.min(entry + MIST_REACH_M))
    }

    /// `ring_reach`.
    fn ring_reach(eye: Vec3, direction: Vec3, end: f32) -> Option<Range<f32>> {
        let entry = scene_entry(eye.y, direction.y, RING_TOP_M)?;
        let horizontal = direction.xz().length().max(MIN_SLOPE);
        let flat_eye = Vec3::new(eye.x, 0.0, eye.z);
        let flat_ray = Vec3::new(direction.x, 0.0, direction.z) / horizontal;
        let rim = shell_exit(flat_eye, flat_ray, RIM_RADIUS_M) / horizontal;
        let band_exit = if direction.y >= 0.0 {
            (RING_TOP_M - eye.y) / direction.y.max(MIN_SLOPE)
        } else {
            (eye.y - RING_FLOOR_M) / (-direction.y).max(MIN_SLOPE)
        };
        span(rim.max(entry), end.min(entry + RING_REACH_M).min(band_exit))
    }

    /// `shell_reach`, with `clouds_along`'s sky test and `upper_shell`'s horizon fade.
    fn shell_reach(eye: Vec3, direction: Vec3, end: f32) -> Option<Range<f32>> {
        let horizon = smoothstep(SHELL_HORIZON_LOW, SHELL_HORIZON_HIGH, direction.y);
        if end < NO_SURFACE || horizon <= 0.0 {
            return None;
        }
        let offset = eye - SHELL_CENTRE;
        span(
            shell_exit(offset, direction, SHELL_INNER_RADIUS_M),
            shell_exit(offset, direction, SHELL_OUTER_RADIUS_M),
        )
    }

    /// `shell_exit`: how far along `ray` from `offset` (from a sphere's centre) its surface lies.
    fn shell_exit(offset: Vec3, ray: Vec3, radius: f32) -> f32 {
        let b = offset.dot(ray);
        (b * b + radius * radius - offset.dot(offset))
            .max(0.0)
            .sqrt()
            - b
    }

    /// Where each layer can add weather along one ray.
    #[derive(Debug)]
    pub(super) struct LayerReach {
        bank: Option<Range<f32>>,
        mist: Option<Range<f32>>,
        ring: Option<Range<f32>>,
        shell: Option<Range<f32>>,
    }

    impl LayerReach {
        /// The layers with a stretch to march, front to back from the bank.
        pub(super) fn drawn(&self) -> Vec<&'static str> {
            [
                ("bank", &self.bank),
                ("mist", &self.mist),
                ("ring", &self.ring),
                ("shell", &self.shell),
            ]
            .into_iter()
            .filter(|(_, reach)| reach.is_some())
            .map(|(name, _)| name)
            .collect()
        }
    }

    /// `clouds_along`'s choice of what to march for a ray from `eye` (in the study's metres from
    /// the city root) that meets its first surface at `end`: a layer the guard dropped, or one
    /// the ray never enters, is skipped.
    pub(super) fn layer_reach(
        eye: Vec3,
        direction: Vec3,
        end: f32,
        weights: LayerWeights,
    ) -> LayerReach {
        let weighed = |weight: f32, reach: Option<Range<f32>>| reach.filter(|_| weight > 0.0);
        LayerReach {
            bank: weighed(weights.bank, bank_reach(eye, direction, end)),
            mist: weighed(weights.mist, mist_reach(eye, direction, end)),
            ring: weighed(weights.ring, ring_reach(eye, direction, end)),
            shell: weighed(weights.shell, shell_reach(eye, direction, end)),
        }
    }

    /// `tile_jitter`: the start of texel `pixel` of a cloud layer, as a share of a step.
    pub(super) fn tile_jitter(pixel: UVec2) -> f32 {
        let cell = pixel % 2;
        0.25 * (((2 * cell.x + 3 * cell.y) % 4) as f32 + 0.5)
    }

    /// `four_texels` with `window_share`: each texel of the window and its weight before depth,
    /// for a pixel whose place among the texels is `texel`.
    pub(super) fn four_texels(texel: Vec2) -> Vec<(IVec2, f32)> {
        let along = texel - texel.floor();
        window(
            texel.floor().as_ivec2(),
            &[1.0 - along.x, along.x],
            &[1.0 - along.y, along.y],
        )
    }

    /// `one_tile` with `window_share`.
    pub(super) fn one_tile(texel: Vec2, texels: UVec2) -> Vec<(IVec2, f32)> {
        let (first_column, columns) = tile_side(texel.x, texels.x as i32);
        let (first_row, rows) = tile_side(texel.y, texels.y as i32);
        window(IVec2::new(first_column, first_row), &columns, &rows)
    }

    /// The texels of `gather_farther`, four blocks of four, away from the screen's edges.
    pub(super) fn farther_texels(texel: Vec2) -> [[IVec2; 4]; 4] {
        let near = texel.floor().as_ivec2();
        [
            IVec2::new(-4, 0),
            IVec2::new(3, 0),
            IVec2::new(0, -4),
            IVec2::new(0, 3),
        ]
        .map(|block| {
            [IVec2::ZERO, IVec2::X, IVec2::Y, IVec2::ONE].map(|corner| near + block + corner)
        })
    }

    /// One axis of `one_tile`, over a march `texels` wide: its first texel and the weight of
    /// each it holds.
    fn tile_side(texel: f32, texels: i32) -> (i32, Vec<f32>) {
        let centred = texel + 0.5;
        let past = centred - centred.floor();
        let first = centred.floor() as i32 - 1;
        let size = if past > 0.0 { 3 } else { 2 };
        if first < 0 || first + size > texels {
            return (first.clamp(0, texels - 2), vec![0.5, 0.5]);
        }
        let sides = if past > 0.0 {
            vec![0.5 * (1.0 - past), 0.5, 0.5 * past]
        } else {
            vec![0.5, 0.5]
        };
        (first, sides)
    }

    /// The window from `first` whose x-th column weighs `columns[x]` and y-th row `rows[y]`,
    /// row by row.
    fn window(first: IVec2, columns: &[f32], rows: &[f32]) -> Vec<(IVec2, f32)> {
        (0_i32..)
            .zip(rows)
            .flat_map(|(y, row)| {
                (0_i32..)
                    .zip(columns)
                    .map(move |(x, column)| (first + IVec2::new(x, y), column * row))
            })
            .collect()
    }

    /// One marched texel as the upsample reads it: its view depth and its share by place.
    #[derive(Clone, Copy, Debug)]
    pub(super) struct Tap {
        pub(super) depth: f32,
        pub(super) share: f32,
    }

    /// What a full-resolution pixel takes from the taps of its window.
    #[derive(Debug, PartialEq)]
    pub(super) enum UpsamplePick {
        /// The taps blended with these weights, which sum to 1.
        Blend(Vec<f32>),
        /// The tap nearest the pixel's depth.
        Nearest(usize),
        /// No steam: radiance 0, transmittance 1.
        Clear,
        /// The clouds before the pixel's own surface alone: the shader's `front_clouds`, or its
        /// `own_clouds` in the cloud sea.
        CloudsBeforeIt,
        /// The texels a little farther off, blended with these weights, which sum to 1.
        BlendFarther(Vec<f32>),
        /// The nearest tap, weighed by the share of its steam that lies before the pixel.
        BehindSteam { tap: usize, share: f32 },
    }

    /// What `gather` found, for a pixel in front of every tap or not.
    enum Gathered {
        InFrontOfAll { nearest: usize },
        Shared(UpsamplePick),
    }

    /// `gather` and `cloud_pick`, for a pixel at view depth `depth`.
    pub(super) fn cloud_pick(depth: f32, taps: &[Tap]) -> UpsamplePick {
        match gather(depth, taps) {
            Gathered::InFrontOfAll { .. } => UpsamplePick::CloudsBeforeIt,
            Gathered::Shared(pick) => pick,
        }
    }

    /// `gather`, `gather_farther` over texels at `farther_depths` and the cloud sea's `cloud_pick`:
    /// no texel stands in for a surface it did not see.
    pub(super) fn sea_pick(depth: f32, taps: &[Tap], farther_depths: &[f32]) -> UpsamplePick {
        match cloud_pick(depth, taps) {
            UpsamplePick::Nearest(_) | UpsamplePick::CloudsBeforeIt => {
                farther_pick(depth, farther_depths)
            }
            pick => pick,
        }
    }

    fn farther_pick(depth: f32, farther_depths: &[f32]) -> UpsamplePick {
        let shares: Vec<f32> = farther_depths
            .iter()
            .map(|farther| (farther - depth) / depth.max(1.0))
            .map(|gap| {
                if gap > FRONT_GAP_BOUND {
                    0.0
                } else {
                    (-DEPTH_SHARPNESS * gap.abs()).exp()
                }
            })
            .collect();
        let weight: f32 = shares.iter().sum();
        if weight < FARTHER_LEAST_WEIGHT {
            return UpsamplePick::CloudsBeforeIt;
        }
        UpsamplePick::BlendFarther(shares.iter().map(|share| share / weight).collect())
    }

    /// `gather` and `steam_pick`, for a pixel with `steam_share` of the steam before it.
    pub(super) fn steam_pick(depth: f32, taps: &[Tap], steam_share: f32) -> UpsamplePick {
        match gather(depth, taps) {
            Gathered::InFrontOfAll { nearest } if steam_share > 0.0 => UpsamplePick::BehindSteam {
                tap: nearest,
                share: steam_share,
            },
            Gathered::InFrontOfAll { .. } => UpsamplePick::Clear,
            Gathered::Shared(pick) => pick,
        }
    }

    /// `gather` and `shared_surface`.
    fn gather(depth: f32, taps: &[Tap]) -> Gathered {
        let scale = depth.max(1.0);
        let gaps: Vec<f32> = taps.iter().map(|tap| (tap.depth - depth) / scale).collect();
        let shares: Vec<f32> = taps
            .iter()
            .zip(&gaps)
            .map(|(tap, gap)| tap.share * (-DEPTH_SHARPNESS * gap.abs()).exp())
            .collect();
        let nearest = (1..taps.len()).fold(0, |best, i| {
            if gaps[i].abs() < gaps[best].abs() {
                i
            } else {
                best
            }
        });
        if gaps.iter().copied().fold(f32::INFINITY, f32::min) > FRONT_GAP_BOUND {
            return Gathered::InFrontOfAll { nearest };
        }
        let weight: f32 = shares.iter().sum();
        Gathered::Shared(if weight >= LEAST_WEIGHT {
            UpsamplePick::Blend(shares.iter().map(|share| share / weight).collect())
        } else {
            UpsamplePick::Nearest(nearest)
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use bevy::{
        camera::{CameraProjection, Hdr},
        core_pipeline::tonemapping::Tonemapping,
        ecs::{schedule::ScheduleBuildError, system::SystemState},
        input::ButtonState,
        post_process::bloom::Bloom,
        render::{
            RenderApp,
            render_resource::{TextureId, encase},
            sync_world::RenderEntity,
        },
    };
    use gt_camera::OrbitCamera;
    use gt_settings::{GameRows, OpenSettings, SetGameValue, SetReduceMotion};
    use sha2::{Digest, Sha256};

    use super::{
        super::{
            CloudPlane, LayerKind, PaintedIsland, SkyDepthPrepass, SkyMaterial,
            steam::shader_mirror::{BANK_WIND, STEAM_CONSTANTS},
        },
        by_turns::SeaMoment,
        clear_sky::{CLEAR_SKY_SHADER, ClearSkyCard, show_the_clear_sky},
        outlying::{LandMaterial, OutlyingIslands, ShelvesInWeather, show_the_islands},
        shader_mirror::*,
        *,
    };
    use crate::{
        graphics::renderer,
        home::{
            add_news_settings,
            art::{
                city::CityRoot,
                storm::{SeaDrawn, Storm},
            },
            districts::DistrictBlocks,
            live_home_app, live_home_playtest_app,
            look_out::RootBox,
        },
        tests::{Scratch, base_app, key, launch_app_with, tap},
        ui_feedback::fixtures::ui_tap,
        ui_theme::add_ui_theme,
    };

    /// The pictures a view draws into: the window's own, TAA's 16 bits, and one with `Hdr`.
    const SRGB_PICTURE: ViewPicture = ViewPicture {
        format: TextureFormat::Rgba8UnormSrgb,
        tonemapped_afterwards: false,
    };
    const TAA_PICTURE: ViewPicture = ViewPicture {
        format: HDR_FORMAT,
        tonemapped_afterwards: false,
    };
    const HDR_PICTURE: ViewPicture = ViewPicture {
        format: HDR_FORMAT,
        tonemapped_afterwards: true,
    };
    /// The graphics owner's row for the edges, `smaa` or `taa`.
    const ANTIALIASING_KEY: &str = "gfx_aa";
    /// The study's file (`cliff-weather/SHA256SUMS`).
    const BILLOWS_SHA256: &str = "a13f7153fbb244a1de61bf06e7322422eb389e124276890be9823934cbd101a5";
    /// The tabs of the game's Settings screen: Display, Audio, Graphics, Controls, then Game.
    const SETTINGS_TAB_COUNT: usize = 5;

    /// The Table's opening in the study's metres from the city root: the focus 7.5 m over the
    /// deck at z 200 (`table.ron`), the eye 970 m out, 60 degrees down, yaw 0.
    const OPENING_EYE: Vec3 = Vec3::new(0.0, 847.5, 685.0);
    /// The same focus and pitch zoomed out to 2,400 m.
    const ZOOMED_OUT_EYE: Vec3 = Vec3::new(0.0, 2_085.96, 1_400.0);
    /// The study's walkway camera (`pass-camera.npz`) and the heading it looks along.
    const WALKWAY_EYE: Vec3 = Vec3::new(-36.98, -65.0, 457.72);
    const WALKWAY_HEADING: Vec2 = Vec2::new(-0.7335, -0.6549);
    /// The heights of the study's three cameras (`pass`, `dusk` and `ring`).
    const STUDY_CAMERA_HEIGHTS: [f32; 3] = [-65.0, -32.0, 45.0];
    /// The top edge of the opening's frame: 60 degrees down less half the 45-degree view.
    const OPENING_TOP_EDGE_DEG: f32 = 37.5;
    /// The opening's view centre and the bottom edge of its frame, degrees down.
    const OPENING_CENTRE_DEG: f32 = 60.0;
    const OPENING_BOTTOM_EDGE_DEG: f32 = 82.5;

    fn asset(path: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets")
            .join(path)
    }

    fn shader_source(path: &str) -> String {
        std::fs::read_to_string(asset(path)).expect("the shader file")
    }

    /// A test's Settings file with the Clouds row set to `choice`, or without the row, and live
    /// Home's golden light off, so that its camera has no `Hdr` of its own.
    fn clouds_settings(scratch: &Scratch, choice: Option<&str>) {
        let clouds = choice.map_or_else(String::new, |choice| format!("game.clouds = {choice}\n"));
        let lines = format!("game.gfx_home_look = off\n{clouds}");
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

    /// Live Home (the look stored off, so no `Hdr` of its own) with the Clouds row set.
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

    /// How many times this visit has logged `line`.
    fn logged(app: &App, line: VisitLine) -> usize {
        let visit = app.world().resource::<WeatherVisit>();
        visit.logged.iter().filter(|known| **known == line).count()
    }

    /// How many "nothing can draw" warnings this visit has logged, whatever their reason.
    fn no_draw_warnings(app: &App) -> usize {
        let visit = app.world().resource::<WeatherVisit>();
        visit
            .logged
            .iter()
            .filter(|line| matches!(line, VisitLine::NoDraw(_)))
            .count()
    }

    fn has_text(app: &mut App, line: &str) -> bool {
        let world = app.world_mut();
        let mut texts = world.query::<&Text>();
        texts.iter(world).any(|text| text.0 == line)
    }

    /// Opens Settings and taps the tabs until the row labelled `row_label` shows.
    fn open_the_game_tab(app: &mut App, row_label: &str) {
        app.world_mut().write_message(OpenSettings);
        app.update();
        for _ in 0..=SETTINGS_TAB_COUNT {
            if has_text(app, row_label) {
                return;
            }
            ui_tap(app, KeyCode::Tab);
        }
        panic!("the Game tab never showed {row_label:?}");
    }

    /// Every text of the screen that shows `line`, in the order the screen lays them out.
    fn screen_texts_around(app: &mut App, line: &str) -> Vec<String> {
        let world = app.world_mut();
        let mut texts = world.query::<(Entity, &Text)>();
        let mut root = texts
            .iter(world)
            .find_map(|(entity, text)| (text.0 == line).then_some(entity))
            .unwrap_or_else(|| panic!("the screen shows no {line:?}"));
        while let Some(parent) = world.get::<ChildOf>(root) {
            root = parent.parent();
        }
        let mut lines = Vec::new();
        collect_texts(world, root, &mut lines);
        lines
    }

    fn collect_texts(world: &World, entity: Entity, texts: &mut Vec<String>) {
        if let Some(text) = world.get::<Text>(entity) {
            texts.push(text.0.clone());
        }
        if let Some(children) = world.get::<Children>(entity) {
            for child in children.iter() {
                collect_texts(world, child, texts);
            }
        }
    }

    /// A ray along the orbit's yaw 0 (toward -z), `degrees` below the horizon.
    fn ray_down(degrees: f32) -> Vec3 {
        let pitch = degrees.to_radians();
        Vec3::new(0.0, -pitch.sin(), -pitch.cos())
    }

    /// The layers that can add weather along a ray that meets no surface, with the guard's
    /// weights for `eye`.
    fn drawn(eye: Vec3, direction: Vec3) -> Vec<&'static str> {
        layer_reach(eye, direction, NO_SURFACE, guard_weights(eye)).drawn()
    }

    fn taps(depths: [f32; 4], shares: [f32; 4]) -> [Tap; 4] {
        std::array::from_fn(|i| Tap {
            depth: depths[i],
            share: shares[i],
        })
    }

    #[test]
    fn the_quality_row_maps_each_choice_to_its_budget() {
        assert_eq!(CloudQuality::Off.budget(1.0), None);
        let low = CloudQuality::Low.budget(1.0).unwrap();
        assert_eq!(
            (low.downscale, low.sun_steps),
            (4, 4),
            "quarter-res, 4 sun steps"
        );
        let high = CloudQuality::High.budget(1.0).unwrap();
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
        for picture_scale in [1.0, 1.5] {
            let ultra = CloudQuality::Ultra.budget(picture_scale);
            assert_eq!(
                ultra,
                Some(sea::budget(picture_scale)),
                "the sea has its own"
            );
        }
        for (value, quality) in [
            ("off", CloudQuality::Off),
            ("low", CloudQuality::Low),
            ("high", CloudQuality::High),
            ("ultra", CloudQuality::Ultra),
        ] {
            let unchosen = CloudQuality::Off;
            assert_eq!(
                CloudQuality::from_setting(Some(value), unchosen),
                Ok(quality)
            );
            assert_eq!(quality.word(), value);
        }
    }

    /// The Rock City preview, with the Clouds row stored as `choice` or not at all.
    fn rock_city_app_on_a_card(
        scratch: &Scratch,
        choice: Option<&str>,
        profile: StartupGraphics,
    ) -> App {
        clouds_settings(scratch, choice);
        let mut app = launch_app_with(scratch, &["--rock-city"], |app| {
            app.insert_resource(profile);
        });
        app.update();
        app.update();
        app
    }

    /// The choice Settings shows on the Clouds row.
    fn shown_clouds(app: &mut App) -> String {
        let text = app.world().resource::<HomeText>().clone();
        let label = text.line("weather.clouds_label");
        let choices = ["off", "low", "high", "ultra"]
            .map(|value| text.line(&format!("weather.clouds.{value}")).to_owned());
        open_the_game_tab(app, label);
        screen_texts_around(app, label)
            .into_iter()
            .skip_while(|line| line != label)
            .find(|line| choices.contains(line))
            .expect("the Clouds row shows a choice")
    }

    fn stored_settings(scratch: &Scratch) -> String {
        std::fs::read_to_string(scratch.0.join("settings.txt")).expect("the settings file")
    }

    #[test]
    fn a_new_player_starts_with_clouds_ultra_and_settings_says_so() {
        assert_eq!(CloudQuality::DEFAULT, CloudQuality::Ultra);

        let scratch = Scratch::new("weather-default-ultra");
        let mut app = rock_city_app(&scratch, None);
        app.update();

        assert_eq!(the_weather(&mut app).quality(), CloudQuality::Ultra);
        assert_eq!(seas(&mut app), 1);
        let text = app.world().resource::<HomeText>().clone();
        assert_eq!(shown_clouds(&mut app), text.line("weather.clouds.ultra"));
    }

    #[test]
    fn only_the_minimum_profile_starts_with_todays_sky() {
        for (profile, unchosen) in [
            (StartupGraphics::Minimum, CloudQuality::Off),
            (StartupGraphics::Compact, CloudQuality::Low),
            (StartupGraphics::Balanced, CloudQuality::High),
            (StartupGraphics::High, CloudQuality::Ultra),
            (StartupGraphics::Full, CloudQuality::Ultra),
        ] {
            assert_eq!(profile.unchosen_clouds(), unchosen, "{profile:?}");
        }
    }

    #[test]
    fn a_new_player_on_a_small_card_has_todays_sky_and_settings_says_off() {
        let scratch = Scratch::new("weather-small-card");
        let mut app = rock_city_app_on_a_card(&scratch, None, StartupGraphics::Minimum);

        assert!(weather_cameras(&mut app).is_empty());
        assert_todays_sky(&mut app, "a small card");
        let text = app.world().resource::<HomeText>().clone();
        assert_eq!(shown_clouds(&mut app), text.line("weather.clouds.off"));
    }

    #[test]
    fn the_log_names_a_small_card_only_to_a_player_with_no_stored_choice() {
        let small = StartupGraphics::Minimum;
        assert_eq!(
            small_card_report(None, small).as_deref(),
            Some("Home weather: limited graphics memory, so Clouds starts Off")
        );
        for (profile, quality) in [
            (StartupGraphics::Compact, "Low"),
            (StartupGraphics::Balanced, "High"),
        ] {
            assert_eq!(
                small_card_report(None, profile),
                Some(format!(
                    "Home weather: limited graphics memory, so Clouds starts {quality}"
                ))
            );
        }
        for (stored, card) in [
            (Some("off"), small),
            (Some("ultra"), small),
            (None, StartupGraphics::Full),
        ] {
            assert_eq!(small_card_report(stored, card), None, "{stored:?} {card:?}");
        }
    }

    #[test]
    fn applying_another_row_stores_no_clouds_choice() {
        for (name, card) in [
            ("small", StartupGraphics::Minimum),
            ("large", StartupGraphics::Balanced),
        ] {
            let scratch = Scratch::new(&format!("weather-another-row-{name}"));
            let mut app = rock_city_app_on_a_card(&scratch, None, card);

            app.world_mut().write_message(SetGameValue {
                key: "gfx_home_look".to_owned(),
                value: "on".to_owned(),
            });
            app.update();
            app.update();

            let stored = stored_settings(&scratch);
            assert!(stored.contains("game.gfx_home_look = on"), "{stored}");
            assert!(!stored.contains("game.clouds"), "{stored}");
        }
    }

    #[test]
    fn a_stored_choice_stands_on_a_small_card() {
        let scratch = Scratch::new("weather-small-card-chosen");
        let mut app = rock_city_app_on_a_card(&scratch, Some("ultra"), StartupGraphics::Minimum);

        assert_eq!(the_weather(&mut app).quality(), CloudQuality::Ultra);
        assert_eq!(seas(&mut app), 1);
        assert!(stored_settings(&scratch).contains("game.clouds = ultra"));
    }

    #[test]
    fn a_new_player_whose_sea_cannot_draw_keeps_todays_sky() {
        let scratch = Scratch::new("weather-new-player-no-sea");
        let mut app = rock_city_app(&scratch, None);
        app.update();
        let painted = painted_kinds(&mut app);

        report_the_sea(&mut app, SeaFate::Failed);

        let behind = (vec![ClearSkyCard::BehindThePaintedSky], vec![false, false]);
        assert_eq!(clear_sky_and_planes(&mut app), behind);
        assert_eq!(painted_kinds(&mut app), painted);
        assert!(!clear_sky_pending(app.world_mut()), "nothing waits for it");
    }

    #[test]
    fn an_unknown_clouds_value_is_the_default_and_reported_once_a_visit() {
        assert_eq!(
            CloudQuality::from_setting(Some("bright"), CloudQuality::Ultra),
            Err(UnknownClouds("bright".to_owned()))
        );

        let scratch = Scratch::new("weather-unknown-value");
        let mut app = rock_city_app(&scratch, Some("bright"));
        app.update();
        assert_eq!(the_weather(&mut app).quality(), CloudQuality::Ultra);
        assert_eq!(logged(&app, VisitLine::UnknownClouds), 1);
    }

    #[test]
    fn an_unknown_clouds_value_on_a_small_card_is_off() {
        let scratch = Scratch::new("weather-unknown-value-small-card");
        let mut app = rock_city_app_on_a_card(&scratch, Some("bright"), StartupGraphics::Minimum);

        assert!(weather_cameras(&mut app).is_empty());
        assert_eq!(logged(&app, VisitLine::UnknownClouds), 1);
    }

    #[test]
    fn the_clouds_row_offers_off_low_high_and_ultra_from_the_home_text() {
        let scratch = Scratch::new("weather-row");
        let mut app = rock_city_app(&scratch, None);
        let text = app.world().resource::<HomeText>().clone();
        let row = clouds_row(&text, CloudQuality::DEFAULT);
        assert_eq!(clouds_row(&text, CloudQuality::Off).default, "off");
        // GameRows has no reader: a second row with the key is refused once the first is in.
        let refusal = app
            .world_mut()
            .resource_mut::<GameRows>()
            .register_game_row(row.clone())
            .expect_err("the Clouds row is registered on startup");
        assert!(refusal.contains("already registered"), "{refusal}");

        assert_eq!(row.key, CLOUDS_SETTING);
        assert_eq!(row.label, text.line("weather.clouds_label"));
        assert_eq!(row.default, "ultra");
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
                ("ultra", text.line("weather.clouds.ultra")),
            ]
        );
    }

    #[test]
    fn the_clouds_row_stands_over_the_news_rows_whichever_is_added_first() {
        let text = HomeText::builtin().expect("the home text");
        let clouds = text.line("weather.clouds_label").to_owned();
        let expected = [
            clouds.clone(),
            text.line("news.sources_label").to_owned(),
            text.line("news.switch_label").to_owned(),
            "Apply".to_owned(),
            "Back".to_owned(),
        ];
        let news_then_weather: [fn(&mut App, &HomeText); 2] = [
            |app, text| add_news_settings(app, text.clone()),
            |app, _| add_clouds_setting(app),
        ];
        let weather_then_news: [fn(&mut App, &HomeText); 2] =
            [news_then_weather[1], news_then_weather[0]];
        for (case, (name, adds)) in [
            ("the game's order", news_then_weather),
            ("the reverse", weather_then_news),
        ]
        .into_iter()
        .enumerate()
        {
            let scratch = Scratch::new(&format!("weather-row-order-{case}"));
            let mut app = base_app(&scratch, &[]);
            add_ui_theme(&mut app);
            for add in adds {
                add(&mut app, &text);
            }
            app.update();
            open_the_game_tab(&mut app, &clouds);
            let order: Vec<String> = screen_texts_around(&mut app, &clouds)
                .into_iter()
                .filter(|line| expected.contains(line))
                .collect();
            assert_eq!(order, expected, "{name}");
        }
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
        let weather = the_weather(&mut app);
        assert_eq!(weather.quality(), CloudQuality::Low);
        assert_eq!(Some(weather.budget()), CloudQuality::Low.budget(1.0));
    }

    fn seas(app: &mut App) -> usize {
        let world = app.world_mut();
        world
            .query_filtered::<(), (With<CloudSea>, With<HomeWeather>)>()
            .iter(world)
            .count()
    }

    #[test]
    fn the_cloud_sea_rides_with_ultra_alone() {
        let scratch = Scratch::new("weather-ultra");
        let mut app = rock_city_app(&scratch, Some("high"));
        app.update();
        assert_eq!(seas(&mut app), 0);

        choose_clouds(&mut app, "ultra");
        let weather = the_weather(&mut app);
        assert_eq!(weather.quality(), CloudQuality::Ultra);
        assert_eq!(weather.budget(), sea::budget(1.0));
        assert_eq!(seas(&mut app), 1);

        choose_clouds(&mut app, "low");
        assert_eq!(the_weather(&mut app).quality(), CloudQuality::Low);
        assert_eq!(seas(&mut app), 0);
    }

    #[test]
    fn the_cloud_sea_leaves_with_the_sky() {
        let scratch = Scratch::new("weather-ultra-f6");
        let mut app = rock_city_app(&scratch, Some("ultra"));
        app.update();
        assert_eq!(seas(&mut app), 1);

        tap(&mut app, KeyCode::F6);
        app.update();
        let world = app.world_mut();
        assert_eq!(world.query::<&CloudSea>().iter(world).count(), 0);
    }

    /// Every clear-sky card, and whether each of the painted cloud planes hides.
    fn clear_sky_and_planes(app: &mut App) -> (Vec<ClearSkyCard>, Vec<bool>) {
        let world = app.world_mut();
        let cards = world
            .query::<&ClearSkyCard>()
            .iter(world)
            .copied()
            .collect();
        let hidden = |visibility: &Visibility| *visibility == Visibility::Hidden;
        let planes = world
            .query_filtered::<&Visibility, With<CloudPlane>>()
            .iter(world)
            .map(hidden)
            .collect();
        (cards, planes)
    }

    /// The kinds of the sky's cards, but for the clear one.
    fn painted_kinds(app: &mut App) -> Vec<LayerKind> {
        let world = app.world_mut();
        let mut cards =
            world.query_filtered::<&MeshMaterial3d<SkyMaterial>, Without<ClearSkyCard>>();
        let materials = world.resource::<Assets<SkyMaterial>>();
        let kind = |card: &MeshMaterial3d<SkyMaterial>| {
            materials.get(&card.0).expect("the card's material").kind
        };
        let mut kinds: Vec<LayerKind> = cards.iter(world).map(kind).collect();
        kinds.sort_by_key(|kind| *kind as u32);
        kinds
    }

    /// Says for the render world, which a headless app has not, what became of the sea in a frame.
    fn report_the_sea(app: &mut App, fate: SeaFate) {
        app.world_mut().resource_mut::<HeldSea>().hear_of(fate);
        app.update();
    }

    const DRAWN_PICTURE: UVec2 = UVec2::new(2560, 1440);
    /// A view from the city root toward the north.
    const LOOKING_NORTH: Vec3 = Vec3::NEG_Z;

    /// An eye indoors whose one opening lies to the south.
    fn closed_in_with_the_opening_behind() -> LookOut {
        LookOut::OnlyThrough(RootBox {
            low: Vec3::new(-1.0, -1.0, 49.0),
            high: Vec3::new(1.0, 1.0, 51.0),
        })
    }

    fn clip_looking(way: Vec3) -> Mat4 {
        let camera = Transform::default().looking_to(way, Vec3::Y);
        PerspectiveProjection::default().get_clip_from_view() * camera.to_matrix().inverse()
    }

    /// Live Home at Ultra with what the draw keeps of its own, which a headless app has not.
    fn drawing_app(scratch: &Scratch) -> (App, ExtractedWeather) {
        let mut app = live_app(scratch, "ultra");
        let weather = the_weather(&mut app).extracted();
        assert_eq!(CloudWorld::of(&weather), CloudWorld::Sea);
        app.init_resource::<SeaInFrame>().init_resource::<LookOut>();
        (app, weather)
    }

    fn fate_of_a_picture(app: &mut App, weather: &ExtractedWeather, parts: Option<()>) -> SeaFate {
        app.insert_resource(SeaInFrame::default());
        let mut draw = SystemState::<DrawnFrames>::new(app.world_mut());
        let mut frames = draw.get_mut(app.world_mut()).expect("the draw's own");
        let clip = clip_looking(LOOKING_NORTH);
        let planned =
            frames.plan_the_march_or_let_the_sea_stand(parts, weather, clip, DRAWN_PICTURE, None);
        assert_eq!(planned, None, "nothing to record");
        std::mem::take(&mut app.world_mut().resource_mut::<SeaInFrame>().0)
    }

    /// The render world's answer after one extraction. None of its passes run: they need a GPU.
    fn look_out_after_an_extraction(app: &mut App) -> LookOut {
        let mut render = app.remove_sub_app(RenderApp).expect("a render world");
        render.extract(app.world_mut());
        let look_out = *render.world().resource::<LookOut>();
        app.insert_sub_app(RenderApp, render);
        look_out
    }

    /// Fails if the render world is not handed the main world's answer (`ExtractResourcePlugin`),
    /// or has none of its own while the main world has none, as in a start without a walk.
    #[test]
    fn the_render_world_is_handed_where_the_eye_can_look_out() {
        let mut app = App::new();
        renderer::attach(&mut app);
        add_render(&mut app);
        // The same extraction tells the main world what became of the sea.
        app.init_resource::<HeldSea>();

        assert_eq!(look_out_after_an_extraction(&mut app), LookOut::Everywhere);
        for answer in [closed_in_with_the_opening_behind(), LookOut::Everywhere] {
            app.insert_resource(answer);
            assert_eq!(look_out_after_an_extraction(&mut app), answer);
        }
    }

    /// Fails if a picture left out on purpose does not count the sea as drawn, or one that lacks a
    /// part does.
    #[test]
    fn a_picture_left_out_keeps_the_sea_standing_only_where_it_could_have_been_drawn() {
        let scratch = Scratch::new("weather-left-out");
        let (mut app, weather) = drawing_app(&scratch);
        app.insert_resource(closed_in_with_the_opening_behind());

        let ready = fate_of_a_picture(&mut app, &weather, Some(()));
        assert_eq!(ready, SeaFate::Drawn);
        let not_ready = fate_of_a_picture(&mut app, &weather, None);
        assert_eq!(not_ready, SeaFate::default());
    }

    /// A guard, which holds also without leaving any picture out. It fails if a later change lets
    /// `ride_the_home_camera` take a closed eye for nothing wanted and strip the camera: `Hdr`
    /// would go with the weather, and walking in or out of the house would change the picture's
    /// tones and build pipelines anew. It stays because that is the obvious next way to save more.
    #[test]
    fn closed_in_the_camera_keeps_the_weather_and_its_hdr() {
        let scratch = Scratch::new("weather-closed-in-camera");
        let mut app = live_app(&scratch, "ultra");
        let camera = active_perspective_camera(&mut app);
        // Run by hand: in a whole update the walk, which is not there, would open the eye again.
        app.insert_resource(closed_in_with_the_opening_behind());
        app.world_mut()
            .run_system_cached(ride_the_home_camera)
            .expect("the rider runs");

        assert!(app.world().get::<HomeWeather>(camera).is_some());
        assert!(app.world().get::<Hdr>(camera).is_some());
    }

    /// Fails if a picture left out turns the round, or if the round takes the next picture for the
    /// one right after the last it saw.
    #[test]
    fn the_first_picture_after_some_left_out_renews_all_rays() {
        let scratch = Scratch::new("weather-after-left-out");
        let (mut app, weather) = drawing_app(&scratch);
        let resting = Picture {
            number: 0,
            kept_in: TextureId::new(),
            full: DRAWN_PICTURE,
            world_from_view: Mat4::IDENTITY,
            clip_from_view: Mat4::IDENTITY,
            moment: SeaMoment {
                clock_s: 100.0,
                drift_m: Vec2::ZERO,
                is_flashing: false,
                light: [Vec3::ONE; 4],
                to_sun: Vec3::Y,
                storm: 0.0,
                closed: 0.0,
            },
        };
        let mut draw = SystemState::<DrawnFrames>::new(app.world_mut());
        let mut picture = |app: &mut App, number: u32, look_out: LookOut| -> Option<Renewed> {
            app.insert_resource(look_out);
            let mut frames = draw.get_mut(app.world_mut()).expect("the draw's own");
            let clip = clip_looking(LOOKING_NORTH);
            let of_the_sea = Some(Picture { number, ..resting });
            frames
                .plan_the_march_or_let_the_sea_stand(
                    Some(()),
                    &weather,
                    clip,
                    DRAWN_PICTURE,
                    of_the_sea,
                )
                .map(|((), renewed)| renewed)
        };

        let shown = LookOut::Everywhere;
        assert_eq!(picture(&mut app, 1, shown), Some(Renewed::All));
        assert!(matches!(
            picture(&mut app, 2, shown),
            Some(Renewed::Places(_))
        ));
        for number in [3, 4] {
            let hidden = closed_in_with_the_opening_behind();
            assert_eq!(picture(&mut app, number, hidden), None);
        }
        assert_eq!(picture(&mut app, 5, shown), Some(Renewed::All));
    }

    fn assert_todays_sky(app: &mut App, when: &str) {
        let todays = (Vec::new(), vec![false, false]);
        assert_eq!(clear_sky_and_planes(app), todays, "{when}");
    }

    #[test]
    fn off_low_and_high_keep_todays_sky_whatever_was_drawn() {
        let scratch = Scratch::new("clear-sky-not-ultra");
        let mut app = rock_city_app(&scratch, None);
        let painted = painted_kinds(&mut app);
        assert_eq!(painted.len(), 9);
        for choice in ["off", "low", "high"] {
            choose_clouds(&mut app, "ultra");
            report_the_sea(&mut app, SeaFate::Drawn);
            choose_clouds(&mut app, choice);
            report_the_sea(&mut app, SeaFate::Drawn);
            assert_todays_sky(&mut app, choice);
            assert_eq!(painted_kinds(&mut app), painted, "{choice}");
        }
    }

    #[test]
    fn the_clear_sky_waits_behind_the_painted_one_and_stays_once_the_sea_was_drawn() {
        let scratch = Scratch::new("clear-sky-waits");
        let mut app = rock_city_app(&scratch, Some("ultra"));
        app.update();
        let waiting = (vec![ClearSkyCard::BehindThePaintedSky], vec![false, false]);
        assert_eq!(clear_sky_and_planes(&mut app), waiting);
        let painted = painted_kinds(&mut app);
        assert_eq!(painted.len(), 9, "the painted sky stays");

        report_the_sea(&mut app, SeaFate::Drawn);
        let showing = (vec![ClearSkyCard::BeforeThePaintedSky], vec![true, true]);
        assert_eq!(clear_sky_and_planes(&mut app), showing);
        assert_eq!(painted_kinds(&mut app), painted);

        for _ in 0..3 {
            report_the_sea(&mut app, SeaFate::Awaited);
            assert_eq!(clear_sky_and_planes(&mut app), showing, "it compiles");
        }
        report_the_sea(&mut app, SeaFate::Failed);
        assert_eq!(clear_sky_and_planes(&mut app), waiting, "no sea will come");
    }

    #[test]
    fn the_clear_sky_stands_in_the_first_frame_back_from_a_battle() {
        let scratch = Scratch::new("clear-sky-after-a-battle");
        let mut app = rock_city_app(&scratch, Some("ultra"));
        report_the_sea(&mut app, SeaFate::Drawn);
        let showing = (vec![ClearSkyCard::BeforeThePaintedSky], vec![true, true]);
        assert_eq!(clear_sky_and_planes(&mut app), showing);

        tap(&mut app, KeyCode::F9);
        assert_eq!(state(&app), AppState::Match);
        report_the_sea(&mut app, SeaFate::Awaited);
        key(&mut app, KeyCode::F9, ButtonState::Pressed);
        app.update();
        assert_eq!(state(&app), AppState::Home);
        assert_eq!(clear_sky_and_planes(&mut app), showing);
    }

    #[test]
    fn no_sky_of_the_sea_stands_without_a_camera_that_carries_it() {
        let scratch = Scratch::new("clear-sky-without-a-carrier");
        let mut app = live_app(&scratch, "ultra");
        report_the_sea(&mut app, SeaFate::Drawn);
        assert_eq!(app.world().resource::<SeaDrawn>(), &SeaDrawn(true));

        // A second camera leaves the weather without a rider.
        let second = app.world_mut().spawn(Camera3d::default()).id();
        app.update();
        assert_eq!(seas(&mut app), 0);
        assert_eq!(app.world().resource::<SeaDrawn>(), &SeaDrawn(false));

        app.world_mut().entity_mut(second).despawn();
        app.update();
        assert_eq!(app.world().resource::<SeaDrawn>(), &SeaDrawn(true));
    }

    #[test]
    fn the_clear_sky_comes_and_goes_with_ultra_and_with_f6() {
        let scratch = Scratch::new("clear-sky-back-and-forth");
        let mut app = rock_city_app(&scratch, Some("off"));
        for _ in 0..2 {
            choose_clouds(&mut app, "ultra");
            let waiting = (vec![ClearSkyCard::BehindThePaintedSky], vec![false, false]);
            assert_eq!(clear_sky_and_planes(&mut app), waiting);
            report_the_sea(&mut app, SeaFate::Drawn);
            let showing = (vec![ClearSkyCard::BeforeThePaintedSky], vec![true, true]);
            assert_eq!(clear_sky_and_planes(&mut app), showing);

            tap(&mut app, KeyCode::F6);
            app.update();
            assert_eq!(clear_sky_and_planes(&mut app), (Vec::new(), Vec::new()));
            report_the_sea(&mut app, SeaFate::Awaited);
            assert_eq!(app.world().resource::<SeaDrawn>(), &SeaDrawn(false));
            tap(&mut app, KeyCode::F6);
            assert_eq!(clear_sky_and_planes(&mut app), showing);

            choose_clouds(&mut app, "off");
            assert_todays_sky(&mut app, "after Ultra");
        }
    }

    fn the_sea_waits_for(app: &mut App, map: &Handle<Image>) {
        let world = app.world_mut();
        let mut seas = world.query::<&mut CloudSea>();
        seas.single_mut(world).expect("one sea").wait_for(map);
    }

    #[test]
    fn the_first_picture_waits_for_the_clear_sky_while_its_maps_can_come() {
        let scratch = Scratch::new("clear-sky-first-picture");
        let mut app = rock_city_app(&scratch, Some("ultra"));
        app.update();
        let on_its_way = app.world().resource::<Assets<Image>>().reserve_handle();
        the_sea_waits_for(&mut app, &on_its_way);
        report_the_sea(&mut app, SeaFate::Awaited);
        assert!(clear_sky_pending(app.world_mut()));
        report_the_sea(&mut app, SeaFate::Failed);
        assert!(!clear_sky_pending(app.world_mut()), "it never comes");
        report_the_sea(&mut app, SeaFate::Drawn);
        assert!(!clear_sky_pending(app.world_mut()), "it shows");

        choose_clouds(&mut app, "high");
        assert!(!clear_sky_pending(app.world_mut()), "High has no clear sky");
    }

    #[test]
    fn a_missing_map_does_not_hold_the_first_picture() {
        let scratch = Scratch::new("clear-sky-missing-map");
        let mut app = rock_city_app(&scratch, Some("ultra"));
        app.update();
        let server = app.world().resource::<AssetServer>().clone();
        let missing = server.load("art/home/cloud_sea/no-such-map.ktx2");
        the_sea_waits_for(&mut app, &missing);
        let until = Instant::now() + Duration::from_secs(10);
        while !server.load_state(&missing).is_failed() {
            assert!(Instant::now() < until, "the load neither ends nor fails");
            app.update();
        }
        assert!(!clear_sky_pending(app.world_mut()));
    }

    /// The card's place along its backdrop's axis, which points at the camera.
    #[test]
    fn the_showing_card_stands_nearer_than_the_painted_sky_and_the_waiting_one_farther() {
        let scratch = Scratch::new("clear-sky-place");
        let mut app = rock_city_app(&scratch, Some("ultra"));
        app.update();
        let mut place_after = |fate| {
            report_the_sea(&mut app, fate);
            let world = app.world_mut();
            let mut cards = world.query_filtered::<&Transform, With<ClearSkyCard>>();
            cards.single(world).expect("one card").translation.z
        };
        assert!(place_after(SeaFate::Awaited) < 0.0);
        assert!(place_after(SeaFate::Drawn) > 0.0);
    }

    #[test]
    fn the_new_sky_and_its_islands_settle_before_bevy_reads_where_they_stand() {
        // Asking for the reverse of an order the game has makes a circle. Where nothing else runs
        // after the system, Bevy finds it between the system and its own type set.
        fn assert_runs_before<Marker>(
            name: &str,
            system: impl IntoSystemSet<Marker>,
            set: impl SystemSet,
        ) {
            let scratch = Scratch::new(&format!("weather-order-{name}"));
            let mut app = rock_city_app(&scratch, None);
            app.configure_sets(PostUpdate, set.before(system));
            let built = app
                .world_mut()
                .try_schedule_scope(PostUpdate, |world, schedule| {
                    schedule.initialize(world).map(|_| ())
                })
                .expect("the game has a PostUpdate schedule");
            assert!(
                matches!(
                    built,
                    Err(ScheduleBuildError::DependencySort(_)
                        | ScheduleBuildError::CrossDependency(_))
                ),
                "{name}: {built:?}"
            );
        }
        let places = TransformSystems::Propagate;
        assert_runs_before("sky-place", show_the_clear_sky, places.clone());
        assert_runs_before("islands-place", show_the_islands, places);
    }

    #[test]
    fn new_shelves_take_over_in_their_first_frame_when_the_sea_was_drawn_before() {
        let scratch = Scratch::new("shelves-first-frame");
        let mut app = rock_city_app(&scratch, Some("ultra"));
        app.insert_resource(OutlyingIslands::Shown);
        app.insert_resource(Storm::at(1.0));
        app.update();
        report_the_sea(&mut app, SeaFate::Drawn);
        let world = app.world_mut();
        let mut shelves = world.query_filtered::<Entity, With<ShelvesInWeather>>();
        let old = shelves.single(world).expect("the shelves");
        world.despawn(old);
        app.update();
        assert_eq!(
            islands(&mut app),
            Islands::in_weather(Visibility::Inherited)
        );
    }

    /// How the islands far out look.
    #[derive(Debug, PartialEq)]
    struct Islands {
        painted_shelves: Visibility,
        /// The shelves in the weather, and whether they look as they are painted.
        shelves_in_weather: Option<(Visibility, bool)>,
        cards: Vec<Visibility>,
        /// Of each card and each fall, whether it stands in the weather.
        cards_in_weather: Vec<bool>,
    }

    impl Islands {
        fn painted(visibility: Visibility, shelves_in_weather: Option<(Visibility, bool)>) -> Self {
            Self {
                painted_shelves: visibility,
                shelves_in_weather,
                cards: vec![visibility; 4],
                cards_in_weather: vec![false; 6],
            }
        }

        fn in_weather(visibility: Visibility) -> Self {
            Self {
                painted_shelves: Visibility::Hidden,
                shelves_in_weather: Some((visibility, false)),
                cards: vec![visibility; 4],
                cards_in_weather: vec![true; 6],
            }
        }
    }

    fn islands(app: &mut App) -> Islands {
        let world = app.world_mut();
        let painted_shelves = world
            .query_filtered::<(&Name, &Visibility), With<MeshMaterial3d<StandardMaterial>>>()
            .iter(world)
            .find(|(name, _)| name.as_str() == "Outlying basalt shelves")
            .map(|(_, visibility)| *visibility)
            .expect("the painted shelves");
        let mut shelves = world
            .query_filtered::<(&Visibility, &MeshMaterial3d<LandMaterial>), With<ShelvesInWeather>>(
            );
        let lands = world.resource::<Assets<LandMaterial>>();
        let shelves_in_weather = shelves.iter(world).next().map(|(visibility, handle)| {
            let sky = lands.get(&handle.0).expect("the shelves' material").sky;
            (*visibility, sky == sky.over_painted_land())
        });
        let cards = world
            .query_filtered::<&Visibility, With<PaintedIsland>>()
            .iter(world)
            .copied()
            .collect();
        let mut handles = world.query::<&MeshMaterial3d<SkyMaterial>>();
        let materials = world.resource::<Assets<SkyMaterial>>();
        let cards_in_weather = handles
            .iter(world)
            .filter_map(|handle| materials.get(&handle.0))
            .filter(|card| matches!(card.kind, LayerKind::Island | LayerKind::Waterfall))
            .map(|card| card.in_weather)
            .collect();
        Islands {
            painted_shelves,
            shelves_in_weather,
            cards,
            cards_in_weather,
        }
    }

    #[test]
    fn the_islands_far_out_are_hidden_while_the_sea_is_drawn() {
        let scratch = Scratch::new("islands-in-the-weather");
        let mut app = rock_city_app(&scratch, Some("ultra"));
        app.update();
        let waiting = Islands::painted(Visibility::Hidden, Some((Visibility::Hidden, true)));
        assert_eq!(islands(&mut app), waiting);

        // The weather of the storm: by day the fair light is the painted one.
        app.insert_resource(Storm::at(1.0));
        app.update();
        report_the_sea(&mut app, SeaFate::Drawn);
        assert_eq!(islands(&mut app), Islands::in_weather(Visibility::Hidden));

        report_the_sea(&mut app, SeaFate::Failed);
        assert_eq!(islands(&mut app), waiting, "no sea will come");
    }

    #[test]
    fn the_painted_islands_are_hidden_at_every_setting_until_a_hand_key_shows_them() {
        let scratch = Scratch::new("islands-as-painted");
        clouds_settings(&scratch, Some("ultra"));
        let flags = ["--rock-city", "--agent-playtest"];
        let mut app = launch_app_with(&scratch, &flags, |_| {});
        app.update();
        app.update();
        for choice in ["off", "low", "high", "ultra"] {
            choose_clouds(&mut app, choice);
            for visibility in [Visibility::Hidden, Visibility::Inherited] {
                // Ultra has no sea to show yet: its maps have just been asked for again.
                let in_weather = (choice == "ultra").then_some((visibility, true));
                let expected = Islands::painted(visibility, in_weather);
                assert_eq!(islands(&mut app), expected, "{choice}");
                tap(&mut app, KeyCode::Numpad6);
            }
        }
    }

    #[test]
    fn live_home_hides_the_painted_islands_without_clouds_too() {
        let scratch = Scratch::new("islands-live-home");
        let mut app = live_app(&scratch, "off");
        let hidden = Islands::painted(Visibility::Hidden, None);
        assert_eq!(islands(&mut app), hidden);
    }

    #[test]
    fn a_hand_key_brings_the_islands_back_and_takes_them_away() {
        let scratch = Scratch::new("islands-by-hand");
        clouds_settings(&scratch, Some("ultra"));
        for (flags, after_one_press) in [
            (&["--rock-city"][..], Visibility::Hidden),
            (&["--rock-city", "--agent-playtest"], Visibility::Inherited),
        ] {
            let mut app = launch_app_with(&scratch, flags, |_| {});
            app.insert_resource(Storm::at(1.0));
            app.update();
            app.update();
            report_the_sea(&mut app, SeaFate::Drawn);
            tap(&mut app, KeyCode::Numpad6);
            assert_eq!(islands(&mut app), Islands::in_weather(after_one_press));
            tap(&mut app, KeyCode::Numpad6);
            assert_eq!(islands(&mut app), Islands::in_weather(Visibility::Hidden));
        }
    }

    #[test]
    fn no_guard_fades_the_cloud_sea_however_far_out_the_camera_stands() {
        let scratch = Scratch::new("weather-ultra-guard");
        let mut app = rock_city_app(&scratch, Some("ultra"));
        app.update();
        let camera = active_perspective_camera(&mut app);
        app.world_mut()
            .entity_mut(camera)
            .insert(GlobalTransform::from_translation(ZOOMED_OUT_EYE * 1.5));
        app.world_mut()
            .run_system_cached(follow_the_camera)
            .expect("the guard runs");
        assert_eq!(the_weather(&mut app).weights(), LayerWeights::FULL);
        assert_eq!(logged(&app, VisitLine::Fading), 0);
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
        assert_eq!(no_draw_warnings(&app), 0, "the first visit draws");

        for _ in 0..2 {
            tap(&mut app, KeyCode::F9);
            assert_eq!(state(&app), AppState::Match);
            assert!(
                weather_cameras(&mut app).is_empty(),
                "the battle has no weather"
            );
            let world = app.world_mut();
            assert_eq!(world.query::<&WeatherNeedsHdr>().iter(world).count(), 0);

            tap(&mut app, KeyCode::F9);
            app.update();
            assert_eq!(state(&app), AppState::Home);
            let camera = active_perspective_camera(&mut app);
            assert_eq!(weather_cameras(&mut app), [camera]);
            // The walk fails on any weather warning, so the return to Home must log none.
            assert_eq!(
                no_draw_warnings(&app),
                0,
                "the return from the battle draws"
            );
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

    type RoundTrip = (&'static str, fn(&mut App));

    #[test]
    fn the_weather_clock_keeps_its_time_across_re_inserts() {
        let scratch = Scratch::new("weather-clock");
        let mut app = rock_city_app(&scratch, Some("high"));
        app.update();
        let mut before = the_weather(&mut app).time_s();
        assert!(before > 0.0, "the clouds drift before the first round trip");
        let round_trips: [RoundTrip; 3] = [
            ("F6 off and on", |app| {
                tap(app, KeyCode::F6);
                tap(app, KeyCode::F6);
            }),
            ("Clouds Off then High", |app| {
                choose_clouds(app, "off");
                choose_clouds(app, "high");
            }),
            ("the battle and back", |app| {
                tap(app, KeyCode::F9);
                tap(app, KeyCode::F9);
                app.update();
            }),
        ];
        for (name, round_trip) in round_trips {
            round_trip(&mut app);
            let after = the_weather(&mut app).time_s();
            assert!(
                after >= before,
                "{name}: the clock went from {before} to {after}"
            );
            before = after;
        }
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
        assert_eq!(
            [original.x, original.y],
            [DAY_SUN_SHARE, DAY_AMBIENT_SHARE],
            "the day end of the ramp"
        );
        assert_eq!(
            [night.x, night.y],
            [NIGHT_SUN_SHARE, NIGHT_AMBIENT_SHARE],
            "the night end of the ramp"
        );
    }

    #[test]
    fn the_weather_adds_hdr_to_live_home_and_restores_the_camera() {
        let scratch = Scratch::new("weather-hdr-live");
        clouds_settings(&scratch, Some("off"));
        let mut app = live_home_app(&scratch, |_| {});
        app.update();
        let camera = active_perspective_camera(&mut app);
        // The headless app has no `Core3dPlugin`, so the camera may carry no tonemapper at all;
        // the weather must leave it as it is, present or absent.
        let tonemapping = app.world().get::<Tonemapping>(camera).copied();
        assert!(!app.world().entity(camera).contains::<Hdr>());

        for _ in 0..2 {
            choose_clouds(&mut app, "high");
            let entity = app.world().entity(camera);
            assert!(entity.contains::<HomeWeather>());
            assert!(entity.contains::<Hdr>() && entity.contains::<WeatherNeedsHdr>());
            assert_eq!(entity.get::<Tonemapping>().copied(), tonemapping);

            choose_clouds(&mut app, "off");
            let entity = app.world().entity(camera);
            assert!(!entity.contains::<HomeWeather>());
            assert!(!entity.contains::<Hdr>() && !entity.contains::<WeatherNeedsHdr>());
            assert_eq!(entity.get::<Tonemapping>().copied(), tonemapping);
        }
    }

    #[test]
    fn the_weather_never_removes_the_hdr_the_look_holds() {
        let scratch = Scratch::new("weather-hdr-look");
        let mut app = rock_city_app(&scratch, Some("high"));
        let camera = active_perspective_camera(&mut app);
        let entity = app.world().entity(camera);
        assert!(entity.contains::<Hdr>() && entity.contains::<Bloom>());
        assert!(
            entity.contains::<WeatherNeedsHdr>(),
            "the clouds need the Hdr the look put on"
        );

        choose_clouds(&mut app, "off");
        let entity = app.world().entity(camera);
        assert!(entity.contains::<Hdr>() && !entity.contains::<WeatherNeedsHdr>());

        // Live Home: the weather's Hdr, then the golden light arrives over it.
        let scratch = Scratch::new("weather-hdr-shared");
        let mut app = live_app(&scratch, "high");
        let camera = active_perspective_camera(&mut app);
        assert!(app.world().entity(camera).contains::<WeatherNeedsHdr>());
        app.world_mut().write_message(SetGameValue {
            key: "gfx_home_look".into(),
            value: "on".into(),
        });
        app.update();
        choose_clouds(&mut app, "off");
        let entity = app.world().entity(camera);
        assert!(entity.contains::<Hdr>(), "bloom still needs the HDR target");
        assert!(!entity.contains::<WeatherNeedsHdr>());
    }

    #[test]
    fn the_weather_brings_back_an_hdr_that_something_took() {
        let scratch = Scratch::new("weather-hdr-return");
        let mut app = live_app(&scratch, "high");
        let camera = active_perspective_camera(&mut app);
        app.world_mut().entity_mut(camera).remove::<Hdr>();
        app.update();
        let entity = app.world().entity(camera);
        assert!(entity.contains::<Hdr>() && entity.contains::<WeatherNeedsHdr>());
    }

    #[test]
    fn the_weather_needs_one_active_perspective_camera_with_a_depth_prepass() {
        let mut world = World::new();
        let [home, other] = [world.spawn_empty().id(), world.spawn_empty().id()];
        let facts = |entity, active_perspective, depth_prepass| CameraFacts {
            entity,
            active_perspective,
            depth_prepass,
        };
        assert_eq!(
            home_camera([facts(home, true, true), facts(other, false, false)]),
            Ok(home)
        );
        assert_eq!(
            home_camera([facts(home, true, false)]),
            Err(NoDraw::NoDepthPrepass)
        );
        assert_eq!(
            home_camera([facts(home, true, true), facts(other, true, true)]),
            Err(NoDraw::NoSingleCamera)
        );
        assert_eq!(
            home_camera(std::iter::empty::<CameraFacts>()),
            Err(NoDraw::NoSingleCamera)
        );
    }

    #[test]
    fn a_camera_the_pass_cannot_draw_on_keeps_no_hdr_and_is_reported_once() {
        let scratch = Scratch::new("weather-no-camera");
        let mut app = live_app(&scratch, "high");
        let camera = active_perspective_camera(&mut app);
        assert!(app.world().entity(camera).contains::<WeatherNeedsHdr>());

        let second = app.world_mut().spawn(Camera3d::default()).id();
        for _ in 0..3 {
            app.update();
        }
        for entity in [camera, second] {
            let entity = app.world().entity(entity);
            assert!(!entity.contains::<HomeWeather>());
            assert!(!entity.contains::<Hdr>(), "no Hdr where nothing can draw");
        }
        assert_eq!(logged(&app, VisitLine::NoDraw(NoDraw::NoSingleCamera)), 1);
    }

    #[test]
    fn the_render_world_names_what_keeps_the_pass_from_drawing() {
        let ready = ViewReadiness {
            picture: HDR_PICTURE,
            clouds: true,
            depth_prepass: true,
            billows_resident: true,
            sea_failed: false,
            sea_missing: false,
            covered: false,
        };
        assert_eq!(ready.blocker(), None);
        let steam_alone = ViewReadiness {
            picture: SRGB_PICTURE,
            clouds: false,
            ..ready
        };
        assert_eq!(steam_alone.blocker(), None);
        let under_taa = ViewReadiness {
            picture: TAA_PICTURE,
            ..steam_alone
        };
        assert_eq!(under_taa.blocker(), None);
        let cases = [
            (
                ViewReadiness {
                    picture: SRGB_PICTURE,
                    ..ready
                },
                NoDraw::NotHdr,
            ),
            (
                // 16 bits alone do not bring the tonemapping the clouds need.
                ViewReadiness {
                    picture: TAA_PICTURE,
                    ..ready
                },
                NoDraw::NotHdr,
            ),
            (
                ViewReadiness {
                    // `CompositingSpace::Srgb`: blending there would mix encoded values.
                    picture: ViewPicture {
                        format: TextureFormat::Rgba8Unorm,
                        tonemapped_afterwards: false,
                    },
                    ..steam_alone
                },
                NoDraw::NoLinearTarget,
            ),
            (
                ViewReadiness {
                    depth_prepass: false,
                    ..ready
                },
                NoDraw::NoDepthPrepass,
            ),
            (
                ViewReadiness {
                    billows_resident: false,
                    ..ready
                },
                NoDraw::BillowsNotResident,
            ),
            (
                ViewReadiness {
                    sea_missing: true,
                    ..ready
                },
                NoDraw::SeaNotResident,
            ),
            (
                // Its maps may come, but nothing will draw them.
                ViewReadiness {
                    sea_failed: true,
                    sea_missing: true,
                    ..ready
                },
                NoDraw::SeaPipelineFailed,
            ),
        ];
        for (readiness, reason) in cases {
            assert_eq!(readiness.blocker(), Some(reason));
            let under_the_cover = ViewReadiness {
                covered: true,
                ..readiness
            };
            assert_eq!(under_the_cover.blocker(), None, "{reason}: not late yet");
        }
    }

    #[test]
    fn only_a_shader_that_is_there_and_wrong_ends_the_wait_for_a_pipeline() {
        let failed_with = |error| has_failed_for_good(&CachedPipelineState::Err(error));
        let reason = String::from("no such function");
        assert!(failed_with(ShaderCacheError::ProcessShaderError(
            reason.clone()
        )));
        assert!(failed_with(ShaderCacheError::CreateShaderModule(reason)));

        let shader = Handle::<Shader>::default().id();
        assert!(!failed_with(ShaderCacheError::ShaderNotLoaded(shader)));
        assert!(!failed_with(ShaderCacheError::ShaderImportNotYetAvailable));
        assert!(!has_failed_for_good(&CachedPipelineState::Queued));
    }

    #[test]
    fn the_render_world_warns_once_a_visit_after_a_grace_period() {
        let blocked = Some(NoDraw::BillowsNotResident);
        let just_under = GRACE - Duration::from_millis(1);
        let start = Instant::now();
        let mut watch = DrawWatch::default();
        for (visit, begin) in [(1, start), (2, start + GRACE * 4)] {
            assert_eq!(watch.observe(visit, blocked, begin), None, "still loading");
            assert_eq!(watch.observe(visit, blocked, begin + just_under), None);
            assert_eq!(watch.observe(visit, blocked, begin + GRACE), blocked);
            let later = begin + GRACE * 2;
            assert_eq!(watch.observe(visit, blocked, later), None, "once a visit");
        }
        // A drawn frame starts the grace again.
        let mut watch = DrawWatch::default();
        watch.observe(1, blocked, start);
        assert_eq!(watch.observe(1, None, start + just_under), None);
        assert_eq!(watch.observe(1, blocked, start + GRACE), None);
    }

    #[test]
    fn the_grace_starts_when_the_loading_cover_is_gone() {
        let loading = |covered| ViewReadiness {
            picture: HDR_PICTURE,
            clouds: true,
            depth_prepass: true,
            billows_resident: false,
            sea_failed: false,
            sea_missing: true,
            covered,
        };
        let start = Instant::now();
        let mut watch = DrawWatch::default();
        for second in 0..10 {
            let now = start + Duration::from_secs(second);
            assert_eq!(watch.observe(1, loading(true).blocker(), now), None);
        }
        let lifted = start + Duration::from_secs(10);
        let late = loading(false).blocker();
        assert_eq!(watch.observe(1, late, lifted), None, "the grace begins");
        assert_eq!(watch.observe(1, late, lifted + GRACE), late);
    }

    #[test]
    fn the_weather_knows_whether_the_loading_cover_hides_it() {
        let scratch = Scratch::new("weather-under-the-cover");
        let mut app = rock_city_app(&scratch, Some("ultra"));
        let world = app.world_mut();
        let covers: Vec<Entity> = world
            .query_filtered::<Entity, With<HomeCover>>()
            .iter(world)
            .collect();
        for cover in covers {
            world.entity_mut(cover).despawn();
        }
        app.update();
        assert!(!the_weather(&mut app).extracted().covered);

        let cover = app.world_mut().spawn(HomeCover).id();
        app.update();
        assert!(the_weather(&mut app).extracted().covered);

        app.world_mut().entity_mut(cover).despawn();
        app.update();
        assert!(!the_weather(&mut app).extracted().covered);
    }

    #[test]
    fn the_grace_is_real_time_however_fast_the_frames_come() {
        let blocked = Some(NoDraw::BillowsNotResident);
        let start = Instant::now();
        let mut watch = DrawWatch::default();
        // A thousand frames a second for two seconds stay inside the three-second grace.
        for frame in 0..2_000 {
            let now = start + Duration::from_millis(frame);
            assert_eq!(watch.observe(1, blocked, now), None, "frame {frame}");
        }
    }

    #[test]
    fn the_first_drawn_frame_is_logged_once_a_visit() {
        let mut drawn = FirstDrawn::default();
        assert!(drawn.first_of(1));
        assert!(!drawn.first_of(1));
        assert!(drawn.first_of(2));
    }

    #[test]
    fn each_guarded_layer_fades_over_the_last_tenth_of_its_region() {
        let ring = |radius: f32| guard_weights(Vec3::new(radius, 100.0, 0.0)).ring;
        assert_eq!(ring(700.0), 1.0);
        assert_eq!(ring(RIM_RADIUS_M), 0.0);
        let ramp: Vec<f32> = [720.0, 740.0, 760.0, 780.0].map(ring).to_vec();
        assert!(ramp.windows(2).all(|pair| pair[0] > pair[1]), "{ramp:?}");
        assert!(ramp.iter().all(|weight| *weight > 0.0 && *weight < 1.0));

        // The shell's inner sphere is 2,400 m about a centre 1,950 m under the root.
        let shell = |height: f32| guard_weights(Vec3::new(0.0, height, 0.0)).shell;
        assert_eq!(shell(200.0), 1.0);
        assert!(shell(330.0) > 0.0 && shell(330.0) < 1.0);
        assert_eq!(shell(450.0), 0.0);

        let bank = |height: f32| guard_weights(Vec3::new(0.0, height, 0.0)).bank;
        assert_eq!(bank(-60.0), 1.0);
        assert!(bank(-74.0) > 0.0 && bank(-74.0) < 1.0);
        assert_eq!(bank(BANK_TOP_M), 0.0);

        assert_eq!(guard_weights(Vec3::new(5_000.0, -500.0, 0.0)).mist, 1.0);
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
        let weights = weather.weights();
        assert_eq!(weights, guard_weights(eye - weather.origin()));
        assert_eq!(
            (weights.ring, weights.shell),
            (0.0, 0.0),
            "2,400 m leaves the rim and the shell"
        );
        assert_eq!(logged(&app, VisitLine::Fading), 1);
    }

    #[test]
    fn the_opening_reaches_the_bank_and_the_mist_over_the_far_edge() {
        // The frame's top edge passes the far deck edge over the void: the old 1,500 m cap
        // from the eye ended the bank before it.
        assert_eq!(
            drawn(OPENING_EYE, ray_down(OPENING_TOP_EDGE_DEG)),
            ["bank", "mist"]
        );
        // The ring is kept, and stands just above the frame: a ray 20 degrees down meets it.
        assert_eq!(guard_weights(OPENING_EYE).ring, 1.0);
        assert!(drawn(OPENING_EYE, ray_down(20.0)).contains(&"ring"));
        assert_eq!(guard_weights(OPENING_EYE).shell, 0.0, "above the shell");
    }

    #[test]
    fn zoomed_out_to_2400_m_the_bank_and_the_mist_still_draw() {
        assert_eq!(
            drawn(ZOOMED_OUT_EYE, ray_down(OPENING_TOP_EDGE_DEG)),
            ["bank", "mist"]
        );
    }

    #[test]
    fn at_walkway_height_every_layer_draws_at_the_study_distances() {
        let heading = WALKWAY_HEADING.normalize();
        let pitch = 2.0_f32.to_radians();
        let ray = Vec3::new(
            heading.x * pitch.cos(),
            -pitch.sin(),
            heading.y * pitch.cos(),
        );
        assert_eq!(drawn(WALKWAY_EYE, ray), ["bank", "mist", "ring", "shell"]);
        // Every study camera stands under every layer's ceiling: its distances are the eye's.
        for ceiling in [WALKWAY_TOP_M, MIST_TOP_M, RING_TOP_M] {
            for height in STUDY_CAMERA_HEIGHTS {
                assert_eq!(scene_entry(height, -0.2, ceiling), Some(0.0));
            }
        }
    }

    #[test]
    fn the_opening_sees_the_bank_without_the_flat_aerial_colour() {
        for degrees in [
            OPENING_TOP_EDGE_DEG,
            OPENING_CENTRE_DEG,
            OPENING_BOTTOM_EDGE_DEG,
        ] {
            let ray = ray_down(degrees);
            let entry = scene_entry(OPENING_EYE.y, ray.y, WALKWAY_TOP_M).expect("it comes down");
            for height in [BANK_TOP_M, BANK_FLOOR_M] {
                let t = (OPENING_EYE.y - height) / -ray.y;
                let aerial = bank_colour_by_distance(t, entry).y;
                assert_eq!(aerial, 0.0, "{degrees} degrees down at {height} m");
            }
        }
    }

    #[test]
    fn the_ring_counts_its_aerial_mix_from_where_a_ray_from_above_comes_down_to_it() {
        let ray = ray_down(20.0);
        let entry = scene_entry(OPENING_EYE.y, ray.y, RING_TOP_M).expect("it comes down");
        assert!(
            entry > RING_AERIAL_START_M,
            "counted from the eye, the ring would be tinted where the ray enters it: {entry} m"
        );
        let halfway = (RING_AERIAL_START_M + RING_AERIAL_END_M) / 2.0;
        for (past_entry, expected) in [
            (0.0, 0.0),
            (RING_AERIAL_START_M, 0.0),
            (halfway, RING_AERIAL_MOST / 2.0),
            (RING_AERIAL_END_M, RING_AERIAL_MOST),
        ] {
            let mix = ring_aerial_mix(entry + past_entry, entry);
            assert!(
                (mix - expected).abs() < 1.0e-6,
                "{past_entry} m past the entry: {mix}"
            );
        }
    }

    #[test]
    fn a_ray_that_stays_above_a_layer_never_marches_it() {
        assert_eq!(scene_entry(OPENING_EYE.y, 0.1, MIST_TOP_M), None);
        assert!(drawn(OPENING_EYE, Vec3::new(0.0, 0.2, -1.0).normalize()).is_empty());
    }

    #[test]
    fn a_thin_rail_in_front_of_far_march_taps_and_every_plume_gets_no_steam() {
        // A one-pixel rail 40 m away; every texel around it marched past it, and none of the steam
        // lies before it. The clouds before it are another matter: `CloudsBeforeIt` below.
        let pick = steam_pick(40.0, &taps([320.0, 410.0, 380.0, 500.0], [0.25; 4]), 0.0);
        assert_eq!(pick, UpsamplePick::Clear);
    }

    #[test]
    fn a_rail_in_front_of_a_slightly_farther_surface_gets_only_the_clouds_before_it() {
        // A deck-edge rail 100 m away against the cliff 1.1 to 1.3 times farther below: the taps
        // keep bilateral weight, but their weather lies behind the rail.
        for far in [1.11, 1.2, 1.3] {
            let tap_depths = [0.0, 5.0, 2.0, 0.0].map(|beyond| 100.0 * far + beyond);
            let pick = cloud_pick(100.0, &taps(tap_depths, [0.25; 4]));
            assert_eq!(pick, UpsamplePick::CloudsBeforeIt, "{far} times farther");
        }
        // Within the bound the surface still blends.
        let pick = cloud_pick(100.0, &taps([105.0; 4], [0.25; 4]));
        assert!(matches!(pick, UpsamplePick::Blend(_)), "{pick:?}");
    }

    #[test]
    fn a_thin_thing_behind_a_plume_gets_the_nearest_taps_steam() {
        let far = taps([320.0, 410.0, 300.0, 500.0], [0.25; 4]);
        let behind = steam_pick(222.0, &far, 1.0);
        assert_eq!(behind, UpsamplePick::BehindSteam { tap: 2, share: 1.0 });
        let inside = steam_pick(222.0, &far, 0.4);
        assert_eq!(inside, UpsamplePick::BehindSteam { tap: 2, share: 0.4 });
    }

    #[test]
    fn the_march_keeps_the_steam_apart_only_beside_the_clouds() {
        let cases = [
            ("high", "high", SteamTexels::Apart),
            ("low", "low", SteamTexels::Apart),
            ("off", "high", SteamTexels::Shared),
            ("high", "off", SteamTexels::Shared),
        ];
        for (clouds, steam, expected) in cases {
            let scratch = Scratch::new(&format!("steam-texels-{clouds}-{steam}"));
            let rows = [(CLOUDS_SETTING, clouds), (STEAM_SETTING, steam)];
            let (mut app, _) = city_app(&scratch, &rows);
            let extracted = the_weather(&mut app).extracted();
            assert_eq!(
                SteamTexels::of(&extracted),
                expected,
                "{clouds} and {steam}"
            );
        }
    }

    #[test]
    fn the_steam_has_a_march_target_only_when_it_is_apart() {
        let scratch = Scratch::new("steam-march-targets");
        let (mut app, _) = city_app(&scratch, &[]);
        let pipelines = shader_less_pipelines(&mut app);
        let formats = |steam| {
            let key = WeatherPipelineKey::March {
                samples: DepthSamples::Single,
                steam,
                world: CloudWorld::Layers,
            };
            let fragment = pipelines
                .specialize(key)
                .fragment
                .expect("a fragment stage");
            fragment
                .targets
                .iter()
                .map(|target| target.as_ref().expect("a colour target").format)
                .collect::<Vec<_>>()
        };
        let shared = [RADIANCE_FORMAT, MARCH_DEPTH_FORMAT];
        assert_eq!(formats(SteamTexels::Shared), shared);
        let apart = [RADIANCE_FORMAT, MARCH_DEPTH_FORMAT, RADIANCE_FORMAT];
        assert_eq!(formats(SteamTexels::Apart), apart);
    }

    #[test]
    fn the_cloud_sea_has_its_own_march_and_a_second_bind_group_in_both_passes() {
        let scratch = Scratch::new("sea-pipelines");
        let (mut app, _) = city_app(&scratch, &[]);
        let pipelines = shader_less_pipelines(&mut app);
        for (world, entry, groups) in [
            (CloudWorld::Layers, "march", 1),
            (CloudWorld::Sea, "march_sea", 2),
        ] {
            let samples = DepthSamples::Single;
            let steam = SteamTexels::Shared;
            let march = pipelines.specialize(WeatherPipelineKey::March {
                samples,
                steam,
                world,
            });
            let upsample = pipelines.specialize(WeatherPipelineKey::Upsample {
                samples,
                steam,
                world,
                target_format: HDR_FORMAT,
            });
            assert_eq!(
                (march.layout.len(), upsample.layout.len()),
                (groups, groups)
            );
            let march = march.fragment.expect("a fragment stage");
            assert_eq!(march.entry_point.as_deref(), Some(entry));
        }
    }

    #[test]
    fn the_seas_texels_and_the_steam_beside_them_lie_by_place() {
        let scratch = Scratch::new("texels-by-place");
        let (mut app, _) = city_app(&scratch, &[]);
        let pipelines = shader_less_pipelines(&mut app);
        let samples = DepthSamples::Single;
        let steam = SteamTexels::Apart;
        let fragment_of = |key| {
            let fragment = pipelines.specialize(key).fragment;
            fragment.expect("a fragment stage")
        };
        let lies_by_place = |key| fragment_of(key).shader_defs.contains(&BY_PLACE.into());
        for (world, by_place) in [(CloudWorld::Layers, false), (CloudWorld::Sea, true)] {
            let march = WeatherPipelineKey::March {
                samples,
                steam,
                world,
            };
            let upsample = WeatherPipelineKey::Upsample {
                samples,
                steam,
                world,
                target_format: HDR_FORMAT,
            };
            assert_eq!(lies_by_place(march), by_place, "the march");
            assert_eq!(lies_by_place(upsample), by_place, "the composite");
        }
        let alone = WeatherPipelineKey::SteamAlone { samples };
        assert!(lies_by_place(alone));
        assert_eq!(fragment_of(alone).targets.len(), 2, "steam and its depth");
    }

    #[test]
    fn a_surface_at_the_taps_depth_keeps_the_bilinear_blend() {
        let shares = [0.1, 0.2, 0.3, 0.4];
        let UpsamplePick::Blend(weights) = cloud_pick(250.0, &taps([250.0; 4], shares)) else {
            panic!("an equal-depth surface blends");
        };
        for (weight, share) in weights.iter().zip(shares) {
            assert!((weight - share).abs() < 1e-6, "{weights:?}");
        }
    }

    /// Places among the texels: across two tiles, on texel centres, between them and past them.
    const PLACES: [f32; 9] = [0.0, 0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.75, 7.5];

    /// A march wide enough that the windows of these tests reach no edge of it.
    const WIDE: UVec2 = UVec2::splat(64);

    /// The share of `window`'s weight that falls on texels starting at each of the four jitters.
    fn share_by_start(window: &[(IVec2, f32)]) -> [f32; 4] {
        let mut shares = [0.0; 4];
        for (texel, share) in window {
            let start = tile_jitter(texel.as_uvec2());
            let quarter = [0.125, 0.375, 0.625, 0.875]
                .iter()
                .position(|middle| *middle == start)
                .expect("a middle of a quarter");
            shares[quarter] += share;
        }
        shares
    }

    #[test]
    fn a_tile_starts_once_in_every_quarter_of_the_step_wherever_it_lies() {
        for corner in [UVec2::ZERO, UVec2::new(1, 0), UVec2::new(3, 5)] {
            let mut starts: Vec<f32> = [UVec2::ZERO, UVec2::X, UVec2::Y, UVec2::ONE]
                .iter()
                .map(|offset| tile_jitter(corner + *offset))
                .collect();
            starts.sort_by(f32::total_cmp);
            assert_eq!(starts, [0.125, 0.375, 0.625, 0.875], "from {corner}");
        }
    }

    /// The texels of the tile along one axis at `place`: two halfway between texels, else three.
    fn texels_along(place: f32) -> usize {
        if place.fract() == 0.5 { 2 } else { 3 }
    }

    #[test]
    fn every_pixel_takes_a_quarter_of_its_clouds_from_each_start() {
        for x in PLACES {
            for y in PLACES {
                let window = one_tile(Vec2::new(x, y) + 4.0, WIDE);
                let size = texels_along(x) * texels_along(y);
                assert_eq!(window.len(), size, "at {x} {y}");
                assert!(window.iter().all(|(_, share)| *share > 0.0), "at {x} {y}");
                for share in share_by_start(&window) {
                    assert!((share - 0.25).abs() < 1.0e-6, "at {x} {y}: {share}");
                }
            }
        }
    }

    /// A pixel's place among the texels of a march at `downscale`, as `upsample` computes it.
    fn place(pixel: u32, downscale: u32) -> f32 {
        let sampled = (0.5 * downscale as f32).floor() + 0.5;
        (pixel as f32 + 0.5 - sampled) / downscale as f32
    }

    #[test]
    fn the_screens_edges_take_a_quarter_from_each_start_too() {
        // The first and last columns and rows of even and odd windows, at Ultra's, High's and Low's
        // scale.
        for downscale in [2, 3, 4] {
            for size in [64, 65, 66, 67] {
                let texels = low_res_size(UVec2::splat(size), downscale);
                for pixel in [0, 1, 2, 3, size - 3, size - 2, size - 1] {
                    let (near_edge, inside) = (place(pixel, downscale), place(9, downscale));
                    for at in [Vec2::new(near_edge, inside), Vec2::new(inside, near_edge)] {
                        let window = one_tile(at, texels);
                        let case = format!("pixel {pixel} of {size} at 1/{downscale}: {window:?}");
                        let on_the_march = |(texel, _): &(IVec2, f32)| {
                            texel.cmpge(IVec2::ZERO).all() && texel.cmplt(texels.as_ivec2()).all()
                        };
                        assert!(window.iter().all(on_the_march), "{case}");
                        for share in share_by_start(&window) {
                            assert!((share - 0.25).abs() < 1.0e-6, "{case}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_four_texels_keep_their_bilinear_weights() {
        let window = four_texels(Vec2::new(3.25, 6.5));
        let expected = [
            (IVec2::new(3, 6), 0.375),
            (IVec2::new(4, 6), 0.125),
            (IVec2::new(3, 7), 0.375),
            (IVec2::new(4, 7), 0.125),
        ];
        assert_eq!(window, expected);
    }

    /// The taps of `window`, all marched to `depth`.
    fn level_taps(window: &[(IVec2, f32)], depth: f32) -> Vec<Tap> {
        window
            .iter()
            .map(|(_, share)| Tap {
                depth,
                share: *share,
            })
            .collect()
    }

    #[test]
    fn a_pixel_in_front_of_all_of_its_tile_gets_only_the_clouds_before_it() {
        let taps = level_taps(&one_tile(Vec2::new(3.25, 6.5), WIDE), 320.0);
        assert_eq!(cloud_pick(40.0, &taps), UpsamplePick::CloudsBeforeIt);
    }

    #[test]
    fn texels_at_the_pixels_depth_give_the_plain_filter_of_the_tile() {
        let window = one_tile(Vec2::new(3.25, 6.5), WIDE);
        let UpsamplePick::Blend(weights) = cloud_pick(250.0, &level_taps(&window, 250.0)) else {
            panic!("an equal-depth surface blends");
        };
        for (weight, (texel, share)) in weights.iter().zip(&window) {
            assert!((weight - share).abs() < 1.0e-6, "{texel}: {weight}");
        }
    }

    #[test]
    fn a_rail_takes_no_weightless_tap_for_its_own_surface() {
        // A High pixel halfway between columns 3 and 4: column 5, three pixels away, has no
        // weight. The pixel is a rail at 100 m, another part of the railing lies in column 5 and
        // every other texel marched to a background 30% farther. The background's cloud lies
        // behind the rail.
        let taps: Vec<Tap> = one_tile(Vec2::new(3.5, 6.25), WIDE)
            .iter()
            .map(|(texel, share)| Tap {
                depth: if texel.x == 5 { 100.0 } else { 130.0 },
                share: *share,
            })
            .collect();
        assert_eq!(cloud_pick(100.0, &taps), UpsamplePick::CloudsBeforeIt);
    }

    #[test]
    fn the_nearest_tap_stands_in_only_near_the_pixel_or_in_front_of_it() {
        // The steam's four texels keep a tap with no bilinear share, as before the tile filter:
        // at the pixel's depth it still stands in. The clouds' tile holds no such tap.
        let pick = steam_pick(
            100.0,
            &taps([300.0, 100.0, 300.0, 300.0], [1.0, 0.0, 0.0, 0.0]),
            0.0,
        );
        assert_eq!(pick, UpsamplePick::Nearest(1));
        // Sky through a railing: the texels marched to the rails, which lie in front of it.
        let pick = cloud_pick(NO_SURFACE, &taps([40.0, 42.0, 41.0, 39.0], [0.25; 4]));
        assert_eq!(pick, UpsamplePick::Nearest(1));
    }

    #[test]
    fn sky_through_a_railing_has_its_own_cloud_sea() {
        let rails = taps([40.0, 42.0, 41.0, 39.0], [0.25; 4]);
        let more_rails = [40.0; 16];
        assert_eq!(
            sea_pick(NO_SURFACE, &rails, &more_rails),
            UpsamplePick::CloudsBeforeIt
        );
        let one_texel_sees_it = taps([40.0, NO_SURFACE, 41.0, 39.0], [0.25; 4]);
        assert!(matches!(
            sea_pick(NO_SURFACE, &one_texel_sees_it, &more_rails),
            UpsamplePick::Blend(_)
        ));
    }

    #[test]
    fn sky_through_a_railing_takes_the_farther_texels_that_see_it_once_there_are_two() {
        let rails = taps([40.0, 42.0, 41.0, 39.0], [0.25; 4]);
        for (seeing, takes_them) in [(0, false), (1, false), (2, true), (16, true)] {
            let mut farther = [40.0; 16];
            farther[..seeing].fill(NO_SURFACE);

            let pick = sea_pick(NO_SURFACE, &rails, &farther);

            if !takes_them {
                assert_eq!(pick, UpsamplePick::CloudsBeforeIt, "{seeing} see the sky");
                continue;
            }
            let UpsamplePick::BlendFarther(weights) = pick else {
                panic!("{seeing} see the sky: {pick:?}");
            };
            let from_the_sky: f32 = weights[..seeing].iter().sum();
            assert!((from_the_sky - 1.0).abs() < 1.0e-6, "{seeing}: {weights:?}");
        }
    }

    #[test]
    fn a_rail_takes_no_farther_texel_of_the_bank_behind_it() {
        let bank = taps([130.0; 4], [0.25; 4]);
        assert_eq!(
            sea_pick(100.0, &bank, &[130.0; 16]),
            UpsamplePick::CloudsBeforeIt
        );
        assert!(matches!(
            sea_pick(100.0, &bank, &[100.0; 16]),
            UpsamplePick::BlendFarther(_)
        ));
    }

    #[test]
    fn a_thin_vine_takes_no_cloud_from_the_rock_a_little_behind_it() {
        // One texel marched to the vine, fifteen to rock 11% behind it: near enough in depth to
        // weigh two texels together, and too far to share the vine's clouds.
        let rock = taps([888.0; 4], [0.25; 4]);
        let mut farther = [888.0; 16];
        farther[0] = 800.0;
        assert_eq!(
            sea_pick(800.0, &rock, &farther),
            UpsamplePick::CloudsBeforeIt
        );
    }

    #[test]
    fn the_farther_texels_lie_outside_the_window_and_every_block_holds_each_start_once() {
        for (x, y) in (0_u8..64).map(|at| (at % 8, at / 8)) {
            let texel = Vec2::new(40.0, 30.0) + Vec2::new(f32::from(x), f32::from(y)) / 8.0;
            let window = one_tile(texel, WIDE);
            for block in farther_texels(texel) {
                let mut starts = block.map(|place| tile_jitter(place.as_uvec2()));
                starts.sort_by(f32::total_cmp);
                assert_eq!(starts, [0.125, 0.375, 0.625, 0.875], "{texel}: {block:?}");
                assert!(
                    window.iter().all(|(place, _)| !block.contains(place)),
                    "{texel}: {block:?} is in the window"
                );
            }
        }
    }

    const TILE_JITTER_SOURCE: &str = r"fn tile_jitter(pixel: vec2<u32>) -> f32 {
    let cell = pixel % 2u;
    return 0.25 * (f32((2u * cell.x + 3u * cell.y) % 4u) + 0.5);
}";

    const FOUR_TEXELS_SOURCE: &str = r"fn four_texels(texel: vec2<f32>) -> Window {
    let along = fract(texel);
    return Window(vec2<i32>(floor(texel)), vec2<i32>(2), 1.0 - along, 0.0, along);
}";

    const ONE_TILE_SOURCE: &str = r"fn one_tile(texel: vec2<f32>) -> Window {
    let past = fract(texel + 0.5);
    let first = vec2<i32>(floor(texel + 0.5)) - 1;
    let third = past > vec2<f32>(0.0);
    let size = select(vec2<i32>(2), vec2<i32>(3), third);
    let texels = low_size();
    let edge = clamp(first, vec2<i32>(0), texels - vec2<i32>(2));
    let folded = first != clamp(first, vec2<i32>(0), texels - size);
    return Window(
        select(first, edge, folded),
        select(size, vec2<i32>(2), folded),
        select(0.5 * (1.0 - past), vec2<f32>(0.5), folded),
        0.5,
        select(select(vec2<f32>(0.5), 0.5 * past, third), vec2<f32>(0.5), folded),
    );
}";

    const WINDOW_SHARE_SOURCE: &str = r"fn window_share(window: Window, offset: vec2<i32>) -> f32 {
    let inner = select(vec2<f32>(window.between), window.low, offset == vec2<i32>(0));
    let share = select(inner, window.high, offset == window.size - vec2<i32>(1));
    return share.x * share.y;
}";

    const TAP_AND_WEIGHT_SOURCE: &str = r"            let offset = vec2<i32>(x, y);
            let tap = clamp(window.first + offset, vec2<i32>(0), low_size - vec2<i32>(1));
            let value = textureLoad(source, kept_at(tap), 0);
            let signed_gap = (textureLoad(source_depth, kept_at(tap), 0).r - depth) / max(depth, 1.0);
            let gap = abs(signed_gap);
            let share = window_share(window, offset) * exp(-DEPTH_SHARPNESS * gap);";

    const GATHER_FARTHER_SOURCE: &str = r"fn gather_farther(texel: vec2<f32>, depth: f32) -> Farther {
    let last = low_size() - vec2<i32>(1);
    var blocks = array<vec2<i32>, 4>(vec2<i32>(-4, 0), vec2<i32>(3, 0), vec2<i32>(0, -4), vec2<i32>(0, 3));
    let near = vec2<i32>(floor(texel));
    var found = Farther(vec4<f32>(0.0), 0.0);
    for (var i = 0; i < 16; i++) {
        let tap = clamp(near + blocks[i / 4] + vec2<i32>(i % 2, (i / 2) % 2), vec2<i32>(0), last);
        let signed_gap = (textureLoad(marched_depth, kept_at(tap), 0).r - depth) / max(depth, 1.0);
        if signed_gap > FRONT_GAP_BOUND {
            continue;
        }
        let share = exp(-DEPTH_SHARPNESS * abs(signed_gap));
        found.blended += textureLoad(marched, kept_at(tap), 0) * share;
        found.weight += share;
    }
    return found;
}";

    const SEA_PICK_SOURCE: &str = r"@if(CLOUD_SEA)
fn cloud_pick(found: Gathered, texel: vec2<f32>, ndc: vec2<f32>, surface: f32, depth: f32) -> vec4<f32> {
    if found.front_gap > FRONT_GAP_BOUND || found.weight < LEAST_WEIGHT {
        let farther = gather_farther(texel, depth);
        if farther.weight >= FARTHER_LEAST_WEIGHT {
            return farther.blended / farther.weight;
        }
        return own_clouds(ndc, surface);
    }
    return found.blended / found.weight;
}";

    const SEES_NO_CLOUD_SOURCE: &str = r"@if(CLOUD_SEA)
fn sees_no_cloud(ndc: vec2<f32>, surface: f32) -> bool {
    let ray = camera_ray(ndc);
    let reach = sea_reach(ray, surface_distance(ray, ndc, surface));
    return reach.x >= reach.y;
}";

    const CLOUDS_AT_SOURCE: &str = r"fn clouds_at(texel: vec2<f32>, ndc: vec2<f32>, surface: f32, depth: f32) -> vec4<f32> {
    if sees_no_cloud(ndc, surface) {
        return CLEAR;
    }
    return cloud_pick(gather(marched, marched_depth, one_tile(texel), depth), texel, ndc, surface, depth);
}";

    const COMPOSITE_SOURCE: &str = r"@if(STEAM_APART)
fn composite(texel: vec2<f32>, ndc: vec2<f32>, surface: f32, depth: f32) -> vec4<f32> {
    let clouds = clouds_at(texel, ndc, surface, depth);
    let steam = steam_pick(gather(marched_steam, marched_steam_depth, four_texels(texel), depth), ndc, surface);
    return over(steam, clouds);
}
@else
fn composite(texel: vec2<f32>, ndc: vec2<f32>, surface: f32, depth: f32) -> vec4<f32> {
    if any(weather.layer_weights > vec4<f32>(0.0)) {
        return clouds_at(texel, ndc, surface, depth);
    }
    return steam_pick(gather(marched, marched_depth, four_texels(texel), depth), ndc, surface);
}";

    /// Whole, so that no resolution can leave it before the filters.
    const UPSAMPLE_SOURCE: &str = r"fn upsample(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let full = vec2<u32>(position.xy);
    let full_size = textureDimensions(depth_texture);
    let ndc = pixel_ndc(full, full_size);
    let surface = textureLoad(depth_texture, vec2<i32>(full), 0);
    let depth = view_depth(ndc, surface);

    // The march sampled full pixel `low * scale + scale / 2` in whole numbers, whose centre is half
    // a pixel on.
    let scale = weather.low_res.z;
    let texel = (position.xy - vec2<f32>(floor(0.5 * scale) + 0.5)) / scale;
    return composite(texel, ndc, surface, depth);
}";

    /// The shaders' lines that the mirrors repeat with their literals: the clouds' tile of starts,
    /// the two windows, a tap's weight, and which filter every pixel takes at which place.
    #[test]
    fn the_shaders_keep_the_filters_numbers() {
        let march = shader_source(MARCH_SHADER);
        assert!(march.contains(TILE_JITTER_SOURCE), "{TILE_JITTER_SOURCE}");
        let upsample = shader_source(UPSAMPLE_SHADER);
        for lines in [
            FOUR_TEXELS_SOURCE,
            ONE_TILE_SOURCE,
            WINDOW_SHARE_SOURCE,
            TAP_AND_WEIGHT_SOURCE,
            GATHER_FARTHER_SOURCE,
            SEA_PICK_SOURCE,
            SEES_NO_CLOUD_SOURCE,
            CLOUDS_AT_SOURCE,
            COMPOSITE_SOURCE,
            UPSAMPLE_SOURCE,
        ] {
            assert!(upsample.contains(lines), "{lines}");
        }
    }

    #[test]
    fn the_shaders_keep_the_rust_constants() {
        // Both ways: every listed constant has its value in the shader, and every `const NAME: f32`
        // in the shader is listed, so a constant added to either side fails until it is mirrored.
        let march_constants = [&MARCH_CONSTANTS[..], &STEAM_CONSTANTS[..]].concat();
        for (shader, mirrored) in [
            (MARCH_SHADER, &march_constants[..]),
            (UPSAMPLE_SHADER, &UPSAMPLE_CONSTANTS[..]),
        ] {
            let listed: std::collections::BTreeSet<String> = mirrored
                .iter()
                .map(|(name, _)| (*name).to_owned())
                .collect();
            assert_eq!(
                shader_check::f32_const_names(&shader_source(shader)),
                listed,
                "{shader}"
            );
        }
        let march = shader_source(MARCH_SHADER);
        for (name, value) in march_constants {
            assert_eq!(shader_check::f32_const(&march, name), Some(value), "{name}");
        }
        let upsample = shader_source(UPSAMPLE_SHADER);
        for (name, value) in UPSAMPLE_CONSTANTS {
            assert_eq!(
                shader_check::f32_const(&upsample, name),
                Some(value),
                "{name}"
            );
        }
    }

    #[test]
    fn the_uniform_matches_the_shared_shader_struct() {
        assert_eq!(
            shader_check::struct_fields(&shader_source(MARCH_SHADER), "Weather"),
            WeatherUniform::FIELDS
        );
        let upsample = shader_source(UPSAMPLE_SHADER);
        assert!(
            shader_check::struct_fields(&upsample, "Weather").is_empty(),
            "the upsample imports the struct, it keeps no copy"
        );
        assert!(upsample.contains("import super::home_weather::"));
    }

    #[test]
    fn the_bank_and_the_steam_share_one_wind() {
        let march = shader_source(MARCH_SHADER);
        let [x, y, z] = BANK_WIND.to_array();
        let declared = format!("const BANK_WIND: vec3<f32> = vec3<f32>({x}, {y:.1}, {z});");
        assert!(march.contains(&declared), "{declared}");
        assert!(march.contains("let wind = BANK_WIND * time;"));
        assert_eq!(march.matches("1.17").count(), 1, "the wind is written once");
    }

    #[test]
    fn the_uniform_is_laid_out_as_the_shader_reads_it() {
        let wgsl = shader_check::validate(
            MARCH_SHADER,
            &shader_source(MARCH_SHADER),
            DepthSamples::Single,
            SteamTexels::Shared,
            CloudWorld::Layers,
        )
        .expect("the march shader");
        let module = naga::front::wgsl::parse_str(&wgsl).expect("the compiled WGSL");
        let spans: Vec<u64> = module
            .global_variables
            .iter()
            .filter(|(_, variable)| variable.space == naga::AddressSpace::Uniform)
            .filter_map(|(_, variable)| match module.types[variable.ty].inner {
                naga::TypeInner::Struct { span, .. } => Some(u64::from(span)),
                _ => None,
            })
            .collect();
        assert_eq!(spans, [WeatherUniform::min_size().get()]);
    }

    /// The type and byte offset of the member `name` of the struct `of`.
    fn member(
        module: &naga::Module,
        of: naga::Handle<naga::Type>,
        name: &str,
    ) -> (naga::Handle<naga::Type>, usize) {
        let naga::TypeInner::Struct { members, .. } = &module.types[of].inner else {
            panic!("the parent of {name} is no struct");
        };
        let found = members
            .iter()
            .find(|member| member.name.as_deref() == Some(name))
            .unwrap_or_else(|| panic!("the shader has no member {name}"));
        (found.ty, found.offset as usize)
    }

    /// The element type and stride of the array `of`.
    fn element(
        module: &naga::Module,
        of: naga::Handle<naga::Type>,
    ) -> (naga::Handle<naga::Type>, usize) {
        let naga::TypeInner::Array { base, stride, .. } = module.types[of].inner else {
            panic!("not an array");
        };
        (base, stride as usize)
    }

    fn four_words(bytes: &[u8], offset: usize) -> [[u8; 4]; 4] {
        std::array::from_fn(|word| {
            let start = offset + 4 * word;
            bytes[start..start + 4].try_into().expect("four bytes")
        })
    }

    /// Writes the shipped vents as the GPU gets them and reads every field back by its name in
    /// the shader, so fields that are swapped on either side read each other's values.
    #[test]
    fn every_field_of_the_vents_sits_where_the_shader_reads_it() {
        let scratch = Scratch::new("steam-layout");
        let (mut app, _) = city_app(&scratch, &[(STEAM_SETTING, "high")]);
        let steam = the_weather(&mut app).steam.expect("the steam");
        let uniform = steam.uniform.for_view(Vec3::NEG_Y, CompositeTarget::Hdr);
        let mut written = encase::UniformBuffer::new(Vec::<u8>::new());
        written.write(&uniform).expect("the uniform");
        let bytes = written.into_inner();

        let wgsl = shader_check::validate(
            MARCH_SHADER,
            &shader_source(MARCH_SHADER),
            DepthSamples::Single,
            SteamTexels::Shared,
            CloudWorld::Layers,
        )
        .expect("the march shader");
        let module = naga::front::wgsl::parse_str(&wgsl).expect("the compiled WGSL");
        let weather = module
            .global_variables
            .iter()
            .find(|(_, variable)| variable.space == naga::AddressSpace::Uniform)
            .map(|(_, variable)| variable.ty)
            .expect("the weather uniform");
        let (steam, _) = member(&module, weather, "steam");
        let (_, counts_at) = member(&module, steam, "counts");
        let (vents, vents_at) = member(&module, steam, "vents");
        let (vent, stride) = element(&module, vents);
        let (_, mouth_at) = member(&module, vent, "mouth");
        let (_, plume_at) = member(&module, vent, "plume");

        let counts = [4_u32, 48, 0, 0].map(u32::to_le_bytes);
        assert_eq!(four_words(&bytes, counts_at), counts);
        let (_, thinning_at) = member(&module, steam, "thinning");
        let from_above = [1.0_f32, 0.0, 0.3, 1.9].map(f32::to_le_bytes);
        assert_eq!(four_words(&bytes, thinning_at), from_above);
        let shipped: [([f32; 4], [f32; 4]); 2] = [
            ([300.94, 40.477, 69.43, 1.462], [90.0, 0.0, 0.0, 0.0]),
            ([306.18, 39.797, 75.16, 1.462], [84.0, 0.0, 0.0, 0.0]),
        ];
        for (index, (mouth, plume)) in shipped.into_iter().enumerate() {
            let at = vents_at + index * stride;
            assert_eq!(
                four_words(&bytes, at + mouth_at),
                mouth.map(f32::to_le_bytes),
                "vent {index}: mouth"
            );
            assert_eq!(
                four_words(&bytes, at + plume_at),
                plume.map(f32::to_le_bytes),
                "vent {index}: plume"
            );
        }
    }

    // ---- The workshop steam ------------------------------------------------------------------

    /// A test's Settings file with `rows`, live Home's golden light off, and Clouds off unless
    /// `rows` set them.
    fn row_settings(scratch: &Scratch, rows: &[(&str, &str)]) {
        let todays_sky = (!rows.iter().any(|(key, _)| *key == CLOUDS_SETTING))
            .then_some((CLOUDS_SETTING, "off"));
        let lines: String = [("gfx_home_look", "off")]
            .iter()
            .chain(&todays_sky)
            .chain(rows)
            .map(|(key, value)| format!("game.{key} = {value}\n"))
            .collect();
        std::fs::write(scratch.0.join("settings.txt"), lines).expect("a settings file");
    }

    /// The rows of a player who switched the steam off; with no row it is High.
    const STEAM_OFF: &[(&str, &str)] = &[(STEAM_SETTING, "off")];

    /// A shown city root: the tests have no city files.
    fn show_a_city(app: &mut App) -> Entity {
        let city = app
            .world_mut()
            .spawn((CityRoot, Transform::default(), Visibility::Visible))
            .id();
        app.update();
        app.update();
        city
    }

    /// The Rock City preview with `rows` set, under a city of its own.
    fn city_app(scratch: &Scratch, rows: &[(&str, &str)]) -> (App, Entity) {
        row_settings(scratch, rows);
        let mut app = launch_app_with(scratch, &["--rock-city"], |_| {});
        app.update();
        let city = show_a_city(&mut app);
        (app, city)
    }

    fn choose_steam(app: &mut App, choice: &str) {
        app.world_mut().write_message(SetGameValue {
            key: STEAM_SETTING.into(),
            value: choice.into(),
        });
        app.update();
        app.update();
    }

    fn set_visibility(app: &mut App, entity: Entity, visibility: Visibility) {
        app.world_mut().entity_mut(entity).insert(visibility);
        app.update();
        app.update();
    }

    #[test]
    fn the_steam_row_comes_after_clouds_and_gardens() {
        let scratch = Scratch::new("steam-row-order");
        let mut app = rock_city_app(&scratch, None);
        let text = app.world().resource::<HomeText>().clone();
        let line = |key: &str| text.line(key).to_owned();
        let steam = line("steam.quality_label");
        let expected = [
            line("weather.clouds_label"),
            line("gardens.quality_label"),
            steam.clone(),
            "Apply".to_owned(),
            "Back".to_owned(),
        ];
        open_the_game_tab(&mut app, &steam);
        let order: Vec<String> = screen_texts_around(&mut app, &steam)
            .into_iter()
            .filter(|line| expected.contains(line))
            .collect();
        assert_eq!(order, expected);
    }

    #[test]
    fn the_steam_shows_with_clouds_off_and_marches_no_cloud_layer() {
        let scratch = Scratch::new("steam-clouds-off");
        let mut app = live_city_app(&scratch, &[(STEAM_SETTING, "high")]);
        let camera = active_perspective_camera(&mut app);
        let weather = the_weather(&mut app);
        assert_eq!(weather.clouds, None);
        assert_eq!(
            weather.steam.map(|march| march.quality),
            Some(SteamQuality::High)
        );
        assert_eq!(weather.weights(), LayerWeights::NONE);
        assert_eq!(weather.downscale(), 2);
        let entity = app.world().entity(camera);
        assert!(!entity.contains::<Hdr>() && entity.contains::<DepthPrepass>());
        assert_eq!(logged(&app, VisitLine::Fading), 0);
    }

    #[test]
    fn while_the_seas_maps_load_the_pass_draws_the_steam_as_with_clouds_off() {
        let scratch = Scratch::new("steam-before-the-sea");
        let rows = [(CLOUDS_SETTING, "ultra"), (STEAM_SETTING, "high")];
        let (mut app, _) = city_app(&scratch, &rows);
        let whole = the_weather(&mut app).extracted();
        assert_eq!(CloudWorld::of(&whole), CloudWorld::Sea);
        assert_eq!(SteamTexels::of(&whole), SteamTexels::Apart);

        let mut waiting = whole;
        waiting.leave_the_sea_out();
        choose_clouds(&mut app, "off");
        let off = the_weather(&mut app).extracted();
        assert!(!waiting.draws_nothing());
        assert_eq!(waiting.clouds, off.clouds);
        assert_eq!(waiting.steam, off.steam);
        assert_eq!(waiting.weights, off.weights);
        assert_eq!(waiting.downscale, off.downscale);
        assert_eq!(CloudWorld::of(&waiting), CloudWorld::Layers);
        assert_eq!(SteamTexels::of(&waiting), SteamTexels::Shared);
    }

    #[test]
    fn what_the_sea_alone_misses_is_reported_for_the_clouds_alone() {
        let scratch = Scratch::new("steam-beside-a-missing-map");
        let rows = [(CLOUDS_SETTING, "ultra"), (STEAM_SETTING, "high")];
        let (mut app, _) = city_app(&scratch, &rows);
        let mut waiting = the_weather(&mut app).extracted();
        waiting.leave_the_sea_out();
        for of_the_sea in [NoDraw::SeaNotResident, NoDraw::SeaPipelineFailed] {
            assert_eq!(waiting.kept_back_by(of_the_sea), "Clouds Ultra");
        }
        let of_the_pass = waiting.kept_back_by(NoDraw::BillowsNotResident);
        assert_eq!(of_the_pass, "Clouds Ultra and Workshop steam High");
    }

    #[test]
    fn without_steam_a_waiting_sea_leaves_nothing_to_draw() {
        let scratch = Scratch::new("no-steam-before-the-sea");
        let rows = [(CLOUDS_SETTING, "ultra"), (STEAM_SETTING, "off")];
        let (mut app, _) = city_app(&scratch, &rows);
        let mut waiting = the_weather(&mut app).extracted();
        assert!(!waiting.draws_nothing());
        waiting.leave_the_sea_out();
        assert!(waiting.draws_nothing());
    }

    #[test]
    fn the_pass_marches_at_the_finer_of_what_the_clouds_and_the_steam_ask() {
        let scratch = Scratch::new("steam-downscale");
        let rows = [(CLOUDS_SETTING, "low"), (STEAM_SETTING, "low")];
        let (mut app, _) = city_app(&scratch, &rows);
        assert_eq!(the_weather(&mut app).downscale(), 4);
        choose_steam(&mut app, "high");
        assert_eq!(the_weather(&mut app).downscale(), 2);
        assert_eq!(the_weather(&mut app).quality(), CloudQuality::Low);
    }

    #[test]
    fn the_sea_follows_the_render_scale_whatever_the_steam_asks() {
        let scratch = Scratch::new("sea-downscale");
        let rows = [(CLOUDS_SETTING, "ultra"), (STEAM_SETTING, "high")];
        let (mut app, _) = city_app(&scratch, &rows);
        assert!(the_weather(&mut app).steam.is_some());
        assert_eq!(the_weather(&mut app).downscale(), 2);
        app.insert_resource(WantedSize::scaled_by(1.5));
        app.update();
        assert_eq!(the_weather(&mut app).downscale(), 3);
        choose_steam(&mut app, "low");
        assert_eq!(the_weather(&mut app).downscale(), 3);
    }

    /// Live Home with `rows` set, under a city of its own.
    fn live_city_app(scratch: &Scratch, rows: &[(&str, &str)]) -> App {
        row_settings(scratch, rows);
        let mut app = live_home_app(scratch, |_| {});
        app.update();
        show_a_city(&mut app);
        app
    }

    /// What the renderer draws `camera` into, in an app that has been given a render world
    /// ([`renderer::attach_to_built`]).
    fn draw_a_frame_and_read_picture(app: &mut App, camera: Entity) -> ViewPicture {
        renderer::draw_a_frame_of(app, camera);
        let entity = app
            .world()
            .get::<RenderEntity>(camera)
            .expect("a synced camera")
            .id();
        let render = app.sub_app(RenderApp).world();
        ViewPicture::of(
            render
                .get::<ExtractedView>(entity)
                .expect("a view")
                .target_format,
            render.get::<ExtractedCamera>(entity).expect("a camera"),
        )
    }

    /// The game's pipelines, without their shaders.
    fn shader_less_pipelines(app: &mut App) -> WeatherPipelines {
        if !app.world().contains_resource::<Assets<Shader>>() {
            app.init_asset::<Shader>();
        }
        WeatherPipelines {
            single: WeatherLayouts::new(DepthSamples::Single),
            multi: WeatherLayouts::new(DepthSamples::Multi),
            fullscreen: FullscreenShader::from_world(app.world_mut()),
            march_shader: Handle::default(),
            sea_shader: Handle::default(),
            upsample_shader: Handle::default(),
            sea: sea::bind_group_layout(),
        }
    }

    /// The colour target the game's upsample pipeline is built with for a view of `format`.
    fn upsample_target(app: &mut App, format: TextureFormat) -> ColorTargetState {
        let pipelines = shader_less_pipelines(app);
        let key = WeatherPipelineKey::Upsample {
            samples: DepthSamples::Multi,
            steam: SteamTexels::Shared,
            world: CloudWorld::Layers,
            target_format: format,
        };
        let fragment = pipelines
            .specialize(key)
            .fragment
            .expect("a fragment stage");
        fragment.targets[0].clone().expect("a colour target")
    }

    #[test]
    fn only_the_clouds_and_the_look_bring_hdr_and_the_composite_takes_the_views_format() {
        let steam: &[(&str, &str)] = &[(STEAM_SETTING, "high")];
        let taa: &[(&str, &str)] = &[(STEAM_SETTING, "high"), (ANTIALIASING_KEY, "taa")];
        let clouds: &[(&str, &str)] = &[(CLOUDS_SETTING, "high"), (STEAM_SETTING, "off")];
        let both = [(CLOUDS_SETTING, "high"), (STEAM_SETTING, "high")];
        let smaa: &[(&str, &str)] = &[(STEAM_SETTING, "high"), (ANTIALIASING_KEY, "smaa")];
        let display = TextureFormat::Rgba8UnormSrgb;
        let scratches = ["steam", "clouds", "both", "rock", "smaa"]
            .map(|case| Scratch::new(&format!("steam-format-{case}")));
        let cases = [
            (
                "steam only, TAA",
                live_city_app(&scratches[0], taa),
                HDR_FORMAT,
            ),
            (
                "steam only, SMAA",
                live_city_app(&scratches[4], smaa),
                display,
            ),
            (
                "clouds only",
                live_city_app(&scratches[1], clouds),
                HDR_FORMAT,
            ),
            ("both", live_city_app(&scratches[2], &both), HDR_FORMAT),
            ("Rock City", city_app(&scratches[3], steam).0, HDR_FORMAT),
        ];
        for (case, mut app, expected) in cases {
            let camera = active_perspective_camera(&mut app);
            assert_eq!(weather_cameras(&mut app), [camera], "{case}");
            renderer::attach_to_built(&mut app);
            let format = draw_a_frame_and_read_picture(&mut app, camera).format;
            assert_eq!(format, expected, "{case}");
            let target = upsample_target(&mut app, format);
            assert_eq!(target.format, expected, "{case}");
            assert_eq!(target.blend, Some(COMPOSITE), "{case}");
        }
    }

    #[test]
    fn the_clouds_bring_hdr_to_showing_steam_and_take_it_away_again() {
        let scratch = Scratch::new("steam-clouds-toggle");
        let mut app = live_city_app(&scratch, &[(STEAM_SETTING, "high")]);
        let camera = active_perspective_camera(&mut app);
        let carried = |app: &App| {
            let entity = app.world().entity(camera);
            [
                entity.contains::<Hdr>(),
                entity.contains::<WeatherNeedsHdr>(),
            ]
        };
        for _ in 0..2 {
            assert_eq!(carried(&app), [false; 2]);
            choose_clouds(&mut app, "high");
            assert_eq!(carried(&app), [true; 2]);
            choose_clouds(&mut app, "off");
            assert!(the_weather(&mut app).steam.is_some());
        }
    }

    #[test]
    fn steam_gives_display_colour_wherever_nothing_tonemaps_the_picture() {
        let march = SteamVents::builtin_march(SteamQuality::High);
        let level = Vec3::NEG_Z;
        let linear = steam_for(Some(march), HDR_PICTURE, level);
        let display = steam_for(Some(march), SRGB_PICTURE, level);
        assert_eq!(linear, march.uniform);
        assert_eq!(
            display,
            march.uniform.for_view(level, CompositeTarget::Display)
        );
        assert_ne!(display, linear);
        assert_eq!(steam_for(Some(march), TAA_PICTURE, level), display);
        assert_eq!(steam_for(None, HDR_PICTURE, level), SteamUniform::default());
    }

    #[test]
    fn the_steam_takes_the_colour_the_cameras_hdr_asks_for_whatever_the_edges() {
        let march = SteamVents::builtin_march(SteamQuality::High);
        let level = Vec3::NEG_Z;
        let rows = [
            ("smaa", "off", "off", CompositeTarget::Display),
            ("taa", "off", "off", CompositeTarget::Display),
            ("taa", "high", "off", CompositeTarget::Hdr),
            ("taa", "off", "on", CompositeTarget::Hdr),
        ];
        for (antialiasing, clouds, look, expected) in rows {
            let case = format!("{antialiasing}, clouds {clouds}, golden light {look}");
            let scratch = Scratch::new(&format!("steam-target-{antialiasing}-{clouds}-{look}"));
            let lines = format!(
                "game.{ANTIALIASING_KEY} = {antialiasing}\ngame.clouds = {clouds}\n\
                 game.gfx_home_look = {look}\n"
            );
            std::fs::write(scratch.0.join("settings.txt"), lines).expect("a settings file");
            let mut app = live_home_app(&scratch, |_| {});
            app.update();
            show_a_city(&mut app);
            let camera = active_perspective_camera(&mut app);
            renderer::attach_to_built(&mut app);

            let picture = draw_a_frame_and_read_picture(&mut app, camera);

            assert_eq!(CompositeTarget::of(picture), Some(expected), "{case}");
            assert_eq!(
                steam_for(Some(march), picture, level),
                march.uniform.for_view(level, expected),
                "{case}"
            );
            let target = upsample_target(&mut app, picture.format);
            assert_eq!(target.format, picture.format, "{case}");
        }
    }

    #[test]
    fn both_drawing_paths_thin_the_steam_alike_under_a_camera_that_looks_down() {
        let march = SteamVents::builtin_march(SteamQuality::High);
        let down = Vec3::NEG_Y;
        let linear = steam_for(Some(march), HDR_PICTURE, down);
        let display = steam_for(Some(march), SRGB_PICTURE, down);
        assert_eq!(linear, march.uniform.for_view(down, CompositeTarget::Hdr));
        assert_eq!(
            display,
            march.uniform.for_view(down, CompositeTarget::Display)
        );
        assert_ne!(linear, march.uniform);
        let level = steam_for(Some(march), SRGB_PICTURE, Vec3::NEG_Z);
        assert_ne!(display, level);
    }

    #[test]
    fn steam_alone_draws_on_live_homes_depth_prepass_and_brings_no_hdr_with_f6_off() {
        let scratch = Scratch::new("steam-hdr-prepass");
        row_settings(&scratch, STEAM_OFF);
        let mut app = live_home_app(&scratch, |_| {});
        app.update();
        show_a_city(&mut app);
        tap(&mut app, KeyCode::F6);
        app.update();
        let camera = active_perspective_camera(&mut app);
        let carried = |app: &App| {
            let entity = app.world().entity(camera);
            [
                entity.contains::<HomeWeather>(),
                entity.contains::<Hdr>(),
                entity.contains::<WeatherNeedsHdr>(),
                entity.contains::<DepthPrepass>(),
            ]
        };
        let the_plans = [false, false, false, true];
        assert_eq!(carried(&app), the_plans);
        for _ in 0..2 {
            choose_steam(&mut app, "high");
            assert_eq!(carried(&app), [true, false, false, true]);
            choose_steam(&mut app, "off");
            assert_eq!(carried(&app), the_plans);
        }
    }

    /// Whether the camera carries the weather, an `Hdr`, the weather's need of it, a depth prepass
    /// and the sky's mark on that prepass.
    fn pass_and_holdings(app: &App, camera: Entity) -> [bool; 5] {
        let entity = app.world().entity(camera);
        [
            entity.contains::<HomeWeather>(),
            entity.contains::<Hdr>(),
            entity.contains::<WeatherNeedsHdr>(),
            entity.contains::<DepthPrepass>(),
            entity.contains::<SkyDepthPrepass>(),
        ]
    }

    fn skies(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query::<&SkyRoot>().iter(world).count()
    }

    #[test]
    fn in_rock_city_with_f6_off_the_steam_uses_the_looks_hdr_and_prepass_and_leaves_them() {
        let scratch = Scratch::new("steam-rock-city-f6");
        let (mut app, _) = city_app(&scratch, STEAM_OFF);
        tap(&mut app, KeyCode::F6);
        app.update();
        assert_eq!(skies(&mut app), 0, "F6 takes the sky away");
        let camera = active_perspective_camera(&mut app);
        let the_looks = [false, true, false, true, false];
        assert_eq!(pass_and_holdings(&app, camera), the_looks);
        for _ in 0..2 {
            choose_steam(&mut app, "high");
            assert_eq!(
                pass_and_holdings(&app, camera),
                [true, true, false, true, false]
            );
            choose_steam(&mut app, "off");
            assert_eq!(pass_and_holdings(&app, camera), the_looks);
        }
    }

    /// F3 back takes the look's `Hdr` off (`graphics.rs`), and the steam brings none of its own.
    /// The depth prepass stays: live Home's camera has its own.
    #[test]
    fn steam_with_f6_off_keeps_its_prepass_and_only_the_looks_hdr_through_f3_and_back() {
        let scratch = Scratch::new("steam-f3-f6");
        row_settings(&scratch, STEAM_OFF);
        let mut app = live_home_playtest_app(&scratch, |_| {});
        app.update();
        show_a_city(&mut app);
        tap(&mut app, KeyCode::F6);
        app.update();
        choose_steam(&mut app, "high");
        let camera = active_perspective_camera(&mut app);
        let carried = |app: &App| pass_and_holdings(app, camera)[..2].to_vec();
        let has_depth = |app: &App| app.world().entity(camera).contains::<DepthPrepass>();

        let views = [
            ("live Home", false),
            ("Rock City", true),
            ("live Home again", false),
        ];
        for (view, hdr) in views {
            app.update();
            assert_eq!(skies(&mut app), 0, "{view}");
            assert_eq!(carried(&app), [true, hdr], "{view}");
            assert!(has_depth(&app), "{view}");
            tap(&mut app, KeyCode::F3);
        }
        choose_steam(&mut app, "off");
        tap(&mut app, KeyCode::F3);
        assert_eq!(
            pass_and_holdings(&app, camera),
            [false, false, false, true, false]
        );
    }

    #[test]
    fn the_steam_leaves_with_the_city_and_comes_back_with_it() {
        let scratch = Scratch::new("steam-city");
        let (mut app, city) = city_app(&scratch, &[(STEAM_SETTING, "high")]);
        assert_eq!(weather_cameras(&mut app).len(), 1);

        set_visibility(&mut app, city, Visibility::Hidden);
        assert!(weather_cameras(&mut app).is_empty());
        set_visibility(&mut app, city, Visibility::Visible);
        assert_eq!(weather_cameras(&mut app).len(), 1);
    }

    #[test]
    fn f2_leaves_the_steam_moving_in_live_home_and_in_rock_city() {
        let scratch = Scratch::new("steam-f2");
        row_settings(&scratch, &[(STEAM_SETTING, "high")]);
        let mut app = live_home_playtest_app(&scratch, |_| {});
        app.update();
        show_a_city(&mut app);
        for view in ["live Home", "Rock City"] {
            let camera = weather_cameras(&mut app);
            assert_eq!(camera.len(), 1, "{view}");
            let at_the_start = *app.world().resource::<DistrictBlocks>();
            let after_f2 = match at_the_start {
                DistrictBlocks::Shown => DistrictBlocks::Hidden,
                DistrictBlocks::Hidden => DistrictBlocks::Shown,
            };
            for blocks in [after_f2, at_the_start] {
                tap(&mut app, KeyCode::F2);
                app.update();
                assert_eq!(*app.world().resource::<DistrictBlocks>(), blocks, "{view}");
                assert_eq!(weather_cameras(&mut app), camera, "{view}: {blocks:?}");
                assert_the_clock_runs(&mut app, view);
            }
            tap(&mut app, KeyCode::F3);
            app.update();
        }
    }

    #[test]
    fn no_pass_rides_the_camera_while_nothing_is_wanted() {
        let scratch = Scratch::new("steam-nothing");
        let (mut app, _) = city_app(&scratch, STEAM_OFF);
        assert!(weather_cameras(&mut app).is_empty(), "both rows are off");

        let scratch = Scratch::new("steam-no-city");
        let mut app = rock_city_app(&scratch, Some("off"));
        choose_steam(&mut app, "high");
        assert!(weather_cameras(&mut app).is_empty(), "no city shows");
    }

    #[test]
    fn an_unknown_steam_value_is_the_default_and_reported_once_a_visit() {
        let scratch = Scratch::new("steam-unknown");
        let (mut app, _) = city_app(&scratch, &[(STEAM_SETTING, "thick")]);
        assert_eq!(steam_quality(&mut app), Some(SteamQuality::DEFAULT));
        assert_eq!(logged(&app, VisitLine::UnknownSteam), 1);
    }

    /// The quality of the steam the pass is asked to march, if any.
    fn steam_quality(app: &mut App) -> Option<SteamQuality> {
        let world = app.world_mut();
        let mut weathers = world.query::<&HomeWeather>();
        weathers
            .iter(world)
            .find_map(|weather| weather.steam.map(|march| march.quality))
    }

    fn assert_steam_at_entry(case: &str, rows: &[(&str, &str)], expected: Option<SteamQuality>) {
        let scratch = Scratch::new(&format!("steam-default-{case}"));
        let (mut app, _) = city_app(&scratch, rows);
        assert_eq!(steam_quality(&mut app), expected, "{case}");
    }

    #[test]
    fn a_player_with_no_stored_value_gets_high_steam_and_a_stored_off_or_low_stays() {
        assert_steam_at_entry("none", &[], Some(SteamQuality::High));
        assert_steam_at_entry("off", STEAM_OFF, None);
        let low = [(STEAM_SETTING, "low")];
        assert_steam_at_entry("low", &low, Some(SteamQuality::Low));
    }

    fn clock_seconds(app: &App) -> f32 {
        app.world().resource::<WeatherClock>().seconds()
    }

    fn assert_the_clock_runs(app: &mut App, when: &str) {
        let before = clock_seconds(app);
        app.update();
        app.update();
        assert!(clock_seconds(app) > before, "{when}: the clock stood");
    }

    fn assert_the_clock_holds(app: &mut App, when: &str) {
        app.update();
        let held = clock_seconds(app);
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(
            clock_seconds(app).to_bits(),
            held.to_bits(),
            "{when}: the clock ran"
        );
    }

    #[test]
    fn the_clock_runs_with_no_pass_and_pause_settings_and_reduce_motion_hold_it() {
        let scratch = Scratch::new("steam-clock");
        let (mut app, _) = city_app(&scratch, STEAM_OFF);
        assert!(weather_cameras(&mut app).is_empty(), "no clouds, no steam");
        assert_the_clock_runs(&mut app, "Clouds and Steam off, nothing on the camera");

        tap(&mut app, KeyCode::Escape);
        assert_the_clock_holds(&mut app, "Pause");
        tap(&mut app, KeyCode::Escape);
        assert_the_clock_runs(&mut app, "after Pause");

        app.world_mut().write_message(OpenSettings);
        app.update();
        assert_the_clock_holds(&mut app, "Settings");
        tap(&mut app, KeyCode::Escape);
        assert_the_clock_runs(&mut app, "after Settings");

        app.world_mut().write_message(SetReduceMotion(true));
        app.update();
        assert_the_clock_holds(&mut app, "Reduce Motion");
        app.world_mut().write_message(SetReduceMotion(false));
        app.update();
        assert_the_clock_runs(&mut app, "after Reduce Motion");
    }

    #[test]
    fn f4_changes_the_light_of_steam_with_no_clouds() {
        let scratch = Scratch::new("steam-f4");
        let (mut app, _) = city_app(&scratch, &[(STEAM_SETTING, "high")]);
        let original = the_weather(&mut app).steam_light();
        key(&mut app, KeyCode::F4, ButtonState::Pressed);
        app.update();
        let dawn = the_weather(&mut app).steam_light();
        assert!(dawn.x < original.x, "{original} then {dawn}");
    }

    #[test]
    fn the_brighter_days_leave_the_steam_the_studys_light() {
        let scratch = Scratch::new("steam-light");
        let (mut app, _) = city_app(&scratch, &[(STEAM_SETTING, "high")]);
        let mut weather = the_weather(&mut app);
        for (daylight, sun, ambient) in [
            (1.0, 1.0, 1.0),
            (0.5, 0.54, 0.675),
            (0.0, NIGHT_SUN_SHARE, NIGHT_AMBIENT_SHARE),
        ] {
            weather.daylight = daylight;
            let expected = Vec4::new(sun, ambient, 1.0 - daylight, 0.0);
            let found = weather.steam_light();
            assert!(found.abs_diff_eq(expected, 1.0e-6), "{daylight}: {found}");
        }

        let march = shader_source(MARCH_SHADER);
        for read in [
            "STEAM_AMBIENT * weather.steam_light.y",
            "STEAM_SUNLIGHT * weather.steam_light.x",
        ] {
            assert!(march.contains(read), "{read}");
        }
    }

    #[test]
    fn the_steam_takes_the_evenings_colour() {
        let scratch = Scratch::new("steam-evening");
        let (mut app, _) = city_app(&scratch, &[(STEAM_SETTING, "high")]);
        let mut weather = the_weather(&mut app);
        for daylight in [0.0, 0.3, 0.5, 1.0] {
            weather.daylight = daylight;
            assert_eq!(weather.extracted().evening, evening_light(daylight));
        }
    }

    /// How often a camera lost and gained its `Hdr` and its depth prepass.
    #[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
    struct Handovers {
        hdr_removed: u32,
        hdr_added: u32,
        prepass_removed: u32,
        prepass_added: u32,
    }

    fn count_handovers(app: &mut App) {
        app.init_resource::<Handovers>()
            .add_observer(|_: On<Remove<Hdr>>, mut seen: ResMut<Handovers>| seen.hdr_removed += 1)
            .add_observer(|_: On<Add<Hdr>>, mut seen: ResMut<Handovers>| seen.hdr_added += 1)
            .add_observer(|_: On<Remove<DepthPrepass>>, mut seen: ResMut<Handovers>| {
                seen.prepass_removed += 1;
            })
            .add_observer(|_: On<Add<DepthPrepass>>, mut seen: ResMut<Handovers>| {
                seen.prepass_added += 1;
            });
    }

    /// The steam came on over the look's parts: F3 back takes the look's `Hdr` away, and the
    /// prepass it draws on stays where it is.
    #[test]
    fn steam_first_switched_on_in_rock_city_keeps_the_prepass_and_drops_hdr() {
        let scratch = Scratch::new("steam-rock-city-first");
        row_settings(&scratch, STEAM_OFF);
        let mut app = live_home_playtest_app(&scratch, |_| {});
        app.update();
        show_a_city(&mut app);
        tap(&mut app, KeyCode::F6);
        tap(&mut app, KeyCode::F3);
        app.update();
        choose_steam(&mut app, "high");
        let camera = active_perspective_camera(&mut app);
        assert_eq!(
            pass_and_holdings(&app, camera),
            [true, true, false, true, false],
            "Rock City: the look's Hdr and prepass"
        );
        count_handovers(&mut app);

        key(&mut app, KeyCode::F3, ButtonState::Pressed);
        app.update();
        key(&mut app, KeyCode::F3, ButtonState::Released);
        for frame in 0..5 {
            let [weather, _, _, prepass, _] = pass_and_holdings(&app, camera);
            assert!(weather && prepass, "frame {frame} after F3");
            app.update();
        }

        assert_eq!(
            pass_and_holdings(&app, camera),
            [true, false, false, true, false]
        );
        let once = Handovers {
            hdr_removed: 1,
            hdr_added: 0,
            prepass_removed: 0,
            prepass_added: 0,
        };
        assert_eq!(*app.world().resource::<Handovers>(), once);
    }

    #[test]
    fn every_shader_validates_on_the_desktop_def_set() {
        for (shader, worlds) in [
            // Beside the sea its steam alone.
            (MARCH_SHADER, &[CloudWorld::Layers, CloudWorld::Sea][..]),
            (SEA_SHADER, &[CloudWorld::Sea][..]),
            (CLEAR_SKY_SHADER, &[CloudWorld::Sea][..]),
            (UPSAMPLE_SHADER, &[CloudWorld::Layers, CloudWorld::Sea][..]),
        ] {
            let source = shader_source(shader);
            for &world in worlds {
                for samples in [DepthSamples::Single, DepthSamples::Multi] {
                    for steam in [SteamTexels::Shared, SteamTexels::Apart] {
                        let checked =
                            shader_check::validate(shader, &source, samples, steam, world);
                        if let Err(error) = checked {
                            panic!("{shader} ({samples:?}, {steam:?}, {world:?}): {error}");
                        }
                    }
                }
            }
        }
    }

    /// The game sets the name for the shelves alone. Here both of the file's entries stand.
    #[test]
    fn the_shelves_shader_validates() {
        let source = shader_source(CLEAR_SKY_SHADER);
        let with_shelves = source.replace("@if(OUTLYING_LAND)", "");
        assert_ne!(with_shelves, source, "the shelves' entry is gone");
        shader_check::validate(
            CLEAR_SKY_SHADER,
            &with_shelves,
            DepthSamples::Single,
            SteamTexels::Shared,
            CloudWorld::Sea,
        )
        .unwrap_or_else(|error| panic!("{error}"));
    }

    #[test]
    fn a_broken_shader_fails_the_check() {
        let source = shader_source(MARCH_SHADER);
        let broken = source.replace("fn cloud_bank(", "fn cloud_banks(");
        assert_ne!(broken, source, "the function to rename is gone");
        let checked = shader_check::validate(
            MARCH_SHADER,
            &broken,
            DepthSamples::Single,
            SteamTexels::Shared,
            CloudWorld::Layers,
        );
        assert!(checked.is_err());
    }

    #[test]
    fn the_billows_come_through_git_byte_for_byte() {
        let attributes = std::fs::read_to_string(asset("art/home/.gitattributes")).unwrap();
        assert!(
            attributes
                .lines()
                .any(|line| line.trim() == "*.rgba8 binary"),
            "{attributes}"
        );
        assert!(
            BILLOWS.ends_with(".rgba8"),
            "the binary rule covers {BILLOWS}"
        );

        let bytes = std::fs::read(asset(BILLOWS)).unwrap();
        assert_eq!(bytes.len(), BILLOWS_BYTES);
        assert_eq!(format!("{:x}", Sha256::digest(&bytes)), BILLOWS_SHA256);

        let sources = std::fs::read_to_string(asset("art/home/SOURCES.md")).unwrap();
        assert!(
            sources.contains(BILLOWS_SHA256),
            "SOURCES.md names the sha256"
        );
        assert!(
            !names_an_absolute_local_path(&sources),
            "SOURCES.md names no local path"
        );
    }

    /// True when a word of the text starts an absolute local path (`/home/`, `/tmp/` or `~/`).
    /// A repo-relative path such as `crates/aetherfall/src/home/art/weather.rs` is not one.
    fn names_an_absolute_local_path(text: &str) -> bool {
        const LOCAL_ROOTS: [&str; 3] = ["/home/", "/tmp/", "~/"];
        text.split_whitespace().any(|word| {
            let word = word.trim_start_matches(['`', '(', '[', '<', '"', '\'']);
            LOCAL_ROOTS.iter().any(|root| word.starts_with(root))
        })
    }

    #[test]
    fn only_an_absolute_path_counts_as_a_local_path() {
        assert!(!names_an_absolute_local_path(
            "Used by `crates/aetherfall/src/home/art/weather.rs` and assets/shaders/home_weather.wesl."
        ));
        assert!(names_an_absolute_local_path(
            "Study: /home/someone/study/noise.py"
        ));
        assert!(names_an_absolute_local_path("Study: (`/tmp/study`)"));
        assert!(names_an_absolute_local_path("Study: ~/study"));
    }

    #[test]
    fn the_billows_load_as_a_repeating_volume() {
        let image = billows_image(vec![0_u8; BILLOWS_BYTES]).unwrap();
        assert_eq!(image.texture_descriptor.size.width, BILLOWS_SIDE);
        assert_eq!(
            image.texture_descriptor.size.depth_or_array_layers,
            BILLOWS_SIDE
        );
        assert_eq!(image.texture_descriptor.dimension, TextureDimension::D3);
        let ImageSampler::Descriptor(sampler) = &image.sampler else {
            panic!("the billows need their own repeating sampler");
        };
        assert_eq!(sampler.address_mode_w, ImageAddressMode::Repeat);

        assert!(
            billows_image(vec![0_u8; 16]).is_err(),
            "a pointer file is refused"
        );
    }

    /// The weather shaders compiled offline the way Bevy's shader cache compiles a `.wesl`
    /// asset: conditional translation with the pipeline's shader defs as feature flags, the
    /// imports of the march's and the sea's modules resolved from the assets, then naga's
    /// validator. It proves that they build, not that they look right or that the GPU accepts them.
    mod shader_check {
        use std::{borrow::Cow, collections::BTreeSet};

        use wesl::{
            CompileOptions,
            resolver::VirtualResolver,
            syntax::{ModulePath, PathOrigin},
        };

        use super::{
            BY_PLACE, CLEAR_SKY_SHADER, CloudWorld, DepthSamples, MARCH_SHADER, SEA_SHADER,
            SteamTexels, shader_source,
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

        /// What the clear sky reads of Bevy's view, in place of Bevy's own module.
        const BEVYS_VIEW: &str = "
            struct View { world_position: vec3<f32> }
            @group(0) @binding(0) var<uniform> view: View;
        ";

        fn bevys_view() -> ModulePath {
            ModulePath {
                origin: PathOrigin::Package("bevy_pbr".to_owned()),
                components: ["render", "mesh_view_bindings"].map(str::to_owned).to_vec(),
            }
        }

        /// Compiles `source` (the asset at `path`) for a depth prepass of `samples` and the
        /// steam's texels `steam`, with the clouds of `world`, validates it and returns the WGSL.
        /// The march's, the sea's and the clear sky's modules are there to import, as in the game.
        pub(super) fn validate(
            path: &str,
            source: &str,
            samples: DepthSamples,
            steam: SteamTexels,
            world: CloudWorld,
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
            options.features.flags.insert(
                "MULTISAMPLED".into(),
                (samples == DepthSamples::Multi).into(),
            );
            options
                .features
                .flags
                .insert("STEAM_APART".into(), (steam == SteamTexels::Apart).into());
            options
                .features
                .flags
                .insert("CLOUD_SEA".into(), (world == CloudWorld::Sea).into());
            options
                .features
                .flags
                .insert(BY_PLACE.into(), (world == CloudWorld::Sea).into());
            let root = asset_module(path);
            let mut resolver = VirtualResolver::new();
            for module in [MARCH_SHADER, SEA_SHADER, CLEAR_SKY_SHADER] {
                resolver.add_module(asset_module(module), Cow::Owned(shader_source(module)));
            }
            resolver.add_module(bevys_view(), Cow::Borrowed(BEVYS_VIEW));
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

        /// The field names of `struct name { ... }` in a shader, in order; none without it.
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

        /// The name of every `const NAME: f32` the shader declares.
        pub(super) fn f32_const_names(source: &str) -> BTreeSet<String> {
            // Sees one spelling only, `const NAME: f32 = value;` on one line, the one both shaders
            // use. A constant without its type, or with `f32=`, would slip past the guard.
            source
                .lines()
                .filter_map(|line| {
                    let declaration = line.trim().strip_prefix("const ")?;
                    let (name, rest) = declaration.split_once(':')?;
                    rest.trim_start()
                        .starts_with("f32 =")
                        .then(|| name.trim().to_owned())
                })
                .collect()
        }

        /// The value of `const name: f32 = value;` in a shader.
        pub(super) fn f32_const(source: &str, name: &str) -> Option<f32> {
            let declaration = format!("const {name}: f32 = ");
            source.lines().find_map(|line| {
                let value = line.trim().strip_prefix(&declaration)?;
                value.strip_suffix(';')?.parse().ok()
            })
        }
    }
}
