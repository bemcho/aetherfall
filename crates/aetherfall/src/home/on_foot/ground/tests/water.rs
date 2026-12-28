use super::super::super::walker::{ANY_VELOCITY, PeopleScale};
use super::*;

const FILE_NAME: &str = "deep.water";
/// The grid of the file: points in a unit, and where a point stands between two lines.
const FINE: f32 = 2.;
const PROBE: f32 = 0.5137;
const HEIGHT_STEPS: f32 = 128.;

/// Level water from `low` to `high`, east and south, over level ground.
struct Pond {
    low: Vec2,
    high: Vec2,
    surface: f32,
    bed: f32,
}

/// The file as `tools/walk_water.py` writes it. The ponds lie from north to south, none beside another.
fn water_file(ponds: &[Pond]) -> Vec<u8> {
    let lines = |low: f32, high: f32| {
        let first = (low * FINE - PROBE).ceil() as i32;
        first..=(high * FINE - PROBE).floor() as i32
    };
    let (mut runs, mut heights, mut run_count) = (Vec::new(), Vec::new(), 0_u32);
    for pond in ponds {
        let columns = lines(pond.low.x, pond.high.x);
        for row in lines(pond.low.y, pond.high.y) {
            run_count += 1;
            runs.extend(row.to_le_bytes());
            runs.extend(columns.start().to_le_bytes());
            runs.extend((columns.clone().count() as u32).to_le_bytes());
            for height in columns.clone().flat_map(|_| [pond.surface, pond.bed]) {
                heights.extend(((height * HEIGHT_STEPS).round() as i32).to_le_bytes());
            }
        }
    }
    let mut bytes = b"AFWATER1".to_vec();
    bytes.extend([[0x1a; 32], [0x2b; 32]].concat());
    bytes.extend((FINE as u32).to_le_bytes());
    bytes.extend(PROBE.to_le_bytes());
    bytes.extend((HEIGHT_STEPS as u32).to_le_bytes());
    bytes.extend(run_count.to_le_bytes());
    bytes.extend((heights.len() as u32 / 8).to_le_bytes());
    bytes.extend(runs);
    bytes.extend(heights);
    let sum = Sha256::digest(&bytes);
    bytes.extend(sum);
    bytes
}

fn city_with_water(test: &str, faces: &[Face], ponds: &[Pond], root: f32) -> (Scratch, Ground) {
    let scratch = baked(test, faces);
    fs::write(scratch.0.join(FILE_NAME), water_file(ponds)).unwrap();
    let ground = open_at(&scratch.0, root).unwrap();
    (scratch, ground)
}

/// A pond over the open country from (4, 4) to (20, 20), `centimetres` deep.
fn pond_of(centimetres: f32) -> Pond {
    Pond {
        low: Vec2::splat(4.),
        high: Vec2::splat(20.),
        surface: centimetres * 10. * MM,
        bed: 0.,
    }
}

/// Walks east at 1.4 real metres a second and jumps from `start`: where the feet are after it.
fn after_a_jump(mut ground: Ground, start: Vec3) -> Vec3 {
    let rules = WalkRules {
        scale: PeopleScale::of(3.),
        ..WalkRules::trial()
    };
    settle(&mut ground, start);
    let stone = Stone::City(ground);
    let mut walker = Walker {
        feet: start,
        velocity_m_s: Vec2::X * 1.4,
        ..default()
    };
    let jumps = Steering {
        jumps: true,
        ..default()
    };
    walker.follow_keys(jumps, 0., &stone, &rules);
    for _ in 0..120 {
        assert!(matches!(walker.posture, Posture::InTheAir(_)));
        let way = walker.pace(default(), 0., ANY_VELOCITY, &rules, 1. / 60.);
        walker.step(&stone, way, &rules, 1. / 60.);
        walker.follow_keys(default(), 0., &stone, &rules);
        if walker.posture == Posture::Standing {
            return walker.feet;
        }
    }
    panic!("it never came down")
}

#[test]
fn a_jump_into_eleven_centimetres_of_water_ends_where_it_began_and_into_nine_it_stays() {
    for root in [0., HIGH_ROOT, ROOT_OFF_THE_GRID] {
        for (centimetres, is_put_back) in [(11., true), (9., false)] {
            let name = format!("water-{centimetres}-{root}");
            let (_scratch, ground) =
                city_with_water(&name, &open_country(), &[pond_of(centimetres)], root);
            let start = at(3., 10.) + Vec3::Y * root;
            let feet = after_a_jump(ground, start);
            assert_eq!(feet == start, is_put_back, "{name}: {feet}");
            assert!(is_put_back || feet.x > 5.5, "{name}: {feet}");
        }
    }
}

#[test]
fn whoever_lands_on_a_deck_over_water_stays_there() {
    let deck = quad(at(4., 4.), at(20., 4.), at(20., 20.), at(4., 20.));
    let mut faces: Vec<Face> = open_country();
    faces.extend(deck.map(|face| face.map(|corner| corner + Vec3::Y * 2.)));
    let (_scratch, ground) = city_with_water("water-deck", &faces, &[pond_of(50.)], 0.);
    let feet = after_a_jump(ground, at(8., 10.) + Vec3::Y * 2.);
    assert!((feet.y - 2.).abs() < 0.01 && feet.x > 10.5, "{feet}");
}

#[test]
fn whoever_lands_in_the_street_below_a_canal_stays_there() {
    let canal = Pond {
        surface: 20.,
        bed: 17.,
        ..pond_of(0.)
    };
    let (_scratch, ground) = city_with_water("water-canal", &open_country(), &[canal], 0.);
    assert!(after_a_jump(ground, at(8., 10.)).x > 10.5);
}

#[test]
fn each_of_two_ponds_has_a_height_of_its_own_west_and_east_of_nought() {
    let ponds = [
        Pond {
            low: Vec2::new(-20., -20.),
            high: Vec2::new(-10., -10.),
            surface: 5.,
            bed: 2.,
        },
        Pond {
            low: Vec2::new(10., 10.),
            high: Vec2::new(20., 20.),
            surface: 9.,
            bed: 6.5,
        },
    ];
    let (_scratch, ground) = city_with_water("water-ponds", &open_country(), &ponds, HIGH_ROOT);
    let is_wet = |x: f32, y: f32, z: f32| ground.is_in_deep_water(Vec3::new(x, HIGH_ROOT + y, z));
    for middle in [-15., 15.] {
        let (surface, bed) = if middle < 0. { (5., 2.) } else { (9., 6.5) };
        assert!(is_wet(middle, bed, middle) && is_wet(middle, surface - 0.31, middle));
        assert!(!is_wet(middle, surface - 0.29, middle));
        assert!(!is_wet(middle, bed, -middle));
        for beside in [-5.5, 5.5] {
            assert!(!is_wet(middle + beside, bed, middle));
            assert!(!is_wet(middle, bed, middle + beside));
        }
        for inside in [-4.5, 4.5] {
            assert!(is_wet(middle + inside, bed, middle));
            assert!(is_wet(middle, bed, middle + inside));
        }
    }
}

#[test]
fn a_city_without_the_file_or_with_a_wrong_one_is_walked_as_before() {
    let whole = water_file(&[pond_of(50.)]);
    let resealed = |change: fn(&mut Vec<u8>)| {
        let mut bytes = whole[..whole.len() - 32].to_vec();
        change(&mut bytes);
        let sum = Sha256::digest(&bytes);
        bytes.extend(sum);
        bytes
    };
    let mut changed = whole.clone();
    changed[100] ^= 1;
    let files = [
        ("none", None),
        ("empty", Some(Vec::new())),
        ("changed", Some(changed)),
        ("cut", Some(whole[..whole.len() - 1].to_vec())),
        ("kind", Some(resealed(|bytes| bytes[7] = b'2'))),
        ("register", Some(resealed(|bytes| bytes[8] = 0))),
        ("flow", Some(resealed(|bytes| bytes[40] = 0))),
        (
            "short",
            Some(resealed(|bytes| bytes.truncate(bytes.len() - 8))),
        ),
        ("long", Some(resealed(|bytes| bytes.extend([0; 8])))),
    ];
    for (name, file) in files {
        let scratch = baked(&format!("water-file-{name}"), &open_country());
        if let Some(bytes) = file {
            fs::write(scratch.0.join(FILE_NAME), bytes).unwrap();
        }
        let ground = open(&scratch.0).unwrap();
        assert!(ground.water.is_none(), "{name}");
        assert!(after_a_jump(ground, at(8., 10.)).x > 10.5, "{name}");
    }
}
