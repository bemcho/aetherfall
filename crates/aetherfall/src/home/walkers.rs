//! The walkers on the stair-streets and at the Bench halls (V2 L1524, L1529). They share one mesh
//! and six cloak materials, so Bevy draws them as instances, and they walk in Home time.

use std::f32::consts::TAU;

use af_home::{ids::BenchId, time::tick_of_day};
use bevy::{
    asset::RenderAssetUsages,
    light::NotShadowCaster,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use gt_settings::settings_closed;

use super::{
    HomeScene, HomeSystems,
    crowd::{HallCrew, hall_crew, hall_point, segment_of, street_point, visible_walkers},
    driver::{HomeGame, HomeLook, HomeSpeed},
    layout::{Place, TableLayout},
};
use crate::{AppState, pause::pause_closed};

// The stair-street strips' height, `STAIR_STRIP_HEIGHT_M` in `scene.rs`.
const STREET_TOP_M: f32 = 1.0;

// The figure is one unit tall and stands on its origin; a walker scales it to its height.
const CLOAK_RADIUS: f32 = 0.28;
const CLOAK_TOP: f32 = 0.82;
const HEAD_RADIUS: f32 = 0.11;
const HEAD_BOTTOM: f32 = 0.74;
const HEAD_MIDDLE: f32 = 0.88;

/// A walker on the stair-streets, by its number.
#[derive(Component)]
pub struct StreetWalker(pub u16);

/// A walker at a Bench hall.
#[derive(Component)]
pub struct HallWalker {
    pub bench: BenchId,
    pub slot: u8,
}

/// Seconds of Home walking time.
#[derive(Resource, Default)]
pub struct WalkClock(pub f32);

/// The mesh every walker shares, and one cloak for each of `table.ron`'s `faction_colours`.
#[derive(Resource)]
pub struct WalkerAssets {
    pub mesh: Handle<Mesh>,
    pub cloaks: Vec<Handle<StandardMaterial>>,
}

impl WalkerAssets {
    fn new(
        table: &TableLayout,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
    ) -> Self {
        Self {
            mesh: meshes.add(walker_mesh()),
            cloaks: table
                .faction_colours
                .iter()
                .map(|(_, [red, green, blue])| materials.add(Color::srgb(*red, *green, *blue)))
                .collect(),
        }
    }

    /// A walker's body, hidden until it is placed.
    fn figure(&self, cloak: usize, height_m: f32) -> impl Bundle {
        (
            Mesh3d(self.mesh.clone()),
            MeshMaterial3d(self.cloaks[cloak].clone()),
            Transform::from_scale(Vec3::splat(height_m)),
            Visibility::Hidden,
            NotShadowCaster,
            Pickable::IGNORE,
        )
    }
}

/// Spawns the walkers with the Home scene, then walks them in `HomeSystems::Sync`. The walking
/// clock stops with the Home clock: while paused, at an open card and behind the menus.
pub fn add_walkers(app: &mut App) {
    app.init_resource::<WalkClock>()
        .add_systems(
            OnEnter(AppState::Home),
            spawn_walkers.run_if(resource_exists::<HomeGame>),
        )
        .add_systems(
            Update,
            (
                advance_walk_clock
                    .run_if(pause_closed)
                    .run_if(settings_closed()),
                (place_street_walkers, place_hall_walkers),
            )
                .chain()
                .in_set(HomeSystems::Sync)
                .run_if(resource_exists::<HomeGame>),
        );
}

fn spawn_walkers(
    mut commands: Commands,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let table = &look.table;
    let rules = &table.walkers;
    let height_m = rules.height_m();
    let assets = WalkerAssets::new(table, &mut meshes, &mut materials);
    commands
        .spawn((HomeScene, Transform::IDENTITY, Visibility::Inherited))
        .with_children(|crowd| {
            for walker in 0..rules.count {
                let cloak = usize::from(walker) % assets.cloaks.len();
                crowd.spawn((StreetWalker(walker), assets.figure(cloak, height_m)));
            }
            for bench in &game.sim.ledger().benches {
                for slot in 0..rules.per_hall {
                    crowd.spawn((
                        HallWalker {
                            bench: bench.id,
                            slot,
                        },
                        assets.figure(table.hall_crew_cloak(), height_m),
                    ));
                }
            }
        });
    commands.insert_resource(assets);
}

fn advance_walk_clock(time: Res<Time<Virtual>>, game: Res<HomeGame>, mut clock: ResMut<WalkClock>) {
    clock.0 += time.delta_secs() * walking_pace(&game);
}

/// How many seconds the walkers walk in one second of app time.
fn walking_pace(game: &HomeGame) -> f32 {
    let sim = &game.sim;
    if sim.blocked() || sim.ledger().closed {
        return 0.0;
    }
    match game.speed {
        HomeSpeed::Paused => 0.0,
        HomeSpeed::One => 1.0,
        HomeSpeed::Three => sim.data().clock.fast_multiplier as f32,
    }
}

fn place_street_walkers(
    clock: Res<WalkClock>,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    mut walkers: Query<(&StreetWalker, &mut Transform, &mut Visibility)>,
) {
    let table = &look.table;
    let rules = &table.walkers;
    let shown = visible_walkers(rules, game.sim.phase(), tick_of_day(game.sim.tick()));
    let altitude = table.deck.top_alt_m as f32 + STREET_TOP_M;
    for (&StreetWalker(walker), transform, mut visibility) in &mut walkers {
        visibility.set_if_neq(shown_if(walker < shown));
        let segment = table.stair_segments[segment_of(walker, table.stair_segments.len())];
        let [a, b] = segment.map(|end| end.map(|metres| metres as f32));
        let at = street_point(a, b, walker, clock.0, rules.speed_m_s());
        stand_at(transform, at, altitude);
    }
}

fn place_hall_walkers(
    clock: Res<WalkClock>,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    mut walkers: Query<(&HallWalker, &mut Transform, &mut Visibility)>,
) {
    let table = &look.table;
    let rules = &table.walkers;
    let altitude = table.deck.top_alt_m as f32;
    for (walker, transform, mut visibility) in &mut walkers {
        let crew = hall_crew(&game.sim.ledger().benches[usize::from(walker.bench.0)]);
        visibility.set_if_neq(shown_if(crew != HallCrew::Away));
        let hall = table.place_box(Place::BenchHall(walker.bench));
        let [width, depth, _] = hall.size_m;
        let at = hall_point(
            hall.centre_m.map(|metres| metres as f32),
            [width, depth].map(|metres| metres as f32),
            rules.hall_loop_offset_m as f32,
            walker.slot,
            rules.per_hall,
            clock.0,
            rules.speed_m_s(),
            crew == HallCrew::Working,
        );
        stand_at(transform, at, altitude);
    }
}

fn shown_if(shown: bool) -> Visibility {
    if shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    }
}

/// Moves a walker to a map point, leaving the transform of one that stands still unchanged.
fn stand_at(mut transform: Mut<Transform>, [east, south]: [f32; 2], altitude: f32) {
    let foot = Vec3::new(east, altitude, south);
    if transform.translation != foot {
        transform.translation = foot;
    }
}

/// A cloaked figure one unit tall: a four-sided pyramid with its base, and a three-sided double
/// pyramid for the head; 12 triangles.
pub fn walker_mesh() -> Mesh {
    let hem = ring::<4>(CLOAK_RADIUS, 0.0);
    let brow = ring::<3>(HEAD_RADIUS, HEAD_MIDDLE);
    let mut brow_from_below = brow;
    brow_from_below.reverse();

    let mut triangles = vec![[hem[0], hem[1], hem[2]], [hem[0], hem[2], hem[3]]];
    triangles.extend(sides(hem, Vec3::Y * CLOAK_TOP));
    triangles.extend(sides(brow, Vec3::Y));
    triangles.extend(sides(brow_from_below, Vec3::Y * HEAD_BOTTOM));

    // No corner is shared, so each face keeps its own flat normal.
    let corners: Vec<Vec3> = triangles.into_flattened();
    let indices = (0..).take(corners.len()).collect();
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, corners)
    .with_computed_flat_normals()
    .with_inserted_indices(Indices::U16(indices))
}

/// `N` corners round the Y axis at `height`, clockwise seen from above.
fn ring<const N: usize>(radius: f32, height: f32) -> [Vec3; N] {
    std::array::from_fn(|corner| {
        let (south, east) = (corner as f32 / N as f32 * TAU).sin_cos();
        Vec3::new(east * radius, height, south * radius)
    })
}

/// The sides of a pyramid from `base` up to `apex`, facing out. For an apex below the base, the
/// base is given in reverse.
fn sides<const N: usize>(base: [Vec3; N], apex: Vec3) -> [[Vec3; 3]; N] {
    std::array::from_fn(|corner| [base[corner], apex, base[(corner + 1) % N]])
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use af_home::{
        ledger::{Away, AwayReason},
        sim::HomeSim,
        testkit::{from_state, home, start_day1, state_of},
    };

    use super::*;
    use crate::{
        home::{home_app_mounting, live_home_app, scene::StairSegment},
        tests::Scratch,
    };

    /// Home on day 1 with its start card answered and Long Count on Bench 1, paused.
    fn day_one_app() -> App {
        home_app_mounting(day_one(), add_walkers)
    }

    fn day_one() -> HomeSim {
        let mut sim = home();
        start_day1(&mut sim);
        sim
    }

    fn set_speed(app: &mut App, speed: HomeSpeed) {
        app.world_mut().resource_mut::<HomeGame>().speed = speed;
    }

    fn walked_s(app: &App) -> f32 {
        app.world().resource::<WalkClock>().0
    }

    fn count<C: Component>(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query_filtered::<(), With<C>>().iter(world).count()
    }

    type AnyWalker = Or<(With<StreetWalker>, With<HallWalker>)>;

    fn walker_transforms(app: &mut App) -> Vec<Transform> {
        let world = app.world_mut();
        world
            .query_filtered::<&Transform, AnyWalker>()
            .iter(world)
            .copied()
            .collect()
    }

    fn hall_visibilities(app: &mut App, bench: BenchId) -> Vec<Visibility> {
        let world = app.world_mut();
        world
            .query::<(&HallWalker, &Visibility)>()
            .iter(world)
            .filter(|(walker, _)| walker.bench == bench)
            .map(|(_, visibility)| *visibility)
            .collect()
    }

    #[test]
    fn the_walker_figure_has_12_triangles() {
        assert_eq!(walker_mesh().indices().unwrap().len(), 36);
    }

    #[test]
    fn the_walker_figure_is_one_unit_tall_and_faces_out() {
        let mesh = walker_mesh();
        let corners = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let heights = corners.iter().map(|corner| corner[1]);
        assert_eq!(heights.clone().fold(f32::INFINITY, f32::min), 0.0);
        assert_eq!(heights.fold(f32::NEG_INFINITY, f32::max), 1.0);

        let triangles: Vec<[Vec3; 3]> = corners
            .as_chunks()
            .0
            .iter()
            .map(|triangle| triangle.map(Vec3::from))
            .collect();
        let cloak_centre = Vec3::Y * CLOAK_TOP * 0.25;
        let head_centre = Vec3::Y * HEAD_MIDDLE;
        for (index, [a, b, c]) in triangles.into_iter().enumerate() {
            let inside = if index < 6 { cloak_centre } else { head_centre };
            let normal = (b - a).cross(c - a);
            assert!(normal.dot(a - inside) > 0.0, "triangle {index} faces in");
        }
    }

    #[test]
    fn the_table_has_200_street_walkers_and_12_per_bench_hall() {
        let mut app = day_one_app();
        let world = app.world_mut();

        let mut numbers: Vec<u16> = world
            .query::<&StreetWalker>()
            .iter(world)
            .map(|walker| walker.0)
            .collect();
        numbers.sort_unstable();
        assert!(numbers.into_iter().eq(0..200)); // V2 L1529

        let mut crews: Vec<(u8, u8)> = world
            .query::<&HallWalker>()
            .iter(world)
            .map(|walker| (walker.bench.0, walker.slot))
            .collect();
        crews.sort_unstable();
        let expected = (0..2).flat_map(|bench| (0..12).map(move |slot| (bench, slot)));
        assert!(crews.into_iter().eq(expected)); // V2 L1524
    }

    #[test]
    fn every_walker_shares_one_mesh_and_at_most_six_materials() {
        let mut app = day_one_app();
        let world = app.world_mut();
        let mut bodies = world.query_filtered::<(
            &Mesh3d,
            &MeshMaterial3d<StandardMaterial>,
            Has<NotShadowCaster>,
        ), AnyWalker>();
        let mut meshes = HashSet::new();
        let mut materials = HashSet::new();
        for (mesh, material, casts_no_shadow) in bodies.iter(world) {
            meshes.insert(mesh.0.id());
            materials.insert(material.0.id());
            assert!(casts_no_shadow);
        }
        assert_eq!(bodies.iter(world).count(), 224);
        assert_eq!(meshes.len(), 1);
        assert_eq!(materials.len(), 6);
    }

    #[test]
    fn the_hall_crews_wear_the_tidewardens_rust() {
        let mut app = day_one_app();
        let world = app.world_mut();
        let mut cloaks =
            world.query_filtered::<&MeshMaterial3d<StandardMaterial>, With<HallWalker>>();
        let materials = world.resource::<Assets<StandardMaterial>>();
        for cloak in cloaks.iter(world) {
            let colour = materials.get(&cloak.0).unwrap().base_color.to_srgba();
            assert_eq!(colour.to_hex(), "#B5542D");
        }
    }

    #[test]
    fn a_paused_home_freezes_the_walkers() {
        let mut app = day_one_app();
        let before = walker_transforms(&mut app);
        set_speed(&mut app, HomeSpeed::One);
        app.update();
        let walking = walker_transforms(&mut app);
        assert_ne!(walking, before);

        set_speed(&mut app, HomeSpeed::Paused);
        let clock = walked_s(&app);
        for _ in 0..20 {
            app.update();
            assert_eq!(walked_s(&app), clock);
            assert_eq!(walker_transforms(&mut app), walking);
        }
    }

    #[test]
    fn an_open_card_freezes_the_walkers() {
        let mut sim = home();
        sim.step(&[]);
        assert!(sim.blocked(), "the start card holds the clock");
        let mut app = home_app_mounting(sim, add_walkers);
        set_speed(&mut app, HomeSpeed::One);
        let clock = walked_s(&app);
        for _ in 0..20 {
            app.update();
        }
        assert_eq!(walked_s(&app), clock);
    }

    #[test]
    fn three_times_speed_walks_three_times_as_far() {
        let mut app = day_one_app();
        let mut walked_at = |speed| {
            set_speed(&mut app, speed);
            let before = walked_s(&app);
            app.update();
            walked_s(&app) - before
        };
        let slow = walked_at(HomeSpeed::One);
        let fast = walked_at(HomeSpeed::Three);
        assert!(slow > 0.0);
        assert!((fast - slow * 3.0).abs() < 1e-4, "{slow} then {fast}");
    }

    #[test]
    fn an_away_bench_hides_its_hall_walkers() {
        // The nursing answer that sends a Bench away is M17 Task 3's; the ledger stands in for it.
        let sim = day_one();
        let mut state = state_of(&sim);
        state.ledger.benches[1].away = Some(Away {
            back_on: 4,
            reason: AwayReason::Nursing,
            pay_on_return: 0,
        });
        let away = from_state(sim.data().clone(), sim.setup().clone(), state);
        let mut app = home_app_mounting(away, add_walkers);
        app.update();

        assert_eq!(
            hall_visibilities(&mut app, BenchId(0)),
            [Visibility::Inherited; 12]
        );
        assert_eq!(
            hall_visibilities(&mut app, BenchId(1)),
            [Visibility::Hidden; 12]
        );
    }

    #[test]
    fn only_the_phases_share_of_the_street_walkers_shows() {
        let mut app = day_one_app();
        app.update();
        let look = app.world().resource::<HomeLook>();
        let sim = &app.world().resource::<HomeGame>().sim;
        let shown = visible_walkers(&look.table.walkers, sim.phase(), tick_of_day(sim.tick()));
        assert!((1..200).contains(&shown));
        let world = app.world_mut();
        for (walker, visibility) in world.query::<(&StreetWalker, &Visibility)>().iter(world) {
            assert_eq!(*visibility, shown_if(walker.0 < shown), "{}", walker.0);
        }
    }

    #[test]
    fn home_stands_its_street_walkers_on_the_strips_and_its_crews_on_the_deck() {
        let scratch = Scratch::new("home-walkers");
        let mut app = live_home_app(&scratch, |_| {});
        assert_eq!(count::<StreetWalker>(&mut app), 200);
        assert_eq!(count::<HallWalker>(&mut app), 24);

        let deck_top = app.world().resource::<HomeLook>().table.deck.top_alt_m as f32;
        let world = app.world_mut();
        let strip = world
            .query_filtered::<&Transform, With<StairSegment>>()
            .iter(world)
            .next()
            .unwrap();
        let strip_top = strip.translation.y + strip.scale.y * 0.5;
        for foot in world
            .query_filtered::<&Transform, With<StreetWalker>>()
            .iter(world)
        {
            assert_eq!(foot.translation.y, strip_top);
        }
        for foot in world
            .query_filtered::<&Transform, With<HallWalker>>()
            .iter(world)
        {
            assert_eq!(foot.translation.y, deck_top);
        }
    }

    #[test]
    fn the_walkers_leave_with_the_home_scene() {
        let mut app = day_one_app();
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Menu);
        app.update();
        assert_eq!(count::<StreetWalker>(&mut app), 0);
        assert_eq!(count::<HallWalker>(&mut app), 0);
    }
}
