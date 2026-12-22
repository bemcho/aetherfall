//! The city's weathered stone, a prototype that is off unless a playtest turns it on: soft, darker
//! and duller patches, tens of metres wide, across buildings and streets, so that the tiling maps
//! stop reading as one tile stamped over the city (`city_stone.wesl`).
//!
//! A mesh of the city arrives with the glTF loader's `StandardMaterial`. While the detail is on,
//! a mesh whose colour map is one of the release's shared stone maps takes the one `StoneMaterial`
//! of that source instead, so meshes that shared a material still share one. The patches only
//! darken and dull. While the detail is off (`SurfaceDetail::Classic`) no mesh wears it and none is
//! made, so the city is drawn as it is without this module.
//!
//! A stone shader that cannot be built puts every mesh back on its plain material and logs one
//! warning: unlike the water, the stone is not worth failing the city for.

use std::{collections::BTreeMap, path::Path};

use bevy::{
    asset::{AssetApp, AssetEventSystems, AssetPath, LoadState},
    diagnostic::FrameCount,
    ecs::system::SystemParam,
    mesh::MeshVertexBufferLayoutRef,
    pbr::{
        ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
        MaterialPlugin, PbrPlugin,
    },
    prelude::*,
    render::render_resource::{
        AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
    },
    shader::{Shader, ShaderRef},
};
use gt_gpu::{PipelineBacklog, WarmUp, WarmUpRules};
use gt_settings::settings_closed;
use gt_surface::{SurfaceDetail, SurfaceKey, SurfacePlugin};

use super::{ShaderReport, ShaderWatch, WatchedShader, add_shader_watch};
use crate::{AetherfallPlugin, AppState, args::Flags, pause::pause_closed};

const SHADER_PATH: &str = "shaders/city_stone.wesl";

/// With `--agent-playtest`, turns the weathered stone off and on.
const STONE_KEY: KeyCode = KeyCode::Numpad1;
/// With `--agent-playtest` and the stone on, drops and restores the noise's fade by pixel width:
/// the control a shimmer comparison needs.
const UNFILTERED_KEY: KeyCode = KeyCode::Numpad2;

/// The folders of shared maps, each in its own asset source: the city's (`modules/maps.json`) and
/// that of the gardens' replacements for city modules.
const MAP_FOLDERS: [&str; 2] = ["modules/maps", "replacements/maps"];
/// The colour map of a family is `<family>` and one of these.
const COLOUR_MAP_ENDS: [&str; 2] = ["-colour.png", "-colour.ktx2"];
/// The map families that are stone, paving or roof.
const STONE_FAMILIES: [&str; 8] = [
    "ashlar",
    "worn-ashlar",
    "flags",
    "coping",
    "worn-coping",
    "rift",
    "basalt",
    "roof",
];

/// The one overall strength of the weathering, from 0 to 1.
const STRENGTH: f32 = 1.0;
/// The brightness of the darkest patch, as a share of the stone's own (linear colour).
const DARKEST: f32 = 0.82;
/// The share of its saturation the darkest patch loses.
const DULLED: f32 = 0.10;
/// What the darkest patch adds to the perceptual roughness.
const ROUGHENED: f32 = 0.08;
/// The width of the widest patches. The two octaves under it are about 40 and 20 m wide.
const PATCH_M: f32 = 80.0;
/// The height between the noise slices that a wall's weathering is blended from.
const SLICE_M: f32 = 24.0;
/// The noise values, which run from about -0.8 to 0.9, where darkening starts and where it is full.
const ONSET: f32 = -0.05;
const FULL: f32 = 0.30;

/// Bevy's standard surface with the weathering on top.
pub(in crate::home) type StoneMaterial = ExtendedMaterial<StandardMaterial, StoneVariation>;

/// The stone's shader, for the watch of its pipelines.
struct Stone;

impl WatchedShader for Stone {
    const PATH: &'static str = SHADER_PATH;
}

/// Bindless like `StandardMaterial`, so that stone materials keep sharing draws as the plain ones
/// did.
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
#[data(50, StoneUniform, binding_array(101))]
#[bindless(index_table(range(50..51), binding(100)))]
#[bind_group_data(SurfaceKey)]
pub(in crate::home) struct StoneVariation {
    detail: SurfaceDetail,
}

/// What `city_stone.wesl` reads, in its field order.
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType, Reflect)]
struct StoneUniform {
    strength: f32,
    darkest: f32,
    dulled: f32,
    roughened: f32,
    patch_m: f32,
    slice_m: f32,
    onset: f32,
    full: f32,
}

impl From<&StoneVariation> for StoneUniform {
    fn from(variation: &StoneVariation) -> Self {
        let strength = match variation.detail {
            SurfaceDetail::Classic => 0.0,
            SurfaceDetail::Procedural | SurfaceDetail::Unfiltered => STRENGTH,
        };
        Self {
            strength,
            darkest: DARKEST,
            dulled: DULLED,
            roughened: ROUGHENED,
            patch_m: PATCH_M,
            slice_m: SLICE_M,
            onset: ONSET,
            full: FULL,
        }
    }
}

impl From<&StoneVariation> for SurfaceKey {
    fn from(variation: &StoneVariation) -> Self {
        variation.detail.into()
    }
}

impl MaterialExtension for StoneVariation {
    fn fragment_shader() -> ShaderRef {
        SHADER_PATH.into()
    }

    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        key.bind_group_data.define(descriptor);
        Ok(())
    }
}

/// The most one frame adds to the quiet time, so that a long frame, in which the stone's pipelines
/// may not have been counted yet, does not end the warm-up by itself.
const QUIET_STEP_S: f32 = 0.1;

/// Meshes that took a plain material while the stone is on and have not been looked at yet.
#[derive(Resource, Default)]
struct Arrivals(Vec<Entity>);

/// The one stone material of each plain source material.
#[derive(Resource, Default)]
struct StoneMaterials(BTreeMap<AssetId<StandardMaterial>, Handle<StoneMaterial>>);

/// The plain material a mesh wore before it took stone: the way back.
#[derive(Component)]
struct PlainMaterial(Handle<StandardMaterial>);

/// Every weathered mesh, hidden ones too, and whether other code has since given it a plain
/// material.
type Weathered<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static PlainMaterial,
        Has<MeshMaterial3d<StandardMaterial>>,
    ),
>;

/// The quiet time since the stone was last switched on, until its pipelines are ready.
#[derive(Resource, Default)]
struct StoneWarmUp(WarmUp);

#[derive(Resource)]
struct StoneShader(Handle<Shader>);

/// The stone shader cannot be built, so the city keeps its plain materials.
#[derive(Resource)]
struct StoneUnavailable;

impl AetherfallPlugin {
    pub(crate) fn add_city_stone(app: &mut App, flags: &Flags) {
        if app.is_plugin_added::<PbrPlugin>() {
            app.add_plugins((SurfacePlugin, MaterialPlugin::<StoneMaterial>::default()));
            let shader = app.world().resource::<AssetServer>().load(SHADER_PATH);
            app.insert_resource(StoneShader(shader));
        } else {
            app.init_asset::<StoneMaterial>();
        }
        add_shader_watch::<Stone>(app);
        app.init_resource::<SurfaceDetail>()
            .init_resource::<Arrivals>()
            .init_resource::<StoneMaterials>()
            .add_observer(note_arrival);
        let available = || not(resource_exists::<StoneUnavailable>);
        app.add_systems(
            PostUpdate,
            (
                give_up_on_a_broken_shader.run_if(available()),
                follow_detail
                    .run_if(available())
                    .run_if(resource_changed::<SurfaceDetail>),
                swap_in_stone.run_if(available()),
                announce_ready_stone
                    .run_if(available())
                    .run_if(resource_exists::<StoneWarmUp>),
            )
                .chain()
                .before(AssetEventSystems),
        );
        if flags.agent_playtest {
            app.add_systems(
                Update,
                toggle_stone
                    .run_if(available())
                    .run_if(in_state(AppState::Home))
                    .run_if(pause_closed)
                    .run_if(settings_closed())
                    .run_if(not(any_with_component::<gt_settings::Dialog>)),
            );
        }
    }
}

/// While the stone is on, every mesh that takes a plain material, whenever it arrives, so that no
/// frame has to scan them.
fn note_arrival(
    inserted: On<Insert<MeshMaterial3d<StandardMaterial>>>,
    detail: Res<SurfaceDetail>,
    unavailable: Option<Res<StoneUnavailable>>,
    mut arrivals: ResMut<Arrivals>,
) {
    if unavailable.is_none() && *detail != SurfaceDetail::Classic {
        arrivals.0.push(inserted.entity);
    }
}

/// What the app knows of the stone shader. A headless app loads none.
#[derive(SystemParam)]
struct ShaderState<'w> {
    shader: Option<Res<'w, StoneShader>>,
    server: Option<Res<'w, AssetServer>>,
    watch: Res<'w, ShaderWatch<Stone>>,
}

impl ShaderState<'_> {
    fn load_state(&self) -> Option<LoadState> {
        let shader = self.shader.as_ref()?;
        Some(self.server.as_ref()?.load_state(shader.0.id()))
    }

    fn not_loaded_yet(&self) -> bool {
        self.load_state().is_some_and(|state| !state.is_loaded())
    }

    fn broken(&self) -> Option<String> {
        broken_shader(self.watch.report(), self.load_state())
    }
}

/// Why the stone shader can never be built, if it cannot. A pipeline that Bevy still retries is not
/// a reason, so an import that never arrives leaves the stone undrawn; only a playtest turns it on.
fn broken_shader(report: ShaderReport, load: Option<LoadState>) -> Option<String> {
    match (report, load) {
        (ShaderReport::Failed(reason), _) => Some(reason),
        (_, Some(LoadState::Failed(error))) => Some(error.to_string()),
        _ => None,
    }
}

/// The stone materials in use and the assets that hold them.
#[derive(SystemParam)]
struct Stones<'w> {
    by_source: ResMut<'w, StoneMaterials>,
    assets: ResMut<'w, Assets<StoneMaterial>>,
}

impl Stones<'_> {
    /// The one stone material of `source`, made on first use.
    fn of_source(
        &mut self,
        source: &Handle<StandardMaterial>,
        material: &StandardMaterial,
        detail: SurfaceDetail,
    ) -> Handle<StoneMaterial> {
        self.by_source
            .0
            .entry(source.id())
            .or_insert_with(|| self.assets.add(weathered_copy(material, detail)))
            .clone()
    }

    fn set_detail(&mut self, detail: SurfaceDetail) {
        for stone in self.by_source.0.values() {
            if let Some(mut material) = self.assets.get_mut(stone) {
                material.extension.detail = detail;
            }
        }
    }
}

fn give_up_on_a_broken_shader(
    mut commands: Commands,
    shader: ShaderState,
    weathered: Weathered,
    mut stones: ResMut<StoneMaterials>,
    mut arrivals: ResMut<Arrivals>,
) {
    let Some(reason) = shader.broken() else {
        return;
    };
    warn!("City stone: the shader cannot be built, the city keeps its plain materials: {reason}");
    // Before the plain materials return, so that their arrival is not noted again.
    commands.insert_resource(StoneUnavailable);
    restore_plain(&mut commands, &weathered);
    stones.0.clear();
    arrivals.0.clear();
}

/// Gives every weathered mesh its own material back. A plain material that other code put on a mesh
/// meanwhile wins.
fn restore_plain(commands: &mut Commands, weathered: &Weathered) {
    for (mesh, plain, replaced) in weathered {
        let mut mesh = commands.entity(mesh);
        mesh.remove::<(MeshMaterial3d<StoneMaterial>, PlainMaterial)>();
        if !replaced {
            mesh.insert(MeshMaterial3d(plain.0.clone()));
        }
    }
}

/// Switching on notes every mesh there is, switching off gives each its own material back, and a
/// change between the two kinds of on reaches the stone materials alone. The stone materials stay
/// for the next switch on, but for those whose source is gone.
fn follow_detail(
    mut commands: Commands,
    detail: Res<SurfaceDetail>,
    mut stones: Stones,
    plain: Res<Assets<StandardMaterial>>,
    meshes: Query<Entity, (With<Mesh3d>, With<MeshMaterial3d<StandardMaterial>>)>,
    weathered: Weathered,
    mut arrivals: ResMut<Arrivals>,
) {
    stones
        .by_source
        .0
        .retain(|source, _| plain.contains(*source));
    if *detail == SurfaceDetail::Classic {
        restore_plain(&mut commands, &weathered);
        arrivals.0.clear();
        commands.remove_resource::<StoneWarmUp>();
        return;
    }
    if weathered.is_empty() {
        arrivals.0 = meshes.iter().collect();
    }
    stones.set_detail(*detail);
    commands.insert_resource(StoneWarmUp::default());
}

/// Logs once after each switch on, when the stone's pipelines are built: quiet for as long as the
/// city's own warm-up asks, with the shader loaded and no pipeline waiting.
fn announce_ready_stone(
    mut commands: Commands,
    mut warm_up: ResMut<StoneWarmUp>,
    shader: ShaderState,
    backlog: Option<Res<PipelineBacklog>>,
    time: Res<Time<Real>>,
    frame: Res<FrameCount>,
) {
    let busy = shader.not_loaded_yet() || backlog.is_some_and(|backlog| backlog.pending() > 0);
    let rules = WarmUpRules::default();
    let quiet_s = time.delta_secs().min(QUIET_STEP_S);
    warm_up.0.step(quiet_s, busy, rules);
    if warm_up.0.settled() >= rules.settle_s {
        info!("City stone: ready at frame {}", frame.0);
        commands.remove_resource::<StoneWarmUp>();
    }
}

/// Gives each noted mesh of a stone map its source's stone material. Until the shader has loaded the
/// meshes stay noted: a stone pipeline would only wait for it, and the city's warm-up with it.
fn swap_in_stone(
    mut commands: Commands,
    mut arrivals: ResMut<Arrivals>,
    mut stones: Stones,
    detail: Res<SurfaceDetail>,
    shader: ShaderState,
    meshes: Query<&MeshMaterial3d<StandardMaterial>, With<Mesh3d>>,
    plain: Res<Assets<StandardMaterial>>,
) {
    if shader.not_loaded_yet() {
        return;
    }
    for mesh in std::mem::take(&mut arrivals.0) {
        let Ok(MeshMaterial3d(source)) = meshes.get(mesh) else {
            continue;
        };
        let Some(material) = plain.get(source) else {
            arrivals.0.push(mesh);
            continue;
        };
        if !is_stone(material) {
            // Other code may have replaced a weathered mesh's material: that one wins.
            commands
                .entity(mesh)
                .remove::<(MeshMaterial3d<StoneMaterial>, PlainMaterial)>();
            continue;
        }
        let stone = stones.of_source(source, material, *detail);
        commands
            .entity(mesh)
            .remove::<MeshMaterial3d<StandardMaterial>>()
            .insert((MeshMaterial3d(stone), PlainMaterial(source.clone())));
    }
}

/// The source's every setting and map, with the weathering over them.
fn weathered_copy(source: &StandardMaterial, detail: SurfaceDetail) -> StoneMaterial {
    ExtendedMaterial {
        base: source.clone(),
        extension: StoneVariation { detail },
    }
}

fn is_stone(material: &StandardMaterial) -> bool {
    material
        .base_color_texture
        .as_ref()
        .and_then(|colour| colour.path())
        .is_some_and(is_stone_map)
}

/// A shared colour map of a stone family, by its path in the release. A map embedded in a model has
/// a label and is no shared map.
fn is_stone_map(path: &AssetPath) -> bool {
    path.label().is_none()
        && MAP_FOLDERS
            .iter()
            .any(|folder| path.path().parent() == Some(Path::new(folder)))
        && path
            .path()
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| {
                COLOUR_MAP_ENDS
                    .iter()
                    .find_map(|end| name.strip_suffix(end))
            })
            .is_some_and(|family| STONE_FAMILIES.contains(&family))
}

/// Logs the frame of each switch, for the walk's matched GPU windows.
fn toggle_stone(
    keys: Res<ButtonInput<KeyCode>>,
    frame: Res<FrameCount>,
    mut detail: ResMut<SurfaceDetail>,
) {
    let next = if keys.just_pressed(STONE_KEY) {
        switched(*detail)
    } else if keys.just_pressed(UNFILTERED_KEY) {
        refiltered(*detail)
    } else {
        return;
    };
    if next != *detail {
        *detail = next;
        info!("City stone: {} at frame {}", next.name(), frame.0);
    }
}

/// Off and on.
fn switched(detail: SurfaceDetail) -> SurfaceDetail {
    match detail {
        SurfaceDetail::Classic => SurfaceDetail::Procedural,
        SurfaceDetail::Procedural | SurfaceDetail::Unfiltered => SurfaceDetail::Classic,
    }
}

/// With and without the fade, while the stone is on.
fn refiltered(detail: SurfaceDetail) -> SurfaceDetail {
    match detail {
        SurfaceDetail::Classic => SurfaceDetail::Classic,
        SurfaceDetail::Procedural => SurfaceDetail::Unfiltered,
        SurfaceDetail::Unfiltered => SurfaceDetail::Procedural,
    }
}

#[cfg(test)]
pub(in crate::home) fn test_stone_material() -> StoneMaterial {
    weathered_copy(&StandardMaterial::default(), SurfaceDetail::Classic)
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf, time::Duration};

    use bevy::{
        app::SubApp,
        ecs::schedule::{ScheduleLabel, SingleThreadedExecutor},
        log::tracing_subscriber::{self, util::SubscriberInitExt},
        render::{RenderApp, render_resource::Face},
        state::app::StatesPlugin,
        time::TimeUpdateStrategy,
    };
    use serde_json::Value;

    use super::*;
    use crate::tests::Scratch;

    const ASHLAR: &str = "modules/maps/ashlar-colour.ktx2";

    /// The pieces the stone needs, wired by the plugin's own `add_city_stone`.
    fn stone_app(args: &[&str]) -> App {
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        let flags = crate::args::parse(&args).expect("flags");
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin));
        app.init_asset::<Image>()
            .init_asset::<Shader>()
            .init_asset::<StandardMaterial>()
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_state(AppState::Home);
        AetherfallPlugin::add_city_stone(&mut app, &flags);
        app
    }

    /// A source material whose colour map is at `map`.
    fn source(app: &mut App, map: &str) -> Handle<StandardMaterial> {
        let colour: Handle<Image> = app.world().resource::<AssetServer>().load(map.to_owned());
        app.world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial {
                base_color_texture: Some(colour),
                ..default()
            })
    }

    fn mesh(app: &mut App, material: &Handle<StandardMaterial>) -> Entity {
        app.world_mut()
            .spawn((Mesh3d::default(), MeshMaterial3d(material.clone())))
            .id()
    }

    fn stone_of(app: &App, mesh: Entity) -> Option<AssetId<StoneMaterial>> {
        app.world()
            .get::<MeshMaterial3d<StoneMaterial>>(mesh)
            .map(|material| material.0.id())
    }

    fn plain_of(app: &App, mesh: Entity) -> Option<AssetId<StandardMaterial>> {
        app.world()
            .get::<MeshMaterial3d<StandardMaterial>>(mesh)
            .map(|material| material.0.id())
    }

    fn switch(app: &mut App, detail: SurfaceDetail) {
        app.insert_resource(detail);
        app.update();
    }

    fn count<C: Component>(app: &mut App) -> usize {
        let mut wearing = app.world_mut().query::<&C>();
        wearing.iter(app.world()).count()
    }

    fn noted(app: &App) -> usize {
        app.world().resource::<Arrivals>().0.len()
    }

    fn weathered(app: &App, mesh: Entity) -> &StoneMaterial {
        let id = stone_of(app, mesh).expect("a stone material");
        app.world()
            .resource::<Assets<StoneMaterial>>()
            .get(id)
            .expect("the stone material")
    }

    fn press(app: &mut App, key: KeyCode) -> SurfaceDetail {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release_all();
        keys.clear();
        keys.press(key);
        app.update();
        *app.world().resource::<SurfaceDetail>()
    }

    #[test]
    fn only_the_shared_colour_maps_of_stone_families_are_stone() {
        for folder in ["city://modules/maps", "gardens://replacements/maps"] {
            for family in STONE_FAMILIES {
                for end in ["png", "ktx2"] {
                    let map = format!("{folder}/{family}-colour.{end}");
                    assert!(is_stone_map(&AssetPath::from(map.clone())), "{map}");
                }
            }
        }
        for other in [
            "city://modules/maps/garden-colour.ktx2",
            "city://modules/maps/alloy-colour.ktx2",
            "city://modules/maps/old-brass-colour.ktx2",
            "city://modules/maps/glass-colour.ktx2",
            "city://modules/maps/quarry-colour.ktx2",
            "city://modules/maps/ashlar-normal.ktx2",
            "city://modules/maps/ashlar-mr.ktx2",
            "city://modules/maps/ashlar-colour.jpg",
            "city://modules/detail/ashlar-colour.ktx2",
            "gardens://species/maps/ashlar-colour.ktx2",
            "gardens://replacements/maps/garden-colour.ktx2",
            "city://modules/detail/cliff.glb#Texture3",
            "city://modules/maps/flags-colour.ktx2#Texture0",
        ] {
            assert!(!is_stone_map(&AssetPath::from(other)), "{other}");
        }
        assert!(!is_stone(&StandardMaterial::default()), "untextured");
    }

    #[test]
    fn meshes_of_one_stone_source_share_one_stone_material_and_others_stay_plain() {
        let mut app = stone_app(&[]);
        let ashlar = source(&mut app, ASHLAR);
        let flags = source(&mut app, "modules/maps/flags-colour.png");
        let garden = source(&mut app, "modules/maps/garden-colour.ktx2");
        let meshes = [&ashlar, &ashlar, &flags, &garden].map(|material| mesh(&mut app, material));
        switch(&mut app, SurfaceDetail::Procedural);

        let [first, second, street, planted] = meshes;
        assert!(stone_of(&app, first).is_some());
        assert_eq!(stone_of(&app, first), stone_of(&app, second));
        assert_ne!(stone_of(&app, first), stone_of(&app, street));
        for stone in [first, second, street] {
            assert_eq!(plain_of(&app, stone), None, "one material per mesh");
        }
        assert_eq!(stone_of(&app, planted), None);
        assert_eq!(plain_of(&app, planted), Some(garden.id()));
        assert_eq!(app.world().resource::<Assets<StoneMaterial>>().len(), 2);
    }

    #[test]
    fn with_the_detail_off_the_city_arrives_and_nothing_changes() {
        let mut app = stone_app(&[]);
        let ashlar = source(&mut app, ASHLAR);
        let wall = mesh(&mut app, &ashlar);
        app.update();
        app.update();

        assert_eq!(plain_of(&app, wall), Some(ashlar.id()));
        assert_eq!(count::<MeshMaterial3d<StoneMaterial>>(&mut app), 0);
        assert_eq!(count::<PlainMaterial>(&mut app), 0);
        assert_eq!(noted(&app), 0);
        assert_eq!(app.world().resource::<Assets<StoneMaterial>>().len(), 0);
    }

    #[test]
    fn switching_off_gives_every_mesh_its_first_material_back() {
        let mut app = stone_app(&[]);
        let ashlar = source(&mut app, ASHLAR);
        let garden = source(&mut app, "modules/maps/garden-colour.ktx2");
        let wall = mesh(&mut app, &ashlar);
        let planted = mesh(&mut app, &garden);
        let hidden = mesh(&mut app, &ashlar);
        app.world_mut()
            .entity_mut(hidden)
            .insert(Visibility::Hidden);
        app.update();

        let mut first_stone = None;
        for _ in 0..2 {
            switch(&mut app, SurfaceDetail::Procedural);
            let stone = stone_of(&app, wall).expect("stone while on");
            assert_eq!(stone_of(&app, hidden), Some(stone));
            assert_eq!(*first_stone.get_or_insert(stone), stone, "kept");

            switch(&mut app, SurfaceDetail::Classic);
            assert_eq!(plain_of(&app, wall), Some(ashlar.id()));
            assert_eq!(plain_of(&app, hidden), Some(ashlar.id()));
            assert_eq!(plain_of(&app, planted), Some(garden.id()));
            assert_eq!(count::<MeshMaterial3d<StoneMaterial>>(&mut app), 0);
            assert_eq!(count::<PlainMaterial>(&mut app), 0);
            assert_eq!(noted(&app), 0);
        }
    }

    #[test]
    fn an_arrival_takes_stone_only_while_the_stone_is_on() {
        let mut app = stone_app(&[]);
        let ashlar = source(&mut app, ASHLAR);
        let first = mesh(&mut app, &ashlar);
        switch(&mut app, SurfaceDetail::Unfiltered);

        let later = mesh(&mut app, &ashlar);
        app.update();
        assert_eq!(stone_of(&app, later), stone_of(&app, first));
        assert_eq!(plain_of(&app, later), None);

        switch(&mut app, SurfaceDetail::Classic);
        let last = mesh(&mut app, &ashlar);
        app.update();
        assert_eq!(plain_of(&app, last), Some(ashlar.id()));
        assert_eq!(stone_of(&app, last), None);
        assert_eq!(noted(&app), 0);
    }

    #[test]
    fn a_mesh_despawned_while_on_does_not_break_the_way_back() {
        let mut app = stone_app(&[]);
        let ashlar = source(&mut app, ASHLAR);
        let flags = source(&mut app, "modules/maps/flags-colour.png");
        let wall = mesh(&mut app, &ashlar);
        let gone = mesh(&mut app, &flags);
        switch(&mut app, SurfaceDetail::Procedural);

        app.world_mut().despawn(gone);
        app.world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .remove(&flags);
        switch(&mut app, SurfaceDetail::Classic);

        assert_eq!(plain_of(&app, wall), Some(ashlar.id()));
        let kept = &app.world().resource::<StoneMaterials>().0;
        assert_eq!(kept.keys().collect::<Vec<_>>(), [&ashlar.id()]);
    }

    #[test]
    fn a_plain_material_that_other_code_puts_on_wins() {
        let mut app = stone_app(&[]);
        let ashlar = source(&mut app, ASHLAR);
        let garden = source(&mut app, "modules/maps/garden-colour.ktx2");
        let while_on = mesh(&mut app, &ashlar);
        let at_the_switch = mesh(&mut app, &ashlar);
        switch(&mut app, SurfaceDetail::Procedural);

        app.world_mut()
            .entity_mut(while_on)
            .insert(MeshMaterial3d(garden.clone()));
        app.update();
        assert_eq!(stone_of(&app, while_on), None);

        app.world_mut()
            .entity_mut(at_the_switch)
            .insert(MeshMaterial3d(garden.clone()));
        switch(&mut app, SurfaceDetail::Classic);

        for replaced in [while_on, at_the_switch] {
            assert_eq!(plain_of(&app, replaced), Some(garden.id()));
            assert_eq!(stone_of(&app, replaced), None);
        }
        assert_eq!(count::<PlainMaterial>(&mut app), 0);
    }

    #[test]
    fn a_mesh_waits_for_its_source_material() {
        let mut app = stone_app(&[]);
        let ashlar = source(&mut app, ASHLAR);
        let late = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .remove(&ashlar)
            .expect("the source");
        let waiting = mesh(&mut app, &ashlar);
        switch(&mut app, SurfaceDetail::Procedural);
        assert_eq!(stone_of(&app, waiting), None);

        app.world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .insert(&ashlar, late)
            .expect("the handle is alive");
        app.update();

        assert!(stone_of(&app, waiting).is_some());
    }

    #[test]
    fn a_mesh_waits_for_the_shader_to_load() {
        let mut app = stone_app(&[]);
        app.insert_resource(StoneShader(Handle::default()));
        let ashlar = source(&mut app, ASHLAR);
        let waiting = mesh(&mut app, &ashlar);
        switch(&mut app, SurfaceDetail::Procedural);
        app.update();
        assert_eq!(plain_of(&app, waiting), Some(ashlar.id()));

        app.world_mut().remove_resource::<StoneShader>();
        app.update();

        assert!(stone_of(&app, waiting).is_some());
    }

    #[test]
    fn the_stone_keeps_the_sources_mesh_maps_and_settings() {
        let mut app = stone_app(&[]);
        let ashlar = source(&mut app, ASHLAR);
        {
            let mut materials = app.world_mut().resource_mut::<Assets<StandardMaterial>>();
            let mut material = materials.get_mut(&ashlar).expect("the source");
            material.base_color = Color::srgb(0.7, 0.6, 0.5);
            material.alpha_mode = AlphaMode::Mask(0.4);
            material.double_sided = true;
            material.cull_mode = None::<Face>;
            material.perceptual_roughness = 0.7;
            material.metallic = 0.1;
            material.normal_map_texture = material.base_color_texture.clone();
            material.metallic_roughness_texture = material.base_color_texture.clone();
        }
        let wall = mesh(&mut app, &ashlar);
        let before = app.world().get::<Mesh3d>(wall).expect("a mesh").0.clone();
        switch(&mut app, SurfaceDetail::Procedural);

        let plain = app
            .world()
            .resource::<Assets<StandardMaterial>>()
            .get(&ashlar)
            .expect("the source stays");
        let base = &weathered(&app, wall).base;
        assert_eq!(base.base_color, plain.base_color);
        assert_eq!(base.alpha_mode, plain.alpha_mode);
        assert_eq!(base.double_sided, plain.double_sided);
        assert_eq!(base.cull_mode, plain.cull_mode);
        assert_eq!(base.perceptual_roughness, plain.perceptual_roughness);
        assert_eq!(base.metallic, plain.metallic);
        // The same images, so their samplers and the 16x filter come along.
        assert_eq!(base.base_color_texture, plain.base_color_texture);
        assert_eq!(base.normal_map_texture, plain.normal_map_texture);
        assert_eq!(
            base.metallic_roughness_texture,
            plain.metallic_roughness_texture
        );
        // Vertex colours are the mesh's, which stays.
        assert_eq!(app.world().get::<Mesh3d>(wall).expect("a mesh").0, before);
    }

    #[test]
    fn off_has_no_strength_and_on_has_the_contracts_numbers() {
        let uniform = |detail| StoneUniform::from(&StoneVariation { detail });

        assert_eq!(uniform(SurfaceDetail::Classic).strength, 0.0);
        for on in [SurfaceDetail::Procedural, SurfaceDetail::Unfiltered] {
            let values = uniform(on);
            assert_eq!(values.strength, STRENGTH);
            assert!((0.0..=1.0).contains(&values.strength));
            assert_eq!((values.darkest, values.dulled), (0.82, 0.10));
            assert!(values.roughened > 0.0, "rougher where dark");
            assert_eq!(values.patch_m, 80.0);
            assert!(values.onset < values.full);
        }
    }

    #[test]
    fn a_change_between_the_two_kinds_of_on_reaches_the_materials_and_swaps_no_mesh() {
        let mut app = stone_app(&[]);
        let ashlar = source(&mut app, ASHLAR);
        let wall = mesh(&mut app, &ashlar);
        switch(&mut app, SurfaceDetail::Procedural);
        let stone = stone_of(&app, wall);

        for on in [SurfaceDetail::Unfiltered, SurfaceDetail::Procedural] {
            switch(&mut app, on);
            assert_eq!(stone_of(&app, wall), stone);
            assert_eq!(weathered(&app, wall).extension.detail, on);
        }
    }

    #[test]
    fn the_keys_exist_only_with_agent_playtest() {
        let mut plain = stone_app(&[]);
        assert_eq!(press(&mut plain, STONE_KEY), SurfaceDetail::Classic);
        assert_eq!(press(&mut plain, UNFILTERED_KEY), SurfaceDetail::Classic);

        let mut played = stone_app(&["--agent-playtest"]);
        assert_eq!(press(&mut played, UNFILTERED_KEY), SurfaceDetail::Classic);
        assert_eq!(press(&mut played, STONE_KEY), SurfaceDetail::Procedural);
        assert_eq!(
            press(&mut played, UNFILTERED_KEY),
            SurfaceDetail::Unfiltered
        );
        assert_eq!(
            press(&mut played, UNFILTERED_KEY),
            SurfaceDetail::Procedural
        );
        assert_eq!(press(&mut played, STONE_KEY), SurfaceDetail::Classic);
    }

    /// What `run` logs on the calling thread.
    fn logged_by(scratch: &Scratch, run: impl FnOnce()) -> String {
        let path = scratch.0.join("captured.txt");
        // A second subscriber makes tracing ask all of them, so a parallel test cannot turn a line
        // off for this one.
        let _second_subscriber = tracing_subscriber::registry().set_default();
        let _capture = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(fs::File::create(&path).expect("a log file"))
            .set_default();
        run();
        fs::read_to_string(&path).expect("the log")
    }

    fn warnings(log: &str) -> usize {
        log.lines()
            .filter(|line| line.contains("WARN") && line.contains("City stone:"))
            .count()
    }

    /// Runs the schedules that log on the test's thread, where `logged_by` listens.
    fn log_on_this_thread(app: &mut App) {
        for schedule in [Update.intern(), PostUpdate.intern()] {
            app.edit_schedule(schedule, |schedule| {
                schedule.set_executor(SingleThreadedExecutor::new());
            });
        }
    }

    #[test]
    fn the_stone_is_ready_once_the_pipelines_stay_quiet() {
        let scratch = Scratch::new("city-stone-ready");
        let mut app = stone_app(&[]);
        log_on_this_thread(&mut app);
        let frame = Duration::from_millis(100);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(frame));
        let backlog = PipelineBacklog::default();
        backlog.publish(1);
        app.insert_resource(backlog.clone());

        let compiling = logged_by(&scratch, || {
            switch(&mut app, SurfaceDetail::Procedural);
            (0..10).for_each(|_| app.update());
        });
        backlog.publish(0);
        let quiet = logged_by(&scratch, || (0..10).for_each(|_| app.update()));

        assert!(!compiling.contains("City stone: ready"), "{compiling}");
        assert_eq!(quiet.matches("City stone: ready at frame").count(), 1);
    }

    #[test]
    fn a_broken_shader_leaves_the_plain_city_and_one_warning() {
        let scratch = Scratch::new("city-stone-broken-shader");
        let mut app = stone_app(&["--agent-playtest"]);
        log_on_this_thread(&mut app);
        let ashlar = source(&mut app, ASHLAR);
        let wall = mesh(&mut app, &ashlar);
        switch(&mut app, SurfaceDetail::Procedural);
        assert!(stone_of(&app, wall).is_some());

        app.world()
            .resource::<ShaderWatch<Stone>>()
            .publish(ShaderReport::Failed("expected `;`".into()));
        let mut later = None;
        let log = logged_by(&scratch, || {
            app.update();
            later = Some(mesh(&mut app, &ashlar));
            app.update();
            press(&mut app, STONE_KEY);
            press(&mut app, UNFILTERED_KEY);
        });

        for mesh in [wall, later.expect("a later mesh")] {
            assert_eq!(plain_of(&app, mesh), Some(ashlar.id()));
            assert_eq!(stone_of(&app, mesh), None);
        }
        assert_eq!(warnings(&log), 1, "{log}");
        assert!(log.contains("expected `;`"), "{log}");
        assert_eq!(
            log.matches("City stone:").count(),
            1,
            "the keys log nothing"
        );
        let detail = *app.world().resource::<SurfaceDetail>();
        assert_eq!(detail, SurfaceDetail::Procedural, "the keys do nothing");
        assert_eq!(noted(&app), 0);
    }

    #[test]
    fn a_shader_that_cannot_load_leaves_the_plain_city() {
        let mut app = stone_app(&[]);
        let missing = app
            .world()
            .resource::<AssetServer>()
            .load("shaders/no_such_stone.wesl");
        app.insert_resource(StoneShader(missing));
        let ashlar = source(&mut app, ASHLAR);
        let wall = mesh(&mut app, &ashlar);
        switch(&mut app, SurfaceDetail::Procedural);
        for _ in 0..500 {
            app.update();
            if app.world().contains_resource::<StoneUnavailable>() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }

        assert!(app.world().contains_resource::<StoneUnavailable>());
        assert_eq!(plain_of(&app, wall), Some(ashlar.id()));
    }

    #[test]
    fn a_retried_pipeline_or_a_shader_still_loading_is_no_reason_to_give_up() {
        let retrying = ShaderReport::Retrying("import".into());
        assert_eq!(broken_shader(retrying, None), None);
        assert_eq!(
            broken_shader(ShaderReport::Clear, Some(LoadState::Loading)),
            None
        );
    }

    #[test]
    fn the_render_world_shares_the_stone_shader_watch() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()));
        app.insert_sub_app(RenderApp, SubApp::new());
        let flags = crate::args::parse(&[]).expect("flags");
        AetherfallPlugin::add_city_stone(&mut app, &flags);

        app.sub_app(RenderApp)
            .world()
            .resource::<ShaderWatch<Stone>>()
            .publish(ShaderReport::Failed("boom".into()));

        assert_eq!(
            app.world().resource::<ShaderWatch<Stone>>().report(),
            ShaderReport::Failed("boom".into())
        );
    }

    /// The installed release's city folder, or why there is none to read.
    fn installed_city() -> Result<PathBuf, String> {
        let city = std::env::var_os("AETHERFALL_CITY_DIR")
            .map(PathBuf::from)
            .or_else(|| {
                let home = std::env::home_dir()?;
                let data = home.join(".local/share/aetherfall");
                Some(data.join(crate::home::art::city::INSTALLED.folder_in_data))
            })
            .ok_or("no home folder")?;
        if city.join("modules/detail").is_dir() {
            Ok(city)
        } else {
            Err(format!("no city release at {}", city.display()))
        }
    }

    fn glb_json(path: &Path) -> Value {
        let glb = fs::read(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        assert_eq!(&glb[..4], b"glTF", "{}", path.display());
        let length = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        serde_json::from_slice(&glb[20..20 + length]).expect("the JSON chunk")
    }

    /// The colour map path of each textured material of `model`, resolved as the loader does it
    /// in the asset source at `root`.
    fn colour_maps(root: &Path, model: &Path) -> Vec<AssetPath<'static>> {
        let json = glb_json(model);
        let base = AssetPath::from_path_buf(
            model
                .strip_prefix(root)
                .expect("a model of the source")
                .to_path_buf(),
        );
        json["materials"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|material| {
                material["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64()
            })
            .filter_map(|texture| {
                let image = json["textures"][texture as usize]["source"].as_u64()?;
                json["images"][image as usize]["uri"].as_str()
            })
            .map(|uri| base.resolve_embed_str(uri).expect("a map path"))
            .collect()
    }

    /// The colour map paths of every model in `folder` of the asset source at `root`.
    fn colour_maps_in(root: &Path, folder: &str) -> Vec<AssetPath<'static>> {
        fs::read_dir(root.join(folder))
            .expect("the models")
            .map(|entry| entry.expect("a model").path())
            .filter(|path| path.extension().is_some_and(|end| end == "glb"))
            .flat_map(|model| colour_maps(root, &model))
            .collect()
    }

    /// Every map of the `stone` families is stone, each of them is there, and no other map that
    /// the models are known to use is.
    fn assert_stone_maps(maps: &[AssetPath], stone: &[&str]) {
        for family in stone {
            let name = format!("{family}-colour.");
            let mut of_family = maps
                .iter()
                .filter(|map| {
                    map.path()
                        .file_name()
                        .is_some_and(|file| file.to_string_lossy().starts_with(&name))
                })
                .peekable();
            assert!(of_family.peek().is_some(), "no {family} map in the models");
            assert!(of_family.all(is_stone_map), "{family} is stone");
        }
        for map in maps {
            let file = map.path().to_string_lossy();
            if ["alloy", "old-brass", "glass", "garden"]
                .iter()
                .any(|family| file.contains(family))
            {
                assert!(!is_stone_map(map), "{map}");
            }
        }
    }

    #[test]
    fn the_installed_releases_walls_streets_and_roofs_are_stone() {
        let city = match installed_city() {
            Ok(city) => city,
            Err(reason) => {
                eprintln!("skipped: {reason}");
                return;
            }
        };
        assert_stone_maps(
            &colour_maps_in(&city, "modules/detail"),
            &["ashlar", "flags", "roof"],
        );

        let gardens = city.with_file_name("gardens");
        if !gardens.join("replacements").is_dir() {
            eprintln!("skipped: no garden replacements at {}", gardens.display());
            return;
        }
        for tier in ["replacements/detail", "replacements/distance"] {
            assert_stone_maps(
                &colour_maps_in(&gardens, tier),
                &["ashlar", "coping", "roof", "rift", "basalt"],
            );
        }
    }

    /// The shader as Bevy would build it: see `shader_build` in water.rs.
    mod shader {
        use gt_surface::SHADER_LIBRARY;

        use super::super::super::shader_build;
        use super::super::{SHADER_PATH, StoneUniform};
        use bevy::reflect::{TypeInfo, Typed};

        /// The forward pass of a city mesh: positions, normals, UVs, tangents, vertex colours and
        /// a normal map.
        const CITY_MESH: &[&str] = &[
            "VERTEX_POSITIONS",
            "VERTEX_NORMALS",
            "VERTEX_UVS",
            "VERTEX_UVS_A",
            "VERTEX_TANGENTS",
            "VERTEX_COLORS",
            "VERTEX_OUTPUT_INSTANCE_INDEX",
            "VIEW_PROJECTION_PERSPECTIVE",
            "SHADOW_FILTER_METHOD_GAUSSIAN",
            "STANDARD_MATERIAL_NORMAL_MAP",
        ];

        const VIEWS: [&[&str]; 2] = [shader_build::PLAIN_VIEW, shader_build::CITY_LOOK];
        const BINDINGS: [&[&str]; 2] = [&[], &["BINDLESS"]];

        fn compile(
            shader: &str,
            detail: &[&str],
            view: &[&str],
            binding: &[&str],
        ) -> Result<String, String> {
            let libraries = SHADER_LIBRARY.map(|module| (module.import, module.source));
            shader_build::compile(
                SHADER_PATH,
                shader,
                &[CITY_MESH, detail, view, binding],
                &libraries,
            )
        }

        /// The compiled shader for every camera and binding model the city is drawn with.
        fn each_build(detail: &[&str]) -> Vec<String> {
            let shader = shader_build::source(SHADER_PATH);
            VIEWS
                .iter()
                .flat_map(|view| BINDINGS.iter().map(move |binding| (view, binding)))
                .map(|(view, binding)| {
                    compile(&shader, detail, view, binding)
                        .unwrap_or_else(|error| panic!("{detail:?} {binding:?}: {error}"))
                })
                .collect()
        }

        #[test]
        fn off_compiles_to_the_lit_path_without_any_noise() {
            for wgsl in each_build(&[]) {
                assert!(wgsl.contains("apply_pbr_lighting"));
                assert!(wgsl.contains("main_pass_post_lighting_processing"));
                assert!(!wgsl.contains("fbm"), "off runs no extra work");
                assert!(!wgsl.contains("stone_array") && !wgsl.contains("stone_uniform"));
            }
        }

        #[test]
        fn on_and_unfiltered_compile_with_the_librarys_noise() {
            for detail in [
                &[gt_surface::PROCEDURAL][..],
                &[gt_surface::PROCEDURAL, gt_surface::UNFILTERED][..],
            ] {
                for wgsl in each_build(detail) {
                    assert!(wgsl.contains("apply_pbr_lighting"));
                    assert!(wgsl.contains("fbm"));
                }
            }
        }

        #[test]
        fn a_broken_stone_shader_fails_the_check() {
            let shader = shader_build::source(SHADER_PATH);
            let broken = shader.replace("apply_pbr_lighting", "apply_no_lighting");
            assert_ne!(broken, shader, "the import to rename is gone");

            let error =
                compile(&broken, &[], shader_build::CITY_LOOK, &[]).expect_err("a renamed import");

            assert!(error.contains("apply_no_lighting"), "{error}");
        }

        #[test]
        fn the_shader_reads_the_values_the_material_sends_and_has_three_octaves() {
            let source = shader_build::source(SHADER_PATH);
            let TypeInfo::Struct(uniform) = StoneUniform::type_info() else {
                panic!("StoneUniform is a struct");
            };

            assert_eq!(
                shader_build::wgsl_fields(&source, "StoneUniform"),
                uniform.field_names()
            );
            assert!(source.contains("const OCTAVES: i32 = 3;"));
        }

        #[test]
        fn the_patches_come_from_the_world_position_alone() {
            let source = shader_build::source(SHADER_PATH);
            assert!(source.contains("in.world_position"));
            assert!(!source.contains(".uv"), "no texture coordinate");
        }
    }
}
