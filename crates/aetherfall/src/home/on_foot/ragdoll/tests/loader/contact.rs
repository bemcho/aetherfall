//! The lowest visible point of a boot can be several centimetres from
//! the ankle or the physics capsule. Check the real skin in the headless app.
use super::*;
mod city_edges;
mod follow;
mod rough;
mod transitions;
use crate::home::on_foot::{
    tests::climb,
    walker::{ANY_VELOCITY, Steering},
};
use bevy::mesh::{
    VertexAttributeValues,
    skinning::{SkinnedMesh, SkinnedMeshInverseBindposes},
};

struct Sample {
    rest: Vec3,
    bones: [u16; 4],
    weights: [f32; 4],
}

struct Soles {
    joints: Vec<(Entity, Mat4)>,
    points: Vec<Sample>,
}

impl Soles {
    fn new(world: &mut World) -> Self {
        Self::sample(world, 0.08)
    }

    fn sample(world: &mut World, limit: f32) -> Self {
        Self::thinned(world, limit, 40_000)
    }

    /// Every point of the skin, or about `most` of them spread over it.
    fn thinned(world: &mut World, limit: f32, most: usize) -> Self {
        let (mesh, skin) = world
            .query::<(&Mesh3d, &SkinnedMesh)>()
            .single(world)
            .unwrap();
        let meshes = world.resource::<Assets<Mesh>>();
        let mesh = meshes.get(&mesh.0).unwrap();
        let inverse = world
            .resource::<Assets<SkinnedMeshInverseBindposes>>()
            .get(&skin.inverse_bindposes)
            .unwrap();
        let positions = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let VertexAttributeValues::Uint16x4(bones) =
            mesh.attribute(Mesh::ATTRIBUTE_JOINT_INDEX).unwrap()
        else {
            panic!("indices")
        };
        let VertexAttributeValues::Float32x4(weights) =
            mesh.attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT).unwrap()
        else {
            panic!("weights")
        };
        let actor = world.resource::<OnFoot>().figure;
        let scale = world.get::<Skin>(actor).unwrap().scale;
        let points = positions
            .iter()
            .enumerate()
            .step_by((positions.len() / most).max(1))
            .filter(|(_, p)| p[1] * scale < limit)
            .map(|(i, &p)| Sample {
                rest: p.into(),
                bones: bones[i],
                weights: weights[i],
            })
            .collect::<Vec<_>>();
        assert!(points.len() > 100, "missing boot surface");
        Self {
            points,
            joints: skin
                .joints
                .iter()
                .copied()
                .zip(inverse.iter().copied())
                .collect(),
        }
    }

    fn displayed(&self, world: &World) -> impl Iterator<Item = Vec3> + '_ {
        self.placed(self.palette(world))
    }

    /// Where each joint carries its points now.
    fn palette(&self, world: &World) -> Vec<Mat4> {
        let actor = world.resource::<OnFoot>().figure;
        let skin = world.get::<Skin>(actor).unwrap();
        assert!(
            self.joints
                .iter()
                .all(|(joint, _)| skin.nodes.contains(joint))
        );
        self.joints
            .iter()
            .map(|(e, inv)| world.get::<GlobalTransform>(*e).unwrap().to_matrix() * *inv)
            .collect()
    }

    fn placed(&self, palette: Vec<Mat4>) -> impl Iterator<Item = Vec3> + '_ {
        self.points.iter().map(move |point| {
            let mut shown = Vec3::ZERO;
            for (&bone, &weight) in point.bones.iter().zip(&point.weights) {
                if weight > 0. {
                    shown += palette[usize::from(bone)].transform_point3(point.rest) * weight;
                }
            }
            shown
        })
    }

    fn gap(&self, world: &World, height: f32) -> f32 {
        self.displayed(world)
            .map(|shown| shown.y - if shown.z < -0.79 { height } else { 0. })
            .fold(f32::INFINITY, f32::min)
    }
}

fn prepare(app: &mut App, stone: Stone) {
    app.insert_resource(stone);
    let mut walk = app.world_mut().resource_mut::<OnFoot>();
    walk.rules = WalkRules::in_metres();
    let reach = walk.walker.balance.reach;
    walk.walker = Walker {
        has_climb: true,
        ..default()
    };
    walk.walker.balance.ready = true;
    walk.walker.balance.reach = reach;
    for _ in 0..15 {
        frame(app, Steering::default());
    }
}

fn drive_walker(
    In((keys, dt)): In<(Steering, f32)>,
    mut walk: ResMut<OnFoot>,
    ground: Res<Stone>,
    mut actors: Query<&mut Transform>,
) {
    let rules = walk.rules;
    walk.steering = keys;
    if takes_over(&mut walk, &*ground, dt) {
        return;
    }
    let before = walk.walker;
    walk.walker.follow_keys(keys, 0., &*ground, &rules);
    let way = walk.walker.pace(keys, 0., ANY_VELOCITY, &rules, dt);
    walk.walker.step(&*ground, way, &rules, dt);
    walk.walker.settle(&rules, dt);
    react(&mut walk, before, &*ground, dt);
    walk.moving = walk.walker.walked_m > before.walked_m;
    let w = walk.walker;
    *actors.get_mut(walk.figure).unwrap() = crate::home::on_foot::figure_place(
        w.shown_feet(&rules),
        w.facing,
        w.slope,
        rules.scale.metres(1.),
    );
}

fn frame(app: &mut App, keys: Steering) {
    frame_of(app, keys, 1. / 60.);
}

/// One picture `dt` seconds long.
fn frame_of(app: &mut App, keys: Steering, dt: f32) {
    use bevy::ecs::system::RunSystemOnce;
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
        f64::from(dt),
    )));
    app.world_mut()
        .run_system_once_with(drive_walker, (keys, dt))
        .unwrap();
    app.update();
    assert_bound_once(app);
}

#[test]
#[ignore = "uses the installed moves and the private Roadside skin"]
fn actual_boot_contact_at_a_jump_and_on_the_way_up() {
    let mut failures = Vec::new();
    for source in [Source::Tidewarden, Source::Missing] {
        let (mut app, _file) = loaded(source);
        let soles = Soles::new(app.world_mut());
        prepare(&mut app, square());
        let mut gaps = Vec::new();
        let mut above = false;
        for i in 0..95 {
            frame(
                &mut app,
                Steering {
                    jumps: i == 0,
                    ..default()
                },
            );
            match app.world().resource::<OnFoot>().walker.posture {
                Posture::InTheAir(_) => above = true,
                Posture::Standing if above => gaps.push(soles.gap(app.world(), 0.)),
                other => panic!("expected a normal landing, got {other:?}"),
            }
        }
        println!("skin touchdown {source:?} first 12 {:?}", &gaps[..12]);
        if gaps[0].abs() > 0.035 || gaps.iter().any(|d| *d < -0.035) {
            failures.push((source, 0.));
        }
        for height in [0.50, 0.74, 1.05] {
            prepare(&mut app, climb::stone(&climb::obstacle(height, 4., 0.)));
            let mut worst = (0., 0.);
            let mut crossed = false;
            for _ in 0..150 {
                frame(
                    &mut app,
                    Steering {
                        forward: 1.,
                        ..default()
                    },
                );
                let walk = app.world().resource::<OnFoot>();
                let gap = soles.gap(app.world(), height);
                let phase = match walk.walker.posture {
                    Posture::Climbing(step) => step.phase(),
                    Posture::Standing => -1.,
                    other => panic!("unexpected {other:?}"),
                };
                if gap < worst.0 {
                    worst = (gap, phase);
                }
                if walk.walker.feet.z < -1.95 {
                    crossed = (walk.walker.feet.y - height).abs() < 0.005;
                    break;
                }
            }
            println!(
                "skin ascent {source:?} {height:.2} m, worst gap {:.3} at phase {:.3}, crossed {crossed}",
                worst.0, worst.1
            );
            if !crossed || worst.0 < -0.05 {
                failures.push((source, height));
            }
        }
    }
    assert!(failures.is_empty(), "boot contact {failures:?}");
}
