//! The soft, opaque border between rock and paving, and between grey rock and sand rock. A city
//! release marks the materials that meet at a seam and gives their meshes a vertex alpha: 1 on
//! paving and 0 on rock, and on the grey rock 1 where it meets the sand rock, falling by the
//! metre. A marked mesh wears `StoneMaterial` whether the weathering is on or off, with the other
//! side's colour map beside its own, and `city_border.wesl` and `city_stone.wesl` mix the two.
//!
//! The seams part of the island (`island-seams.glb`) holds the meshes along the lines where a floor
//! meets a rock. There a material's name says what lies across the line (`Rock floor | to rift`) and
//! each point how far the line is, and the shader makes the border from that ([`Side::Meets`],
//! [`Side::DarkRock`], [`Side::SandyDarkRock`]). The garden banks on street slopes use
//! the same measurement where rock meets the earthen path or the sandstone below it.
//!
//! A release without marks (R6 and before) loads and draws nothing more. A marked mesh that cannot
//! be blended (no vertex colour, no city root, or the city does not list the other map) keeps the
//! hard seam and says so once, and so does a mesh of the seams part with an unknown name. Grey and
//! dark rock also need their second texture coordinate: without it the seam stays hard and nothing is
//! said.

use std::path::Path;

use bevy::{
    asset::{AssetPath, RenderAssetUsages, uuid_handle},
    ecs::system::SystemParam,
    mesh::MeshVertexBufferLayoutRef,
    prelude::*,
    render::render_resource::RenderPipelineDescriptor,
    shader::{Shader, ShaderDefVal},
};

use super::{
    Laying, MAP_FOLDERS, MODEL_FOLDERS, family_laying, is_in, joints::has_a_free_emissive_slot,
};
use crate::home::art::city::{CityRoot, NewCity};

/// The border's shader, compiled into the game: the stone's main pass imports it, and a marked
/// mesh's normal prepass runs it.
pub(super) const SHADER: Handle<Shader> = uuid_handle!("6e0c2a5d-93b4-4f1a-8d27-5c4b9a1e7f30");
/// The import the stone's shader names it by.
#[cfg(test)]
pub(super) const IMPORT: &str = "aetherfall::city_border";
/// The path that gives the shader that import.
const SHADER_PATH: &str = "embedded://aetherfall/city_border.wesl";
pub(super) const SOURCE: &str = include_str!("../../../../../../assets/shaders/city_border.wesl");
/// Set on the pipelines of marked meshes that have the other side's map.
pub(super) const BLEND_DEF: &str = "BORDER_BLEND";

/// A stone that can lie across a border.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Family {
    Flags,
    RockFloor,
    BankRock,
    Rift,
}

/// How a family lies in the city.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Looks {
    /// The name its shared maps begin with.
    maps: &'static str,
    /// What its colour map is tinted with: its material's factor times its mean corner tint on level
    /// ground. The installed city decides it.
    pub(super) tint: Vec3,
    /// How far one repeat of the map reaches, in the city's units, three to a real metre.
    pub(super) repeat: f32,
    /// A rock's map is laid on from three sides, a floor's from above.
    pub(super) from_three_sides: bool,
}

impl Family {
    pub(super) fn looks(self) -> Looks {
        let floor = |maps, tint| Looks {
            maps,
            tint,
            repeat: 24.0,
            from_three_sides: false,
        };
        let rock = |maps, tint| Looks {
            maps,
            tint,
            repeat: 17.5,
            from_three_sides: true,
        };
        match self {
            Self::Flags => floor("flags", Vec3::new(0.695, 0.690, 0.488)),
            Self::RockFloor => floor("rock-floor", Vec3::new(0.875, 0.870, 0.851)),
            Self::BankRock => rock("bank-rock", Vec3::new(0.372, 0.279, 0.193)),
            Self::Rift => rock("rift", Vec3::new(0.091, 0.084, 0.083)),
        }
    }
}

/// Which side of a border a marked mesh is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    Paving,
    Rock,
    /// The grey rock, over which the sand rock runs out.
    GreyRock,
    /// A floor or the pale rock at its line to this stone. The vertex alpha says how far that is.
    Meets(Family),
    /// The dark rock at its line to this floor. The second texture coordinate says how far that is.
    DarkRock(Family),
    /// The same, with the sand rock running out over it by the vertex alpha.
    SandyDarkRock(Family),
    /// An upright wall. Its transition follows the measured distance along the masonry.
    Sandstone,
}

impl Side {
    /// The stone across the border.
    pub(super) fn neighbour(self) -> Family {
        match self {
            Self::Paving | Self::GreyRock | Self::Sandstone => Family::BankRock,
            Self::Rock => Family::Flags,
            Self::Meets(family) | Self::DarkRock(family) | Self::SandyDarkRock(family) => family,
        }
    }

    /// The family of the colour map bound beside the mesh's own: the neighbour's, but the sand's on
    /// the sandy dark rock.
    fn incoming_family(self) -> Family {
        match self {
            Self::SandyDarkRock(_) => Family::BankRock,
            _ => self.neighbour(),
        }
    }

    /// The number `city_border.wesl` knows the side by.
    pub(super) fn in_shader(self) -> u32 {
        match self {
            Self::Paving => 0,
            Self::Rock => 1,
            Self::GreyRock => 2,
            Self::Meets(_) => 3,
            Self::DarkRock(_) => 4,
            Self::SandyDarkRock(_) => 5,
            Self::Sandstone => 6,
        }
    }

    /// How the neighbour's map is laid, which its weathering goes by.
    pub(super) fn incoming_laying(self) -> Laying {
        family_laying(self.neighbour().looks().maps).unwrap_or(Laying::Unbroken)
    }
}

/// The part of the island that holds the measured lines.
const SEAMS_PART: &str = "island-seams.glb";

/// The marked materials: the model's file name, the material's exact name in it, and its side.
const MARKS: [(&str, &str, Side); 16] = [
    ("island.glb", "Warm paving | bank", Side::Paving),
    (
        "street-slopes-and-retaining-edges.glb",
        "Warm paving | bank",
        Side::Paving,
    ),
    (
        "street-slopes-and-retaining-edges.glb",
        "Sunwarmed rift | to rock-floor",
        Side::Meets(Family::RockFloor),
    ),
    (
        "street-slopes-and-retaining-edges.glb",
        "Sandstone courses | to bank-rock",
        Side::Sandstone,
    ),
    ("island.glb", "Sunwarmed rift | bank", Side::Rock),
    ("island.glb", "Basalt | sand", Side::GreyRock),
    (
        SEAMS_PART,
        "Rock floor | to bank-rock",
        Side::Meets(Family::BankRock),
    ),
    (
        SEAMS_PART,
        "Warm paving | to bank-rock",
        Side::Meets(Family::BankRock),
    ),
    (
        SEAMS_PART,
        "Rock floor | to rift",
        Side::Meets(Family::Rift),
    ),
    (
        SEAMS_PART,
        "Warm paving | to rift",
        Side::Meets(Family::Rift),
    ),
    (
        SEAMS_PART,
        "Sunwarmed rift | to rock-floor",
        Side::Meets(Family::RockFloor),
    ),
    (
        SEAMS_PART,
        "Sunwarmed rift | to flags",
        Side::Meets(Family::Flags),
    ),
    (
        SEAMS_PART,
        "Basalt | to flags",
        Side::DarkRock(Family::Flags),
    ),
    (
        SEAMS_PART,
        "Basalt | to rock-floor",
        Side::DarkRock(Family::RockFloor),
    ),
    (
        SEAMS_PART,
        "Basalt | sand | to flags",
        Side::SandyDarkRock(Family::Flags),
    ),
    (
        SEAMS_PART,
        "Basalt | sand | to rock-floor",
        Side::SandyDarkRock(Family::RockFloor),
    ),
];

fn is_model(source: &AssetPath, model: &str) -> bool {
    is_in(source.path(), MODEL_FOLDERS)
        && source.path().file_name().is_some_and(|file| file == model)
}

/// Whether the model at `source` has marked materials.
pub(super) fn in_marked_model(source: &AssetPath) -> bool {
    MARKS.iter().any(|(model, ..)| is_model(source, model))
}

/// The side of the material `name` of the model at `source`, if the release marks it.
fn mark_of(source: &AssetPath, name: &str) -> Option<Side> {
    MARKS
        .iter()
        .find(|(model, material, _)| *material == name && is_model(source, model))
        .map(|&(_, _, side)| side)
}

/// The city's folder of shared maps.
const CITY_MAPS: &str = MAP_FOLDERS[0];

/// Where the colour map of `family` is: beside the material's own shared maps, with their
/// extension.
fn colour_map_path(material: &StandardMaterial, family: Family) -> Option<AssetPath<'static>> {
    let own = [
        &material.base_color_texture,
        &material.metallic_roughness_texture,
        &material.normal_map_texture,
    ]
    .into_iter()
    .flatten()
    .filter_map(|texture| texture.path())
    .find(|path| path.label().is_none() && path.path().parent() == Some(Path::new(CITY_MAPS)))?;
    let extension = own.path().extension()?.to_str()?;
    let file = format!("{CITY_MAPS}/{}-colour.{extension}", family.looks().maps);
    Some(AssetPath::from(file).with_source(own.source().clone_owned()))
}

/// What the shader is told about a marked mesh's place at the border.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Seam {
    pub(super) side: Side,
    /// Where the city's root stands: the contract's metres are counted from it.
    pub(super) city_root: Vec3,
}

/// A marked mesh that can be blended: its seam and the other side's colour map.
#[derive(Clone, Debug)]
pub(super) struct Border {
    pub(super) seam: Seam,
    pub(super) incoming: Handle<Image>,
    /// The colour map of the floor beside sandy dark rock, whose `incoming` is the sand's. It goes
    /// into the material's emissive slot.
    pub(super) floor: Option<Handle<Image>>,
}

/// Whether the release marks the material `name` of the model that `source` was loaded from.
pub(super) fn is_marked(source: &Handle<StandardMaterial>, name: Option<&str>) -> bool {
    source
        .path()
        .zip(name)
        .is_some_and(|(model, name)| mark_of(model, name).is_some())
}

/// The city's checked maps and where its root stands.
#[derive(SystemParam)]
pub(super) struct Borders<'w, 's> {
    city: Option<Res<'w, NewCity>>,
    roots: Query<'w, 's, &'static Transform, With<CityRoot>>,
}

impl Borders<'_, '_> {
    /// The border of a mesh that wears `material` of the handle `source` under the glTF name
    /// `name`. `None` for every unmarked material, and, with a warning, for a marked one in a city
    /// without its one root or without the other map in its list, and for an unknown one of the
    /// seams part.
    pub(super) fn of(
        &self,
        source: &Handle<StandardMaterial>,
        material: &StandardMaterial,
        name: Option<&str>,
    ) -> Option<Border> {
        let model = source.path()?;
        let name = name?;
        let Some(side) = mark_of(model, name) else {
            if is_model(model, SEAMS_PART) {
                warn_once!("City border: {model} has no line known as {name:?}, it stays hard");
            }
            return None;
        };
        let Ok(root) = self.roots.single() else {
            warn_once!("City border: the city has no one root, the seam of {model} stays hard");
            return None;
        };
        let incoming = self.colour_map(material, side.incoming_family(), model)?;
        let (side, floor) = match side {
            Side::SandyDarkRock(family) => self.with_its_floor(material, family, model),
            _ => (side, None),
        };
        Some(Border {
            seam: Seam {
                side,
                city_root: root.translation,
            },
            incoming,
            floor,
        })
    }

    /// The sandy dark rock beside the floor `family`, with the floor's map. Where that cannot be
    /// bound the rock keeps its sand, and its line to the floor stays hard.
    fn with_its_floor(
        &self,
        material: &StandardMaterial,
        family: Family,
        model: &AssetPath,
    ) -> (Side, Option<Handle<Image>>) {
        if !has_a_free_emissive_slot(material) {
            warn_once!(
                "City border: a sandy rock of {model} glows, its line to the floor stays hard"
            );
            return (Side::GreyRock, None);
        }
        self.colour_map(material, family, model)
            .map_or((Side::GreyRock, None), |map| {
                (Side::SandyDarkRock(family), Some(map))
            })
    }

    fn colour_map(
        &self,
        material: &StandardMaterial,
        family: Family,
        model: &AssetPath,
    ) -> Option<Handle<Image>> {
        let map = colour_map_path(material, family)
            .and_then(|path| self.city.as_ref()?.shared_map(&path));
        if map.is_none() {
            warn_once!(
                "City border: the city lists no {}-colour map for {model}, its seam stays hard",
                family.looks().maps
            );
        }
        map
    }
}

/// Turns the blend on in a marked mesh's pipeline. A mesh without vertex colour has nothing to
/// blend by.
pub(super) fn specialize(
    descriptor: &mut RenderPipelineDescriptor,
    layout: &MeshVertexBufferLayoutRef,
) {
    if !layout.0.contains(Mesh::ATTRIBUTE_COLOR) {
        warn_once!("City border: a marked mesh has no vertex colour, its seam stays hard");
        return;
    }
    let Some(fragment) = descriptor.fragment.as_mut() else {
        return;
    };
    fragment.shader_defs.push(BLEND_DEF.into());
    let has = |name: &'static str| fragment.shader_defs.contains(&ShaderDefVal::from(name));
    // The prepass writes the normals the main pass and the occlusion read.
    if has("PREPASS_PIPELINE") && has("NORMAL_PREPASS") {
        fragment.shader = SHADER;
    }
}

/// The maps that the city's stone adds to the materials made so far, those of a border's other side,
/// the joints' reliefs and the grain's two, that may still be held back.
#[derive(Resource, Default)]
pub(super) struct IncomingMaps(pub(super) Vec<Handle<Image>>);

/// The city loads its shared maps held back in the main world, and `gt_stream` releases to the
/// graphics card those a model's materials bind. The release checker only asks each tier's models to
/// name every shared map, bound or not, so an added map that no material of the loaded tier binds
/// would stay held and its mesh never be drawn. Once the city draws, every model's maps are
/// released, so whatever is still held is released here.
pub(super) fn release_incoming_maps(
    mut incoming: ResMut<IncomingMaps>,
    mut images: ResMut<Assets<Image>>,
) {
    for map in incoming.0.drain(..) {
        release_held_map(&map, &mut images);
    }
}

/// Sends a map that is still held back in the main world to the graphics card. The images count as
/// changed only when it was.
pub(in crate::home::art) fn release_held_map(
    map: &Handle<Image>,
    images: &mut ResMut<Assets<Image>>,
) {
    let held = images
        .get(map)
        .is_some_and(|image| image.asset_usage == RenderAssetUsages::MAIN_WORLD);
    if held && let Some(mut image) = images.get_mut(map) {
        image.asset_usage = RenderAssetUsages::RENDER_WORLD;
    }
}

/// On a mesh that wears a material with a border. Its pipeline still leaves the hard seam on a
/// mesh without vertex colour (`specialize`).
#[derive(Component)]
pub(super) struct WearsBorderMaterial;

/// Says at each change how many meshes of the city wear the border material.
pub(super) fn report_border_meshes(
    wearing: Query<(), With<WearsBorderMaterial>>,
    mut reported: Local<usize>,
) {
    let count = wearing.iter().count();
    if count != *reported {
        *reported = count;
        info!("City border: meshes with the border material={count}");
    }
}

/// Registers the compiled-in shader, for an app that renders.
pub(super) fn add_shader(shaders: &mut Assets<Shader>) {
    shaders
        .insert(SHADER.id(), Shader::from_wesl(SOURCE, SHADER_PATH))
        .expect("a fixed id takes any asset");
}

#[cfg(test)]
mod tests {
    use af_home::time::{DUSK_TICK, HomeTick};
    use bevy::{
        asset::{RenderAssetUsages, uuid::Uuid},
        camera::CameraProjection,
        gltf::GltfMaterialName,
        mesh::{MeshVertexBufferLayouts, PrimitiveTopology},
        render::render_resource::{CachedPipelineState, FragmentState},
        shader::{ShaderCacheError, ShaderImport},
    };
    use gt_surface::SurfaceDetail;

    use super::super::super::{Flow, UnresolvedPipelines, is_watched};
    use super::super::tests::{
        log_on_this_thread, logged_by, noted, plain_of, stone_app, stone_of, switch, weathered,
    };
    use super::super::{
        DeepJoints, ShaderReport, ShaderWatch, Stone, StoneGrain, StoneKey, StoneMaterial,
        StoneShader, blocks, near::ReachMaterials, stone_pending,
    };
    use super::*;
    use crate::{
        home::{
            light::DUSK_FADE_TICKS,
            live_home_app,
            tests::{add_headless_visibility, stand_the_clock_at},
        },
        tests::Scratch,
    };

    const MAIN_PASS: &str = include_str!("../../../../../../assets/shaders/city_stone.wesl");

    const ISLAND: &str = "city://modules/detail/island.glb";
    const SLOPES: &str = "city://modules/distance/street-slopes-and-retaining-edges.glb";
    const PAVING: &str = "Warm paving | bank";
    const RIFT: &str = "Sunwarmed rift | bank";
    const GREY: &str = "Basalt | sand";

    const SEAMS: &str = "city://modules/detail/island-seams.glb";
    const FAR_SEAMS: &str = "city://modules/distance/island-seams.glb";
    const SANDY_ROCK: &str = "Basalt | sand | to rock-floor";
    /// The names in the seams part: the floors, the pale rock and the dark rock.
    const MEASURED: [(&str, Side); 10] = [
        ("Rock floor | to bank-rock", Side::Meets(Family::BankRock)),
        ("Warm paving | to bank-rock", Side::Meets(Family::BankRock)),
        ("Rock floor | to rift", Side::Meets(Family::Rift)),
        ("Warm paving | to rift", Side::Meets(Family::Rift)),
        (
            "Sunwarmed rift | to rock-floor",
            Side::Meets(Family::RockFloor),
        ),
        ("Sunwarmed rift | to flags", Side::Meets(Family::Flags)),
        ("Basalt | to flags", Side::DarkRock(Family::Flags)),
        ("Basalt | to rock-floor", Side::DarkRock(Family::RockFloor)),
        (
            "Basalt | sand | to flags",
            Side::SandyDarkRock(Family::Flags),
        ),
        (SANDY_ROCK, Side::SandyDarkRock(Family::RockFloor)),
    ];

    fn path(text: &str) -> AssetPath<'static> {
        AssetPath::from(text.to_owned())
    }

    fn image(app: &App, map: &str) -> Handle<Image> {
        app.world().resource::<AssetServer>().load(map.to_owned())
    }

    /// The city's checked maps, and its root at the deck.
    fn city_holding(app: &mut App, maps: &[&str]) {
        let maps = maps.iter().map(|map| image(app, map)).collect();
        app.insert_resource(NewCity::holding(maps));
        app.world_mut()
            .spawn((CityRoot, Transform::from_xyz(0.0, 1600.0, 0.0)));
    }

    fn colour_map(family: &str) -> String {
        format!("city://modules/maps/{family}-colour.png")
    }

    /// A city that lists the colour map of every stone that meets another at a border.
    fn list_every_map(app: &mut App) {
        let maps = ["flags", "rock-floor", "bank-rock", "rift"].map(colour_map);
        city_holding(app, &maps.each_ref().map(String::as_str));
    }

    /// The stone pieces with a city that lists the maps both sides need.
    fn city_app(args: &[&str]) -> App {
        let mut app = stone_app(args);
        list_every_map(&mut app);
        app
    }

    /// The material `number` of the model at `model`, with the colour map `colour`, as the loader
    /// hands it out.
    fn material_of(
        app: &mut App,
        model: &str,
        number: u8,
        colour: &str,
    ) -> Handle<StandardMaterial> {
        let handle: Handle<StandardMaterial> = app
            .world()
            .resource::<AssetServer>()
            .load(format!("{model}#Material{number}/std"));
        let material = StandardMaterial {
            base_color_texture: Some(image(app, colour)),
            ..default()
        };
        app.world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .insert(handle.id(), material)
            .expect("a loading handle");
        handle
    }

    fn named(app: &mut App, material: &Handle<StandardMaterial>, name: &str) -> Entity {
        app.world_mut()
            .spawn((
                Mesh3d::default(),
                GltfMaterialName(name.to_owned()),
                MeshMaterial3d(material.clone()),
            ))
            .id()
    }

    fn paving(app: &mut App) -> (Entity, Handle<StandardMaterial>) {
        let source = material_of(app, ISLAND, 1, "city://modules/maps/flags-colour.png");
        (named(app, &source, PAVING), source)
    }

    fn rift(app: &mut App) -> (Entity, Handle<StandardMaterial>) {
        let colour = "city://modules/maps/bank-rock-colour.png";
        let source = material_of(app, ISLAND, 2, colour);
        (named(app, &source, RIFT), source)
    }

    /// A mesh of the seams part under `name`, whose material there has this `number`.
    fn seam(app: &mut App, number: u8, name: &str) -> (Entity, Handle<StandardMaterial>) {
        let family = match name.split(" | ").next() {
            Some("Warm paving") => "flags",
            Some("Rock floor") => "rock-floor",
            Some("Sunwarmed rift") => "bank-rock",
            _ => "rift",
        };
        let source = material_of(app, SEAMS, number, &colour_map(family));
        (named(app, &source, name), source)
    }

    fn sandy_rock(app: &mut App) -> (Entity, Handle<StandardMaterial>) {
        seam(app, 1, SANDY_ROCK)
    }

    type PutUp = fn(&mut App) -> (Entity, Handle<StandardMaterial>);
    /// One mesh that is marked by its alpha alone and one of the seams part.
    const MARKED: [PutUp; 2] = [paving, sandy_rock];

    /// What the material binds where a glow's map would be.
    fn slot_of(stone: &StoneMaterial) -> Option<String> {
        let map = stone.base.emissive_texture.as_ref()?;
        map.path().map(ToString::to_string)
    }

    /// What a stone of this side has to bind there: its floor's map, on sandy dark rock alone.
    fn floors_map(side: Side) -> Option<String> {
        match side {
            Side::SandyDarkRock(family) => Some(colour_map(family.looks().maps)),
            _ => None,
        }
    }

    fn incoming_of(app: &App, mesh: Entity) -> String {
        let incoming = weathered(app, mesh).extension.second_map();
        incoming
            .and_then(Handle::path)
            .expect("the other side's map")
            .to_string()
    }

    fn wearing_border(app: &mut App) -> usize {
        let mut meshes = app
            .world_mut()
            .query_filtered::<(), With<WearsBorderMaterial>>();
        meshes.iter(app.world()).count()
    }

    #[test]
    fn a_marked_material_is_known_by_its_model_and_exact_name() {
        for (model, name, side) in [
            (ISLAND, PAVING, Side::Paving),
            (SLOPES, PAVING, Side::Paving),
            (ISLAND, RIFT, Side::Rock),
            (ISLAND, GREY, Side::GreyRock),
        ] {
            assert_eq!(mark_of(&path(model), name), Some(side), "{model} {name}");
        }
        for (model, name) in [
            (ISLAND, "Warm paving"),
            (ISLAND, "Sunwarmed rift"),
            (ISLAND, "Basalt"),
            (ISLAND, "Warm paving | Bank"),
            (ISLAND, "Warm paving | bank "),
            (ISLAND, "Buried paving"),
            (SLOPES, RIFT),
            ("city://modules/detail/cliff.glb", PAVING),
            ("city://modules/detail/island-2.glb", PAVING),
            ("gardens://replacements/detail/island.glb", PAVING),
            ("city://modules/maps/island.glb", PAVING),
        ] {
            assert_eq!(mark_of(&path(model), name), None, "{model} {name}");
        }
    }

    #[test]
    fn a_name_of_the_seams_part_gives_its_side_and_family() {
        for (name, side) in MEASURED {
            for model in [SEAMS, FAR_SEAMS] {
                assert_eq!(mark_of(&path(model), name), Some(side), "{model} {name}");
            }
            for model in [
                ISLAND,
                "city://modules/detail/cliff.glb",
                "city://modules/detail/island-seams-2.glb",
                "gardens://replacements/detail/island-seams.glb",
            ] {
                assert_eq!(mark_of(&path(model), name), None, "{model} {name}");
            }
        }
        for name in [
            "Rock floor",
            "Basalt",
            "Rock floor | to",
            "Rock floor | to sea",
            "Rock floor | to rift ",
            "Rock floor | to rift | sand",
            "Cold Rock floor | to rift",
            "Basalt | to rift",
            PAVING,
            GREY,
        ] {
            assert_eq!(mark_of(&path(SEAMS), name), None, "{name}");
        }
    }

    #[test]
    fn the_garden_banks_blend_into_rock_floor_in_both_slope_models() {
        const BANK: &str = "Sunwarmed rift | to rock-floor";
        for model in [
            "city://modules/detail/street-slopes-and-retaining-edges.glb",
            SLOPES,
        ] {
            assert_eq!(
                mark_of(&path(model), BANK),
                Some(Side::Meets(Family::RockFloor))
            );
            assert_eq!(mark_of(&path(model), "Sunwarmed rift"), None);
            assert_eq!(mark_of(&path(model), "Sunwarmed rift | to flags"), None);
            let mut app = city_app(&[]);
            let source = material_of(
                &mut app,
                model,
                0,
                "city://modules/maps/bank-rock-colour.png",
            );
            let bank = named(&mut app, &source, BANK);
            app.update();
            assert_eq!(
                incoming_of(&app, bank),
                "city://modules/maps/rock-floor-colour.png"
            );
            assert_eq!(wearing_border(&mut app), 1);
        }
    }

    #[test]
    fn a_garden_wall_keeps_its_ashlar_grid_where_the_rock_fades_out() {
        const RETURN: &str = "Sandstone courses | to bank-rock";
        assert_eq!(mark_of(&path(ISLAND), RETURN), None);
        assert_eq!(mark_of(&path(SEAMS), RETURN), None);
        for model in [
            "city://modules/detail/street-slopes-and-retaining-edges.glb",
            SLOPES,
        ] {
            assert_eq!(mark_of(&path(model), "Sandstone courses"), None);
            let mut app = city_app(&[]);
            let map = colour_map("ashlar");
            let source = material_of(&mut app, model, 1, &map);
            let wall = named(&mut app, &source, RETURN);
            app.update();
            let stone = &weathered(&app, wall).extension;
            assert_eq!(stone.laying, blocks(6, 12));
            assert_eq!(stone.seam.map(|seam| seam.side), Some(Side::Sandstone));
            assert_eq!(incoming_of(&app, wall), colour_map("bank-rock"));
            assert_eq!(wearing_border(&mut app), 1);
        }
    }

    #[test]
    fn the_dark_rocks_names_give_the_rock_side_the_floors_family_and_sand_where_it_is_named() {
        const PLAIN: u32 = 4;
        const SANDY: u32 = 5;
        for (name, number, floor, second_map) in [
            ("Basalt | to flags", PLAIN, Family::Flags, Family::Flags),
            (
                "Basalt | to rock-floor",
                PLAIN,
                Family::RockFloor,
                Family::RockFloor,
            ),
            (
                "Basalt | sand | to flags",
                SANDY,
                Family::Flags,
                Family::BankRock,
            ),
            (
                "Basalt | sand | to rock-floor",
                SANDY,
                Family::RockFloor,
                Family::BankRock,
            ),
        ] {
            let side = mark_of(&path(SEAMS), name).expect(name);
            assert_eq!(side.in_shader(), number, "{name}");
            assert_eq!(side.neighbour(), floor, "{name}");
            assert_eq!(side.incoming_family(), second_map, "{name}");
        }
    }

    #[test]
    fn the_other_map_lies_beside_the_materials_own_with_their_extension() {
        let app = stone_app(&[]);
        let shared = |map: &str| Some(image(&app, map));
        let other = |material: &StandardMaterial, side: Side| {
            colour_map_path(material, side.incoming_family()).map(|path| path.to_string())
        };
        let png = StandardMaterial {
            base_color_texture: shared("city://modules/maps/flags-colour.png"),
            ..default()
        };
        // R7's first candidate: the rift's colour map is embedded, its normal map shared.
        let embedded = StandardMaterial {
            base_color_texture: shared("city://modules/detail/island.glb#Texture16"),
            normal_map_texture: shared("city://modules/maps/rift-normal.ktx2"),
            ..default()
        };

        assert_eq!(
            other(&png, Side::Paving).as_deref(),
            Some("city://modules/maps/bank-rock-colour.png")
        );
        assert_eq!(
            other(&embedded, Side::Rock).as_deref(),
            Some("city://modules/maps/flags-colour.ktx2")
        );
        assert_eq!(
            other(&embedded, Side::GreyRock).as_deref(),
            Some("city://modules/maps/bank-rock-colour.ktx2")
        );
        assert_eq!(
            other(&png, Side::Meets(Family::Rift)).as_deref(),
            Some("city://modules/maps/rift-colour.png")
        );
        assert_eq!(other(&StandardMaterial::default(), Side::Paving), None);
    }

    #[test]
    fn the_other_sides_blocks_are_its_maps() {
        assert_eq!(Side::Paving.incoming_laying(), Laying::Unbroken);
        assert_eq!(Side::Rock.incoming_laying(), blocks(7, 8));
        assert_eq!(Side::GreyRock.incoming_laying(), Laying::Unbroken);
        for (name, side) in MEASURED {
            let laying = match side.neighbour() {
                Family::Flags => blocks(7, 8),
                Family::RockFloor | Family::BankRock | Family::Rift => Laying::Unbroken,
            };
            assert_eq!(side.incoming_laying(), laying, "{name}");
        }
    }

    #[test]
    fn a_marked_mesh_wears_the_material_with_the_stone_off_and_an_unmarked_one_stays_plain() {
        let mut app = city_app(&[]);
        let (paved, _) = paving(&mut app);
        let (rock, _) = rift(&mut app);
        let colour = "city://modules/maps/flags-colour.png";
        let source = material_of(&mut app, ISLAND, 0, colour);
        let unmarked = named(&mut app, &source, "Warm paving");

        app.update();

        assert_eq!(
            incoming_of(&app, paved),
            "city://modules/maps/bank-rock-colour.png"
        );
        assert_eq!(
            incoming_of(&app, rock),
            "city://modules/maps/flags-colour.png"
        );
        assert_eq!(
            weathered(&app, paved).extension.detail,
            SurfaceDetail::Classic
        );
        assert_eq!(plain_of(&app, unmarked), Some(source.id()));
        assert_eq!(stone_of(&app, unmarked), None);
        assert_eq!(wearing_border(&mut app), 2);
        assert_eq!(noted(&app), 0);
    }

    #[test]
    fn a_marked_mesh_keeps_the_material_through_every_switch() {
        let mut app = city_app(&[]);
        let (paved, _) = paving(&mut app);
        let ashlar = material_of(&mut app, ISLAND, 3, "city://modules/maps/ashlar-colour.png");
        let wall = named(&mut app, &ashlar, "Warm ashlar");
        app.update();
        let first = stone_of(&app, paved).expect("stone while off");

        for detail in [
            SurfaceDetail::Procedural,
            SurfaceDetail::Unfiltered,
            SurfaceDetail::Classic,
            SurfaceDetail::Procedural,
            SurfaceDetail::Classic,
        ] {
            switch(&mut app, detail);

            assert_eq!(stone_of(&app, paved), Some(first), "{detail:?}");
            assert_eq!(plain_of(&app, paved), None, "{detail:?}");
            assert_eq!(weathered(&app, paved).extension.detail, detail);
            let stone_on = detail != SurfaceDetail::Classic;
            assert_eq!(stone_of(&app, wall).is_some(), stone_on, "{detail:?}");
            assert_eq!(plain_of(&app, wall).is_some(), !stone_on, "{detail:?}");
        }
    }

    #[test]
    fn a_marked_mesh_returns_to_plain_when_the_shader_is_broken() {
        let mut app = city_app(&[]);
        let (paved, source) = paving(&mut app);
        app.update();

        app.world()
            .resource::<ShaderWatch<Stone>>()
            .publish(ShaderReport::Failed("boom".into()));
        app.update();

        assert_eq!(plain_of(&app, paved), Some(source.id()));
        assert_eq!(stone_of(&app, paved), None);
        assert_eq!(wearing_border(&mut app), 0);
    }

    #[test]
    fn a_border_prepass_that_fails_alone_brings_the_marked_meshes_back_to_plain() {
        let mut app = city_app(&[]);
        let (paved, source) = paving(&mut app);
        app.update();
        let server = app.world().resource::<AssetServer>();
        let main_pass: Handle<Shader> = server.load(super::super::SHADER_PATH);
        let (_, prepass) = specialized(&coloured(), &["PREPASS_PIPELINE", "NORMAL_PREPASS"]);
        assert!(
            !is_watched::<Flow>(&prepass),
            "the water's watch is its own"
        );

        let queued = CachedPipelineState::Queued;
        let failed =
            CachedPipelineState::Err(ShaderCacheError::ProcessShaderError("prepass".into()));
        let pipelines = [(main_pass, &queued), (prepass, &failed)];
        let watched = pipelines
            .iter()
            .enumerate()
            .filter(|(_, (shader, _))| is_watched::<Stone>(shader))
            .map(|(id, &(_, state))| (id, state));
        let report = UnresolvedPipelines::default().report(watched);
        assert_eq!(report, ShaderReport::Failed("prepass".into()));
        app.world().resource::<ShaderWatch<Stone>>().publish(report);
        app.update();

        assert_eq!(plain_of(&app, paved), Some(source.id()));
        assert_eq!(stone_of(&app, paved), None);
        assert_eq!(wearing_border(&mut app), 0);
    }

    #[test]
    fn the_cover_waits_while_a_noted_marked_mesh_still_wears_plain() {
        for put_up in MARKED {
            let mut app = city_app(&[]);
            app.insert_resource(StoneShader(Handle::default()));
            let colour = "city://modules/maps/flags-colour.png";
            let unmarked = material_of(&mut app, ISLAND, 0, colour);
            named(&mut app, &unmarked, "Warm paving");
            app.update();
            assert!(
                !stone_pending(app.world()),
                "an unmarked one is not waited for"
            );

            let (marked, _) = put_up(&mut app);
            app.update();
            assert!(stone_pending(app.world()), "while the shader loads");

            app.world_mut().remove_resource::<StoneShader>();
            app.update();
            assert!(stone_of(&app, marked).is_some());
            assert!(!stone_pending(app.world()));
        }
    }

    #[test]
    fn a_broken_shader_ends_the_wait_for_the_marked_meshes() {
        for put_up in MARKED {
            let mut app = city_app(&[]);
            app.insert_resource(StoneShader(Handle::default()));
            put_up(&mut app);
            app.update();
            assert!(stone_pending(app.world()));

            app.world()
                .resource::<ShaderWatch<Stone>>()
                .publish(ShaderReport::Failed("boom".into()));
            app.update();

            assert!(!stone_pending(app.world()));
        }
    }

    #[test]
    fn a_marked_mesh_given_another_material_gives_the_blend_up() {
        let mut app = city_app(&[]);
        let (paved, _) = paving(&mut app);
        app.update();
        let other = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial::default());

        app.world_mut()
            .entity_mut(paved)
            .insert(MeshMaterial3d(other.clone()));
        app.update();

        assert_eq!(plain_of(&app, paved), Some(other.id()));
        assert_eq!(stone_of(&app, paved), None);
        assert_eq!(wearing_border(&mut app), 0);
    }

    #[test]
    fn a_release_without_marks_loads_and_wears_nothing_more() {
        let mut app = stone_app(&[]);
        city_holding(&mut app, &["city://modules/maps/flags-colour.png"]);
        let flags = "city://modules/maps/flags-colour.png";
        let paving = material_of(&mut app, ISLAND, 0, flags);
        let walk = named(&mut app, &paving, "Warm paving");
        let embedded = "city://modules/detail/island.glb#Texture1";
        let rift = material_of(&mut app, ISLAND, 1, embedded);
        let cliff = named(&mut app, &rift, "Sunwarmed rift");

        app.update();
        app.update();

        assert_eq!(plain_of(&app, walk), Some(paving.id()));
        assert_eq!(plain_of(&app, cliff), Some(rift.id()));
        assert_eq!(app.world().resource::<Assets<StoneMaterial>>().len(), 0);
        assert!(app.world().resource::<IncomingMaps>().0.is_empty());
        assert_eq!(wearing_border(&mut app), 0);
        assert_eq!(noted(&app), 0);
        let server = app.world().resource::<AssetServer>();
        let rock = server.get_handle::<Image>("city://modules/maps/bank-rock-colour.png");
        assert!(rock.is_none());
    }

    /// The one test in which a map is missing: the game says so once in a launch, and all tests share
    /// one.
    #[test]
    fn a_marked_mesh_whose_other_map_is_not_listed_keeps_the_hard_seam_with_one_warning() {
        let scratch = Scratch::new("city-border-missing-map");
        let mut app = stone_app(&[]);
        log_on_this_thread(&mut app);
        city_holding(&mut app, &["city://modules/maps/flags-colour.png"]);
        let (first, source) = paving(&mut app);
        let second = named(&mut app, &source, PAVING);
        let (floor, floors_own) = seam(&mut app, 0, "Rock floor | to rift");
        let (rock, rocks_own) = sandy_rock(&mut app);

        let log = logged_by(&scratch, || {
            app.update();
            app.update();
        });

        for (mesh, own) in [
            (first, &source),
            (second, &source),
            (floor, &floors_own),
            (rock, &rocks_own),
        ] {
            assert_eq!(plain_of(&app, mesh), Some(own.id()));
        }
        assert_eq!(noted(&app), 0);
        assert_eq!(log.matches("City border:").count(), 1, "{log}");

        // Only the floor's map is missing here: the rock keeps its sand.
        let mut app = stone_app(&[]);
        city_holding(&mut app, &["city://modules/maps/bank-rock-colour.png"]);
        let (rock, _) = sandy_rock(&mut app);
        app.update();
        assert_keeps_only_its_sand(&app, rock);
        assert_eq!(slot_of(weathered(&app, rock)), None);
    }

    /// Sandy dark rock that is drawn as the sandy grey rock is, with a hard line to its floor.
    fn assert_keeps_only_its_sand(app: &App, rock: Entity) {
        let stone = &weathered(app, rock).extension;
        assert_eq!(stone.seam.map(|seam| seam.side), Some(Side::GreyRock));
        assert_eq!(stone.floor, None);
        assert_eq!(
            incoming_of(app, rock),
            "city://modules/maps/bank-rock-colour.png"
        );
    }

    #[test]
    fn an_unknown_name_in_the_seams_part_stays_plain_with_one_warning() {
        let scratch = Scratch::new("city-border-unknown-name");
        let mut app = city_app(&[]);
        log_on_this_thread(&mut app);
        let (first, source) = seam(&mut app, 0, "Rock floor | to sea");
        let second = named(&mut app, &source, "Rock floor");

        let log = logged_by(&scratch, || {
            app.update();
            app.update();
        });

        for mesh in [first, second] {
            assert_eq!(plain_of(&app, mesh), Some(source.id()));
        }
        assert_eq!(log.matches("City border:").count(), 1, "{log}");
    }

    #[test]
    fn the_floors_map_lies_in_the_slot_of_sandy_dark_rock_alone_through_every_switch() {
        let mut app = city_app(&[]);
        let meshes: Vec<_> = (0_u8..)
            .zip(MEASURED)
            .map(|(number, (name, side))| (name, side, seam(&mut app, number, name).0))
            .collect();

        for detail in [
            SurfaceDetail::Classic,
            SurfaceDetail::Procedural,
            SurfaceDetail::Unfiltered,
            SurfaceDetail::Classic,
        ] {
            for (joints, grain) in [
                (DeepJoints::On, StoneGrain::On),
                (DeepJoints::Off, StoneGrain::On),
                (DeepJoints::Off, StoneGrain::Off),
                (DeepJoints::On, StoneGrain::Off),
            ] {
                app.insert_resource(joints).insert_resource(grain);
                switch(&mut app, detail);

                for &(name, side, mesh) in &meshes {
                    let stone = weathered(&app, mesh);
                    let why = format!("{name}, {detail:?}, {joints:?}, {grain:?}");
                    assert_eq!(slot_of(stone), floors_map(side), "{why}");
                    assert_eq!(stone.base.emissive, LinearRgba::BLACK, "{why}");
                    let awaited: Vec<_> = stone.extension.further_maps().collect();
                    assert!(
                        awaited.contains(stone.extension.second_map().expect("a second map")),
                        "{why}"
                    );
                    let mut bound = stone.base.emissive_texture.iter();
                    assert!(bound.all(|map| awaited.contains(map)), "{why}");
                }
            }
        }
    }

    #[test]
    fn the_floors_map_stays_in_the_slot_from_any_distance() {
        let mut app = stone_app(&[]);
        let grain = ["near-stone-relief", "near-stone-surface"]
            .map(|map| format!("city://modules/maps/{map}.ktx2"));
        let colours = ["rock-floor", "bank-rock"].map(colour_map);
        let maps: Vec<&str> = grain.iter().chain(&colours).map(String::as_str).collect();
        city_holding(&mut app, &maps);
        let (rock, _) = sandy_rock(&mut app);
        switch(&mut app, SurfaceDetail::Procedural);
        let by_reach = app.world().get::<ReachMaterials>(rock);
        let by_reach = by_reach.expect("a material for each reach").clone();

        for joints in [DeepJoints::On, DeepJoints::Off] {
            for grain in [StoneGrain::On, StoneGrain::Off] {
                app.insert_resource(joints).insert_resource(grain);
                app.update();

                let made = app.world().resource::<Assets<StoneMaterial>>();
                for stone in [&by_reach.near, &by_reach.middle, &by_reach.far] {
                    let stone = made.get(stone).expect("the material");
                    assert_eq!(slot_of(stone), Some(colour_map("rock-floor")));
                    assert_eq!(stone.base.emissive, LinearRgba::BLACK);
                }
            }
        }
    }

    #[test]
    fn a_sandy_rock_that_glows_or_whose_slot_is_taken_keeps_a_hard_line_with_one_warning() {
        let scratch = Scratch::new("city-border-taken-slot");
        let mut app = city_app(&[]);
        log_on_this_thread(&mut app);
        let (lit, glowing) = seam(&mut app, 1, SANDY_ROCK);
        let (mapped, taken) = seam(&mut app, 2, SANDY_ROCK);
        let glow = LinearRgba::rgb(0.0, 0.2, 0.0);
        let own = "city://modules/maps/lamp-glow.ktx2";
        let map = image(&app, own);
        let mut materials = app.world_mut().resource_mut::<Assets<StandardMaterial>>();
        materials.get_mut(&glowing).expect("the source").emissive = glow;
        materials
            .get_mut(&taken)
            .expect("the source")
            .emissive_texture = Some(map);

        let log = logged_by(&scratch, || {
            app.update();
            app.update();
        });

        for rock in [lit, mapped] {
            assert_keeps_only_its_sand(&app, rock);
        }
        assert_eq!(weathered(&app, lit).base.emissive, glow);
        assert_eq!(slot_of(weathered(&app, lit)), None);
        assert_eq!(slot_of(weathered(&app, mapped)).as_deref(), Some(own));
        // Both wear the border material, and the log says that too.
        let warnings = log.matches("its line to the floor stays hard").count();
        assert_eq!(warnings, 1, "{log}");
    }

    /// In live Home, with every system that follows the hour.
    #[test]
    fn the_dark_rocks_never_glow_by_day_at_dusk_or_at_night() {
        const DAY: HomeTick = 100;
        const DUSK: HomeTick = DUSK_TICK + DUSK_FADE_TICKS / 2;
        const NIGHT: HomeTick = DUSK_TICK + DUSK_FADE_TICKS;

        let scratch = Scratch::new("city-border-no-glow");
        let mut app = live_home_app(&scratch, |app| {
            add_headless_visibility(app);
            app.init_asset::<StandardMaterial>();
        });
        list_every_map(&mut app);
        let rocks: Vec<_> = (0_u8..)
            .zip(MEASURED)
            .filter(|(_, (_, side))| !matches!(side, Side::Meets(_)))
            .map(|(number, (name, side))| (name, side, seam(&mut app, number, name)))
            .collect();
        assert_eq!(rocks.len(), 4);
        let lights = ["Lantern | Glass", "Works | Room1"].map(|name| {
            let glowing = StandardMaterial {
                emissive: LinearRgba::rgb(3.0, 1.2, 0.3),
                ..default()
            };
            let mut materials = app.world_mut().resource_mut::<Assets<StandardMaterial>>();
            let glowing = materials.add(glowing);
            named(&mut app, &glowing, name);
            glowing
        });
        app.update();

        let glow_of = |app: &App, material: &Handle<StandardMaterial>| {
            let materials = app.world().resource::<Assets<StandardMaterial>>();
            materials.get(material).expect("the material").emissive
        };
        let mut shone = Vec::new();
        for hour in [DAY, DUSK, NIGHT] {
            stand_the_clock_at(&mut app, hour);

            for (name, side, (mesh, source)) in &rocks {
                let stone = weathered(&app, *mesh);
                assert_eq!(slot_of(stone), floors_map(*side), "{name} at {hour}");
                assert_eq!(stone.base.emissive, LinearRgba::BLACK, "{name} at {hour}");
                assert_eq!(glow_of(&app, source), LinearRgba::BLACK, "{name} at {hour}");
            }
            shone.push(lights.each_ref().map(|light| glow_of(&app, light)));
        }
        for light in [0, 1] {
            assert_ne!(shone[0][light], shone[2][light], "a control: the hour came");
        }
    }

    #[test]
    fn a_marked_mesh_without_a_city_root_keeps_the_hard_seam_with_one_warning() {
        let scratch = Scratch::new("city-border-no-root");
        let mut app = stone_app(&[]);
        log_on_this_thread(&mut app);
        let map = image(&app, "city://modules/maps/bank-rock-colour.png");
        app.insert_resource(NewCity::holding(vec![map]));
        let (first, source) = paving(&mut app);
        let second = named(&mut app, &source, PAVING);

        let log = logged_by(&scratch, || {
            app.update();
            app.update();
        });

        for mesh in [first, second] {
            assert_eq!(plain_of(&app, mesh), Some(source.id()));
        }
        assert_eq!(log.matches("City border:").count(), 1, "{log}");
    }

    #[test]
    fn a_map_no_material_binds_is_released_so_the_city_can_open() {
        let mut app = city_app(&[]);
        let held = Image {
            asset_usage: RenderAssetUsages::MAIN_WORLD,
            ..default()
        };
        let map = Handle::<Image>::from(Uuid::from_u128(7));
        app.world_mut()
            .resource_mut::<Assets<Image>>()
            .insert(map.id(), held)
            .expect("a fixed id");
        app.world_mut()
            .resource_mut::<IncomingMaps>()
            .0
            .push(map.clone());

        app.update();

        let images = app.world().resource::<Assets<Image>>();
        let usage = images.get(&map).map(|image| image.asset_usage);
        assert_eq!(usage, Some(RenderAssetUsages::RENDER_WORLD));
    }

    fn specialized(mesh: &Mesh, defs: &[&'static str]) -> (Vec<ShaderDefVal>, Handle<Shader>) {
        let layout = mesh.get_mesh_vertex_buffer_layout(&mut MeshVertexBufferLayouts::default());
        let mut descriptor = RenderPipelineDescriptor {
            fragment: Some(FragmentState {
                shader_defs: defs.iter().map(|&def| def.into()).collect(),
                ..default()
            }),
            ..default()
        };
        specialize(&mut descriptor, &layout);
        let fragment = descriptor.fragment.expect("kept");
        (fragment.shader_defs, fragment.shader)
    }

    fn triangle() -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0_f32; 3]; 3])
    }

    fn coloured() -> Mesh {
        triangle().with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1.0_f32; 4]; 3])
    }

    #[test]
    fn a_marked_pipeline_blends_and_only_its_normal_prepass_takes_the_borders_shader() {
        let blend = ShaderDefVal::from(BLEND_DEF);

        let (main, shader) = specialized(&coloured(), &[]);
        assert!(main.contains(&blend));
        assert_eq!(shader, Handle::default());

        let (_, shader) = specialized(&coloured(), &["PREPASS_PIPELINE", "NORMAL_PREPASS"]);
        assert_eq!(shader, SHADER);

        let (_, shader) = specialized(&coloured(), &["PREPASS_PIPELINE"]);
        assert_eq!(shader, Handle::default(), "a depth pass keeps Bevy's");
    }

    #[test]
    fn a_mesh_without_vertex_colour_is_not_blended() {
        let (defs, shader) = specialized(&triangle(), &["PREPASS_PIPELINE", "NORMAL_PREPASS"]);

        assert!(!defs.contains(&ShaderDefVal::from(BLEND_DEF)));
        assert_eq!(shader, Handle::default());
    }

    #[test]
    fn the_shader_is_imported_under_the_games_name() {
        let shader = Shader::from_wesl(SOURCE, SHADER_PATH);

        assert_eq!(shader.import_path, ShaderImport::Custom(IMPORT.into()));
    }

    #[test]
    fn the_shader_knows_each_side_by_the_number_the_game_writes() {
        for (name, side) in [
            ("PAVING_SIDE", Side::Paving),
            ("ROCK_SIDE", Side::Rock),
            ("GREY_SIDE", Side::GreyRock),
            ("MEETS_SIDE", Side::Meets(Family::Rift)),
            ("DARK_SIDE", Side::DarkRock(Family::Flags)),
            ("SANDY_DARK_SIDE", Side::SandyDarkRock(Family::Flags)),
            ("SANDSTONE_SIDE", Side::Sandstone),
        ] {
            let line = format!("const {name}: u32 = {}u;", side.in_shader());
            assert!(SOURCE.contains(&line), "{line}");
        }
    }

    #[test]
    fn the_grey_rock_beside_the_sand_takes_the_sands_map_and_the_other_grey_rock_stays_plain() {
        let mut app = city_app(&[]);
        let colour = "city://modules/maps/rift-colour.png";
        // The island holds the two as materials of their own, and the stone is kept by material.
        let sandy = material_of(&mut app, ISLAND, 22, colour);
        let plain = material_of(&mut app, ISLAND, 1, colour);
        let beside = named(&mut app, &sandy, GREY);
        let elsewhere = named(&mut app, &plain, "Basalt");

        app.update();

        assert_eq!(
            incoming_of(&app, beside),
            "city://modules/maps/bank-rock-colour.png"
        );
        assert_eq!(plain_of(&app, elsewhere), Some(plain.id()));
        assert_eq!(wearing_border(&mut app), 1);

        switch(&mut app, SurfaceDetail::Procedural);
        let elsewhere = &weathered(&app, elsewhere).extension;
        assert!(!StoneKey::from(elsewhere).bordered);
        assert_eq!((elsewhere.second_map(), &elsewhere.floor), (None, &None));
    }

    /// `faded` of city_border.wesl.
    fn faded(share: f32, rock: Vec3) -> f32 {
        let luminance = rock.dot(Vec3::new(0.2126, 0.7152, 0.0722));
        let t = ((share * (0.94 + 0.85 * luminance) - 0.035) / 0.905).clamp(0.0, 1.0);
        t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
    }

    /// `border_amount` of city_border.wesl.
    fn amount(side: Side, rock: Vec3, up: f32, alpha: f32) -> f32 {
        let paving = alpha.clamp(0.0, 1.0);
        match side {
            Side::Rock => faded(paving, rock) * ((up - 0.15) * 1.75).clamp(0.0, 1.0),
            Side::Paving => faded(1.0 - paving, rock),
            Side::GreyRock => 0.0,
            Side::Meets(_) | Side::DarkRock(_) | Side::SandyDarkRock(_) | Side::Sandstone => {
                panic!("a measured line has no fade")
            }
        }
    }

    fn near(value: f32, expected: f32) -> bool {
        (value - expected).abs() < 1.0e-4
    }

    #[test]
    fn the_mirror_of_the_fade_is_the_shaders() {
        for line in [
            "let luminance = dot(rock, ROCK_LUMINANCE);",
            "const ROCK_LUMINANCE: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);",
            "let t = clamp((share * (0.94 + 0.85 * luminance) - 0.035) / 0.905, 0.0, 1.0);",
            "return t * t * t * (t * (t * 6.0 - 15.0) + 10.0);",
            "return faded(paving, rock) * clamp((authored.y - 0.15) * 1.75, 0.0, 1.0);",
            "return faded(1.0 - paving, rock);",
            "if stone.side == GREY_SIDE {\n        return 0.0;",
            "return select(1.0 - amount, 1.0, stone.side == GREY_SIDE);",
        ] {
            assert!(SOURCE.contains(line), "{line}");
        }
    }

    /// The camera must not move the border: what a surface is comes from the mesh's own normal.
    /// The mix with the mapped normal needs the face seen, which Bevy turns the mapped one to.
    #[test]
    fn each_pass_reads_the_surface_by_its_own_normal_and_mixes_towards_the_face_seen() {
        for line in [
            "let face = face_normal(authored, pbr_input.flags, pbr_input.material.flags, is_front);",
            "let rock = border_rock(instance, stone, metres, ddx, ddy, authored);",
            "let amount = border_amount(stone, rock, authored, in.color.a);",
            "let rock_left = relief_left(stone, over.amount);",
            "pbr_input.N = normalize(mix(face, pbr_input.N, rock_left));",
            "pbr_input.N = normalize(mix(plain.N, pbr_input.N, rock_left));",
        ] {
            assert!(MAIN_PASS.contains(line), "{line}");
        }
        for line in [
            "let face = face_normal(authored, mesh[in.instance_index].flags, flags, is_front);",
            "let rock = border_rock(in.instance_index, stone, metres, ddx, ddy, authored);",
            "amount = border_amount(stone, rock, authored, in.color.a);",
            "normal = normalize(mix(face, normalize(normal), relief_left(stone, amount)));",
            "if double_sided && !front {",
        ] {
            assert!(SOURCE.contains(line), "{line}");
        }
    }

    #[test]
    fn the_fade_runs_from_nothing_to_all_and_is_eased_between() {
        let dark = Vec3::ZERO;
        let light = Vec3::splat(0.2);

        assert!(near(faded(0.0, dark), 0.0) && near(faded(0.0, light), 0.0));
        assert!(near(faded(1.0, dark), 1.0) && near(faded(1.0, light), 1.0));
        assert!(near(faded(0.5, dark), 0.4638), "{}", faded(0.5, dark));
        assert!(near(faded(0.5, light), 0.6378), "{}", faded(0.5, light));
    }

    #[test]
    fn alpha_one_is_paving_on_both_sides() {
        let rock = Vec3::splat(0.2);

        assert!(
            near(amount(Side::Paving, rock, 1.0, 1.0), 0.0),
            "paving stays"
        );
        assert!(
            near(amount(Side::Paving, rock, 1.0, 0.0), 1.0),
            "takes rock"
        );
        assert!(
            near(amount(Side::Rock, rock, 1.0, 1.0), 1.0),
            "takes paving"
        );
        assert!(near(amount(Side::Rock, rock, 1.0, 0.0), 0.0), "rock stays");
        assert!(
            near(amount(Side::Rock, rock, 0.0, 1.0), 0.0),
            "a wall stays"
        );
        assert!(
            near(amount(Side::GreyRock, rock, 1.0, 1.0), 0.0),
            "the grey rock takes no paving"
        );
    }

    /// `patch_share` of city_stone.wesl.
    fn patch_share(nearness: f32, light: f32) -> f32 {
        let light = (2.0 * (light - 0.5)).clamp(-1.0, 1.0);
        let open = 4.0 * nearness * (1.0 - nearness);
        let t = ((nearness + light * 0.9 * 0.5 * open - 0.25) / 0.5).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    #[test]
    fn rock_laid_on_again_is_as_light_as_the_two_layers_it_mixes() {
        for line in [
            "let both = 0.5 * (map_light(pbr_input, in) + dot(rock.colour, LUMINANCE));",
            "let share = patch_share(nearness, both);",
            "/ max(dot(tint, LUMINANCE), 1.0e-4);",
        ] {
            assert!(MAIN_PASS.contains(line), "{line}");
        }

        let lights = [0.1, 0.3, 0.45, 0.6, 0.9];
        let pairs = || lights.iter().flat_map(|a| lights.map(|b| (*a, b)));
        let mean = lights.iter().sum::<f32>() / lights.len() as f32;
        for nearness in [0.3, 0.5, 0.7] {
            let mixed: f32 = pairs()
                .map(|(own, laid)| {
                    let share = patch_share(nearness, 0.5 * (own + laid));
                    own * (1.0 - share) + laid * share
                })
                .sum();
            let count = pairs().count() as f32;
            assert!((mixed / count / mean - 1.0).abs() < 0.001, "at {nearness}");
        }
    }

    #[test]
    fn the_sand_is_whole_on_the_line_and_gone_past_its_reach_on_light_and_dark_rock() {
        const REACH_M: f32 = 1.2;
        const ALPHA_M: f32 = 16.0;
        let sand_at = |metres: f32, light: f32| {
            let alpha = 1.0 - metres / ALPHA_M;
            patch_share((1.0 - (1.0 - alpha) * ALPHA_M / REACH_M).max(0.0), light)
        };
        for light in [0.0, 0.5, 1.0] {
            assert!(near(sand_at(0.0, light), 1.0), "on the line, {light}");
            assert!(near(sand_at(REACH_M, light), 0.0), "at its reach, {light}");
        }
        assert!(sand_at(0.6, 0.9) > sand_at(0.6, 0.1), "light rock first");

        for line in [
            "const SAND_REACH_M: f32 = 1.2;",
            "const SAND_ALPHA_M: f32 = 16.0;",
            "const PATCH_RAGGED: f32 = 0.9;",
            "const ROCK_GREY: f32 = 0.5;",
            "let nearness = 1.0 - (1.0 - in.color.a) * SAND_ALPHA_M / SAND_REACH_M;",
            "let light = clamp(2.0 * (rock_light - ROCK_GREY), -1.0, 1.0);",
            "return smoothstep(0.25, 0.75, nearness + light * PATCH_RAGGED * 0.5 * open);",
        ] {
            assert!(MAIN_PASS.contains(line), "{line}");
        }
    }

    fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
        let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    /// `shows` of gt_surface: how much of the band a pixel this wide still sees.
    fn band_seen(away: f32) -> f32 {
        1.0 - smoothstep(0.25, 0.5, away / 1.2)
    }

    /// `PixelSize` of city_border.wesl.
    struct PixelSize {
        away: f32,
        on_level: f32,
    }

    /// `pixel_at` of city_border.wesl for Bevy's lens of 45 degrees and 1440 lines. `ray` runs from
    /// the eye to the point.
    fn pixel_at(ray: Vec3) -> PixelSize {
        let clip_from_view = PerspectiveProjection::default().get_clip_from_view();
        let reach = ray.length();
        let away = 2.0 * reach / (clip_from_view.y_axis.y * 1440.0);
        PixelSize {
            away,
            on_level: away / (ray.y.abs() / reach).max(0.05),
        }
    }

    /// `floor_share` of city_border.wesl. `wave` and `wear` are its two noises, -1 to 1, and `away`
    /// the pixel's size by which the band fades.
    fn floor_share(distance: f32, wave: f32, wear: f32, away: f32) -> f32 {
        let plain = if distance > 0.0 { 1.0 } else { 0.0 };
        let seen = band_seen(away);
        if distance.abs() >= 0.75 || seen <= 0.0 {
            return plain;
        }
        let near = (0.5 + (distance + 0.225 * wave) / 1.2).clamp(0.0, 1.0);
        let worn = smoothstep(0.25, 0.75, near + wear * 0.45 * 4.0 * near * (1.0 - near));
        plain + (worn - plain) * seen
    }

    const CLOSE_BY: f32 = 0.005;
    const UNITS_PER_METRE: f32 = 3.0;
    const EYE_HEIGHT_M: f32 = 1.74;
    /// Both ends and the middle of either noise.
    const NOISES: [f32; 3] = [-1.0, 0.0, 1.0];

    fn every_noise() -> impl Iterator<Item = (f32, f32)> {
        NOISES
            .into_iter()
            .flat_map(|wave| NOISES.map(|wear| (wave, wear)))
    }

    /// The body of a function of city_border.wesl.
    fn body_of(function: &str) -> &'static str {
        let (_, from) = SOURCE.split_once(function).expect(function);
        from.split_once("\n}\n").expect("its end").0
    }

    #[test]
    fn the_mirror_of_the_floors_share_is_the_shaders() {
        for line in [
            "const BAND: f32 = 1.2;",
            "const WAVE: f32 = 0.225;",
            "const BAND_REACH: f32 = 0.75;",
            "const WEAR: f32 = 0.45;",
            "const WAVE_PERIOD: f32 = 2.4;",
            "const WEAR_PERIOD: f32 = 0.45;",
            "const WEAR_AT: vec2<f32> = vec2<f32>(31.7, 11.3);",
            "const LINE_OCTAVES: i32 = 3;",
            "const LINE_NOISE_SPAN: f32 = 0.35;",
            "const LEAST_UP: f32 = 0.05;",
            "return clamp(fbm(place, period, LINE_OCTAVES, pixel).x / LINE_NOISE_SPAN, -1.0, 1.0);",
        ] {
            assert!(SOURCE.contains(line), "{line}");
        }
        let sum = body_of("fn floor_share(");
        for line in [
            "let plain = select(0.0, 1.0, distance > 0.0);",
            "let seen = shows(BAND, pixel.away);",
            "if abs(distance) >= BAND_REACH || seen <= 0.0 {\n        return plain;",
            "let wave = WAVE * line_noise(place, WAVE_PERIOD, pixel.on_level);",
            "let near = clamp(0.5 + (distance + wave) / BAND, 0.0, 1.0);",
            "let wear = line_noise(place + WEAR_AT, WEAR_PERIOD, pixel.on_level);",
            "let worn = smoothstep(0.25, 0.75, near + wear * WEAR * 4.0 * near * (1.0 - near));",
            "return mix(plain, worn, seen);",
        ] {
            assert!(sum.contains(line), "{line}");
        }
        let size = body_of("fn pixel_at(");
        for line in [
            "let ray = world_position - view.world_position;",
            "let reach = length(ray);",
            "let away = 2.0 * reach / (view.clip_from_view[1][1] * view.viewport.w);",
            "return PixelSize(away, away / max(abs(ray.y) / reach, LEAST_UP));",
        ] {
            assert!(size.contains(line), "{line}");
        }
        let filter = gt_surface::SHADER_LIBRARY
            .into_iter()
            .find(|module| module.import.ends_with("filter"))
            .expect("the template's filters");
        assert!(
            filter
                .source
                .contains("return 1.0 - smoothstep(0.25, 0.5, w / period);")
        );
    }

    /// The numbers of the city's own drawing of the border: `border_share.py` with the worn line of
    /// `shared_wear.py`, at the four places it names.
    #[test]
    fn the_floors_share_is_the_one_the_border_was_approved_with() {
        for (wave, wear, shares) in [
            (0.3318, -0.1985, [0.0, 0.423, 1.0]),
            (0.4831, -0.0744, [0.0404, 0.6714, 1.0]),
            (-0.5641, 1.0, [0.1374, 1.0, 1.0]),
            (0.676, -0.5945, [0.0, 0.1594, 1.0]),
        ] {
            for (distance, expected) in [-0.3, 0.0, 0.3].into_iter().zip(shares) {
                let share = floor_share(distance, wave, wear, CLOSE_BY);
                assert!((share - expected).abs() < 1.0e-3, "{distance}: {share}");
            }
        }
    }

    #[test]
    fn past_the_bands_reach_each_side_is_whole_whatever_waves_and_wear_do_and_without_a_step() {
        assert!(near(floor_share(0.0, 0.0, 0.0, CLOSE_BY), 0.5));
        for (wave, wear) in every_noise() {
            for metres in [0.7499, 0.75, 2.0] {
                let [floor, rock] =
                    [metres, -metres].map(|at| floor_share(at, wave, wear, CLOSE_BY));
                assert!(near(floor, 1.0), "{metres}, {wave}, {wear}: {floor}");
                assert!(near(rock, 0.0), "{metres}, {wave}, {wear}: {rock}");
            }
        }
    }

    #[test]
    fn far_away_the_plain_line_is_left() {
        for (wave, wear) in every_noise() {
            // 20 and 25 real centimetres.
            for away in [0.6, 0.75] {
                for (distance, expected) in [(-0.1, 0.0), (0.0, 0.0), (0.1, 1.0)] {
                    assert_eq!(floor_share(distance, wave, wear, away), expected);
                }
            }
        }
        let halfway = floor_share(0.1, -1.0, 0.0, 0.45);
        let whole = floor_share(0.1, -1.0, 0.0, CLOSE_BY);
        assert!(near(halfway, 0.5 * (1.0 + whole)), "{halfway} of {whole}");
    }

    /// The numbers of `level_pixel.py`: how steeply the eye looks down, how many real metres off the
    /// point is, and the pixel's size square to the ray and on level ground.
    #[test]
    fn a_pixels_size_is_the_one_the_border_was_reckoned_with() {
        for (degrees, metres, away, on_level) in [
            (8.0_f32, 30.0, 0.051777, 0.372031),
            (15.0, 60.0, 0.103553, 0.4001),
            (30.0, 90.0, 0.15533, 0.31066),
            (80.0, 180.0, 0.31066, 0.315453),
        ] {
            let (down, along) = degrees.to_radians().sin_cos();
            let pixel = pixel_at(Vec3::new(0.0, -down, -along) * metres * UNITS_PER_METRE);
            assert!(near(pixel.away, away), "{degrees}: {}", pixel.away);
            assert!(
                near(pixel.on_level, on_level),
                "{degrees}: {}",
                pixel.on_level
            );
        }
        let level = pixel_at(Vec3::new(0.0, 0.0, -90.0));
        assert!(near(level.on_level, 20.0 * level.away), "it has an end");
    }

    #[test]
    fn a_person_on_foot_sees_the_whole_band_at_120_metres_and_the_plain_line_from_370() {
        let seen_from = |metres: f32| {
            let ray = Vec3::new(0.0, -EYE_HEIGHT_M, -metres) * UNITS_PER_METRE;
            band_seen(pixel_at(ray).away)
        };
        for metres in [30.0, 60.0, 120.0] {
            assert_eq!(seen_from(metres), 1.0, "{metres}");
        }
        assert!((seen_from(250.0) - 0.5921).abs() < 1.0e-3);
        for metres in [370.0, 1000.0] {
            assert_eq!(seen_from(metres), 0.0, "{metres}");
        }
    }

    /// Either would bring in the surface's tilt, and with it another share on each side of a line.
    #[test]
    fn no_surface_normal_and_no_derivative_goes_into_the_floors_share() {
        for function in ["fn pixel_at(", "fn line_noise(", "fn floor_share("] {
            let body = body_of(function);
            for word in ["normal", "authored", "dpd", "ddx", "ddy", "fwidth"] {
                assert!(!body.contains(word), "{function} has {word}");
            }
        }
        for line in [
            "let place = city_metres(world_position, stone).xz;",
            "let pixel = pixel_at(world_position.xyz);",
        ] {
            assert!(body_of("fn measured_amount(").contains(line), "{line}");
        }
        for pass in [SOURCE, MAIN_PASS] {
            let asks = "measured_amount(stone, in.world_position, authored, in.color.a, mark)";
            assert!(pass.contains(asks), "{asks}");
        }
    }

    #[test]
    fn steep_rock_takes_no_floor() {
        let taken = |up: f32| ((up - 0.15) / 0.35).clamp(0.0, 1.0);
        assert_eq!([0.0, 0.15].map(taken), [0.0; 2], "a wall");
        assert_eq!([0.5, 1.0].map(taken), [1.0; 2], "a slope one can walk");

        let amount = body_of("fn measured_amount(");
        let line = "return share * clamp((authored.y - 0.15) / 0.35, 0.0, 1.0);";
        assert!(amount.contains(line), "{line}");
    }

    #[test]
    fn the_floors_share_knows_no_colour_and_no_map() {
        let named = "fn floor_share(distance: f32, place: vec2<f32>, pixel: PixelSize) -> f32 {";
        assert!(SOURCE.contains(named), "{named}");
        for function in ["fn floor_share(", "fn line_noise("] {
            let body = body_of(function);
            for word in ["texture", "colour", "LUMINANCE", "light"] {
                assert!(!body.contains(word), "{function} has {word}");
            }
        }
    }

    /// `line_distance` of city_border.wesl on a mesh with a second texture coordinate.
    fn line_distance(side: Side, alpha: f32, mark: f32) -> f32 {
        if side.in_shader() == 3 {
            (alpha - 0.5) * 128.0
        } else {
            mark
        }
    }

    #[test]
    fn a_place_has_one_share_by_the_floors_alpha_and_by_the_dark_rocks_mark() {
        let distance_of = body_of("fn line_distance(");
        assert!(SOURCE.contains("const ALPHA_SPAN: f32 = 128.0;"));
        assert!(
            distance_of.contains(
                "if stone.side == MEETS_SIDE {\n        return (alpha - 0.5) * ALPHA_SPAN;"
            )
        );
        assert!(distance_of.contains("@if(VERTEX_UVS_B)\n    return mark;"));

        let floor = Side::Meets(Family::Rift);
        let pale_rock = Side::Meets(Family::Flags);
        let sands_alpha = 1.0;
        for beyond in [0.0, 0.1, 0.3, 0.7] {
            for (distance, (wave, wear)) in [beyond, -beyond]
                .into_iter()
                .flat_map(|at| every_noise().map(move |n| (at, n)))
            {
                let share = |side, alpha, mark| {
                    let distance = line_distance(side, alpha, mark);
                    floor_share(distance, wave, wear, CLOSE_BY)
                };
                let alpha = 0.5 + distance / 128.0;
                let by_floor = share(floor, alpha, -1.0);
                for (rock, alpha) in [
                    (pale_rock, alpha),
                    (Side::DarkRock(Family::Flags), 1.0),
                    (Side::SandyDarkRock(Family::Flags), sands_alpha),
                ] {
                    let by_rock = share(rock, alpha, distance);
                    assert!(
                        near(by_floor, by_rock),
                        "{rock:?} at {distance}: {by_floor} and {by_rock}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_straight_wall_crosses_the_blend_once_without_floor_noise() {
        let wall = body_of("fn sandstone_amount(");
        assert!(wall.contains("(alpha - 0.5) * ALPHA_SPAN"));
        assert!(wall.contains("1.0 - smoothstep(-0.25 * BAND, 0.25 * BAND, distance)"));
        for word in ["noise", "wear", "wave", "place", "pixel"] {
            assert!(!wall.contains(word), "unexpected {word} on a wall");
        }
        let amount = body_of("fn measured_amount(");
        let branch = "if stone.side == SANDSTONE_SIDE {\n        return sandstone_amount(alpha);";
        let (before_noise, _) = amount.split_once("floor_share(").expect("the floor case");
        assert!(before_noise.contains(branch));
        let mut previous = 1.0;
        for i in -75..=75 {
            let distance = i as f32 * 0.01;
            let t = (0.5 + distance / 0.6).clamp(0.0, 1.0);
            let rock = 1.0 - t * t * (3.0 - 2.0 * t);
            assert!(rock <= previous);
            previous = rock;
            if matches!(i, -75 | 0 | 75) {
                assert!(near(rock, 0.5 - distance / 1.5));
            }
        }
    }

    #[test]
    fn a_floor_lays_the_rock_by_what_the_share_leaves() {
        let amount = body_of("fn measured_amount(");
        let share = "let share = floor_share(line_distance(stone, alpha, mark), place, pixel);";
        assert!(amount.contains(share), "{share}");
        assert!(
            amount.contains("if stone.incoming_from_sides != 0u {\n        return 1.0 - share;")
        );
        for (name, side) in MEASURED {
            let is_floor = name.starts_with("Rock floor") || name.starts_with("Warm paving");
            let looks = side.neighbour().looks();
            assert_eq!(looks.from_three_sides, is_floor, "{name}");
        }
    }

    /// `rock_brightness` of city_border.wesl.
    fn rock_brightness(mark: f32) -> f32 {
        if mark < 0.0 { -mark } else { 1.0 }
    }

    #[test]
    fn a_floors_mark_scales_the_rocks_tint_and_none_is_the_rocks_mean() {
        assert_eq!(rock_brightness(-1.4), 1.4);
        assert_eq!(rock_brightness(-0.6), 0.6);
        assert_eq!(rock_brightness(0.0), 1.0);
        assert!(SOURCE.contains("return select(1.0, -mark, mark < 0.0);"));
        let laid = "BorderLayer(rock * stone.incoming_tint * rock_brightness(mark), amount)";
        assert!(MAIN_PASS.contains(laid), "{laid}");
    }

    /// Both numbers of the second coordinate are clamped to 0 and more before they are used, so the
    /// floor's (0, -ratio) and the dark rock's distance bring nothing with them.
    #[test]
    fn a_mark_of_nothing_or_less_brings_neither_moss_nor_earth_nor_the_rock_over_its_jumps() {
        for number in ["x", "y"] {
            let gone = format!(
                "let nearness = saturate(in.uv_b.{number});\n    if nearness <= 0.0 {{\n        \
                 return pbr_input;"
            );
            assert!(MAIN_PASS.contains(&gone), "{gone}");
        }
    }

    #[test]
    fn only_a_side_with_sand_runs_the_sand_and_the_floor_lies_over_it() {
        let sand_runs =
            "if stone.side == GREY_SIDE || stone.side == SANDY_DARK_SIDE {\n        let sides";
        assert!(MAIN_PASS.contains(sand_runs), "{sand_runs}");
        let runs = MAIN_PASS.matches("sand_over_grey(in, stone").count();
        assert_eq!(runs, 1, "the sand is laid in one place");
        let in_order = "    if stone.side == SANDY_DARK_SIDE {\n        \
                        pbr_input = laid_over(pbr_input, sand);\n    }\n    \
                        pbr_input = laid_over(pbr_input, over);";
        assert!(MAIN_PASS.contains(in_order), "{in_order}");
        // With no share of the floor what the sand left is drawn.
        let nothing = "if amount <= 0.0 {\n        return BorderLayer(vec3<f32>(0.0), 0.0);";
        assert!(MAIN_PASS.contains(nothing), "{nothing}");
        assert!(MAIN_PASS.contains("vec4<f32>(mix(colour, layer.colour, layer.amount), 1.0)"));
    }
}
