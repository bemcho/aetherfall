//! Compare the actual wrists and displayed skin with narrow and split stone.
use super::*;

const FRONT: f32 = 0.79;
const HEIGHT: f32 = 2.2;
const RECESS: f32 = 0.42;

// Left and right extents, setback from the face, top height.
type Strip = (f32, f32, f32, f32);

fn ledge(strips: &[Strip]) -> Stone {
    let mut faces = climb::obstacle(HEIGHT, 3., 0.);
    for p in faces.iter_mut().skip(4).flatten() {
        p.z -= RECESS;
    }
    for &(lo, hi, setback, top) in strips {
        let mut projection = climb::obstacle(top, RECESS - setback, 0.);
        for p in projection.iter_mut().skip(4).flatten() {
            p.x = p.x.clamp(lo, hi);
            p.z -= setback;
        }
        faces.extend(projection.into_iter().skip(4));
    }
    climb::stone(&faces)
}

fn on_holds(world: &World, strips: &[Strip]) -> bool {
    let skin = world
        .get::<Skin>(world.resource::<OnFoot>().figure)
        .unwrap();
    let wrists = skin.layout().arms.map(|arm| {
        world
            .get::<GlobalTransform>(skin.nodes[arm[2]])
            .unwrap()
            .translation()
    });
    println!("grip_fit wrists {wrists:?}");
    wrists[0].x * wrists[1].x < 0.
        && wrists.iter().all(|w| {
            strips.iter().any(|&(lo, hi, setback, top)| {
                w.x > lo
                    && w.x < hi
                    && (w.y - top).abs() < 0.105
                    && (w.z + FRONT + setback).abs() < 0.10
            })
        })
}

#[test]
#[ignore = "opens the three installed figures and climb motion"]
fn loaded_wrists_take_the_real_holds_and_the_body_clears_the_pull() {
    let mut failures = Vec::new();
    for source in [Source::Tidewarden, Source::Missing, Source::CityAdult] {
        let (mut app, _file) = loaded(source);
        let mesh = Soles::sample(app.world_mut(), f32::INFINITY);
        for strips in [
            &[(-0.13, 0.13, 0., HEIGHT)][..],
            &[(-0.46, -0.28, 0., HEIGHT), (0.29, 0.47, 0., HEIGHT)],
            &[(-0.14, 0., 0., HEIGHT), (0.28, 0.46, 0.055, 2.13)],
        ] {
            for hz in [20, 60, 144] {
                prepare(&mut app, ledge(strips));
                app.world_mut().resource_mut::<OnFoot>().walker.feet.z = -0.44;
                let mut held = false;
                let mut worst = (0_f32, 0, 0, Vec3::ZERO);
                for tick in 0..4 * hz {
                    frame_of(
                        &mut app,
                        Steering {
                            jumps: tick == hz / 4,
                            forward: f32::from(tick == hz + hz / 2),
                            ..default()
                        },
                        1. / hz as f32,
                    );
                    let world = app.world();
                    if tick == hz + hz / 2 - 1 {
                        held = crate::home::on_foot::hanging(world.resource::<OnFoot>())
                            && on_holds(world, strips);
                    }
                    for (i, p) in mesh.displayed(world).enumerate() {
                        let past = -p.z - FRONT;
                        let mut inside = (past - RECESS).min(HEIGHT - p.y);
                        for &(lo, hi, setback, top) in strips {
                            let projection =
                                (past - setback).min(p.x - lo).min(hi - p.x).min(top - p.y);
                            inside = inside.max(projection);
                        }
                        let depth = inside.max(-p.y);
                        if depth > worst.0 {
                            worst = (depth, tick, i, p);
                        }
                    }
                }
                let world = app.world();
                let w = world.resource::<OnFoot>().walker;
                let joint = rough::strongest_joint(&mesh, &mesh.points[worst.2]);
                let name = world.get::<Name>(joint).unwrap();
                println!(
                    "grip_fit {source:?} {hz} Hz {strips:?} held {held} feet {:?} peak {worst:?} {name}",
                    w.feet
                );
                if !held
                    || w.posture != Posture::Standing
                    || (w.feet.y - HEIGHT).abs() > 0.01
                    || -w.feet.z < FRONT + RECESS
                    || worst.0 >= 0.035
                {
                    failures.push((source, strips, hz));
                }
            }
        }
    }
    assert!(failures.is_empty(), "grip fit failures: {failures:?}");
}
