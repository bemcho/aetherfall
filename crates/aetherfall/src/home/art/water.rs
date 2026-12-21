//! The flowing water of a city release that has one (RC-09 v2 `water/flow.glb`).
//!
//! The release's two sheets hang from the city root at zero translation and wear one
//! `FlowMaterial`. Its shader moves the surface along the arrival time `1 - V` the export bakes
//! into the sheets, so the flow follows the canal and the falls without any per-frame mesh work.
//! The installed 51e4bd78 city declares no water: nothing here loads or spawns for it, and its
//! static canal part stays as it is. The sheets take no collision and no picking.
//!
//! The values come from the release's `water/water.json` contract.

use std::time::Duration;

use bevy::{
    asset::AssetApp,
    pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin, PbrPlugin},
    prelude::*,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::ShaderRef,
    world_serialization::WorldAsset,
};
use gt_settings::{ReduceMotion, settings_closed};

use super::city::{CityRoot, NewCity};
use crate::{
    AetherfallPlugin, AppState,
    home::{TableLight, light::daylight_fraction},
    pause::pause_closed,
};

const SHADER_PATH: &str = "shaders/city_flow.wgsl";

/// `phase_s = (1 - V) - elapsed_seconds * speed_factor`: the contract's speed factors.
const MAIN_SPEED: f32 = 1.0;
const SMALL_CHOP_SPEED: f32 = 0.81;
const BUBBLES_SPEED: f32 = 0.993;

/// The contract's noise layers: scale, along-stream stretch, speed factor and distortion.
const STREAM: Vec4 = Vec4::new(0.36, 2.95, MAIN_SPEED, 0.41);
const CHOP: Vec4 = Vec4::new(1.26, 10.45, SMALL_CHOP_SPEED, 0.26);
const LACE: Vec4 = Vec4::new(1.02, 1.88, MAIN_SPEED, 0.7);
const SILK: Vec4 = Vec4::new(2.3, 0.74, MAIN_SPEED, 0.19);
const CURL: Vec4 = Vec4::new(0.28, 0.53, MAIN_SPEED, 0.43);
const BUBBLES: Vec4 = Vec4::new(4.1, 14.2, BUBBLES_SPEED, 0.23);

/// The contract's surface: clear water at the low roughness, foam at the high one.
const ROUGHNESS_CLEAR: f32 = 0.112;
const ROUGHNESS_FOAM: f32 = 0.462;
const COAT: f32 = 0.22;
const COAT_ROUGHNESS: f32 = 0.09;
const METALLIC: f32 = 0.13;
const TRANSMISSION: f32 = 0.23;
const NORMAL_STRENGTH: f32 = 0.67;
const WATER_IOR: f32 = 1.333;
/// Deep canal water, the base colour under the shader's own body colour.
const DEEP_WATER: Color = Color::srgb(0.05, 0.16, 0.18);

/// The city's flowing water material: Bevy's standard surface values with the flow on top.
pub(in crate::home) type FlowMaterial = ExtendedMaterial<StandardMaterial, FlowExtension>;

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub(in crate::home) struct FlowExtension {
    #[uniform(100)]
    flow: FlowUniform,
}

/// What `city_flow.wgsl` reads, in its field order.
#[derive(Clone, Copy, Debug, PartialEq, ShaderType, Reflect)]
struct FlowUniform {
    /// Seconds of flow so far. Held while Reduce Motion is on.
    elapsed_s: f32,
    /// Night (`NIGHT_PM / DAY_PM`) to full daylight (1), as the Table's light says.
    daylight: f32,
    roughness_clear: f32,
    roughness_foam: f32,
    metallic: f32,
    coat: f32,
    transmission: f32,
    normal_strength: f32,
    /// Stream, chop, lace, silk, curl and bubbles.
    noise: [Vec4; 6],
}

impl MaterialExtension for FlowExtension {
    fn fragment_shader() -> ShaderRef {
        SHADER_PATH.into()
    }

    /// Light passes through water: a sheet's shadow would darken its own canal bed.
    fn enable_shadows() -> bool {
        false
    }
}

/// The water of the checked release: its scene, its one material and its flow time.
#[derive(Resource)]
pub(super) struct CityFlow {
    scene: Handle<WorldAsset>,
    material: Handle<FlowMaterial>,
    elapsed: Duration,
}

/// The flowing water's scene root, a child of the city root.
#[derive(Component)]
pub(super) struct FlowWater;

impl AetherfallPlugin {
    pub(crate) fn add_city_flow(app: &mut App) {
        if app.is_plugin_added::<PbrPlugin>() {
            app.add_plugins(MaterialPlugin::<FlowMaterial>::default());
        } else {
            app.init_asset::<FlowMaterial>();
        }
        app.add_systems(
            Update,
            (
                request_flow.run_if(flow_wanted),
                (spawn_flow, bind_flow_sheets, sync_flow_daylight)
                    .chain()
                    .run_if(resource_exists::<CityFlow>),
            )
                .chain(),
        )
        .add_systems(
            Update,
            advance_flow_clock
                .run_if(resource_exists::<CityFlow>)
                .run_if(in_state(AppState::Home))
                .run_if(pause_closed)
                .run_if(settings_closed()),
        );
    }
}

fn flow_material() -> FlowMaterial {
    ExtendedMaterial {
        base: StandardMaterial {
            base_color: DEEP_WATER,
            perceptual_roughness: ROUGHNESS_CLEAR,
            metallic: METALLIC,
            clearcoat: COAT,
            clearcoat_perceptual_roughness: COAT_ROUGHNESS,
            // The shader lights the body from `transmission` itself. A base transmission would
            // move the sheets into Bevy's transmissive pass, whose texture the shader never reads.
            specular_transmission: 0.0,
            ior: WATER_IOR,
            ..default()
        },
        extension: FlowExtension {
            flow: FlowUniform {
                elapsed_s: 0.0,
                daylight: 1.0,
                roughness_clear: ROUGHNESS_CLEAR,
                roughness_foam: ROUGHNESS_FOAM,
                metallic: METALLIC,
                coat: COAT,
                transmission: TRANSMISSION,
                normal_strength: NORMAL_STRENGTH,
                noise: [STREAM, CHOP, LACE, SILK, CURL, BUBBLES],
            },
        },
    }
}

/// Only a release that declares water, once its files passed the check, asks for the flow.
fn flow_wanted(city: Option<Res<NewCity>>, flow: Option<Res<CityFlow>>) -> bool {
    flow.is_none() && city.is_some_and(|city| city.flow_scene().is_some())
}

fn request_flow(
    mut commands: Commands,
    city: Res<NewCity>,
    server: Res<AssetServer>,
    mut materials: ResMut<Assets<FlowMaterial>>,
) {
    let Some(scene) = city.flow_scene() else {
        return;
    };
    commands.insert_resource(CityFlow {
        scene: server.load(scene),
        material: materials.add(flow_material()),
        elapsed: Duration::ZERO,
    });
}

/// One instance at zero translation under the city root, shown and hidden with the city.
fn spawn_flow(
    mut commands: Commands,
    flow: Res<CityFlow>,
    roots: Query<Entity, With<CityRoot>>,
    spawned: Query<(), With<FlowWater>>,
) {
    if !spawned.is_empty() {
        return;
    }
    if let Ok(root) = roots.single() {
        commands.spawn((
            ChildOf(root),
            FlowWater,
            WorldAssetRoot(flow.scene.clone()),
            Transform::IDENTITY,
        ));
    }
}

/// The export carries no material, so each sheet arrives with the default standard one.
fn bind_flow_sheets(
    mut commands: Commands,
    flow: Res<CityFlow>,
    roots: Query<Entity, With<FlowWater>>,
    children: Query<&Children>,
    unbound: Query<(), (With<Mesh3d>, Without<MeshMaterial3d<FlowMaterial>>)>,
) {
    for root in &roots {
        for sheet in children.iter_descendants(root) {
            if unbound.contains(sheet) {
                commands
                    .entity(sheet)
                    .remove::<MeshMaterial3d<StandardMaterial>>()
                    .insert(MeshMaterial3d(flow.material.clone()));
            }
        }
    }
}

/// The flow time accumulates frame steps as a `Duration`, so a step stays exact after hours.
/// It holds while Reduce Motion is on and resumes from the held time.
fn advance_flow_clock(
    time: Res<Time<Virtual>>,
    reduced: Option<Res<ReduceMotion>>,
    mut flow: ResMut<CityFlow>,
    mut materials: ResMut<Assets<FlowMaterial>>,
) {
    let delta = time.delta();
    if delta.is_zero() || reduced.is_some_and(|reduced| reduced.on()) {
        return;
    }
    flow.elapsed += delta;
    if let Some(mut material) = materials.get_mut(&flow.material) {
        material.extension.flow.elapsed_s = flow.elapsed.as_secs_f64() as f32;
    }
}

fn sync_flow_daylight(
    light: Option<Res<TableLight>>,
    flow: Res<CityFlow>,
    mut materials: ResMut<Assets<FlowMaterial>>,
) {
    let Some(light) = light else { return };
    let daylight = daylight_fraction(light.daylight_pm);
    // Read first: `get_mut` alone marks the material changed and prepares it again.
    let stale = materials
        .get(&flow.material)
        .is_some_and(|material| material.extension.flow.daylight != daylight);
    if stale && let Some(mut material) = materials.get_mut(&flow.material) {
        material.extension.flow.daylight = daylight;
    }
}

#[cfg(test)]
impl CityFlow {
    /// The water of a release whose flow scene is `scene`, as `request_flow` would ask for it, for
    /// the city's warm-up tests.
    pub(super) fn of_scene(
        scene: Handle<WorldAsset>,
        materials: &mut Assets<FlowMaterial>,
    ) -> Self {
        Self {
            scene,
            material: materials.add(flow_material()),
            elapsed: Duration::ZERO,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use bevy::{
        ecs::system::RunSystemOnce,
        picking::Pickable,
        reflect::{TypeInfo, Typed},
    };
    use serde_json::Value;

    use super::*;

    /// Headless Home pieces the flow needs, wired by the plugin's own `add_city_flow`, with the
    /// checked release's flow already requested.
    fn flow_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()));
        AetherfallPlugin::add_city_flow(&mut app);
        let material = app
            .world_mut()
            .resource_mut::<Assets<FlowMaterial>>()
            .add(flow_material());
        app.insert_resource(CityFlow {
            scene: Handle::default(),
            material,
            elapsed: Duration::ZERO,
        });
        app
    }

    fn flow_uniform(world: &World) -> FlowUniform {
        let flow = world.resource::<CityFlow>();
        world
            .resource::<Assets<FlowMaterial>>()
            .get(&flow.material)
            .expect("the flow material stays")
            .extension
            .flow
    }

    /// One frame of `delta` for the flow clock, as the Home schedule would run it: the layer
    /// offsets the shader then gets.
    fn offsets_after(app: &mut App, delta: Duration) -> [Vec4; 2] {
        let world = app.world_mut();
        world.resource_mut::<Time<Virtual>>().advance_by(delta);
        world.run_system_once(advance_flow_clock).unwrap();
        flow_uniform(world).offsets
    }

    /// The six layer offsets in the contract's order: stream, chop, lace, silk, curl, bubbles.
    fn per_layer([first, second]: [Vec4; 2]) -> [f32; 6] {
        [first.x, first.y, first.z, first.w, second.x, second.y]
    }

    #[test]
    fn both_flow_sheets_get_the_flow_material_and_nothing_to_pick_or_collide() {
        let mut app = flow_app();
        let world = app.world_mut();
        let material = world.resource::<CityFlow>().material.id();
        let standard = Handle::<StandardMaterial>::default();
        let root = world.spawn(FlowWater).id();
        // glTF wraps each mesh in its node.
        let node = world.spawn(ChildOf(root)).id();
        let sheets = ["RC22 | West", "RC22 | East"].map(|name| {
            world
                .spawn((
                    ChildOf(node),
                    Name::new(name),
                    Mesh3d::default(),
                    MeshMaterial3d(standard.clone()),
                ))
                .id()
        });
        let elsewhere = world
            .spawn((Mesh3d::default(), MeshMaterial3d(standard.clone())))
            .id();
        app.update();

        for sheet in sheets {
            let sheet = app.world().entity(sheet);
            assert_eq!(
                sheet
                    .get::<MeshMaterial3d<FlowMaterial>>()
                    .map(|m| m.0.id()),
                Some(material),
                "{:?}",
                sheet.get::<Name>()
            );
            assert!(!sheet.contains::<MeshMaterial3d<StandardMaterial>>());
            assert!(!sheet.contains::<Pickable>(), "the water takes no clicks");
        }
        let elsewhere = app.world().entity(elsewhere);
        assert!(elsewhere.contains::<MeshMaterial3d<StandardMaterial>>());
        assert!(!elsewhere.contains::<MeshMaterial3d<FlowMaterial>>());
    }

    #[test]
    fn flow_time_runs_with_frames_holds_under_reduce_motion_and_resumes_without_a_jump() {
        let mut app = flow_app();
        let frame = Duration::from_millis(50);
        for frames in 1..=3 {
            assert_eq!(
                offsets_after(&mut app, frame),
                layer_offsets(frame * frames)
            );
        }
        for preference in [
            ReduceMotion {
                setting: true,
                ..default()
            },
            ReduceMotion {
                forced: true,
                ..default()
            },
        ] {
            app.insert_resource(preference);
            for _ in 0..4 {
                assert_eq!(offsets_after(&mut app, frame), layer_offsets(frame * 3));
            }
        }
        app.insert_resource(ReduceMotion::default());
        assert_eq!(
            offsets_after(&mut app, frame),
            layer_offsets(frame * 4),
            "the flow resumes from the held time, one frame on"
        );
    }

    #[test]
    fn each_layer_offset_stays_within_one_period_and_moves_one_frame_on_after_a_million_seconds() {
        let mut app = flow_app();
        let period = NOISE_PERIOD_CELLS as f32;
        let frame = Duration::from_millis(16);
        let mut before = per_layer(offsets_after(&mut app, Duration::from_secs(1_000_000)));
        for _ in 0..10 {
            let after = per_layer(offsets_after(&mut app, frame));
            for (layer, row) in LAYERS.iter().enumerate() {
                assert!(
                    (0.0..period).contains(&after[layer]),
                    "layer {layer}: {} is outside one period",
                    after[layer]
                );
                let moved = (after[layer] - before[layer]).rem_euclid(period);
                let expected = frame.as_secs_f32() * row.x * row.y * row.z;
                assert!(
                    (moved - expected).abs() < 1e-3,
                    "layer {layer} moved {moved} cells in a frame, not {expected}"
                );
            }
            before = after;
        }
    }

    #[test]
    fn the_flow_material_carries_the_water_contract() {
        let material = flow_material();
        let base = &material.base;
        assert_eq!(
            (
                base.perceptual_roughness,
                base.metallic,
                base.clearcoat,
                base.clearcoat_perceptual_roughness,
                base.ior,
            ),
            (0.112, 0.13, 0.22, 0.09, 1.333)
        );
        assert_eq!(
            base.specular_transmission, 0.0,
            "no transmissive pass for a shader that does not read it"
        );
        let flow = material.extension.flow;
        assert_eq!(
            (
                flow.roughness_clear,
                flow.roughness_foam,
                flow.transmission,
                flow.normal_strength,
            ),
            (0.112, 0.462, 0.23, 0.67)
        );
        assert_eq!(flow.offsets, [Vec4::ZERO; 2], "the flow starts at rest");
        assert_eq!(
            flow.noise,
            [
                Vec4::new(0.36, 2.95, 1.0, 0.41),
                Vec4::new(1.26, 10.45, 0.81, 0.26),
                Vec4::new(1.02, 1.88, 1.0, 0.7),
                Vec4::new(2.3, 0.74, 1.0, 0.19),
                Vec4::new(0.28, 0.53, 1.0, 0.43),
                Vec4::new(4.1, 14.2, 0.993, 0.23),
            ],
            "stream, chop, lace, silk, curl and bubbles move at the main, small chop and bubbles \
             speed factors"
        );
        assert!(!FlowExtension::enable_shadows());
    }

    fn shader_source() -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets")
            .join(SHADER_PATH);
        std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
    }

    /// The field names of `struct NAME { .. }` in the shader source, in order.
    fn wgsl_fields<'a>(source: &'a str, name: &str) -> Vec<&'a str> {
        let (_, rest) = source
            .split_once(&format!("struct {name} {{"))
            .unwrap_or_else(|| panic!("no struct {name}"));
        let (body, _) = rest.split_once('}').expect("the struct closes");
        body.lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with("//"))
            .map(|line| line.split_once(':').expect("a typed field").0.trim())
            .collect()
    }

    #[test]
    fn the_flow_shader_reads_the_uniform_the_material_sends() {
        let source = shader_source();
        let TypeInfo::Struct(uniform) = FlowUniform::type_info() else {
            panic!("FlowUniform is a struct");
        };
        assert_eq!(wgsl_fields(&source, "FlowUniform"), uniform.field_names());
        assert!(source.contains(
            "@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> flow: FlowUniform;"
        ));
        assert!(
            source.contains(&format!("const NOISE_PERIOD: i32 = {NOISE_PERIOD_CELLS};")),
            "the shader's noise repeats where the game wraps the layer offsets"
        );
    }

    /// The flow shader compiled offline the way Bevy's shader cache compiles a `.wesl` asset:
    /// WESL imports and conditional translation, the pipeline's shader defs as feature flags and
    /// a virtual `constants` module, then validated by naga. A copy of gt_terrain's
    /// `tests/ground_shader.rs` (the template has no shared harness). It proves that the shader
    /// builds against Bevy's own modules, not that it looks right or that the GPU accepts it.
    mod shader_check {
        use std::{borrow::Cow, env, fs, path::PathBuf};

        use wesl::{
            CompileOptions, Resolver,
            error::ResolveError,
            syntax::{ModulePath, PathOrigin},
        };

        use super::{super::SHADER_PATH, shader_source};

        /// The Bevy whose shaders are imported: the workspace's, as
        /// `the_imported_bevy_is_the_locked_one` holds it to be.
        const BEVY: &str = "0.20.1";

        /// The shader defs of Bevy's forward main pass for a flow sheet: positions, normals, UVs
        /// and COLOR_0 without tangents, a perspective camera and the material's clear coat.
        const SHEET_PASS: &[&str] = &[
            "VERTEX_POSITIONS",
            "VERTEX_NORMALS",
            "VERTEX_UVS",
            "VERTEX_UVS_A",
            "VERTEX_COLORS",
            "VERTEX_OUTPUT_INSTANCE_INDEX",
            "VIEW_PROJECTION_PERSPECTIVE",
            "SHADOW_FILTER_METHOD_GAUSSIAN",
            "STANDARD_MATERIAL_CLEARCOAT",
        ];

        /// A camera without HDR, which tonemaps in the shader.
        const PLAIN_VIEW: &[&str] = &["TONEMAP_IN_SHADER"];

        /// The Rock City look (`home/art/look.rs`): HDR for the bloom, depth and normal
        /// prepasses for the SSAO without MSAA, the generated environment light and the fog.
        const CITY_LOOK: &[&str] = &[
            "DEPTH_PREPASS",
            "NORMAL_PREPASS",
            "LOAD_PREPASS_NORMALS",
            "SCREEN_SPACE_AMBIENT_OCCLUSION",
            "ENVIRONMENT_MAP",
            "MULTIPLE_LIGHT_PROBES_IN_ARRAY",
            "DISTANCE_FOG",
        ];

        /// The shader defs that have a value, as gt_terrain sets them.
        const VALUES: &[(&str, u32)] = &[
            ("MATERIAL_BIND_GROUP", 3),
            ("VIEW_BIND_GROUP", 0),
            ("MAX_DIRECTIONAL_LIGHTS", 10),
            ("MAX_CASCADES_PER_LIGHT", 4),
            ("MAX_RECT_LIGHTS", 4),
            ("PER_OBJECT_BUFFER_BATCH_SIZE", 64),
            ("TONEMAPPING_LUT_TEXTURE_BINDING_INDEX", 18),
            ("TONEMAPPING_LUT_SAMPLER_BINDING_INDEX", 19),
        ];

        /// Finds the flow shader, Bevy's modules and the `constants` module.
        struct Modules<'a> {
            root: ModulePath,
            shader: &'a str,
            constants: String,
        }

        impl Resolver for Modules<'_> {
            /// Bevy's rule: the package `bevy_pbr/bevy_render` is `bevy_render`.
            fn canonical_path(&self, path: &ModulePath) -> ModulePath {
                match &path.origin {
                    PathOrigin::Package(name) if name.contains('/') => ModulePath {
                        origin: PathOrigin::Package(name.rsplit('/').next().unwrap_or(name).into()),
                        components: path.components.clone(),
                    },
                    _ => path.clone(),
                }
            }

            fn resolve_source(&self, path: &ModulePath) -> Result<Cow<'_, str>, ResolveError> {
                let path = &self.canonical_path(path);
                let missing = |why: String| ResolveError::ModuleNotFound(path.clone(), why);
                if *path == self.root {
                    return Ok(Cow::Borrowed(self.shader));
                }
                let PathOrigin::Package(package) = &path.origin else {
                    return Err(missing("not the flow shader nor a package".into()));
                };
                if package == "constants" {
                    return Ok(Cow::Borrowed(&self.constants));
                }
                // `bevy_pbr::render::forward_io` is `src/render/forward_io.wesl`.
                let mut file = registry_source(package).map_err(missing)?;
                file.extend(&path.components);
                file.set_extension("wesl");
                fs::read_to_string(&file)
                    .map(Cow::Owned)
                    .map_err(|error| missing(format!("{}: {error}", file.display())))
            }
        }

        /// The `src` folder of a Bevy crate in the cargo registry.
        fn registry_source(package: &str) -> Result<PathBuf, String> {
            let cargo_home = env::var_os("CARGO_HOME")
                .map(PathBuf::from)
                .or_else(|| env::home_dir().map(|home| home.join(".cargo")))
                .ok_or("no cargo home")?;
            let registries = cargo_home.join("registry/src");
            fs::read_dir(&registries)
                .map_err(|error| format!("{}: {error}", registries.display()))?
                .flatten()
                .map(|registry| registry.path().join(format!("{package}-{BEVY}/src")))
                .find(|source| source.is_dir())
                .ok_or_else(|| format!("{package} {BEVY} is not in {}", registries.display()))
        }

        /// The module path Bevy gives a `.wesl` asset: its asset path without the extension.
        fn asset_module() -> ModulePath {
            let (stem, _) = SHADER_PATH.rsplit_once('.').expect("an extension");
            ModulePath {
                origin: PathOrigin::Absolute,
                components: stem.split('/').map(str::to_owned).collect(),
            }
        }

        /// Compiles `shader` for the sheet pass under `view`, validates it and returns the WGSL.
        fn check(shader: &str, view: &[&str]) -> Result<String, String> {
            let mut options = CompileOptions {
                imports: true,
                condcomp: true,
                visibility: false,
                ..Default::default()
            };
            let names = VALUES.iter().map(|(name, _)| name);
            for flag in SHEET_PASS.iter().chain(view).chain(names) {
                options.features.flags.insert((*flag).into(), true.into());
            }
            let modules = Modules {
                root: asset_module(),
                shader,
                constants: VALUES
                    .iter()
                    .map(|(name, value)| format!("const {name} = {value};\n"))
                    .collect(),
            };

            let wgsl = wesl::compile(&modules.root, &options, &modules)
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

        /// The compiled shader lights the water with Bevy's PBR functions. Unused declarations
        /// are stripped, so a function that is in the output is called.
        fn assert_on_the_lighting_path(view: &[&str]) {
            let wgsl = check(&shader_source(), view).unwrap_or_else(|error| panic!("{error}"));
            for function in ["apply_pbr_lighting", "main_pass_post_lighting_processing"] {
                assert!(wgsl.contains(function), "the water skips {function}");
            }
        }

        /// The registry keeps old versions, so after an upgrade a stale [`BEVY`] would go on
        /// checking the shader against the old modules.
        #[test]
        fn the_imported_bevy_is_the_locked_one() {
            let lock = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock");
            let lock = fs::read_to_string(lock).expect("the workspace's Cargo.lock");
            let mut lines = lock.lines();
            let mut locked = Vec::new();
            while let Some(line) = lines.next() {
                if line == r#"name = "bevy_pbr""# {
                    locked.extend(lines.next());
                }
            }
            assert_eq!(locked, [format!(r#"version = "{BEVY}""#)]);
        }

        #[test]
        fn the_flow_shader_is_a_wesl_asset() {
            assert!(
                SHADER_PATH.ends_with(".wesl"),
                "Bevy resolves imports only in a .wesl shader"
            );
        }

        #[test]
        fn the_flow_shader_compiles_on_the_lighting_path_for_a_plain_camera() {
            assert_on_the_lighting_path(PLAIN_VIEW);
        }

        #[test]
        fn the_flow_shader_compiles_on_the_lighting_path_under_the_city_look() {
            assert_on_the_lighting_path(CITY_LOOK);
        }

        #[test]
        fn a_broken_flow_shader_fails_the_check() {
            let shader = shader_source();
            // The import and its use, so that the module asks for something Bevy lacks.
            let broken = shader.replace("apply_pbr_lighting", "apply_no_lighting");
            assert_ne!(broken, shader, "the import to rename is gone");

            let error = check(&broken, CITY_LOOK).expect_err("a renamed import");

            assert!(error.contains("apply_no_lighting"), "{error}");
        }
    }

    /// The private RC-09 v2 water, as the staged release holds it.
    const RC09_V2_FLOW_BYTES: u64 = 3_572_996;

    fn glb_json(glb: &[u8]) -> Value {
        assert_eq!(&glb[..4], b"glTF");
        let length = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        assert_eq!(&glb[16..20], b"JSON");
        serde_json::from_slice(&glb[20..20 + length]).unwrap()
    }

    #[test]
    #[ignore = "requires --skip flow-glb=<private RC-09 v2 water/flow.glb>"]
    fn private_rc09_flow_sheets_carry_the_shader_inputs() {
        let path = std::env::args()
            .find_map(|arg| arg.strip_prefix("flow-glb=").map(PathBuf::from))
            .expect("pass --skip flow-glb=<private RC-09 v2 water/flow.glb>");
        let glb = std::fs::read(path).unwrap();
        assert_eq!(glb.len() as u64, RC09_V2_FLOW_BYTES);
        let json = glb_json(&glb);
        let meshes = json["meshes"].as_array().expect("meshes");
        let names: Vec<_> = meshes.iter().map(|mesh| mesh["name"].as_str()).collect();
        assert_eq!(names, [Some("RC22 | West"), Some("RC22 | East")]);
        for mesh in meshes {
            for primitive in mesh["primitives"].as_array().unwrap() {
                let attributes = primitive["attributes"].as_object().unwrap();
                for needed in ["POSITION", "NORMAL", "TEXCOORD_0", "COLOR_0"] {
                    assert!(
                        attributes.contains_key(needed),
                        "{needed} in {}",
                        mesh["name"]
                    );
                }
                assert!(
                    primitive.get("material").is_none(),
                    "the flow material is the game's"
                );
            }
        }
        assert_eq!(json["nodes"].as_array().unwrap().len(), 2);
    }
}
