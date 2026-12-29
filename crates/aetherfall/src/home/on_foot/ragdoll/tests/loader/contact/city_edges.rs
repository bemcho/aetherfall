//! Installed stone at the Waterworks and the Cradle. Use the same controller,
//! skin and grip as the metre fixtures at the actual city scale and root.
use super::*;
use crate::home::on_foot::{
    ground::{CityPins, Ground},
    walker::yaw_of,
};
use bevy::tasks::block_on;
use std::time::Instant;

#[test]
#[ignore = "opens R19 cells and the local trials of the surveyor, m04 and f03"]
fn the_western_lip_has_handholds_but_no_room_to_stand() {
    // A reachable lip alone is insufficient. The exit and the
    // horizontal part of the transfer intersect stone here.
    check_lip(Vec3::new(-258.47656, 9.53125, -51.47656), 2.8125, false);
}

#[test]
#[ignore = "opens the R19 approach to the Cradle and the three fitted skins"]
fn jump_to_the_cradle_pier_from_the_open_paving() {
    // The approach is slightly pitched and open to the sky.
    check_lip(Vec3::new(323.5, 13.046875, 42.83203), 6.46, true);
}

fn check_lip(corner: Vec3, pavement: f32, clear_exit: bool) {
    let rules = WalkRules::trial();
    let cells = PathBuf::from(std::env::var_os("AETHERFALL_WALK_CELLS").unwrap());
    let root = 1600.;
    let lip = corner + Vec3::Y * root;
    let at = lip.with_y(root + pavement) - Vec3::X * rules.scale.metres(0.35);
    let behind = lip + Vec3::X * rules.scale.metres(1.40);
    for source in [Source::Tidewarden, Source::Missing, Source::CityAdult] {
        let (mut app, _file) = loaded(source);
        let mesh = Soles::sample(app.world_mut(), f32::INFINITY);
        let mut ground =
            block_on(Ground::open(cells.clone(), CityPins::installed(), root)).unwrap();
        let start = Instant::now();
        while !ground.is_held_at(&[at, behind, at + Vec3::Z * 4., at - Vec3::Z * 4.]) {
            assert!(start.elapsed().as_secs() < 30, "waiting for {corner:?}");
            ground.hold_around(at, Vec2::X);
            std::thread::yield_now();
        }
        let stone = Stone::City(ground);
        let floor = stone.floor(at, 0.07, 0.07).unwrap();
        assert!((at.y - floor.0).abs() < 0.01);
        let at = at.with_y(floor.0);
        let start = stone.step(at, Vec2::ZERO, rules.body(), rules.limits());
        assert!(!start.blocked && !stone.is_in_deep_water(start.feet, rules.limits()));
        let at = start.feet;
        // The fitted hand-climb finishes 0.886 m beyond the lip.
        // Check the installed geometry independently of the grip decision.
        let exit = lip + Vec3::X * rules.scale.metres(0.886);
        let top = stone.floor(exit, 0.05, 0.05).unwrap();
        assert!((top.0 - lip.y).abs() < 0.01 && top.1.y > 0.92);
        assert_eq!(stone.is_clear(exit, rules.body()), clear_exit);
        app.insert_resource(stone);
        {
            let mut walk = app.world_mut().resource_mut::<OnFoot>();
            walk.rules = rules;
            walk.walker.feet = at;
            walk.walker.facing = yaw_of(Vec2::X);
            assert!(walk.walker.balance.ready && walk.walker.has_climb);
        }
        let mut depth = 0_f32;
        let mut held = 0;
        let mut jumped = false;
        for i in 0..225 {
            frame(
                &mut app,
                Steering {
                    jumps: i == 16,
                    forward: f32::from(i == 90 && held > 0),
                    ..default()
                },
            );
            let world = app.world();
            let walk = world.resource::<OnFoot>();
            held += usize::from(crate::home::on_foot::hanging(walk));
            jumped |= matches!(walk.walker.posture, Posture::InTheAir(_));
            if i >= 16 {
                for p in mesh.displayed(world).step_by(7) {
                    let inside = (p.x - lip.x).min(lip.y - p.y);
                    depth = depth.max(rules.scale.real(inside.max(at.y - p.y)));
                }
            }
        }
        let w = app.world().resource::<OnFoot>().walker;
        println!(
            "city grip {corner:?} {source:?} held {held} frames, depth {depth:.4} m, feet {:?}",
            w.feet
        );
        assert!(jumped && w.posture == Posture::Standing);
        if clear_exit {
            assert!(held > 25);
            assert!((w.feet.y - lip.y).abs() < 0.02 && w.feet.x > lip.x);
        } else {
            assert_eq!(held, 0);
            assert!(w.feet.distance(at) < rules.scale.metres(0.01));
        }
        assert!(depth < 0.035);
    }
}

/// The wall between the trees from the owner's evening play. The paving
/// and cap differ by 7.8203125 city units. No rock under the takeoff.
#[test]
#[ignore = "opens the installed R19 wall, paving and the three loaded figures"]
fn jump_from_the_paving_between_the_trees_without_the_left_stone() {
    let rules = WalkRules::trial();
    let cells = PathBuf::from(std::env::var_os("AETHERFALL_WALK_CELLS").unwrap());
    let root = 1600.;
    let wall = -108.5;
    let top = root + 16.296875;
    let ground_y = root + 8.4765625;
    let mut failures = Vec::new();
    for source in [Source::Tidewarden, Source::Missing, Source::CityAdult] {
        let (mut app, _file) = loaded(source);
        let mesh = Soles::sample(app.world_mut(), f32::INFINITY);
        let mut ground =
            block_on(Ground::open(cells.clone(), CityPins::installed(), root)).unwrap();
        let marker = Vec3::new(-109.4, ground_y, -131.48);
        let start = Instant::now();
        while !ground.is_held_at(&[
            marker,
            marker + Vec3::Z * 6.,
            marker - Vec3::Z * 6.,
            marker + Vec3::X * 6.,
        ]) {
            assert!(start.elapsed().as_secs() < 30, "waiting for the paving");
            ground.hold_around(marker, Vec2::X);
            std::thread::yield_now();
        }
        let stone = Stone::City(ground);
        let rise = stone
            .floor(Vec3::new(wall + 0.15, top, -130.93), 0.05, 0.05)
            .unwrap();
        assert!((rise.0 - top).abs() < 0.005 && rise.1.y > 0.92);
        app.insert_resource(stone);
        for (x, z, angle) in [(-110.98, -130.93, -79.6_f32), (-109.40, -131.48, -90.)] {
            let at = Vec3::new(x, ground_y, z);
            let stone = app.world().resource::<Stone>();
            // The camera log rounds to centimetres in city units. Walk
            // the last short stride so the body reaches actual contact
            // instead of spawning exactly on a rounded collision plane.
            let floor = stone.step(
                at - Vec3::X * 0.45,
                Vec2::X * 0.45,
                rules.body(),
                rules.limits(),
            );
            assert!(floor.feet.distance(at) < 0.02, "{at:?} -> {:?}", floor.feet);
            {
                let mut walk = app.world_mut().resource_mut::<OnFoot>();
                let reach = walk.walker.balance.reach;
                assert!(walk.walker.has_climb && walk.walker.balance.ready);
                walk.rules = rules;
                walk.walker = Walker {
                    feet: floor.feet,
                    facing: angle.to_radians(),
                    has_climb: true,
                    ..default()
                };
                walk.walker.balance.ready = true;
                walk.walker.balance.reach = reach;
            }
            let mut held = 0;
            let mut apex = 0_f32;
            let mut worst = (0_f32, 0);
            let mut depth = (0_f32, 0);
            let mut rising = 0_f32;
            for tick in 0..235 {
                let last = app.world().resource::<OnFoot>().walker.feet;
                frame(
                    &mut app,
                    Steering {
                        jumps: tick == 22,
                        forward: f32::from(tick == 100 && held > 0),
                        ..default()
                    },
                );
                let world = app.world();
                let walk = world.resource::<OnFoot>();
                let w = walk.walker;
                assert!(!walk.leave && !w.balance.down());
                if (22..100).contains(&tick) {
                    apex = apex.max(rules.scale.real(w.feet.y - ground_y));
                    let travel = rules.scale.real(w.feet.distance(last));
                    if travel > worst.0 {
                        worst = (travel, tick);
                    }
                }
                if tick >= 22 {
                    for p in mesh.displayed(world).step_by(5) {
                        let inside = (p.x - wall).min(top - p.y);
                        let d = rules.scale.real(inside.max(ground_y - p.y));
                        if tick < 100 {
                            rising = rising.max(d);
                        }
                        if d > depth.0 {
                            depth = (d, tick);
                        }
                    }
                }
                held += usize::from(crate::home::on_foot::hanging(walk));
            }
            let w = app.world().resource::<OnFoot>().walker;
            println!(
                "paving {source:?} at {at:?} held {held}, apex {apex:.4} m, step {worst:?}, approach {rising:.4}, depth {depth:?}, end {:?}",
                w.feet
            );
            if held < 25
                || !(0.64..0.88).contains(&apex)
                || worst.0 > 0.10
                || depth.0 > 0.035
                || w.posture != Posture::Standing
                || (w.feet.y - top).abs() > 0.02
                || w.feet.x <= wall
            {
                failures.push((source, x));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "could not take the exposed lip from the paving {failures:?}"
    );
}
