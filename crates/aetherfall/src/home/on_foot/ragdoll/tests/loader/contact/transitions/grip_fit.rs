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

/// These two profiles admit a walking body but catch the swing of one
/// glove. A capsule can clear a lip while the displayed legs cut through it.
#[derive(Clone, Copy, Debug)]
enum Narrow {
    Post,
    Bevel,
}

impl Narrow {
    fn stone(self) -> Stone {
        let (mut faces, side, setback) = match self {
            Self::Post => (climb::obstacle(1.2, 0.2, 0.), 0.4, 0.5),
            Self::Bevel => {
                let mut faces = climb::obstacle(1.84, 3., 0.);
                // The first six centimetres rise 10 cm to the flat top.
                for p in faces.iter_mut().skip(6).flatten() {
                    if p.y > 0. {
                        p.y = 1.94;
                        if p.z == -FRONT {
                            p.z -= 0.06;
                        }
                    }
                }
                let a = Vec3::new(-4., 1.84, -FRONT);
                let b = a.with_x(4.);
                let up = Vec3::new(0., 0.1, -0.06);
                faces.extend([[a, b, b + up], [b + up, a + up, a]]);
                (faces, 0.42, 0.)
            }
        };
        // Add both faces of the inside corner, the nearest surfaces of
        // a post on the approach and a wall parallel to the crossing.
        let a = Vec3::new(side, 0., -FRONT - setback);
        let b = a.with_x(4.);
        let c = a.with_z(-FRONT - 3.);
        let up = Vec3::Y * 4.;
        for (u, v) in [(a, b), (c, a)] {
            faces.extend([[u, v, v + up], [v + up, u + up, u]]);
        }
        climb::stone(&faces)
    }

    fn penetration(self, p: Vec3) -> f32 {
        let past = -p.z - FRONT;
        let (stone, side) = match self {
            Self::Post => (
                past.min(0.2 - past).min(1.2 - p.y),
                (p.x - 0.4).min(past - 0.5),
            ),
            Self::Bevel => {
                let slope = (0.06 * (1.84 - p.y) + 0.10 * past) / 0.06_f32.hypot(0.10);
                (past.min(1.94 - p.y).min(slope), (p.x - 0.42).min(past))
            }
        };
        stone.max(side).max(-p.y)
    }
}

#[test]
#[ignore = "opens the installed surveyor and fallback skin"]
fn both_loaded_figures_clear_a_post_and_a_bevel_beside_a_wall() {
    let mut failures = Vec::new();
    for source in [Source::Tidewarden, Source::Missing] {
        let (mut app, _file) = loaded(source);
        let mesh = Soles::sample(app.world_mut(), f32::INFINITY);
        for case in [Narrow::Post, Narrow::Bevel] {
            for hz in [20, 60, 144] {
                prepare(&mut app, case.stone());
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
                    held |= crate::home::on_foot::hanging(app.world().resource::<OnFoot>());
                    for (i, p) in mesh.displayed(app.world()).enumerate() {
                        let depth = case.penetration(p);
                        if depth > worst.0 {
                            worst = (depth, tick, i, p);
                        }
                    }
                }
                let world = app.world();
                let w = world.resource::<OnFoot>().walker;
                let at_goal = match case {
                    Narrow::Post => w.feet.y.abs() < 0.01 && -w.feet.z > FRONT + 0.2,
                    Narrow::Bevel => (w.feet.y - 1.94).abs() < 0.01 && -w.feet.z > FRONT + 0.06,
                };
                let joint = rough::strongest_joint(&mesh, &mesh.points[worst.2]);
                let name = world.get::<Name>(joint).unwrap();
                println!(
                    "Tight pull {case:?} {source:?} {hz} Hz held {held} feet {:?} peak {worst:?} {name}",
                    w.feet
                );
                // The post stands beside a wall below the chest.
                let hangs = matches!(case, Narrow::Bevel);
                if held != hangs || w.posture != Posture::Standing || !at_goal || worst.0 >= 0.035 {
                    failures.push((source, case, hz));
                }
            }
        }
    }
    assert!(failures.is_empty(), "tight pull failures {failures:?}");
}
