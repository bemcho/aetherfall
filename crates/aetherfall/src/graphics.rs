//! The owner of the camera's graphics components: `Hdr`, `Msaa`, the depth, normal and motion
//! prepasses, bloom, SSAO, SMAA, TAA with its jitter and mip bias, and occlusion culling. A module
//! states a need through a marker, [`plan`] decides what the camera carries from it, the view and
//! the player's choices, and one system applies the difference. Home's camera is planned from its
//! first frame, in today's light or the look's. The battle camera stays as Bevy makes it. No light
//! is given occlusion culling: what it would save in the shadow maps is not measured.
//!
//! TAA's history is its own too: a camera cut, or another size or light of the picture, empties
//! it, and the log says when TAA has drawn. The 16 bits a colour that history needs are no part
//! of a plan: `antialiasing.rs` gives them in the renderer, to every camera with TAA.
//!
//! The weather (`weather.rs`) puts its `Hdr` on itself, in the frame it needs it, and states the
//! need with [`WeatherNeedsHdr`], so the plan never takes that `Hdr` from it. The sky (`sky.rs`)
//! adds a depth prepass only to a camera without one, and a planned camera always has one.

mod antialiasing;
mod plan;
mod skip_hidden;
mod startup;

#[cfg(test)]
pub(crate) use self::antialiasing::{add_antialiasing_row, renderer};
pub(crate) use self::skip_hidden::RegisterSkipHiddenRow;
pub(crate) use self::startup::{
    CityMapBatch, DetectedPreset, StartupGraphics, add_startup_graphics,
};

use bevy::{
    anti_alias::{
        smaa::{Smaa, SmaaPreset},
        taa::TemporalAntiAliasing,
    },
    camera::Hdr,
    core_pipeline::prepass::{DepthPrepass, MotionVectorPrepass, NormalPrepass},
    diagnostic::{DiagnosticPath, DiagnosticsStore},
    ecs::query::QueryData,
    pbr::{ScreenSpaceAmbientOcclusion, ScreenSpaceAmbientOcclusionQualityLevel},
    platform::time::Instant,
    post_process::bloom::{Bloom, BloomCompositeMode, BloomPrefilter},
    prelude::*,
    render::{
        camera::{MipBias, TemporalJitter},
        occlusion_culling::OcclusionCulling,
        view::Msaa,
    },
};
use gt_camera::OrbitCameraSystems;
use gt_settings::Settings;

use self::{
    antialiasing::{Antialiasing, AntialiasingReader, add_taa_picture_format},
    plan::{CameraPlan, Choices, Needs, View, plan},
    skip_hidden::SkipHidden,
};
use crate::{driver::LookAt, home::HomeScene};

/// Bloom adds only light above the threshold, in the added mode, so the dark cloud sea and the
/// sky stay as painted and only the brightest brass, lamps and cloud glints glow. A lit stone
/// wall sits near 1.0 before tonemapping, and the palest stone under live Home's noon sun near 3 by
/// an offline estimate, so that glows a little too. The knee (threshold times softness) starts the
/// glow a little under 1.2. Windows and lamps are not emissive yet (a later step), so this is a
/// first guess to judge on the walk pictures.
const BLOOM_INTENSITY: f32 = 0.3;
const BLOOM_THRESHOLD: f32 = 1.2;
const BLOOM_THRESHOLD_SOFTNESS: f32 = 0.5;

/// SSAO sample radius and object thickness in metres. The city's buildings are 10 to 30 m, and at
/// the 970 m opening one pixel is about 1 m, so Bevy's 0.7 m default would be invisible; 5 m
/// darkens the street corners and stair feet at 222 m and the roofs' undersides at 40 m. A wall is
/// a few metres thick, so rays pass behind it after 1.5 m.
const SSAO_RADIUS_M: f32 = 5.0;
const SSAO_OBJECT_THICKNESS_M: f32 = 1.5;

/// SMAA's preset. Home draws with MSAA off, so SMAA or TAA smooths the edges.
const EDGE_SMOOTHING: SmaaPreset = SmaaPreset::High;

/// The CPU time of the span Bevy's TAA opens inside its own render pass, after it has found its
/// pipeline and textures. So a measurement comes only from a pass that ran. It needs no timestamp
/// queries, and `RenderDiagnosticsPlugin` (the GPU governor adds it) brings it to the main world.
const TAA_PASS_TIME: DiagnosticPath = DiagnosticPath::const_new("render/taa/elapsed_cpu");

/// The look's statement of need: Rock City's camera always carries it, live Home's while the
/// player's golden light is on.
#[derive(Component)]
pub(crate) struct CityLook;

/// The weather's statement of need: its clouds composite onto an HDR target. The weather puts the
/// `Hdr` on with this mark and takes both off together, unless the look still holds the `Hdr`.
#[derive(Component)]
pub(crate) struct WeatherNeedsHdr;

/// The system that applies the plans. The look states its need before it. The sky and the weather
/// run later in the frame.
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) struct ApplyCameraPlans;

/// `SkyMark` is the sky's mark on a depth prepass it added. The sky keeps that type to itself,
/// so the caller names it.
pub(crate) fn add<SkyMark: Component>(app: &mut App) {
    antialiasing::add_antialiasing_row(app);
    add_taa_picture_format(app);
    skip_hidden::add(app);
    app.add_message::<LookAt>()
        .init_resource::<AwaitedTaaPass>()
        .init_resource::<UnshownCut>()
        .add_systems(
            Update,
            apply_camera_plans::<SkyMark>.in_set(ApplyCameraPlans),
        )
        // After every look of the frame is sent, and before the renderer takes the camera. The
        // reset runs with the rig, so that it waits out whatever holds the view.
        .add_systems(
            PostUpdate,
            (
                (
                    remember_a_cut,
                    reset_the_history_at_a_cut.in_set(OrbitCameraSystems),
                )
                    .chain(),
                report_the_first_taa_pass,
            ),
        )
        // Once the cameras have their sizes and the weather's `Hdr` is on.
        .add_systems(Last, reset_the_history_of_another_picture);
}

#[derive(QueryData)]
struct PlannedCamera<SkyMark: Component> {
    entity: Entity,
    city_look: Has<CityLook>,
    home: Has<HomeScene>,
    weather_needs_hdr: Has<WeatherNeedsHdr>,
    sky_mark: Has<SkyMark>,
    msaa: Option<&'static Msaa>,
    hdr: Has<Hdr>,
    depth_prepass: Has<DepthPrepass>,
    normal_prepass: Has<NormalPrepass>,
    motion_prepass: Has<MotionVectorPrepass>,
    bloom: Has<Bloom>,
    ssao: Has<ScreenSpaceAmbientOcclusion>,
    smaa: Has<Smaa>,
    temporal_jitter: Has<TemporalJitter>,
    mip_bias: Has<MipBias>,
    taa: Has<TemporalAntiAliasing>,
    occlusion_culling: Has<OcclusionCulling>,
}

impl<SkyMark: Component> PlannedCameraItem<'_, '_, SkyMark> {
    fn view(&self) -> View {
        if self.city_look {
            View::RockCity
        } else if self.home {
            View::LiveHome
        } else {
            View::Battle
        }
    }

    fn needs(&self) -> Needs {
        Needs {
            weather_hdr: self.weather_needs_hdr,
        }
    }

    /// Whether `wanted` gives the edges to another antialiasing than the camera has.
    fn changes_antialiasing(&self, wanted: CameraPlan) -> bool {
        (wanted.smaa || wanted.taa) && (self.smaa, self.taa) != (wanted.smaa, wanted.taa)
    }
}

/// Home's camera, in today's light or the look's. No other camera is planned.
type PlannedCameras<'w, 's, SkyMark> =
    Query<'w, 's, PlannedCamera<SkyMark>, (With<Camera3d>, Or<(With<HomeScene>, With<CityLook>)>)>;

fn apply_camera_plans<SkyMark: Component>(
    mut commands: Commands,
    cameras: PlannedCameras<SkyMark>,
    settings: Option<Res<Settings>>,
    skip_hidden: Res<SkipHidden>,
    mut reader: Local<AntialiasingReader>,
) {
    let antialiasing = reader.read(settings.as_deref()).unwrap_or_else(|unknown| {
        warn!(
            "City look graphics: {unknown}; it falls back to {:?}",
            Antialiasing::default()
        );
        Antialiasing::default()
    });
    let choices = Choices {
        antialiasing,
        skip_hidden: *skip_hidden,
    };
    for camera in &cameras {
        let mut entity = commands.entity(camera.entity);
        let wanted = plan(camera.view(), choices, camera.needs());
        if camera.changes_antialiasing(wanted) {
            // `tools/walk_taa.sh` reads this line to know which picture it filmed.
            info!("City look antialiasing: {antialiasing:?}");
        }
        apply_the_difference(&mut entity, &camera, wanted);
    }
}

/// Writes only where the camera and its plan differ: every `Hdr` or `Msaa` change recompiles
/// pipelines and can blink.
fn apply_the_difference<SkyMark: Component>(
    entity: &mut EntityCommands,
    camera: &PlannedCameraItem<'_, '_, SkyMark>,
    wanted: CameraPlan,
) {
    if camera.msaa != Some(&wanted.msaa) {
        entity.insert(wanted.msaa);
    }
    // What an effect requires goes in before it, so that each component is written once.
    reconcile(entity, camera.hdr, wanted.hdr.then_some(Hdr));
    reconcile(
        entity,
        camera.depth_prepass,
        wanted.depth_prepass.then_some(DepthPrepass),
    );
    // The prepass is the plan's: under the sky's mark, F6 would take it from under TAA.
    reconcile(entity, camera.sky_mark, None::<SkyMark>);
    reconcile(
        entity,
        camera.normal_prepass,
        wanted.normal_prepass.then_some(NormalPrepass),
    );
    reconcile(
        entity,
        camera.motion_prepass,
        wanted.motion_prepass.then_some(MotionVectorPrepass),
    );
    reconcile(entity, camera.bloom, wanted.bloom.then(bloom));
    reconcile(entity, camera.ssao, wanted.ssao.then(ssao));
    reconcile(entity, camera.smaa, wanted.smaa.then(smaa));
    reconcile(
        entity,
        camera.temporal_jitter,
        wanted.taa.then(TemporalJitter::default),
    );
    // A bias left behind would over-sharpen every texture of the views without TAA.
    reconcile(entity, camera.mip_bias, wanted.taa.then(MipBias::default));
    reconcile(entity, camera.taa, wanted.taa.then(taa));
    reconcile(
        entity,
        camera.occlusion_culling,
        wanted.occlusion_culling.then_some(OcclusionCulling),
    );
}

/// Bloom, SSAO and TAA require other components, but removing them does not take those away, so
/// every component is reconciled by itself.
fn reconcile<C: Component>(entity: &mut EntityCommands, carried: bool, wanted: Option<C>) {
    match (carried, wanted) {
        (false, Some(component)) => {
            entity.insert(component);
        }
        (true, None) => {
            entity.remove::<C>();
        }
        (true, Some(_)) | (false, None) => {}
    }
}

fn bloom() -> Bloom {
    Bloom {
        intensity: BLOOM_INTENSITY,
        prefilter: BloomPrefilter {
            threshold: BLOOM_THRESHOLD,
            threshold_softness: BLOOM_THRESHOLD_SOFTNESS,
        },
        composite_mode: BloomCompositeMode::Additive,
        ..Bloom::NATURAL
    }
}

fn ssao() -> ScreenSpaceAmbientOcclusion {
    ScreenSpaceAmbientOcclusion {
        quality_level: ScreenSpaceAmbientOcclusionQualityLevel::High,
        radius: SSAO_RADIUS_M,
        constant_object_thickness: SSAO_OBJECT_THICKNESS_M,
    }
}

fn smaa() -> Smaa {
    Smaa {
        preset: EDGE_SMOOTHING,
    }
}

/// The history starts empty each time TAA comes on: what it last held is not this picture.
fn taa() -> TemporalAntiAliasing {
    TemporalAntiAliasing { reset: true }
}

/// A look whose cut the rig has not shown yet. Pause and dialogs hold the rig, so the view can
/// jump long after the look's message is gone.
#[derive(Resource, Default)]
struct UnshownCut(bool);

/// A look (V, a fly-to) cuts to another view. Pans, orbits and zooms send none.
fn remember_a_cut(mut looks: MessageReader<LookAt>, mut cut: ResMut<UnshownCut>) {
    if looks.read().count() > 0 {
        cut.0 = true;
    }
}

/// What TAA has averaged is not the view after a cut.
fn reset_the_history_at_a_cut(
    mut cut: ResMut<UnshownCut>,
    mut cameras: Query<&mut TemporalAntiAliasing>,
) {
    if !cut.0 {
        return;
    }
    cut.0 = false;
    for mut taa in &mut cameras {
        taa.reset = true;
    }
}

/// What TAA's history is a history of.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Picture {
    size: Option<UVec2>,
    hdr: bool,
    city_look: bool,
}

/// A window resize, another render scale, the look coming or going and the weather's `Hdr` leave
/// a history that is not of this picture, though the view may not have moved.
fn reset_the_history_of_another_picture(
    mut cameras: Query<(&Camera, Has<Hdr>, Has<CityLook>, &mut TemporalAntiAliasing)>,
    mut drawn: Local<Option<Picture>>,
) {
    let Ok((camera, hdr, city_look, mut taa)) = cameras.single_mut() else {
        *drawn = None;
        return;
    };
    let picture = Picture {
        size: camera.physical_target_size(),
        hdr,
        city_look,
    };
    if drawn
        .replace(picture)
        .is_some_and(|before| before != picture)
    {
        taa.reset = true;
    }
}

/// When TAA came on, for as long as no pass of it has been measured.
#[derive(Resource, Default, PartialEq)]
struct AwaitedTaaPass(Option<Instant>);

impl AwaitedTaaPass {
    /// Whether `measured` is later than the moment TAA came on.
    fn is_answered_by(&self, measured: Option<Instant>) -> bool {
        self.0
            .zip(measured)
            .is_some_and(|(came_on, measured)| measured > came_on)
    }
}

fn report_the_first_taa_pass(
    cameras: Query<Ref<TemporalAntiAliasing>>,
    diagnostics: Option<Res<DiagnosticsStore>>,
    mut awaited: ResMut<AwaitedTaaPass>,
) {
    let Ok(taa) = cameras.single() else {
        awaited.set_if_neq(AwaitedTaaPass::default());
        return;
    };
    if taa.is_added() {
        awaited.0 = Some(Instant::now());
    }
    let measured = diagnostics
        .as_deref()
        .and_then(|store| store.get(&TAA_PASS_TIME)?.measurement())
        .map(|measurement| measurement.time);
    if awaited.is_answered_by(measured) {
        awaited.0 = None;
        // `tools/walk_taa.sh` requires this line under TAA and refuses it under SMAA.
        info!("City look TAA pass drawn");
    }
}

#[cfg(test)]
mod tests {
    use bevy::{
        camera::RenderTargetInfo,
        diagnostic::{Diagnostic, DiagnosticMeasurement},
        input::{
            ButtonState,
            mouse::{MouseMotion, MouseScrollUnit, MouseWheel},
            touch::TouchPhase,
        },
        render::render_resource::TextureFormat,
    };
    use gt_camera::{Orbit, OrbitCamera};
    use gt_settings::SetGameValue;

    use super::{
        antialiasing::ANTIALIASING_SETTING,
        renderer::{self, DrawnView},
        skip_hidden::SKIP_HIDDEN_SETTING,
        *,
    };
    use crate::{
        AppState,
        home::{live_home_app, live_home_playtest_app},
        pause::MatchPhase,
        tests::{Scratch, base_app, key, launch_app_with, mouse, tap},
    };

    /// Stands for the sky's marker in a bare app.
    #[derive(Component)]
    struct SkyAsks;

    fn plain() -> CameraPlan {
        CameraPlan::default()
    }

    /// The plan for a player who left "Skip hidden things" at its default, On.
    fn planned(view: View, antialiasing: Antialiasing, needs: Needs) -> CameraPlan {
        let choices = Choices {
            antialiasing,
            ..Choices::default()
        };
        plan(view, choices, needs)
    }

    fn rock_city_with_smaa() -> CameraPlan {
        planned(View::RockCity, Antialiasing::Smaa, Needs::default())
    }

    fn rock_city_with_taa() -> CameraPlan {
        planned(View::RockCity, Antialiasing::Taa, Needs::default())
    }

    fn live_home_with_smaa() -> CameraPlan {
        planned(View::LiveHome, Antialiasing::Smaa, Needs::default())
    }

    fn live_home_with_taa() -> CameraPlan {
        planned(View::LiveHome, Antialiasing::Taa, Needs::default())
    }

    fn live_home_under_the_clouds(antialiasing: Antialiasing) -> CameraPlan {
        let needs = Needs { weather_hdr: true };
        planned(View::LiveHome, antialiasing, needs)
    }

    /// `lines` in the Settings file, under live Home's golden light turned off and, where `lines`
    /// set no Clouds, Clouds off: the live Home rows here are those of today's light and sky.
    fn store_settings(scratch: &Scratch, lines: &str) {
        let todays_sky = if lines.contains("game.clouds = ") {
            ""
        } else {
            "game.clouds = off\n"
        };
        let file = format!("game.gfx_home_look = off\n{todays_sky}{lines}");
        std::fs::write(scratch.0.join("settings.txt"), file).expect("a settings file");
    }

    fn turn_the_golden_light_off(scratch: &Scratch) {
        store_settings(scratch, "");
    }

    fn set_antialiasing(scratch: &Scratch, choice: &str) {
        store_settings(
            scratch,
            &format!("game.{ANTIALIASING_SETTING} = {choice}\n"),
        );
    }

    fn set_clouds_under_taa(scratch: &Scratch, clouds: &str) {
        store_settings(
            scratch,
            &format!("game.clouds = {clouds}\ngame.{ANTIALIASING_SETTING} = taa\n"),
        );
    }

    /// What the Settings screen's Apply sends for a row, and the frame that takes it.
    fn choose(app: &mut App, setting: &str, value: &str) {
        choose_together(app, &[(setting, value)]);
    }

    /// One Apply of several rows: the screen sends them all before one frame.
    fn choose_together(app: &mut App, rows: &[(&str, &str)]) {
        for &(setting, value) in rows {
            app.world_mut().write_message(SetGameValue {
                key: setting.to_owned(),
                value: value.to_owned(),
            });
        }
        app.update();
    }

    fn apply_antialiasing(app: &mut App, choice: &str) {
        choose(app, ANTIALIASING_SETTING, choice);
    }

    fn rock_city_app(scratch: &Scratch) -> (App, Entity) {
        let mut app = launch_app_with(scratch, &["--rock-city"], |_| {});
        app.update();
        app.update();
        let camera = the_camera(&mut app);
        (app, camera)
    }

    fn history_is_reset(app: &App, camera: Entity) -> bool {
        app.world()
            .get::<TemporalAntiAliasing>(camera)
            .expect("a camera with TAA")
            .reset
    }

    /// What the renderer does once it has started a history.
    fn use_the_history(app: &mut App, camera: Entity) {
        app.world_mut()
            .get_mut::<TemporalAntiAliasing>(camera)
            .expect("a camera with TAA")
            .reset = false;
    }

    /// Everything `TemporalAntiAliasing` brings that removing it leaves behind, by name.
    fn assert_nothing_of_taa(app: &App, camera: Entity) {
        let entity = app.world().entity(camera);
        assert!(
            !entity.contains::<TemporalAntiAliasing>(),
            "TemporalAntiAliasing"
        );
        assert!(!entity.contains::<TemporalJitter>(), "TemporalJitter");
        assert!(!entity.contains::<MipBias>(), "MipBias");
        assert!(
            !entity.contains::<MotionVectorPrepass>(),
            "MotionVectorPrepass"
        );
    }

    fn the_camera(app: &mut App) -> Entity {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<Camera3d>>()
            .single(world)
            .unwrap()
    }

    /// The camera's row. A headless camera without `Msaa` draws with Bevy's default.
    fn carried(app: &App, camera: Entity) -> CameraPlan {
        let entity = app.world().entity(camera);
        CameraPlan {
            msaa: entity.get::<Msaa>().copied().unwrap_or_default(),
            hdr: entity.contains::<Hdr>(),
            depth_prepass: entity.contains::<DepthPrepass>(),
            normal_prepass: entity.contains::<NormalPrepass>(),
            motion_prepass: entity.contains::<MotionVectorPrepass>(),
            bloom: entity.contains::<Bloom>(),
            ssao: entity.contains::<ScreenSpaceAmbientOcclusion>(),
            smaa: entity.contains::<Smaa>(),
            taa: entity.contains::<TemporalAntiAliasing>(),
            occlusion_culling: entity.contains::<OcclusionCulling>(),
        }
    }

    #[test]
    fn the_rock_city_camera_under_smaa_carries_it_with_its_exact_values() {
        let scratch = Scratch::new("graphics-smaa");
        set_antialiasing(&scratch, "smaa");
        let (app, camera) = rock_city_app(&scratch);

        assert_eq!(carried(&app, camera), rock_city_with_smaa());
        let entity = app.world().entity(camera);
        let bloom = entity.get::<Bloom>().expect("a bloom");
        assert_eq!(bloom.intensity, BLOOM_INTENSITY);
        assert_eq!(bloom.prefilter.threshold, BLOOM_THRESHOLD);
        assert_eq!(bloom.prefilter.threshold_softness, BLOOM_THRESHOLD_SOFTNESS);
        assert_eq!(bloom.composite_mode, BloomCompositeMode::Additive);
        assert_eq!(entity.get::<ScreenSpaceAmbientOcclusion>(), Some(&ssao()));
        let smaa = entity.get::<Smaa>().expect("SMAA instead of MSAA");
        assert!(smaa.preset == EDGE_SMOOTHING);
        assert_nothing_of_taa(&app, camera);
    }

    #[test]
    fn the_rock_city_camera_without_a_stored_choice_carries_smaa() {
        let scratch = Scratch::new("graphics-no-choice");
        let (app, camera) = rock_city_app(&scratch);

        assert_eq!(carried(&app, camera), rock_city_with_smaa());
        assert_nothing_of_taa(&app, camera);
    }

    #[test]
    fn the_rock_city_camera_under_taa_carries_it_with_its_exact_values() {
        let scratch = Scratch::new("graphics-taa");
        set_antialiasing(&scratch, "taa");
        let (app, camera) = rock_city_app(&scratch);

        assert_eq!(carried(&app, camera), rock_city_with_taa());
        assert!(history_is_reset(&app, camera));
        let entity = app.world().entity(camera);
        assert_eq!(entity.get::<MipBias>().map(|bias| bias.0), Some(-1.0));
        assert!(entity.contains::<TemporalJitter>());
    }

    #[test]
    fn an_unknown_antialiasing_value_draws_with_smaa() {
        let scratch = Scratch::new("graphics-unknown-aa");
        set_antialiasing(&scratch, "fxaa");
        let (app, camera) = rock_city_app(&scratch);

        assert_eq!(carried(&app, camera), rock_city_with_smaa());
        assert_nothing_of_taa(&app, camera);
    }

    #[test]
    fn apply_changes_the_antialiasing_in_the_same_frame() {
        let scratch = Scratch::new("graphics-aa-apply");
        let (mut app, camera) = rock_city_app(&scratch);

        for _ in 0..2 {
            apply_antialiasing(&mut app, "taa");
            assert_eq!(carried(&app, camera), rock_city_with_taa());
            apply_antialiasing(&mut app, "smaa");
            assert_eq!(carried(&app, camera), rock_city_with_smaa());
            assert_nothing_of_taa(&app, camera);
        }
    }

    #[test]
    fn the_history_starts_empty_each_time_taa_comes_on() {
        let scratch = Scratch::new("graphics-taa-history");
        set_antialiasing(&scratch, "taa");
        let (mut app, camera) = rock_city_app(&scratch);

        use_the_history(&mut app, camera);
        app.update();
        assert!(
            !history_is_reset(&app, camera),
            "a quiet frame must keep the history"
        );

        apply_antialiasing(&mut app, "smaa");
        apply_antialiasing(&mut app, "taa");
        assert!(history_is_reset(&app, camera));
    }

    fn orbit_of(app: &App, camera: Entity) -> Orbit {
        app.world()
            .get::<OrbitCamera>(camera)
            .expect("an orbit camera")
            .0
    }

    #[test]
    fn pressing_v_and_releasing_it_each_start_a_new_history() {
        let scratch = Scratch::new("graphics-taa-cut");
        set_antialiasing(&scratch, "taa");
        let (mut app, camera) = rock_city_app(&scratch);

        for state in [ButtonState::Pressed, ButtonState::Released] {
            use_the_history(&mut app, camera);
            let from = view_of(&app, camera);

            key(&mut app, KeyCode::KeyV, state);
            app.update();

            assert_ne!(view_of(&app, camera), from, "{state:?}: V must cut");
            assert!(history_is_reset(&app, camera), "{state:?}");

            use_the_history(&mut app, camera);
            app.update();
            assert!(
                !history_is_reset(&app, camera),
                "{state:?}: only the frame of the cut resets"
            );
        }
    }

    /// Where the player sees the city from: what the rig last placed.
    fn view_of(app: &App, camera: Entity) -> Transform {
        *app.world()
            .get::<Transform>(camera)
            .expect("a placed camera")
    }

    fn match_phase(app: &App) -> MatchPhase {
        *app.world().resource::<State<MatchPhase>>().get()
    }

    #[test]
    fn a_cut_made_under_pause_starts_a_new_history_in_the_frame_the_view_jumps() {
        let scratch = Scratch::new("graphics-taa-held-cut");
        set_antialiasing(&scratch, "taa");
        let (mut app, camera) = rock_city_app(&scratch);

        key(&mut app, KeyCode::KeyV, ButtonState::Pressed);
        app.update();
        let from_the_stair = view_of(&app, camera);
        tap(&mut app, KeyCode::Escape);
        assert_eq!(match_phase(&app), MatchPhase::PauseMenu);
        use_the_history(&mut app, camera);

        let orbit_under_the_stair = orbit_of(&app, camera);
        key(&mut app, KeyCode::KeyV, ButtonState::Released);
        // More frames than a message lasts.
        for _ in 0..4 {
            app.update();
            assert_eq!(view_of(&app, camera), from_the_stair, "Pause holds the rig");
            assert!(!history_is_reset(&app, camera), "the view has not jumped");
        }
        assert_ne!(
            orbit_of(&app, camera),
            orbit_under_the_stair,
            "letting go of V must have looked back"
        );

        key(&mut app, KeyCode::Escape, ButtonState::Pressed);
        for _ in 0..4 {
            app.update();
            if view_of(&app, camera) != from_the_stair {
                break;
            }
            assert!(!history_is_reset(&app, camera), "the view has not jumped");
        }
        assert_ne!(
            view_of(&app, camera),
            from_the_stair,
            "resuming must show the jump"
        );
        assert!(history_is_reset(&app, camera));
    }

    fn pan_with_an_arrow_key(app: &mut App) {
        key(app, KeyCode::ArrowLeft, ButtonState::Pressed);
        app.update();
        app.update();
        key(app, KeyCode::ArrowLeft, ButtonState::Released);
        app.update();
    }

    fn orbit_with_a_right_drag(app: &mut App) {
        mouse(app, MouseButton::Right, ButtonState::Pressed);
        app.update();
        app.world_mut().write_message(MouseMotion {
            delta: Vec2::new(40.0, 0.0),
        });
        app.update();
        mouse(app, MouseButton::Right, ButtonState::Released);
        app.update();
    }

    fn zoom_with_the_wheel(app: &mut App) {
        app.world_mut().write_message(MouseWheel {
            unit: MouseScrollUnit::Line,
            x: 0.0,
            y: 1.0,
            window: Entity::PLACEHOLDER,
            phase: TouchPhase::Moved,
        });
        app.update();
    }

    /// A move's name, its input and what of the orbit it changes.
    type SmoothMove = (&'static str, fn(&mut App), fn(&Orbit) -> f32);

    #[test]
    fn a_pan_an_orbit_and_a_zoom_keep_the_history() {
        let moves: [SmoothMove; 3] = [
            ("pan", pan_with_an_arrow_key, |orbit| orbit.focus[0]),
            ("orbit", orbit_with_a_right_drag, |orbit| orbit.yaw),
            ("zoom", zoom_with_the_wheel, |orbit| orbit.distance),
        ];
        let scratch = Scratch::new("graphics-taa-smooth");
        set_antialiasing(&scratch, "taa");
        let (mut app, camera) = rock_city_app(&scratch);

        for (name, move_the_camera, moved) in moves {
            use_the_history(&mut app, camera);
            let from = moved(&orbit_of(&app, camera));

            move_the_camera(&mut app);

            assert_ne!(moved(&orbit_of(&app, camera)), from, "the {name} must move");
            assert!(!history_is_reset(&app, camera), "{name}");
        }
    }

    fn awaits_a_taa_pass(app: &App) -> bool {
        app.world().resource::<AwaitedTaaPass>().0.is_some()
    }

    /// What `RenderDiagnosticsPlugin` stores for a frame in which TAA's pass ran.
    fn measure_a_taa_pass(app: &mut App) {
        let mut store = app.world_mut().get_resource_or_init::<DiagnosticsStore>();
        if store.get(&TAA_PASS_TIME).is_none() {
            store.add(Diagnostic::new(TAA_PASS_TIME));
        }
        store
            .get_mut(&TAA_PASS_TIME)
            .expect("the diagnostic just added")
            .add_measurement(DiagnosticMeasurement {
                time: Instant::now(),
                value: 0.1,
            });
    }

    #[test]
    fn a_taa_pass_is_awaited_each_time_taa_comes_on_until_one_is_measured() {
        let scratch = Scratch::new("graphics-taa-drew");
        set_antialiasing(&scratch, "taa");
        let (mut app, _) = rock_city_app(&scratch);

        for _ in 0..2 {
            app.update();
            assert!(awaits_a_taa_pass(&app), "asked for is not drawn");
            measure_a_taa_pass(&mut app);
            app.update();
            assert!(!awaits_a_taa_pass(&app));

            apply_antialiasing(&mut app, "smaa");
            assert!(!awaits_a_taa_pass(&app), "SMAA awaits no TAA pass");
            apply_antialiasing(&mut app, "taa");
        }
        assert!(
            awaits_a_taa_pass(&app),
            "a pass from before TAA went off does not count"
        );
    }

    #[test]
    fn f3_under_taa_keeps_it_and_starts_a_new_history_each_way() {
        let scratch = Scratch::new("graphics-taa-f3");
        set_antialiasing(&scratch, "taa");
        let mut app = live_home_playtest_app(&scratch, |_| {});
        app.update();
        let camera = the_camera(&mut app);
        assert_eq!(carried(&app, camera), live_home_with_taa());

        for expected in [
            rock_city_with_taa(),
            live_home_with_taa(),
            rock_city_with_taa(),
            live_home_with_taa(),
        ] {
            use_the_history(&mut app, camera);
            tap(&mut app, KeyCode::F3);
            assert_eq!(carried(&app, camera), expected);
            assert!(history_is_reset(&app, camera));
        }
    }

    #[test]
    fn f9_under_taa_leaves_nothing_of_it_in_battle_and_home_comes_back_with_it() {
        let scratch = Scratch::new("graphics-taa-f9");
        set_antialiasing(&scratch, "taa");
        let mut app = live_home_playtest_app(&scratch, |_| {});
        app.update();
        tap(&mut app, KeyCode::F3);

        tap(&mut app, KeyCode::F9);
        let battle = the_camera(&mut app);
        assert_eq!(carried(&app, battle), plain());
        assert_nothing_of_taa(&app, battle);

        tap(&mut app, KeyCode::F9);
        app.update();
        let home = the_camera(&mut app);
        assert_eq!(carried(&app, home), rock_city_with_taa());
        assert!(history_is_reset(&app, home));
    }

    #[test]
    fn live_home_in_todays_light_is_smoothed_by_the_row_from_its_first_frame() {
        let rows = [
            ("smaa", live_home_with_smaa()),
            ("taa", live_home_with_taa()),
        ];
        for (choice, expected) in rows {
            let scratch = Scratch::new(&format!("graphics-live-home-{choice}"));
            set_antialiasing(&scratch, choice);
            let mut app = live_home_app(&scratch, |_| {});
            let camera = the_camera(&mut app);

            assert_eq!(carried(&app, camera), expected, "{choice}");
        }
    }

    #[test]
    fn apply_switches_live_homes_antialiasing_in_the_same_frame() {
        let scratch = Scratch::new("graphics-live-home-apply");
        turn_the_golden_light_off(&scratch);
        let mut app = live_home_app(&scratch, |_| {});
        let camera = the_camera(&mut app);

        for _ in 0..2 {
            apply_antialiasing(&mut app, "taa");
            assert_eq!(carried(&app, camera), live_home_with_taa());
            assert!(history_is_reset(&app, camera));
            use_the_history(&mut app, camera);
            apply_antialiasing(&mut app, "smaa");
            assert_eq!(carried(&app, camera), live_home_with_smaa());
            assert_nothing_of_taa(&app, camera);
        }
    }

    #[test]
    fn live_home_without_a_sky_is_smoothed_just_the_same() {
        let scratch = Scratch::new("graphics-no-sky");
        set_antialiasing(&scratch, "taa");
        let save = scratch.0.join("home-save.ron");
        let flags = [
            "--home",
            "--new",
            "--home-save",
            save.to_str().expect("a UTF-8 save path"),
            "--no-sky",
        ];
        let mut app = launch_app_with(&scratch, &flags, |_| {});
        app.update();
        app.update();
        let camera = the_camera(&mut app);

        assert_eq!(carried(&app, camera), live_home_with_taa());
    }

    #[test]
    fn a_new_players_live_home_has_hdr_for_its_clouds() {
        let scratch = Scratch::new("graphics-new-player");
        let mut app = live_home_app(&scratch, |_| {});
        app.update();
        let camera = the_camera(&mut app);

        assert_eq!(
            carried(&app, camera),
            live_home_under_the_clouds(Antialiasing::Smaa)
        );
    }

    #[test]
    fn live_home_under_the_clouds_has_hdr_too() {
        let scratch = Scratch::new("graphics-weather");
        set_clouds_under_taa(&scratch, "high");
        let mut app = live_home_app(&scratch, |_| {});
        app.update();
        let camera = the_camera(&mut app);

        assert_eq!(
            carried(&app, camera),
            live_home_under_the_clouds(Antialiasing::Taa)
        );
    }

    /// The window's format in a headless app, and Bevy's 16-bit one.
    const EIGHT_BITS: TextureFormat = TextureFormat::Rgba8UnormSrgb;
    const SIXTEEN_BITS: TextureFormat = TextureFormat::Rgba16Float;

    /// A picture of `format`, which the camera's entry and the UI's view agree on.
    fn a_picture(format: TextureFormat, hdr: bool) -> DrawnView {
        DrawnView {
            format,
            hdr,
            entry: format,
            ui: format,
        }
    }

    /// Live Home under `lines` of the settings file, with a render world that extracts its camera.
    fn drawn_live_home(scratch: &Scratch, lines: &str) -> (App, Entity) {
        std::fs::write(scratch.0.join("settings.txt"), lines).expect("a settings file");
        let mut app = live_home_app(scratch, |_| {});
        renderer::attach_to_built(&mut app);
        app.update();
        let camera = the_camera(&mut app);
        (app, camera)
    }

    #[test]
    fn taa_has_16_bits_and_only_the_clouds_and_the_look_have_hdr() {
        let rows = [
            ("smaa", "off", "off", a_picture(EIGHT_BITS, false)),
            ("taa", "off", "off", a_picture(SIXTEEN_BITS, false)),
            ("smaa", "high", "off", a_picture(SIXTEEN_BITS, true)),
            ("taa", "high", "off", a_picture(SIXTEEN_BITS, true)),
            ("smaa", "off", "on", a_picture(SIXTEEN_BITS, true)),
            ("taa", "off", "on", a_picture(SIXTEEN_BITS, true)),
        ];

        for (antialiasing, clouds, look, expected) in rows {
            let scratch = Scratch::new(&format!("graphics-drawn-{antialiasing}-{clouds}-{look}"));
            let lines = format!(
                "game.{ANTIALIASING_SETTING} = {antialiasing}\ngame.clouds = {clouds}\n\
                 game.gfx_home_look = {look}\n"
            );
            let (mut app, camera) = drawn_live_home(&scratch, &lines);

            assert_eq!(
                renderer::draw_a_frame_of(&mut app, camera),
                expected,
                "{antialiasing}, clouds {clouds}, golden light {look}"
            );
        }
    }

    /// Each switch is read from the frame after it, so nothing of the last picture stays behind.
    #[test]
    fn a_switch_of_the_edges_or_the_clouds_reaches_the_renderer_and_f9_is_left_alone() {
        let scratch = Scratch::new("graphics-drawn-switches");
        let lines = format!(
            "game.clouds = off\ngame.gfx_home_look = off\ngame.{ANTIALIASING_SETTING} = taa\n"
        );
        let (mut app, camera) = drawn_live_home(&scratch, &lines);
        let steps = [
            (ANTIALIASING_SETTING, "smaa", a_picture(EIGHT_BITS, false)),
            (ANTIALIASING_SETTING, "taa", a_picture(SIXTEEN_BITS, false)),
            ("clouds", "high", a_picture(SIXTEEN_BITS, true)),
            ("clouds", "off", a_picture(SIXTEEN_BITS, false)),
        ];

        for (setting, value, expected) in steps {
            choose(&mut app, setting, value);

            assert_eq!(
                renderer::draw_a_frame_of(&mut app, camera),
                expected,
                "{setting} {value}"
            );
        }

        tap(&mut app, KeyCode::F9);
        let battle = the_camera(&mut app);
        assert_eq!(
            renderer::draw_a_frame_of(&mut app, battle),
            a_picture(EIGHT_BITS, false),
            "the battle"
        );
    }

    #[test]
    fn only_a_camera_with_taa_is_given_16_bits() {
        let scratch = Scratch::new("graphics-drawn-bare");
        set_antialiasing(&scratch, "taa");
        let mut app = base_app(&scratch, &[]);
        renderer::attach(&mut app);
        add::<SkyAsks>(&mut app);
        let cameras = [
            (
                "Home's",
                app.world_mut().spawn((Camera3d::default(), HomeScene)).id(),
                a_picture(SIXTEEN_BITS, false),
            ),
            (
                "a plain 3D one",
                app.world_mut().spawn(Camera3d::default()).id(),
                a_picture(EIGHT_BITS, false),
            ),
            (
                "one for the UI",
                app.world_mut().spawn((Camera2d, Msaa::Off)).id(),
                a_picture(EIGHT_BITS, false),
            ),
            (
                "a 3D one with SMAA",
                app.world_mut()
                    .spawn((Camera3d::default(), Msaa::Off, Smaa::default()))
                    .id(),
                a_picture(EIGHT_BITS, false),
            ),
            (
                "another with TAA",
                app.world_mut()
                    .spawn((Camera3d::default(), TemporalAntiAliasing::default()))
                    .id(),
                a_picture(SIXTEEN_BITS, false),
            ),
        ];

        for (name, camera, expected) in cameras {
            assert_eq!(
                renderer::draw_a_frame_of(&mut app, camera),
                expected,
                "{name}"
            );
        }
    }

    #[test]
    fn the_look_on_off_and_on_leaves_no_stray_component() {
        let rows = [
            ("off", live_home_with_smaa()),
            ("high", live_home_under_the_clouds(Antialiasing::Smaa)),
        ];
        for (clouds, live_home) in rows {
            let scratch = Scratch::new(&format!("graphics-f3-{clouds}"));
            store_settings(
                &scratch,
                &format!("game.clouds = {clouds}\ngame.{ANTIALIASING_SETTING} = smaa\n"),
            );
            let mut app = live_home_playtest_app(&scratch, |_| {});
            app.update();
            let camera = the_camera(&mut app);

            for _ in 0..2 {
                tap(&mut app, KeyCode::F3);
                assert_eq!(
                    carried(&app, camera),
                    rock_city_with_smaa(),
                    "clouds {clouds}"
                );
                tap(&mut app, KeyCode::F3);
                assert_eq!(carried(&app, camera), live_home, "clouds {clouds}");
            }
        }
    }

    #[test]
    fn f3_changes_the_camera_in_the_frame_it_is_pressed() {
        let scratch = Scratch::new("graphics-f3-same-frame");
        set_antialiasing(&scratch, "taa");
        let mut app = live_home_playtest_app(&scratch, |_| {});
        app.update();
        let camera = the_camera(&mut app);

        for expected in [rock_city_with_taa(), live_home_with_taa()] {
            key(&mut app, KeyCode::F3, ButtonState::Pressed);
            app.update();
            assert_eq!(carried(&app, camera), expected);
            key(&mut app, KeyCode::F3, ButtonState::Released);
            app.update();
        }
    }

    /// Every write of a component more than one module could claim, as (camera, component). MSAA
    /// is left out: a new camera brings Bevy's default, which the plan overwrites.
    #[derive(Resource, Default)]
    struct CameraWrites(Vec<(Entity, &'static str)>);

    fn note_writes_of<C: Component>(app: &mut App) {
        app.add_observer(|put: On<Insert<C>>, mut writes: ResMut<CameraWrites>| {
            writes.0.push((put.entity, std::any::type_name::<C>()));
        })
        .add_observer(|taken: On<Remove<C>>, mut writes: ResMut<CameraWrites>| {
            writes.0.push((taken.entity, std::any::type_name::<C>()));
        });
    }

    fn watch_the_camera_writes(app: &mut App) {
        app.init_resource::<CameraWrites>();
        note_writes_of::<Hdr>(app);
        note_writes_of::<DepthPrepass>(app);
        note_writes_of::<NormalPrepass>(app);
        note_writes_of::<MotionVectorPrepass>(app);
        note_writes_of::<Bloom>(app);
        note_writes_of::<ScreenSpaceAmbientOcclusion>(app);
        note_writes_of::<Smaa>(app);
        note_writes_of::<TemporalJitter>(app);
        note_writes_of::<MipBias>(app);
        note_writes_of::<TemporalAntiAliasing>(app);
        note_writes_of::<OcclusionCulling>(app);
    }

    /// Makes `change`, lets two more frames pass, and requires that no component of a camera was
    /// written twice. Returns Home's camera's row afterwards.
    fn row_after_single_writes(app: &mut App, change: impl FnOnce(&mut App)) -> CameraPlan {
        app.world_mut().resource_mut::<CameraWrites>().0.clear();
        change(app);
        app.update();
        app.update();
        let writes = &app.world().resource::<CameraWrites>().0;
        for (at, write) in writes.iter().enumerate() {
            assert!(
                !writes[..at].contains(write),
                "{write:?} twice in {writes:?}"
            );
        }
        let camera = the_camera(app);
        carried(app, camera)
    }

    fn press_f3(app: &mut App) {
        tap(app, KeyCode::F3);
    }

    fn press_f9(app: &mut App) {
        tap(app, KeyCode::F9);
    }

    #[test]
    fn the_plan_the_sky_and_the_weather_never_write_against_each_other() {
        let scratch = Scratch::new("graphics-owners");
        set_antialiasing(&scratch, "taa");
        let mut app = live_home_playtest_app(&scratch, watch_the_camera_writes);
        app.update();
        let clouds_alone = live_home_under_the_clouds(Antialiasing::Taa);
        let golden = rock_city_with_taa();
        // Each Settings choice, and the row live Home then carries.
        let choices = [
            ("clouds", "high", clouds_alone),
            ("gfx_home_look", "on", golden),
            ("clouds", "off", golden),
            ("gfx_home_look", "off", live_home_with_taa()),
            ("gfx_home_look", "on", golden),
            ("clouds", "high", golden),
            ("gfx_home_look", "off", clouds_alone),
            ("clouds", "off", live_home_with_taa()),
        ];

        for (setting, value, live_home) in choices {
            let step = format!("{setting} {value}");
            let row = row_after_single_writes(&mut app, |app| choose(app, setting, value));
            assert_eq!(row, live_home, "{step}");

            let row = row_after_single_writes(&mut app, press_f3);
            assert_eq!(row, rock_city_with_taa(), "{step}, F3");
            let row = row_after_single_writes(&mut app, press_f3);
            assert_eq!(row, live_home, "{step}, F3 back");

            let row = row_after_single_writes(&mut app, press_f9);
            assert_eq!(row, plain(), "{step}, F9");
            let row = row_after_single_writes(&mut app, press_f9);
            assert_eq!(row, live_home, "{step}, F9 back");
        }
    }

    /// What `camera_system` finds for a window of this size, or for the picture of a render scale.
    fn draw_at(app: &mut App, camera: Entity, width: u32, height: u32) {
        app.world_mut()
            .get_mut::<Camera>(camera)
            .expect("a camera")
            .computed
            .target_info = Some(RenderTargetInfo {
            physical_size: UVec2::new(width, height),
            scale_factor: 1.0,
        });
        app.update();
    }

    #[test]
    fn another_size_of_the_picture_starts_a_new_history() {
        let scratch = Scratch::new("graphics-taa-size");
        set_antialiasing(&scratch, "taa");
        let mut app = live_home_app(&scratch, |_| {});
        let camera = the_camera(&mut app);
        draw_at(&mut app, camera, 2560, 1440);

        // A window resize, then render scales 1.5x and 2x.
        for (width, height) in [(1280, 720), (1920, 1080), (2560, 1440)] {
            use_the_history(&mut app, camera);
            draw_at(&mut app, camera, width, height);
            assert!(history_is_reset(&app, camera), "{width}x{height}");

            use_the_history(&mut app, camera);
            app.update();
            assert!(!history_is_reset(&app, camera), "{width}x{height} stays");
        }
    }

    #[test]
    fn another_light_of_the_picture_starts_a_new_history() {
        let scratch = Scratch::new("graphics-taa-light");
        set_antialiasing(&scratch, "taa");
        let mut app = live_home_app(&scratch, |_| {});
        app.update();
        let camera = the_camera(&mut app);
        let choices = [
            ("clouds", "high"),
            ("clouds", "off"),
            ("gfx_home_look", "on"),
            ("gfx_home_look", "off"),
        ];

        for (setting, value) in choices {
            use_the_history(&mut app, camera);
            choose(&mut app, setting, value);
            app.update();
            assert!(history_is_reset(&app, camera), "{setting} {value}");
        }
    }

    #[test]
    fn the_battle_camera_is_plain_and_home_comes_back_with_its_row() {
        let scratch = Scratch::new("graphics-f9");
        set_antialiasing(&scratch, "smaa");
        let mut app = live_home_playtest_app(&scratch, |_| {});
        app.update();
        tap(&mut app, KeyCode::F3);

        tap(&mut app, KeyCode::F9);
        assert_eq!(
            app.world().resource::<State<AppState>>().get(),
            &AppState::Match
        );
        let battle = the_camera(&mut app);
        assert_eq!(carried(&app, battle), plain());

        tap(&mut app, KeyCode::F9);
        app.update();
        let home = the_camera(&mut app);
        assert_eq!(carried(&app, home), rock_city_with_smaa());
    }

    type Written = Or<(
        Changed<Msaa>,
        Changed<Hdr>,
        Changed<DepthPrepass>,
        Changed<NormalPrepass>,
        Changed<MotionVectorPrepass>,
        Changed<Bloom>,
        Changed<ScreenSpaceAmbientOcclusion>,
        Changed<Smaa>,
        Changed<TemporalJitter>,
        Changed<MipBias>,
        Changed<TemporalAntiAliasing>,
        Changed<OcclusionCulling>,
    )>;

    #[derive(Resource, Default)]
    struct Writes(usize);

    fn count_writes(
        cameras: Query<(), (With<Camera3d>, Written)>,
        awaited: Res<AwaitedTaaPass>,
        mut writes: ResMut<Writes>,
    ) {
        writes.0 += cameras.iter().count() + usize::from(awaited.is_changed());
    }

    fn watch_the_writes(app: &mut App) {
        app.init_resource::<Writes>()
            .add_systems(Last, count_writes);
    }

    fn assert_quiet_frames(app: &mut App, camera: Entity) {
        app.world_mut().resource_mut::<Writes>().0 = 0;
        let row = carried(app, camera);
        for _ in 0..3 {
            app.update();
            assert_eq!(carried(app, camera), row);
        }
        assert_eq!(app.world().resource::<Writes>().0, 0);
    }

    #[test]
    fn a_frame_without_a_change_writes_nothing() {
        let scratch = Scratch::new("graphics-quiet-rock-city");
        set_clouds_under_taa(&scratch, "high");
        let mut app = launch_app_with(&scratch, &["--rock-city"], watch_the_writes);
        app.update();
        app.update();
        let camera = the_camera(&mut app);
        assert_quiet_frames(&mut app, camera);

        let scratch = Scratch::new("graphics-quiet-live-home");
        set_clouds_under_taa(&scratch, "high");
        let mut app = live_home_playtest_app(&scratch, watch_the_writes);
        app.update();
        let camera = the_camera(&mut app);
        assert_quiet_frames(&mut app, camera);

        tap(&mut app, KeyCode::F3);
        assert_quiet_frames(&mut app, camera);
        tap(&mut app, KeyCode::F3);
        assert_quiet_frames(&mut app, camera);

        let scratch = Scratch::new("graphics-quiet-smaa");
        set_antialiasing(&scratch, "smaa");
        let mut app = launch_app_with(&scratch, &["--rock-city"], watch_the_writes);
        app.update();
        app.update();
        let camera = the_camera(&mut app);
        assert_quiet_frames(&mut app, camera);
    }

    #[test]
    fn a_quiet_live_home_in_todays_light_without_clouds_writes_nothing() {
        for choice in ["taa", "smaa"] {
            let scratch = Scratch::new(&format!("graphics-quiet-today-{choice}"));
            store_settings(
                &scratch,
                &format!("game.clouds = off\ngame.{ANTIALIASING_SETTING} = {choice}\n"),
            );
            let mut app = live_home_app(&scratch, watch_the_writes);
            app.update();
            let camera = the_camera(&mut app);

            assert_quiet_frames(&mut app, camera);
        }
    }

    /// The plan takes `Hdr` off with the look and the weather puts it back later in the same
    /// frame, so this Apply cannot promise a single write: only the frame's row and quiet after.
    #[test]
    fn one_apply_of_the_golden_light_off_and_clouds_on_draws_the_clouds_row_at_once() {
        let scratch = Scratch::new("graphics-apply-light-and-clouds");
        set_antialiasing(&scratch, "taa");
        let mut app = live_home_app(&scratch, watch_the_writes);
        app.update();
        let camera = the_camera(&mut app);
        choose(&mut app, "gfx_home_look", "on");
        app.update();
        assert_eq!(carried(&app, camera), rock_city_with_taa());
        use_the_history(&mut app, camera);

        choose_together(&mut app, &[("gfx_home_look", "off"), ("clouds", "high")]);

        assert_eq!(
            carried(&app, camera),
            live_home_under_the_clouds(Antialiasing::Taa)
        );
        assert!(history_is_reset(&app, camera));
        app.update();
        assert_quiet_frames(&mut app, camera);
    }

    #[test]
    fn one_apply_of_smaa_and_clouds_off_writes_each_component_once() {
        let scratch = Scratch::new("graphics-apply-smaa-and-clouds");
        set_clouds_under_taa(&scratch, "high");
        let mut app = live_home_app(&scratch, watch_the_camera_writes);
        app.update();
        let camera = the_camera(&mut app);
        assert_eq!(
            carried(&app, camera),
            live_home_under_the_clouds(Antialiasing::Taa)
        );

        let row = row_after_single_writes(&mut app, |app| {
            choose_together(app, &[(ANTIALIASING_SETTING, "smaa"), ("clouds", "off")]);
        });

        assert_eq!(row, live_home_with_smaa());
        assert_nothing_of_taa(&app, camera);
    }

    fn leaves_hidden_things_out(app: &App, camera: Entity) -> bool {
        app.world().entity(camera).contains::<OcclusionCulling>()
    }

    #[test]
    fn a_choice_of_skip_hidden_things_reaches_the_camera_in_the_same_frame() {
        let scratch = Scratch::new("graphics-skip-hidden-apply");
        let mut app = live_home_playtest_app(&scratch, |_| {});
        app.update();
        let camera = the_camera(&mut app);
        assert!(leaves_hidden_things_out(&app, camera), "On by default");

        for view in ["live Home", "Rock City"] {
            choose(&mut app, SKIP_HIDDEN_SETTING, "off");
            assert!(!leaves_hidden_things_out(&app, camera), "{view}, Off");
            choose(&mut app, SKIP_HIDDEN_SETTING, "on");
            assert!(leaves_hidden_things_out(&app, camera), "{view}, On");
            tap(&mut app, KeyCode::F3);
        }
    }

    #[test]
    fn f9_leaves_the_battle_drawing_everything_and_home_comes_back_with_its_choice() {
        for (choice, skips) in [("on", true), ("off", false)] {
            let scratch = Scratch::new(&format!("graphics-skip-hidden-f9-{choice}"));
            store_settings(
                &scratch,
                &format!("game.{SKIP_HIDDEN_SETTING} = {choice}\n"),
            );
            let mut app = live_home_playtest_app(&scratch, |_| {});
            app.update();
            let home = the_camera(&mut app);
            assert_eq!(
                leaves_hidden_things_out(&app, home),
                skips,
                "{choice}, first frame"
            );

            tap(&mut app, KeyCode::F9);
            let battle = the_camera(&mut app);
            assert!(!leaves_hidden_things_out(&app, battle), "{choice}");

            tap(&mut app, KeyCode::F9);
            app.update();
            let home = the_camera(&mut app);
            assert_eq!(leaves_hidden_things_out(&app, home), skips, "{choice}");
        }
    }

    #[test]
    fn only_the_camera_leaves_hidden_things_out_and_no_light_does() {
        let scratch = Scratch::new("graphics-skip-hidden-lights");
        let mut app = live_home_playtest_app(&scratch, |_| {});
        app.update();
        let camera = the_camera(&mut app);

        for view in ["live Home", "Rock City"] {
            let world = app.world_mut();
            let suns = world.query::<&DirectionalLight>().iter(world).count();
            assert!(
                suns > 0,
                "{view} must have a sun for this to prove anything"
            );
            let carriers: Vec<Entity> = world
                .query_filtered::<Entity, With<OcclusionCulling>>()
                .iter(world)
                .collect();
            assert_eq!(carriers, [camera], "{view}");
            tap(&mut app, KeyCode::F3);
        }
    }

    fn owner_app() -> App {
        let mut app = App::new();
        add::<SkyAsks>(&mut app);
        app
    }

    /// `owner_app` for a player who chose TAA.
    fn owner_app_under_taa(scratch: &Scratch) -> App {
        set_antialiasing(scratch, "taa");
        let mut app = base_app(scratch, &[]);
        add::<SkyAsks>(&mut app);
        app
    }

    /// The row left on a Home camera with `extra` once the look came and went.
    fn row_after_the_look(extra: impl Bundle) -> CameraPlan {
        let scratch = Scratch::new("graphics-look-leaves");
        let mut app = owner_app_under_taa(&scratch);
        let camera = app
            .world_mut()
            .spawn((Camera3d::default(), HomeScene, CityLook, extra))
            .id();
        app.update();
        assert_eq!(carried(&app, camera), rock_city_with_taa());

        app.world_mut().entity_mut(camera).remove::<CityLook>();
        app.update();
        carried(&app, camera)
    }

    #[test]
    fn a_home_camera_the_look_leaves_keeps_its_antialiasing() {
        assert_eq!(row_after_the_look(()), live_home_with_taa());
    }

    #[test]
    fn the_plan_takes_the_skys_mark_off_the_prepass_it_keeps() {
        let mut app = owner_app();
        let camera = app
            .world_mut()
            .spawn((Camera3d::default(), HomeScene, DepthPrepass, SkyAsks))
            .id();
        app.update();

        let entity = app.world().entity(camera);
        assert!(entity.contains::<DepthPrepass>());
        assert!(!entity.contains::<SkyAsks>());
    }

    #[test]
    fn a_camera_that_is_not_homes_keeps_what_others_put_on_it() {
        let mut app = owner_app();
        let camera = app
            .world_mut()
            .spawn((Camera3d::default(), Hdr, DepthPrepass))
            .id();
        app.update();

        let entity = app.world().entity(camera);
        assert!(entity.contains::<Hdr>() && entity.contains::<DepthPrepass>());
        assert!(!entity.contains::<TemporalAntiAliasing>() && !entity.contains::<Smaa>());
    }
}
