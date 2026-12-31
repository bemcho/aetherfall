use super::*;
use gt_collision::Support;
mod loader;
mod private_rig;

use super::super::{
    jump::Jump,
    solid::Square,
    walker::{Posture, WalkRules},
};

fn square() -> Stone {
    Stone::Square(Square::flat(Vec3::ZERO))
}

/// A continuous strip with landings before and after the steps. Perpendicular
/// to the edge is +Z. Positive height goes uphill. The risers are solid, too.
fn treads(height: f32, depth: f32, count: i32) -> Stone {
    let mut paving = Square::flat(Vec3::ZERO);
    let mut faces = Vec::new();
    let mut last = Vec3::new(0., -(count / 2) as f32 * height, -10.);
    let side = Vec3::X * 5.;
    let mut join = |next| {
        let [a, b, c, d] = [last - side, last + side, next + side, next - side];
        faces.extend([[a, c, b], [a, d, c]]);
        last = next;
    };
    for edge in 0..count {
        let z = (edge - count / 2) as f32 * depth;
        let y = (edge - count / 2) as f32 * height;
        join(Vec3::new(0., y, z));
        join(Vec3::new(0., y + height, z));
    }
    join(Vec3::new(0., (count - count / 2) as f32 * height, 10.));
    paving.mesh = gt_collision::SolidMesh::new(&faces).unwrap();
    paving.faces = faces;
    Stone::Square(paving)
}

#[test]
fn the_same_shove_can_be_caught_on_paving_or_against_a_wall_but_not_over_a_drop() {
    use super::catch::Landing;
    let rules = WalkRules::in_metres();
    let w = Walker::default();
    let push = Vec2::X * RULES.shove_ns;
    let open = square();
    let step = catch::landing(&w, &open, &rules, push);
    assert!(matches!(step,Landing::Step(shift) if shift.x>0.15 && shift.x<0.30));
    let mut wall = Square::flat(Vec3::ZERO);
    let a = Vec3::new(0.42, 0., -2.);
    let b = Vec3::new(0.42, 0., 2.);
    wall.faces.extend([
        [a, b, a + 2. * Vec3::Y],
        [b, b + 2. * Vec3::Y, a + 2. * Vec3::Y],
    ]);
    wall.mesh = gt_collision::SolidMesh::new(&wall.faces).unwrap();
    assert!(matches!(
        catch::landing(&w, &Stone::Square(wall), &rules, push),
        Landing::Palm(_)
    ));
    let mut end = Square::flat(Vec3::ZERO);
    for corner in end.faces.iter_mut().flatten() {
        corner.x = corner.x.min(0.001);
    }
    end.mesh = gt_collision::SolidMesh::new(&end.faces).unwrap();
    assert!(matches!(
        catch::landing(&w, &Stone::Square(end), &rules, push),
        Landing::Fall
    ));
}

#[test]
fn early_countersteering_shortens_a_stumble_without_stopping_the_camera() {
    let stone = square();
    let distance = |counter: f32| {
        let mut walk = OnFoot::at(Vec3::ZERO, Vec2::ZERO);
        walk.rules = WalkRules::in_metres();
        walk.walker.balance.ready = true;
        walk.walker.balance.read(true, false);
        walk.steering.runs = true;
        assert!(!takes_over(&mut walk, &stone, 1. / 60.));
        walk.steering.right = counter;
        for _ in 0..45 {
            let before = walk.walker;
            react(&mut walk, before, &stone, 1. / 60.);
        }
        walk.walker.feet.x
    };
    assert!(distance(0.) > 0.15);
    assert!(distance(-1.) < distance(0.) * 0.55);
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
    // With both feet supported this is a controlled squat, even above 2.2 m.
    assert!(!begin(&mut walker, &stone, &rules, 1. / 60.));
    walker.balance.read(true, true);
    assert!(begin(&mut walker, &stone, &rules, 1. / 60.));
    let launch = walker.balance.launch.unwrap();
    assert_eq!(launch.velocity, Vec3::new(0.7, -7., -3.));
    assert_eq!(launch.safe, jump.from);
    assert_eq!(walker.feet, Vec3::Y * 0.4);
}

#[test]
fn land_on_a_tread_unless_both_prospective_plants_miss_the_edge() {
    let rules = WalkRules::in_metres();
    let mut jump = Jump::fall(Vec3::Y * 3., Vec2::Y * 2., &rules);
    jump.rises_m_s = -7.;
    let mut w = Walker {
        feet: Vec3::new(0., 0.4, -0.16),
        velocity_m_s: Vec2::Y * 2.,
        posture: Posture::InTheAir(jump),
        ..default()
    };
    w.balance.ready = true;
    for stone in [square(), treads(0.18, 0.46, 5), treads(-0.18, 0.46, 5)] {
        assert!(!begin(&mut w, &stone, &rules, 1. / 60.));
    }
    let mut end = Square::flat(Vec3::ZERO);
    for corner in end.faces.iter_mut().flatten() {
        corner.z = corner.z.min(0.);
    }
    end.mesh = gt_collision::SolidMesh::new(&end.faces).unwrap();
    assert!(begin(&mut w, &Stone::Square(end), &rules, 1. / 60.));
    assert_eq!(w.balance.launch.unwrap().velocity, Vec3::new(0., -7., 2.));
}

#[test]
fn an_ordinary_hop_a_long_roll_and_a_missing_skin_keep_their_controller() {
    let rules = WalkRules::in_metres();
    for (height, speed, ready) in [
        (0.68, -3., true),
        (2.2, -6., true),
        (4.99, -9.6, true),
        (5., -9.7, true),
        (3., -7., false),
    ] {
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

#[test]
fn clamping_a_flexed_knee_preserves_the_ankle_target() {
    let skin = m04();
    let mut local = skin.bind.clone();
    let mut worst = 0_f32;
    for (i, bend, off_axis) in [
        (4, -1.23, 0.28),
        (7, -1.4, -0.23),
        (10, 1.52, 0.39),
        (13, 2.1, -0.26),
    ] {
        local[i].rotation = Quat::from_euler(EulerRot::XZY, bend, off_axis, 0.21);
        let endpoint = |joints: &[Transform]| {
            let upper = joints[i - 1].rotation;
            let lower = joints[i].rotation;
            upper * (joints[i].translation + lower * joints[i + 1].translation)
        };
        let was = endpoint(&local);
        let end_rotation = local[i - 1].rotation * local[i].rotation * local[i + 1].rotation;
        skin.fit_hinges(&mut local);
        worst = worst.max(endpoint(&local).distance(was));
        assert!(local[i].rotation.y.abs() < 0.0001 && local[i].rotation.z.abs() < 0.0001);
        let after = local[i - 1].rotation * local[i].rotation * local[i + 1].rotation;
        assert!(end_rotation.dot(after).abs() > 0.99999);
    }
    assert!(worst < 0.0001, "worst error {worst} m");
}

#[test]
fn a_palms_reach_stops_on_the_detected_plane_and_the_far_arm_is_unchanged() {
    let skin = m04();
    for side in [-1., 1.] {
        let mut local = skin.bind.clone();
        let goal = Vec3::new(side * 0.52, 1.29, 0.04);
        skin.reach(&mut local, goal, 1.);
        let (near, far) = if side > 0. { (3, 6) } else { (6, 3) };
        let shoulder = local[0].translation + local[1].translation + local[near].translation;
        let elbow = local[near].rotation * local[near + 1].translation;
        let wrist = shoulder
            + elbow
            + local[near].rotation * local[near + 1].rotation * local[near + 2].translation;
        assert!((wrist.distance(goal) - 0.045).abs() < 0.001, "{wrist:?}");
        assert_eq!(local[far], skin.bind[far]);
    }
}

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
        roadside: false,
    }
}

fn street(stone: &Stone) -> Street<'_> {
    Street {
        stone,
        rules: WalkRules::in_metres(),
        posts: vec![],
        closed_gate: None,
        moving: vec![],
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
fn the_legs_take_the_landing_and_the_braking_load_without_moving_the_ankles() {
    let skin = m04();
    let stone = square();
    let sample = |height: f32, speed: f32| {
        let mut walk = OnFoot::at(Vec3::ZERO, Vec2::ZERO);
        walk.rules = WalkRules::in_metres();
        walk.walker.balance.ready = true;
        let mut before = walk.walker;
        before.velocity_m_s = Vec2::NEG_Y * speed;
        if height > 0. {
            let mut drop = Jump::fall(Vec3::Y * height, Vec2::ZERO, &walk.rules);
            drop.rises_m_s = -(2. * walk.rules.jump.gravity_m_s2() * height).sqrt();
            before.posture = Posture::InTheAir(drop);
        }
        let mut peak = 0_f32;
        let mut lost = 0_f32;
        let mut flex = 0_f32;
        let mut last = 0_f32;
        for _ in 0..90 {
            react(&mut walk, before, &stone, 1. / 60.);
            let mut shown = skin.bind.clone();
            skin.loading(&mut shown, walk.walker.balance, walk.walker.facing);
            let ankle = |local: &[Transform], i: usize| {
                (local[15] * local[0] * local[i] * local[i + 1] * local[i + 2]).translation
            };
            for thigh in [9, 12] {
                lost = lost.max(ankle(&shown, thigh).distance(ankle(&skin.bind, thigh)));
                flex = flex.max(
                    shown[thigh + 1]
                        .rotation
                        .angle_between(skin.bind[thigh + 1].rotation),
                );
            }
            last = skin.bind[0].translation.y - shown[0].translation.y;
            if last > 0.04 {
                for [upper, lower, _] in skin.layout().legs {
                    let thigh = skin.joint(&shown, lower).translation
                        - skin.joint(&shown, upper).translation;
                    assert!(
                        thigh.z > 0.07 && thigh.x.abs() < 0.06,
                        "knee bent sideways at {last} m: {thigh:?}"
                    );
                }
            }
            peak = peak.max(last);
            before = walk.walker;
        }
        println!(
            "weight drop {height}, stop {speed}, squat {peak:.3}, slip {lost:.3}, knee {flex:.3}, last {last:.3}"
        );
        assert!(lost < 0.015 && last.abs() < 0.005, "{lost} / {last}");
        (peak, flex)
    };
    let (hop, hop_knee) = sample(0.68, 0.);
    let (deeper, knee) = sample(1.7, 0.);
    let (brake, stop_knee) = sample(0., 4.5);
    assert!(hop > 0.045 && deeper > hop + 0.035 && deeper < 0.35);
    assert!(hop_knee > 0.25 && knee > hop_knee);
    assert!(brake > 0.02 && stop_knee > 0.15);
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
fn the_swinging_arm_keeps_turning_without_accelerating_the_walker() {
    use avian3d::prelude::{AngularVelocity, LinearVelocity};
    let skin = m04();
    let stone = square();
    let street = street(&stone);
    let launch = Launch {
        velocity: Vec3::new(1.5, -2., 4.),
        shove: Vec3::ZERO,
        safe: Vec3::ZERO,
    };
    let yaw = Quat::from_rotation_y(1.2);
    let mut previous = skin.bind.clone();
    // The animation can supply either sign of the same rotation.
    previous[3].rotation = -Quat::from_rotation_x(-0.1);
    let fall = Fall::new(
        &skin,
        &street,
        launch,
        Transform::from_rotation(yaw),
        &skin.bind,
        Some(&previous),
        0.025,
    )
    .unwrap();
    let world = fall.app.world();
    let mut parts = fall.body.bodies().zip(&fall.body.rig.body().parts);
    let pelvis = parts.next().unwrap().0;
    let wrist = parts.find(|(_, part)| part.bone == 5).unwrap().0;
    let speed = |e| world.get::<LinearVelocity>(e).unwrap().0;
    let spin = world.get::<AngularVelocity>(wrist).unwrap().0;
    assert!(spin.distance(yaw * Vec3::X * 4.) < 0.001, "{spin:?}");
    assert!(speed(wrist).distance(speed(pelvis)) > 1.);
    let momentum = fall.drive.momentum(world);
    assert!(momentum.distance(launch.velocity * RULES.mass_kg) < 0.001);
}

#[test]
fn unusable_pose_history_leaves_the_original_fall_and_shove_intact() {
    use avian3d::prelude::{AngularVelocity, LinearVelocity};
    let skin = m04();
    let stone = square();
    let street = street(&stone);
    let launch = Launch {
        velocity: Vec3::NEG_Y * 5.,
        shove: Vec3::X * RULES.shove_ns,
        safe: Vec3::ZERO,
    };
    let velocities = |previous: Option<&[Transform]>, dt| {
        let fall = Fall::new(
            &skin,
            &street,
            launch,
            Transform::IDENTITY,
            &skin.bind,
            previous,
            dt,
        )
        .unwrap();
        let world = fall.app.world();
        fall.body
            .bodies()
            .map(|e| {
                (
                    world.get::<LinearVelocity>(e).unwrap().0,
                    world.get::<AngularVelocity>(e).unwrap().0,
                )
            })
            .collect::<Vec<_>>()
    };
    let mut previous = skin.bind.clone();
    previous[3].rotation = Quat::from_rotation_x(0.5);
    let rigid = velocities(None, 0.);
    assert_eq!(velocities(Some(&previous), 0.), rigid);
    assert_eq!(velocities(Some(&previous), 0.101), rigid);
    assert_eq!(velocities(Some(&previous[..5]), 0.025), rigid);
}

#[test]
fn the_walkers_brace_keeps_the_signed_turn_on_a_negated_head_rotation() {
    use avian3d::prelude::{ConstantTorque, Rotation};
    use gt_ragdoll::PartKind;
    let skin = m04();
    let stone = square();
    let mut fall = drop_at(&skin, &street(&stone), Vec3::Y, Vec3::ZERO);
    let head = fall
        .body
        .bodies()
        .zip(&fall.body.rig.body().parts)
        .find(|(_, part)| part.kind == PartKind::Head)
        .unwrap()
        .0;
    let world = fall.app.world_mut();
    // Both signs occur on the installed figures. For this sign the old
    // controller bends back at the cap. A short arc would bend forward.
    world.get_mut::<Rotation>(head).unwrap().0 = -Quat::IDENTITY;
    let dt = 1. / 120.;
    fall.drive
        .step(world, &fall.body.rig, Vec3::ZERO, false, dt);
    let expected = Vec3::NEG_X * RULES.extremity_nm * (1. - dt / RULES.brace_s);
    let torque = world.get::<ConstantTorque>(head).unwrap().0;
    assert!(torque.distance(expected) < 1e-5, "{torque:?}");
}

#[test]
fn support_releases_the_brace_and_losing_it_reengages_the_limbs() {
    use avian3d::prelude::{ConstantTorque, RevoluteJoint};
    let skin = m04();
    let stone = square();
    let mut fall = drop_at(&skin, &street(&stone), Vec3::Y, Vec3::ZERO);
    let world = fall.app.world_mut();
    let mut hinges = world.query::<&RevoluteJoint>();
    let half = RULES.brace_s * 0.5;
    for (supported, dt, effort) in [
        (true, half, 0.30),
        (true, half, 0.),
        (false, 1. / 120., 0.35),
        (true, 1. / 120., 0.),
    ] {
        fall.drive
            .step(world, &fall.body.rig, Vec3::X, supported, dt);
        let mut bends = Vec::new();
        for joint in hinges.iter(world) {
            assert_eq!(joint.motor.enabled, effort > 0.);
            if joint.motor.enabled {
                assert!((joint.motor.max_torque - RULES.limb_nm * effort).abs() < 1e-5);
                bends.push(joint.motor.target_position);
            }
        }
        let mut net = Vec3::ZERO;
        let mut peak = 0_f32;
        for entity in fall.body.bodies() {
            let torque = world.get::<ConstantTorque>(entity).unwrap().0;
            net += torque;
            peak = peak.max(torque.length());
        }
        assert!(net.length() < 1e-4, "{net:?}");
        if effort > 0. {
            // Both elbows bend back and both knees forward. Steering leads on one side.
            bends.sort_by(f32::total_cmp);
            assert_eq!(bends.len(), 4);
            assert!(bends[0] < bends[1] && bends[1] < 0.);
            assert!(0. < bends[2] && bends[2] < bends[3]);
            assert!(peak > 0.);
        } else {
            assert_eq!(peak, 0.);
        }
    }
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
        println!("m04 {rate} Hz {:?}", fall.trace);
        assert!(
            fall.trace.max_sole_depth_m <= 0.05 && fall.trace.last_sole_depth_m <= 0.01,
            "boot went through paving at {rate} Hz, {:?}",
            fall.trace
        );
        assert!(
            recovered,
            "{rate} Hz at {:?}, {:?}",
            w.feet,
            fall.body.rig.metrics()
        );
    }
}

fn pose_app(dt: f32) -> (App, Entity) {
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TransformPlugin))
        .insert_resource(Time::<Fixed>::from_hz(20.))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
            dt,
        )));
    add(&mut app);
    app.insert_resource(square());
    let mut skin = m04();
    let figure = app.world_mut().spawn(Transform::IDENTITY).id();
    for &pose in &skin.bind {
        skin.nodes.push(app.world_mut().spawn(pose).id());
    }
    let hip = skin.nodes[0];
    app.world_mut().entity_mut(figure).insert(skin);
    let mut walk = OnFoot::at(Vec3::ZERO, Vec2::ZERO);
    walk.rules = WalkRules::in_metres();
    walk.figure = figure;
    walk.active = true;
    app.insert_resource(walk);
    app.finish();
    app.cleanup();
    (app, hip)
}

fn start_fall(app: &mut App, dt: f32) {
    let walk = app.world_mut().resource_mut::<OnFoot>().into_inner();
    walk.walker.balance.ready = true;
    walk.walker.balance.read(true, true);
    assert!(begin(&mut walk.walker, &square(), &walk.rules, dt));
}

#[test]
fn a_missing_skin_or_bone_breaks_the_motion_history_before_a_fall() {
    // At 5 ms the first frame ends before the 120 Hz solver tick. We can
    // inspect exactly the velocities that the pose system handed to physics.
    const DT: f32 = 0.005;
    #[derive(Debug)]
    enum Gap {
        None,
        Skin,
        Bone,
    }
    for gap in [Gap::None, Gap::Skin, Gap::Bone] {
        let (mut app, _) = pose_app(DT);
        let actor = app.world().resource::<OnFoot>().figure;
        let arm = app.world().get::<Skin>(actor).unwrap().nodes[3];
        app.world_mut().get_mut::<Transform>(arm).unwrap().rotation = Quat::from_rotation_x(0.3);
        app.update();
        match gap {
            Gap::None => {}
            Gap::Skin => {
                let skin = app.world_mut().entity_mut(actor).take::<Skin>().unwrap();
                app.update();
                app.world_mut().entity_mut(actor).insert(skin);
            }
            Gap::Bone => {
                let local = app.world_mut().entity_mut(arm).take::<Transform>().unwrap();
                app.update();
                app.world_mut().entity_mut(arm).insert(local);
            }
        }
        app.world_mut().get_mut::<Transform>(arm).unwrap().rotation = Quat::IDENTITY;
        start_fall(&mut app, DT);
        app.update();
        let stage = app.world().get_non_send::<scene::Stage>().unwrap();
        let fall = stage.active_fall().unwrap();
        let speeds = fall.body.rig.speed(fall.app.world());
        match gap {
            Gap::None => assert!(speeds.1 > 1., "{speeds:?}"),
            Gap::Skin | Gap::Bone => assert_eq!(speeds, (0., 0.), "{gap:?}"),
        }
    }
}

#[test]
fn a_real_fixed_world_in_the_pose_system_pauses_and_leaves_no_actor_or_clock_behind() {
    use std::time::Duration;
    let (mut app, hip) = pose_app(1. / 60.);
    start_fall(&mut app, 1. / 60.);
    for _ in 0..15 {
        app.update();
    }
    let original = app.world().resource::<Time<Fixed>>().timestep();
    assert_eq!(original, Duration::from_millis(50));
    assert!(app.world().resource::<OnFoot>().walker.balance.down());
    let at = *app.world().get::<Transform>(hip).unwrap();
    app.world_mut().resource_mut::<OnFoot>().active = false;
    for _ in 0..8 {
        app.update();
    }
    assert_eq!(*app.world().get::<Transform>(hip).unwrap(), at);
    app.world_mut().remove_resource::<OnFoot>();
    app.update();
    assert!(
        !app.world()
            .get_non_send::<scene::Stage>()
            .unwrap()
            .has_player()
    );
    assert_eq!(app.world().resource::<Time<Fixed>>().timestep(), original);
}

#[test]
fn a_low_ceiling_keeps_the_rise_down() {
    let stone = square();
    let street = street(&stone);
    assert!(street.supported(Vec3::Y * 0.4, Posture::Crouched).is_some());
    let mut low = Square::flat(Vec3::ZERO);
    for mut face in low.faces.clone() {
        for p in &mut face {
            p.y += 1.05;
        }
        low.faces.push(face);
    }
    low.mesh = gt_collision::SolidMesh::new(&low.faces).unwrap();
    let blocked = Stone::Square(low);
    let with_beam = Street {
        stone: &blocked,
        ..street
    };
    assert!(
        with_beam
            .supported(Vec3::Y * 0.4, Posture::Crouched)
            .is_none()
    );
}

#[test]
fn a_second_layer_below_the_compass_cannot_prevent_a_rise() {
    use gt_ragdoll::Envelope;
    // Recorded in the installed compass patch, expressed around the launch point
    // in metres. The lower face is 3.905 cm below the chosen paving surface.
    let origin = Vec3::Y * 0.70;
    let mut paving = Square::flat(Vec3::ZERO);
    paving.faces.push(
        [
            Vec3::new(29.833_334, -0.739_054_4, -1.333_333_4),
            Vec3::new(-24.166_666, -0.739_054_4, -1.333_333_4),
            Vec3::new(-24.166_666, -0.739_054_4, 6.666_666_5),
        ]
        .map(|p| p + origin),
    );
    let stone = Stone::Square(paving);
    let street = street(&stone);
    let mut world = World::new();
    let terrain = terrain::Terrain::spawn(&mut world, &street, origin).unwrap();
    let boot = Envelope {
        from: Vec3::new(-1.476_806_4, -0.678_627, 2.071_175_6),
        to: Vec3::new(-1.443_624_7, -0.597_522_85, 2.015_165_8),
        radius: 0.069_134_84,
    };
    assert!(terrain.room_for(&street, &boot, Vec3::ZERO));
}

#[test]
fn only_a_riser_with_a_real_tread_on_each_side_belongs_to_the_floor() {
    use gt_ragdoll::Envelope;
    let permits = |stone: Stone| {
        let street = street(&stone);
        let mut world = World::new();
        let patch = terrain::Terrain::spawn(&mut world, &street, Vec3::ZERO).unwrap();
        let boot = Envelope {
            from: Vec3::new(0., 0.22, -0.05),
            to: Vec3::new(0., 0.22, -0.03),
            radius: 0.07,
        };
        patch.room_for(&street, &boot, Vec3::NEG_Z * 0.4)
    };
    assert!(permits(treads(0.18, 1., 1)));
    // At south 241.75 on the real flight each riser is made of many
    // strips. None of the strips has a whole step's height.
    let Stone::Square(mut tiled) = treads(0.18, 1., 1) else {
        unreachable!()
    };
    tiled.faces.drain(2..4);
    for (low, high) in [(0., 0.13), (0.13, 0.163), (0.163, 0.18)] {
        let a = Vec3::new(-5., low, 0.);
        let b = Vec3::new(5., low, 0.);
        let edge = Vec3::Y * (high - low);
        tiled
            .faces
            .extend([[a, b, a + edge], [b, b + edge, a + edge]]);
    }
    tiled.mesh = gt_collision::SolidMesh::new(&tiled.faces).unwrap();
    assert!(permits(Stone::Square(tiled)));
    assert!(!permits(treads(0.65, 1., 1)));
    let mut wall = Square::flat(Vec3::ZERO);
    let [a, b] = [-Vec3::X, Vec3::X];
    let h = Vec3::Y * 0.18;
    wall.faces.extend([[a, b, a + h], [b, b + h, a + h]]);
    wall.mesh = gt_collision::SolidMesh::new(&wall.faces).unwrap();
    assert!(!permits(Stone::Square(wall)));
}

/// On the lower R19 flight a ray through the joint at south 243.75
/// sees the ground below the stairs. The adjacent blocks still carry a boot.
#[test]
fn a_joint_between_blocks_can_support_a_riser_but_a_missing_tread_cannot() {
    use gt_ragdoll::Envelope;
    let permits = |half_gap: f32| {
        let Stone::Square(mut tiled) = treads(0.10, 1., 1) else {
            unreachable!()
        };
        tiled.faces.drain(..2);
        for (left, right) in [(-5., -half_gap), (half_gap, 5.)] {
            let a = Vec3::new(left, 0., 0.);
            let b = Vec3::new(right, 0., 0.);
            let back = Vec3::NEG_Z * 3.;
            tiled
                .faces
                .extend([[a, b, a + back], [b, b + back, a + back]]);
        }
        tiled.mesh = gt_collision::SolidMesh::new(&tiled.faces).unwrap();
        let stone = Stone::Square(tiled);
        let place = street(&stone);
        let mut world = World::new();
        let terrain = terrain::Terrain::spawn(&mut world, &place, Vec3::ZERO).unwrap();
        let heel = Envelope {
            from: Vec3::new(0., 0.104, 0.038),
            to: Vec3::new(0., 0.151, 0.020),
            radius: 0.065,
        };
        terrain.room_for(&place, &heel, Vec3::new(0., 0.10, 0.325))
    };
    assert!(permits(0.009));
    assert!(!permits(0.08));
}

#[test]
fn a_rise_can_reach_over_multiple_treads_without_using_a_shelf_as_a_floor() {
    let stairs = treads(0.18, 0.46, 5);
    let site = street(&stairs);
    let from = Vec3::NEG_Z * 0.15;
    let across = Vec3::Z * 0.72;
    let y = site.tread(from, across).unwrap();
    assert!((y - 0.36).abs() < 0.001);
    let wall = treads(0.50, 1., 1);
    assert!(street(&wall).tread(from, across).is_none());
}

#[test]
fn a_contact_on_the_paving_is_not_a_ceiling_and_cannot_mask_a_wall() {
    use gt_ragdoll::Envelope;
    let mut paving = Square::flat(Vec3::ZERO);
    // Both endpoints are from the rejected 0.9% sample on the measured flat drop.
    // The conservative bar around a boot can reach farther than the actual sole.
    let sole = Envelope {
        from: Vec3::new(0.216728, -0.717028, 0.028140),
        to: Vec3::new(0.223625, -0.613266, 0.029507),
        radius: 0.069135,
    };
    let mut world = World::new();
    let test = |world: &mut World, square: Square, bar: &Envelope| {
        let stone = Stone::Square(square);
        let site = street(&stone);
        let terrain = terrain::Terrain::spawn(world, &site, Vec3::Y * 0.65).unwrap();
        terrain.room_for(&site, bar, Vec3::ZERO)
    };
    assert!(test(&mut world, Square::flat(Vec3::ZERO), &sole));
    let a = Vec3::new(0.24, 0., -1.);
    let b = Vec3::new(0.24, 0., 1.);
    paving
        .faces
        .extend([[a, b, a + Vec3::Y], [b, b + Vec3::Y, a + Vec3::Y]]);
    assert!(!test(&mut world, paving, &sole));
    let mut ceiling = Square::flat(Vec3::ZERO);
    for mut tri in ceiling.faces.clone() {
        for corner in &mut tri {
            corner.y += 0.95;
        }
        ceiling.faces.push(tri);
    }
    let head = Envelope {
        from: Vec3::Y * 0.28,
        to: Vec3::Y * 0.3,
        radius: 0.11,
    };
    assert!(!test(&mut world, ceiling, &head));
}

#[test]
fn the_collision_patch_changes_at_the_room_tiles_edge_on_both_crossings() {
    use crate::home::on_foot::ground::{Ground, tests as city};
    use bevy::tasks::{AsyncComputeTaskPool, TaskPool, block_on};
    use gt_ragdoll::Envelope;
    use std::time::{Duration, Instant};
    let mut floor = city::ground_tiles(0., 32., 2.);
    let folder = city::baked("ragdoll-threshold", &floor);
    // Only the replacement tile has this wall. Its boundary is z=24,
    // a few steps in front of the glass at z=20.
    floor.extend(city::wall(Vec3::new(13., 0., 22.), Vec3::X * 0.2, 5.));
    city::rooms::add_rooms(&folder, &floor, city::rooms::HOUSE);
    AsyncComputeTaskPool::get_or_init(TaskPool::default);
    let mut ground = block_on(Ground::open(folder.0.clone(), city::pins(), 0.)).unwrap();
    let outside = Vec3::new(16., 0., 24.1);
    let inside = outside.with_z(23.9);
    let start = Instant::now();
    while !ground.is_held_at(&[outside, inside]) {
        assert!(start.elapsed() < Duration::from_secs(30));
        ground.hold_around(outside, Vec2::NEG_Y);
        std::thread::yield_now();
    }
    let stone = Stone::City(ground);
    assert_eq!(stone.is_indoors(outside), stone.is_indoors(inside));
    let street = Street {
        rules: WalkRules::trial(),
        ..street(&stone)
    };
    let mut world = World::new();
    let mut patch = terrain::Terrain::spawn(&mut world, &street, outside).unwrap();
    let bar = Envelope {
        from: patch.space.metres(Vec3::new(16., 1., 22.)),
        to: patch.space.metres(Vec3::new(16., 1.4, 22.)),
        radius: 0.1,
    };
    for (at, free) in [(outside, true), (inside, false), (outside, true)] {
        patch.update(&mut world, &street, at).unwrap();
        assert_eq!(patch.room_for(&street, &bar, at), free, "at {at:?}");
    }
}

#[test]
fn a_person_or_a_closed_gate_can_interrupt_the_rise_without_moving_the_floor() {
    use crate::home::on_foot::{gate, people::Post};
    use crate::home::walkers::{
        figures::ResidentRules,
        life::{Walker as Resident, WalkerId, crew_member, crew_state},
    };
    let stone = square();
    let mut scene = street(&stone);
    let visitor = Resident {
        height_m: 1.8,
        reach_m: 0.35,
        size: 1.,
        ..crew_member(WalkerId(0), &ResidentRules::as_written())
    };
    let here = Vec3::Y * 0.32;
    let feet = scene.supported(here, Posture::Crouched).unwrap();
    let state = crew_state(false, 0., 1., 1.);
    scene.posts = Post::row_of(&visitor, &state, &Transform::IDENTITY);
    assert!(scene.supported(here, Posture::Crouched).is_none());
    scene.posts = Post::row_of(&visitor, &state, &Transform::from_xyz(0., 2.1, 0.));
    assert_eq!(scene.supported(here, Posture::Crouched), Some(feet));
    scene.closed_gate = Some(-gate::GATEWAY.center());
    assert!(scene.supported(here, Posture::Crouched).is_none());
    scene.closed_gate = None;
    assert_eq!(scene.supported(here, Posture::Crouched), Some(feet));
}

#[test]
fn a_player_resting_next_to_a_wall_can_gather_the_feet_only_on_the_near_side() {
    let mut paving = Square::flat(Vec3::ZERO);
    let a = Vec3::new(0., 0., -2.);
    let b = Vec3::new(0., 0., 2.);
    paving.faces.extend([
        [a, b, a + 2. * Vec3::Y],
        [b, b + 2. * Vec3::Y, a + 2. * Vec3::Y],
    ]);
    paving.mesh = gt_collision::SolidMesh::new(&paving.faces).unwrap();
    let stone = Stone::Square(paving);
    let street = street(&stone);
    let hips = Vec3::new(-0.15, 0.2, 0.);
    assert!(street.supported(hips, Posture::Crouched).is_none());
    let at = street
        .rise_at(hips, Vec3::X)
        .expect("free paving behind the back");
    assert!(at.x < -0.29 && at.x >= -0.6, "{at}");
    assert_eq!(street.supported(at, Posture::Crouched), Some(at));
}

#[test]
fn a_fall_uses_metres_even_when_the_city_is_high_and_three_times_as_large() {
    let skin = m04();
    let mut traces = Vec::new();
    for (rules, base) in [
        (WalkRules::in_metres(), Vec3::ZERO),
        (WalkRules::trial(), Vec3::new(-56., 1600., 82.)),
    ] {
        let unit = rules.scale.metres(1.);
        let stone = Stone::Square(Square::flat(base));
        let loaded = Street {
            rules,
            ..street(&stone)
        };
        let start = base + Vec3::Y * (0.6 * unit);
        let mut fall = drop_at(&skin, &loaded, start, Vec3::new(1.4, -5., 0.));
        let mut w = Walker {
            feet: start,
            ..default()
        };
        w.balance.read(false, true);
        let mut trace = Vec::new();
        for _ in 0..15 {
            assert_eq!(
                fall.advance(&skin, &loaded, &mut w, &skin.bind, Vec3::ZERO, 1. / 60.),
                Outcome::Down
            );
            let hips = fall.body.rig.hips(fall.app.world()).unwrap().translation;
            trace.push(hips);
        }
        traces.push(trace);
    }
    for (i, (a, b)) in traces[0].iter().zip(&traces[1]).enumerate() {
        assert!(a.distance(*b) < 0.02, "frame {i}, {a} versus {b}");
    }
}

#[test]
fn holding_a_release_keeps_the_body_physical_then_lets_the_feet_take_over() {
    let skin = m04();
    let stone = square();
    let street = street(&stone);
    let mut fall = drop_at(&skin, &street, Vec3::ZERO, Vec3::ZERO);
    let mut w = Walker::default();
    w.balance.read(false, true);
    let mut lowest_hip = 1_f32;
    for _ in 0..180 {
        assert_eq!(
            fall.advance(&skin, &street, &mut w, &skin.bind, Vec3::ZERO, 1. / 60.),
            Outcome::Down
        );
        lowest_hip = lowest_hip.min(fall.body.rig.hips(fall.app.world()).unwrap().translation.y);
    }
    assert!(lowest_hip < 0.44, "hips never dropped, lowest {lowest_hip}");
    assert_eq!(fall.body.bodies().count(), 15);
    w.balance.read(false, false);
    for _ in 0..180 {
        if fall.advance(&skin, &street, &mut w, &skin.bind, Vec3::ZERO, 1. / 60.) == Outcome::Up {
            assert_eq!(w.posture, Posture::Crouched);
            return;
        }
    }
    panic!(
        "still down after releasing the key, {:?}",
        fall.body.rig.metrics()
    );
}

#[test]
fn drifting_hips_and_a_missing_contact_reset_the_rest_window() {
    let mut recovery = super::recovery::Recovery::default();
    for _ in 0..120 {
        assert!(!recovery.supported(Vec3::ZERO, false, 1. / 120.));
    }
    for i in 0..60 {
        assert!(!recovery.supported(Vec3::X * (i as f32) * 0.01, true, 1. / 120.));
    }
    for _ in 0..30 {
        recovery.supported(Vec3::ZERO, true, 1. / 120.);
    }
    assert!(recovery.supported(Vec3::ZERO, true, 1. / 120.));
}
