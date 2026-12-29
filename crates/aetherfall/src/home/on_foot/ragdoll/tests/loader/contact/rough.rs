//! Wild rock and the railed stairs, where the owner found no climb
//! (30/12/2026). Each try starts on the ground under the camera's focus of
//! the owner's recording, and prints the stone ahead and what refused.
use super::*;
use crate::home::on_foot::{
    climb::{ClimbRefusal, take_refusals},
    ground::{CityPins, Ground},
    walker::{ANY_VELOCITY, direction_of},
};
use bevy::tasks::block_on;
use std::{mem::discriminant, time::Instant};

const ROOT: f32 = 1600.;
const FRAME_S: f32 = 1. / 60.;

#[derive(Clone, Copy, Debug)]
enum Keys {
    Space,
    WalkIn,
    SpaceWhileWalking,
}

impl Keys {
    fn at(self, frame: u32) -> Steering {
        let (walks, jumps) = match self {
            Self::Space => (false, frame == 0),
            Self::WalkIn => (true, false),
            Self::SpaceWhileWalking => (true, frame == 30),
        };
        Steering {
            forward: f32::from(walks),
            jumps,
            ..default()
        }
    }
}

#[test]
#[ignore = "opens the installed R19 cells and the local trial of the surveyor"]
fn space_takes_the_wild_rock_and_the_railing_on_the_stairs() {
    let rules = WalkRules::trial();
    let (app, _file) = loaded(Source::Tidewarden);
    let surveyor = app.world().resource::<OnFoot>().walker;
    assert!(surveyor.has_climb && surveyor.balance.ready);
    let mut unclimbed = Vec::new();
    for (place, focus) in [
        ("railing", Vec3::new(-99.64, 1617.1, 77.62)),
        ("rock", Vec3::new(-142.27, 1611.7, -33.9)),
    ] {
        let stone = installed_stone(focus);
        let (ground, _) = stone
            .floor(focus, 0., rules.scale.metres(3.))
            .expect("ground under the focus");
        let feet = stone
            .step(
                focus.with_y(ground),
                Vec2::ZERO,
                rules.body(),
                rules.limits(),
            )
            .feet;
        println!("PLACE {place}: focus {focus}, feet {feet}");
        let mut climbed_by_space = false;
        for eighth in 0..8_u8 {
            let yaw = f32::from(eighth) * std::f32::consts::FRAC_PI_4;
            print_the_stone_ahead(&stone, feet, yaw, &rules);
            for keys in [Keys::Space, Keys::WalkIn, Keys::SpaceWhileWalking] {
                let start = Walker {
                    feet,
                    facing: yaw,
                    ..surveyor
                };
                let climbed = try_keys(start, keys, &stone, &rules);
                climbed_by_space |= climbed && matches!(keys, Keys::Space);
            }
        }
        if !climbed_by_space {
            unclimbed.push(place);
        }
    }
    assert!(
        unclimbed.is_empty(),
        "Space climbs nothing at {unclimbed:?}"
    );
}

fn installed_stone(around: Vec3) -> Stone {
    let cells = PathBuf::from(std::env::var_os("AETHERFALL_WALK_CELLS").unwrap());
    let mut ground = block_on(Ground::open(cells, CityPins::installed(), ROOT)).unwrap();
    let start = Instant::now();
    while !ground.is_held_at(&[
        around,
        around + Vec3::Z * 6.,
        around - Vec3::Z * 6.,
        around + Vec3::X * 6.,
        around - Vec3::X * 6.,
    ]) {
        assert!(start.elapsed().as_secs() < 30, "no stone at {around}");
        ground.hold_around(around, Vec2::X);
        std::thread::yield_now();
    }
    Stone::City(ground)
}

/// Distances to the first stone at five heights, and the top of the stone
/// every 10 cm on the way, all in metres from the feet.
fn print_the_stone_ahead(stone: &Stone, feet: Vec3, yaw: f32, rules: &WalkRules) {
    let m = |v| rules.scale.metres(v);
    let along = direction_of(yaw).extend(0.).xzy();
    let faces = [0.3, 0.75, 1.2, 1.7, 2.2].map(|height| {
        let from = feet + Vec3::Y * m(height);
        let way = stone.ball_way(from, from + along * m(2.), m(0.012));
        (height, (way < 1.).then_some((way * 200.).round() / 100.))
    });
    let tops = (1..=16_u8)
        .map(|step| {
            let at = feet + along * m(f32::from(step) * 0.1);
            stone
                .floor(at.with_y(feet.y + m(3.)), 0., m(4.))
                .map(|(y, normal)| {
                    let above = (rules.scale.real(y - feet.y) * 100.).round() / 100.;
                    (above, (normal.y * 100.).round() / 100.)
                })
        })
        .collect::<Vec<_>>();
    println!("AHEAD yaw {:.0}: faces {faces:?}", yaw.to_degrees());
    println!("AHEAD yaw {:.0}: tops {tops:?}", yaw.to_degrees());
}

/// Ninety frames of the keys. Prints each kind of refusal once, with the
/// value it had first and how often it came.
fn try_keys(mut walker: Walker, keys: Keys, stone: &Stone, rules: &WalkRules) -> bool {
    take_refusals();
    let yaw = walker.facing;
    let mut climbed = false;
    for frame in 0..90 {
        let steering = keys.at(frame);
        walker.follow_keys(steering, yaw, stone, rules);
        let way = walker.pace(steering, yaw, ANY_VELOCITY, rules, FRAME_S);
        walker.step(stone, way, rules, FRAME_S);
        climbed = matches!(walker.posture, Posture::Climbing(_));
        if climbed {
            break;
        }
    }
    let mut kinds: Vec<(ClimbRefusal, u32)> = Vec::new();
    for note in take_refusals() {
        match kinds
            .iter_mut()
            .find(|(kind, _)| discriminant(kind) == discriminant(&note))
        {
            Some((_, count)) => *count += 1,
            None => kinds.push((note, 1)),
        }
    }
    println!(
        "TRY yaw {:.0} {keys:?}: climbed {climbed}, refused {kinds:?}",
        yaw.to_degrees()
    );
    climbed
}
