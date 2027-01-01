//! The made-up house: a front across the way north with a gateway in it, and a hall behind.

use super::super::super::{
    solid::{Extent, Square},
    stone::ClimbCheck,
    walker::WalkRules,
};
use super::*;
use crate::home::layout::builtin_table;

const ROOMS_FILE: &str = "rooms.solid";
const GLASS: f32 = 20.;
const BODY_HEIGHT: f32 = 6.;
/// The walk, the run and 7.5 real metres a second, at 20 pictures a second.
const SPEEDS: [f32; 3] = [0.21, RUN, ROLL];

/// What a house's rooms reach over, heights from the city's root.
#[derive(Clone, Copy)]
pub(in super::super::super) struct Reach {
    low: Vec3,
    high: Vec3,
}

pub(in super::super::super) const HOUSE: Reach = Reach {
    low: Vec3::new(11., 0., 4.),
    high: Vec3::new(21., 6., 22.),
};
/// It reaches north of the lobby, past the broad way's east wall.
const DEEP_HOUSE: Reach = Reach {
    low: Vec3::new(11., 0., -60.),
    high: Vec3::new(21., 9., 22.),
};

/// The front of the house, its gateway between x = 14 and 18.
fn front() -> Vec<Face> {
    let mut faces = wall(at(-10., GLASS), Vec3::X * 0.8, 6.);
    faces.extend(wall(at(18., GLASS), Vec3::X, 6.));
    faces
}

/// The walls of the hall: only the rooms' file holds them.
fn hall_walls() -> Vec<Face> {
    let mut faces = wall(at(21., 5.), Vec3::Z * 0.5, 6.);
    faces.extend(wall(at(11., 5.), Vec3::Z * 0.5, 6.));
    faces.extend(wall(at(11., 5.), Vec3::X * THIRD, 6.));
    faces
}

/// The city's stone that stands in the hall, a wall across it and a dais: only the cells hold it.
fn stone_in_the_hall() -> Vec<Face> {
    let dais = |x, z| Vec3::new(x, 0.5, z);
    let mut faces = wall(at(11., 12.), Vec3::X * THIRD, 6.);
    faces.extend(quad(
        dais(13., 14.),
        dais(19., 14.),
        dais(19., 18.),
        dais(13., 18.),
    ));
    faces
}

/// A wall in the square, past all that the rooms' file knows.
fn wall_in_the_square() -> Vec<Face> {
    wall(at(12., 36.), Vec3::X * (8. / 30.), 6.)
}

fn cell_stone() -> Vec<Face> {
    [
        open_country(),
        front(),
        stone_in_the_hall(),
        wall_in_the_square(),
    ]
    .concat()
}

fn rooms_stone() -> Vec<Face> {
    [ground_tiles(0., 28., 2.), front(), hall_walls()].concat()
}

/// What a body shall meet, in one mesh.
fn stone_as_walked() -> Vec<Face> {
    [open_country(), front(), hall_walls(), wall_in_the_square()].concat()
}

/// Writes the rooms' file into a baked city and names it in the index, as the baker does.
pub(in super::super::super) fn add_rooms(scratch: &Scratch, faces: &[Face], reach: Reach) {
    let bytes = packed_apart(faces);
    fs::write(scratch.0.join(ROOMS_FILE), &bytes).unwrap();
    let asked_low = reach.low - Vec3::new(BORDER, BODY_HEIGHT, BORDER);
    let asked_high = reach.high + Vec3::splat(BORDER);
    change_index(scratch, |index| {
        index["rooms"] = json!({
            "file": ROOMS_FILE, "triangles": faces.len(), "bytes": bytes.len(),
            "sha256": sum(&bytes), "walking_sha256": "",
            "low": reach.low.to_array(), "high": reach.high.to_array(), "glass_south": GLASS,
            "asked_low": asked_low.to_array(), "asked_high": asked_high.to_array(),
        });
    });
}

fn baked_house(test: &str, reach: Reach) -> Scratch {
    let scratch = baked(test, &cell_stone());
    add_rooms(&scratch, &rooms_stone(), reach);
    scratch
}

fn house(test: &str) -> (Scratch, Ground) {
    let scratch = baked_house(test, HOUSE);
    let ground = open(&scratch.0).unwrap();
    (scratch, ground)
}

fn solid(faces: &[Face]) -> SolidMesh {
    SolidMesh::new(faces).unwrap()
}

/// Walks each leg, its length in city units, at `speed` units a picture, on the cells and on the
/// one mesh side by side.
fn walk_legs(
    ground: &Ground,
    whole: &SolidMesh,
    start: Vec3,
    speed: f32,
    legs: &[(Vec2, f32)],
) -> Vec3 {
    let pictures: Vec<(Vec2, u8)> = legs
        .iter()
        .map(|&(way, length)| (way * speed, (length / speed).ceil() as u8))
        .collect();
    walk_alike(ground, whole, start, &pictures)
}

#[test]
fn in_through_the_gateway_and_out_again_is_as_on_one_mesh_at_every_speed() {
    let scratch = baked_house("gateway", HOUSE);
    let mut ground = open_at(&scratch.0, HIGH_ROOT).unwrap();
    let raised: Vec<Face> = stone_as_walked()
        .iter()
        .map(|face| face.map(|corner| on_the_grid(corner) + Vec3::Y * HIGH_ROOT))
        .collect();
    let whole = solid(&raised);
    let start = Vec3::new(16., HIGH_ROOT, 30.);
    settle(&mut ground, start);
    let in_and_to_the_wall = [(Vec2::NEG_Y, 22.), (Vec2::X, 6.)];
    let back_out = [(Vec2::new(-1., 1.).normalize(), 5.66), (Vec2::Y, 18.)];

    for speed in SPEEDS {
        let inside = walk_legs(&ground, &whole, start, speed, &in_and_to_the_wall);
        assert!(
            (inside.x - 20.1).abs() < 0.01 && inside.z < 9.,
            "{speed}: {inside}"
        );
        let out = walk_legs(&ground, &whole, inside, speed, &back_out);
        assert!(
            out.z > 29. && (out.y - HIGH_ROOT).abs() < MM,
            "{speed}: {out}"
        );
    }
}

#[test]
fn late_rooms_stop_the_body_before_their_box_and_then_let_it_in() {
    let (_scratch, mut ground) = house("late-rooms");
    let inside = at(16., 22.);
    settle(&mut ground, at(16., 30.));
    ground.held.remove(&Tile::Rooms);
    ground.coming = Some(never_arriving(Tile::Rooms));

    let mut feet = at(16., 30.);
    let mut blocked = false;
    for _ in 0..16 {
        let stepped = ground.step(feet, Vec2::NEG_Y * RUN, BODY, LIMITS);
        (feet, blocked) = (stepped.feet, stepped.blocked);
        ground.hold_around(feet, Vec2::NEG_Y);
        assert!(feet.y > -MM, "under the floor: {feet}");
    }

    assert!(blocked && feet.z > 24. && feet.z < 24. + RUN, "{feet}");
    assert_eq!(ground.state_at(inside), GroundState::Coming);
    assert!(!ground.is_clear(inside, BODY), "the cell must not answer");
    assert_eq!(ground.floor(inside, 1., 1.), None);
    ground.coming = None;
    settle(&mut ground, feet);
    let in_the_hall = walk(&ground, feet, Vec2::NEG_Y * RUN, 12);
    assert!(
        in_the_hall.z < GLASS && in_the_hall.y.abs() < MM,
        "{in_the_hall}"
    );
}

#[test]
fn a_body_leaves_the_rooms_only_onto_a_held_cell() {
    let (_scratch, mut ground) = house("late-square");
    settle(&mut ground, at(16., 12.));
    ground.held.remove(&HOME_TILE);
    ground.coming = Some(never_arriving(HOME_TILE));

    let feet = walk(&ground, at(16., 12.), Vec2::Y * RUN, 30);

    assert!(feet.z <= 24. && feet.z > 24. - RUN, "{feet}");
    assert_eq!(ground.state_at(feet + Vec3::Z * RUN), GroundState::Coming);
}

#[test]
fn in_the_box_only_the_stone_of_the_rooms_is_met() {
    let (_scratch, mut ground) = house("only-rooms");
    settle(&mut ground, at(16., 12.));
    let (at_the_citys_wall, at_the_halls_wall) = (at(16., 12.), at(20.5, 10.));
    let cell = &ground.held[&HOME_TILE].mesh;
    assert!(!cell.is_clear(at_the_citys_wall, BODY) && cell.is_clear(at_the_halls_wall, BODY));

    assert!(ground.is_clear(at_the_citys_wall, BODY));
    assert!(!ground.is_clear(at_the_halls_wall, BODY));
    let (dais, _) = ground.floor(at(16., 16.), 1., 1.).unwrap();
    assert!(dais.abs() < MM, "{dais}");
    let on = ground.step(at(16., 13.5), Vec2::NEG_Y * 3., BODY, LIMITS);
    assert!(!on.blocked && (on.feet.z - 10.5).abs() < 0.01, "{on:?}");
    let against = ground.step(at(19., 10.), Vec2::X * 3., BODY, LIMITS);
    assert!(
        against.blocked && (against.feet.x - 20.1).abs() < 0.01,
        "{against:?}"
    );
}

#[test]
fn a_ball_from_the_hall_meets_the_rooms_in_their_box_and_the_city_behind_it() {
    let (_scratch, mut ground) = house("ball-inside");
    settle(&mut ground, at(16., 12.));
    let person = Vec3::new(16., 1.5, 10.);
    let through_the_citys_wall = Vec3::new(16., 1.5, 14.);

    for (eye, stone) in [
        // The hall's wall at x = 21.
        (Vec3::new(30., 1.5, 10.), 4.7 / 14.),
        // The wall in the square at z = 36.
        (Vec3::new(16., 1.5, 40.), 25.7 / 30.),
    ] {
        let way = ground.ball_way(person, eye, 0.3);
        assert!((way - stone).abs() < 0.01, "{eye}: {way}");
    }
    assert_eq!(ground.ball_way(person, through_the_citys_wall, 0.3), 1.0);
}

#[test]
fn a_ball_from_the_square_meets_the_city_before_the_box_and_the_rooms_in_it() {
    let (_scratch, mut ground) = house("ball-outside");
    settle(&mut ground, at(16., 30.));
    let in_the_hall = Vec3::new(16., 1.5, 10.);

    for (person, stone) in [
        // The hall's wall at x = 21, then the wall in the square at z = 36.
        (Vec3::new(30., 1.5, 10.), 8.7 / 14.),
        (Vec3::new(16., 1.5, 40.), 3.7 / 30.),
    ] {
        let way = ground.ball_way(person, in_the_hall, 0.3);
        assert!((way - stone).abs() < 0.01, "{person}: {way}");
    }
    // The city's wall across the hall stands in the box: it is not met.
    let before_the_gate = Vec3::new(16., 1.5, 30.);
    assert_eq!(ground.ball_way(before_the_gate, in_the_hall, 0.3), 1.0);
}

#[test]
fn a_ball_through_the_whole_box_meets_the_city_on_the_far_side() {
    let (_scratch, mut ground) = house("ball-across");
    settle(&mut ground, at(16., 30.));
    // Over the hall's far wall and through the city's wall in the box, which does not count there.
    let (north, south) = (Vec3::new(16., 7., -4.), Vec3::new(16., 4., 40.));

    let way = ground.ball_way(north, south, 0.3);

    assert!((way - 39.7 / 44.).abs() < 0.01, "{way}");
}

#[test]
fn a_ball_past_the_box_or_along_its_face_goes_all_the_way() {
    let (_scratch, mut ground) = house("ball-past");
    settle(&mut ground, at(16., 30.));

    for (from, to) in [
        (at(16., 50.), at(16., 40.)),
        (at(16., 26.), at(16., 34.)),
        // The box ends at z = 24 and at x = 23.
        (at(14., 24.), at(18., 24.)),
        (at(23., 30.), at(23., 24.)),
    ] {
        let up = Vec3::Y * 1.5;
        assert_eq!(ground.ball_way(from + up, to + up, 0.3), 1.0, "{from}");
    }
}

#[test]
fn a_ball_beside_the_box_and_parallel_to_it_meets_the_city() {
    let (_scratch, mut ground) = house("ball-beside");
    settle(&mut ground, at(16., 30.));
    let (east, west) = (Vec3::new(30., 1.5, 36.), Vec3::new(0., 1.5, 36.));

    // The wall in the square ends at x = 20.
    let way = ground.ball_way(east, west, 0.3);

    assert!((way - 9.7 / 30.).abs() < 0.01, "{way}");
}

#[test]
fn no_walk_begins_in_the_hall_that_the_picture_shows_shut() {
    let (_scratch, mut ground) = house("start-indoors");
    settle(&mut ground, at(16., 12.));
    let stone = Stone::City(ground);
    let mut table = builtin_table();
    table.street_grid = None;
    let start_under = |south| {
        let pointer = Ray3d::new(Vec3::new(16., 5., south), Dir3::NEG_Y);
        stone.paving(pointer, WalkRules::trial(), &table, None)
    };

    assert_eq!(start_under(10.), None);
    assert!(start_under(26.).is_some());
}

#[test]
fn while_the_rooms_are_not_held_a_ball_meets_the_front_of_the_house() {
    let (_scratch, mut ground) = house("ball-late-rooms");
    settle(&mut ground, at(16., 30.));
    ground.held.remove(&Tile::Rooms);

    let way = ground.ball_way(Vec3::new(12., 1.5, 30.), Vec3::new(12., 1.5, 14.), 0.3);

    assert!((way - 9.7 / 16.).abs() < 0.01, "{way}");
}

#[test]
fn the_rooms_are_not_read_far_away_are_read_near_and_let_go_farther_off() {
    let (_scratch, mut ground) = house("near-and-far");
    let is_held = |ground: &Ground| ground.held.contains_key(&Tile::Rooms);

    // The box ends at z = 24, a cell's length is 32.
    let far = settle(&mut ground, at(16., 57.));
    assert!(!far.contains(&Tile::Rooms), "{far:?}");
    let near = settle(&mut ground, at(16., 55.));
    assert!(near.contains(&Tile::Rooms), "{near:?}");
    settle(&mut ground, at(16., 87.));
    assert!(is_held(&ground));
    let before = FREED_OFF_THE_PICTURE.get();
    ground.hold_around(at(16., 89.), Vec2::ZERO);

    assert!(!is_held(&ground));
    assert_eq!(FREED_OFF_THE_PICTURE.get() - before, 1);
}

#[test]
fn in_the_box_the_rooms_are_read_first() {
    let (_scratch, mut ground) = house("rooms-first");

    let reads = hold_until(&mut ground, at(16., 12.), Vec2::NEG_Y, |ground| {
        ground.coming.is_none()
    });

    assert_eq!(reads[..2], [Tile::Rooms, HOME_TILE], "{reads:?}");
}

#[test]
fn near_the_box_the_rooms_are_read_after_the_cells_under_the_feet_and_ahead() {
    let (_scratch, mut ground) = house("rooms-after");
    let north = |east| Tile::Cell(Cell { east, south: -1 });

    let reads = hold_until(&mut ground, at(16., 30.), Vec2::NEG_Y, |ground| {
        ground.coming.is_none()
    });

    let before_the_rooms: BTreeSet<Tile> = reads[..4].iter().copied().collect();
    assert_eq!(reads[0], HOME_TILE, "{reads:?}");
    assert_eq!(
        before_the_rooms,
        BTreeSet::from([HOME_TILE, north(-1), north(0), north(1)]),
        "{reads:?}"
    );
    assert_eq!((reads[4], reads.len()), (Tile::Rooms, 10), "{reads:?}");
}

fn covers(ground: &Ground, from: Vec3, to: Vec3) -> bool {
    let low = from.xz().min(to.xz());
    let high = from.xz().max(to.xz());
    ground.covers_climb(low, high, from, to, BODY, ClimbCheck::Launch)
}

fn house_with_water(test: &str) -> (Scratch, Ground) {
    let scratch = baked_house(test, HOUSE);
    fs::write(scratch.0.join(water::FILE_NAME), water::water_file(&[])).unwrap();
    let ground = open(&scratch.0).unwrap();
    (scratch, ground)
}

/// The rooms end at x = 21, 6 units up and at the glass, z = 20. Their file answers 2 farther.
#[test]
fn a_climb_keeps_out_of_the_house_and_not_out_of_the_border_round_it() {
    let (_scratch, mut ground) = house_with_water("climb-beside");
    settle(&mut ground, at(26., 12.));
    let covers = |from, to| covers(&ground, from, to);
    let drop = |x: f32, down: f32| {
        let foot = at(x, 12.);
        covers(foot + Vec3::Y * down, foot)
    };
    let beside = 21. + BODY.radius_m;
    for down in [1., 9., 60.] {
        assert!(drop(beside + 0.05, down), "{down} beside the house");
        assert!(!drop(beside - 0.05, down), "{down} with a shoulder in it");
    }
    let across = |y: f32| covers(Vec3::new(26., y, 12.), Vec3::new(16., y, 12.));
    assert!(across(6.05), "over the roof");
    assert!(!across(5.95), "through the top of the rooms");
    let below = -BODY.height_m;
    assert!(across(below - 0.05), "under the floor");
    assert!(!across(below + 0.05), "with the head in the rooms");
}

/// Played by the lead, 01/01/2027: one rail before the front could be climbed at one end only.
#[test]
fn before_the_glass_a_climb_goes_as_far_as_the_body_does() {
    let (_scratch, mut ground) = house_with_water("climb-before");
    settle(&mut ground, at(16., 26.));
    let across = |z: f32| covers(&ground, at(20., z), at(17., z));
    let front = GLASS + BODY.radius_m;
    for z in [front + 0.05, 22., 23., 24., 25., 26.] {
        assert!(across(z), "{z}");
    }
    assert!(!across(front - 0.05), "with a shoulder behind the glass");
    assert!(
        !covers(&ground, at(16., 23.), at(16., 18.)),
        "through the gateway"
    );
}

#[test]
fn nobody_climbs_where_the_file_of_the_rooms_should_answer_and_cannot() {
    let (scratch, _) = house_with_water("climb-failed-rooms");
    let path = scratch.0.join(ROOMS_FILE);
    let mut bytes = fs::read(&path).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(&path, bytes).unwrap();
    let mut ground = open(&scratch.0).unwrap();
    settle(&mut ground, at(16., 30.));
    settle(&mut ground, at(16., 29.));

    let across = |z: f32| covers(&ground, at(20., z), at(17., z));

    assert!(!across(23.));
    assert!(across(24. + BODY.radius_m + 0.05));
}

#[test]
fn no_part_of_a_climb_goes_on_where_the_file_of_the_rooms_is_not_held() {
    let (_scratch, mut ground) = house_with_water("climb-without-rooms");
    settle(&mut ground, at(16., 26.));
    let (from, to) = (at(20., 23.), at(17., 23.));
    let covered = |ground: &Ground| {
        [
            ClimbCheck::Launch,
            ClimbCheck::Crossing,
            ClimbCheck::AfterCrowdWait,
        ]
        .map(|check| ground.covers_climb(to.xz(), from.xz(), from, to, BODY, check))
    };
    assert_eq!(covered(&ground), [true; 3]);

    ground.let_go_of_the_stone_at(to);

    assert_eq!(covered(&ground), [false; 3]);
}

#[test]
fn failed_rooms_stop_the_body_at_their_box_and_the_city_still_works() {
    let scratch = baked_house("failed-rooms", HOUSE);
    let path = scratch.0.join(ROOMS_FILE);
    let mut bytes = fs::read(&path).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(&path, bytes).unwrap();
    let mut ground = open(&scratch.0).unwrap();

    let mut reads = settle(&mut ground, at(16., 30.));
    reads.extend(settle(&mut ground, at(16., 29.)));

    assert_eq!(reads.iter().filter(|&&tile| tile == Tile::Rooms).count(), 1);
    assert_eq!(ground.state_at(at(16., 22.)), GroundState::Failed);
    let feet = walk(&ground, at(16., 30.), Vec2::NEG_Y * RUN, 16);
    assert!(feet.z > 24. && feet.z < 24. + RUN, "{feet}");
    let aside = walk(&ground, feet, Vec2::X * RUN, 6);
    assert!(aside.x > feet.x + 4. && aside.y.abs() < MM, "{aside}");
}

#[test]
fn a_city_without_rooms_is_asked_of_its_cells_everywhere() {
    let (_scratch, mut ground) = city_of("no-rooms", &cell_stone());
    let inside = at(16., 10.);

    let reads = settle(&mut ground, inside);

    assert!(!reads.contains(&Tile::Rooms), "{reads:?}");
    assert_eq!(ground.state_at(inside), GroundState::Held);
    assert!(!ground.is_clear(at(16., 12.), BODY));
    assert!(ground.indoors().is_none());
}

#[test]
fn the_indoor_questions_are_answered_as_the_square_answers_them() {
    let scratch = baked_house("indoors", DEEP_HOUSE);
    let ground = open_at(&scratch.0, HIGH_ROOT).unwrap();
    let up = Vec3::Y * HIGH_ROOT;
    let mut square = Square::flat(Vec3::ZERO);
    square.bounds = Rect::new(-90., GLASS, 90., 90.);
    square.rooms = Some(Extent {
        low: DEEP_HOUSE.low + up,
        high: DEEP_HOUSE.high + up,
    });
    let (ground, square) = (ground.indoors().unwrap(), square.indoors().unwrap());
    let mut places = Vec::new();
    for x in [5., 11., 16., 25.] {
        for y in [-1., 0., 4., 9., 10.] {
            for z in [-70., -60., -39.2, -39., 0., 19.9, 20., 22., 30.] {
                places.push(Vec3::new(x, y, z) + up);
            }
        }
    }
    let mut reaches = BTreeSet::new();
    let mut ways_through = BTreeSet::new();

    for &place in &places {
        assert_eq!(ground.is_at(place), square.is_at(place), "{place}");
        assert_eq!(ground.reach_m(place), square.reach_m(place), "{place}");
        reaches.insert(format!("{:?}", ground.reach_m(place)));
        for &to in &places {
            let leads = square.is_on_the_way(place, to);
            assert_eq!(ground.is_on_the_way(place, to), leads, "{place} to {to}");
            ways_through.insert(leads);
        }
    }

    assert_eq!((reaches.len(), ways_through.len()), (3, 2), "{reaches:?}");
}

/// Why a house whose entry in the index is changed by `change` is refused.
fn refused_rooms(test: &str, change: impl FnOnce(&mut Value)) -> Option<GroundError> {
    let scratch = baked_house(test, HOUSE);
    change_index(&scratch, |index| change(&mut index["rooms"]));
    open(&scratch.0).err()
}

#[test]
fn boxes_that_cannot_be_are_a_damaged_index() {
    // Each breaks one rule only. 1e39 is no finite f32.
    for (test, key, value) in [
        ("endless-glass", "glass_south", json!(1e39)),
        ("endless-asked-low", "asked_low", json!([-1e39, -6, 2])),
        ("endless-asked-high", "asked_high", json!([23, 1e39, 24])),
        ("low-above-high", "low", json!([22, 0, 4])),
        ("asked-low-inside", "asked_low", json!([12, -6, 2])),
        ("asked-high-inside", "asked_high", json!([23, 5, 24])),
        ("no-glass", "glass_south", Value::Null),
    ] {
        let refused = refused_rooms(test, |rooms| rooms[key] = value);
        assert!(
            matches!(refused, Some(GroundError::DamagedIndex)),
            "{test}: {refused:?}"
        );
    }
}

#[test]
fn rooms_named_by_a_path_or_with_a_bad_sum_are_refused() {
    let path = refused_rooms("rooms-path", |rooms| {
        rooms["file"] = json!("../rooms.solid");
    });
    let sum = refused_rooms("rooms-sum", |rooms| {
        rooms["sha256"] = json!("AB".repeat(32));
    });

    assert!(matches!(path, Some(GroundError::OutsideFolder)), "{path:?}");
    assert!(matches!(sum, Some(GroundError::DamagedIndex)), "{sum:?}");
}

#[test]
#[ignore = "needs a city baked with its rooms"]
fn the_baked_rooms_are_read_and_the_gateway_leads_into_the_hall() {
    let folder = PathBuf::from(
        std::env::var_os("AETHERFALL_WALK_CELLS").expect("AETHERFALL_WALK_CELLS names the cells"),
    );
    // The cells may be those of a city that is not installed yet.
    let index: Value = serde_json::from_slice(&fs::read(folder.join(INDEX_NAME)).unwrap()).unwrap();
    let named = |sum: &str| index[sum].as_str().unwrap().to_owned();
    let pins = CityPins {
        register: named("register_sha256"),
        flow: named("flow_sha256"),
        greenhouse: None,
    };
    let register = pins.register.clone();
    AsyncComputeTaskPool::get_or_init(TaskPool::default);
    let mut ground = block_on(Ground::open(folder, pins, 0.)).unwrap();
    read_tile(&ground.sources[&Tile::Rooms], &register, 0., None).unwrap();
    // Before the great gate, and in the hall, where no cell has a floor.
    let square = Vec3::new(2., 57., 2.);
    settle(&mut ground, square);

    let hall = walk(&ground, square, Vec2::NEG_Y * RUN, 33);

    assert!(
        ground.indoors().unwrap().is_at(hall) && hall.z < -19.,
        "{hall}"
    );
    let out = walk(&ground, hall, Vec2::Y * RUN, 33);
    assert!((out.z - square.z).abs() < 0.5, "{out}");
}
