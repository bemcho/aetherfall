//! The initial section, part, tide and lighting views for the match.

mod cover;
pub(crate) use cover::{Cover, HomeCover};
mod deck;
mod outcrop;
mod pillar;
mod pylon;
mod rock;

use af_sim::{
    AnchorId, Faction, IslandId, IslandKind, OutcropId, PillarId, Seat, SectionId, Sim,
    map::{Island, section_of},
};
use bevy::{
    image::CompressedImageFormatSupport,
    light::{CascadeShadowConfig, CascadeShadowConfigBuilder, NotShadowCaster},
    prelude::*,
};

use crate::{AppState, GameFlags, convert, driver::Match, pick::DeckSurface};
use gt_camera::{OrbitCamera, OrbitCameraSystems};

// Keep M1's deck palette for the flagships, plateaus and spires.
const WEST_FLAGSHIP: Color = Color::srgb(0.56, 0.37, 0.19);
const EAST_FLAGSHIP: Color = Color::srgb(0.21, 0.46, 0.49);
const PLATEAU: Color = Color::srgb(0.42, 0.43, 0.39);
const SPIRE: Color = Color::srgb(0.36, 0.38, 0.47);

// Recess the darker rock below the plate and around its footprint.
const ROCK_BOTTOM_M: f32 = 64.0;
const ROCK_INSET_M: f32 = 2.0;
const ROCK_COLOR: Color = Color::srgb(0.22, 0.23, 0.24);

// Pylons stand on the deck in their holder's faction colour.
pub(crate) const IRONCROWN_PYLON: Color = Color::srgb(0.88, 0.56, 0.25);
pub(crate) const TIDEWARDEN_PYLON: Color = Color::srgb(0.24, 0.75, 0.77);
const NEUTRAL_PYLON: Color = Color::srgb(0.55, 0.55, 0.55);

// Warm Cores rest on the Underside floor between pale pillars.
const CORE_SIZE_M: f32 = 4.0;
const CORE_COLOR: Color = Color::srgb(1.0, 0.69, 0.30);
const PILLAR_COLOR: Color = Color::srgb(0.76, 0.76, 0.70);

const OUTCROP_COLOR: Color = Color::srgb(0.32, 0.34, 0.34);

// The translucent plane spans Cinder Strait at the simulated tide altitude.
const TIDE_SIZE_M: Vec3 = Vec3::new(1_700.0, 0.2, 800.0);
const TIDE_Z_M: f32 = 60.0;
const TIDE_COLOR: Color = Color::srgba(0.14, 0.41, 0.68, 0.45);

// A bright one-metre-wide line shows the gap below each deck's south edge.
const DROP_LINE_WIDTH_M: f32 = 1.0;
const DROP_LINE_COLOR: Color = Color::srgb(0.93, 0.90, 0.64);

// The underside view reveals Cores and pillars through the deck and rock.
pub const UNDERSIDE_VIEW_ALPHA: f32 = 0.25;

#[derive(Component)]
pub struct SectionView(pub SectionId);

#[derive(Component)]
pub struct RockView(
    #[cfg_attr(not(test), expect(dead_code, reason = "identifies the rock section"))] pub SectionId,
);

#[derive(Component)]
pub struct PylonView(
    #[cfg_attr(not(test), expect(dead_code, reason = "identifies the Pylon's anchor"))] pub AnchorId,
);

#[derive(Component)]
pub struct CoreView(
    #[cfg_attr(not(test), expect(dead_code, reason = "identifies the Core's anchor"))] pub AnchorId,
);

#[derive(Component)]
pub struct PillarView(
    #[cfg_attr(not(test), expect(dead_code, reason = "identifies the pillar"))] pub PillarId,
);

#[derive(Component)]
pub struct OutcropView(
    #[cfg_attr(not(test), expect(dead_code, reason = "identifies the outcrop"))] pub OutcropId,
);

#[derive(Component)]
pub struct TidePlaneView;

#[derive(Component)]
pub struct DropLineView(pub IslandId);

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
enum RockLook {
    #[default]
    Box,
    Torn,
}

impl RockLook {
    fn for_game(flags: &GameFlags) -> Self {
        let playtest = flags.0.agent_playtest;
        let value = std::env::var_os("AF_ROCK_LOOK");
        let look = Self::select(playtest, value.as_deref());
        if playtest
            && look == Self::Box
            && let Some(value) = value
            && value != "box"
        {
            warn!("Unknown AF_ROCK_LOOK {value:?}, using box");
        }
        look
    }

    fn select(playtest: bool, value: Option<&std::ffi::OsStr>) -> Self {
        if playtest && value == Some("torn".as_ref()) {
            Self::Torn
        } else {
            Self::default()
        }
    }
}

#[derive(Component)]
struct DeckPlate;

// Keep the strong handle while Rock City replaces the battle entities.
#[derive(Resource)]
struct DeckAtlas(Option<Handle<Image>>);

fn refresh_atlas(
    mut commands: Commands,
    server: Option<Res<AssetServer>>,
    compression: Option<Res<CompressedImageFormatSupport>>,
) {
    // Request again while the old handle is held so failed loads retry on entry.
    commands.insert_resource(DeckAtlas(deck::request_atlas(
        server.as_deref(),
        compression.as_deref(),
    )));
}

pub(crate) fn add_scene(app: &mut App) {
    let look = RockLook::for_game(app.world().resource::<GameFlags>());
    if look == RockLook::Torn {
        app.insert_resource(look);
    }
    cover::add_cover(app);
    app.add_systems(
        OnEnter(AppState::Match),
        (refresh_atlas, spawn_scene).chain(),
    )
    .add_systems(Update, deck::finish_atlas.run_if(in_state(AppState::Match)))
    .add_systems(
        PostUpdate,
        adapt_scene_to_zoom
            .after(OrbitCameraSystems)
            .before(bevy::transform::TransformSystems::Propagate)
            .run_if(in_state(AppState::Match)),
    );
}

fn shadow_cascades(weight: f32) -> CascadeShadowConfig {
    CascadeShadowConfigBuilder {
        minimum_distance: crate::camera::NEAR_M,
        first_cascade_far_bound: convert::mix(16.0, 300.0, weight),
        maximum_distance: 3000.0,
        ..default()
    }
    .build()
}

fn adapt_scene_to_zoom(
    camera: Query<&OrbitCamera, Changed<Projection>>,
    mut tide: Query<&mut Transform, With<TidePlaneView>>,
    mut lights: Query<&mut CascadeShadowConfig, With<DirectionalLight>>,
) {
    let Ok(camera) = camera.single() else { return };
    let weight = crate::camera::strategy_weight(camera.0.distance);
    for mut plane in &mut tide {
        // Extend the edges past the fog horizon as the player comes down.
        let width = convert::mix(8_000.0, TIDE_SIZE_M.x, weight);
        let depth = convert::mix(8_000.0, TIDE_SIZE_M.z, weight);
        plane.scale = Vec3::new(width / TIDE_SIZE_M.x, 1.0, depth / TIDE_SIZE_M.z);
    }
    for mut cascades in &mut lights {
        *cascades = shadow_cascades(weight);
    }
}

fn spawn_scene(
    game: Res<Match>,
    (flags, look): (Res<GameFlags>, Option<Res<RockLook>>),
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    atlas: Res<DeckAtlas>,
) {
    commands.spawn((
        DespawnOnExit(AppState::Match),
        DirectionalLight {
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-3.0, 5.0, 2.0).looking_at(Vec3::ZERO, Vec3::Y),
        shadow_cascades(1.0),
    ));

    let sim = &game.sim;
    let roots = spawn_sections(
        &mut commands,
        sim,
        &mut meshes,
        &mut materials,
        flags.0.fade_rock,
        look.as_deref().copied().unwrap_or_default(),
        atlas.0.as_ref(),
    );
    spawn_parts(&mut commands, sim, &mut meshes, &mut materials, &roots);
    spawn_tide(&mut commands, sim, &mut meshes, &mut materials);
}

fn spawn_sections(
    commands: &mut Commands,
    sim: &Sim,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    fade_rock: bool,
    look: RockLook,
    atlas: Option<&Handle<Image>>,
) -> Vec<Entity> {
    let rock_material = materials.add(terrain_material(ROCK_COLOR, fade_rock));
    sim.sections()
        .iter()
        .map(|section| {
            let island = &sim.islands()[usize::from(section.island.0)];
            let slab = convert::section_slab(island, section);
            let [x, y, z] = slab.centre;
            let [width, thickness, depth] = slab.size;
            let mut deck_material = terrain_material(deck_color(island), fade_rock);
            deck_material.perceptual_roughness = 0.82;
            let deck_material = materials.add(deck_material);
            // A custom map can have a section only two cells deep.
            let rock_width = (width - 2.0 * ROCK_INSET_M).max(ROCK_INSET_M);
            let rock_depth = (depth - 2.0 * ROCK_INSET_M).max(ROCK_INSET_M);
            commands
                .spawn((
                    DespawnOnExit(AppState::Match),
                    SectionView(section.id),
                    DeckSurface {
                        island: island.id,
                        centre: Vec2::new(
                            x - convert::metres(island.centre.x),
                            z - convert::metres(island.centre.y),
                        ),
                        half: Vec2::new(width, depth) * 0.5,
                    },
                    Transform::from_xyz(x, y + thickness / 2.0, z),
                    Visibility::Inherited,
                ))
                .with_children(|parts| {
                    let mut plate = parts.spawn((
                        DeckPlate,
                        Mesh3d(meshes.add(deck::mesh(slab.size, section.half))),
                        MeshMaterial3d(deck_material),
                        Transform::from_xyz(0.0, -thickness / 2.0, 0.0),
                    ));
                    if let Some(atlas) = atlas {
                        plate.insert(deck::PendingAtlas(atlas.clone()));
                    }
                    let size = Vec3::new(rock_width, ROCK_BOTTOM_M - thickness, rock_depth);
                    let body = match look {
                        RockLook::Torn if island.name == "Vigil" => rock::mesh(
                            size,
                            section.half,
                            sim.data().balance.fall.underside_drop_m as f32,
                        ),
                        _ => Mesh::from(Cuboid::from_size(size)),
                    };
                    parts.spawn((
                        RockView(section.id),
                        Mesh3d(meshes.add(body)),
                        MeshMaterial3d(rock_material.clone()),
                        Transform::from_xyz(0.0, -(ROCK_BOTTOM_M + thickness) / 2.0, 0.0),
                    ));
                })
                .id()
        })
        .collect()
}

fn spawn_parts(
    commands: &mut Commands,
    sim: &Sim,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    roots: &[Entity],
) {
    let underside_drop = sim.data().balance.fall.underside_drop_m as f32;
    let pylon_mesh = meshes.add(pylon::mesh());
    let core_mesh = meshes.add(Cuboid::from_length(CORE_SIZE_M));
    let pillar_mesh = meshes.add(pillar::mesh(underside_drop));
    let ironcrown = materials.add(IRONCROWN_PYLON);
    let tidewardens = materials.add(TIDEWARDEN_PYLON);
    let neutral = materials.add(NEUTRAL_PYLON);
    let core_material = materials.add(CORE_COLOR);
    let pillar_material = materials.add(PILLAR_COLOR);
    let outcrop_material = materials.add(OUTCROP_COLOR);

    let placement = |section_id: SectionId, pos| {
        let index = usize::from(section_id.0);
        let section = &sim.sections()[index];
        let island = &sim.islands()[usize::from(section.island.0)];
        (roots[index], convert::part_offset(island, section, pos))
    };

    for anchor in sim.anchors() {
        let (root, [x, z]) = placement(anchor.section, anchor.pos);
        let pylon_material = match anchor.holder.map(|seat| sim.player(seat).faction) {
            Some(Faction::Ironcrown) => &ironcrown,
            Some(Faction::Tidewardens) => &tidewardens,
            None => &neutral,
        };
        commands.spawn((
            ChildOf(root),
            PylonView(anchor.id),
            Mesh3d(pylon_mesh.clone()),
            MeshMaterial3d(pylon_material.clone()),
            Transform::from_xyz(x, pylon::HEIGHT_M / 2.0, z),
        ));
        commands.spawn((
            ChildOf(root),
            CoreView(anchor.id),
            Mesh3d(core_mesh.clone()),
            MeshMaterial3d(core_material.clone()),
            Transform::from_xyz(x, -underside_drop + CORE_SIZE_M / 2.0, z),
        ));
    }

    for pillar in sim.pillars() {
        let (root, [x, z]) = placement(pillar.section, pillar.pos);
        commands.spawn((
            ChildOf(root),
            PillarView(pillar.id),
            Mesh3d(pillar_mesh.clone()),
            MeshMaterial3d(pillar_material.clone()),
            Transform::from_xyz(x, -underside_drop / 2.0, z),
        ));
    }

    for outcrop in sim.outcrops() {
        let island = &sim.islands()[usize::from(outcrop.island.0)];
        let (centre, size) = convert::cell_footprint(island, outcrop.cells);
        let (root, [x, z]) = placement(section_of(island, outcrop.cells.min), centre);
        commands.spawn((
            ChildOf(root),
            OutcropView(outcrop.id),
            Mesh3d(meshes.add(outcrop::mesh(
                convert::metres(size.x),
                convert::metres(size.y),
            ))),
            MeshMaterial3d(outcrop_material.clone()),
            Transform::from_xyz(x, 0.0, z),
        ));
    }
}

fn spawn_tide(
    commands: &mut Commands,
    sim: &Sim,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let surface = convert::metres(sim.tide_surface());
    commands.spawn((
        DespawnOnExit(AppState::Match),
        TidePlaneView,
        Mesh3d(meshes.add(Cuboid::from_size(TIDE_SIZE_M))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: TIDE_COLOR,
            alpha_mode: AlphaMode::Blend,
            ..default()
        })),
        Transform::from_xyz(0.0, surface, TIDE_Z_M),
        NotShadowCaster,
    ));

    let line_mesh = meshes.add(Cuboid::new(DROP_LINE_WIDTH_M, 1.0, DROP_LINE_WIDTH_M));
    let line_material = materials.add(StandardMaterial {
        base_color: DROP_LINE_COLOR,
        unlit: true,
        ..default()
    });
    for island in sim.islands() {
        let deck = convert::metres(island.deck_alt);
        let (y, length, visibility) = match convert::drop_line(deck, surface) {
            Some((y, length)) => (y, length, Visibility::Inherited),
            None => (deck, 1.0, Visibility::Hidden),
        };
        let at = Transform::from_xyz(
            convert::metres(island.centre.x),
            y,
            convert::metres(island.centre.y + island.size.y / 2),
        )
        .with_scale(Vec3::new(1.0, length, 1.0));
        commands.spawn((
            DespawnOnExit(AppState::Match),
            DropLineView(island.id),
            Mesh3d(line_mesh.clone()),
            MeshMaterial3d(line_material.clone()),
            at,
            visibility,
            NotShadowCaster,
        ));
    }
}

fn terrain_material(color: Color, fade_rock: bool) -> StandardMaterial {
    if fade_rock {
        StandardMaterial {
            base_color: color.with_alpha(UNDERSIDE_VIEW_ALPHA),
            alpha_mode: AlphaMode::Blend,
            ..default()
        }
    } else {
        color.into()
    }
}

fn deck_color(island: &Island) -> Color {
    match (island.kind, island.home_of) {
        (IslandKind::Flagship, Some(Seat::West)) => WEST_FLAGSHIP,
        (IslandKind::Flagship, Some(Seat::East)) => EAST_FLAGSHIP,
        (IslandKind::Flagship | IslandKind::Plateau, _) => PLATEAU,
        (IslandKind::Spire, _) => SPIRE,
    }
}

#[cfg(test)]
mod tests {
    use bevy::camera::primitives::MeshAabb;

    use super::*;
    use crate::tests::{Scratch, game_app};

    fn scene_app(scratch: &Scratch, flags: &[&str]) -> App {
        let mut app = game_app(scratch, flags);
        app.update();
        app
    }

    fn count<T: Component>(world: &mut World) -> usize {
        world.query::<&T>().iter(world).count()
    }

    fn deck_child(world: &World, root: Entity) -> Entity {
        world
            .get::<Children>(root)
            .unwrap()
            .iter()
            .find(|&child| {
                world.get::<Transform>(child).unwrap().translation == Vec3::new(0.0, -2.0, 0.0)
            })
            .expect("deck plate centred 2 m below the root")
    }

    #[test]
    fn the_section_plates_cover_the_seven_decks_at_their_altitudes() {
        let scratch = Scratch::new("section-plates");
        let mut app = scene_app(&scratch, &[]);
        let world = app.world_mut();
        let mut query = world.query::<(Entity, &SectionView, &Transform)>();
        let mut slabs = query.iter(world).collect::<Vec<_>>();
        slabs.sort_by_key(|(_, view, _)| view.0);
        let meshes = world.resource::<Assets<Mesh>>();

        // Cinder Strait, spec L3969 to L3977, in island ID order.
        let expected = [
            (-600.0, 460.0, 260.0, [-130.0, 0.0, 130.0]),
            (-291.0, 420.0, 150.0, [-75.0, 1.0, 75.0]),
            (-82.0, 380.0, 60.0, [-30.0, 0.0, 30.0]),
            (82.0, 380.0, 60.0, [-30.0, 0.0, 30.0]),
            (291.0, 420.0, 150.0, [-75.0, 1.0, 75.0]),
            (600.0, 400.0, 260.0, [-130.0, 0.0, 130.0]),
            (0.0, 340.0, 150.0, [130.0, 206.0, 280.0]),
        ];
        assert_eq!(slabs.len(), 2 * expected.len());
        for (index, (entity, view, root)) in slabs.into_iter().enumerate() {
            assert_eq!(view.0, SectionId(u8::try_from(index).unwrap()));
            let (x, top, width, edges) = expected[index / 2];
            let half = index % 2;
            let child = deck_child(world, entity);
            let mesh = world.get::<Mesh3d>(child).unwrap();
            let bounds = meshes.get(&mesh.0).unwrap().get_aabb().unwrap();
            let at = world.get::<GlobalTransform>(child).unwrap().translation();
            assert_eq!(root.translation.y, top);
            assert_eq!([at.x, at.y + bounds.max().y], [x, top]);
            assert_eq!(
                [at.z + bounds.min().z, at.z + bounds.max().z],
                [edges[half], edges[half + 1]]
            );
            assert_eq!(
                [2.0 * bounds.half_extents.x, 2.0 * bounds.half_extents.y],
                [width, 4.0]
            );
        }
    }

    #[test] // Req 107
    fn the_scene_has_one_view_per_section_and_per_part() {
        let scratch = Scratch::new("strait-counts");
        let mut app = scene_app(&scratch, &[]);
        let world = app.world_mut();
        assert_eq!(count::<SectionView>(world), 14);
        assert_eq!(count::<RockView>(world), 14);
        assert_eq!(count::<PylonView>(world), 16);
        assert_eq!(count::<CoreView>(world), 16);
        assert_eq!(count::<PillarView>(world), 28);
        assert_eq!(count::<OutcropView>(world), 18);
        assert_eq!(count::<DropLineView>(world), 7);
        assert_eq!(count::<TidePlaneView>(world), 1);
    }

    fn assert_parents<T: Component>(
        world: &mut World,
        section_for: impl Fn(&T, &Sim) -> SectionId,
    ) {
        let mut query = world.query::<(&T, Option<&ChildOf>)>();
        let sim = &world.resource::<Match>().sim;
        for (view, parent) in query.iter(world) {
            let parent = parent.expect("the part has a parent").parent();
            assert_eq!(
                world.get::<SectionView>(parent).unwrap().0,
                section_for(view, sim)
            );
        }
    }

    #[test]
    fn every_part_is_a_child_of_its_sections_view() {
        let scratch = Scratch::new("strait-part-parents");
        let mut app = scene_app(&scratch, &[]);
        let world = app.world_mut();
        assert_parents::<PylonView>(world, |PylonView(id), sim| {
            sim.anchors()[usize::from(id.0)].section
        });
        assert_parents::<CoreView>(world, |CoreView(id), sim| {
            sim.anchors()[usize::from(id.0)].section
        });
        assert_parents::<PillarView>(world, |PillarView(id), sim| {
            sim.pillars()[usize::from(id.0)].section
        });
        assert_parents::<RockView>(world, |view, _| view.0);
    }

    #[test]
    fn pylons_share_one_mesh_and_keep_their_footings_on_the_deck_as_it_leans() {
        let scratch = Scratch::new("strait-pylon-footings");
        let scenario = scratch.0.join("lean.ron");
        // Lose one of Bellwether's north pillars to tilt the deck under its Pylon.
        let hits = (100..=820)
            .step_by(80)
            .map(|tick| format!("(tick: {tick}, target: Pillar(4), hp: 160, by: West),"))
            .collect::<String>();
        std::fs::write(&scenario, format!("(hits: [{hits}])")).unwrap();
        let mut app = game_app(&scratch, &["--scenario", scenario.to_str().unwrap()]);
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::ZERO,
        ));
        app.update();
        let sim = &mut app.world_mut().resource_mut::<Match>().sim;
        while sim.tick() < 901 {
            sim.step(&[]);
        }
        app.update();

        let world = app.world_mut();
        let mut query =
            world.query_filtered::<(&ChildOf, &GlobalTransform, &Mesh3d), With<PylonView>>();
        let mut pylons = query.iter(world).peekable();
        let (_, _, first_mesh) = pylons.peek().unwrap();
        let shared = first_mesh.0.id();
        let meshes = world.resource::<Assets<Mesh>>();
        let mesh = meshes.get(shared).unwrap();
        let base_y = mesh.get_aabb().unwrap().min().y;
        let positions = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let mut saw_lean = false;
        for (parent, global, handle) in pylons {
            assert_eq!(handle.0.id(), shared);
            let deck = deck_child(world, parent.parent());
            let deck_pose = world.get::<GlobalTransform>(deck).unwrap();
            let deck_mesh = meshes.get(&world.get::<Mesh3d>(deck).unwrap().0).unwrap();
            let bounds = deck_mesh.get_aabb().unwrap();
            let to_deck = deck_pose.affine().inverse() * global.affine();
            for &point in positions.iter().filter(|point| point[1] == base_y) {
                let foot = to_deck.transform_point3(Vec3::from_array(point));
                assert!((foot.y - bounds.max().y).abs() < 0.001);
                assert!((bounds.min().x..=bounds.max().x).contains(&foot.x));
                assert!((bounds.min().z..=bounds.max().z).contains(&foot.z));
            }
            let up = deck_pose.affine().transform_vector3(Vec3::Y);
            saw_lean |= !up.abs_diff_eq(Vec3::Y, 0.001);
        }
        assert!(saw_lean, "the test must include a Pylon on a leaning deck");
    }

    #[test]
    fn outcrop_meshes_fill_their_footprints_and_follow_the_owning_section() {
        let scratch = Scratch::new("strait-outcrop-meshes");
        let scenario = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../data/scenarios/sink_flood_and_fall.ron"
        );
        let mut app = game_app(&scratch, &["--scenario", scenario]);
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::ZERO,
        ));
        app.update();
        // Vigil's south section leans after its first pillar is lost on tick 900.
        {
            let sim = &mut app.world_mut().resource_mut::<Match>().sim;
            while sim.tick() < 901 {
                sim.step(&[]);
            }
        }
        app.update();

        let world = app.world_mut();
        let mut query = world.query::<(
            &OutcropView,
            &ChildOf,
            &Transform,
            &GlobalTransform,
            &Mesh3d,
        )>();
        let sim = &world.resource::<Match>().sim;
        let meshes = world.resource::<Assets<Mesh>>();
        let mut views = query.iter(world).collect::<Vec<_>>();
        views.sort_by_key(|(view, ..)| view.0);
        assert_eq!(views.len(), sim.outcrops().len());
        let mut saw_lean = false;
        for ((view, parent, local, global, handle), rock) in views.into_iter().zip(sim.outcrops()) {
            assert_eq!(view.0, rock.id);
            let island = &sim.islands()[usize::from(rock.island.0)];
            let section_id = section_of(island, rock.cells.min);
            let section = &sim.sections()[usize::from(section_id.0)];
            let parent = parent.parent();
            assert_eq!(world.get::<SectionView>(parent).unwrap().0, section_id);
            let (centre, size) = convert::cell_footprint(island, rock.cells);
            let [x, z] = convert::part_offset(island, section, centre);
            assert_eq!(local.translation, Vec3::new(x, 0.0, z));
            let bounds = meshes.get(&handle.0).unwrap().get_aabb().unwrap();
            assert_eq!(
                [
                    bounds.min().y,
                    bounds.max().y,
                    2.0 * bounds.half_extents.x,
                    2.0 * bounds.half_extents.z
                ],
                [0.0, 2.5, convert::metres(size.x), convert::metres(size.y)],
            );

            let support = world.get::<GlobalTransform>(parent).unwrap();
            let foot = support.transform_point(local.translation);
            let up = support.transform_point(local.translation + Vec3::Y) - foot;
            assert!(global.translation().abs_diff_eq(foot, 0.001));
            assert!((global.transform_point(Vec3::Y) - foot).abs_diff_eq(up, 0.001));
            saw_lean |= !up.abs_diff_eq(Vec3::Y, 0.001);
        }
        assert!(
            saw_lean,
            "the test should include an outcrop on a leaning section"
        );
    }

    #[test]
    fn pillars_reach_the_deck_from_the_underside_floor_without_caps() {
        let scratch = Scratch::new("strait-pillar-mesh");
        let mut app = scene_app(&scratch, &[]);
        let world = app.world_mut();
        let mut pillars = world.query_filtered::<(&Mesh3d, &Transform), With<PillarView>>();
        let meshes = world.resource::<Assets<Mesh>>();
        let sim = &world.resource::<Match>().sim;
        let floor_y = -(sim.data().balance.fall.underside_drop_m as f32);
        assert!(pillars.iter(world).next().is_some());
        for (handle, at) in pillars.iter(world) {
            let mesh = meshes.get(&handle.0).unwrap();
            let bounds = mesh.get_aabb().unwrap();
            assert_eq!(at.translation.y + bounds.min().y, floor_y);
            assert_eq!(at.translation.y + bounds.max().y, 0.0);

            let normals = mesh.attribute(Mesh::ATTRIBUTE_NORMAL).unwrap();
            assert!(
                normals
                    .as_float3()
                    .unwrap()
                    .iter()
                    .all(|normal| normal[1].abs() < f32::EPSILON),
                "pillars should have only side vertices"
            );
        }
    }

    #[test]
    fn pillars_share_one_mesh_and_stay_aligned_to_their_sections_after_lean() {
        let scratch = Scratch::new("strait-pillar-alignment");
        let scenario = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../data/scenarios/sink_flood_and_fall.ron"
        );
        let mut app = game_app(&scratch, &["--scenario", scenario]);
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::ZERO,
        ));
        app.update();
        {
            let sim = &mut app.world_mut().resource_mut::<Match>().sim;
            while sim.tick() < 901 {
                sim.step(&[]);
            }
        }
        app.update();

        let world = app.world_mut();
        let mut query = world.query::<(&PillarView, &ChildOf, &GlobalTransform, &Mesh3d)>();
        let mut pillars = query.iter(world).peekable();
        let (_, _, _, first_mesh) = pillars.peek().unwrap();
        let shared = first_mesh.0.id();
        let meshes = world.resource::<Assets<Mesh>>();
        let bounds = meshes.get(shared).unwrap().get_aabb().unwrap();
        let sim = &world.resource::<Match>().sim;
        let floor_y = -(sim.data().balance.fall.underside_drop_m as f32);
        let mut saw_lean = false;
        for (PillarView(id), parent, global, handle) in pillars {
            assert_eq!(handle.0.id(), shared);
            let pillar = &sim.pillars()[usize::from(id.0)];
            let section = &sim.sections()[usize::from(pillar.section.0)];
            let island = &sim.islands()[usize::from(section.island.0)];
            let [x, z] = convert::part_offset(island, section, pillar.pos);
            let parent = parent.parent();
            assert_eq!(world.get::<SectionView>(parent).unwrap().0, section.id);
            let support = world.get::<GlobalTransform>(parent).unwrap();
            for (rim_y, support_y) in [(bounds.min().y, floor_y), (bounds.max().y, 0.0)] {
                let rim = global.transform_point(Vec3::Y * rim_y);
                let expected = support.transform_point(Vec3::new(x, support_y, z));
                assert!(rim.abs_diff_eq(expected, 0.001));
            }
            let up = support.affine().transform_vector3(Vec3::Y);
            saw_lean |= !up.abs_diff_eq(Vec3::Y, 0.001);
        }
        assert!(
            saw_lean,
            "the test must include a pillar on a leaning section"
        );
    }

    #[test]
    fn the_tide_and_drop_lines_spawn_at_the_starting_surface() {
        let scratch = Scratch::new("strait-tide-start");
        let peak = scratch.0.join("peak.ron");
        std::fs::write(&peak, "(start_tick: 3600)").unwrap();
        for (flags, surface) in [
            (&[][..], 120.0),
            (&["--scenario", peak.to_str().unwrap()][..], 360.0),
        ] {
            let mut app = scene_app(&scratch, flags);
            let world = app.world_mut();
            let mut plane = world.query_filtered::<&Transform, With<TidePlaneView>>();
            assert_eq!(
                plane.single(world).unwrap().translation,
                Vec3::new(0.0, surface, 60.0)
            );

            let mut lines = world.query::<(&DropLineView, &Transform, &Visibility)>();
            let sim = &world.resource::<Match>().sim;
            for (DropLineView(id), at, visibility) in lines.iter(world) {
                let island = &sim.islands()[usize::from(id.0)];
                let deck = convert::metres(island.deck_alt);
                if deck <= surface {
                    assert_eq!(*visibility, Visibility::Hidden);
                } else {
                    assert_eq!(*visibility, Visibility::Inherited);
                    assert_eq!(at.translation.y + at.scale.y / 2.0, deck);
                    assert_eq!(at.translation.y - at.scale.y / 2.0, surface);
                }
                assert_eq!(at.translation.x, convert::metres(island.centre.x));
                assert_eq!(
                    at.translation.z,
                    convert::metres(island.centre.y + island.size.y / 2)
                );
                assert_eq!([at.scale.x, at.scale.z], [1.0, 1.0]);
            }
        }
    }

    fn material(world: &World, entity: Entity) -> &StandardMaterial {
        let handle = world
            .get::<MeshMaterial3d<StandardMaterial>>(entity)
            .unwrap();
        world
            .resource::<Assets<StandardMaterial>>()
            .get(&handle.0)
            .unwrap()
    }

    #[test]
    fn pylons_share_materials_by_holder_faction_with_a_separate_neutral_material() {
        let scratch = Scratch::new("strait-pylon-colours");
        let scenario = scratch.0.join("holders.ron");
        // Bellwether's Pylons are held by opposing factions, while Vigil's is unheld.
        std::fs::write(&scenario, "(holders: [(4, West), (5, East)])").unwrap();
        let mut app = scene_app(&scratch, &["--scenario", scenario.to_str().unwrap()]);
        let world = app.world_mut();
        let mut pylons = world.query::<(&PylonView, &MeshMaterial3d<StandardMaterial>)>();
        let materials = world.resource::<Assets<StandardMaterial>>();
        for (ids, expected) in [
            ([0, 4], IRONCROWN_PYLON),
            ([5, 10], TIDEWARDEN_PYLON),
            ([6, 7], NEUTRAL_PYLON),
        ] {
            let [first, second] = ids.map(|id| {
                let (_, material) = pylons
                    .iter(world)
                    .find(|(view, _)| view.0 == AnchorId(id))
                    .unwrap();
                material.0.id()
            });
            assert_eq!(first, second, "Pylons {ids:?}");
            let paint = materials.get(first).unwrap();
            assert_eq!(paint.base_color, expected, "Pylons {ids:?}");
            assert_eq!(paint.alpha_mode, AlphaMode::Opaque);
        }
    }

    #[test]
    fn torn_rock_requires_both_playtest_and_an_explicit_opt_in() {
        let torn = Some(std::ffi::OsStr::new("torn"));
        assert_eq!(RockLook::select(false, torn), RockLook::Box);
        assert_eq!(RockLook::select(true, None), RockLook::Box);
        assert_eq!(RockLook::select(true, torn), RockLook::Torn);
        assert_eq!(
            RockLook::select(true, Some("unknown".as_ref())),
            RockLook::Box
        );
    }

    #[test]
    fn fade_rock_makes_decks_and_rock_translucent_and_leaves_pillars_opaque() {
        for (flags, mode, alpha) in [
            (&[][..], AlphaMode::Opaque, 1.0),
            (&["--fade-rock"][..], AlphaMode::Blend, 0.25),
        ] {
            let scratch = Scratch::new(&format!("strait-materials-{alpha}"));
            let mut app = game_app(&scratch, flags);
            app.insert_resource(RockLook::Torn);
            app.update();
            let world = app.world_mut();
            let mut sections = world.query_filtered::<Entity, With<SectionView>>();
            let mut rocks = world.query::<(Entity, &RockView)>();
            let mut pillars = world.query_filtered::<Entity, With<PillarView>>();
            for root in sections.iter(world) {
                let deck = deck_child(world, root);
                let section = world.get::<SectionView>(root).unwrap().0;
                let sim = &world.resource::<Match>().sim;
                let island = sim.sections()[usize::from(section.0)].island;
                let tint = deck_color(&sim.islands()[usize::from(island.0)]);
                let material = material(world, deck);
                assert_eq!(material.base_color, tint.with_alpha(alpha));
                assert_eq!(material.alpha_mode, mode);
                assert!(material.base_color_texture.is_none());
                assert!(world.get::<deck::PendingAtlas>(deck).is_none());
            }
            assert_eq!(rocks.iter(world).count(), 14);
            let mut vigil = Vec::new();
            for (entity, view) in rocks.iter(world) {
                let material = material(world, entity);
                assert_eq!(material.base_color, ROCK_COLOR.with_alpha(alpha));
                assert_eq!(material.alpha_mode, mode);
                assert_eq!(material.base_color.alpha(), alpha);
                if matches!(view.0, SectionId(4 | 5)) {
                    vigil.push(view.0);
                    let handle = world.get::<Mesh3d>(entity).unwrap();
                    let body = world.resource::<Assets<Mesh>>().get(&handle.0).unwrap();
                    let sim = &world.resource::<Match>().sim;
                    rock::tests::assert_torn(sim, view.0, body);
                }
            }
            vigil.sort();
            assert_eq!(vigil, [SectionId(4), SectionId(5)]);
            for entity in pillars.iter(world) {
                let material = material(world, entity);
                assert_eq!(material.alpha_mode, AlphaMode::Opaque);
                assert_eq!(material.base_color.alpha(), 1.0);
            }
        }
    }
}
