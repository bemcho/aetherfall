//! Walking repeatedly into a broad high tread needs no jump. Rails and drops
//! still require an explicit Space press and a separately proven climb.
use super::*;

fn follow(solid: &impl Footing, rules: &WalkRules, keys: Steering, rate: u16) -> (Walker, bool) {
    let mut w = ready();
    w.balance.ready = true;
    let mut assisted = false;
    let dt = 1. / f32::from(rate);
    for _ in 0..rate * 3 {
        let before = w.feet;
        w.follow_keys(keys, 0., solid, rules);
        assisted |= matches!(w.posture, Posture::Climbing(_));
        let way = w.pace(keys, 0., ANY_VELOCITY, rules, dt);
        w.step(solid, way, rules, dt);
        assert!(
            !matches!(w.posture, Posture::InTheAir(_)),
            "unexpected jump {w:?}"
        );
        assert!(
            solid.is_clear(w.feet, rules.body_in(w.posture)),
            "in stone {w:?}"
        );
        if assisted && matches!(w.posture, Posture::Climbing(_)) {
            assert!(
                rules.scale.real(w.feet.distance(before)) < dt * 6.5 + 0.02,
                "skipped a tread {before:?} -> {w:?}"
            );
        }
        if w.feet.z < -rules.scale.metres(1.95) && w.posture == Posture::Standing {
            break;
        }
    }
    (w, assisted)
}

fn forward() -> Steering {
    Steering {
        forward: 1.,
        ..default()
    }
}

#[test]
fn keep_walking_up_to_three_ordinary_risers_without_space() {
    for height in [0.18, 0.35, 0.36, 0.50, 0.74, 0.78, 1., 1.05] {
        let solid = stone(&obstacle(height, 4., 0.));
        for rate in [20, 60, 144] {
            let (w, assisted) = follow(&solid, &WalkRules::in_metres(), forward(), rate);
            assert!(
                w.feet.z < -1.94 && (w.feet.y - height).abs() < 0.005,
                "{height}m, {rate} Hz, {w:?}"
            );
            assert_eq!(assisted, height > 0.35, "{height}m, {rate} Hz");
        }
    }
}

#[test]
fn automatic_steps_use_real_metres_and_a_real_upper_landing() {
    let rules = WalkRules::trial();
    for height in [0.50, 1.05] {
        let faces = obstacle(height, 4., 0.)
            .into_iter()
            .map(|tri| tri.map(|p| p * rules.scale.metres(1.)))
            .collect::<Vec<_>>();
        let solid = stone(&faces);
        let (w, assisted) = follow(
            &solid,
            &rules,
            Steering {
                runs: true,
                ..forward()
            },
            60,
        );
        assert!(
            assisted && (rules.scale.real(w.feet.y) - height).abs() < 0.005,
            "{height}m, {w:?}"
        );
    }
}

#[test]
fn a_fence_gap_low_roof_tall_wall_or_crouch_has_no_automatic_way_up() {
    let mut roof = obstacle(0.55, 3., 0.);
    roof.extend(floor(2.02, -0.5, 3.));
    let mut gap = obstacle(0.6, 3., 0.).split_off(2);
    gap.extend(floor(0., -4., 0.25));
    for (name, faces, keys) in [
        ("fence", obstacle(1., 0.07, 0.), forward()),
        ("thin perch", obstacle(0.55, 0.23, 0.), forward()),
        ("rail above a drop", obstacle(0.85, 0.09, 2.), forward()),
        ("over 3x", obstacle(1.06, 4., 0.), forward()),
        ("wall", obstacle(3., 4., 0.), forward()),
        ("roof", roof, forward()),
        (
            "crouch",
            obstacle(0.55, 4., 0.),
            Steering {
                crouches: true,
                ..forward()
            },
        ),
    ] {
        let (w, assisted) = follow(&stone(&faces), &WalkRules::in_metres(), keys, 20);
        assert!(
            !assisted && w.feet.z > -FRONT && w.feet.y.abs() < 0.005,
            "{name}: {w:?}"
        );
    }
    let mut w = ready();
    w.balance.ready = true;
    w.follow_keys(forward(), 0., &stone(&gap), &WalkRules::in_metres());
    assert_eq!(w.posture, Posture::Standing);
}

#[test]
fn manual_space_keeps_the_higher_hand_climb_and_the_right_to_jump() {
    for (height, climb) in [(0.56, false), (1.05, true), (1.35, true), (1.55, false)] {
        let mut w = ready();
        w.balance.ready = true;
        let solid = stone(&obstacle(height, 4., 0.));
        w.follow_keys(
            Steering {
                jumps: true,
                ..forward()
            },
            0.,
            &solid,
            &WalkRules::in_metres(),
        );
        assert_eq!(
            matches!(w.posture, Posture::Climbing(_)),
            climb,
            "{height}: {w:?}"
        );
        if !climb {
            assert!(matches!(w.posture, Posture::InTheAir(_)));
        }
    }
}
