use super::*;
use gt_collision::Support;

use super::super::{
    jump::Jump,
    solid::Square,
    walker::{Posture, WalkRules},
};

fn square() -> Stone {
    Stone::Square(Square::flat(Vec3::ZERO))
}

#[test]
fn the_air_changes_hands_before_impact_and_keeps_the_accepted_velocity() {
    let rules = WalkRules::in_metres();
    let mut walker = Walker {
        feet: Vec3::Y * 0.4,
        velocity_m_s: Vec2::new(0.7, -3.0),
        ..default()
    };
    let mut jump = Jump::fall(Vec3::Y * 3., walker.velocity_m_s, &rules);
    jump.rises_m_s = -7.;
    walker.posture = Posture::InTheAir(jump);
    walker.balance.ready = true;
    let stone = square();
    let would_land = stone
        .step_in_air(
            walker.feet,
            Vec3::NEG_Y * 7.,
            9.81,
            0.12,
            rules.body(),
            rules.limits(),
        )
        .unwrap();
    assert!(matches!(would_land.support, Support::Floor { .. }));
    assert_eq!(would_land.velocity.y, 0.);
    assert!(begin(&mut walker, &stone, &rules, 1. / 60.));
    let launch = walker.balance.launch.unwrap();
    assert_eq!(launch.velocity, Vec3::new(0.7, -7., -3.));
    assert_eq!(launch.safe, jump.from);
    assert_eq!(walker.feet, Vec3::Y * 0.4);
}

#[test]
fn an_ordinary_hop_a_long_roll_and_a_missing_skin_keep_their_controller() {
    let rules = WalkRules::in_metres();
    for (height, speed, ready) in [(0.68, -3., true), (5., -9.7, true), (3., -7., false)] {
        let mut jump = Jump::fall(Vec3::Y * height, Vec2::ZERO, &rules);
        jump.rises_m_s = speed;
        let mut walker = Walker {
            feet: Vec3::Y * 0.12,
            posture: Posture::InTheAir(jump),
            ..default()
        };
        walker.balance.ready = ready;
        assert!(!begin(&mut walker, &square(), &rules, 1. / 60.));
        assert_eq!(walker.posture, Posture::InTheAir(jump));
    }
}

#[test]
fn a_deliberate_drop_needs_a_fresh_press_and_waits_for_a_free_pose() {
    let rules = WalkRules::in_metres();
    let mut walker = Walker::default();
    walker.balance.ready = true;
    walker.balance.read(false, true);
    assert!(!begin(&mut walker, &square(), &rules, 0.01));
    walker.balance.read(true, true);
    assert!(begin(&mut walker, &square(), &rules, 0.01));
    assert!(walker.balance.down());
    assert_eq!(walker.balance.launch.unwrap().velocity, Vec3::ZERO);
}

use super::{
    scene::{Fall, Outcome},
    terrain::Street,
};

/// Bind joints in the template's m04 order. This fixture needs no art, display or renderer.
fn m04() -> Skin {
    let parents = [
        Some(15),
        Some(0),
        Some(1),
        Some(1),
        Some(3),
        Some(4),
        Some(1),
        Some(6),
        Some(7),
        Some(0),
        Some(9),
        Some(10),
        Some(0),
        Some(12),
        Some(13),
        None,
    ];
    let bind = [
        [0., 0.86652, 0.],
        [0., 0.13224, 0.],
        [0., 0.47502, 0.],
        [0.17922, 0.39672, 0.],
        [0.08287, -0.2958, -0.00696],
        [0.08927, -0.23838, 0.04542],
        [-0.17922, 0.39672, 0.],
        [-0.06684, -0.2958, -0.0095],
        [-0.10287, -0.23838, 0.05142],
        [0.11818, 0., -0.01878],
        [0.02086, -0.38802, 0.],
        [0., -0.38802, 0.],
        [-0.14079, 0., -0.0075],
        [-0.02484, -0.38802, 0.],
        [0., -0.38802, 0.],
        [0.; 3],
    ]
    .map(|at| Transform::from_translation(Vec3::from_array(at)));
    Skin {
        nodes: vec![],
        bind: bind.to_vec(),
        parents: parents.to_vec(),
        scale: 1.,
    }
}

fn street(stone: &Stone) -> Street<'_> {
    Street {
        stone,
        rules: WalkRules::in_metres(),
        posts: vec![],
        closed_gate: None,
    }
}

fn drop_at(skin: &Skin, street: &Street, at: Vec3, velocity: Vec3) -> Fall {
    let launch = Launch {
        velocity,
        shove: Vec3::ZERO,
        safe: Vec3::ZERO,
    };
    Fall::new(
        skin,
        street,
        launch,
        Transform::from_translation(at),
        &skin.bind,
        None,
        0.,
    )
    .unwrap()
}

#[test]
fn wrists_and_ankles_carry_real_mass_and_one_shove_has_one_impulse() {
    let skin = m04();
    let stone = square();
    let street = street(&stone);
    let launch = Launch {
        velocity: Vec3::Z * 4.5,
        shove: Vec3::X * 45.,
        safe: Vec3::ZERO,
    };
    let mut previous = skin.bind.clone();
    previous[3].rotation = Quat::from_rotation_x(0.5);
    let fall = Fall::new(
        &skin,
        &street,
        launch,
        Transform::IDENTITY,
        &skin.bind,
        Some(&previous),
        0.025,
    )
    .unwrap();
    assert_eq!(fall.body.bodies().count(), 15);
    for bone in [5, 8, 11, 14] {
        assert!(fall.body.rig.body().parts.iter().any(|p| p.bone == bone));
    }
    let momentum = fall.drive.momentum(fall.app.world());
    assert!(
        momentum.distance(launch.velocity * RULES.mass_kg + launch.shove) < 0.001,
        "{momentum:?}"
    );
}

#[test]
fn the_solver_clock_stops_and_protective_input_cannot_kick_the_body_in_air() {
    let skin = m04();
    let stone = square();
    let street = street(&stone);
    let mut fall = drop_at(&skin, &street, Vec3::Y * 3., Vec3::NEG_Z * 1.5);
    let mut w = Walker {
        feet: Vec3::Y * 3.,
        ..default()
    };
    let before = fall.body.rig.hips(fall.app.world()).unwrap();
    for _ in 0..60 {
        assert_eq!(
            fall.advance(&skin, &street, &mut w, &skin.bind, Vec3::X, 0.),
            Outcome::Down
        );
    }
    assert_eq!(fall.body.rig.hips(fall.app.world()).unwrap(), before);
    for _ in 0..18 {
        assert_eq!(
            fall.advance(&skin, &street, &mut w, &skin.bind, Vec3::X, 1. / 60.),
            Outcome::Down
        );
    }
    let v = fall.drive.momentum(fall.app.world()) / RULES.mass_kg;
    assert!(
        v.x.abs() < 0.02 && (v.z + 1.5).abs() < 0.03 && (v.y + 2.97).abs() < 0.06,
        "{v:?}"
    );
    assert!(!fall.body.support(fall.app.world()));
}

#[test]
fn a_hard_landing_braces_settles_and_returns_control_on_the_paving() {
    for rate in [20, 60, 144] {
        let skin = m04();
        let stone = square();
        let street = street(&stone);
        let at = Vec3::Y * 0.65;
        let mut fall = drop_at(&skin, &street, at, Vec3::new(0., -7., -1.4));
        let mut w = Walker {
            feet: at,
            ..default()
        };
        let mut recovered = false;
        for frame in 1..=rate * 3 {
            let result = fall.advance(
                &skin,
                &street,
                &mut w,
                &skin.bind,
                Vec3::X,
                1. / rate as f32,
            );
            assert_ne!(result, Outcome::Unsafe);
            assert!(w.feet.is_finite());
            if result == Outcome::Up {
                assert_eq!(w.posture, Posture::Crouched);
                assert!(w.feet.y.abs() < 0.001);
                assert!(fall.body.bodies().next().is_none());
                println!(
                    "active fall {rate} Hz, control {:.3}s at {:?}, {:?}",
                    frame as f32 / rate as f32,
                    w.feet,
                    fall.body.rig.metrics()
                );
                recovered = true;
                break;
            }
        }
        assert!(
            recovered,
            "{rate} Hz at {:?}, {:?}",
            w.feet,
            fall.body.rig.metrics()
        );
    }
}
