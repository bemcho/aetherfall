//! The same vertical jump beside a wall. A catch must need two hands
//! and stay held until the player chooses how to leave it.
use super::*;

fn at_face() -> Walker {
    let mut w = ready();
    w.balance.ready = true;
    w.feet.z = -0.44;
    w
}

#[test]
fn automatic_climbing_pulls_from_held_keys_or_a_second_tap_before_the_grip_settles() {
    let on = stone(&obstacle(2.30, 3., 0.));
    for hz in [20, 60, 144] {
        for how in ["hold", "pump", "air tap", "grip tap"] {
            let mut w = at_face();
            let mut caught = false;
            for frame in 0..4 * hz {
                let first_grip = held(&w) && !caught;
                caught |= first_grip;
                let pressing = frame == 0
                    || match how {
                        "pump" => frame % (hz / 7) == 0,
                        "air tap" => frame == hz / 6,
                        "grip tap" => first_grip,
                        _ => false,
                    };
                let jumping = how == "hold" || pressing;
                w.balance.climbing.read(true, pressing, jumping);
                let keys = Steering {
                    jumps: pressing,
                    forward: f32::from(matches!(how, "pump" | "hold")),
                    ..default()
                };
                next(&mut w, &on, keys, 1. / hz as f32);
                if w.posture == Posture::Standing {
                    break;
                }
            }
            assert!(
                caught && w.posture == Posture::Standing && (w.feet.y - 2.30).abs() < 0.01,
                "{how} at {hz} Hz: {w:?}"
            );
        }
    }
}

#[test]
fn automatic_climbing_allows_a_drop_even_with_a_pull_queued() {
    let on = stone(&obstacle(2.30, 3., 0.));
    let mut w = at_face();
    for frame in 0..60 {
        let drop_now = held(&w);
        w.balance.climbing.read(true, frame == 0 || drop_now, true);
        let keys = Steering {
            jumps: frame == 0 || drop_now,
            forward: if drop_now { -1. } else { 1. },
            ..default()
        };
        if drop_now {
            w.follow_keys(keys, 0., &on, &WalkRules::in_metres());
            assert!(matches!(w.posture, Posture::InTheAir(j) if j.from_grip && j.rises_m_s == 0.));
            assert_eq!(w.velocity_m_s, Vec2::ZERO);
            return;
        }
        next(&mut w, &on, keys, 1. / 60.);
    }
    panic!("never reached the grip");
}

#[test]
fn holding_jump_never_relaunches_at_an_unreachable_wall() {
    let on = stone(&obstacle(4.0, 3., 0.));
    let mut w = at_face();
    for frame in 0..180 {
        w.balance.climbing.read(true, frame == 0, true);
        next(
            &mut w,
            &on,
            Steering {
                forward: 1.,
                jumps: frame == 0,
                ..default()
            },
            1. / 60.,
        );
        if frame > 60 {
            assert_eq!(w.posture, Posture::Standing, "{frame}: {w:?}");
        }
    }
}

#[test]
fn holding_jump_only_repeats_a_climb_at_a_real_obstacle() {
    let ground = stone(&floor(0., -5., 6.));
    let on = stone(&obstacle(2.30, 3., 0.));
    let mut w = at_face();
    let keys = Steering {
        forward: 1.,
        ..default()
    };
    for frame in 0..70 {
        w.balance.climbing.read(true, frame == 0, true);
        next(
            &mut w,
            &ground,
            Steering {
                jumps: frame == 0,
                ..keys
            },
            1. / 60.,
        );
        if frame > 45 {
            assert_eq!(w.posture, Posture::Standing);
        }
    }
    w.feet.z = -0.44;
    for _ in 0..240 {
        next(&mut w, &on, keys, 1. / 60.);
        if w.posture == Posture::Standing && w.feet.y > 2. {
            return;
        }
    }
    panic!("held keys did not carry over to the obstacle: {w:?}");
}

pub(super) fn next(w: &mut Walker, on: &impl Footing, keys: Steering, dt: f32) {
    next_looking(w, on, keys, 0., dt);
}

pub(super) fn next_looking(
    w: &mut Walker,
    on: &impl Footing,
    keys: Steering,
    view_yaw: f32,
    dt: f32,
) {
    let rules = WalkRules::in_metres();
    w.follow_keys(keys, view_yaw, on, &rules);
    let delta = w.pace(keys, view_yaw, ANY_VELOCITY, &rules, dt);
    w.step(on, delta, &rules, dt);
}

pub(super) fn held(w: &Walker) -> bool {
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
            let landed = w.feet;
            for _ in 0..30 {
                next(&mut w, &on, Steering::default(), 1. / 60.);
                assert_eq!(w.facing, facing, "turning with residual kick speed");
            }
            assert!(w.feet.z > landed.z + 0.2 && w.velocity_m_s == Vec2::ZERO);
            next(
                &mut w,
                &on,
                Steering {
                    right: 1.,
                    ..default()
                },
                1. / 60.,
            );
            assert_ne!(w.facing, facing, "fresh steering should turn the body");
        } else {
            assert!((w.feet.z - at.z).abs() < 0.08);
        }
    }
}

#[test]
fn a_running_jump_along_the_wall_keeps_its_sideways_momentum() {
    // At sprint speed the body would travel farther along the wall
    // than either arm can reach before the grip closes.
    let on = stone(&obstacle(2.28, 3., 0.));
    let speed = WalkRules::in_metres().run_m_s;
    for hz in [20, 60, 144] {
        let mut w = at_face();
        w.feet.x = -1.85;
        w.velocity_m_s = Vec2::X * speed;
        w.facing = -std::f32::consts::FRAC_PI_2;
        for i in 0..hz {
            let keys = Steering {
                jumps: i == 0,
                right: 1.,
                runs: true,
                ..default()
            };
            next(&mut w, &on, keys, 1. / hz as f32);
            assert!(!held(&w), "caught a passing runner at {hz} Hz, step {i}");
        }
        assert!(w.feet.x > 2.4 && w.posture == Posture::Standing);
    }
}

fn resume_at_grip(scratch: &Scratch, manual: bool) -> (App, (Vec3, Posture)) {
    let (mut app, win) = trial(scratch);
    if manual {
        app.world_mut().write_message(gt_settings::SetGameValue {
            key: "climbing".into(),
            value: "manual".into(),
        });
        app.update();
    }
    begin(&mut app);
    let on = stone(&obstacle(2.28, 3., 0.));
    let w = jump_at(&on, 60, true, false);
    assert!(held(&w));
    app.insert_resource(on);
    {
        let mut walk = app.world_mut().resource_mut::<OnFoot>();
        walk.rules = WalkRules::in_metres();
        walk.walker = w;
    }
    app.update();
    let mark = (feet(&app), posture(&app));
    assert!(matches!(mark.1, Posture::Climbing(c) if c.hanging()));
    app.world_mut().get_mut::<Window>(win).unwrap().focused = false;
    updates(&mut app, 8);
    assert_eq!((feet(&app), posture(&app)), mark);
    app.world_mut().get_mut::<Window>(win).unwrap().focused = true;
    updates(&mut app, 3);
    let dialog = app.world_mut().spawn(Dialog::default()).id();
    updates(&mut app, 8);
    assert_eq!((feet(&app), posture(&app)), mark);
    app.world_mut().despawn(dialog);
    key(&mut app, KeyCode::Space, Pressed);
    updates(&mut app, 2);
    key(&mut app, KeyCode::Space, Released);
    app.update();
    assert_eq!((feet(&app), posture(&app)), mark);
    (app, mark)
}

#[test]
fn focus_and_menu_hold_the_grip_and_resume_needs_a_fresh_jump() {
    let scratch = Scratch::new("foot-grip-paused");
    let (mut app, mark) = resume_at_grip(&scratch, true);
    tap(&mut app, KeyCode::Space);
    assert!(is_in_the_air(&app));
    assert!(feet(&app).z > mark.0.z);
}

#[test]
fn automatic_climbing_waits_for_a_fresh_tap_after_focus_and_menu() {
    let scratch = Scratch::new("foot-automatic-paused");
    let (mut app, mark) = resume_at_grip(&scratch, false);
    tap(&mut app, KeyCode::Space);
    assert!(matches!(posture(&app), Posture::Climbing(c) if !c.hanging()));
    for _ in 0..180 {
        if posture(&app) == Posture::Standing {
            break;
        }
        app.update();
    }
    assert_eq!(posture(&app), Posture::Standing);
    assert!(feet(&app).z < mark.0.z && (feet(&app).y - 2.28).abs() < 0.01);
}

/// Owner, 30/12/2026: a thin wall is no place to stand, but a body can go over
/// it and down the far side.
#[test]
fn a_thin_crest_is_held_and_climbed_over() {
    let on = stone(&obstacle(2.25, 0.13, 0.));
    let mut w = jump_at(&on, 60, false, false);
    assert!(held(&w), "{w:?}");
    let ahead = Steering {
        forward: 1.,
        ..default()
    };
    next(&mut w, &on, Steering::default(), 1. / 60.);
    next(&mut w, &on, ahead, 1. / 60.);
    for _ in 0..240 {
        next(&mut w, &on, Steering::default(), 1. / 60.);
    }
    assert!(
        w.posture == Posture::Standing && w.feet.y.abs() < 0.01 && w.feet.z < -FRONT - 0.13,
        "{w:?}"
    );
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

#[test]
fn an_aimed_jump_reaches_the_high_lip_from_a_short_step_back() {
    let on = stone(&obstacle(2.607, 3., 0.));
    for hz in [20, 30, 60, 144] {
        for keep in [false, true] {
            let mut w = at_face();
            w.feet.z = 0.037;
            w.facing = 10.4_f32.to_radians();
            let from = w.feet;
            for step in 0..hz {
                let last = w.feet;
                next(
                    &mut w,
                    &on,
                    Steering {
                        jumps: step == 0,
                        forward: f32::from(keep),
                        ..default()
                    },
                    1. / hz as f32,
                );
                assert!(w.feet.distance(last) < 4.9 / hz as f32);
            }
            assert!(held(&w), "{hz} Hz, W={keep}: {w:?}");
            assert!(w.feet.z < from.z - 0.35 && w.feet.y < 0.88);
            next(&mut w, &on, Steering::default(), 1. / hz as f32);
            next(
                &mut w,
                &on,
                Steering {
                    forward: 1.,
                    ..default()
                },
                1. / hz as f32,
            );
            for _ in 0..hz * 3 {
                next(&mut w, &on, Steering::default(), 1. / hz as f32);
                if w.posture == Posture::Standing {
                    break;
                }
            }
            assert!(w.posture == Posture::Standing && (w.feet.y - 2.607).abs() < 0.01);
        }
    }
}

/// The floor is under three metres below the takeoff, but over five below the
/// top, so the body rolls as after any such fall.
#[test]
fn a_fall_of_over_five_metres_from_the_top_ends_in_a_roll() {
    let on = stone(&obstacle(2.25, 0.13, 2.9));
    let mut w = jump_at(&on, 60, false, false);
    assert!(held(&w), "{w:?}");
    let ahead = Steering {
        forward: 1.,
        ..default()
    };
    next(&mut w, &on, Steering::default(), 1. / 60.);
    next(&mut w, &on, ahead, 1. / 60.);
    let mut rolled = false;
    for _ in 0..300 {
        next(&mut w, &on, Steering::default(), 1. / 60.);
        rolled |= matches!(w.posture, Posture::Rolling(_));
    }
    assert!(rolled && (w.feet.y + 2.9).abs() < 0.01, "{w:?}");
}

/// Owner, 30/12/2026: a thin wall 2.61 m high has a floor to come down to, so
/// its lip is aimed at like any other.
#[test]
fn a_jump_in_place_is_aimed_at_a_thin_lip() {
    let on = stone(&obstacle(2.61, 0.12, 0.));
    let mut w = at_face();
    w.feet.z = 0.83 - FRONT;
    let from = w.feet;
    space(&mut w, &on);
    let Posture::InTheAir(jump) = w.posture else {
        panic!("an aimed jump: {w:?}")
    };
    let rules = WalkRules::in_metres();
    let normal = super::super::super::jump::Jump::new(from, Vec2::ZERO, Vec2::ZERO, &rules);
    assert!(jump.rises_m_s > normal.rises_m_s, "{w:?}");
    for _ in 0..60 {
        next(&mut w, &on, Steering::default(), 1. / 60.);
    }
    assert!(held(&w), "{w:?}");
}

#[test]
fn a_jump_in_place_keeps_its_normal_launch_without_a_safe_lip_ahead() {
    let mut roof = obstacle(2.61, 3., 0.);
    roof.extend(floor(3.55, -0.5, 3.));
    for (height, depth, gap, yaw) in [
        (2.90, 3., 0.83, 0.),
        (2.61, 3., 1.15, 0.),
        (2.61, 3., 0.83, std::f32::consts::PI),
        (0., 0., 0.83, 0.),
    ] {
        let on = if height == 0. {
            stone(&roof)
        } else {
            stone(&obstacle(height, depth, 0.))
        };
        let mut w = at_face();
        w.feet.z = gap - FRONT;
        w.facing = yaw;
        let from = w.feet;
        space(&mut w, &on);
        let Posture::InTheAir(jump) = w.posture else {
            panic!("normal jump")
        };
        let rules = WalkRules::in_metres();
        let normal = super::super::super::jump::Jump::new(from, Vec2::ZERO, Vec2::ZERO, &rules);
        assert_eq!(
            jump.rises_m_s, normal.rises_m_s,
            "{height} high, {depth} deep, from {gap}, facing {yaw}"
        );
        assert_eq!(w.velocity_m_s, Vec2::ZERO);
        for _ in 0..60 {
            next(&mut w, &on, Steering::default(), 1. / 60.);
            assert!(!held(&w));
        }
        assert!(w.feet.distance(from) < 0.002);
    }
}
