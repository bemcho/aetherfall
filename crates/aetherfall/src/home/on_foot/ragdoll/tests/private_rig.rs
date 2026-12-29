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
    fn open() -> Self {
        let path = std::path::PathBuf::from(
            std::env::var_os("AETHERFALL_RAGDOLL_DIR")
                .expect("AETHERFALL_RAGDOLL_DIR points to the supplied private figure"),
        )
        .join("Tidewarden-Bevy.glb");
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

    fn rig(&self) -> (Skin, Vec<usize>) {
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
                Skin::bind(source.iter().copied(), &q, 1.84, true)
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
    let mut model = Model::open();
    let (skin, indices) = model.rig();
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
        assert!(up, "{clip} at {:?}, {:?}", w.feet, fall.body.rig.metrics());
    }
}
