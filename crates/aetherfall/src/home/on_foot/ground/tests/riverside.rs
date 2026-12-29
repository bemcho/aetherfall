//! The white bench 09-B1-1 moved from the bridge to the marked bank.
//! Three city units are one real metre. The renderer and walker share +Y up.
use super::super::super::{
    stone::Footing,
    walker::{ANY_VELOCITY, yaw_of},
};
use super::*;

/// Hold W with the real standing capsule. Never step up onto the seat.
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

#[test]
#[ignore = "reads the installed city walking cells and water"]
fn the_river_bench_stops_walkers_on_both_sides_and_clears_the_old_deck() {
    let folder = std::env::var_os("AETHERFALL_WALK_CELLS")
        .map(PathBuf::from)
        .or_else(|| city::walk_folder().map(|dir| dir.join("cells")))
        .expect("installed walking cells");
    AsyncComputeTaskPool::get_or_init(TaskPool::default);
    let mut ground = block_on(Ground::open(folder, CityPins::installed(), HIGH_ROOT)).unwrap();
    assert!(ground.water.is_some());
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
