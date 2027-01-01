//! The towers as the walk meets them. `the_player_goes_up_and_down_the_real_towers` needs the city's own
//! door leaves (`AETHERFALL_CITY_DIR`) and walk cells (`AETHERFALL_WALK_CELLS`).

mod sight;

use std::time::{Duration, Instant};

use bevy::{
    camera::visibility::RenderLayers,
    ecs::system::RunSystemOnce,
    tasks::{AsyncComputeTaskPool, TaskPool, block_on},
};

use super::{
    super::{
        city_doors,
        ground::{CityPins, Ground},
        rooms::House,
        solid::Square,
        stone::{Footing, Stone},
        walker::{ANY_VELOCITY, Posture, Steering, WalkRules, Walker, yaw_of},
    },
    *,
};
use crate::home::{cover_map::CoverMap, layout::builtin_table, text::HomeText};

const WEST: usize = 0;

fn world() -> World {
    furnished(World::new())
}

fn furnished(mut world: World) -> World {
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
    let size = Aabb::from_min_max(Vec3::ZERO, Vec3::splat(UNITS_PER_M));
    let surface = (
        Mesh3d::default(),
        Visibility::default(),
        size,
        ChildOf(node),
    );
    let surface = world.spawn(surface).id();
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
    let outside = "tower-50-outside";
    let [near_side, far_side, step, high_step] =
        [outside, outside, "tower-50-step-01", "tower-50-step-60"]
            .map(|name| node(&mut world, name));
    let root_m = root_m(&world);
    for ([_, surface], south_m) in [(near_side, 1.5), (far_side, -1.5)] {
        let place = in_the_world(WEST, root_m, Vec3::new(0., 2., south_m));
        world.get_mut::<Transform>(surface).unwrap().translation = place;
    }
    world.run_system_once(know_the_pieces).unwrap();
    assert!(world.resource::<LanternTowers>().0[WEST].is_there);
    assert_eq!(world.get::<Part>(step[0]).unwrap().height_m, 1.);
    assert!(world.get::<NotShadowCaster>(step[1]).is_some());
    assert!(world.get::<NotShadowCaster>(near_side[1]).is_none());
    let places = [[-0.5, 0.2, 0.4], [-0.5, 1.8, 0.4], [0., 2., 5.]];
    let sight = Sight::new(places.map(Vec3::from_array), Look::Shut.opened());
    for (look, wanted) in [
        (Look::Shut, [true, true, false, false]),
        (Look::Whole, [true, true, true, true]),
        (Look::CutOpen(sight), [false, true, true, false]),
        (Look::Shut, [true, true, false, false]),
    ] {
        world.insert_resource(Looks([look, Look::Shut]));
        world.run_system_once(show).unwrap();
        let seen =
            [near_side, far_side, step, high_step].map(|piece| is_in_the_picture(&world, piece));
        assert_eq!(seen, wanted, "{look:?}");
        for part in near_side {
            let shown = Some(&Visibility::default());
            assert_eq!(world.get(part), shown, "what is hidden throws no shadow");
        }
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
    towers.0[WEST].cut_open_over_m = Some(OVER_THE_FLOOR_M);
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
    let at = Vec3::new;
    let through = crossing(0., [at(-6.4, 2., 0.), at(6.4, 2., 0.)]).unwrap();
    assert!((through[0] - 0.25).abs() < 1e-4 && (through[1] - 0.75).abs() < 1e-4);
    let inside = [at(0., 2., 0.), at(1., 3., 0.)];
    assert_eq!(crossing(0., inside), Some([0., 1.]));
    assert_eq!(crossing(0., [at(-6., 2., 4.), at(6., 2., 4.)]), None);
    assert_eq!(crossing(0., [at(-6., 16., 0.), at(6., 16., 0.)]), None);
    let from_above = crossing(0., [at(0., 20., 0.), at(0., 10., 0.)]).unwrap();
    assert!((from_above[0] - 0.5).abs() < 1e-4 && from_above[1] == 1.);
    let sinks = crossing(1., [at(0., 3., 0.), at(0., -1., 0.)]).unwrap();
    assert!(sinks[0] == 0. && (sinks[1] - 0.5).abs() < 1e-4);
}

/// Fails if somebody who looks up has the eye under the pond, or under the floor they stand on.
#[test]
fn the_floor_under_the_player_stops_an_eye_that_looks_up() {
    for (tower, floor_m) in [(0, 0.), (1, 0.), (0, 3.3), (1, pieces::FLOOR_M)] {
        let mut world = world();
        let root_m = root_m(&world);
        let feet = in_the_world(tower, root_m, Vec3::new(0., floor_m, 0.6));
        world.resource_mut::<LanternTowers>().0[tower].is_there = true;
        world.insert_resource(OnFoot::at(feet, Vec2::ZERO));
        world.run_system_once(cut_open_for_the_player).unwrap();
        let floor = |from: Vec3, to: Vec3| {
            let share = (feet.y - from.y) / (to.y - from.y);
            if (0. ..1.).contains(&share) {
                share
            } else {
                1.
            }
        };
        let eyes = feet + Vec3::Y * 1.77 * UNITS_PER_M;
        let wanted = eyes + Vec3::new(0., -3.7, 3.4) * UNITS_PER_M;
        let towers = world.resource::<LanternTowers>();
        let eye = eyes.lerp(wanted, towers.way_through(root_m, [eyes, wanted], floor));
        let over_the_floor_m = (eye.y - feet.y) / UNITS_PER_M;
        assert!(
            (-1e-3..0.2).contains(&over_the_floor_m),
            "{over_the_floor_m} m over the floor at {floor_m} m"
        );
    }
}

/// So near, all of the tower is drawn.
#[test]
fn an_eye_as_near_as_the_players_own_does_not_go_into_the_wall() {
    let at = |south_m: f32| in_the_world(WEST, 0., Vec3::new(0., 1.6, south_m));
    let wall = |_: Vec3, _: Vec3| 0.4;
    assert_eq!(cut_open().way_through(0., [at(0.8), at(1.3)], wall), 0.4);
    assert_eq!(cut_open().way_through(0., [at(0.8), at(1.6)], wall), 1.);

    // Somebody lies by the wall and looks up: the floor lets the eye only 0.5 m far.
    let lying = at(0.8) - Vec3::Y * 1.25 * UNITS_PER_M;
    let wanted = lying + Vec3::new(0., -2.3, 4.4) * UNITS_PER_M;
    let floor_behind_the_wall = |from: Vec3, _: Vec3| if from == lying { 0.06 } else { 0. };
    let way = cut_open().way_through(0., [lying, wanted], floor_behind_the_wall);
    assert_eq!(way, 0.06);
}

fn is_lit(world: &mut World) -> [bool; 2] {
    let mut lights = world.query::<(&PointLight, &Transform, &Visibility)>();
    let root_m = root_m(world);
    [0, 1].map(|tower| {
        let is_on = |(_, at, seen): (&PointLight, &Transform, &Visibility)| {
            about_the_axis(tower, root_m, at.translation).length() < 15.
                && *seen != Visibility::Hidden
        };
        lights.iter(world).filter(|&light| is_on(light)).count() == 3
    })
}

/// One walk out of the west tower: in it, out with its wall behind, and out with nothing behind.
#[test]
fn a_tower_stays_open_and_lit_until_nothing_of_it_stands_before_the_eye() {
    let mut world = world();
    let root_m = root_m(&world);
    let at = |x: f32, y: f32, z: f32| in_the_world(WEST, root_m, Vec3::new(x, y, z));
    world.resource_mut::<LanternTowers>().0[WEST].is_there = true;
    world.insert_resource(Stone::Square(Square::flat(at(0., 0., 0.))));
    world.init_resource::<House>();
    world.init_resource::<CoverMap>();
    world.resource_mut::<MovingSolids>().set(
        "the tower's wall",
        vec![MovingBox {
            placed: Transform::from_translation(at(0., 2., -1.2)),
            half: Vec3::new(1.2, 2., 0.1) * UNITS_PER_M,
            velocity: Vec3::ZERO,
            spin_rad_s: 0.,
            carries: false,
        }],
    );
    world.insert_resource(OnFoot::at(at(0., 0., 0.5), Vec2::ZERO));
    world.run_system_once(lamps::hang).unwrap();
    let camera = world
        .spawn((OrbitCamera::default(), Transform::default()))
        .id();
    for (case, feet_south_m, eye_south_m, is_open) in [
        ("inside, the eye behind its wall", 0.5, -4.5, true),
        ("out of the door, its wall between", 2.5, -2.5, true),
        ("before it, looking at it", 2.5, 7.5, false),
        ("still before it", 2.5, -2.5, false),
    ] {
        world.insert_resource(OnFoot::at(at(0., 0., feet_south_m), Vec2::ZERO));
        let mut eye = world.entity_mut(camera);
        eye.get_mut::<Transform>().unwrap().translation = at(0., 2.5, eye_south_m);
        let mut orbit = eye.get_mut::<OrbitCamera>().unwrap();
        orbit.0.focus = at(0., 1.6, feet_south_m).to_array();
        orbit.0.distance = 5. * UNITS_PER_M;
        world.run_system_once(cut_open_for_the_player).unwrap();
        world.run_system_once(close_behind_the_player).unwrap();
        world.run_system_once(look).unwrap();
        world.run_system_once(lamps::light_who_is_inside).unwrap();
        let looks = world.resource::<Looks>().0;
        assert_eq!(matches!(looks[WEST], Look::CutOpen(_)), is_open, "{case}");
        assert_eq!(looks[1], Look::Shut, "{case}");
        assert_eq!(is_lit(&mut world), [is_open, false], "{case}");
    }
}

#[test]
fn the_next_walk_begins_with_both_towers_shut_and_dark() {
    let mut world = world();
    let feet = in_the_world(WEST, root_m(&world), Vec3::new(0., 0., 0.5));
    world.resource_mut::<LanternTowers>().0[WEST].is_there = true;
    world.insert_resource(OnFoot::at(feet, Vec2::ZERO));
    world.run_system_once(lamps::hang).unwrap();
    world.run_system_once(cut_open_for_the_player).unwrap();
    assert!(world.resource::<LanternTowers>().reach_m().is_some());

    world.remove_resource::<OnFoot>();
    world.run_system_once(close_after_the_walk).unwrap();
    assert_eq!(world.resource::<LanternTowers>().reach_m(), None);
    world.run_system_once(look).unwrap();
    world.run_system_once(lamps::take_down).unwrap();
    assert_eq!(world.resource::<Looks>().0, [Look::Shut; 2]);
    assert_eq!(world.query::<&PointLight>().iter(&world).count(), 0);
}

/// Fails if one of these is lost: then a tower is open, shut or dark one picture too late.
#[test]
fn a_tower_opens_before_the_eye_is_placed_and_closes_after_it() {
    fn between() {}
    fn has_an_order(app: &mut App) -> bool {
        app.world_mut()
            .schedule_scope(PostUpdate, |world, picture| {
                picture.initialize(world).is_ok()
            })
    }
    let with = |breaks: fn(&mut App)| {
        let mut app = App::new();
        app.add_systems(PostUpdate, eye::place);
        add(&mut app);
        breaks(&mut app);
        has_an_order(&mut app)
    };
    assert!(with(|_| {}));
    // Each fits only if the two are not in order.
    let needs: [fn(&mut App); 5] = [
        |app| {
            app.add_systems(
                PostUpdate,
                between.after(look).before(close_behind_the_player),
            );
        },
        |app| {
            app.add_systems(
                PostUpdate,
                between.after(eye::place).before(cut_open_for_the_player),
            );
        },
        |app| {
            app.add_systems(
                PostUpdate,
                between.after(close_behind_the_player).before(eye::place),
            );
        },
        |app| {
            app.add_systems(
                PostUpdate,
                between.after(show).before(close_behind_the_player),
            );
        },
        |app| {
            app.add_systems(
                PostUpdate,
                between
                    .after(lamps::light_who_is_inside)
                    .before(close_behind_the_player),
            );
        },
    ];
    for (number, need) in needs.into_iter().enumerate() {
        assert!(!with(need), "order {number} is lost");
    }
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

/// From the bank of each pond to the tower's door, in the city's units: a place on land, where the way
/// meets the bank, and the middle of each stepping stone.
const WAYS_OVER_THE_WATER: [&[[f32; 2]]; 2] = [
    &[
        [-20.2, 267.4],
        [-22.5, 266.5],
        [-23.38, 266.13],
        [-25.13, 265.35],
        [-26.85, 264.51],
        [-28.53, 263.59],
        [-30.15, 262.59],
        [-31.71, 261.47],
        [-33.16, 260.23],
        [-34.48, 258.83],
        [-35.56, 257.26],
    ],
    &[
        [27.4, 270.3],
        [29.8, 269.5],
        [30.74, 269.19],
        [32.6, 268.47],
        [34.4, 267.61],
        [36.1, 266.58],
        [37.67, 265.34],
        [39.02, 263.89],
        [40.09, 262.2],
        [40.79, 260.35],
        [41.12, 258.38],
        [41.11, 256.39],
    ],
];

/// A walk with the keys of a player who looks where they go.
struct Climb {
    world: World,
    stone: Stone,
    tower: usize,
}

impl Climb {
    const HZ: f32 = 60.;

    fn on_the_bank(tower: usize) -> Self {
        let root_m = builtin_table().root_height_m();
        let mut world = furnished(city_doors::tests::installed("detail", root_m));
        world.resource_mut::<LanternTowers>().0[tower].is_there = true;
        let [x, z] = WAYS_OVER_THE_WATER[tower][0];
        let bank = Vec3::new(x, root_m, z);
        let mut stone = the_citys_stone(root_m);
        read_on(&mut stone, bank, Vec2::NEG_Y);
        let (height, _) = stone.floor(bank, 3., 3.).expect("a floor on the bank");
        world.insert_resource(OnFoot {
            active: true,
            ..OnFoot::at(bank.with_y(height), Vec2::ZERO)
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
        let stone = &mut self.stone;
        self.world
            .resource_scope(|world, mut solids: Mut<MovingSolids>| {
                let mut walk = world.resource_mut::<OnFoot>();
                read_on(stone, walk.feet(), way);
                let solid = solids.around(walk.feet(), &*stone);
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
        self.go_straight_to(pieces::place(turn, from_axis_m));
    }

    fn go_over_the_water(&mut self, way: impl Iterator<Item = &'static [f32; 2]>) {
        for &[x, z] in way {
            self.go_straight_to(about_the_axis(self.tower, 0., Vec3::new(x, 0., z)).xz());
        }
    }

    fn go_straight_to(&mut self, goal: Vec2) {
        for _ in 0..(6. * Self::HZ) as usize {
            let way = goal - self.feet_m().xz();
            if way.length() < 0.15 {
                return;
            }
            self.picture(way);
        }
        panic!("stuck at {} on the way to {goal}", self.feet_m());
    }
}

fn the_citys_stone(root_m: f32) -> Stone {
    let cells = std::env::var_os("AETHERFALL_WALK_CELLS").expect("the cells of a city with stairs");
    AsyncComputeTaskPool::get_or_init(TaskPool::default);
    Stone::City(block_on(Ground::open(cells.into(), CityPins::installed(), root_m)).unwrap())
}

/// Waits for the cells under and before the feet. In the game they are read while the walk goes on.
fn read_on(stone: &mut Stone, feet: Vec3, way: Vec2) {
    let Stone::City(ground) = stone else {
        panic!("only the city's stone is read on the way");
    };
    let ahead = way.normalize_or_zero() * UNITS_PER_M;
    let begun = Instant::now();
    ground.hold_around(feet, way);
    while !ground.is_held_at(&[feet, feet + Vec3::new(ahead.x, 0., ahead.y)]) {
        assert!(begun.elapsed().as_secs() < 30, "the cells do not come");
        std::thread::yield_now();
        ground.hold_around(feet, way);
    }
}

/// Fails if the water's edge closes the way over the stones, if the city's house doors do not take the
/// foot door in, if something stands on the stair, or if either door does not let the player through.
#[test]
#[ignore = "needs a city with the towers' stairs in AETHERFALL_CITY_DIR and AETHERFALL_WALK_CELLS"]
fn the_player_goes_up_and_down_the_real_towers() {
    const ON_THE_STAIR_M: f32 = 0.65;
    for tower in [0, 1] {
        let mut climb = Climb::on_the_bank(tower);
        let doors = climb.world.resource::<CityDoors>();
        assert!(doors.available(FOOT_DOORS[tower]) && doors.is_shut(FOOT_DOORS[tower]));
        climb.go_over_the_water(WAYS_OVER_THE_WATER[tower].iter());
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
        climb.go_over_the_water(WAYS_OVER_THE_WATER[tower].iter().rev());
    }
}

/// Fails if the dry strip over the stones is so wide that the feet come into the water beside it.
#[test]
#[ignore = "needs a city with the towers' stairs in AETHERFALL_WALK_CELLS"]
fn nobody_gets_off_the_stones_into_the_water() {
    let walks = Steering {
        forward: 1.,
        ..default()
    };
    let runs = Steering {
        runs: true,
        ..walks
    };
    let jumps = Steering {
        jumps: true,
        ..runs
    };
    let rules = WalkRules::trial();
    let root_m = builtin_table().root_height_m();
    for way in WAYS_OVER_THE_WATER {
        let mut city = the_citys_stone(root_m);
        let mut is_by_the_water = false;
        for &[x, z] in &way[1..] {
            let stone = Vec3::new(x, root_m, z);
            read_on(&mut city, stone, Vec2::NEG_Y);
            let (height, _) = city.floor(stone, 1.5, 1.5).expect("a stone");
            let from = stone.with_y(height);
            for sixteenth in 0..16_u8 {
                let heading = Vec2::from_angle(f32::from(sixteenth) * std::f32::consts::FRAC_PI_8);
                let beside = from + Vec3::new(heading.x, 0., heading.y) * rules.scale.metres(0.9);
                is_by_the_water |= city.is_in_deep_water(beside, rules.limits());
                for first in [walks, runs, jumps] {
                    push_off(&city, from, heading, first, &rules);
                }
            }
        }
        assert!(is_by_the_water, "this city has no deep water by the stones");
    }
}

/// Two and a half seconds straight on, with a jump twice a second for whoever jumps.
fn push_off(city: &Stone, from: Vec3, heading: Vec2, keys: Steering, rules: &WalkRules) {
    const PICTURE_S: f32 = 1. / 60.;
    let yaw = yaw_of(heading);
    let mut walker = Walker {
        feet: from,
        facing: yaw,
        ..default()
    };
    for picture in 0..150 {
        let now = Steering {
            jumps: keys.jumps && picture % 30 == 8,
            ..keys
        };
        walker.follow_keys(now, yaw, city, rules);
        let way = walker.pace(now, yaw, ANY_VELOCITY, rules, PICTURE_S);
        walker.step(city, way, rules, PICTURE_S);
        assert!(
            matches!(walker.posture, Posture::InTheAir(_))
                || !city.is_in_deep_water(walker.feet, rules.limits()),
            "in the water at {} from {from}, heading {heading}, {keys:?}",
            walker.feet
        );
    }
}
