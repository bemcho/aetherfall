//! The Weigh House from inside, for a walk whose solid copy goes on through its great gate.
//!
//! - **The city's stone.** `tools/cut_weigh_house_rooms.py` has put the triangles that reach into the
//!   rooms into nodes of their own. They are drawn as ever until somebody could see that they stand
//!   in a room: those of the hall while the gate is open, those of the rooms above only from inside.
//! - **The gate.** Shut and seen from outside it is the city's own, to the bit. Otherwise two leaves
//!   of the same metal stand in its place and turn inwards.
//! - **The rooms** come with the walk and go with it. The gate stays shut until they are there.

use bevy::{
    asset::io::{AssetSourceBuilder, file::FileAssetReader},
    camera::visibility::VisibilitySystems,
    gltf::{GltfAssetLabel, GltfMaterialName},
    light::NotShadowCaster,
    prelude::*,
    world_serialization::{WorldAsset, WorldAssetRoot, WorldInstance, WorldInstanceSpawner},
};
use gt_camera::OrbitCamera;

use super::{
    OnFoot, OnFootSystems, Square, eye, gate::Gate, house_lamps, walker::PeopleScale, walking,
};
use crate::home::{HomeScene, driver::HomeLook};

const SOURCE: &str = "house";
const MODELS: [&str; 3] = ["Interior.glb", "Cap.glb", "Gate.glb"];
/// Each leaf's node stands at its hinge. Seen from above, a positive turn goes against the clock.
const LEAVES: [(&str, f32); 2] = [("Gate | west leaf", 1.), ("Gate | east leaf", -1.)];

/// The gateway's floor between its jambs, from the city's root.
const GATEWAY: Segment3d = Segment3d {
    vertices: [Vec3::new(-8.05, 57., -9.2), Vec3::new(12.05, 57., -9.2)],
};

const BEHIND_THE_GATE: &str = " | behind the gate";
const IN_THE_ROOMS: &str = " | in the rooms";
const GATE_METAL: &str = "Weigh House | Front great-gate";
/// The part that holds the great gate's glass, and what the glass is called with and without the
/// drawn hall behind it.
const GLASS_PART: &str = "meridian-great-doors";
const GLASS: [&str; 2] = ["Weigh House | Hall glass", "Meridian | Lit glass"];

/// The share of the sky's light that a surface under the mountain still gets, of 255.
const SKY_INDOORS: u8 = 64;

pub(super) fn register_source(app: &mut App) {
    let dir = std::env::var_os("AETHERFALL_HOUSE_DIR")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            gt_settings::data_folder(crate::GAME_ID)
                .ok()
                .map(|dir| dir.join("walk/house"))
        });
    if let Some(dir) = dir {
        app.register_asset_source(
            SOURCE,
            AssetSourceBuilder::new(move || Box::new(FileAssetReader::new(&dir))),
        );
    }
}

pub(super) fn add(app: &mut App) {
    app.init_resource::<House>()
        .add_systems(Update, note_the_citys_stone)
        .add_systems(Update, swing.in_set(OnFootSystems::Pose).run_if(walking))
        .add_systems(
            PostUpdate,
            (look_in, show)
                .chain()
                .after(eye::place)
                .before(VisibilitySystems::VisibilityPropagate),
        );
    if app.world().contains_resource::<Assets<WorldAsset>>() {
        app.add_systems(
            Update,
            (
                furnish.run_if(resource_added::<OnFoot>),
                (dress, open_the_house).chain().run_if(walking),
                clear_out.run_if(resource_removed::<OnFoot>),
            ),
        );
    }
    house_lamps::add(app);
}

/// What the walk knows of the house at this moment.
#[derive(Resource, Default)]
pub(super) struct House {
    /// Its models stand in the scene.
    furnished: bool,
    gate: Gate,
    eye_indoors: bool,
}

impl House {
    /// Whether somebody can look into the hall, from either side of the gate.
    pub(super) fn is_open(&self) -> bool {
        self.furnished && (self.eye_indoors || !self.gate.is_shut())
    }

    fn shows(&self, piece: Piece) -> bool {
        match piece {
            Piece::Room => self.is_open(),
            Piece::StoneBehindTheGate => !self.is_open(),
            Piece::StoneInTheRooms => !(self.furnished && self.eye_indoors),
        }
    }
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
enum Piece {
    /// The rooms themselves, and the leaves of the gate.
    Room,
    StoneBehindTheGate,
    StoneInTheRooms,
}

impl Piece {
    fn of_node(name: &str) -> Option<Self> {
        if name.ends_with(BEHIND_THE_GATE) {
            Some(Self::StoneBehindTheGate)
        } else if name.ends_with(IN_THE_ROOMS) {
            Some(Self::StoneInTheRooms)
        } else {
            None
        }
    }
}

fn note_the_citys_stone(
    mut commands: Commands,
    nodes: Query<(Entity, &Name), Added<Name>>,
    surfaces: Query<(Entity, &GltfMaterialName), Added<GltfMaterialName>>,
    parents: Query<&ChildOf>,
    names: Query<&Name>,
) {
    for (node, name) in &nodes {
        if let Some(piece) = Piece::of_node(name) {
            commands.entity(node).insert(piece);
        }
    }
    for (surface, GltfMaterialName(material)) in &surfaces {
        let is_of_the_gate = material.starts_with(GATE_METAL)
            || GLASS.contains(&material.as_str())
                && parents.iter_ancestors(surface).any(|node| {
                    names
                        .get(node)
                        .is_ok_and(|name| name.as_str() == GLASS_PART)
                });
        if is_of_the_gate {
            commands.entity(surface).insert(Piece::StoneBehindTheGate);
        }
    }
}

#[derive(Component)]
struct HouseModel;

fn furnish(
    mut commands: Commands,
    server: Res<AssetServer>,
    square: Res<Square>,
    look: Res<HomeLook>,
) {
    if square.rooms.is_none() {
        return;
    }
    let root = Transform::from_xyz(0., look.table.root_height_m(), 0.);
    for model in MODELS {
        let scene = GltfAssetLabel::Scene(0).from_asset(format!("{SOURCE}://{model}"));
        commands.spawn((
            HomeScene,
            HouseModel,
            Piece::Room,
            WorldAssetRoot(server.load(scene)),
            root,
            Visibility::Hidden,
        ));
    }
}

/// The sun's light does not come from the rooms' own shapes, and the sky's hardly gets in.
fn dress(
    mut commands: Commands,
    arrived: Query<(Entity, &MeshMaterial3d<StandardMaterial>), Added<Mesh3d>>,
    parents: Query<&ChildOf>,
    models: Query<(), With<HouseModel>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut dim: Local<Option<Handle<Image>>>,
) {
    for (surface, MeshMaterial3d(material)) in &arrived {
        if !parents
            .iter_ancestors(surface)
            .any(|node| models.contains(node))
        {
            continue;
        }
        commands
            .entity(surface)
            .insert((NotShadowCaster, Pickable::IGNORE));
        let dim = dim.get_or_insert_with(|| images.add(house_lamps::flat_occlusion(SKY_INDOORS)));
        if let Some(mut material) = materials.get_mut(material) {
            material.occlusion_texture = Some(dim.clone());
        }
    }
}

fn open_the_house(
    mut house: ResMut<House>,
    server: Res<AssetServer>,
    spawner: Res<WorldInstanceSpawner>,
    models: Query<(&WorldAssetRoot, Option<&WorldInstance>), With<HouseModel>>,
) {
    if house.furnished || models.is_empty() {
        return;
    }
    for (WorldAssetRoot(model), _) in &models {
        if let Some(bevy::asset::LoadState::Failed(error)) = server.get_load_state(model) {
            warn_once!("Walk on foot: the Weigh House stays shut: {error}");
        }
    }
    house.furnished = models.iter().all(|(WorldAssetRoot(model), instance)| {
        server.is_loaded_with_dependencies(model)
            && instance.is_some_and(|instance| spawner.instance_is_ready(**instance))
    });
    if house.furnished {
        info!("Walk on foot: the Weigh House is open");
    }
}

fn clear_out(
    mut commands: Commands,
    mut house: ResMut<House>,
    models: Query<Entity, With<HouseModel>>,
) {
    for model in &models {
        commands.entity(model).try_despawn();
    }
    *house = House::default();
}

/// The way from a person to the gateway, in real metres.
fn way_to_the_gate_m(feet: Vec3, root_m: f32, scale: PeopleScale) -> f32 {
    let feet = feet - Vec3::Y * root_m;
    scale.real(feet.distance(GATEWAY.closest_point(feet)))
}

fn swing(
    mut house: ResMut<House>,
    walk: Res<OnFoot>,
    look: Res<HomeLook>,
    time: Res<Time<Real>>,
    mut leaves: Query<(&Name, &mut Transform)>,
) {
    if !house.furnished || !walk.active {
        return;
    }
    let way_m = way_to_the_gate_m(
        walk.walker.feet,
        look.table.root_height_m(),
        walk.rules.scale,
    );
    let before = house.gate.turn_rad();
    house.gate.step(way_m, time.delta_secs().min(0.25));
    let turn = house.gate.turn_rad();
    if turn == before {
        return;
    }
    for (name, mut leaf) in &mut leaves {
        if let Some((_, way)) = LEAVES.iter().find(|(leaf, _)| *leaf == name.as_str()) {
            leaf.rotation = Quat::from_rotation_y(way * turn);
        }
    }
}

fn look_in(
    mut house: ResMut<House>,
    walk: Option<Res<OnFoot>>,
    square: Option<Res<Square>>,
    eyes: Query<&Transform, With<OrbitCamera>>,
) {
    let indoors = walk.is_some()
        && square.is_some_and(|square| eyes.iter().any(|eye| square.is_indoors(eye.translation)));
    if house.eye_indoors != indoors {
        house.eye_indoors = indoors;
    }
}

fn show(house: Res<House>, mut pieces: Query<(&Piece, &mut Visibility)>) {
    for (&piece, mut seen) in &mut pieces {
        seen.set_if_neq(if house.shows(piece) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn house(furnished: bool, gate_open: bool, eye_indoors: bool) -> House {
        let mut gate = Gate::default();
        if gate_open {
            gate.step(0., 0.1);
        }
        House {
            furnished,
            gate,
            eye_indoors,
        }
    }

    #[test]
    fn a_shut_gate_seen_from_outside_leaves_the_city_as_it_is() {
        for house in [
            house(true, false, false),
            house(false, false, true),
            House::default(),
        ] {
            assert!(!house.shows(Piece::Room));
            assert!(house.shows(Piece::StoneBehindTheGate));
            assert!(house.shows(Piece::StoneInTheRooms));
        }
    }

    #[test]
    fn an_open_gate_shows_the_hall_and_keeps_the_rock_above_it() {
        let house = house(true, true, false);
        assert!(house.shows(Piece::Room));
        assert!(!house.shows(Piece::StoneBehindTheGate));
        assert!(house.shows(Piece::StoneInTheRooms));
    }

    #[test]
    fn from_inside_no_stone_stands_in_a_room() {
        for gate_open in [false, true] {
            let house = house(true, gate_open, true);
            assert!(house.shows(Piece::Room));
            assert!(!house.shows(Piece::StoneBehindTheGate));
            assert!(!house.shows(Piece::StoneInTheRooms));
        }
    }

    #[test]
    fn the_great_gate_and_its_glass_are_told_from_the_side_gates() {
        let mut app = App::new();
        app.add_systems(Update, note_the_citys_stone);
        let mut surface = |node: &str, material: &str| {
            let node = app.world_mut().spawn(Name::new(node.to_owned())).id();
            let material = GltfMaterialName(material.to_owned());
            app.world_mut().spawn((material, ChildOf(node))).id()
        };
        let [metal, glass, new_glass] = [
            (
                "house-front-far",
                "Weigh House | Front great-gate-far metal",
            ),
            (GLASS_PART, "Meridian | Lit glass"),
            (GLASS_PART, "Weigh House | Hall glass"),
        ]
        .map(|(node, material)| surface(node, material));
        let [side, side_glass, bars] = [
            ("house-front-far", "Weigh House | Front side-gate-far metal"),
            ("weigh-house", "Meridian | Lit glass"),
            (GLASS_PART, "Meridian | Drawn bronze"),
        ]
        .map(|(node, material)| surface(node, material));
        app.update();
        for of_the_gate in [metal, glass, new_glass] {
            let piece = app.world().get::<Piece>(of_the_gate);
            assert_eq!(piece, Some(&Piece::StoneBehindTheGate));
        }
        for other in [side, side_glass, bars] {
            assert_eq!(app.world().get::<Piece>(other), None);
        }
    }

    #[test]
    fn a_group_is_known_by_the_end_of_its_nodes_name() {
        for (name, piece) in [
            (
                "weigh-house | behind the gate",
                Some(Piece::StoneBehindTheGate),
            ),
            ("great-stair | in the rooms", Some(Piece::StoneInTheRooms)),
            ("weigh-house", None),
        ] {
            assert_eq!(Piece::of_node(name), piece);
        }
    }

    #[test]
    fn the_way_to_the_gate_ends_anywhere_between_its_jambs() {
        let scale = super::super::walker::WalkRules::trial().scale;
        let units = scale.metres(5.);
        for east in [-8., 2., 12.] {
            let feet = Vec3::new(east, 177., -9.2 + units);
            assert!((way_to_the_gate_m(feet, 120., scale) - 5.).abs() < 1e-4);
        }
    }
}
