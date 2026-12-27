//! The Home sun's setting for each view (as spawned, with shadows in today's light, or the city's
//! for the views that carry the look), and F4's fixed lighting samples for the Rock City preview.
//! `sun_penumbra.rs` gives the shadows of today's light their soft edges, and `caster_planes.rs`
//! leaves out of the shadow maps what shades nothing in the picture. `far_maps.rs` keeps the two far
//! maps standing from picture to picture.

mod caster_planes;
pub(super) mod far_maps;
pub(super) mod sun_penumbra;

use af_home::time::DUSK_TICK;
use bevy::{
    camera::visibility::VisibilitySystems,
    input::keyboard::KeyboardInput,
    light::{CascadeShadowConfig, CascadeShadowConfigBuilder},
    prelude::*,
    render::{Extract, ExtractSchedule, RenderApp, sync_world::RenderEntity},
    transform::TransformSystems,
};
use gt_camera::{OrbitCamera, OrbitCameraSystems};
use gt_settings::{Actions, settings_closed};

use crate::{Action, AppState, pause::pause_closed, ui_feedback::settings_closed_at_frame_start};

use super::{
    HomeMode,
    art::{
        glow::{GlowInsert, TableLight, UpdateGlow},
        look::{Daylight, HomeLookSetting, ViewDaylight},
    },
    light::{DAWN_TICKS, DUSK_FADE_TICKS, daylight_look, daylight_pm},
    sun_shadows::{SunShadows, ViewLight},
};

const MODIFIERS: [KeyCode; 8] = [
    KeyCode::AltLeft,
    KeyCode::AltRight,
    KeyCode::ControlLeft,
    KeyCode::ControlRight,
    KeyCode::ShiftLeft,
    KeyCode::ShiftRight,
    KeyCode::SuperLeft,
    KeyCode::SuperRight,
];
const DAWN_ELEVATION: f32 = 12.0_f32.to_radians();
const DAWN_TINT: Color = Color::srgb(1.0, 0.78, 0.55);
const NIGHT_TINT: Color = Color::srgb(0.55, 0.70, 1.0);
// Keep the shaded faces readable with a modest lift over Bevy's 80 cd/m² default.
const DAWN_SKY_FILL: AmbientLight = AmbientLight {
    color: Color::linear_rgb(0.72, 0.84, 1.0),
    brightness: 125.0,
    affects_lightmapped_meshes: true,
};
const NIGHT_SKY_FILL: AmbientLight = AmbientLight {
    color: Color::linear_rgb(0.72, 0.83, 1.0),
    brightness: 100.0,
    affects_lightmapped_meshes: true,
};

/// How far from the camera the sun's shadows reach: the far rim at full zoom, at any orbit angle.
const SHADOW_REACH_M: f32 = 3_900.0;
/// How many cascades today's sun has. With the reach they tell it from every other sun
/// (`sun_penumbra.rs`).
const TODAYS_CASCADES: usize = 4;
/// Today's first cascade reaches this many times as far as the eye stands from its focus.
const FIRST_BOUND_PER_EYE_M: f32 = 1.6;
const NEAREST_FIRST_BOUND_M: f32 = 12.0;
/// 90 m at most: a farther first bound would soften the shadows on stone close to a low eye.
const FARTHEST_FIRST_BOUND_M: f32 = 90.0;
/// The steps the first bound moves in, for each doubling of the eye's distance.
const BOUND_STEPS_PER_OCTAVE: f32 = 8.0;

/// Which setting the sun has: as Home spawns it, the same sun with shadows, or the city's under the
/// light of the hour, on the bearing Home spawns it with.
#[derive(Clone, Copy, PartialEq)]
enum SunView {
    Spawned,
    SpawnedWithShadows,
    City { elevation: f32, tint: Color },
}

impl SunView {
    fn of(light: ViewLight, daylight: Daylight) -> Self {
        match light {
            ViewLight::Look => Self::City {
                elevation: daylight.sun_elevation,
                tint: daylight.sun_tint,
            },
            ViewLight::TodaysShaded => Self::SpawnedWithShadows,
            ViewLight::Todays => Self::Spawned,
        }
    }
}

enum Mode {
    Original,
    Dawn { original_clear: ClearColorConfig },
    Night { original_clear: ClearColorConfig },
}

#[derive(Clone, Copy)]
struct SunLook {
    transform: Transform,
    color: Color,
}

struct ShadowSetting {
    enabled: bool,
    cascades: CascadeShadowConfig,
}

/// All of the sun's setting that differs between the views.
struct SunState {
    look: SunLook,
    shadows: ShadowSetting,
}

type SunParts<'a> = (
    &'a mut DirectionalLight,
    &'a mut Transform,
    &'a mut CascadeShadowConfig,
);

impl SunState {
    fn of(sun: &DirectionalLight, transform: &Transform, cascades: &CascadeShadowConfig) -> Self {
        Self {
            look: SunLook {
                transform: *transform,
                color: sun.color,
            },
            shadows: ShadowSetting {
                enabled: sun.shadow_maps_enabled,
                cascades: cascades.clone(),
            },
        }
    }

    fn put_on(&self, (sun, transform, cascades): SunParts<'_>) {
        *transform = self.look.transform;
        sun.color = self.look.color;
        sun.shadow_maps_enabled = self.shadows.enabled;
        *cascades = self.shadows.cascades.clone();
    }
}

/// The setting the sun was last given, and the one Home spawned it with (captured once, so each way
/// back puts it back exactly).
struct FittedSun {
    view: SunView,
    spawned: SunState,
}

/// The Home camera owns the original look for this visit.
#[derive(Component)]
pub(super) struct PreviewLight {
    mode: Mode,
    illuminance: f32,
    sky: Color,
    original_sun: Option<SunLook>,
    original_shadows: Option<ShadowSetting>,
    original_ambient: Option<AmbientLight>,
    fitted: Option<FittedSun>,
}

impl PreviewLight {
    pub(super) fn new(illuminance: f32, sky: Color) -> Self {
        Self {
            mode: Mode::Original,
            illuminance,
            sky,
            original_sun: None,
            original_shadows: None,
            original_ambient: None,
            fitted: None,
        }
    }

    /// The sun's illuminance and the sky this visit started with.
    pub(super) fn original(&self) -> (f32, Color) {
        (self.illuminance, self.sky)
    }

    /// Whether the sun was last given `view`'s setting.
    fn is_fitted_to(&self, view: SunView) -> bool {
        self.fitted
            .as_ref()
            .is_some_and(|fitted| fitted.view == view)
    }

    /// Dawn alone changes the shadows.
    fn restore_shadows(&mut self, sun: &mut DirectionalLight, cascades: &mut CascadeShadowConfig) {
        if let Some(original) = self.original_shadows.take() {
            sun.shadow_maps_enabled = original.enabled;
            *cascades = original.cascades;
        }
    }
}

#[derive(Component)]
pub(super) struct PreviewSun;

/// The city's sun and the Table glow's daylight input for each Home visit.
pub(super) fn add(app: &mut App) {
    app.add_systems(OnEnter(AppState::Home), |mut commands: Commands| {
        commands.insert_resource(TableLight {
            daylight_pm: daylight_pm(DAWN_TICKS),
        });
    })
    .add_systems(OnExit(AppState::Home), |mut commands: Commands| {
        commands.remove_resource::<TableLight>();
    });
    app.add_systems(
        Update,
        fit_the_sun_to_the_view.run_if(in_state(AppState::Home)),
    )
    // After the eye is placed, also while a window holds the camera, and before Bevy builds the
    // cascades.
    .add_systems(
        PostUpdate,
        fit_the_first_cascade_to_the_eye
            .after(OrbitCameraSystems)
            .before(TransformSystems::Propagate)
            .run_if(in_state(AppState::Home)),
    );
    sun_penumbra::add(app);
    far_maps::add(app);
    caster_planes::add(app);
    add_samples(app);
}

/// F4's fixed dawn and night samples. Rock City only: in live Home play the clock owns the light.
fn add_samples(app: &mut App) {
    // Let Update finish routing Settings requests before acting on the shortcut.
    app.add_systems(
        PostUpdate,
        cycle_light
            .after(OrbitCameraSystems)
            .before(TransformSystems::Propagate)
            .before(UpdateGlow)
            .before(VisibilitySystems::VisibilityPropagate)
            .run_if(fresh_light_press)
            .run_if(not(resource_equals(HomeMode::Live)))
            .run_if(in_state(AppState::Home))
            .run_if(pause_closed)
            .run_if(settings_closed())
            .run_if(settings_closed_at_frame_start),
    );

    if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
        render_app.add_systems(ExtractSchedule, clear_removed_preview_ambient);
    }
}

type PreviewWithoutAmbient = (With<PreviewLight>, Without<AmbientLight>);

fn clear_removed_preview_ambient(
    mut commands: Commands,
    cameras: Extract<Query<&RenderEntity, PreviewWithoutAmbient>>,
    render_overrides: Query<(), With<AmbientLight>>,
) {
    // Bevy 0.20.1 copies present overrides during extraction and leaves removed copies behind.
    for camera in &cameras {
        if render_overrides.contains(camera.id()) {
            commands.entity(camera.id()).remove::<AmbientLight>();
        }
    }
}

fn fresh_light_press(mut keyboard: MessageReader<KeyboardInput>) -> bool {
    let pressed = keyboard
        .read()
        .any(|key| key.key_code == KeyCode::F4 && key.state.is_pressed() && !key.repeat);
    // Drain every frame so a press in a modal or battle cannot carry into Home.
    keyboard.clear();
    pressed
}

type PreviewCameras<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut Camera,
        &'static Transform,
        &'static mut PreviewLight,
        Option<&'static AmbientLight>,
    ),
    Without<PreviewSun>,
>;

type PreviewSuns<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut DirectionalLight,
        &'static mut Transform,
        &'static mut CascadeShadowConfig,
    ),
    With<PreviewSun>,
>;

fn cycle_light(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    actions: Res<Actions<Action>>,
    mut cameras: PreviewCameras,
    mut suns: PreviewSuns,
    mut table_light: ResMut<TableLight>,
    mut inserts: Query<&mut Visibility, With<GlowInsert>>,
) {
    // A modifier released this frame may have been held when F4 was pressed.
    // F9 can enter Home before PostUpdate, so it takes precedence over F4.
    if !keys.just_pressed(KeyCode::F4)
        || keys.any_pressed(MODIFIERS)
        || keys.any_just_released(MODIFIERS)
        || keys.just_pressed(KeyCode::F9)
        || actions.just_pressed(Action::Pause)
    {
        return;
    }
    let (
        Ok((camera_entity, mut camera, camera_transform, mut look, ambient)),
        Ok((mut sun, mut sun_transform, mut cascades)),
    ) = (cameras.single_mut(), suns.single_mut())
    else {
        return;
    };

    let SunLook { transform, color } = *look.original_sun.get_or_insert_with(|| SunLook {
        transform: *sun_transform,
        color: sun.color,
    });
    let (mode, sample, message, sky_fill) = match look.mode {
        Mode::Original => {
            look.original_shadows = Some(ShadowSetting {
                enabled: sun.shadow_maps_enabled,
                cascades: std::mem::replace(&mut *cascades, city_cascades()),
            });
            sun.shadow_maps_enabled = true;
            look.original_ambient = ambient.cloned();
            (
                Mode::Dawn {
                    original_clear: camera.clear_color,
                },
                Some(DAWN_TICKS / 2),
                "Home light dawn",
                Some(DAWN_SKY_FILL),
            )
        }
        Mode::Dawn { original_clear } => {
            look.restore_shadows(&mut sun, &mut cascades);
            (
                Mode::Night { original_clear },
                Some(DUSK_TICK + DUSK_FADE_TICKS),
                "Home light night",
                Some(NIGHT_SKY_FILL),
            )
        }
        Mode::Night { original_clear } => {
            camera.clear_color = original_clear;
            (
                Mode::Original,
                None,
                "Home light original",
                look.original_ambient.take(),
            )
        }
    };
    let mut camera_commands = commands.entity(camera_entity);
    if let Some(sky_fill) = sky_fill {
        camera_commands.insert(sky_fill);
    } else {
        camera_commands.remove::<AmbientLight>();
    }
    let illuminance = if let Some(tick) = sample {
        let (illuminance, sky) = daylight_look(tick, look.illuminance, look.sky);
        camera.clear_color = ClearColorConfig::Custom(sky);
        illuminance
    } else {
        look.illuminance
    };
    let (transform, color) = match mode {
        Mode::Original => (transform, color),
        Mode::Dawn { .. } => (dawn_sun(transform, camera_transform), DAWN_TINT),
        Mode::Night { .. } => (transform, NIGHT_TINT),
    };
    *sun_transform = transform;
    sun.color = color;
    sun.illuminance = illuminance;
    table_light.daylight_pm = daylight_pm(sample.unwrap_or(DAWN_TICKS));
    let visibility = if sample.is_some() {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut insert in &mut inserts {
        insert.set_if_neq(visibility);
    }
    look.mode = mode;
    info!("{message}");
}

/// F3 starts Rock City on its original look, without live Home's fill in the shade. On the way back
/// it clears F4's sample, and the Home clock lights the Table again in the same frame.
pub(super) fn show_the_original_look(
    mut commands: Commands,
    mut cameras: PreviewCameras,
    mut suns: PreviewSuns,
    mut table_light: ResMut<TableLight>,
    mut inserts: Query<&mut Visibility, With<GlowInsert>>,
) {
    let (
        Ok((camera_entity, mut camera, _, mut look, _)),
        Ok((mut sun, mut transform, mut cascades)),
    ) = (cameras.single_mut(), suns.single_mut())
    else {
        return;
    };
    if let Some(original) = look.original_sun.take() {
        *transform = original.transform;
        sun.color = original.color;
    }
    look.restore_shadows(&mut sun, &mut cascades);
    let mut camera_commands = commands.entity(camera_entity);
    // Outside F4's samples a fill on this camera is live Home's, and `original_ambient` is empty.
    match look.original_ambient.take() {
        Some(ambient) => camera_commands.insert(ambient),
        None => camera_commands.remove::<AmbientLight>(),
    };
    look.mode = Mode::Original;
    let (illuminance, sky) = look.original();
    sun.illuminance = illuminance;
    camera.clear_color = ClearColorConfig::Custom(sky);
    table_light.daylight_pm = daylight_pm(DAWN_TICKS);
    for mut insert in &mut inserts {
        insert.set_if_neq(Visibility::Hidden);
    }
}

/// Shadow cascades that keep the opening view in the near cascade. At full zoom and any orbit
/// angle the far rim is at most 2,400 m plus the deck diagonal (1,443 m) and the 40 m thickness
/// from the camera. They depend on the camera's distance only, so they hold for any sun angle.
fn city_cascades() -> CascadeShadowConfig {
    CascadeShadowConfigBuilder {
        num_cascades: 2,
        first_cascade_far_bound: 1_300.0,
        maximum_distance: SHADOW_REACH_M,
        ..default()
    }
    .build()
}

/// Shadow cascades of today's light, with a near first one: with the city's two, lamp shadows smear
/// and the rails' shadows are gone at 60 m. Bevy spaces the bounds geometrically from the first to
/// the last, each the same multiple of the one before: 12, 83, 567 and 3,900 m at the nearest, and
/// 90, 316, 1,110 and 3,900 m at the farthest.
fn todays_cascades(first_bound_m: f32) -> CascadeShadowConfig {
    CascadeShadowConfigBuilder {
        num_cascades: TODAYS_CASCADES,
        first_cascade_far_bound: first_bound_m,
        maximum_distance: SHADOW_REACH_M,
        ..default()
    }
    .build()
}

/// The far bound of today's first cascade for an eye `eye_m` from its focus, in steps of an eighth
/// of an octave: within 4.4 % of 1.6 times the distance, between 12 and 90 m.
///
/// The steps keep the edges still. Bevy sizes a cascade's texels from its bounds, in whole metres
/// across, and snaps the map to that grid. The grid holds while the bounds do; a bound that followed
/// the zoom smoothly would lay a new grid in almost every frame.
fn first_bound_m(eye_m: f32) -> f32 {
    in_bound_steps(FIRST_BOUND_PER_EYE_M * eye_m)
        .clamp(NEAREST_FIRST_BOUND_M, FARTHEST_FIRST_BOUND_M)
}

/// `bound_m` moved to the nearest eighth of an octave, so that a map's grid holds while the eye
/// moves a little.
pub(super) fn in_bound_steps(bound_m: f32) -> f32 {
    let steps = (bound_m.log2() * BOUND_STEPS_PER_OCTAVE).round();
    (steps / BOUND_STEPS_PER_OCTAVE).exp2()
}

/// The sun Home spawns, unchanged but for its shadows.
fn with_shadows(spawned: &SunState) -> SunState {
    SunState {
        look: spawned.look,
        shadows: ShadowSetting {
            enabled: true,
            // `fit_the_first_cascade_to_the_eye` sets the bound later in the same frame.
            cascades: todays_cascades(NEAREST_FIRST_BOUND_M),
        },
    }
}

/// The city's sun: the spawned sun's bearing at `elevation`, in `tint`, with shadow maps over the
/// city.
fn city_sun(spawned: &SunState, elevation: f32, tint: Color) -> SunState {
    let sun = spawned.look.transform;
    SunState {
        look: SunLook {
            transform: shining_from(sun, -*sun.forward(), elevation),
            color: tint,
        },
        shadows: ShadowSetting {
            enabled: true,
            cascades: city_cascades(),
        },
    }
}

/// Sets the sun for the view Home shows: at the start, on each F3, when the player's choice changes
/// and as live Home's hour changes its tint. F4's samples own the sun until the cycle is back on
/// Original, or F3 resets it.
fn fit_the_sun_to_the_view(
    view_daylight: ViewDaylight,
    mode: Res<HomeMode>,
    setting: Res<HomeLookSetting>,
    shadows: Res<SunShadows>,
    mut cameras: Query<&mut PreviewLight>,
    mut suns: PreviewSuns,
) {
    let (Ok(mut look), Ok((mut sun, mut transform, mut cascades))) =
        (cameras.single_mut(), suns.single_mut())
    else {
        return;
    };
    let light = ViewLight::of(*mode, *setting, *shadows);
    let view = SunView::of(light, view_daylight.now());
    if look.is_fitted_to(view) || !matches!(look.mode, Mode::Original) {
        return;
    }
    let spawned = look.fitted.take().map_or_else(
        || SunState::of(&sun, &transform, &cascades),
        |fitted| fitted.spawned,
    );
    let parts = (&mut *sun, &mut *transform, &mut *cascades);
    match view {
        SunView::Spawned => spawned.put_on(parts),
        SunView::SpawnedWithShadows => with_shadows(&spawned).put_on(parts),
        SunView::City { elevation, tint } => city_sun(&spawned, elevation, tint).put_on(parts),
    }
    look.fitted = Some(FittedSun { view, spawned });
}

/// In today's shaded light, keeps the first cascade fitted to the eye as it was placed: that eye
/// trails the wheel and climbs over roofs, so the orbit's distance is not its distance. A walker's
/// eye stands still in `OrbitView`, so the focus is the orbit's. The other views keep their cascades.
fn fit_the_first_cascade_to_the_eye(
    cameras: Query<(&Transform, &OrbitCamera, &PreviewLight)>,
    mut suns: Query<&mut CascadeShadowConfig, With<PreviewSun>>,
) {
    let (Ok((eye, orbit, look)), Ok(mut cascades)) = (cameras.single(), suns.single_mut()) else {
        return;
    };
    if !look.is_fitted_to(SunView::SpawnedWithShadows) {
        return;
    }
    let bound_m = first_bound_m(eye.translation.distance(Vec3::from_array(orbit.0.focus)));
    if cascades.bounds.first() != Some(&bound_m) {
        *cascades = todays_cascades(bound_m);
    }
}

fn dawn_sun(sun: Transform, camera: &Transform) -> Transform {
    shining_from(sun, *camera.right(), DAWN_ELEVATION)
}

/// `sun` turned to shine from `elevation` above the horizontal bearing of `toward`.
fn shining_from(sun: Transform, toward: Vec3, elevation: f32) -> Transform {
    let bearing = Vec3::new(toward.x, 0.0, toward.z).normalize_or(Vec3::X);
    let (rise, run) = elevation.sin_cos();
    // The light's forward vector points from the source toward the Table.
    sun.looking_to(-(bearing * run + Vec3::Y * rise), Vec3::Y)
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use af_home::time::tick_of_day;
    use bevy::{
        camera::CameraProjection,
        ecs::{schedule::Schedules, system::RunSystemOnce},
        input::{
            ButtonState,
            mouse::{MouseScrollUnit, MouseWheel},
            touch::TouchPhase,
        },
        light::{DirectionalLightShadowMap, SimulationLightSystems},
        render::MainWorld,
    };
    use gt_camera::OrbitView;
    use gt_settings::SetGameValue;

    use super::*;
    use crate::{
        camera::wheel_tests::camera_distance,
        home::{
            art::look::{HOME_DAYLIGHT, HOME_LOOK_SETTING, ROCK_CITY_DAYLIGHT, home_daylight_at},
            driver::{HomeGame, HomeLook, HomeSpeed},
            layout::Place,
            live_home_app, live_home_playtest_app,
            sun_shadows::SUN_SHADOWS_SETTING,
            tests::store_the_golden_light,
        },
        tests::{Scratch, key, launch_app_with, tap},
    };

    fn preview_sun(world: &mut World) -> Entity {
        world
            .query_filtered::<Entity, With<PreviewSun>>()
            .single(world)
            .unwrap()
    }

    fn preview_camera(world: &mut World) -> Entity {
        world
            .query_filtered::<Entity, With<PreviewLight>>()
            .single(world)
            .unwrap()
    }

    fn ambient_values(light: &AmbientLight) -> (Color, u32, bool) {
        (
            light.color,
            light.brightness.to_bits(),
            light.affects_lightmapped_meshes,
        )
    }

    fn lighting(world: &World, sun: Entity) -> (Transform, Color, u32) {
        let transform = *world.get::<Transform>(sun).unwrap();
        let light = world.get::<DirectionalLight>(sun).unwrap();
        (transform, light.color, light.illuminance.to_bits())
    }

    fn set_baseline(world: &mut World, sun: Entity, transform: Transform, color: Color) {
        *world.get_mut::<Transform>(sun).unwrap() = transform;
        world.get_mut::<DirectionalLight>(sun).unwrap().color = color;
    }

    fn shadow_maps_enabled(world: &World, sun: Entity) -> bool {
        world
            .get::<DirectionalLight>(sun)
            .unwrap()
            .shadow_maps_enabled
    }

    fn cascades(world: &World, sun: Entity) -> &CascadeShadowConfig {
        world.get::<CascadeShadowConfig>(sun).unwrap()
    }

    fn assert_cascades_eq(actual: &CascadeShadowConfig, expected: &CascadeShadowConfig) {
        assert_eq!(actual.bounds, expected.bounds);
        assert_eq!(
            actual.minimum_distance.to_bits(),
            expected.minimum_distance.to_bits()
        );
        assert_eq!(
            actual.overlap_proportion.to_bits(),
            expected.overlap_proportion.to_bits()
        );
    }

    fn shadow_options(light: &DirectionalLight) -> (bool, u32, u32) {
        (
            light.contact_shadows_enabled,
            light.shadow_depth_bias.to_bits(),
            light.shadow_normal_bias.to_bits(),
        )
    }

    /// The sun casts shadows, and the deck's corners stay inside its far cascade at the opening
    /// and at the far pan and zoom. The cascades follow the camera's distance, not the sun's angle.
    fn assert_the_shadows_reach_the_deck(app: &mut App, sun: Entity, camera: Entity) {
        let world = app.world();
        assert!(shadow_maps_enabled(world, sun));
        let deck = &world.resource::<HomeLook>().table.deck;
        let [half_width, half_depth] = deck.size_m.map(|metres| metres as f32 * 0.5);
        let top = deck.top_alt_m as f32;
        let deck_points = [
            Vec3::new(-half_width, top, -half_depth),
            Vec3::new(half_width, top, -half_depth),
            Vec3::new(0.0, top - deck.thickness_m as f32, half_depth),
        ];

        let Projection::Perspective(lens) = world.get::<Projection>(camera).unwrap() else {
            panic!("expected a perspective Home camera");
        };
        // The headless camera has no render target to set the plan's 16:9 aspect ratio.
        let mut lens = lens.clone();
        lens.update(1920.0, 1080.0);
        let clip_from_view = lens.get_clip_from_view();

        let opening = world.get::<OrbitCamera>(camera).unwrap().0;
        let mut far = opening;
        // At the opening yaw, southward pan maximizes the north rim’s depth.
        let [east, south] = far.focus_bounds.unwrap()[1];
        far.focus[0] = east;
        far.focus[2] = south;
        far.distance = far.max_distance;

        for (pose, orbit) in [("opening", opening), ("far pan and zoom", far)] {
            app.world_mut().get_mut::<OrbitCamera>(camera).unwrap().0 = orbit;
            app.update();
            let world = app.world();
            let camera_transform = world.get::<GlobalTransform>(camera).unwrap();
            let view_from_world = camera_transform.affine().inverse();
            let view_focus = view_from_world.transform_point3(orbit.focus.into());
            assert!(view_focus.abs_diff_eq(Vec3::NEG_Z * orbit.distance, 0.01));

            let far_bound = *cascades(world, sun).bounds.last().unwrap();
            for point in deck_points {
                let view = view_from_world.transform_point3(point);
                let depth = -view.z;
                let ndc = clip_from_view.project_point3(view);
                assert!(
                    ndc.truncate().abs().cmple(Vec2::ONE).all()
                        && (0.0..=1.0).contains(&ndc.z)
                        && (lens.near..=lens.far).contains(&depth),
                    "{pose}: deck point {point:?} projects outside the view at {ndc:?}"
                );
                // Bevy selects the first cascade with a far bound strictly beyond -view.z.
                assert!(
                    depth < far_bound,
                    "{pose}: deck point {point:?} at {depth:.1} m exceeds the {far_bound:.1} m shadow bound"
                );
            }
        }
    }

    #[test]
    fn dawn_shadows_reach_the_visible_deck_at_opening_and_maximum_pan_depth() {
        let scratch = Scratch::new("preview-dawn-shadow-reach");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        let sun = preview_sun(app.world_mut());
        let camera = preview_camera(app.world_mut());
        tap(&mut app, KeyCode::F4);

        assert_the_shadows_reach_the_deck(&mut app, sun, camera);
    }

    #[test]
    fn the_rock_city_original_sun_casts_shadows_over_the_whole_visible_deck() {
        let scratch = Scratch::new("preview-original-shadow-reach");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        let sun = preview_sun(app.world_mut());
        let camera = preview_camera(app.world_mut());

        assert_the_shadows_reach_the_deck(&mut app, sun, camera);
    }

    fn the_sun_setting(world: &World, sun: Entity) -> (Transform, Color, bool) {
        let transform = *world.get::<Transform>(sun).unwrap();
        let light = world.get::<DirectionalLight>(sun).unwrap();
        (transform, light.color, light.shadow_maps_enabled)
    }

    fn elevation(sun: &Transform) -> f32 {
        (-*sun.forward()).y.asin()
    }

    #[test]
    fn the_rock_city_original_sun_is_low_and_gold_on_the_bearing_of_the_home_sun() {
        let scratch = Scratch::new("preview-rock-city-sun");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        let sun = preview_sun(app.world_mut());
        let (transform, color, _) = the_sun_setting(app.world(), sun);

        assert_eq!(color, ROCK_CITY_DAYLIGHT.sun_tint);
        let gold = color.to_linear();
        assert!(gold.red > gold.green && gold.green > gold.blue);
        assert!((elevation(&transform) - ROCK_CITY_DAYLIGHT.sun_elevation).abs() < 1e-4);
        // The Home sun spawns at (-3, 5, 2): its light comes from -x and +z, three to two.
        let toward_sun = -*transform.forward();
        assert!((toward_sun.x / toward_sun.z + 1.5).abs() < 1e-3);
        assert!(toward_sun.z > 0.0);
    }

    #[test]
    fn golden_live_home_stands_under_its_own_sun_and_shadows_from_the_first_frame() {
        let scratch = Scratch::new("preview-live-home-sun");
        store_the_golden_light(&scratch, "on");
        let mut app = live_home_app(&scratch, |_| {});
        let sun = preview_sun(app.world_mut());
        let camera = preview_camera(app.world_mut());
        let (transform, color, _) = the_sun_setting(app.world(), sun);
        let hour = tick_of_day(app.world().resource::<HomeGame>().sim.tick());

        assert_eq!(color, home_daylight_at(hour).sun_tint);
        assert!((elevation(&transform) - HOME_DAYLIGHT.sun_elevation).abs() < 1e-4);
        assert_cascades_eq(cascades(app.world(), sun), &city_cascades());
        assert_the_shadows_reach_the_deck(&mut app, sun, camera);
    }

    #[test]
    fn f9_and_back_brings_the_citys_sun_again() {
        let scratch = Scratch::new("preview-sun-f9");
        store_the_golden_light(&scratch, "on");
        let mut app = live_home_app(&scratch, |_| {});
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::Paused;
        let first = preview_sun(app.world_mut());
        let setting = the_sun_setting(app.world(), first);

        tap(&mut app, KeyCode::F9);
        tap(&mut app, KeyCode::F9);

        let second = preview_sun(app.world_mut());
        assert_eq!(the_sun_setting(app.world(), second), setting);
    }

    /// All of the light F3 and F4 can touch: the sun, its shadows, the sky and the daylight.
    fn the_whole_light(app: &mut App) -> ((Transform, Color, u32), bool, Color, u32) {
        let sun = preview_sun(app.world_mut());
        let camera = preview_camera(app.world_mut());
        let world = app.world();
        let ClearColorConfig::Custom(sky) = world.get::<Camera>(camera).unwrap().clear_color else {
            panic!("expected a custom sky");
        };
        assert!(world.get::<AmbientLight>(camera).is_none());
        (
            lighting(world, sun),
            shadow_maps_enabled(world, sun),
            sky,
            world.resource::<TableLight>().daylight_pm,
        )
    }

    #[test]
    fn f4_does_nothing_in_live_home() {
        let scratch = Scratch::new("preview-live-home-f4");
        store_the_golden_light(&scratch, "on");
        let mut app = live_home_app(&scratch, |_| {});
        let clocks_light = the_whole_light(&mut app);

        tap(&mut app, KeyCode::F4);

        assert_eq!(the_whole_light(&mut app), clocks_light);
    }

    #[test]
    fn f4s_night_then_f3_back_to_live_home_ends_on_the_clocks_light() {
        let scratch = Scratch::new("preview-night-then-f3");
        store_the_golden_light(&scratch, "on");
        // A new Month opens in the night, so the clock's light differs from the city's Original.
        let mut app = live_home_playtest_app(&scratch, |_| {});
        let clocks_light = the_whole_light(&mut app);
        let sun = preview_sun(app.world_mut());

        tap(&mut app, KeyCode::F3);
        tap(&mut app, KeyCode::F4);
        tap(&mut app, KeyCode::F4);
        assert_eq!(lighting(app.world(), sun).1, NIGHT_TINT);
        tap(&mut app, KeyCode::F3);

        assert_eq!(the_whole_light(&mut app), clocks_light);
    }

    #[test]
    fn dawn_grazes_from_camera_right_on_the_frame_f4_is_pressed() {
        let scratch = Scratch::new("preview-dawn-direction");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        let sun = preview_sun(app.world_mut());
        let camera = preview_camera(app.world_mut());

        for turn in [0.0, FRAC_PI_2] {
            app.world_mut()
                .get_mut::<OrbitCamera>(camera)
                .unwrap()
                .0
                .yaw += turn;
            key(&mut app, KeyCode::F4, ButtonState::Pressed);
            app.update();
            let world = app.world();
            let right = world.get::<Transform>(camera).unwrap().right();
            let toward_sun = -*world.get::<GlobalTransform>(sun).unwrap().forward();
            assert!(toward_sun.dot(*right) > 0.95);
            assert!((0.1..0.3).contains(&toward_sun.y));

            key(&mut app, KeyCode::F4, ButtonState::Released);
            app.update();
            tap(&mut app, KeyCode::F4);
            tap(&mut app, KeyCode::F4);
        }
    }

    #[test]
    fn f4_restores_the_camera_clear_config_captured_for_each_cycle() {
        let scratch = Scratch::new("preview-clear-color-cycles");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        let camera = preview_camera(app.world_mut());
        let look = app.world().get::<PreviewLight>(camera).unwrap();
        let sample_skies = [DAWN_TICKS / 2, DUSK_TICK + DUSK_FADE_TICKS]
            .map(|tick| daylight_look(tick, look.illuminance, look.sky).1);
        let clear_color = |app: &App| app.world().get::<Camera>(camera).unwrap().clear_color;

        for original in [
            ClearColorConfig::None,
            ClearColorConfig::Default,
            ClearColorConfig::Custom(Color::linear_rgba(0.23, 0.63, 0.43, 0.8)),
        ] {
            app.world_mut()
                .get_mut::<Camera>(camera)
                .unwrap()
                .clear_color = original;

            for _ in 0..2 {
                for expected in sample_skies {
                    tap(&mut app, KeyCode::F4);
                    let ClearColorConfig::Custom(sky) = clear_color(&app) else {
                        panic!("expected a custom sky during the lighting sample");
                    };
                    assert_eq!(sky, expected);
                }

                tap(&mut app, KeyCode::F4);
                let actual = clear_color(&app);
                match (actual, original) {
                    (ClearColorConfig::None, ClearColorConfig::None)
                    | (ClearColorConfig::Default, ClearColorConfig::Default) => {}
                    (ClearColorConfig::Custom(actual), ClearColorConfig::Custom(expected)) => {
                        assert_eq!(actual, expected);
                    }
                    _ => panic!("expected {original:?}, got {actual:?}"),
                }
            }
        }
    }

    #[test]
    fn f4_sky_fill_restores_present_and_absent_overrides_over_repeated_cycles() {
        let scratch = Scratch::new("preview-ambient-cycles");
        let global = GlobalAmbientLight {
            color: Color::srgb(0.6, 0.4, 0.3),
            brightness: 29.0,
            affects_lightmapped_meshes: false,
        };
        let mut app = launch_app_with(&scratch, &["--rock-city"], |app| {
            app.insert_resource(global.clone());
        });
        app.update();
        let camera = preview_camera(app.world_mut());
        assert!(app.world().get::<AmbientLight>(camera).is_none());

        let baseline = AmbientLight {
            color: Color::linear_rgba(0.4, 0.3, 0.2, 0.7),
            brightness: 37.25,
            affects_lightmapped_meshes: false,
        };
        let unrelated = app.world_mut().spawn(baseline.clone()).id();
        for original in [Some(baseline.clone()), None] {
            {
                let mut entity = app.world_mut().entity_mut(camera);
                if let Some(light) = &original {
                    entity.insert(light.clone());
                } else {
                    entity.remove::<AmbientLight>();
                }
            }

            for _ in 0..2 {
                for expected in [Some(DAWN_SKY_FILL), Some(NIGHT_SKY_FILL), original.clone()] {
                    tap(&mut app, KeyCode::F4);
                    let world = app.world();
                    assert_eq!(
                        world.get::<AmbientLight>(camera).map(ambient_values),
                        expected.as_ref().map(ambient_values)
                    );
                    assert_eq!(
                        world.get::<AmbientLight>(unrelated).map(ambient_values),
                        Some(ambient_values(&baseline))
                    );
                    let ambient = world.resource::<GlobalAmbientLight>();
                    assert_eq!(ambient.color, global.color);
                    assert_eq!(ambient.brightness.to_bits(), global.brightness.to_bits());
                    assert_eq!(
                        ambient.affects_lightmapped_meshes,
                        global.affects_lightmapped_meshes
                    );
                }
            }
        }
    }

    #[test]
    fn render_extraction_removes_only_the_stale_home_override() {
        let mut render_world = World::new();
        let home = render_world.spawn(NIGHT_SKY_FILL).id();
        let other = render_world.spawn(DAWN_SKY_FILL).id();
        let mut main = MainWorld::default();
        let camera = main
            .spawn((
                PreviewLight::new(1.0, Color::BLACK),
                RenderEntity::from(home),
                NIGHT_SKY_FILL,
            ))
            .id();
        main.spawn((Camera::default(), RenderEntity::from(other)));
        render_world.insert_resource(main);

        render_world
            .run_system_once(clear_removed_preview_ambient)
            .unwrap();
        assert!(render_world.get::<AmbientLight>(home).is_some());

        render_world
            .resource_mut::<MainWorld>()
            .entity_mut(camera)
            .remove::<AmbientLight>();
        render_world
            .run_system_once(clear_removed_preview_ambient)
            .unwrap();
        assert!(render_world.get::<AmbientLight>(home).is_none());
        assert!(render_world.get::<AmbientLight>(other).is_some());
    }

    #[test]
    fn switching_off_removes_the_fill_from_the_render_world_too() {
        let scratch = Scratch::new("preview-live-home-fill-extraction");
        let mut app = live_home_app(&scratch, |_| {});
        let camera = preview_camera(app.world_mut());
        // What `add` hands a renderer, in a renderer's stand-in.
        let mut registered = App::new();
        registered.insert_sub_app(RenderApp, bevy::app::SubApp::new());
        add(&mut registered);
        let render_world = registered.sub_app_mut(RenderApp).world_mut();
        let drawn = app.world().get::<AmbientLight>(camera).unwrap().clone();
        let render_camera = render_world.spawn(drawn).id();
        app.world_mut()
            .entity_mut(camera)
            .insert(RenderEntity::from(render_camera));

        app.world_mut().write_message(SetGameValue {
            key: SUN_SHADOWS_SETTING.to_owned(),
            value: "off".to_owned(),
        });
        app.update();
        let mut main = MainWorld::default();
        std::mem::swap(&mut *main, app.world_mut());
        render_world.insert_resource(main);
        render_world.run_schedule(ExtractSchedule);

        assert!(render_world.get::<AmbientLight>(render_camera).is_none());
    }

    #[test]
    fn dawn_and_night_tints_restore_the_actual_sun_exactly_over_repeated_cycles() {
        let scratch = Scratch::new("preview-sun-cycles");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        let sun = preview_sun(app.world_mut());
        let transform = Transform::from_xyz(2.5, 1.25, -4.5)
            .with_rotation(Quat::from_rotation_x(-0.4))
            .with_scale(Vec3::new(0.5, 1.0, 2.0));
        let color = Color::linear_rgba(0.23, 0.63, 0.43, 0.8);
        set_baseline(app.world_mut(), sun, transform, color);
        let original = lighting(app.world(), sun);

        for _ in 0..3 {
            tap(&mut app, KeyCode::F4);
            let (dawn, tint, _) = lighting(app.world(), sun);
            let warm = tint.to_linear();
            assert!(warm.red > warm.green && warm.green > warm.blue);
            assert_ne!(dawn.rotation, transform.rotation);
            assert_eq!(dawn.translation, transform.translation);
            assert_eq!(dawn.scale, transform.scale);

            tap(&mut app, KeyCode::F4);
            let (night, tint, _) = lighting(app.world(), sun);
            let cool = tint.to_linear();
            assert!(cool.blue > cool.green && cool.green > cool.red);
            assert_eq!(night, transform);

            tap(&mut app, KeyCode::F4);
            assert_eq!(lighting(app.world(), sun), original);
        }
    }

    #[test]
    fn f4_dawn_restores_default_and_overridden_shadows_over_repeated_cycles() {
        let scratch = Scratch::new("preview-shadow-cycles");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        let sun = preview_sun(app.world_mut());

        for enabled in [false, true] {
            if enabled {
                app.world_mut().entity_mut(sun).insert(CascadeShadowConfig {
                    bounds: vec![40.0, 110.0, 550.0],
                    minimum_distance: 3.25,
                    overlap_proportion: 0.125,
                });
                let mut light = app.world_mut().get_mut::<DirectionalLight>(sun).unwrap();
                light.shadow_maps_enabled = true;
                light.contact_shadows_enabled = true;
                light.shadow_depth_bias = 0.875;
                light.shadow_normal_bias = 2.25;
            } else {
                // The city's sun casts shadows; this case is a sun that does not.
                app.world_mut()
                    .entity_mut(sun)
                    .insert(CascadeShadowConfigBuilder::default().build());
                let mut light = app.world_mut().get_mut::<DirectionalLight>(sun).unwrap();
                light.shadow_maps_enabled = false;
            }
            let original = cascades(app.world(), sun).clone();
            let options = shadow_options(app.world().get::<DirectionalLight>(sun).unwrap());
            assert_eq!(shadow_maps_enabled(app.world(), sun), enabled);

            for _ in 0..2 {
                tap(&mut app, KeyCode::F4);
                assert!(shadow_maps_enabled(app.world(), sun));
                assert_eq!(cascades(app.world(), sun).bounds.len(), 2);
                assert_eq!(
                    shadow_options(app.world().get::<DirectionalLight>(sun).unwrap()),
                    options
                );

                for _ in 0..2 {
                    tap(&mut app, KeyCode::F4);
                    assert_eq!(shadow_maps_enabled(app.world(), sun), enabled);
                    assert_cascades_eq(cascades(app.world(), sun), &original);
                    assert_eq!(
                        shadow_options(app.world().get::<DirectionalLight>(sun).unwrap()),
                        options
                    );
                }
            }
        }
    }

    #[test]
    fn f4_only_changes_the_marked_sun() {
        let scratch = Scratch::new("preview-sun-isolation");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |app| {
            app.insert_resource(DirectionalLightShadowMap { size: 1024 });
        });
        app.update();
        let sun = preview_sun(app.world_mut());
        let unrelated = app
            .world_mut()
            .spawn((
                DirectionalLight {
                    illuminance: 3_000.0,
                    color: Color::srgb(0.2, 0.8, 0.4),
                    ..default()
                },
                Transform::from_xyz(1.0, 3.0, 2.0).looking_at(Vec3::ZERO, Vec3::Y),
            ))
            .id();
        let original = lighting(app.world(), sun);
        let unrelated_look = lighting(app.world(), unrelated);
        let unrelated_cascades = cascades(app.world(), unrelated).clone();

        for expected in [false, false, true] {
            tap(&mut app, KeyCode::F4);
            assert_eq!(lighting(app.world(), unrelated), unrelated_look);
            assert_eq!(lighting(app.world(), sun) == original, expected);
            assert!(!shadow_maps_enabled(app.world(), unrelated));
            assert_cascades_eq(cascades(app.world(), unrelated), &unrelated_cascades);
            assert_eq!(
                app.world().resource::<DirectionalLightShadowMap>().size,
                1024
            );
        }
    }

    #[test]
    fn home_reentry_captures_a_fresh_baseline_after_leaving_at_dawn() {
        let scratch = Scratch::new("preview-sun-reentry");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        let first = preview_sun(app.world_mut());
        let first_camera = preview_camera(app.world_mut());
        app.world_mut()
            .entity_mut(first_camera)
            .insert(AmbientLight::default());
        let startup = lighting(app.world(), first);
        let startup_cascades = cascades(app.world(), first).clone();
        let startup_shadows = shadow_maps_enabled(app.world(), first);
        set_baseline(app.world_mut(), first, Transform::IDENTITY, Color::BLACK);
        app.world_mut()
            .get_mut::<DirectionalLight>(first)
            .unwrap()
            .shadow_maps_enabled = true;
        app.world_mut()
            .get_mut::<CascadeShadowConfig>(first)
            .unwrap()
            .minimum_distance = 2.0;
        tap(&mut app, KeyCode::F4);
        tap(&mut app, KeyCode::F4);
        assert_eq!(
            app.world()
                .get::<AmbientLight>(first_camera)
                .map(ambient_values),
            Some(ambient_values(&NIGHT_SKY_FILL))
        );
        tap(&mut app, KeyCode::F4);
        tap(&mut app, KeyCode::F4);
        assert_eq!(lighting(app.world(), first).1, DAWN_TINT);
        assert!(shadow_maps_enabled(app.world(), first));
        tap(&mut app, KeyCode::F9);
        assert!(app.world().get_entity(first).is_err());
        assert!(app.world().get_entity(first_camera).is_err());
        let world = app.world_mut();
        let battle_sun = world
            .query_filtered::<Entity, With<DirectionalLight>>()
            .single(world)
            .unwrap();
        let battle_look = lighting(world, battle_sun);
        let battle_shadows = shadow_maps_enabled(world, battle_sun);
        let battle_cascades = cascades(world, battle_sun).clone();
        let battle_camera = world
            .query_filtered::<Entity, With<Camera3d>>()
            .single(world)
            .unwrap();
        assert!(world.get::<AmbientLight>(battle_camera).is_none());
        tap(&mut app, KeyCode::F4);
        assert_eq!(lighting(app.world(), battle_sun), battle_look);
        assert_eq!(shadow_maps_enabled(app.world(), battle_sun), battle_shadows);
        assert_cascades_eq(cascades(app.world(), battle_sun), &battle_cascades);
        assert!(app.world().get::<AmbientLight>(battle_camera).is_none());

        tap(&mut app, KeyCode::F9);
        let second = preview_sun(app.world_mut());
        let second_camera = preview_camera(app.world_mut());
        assert!(app.world().get::<AmbientLight>(second_camera).is_none());
        assert_eq!(lighting(app.world(), second), startup);
        assert_eq!(shadow_maps_enabled(app.world(), second), startup_shadows);
        assert_cascades_eq(cascades(app.world(), second), &startup_cascades);
        let transform = Transform::from_rotation(Quat::from_rotation_z(0.6));
        let color = Color::srgb(0.3, 0.6, 0.7);
        set_baseline(app.world_mut(), second, transform, color);
        let original = lighting(app.world(), second);
        tap(&mut app, KeyCode::F4);
        assert_eq!(lighting(app.world(), second).1, DAWN_TINT);
        assert!(shadow_maps_enabled(app.world(), second));
        tap(&mut app, KeyCode::F4);
        assert_eq!(shadow_maps_enabled(app.world(), second), startup_shadows);
        assert_cascades_eq(cascades(app.world(), second), &startup_cascades);
        tap(&mut app, KeyCode::F4);
        assert_eq!(lighting(app.world(), second), original);
        assert_eq!(shadow_maps_enabled(app.world(), second), startup_shadows);
        assert_cascades_eq(cascades(app.world(), second), &startup_cascades);
        assert!(app.world().get::<AmbientLight>(second_camera).is_none());
    }

    /// Orbits `distance_m` from the middle of Compass Plaza, where no roof lifts the eye, and runs a
    /// frame.
    fn orbit_the_plaza(app: &mut App, distance_m: f32) {
        let centre_m = app
            .world()
            .resource::<HomeLook>()
            .table
            .town_anchors
            .plaza
            .centre_m;
        orbit_over(app, centre_m, distance_m);
    }

    /// Orbits `distance_m` from the ground at `[east, south]` and runs a frame.
    fn orbit_over(app: &mut App, [east, south]: [i32; 2], distance_m: f32) {
        let camera = preview_camera(app.world_mut());
        let [east, south] = [east, south].map(|metres| metres as f32);
        let mut orbit = app.world().get::<OrbitCamera>(camera).unwrap().0;
        orbit.focus = [east, orbit.focus[1], south];
        orbit.distance = distance_m;
        app.world_mut().get_mut::<OrbitCamera>(camera).unwrap().0 = orbit;
        app.update();
    }

    /// How far the eye stands from its focus, as the picture is drawn.
    fn eye_distance_m(app: &mut App) -> f32 {
        let camera = preview_camera(app.world_mut());
        let world = app.world();
        let eye = world.get::<Transform>(camera).unwrap().translation;
        let focus = world.get::<OrbitView>(camera).unwrap().focus();
        eye.distance(Vec3::from_array(focus))
    }

    fn bounds_of_the_sun(app: &mut App) -> Vec<f32> {
        let sun = preview_sun(app.world_mut());
        cascades(app.world(), sun).bounds.clone()
    }

    #[test]
    fn the_first_cascade_follows_the_eye_from_12_to_90_m() {
        let scratch = Scratch::new("preview-first-bound");
        let mut app = live_home_app(&scratch, |_| {});
        let table = [
            (5.0, 12.0),
            (12.0, 19.027),
            (30.0, 49.351),
            (56.0, 90.0),
            (60.0, 90.0),
            (300.0, 90.0),
            (970.0, 90.0),
            (2_400.0, 90.0),
        ];

        for (distance_m, expected_m) in table {
            orbit_the_plaza(&mut app, distance_m);

            let eye_m = eye_distance_m(&mut app);
            assert!(
                (eye_m - distance_m).abs() < 0.01,
                "{distance_m} m: the eye stands {eye_m} m off"
            );
            let bounds = bounds_of_the_sun(&mut app);
            assert_eq!(bounds.len(), 4);
            assert!(
                (bounds[0] - expected_m).abs() < 0.01,
                "{distance_m} m: {bounds:?}"
            );
            assert!(
                bounds.is_sorted_by(|near, far| near < far),
                "{distance_m} m: {bounds:?}"
            );
            assert!((bounds[3] - SHADOW_REACH_M).abs() < 0.5, "{bounds:?}");
        }
    }

    #[derive(Resource, Default)]
    struct CascadeWrites(usize);

    fn note_cascade_writes(
        suns: Query<Ref<CascadeShadowConfig>, With<PreviewSun>>,
        mut writes: ResMut<CascadeWrites>,
    ) {
        writes.0 += suns.iter().filter(|cascades| cascades.is_changed()).count();
    }

    fn count_cascade_writes(app: &mut App) {
        app.init_resource::<CascadeWrites>()
            .add_systems(Last, note_cascade_writes);
    }

    #[test]
    fn zooming_writes_a_new_bound_and_panning_writes_nothing() {
        let scratch = Scratch::new("preview-first-bound-pan");
        let mut app = live_home_app(&scratch, count_cascade_writes);
        orbit_the_plaza(&mut app, 30.0);
        let writes = app.world().resource::<CascadeWrites>().0;
        let camera = preview_camera(app.world_mut());

        for _ in 0..5 {
            app.world_mut()
                .get_mut::<OrbitCamera>(camera)
                .unwrap()
                .0
                .focus[0] += 20.0;
            app.update();
        }
        assert_eq!(app.world().resource::<CascadeWrites>().0, writes);

        orbit_the_plaza(&mut app, 12.0);
        assert_eq!(app.world().resource::<CascadeWrites>().0, writes + 1);
    }

    #[test]
    fn the_first_bound_follows_the_eye_that_trails_the_wheel() {
        let scratch = Scratch::new("preview-first-bound-wheel");
        let mut app = live_home_app(&scratch, |_| {});
        orbit_the_plaza(&mut app, 40.0);

        app.world_mut().write_message(MouseWheel {
            unit: MouseScrollUnit::Line,
            x: 0.0,
            y: 10.0,
            window: Entity::PLACEHOLDER,
            phase: TouchPhase::Moved,
        });
        app.update();

        let (orbit_m, eye_m) = (camera_distance(&mut app), eye_distance_m(&mut app));
        assert!(eye_m > 1.5 * orbit_m, "eye {eye_m} m, orbit {orbit_m} m");
        // The eye still stands 30.4 m off; the orbit's 13.9 m would give 22.627 m.
        let bounds = bounds_of_the_sun(&mut app);
        assert!((bounds[0] - 49.351).abs() < 0.01, "{bounds:?}");

        for _ in 0..40 {
            app.update();
        }
        // Arrived at 40 m x 0.9^10 = 13.9 m.
        let bounds = bounds_of_the_sun(&mut app);
        assert!((bounds[0] - 22.627).abs() < 0.01, "{bounds:?}");
    }

    #[test]
    fn a_roof_that_lifts_the_eye_moves_the_first_bound_with_it() {
        let scratch = Scratch::new("preview-first-bound-roof");
        let mut app = live_home_app(&scratch, |_| {});
        let table = &app.world().resource::<HomeLook>().table;
        let weigh_house_m = table.place_box(Place::WeighHouse).centre_m;

        orbit_over(&mut app, weigh_house_m, 30.0);

        // At 60 degrees the orbit's eye is 15 m off and 26 m up. The 40 m roof and the 2 m of room
        // over it lift it to 42 m, 44.6 m from the focus. The orbit's 30 m would give 49.351 m.
        let eye_m = eye_distance_m(&mut app);
        assert!((eye_m - 44.6).abs() < 0.01, "{eye_m} m");
        let bounds = bounds_of_the_sun(&mut app);
        assert!((bounds[0] - 69.793).abs() < 0.01, "{bounds:?}");
    }

    /// The sun's first bound as a system of Bevy's cascade set read it.
    #[derive(Resource, Default)]
    struct SeenByTheCascades(f32);

    fn read_as_the_cascade_build_does(
        suns: Query<&CascadeShadowConfig, With<PreviewSun>>,
        mut seen: ResMut<SeenByTheCascades>,
    ) {
        for cascades in &suns {
            seen.0 = cascades.bounds[0];
        }
    }

    /// Puts a reader where Bevy builds the cascades, after the transforms spread, as `LightPlugin`
    /// orders it and a headless app does not.
    fn read_at_the_cascade_build(app: &mut App) {
        app.init_resource::<SeenByTheCascades>()
            .configure_sets(
                PostUpdate,
                SimulationLightSystems::UpdateDirectionalLightCascades
                    .after(TransformSystems::Propagate),
            )
            .add_systems(
                PostUpdate,
                read_as_the_cascade_build_does
                    .in_set(SimulationLightSystems::UpdateDirectionalLightCascades),
            );
    }

    #[test]
    fn the_first_bound_is_set_before_bevy_builds_the_cascades() {
        let scratch = Scratch::new("preview-first-bound-order");
        let mut app = live_home_app(&scratch, read_at_the_cascade_build);
        orbit_the_plaza(&mut app, 300.0);

        orbit_the_plaza(&mut app, 30.0);

        let world = app.world();
        let cascades_id = world
            .component_id::<CascadeShadowConfig>()
            .expect("the cascades are registered");
        let graph = world
            .resource::<Schedules>()
            .get(PostUpdate)
            .expect("the schedule")
            .graph();
        let readers = graph
            .systems_in_set(SimulationLightSystems::UpdateDirectionalLightCascades.intern())
            .expect("the cascade set");
        let unordered = graph
            .conflicting_systems()
            .iter()
            .any(|(one, other, over)| {
                (readers.contains(one) || readers.contains(other)) && over.contains(&cascades_id)
            });
        assert!(!unordered, "nothing orders the fit and the cascade set");
        let seen_m = world.resource::<SeenByTheCascades>().0;
        assert!((seen_m - 49.351).abs() < 0.01, "{seen_m} m");
    }

    #[test]
    fn off_and_golden_light_keep_their_cascades_at_every_distance() {
        let table = [
            (SUN_SHADOWS_SETTING, "off", CascadeShadowConfig::default()),
            (HOME_LOOK_SETTING, "on", city_cascades()),
        ];
        for (setting, value, expected) in table {
            let scratch = Scratch::new(&format!("preview-first-bound-{setting}"));
            std::fs::write(
                scratch.0.join("settings.txt"),
                format!("game.{setting} = {value}\n"),
            )
            .expect("a settings file");
            let mut app = live_home_app(&scratch, |_| {});

            for distance_m in [5.0, 300.0, 2_400.0] {
                orbit_the_plaza(&mut app, distance_m);

                let sun = preview_sun(app.world_mut());
                assert_cascades_eq(cascades(app.world(), sun), &expected);
            }
        }
    }

    #[test]
    fn f3_and_f9_come_back_to_a_bound_that_fits_the_eye_in_the_first_frame() {
        let scratch = Scratch::new("preview-first-bound-round-trip");
        let mut app = live_home_playtest_app(&scratch, |_| {});
        orbit_the_plaza(&mut app, 30.0);

        tap(&mut app, KeyCode::F3);
        orbit_the_plaza(&mut app, 12.0);
        let sun = preview_sun(app.world_mut());
        assert_cascades_eq(cascades(app.world(), sun), &city_cascades());
        key(&mut app, KeyCode::F3, ButtonState::Pressed);
        app.update();
        let bounds = bounds_of_the_sun(&mut app);
        assert!((bounds[0] - 19.027).abs() < 0.01, "{bounds:?}");
        key(&mut app, KeyCode::F3, ButtonState::Released);
        app.update();

        tap(&mut app, KeyCode::F9);
        // F9 back spawns a new camera at the Table's start distance: here one below the cap.
        let mut look = app.world_mut().resource_mut::<HomeLook>();
        look.table.camera.start_distance_m = 30;
        key(&mut app, KeyCode::F9, ButtonState::Pressed);
        app.update();
        let bounds = bounds_of_the_sun(&mut app);
        assert!((bounds[0] - 49.351).abs() < 0.01, "{bounds:?}");
    }
}
