//! The owner of the camera's graphics components: `Hdr`, `Msaa`, the depth, normal and motion
//! prepasses, bloom, SSAO, SMAA, and TAA with its jitter and mip bias. A module states a need
//! through a marker, [`plan`] decides what the camera carries from it and the antialiasing choice,
//! and one system applies the difference.
//!
//! TAA's history is its own too: a camera cut empties it, and the log says when TAA has drawn.
//!
//! The sky (`sky.rs`) and the weather pass (`weather.rs`) still handle their own depth prepass and
//! `Hdr`. Until they only state a need, this module touches only the cameras it dressed for the
//! look, and reads no weather need.

mod antialiasing;
mod plan;

#[cfg(test)]
pub(crate) use self::antialiasing::add_antialiasing_row;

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
        view::Msaa,
    },
};
use gt_camera::OrbitCameraSystems;
use gt_settings::Settings;

use self::{
    antialiasing::{Antialiasing, AntialiasingReader},
    plan::{CameraPlan, Needs, View, plan},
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

/// SMAA's preset. SSAO needs MSAA off, so SMAA or TAA, the default, smooths the edges.
const EDGE_SMOOTHING: SmaaPreset = SmaaPreset::High;

/// The CPU time of the span Bevy's TAA opens inside its own render pass, after it has found its
/// pipeline and textures. So a measurement comes only from a pass that ran. It needs no timestamp
/// queries, and `RenderDiagnosticsPlugin` (the GPU governor adds it) brings it to the main world.
const TAA_PASS_TIME: DiagnosticPath = DiagnosticPath::const_new("render/taa/elapsed_cpu");

/// The look's statement of need: Rock City's camera always carries it, live Home's while the
/// player's golden light is on.
#[derive(Component)]
pub(crate) struct CityLook;

/// Marks a camera that carries what the look brought, so that it comes off when the look goes.
#[derive(Component)]
struct Dressed;

/// The system that applies the plans. The look states its need before it. The sky still marks its
/// camera later in the frame.
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) struct ApplyCameraPlans;

/// `SkyNeed` marks a camera whose depth prepass the sky reads. The sky keeps that type to itself,
/// so the caller names it.
pub(crate) fn add<SkyNeed: Component>(app: &mut App) {
    antialiasing::add_antialiasing_row(app);
    app.add_message::<LookAt>()
        .init_resource::<AwaitedTaaPass>()
        .init_resource::<UnshownCut>()
        .add_systems(
            Update,
            apply_camera_plans::<SkyNeed>.in_set(ApplyCameraPlans),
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
        );
}

#[derive(QueryData)]
struct PlannedCamera<SkyNeed: Component> {
    entity: Entity,
    city_look: Has<CityLook>,
    home: Has<HomeScene>,
    sky_depth: Has<SkyNeed>,
    dressed: Has<Dressed>,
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
}

impl<SkyNeed: Component> PlannedCameraItem<'_, '_, SkyNeed> {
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
            sky_depth: self.sky_depth,
            // The weather still brings its own `Hdr`.
            weather_pass: false,
        }
    }

    /// Whether `wanted` gives the look's edges to another antialiasing than the camera has.
    fn changes_antialiasing(&self, wanted: CameraPlan) -> bool {
        (wanted.smaa || wanted.taa) && (self.smaa, self.taa) != (wanted.smaa, wanted.taa)
    }
}

type LookCameras<'w, 's, SkyNeed> =
    Query<'w, 's, PlannedCamera<SkyNeed>, (With<Camera3d>, Or<(With<CityLook>, With<Dressed>)>)>;

fn apply_camera_plans<SkyNeed: Component>(
    mut commands: Commands,
    cameras: LookCameras<SkyNeed>,
    settings: Option<Res<Settings>>,
    mut reader: Local<AntialiasingReader>,
) {
    let antialiasing = reader.read(settings.as_deref()).unwrap_or_else(|unknown| {
        warn!(
            "City look graphics: {unknown}; it falls back to {:?}",
            Antialiasing::default()
        );
        Antialiasing::default()
    });
    for camera in &cameras {
        let mut entity = commands.entity(camera.entity);
        let wanted = plan(camera.view(), antialiasing, camera.needs());
        if camera.changes_antialiasing(wanted) {
            // `tools/walk_taa.sh` reads this line to know which picture it filmed.
            info!("City look antialiasing: {antialiasing:?}");
        }
        apply_the_difference(&mut entity, &camera, wanted);
        reconcile(
            &mut entity,
            camera.dressed,
            camera.city_look.then_some(Dressed),
        );
    }
}

/// Writes only where the camera and its plan differ: every `Hdr` or `Msaa` change recompiles
/// pipelines and can blink.
fn apply_the_difference<SkyNeed: Component>(
    entity: &mut EntityCommands,
    camera: &PlannedCameraItem<'_, '_, SkyNeed>,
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
        core_pipeline::core_3d::DEPTH_PREPASS_TEXTURE_SUPPORTED,
        diagnostic::{Diagnostic, DiagnosticMeasurement},
        input::{
            ButtonState,
            mouse::{MouseMotion, MouseScrollUnit, MouseWheel},
            touch::TouchPhase,
        },
    };
    use gt_camera::{Orbit, OrbitCamera};
    use gt_settings::SetGameValue;

    use super::{antialiasing::ANTIALIASING_SETTING, *};
    use crate::{
        AppState,
        home::live_home_app,
        pause::MatchPhase,
        tests::{Scratch, key, launch_app_with, mouse, tap},
    };

    /// Stands for the sky's marker in a bare app.
    #[derive(Component)]
    struct SkyAsks;

    fn plain() -> CameraPlan {
        CameraPlan::default()
    }

    fn rock_city_with_smaa() -> CameraPlan {
        plan(View::RockCity, Antialiasing::Smaa, Needs::default())
    }

    fn rock_city_with_taa() -> CameraPlan {
        plan(View::RockCity, Antialiasing::Taa, Needs::default())
    }

    fn live_home_under_the_sky() -> CameraPlan {
        let needs = Needs {
            sky_depth: DEPTH_PREPASS_TEXTURE_SUPPORTED,
            weather_pass: false,
        };
        plan(View::LiveHome, Antialiasing::Smaa, needs)
    }

    fn live_home_under_the_weather() -> CameraPlan {
        let needs = Needs {
            sky_depth: true,
            weather_pass: true,
        };
        plan(View::LiveHome, Antialiasing::Smaa, needs)
    }

    /// `lines` in the Settings file, under live Home's golden light turned off: the live Home rows
    /// here are those of a camera without the look.
    fn store_settings(scratch: &Scratch, lines: &str) {
        let file = format!("game.gfx_home_look = off\n{lines}");
        std::fs::write(scratch.0.join("settings.txt"), file).expect("a settings file");
    }

    fn turn_the_golden_light_off(scratch: &Scratch) {
        store_settings(scratch, "");
    }

    fn set_clouds(scratch: &Scratch, choice: &str) {
        store_settings(scratch, &format!("game.clouds = {choice}\n"));
    }

    fn set_antialiasing(scratch: &Scratch, choice: &str) {
        store_settings(
            scratch,
            &format!("game.{ANTIALIASING_SETTING} = {choice}\n"),
        );
    }

    /// What the Settings screen's Apply sends for the row.
    fn apply_antialiasing(app: &mut App, choice: &str) {
        app.world_mut().write_message(SetGameValue {
            key: ANTIALIASING_SETTING.to_owned(),
            value: choice.to_owned(),
        });
        app.update();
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
    fn the_rock_city_camera_without_a_stored_choice_carries_taa_with_its_exact_values() {
        let scratch = Scratch::new("graphics-taa");
        let (app, camera) = rock_city_app(&scratch);

        assert_eq!(carried(&app, camera), rock_city_with_taa());
        assert!(history_is_reset(&app, camera));
        let entity = app.world().entity(camera);
        assert_eq!(entity.get::<MipBias>().map(|bias| bias.0), Some(-1.0));
        assert!(entity.contains::<TemporalJitter>());
    }

    #[test]
    fn an_unknown_antialiasing_value_draws_with_taa() {
        let scratch = Scratch::new("graphics-unknown-aa");
        set_antialiasing(&scratch, "fxaa");
        let (app, camera) = rock_city_app(&scratch);

        assert_eq!(carried(&app, camera), rock_city_with_taa());
    }

    #[test]
    fn apply_changes_the_antialiasing_in_the_same_frame() {
        let scratch = Scratch::new("graphics-aa-apply");
        let (mut app, camera) = rock_city_app(&scratch);

        for _ in 0..2 {
            apply_antialiasing(&mut app, "smaa");
            assert_eq!(carried(&app, camera), rock_city_with_smaa());
            assert_nothing_of_taa(&app, camera);
            apply_antialiasing(&mut app, "taa");
            assert_eq!(carried(&app, camera), rock_city_with_taa());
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
    fn f3_under_taa_leaves_nothing_of_it_in_live_home() {
        let scratch = Scratch::new("graphics-taa-f3");
        set_antialiasing(&scratch, "taa");
        let mut app = live_home_app(&scratch, |_| {});
        app.update();
        let camera = the_camera(&mut app);
        assert_eq!(carried(&app, camera), live_home_under_the_sky());
        assert_nothing_of_taa(&app, camera);

        for _ in 0..2 {
            tap(&mut app, KeyCode::F3);
            assert_eq!(carried(&app, camera), rock_city_with_taa());
            assert!(history_is_reset(&app, camera));
            use_the_history(&mut app, camera);

            tap(&mut app, KeyCode::F3);
            assert_eq!(carried(&app, camera), live_home_under_the_sky());
            assert_nothing_of_taa(&app, camera);
        }
    }

    #[test]
    fn f9_under_taa_leaves_nothing_of_it_in_battle_and_home_comes_back_with_it() {
        let scratch = Scratch::new("graphics-taa-f9");
        set_antialiasing(&scratch, "taa");
        let mut app = live_home_app(&scratch, |_| {});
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
    fn live_home_carries_the_skys_depth_prepass_and_nothing_else() {
        let scratch = Scratch::new("graphics-live-home");
        turn_the_golden_light_off(&scratch);
        let mut app = live_home_app(&scratch, |_| {});
        app.update();
        let camera = the_camera(&mut app);

        assert_eq!(carried(&app, camera), live_home_under_the_sky());
    }

    #[test]
    fn live_home_without_a_sky_is_a_plain_camera() {
        let scratch = Scratch::new("graphics-no-sky");
        turn_the_golden_light_off(&scratch);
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

        assert_eq!(carried(&app, camera), plain());
    }

    #[test]
    fn live_home_under_the_weather_has_hdr_and_the_depth_prepass() {
        if !DEPTH_PREPASS_TEXTURE_SUPPORTED {
            return;
        }
        let scratch = Scratch::new("graphics-weather");
        set_clouds(&scratch, "high");
        let mut app = live_home_app(&scratch, |_| {});
        app.update();
        let camera = the_camera(&mut app);

        assert_eq!(carried(&app, camera), live_home_under_the_weather());
    }

    #[test]
    fn the_look_on_off_and_on_leaves_no_stray_component() {
        if !DEPTH_PREPASS_TEXTURE_SUPPORTED {
            return;
        }
        let rows = [
            ("off", live_home_under_the_sky()),
            ("high", live_home_under_the_weather()),
        ];
        for (clouds, live_home) in rows {
            let scratch = Scratch::new(&format!("graphics-f3-{clouds}"));
            store_settings(
                &scratch,
                &format!("game.clouds = {clouds}\ngame.{ANTIALIASING_SETTING} = smaa\n"),
            );
            let mut app = live_home_app(&scratch, |_| {});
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
                assert_eq!(
                    app.world().get::<Msaa>(camera),
                    Some(&Msaa::Sample4),
                    "clouds {clouds}: the owner writes MSAA back, it does not remove it"
                );
            }
        }
    }

    #[test]
    fn f3_changes_the_camera_in_the_frame_it_is_pressed() {
        let scratch = Scratch::new("graphics-f3-same-frame");
        turn_the_golden_light_off(&scratch);
        let mut app = live_home_app(&scratch, |_| {});
        app.update();
        let camera = the_camera(&mut app);

        for expected in [rock_city_with_taa(), live_home_under_the_sky()] {
            key(&mut app, KeyCode::F3, ButtonState::Pressed);
            app.update();
            assert_eq!(carried(&app, camera), expected);
            key(&mut app, KeyCode::F3, ButtonState::Released);
            app.update();
        }
    }

    #[test]
    fn a_sky_hidden_during_the_look_leaves_no_depth_prepass_behind() {
        let scratch = Scratch::new("graphics-f6-in-the-look");
        turn_the_golden_light_off(&scratch);
        let mut app = live_home_app(&scratch, |_| {});
        app.update();
        let camera = the_camera(&mut app);

        tap(&mut app, KeyCode::F3);
        tap(&mut app, KeyCode::F6);
        assert_eq!(carried(&app, camera), rock_city_with_taa());
        tap(&mut app, KeyCode::F3);
        assert_eq!(carried(&app, camera), plain());
        tap(&mut app, KeyCode::F6);
        assert_eq!(carried(&app, camera), live_home_under_the_sky());
    }

    #[test]
    fn the_battle_camera_is_plain_and_home_comes_back_with_its_row() {
        let scratch = Scratch::new("graphics-f9");
        set_antialiasing(&scratch, "smaa");
        let mut app = live_home_app(&scratch, |_| {});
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
        set_clouds(&scratch, "high");
        let mut app = launch_app_with(&scratch, &["--rock-city"], watch_the_writes);
        app.update();
        app.update();
        let camera = the_camera(&mut app);
        assert_quiet_frames(&mut app, camera);

        let scratch = Scratch::new("graphics-quiet-live-home");
        set_clouds(&scratch, "high");
        let mut app = live_home_app(&scratch, watch_the_writes);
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

    fn owner_app() -> App {
        let mut app = App::new();
        add::<SkyAsks>(&mut app);
        app
    }

    /// The row left on a Home camera with `extra` once the look came and went.
    fn row_after_the_look(extra: impl Bundle) -> CameraPlan {
        let mut app = owner_app();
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
    fn the_skys_depth_prepass_survives_the_look_going_away() {
        let row = row_after_the_look((DepthPrepass, SkyAsks));

        let under_the_sky = Needs {
            sky_depth: true,
            weather_pass: false,
        };
        assert_eq!(row, plan(View::LiveHome, Antialiasing::Smaa, under_the_sky));
    }

    #[test]
    fn the_depth_prepass_goes_with_the_look_when_no_sky_reads_it() {
        assert_eq!(row_after_the_look(()), plain());
    }

    #[test]
    fn a_camera_the_look_never_dressed_keeps_what_others_put_on_it() {
        let mut app = owner_app();
        let camera = app
            .world_mut()
            .spawn((Camera3d::default(), HomeScene, Hdr, DepthPrepass))
            .id();
        app.update();

        let entity = app.world().entity(camera);
        assert!(entity.contains::<Hdr>() && entity.contains::<DepthPrepass>());
    }
}
