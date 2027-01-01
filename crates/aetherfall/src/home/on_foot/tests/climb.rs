//! The same Space press with and without a safe climb. The mesh is in real metres.

use super::super::walker::ANY_VELOCITY;
use super::*;

#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
pub(in super::super) mod below_chest;
#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
mod grab;
#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
mod high_steps;
#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
mod shapes;

type Face = [Vec3; 3];
const FRONT: f32 = 0.79;

fn quad(a: Vec3, b: Vec3, c: Vec3, d: Vec3) -> [Face; 2] {
    [[a, b, c], [c, d, a]]
}

fn floor(y: f32, from: f32, to: f32) -> [Face; 2] {
    quad(
        Vec3::new(-4., y, -from),
        Vec3::new(4., y, -from),
        Vec3::new(4., y, -to),
        Vec3::new(-4., y, -to),
    )
}

fn wall(z: f32, bottom: f32, top: f32) -> [Face; 2] {
    quad(
        Vec3::new(-4., bottom, -z),
        Vec3::new(4., bottom, -z),
        Vec3::new(4., top, -z),
        Vec3::new(-4., top, -z),
    )
}

pub(in super::super) fn obstacle(height: f32, depth: f32, drop: f32) -> Vec<Face> {
    let edge = FRONT + depth;
    [
        floor(0., -5., FRONT),
        floor(-drop, FRONT, 6.),
        wall(FRONT, 0., height),
        floor(height, FRONT, edge),
        wall(edge, -drop, height),
    ]
    .concat()
}

pub(in super::super) fn stone(faces: &[Face]) -> Stone {
    Stone::Square(Square {
        mesh: SolidMesh::new(faces).unwrap(),
        #[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
        faces: faces.to_vec(),
        bounds: Rect::from_center_size(Vec2::ZERO, Vec2::splat(12.)),
        rooms: None,
    })
}

pub(in super::super) fn rail() -> Stone {
    stone(&obstacle(1., 0.07, 0.))
}

pub(in super::super) fn ready() -> Walker {
    Walker {
        has_climb: true,
        ..default()
    }
}

pub(in super::super) fn space(walker: &mut Walker, on: &impl Footing) {
    walker.follow_keys(
        Steering {
            jumps: true,
            ..default()
        },
        0.,
        on,
        &WalkRules::in_metres(),
    );
}

pub(in super::super) fn advance(walker: &mut Walker, on: &impl Footing, dt: f32) {
    let rules = WalkRules::in_metres();
    walker.follow_keys(default(), 0., on, &rules);
    let way = walker.pace(default(), 0., ANY_VELOCITY, &rules, dt);
    walker.step(on, way, &rules, dt);
}

fn finish(walker: &mut Walker, on: &impl Footing, rate: u16) -> f32 {
    let dt = 1. / f32::from(rate);
    let mut time = 0.;
    let mut crossed = false;
    assert!(matches!(walker.posture, Posture::Climbing(_)), "{walker:?}");
    while matches!(walker.posture, Posture::Climbing(_)) {
        advance(walker, on, dt);
        time += dt;
        assert!(time < 4., "stalled: {walker:?}");
        if walker.feet.z < -FRONT && walker.feet.y > 0.99 {
            crossed = true;
        }
        assert!(
            on.is_clear(walker.feet, WalkRules::in_metres().body()),
            "{walker:?}"
        );
    }
    assert!(crossed);
    assert_eq!(walker.posture, Posture::Standing);
    time
}

#[test]
fn the_rail_needs_the_clip_and_a_real_landing_behind_it() {
    let on = rail();
    let mut missing = Walker::default();
    space(&mut missing, &on);
    assert!(matches!(missing.posture, Posture::InTheAir(_)));
    for rate in [20, 60, 144] {
        let mut walker = ready();
        space(&mut walker, &on);
        let seconds = finish(&mut walker, &on, rate);
        assert!(seconds > 1., "the drop took no time");
        assert!(
            walker.feet.z < -1.6 && walker.feet.y.abs() < 0.01,
            "{walker:?}"
        );
    }
}

#[test]
fn a_deep_step_keeps_the_feet_on_top_at_each_picture_rate() {
    let on = stone(&obstacle(1., 3., 0.));
    let mut times = Vec::new();
    for rate in [20, 60, 144] {
        let mut walker = ready();
        space(&mut walker, &on);
        times.push(finish(&mut walker, &on, rate));
        assert!((walker.feet.y - 1.).abs() < 0.01, "{walker:?}");
        assert!((walker.feet.z + 1.67638).abs() < 0.01, "{walker:?}");
    }
    assert!(
        times.iter().all(|t| (t - times[0]).abs() < 0.051),
        "{times:?}"
    );
}

#[test]
fn no_fit_no_route_or_no_room_keeps_the_ordinary_jump() {
    let mut roof = obstacle(1., 0.07, 0.);
    roof.extend(floor(1.81, FRONT, FRONT + 0.07));
    let mut beyond = obstacle(1., 0.07, 0.);
    beyond.extend(wall(1.6, 0., 4.));
    let mut gap = obstacle(1., 0.07, 0.).split_off(2);
    gap.extend(floor(0., -4., 0.25));
    for (name, faces) in [
        ("open", floor(0., -4., 6.).to_vec()),
        ("low", obstacle(0.39, 0.07, 0.)),
        ("no hand fit", obstacle(0.41, 0.07, 0.)),
        ("too high", obstacle(1.51, 0.07, 0.)),
        ("boot still over the top", obstacle(1., 0.7, 0.)),
        ("short top", obstacle(1., 0.8, 0.)),
        ("roof", roof),
        ("behind", beyond),
        ("gap", gap),
    ] {
        let on = stone(&faces);
        let mut walker = ready();
        space(&mut walker, &on);
        assert!(
            matches!(walker.posture, Posture::InTheAir(_)),
            "{name}: {walker:?}"
        );
    }
    // Owner, 30/12/2026: a long drop is no reason to refuse the trial.
    past_the_limit(&stone(&obstacle(1., 0.07, 3.1)));
}

#[test]
fn a_climb_holds_its_phase_through_pause_and_cannot_turn_into_a_roll_or_crawl() {
    let on = rail();
    let mut walker = ready();
    space(&mut walker, &on);
    advance(&mut walker, &on, 0.20);
    assert!(matches!(walker.posture, Posture::Climbing(_)));
    let (at, posture) = (walker.feet, walker.posture);
    walker.halt();
    walker.follow_keys(
        Steering {
            crawls: true,
            jumps: true,
            rolls: Some(RollDirection::Back),
            ..default()
        },
        0.,
        &on,
        &WalkRules::in_metres(),
    );
    advance(&mut walker, &on, 0.);
    assert_eq!((walker.feet, walker.posture), (at, posture));
    finish(&mut walker, &on, 60);
}

#[test]
fn climb_uses_the_measured_hand_and_heel_path_once_at_different_heights() {
    let rules = WalkRules::in_metres();
    for height in [0.8, 1., 1.2, 1.45] {
        let on = stone(&obstacle(height, 0.07, 0.));
        let mut walker = ready();
        space(&mut walker, &on);
        let mut planted = 0;
        for _ in 0..180 {
            let Posture::Climbing(climb) = walker.posture else {
                break;
            };
            let u = climb.phase();
            if (0.25..=0.70).contains(&u) {
                let shown = walker.shown_feet(&rules);
                assert!(
                    (shown.y - u - height + 1.).abs() < 0.003,
                    "{height} {u} {shown}"
                );
                assert!(
                    (shown.z + 1.676_378 * u).abs() < 0.003,
                    "{height} {u} {shown}"
                );
                planted += 1;
            }
            if u < 0.95 && walker.feet.z < -FRONT {
                assert!(walker.feet.y >= height, "{height} {u} {walker:?}");
            }
            advance(&mut walker, &on, 1. / 60.);
        }
        assert_eq!(walker.posture, Posture::Standing);
        assert!(planted > 10, "{height} {planted}");
        assert!(walker.feet.z < -1.6 && walker.feet.y.abs() < 0.01);
    }
}

#[test]
fn a_climb_checks_the_gate_on_entry_and_until_the_far_side_is_safe() {
    let stone = rail();
    let gate = |is_open| AsTheGateStands {
        stone: &stone,
        is_open,
        root: Vec3::new(0., -57., 9.2 - 1.4),
    };
    let mut walker = ready();
    space(&mut walker, &gate(false));
    assert!(matches!(walker.posture, Posture::InTheAir(_)));
    let mut walker = ready();
    space(&mut walker, &gate(true));
    advance(&mut walker, &gate(true), 0.2);
    assert!(matches!(walker.posture, Posture::Climbing(_)));
    advance(&mut walker, &gate(false), 0.2);
    assert_eq!(walker.posture, Posture::Standing);
    assert_eq!(walker.feet, Vec3::ZERO);
}

#[test]
fn a_real_fall_after_the_rail_obeys_the_original_three_metre_limit() {
    let on = stone(&obstacle(1., 0.07, 2.9));
    for rate in [20, 60, 144] {
        let mut walker = ready();
        space(&mut walker, &on);
        let seconds = finish(&mut walker, &on, rate);
        assert!((walker.feet.y + 2.9).abs() < 0.01);
        assert!((1.85..2.05).contains(&seconds), "{rate}: {seconds}");
    }
}

#[test]
fn rails_final_waiting_holds_at_a_shut_gate_and_ends_short_of_the_landing() {
    let stone = rail();
    let closed = AsTheGateStands {
        stone: &stone,
        is_open: false,
        root: Vec3::new(0., -57., 9.2 - 1.4),
    };
    let mut walker = ready();
    space(&mut walker, &stone);
    for _ in 0..33 {
        advance(&mut walker, &stone, 1. / 60.);
    }
    let held = walker.feet;
    let mut waits = walker;
    for _ in 0..55 {
        advance(&mut waits, &closed, 1. / 60.);
        assert_eq!(waits.feet, held);
    }
    let mut let_through = waits;
    finish(&mut let_through, &stone, 60);
    assert!(let_through.feet.z < -1.6);
    for _ in 0..120 {
        advance(&mut waits, &closed, 1. / 60.);
        assert!(
            closed.is_clear(waits.feet, WalkRules::in_metres().body()),
            "{waits:?}"
        );
    }
    assert_eq!(waits.posture, Posture::Standing);
    assert!(waits.feet.z > let_through.feet.z + 0.3, "{waits:?}");
}

#[test]
fn rails_final_land_on_the_actual_floor_at_the_three_metre_limit() {
    for drop in [2.9999, 3.] {
        let on = stone(&obstacle(1., 0.07, drop));
        for rate in [20, 60, 144] {
            let mut walker = ready();
            space(&mut walker, &on);
            finish(&mut walker, &on, rate);
            assert!(walker.feet.z < -1.6 && walker.feet.y >= -3., "{walker:?}");
            assert!(
                (walker.feet.y + drop).abs() < 0.0001,
                "{rate} Hz: {walker:?}"
            );
        }
    }

    past_the_limit(&stone(&obstacle(1., 0.07, 3.0001)));
}

/// A thin rail with ground behind it that falls away by `tilt_deg` and lies
/// `drop` below the takeoff where the climb comes down.
fn rail_above_a_slope(tilt_deg: f32, drop: f32) -> Stone {
    const LANDS_AT: f32 = 1.676_378;
    let edge = FRONT + 0.07;
    let height_at = |z: f32| -drop - tilt_deg.to_radians().tan() * (z - LANDS_AT);
    let slope = quad(
        Vec3::new(-4., height_at(FRONT), -FRONT),
        Vec3::new(4., height_at(FRONT), -FRONT),
        Vec3::new(4., height_at(6.), -6.),
        Vec3::new(-4., height_at(6.), -6.),
    );
    stone(
        &[
            floor(0., -5., FRONT),
            slope,
            wall(FRONT, 0., 1.),
            floor(1., FRONT, edge),
            wall(edge, -drop, 1.),
        ]
        .concat(),
    )
}

#[test]
fn rails_final_a_slope_at_the_three_metre_limit_does_not_hold_the_walker() {
    // The fall ends up to 0.05 mm inside nearly level stone. The last case
    // lies closer than that to the limit and once held the walker for good.
    for (tilt_deg, drop) in [(1., 2.999), (1., 2.9999), (1., 2.999_95), (0.25, 2.999_99)] {
        let on = rail_above_a_slope(tilt_deg, drop);
        for rate in [20, 60, 144] {
            let mut walker = ready();
            space(&mut walker, &on);
            finish(&mut walker, &on, rate);
            assert!(
                (walker.feet.y + drop).abs() < 0.001,
                "{tilt_deg} degrees, {drop} m at {rate} Hz: {walker:?}"
            );
        }
    }

    past_the_limit(&rail_above_a_slope(1., 3.001));
}

/// Deeper than a hand-assisted crossing: the trial climbs over all the same,
/// and everyone else keeps to three metres.
fn past_the_limit(on: &Stone) {
    let mut walker = ready();
    space(&mut walker, on);
    if cfg!(all(feature = "walk-ragdoll", not(target_arch = "wasm32"))) {
        assert!(matches!(walker.posture, Posture::Climbing(_)), "{walker:?}");
    } else {
        assert!(matches!(walker.posture, Posture::InTheAir(_)), "{walker:?}");
    }
}

/// Owner, 30/12/2026: long drops are allowed, and the body then falls as it
/// does from any other edge.
#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
#[test]
fn a_climb_over_a_long_drop_ends_in_an_ordinary_fall() {
    // The second is past the five metres from which a fall ends in a roll.
    for (drop, rolls) in [(3.1, false), (3.5, false), (8., true)] {
        let on = stone(&obstacle(1., 0.07, drop));
        for rate in [20_u16, 60, 144] {
            let mut walker = ready();
            space(&mut walker, &on);
            let (mut fell, mut pictures) = (false, 0);
            while matches!(walker.posture, Posture::Climbing(_) | Posture::InTheAir(_)) {
                advance(&mut walker, &on, 1. / f32::from(rate));
                fell |= matches!(walker.posture, Posture::InTheAir(_));
                pictures += 1;
                assert!(pictures < 6 * u32::from(rate), "stalled: {walker:?}");
                let body = WalkRules::in_metres().body();
                assert!(on.is_clear(walker.feet, body), "{walker:?}");
            }
            assert!(fell, "{rate} Hz: came down without a fall: {walker:?}");
            assert!(
                (walker.feet.y + drop).abs() < 0.01 && walker.feet.z < -1.6,
                "{rate} Hz: {walker:?}"
            );
            assert_eq!(
                matches!(walker.posture, Posture::Rolling(_)),
                rolls,
                "{walker:?}"
            );
        }
    }
}

#[test]
fn a_high_post_beside_the_rail_cannot_clip_the_coat() {
    let mut faces = obstacle(1., 0.07, 0.);
    let post = wall(FRONT, 0., 2.5);
    for face in post {
        faces.push(face.map(|p| p.with_x(if p.x < 0. { -0.5 } else { 0.5 })));
    }
    let mut walker = ready();
    space(&mut walker, &stone(&faces));
    assert!(matches!(walker.posture, Posture::InTheAir(_)));
}

#[test]
fn a_climb_is_never_started_from_a_low_posture() {
    let mut walker = ready();
    let on = rail();
    let rules = WalkRules::in_metres();
    walker.follow_keys(
        Steering {
            jumps: true,
            crouches: true,
            ..default()
        },
        0.,
        &on,
        &rules,
    );
    assert_eq!(walker.posture, Posture::Crouched);
    walker.follow_keys(
        Steering {
            jumps: true,
            crawls: true,
            ..default()
        },
        0.,
        &on,
        &rules,
    );
    assert!(matches!(
        walker.posture,
        Posture::Crouched | Posture::Lying(_)
    ));
}

#[test]
fn an_angled_approach_still_crosses_normal_to_the_rail() {
    let on = rail();
    for angle in [30_f32, 44.] {
        let mut walker = Walker {
            facing: angle.to_radians(),
            ..ready()
        };
        space(&mut walker, &on);
        finish(&mut walker, &on, 60);
        assert!(
            walker.feet.z < -1.6 && walker.facing.abs() < 0.02,
            "{walker:?}"
        );
    }
}

#[test]
fn only_the_run_reaches_the_rail_from_farther_away() {
    let on = rail();
    for pace in [0_f32, 1.4, 4.5] {
        let mut walker = Walker {
            feet: Vec3::Z * 0.45,
            velocity_m_s: Vec2::NEG_Y * pace,
            ..ready()
        };
        space(&mut walker, &on);
        if pace < 4.5 {
            assert!(matches!(walker.posture, Posture::InTheAir(_)), "{walker:?}");
        } else {
            finish(&mut walker, &on, 60);
            assert!(walker.feet.z < -1.6);
        }
    }
}

#[test]
fn a_post_to_one_side_allows_only_a_checked_step_the_other_way() {
    let mut faces = obstacle(1., 0.07, 0.);
    for face in wall(FRONT, 0., 2.5) {
        faces.push(face.map(|p| p.with_x(if p.x < 0. { 0.36 } else { 0.48 })));
    }
    let on = stone(&faces);
    let mut walker = ready();
    space(&mut walker, &on);
    finish(&mut walker, &on, 60);
    assert!((walker.feet.x + 0.40).abs() < 0.01, "{walker:?}");
}

#[test]
fn short_and_long_pictures_do_not_cut_through_the_corner() {
    let on = rail();
    let mut walker = ready();
    space(&mut walker, &on);
    let rules = WalkRules::in_metres();
    for _ in 0..8 {
        advance(&mut walker, &on, 0.25);
        assert!(on.is_clear(walker.feet, rules.body()), "{walker:?}");
    }
    assert_eq!(walker.posture, Posture::Standing);
    assert!(walker.feet.z < -1.6 && walker.feet.y.abs() < 0.01);
}
