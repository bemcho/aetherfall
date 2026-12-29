//! Optional offline proof against the delivered skin. The owner's mesh and textures
//! stay outside the checkout. Only the GLB metadata and joint tracks are read.
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
};

use bevy::ecs::system::RunSystemOnce;
use serde_json::Value;

use super::*;

struct Model {
    json: Value,
    file: File,
    offset: u64,
}

impl Model {
    fn open(path: std::path::PathBuf) -> Self {
        let mut file = File::open(path).unwrap();
        let mut head = [0; 20];
        file.read_exact(&mut head).unwrap();
        assert_eq!(&head[..8], b"glTF\x02\0\0\0");
        assert_eq!(&head[16..], b"JSON");
        let bytes = u32::from_le_bytes(head[12..16].try_into().unwrap());
        assert!(bytes < 8 << 20);
        let json = serde_json::from_reader((&mut file).take(u64::from(bytes))).unwrap();
        Self {
            json,
            file,
            offset: 28 + u64::from(bytes),
        }
    }

    fn rig(&self, roadside: bool) -> (Skin, Vec<usize>) {
        let mut world = World::new();
        let nodes = self.json["nodes"].as_array().unwrap();
        let model = world.spawn(Transform::IDENTITY).id();
        let mut entities = Vec::new();
        for n in nodes {
            let frame = Transform {
                translation: value(n, "translation", Vec3::ZERO),
                rotation: value(n, "rotation", Quat::IDENTITY).normalize(),
                scale: value(n, "scale", Vec3::ONE),
            };
            let name = n["name"].as_str().unwrap();
            entities.push(
                world
                    .spawn((Name::new(name.to_owned()), frame, ChildOf(model)))
                    .id(),
            );
        }
        for (i, n) in nodes.iter().enumerate() {
            if let Some(children) = n["children"].as_array() {
                for child in children {
                    world
                        .entity_mut(entities[child.as_u64().unwrap() as usize])
                        .insert(ChildOf(entities[i]));
                }
            }
        }
        let source = entities.clone();
        let skin = world
            .run_system_once(move |q: Query<(&Name, &Transform, &ChildOf)>| {
                Skin::bind(
                    source.iter().copied(),
                    &q,
                    if roadside { 1.84 } else { 1. },
                    roadside,
                )
            })
            .unwrap()
            .unwrap();
        let indices = skin
            .nodes
            .iter()
            .map(|e| entities.iter().position(|v| e == v).unwrap())
            .collect();
        (skin, indices)
    }

    fn sample(
        &mut self,
        clip: &str,
        phase: f32,
        bind: &[Transform],
        indices: &[usize],
    ) -> Vec<Transform> {
        let mut shown = bind.to_vec();
        let anim = self.json["animations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["name"] == clip)
            .unwrap();
        for c in anim["channels"].as_array().unwrap() {
            let node = c["target"]["node"].as_u64().unwrap() as usize;
            let Some(i) = indices.iter().position(|&n| n == node) else {
                continue;
            };
            let sampler = &anim["samplers"][c["sampler"].as_u64().unwrap() as usize];
            let a = &self.json["accessors"][sampler["output"].as_u64().unwrap() as usize];
            assert_eq!(a["componentType"], 5126);
            let floats = match a["type"].as_str().unwrap() {
                "VEC4" => 4,
                "VEC3" => 3,
                other => panic!("joint track {other}"),
            };
            let view = &self.json["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
            let frame = ((a["count"].as_u64().unwrap() - 1) as f32 * phase).round() as u64;
            let pos = self.offset
                + view["byteOffset"].as_u64().unwrap_or(0)
                + a["byteOffset"].as_u64().unwrap_or(0)
                + frame * view["byteStride"].as_u64().unwrap_or(floats * 4);
            self.file.seek(SeekFrom::Start(pos)).unwrap();
            let mut values = [0.; 4];
            for v in values.iter_mut().take(floats as usize) {
                let mut bytes = [0; 4];
                self.file.read_exact(&mut bytes).unwrap();
                *v = f32::from_le_bytes(bytes);
            }
            let triple = Vec3::new(values[0], values[1], values[2]);
            match c["target"]["path"].as_str().unwrap() {
                "translation" => shown[i].translation = triple,
                "rotation" => shown[i].rotation = Quat::from_array(values).normalize(),
                "scale" => shown[i].scale = triple,
                key => panic!("unsupported joint channel {key}"),
            }
        }
        shown
    }
}

fn value<T: serde::de::DeserializeOwned>(node: &Value, key: &str, initial: T) -> T {
    node.get(key)
        .map(|v| serde_json::from_value(v.clone()).unwrap())
        .unwrap_or(initial)
}

#[test]
#[ignore = "reads the private Tidewarden GLB from AETHERFALL_RAGDOLL_DIR"]
fn installed_tidewarden_braces_and_gets_back_up() {
    let path = std::path::PathBuf::from(
        std::env::var_os("AETHERFALL_RAGDOLL_DIR")
            .expect("AETHERFALL_RAGDOLL_DIR points to the supplied private figure"),
    );
    let mut model = Model::open(path.join("Tidewarden-Bevy.glb"));
    let (skin, indices) = model.rig(true);
    let goal = model.sample("CrouchIdle", 0., &skin.bind, &indices);
    let stone = square();
    let street = street(&stone);
    for &(clip, phase, direction) in &[
        ("Idle", 0., Vec3::ZERO),
        ("Run", 0.48, Vec3::Z * 4.5),
        ("JumpFall", 0.7, Vec3::NEG_Y * 7.),
    ] {
        let pose = model.sample(clip, phase, &skin.bind, &indices);

        let from = if clip == "JumpFall" {
            Vec3::Y * 0.6
        } else {
            Vec3::ZERO
        };
        let launch = Launch {
            velocity: direction,
            safe: Vec3::ZERO,
            shove: Vec3::X * 45.,
        };
        let mut w = Walker {
            feet: from,
            ..default()
        };
        let mut fall = Fall::new(
            &skin,
            &street,
            launch,
            Transform::from_translation(from),
            &pose,
            None,
            0.,
        )
        .unwrap();
        assert_eq!(fall.body.bodies().count(), 19);
        let mut up = false;
        for i in 1..=180 {
            let result = fall.advance(&skin, &street, &mut w, &goal, Vec3::X, 1. / 60.);
            assert_ne!(result, Outcome::Unsafe, "{clip} {i}");
            if result == Outcome::Up {
                println!(
                    "Tidewarden {clip} -> safe crouch {:.3}s at {:?} {:?}",
                    i as f32 / 60.,
                    w.feet,
                    fall.body.rig.metrics()
                );
                up = true;
                break;
            }
        }
        println!("Tidewarden {clip} {:?}", fall.trace);
        assert!(up, "{clip} at {:?}, {:?}", w.feet, fall.body.rig.metrics());
        assert!(
            fall.trace.last_sole_depth_m <= 0.01
                && fall.trace.max_sole_depth_m <= 0.05
                && fall.body.rig.metrics().max_joint_gap < 0.02,
            "{clip}: {:?}",
            fall.trace
        );
    }
}

/// The first six seconds of the owner's 17:44 capture show a face-down
/// traveller straddling a paving lip. Separate that case from a whole flight.
#[test]
#[ignore = "uses the owner's private Roadside figure"]
fn tidewarden_can_get_up_across_a_kerb_and_stair_treads() {
    let dir = std::path::PathBuf::from(std::env::var_os("AETHERFALL_RAGDOLL_DIR").unwrap());
    let mut model = Model::open(dir.join("Tidewarden-Bevy.glb"));
    let (skin, indices) = model.rig(true);
    let goal = model.sample("CrouchIdle", 0., &skin.bind, &indices);
    let jump = model.sample("JumpFall", 0.7, &skin.bind, &indices);
    let mut failures = Vec::new();
    for (name, height, depth, count, z, along, facing) in [
        ("kerb", 0.06, 1., 1, -0.10, 0., 0.),
        (
            "kerb across",
            0.08,
            1.,
            1,
            0.07,
            0.,
            std::f32::consts::FRAC_PI_2,
        ),
        ("up", 0.18, 0.46, 5, -0.20, 1.4, 0.),
        ("down", -0.18, 0.46, 5, -0.30, 1.4, 0.),
        (
            "across",
            0.18,
            0.46,
            5,
            0.16,
            0.,
            std::f32::consts::FRAC_PI_2,
        ),
        ("large step", 0.30, 0.68, 3, -0.07, 0.5, 0.),
    ] {
        let stone = treads(height, depth, count);
        let street = street(&stone);
        let start = Vec3::new(0., 0.65 + if z > 0. { height } else { 0. }, z);
        let launch = Launch {
            velocity: Vec3::new(0., -7., along),
            shove: Vec3::ZERO,
            safe: Vec3::new(0., 0., -0.1),
        };
        let actor = Transform::from_translation(start).with_rotation(Quat::from_rotation_y(facing));
        let mut fall = Fall::new(&skin, &street, launch, actor, &jump, None, 0.).unwrap();
        let mut w = Walker {
            feet: start,
            ..default()
        };
        let mut result = Outcome::Down;
        let mut elapsed = 0.;
        for frame in 1..=240 {
            result = fall.advance(&skin, &street, &mut w, &goal, Vec3::ZERO, 1. / 60.);
            elapsed = frame as f32 / 60.;
            if result != Outcome::Down {
                break;
            }
        }
        let clear = result == Outcome::Up && street.supported(w.feet, Posture::Crouched).is_some();
        println!(
            "tread {name} {result:?} {elapsed:.3}s, feet {:?}, {:?}, clear={clear}",
            w.feet, fall.trace
        );
        if !clear {
            println!(
                "blocked {name}, first obstacle {:?}, rest {:?}, load {}",
                fall.terrain.first_obstruction.get(),
                fall.body.rig.hips(fall.app.world()),
                fall.body.support(fall.app.world())
            );
            failures.push(name);
        }
    }
    assert!(failures.is_empty(), "no safe crouch on {failures:?}");
}

#[test]
#[ignore = "opens the installed walk/cells and walk/figures/m04-moves.glb"]
fn installed_m04_lands_on_the_actual_compass_paving() {
    println!("M04 installed");
    use crate::home::on_foot::{
        city,
        ground::{CityPins, Ground},
    };
    use bevy::tasks::{AsyncComputeTaskPool, TaskPool, block_on};
    let folder = std::env::var_os("AETHERFALL_WALK_CELLS")
        .map(std::path::PathBuf::from)
        .or_else(|| city::walk_folder().map(|d| d.join("cells")))
        .expect("installed walk/cells or AETHERFALL_WALK_CELLS");
    let mut model = Model::open(folder.parent().unwrap().join("figures/m04-moves.glb"));
    let (skin, indices) = model.rig(false);
    let pose = model.sample("RunAir", 0.48, &skin.bind, &indices);
    let goal = model.sample("CrouchIdle", 0., &skin.bind, &indices);
    AsyncComputeTaskPool::get_or_init(TaskPool::default);
    let root = 1600.;
    let mut ground = block_on(Ground::open(folder, CityPins::installed(), root)).unwrap();
    // At the foot of the west stair. Use the city's actual, elevated coordinates
    // and its own scale, rather than a flat stand-in at the origin.
    let at = Vec3::new(-6.5, root + 36., 46.);
    let started = std::time::Instant::now();
    let places = [
        at,
        at + Vec3::Z * 5.,
        at - Vec3::Z * 5.,
        at + Vec3::X * 10.,
        at - Vec3::X * 10.,
    ];
    while !ground.is_held_at(&places) {
        assert!(
            started.elapsed().as_secs() < 30,
            "waiting for installed plaza"
        );
        ground.hold_around(at, Vec2::Y);
        std::thread::yield_now();
    }
    let stone = Stone::City(ground);
    let street = Street {
        stone: &stone,
        rules: WalkRules::trial(),
        posts: vec![],
        closed_gate: None,
    };
    let (floor, _) = stone.floor(at, 0.12, 0.12).expect("compass square floor");
    let start = at.with_y(floor) + Vec3::Y * street.rules.scale.metres(0.7);
    for hz in [20, 60, 144] {
        let launch = Launch {
            velocity: Vec3::new(0., -7.5, 1.4),
            safe: at,
            shove: Vec3::ZERO,
        };
        let mut fall = Fall::new(
            &skin,
            &street,
            launch,
            Transform::from_translation(start),
            &pose,
            None,
            0.,
        )
        .unwrap();
        let mut w = Walker {
            feet: start,
            ..default()
        };
        let mut success = false;
        for i in 1..=3 * hz {
            let outcome = fall.advance(&skin, &street, &mut w, &goal, Vec3::X, 1. / hz as f32);
            assert_ne!(outcome, Outcome::Unsafe, "{hz}, {i}, {:?}", w.feet);
            if outcome == Outcome::Up {
                assert!(street.supported(w.feet, Posture::Crouched).is_some());
                assert!(w.feet.y < start.y - 1.);
                assert!(w.feet.distance(start) < 15.);
                println!(
                    "installed m04, {hz} Hz, {:.3} s, feet {:?}, {:?}",
                    i as f32 / hz as f32,
                    w.feet,
                    fall.body.rig.metrics()
                );
                success = true;
                break;
            }
        }
        println!("m04 plaza {hz} Hz {:?}", fall.trace);
        assert!(
            fall.trace.last_sole_depth_m <= 0.01
                && fall.trace.max_sole_depth_m <= 0.05
                && fall.body.rig.metrics().max_joint_gap < 0.02,
            "{hz}: {:?}",
            fall.trace
        );
        assert!(
            success,
            "{hz} Hz, {:?}, {:?}",
            w.feet,
            fall.body.rig.metrics()
        );
    }
}
