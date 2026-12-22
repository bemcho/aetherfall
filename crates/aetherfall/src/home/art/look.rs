//! The Rock City look (plan step 2d.2, light): what the Home camera carries, so the new city reads
//! like the combined master painting (`assets/art/splash/rock-city.png`): warm, high contrast, deep
//! blue shade and a dark cloud sea. The Rock City view (`--rock-city` and F3) always carries it;
//! live Home does unless the player's `game.gfx_home_look` choice is `off`
//! ([`view_carries_the_look`]).
//!
//! Every value is a named constant here, but for those of bloom, SSAO and SMAA, which
//! `graphics.rs` holds. The battle camera is another entity and is not touched.
//!
//! What it carries, and why each piece:
//! - [`CityLook`], which asks `graphics.rs` for the camera's part of the look: bloom, SSAO with
//!   its prepasses, and SMAA instead of MSAA.
//! - [`TONEMAPPER`], one constant to flip after the walk pictures (TonyMcMapface, AcesFitted or AgX).
//! - A sky light: a generated environment map of the sunset sky ([`sky_cubemap`]), so shaded
//!   sides pick up the sky's colour. It follows [`TableLight`] like the Table glow does: the Home
//!   clock in live Home, F4 in the Rock City view.
//! - Fog ([`fog`]) in the sunset colour, which follows the same daylight. It tints the city only:
//!   the sky cards, the far islands and the cloud sea are `SkyMaterial`'s own shader and take no fog.

use std::fmt;

use bevy::{
    asset::RenderAssetUsages,
    color::ColorToPacked,
    core_pipeline::tonemapping::Tonemapping,
    light::{EnvironmentMapLight, GeneratedEnvironmentMapLight},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use gt_settings::{Settings, SettingsSystems};

use super::sky::SkyDepthPrepass;
use crate::{
    AppState,
    graphics::{self, CityLook},
    home::{
        HomeMode, TableLight, light::daylight_share, preview_light::PreviewLight,
        table_light_consumers,
    },
};

/// The choice's key: `game.gfx_home_look` in the settings file.
const HOME_LOOK_SETTING: &str = "gfx_home_look";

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
/// The light of the sky at full daylight, in cd/m². The Table sun gives a lit wall about
/// 1,900 cd/m²; the average of the sky below is about a third of its value here, so the shade
/// stands near a fifth of the lit side, as in the painting, where the shaded faces stay readable.
const SKY_LIGHT_CD_M2: f32 = 1_200.0;
/// Colours of the sky light, linear. Overhead the dark blue-grey cloud roof; at the horizon the
/// warm amber of the sunset; below, the cloud sea lit warm from the side.
const SKY_ZENITH: Vec3 = Vec3::new(0.10, 0.14, 0.24);
const SKY_HORIZON: Vec3 = Vec3::new(0.95, 0.55, 0.30);
const SKY_NADIR: Vec3 = Vec3::new(0.35, 0.25, 0.22);
/// How fast the gradient leaves the horizon colour: below 1 the zenith colour arrives early, so
/// the upward faces get the cool shade and only the sideways ones the warm band.
const SKY_ZENITH_EASE: f32 = 0.6;
const SKY_NADIR_EASE: f32 = 0.5;

/// The fog colour of the sunset haze, sRGB, and where it takes hold. The colour is the sky's own
/// at the city's edge, a touch warmer and darker: the sky around the city in the batch 5 2,400 m
/// picture (walk-city-visit.LFHqEW) averages sRGB (149, 124, 107) before the tonemapper, and a
/// haze darker than the sky would dim the city rather than blend it in.
/// The haze starts at 800 m and is full at 5,000 m. The farthest ground a picture shows is about
/// 320 m at 222 m and 60 m at 40 m (the top edge of the frame at the zoom's own tilt), so the near
/// views are clear. At the 970 m opening the far edge of the city is about 1,380 m away and takes
/// about 14% haze, and at the 2,400 m stop the city stands about 38% in it: slight where the
/// painting's haze is slight, clear where the city is far. Only the city and the district blocks
/// take it: the sky cards, the far islands and the cloud sea never call Bevy's fog.
const FOG_COLOUR: Color = Color::srgb(0.58, 0.45, 0.38);
const FOG_START_M: f32 = 800.0;
const FOG_END_M: f32 = 5_000.0;
const _: () = assert!(FOG_START_M < FOG_END_M, "the fog must start before it ends");

/// Whether the player wants the look in live Home, as `game.gfx_home_look` stores it.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::home) enum HomeLookSetting {
    #[default]
    On,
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
                .run_if(in_state(AppState::Home)),
        );
}

fn fog(daylight: f32) -> DistanceFog {
    DistanceFog {
        color: fog_colour(daylight),
        falloff: FogFalloff::Linear {
            start: FOG_START_M,
            end: FOG_END_M,
        },
        ..default()
    }
}

/// The haze dims with the daylight: a night must not stand in a sunset fog.
fn fog_colour(daylight: f32) -> Color {
    let LinearRgba {
        red,
        green,
        blue,
        alpha,
    } = FOG_COLOUR.to_linear();
    Color::linear_rgba(red * daylight, green * daylight, blue * daylight, alpha)
}

fn sky_light_intensity(daylight: f32) -> f32 {
    SKY_LIGHT_CD_M2 * daylight
}

/// The sky's radiance in one direction, linear: warm at the horizon, cool overhead, warm cloud
/// below. It depends on the height only, so it turns with no orbit and needs no sun bearing.
fn sky_radiance(direction: Vec3) -> Vec3 {
    let height = direction.y;
    if height >= 0.0 {
        SKY_HORIZON.lerp(SKY_ZENITH, height.powf(SKY_ZENITH_EASE))
    } else {
        SKY_HORIZON.lerp(SKY_NADIR, (-height).powf(SKY_NADIR_EASE))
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

fn sky_texel(direction: Vec3) -> [u8; 4] {
    let radiance = sky_radiance(direction);
    Srgba::from(LinearRgba::rgb(radiance.x, radiance.y, radiance.z)).to_u8_array()
}

/// The sunset sky as a cubemap: six stacked faces of sRGB texels.
fn sky_cubemap() -> Image {
    let mut texels = Vec::with_capacity((6 * SKY_LIGHT_FACE_PX * SKY_LIGHT_FACE_PX * 4) as usize);
    for face in 0..6 {
        for row in 0..SKY_LIGHT_FACE_PX {
            for column in 0..SKY_LIGHT_FACE_PX {
                texels.extend(sky_texel(texel_direction(face, column, row)));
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

fn city_look(sky: Handle<Image>) -> impl Bundle {
    (
        CityLook,
        TONEMAPPER,
        GeneratedEnvironmentMapLight {
            environment_map: sky,
            intensity: sky_light_intensity(1.0),
            ..default()
        },
        fog(1.0),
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
        if !std::mem::replace(&mut *has_warned, true) {
            warn!("{unknown}; it counts as on");
        }
        HomeLookSetting::default()
    });
    let first_read = setting.is_added();
    if setting.set_if_neq(chosen) || first_read {
        info!("Home golden light: {chosen:?}");
    }
}

/// Puts the look on the Home camera while its view carries it, and takes it off otherwise.
fn carry_the_look(
    mut commands: Commands,
    mode: Res<HomeMode>,
    setting: Res<HomeLookSetting>,
    cameras: HomeCameras,
    mut images: ResMut<Assets<Image>>,
    mut sky_light: Local<Option<Handle<Image>>>,
) {
    let wanted = view_carries_the_look(*mode, *setting);
    for (camera, carries) in &cameras {
        if wanted && !carries {
            let sky = sky_light
                .get_or_insert_with(|| images.add(sky_cubemap()))
                .clone();
            commands.entity(camera).insert(city_look(sky));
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

/// The Home clock, and F4's dawn and night, dim the sky light and the haze with the Table glow's
/// daylight. The generator copies the light's intensity into its `EnvironmentMapLight` once, so
/// both are set.
fn follow_the_daylight(light: Option<Res<TableLight>>, mut cameras: DaylightLooks) {
    let daylight = light.map_or(1.0, |light| daylight_share(light.daylight_pm));
    let (haze, intensity) = (fog_colour(daylight), sky_light_intensity(daylight));
    for (mut fog, mut generated, filtered) in &mut cameras {
        if fog.color != haze {
            fog.color = haze;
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
            driver::{HomeGame, HomeLook},
            light::{NIGHT_PM, daylight_pm},
            live_home_app,
            preview_light::PreviewSun,
            tests::add_headless_visibility,
        },
        tests::{Scratch, key, launch_app_with, tap},
    };
    use af_home::time::tick_of_day;
    use bevy::{
        anti_alias::smaa::Smaa,
        camera::Hdr,
        core_pipeline::{
            core_3d::DEPTH_PREPASS_TEXTURE_SUPPORTED,
            prepass::{DepthPrepass, NormalPrepass},
        },
        ecs::schedule::SingleThreadedExecutor,
        input::ButtonState,
        light::CascadeShadowConfig,
        log::tracing_subscriber::{self, util::SubscriberInitExt},
        pbr::ScreenSpaceAmbientOcclusion,
        post_process::bloom::Bloom,
        render::view::Msaa,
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

    fn the_clocks_daylight(app: &App) -> f32 {
        let tick = app.world().resource::<HomeGame>().sim.tick();
        daylight_share(daylight_pm(tick_of_day(tick)))
    }

    /// Every part of the look, with the sky light and the haze of `daylight`. The values of bloom,
    /// SSAO and SMAA are pinned in `graphics.rs`, whose one system gives them to every view.
    fn assert_carries_the_whole_look(app: &App, camera: Entity, daylight: f32) {
        let entity = app.world().entity(camera);

        assert!(entity.contains::<CityLook>());
        assert_eq!(entity.get::<Tonemapping>(), Some(&TONEMAPPER));
        assert_eq!(entity.get::<Msaa>(), Some(&Msaa::Off));
        assert!(entity.contains::<Hdr>());
        assert!(entity.contains::<DepthPrepass>() && entity.contains::<NormalPrepass>());
        assert!(entity.contains::<Bloom>() && entity.contains::<ScreenSpaceAmbientOcclusion>());
        assert!(entity.contains::<Smaa>());
        let sky = entity
            .get::<GeneratedEnvironmentMapLight>()
            .expect("a sky light");
        assert_eq!(sky.intensity, sky_light_intensity(daylight));
        let fog = entity.get::<DistanceFog>().expect("a fog");
        assert_eq!(fog.color, fog_colour(daylight));
        assert!(matches!(
            fog.falloff,
            FogFalloff::Linear { start, end } if start == FOG_START_M && end == FOG_END_M
        ));
    }

    fn store_the_choice(scratch: &Scratch, value: &str) {
        let line = format!("game.{HOME_LOOK_SETTING} = {value}\n");
        fs::write(scratch.0.join("settings.txt"), line).expect("a settings file");
    }

    /// Changes the choice in the running game, as the Settings screen does.
    fn choose(app: &mut App, value: &str) {
        app.world_mut().write_message(SetGameValue {
            key: HOME_LOOK_SETTING.to_owned(),
            value: value.to_owned(),
        });
        app.update();
    }

    fn live_home_with_the_choice(scratch: &Scratch, value: &str) -> App {
        store_the_choice(scratch, value);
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

    fn assert_the_city_sun(app: &mut App) {
        let sun = the_sun(app);
        assert!(sun.casts_shadows);
        assert_ne!(sun.color, DirectionalLight::default().color);
        // 30 degrees above the horizon.
        assert!(((-*sun.place.forward()).y - 0.5).abs() < 1e-4);
    }

    /// The camera and the sun as live Home had them before it got the look.
    fn assert_no_trace_of_the_look(app: &mut App, camera: Entity) {
        let skys_own: &[&str] = if DEPTH_PREPASS_TEXTURE_SUPPORTED {
            &["depth prepass"]
        } else {
            &[]
        };
        assert_eq!(camera_effects(app, camera), skys_own);
        let entity = app.world().entity(camera);
        // A headless camera without these draws with Bevy's defaults.
        assert_eq!(
            entity.get::<Tonemapping>().copied().unwrap_or_default(),
            Tonemapping::default()
        );
        assert_eq!(
            entity.get::<Msaa>().copied().unwrap_or_default(),
            Msaa::Sample4
        );
        assert_the_spawned_sun(app);
    }

    fn assert_the_look_and_its_sun(app: &mut App, camera: Entity, daylight: f32) {
        assert_carries_the_whole_look(app, camera, daylight);
        assert_the_city_sun(app);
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
    fn the_stored_values_name_on_and_off_and_a_missing_one_is_on() {
        let table = [
            (None, Ok(HomeLookSetting::On)),
            (Some("on"), Ok(HomeLookSetting::On)),
            (Some("off"), Ok(HomeLookSetting::Off)),
            (Some("dim"), Err(UnknownHomeLook("dim".to_owned()))),
        ];

        for (stored, expected) in table {
            assert_eq!(HomeLookSetting::from_stored(stored), expected, "{stored:?}");
        }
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
    fn live_home_with_the_choice_off_draws_as_it_did_before_the_look() {
        let scratch = Scratch::new("city-look-stored-off");
        let mut app = live_home_with_the_choice(&scratch, "off");
        let camera = the_home_camera(&mut app);

        for _ in 0..3 {
            assert_no_trace_of_the_look(&mut app, camera);
            app.update();
        }
    }

    #[test]
    fn rock_city_carries_the_look_with_the_choice_off() {
        let scratch = Scratch::new("city-look-rock-city-off");
        store_the_choice(&scratch, "off");
        let mut app = launch_app_with(&scratch, &["--rock-city"], add_headless_visibility);
        app.update();
        app.update();
        let camera = the_home_camera(&mut app);

        assert_the_look_and_its_sun(&mut app, camera, 1.0);
    }

    #[test]
    fn an_unknown_choice_counts_as_on_and_is_warned_of_once() {
        let scratch = Scratch::new("city-look-unknown-choice");
        store_the_choice(&scratch, "dim");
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

        assert_eq!(log.matches("is not on or off").count(), 1, "{log}");
        let camera = the_home_camera(&mut app);
        let daylight = the_clocks_daylight(&app);
        assert_the_look_and_its_sun(&mut app, camera, daylight);
    }

    #[test]
    fn the_choice_switches_a_running_live_home_both_ways() {
        let scratch = Scratch::new("city-look-switch");
        let mut app = live_home_app(&scratch, add_headless_visibility);
        let camera = the_home_camera(&mut app);
        let effects_with_the_look = camera_effects(&app, camera);
        let sun_with_the_look = the_sun(&mut app);

        for _ in 0..2 {
            choose(&mut app, "off");
            assert_no_trace_of_the_look(&mut app, camera);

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
        fs::write(scratch.0.join("settings.txt"), "game.clouds = high\n").expect("a settings file");
        let mut app = live_home_app(&scratch, add_headless_visibility);
        app.update();
        let camera = the_home_camera(&mut app);

        for choice in ["off", "on", "off"] {
            choose(&mut app, choice);
            let effects = camera_effects(&app, camera);
            assert!(effects.contains(&"HDR"), "{choice}: {effects:?}");
            assert!(effects.contains(&"depth prepass"), "{choice}: {effects:?}");
        }
    }

    #[test]
    fn f3_shows_the_look_with_the_choice_off_and_takes_all_of_it_back() {
        let scratch = Scratch::new("city-look-f3-off");
        let mut app = live_home_with_the_choice(&scratch, "off");
        let camera = the_home_camera(&mut app);

        for _ in 0..2 {
            tap(&mut app, KeyCode::F3);
            assert_the_look_and_its_sun(&mut app, camera, 1.0);

            tap(&mut app, KeyCode::F3);
            assert_no_trace_of_the_look(&mut app, camera);
        }
    }

    #[test]
    fn a_choice_made_in_the_f3_view_shows_on_the_way_back() {
        let scratch = Scratch::new("city-look-choice-in-f3");
        let mut app = live_home_app(&scratch, add_headless_visibility);
        let camera = the_home_camera(&mut app);

        tap(&mut app, KeyCode::F3);
        choose(&mut app, "off");
        assert_the_look_and_its_sun(&mut app, camera, 1.0);

        tap(&mut app, KeyCode::F3);
        assert_no_trace_of_the_look(&mut app, camera);
    }

    #[test]
    fn f9_to_battle_and_back_keeps_live_home_without_the_look() {
        let scratch = Scratch::new("city-look-f9-off");
        let mut app = live_home_with_the_choice(&scratch, "off");

        tap(&mut app, KeyCode::F9);
        tap(&mut app, KeyCode::F9);
        app.update();

        let camera = the_home_camera(&mut app);
        assert_no_trace_of_the_look(&mut app, camera);
    }

    #[test]
    fn f9_from_the_f3_view_with_the_choice_off_comes_back_to_the_look() {
        let scratch = Scratch::new("city-look-f3-f9-off");
        let mut app = live_home_with_the_choice(&scratch, "off");
        tap(&mut app, KeyCode::F3);

        tap(&mut app, KeyCode::F9);
        tap(&mut app, KeyCode::F9);
        app.update();

        let camera = the_home_camera(&mut app);
        assert_the_look_and_its_sun(&mut app, camera, 1.0);
    }

    fn luminance(color: Color) -> f32 {
        let linear = color.to_linear();
        linear.red + linear.green + linear.blue
    }

    /// A bare app with only the look's system, on live Home with the look on.
    fn look_app() -> App {
        let mut app = App::new();
        app.insert_resource(HomeMode::Live)
            .init_resource::<HomeLookSetting>()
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
        assert_eq!(sky.intensity, SKY_LIGHT_CD_M2);
        let fog = entity.get::<DistanceFog>().expect("a fog");
        assert_eq!(fog.color, fog_colour(1.0));
        assert!(matches!(
            fog.falloff,
            FogFalloff::Linear { start, end } if start == FOG_START_M && end == FOG_END_M
        ));
    }

    #[test]
    fn live_home_carries_the_look_from_its_first_frame() {
        let scratch = Scratch::new("city-look-live-home");
        let mut app = live_home_app(&scratch, add_headless_visibility);
        let camera = the_home_camera(&mut app);

        assert_carries_the_whole_look(&app, camera, the_clocks_daylight(&app));
    }

    #[test]
    fn f3_keeps_the_look_and_changes_only_the_hour() {
        let scratch = Scratch::new("city-look-f3");
        let mut app = live_home_app(&scratch, add_headless_visibility);
        let camera = the_home_camera(&mut app);

        for _ in 0..2 {
            tap(&mut app, KeyCode::F3);
            assert_carries_the_whole_look(&app, camera, 1.0);

            tap(&mut app, KeyCode::F3);
            assert_carries_the_whole_look(&app, camera, the_clocks_daylight(&app));
        }
    }

    #[test]
    fn the_battle_camera_has_none_of_the_look_and_home_comes_back_with_it() {
        let scratch = Scratch::new("city-look-f9");
        let mut app = live_home_app(&scratch, add_headless_visibility);

        tap(&mut app, KeyCode::F9);
        let world = app.world_mut();
        let battle = world
            .query_filtered::<Entity, With<Camera3d>>()
            .single(world)
            .unwrap();
        let entity = world.entity(battle);
        assert!(!entity.contains::<CityLook>());
        assert!(!entity.contains::<Bloom>());
        assert!(!entity.contains::<ScreenSpaceAmbientOcclusion>());
        assert!(!entity.contains::<Smaa>());
        assert!(!entity.contains::<GeneratedEnvironmentMapLight>());
        assert!(!entity.contains::<DistanceFog>());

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
        .add_systems(PostUpdate, follow_the_daylight);
        let camera = app
            .world_mut()
            .spawn((
                CityLook,
                fog(1.0),
                GeneratedEnvironmentMapLight::default(),
                EnvironmentMapLight::default(),
            ))
            .id();
        app.update();

        let intensity = sky_light_intensity(daylight_share(NIGHT_PM));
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
        let image = sky_cubemap();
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
        let image = sky_cubemap();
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

        // The 222 m and the closest views show no ground the haze reaches.
        for near in [222.0, orbit.min_distance] {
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
