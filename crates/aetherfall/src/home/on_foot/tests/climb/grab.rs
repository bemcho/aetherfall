//! The same vertical jump beside a wall. A catch must need two hands
//! and stay held until the player chooses how to leave it.
use super::*;

fn at_face() -> Walker {
    let mut w = ready();
    w.balance.ready = true;
    w.feet.z = -0.44;
    w
}

fn next(w: &mut Walker, on: &Stone, keys: Steering, dt: f32) {
    let rules = WalkRules::in_metres();
    w.follow_keys(keys, 0., on, &rules);
    let delta = w.pace(keys, 0., ANY_VELOCITY, &rules, dt);
    w.step(on, delta, &rules, dt);
}

fn held(w: &Walker) -> bool {
    matches!(w.posture,Posture::Climbing(c) if c.hanging())
}

fn jump_at(on: &Stone, hz: usize, keep_w: bool, sideways: bool) -> Walker {
    let mut w = at_face();
    if sideways {
        w.facing = std::f32::consts::FRAC_PI_2;
    }
    for i in 0..hz {
        next(
            &mut w,
            on,
            Steering {
                forward: f32::from(keep_w),
                jumps: i == 0,
                ..default()
            },
            1. / hz as f32,
        );
        if i == 0 {
            assert!(matches!(w.posture, Posture::InTheAir(_)));
        }
    }
    w
}

#[test]
fn two_hands_catch_a_reachable_edge_and_w_pulls_over_it() {
    for hz in [20, 60, 144] {
        let dt = 1. / hz as f32;
        let on = stone(&obstacle(2.30, 3., 0.));
        for keep in [false, true] {
            let mut w = jump_at(&on, hz, keep, false);
            assert!(held(&w), "{hz} Hz, W={keep}: {w:?}");
            let waited = w.feet;
            for _ in 0..hz {
                next(&mut w, &on, Steering::default(), dt);
                assert!(
                    held(&w) && w.feet.distance(waited) < 0.001,
                    "lost the lip {w:?}"
                );
            }
            next(
                &mut w,
                &on,
                Steering {
                    forward: 1.,
                    ..default()
                },
                dt,
            );
            assert!(!held(&w));
            for _ in 0..3 * hz {
                next(&mut w, &on, Steering::default(), dt);
                assert!(on.is_clear(w.feet, WalkRules::in_metres().body()), "{w:?}");
                if w.posture == Posture::Standing {
                    break;
                }
            }
            assert!(
                w.posture == Posture::Standing
                    && w.feet.z < -1.60
                    && (w.feet.y - 2.30).abs() < 0.01,
                "{hz}: {w:?}"
            );
        }
    }
}

#[test]
fn s_releases_a_hanging_body_but_a_fresh_space_pushes_off_the_wall() {
    let on = stone(&obstacle(2.28, 3., 0.));
    for kick in [false, true] {
        let mut w = jump_at(&on, 60, false, true);
        assert!(held(&w), "side of a tall wall: {w:?}");
        let at = w.feet;
        let facing = w.facing;
        next(
            &mut w,
            &on,
            Steering {
                jumps: kick,
                forward: if kick { 0. } else { -1. },
                ..default()
            },
            1. / 60.,
        );
        assert!(matches!(w.posture, Posture::InTheAir(_)));
        if kick {
            assert!(w.velocity_m_s.y > 2.5);
        } else {
            assert_eq!(w.velocity_m_s, Vec2::ZERO);
            assert!(w.feet.y < at.y);
        }
        for _ in 0..90 {
            next(&mut w, &on, Steering::default(), 1. / 60.);
            assert!(!held(&w), "re-caught the same grip");
            assert_eq!(w.facing, facing, "turning through the wall on release");
            if w.posture == Posture::Standing {
                break;
            }
        }
        println!("leave grip kick={kick}, away {:.3} m", w.feet.z - at.z);
        assert_eq!(w.posture, Posture::Standing);
        assert!(w.feet.y.abs() < 0.01);
        if kick {
            assert!(w.feet.z - at.z > 0.85);
        } else {
            assert!((w.feet.z - at.z).abs() < 0.08);
        }
    }
}

#[test]
fn a_jump_needs_both_handholds_and_clear_space_above() {
    let mut roof = obstacle(2.2, 3., 0.);
    roof.extend(floor(3.55, -0.5, 3.));
    let mut post = obstacle(2.2, 3., 0.);
    for corner in post.iter_mut().skip(4).flatten() {
        corner.x = corner.x.clamp(-0.09, 0.09);
    }
    for (name, faces) in [
        ("out of reach", obstacle(2.90, 3., 0.)),
        ("thin crest", obstacle(2.25, 0.13, 0.)),
        ("low roof", roof),
        ("one hand", post),
    ] {
        let on = stone(&faces);
        let w = jump_at(&on, 60, false, false);
        assert!(!held(&w) && w.posture == Posture::Standing, "{name}: {w:?}");
    }
    let on = stone(&obstacle(2.2, 3., 0.));
    let mut w = at_face();
    w.feet.y = 0.64;
    w.posture = Posture::InTheAir(super::super::super::jump::Jump::fall(
        w.feet,
        Vec2::ZERO,
        &WalkRules::in_metres(),
    ));
    for _ in 0..60 {
        next(&mut w, &on, Steering::default(), 1. / 60.);
        assert!(!held(&w), "a deliberate walk-off cannot grab a nearby wall");
    }
}
