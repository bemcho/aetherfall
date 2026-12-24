//! Clouds Ultra: one great sea of clouds round Rock City, with the towers of a ring far out and an
//! upper cloud that closes in the storm (`assets/shaders/home_cloud_sea.wesl`). It takes the place
//! of every layer of `home_weather.wesl` and rides in the same pass (`weather.rs`): this file has
//! what is the sea's own.
//!
//! - **What the sea needs each frame** is one uniform, [`SeaUniform`], and six maps
//!   ([`SeaMaps`], baked by `tools/bake_cloud_sea.py`). [`HeldSea`] keeps them from the first sea
//!   until the Clouds row leaves Ultra, so they are still on the GPU after a battle.
//! - **One sun.** The light comes from Home's own sun, wherever it stands, with the colours of the
//!   hour ([`SeaLight`]). The storm ([`Storm`]) takes it away and closes the clouds ([`Weather`]).
//! - **The sky behind** is `clear_sky.rs`. Far cloud takes the colour of its gradient.
//! - **Wind.** The drift and the ring's turn are added up over time ([`SeaMotion`]), so a wind that
//!   freshens never moves what has drifted already. Pause, Settings and Reduce Motion hold them.
//! - **The outline map** belongs to one city release. With another city the sea is drawn without
//!   the fog under the island and the island's shadow, and a warning says so once.
//! - **By hand**, with `--agent-playtest`: [`STORM_KEY`] steps the storm.

use std::f64::consts::TAU;

use bevy::{
    asset::RenderAssetUsages,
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
use gt_settings::{ReduceMotion, SettingsSystems, settings_closed};

use super::{
    CloudQuality, CloudsRow, HomeWeather, MarchBudget, WeatherClock,
    by_turns::SeaMoment,
    clear_sky::{ByHour, ClearSkyUniform, PlainSkyUniform, by_hour, overcast_share},
    follow_the_daylight,
    lightning::{Glow, LightningWorld},
    smoothstep,
    spells::CityClouds,
};
use crate::{
    AppState, GameFlags,
    home::{
        art::{
            city::INSTALLED,
            storm::{SeaDrawn, Storm},
        },
        preview_light::PreviewSun,
        table_light_consumers,
    },
    pause::pause_closed,
};

pub(super) const SEA_SHADER: &str = "shaders/home_cloud_sea.wesl";

/// With `--agent-playtest`, steps the storm from fair to full by quarters and back to fair.
const STORM_KEY: KeyCode = KeyCode::Numpad3;
const STORM_STEP: f32 = 0.25;

/// The SHA-256 of `heights.bin` in the city release that `outline.ktx2` was baked from. The bake
/// prints it.
const OUTLINE_CITY_PIN: &str = "9c9e82f7c53e113a714d51e49fbf792aacc246042755d293ee56c1644c67f6a6";

/// The march's budget for a picture of `picture_scale` pixels per window pixel along each side: the
/// sea keeps its steps in its shader, and is marched at half the window. A larger picture smooths
/// the edges of the city; clouds have none to smooth.
pub(super) fn budget(picture_scale: f32) -> MarchBudget {
    let downscale = if picture_scale >= 2.0 {
        4
    } else if picture_scale >= 1.5 {
        3
    } else {
        2
    };
    MarchBudget {
        downscale,
        ..default()
    }
}

pub(super) fn add(app: &mut App) {
    app.init_resource::<Storm>()
        .init_resource::<SeaMotion>()
        .init_resource::<HeldSea>()
        .init_resource::<SeaDrawn>()
        // In every state: Settings can take Ultra away in a battle too.
        .add_systems(PreUpdate, let_the_maps_go.after(SettingsSystems::Apply))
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

pub(super) fn is_agent_playtest(flags: Option<Res<GameFlags>>) -> bool {
    flags.is_some_and(|flags| flags.0.agent_playtest)
}

fn change_by_hand(keys: Res<ButtonInput<KeyCode>>, mut storm: ResMut<Storm>) {
    if keys.just_pressed(STORM_KEY) {
        *storm = stepped(*storm);
        info!("Home weather: storm {:.2}", storm.share());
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
pub(super) struct SeaMotion {
    pub(super) drift_m: DVec2,
    pub(super) turn: f64,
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
    // The clouds over the city bring no wind of their own.
    let wind = Weather::at(*storm, CityClouds::NONE).wind;
    motion.advance(time.delta_secs_f64(), f64::from(wind));
}

// ---- From fair weather to the storm ----------------------------------------------------------

/// How closed the upper cloud is while clouds shade the city: enough to say where the shade comes
/// from (chosen on pictures, 23/12/2026).
const CLOSED_OVER_THE_CITY: f32 = 0.35;

/// What the storm, and a clouded day over the city, make of the clouds: every number that shapes them.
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
    fn at(storm: Storm, clouds: CityClouds) -> Self {
        let s = storm.share();
        let closed = smoothstep(0.1, 1.0, s).max(CLOSED_OVER_THE_CITY * clouds.strength);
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

/// A sunlit top, the sky on a high top, and what is left in the valleys.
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

/// The clouds' own shades in the storm at noon: slate on a high top, blue-black in the valleys, and
/// under the closed upper cloud.
const SLATE_SKY: Vec3 = Vec3::new(0.042, 0.056, 0.085);
const SLATE_LOW: Vec3 = Vec3::new(0.004, 0.007, 0.015);
const SLATE_UNDER: Vec3 = Vec3::new(0.044, 0.064, 0.105);
/// Of the sky's light, what is left under the thin upper cloud of fair weather.
const FAIR_UNDER_SHARE: f32 = 0.75;

/// The light of an hour in a storm of some strength.
#[derive(Clone, Copy, Debug, PartialEq)]
struct SeaLight {
    sun: Vec3,
    sky: Vec3,
    low: Vec3,
    under: Vec3,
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
        }
    }
}

/// About what the fog under the island sends to the eye in fair weather (`fog_colour`).
#[cfg(test)]
pub(super) fn fog_light(daylight: f32) -> Vec3 {
    let light = SeaLight::at(daylight, Storm::default());
    0.4 * light.sun + 0.8 * light.sky
}

/// The light on the land far out as a share of a fair noon's, for which it is painted: that of the
/// sea's own tops.
fn land_light(daylight: f32, storm: Storm) -> Vec3 {
    let on_a_top = |light: SeaLight| light.sun + light.sky;
    on_a_top(SeaLight::at(daylight, storm)) / on_a_top(SeaLight::at(1.0, Storm::default()))
}

/// What the storm `s` leaves of the sun's light on the clouds: 9.5 percent at last, and greyer.
fn storm_sun(fair: Vec3, s: f32) -> Vec3 {
    let grey = fair.element_sum() / 3.0 * Vec3::new(0.98, 1.0, 1.06);
    let greyed = fair.lerp(grey, 0.6 * smoothstep(0.0, 0.9, s));
    greyed * (1.0 - 0.905 * smoothstep(0.0, 0.95, s))
}

// ---- The uniform -----------------------------------------------------------------------------

/// Keep in step with `struct Sea` in `home_cloud_sea.wesl`, which says what each field holds.
#[derive(ShaderType, Clone, Copy, Debug, PartialEq)]
struct SeaUniform {
    sun: Vec4,
    sun_rgb: Vec4,
    sky_rgb: Vec4,
    low_rgb: Vec4,
    under_rgb: Vec4,
    plain: PlainSkyUniform,
    drift_turn: Vec4,
    storm_keys: Vec4,
    time_growth: Vec4,
    density: Vec4,
    air: Vec4,
    flash: Vec4,
    flash_rgb: Vec4,
}

/// What one frame of the sea is made from.
#[derive(Clone, Copy, Debug)]
struct SeaFrame {
    to_sun: Vec3,
    daylight: f32,
    storm: Storm,
    clouds: CityClouds,
    motion: SeaMotion,
    clock_s: f32,
    knows_the_island: bool,
    glow: Glow,
}

impl SeaFrame {
    /// The sky behind the clouds of this frame.
    fn clear_sky(&self) -> ClearSkyUniform {
        let weather = Weather::at(self.storm, self.clouds);
        ClearSkyUniform::at(self.to_sun, self.daylight, self.storm).over_land(
            land_light(self.daylight, self.storm),
            weather.haze_m,
            weather.closed,
        )
    }

    fn uniform(&self) -> SeaUniform {
        let light = SeaLight::at(self.daylight, self.storm);
        let weather = Weather::at(self.storm, self.clouds);
        let drift = self.motion.drift_m.as_vec2();
        let (turn_sin, turn_cos) = self.motion.turn.sin_cos();
        SeaUniform {
            sun: self.to_sun.extend(overcast_share(self.storm)),
            sun_rgb: light.sun.extend(0.0),
            sky_rgb: light.sky.extend(0.0),
            low_rgb: light.low.extend(0.0),
            under_rgb: light.under.extend(0.0),
            plain: PlainSkyUniform::at(self.daylight),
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
                0.0,
                f32::from(u8::from(self.knows_the_island)),
                0.0,
            ),
            flash: Vec4::new(
                self.glow.place.x,
                self.glow.cores.x,
                self.glow.place.y,
                self.glow.reach_m,
            ),
            flash_rgb: self.glow.light.extend(self.glow.cores.y),
        }
    }
}

// ---- The maps --------------------------------------------------------------------------------

/// The maps of the march, in the order of their bindings.
#[derive(Clone, Debug)]
struct SeaMaps {
    heads: Handle<Image>,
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
            cloud_map: map("cloud_map", ImageAddressMode::Repeat),
            tops: map("tops", ImageAddressMode::ClampToEdge),
            deck: map("deck", ImageAddressMode::ClampToEdge),
            extra: map("extra", ImageAddressMode::ClampToEdge),
            outline: map("outline", ImageAddressMode::ClampToEdge),
        }
    }

    fn all(&self) -> [&Handle<Image>; 6] {
        [
            &self.heads,
            &self.cloud_map,
            &self.tops,
            &self.deck,
            &self.extra,
            &self.outline,
        ]
    }

    #[cfg(test)]
    fn all_the_same(map: &Handle<Image>) -> Self {
        let [heads, cloud_map, tops, deck, extra, outline] = std::array::from_fn(|_| map.clone());
        Self {
            heads,
            cloud_map,
            tops,
            deck,
            extra,
            outline,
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

/// What became of the cloud sea in a frame of the render world.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum SeaFate {
    /// No view asked for it, or a map or a pipeline of it is still to come.
    #[default]
    Awaited,
    Drawn,
    /// A pipeline of it can never be made.
    Failed,
}

/// The sea's maps, held while the Clouds row is Ultra, with what became of the sea since they came.
#[derive(Resource, Debug, Default)]
pub(super) struct HeldSea(Option<SeaSoFar>);

#[derive(Debug)]
struct SeaSoFar {
    maps: SeaMaps,
    fate: SeaFate,
}

impl HeldSea {
    /// The held maps, which start to load here if there are none.
    fn maps(&mut self, server: &AssetServer) -> SeaMaps {
        let sea = self.0.get_or_insert_with(|| SeaSoFar {
            maps: SeaMaps::load(server),
            fate: SeaFate::default(),
        });
        sea.maps.clone()
    }

    /// Takes note of the last finished frame. One without the sea, as in a battle or while a new
    /// pipeline compiles, takes nothing back from a sea that was drawn.
    pub(super) fn hear_of(&mut self, frame: SeaFate) {
        if let Some(sea) = &mut self.0
            && frame != SeaFate::Awaited
        {
            sea.fate = frame;
        }
    }

    fn was_drawn(&self) -> bool {
        self.fate() == SeaFate::Drawn
    }

    pub(super) fn has_failed(&self) -> bool {
        self.fate() == SeaFate::Failed
    }

    fn fate(&self) -> SeaFate {
        self.0.as_ref().map_or(SeaFate::Awaited, |sea| sea.fate)
    }
}

/// Lets the maps, and the storm's light with them, go as soon as the Clouds row leaves Ultra.
fn let_the_maps_go(clouds: CloudsRow, mut held: ResMut<HeldSea>, mut drawn: ResMut<SeaDrawn>) {
    if held.0.is_some() && !clouds.asks_for_the_sea() {
        held.0 = None;
        drawn.set_if_neq(SeaDrawn(false));
    }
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
    clear_sky: ClearSkyUniform,
    /// None in a headless app without images.
    maps: Option<SeaMaps>,
}

impl CloudSea {
    /// Whether the maps can all come: none has failed to load. A headless app loads none.
    pub(super) fn can_be_drawn(&self, server: &AssetServer) -> bool {
        self.maps.as_ref().is_some_and(|maps| {
            let failed = |map: &Handle<Image>| server.load_state(map).is_failed();
            !maps.all().into_iter().any(failed)
        })
    }

    /// Whether every map has arrived on the GPU.
    pub(super) fn is_on_the_gpu(&self, images: &RenderAssets<GpuImage>) -> bool {
        self.maps.as_ref().is_some_and(|maps| {
            let has_arrived = |map: &Handle<Image>| images.get(map).is_some();
            maps.all().into_iter().all(has_arrived)
        })
    }

    /// Gives the sea `map` in the place of each of its own.
    #[cfg(test)]
    pub(super) fn wait_for(&mut self, map: &Handle<Image>) {
        self.maps = Some(SeaMaps::all_the_same(map));
    }

    /// What decides how much of the march this picture renews.
    pub(super) fn moment(&self) -> SeaMoment {
        let sea = &self.uniform;
        SeaMoment {
            clock_s: sea.time_growth.x,
            drift_m: sea.drift_turn.truncate().truncate(),
            is_flashing: sea.flash.y + sea.flash_rgb.w > 0.0,
            light: [sea.sun_rgb, sea.sky_rgb, sea.low_rgb, sea.under_rgb].map(Vec4::truncate),
            to_sun: sea.sun.truncate(),
            storm: sea.time_growth.w,
            closed: sea.density.w,
        }
    }

    /// The sky behind this sea, in the light of the same moment.
    pub(super) fn clear_sky(&self) -> ClearSkyUniform {
        self.clear_sky
    }
}

/// What the sea reads of the world each frame.
#[derive(SystemParam)]
pub(super) struct SeaWorld<'w, 's> {
    storm: Res<'w, Storm>,
    clouds: Res<'w, CityClouds>,
    motion: Res<'w, SeaMotion>,
    clock: Res<'w, WeatherClock>,
    suns: Query<'w, 's, &'static Transform, With<PreviewSun>>,
    lightning: LightningWorld<'w>,
}

impl SeaWorld<'_, '_> {
    fn frame(&self, daylight: f32) -> SeaFrame {
        SeaFrame {
            // Home spawns its sun with its camera. Without one the light falls from above.
            to_sun: self.suns.single().map_or(Vec3::Y, |sun| *sun.back()),
            daylight,
            storm: *self.storm,
            clouds: *self.clouds,
            motion: *self.motion,
            clock_s: self.clock.seconds(),
            knows_the_island: outline_belongs_to(INSTALLED.heights_pin),
            glow: self.lightning.glow(daylight),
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
    ),
    Or<(With<HomeWeather>, With<CloudSea>)>,
>;

/// Puts the sea on the camera whose weather is Ultra, renews it every frame, takes it off every
/// other camera, and says whether its sky stands.
pub(super) fn carry_the_sea(
    mut commands: Commands,
    world: SeaWorld,
    server: Res<AssetServer>,
    images: Option<Res<Assets<Image>>>,
    mut held: ResMut<HeldSea>,
    mut drawn: ResMut<SeaDrawn>,
    mut cameras: WeatherCameras,
) {
    let mut is_carried = false;
    for (camera, weather, sea) in &mut cameras {
        let Some(weather) = weather.filter(|weather| shows_the_sea(weather)) else {
            if sea.is_some() {
                commands.entity(camera).remove::<CloudSea>();
            }
            continue;
        };
        is_carried = true;
        let frame = world.frame(weather.daylight);
        let (uniform, clear_sky) = (frame.uniform(), frame.clear_sky());
        if let Some(mut sea) = sea {
            sea.uniform = uniform;
            sea.clear_sky = clear_sky;
            continue;
        }
        if !outline_belongs_to(INSTALLED.heights_pin) {
            warn_once!(
                "Home weather: the cloud sea's outline map belongs to another city release; no \
                 fog under the island and no island shadow on the clouds"
            );
        }
        let maps = images.as_ref().map(|_| held.maps(&server));
        commands.entity(camera).insert(CloudSea {
            uniform,
            clear_sky,
            maps,
        });
    }
    drawn.set_if_neq(SeaDrawn(is_carried && held.was_drawn()));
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
pub(super) mod tests {
    use std::path::PathBuf;

    use gt_settings::{OpenSettings, ReduceMotion, SetGameValue};
    use sha2::{Digest, Sha256};

    use super::{super::CLOUDS_SETTING, *};
    use crate::{
        home::layout::{builtin_table, table_orbit},
        tests::{Scratch, launch_app_with, tap},
    };

    const NOON: f32 = 1.0;

    pub(in super::super) fn asset(path: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets")
            .join(path)
    }

    fn shader() -> String {
        std::fs::read_to_string(asset(SEA_SHADER)).expect("the shader file")
    }

    /// The fields of `struct name` in the shader `source`, in order.
    pub(in super::super) fn shader_fields(source: &str, name: &str) -> Vec<String> {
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
    pub(in super::super) fn rust_fields(value: &impl std::fmt::Debug) -> Vec<String> {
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
            clouds: CityClouds::NONE,
            motion: SeaMotion::default(),
            clock_s: 0.0,
            knows_the_island: true,
            glow: Glow::NONE,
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
        assert_eq!(rust_fields(&uniform), shader_fields(&shader(), "Sea"));
    }

    #[test]
    fn the_light_is_that_of_the_approved_pictures() {
        // Printed by the study's own code at noon, in half a storm at dusk and in a full one at night.
        for (daylight, storm, [sun, sky, low, under]) in [
            (
                1.0,
                0.0,
                [
                    [5.3, 5.0, 4.8],
                    [0.35, 0.42, 0.55],
                    [0.105, 0.13, 0.195],
                    [0.2625, 0.315, 0.4125],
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
                ],
            ),
        ] {
            let light = SeaLight::at(daylight, Storm::at(storm));
            assert_rgb(light.sun, sun, "sun");
            assert_rgb(light.sky, sky, "sky");
            assert_rgb(light.low, low, "low");
            assert_rgb(light.under, under, "under");
        }
    }

    #[test]
    fn a_clouded_day_closes_the_upper_cloud_a_little_and_leaves_the_sea_alone() {
        let clouded = CityClouds {
            strength: 1.0,
            width: 1.0,
        };
        let fair = Weather::at(Storm::default(), CityClouds::NONE);
        let day = Weather::at(Storm::default(), clouded);
        assert_eq!(day.closed, CLOSED_OVER_THE_CITY);
        assert_eq!(
            (day.wind, day.cover_m, day.tall, day.sea_extinction),
            (fair.wind, fair.cover_m, fair.tall, fair.sea_extinction)
        );
        let full = Storm::at(1.0);
        assert_eq!(
            Weather::at(full, clouded),
            Weather::at(full, CityClouds::NONE)
        );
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
    fn the_shader_gets_the_lightnings_place_reach_light_and_cores() {
        let glow = Glow {
            place: Vec2::new(1.0, 3.0),
            reach_m: 90.0,
            light: Vec3::new(0.5, 0.7, 1.0),
            cores: Vec2::new(0.9, 0.6),
        };
        let uniform = SeaFrame {
            glow,
            ..frame(NOON, Storm::default())
        }
        .uniform();
        assert_eq!(uniform.flash, Vec4::new(1.0, 0.9, 3.0, 90.0));
        assert_eq!(uniform.flash_rgb, Vec4::new(0.5, 0.7, 1.0, 0.6));
    }

    #[test]
    fn the_turns_hear_of_the_clock_the_wind_the_flash_the_light_and_the_storm() {
        let moment_of = |frame: SeaFrame| {
            let sea = CloudSea {
                uniform: frame.uniform(),
                clear_sky: frame.clear_sky(),
                maps: None,
            };
            sea.moment()
        };
        let fair = frame(NOON, Storm::default());
        let calm = moment_of(fair);
        assert!(!calm.is_flashing);
        for cores in [Vec2::X, Vec2::Y] {
            let glow = Glow { cores, ..fair.glow };
            assert!(moment_of(SeaFrame { glow, ..fair }).is_flashing, "{cores}");
        }
        assert_eq!(moment_of(frame(NOON, Storm::at(0.25))).storm, 0.25);
        assert_ne!(moment_of(frame(0.5, Storm::default())).light, calm.light);
        let mut later = SeaFrame {
            clock_s: 3.0,
            to_sun: Vec3::X,
            clouds: CityClouds {
                strength: 1.0,
                width: 1.0,
            },
            ..fair
        };
        later.motion.advance(3.0, 1.0);
        let later = moment_of(later);
        assert_eq!((later.clock_s, later.to_sun), (3.0, Vec3::X));
        assert_eq!(later.closed, CLOSED_OVER_THE_CITY);
        assert_ne!(later.drift_m, calm.drift_m);
    }

    #[test]
    fn a_flash_reaches_the_cameras_sea_and_leaves_it_again() {
        let scratch = Scratch::new("cloud-sea-flash");
        let mut app = launched_at_ultra(&scratch);
        let cores = |app: &mut App| {
            let world = app.world_mut();
            let sea = world.query::<&CloudSea>().single(world).expect("one sea");
            [sea.uniform.flash.y, sea.uniform.flash_rgb.w]
        };
        assert_eq!(cores(&mut app), [0.0; 2]);
        super::super::lightning::strike(&mut app);
        app.update();
        assert!(cores(&mut app)[0] > 0.0);

        app.insert_resource(ReduceMotion {
            setting: true,
            ..default()
        });
        app.update();
        assert_eq!(cores(&mut app), [0.0; 2]);
    }

    /// At Ultra the computed sky hides the distant lightning, at every other setting this one is not
    /// there: never both at once.
    #[test]
    fn the_lightning_in_the_fog_shows_at_no_setting_that_shows_the_distant_one() {
        for clouds in ["off", "low", "high"] {
            let scratch = Scratch::new(&format!("cloud-sea-no-flash-{clouds}"));
            let rows = format!("game.gfx_home_look = off\ngame.clouds = {clouds}\n");
            std::fs::write(scratch.0.join("settings.txt"), rows).expect("a settings file");
            let mut app = launched(&scratch, &["--rock-city"]);
            super::super::lightning::strike(&mut app);
            app.update();
            let world = app.world_mut();
            assert_eq!(
                world.query::<&CloudSea>().iter(world).count(),
                0,
                "{clouds}"
            );
        }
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
                let [before, after] = [at(step - 1), at(step)]
                    .map(|s| Weather::at(Storm::at(s), CityClouds::NONE).ring_keys());
                assert!((after.element_sum() - 1.0).abs() < 1.0e-5, "{after}");
                assert!((after - before).abs().max_element() < 0.02, "{after}");
            }
        }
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
    fn the_land_far_out_is_painted_for_a_fair_noon_and_darkens_from_there() {
        let light = |daylight, storm| land_light(daylight, Storm::at(storm));
        assert_eq!(light(NOON, 0.0), Vec3::ONE);
        let [dusk, night] = [0.5, 0.0].map(|daylight| light(daylight, 0.0));
        assert!(dusk.x > dusk.z, "the dusk is warm: {dusk}");
        assert!(night.x < night.z, "the night is cool: {night}");
        for daylight in [0.0, 0.5, NOON] {
            let fair = light(daylight, 0.0).element_sum();
            let storm = light(daylight, 1.0).element_sum();
            assert!(
                storm > 0.0 && storm < fair,
                "{storm} at daylight {daylight}"
            );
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

    /// The game as [`launched`], with the Clouds row at Ultra.
    fn launched_at_ultra(scratch: &Scratch) -> App {
        let rows = "game.gfx_home_look = off\ngame.clouds = ultra\n";
        std::fs::write(scratch.0.join("settings.txt"), rows).expect("a settings file");
        launched(scratch, &["--rock-city"])
    }

    fn choose_clouds_off(app: &mut App) {
        app.world_mut().write_message(SetGameValue {
            key: CLOUDS_SETTING.into(),
            value: "off".into(),
        });
        app.update();
    }

    fn ids(maps: &SeaMaps) -> [AssetId<Image>; 6] {
        maps.all().map(Handle::id)
    }

    fn held_maps(app: &App) -> Option<[AssetId<Image>; 6]> {
        let held = app.world().resource::<HeldSea>();
        held.0.as_ref().map(|sea| ids(&sea.maps))
    }

    fn carried_maps(app: &mut App) -> [AssetId<Image>; 6] {
        let world = app.world_mut();
        let mut seas = world.query::<&CloudSea>();
        let sea = seas.single(world).expect("one camera carries the sea");
        ids(sea.maps.as_ref().expect("the app has images"))
    }

    #[test]
    fn the_maps_stay_through_a_battle_and_f6_while_the_row_is_ultra() {
        let scratch = Scratch::new("cloud-sea-maps-stay");
        let mut app = launched_at_ultra(&scratch);
        let maps = held_maps(&app).expect("Ultra holds the maps");
        assert_eq!(carried_maps(&mut app), maps);
        for (key, place) in [(KeyCode::F9, "the battle"), (KeyCode::F6, "F6")] {
            tap(&mut app, key);
            assert_eq!(held_maps(&app), Some(maps), "in {place}");
            tap(&mut app, key);
            assert_eq!(carried_maps(&mut app), maps, "after {place}");
        }
    }

    #[test]
    fn leaving_ultra_lets_the_maps_go_in_home_and_in_a_battle() {
        let scratch = Scratch::new("cloud-sea-maps-go");
        for in_battle in [false, true] {
            let mut app = launched_at_ultra(&scratch);
            app.world_mut()
                .resource_mut::<HeldSea>()
                .hear_of(SeaFate::Drawn);
            app.update();
            assert_eq!(app.world().resource::<SeaDrawn>(), &SeaDrawn(true));
            if in_battle {
                tap(&mut app, KeyCode::F9);
                assert!(held_maps(&app).is_some());
            }
            choose_clouds_off(&mut app);
            assert_eq!(held_maps(&app), None, "in a battle: {in_battle}");
            assert_eq!(app.world().resource::<SeaDrawn>(), &SeaDrawn(false));
            let world = app.world_mut();
            assert_eq!(world.query::<&CloudSea>().iter(world).count(), 0);
        }
    }

    #[test]
    fn a_frame_without_the_sea_takes_nothing_back_and_a_failure_does() {
        let mut held = HeldSea::default();
        held.hear_of(SeaFate::Drawn);
        assert!(!held.was_drawn(), "nothing is held");

        let no_map = Handle::<Image>::default();
        held.0 = Some(SeaSoFar {
            maps: SeaMaps::all_the_same(&no_map),
            fate: SeaFate::default(),
        });
        assert!(!held.was_drawn() && !held.has_failed());
        held.hear_of(SeaFate::Drawn);
        held.hear_of(SeaFate::Awaited);
        assert!(held.was_drawn(), "a new pipeline compiles");
        held.hear_of(SeaFate::Failed);
        held.hear_of(SeaFate::Awaited);
        assert!(held.has_failed() && !held.was_drawn());
        held.hear_of(SeaFate::Drawn);
        assert!(held.was_drawn(), "with other pipelines");
    }

    fn set_by_hand(app: &App) -> Storm {
        *app.world().resource()
    }

    fn drifted(app: &App) -> SeaMotion {
        *app.world().resource()
    }

    #[test]
    fn the_storm_key_works_only_with_agent_playtest() {
        let scratch = Scratch::new("cloud-sea-keys");
        let untouched = Storm::default();
        let stepped_once = Storm::at(STORM_STEP);
        for (flags, expected) in [
            (&["--rock-city"][..], untouched),
            (&["--rock-city", "--agent-playtest"], stepped_once),
        ] {
            let mut app = launched(&scratch, flags);
            tap(&mut app, STORM_KEY);
            assert_eq!(set_by_hand(&app), expected, "{flags:?}");
        }
    }

    fn assert_the_clouds_drift(app: &mut App, when: &str) {
        let before = drifted(app);
        app.update();
        app.update();
        assert_ne!(drifted(app), before, "{when}: the clouds stood");
    }

    /// Neither the wind nor the storm key reaches the clouds.
    fn assert_the_clouds_hold(app: &mut App, when: &str) {
        app.update();
        let held = (drifted(app), set_by_hand(app));
        tap(app, STORM_KEY);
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
    fn the_sea_is_marched_at_half_the_window_but_never_coarser() {
        for (picture_scale, divisor) in [(1.0, 2), (1.49, 2), (1.5, 3), (1.99, 3), (2.0, 4)] {
            assert_eq!(budget(picture_scale).downscale, divisor, "{picture_scale}x");
        }
    }

    /// The shader keeps the sea below the lowest line of sight, so its camera must be Home's.
    #[test]
    fn the_shader_knows_how_low_homes_camera_looks_and_where() {
        let table = builtin_table();
        let source = shader();
        let [low, high] = table.camera.watch_bounds_m;
        let vector = |name: &str, of_axis: fn(i32, i32) -> i32| {
            let [east, south] = [0, 1].map(|axis| of_axis(low[axis], high[axis]));
            format!("{name}: vec2<f32> = vec2<f32>({east}.0, {south}.0);")
        };
        for place in [
            vector("SIGHT_MIDDLE_M", i32::midpoint),
            vector("SIGHT_BOX_M", |low, high| (high - low) / 2),
        ] {
            assert!(source.contains(&place), "{place}");
        }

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
