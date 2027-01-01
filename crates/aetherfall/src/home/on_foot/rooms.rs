//! The Weigh House from inside, for a walk whose solid copy goes on through its great gate.
//!
//! - **The city's stone.** `tools/cut_weigh_house_rooms.py` has put the triangles that reach into the
//!   rooms into nodes of their own. They are drawn as ever until somebody could see that they stand
//!   in a room: those of the hall while the gate is open, those of the rooms above only from inside.
//!   The rock above keeps its shadow all the time, or the sun would shine into the passages.
//! - **The gate.** Shut and seen from outside it is the city's own, to the bit. Otherwise two leaves
//!   of the same metal stand in its place and turn inwards.
//! - **The rooms** come with the walk and go with it. The gate stays shut until they are there, and
//!   nobody gets through it.
//! - **The great hall** has two models: the near one for an eye indoors, the far one for a look
//!   through the gate from outside. Its surfaces take as much of the light all round as its file
//!   of strengths says, every other room a quarter.
//! - **The roof over it.** Some of the house's stone reaches through the ground of the terrace above.
//!   The rooms up there show only to an eye indoors, no look through the gate meets them. The stair
//!   and the far hall do not show to an eye outdoors that stands too high to see past the lobby.

mod textures;

use std::collections::BTreeMap;

use bevy::{
    camera::visibility::{RenderLayers, VisibilitySystems},
    ecs::system::SystemParam,
    gltf::{GltfAssetLabel, GltfLoaderSettings, GltfMaterialName},
    light::NotShadowCaster,
    prelude::*,
    world_serialization::{WorldAsset, WorldAssetRoot, WorldInstance, WorldInstanceSpawner},
};
use gt_camera::OrbitCamera;

use super::{
    OnFoot, OnFootSystems, eye,
    gate::{self, GATEWAY, Gate},
    great_hall::HallStrengths,
    house_lamps,
    stone::Stone,
    walker::PeopleScale,
    walking,
};
use crate::{
    graphics::StartupGraphics,
    home::{
        HomeScene, art::city::city_mesh_format, art::gardens::GardenDecoration, driver::HomeLook,
        look_out::LookOut, preview_light::PreviewSun,
    },
};

pub(super) const SOURCE: &str = "house";
const ROOMS: [(&str, Piece); 3] = [
    ("Approach.glb", Piece::Room),
    ("GreatHall-near.glb", Piece::NearHall),
    ("GreatHall-far.glb", Piece::FarHall),
];
const GATE: &str = "Gate.glb";
/// The city's paving goes on through the gateway at the height of the hall's floor. The rooms stand
/// a centimetre higher, so that the two do not flicker.
const OVER_THE_PAVING: f32 = 0.03;
/// Each leaf's node stands at its hinge. Seen from above, a positive turn goes against the clock.
const LEAVES: [(&str, f32); 2] = [("Gate | west leaf", 1.), ("Gate | east leaf", -1.)];

/// How the names of the nodes of Home 48 and of its dome begin.
const UPPER_ROOMS: [&str; 3] = ["Home 48 ", "C2 | ", "C3 | "];
/// The stone of the broad way and of the stair in one mesh.
const STAIR: &str = "East return / stone";

const BEHIND_THE_GATE: &str = " | behind the gate";
const IN_THE_ROOMS: &str = " | in the rooms";
const GATE_METAL: &str = "Weigh House | Front great-gate";
/// The part that holds the great gate's glass, and what the glass is called with and without the
/// drawn hall behind it.
const GLASS_PART: &str = "meridian-great-doors";
const GLASS: [&str; 2] = ["Weigh House | Hall glass", "Meridian | Lit glass"];

/// What only the sun sees: it throws its shadow and is in no picture.
const FOR_THE_SUN: usize = 1;

/// The share of the sky's light that a surface under the mountain still gets, of 255.
const SKY_INDOORS: u8 = 64;

pub(super) fn register_source(app: &mut App) {
    if let Some(dir) = super::place_of("AETHERFALL_HOUSE_DIR", "house", "walk/house") {
        app.register_asset_source(
            SOURCE,
            super::model_files::source(dir, "Approach.glb", textures::compact_header),
        );
    }
}

pub(super) fn add(app: &mut App) {
    app.init_resource::<House>()
        .init_resource::<LookOut>()
        .add_systems(PostUpdate, say_where_to_look_out.after(look_in))
        .add_systems(
            Update,
            (
                note_the_citys_stone,
                note_what_reaches_the_roof,
                let_the_sun_see_the_rock,
            ),
        )
        .add_systems(Update, swing.in_set(OnFootSystems::Pose).run_if(walking))
        .add_systems(
            PostUpdate,
            (look_in, (show, show_the_rock))
                .chain()
                .run_if(walking.or_else(house_or_its_stone_changed))
                .after(eye::place)
                .before(VisibilitySystems::VisibilityPropagate),
        );
    if app.world().contains_resource::<Assets<WorldAsset>>() {
        app.add_systems(
            Update,
            (
                furnish.run_if(resource_added::<OnFoot>),
                (dress, let_the_sun_through, open_the_house)
                    .chain()
                    .run_if(walking),
                clear_out.run_if(resource_removed::<OnFoot>),
            ),
        );
    }
    house_lamps::add(app);
}

/// Without a walk the city's stone has to be drawn anew only after `clear_out`, which can come a
/// frame later than the end of the walk, and when the city brings some.
fn house_or_its_stone_changed(house: Res<House>, stone: Query<(), Added<Piece>>) -> bool {
    house.is_changed() || !stone.is_empty()
}

/// What the walk knows of the house at this moment.
#[derive(Resource, Default)]
pub(super) struct House {
    /// Its models stand in the scene.
    furnished: bool,
    gate: Gate,
    eye_indoors: bool,
    /// The eye is outdoors and too high to see past the lobby.
    eye_high: bool,
}

impl House {
    /// Whether somebody can look into the hall, from either side of the gate.
    pub(super) fn is_open(&self) -> bool {
        self.furnished && (self.eye_indoors || !self.gate.is_shut())
    }

    pub(super) fn lets_a_body_through(&self) -> bool {
        self.furnished
    }

    pub(super) fn holds_an_eye(&self) -> f32 {
        self.gate.holds_an_eye()
    }

    pub(super) fn eye_is_indoors(&self) -> bool {
        self.eye_indoors
    }

    #[cfg(test)]
    pub(super) fn ready() -> Self {
        Self {
            furnished: true,
            ..default()
        }
    }

    #[cfg(test)]
    pub(super) fn open_to_the_square() -> Self {
        let mut house = Self::ready();
        house.gate.step(0., 0.1);
        house
    }

    #[cfg(test)]
    pub(super) fn seen_from_inside() -> Self {
        Self {
            eye_indoors: true,
            ..Self::ready()
        }
    }

    fn shows(&self, piece: Piece) -> bool {
        match piece {
            Piece::Room => self.is_open(),
            Piece::NearHall => self.is_open() && self.eye_indoors,
            Piece::FarHall => self.is_open() && !self.eye_indoors && !self.eye_high,
            Piece::Stair => self.is_open() && !self.eye_high,
            Piece::UpperRoom => self.is_open() && self.eye_indoors,
            Piece::StoneBehindTheGate => !self.is_open(),
        }
    }

    pub(super) fn shows_the_rock(&self) -> bool {
        !(self.furnished && self.eye_indoors)
    }
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
enum Piece {
    /// The rooms themselves, and the leaves of the gate.
    Room,
    NearHall,
    FarHall,
    Stair,
    UpperRoom,
    StoneBehindTheGate,
}

/// The city's rock that reaches into the passages, the stair or Home 48.
#[derive(Component)]
struct RockInTheRooms;

fn note_the_citys_stone(
    mut commands: Commands,
    nodes: Query<(Entity, &Name), Added<Name>>,
    surfaces: Query<(Entity, &GltfMaterialName), Added<GltfMaterialName>>,
    parents: Query<&ChildOf>,
    names: Query<&Name>,
    models: Query<(), With<HouseModel>>,
) {
    for (node, name) in &nodes {
        if name.ends_with(BEHIND_THE_GATE) {
            commands.entity(node).insert(Piece::StoneBehindTheGate);
        } else if name.ends_with(IN_THE_ROOMS) {
            commands.entity(node).insert(RockInTheRooms);
        }
    }
    for (surface, GltfMaterialName(material)) in &surfaces {
        // The opening leaves are of the same metal and glass.
        if belongs_to(surface, &parents, &models) {
            continue;
        }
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

/// The terrace has places whose names begin alike, so only the house's own nodes count.
fn note_what_reaches_the_roof(
    mut commands: Commands,
    nodes: Query<(Entity, &Name), Added<Name>>,
    parents: Query<&ChildOf>,
    models: Query<(), With<HouseModel>>,
) {
    for (node, name) in &nodes {
        let piece = if name.as_str() == STAIR {
            Piece::Stair
        } else if UPPER_ROOMS.iter().any(|room| name.starts_with(room)) {
            Piece::UpperRoom
        } else {
            continue;
        };
        if belongs_to(node, &parents, &models) {
            commands.entity(node).insert(piece);
        }
    }
}

#[derive(Component)]
pub(super) struct HouseModel;

/// On Minimum the near hall waits on its own hidden root so leaving the
/// walk also cancels a request that has not started yet.
#[derive(Component)]
struct PendingHall(&'static str);

/// The sun shines through the rooms' own shapes. The mountain and the city's front shade them.
#[derive(Component)]
struct ShadesNothing;

pub(super) fn belongs_to<F: bevy::ecs::query::QueryFilter>(
    part: Entity,
    parents: &Query<&ChildOf>,
    wholes: &Query<(), F>,
) -> bool {
    parents
        .iter_ancestors(part)
        .any(|node| wholes.contains(node))
}

/// Pack each primitive in the glTF loading task. Waiting for the scene to
/// arrive would put an entire hall's compression in one PreUpdate.
fn house_scene(server: &AssetServer, file: &str, graphics: StartupGraphics) -> Handle<WorldAsset> {
    let scene = GltfAssetLabel::Scene(0).from_asset(format!("{SOURCE}://{file}"));
    if graphics == StartupGraphics::Minimum {
        server
            .load_builder()
            .with_settings(|settings: &mut GltfLoaderSettings| {
                settings.mesh_compression = Some(city_mesh_format());
            })
            .load(scene)
    } else {
        server.load(scene)
    }
}

fn furnish(
    mut commands: Commands,
    server: Res<AssetServer>,
    stone: Res<Stone>,
    look: Res<HomeLook>,
    graphics: Option<Res<StartupGraphics>>,
) {
    if !stone.has_rooms() {
        return;
    }
    let root_m = look.table.root_height_m();
    let graphics = graphics.as_deref().copied().unwrap_or_default();
    let model = |piece: Piece, height: f32| {
        (
            HomeScene,
            HouseModel,
            piece,
            Transform::from_xyz(0., height, 0.),
            Visibility::Hidden,
        )
    };
    for (file, piece) in ROOMS {
        let mut room = commands.spawn((model(piece, root_m + OVER_THE_PAVING), ShadesNothing));
        if graphics == StartupGraphics::Minimum && piece == Piece::NearHall {
            room.insert(PendingHall(file));
        } else {
            room.insert(WorldAssetRoot(house_scene(&server, file, graphics)));
        }
    }
    commands.spawn((
        model(Piece::Room, root_m),
        WorldAssetRoot(house_scene(&server, GATE, graphics)),
    ));
}

/// The share of the light all round that the surfaces of `piece` take, of 255.
fn share_of_the_light(piece: Piece, strengths: &HallStrengths) -> u8 {
    match piece {
        Piece::NearHall | Piece::FarHall => (strengths.hall_takes() * 255.).round() as u8,
        Piece::Room | Piece::Stair | Piece::UpperRoom | Piece::StoneBehindTheGate => SKY_INDOORS,
    }
}

/// Lets a material take its share of the light all round, by an occlusion picture for each share.
#[derive(SystemParam)]
struct Shading<'w, 's> {
    materials: ResMut<'w, Assets<StandardMaterial>>,
    images: ResMut<'w, Assets<Image>>,
    shades: Local<'s, BTreeMap<u8, Handle<Image>>>,
}

impl Shading<'_, '_> {
    fn let_take(&mut self, material: &Handle<StandardMaterial>, share: u8) {
        let images = &mut self.images;
        let shade = self
            .shades
            .entry(share)
            .or_insert_with(|| images.add(house_lamps::flat_occlusion(share)))
            .clone();
        if let Some(mut material) = self.materials.get_mut(material) {
            material.occlusion_texture = Some(shade);
        }
    }
}

/// The sky's light hardly gets into the house. The great hall has its own.
fn dress(
    mut commands: Commands,
    arrived: Query<(Entity, &MeshMaterial3d<StandardMaterial>), Added<Mesh3d>>,
    parents: Query<&ChildOf>,
    models: Query<&Piece, With<HouseModel>>,
    strengths: Res<HallStrengths>,
    mut shading: Shading,
) {
    for (surface, MeshMaterial3d(material)) in &arrived {
        let Some(&piece) = parents
            .iter_ancestors(surface)
            .find_map(|node| models.get(node).ok())
        else {
            continue;
        };
        commands.entity(surface).insert(Pickable::IGNORE);
        shading.let_take(material, share_of_the_light(piece, &strengths));
    }
}

fn let_the_sun_through(
    mut commands: Commands,
    // Garden meshes are always under garden chunks. Exclude their archetypes before
    // testing per-entity change ticks, including on an idle frame inside the house.
    arrived: Query<Entity, (Without<GardenDecoration>, Added<Mesh3d>)>,
    parents: Query<&ChildOf>,
    shadeless: Query<(), With<ShadesNothing>>,
) {
    if shadeless.is_empty() {
        return;
    }
    for surface in &arrived {
        if belongs_to(surface, &parents, &shadeless) {
            commands.entity(surface).insert(NotShadowCaster);
        }
    }
}

fn open_the_house(
    mut commands: Commands,
    mut house: ResMut<House>,
    server: Res<AssetServer>,
    spawner: Res<WorldInstanceSpawner>,
    models: Query<(&WorldAssetRoot, Option<&WorldInstance>), With<HouseModel>>,
    pending: Query<(Entity, &PendingHall)>,
    names: Query<&Name>,
) {
    if house.furnished || models.is_empty() {
        return;
    }
    for (WorldAssetRoot(model), _) in &models {
        if let Some(bevy::asset::LoadState::Failed(error)) = server.get_load_state(model) {
            warn_once!("Walk on foot: the Weigh House stays shut: {error}");
        }
    }
    let is_complete = models.iter().all(|(WorldAssetRoot(model), instance)| {
        server.is_loaded_with_dependencies(model)
            && instance.is_some_and(|instance| spawner.instance_is_ready(**instance))
    });
    if !is_complete {
        return;
    }
    // Keep the approach and the near hall out of the same upload frame.
    // Check readiness again with the hall included before opening the gate.
    if let Some((entity, PendingHall(file))) = pending.iter().next() {
        let hall = house_scene(&server, file, StartupGraphics::Minimum);
        commands
            .entity(entity)
            .remove::<PendingHall>()
            .insert(WorldAssetRoot(hall));
        debug!(target: "walk_memory", "Weigh House: requested near hall after approach");
        return;
    }
    let is_there = |leaf: &str| names.iter().any(|name| name.as_str() == leaf);
    if let Some((leaf, _)) = LEAVES.iter().find(|(leaf, _)| !is_there(leaf)) {
        warn_once!("Walk on foot: the Weigh House stays shut: {GATE} has no '{leaf}'");
        return;
    }
    house.furnished = true;
    info!("Walk on foot: the Weigh House is open");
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

pub(super) fn swing(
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

pub(super) fn look_in(
    mut house: ResMut<House>,
    walk: Option<Res<OnFoot>>,
    stone: Option<Res<Stone>>,
    look: Option<Res<HomeLook>>,
    eyes: Query<&Transform, With<OrbitCamera>>,
) {
    let is_walking = walk.is_some();
    let indoors = walk.zip(stone).is_some_and(|(walk, stone)| {
        walk.eye.may_be_indoors() && eyes.iter().any(|eye| stone.is_indoors(eye.translation))
    });
    let high = is_walking
        && !indoors
        && look.is_some_and(|look| {
            let root = Vec3::Y * look.table.root_height_m();
            eyes.iter()
                .any(|eye| gate::is_eye_high(eye.translation - root, house.eye_high))
        });
    if (house.eye_indoors, house.eye_high) != (indoors, high) {
        house.eye_indoors = indoors;
        house.eye_high = high;
    }
}

/// Runs in every picture and asks for the walk itself: whether [`look_in`] has put the eye out of
/// the house in the picture that ends a walk hangs on its run condition.
///
/// The eye is closed in only behind somebody who is indoors too: the box of the back rooms is wider
/// than their walls, and somebody on the terrace east of the house has the eye in it under the open
/// sky.
fn say_where_to_look_out(
    walk: Option<Res<OnFoot>>,
    stone: Option<Res<Stone>>,
    house: Res<House>,
    mut look_out: ResMut<LookOut>,
) {
    let is_closed_in = house.eye_indoors
        && walk
            .zip(stone)
            .is_some_and(|(walk, stone)| stone.is_indoors(walk.walker.feet));
    look_out.set_if_neq(if is_closed_in {
        LookOut::OnlyThrough(gate::opening())
    } else {
        LookOut::Everywhere
    });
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

fn let_the_sun_see_the_rock(mut commands: Commands, suns: Query<Entity, Added<PreviewSun>>) {
    for sun in &suns {
        commands
            .entity(sun)
            .insert(RenderLayers::default().with(FOR_THE_SUN));
    }
}

/// Takes what a node of the city draws out of the picture and leaves its shadow. Layers do not go
/// down to a node's children, so each surface gets its own.
#[derive(SystemParam)]
pub(super) struct ShadowKeepers<'w, 's> {
    commands: Commands<'w, 's>,
    children: Query<'w, 's, &'static Children>,
    surfaces: Query<'w, 's, Option<&'static RenderLayers>, With<Mesh3d>>,
}

impl ShadowKeepers<'_, '_> {
    pub(super) fn show(&mut self, node: Entity, is_seen: bool) {
        let wanted = if is_seen {
            RenderLayers::default()
        } else {
            RenderLayers::layer(FOR_THE_SUN)
        };
        for surface in self.children.iter_descendants(node) {
            let Ok(layers) = self.surfaces.get(surface) else {
                continue;
            };
            if layers.cloned().unwrap_or_default() != wanted {
                self.commands.entity(surface).insert(wanted.clone());
            }
        }
    }
}

fn show_the_rock(
    house: Res<House>,
    rocks: Query<Entity, With<RockInTheRooms>>,
    mut keepers: ShadowKeepers,
) {
    for rock in &rocks {
        keepers.show(rock, house.shows_the_rock());
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::{
        super::{
            SavedView,
            solid::{Extent, Square},
            walker::{Steering, WalkRules, Walker},
        },
        *,
    };
    use crate::home::{layout::builtin_table, text::HomeText};

    #[test]
    #[ignore = "loads the installed Weigh House at two graphics presets"]
    fn installed_house_loader_matches_the_previous_mesh_packing() {
        use bevy::{
            gltf::GltfPlugin,
            image::{CompressedImageFormatSupport, CompressedImageFormats, ImageLoader},
            mesh::MeshPlugin,
            world_serialization::WorldSerializationPlugin,
        };
        use std::time::{Duration, Instant};

        // Separate servers prevent the second load from reusing the first
        // request's settings. No frame-time mesh packing system is installed.
        let load = |file, graphics| {
            let mut app = App::new();
            register_source(&mut app);
            app.add_plugins((
                MinimalPlugins,
                AssetPlugin::default(),
                WorldSerializationPlugin,
                MeshPlugin,
                GltfPlugin::default(),
            ))
            .init_asset::<Image>()
            .init_asset::<AnimationClip>()
            .insert_resource(CompressedImageFormatSupport(CompressedImageFormats::BC))
            .register_asset_loader(ImageLoader::new(CompressedImageFormats::BC));
            app.finish();
            app.cleanup();
            let server = app.world().resource::<AssetServer>().clone();
            let scene = house_scene(&server, file, graphics);
            let deadline = Instant::now() + Duration::from_secs(60);
            while !server.is_loaded_with_dependencies(scene.id()) {
                app.world_mut().run_schedule(PreUpdate);
                assert!(
                    Instant::now() < deadline
                        && !server.load_state(scene.id()).is_failed()
                        && !server
                            .recursive_dependency_load_state(scene.id())
                            .is_failed(),
                    "{file}: {:?}",
                    server.get_load_states(scene.id())
                );
                std::thread::sleep(Duration::from_millis(2));
            }
            app.world()
                .resource::<Assets<Mesh>>()
                .iter()
                .map(|(id, mesh)| (server.get_path(id).unwrap().to_string(), mesh.clone()))
                .collect::<BTreeMap<_, _>>()
        };
        for file in ROOMS.map(|(file, _)| file).into_iter().chain([GATE]) {
            let original = load(file, StartupGraphics::Compact);
            let packed = load(file, StartupGraphics::Minimum);
            assert!(!original.is_empty(), "{file}");
            assert_eq!(packed.len(), original.len(), "{file}");
            for (path, mut mesh) in original {
                mesh.compress_mesh(&city_mesh_format()).unwrap();
                assert!(mesh == packed[&path], "{path}");
            }
        }
    }

    fn house(furnished: bool, gate_open: bool, eye_indoors: bool) -> House {
        let mut gate = Gate::default();
        if gate_open {
            gate.step(0., 0.1);
        }
        House {
            furnished,
            gate,
            eye_indoors,
            eye_high: false,
        }
    }

    fn seen_from_high_above(gate_open: bool) -> House {
        House {
            eye_high: true,
            ..house(true, gate_open, false)
        }
    }

    /// Fails for certain if the order of the two is lost: only then does a system fit after the
    /// saying and before the looking.
    #[test]
    fn where_the_eye_looks_out_is_said_after_the_eye_is_looked_for_indoors() {
        fn between() {}
        fn has_an_order(app: &mut App) -> bool {
            app.world_mut()
                .schedule_scope(PostUpdate, |world, picture| {
                    picture.initialize(world).is_ok()
                })
        }
        let mut app = App::new();
        add(&mut app);
        assert!(has_an_order(&mut app));
        app.add_systems(
            PostUpdate,
            between.after(say_where_to_look_out).before(look_in),
        );
        assert!(!has_an_order(&mut app));
    }

    /// The Weigh House's real rooms and their glass, heights with the city's root at 0.
    fn weigh_house() -> Stone {
        weigh_house_over(Vec3::ZERO)
    }

    fn weigh_house_over(root: Vec3) -> Stone {
        let mut square = Square::flat(Vec3::ZERO);
        square.bounds.min.y = -9.2;
        square.rooms = Some(Extent {
            low: root + Vec3::new(-37.4, 56.41, -147.),
            high: root + Vec3::new(40.63, 124.92, -4.8),
        });
        Stone::Square(square)
    }

    fn somebody_at(feet: Vec3) -> OnFoot {
        OnFoot {
            walker: Walker { feet, ..default() },
            rules: WalkRules::default(),
            saved: SavedView {
                orbit: OrbitCamera::default().0,
                transform: Transform::IDENTITY,
                grab_cursor: false,
            },
            figure: Entity::PLACEHOLDER,
            eye: eye::Eye::default(),
            steering: Steering::default(),
            active: false,
            moving: false,
            leave: false,
        }
    }

    /// Fails if the rooms that limit the eye's reach and those that shut the outside away differ.
    #[test]
    fn the_eye_is_kept_near_and_shut_in_in_the_same_rooms() {
        let mut world = World::new();
        world.insert_resource(weigh_house());
        world.insert_resource(House::seen_from_inside());
        world.init_resource::<LookOut>();
        for (place, feet, reach_m) in [
            ("lobby", Vec3::new(1.6, 57., -20.), Some(5.)),
            ("beside the lobby", Vec3::new(38., 57., -11.), None),
            ("in the glass", Vec3::new(30., 57., -9.2), None),
            ("great hall", Vec3::new(1.6, 57., -108.), Some(5.)),
            ("broad way", Vec3::new(1.6, 57., -55.), Some(5.)),
            ("small way", Vec3::new(-20., 57., -55.), Some(1.6)),
            ("terrace east", Vec3::new(46.5, 97.5, -75.5), None),
        ] {
            world.insert_resource(somebody_at(feet));

            world.run_system_once(say_where_to_look_out).unwrap();

            let looks_out = match reach_m {
                Some(_) => LookOut::OnlyThrough(gate::opening()),
                None => LookOut::Everywhere,
            };
            assert_eq!(world.resource::<Stone>().reach_m(feet), reach_m, "{place}");
            assert_eq!(*world.resource::<LookOut>(), looks_out, "{place}");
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
            assert!(house.shows_the_rock());
        }
    }

    #[test]
    fn an_open_gate_shows_the_hall_and_keeps_the_rock_above_it() {
        let house = house(true, true, false);
        assert!(house.shows(Piece::Room));
        assert!(!house.shows(Piece::StoneBehindTheGate));
        assert!(house.shows_the_rock());
    }

    #[test]
    fn from_inside_no_stone_stands_in_a_room() {
        for gate_open in [false, true] {
            let house = house(true, gate_open, true);
            assert!(house.shows(Piece::Room));
            assert!(!house.shows(Piece::StoneBehindTheGate));
            assert!(!house.shows_the_rock());
        }
    }

    #[test]
    fn the_near_hall_is_for_an_eye_indoors_and_the_far_one_for_a_look_from_outside() {
        let halls = |house: House| [Piece::NearHall, Piece::FarHall].map(|hall| house.shows(hall));
        assert_eq!(halls(house(true, false, true)), [true, false]);
        assert_eq!(halls(house(true, true, true)), [true, false]);
        assert_eq!(halls(house(true, true, false)), [false, true]);
        assert_eq!(halls(house(true, false, false)), [false, false]);
        assert_eq!(halls(house(false, true, true)), [false, false]);
    }

    /// Fails if stone of the house stands on the terrace under a high eye, or if the way behind the
    /// open gate has a hole for a low one.
    #[test]
    fn only_an_eye_that_can_meet_them_gets_the_stair_the_rooms_above_and_the_far_hall() {
        let shown = |house: House| {
            [Piece::Room, Piece::Stair, Piece::FarHall, Piece::UpperRoom]
                .map(|piece| house.shows(piece))
        };
        assert_eq!(shown(house(true, true, false)), [true, true, true, false]);
        assert_eq!(
            shown(seen_from_high_above(true)),
            [true, false, false, false]
        );
        assert_eq!(shown(house(true, true, true)), [true, true, false, true]);
        assert_eq!(shown(seen_from_high_above(false)), [false; 4]);
    }

    /// Fails if the eye's height is not taken from the city's root, or if a walk's end leaves the
    /// eye high.
    #[test]
    fn a_walkers_eye_is_high_over_the_gate_only_outdoors_and_only_on_a_walk() {
        let mut world = World::new();
        world.insert_resource(House::ready());
        world.insert_resource(HomeLook {
            table: builtin_table(),
            text: HomeText::builtin().expect("Home's words"),
        });
        let root = Vec3::Y * world.resource::<HomeLook>().table.root_height_m();
        assert!(root.y > 0., "the test needs a root over the ground");
        world.insert_resource(weigh_house_over(root));
        let camera = world.spawn(OrbitCamera::default()).id();
        let is_high = |world: &mut World, eye: Vec3| {
            world
                .entity_mut(camera)
                .insert(Transform::from_translation(root + eye));
            world.run_system_once(look_in).unwrap();
            world.resource::<House>().eye_high
        };
        let above = Vec3::new(2., 200., 5.);
        assert!(!is_high(&mut world, above), "nobody walks");

        world.insert_resource(somebody_at(root + Vec3::new(2., 57., 0.)));
        assert!(is_high(&mut world, above));
        assert!(!is_high(&mut world, Vec3::new(2., 62., 13.)), "behind them");
        assert!(is_high(&mut world, above));
        // At z 5 the limit lies 102.2 over the root.
        let in_the_gap = Vec3::new(2., 104., 5.);
        assert!(is_high(&mut world, in_the_gap), "coming from above");
        assert!(!is_high(&mut world, Vec3::new(2., 62., 13.)));
        assert!(!is_high(&mut world, in_the_gap), "coming from below");
        assert!(is_high(&mut world, above));
        let in_the_hall = Vec3::new(1.6, 65., -108.);
        assert!(!is_high(&mut world, in_the_hall), "indoors");
        assert!(is_high(&mut world, above));

        world.remove_resource::<OnFoot>();
        assert!(!is_high(&mut world, above), "the walk is over");
    }

    #[test]
    fn what_reaches_the_roof_is_told_by_name_in_the_house_and_nowhere_else() {
        let mut app = App::new();
        app.add_systems(Update, note_what_reaches_the_roof);
        let house = app.world_mut().spawn(HouseModel).id();
        let city = app.world_mut().spawn_empty().id();
        let mut node = |name: &'static str, parent: Entity| {
            app.world_mut()
                .spawn((Name::new(name), ChildOf(parent)))
                .id()
        };
        let wanted = [
            (STAIR, house, Some(Piece::Stair)),
            ("East return / bronze", house, None),
            (
                "Home 48 · east recess · Passage blocks",
                house,
                Some(Piece::UpperRoom),
            ),
            ("C2 | Pale reveals", house, Some(Piece::UpperRoom)),
            ("C3 | Copper lining", house, Some(Piece::UpperRoom)),
            ("A2 | Bay 1 limestone base", house, None),
            ("C2 | Pale reveals", city, None),
        ]
        .map(|(name, parent, piece)| (name, node(name, parent), piece));
        app.update();
        for (name, node, piece) in wanted {
            assert_eq!(app.world().get::<Piece>(node), piece.as_ref(), "{name}");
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
    fn the_opening_leaves_are_not_taken_for_the_citys_gate() {
        let mut app = App::new();
        app.add_systems(Update, note_the_citys_stone);
        let model = app.world_mut().spawn(HouseModel).id();
        let leaf = app
            .world_mut()
            .spawn((Name::new(LEAVES[0].0), ChildOf(model)))
            .id();
        let metal = GltfMaterialName("Weigh House | Front great-gate-far metal".to_owned());
        let surface = app.world_mut().spawn((metal, ChildOf(leaf))).id();
        app.update();
        assert_eq!(app.world().get::<Piece>(surface), None);
    }

    #[test]
    fn a_group_is_known_by_the_end_of_its_nodes_name() {
        let mut app = App::new();
        app.add_systems(Update, note_the_citys_stone);
        let [hall, rock, house] = [
            "weigh-house | behind the gate",
            "great-stair | in the rooms",
            "weigh-house",
        ]
        .map(|name| app.world_mut().spawn(Name::new(name)).id());
        app.update();
        let known = |node: Entity| {
            let node = app.world().entity(node);
            (node.contains::<Piece>(), node.contains::<RockInTheRooms>())
        };
        assert_eq!(known(hall), (true, false));
        assert_eq!(known(rock), (false, true));
        assert_eq!(known(house), (false, false));
    }

    #[test]
    fn from_inside_only_the_sun_sees_the_rock_in_the_rooms() {
        let mut app = App::new();
        app.insert_resource(house(true, false, true))
            .add_systems(Update, (let_the_sun_see_the_rock, show_the_rock));
        let rock = app.world_mut().spawn(RockInTheRooms).id();
        let surface = app
            .world_mut()
            .spawn((Mesh3d::default(), ChildOf(rock)))
            .id();
        let sun = app.world_mut().spawn(PreviewSun).id();
        app.update();
        let layers = |app: &App, of| app.world().get::<RenderLayers>(of).unwrap().clone();
        let picture = RenderLayers::default();
        assert!(!layers(&app, surface).intersects(&picture));
        assert!(layers(&app, sun).intersects(&layers(&app, surface)));
        assert!(layers(&app, sun).intersects(&picture));

        app.insert_resource(house(true, true, false));
        app.update();
        assert_eq!(layers(&app, surface), picture);
    }

    #[test]
    fn both_leaves_turn_into_the_hall() {
        let [west, east] = GATEWAY.vertices;
        let middle = GATEWAY.center();
        for ((leaf, way), hinge) in LEAVES.iter().zip([west, east]) {
            let open = Quat::from_rotation_y(way * Gate::wide_open_rad());
            let free_edge = hinge + open * (middle - hinge);
            assert!(free_edge.z < hinge.z - 9., "{leaf} ends at {free_edge}");
        }
    }

    #[test]
    fn the_sun_shines_through_the_rooms_but_not_through_the_gate() {
        let mut app = App::new();
        app.add_systems(Update, let_the_sun_through);
        let rooms = app.world_mut().spawn((HouseModel, ShadesNothing)).id();
        let gate = app.world_mut().spawn(HouseModel).id();
        let [wall, leaf] = [rooms, gate].map(|model| {
            app.world_mut()
                .spawn((Mesh3d::default(), ChildOf(model)))
                .id()
        });
        let plant = app
            .world_mut()
            .spawn((
                Mesh3d::default(),
                GardenDecoration("cypress".into()),
                ChildOf(rooms),
            ))
            .id();
        app.update();
        assert!(app.world().get::<NotShadowCaster>(wall).is_some());
        assert!(app.world().get::<NotShadowCaster>(leaf).is_none());
        assert!(app.world().get::<NotShadowCaster>(plant).is_none());
    }

    #[test]
    fn leaving_from_inside_gives_the_city_all_its_stone_back() {
        let mut app = App::new();
        app.insert_resource(house(true, true, true))
            .add_systems(Update, (clear_out, show, show_the_rock).chain());
        let world = app.world_mut();
        let model = world.spawn((HouseModel, Piece::Room)).id();
        let stone = world
            .spawn((Piece::StoneBehindTheGate, Visibility::Hidden))
            .id();
        let rock = world.spawn(RockInTheRooms).id();
        let hidden = RenderLayers::layer(FOR_THE_SUN);
        let surface = world.spawn((Mesh3d::default(), hidden, ChildOf(rock))).id();
        app.update();
        let world = app.world();
        assert!(world.get_entity(model).is_err());
        assert_eq!(world.get(stone), Some(&Visibility::Inherited));
        assert_eq!(world.get(surface), Some(&RenderLayers::default()));
        assert!(world.resource::<House>().gate.is_shut());
    }

    fn city_without_a_walk() -> (App, Entity) {
        let mut app = App::new();
        add(&mut app);
        let stone = Name::new("weigh-house | behind the gate");
        let stone = app.world_mut().spawn((stone, Visibility::Hidden)).id();
        app.update();
        app.update();
        (app, stone)
    }

    fn seen(app: &App, stone: Entity) -> Visibility {
        *app.world().get(stone).unwrap()
    }

    #[test]
    fn without_a_walk_only_new_stone_is_looked_through() {
        let (mut app, stone) = city_without_a_walk();
        assert_eq!(seen(&app, stone), Visibility::Inherited);

        app.world_mut().entity_mut(stone).insert(Visibility::Hidden);
        app.update();
        assert_eq!(seen(&app, stone), Visibility::Hidden, "nobody looked");

        let glass = app
            .world_mut()
            .spawn((Piece::StoneBehindTheGate, Visibility::Hidden))
            .id();
        app.update();
        assert_eq!(seen(&app, glass), Visibility::Inherited);
    }

    #[test]
    fn the_citys_gate_is_back_when_the_house_is_cleared_out_after_the_walk() {
        let (mut app, stone) = city_without_a_walk();
        app.insert_resource(house(true, true, true));
        app.update();
        app.update();
        assert_eq!(seen(&app, stone), Visibility::Hidden);

        app.world_mut().run_system_cached(clear_out).unwrap();
        app.update();
        assert_eq!(seen(&app, stone), Visibility::Inherited);
    }

    /// Fails if the hall keeps the rooms' share, another room takes the hall's, or a surface
    /// outside the house is touched.
    #[test]
    fn the_hall_takes_its_own_share_of_the_light_and_every_other_room_the_old_one() {
        let mut app = App::new();
        app.init_resource::<Assets<StandardMaterial>>()
            .init_resource::<Assets<Image>>()
            .insert_resource(HallStrengths::built_in())
            .add_systems(Update, dress);
        let mut surface = |model: Option<Piece>| {
            let material = app
                .world_mut()
                .resource_mut::<Assets<StandardMaterial>>()
                .add(StandardMaterial::default());
            let parent = match model {
                Some(piece) => app.world_mut().spawn((HouseModel, piece)).id(),
                None => app.world_mut().spawn_empty().id(),
            };
            let mesh = MeshMaterial3d(material.clone());
            app.world_mut()
                .spawn((Mesh3d::default(), mesh, ChildOf(parent)));
            material
        };
        let [near, far, lobby] =
            [Piece::NearHall, Piece::FarHall, Piece::Room].map(|piece| surface(Some(piece)));
        let outside = surface(None);
        app.update();
        let share = |material: &Handle<StandardMaterial>| -> Option<u8> {
            let materials = app.world().resource::<Assets<StandardMaterial>>();
            let material = materials.get(material).expect("a material of the test");
            let shade = material.occlusion_texture.as_ref()?;
            let images = app.world().resource::<Assets<Image>>();
            let texels = images.get(shade)?.data.as_ref()?;
            texels.first().copied()
        };
        assert_eq!(share(&near), Some(255));
        assert_eq!(share(&far), Some(255));
        assert_eq!(share(&lobby), Some(64));
        assert_eq!(share(&outside), None);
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
