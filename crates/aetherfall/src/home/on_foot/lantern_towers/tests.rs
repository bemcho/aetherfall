//! The towers as the walk meets them. `the_player_goes_up_and_down_the_real_tower` needs the city's own
//! files: a folder with `modules/detail` in `AETHERFALL_CITY_DIR`.

use std::time::Duration;

use bevy::{camera::visibility::RenderLayers, ecs::system::RunSystemOnce};
use gt_collision::SolidMesh;

use super::{
    super::{
        city_doors,
        walker::{ANY_VELOCITY, Steering, yaw_of},
    },
    *,
};
use crate::home::{layout::builtin_table, text::HomeText};

const WEST: usize = 0;

fn world() -> World {
    let mut world = World::new();
    world.insert_resource(HomeLook {
        table: builtin_table(),
        text: HomeText::builtin().expect("Home's words"),
    });
    world.init_resource::<LanternTowers>();
    world.init_resource::<Looks>();
    world.init_resource::<MovingSolids>();
    world.init_resource::<Time<Virtual>>();
    world
}

fn root_m(world: &World) -> f32 {
    world.resource::<HomeLook>().table.root_height_m()
}

fn node(world: &mut World, name: &str) -> [Entity; 2] {
    let node = world
        .spawn((
            Name::new(name.to_owned()),
            Transform::default(),
            Visibility::default(),
        ))
        .id();
    let surface = world.spawn((Mesh3d::default(), ChildOf(node))).id();
    [node, surface]
}

fn is_in_the_picture(world: &World, [node, surface]: [Entity; 2]) -> bool {
    let layers = world.get::<RenderLayers>(surface).cloned();
    *world.get::<Visibility>(node).unwrap() != Visibility::Hidden
        && layers
            .unwrap_or_default()
            .intersects(&RenderLayers::default())
}

#[test]
fn the_inside_is_drawn_only_when_somebody_can_see_it() {
    let mut world = world();
    let [outside, step, high_step] = ["tower-50-outside", "tower-50-step-01", "tower-50-step-60"]
        .map(|name| node(&mut world, name));
    world.run_system_once(know_the_pieces).unwrap();
    assert!(world.resource::<LanternTowers>().0[WEST].is_there);
    assert!(world.get::<NotShadowCaster>(step[1]).is_some());
    assert!(world.get::<NotShadowCaster>(outside[1]).is_none());
    let sight = Sight {
        feet: Vec3::new(-0.5, 0.2, 0.4),
        eye: Vec3::new(0., 2., 5.),
    };
    for (look, wanted) in [
        (Look::Shut, [true, false, false]),
        (Look::Whole, [true, true, true]),
        (Look::CutOpen(sight), [false, true, false]),
        (Look::Shut, [true, false, false]),
    ] {
        world.insert_resource(Looks([look, Look::Shut]));
        world.run_system_once(show).unwrap();
        let seen = [outside, step, high_step].map(|piece| is_in_the_picture(&world, piece));
        assert_eq!(seen, wanted, "{look:?}");
        assert_eq!(
            world.get(outside[0]),
            Some(&Visibility::default()),
            "a hidden node throws no shadow"
        );
    }
}

/// Fails if the towers' code changes the walk in a city that has no stair in them.
#[test]
fn a_city_without_the_pieces_stays_as_it_is() {
    let mut world = world();
    node(&mut world, "tower-50-outside");
    world.run_system_once(know_the_pieces).unwrap();
    let middle = in_the_world(WEST, root_m(&world), Vec3::ZERO);
    world.insert_resource(OnFoot::at(middle, Vec2::ZERO));
    world.run_system_once(cut_open_for_the_player).unwrap();
    world.run_system_once(open_the_terrace_doors).unwrap();
    let towers = world.resource::<LanternTowers>();
    assert_eq!(towers.reach_m(), None);
    let way = |_: Vec3, _: Vec3| 0.3;
    assert_eq!(towers.way_through(0., [middle, middle + Vec3::X], way), 0.3);
    let solids = world.resource::<MovingSolids>();
    assert_eq!(solids.ball_way(middle, middle + Vec3::X * 20., 0.2), 1.);
}

fn cut_open() -> LanternTowers {
    let mut towers = LanternTowers::default();
    towers.0[WEST].is_there = true;
    towers.0[WEST].is_cut_open = true;
    towers
}

#[test]
fn a_cut_open_tower_does_not_stop_the_eye_but_what_is_behind_it_does() {
    let towers = cut_open();
    let at = |east_m: f32| in_the_world(WEST, 0., Vec3::new(east_m, 1.5, 0.));
    // A wall in the world at `east_m`.
    let wall = |east_m: f32| {
        move |from: Vec3, to: Vec3| {
            let share = (at(east_m).x - from.x) / (to.x - from.x);
            if (0. ..1.).contains(&share) {
                share
            } else {
                1.
            }
        }
    };
    let free = |from: f32, to: f32, wall_at: f32| {
        towers.way_through(0., [at(from), at(to)], wall(wall_at))
    };
    assert_eq!(free(0., 5., 1.05), 1., "the tower's own wall");
    assert!((free(0., 5., 4.) - 0.8).abs() < 1e-4, "a rock behind it");
    assert_eq!(free(-4., 4., 0.), 1., "somebody who has come out behind it");
    assert!((free(-5., 5., -4.) - 0.1).abs() < 1e-4, "a rock before it");
    assert_eq!(free(5., 9., 7.), 0.5, "a way that does not meet the tower");
}

#[test]
fn both_ends_of_the_way_through_a_tower_lie_round_it() {
    let at = |x: f32, y: f32, z: f32| in_the_world(WEST, 7., Vec3::new(x, y, z));
    let through = crossing(WEST, 7., [at(-6.4, 2., 0.), at(6.4, 2., 0.)]).unwrap();
    assert!((through[0] - 0.25).abs() < 1e-4 && (through[1] - 0.75).abs() < 1e-4);
    assert_eq!(
        crossing(WEST, 7., [at(0., 2., 0.), at(1., 3., 0.)]),
        Some([0., 1.])
    );
    assert_eq!(crossing(WEST, 7., [at(-6., 2., 4.), at(6., 2., 4.)]), None);
    assert_eq!(
        crossing(WEST, 7., [at(-6., 16., 0.), at(6., 16., 0.)]),
        None
    );
    let from_above = crossing(WEST, 7., [at(0., 20., 0.), at(0., 10., 0.)]).unwrap();
    assert!((from_above[0] - 0.5).abs() < 1e-4 && from_above[1] == 1.);
}

/// Fails if a half turns about its own node, or leaves its place in the shut ring.
#[test]
fn the_halves_of_the_terrace_door_go_round_the_towers_axis() {
    let mut world = world();
    let root_m = root_m(&world);
    let stands = Transform::from_xyz(-30., root_m + 4., 262.);
    let model = world.spawn((stands, GlobalTransform::from(stands))).id();
    let [half, _] = node(&mut world, "tower-50-terrace-door-west");
    world.entity_mut(half).insert(ChildOf(model));
    node(&mut world, "tower-50-step-01");
    world.run_system_once(know_the_pieces).unwrap();
    world.run_system_once(place_the_terrace_doors).unwrap();
    assert_eq!(world.get(half), Some(&Transform::IDENTITY));

    let edge_m = Vec3::new(0., 11., -1.41);
    let in_the_file = in_the_world(WEST, root_m, edge_m) - stands.translation;
    let feet = in_the_world(WEST, root_m, Vec3::new(0., pieces::FLOOR_M, -0.6));
    world.insert_resource(OnFoot {
        active: true,
        ..OnFoot::at(feet, Vec2::ZERO)
    });
    for _ in 0..60 {
        advance(&mut world, Duration::from_millis(20));
        world.run_system_once(open_the_terrace_doors).unwrap();
        world.run_system_once(place_the_terrace_doors).unwrap();
    }
    let gone = *world.get::<Transform>(half).unwrap() * in_the_file + stands.translation;
    let wanted = world.resource::<LanternTowers>().0[WEST]
        .terrace
        .half_at(pieces::Side::West)
        * edge_m;
    assert!(wanted.x < -0.7);
    assert!(
        about_the_axis(WEST, root_m, gone).abs_diff_eq(wanted, 1e-3),
        "{gone}"
    );
}

fn advance(world: &mut World, time: Duration) {
    world.resource_mut::<Time<Virtual>>().advance_by(time);
}

/// What stops a body in the city's own file of a tower with the ground about it, both doors left out.
fn real_stone(tower: usize, root_m: f32) -> SolidMesh {
    let city = std::env::var_os("AETHERFALL_CITY_DIR").expect("a city with the stairs");
    let file = ["rc-50-west-stair-lantern", "rc-58-east-stair-lantern"][tower];
    let path = std::path::Path::new(&city).join(format!("modules/detail/{file}.glb"));
    let bytes = std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let model = bevy::gltf::gltf::Gltf::from_slice_without_validation(&bytes).unwrap();
    let mut faces: Vec<[Vec3; 3]> = Vec::new();
    let (mut middle, mut sill) = (None, None);
    for node in model.nodes() {
        let part = Part::named(node.name().unwrap());
        if matches!(
            part.map(|part| part.piece),
            Some(Piece::TerraceDoor(_) | Piece::Lamp(_))
        ) {
            continue;
        }
        let solid = node.mesh().unwrap().primitives().filter(|surface| {
            let name = surface.material().name().unwrap().to_lowercase();
            !["water", "glass", "moss"]
                .iter()
                .any(|soft| name.contains(soft))
        });
        let of_the_node: Vec<_> = solid
            .flat_map(|surface| triangles(&surface, model.blob.as_deref().unwrap()))
            .collect();
        let corners = || of_the_node.iter().flatten().copied();
        let (low, high) = (
            corners().fold(Vec3::INFINITY, Vec3::min),
            corners().fold(Vec3::NEG_INFINITY, Vec3::max),
        );
        match part.map(|part| part.piece) {
            Some(Piece::Column { ring: 5 }) => middle = Some(low.midpoint(high)),
            Some(Piece::Foot) => sill = Some(high.y),
            _ => {}
        }
        faces.extend(of_the_node);
    }
    let axis = middle
        .expect("a column")
        .with_y(sill.expect("a floor at the foot"));
    let to_the_city = in_the_world(tower, root_m, Vec3::ZERO) - axis;
    for corner in faces.iter_mut().flatten() {
        *corner += to_the_city;
    }
    SolidMesh::new(&faces).expect("a tower is solid")
}

fn triangles(surface: &bevy::gltf::gltf::Primitive, blob: &[u8]) -> Vec<[Vec3; 3]> {
    let reader = surface.reader(|_| Some(blob));
    let places: Vec<Vec3> = reader.read_positions().unwrap().map(Vec3::from).collect();
    let corners: Vec<Vec3> = reader
        .read_indices()
        .unwrap()
        .into_u32()
        .map(|corner| places[corner as usize])
        .collect();
    corners.as_chunks::<3>().0.to_vec()
}

/// A walk with the keys of a player who looks where they go.
struct Climb {
    world: World,
    stone: SolidMesh,
    tower: usize,
}

impl Climb {
    const HZ: f32 = 60.;

    fn before_the_door(tower: usize) -> Self {
        let mut world = world();
        world.resource_mut::<LanternTowers>().0[tower].is_there = true;
        let root_m = root_m(&world);
        let stone = real_stone(tower, root_m);
        let sill = in_the_world(tower, root_m, Vec3::new(0., 0.01, 1.6));
        city_doors::tests::pair(&mut world, FOOT_DOORS[tower], sill, 0., 0.74);
        city_doors::tests::install_into(&mut world);
        let before = in_the_world(tower, root_m, Vec3::new(0., 0., 2.6));
        let (height, _) = stone
            .floor(before, 1.5, 1.5)
            .expect("a floor before the door");
        world.insert_resource(OnFoot {
            active: true,
            ..OnFoot::at(before.with_y(height), Vec2::ZERO)
        });
        Self {
            world,
            stone,
            tower,
        }
    }

    fn feet_m(&self) -> Vec3 {
        let root_m = root_m(&self.world);
        about_the_axis(self.tower, root_m, self.world.resource::<OnFoot>().feet())
    }

    fn picture(&mut self, way: Vec2) {
        city_doors::tests::advance(&mut self.world, 1. / Self::HZ);
        self.world.run_system_once(open_the_terrace_doors).unwrap();
        self.world.run_system_once(cut_open_for_the_player).unwrap();
        let stone = &self.stone;
        self.world
            .resource_scope(|world, mut solids: Mut<MovingSolids>| {
                let mut walk = world.resource_mut::<OnFoot>();
                let solid = solids.around(walk.feet(), stone);
                walk.go_along(&solid);
                let (rules, yaw) = (walk.rules, yaw_of(way));
                let keys = Steering {
                    forward: 1.,
                    ..default()
                };
                walk.walker.follow_keys(keys, yaw, &solid, &rules);
                let step = walk
                    .walker
                    .pace(keys, yaw, ANY_VELOCITY, &rules, 1. / Self::HZ);
                walk.walker.step(&solid, step, &rules, 1. / Self::HZ);
                solids.settle();
            });
    }

    fn go_to(&mut self, turn: f32, from_axis_m: f32) {
        let goal = pieces::place(turn, from_axis_m);
        for _ in 0..(6. * Self::HZ) as usize {
            let way = goal - self.feet_m().xz();
            if way.length() < 0.15 {
                return;
            }
            self.picture(way);
        }
        panic!(
            "stuck at {} on the way to {turn} deg, {from_axis_m} m",
            self.feet_m()
        );
    }
}

/// Fails if the city's house doors do not take the foot door in, if something stands on the stair, or
/// if either door does not let the player through.
#[test]
#[ignore = "needs a city with the towers' stairs in AETHERFALL_CITY_DIR"]
fn the_player_goes_up_and_down_the_real_towers() {
    const ON_THE_STAIR_M: f32 = 0.65;
    for tower in [0, 1] {
        let mut climb = Climb::before_the_door(tower);
        let doors = climb.world.resource::<CityDoors>();
        assert!(doors.available(FOOT_DOORS[tower]) && doors.is_shut(FOOT_DOORS[tower]));
        climb.go_to(0., 1.);
        assert!(
            climb
                .world
                .resource::<CityDoors>()
                .is_open(FOOT_DOORS[tower])
        );
        assert_eq!(
            climb.world.resource::<LanternTowers>().reach_m(),
            Some(REACH_M)
        );
        for step in 1..=60 {
            climb.go_to(pieces::turn_of(step), ON_THE_STAIR_M);
        }
        climb.go_to(180., ON_THE_STAIR_M);
        assert!((climb.feet_m().y - pieces::FLOOR_M).abs() < 0.05);
        for turn in [
            180., 195., 210., 225., 240., 255., 240., 225., 210., 195., 180.,
        ] {
            climb.go_to(turn, 1.75);
        }
        climb.go_to(180., ON_THE_STAIR_M);
        for step in (1..=60).rev() {
            climb.go_to(pieces::turn_of(step), ON_THE_STAIR_M);
        }
        climb.go_to(0., 1.);
        climb.go_to(0., 2.5);
        assert!(climb.feet_m().y.abs() < 0.5, "{}", climb.feet_m());
    }
}
