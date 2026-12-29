//! The joints between laid stones, really deep close to the camera (owner, 23/12/2026):
//! `joint_depth.wesl` follows the line of sight through a relief map of the family's height.
//!
//! - **Which stone.** The families whose joints are drawn deep have a [`JointSheet`]. Their relief is
//!   a shared map of the city, checked, loaded and awaited with the others before any mesh streams
//!   in. The gardens' replacements wear the same sheets and take the city's relief too.
//! - **Where it is bound.** The relief lies in the material's emissive slot, so a stone that glows,
//!   or whose slot is taken, keeps its flat joints.
//! - **Off** with its own row on the Game tab ([`DeepJoints`]), and without the weathered stone.
//! - **Only near the camera.** Far off, where the shader hands the surface back unchanged, a mesh
//!   wears a material without the joints ([`DEEP_WITHIN`], `near`).
//!
//! A release that lists no relief (R8 and before) is drawn as without this module and says so once.

use std::fmt;

use bevy::{
    asset::{AssetPath, uuid_handle},
    ecs::system::SystemParam,
    mesh::MeshVertexBufferLayoutRef,
    prelude::*,
    render::render_resource::RenderPipelineDescriptor,
    shader::Shader,
};
use gt_settings::{
    GameChoice, GameRow, GameRows, RowCondition, RowConditions, RowId, Settings, SettingsSystems,
};
use gt_surface::SurfaceDetail;

use super::{
    MAP_FOLDERS,
    near::Band,
    setting::{CITY_STONE_SETTING, CityStone},
    stone_map_at,
};
use crate::home::{
    art::city::{self, NewCity},
    game_tab::GameTabRow,
    text::HomeText,
};

/// The joints' shader, compiled into the game: the stone's main pass imports it.
pub(super) const SHADER: Handle<Shader> = uuid_handle!("0da04b02-b3a5-4d3b-a302-a8402414a630");
/// The import the stone's shader names it by.
#[cfg(test)]
pub(super) const IMPORT: &str = "aetherfall::joint_depth";
/// The path that gives the shader that import.
const SHADER_PATH: &str = "embedded://aetherfall/joint_depth.wesl";
pub(super) const SOURCE: &str = concat!(
    include_str!("../../../../../../assets/shaders/joint_depth.wesl"),
    // It asks which light is the sun.
    include_str!("../../../../../../assets/shaders/suns.wesl"),
);
/// Set on the pipelines that draw the joints deep.
pub(super) const DEPTH_DEF: &str = "JOINT_DEPTH";
/// Set beside it for a [`JointSheet::TwelveMetres`].
pub(super) const SMALL_SHEET_DEF: &str = "JOINT_SHEET_12M";

/// How near a camera has to be for a mesh to wear the material with the deep joints. Beyond the
/// shader's `GONE_AT_M` the two show the same, so a mesh that changes past it changes nothing in
/// the picture.
pub(super) const DEEP_WITHIN: Band = Band {
    near_m: 20.0,
    far_m: 25.0,
};

/// How much stone one repeat of a family's maps shows, as they were made: what turns the relief's
/// texels into metres.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum JointSheet {
    TwelveMetres,
    TwentyFourMetres,
}

impl JointSheet {
    /// The sheet of `family`, if its joints are drawn deep.
    fn of_family(family: &str) -> Option<Self> {
        match family {
            "coping" | "worn-coping" => Some(Self::TwelveMetres),
            "ashlar" | "worn-ashlar" | "flags" => Some(Self::TwentyFourMetres),
            _ => None,
        }
    }
}

/// Whether the colour map at `colour` belongs to a family whose joints `city` can draw deep.
pub(super) fn has_a_relief(city: &NewCity, colour: &AssetPath) -> bool {
    stone_map_at(colour, None)
        .and_then(|map| map.family)
        .filter(|family| JointSheet::of_family(family).is_some())
        .is_some_and(|family| city.shared_map(&relief_path(family)).is_some())
}

/// The height of a family's stone: 1 on the slabs, less in the joints.
#[derive(Clone, Debug)]
pub(super) struct Relief {
    pub(super) map: Handle<Image>,
    pub(super) sheet: JointSheet,
}

/// The reliefs among the city's checked maps.
#[derive(SystemParam)]
pub(super) struct Reliefs<'w, 's> {
    city: Option<Res<'w, NewCity>>,
    has_told_of_a_missing_one: Local<'s, bool>,
}

impl Reliefs<'_, '_> {
    /// The relief of a `material` that wears the shared maps of `family`, if its joints can be
    /// drawn deep. The first one that the city does not list is told of.
    pub(super) fn of(
        &mut self,
        material: &StandardMaterial,
        family: Option<&str>,
    ) -> Option<Relief> {
        let family = family?;
        let sheet = JointSheet::of_family(family)?;
        if !has_a_free_emissive_slot(material) {
            return None;
        }
        let map = self.city.as_ref()?.shared_map(&relief_path(family));
        if map.is_none() && !std::mem::replace(&mut *self.has_told_of_a_missing_one, true) {
            info!("City joints: the city lists no relief for {family}, its joints stay flat");
        }
        map.map(|map| Relief { map, sheet })
    }
}

fn relief_path(family: &str) -> AssetPath<'static> {
    let [city_maps, _] = MAP_FOLDERS;
    AssetPath::from(format!("{city_maps}/{family}-relief.ktx2")).with_source(city::SOURCE)
}

/// Whether a map in the emissive slot would change nothing of what `material` shows: it is
/// multiplied with the emissive colour.
pub(super) fn has_a_free_emissive_slot(material: &StandardMaterial) -> bool {
    let glow = material.emissive;
    material.emissive_texture.is_none() && [glow.red, glow.green, glow.blue] == [0.0; 3]
}

/// Draws the joints of a `sheet` deep in the pipeline of a mesh that has what the shader reads them
/// by: map coordinates and tangents.
pub(super) fn specialize(
    descriptor: &mut RenderPipelineDescriptor,
    layout: &MeshVertexBufferLayoutRef,
    sheet: JointSheet,
) {
    let is_mapped = [Mesh::ATTRIBUTE_UV_0, Mesh::ATTRIBUTE_TANGENT]
        .into_iter()
        .all(|attribute| layout.0.contains(attribute));
    let Some(fragment) = descriptor.fragment.as_mut().filter(|_| is_mapped) else {
        return;
    };
    fragment.shader_defs.push(DEPTH_DEF.into());
    if sheet == JointSheet::TwelveMetres {
        fragment.shader_defs.push(SMALL_SHEET_DEF.into());
    }
}

/// Registers the compiled-in shader, for an app that renders.
pub(super) fn add_shader(shaders: &mut Assets<Shader>) {
    shaders
        .insert(SHADER.id(), Shader::from_wesl(SOURCE, SHADER_PATH))
        .expect("a fixed id takes any asset");
}

// ---- The row ---------------------------------------------------------------------------------

/// The choice's key: `game.gfx_deep_joints` in the settings file.
const DEEP_JOINTS_SETTING: &str = "gfx_deep_joints";

/// The Game tab's "Deep stone joints" row, as the player chose.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum DeepJoints {
    #[default]
    On,
    Off,
}

/// A stored `game.gfx_deep_joints` value that is neither `on` nor `off`.
#[derive(Debug, PartialEq, Eq)]
struct UnknownDeepJoints(String);

impl fmt::Display for UnknownDeepJoints {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(
            formatter,
            "the Deep stone joints value {:?} is not on or off",
            self.0
        )
    }
}

impl std::error::Error for UnknownDeepJoints {}

impl DeepJoints {
    const ALL: [Self; 2] = [Self::On, Self::Off];

    /// Whether any joint is drawn deep: the player wants them and the stone is on.
    pub(super) fn is_drawn_on(self, detail: SurfaceDetail) -> bool {
        self == Self::On && detail != SurfaceDetail::Classic
    }

    /// The value the settings file stores.
    fn stored(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Off => "off",
        }
    }

    /// The setting a stored value names; a missing one is the default.
    fn from_stored(value: Option<&str>) -> Result<Self, UnknownDeepJoints> {
        let Some(value) = value else {
            return Ok(Self::default());
        };
        Self::ALL
            .into_iter()
            .find(|setting| setting.stored() == value)
            .ok_or_else(|| UnknownDeepJoints(value.to_owned()))
    }
}

/// Adds the setting and its row. The stored choice is read in the first frame before any stone
/// material is made, and again in the frame Settings' Apply stores one.
pub(super) fn add(app: &mut App) {
    app.init_resource::<DeepJoints>()
        .add_systems(
            PreUpdate,
            read_the_setting
                .after(SettingsSystems::Apply)
                .run_if(resource_exists_and_changed::<Settings>),
        )
        .add_systems(
            Startup,
            register_the_row
                .in_set(GameTabRow::DeepJoints)
                .run_if(resource_exists::<GameRows>)
                .run_if(resource_exists::<HomeText>),
        );
}

/// Keeps [`DeepJoints`] at the stored choice. An unknown value counts as the default and is warned
/// of once.
fn read_the_setting(
    settings: Res<Settings>,
    mut joints: ResMut<DeepJoints>,
    mut has_warned: Local<bool>,
) {
    let stored = settings.game_value(DEEP_JOINTS_SETTING);
    let chosen = DeepJoints::from_stored(stored).unwrap_or_else(|unknown| {
        let default = DeepJoints::default();
        if !std::mem::replace(&mut *has_warned, true) {
            warn!("{unknown}; it counts as {}", default.stored());
        }
        default
    });
    joints.set_if_neq(chosen);
}

fn register_the_row(
    text: Res<HomeText>,
    mut rows: ResMut<GameRows>,
    mut conditions: ResMut<RowConditions>,
) {
    rows.register_game_row(deep_joints_row(&text))
        .and_then(|()| conditions.enable_when(DEEP_JOINTS_SETTING, needs_the_stone(&text)))
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
}

fn deep_joints_row(text: &HomeText) -> GameRow {
    let choice = |setting: DeepJoints| GameChoice {
        value: setting.stored().to_owned(),
        label: text
            .line(&format!("deep_joints.{}", setting.stored()))
            .to_owned(),
    };
    GameRow {
        key: DEEP_JOINTS_SETTING.to_owned(),
        label: text.line("deep_joints.label").to_owned(),
        choices: DeepJoints::ALL.map(choice).to_vec(),
        default: DeepJoints::default().stored().to_owned(),
    }
}

/// Not a `RowNeed`, which knows one value only: the joints are drawn under each strength of the
/// stone.
fn needs_the_stone(text: &HomeText) -> RowCondition {
    RowCondition {
        row: RowId::GameRow(CITY_STONE_SETTING.to_owned()),
        values: CityStone::values_with_stone(),
        reason: text.line("deep_joints.needs_stone").to_owned(),
    }
}

#[cfg(test)]
pub(super) mod tests {
    use bevy::{
        asset::RenderAssetUsages,
        mesh::{
            MeshVertexAttribute, MeshVertexBufferLayouts, PrimitiveTopology, VertexAttributeValues,
        },
        render::render_resource::FragmentState,
        shader::{ShaderDefVal, ShaderImport},
    };
    use gt_settings::SetGameValue;

    use super::super::super::is_watched;
    use super::super::tests::{
        log_on_this_thread, logged_by, mesh, named_mesh, plain_of, source, stone_app, stone_of,
        switch, weathered,
    };
    use super::super::{STONE_FAMILIES, Stone, StoneKey, add_compiled_in_shaders, border};
    use super::*;
    use crate::{
        home::{
            art::city::CityRoot,
            game_tab::fixtures::open_the_tab_with,
            live_home_app,
            row_conditions::fixtures::{choice_value, row_holding, row_is_grey, row_shows},
            tests::add_headless_visibility,
        },
        tests::{Scratch, launch_app_with},
    };

    const LABEL: &str = "Deep stone joints";
    const DEEP: [&str; 5] = ["ashlar", "worn-ashlar", "flags", "coping", "worn-coping"];

    fn colour_path(family: &str) -> String {
        format!("city://modules/maps/{family}-colour.ktx2")
    }

    fn load(app: &App, map: &str) -> Handle<Image> {
        app.world().resource::<AssetServer>().load(map.to_owned())
    }

    /// A city that shows and lists the reliefs of `families` among its shared maps.
    pub(in super::super) fn list_reliefs(app: &mut App, families: &[&str]) {
        let maps = families
            .iter()
            .map(|family| load(app, &relief_path(family).to_string()))
            .collect();
        app.insert_resource(NewCity::holding(maps));
    }

    /// The stone pieces, the stone off, with a city that lists a relief for every stone family.
    pub(in super::super) fn city_app() -> App {
        let mut app = stone_app(&[]);
        list_reliefs(&mut app, &STONE_FAMILIES.map(|(family, _)| family));
        app
    }

    /// A mesh that wears the shared maps of `family`.
    pub(in super::super) fn wall(app: &mut App, family: &str) -> Entity {
        let material = source(app, &colour_path(family));
        mesh(app, &material)
    }

    fn set_joints(app: &mut App, joints: DeepJoints) {
        app.insert_resource(joints);
        app.update();
    }

    fn slot_of(app: &App, mesh: Entity) -> Option<String> {
        let slot = weathered(app, mesh).base.emissive_texture.as_ref();
        slot.and_then(Handle::path).map(ToString::to_string)
    }

    fn key_of(app: &App, mesh: Entity) -> StoneKey {
        StoneKey::from(&weathered(app, mesh).extension)
    }

    fn assert_deep(app: &App, mesh: Entity, family: &str) {
        let relief = relief_path(family).to_string();
        assert_eq!(slot_of(app, mesh), Some(relief), "{family}");
        let sheet = JointSheet::of_family(family);
        assert!(sheet.is_some(), "{family}");
        assert_eq!(key_of(app, mesh).joint_sheet, sheet, "{family}");
    }

    fn assert_flat(app: &App, mesh: Entity, why: &str) {
        assert_eq!(slot_of(app, mesh), None, "{why}");
        assert_eq!(key_of(app, mesh).joint_sheet, None, "{why}");
    }

    /// The distance from which the shader hands the surface back unchanged.
    fn gone_at_m() -> f32 {
        SOURCE
            .lines()
            .find_map(|line| {
                line.trim_end()
                    .strip_prefix("const GONE_AT_M: f32 = ")?
                    .strip_suffix(';')
            })
            .and_then(|metres| metres.parse().ok())
            .expect("GONE_AT_M in the shader")
    }

    #[test]
    fn a_mesh_changes_its_material_only_where_the_shader_draws_no_joints() {
        assert!(DEEP_WITHIN.near_m > gone_at_m() + 3.0);
    }

    #[test]
    fn the_copings_have_sheets_of_twelve_metres_and_the_walls_and_floors_of_twenty_four() {
        use JointSheet::{TwelveMetres, TwentyFourMetres};

        let sheets = STONE_FAMILIES.map(|(family, _)| (family, JointSheet::of_family(family)));

        assert_eq!(
            sheets,
            [
                ("ashlar", Some(TwentyFourMetres)),
                ("worn-ashlar", Some(TwentyFourMetres)),
                ("flags", Some(TwentyFourMetres)),
                ("coping", Some(TwelveMetres)),
                ("worn-coping", Some(TwelveMetres)),
                ("rift", None),
                ("basalt", None),
                ("bank-rock", None),
                ("hall-stone", None),
                ("hall-slate", None),
                ("house-rift", None),
                ("rock-floor", None),
            ]
        );
    }

    #[test]
    fn each_laid_family_is_drawn_by_the_citys_relief_and_the_other_stone_by_none() {
        let mut app = city_app();
        let walls = STONE_FAMILIES.map(|(family, _)| (family, wall(&mut app, family)));

        switch(&mut app, SurfaceDetail::Procedural);

        for (family, wall) in walls {
            if DEEP.contains(&family) {
                assert_deep(&app, wall, family);
            } else {
                assert_flat(&app, wall, family);
            }
        }
    }

    #[test]
    fn the_gardens_replacements_take_the_citys_relief() {
        let mut app = city_app();
        let material = source(&mut app, "gardens://replacements/maps/coping-colour.ktx2");
        let wall = mesh(&mut app, &material);

        switch(&mut app, SurfaceDetail::Procedural);

        assert_deep(&app, wall, "coping");
    }

    #[test]
    fn a_map_embedded_in_its_model_has_flat_joints() {
        let mut app = city_app();
        let material = source(&mut app, "city://modules/detail/understory.glb#Texture1");
        let rock = named_mesh(&mut app, &material, "RC17 | stone");

        switch(&mut app, SurfaceDetail::Procedural);

        assert_flat(&app, rock, "the rock under the trees");
    }

    #[test]
    fn a_city_without_reliefs_keeps_todays_stone_and_says_so_once() {
        let scratch = Scratch::new("city-joints-none-listed");
        let mut app = stone_app(&[]);
        log_on_this_thread(&mut app);
        list_reliefs(&mut app, &[]);
        let walls = ["flags", "flags", "ashlar"].map(|family| wall(&mut app, family));

        let log = logged_by(&scratch, || {
            switch(&mut app, SurfaceDetail::Procedural);
            wall(&mut app, "coping");
            app.update();
        });

        let today = StoneKey {
            surface: SurfaceDetail::Procedural.into(),
            bordered: false,
            joint_sheet: None,
            grained: false,
        };
        for wall in walls {
            assert_eq!(slot_of(&app, wall), None);
            assert_eq!(key_of(&app, wall), today);
        }
        let told: Vec<&str> = log
            .lines()
            .filter(|line| line.contains("City joints:"))
            .collect();
        let [line] = told[..] else {
            panic!("not one line: {log}");
        };
        assert!(line.contains("INFO"), "{line}");
        assert!(
            line.ends_with("the city lists no relief for flags, its joints stay flat"),
            "{line}"
        );
    }

    #[test]
    fn a_stone_that_glows_or_whose_slot_is_taken_is_left_alone() {
        let mut app = city_app();
        let own = "city://modules/maps/lamp-glow.ktx2";
        let [glowing, taken] = [0, 1].map(|_| source(&mut app, &colour_path("ashlar")));
        let glow = LinearRgba::rgb(0.0, 0.2, 0.0);
        let map = load(&app, own);
        let mut materials = app.world_mut().resource_mut::<Assets<StandardMaterial>>();
        materials.get_mut(&glowing).expect("the source").emissive = glow;
        materials
            .get_mut(&taken)
            .expect("the source")
            .emissive_texture = Some(map);
        let lit = mesh(&mut app, &glowing);
        let mapped = mesh(&mut app, &taken);
        switch(&mut app, SurfaceDetail::Procedural);

        for joints in [DeepJoints::On, DeepJoints::Off, DeepJoints::On] {
            set_joints(&mut app, joints);

            assert_flat(&app, lit, "it glows");
            assert_eq!(weathered(&app, lit).base.emissive, glow);
            assert_eq!(slot_of(&app, mapped).as_deref(), Some(own), "{joints:?}");
            assert_eq!(key_of(&app, mapped).joint_sheet, None, "{joints:?}");
        }
    }

    #[test]
    fn the_switch_reaches_the_materials_made_before_it_and_after_it() {
        let mut app = city_app();
        let before = wall(&mut app, "flags");
        switch(&mut app, SurfaceDetail::Procedural);
        let stone = stone_of(&app, before);
        assert_deep(&app, before, "flags");

        set_joints(&mut app, DeepJoints::Off);
        let after = wall(&mut app, "coping");
        app.update();
        assert_flat(&app, before, "made before Off");
        assert_flat(&app, after, "made after Off");

        set_joints(&mut app, DeepJoints::On);
        assert_deep(&app, before, "flags");
        assert_deep(&app, after, "coping");
        assert_eq!(stone_of(&app, before), stone, "the material stays");
    }

    /// The paving of the island that a release marks at a seam, and the city it needs.
    fn marked_paving(app: &mut App) -> Entity {
        let maps = [
            relief_path("flags").to_string(),
            colour_path("bank-rock"),
            colour_path("flags"),
        ];
        let maps = maps.map(|map| load(app, &map)).to_vec();
        app.insert_resource(NewCity::holding(maps));
        app.world_mut().spawn((CityRoot, Transform::default()));
        let material = StandardMaterial {
            base_color_texture: Some(load(app, &colour_path("flags"))),
            ..default()
        };
        let source: Handle<StandardMaterial> = app
            .world()
            .resource::<AssetServer>()
            .load("city://modules/detail/island.glb#Material1/std");
        app.world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .insert(source.id(), material)
            .expect("a loading handle");
        named_mesh(app, &source, "Warm paving | bank")
    }

    #[test]
    fn with_the_stone_off_no_mesh_has_deep_joints_not_even_a_marked_one() {
        let mut app = stone_app(&[]);
        let paving = marked_paving(&mut app);
        app.update();
        assert_flat(&app, paving, "the stone is off");
        assert!(key_of(&app, paving).bordered, "it wears the material");

        for on in [SurfaceDetail::Procedural, SurfaceDetail::Unfiltered] {
            switch(&mut app, on);
            assert_deep(&app, paving, "flags");
            switch(&mut app, SurfaceDetail::Classic);
            assert_flat(&app, paving, "the stone is off again");
        }
    }

    #[test]
    fn a_plain_mesh_gets_its_own_material_back_without_a_relief() {
        let mut app = city_app();
        let ashlar = source(&mut app, &colour_path("ashlar"));
        let wall = mesh(&mut app, &ashlar);
        switch(&mut app, SurfaceDetail::Procedural);
        assert_deep(&app, wall, "ashlar");

        switch(&mut app, SurfaceDetail::Classic);

        assert_eq!(plain_of(&app, wall), Some(ashlar.id()));
        let materials = app.world().resource::<Assets<StandardMaterial>>();
        let plain = materials.get(&ashlar).expect("the source");
        assert!(plain.emissive_texture.is_none());
    }

    #[test]
    fn a_relief_goes_to_the_graphics_card_only_once_joints_are_drawn_by_it() {
        let mut app = city_app();
        let reliefs = ["flags", "coping"].map(|family| {
            let relief = load(&app, &relief_path(family).to_string());
            let held = Image {
                asset_usage: RenderAssetUsages::MAIN_WORLD,
                ..default()
            };
            app.world_mut()
                .resource_mut::<Assets<Image>>()
                .insert(relief.id(), held)
                .expect("a loading handle");
            relief
        });
        let usages = |app: &App| {
            let images = app.world().resource::<Assets<Image>>();
            reliefs
                .each_ref()
                .map(|relief| images.get(relief).expect("the relief").asset_usage)
        };
        let [held, released] = [
            RenderAssetUsages::MAIN_WORLD,
            RenderAssetUsages::RENDER_WORLD,
        ];
        app.insert_resource(DeepJoints::Off);
        wall(&mut app, "flags");
        switch(&mut app, SurfaceDetail::Procedural);
        assert_eq!(usages(&app), [held, held], "the joints are off");

        set_joints(&mut app, DeepJoints::On);
        assert_eq!(usages(&app), [released, held], "no mesh wears coping");

        wall(&mut app, "coping");
        app.update();
        assert_eq!(usages(&app), [released, released], "a later arrival");
    }

    /// The defines of the pipeline that a stone material with `joint_sheet` gives a mesh that has
    /// `attributes`.
    fn defines_of(
        attributes: &[MeshVertexAttribute],
        bordered: bool,
        joint_sheet: Option<JointSheet>,
    ) -> Vec<ShaderDefVal> {
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0_f32; 3]; 3]);
        for attribute in attributes {
            let values = if *attribute == Mesh::ATTRIBUTE_UV_0 {
                VertexAttributeValues::Float32x2(vec![[0.0; 2]; 3])
            } else {
                VertexAttributeValues::Float32x4(vec![[0.0; 4]; 3])
            };
            mesh.insert_attribute(*attribute, values);
        }
        let layout = mesh.get_mesh_vertex_buffer_layout(&mut MeshVertexBufferLayouts::default());
        let mut descriptor = RenderPipelineDescriptor {
            fragment: Some(FragmentState::default()),
            ..default()
        };
        let key = StoneKey {
            surface: SurfaceDetail::Classic.into(),
            bordered,
            joint_sheet,
            grained: false,
        };
        key.define(&mut descriptor, &layout);
        let mut defines = descriptor.fragment.expect("kept").shader_defs;
        // The template also names each detail that is off.
        defines.retain(|define| !matches!(define, ShaderDefVal::Bool(_, false)));
        defines
    }

    fn defines(attributes: &[MeshVertexAttribute], sheet: JointSheet) -> Vec<ShaderDefVal> {
        defines_of(attributes, false, Some(sheet))
    }

    #[test]
    fn a_marked_mesh_keeps_its_border_beside_the_joints_and_no_sheet_gives_no_joints() {
        let marked = [
            Mesh::ATTRIBUTE_UV_0,
            Mesh::ATTRIBUTE_TANGENT,
            Mesh::ATTRIBUTE_COLOR,
        ];
        let depth = ShaderDefVal::from(DEPTH_DEF);

        let flat = defines_of(&marked, true, None);
        assert!(!flat.is_empty(), "the border has a define");
        assert!(!flat.contains(&depth));

        let deep = defines_of(&marked, true, Some(JointSheet::TwentyFourMetres));
        assert_eq!(deep, [flat, vec![depth]].concat());
    }

    #[test]
    fn a_mesh_with_map_coordinates_and_tangents_gets_the_defines_of_its_sheet() {
        let mapped = [Mesh::ATTRIBUTE_UV_0, Mesh::ATTRIBUTE_TANGENT];

        assert_eq!(
            defines(&mapped, JointSheet::TwentyFourMetres),
            [ShaderDefVal::from("JOINT_DEPTH")]
        );
        assert_eq!(
            defines(&mapped, JointSheet::TwelveMetres),
            ["JOINT_DEPTH", "JOINT_SHEET_12M"].map(ShaderDefVal::from)
        );
    }

    #[test]
    fn a_mesh_without_map_coordinates_or_tangents_gets_no_define() {
        for attributes in [&[][..], &[Mesh::ATTRIBUTE_UV_0], &[Mesh::ATTRIBUTE_TANGENT]] {
            for sheet in [JointSheet::TwelveMetres, JointSheet::TwentyFourMetres] {
                assert!(defines(attributes, sheet).is_empty(), "{attributes:?}");
            }
        }
    }

    #[test]
    fn the_game_registers_every_module_the_stones_shader_imports_from_it() {
        let mut shaders = Assets::<Shader>::default();

        add_compiled_in_shaders(&mut shaders);

        for (module, import) in [(border::SHADER, border::IMPORT), (SHADER, IMPORT)] {
            let shader = shaders.get(&module).expect("registered");
            assert_eq!(shader.import_path, ShaderImport::Custom(import.into()));
        }
    }

    #[test]
    fn the_shader_is_imported_under_the_games_name_and_watched_with_the_stones() {
        let shader = Shader::from_wesl(SOURCE, SHADER_PATH);

        assert_eq!(shader.import_path, ShaderImport::Custom(IMPORT.into()));
        assert!(is_watched::<Stone>(&SHADER));
    }

    #[test]
    fn the_joints_are_deep_unless_the_file_says_off() {
        let table = [
            (None, Ok(DeepJoints::On)),
            (Some("on"), Ok(DeepJoints::On)),
            (Some("off"), Ok(DeepJoints::Off)),
            (Some("no"), Err(UnknownDeepJoints("no".to_owned()))),
        ];
        for (stored, expected) in table {
            assert_eq!(DeepJoints::from_stored(stored), expected, "{stored:?}");
        }
    }

    fn store_settings(scratch: &Scratch, lines: &str) {
        std::fs::write(scratch.0.join("settings.txt"), lines).expect("a settings file");
    }

    /// What the Settings screen's Apply sends for a row.
    fn apply(app: &mut App, key: &str, value: &str) {
        app.world_mut().write_message(SetGameValue {
            key: key.to_owned(),
            value: value.to_owned(),
        });
        app.update();
    }

    fn joints_of(app: &App) -> DeepJoints {
        *app.world().resource::<DeepJoints>()
    }

    #[test]
    fn the_stored_choice_counts_from_the_first_frame_and_apply_changes_it_in_the_same() {
        let scratch = Scratch::new("deep-joints-stored");
        store_settings(&scratch, "game.gfx_deep_joints = off\n");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        list_reliefs(&mut app, &["flags"]);
        let floor = wall(&mut app, "flags");
        app.update();
        assert_flat(&app, floor, "stored off");

        apply(&mut app, DEEP_JOINTS_SETTING, "on");
        assert_deep(&app, floor, "flags");

        apply(&mut app, DEEP_JOINTS_SETTING, "off");
        assert_flat(&app, floor, "off again");
    }

    #[test]
    fn an_unknown_stored_value_counts_as_on_with_one_warning() {
        let scratch = Scratch::new("deep-joints-unknown");
        store_settings(&scratch, "game.gfx_deep_joints = wild\n");
        let mut launched = None;

        let log = logged_by(&scratch, || {
            let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
            log_on_this_thread(&mut app);
            app.update();
            // Another row's Apply changes the settings and reads the stored value again.
            apply(&mut app, "gfx_aa", "taa");
            apply(&mut app, "gfx_aa", "smaa");
            launched = Some(app);
        });

        assert_eq!(joints_of(&launched.expect("launched")), DeepJoints::On);
        assert_eq!(log.matches("\"wild\" is not on or off").count(), 1, "{log}");
    }

    #[test]
    fn the_row_can_be_changed_only_while_the_city_stone_is_on() {
        for (stone, grey) in [("off", true), ("medium", false), ("strong", false)] {
            let scratch = Scratch::new(&format!("deep-joints-row-{stone}"));
            store_settings(&scratch, &format!("game.gfx_city_stone = {stone}\n"));
            let mut app = live_home_app(&scratch, add_headless_visibility);

            open_the_tab_with(&mut app, LABEL);

            assert_eq!(row_is_grey(&mut app, LABEL), grey, "City stone {stone}");
            assert_eq!(
                row_shows(&mut app, LABEL, "Only with City stone on"),
                grey,
                "City stone {stone}"
            );
            let row = row_holding(&mut app, LABEL);
            assert_eq!(choice_value(app.world(), row), "On", "City stone {stone}");
        }
    }
}
