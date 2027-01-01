use super::*;
use bevy::ecs::system::RunSystemOnce;
use std::time::Duration;

fn empty() -> World {
    let mut world = World::new();
    world.init_resource::<MovingSolids>();
    world.init_resource::<Time<Virtual>>();
    world
}

fn pair(world: &mut World, id: u16, sill: Vec3, yaw: f32, scale: f32) -> Vec<Entity> {
    let mut panels = vec![];
    let turn = Quat::from_rotation_y(yaw);
    for (side, sign) in [("left", -1.), ("right", 1.)] {
        let centre = sill + turn * Vec3::X * (sign * HALF_SPAN * scale);
        let local = Transform::from_translation(centre - Vec3::Y * 32.)
            .with_rotation(turn)
            .with_scale(Vec3::splat(scale));
        let placed = GlobalTransform::from(local.with_translation(centre));
        for level in ["near", "middle", "far"] {
            panels.push(
                world
                    .spawn((
                        Name::new(format!("door-{side}-{level}-{id:03}")),
                        local,
                        placed,
                    ))
                    .id(),
            );
        }
    }
    panels
}

pub(in super::super) fn advance(world: &mut World, seconds: f32) {
    world
        .resource_mut::<Time<Virtual>>()
        .advance_by(Duration::from_secs_f32(seconds));
    world.run_system_once(swing).unwrap();
}

fn through(world: &World, sill: Vec3, inward: Vec3) -> f32 {
    let eye = sill + Vec3::Y * 3.;
    world
        .resource::<MovingSolids>()
        .ball_way(eye - inward * 6., eye + inward * 6., 0.18)
}

/// The entrances of the registered city: 75 of houses and halls, and the foot doors of the two
/// lantern towers, numbered 1 to 78 without 9. `tools/test_walk_city_access.py` reads the count here.
const ENTRANCES: usize = 77;

pub(in super::super) fn installed(tier: &str, root: f32) -> World {
    let city = std::env::var_os("AETHERFALL_CITY_DIR").map_or_else(
        || {
            std::env::home_dir()
                .expect("player data folder")
                .join(".local/share/aetherfall")
                .join(city::INSTALLED.folder_in_data)
        },
        std::path::PathBuf::from,
    );
    let path = city.join("modules").join(tier).join("great-doors.glb");
    let model = bevy::gltf::gltf::Gltf::open(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let mut world = empty();
    let mut panels = 0;
    // The registered module has no offset. Its leaves are direct scene roots.
    for node in model.default_scene().expect("door scene").nodes() {
        let Some(name) = node.name().filter(|name| panel_name(name).is_some()) else {
            continue;
        };
        let (at, turn, scale) = node.transform().decomposed();
        let local = Transform {
            translation: Vec3::from_array(at) + root * Vec3::Y,
            rotation: Quat::from_array(turn),
            scale: Vec3::from_array(scale),
        };
        world.spawn((
            Name::new(name.to_owned()),
            local,
            GlobalTransform::from(local),
        ));
        panels += 1;
    }
    assert_eq!(panels, ENTRANCES * 6, "{tier}");
    world.run_system_once(install).unwrap();
    world
}

#[test]
#[ignore = "needs R27's paired leaves in both installed city models"]
fn every_installed_house_opens_all_three_levels_and_its_passage() {
    for tier in ["detail", "distance"] {
        let mut world = installed(tier, 0.);
        let doors = world.resource::<CityDoors>();
        assert_eq!(doors.0.len(), ENTRANCES, "{tier}");
        for id in (1..=78).filter(|&id| id != 9) {
            let door = doors.0[&id].doorway;
            assert!(through(&world, door.sill, door.inward) < 0.5, "{tier} {id}");
        }
        for entry in world.resource_mut::<CityDoors>().0.values_mut() {
            entry.hinge.request_open();
        }
        advance(&mut world, 0.7);
        for (id, entry) in &world.resource::<CityDoors>().0 {
            let door = entry.doorway;
            assert!(entry.hinge.is_open(), "{tier} {id}");
            assert_eq!(through(&world, door.sill, door.inward), 1., "{tier} {id}");
            for leaf in &entry.leaves {
                for panel in leaf.levels {
                    let turn = world.get::<Transform>(panel).unwrap().rotation;
                    let axis = turn * (Vec3::X * leaf.side);
                    assert!(axis.abs_diff_eq(door.inward, FIT), "{tier} {id}");
                }
            }
        }
    }
}

#[test]
fn older_models_and_incomplete_pairs_have_no_visits_or_ghost_doors() {
    let mut world = empty();
    for name in [
        "great-door-near-013",
        "door-right-far-1",
        "door-left-near-002-trim",
        "lift-leaf-near-001",
    ] {
        assert!(panel_name(name).is_none());
    }
    let panels = pair(&mut world, 13, Vec3::Y * 52., 0., 1.);
    world.despawn(panels[2]);
    world.run_system_once(install).unwrap();
    let mut doors = world.resource_mut::<CityDoors>();
    doors.request_open(13);
    assert!(!doors.available(13));
    assert!(!doors.is_open(13));
    assert_eq!(through(&world, Vec3::Y * 52., Vec3::NEG_Z), 1.);
}

#[test]
fn both_sides_open_one_door_for_the_player_at_each_model_scale() {
    for scale in [0.68, 0.74, 0.88, 1.] {
        for from in [-1., 1.] {
            let mut world = empty();
            let sill = Vec3::new(-390., 34., -112.);
            let yaw = 0.69;
            let turn = Quat::from_rotation_y(yaw);
            let inward = turn * Vec3::NEG_Z;
            let leaves = pair(&mut world, 64, sill, yaw, scale);
            pair(&mut world, 13, sill + Vec3::X * 40., 0., scale);
            world.run_system_once(install).unwrap();
            assert!(through(&world, sill, inward) < 0.5);
            world.insert_resource(OnFoot::at(sill + inward * (from * 8.), Vec2::ZERO));
            for _ in 0..60 {
                advance(&mut world, 1. / 60.);
            }
            assert!(world.resource::<CityDoors>().is_open(64));
            assert!(!world.resource::<CityDoors>().is_open(13));
            assert_eq!(through(&world, sill, inward), 1.);
            for (i, &id) in leaves.iter().enumerate() {
                let rotation = world.get::<Transform>(id).unwrap().rotation;
                let local = if i < 3 { Vec3::X } else { Vec3::NEG_X };
                assert!((rotation * local).dot(inward) > 0.999);
            }
            world.run_system_once(leave).unwrap();
            assert!(!world.contains_resource::<CityDoors>());
            assert_eq!(through(&world, sill, inward), 1.);
            for id in leaves {
                assert_eq!(world.get::<Transform>(id).unwrap().rotation, turn);
            }
        }
    }
}

#[test]
fn residents_can_call_the_door_before_entering_and_the_player_can_hold_it() {
    let mut world = empty();
    let sill = Vec3::new(0., 32., 0.);
    pair(&mut world, 13, sill, 0., 1.);
    world.run_system_once(install).unwrap();
    world.insert_resource(OnFoot::at(sill + Vec3::Y * 18., Vec2::ZERO));
    advance(&mut world, 1.);
    assert!(!world.resource::<CityDoors>().is_open(13));
    for _ in 0..6 {
        world.resource_mut::<CityDoors>().request_open(13);
        advance(&mut world, 0.05);
    }
    assert!(!world.resource::<CityDoors>().is_open(13));
    let before = through(&world, sill, Vec3::NEG_Z);
    advance(&mut world, 0.);
    assert_eq!(through(&world, sill, Vec3::NEG_Z), before);
    for _ in 0..9 {
        world.resource_mut::<CityDoors>().request_open(13);
        advance(&mut world, 0.05);
    }
    assert!(world.resource::<CityDoors>().is_open(13));
    world.insert_resource(OnFoot::at(sill, Vec2::ZERO));
    advance(&mut world, 4.);
    assert!(world.resource::<CityDoors>().is_open(13));
    world.remove_resource::<OnFoot>();
    advance(&mut world, 1.5);
    assert!(world.resource::<CityDoors>().is_open(13));
    advance(&mut world, 1.);
    assert!(!world.resource::<CityDoors>().is_open(13));
    assert!(through(&world, sill, Vec3::NEG_Z) < 0.5);
}
