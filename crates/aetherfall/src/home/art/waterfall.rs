//! The real waterfall: the canal's water bends over the lip, tears into white, falls as a lit volume
//! and is carried off as mist. The Game tab's "Real waterfall" row turns it on and off
//! (`waterfall/setting.rs`).
//!
//! - **Four layers.** The city's own sheets, torn open past the lip (`water.rs`, `city_flow.wesl`); the
//!   body, the torn water, the splashes and the mist in one march (`home_waterfall.wesl`); loose drops
//!   near by, and wet stone with strings of water beside the fall (`home_waterfall_upsample.wesl`).
//! - **Whole or not at all.** The city keeps the fall it has until the real one was drawn, and has it
//!   back when a frame lacks the real one ([`HeldFall`]). The main world hears of a frame only after
//!   it has dressed the next, so either change takes hold in the second frame after: both falls are
//!   drawn for about two frames when the real one first stands. When a map or a pipeline can never be
//!   had, the city keeps its own for the launch, and the log says why.
//! - **The loading cover** waits for its first ready frame while it can still come
//!   ([`waterfall_pending`]), so that Home does not open on one fall and change to the other.
//! - **Out of sight** none of its passes is recorded, and it stands all the same (`render.rs`).
//! - **One clock**, [`WeatherClock`]: Pause, Settings and Reduce Motion hold the water with it.
//! - **Maps** (`waterfall/maps.rs`) travel with the city's release. Without them there is no row.
//! - **Its parts:** the water's path (`path.rs`), its light and the quay's lamps (`light.rs`), and the
//!   passes (`render.rs`).
//! - **`gt_*`.** `gt_settings` has the row. Nothing else fits, for the reasons `weather.rs` gives.

use std::time::Duration;

use bevy::{
    anti_alias::taa::TemporalAntiAliasing,
    asset::{AssetEventSystems, LoadState},
    diagnostic::FrameCount,
    ecs::system::SystemParam,
    prelude::*,
    render::view::Msaa,
};

use super::{DepthSamples, HomeWeather, WeatherClock, follow_the_daylight};
use crate::{
    AppState,
    home::{
        art::{
            storm::{SeaDrawn, Storm},
            water::{FallenSheet, FlowMaterial, ShaderReport, ShaderWatch, SheetBuild, TornFlow},
        },
        table_light_consumers,
    },
};

#[path = "waterfall/light.rs"]
mod light;
#[path = "waterfall/maps.rs"]
mod maps;
#[path = "waterfall/path.rs"]
mod path;
#[path = "waterfall/render.rs"]
mod render;
#[path = "waterfall/setting.rs"]
mod setting;

pub(in crate::home::art) use self::light::evening_light;
use self::{
    light::{FallLight, LightOnTheFall, hang_the_lamps, light_the_lamps},
    maps::FallMaps,
    path::wind_gain,
    setting::{RealWaterfall, read_the_setting},
};

/// The shader's clock starts again after this long, while its numbers are still fine: once an hour
/// the water jumps.
const CLOCK_WRAP_S: f64 = 3_600.0;

/// How far the real waterfall has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FallStage {
    /// Its maps load or its pipelines compile. The city shows its own fall meanwhile.
    Awaited,
    Stands,
}

/// What the last finished frame made of the waterfall.
#[derive(Debug, Default)]
enum FallFate {
    /// No view asked for it, as in a battle.
    #[default]
    Unasked,
    /// A view asked for it, and something of it is still to come.
    Missing,
    /// Everything it needs was there: it was painted, or the view could show none of it.
    Drawn,
    /// A pipeline of it can never be made, for this reason.
    Failed(String),
}

/// The waterfall's maps, and what became of it since they were asked for.
#[derive(Resource, Debug, Default)]
pub(super) enum HeldFall {
    /// The row is Off, or the city has no maps and so no row.
    #[default]
    Unasked,
    /// It cannot be had in this launch.
    GivenUp,
    Held {
        maps: FallMaps,
        stage: FallStage,
    },
}

impl HeldFall {
    /// None while nothing asks for the waterfall.
    pub(super) fn stage(&self) -> Option<FallStage> {
        match self {
            Self::Unasked | Self::GivenUp => None,
            Self::Held { stage, .. } => Some(*stage),
        }
    }

    fn maps(&self) -> Option<&FallMaps> {
        match self {
            Self::Unasked | Self::GivenUp => None,
            Self::Held { maps, .. } => Some(maps),
        }
    }

    fn stands(&self) -> bool {
        self.stage() == Some(FallStage::Stands)
    }

    /// Takes note of the last finished frame.
    fn hear_of(&mut self, frame: FallFate) {
        let Self::Held { stage, .. } = self else {
            return;
        };
        match (frame, *stage) {
            (FallFate::Drawn, FallStage::Awaited) => {
                info!("Home waterfall: stands");
                *stage = FallStage::Stands;
            }
            (FallFate::Missing, FallStage::Stands) => {
                info!("Home waterfall: today's fall, until the real one can be drawn again");
                *stage = FallStage::Awaited;
            }
            (FallFate::Failed(reason), _) => {
                self.give_up(&format!("a pipeline cannot be made: {reason}"));
            }
            _ => {}
        }
    }

    /// The city keeps the fall it has for the rest of the launch.
    fn give_up(&mut self, reason: &str) {
        warn!("Home waterfall: today's fall, for {reason}");
        *self = Self::GivenUp;
    }
}

/// Whether the first picture still lacks the real waterfall: a camera's weather asks for it, and it
/// is awaited. Nothing asks while the row is Off, without its maps, once it is given up or while no
/// city is drawn.
pub(in crate::home) fn waterfall_pending(world: &mut World) -> bool {
    let stage = world.get_resource::<HeldFall>().and_then(HeldFall::stage);
    stage == Some(FallStage::Awaited)
        && world
            .query::<(&HomeWeather, &Msaa)>()
            .iter(world)
            // `choose_fall_pipelines` never draws the fall on a view with several samples a pixel.
            .any(|(weather, msaa)| {
                weather.fall.is_some() && DepthSamples::of(msaa) == DepthSamples::Single
            })
}

/// The waterfall on the Home camera: what one frame of it needs from the main world.
#[derive(Component, Clone, Debug)]
pub(super) struct HomeFall {
    maps: FallMaps,
    /// The city root in world space.
    root: Vec3,
    clock: Duration,
    clock_step: Duration,
    light: FallLight,
    wind_gain: f32,
    frame: u32,
}

pub(super) fn add(app: &mut App) {
    setting::add(app);
    app.init_resource::<HeldFall>()
        .add_systems(
            PreUpdate,
            (
                follow_the_row
                    .after(read_the_setting)
                    .run_if(resource_exists::<RealWaterfall>),
                give_up_what_cannot_be_had,
            )
                .chain()
                .run_if(in_state(AppState::Home)),
        )
        .add_systems(
            PostUpdate,
            (
                carry_the_fall,
                dress_the_sheets.before(AssetEventSystems),
                (hang_the_lamps, light_the_lamps)
                    .chain()
                    .before(TransformSystems::Propagate),
            )
                .chain()
                .in_set(table_light_consumers())
                .after(follow_the_daylight)
                .run_if(in_state(AppState::Home)),
        );
    render::add(app);
}

/// On asks for the maps; Off lets go of them, and with them of their memory.
fn follow_the_row(row: Res<RealWaterfall>, server: Res<AssetServer>, mut held: ResMut<HeldFall>) {
    match (*row, &*held) {
        (RealWaterfall::On, HeldFall::Unasked) => {
            *held = HeldFall::Held {
                maps: FallMaps::load(&server),
                stage: FallStage::Awaited,
            };
        }
        (RealWaterfall::Off, HeldFall::Held { .. }) => *held = HeldFall::Unasked,
        _ => {}
    }
}

fn give_up_what_cannot_be_had(
    server: Res<AssetServer>,
    torn_sheets: Res<ShaderWatch<TornFlow>>,
    weathers: Query<&HomeWeather>,
    mut held: ResMut<HeldFall>,
) {
    let Some(maps) = held.maps() else {
        return;
    };
    let reason = maps
        .failure(&server)
        .map(|failure| failure.to_string())
        .or_else(|| {
            weathers
                .iter()
                .find_map(|weather| billows_failure(weather, &server))
        })
        .or_else(|| match torn_sheets.report() {
            ShaderReport::Failed(reason) => {
                Some(format!("the canal's sheets cannot tear: {reason}"))
            }
            _ => None,
        });
    if let Some(reason) = reason {
        held.give_up(&reason);
    }
}

/// Why the volume of the clouds, whose billows shape the fall's mist too, will never come, if it
/// will not.
fn billows_failure(weather: &HomeWeather, server: &AssetServer) -> Option<String> {
    match server.load_state(weather.billows.as_ref()?) {
        LoadState::Failed(error) => Some(format!("the billows volume cannot be had: {error}")),
        _ => None,
    }
}

/// What the waterfall reads of the world each frame.
#[derive(SystemParam)]
struct FallWorld<'w, 's> {
    clock: Res<'w, WeatherClock>,
    storm: Res<'w, Storm>,
    sea: Res<'w, SeaDrawn>,
    frame: Option<Res<'w, FrameCount>>,
    light: LightOnTheFall<'w, 's>,
}

impl FallWorld<'_, '_> {
    /// The storm of the sky the player sees. Only the cloud sea has one.
    fn storm_in_sight(&self) -> f32 {
        if self.sea.0 { self.storm.share() } else { 0.0 }
    }

    fn fall(&self, weather: &HomeWeather, maps: &FallMaps, last: Option<Duration>) -> HomeFall {
        let clock = self.clock.elapsed();
        let storm = self.storm_in_sight();
        HomeFall {
            maps: maps.clone(),
            root: weather.origin,
            clock,
            clock_step: clock.saturating_sub(last.unwrap_or(clock)),
            light: self.light.at(weather.daylight, storm),
            wind_gain: wind_gain(storm),
            frame: self.frame.as_ref().map_or(0, |frame| frame.0),
        }
    }
}

/// Puts the waterfall on the camera whose weather asks for it, and renews it every frame.
fn carry_the_fall(
    mut commands: Commands,
    world: FallWorld,
    held: Res<HeldFall>,
    mut cameras: Query<(Entity, &HomeWeather, Option<&mut HomeFall>)>,
) {
    for (camera, weather, fall) in &mut cameras {
        let Some(maps) = held.maps().filter(|_| weather.fall.is_some()) else {
            if fall.is_some() {
                commands.entity(camera).remove::<HomeFall>();
            }
            continue;
        };
        let last = fall.as_ref().map(|fall| fall.clock);
        let now = world.fall(weather, maps, last);
        if let Some(mut fall) = fall {
            *fall = now;
        } else {
            commands.entity(camera).insert(now);
        }
    }
}

/// Tears the city's own sheets where the falling water takes over, and mends them when it is gone.
///
/// A city with the maps wears the sheets' tearable build whatever the row says, so that its pipelines
/// compile under the loading cover and the row changes none.
fn dress_the_sheets(
    held: Res<HeldFall>,
    row: Option<Res<RealWaterfall>>,
    torn_sheets: Res<ShaderWatch<TornFlow>>,
    falls: Query<(&HomeFall, Has<TemporalAntiAliasing>)>,
    sheets: Query<&MeshMaterial3d<FlowMaterial>>,
    mut materials: ResMut<Assets<FlowMaterial>>,
) {
    // Both sheets wear one material.
    let Some(MeshMaterial3d(sheet)) = sheets.iter().next() else {
        return;
    };
    let can_tear = !matches!(torn_sheets.report(), ShaderReport::Failed(_));
    let build = if row.is_some() && can_tear {
        SheetBuild::Tearable
    } else {
        SheetBuild::Whole
    };
    if materials
        .get(sheet)
        .is_some_and(|sheet| build.differs_from(sheet))
        && let Some(mut material) = materials.get_mut(sheet)
    {
        build.make(&mut material);
    }
    let fall = falls.iter().next().filter(|_| held.stands());
    if let Some((fall, gathers_frames)) = fall
        && let Some(mut material) = materials.get_mut(sheet)
    {
        let dither = gathers_frames.then(|| golden_share(fall.frame));
        material.extension.tear(fall.at_the_lip(dither));
    } else if materials
        .get(sheet)
        .is_some_and(|sheet| sheet.extension.is_torn())
        && let Some(mut material) = materials.get_mut(sheet)
    {
        material.extension.mend();
    }
}

impl HomeFall {
    fn at_the_lip(&self, dither: Option<f32>) -> FallenSheet {
        let Self { maps, light, .. } = self;
        FallenSheet {
            clock_s: wrapped_seconds(self.clock),
            step_s: self.clock_step.as_secs_f32(),
            dither,
            root: self.root,
            zenith: light.sky.zenith,
            horizon: light.sky.horizon,
            nadir: light.sky.nadir,
            plumes: maps.plumes.clone(),
            shreds: maps.shreds.clone(),
            web: maps.web.clone(),
            stone_distance: maps.stone_distance.clone(),
        }
    }
}

fn wrapped_seconds(clock: Duration) -> f32 {
    (clock.as_secs_f64() % CLOCK_WRAP_S) as f32
}

/// What frame number `frame` adds to a jitter that TAA gathers: a golden share of a step.
fn golden_share(frame: u32) -> f32 {
    const GOLDEN: f64 = 0.618_033_988_75;
    (f64::from(frame) * GOLDEN).fract() as f32
}

/// A weather that asks for the waterfall at `fall`, and for nothing else.
#[cfg(test)]
fn weather_asking(fall: Option<FallStage>) -> HomeWeather {
    HomeWeather {
        clouds: None,
        steam: None,
        fall,
        clock: Duration::ZERO,
        daylight: 1.0,
        weights: super::LayerWeights::FULL,
        origin: Vec3::ZERO,
        billows: None,
        visit: 0,
        covered: true,
    }
}

/// The real waterfall as the loading cover's tests move it: they cannot name its types, and no
/// renderer of theirs draws it.
#[cfg(test)]
impl crate::scene::HomeCover {
    /// The weather of every 3D camera asks for the waterfall, which is awaited unless a test has
    /// already moved it.
    pub(crate) fn ask_for_the_waterfall(world: &mut World) {
        let stage = world
            .get_resource_or_insert_with(|| HeldFall::Held {
                maps: FallMaps::blank(),
                stage: FallStage::Awaited,
            })
            .stage();
        let cameras: Vec<Entity> = world
            .query_filtered::<Entity, With<Camera3d>>()
            .iter(world)
            .collect();
        assert!(!cameras.is_empty(), "no camera to ask");
        for camera in cameras {
            world
                .entity_mut(camera)
                .insert((weather_asking(stage), Msaa::Off));
        }
    }

    pub(crate) fn let_the_waterfall_stand(world: &mut World) {
        world.resource_mut::<HeldFall>().hear_of(FallFate::Drawn);
    }

    pub(crate) fn give_the_waterfall_up(world: &mut World) {
        let failed = FallFate::Failed("no pipeline".into());
        world.resource_mut::<HeldFall>().hear_of(failed);
    }

    pub(crate) fn switch_the_waterfall_off(world: &mut World) {
        use bevy::ecs::system::RunSystemOnce;

        world.insert_resource(RealWaterfall::Off);
        world
            .run_system_once(follow_the_row)
            .expect("the system runs");
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    const MARCH_SOURCE: &str = include_str!("../../../../../assets/shaders/home_waterfall.wesl");
    const SHEET_SOURCE: &str = include_str!("../../../../../assets/shaders/city_flow_prepass.wesl");

    fn awaited() -> HeldFall {
        HeldFall::Held {
            maps: FallMaps::blank(),
            stage: FallStage::Awaited,
        }
    }

    #[test]
    fn the_real_fall_stands_from_its_first_drawn_frame() {
        let mut held = awaited();
        held.hear_of(FallFate::Missing);
        assert_eq!(held.stage(), Some(FallStage::Awaited));
        held.hear_of(FallFate::Drawn);
        assert!(held.stands());
    }

    #[test]
    fn a_battle_takes_nothing_back_and_a_frame_that_lacks_the_fall_does() {
        let mut held = awaited();
        held.hear_of(FallFate::Drawn);
        held.hear_of(FallFate::Unasked);
        assert!(held.stands());
        held.hear_of(FallFate::Missing);
        assert_eq!(held.stage(), Some(FallStage::Awaited));
    }

    #[test]
    fn a_failed_pipeline_leaves_todays_fall_for_the_launch() {
        let mut held = awaited();
        held.hear_of(FallFate::Drawn);
        held.hear_of(FallFate::Failed("no `;`".into()));
        assert_eq!(held.stage(), None);
        held.hear_of(FallFate::Drawn);
        assert_eq!(held.stage(), None);
    }

    /// Whether the first picture waits, with one camera whose weather asks for `fall`.
    fn waits(held: HeldFall, fall: Option<FallStage>, msaa: Msaa) -> bool {
        let mut world = World::new();
        world.insert_resource(held);
        world.spawn((weather_asking(fall), msaa));
        waterfall_pending(&mut world)
    }

    #[test]
    fn the_first_picture_waits_only_for_a_fall_that_is_asked_for_and_can_still_come() {
        let asked = Some(FallStage::Awaited);
        assert!(waits(awaited(), asked, Msaa::Off));
        let mut stands = awaited();
        stands.hear_of(FallFate::Drawn);
        assert!(!waits(stands, asked, Msaa::Off), "it stands");
        assert!(!waits(HeldFall::GivenUp, asked, Msaa::Off), "given up");
        assert!(!waits(HeldFall::Unasked, asked, Msaa::Off), "row Off");
        assert!(!waits(awaited(), None, Msaa::Off), "no city is drawn");
        assert!(!waits(awaited(), asked, Msaa::Sample4), "multisampled");
    }

    #[test]
    fn a_view_without_the_weather_waits_for_no_fall() {
        let mut world = World::new();
        assert!(!waterfall_pending(&mut world), "no renderer, no fall");
        world.insert_resource(awaited());
        assert!(!waterfall_pending(&mut world), "no camera asks");
    }

    /// A world whose row is `row` and whose waterfall is `held`, after the row was followed.
    fn followed(row: RealWaterfall, held: HeldFall) -> HeldFall {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .insert_resource(row)
            .insert_resource(held);
        app.world_mut()
            .run_system_once(follow_the_row)
            .expect("the system runs");
        app.world_mut()
            .remove_resource::<HeldFall>()
            .expect("the waterfall is held")
    }

    #[test]
    fn the_row_asks_for_the_maps_and_lets_go_of_them() {
        let on = followed(RealWaterfall::On, HeldFall::Unasked);
        assert_eq!(on.stage(), Some(FallStage::Awaited));
        assert!(on.maps().is_some());
        let off = followed(RealWaterfall::Off, on);
        assert!(matches!(off, HeldFall::Unasked));
    }

    #[test]
    fn a_fall_that_was_given_up_is_not_asked_for_again() {
        let held = followed(RealWaterfall::On, HeldFall::GivenUp);
        assert!(matches!(held, HeldFall::GivenUp));
    }

    #[test]
    fn a_fall_whose_billows_cannot_load_is_given_up() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_resource::<ShaderWatch<TornFlow>>()
            .insert_resource(awaited());
        let server = app.world().resource::<AssetServer>().clone();
        let missing: Handle<Image> = server.load("art/home/no-such-billows.rgba8");
        app.world_mut().spawn(HomeWeather {
            billows: Some(missing.clone()),
            ..weather_asking(Some(FallStage::Awaited))
        });
        let until = Instant::now() + Duration::from_secs(10);
        while !server.load_state(&missing).is_failed() {
            assert!(Instant::now() < until, "the load neither ends nor fails");
            app.update();
        }
        app.world_mut()
            .run_system_once(give_up_what_cannot_be_had)
            .expect("the system runs");
        assert_eq!(app.world().resource::<HeldFall>().stage(), None);
    }

    /// The text of `fn name`, from its signature to its closing brace.
    fn function(source: &'static str, name: &str) -> &'static str {
        let start = source
            .find(&format!("\nfn {name}("))
            .unwrap_or_else(|| panic!("a shader lost fn {name}"));
        let (function, _) = source[start..]
            .split_once("\n}\n")
            .unwrap_or_else(|| panic!("fn {name} never closes"));
        function
    }

    /// The sheet tears where the march's body turns white only while both say it alike.
    #[test]
    fn the_sheet_and_the_march_share_out_the_water_and_whiten_it_alike() {
        for name in ["web_metres", "to_stone", "hump", "strands", "onset"] {
            assert_eq!(function(SHEET_SOURCE, name), function(MARCH_SOURCE, name));
        }
    }

    #[test]
    fn the_sheet_and_the_march_read_the_same_maps_and_fall_alike() {
        let value = |source: &'static str, name: &str| {
            source
                .lines()
                .find(|line| line.starts_with(&format!("const {name}: ")))
                .unwrap_or_else(|| panic!("a shader lost {name}"))
        };
        for name in [
            "WEB_SPAN_M",
            "STONE_LOW",
            "STONE_SIZE",
            "STONE_SPAN_M",
            "FAR_FROM_STONE_M",
            "GRAVITY",
            "HALF_WIDTH_M",
        ] {
            assert_eq!(value(SHEET_SOURCE, name), value(MARCH_SOURCE, name));
        }
    }
}
