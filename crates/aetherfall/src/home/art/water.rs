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
mod tests {
    use std::path::{Path, PathBuf};

    use bevy::{
        ecs::system::RunSystemOnce,
        pbr::MATERIAL_BIND_GROUP_INDEX,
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

    /// One frame of `delta` for the flow clock, as the Home schedule would run it.
    fn flow_seconds_after(app: &mut App, delta: Duration) -> f32 {
        let world = app.world_mut();
        world.resource_mut::<Time<Virtual>>().advance_by(delta);
        world.run_system_once(advance_flow_clock).unwrap();
        flow_uniform(world).elapsed_s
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
        let seconds = |frames: u32| (frame * frames).as_secs_f64() as f32;
        for frames in 1..=3 {
            assert_eq!(flow_seconds_after(&mut app, frame), seconds(frames));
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
                assert_eq!(flow_seconds_after(&mut app, frame), seconds(3));
            }
        }
        app.insert_resource(ReduceMotion::default());
        assert_eq!(
            flow_seconds_after(&mut app, frame),
            seconds(4),
            "the flow resumes from the held time, one frame on"
        );
    }

    #[test]
    fn flow_time_keeps_small_frame_steps_after_long_elapsed_time() {
        let mut app = flow_app();
        let long_elapsed = Duration::from_secs(1_000_000);
        let frame = Duration::from_millis(80);
        flow_seconds_after(&mut app, long_elapsed);
        for _ in 0..9 {
            flow_seconds_after(&mut app, frame);
        }
        let last = flow_seconds_after(&mut app, frame);
        assert_eq!(
            last.to_bits(),
            ((long_elapsed + 10 * frame).as_secs_f64() as f32).to_bits()
        );
    }

    #[test]
    fn flow_daylight_follows_the_table_light() {
        let mut app = flow_app();
        app.update();
        assert_eq!(flow_uniform(app.world()).daylight, 1.0);
        for daylight_pm in [150, 500, 1_000] {
            app.insert_resource(TableLight { daylight_pm });
            app.update();
            assert_eq!(
                flow_uniform(app.world()).daylight,
                daylight_fraction(daylight_pm)
            );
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
                flow.metallic,
                flow.coat,
                flow.transmission,
                flow.normal_strength,
            ),
            (0.112, 0.462, 0.13, 0.22, 0.23, 0.67)
        );
        assert_eq!((flow.elapsed_s, flow.daylight), (0.0, 1.0));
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

    /// The field names of `struct NAME { .. }` in WGSL source, in order.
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

    /// Bevy 0.20 re-exports no WGSL parser (naga sits behind wgpu, which Bevy does not
    /// re-export), so this holds the declarations the binding depends on instead of compiling.
    #[test]
    fn the_flow_shader_reads_the_uniform_the_material_sends() {
        let source = shader_source();
        let TypeInfo::Struct(uniform) = FlowUniform::type_info() else {
            panic!("FlowUniform is a struct");
        };
        assert_eq!(wgsl_fields(&source, "FlowUniform"), uniform.field_names());
        assert!(source.contains(&format!(
            "@group({MATERIAL_BIND_GROUP_INDEX}) @binding(100) var<uniform> flow: FlowUniform;"
        )));
        // Bevy's mesh vertex stage writes these locations (bevy_pbr forward_io VertexOutput).
        for input in [
            "@location(0) world_position: vec4<f32>",
            "@location(1) world_normal: vec3<f32>",
            "@location(2) uv: vec2<f32>",
            "@location(5) color: vec4<f32>",
        ] {
            assert!(source.contains(input), "{input}");
        }
        assert!(source.contains("@fragment\nfn fragment("));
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
