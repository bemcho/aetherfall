//! The feet, gloves and knees must clear the stone between settled poses,
//! including the frame that changes the walker's posture.
use super::*;

mod grip_fit;

const WALL: f32 = 2.28;

/// Check the visible body through contact and the full fade to idle. The
/// coping has a far face too. A toe beyond it is in air, not inside stone.
#[test]
#[ignore = "uses the installed moves and the private Roadside skin"]
fn climb_finish_plants_both_loaded_figures_on_a_short_top() {
    let depth = 0.34;
    for source in [Source::Tidewarden, Source::Missing] {
        let (mut app, _file) = loaded(source);
        let mesh = Soles::sample(app.world_mut(), f32::INFINITY);
        for hz in [20, 60, 144] {
            prepare(&mut app, climb::stone(&climb::obstacle(WALL, depth, 0.)));
            app.world_mut().resource_mut::<OnFoot>().walker.feet.z = -0.44;
            let mut deepest = (0., 0, Vec3::ZERO);
            let mut landed = None;
            let mut held = false;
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
                let walk = world.resource::<OnFoot>();
                held |= crate::home::on_foot::hanging(walk);
                let w = walk.walker;
                if matches!(w.posture, Posture::Climbing(c) if c.landed()) {
                    landed.get_or_insert(w.feet);
                }
                if let Some(at) = landed {
                    assert_eq!(w.feet, at, "{source:?} at {hz} Hz, tick {tick}");
                }
                for p in mesh.displayed(world) {
                    let past = -p.z - 0.79;
                    let inside = past.min(depth - past).min(WALL - p.y).max(-p.y);
                    if inside > deepest.0 {
                        deepest = (inside, tick, p);
                    }
                }
            }
            let w = app.world().resource::<OnFoot>().walker;
            println!(
                "finish {source:?} at {hz} Hz: {:?}, deepest {deepest:?}",
                w.feet
            );
            assert!(held && landed.is_some() && w.posture == Posture::Standing);
            assert!((w.feet.y - WALL).abs() < 0.01 && deepest.0 <= 0.035);
            // Count a contact only over the stone, under each boot separately.
            for side in [-1., 1.] {
                assert!(
                    mesh.displayed(app.world()).any(|p| {
                        p.x * side > 0.025
                            && (0.79..0.79 + depth).contains(&-p.z)
                            && (p.y - WALL).abs() <= 0.022
                    }),
                    "unsupported boot {side} on {source:?} at {hz} Hz"
                );
            }
        }
    }
}

/// Use the same dominant joint as the contact trace. Toe joints beneath
/// an ankle belong to that boot, but the shin above it does not.
fn boot_vertices(world: &World, mesh: &Soles) -> Vec<bool> {
    let actor = world.resource::<OnFoot>().figure;
    let skin = world.get::<Skin>(actor).unwrap();
    let feet = skin.layout().legs.map(|leg| skin.nodes[leg[2]]);
    mesh.points
        .iter()
        .map(|point| {
            let mut joint = rough::strongest_joint(mesh, point);
            while !feet.contains(&joint) {
                let Some(parent) = world.get::<ChildOf>(joint) else {
                    return false;
                };
                joint = parent.parent();
            }
            true
        })
        .collect()
}

/// The end of the swing can reach higher stone than the standing spot.
/// Check the visible surface through the pull and settlement on that slope.
#[test]
#[ignore = "opens the three installed skins and moves"]
fn climb_finish_uphill_keeps_the_loaded_figures_clear() {
    let mut failures = Vec::new();
    for source in [Source::Tidewarden, Source::Missing, Source::CityAdult] {
        let (mut app, _file) = loaded(source);
        let mesh = Soles::sample(app.world_mut(), f32::INFINITY);
        let boot = boot_vertices(app.world(), &mesh);
        assert!(boot.contains(&true) && boot.contains(&false));
        for (depth, degrees) in [
            (0.55, 5_f32),
            (0.50, 8.),
            (0.55, 15.),
            (0.55, 20.),
            (0.55, 30.),
        ] {
            let angle = degrees.to_radians();
            let mut faces = climb::obstacle(2.2, depth, 0.);
            for p in faces.iter_mut().flatten().filter(|p| p.y > 0.) {
                p.y += (-p.z - 0.79) * angle.tan();
            }
            for hz in [60, 20, 144] {
                prepare(&mut app, climb::stone(&faces));
                app.world_mut().resource_mut::<OnFoot>().walker.feet.z = -0.44;
                let mut held = false;
                let mut landing_boot = (0_f32, 0, 0, 0., Vec3::ZERO);
                let mut other_boot = landing_boot;
                let mut body = landing_boot;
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
                    let walk = world.resource::<OnFoot>();
                    held |= crate::home::on_foot::hanging(walk);
                    let phase = match walk.walker.posture {
                        Posture::Climbing(c) => c.phase(),
                        _ => 0.,
                    };
                    // Include the end of the swing just before touchdown
                    // (phase 0.994 at 20 Hz) and the planted landing blend.
                    let landing = matches!(walk.walker.posture, Posture::Climbing(c)
                        if c.swinging_uphill() && phase >= 0.90);
                    for (i, p) in mesh.displayed(world).enumerate() {
                        let past = -p.z - 0.79;
                        let under = (2.2 - p.y) * angle.cos() + past * angle.sin();
                        let inside = past.min(depth - past).min(under).max(-p.y);
                        let peak = if !boot[i] {
                            &mut body
                        } else if landing && p.y >= 2.2 && (0.0..depth).contains(&past) {
                            &mut landing_boot
                        } else {
                            &mut other_boot
                        };
                        if inside > peak.0 {
                            *peak = (inside, tick, i, phase, p);
                        }
                    }
                }
                let world = app.world();
                let w = world.resource::<OnFoot>().walker;
                let past = -w.feet.z - 0.79;
                for (part, (inside, tick, index, phase, point)) in [
                    ("landing boot", landing_boot),
                    ("other boot", other_boot),
                    ("non-boot", body),
                ] {
                    if inside == 0. {
                        println!("uphill {source:?} {degrees} deg {hz} Hz {part} depth 0.00000");
                        continue;
                    }
                    let joint = rough::strongest_joint(&mesh, &mesh.points[index]);
                    let name = world.get::<Name>(joint).unwrap();
                    println!(
                        "uphill {source:?} {degrees} deg {hz} Hz {part} depth {inside:.5} at {tick}, phase {phase:.3}, {name} {point:?}, held {held}, feet {:?}",
                        w.feet
                    );
                }
                // Owner decision 764 applies only to uphill boot landings.
                if !held
                    || w.posture != Posture::Standing
                    || w.feet.y <= 2.1
                    || past < 0.09
                    || past + 0.20 > depth
                    || landing_boot.0 >= 0.060
                    || other_boot.0 >= 0.035
                    || body.0 >= 0.035
                {
                    failures.push((source, degrees, hz));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "uphill grip, landing or skin: {failures:?}"
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Move {
    Crawl,
    Pull,
    Drop,
    ShortDrop,
    Kick,
}

impl Move {
    fn wall(self) -> f32 {
        // At a lower lip the heels land before the hands finish withdrawing.
        if self == Self::ShortDrop { 1.83 } else { WALL }
    }

    fn keys(self, tick: usize) -> Steering {
        if self == Self::Crawl {
            return Steering {
                crawls: (15..72).contains(&tick),
                ..default()
            };
        }
        Steering {
            jumps: tick == 20 || (self == Self::Kick && tick == 96),
            forward: match self {
                Self::Pull if tick == 98 => 1.,
                Self::Drop | Self::ShortDrop if tick == 96 => -1.,
                _ => 0.,
            },
            ..default()
        }
    }

    fn penetration(self, p: Vec3) -> f32 {
        if self == Self::Crawl {
            return -p.y;
        }
        // The nearest way out of the lip is through its face or its top.
        (-p.y).max((-0.79 - p.z).min(self.wall() - p.y))
    }
}

#[test]
#[ignore = "samples the displayed skins at 60 Hz through the transitions"]
fn loaded_crawl_and_grip_transitions_clear_the_stone() {
    let mut bad = Vec::new();
    for source in [Source::Tidewarden, Source::Missing, Source::CityAdult] {
        let (mut app, _file) = loaded(source);
        let mesh = Soles::sample(app.world_mut(), f32::INFINITY);
        for action in [
            Move::Crawl,
            Move::Pull,
            Move::Drop,
            Move::Kick,
            Move::ShortDrop,
        ] {
            let crawl = action == Move::Crawl;
            let stone = if crawl {
                square()
            } else {
                climb::stone(&climb::obstacle(action.wall(), 3., 0.))
            };
            prepare(&mut app, stone);
            if !crawl {
                app.world_mut().resource_mut::<OnFoot>().walker.feet.z = -0.44;
            }
            let mut deepest = (0., 0, Vec3::ZERO);
            let mut jump = (0., 0, 0);
            let mut last = Vec::new();
            let mut held = false;
            let frames = if action == Move::Pull { 210 } else { 145 };
            for tick in 0..frames {
                frame(&mut app, action.keys(tick));
                let world = app.world();
                held |= crate::home::on_foot::hanging(world.resource::<OnFoot>());
                let joints: Vec<Vec3> = mesh
                    .joints
                    .iter()
                    .map(|(e, _)| world.get::<GlobalTransform>(*e).unwrap().translation())
                    .collect();
                for (i, (a, b)) in joints.iter().zip(&last).enumerate() {
                    let distance = a.distance(*b);
                    if distance > jump.0 {
                        jump = (distance, tick, i);
                    }
                }
                last = joints;
                for p in mesh.displayed(world).step_by(3) {
                    let depth = action.penetration(p);
                    if depth > deepest.0 {
                        deepest = (depth, tick, p);
                    }
                }
            }
            let w = app.world().resource::<OnFoot>().walker;
            println!("transition {source:?} {action:?} depth {deepest:?} joint step {jump:?}");
            assert_eq!(held, !crawl);
            assert_eq!(w.posture, Posture::Standing);
            let target = if action == Move::Pull { WALL } else { 0. };
            assert!((w.feet.y - target).abs() < 0.01);
            if deepest.0 > 0.035 || jump.0 > 0.25 {
                bad.push((source, action));
            }
        }
    }
    assert!(bad.is_empty(), "penetration or a one-frame jump in {bad:?}");
}

/// A wrist can be on target while its sleeve spins. Subtract the swing
/// that took the joint to its new direction to isolate twist on the bone.
#[derive(Clone, Copy)]
struct Segment {
    axis: Vec3,
    rotation: Quat,
}

impl Segment {
    fn twist(self, next: Self) -> f32 {
        let swing = Quat::from_rotation_arc(self.axis, next.axis);
        (swing * self.rotation)
            .angle_between(next.rotation)
            .to_degrees()
    }
}

struct SampledPose {
    arms: [[Segment; 2]; 2],
    knees: [f32; 2],
}

impl SampledPose {
    fn read(world: &World) -> Self {
        let skin = world
            .get::<Skin>(world.resource::<OnFoot>().figure)
            .unwrap();
        let global = |i: usize| world.get::<GlobalTransform>(skin.nodes[i]).unwrap();
        let rig = skin.layout();
        let arms = rig.arms.map(|[a, b, c]| {
            [(a, b), (b, c)].map(|(from, to)| {
                let bone = global(from);
                Segment {
                    axis: (global(to).translation() - bone.translation()).normalize(),
                    rotation: bone.rotation(),
                }
            })
        });
        // The fixture faces north. Remove any movement of the pelvis.
        let knees = rig
            .legs
            .map(|[upper, knee, _]| global(knee).translation().x - global(upper).translation().x);
        Self { arms, knees }
    }
}

#[test]
#[ignore = "uses the three fitted skins at 60 Hz to measure axial and lateral changes"]
fn sleeves_follow_the_elbow_and_the_landing_keeps_the_knee_in_its_plane() {
    let mut failures = Vec::new();
    for source in [Source::Tidewarden, Source::Missing, Source::CityAdult] {
        let (mut app, _file) = loaded(source);
        for action in [Move::Pull, Move::Drop, Move::ShortDrop, Move::Kick] {
            prepare(
                &mut app,
                climb::stone(&climb::obstacle(action.wall(), 3., 0.)),
            );
            app.world_mut().resource_mut::<OnFoot>().walker.feet.z = -0.44;
            let mut last = SampledPose::read(app.world());
            let mut roll = (0_f32, 0);
            let mut shift = (0_f32, 0);
            let mut hung = false;
            let frames = if action == Move::Pull { 210 } else { 145 };
            for tick in 0..frames {
                frame(&mut app, action.keys(tick));
                let world = app.world();
                let walk = world.resource::<OnFoot>();
                hung |= crate::home::on_foot::hanging(walk);
                let next = SampledPose::read(world);
                if hung {
                    for (a, b) in last
                        .arms
                        .into_iter()
                        .flatten()
                        .zip(next.arms.into_iter().flatten())
                    {
                        let turn = a.twist(b);
                        assert!(turn.is_finite());
                        if turn > roll.0 {
                            roll = (turn, tick);
                        }
                    }
                    if walk.walker.posture == Posture::Standing {
                        for (a, b) in last.knees.into_iter().zip(next.knees) {
                            if (a - b).abs() > shift.0 {
                                shift = ((a - b).abs(), tick);
                            }
                        }
                    }
                }
                last = next;
            }
            println!(
                "handoff {source:?} {action:?} max twist deg {roll:?}, lateral knee m {shift:?}"
            );
            assert!(hung && app.world().resource::<OnFoot>().walker.posture == Posture::Standing);
            // Pose regression bounds at 60 Hz. The older 25 cm
            // joint check missed a 91 degree spin and a 16 cm knee shift.
            if roll.0 > 35. || shift.0 > 0.06 {
                failures.push((source, action));
            }
        }
    }
    assert!(failures.is_empty(), "sleeve or knee snaps {failures:?}");
}
