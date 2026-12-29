//! The white bench on the river bank and the two by the west pond oak.
//! Three city units are one real metre. The renderer and walker share +Y up.
use super::super::super::{
    stone::Footing,
    walker::{ANY_VELOCITY, yaw_of},
};
use super::*;

/// Hold W with the real standing capsule and reject a climb onto the seat.
fn approach(stone: &Stone, from: Vec3, heading: Vec2, rate: u16) -> Vec3 {
    let rules = WalkRules::trial();
    let step = stone.step(from, Vec2::ZERO, rules.body(), rules.limits());
    assert!(!step.blocked, "no footing at {from}");
    let yaw = yaw_of(heading);
    let mut walker = Walker {
        feet: step.feet,
        facing: yaw,
        ..default()
    };
    let keys = Steering {
        forward: 1.,
        ..default()
    };
    let dt = 1. / f32::from(rate);
    for _ in 0..rate * 4 / 3 {
        walker.follow_keys(keys, yaw, stone, &rules);
        let way = walker.pace(keys, yaw, ANY_VELOCITY, &rules, dt);
        walker.step(stone, way, &rules, dt);
        assert_eq!(walker.posture, Posture::Standing, "{from} at {rate} Hz");
        assert!(
            walker.feet.y < HIGH_ROOT + 2.2,
            "on the seat at {}",
            walker.feet
        );
        assert!(!stone.is_in_deep_water(walker.feet, rules.limits()));
    }
    walker.feet
}

fn installed_ground() -> Ground {
    let folder = std::env::var_os("AETHERFALL_WALK_CELLS")
        .map(PathBuf::from)
        .or_else(|| city::walk_folder().map(|dir| dir.join("cells")))
        .expect("installed walking cells");
    AsyncComputeTaskPool::get_or_init(TaskPool::default);
    let ground = block_on(Ground::open(folder, CityPins::installed(), HIGH_ROOT)).unwrap();
    assert!(ground.water.is_some());
    ground
}

#[test]
#[ignore = "reads the installed city walking cells and water"]
fn the_river_bench_stops_walkers_on_both_sides_and_clears_the_old_deck() {
    let mut ground = installed_ground();
    let old = Vec3::new(243.5, HIGH_ROOT + 1.859_375, 180.5);
    settle(&mut ground, old);
    let stone = Stone::City(ground);
    for rate in [20, 60, 144] {
        let end = approach(&stone, old, Vec2::NEG_X, rate);
        assert!(
            end.x < 239. && (end.y - old.y).abs() < 0.02,
            "{rate} Hz: {end}"
        );
    }
    let Stone::City(mut ground) = stone else {
        unreachable!()
    };
    let centre = Vec3::new(202., HIGH_ROOT + 1.01, 147.5);
    settle(&mut ground, centre);
    let stone = Stone::City(ground);
    let (east, south) = (-65_f32).to_radians().sin_cos();
    let front = Vec2::new(east, south);
    for (side, from) in [
        (front, Vec3::new(199.5, HIGH_ROOT + 1.154, 148.5)),
        (-front, Vec3::new(205.5, HIGH_ROOT + 0.203, 145.5)),
    ] {
        for rate in [20, 60, 144] {
            let end = approach(&stone, from, -side, rate);
            let stop = (end - centre).xz().dot(side);
            assert!((1. ..2.4).contains(&stop), "{from}, {rate} Hz: {end}");
            assert!(
                (end - from).xz().length() > 0.2,
                "could not approach from {from}"
            );
            println!(
                "Bench {rate} Hz from {from}, stopped {:.2} m from centre",
                stop / 3.
            );
        }
    }
}

/// Both routes cross the join at east −64. Start at the actual paving height.
fn footing(stone: &Stone, east: f32, south: f32) -> Vec3 {
    let point = Vec3::new(east, HIGH_ROOT, south);
    let (height, _) = stone.floor(point, 2.1, 3.).expect("west pond path");
    point.with_y(height)
}

fn walk_past_the_oak(stone: &Stone, south: f32, heading: Vec2, rate: u16) {
    let rules = WalkRules::trial();
    // At (-57, 289.60) a centre ray lands 5.3 cm below the rim of the paving.
    // Settle the whole capsule as the walker does, without moving off the test line.
    let floor = footing(stone, if heading.x > 0. { -81. } else { -57. }, south);
    let stood = stone.step(floor, Vec2::ZERO, rules.body(), rules.limits());
    let from = stood.feet;
    assert!(
        !stood.blocked && from.xz() == floor.xz() && (from.y - floor.y).abs() <= 0.18,
        "expected the same spot within 6 cm of the floor at {floor}: {stood:?}"
    );
    assert!(stone.is_clear(from, rules.body()), "start {from}");
    let yaw = yaw_of(heading);
    let mut walker = Walker {
        feet: from,
        facing: yaw,
        ..default()
    };
    let keys = Steering {
        forward: 1.,
        ..default()
    };
    let dt = 1. / f32::from(rate);
    for _ in 0..rate * 8 {
        walker.follow_keys(keys, yaw, stone, &rules);
        let way = walker.pace(keys, yaw, ANY_VELOCITY, &rules, dt);
        walker.step(stone, way, &rules, dt);
        assert_eq!(walker.posture, Posture::Standing, "{from} at {rate} Hz");
        let delta = walker.feet - from;
        assert!(
            delta.z.abs() < 0.02 && walker.feet.y < HIGH_ROOT + 2.1,
            "pushed aside or onto a seat from {from} at {rate} Hz: {}",
            walker.feet
        );
        if delta.x * heading.x >= 24. - 0.02 {
            return;
        }
    }
    panic!("passage blocked from {from} at {rate} Hz: {}", walker.feet);
}

#[test]
#[ignore = "reads the installed west pond walking cells"]
fn the_oak_benches_leave_both_paths_open_and_stop_the_walker_at_each_seat() {
    let mut ground = installed_ground();
    settle(&mut ground, Vec3::new(-67.5, HIGH_ROOT, 287.5));
    let stone = Stone::City(ground);
    for rate in [20, 60, 144] {
        // The 60 cm wide body must fit even 4 cm off centre on the 68 cm strip.
        // Check the wider garden path through the old bench location as well.
        for south in [284., 289.72 - 0.12, 289.72, 289.72 + 0.12] {
            for heading in [Vec2::X, Vec2::NEG_X] {
                walk_past_the_oak(&stone, south, heading, rate);
            }
        }
        for (east, level) in [(-72.30, 0.52), (-63.65, 0.31)] {
            let from = footing(&stone, east, 289.72);
            let end = approach(&stone, from, Vec2::Y, rate);
            assert!(
                end.z > from.z && end.z < 291.5 - 1.0 && end.y < HIGH_ROOT + level + 0.9,
                "expected the seat in front of {from} at {rate} Hz: {end}"
            );
        }
        println!("West pond {rate} Hz: eight passages clear, two seats solid");
    }
}

#[test]
#[ignore = "reads the installed west pond walking cells"]
fn the_east_bench_no_longer_blocks_the_old_spot_on_the_garden_path() {
    let mut ground = installed_ground();
    settle(&mut ground, Vec3::new(-62.5, HIGH_ROOT, 279.5));
    let stone = Stone::City(ground);
    // The light path through the old western seat misses the eastern one.
    // Cross its short axis, from the path towards the garden.
    let from = footing(&stone, -62.5, 282.5);
    for rate in [20, 60, 144] {
        let end = approach(&stone, from, Vec2::NEG_Y, rate);
        assert!(
            end.z < 278.5 && (end.x - from.x).abs() < 0.02 && end.y < HIGH_ROOT + 1.,
            "old east seat at 279.5, {rate} Hz: {from} to {end}"
        );
    }
}
