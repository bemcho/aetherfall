//! The soft, opaque border between rock and paving, and between grey rock and sand rock. A city
//! release marks the materials that meet at a seam and gives their meshes a vertex alpha: 1 on
//! paving and 0 on rock, and on the grey rock 1 where it meets the sand rock, falling by the
//! metre. A marked mesh wears `StoneMaterial` whether the weathering is on or off, with the other
//! side's colour map beside its own, and `city_border.wesl` and `city_stone.wesl` mix the two.
//!
//! A release without marks (R6 and before) loads and draws nothing more. A marked mesh that cannot
//! be blended (no vertex colour, no city root, or the city does not list the other map) keeps the
//! hard seam and says so once. Grey rock also needs its second texture coordinate: without it the
//! seam stays hard and nothing is said.

use std::path::Path;

use bevy::{
    asset::{AssetPath, RenderAssetUsages, uuid_handle},
    ecs::system::SystemParam,
    mesh::MeshVertexBufferLayoutRef,
    prelude::*,
    render::render_resource::RenderPipelineDescriptor,
    shader::{Shader, ShaderDefVal},
};

use super::{Laying, MAP_FOLDERS, MODEL_FOLDERS, family_laying, is_in};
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

/// Which side of a border a marked mesh is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    Paving,
    Rock,
    /// The grey rock, over which the sand rock runs out.
    GreyRock,
}

impl Side {
    /// The family of the other side's colour map.
    fn incoming_family(self) -> &'static str {
        match self {
            Self::Paving | Self::GreyRock => "bank-rock",
            Self::Rock => "flags",
        }
    }

    /// The number `city_border.wesl` knows the side by.
    pub(super) fn in_shader(self) -> u32 {
        match self {
            Self::Paving => 0,
            Self::Rock => 1,
            Self::GreyRock => 2,
        }
    }

    /// How the other side's map is laid, which its weathering goes by.
    pub(super) fn incoming_laying(self) -> Laying {
        family_laying(self.incoming_family()).unwrap_or(Laying::Unbroken)
    }
}

/// The marked materials: the model's file name, the material's exact name in it, and its side.
const MARKS: [(&str, &str, Side); 4] = [
    ("island.glb", "Warm paving | bank", Side::Paving),
    (
        "street-slopes-and-retaining-edges.glb",
        "Warm paving | bank",
        Side::Paving,
    ),
    ("island.glb", "Sunwarmed rift | bank", Side::Rock),
    ("island.glb", "Basalt | sand", Side::GreyRock),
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

/// Where the other side's map is: beside the material's own shared maps, with their extension.
fn incoming_path(material: &StandardMaterial, side: Side) -> Option<AssetPath<'static>> {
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
    let file = format!("{CITY_MAPS}/{}-colour.{extension}", side.incoming_family());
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
    /// without its one root or without the other map in its list.
    pub(super) fn of(
        &self,
        source: &Handle<StandardMaterial>,
        material: &StandardMaterial,
        name: Option<&str>,
    ) -> Option<Border> {
        let model = source.path()?;
        let side = mark_of(model, name?)?;
        let Ok(root) = self.roots.single() else {
            warn_once!("City border: the city has no one root, the seam of {model} stays hard");
            return None;
        };
        let city_root = root.translation;
        let incoming =
            incoming_path(material, side).and_then(|path| self.city.as_ref()?.shared_map(&path));
        if incoming.is_none() {
            warn_once!(
                "City border: the city lists no {}-colour map for {model}, its seam stays hard",
                side.incoming_family()
            );
        }
        Some(Border {
            seam: Seam { side, city_root },
            incoming: incoming?,
        })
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

/// The maps that the city's stone adds to the materials made so far, the other side's of a border,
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
    use bevy::{
        asset::{RenderAssetUsages, uuid::Uuid},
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
        ShaderReport, ShaderWatch, Stone, StoneMaterial, StoneShader, blocks, border_pending,
    };
    use super::*;
    use crate::tests::Scratch;

    const ISLAND: &str = "city://modules/detail/island.glb";
    const SLOPES: &str = "city://modules/distance/street-slopes-and-retaining-edges.glb";
    const PAVING: &str = "Warm paving | bank";
    const RIFT: &str = "Sunwarmed rift | bank";
    const GREY: &str = "Basalt | sand";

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

    /// The stone pieces with a city that lists the maps both sides need.
    fn city_app(args: &[&str]) -> App {
        let mut app = stone_app(args);
        city_holding(
            &mut app,
            &[
                "city://modules/maps/bank-rock-colour.png",
                "city://modules/maps/flags-colour.png",
            ],
        );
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
    fn the_other_map_lies_beside_the_materials_own_with_their_extension() {
        let app = stone_app(&[]);
        let shared = |map: &str| Some(image(&app, map));
        let other = |material: &StandardMaterial, side| {
            incoming_path(material, side).map(|path| path.to_string())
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
        assert_eq!(other(&StandardMaterial::default(), Side::Paving), None);
    }

    #[test]
    fn the_other_sides_blocks_are_its_maps() {
        assert_eq!(Side::Paving.incoming_laying(), Laying::Unbroken);
        assert_eq!(Side::Rock.incoming_laying(), blocks(7, 8));
        assert_eq!(Side::GreyRock.incoming_laying(), Laying::Unbroken);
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
        let mut app = city_app(&[]);
        app.insert_resource(StoneShader(Handle::default()));
        let colour = "city://modules/maps/flags-colour.png";
        let unmarked = material_of(&mut app, ISLAND, 0, colour);
        named(&mut app, &unmarked, "Warm paving");
        app.update();
        assert!(
            !border_pending(app.world()),
            "an unmarked one is not waited for"
        );

        let (paved, _) = paving(&mut app);
        app.update();
        assert!(border_pending(app.world()), "while the shader loads");

        app.world_mut().remove_resource::<StoneShader>();
        app.update();
        assert!(stone_of(&app, paved).is_some());
        assert!(!border_pending(app.world()));
    }

    #[test]
    fn a_broken_shader_ends_the_wait_for_the_marked_meshes() {
        let mut app = city_app(&[]);
        app.insert_resource(StoneShader(Handle::default()));
        paving(&mut app);
        app.update();
        assert!(border_pending(app.world()));

        app.world()
            .resource::<ShaderWatch<Stone>>()
            .publish(ShaderReport::Failed("boom".into()));
        app.update();

        assert!(!border_pending(app.world()));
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

    #[test]
    fn a_marked_mesh_whose_other_map_is_not_listed_keeps_the_hard_seam_with_one_warning() {
        let scratch = Scratch::new("city-border-missing-map");
        let mut app = stone_app(&[]);
        log_on_this_thread(&mut app);
        city_holding(&mut app, &["city://modules/maps/flags-colour.png"]);
        let (first, source) = paving(&mut app);
        let second = named(&mut app, &source, PAVING);

        let log = logged_by(&scratch, || {
            app.update();
            app.update();
        });

        for mesh in [first, second] {
            assert_eq!(plain_of(&app, mesh), Some(source.id()));
        }
        assert_eq!(noted(&app), 0);
        assert_eq!(log.matches("City border:").count(), 1, "{log}");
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
        ] {
            let line = format!("const {name}: u32 = {}u;", side.in_shader());
            assert!(SOURCE.contains(&line), "{line}");
        }
    }

    #[test]
    fn the_grey_rock_beside_the_sand_takes_the_sands_map_and_the_other_grey_rock_stays_plain() {
        let mut app = city_app(&[]);
        let colour = "city://modules/maps/rift-colour.png";
        let source = material_of(&mut app, ISLAND, 3, colour);
        let beside = named(&mut app, &source, GREY);
        let elsewhere = named(&mut app, &source, "Basalt");

        app.update();

        assert_eq!(
            incoming_of(&app, beside),
            "city://modules/maps/bank-rock-colour.png"
        );
        assert_eq!(plain_of(&app, elsewhere), Some(source.id()));
        assert_eq!(wearing_border(&mut app), 1);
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
        let main = include_str!("../../../../../../assets/shaders/city_stone.wesl");
        for line in [
            "let face = face_normal(authored, pbr_input.flags, pbr_input.material.flags, is_front);",
            "let rock = border_rock(instance, stone, metres, ddx, ddy, authored);",
            "let amount = border_amount(stone, rock, authored, in.color.a);",
            "let rock_left = relief_left(stone, over.amount);",
            "pbr_input.N = normalize(mix(face, pbr_input.N, rock_left));",
            "pbr_input.N = normalize(mix(plain.N, pbr_input.N, rock_left));",
        ] {
            assert!(main.contains(line), "{line}");
        }
        for line in [
            "let face = face_normal(authored, mesh[in.instance_index].flags, flags, is_front);",
            "let rock = border_rock(in.instance_index, stone, metres, ddx, ddy, authored);",
            "let amount = border_amount(stone, rock, authored, in.color.a);",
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
        let main = include_str!("../../../../../../assets/shaders/city_stone.wesl");
        for line in [
            "let both = 0.5 * (map_light(pbr_input, in) + dot(rock.colour, LUMINANCE));",
            "let share = patch_share(nearness, both);",
            "/ max(dot(tint, LUMINANCE), 1.0e-4);",
        ] {
            assert!(main.contains(line), "{line}");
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

        let main = include_str!("../../../../../../assets/shaders/city_stone.wesl");
        for line in [
            "const SAND_REACH_M: f32 = 1.2;",
            "const SAND_ALPHA_M: f32 = 16.0;",
            "const PATCH_RAGGED: f32 = 0.9;",
            "const ROCK_GREY: f32 = 0.5;",
            "let nearness = 1.0 - (1.0 - in.color.a) * SAND_ALPHA_M / SAND_REACH_M;",
            "let light = clamp(2.0 * (rock_light - ROCK_GREY), -1.0, 1.0);",
            "return smoothstep(0.25, 0.75, nearness + light * PATCH_RAGGED * 0.5 * open);",
        ] {
            assert!(main.contains(line), "{line}");
        }
    }
}
