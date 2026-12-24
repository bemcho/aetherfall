//! The fine grain of the city's stone from close by: the slopes, pores, spots and roughness of
//! rock (`near_stone.wesl`). It is laid over the finished stone by the world's position, so
//! it needs no map of its own for each stone.
//!
//! There are two grains: a rough one on what is walked on, and a subtle one on everything built
//! ([`Grain`]). A release with one of them only wears it on both. The engine halls and the compass
//! keep their old stone, without any.
//!
//! The two maps of a grain come with the city's release. They go into two texture slots of the
//! standard material that no stone of the city fills, so the grain adds no binding; a stone that has
//! a map of its own there keeps it and gets no grain.
//!
//! **Off** with its own row on the Game tab ([`StoneGrain`]), and without the weathered stone. A
//! release that lists no such maps is drawn as without this module and says so once.

use std::fmt;

use bevy::{
    asset::{AssetPath, uuid_handle},
    ecs::system::SystemParam,
    prelude::*,
    render::render_resource::RenderPipelineDescriptor,
    shader::Shader,
};
use gt_settings::{
    GameChoice, GameRow, GameRows, RowCondition, RowConditions, RowId, Settings, SettingsSystems,
};
use gt_surface::SurfaceDetail;

use super::{
    near::Band,
    setting::{CITY_STONE_SETTING, CityStone},
};
use crate::home::{
    art::city::{self, NewCity},
    game_tab::GameTabRow,
    text::HomeText,
};

/// The shader module of the grain, compiled into the game: `city_stone.wesl` imports it.
pub(super) const SHADER: Handle<Shader> = uuid_handle!("3b8e52c7-6a1d-4c0e-9f64-d27a90e1b5c3");
/// The import the stone's shader names it by.
#[cfg(test)]
pub(super) const IMPORT: &str = "aetherfall::near_stone";
const SHADER_PATH: &str = "embedded://aetherfall/near_stone.wesl";
pub(super) const SOURCE: &str = include_str!("../../../../../../assets/shaders/near_stone.wesl");

/// Set for a stone that wears the grain.
pub(super) const GRAIN_DEF: &str = "STONE_GRAIN";

/// The stone families that are walked on: the paving, and the bare rock between the alleys.
const FLOOR_FAMILIES: [&str; 2] = ["flags", "rock-floor"];
/// The stone families of the two engine halls, which nothing else wears.
const HALL_FAMILIES: [&str; 2] = ["hall-stone", "hall-slate"];
/// The compass's stone, which has a map of its own, by its names in both tiers.
const COMPASS: [&str; 2] = ["Limestone", "Limestone.001"];
/// How the names of the great stairs' materials begin. Their steps wear the maps of walls.
const STAIRS: &str = "Stairs |";

/// How near a camera has to be for a mesh to wear a material with the grain. From the shader's
/// `COARSE_FAR_M` on the grain is nothing, so a mesh that changes past it changes nothing in the
/// picture; but Bevy would go on reading the map in the occlusion slot for every pixel.
pub(super) const SEEN_WITHIN: Band = Band {
    near_m: 50.0,
    far_m: 55.0,
};

/// Which grain a stone wears.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Grain {
    /// Rough, so that nobody slips: squares, alleys and stairs.
    Floor,
    /// Subtle: walls, copings, columns and bare rock.
    Building,
}

impl Grain {
    const ALL: [Self; 2] = [Self::Floor, Self::Building];

    /// The grain of a stone with the shared maps of `family`, or with a map of its own, whose
    /// material is called `name`. The old stone has none.
    pub(super) fn of_stone(family: Option<&str>, name: Option<&str>) -> Option<Self> {
        let (is_old, is_floor) = match family {
            Some(family) => (
                HALL_FAMILIES.contains(&family),
                FLOOR_FAMILIES.contains(&family),
            ),
            None => (name.is_some_and(|name| COMPASS.contains(&name)), false),
        };
        if is_old {
            return None;
        }
        let is_stairs = name.is_some_and(|name| name.starts_with(STAIRS));
        Some(if is_floor || is_stairs {
            Self::Floor
        } else {
            Self::Building
        })
    }

    fn other(self) -> Self {
        match self {
            Self::Floor => Self::Building,
            Self::Building => Self::Floor,
        }
    }

    /// The slopes and the height, bright high, with red 1 everywhere.
    fn relief(self) -> &'static str {
        match self {
            Self::Floor => "modules/maps/floor-stone-relief.ktx2",
            Self::Building => "modules/maps/near-stone-relief.ktx2",
        }
    }

    /// Grey, warmth, roughness and openness, each around 0.5.
    fn surface(self) -> &'static str {
        match self {
            Self::Floor => "modules/maps/floor-stone-surface.ktx2",
            Self::Building => "modules/maps/near-stone-surface.ktx2",
        }
    }
}

/// The two maps of a grain, which all its stones share.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct GrainMaps {
    relief: Handle<Image>,
    surface: Handle<Image>,
}

impl GrainMaps {
    /// The maps of `grain` in a release, from `shared_map`, which knows its maps by their path. A
    /// release without both of them gives those of the other grain.
    fn of_release(
        grain: Grain,
        shared_map: impl Fn(&str) -> Option<Handle<Image>>,
    ) -> Option<Self> {
        let maps_of = |grain: Grain| {
            Some(Self {
                relief: shared_map(grain.relief())?,
                surface: shared_map(grain.surface())?,
            })
        };
        maps_of(grain).or_else(|| maps_of(grain.other()))
    }

    fn of_city(grain: Grain, city: &NewCity) -> Option<Self> {
        Self::of_release(grain, |path| city.shared_map(&in_the_city(path)))
    }

    /// Bevy reads the occlusion slot itself and finds 1. It would march through the depth slot, so
    /// that march is turned off.
    pub(super) fn lay_on(&self, stone: &mut StandardMaterial) {
        stone.occlusion_texture = Some(self.relief.clone());
        stone.depth_map = Some(self.surface.clone());
        stone.max_parallax_layer_count = 0.0;
    }

    pub(super) fn both(&self) -> [&Handle<Image>; 2] {
        [&self.relief, &self.surface]
    }
}

/// Empties the two slots of a stone that the grain can lie on.
pub(super) fn lift_off(stone: &mut StandardMaterial) {
    stone.occlusion_texture = None;
    stone.depth_map = None;
}

/// The grain's maps among the city's checked ones.
#[derive(SystemParam)]
pub(super) struct Grains<'w, 's> {
    city: Option<Res<'w, NewCity>>,
    has_told_what_is_missing: Local<'s, bool>,
}

impl Grains<'_, '_> {
    /// What `grain` can be drawn by on `material`: both its slots have to be free. What the
    /// city's list lacks is told once.
    pub(super) fn of(&mut self, material: &StandardMaterial, grain: Grain) -> Option<GrainMaps> {
        if material.occlusion_texture.is_some() || material.depth_map.is_some() {
            return None;
        }
        let city = self.city.as_ref()?;
        if !std::mem::replace(&mut *self.has_told_what_is_missing, true) {
            tell_what_is_missing(city);
        }
        GrainMaps::of_city(grain, city)
    }
}

/// A city with one grain is whole. One without any is an older one, one with half a pair is broken.
fn tell_what_is_missing(city: &NewCity) {
    let lists = |path: &str| city.shared_map(&in_the_city(path)).is_some();
    let listed = Grain::ALL.map(|grain| (grain, lists(grain.relief()), lists(grain.surface())));
    for (grain, has_relief, has_surface) in listed {
        if has_relief != has_surface {
            warn!("City grain: the city lists only one of the two maps of {grain:?}");
        }
    }
    if !listed.iter().any(|&(_, relief, surface)| relief && surface) {
        info!("City grain: the city lists no maps for it, its stone stays plain up close");
    }
}

/// Whether `city` lists the maps of a grain, which all stone but that of the halls and the compass wears then.
pub(super) fn is_listed(city: &NewCity) -> bool {
    GrainMaps::of_city(Grain::Building, city).is_some()
}

fn in_the_city(path: &str) -> AssetPath<'static> {
    AssetPath::from(path.to_owned()).with_source(city::SOURCE)
}

/// Draws the grain in a stone's pipeline.
pub(super) fn specialize(descriptor: &mut RenderPipelineDescriptor) {
    if let Some(fragment) = descriptor.fragment.as_mut() {
        fragment.shader_defs.push(GRAIN_DEF.into());
    }
}

/// Registers the shader module, whether or not any stone wears the grain.
pub(super) fn add_shader(shaders: &mut Assets<Shader>) {
    shaders
        .insert(SHADER.id(), Shader::from_wesl(SOURCE, SHADER_PATH))
        .expect("a fixed id takes any asset");
}

// ---- The row ---------------------------------------------------------------------------------

/// The choice's key: `game.gfx_stone_grain` in the settings file.
const STONE_GRAIN_SETTING: &str = "gfx_stone_grain";

/// The Game tab's "Fine stone grain" row, as the player chose.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum StoneGrain {
    #[default]
    On,
    Off,
}

/// A stored `game.gfx_stone_grain` value that is neither `on` nor `off`.
#[derive(Debug, PartialEq, Eq)]
struct UnknownStoneGrain(String);

impl fmt::Display for UnknownStoneGrain {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(
            formatter,
            "the Fine stone grain value {:?} is not on or off",
            self.0
        )
    }
}

impl std::error::Error for UnknownStoneGrain {}

impl StoneGrain {
    const ALL: [Self; 2] = [Self::On, Self::Off];

    /// Whether any grain is drawn: the player wants it and the stone is on.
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
    fn from_stored(value: Option<&str>) -> Result<Self, UnknownStoneGrain> {
        let Some(value) = value else {
            return Ok(Self::default());
        };
        Self::ALL
            .into_iter()
            .find(|setting| setting.stored() == value)
            .ok_or_else(|| UnknownStoneGrain(value.to_owned()))
    }
}

/// Adds the setting and its row. The stored choice is read in the first frame before any stone
/// material is made, and again in the frame Settings' Apply stores one.
pub(super) fn add(app: &mut App) {
    app.init_resource::<StoneGrain>()
        .add_systems(
            PreUpdate,
            read_the_setting
                .after(SettingsSystems::Apply)
                .run_if(resource_exists_and_changed::<Settings>),
        )
        .add_systems(
            Startup,
            register_the_row
                .in_set(GameTabRow::StoneGrain)
                .run_if(resource_exists::<GameRows>)
                .run_if(resource_exists::<HomeText>),
        );
}

/// Keeps [`StoneGrain`] at the stored choice. An unknown value counts as the default and is warned
/// of once.
fn read_the_setting(
    settings: Res<Settings>,
    mut grain: ResMut<StoneGrain>,
    mut has_warned: Local<bool>,
) {
    let stored = settings.game_value(STONE_GRAIN_SETTING);
    let chosen = StoneGrain::from_stored(stored).unwrap_or_else(|unknown| {
        let default = StoneGrain::default();
        if !std::mem::replace(&mut *has_warned, true) {
            warn!("{unknown}; it counts as {}", default.stored());
        }
        default
    });
    grain.set_if_neq(chosen);
}

fn register_the_row(
    text: Res<HomeText>,
    mut rows: ResMut<GameRows>,
    mut conditions: ResMut<RowConditions>,
) {
    rows.register_game_row(stone_grain_row(&text))
        .and_then(|()| conditions.enable_when(STONE_GRAIN_SETTING, needs_the_stone(&text)))
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
}

fn stone_grain_row(text: &HomeText) -> GameRow {
    let choice = |setting: StoneGrain| GameChoice {
        value: setting.stored().to_owned(),
        label: text
            .line(&format!("stone_grain.{}", setting.stored()))
            .to_owned(),
    };
    GameRow {
        key: STONE_GRAIN_SETTING.to_owned(),
        label: text.line("stone_grain.label").to_owned(),
        choices: StoneGrain::ALL.map(choice).to_vec(),
        default: StoneGrain::default().stored().to_owned(),
    }
}

/// Not a `RowNeed`, which knows one value only: the grain is drawn under each strength of the
/// stone.
fn needs_the_stone(text: &HomeText) -> RowCondition {
    RowCondition {
        row: RowId::GameRow(CITY_STONE_SETTING.to_owned()),
        values: CityStone::values_with_stone(),
        reason: text.line("stone_grain.needs_stone").to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use bevy::{
        asset::RenderAssetUsages,
        mesh::{MeshVertexBufferLayouts, PrimitiveTopology},
        render::render_resource::FragmentState,
        shader::ShaderImport,
    };
    use gt_settings::SetGameValue;

    use super::super::super::is_watched;
    use super::super::tests::{
        log_on_this_thread, logged_by, mesh, named_mesh, source, stone_app, switch, weathered,
    };
    use super::super::{Stone, StoneKey, add_compiled_in_shaders};
    use super::*;
    use crate::{
        home::{
            game_tab::fixtures::open_the_tab_with,
            live_home_app,
            row_conditions::fixtures::{choice_value, row_holding, row_is_grey, row_shows},
            tests::add_headless_visibility,
        },
        tests::{Scratch, launch_app_with},
    };

    const LABEL: &str = "Fine stone grain";
    const ALL_MAPS: [&str; 4] = [
        "modules/maps/near-stone-relief.ktx2",
        "modules/maps/near-stone-surface.ktx2",
        "modules/maps/floor-stone-relief.ktx2",
        "modules/maps/floor-stone-surface.ktx2",
    ];
    /// A stand-in for each of [`ALL_MAPS`].
    const STAND_INS: [Handle<Image>; 4] = [
        uuid_handle!("7c1d3c52-93a8-4a9e-8b1e-54f0b7d2c6a9"),
        uuid_handle!("1f0a6a5e-6d0b-4c12-8d27-0c4b9a1e7f31"),
        uuid_handle!("c4e0b9d6-2f57-4d83-a1c9-7be35a08f642"),
        uuid_handle!("5a92e7f1-0d3c-46b8-b75e-e1d4c82a9f07"),
    ];

    /// The number the shader calls `name`.
    fn shader_number(name: &str) -> f32 {
        SOURCE
            .lines()
            .find_map(|line| {
                line.strip_prefix(&format!("const {name}: f32 = "))?
                    .strip_suffix(';')
            })
            .and_then(|number| number.parse().ok())
            .unwrap_or_else(|| panic!("{name} in the shader"))
    }

    #[test]
    fn a_mesh_drops_the_grain_only_where_the_shader_draws_none() {
        assert!(SEEN_WITHIN.near_m > shader_number("COARSE_FAR_M") + 3.0);
    }

    /// The shader divides by the weights that are left.
    #[test]
    fn every_point_of_the_stone_keeps_a_face_and_a_place_of_the_grain() {
        assert!(shader_number("LEAST_FACE_WEIGHT") < 1.0 / 3.0 - 0.05);
        assert!(shader_number("LEAST_PLACE_WEIGHT") < 1.0 / 4.0 - 0.05);
    }

    #[test]
    fn a_release_has_a_grain_only_with_both_its_maps_and_lends_it_to_the_other() {
        use Grain::{Building, Floor};
        let stand_in = |path: &str| {
            let place = ALL_MAPS.iter().position(|map| *map == path);
            STAND_INS[place.expect("a map of a grain")].clone()
        };
        let maps_of = |grain: Grain, listed: &[&str]| {
            GrainMaps::of_release(grain, |path| listed.contains(&path).then(|| stand_in(path)))
        };
        let whole = |grain: Grain| {
            Some(GrainMaps {
                relief: stand_in(grain.relief()),
                surface: stand_in(grain.surface()),
            })
        };

        for grain in [Floor, Building] {
            assert_eq!(maps_of(grain, &[]), None);
            assert_eq!(maps_of(grain, &[grain.relief()]), None);
            assert_eq!(maps_of(grain, &[grain.surface()]), None);
            let mixed = [grain.relief(), grain.other().surface()];
            assert_eq!(maps_of(grain, &mixed), None, "halves of two grains");
            for listed in [grain, grain.other()] {
                let maps = [listed.relief(), listed.surface()];
                assert_eq!(maps_of(grain, &maps), whole(listed), "{grain:?}");
            }
            assert_eq!(maps_of(grain, &ALL_MAPS), whole(grain), "its own first");
        }
    }

    #[test]
    fn what_is_walked_on_is_floor_the_old_stone_has_no_grain_and_the_rest_is_building() {
        let table = [
            (Some("flags"), Some("Houses | Paving"), Grain::Floor),
            (Some("flags"), None, Grain::Floor),
            (
                Some("ashlar"),
                Some("Stairs | Travertine.001"),
                Grain::Floor,
            ),
            (Some("coping"), Some("Stairs | Lime"), Grain::Floor),
            (Some("coping"), Some("Houses | Lime"), Grain::Building),
            (Some("ashlar"), Some("Retaining stone"), Grain::Building),
            (Some("bank-rock"), None, Grain::Building),
            (None, Some("RC17 | stone"), Grain::Building),
            (Some("rock-floor"), None, Grain::Floor),
            (Some("house-rift"), None, Grain::Building),
            (Some("coping"), Some("Limestone"), Grain::Building),
            (Some("coping"), Some("Works | Stone"), Grain::Building),
        ];
        for (family, name, expected) in table {
            assert_eq!(
                Grain::of_stone(family, name),
                Some(expected),
                "{family:?} {name:?}"
            );
        }
        for (family, name) in [
            (Some("hall-stone"), Some("Works | Stone")),
            (Some("hall-slate"), Some("Works | Step")),
            (None, Some("Limestone")),
            (None, Some("Limestone.001")),
        ] {
            assert_eq!(Grain::of_stone(family, name), None, "{family:?} {name:?}");
        }
    }

    fn load(app: &App, map: &AssetPath<'static>) -> Handle<Image> {
        app.world().resource::<AssetServer>().load(map.clone())
    }

    /// A city that shows and lists `maps` among its shared ones.
    fn list_maps(app: &mut App, maps: &[&str]) {
        let maps = maps
            .iter()
            .map(|map| load(app, &in_the_city(map)))
            .collect();
        app.insert_resource(NewCity::holding(maps));
    }

    /// The stone pieces, the stone off, with a city that lists the maps of both grains.
    fn city_app() -> App {
        let mut app = stone_app(&[]);
        list_maps(&mut app, &ALL_MAPS);
        app
    }

    /// A mesh that wears the shared maps of `family`.
    fn wall(app: &mut App, family: &str) -> Entity {
        let material = source(app, &format!("city://modules/maps/{family}-colour.ktx2"));
        mesh(app, &material)
    }

    /// The maps in the grain's two slots.
    fn slots_of(app: &App, mesh: Entity) -> [Option<String>; 2] {
        let stone = &weathered(app, mesh).base;
        [&stone.occlusion_texture, &stone.depth_map].map(|slot| {
            let path = slot.as_ref().and_then(Handle::path);
            path.map(ToString::to_string)
        })
    }

    fn is_grained(app: &App, mesh: Entity) -> bool {
        StoneKey::from(&weathered(app, mesh).extension).grained
    }

    fn assert_grained(app: &App, mesh: Entity, grain: Grain, why: &str) {
        let maps = [grain.relief(), grain.surface()].map(|map| Some(in_the_city(map).to_string()));
        assert_eq!(slots_of(app, mesh), maps, "{why}");
        let layers = weathered(app, mesh).base.max_parallax_layer_count;
        assert_eq!(layers, 0.0, "{why}: Bevy would march through the slot");
        assert!(is_grained(app, mesh), "{why}");
    }

    fn assert_plain(app: &App, mesh: Entity, why: &str) {
        assert_eq!(slots_of(app, mesh), [None, None], "{why}");
        assert!(!is_grained(app, mesh), "{why}");
    }

    #[test]
    fn laid_stone_and_bare_rock_have_the_grain_and_the_row_switches_it() {
        let mut app = city_app();
        let stones = [("flags", Grain::Floor), ("bank-rock", Grain::Building)]
            .map(|(family, worn)| (wall(&mut app, family), worn));
        switch(&mut app, SurfaceDetail::Procedural);

        for grain in [StoneGrain::On, StoneGrain::Off, StoneGrain::On] {
            app.insert_resource(grain);
            app.update();
            for (stone, worn) in stones {
                match grain {
                    StoneGrain::On => assert_grained(&app, stone, worn, "on"),
                    StoneGrain::Off => assert_plain(&app, stone, "off"),
                }
            }
        }
    }

    #[test]
    fn a_mesh_that_arrives_later_is_drawn_as_the_row_stands() {
        let mut app = city_app();
        switch(&mut app, SurfaceDetail::Procedural);

        for grain in [StoneGrain::Off, StoneGrain::On] {
            app.insert_resource(grain);
            app.update();
            let late = wall(&mut app, "flags");
            app.update();
            match grain {
                StoneGrain::On => assert_grained(&app, late, Grain::Floor, "on"),
                StoneGrain::Off => assert_plain(&app, late, "off"),
            }
        }
    }

    #[test]
    fn a_grained_stones_pipeline_is_told_to_draw_the_grain_and_no_others_is() {
        let mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0_f32; 3]; 3]);
        let layout = mesh.get_mesh_vertex_buffer_layout(&mut MeshVertexBufferLayouts::default());

        for grained in [true, false] {
            let mut descriptor = RenderPipelineDescriptor {
                fragment: Some(FragmentState::default()),
                ..default()
            };
            let key = StoneKey {
                surface: SurfaceDetail::Procedural.into(),
                bordered: false,
                joint_sheet: None,
                grained,
            };
            key.define(&mut descriptor, &layout);
            let defines = descriptor.fragment.expect("kept").shader_defs;
            assert_eq!(defines.contains(&GRAIN_DEF.into()), grained);
        }
    }

    #[test]
    fn the_grains_maps_are_among_those_a_mesh_waits_for_while_it_is_drawn() {
        let mut app = city_app();
        let wall = wall(&mut app, "basalt");
        switch(&mut app, SurfaceDetail::Procedural);

        for (grain, count) in [(StoneGrain::On, 2), (StoneGrain::Off, 0)] {
            app.insert_resource(grain);
            app.update();
            let further = weathered(&app, wall).extension.further_maps();
            assert_eq!(further.count(), count, "{grain:?}");
        }
    }

    #[test]
    fn a_stone_with_a_map_of_its_own_in_either_slot_keeps_it() {
        let own = AssetPath::from("city://modules/maps/own.ktx2");
        for taken in [0, 1] {
            let mut app = city_app();
            let map = Some(load(&app, &own));
            let material = source(&mut app, "city://modules/maps/ashlar-colour.ktx2");
            let mut materials = app.world_mut().resource_mut::<Assets<StandardMaterial>>();
            let mut stone = materials.get_mut(&material).expect("the source");
            match taken {
                0 => stone.occlusion_texture = map,
                _ => stone.depth_map = map,
            }
            drop(stone);
            let wall = mesh(&mut app, &material);
            switch(&mut app, SurfaceDetail::Procedural);

            for grain in [StoneGrain::On, StoneGrain::Off] {
                app.insert_resource(grain);
                app.update();
                let mut expected = [None, None];
                expected[taken] = Some(own.to_string());
                assert_eq!(slots_of(&app, wall), expected, "{grain:?}");
                assert!(!is_grained(&app, wall), "{grain:?}");
            }
        }
    }

    #[test]
    fn the_great_stairs_wear_the_floors_grain_beside_a_wall_of_the_same_maps() {
        let mut app = city_app();
        let steps = source(&mut app, "city://modules/maps/coping-colour.ktx2");
        let stairs = named_mesh(&mut app, &steps, "Stairs | Lime");
        let wall = wall(&mut app, "coping");

        switch(&mut app, SurfaceDetail::Procedural);

        assert_grained(&app, stairs, Grain::Floor, "the stairs");
        assert_grained(&app, wall, Grain::Building, "the wall");
    }

    #[test]
    fn an_engine_hall_keeps_its_old_stone_in_a_city_with_both_grains() {
        let mut app = city_app();
        let hall = wall(&mut app, "hall-stone");

        switch(&mut app, SurfaceDetail::Procedural);

        assert_plain(&app, hall, "the old stone");
    }

    #[test]
    fn a_city_with_one_grain_wears_it_on_every_stone() {
        let scratch = Scratch::new("city-grain-one-listed");
        for listed in [Grain::Building, Grain::Floor] {
            let mut app = stone_app(&[]);
            log_on_this_thread(&mut app);
            list_maps(&mut app, &[listed.relief(), listed.surface()]);
            let stones = ["flags", "ashlar"].map(|family| wall(&mut app, family));

            let log = logged_by(&scratch, || switch(&mut app, SurfaceDetail::Procedural));

            for stone in stones {
                assert_grained(&app, stone, listed, "the only one");
            }
            assert_eq!(log.matches("City grain:").count(), 0, "{log}");
        }
    }

    #[test]
    fn a_city_with_half_a_grain_warns_once_and_wears_the_whole_one() {
        let scratch = Scratch::new("city-grain-half-listed");
        let mut app = stone_app(&[]);
        log_on_this_thread(&mut app);
        let whole = Grain::Building;
        list_maps(
            &mut app,
            &[whole.relief(), whole.surface(), Grain::Floor.relief()],
        );
        let stones = ["flags", "ashlar"].map(|family| wall(&mut app, family));

        let log = logged_by(&scratch, || switch(&mut app, SurfaceDetail::Procedural));

        for stone in stones {
            assert_grained(&app, stone, whole, "the whole one");
        }
        let told = "only one of the two maps of Floor";
        assert_eq!(log.matches(told).count(), 1, "{log}");
        assert_eq!(log.matches("City grain:").count(), 1, "{log}");
    }

    #[test]
    fn a_city_without_the_maps_keeps_its_stone_and_says_so_once() {
        let scratch = Scratch::new("city-grain-none-listed");
        let mut app = stone_app(&[]);
        log_on_this_thread(&mut app);
        list_maps(&mut app, &[]);
        let walls = ["flags", "basalt"].map(|family| wall(&mut app, family));

        let log = logged_by(&scratch, || switch(&mut app, SurfaceDetail::Procedural));

        for wall in walls {
            assert_plain(&app, wall, "no maps");
        }
        assert_eq!(log.matches("City grain:").count(), 1, "{log}");
    }

    #[test]
    fn the_shader_is_registered_under_the_import_and_watched() {
        let mut shaders = Assets::<Shader>::default();
        add_compiled_in_shaders(&mut shaders);

        let shader = shaders.get(&SHADER).expect("the grain's shader");
        assert_eq!(shader.import_path, ShaderImport::Custom(IMPORT.into()));
        assert!(is_watched::<Stone>(&SHADER));
    }

    #[test]
    fn the_grain_is_on_unless_the_file_says_off() {
        let table = [
            (None, Ok(StoneGrain::On)),
            (Some("on"), Ok(StoneGrain::On)),
            (Some("off"), Ok(StoneGrain::Off)),
            (Some("no"), Err(UnknownStoneGrain("no".to_owned()))),
        ];
        for (stored, expected) in table {
            assert_eq!(StoneGrain::from_stored(stored), expected, "{stored:?}");
        }
    }

    fn store_settings(scratch: &Scratch, lines: &str) {
        std::fs::write(scratch.0.join("settings.txt"), lines).expect("a settings file");
    }

    #[test]
    fn the_stored_choice_counts_from_the_first_frame_and_apply_changes_it() {
        let scratch = Scratch::new("stone-grain-stored");
        store_settings(&scratch, "game.gfx_stone_grain = off\n");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        assert_eq!(*app.world().resource::<StoneGrain>(), StoneGrain::Off);

        app.world_mut().write_message(SetGameValue {
            key: STONE_GRAIN_SETTING.to_owned(),
            value: "on".to_owned(),
        });
        app.update();
        assert_eq!(*app.world().resource::<StoneGrain>(), StoneGrain::On);
    }

    #[test]
    fn an_unknown_stored_value_counts_as_on_with_one_warning() {
        let scratch = Scratch::new("stone-grain-unknown");
        store_settings(&scratch, "game.gfx_stone_grain = wild\n");
        let mut launched = None;

        let log = logged_by(&scratch, || {
            let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
            log_on_this_thread(&mut app);
            app.update();
            // Another row's Apply changes the settings and reads the stored value again.
            for aa in ["taa", "smaa"] {
                app.world_mut().write_message(SetGameValue {
                    key: "gfx_aa".to_owned(),
                    value: aa.to_owned(),
                });
                app.update();
            }
            launched = Some(app);
        });

        let app = launched.expect("launched");
        assert_eq!(*app.world().resource::<StoneGrain>(), StoneGrain::On);
        assert_eq!(log.matches("\"wild\" is not on or off").count(), 1, "{log}");
    }

    #[test]
    fn the_row_can_be_changed_only_while_the_city_stone_is_on() {
        for (stone, grey) in [("off", true), ("medium", false), ("strong", false)] {
            let scratch = Scratch::new(&format!("stone-grain-row-{stone}"));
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
