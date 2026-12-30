use super::*;
use crate::home::on_foot::walker::WalkRules;
use crate::home::{layout::builtin_table, text::HomeText};
use bevy::ecs::system::RunSystemOnce;

fn both_ways() -> [Doorway; 2] {
    entrances(32.)
}

#[test]
fn only_the_new_stair_gets_panels_and_the_solids_follow_the_picture() {
    let mut world = World::new();
    let table = builtin_table();
    let [west, east] = entrances(table.root_height_m());
    world.insert_resource(HomeLook {
        table,
        text: HomeText::builtin().unwrap(),
    });
    world.init_resource::<MovingSolids>();
    world.init_resource::<Assets<Mesh>>();
    world.init_resource::<Assets<StandardMaterial>>();
    world.init_resource::<Time<Virtual>>();
    world.spawn(Name::new("Processional stair | Paired outlet ramps"));
    world.run_system_once(install).unwrap();
    assert!(!world.contains_resource::<Passage>());
    world.run_system_once(leave).unwrap();

    // Both models may be present while levels change.
    world.spawn(Name::new(STAIR));
    world.spawn(Name::new(STAIR));
    world.run_system_once(install).unwrap();
    world.insert_resource(OnFoot::at(west.sill - west.inward * 8., Vec2::ZERO));
    world
        .resource_mut::<Time<Virtual>>()
        .advance_by(std::time::Duration::from_millis(100));
    world.run_system_once(swing).unwrap();
    let expected = world.resource::<Passage>().boxes();
    assert!(expected[0].spin_rad_s.abs() > 0.);
    assert_eq!(
        expected[2].placed,
        HingedDoor::default().leaves(east)[0].placed
    );
    let mut panels = world.query::<(&Panel, &Transform)>();
    assert_eq!(panels.iter(&world).count(), 4);
    for (panel, at) in panels.iter(&world) {
        assert_eq!(*at, expected[panel.0].placed);
    }
    let sight = |world: &World| {
        let eye = east.sill + Vec3::Y * 4.;
        world
            .resource::<MovingSolids>()
            .ball_way(eye - Vec3::X * 4., eye + Vec3::X * 4., 0.2)
    };
    assert!(sight(&world) < 1.);
    world.run_system_once(leave).unwrap();
    assert_eq!(sight(&world), 1.);
    assert!(!world.contains_resource::<Checked>());
}

#[test]
fn a_runner_can_cross_from_both_terraces_without_meeting_a_moving_leaf() {
    let rules = WalkRules::trial();
    for hz in [20., 60., 144.] {
        for side in [-1., 1.] {
            let mut gates = both_ways().map(|door| (door, HingedDoor::default()));
            let mut feet = Vec3::new(2. + side * 30., 32. + 9.5, 184.5);
            while (feet.x - 2.) * side > -30. {
                for (door, gate) in &mut gates {
                    gate.step(*door, &[feet], 1. / hz);
                    for leaf in gate.leaves(*door) {
                        assert!(
                            leaf.gap(feet.xz()).units > rules.body().radius_m,
                            "{hz} Hz, {feet:?}"
                        );
                    }
                }
                feet.x -= side * rules.scale.metres(rules.run_m_s) / hz;
            }
        }
    }
}

#[test]
fn the_two_ends_open_inward_for_a_person_on_either_side() {
    for door in both_ways() {
        for side in [-1., 1.] {
            let mut gate = HingedDoor::default();
            let start = gate.leaves(door);
            let across = Vec3::Y.cross(door.inward);
            let feet = door.sill + side * door.inward * 10.;
            for _ in 0..60 {
                gate.step(door, &[door.sill + Vec3::Y * 14.5, feet], 1. / 60.);
            }
            let opened = gate.leaves(door);
            let body = WalkRules::trial().body();
            let mut width = door.width;
            for (closed, leaf) in start.into_iter().zip(opened) {
                let sign = (closed.placed.translation - door.sill).dot(across).signum();
                let pivot = |b: MovingBox| b.placed.transform_point(Vec3::X * sign * b.half.x);
                assert!(pivot(closed).distance(pivot(leaf)) < 0.0001);
                assert!((leaf.placed.translation - door.sill).dot(door.inward) > 0.8);
                assert!(!leaf.carries);
                assert_eq!(leaf.velocity, Vec3::ZERO);
                let free = leaf.gap(door.sill.xz()).units;
                width = width.min(2. * free);
            }
            assert!(width >= 3. * body.radius_m, "clear width {width}");
            assert!(door.height >= 6.);
        }
    }
}

#[test]
fn people_above_the_landing_do_not_open_it_and_a_fallen_person_keeps_it_open() {
    let [west, east] = both_ways();
    let mut gate = HingedDoor::default();
    let high = west.sill + Vec3::Y * (24. - 9.5);
    assert!(!gate.step(west, &[high, east.sill], 0.25));
    assert_eq!(gate.angle_rad(), 0.);
    for _ in 0..5 {
        gate.step(west, &[west.sill - west.inward * 9.], 0.2);
    }
    let open = gate.angle_rad();
    assert!(open > 1.5);
    for _ in 0..30 {
        gate.step(west, &[west.sill], 0.1);
    }
    assert_eq!(gate.angle_rad(), open);
    for _ in 0..15 {
        gate.step(west, &[], 0.1);
    }
    assert_eq!(gate.angle_rad(), open);
    for _ in 0..20 {
        gate.step(west, &[], 0.1);
    }
    assert_eq!(gate.angle_rad(), 0.);
}

#[test]
fn the_leaf_waits_for_the_sweep_and_resumes_from_rest() {
    let door = both_ways()[0];
    let mut gate = HingedDoor::default();
    let occupied = door.sill + door.inward * 1.3 + Vec3::Z;
    for _ in 0..8 {
        gate.step(door, &[occupied], 0.2);
    }
    assert!(gate.angle_rad() < 0.5);
    let approach = door.sill - door.inward * 9.;
    assert!(gate.step(door, &[approach], 0.1));
    let [left, right] = gate.leaves(door);
    assert!(left.spin_rad_s < 0. && right.spin_rad_s > 0.);
    assert!(left.velocity.dot(door.inward) > 0.);
    let angle = gate.angle_rad();
    gate.step(door, &[approach], 0.);
    assert_eq!(gate.angle_rad(), angle);
    assert_eq!(gate.leaves(door)[0].velocity, Vec3::ZERO);
}

#[test]
fn an_opening_clears_the_camera_ray_and_leaves_the_other_door_shut() {
    let [west, east] = both_ways();
    let mut gate = HingedDoor::default();
    let mut solids = MovingSolids::default();
    let through = |door: Doorway, solids: &MovingSolids| {
        let eye = door.sill + Vec3::Y * 4.8;
        solids.ball_way(eye - door.inward * 5., eye + door.inward * 5., 0.25)
    };
    solids.set(OWNER, gate.leaves(west).to_vec());
    assert!(through(west, &solids) < 1.);
    for _ in 0..60 {
        gate.step(west, &[west.sill - west.inward * 8.], 1. / 60.);
    }
    let mut boxes = gate.leaves(west).to_vec();
    boxes.extend(HingedDoor::default().leaves(east));
    solids.set(OWNER, boxes);
    assert_eq!(through(west, &solids), 1.);
    assert!(through(east, &solids) < 1.);
}
