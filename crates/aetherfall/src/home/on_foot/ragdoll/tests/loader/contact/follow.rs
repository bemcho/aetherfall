//! On-screen contact points for the owner's stop and low-movement comparisons.
use super::*;

fn position(app: &App, e: Entity) -> Vec3 {
    app.world().get::<GlobalTransform>(e).unwrap().translation()
}

#[test]
#[ignore = "uses the installed moves and the private Roadside skin"]
fn both_loaded_wrists_hold_the_lip_while_the_body_hangs() {
    for source in [Source::Tidewarden, Source::Missing, Source::CityAdult] {
        let (mut app, _file) = loaded(source);
        let h = 2.28;
        prepare(&mut app, climb::stone(&climb::obstacle(h, 3., 0.)));
        app.world_mut().resource_mut::<OnFoot>().walker.feet.z = -0.44;
        for i in 0..65 {
            frame(
                &mut app,
                Steering {
                    jumps: i == 8,
                    ..default()
                },
            );
        }
        assert!(
            crate::home::on_foot::hanging(app.world().resource::<OnFoot>()),
            "{source:?}"
        );
        let walk = app.world().resource::<OnFoot>();
        let skin = app.world().get::<Skin>(walk.figure).unwrap();
        let wrists = skin.layout().arms.map(|arm| skin.nodes[arm[2]]);
        let held = wrists.map(|id| position(&app, id));
        println!("grip {source:?} top {h} m at -0.79, wrists {held:?}");
        for wrist in held {
            assert!((wrist.y - h).abs() < 0.095 && (wrist.z + 0.79).abs() < 0.100);
        }
        for i in 0..145 {
            frame(
                &mut app,
                Steering {
                    forward: f32::from(i == 30),
                    ..default()
                },
            );
            if i < 30 {
                for (id, a) in wrists.into_iter().zip(held) {
                    assert!(
                        a.distance(position(&app, id)) < 0.008,
                        "moved hand {source:?}"
                    );
                }
            }
        }
        let walk = app.world().resource::<OnFoot>();
        assert!(
            walk.walker.posture == Posture::Standing && (walk.walker.feet.y - h).abs() < 0.01,
            "{source:?}: {:?}",
            walk.walker
        );
    }
}

#[test]
#[ignore = "uses the 19-joint trial and the installed movement set"]
fn loaded_stop_follows_through_without_a_late_knee_snap() {
    let mut bad = Vec::new();
    for source in [Source::Tidewarden, Source::Missing, Source::CityAdult] {
        let (mut app, _file) = loaded(source);
        for run in [false, true] {
            prepare(&mut app, square());
            let world = app.world();
            let skin = world
                .get::<Skin>(world.resource::<OnFoot>().figure)
                .unwrap();
            let hips = skin.nodes[0];
            let head = skin.nodes[skin.layout().head];
            let knees = skin.layout().legs.map(|leg| skin.nodes[leg[1]]);
            let boots = skin.layout().legs.map(|leg| skin.nodes[leg[2]]);
            let stance = |app: &App, ids: [Entity; 2]| {
                (position(app, ids[0]).x - position(app, ids[1]).x).abs()
            };
            let initial = position(&app, hips);
            for _ in 0..94 {
                frame(
                    &mut app,
                    Steering {
                        forward: 1.,
                        runs: run,
                        ..default()
                    },
                );
            }
            let start = app.world().resource::<OnFoot>().walker.feet;
            let mut max_spread = 0_f32;
            let mut closing = 0_f32;
            let mut high = 0_f32;
            let mut lean = 0_f32;
            let mut lowest = initial.y;
            let mut last = None::<f32>;
            for tick in 0..108 {
                frame(&mut app, Steering::default());
                let gap = stance(&app, knees);
                if tick >= 40 {
                    max_spread = max_spread.max(gap);
                    if let Some(old) = last {
                        closing = closing.max((old - gap).abs());
                    }
                }
                last = Some(gap);
                if (12..=26).contains(&tick) {
                    let centre = position(&app, hips);
                    lowest = lowest.min(centre.y);
                    lean = lean.max(centre.z - position(&app, head).z);
                    high =
                        high.max((position(&app, boots[0]).z - position(&app, boots[1]).z).abs());
                }
            }
            let travel = start.z - app.world().resource::<OnFoot>().walker.feet.z;
            let final_width = stance(&app, boots);
            let sink = initial.y - lowest;
            println!(
                "stop {source:?} run={run}, travel {travel:.3} m, knee gap {max_spread:.3}, late change {closing:.4}, feet {final_width:.3}, load {sink:.3}, lean {lean:.3}, step {high:.3}"
            );
            if closing > 0.006
                || max_spread > 0.265
                || !(0.14..=0.235).contains(&final_width)
                || (run
                    && (!(0.63..1.1).contains(&travel)
                        || sink < 0.080
                        || lean < 0.125
                        || high < 0.17))
                || (!run && travel > 0.15)
            {
                bad.push((source, run));
            }
        }
    }
    assert!(bad.is_empty(), "stops {bad:?}");
}

#[test]
#[ignore = "uses the 19-joint trial and the installed movement set"]
fn walking_squatted_keeps_a_low_head_and_alternates_the_feet() {
    for source in [Source::Tidewarden, Source::Missing] {
        let (mut app, _file) = loaded(source);
        prepare(&mut app, square());
        let w = app.world().resource::<OnFoot>();
        let skin = app.world().get::<Skin>(w.figure).unwrap();
        let hips = skin.nodes[0];
        let head = skin.nodes[skin.layout().head];
        let feet = skin.layout().legs.map(|leg| skin.nodes[leg[2]]);
        let standing = position(&app, head).y;
        let mut forward = 0_f32;
        let mut back = 0_f32;
        let mut max_head = 0_f32;
        let mut max_hip = 0_f32;
        for i in 0..145 {
            frame(
                &mut app,
                Steering {
                    crouches: true,
                    forward: f32::from(i > 25),
                    runs: true,
                    ..default()
                },
            );
            if i >= 40 {
                let w = app.world().resource::<OnFoot>();
                assert_eq!(w.walker.posture, Posture::Crouched);
                let d = position(&app, feet[0]).z - position(&app, feet[1]).z;
                forward = forward.max(d);
                back = back.min(d);
                max_head = max_head.max(position(&app, head).y);
                max_hip = max_hip.max(position(&app, hips).y);
            }
        }
        let travel = -app.world().resource::<OnFoot>().walker.feet.z;
        println!(
            "squat {source:?} {travel:.3}m, high hips {max_hip:.3}, high head {max_head:.3}, fore/aft {forward:.3} {back:.3}"
        );
        assert!((1.90..2.05).contains(&travel) && forward > 0.16 && back < -0.16);
        assert!(max_head < standing - 0.25 && max_hip < 0.71);
        for _ in 0..30 {
            frame(&mut app, Steering::default());
        }
        assert!((position(&app, head).y - standing).abs() < 0.03);
    }
}

struct Patches {
    skin: Soles,
    points: [Vec<usize>; 6],
}

impl Patches {
    fn new(world: &mut World) -> Self {
        let skin = Soles::sample(world, f32::INFINITY);
        let actor = world.resource::<OnFoot>().figure;
        let live = world.get::<Skin>(actor).unwrap();
        let layout = live.layout();
        let mut points: [Vec<usize>; 6] = default();
        for (i, p) in skin.points.iter().enumerate() {
            let slot = (0..4)
                .max_by(|&a, &b| p.weights[a].total_cmp(&p.weights[b]))
                .unwrap();
            let bone = skin.joints[usize::from(p.bones[slot])].0;
            for side in 0..2 {
                let [a, b, c] = layout.legs[side];
                let knee_y = live.joint(&live.bind, b).translation.y;
                if bone == live.nodes[layout.arms[side][2]] {
                    points[side].push(i);
                }
                if (bone == live.nodes[a] || bone == live.nodes[b])
                    && (p.rest.y * live.scale - knee_y).abs() < 0.10
                {
                    points[side + 2].push(i);
                }
                if bone == live.nodes[c] {
                    points[side + 4].push(i);
                }
            }
        }
        assert!(points.iter().all(|p| p.len() > 16));
        Self { skin, points }
    }

    fn heights(&self, world: &World) -> [f32; 6] {
        let matrices = self
            .skin
            .joints
            .iter()
            .map(|(e, inv)| world.get::<GlobalTransform>(*e).unwrap().to_matrix() * *inv)
            .collect::<Vec<_>>();
        let mut gaps = [f32::INFINITY; 6];
        for (out, vertices) in gaps.iter_mut().zip(&self.points) {
            for &i in vertices {
                let p = &self.skin.points[i];
                let mut y = 0.;
                for (&index, &weight) in p.bones.iter().zip(&p.weights) {
                    if weight > 0. {
                        y += weight * matrices[usize::from(index)].transform_point3(p.rest).y;
                    }
                }
                *out = out.min(y);
            }
        }
        gaps
    }
}

#[test]
#[ignore = "samples the actual hands, knees and boots on both loaded skins"]
fn crawling_shares_weight_across_four_or_five_contact_patches() {
    let mut bad = Vec::new();
    // The longer approach stops at the phase seen in the owner's reel.
    // At that point the next palm and knee land almost together.
    for (source, moving_ticks) in [
        (Source::Tidewarden, 45..130),
        (Source::Missing, 45..130),
        (Source::Tidewarden, 46..218),
    ] {
        let (mut app, _file) = loaded(source);
        let patches = Patches::new(app.world_mut());
        prepare(&mut app, square());
        let mut counts = [0usize; 7];
        let mut touched = [0usize; 6];
        let mut deepest = 0_f32;
        for tick in 0..moving_ticks.end + 35 {
            let moving = moving_ticks.contains(&tick);
            frame(
                &mut app,
                Steering {
                    crawls: true,
                    forward: f32::from(moving),
                    ..default()
                },
            );
            if tick < 28 {
                continue;
            }
            let world = app.world();
            assert!(matches!(
                world.resource::<OnFoot>().walker.posture,
                Posture::Lying(_)
            ));
            let gaps = patches.heights(world);
            let mut n = 0;
            for (i, g) in gaps.into_iter().enumerate() {
                if g.abs() <= 0.022 {
                    n += 1;
                    touched[i] += 1;
                }
                deepest = deepest.min(g);
            }
            counts[n] += 1;
            if tick % 8 == 0 {
                println!(
                    "crawl {source:?} {tick} patches={n} gaps_mm {:?}",
                    gaps.map(|v| (v * 1000.).round() as i32)
                );
            }
        }
        println!("crawl summary {source:?} {counts:?}, support {touched:?}, lowest {deepest:.3}");
        if counts[..4].iter().sum::<usize>() > 0
            || touched.contains(&0)
            || deepest < -0.025
            || counts[6] != 0
        {
            bad.push(source);
        }
    }
    assert!(bad.is_empty(), "unsupported crawl {bad:?}");
}
