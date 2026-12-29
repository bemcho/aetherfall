//! The feet, gloves and knees must clear the stone between settled poses,
//! including the frame that changes the walker's posture.
use super::*;

const WALL: f32 = 2.28;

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
