//! The sun's shadows in live Home's own light have edges as wide as the real sun makes them: about
//! 1 cm for each metre between the thrower and the surface. Bevy's filter spans a fixed number of
//! the shadow map's texels, so the near first cascade drew a wall's shadow as sharp as a rib's.
//!
//! - **How.** `sun_penumbra.wesl` tells how the filter works. Bevy has no hook for one, so the game
//!   appends it to Bevy's own `shadows.wesl` and renames the one function it stands in for. The
//!   rest of the engine's text stays, and every other sun goes on through the renamed function.
//! - **When.** In the frame Bevy's shader arrives, before the render world has seen it: no pipeline
//!   is ever built twice and no picture shows the other edges.
//! - **Which sun.** The one with today's four cascades out to [`SHADOW_REACH_M`]. The city's sun has
//!   two, and the battle's four end at 3,000 m.
//! - **The depth of the cascades.** Bevy starts a cascade's depth at the part of the view it covers
//!   and flattens whatever stands nearer to the sun onto that plane. The first cascade then holds a
//!   tower 60 m up as if it stood at the eye. This sun's cascades are stretched along its rays, so
//!   that the map tells how far off a thrower is, and a cascade holds the points of the one before.
//! - **A new Bevy.** Only the text whose checksum is [`ENGINE_SHA256`] is changed. With any other, or
//!   none at the known path, edges and cascades stay Bevy's, and the log has an error.
//! - **`gt_*`.** None fits: `gt_gpu` sizes the shadow maps and `gt_atmos` places its own sun and
//!   moon. No template crate filters shadows or changes an engine shader.

use std::fmt;

use bevy::{
    asset::AssetLoadFailedEvent,
    light::{CascadeShadowConfig, Cascades, SimulationLightSystems, cascade::Cascade},
    pbr::PbrPlugin,
    prelude::*,
    shader::{Shader, Source},
};
use sha2::{Digest, Sha256};

use super::{FARTHEST_FIRST_BOUND_M, PreviewSun, SHADOW_REACH_M, TODAYS_CASCADES};
use crate::AppState;

const ENGINE_PATH: &str = "embedded://bevy_pbr/render/shadows.wesl";
/// The `shadows.wesl` of Bevy 0.20.1. With another, check `sun_penumbra.wesl` against it first.
const ENGINE_SHA256: &str = "b4bc00ab8a5855f6fdf843b7da8315b3b06c6130c6bb79aa502d3798c6ad24b0";
const ENGINE_FILTER: &str = "fn sample_directional_cascade(";
const RENAMED_ENGINE_FILTER: &str = "fn sample_cascade_at_fixed_width(";
const PENUMBRA: &str = include_str!("sun_penumbra.wesl");

/// How far before a cascade's part of the view its depth starts: the city's highest tower throws
/// its shadow less far along the sun's rays.
const SUNWARD_STRETCH_M: f32 = 400.0;
/// How far behind it the depth ends: the first cascade's points lie less far behind the second's.
const LEEWARD_STRETCH_M: f32 = 150.0;

/// Why Bevy's shadow shader keeps its own edges.
#[derive(Debug, PartialEq, Eq)]
enum EngineShaderError {
    /// It is not the text the penumbra was written for.
    UnknownText { sha256: String },
    /// It is not where Bevy used to keep it.
    NotLoaded { reason: String },
}

impl fmt::Display for EngineShaderError {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(formatter, "Home sun shadows keep Bevy's edges: ")?;
        match self {
            Self::UnknownText { sha256 } => write!(
                formatter,
                "{ENGINE_PATH} has the checksum {sha256}, and sun_penumbra.wesl was written for \
                 {ENGINE_SHA256}"
            ),
            Self::NotLoaded { reason } => {
                write!(formatter, "{ENGINE_PATH} did not load: {reason}")
            }
        }
    }
}

impl std::error::Error for EngineShaderError {}

/// Bevy's shadow shader, until its text is changed or refused.
#[derive(Resource)]
struct EngineShadows(Handle<Shader>);

/// Bevy's shadow shader has our filter.
#[derive(Resource)]
struct PenumbraInPlace;

pub(super) fn add(app: &mut App) {
    if app.is_plugin_added::<PbrPlugin>() {
        let shader = app.world().resource::<AssetServer>().load(ENGINE_PATH);
        app.insert_resource(EngineShadows(shader)).add_systems(
            Update,
            (put_the_penumbra_in_place, report_a_missing_engine_shader)
                .run_if(resource_exists::<EngineShadows>),
        );
    }
    app.add_systems(
        PostUpdate,
        stretch_the_cascades_along_the_rays
            .after(SimulationLightSystems::UpdateDirectionalLightCascades)
            .before(SimulationLightSystems::UpdateLightFrusta)
            .run_if(resource_exists::<PenumbraInPlace>)
            .run_if(in_state(AppState::Home)),
    );
}

/// Changes Bevy's shader in the frame it arrives. An asset arrives in `PreUpdate`, and the render
/// world reads it after `PostUpdate`.
fn put_the_penumbra_in_place(
    mut commands: Commands,
    engine: Res<EngineShadows>,
    mut shaders: ResMut<Assets<Shader>>,
) {
    let Some(shader) = shaders.get(&engine.0) else {
        return;
    };
    let changed = with_the_penumbra(shader.source.as_str());
    commands.remove_resource::<EngineShadows>();
    match changed {
        Ok(text) => {
            if let Some(mut shader) = shaders.get_mut(&engine.0) {
                shader.source = Source::Wesl(text.into());
                commands.insert_resource(PenumbraInPlace);
                info!("Home sun shadows: edges as wide as the sun makes them");
            }
        }
        Err(unknown) => error!("{unknown}"),
    }
}

fn report_a_missing_engine_shader(
    mut commands: Commands,
    engine: Res<EngineShadows>,
    mut failures: MessageReader<AssetLoadFailedEvent<Shader>>,
) {
    if let Some(failure) = failures.read().find(|failure| failure.id == engine.0.id()) {
        let reason = failure.error.to_string();
        error!("{}", EngineShaderError::NotLoaded { reason });
        commands.remove_resource::<EngineShadows>();
    }
}

/// The engine's shadow shader with our filter in the place of its own.
fn with_the_penumbra(engine: &str) -> Result<String, EngineShaderError> {
    let sha256 = format!("{:x}", Sha256::digest(engine));
    if sha256 != ENGINE_SHA256 {
        return Err(EngineShaderError::UnknownText { sha256 });
    }
    let engine = engine.replacen(ENGINE_FILTER, RENAMED_ENGINE_FILTER, 1);
    Ok(format!(
        "{engine}\n\
         const TODAYS_CASCADES: u32 = {TODAYS_CASCADES}u;\n\
         const SHADOW_REACH_M: f32 = {SHADOW_REACH_M:?};\n\
         const FARTHEST_FIRST_BOUND_M: f32 = {FARTHEST_FIRST_BOUND_M:?};\n\
         {PENUMBRA}"
    ))
}

/// Whether the shader widens the edges of a sun with these cascades: `is_todays_sun` of
/// sun_penumbra.wesl.
fn is_todays_sun(cascades: &CascadeShadowConfig) -> bool {
    cascades.bounds.len() == TODAYS_CASCADES
        && cascades
            .bounds
            .last()
            .is_some_and(|reach_m| (reach_m - SHADOW_REACH_M).abs() < 1.0)
}

/// Bevy lays the cascades of a sun with shadows anew each frame, so each is stretched once.
fn stretch_the_cascades_along_the_rays(
    mut suns: Query<(&DirectionalLight, &CascadeShadowConfig, &mut Cascades), With<PreviewSun>>,
) {
    for (sun, config, mut cascades) in &mut suns {
        if !sun.shadow_maps_enabled || !is_todays_sun(config) {
            continue;
        }
        for cascade in cascades.cascades.values_mut().flatten() {
            stretch_along_the_rays(cascade);
        }
    }
}

/// Moves both ends of the cascade's depth outward. Across the rays it stays as it is, bit for bit.
fn stretch_along_the_rays(cascade: &mut Cascade) {
    let depth_m = cascade.clip_from_cascade.z_axis.z.recip();
    let stretched_m = SUNWARD_STRETCH_M + depth_m + LEEWARD_STRETCH_M;
    // Depth is 1 at the end nearer to the sun and 0 at the other.
    let stretched_from_clip = Mat4::from_cols(
        Vec4::X,
        Vec4::Y,
        Vec4::Z * (depth_m / stretched_m),
        Vec4::new(0.0, 0.0, LEEWARD_STRETCH_M / stretched_m, 1.0),
    );
    cascade.clip_from_cascade = stretched_from_clip * cascade.clip_from_cascade;
    cascade.clip_from_world = stretched_from_clip * cascade.clip_from_world;
}

#[cfg(test)]
mod tests {
    use std::{
        borrow::Cow,
        collections::BTreeMap,
        thread,
        time::{Duration, Instant},
    };

    use bevy::{
        audio::AudioPlugin,
        ecs::system::RunSystemOnce,
        gilrs::GilrsPlugin,
        light::{DirectionalLightShadowMap, cascade::build_directional_light_cascades},
        log::LogPlugin,
        render::{RenderPlugin, settings::WgpuSettings},
        shader::ShaderImport,
        window::ExitCondition,
        winit::WinitPlugin,
    };
    use wesl::{
        CompileOptions, Resolver,
        error::ResolveError,
        syntax::{ModulePath, PathOrigin},
    };

    use self::on_the_cpu::Program;
    use super::{
        super::{NEAREST_FIRST_BOUND_M, city_cascades, todays_cascades},
        *,
    };
    use crate::{
        home::live_home_app,
        tests::{Scratch, tap},
    };

    /// Bevy as the game builds it, with its real embedded shaders, but without a graphics card, a
    /// window or a sound.
    fn engine_app() -> App {
        let mut app = App::new();
        app.add_plugins(
            DefaultPlugins
                .build()
                .disable::<LogPlugin>()
                .disable::<WinitPlugin>()
                .disable::<AudioPlugin>()
                .disable::<GilrsPlugin>()
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: ExitCondition::DontExit,
                    ..default()
                })
                .set(RenderPlugin {
                    render_creation: WgpuSettings {
                        backends: None,
                        ..default()
                    }
                    .into(),
                    ..default()
                }),
        )
        .init_state::<AppState>();
        add(&mut app);
        app.finish();
        app.cleanup();
        app
    }

    /// Runs frames until `found` has its answer; Bevy reads its embedded shaders on other threads.
    fn run_until<T>(app: &mut App, mut found: impl FnMut(&World) -> Result<T, String>) -> T {
        let start = Instant::now();
        loop {
            app.update();
            match found(app.world()) {
                Ok(answer) => return answer,
                Err(missing) => assert!(start.elapsed() < Duration::from_secs(30), "{missing}"),
            }
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn engine_shadows(world: &World) -> Result<String, String> {
        let shader = world.resource::<AssetServer>().load(ENGINE_PATH);
        world
            .resource::<Assets<Shader>>()
            .get(&shader)
            .map(|shader| shader.source.as_str().to_owned())
            .ok_or_else(|| format!("{ENGINE_PATH} did not load"))
    }

    #[test]
    fn bevys_own_shader_has_the_penumbra_from_the_first_frame_it_is_there() {
        let mut app = engine_app();

        let shadows = run_until(&mut app, engine_shadows);

        assert!(
            shadows.ends_with(PENUMBRA),
            "a new Bevy: check sun_penumbra.wesl against its shadows.wesl"
        );
        assert_eq!(shadows.matches(ENGINE_FILTER).count(), 1);
        assert_eq!(shadows.matches(RENAMED_ENGINE_FILTER).count(), 1);
        assert!(!app.world().contains_resource::<EngineShadows>());
        assert!(app.world().contains_resource::<PenumbraInPlace>());
    }

    #[test]
    fn a_text_we_do_not_know_is_refused_with_its_checksum() {
        let unknown = "fn sample_directional_cascade() {}";
        let sha256 = format!("{:x}", Sha256::digest(unknown));

        let error = with_the_penumbra(unknown).unwrap_err();

        assert!(error.to_string().contains(&sha256), "{error}");
        assert!(error.to_string().contains(ENGINE_PATH), "{error}");
        assert_eq!(error, EngineShaderError::UnknownText { sha256 });
    }

    #[test]
    fn a_text_we_do_not_know_stays_as_it_is() {
        let mut world = World::new();
        let mut shaders = Assets::<Shader>::default();
        let unknown = shaders.add(Shader::from_wesl("const NEW: u32 = 1u;", ENGINE_PATH));
        world.insert_resource(shaders);
        world.insert_resource(EngineShadows(unknown.clone()));

        world.run_system_once(put_the_penumbra_in_place).unwrap();

        let shader = world.resource::<Assets<Shader>>().get(&unknown).unwrap();
        assert_eq!(shader.source.as_str(), "const NEW: u32 = 1u;");
        assert!(!world.contains_resource::<EngineShadows>());
        assert!(
            !world.contains_resource::<PenumbraInPlace>(),
            "the cascades stay Bevy's too"
        );
    }

    #[test]
    fn a_shader_that_is_not_there_is_given_up() {
        let mut app = engine_app();
        let moved = app
            .world()
            .resource::<AssetServer>()
            .load("embedded://bevy_pbr/render/moved.wesl");
        app.insert_resource(EngineShadows(moved));

        run_until(&mut app, |world| {
            if world.contains_resource::<EngineShadows>() {
                Err("still waiting for the shader".to_owned())
            } else {
                Ok(())
            }
        });

        assert!(!app.world().contains_resource::<PenumbraInPlace>());
    }

    /// The shaders of a running Bevy by their import path, and the `constants` module that its
    /// shader cache writes.
    struct LoadedModules<'a> {
        shaders: BTreeMap<&'a str, &'a str>,
        constants: String,
    }

    impl Resolver for LoadedModules<'_> {
        /// Bevy's rule: the package `bevy_pbr/bevy_render` is `bevy_render`.
        fn canonical_path(&self, path: &ModulePath) -> ModulePath {
            match &path.origin {
                PathOrigin::Package(name) => {
                    let name = name.rsplit('/').next().unwrap_or(name);
                    ModulePath::new(PathOrigin::Package(name.into()), path.components.clone())
                }
                _ => path.clone(),
            }
        }

        fn resolve_source(&self, path: &ModulePath) -> Result<Cow<'_, str>, ResolveError> {
            let path = self.canonical_path(path);
            let import = match &path.origin {
                PathOrigin::Package(name) if name == "constants" => {
                    return Ok(Cow::Borrowed(&self.constants));
                }
                PathOrigin::Package(name) => format!("{name}::{}", path.components.join("::")),
                _ => path.to_string(),
            };
            self.shaders
                .get(import.as_str())
                .map(|source| Cow::Borrowed(*source))
                .ok_or(ResolveError::ModuleNotFound(path, "not loaded".into()))
        }
    }

    /// The shader defs of Bevy's main pass on a desktop card, for a mesh with normals under a
    /// camera with the default shadow filter.
    const FLAGS: &[&str] = &[
        "AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_3",
        "AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_6",
        "SHADOW_FILTER_METHOD_GAUSSIAN",
        "TONEMAP_IN_SHADER",
        "VERTEX_NORMALS",
        "VERTEX_OUTPUT_INSTANCE_INDEX",
        "VERTEX_POSITIONS",
    ];
    const VALUES: &[(&str, u32)] = &[
        ("AVAILABLE_STORAGE_BUFFER_BINDINGS", 8),
        ("MATERIAL_BIND_GROUP", 3),
        ("VIEW_BIND_GROUP", 0),
        ("MAX_DIRECTIONAL_LIGHTS", 10),
        ("MAX_CASCADES_PER_LIGHT", 4),
        ("MAX_RECT_LIGHTS", 4),
        ("TONEMAPPING_LUT_TEXTURE_BINDING_INDEX", 18),
        ("TONEMAPPING_LUT_SAMPLER_BINDING_INDEX", 19),
    ];

    /// Bevy's lit fragment shader as its shader cache builds it from the loaded assets, checked by
    /// naga.
    fn lit_fragment(world: &World) -> Result<Program, String> {
        let modules = LoadedModules {
            shaders: world
                .resource::<Assets<Shader>>()
                .iter()
                .filter_map(|(_, shader)| match (&shader.import_path, &shader.source) {
                    (ShaderImport::Custom(path), Source::Wesl(source)) => {
                        Some((path.as_str(), source.as_ref()))
                    }
                    _ => None,
                })
                .collect(),
            constants: VALUES
                .iter()
                .map(|(name, value)| format!("const {name} = {value};\n"))
                .collect(),
        };
        let mut options = CompileOptions {
            imports: true,
            condcomp: true,
            visibility: false,
            ..Default::default()
        };
        let values = VALUES.iter().map(|(name, _)| name);
        for flag in FLAGS.iter().chain(values) {
            options.features.flags.insert((*flag).into(), true.into());
        }
        let pbr = ModulePath::new(
            PathOrigin::Package("bevy_pbr".into()),
            vec!["render".into(), "pbr".into()],
        );
        let wgsl = wesl::compile(&pbr, &options, &modules)
            .map_err(|error| format!("WESL: {}", error.diagnostic().render_plain()))?
            .to_string();
        let module = naga::front::wgsl::parse_str(&wgsl)
            .map_err(|error| format!("WGSL: {}", error.emit_to_string(&wgsl)))?;
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .map_err(|error| format!("naga: {}", error.emit_to_string(&wgsl)))?;
        Ok(Program::new(module, info))
    }

    /// It proves that the text builds within Bevy's own shader, not how the edges look.
    #[test]
    fn bevys_lit_shader_builds_with_the_penumbra() {
        let mut app = engine_app();

        let lit = run_until(&mut app, lit_fragment);

        for function in [
            "sample_cascade_at_fixed_width",
            "light_over_disc",
            "light_past_near_throwers",
        ] {
            assert!(lit.has(function), "no {function} in the lit shader");
        }
    }

    #[test]
    fn only_todays_sun_gets_the_penumbra() {
        for first_bound_m in FIRST_BOUNDS_M {
            assert!(
                is_todays_sun(&todays_cascades(first_bound_m)),
                "{first_bound_m} m"
            );
        }
        assert!(!is_todays_sun(&city_cascades()));
        assert!(!is_todays_sun(&CascadeShadowConfig::default()));
    }

    #[test]
    fn the_battles_sun_keeps_bevys_edges() {
        let scratch = Scratch::new("penumbra-battle");
        let mut app = live_home_app(&scratch, |_| {});

        tap(&mut app, KeyCode::F9);

        let world = app.world_mut();
        assert_eq!(
            *world.resource::<State<AppState>>().get(),
            AppState::Match,
            "F9 opens the battle"
        );
        let suns: Vec<_> = world
            .query_filtered::<&CascadeShadowConfig, With<DirectionalLight>>()
            .iter(world)
            .collect();
        assert!(!suns.is_empty(), "the battle has a sun");
        assert!(suns.into_iter().all(|cascades| !is_todays_sun(cascades)));
    }

    /// The nearest, two of the steps between, and the farthest.
    const FIRST_BOUNDS_M: [f32; 4] = [12.0, 19.027, 49.351, FARTHEST_FIRST_BOUND_M];
    const MAP_TEXELS: usize = 4096;
    /// Where Home spawns its sun.
    const TO_THE_SUN: Vec3 = Vec3::new(-3.0, 5.0, 2.0);

    fn sun_transform() -> Transform {
        Transform::from_translation(TO_THE_SUN).looking_at(Vec3::ZERO, Vec3::Y)
    }

    /// The cascades Bevy lays for today's sun and an eye at the origin with this turn, before and
    /// after the stretch.
    fn laid_and_stretched(eye: Quat, first_bound_m: f32) -> [Vec<Cascade>; 2] {
        let mut world = World::new();
        world.insert_resource(DirectionalLightShadowMap { size: MAP_TEXELS });
        world.spawn((
            Camera::default(),
            Projection::from(PerspectiveProjection {
                aspect_ratio: 16.0 / 9.0,
                ..default()
            }),
            GlobalTransform::from(Transform::from_rotation(eye)),
        ));
        let sun = world
            .spawn((
                DirectionalLight {
                    shadow_maps_enabled: true,
                    ..default()
                },
                GlobalTransform::from(sun_transform()),
                todays_cascades(first_bound_m),
                PreviewSun,
            ))
            .id();
        let cascades_of = |world: &World| {
            let views = &world.get::<Cascades>(sun).unwrap().cascades;
            assert_eq!(views.len(), 1, "one view");
            views.values().next().unwrap().clone()
        };

        world
            .run_system_once(build_directional_light_cascades)
            .unwrap();
        let laid = cascades_of(&world);
        world
            .run_system_once(stretch_the_cascades_along_the_rays)
            .unwrap();
        [laid, cascades_of(&world)]
    }

    /// Eyes at Home's lowest, usual and steepest tilt, all the way round.
    fn eyes() -> impl Iterator<Item = Quat> {
        [12.0_f32, 40.0, 60.0, 86.0].into_iter().flat_map(|tilt| {
            (0..12).map(move |turn| {
                Quat::from_rotation_y(turn as f32 * 30.0_f32.to_radians())
                    * Quat::from_rotation_x(-tilt.to_radians())
            })
        })
    }

    #[test]
    fn a_stretched_cascade_is_the_same_across_the_rays() {
        for eye in eyes() {
            let [laid, stretched] = laid_and_stretched(eye, NEAREST_FIRST_BOUND_M);
            assert_eq!(laid.len(), TODAYS_CASCADES);
            for (laid, stretched) in laid.iter().zip(&stretched) {
                for axis in [0, 1] {
                    assert_eq!(
                        laid.clip_from_world.row(axis),
                        stretched.clip_from_world.row(axis)
                    );
                }
                assert_eq!(laid.texel_size, stretched.texel_size);
            }
        }
    }

    #[test]
    fn every_cascade_tells_how_far_off_a_tower_is() {
        const TOWER_M: f32 = 300.0;
        let bounds_m = todays_cascades(NEAREST_FIRST_BOUND_M).bounds;
        for eye in eyes() {
            let [_, stretched] = laid_and_stretched(eye, NEAREST_FIRST_BOUND_M);
            for (cascade, far_bound_m) in stretched.iter().zip(&bounds_m) {
                let ground = eye * Vec3::NEG_Z * *far_bound_m;
                let tower = ground + TO_THE_SUN.normalize() * TOWER_M;
                let depth_of = |point| cascade.clip_from_world.project_point3(point).z;
                let depth_per_m = cascade.clip_from_world.row(2).truncate().length();
                let off_m = (depth_of(tower) - depth_of(ground)) / depth_per_m;
                assert!((off_m - TOWER_M).abs() < 0.1, "{off_m} m");
                assert!(depth_of(tower) < 1.0, "flattened at {}", depth_of(tower));
            }
        }
    }

    /// A wide edge near the end of a cascade is filtered in the next one. The last is left out: the
    /// third cascade's own texels are fine enough for every edge.
    #[test]
    fn the_next_cascade_holds_every_point_a_near_one_draws() {
        let up = (0.5 * PerspectiveProjection::default().fov).tan();
        let aside = up * 16.0 / 9.0;
        for first_bound_m in FIRST_BOUNDS_M {
            let bounds_m = todays_cascades(first_bound_m).bounds;
            for eye in eyes() {
                let [_, stretched] = laid_and_stretched(eye, first_bound_m);
                for (next, near_m, far_m) in [
                    (&stretched[1], 0.1, bounds_m[0]),
                    (&stretched[2], 0.8 * bounds_m[0], bounds_m[1]),
                ] {
                    for depth_m in [near_m, 0.5 * (near_m + far_m), far_m] {
                        for (x, y) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
                            let point = eye * (Vec3::new(x * aside, y * up, -1.0) * depth_m);
                            let place = next.clip_from_world.project_point3(point);
                            assert!(
                                place.x.abs() < 1.0
                                    && place.y.abs() < 1.0
                                    && (0.0..1.0).contains(&place.z),
                                "{point} at {place}, first bound {first_bound_m} m"
                            );
                        }
                    }
                }
            }
        }
    }

    /// A plate square to the sun's rays, `over_m` above the middle of the surface.
    #[derive(Clone, Copy)]
    struct Thrower {
        over_m: f32,
        across_m: Rect,
    }

    impl Thrower {
        fn new(over_m: f32, left: f32, low: f32, right: f32, high: f32) -> Self {
            Self {
                over_m,
                across_m: Rect::new(left, low, right, high),
            }
        }
    }

    /// A surface in the middle of the view under today's sun, lit by the shader's own text. Places
    /// on it are in metres across the sun's rays.
    struct SunlitSurface {
        lit: Program,
        middle: Vec3,
        /// How far it rises toward the sun for each metre across.
        slope: Vec2,
    }

    impl SunlitSurface {
        const EYE: Quat = Quat::from_xyzw(-0.382_683_43, 0.0, 0.0, 0.923_879_5);

        fn new(lit: Program) -> Self {
            Self {
                lit,
                middle: Vec3::ZERO,
                slope: Vec2::ZERO,
            }
        }

        fn rising(mut self, slope: Vec2) -> Self {
            self.slope = slope;
            self
        }

        fn at(&self, across_m: Vec2, over_m: f32) -> Vec3 {
            self.middle + sun_transform().rotation * across_m.extend(over_m)
        }

        /// Lays the cascades for an eye this far off and draws the throwers into their maps.
        fn seen_from(&mut self, eye_distance_m: f32, first_bound_m: f32, throwers: &[Thrower]) {
            self.middle = Self::EYE * Vec3::NEG_Z * eye_distance_m;
            let [_, cascades] = laid_and_stretched(Self::EYE, first_bound_m);
            let config = todays_cascades(first_bound_m);
            let light = "directional_lights.0";
            let sun = DirectionalLight::default();
            let lit = &mut self.lit;
            for (index, (cascade, bound_m)) in cascades.iter().zip(&config.bounds).enumerate() {
                let name = format!("{light}.cascades.{index}");
                lit.set(
                    &format!("{name}.clip_from_world"),
                    &cascade.clip_from_world.to_cols_array(),
                );
                lit.set(&format!("{name}.texel_size"), &[cascade.texel_size]);
                lit.set(&format!("{name}.far_bound"), &[*bound_m]);
            }
            for (name, value) in [
                ("num_cascades", cascades.len() as f32),
                ("cascades_overlap_proportion", config.overlap_proportion),
                ("shadow_depth_bias", sun.shadow_depth_bias),
                (
                    "shadow_normal_bias",
                    sun.shadow_normal_bias * std::f32::consts::SQRT_2,
                ),
            ] {
                lit.set(&format!("{light}.{name}"), &[value]);
            }
            lit.set(
                &format!("{light}.direction_to_light"),
                &TO_THE_SUN.normalize().to_array(),
            );
            lit.set(
                "view_from_world",
                &Mat4::from_quat(Self::EYE.inverse()).to_cols_array(),
            );
            self.draw_the_maps(cascades, throwers.to_vec());
        }

        fn draw_the_maps(&mut self, cascades: Vec<Cascade>, throwers: Vec<Thrower>) {
            let (middle, slope) = (self.middle, self.slope);
            let world_from_across = sun_transform().rotation;
            let world_from_clip: Vec<Mat4> = cascades
                .iter()
                .map(|cascade| cascade.clip_from_world.inverse())
                .collect();
            self.lit.draw_shadow_maps(MAP_TEXELS, move |layer, texel| {
                let place = (texel.as_vec2() + 0.5) / MAP_TEXELS as f32;
                let clip = Vec3::new(2.0 * place.x - 1.0, 1.0 - 2.0 * place.y, 0.5);
                let world = world_from_clip[layer].project_point3(clip);
                let across_m = (world_from_across.inverse() * (world - middle)).truncate();
                let top_m = throwers
                    .iter()
                    .filter(|thrower| thrower.across_m.contains(across_m))
                    .map(|thrower| thrower.over_m)
                    .fold(slope.dot(across_m), f32::max);
                let top = middle + world_from_across * across_m.extend(top_m);
                cascades[layer].clip_from_world.project_point3(top).z
            });
        }

        fn light(&self, across_m: Vec2) -> f32 {
            let point = self.at(across_m, self.slope.dot(across_m));
            let normal = (sun_transform().rotation * (-self.slope).extend(1.0)).normalize();
            let view_z = (Self::EYE.inverse() * point).z;
            let light = self.lit.run(
                "fetch_directional_shadow",
                &[
                    &[0.0],
                    &point.extend(1.0).to_array(),
                    &normal.to_array(),
                    &[view_z],
                    &[0.0, 0.0],
                ],
            );
            light[0]
        }

        /// The same through Bevy's own filter: with another reach it is not today's sun.
        fn light_with_bevys_edges(&mut self, across_m: Vec2) -> f32 {
            let reach = format!(
                "directional_lights.0.cascades.{}.far_bound",
                TODAYS_CASCADES - 1
            );
            self.lit.set(&reach, &[SHADOW_REACH_M - 100.0]);
            let light = self.light(across_m);
            self.lit.set(&reach, &[SHADOW_REACH_M]);
            light
        }
    }

    fn sunlit_surface() -> SunlitSurface {
        SunlitSurface::new(run_until(&mut engine_app(), lit_fragment))
    }

    /// A tower whose edge runs through the middle: shade to the left, light to the right.
    fn tall_edge(over_m: f32) -> Thrower {
        Thrower::new(over_m, -60.0, -60.0, 0.0, 60.0)
    }

    #[test]
    fn a_porch_stays_dark_through_the_soft_edge_of_a_tower() {
        let mut surface = sunlit_surface();
        let porch = Thrower::new(2.5, -3.0, -3.0, 3.0, 3.0);
        for tower_m in [18.0, 60.0] {
            surface.seen_from(5.0, 12.0, &[tall_edge(tower_m), porch]);
            for x in [-0.2, -0.1, -0.05, -0.02, 0.02, 0.05] {
                let light = surface.light(Vec2::new(x, 0.0));
                assert!(light < 0.01, "{light} under the porch, {x} m, {tower_m} m");
            }
        }
    }

    /// 60 m up the sun's disc draws an edge 0.56 m wide. Halfway from its middle to its rim four
    /// fifths of the disc are in sight, or one.
    #[test]
    fn a_towers_edge_is_as_wide_as_the_sun_on_every_side_and_slope() {
        let sides = [
            (Thrower::new(60.0, -60.0, -60.0, 0.0, 60.0), Vec2::X),
            (Thrower::new(60.0, 0.0, -60.0, 60.0, 60.0), Vec2::NEG_X),
            (Thrower::new(60.0, -60.0, -60.0, 60.0, 0.0), Vec2::Y),
            (Thrower::new(60.0, -60.0, 0.0, 60.0, 60.0), Vec2::NEG_Y),
        ];
        let mut surface = sunlit_surface();
        for slope in [Vec2::ZERO, Vec2::new(0.7, 0.4), Vec2::new(-0.7, -0.4)] {
            surface = surface.rising(slope);
            for (tower, to_the_light) in sides {
                surface.seen_from(5.0, 12.0, &[tower]);
                for (out_m, expected) in [(-0.4, 0.0), (-0.14, 0.2), (0.14, 0.8), (0.4, 1.0)] {
                    let light = surface.light(to_the_light * out_m);
                    assert!(
                        (light - expected).abs() < 0.05,
                        "{light}, not {expected}, {out_m} m toward {to_the_light}, slope {slope}"
                    );
                }
            }
        }
    }

    /// The opening view. The sun's own width for a hall is less than Bevy's filter spans there.
    #[test]
    fn with_the_farthest_first_bound_a_halls_edge_stays_bevys() {
        let mut surface = sunlit_surface();
        for depth_m in [80.0, 285.0, 970.0] {
            surface.seen_from(depth_m, FARTHEST_FIRST_BOUND_M, &[tall_edge(12.0)]);
            for step in -8_i16..=8 {
                let place = Vec2::new(f32::from(step) * depth_m / 2_000.0, 0.0);
                assert_eq!(
                    surface.light(place),
                    surface.light_with_bevys_edges(place),
                    "{place} at {depth_m} m"
                );
            }
        }
    }

    #[test]
    fn a_nearer_first_bound_draws_no_steeper_edge_far_off() {
        let mut surface = sunlit_surface();
        for depth_m in [95.0, 330.0] {
            let aside = Vec2::new(depth_m / 900.0, 0.0);
            surface.seen_from(depth_m, FARTHEST_FIRST_BOUND_M, &[tall_edge(12.0)]);
            let farthest =
                surface.light_with_bevys_edges(aside) - surface.light_with_bevys_edges(-aside);
            for first_bound_m in FIRST_BOUNDS_M {
                surface.seen_from(depth_m, first_bound_m, &[tall_edge(12.0)]);
                let rise = surface.light(aside) - surface.light(-aside);
                assert!(
                    rise < farthest + 0.03,
                    "{rise}, not {farthest}, at {depth_m} m with {first_bound_m} m"
                );
            }
        }
    }

    /// Runs a shader's functions without a graphics card, so that the tests need no second copy of
    /// its formulas. It knows only what the shadow functions use of WGSL and panics at the rest.
    mod on_the_cpu {
        use std::collections::HashMap;

        use bevy::math::{IVec2, Vec2};
        use naga::{
            ArraySize, BinaryOperator, Block, Expression, Function, GlobalVariable, Handle,
            ImageQuery, Literal, LocalVariable, MathFunction, Module, RelationalFunction,
            ScalarKind, Statement, Type, TypeInner, UnaryOperator,
            valid::{FunctionInfo, ModuleInfo},
        };

        /// All numbers of a value one after the other, whatever its type. Whole numbers and truths
        /// are numbers too: those of the shadow functions are small enough.
        type Numbers = Vec<f32>;
        type DepthOfTexel = dyn Fn(usize, IVec2) -> f32;

        #[derive(Clone, Copy)]
        enum Variable {
            Global(Handle<GlobalVariable>),
            Local(Handle<LocalVariable>),
        }

        #[derive(Clone)]
        enum Value {
            Numbers(Numbers),
            Pointer {
                variable: Variable,
                start: usize,
                count: usize,
            },
        }

        enum Flow {
            Next,
            Break,
            Continue,
            Return(Numbers),
        }

        pub struct Program {
            module: Module,
            info: ModuleInfo,
            globals: HashMap<Handle<GlobalVariable>, Numbers>,
            map_texels: usize,
            depth_of_texel: Box<DepthOfTexel>,
        }

        impl Program {
            pub fn new(module: Module, info: ModuleInfo) -> Self {
                let globals = module
                    .global_variables
                    .iter()
                    .map(|(handle, variable)| {
                        let count = count(&module, &module.types[variable.ty].inner);
                        (handle, vec![0.0; count])
                    })
                    .collect();
                Self {
                    module,
                    info,
                    globals,
                    map_texels: 1,
                    depth_of_texel: Box::new(|_, _| 0.0),
                }
            }

            pub fn has(&self, function: &str) -> bool {
                self.function(function).is_some()
            }

            /// WESL puts the module's path before a function's name.
            fn function(&self, name: &str) -> Option<Handle<Function>> {
                self.module
                    .functions
                    .iter()
                    .find(|(_, function)| {
                        function
                            .name
                            .as_deref()
                            .is_some_and(|full| full.ends_with(name))
                    })
                    .map(|(handle, _)| handle)
            }

            pub fn draw_shadow_maps(
                &mut self,
                texels: usize,
                depth: impl Fn(usize, IVec2) -> f32 + 'static,
            ) {
                self.map_texels = texels;
                self.depth_of_texel = Box::new(depth);
            }

            /// Sets a part of every global that has one by this path, such as `lights.0.color`
            /// without the global's own name.
            pub fn set(&mut self, path: &str, numbers: &[f32]) {
                let mut found = false;
                for (handle, variable) in self.module.global_variables.iter() {
                    if let Some((start, count)) = self.place(variable.ty, path) {
                        assert_eq!(count, numbers.len(), "numbers of {path}");
                        if let Some(global) = self.globals.get_mut(&handle) {
                            global[start..start + count].copy_from_slice(numbers);
                            found = true;
                        }
                    }
                }
                assert!(found, "no global has {path}");
            }

            fn place(&self, mut ty: Handle<Type>, path: &str) -> Option<(usize, usize)> {
                let mut start = 0;
                for step in path.split('.') {
                    let inner = &self.module.types[ty].inner;
                    let (index, part) = match inner {
                        TypeInner::Struct { members, .. } => {
                            let index = members
                                .iter()
                                .position(|member| member.name.as_deref() == Some(step))?;
                            (index, members[index].ty)
                        }
                        TypeInner::Array { base, .. } => (step.parse().ok()?, *base),
                        _ => return None,
                    };
                    start += part_of(&self.module, inner, index).0;
                    ty = part;
                }
                Some((start, count(&self.module, &self.module.types[ty].inner)))
            }

            pub fn run(&self, function: &str, arguments: &[&[f32]]) -> Numbers {
                let handle = self
                    .function(function)
                    .unwrap_or_else(|| panic!("no function {function}"));
                let arguments = arguments
                    .iter()
                    .map(|numbers| Value::Numbers(numbers.to_vec()))
                    .collect();
                self.call(handle, arguments)
            }

            fn call(&self, handle: Handle<Function>, arguments: Vec<Value>) -> Numbers {
                let function = &self.module.functions[handle];
                let mut call = Call {
                    program: self,
                    function,
                    info: &self.info[handle],
                    arguments,
                    locals: HashMap::new(),
                    values: HashMap::new(),
                };
                for (local, variable) in function.local_variables.iter() {
                    let numbers = match variable.init {
                        Some(init) => call.numbers(init),
                        None => self.zeros(variable.ty),
                    };
                    call.locals.insert(local, numbers);
                }
                match call.run(&function.body) {
                    Flow::Return(numbers) => numbers,
                    _ => Numbers::new(),
                }
            }

            fn zeros(&self, ty: Handle<Type>) -> Numbers {
                vec![0.0; count(&self.module, &self.module.types[ty].inner)]
            }

            /// The value of a constant of the module.
            fn constant(&self, handle: Handle<Expression>) -> Numbers {
                match &self.module.global_expressions[handle] {
                    Expression::Literal(literal) => vec![number_of(literal)],
                    Expression::Constant(constant) => {
                        self.constant(self.module.constants[*constant].init)
                    }
                    Expression::ZeroValue(ty) => self.zeros(*ty),
                    Expression::Compose { components, .. } => components
                        .iter()
                        .flat_map(|component| self.constant(*component))
                        .collect(),
                    Expression::Splat { size, value } => {
                        vec![self.constant(*value)[0]; *size as usize]
                    }
                    other => panic!("constant {other:?}"),
                }
            }

            fn depth(&self, layer: f32, texel: IVec2) -> f32 {
                let last = IVec2::splat(self.map_texels as i32 - 1);
                (self.depth_of_texel)(layer as usize, texel.clamp(IVec2::ZERO, last))
            }

            /// The card's comparison of four texels: lit where the point is nearer to the sun.
            fn compared_depth(&self, layer: f32, uv: Vec2, depth: f32) -> f32 {
                let place = uv * self.map_texels as f32 - 0.5;
                let share = place - place.floor();
                let lit = |x, y| {
                    let texel = place.floor().as_ivec2() + IVec2::new(x, y);
                    f32::from(u8::from(depth >= self.depth(layer, texel)))
                };
                let low = mix(lit(0, 0), lit(1, 0), share.x);
                let high = mix(lit(0, 1), lit(1, 1), share.x);
                mix(low, high, share.y)
            }
        }

        /// One call of a function.
        struct Call<'a> {
            program: &'a Program,
            function: &'a Function,
            info: &'a FunctionInfo,
            arguments: Vec<Value>,
            locals: HashMap<Handle<LocalVariable>, Numbers>,
            values: HashMap<Handle<Expression>, Value>,
        }

        impl<'a> Call<'a> {
            fn run(&mut self, block: &'a Block) -> Flow {
                for statement in block {
                    let flow = self.step(statement);
                    if !matches!(flow, Flow::Next) {
                        return flow;
                    }
                }
                Flow::Next
            }

            fn step(&mut self, statement: &'a Statement) -> Flow {
                match statement {
                    Statement::Emit(range) => {
                        for handle in range.clone() {
                            let value = self.evaluate(handle);
                            self.values.insert(handle, value);
                        }
                    }
                    Statement::Block(block) => return self.run(block),
                    Statement::If {
                        condition,
                        accept,
                        reject,
                    } => {
                        let block = if self.is_true(*condition) {
                            accept
                        } else {
                            reject
                        };
                        return self.run(block);
                    }
                    Statement::Loop {
                        body,
                        continuing,
                        break_if,
                    } => return self.repeat(body, continuing, *break_if),
                    Statement::Break => return Flow::Break,
                    Statement::Continue => return Flow::Continue,
                    Statement::Return { value } => {
                        return Flow::Return(
                            value.map_or_else(Numbers::new, |it| self.numbers(it)),
                        );
                    }
                    Statement::Store { pointer, value } => {
                        let numbers = self.numbers(*value);
                        self.store(*pointer, &numbers);
                    }
                    Statement::Call {
                        function,
                        arguments,
                        result,
                    } => {
                        let arguments = arguments.iter().map(|it| self.value(*it)).collect();
                        let numbers = self.program.call(*function, arguments);
                        if let Some(result) = result {
                            self.values.insert(*result, Value::Numbers(numbers));
                        }
                    }
                    other => panic!("statement {other:?}"),
                }
                Flow::Next
            }

            fn repeat(
                &mut self,
                body: &'a Block,
                continuing: &'a Block,
                break_if: Option<Handle<Expression>>,
            ) -> Flow {
                loop {
                    match self.run(body) {
                        Flow::Break => return Flow::Next,
                        Flow::Return(numbers) => return Flow::Return(numbers),
                        Flow::Next | Flow::Continue => {}
                    }
                    self.run(continuing);
                    if break_if.is_some_and(|condition| self.is_true(condition)) {
                        return Flow::Next;
                    }
                }
            }

            fn store(&mut self, pointer: Handle<Expression>, numbers: &[f32]) {
                match self.value(pointer) {
                    Value::Pointer {
                        variable: Variable::Local(local),
                        start,
                        count,
                    } => {
                        if let Some(whole) = self.locals.get_mut(&local) {
                            whole[start..start + count].copy_from_slice(numbers);
                        }
                    }
                    _ => panic!("a store outside the function's own variables"),
                }
            }

            fn is_true(&self, handle: Handle<Expression>) -> bool {
                self.number(handle) != 0.0
            }

            fn number(&self, handle: Handle<Expression>) -> f32 {
                self.numbers(handle)[0]
            }

            fn numbers(&self, handle: Handle<Expression>) -> Numbers {
                match self.value(handle) {
                    Value::Numbers(numbers) => numbers,
                    Value::Pointer { .. } => panic!("a pointer where a value belongs"),
                }
            }

            fn vec2(&self, handle: Handle<Expression>) -> Vec2 {
                Vec2::from_slice(&self.numbers(handle))
            }

            /// Constants, arguments and variables are never emitted: they have their value anywhere.
            fn value(&self, handle: Handle<Expression>) -> Value {
                match self.values.get(&handle) {
                    Some(value) => value.clone(),
                    None => self.evaluate(handle),
                }
            }

            fn inner(&self, handle: Handle<Expression>) -> &'a TypeInner {
                self.info[handle].ty.inner_with(&self.program.module.types)
            }

            fn evaluate(&self, handle: Handle<Expression>) -> Value {
                let program = self.program;
                let module = &program.module;
                Value::Numbers(match &self.function.expressions[handle] {
                    Expression::Literal(literal) => vec![number_of(literal)],
                    Expression::Constant(constant) => {
                        program.constant(module.constants[*constant].init)
                    }
                    Expression::ZeroValue(ty) => program.zeros(*ty),
                    Expression::Compose { components, .. } => components
                        .iter()
                        .flat_map(|component| self.numbers(*component))
                        .collect(),
                    Expression::Splat { size, value } => {
                        vec![self.number(*value); *size as usize]
                    }
                    Expression::Access { base, index } => {
                        return self.part(*base, self.number(*index) as usize);
                    }
                    Expression::AccessIndex { base, index } => {
                        return self.part(*base, *index as usize);
                    }
                    Expression::Swizzle {
                        size,
                        vector,
                        pattern,
                    } => {
                        let numbers = self.numbers(*vector);
                        pattern[..*size as usize]
                            .iter()
                            .map(|component| numbers[*component as usize])
                            .collect()
                    }
                    Expression::FunctionArgument(index) => {
                        return self.arguments[*index as usize].clone();
                    }
                    Expression::GlobalVariable(global) => {
                        let ty = module.global_variables[*global].ty;
                        return whole(module, Variable::Global(*global), ty);
                    }
                    Expression::LocalVariable(local) => {
                        let ty = self.function.local_variables[*local].ty;
                        return whole(module, Variable::Local(*local), ty);
                    }
                    Expression::Load { pointer } => self.load(*pointer),
                    Expression::ImageLoad {
                        coordinate,
                        array_index: Some(layer),
                        ..
                    } => {
                        let texel = self.vec2(*coordinate).as_ivec2();
                        vec![program.depth(self.number(*layer), texel)]
                    }
                    Expression::ImageSample {
                        coordinate,
                        array_index: Some(layer),
                        depth_ref: Some(depth),
                        ..
                    } => vec![program.compared_depth(
                        self.number(*layer),
                        self.vec2(*coordinate),
                        self.number(*depth),
                    )],
                    Expression::ImageQuery {
                        query: ImageQuery::Size { .. },
                        ..
                    } => vec![program.map_texels as f32; 2],
                    Expression::Unary { op, expr } => {
                        let numbers = self.numbers(*expr).into_iter();
                        match op {
                            UnaryOperator::Negate => numbers.map(|it| -it).collect(),
                            UnaryOperator::LogicalNot => numbers.map(|it| 1.0 - it).collect(),
                            UnaryOperator::BitwiseNot => panic!("operator {op:?}"),
                        }
                    }
                    Expression::Binary { op, left, right } => self.binary(*op, *left, *right),
                    Expression::Select {
                        condition,
                        accept,
                        reject,
                    } => {
                        let chosen = if self.is_true(*condition) {
                            accept
                        } else {
                            reject
                        };
                        self.numbers(*chosen)
                    }
                    Expression::Relational {
                        fun: RelationalFunction::Any,
                        argument,
                    } => {
                        let any = self.numbers(*argument).into_iter().any(|it| it != 0.0);
                        vec![truth(any)]
                    }
                    Expression::Math {
                        fun,
                        arg,
                        arg1,
                        arg2,
                        ..
                    } => {
                        let numbers = |it: Option<Handle<Expression>>| {
                            it.map_or_else(Numbers::new, |it| self.numbers(it))
                        };
                        math(*fun, &self.numbers(*arg), &numbers(*arg1), &numbers(*arg2))
                    }
                    Expression::As {
                        expr,
                        kind,
                        convert: Some(_),
                    } => self
                        .numbers(*expr)
                        .into_iter()
                        .map(|number| converted(number, *kind))
                        .collect(),
                    other => panic!("expression {other:?}"),
                })
            }

            fn part(&self, base: Handle<Expression>, index: usize) -> Value {
                let (offset, count) = part_of(&self.program.module, self.inner(base), index);
                match self.value(base) {
                    Value::Numbers(numbers) => {
                        Value::Numbers(numbers[offset..offset + count].to_vec())
                    }
                    Value::Pointer {
                        variable, start, ..
                    } => Value::Pointer {
                        variable,
                        start: start + offset,
                        count,
                    },
                }
            }

            fn load(&self, pointer: Handle<Expression>) -> Numbers {
                let Value::Pointer {
                    variable,
                    start,
                    count,
                } = self.value(pointer)
                else {
                    panic!("a load from a value");
                };
                let whole = match variable {
                    Variable::Global(global) => &self.program.globals[&global],
                    Variable::Local(local) => &self.locals[&local],
                };
                whole[start..start + count].to_vec()
            }

            fn binary(
                &self,
                op: BinaryOperator,
                left: Handle<Expression>,
                right: Handle<Expression>,
            ) -> Numbers {
                let (a, b) = (self.numbers(left), self.numbers(right));
                if let (TypeInner::Matrix { rows, .. }, TypeInner::Vector { .. }) =
                    (self.inner(left), self.inner(right))
                {
                    let rows = *rows as usize;
                    return (0..rows)
                        .map(|row| {
                            a.iter()
                                .skip(row)
                                .step_by(rows)
                                .zip(&b)
                                .map(|(a, b)| a * b)
                                .sum::<f32>()
                        })
                        .collect();
                }
                each(&[&a, &b], |it| {
                    let [a, b] = [it(0), it(1)];
                    match op {
                        BinaryOperator::Add => a + b,
                        BinaryOperator::Subtract => a - b,
                        BinaryOperator::Multiply => a * b,
                        BinaryOperator::Divide => a / b,
                        BinaryOperator::Equal => truth(a == b),
                        BinaryOperator::NotEqual => truth(a != b),
                        BinaryOperator::Less => truth(a < b),
                        BinaryOperator::LessEqual => truth(a <= b),
                        BinaryOperator::Greater => truth(a > b),
                        BinaryOperator::GreaterEqual => truth(a >= b),
                        BinaryOperator::LogicalAnd => a.min(b),
                        BinaryOperator::LogicalOr => a.max(b),
                        _ => panic!("operator {op:?}"),
                    }
                })
            }
        }

        fn whole(module: &Module, variable: Variable, ty: Handle<Type>) -> Value {
            Value::Pointer {
                variable,
                start: 0,
                count: count(module, &module.types[ty].inner),
            }
        }

        /// How many numbers a value of this type has; none for what has no size of its own.
        fn count(module: &Module, inner: &TypeInner) -> usize {
            match inner {
                TypeInner::Scalar(_) | TypeInner::Atomic(_) => 1,
                TypeInner::Vector { size, .. } => *size as usize,
                TypeInner::Matrix { columns, rows, .. } => *columns as usize * *rows as usize,
                TypeInner::Array {
                    base,
                    size: ArraySize::Constant(size),
                    ..
                } => size.get() as usize * count(module, &module.types[*base].inner),
                TypeInner::Struct { members, .. } => members
                    .iter()
                    .map(|member| count(module, &module.types[member.ty].inner))
                    .sum(),
                _ => 0,
            }
        }

        /// Where a part's numbers start among those of the whole, and how many it has.
        fn part_of(module: &Module, inner: &TypeInner, index: usize) -> (usize, usize) {
            let count_of = |ty: Handle<Type>| count(module, &module.types[ty].inner);
            match inner {
                TypeInner::Pointer { base, .. } => {
                    part_of(module, &module.types[*base].inner, index)
                }
                TypeInner::Vector { .. } | TypeInner::ValuePointer { .. } => (index, 1),
                TypeInner::Matrix { rows, .. } => (index * *rows as usize, *rows as usize),
                TypeInner::Array { base, .. } => (index * count_of(*base), count_of(*base)),
                TypeInner::Struct { members, .. } => {
                    let start = members[..index].iter().map(|it| count_of(it.ty)).sum();
                    (start, count_of(members[index].ty))
                }
                other => panic!("a part of {other:?}"),
            }
        }

        fn number_of(literal: &Literal) -> f32 {
            match literal {
                Literal::F32(number) => *number,
                Literal::U32(number) => *number as f32,
                Literal::I32(number) => *number as f32,
                Literal::Bool(is_true) => truth(*is_true),
                other => panic!("literal {other:?}"),
            }
        }

        fn truth(is_true: bool) -> f32 {
            f32::from(u8::from(is_true))
        }

        fn converted(number: f32, kind: ScalarKind) -> f32 {
            match kind {
                ScalarKind::Float => number,
                ScalarKind::Sint => number.trunc(),
                ScalarKind::Uint => number.trunc().max(0.0),
                ScalarKind::Bool => truth(number != 0.0),
                _ => panic!("a conversion to {kind:?}"),
            }
        }

        fn mix(a: f32, b: f32, share: f32) -> f32 {
            a * (1.0 - share) + b * share
        }

        /// `f` for each component of vectors of one length; a scalar among them counts for all.
        fn each(vectors: &[&[f32]], f: impl Fn(&dyn Fn(usize) -> f32) -> f32) -> Numbers {
            let length = vectors.iter().map(|vector| vector.len()).max().unwrap_or(0);
            (0..length)
                .map(|component| {
                    f(&|vector: usize| vectors[vector][component.min(vectors[vector].len() - 1)])
                })
                .collect()
        }

        fn math(fun: MathFunction, a: &[f32], b: &[f32], c: &[f32]) -> Numbers {
            let dot = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>();
            match fun {
                MathFunction::Dot => return vec![dot(a, b)],
                MathFunction::Length => return vec![dot(a, a).sqrt()],
                _ => {}
            }
            each(&[a, b, c], |it| match fun {
                MathFunction::Abs => it(0).abs(),
                MathFunction::Min => it(0).min(it(1)),
                MathFunction::Max => it(0).max(it(1)),
                MathFunction::Clamp => it(0).max(it(1)).min(it(2)),
                MathFunction::Saturate => it(0).clamp(0.0, 1.0),
                MathFunction::Ceil => it(0).ceil(),
                MathFunction::Floor => it(0).floor(),
                MathFunction::Log => it(0).ln(),
                MathFunction::Pow => it(0).powf(it(1)),
                MathFunction::Sqrt => it(0).sqrt(),
                MathFunction::Mix => mix(it(0), it(1), it(2)),
                MathFunction::SmoothStep => {
                    let share = ((it(2) - it(0)) / (it(1) - it(0))).clamp(0.0, 1.0);
                    share * share * (3.0 - 2.0 * share)
                }
                _ => panic!("function {fun:?}"),
            })
        }
    }
}
