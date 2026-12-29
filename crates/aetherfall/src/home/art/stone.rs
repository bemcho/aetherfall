//! The city's weathered stone: old limestone, where each block has its own tone and warmth, wide
//! patches lie across buildings and streets, and hollows are damp, so that the tiling maps stop
//! reading as one tile stamped over the city (`city_stone.wesl`). It is on, and Strong, unless the
//! player's stored choice says otherwise (`setting`).
//!
//! A mesh of the city arrives with the glTF loader's `StandardMaterial`. While the detail is on, a
//! mesh whose colour map is stone takes the `StoneMaterial` of that source instead, so meshes that
//! shared a material still share one. A source whose joints can be deep or that has a grain has
//! three, with both, with the grain alone and with neither, and a mesh wears the one of its
//! distance from the camera (`near`). While the detail
//! is off (`SurfaceDetail::Classic`) no mesh wears it and none is made, so the city is drawn as it
//! is without this module.
//!
//! The meshes a release marks at a seam of rock and paving are the exception (`border`): they wear
//! `StoneMaterial` from the start and always, and `SurfaceDetail::Classic` means for them that the
//! border is soft and the stone does not vary.
//!
//! Close to the camera the joints between laid stones are really deep (`joints`), while the stone is
//! on and the player wants them, and every stone has the fine grain of rock (`grain`) while the
//! stone is on and the player wants that.
//!
//! While the stone is on, the city's lamps light it too (`lamp_light`): every stone material binds
//! their map. Some stone takes only that light and stays as its maps draw it (`AS_DRAWN_FAMILIES`).
//!
//! A stone shader that cannot be built puts every mesh back on its plain material and logs one
//! warning: unlike the water, the stone is not worth failing the city for.

use std::{collections::BTreeMap, path::Path};

use bevy::{
    asset::{AssetApp, AssetEventSystems, AssetPath, LoadState},
    diagnostic::FrameCount,
    ecs::system::SystemParam,
    gltf::GltfMaterialName,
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
use gt_settings::{RowCondition, RowId, Settings, settings_closed};
use gt_surface::{SurfaceDetail, SurfaceKey, SurfacePlugin};

use super::{ShaderReport, ShaderWatch, WatchedShader, add_shader_watch};
use crate::{
    AetherfallPlugin, AppState,
    args::Flags,
    home::{
        art::{
            city::{self, StrandedPipelines},
            greenhouse::{GREENHOUSE_STONE, STONE_FOOT},
            lamp_light,
            metal::still_plain,
        },
        text::HomeText,
    },
    pause::pause_closed,
};
pub(in crate::home::art) use border::release_held_map;
use border::{Border, Borders, IncomingMaps, Seam, WearsBorderMaterial};
use grain::{Grain, GrainMaps, Grains, StoneGrain};
use joints::{DeepJoints, JointSheet, Relief, Reliefs};
use near::ReachMaterials;
use setting::{CITY_STONE_SETTING, CityStone};

#[path = "stone/border.rs"]
mod border;
#[path = "stone/cells.rs"]
mod cells;
#[path = "stone/grain.rs"]
mod grain;
#[path = "stone/joints.rs"]
mod joints;
#[path = "stone/near.rs"]
mod near;
#[path = "stone/samples.rs"]
mod samples;
#[path = "stone/setting.rs"]
mod setting;

const SHADER_PATH: &str = "shaders/city_stone.wesl";

/// With `--agent-playtest`, steps the weathered stone through off, medium and strong, from the
/// state it is in and for this launch only.
const STONE_KEY: KeyCode = KeyCode::Numpad1;
/// With `--agent-playtest` and the stone on, drops and restores the noise's fade by pixel width:
/// the control a shimmer comparison needs.
const UNFILTERED_KEY: KeyCode = KeyCode::Numpad2;

/// The folders of shared maps, each in its own asset source: the city's (`modules/maps.json`) and
/// that of the gardens' replacements for city modules.
const MAP_FOLDERS: [&str; 2] = ["modules/maps", "replacements/maps"];
/// The colour map of a family is `<family>` and one of these.
const COLOUR_MAP_ENDS: [&str; 2] = ["-colour.png", "-colour.ktx2"];

/// The regular blocks one repeat of a colour map draws, every second course shifted by half a
/// block. The rows are even in number, so the shift runs on from one repeat to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BlockGrid {
    columns: u8,
    rows: u8,
}

/// What a stone colour map shows: laid blocks, or a face without a regular grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Laying {
    Blocks(BlockGrid),
    Unbroken,
    /// Finished stone, which stays as its maps draw it: only the lamps' light is added.
    AsDrawn,
}

const fn blocks(columns: u8, rows: u8) -> Laying {
    Laying::Blocks(BlockGrid { columns, rows })
}

/// A stone colour map: how it is laid, and its family if it is a shared map. One embedded in its
/// model has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct StoneMap {
    laying: Laying,
    family: Option<&'static str>,
}

/// The map families that are stone or paving, with their blocks as the maps draw them. The `roof`
/// family is copper. `hall-stone` and `hall-slate` are the engine halls' own stone and
/// `house-rift` is the rock of the Weigh House. `rock-floor` is the bare rock between the alleys,
/// which no release has yet. The compass's joint filler wears `compass-flags`, which is left out:
/// the compass stays as in the pictures the owner liked.
const STONE_FAMILIES: [(&str, Laying); 12] = [
    ("ashlar", blocks(6, 12)),
    ("worn-ashlar", blocks(4, 8)),
    ("flags", blocks(7, 8)),
    ("coping", blocks(4, 4)),
    ("worn-coping", blocks(3, 4)),
    ("rift", Laying::Unbroken),
    ("basalt", Laying::Unbroken),
    ("bank-rock", Laying::Unbroken),
    ("hall-stone", Laying::Unbroken),
    ("hall-slate", Laying::Unbroken),
    ("house-rift", Laying::Unbroken),
    ("rock-floor", Laying::Unbroken),
];

/// The map families of stone that takes the lamps' light and nothing else: no weathering, joints or
/// grain. The great stair's steps and the stone frames of the doors have their edges and wear in
/// their own maps, and the owner liked them so by day. The doors' bronze leaves wear the frames' maps,
/// so they take the light too.
const AS_DRAWN_FAMILIES: [&str; 7] = [
    "step-stones",
    "great-door-near-stone",
    "great-door-middle-stone",
    "great-door-far-stone",
    "great-door-grey-near-stone",
    "great-door-grey-middle-stone",
    "great-door-grey-far-stone",
];

/// The folders of the models whose own maps are looked at.
const MODEL_FOLDERS: [&str; 2] = ["modules/detail", "modules/distance"];
/// The stone whose colour map is embedded in its model, by the material's name in the release. None
/// of it has regular blocks: the compass floor, which is one stone under two names, `Limestone` in
/// the detail tier and `Limestone.001` in the distance tier, and the rock under the trees. The
/// canal's stone and the island's sunwarmed rift are not here: they wear shared maps. Left out are
/// the compass pavement, whose one map holds painted brass with the paving and brass stays as it is,
/// the stone that only the far stairs and halls embed, as the distance tier is not drawn, and the
/// release's other embedded maps: metal, plants, earth, silt, steam and one baked model of mixed
/// materials.
const EMBEDDED_STONE: [&str; 5] = [
    "Limestone",
    "Limestone.001",
    "RC17 | stone",
    "RC17 | basalt",
    "RC17 | coping",
];

/// What one strength of the weathering does. The tones are shares of the stone's brightness (linear
/// colour), lighter and darker alike but for the damp; the warmths are shares moved from blue to
/// red.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Weathering {
    /// The most one block differs from the map's own tone and warmth.
    block_tone: f32,
    block_warmth: f32,
    /// The same for the wide patches, near the camera.
    wide_tone: f32,
    /// The same for the soft variation of stone without regular blocks.
    mottle_tone: f32,
    /// What a fully damp hollow loses and gains.
    dirt_tone: f32,
    dirt_warmth: f32,
}

const MEDIUM: Weathering = Weathering {
    block_tone: 0.16,
    block_warmth: 0.05,
    wide_tone: 0.07,
    mottle_tone: 0.13,
    dirt_tone: 0.12,
    dirt_warmth: 0.03,
};

const STRONG: Weathering = Weathering {
    block_tone: 0.28,
    block_warmth: 0.09,
    wide_tone: 0.12,
    mottle_tone: 0.22,
    dirt_tone: 0.22,
    dirt_warmth: 0.06,
};

/// How strongly the weathering shows while the stone is on.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
enum StoneStrength {
    Medium,
    Strong,
}

impl StoneStrength {
    fn weathering(self) -> Weathering {
        match self {
            Self::Medium => MEDIUM,
            Self::Strong => STRONG,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Medium => "medium",
            Self::Strong => "strong",
        }
    }
}

/// Bevy's standard surface with the weathering on top.
pub(in crate::home) type StoneMaterial = ExtendedMaterial<StandardMaterial, StoneVariation>;

/// The stone's shader, for the watch of its pipelines, and with it the border's, which a marked
/// mesh's normal prepass runs, the joints', the grain's and the lamps'.
struct Stone;

impl WatchedShader for Stone {
    const PATH: &'static str = SHADER_PATH;
    const FURTHER: &'static [Handle<Shader>] = &[
        border::SHADER,
        joints::SHADER,
        grain::SHADER,
        lamp_light::SHADER,
    ];
}

/// Bindless like `StandardMaterial`, so that stone materials keep sharing draws as the plain ones
/// did.
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
#[data(50, StoneUniform, binding_array(101))]
#[bindless(index_table(range(50..54), binding(100)))]
#[bind_group_data(StoneKey)]
pub(in crate::home) struct StoneVariation {
    detail: SurfaceDetail,
    strength: StoneStrength,
    laying: Laying,
    /// Set on a marked mesh's material, together with `incoming`.
    seam: Option<Seam>,
    /// The other side's colour map.
    #[texture(51)]
    #[sampler(52)]
    incoming: Option<Handle<Image>>,
    /// The floor's colour map beside sandy dark rock, whose `incoming` is the sand's. The base
    /// material binds it, in its emissive slot (`bind_the_floor`).
    floor: Option<Handle<Image>>,
    joints: DeepJoints,
    /// What the joints can be drawn deep by, known whether they are or not.
    relief: Option<Relief>,
    grain: StoneGrain,
    /// What the grain can be drawn by, known whether it is or not.
    grain_maps: Option<GrainMaps>,
    /// The lamps of the city that reach each place, the same map for every stone.
    #[texture(53)]
    lamps: Handle<Image>,
}

impl StoneVariation {
    /// The map a marked mesh's material binds beside its own: whoever waits for a material's
    /// textures waits for this one too.
    pub(in crate::home) fn second_map(&self) -> Option<&Handle<Image>> {
        self.incoming.as_ref()
    }

    /// The relief the joints are drawn deep by: none while the joints or the stone are off.
    fn drawn_relief(&self) -> Option<&Relief> {
        let is_drawn = self.joints.is_drawn_on(self.detail);
        self.relief.as_ref().filter(|_| is_drawn)
    }

    /// The maps the grain is drawn by: none while the grain or the stone is off.
    fn drawn_grain(&self) -> Option<&GrainMaps> {
        let is_drawn = self.grain.is_drawn_on(self.detail);
        self.grain_maps.as_ref().filter(|_| is_drawn)
    }

    /// The city's shared maps the material draws with that no model's own material binds.
    pub(in crate::home) fn further_maps(&self) -> impl Iterator<Item = Handle<Image>> {
        let relief = self.drawn_relief().map(|relief| &relief.map);
        let grain = self.drawn_grain().into_iter().flat_map(GrainMaps::both);
        self.second_map()
            .into_iter()
            .chain(&self.floor)
            .chain(relief)
            .chain(grain)
            .cloned()
    }
}

/// Set for stone that stays as its maps draw it, whatever else its mesh carries.
const AS_DRAWN_DEF: &str = "STONE_AS_DRAWN";

/// How a stone pipeline draws the surface before the lamps light it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum StoneSurface {
    /// By the detail of the stone, which can be off.
    Detailed(SurfaceKey),
    /// As the maps draw it, while the stone is on.
    AsDrawn,
}

impl From<SurfaceDetail> for StoneSurface {
    fn from(detail: SurfaceDetail) -> Self {
        Self::Detailed(detail.into())
    }
}

impl StoneSurface {
    fn define(self, descriptor: &mut RenderPipelineDescriptor) {
        match self {
            Self::Detailed(detail) => detail.define(descriptor),
            Self::AsDrawn => {
                SurfaceKey::from(SurfaceDetail::Classic).define(descriptor);
                if let Some(fragment) = descriptor.fragment.as_mut() {
                    fragment.shader_defs.push(AS_DRAWN_DEF.into());
                }
            }
        }
    }
}

/// What tells one stone pipeline from another: its surface, whether its material has a border, the
/// sheet of the joints it draws deep, and whether it draws the grain. The lamps light it whenever
/// the stone is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(in crate::home) struct StoneKey {
    surface: StoneSurface,
    bordered: bool,
    joint_sheet: Option<JointSheet>,
    grained: bool,
}

/// What `city_stone.wesl` reads, in its field order.
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType, Reflect)]
struct StoneUniform {
    columns: f32,
    rows: f32,
    block_tone: f32,
    block_warmth: f32,
    wide_tone: f32,
    mottle_tone: f32,
    dirt_tone: f32,
    dirt_warmth: f32,
    side: u32,
    incoming_columns: f32,
    incoming_rows: f32,
    city_root: Vec3,
    incoming_tint: Vec3,
    incoming_repeat: f32,
    incoming_from_sides: u32,
}

impl Laying {
    /// The blocks along and up one repeat: none of either for stone without regular blocks.
    fn grid(self) -> (f32, f32) {
        match self {
            Self::Blocks(grid) => (f32::from(grid.columns), f32::from(grid.rows)),
            Self::Unbroken | Self::AsDrawn => (0.0, 0.0),
        }
    }

    /// How stone laid so is drawn with `detail`.
    fn surface(self, detail: SurfaceDetail) -> StoneSurface {
        if self == Self::AsDrawn && detail != SurfaceDetail::Classic {
            StoneSurface::AsDrawn
        } else {
            detail.into()
        }
    }
}

impl From<&StoneVariation> for StoneUniform {
    fn from(variation: &StoneVariation) -> Self {
        let (columns, rows) = variation.laying.grid();
        let weathering = variation.strength.weathering();
        let seam = variation.seam;
        let (incoming_columns, incoming_rows) =
            seam.map_or((0.0, 0.0), |seam| seam.side.incoming_laying().grid());
        let neighbour = seam.map(|seam| seam.side.neighbour().looks());
        Self {
            columns,
            rows,
            block_tone: weathering.block_tone,
            block_warmth: weathering.block_warmth,
            wide_tone: weathering.wide_tone,
            mottle_tone: weathering.mottle_tone,
            dirt_tone: weathering.dirt_tone,
            dirt_warmth: weathering.dirt_warmth,
            side: seam.map_or(0, |seam| seam.side.in_shader()),
            incoming_columns,
            incoming_rows,
            city_root: seam.map_or(Vec3::ZERO, |seam| seam.city_root),
            incoming_tint: neighbour.map_or(Vec3::ZERO, |stone| stone.tint),
            incoming_repeat: neighbour.map_or(0.0, |stone| stone.repeat),
            incoming_from_sides: neighbour.map_or(0, |stone| u32::from(stone.from_three_sides)),
        }
    }
}

impl From<&StoneVariation> for StoneKey {
    fn from(variation: &StoneVariation) -> Self {
        Self {
            surface: variation.laying.surface(variation.detail),
            bordered: variation.seam.is_some(),
            joint_sheet: variation.drawn_relief().map(|relief| relief.sheet),
            grained: variation.drawn_grain().is_some(),
        }
    }
}

impl StoneKey {
    /// Sets up the pipeline of a mesh laid out as `layout`.
    fn define(self, descriptor: &mut RenderPipelineDescriptor, layout: &MeshVertexBufferLayoutRef) {
        self.surface.define(descriptor);
        // With the detail off a marked mesh keeps Bevy's own forward fragment.
        if self.surface != SurfaceDetail::Classic.into() {
            lamp_light::specialize(descriptor);
        }
        if self.bordered {
            border::specialize(descriptor, layout);
        }
        if let Some(sheet) = self.joint_sheet {
            joints::specialize(descriptor, layout, sheet);
        }
        if self.grained {
            grain::specialize(descriptor);
        }
    }
}

impl MaterialExtension for StoneVariation {
    fn fragment_shader() -> ShaderRef {
        SHADER_PATH.into()
    }

    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        key.bind_group_data.define(descriptor, layout);
        Ok(())
    }
}

/// The most one frame adds to the quiet time, so that a long frame, in which the stone's pipelines
/// may not have been counted yet, does not end the warm-up by itself.
const QUIET_STEP_S: f32 = 0.1;

/// Meshes that took a plain material and may have to wear stone, not looked at yet.
#[derive(Resource, Default)]
struct Arrivals(Vec<Entity>);

/// The stone materials of one plain source material.
#[derive(Clone)]
enum SourceStone {
    /// A source without a relief and without a grain has one.
    One(Handle<StoneMaterial>),
    /// Any other has one for each reach: the near one draws the joints and the grain as their rows
    /// say, the middle one only the grain, the far one neither.
    ByReach(ReachMaterials),
}

impl SourceStone {
    /// The material that shows all there is to show, which a mesh takes first.
    fn full(&self) -> &Handle<StoneMaterial> {
        match self {
            Self::One(stone) => stone,
            Self::ByReach(stones) => &stones.near,
        }
    }

    fn by_reach(&self) -> Option<&ReachMaterials> {
        match self {
            Self::One(_) => None,
            Self::ByReach(stones) => Some(stones),
        }
    }

    /// Each material with the joints and the grain it takes while the rows say `joints` and `grain`.
    fn with_close_detail(
        &self,
        joints: DeepJoints,
        grain: StoneGrain,
    ) -> impl Iterator<Item = (&Handle<StoneMaterial>, DeepJoints, StoneGrain)> {
        let farther = self.by_reach().into_iter().flat_map(move |stones| {
            [
                (&stones.middle, DeepJoints::Off, grain),
                (&stones.far, DeepJoints::Off, StoneGrain::Off),
            ]
        });
        std::iter::once((self.full(), joints, grain)).chain(farther)
    }
}

/// The stone materials of each plain source material.
#[derive(Resource, Default)]
struct StoneMaterials(BTreeMap<AssetId<StandardMaterial>, SourceStone>);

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
        Has<WearsBorderMaterial>,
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

/// Counted seconds (`counted_wait_s`) Bevy has retried the stone's pipelines without a break.
#[derive(Resource, Default)]
struct ShaderRetry(f32);

/// Registers the modules that `city_stone.wesl` imports from the game itself.
fn add_compiled_in_shaders(shaders: &mut Assets<Shader>) {
    border::add_shader(shaders);
    joints::add_shader(shaders);
    grain::add_shader(shaders);
    lamp_light::add_shader(shaders);
}

/// The lamps light the stone through its own shader, so their row counts only while it is on.
fn lantern_light_needs_the_stone(text: &HomeText) -> RowCondition {
    RowCondition {
        row: RowId::GameRow(CITY_STONE_SETTING.to_owned()),
        values: CityStone::values_with_stone(),
        reason: text.line("lantern_light.needs_stone").to_owned(),
    }
}

impl AetherfallPlugin {
    pub(crate) fn add_city_stone(app: &mut App, flags: &Flags) {
        if app.is_plugin_added::<PbrPlugin>() {
            app.add_plugins((SurfacePlugin, MaterialPlugin::<StoneMaterial>::default()));
            add_compiled_in_shaders(&mut app.world_mut().resource_mut::<Assets<Shader>>());
            let shader = app.world().resource::<AssetServer>().load(SHADER_PATH);
            app.insert_resource(StoneShader(shader));
        } else {
            app.init_asset::<StoneMaterial>();
        }
        add_shader_watch::<Stone>(app);
        lamp_light::add_map(app);
        lamp_light::add_row(app, lantern_light_needs_the_stone);
        setting::add(app);
        joints::add(app);
        grain::add(app);
        cells::add(app);
        near::add(app);
        app.init_resource::<Arrivals>()
            .init_resource::<StoneMaterials>()
            .init_resource::<IncomingMaps>()
            .init_resource::<ShaderRetry>()
            .add_observer(note_arrival);
        let available = || not(resource_exists::<StoneUnavailable>);
        app.add_systems(
            PostUpdate,
            (
                time_the_retry.run_if(available()),
                give_up_on_a_broken_shader.run_if(available()),
                setting::follow_the_stored_choice
                    .run_if(available())
                    .run_if(resource_exists_and_changed::<Settings>),
                follow_look.run_if(available()).run_if(look_changed),
                swap_in_stone.run_if(available()),
                border::release_incoming_maps.run_if(city::drawn),
                border::report_border_meshes.run_if(city::ready),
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

/// Every mesh that takes a plain material and may have to wear stone, whenever it arrives, so
/// that no frame has to scan them: all of them while the stone is on, and while it is off those of
/// a model with marked materials and those that wear stone already.
fn note_arrival(
    inserted: On<Insert<MeshMaterial3d<StandardMaterial>>>,
    meshes: Query<(&MeshMaterial3d<StandardMaterial>, Has<PlainMaterial>)>,
    detail: Res<SurfaceDetail>,
    unavailable: Option<Res<StoneUnavailable>>,
    mut arrivals: ResMut<Arrivals>,
) {
    let may_wear_stone = |(material, weathered): (&MeshMaterial3d<StandardMaterial>, bool)| {
        weathered || material.0.path().is_some_and(border::in_marked_model)
    };
    if unavailable.is_none()
        && (*detail != SurfaceDetail::Classic
            || meshes.get(inserted.entity).is_ok_and(may_wear_stone))
    {
        arrivals.0.push(inserted.entity);
    }
}

/// What the app knows of the stone shader. A headless app loads none.
#[derive(SystemParam)]
struct ShaderState<'w> {
    shader: Option<Res<'w, StoneShader>>,
    server: Option<Res<'w, AssetServer>>,
    watch: Res<'w, ShaderWatch<Stone>>,
    retry: Res<'w, ShaderRetry>,
}

impl ShaderState<'_> {
    fn load_state(&self) -> Option<LoadState> {
        let shader = self.shader.as_ref()?;
        Some(self.server.as_ref()?.load_state(shader.0.id()))
    }

    fn not_loaded_yet(&self) -> bool {
        self.load_state().is_some_and(|state| !state.is_loaded())
    }

    fn give_up_if_broken(
        &self,
        backlog: Option<&PipelineBacklog>,
        commands: &mut Commands,
    ) -> Option<String> {
        let report = self.watch.report();
        report.give_up_if_broken(self.load_state(), self.retry.0, backlog, commands)
    }
}

// Home's other materials leave a broken shader as the stone does. The watch of a shader is the
// water's own, and the stone, a module of the water, hands it on.
impl<S: WatchedShader> ShaderWatch<S> {
    /// Shares one watch of the shader between the main and the render world.
    pub(in crate::home) fn add_to(app: &mut App) {
        add_shader_watch::<S>(app);
    }
}

impl ShaderReport {
    /// The seconds of unbroken retrying: `so_far` and what of this frame counts as waiting.
    pub(in crate::home) fn retried_s(&self, so_far: f32, frame_s: f32) -> f32 {
        match self {
            Self::Retrying(_) => so_far + city::counted_wait_s(frame_s),
            Self::Clear | Self::Failed(_) => 0.0,
        }
    }

    /// Gives the shader up if it can never be built, and returns why. The pipelines of a stuck
    /// shader are stranded, so that nobody waits for them.
    pub(in crate::home) fn give_up_if_broken(
        self,
        load: Option<LoadState>,
        retried_s: f32,
        backlog: Option<&PipelineBacklog>,
        commands: &mut Commands,
    ) -> Option<String> {
        let reason = match broken_shader(self, load, retried_s)? {
            Breakage::Failed(reason) => reason,
            Breakage::Stuck(reason) => {
                // All else has had the limit's time to build, so what still waits is stuck.
                let stranded = backlog.map_or(0, PipelineBacklog::pending);
                commands.insert_resource(StrandedPipelines(stranded));
                reason
            }
        };
        Some(reason)
    }
}

/// Why the stone shader can never be built.
#[derive(Debug, PartialEq, Eq)]
enum Breakage {
    /// Its file or a pipeline of it failed. Bevy lets a failed pipeline go.
    Failed(String),
    /// Bevy has retried a pipeline of it past the limit, and keeps that one queued for good.
    Stuck(String),
}

/// Whether the stone shader can never be built, having been retried for `retried_s` without a
/// break. Marked meshes wear it on every launch, so a retry is given the flow shader's limit.
fn broken_shader(
    report: ShaderReport,
    load: Option<LoadState>,
    retried_s: f32,
) -> Option<Breakage> {
    match (report, load) {
        (ShaderReport::Failed(reason), _) => Some(Breakage::Failed(reason)),
        (_, Some(LoadState::Failed(error))) => Some(Breakage::Failed(error.to_string())),
        (ShaderReport::Retrying(reason), _) if retried_s >= city::FLOW_SHADER_RETRY_LIMIT_S => {
            Some(Breakage::Stuck(reason))
        }
        _ => None,
    }
}

/// Each retry is timed from its own start.
fn time_the_retry(
    watch: Res<ShaderWatch<Stone>>,
    time: Res<Time<Real>>,
    mut retry: ResMut<ShaderRetry>,
) {
    retry.0 = watch.report().retried_s(retry.0, time.delta_secs());
}

/// Whether a noted mesh still wears plain what the stone material is to replace, so that Home's
/// cover waits for it: a marked material's border, and while the stone is on a stone map. A shader
/// given up on notes no mesh.
pub(in crate::home) fn stone_pending(world: &World) -> bool {
    world.get_resource::<Arrivals>().is_some_and(|arrivals| {
        still_plain(world, &arrivals.0, |source, name| {
            border::is_marked(source, name) || is_to_wear_stone(world, source, name)
        })
    })
}

/// Whether the stone is on and `source` shows stone.
fn is_to_wear_stone(world: &World, source: &Handle<StandardMaterial>, name: Option<&str>) -> bool {
    let is_on = world
        .get_resource::<SurfaceDetail>()
        .is_some_and(|detail| *detail != SurfaceDetail::Classic);
    is_on
        && world
            .get_resource::<Assets<StandardMaterial>>()
            .and_then(|materials| materials.get(source))
            .is_some_and(|material| laying_of(material, name).is_some())
}

/// The stone materials in use and the assets that hold them.
#[derive(SystemParam)]
struct Stones<'w> {
    by_source: ResMut<'w, StoneMaterials>,
    assets: ResMut<'w, Assets<StoneMaterial>>,
    incoming: ResMut<'w, IncomingMaps>,
}

impl Stones<'_> {
    /// The stone materials of `source`, made on first use.
    fn of_source(
        &mut self,
        source: &Handle<StandardMaterial>,
        material: &StandardMaterial,
        variation: StoneVariation,
    ) -> SourceStone {
        if let Some(stone) = self.by_source.0.get(&source.id()) {
            return stone.clone();
        }
        let stone = self.made_for(material, variation);
        self.by_source.0.insert(source.id(), stone.clone());
        stone
    }

    fn made_for(&mut self, material: &StandardMaterial, variation: StoneVariation) -> SourceStone {
        if variation.relief.is_none() && variation.grain_maps.is_none() {
            return SourceStone::One(self.add(material, variation));
        }
        let flat = StoneVariation {
            joints: DeepJoints::Off,
            ..variation.clone()
        };
        let bare = StoneVariation {
            grain: StoneGrain::Off,
            ..flat.clone()
        };
        SourceStone::ByReach(ReachMaterials {
            near: self.add(material, variation),
            middle: self.add(material, flat),
            far: self.add(material, bare),
        })
    }

    fn add(
        &mut self,
        material: &StandardMaterial,
        variation: StoneVariation,
    ) -> Handle<StoneMaterial> {
        self.incoming.0.extend(variation.further_maps());
        self.assets.add(weathered_copy(material, variation))
    }

    fn is_bordered(&self, stone: &Handle<StoneMaterial>) -> bool {
        self.assets
            .get(stone)
            .is_some_and(|material| material.extension.seam.is_some())
    }

    fn set_look(&mut self, look: &Look) {
        for stone in self.by_source.0.values() {
            for (handle, joints, grain) in stone.with_close_detail(*look.joints, *look.grain) {
                if let Some(mut material) = self.assets.get_mut(handle) {
                    material.extension.detail = *look.detail;
                    material.extension.strength = *look.strength;
                    material.extension.joints = joints;
                    material.extension.grain = grain;
                    bind_the_drawn_maps(&mut material);
                    self.incoming.0.extend(material.extension.further_maps());
                }
            }
        }
    }
}

fn give_up_on_a_broken_shader(
    mut commands: Commands,
    shader: ShaderState,
    weathered: Weathered,
    samples: Query<Entity, With<samples::Sample>>,
    mut stones: ResMut<StoneMaterials>,
    mut arrivals: ResMut<Arrivals>,
    backlog: Option<Res<PipelineBacklog>>,
) {
    let Some(reason) = shader.give_up_if_broken(backlog.as_deref(), &mut commands) else {
        return;
    };
    warn!("City stone: the shader cannot be built, the city keeps its plain materials: {reason}");
    // Before the plain materials return, so that their arrival is not noted again.
    commands.insert_resource(StoneUnavailable);
    for sample in &samples {
        commands.entity(sample).despawn();
    }
    for (mesh, plain, replaced, _) in &weathered {
        restore_plain(&mut commands, mesh, plain, replaced);
    }
    stones.0.clear();
    arrivals.0.clear();
}

/// Gives a weathered mesh its own material back. A plain material that other code put on the mesh
/// meanwhile wins.
fn restore_plain(commands: &mut Commands, mesh: Entity, plain: &PlainMaterial, replaced: bool) {
    let mut mesh = commands.entity(mesh);
    mesh.remove::<(
        MeshMaterial3d<StoneMaterial>,
        PlainMaterial,
        WearsBorderMaterial,
        ReachMaterials,
    )>();
    if !replaced {
        mesh.insert(MeshMaterial3d(plain.0.clone()));
    }
}

/// What the stone is drawn with: off or on, faded or not, how strongly, with which joints, and with
/// the grain or not.
#[derive(SystemParam)]
struct Look<'w> {
    detail: Res<'w, SurfaceDetail>,
    strength: Res<'w, StoneStrength>,
    joints: Res<'w, DeepJoints>,
    grain: Res<'w, StoneGrain>,
}

impl Look<'_> {
    /// Whether a mesh shows more from close by: its joints, its grain or both.
    fn close_detail_is_drawn(&self) -> bool {
        self.joints.is_drawn_on(*self.detail) || self.grain.is_drawn_on(*self.detail)
    }

    /// Whether what says so may have changed.
    fn close_detail_switched(&self) -> bool {
        self.joints.is_changed() || self.grain.is_changed() || self.detail.is_changed()
    }

    /// The variation of the material of a mesh with this laying, border, relief and grain, if it
    /// wears the stone material at all: with the detail off only a marked mesh does.
    fn variation(
        &self,
        laying: Option<Laying>,
        border: Option<Border>,
        relief: Option<Relief>,
        grain_maps: Option<GrainMaps>,
    ) -> Option<StoneVariation> {
        let plain = border.is_none() && *self.detail == SurfaceDetail::Classic;
        let stone = laying.or(border.as_ref().map(|_| Laying::Unbroken));
        let floor = border.as_ref().and_then(|border| border.floor.clone());
        let (seam, incoming) = border.map(|border| (border.seam, border.incoming)).unzip();
        stone.filter(|_| !plain).map(|laying| StoneVariation {
            detail: *self.detail,
            strength: *self.strength,
            laying,
            seam,
            incoming,
            floor,
            joints: *self.joints,
            relief,
            grain: *self.grain,
            grain_maps,
            lamps: lamp_light::MAP,
        })
    }
}

fn look_changed(look: Look) -> bool {
    look.detail.is_changed()
        || look.strength.is_changed()
        || look.joints.is_changed()
        || look.grain.is_changed()
}

/// Switching on notes every mesh there is, switching off gives each unmarked one its own material
/// back, and a change of look reaches the stone materials. The stone materials stay for the next
/// switch on, but for those whose source is gone.
fn follow_look(
    mut commands: Commands,
    look: Look,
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
    stones.set_look(&look);
    if *look.detail == SurfaceDetail::Classic {
        for (mesh, plain, replaced, bordered) in &weathered {
            if !bordered {
                restore_plain(&mut commands, mesh, plain, replaced);
            }
        }
        commands.remove_resource::<StoneWarmUp>();
        return;
    }
    if weathered.iter().all(|(.., bordered)| bordered) {
        arrivals.0 = meshes.iter().collect();
    }
    // A launch with the stone on is no switch on: the city's own warm-up waits for its pipelines,
    // and a ready line here would come before the city has a mesh.
    if !look.detail.is_added() {
        commands.insert_resource(StoneWarmUp::default());
    }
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

/// A mesh with a plain material and the name its model gave that material.
type PlainMeshes<'w, 's> = Query<
    'w,
    's,
    (
        &'static MeshMaterial3d<StandardMaterial>,
        Option<&'static GltfMaterialName>,
    ),
    With<Mesh3d>,
>;

/// The noted meshes and the materials they arrived with.
#[derive(SystemParam)]
struct Arrived<'w, 's> {
    meshes: PlainMeshes<'w, 's>,
    materials: Res<'w, Assets<StandardMaterial>>,
}

/// What the city adds to a material's own maps: the border at a seam, the relief of the joints and
/// the grain.
#[derive(SystemParam)]
struct CityAdditions<'w, 's> {
    borders: Borders<'w, 's>,
    reliefs: Reliefs<'w, 's>,
    grains: Grains<'w, 's>,
}

/// Gives each noted mesh of a stone map its source's stone material. Until the shader has loaded the
/// meshes stay noted: a stone pipeline would only wait for it, and the city's warm-up with it.
fn swap_in_stone(
    mut commands: Commands,
    mut arrivals: ResMut<Arrivals>,
    mut stones: Stones,
    look: Look,
    mut additions: CityAdditions,
    shader: ShaderState,
    arrived: Arrived,
) {
    if shader.not_loaded_yet() {
        return;
    }
    for mesh in std::mem::take(&mut arrivals.0) {
        let Ok((MeshMaterial3d(source), name)) = arrived.meshes.get(mesh) else {
            continue;
        };
        let Some(material) = arrived.materials.get(source) else {
            arrivals.0.push(mesh);
            continue;
        };
        let name = name.map(|name| name.0.as_str());
        let map = stone_map_of(material, name);
        let border = additions.borders.of(source, material, name);
        let family = map.and_then(|map| map.family);
        let relief = additions.reliefs.of(material, family);
        let grain_maps = (map.is_some() || border.is_some())
            .then(|| Grain::of_stone(family, name))
            .flatten()
            .and_then(|grain| additions.grains.of(material, grain));
        let laying = laying_of(material, name);
        let Some(variation) = look.variation(laying, border, relief, grain_maps) else {
            // Other code may have replaced a weathered mesh's material: that one wins.
            commands.entity(mesh).remove::<(
                MeshMaterial3d<StoneMaterial>,
                PlainMaterial,
                WearsBorderMaterial,
                ReachMaterials,
            )>();
            continue;
        };
        let stone = stones.of_source(source, material, variation);
        let bordered = stones.is_bordered(stone.full());
        let mut mesh = commands.entity(mesh);
        mesh.remove::<(
            MeshMaterial3d<StandardMaterial>,
            WearsBorderMaterial,
            ReachMaterials,
        )>()
        .insert((
            MeshMaterial3d(stone.full().clone()),
            PlainMaterial(source.clone()),
        ));
        if bordered {
            mesh.insert(WearsBorderMaterial);
        }
        if let Some(stones) = stone.by_reach() {
            mesh.insert(stones.clone());
        }
    }
}

/// The source's every setting and map, with the weathering over them.
fn weathered_copy(source: &StandardMaterial, variation: StoneVariation) -> StoneMaterial {
    let mut stone = ExtendedMaterial {
        base: source.clone(),
        extension: variation,
    };
    bind_the_drawn_maps(&mut stone);
    stone
}

/// Puts the floor's map of a border and the maps of what is drawn close by into the slots that the
/// stone's own maps leave free.
fn bind_the_drawn_maps(stone: &mut StoneMaterial) {
    bind_the_floor(stone);
    bind_the_drawn_relief(stone);
    bind_the_drawn_grain(stone);
}

/// Fills the emissive slot with the floor's map beside sandy dark rock, at every detail and from any
/// distance. `border` gives such a map only to a stone that does not glow, and the dark rock has no
/// joints whose relief would want the slot.
fn bind_the_floor(stone: &mut StoneMaterial) {
    if let Some(floor) = &stone.extension.floor {
        stone.base.emissive_texture = Some(floor.clone());
    }
}

/// Fills the emissive slot with the relief while the joints are drawn deep, and empties it while
/// they are not. The slot of a stone without a relief is its own.
fn bind_the_drawn_relief(stone: &mut StoneMaterial) {
    if stone.extension.relief.is_some() {
        let drawn = stone.extension.drawn_relief();
        stone.base.emissive_texture = drawn.map(|relief| relief.map.clone());
    }
}

/// The same for the grain's two slots.
fn bind_the_drawn_grain(stone: &mut StoneMaterial) {
    if stone.extension.grain_maps.is_some() {
        match stone.extension.drawn_grain() {
            Some(maps) => maps.lay_on(&mut stone.base),
            None => grain::lift_off(&mut stone.base),
        }
    }
}

/// What `material` shows if it is stone to be weathered, by its colour map's place in the release
/// and, for a map embedded in its model, by the material's name there.
fn stone_map_of(material: &StandardMaterial, name: Option<&str>) -> Option<StoneMap> {
    let colour = material.base_color_texture.as_ref()?.path()?;
    stone_map_at(colour, name)
}

/// How the stone that `material` shows is laid: stone to be weathered, or stone that stays as drawn.
fn laying_of(material: &StandardMaterial, name: Option<&str>) -> Option<Laying> {
    stone_map_of(material, name)
        .map(|map| map.laying)
        .or_else(|| {
            let as_drawn = is_the_greenhouses_stone(name) || shows_stone_as_drawn(material);
            as_drawn.then_some(Laying::AsDrawn)
        })
}

/// By its name: its maps are also those of the roof kerbs and of its own bronze, which the lamps do
/// not light.
fn is_the_greenhouses_stone(name: Option<&str>) -> bool {
    name.is_some_and(|name| [GREENHOUSE_STONE, STONE_FOOT].contains(&name))
}

fn shows_stone_as_drawn(material: &StandardMaterial) -> bool {
    material
        .base_color_texture
        .as_ref()
        .and_then(Handle::path)
        .filter(|colour| colour.label().is_none())
        .and_then(|colour| shared_family(colour.path()))
        .is_some_and(|family| AS_DRAWN_FAMILIES.contains(&family))
}

fn stone_map_at(colour: &AssetPath, name: Option<&str>) -> Option<StoneMap> {
    match colour.label() {
        None => shared_stone_map(colour.path()),
        Some(_) => embedded_stone_map(colour.path(), name?),
    }
}

fn is_in(file: &Path, folders: [&str; 2]) -> bool {
    folders
        .iter()
        .any(|folder| file.parent() == Some(Path::new(folder)))
}

/// The family whose shared colour map lies at `map`, of whatever material.
fn shared_family(map: &Path) -> Option<&str> {
    if !is_in(map, MAP_FOLDERS) {
        return None;
    }
    let name = map.file_name()?.to_str()?;
    COLOUR_MAP_ENDS
        .iter()
        .find_map(|end| name.strip_suffix(end))
}

fn shared_stone_map(map: &Path) -> Option<StoneMap> {
    let (family, laying) = stone_family(shared_family(map)?)?;
    Some(StoneMap {
        laying,
        family: Some(family),
    })
}

/// The stone family called `name`, and how its maps are laid.
fn stone_family(name: &str) -> Option<(&'static str, Laying)> {
    STONE_FAMILIES.into_iter().find(|(stone, _)| *stone == name)
}

/// How the maps of `family` are laid, if it is a stone family.
fn family_laying(family: &str) -> Option<Laying> {
    stone_family(family).map(|(_, laying)| laying)
}

fn embedded_stone_map(model: &Path, name: &str) -> Option<StoneMap> {
    if !is_in(model, MODEL_FOLDERS) {
        return None;
    }
    EMBEDDED_STONE.contains(&name).then_some(StoneMap {
        laying: Laying::Unbroken,
        family: None,
    })
}

/// Logs the frame of each switch, for the walk's matched GPU windows.
fn toggle_stone(
    keys: Res<ButtonInput<KeyCode>>,
    frame: Res<FrameCount>,
    mut detail: ResMut<SurfaceDetail>,
    mut strength: ResMut<StoneStrength>,
) {
    let (next_detail, next_strength) = if keys.just_pressed(STONE_KEY) {
        stepped(*detail, *strength)
    } else if keys.just_pressed(UNFILTERED_KEY) {
        (refiltered(*detail), *strength)
    } else {
        return;
    };
    let detail_changed = detail.set_if_neq(next_detail);
    let strength_changed = strength.set_if_neq(next_strength);
    if detail_changed || strength_changed {
        let state = state_name(next_detail, next_strength);
        info!("City stone: {state} at frame {}", frame.0);
    }
}

/// Off, medium, strong and off again. Medium to strong keeps the fade as it is.
fn stepped(detail: SurfaceDetail, strength: StoneStrength) -> (SurfaceDetail, StoneStrength) {
    match (detail, strength) {
        (SurfaceDetail::Classic, _) => (SurfaceDetail::Procedural, StoneStrength::Medium),
        (on, StoneStrength::Medium) => (on, StoneStrength::Strong),
        (_, StoneStrength::Strong) => (SurfaceDetail::Classic, StoneStrength::Medium),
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

/// The name of the state in the log.
fn state_name(detail: SurfaceDetail, strength: StoneStrength) -> String {
    match detail {
        SurfaceDetail::Classic => "off".to_owned(),
        SurfaceDetail::Procedural => strength.name().to_owned(),
        SurfaceDetail::Unfiltered => format!("{} unfiltered", strength.name()),
    }
}

#[cfg(test)]
pub(in crate::home) fn test_stone_material() -> StoneMaterial {
    let variation = StoneVariation {
        detail: SurfaceDetail::Classic,
        strength: StoneStrength::Medium,
        laying: Laying::Unbroken,
        seam: None,
        incoming: None,
        floor: None,
        joints: DeepJoints::default(),
        relief: None,
        grain: StoneGrain::default(),
        grain_maps: None,
        lamps: lamp_light::MAP,
    };
    weathered_copy(&StandardMaterial::default(), variation)
}

/// A marked mesh's material, which binds `incoming` as its second map.
#[cfg(test)]
pub(in crate::home) fn test_bordered_stone_material(incoming: Handle<Image>) -> StoneMaterial {
    let mut material = test_stone_material();
    material.extension.seam = Some(Seam {
        side: border::Side::Paving,
        city_root: Vec3::ZERO,
    });
    material.extension.incoming = Some(incoming);
    material
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf, time::Duration};

    use bevy::{
        app::SubApp,
        asset::RenderAssetUsages,
        ecs::schedule::{ScheduleLabel, SingleThreadedExecutor},
        log::tracing_subscriber::{self, util::SubscriberInitExt},
        mesh::{MeshVertexBufferLayouts, PrimitiveTopology},
        render::{
            RenderApp,
            render_resource::{Face, FragmentState},
        },
        shader::ShaderDefVal,
        state::app::StatesPlugin,
        time::TimeUpdateStrategy,
    };
    use serde_json::Value;

    use super::{border::Family, *};
    use crate::tests::Scratch;

    const ASHLAR: &str = "modules/maps/ashlar-colour.ktx2";

    /// The pieces the stone needs, wired by the plugin's own `add_city_stone`, with the stone Off,
    /// asked for by name: the plain city these tests start from.
    pub(super) fn stone_app(args: &[&str]) -> App {
        let mut app = launched_stone_app(args);
        choose(&mut app, CityStone::Off);
        app
    }

    fn choose(app: &mut App, choice: CityStone) {
        let (detail, strength) = choice.look();
        app.insert_resource(detail).insert_resource(strength);
    }

    /// `stone_app` as a launch without a settings file leaves it.
    fn launched_stone_app(args: &[&str]) -> App {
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
    pub(super) fn source(app: &mut App, map: &str) -> Handle<StandardMaterial> {
        let colour: Handle<Image> = app.world().resource::<AssetServer>().load(map.to_owned());
        app.world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial {
                base_color_texture: Some(colour),
                ..default()
            })
    }

    pub(super) fn mesh(app: &mut App, material: &Handle<StandardMaterial>) -> Entity {
        app.world_mut()
            .spawn((Mesh3d::default(), MeshMaterial3d(material.clone())))
            .id()
    }

    pub(super) fn stone_of(app: &App, mesh: Entity) -> Option<AssetId<StoneMaterial>> {
        app.world()
            .get::<MeshMaterial3d<StoneMaterial>>(mesh)
            .map(|material| material.0.id())
    }

    pub(super) fn plain_of(app: &App, mesh: Entity) -> Option<AssetId<StandardMaterial>> {
        app.world()
            .get::<MeshMaterial3d<StandardMaterial>>(mesh)
            .map(|material| material.0.id())
    }

    pub(super) fn switch(app: &mut App, detail: SurfaceDetail) {
        app.insert_resource(detail);
        app.update();
    }

    fn count<C: Component>(app: &mut App) -> usize {
        let mut wearing = app.world_mut().query::<&C>();
        wearing.iter(app.world()).count()
    }

    pub(super) fn noted(app: &App) -> usize {
        app.world().resource::<Arrivals>().0.len()
    }

    pub(super) fn weathered(app: &App, mesh: Entity) -> &StoneMaterial {
        let id = stone_of(app, mesh).expect("a stone material");
        app.world()
            .resource::<Assets<StoneMaterial>>()
            .get(id)
            .expect("the stone material")
    }

    /// A mesh whose model named its material `name`.
    pub(super) fn named_mesh(
        app: &mut App,
        material: &Handle<StandardMaterial>,
        name: &str,
    ) -> Entity {
        let mesh = mesh(app, material);
        app.world_mut()
            .entity_mut(mesh)
            .insert(GltfMaterialName(name.to_owned()));
        mesh
    }

    fn press(app: &mut App, key: KeyCode) -> (SurfaceDetail, StoneStrength) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release_all();
        keys.clear();
        keys.press(key);
        app.update();
        let detail = *app.world().resource::<SurfaceDetail>();
        (detail, *app.world().resource::<StoneStrength>())
    }

    fn map_laying(colour: &AssetPath, name: Option<&str>) -> Option<Laying> {
        stone_map_at(colour, name).map(|stone| stone.laying)
    }

    fn laying_at(path: &str, name: Option<&str>) -> Option<Laying> {
        map_laying(&AssetPath::from(path.to_owned()), name)
    }

    #[test]
    fn only_the_shared_colour_maps_of_stone_families_are_stone() {
        for folder in ["city://modules/maps", "gardens://replacements/maps"] {
            for (family, laying) in STONE_FAMILIES {
                for end in ["png", "ktx2"] {
                    let map = format!("{folder}/{family}-colour.{end}");
                    assert_eq!(laying_at(&map, None), Some(laying), "{map}");
                }
            }
        }
        for other in [
            "city://modules/maps/roof-colour.ktx2",
            "city://modules/maps/garden-colour.ktx2",
            "city://modules/maps/alloy-colour.ktx2",
            "city://modules/maps/old-brass-colour.ktx2",
            "city://modules/maps/glass-colour.ktx2",
            "city://modules/maps/quarry-colour.ktx2",
            "city://modules/maps/hall-bronze-colour.ktx2",
            "city://modules/maps/hall-plate-colour.ktx2",
            "city://modules/maps/ashlar-normal.ktx2",
            "city://modules/maps/ashlar-mr.ktx2",
            "city://modules/maps/ashlar-colour.jpg",
            "city://modules/detail/ashlar-colour.ktx2",
            "gardens://species/maps/ashlar-colour.ktx2",
            "gardens://replacements/maps/garden-colour.ktx2",
            "city://modules/detail/cliff.glb#Texture3",
            "city://modules/maps/flags-colour.ktx2#Texture0",
        ] {
            assert_eq!(laying_at(other, None), None, "{other}");
        }
        let untextured = StandardMaterial::default();
        assert_eq!(stone_map_of(&untextured, Some("RC17 | stone")), None);
    }

    #[test]
    fn each_block_map_has_its_own_grid_with_an_even_number_of_rows() {
        let grids = STONE_FAMILIES.map(|(family, laying)| match laying {
            Laying::Blocks(grid) => (family, grid.columns, grid.rows),
            Laying::Unbroken | Laying::AsDrawn => (family, 0, 0),
        });

        assert_eq!(
            grids,
            [
                ("ashlar", 6, 12),
                ("worn-ashlar", 4, 8),
                ("flags", 7, 8),
                ("coping", 4, 4),
                ("worn-coping", 3, 4),
                ("rift", 0, 0),
                ("basalt", 0, 0),
                ("bank-rock", 0, 0),
                ("hall-stone", 0, 0),
                ("hall-slate", 0, 0),
                ("house-rift", 0, 0),
                ("rock-floor", 0, 0),
            ]
        );
        // Every second row is shifted, so an odd number would break the courses between repeats.
        assert!(grids.iter().all(|(_, _, rows)| rows.is_multiple_of(2)));
    }

    #[test]
    fn a_stone_map_embedded_in_a_city_model_is_known_by_its_materials_name() {
        let understory = "city://modules/detail/understory.glb#Texture2";

        for name in ["RC17 | stone", "RC17 | basalt", "RC17 | coping"] {
            assert_eq!(
                laying_at(understory, Some(name)),
                Some(Laying::Unbroken),
                "{name}"
            );
        }
        for name in ["RC17 | earth", "Canal | Silt", "Canal | Grove1", "Brass"] {
            assert_eq!(laying_at(understory, Some(name)), None, "{name}");
        }
        assert_eq!(
            laying_at(understory, None),
            None,
            "a material without a name"
        );
        let far_compass = "city://modules/distance/compass.glb#Texture0";
        assert_eq!(
            laying_at(far_compass, Some("Limestone.001")),
            laying_at(far_compass, Some("Limestone")),
        );
        assert_eq!(
            laying_at(far_compass, Some("Limestone.001")),
            Some(Laying::Unbroken)
        );
        let elsewhere = "models/residents/resident.glb#Texture0";
        assert_eq!(laying_at(elsewhere, Some("Limestone")), None);
    }

    #[test]
    fn a_mesh_with_an_embedded_map_is_weathered_only_if_its_name_is_a_stones() {
        let mut app = stone_app(&[]);
        let stone = source(&mut app, "modules/detail/understory.glb#Texture1");
        let earth = source(&mut app, "modules/detail/understory.glb#Texture4");
        let rock = named_mesh(&mut app, &stone, "RC17 | stone");
        let bed = named_mesh(&mut app, &earth, "RC17 | earth");
        switch(&mut app, SurfaceDetail::Procedural);

        let uniform = StoneUniform::from(&weathered(&app, rock).extension);
        assert_eq!((uniform.columns, uniform.rows), (0.0, 0.0));
        assert_eq!(plain_of(&app, bed), Some(earth.id()));
        assert_eq!(stone_of(&app, bed), None);
    }

    const STEP_STONES: &str = "modules/maps/step-stones-colour.ktx2";

    /// The defines that are on in the pipeline of a bare mesh with `key`.
    fn defines_of(key: StoneKey) -> Vec<ShaderDefVal> {
        let mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0_f32; 3]; 3]);
        let layout = mesh.get_mesh_vertex_buffer_layout(&mut MeshVertexBufferLayouts::default());
        let mut descriptor = RenderPipelineDescriptor {
            fragment: Some(FragmentState::default()),
            ..default()
        };
        key.define(&mut descriptor, &layout);
        let mut defines = descriptor.fragment.expect("kept").shader_defs;
        // The template also names each detail that is off.
        defines.retain(|define| !matches!(define, ShaderDefVal::Bool(_, false)));
        defines
    }

    #[test]
    fn the_step_stones_take_the_lamps_light_and_nothing_else_while_the_stone_is_on() {
        // A city whose floors have a grain and whose laid stone has deep joints.
        let mut app = near::tests::near_app();
        near::tests::list_the_grain(&mut app);
        let steps = source(&mut app, STEP_STONES);
        let flags = source(&mut app, "modules/maps/flags-colour.ktx2");
        let names = ["Stairs | Step stones", "Stairs | Walked steps"];
        let stairs = names.map(|name| named_mesh(&mut app, &steps, name));
        let floor = named_mesh(&mut app, &flags, "Houses | Paving");

        for detail in [SurfaceDetail::Procedural, SurfaceDetail::Unfiltered] {
            switch(&mut app, detail);

            let paving = StoneKey::from(&weathered(&app, floor).extension);
            assert!(paving.grained && paving.joint_sheet.is_some(), "a control");
            assert!(defines_of(paving).len() > 1, "a control");
            for stair in stairs {
                let key = StoneKey::from(&weathered(&app, stair).extension);
                let as_drawn = [AS_DRAWN_DEF, lamp_light::SHADER_DEF].map(ShaderDefVal::from);
                assert_eq!(defines_of(key), as_drawn, "{detail:?}");
            }
        }
    }

    #[test]
    fn the_step_stones_keep_their_maps_and_get_their_own_material_back() {
        let mut app = stone_app(&[]);
        let steps = source(&mut app, STEP_STONES);
        let occlusion: Handle<Image> = app
            .world()
            .resource::<AssetServer>()
            .load("modules/maps/step-stones-mr.ktx2");
        app.world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .get_mut(&steps)
            .expect("the source")
            .occlusion_texture = Some(occlusion.clone());
        let stair = named_mesh(&mut app, &steps, "Stairs | Step stones");
        switch(&mut app, SurfaceDetail::Procedural);

        let base = &weathered(&app, stair).base;
        assert_eq!(base.occlusion_texture, Some(occlusion));
        assert_eq!(base.emissive_texture, None);
        assert_eq!(base.depth_map, None);

        switch(&mut app, SurfaceDetail::Classic);
        assert_eq!(plain_of(&app, stair), Some(steps.id()));
        assert_eq!(stone_of(&app, stair), None);
    }

    #[test]
    fn only_the_shared_colour_maps_of_steps_and_door_frames_are_stone_as_drawn() {
        let mut app = stone_app(&[]);
        for (map, laying) in [
            (
                "modules/maps/great-door-near-stone-colour.ktx2",
                Some(Laying::AsDrawn),
            ),
            (
                "modules/maps/great-door-grey-far-stone-colour.ktx2",
                Some(Laying::AsDrawn),
            ),
            ("modules/maps/great-door-near-stone-orm.ktx2", None),
            (STEP_STONES, Some(Laying::AsDrawn)),
            ("modules/maps/step-stones-colour.png", Some(Laying::AsDrawn)),
            ("modules/maps/step-stones-mr.ktx2", None),
            ("modules/maps/stair-railing-colour.ktx2", None),
            ("modules/detail/step-stones-colour.ktx2", None),
            ("modules/maps/step-stones-colour.ktx2#Texture0", None),
            (ASHLAR, Some(blocks(6, 12))),
        ] {
            let material = source(&mut app, map);
            let materials = app.world().resource::<Assets<StandardMaterial>>();
            let material = materials.get(&material).expect("the source");
            assert_eq!(laying_of(material, None), laying, "{map}");
        }
        // What asks for a stone's joints, grain and cells finds none here.
        let steps = AssetPath::from(STEP_STONES);
        assert_eq!(stone_map_at(&steps, Some("Stairs | Step stones")), None);
    }

    #[test]
    fn a_greenhouses_stone_is_as_drawn_and_the_roof_kerbs_with_its_maps_stay_plain() {
        let mut app = stone_app(&[]);
        let shared = source(&mut app, "modules/maps/roof-stone-colour.ktx2");
        let materials = app.world().resource::<Assets<StandardMaterial>>();
        let shared = materials.get(&shared).expect("the source");
        for lit in ["Greenhouse | Terrace stone", "Greenhouse | Stone foot"] {
            assert_eq!(laying_of(shared, Some(lit)), Some(Laying::AsDrawn), "{lit}");
        }
        for other in [Some("Roof | Kerb stone"), Some("Lantern | Bronze"), None] {
            assert_eq!(laying_of(shared, other), None, "{other:?}");
        }
    }

    #[test]
    fn the_cover_waits_for_the_step_stones_too() {
        let mut app = launched_stone_app(&[]);
        app.insert_resource(StoneShader(Handle::default()));
        let steps = source(&mut app, STEP_STONES);
        mesh(&mut app, &steps);
        app.update();
        assert!(stone_pending(app.world()), "while the shader loads");

        app.world_mut().remove_resource::<StoneShader>();
        app.update();
        assert!(!stone_pending(app.world()));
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
    fn a_mesh_that_arrives_before_the_first_frame_wears_the_strong_stone_in_it() {
        let mut app = launched_stone_app(&[]);
        let ashlar = source(&mut app, ASHLAR);
        let wall = mesh(&mut app, &ashlar);

        app.update();

        let stone = &weathered(&app, wall).extension;
        assert_eq!(stone.detail, SurfaceDetail::Procedural);
        assert_eq!(stone.strength, StoneStrength::Strong);
        assert_eq!(plain_of(&app, wall), None);
    }

    #[test]
    fn the_cover_waits_while_a_noted_stone_mesh_still_wears_plain() {
        let mut app = launched_stone_app(&[]);
        app.insert_resource(StoneShader(Handle::default()));
        let garden = source(&mut app, "modules/maps/garden-colour.ktx2");
        mesh(&mut app, &garden);
        app.update();
        assert!(!stone_pending(app.world()), "no stone to wait for");

        let ashlar = source(&mut app, ASHLAR);
        let wall = mesh(&mut app, &ashlar);
        app.update();
        assert!(stone_pending(app.world()), "while the shader loads");

        app.world_mut().remove_resource::<StoneShader>();
        app.update();
        assert!(stone_of(&app, wall).is_some());
        assert!(!stone_pending(app.world()));
    }

    #[test]
    fn with_the_stone_off_the_city_arrives_and_nothing_changes() {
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
    fn the_lamps_light_every_stone_but_one_with_the_detail_off() {
        for (detail, is_lit) in [
            (SurfaceDetail::Classic, false),
            (SurfaceDetail::Procedural, true),
            (SurfaceDetail::Unfiltered, true),
        ] {
            let defines = defines_of(StoneKey {
                surface: detail.into(),
                bordered: false,
                joint_sheet: None,
                grained: false,
            });
            let lamps = lamp_light::SHADER_DEF.into();
            assert_eq!(defines.contains(&lamps), is_lit, "{detail:?}");
        }
    }

    /// Stone on, without a seam, a relief or a grain.
    fn variation(strength: StoneStrength, laying: Laying) -> StoneVariation {
        StoneVariation {
            detail: SurfaceDetail::Procedural,
            strength,
            laying,
            seam: None,
            incoming: None,
            floor: None,
            joints: DeepJoints::default(),
            relief: None,
            grain: StoneGrain::default(),
            grain_maps: None,
            lamps: lamp_light::MAP,
        }
    }

    fn uniform(strength: StoneStrength, laying: Laying) -> StoneUniform {
        StoneUniform::from(&variation(strength, laying))
    }

    #[test]
    fn the_sides_marked_by_alpha_tell_the_shader_what_they_told_it_before() {
        let city_root = Vec3::new(0.0, 1600.0, 0.0);
        let plain = variation(StoneStrength::Strong, blocks(7, 8));
        // The other side's blocks were counted by the paving's repeat of 24 m.
        for (side, number, [columns, rows, repeat]) in [
            (border::Side::Paving, 0, [0.0, 0.0, 17.5]),
            (border::Side::Rock, 1, [7.0, 8.0, 24.0]),
            (border::Side::GreyRock, 2, [0.0, 0.0, 17.5]),
        ] {
            let told = StoneUniform::from(&StoneVariation {
                seam: Some(Seam { side, city_root }),
                ..plain.clone()
            });
            let before = StoneUniform {
                side: number,
                incoming_columns: columns,
                incoming_rows: rows,
                city_root,
                // No branch of these three sides reads the two that are taken as they are.
                incoming_tint: told.incoming_tint,
                incoming_from_sides: told.incoming_from_sides,
                incoming_repeat: repeat,
                ..StoneUniform::from(&plain)
            };
            assert_eq!(told, before, "{side:?}");
        }
    }

    #[test]
    fn stone_without_a_seam_asks_for_the_pipelines_and_the_bindings_it_asked_for() {
        use bevy::render::render_resource::BindlessResourceType::{
            DataBuffer, SamplerFiltering, Texture2d,
        };

        let on = [gt_surface::PROCEDURAL, lamp_light::SHADER_DEF];
        let unfiltered = [
            gt_surface::PROCEDURAL,
            gt_surface::UNFILTERED,
            lamp_light::SHADER_DEF,
        ];
        for (detail, defines) in [
            (SurfaceDetail::Classic, &[][..]),
            (SurfaceDetail::Procedural, &on[..]),
            (SurfaceDetail::Unfiltered, &unfiltered[..]),
        ] {
            let key = StoneKey::from(&StoneVariation {
                detail,
                ..variation(StoneStrength::Strong, blocks(7, 8))
            });
            let before = StoneKey {
                surface: detail.into(),
                bordered: false,
                joint_sheet: None,
                grained: false,
            };
            assert_eq!(key, before, "{detail:?}");
            let defines: Vec<_> = defines.iter().copied().map(ShaderDefVal::from).collect();
            assert_eq!(defines_of(key), defines, "{detail:?}");
        }

        let bound = StoneVariation::bindless_descriptor().expect("bindless");
        // Its uniform, the second map with its sampler, and the lamps' map.
        assert_eq!(
            bound.resources[50..],
            [DataBuffer, Texture2d, SamplerFiltering, Texture2d]
        );
    }

    #[test]
    fn strong_does_more_than_medium_in_every_way() {
        let values = |strength| {
            let values = uniform(strength, Laying::Unbroken);
            [
                values.block_tone,
                values.block_warmth,
                values.wide_tone,
                values.mottle_tone,
                values.dirt_tone,
                values.dirt_warmth,
            ]
        };

        let medium = values(StoneStrength::Medium);
        let strong = values(StoneStrength::Strong);

        assert!(medium.iter().all(|value| *value > 0.0), "{medium:?}");
        assert!(
            medium.iter().zip(&strong).all(|(less, more)| less < more),
            "{medium:?} {strong:?}"
        );
        // The darkest a pixel can get, a damp one of a dark block in a dark patch, keeps 38% of
        // the stone's own brightness.
        let darkest = STRONG.block_tone + STRONG.wide_tone + STRONG.dirt_tone;
        assert!(darkest < 0.65, "{darkest}");
    }

    #[test]
    fn only_stone_with_blocks_tells_the_shader_of_a_grid() {
        let grid = |laying| {
            let values = uniform(StoneStrength::Medium, laying);
            (values.columns, values.rows)
        };

        assert_eq!(grid(blocks(7, 8)), (7.0, 8.0));
        assert_eq!(grid(Laying::Unbroken), (0.0, 0.0));
    }

    #[test]
    fn a_change_of_fade_or_strength_reaches_the_materials_and_swaps_no_mesh() {
        let mut app = stone_app(&[]);
        let ashlar = source(&mut app, ASHLAR);
        let wall = mesh(&mut app, &ashlar);
        switch(&mut app, SurfaceDetail::Procedural);
        let stone = stone_of(&app, wall);
        assert_eq!(
            weathered(&app, wall).extension.strength,
            StoneStrength::Medium
        );

        for on in [SurfaceDetail::Unfiltered, SurfaceDetail::Procedural] {
            switch(&mut app, on);
            assert_eq!(stone_of(&app, wall), stone);
            assert_eq!(weathered(&app, wall).extension.detail, on);
        }
        app.insert_resource(StoneStrength::Strong);
        app.update();
        assert_eq!(stone_of(&app, wall), stone);
        assert_eq!(
            weathered(&app, wall).extension.strength,
            StoneStrength::Strong
        );
    }

    #[test]
    fn the_keys_exist_only_with_agent_playtest_and_start_from_the_strong_stone() {
        use StoneStrength::{Medium, Strong};
        use SurfaceDetail::{Classic, Procedural, Unfiltered};

        let mut plain = launched_stone_app(&[]);
        assert_eq!(press(&mut plain, STONE_KEY), (Procedural, Strong));
        assert_eq!(press(&mut plain, UNFILTERED_KEY), (Procedural, Strong));

        let mut played = launched_stone_app(&["--agent-playtest"]);
        assert_eq!(press(&mut played, UNFILTERED_KEY), (Unfiltered, Strong));
        assert_eq!(press(&mut played, UNFILTERED_KEY), (Procedural, Strong));
        assert_eq!(press(&mut played, STONE_KEY), (Classic, Medium));
        assert_eq!(press(&mut played, UNFILTERED_KEY), (Classic, Medium));
        assert_eq!(press(&mut played, STONE_KEY), (Procedural, Medium));
        assert_eq!(press(&mut played, STONE_KEY), (Procedural, Strong));
    }

    /// What `run` logs on the calling thread.
    pub(super) fn logged_by(scratch: &Scratch, run: impl FnOnce()) -> String {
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
    pub(super) fn log_on_this_thread(app: &mut App) {
        for schedule in [PreUpdate.intern(), Update.intern(), PostUpdate.intern()] {
            app.edit_schedule(schedule, |schedule| {
                schedule.set_executor(SingleThreadedExecutor::new());
            });
        }
    }

    #[test]
    fn each_press_logs_the_name_of_the_state() {
        let scratch = Scratch::new("city-stone-state-names");
        let mut app = launched_stone_app(&["--agent-playtest"]);
        log_on_this_thread(&mut app);

        let log = logged_by(&scratch, || {
            press(&mut app, STONE_KEY);
            press(&mut app, STONE_KEY);
            press(&mut app, STONE_KEY);
            press(&mut app, UNFILTERED_KEY);
            press(&mut app, STONE_KEY);
        });

        let states: Vec<&str> = log
            .lines()
            .filter_map(|line| line.split_once("City stone: "))
            .filter_map(|(_, rest)| rest.split_once(" at frame "))
            .map(|(state, _)| state)
            .filter(|state| *state != "ready")
            .collect();
        assert_eq!(
            states,
            ["off", "medium", "strong", "strong unfiltered", "off"]
        );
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
        app.update();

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
    fn a_launch_with_the_stone_on_announces_no_switch_on() {
        let scratch = Scratch::new("city-stone-launch-quiet");
        let mut app = launched_stone_app(&[]);
        log_on_this_thread(&mut app);
        let frame = Duration::from_millis(100);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(frame));

        let log = logged_by(&scratch, || (0..20).for_each(|_| app.update()));

        assert!(!log.contains("City stone: ready"), "{log}");
    }

    #[test]
    fn a_broken_shader_leaves_the_plain_city_and_one_warning() {
        let scratch = Scratch::new("city-stone-broken-shader");
        let mut app = launched_stone_app(&["--agent-playtest"]);
        log_on_this_thread(&mut app);
        let ashlar = source(&mut app, ASHLAR);
        let wall = mesh(&mut app, &ashlar);
        app.update();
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
        assert!(
            !app.world().contains_resource::<StrandedPipelines>(),
            "Bevy lets a failed pipeline go"
        );
        assert_eq!(
            log.matches("City stone:").count(),
            1,
            "the keys log nothing"
        );
        let detail = *app.world().resource::<SurfaceDetail>();
        assert_eq!(detail, SurfaceDetail::Procedural, "the keys do nothing");
        let strength = *app.world().resource::<StoneStrength>();
        assert_eq!(strength, StoneStrength::Strong, "the keys do nothing");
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
    fn a_retry_within_the_limit_or_a_shader_still_loading_is_no_reason_to_give_up() {
        let retrying = ShaderReport::Retrying("import".into());
        let limit = city::FLOW_SHADER_RETRY_LIMIT_S;
        assert_eq!(broken_shader(retrying.clone(), None, limit - 0.1), None);
        assert_eq!(
            broken_shader(retrying, None, limit),
            Some(Breakage::Stuck("import".into()))
        );
        assert_eq!(
            broken_shader(ShaderReport::Clear, Some(LoadState::Loading), limit),
            None
        );
    }

    #[test]
    fn a_long_frame_of_retrying_counts_a_tenth_of_a_second() {
        let retrying = ShaderReport::Retrying("import".into());
        assert_eq!(retrying.retried_s(0.0, 1.0), 0.1);
    }

    #[test]
    fn a_short_frame_of_retrying_counts_in_full() {
        let retrying = ShaderReport::Retrying("import".into());
        assert_eq!(retrying.retried_s(2.0, 0.0625), 2.0625);
    }

    #[test]
    fn a_shader_no_longer_retried_has_no_retrying_behind_it() {
        for report in [ShaderReport::Clear, ShaderReport::Failed("boom".into())] {
            assert_eq!(report.retried_s(2.0, 0.0625), 0.0, "{report:?}");
        }
    }

    /// A wall in the stone, two pipelines waiting, and frames that each take `frame`.
    fn waiting_wall_app(
        frame: Duration,
    ) -> (App, Entity, Handle<StandardMaterial>, PipelineBacklog) {
        let mut app = stone_app(&[]);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(frame));
        let backlog = PipelineBacklog::default();
        backlog.publish(2);
        app.insert_resource(backlog.clone());
        let ashlar = source(&mut app, ASHLAR);
        let wall = mesh(&mut app, &ashlar);
        switch(&mut app, SurfaceDetail::Procedural);
        (app, wall, ashlar, backlog)
    }

    /// As behind a dark screen, where a window that waits for it gets one picture a second.
    #[test]
    fn a_shader_retried_at_a_picture_a_second_has_the_limit_in_counted_time() {
        let (mut app, wall, ashlar, backlog) = waiting_wall_app(Duration::from_secs(1));
        app.world()
            .resource::<ShaderWatch<Stone>>()
            .publish(ShaderReport::Retrying("import".into()));

        (0..city::FLOW_SHADER_RETRY_LIMIT_S as usize + 2).for_each(|_| app.update());
        assert!(stone_of(&app, wall).is_some(), "still within the limit");
        assert!(!app.world().contains_resource::<StrandedPipelines>());
        // A frame counts a tenth of a second at most.
        (0..(city::FLOW_SHADER_RETRY_LIMIT_S / 0.1) as usize).for_each(|_| app.update());

        assert_eq!(plain_of(&app, wall), Some(ashlar.id()));
        let stranded = *app.world().resource::<StrandedPipelines>();
        assert_eq!(stranded.still_compiling(backlog.pending()), 0);
    }

    #[test]
    fn a_shader_retried_past_the_limit_leaves_the_plain_city_and_strands_its_pipelines() {
        let scratch = Scratch::new("city-stone-stuck-shader");
        let (mut app, wall, ashlar, backlog) = waiting_wall_app(Duration::from_millis(100));
        log_on_this_thread(&mut app);
        let watch = app.world().resource::<ShaderWatch<Stone>>().clone();
        let seen = |app: &mut App, report: ShaderReport, frames: u32| {
            watch.publish(report);
            (0..frames).for_each(|_| app.update());
        };
        let retrying = ShaderReport::Retrying("Shader import not yet available.".into());
        // Ten frames of a tenth of a second are a second.
        let short = (city::FLOW_SHADER_RETRY_LIMIT_S as u32 - 1) * 10;

        let log = logged_by(&scratch, || {
            seen(&mut app, retrying.clone(), short);
            seen(&mut app, ShaderReport::Clear, 1);
            seen(&mut app, retrying.clone(), short);
        });
        assert!(
            stone_of(&app, wall).is_some(),
            "each retry has its own time"
        );
        assert_eq!(warnings(&log), 0, "{log}");
        let log = logged_by(&scratch, || seen(&mut app, retrying, 20));

        assert_eq!(plain_of(&app, wall), Some(ashlar.id()));
        assert_eq!(warnings(&log), 1, "{log}");
        let stranded = *app.world().resource::<StrandedPipelines>();
        assert_eq!(stranded.still_compiling(backlog.pending()), 0);
        assert_eq!(stranded.still_compiling(3), 1, "later ones are waited for");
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

    /// The material name and colour map path of each textured material of `model`, resolved as
    /// the loader does it in the asset source at `root`.
    fn colour_maps(root: &Path, model: &Path) -> Vec<(String, AssetPath<'static>)> {
        let json = glb_json(model);
        let relative = model.strip_prefix(root).expect("a model of the source");
        let base = AssetPath::from_path_buf(relative.to_path_buf());
        json["materials"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|material| {
                let texture =
                    material["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64()?;
                let image = json["textures"][texture as usize]["source"].as_u64()?;
                let map = match json["images"][image as usize]["uri"].as_str() {
                    Some(uri) => base.resolve_embed_str(uri).expect("a map path"),
                    None => AssetPath::from(format!("{}#Texture{texture}", relative.display())),
                };
                let name = material["name"].as_str().unwrap_or_default().to_owned();
                Some((name, map))
            })
            .collect()
    }

    /// The textured materials of every model in `folder` of the asset source at `root`.
    fn colour_maps_in(root: &Path, folder: &str) -> Vec<(String, AssetPath<'static>)> {
        fs::read_dir(root.join(folder))
            .expect("the models")
            .map(|entry| entry.expect("a model").path())
            .filter(|path| path.extension().is_some_and(|end| end == "glb"))
            .flat_map(|model| colour_maps(root, &model))
            .collect()
    }

    fn file_name<'a>(map: &'a AssetPath) -> &'a str {
        map.path()
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
    }

    /// Every shared map of the `stone` families is stone, each of them is there, and no metal,
    /// glass, plant or roof map that the models use is.
    fn assert_stone_maps(maps: &[(String, AssetPath)], stone: &[&str]) {
        let shared: Vec<_> = maps
            .iter()
            .filter(|(_, map)| map.label().is_none())
            .collect();
        for family in stone {
            let name = format!("{family}-colour.");
            let mut of_family = shared
                .iter()
                .filter(|(_, map)| file_name(map).starts_with(&name))
                .peekable();
            assert!(of_family.peek().is_some(), "no {family} map in the models");
            assert!(
                of_family.all(|(_, map)| map_laying(map, None).is_some()),
                "{family} is stone"
            );
        }
        for (_, map) in shared {
            if ["alloy", "old-brass", "glass", "garden", "roof"]
                .iter()
                .any(|family| file_name(map).starts_with(family))
            {
                assert_eq!(map_laying(map, None), None, "{map}");
            }
        }
    }

    #[test]
    fn the_installed_releases_walls_and_streets_are_stone_and_its_roofs_are_not() {
        let city = match installed_city() {
            Ok(city) => city,
            Err(reason) => {
                eprintln!("skipped: {reason}");
                return;
            }
        };
        assert_stone_maps(
            &colour_maps_in(&city, "modules/detail"),
            &["ashlar", "flags", "coping"],
        );

        let gardens = city.with_file_name("gardens");
        if !gardens.join("replacements").is_dir() {
            eprintln!("skipped: no garden replacements at {}", gardens.display());
            return;
        }
        for tier in ["replacements/detail", "replacements/distance"] {
            assert_stone_maps(
                &colour_maps_in(&gardens, tier),
                &["ashlar", "coping", "rift", "basalt"],
            );
        }
    }

    #[test]
    fn every_named_embedded_stone_is_in_the_installed_release() {
        let city = match installed_city() {
            Ok(city) => city,
            Err(reason) => {
                eprintln!("skipped: {reason}");
                return;
            }
        };
        let embedded_in = |tier| -> Vec<(String, AssetPath)> {
            colour_maps_in(&city, tier)
                .into_iter()
                .filter(|(_, map)| map.label().is_some())
                .collect()
        };

        let compass_floor = [
            ("Limestone", MODEL_FOLDERS[0]),
            ("Limestone.001", MODEL_FOLDERS[1]),
        ];
        for tier in MODEL_FOLDERS {
            let embedded = embedded_in(tier);
            let belongs = |stone: &str| {
                compass_floor
                    .iter()
                    .all(|&(name, only)| name != stone || only == tier)
            };
            for stone in EMBEDDED_STONE.iter().filter(|stone| belongs(stone)) {
                assert!(
                    embedded.iter().any(|(name, _)| name == stone),
                    "no embedded {stone} in {tier}"
                );
            }
        }
    }

    #[test]
    fn the_installed_canals_stone_wears_the_shared_block_maps() {
        let city = match installed_city() {
            Ok(city) => city,
            Err(reason) => {
                eprintln!("skipped: {reason}");
                return;
            }
        };

        for tier in MODEL_FOLDERS {
            for (model, material, laying) in [
                ("rc-70-quays.glb", "Canal | Sunstone", Some(blocks(6, 12))),
                ("rc-70-quays.glb", "Canal | Tide", Some(blocks(6, 12))),
                ("rc-70-quays.glb", "Canal | Crown", Some(blocks(4, 4))),
                ("rc-70-quays.glb", "Canal | Ochre", Some(blocks(4, 4))),
                ("rc-70-quays.glb", "Canal | Floor", Some(blocks(7, 8))),
                ("rc-70-quays.glb", "Canal | Silt", None),
                ("cliff.glb", "Canal | Sunstone", Some(blocks(6, 12))),
                ("cliff.glb", "Canal | Crown", Some(blocks(4, 4))),
                ("cliff.glb", "Canal | Ochre", Some(blocks(4, 4))),
            ] {
                let maps: Vec<_> = colour_maps(&city, &city.join(tier).join(model))
                    .into_iter()
                    .filter(|(name, _)| name == material)
                    .collect();
                assert!(!maps.is_empty(), "no {material} in {tier}/{model}");
                for (name, map) in maps {
                    let found = map_laying(&map, Some(&name));
                    assert_eq!(found, laying, "{material} in {tier}/{model}");
                }
            }
        }
    }

    #[test]
    fn every_embedded_map_of_the_installed_island_is_listed_with_its_laying() {
        let city = match installed_city() {
            Ok(city) => city,
            Err(reason) => {
                eprintln!("skipped: {reason}");
                return;
            }
        };
        let expected = [("Meridian | Compass pavement".to_owned(), None)];

        for tier in MODEL_FOLDERS {
            let mut island: Vec<_> = colour_maps_in(&city, tier)
                .into_iter()
                .filter(|(_, map)| map.label().is_some() && file_name(map) == "island.glb")
                .map(|(name, map)| {
                    let laying = map_laying(&map, Some(&name));
                    (name, laying)
                })
                .collect();
            island.sort_by(|(first, _), (second, _)| first.cmp(second));

            assert_eq!(island, expected, "{tier}");
        }
    }

    #[test]
    fn the_installed_islands_rift_is_laid_unbroken_through_the_shared_bank_rock_map() {
        let city = match installed_city() {
            Ok(city) => city,
            Err(reason) => {
                eprintln!("skipped: {reason}");
                return;
            }
        };

        for tier in MODEL_FOLDERS {
            let island = colour_maps(&city, &city.join(tier).join("island.glb"));
            for material in ["Sunwarmed rift", "Sunwarmed rift | bank"] {
                let rift: Vec<_> = island.iter().filter(|(name, _)| name == material).collect();
                assert!(!rift.is_empty(), "no {material} in {tier}");
                for (name, map) in rift {
                    assert_eq!(map.label(), None, "{material} in {tier}: a shared map");
                    assert!(
                        file_name(map).starts_with("bank-rock-colour."),
                        "{material} in {tier}: {map}"
                    );
                    assert_eq!(
                        map_laying(map, Some(name)),
                        Some(Laying::Unbroken),
                        "{material} in {tier}"
                    );
                }
            }
        }
    }

    /// The four shares of the first `count` corner tints in `tints`: 16-bit fractions, or floats in
    /// the parts of the island that R13 made anew.
    fn corner_shares(component: &Value, tints: &[u8], count: usize) -> Vec<[f64; 4]> {
        match component.as_u64() {
            Some(5123) => {
                let share = |bytes| f64::from(u16::from_le_bytes(bytes)) / f64::from(u16::MAX);
                let corners = tints[..8 * count].as_chunks::<2>().0.as_chunks::<4>().0;
                corners.iter().map(|corner| corner.map(share)).collect()
            }
            Some(5126) => {
                let share = |bytes| f64::from(f32::from_le_bytes(bytes));
                let corners = tints[..16 * count].as_chunks::<4>().0.as_chunks::<4>().0;
                corners.iter().map(|corner| corner.map(share)).collect()
            }
            _ => panic!("corner tints of component type {component}"),
        }
    }

    /// The middle colour that `material` gives its map in `model`: its factor times the mean of its
    /// corner tints.
    fn mean_tint(model: &Path, material: &str) -> [f64; 3] {
        let json = glb_json(model);
        let glb = fs::read(model).expect("read before");
        let json_length = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        let number = |value: &Value| value.as_u64().expect("a number") as usize;
        let offset = |value: &Value| value.as_u64().unwrap_or(0) as usize;
        let materials = json["materials"].as_array().expect("materials");
        let worn = materials.iter().position(|one| one["name"] == material);
        let worn = worn.unwrap_or_else(|| panic!("no {material}"));

        let (mut sum, mut corners) = ([0.0; 3], 0);
        let meshes = json["meshes"].as_array().expect("meshes").iter();
        for primitive in meshes
            .flat_map(|mesh| mesh["primitives"].as_array().expect("primitives"))
            .filter(|primitive| number(&primitive["material"]) == worn)
        {
            let tints = &json["accessors"][number(&primitive["attributes"]["COLOR_0"])];
            assert_eq!(tints["type"], "VEC4", "four shares a corner");
            let view = &json["bufferViews"][number(&tints["bufferView"])];
            assert!(view["byteStride"].is_null(), "corner beside corner");
            let start =
                28 + json_length + offset(&view["byteOffset"]) + offset(&tints["byteOffset"]);
            let count = number(&tints["count"]);
            for corner in corner_shares(&tints["componentType"], &glb[start..], count) {
                for (total, share) in sum.iter_mut().zip(corner) {
                    *total += share;
                }
            }
            corners += count;
        }
        let factor = &materials[worn]["pbrMetallicRoughness"]["baseColorFactor"];
        std::array::from_fn(|channel| {
            sum[channel] / corners as f64 * factor[channel].as_f64().unwrap_or(1.0)
        })
    }

    #[test]
    fn the_border_tints_each_sides_map_as_the_installed_city_does() {
        let city = match installed_city() {
            Ok(city) => city,
            Err(reason) => return eprintln!("skipped: {reason}"),
        };
        let island = city.join(MODEL_FOLDERS[0]).join("island.glb");
        for side in [
            "return paving * PAVING_ON_ROCK;",
            "return rock * ROCK_ON_PAVING;",
        ] {
            assert!(border::SOURCE.contains(side), "{side}");
        }
        for (name, [r, g, b], material) in [
            (
                "ROCK_ON_PAVING",
                [0.368, 0.275, 0.19],
                "Sunwarmed rift | bank",
            ),
            ("PAVING_ON_ROCK", [0.695, 0.69, 0.488], "Warm paving | bank"),
        ] {
            let line = format!("const {name}: vec3<f32> = vec3<f32>({r:.3}, {g:.3}, {b:.3});");
            assert!(border::SOURCE.contains(&line), "{line}");
            let worn = mean_tint(&island, material);
            for (drawn, worn) in [r, g, b].into_iter().zip(worn) {
                assert!(
                    (drawn / worn - 1.0_f64).abs() < 0.05,
                    "{material} wears {worn:.3}"
                );
            }
        }
        for (family, material) in [
            (Family::Flags, "Warm paving"),
            (Family::RockFloor, "Rock floor"),
            (Family::BankRock, "Sunwarmed rift"),
            (Family::Rift, "Basalt"),
        ] {
            let drawn = family.looks().tint.as_dvec3().to_array();
            let worn = mean_tint(&island, material);
            for (drawn, worn) in drawn.into_iter().zip(worn) {
                assert!(
                    (drawn / worn - 1.0).abs() < 0.05,
                    "{material} wears {worn:.3}, not {drawn:.3}"
                );
            }
        }
    }

    /// The shader as Bevy would build it: see `shader_build` in water.rs.
    mod shader {
        use gt_surface::SHADER_LIBRARY;

        use super::super::super::shader_build;
        use super::super::{AS_DRAWN_DEF, SHADER_PATH, StoneUniform, border, grain, joints};
        use super::Family;
        use crate::home::art::lamp_light;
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

        /// The modules of the template and of the game that the stone's shaders import from.
        fn libraries() -> Vec<(&'static str, &'static str)> {
            SHADER_LIBRARY
                .into_iter()
                .map(|module| (module.import, module.source))
                .chain([
                    (border::IMPORT, border::SOURCE),
                    (joints::IMPORT, joints::SOURCE),
                    (grain::IMPORT, grain::SOURCE),
                    (lamp_light::IMPORT, lamp_light::SOURCE),
                ])
                .collect()
        }

        fn compile(
            shader: &str,
            detail: &[&str],
            view: &[&str],
            binding: &[&str],
        ) -> Result<String, String> {
            shader_build::compile(
                SHADER_PATH,
                shader,
                &[CITY_MESH, detail, view, binding],
                &libraries(),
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
                assert!(!wgsl.contains("pcg2d"), "off runs no extra work");
                assert!(!wgsl.contains("stone_array") && !wgsl.contains("stone_uniform"));
                assert!(!wgsl.contains("border_"), "no blend on an unmarked mesh");
            }
        }

        /// The great stair's worn steps have a second texture coordinate, for their roughness. Rock
        /// says with one where its picture jumps and where moss grows.
        #[test]
        fn stone_as_drawn_reaches_no_rock_noise_or_grain_with_a_second_coordinate_either() {
            const ROCK_WORDS: [&str; 3] = ["seamless_rock", "mossy", "patch_share"];
            let as_drawn = [AS_DRAWN_DEF, lamp_light::SHADER_DEF];
            for mesh in [&[][..], &[JUMPS_DEF][..]] {
                for wgsl in each_build(&[&as_drawn[..], mesh].concat()) {
                    assert!(wgsl.contains("apply_pbr_lighting"));
                    assert!(LAMP_WORDS.iter().all(|word| wgsl.contains(word)));
                    let noise = ["fbm", "pcg2d"];
                    let others = noise.iter().chain(&ROCK_WORDS).chain(&GRAIN_WORDS);
                    for word in others {
                        assert!(!wgsl.contains(word), "{mesh:?} has {word}");
                    }
                }
            }
        }

        const DETAILS: [&[&str]; 3] = [
            &[],
            &[gt_surface::PROCEDURAL],
            &[gt_surface::PROCEDURAL, gt_surface::UNFILTERED],
        ];

        #[test]
        fn a_marked_mesh_blends_with_the_stone_off_on_and_unfiltered() {
            for detail in DETAILS {
                let marked = [detail, &[border::BLEND_DEF]].concat();
                for wgsl in each_build(&marked) {
                    assert!(wgsl.contains("apply_pbr_lighting"));
                    assert!(wgsl.contains("border_rock") && wgsl.contains("border_amount"));
                    assert!(wgsl.contains("textureSampleGrad"));
                    let weathered = !detail.is_empty();
                    assert_eq!(wgsl.contains("block_values"), weathered, "{detail:?}");
                }
            }
        }

        /// Names of the measured line that neither the stone nor Bevy has any like.
        const LINE_WORDS: [&str; 3] = ["floor_share", "over_the_line", "neighbour_rock"];

        #[test]
        fn a_measured_line_compiles_on_every_marked_mesh_and_costs_an_unmarked_one_nothing() {
            for detail in DETAILS {
                for coordinate in [&[][..], &[JUMPS_DEF][..]] {
                    let unmarked = [detail, coordinate].concat();
                    let marked = [&unmarked[..], &[border::BLEND_DEF]].concat();
                    let (with_line, without) = (each_build(&marked), each_build(&unmarked));
                    for word in LINE_WORDS {
                        assert!(
                            with_line.iter().all(|wgsl| wgsl.contains(word)),
                            "{marked:?} lacks {word}"
                        );
                        assert!(
                            !without.iter().any(|wgsl| wgsl.contains(word)),
                            "{unmarked:?} has {word}"
                        );
                    }
                }
            }
        }

        #[test]
        fn a_family_repeats_across_the_line_as_it_does_on_its_own_side() {
            let stone = shader_build::source(SHADER_PATH);
            for (source, constant, families) in [
                (
                    border::SOURCE,
                    "PAVING_REPEAT_M",
                    [Family::Flags, Family::RockFloor],
                ),
                (
                    stone.as_str(),
                    "SEAMLESS_REPEAT_M",
                    [Family::BankRock, Family::Rift],
                ),
            ] {
                for family in families {
                    let repeat = family.looks().repeat;
                    let line = format!("const {constant}: f32 = {repeat:.1};");
                    assert!(source.contains(&line), "{family:?}: {line}");
                }
            }
        }

        /// The defines of a city mesh whose joints are deep, for either sheet.
        const JOINTS: [&[&str]; 2] = [
            &[joints::DEPTH_DEF],
            &[joints::DEPTH_DEF, joints::SMALL_SHEET_DEF],
        ];
        /// Names of `joint_depth.wesl` that neither the stone nor Bevy has any like.
        const JOINT_WORDS: [&str; 4] = ["jointed", "joint_point", "met_by_the_eye", "carve"];

        /// Every detail of the stone, on a plain mesh and on a marked one.
        fn plain_and_marked() -> Vec<Vec<&'static str>> {
            DETAILS
                .iter()
                .flat_map(|detail| [detail.to_vec(), [*detail, &[border::BLEND_DEF]].concat()])
                .collect()
        }

        #[test]
        fn deep_joints_compile_in_every_detail_for_both_sheets_plain_and_marked() {
            for mesh in plain_and_marked() {
                let [large, small] = JOINTS.map(|sheet| each_build(&[&mesh[..], sheet].concat()));
                for wgsl in large.iter().chain(&small) {
                    assert!(wgsl.contains("apply_pbr_lighting"));
                    for word in JOINT_WORDS {
                        assert!(wgsl.contains(word), "{mesh:?} lacks {word}");
                    }
                }
                assert!(
                    large
                        .iter()
                        .zip(&small)
                        .all(|(large, small)| large != small),
                    "{mesh:?}: the sheet changes nothing"
                );
            }
        }

        #[test]
        fn without_the_define_no_word_of_the_joints_is_compiled() {
            for mesh in plain_and_marked() {
                for wgsl in each_build(&mesh) {
                    for word in JOINT_WORDS {
                        assert!(!wgsl.contains(word), "{mesh:?} has {word}");
                    }
                }
            }
        }

        /// Names of `near_stone.wesl` that neither the stone nor Bevy has any like.
        const GRAIN_WORDS: [&str; 3] = ["near_stone", "grain_at", "grain_spread"];

        #[test]
        fn the_grain_compiles_in_every_detail_with_and_without_joints_plain_and_marked() {
            const NO_JOINTS: &[&str] = &[];
            for mesh in plain_and_marked() {
                for joints in [NO_JOINTS, JOINTS[0], JOINTS[1]] {
                    let smooth = [&mesh[..], joints].concat();
                    let grained = [&smooth[..], &[grain::GRAIN_DEF]].concat();
                    let (with_grain, without) = (each_build(&grained), each_build(&smooth));
                    for word in GRAIN_WORDS {
                        assert!(with_grain.iter().all(|wgsl| wgsl.contains(word)));
                        assert!(!without.iter().any(|wgsl| wgsl.contains(word)));
                    }
                }
            }
        }

        /// Set on a mesh with a second coordinate: on rock how near the next jump of its picture is,
        /// on the step stones a coordinate of their own maps.
        const JUMPS_DEF: &str = "VERTEX_UVS_B";

        /// Names of `lamp_light.wesl` that neither the stone nor Bevy has any like.
        const LAMP_WORDS: [&str; 3] = ["lamp_light", "from_lamp", "map_point"];

        #[test]
        fn the_lamps_light_compiles_in_every_detail_with_all_that_is_drawn_close_by() {
            let close_by: [&[&str]; 4] = [
                &[],
                &[grain::GRAIN_DEF],
                &[joints::DEPTH_DEF, grain::GRAIN_DEF],
                &[joints::DEPTH_DEF, joints::SMALL_SHEET_DEF, JUMPS_DEF],
            ];
            for mesh in plain_and_marked() {
                for near in close_by {
                    let unlit_by_lamps = [&mesh[..], near].concat();
                    let lit = [&unlit_by_lamps[..], &[lamp_light::SHADER_DEF]].concat();
                    for word in LAMP_WORDS {
                        for wgsl in each_build(&lit) {
                            assert!(wgsl.contains(word), "{lit:?} lacks {word}");
                        }
                        for wgsl in each_build(&unlit_by_lamps) {
                            assert!(!wgsl.contains(word), "{unlit_by_lamps:?} has {word}");
                        }
                    }
                }
            }
        }

        /// The game fills the index table in the order of the extension's bindings.
        #[test]
        fn the_index_table_has_an_entry_for_the_lamps_map() {
            assert_eq!(
                shader_build::wgsl_fields(border::SOURCE, "StoneIndices"),
                ["material", "incoming", "incoming_sampler", "lamps"]
            );
            assert!(lamp_light::SOURCE.contains("@binding(53) var lamp_map: texture_2d<f32>;"));
        }

        #[test]
        fn rock_that_knows_its_jumps_compiles_plain_and_marked_with_and_without_the_grain() {
            for mesh in plain_and_marked() {
                for close_by in [
                    &[][..],
                    &[grain::GRAIN_DEF][..],
                    &[joints::DEPTH_DEF, grain::GRAIN_DEF][..],
                ] {
                    let rock = [&mesh[..], close_by, &[JUMPS_DEF]].concat();
                    let marked = mesh.contains(&border::BLEND_DEF);
                    for wgsl in each_build(&rock) {
                        assert!(wgsl.contains("apply_pbr_lighting"));
                        assert!(wgsl.contains("seamless_rock"), "{rock:?}");
                        assert_eq!(wgsl.contains("sand_over_grey"), marked, "{rock:?}");
                        assert!(wgsl.contains("mossy"), "{rock:?}");
                    }
                }
                for wgsl in each_build(&mesh) {
                    assert!(!wgsl.contains("seamless_rock"), "{mesh:?} pays for it");
                    assert!(!wgsl.contains("mossy"), "{mesh:?} pays for it");
                }
            }
        }

        #[test]
        fn each_sheet_is_told_its_own_metres() {
            for line in [
                "@if(JOINT_SHEET_12M)\nconst SHEET_M: f32 = 12.0;",
                "@if(!JOINT_SHEET_12M)\nconst SHEET_M: f32 = 24.0;",
            ] {
                assert!(joints::SOURCE.contains(line), "{line}");
            }
        }

        /// The normal prepass of a marked city mesh.
        const PREPASS: &[&str] = &[
            "PREPASS_PIPELINE",
            "PREPASS_FRAGMENT",
            "NORMAL_PREPASS",
            "NORMAL_PREPASS_OR_DEFERRED_PREPASS",
            border::BLEND_DEF,
        ];
        /// With motion vectors, for TAA, and the depth emulation of cards without depth clip.
        const PREPASS_EXTRAS: [&[&str]; 4] = [
            &[],
            &[JUMPS_DEF],
            &["MOTION_VECTOR_PREPASS"],
            &["UNCLIPPED_DEPTH_ORTHO_EMULATION", "VISIBILITY_RANGE_DITHER"],
        ];

        #[test]
        fn a_marked_meshs_normal_prepass_compiles_and_fades_its_normal_map() {
            let source = border::SOURCE;
            for extra in PREPASS_EXTRAS {
                for binding in BINDINGS {
                    let wgsl = shader_build::compile(
                        "shaders/city_border.wesl",
                        source,
                        &[CITY_MESH, PREPASS, extra, binding],
                        &libraries(),
                    )
                    .unwrap_or_else(|error| panic!("{extra:?} {binding:?}: {error}"));
                    assert!(wgsl.contains("@fragment"));
                    assert!(wgsl.contains("apply_normal_mapping"));
                    assert!(wgsl.contains("border_amount"));
                    assert!(wgsl.contains("floor_share"));
                }
            }
            assert!(
                source.contains(
                    "normalize(mix(face, normalize(normal), relief_left(stone, amount)))"
                )
            );
        }

        #[test]
        fn on_and_unfiltered_compile_with_the_librarys_noise_and_hash() {
            for detail in [
                &[gt_surface::PROCEDURAL][..],
                &[gt_surface::PROCEDURAL, gt_surface::UNFILTERED][..],
            ] {
                for wgsl in each_build(detail) {
                    assert!(wgsl.contains("apply_pbr_lighting"));
                    assert!(wgsl.contains("fbm"));
                    assert!(wgsl.contains("pcg2d"));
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
        fn the_shader_reads_the_values_the_material_sends_and_has_two_octaves() {
            let source = shader_build::source(SHADER_PATH);
            let TypeInfo::Struct(uniform) = StoneUniform::type_info() else {
                panic!("StoneUniform is a struct");
            };

            assert_eq!(
                shader_build::wgsl_fields(border::SOURCE, "StoneUniform"),
                uniform.field_names()
            );
            assert!(source.contains("const OCTAVES: i32 = 2;"));
        }

        #[test]
        fn blocks_come_from_the_maps_coordinates_and_patches_from_the_world() {
            let source = shader_build::source(SHADER_PATH);
            assert!(source.contains("vec3<f32>(in.uv, 1.0)"));
            assert!(source.contains("let p = in.world_position.xyz;"));
            assert!(source.contains("world_noise(p, WIDE_M"));
        }

        /// The halls' metal, a shader of `metal.rs`, checked here: only the water's modules,
        /// the stone among them, can build a shader.
        mod hall_metal {
            use bevy::reflect::{TypeInfo, Typed};

            use super::{CITY_MESH, VIEWS, shader_build};
            use crate::home::art::metal::{SHADER_PATH, Surroundings};

            /// With and without the fade between a model's detail and distance tiers.
            const FADES: [&[&str]; 2] = [&[], &["VISIBILITY_RANGE_DITHER"]];

            #[test]
            fn the_metal_adds_the_surroundings_to_the_lit_path_for_every_camera() {
                let shader = shader_build::source(SHADER_PATH);
                for view in VIEWS {
                    for fade in FADES {
                        let wgsl = shader_build::compile(
                            SHADER_PATH,
                            &shader,
                            &[CITY_MESH, view, fade],
                            &[],
                        )
                        .unwrap_or_else(|error| panic!("{view:?} {fade:?}: {error}"));
                        for function in [
                            "apply_pbr_lighting",
                            "surroundings_on",
                            "main_pass_post_lighting_processing",
                        ] {
                            assert!(wgsl.contains(function), "the metal skips {function}");
                        }
                    }
                }
                assert!(
                    shader.contains("* surroundings.strength"),
                    "the shine is not applied"
                );
            }

            #[test]
            fn the_shader_reads_the_surroundings_in_the_order_the_material_sends_them() {
                let source = shader_build::source(SHADER_PATH);
                let TypeInfo::Struct(uniform) = Surroundings::type_info() else {
                    panic!("Surroundings is a struct");
                };

                assert_eq!(
                    shader_build::wgsl_fields(&source, "Surroundings"),
                    uniform.field_names()
                );
                assert!(source.contains(
                    "@group(constants::MATERIAL_BIND_GROUP) @binding(50) var<uniform> surroundings: Surroundings;"
                ));
            }
        }
    }
}
