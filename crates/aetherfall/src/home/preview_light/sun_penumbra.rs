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
//! - **What the plants say.** `garden_motion.wesl` tells here how much sun a tree's own crown lets
//!   through, how a leaf is turned and how wide the edge of a shadow on it is. The functions for it
//!   must be there: a text we do not know gets ones that do nothing.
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
pub(super) const PENUMBRA: &str = include_str!("sun_penumbra.wesl");
/// What the plants' shader calls, for an engine's text without the penumbra.
const DEAF_TO_THE_PLANTS: &str = "fn set_plant_own_shade(shade: f32) {}\n\
    fn set_plant_normals(lit: vec3<f32>, surface: vec3<f32>) {}\n\
    fn set_leaf_shadow_softness(softness: f32) {}\n";

/// How far before a cascade's part of the view its depth starts: the city's highest tower throws
/// its shadow less far along the sun's rays.
const SUNWARD_STRETCH_M: f32 = 400.0;
/// How far behind it the depth ends: the first cascade's points lie less far behind the second's.
const LEEWARD_STRETCH_M: f32 = 150.0;

/// Why Bevy's shadow shader keeps its own edges.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::home) enum EngineShaderError {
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

/// Bevy's shadow shader, until its text is changed or given up.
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
    let text = match with_the_penumbra(shader.source.as_str()) {
        Ok(text) => {
            commands.insert_resource(PenumbraInPlace);
            info!("Home sun shadows: edges as wide as the sun makes them");
            text
        }
        Err(unknown) => {
            error!("{unknown}");
            without_own_shade(shader.source.as_str())
        }
    };
    if let Some(mut shader) = shaders.get_mut(&engine.0) {
        shader.source = Source::Wesl(text.into());
    }
    commands.remove_resource::<EngineShadows>();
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

/// The engine's shadow shader as it is, for plants that then have no shade of their
/// own and ask twice for each leaf.
pub(in crate::home) fn without_own_shade(engine: &str) -> String {
    format!("{engine}\n{DEAF_TO_THE_PLANTS}")
}

/// The engine's shadow shader with our filter in the place of its own.
pub(in crate::home) fn with_the_penumbra(engine: &str) -> Result<String, EngineShaderError> {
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
pub(super) fn is_todays_sun(cascades: &CascadeShadowConfig) -> bool {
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
    fn a_text_we_do_not_know_only_gets_what_the_plants_call() {
        let mut world = World::new();
        let mut shaders = Assets::<Shader>::default();
        let unknown = shaders.add(Shader::from_wesl("const NEW: u32 = 1u;", ENGINE_PATH));
        world.insert_resource(shaders);
        world.insert_resource(EngineShadows(unknown.clone()));

        world.run_system_once(put_the_penumbra_in_place).unwrap();

        let shader = world.resource::<Assets<Shader>>().get(&unknown).unwrap();
        assert_eq!(
            shader.source.as_str(),
            format!("const NEW: u32 = 1u;\n{DEAF_TO_THE_PLANTS}")
        );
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

    /// What the main pass adds to `FLAGS` for a material that lets light through, as the leaves do.
    const LEAF: &[&str] = &["STANDARD_MATERIAL_DIFFUSE_TRANSMISSION"];

    /// Bevy's lit fragment shader as its shader cache builds it from the loaded assets for a
    /// material with these flags too, checked by naga.
    fn lit_fragment(world: &World, material: &[&str]) -> Result<String, String> {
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
        for flag in FLAGS.iter().chain(material).chain(values) {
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
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .map_err(|error| format!("naga: {}", error.emit_to_string(&wgsl)))?;
        Ok(wgsl)
    }

    #[test]
    fn a_leaf_takes_the_narrow_edge_unless_the_soft_one_is_chosen() {
        let choice = "if (leaf_shadow_softness < 0.5) {
            sun_on_the_leaf[place] = sample_cascade_at_fixed_width(
                light_id, cascade_index, frag_position, sunny_side, frag_coord_xy);
        } else {
            sun_on_the_leaf[place] = sample_soft_cascade(";
        assert!(PENUMBRA.contains(choice));
    }

    /// The twin of the shader's function of this name.
    fn is_turned_from_the_sun(lit: Vec3, surface: Vec3, asked_with: Vec3, to_sun: Vec3) -> bool {
        surface.dot(asked_with).signum() * lit.dot(to_sun) < 0.0
    }

    /// Bevy lights a surface by its normal and the light through it by that normal turned round.
    #[test]
    fn the_side_of_a_leaf_that_counts_as_turned_is_just_the_one_without_sun() {
        let rule = "return side * dot(plant_lit_normal, to_sun) < 0.0;";
        assert!(PENUMBRA.contains(rule), "the twin follows another rule");
        let asked_with = "select(surface_normal, -surface_normal, turned)";
        assert!(
            PENUMBRA.contains(asked_with),
            "the map is asked for another side"
        );
        let to_sun = Vec3::new(-3.0, 5.0, 2.0).normalize();
        let normals = [
            Vec3::X,
            Vec3::Y,
            Vec3::Z,
            Vec3::new(1.0, 2.0, -3.0).normalize(),
        ];
        for surface in normals.into_iter().flat_map(|normal| [normal, -normal]) {
            // A normal map bends the light's normal, up to past the surface's edge.
            for bent in [Vec3::ZERO, Vec3::new(0.3, -0.2, 0.4), to_sun, -to_sun] {
                let lit = (surface + 1.2 * bent).normalize();
                for (asked_with, lit_side) in [(surface, lit), (-surface, -lit)] {
                    let sun = lit_side.dot(to_sun);
                    let turned = is_turned_from_the_sun(lit, surface, asked_with, to_sun);
                    assert_eq!(turned, sun < 0.0, "{surface} bent to {lit}: {sun}");
                }
            }
        }
    }

    /// It proves that the text builds within Bevy's own shader, not how the edges look.
    #[test]
    fn bevys_lit_shader_builds_with_the_penumbra() {
        let mut app = engine_app();

        for (material, is_leaf) in [(&[] as &[&str], false), (LEAF, true)] {
            let wgsl = run_until(&mut app, |world| lit_fragment(world, material));

            for function in [
                "sample_cascade_at_fixed_width",
                "far_thrower_in_sight",
                "light_over_disc",
                "light_past_near_throwers",
            ] {
                assert!(wgsl.contains(function), "no {function} for {material:?}");
            }
            assert_eq!(
                wgsl.contains("LEAF_ENGINE_EDGE_M"),
                is_leaf,
                "only a leaf goes over to Bevy's edge with the distance: {material:?}"
            );
        }
    }

    /// The number the shader gives this constant.
    fn in_the_shader(name: &str) -> f32 {
        let line = PENUMBRA
            .lines()
            .find(|line| line.starts_with(&format!("const {name}:")))
            .unwrap_or_else(|| panic!("no {name} in the shader"));
        let value = line.rsplit("= ").next().unwrap();
        value.trim_end_matches(['u', ';']).parse().unwrap()
    }

    /// The looks of `far_thrower_in_sight`, for looks that go 1 m aside at the farthest.
    fn looks_of_the_rings() -> Vec<Vec2> {
        let turn = std::f32::consts::TAU / in_the_shader("RING_LOOKS");
        for (name, angle) in [("TURN_IN_RING", turn), ("HALF_TURN_IN_RING", 0.5 * turn)] {
            let (sine, cosine) = f64::from(angle).sin_cos();
            let columns = format!("({cosine:.7}, {sine:.7}, -{sine:.7}, {cosine:.7});");
            assert!(
                PENUMBRA.contains(&format!("const {name}: mat2x2<f32> = mat2x2<f32>{columns}")),
                "{name} {columns}"
            );
        }
        (0..in_the_shader("RING_LOOKS") as u16)
            .flat_map(|look| {
                let angle = f32::from(look) * turn;
                [
                    Vec2::from_angle(angle),
                    0.5 * Vec2::from_angle(angle + 0.5 * turn),
                ]
            })
            .collect()
    }

    #[test]
    fn the_rings_see_every_wall_whose_edge_reaches_the_point() {
        let looks = looks_of_the_rings();
        let farthest_edge = 1.0 / in_the_shader("LOOK_ASIDE");
        for direction in 0..3_600_u16 {
            let toward_the_wall = Vec2::from_angle(f32::from(direction).to_radians() / 10.0);
            assert!(
                looks
                    .iter()
                    .any(|look| look.dot(toward_the_wall) >= farthest_edge),
                "a wall {farthest_edge} m aside at {} degrees",
                f32::from(direction) / 10.0
            );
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
}
