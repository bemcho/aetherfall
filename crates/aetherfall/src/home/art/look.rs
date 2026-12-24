//! The Rock City look (plan step 2d.2, light): what the Home camera carries, so the new city reads
//! like the combined master painting (`assets/art/splash/rock-city.png`): warm, high contrast, deep
//! blue shade and a dark cloud sea. The Rock City view (`--rock-city` and F3) always carries it;
//! live Home does only while the player's `game.gfx_home_look` choice is `on`
//! ([`view_carries_the_look`]). It is `off` by default: the owner prefers live Home's plain light.
//!
//! The two views do not have the same light ([`ViewDaylight`]). Rock City stands in the painting's
//! sunset at every hour. Live Home has a day of its own: a high pale sun under a blue sky at noon,
//! the sunset's gold as the day ends and as it begins, and blue moonlight at night.
//!
//! Every value is a named constant here, but for those of bloom, SSAO, SMAA and TAA, which
//! `graphics.rs` holds. The battle camera is another entity and is not touched.
//!
//! What the camera carries, and why each piece:
//! - [`CityLook`], which asks `graphics.rs` for the camera's part of the look: bloom, SSAO with
//!   its prepasses, and SMAA or TAA instead of MSAA.
//! - [`TONEMAPPER`], one constant to flip after the walk pictures (TonyMcMapface, AcesFitted or AgX).
//! - A sky light: a generated environment map of the sky ([`sky_cubemap`]), so shaded sides pick up
//!   the sky's colour.
//! - Fog ([`fog`]) in the colour of the haze. It tints the city only: the sky cards, the far islands
//!   and the cloud sea are `SkyMaterial`'s own shader and take no fog.

use std::fmt;

use af_home::time::{HomeTick, tick_of_day};
use bevy::{
    asset::{AssetEventSystems, RenderAssetUsages},
    color::ColorToPacked,
    core_pipeline::tonemapping::Tonemapping,
    ecs::system::SystemParam,
    light::{EnvironmentMapLight, GeneratedEnvironmentMapLight},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use gt_settings::{GameChoice, GameRow, GameRows, Settings, SettingsSystems};

use super::sky::SkyDepthPrepass;
use crate::{
    AppState,
    graphics::{self, CityLook},
    home::{
        HomeMode, TableLight,
        driver::HomeGame,
        game_tab::GameTabRow,
        light::{daylight_share, gold_share, noon_share},
        preview_light::PreviewLight,
        table_light_consumers,
        text::HomeText,
    },
};

/// The choice's key: `game.gfx_home_look` in the settings file.
pub(in crate::home) const HOME_LOOK_SETTING: &str = "gfx_home_look";

/// The tonemapper of the whole frame. Flip this one constant to compare on the walk pictures.
/// TonyMcMapface, Bevy's default, is neutral: it adds neither contrast nor saturation, so it
/// changes the least. The painting has both (deep contrast, saturated gold), so the two to try
/// next are `Tonemapping::AcesFitted` (more contrast; bright reds and greens turn orange, close to
/// the painting's gold) and `Tonemapping::AgX` (neutral and desaturating, so the less likely).
/// Bloom needs an HDR target, and with one Bevy tonemaps the whole picture, the custom sky cards
/// (`table_clouds.wgsl`) too, where before only the lit city meshes were tonemapped.
const TONEMAPPER: Tonemapping = Tonemapping::TonyMcMapface;

/// The sky light's source cubemap: square, a power of two (the generator requires it), and
/// 64 px is plenty for light that is filtered to a blur.
const SKY_LIGHT_FACE_PX: u32 = 64;
/// The steps of one change of the sky light, as from the night's to the dusk's. Each step of its
/// colours is a cubemap of its own, made once when the hour first reaches it, so the hour only
/// swaps the one the camera holds and never rewrites texels.
const SKY_BLEND_STEPS: f32 = 32.0;
/// How fast the gradient leaves the horizon colour: below 1 the zenith colour arrives early, so
/// the upward faces get the overhead colour and only the sideways ones the horizon band.
const SKY_ZENITH_EASE: f32 = 0.6;
const SKY_NADIR_EASE: f32 = 0.5;

/// The colours of the sky light, linear: overhead, at the horizon and of the cloud sea below.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::home) struct SkyColours {
    pub(in crate::home) zenith: Vec3,
    pub(in crate::home) horizon: Vec3,
    pub(in crate::home) nadir: Vec3,
}

impl SkyColours {
    /// The colours `share` of the way to `other`.
    fn mix(self, other: Self, share: f32) -> Self {
        Self {
            zenith: self.zenith.lerp(other.zenith, share),
            horizon: self.horizon.lerp(other.horizon, share),
            nadir: self.nadir.lerp(other.nadir, share),
        }
    }
}

/// What the sun, the sky light and the haze of a view take at one hour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::home) struct Daylight {
    /// Above the horizon, in radians. The hour never changes it, so the shadows stay put.
    pub(in crate::home) sun_elevation: f32,
    pub(in crate::home) sun_tint: Color,
    pub(in crate::home) sky: SkyColours,
    pub(in crate::home) sky_light_cd_m2: f32,
    pub(in crate::home) haze: Color,
}

impl Daylight {
    /// This light `share` of the way to `other`, under this light's own sun height. The sky
    /// light's colours and strength go in the same [`SKY_BLEND_STEPS`]: a strength that moved on
    /// between two steps of the colours would brighten the shade and drop it again.
    fn towards(self, other: Self, share: f32) -> Self {
        let step = (share * SKY_BLEND_STEPS).round() / SKY_BLEND_STEPS;
        Self {
            sun_elevation: self.sun_elevation,
            sun_tint: self.sun_tint.mix(&other.sun_tint, share),
            sky: self.sky.mix(other.sky, step),
            sky_light_cd_m2: self.sky_light_cd_m2 * (1.0 - step) + other.sky_light_cd_m2 * step,
            haze: self.haze.mix(&other.haze, share),
        }
    }

    /// The sky light and the haze at `share` of their strength: a night must not stand in a sunset
    /// fog.
    fn dimmed(self, share: f32) -> Self {
        let haze = self.haze.to_linear();
        Self {
            sky_light_cd_m2: self.sky_light_cd_m2 * share,
            haze: Color::linear_rgba(
                haze.red * share,
                haze.green * share,
                haze.blue * share,
                haze.alpha,
            ),
            ..self
        }
    }
}

/// The painting's sunset, for its key light: a low, warm, gold sun. 30 degrees keeps the roofs lit
/// (a horizontal roof gets sin 30 = half the sun's light, against 0.81 for the sun Home spawns)
/// while the walls that face the sun and the long shadows carry the lit and shaded split.
///
/// The sky is a dark blue-grey cloud roof overhead, warm amber at the horizon, and a cloud sea lit
/// warm from the side. The Table sun gives a lit wall about 1,900 cd/m²; the average of this sky
/// is about a third of its value, so the shade stands near a fifth of the lit side, as in the
/// painting, where the shaded faces stay readable.
///
/// The haze is the sky's own colour at the city's edge, a touch warmer and darker: the sky around
/// the city in the batch 5 2,400 m picture (walk-city-visit.LFHqEW) averages sRGB (149, 124, 107)
/// before the tonemapper, and a haze darker than the sky would dim the city rather than blend it
/// in.
pub(in crate::home) const ROCK_CITY_DAYLIGHT: Daylight = Daylight {
    sun_elevation: 30.0_f32.to_radians(),
    sun_tint: Color::srgb(1.0, 0.82, 0.60),
    sky: SkyColours {
        zenith: Vec3::new(0.10, 0.14, 0.24),
        horizon: Vec3::new(0.95, 0.55, 0.30),
        nadir: Vec3::new(0.35, 0.25, 0.22),
    },
    sky_light_cd_m2: 1_200.0,
    haze: Color::srgb(0.58, 0.45, 0.38),
};

/// Live Home at noon: a high sun, nearly white and a little warm; blue overhead and pale at the
/// horizon, so the canal stays teal; a fill that keeps shaded streets readable but plainly shaded;
/// a pale haze. The owner chose this strength on 22/12/2026 from pictures of three: a higher, paler
/// sun and a stronger sky light bleached the paving and flattened the shade.
pub(in crate::home) const HOME_DAYLIGHT: Daylight = Daylight {
    sun_elevation: 48.0_f32.to_radians(),
    sun_tint: Color::srgb(1.0, 0.93, 0.83),
    sky: SkyColours {
        zenith: Vec3::new(0.18, 0.34, 0.60),
        horizon: Vec3::new(0.56, 0.64, 0.70),
        nadir: Vec3::new(0.38, 0.33, 0.27),
    },
    sky_light_cd_m2: 1_500.0,
    haze: Color::srgb(0.70, 0.72, 0.76),
};

/// Live Home as the day ends and as it begins: Rock City's gold in the sun, the sky and the haze,
/// under a sky light over half as strong again. With Rock City's own strength the shaded street was
/// darkest as dusk began and brightened into the night; with this one its level stone falls from
/// noon through dusk to night. Shaded walls, which see the amber horizon, brighten by about a tenth
/// until dusk begins, and darken after it.
const HOME_DUSK: Daylight = Daylight {
    sun_tint: ROCK_CITY_DAYLIGHT.sun_tint,
    sky: ROCK_CITY_DAYLIGHT.sky,
    sky_light_cd_m2: 1_950.0,
    haze: ROCK_CITY_DAYLIGHT.haze,
    ..HOME_DAYLIGHT
};

/// Live Home at night: blue moonlight, and a sky light strong enough that shaded stone is no darker
/// than in today's light with the sun shadows off. The sun's strength is the clock's, as by day.
const HOME_NIGHT: Daylight = Daylight {
    sun_tint: Color::srgb(0.62, 0.74, 1.0),
    sky: SkyColours {
        zenith: Vec3::new(0.08, 0.14, 0.34),
        horizon: Vec3::new(0.18, 0.28, 0.50),
        nadir: Vec3::new(0.09, 0.11, 0.18),
    },
    sky_light_cd_m2: 2_500.0,
    haze: Color::srgb(0.24, 0.30, 0.44),
    ..HOME_DAYLIGHT
};

/// Live Home's light at a tick of the day: from the night to the dusk's gold, and on to noon's.
pub(in crate::home) fn home_daylight_at(tick_of_day: HomeTick) -> Daylight {
    HOME_NIGHT
        .towards(HOME_DUSK, gold_share(tick_of_day))
        .towards(HOME_DAYLIGHT, noon_share(tick_of_day))
}

/// What the light of the view Home shows follows: the Home clock in live Home, and F4's samples in
/// Rock City. The camera and the sun both ask here.
#[derive(SystemParam)]
pub(in crate::home) struct ViewDaylight<'w> {
    mode: Res<'w, HomeMode>,
    game: Option<Res<'w, HomeGame>>,
    table_light: Option<Res<'w, TableLight>>,
}

impl ViewDaylight<'_> {
    pub(in crate::home) fn now(&self) -> Daylight {
        match *self.mode {
            HomeMode::Live => self.game.as_ref().map_or(HOME_DAYLIGHT, |game| {
                home_daylight_at(tick_of_day(game.sim.tick()))
            }),
            HomeMode::Preview | HomeMode::RockCity => {
                let sample = self.table_light.as_ref();
                let share = sample.map_or(1.0, |light| daylight_share(light.daylight_pm));
                ROCK_CITY_DAYLIGHT.dimmed(share)
            }
        }
    }
}

/// The sky light's cubemaps made so far, one for each set of colours the hour has reached.
#[derive(Resource, Default)]
struct SkyLights(Vec<(SkyColours, Handle<Image>)>);

impl SkyLights {
    fn of(&mut self, sky: SkyColours, images: &mut Assets<Image>) -> Handle<Image> {
        if let Some((_, cubemap)) = self.0.iter().find(|(made, _)| *made == sky) {
            return cubemap.clone();
        }
        let cubemap = images.add(sky_cubemap(sky));
        self.0.push((sky, cubemap.clone()));
        cubemap
    }
}

/// The haze starts at 800 m and is full at 5,000 m. The farthest ground a picture shows is about
/// 320 m at 222 m and 60 m at 40 m (the top edge of the frame at the zoom's own tilt), so the near
/// views are clear. At the 970 m opening the far edge of the city is about 1,380 m away and takes
/// about 14% haze, and at the 2,400 m stop the city stands about 38% in it: slight where the
/// painting's haze is slight, clear where the city is far. Only the city and the district blocks
/// take it: the sky cards, the far islands and the cloud sea never call Bevy's fog.
const FOG_START_M: f32 = 800.0;
const FOG_END_M: f32 = 5_000.0;
const _: () = assert!(FOG_START_M < FOG_END_M, "the fog must start before it ends");

/// Whether the player wants the look in live Home, as `game.gfx_home_look` stores it.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::home) enum HomeLookSetting {
    On,
    #[default]
    Off,
}

/// A stored `game.gfx_home_look` value that is neither `on` nor `off`.
#[derive(Debug, PartialEq, Eq)]
struct UnknownHomeLook(String);

impl fmt::Display for UnknownHomeLook {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(
            formatter,
            "the Golden light in Home value {:?} is not on or off",
            self.0
        )
    }
}

impl std::error::Error for UnknownHomeLook {}

impl HomeLookSetting {
    /// The value the settings file stores.
    fn stored(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Off => "off",
        }
    }

    /// The setting a stored value names; a missing one is the default.
    fn from_stored(value: Option<&str>) -> Result<Self, UnknownHomeLook> {
        match value {
            None => Ok(Self::default()),
            Some("on") => Ok(Self::On),
            Some("off") => Ok(Self::Off),
            Some(other) => Err(UnknownHomeLook(other.to_owned())),
        }
    }
}

/// Whether the view Home shows carries the look. The camera and the sun both ask here.
pub(in crate::home) fn view_carries_the_look(mode: HomeMode, setting: HomeLookSetting) -> bool {
    mode != HomeMode::Live || setting == HomeLookSetting::On
}

/// The Home camera and whether it carries the look.
type HomeCameras<'w, 's> = Query<'w, 's, (Entity, Has<CityLook>), With<PreviewLight>>;

type DaylightLooks<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut DistanceFog,
        &'static mut GeneratedEnvironmentMapLight,
        Option<&'static mut EnvironmentMapLight>,
    ),
    With<CityLook>,
>;

pub(in crate::home) fn add(app: &mut App) {
    graphics::add::<SkyDepthPrepass>(app);
    app.init_resource::<HomeLookSetting>()
        .init_resource::<SkyLights>()
        .add_systems(
            PreUpdate,
            read_the_home_look_setting.after(SettingsSystems::Apply),
        )
        .add_systems(
            Update,
            carry_the_look
                .run_if(in_state(AppState::Home))
                .before(graphics::ApplyCameraPlans),
        )
        // F4 writes the light in PostUpdate: read it in the same frame, like the sky and the glow.
        .add_systems(
            PostUpdate,
            follow_the_daylight
                .in_set(table_light_consumers())
                // A new cubemap goes to the GPU with this frame.
                .before(AssetEventSystems)
                .run_if(in_state(AppState::Home)),
        )
        .add_systems(
            Startup,
            register_home_look_row
                .in_set(GameTabRow::GoldenLight)
                .run_if(resource_exists::<GameRows>)
                .run_if(resource_exists::<HomeText>),
        );
}

fn register_home_look_row(text: Res<HomeText>, mut rows: ResMut<GameRows>) {
    rows.register_game_row(home_look_row(&text))
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
}

/// The Game tab's "Golden light in Home" row: On and Off, Off by default.
fn home_look_row(text: &HomeText) -> GameRow {
    let choice = |setting: HomeLookSetting| GameChoice {
        value: setting.stored().to_owned(),
        label: text
            .line(&format!("home_look.golden_light.{}", setting.stored()))
            .to_owned(),
    };
    GameRow {
        key: HOME_LOOK_SETTING.to_owned(),
        label: text.line("home_look.golden_light_label").to_owned(),
        choices: [HomeLookSetting::On, HomeLookSetting::Off]
            .map(choice)
            .to_vec(),
        default: HomeLookSetting::default().stored().to_owned(),
    }
}

fn fog(haze: Color) -> DistanceFog {
    DistanceFog {
        color: haze,
        falloff: FogFalloff::Linear {
            start: FOG_START_M,
            end: FOG_END_M,
        },
        ..default()
    }
}

/// The sky's radiance in one direction, linear. It depends on the height only, so it turns with no
/// orbit and needs no sun bearing.
fn sky_radiance(sky: SkyColours, direction: Vec3) -> Vec3 {
    let height = direction.y;
    if height >= 0.0 {
        sky.horizon.lerp(sky.zenith, height.powf(SKY_ZENITH_EASE))
    } else {
        sky.horizon.lerp(sky.nadir, (-height).powf(SKY_NADIR_EASE))
    }
}

/// The direction a cubemap texel looks along. Faces are in the order +X, -X, +Y, -Y, +Z, -Z, and
/// the first row of a face is its top, as in the graphics APIs' cube face tables.
fn texel_direction(face: u32, column: u32, row: u32) -> Vec3 {
    let u = 2.0 * (column as f32 + 0.5) / SKY_LIGHT_FACE_PX as f32 - 1.0;
    let v = 2.0 * (row as f32 + 0.5) / SKY_LIGHT_FACE_PX as f32 - 1.0;
    match face {
        0 => Vec3::new(1.0, -v, -u),
        1 => Vec3::new(-1.0, -v, u),
        2 => Vec3::new(u, 1.0, v),
        3 => Vec3::new(u, -1.0, -v),
        4 => Vec3::new(u, -v, 1.0),
        _ => Vec3::new(-u, -v, -1.0),
    }
    .normalize()
}

fn sky_texel(sky: SkyColours, direction: Vec3) -> [u8; 4] {
    let radiance = sky_radiance(sky, direction);
    Srgba::from(LinearRgba::rgb(radiance.x, radiance.y, radiance.z)).to_u8_array()
}

/// A sky as a cubemap: six stacked faces of sRGB texels.
fn sky_cubemap(sky: SkyColours) -> Image {
    let mut texels = Vec::with_capacity((6 * SKY_LIGHT_FACE_PX * SKY_LIGHT_FACE_PX * 4) as usize);
    for face in 0..6 {
        for row in 0..SKY_LIGHT_FACE_PX {
            for column in 0..SKY_LIGHT_FACE_PX {
                texels.extend(sky_texel(sky, texel_direction(face, column, row)));
            }
        }
    }
    Image::new(
        Extent3d {
            width: SKY_LIGHT_FACE_PX,
            height: SKY_LIGHT_FACE_PX,
            depth_or_array_layers: 6,
        },
        TextureDimension::D2,
        texels,
        TextureFormat::Rgba8UnormSrgb,
        // The generator reads the image's size from the main world, so it stays there.
        RenderAssetUsages::default(),
    )
}

fn city_look(daylight: Daylight, sky: Handle<Image>) -> impl Bundle {
    (
        CityLook,
        TONEMAPPER,
        GeneratedEnvironmentMapLight {
            environment_map: sky,
            intensity: daylight.sky_light_cd_m2,
            ..default()
        },
        fog(daylight.haze),
    )
}

/// Keeps [`HomeLookSetting`] at the stored choice. An unknown value counts as the default and is
/// warned of once.
fn read_the_home_look_setting(
    settings: Option<Res<Settings>>,
    mut setting: ResMut<HomeLookSetting>,
    mut has_warned: Local<bool>,
) {
    let stored = settings
        .as_deref()
        .and_then(|settings| settings.game_value(HOME_LOOK_SETTING));
    let chosen = HomeLookSetting::from_stored(stored).unwrap_or_else(|unknown| {
        let default = HomeLookSetting::default();
        if !std::mem::replace(&mut *has_warned, true) {
            warn!("{unknown}; it counts as {}", default.stored());
        }
        default
    });
    let first_read = setting.is_added();
    if setting.set_if_neq(chosen) || first_read {
        info!("Home golden light: {chosen:?}");
    }
}

/// Puts the look on the Home camera while its view carries it, and takes it off otherwise.
fn carry_the_look(
    mut commands: Commands,
    view: ViewDaylight,
    setting: Res<HomeLookSetting>,
    cameras: HomeCameras,
    mut images: ResMut<Assets<Image>>,
    mut sky_lights: ResMut<SkyLights>,
) {
    let wanted = view_carries_the_look(*view.mode, *setting);
    for (camera, carries) in &cameras {
        if wanted && !carries {
            let daylight = view.now();
            let sky = sky_lights.of(daylight.sky, &mut images);
            commands.entity(camera).insert(city_look(daylight, sky));
        } else if !wanted && carries {
            take_the_look_off(&mut commands, camera);
        }
    }
}

/// Back to what the camera had: Bevy's default tonemapping, with no sky light and no fog.
fn take_the_look_off(commands: &mut Commands, camera: Entity) {
    commands
        .entity(camera)
        .remove::<(
            CityLook,
            GeneratedEnvironmentMapLight,
            EnvironmentMapLight,
            DistanceFog,
        )>()
        .insert(Tonemapping::default());
}

/// Keeps the camera's sky light and haze at the light of the hour. The generator copies the light's
/// intensity into its `EnvironmentMapLight` once, so both are set.
fn follow_the_daylight(
    view: ViewDaylight,
    mut cameras: DaylightLooks,
    mut images: ResMut<Assets<Image>>,
    mut sky_lights: ResMut<SkyLights>,
) {
    if cameras.is_empty() {
        return;
    }
    let daylight = view.now();
    let sky = sky_lights.of(daylight.sky, &mut images);
    let intensity = daylight.sky_light_cd_m2;
    for (mut fog, mut generated, filtered) in &mut cameras {
        if fog.color != daylight.haze {
            fog.color = daylight.haze;
        }
        if generated.environment_map != sky {
            generated.environment_map = sky.clone();
        }
        if generated.intensity != intensity {
            generated.intensity = intensity;
        }
        if let Some(mut filtered) = filtered
            && filtered.intensity != intensity
        {
            filtered.intensity = intensity;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::{
        home::{
            driver::{HomeGame, HomeLook, HomeSpeed},
            light::{DUSK_FADE_TICKS, NIGHT_PM},
            live_home_app, live_home_playtest_app,
            preview_light::PreviewSun,
            tests::{add_headless_visibility, stand_the_clock_at},
        },
        tests::{Scratch, key, launch_app_with, tap},
    };
    use af_home::time::{DUSK_TICK, TICKS_PER_DAY};
    use bevy::{
        anti_alias::{smaa::Smaa, taa::TemporalAntiAliasing},
        camera::Hdr,
        core_pipeline::{
            core_3d::DEPTH_PREPASS_TEXTURE_SUPPORTED,
            prepass::{DepthPrepass, MotionVectorPrepass, NormalPrepass},
        },
        ecs::schedule::SingleThreadedExecutor,
        input::ButtonState,
        light::CascadeShadowConfig,
        log::tracing_subscriber::{self, util::SubscriberInitExt},
        pbr::ScreenSpaceAmbientOcclusion,
        post_process::bloom::Bloom,
        render::{
            camera::{MipBias, TemporalJitter},
            view::Msaa,
        },
    };
    use gt_camera::{Orbit, OrbitCamera};
    use gt_settings::SetGameValue;

    fn the_home_camera(app: &mut App) -> Entity {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<PreviewLight>>()
            .single(world)
            .unwrap()
    }

    fn carries_the_look(app: &App, camera: Entity) -> bool {
        app.world().entity(camera).contains::<CityLook>()
    }

    fn the_clocks_daylight(app: &App) -> Daylight {
        let tick = app.world().resource::<HomeGame>().sim.tick();
        home_daylight_at(tick_of_day(tick))
    }

    /// What the Rock City view shows before F4 changes its hour.
    fn rock_city_daylight() -> Daylight {
        ROCK_CITY_DAYLIGHT.dimmed(1.0)
    }

    /// Every part of the look, with the sky light and the haze of `daylight`, and TAA, which these
    /// tests store. The values of bloom, SSAO and TAA are pinned in `graphics.rs`, whose one system
    /// gives them to every view.
    fn assert_carries_the_whole_look(app: &App, camera: Entity, daylight: Daylight) {
        let entity = app.world().entity(camera);

        assert!(entity.contains::<CityLook>());
        assert_eq!(entity.get::<Tonemapping>(), Some(&TONEMAPPER));
        assert_eq!(entity.get::<Msaa>(), Some(&Msaa::Off));
        assert!(entity.contains::<Hdr>());
        assert!(entity.contains::<DepthPrepass>() && entity.contains::<NormalPrepass>());
        assert!(entity.contains::<Bloom>() && entity.contains::<ScreenSpaceAmbientOcclusion>());
        assert!(entity.contains::<TemporalAntiAliasing>());
        let sky = entity
            .get::<GeneratedEnvironmentMapLight>()
            .expect("a sky light");
        assert_eq!(sky.intensity, daylight.sky_light_cd_m2);
        assert_eq!(
            sky_light_texels(app, camera),
            sky_cubemap(daylight.sky).data.expect("texels")
        );
        let fog = entity.get::<DistanceFog>().expect("a fog");
        assert_eq!(fog.color, daylight.haze);
        assert!(matches!(
            fog.falloff,
            FogFalloff::Linear { start, end } if start == FOG_START_M && end == FOG_END_M
        ));
    }

    /// Changes the choice in the running game, as the Settings screen does.
    fn choose(app: &mut App, value: &str) {
        app.world_mut().write_message(SetGameValue {
            key: HOME_LOOK_SETTING.to_owned(),
            value: value.to_owned(),
        });
        app.update();
    }

    /// The Settings file of a player who chose TAA and took the sun shadows off, so that live Home
    /// without the look stands in today's light.
    const TAA_CHOSEN: &str = "game.gfx_aa = taa\ngame.gfx_sun_shadows = off\n";
    /// Today's sky, which a camera without `Hdr` needs: the clouds bring one.
    const CLOUDS_OFF: &str = "game.clouds = off\n";

    fn store_the_golden_light_under_taa(scratch: &Scratch, value: &str) {
        let lines = format!("{TAA_CHOSEN}{CLOUDS_OFF}game.{HOME_LOOK_SETTING} = {value}\n");
        fs::write(scratch.0.join("settings.txt"), lines).expect("a settings file");
    }

    fn live_home_with_the_choice(scratch: &Scratch, value: &str) -> App {
        store_the_golden_light_under_taa(scratch, value);
        live_home_app(scratch, add_headless_visibility)
    }

    /// The names of the camera's components that the look, the sky or the weather can add.
    fn camera_effects(app: &App, camera: Entity) -> Vec<&'static str> {
        let entity = app.world().entity(camera);
        [
            ("CityLook", entity.contains::<CityLook>()),
            ("Bloom", entity.contains::<Bloom>()),
            ("SSAO", entity.contains::<ScreenSpaceAmbientOcclusion>()),
            ("SMAA", entity.contains::<Smaa>()),
            ("TAA", entity.contains::<TemporalAntiAliasing>()),
            ("temporal jitter", entity.contains::<TemporalJitter>()),
            ("mip bias", entity.contains::<MipBias>()),
            (
                "motion vector prepass",
                entity.contains::<MotionVectorPrepass>(),
            ),
            ("HDR", entity.contains::<Hdr>()),
            ("depth prepass", entity.contains::<DepthPrepass>()),
            ("normal prepass", entity.contains::<NormalPrepass>()),
            (
                "generated sky light",
                entity.contains::<GeneratedEnvironmentMapLight>(),
            ),
            ("sky light", entity.contains::<EnvironmentMapLight>()),
            ("fog", entity.contains::<DistanceFog>()),
        ]
        .into_iter()
        .filter_map(|(name, carried)| carried.then_some(name))
        .collect()
    }

    #[derive(Debug, PartialEq)]
    struct Sun {
        place: Transform,
        color: Color,
        casts_shadows: bool,
        cascade_bounds: Vec<f32>,
    }

    fn the_sun(app: &mut App) -> Sun {
        let world = app.world_mut();
        let mut suns = world.query_filtered::<(
            &DirectionalLight,
            &Transform,
            &CascadeShadowConfig,
        ), With<PreviewSun>>();
        let (light, place, cascades) = suns.single(world).unwrap();
        Sun {
            place: *place,
            color: light.color,
            casts_shadows: light.shadow_maps_enabled,
            cascade_bounds: cascades.bounds.clone(),
        }
    }

    /// The high white sun without shadow maps that Home spawns.
    fn assert_the_spawned_sun(app: &mut App) {
        let spawned = Sun {
            place: Transform::from_xyz(-3.0, 5.0, 2.0).looking_at(Vec3::ZERO, Vec3::Y),
            color: DirectionalLight::default().color,
            casts_shadows: false,
            cascade_bounds: CascadeShadowConfig::default().bounds,
        };
        assert_eq!(the_sun(app), spawned);
    }

    fn elevation(sun: &Sun) -> f32 {
        (-*sun.place.forward()).y.asin()
    }

    fn assert_the_views_sun(app: &mut App, daylight: Daylight) {
        let sun = the_sun(app);
        assert!(sun.casts_shadows);
        assert_eq!(sun.color, daylight.sun_tint);
        assert!((elevation(&sun) - daylight.sun_elevation).abs() < 1e-4);
    }

    /// The camera and the sun of live Home in today's light: TAA, which these tests store, over
    /// Bevy's colours and the sun Home spawns.
    fn assert_todays_light(app: &mut App, camera: Entity) {
        assert_eq!(
            camera_effects(app, camera),
            [
                "TAA",
                "temporal jitter",
                "mip bias",
                "motion vector prepass",
                "depth prepass",
            ]
        );
        let entity = app.world().entity(camera);
        // A headless camera without a tonemapper draws with Bevy's default.
        assert_eq!(
            entity.get::<Tonemapping>().copied().unwrap_or_default(),
            Tonemapping::default()
        );
        assert_eq!(entity.get::<Msaa>(), Some(&Msaa::Off));
        assert_the_spawned_sun(app);
    }

    fn assert_the_look_and_its_sun(app: &mut App, camera: Entity, daylight: Daylight) {
        assert_carries_the_whole_look(app, camera, daylight);
        assert_the_views_sun(app, daylight);
    }

    /// What `run` logs on the calling thread.
    fn logged_by(scratch: &Scratch, run: impl FnOnce()) -> String {
        let path = scratch.0.join("captured.txt");
        // With a single subscriber, tracing lets whichever thread logs a line first decide whether
        // it is on, so a parallel test could turn it off here. A second one makes it ask them all.
        let _second_subscriber = tracing_subscriber::registry().set_default();
        let _capture = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(fs::File::create(&path).unwrap())
            .set_default();
        run();
        fs::read_to_string(&path).unwrap()
    }

    #[test]
    fn the_stored_values_name_on_and_off_and_a_missing_one_is_off() {
        let table = [
            (None, Ok(HomeLookSetting::Off)),
            (Some("on"), Ok(HomeLookSetting::On)),
            (Some("off"), Ok(HomeLookSetting::Off)),
            (Some("dim"), Err(UnknownHomeLook("dim".to_owned()))),
        ];

        for (stored, expected) in table {
            assert_eq!(HomeLookSetting::from_stored(stored), expected, "{stored:?}");
        }
    }

    #[test]
    fn settings_offer_the_golden_light_row_with_off_as_the_default() {
        let scratch = Scratch::new("city-look-row");
        let mut app = live_home_app(&scratch, add_headless_visibility);
        let row = home_look_row(&HomeText::builtin().expect("the home text"));

        assert_eq!(row.label, "Golden light in Home");
        assert_eq!(row.default, "off");
        let values: Vec<&str> = row.choices.iter().map(|c| c.value.as_str()).collect();
        assert_eq!(values, ["on", "off"]);
        // GameRows has no reader: a second row with the key is refused once the first is in.
        let again = app
            .world_mut()
            .resource_mut::<GameRows>()
            .register_game_row(row);
        assert!(again.is_err(), "the row is not registered");
    }

    #[test]
    fn only_live_home_with_the_choice_off_is_without_the_look() {
        use HomeLookSetting::{Off, On};
        let table = [
            (HomeMode::Live, On, true),
            (HomeMode::Live, Off, false),
            (HomeMode::Preview, On, true),
            (HomeMode::Preview, Off, true),
            (HomeMode::RockCity, On, true),
            (HomeMode::RockCity, Off, true),
        ];

        for (mode, setting, expected) in table {
            assert_eq!(
                view_carries_the_look(mode, setting),
                expected,
                "{mode:?} with {setting:?}"
            );
        }
    }

    #[test]
    fn live_home_with_the_choice_on_stands_in_the_look() {
        let scratch = Scratch::new("city-look-stored-on");
        let mut app = live_home_with_the_choice(&scratch, "on");
        let camera = the_home_camera(&mut app);
        let daylight = the_clocks_daylight(&app);

        assert_the_look_and_its_sun(&mut app, camera, daylight);
    }

    #[test]
    fn live_home_with_the_choice_off_draws_in_todays_light() {
        let scratch = Scratch::new("city-look-stored-off");
        let mut app = live_home_with_the_choice(&scratch, "off");
        let camera = the_home_camera(&mut app);

        for _ in 0..3 {
            assert_todays_light(&mut app, camera);
            app.update();
        }
    }

    #[test]
    fn rock_city_carries_the_look_with_the_choice_off() {
        let scratch = Scratch::new("city-look-rock-city-off");
        store_the_golden_light_under_taa(&scratch, "off");
        let mut app = launch_app_with(&scratch, &["--rock-city"], add_headless_visibility);
        app.update();
        app.update();
        let camera = the_home_camera(&mut app);

        assert_the_look_and_its_sun(&mut app, camera, rock_city_daylight());
    }

    #[test]
    fn an_unknown_choice_counts_as_off_and_is_warned_of_once() {
        let scratch = Scratch::new("city-look-unknown-choice");
        store_the_golden_light_under_taa(&scratch, "dim");
        let save = scratch.0.join("home-save.ron");
        let flags = ["--home", "--new", "--home-save", save.to_str().unwrap()];
        let mut app = launch_app_with(&scratch, &flags, add_headless_visibility);
        // The warning must come on this thread, where `logged_by` listens.
        app.edit_schedule(PreUpdate, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });

        let log = logged_by(&scratch, || {
            for _ in 0..3 {
                app.update();
            }
        });

        let warning = "is not on or off; it counts as off";
        assert_eq!(log.matches(warning).count(), 1, "{log}");
        let camera = the_home_camera(&mut app);
        assert_todays_light(&mut app, camera);
    }

    #[test]
    fn the_choice_switches_a_running_live_home_both_ways() {
        let scratch = Scratch::new("city-look-switch");
        let mut app = live_home_with_the_choice(&scratch, "on");
        // The sun must come back exactly, so the hour must not move on between.
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::Paused;
        let camera = the_home_camera(&mut app);
        let effects_with_the_look = camera_effects(&app, camera);
        let sun_with_the_look = the_sun(&mut app);

        for _ in 0..2 {
            choose(&mut app, "off");
            assert_todays_light(&mut app, camera);

            choose(&mut app, "on");
            let daylight = the_clocks_daylight(&app);
            assert_the_look_and_its_sun(&mut app, camera, daylight);
            assert_eq!(camera_effects(&app, camera), effects_with_the_look);
            assert_eq!(the_sun(&mut app), sun_with_the_look);
        }
    }

    #[test]
    fn the_clouds_keep_their_hdr_while_the_choice_switches() {
        if !DEPTH_PREPASS_TEXTURE_SUPPORTED {
            return;
        }
        let scratch = Scratch::new("city-look-switch-clouds");
        let lines = format!("{TAA_CHOSEN}game.clouds = high\n");
        fs::write(scratch.0.join("settings.txt"), lines).expect("a settings file");
        let mut app = live_home_app(&scratch, add_headless_visibility);
        app.update();
        let camera = the_home_camera(&mut app);

        for choice in ["on", "off", "on"] {
            choose(&mut app, choice);
            let effects = camera_effects(&app, camera);
            assert!(effects.contains(&"HDR"), "{choice}: {effects:?}");
            assert!(effects.contains(&"depth prepass"), "{choice}: {effects:?}");
        }
    }

    fn playtest_home_with_the_choice(scratch: &Scratch, value: &str) -> App {
        store_the_golden_light_under_taa(scratch, value);
        live_home_playtest_app(scratch, add_headless_visibility)
    }

    #[test]
    fn f3_shows_the_look_with_the_choice_off_and_takes_all_of_it_back() {
        let scratch = Scratch::new("city-look-f3-off");
        let mut app = playtest_home_with_the_choice(&scratch, "off");
        let camera = the_home_camera(&mut app);

        for _ in 0..2 {
            tap(&mut app, KeyCode::F3);
            assert_the_look_and_its_sun(&mut app, camera, rock_city_daylight());

            tap(&mut app, KeyCode::F3);
            assert_todays_light(&mut app, camera);
        }
    }

    #[test]
    fn a_choice_made_in_the_f3_view_shows_on_the_way_back() {
        let scratch = Scratch::new("city-look-choice-in-f3");
        let mut app = playtest_home_with_the_choice(&scratch, "on");
        let camera = the_home_camera(&mut app);

        tap(&mut app, KeyCode::F3);
        choose(&mut app, "off");
        assert_the_look_and_its_sun(&mut app, camera, rock_city_daylight());

        tap(&mut app, KeyCode::F3);
        assert_todays_light(&mut app, camera);
    }

    #[test]
    fn f9_to_battle_and_back_keeps_live_home_without_the_look() {
        let scratch = Scratch::new("city-look-f9-off");
        let mut app = live_home_with_the_choice(&scratch, "off");

        tap(&mut app, KeyCode::F9);
        tap(&mut app, KeyCode::F9);
        app.update();

        let camera = the_home_camera(&mut app);
        assert_todays_light(&mut app, camera);
    }

    #[test]
    fn f9_from_the_f3_view_with_the_choice_off_comes_back_to_the_look() {
        let scratch = Scratch::new("city-look-f3-f9-off");
        let mut app = playtest_home_with_the_choice(&scratch, "off");
        tap(&mut app, KeyCode::F3);

        tap(&mut app, KeyCode::F9);
        tap(&mut app, KeyCode::F9);
        app.update();

        let camera = the_home_camera(&mut app);
        assert_the_look_and_its_sun(&mut app, camera, rock_city_daylight());
    }

    fn luminance(color: Color) -> f32 {
        let linear = color.to_linear();
        linear.red + linear.green + linear.blue
    }

    /// A bare app with only the look's system, on live Home with the look on.
    fn look_app() -> App {
        let mut app = App::new();
        app.insert_resource(HomeMode::Live)
            .insert_resource(HomeLookSetting::On)
            .init_resource::<SkyLights>()
            .insert_resource(Assets::<Image>::default())
            .add_systems(Update, carry_the_look);
        app
    }

    #[test]
    fn the_rock_city_camera_carries_the_looks_tonemapper_light_and_fog() {
        let scratch = Scratch::new("city-look-settings");
        let mut app = launch_app_with(&scratch, &["--rock-city"], add_headless_visibility);
        app.update();
        app.update();
        let camera = the_home_camera(&mut app);
        let entity = app.world().entity(camera);

        assert_eq!(entity.get::<Tonemapping>(), Some(&TONEMAPPER));
        let sky = entity
            .get::<GeneratedEnvironmentMapLight>()
            .expect("a sky light");
        assert_eq!(sky.intensity, rock_city_daylight().sky_light_cd_m2);
        let fog = entity.get::<DistanceFog>().expect("a fog");
        assert_eq!(fog.color, rock_city_daylight().haze);
        assert!(matches!(
            fog.falloff,
            FogFalloff::Linear { start, end } if start == FOG_START_M && end == FOG_END_M
        ));
    }

    #[test]
    fn live_home_without_a_stored_choice_is_without_the_look_from_its_first_frame() {
        let scratch = Scratch::new("city-look-live-home");
        // The look's choice is the one left out.
        let lines = format!("{TAA_CHOSEN}{CLOUDS_OFF}");
        fs::write(scratch.0.join("settings.txt"), lines).expect("a settings file");
        let mut app = live_home_app(&scratch, add_headless_visibility);
        let camera = the_home_camera(&mut app);

        assert_todays_light(&mut app, camera);
    }

    #[test]
    fn f3_keeps_the_look_and_changes_only_the_hour() {
        let scratch = Scratch::new("city-look-f3");
        let mut app = playtest_home_with_the_choice(&scratch, "on");
        let camera = the_home_camera(&mut app);

        for _ in 0..2 {
            tap(&mut app, KeyCode::F3);
            assert_carries_the_whole_look(&app, camera, rock_city_daylight());

            tap(&mut app, KeyCode::F3);
            assert_carries_the_whole_look(&app, camera, the_clocks_daylight(&app));
        }
    }

    #[test]
    fn the_battle_camera_has_none_of_the_look_and_home_comes_back_with_it() {
        let scratch = Scratch::new("city-look-f9");
        let mut app = live_home_with_the_choice(&scratch, "on");

        tap(&mut app, KeyCode::F9);
        let world = app.world_mut();
        let battle = world
            .query_filtered::<Entity, With<Camera3d>>()
            .single(world)
            .unwrap();
        // The battle draws a fog of its own, in its own sky's colour.
        assert_eq!(camera_effects(&app, battle), ["fog"]);
        let fog = app.world().get::<DistanceFog>(battle).expect("a fog");
        assert_eq!(fog.color, crate::camera::SKY);

        key(&mut app, KeyCode::F9, ButtonState::Pressed);
        app.update();
        let home = the_home_camera(&mut app);
        assert_carries_the_whole_look(&app, home, the_clocks_daylight(&app));
    }

    #[test]
    fn the_look_goes_on_only_the_home_camera() {
        let mut app = look_app();
        let other = app.world_mut().spawn(Camera3d::default()).id();
        let home = app
            .world_mut()
            .spawn((Camera3d::default(), PreviewLight::new(1.0, Color::BLACK)))
            .id();
        app.update();
        app.update();

        assert!(carries_the_look(&app, home));
        assert!(!carries_the_look(&app, other));
        assert_eq!(app.world().resource::<Assets<Image>>().len(), 1);
    }

    #[test]
    fn f4_dims_the_sky_light_and_the_fog_and_comes_back() {
        let scratch = Scratch::new("city-look-f4");
        let mut app = launch_app_with(&scratch, &["--rock-city"], add_headless_visibility);
        app.update();
        app.update();
        let camera = the_home_camera(&mut app);
        let sky_light = |app: &App| {
            let entity = app.world().entity(camera);
            let light = entity.get::<GeneratedEnvironmentMapLight>().unwrap();
            (
                light.intensity,
                luminance(entity.get::<DistanceFog>().unwrap().color),
            )
        };
        let original = sky_light(&app);

        tap(&mut app, KeyCode::F4);
        let dawn = sky_light(&app);
        tap(&mut app, KeyCode::F4);
        let night = sky_light(&app);
        assert!(
            original.0 > dawn.0 && dawn.0 > night.0,
            "{original:?} {dawn:?} {night:?}"
        );
        assert!(
            original.1 > dawn.1 && dawn.1 > night.1,
            "{original:?} {dawn:?} {night:?}"
        );
        assert!(
            night.0 > 0.0,
            "the night sky still lights the shade a little"
        );

        tap(&mut app, KeyCode::F4);
        assert_eq!(sky_light(&app), original);
        assert!(carries_the_look(&app, camera));
    }

    #[test]
    fn the_generated_light_reaches_the_filtered_one() {
        let mut app = App::new();
        app.insert_resource(TableLight {
            daylight_pm: NIGHT_PM,
        })
        .insert_resource(HomeMode::RockCity)
        .init_resource::<SkyLights>()
        .insert_resource(Assets::<Image>::default())
        .add_systems(PostUpdate, follow_the_daylight);
        let camera = app
            .world_mut()
            .spawn((
                CityLook,
                fog(rock_city_daylight().haze),
                GeneratedEnvironmentMapLight::default(),
                EnvironmentMapLight::default(),
            ))
            .id();
        app.update();

        let intensity = ROCK_CITY_DAYLIGHT
            .dimmed(daylight_share(NIGHT_PM))
            .sky_light_cd_m2;
        let entity = app.world().entity(camera);
        assert_eq!(
            entity.get::<EnvironmentMapLight>().unwrap().intensity,
            intensity
        );
        assert_eq!(
            entity
                .get::<GeneratedEnvironmentMapLight>()
                .unwrap()
                .intensity,
            intensity
        );
    }

    #[test]
    fn the_sky_cubemap_is_what_the_generator_accepts() {
        let image = sky_cubemap(ROCK_CITY_DAYLIGHT.sky);
        let size = image.texture_descriptor.size;
        assert_eq!(size.width, size.height);
        assert!(size.width.is_power_of_two());
        assert_eq!(size.depth_or_array_layers, 6);
        assert_eq!(
            image.data.as_ref().map(Vec::len),
            Some(6 * (size.width * size.height * 4) as usize)
        );
    }

    #[test]
    fn the_sky_cubemap_is_cool_overhead_and_warm_at_the_horizon_and_below() {
        let image = sky_cubemap(ROCK_CITY_DAYLIGHT.sky);
        let data = image.data.as_ref().unwrap();
        let face_bytes = (SKY_LIGHT_FACE_PX * SKY_LIGHT_FACE_PX * 4) as usize;
        // How much bluer than red a texel is: the cooler, the higher.
        let coolness = |face: usize, row: u32| {
            let at = face * face_bytes
                + ((row * SKY_LIGHT_FACE_PX + SKY_LIGHT_FACE_PX / 2) * 4) as usize;
            i32::from(data[at + 2]) - i32::from(data[at])
        };
        let middle = SKY_LIGHT_FACE_PX / 2;

        assert!(
            coolness(2, middle) > 0,
            "the +Y face looks up at the cool roof"
        );
        assert!(
            coolness(3, middle) < 0,
            "the -Y face looks down at the warm cloud sea"
        );
        // On a side face the first row is the top, a half-turn up from the horizon.
        for face in [0, 1, 4, 5] {
            let (top, horizon, bottom) = (
                coolness(face, 0),
                coolness(face, middle),
                coolness(face, SKY_LIGHT_FACE_PX - 1),
            );
            assert!(
                top > bottom,
                "face {face} is cooler at the top: {top} {bottom}"
            );
            assert!(
                top > horizon,
                "face {face} is cooler above the horizon: {top} {horizon}"
            );
        }
    }

    fn live_home_at(scratch: &Scratch, choice: &str, tick: HomeTick) -> App {
        let mut app = live_home_with_the_choice(scratch, choice);
        stand_the_clock_at(&mut app, tick);
        app
    }

    const NOON: HomeTick = TICKS_PER_DAY / 2;
    const NIGHT: HomeTick = DUSK_TICK + DUSK_FADE_TICKS;

    fn sky_light_texels(app: &App, camera: Entity) -> Vec<u8> {
        let light = app
            .world()
            .get::<GeneratedEnvironmentMapLight>(camera)
            .expect("a sky light");
        app.world()
            .resource::<Assets<Image>>()
            .get(&light.environment_map)
            .and_then(|image| image.data.clone())
            .expect("the sky light's cubemap")
    }

    /// The linear colour of the middle texel of `face` in the row `row`.
    fn texel(texels: &[u8], face: u32, row: u32) -> LinearRgba {
        let side = SKY_LIGHT_FACE_PX;
        let at = ((face * side * side + row * side + side / 2) * 4) as usize;
        Srgba::rgba_u8(texels[at], texels[at + 1], texels[at + 2], texels[at + 3]).into()
    }

    #[test]
    fn rock_city_keeps_its_sunset_light() {
        let scratch = Scratch::new("city-look-rock-city-sunset");
        let mut app = launch_app_with(&scratch, &["--rock-city"], add_headless_visibility);
        app.update();
        app.update();
        let camera = the_home_camera(&mut app);
        let sun = the_sun(&mut app);
        let entity = app.world().entity(camera);

        assert_eq!(sun.color, Color::srgb(1.0, 0.82, 0.60));
        assert!((elevation(&sun) - 30.0_f32.to_radians()).abs() < 1e-4);
        let sky = entity.get::<GeneratedEnvironmentMapLight>().unwrap();
        assert_eq!(sky.intensity, 1_200.0);
        assert_eq!(
            entity.get::<DistanceFog>().unwrap().color.to_linear(),
            Color::srgb(0.58, 0.45, 0.38).to_linear()
        );
        let texels = sky_light_texels(&app, camera);
        let expected = [
            (2, SKY_LIGHT_FACE_PX / 2, Vec3::new(0.10, 0.14, 0.24)),
            (0, SKY_LIGHT_FACE_PX / 2, Vec3::new(0.95, 0.55, 0.30)),
            (3, SKY_LIGHT_FACE_PX / 2, Vec3::new(0.35, 0.25, 0.22)),
        ];
        for (face, row, colour) in expected {
            let seen = texel(&texels, face, row).to_vec3();
            assert!(seen.abs_diff_eq(colour, 0.1), "face {face}: {seen}");
        }
    }

    #[test]
    fn noons_sun_is_paler_and_higher_than_rock_citys() {
        let scratch = Scratch::new("city-look-noon-sun");
        let mut app = playtest_home_with_the_choice(&scratch, "on");
        stand_the_clock_at(&mut app, NOON);
        let noon = the_sun(&mut app);
        tap(&mut app, KeyCode::F3);
        let rock_city = the_sun(&mut app);

        let paleness = |sun: &Sun| sun.color.to_linear().blue / sun.color.to_linear().red;
        assert!(paleness(&noon) > paleness(&rock_city) + 0.3);
        assert!(paleness(&noon) < 1.0, "the noon sun stays a little warm");
        assert!(elevation(&noon) > elevation(&rock_city) + 10.0_f32.to_radians());
    }

    #[test]
    fn noons_sky_light_is_blue_overhead_and_not_amber_at_the_horizon() {
        let scratch = Scratch::new("city-look-noon-sky");
        let mut app = live_home_at(&scratch, "on", NOON);
        let camera = the_home_camera(&mut app);
        let texels = sky_light_texels(&app, camera);

        let overhead = texel(&texels, 2, SKY_LIGHT_FACE_PX / 2);
        let horizon = texel(&texels, 0, SKY_LIGHT_FACE_PX / 2);
        assert!(overhead.blue > 2.0 * overhead.red, "{overhead:?}");
        assert!(horizon.blue >= horizon.red, "{horizon:?}");
    }

    #[test]
    fn dusk_reaches_the_gold_of_the_sunset_under_a_stronger_sky_light() {
        let scratch = Scratch::new("city-look-dusk-gold");
        let mut app = live_home_at(&scratch, "on", NOON);
        let noon = the_sun(&mut app);
        stand_the_clock_at(&mut app, DUSK_TICK);
        let camera = the_home_camera(&mut app);
        let dusk = the_sun(&mut app);
        let dusk_sky = sky_light_texels(&app, camera);
        let entity = app.world().entity(camera);

        assert_eq!(dusk.color, ROCK_CITY_DAYLIGHT.sun_tint);
        assert_eq!(dusk.place, noon.place, "the hour does not turn the sun");
        let strength = entity
            .get::<GeneratedEnvironmentMapLight>()
            .unwrap()
            .intensity;
        assert_eq!(strength, HOME_DUSK.sky_light_cd_m2);
        assert!(strength > ROCK_CITY_DAYLIGHT.sky_light_cd_m2);
        assert_eq!(
            entity.get::<DistanceFog>().unwrap().color.to_linear(),
            ROCK_CITY_DAYLIGHT.haze.to_linear()
        );
        assert_eq!(
            dusk_sky,
            sky_cubemap(ROCK_CITY_DAYLIGHT.sky).data.expect("texels")
        );
    }

    /// Every number of the light that the hour may change.
    fn hourly_values(light: Daylight) -> Vec<f32> {
        let mut values = vec![light.sky_light_cd_m2];
        for colour in [light.sun_tint, light.haze] {
            values.extend(colour.to_linear().to_f32_array());
        }
        for colour in [light.sky.zenith, light.sky.horizon, light.sky.nadir] {
            values.extend(colour.to_array());
        }
        values
    }

    /// The most of its range that a value of the light may change in one tick. The fastest change
    /// is the dusk's, 20 ticks long. It is eased, so its middle tick takes 1.5 even ticks' worth,
    /// 0.075 of the change, which the sky's steps round up to three of 32. A fourth step leaves
    /// room for the tint and the haze, which mix in sRGB and are measured here in linear.
    const STEEPEST_TICK_SHARE: f32 = 4.0 / SKY_BLEND_STEPS;

    #[test]
    fn homes_light_changes_without_a_jump_through_a_whole_day() {
        let day: Vec<Vec<f32>> = (0..TICKS_PER_DAY)
            .map(|tick| hourly_values(home_daylight_at(tick)))
            .collect();

        for value in 0..day[0].len() {
            let over_the_day = || day.iter().map(|hour| hour[value]);
            let range =
                over_the_day().fold(f32::MIN, f32::max) - over_the_day().fold(f32::MAX, f32::min);
            let next_hours = day.iter().cycle().skip(1);
            for (tick, (hour, next)) in day.iter().zip(next_hours).enumerate() {
                let step = (next[value] - hour[value]).abs();
                assert!(
                    step <= range * STEEPEST_TICK_SHARE + 1e-5,
                    "value {value} jumps by {step} of {range} after tick {tick}"
                );
            }
        }
    }

    #[test]
    fn a_whole_day_and_the_next_need_only_a_few_sky_cubemaps() {
        let mut sky_lights = SkyLights::default();
        let mut images = Assets::<Image>::default();

        for tick in (0..TICKS_PER_DAY).chain(0..TICKS_PER_DAY) {
            sky_lights.of(home_daylight_at(tick).sky, &mut images);
        }

        // One run of steps from the night to the dusk and one from the dusk to noon.
        assert!(images.len() <= 65, "{} cubemaps", images.len());
    }

    /// The cosine-weighted mean radiance the cubemap throws on a level surface facing up.
    fn radiance_from_above(texels: &[u8]) -> Vec3 {
        let (mut sum, mut weight) = (Vec3::ZERO, 0.0);
        for (index, bytes) in texels.as_chunks::<4>().0.iter().enumerate() {
            let index = index as u32;
            let face = index / (SKY_LIGHT_FACE_PX * SKY_LIGHT_FACE_PX);
            let in_face = index % (SKY_LIGHT_FACE_PX * SKY_LIGHT_FACE_PX);
            let (column, row) = (in_face % SKY_LIGHT_FACE_PX, in_face / SKY_LIGHT_FACE_PX);
            let direction = texel_direction(face, column, row);
            let across = |at: u32| 2.0 * (at as f32 + 0.5) / SKY_LIGHT_FACE_PX as f32 - 1.0;
            let solid_angle = (1.0 + across(column).powi(2) + across(row).powi(2)).powf(-1.5);
            let share = direction.y.max(0.0) * solid_angle;
            let colour = LinearRgba::from(Srgba::rgb_u8(bytes[0], bytes[1], bytes[2]));
            sum += colour.to_vec3() * share;
            weight += share;
        }
        sum / weight
    }

    /// The luminance of a level slab of the city's pale stone under `light`, in cd/m².
    fn on_stone(light: Vec3) -> f32 {
        const STONE: Vec3 = Vec3::new(0.27, 0.20, 0.135);
        const LUMINANCE: Vec3 = Vec3::new(0.2126, 0.7152, 0.0722);
        (STONE * light).dot(LUMINANCE)
    }

    fn ambient_light() -> Vec3 {
        Vec3::splat(GlobalAmbientLight::default().brightness)
    }

    /// The luminance a level slab of the city's pale stone gets in the shade of a building: the
    /// sky light and the ambient light, and the sun too where the sun casts no shadow.
    fn light_on_shaded_stone(app: &mut App) -> f32 {
        let camera = the_home_camera(app);
        let sun = the_sun(app);
        let world = app.world_mut();
        let illuminance = world
            .query_filtered::<&DirectionalLight, With<PreviewSun>>()
            .single(world)
            .unwrap()
            .illuminance;
        let mut light = ambient_light();
        if !sun.casts_shadows {
            let on_the_ground = illuminance * elevation(&sun).sin() / std::f32::consts::PI;
            light += sun.color.to_linear().to_vec3() * on_the_ground;
        }
        if let Some(sky) = app.world().get::<GeneratedEnvironmentMapLight>(camera) {
            let intensity = sky.intensity;
            light += radiance_from_above(&sky_light_texels(app, camera)) * intensity;
        }
        on_stone(light)
    }

    /// The luminance of level shaded stone in live Home's light at a tick of the day. A wall sees
    /// other parts of the sky, and is not judged.
    fn shade_at(tick: HomeTick) -> f32 {
        let daylight = home_daylight_at(tick);
        let texels = sky_cubemap(daylight.sky).data.expect("texels");
        on_stone(ambient_light() + radiance_from_above(&texels) * daylight.sky_light_cd_m2)
    }

    /// A thousandth: less than a tenth of one level of an 8-bit picture at the shade's brightness,
    /// so it forgives rounding and nothing that shows.
    const SHADE_RISE_TOLERANCE: f32 = 0.001;

    /// Each tick is held against the darkest before it, so that small rises cannot add up.
    fn assert_the_shade_never_brightens(ticks: impl Iterator<Item = HomeTick>) {
        let mut darkest = f32::MAX;
        for tick in ticks {
            let shade = shade_at(tick);
            assert!(
                shade <= darkest * (1.0 + SHADE_RISE_TOLERANCE),
                "tick {tick}: the shade rises to {shade} after {darkest}"
            );
            darkest = darkest.min(shade);
        }
    }

    #[test]
    fn the_shaded_stone_never_brightens_from_noon_into_the_night() {
        assert_the_shade_never_brightens(NOON..=NIGHT);
    }

    #[test]
    fn the_shaded_stone_never_darkens_from_the_night_up_to_noon() {
        assert_the_shade_never_brightens((0..=NOON).rev());
    }

    #[test]
    fn night_with_the_look_is_no_darker_than_without_it_and_is_blue() {
        let scratch_on = Scratch::new("city-look-night-on");
        let scratch_off = Scratch::new("city-look-night-off");
        let mut on = live_home_at(&scratch_on, "on", NIGHT);
        let mut off = live_home_at(&scratch_off, "off", NIGHT);

        let (with, without) = (
            light_on_shaded_stone(&mut on),
            light_on_shaded_stone(&mut off),
        );
        assert!(with >= without, "{with} against {without}");
        let camera = the_home_camera(&mut on);
        let sky = radiance_from_above(&sky_light_texels(&on, camera));
        assert!(sky.z > 2.0 * sky.x, "the night's sky light is blue: {sky}");
        let moon = the_sun(&mut on).color.to_linear();
        assert!(moon.blue > moon.green && moon.green > moon.red);
    }

    #[test]
    fn a_paused_clock_leaves_homes_light_as_it_is() {
        let scratch = Scratch::new("city-look-paused");
        let mut app = live_home_at(&scratch, "on", DUSK_TICK - 10);
        let camera = the_home_camera(&mut app);
        let light = |app: &mut App| {
            let texels = sky_light_texels(app, camera);
            (the_sun(app), texels)
        };
        let before = light(&mut app);

        for _ in 0..30 {
            app.update();
        }

        assert_eq!(light(&mut app), before);
    }

    /// The farthest ground the top edge of the picture shows when the camera is `distance_m` from
    /// its focus, over flat ground at the focus's height, at the tilt the zoom gives there.
    fn farthest_ground_m(orbit: &Orbit, fov: f32, distance_m: f32) -> f32 {
        let tilt = orbit
            .zoom_pitch
            .map_or(orbit.pitch, |zoom| zoom.pitch_at(distance_m));
        let top_edge = tilt - fov / 2.0;
        if top_edge <= 0.0 {
            return f32::INFINITY;
        }
        distance_m * tilt.sin() / top_edge.sin()
    }

    fn fog_share(distance_m: f32) -> f32 {
        ((distance_m - FOG_START_M) / (FOG_END_M - FOG_START_M)).clamp(0.0, 1.0)
    }

    #[test]
    fn the_fog_hazes_the_far_half_of_the_city_and_leaves_the_near_views_clear() {
        let scratch = Scratch::new("city-look-fog-start");
        let mut app = launch_app_with(&scratch, &["--rock-city"], add_headless_visibility);
        app.update();
        let camera = the_home_camera(&mut app);
        let world = app.world();
        let orbit = world.get::<OrbitCamera>(camera).unwrap().0;
        let Projection::Perspective(lens) = world.get::<Projection>(camera).unwrap() else {
            panic!("expected a perspective Home camera");
        };
        let reach = |distance_m| farthest_ground_m(&orbit, lens.fov, distance_m);
        let deck = &world.resource::<HomeLook>().table.deck;
        let [width, depth] = deck.size_m.map(|metres| metres as f32);
        let far_corner = orbit.distance + width.hypot(depth) / 2.0;

        // The views from 222 m down to the closest show no ground the haze reaches.
        for near in [222.0, 40.0, orbit.min_distance] {
            assert!(
                reach(near) < FOG_START_M,
                "the {near} m view reaches {} m, into the haze from {FOG_START_M} m",
                reach(near)
            );
        }
        // The opening: the far half of the city, from its centre to its far corner, is in the
        // haze, and the far edge of the picture takes a slight share of it.
        assert!(FOG_START_M < orbit.distance, "the centre is clear");
        assert!(fog_share(far_corner) >= 0.10, "the far corner is clear");
        let edge = fog_share(reach(orbit.distance));
        assert!(
            (0.10..=0.30).contains(&edge),
            "the opening's far edge takes {edge}"
        );
        // The 2,400 m stop: the whole city is far, and the haze is clear.
        assert!(fog_share(orbit.max_distance) >= 0.30);
    }

    #[test]
    fn f4_dims_the_light_in_the_frame_it_is_pressed() {
        let scratch = Scratch::new("city-look-f4-same-frame");
        let mut app = launch_app_with(&scratch, &["--rock-city"], add_headless_visibility);
        app.update();
        app.update();
        let camera = the_home_camera(&mut app);
        let sky_light = |app: &App| {
            app.world()
                .entity(camera)
                .get::<GeneratedEnvironmentMapLight>()
                .unwrap()
                .intensity
        };
        let original = sky_light(&app);

        key(&mut app, KeyCode::F4, ButtonState::Pressed);
        app.update();

        assert!(
            sky_light(&app) < original,
            "the sky light is still the old light in the frame F4 changed it"
        );
    }
}
