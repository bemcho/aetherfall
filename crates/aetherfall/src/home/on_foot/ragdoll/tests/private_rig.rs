//! Optional offline proof against the delivered skin. The owner's mesh and textures
//! stay outside the checkout. Only the GLB metadata and joint tracks are read.
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
};

use bevy::ecs::system::RunSystemOnce;
use serde_json::Value;

use super::*;
use crate::home::on_foot::figure::tidewarden_folder;

fn surveyor() -> std::path::PathBuf {
    tidewarden_folder()
        .expect("installed Tidewarden surveyor")
        .join("Tidewarden-Bevy.glb")
}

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

/// Treat the installed walker as a motion library. Every adult wears the
/// same walk and climb without changing the length of a limb or adding a mesh.
#[test]
#[ignore = "uses the installed m04 movements and surveyor"]
fn one_motion_set_fits_the_citys_adult_walkers_and_the_surveyor() {
    use super::super::motion::Motion;
    use crate::home::walkers::figures::{Kind, ResidentRules};
    use std::path::PathBuf;
    let cells = PathBuf::from(std::env::var_os("AETHERFALL_WALK_CELLS").unwrap());
    let mut reference = Model::open(cells.parent().unwrap().join("figures/m04-moves.glb"));
    let (source, indices) = reference.rig(false);
    let residents = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/models/residents");
    let primary = surveyor();
    let adults = ResidentRules::as_written()
        .figures
        .into_iter()
        .filter(|f| matches!(f.kind, Kind::Woman | Kind::Man))
        .map(|f| {
            (
                residents.join(format!("{}.glb", f.file)),
                false,
                1.74 / f.height_m,
            )
        });
    let mut count = 0;
    for (path, full, scale) in adults.chain([(primary, true, 1.84)]) {
        let model = Model::open(path.clone());
        let (mut skin, _) = model.rig(full);
        skin.scale = scale;
        let rig = skin.layout();
        let donor = Motion::new(source.clone(), &skin);
        let mut world = World::new();
        let body = skin
            .copy_into(&mut world)
            .unwrap_or_else(|| panic!("no physical fit for {path:?}"));
        assert_eq!(body.rig.body().parts.len(), if full { 19 } else { 15 });
        let mut planted = 0_f32;
        let mut hand = 0_f32;
        let mut across = 0_f32;
        for clip in ["Walk", "Run", "ClimbUp"] {
            for i in 0..=48 {
                let t = i as f32 / 48.;
                let motion = reference.sample(clip, t, &source.bind, &indices);
                let pose = donor.transfer(&skin, &motion);
                for (j, at) in pose.iter().enumerate() {
                    assert!(
                        at.rotation.is_normalized() && at.translation.is_finite(),
                        "{path:?} {clip} {i} {j}"
                    );
                    if j != 0 {
                        assert_eq!(at.translation, skin.bind[j].translation);
                    }
                }
                let position = |index| skin.joint(&pose, index).translation;
                if clip == "ClimbUp" {
                    if (0.25..0.39).contains(&t) {
                        let original = source
                            .joint(&motion, source.layout().arms[0][2])
                            .translation;
                        hand = hand.max(position(rig.arms[0][2]).distance(original));
                    }
                } else {
                    let [left, right] = rig.legs.map(|leg| position(leg[2]));
                    across = across.max((left.x - right.x).abs());
                    for (reference_leg, leg) in source.layout().legs.into_iter().zip(rig.legs) {
                        let original = source.joint(&motion, reference_leg[2]).translation;
                        if original.y < 0.105 {
                            planted = planted.max((original.z - position(leg[2]).z).abs());
                        }
                    }
                }
            }
        }
        println!("transfer {path:?} width={across:.3} plant={planted:.3} climb_wrist={hand:.3}");
        assert!(
            across < 0.24 && planted < 0.035 && hand < 0.065,
            "{path:?}, {across} / {planted} / {hand}"
        );
        count += 1;
    }
    assert_eq!(count, 21);
}

#[test]
#[ignore = "reads the installed Tidewarden surveyor"]
fn the_surveyors_run_carries_limb_motion_without_a_second_push() {
    let mut model = Model::open(surveyor());
    let (skin, indices) = model.rig(true);
    let previous = model.sample("Run", 0.40, &skin.bind, &indices);
    let now = model.sample("Run", 0.48, &skin.bind, &indices);
    let stone = square();
    let launch = Launch {
        velocity: Vec3::Z * 4.5,
        shove: Vec3::X * RULES.shove_ns,
        safe: Vec3::ZERO,
    };
    let moving = Fall::new(
        &skin,
        &street(&stone),
        launch,
        Transform::IDENTITY,
        &now,
        Some(&previous),
        0.05,
    )
    .unwrap();
    let world = moving.app.world();
    assert_eq!(moving.body.bodies().count(), 19);
    let motion = moving.body.rig.rest_diagnostics(world);
    // Only the chest receives the shove. A turning thigh must come from the run.
    assert!(
        motion.iter().any(|(name, _, spin)| {
            name.starts_with("thigh.") && *spin > 0.1 && *spin <= 12.001
        }),
        "{motion:?}"
    );
    let expected = launch.velocity * RULES.mass_kg + launch.shove;
    assert!(moving.drive.momentum(world).distance(expected) < 0.001);
}

#[test]
#[ignore = "reads the installed Tidewarden surveyor"]
fn installed_tidewarden_braces_and_gets_back_up() {
    let mut model = Model::open(surveyor());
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
#[ignore = "uses the installed surveyor"]
fn tidewarden_can_get_up_across_a_kerb_and_stair_treads() {
    let mut model = Model::open(surveyor());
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
        let mut deepest = 0_f32;
        let mut last = 0_f32;
        let mut worst = None;
        for frame in 1..=240 {
            result = fall.advance(&skin, &street, &mut w, &goal, Vec3::ZERO, 1. / 60.);
            elapsed = frame as f32 / 60.;
            if fall.body.bodies().next().is_none() {
                let space = fall.terrain.space;
                let stand = space.city(
                    fall.app
                        .world()
                        .get::<Transform>(fall.body.root)
                        .unwrap()
                        .translation,
                );
                last = 0.;
                for (i, p) in fall
                    .body
                    .rig
                    .recovery_points(fall.app.world())
                    .into_iter()
                    .enumerate()
                {
                    let point = space.city(p);
                    if let Some(y) = street.tread(stand, point) {
                        last = last.max((y - point.y) / space.unit);
                        if last > deepest {
                            deepest = last;
                            worst = Some((frame, i, point));
                        }
                    }
                }
            }
            if result != Outcome::Down {
                break;
            }
        }
        let clear = result == Outcome::Up && street.supported(w.feet, Posture::Crouched).is_some();
        println!(
            "tread {name} {result:?} {elapsed:.3}s, feet {:?}, {:?}, rise peak {deepest:.3} at {worst:?}, last {last:.3}, clear={clear}",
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

/// Use the actual tiled stair, including its joints, trim and alternate
/// stone layers. A flat fixture cannot vouch for a prone body on the flight.
#[test]
#[ignore = "opens installed cells, m04 moves and the surveyor"]
fn the_real_great_stair_gives_the_walker_control_after_release() {
    use super::super::motion::Motion;
    use crate::home::on_foot::ground::{CityPins, Ground};
    use bevy::tasks::{AsyncComputeTaskPool, TaskPool, block_on};
    use std::{path::PathBuf, time::Instant};
    AsyncComputeTaskPool::get_or_init(TaskPool::default);
    let cells = PathBuf::from(std::env::var_os("AETHERFALL_WALK_CELLS").unwrap());
    let mut model = Model::open(cells.parent().unwrap().join("figures/m04-moves.glb"));
    let (compact, indices) = model.rig(false);
    let (full, _) = Model::open(surveyor()).rig(true);
    let motion = Motion::new(compact.clone(), &full);
    let jump = model.sample("JumpAir", 0.30, &compact.bind, &indices);
    let crouch = model.sample("CrouchIdle", 0., &compact.bind, &indices);
    let root = 1600.;
    let mut traps = Vec::new();
    for (name, z, y) in [("upper", 18.1, 41.4), ("lower", 241.25, 9.1)] {
        let at = Vec3::new(1.1, root + y, z);
        let mut ground =
            block_on(Ground::open(cells.clone(), CityPins::installed(), root)).unwrap();
        let start = Instant::now();
        let cover = [
            at,
            at + Vec3::X * 9.,
            at - Vec3::X * 9.,
            at + Vec3::Z * 10.,
            at - Vec3::Z * 10.,
        ];
        while !ground.is_held_at(&cover) {
            assert!(
                start.elapsed().as_secs() < 30,
                "waiting for great stair {name}"
            );
            ground.hold_around(at, Vec2::Y);
            std::thread::yield_now();
        }
        let stone = Stone::City(ground);
        let street = Street {
            rules: WalkRules::trial(),
            ..street(&stone)
        };
        let (floor, normal) = stone
            .floor(at, 0.55, 0.55)
            .expect("stair at a measured height");
        assert!(normal.y > 0.70);
        let stand = at.with_y(floor);
        let unit = street.rules.scale.metres(1.);
        let from = stand + Vec3::Y * (0.6 * unit);
        for skin in [&compact, &full] {
            let pose = |clip: &[Transform]| {
                if skin.roadside {
                    motion.transfer(skin, clip)
                } else {
                    clip.to_vec()
                }
            };
            let goal = pose(&crouch);
            let launch = Launch {
                velocity: Vec3::new(0., -5., 0.6),
                shove: Vec3::ZERO,
                safe: stand,
            };
            let mut fall = Fall::new(
                skin,
                &street,
                launch,
                Transform::from_translation(from),
                &pose(&jump),
                None,
                0.,
            )
            .unwrap();
            let mut w = Walker {
                feet: from,
                ..default()
            };
            let mut out = Outcome::Down;
            let mut when = 0.;
            for frame in 1..=360 {
                w.balance.read(false, frame <= 120);
                out = fall.advance(skin, &street, &mut w, &goal, Vec3::ZERO, 1. / 60.);
                if out != Outcome::Down {
                    assert!(frame > 120, "rose while held");
                    when = (frame - 120) as f32 / 60.;
                    break;
                }
            }
            println!(
                "Great stair {name} full={} {out:?} {when:.3}s after release, feet {:?}, {:?}, first obstruction {:?}",
                skin.roadside,
                w.feet,
                fall.trace,
                fall.terrain.first_obstruction.get()
            );
            if out != Outcome::Up || street.supported(w.feet, Posture::Crouched).is_none() {
                traps.push((name, skin.roadside));
            }
        }
    }
    assert!(traps.is_empty(), "{traps:?}");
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
        moving: vec![],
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
