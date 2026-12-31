//! A body in a lift: the car of `reports/underside-terrace/MEASUREMENTS.md`, its way and its hour,
//! over a shaft that the walking cells leave without a floor.

use bevy::prelude::*;
use gt_collision::{RollDirection, SolidMesh};

use super::{MovingBox, MovingSolids};
use crate::home::on_foot::{
    OnFoot,
    crawl::room_to_lie,
    jump::Jump,
    roll::Roll,
    walker::{ANY_VELOCITY, Posture, Steering, WalkRules, direction_of},
};

/// The city's root is about as high, and the floats there are as coarse.
const TOP: f32 = 1_600.;
const TRAVEL: f32 = 69.55;
const RIDE_S: f32 = 8.;
const TURNED: f32 = -0.3285;

/// Walls of a shaft and nothing to stand on.
fn shaft() -> SolidMesh {
    let faces = [-1., 1.].into_iter().flat_map(|side| {
        let at = |z: f32, y: f32| Vec3::new(6. * side, TOP + y, z);
        let (low, high) = (-90., 20.);
        [
            [at(-8., low), at(8., low), at(8., high)],
            [at(-8., low), at(8., high), at(-8., high)],
        ]
    });
    SolidMesh::new(&faces.collect::<Vec<_>>()).unwrap()
}

/// The car's floor, two sides and roof, with room for the body `inside`.
fn car(floor: f32, inside: f32) -> Vec<MovingBox> {
    let turn = Quat::from_rotation_y(TURNED);
    let part = |middle: Vec3, half: Vec3, carries| MovingBox {
        placed: Transform::from_translation(turn * middle + Vec3::Y * floor).with_rotation(turn),
        half,
        velocity: Vec3::ZERO,
        spin_rad_s: 0.,
        carries,
    };
    let wall = |side: f32| {
        let middle = Vec3::new(2.76 * side, 0.5 * inside, 0.);
        part(middle, Vec3::new(0.09, 0.5 * inside, 3.72), false)
    };
    vec![
        part(Vec3::Y * -0.18, Vec3::new(2.85, 0.18, 3.72), true),
        wall(-1.),
        wall(1.),
        part(
            Vec3::Y * (inside + 0.14),
            Vec3::new(2.85, 0.14, 3.72),
            false,
        ),
    ]
}

/// How far down the car is, with a soft start and stop.
fn depth(clock_s: f32) -> f32 {
    let share = (clock_s / RIDE_S).clamp(0., 1.);
    TRAVEL * share * share * (3. - 2. * share)
}

fn passenger(posture: impl Fn(&SolidMesh, &MovingSolids, &WalkRules) -> Posture) -> Ride {
    let shaft = shaft();
    let mut solids = MovingSolids::default();
    solids.set("lift", car(TOP, 5.4));
    solids.settle();
    let mut walk = OnFoot::at(Vec3::Y * TOP, Vec2::ZERO);
    walk.walker.facing = TURNED;
    walk.walker.posture = posture(&shaft, &solids, &walk.rules);
    Ride {
        shaft,
        solids,
        walk,
    }
}

struct Ride {
    shaft: SolidMesh,
    solids: MovingSolids,
    walk: OnFoot,
}

impl Ride {
    fn picture(&mut self, floor: f32) {
        self.solids.set("lift", car(floor, 5.4));
        let solid = self.solids.around(self.walk.feet(), &self.shaft);
        self.walk.go_along(&solid);
        self.solids.settle();
    }

    /// A whole picture of the walk without a key, on these boxes.
    fn unkeyed(&mut self, boxes: Vec<MovingBox>, seconds: f32) {
        self.solids.set("lift", boxes);
        let solid = self.solids.around(self.walk.feet(), &self.shaft);
        self.walk.go_along(&solid);
        let (rules, keys) = (self.walk.rules, Steering::default());
        let walker = &mut self.walk.walker;
        walker.follow_keys(keys, 0., &solid, &rules);
        let way = walker.pace(keys, 0., ANY_VELOCITY, &rules, seconds);
        walker.step(&solid, way, &rules, seconds);
        self.solids.settle();
    }

    fn assert_on(&self, floor: f32, case: &str) {
        let walker = &self.walk.walker;
        let off = (walker.feet.y - floor).abs();
        assert!(off < 0.01, "{case}: {} over {floor}", walker.feet);
        assert!(walker.feet.xz().length() < 0.01, "{case}: {}", walker.feet);
        if let Posture::Lying(lying) = walker.posture {
            for post in lying.posts() {
                assert!((post.y - floor).abs() < 0.01, "{case}: {post}");
            }
        }
    }
}

fn lies(shaft: &SolidMesh, solids: &MovingSolids, rules: &WalkRules) -> Posture {
    let feet = Vec3::Y * TOP;
    let lying = room_to_lie(feet, TURNED, &solids.around(feet, shaft), rules);
    Posture::Lying(lying.expect("there is room to lie along the car"))
}

#[test]
fn a_ride_down_and_up_keeps_every_body_on_the_floor_as_it_was() {
    type Takes = fn(&SolidMesh, &MovingSolids, &WalkRules) -> Posture;
    let bodies: [(&str, Takes); 3] = [
        ("standing", |_, _, _| Posture::Standing),
        ("crouched", |_, _, _| Posture::Crouched),
        ("lying", lies),
    ];
    for (name, takes) in bodies {
        for rate in [10_u16, 20, 60, 144] {
            let mut ride = passenger(takes);
            let was = std::mem::discriminant(&ride.walk.walker.posture);
            let pictures = RIDE_S as u16 * rate;
            let down = (1..=pictures).map(|p| depth(f32::from(p) / f32::from(rate)));
            let up = (1..=pictures).map(|p| TRAVEL - depth(f32::from(p) / f32::from(rate)));
            for depth in down.chain(up) {
                ride.picture(TOP - depth);
                let case = format!("{name}, {rate} pictures a second");
                ride.assert_on(TOP - depth, &case);
                let is = std::mem::discriminant(&ride.walk.walker.posture);
                assert_eq!(is, was, "{case}");
            }
        }
    }
}

#[test]
fn a_stall_in_the_fastest_part_leaves_nobody_behind() {
    for takes in [lies, |_: &_, _: &_, _: &_| Posture::Standing] {
        let mut ride = passenger(takes);
        for clock_s in [0.5, 1., 1.5, 4.5, 5., 8.] {
            ride.picture(TOP - depth(clock_s));
            ride.assert_on(TOP - depth(clock_s), "after a stall");
        }
    }
}

#[test]
fn a_stall_in_the_fastest_part_takes_a_jump_along() {
    let mut ride = passenger(|_, _, rules| {
        Posture::InTheAir(Jump::new(Vec3::Y * TOP, Vec2::ZERO, Vec2::ZERO, rules))
    });
    ride.walk.walker.feet.y += 0.8;
    for clock_s in [1.5, 4.5, 8.] {
        ride.picture(TOP - depth(clock_s));
        let over = ride.walk.feet().y - (TOP - depth(clock_s));
        assert!((over - 0.8).abs() < 0.01, "{over} at {clock_s}");
        let Posture::InTheAir(jump) = ride.walk.walker.posture else {
            panic!("only the ride goes on here");
        };
        let from = jump.from.y - (TOP - depth(clock_s));
        assert!(from.abs() < 0.01, "{from} at {clock_s}");
    }
}

/// An open floor that is long enough for a whole roll.
fn long_floor(height: f32) -> Vec<MovingBox> {
    vec![MovingBox {
        placed: Transform::from_xyz(0., height - 0.18, 0.),
        half: Vec3::new(2.85, 0.18, 10.),
        velocity: Vec3::ZERO,
        spin_rad_s: 0.,
        carries: true,
    }]
}

#[test]
fn a_roll_that_nothing_stops_ends_on_the_moving_floor() {
    for rate in [20_u16, 60, 144] {
        for goes_up in [false, true] {
            let height = |clock_s: f32| {
                let down = depth(clock_s);
                TOP - if goes_up { TRAVEL - down } else { down }
            };
            let case = format!("{rate} pictures a second, up: {goes_up}");
            let mut ride =
                passenger(|_, _, _| Posture::Rolling(Roll::new(RollDirection::Forward, 0.)));
            let begins_s = 3.;
            let from = Vec3::new(0., height(begins_s), 3.);
            ride.walk.walker.facing = 0.;
            ride.walk.walker.feet = from;
            ride.solids.set("lift", long_floor(from.y));
            ride.solids.settle();
            // The roll takes 0.5 s, and then the player stands still.
            for picture in 1..=2 * rate {
                let floor = height(begins_s + f32::from(picture) / f32::from(rate));
                ride.unkeyed(long_floor(floor), 1. / f32::from(rate));
                let off = (ride.walk.feet().y - floor).abs();
                assert!(off < 0.01, "{case}, picture {picture}: {off} off");
            }
            assert_eq!(ride.walk.walker.posture, Posture::Standing, "{case}");
            let rolled = ride.walk.feet().xz().distance(from.xz());
            assert!((5.5..6.5).contains(&rolled), "{case}: {rolled}");
        }
    }
}

#[test]
fn a_roll_turns_with_a_floor_that_turns() {
    let mut ride = passenger(|_, _, _| Posture::Rolling(Roll::new(RollDirection::Forward, 0.)));
    ride.walk.walker.facing = 0.;
    ride.solids.set("lift", long_floor(TOP));
    ride.solids.settle();
    let mut turned = long_floor(TOP);
    turned[0].placed.rotation = Quat::from_rotation_y(0.3);
    ride.solids.set("lift", turned);
    let solid = ride.solids.around(ride.walk.feet(), &ride.shaft);
    ride.walk.go_along(&solid);
    let walker = &ride.walk.walker;
    assert!(
        (walker.facing.abs() - 0.3).abs() < 1e-3,
        "{}",
        walker.facing
    );
    let Posture::Rolling(mut roll) = walker.posture else {
        panic!("it still rolls");
    };
    let way = roll.advance(&default(), Vec2::ZERO, &ride.walk.rules.roll, 0.05);
    let off = way.normalize().distance(direction_of(walker.facing));
    assert!(off < 1e-3, "{way} for {}", walker.facing);
}

#[test]
fn a_doorway_sees_the_whole_lying_body_and_not_its_middle_alone() {
    let rules = WalkRules::trial();
    // Before the hands and past where a standing body ends.
    let ahead = 0.8 * rules.scale.metres(rules.lying_ahead_m);
    let turn = Quat::from_rotation_y(TURNED);
    let doorway = MovingBox {
        placed: Transform::from_translation(
            Vec3::Y * (TOP + 2.) + turn * Vec3::NEG_Z * (ahead + 0.5),
        )
        .with_rotation(turn),
        half: Vec3::new(2., 2., 0.3),
        velocity: Vec3::ZERO,
        spin_rad_s: 0.,
        carries: false,
    };
    assert!(passenger(lies).walk.is_in(&doorway));
    assert!(!passenger(|_, _, _| Posture::Standing).walk.is_in(&doorway));
}
